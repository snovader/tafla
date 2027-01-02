use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::ptr::{self, NonNull};

use pyo3::exceptions::{
    PyBufferError, PyMemoryError, PyStopIteration, PyTypeError, PyUnicodeEncodeError, PyValueError,
};
use pyo3::ffi;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PySlice, PyString, PyTuple, PyType};

use tafla::OffsetType;

use crate::fixed_fields::{Description, FixedFields, Format, Plan};
use crate::layout::{Layout, OffsetTypeName, Shape, shape_of};
use crate::python::{build_error_from, objects, utf8, with_buffer, with_bytes};
use crate::values::{self, Kind};
use crate::{elements, little_endian_host};

/// The bytes of the table being written, which Python's allocator holds, so
/// that `tracemalloc` counts them as it counts a `bytearray`'s. While a
/// buffer of them is exported, by `TableWriter.bytes()`, their length is
/// frozen, so that the exported pointer stays valid, as a `bytearray`'s is.
struct Bytes {
    pointer: NonNull<u8>,
    len: usize,
    capacity: usize,
    /// The buffers of the bytes that are exported and not yet released
    exports: usize,
}

// SAFETY: the bytes are an allocation of their own, which only their
// writer's methods reach, and PyO3 borrows the writer mutably for each, so no
// two threads use them at once. Python's allocator frees them from any
// thread that's attached.
unsafe impl Send for Bytes {}
unsafe impl Sync for Bytes {}

impl Bytes {
    /// The least capacity, which holds a small table without growing
    const MIN_CAPACITY: usize = 64;

    /// Zero the `len` bytes of the header, including the field offsets.
    /// Leave the remaining capacity uninitialized until the fields are written.
    fn with_header(len: usize, capacity: usize) -> PyResult<Self> {
        let capacity = capacity.max(len).max(Self::MIN_CAPACITY);
        let pointer = allocate(ptr::null_mut(), capacity)?;
        unsafe { ptr::write_bytes(pointer.as_ptr(), 0, len) };

        Ok(Self {
            pointer,
            len,
            capacity,
            exports: 0,
        })
    }

    #[inline]
    const fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.pointer.as_ptr(), self.len) }
    }

    /// Raises `BufferError` if the bytes are exported and `len` isn't their
    /// length, as a `bytearray` raises for a change of its length while
    /// it's exported, and for nothing else
    #[inline]
    fn check_length(&self, len: usize) -> PyResult<()> {
        if self.exports > 0 && len != self.len {
            return Err(frozen());
        }
        Ok(())
    }

    /// Sets the length to `len`, with zeros in the bytes it adds. Raises
    /// `BufferError` if that changes the length while the bytes are
    /// exported, as a `bytearray` does.
    #[inline]
    fn resize(&mut self, len: usize) -> PyResult<()> {
        self.check_length(len)?;
        if len > self.capacity {
            self.grow(len)?;
        }
        if len > self.len {
            unsafe { ptr::write_bytes(self.pointer.as_ptr().add(self.len), 0, len - self.len) };
        }
        self.len = len;

        Ok(())
    }

    /// Replaces the bytes from `start`, which is at most the length, with
    /// `bytes`, as a `bytearray`'s slice assignment `data[start:] = bytes`
    /// does. Raises `BufferError` if that changes the length while the bytes
    /// are exported, having written nothing.
    #[inline]
    fn replace_from(&mut self, start: usize, bytes: &[u8]) -> PyResult<()> {
        debug_assert!(start <= self.len);
        let len = start.checked_add(bytes.len()).ok_or_else(memory_error)?;
        self.check_length(len)?;
        if len > self.capacity {
            self.grow(len)?;
        }
        unsafe {
            ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.pointer.as_ptr().add(start),
                bytes.len(),
            );
        }
        self.len = len;

        Ok(())
    }

    #[inline]
    fn extend_from_slice(&mut self, bytes: &[u8]) -> PyResult<()> {
        self.replace_from(self.len, bytes)
    }

    /// Grows the capacity to hold `additional` bytes after the length, when
    /// the bytes may grow. One that the allocator refuses is left to the
    /// appends, which raise for it.
    #[inline]
    fn reserve(&mut self, additional: usize) {
        let required = self.len.saturating_add(additional);
        if required > self.capacity && self.exports == 0 {
            let _ = self.grow(required);
        }
    }

    #[inline]
    fn extend_zeros(&mut self, count: usize) -> PyResult<()> {
        self.resize(self.len.checked_add(count).ok_or_else(memory_error)?)
    }

    /// The `length` bytes of the capacity from `start`, which is at least the
    /// length, grown to hold them, for bytes that `extend_written()` adds to
    /// the length once they're written. Returns `None` if they don't fit in
    /// memory, or if the bytes are exported and would have to grow.
    #[inline]
    fn spare(&mut self, start: usize, length: usize) -> Option<&mut [MaybeUninit<u8>]> {
        assert!(
            start >= self.len,
            "the spare capacity starts after the length"
        );
        let end = start.checked_add(length)?;
        if end > self.capacity {
            if self.exports > 0 {
                return None;
            }
            self.grow(end).ok()?;
        }

        let spare = unsafe { self.pointer.as_ptr().add(start) };
        Some(unsafe { std::slice::from_raw_parts_mut(spare.cast(), length) })
    }

    /// Adds the `length` bytes after the length to it, as `extend_from_slice()`
    /// would append them. Raises `BufferError` if the bytes are exported, as
    /// it would.
    ///
    /// # Safety
    ///
    /// The bytes must be written, into the capacity that `spare()` returned.
    #[inline]
    unsafe fn extend_written(&mut self, length: usize) -> PyResult<()> {
        let len = self.len + length;
        debug_assert!(len <= self.capacity);
        self.check_length(len)?;
        self.len = len;

        Ok(())
    }

    /// Gives back the capacity beyond `capacity`, which is at least the
    /// length, such as what `spare()` grew for bytes that weren't written
    /// after all. Keeps it if the allocator can't.
    #[cold]
    fn shrink_to(&mut self, capacity: usize) {
        debug_assert!(capacity >= self.len && capacity > 0);
        if capacity < self.capacity
            && let Ok(pointer) = allocate(self.pointer.as_ptr(), capacity)
        {
            self.pointer = pointer;
            self.capacity = capacity;
        }
    }

    /// Grows the capacity to at least `required`, so that appending is
    /// amortized: by half again while it's small, and by an eighth, as a
    /// `bytearray` grows, once it's large, so that a large table holds
    /// little more than its bytes. A larger append, such as a large array's,
    /// grows it to `required` exactly.
    #[cold]
    fn grow(&mut self, required: usize) -> PyResult<()> {
        const LARGE: usize = 64 * 1024;
        let growth = if self.capacity < LARGE {
            self.capacity / 2
        } else {
            self.capacity / 8
        };
        let capacity = required.max(self.capacity + growth);
        self.pointer = allocate(self.pointer.as_ptr(), capacity)?;
        self.capacity = capacity;

        Ok(())
    }
}

impl Drop for Bytes {
    fn drop(&mut self) {
        // The writer is dropped by its deallocation, with the thread attached
        unsafe { ffi::PyMem_Free(self.pointer.as_ptr().cast()) };
    }
}

/// Allocates `capacity` bytes, or reallocates `pointer` to them
fn allocate(pointer: *mut u8, capacity: usize) -> PyResult<NonNull<u8>> {
    if isize::try_from(capacity).is_err() {
        return Err(memory_error());
    }
    let pointer = unsafe { ffi::PyMem_Realloc(pointer.cast(), capacity) };
    NonNull::new(pointer.cast::<u8>()).ok_or_else(memory_error)
}

#[cold]
fn memory_error() -> PyErr {
    PyMemoryError::new_err(())
}

#[cold]
fn frozen() -> PyErr {
    PyBufferError::new_err("Existing exports of data: object cannot be re-sized")
}

/// Writes a table forward, appending each field to its bytes as it's set,
/// for code that knows a table's fields as it writes them, such as the code
/// that tafla-gen generates. Unlike ``TableBuilder``, it doesn't record the
/// fields first, which takes most of a small table's time.
///
/// Fields are set in order, each with its index in its table. A nested table
/// follows its parent's ``set_table()``, between ``start_table()`` and
/// ``end_table()``; the items of a vector follow its ``set_vector()`` the same
/// way, each followed by ``set_item_end()``, which writes where it ends. A
/// vector whose items are aligned starts with ``set_vector_aligned()``
/// instead, and each item is followed by ``set_item_end_aligned()``, which
/// pad the items. A nested table or item of another offset type than its
/// parent's lies between ``start_table_with_offset_type()`` and
/// ``end_table_with_offset_type()`` instead, or is written whole by
/// ``write_table_with_offset_type()`` or
/// ``write_array_table_with_offset_type()``. Each field's offset is written
/// as the writer reaches the field.
///
/// An array from a list or tuple of ``int``, ``float`` and ``bool`` values
/// holds them as they are at one moment, whatever another thread does to the
/// list meanwhile, except from the pure-Python writer on a free-threaded
/// build, as ``tafla``'s documentation describes. Values of other types,
/// such as a subclass of ``float``, may run Python code as they're
/// converted, while another thread changes the list.
///
/// ``set_fields()`` writes a table's leading fields whose offsets depend on no
/// value, which a ``FixedFields`` describes, in one call. ``write_table()``
/// writes a nested table of only those fields whole, and
/// ``write_array_table()`` one of such fields, if any, and then only arrays
/// of numbers. They write the bytes that the setters would, and raise what
/// they would.
///
/// It's the target of the code that tafla-gen generates, whose calls follow
/// from the schema, so it doesn't check them again: every field is set, in
/// index order, each once, and each vector item is followed by its
/// ``set_item_end()``. A field index outside its table, or an item outside its
/// vector, writes an offset or end over another slot or field, so the table's
/// bytes are undefined, though never outside them: a slot past them raises
/// ``ValueError``.
///
/// The bytes grow as fields are appended, and ``bytes()`` returns a view of
/// them, without copying them. While the view is held, a call that would
/// change their length raises ``BufferError``, as a ``bytearray``'s does,
/// and one that wouldn't writes as it would without the view, such as
/// ``start_table(0)``, an empty struct's ``set_struct()``, or
/// ``set_fields()`` for no leading fields. ``set_fields()`` and
/// ``write_table()`` pack every value before they write any, and raise
/// ``BufferError`` only once they have, so for values that can't be
/// written they raise what the calls that they replace would.
///
/// A table too long for the layout's ``offset_type`` raises ``BuildError``,
/// from the setter whose offset or count doesn't fit, from ``start_table()``
/// for slots that don't, or from ``bytes()``. A scalar setter that raised
/// wrote nothing, but another setter that raised may have written part of
/// its field, after which the writer is of no further use.
#[pyclass(module = "tafla._native", name = "TableWriter")]
pub struct TableWriter {
    data: Bytes,
    /// Only the root has a header. A one-call write can return to it
    /// before restoring the root's offset type.
    header_size: usize,
    sized: bool,
    /// The offset type of the table being written
    offset_type: OffsetType,
    /// The start of the table being written, which its offsets count from
    table: usize,
    /// The position of the table's first offset, after the root's header
    slots: usize,
    /// Where the length of a `BuildError` counts from: the start of the
    /// nearest table that was started with an offset type, or 0, the root's
    origin: usize,
}

impl TableWriter {
    fn create(shape: Shape, length: usize, capacity: usize) -> PyResult<Self> {
        let header_size = shape.header_size();
        let mut writer = Self {
            data: Bytes::with_header(length, capacity)?,
            header_size,
            sized: shape.sized,
            offset_type: shape.offset_type,
            table: 0,
            slots: header_size,
            origin: 0,
        };

        // The layout checked that the version fits, and the header holds
        // its slot
        if let Some(version) = shape.version {
            let at = if shape.sized { shape.size() } else { 0 };
            writer.write_slot(at, version as usize);
        }

        Ok(writer)
    }

    #[inline]
    const fn len(&self) -> usize {
        self.data.len
    }

    #[inline]
    const fn size(&self) -> usize {
        self.offset_type.size()
    }

    #[inline]
    const fn max_length(&self) -> usize {
        self.offset_type.max_value() as usize
    }

    /// The offset of a field that starts at the end, from the table's start.
    /// A start past the end, which only a parent that `start_table()` didn't
    /// return gives, wraps to an offset that no offset type holds.
    #[inline]
    const fn offset(&self) -> usize {
        self.len().wrapping_sub(self.table)
    }

    /// The position of field `index`'s slot, or `None` beyond a `usize`
    #[inline]
    fn slot_of(&self, index: usize) -> Option<usize> {
        index.checked_mul(self.size())?.checked_add(self.slots)
    }

    /// Writes `value`, which fits in the offset type, in the slot at
    /// `position`, which lies within the bytes
    #[inline]
    fn write_slot(&mut self, position: usize, value: usize) {
        let size = self.size();
        self.data.as_mut_slice()[position..position + size].copy_from_slice(&slot(value)[..size]);
    }

    /// Writes `value` in the slot at `position`. Raises `ValueError`, having
    /// written nothing, for a value too large for the offset type, or a slot
    /// that doesn't lie within the bytes, which only a field index or item
    /// outside its table or vector has.
    #[inline]
    fn set_slot(&mut self, position: Option<usize>, value: usize) -> PyResult<()> {
        let len = self.len();
        if value > self.max_length() {
            return Err(self.too_long(len));
        }
        let size = self.size();
        let Some(position) =
            position.filter(|&position| position.checked_add(size).is_some_and(|end| end <= len))
        else {
            return Err(slot_outside(value, len));
        };

        self.write_slot(position, value);
        Ok(())
    }

    /// The error of a table whose fields make it `length` bytes, too long
    /// for its offset type, which an offset, count or item end then doesn't
    /// fit in
    #[cold]
    fn too_long(&self, length: usize) -> PyErr {
        // SAFETY: the thread is attached in every method
        let py = unsafe { Python::assume_attached() };
        build_error_from(py, "too_long", |keywords| {
            keywords.set_item("index", py.None())?;
            keywords.set_item("length", length.saturating_sub(self.origin))?;
            keywords.set_item("offset_type", self.offset_type.name())
        })
    }

    /// The error of a scalar `value` that its field's type can't hold
    #[cold]
    fn value_error(&self, value: &Bound<'_, PyAny>) -> PyErr {
        match value.repr() {
            Ok(repr) => PyValueError::new_err(format!(
                "Can't write {repr} at {}, which its field's type can't hold",
                self.len()
            )),
            Err(error) => error,
        }
    }

    /// Writes a scalar field's packed bytes, after its offset
    #[inline]
    fn set_packed(&mut self, index: usize, packed: &[u8]) -> PyResult<()> {
        self.set_slot(self.slot_of(index), self.offset())?;
        self.data.extend_from_slice(packed)
    }

    /// Writes a scalar, which packs before it writes its offset, so that a
    /// value that its type can't hold writes nothing
    #[inline]
    fn set_scalar(&mut self, kind: Kind, index: usize, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let mut packed = [0u8; 8];
        let packed = &mut packed[..kind.size()];
        if !values::write(kind, value, packed)? {
            return Err(self.value_error(value));
        }

        self.set_packed(index, packed)
    }

    /// Writes the offset of field `index`, which is the table's end
    #[inline]
    fn set_offset(&mut self, index: usize) -> PyResult<()> {
        self.set_slot(self.slot_of(index), self.offset())
    }

    /// Appends a count or length, as wide as the offsets, of the
    /// `byte_length` bytes that follow it
    #[inline]
    fn set_count(&mut self, count: usize, byte_length: usize) -> PyResult<()> {
        let size = self.size();
        if count > self.max_length() {
            let length = self.len().saturating_add(size).saturating_add(byte_length);
            return Err(self.too_long(length));
        }
        self.data.extend_from_slice(&slot(count)[..size])
    }

    /// The number of zeros that put `position` at a multiple of `alignment`
    /// from the table's start
    #[inline]
    const fn padding(&self, position: usize, alignment: usize) -> usize {
        // Modulo a power of two, which wrapping keeps
        self.table.wrapping_sub(position) & (alignment - 1)
    }

    /// Pads so that `position` lies at a multiple of `alignment` from the
    /// start of the table
    #[inline]
    fn pad(&mut self, position: usize, alignment: usize) -> PyResult<()> {
        let padding = self.padding(position, alignment);
        if padding > 0 {
            self.data.extend_zeros(padding)?;
        }
        Ok(())
    }

    /// Pads an array so that its `byte_length` bytes of elements, after its
    /// count, are aligned, and writes its offset and count
    fn start_array(
        &mut self,
        index: usize,
        count: usize,
        byte_length: usize,
        alignment: usize,
    ) -> PyResult<()> {
        self.pad(self.len() + self.size(), alignment)?;
        self.set_offset(index)?;
        self.set_count(count, byte_length)
    }

    /// Appends elements in the host's byte order as little-endian ones
    fn append_elements(&mut self, elements: &[u8], item_size: usize) -> PyResult<()> {
        let start = self.len();
        self.data.extend_from_slice(elements)?;
        self.make_little_endian(start, item_size);
        Ok(())
    }

    /// Swaps the bytes of the elements from `start` to the end, which are in
    /// the host's byte order, to little-endian ones
    fn make_little_endian(&mut self, start: usize, item_size: usize) {
        if !little_endian_host() && item_size > 1 {
            for element in self.data.as_mut_slice()[start..].chunks_exact_mut(item_size) {
                element.reverse();
            }
        }
    }

    fn set_array(
        &mut self,
        index: usize,
        code: char,
        item_size: usize,
        values: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        if self.set_sequence(index, code, item_size, values)? {
            return Ok(());
        }

        elements::with_elements(values, code, item_size, |elements| {
            let length = elements.len();
            self.start_array(index, length / item_size, length, item_size)?;
            self.append_elements(elements, item_size)
        })
    }

    /// Writes an array from an exact list or tuple whose elements
    /// `elements::convert_sequence()` converts, straight into the spare
    /// capacity where they follow the array's padding and count, before
    /// either is written, rather than into an `array` that's copied again.
    /// Returns `false`, having written nothing, for elements that it doesn't
    /// convert, so that `with_elements()` converts them, or `bool_bytes()`
    /// for the code `?`, and raises what the pure-Python runtime raises.
    fn set_sequence(
        &mut self,
        index: usize,
        code: char,
        item_size: usize,
        values: &Bound<'_, PyAny>,
    ) -> PyResult<bool> {
        // The elements follow the padding and the count, which start_array()
        // writes once they're converted
        let unpadded = self.len() + self.size();
        let start = unpadded + self.padding(unpadded, item_size);

        let capacity = self.data.capacity;
        let data = &mut self.data;
        let destination = |byte_length| {
            // Moved into the call, so that the capacity it returns outlives it
            let data = data;
            data.spare(start, byte_length)
        };
        // SAFETY: the destination only grows the bytes, which runs no Python
        // code and keeps the thread attached
        let converted = unsafe { elements::convert_sequence(values, code, destination) };
        let Some(byte_length) = converted else {
            // What the elements grew, which array() now converts into bytes
            // of its own, so that a list that fails holds no more memory
            // than it would without this conversion
            self.data.shrink_to(capacity);
            return Ok(false);
        };

        self.start_array(index, byte_length / item_size, byte_length, item_size)?;
        assert_eq!(self.len(), start, "the elements follow the count");
        // SAFETY: convert_sequence() wrote the elements where they start
        unsafe { self.data.extend_written(byte_length)? };
        self.make_little_endian(start, item_size);

        Ok(true)
    }

    fn set_table_at(&mut self, index: usize, alignment: usize) -> PyResult<()> {
        self.pad(self.len(), alignment)?;
        self.set_offset(index)
    }

    /// Starts a table of `fields` fields at the end, appending its slots,
    /// and returns its parent's start. Raises `ValueError` if the slots
    /// alone are longer than the offset type addresses, rather than
    /// allocating them.
    fn start(&mut self, fields: usize) -> PyResult<usize> {
        let slots = fields
            .checked_mul(self.size())
            .filter(|&slots| slots <= self.max_length())
            .ok_or_else(|| {
                self.too_long(
                    fields
                        .saturating_mul(self.size())
                        .saturating_add(self.len()),
                )
            })?;

        let len = self.len();
        self.slots = len;
        let parent = std::mem::replace(&mut self.table, len);
        self.data.extend_zeros(slots)?;

        Ok(parent)
    }

    /// Makes `offset_type` the offset type of the tables that follow, the
    /// first of which starts at the end, and returns the parent's offset
    /// type and origin, which `restore_offset_type()` takes back
    const fn use_offset_type(&mut self, offset_type: OffsetType) -> (OffsetType, usize) {
        let parent = (self.offset_type, self.origin);
        self.offset_type = offset_type;
        self.origin = self.len();
        parent
    }

    /// Checks the length of the table that `use_offset_type()` preceded
    /// against its offset type, which only its last field's bytes can pass,
    /// since each setter checks the offset or count that it writes, and
    /// restores its parent's
    fn restore_offset_type(&mut self, parent: (OffsetType, usize)) -> PyResult<()> {
        let len = self.len();
        if len.saturating_sub(self.origin) > self.max_length() {
            return Err(self.too_long(len));
        }

        (self.offset_type, self.origin) = parent;
        Ok(())
    }

    const fn end(&mut self, parent: usize) {
        // Only the root starts at 0, and only its offsets follow a header
        self.slots = if parent == 0 {
            self.header_size
        } else {
            parent
        };
        self.table = parent;
    }

    fn set_string_at(&mut self, index: usize, encoded: &[u8]) -> PyResult<()> {
        self.set_offset(index)?;
        self.set_count(encoded.len(), encoded.len())?;
        self.data.extend_from_slice(encoded)
    }

    /// Writes a vector of the strings whose UTF-8 is `strings`, of
    /// `byte_length` bytes in all, as the pure-Python runtime writes it: its
    /// count and ends, which raise before anything is written for an end
    /// that the offset type can't hold, then its offset, and then the count,
    /// the ends and the strings, appended at once
    fn set_strings_at(
        &mut self,
        index: usize,
        strings: &[&[u8]],
        byte_length: usize,
    ) -> PyResult<()> {
        let size = self.size();
        let count = strings.len();
        // The count, then the end of each string. Saturating, since only a
        // vector longer than memory overflows, which doesn't fit either.
        let head = count.saturating_add(1).saturating_mul(size);
        let length = head.saturating_add(byte_length);

        // The ends grow to the last, which is the vector's length, and the
        // count is less than the first, so the last fits if any end does
        if count > 0 && length > self.max_length() {
            return Err(self.too_long(self.len().saturating_add(length)));
        }

        self.set_offset(index)?;

        let start = self.len();
        let Some(spare) = self.data.spare(start, length) else {
            return Err(if self.data.exports > 0 {
                frozen()
            } else {
                memory_error()
            });
        };
        write_into(spare, 0, &slot(count)[..size]);
        let mut end = head;
        let mut at = size;
        for string in strings {
            end += string.len();
            write_into(spare, at, &slot(end)[..size]);
            at += size;
        }
        for string in strings {
            write_into(spare, at, string);
            at += string.len();
        }
        // SAFETY: the count, the ends and the strings fill the capacity
        unsafe { self.data.extend_written(length) }
    }

    fn set_struct_at(&mut self, index: usize, data: &Bound<'_, PyAny>) -> PyResult<()> {
        self.set_offset(index)?;
        with_bytes(data, |bytes| self.data.extend_from_slice(bytes))
    }

    /// Writes the offsets and count of a vector of `count` tables, and
    /// returns its position
    fn start_vector(&mut self, index: usize, count: usize) -> PyResult<usize> {
        self.set_offset(index)?;

        let vector = self.len();
        let ends = count.saturating_mul(self.size());
        self.set_count(count, ends)?;
        // The count fits in the offset type, so its ends do in a usize
        self.data.extend_zeros(ends)?;

        Ok(vector)
    }

    /// Writes the fields that `plan` describes at `start`, which are the
    /// table's slots, from the first `count` of `values` and `string`, as
    /// `struct` packs them for the pure-Python runtime. Returns `false`,
    /// having written nothing, for fields that it rejects, which the setters
    /// write instead, raising what they raise.
    fn write_fixed(
        &mut self,
        plan: &Plan,
        start: usize,
        values: &Bound<'_, PyTuple>,
        count: usize,
        string: Option<&Bound<'_, PyString>>,
    ) -> PyResult<bool> {
        let py = values.py();
        if count != plan.values.len() || !plan.fits {
            return Ok(false);
        }

        let encoded = match (plan.string_length, string) {
            (Some(_), Some(string)) => match utf8(string) {
                Ok(encoded) => encoded,
                Err(error) if error.is_instance_of::<PyUnicodeEncodeError>(py) => {
                    return Ok(false);
                }
                Err(error) => return Err(error),
            },
            _ => &[],
        };
        if encoded.len() > self.max_length() {
            return Ok(false);
        }

        // The fields are packed apart from the bytes, and replace them from
        // the slots only once every value has packed, as the pure-Python
        // runtime packs them before it writes any. So values that struct
        // rejects write nothing, and fall back to the setters, before a
        // view of the bytes that's held can fail the write, which it does
        // only if the write changes their length.
        let mut stack = [0u8; 64];
        let mut heap = Vec::new();
        let packed = if plan.len <= stack.len() {
            &mut stack[..plan.len]
        } else {
            heap.try_reserve_exact(plan.len)
                .map_err(|_| memory_error())?;
            heap.resize(plan.len, 0);
            &mut heap[..]
        };
        if !Self::pack_fixed(plan, packed, values)? {
            return Ok(false);
        }
        if let Some(at) = plan.string_length {
            let size = plan.size;
            packed[at..at + size].copy_from_slice(&slot(encoded.len())[..size]);
        }

        self.data.replace_from(start, packed)?;
        // Only a string's bytes follow the fields. Appending none for every
        // table made set_vector_tables() of 100 tables without strings 6%
        // slower.
        if !encoded.is_empty() {
            self.data.extend_from_slice(encoded)?;
        }

        Ok(true)
    }

    /// Packs the slots and values of `plan` into `packed`, its zeroed bytes.
    /// Returns `false` for a value that `struct` rejects.
    fn pack_fixed(plan: &Plan, packed: &mut [u8], values: &Bound<'_, PyTuple>) -> PyResult<bool> {
        let size = plan.size;

        for &(at, offset) in &plan.slots {
            packed[at..at + size].copy_from_slice(&slot(offset)[..size]);
        }

        for (index, &(at, kind)) in plan.values.iter().enumerate() {
            let value = tuple_item(values, index);
            if !values::write(kind, &value, &mut packed[at..at + kind.size()])? {
                return Ok(false);
            }
        }

        Ok(true)
    }

    /// Writes the fields that `description` describes with the setters,
    /// from `values`, as they're written without `FixedFields`
    fn set_each(
        &mut self,
        description: &Description,
        values: &mut Values<'_, '_>,
        string: Option<&Bound<'_, PyString>>,
    ) -> PyResult<()> {
        for (index, format) in description.formats.iter().enumerate() {
            match format {
                Format::Table(nested) => {
                    // A table of fixed-size fields has no arrays to align
                    self.set_table_at(index, 1)?;
                    let parent = self.start(nested.fields)?;
                    self.set_each(nested, values, None)?;
                    self.end(parent);
                }
                Format::Value(Kind::Bool) => {
                    let truth = u8::from(values.next()?.is_truthy()?);
                    self.set_packed(index, &[truth])?;
                }
                Format::Value(Kind::Struct(_)) => {
                    self.set_struct_at(index, &values.next()?)?;
                }
                Format::Value(kind) => {
                    self.set_scalar(*kind, index, &values.next()?)?;
                }
            }
        }

        if description.string {
            let encoded = match string {
                Some(string) => utf8(string)?,
                None => &[],
            };
            self.set_string_at(description.formats.len(), encoded)?;
        }

        Ok(())
    }

    /// Writes a nested table of `fields`, from the first `count` of `values`
    /// and `string`, as `write_table()` does
    fn write_item(
        &mut self,
        fields: &FixedFields,
        values: &Bound<'_, PyTuple>,
        count: usize,
        string: Option<&Bound<'_, PyString>>,
    ) -> PyResult<()> {
        let plan = fields.plan(self.size())?;
        if self.write_fixed(plan, self.len(), values, count, string)? {
            return Ok(());
        }

        let description = fields.description();
        let parent = self.start(description.fields)?;
        self.set_each(description, &mut Values::first(values, count), string)?;
        self.end(parent);

        Ok(())
    }

    /// Writes a nested table of `fields`, from its fixed fields' values and
    /// then its arrays, as `write_array_table()` does
    fn write_arrays(&mut self, fields: &FixedFields, values: &Bound<'_, PyTuple>) -> PyResult<()> {
        let plan = fields.plan(self.size())?;
        let description = fields.description();
        let arrays = &description.arrays;
        let fixed = plan.values.len();
        if values.len() != fixed + arrays.len() {
            return Err(PyValueError::new_err(format!(
                "The table takes {} values, not {}",
                fixed + arrays.len(),
                values.len()
            )));
        }

        // Room for the table at once, which each array would otherwise grow
        // the bytes for
        let mut length = plan.len;
        for (index, &(_, item_size)) in arrays.iter().enumerate() {
            let count = elements::count_hint(&tuple_item(values, fixed + index));
            // The padding is less than an element
            length = length
                .saturating_add(self.size() + item_size)
                .saturating_add(count.saturating_mul(item_size));
        }
        if length <= self.max_length() {
            self.data.reserve(length);
        }

        let parent = self.start(description.fields)?;
        if !self.write_fixed(plan, self.slots, values, fixed, None)? {
            self.set_each(description, &mut Values::first(values, fixed), None)?;
        }
        let first = description.formats.len();
        for (index, &(code, item_size)) in arrays.iter().enumerate() {
            let array = tuple_item(values, fixed + index);
            self.set_array(first + index, code, item_size, &array)?;
        }
        self.end(parent);

        Ok(())
    }

    /// Writes an item of `set_vector_tables()`: its table's values, followed
    /// by its string when `has_string`. An exact tuple's values and string
    /// are written in place, borrowed from it, and any other sequence's are
    /// sliced as the pure-Python runtime slices them, with the same errors.
    fn write_vector_item(
        &mut self,
        fields: &FixedFields,
        values: &Bound<'_, PyAny>,
        has_string: bool,
    ) -> PyResult<()> {
        if let Ok(tuple) = values.cast_exact::<PyTuple>() {
            if !has_string {
                return self.write_item(fields, tuple, tuple.len(), None);
            }
            if let Some(count) = tuple.len().checked_sub(1) {
                let string = tuple_item(tuple, count);
                return self.write_item(fields, tuple, count, Some(&*string.cast::<PyString>()?));
            }
        }

        let (tuple, string) = if has_string {
            let table = values.get_item(PySlice::new(values.py(), 0, -1, 1))?;
            let string = values.get_item(-1)?.cast_into::<PyString>()?;
            (Self::fixed_values(&table)?, Some(string))
        } else {
            (Self::fixed_values(values)?, None)
        };
        self.write_item(fields, &tuple, tuple.len(), string.as_ref())
    }

    fn fixed_values<'py>(values: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyTuple>> {
        match values.cast::<PyTuple>() {
            Ok(tuple) => Ok(tuple.clone()),
            Err(_) => PyTuple::new(
                values.py(),
                values.try_iter()?.collect::<PyResult<Vec<_>>>()?,
            ),
        }
    }
}

/// The bytes of a message of only the fields of `fixed`, in the layout of
/// `shape`, packed into new bytes at once, or `None` when a value doesn't
/// fit or the message is longer than it addresses, for the writer's calls to
/// raise for
fn pack_message<'py>(
    fixed: &FixedFields,
    shape: Shape,
    values: &Bound<'py, PyTuple>,
    string: Option<&Bound<'py, PyString>>,
) -> PyResult<Option<Bound<'py, PyBytes>>> {
    let py = values.py();
    let size = shape.size();
    let plan = fixed.plan(size)?;
    if values.len() != plan.values.len() || !plan.fits {
        return Ok(None);
    }
    let version = shape.version.map(|version| version as usize);
    let encoded = match (plan.string_length, string) {
        (Some(_), Some(string)) => match utf8(string) {
            Ok(encoded) => encoded,
            Err(error) if error.is_instance_of::<PyUnicodeEncodeError>(py) => return Ok(None),
            Err(error) => return Err(error),
        },
        _ => &[],
    };
    let header = shape.header_size();
    let length = header + plan.len + encoded.len();
    if length > shape.max_length() {
        return Ok(None);
    }

    // new_with() zeroes the bytes, which the header, the plan and the
    // string fill, before Python sees them
    let mut fits = true;
    let bytes = PyBytes::new_with(py, length, |bytes| {
        if shape.sized {
            bytes[..size].copy_from_slice(&slot(length)[..size]);
        }
        if let Some(version) = version {
            let at = if shape.sized { size } else { 0 };
            bytes[at..at + size].copy_from_slice(&slot(version)[..size]);
        }

        let block = &mut bytes[header..];
        for &(at, offset) in &plan.slots {
            block[at..at + size].copy_from_slice(&slot(offset)[..size]);
        }
        for (index, &(at, kind)) in plan.values.iter().enumerate() {
            let value = tuple_item(values, index);
            if !values::write(kind, &value, &mut block[at..at + kind.size()])? {
                fits = false;
                return Ok(());
            }
        }
        if let Some(at) = plan.string_length {
            block[at..at + size].copy_from_slice(&slot(encoded.len())[..size]);
            block[plan.len..].copy_from_slice(encoded);
        }
        Ok(())
    })?;

    Ok(fits.then_some(bytes))
}

/// The little-endian bytes of a value that fits in its offset type, the
/// first of which a slot holds
#[inline]
const fn slot(value: usize) -> [u8; 4] {
    debug_assert!(value <= u32::MAX as usize);
    #[allow(clippy::cast_possible_truncation)]
    (value as u32).to_le_bytes()
}

/// The error of a `str` given as a vector of strings, as the pure-Python
/// runtime words it
const STR_VECTOR_MESSAGE: &str =
    "Can't write a str as a vector of strings, which would be a string of each of its characters";

/// Raises the pure-Python runtime's `ValueError` for items whose `len()` is
/// `length`, but which iterating gave `count` of
fn check_items(length: usize, count: usize) -> PyResult<()> {
    if length != count {
        return Err(PyValueError::new_err(format!(
            "The items' len() is {length}, but iterating them gave {count}"
        )));
    }
    Ok(())
}

/// Writes `bytes` into the capacity `spare` at `at`, where they fit
#[inline]
fn write_into(spare: &mut [MaybeUninit<u8>], at: usize, bytes: &[u8]) {
    spare[at..at + bytes.len()].write_copy_of_slice(bytes);
}

/// The order of a C-contiguous buffer, as `PyBuffer_IsContiguous()` takes it
#[allow(clippy::cast_possible_wrap)]
const C_ORDER: std::ffi::c_char = b'C' as std::ffi::c_char;

/// The values of fixed fields, the first `end` of a tuple, which the setters
/// take one by one, as the pure-Python runtime takes them from an iterator
struct Values<'a, 'py> {
    tuple: &'a Bound<'py, PyTuple>,
    next: usize,
    end: usize,
}

impl<'a, 'py> Values<'a, 'py> {
    fn all(tuple: &'a Bound<'py, PyTuple>) -> Self {
        Self::first(tuple, tuple.len())
    }

    const fn first(tuple: &'a Bound<'py, PyTuple>, end: usize) -> Self {
        Self {
            tuple,
            next: 0,
            end,
        }
    }

    fn next(&mut self) -> PyResult<Bound<'py, PyAny>> {
        if self.next >= self.end {
            return Err(PyStopIteration::new_err(()));
        }
        let value = tuple_item(self.tuple, self.next).to_owned();
        self.next += 1;
        Ok(value)
    }
}

/// Item `index` of `tuple`, which has it, borrowed from it
#[inline]
fn tuple_item<'a, 'py>(tuple: &'a Bound<'py, PyTuple>, index: usize) -> Borrowed<'a, 'py, PyAny> {
    #[cfg(not(Py_LIMITED_API))]
    unsafe {
        tuple.get_borrowed_item_unchecked(index)
    }
    #[cfg(Py_LIMITED_API)]
    tuple
        .get_borrowed_item(index)
        .expect("the tuple has the item")
}

/// The error of an offset or item end `value` whose slot lies outside the
/// table's `len` bytes, which only an index or item that isn't its own has
#[cold]
fn slot_outside(value: usize, len: usize) -> PyErr {
    PyValueError::new_err(format!(
        "Can't write {value} in a slot outside the table's {len} bytes"
    ))
}

/// The alignment of a struct array or nested table, which must be 1, 2, 4
/// or 8, or `ValueError`
fn alignment(alignment: usize) -> PyResult<usize> {
    match alignment {
        1 | 2 | 4 | 8 => Ok(alignment),
        _ => Err(PyValueError::new_err(format!(
            "An alignment of {alignment} isn't 1, 2, 4 or 8 bytes"
        ))),
    }
}

/// The byte length of the header of a table of `fields` fields in `shape`,
/// as the pure-Python runtime's `header_length()` checks it
fn header_length(shape: Shape, fields: usize) -> PyResult<usize> {
    fields
        .checked_mul(shape.size())
        .and_then(|slots| slots.checked_add(shape.header_size()))
        .filter(|&length| length <= shape.max_length())
        .ok_or_else(|| {
            // SAFETY: the thread is attached in every method
            let py = unsafe { Python::assume_attached() };
            build_error_from(py, "header_too_long", |keywords| {
                keywords.set_item("fields", fields)?;
                keywords.set_item("offset_type", shape.offset_type.name())
            })
        })
}

macro_rules! scalar_setters {
    ($($name:ident: $kind:expr),* $(,)?) => {
        #[pymethods]
        impl TableWriter {
            $(
                fn $name(&mut self, index: usize, value: &Bound<'_, PyAny>) -> PyResult<()> {
                    self.set_scalar($kind, index, value)
                }
            )*
        }
    };
}

scalar_setters!(
    set_int8: Kind::I8,
    set_uint8: Kind::U8,
    set_int16: Kind::I16,
    set_uint16: Kind::U16,
    set_int32: Kind::I32,
    set_uint32: Kind::U32,
    set_int64: Kind::I64,
    set_uint64: Kind::U64,
    set_float16: Kind::F16,
    set_float32: Kind::F32,
    set_float64: Kind::F64,
);

macro_rules! array_setters {
    ($($name:ident: $code:literal, $size:literal),* $(,)?) => {
        #[pymethods]
        impl TableWriter {
            $(
                fn $name(&mut self, index: usize, values: &Bound<'_, PyAny>) -> PyResult<()> {
                    self.set_array(index, $code, $size, values)
                }
            )*
        }
    };
}

array_setters!(
    set_int8_array: 'b', 1,
    set_uint8_array: 'B', 1,
    set_int16_array: 'h', 2,
    set_uint16_array: 'H', 2,
    set_int32_array: 'i', 4,
    set_uint32_array: 'I', 4,
    set_int64_array: 'q', 8,
    set_uint64_array: 'Q', 8,
    set_float16_array: 'e', 2,
    set_float32_array: 'f', 4,
    set_float64_array: 'd', 8,
);

#[pymethods]
impl TableWriter {
    /// ``fields`` is the number of fields of the table, and ``layout`` its
    /// header and offset type, which its readers must use too, with the
    /// version to write to the header when it has one.
    ///
    /// Raises ``BuildError`` if the header alone is longer than the layout
    /// addresses.
    #[new]
    #[pyo3(signature = (fields, layout = None))]
    fn new(fields: usize, layout: Option<Layout>) -> PyResult<Self> {
        let shape = shape_of(layout.as_ref());
        let length = header_length(shape, fields)?;

        Self::create(shape, length, length)
    }

    /// Returns a writer as the constructor does, for arguments that
    /// ``TableBuilder``'s constructor checked already, without checking them
    /// again. Reserve the length the builder counted. The writer can still
    /// grow if a buffer changed length before the builder wrote it.
    #[classmethod]
    #[pyo3(signature = (fields, layout, capacity))]
    fn _checked(
        _cls: &Bound<'_, PyType>,
        fields: usize,
        layout: Layout,
        capacity: usize,
    ) -> PyResult<Self> {
        let shape = layout.shape();
        let length = fields
            .checked_mul(shape.size())
            .and_then(|slots| slots.checked_add(shape.header_size()))
            .ok_or_else(memory_error)?;

        Self::create(shape, length, capacity)
    }

    /// Returns ``values`` as elements of ``type_code``, as
    /// ``tafla.elements.as_elements()`` does, for ``TableBuilder``, which
    /// converts an array when it's set: an exact list or tuple of ints,
    /// floats and bools natively, as the array setters write one, into new
    /// bytes, and anything else, or elements that don't convert, as
    /// ``as_elements()`` does, with its errors.
    #[staticmethod]
    fn _as_elements<'py>(
        type_code: &Bound<'py, PyAny>,
        values: &Bound<'py, PyAny>,
    ) -> PyResult<Bound<'py, PyAny>> {
        let py = values.py();
        let convert = || objects(py)?.as_elements.bind(py).call1((type_code, values));

        // The codes of the array setters other than float16s', which
        // as_elements() converts as array() does, unlike the setter
        let code = type_code
            .cast::<PyString>()
            .ok()
            .and_then(|code| code.to_str().ok())
            .filter(|code| code.len() == 1 && "bBhHiIqQfd".contains(*code))
            .and_then(|code| code.chars().next());
        let Some(code) = code else {
            return convert();
        };
        elements::builder_elements(values, code, convert)
    }

    /// Returns ``values`` as float16s, as
    /// ``tafla.elements.as_float16_elements()`` does, for ``TableBuilder``,
    /// converting an exact list or tuple of ints, floats and bools natively,
    /// as ``_as_elements()`` does.
    #[staticmethod]
    fn _as_float16_elements<'py>(values: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = values.py();
        elements::builder_elements(values, 'e', || {
            objects(py)?.as_float16_elements.bind(py).call1((values,))
        })
    }

    /// Returns the bytes of an array of bools, as
    /// ``tafla.elements.bool_bytes()`` does, for ``TableBuilder``, converting
    /// an exact list or tuple of bools natively, as ``_as_elements()`` does.
    #[staticmethod]
    fn _bool_bytes<'py>(values: &Bound<'py, PyAny>) -> PyResult<Bound<'py, PyAny>> {
        let py = values.py();
        elements::builder_elements(values, '?', || {
            objects(py)?.bool_bytes.bind(py).call1((values,))
        })
    }

    /// Returns a view of the table's bytes, without copying them. While
    /// it's held, a field that would change their length raises
    /// ``BufferError``, as a ``bytearray``'s does. ``memoryview(writer)``
    /// returns the same view.
    ///
    /// Raises ``BuildError`` if the table is longer than its layout addresses.
    fn bytes<'py>(slf: &Bound<'py, Self>) -> PyResult<Bound<'py, PyAny>> {
        // Exports the bytes through __getbuffer__, which finishes the header
        unsafe {
            Bound::from_owned_ptr_or_err(slf.py(), ffi::PyMemoryView_FromObject(slf.as_ptr()))
        }
    }

    /// Exports the table's bytes, as ``bytes()`` returns them, writing its
    /// length in the header first, and freezes their length until the
    /// buffer is released
    unsafe fn __getbuffer__(
        slf: Bound<'_, Self>,
        view: *mut ffi::Py_buffer,
        flags: c_int,
    ) -> PyResult<()> {
        let py = slf.py();
        let mut writer = slf.try_borrow_mut()?;
        let len = writer.len();
        if len > writer.max_length() {
            return Err(writer.too_long(len));
        }
        // The header holds the length's slot, unless a table of a wider
        // offset type hasn't ended, whose slot the bytes may be shorter than
        if writer.sized {
            writer.set_slot(Some(0), len)?;
        }

        let buffer = writer.data.pointer.as_ptr().cast();
        if unsafe {
            ffi::PyBuffer_FillInfo(view, slf.as_ptr(), buffer, len.cast_signed(), 0, flags)
        } != 0
        {
            return Err(PyErr::fetch(py));
        }
        writer.data.exports += 1;
        Ok(())
    }

    /// Releases a buffer that ``__getbuffer__()`` exported. A release that
    /// can't borrow the writer, since another thread's call is using it,
    /// leaves the length frozen, which is safe.
    unsafe fn __releasebuffer__(mut slf: PyRefMut<'_, Self>, _view: *mut ffi::Py_buffer) {
        slf.data.exports = slf.data.exports.saturating_sub(1);
    }

    /// Writes a table that was written already, from its bytes as they are,
    /// in place of the fields that ``start_table()`` and ``end_table()``
    /// would enclose. ``TableBuilder`` copies the tables that it can't write
    /// in place with it.
    fn _copy_table(&mut self, table: &Bound<'_, PyAny>) -> PyResult<()> {
        with_bytes(table, |bytes| self.data.extend_from_slice(bytes))
    }

    /// Starts the fields of a nested table or vector item of ``fields``
    /// fields, after its parent's ``set_table()`` or ``set_vector()``, and
    /// returns the parent's start, which ``end_table()`` takes back.
    ///
    /// Raises ``BuildError`` if the table's slots alone are longer than the
    /// layout addresses, as the constructor raises for the root's header,
    /// rather than allocating them.
    fn start_table(&mut self, fields: usize) -> PyResult<usize> {
        self.start(fields)
    }

    /// Starts the fields of a nested table or vector item as
    /// ``start_table()`` does, for a table of ``offset_type``, which may be
    /// another than its parent's: its offsets, counts and item ends, and
    /// those of the tables that ``start_table()`` starts within it, are of
    /// that offset type until ``end_table_with_offset_type()`` ends it. It
    /// returns the parent's start and offset type, which that call takes
    /// back. The parent's own slots keep its offset type: the table's offset
    /// from ``set_table()``, and its end from ``set_item_end()``. The
    /// writer's offset type is the table's until that call, which
    /// ``bytes()`` follows.
    ///
    /// The writer has no sizer, so a setter raises ``BuildError`` when an
    /// offset, count or item end doesn't fit in ``offset_type``, and
    /// ``end_table_with_offset_type()`` when the table's last field makes it
    /// longer than ``offset_type`` addresses. The error holds the length of
    /// this table rather than the message's, and its offset type.
    ///
    /// Raises ``ValueError`` if ``offset_type`` isn't ``"uint8"``,
    /// ``"uint16"`` or ``"uint32"``, and ``BuildError`` if the table's slots
    /// alone are longer than it addresses.
    fn start_table_with_offset_type(
        &mut self,
        fields: usize,
        offset_type: OffsetTypeName,
    ) -> PyResult<(usize, usize, usize)> {
        let (parent, origin) = self.use_offset_type(offset_type.0);
        Ok((self.start(fields)?, parent.size(), origin))
    }

    /// Ends the fields of the table that
    /// ``start_table_with_offset_type()`` started, and restores its parent's
    /// offset type.
    ///
    /// Raises ``BuildError`` if the table is longer than its offset type
    /// addresses, which only its last field's bytes can make it, since each
    /// setter checks the offset or count that it writes.
    fn end_table_with_offset_type(&mut self, parent: (usize, usize, usize)) -> PyResult<()> {
        let (table, size, origin) = parent;
        let offset_type = match size {
            1 => OffsetType::Uint8,
            2 => OffsetType::Uint16,
            4 => OffsetType::Uint32,
            _ => return Err(PyValueError::new_err("The parent has no offset type")),
        };

        self.restore_offset_type((offset_type, origin))?;
        self.end(table);
        Ok(())
    }

    /// Ends the fields of the table that ``start_table()`` started
    const fn end_table(&mut self, parent: usize) {
        self.end(parent);
    }

    /// Writes the leading fields that ``fields`` describes, from their
    /// ``values`` in order, with a nested table's values in place of it, and
    /// ``string`` when they end with a string, as their setters would. It's
    /// called first, after the constructor or ``start_table()``, in place of
    /// those fields' setters, and the table's other fields follow with
    /// theirs.
    #[pyo3(signature = (fields, values, string = None))]
    fn set_fields(
        &mut self,
        fields: &Bound<'_, FixedFields>,
        values: &Bound<'_, PyAny>,
        string: Option<&Bound<'_, PyString>>,
    ) -> PyResult<()> {
        let fields = fields.get();
        let plan = fields.plan(self.size())?;
        let values = Self::fixed_values(values)?;

        let start = self.slots.min(self.len());
        if self.write_fixed(plan, start, &values, values.len(), string)? {
            return Ok(());
        }

        let mut values = Values::all(&values);
        self.set_each(fields.description(), &mut values, string)
    }

    /// Writes a table of only the fields that ``fields`` describes, a
    /// message's, in the layout that it was created with, from their
    /// ``values`` as ``set_fields()`` takes them, and ``string`` when they
    /// end with one, and returns its bytes, in one call. They're the bytes
    /// that ``TableWriter(fields, layout)``, ``set_fields()`` and ``bytes()``
    /// write, and it raises as they do.
    ///
    /// Raises ``TypeError`` if ``fields`` has no layout, as a nested table's
    /// doesn't.
    ///
    /// Generated code calls it to write a message of only such fields.
    #[staticmethod]
    #[pyo3(signature = (fields, values, string = None))]
    fn write_fields<'py>(
        fields: &Bound<'py, FixedFields>,
        values: &Bound<'py, PyAny>,
        string: Option<&Bound<'py, PyString>>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let py = fields.py();
        let fixed = fields.get();
        let shape = fixed.shape()?;
        let tuple = Self::fixed_values(values)?;
        if let Some(bytes) = pack_message(fixed, shape, &tuple, string)? {
            return Ok(bytes);
        }

        // The writer's calls, which raise for what doesn't fit
        let length = header_length(shape, fixed.description().fields)?;
        let writer = Bound::new(py, Self::create(shape, length, length)?)?;
        writer.borrow_mut().set_fields(fields, &tuple, string)?;
        let view = Self::bytes(&writer)?;
        unsafe {
            Ok(
                Bound::from_owned_ptr_or_err(py, ffi::PyBytes_FromObject(view.as_ptr()))?
                    .cast_into_unchecked(),
            )
        }
    }

    /// Writes a nested table whose fields ``fields`` describes whole, from
    /// their ``values`` as ``set_fields()`` takes them, in place of
    /// ``start_table()``, their setters and ``end_table()``: after its
    /// parent's ``set_table()``, or as a vector item before its
    /// ``set_item_end()``.
    #[pyo3(signature = (fields, values, string = None))]
    fn write_table(
        &mut self,
        fields: &Bound<'_, FixedFields>,
        values: &Bound<'_, PyAny>,
        string: Option<&Bound<'_, PyString>>,
    ) -> PyResult<()> {
        let values = Self::fixed_values(values)?;
        self.write_item(fields.get(), &values, values.len(), string)
    }

    /// Writes a nested table of the fields that ``fields`` describes and the
    /// arrays after them, which are all its fields, from the fixed fields'
    /// values, as ``write_table()`` takes them, followed by each array, in
    /// place of ``start_table()``, their setters and ``end_table()``, and
    /// raises what they raise.
    fn write_array_table(
        &mut self,
        fields: &Bound<'_, FixedFields>,
        values: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let values = Self::fixed_values(values)?;
        self.write_arrays(fields.get(), &values)
    }

    /// Writes a nested table whose fields ``fields`` describes whole, as
    /// ``write_table()`` does, for a table of the offset type of the layout
    /// that ``fields`` was created with, which may be another than its
    /// parent's: in place of ``start_table_with_offset_type()``,
    /// ``set_fields()`` and ``end_table_with_offset_type()``. It writes the
    /// bytes that they write, and raises ``BuildError`` as they do, for a
    /// table longer than its offset type addresses, with that table's
    /// length and offset type. The writer's offset type is its parent's
    /// again when it returns.
    ///
    /// Raises ``TypeError`` if the layout of ``fields`` has a header, which
    /// only a message's has. Fields without a layout are a table of this
    /// table's offset type, as ``write_table()`` writes them, but checked
    /// against it.
    ///
    /// Generated code calls it to write such a table of an offset type of
    /// its own.
    #[pyo3(signature = (fields, values, string = None))]
    fn write_table_with_offset_type(
        &mut self,
        fields: &Bound<'_, FixedFields>,
        values: &Bound<'_, PyAny>,
        string: Option<&Bound<'_, PyString>>,
    ) -> PyResult<()> {
        let fields = fields.get();
        let offset_type = fields.item_offset_type(self.offset_type)?;
        let values = Self::fixed_values(values)?;

        let parent = self.use_offset_type(offset_type);
        self.write_item(fields, &values, values.len(), string)?;
        self.restore_offset_type(parent)
    }

    /// Writes a nested table of the fields that ``fields`` describes and
    /// the arrays after them, as ``write_array_table()`` does, for a table
    /// of the offset type of the layout that ``fields`` was created with,
    /// which may be another than its parent's: in place of
    /// ``start_table_with_offset_type()``, the fields' setters and
    /// ``end_table_with_offset_type()``. It writes the bytes that they
    /// write, and raises what they raise: ``BuildError`` for an offset or
    /// count that doesn't fit the table's offset type, or for a last array
    /// that makes the table longer than it addresses, with that table's
    /// length and offset type. The writer's offset type is its parent's
    /// again when it returns, and the table's when it raises.
    ///
    /// Raises ``TypeError`` if the layout of ``fields`` has a header.
    ///
    /// Generated code calls it to write such a table of an offset type of
    /// its own.
    fn write_array_table_with_offset_type(
        &mut self,
        fields: &Bound<'_, FixedFields>,
        values: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let fields = fields.get();
        let offset_type = fields.item_offset_type(self.offset_type)?;
        let values = Self::fixed_values(values)?;

        let parent = self.use_offset_type(offset_type);
        self.write_arrays(fields, &values)?;
        self.restore_offset_type(parent)
    }

    /// Writes an array of bools as a ``uint8`` array: 1 for each value
    /// that's true, as ``bool()`` takes it, and 0 for each that's false. A
    /// value whose truth can't be taken raises its error, before anything
    /// is written.
    fn set_bool_array(&mut self, index: usize, values: &Bound<'_, PyAny>) -> PyResult<()> {
        // An exact list or tuple of bools by a loop, straight into the bytes:
        // writing 1,000 took 0.85 µs, writer included, where bool_bytes()'s
        // Struct, whose bytes set_uint8_array() then copied, took 4.2 µs, in
        // CPython 3.15
        if self.set_sequence(index, '?', 1, values)? {
            return Ok(());
        }

        // Any other values, whose truth may run Python code, as the
        // pure-Python runtime converts them
        let py = values.py();
        let elements = objects(py)?.bool_bytes.bind(py).call1((values,))?;
        with_bytes(&elements, |elements| {
            self.start_array(index, elements.len(), elements.len(), 1)?;
            self.data.extend_from_slice(elements)
        })
    }

    /// Writes ``string`` as UTF-8. Raises ``UnicodeEncodeError``, a
    /// ``ValueError``, if it has a lone surrogate, which UTF-8 can't encode.
    fn set_string(&mut self, index: usize, string: &Bound<'_, PyString>) -> PyResult<()> {
        let encoded = utf8(string)?;
        self.set_string_at(index, encoded)
    }

    /// Writes a string that's encoded as UTF-8 already, as ``set_string()``
    /// writes it. ``TableBuilder`` encodes a string outside ASCII when it's
    /// set, to count its bytes, and writes them with it.
    fn _set_encoded_string(&mut self, index: usize, encoded: &Bound<'_, PyAny>) -> PyResult<()> {
        with_bytes(encoded, |bytes| self.set_string_at(index, bytes))
    }

    /// Writes a vector of strings: its count, the end of each string from
    /// the vector's position, and then each string as UTF-8, one after
    /// another, which lets readers find any string without reading the
    /// others.
    ///
    /// Raises ``UnicodeEncodeError``, a ``ValueError``, if a string has a
    /// lone surrogate, which UTF-8 can't encode, ``TypeError`` for a
    /// ``str``, which is a sequence of its characters, and ``ValueError`` if
    /// iterating ``strings`` gives more or fewer than their ``len()``, each
    /// having written nothing.
    fn set_string_vector(&mut self, index: usize, strings: &Bound<'_, PyAny>) -> PyResult<()> {
        if strings.is_instance_of::<PyString>() {
            return Err(PyTypeError::new_err(STR_VECTOR_MESSAGE));
        }

        // Each string is checked and encoded in order, which raises the
        // error of the first that can't be, as the pure-Python runtime's
        // encoding does. CPython keeps the UTF-8 of a string outside ASCII
        // with it, so that it's encoded once.
        let mut items = Vec::new();
        let mut byte_length = 0_usize;
        for item in strings.try_iter()? {
            let string = item?.cast_into::<PyString>()?;
            byte_length = byte_length.saturating_add(utf8(&string)?.len());
            items.push(string);
        }
        check_items(strings.len()?, items.len())?;

        let encoded = items.iter().map(utf8).collect::<PyResult<Vec<_>>>()?;
        self.set_strings_at(index, &encoded, byte_length)
    }

    /// Writes a vector of strings that are encoded as UTF-8 already, as
    /// ``set_string_vector()`` writes it. ``TableBuilder`` encodes strings
    /// outside ASCII when they're set, to count their bytes, and writes them
    /// with it, as ``_set_encoded_string()`` writes a string.
    fn _set_encoded_string_vector(
        &mut self,
        index: usize,
        strings: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let mut items = Vec::new();
        let mut byte_length = 0_usize;
        for item in strings.try_iter()? {
            let bytes = item?.cast_into::<PyBytes>()?;
            byte_length = byte_length.saturating_add(bytes.as_bytes().len());
            items.push(bytes);
        }
        check_items(strings.len()?, items.len())?;

        let encoded: Vec<&[u8]> = items.iter().map(PyBytesMethods::as_bytes).collect();
        self.set_strings_at(index, &encoded, byte_length)
    }

    /// Writes field ``index`` as absent: an offset of 0 and no value, which
    /// a reader finds by comparing the field's offset, from
    /// ``TableReader.root_offset()``, with 0, or one from ``field_offset()``
    /// with the nested table's position, before it reads the field. Only a
    /// format whose readers make that check for the field, such as code that
    /// tafla-gen generates from a schema that declares it optional, can leave
    /// it out.
    fn set_absent(&mut self, index: usize) -> PyResult<()> {
        // The slots are zeros until they're written, but 0 is written as any
        // offset is, so that an index outside the table raises as it does
        // for the other setters
        self.set_slot(self.slot_of(index), 0)
    }

    /// Writes a struct field from its bytes: its scalars, little-endian, one
    /// after another, without padding. A ``struct.Struct`` with a ``<`` format
    /// packs them.
    fn set_struct(&mut self, index: usize, data: &Bound<'_, PyAny>) -> PyResult<()> {
        self.set_struct_at(index, data)
    }

    /// Writes an array of structs of ``size`` bytes each, from their bytes
    /// one after another, padded so that they start at a multiple of
    /// ``alignment`` from the start of the table.
    ///
    /// Raises ``BuildError`` if ``size`` is less than 1 or ``data`` isn't a
    /// whole number of structs, and ``ValueError`` if ``alignment`` isn't 1,
    /// 2, 4 or 8.
    fn set_struct_array(
        &mut self,
        index: usize,
        data: &Bound<'_, PyAny>,
        size: usize,
        alignment: usize,
    ) -> PyResult<()> {
        // Any buffer, as memoryview() takes it to count its bytes, which must
        // be C-contiguous to be written
        with_buffer(data, ffi::PyBUF_FULL_RO, |view| {
            let byte_length = view.len.unsigned_abs();
            let count = crate::elements::struct_count(data.py(), byte_length, size)?;
            let alignment = self::alignment(alignment)?;

            self.start_array(index, count, byte_length, alignment)?;
            if unsafe { ffi::PyBuffer_IsContiguous(view, C_ORDER) } == 0 {
                return Err(crate::python::not_contiguous());
            }
            self.data
                .extend_from_slice(unsafe { crate::python::buffer_bytes(view) })
        })
    }

    /// Writes the offset of a nested table, padded to start at a multiple
    /// of ``alignment``, whose fields then follow between ``start_table()``
    /// and ``end_table()``.
    ///
    /// Raises ``ValueError`` if ``alignment`` isn't 1, 2, 4 or 8.
    fn set_table(&mut self, index: usize, alignment: usize) -> PyResult<()> {
        let alignment = self::alignment(alignment)?;
        self.set_table_at(index, alignment)
    }

    /// Writes the offset and count of a vector of ``count`` tables, whose
    /// items then follow, each between ``start_table()`` and ``end_table()``
    /// and then ``set_item_end()``. Returns the vector's position, which
    /// ``set_item_end()`` takes.
    fn set_vector(&mut self, index: usize, count: usize) -> PyResult<usize> {
        self.start_vector(index, count)
    }

    /// Writes the offset and count of a vector of ``count`` tables as
    /// ``set_vector()`` does, for a vector whose items each start at a
    /// multiple of ``alignment`` from the start of the table that holds it,
    /// so that the arrays of every item can be read in place. Each item is
    /// then followed by ``set_item_end_aligned()`` rather than
    /// ``set_item_end()``. Returns the vector's position, which that call
    /// takes.
    ///
    /// It pads before the count, so that the first item, which follows the
    /// count and the ``count`` ends, is aligned, and writes no padding for
    /// an empty vector. The writer has no sizer to count the padding with,
    /// as the other runtimes' ``add_vector()`` and ``add_table()`` do: it
    /// appends the zeros, here and in ``set_item_end_aligned()``, and
    /// checks the offsets, ends and lengths that follow them as it checks
    /// any other, so padding that makes the table too long for its offset
    /// type raises ``BuildError`` from the call whose value doesn't fit.
    ///
    /// Raises ``ValueError`` if ``alignment`` isn't 1, 2, 4 or 8. An
    /// alignment of 1 writes what ``set_vector()`` does.
    fn set_vector_aligned(
        &mut self,
        index: usize,
        count: usize,
        alignment: usize,
    ) -> PyResult<usize> {
        let alignment = self::alignment(alignment)?;
        if count > 0 {
            // A count whose ends wrap fits no offset type, which
            // start_vector() raises for
            let ends = count.wrapping_add(1).wrapping_mul(self.size());
            self.pad(self.len().wrapping_add(ends), alignment)?;
        }

        self.start_vector(index, count)
    }

    /// Writes the end of item ``item`` of a vector of ``count`` items that
    /// ``set_vector_aligned()`` started, which was just written, after the
    /// zeros that pad the next item to ``alignment``, so that the end is
    /// where the next item starts. The last item is followed by no padding.
    ///
    /// Raises ``ValueError`` if ``alignment`` isn't 1, 2, 4 or 8.
    fn set_item_end_aligned(
        &mut self,
        vector: usize,
        item: usize,
        count: usize,
        alignment: usize,
    ) -> PyResult<()> {
        let alignment = self::alignment(alignment)?;
        if item.saturating_add(1) < count {
            self.pad(self.len(), alignment)?;
        }

        self.set_item_end(vector, item)
    }

    /// Writes the end of item ``item`` of the vector, which was just
    /// written
    fn set_item_end(&mut self, vector: usize, item: usize) -> PyResult<()> {
        let position = item
            .checked_add(1)
            .and_then(|end| end.checked_mul(self.size()))
            .and_then(|slot| slot.checked_add(vector));
        // A vector past the end, which only one that set_vector() didn't
        // return gives, wraps to an end that no offset type holds
        self.set_slot(position, self.len().wrapping_sub(vector))
    }

    /// Writes field ``index`` as a vector of tables whose fields ``fields``
    /// describes whole, one for each of ``items``, as ``set_vector()``,
    /// ``write_table()`` for each item and ``set_item_end()`` write it. Each
    /// item is a table's values as ``write_table()`` takes them, followed by
    /// its string when ``fields`` ends with one: the tuple that
    /// ``TableReader.get_fields()`` returns.
    ///
    /// Raises ``ValueError`` if iterating ``items`` gives more or fewer than
    /// their ``len()``, after which the table is undefined.
    ///
    /// Items whose ``fields`` has a layout are tables of its offset type,
    /// which each item is checked against as
    /// ``end_table_with_offset_type()`` checks it, while the vector's count
    /// and ends are of this table's.
    ///
    /// Generated code calls it to write a vector of such tables.
    fn set_vector_tables(
        &mut self,
        index: usize,
        fields: &Bound<'_, FixedFields>,
        items: &Bound<'_, PyAny>,
    ) -> PyResult<()> {
        let length = items.len()?;
        let vector = self.start_vector(index, length)?;
        let fields = fields.get();
        let has_string = fields.description().string;
        // Items of another offset type than the table's, which each is
        // checked against, as end_table_with_offset_type() checks it
        let offset_type = fields.item_offset_type(self.offset_type)?;
        let bounded = offset_type != self.offset_type;

        let mut iterated = 0;
        for (item, values) in items.try_iter()?.enumerate() {
            iterated = item + 1;
            if bounded {
                let parent = self.use_offset_type(offset_type);
                self.write_vector_item(fields, &values?, has_string)?;
                self.restore_offset_type(parent)?;
            } else {
                self.write_vector_item(fields, &values?, has_string)?;
            }

            let position = vector + (item + 1) * self.size();
            self.set_slot(Some(position), self.len() - vector)?;
        }

        // A sequence whose len() isn't its number of items has ends over its
        // items, or ends left at 0, and the table is undefined
        if iterated != length {
            return Err(PyValueError::new_err(format!(
                "The items' len() is {length}, but iterating them gave {iterated}"
            )));
        }
        Ok(())
    }
}

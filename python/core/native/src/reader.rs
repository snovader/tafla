use std::ops::Range;

use pyo3::exceptions::{PyIndexError, PyOverflowError, PyTypeError};
use pyo3::prelude::*;
use pyo3::sync::PyOnceLock;
use pyo3::types::{PyInt, PyList, PyMemoryView, PySlice, PyString, PyTuple};
use pyo3::{ffi, intern};

use crate::elements::check_struct_size;
use crate::fixed_fields::{FixedFields, Plan};
use crate::layout::{Layout, Shape, shape_of};
use crate::little_endian_host;
use crate::python::{
    contiguous_error, core_error, invalid_utf8, item_ends_before_start, objects, out_of_range,
    with_buffer,
};
use crate::string_vector::StringVector;
use crate::values;

/// Extracts a position, field index, count or size. The signed conversion
/// handles small ints faster and calls `__index__()` itself, saving a type
/// check through the stable ABI on every argument.
#[inline]
fn extract_position(object: &Bound<'_, PyAny>) -> PyResult<usize> {
    // Both overflow and an exception return -1, which also fails the
    // conversion to usize.
    let mut overflow = 0;
    let value = unsafe { ffi::PyLong_AsLongLongAndOverflow(object.as_ptr(), &raw mut overflow) };
    if let Ok(value) = usize::try_from(value) {
        return Ok(value);
    }
    position_fallback(object)
}

// Keep this out of line so the common case inlines into each PyO3 wrapper.
#[cold]
fn position_fallback(object: &Bound<'_, PyAny>) -> PyResult<usize> {
    if let Some(error) = PyErr::take(object.py()) {
        return Err(error);
    }

    // An int beyond i64 may still fit in usize. Let PyO3 handle the full
    // range and its errors, but never call another object's __index__ twice.
    if object.is_instance_of::<PyInt>() {
        return object.extract();
    }
    Err(PyOverflowError::new_err("position out of range"))
}

/// The index of a vector's item, which callers give as any int, as they
/// give a sequence's. One beyond an `isize` is clamped to it, which lies
/// outside any vector, so that the getter raises `IndexError` once it has
/// read the vector, as for any index outside it. Anything but an int raises
/// `TypeError`.
#[derive(Clone, Copy)]
pub struct ItemIndex(pub isize);

impl<'a, 'py> FromPyObject<'a, 'py> for ItemIndex {
    type Error = PyErr;

    #[inline]
    fn extract(object: Borrowed<'a, 'py, PyAny>) -> PyResult<Self> {
        let index = unsafe { ffi::PyNumber_AsSsize_t(object.as_ptr(), std::ptr::null_mut()) };
        if index == -1
            && let Some(error) = PyErr::take(object.py())
        {
            return Err(error);
        }
        Ok(Self(index))
    }
}

/// The buffer that a `TableReader` reads, held while it lives. It's requested
/// as plain bytes, which C-contiguous buffers of any shape and format export,
/// and which leaves the request without pointers into itself, so it can move.
struct Held(ffi::Py_buffer);

// SAFETY: the exporter keeps the bytes in place until the buffer is released,
// and reads of them stay within its length, from any thread. Python code that
// writes to them as they're read races, as it would with a memoryview.
unsafe impl Send for Held {}
unsafe impl Sync for Held {}

impl Drop for Held {
    fn drop(&mut self) {
        // The TableReader is dropped by its deallocation, with the thread
        // attached
        unsafe { ffi::PyBuffer_Release(&raw mut self.0) };
    }
}

/// Reads a table within the supplied bytes, in the table layout it was
/// written in, whose multi-byte values are little-endian. Array reads return
/// views of the bytes on a little-endian host, whatever their alignment, and
/// copies in the host's byte order on a big-endian host, but
/// ``get_bool_array()``, which reads bools into a list.
///
/// Every read checks that it stays within the bytes and raises ``DecodeError``
/// otherwise, at any position from 0 to ``sys.maxsize``. The bytes must be
/// C-contiguous, and bytes that aren't raise ``TypeError``.
///
/// Tables are written with ``TableBuilder``, whose ``finalize()`` returns a
/// ``TableReader`` that reads the table, or with ``TableWriter``.
#[pyclass(frozen, module = "tafla._native", name = "TableReader")]
pub struct TableReader {
    held: Held,
    shape: Shape,
    /// The view of the bytes that `bytes()` returns and reads slice, created
    /// when first used. Bytes given as a memoryview are held through a view
    /// of its own, which it is when it's of bytes.
    view: PyOnceLock<Py<PyAny>>,
}

impl TableReader {
    /// The bytes, which no Python code may run while they're borrowed, so
    /// that nothing changes them
    #[inline]
    fn bytes_slice(&self) -> &[u8] {
        unsafe { crate::python::buffer_bytes(&self.held.0) }
    }

    #[inline]
    fn available(&self) -> usize {
        self.bytes_slice().len()
    }

    #[inline]
    fn core(&self) -> tafla::TableReader<'_> {
        tafla::TableReader::new(self.bytes_slice(), self.shape.core())
    }

    #[inline]
    pub(crate) const fn offset_size(&self) -> usize {
        self.shape.size()
    }

    /// Reads the length or offset at `position`
    #[inline]
    fn read_size(&self, py: Python<'_>, position: usize) -> PyResult<usize> {
        let core = self.core();
        let read = match self.offset_size() {
            1 => core.get_u8(position).map(usize::from),
            2 => core.get_u16(position).map(usize::from),
            _ => core.get_u32(position).map(|size| size as usize),
        };
        read.map_err(|error| core_error(py, &error))
    }

    /// The view of the bytes, as a one-dimensional view of bytes
    fn view<'py>(&self, py: Python<'py>) -> PyResult<&Bound<'py, PyAny>> {
        self.view
            .get_or_try_init(py, || -> PyResult<Py<PyAny>> {
                let source = unsafe { Bound::from_borrowed_ptr(py, self.held.0.obj) };
                Ok(byte_view(source)?.unbind())
            })
            .map(|view| view.bind(py))
    }

    /// A view of the bytes from `start` to `end`
    #[inline]
    fn slice<'py>(&self, py: Python<'py>, start: usize, end: usize) -> PyResult<Bound<'py, PyAny>> {
        let slice = PySlice::new(py, start.cast_signed(), end.cast_signed(), 1);
        self.view(py)?.get_item(slice)
    }

    /// The position in the bytes of `bytes`, which lie within them
    #[inline]
    fn offset_of(&self, bytes: &[u8]) -> usize {
        bytes.as_ptr().addr() - self.held.0.buf.addr()
    }

    /// A view of the elements of `bytes` in the host's byte order, from
    /// little-endian ones: a view of the bytes on a little-endian host, and a
    /// copy on a big-endian host
    fn elements<'py>(
        &self,
        py: Python<'py>,
        code: &Bound<'py, PyString>,
        start: usize,
        end: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let view = self.slice(py, start, end)?;
        if little_endian_host() {
            return view.call_method1(intern!(py, "cast"), (code,));
        }

        // Float16s, which the array module has only from Python 3.15, are
        // swapped as uint16s, and then viewed as float16s
        let float16 = code.to_cow()? == "e";
        let array_code = if float16 { intern!(py, "H") } else { code };
        let swapped = objects(py)?.array.bind(py).call1((array_code,))?;
        swapped.call_method1(intern!(py, "frombytes"), (view,))?;
        swapped.call_method0(intern!(py, "byteswap"))?;
        let elements = unsafe {
            Bound::from_owned_ptr_or_err(py, ffi::PyMemoryView_FromObject(swapped.as_ptr()))?
        };
        if float16 {
            let bytes = elements.call_method1(intern!(py, "cast"), ("B",))?;
            return bytes.call_method1(intern!(py, "cast"), (code,));
        }
        Ok(elements)
    }

    fn array<'py>(
        &self,
        py: Python<'py>,
        position: usize,
        code: &Bound<'py, PyString>,
        item_size: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let bytes = self
            .core()
            .get_struct_array(position, item_size)
            .map_err(|error| core_error(py, &error))?;
        let start = self.offset_of(bytes);

        self.elements(py, code, start, start + bytes.len())
    }

    /// The bytes of item `index` of the vector of `count` items at
    /// `position`, which `get_vector_length()` returned, from its end and
    /// the end of the item before it. Raises `IndexError` if `index` isn't
    /// from 0 to below `count`, as generated code's `__getitem__()` leaves
    /// an index from the end that's before the first item.
    pub(crate) fn item(
        &self,
        py: Python<'_>,
        position: usize,
        count: usize,
        index: isize,
    ) -> PyResult<&[u8]> {
        let vector = self
            .core()
            .get_vector(position)
            .map_err(|error| core_error(py, &error))?;
        let item = usize::try_from(index)
            .ok()
            .filter(|&index| index < count)
            .and_then(|index| vector.get(index));
        let Some(item) = item else {
            return Err(PyIndexError::new_err(format!(
                "Item {index} is outside the vector of {count} at {position}"
            )));
        };
        item.map_err(|error| core_error(py, &error))
    }

    /// Decodes string `index` of the vector of `count` strings at
    /// `position`, as `item()` finds it
    pub(crate) fn string_item<'py>(
        &self,
        py: Python<'py>,
        position: usize,
        count: usize,
        index: isize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let bytes = self.item(py, position, count, index)?;
        decode_utf8(py, bytes, self.offset_of(bytes))
    }

    /// Reads every string of the vector of strings at `at`, as
    /// `get_strings()` reads them
    pub(crate) fn strings_at<'py>(
        &self,
        py: Python<'py>,
        at: usize,
    ) -> PyResult<Bound<'py, PyList>> {
        let vector = self
            .core()
            .get_vector(at)
            .map_err(|error| core_error(py, &error))?;

        // The list first, since creating it may run the garbage collector,
        // and with it Python code, which creating the strings doesn't. Each
        // string is decoded by CPython, which checks it as UTF-8 on its own,
        // from the bounds that the Rust runtime reads and checks one after
        // another.
        let list = unsafe {
            Bound::from_owned_ptr_or_err(py, ffi::PyList_New(vector.len().cast_signed()))?
                .cast_into_unchecked::<PyList>()
        };
        for (index, item) in vector.iter().enumerate() {
            let bytes = item.map_err(|error| core_error(py, &error))?;
            let string = decode_utf8(py, bytes, self.offset_of(bytes))?;
            list_set(&list, index, string)?;
        }

        Ok(list)
    }
}

/// Decodes `bytes`, a string at `start` in a reader's bytes, as UTF-8, or
/// raises the pure-Python runtime's `DecodeError` for them, whose cause is
/// the `UnicodeDecodeError`. Creating a `str` runs no Python code, so the
/// bytes stay borrowed.
#[inline]
fn decode_utf8<'py>(py: Python<'py>, bytes: &[u8], start: usize) -> PyResult<Bound<'py, PyAny>> {
    let string = unsafe {
        ffi::PyUnicode_DecodeUTF8(
            bytes.as_ptr().cast(),
            bytes.len().cast_signed(),
            c"strict".as_ptr(),
        )
    };
    if string.is_null() {
        return Err(string_error(py, start));
    }

    Ok(unsafe { Bound::from_owned_ptr(py, string) })
}

/// The error of a string of a vector of strings, at `start`, that isn't
/// valid UTF-8, whose `UnicodeDecodeError` `CPython` has just raised
#[cold]
fn string_error(py: Python<'_>, start: usize) -> PyErr {
    let cause = PyErr::fetch(py);
    let error = invalid_utf8(py, start);
    error.set_cause(py, Some(cause));
    error
}

/// The error of the vector item from `start` to `end`, from the vector's
/// `position`, that starts after it ends, or ends past the `available`
/// bytes
#[cold]
fn item_error(
    py: Python<'_>,
    position: usize,
    start: usize,
    end: usize,
    available: usize,
) -> PyErr {
    let from = position + start;
    if end < start {
        return item_ends_before_start(py, from, position + end);
    }
    out_of_range(py, from, end - start, available)
}

/// The bytes of `source`, held as plain bytes, or `TypeError` if they
/// aren't C-contiguous
fn hold(source: &Bound<'_, PyAny>) -> PyResult<Held> {
    let py = source.py();
    let mut held = std::mem::MaybeUninit::<ffi::Py_buffer>::uninit();
    if unsafe { ffi::PyObject_GetBuffer(source.as_ptr(), held.as_mut_ptr(), ffi::PyBUF_SIMPLE) }
        != 0
    {
        return Err(contiguous_error(py, PyErr::fetch(py)));
    }
    Ok(Held(unsafe { held.assume_init() }))
}

/// A one-dimensional view of the bytes of `source`, which a `TableReader`
/// holds, as the pure-Python runtime views them: `memoryview(source)`, cast
/// to bytes if it's of another format or shape. A memoryview is one that
/// the `TableReader` created of its own, which it views them through.
fn byte_view(source: Bound<'_, PyAny>) -> PyResult<Bound<'_, PyAny>> {
    let py = source.py();
    if source.is_exact_instance_of::<pyo3::types::PyBytes>()
        || source.is_exact_instance_of::<pyo3::types::PyByteArray>()
    {
        return unsafe {
            Bound::from_owned_ptr_or_err(py, ffi::PyMemoryView_FromObject(source.as_ptr()))
        };
    }

    let view = if source.is_exact_instance_of::<PyMemoryView>() {
        source
    } else {
        unsafe { Bound::from_owned_ptr_or_err(py, ffi::PyMemoryView_FromObject(source.as_ptr()))? }
    };

    let format = view.getattr(intern!(py, "format"))?;
    let ndim: usize = view.getattr(intern!(py, "ndim"))?.extract()?;
    if ndim == 1 && format.eq("B")? {
        return Ok(view);
    }
    view.call_method1(intern!(py, "cast"), ("B",))
}

macro_rules! scalar_getters {
    ($($name:ident: $core:ident -> $type:ty),* $(,)?) => {
        #[pymethods]
        impl TableReader {
            $(
                fn $name(
                    &self,
                    py: Python<'_>,
                    #[pyo3(from_py_with = extract_position)] position: usize,
                ) -> PyResult<$type> {
                    self.core().$core(position).map_err(|error| core_error(py, &error))
                }
            )*
        }
    };
}

scalar_getters!(
    get_int8: get_i8 -> i8,
    get_uint8: get_u8 -> u8,
    get_int16: get_i16 -> i16,
    get_uint16: get_u16 -> u16,
    get_int32: get_i32 -> i32,
    get_uint32: get_u32 -> u32,
    get_int64: get_i64 -> i64,
    get_uint64: get_u64 -> u64,
    get_float64: get_f64 -> f64,
);

macro_rules! array_getters {
    ($($name:ident: $code:literal, $size:literal),* $(,)?) => {
        #[pymethods]
        impl TableReader {
            $(
                /// Reads the array at ``position``: a view of the buffer on a
                /// little-endian host, and a copy on a big-endian host.
                fn $name<'py>(
                    &self,
                    py: Python<'py>,
                    #[pyo3(from_py_with = extract_position)] position: usize,
                ) -> PyResult<Bound<'py, PyAny>> {
                    self.array(py, position, intern!(py, $code), $size)
                }
            )*
        }
    };
}

array_getters!(
    get_int8_array: "b", 1,
    get_int16_array: "h", 2,
    get_uint16_array: "H", 2,
    get_int32_array: "i", 4,
    get_uint32_array: "I", 4,
    get_int64_array: "q", 8,
    get_uint64_array: "Q", 8,
    get_float16_array: "e", 2,
    get_float32_array: "f", 4,
    get_float64_array: "d", 8,
);

#[pymethods]
impl TableReader {
    /// Reads ``bytes`` in ``layout``, which must be the layout that the
    /// table was written in.
    ///
    /// Raises ``TypeError`` if ``bytes`` isn't C-contiguous, such as a slice
    /// with a step. Reads return views of the bytes, which a copy of them
    /// wouldn't be.
    #[new]
    #[pyo3(signature = (bytes, layout = None))]
    fn new(bytes: &Bound<'_, PyAny>, layout: Option<Layout>) -> PyResult<Self> {
        let py = bytes.py();

        // A memoryview is viewed by one of its own, as memoryview() views it,
        // so that its caller can release theirs while this reads its bytes
        let own;
        let source = if bytes.is_exact_instance_of::<PyMemoryView>() {
            own = unsafe {
                Bound::from_owned_ptr_or_err(py, ffi::PyMemoryView_FromObject(bytes.as_ptr()))?
            };
            &own
        } else {
            bytes
        };

        Ok(Self {
            held: hold(source)?,
            shape: shape_of(layout.as_ref()),
            view: PyOnceLock::new(),
        })
    }

    /// Returns the values of the fields that ``fields`` describes whole, a
    /// message's, of the message in ``data``, in the layout that ``fields``
    /// was created with, as ``TableReader(data, layout).get_fields(0,
    /// fields)`` returns them, or ``None`` as it does, without creating a
    /// ``TableReader``. It returns ``None`` too if ``version`` isn't the one
    /// that the header holds, for the reader's constructor to raise for.
    ///
    /// Raises ``TypeError`` if ``data`` isn't C-contiguous, if ``fields`` has
    /// no layout, as a nested table's doesn't, and if ``version`` is given
    /// for a layout without a version.
    ///
    /// Generated code calls it to read every field of a message of only such
    /// fields at once, without a reader.
    #[staticmethod]
    #[pyo3(signature = (data, fields, version = None))]
    fn read_fields<'py>(
        data: &Bound<'py, PyAny>,
        fields: &Bound<'_, FixedFields>,
        version: Option<&Bound<'py, PyAny>>,
    ) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let py = data.py();
        // The constructor's checks of the bytes, before the fields'
        let held = hold(data)?;
        let fixed = fields.get();
        let shape = fixed.shape()?;
        if version.is_some() && !shape.versioned() {
            return Err(PyTypeError::new_err("The table has no version"));
        }
        let reader = Self {
            held,
            shape,
            view: PyOnceLock::new(),
        };

        if let Some(version) = version {
            let layout = shape.core().with_version(0);
            let Ok(found) = tafla::TableReader::new(reader.bytes_slice(), layout).version() else {
                return Ok(None);
            };
            if !version.eq(found)? {
                return Ok(None);
            }
        }
        reader.fields_at(py, fixed.plan(shape.size())?, 0)
    }

    /// The offset size of the layout: the width in bytes of the table's
    /// offsets, counts and item ends, which a view of a vector compares with
    /// its items' to tell whether they're read in place
    #[pyo3(name = "offset_size")]
    const fn py_offset_size(&self) -> usize {
        self.offset_size()
    }

    fn bytes<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.view(py).cloned()
    }

    /// Returns the table's length: the one its header holds when the
    /// layout is sized, and otherwise the length of the buffer.
    ///
    /// Raises ``DecodeError`` if the layout is sized and the buffer is too
    /// short to hold the length.
    fn size(&self, py: Python<'_>) -> PyResult<usize> {
        self.core().size().map_err(|error| core_error(py, &error))
    }

    /// Returns the version that the table's header carries after its
    /// length. It's as wide as the header's other slots.
    ///
    /// Raises ``TypeError`` if the reader's layout isn't versioned.
    fn version(&self, py: Python<'_>) -> PyResult<u32> {
        if !self.shape.versioned() {
            return Err(PyTypeError::new_err("The table has no version"));
        }
        tafla::TableReader::new(self.bytes_slice(), self.shape.core().with_version(0))
            .version()
            .map_err(|error| core_error(py, &error))
    }

    /// Returns the position of field ``index`` of the root table.
    fn root_offset(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = extract_position)] index: usize,
    ) -> PyResult<usize> {
        // Rust's layout here has no version, whose slot the header holds
        let slot = index
            .saturating_mul(self.offset_size())
            .saturating_add(self.shape.header_size());
        self.read_size(py, slot)
    }

    /// Returns the position of field ``index`` of a nested table, which has
    /// no header and stores its field offsets from its own start.
    /// ``table_position`` is the nested table's position, which is the offset
    /// of the field that holds it.
    fn field_offset(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = extract_position)] table_position: usize,
        #[pyo3(from_py_with = extract_position)] index: usize,
    ) -> PyResult<usize> {
        self.core()
            .field_offset(table_position, index)
            .map_err(|error| core_error(py, &error))
    }

    /// Reads the float16 at ``position``, widened exactly to a float, as
    /// ``struct`` widens it.
    fn get_float16(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = extract_position)] position: usize,
    ) -> PyResult<f64> {
        let bits = self
            .core()
            .get_u16(position)
            .map_err(|error| core_error(py, &error))?;
        values::read_f16(py, bits.to_le_bytes())
    }

    fn get_float32(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = extract_position)] position: usize,
    ) -> PyResult<f64> {
        let bits = self
            .core()
            .get_u32(position)
            .map_err(|error| core_error(py, &error))?;
        values::read_f32(py, bits.to_le_bytes())
    }

    /// Reads the array at ``position``, as a view of the buffer.
    fn get_uint8_array<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let bytes = self
            .core()
            .get_u8_array(position)
            .map_err(|error| core_error(py, &error))?;
        let start = self.offset_of(bytes);

        self.slice(py, start, start + bytes.len())
    }

    /// Reads the array of bools at ``position``, a ``uint8`` array whose
    /// bytes are true when they aren't 0, into a new list.
    /// ``get_uint8_array()`` reads the same bytes in place.
    fn get_bool_array<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
    ) -> PyResult<Bound<'py, PyList>> {
        let (start, length) = self
            .core()
            .get_u8_array(position)
            .map(|bytes| (self.offset_of(bytes), bytes.len()))
            .map_err(|error| core_error(py, &error))?;

        // A loop fills the list with True and False, which took 1.0 µs for
        // 1,000 bools, where a Struct's unpack of the bytes' view took 3.3 µs
        // and list(map(bool, view)) 17.6 µs, in CPython 3.15. The list is
        // created before the bytes are read, since creating it may run the
        // garbage collector, and with it Python code, and True and False
        // create no objects.
        let list = unsafe {
            Bound::from_owned_ptr_or_err(py, ffi::PyList_New(length.cast_signed()))?
                .cast_into_unchecked::<PyList>()
        };
        for (index, &byte) in self.bytes_slice()[start..start + length].iter().enumerate() {
            let bool = unsafe {
                if byte == 0 {
                    ffi::Py_False()
                } else {
                    ffi::Py_True()
                }
            };
            list_set_bool(&list, index, bool)?;
        }

        Ok(list)
    }

    /// Returns a view of the ``size`` bytes of the struct at ``position``,
    /// whose scalars lie at fixed offsets from its start.
    fn get_struct<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        #[pyo3(from_py_with = extract_position)] size: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let bytes = self
            .core()
            .get_struct(position, size)
            .map_err(|error| core_error(py, &error))?;
        let start = self.offset_of(bytes);

        self.slice(py, start, start + bytes.len())
    }

    /// Returns a view of the structs of the array at ``position``, each of
    /// ``size`` bytes, one after another after the count. Their number is the
    /// view's length over ``size``.
    ///
    /// Raises ``ValueError`` if ``size`` is less than 1.
    fn get_struct_array<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        #[pyo3(from_py_with = extract_position)] size: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        check_struct_size(size)?;
        let bytes = self
            .core()
            .get_struct_array(position, size)
            .map_err(|error| core_error(py, &error))?;
        let start = self.offset_of(bytes);

        self.slice(py, start, start + bytes.len())
    }

    /// Raises ``DecodeError`` if the string isn't valid UTF-8.
    fn get_string<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let bytes = self
            .core()
            .get_u8_array(position)
            .map_err(|error| core_error(py, &error))?;

        let string = unsafe {
            ffi::PyUnicode_DecodeUTF8(
                bytes.as_ptr().cast(),
                bytes.len().cast_signed(),
                c"strict".as_ptr(),
            )
        };
        if string.is_null() {
            let cause = PyErr::fetch(py);
            let error = invalid_utf8(py, position);
            error.set_cause(py, Some(cause));
            return Err(error);
        }

        Ok(unsafe { Bound::from_owned_ptr(py, string) })
    }

    /// Returns the values of the fields that ``fields`` describes, of the
    /// table at ``position``, read in one call, in the order that
    /// ``TableWriter.set_fields()`` takes them, with the string's last. It's
    /// for a table whose fields it describes whole, when its offsets are the
    /// constants that ``TableWriter`` writes them at. Otherwise, or when the
    /// fields don't lie within the buffer or the string isn't valid UTF-8,
    /// it returns ``None``, for the field getters to read them, which then
    /// raise ``DecodeError`` for whatever they can't read. Each value is what
    /// its getter returns, but a struct's, which is its bytes.
    fn get_fields<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        fields: &Bound<'_, FixedFields>,
    ) -> PyResult<Option<Bound<'py, PyTuple>>> {
        let plan = fields.get().plan(self.offset_size())?;
        self.fields_at(py, plan, position)
    }

    /// Returns the number of items of the vector at ``position``.
    ///
    /// Raises ``DecodeError`` if the count or the ends after it don't lie
    /// within the buffer. Every item has an end, so a count that the bytes
    /// can't hold fails before anything is allocated for it.
    pub(crate) fn get_vector_length(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = extract_position)] position: usize,
    ) -> PyResult<usize> {
        let vector = self
            .core()
            .get_vector(position)
            .map_err(|error| core_error(py, &error))?;
        Ok(vector.len())
    }

    /// Returns the position of item ``index`` of the vector at
    /// ``position``. It's read from the ends of that item and the one before
    /// it, without reading any other item.
    ///
    /// Raises ``DecodeError`` if the count or the ends after it don't lie
    /// within the buffer, which is checked before ``index``, or the item
    /// doesn't, and ``IndexError`` if the vector has no item ``index``.
    fn get_vector_offset(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        index: ItemIndex,
    ) -> PyResult<usize> {
        let count = self.get_vector_length(py, position)?;
        self.get_vector_item_offset(py, position, count, index)
    }

    /// Returns the position of item ``index`` of the vector at
    /// ``position``, as ``get_vector_offset()`` does, for a vector whose
    /// ``count`` ``get_vector_length()`` returned. A view of the vector reads
    /// its count once, and passes it for each item.
    ///
    /// Raises ``IndexError`` if ``index`` isn't below ``count``, and
    /// ``DecodeError`` if the item's ends don't lie within the buffer, or the
    /// item doesn't.
    fn get_vector_item_offset(
        &self,
        py: Python<'_>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        #[pyo3(from_py_with = extract_position)] count: usize,
        index: ItemIndex,
    ) -> PyResult<usize> {
        let item = self.item(py, position, count, index.0)?;
        Ok(self.offset_of(item))
    }

    /// Returns the bytes of item ``index`` of the vector at ``position``,
    /// from the item's start to its end, as a view of the buffer, for a
    /// vector whose ``count`` ``get_vector_length()`` returned. The item is
    /// a table of its own, which a reader of its own layout reads at
    /// position 0, and can't read past the item's end: an item of another
    /// offset type than this table's is read so.
    /// ``get_vector_item_offset()`` returns the item's position instead, to
    /// read it with this reader.
    ///
    /// Raises ``IndexError`` if ``index`` isn't below ``count``, and
    /// ``DecodeError`` if the item's ends don't lie within the buffer, or the
    /// item doesn't.
    fn get_vector_item<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        #[pyo3(from_py_with = extract_position)] count: usize,
        index: ItemIndex,
    ) -> PyResult<Bound<'py, PyAny>> {
        let item = self.item(py, position, count, index.0)?;
        let start = self.offset_of(item);
        self.slice(py, start, start + item.len())
    }

    /// Returns the position of every item of the vector at ``position``,
    /// as 64-bit unsigned integers, since the buffer may be longer than
    /// 4 GiB, as a memory map of many tables is.
    fn get_vector_offsets<'py>(
        &self,
        py: Python<'py>,
        position: usize,
    ) -> PyResult<Bound<'py, PyAny>> {
        let count = self.get_vector_length(py, position)?;

        // Created before the items are read, since creating it may run
        // Python code
        let offsets = objects(py)?.zero_offset.bind(py).mul(count)?;
        let read = with_buffer(&offsets, ffi::PyBUF_WRITABLE, |view| {
            let slots = unsafe {
                std::slice::from_raw_parts_mut(view.buf.cast::<u8>(), view.len.unsigned_abs())
            };
            Ok(self.fill_offsets(position, slots))
        })?;
        read.map_err(|error| core_error(py, &error))?;

        Ok(offsets)
    }

    /// Returns the values of every item of the vector at ``position``, a
    /// table whose fields ``fields`` describes whole, each as
    /// ``get_fields()`` returns them, or ``None`` when it returns ``None``
    /// for any item, for the field getters to read them.
    ///
    /// It's all the items or none: every implementation's writer writes such
    /// a table at the offsets that ``get_fields()`` expects, so an item that
    /// it can't read is corrupted or was written by hand, and the getters,
    /// which check each read, then read the whole vector.
    ///
    /// Raises ``DecodeError`` if the vector's count or an item's ends don't
    /// lie within the buffer, as ``get_vector_offsets()`` does.
    ///
    /// Items whose ``fields`` has a layout are tables of its offset type.
    /// Where that isn't this table's, each item is read up to its own end,
    /// rather than up to the buffer's.
    ///
    /// Generated code calls it to read every field of every item at once.
    fn get_vector_fields<'py>(
        &self,
        py: Python<'py>,
        position: usize,
        fields: &Bound<'_, FixedFields>,
    ) -> PyResult<Option<Bound<'py, PyList>>> {
        let fixed = fields.get();
        let size = fixed.item_offset_type(self.shape.offset_type)?.size();
        if size != self.offset_size() {
            return self.bounded_vector_fields(py, position, fixed.plan(size)?);
        }

        // Every item's position first, as get_vector_offsets() reads them
        let offsets = self
            .core()
            .get_vector(position)
            .and_then(|vector| {
                vector
                    .iter_in_place()
                    .map(|item| item.map(|item| self.offset_of(item)))
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error| core_error(py, &error))?;

        let plan = fields.get().plan(self.offset_size())?;
        let mut items = Vec::with_capacity(offsets.len());
        for offset in offsets {
            match self.fields_at(py, plan, offset)? {
                Some(values) => items.push(values),
                None => return Ok(None),
            }
        }

        Ok(Some(PyList::new(py, items)?))
    }

    /// Returns an iterator over the values of every item of the vector at
    /// ``position``, a table whose fields ``fields`` describes whole: each
    /// item's as ``get_fields()`` returns them, or, for an item whose offsets
    /// aren't those that its writer writes, what ``read`` returns for the
    /// item's position, which the item's getters read. With ``by_index``,
    /// ``read`` takes the item's index in the vector instead, from which a
    /// view of the vector finds both of an item's ends, as it must for an
    /// item of another offset type than this table's, which is read up to
    /// its end. Items whose ``fields`` has a layout are of its offset type.
    ///
    /// It reads each item's end when it reaches the item, after the end of
    /// the item before it, so it raises ``DecodeError`` for an item that
    /// doesn't lie within the buffer when it reaches it, as
    /// ``get_vector_offsets()`` raises for it, after the items before it.
    ///
    /// Raises ``DecodeError`` at once if the vector's count or the ends after
    /// it don't lie within the buffer, as ``get_vector_length()`` does.
    ///
    /// Generated code calls it to iterate over the values of a vector's
    /// items, without reading them all at once.
    #[pyo3(signature = (position, fields, read, *, by_index = false))]
    fn iter_vector_fields(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        fields: &Bound<'_, FixedFields>,
        read: Bound<'_, PyAny>,
        by_index: bool,
    ) -> PyResult<VectorFields> {
        let reader = slf.get();
        let count = reader.get_vector_length(slf.py(), position)?;
        let item_size = fields
            .get()
            .item_offset_type(reader.shape.offset_type)?
            .size();
        fields.get().plan(item_size)?;

        Ok(VectorFields {
            item_size,
            by_index,
            reader: slf.clone().unbind(),
            fields: fields.clone().unbind(),
            read: read.unbind(),
            position,
            count,
            index: 0,
            start: (count + 1) * reader.offset_size(),
        })
    }

    /// Returns the bytes of every item of the vector at ``position``, from
    /// each item's start to its end, as views of the buffer rather than
    /// copies, at once. Each item is a table of its own, which a reader of
    /// its own layout reads at position 0. ``get_vector_offsets()`` returns
    /// the items' positions instead, to read them with this reader.
    ///
    /// Raises ``DecodeError`` if the count, the ends or the items don't lie
    /// within the buffer, or an item ends before it starts.
    fn get_vector_item_bytes<'py>(
        &self,
        py: Python<'py>,
        position: usize,
    ) -> PyResult<Bound<'py, PyList>> {
        let vector = self
            .core()
            .get_vector(position)
            .map_err(|error| core_error(py, &error))?;
        let items = vector
            .iter()
            .map(|item| item.map(|item| (self.offset_of(item), item.len())))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| core_error(py, &error))?;

        let list = PyList::empty(py);
        for (start, length) in items {
            list.append(self.slice(py, start, start + length)?)?;
        }
        Ok(list)
    }

    /// Views the vector of strings at ``position``, as a ``StringVector``,
    /// which reads each string when it's asked for. Only the count and the
    /// ends of the strings are checked here: a string that doesn't read
    /// raises when it's read, and the view holds the reader's buffer while
    /// it's held. ``get_strings()`` reads every string at once instead.
    ///
    /// Raises ``DecodeError`` if the count or the ends after it don't lie
    /// within the buffer.
    fn get_string_vector(
        slf: &Bound<'_, Self>,
        #[pyo3(from_py_with = extract_position)] position: usize,
    ) -> PyResult<StringVector> {
        StringVector::view(slf, position)
    }

    /// Reads every string of the vector of strings at ``position``, in
    /// order, at once, into a new list. ``get_string_vector()`` views the
    /// vector instead, and reads each string when it's asked for.
    ///
    /// A vector of strings is laid out as a vector of tables is: its count,
    /// the end of each string from the vector's position, and then the
    /// strings' UTF-8, one after another, so the ends are read and checked
    /// as ``get_vector_item_bytes()`` reads a vector's. Each string reads as reading it
    /// on its own with ``get_string_vector_item()`` would.
    ///
    /// Raises ``DecodeError`` if the count, the ends or the strings don't
    /// lie within the buffer, a string ends before it starts, or one isn't
    /// valid UTF-8: the error that reading the strings one after another
    /// with ``get_string_vector_item()`` raises first.
    fn get_strings<'py>(&self, py: Python<'py>, position: usize) -> PyResult<Bound<'py, PyList>> {
        self.strings_at(py, position)
    }

    /// Reads string ``index`` of the vector of strings at ``position``,
    /// from its end and the end of the string before it, without reading
    /// any other string. It takes the vector's ``count``, which
    /// ``get_vector_length()`` returned, as ``get_vector_item_offset()``
    /// does, so that a ``StringVector`` reads the count once and passes it
    /// for each string.
    ///
    /// Raises ``IndexError`` if ``index`` isn't below ``count``, and
    /// ``DecodeError`` if the string's ends or the string don't lie within
    /// the buffer, it ends before it starts, or it isn't valid UTF-8.
    fn get_string_vector_item<'py>(
        &self,
        py: Python<'py>,
        #[pyo3(from_py_with = extract_position)] position: usize,
        #[pyo3(from_py_with = extract_position)] count: usize,
        index: ItemIndex,
    ) -> PyResult<Bound<'py, PyAny>> {
        self.string_item(py, position, count, index.0)
    }
}

impl TableReader {
    /// The values of the fields of `plan`, of the table at `position`, as
    /// `get_fields()` returns them, or `None`
    fn fields_at<'py>(
        &self,
        py: Python<'py>,
        plan: &Plan,
        position: usize,
    ) -> PyResult<Option<Bound<'py, PyTuple>>> {
        fields_within(py, plan, position, self.bytes_slice())
    }

    /// The positions that a vector item's bytes lie between
    fn item_range(&self, item: &[u8]) -> Range<usize> {
        let start = self.offset_of(item);
        start..start + item.len()
    }

    /// `get_vector_fields()` for items of another offset type than the
    /// table's, of `plan`, each read up to its end
    fn bounded_vector_fields<'py>(
        &self,
        py: Python<'py>,
        position: usize,
        plan: &Plan,
    ) -> PyResult<Option<Bound<'py, PyList>>> {
        // Every item's range first, as get_vector_offsets() reads them
        let ranges = self
            .core()
            .get_vector(position)
            .and_then(|vector| {
                vector
                    .into_iter()
                    .map(|item| item.map(|item| self.item_range(item)))
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|error| core_error(py, &error))?;

        let mut items = Vec::with_capacity(ranges.len());
        for range in ranges {
            let item = &self.bytes_slice()[..range.end];
            match fields_within(py, plan, range.start, item)? {
                Some(values) => items.push(values),
                None => return Ok(None),
            }
        }

        Ok(Some(PyList::new(py, items)?))
    }

    /// Writes the position of each item of the vector at `at` into `slots`,
    /// one host-order u64 each, checking every item
    fn fill_offsets(&self, at: usize, slots: &mut [u8]) -> Result<(), tafla::DecodeError> {
        let vector = self.core().get_vector(at)?;
        for (slot, item) in slots
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .zip(vector.iter_in_place())
        {
            let offset = self.offset_of(item?) as u64;
            slot.copy_from_slice(&offset.to_ne_bytes());
        }
        Ok(())
    }
}

/// The values of the fields of `plan`, of the table at `position` in `bytes`,
/// which end where the table's reads must, as `get_fields()` returns them, or
/// `None`
#[inline]
fn fields_within<'py>(
    py: Python<'py>,
    plan: &Plan,
    position: usize,
    bytes: &[u8],
) -> PyResult<Option<Bound<'py, PyTuple>>> {
    let Some(start) = position.checked_add(plan.header) else {
        return Ok(None);
    };
    let Some(Checked { string: text }) = check_fields(py, plan, start, bytes) else {
        return Ok(None);
    };

    // The tuple is created first, since creating it may run the garbage
    // collector, and with it Python code, and the values create no
    // objects that it tracks
    let count = plan.values.len() + usize::from(text.is_some());
    let tuple = unsafe { Bound::from_owned_ptr_or_err(py, ffi::PyTuple_New(count.cast_signed()))? };
    for (index, &(at, kind)) in plan.values.iter().enumerate() {
        // Within the fields, which check_fields() found within the bytes
        let fields = &bytes[start..start + plan.len];
        let value = values::read(py, kind, &fields[at..at + kind.size()])?;
        tuple_set(&tuple, index, value)?;
    }
    if let Some(text) = text {
        tuple_set(&tuple, plan.values.len(), text)?;
    }

    Ok(Some(unsafe { tuple.cast_into_unchecked() }))
}

/// Checks that the fields of `plan` lie within `bytes` at `start`, with the
/// offsets that the writer writes, and decodes their string. Returns `None`
/// otherwise.
fn check_fields<'py>(
    py: Python<'py>,
    plan: &Plan,
    start: usize,
    bytes: &[u8],
) -> Option<Checked<'py>> {
    let size = plan.size;
    let end = start.checked_add(plan.len)?;
    let fields = bytes.get(start..end)?;

    for &(at, offset) in &plan.slots {
        if read_slot(&fields[at..], size) != offset {
            return None;
        }
    }

    let Some(at) = plan.string_length else {
        return Some(Checked { string: None });
    };
    let length = read_slot(&fields[at..], size);
    let text = bytes.get(end..end.checked_add(length)?)?;
    let string = unsafe {
        ffi::PyUnicode_DecodeUTF8(
            text.as_ptr().cast(),
            text.len().cast_signed(),
            c"strict".as_ptr(),
        )
    };
    if string.is_null() {
        // Invalid UTF-8, which the getter raises for
        drop(PyErr::take(py));
        return None;
    }

    let string = unsafe { Bound::from_owned_ptr(py, string) };
    Some(Checked {
        string: Some(string),
    })
}

/// An iterator over the values of a vector's items, which
/// ``TableReader.iter_vector_fields()`` returns. It's for one thread at a
/// time: in free-threaded Python, a call while another thread's call to it
/// runs raises ``RuntimeError``.
#[pyclass(module = "tafla._native", name = "VectorFieldsIterator")]
pub struct VectorFields {
    reader: Py<TableReader>,
    fields: Py<FixedFields>,
    /// The offset size of the items, which are read up to their ends when
    /// it isn't the reader's
    item_size: usize,
    /// What reads an item that `get_fields()` can't, from its index in the
    /// vector when `by_index`, and otherwise from its position
    read: Py<PyAny>,
    by_index: bool,
    /// The vector's position, and its count, whose ends lie within the bytes
    position: usize,
    count: usize,
    /// The next item, and where it starts, from the vector's position
    index: usize,
    start: usize,
}

#[pymethods]
impl VectorFields {
    const fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__<'py>(&mut self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        if self.index >= self.count {
            return Ok(None);
        }

        let next = self.next_item(py);
        // An iterator that raised is done, as a generator that raised is
        if next.is_err() {
            self.index = self.count;
        }
        next.map(Some)
    }
}

impl VectorFields {
    /// The values of the next item, after reading its end
    fn next_item<'py>(&mut self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let reader = self.reader.get();
        let size = reader.offset_size();
        let available = reader.available();

        // The ends lie within the bytes, which the iterator checked first
        let slot = self.position + (self.index + 1) * size;
        let end = read_slot(&reader.bytes_slice()[slot..], size);
        let start = self.start;
        if start > end
            || self
                .position
                .checked_add(end)
                .is_none_or(|end| end > available)
        {
            return Err(item_error(py, self.position, start, end, available));
        }
        self.index += 1;
        self.start = end;

        let offset = self.position + start;
        let plan = self.fields.get().plan(self.item_size)?;
        // An item of another offset type is read up to its end, which lies
        // within the bytes
        let bytes = reader.bytes_slice();
        let bytes = if self.item_size == size {
            bytes
        } else {
            &bytes[..self.position + end]
        };
        if let Some(values) = fields_within(py, plan, offset, bytes)? {
            return Ok(values.into_any());
        }

        let key = if self.by_index {
            self.index - 1
        } else {
            offset
        };
        self.read.bind(py).call1((key,))
    }
}

/// Fixed fields that lie within the bytes with the offsets that the writer
/// writes, and their string, decoded
struct Checked<'py> {
    string: Option<Bound<'py, PyAny>>,
}

/// The length, offset or item end of `size` bytes at the start of `bytes`,
/// which hold it
#[inline]
fn read_slot(bytes: &[u8], size: usize) -> usize {
    match size {
        1 => usize::from(bytes[0]),
        2 => usize::from(u16::from_le_bytes([bytes[0], bytes[1]])),
        _ => u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize,
    }
}

/// Sets item `index` of a list that was just created
#[inline]
fn list_set(list: &Bound<'_, PyList>, index: usize, value: Bound<'_, PyAny>) -> PyResult<()> {
    #[cfg(not(Py_LIMITED_API))]
    unsafe {
        ffi::PyList_SET_ITEM(list.as_ptr(), index.cast_signed(), value.into_ptr());
    }
    #[cfg(Py_LIMITED_API)]
    if unsafe { ffi::PyList_SetItem(list.as_ptr(), index.cast_signed(), value.into_ptr()) } != 0 {
        return Err(PyErr::fetch(list.py()));
    }
    Ok(())
}

/// Sets item `index` of a tuple that was just created
#[inline]
fn tuple_set(tuple: &Bound<'_, PyAny>, index: usize, value: Bound<'_, PyAny>) -> PyResult<()> {
    #[cfg(not(Py_LIMITED_API))]
    unsafe {
        ffi::PyTuple_SET_ITEM(tuple.as_ptr(), index.cast_signed(), value.into_ptr());
    }
    #[cfg(Py_LIMITED_API)]
    if unsafe { ffi::PyTuple_SetItem(tuple.as_ptr(), index.cast_signed(), value.into_ptr()) } != 0 {
        return Err(PyErr::fetch(tuple.py()));
    }
    Ok(())
}

/// Sets item `index` of a list that was just created to `True` or `False`,
/// borrowed from the interpreter
#[inline]
fn list_set_bool(list: &Bound<'_, PyList>, index: usize, bool: *mut ffi::PyObject) -> PyResult<()> {
    // The list holds a reference of its own, which these calls steal
    let bool = unsafe { ffi::Py_NewRef(bool) };
    #[cfg(not(Py_LIMITED_API))]
    unsafe {
        ffi::PyList_SET_ITEM(list.as_ptr(), index.cast_signed(), bool);
    }
    #[cfg(Py_LIMITED_API)]
    if unsafe { ffi::PyList_SetItem(list.as_ptr(), index.cast_signed(), bool) } != 0 {
        return Err(PyErr::fetch(list.py()));
    }
    Ok(())
}

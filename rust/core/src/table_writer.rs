use std::iter;

use crate::{
    Alignment, BuildError, Element, F16, OffsetType, TableLayout,
    element::extend_elements,
    table_length::{array_head_bytes, str_vector_bytes, vector_bytes},
};

/// Counts the bytes of a table, so that a [`TableWriter`] can write it into
/// bytes of exactly that length.
///
/// It's for code that knows a table's fields before it writes them, such as
/// the code that tafla-gen generates, which writes tables without recording
/// their fields as `TableBuilder` does.
///
/// The fields are added in order, each with its type's method, which takes
/// what decides its length: nothing for a scalar, the count of an array, the
/// string itself. A nested table is added with [`TableSizer::add_table()`],
/// and a vector with [`TableSizer::add_vector()`], and the fields of each
/// such table then follow between [`TableSizer::start_table()`] and
/// [`TableSizer::end_table()`]. The sizer pads arrays and nested tables as
/// `TableBuilder` does, so a writer that takes the same fields in the same
/// order writes each where the sizer counted it.
///
/// Adding a field doesn't fail: [`TableSizer::writer()`] returns the error
/// of a table too long for its layout's offset type, or of an array of
/// 0-byte structs, as `TableBuilder`'s setter of the field would have.
///
/// ```
/// use tafla::{TableReader, TableLayout, TableSizer};
///
/// let mut sizer = TableSizer::new(2, TableLayout::DEFAULT)?;
/// sizer.add_f64();
/// sizer.add_str("Europe/Stockholm");
///
/// let mut writer = sizer.writer()?;
/// writer.set_f64(0, 59.3293);
/// writer.set_str(1, "Europe/Stockholm");
/// let bytes = writer.into_bytes()?;
///
/// let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
/// assert_eq!(reader.get_str(reader.root_offset(1)?)?, "Europe/Stockholm");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct TableSizer {
    /// The number of the root's fields
    fields: usize,
    /// The version, when the layout is versioned
    version: Option<u32>,
    sized: bool,
    offset_type: OffsetType,
    /// The table's length so far, which is where the next field goes. It's
    /// in u64, so that it doesn't saturate at the limit itself in a 32-bit
    /// usize, and saturates far past the longest table.
    position: u64,
    /// The start of the table being sized, which arrays are aligned from: 0
    /// for the root, and past its header for the tables nested in it
    table: u64,
    /// Whether an array of 0-byte structs was added, the one error that the
    /// adders find
    not_whole_structs: bool,
}

macro_rules! scalar_adders {
    ($($name:ident($type:ty)),*) => {$(
        #[doc = concat!("Adds a `", stringify!($type), "` field")]
        #[inline]
        pub const fn $name(&mut self) {
            self.add(size_of::<$type>() as u64);
        }
    )*};
}

macro_rules! array_adders {
    ($($name:ident($type:ty)),*) => {$(
        #[doc = concat!("Adds an array field of `count` `", stringify!($type), "` elements")]
        #[inline]
        pub const fn $name(&mut self, count: usize) {
            self.add_elements::<$type>(count);
        }
    )*};
}

impl TableSizer {
    /// Starts sizing a table of `fields` fields in `layout`, which its
    /// readers must use too, and whose version its writer writes in the
    /// header when it has one.
    ///
    /// # Errors
    ///
    /// [`BuildError::VersionTooLarge`] if the layout's version doesn't fit
    /// in its offset type, or [`BuildError::HeaderTooLong`] if the header
    /// alone is too long for it, as `TableBuilder::new()` returns.
    pub fn new<const VERSIONED: bool>(
        fields: usize,
        layout: TableLayout<VERSIONED>,
    ) -> Result<Self, BuildError> {
        layout.check_version()?;
        let header = layout.header_length(fields)?;

        Ok(Self::create(fields, header, layout))
    }

    fn create<const VERSIONED: bool>(
        fields: usize,
        header: u32,
        layout: TableLayout<VERSIONED>,
    ) -> Self {
        Self {
            fields,
            version: layout.header_version(),
            sized: layout.is_sized(),
            offset_type: layout.offset_type(),
            position: u64::from(header),
            table: 0,
            not_whole_structs: false,
        }
    }

    /// The byte length of the table, with every field added
    ///
    /// # Errors
    ///
    /// [`BuildError::TooLong`] if the table is too long for its layout's
    /// offset type: longer than 255 bytes, 64 KiB or 4 GiB. Since the sizer
    /// checks the length once, with every field added, it names the root's
    /// last field and the length that all the fields make the table, rather
    /// than the field that made it too long, which `TableBuilder`'s setters
    /// name, as Java's and C#'s sizers do.
    /// [`BuildError::NotWholeStructs`] if an array of 0-byte structs was
    /// added, whether or not the table is too long.
    // Let the generated code in another crate check the length against
    // its constant offset type without storing the sizer for a call.
    #[inline]
    pub fn byte_length(&self) -> Result<usize, BuildError> {
        if self.not_whole_structs {
            return Err(BuildError::NotWholeStructs { length: 0, size: 0 });
        }

        u32::try_from(self.position)
            .ok()
            .filter(|&length| length <= self.offset_type.max_value())
            .and_then(|length| usize::try_from(length).ok())
            .ok_or_else(|| BuildError::TooLong {
                index: self.fields.saturating_sub(1),
                length: self.position,
                offset_type: self.offset_type,
            })
    }

    /// Returns a writer of the table, into new bytes of its length, which
    /// takes its fields in the order that they were added
    ///
    /// # Errors
    ///
    /// The [`BuildError::TooLong`] or [`BuildError::NotWholeStructs`] of
    /// [`TableSizer::byte_length()`], before allocating the bytes.
    // Inlined into the generated code, with `TableWriter::new()`, so that
    // the layout, which is a constant there, reaches the writer, and its
    // offset type folds into every field's slots. Called out of line, either
    // returned the writer into memory, where it stayed, and every field read
    // the offset type and branched on its size: the generated code of 16
    // strings took 1,861 instructions rather than 938, and wrote 16 strings
    // of 8 bytes in 75 ns rather than 61 ns, and the benchmarks' document of
    // 100 rows in 67 ns rather than 45 ns.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub fn writer(&self) -> Result<TableWriter, BuildError> {
        let length = self.byte_length()?;

        Ok(TableWriter::new(
            length,
            self.fields,
            self.sized,
            self.version,
            self.offset_type,
        ))
    }

    /// Starts the fields of a nested table or vector item of `fields`
    /// fields, after its parent's [`TableSizer::add_table()`] or
    /// [`TableSizer::add_vector()`]
    #[inline]
    pub const fn start_table(&mut self, fields: usize) -> SizerParent {
        let parent = SizerParent { table: self.table };
        self.table = self.position;
        self.position = self
            .position
            .saturating_add((fields as u64).saturating_mul(self.width()));

        parent
    }

    /// Ends the fields of the table that [`TableSizer::start_table()`]
    /// started
    // The parent is taken back, so that the table can't end twice
    #[allow(clippy::needless_pass_by_value)]
    #[inline]
    pub const fn end_table(&mut self, parent: SizerParent) {
        self.table = parent.table;
    }

    scalar_adders!(
        add_i8(i8),
        add_u8(u8),
        add_i16(i16),
        add_u16(u16),
        add_i32(i32),
        add_u32(u32),
        add_i64(i64),
        add_u64(u64),
        add_f32(f32),
        add_f64(f64)
    );

    /// Adds a float16 field, of 2 bytes
    #[inline]
    pub const fn add_f16(&mut self) {
        self.add(size_of::<F16>() as u64);
    }

    array_adders!(
        add_i8_array(i8),
        add_u8_array(u8),
        add_i16_array(i16),
        add_u16_array(u16),
        add_i32_array(i32),
        add_u32_array(u32),
        add_i64_array(i64),
        add_u64_array(u64),
        add_f16_array(F16),
        add_f32_array(f32),
        add_f64_array(f64)
    );

    /// Adds an array field of `count` bools, a byte each, which needs no
    /// padding
    #[inline]
    pub const fn add_bool_array(&mut self, count: usize) {
        self.add_elements::<u8>(count);
    }

    /// Adds a string field, of its UTF-8 bytes
    #[inline]
    pub const fn add_str(&mut self, string: &str) {
        // A string is at most `isize::MAX` bytes, so it and its length
        // slot of at most four bytes fit in `u64`. `add()` saturates the
        // running total, which can still overflow.
        self.add(self.width() + string.len() as u64);
    }

    /// Adds a struct field of `size` bytes
    #[inline]
    pub const fn add_struct(&mut self, size: usize) {
        self.add(size as u64);
    }

    /// Adds an array of `count` structs of `size` bytes each, padded so that
    /// they start at a multiple of `alignment` from the start of the table.
    ///
    /// [`TableSizer::writer()`] returns [`BuildError::NotWholeStructs`] if
    /// `size` is 0, as `TableBuilder::set_struct_array()` does.
    #[inline]
    pub const fn add_struct_array(&mut self, count: usize, size: usize, alignment: Alignment) {
        self.not_whole_structs |= size == 0;

        let byte_length = (count as u64).saturating_mul(size as u64);
        self.add_array(byte_length, alignment);
    }

    /// Adds a nested table, padded to start at a multiple of `alignment`,
    /// whose fields then follow between [`TableSizer::start_table()`] and
    /// [`TableSizer::end_table()`]
    #[inline]
    pub const fn add_table(&mut self, alignment: Alignment) {
        let padding = alignment.length_padding(self.position.wrapping_sub(self.table));
        self.position = self.position.saturating_add(padding);
    }

    /// Adds a vector of `count` tables, whose fields then follow, each
    /// between [`TableSizer::start_table()`] and [`TableSizer::end_table()`]
    #[inline]
    pub const fn add_vector(&mut self, count: usize) {
        self.add(vector_bytes(count, self.width()));
    }

    /// Adds a vector of strings: its count, the end of each string, and the
    /// strings' UTF-8 bytes, without padding
    #[inline]
    pub fn add_str_vector<S: AsRef<str>>(&mut self, strings: &[S]) {
        self.add(str_vector_bytes(strings, self.width()));
    }

    /// Adds `count` nested tables of exactly `byte_length` bytes each.
    /// Call this after [`TableSizer::add_table()`] for a single table or
    /// after [`TableSizer::add_vector()`] for fixed-size items. It replaces
    /// [`TableSizer::start_table()`], the field adders and
    /// [`TableSizer::end_table()`] for each table. [`TableWriter::copy_table()`]
    /// writes one table and [`TableWriter::set_fixed_vector()`] writes the
    /// whole vector.
    ///
    /// It's for the code that tafla-gen generates, as Go's `AddTableBytes()`
    /// is, outside the compatibility promise of the rest of the API: it may
    /// change in any release, with the generator.
    #[inline]
    pub const fn add_table_bytes(&mut self, count: usize, byte_length: usize) {
        let length = (count as u64).saturating_mul(byte_length as u64);
        self.position = self.position.saturating_add(length);
    }

    #[inline]
    const fn add_elements<T: Element>(&mut self, count: usize) {
        let byte_length = (count as u64).saturating_mul(size_of::<T>() as u64);
        self.add_array(byte_length, T::ALIGNMENT);
    }

    /// Adds a field of `byte_length` bytes, without padding
    #[inline]
    const fn add(&mut self, byte_length: u64) {
        self.position = self.position.saturating_add(byte_length);
    }

    /// Adds an array of `byte_length` bytes after its count, padded so that
    /// its elements are aligned
    #[inline]
    const fn add_array(&mut self, byte_length: u64, alignment: Alignment) {
        let head = array_head_bytes(
            self.position.wrapping_sub(self.table),
            self.width(),
            alignment,
        );
        self.add(head.saturating_add(byte_length));
    }

    /// The offset size, the width of offsets, lengths and header slots
    const fn width(&self) -> u64 {
        self.offset_type.size() as u64
    }
}

/// The table that a nested table or vector item was started in, which
/// [`TableSizer::end_table()`] takes back
#[derive(Debug)]
#[must_use = "end_table() takes it back"]
pub struct SizerParent {
    table: u64,
}

/// Writes a table forward into bytes of exactly its length, which a
/// [`TableSizer`] counted.
///
/// It doesn't record the fields first, as `TableBuilder` does before it
/// writes them through a writer of its own. It comes from
/// [`TableSizer::writer()`], and takes the fields that the sizer added, in
/// the same order, each with its index in its table.
///
/// Each field's offset is written as the writer reaches the field. A nested
/// table follows its parent's [`TableWriter::set_table()`], between
/// [`TableWriter::start_table()`] and [`TableWriter::end_table()`]; the items
/// of a vector follow its [`TableWriter::set_vector()`] the same way, each
/// followed by [`TableWriter::set_item_end()`], which writes where it ends.
/// For a vector of fixed-size items, [`TableWriter::set_fixed_vector()`]
/// can write all the ends and the tables together.
/// Arrays and nested tables are padded so that their elements are aligned
/// from their table's start, as the sizer counts them.
///
/// It's the target of the code that tafla-gen generates, whose calls follow
/// from the schema: fields are set in index order, each once, as the sizer
/// added them. Hand-written tables use `TableBuilder`, which checks every
/// field.
///
/// Writing a field doesn't fail: [`TableWriter::into_bytes()`] returns the
/// error of fields that differ from those that the sizer added. The writer
/// never writes past the table's length, nor allocates more than it. Unlike
/// the other runtimes' writers, it also reports an index past its table's
/// fields, or an item past its vector's count, since [`WriterParent`] and
/// [`VectorPosition`] carry the counts; the contract that the runtimes share
/// leaves the table's bytes undefined for them.
#[derive(Debug)]
pub struct TableWriter {
    /// The bytes written so far, with the table's length reserved.
    ///
    /// Appending to reserved capacity, rather than writing into zeroed bytes
    /// at positions, saves zeroing them first: the generated code wrote a
    /// document of 100,000 rows, 1.2 MB, in 16 µs rather than 23 µs. Small
    /// tables took longer to append than to write in place, a vector of 100
    /// tables of a float32 and a nested table of two 0.92 µs rather than
    /// 0.69 µs, but still a tenth of `TableBuilder`'s 8.6 µs.
    bytes: Vec<u8>,
    /// The table's length, which the sizer or `TableBuilder` counted
    length: usize,
    offset_type: OffsetType,
    /// The byte length of the root's header slots, which its offsets follow
    header_size: usize,
    /// The start of the table being written, which its offsets count from:
    /// 0 for the root
    table: usize,
    /// The position of that table's first offset
    slots: usize,
    /// The number of that table's fields
    fields: usize,
    /// The first error, which `into_bytes()` returns
    error: Option<BuildError>,
}

macro_rules! scalar_setters {
    ($($name:ident($type:ty)),*) => {$(
        #[doc = concat!("Writes `", stringify!($type), "` field `index`")]
        #[inline]
        pub fn $name(&mut self, index: usize, value: $type) {
            self.set_offset(index);
            self.push(&value.to_le_bytes());
        }
    )*};
}

macro_rules! array_setters {
    ($($name:ident($type:ty)),*) => {$(
        #[doc = concat!("Writes array field `index` of `", stringify!($type), "` elements")]
        #[inline]
        pub fn $name(&mut self, index: usize, values: &[$type]) {
            self.set_elements(index, values);
        }
    )*};
}

impl TableWriter {
    /// Writes the header of the root table of `fields` fields, into new
    /// bytes with `length` reserved, which the sizer or `TableBuilder`
    /// checked are at least the header and at most what the offset type
    /// addresses
    // Inlined, as `TableSizer::writer()` is
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn new(
        length: usize,
        fields: usize,
        sized: bool,
        version: Option<u32>,
        offset_type: OffsetType,
    ) -> Self {
        let header_size =
            (usize::from(sized) + usize::from(version.is_some())) * offset_type.size();
        let mut writer = Self {
            bytes: Vec::with_capacity(length),
            length,
            offset_type,
            header_size,
            table: 0,
            slots: header_size,
            fields,
            error: None,
        };
        // `with_capacity()` requests exactly `length` bytes, which `room()`
        // counts from the capacity
        debug_assert_eq!(writer.bytes.capacity(), length);

        if sized {
            writer.push_slot(length);
        }

        if let Some(version) = version {
            writer.push_slot(version as usize);
        }

        // Each field's offset is written as the writer reaches the field
        writer.push_zeros(fields * offset_type.size());

        writer
    }

    /// Returns new bytes for a table of `fields` fields in `layout`, of
    /// `length` bytes, which the caller writes itself, at positions that it
    /// works out, without a sizer and a writer: an empty `Vec` with the
    /// table's header, the layout's version included when it has one, and a
    /// capacity of exactly `length`, at least the header's slots and
    /// offsets, to which the caller appends every other byte, each field's
    /// offset and the field.
    ///
    /// It's for the code that tafla-gen generates, as Go's `AppendTable()`
    /// is, outside the compatibility promise of the rest of the API: it may
    /// change in any release, with the generator. The generator writes a
    /// message this way when its fields' sizes are all fixed, but for a
    /// string after them, so only its last field can make it too long.
    ///
    /// # Errors
    ///
    /// [`BuildError::VersionTooLarge`] or [`BuildError::HeaderTooLong`] as
    /// [`TableSizer::new()`] returns them, or [`BuildError::TooLong`],
    /// naming the last field, if `length` is longer than the layout's offset
    /// type addresses.
    #[inline]
    pub fn table_bytes<const VERSIONED: bool>(
        fields: usize,
        layout: TableLayout<VERSIONED>,
        length: u64,
    ) -> Result<Vec<u8>, BuildError> {
        layout.check_version()?;
        layout.header_length(fields)?;

        let (sized, offset_type) = (layout.is_sized(), layout.offset_type());
        new_table_bytes(fields, length, sized, layout.header_version(), offset_type)
    }

    /// Returns the table's bytes.
    ///
    /// # Errors
    ///
    /// [`BuildError::NotAsSized`] if the fields didn't fill the bytes, as
    /// when they differ from those that the sizer added,
    /// [`BuildError::TooManyFields`] if one was written at an index past its
    /// table's fields, or [`BuildError::NotWholeStructs`] if an array of
    /// structs was given bytes that aren't whole structs.
    pub fn into_bytes(self) -> Result<Vec<u8>, BuildError> {
        if let Some(error) = self.error {
            return Err(error);
        }

        if self.bytes.len() != self.length {
            return Err(BuildError::NotAsSized {
                written: self.bytes.len(),
                length: self.length,
            });
        }

        Ok(self.bytes)
    }

    /// Starts the fields of a nested table or vector item of `fields`
    /// fields, after its parent's [`TableWriter::set_table()`] or
    /// [`TableWriter::set_vector()`]
    #[inline]
    pub fn start_table(&mut self, fields: usize) -> WriterParent {
        self.start_table_with_offset_type(fields, self.offset_type)
    }

    /// Starts the fields of a nested table or vector item that has an
    /// offset type of its own, as [`TableWriter::start_table()`] starts one
    /// of its parent's. The table's offsets, and the counts, lengths and
    /// ends within it, are of `offset_type`, until
    /// [`TableWriter::end_table()`] returns to the parent's.
    ///
    /// The writer doesn't check the table's length against `offset_type`:
    /// the sizer does. Size the table with a [`TableSizer`] of its own, of a
    /// headerless layout of `offset_type`, whose
    /// [`TableSizer::byte_length()`] fails when the table is too long for
    /// it, and add that length to the parent's sizer with
    /// [`TableSizer::add_table_bytes()`]. A table written longer than its
    /// offset type addresses, without that check, has offsets that readers
    /// misread.
    // Each field has a slot in a table of at most u32::MAX bytes. Keeping
    // its count in a u32 leaves room for the offset type in two words on
    // 64-bit hosts.
    #[allow(clippy::cast_possible_truncation)]
    #[inline]
    pub fn start_table_with_offset_type(
        &mut self,
        fields: usize,
        offset_type: OffsetType,
    ) -> WriterParent {
        let parent = WriterParent {
            table: self.table,
            fields: self.fields as u32,
            offset_type: self.offset_type,
        };
        self.offset_type = offset_type;

        let start = self.bytes.len();
        self.table = start;
        self.slots = start;
        // Without room for its slots, the table has no fields to write, so
        // that no slot is looked for past the bytes
        let slots = fields.checked_mul(self.offset_type.size());
        if let Some(slots) = slots.filter(|&slots| slots <= self.room()) {
            self.push_zeros(slots);
            self.fields = fields;
        } else {
            self.fail();
            self.fields = 0;
        }

        parent
    }

    /// Ends the fields of the table that [`TableWriter::start_table()`]
    /// started
    // The parent is taken back, so that the table can't end twice
    #[allow(clippy::needless_pass_by_value)]
    #[inline]
    pub const fn end_table(&mut self, parent: WriterParent) {
        self.table = parent.table;
        self.fields = parent.fields as usize;
        self.offset_type = parent.offset_type;
        // Only the root starts at 0, and only its offsets follow a header
        self.slots = if parent.table == 0 {
            self.header_size
        } else {
            parent.table
        };
    }

    scalar_setters!(
        set_i8(i8),
        set_u8(u8),
        set_i16(i16),
        set_u16(u16),
        set_i32(i32),
        set_u32(u32),
        set_i64(i64),
        set_u64(u64),
        set_f32(f32),
        set_f64(f64)
    );

    /// Writes float16 field `index`, `value` rounded to the nearest float16
    /// as [`F16::from_f32()`] rounds it
    #[inline]
    pub fn set_f16(&mut self, index: usize, value: f32) {
        self.set_offset(index);
        self.push(&F16::f32_to_le_bytes(value));
    }

    array_setters!(
        set_i8_array(i8),
        set_u8_array(u8),
        set_i16_array(i16),
        set_u16_array(u16),
        set_i32_array(i32),
        set_u32_array(u32),
        set_i64_array(i64),
        set_u64_array(u64),
        set_f16_array(F16),
        set_f32_array(f32),
        set_f64_array(f64)
    );

    /// Writes array field `index` of bools, as a `u8` array of 1 for each
    /// true value and 0 for each false one
    #[inline]
    pub fn set_bool_array(&mut self, index: usize, values: &[bool]) {
        self.start_array(index, values.len(), Alignment::One);

        // Converted with `u8::from()` rather than viewed as bytes, which
        // takes unsafe code: LLVM compiles both to the same `memcpy`, and a
        // table of 1,000 bools took 41.2 ns to write either way, and of
        // 100,000 1.29 µs and 1.30 µs, in Rust 1.100
        if values.len() <= self.room() {
            let bytes = values.iter().map(|&value| u8::from(value));
            self.bytes.extend(bytes);
        } else {
            self.fail();
        }
    }

    /// Writes string field `index`, as its UTF-8 bytes
    #[inline]
    pub fn set_str(&mut self, index: usize, string: &str) {
        self.set_offset(index);
        self.push_slot(string.len());
        self.push(string.as_bytes());
    }

    /// Writes string field `index` as [`TableWriter::set_str()`] does, with
    /// up to 16 bytes copied by their ends, for `TableBuilder`, whose
    /// writing of a string is emitted once
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn set_str_by_ends(&mut self, index: usize, string: &str) {
        self.set_offset(index);
        self.push_slot(string.len());
        self.push_by_ends(string.as_bytes());
    }

    /// Writes struct field `index` from its bytes: its scalars,
    /// little-endian, one after another, which are written as they are,
    /// without padding
    #[inline]
    pub fn set_struct(&mut self, index: usize, bytes: &[u8]) {
        self.set_offset(index);
        self.push_by_ends(bytes);
    }

    /// Writes field `index`, an array of structs of `size` bytes each, from
    /// their bytes one after another, which it counts. It's padded so that
    /// the structs start at a multiple of `alignment` from the start of the
    /// table, which is the size of the structs' largest scalar.
    ///
    /// [`TableWriter::into_bytes()`] returns [`BuildError::NotWholeStructs`]
    /// if `size` is 0 or the bytes aren't a whole number of structs.
    #[inline]
    pub fn set_struct_array(
        &mut self,
        index: usize,
        bytes: &[u8],
        size: usize,
        alignment: Alignment,
    ) {
        let length = bytes.len();
        if size == 0 || !length.is_multiple_of(size) {
            self.error
                .get_or_insert(BuildError::NotWholeStructs { length, size });
            return;
        }

        self.start_array(index, length / size, alignment);
        self.push(bytes);
    }

    /// Writes field `index`, an array of a struct for each of `structs`, each
    /// the `N` bytes that `to_bytes` returns for it: its scalars,
    /// little-endian, one after another. It writes them as
    /// [`TableWriter::set_struct_array()`] writes the bytes of every struct,
    /// without collecting them first. It's padded so that the structs start
    /// at a multiple of `alignment` from the start of the table, which is the
    /// size of the structs' largest scalar.
    ///
    /// `to_bytes` takes each of `structs` by reference, so they needn't be
    /// `Copy`, nor the structs themselves: the generated code converts the
    /// items it's given into its structs there.
    ///
    /// [`TableWriter::into_bytes()`] returns [`BuildError::NotWholeStructs`]
    /// if `N` is 0.
    ///
    /// ```
    /// use tafla::{Alignment, TableLayout, TableSizer};
    ///
    /// let points: [(u16, u16); 2] = [(1, 2), (3, 4)];
    /// let to_bytes = |&(x, y): &(u16, u16)| {
    ///     let [x0, x1] = x.to_le_bytes();
    ///     let [y0, y1] = y.to_le_bytes();
    ///     [x0, x1, y0, y1]
    /// };
    ///
    /// let mut sizer = TableSizer::new(1, TableLayout::DEFAULT)?;
    /// sizer.add_struct_array(points.len(), 4, Alignment::Two);
    /// let mut writer = sizer.writer()?;
    /// writer.set_structs(0, &points, to_bytes, Alignment::Two);
    ///
    /// let bytes = writer.into_bytes()?;
    /// assert_eq!(bytes, [4, 0, 0, 0, 2, 0, 0, 0, 1, 0, 2, 0, 3, 0, 4, 0]);
    /// # Ok::<(), tafla::BuildError>(())
    /// ```
    #[inline]
    pub fn set_structs<'s, T, const N: usize>(
        &mut self,
        index: usize,
        structs: &'s [T],
        to_bytes: impl FnMut(&'s T) -> [u8; N],
        alignment: Alignment,
    ) {
        if N == 0 {
            self.error
                .get_or_insert(BuildError::NotWholeStructs { length: 0, size: N });
            return;
        }

        self.start_array(index, structs.len(), alignment);
        self.push_fixed::<_, N, 0>(structs, to_bytes);
    }

    /// Writes field `index` as absent: an offset of 0 and no value, which a
    /// reader finds by comparing the field's offset, from
    /// `TableReader::root_offset()`, with 0, or one from
    /// `TableReader::field_offset()` with the nested table's position,
    /// before it reads the field. The sizer adds nothing for it. Only a
    /// format whose readers make that check for the field, such as code
    /// generated from a schema that declares it optional, can leave it out.
    ///
    /// ```
    /// use tafla::{TableLayout, TableReader, TableSizer};
    ///
    /// let name: Option<&str> = None;
    ///
    /// let mut sizer = TableSizer::new(2, TableLayout::DEFAULT)?;
    /// sizer.add_u32();
    /// if let Some(name) = name {
    ///     sizer.add_str(name);
    /// }
    ///
    /// let mut writer = sizer.writer()?;
    /// writer.set_u32(0, 7);
    /// match name {
    ///     Some(name) => writer.set_str(1, name),
    ///     None => writer.set_absent(1),
    /// }
    /// let bytes = writer.into_bytes()?;
    ///
    /// let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
    /// assert_eq!(reader.root_offset(1)?, 0);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[inline]
    pub fn set_absent(&mut self, index: usize) {
        if index >= self.fields {
            self.error.get_or_insert(BuildError::TooManyFields {
                fields: self.fields,
            });
            return;
        }

        // The slot is 0 since the table started, but the writer writes the
        // offset as it writes every other
        let slot = self.slots + index * self.offset_type.size();
        self.set_slot(slot, 0);
    }

    /// Writes the offset of nested table field `index`, padded to start at a
    /// multiple of `alignment`, whose fields then follow between
    /// [`TableWriter::start_table()`] and [`TableWriter::end_table()`]
    #[inline]
    pub fn set_table(&mut self, index: usize, alignment: Alignment) {
        let offset = self.bytes.len().wrapping_sub(self.table);
        self.push_zeros(alignment.padding(offset));
        self.set_offset(index);
    }

    /// Writes the offset and count of vector field `index`, of `count`
    /// tables, whose items then follow, each between
    /// [`TableWriter::start_table()`] and [`TableWriter::end_table()`] and
    /// then [`TableWriter::set_item_end()`]
    // Inlined, as `start_array()` is: called out of line from the generated
    // code of a vector of tables, it took the writer's address, which kept
    // the writer's fields in memory. A vector of 100 tables took 141
    // instructions rather than 159 to write, and 121 ns rather than 151 ns
    // with the rest of the writer's calls inlined.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub fn set_vector(&mut self, index: usize, count: usize) -> VectorPosition {
        self.set_offset(index);

        let position = self.bytes.len();
        // The count, and then the end of each item, which is written after
        // the item. Without room for them, the vector has no items to end.
        let width = self.offset_type.size();
        let slots = count
            .checked_add(1)
            .and_then(|slots| slots.checked_mul(width));
        if slots.is_none_or(|slots| slots > self.room()) {
            self.fail();
            return VectorPosition { position, count: 0 };
        }

        self.push_slot(count);
        self.push_zeros(count * width);

        VectorPosition { position, count }
    }

    /// Writes the offset and count of vector field `index`, of `count`
    /// tables, as [`TableWriter::set_vector()`] does, for a vector whose
    /// items each start at a multiple of `alignment` from the table's
    /// start, so that a reader borrows their typed arrays in place.
    /// `alignment` is the items' own: the largest element size of the arrays
    /// that they and the tables nested in them hold.
    ///
    /// The padding of the first item lies before the vector's count, so
    /// that the item still follows the ends, where readers look for it. Each
    /// item then ends with [`TableWriter::set_item_end_aligned()`], which
    /// pads before the next one. An empty vector takes no padding, and
    /// neither does one of [`Alignment::One`], which is written as
    /// `set_vector()` writes it.
    ///
    /// The sizer takes no call of its own for it: add the vector with
    /// [`TableSizer::add_vector()`], and then call
    /// [`TableSizer::add_table()`] with `alignment` before each item's
    /// [`TableSizer::start_table()`], the first included. The sizer then
    /// pads the first item after the count and the ends, and the writer
    /// before them, which is the same number of bytes.
    ///
    /// A vector whose padding, count and ends don't fit in the bytes that
    /// the sizer counted fails as one that `set_vector()` has no room for,
    /// before any of them is written.
    #[inline]
    pub fn set_vector_aligned(
        &mut self,
        index: usize,
        count: usize,
        alignment: Alignment,
    ) -> VectorPosition {
        if count != 0 && alignment != Alignment::One {
            let Some(padding) = self.vector_padding(count, alignment) else {
                self.set_offset(index);
                self.fail();

                return VectorPosition {
                    position: self.bytes.len(),
                    count: 0,
                };
            };
            self.push_zeros(padding);
        }

        self.set_vector(index, count)
    }

    /// Writes the end of item `item` of a vector that
    /// [`TableWriter::set_vector_aligned()`] started with `alignment`, as
    /// [`TableWriter::set_item_end()`] does, after the padding that the
    /// next item needs, which the end includes. The last item takes none,
    /// so the vector ends where its last item does.
    #[inline]
    pub fn set_item_end_aligned(
        &mut self,
        vector: VectorPosition,
        item: usize,
        alignment: Alignment,
    ) {
        if alignment != Alignment::One && item < vector.count.saturating_sub(1) {
            self.push_zeros(alignment.padding(self.bytes.len().wrapping_sub(self.table)));
        }
        self.set_item_end(vector, item);
    }

    /// Writes field `index`, a vector of tables of `N` bytes each.
    /// `to_bytes` returns one whole table, including its own offsets.
    /// If the vector fits, it runs for each item in order, even if `N` is 0.
    ///
    /// For generated code, which has called [`TableSizer::add_vector()`]
    /// and [`TableSizer::add_table_bytes()`] for the vector and its items.
    /// Like the latter, this method is outside the compatibility promise
    /// of the rest of the API.
    #[inline]
    pub fn set_fixed_vector<'s, T, const N: usize>(
        &mut self,
        index: usize,
        tables: &'s [T],
        to_bytes: impl FnMut(&'s T) -> [u8; N],
    ) {
        self.set_offset(index);
        self.push_slot(tables.len());
        match self.offset_type {
            OffsetType::Uint8 => self.push_fixed::<_, N, 1>(tables, to_bytes),
            OffsetType::Uint16 => self.push_fixed::<_, N, 2>(tables, to_bytes),
            OffsetType::Uint32 => self.push_fixed::<_, N, 4>(tables, to_bytes),
        }
    }

    /// Writes vector of strings field `index`: its count, the end of each
    /// string, counted from the vector's position, and then each string's
    /// UTF-8 bytes, one after another, as `TableBuilder::set_str_vector()`
    /// writes them. The ends are known from the strings' lengths, so they're
    /// written before the strings rather than after each.
    #[inline]
    pub fn set_str_vector<S: AsRef<str>>(&mut self, index: usize, strings: &[S]) {
        self.set_offset(index);

        // The count and the ends. Without room for them, the strings aren't
        // written either, so that no end is written past the bytes.
        let width = self.offset_type.size();
        let count = strings.len();
        let slots = count
            .checked_add(1)
            .and_then(|slots| slots.checked_mul(width));
        let Some(slots) = slots.filter(|&slots| slots <= self.room()) else {
            self.fail();
            return;
        };

        self.push_slot(count);
        // Saturating, since only strings longer than the table can overflow,
        // which then fail to fit
        let mut end = slots;
        for string in strings {
            end = end.saturating_add(string.as_ref().len());
            self.push_slot(end);
        }
        for string in strings {
            self.push_by_ends(string.as_ref().as_bytes());
        }
    }

    /// Writes the end of item `item` of the vector, which was just written
    #[inline]
    pub fn set_item_end(&mut self, vector: VectorPosition, item: usize) {
        if item >= vector.count {
            self.fail();
            return;
        }

        // Each end counts from the vector's position, which is its count's
        let slot = vector.position + (item + 1) * self.offset_type.size();
        let end = self.bytes.len().saturating_sub(vector.position);
        self.set_slot(slot, end);
    }

    /// Writes a finished table's bytes as they are, its offsets and its
    /// fields, in place of the fields that [`TableWriter::start_table()`]
    /// and [`TableWriter::end_table()`] would enclose: after its parent's
    /// [`TableWriter::set_table()`], or as a vector item before its
    /// [`TableWriter::set_item_end()`]. The sizer adds it with
    /// [`TableSizer::add_table_bytes()`].
    ///
    /// It's for the tables that tafla-gen's code writes whole, those of
    /// fields whose sizes the schema fixes, as C++'s `copy_table()` writes
    /// them, and for those that `TableBuilder` can't write in place: tables
    /// nested as bytes, and builders with a header.
    /// Like [`TableSizer::add_table_bytes()`], it's outside the compatibility
    /// promise of the rest of the API.
    #[inline]
    pub fn copy_table(&mut self, table: &[u8]) {
        self.push(table);
    }

    // Inlined, as `start_array()` is
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn set_elements<T: Element>(&mut self, index: usize, values: &[T]) {
        self.start_array(index, values.len(), T::ALIGNMENT);

        if size_of_val(values) <= self.room() {
            extend_elements(values, &mut self.bytes);
        } else {
            self.fail();
        }
    }

    /// The padding before the count of a vector of `count` items, which
    /// brings the first item, after the count and the ends, to a multiple of
    /// `alignment` from the table's start, or `None` when the table has no
    /// room for the padding, the count and the ends together. It's found
    /// before the padding is written, so that a vector that doesn't fit
    /// fails where it would start: with room for its padding alone,
    /// `set_vector()` would fail after it.
    #[inline]
    fn vector_padding(&self, count: usize, alignment: Alignment) -> Option<usize> {
        let width = self.offset_type.size();
        let slots = count.checked_add(1)?.checked_mul(width)?;
        // Wrapping, since only the remainder matters
        let first = self
            .bytes
            .len()
            .wrapping_sub(self.table)
            .wrapping_add(slots);
        let padding = alignment.padding(first);

        (slots.checked_add(padding)? <= self.room()).then_some(padding)
    }

    /// Pads an array so that its elements, after its count, are aligned, and
    /// writes its offset and count
    // Inlined into the generated code, as `TableSizer::writer()` is: each
    // call out of line takes the writer's address, which keeps its fields in
    // memory rather than in registers, and its code branches on the offset
    // type, which isn't a constant there. Inlining it alone left
    // `set_elements()` out of line instead.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn start_array(&mut self, index: usize, count: usize, alignment: Alignment) {
        // Wrapping, since only the remainder matters
        let offset = (self.bytes.len() + self.offset_type.size()).wrapping_sub(self.table);
        self.push_zeros(alignment.padding(offset));
        self.set_offset(index);
        self.push_slot(count);
    }

    /// Writes the offset of field `index` of the table being written, which
    /// is where the field starts
    #[inline]
    fn set_offset(&mut self, index: usize) {
        if index >= self.fields {
            self.error.get_or_insert(BuildError::TooManyFields {
                fields: self.fields,
            });
            return;
        }

        // The table's slots were written when it started, so the slot lies
        // within the bytes, and the offset within the table's length
        let slot = self.slots + index * self.offset_type.size();
        let offset = self.bytes.len().saturating_sub(self.table);
        self.set_slot(slot, offset);
    }

    /// The bytes left of the table's length, which is the bytes' capacity.
    ///
    /// Counting them from the capacity, rather than from `length`, lets the
    /// compiler see that `Vec`'s own check before each append passes, and
    /// drop its path to reallocate. That path took the bytes' address, which
    /// kept the writer's fields in memory rather than in registers: the
    /// generated code wrote a vector of 100 nested tables in 0.84 µs rather
    /// than 0.96 µs, and a document of 100 rows in 64 ns rather than 73 ns.
    #[inline]
    const fn room(&self) -> usize {
        self.bytes.capacity() - self.bytes.len()
    }

    /// Appends fixed-size items. Each table needs a W-byte end,
    /// while adjacent structs have no ends (W = 0). Constant-size
    /// chunks let the compiler combine byte stores. Extending from a
    /// `flat_map` can leave a call per byte when compiled separately.
    #[inline]
    fn push_fixed<'s, T, const N: usize, const W: usize>(
        &mut self,
        items: &'s [T],
        mut to_bytes: impl FnMut(&'s T) -> [u8; N],
    ) {
        let count = items.len();
        let length = N.checked_add(W).and_then(|item| count.checked_mul(item));
        let Some(length) = length else {
            self.fail();
            return;
        };

        let start = self.bytes.len();
        let Some(output) = self.bytes.spare_capacity_mut().get_mut(..length) else {
            self.fail();
            return;
        };
        let (ends, bodies) = output.split_at_mut(count * W);
        if W != 0 {
            // Ends include the count slot and all the end slots.
            let mut end = W + ends.len();
            ends.as_chunks_mut::<W>().0.iter_mut().for_each(|slot| {
                end += N;
                slot.write_copy_of_slice(&end.to_le_bytes()[..W]);
            });
        }

        if N == 0 {
            for item in items {
                let _ = to_bytes(item);
            }
        } else {
            let bodies = bodies.as_chunks_mut::<N>().0;
            items.iter().zip(bodies).for_each(|(item, body)| {
                body.write_copy_of_slice(&to_bytes(item));
            });
        }

        // SAFETY: the checked slice of spare capacity holds exactly
        // count * W bytes of ends and count * N of bodies. Both
        // loops have initialized every byte before the length changes,
        // even if N is zero (no body bytes). A panic in to_bytes leaves
        // the spare capacity outside the vector's length.
        unsafe { self.bytes.set_len(start + length) };
    }

    /// Appends `bytes` if the writer hasn't failed and the table has room
    // After an error, `into_bytes()` discards the bytes. Returning here
    // lets LLVM share failure paths across fields. Without this check,
    // inlining `byte_length()` added register moves even between successful
    // string writes.
    #[inline]
    fn push(&mut self, bytes: &[u8]) {
        if self.error.is_some() {
            // This return bypasses the cold call to `fail()`.
            std::hint::cold_path();
            return;
        }

        if bytes.len() <= self.room() {
            self.bytes.extend_from_slice(bytes);
        } else {
            self.fail();
        }
    }

    /// Appends `bytes` as [`TableWriter::push()`] does, but copies up to 16
    /// bytes, such as a short string's or a struct's, by their ends, rather
    /// than by a call to `memcpy()` with a run-time length: two loads and
    /// two stores of 8, 4, 2 or 1 bytes, which overlap when there are fewer
    /// than twice as many. Constant lengths, such as a generated struct's,
    /// fold to their own copy.
    ///
    /// It's for code that is emitted once and copies many short lengths
    /// known only at run time: `TableBuilder`'s strings and structs, and the
    /// items of a vector of strings. Each copy is about 55 instructions: in
    /// each string field of tafla-gen's code, the 16 fields of the strings
    /// benchmark took 1.11 to 1.44 times as long to write, at every length.
    // No bytes are a single test, first, as in C++'s writer: tested last,
    // tables of 16 empty strings took 1.10 times as long to build. Called
    // out of line, as `#[inline]` left it, it took the writer's address,
    // which kept the writer's fields in memory.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn push_by_ends(&mut self, bytes: &[u8]) {
        let length = bytes.len();
        if length > self.room() {
            self.fail();
            return;
        }

        if length == 0 {
            return;
        }
        match length {
            17.. => self.bytes.extend_from_slice(bytes),
            8.. => self.push_ends::<8>(bytes),
            4.. => self.push_ends::<4>(bytes),
            2.. => self.push_ends::<2>(bytes),
            _ => self.push_ends::<1>(bytes),
        }
    }

    /// Appends `bytes`, of `N` to `2 * N`, for which the table has room, as
    /// their first `N` and their last `N`, which overlap when there are
    /// fewer than `2 * N`: two loads and two stores of a constant length.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn push_ends<const N: usize>(&mut self, bytes: &[u8]) {
        let length = bytes.len();
        let (Some(first), Some(last)) = (bytes.first_chunk::<N>(), bytes.last_chunk::<N>()) else {
            return;
        };
        let spare = self.bytes.spare_capacity_mut();
        let Some(to) = spare.get_mut(..length).filter(|_| length <= 2 * N) else {
            return;
        };

        if let Some(to_first) = to.first_chunk_mut::<N>() {
            to_first.write_copy_of_slice(first);
        }
        if let Some(to_last) = to.last_chunk_mut::<N>() {
            to_last.write_copy_of_slice(last);
        }

        // SAFETY: The `length` bytes past the length lie within the
        // capacity, as `spare` holds them, and they're initialized: they're
        // at least `N` and at most `2 * N`, so their first `N` and their last
        // `N`, which were written, cover them.
        unsafe { self.bytes.set_len(self.bytes.len() + length) };
    }

    /// Appends `count` zeros, of padding or of slots written later, if the
    /// table has room for them
    #[inline]
    fn push_zeros(&mut self, count: usize) {
        if count <= self.room() {
            // From an iterator, which is inlined, rather than with
            // `resize()`: writing 100 tables that each nest another took
            // 0.92 µs rather than 1.38 µs
            self.bytes.extend(iter::repeat_n(0, count));
        } else {
            self.fail();
        }
    }

    // The slots, like the scalars, are copied at constant lengths, which are
    // single stores rather than calls to copy a slice. A value is at most
    // the table's length, which fits in the offsets, or it's truncated after
    // a write past the length failed.

    /// Appends a count, length or header slot
    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn push_slot(&mut self, value: usize) {
        match self.offset_type {
            OffsetType::Uint8 => self.push(&[value as u8]),
            OffsetType::Uint16 => self.push(&(value as u16).to_le_bytes()),
            OffsetType::Uint32 => self.push(&(value as u32).to_le_bytes()),
        }
    }

    /// Sets the offset or item end at `position`, if the bytes hold it
    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn set_slot(&mut self, position: usize, value: usize) {
        let Some(slot) = self.bytes.get_mut(position..) else {
            self.fail();
            return;
        };

        let set = match self.offset_type {
            OffsetType::Uint8 => set_le(slot, [value as u8]),
            OffsetType::Uint16 => set_le(slot, (value as u16).to_le_bytes()),
            OffsetType::Uint32 => set_le(slot, (value as u32).to_le_bytes()),
        };
        if !set {
            self.fail();
        }
    }

    /// Records that the fields differ from those sized, where the first that
    /// did was written
    // Generated code in another crate calls this after every checked write.
    // Without its body, which such a crate has only with `#[inline]` or
    // link-time optimization, LLVM must assume that the call changes any
    // field of the writer. A generated `serialize()` of fixed fields then
    // had up to twice the instructions, and took 1.1 to 1.4 times as long.
    #[inline]
    #[cold]
    fn fail(&mut self) {
        self.error.get_or_insert(BuildError::NotAsSized {
            written: self.bytes.len(),
            length: self.length,
        });
    }
}

/// The table that a nested table or vector item was started in, which
/// [`TableWriter::end_table()`] takes back
#[derive(Debug)]
#[must_use = "end_table() takes it back"]
pub struct WriterParent {
    table: usize,
    fields: u32,
    offset_type: OffsetType,
}

/// The position of a vector that [`TableWriter::set_vector()`] wrote, and
/// its count, which [`TableWriter::set_item_end()`] takes
#[derive(Clone, Copy, Debug)]
pub struct VectorPosition {
    position: usize,
    count: usize,
}

/// Returns an empty `Vec` with a capacity of `length`, holding the header of
/// a table of `fields` fields in its offset type: its length if it's
/// `sized`, and its `version`. The header's slots, which `length` holds,
/// fit in the offset type, as the caller checked.
#[allow(clippy::cast_possible_truncation)]
#[inline]
fn new_table_bytes(
    fields: usize,
    length: u64,
    sized: bool,
    version: Option<u32>,
    offset_type: OffsetType,
) -> Result<Vec<u8>, BuildError> {
    let Some(table_length) = u32::try_from(length)
        .ok()
        .filter(|&table_length| table_length <= offset_type.max_value())
        .and_then(|table_length| usize::try_from(table_length).ok())
    else {
        return Err(BuildError::TooLong {
            index: fields.saturating_sub(1),
            length,
            offset_type,
        });
    };

    let mut bytes = Vec::with_capacity(table_length);
    let version = version.map(|version| version as usize);
    for value in [sized.then_some(table_length), version]
        .into_iter()
        .flatten()
    {
        match offset_type {
            OffsetType::Uint8 => bytes.push(value as u8),
            OffsetType::Uint16 => bytes.extend_from_slice(&(value as u16).to_le_bytes()),
            OffsetType::Uint32 => bytes.extend_from_slice(&(value as u32).to_le_bytes()),
        }
    }

    Ok(bytes)
}

/// Copies `value` to the start of `bytes`, if they're as long
#[inline]
fn set_le<const N: usize>(bytes: &mut [u8], value: [u8; N]) -> bool {
    bytes
        .first_chunk_mut::<N>()
        .map(|slot| *slot = value)
        .is_some()
}

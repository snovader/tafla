use std::{borrow::Cow, mem};

use crate::{
    Alignment, BuildError, Element, F16, OffsetType, TableLayout, TableWriter,
    f16::bits_of,
    table_length::{array_head_bytes, str_vector_bytes, vector_bytes},
};

/// Builds a table, which a `TableReader` reads back.
///
/// A table is a header with one offset per field, after the table's total
/// length and version when its layout has them, followed by the fields in
/// the order they're set. Arrays, strings and vectors start with their
/// count, and a vector then holds the end of each item. Arrays of scalars
/// and of structs are padded so their elements are aligned from the start of
/// the table. Fields are read back by index with `TableReader::root_offset()`,
/// or `TableReader::field_offset()` for a table nested in another.
///
/// Setting a field records it, borrowing or owning its value, and
/// [`TableBuilder::into_bytes()`] or [`TableBuilder::to_bytes()`] then
/// writes every field through a `TableWriter`, into bytes of the table's
/// exact length. Tables nested from their builders are written by the same
/// writer, straight into this one, when they have no header. A nested
/// table, or each item of a vector of them, can also be
/// recorded in place, among this builder's own fields, with
/// [`TableBuilder::set_table_with()`] and
/// [`TableBuilder::set_vector_with()`], without a builder of its own.
///
/// A setter returns a [`BuildError`], and leaves the builder as it was, when
/// the table already holds all its fields or the field would make it too
/// long for the layout's offset type: longer than 255 bytes, 64 KiB or
/// 4 GiB. Errors are values rather than panics, since a WebAssembly build
/// that aborts on panic couldn't report them.
///
/// Builders nest in one another at any depth. Writing a nested table, and
/// dropping a builder that owns one, uses the thread's stack for each table
/// that it lies within, so a builder that would make more than
/// [`TableBuilder::MAX_IN_PLACE_DEPTH`] tables one within another, its
/// parent's own included, is written into its bytes when it's set, once
/// the table is known to take it, and nested as them. Tables recorded in
/// place, whose depth is the caller's own recursion, nest at most that
/// deep, and a table recorded deeper is [`BuildError::TooDeep`].
#[derive(Debug)]
pub struct TableBuilder<'a> {
    // Narrow fields, since the builder is inline in a field that nests it,
    // and every field is as large as the largest kind
    /// The fields that were set, each followed by the fields of the tables
    /// recorded in place in it
    values: Vec<Recorded<'a>>,
    /// The number of fields that the table holds, which a header of `uint32`
    /// offsets limits to fewer than 2^30
    fields: u32,
    /// The number of fields set so far
    set: u32,
    /// The table's length so far, which is where the next field goes
    length: u32,
    /// The version, when `versioned`
    version: u32,
    versioned: bool,
    sized: bool,
    /// Whether a field that was recorded owns its values, which only then
    /// need the records dropped one by one when `into_bytes()` frees them.
    /// It stays set when a table recorded in place is rolled back.
    owns: bool,
    offset_type: OffsetType,
    /// The largest alignment that a field needs from the table's start,
    /// which a parent pads this table to when it nests it, unless the parent
    /// owns it and was given another
    alignment: Alignment,
    /// How many tables writing this one and dropping it recurse into, one
    /// within another, this one included: the level of the deepest table
    /// nested in it, where this one is level 1, a table nested in it level
    /// 2, and a builder nested in a table at level `n` adds its own depth to
    /// `n`. Bytes add none, since they're copied as they are. It's at most
    /// `MAX_IN_PLACE_DEPTH`, since a nested builder that would make it
    /// deeper is nested as its bytes, and lies in the padding after the
    /// narrow fields.
    depth: u16,
}

/// The fewest fields that a builder makes room to record when it starts, its
/// own and those of the tables that it records in place, which it otherwise
/// records after growing its record by a reallocation. On macOS, allocating
/// room for 8 took about as long as for 4, while growing from 4 to 8 took
/// 40 ns more: a document of 4 fields, the last a table of 4 recorded in
/// place, was written in 149 ns rather than 188 ns, and a record of 4 fields
/// in the same time.
const MIN_RECORDED: usize = 8;

macro_rules! scalar_setters {
    ($($name:ident($type:ty) => $variant:ident($bits:ty)),*) => {$(
        #[doc = concat!("Sets a `", stringify!($type), "` field")]
        ///
        /// # Errors
        ///
        /// [`BuildError::TooManyFields`] if the table holds all its fields
        /// already, or [`BuildError::TooLong`] if the field would make it
        /// too long for its offset type.
        #[inline]
        pub fn $name(&mut self, value: $type) -> Result<(), BuildError> {
            let bits = <$bits>::from_ne_bytes(value.to_ne_bytes());
            self.add_field(Field::Scalar(Scalar::$variant(bits)))
        }
    )*};
}

macro_rules! array_setters {
    ($($name:ident($type:ty) => $variant:ident),*) => {$(
        #[doc = concat!(
            "Sets an array field of `", stringify!($type), "`, from a slice that ",
            "the builder borrows or a `Vec` that it owns until the table is written"
        )]
        ///
        /// # Errors
        ///
        /// [`BuildError::TooManyFields`] if the table holds all its fields
        /// already, or [`BuildError::TooLong`] if the field would make it
        /// too long for its offset type.
        #[inline]
        pub fn $name(&mut self, values: impl Into<Cow<'a, [$type]>>) -> Result<(), BuildError> {
            self.add_field(Field::Array(Array::$variant(values.into())))
        }
    )*};
}

impl<'a> TableBuilder<'a> {
    /// The most tables that a builder and the tables recorded in place in
    /// it nest one within another, the builder's own included, as
    /// tafla-gen counts how deep tables nest in place: the builder's own
    /// table is level 1, a table recorded in it with
    /// [`TableBuilder::set_table_with()`], or the items of a vector with
    /// [`TableBuilder::set_vector_with()`], level 2, and each table recorded
    /// in place in one of them another level.
    ///
    /// Writing a builder, and dropping one that owns the builders nested in
    /// it, takes the thread's stack in proportion to how deep tables nest,
    /// and a stack overflow aborts the process. So a builder that would
    /// make tables nest more than this deep, counting its own nested tables
    /// and the level of the table that it's set in, is written into its
    /// bytes when it's set, and they're copied as they are. Writing then
    /// recurses into at most this many tables.
    ///
    /// A builder set in the deepest table recorded in place is written into
    /// its bytes there, while the `fill` of each table around it is still
    /// running, so the stack then holds up to twice this many tables. When
    /// the builder nested this many tables, each of a layout with a header,
    /// which is written into bytes of its own, that took 1,168 KiB of stack
    /// in a debug build and 176 KiB in a release one on Apple silicon, and
    /// 688 KiB and 96 KiB on i686 Linux: within the 2 MiB that Rust gives a
    /// spawned thread by default, with room for larger frames on other
    /// targets and for the caller's own. At 384 it took 1,744 KiB in a debug
    /// build on Apple silicon, and at 512 it overflowed 2 MiB there.
    ///
    /// It's four times the 64 tables that tafla-gen lets a schema nest in
    /// place, which leaves room for tables nested through vectors, which a
    /// schema doesn't limit, and for callers that record tables in place by
    /// recursion of their own.
    pub const MAX_IN_PLACE_DEPTH: usize = 256;

    /// Starts a table of `fields` fields in `layout`, which its readers must
    /// use too, with the layout's version in its header when it has one.
    /// A nested table can have its own offset type.
    ///
    /// # Errors
    ///
    /// [`BuildError::VersionTooLarge`] if the layout's version doesn't fit
    /// in its offset type, or [`BuildError::HeaderTooLong`] if the header
    /// alone is too long for it.
    pub fn new<const VERSIONED: bool>(
        fields: usize,
        layout: TableLayout<VERSIONED>,
    ) -> Result<Self, BuildError> {
        Self::create(fields, layout, Vec::with_capacity)
    }

    /// Starts a table as [`TableBuilder::new()`] does, reserving room for
    /// `capacity` field records in all. Count the fields of the root table
    /// and of each table recorded in place, including every vector item.
    ///
    /// An accurate count from trusted inputs can save reallocations. A low
    /// estimate can cost more than leaving the builder to grow on its own.
    /// Field records can be larger than their values. An estimate above
    /// the offset type's field limit or a failed reservation is ignored.
    /// The number of fields to set is unchanged.
    ///
    /// # Errors
    ///
    /// The same layout and header errors as [`TableBuilder::new()`].
    pub fn with_field_capacity<const VERSIONED: bool>(
        fields: usize,
        layout: TableLayout<VERSIONED>,
        capacity: usize,
    ) -> Result<Self, BuildError> {
        let offset_type = layout.offset_type();
        let limit = offset_type.max_value() as usize >> offset_type.size_shift();

        Self::create(fields, layout, |minimum| {
            if capacity > minimum && capacity <= limit {
                let mut values = Vec::new();
                if values.try_reserve_exact(capacity).is_ok() {
                    return values;
                }
            }
            Vec::with_capacity(minimum)
        })
    }

    /// Check the header before allocating for at least the root's fields.
    /// Taking the allocation as a function keeps `new()`'s single allocation
    /// free of the estimate and its fallback.
    #[allow(clippy::cast_possible_truncation)]
    fn create<const VERSIONED: bool>(
        fields: usize,
        layout: TableLayout<VERSIONED>,
        allocate: impl FnOnce(usize) -> Vec<Recorded<'a>>,
    ) -> Result<Self, BuildError> {
        layout.check_version()?;
        let header = layout.header_length(fields)?;
        let version = layout.header_version();

        Ok(Self {
            values: allocate(fields.max(MIN_RECORDED)),
            // The header holds an offset of at least a byte per field
            fields: fields as u32,
            set: 0,
            length: header,
            version: version.unwrap_or(0),
            versioned: version.is_some(),
            sized: layout.is_sized(),
            owns: false,
            offset_type: layout.offset_type(),
            alignment: Alignment::One,
            depth: 1,
        })
    }

    /// Writes the table, at its exact size.
    ///
    /// # Errors
    ///
    /// [`BuildError::Incomplete`] if fewer fields were set than the table
    /// holds.
    pub fn to_bytes(&self) -> Result<Vec<u8>, BuildError> {
        self.check_complete()?;

        // The constructor checked the header and the version, and each
        // setter the table's length, so the writer fails only for a field
        // counted otherwise than it's written
        let version = self.versioned.then_some(self.version);
        let mut writer = TableWriter::new(
            self.length as usize,
            self.fields as usize,
            self.sized,
            version,
            self.offset_type,
        );
        self.write_fields(&mut writer);

        writer.into_bytes()
    }

    /// Writes the table, at its exact size, as [`TableBuilder::to_bytes()`]
    /// does, and frees the builder. Unless a field owns its values, it frees
    /// the records of its fields as a whole, rather than dropping each one,
    /// which would only find that it owns nothing.
    ///
    /// # Errors
    ///
    /// [`BuildError::Incomplete`] if fewer fields were set than the table
    /// holds.
    // Without an explicit `Drop`, which would make what the builder borrows
    // outlive the builder rather than only its last use
    pub fn into_bytes(self) -> Result<Vec<u8>, BuildError> {
        let bytes = self.to_bytes();
        self.free();

        bytes
    }

    /// Frees the builder, forgetting its records rather than dropping them
    /// unless a field owns its values, which frees their room without a
    /// call to drop each record
    fn free(self) {
        if !self.owns {
            self.values.into_iter().for_each(mem::forget);
        }
    }

    scalar_setters!(
        set_i8(i8) => U8(u8), set_u8(u8) => U8(u8),
        set_i16(i16) => U16(u16), set_u16(u16) => U16(u16),
        set_i32(i32) => U32(u32), set_u32(u32) => U32(u32),
        set_i64(i64) => U64(u64), set_u64(u64) => U64(u64),
        set_f32(f32) => U32(u32), set_f64(f64) => U64(u64)
    );

    array_setters!(
        set_i8_array(i8) => I8, set_u8_array(u8) => U8,
        set_i16_array(i16) => I16, set_u16_array(u16) => U16,
        set_i32_array(i32) => I32, set_u32_array(u32) => U32,
        set_i64_array(i64) => I64, set_u64_array(u64) => U64,
        set_f32_array(f32) => F32, set_f64_array(f64) => F64
    );

    /// Sets a float16 field, `value` rounded to the nearest float16 as
    /// [`F16::from_f32()`] rounds it
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if the table holds all its fields
    /// already, or [`BuildError::TooLong`] if the field would make it too
    /// long for its offset type.
    #[inline]
    pub fn set_f16(&mut self, value: f32) -> Result<(), BuildError> {
        let bits = F16::from_f32(value).to_bits();
        self.add_field(Field::Scalar(Scalar::U16(bits)))
    }

    /// Sets an array field of float16s, written as their bits, from a slice
    /// that the builder borrows or a `Vec` that it owns until the table is
    /// written
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if the table holds all its fields
    /// already, or [`BuildError::TooLong`] if the field would make it too
    /// long for its offset type.
    #[inline]
    pub fn set_f16_array(&mut self, values: impl Into<Cow<'a, [F16]>>) -> Result<(), BuildError> {
        // Recorded as their bits, which are written alike, so that the
        // builder's arrays have no kind of their own for float16s
        let bits = bits_of(values.into());
        self.add_field(Field::Array(Array::U16(bits)))
    }

    /// Sets an array field of bools, written as a `u8` array of 1 for each
    /// true value and 0 for each false one, from a slice that the builder
    /// borrows or a `Vec` that it owns until the table is written
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if the table holds all its fields
    /// already, or [`BuildError::TooLong`] if the field would make it too
    /// long for its offset type.
    #[inline]
    pub fn set_bool_array(&mut self, values: impl Into<Cow<'a, [bool]>>) -> Result<(), BuildError> {
        self.add_field(Field::Array(Array::Bool(values.into())))
    }

    /// Sets a string field, from a `&str` that the builder borrows or a
    /// `String` that it owns until the table is written
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if the table holds all its fields
    /// already, or [`BuildError::TooLong`] if the field would make it too
    /// long for its offset type.
    pub fn set_str(&mut self, string: impl Into<Cow<'a, str>>) -> Result<(), BuildError> {
        self.add_field(Field::String(string.into()))
    }

    /// Sets a vector of strings, from a slice of them that the builder
    /// borrows or a `Vec` that it owns until the table is written. The
    /// strings follow the end of each, which lets readers find any string
    /// without reading the others, and take no more bytes each than their
    /// end, where a vector of tables of one string takes each table's offset
    /// and the string's length too.
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if the table holds all its fields
    /// already, or [`BuildError::TooLong`] if the field would make it too
    /// long for its offset type.
    pub fn set_str_vector(
        &mut self,
        strings: impl Into<Cow<'a, [&'a str]>>,
    ) -> Result<(), BuildError> {
        self.add_field(Field::StrVector(strings.into().into()))
    }

    /// Sets the next field as absent: an offset of 0 and no value. A reader
    /// finds it by comparing the field's offset, from
    /// `TableReader::root_offset()`, with 0, or one from
    /// `TableReader::field_offset()` with the nested table's position,
    /// before it reads the field, so only a format whose readers make that
    /// check for the field can leave it out.
    ///
    /// ```
    /// use tafla::{TableBuilder, TableLayout, TableReader};
    ///
    /// let mut builder = TableBuilder::new(2, TableLayout::DEFAULT)?;
    /// builder.set_absent()?;
    /// builder.set_u8(7)?;
    /// let bytes = builder.to_bytes()?;
    ///
    /// let reader = TableReader::new(&bytes, TableLayout::DEFAULT);
    /// assert_eq!(reader.root_offset(0)?, 0);
    /// assert_eq!(reader.get_u8(reader.root_offset(1)?)?, 7);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if the table holds all its fields
    /// already. An absent field takes no bytes but its offset, which the
    /// table's header holds, so it never makes the table too long.
    pub fn set_absent(&mut self) -> Result<(), BuildError> {
        self.add_field(Field::Absent)
    }

    /// Sets a struct field from its bytes: its scalars, little-endian, one
    /// after another, which are written as they are, without padding. The
    /// builder borrows a slice or owns a `Vec` until the table is written.
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if the table holds all its fields
    /// already, or [`BuildError::TooLong`] if the field would make it too
    /// long for its offset type.
    pub fn set_struct(&mut self, bytes: impl Into<Cow<'a, [u8]>>) -> Result<(), BuildError> {
        self.add_field(Field::Struct(bytes.into()))
    }

    /// Sets an array of structs of `size` bytes each, from their bytes one
    /// after another, which it counts. It's padded so that the structs start
    /// at a multiple of `alignment` from the start of the table, which is
    /// the size of the structs' largest scalar.
    ///
    /// # Errors
    ///
    /// [`BuildError::NotWholeStructs`] if `size` is 0 or the bytes aren't a
    /// whole number of structs, or an error of any setter.
    pub fn set_struct_array(
        &mut self,
        bytes: impl Into<Cow<'a, [u8]>>,
        size: usize,
        alignment: Alignment,
    ) -> Result<(), BuildError> {
        let bytes = bytes.into();
        let length = bytes.len();
        if size == 0 || !length.is_multiple_of(size) {
            return Err(BuildError::NotWholeStructs { length, size });
        }

        self.add_field(Field::StructArray {
            bytes,
            size,
            alignment,
        })
    }

    /// Embeds a table, from its builder or its bytes, without a length prefix.
    /// Read a headerless table of the same offset type in place with
    /// `TableReader::field_offset()`. For a different layout, give a new
    /// reader the bytes from the field's position to the end of its parent.
    ///
    /// A builder, borrowed or owned, must have all its fields set. A
    /// headerless builder writes straight into its parent. A builder with
    /// a header writes into bytes of its own, which are copied.
    ///
    /// The nested table's arrays are aligned from its own start, so it's
    /// padded to start at a multiple of an alignment, which they need to be
    /// read in place. For a builder, that's the largest alignment of its
    /// arrays, of scalars and of structs, of its nested tables, and of the
    /// vectors that [`TableBuilder::set_vector_aligned()`] set on it, or 1
    /// if it has none of them. For bytes, it's 4, which suits tables of 8-, 16- and
    /// 32-bit elements; [`TableBuilder::set_table_aligned()`] takes another.
    ///
    /// # Errors
    ///
    /// [`BuildError::Incomplete`] if the builder has fields left to set, or
    /// an error of any setter.
    pub fn set_table(&mut self, table: impl Into<NestedTable<'a>>) -> Result<(), BuildError> {
        self.add_table(table.into(), 1)
    }

    /// Embeds a table like [`TableBuilder::set_table()`], padded to start at
    /// a multiple of `alignment`, such as [`Alignment::Eight`] for a table
    /// of 64-bit arrays given as bytes
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_table()`].
    pub fn set_table_aligned(
        &mut self,
        table: impl Into<NestedTable<'a>>,
        alignment: Alignment,
    ) -> Result<(), BuildError> {
        self.add_table(table.into().aligned(alignment), 1)
    }

    /// Writes a vector of tables, from their builders or their bytes, after
    /// the end of each, which lets readers find any item without reading the
    /// others. Builders must have all their fields set, and are written as
    /// `set_table()` writes them: straight into this table, or into bytes of
    /// their own, in their own layout, and copied. Items aren't padded, so
    /// their arrays are read in place only when they happen to be aligned:
    /// [`TableBuilder::set_vector_aligned()`] pads them.
    ///
    /// # Errors
    ///
    /// [`BuildError::Incomplete`] if a builder has fields left to set, or an
    /// error of any setter.
    pub fn set_vector<I>(&mut self, items: I) -> Result<(), BuildError>
    where
        I: IntoIterator,
        I::Item: Into<NestedTable<'a>>,
    {
        self.add_vector(items.into_iter().map(Into::into).collect(), 1)
    }

    /// Writes a vector of tables as [`TableBuilder::set_vector()`] does,
    /// with each item padded to start at a multiple of `alignment` from
    /// this table's start, so that a reader borrows the items' typed arrays
    /// in place: [`Alignment::Eight`] for items that hold 64-bit arrays, or
    /// the largest element size of the arrays that the items and the tables
    /// nested in them hold. This table then needs `alignment` itself, as it
    /// would for an array of such elements.
    ///
    /// The padding of the first item lies before the vector's count, and
    /// that of each later item after the item before it, whose end includes
    /// it. The last item has no padding after it, and an empty vector has
    /// none at all. The padding counts towards this table's length, not
    /// the items': an item as long as its own offset type allows still
    /// fits. [`Alignment::One`] writes the bytes that `set_vector()` writes.
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_vector()`], of which
    /// [`BuildError::TooLong`] is also that of a table that the padding
    /// makes too long for its offset type.
    pub fn set_vector_aligned<I>(
        &mut self,
        items: I,
        alignment: Alignment,
    ) -> Result<(), BuildError>
    where
        I: IntoIterator,
        I::Item: Into<NestedTable<'a>>,
    {
        let items = items.into_iter().map(Into::into).collect();
        self.add_aligned_vector(items, alignment, 1)
    }

    /// Records a table of `fields` fields nested in this one, in place, as a
    /// nested builder would be, but without a builder of its own: `fill`
    /// sets its fields, in order, on the [`InPlaceTable`] that it's given,
    /// whose setters record each among this builder's own fields. The table
    /// has no header and this table's offset type, as a builder that
    /// [`TableBuilder::set_table()`] writes in place, and is padded as
    /// `set_table()` pads a builder: to start at a multiple of the largest
    /// alignment of its fields.
    ///
    /// The builder is borrowed while `fill` runs, which sets the table's
    /// fields only through the `InPlaceTable`.
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if this table holds all its fields
    /// already, [`BuildError::HeaderTooLong`] if the nested table's header
    /// alone is too long for the offset type, [`BuildError::Incomplete`] if
    /// `fill` leaves its fields unset, [`BuildError::TooDeep`] if the table
    /// would lie deeper than [`TableBuilder::MAX_IN_PLACE_DEPTH`], before
    /// `fill` runs, or an error of any setter, each
    /// converted into `E`, or the error that `fill` returns. Each leaves the
    /// builder as it was, as a panic in `fill` does.
    pub fn set_table_with<E, F>(&mut self, fields: usize, fill: F) -> Result<(), E>
    where
        E: From<BuildError>,
        F: FnOnce(&mut InPlaceTable<'_, 'a>) -> Result<(), E>,
    {
        self.table_with(1, fields, fill)
    }

    /// Records a table in place as [`TableBuilder::set_table_with()`] does,
    /// in a table at `level`, the builder's own at 1
    #[allow(clippy::cast_possible_truncation)]
    fn table_with<E, F>(&mut self, level: u16, fields: usize, fill: F) -> Result<(), E>
    where
        E: From<BuildError>,
        F: FnOnce(&mut InPlaceTable<'_, 'a>) -> Result<(), E>,
    {
        // Room for the field, its table's header and its level, before
        // `fill` runs
        self.check_field(0)?;
        let header = self.in_place_header(fields)?;
        let level = self.in_place_level(level)?;
        // The header holds an offset of at least a byte per field
        let fields = fields as u32;

        let mut recording = Recording::start(
            self,
            Recorded::Table {
                fields,
                alignment: Alignment::One,
            },
        );
        let table = recording.record_table(fields, header, level, fill)?;

        // Padded from this table's length, as a nested builder is
        let padding = table
            .alignment
            .length_padding(u64::from(recording.parent.length));
        recording.set_alignment(table.alignment);
        recording.finish(padding + u64::from(table.length), table.alignment, level)?;

        Ok(())
    }

    /// Records a vector of `count` tables of `fields` fields each, in place,
    /// as [`TableBuilder::set_table_with()`] records one: `fill(index, item)`
    /// sets the fields of item `index`, for each in order. It writes the
    /// bytes that [`TableBuilder::set_vector()`] writes from a builder per
    /// item, without their allocations. Items aren't padded, as
    /// `set_vector()` doesn't pad them.
    ///
    /// ```
    /// use tafla::{BuildError, TableBuilder, TableLayout};
    ///
    /// let points = [(1.0_f32, 2.0_f32), (3.0, 4.0)];
    ///
    /// let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
    /// builder.set_vector_with(points.len(), 2, |index, point| {
    ///     let (x, y) = points[index];
    ///     point.set_f32(x)?;
    ///     point.set_f32(y)
    /// })?;
    /// let table = builder.to_bytes()?;
    /// # Ok::<(), BuildError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`BuildError::TooManyFields`] if this table holds all its fields
    /// already, [`BuildError::TooLong`] if the vector's count and its
    /// items' ends make it too long, before any item is recorded, with the
    /// length that they make it, or [`BuildError::TooDeep`] if there are
    /// items and they would lie deeper than
    /// [`TableBuilder::MAX_IN_PLACE_DEPTH`], and
    /// otherwise the errors of
    /// [`TableBuilder::set_table_with()`] for each item, or
    /// [`BuildError::TooLong`] if the items make the table too long. Each
    /// leaves the builder as it was, as a panic in `fill` does.
    pub fn set_vector_with<E, F>(&mut self, count: usize, fields: usize, fill: F) -> Result<(), E>
    where
        E: From<BuildError>,
        F: FnMut(usize, &mut InPlaceTable<'_, 'a>) -> Result<(), E>,
    {
        self.vector_with(1, count, fields, fill)
    }

    /// Records a vector of tables in place as
    /// [`TableBuilder::set_vector_with()`] does, in a table at `level`, the
    /// builder's own at 1
    #[allow(clippy::cast_possible_truncation)]
    fn vector_with<E, F>(
        &mut self,
        level: u16,
        count: usize,
        fields: usize,
        mut fill: F,
    ) -> Result<(), E>
    where
        E: From<BuildError>,
        F: FnMut(usize, &mut InPlaceTable<'_, 'a>) -> Result<(), E>,
    {
        // The count and the items' ends, which fail before any item is
        // recorded, and which leave room for fewer than 2^32 items
        let slots = vector_bytes(count, self.offset_type.size() as u64);
        let length = self.check_field(slots)?;
        let header = self.in_place_header(fields)?;
        // An empty vector nests no table, and lies at the table's level
        let level = if count == 0 {
            level
        } else {
            self.in_place_level(level)?
        };

        self.reserve_items(count, fields, length);
        // The header holds an offset of at least a byte per field
        let fields = fields as u32;
        let mut vector = Recording::start(
            self,
            Recorded::Vector {
                count: count as u32,
                fields,
            },
        );

        let mut byte_length = slots;
        for index in 0..count {
            let item = vector.record_table(fields, header, level, |item| fill(index, item))?;
            byte_length = byte_length.saturating_add(u64::from(item.length));
        }
        vector.finish(byte_length, Alignment::One, level)?;

        Ok(())
    }

    /// Makes room for a vector of `count` items of `fields` fields each,
    /// which leave the table `length` bytes long, so that recording them
    /// grows the fields at most a few times: for the vector and one record
    /// for each item's field, which is all of them unless they nest tables
    /// in place. Each field of an item needs an offset in its header, so
    /// it's never more than items that fit in the table record, and room
    /// that can't be reserved is left for recording to grow.
    fn reserve_items(&mut self, count: usize, fields: usize, length: u32) {
        let room =
            (self.offset_type.max_value() - length) as usize >> self.offset_type.size_shift();
        let records = count.saturating_mul(fields);
        if records <= room {
            let _ = self.values.try_reserve(1 + records);
        }
    }

    /// Nests a table in a table at `level`, the builder's own at 1
    #[allow(clippy::cast_possible_truncation)]
    fn add_table(&mut self, table: NestedTable<'a>, level: u16) -> Result<(), BuildError> {
        table.check_complete()?;
        let depth = nested_depth(level, table.depth());
        if depth > Self::MAX_IN_PLACE_DEPTH {
            return self.add_table_bytes(table, level);
        }

        self.add_field(Field::Table(table))?;
        // At most `MAX_IN_PLACE_DEPTH`
        self.depth = self.depth.max(depth as u16);

        Ok(())
    }

    /// Nests a table that would make tables nest too deep in a table at
    /// `level` as its bytes, once the table takes it as its next field
    #[cold]
    #[inline(never)]
    fn add_table_bytes(&mut self, table: NestedTable<'a>, level: u16) -> Result<(), BuildError> {
        let table = Field::Table(table);
        self.check_next(&table)?;
        let Field::Table(table) = table else {
            unreachable!("a table field")
        };

        self.add_field(Field::Table(table.into_bytes()?))?;
        self.depth = self.depth.max(level);

        Ok(())
    }

    /// Sets a vector of tables in a table at `level`, the builder's own at 1
    fn add_vector(
        &mut self,
        mut items: Vec<NestedTable<'a>>,
        level: u16,
    ) -> Result<(), BuildError> {
        let mut deepest = 0;
        for item in &items {
            item.check_complete()?;
            deepest = deepest.max(item.depth());
        }
        if nested_depth(level, deepest) > Self::MAX_IN_PLACE_DEPTH {
            let vector = Field::Vector(items);
            self.check_next(&vector)?;
            let Field::Vector(nested) = vector else {
                unreachable!("a vector field")
            };
            items = within_depth(nested, level)?;
            deepest = items.iter().map(NestedTable::depth).max().unwrap_or(0);
        }
        let depth = level + deepest;

        self.add_field(Field::Vector(items))?;
        self.depth = self.depth.max(depth);

        Ok(())
    }

    /// Sets a vector of tables that each start at a multiple of `alignment`
    /// in a table at `level`, as [`TableBuilder::add_vector()`] sets one
    /// whose items aren't padded
    // Apart from `add_vector()`, which is left as it was, so that a vector
    // without padding takes no check of an alignment, when it's set or
    // when it's written
    fn add_aligned_vector(
        &mut self,
        mut items: Vec<NestedTable<'a>>,
        alignment: Alignment,
        level: u16,
    ) -> Result<(), BuildError> {
        let mut deepest = 0;
        for item in &items {
            item.check_complete()?;
            deepest = deepest.max(item.depth());
        }
        if nested_depth(level, deepest) > Self::MAX_IN_PLACE_DEPTH {
            let vector = Field::AlignedVector(items, alignment);
            self.check_next(&vector)?;
            let Field::AlignedVector(nested, _) = vector else {
                unreachable!("an aligned vector field")
            };
            items = within_depth(nested, level)?;
            deepest = items.iter().map(NestedTable::depth).max().unwrap_or(0);
        }
        let depth = level + deepest;

        self.add_field(Field::AlignedVector(items, alignment))?;
        self.depth = self.depth.max(depth);

        Ok(())
    }

    /// Checks that the table takes `field` as its next field, as
    /// `add_field()` does, before a nested builder that's too deep is written
    /// into its bytes, which an error would discard
    fn check_next(&self, field: &Field<'a>) -> Result<(), BuildError> {
        let length = u64::from(self.length);
        let width = self.offset_type.size() as u64;
        self.check_field(field.length_after(length, width) - length)?;

        Ok(())
    }

    /// The level of a table recorded in place in a table at `level`, unless
    /// it's deeper than `MAX_IN_PLACE_DEPTH`. It's checked apart from
    /// `add_field()`, which every setter inlines, and only for tables
    /// recorded in place.
    const fn in_place_level(&self, level: u16) -> Result<u16, BuildError> {
        // `level` is at most `MAX_IN_PLACE_DEPTH`, so this fits
        let level = level + 1;
        if level as usize > Self::MAX_IN_PLACE_DEPTH {
            return Err(BuildError::TooDeep {
                index: self.set as usize,
            });
        }

        Ok(level)
    }

    /// Records a field after the padding that it needs. It checks the
    /// field as [`TableBuilder::check_field()`] does, inline rather than
    /// through it, which wrote a record in 78–80 ns rather than 82–84 ns, a
    /// document of 100 rows in 166–170 ns rather than 178 ns, and recorded
    /// the vector of 100 nested tables in place in 4.4 µs rather than 4.6 µs.
    // Inlined into each setter, with the field's padding, length and
    // alignment, which then fold for the setter's kind of field. Called out
    // of line, it took each field through memory and matched its kind: the
    // record was written in 84 ns rather than 69 ns, a document of 100 rows
    // in 169 ns rather than 129 ns, and 16 empty strings in 185 ns rather
    // than 166 ns.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn add_field(&mut self, field: Field<'a>) -> Result<(), BuildError> {
        let index = self.set as usize;
        if index == self.fields as usize {
            return Err(BuildError::TooManyFields {
                fields: self.fields as usize,
            });
        }

        let width = self.offset_type.size() as u64;
        let length = field.length_after(u64::from(self.length), width);

        self.length = u32::try_from(length)
            .ok()
            .filter(|&length| length <= self.offset_type.max_value())
            .ok_or(BuildError::TooLong {
                index,
                length,
                offset_type: self.offset_type,
            })?;
        self.set += 1;
        self.alignment = self.alignment.max(field.alignment());
        self.owns |= field.owns();
        self.values.push(Recorded::Field(field));

        Ok(())
    }

    /// The table's length with another field, of `byte_length` bytes with
    /// its padding. Checking the table's length here, rather than when
    /// writing it, reports a field too long for the layout from its own
    /// setter and leaves the builder as it was. Every offset, count, length
    /// and item end is at most the table's length, so that's the one value
    /// to check.
    fn check_field(&self, byte_length: u64) -> Result<u32, BuildError> {
        let index = self.set as usize;
        if index == self.fields as usize {
            return Err(BuildError::TooManyFields {
                fields: self.fields as usize,
            });
        }

        let length = u64::from(self.length).saturating_add(byte_length);
        u32::try_from(length)
            .ok()
            .filter(|&length| length <= self.offset_type.max_value())
            .ok_or(BuildError::TooLong {
                index,
                length,
                offset_type: self.offset_type,
            })
    }

    /// Counts a field, which makes the table `length` bytes long and needs
    /// `alignment` from its start
    fn count_field(&mut self, length: u32, alignment: Alignment) {
        self.set += 1;
        self.length = length;
        self.alignment = self.alignment.max(alignment);
    }

    const fn check_complete(&self) -> Result<(), BuildError> {
        if self.set == self.fields {
            Ok(())
        } else {
            Err(BuildError::Incomplete {
                set: self.set as usize,
                fields: self.fields as usize,
            })
        }
    }

    /// The length of the header of a table of `fields` fields recorded in
    /// place, which has no header slots and this table's offset type
    fn in_place_header(&self, fields: usize) -> Result<u32, BuildError> {
        let layout = TableLayout::DEFAULT.with_offset_type(self.offset_type);
        layout.header_length(fields)
    }

    const fn counters(&self) -> Counters {
        Counters {
            fields: self.fields,
            set: self.set,
            length: self.length,
            alignment: self.alignment,
        }
    }

    const fn restore(&mut self, counters: Counters) {
        self.fields = counters.fields;
        self.set = counters.set;
        self.length = counters.length;
        self.alignment = counters.alignment;
    }

    /// Writes the fields into the table that `writer` is writing, each at
    /// its index
    fn write_fields(&self, writer: &mut TableWriter) {
        self.write_table(writer, &self.values, self.fields as usize);
    }

    /// Writes the first `fields` fields of `values`, and the fields of the
    /// tables recorded in place in them, as the fields of the table that
    /// `writer` is writing, and returns the values after them. The values
    /// are passed as a slice rather than an iterator by reference, which
    /// keeps them in registers: the iterator wrote a record in 85 ns rather
    /// than 81 ns, and a document of 100 rows in 180 ns rather than 174 ns.
    fn write_table<'v>(
        &self,
        writer: &mut TableWriter,
        mut values: &'v [Recorded<'a>],
        fields: usize,
    ) -> &'v [Recorded<'a>] {
        for index in 0..fields {
            // Each table's fields were all recorded, as checking that it's
            // complete found, so they're there
            let Some((value, rest)) = values.split_first() else {
                break;
            };
            values = rest;

            match value {
                Recorded::Field(field) => field.write(writer, index),
                Recorded::Table { fields, alignment } => {
                    writer.set_table(index, *alignment);
                    values = self.write_in_place(writer, values, *fields as usize);
                }
                Recorded::Vector { count, fields } => {
                    let vector = writer.set_vector(index, *count as usize);
                    for item in 0..*count as usize {
                        values = self.write_in_place(writer, values, *fields as usize);
                        writer.set_item_end(vector, item);
                    }
                }
            }
        }

        values
    }

    /// Writes a table recorded in place, of the first `fields` fields of
    /// `values`, after a field's offset or before an item's end, and returns
    /// the values after its fields
    fn write_in_place<'v>(
        &self,
        writer: &mut TableWriter,
        values: &'v [Recorded<'a>],
        fields: usize,
    ) -> &'v [Recorded<'a>] {
        let parent = writer.start_table(fields);
        let values = self.write_table(writer, values, fields);
        writer.end_table(parent);

        values
    }

    /// Write a headerless table straight into its parent, even when it
    /// has a different offset type. This builder has already checked its size.
    fn write_nested(&self, writer: &mut TableWriter) {
        if !self.sized && !self.versioned {
            let parent =
                writer.start_table_with_offset_type(self.fields as usize, self.offset_type);
            self.write_fields(writer);
            writer.end_table(parent);
        } else if let Ok(table) = self.to_bytes() {
            // Its own writer fails only for a field counted otherwise than
            // it's written, and the parent's then fails too, for the bytes
            // left out
            writer.copy_table(&table);
        }
    }
}

/// What a builder counts of the table whose fields it's recording: its own,
/// or those of a table that it records in place
#[derive(Clone, Copy, Debug)]
struct Counters {
    fields: u32,
    set: u32,
    length: u32,
    alignment: Alignment,
}

/// A field that a builder records in place, a table or a vector of them,
/// whose tables' fields it records after the field's own record. While it's
/// recorded, the builder counts the fields of each table rather than its
/// own. Until it's finished, dropping it, as an error or a panic does,
/// leaves the builder as it was.
struct Recording<'b, 'a> {
    builder: &'b mut TableBuilder<'a>,
    /// What the builder counted of its own fields before the field
    parent: Counters,
    /// How deep the builder's tables nested before the field, which the
    /// tables nested in it deepen as they're recorded
    depth: u16,
    /// Where the field's record lies in the builder's values
    at: usize,
}

impl<'b, 'a> Recording<'b, 'a> {
    fn start(builder: &'b mut TableBuilder<'a>, field: Recorded<'a>) -> Self {
        let parent = builder.counters();
        let depth = builder.depth;
        let at = builder.values.len();
        builder.values.push(field);

        Self {
            builder,
            parent,
            depth,
            at,
        }
    }

    /// Records a table of `fields` fields, of a header of `header` bytes, at
    /// `level`, whose fields `fill` sets, and returns what the builder
    /// counted of it
    // Inlined into the caller's recursion, as LLVM inlined it before
    // `InPlaceTable` held its level. Called out of line, it recorded a
    // chain of 400 tables in place in 18.4 µs rather than 15.0 µs, in the
    // suite of nested builders that `benchmarks/` had then.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn record_table<E, F>(
        &mut self,
        fields: u32,
        header: u32,
        level: u16,
        fill: F,
    ) -> Result<Counters, E>
    where
        E: From<BuildError>,
        F: FnOnce(&mut InPlaceTable<'_, 'a>) -> Result<(), E>,
    {
        self.builder.restore(Counters {
            fields,
            set: 0,
            length: header,
            alignment: Alignment::One,
        });
        fill(&mut InPlaceTable {
            builder: &mut *self.builder,
            level,
        })?;
        self.builder.check_complete()?;

        let table = self.builder.counters();
        self.builder.restore(self.parent);

        Ok(table)
    }

    /// Sets the alignment of a table, which is known once its fields are
    fn set_alignment(&mut self, alignment: Alignment) {
        if let Some(Recorded::Table {
            alignment: table, ..
        }) = self.builder.values.get_mut(self.at)
        {
            *table = alignment;
        }
    }

    /// Counts the field as one of the builder's own, `byte_length` bytes
    /// long with its padding, needing `alignment` and holding tables at
    /// `level`, unless that makes the table too long, and keeps what was
    /// recorded
    fn finish(self, byte_length: u64, alignment: Alignment, level: u16) -> Result<(), BuildError> {
        let length = self.builder.check_field(byte_length)?;
        self.builder.count_field(length, alignment);
        self.builder.depth = self.builder.depth.max(level);
        std::mem::forget(self);

        Ok(())
    }
}

impl Drop for Recording<'_, '_> {
    fn drop(&mut self) {
        self.builder.values.truncate(self.at);
        self.builder.restore(self.parent);
        self.builder.depth = self.depth;
    }
}

/// The fields of a table that a [`TableBuilder`] records in place, as one of
/// its own fields or an item of a vector.
///
/// The builder's [`TableBuilder::set_table_with()`] and
/// [`TableBuilder::set_vector_with()`] give it to the function that sets the
/// fields. Its setters are the builder's, taking the same values and
/// returning the same errors, and record each field among the builder's own,
/// so the table needs no builder of its own and its fields are never copied.
#[derive(Debug)]
pub struct InPlaceTable<'b, 'a> {
    builder: &'b mut TableBuilder<'a>,
    /// The table's level: how many tables it lies within, and itself, the
    /// builder's own at level 1
    level: u16,
}

/// Setters of an [`InPlaceTable`], which are the builder's
macro_rules! in_place_setters {
    ($($name:ident($($argument:ident: $type:ty),*)),* $(,)?) => {$(
        #[doc = concat!("Sets a field as [`TableBuilder::", stringify!($name), "()`] does")]
        ///
        /// # Errors
        ///
        #[doc = concat!("The errors of [`TableBuilder::", stringify!($name), "()`].")]
        #[inline]
        pub fn $name(&mut self, $($argument: $type),*) -> Result<(), BuildError> {
            self.builder.$name($($argument),*)
        }
    )*};
}

impl<'a> InPlaceTable<'_, 'a> {
    in_place_setters!(
        set_i8(value: i8),
        set_u8(value: u8),
        set_i16(value: i16),
        set_u16(value: u16),
        set_i32(value: i32),
        set_u32(value: u32),
        set_i64(value: i64),
        set_u64(value: u64),
        set_f32(value: f32),
        set_f64(value: f64),
        set_f16(value: f32),
        set_i8_array(values: impl Into<Cow<'a, [i8]>>),
        set_u8_array(values: impl Into<Cow<'a, [u8]>>),
        set_i16_array(values: impl Into<Cow<'a, [i16]>>),
        set_u16_array(values: impl Into<Cow<'a, [u16]>>),
        set_i32_array(values: impl Into<Cow<'a, [i32]>>),
        set_u32_array(values: impl Into<Cow<'a, [u32]>>),
        set_i64_array(values: impl Into<Cow<'a, [i64]>>),
        set_u64_array(values: impl Into<Cow<'a, [u64]>>),
        set_f32_array(values: impl Into<Cow<'a, [f32]>>),
        set_f64_array(values: impl Into<Cow<'a, [f64]>>),
        set_f16_array(values: impl Into<Cow<'a, [F16]>>),
        set_bool_array(values: impl Into<Cow<'a, [bool]>>),
        set_str(string: impl Into<Cow<'a, str>>),
        set_absent(),
        set_struct(bytes: impl Into<Cow<'a, [u8]>>),
        set_struct_array(bytes: impl Into<Cow<'a, [u8]>>, size: usize, alignment: Alignment),
        set_str_vector(strings: impl Into<Cow<'a, [&'a str]>>),
    );

    /// Sets a field as [`TableBuilder::set_table()`] does
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_table()`].
    pub fn set_table(&mut self, table: impl Into<NestedTable<'a>>) -> Result<(), BuildError> {
        self.builder.add_table(table.into(), self.level)
    }

    /// Sets a field as [`TableBuilder::set_table_aligned()`] does
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_table_aligned()`].
    pub fn set_table_aligned(
        &mut self,
        table: impl Into<NestedTable<'a>>,
        alignment: Alignment,
    ) -> Result<(), BuildError> {
        let table = table.into().aligned(alignment);
        self.builder.add_table(table, self.level)
    }

    /// Sets a vector field as [`TableBuilder::set_vector()`] does
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_vector()`].
    pub fn set_vector<I>(&mut self, items: I) -> Result<(), BuildError>
    where
        I: IntoIterator,
        I::Item: Into<NestedTable<'a>>,
    {
        let items = items.into_iter().map(Into::into).collect();
        self.builder.add_vector(items, self.level)
    }

    /// Sets a vector field as [`TableBuilder::set_vector_aligned()`] does.
    /// Its items start at multiples of `alignment` from the start of the
    /// table recorded in place, which needs `alignment` itself.
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_vector_aligned()`].
    pub fn set_vector_aligned<I>(
        &mut self,
        items: I,
        alignment: Alignment,
    ) -> Result<(), BuildError>
    where
        I: IntoIterator,
        I::Item: Into<NestedTable<'a>>,
    {
        let items = items.into_iter().map(Into::into).collect();
        self.builder
            .add_aligned_vector(items, alignment, self.level)
    }

    /// Records a table nested in this one in place, as
    /// [`TableBuilder::set_table_with()`] does
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_table_with()`].
    pub fn set_table_with<E, F>(&mut self, fields: usize, fill: F) -> Result<(), E>
    where
        E: From<BuildError>,
        F: FnOnce(&mut InPlaceTable<'_, 'a>) -> Result<(), E>,
    {
        self.builder.table_with(self.level, fields, fill)
    }

    /// Records a vector of tables in place, as
    /// [`TableBuilder::set_vector_with()`] does
    ///
    /// # Errors
    ///
    /// The errors of [`TableBuilder::set_vector_with()`].
    pub fn set_vector_with<E, F>(&mut self, count: usize, fields: usize, fill: F) -> Result<(), E>
    where
        E: From<BuildError>,
        F: FnMut(usize, &mut InPlaceTable<'_, 'a>) -> Result<(), E>,
    {
        self.builder.vector_with(self.level, count, fields, fill)
    }
}

/// A table to nest with [`TableBuilder::set_table()`] or in
/// [`TableBuilder::set_vector()`]: a builder, borrowed or owned, or bytes.
///
/// A headerless builder writes straight into its parent. Bytes and
/// builders with a header are copied.
#[derive(Debug)]
pub struct NestedTable<'a>(Nested<'a>);

/// A table to nest, and the alignment that it's padded to as a field. An
/// owned builder keeps that as its own alignment: beside the builder, it
/// would make every field of its parent 8 bytes larger, since each is as
/// large as one that holds a builder.
#[derive(Debug)]
enum Nested<'a> {
    Builder(&'a TableBuilder<'a>, Alignment),
    OwnedBuilder(TableBuilder<'a>),
    Bytes(Cow<'a, [u8]>, Alignment),
}

/// How deep tables nest, counting the builder's own, through a field of a
/// table at `level` that nests tables `nested` deep, its own included. Both
/// are at most `MAX_IN_PLACE_DEPTH`, so it fits in a `u16`.
const fn nested_depth(level: u16, nested: u16) -> usize {
    level as usize + nested as usize
}

/// The items of a vector set in a table at `level`, each a builder written
/// into its bytes when it would nest tables deeper than `MAX_IN_PLACE_DEPTH`
// Apart from `TableBuilder::add_vector()`, which calls it only for such a
// vector, so that the loop isn't inlined there
#[cold]
#[inline(never)]
fn within_depth(
    items: Vec<NestedTable<'_>>,
    level: u16,
) -> Result<Vec<NestedTable<'_>>, BuildError> {
    items
        .into_iter()
        .map(|item| item.within_depth(level))
        .collect()
}

impl<'a> NestedTable<'a> {
    /// The table as a field of a table at `level`, written into its bytes
    /// if it's a builder that would make tables nest more than
    /// `MAX_IN_PLACE_DEPTH` deep, the builder's own included
    fn within_depth(self, level: u16) -> Result<Self, BuildError> {
        if nested_depth(level, self.depth()) <= TableBuilder::MAX_IN_PLACE_DEPTH {
            return Ok(self);
        }

        self.into_bytes()
    }

    /// The table as its bytes, written now from a builder, and padded as it
    /// would be. An owned builder is freed, without recursing into more
    /// tables than its depth.
    #[cold]
    #[inline(never)]
    fn into_bytes(self) -> Result<Self, BuildError> {
        let alignment = self.alignment();
        let bytes = match self.0 {
            Nested::Builder(builder, _) => builder.to_bytes()?,
            Nested::OwnedBuilder(builder) => builder.into_bytes()?,
            Nested::Bytes(..) => return Ok(self),
        };

        Ok(Self(Nested::Bytes(Cow::Owned(bytes), alignment)))
    }

    const fn builder(&self) -> Option<&TableBuilder<'a>> {
        match &self.0 {
            Nested::Builder(builder, _) => Some(builder),
            Nested::OwnedBuilder(builder) => Some(builder),
            Nested::Bytes(..) => None,
        }
    }

    /// How many tables writing this one recurses into, one within another,
    /// its own included: a builder's depth, or 0 for bytes, which are
    /// copied as they are
    const fn depth(&self) -> u16 {
        match &self.0 {
            Nested::Builder(builder, _) => builder.depth,
            Nested::OwnedBuilder(builder) => builder.depth,
            Nested::Bytes(..) => 0,
        }
    }

    fn byte_length(&self) -> usize {
        match &self.0 {
            Nested::Builder(builder, _) => builder.length as usize,
            Nested::OwnedBuilder(builder) => builder.length as usize,
            Nested::Bytes(bytes, _) => bytes.len(),
        }
    }

    /// The alignment that the table is padded to as a field: by default,
    /// its builder's largest alignment, or 4 for bytes
    const fn alignment(&self) -> Alignment {
        match &self.0 {
            Nested::Builder(_, alignment) | Nested::Bytes(_, alignment) => *alignment,
            Nested::OwnedBuilder(builder) => builder.alignment,
        }
    }

    /// The table, padded to start at a multiple of `alignment` as a field
    const fn aligned(mut self, alignment: Alignment) -> Self {
        match &mut self.0 {
            Nested::Builder(_, padded) | Nested::Bytes(_, padded) => *padded = alignment,
            Nested::OwnedBuilder(builder) => builder.alignment = alignment,
        }

        self
    }

    fn check_complete(&self) -> Result<(), BuildError> {
        self.builder().map_or(Ok(()), TableBuilder::check_complete)
    }

    /// Whether the table owns a builder or bytes
    const fn owns(&self) -> bool {
        !matches!(
            self.0,
            Nested::Builder(..) | Nested::Bytes(Cow::Borrowed(_), _)
        )
    }

    /// Writes the table after its field's offset or before its item's end.
    fn write(&self, writer: &mut TableWriter) {
        match &self.0 {
            Nested::Builder(builder, _) => builder.write_nested(writer),
            Nested::OwnedBuilder(builder) => builder.write_nested(writer),
            Nested::Bytes(table, _) => writer.copy_table(table),
        }
    }
}

impl<'a> From<TableBuilder<'a>> for NestedTable<'a> {
    fn from(builder: TableBuilder<'a>) -> Self {
        Self(Nested::OwnedBuilder(builder))
    }
}

impl<'b, 'a: 'b> From<&'b TableBuilder<'a>> for NestedTable<'b> {
    fn from(builder: &'b TableBuilder<'a>) -> Self {
        Self(Nested::Builder(builder, builder.alignment))
    }
}

impl<'a> From<Cow<'a, [u8]>> for NestedTable<'a> {
    fn from(bytes: Cow<'a, [u8]>) -> Self {
        Self(Nested::Bytes(bytes, Alignment::Four))
    }
}

impl<'a> From<&'a [u8]> for NestedTable<'a> {
    fn from(bytes: &'a [u8]) -> Self {
        Self::from(Cow::Borrowed(bytes))
    }
}

impl<'a, const N: usize> From<&'a [u8; N]> for NestedTable<'a> {
    fn from(bytes: &'a [u8; N]) -> Self {
        Self::from(bytes.as_slice())
    }
}

impl<'a> From<&'a Vec<u8>> for NestedTable<'a> {
    fn from(bytes: &'a Vec<u8>) -> Self {
        Self::from(bytes.as_slice())
    }
}

impl From<Vec<u8>> for NestedTable<'_> {
    fn from(bytes: Vec<u8>) -> Self {
        Self::from(Cow::Owned(bytes))
    }
}

/// What a builder records of each field: the field, or a table or a vector
/// of tables recorded in place, whose fields follow it, one table after
/// another
#[derive(Debug)]
enum Recorded<'a> {
    Field(Field<'a>),
    /// A table of `fields` fields, padded to start at a multiple of
    /// `alignment`
    Table {
        fields: u32,
        alignment: Alignment,
    },
    /// `count` tables of `fields` fields each
    Vector {
        count: u32,
        fields: u32,
    },
}

#[derive(Debug)]
enum Field<'a> {
    Scalar(Scalar),
    Array(Array<'a>),
    String(Cow<'a, str>),
    /// A struct's bytes, written as they are
    Struct(Cow<'a, [u8]>),
    /// The bytes of structs of `size` bytes each, which start at a multiple
    /// of `alignment` from the table's start
    StructArray {
        bytes: Cow<'a, [u8]>,
        size: usize,
        alignment: Alignment,
    },
    /// A nested table, which starts at a multiple of its alignment
    Table(NestedTable<'a>),
    Vector(Vec<NestedTable<'a>>),
    StrVector(Strs<'a>),
    /// A field left out, which takes an offset of 0 and no bytes
    Absent,
    /// A vector whose items each start at a multiple of its alignment from
    /// the table's start. It's a kind of its own, rather than a vector with
    /// an alignment of 1 by default, so that a vector without padding is
    /// counted and written as it was, without a check of its alignment.
    AlignedVector(Vec<NestedTable<'a>>, Alignment),
}

/// The strings of a vector of strings, borrowed or owned, as a `Cow` of
/// them holds them. A `Cow` itself would make the builder invariant in its
/// lifetime, since its owned value is a type of `ToOwned`, so a builder
/// couldn't be nested by reference in a parent of a shorter lifetime.
#[derive(Debug)]
enum Strs<'a> {
    Borrowed(&'a [&'a str]),
    Owned(Vec<&'a str>),
}

impl<'a> Strs<'a> {
    fn as_slice(&self) -> &[&'a str] {
        match self {
            Self::Borrowed(strings) => strings,
            Self::Owned(strings) => strings,
        }
    }
}

impl<'a> From<Cow<'a, [&'a str]>> for Strs<'a> {
    fn from(strings: Cow<'a, [&'a str]>) -> Self {
        match strings {
            Cow::Borrowed(strings) => Self::Borrowed(strings),
            Cow::Owned(strings) => Self::Owned(strings),
        }
    }
}

impl Field<'_> {
    /// Whether the field owns its values, which dropping it frees, rather
    /// than borrowing them or having none. A vector of tables owns the list
    /// of its items.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    const fn owns(&self) -> bool {
        match self {
            Self::Scalar(_) | Self::Absent => false,
            Self::Array(array) => array.owns(),
            Self::String(string) => matches!(string, Cow::Owned(_)),
            Self::Struct(bytes) | Self::StructArray { bytes, .. } => {
                matches!(bytes, Cow::Owned(_))
            }
            Self::Table(table) => table.owns(),
            Self::Vector(_) | Self::AlignedVector(..) => true,
            Self::StrVector(strings) => matches!(strings, Strs::Owned(_)),
        }
    }

    /// The alignment that the field needs from the table's start
    // Inlined, as its byte length is, into `add_field()`, which is
    // inlined into each setter, so that they fold for its kind of field
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn alignment(&self) -> Alignment {
        match self {
            Self::Array(array) => array.alignment(),
            Self::StructArray { alignment, .. } | Self::AlignedVector(_, alignment) => *alignment,
            Self::Table(table) => table.alignment(),
            Self::Scalar(_)
            | Self::String(_)
            | Self::Struct(_)
            | Self::Vector(_)
            | Self::StrVector(_)
            | Self::Absent => Alignment::One,
        }
    }

    /// The table's length after the field, when it's `length` before it.
    /// It saturates for a vector, whose byte length can reach `u64::MAX`,
    /// and adds as it is for other kinds of field, whose byte length is at
    /// most a slice's and a few bytes: saturating it for every kind took
    /// two more instructions for each of the builder's arrays.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn length_after(&self, length: u64, width: u64) -> u64 {
        let byte_length = self.byte_length(length, width);

        match self {
            Self::Vector(_) | Self::AlignedVector(..) | Self::StrVector(_) => {
                length.saturating_add(byte_length)
            }
            Self::Scalar(_)
            | Self::Array(_)
            | Self::String(_)
            | Self::Struct(_)
            | Self::StructArray { .. }
            | Self::Table(_)
            | Self::Absent => length + byte_length,
        }
    }

    /// The field's byte length when it would start at `offset`, with the
    /// padding that aligns an array's elements after its count or a nested
    /// table's start. It's in u64, which only a vector can overflow, of a
    /// builder nested many times or of strings that share their bytes, and
    /// saturates for one far past the longest table.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn byte_length(&self, offset: u64, width: u64) -> u64 {
        match self {
            Self::Scalar(scalar) => scalar.size() as u64,
            Self::Array(array) => {
                array_head_bytes(offset, width, array.alignment()) + array.byte_length() as u64
            }
            Self::String(string) => width + string.len() as u64,
            Self::Struct(bytes) => bytes.len() as u64,
            Self::StructArray {
                bytes, alignment, ..
            } => array_head_bytes(offset, width, *alignment) + bytes.len() as u64,
            Self::Table(table) => {
                table.alignment().length_padding(offset) + table.byte_length() as u64
            }
            Self::Vector(items) => {
                let slots = vector_bytes(items.len(), width);
                items.iter().fold(slots, |length, item| {
                    length.saturating_add(item.byte_length() as u64)
                })
            }
            Self::AlignedVector(items, alignment) => {
                aligned_vector_bytes(items, *alignment, offset, width)
            }
            Self::Absent => 0,
            Self::StrVector(strings) => str_vector_bytes(strings.as_slice(), width),
        }
    }

    /// Writes the field as field `index` of the current table
    // Inlined into `TableBuilder::write_table()`, which makes the replay one
    // recursive function. Called out of line for each field, saving and
    // restoring 12 registers, it wrote a document of 100 rows in 92 ns
    // rather than 73 ns, and a vector of 100 nested tables in 2.2–3.1 µs
    // rather than 1.95 µs.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn write(&self, writer: &mut TableWriter, index: usize) {
        match self {
            Self::Scalar(scalar) => scalar.write(writer, index),
            Self::Array(array) => array.write(writer, index),
            Self::String(string) => writer.set_str_by_ends(index, string),
            Self::Struct(bytes) => writer.set_struct(index, bytes),
            Self::StructArray {
                bytes,
                size,
                alignment,
            } => writer.set_struct_array(index, bytes, *size, *alignment),
            Self::Table(table) => {
                writer.set_table(index, table.alignment());
                table.write(writer);
            }
            Self::Vector(items) => {
                let vector = writer.set_vector(index, items.len());
                for (item, table) in items.iter().enumerate() {
                    table.write(writer);
                    writer.set_item_end(vector, item);
                }
            }
            Self::AlignedVector(items, alignment) => {
                write_aligned_vector(writer, index, items, *alignment);
            }
            Self::Absent => writer.set_absent(index),
            Self::StrVector(strings) => writer.set_str_vector(index, strings.as_slice()),
        }
    }
}

/// The byte length of a vector of `items` that each start at a multiple of
/// `alignment`, when the vector would start at `offset` in a table of
/// offsets `width` bytes wide: its count and ends, and each item after its
/// padding. The first item's padding is counted here after the count and the
/// ends, as `TableSizer` counts it, and written before them, which is the
/// same number of bytes. The last item has none after it. The length
/// saturates, as that of a vector without padding does.
fn aligned_vector_bytes(
    items: &[NestedTable<'_>],
    alignment: Alignment,
    offset: u64,
    width: u64,
) -> u64 {
    let slots = vector_bytes(items.len(), width);

    items.iter().fold(slots, |length, item| {
        let padding = alignment.length_padding(offset.wrapping_add(length));

        length
            .saturating_add(padding)
            .saturating_add(item.byte_length() as u64)
    })
}

/// Writes a vector of `items` that each start at a multiple of `alignment`
/// as field `index` of the current table
// Out of line, so that `TableBuilder::write_table()`, which `Field::write()`
// is inlined into, takes a call for an aligned vector rather than its
// code, and writes every other field as it did
#[inline(never)]
fn write_aligned_vector(
    writer: &mut TableWriter,
    index: usize,
    items: &[NestedTable<'_>],
    alignment: Alignment,
) {
    let vector = writer.set_vector_aligned(index, items.len(), alignment);
    for (item, table) in items.iter().enumerate() {
        table.write(writer);
        writer.set_item_end_aligned(vector, item, alignment);
    }
}

/// A scalar, as the unsigned integer of its bits, which the writer writes
/// as the scalar's little-endian bytes
#[derive(Clone, Copy, Debug)]
enum Scalar {
    U8(u8),
    U16(u16),
    U32(u32),
    U64(u64),
}

impl Scalar {
    const fn size(self) -> usize {
        match self {
            Self::U8(_) => 1,
            Self::U16(_) => 2,
            Self::U32(_) => 4,
            Self::U64(_) => 8,
        }
    }

    fn write(self, writer: &mut TableWriter, index: usize) {
        match self {
            Self::U8(bits) => writer.set_u8(index, bits),
            Self::U16(bits) => writer.set_u16(index, bits),
            Self::U32(bits) => writer.set_u32(index, bits),
            Self::U64(bits) => writer.set_u64(index, bits),
        }
    }
}

#[derive(Debug)]
enum Array<'a> {
    I8(Cow<'a, [i8]>),
    U8(Cow<'a, [u8]>),
    I16(Cow<'a, [i16]>),
    U16(Cow<'a, [u16]>),
    I32(Cow<'a, [i32]>),
    U32(Cow<'a, [u32]>),
    I64(Cow<'a, [i64]>),
    U64(Cow<'a, [u64]>),
    F32(Cow<'a, [f32]>),
    F64(Cow<'a, [f64]>),
    /// Bools, which the writer writes as bytes of 1 and 0
    Bool(Cow<'a, [bool]>),
}

/// Evaluates `$expression` with `$values` bound to the elements of `$array`,
/// whatever their type, or `$bool_expression` with `$bools` bound to an
/// array of bools, which aren't an `Element`
macro_rules! with_elements {
    (
        $array:expr,
        $values:ident => $expression:expr,
        $bools:pat => $bool_expression:expr $(,)?
    ) => {
        match $array {
            Array::I8($values) => $expression,
            Array::U8($values) => $expression,
            Array::I16($values) => $expression,
            Array::U16($values) => $expression,
            Array::I32($values) => $expression,
            Array::U32($values) => $expression,
            Array::I64($values) => $expression,
            Array::U64($values) => $expression,
            Array::F32($values) => $expression,
            Array::F64($values) => $expression,
            Array::Bool($bools) => $bool_expression,
        }
    };
}

impl Array<'_> {
    #[allow(clippy::inline_always)]
    #[inline(always)]
    const fn owns(&self) -> bool {
        with_elements!(
            self,
            values => matches!(values, Cow::Owned(_)),
            bools => matches!(bools, Cow::Owned(_)),
        )
    }

    // Inlined, as the field's alignment and length are
    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn alignment(&self) -> Alignment {
        with_elements!(self, values => alignment_of(values), _ => Alignment::One)
    }

    #[allow(clippy::inline_always)]
    #[inline(always)]
    fn byte_length(&self) -> usize {
        with_elements!(self, values => size_of_val::<[_]>(values), bools => bools.len())
    }

    fn write(&self, writer: &mut TableWriter, index: usize) {
        with_elements!(
            self,
            values => writer.set_elements(index, values),
            bools => writer.set_bool_array(index, bools),
        );
    }
}

const fn alignment_of<T: Element>(_: &[T]) -> Alignment {
    T::ALIGNMENT
}

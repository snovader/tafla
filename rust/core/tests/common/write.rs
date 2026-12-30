//! Sizes and writes tables as their descriptions set them out, with
//! `TableSizer` and `TableWriter`, which write the tables nested in them in
//! place, each with its own offset type, when they come from a builder and
//! have no header, as `TableBuilder` does, and whole, from their bytes,
//! otherwise

use tafla::{Alignment, BuildError, OffsetType, TableSizer, TableWriter};

use super::description::{
    Field, Layout, Nested, Source, Table, struct_alignment, struct_bytes, struct_size, struct_types,
};

impl Table {
    /// Starts a sizer of the table's layout, version and number of fields,
    /// with no field added
    pub fn sizer(&self) -> Result<TableSizer, BuildError> {
        let layout = self.layout.unversioned();
        let fields = self.fields.len();

        if self.layout.versioned {
            let version = self.version.expect("A versioned table has a version");
            TableSizer::new(fields, layout.with_version(version))
        } else {
            TableSizer::new(fields, layout)
        }
    }

    /// Sizes and writes the table. A table nested in it from a builder and
    /// without a header is written in place, between the writer's
    /// `start_table()` or `start_table_with_offset_type()` and its
    /// `end_table()`. Any other is written by a sizer and a writer of its
    /// own, and copied.
    pub fn write(&self) -> Result<Vec<u8>, BuildError> {
        self.write_as(self)
    }

    /// Sizes the table, and writes the fields of `written` into the bytes
    /// that it sized, which fails unless they're as long as its own
    pub fn write_as(&self, written: &Self) -> Result<Vec<u8>, BuildError> {
        let mut sizer = self.sizer()?;
        self.add_fields(&mut sizer)?;

        let mut writer = sizer.writer()?;
        written.write_fields(&mut writer)?;

        writer.into_bytes()
    }

    /// Adds the table's fields to the sizer of the table, or of the table
    /// that it's nested in
    pub fn add_fields(&self, sizer: &mut TableSizer) -> Result<(), BuildError> {
        let fields = self.fields.iter().enumerate();
        for (index, field) in fields {
            field.add(sizer, index, self.layout.offset_type)?;
        }

        Ok(())
    }

    fn write_fields(&self, writer: &mut TableWriter) -> Result<(), BuildError> {
        let fields = self.fields.iter().enumerate();
        for (index, field) in fields {
            field.write(writer, index, self.layout.offset_type)?;
        }

        Ok(())
    }

    /// The table with every table nested in it made one that a `TableWriter`
    /// writes in place: from its builder, without a header, and with the
    /// root's offset type
    pub fn nested_in_place(&self) -> Self {
        let layout = Layout::headerless(self.layout.offset_type);
        let fields = self
            .fields
            .iter()
            .map(|field| field.nested_in_place(layout))
            .collect();

        Self {
            fields,
            ..self.clone()
        }
    }

    /// Adds a nested table or vector item that's written in place. One
    /// with `own_offset_type` is sized as the writer's
    /// `start_table_with_offset_type()` documents: by a sizer of its own, of
    /// its headerless layout, which checks its length against its offset
    /// type.
    fn add_in_place(
        &self,
        sizer: &mut TableSizer,
        own_offset_type: bool,
    ) -> Result<(), BuildError> {
        if own_offset_type {
            let mut own = self.sizer()?;
            self.add_fields(&mut own)?;
            sizer.add_table_bytes(1, own.byte_length()?);

            return Ok(());
        }

        let parent = sizer.start_table(self.fields.len());
        self.add_fields(sizer)?;
        sizer.end_table(parent);

        Ok(())
    }

    fn write_in_place(
        &self,
        writer: &mut TableWriter,
        own_offset_type: bool,
    ) -> Result<(), BuildError> {
        let fields = self.fields.len();
        let parent = if own_offset_type {
            writer.start_table_with_offset_type(fields, self.layout.offset_type)
        } else {
            writer.start_table(fields)
        };
        self.write_fields(writer)?;
        writer.end_table(parent);

        Ok(())
    }

    /// The alignment that `set_table()` pads the table to when given its
    /// builder: the largest alignment of its arrays, of scalars and of
    /// structs, of its nested tables, and of its vectors of aligned items,
    /// or 1 if it has none
    pub fn alignment(&self) -> Alignment {
        let alignments = self.fields.iter().map(Field::alignment);
        alignments.max().unwrap_or(Alignment::One)
    }
}

impl Field {
    /// Adds the field to the sizer, with what decides its length, as field
    /// `index` of a table of `offset_type` offsets
    pub fn add(
        &self,
        sizer: &mut TableSizer,
        index: usize,
        offset_type: OffsetType,
    ) -> Result<(), BuildError> {
        match self {
            // An absent field takes no bytes but its offset
            Self::Absent => {}
            Self::I8(_) => sizer.add_i8(),
            Self::U8(_) | Self::Bool(_) => sizer.add_u8(),
            Self::I16(_) => sizer.add_i16(),
            Self::U16(_) => sizer.add_u16(),
            Self::I32(_) => sizer.add_i32(),
            Self::U32(_) => sizer.add_u32(),
            Self::I64(_) => sizer.add_i64(),
            Self::U64(_) => sizer.add_u64(),
            Self::F16(_) => sizer.add_f16(),
            Self::F32(_) => sizer.add_f32(),
            Self::F64(_) => sizer.add_f64(),
            Self::I8Array(values) => sizer.add_i8_array(values.len()),
            Self::U8Array(values) => sizer.add_u8_array(values.len()),
            Self::I16Array(values) => sizer.add_i16_array(values.len()),
            Self::U16Array(values) => sizer.add_u16_array(values.len()),
            Self::I32Array(values) => sizer.add_i32_array(values.len()),
            Self::U32Array(values) => sizer.add_u32_array(values.len()),
            Self::I64Array(values) => sizer.add_i64_array(values.len()),
            Self::U64Array(values) => sizer.add_u64_array(values.len()),
            Self::F16Array(values) => sizer.add_f16_array(values.len()),
            Self::F32Array(values) => sizer.add_f32_array(values.len()),
            Self::F64Array(values) => sizer.add_f64_array(values.len()),
            Self::BoolArray(values) => sizer.add_bool_array(values.len()),
            Self::String(string) => sizer.add_str(string),
            Self::Struct(scalars) => sizer.add_struct(struct_size(struct_types(scalars))),
            Self::StructArray { types, items } => sizer.add_struct_array(
                items.len(),
                struct_size(types.iter().copied()),
                struct_alignment(types.iter().copied()),
            ),
            Self::Table { nested, .. } => {
                sizer.add_table(self.alignment());
                nested.add(sizer, index, offset_type)?;
            }
            Self::Vector(items, None) if items.iter().all(is_scalar_item) => {
                sizer.add_vector(items.len());
                sizer.add_table_bytes(items.len(), 8);
            }
            Self::Vector(items, None) => {
                sizer.add_vector(items.len());
                for (item, nested) in items.iter().enumerate() {
                    nested.add(sizer, item, offset_type)?;
                }
            }
            // As `TableWriter::set_vector_aligned()` documents: the vector,
            // and then each item after its padding, the first included
            Self::Vector(items, Some(alignment)) => {
                sizer.add_vector(items.len());
                for (item, nested) in items.iter().enumerate() {
                    sizer.add_table(*alignment);
                    nested.add(sizer, item, offset_type)?;
                }
            }
            Self::StringVector(strings) => sizer.add_str_vector(strings),
        }

        Ok(())
    }

    /// Writes the field as field `index` of the writer's table, of
    /// `offset_type` offsets
    pub fn write(
        &self,
        writer: &mut TableWriter,
        index: usize,
        offset_type: OffsetType,
    ) -> Result<(), BuildError> {
        match self {
            Self::Absent => writer.set_absent(index),
            Self::I8(value) => writer.set_i8(index, *value),
            Self::U8(value) => writer.set_u8(index, *value),
            Self::I16(value) => writer.set_i16(index, *value),
            Self::U16(value) => writer.set_u16(index, *value),
            Self::I32(value) => writer.set_i32(index, *value),
            Self::U32(value) => writer.set_u32(index, *value),
            Self::I64(value) => writer.set_i64(index, *value),
            Self::U64(value) => writer.set_u64(index, *value),
            Self::F16(value) => writer.set_f16(index, value.to_f32()),
            Self::F32(value) => writer.set_f32(index, *value),
            Self::F64(value) => writer.set_f64(index, *value),
            Self::Bool(value) => writer.set_u8(index, u8::from(*value)),
            Self::I8Array(values) => writer.set_i8_array(index, values),
            Self::U8Array(values) => writer.set_u8_array(index, values),
            Self::I16Array(values) => writer.set_i16_array(index, values),
            Self::U16Array(values) => writer.set_u16_array(index, values),
            Self::I32Array(values) => writer.set_i32_array(index, values),
            Self::U32Array(values) => writer.set_u32_array(index, values),
            Self::I64Array(values) => writer.set_i64_array(index, values),
            Self::U64Array(values) => writer.set_u64_array(index, values),
            Self::F16Array(values) => writer.set_f16_array(index, values),
            Self::F32Array(values) => writer.set_f32_array(index, values),
            Self::F64Array(values) => writer.set_f64_array(index, values),
            Self::BoolArray(values) => writer.set_bool_array(index, values),
            Self::String(string) => writer.set_str(index, string),
            Self::Struct(scalars) => writer.set_struct(index, &struct_bytes(scalars)),
            Self::StructArray { types, items } => {
                let bytes: Vec<u8> = items.iter().flat_map(|item| struct_bytes(item)).collect();
                let size = struct_size(types.iter().copied());
                let alignment = struct_alignment(types.iter().copied());

                writer.set_struct_array(index, &bytes, size, alignment);
            }
            Self::Table { nested, .. } => {
                writer.set_table(index, self.alignment());
                nested.write(writer, index, offset_type)?;
            }
            // The description has no schema. Specialize one fixed layout
            // as generated code does, including when the vector is nested.
            Self::Vector(items, None) if items.iter().all(is_scalar_item) => {
                writer.set_fixed_vector(index, items, scalar_item_bytes);
            }
            Self::Vector(items, None) => {
                let vector = writer.set_vector(index, items.len());
                for (item, nested) in items.iter().enumerate() {
                    nested.write(writer, item, offset_type)?;
                    writer.set_item_end(vector, item);
                }
            }
            Self::Vector(items, Some(alignment)) => {
                let vector = writer.set_vector_aligned(index, items.len(), *alignment);
                for (item, nested) in items.iter().enumerate() {
                    nested.write(writer, item, offset_type)?;
                    writer.set_item_end_aligned(vector, item, *alignment);
                }
            }
            Self::StringVector(strings) => writer.set_str_vector(index, strings),
        }

        Ok(())
    }

    /// The alignment that the field needs from its table's start: an array's
    /// element size, an array of structs' largest scalar's, the alignment
    /// that a nested table is set with, that of a vector's items, or else 1
    pub fn alignment(&self) -> Alignment {
        match self {
            Self::I16Array(_) | Self::U16Array(_) | Self::F16Array(_) => Alignment::Two,
            Self::I32Array(_) | Self::U32Array(_) | Self::F32Array(_) => Alignment::Four,
            Self::I64Array(_) | Self::U64Array(_) | Self::F64Array(_) => Alignment::Eight,
            Self::StructArray { types, .. } => struct_alignment(types.iter().copied()),
            Self::Table { nested, alignment } => alignment.unwrap_or(match nested.from {
                Source::Builder => nested.table.alignment(),
                Source::Bytes => Alignment::Four,
            }),
            Self::Vector(_, Some(alignment)) => *alignment,
            // Arrays of bytes, and the fields that aren't padded
            _ => Alignment::One,
        }
    }

    /// The field with the tables nested in it made ones that a `TableWriter`
    /// writes in place, in `layout`
    fn nested_in_place(&self, layout: Layout) -> Self {
        let in_place = |nested: &Nested| Nested {
            from: Source::Builder,
            table: Table {
                layout,
                version: None,
                fields: nested
                    .table
                    .fields
                    .iter()
                    .map(|field| field.nested_in_place(layout))
                    .collect(),
                missing: nested.table.missing,
            },
        };

        match self {
            Self::Table { nested, alignment } => Self::Table {
                nested: in_place(nested),
                alignment: *alignment,
            },
            Self::Vector(items, alignment) => {
                Self::Vector(items.iter().map(in_place).collect(), *alignment)
            }
            _ => self.clone(),
        }
    }
}

impl Nested {
    /// Whether the table is written in place, as `TableBuilder` writes it:
    /// it comes from a builder and has no header
    fn is_written_in_place(&self) -> bool {
        let layout = self.table.layout;

        self.from == Source::Builder && !layout.sized && !layout.versioned
    }

    /// Whether the table is started with its own offset type. One of
    /// another offset type than its parent's `offset_type` must be. One of
    /// the same is at odd positions, the index of its field or of its item,
    /// as the code that tafla-gen generates for a table with parents of
    /// several offset types starts it in each of them, and with the
    /// writer's own at even ones.
    fn starts_with_offset_type(&self, position: usize, offset_type: OffsetType) -> bool {
        self.table.layout.offset_type != offset_type || position % 2 == 1
    }

    /// Adds the table, field or item `position` of a table of `offset_type`
    /// offsets, to its parent's sizer
    fn add(
        &self,
        sizer: &mut TableSizer,
        position: usize,
        offset_type: OffsetType,
    ) -> Result<(), BuildError> {
        if self.is_written_in_place() {
            let own_offset_type = self.starts_with_offset_type(position, offset_type);
            return self.table.add_in_place(sizer, own_offset_type);
        }

        sizer.add_table_bytes(1, self.table.write()?.len());

        Ok(())
    }

    /// Writes the table, field or item `position` of the writer's table,
    /// of `offset_type` offsets
    fn write(
        &self,
        writer: &mut TableWriter,
        position: usize,
        offset_type: OffsetType,
    ) -> Result<(), BuildError> {
        if self.is_written_in_place() {
            let own_offset_type = self.starts_with_offset_type(position, offset_type);
            return self.table.write_in_place(writer, own_offset_type);
        }

        writer.copy_table(&self.table.write()?);

        Ok(())
    }
}

/// A headerless table of one 32-bit scalar at offset four.
fn is_scalar_item(item: &Nested) -> bool {
    item.table.layout == Layout::headerless(OffsetType::Uint32)
        && matches!(
            item.table.fields.as_slice(),
            [Field::U32(_) | Field::I32(_) | Field::F32(_)]
        )
}

fn scalar_item_bytes(item: &Nested) -> [u8; 8] {
    item.table
        .to_bytes()
        .expect("one scalar fits")
        .try_into()
        .expect("a four-byte offset and a four-byte scalar")
}

//! Reads tables with `TableReader` as their descriptions set them out, and
//! returns the descriptions with the values read in place of theirs, so
//! that they equal the descriptions when the bytes hold the described
//! values.
//!
//! A nested table, from `set_table()` or in a vector, is read in place when
//! it has no header and its parent's offset type: a field from its
//! position in its parent's bytes, and a vector item from the bytes that
//! `Vector::iter_in_place()` returns, which end where its parent's do. Any
//! other is read as a table of its own: a field from its position to the end
//! of its parent, since its length isn't written, and a vector item from the
//! bytes that `Vector` iterates over. An item without a header is read from
//! the bytes that `Vector::get_table()` returns for its offset type, which
//! are the ones or the others. The scalars of structs are read at their
//! offsets in the bytes that `get_struct()` and `get_struct_array()` return.
//!
//! A vector of strings is read whole with `StringVector::to_vec()`, and each
//! of its strings is also found from its ends alone, with
//! `StringVector::get()` and `TableReader::get_str_vector_item()`, and
//! compared with the strings that iterating finds.
//!
//! A field described as absent must have the offset 0, from its table's
//! start, and a table described with `missing` fields has its count of the
//! fields that a reader of a later revision finds missing in its place.

use tafla::{Alignment, DecodeError, F16, OffsetType, TableLayout, TableReader};

use super::description::{Field, Layout, Nested, ScalarType, Table, struct_size, struct_types};

/// Why bytes didn't read as a description
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// A read returned the runtime's error
    Decode(DecodeError),
    /// A sized table's header holds `size`, rather than its byte `length`
    Size { size: usize, length: usize },
    /// A vector holds `count` items, and iterates over `iterated`, rather
    /// than the `described` number
    Items {
        count: usize,
        iterated: usize,
        described: usize,
    },
    /// `Vector::get()`, `Vector::get_in_place()` or `Vector::get_table()`
    /// found item `index` other than iterating did, or `Vector::tables()`
    /// iterated over other items, or `StringVector::get()` or
    /// `TableReader::get_str_vector_item()` found string `index` so
    Get { index: usize },
    /// A field described as absent has `offset` from its table's start,
    /// rather than 0
    Present { offset: usize },
    /// `StringVector::to_vec()` read other strings, or another error, than
    /// reading each string did
    Strings,
}

impl From<DecodeError> for ReadError {
    fn from(error: DecodeError) -> Self {
        Self::Decode(error)
    }
}

/// Evaluates `$expression` with `$reader` reading `$bytes` in `$layout`,
/// whose `TableReader` type depends on whether the layout is versioned
macro_rules! with_reader {
    ($bytes:expr, $layout:expr, $reader:ident => $expression:expr) => {{
        let layout = $layout.unversioned();
        if $layout.versioned {
            let $reader = Reader(TableReader::new($bytes, layout.with_version(0)));
            $expression
        } else {
            let $reader = Reader(TableReader::new($bytes, layout));
            $expression
        }
    }};
}

/// Reads a table from its own bytes, as the root or a vector item is read:
/// its header, whose size must be the table's byte length when it's sized,
/// and then its fields
pub fn read_table(bytes: &[u8], table: &Table) -> Result<Table, ReadError> {
    read_padded_table(bytes, table, Alignment::One)
}

/// Reads a table as [`read_table()`] does, from bytes that end with the
/// padding that brings its length to a multiple of `end_alignment`, as those
/// of an item of an aligned vector do before the next item. The item starts
/// at such a multiple from its parent's start, so the padding that brings
/// the next item to one brings the item's length to one too.
fn read_padded_table(
    bytes: &[u8],
    table: &Table,
    end_alignment: Alignment,
) -> Result<Table, ReadError> {
    let layout = table.layout.unversioned();

    let (version, (fields, missing)) = if table.layout.versioned {
        let reader = Reader(TableReader::new(bytes, layout.with_version(0)));
        reader.check_size(table.layout, end_alignment)?;
        (Some(reader.0.version()?), reader.read_root(table)?)
    } else {
        let reader = Reader(TableReader::new(bytes, layout));
        reader.check_size(table.layout, end_alignment)?;
        (None, reader.read_root(table)?)
    };

    Ok(Table {
        layout: table.layout,
        version,
        fields,
        missing,
    })
}

/// Reads root field `index` of a table of `layout` as `field`, without
/// reading the header
pub fn read_root_field(
    bytes: &[u8],
    layout: Layout,
    index: usize,
    field: &Field,
) -> Result<Field, ReadError> {
    with_reader!(bytes, layout, reader => reader.read_root_field(index, field))
}

/// Reads `field` at `position` of a table of `layout`
pub fn read_field(
    bytes: &[u8],
    layout: Layout,
    position: usize,
    field: &Field,
) -> Result<Field, ReadError> {
    with_reader!(bytes, layout, reader => reader.read_field(position, field))
}

/// Reads each field of item `item` of the vector that is root field `index`
/// of a table of `layout`, a headerless table that `table` describes, from
/// the bytes that `Vector::get_table()` returns for its offset type, as a
/// generated view of the item reads them. A field's read fails alone.
pub fn read_item_fields(
    bytes: &[u8],
    layout: Layout,
    index: usize,
    item: usize,
    table: &Table,
) -> Result<Vec<Result<Field, ReadError>>, ReadError> {
    let item_layout = table.layout.unversioned();
    let vector = with_reader!(bytes, layout, reader => {
        reader.0.get_vector(reader.0.root_offset(index)?)?
    });
    let Some(bytes) = vector.get_table(item, table.layout.offset_type) else {
        return Err(ReadError::Get { index: item });
    };

    let reader = Reader(TableReader::new(bytes?, item_layout));
    let read_field = |(index, field): (usize, &Field)| {
        let offset = reader.0.field_offset(0, index)?;

        match field {
            Field::Absent => read_absent(offset),
            _ => reader.read_field(offset, field),
        }
    };

    Ok(table.fields.iter().enumerate().map(read_field).collect())
}

struct Reader<'a, const V: bool>(TableReader<'a, V>);

impl<const V: bool> Reader<'_, V> {
    /// Checks that a sized table's size is the length of its bytes, without
    /// the padding to `end_alignment` that they end with
    fn check_size(&self, layout: Layout, end_alignment: Alignment) -> Result<(), ReadError> {
        let length = self.0.bytes().len();
        if layout.sized {
            let size = self.0.size()?;
            if size.checked_next_multiple_of(end_alignment.bytes()) != Some(length) {
                return Err(ReadError::Size { size, length });
            }
        }

        Ok(())
    }

    /// Reads the root's fields, and counts the fields of a later revision
    /// that it lacks when the description has them
    fn read_root(&self, table: &Table) -> Result<(Vec<Field>, Option<usize>), ReadError> {
        let fields = table.fields.iter().enumerate();
        let fields = fields
            .map(|(index, field)| self.read_root_field(index, field))
            .collect::<Result<_, _>>()?;

        let header_size = table.layout.header_size();
        let count = |missing| self.count_missing(None, header_size, table.fields.len(), missing);
        let missing = table.missing.map(count).transpose()?;

        Ok((fields, missing))
    }

    fn read_root_field(&self, index: usize, field: &Field) -> Result<Field, ReadError> {
        self.read_field(self.0.root_offset(index)?, field)
    }

    /// Reads `field` at `position`, which for an absent field is its offset,
    /// as it is for a field of the root
    fn read_field(&self, position: usize, field: &Field) -> Result<Field, ReadError> {
        let reader = &self.0;

        Ok(match field {
            Field::Absent => read_absent(position)?,
            Field::I8(_) => Field::I8(reader.get_i8(position)?),
            Field::U8(_) => Field::U8(reader.get_u8(position)?),
            Field::I16(_) => Field::I16(reader.get_i16(position)?),
            Field::U16(_) => Field::U16(reader.get_u16(position)?),
            Field::I32(_) => Field::I32(reader.get_i32(position)?),
            Field::U32(_) => Field::U32(reader.get_u32(position)?),
            Field::I64(_) => Field::I64(reader.get_i64(position)?),
            Field::U64(_) => Field::U64(reader.get_u64(position)?),
            Field::F16(_) => Field::F16(F16::from_f32(reader.get_f16(position)?)),
            Field::F32(_) => Field::F32(reader.get_f32(position)?),
            Field::F64(_) => Field::F64(reader.get_f64(position)?),
            Field::Bool(_) => Field::Bool(reader.get_u8(position)? != 0),
            Field::I8Array(_) => Field::I8Array(reader.get_i8_array(position)?.to_vec()),
            Field::U8Array(_) => Field::U8Array(reader.get_u8_array(position)?.to_vec()),
            Field::I16Array(_) => Field::I16Array(reader.get_i16_array(position)?.to_vec()),
            Field::U16Array(_) => Field::U16Array(reader.get_u16_array(position)?.to_vec()),
            Field::I32Array(_) => Field::I32Array(reader.get_i32_array(position)?.to_vec()),
            Field::U32Array(_) => Field::U32Array(reader.get_u32_array(position)?.to_vec()),
            Field::I64Array(_) => Field::I64Array(reader.get_i64_array(position)?.to_vec()),
            Field::U64Array(_) => Field::U64Array(reader.get_u64_array(position)?.to_vec()),
            Field::F16Array(_) => Field::F16Array(reader.get_f16_array(position)?.to_vec()),
            Field::F32Array(_) => Field::F32Array(reader.get_f32_array(position)?.to_vec()),
            Field::F64Array(_) => Field::F64Array(reader.get_f64_array(position)?.to_vec()),
            Field::BoolArray(_) => Field::BoolArray(reader.get_bool_array(position)?),
            Field::String(_) => Field::String(reader.get_str(position)?.to_owned()),
            Field::Struct(scalars) => {
                let size = struct_size(struct_types(scalars));
                let bytes = reader.get_struct(position, size)?;

                Field::Struct(read_struct(bytes, struct_types(scalars))?)
            }
            Field::StructArray { types, .. } => {
                let size = struct_size(types.iter().copied());
                let bytes = reader.get_struct_array(position, size)?;
                let items = bytes
                    .chunks_exact(size)
                    .map(|bytes| read_struct(bytes, types.iter().copied()))
                    .collect::<Result<_, _>>()?;

                Field::StructArray {
                    types: types.clone(),
                    items,
                }
            }
            Field::Table { nested, alignment } => Field::Table {
                nested: Nested {
                    from: nested.from,
                    table: self.read_nested(position, &nested.table)?,
                },
                alignment: *alignment,
            },
            Field::Vector(items, alignment) => {
                Field::Vector(self.read_vector(position, items, *alignment)?, *alignment)
            }
            Field::StringVector(_) => Field::StringVector(self.read_strings(position)?),
        })
    }

    /// Reads a vector of strings whole, after checking that finding each
    /// from its ends alone, and none past the last, finds what iterating
    /// finds, and that reading them whole reads what reading each does
    fn read_strings(&self, position: usize) -> Result<Vec<String>, ReadError> {
        let reader = &self.0;
        let vector = reader.get_str_vector(position)?;
        let count = vector.len();
        let iterated: Vec<_> = vector.iter().collect();

        for index in 0..=iterated.len() {
            let string = iterated.get(index).cloned();
            if vector.get(index) != string
                || reader.get_str_vector_item(position, count, index) != string
            {
                return Err(ReadError::Get { index });
            }
        }

        let each = iterated.into_iter().collect::<Result<Vec<_>, _>>();
        let all = vector.to_vec();
        if all != each {
            return Err(ReadError::Strings);
        }

        Ok(all?.into_iter().map(str::to_owned).collect())
    }

    /// Reads a table nested with `set_table()`
    fn read_nested(&self, position: usize, table: &Table) -> Result<Table, ReadError> {
        if self.reads_in_place(table) {
            return self.read_in_place(position, table);
        }

        // A position past the end leaves no bytes, which the first read fails
        // for
        let bytes = self.0.bytes();
        read_table(&bytes[position.min(bytes.len())..], table)
    }

    /// Reads a vector's items, after checking that finding each from its
    /// ends alone, and none past the last, finds what iterating finds. Each
    /// item of a vector of `alignment` but the last ends with the padding
    /// that aligns the next.
    fn read_vector(
        &self,
        position: usize,
        items: &[Nested],
        alignment: Option<Alignment>,
    ) -> Result<Vec<Nested>, ReadError> {
        let vector = self.0.get_vector(position)?;
        let iterated: Vec<_> = vector.iter().collect();
        let in_place: Vec<_> = vector.iter_in_place().collect();

        for index in 0..=iterated.len() {
            if vector.get(index) != iterated.get(index).cloned()
                || vector.get_in_place(index) != in_place.get(index).cloned()
            {
                return Err(ReadError::Get { index });
            }
        }

        // By its offset type, an item is read in place or from its own bytes
        for offset_type in [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32] {
            let expected = if offset_type == self.0.offset_type() {
                &in_place
            } else {
                &iterated
            };
            let tables: Vec<_> = vector.tables(offset_type).collect();

            for index in 0..=expected.len() {
                let item = expected.get(index);
                if vector.get_table(index, offset_type).as_ref() != item
                    || tables.get(index) != item
                {
                    return Err(ReadError::Get { index });
                }
            }
        }

        let bytes = iterated.into_iter().collect::<Result<Vec<_>, _>>()?;
        in_place.into_iter().collect::<Result<Vec<_>, _>>()?;
        if vector.len() != items.len() || bytes.len() != items.len() {
            return Err(ReadError::Items {
                count: vector.len(),
                iterated: bytes.len(),
                described: items.len(),
            });
        }

        let read_item = |(index, (bytes, item)): (usize, (&[u8], &Nested))| {
            let layout = item.table.layout;
            let table = if layout.sized || layout.versioned {
                let end_alignment = alignment
                    .filter(|_| index + 1 < items.len())
                    .unwrap_or(Alignment::One);
                read_padded_table(bytes, &item.table, end_alignment)?
            } else {
                // At its start, with a reader of its offset type, within the
                // bytes that the vector returns for that offset type, as a
                // generated view of the item reads it in any parent
                let bytes = vector
                    .get_table(index, layout.offset_type)
                    .expect("as many items as were iterated over")?;
                let reader = TableReader::new(bytes, layout.unversioned());
                Reader(reader).read_in_place(0, &item.table)?
            };

            Ok(Nested {
                from: item.from,
                table,
            })
        };

        bytes
            .into_iter()
            .zip(items)
            .enumerate()
            .map(read_item)
            .collect()
    }

    /// Whether a nested table is read in place: it has no header, and its
    /// parent's offset type
    fn reads_in_place(&self, table: &Table) -> bool {
        let layout = &table.layout;

        !layout.sized && !layout.versioned && layout.offset_type == self.0.offset_type()
    }

    /// Reads the fields of a table nested at `position`, from offsets counted
    /// from its start, within its parent's bytes
    fn read_in_place(&self, position: usize, table: &Table) -> Result<Table, ReadError> {
        let read_field = |(index, field): (usize, &Field)| {
            let offset = self.0.field_offset(position, index)?;

            // A nested table's offsets count from its own start
            match field {
                Field::Absent => read_absent(offset - position),
                _ => self.read_field(offset, field),
            }
        };
        let fields = table.fields.iter().enumerate();
        let fields = fields.map(read_field).collect::<Result<_, _>>()?;

        let count = |missing| self.count_missing(Some(position), 0, table.fields.len(), missing);
        let missing = table.missing.map(count).transpose()?;

        Ok(Table {
            layout: table.layout,
            version: None,
            fields,
            missing,
        })
    }

    /// Counts the `missing` fields after a table's `fields` that a reader of
    /// a later revision of it knows, which the table lacks: a field whose
    /// offset would end after the table's first value starts, which its
    /// first field's offset gives, or whose offset is 0, as padding before
    /// that value reads. A table that holds one of them counts fewer than
    /// `missing`. The table is nested in place at `table`, or is the root,
    /// whose offsets follow its `header_size` bytes of header.
    fn count_missing(
        &self,
        table: Option<usize>,
        header_size: usize,
        fields: usize,
        missing: usize,
    ) -> Result<usize, ReadError> {
        let offset_size = self.0.offset_type().size();
        let offset = |index| match table {
            Some(position) => Ok(self.0.field_offset(position, index)? - position),
            None => self.0.root_offset(index),
        };

        let first_value = offset(0)?;
        let mut count = 0;
        for index in fields..fields + missing {
            let holds_offset = header_size + (index + 1) * offset_size <= first_value;
            if !holds_offset || offset(index)? == 0 {
                count += 1;
            }
        }

        Ok(count)
    }
}

/// Reads a field described as absent, whose `offset` from its table's start
/// must be 0
const fn read_absent(offset: usize) -> Result<Field, ReadError> {
    if offset == 0 {
        Ok(Field::Absent)
    } else {
        Err(ReadError::Present { offset })
    }
}

/// Reads the scalars of a struct of `types` at their offsets in its bytes,
/// which a `TableReader` reads in any layout
fn read_struct(
    bytes: &[u8],
    types: impl IntoIterator<Item = ScalarType>,
) -> Result<Vec<Field>, DecodeError> {
    let reader = TableReader::new(bytes, TableLayout::DEFAULT);
    let mut scalars = Vec::new();

    let mut offset = 0;
    for scalar in types {
        scalars.push(read_scalar(&reader, scalar, offset)?);
        offset += scalar.size();
    }

    Ok(scalars)
}

fn read_scalar(
    reader: &TableReader<'_>,
    scalar: ScalarType,
    position: usize,
) -> Result<Field, DecodeError> {
    Ok(match scalar {
        ScalarType::I8 => Field::I8(reader.get_i8(position)?),
        ScalarType::U8 => Field::U8(reader.get_u8(position)?),
        ScalarType::I16 => Field::I16(reader.get_i16(position)?),
        ScalarType::U16 => Field::U16(reader.get_u16(position)?),
        ScalarType::I32 => Field::I32(reader.get_i32(position)?),
        ScalarType::U32 => Field::U32(reader.get_u32(position)?),
        ScalarType::I64 => Field::I64(reader.get_i64(position)?),
        ScalarType::U64 => Field::U64(reader.get_u64(position)?),
        ScalarType::F16 => Field::F16(F16::from_f32(reader.get_f16(position)?)),
        ScalarType::F32 => Field::F32(reader.get_f32(position)?),
        ScalarType::F64 => Field::F64(reader.get_f64(position)?),
    })
}

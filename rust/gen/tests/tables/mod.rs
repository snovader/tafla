//! What the tests of the generated Rust share: the values of a table's fields,
//! which the tests read back with the generated getters and build the same
//! table from by hand with `TableBuilder`, the ways to read a view's items,
//! and arbitrary values, placements and corruptions of tables.

// Each test crate uses a part of these
#![allow(dead_code)]

use std::fmt::{self, Debug};

use proptest::arbitrary::Arbitrary;
use proptest::collection::vec;
use proptest::prelude::*;
use tafla::{
    Alignment, ArrayView, BuildError, DecodeError, Element, F16, StringVector, TableBuilder,
    TableLayout,
};

/// The cases of each property: enough to draw every kind of edge value
/// several times, while `cargo test` stays fast
pub const CASES: u32 = 128;

/// A float compared by its bits, so that -0 differs from 0 and a NaN equals
/// a NaN of the same sign and payload only. tafla writes a float's IEEE 754
/// bits as they are, and the Rust runtime reads them back as they are.
#[derive(Clone, Copy)]
pub struct Bits<T>(pub T);

impl PartialEq for Bits<f32> {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl PartialEq for Bits<f64> {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Debug for Bits<f32> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} ({:#010x})", self.0, self.0.to_bits())
    }
}

impl Debug for Bits<f64> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} ({:#018x})", self.0, self.0.to_bits())
    }
}

/// The value of a field of a table, of its type in the schema
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A bool, which tables and structs store as the `u8` 1 or 0
    Bool(bool),
    I8(i8),
    U8(u8),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    /// A float16, as the `f32` that the getter widens it to
    F16(Bits<f32>),
    F32(Bits<f32>),
    F64(Bits<f64>),
    I8Array(Vec<i8>),
    U8Array(Vec<u8>),
    I16Array(Vec<i16>),
    U16Array(Vec<u16>),
    I32Array(Vec<i32>),
    U32Array(Vec<u32>),
    I64Array(Vec<i64>),
    U64Array(Vec<u64>),
    /// The bits of float16s, which arrays of them hold as they're given
    F16Array(Vec<u16>),
    F32Array(Vec<Bits<f32>>),
    F64Array(Vec<Bits<f64>>),
    /// An array of bools, which tables store as the `u8` array of 1 and 0,
    /// and read as true where a byte isn't 0
    BoolArray(Vec<bool>),
    String(String),
    /// A struct's scalars, those of a struct within it in its place
    Struct(Vec<Value>),
    /// The scalars of each struct of an array, of `size` bytes, aligned to
    /// `alignment`
    StructArray {
        size: usize,
        alignment: Alignment,
        items: Vec<Vec<Value>>,
    },
    /// A table and the layout its reader uses
    Table {
        layout: TableLayout,
        fields: Vec<Value>,
    },
    /// A vector with the layout of its items, and the alignment that each
    /// starts at a multiple of, which is 1 unless the schema declares the
    /// vector aligned
    Vector {
        layout: TableLayout,
        alignment: Alignment,
        items: Vec<Vec<Value>>,
    },
    StringVector(Vec<String>),
    /// An optional field that the table doesn't hold, which is written with
    /// an offset of 0, or a field that a later version or revision appended
    /// to a table without it. Its getter returns `None`, or a scalar's
    /// default.
    Absent,
}

impl Value {
    /// The value of a float16 field written from `value`: the float16 that
    /// it rounds to, which the getter widens to an `f32`
    pub const fn f16(value: f32) -> Self {
        Self::F16(Bits(F16::from_f32(value).to_f32()))
    }

    pub fn f16_array(values: impl IntoIterator<Item = F16>) -> Self {
        Self::F16Array(values.into_iter().map(F16::to_bits).collect())
    }

    pub const fn f32(value: f32) -> Self {
        Self::F32(Bits(value))
    }

    pub const fn f64(value: f64) -> Self {
        Self::F64(Bits(value))
    }

    pub fn f32_array(values: impl IntoIterator<Item = f32>) -> Self {
        Self::F32Array(values.into_iter().map(Bits).collect())
    }

    pub fn f64_array(values: impl IntoIterator<Item = f64>) -> Self {
        Self::F64Array(values.into_iter().map(Bits).collect())
    }

    pub fn string(value: &str) -> Self {
        Self::String(value.to_owned())
    }

    pub fn strings<S: AsRef<str>>(values: &[S]) -> Self {
        Self::StringVector(
            values
                .iter()
                .map(|value| value.as_ref().to_owned())
                .collect(),
        )
    }

    pub const fn table(fields: Vec<Self>) -> Self {
        Self::Table {
            layout: TableLayout::DEFAULT,
            fields,
        }
    }

    pub const fn vector(items: Vec<Vec<Self>>) -> Self {
        Self::Vector {
            layout: TableLayout::DEFAULT,
            alignment: Alignment::One,
            items,
        }
    }

    pub fn struct_array(
        size: usize,
        alignment: Alignment,
        items: impl IntoIterator<Item = Vec<Self>>,
    ) -> Self {
        Self::StructArray {
            size,
            alignment,
            items: items.into_iter().collect(),
        }
    }

    /// The value of an optional field: `Absent` when there's none
    pub fn optional<T>(field: Option<T>, value: impl FnOnce(T) -> Self) -> Self {
        field.map_or(Self::Absent, value)
    }

    /// The value as a getter reads it once it's written: a float16 as the
    /// float16 that it rounds to, and every other value as it is
    pub fn stored(self) -> Self {
        match self {
            Self::F16(Bits(value)) => Self::f16(value),
            other => other,
        }
    }
}

/// A struct's scalars as they read back once they're written, as
/// [`Value::stored()`] gives each
pub fn stored(scalars: Vec<Value>) -> Vec<Value> {
    scalars.into_iter().map(Value::stored).collect()
}

/// The elements of an array that a getter read
pub fn to_vec<T: Element>(array: ArrayView<'_, T>) -> Vec<T> {
    array.to_vec()
}

/// The bools of the bytes of an array of them that a getter read in place,
/// each true where it isn't 0, as `TableReader::get_bool_array()` reads them
pub fn bools(bytes: &[u8]) -> Vec<bool> {
    bytes.iter().map(|&byte| byte != 0).collect()
}

/// A table's fields as its generated getters read them, each to its value or
/// its error
pub type Fields = Vec<Result<Value, DecodeError>>;

/// The fields that a table written from `values` should read as
pub fn expected(values: Vec<Value>) -> Fields {
    values.into_iter().map(Ok).collect()
}

/// The value of a nested table whose fields were read, or the first error of
/// its fields
pub fn table(fields: Fields) -> Result<Value, DecodeError> {
    fields
        .into_iter()
        .collect::<Result<_, _>>()
        .map(Value::table)
}

/// The value of a vector, or the first error of its items' fields, after
/// reading every item
pub fn vector(items: impl IntoIterator<Item = Fields>) -> Result<Value, DecodeError> {
    let items: Vec<Fields> = items.into_iter().collect();

    items
        .into_iter()
        .map(|fields| fields.into_iter().collect::<Result<Vec<_>, _>>())
        .collect::<Result<_, _>>()
        .map(Value::vector)
}

/// The value of an optional field whose getter read `field`, as
/// [`Value::optional()`] gives it, when the value of what it holds may fail
/// to read, as a nested table's does
pub fn optional<T>(
    field: Option<T>,
    value: impl FnOnce(T) -> Result<Value, DecodeError>,
) -> Result<Value, DecodeError> {
    field.map_or(Ok(Value::Absent), value)
}

/// The value of a scalar that a table may lack, from what its getter and its
/// `has_<field>()` read: `Absent` where the table lacks it, after checking
/// that the getter returns `default` there
///
/// # Panics
///
/// Panics if the getter of a field that the table lacks returns another
/// value than the default.
pub fn defaulted<T>(
    name: &str,
    read: Result<T, DecodeError>,
    has: Result<bool, DecodeError>,
    default: T,
    value: impl Fn(T) -> Value,
) -> Result<Value, DecodeError> {
    let read = value(read?);
    if has? {
        return Ok(read);
    }

    assert_eq!(read, value(default), "{name} reads as its default");
    Ok(Value::Absent)
}

/// Ways to read a view's items: by index from the last, as a reader that
/// skips items would, and in order with its iterator
#[derive(Clone, Copy, Debug)]
pub enum ViewOrder {
    FromLast,
    Iterated,
}

impl ViewOrder {
    pub const ALL: [Self; 2] = [Self::FromLast, Self::Iterated];

    /// The view's items in order, from `get()` or `iter()`. Reading them by
    /// index checks first that `get()` finds no item past the last.
    pub fn items<T>(
        self,
        len: usize,
        get: impl Fn(usize) -> Option<T>,
        iter: impl Iterator<Item = T>,
    ) -> Vec<T> {
        match self {
            Self::FromLast => {
                assert!(get(len).is_none(), "an item past the view's last");
                let mut items: Vec<T> = (0..len)
                    .rev()
                    .map(|index| get(index).expect("an item within the view"))
                    .collect();
                items.reverse();
                items
            }
            Self::Iterated => iter.collect(),
        }
    }
}

/// The items of a generated view of a vector or of an array of structs, read
/// in a `ViewOrder`. The views have `len()`, `get()` and `iter()` of their
/// own, rather than a trait's.
macro_rules! view_items {
    ($view:expr, $order:expr) => {{
        let view = $view;
        $order.items(view.len(), |index| view.get(index), view.iter())
    }};
}
pub(crate) use view_items;

/// The value of a vector of strings, or the error of its first string that
/// fails, read a string at a time in `order`, after checking that reading
/// them whole with `to_vec()` reads the same
///
/// # Panics
///
/// Panics if `to_vec()` reads something else than each string reads.
pub fn string_vector(view: StringVector<'_>, order: ViewOrder) -> Result<Value, DecodeError> {
    let each = view_items!(view, order)
        .into_iter()
        .collect::<Result<Vec<_>, _>>();
    assert_eq!(view.to_vec(), each, "to_vec() reads what each string reads");

    each.map(|strings| Value::strings(&strings))
}

/// A message's layout, and its version when it's versioned, as its
/// attributes in the schema set them. The tests repeat them from the schema
/// rather than take them from the generated code, which keeps them private.
#[derive(Clone, Copy, Debug)]
pub struct Header {
    /// The layout without a slot for the version, which `version` adds
    pub layout: TableLayout,
    pub version: Option<u32>,
}

impl Header {
    pub const fn new(layout: TableLayout) -> Self {
        Self {
            layout,
            version: None,
        }
    }

    pub const fn versioned(layout: TableLayout, version: u32) -> Self {
        Self {
            layout,
            version: Some(version),
        }
    }

    /// The header with another version in its slot
    pub const fn with_version(self, version: u32) -> Self {
        Self::versioned(self.layout, version)
    }

    /// `bytes` with the header's version written in its slot, as far as they
    /// hold it, so that a versioned reader reads arbitrary bytes
    pub fn write_version(self, bytes: &[u8]) -> Vec<u8> {
        let mut bytes = bytes.to_vec();
        let Some(version) = self.version else {
            return bytes;
        };

        let width = self.layout.offset_type().size();
        let position = if self.layout.is_sized() { width } else { 0 };
        let slot = &version.to_le_bytes()[..width];
        for (byte, &version_byte) in bytes.iter_mut().skip(position).zip(slot) {
            *byte = version_byte;
        }

        bytes
    }
}

/// Whether the generated code's `written` result is `TableBuilder`'s
/// `built`: the same bytes, or the same error, but for a table too long for
/// its offsets. The generated code's sizer checks a table's length once
/// every field of it is added, the root's and that of a nested table with
/// an offset type of its own, so it names the last field of the table that
/// `TableBuilder` rejected a field of, and the length that they all make
/// the table, which is at least the length that `TableBuilder` reports for
/// the field that it names.
///
/// Of several tables that are too long, the generated code reports the one
/// that ends first: a nested table before the table that holds it and
/// before the tables after it, and the root last. [`try_build()`] builds
/// the tables in that order.
pub fn written_as_built(
    written: &Result<Vec<u8>, BuildError>,
    built: &Result<Vec<u8>, Rejected>,
) -> bool {
    match (written, built) {
        (
            Err(BuildError::TooLong {
                index,
                length,
                offset_type,
            }),
            Err(Rejected {
                error:
                    BuildError::TooLong {
                        length: built_length,
                        offset_type: built_offset_type,
                        ..
                    },
                fields,
            }),
        ) => *index == fields - 1 && length >= built_length && offset_type == built_offset_type,
        (Err(written), Err(built)) => *written == built.error,
        (Ok(written), Ok(built)) => written == built,
        _ => false,
    }
}

/// The error of a `TableBuilder` that rejected a field, the root's or that
/// of a table nested in it, which has `fields` fields
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejected {
    pub error: BuildError,
    pub fields: usize,
}

/// Writes a table of `values` by hand with `TableBuilder`, as the generated
/// code writes it: in the header's layout, with nested tables and the tables
/// of vectors from their builders in the layouts the schema gives them
///
/// # Errors
///
/// Returns the `BuildError` of the first setter that fails, such as a table
/// too long for its offsets.
pub fn build(header: Header, values: &[Value]) -> Result<Vec<u8>, BuildError> {
    try_build(header, values).map_err(|rejected| rejected.error)
}

/// Writes a table as [`build()`] does, with the tables nested in each table
/// built before the table's own fields are set, so that of several tables
/// that are too long, the one that ends first in the bytes is rejected, as
/// the generated code rejects it. Setting the fields in order would instead
/// reject a root that a first field makes too long before a table of a
/// later field that is too long itself.
///
/// # Errors
///
/// Returns the `BuildError` of the first setter that fails, with the number
/// of fields of its table.
pub fn try_build(header: Header, values: &[Value]) -> Result<Vec<u8>, Rejected> {
    let rejected = |error| Rejected {
        error,
        fields: values.len(),
    };

    let builder = match header.version {
        Some(version) => TableBuilder::new(values.len(), header.layout.with_version(version)),
        None => TableBuilder::new(values.len(), header.layout),
    };
    let mut builder = builder.map_err(rejected)?;
    set_all(&mut builder, values)?;

    builder.to_bytes().map_err(rejected)
}

fn nested(values: &[Value], layout: TableLayout) -> Result<TableBuilder<'_>, Rejected> {
    let rejected = |error| Rejected {
        error,
        fields: values.len(),
    };

    let mut builder = TableBuilder::new(values.len(), layout).map_err(rejected)?;
    set_all(&mut builder, values)?;

    Ok(builder)
}

/// A field with the builders of the tables that it holds, which are built
/// before any field of their parent is set
enum Field<'a> {
    Table(TableBuilder<'a>),
    Vector(Vec<TableBuilder<'a>>, Alignment),
    Other(&'a Value),
}

impl<'a> Field<'a> {
    /// Builds the tables of a field, each with those nested in it first
    fn of(value: &'a Value) -> Result<Self, Rejected> {
        match value {
            Value::Table { layout, fields } => nested(fields, *layout).map(Self::Table),
            Value::Vector {
                layout,
                alignment,
                items,
            } => items
                .iter()
                .map(|values| nested(values, *layout))
                .collect::<Result<_, _>>()
                .map(|items| Self::Vector(items, *alignment)),
            other => Ok(Self::Other(other)),
        }
    }
}

fn set_all<'a>(builder: &mut TableBuilder<'a>, values: &'a [Value]) -> Result<(), Rejected> {
    let fields = values
        .iter()
        .map(Field::of)
        .collect::<Result<Vec<_>, _>>()?;

    for field in fields {
        let set = match field {
            Field::Table(table) => builder.set_table(table),
            Field::Vector(items, Alignment::One) => builder.set_vector(items),
            Field::Vector(items, alignment) => builder.set_vector_aligned(items, alignment),
            Field::Other(value) => set(builder, value),
        };
        set.map_err(|error| Rejected {
            error,
            fields: values.len(),
        })?;
    }

    Ok(())
}

/// Sets a field that holds no table
fn set<'a>(builder: &mut TableBuilder<'a>, value: &'a Value) -> Result<(), BuildError> {
    match value {
        Value::Bool(value) => builder.set_u8(u8::from(*value)),
        Value::I8(value) => builder.set_i8(*value),
        Value::U8(value) => builder.set_u8(*value),
        Value::I16(value) => builder.set_i16(*value),
        Value::U16(value) => builder.set_u16(*value),
        Value::I32(value) => builder.set_i32(*value),
        Value::U32(value) => builder.set_u32(*value),
        Value::I64(value) => builder.set_i64(*value),
        Value::U64(value) => builder.set_u64(*value),
        Value::F16(Bits(value)) => builder.set_f16(*value),
        Value::F32(Bits(value)) => builder.set_f32(*value),
        Value::F64(Bits(value)) => builder.set_f64(*value),
        Value::I8Array(values) => builder.set_i8_array(values),
        Value::U8Array(values) => builder.set_u8_array(values),
        Value::I16Array(values) => builder.set_i16_array(values),
        Value::U16Array(values) => builder.set_u16_array(values),
        Value::I32Array(values) => builder.set_i32_array(values),
        Value::U32Array(values) => builder.set_u32_array(values),
        Value::I64Array(values) => builder.set_i64_array(values),
        Value::U64Array(values) => builder.set_u64_array(values),
        Value::F16Array(values) => builder.set_f16_array(
            values
                .iter()
                .copied()
                .map(F16::from_bits)
                .collect::<Vec<_>>(),
        ),
        Value::F32Array(values) => builder.set_f32_array(floats(values)),
        Value::F64Array(values) => builder.set_f64_array(floats(values)),
        Value::BoolArray(values) => builder.set_bool_array(values),
        Value::String(string) => builder.set_str(string),
        Value::Struct(scalars) => builder.set_struct(struct_bytes(scalars)),
        Value::StructArray {
            size,
            alignment,
            items,
        } => {
            let bytes = items
                .iter()
                .flat_map(|scalars| struct_bytes(scalars))
                .collect::<Vec<_>>();
            builder.set_struct_array(bytes, *size, *alignment)
        }
        Value::Table { .. } | Value::Vector { .. } => {
            unreachable!("a table is built before its parent's fields")
        }
        Value::StringVector(strings) => {
            builder.set_str_vector(strings.iter().map(String::as_str).collect::<Vec<_>>())
        }
        Value::Absent => builder.set_absent(),
    }
}

/// A struct's scalars little-endian, one after another, written with the
/// standard library rather than the generated code
pub fn struct_bytes(scalars: &[Value]) -> Vec<u8> {
    scalars
        .iter()
        .flat_map(|scalar| match scalar {
            Value::Bool(value) => vec![u8::from(*value)],
            Value::I8(value) => value.to_le_bytes().to_vec(),
            Value::U8(value) => value.to_le_bytes().to_vec(),
            Value::I16(value) => value.to_le_bytes().to_vec(),
            Value::U16(value) => value.to_le_bytes().to_vec(),
            Value::I32(value) => value.to_le_bytes().to_vec(),
            Value::U32(value) => value.to_le_bytes().to_vec(),
            Value::I64(value) => value.to_le_bytes().to_vec(),
            Value::U64(value) => value.to_le_bytes().to_vec(),
            Value::F16(Bits(value)) => F16::f32_to_le_bytes(*value).to_vec(),
            Value::F32(Bits(value)) => value.to_le_bytes().to_vec(),
            Value::F64(Bits(value)) => value.to_le_bytes().to_vec(),
            _ => unreachable!("structs hold scalars"),
        })
        .collect()
}

fn floats<T: Copy>(values: &[Bits<T>]) -> Vec<T> {
    values.iter().map(|value| value.0).collect()
}

/// Every truncation of `bytes`, from none of them to all but the last
pub fn truncations(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    (0..bytes.len()).map(|length| &bytes[..length])
}

// Arbitrary values

/// The most elements of an array, tables of a vector and characters of a
/// string, in small tables that keep the tests fast
pub const MAX_LENGTH: usize = 8;

/// Integers over the type's full range, and half of the time its limits and
/// zero
pub fn integers<T>(min: T, max: T) -> impl Strategy<Value = T>
where
    T: Arbitrary + Copy + Default + 'static,
{
    prop_oneof![
        any::<T>(),
        prop::sample::select(vec![min, max, T::default()])
    ]
}

/// Float32s of any bits, NaNs of either sign with any payload, quiet or
/// signaling, and -0, 0, the infinities and the extremes, each a third of the
/// time
pub fn float32s() -> impl Strategy<Value = f32> {
    let nans = (any::<bool>(), 1..=0x007f_ffff_u32).prop_map(|(negative, payload)| {
        f32::from_bits((u32::from(negative) << 31) | 0x7f80_0000 | payload)
    });
    let edges = vec![
        -0.0,
        0.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN,
        // The smallest positive float32, a subnormal
        f32::from_bits(1),
    ];

    prop_oneof![
        any::<u32>().prop_map(f32::from_bits),
        nans,
        prop::sample::select(edges),
    ]
}

/// Float32s for float16 fields: those of [`float32s()`], most of which round
/// to infinity or zero, the value of any float16's bits, and any float32
/// within the float16s' range, which rounds to the nearest
pub fn float16s() -> impl Strategy<Value = f32> {
    prop_oneof![
        float32s(),
        any::<u16>().prop_map(|bits| F16::from_bits(bits).to_f32()),
        -65_520.0_f32..65_520.0,
    ]
}

/// Float16s of any bits, NaNs with any payload among them, as arrays of them
/// hold them
pub fn float16_bits() -> impl Strategy<Value = F16> {
    any::<u16>().prop_map(F16::from_bits)
}

/// Float64s as [`float32s()`] draws float32s
pub fn float64s() -> impl Strategy<Value = f64> {
    let nans = (any::<bool>(), 1..=0x000f_ffff_ffff_ffff_u64).prop_map(|(negative, payload)| {
        f64::from_bits((u64::from(negative) << 63) | 0x7ff0_0000_0000_0000 | payload)
    });
    let edges = vec![
        -0.0,
        0.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        f64::from_bits(1),
    ];

    prop_oneof![
        any::<u64>().prop_map(f64::from_bits),
        nans,
        prop::sample::select(edges),
    ]
}

/// Strings of up to [`MAX_LENGTH`] characters, as [`strings_up_to()`]
/// draws them
pub fn strings() -> impl Strategy<Value = String> {
    strings_up_to(MAX_LENGTH)
}

/// Strings of up to `max_length` characters, empty too: of any characters,
/// of characters outside the Basic Multilingual Plane, which take 4 bytes of
/// UTF-8, and either after a U+FEFF, which is part of the string rather than
/// a byte order mark
pub fn strings_up_to(max_length: usize) -> impl Strategy<Value = String> {
    let astral = (0x1_0000..=u32::from(char::MAX))
        .prop_map(|code_point| char::from_u32(code_point).expect("not a surrogate"));
    let characters = prop_oneof![any::<char>(), astral];
    let strings = vec(characters, 0..=max_length).prop_map(String::from_iter);

    prop_oneof![
        strings.clone(),
        strings.prop_map(|string| format!("\u{feff}{string}")),
    ]
}

/// Arrays of up to [`MAX_LENGTH`] elements, empty too
pub fn arrays<S: Strategy>(elements: S) -> impl Strategy<Value = Vec<S::Value>> {
    vec(elements, 0..=MAX_LENGTH)
}

/// Where a reader finds a table's bytes: `byte_offset` bytes past a multiple
/// of 8 in a larger buffer of `fill`, so that its arrays may be unaligned in
/// memory
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    byte_offset: usize,
    fill: u8,
}

/// Placements that align a table's bytes to each element size, or to none
pub fn placements() -> impl Strategy<Value = Placement> {
    (0..16_usize, any::<u8>()).prop_map(|(byte_offset, fill)| Placement { byte_offset, fill })
}

impl Placement {
    /// Copies `bytes` to the placement
    pub fn place(self, bytes: &[u8]) -> Placed {
        let mut backing = vec![self.fill; 8 + self.byte_offset + bytes.len() + 8];
        let start = backing.as_ptr().align_offset(8) + self.byte_offset;
        backing[start..start + bytes.len()].copy_from_slice(bytes);

        Placed {
            backing,
            start,
            len: bytes.len(),
        }
    }
}

/// A copy of a table's bytes at a placement
pub struct Placed {
    backing: Vec<u8>,
    start: usize,
    len: usize,
}

impl Placed {
    pub fn bytes(&self) -> &[u8] {
        &self.backing[self.start..self.start + self.len]
    }
}

/// Bytes written over a table's, from `at` modulo the table's length, as
/// many as fit
#[derive(Clone, Debug)]
pub struct Overwrite {
    at: usize,
    bytes: Vec<u8>,
}

/// Overwrites of 1 to 4 bytes, half of them in the first 16 bytes of a
/// table, where its header and offsets are
pub fn overwrites() -> impl Strategy<Value = Overwrite> {
    let positions = prop_oneof![0..16_usize, any::<usize>()];

    (positions, vec(any::<u8>(), 1..=4)).prop_map(|(at, bytes)| Overwrite { at, bytes })
}

impl Overwrite {
    /// A copy of `bytes` with the overwrite applied
    pub fn apply(&self, bytes: &[u8]) -> Vec<u8> {
        let mut overwritten = bytes.to_vec();
        if let Some(at) = self.at.checked_rem(bytes.len()) {
            for (byte, &with) in overwritten[at..].iter_mut().zip(&self.bytes) {
                *byte = with;
            }
        }

        overwritten
    }
}

/// Bytes of any value, of up to 64, mostly small values, so that offsets and
/// lengths often lie within them
pub fn arbitrary_bytes() -> impl Strategy<Value = Vec<u8>> {
    vec(prop_oneof![3 => 0..16_u8, 1 => any::<u8>()], 0..=64)
}

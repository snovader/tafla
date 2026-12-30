//! Strategies of table descriptions in the conformance suite's shape: tables
//! of every layout, with fields of every type holding values across their
//! range, and tables nested in them, from builders and from bytes, to a
//! bounded depth, and tables with fields left out, as a format that lets
//! fields be absent writes them.
//!
//! Tables follow the rules of the format and the builder's documentation:
//! a version fits in its slot, a table nested with `set_table()` has no
//! header, and a table and the tables in it fit in their offset types.

use std::iter;

use proptest::{char, collection::vec, num, option, prelude::*, sample::select};
use tafla::{Alignment, F16, OffsetType};

use super::description::{
    Field, Layout, Nested, ScalarType, Source, Table, struct_alignment, struct_size, struct_types,
};

/// How deeply tables nest: the root's fields can hold tables whose fields
/// hold tables
const DEPTH: u32 = 2;

const OFFSET_TYPES: [OffsetType; 3] = [OffsetType::Uint8, OffsetType::Uint16, OffsetType::Uint32];

/// Tables of any layout
pub fn table() -> BoxedStrategy<Table> {
    tables(layout())
}

/// Tables of the layouts that `layouts` generates
pub fn tables(layouts: impl Strategy<Value = Layout> + 'static) -> BoxedStrategy<Table> {
    tables_of(layouts.boxed(), DEPTH, false, &Values::new())
}

/// Tables of the layouts that `layouts` generates that hold few values, and
/// tables nested in them that hold fewer, so that several fit in a table of
/// `uint8` offsets
pub fn small_tables(layouts: impl Strategy<Value = Layout> + 'static) -> BoxedStrategy<Table> {
    tables_of(layouts.boxed(), DEPTH, true, &Values::new())
}

/// Tables of any layout with fields left out, at every depth, as a format
/// that lets them be absent writes them: each field in turn is absent when
/// the next of a cycle of choices says so. A vector holds every item, whose
/// fields may be absent.
pub fn presence_table() -> BoxedStrategy<Table> {
    (table(), vec(any::<bool>(), 1..=24))
        .prop_map(|(table, absences)| {
            let mut absences = absences.into_iter().cycle();
            with_absences(table, &mut absences)
        })
        .boxed()
}

/// Tables of any layout, with fields left out a quarter of the time
pub fn any_table() -> BoxedStrategy<Table> {
    prop_oneof![3 => table(), 1 => presence_table()].boxed()
}

/// Tables of at least one field, with fields left out as in
/// [`presence_table()`] but for the root's first, as a table of a format
/// whose later revisions append fields holds it
pub fn revised_table() -> BoxedStrategy<Table> {
    let tables = table().prop_filter("a table of fields", |table| !table.fields.is_empty());

    (tables, vec(any::<bool>(), 1..=24))
        .prop_map(|(table, absences)| {
            let mut absences = iter::once(false).chain(absences.into_iter().cycle());
            with_absences(table, &mut absences)
        })
        .boxed()
}

/// The table with each field left out when the next of `absences` says so,
/// and the fields of the tables nested in those that it keeps. Absent fields
/// take no bytes, so the table still fits its offset type.
fn with_absences(mut table: Table, absences: &mut impl Iterator<Item = bool>) -> Table {
    let within = |nested: Nested, absences: &mut _| Nested {
        from: nested.from,
        table: with_absences(nested.table, absences),
    };

    let mut fields = Vec::with_capacity(table.fields.len());
    for field in table.fields {
        fields.push(match field {
            _ if absences.next() == Some(true) => Field::Absent,
            Field::Table { nested, alignment } => Field::Table {
                nested: within(nested, absences),
                alignment,
            },
            Field::Vector(items, alignment) => {
                let items = items.into_iter().map(|item| within(item, absences));
                Field::Vector(items.collect(), alignment)
            }
            field => field,
        });
    }
    table.fields = fields;

    table
}

/// Layouts of any header and offset type
pub fn layout() -> impl Strategy<Value = Layout> {
    layouts(offset_type())
}

/// Layouts of any header, of the offset types that `offset_types` generates
pub fn layouts(offset_types: impl Strategy<Value = OffsetType>) -> impl Strategy<Value = Layout> {
    (any::<bool>(), any::<bool>(), offset_types).prop_map(|(sized, versioned, offset_type)| {
        Layout {
            sized,
            versioned,
            offset_type,
        }
    })
}

pub fn offset_type() -> impl Strategy<Value = OffsetType> + Clone {
    select(OFFSET_TYPES.to_vec())
}

/// The most fields, array elements, characters, structs in an array,
/// vector items and strings in a vector of them that a table holds. A table of `uint8` offsets, or nested in
/// one, holds few enough to fit in its 255 bytes more often than not, and
/// others hold enough for `uint16` lengths and offsets past 255.
#[derive(Clone, Copy)]
struct Limits {
    fields: usize,
    elements: usize,
    characters: usize,
    structs: usize,
    items: usize,
    strings: usize,
}

impl Limits {
    const fn of(small: bool) -> Self {
        if small {
            Self {
                fields: 5,
                elements: 6,
                characters: 6,
                structs: 2,
                items: 2,
                strings: 3,
            }
        } else {
            Self {
                fields: 8,
                elements: 24,
                characters: 16,
                structs: 6,
                items: 4,
                strings: 6,
            }
        }
    }
}

/// The strategies of scalars, arrays, strings and structs, which a strategy
/// of tables creates once for all its fields: creating them for each kind of
/// field took Miri 16 seconds for every test
struct Values {
    large: BoxedStrategy<Field>,
    small: BoxedStrategy<Field>,
}

impl Values {
    fn new() -> Self {
        Self {
            large: value(Limits::of(false)),
            small: value(Limits::of(true)),
        }
    }

    fn of(&self, small: bool) -> BoxedStrategy<Field> {
        if small { &self.small } else { &self.large }.clone()
    }
}

/// Tables of `layouts` whose fields hold tables `depth` deep, and hold few
/// values when `small`
fn tables_of(
    layouts: BoxedStrategy<Layout>,
    depth: u32,
    small: bool,
    values: &Values,
) -> BoxedStrategy<Table> {
    // The fields of each offset type, created once rather than for each table
    let fields_of_size = OFFSET_TYPES.map(|offset_type| {
        let small = small || offset_type == OffsetType::Uint8;
        vec(
            field(offset_type, depth, small, values),
            0..=Limits::of(small).fields,
        )
        .boxed()
    });

    let fields_of = move |layout: Layout| {
        let index = OFFSET_TYPES
            .iter()
            .position(|&size| size == layout.offset_type);
        let fields = fields_of_size[index.unwrap()].clone();

        (Just(layout), version(layout), fields)
    };

    layouts
        .prop_flat_map(fields_of)
        .prop_map(|(layout, version, fields)| {
            fitted(Table {
                layout,
                version,
                fields,
                missing: None,
            })
        })
        .boxed()
}

/// Versions that fit in the layout's slot, from 0 to its limit, for a
/// versioned layout
fn version(layout: Layout) -> BoxedStrategy<Option<u32>> {
    if !layout.versioned {
        return Just(None).boxed();
    }

    let max = layout.offset_type.max_value();
    prop_oneof![Just(0), Just(max), 0..=max]
        .prop_map(Some)
        .boxed()
}

/// Fields of every type, and tables nested `depth` deep
fn field(
    offset_type: OffsetType,
    depth: u32,
    small: bool,
    values: &Values,
) -> BoxedStrategy<Field> {
    if depth == 0 {
        return values.of(small);
    }

    prop_oneof![
        8 => values.of(small),
        1 => nested_table(offset_type, depth - 1, small, values),
        1 => vector(depth - 1, small, values),
    ]
    .boxed()
}

/// Scalars, arrays, strings, structs and vectors of strings, which hold
/// values rather than tables
fn value(limits: Limits) -> BoxedStrategy<Field> {
    let elements = 0..=limits.elements;

    prop_oneof![
        1 => scalar(ScalarType::I8),
        1 => scalar(ScalarType::U8),
        1 => scalar(ScalarType::I16),
        1 => scalar(ScalarType::U16),
        1 => scalar(ScalarType::I32),
        1 => scalar(ScalarType::U32),
        1 => scalar(ScalarType::I64),
        1 => scalar(ScalarType::U64),
        1 => scalar(ScalarType::F16),
        1 => scalar(ScalarType::F32),
        1 => scalar(ScalarType::F64),
        1 => vec(int8(), elements.clone()).prop_map(Field::I8Array),
        1 => vec(uint8(), elements.clone()).prop_map(Field::U8Array),
        1 => vec(int16(), elements.clone()).prop_map(Field::I16Array),
        1 => vec(uint16(), elements.clone()).prop_map(Field::U16Array),
        1 => vec(int32(), elements.clone()).prop_map(Field::I32Array),
        1 => vec(uint32(), elements.clone()).prop_map(Field::U32Array),
        1 => vec(int64(), elements.clone()).prop_map(Field::I64Array),
        1 => vec(uint64(), elements.clone()).prop_map(Field::U64Array),
        1 => vec(float16_bits(), elements.clone()).prop_map(Field::F16Array),
        1 => vec(float32(), elements.clone()).prop_map(Field::F32Array),
        1 => vec(float64(), elements.clone()).prop_map(Field::F64Array),
        1 => vec(any::<bool>(), elements).prop_map(Field::BoolArray),
        // Each as likely as three types of number
        3 => string(limits.characters).prop_map(Field::String),
        3 => struct_field(),
        3 => struct_array(limits.structs),
        3 => vec(string(limits.characters), 0..=limits.strings).prop_map(Field::StringVector),
    ]
    .boxed()
}

/// Scalar fields of a type
fn scalar(scalar: ScalarType) -> BoxedStrategy<Field> {
    match scalar {
        ScalarType::I8 => int8().prop_map(Field::I8).boxed(),
        ScalarType::U8 => uint8().prop_map(Field::U8).boxed(),
        ScalarType::I16 => int16().prop_map(Field::I16).boxed(),
        ScalarType::U16 => uint16().prop_map(Field::U16).boxed(),
        ScalarType::I32 => int32().prop_map(Field::I32).boxed(),
        ScalarType::U32 => uint32().prop_map(Field::U32).boxed(),
        ScalarType::I64 => int64().prop_map(Field::I64).boxed(),
        ScalarType::U64 => uint64().prop_map(Field::U64).boxed(),
        ScalarType::F16 => float16().prop_map(Field::F16).boxed(),
        ScalarType::F32 => float32().prop_map(Field::F32).boxed(),
        ScalarType::F64 => float64().prop_map(Field::F64).boxed(),
    }
}

/// Structs of one to four scalars of any types
fn struct_field() -> impl Strategy<Value = Field> {
    struct_scalar_types()
        .prop_flat_map(|types| struct_scalars(&types))
        .prop_map(Field::Struct)
}

/// Arrays of up to `structs` structs of the same scalars, empty too
fn struct_array(structs: usize) -> impl Strategy<Value = Field> {
    let items = move |types: Vec<ScalarType>| {
        let items = vec(struct_scalars(&types), 0..=structs);
        (Just(types), items)
    };

    struct_scalar_types()
        .prop_flat_map(items)
        .prop_map(|(types, items)| Field::StructArray { types, items })
}

/// The types of the scalars of a struct, of one to four
fn struct_scalar_types() -> impl Strategy<Value = Vec<ScalarType>> {
    vec(select(ScalarType::ALL.to_vec()), 1..=4)
}

/// The scalars of structs of `types`
fn struct_scalars(types: &[ScalarType]) -> Vec<BoxedStrategy<Field>> {
    types.iter().copied().map(scalar).collect()
}

macro_rules! integers {
    ($($name:ident: $type:ty),*) => {$(
        /// Integers across their range, and their limits and 0 more often
        /// than chance
        fn $name() -> impl Strategy<Value = $type> {
            prop_oneof![
                1 => select(vec![<$type>::MIN, 0, <$type>::MAX]),
                3 => any::<$type>(),
            ]
        }
    )*};
}

integers!(
    int8: i8, uint8: u8,
    int16: i16, uint16: u16,
    int32: i32, uint32: u32,
    int64: i64, uint64: u64
);

/// Float16s of every class and sign, as the scalar setters write them:
/// those that `float16_bits()` generates, with every NaN the quiet NaN of
/// its sign, since the setters take the `f32` that a float16 widens to
fn float16() -> impl Strategy<Value = F16> {
    float16_bits().prop_map(|value| F16::from_f32(value.to_f32()))
}

/// Float16s of any bits, as arrays hold them, NaNs with any payload among
/// them, and -0, NaN, the infinities and the limits more often than chance
fn float16_bits() -> impl Strategy<Value = F16> {
    let special = vec![
        0x8000, // -0
        0x7e00, // NaN
        0xfe00, // NaN with its sign bit set
        0x7c00, // Infinity
        0xfc00, // -Infinity
        0xfbff, // The least finite value
        0x7bff, // The largest
        0x0400, // The smallest normal value
        0x0001, // The smallest subnormal value
    ];

    prop_oneof![
        1 => select(special),
        3 => any::<u16>(),
    ]
    .prop_map(F16::from_bits)
}

/// Floats of every class and sign, NaNs with any payload among them, and
/// -0, NaN, the infinities and the limits more often than chance
fn float32() -> impl Strategy<Value = f32> {
    let special = vec![
        -0.0,
        f32::NAN,
        f32::from_bits(f32::NAN.to_bits() | 1 << 31),
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MIN,
        f32::MAX,
        f32::MIN_POSITIVE,
        f32::from_bits(1),
    ];

    prop_oneof![
        1 => select(special),
        3 => num::f32::ANY | num::f32::SIGNALING_NAN,
    ]
}

/// Floats like `float32()`'s, as float64s
fn float64() -> impl Strategy<Value = f64> {
    let special = vec![
        -0.0,
        f64::NAN,
        f64::from_bits(f64::NAN.to_bits() | 1 << 63),
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MIN,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
    ];

    prop_oneof![
        1 => select(special),
        3 => num::f64::ANY | num::f64::SIGNALING_NAN,
    ]
}

/// Strings of ASCII, of characters of two, three and four bytes in UTF-8,
/// the last outside the Basic Multilingual Plane, and of U+FEFF, which
/// isn't a byte order mark within a table, leading or not
fn string(characters: usize) -> impl Strategy<Value = String> {
    let character = prop_oneof![
        3 => char::range('a', 'z'),
        1 => Just('\u{feff}'),
        1 => char::range('\u{80}', '\u{7ff}'),
        1 => char::range('\u{800}', '\u{ffff}'),
        1 => char::range('\u{1_0000}', '\u{10_ffff}'),
    ];

    vec(character, 0..=characters).prop_map(String::from_iter)
}

/// Tables nested with `set_table()`, which have no header, from their
/// builders or bytes, aligned by default or explicitly. They're read in
/// place when their offsets are as wide as their parent's, as they are more
/// often than not.
fn nested_table(
    parent: OffsetType,
    depth: u32,
    small: bool,
    values: &Values,
) -> impl Strategy<Value = Field> + use<> {
    let offset_types = prop_oneof![2 => Just(parent), 1 => offset_type()];
    let layouts = offset_types.prop_map(Layout::headerless).boxed();

    (
        nested(layouts, depth, small, values),
        option::of(alignment()),
    )
        .prop_map(|(nested, alignment)| Field::Table { nested, alignment })
}

/// Vectors of tables of any layout, from their builders or bytes, without
/// padding or with their items aligned to 1, 2, 4 or 8
fn vector(depth: u32, small: bool, values: &Values) -> impl Strategy<Value = Field> + use<> {
    let items = 0..=Limits::of(small).items;
    let item = nested(layout().boxed(), depth, small, values);

    (vec(item, items), option::of(alignment()))
        .prop_map(|(items, alignment)| Field::Vector(items, alignment))
}

fn nested(
    layouts: BoxedStrategy<Layout>,
    depth: u32,
    small: bool,
    values: &Values,
) -> impl Strategy<Value = Nested> + use<> {
    let sources = prop_oneof![Just(Source::Builder), Just(Source::Bytes)];
    let tables = tables_of(layouts, depth, small, values);

    (sources, tables).prop_map(|(from, table)| Nested { from, table })
}

fn alignment() -> impl Strategy<Value = Alignment> {
    select(vec![
        Alignment::One,
        Alignment::Two,
        Alignment::Four,
        Alignment::Eight,
    ])
}

/// Keeps the table's first fields that surely fit in its offset type, as
/// many as its header and their longest lengths leave room for. The tables
/// nested in it were fitted to theirs.
fn fitted(mut table: Table) -> Table {
    let offset_type = table.layout.offset_type;
    let width = offset_type.size() as u64;
    let max = u64::from(offset_type.max_value());

    let mut length = table.layout.header_size() as u64;
    let fits = |field: &&Field| {
        length += width + longest(field, width);
        length <= max
    };

    let fields = table.fields.iter().take_while(fits).count();
    table.fields.truncate(fields);

    table
}

fn longest_table(table: &Table) -> u64 {
    let width = table.layout.offset_type.size() as u64;
    let fields = table.fields.iter();

    table.layout.header_size() as u64
        + fields
            .map(|field| width + longest(field, width))
            .sum::<u64>()
}

/// The longest that a field can be in a table of `width`-byte offsets, with
/// the most padding that it can need
fn longest(field: &Field, width: u64) -> u64 {
    let array = |len: usize, size: u64| size - 1 + width + len as u64 * size;

    match field {
        Field::Absent => 0,
        Field::I8(_) | Field::U8(_) | Field::Bool(_) => 1,
        Field::I16(_) | Field::U16(_) | Field::F16(_) => 2,
        Field::I32(_) | Field::U32(_) | Field::F32(_) => 4,
        Field::I64(_) | Field::U64(_) | Field::F64(_) => 8,
        Field::I8Array(values) => array(values.len(), 1),
        Field::U8Array(values) => array(values.len(), 1),
        Field::I16Array(values) => array(values.len(), 2),
        Field::U16Array(values) => array(values.len(), 2),
        Field::F16Array(values) => array(values.len(), 2),
        Field::I32Array(values) => array(values.len(), 4),
        Field::U32Array(values) => array(values.len(), 4),
        Field::F32Array(values) => array(values.len(), 4),
        Field::I64Array(values) => array(values.len(), 8),
        Field::U64Array(values) => array(values.len(), 8),
        Field::F64Array(values) => array(values.len(), 8),
        Field::BoolArray(values) => array(values.len(), 1),
        Field::String(string) => width + string.len() as u64,
        Field::Struct(scalars) => struct_size(struct_types(scalars)) as u64,
        Field::StructArray { types, items } => {
            let size = struct_size(types.iter().copied()) as u64;
            let alignment = struct_alignment(types.iter().copied()).bytes() as u64;

            alignment - 1 + width + items.len() as u64 * size
        }
        Field::Table { nested, .. } => 7 + longest_table(&nested.table),
        Field::Vector(items, alignment) => {
            let padding = alignment.map_or(0, |alignment| alignment.bytes() as u64 - 1);
            let items = items.iter();
            width
                + items
                    .map(|item| width + padding + longest_table(&item.table))
                    .sum::<u64>()
        }
        Field::StringVector(strings) => {
            let strings = strings.iter();
            width
                + strings
                    .map(|string| width + string.len() as u64)
                    .sum::<u64>()
        }
    }
}

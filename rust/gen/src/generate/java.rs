//! Java for `io.github.snovader.tafla`, one file per class. Messages
//! and tables read fields lazily from their bytes and are written from
//! records of their fields, which a `TableSizer` counts and a `TableWriter`
//! then writes, nested tables in place. A vector of tables whose size the
//! schema fixes is counted and reserved at once, and its items written at
//! the positions that `fixed.rs` works out. Structs are records, read and
//! written in place with `VarHandle`s. Enums are classes of constants, of
//! the primitive type that their fields read as. What may be missing is
//! annotated with `JSpecify`'s `@Nullable`, as the runtime's API is.

use std::fmt::Write;

use super::fixed::FixedSizes;
use super::inlining::in_vector_items;
use super::java_package::KEYWORDS;
use super::prose::{FORMAT_VERSION_DOC, article};
use super::writer::{CodeWriter, Style, call, doc_comment, escape_outside_code_spans, text};
use super::{GeneratedFile, JavaPackage, Options, version_mismatch};
use crate::check::{MAX_JAVA_PARAMETER_SLOTS, java_parameter_slots};
use crate::model::{
    Added, Definition, Enum, EnumValue, Field, FieldType, ItemBounds, Kind, Layout, OffsetType,
    Presence, Scalar, ScalarValue, Schema,
};
use crate::naming::{camel_case, pascal_case};

/// The runtime's package, unless [`Options::runtime`] names another
const RUNTIME: &str = "io.github.snovader.tafla";

/// The package of the generated classes, unless [`Options::package`] names
/// another. It's a placeholder that names no organization, since a project
/// puts generated classes in a package of its own.
const PACKAGE: &str = "generated";

const STYLE: Style = Style {
    width: 100,
    indent: "    ",
    trailing_comma: false,
    hug_arguments: false,
    max_arguments_width: None,
};

/// The longest vector item that's written at fixed positions, in bytes.
/// With uint32 offsets, at most 204 fields fit in 1,024 bytes. At up to 36
/// bytes of bytecode per field, their `write()` stays within `HotSpot`'s
/// default compilation limit of 8,000 bytes.
const MAX_FIXED_ITEM: usize = 1024;

/// Narrow offsets let more fields fit in [`MAX_FIXED_ITEM`]. Limit the
/// extra `write()` for each such table to keep class size and JVM warm-up
/// costs down even when the method still fits the bytecode budget.
const MAX_NARROW_FIELDS: usize = 128;

/// Names that getters and record components can't take, which names take a
/// `_` after too: the methods of `Object` without parameters, which they would
/// override, the methods of structs' records, and the parameters that they
/// write their components with
const MEMBERS: [&str; 12] = [
    "bytes",
    "clone",
    "finalize",
    "getClass",
    "hashCode",
    "notify",
    "notifyAll",
    "offset",
    "serialize",
    "toString",
    "wait",
    "write",
];

/// The tables of fixed size that vectors hold, whose bytes a vector's writer
/// reserves at once with the ends of its items. `writeItems()` writes each end
/// in the offset type of the table that holds the vector, and `write()` each
/// offset in the table's own, whichever they are, so an item's offset type
/// and those of the tables nested in it may differ from its parent's. Any
/// other item is written field by field.
struct FixedItems {
    sizes: FixedSizes,
    /// Whether each definition is such a table, by its index
    items: Vec<bool>,
    /// Whether each definition is such a table, or is nested in one, by its
    /// index, so that it's written at a position in the reserved bytes
    written_at: Vec<bool>,
}

impl FixedItems {
    fn new(schema: &Schema) -> Self {
        let sizes = FixedSizes::new(schema, MAX_FIXED_ITEM);
        let items: Vec<bool> = (0..schema.definitions.len())
            .map(|index| {
                schema.is_item(index)
                    && sizes.table(index).is_some()
                    // A table's one `writeItems()` writes ends of one width.
                    // A table in vectors of several offset types would need
                    // one for each, which isn't worth its code for a shape
                    // that no schema here has: it's written field by field.
                    && schema.vector_offset_type(index).is_some()
                    && fits_field_limit(schema, index)
            })
            .collect();
        let written_at = in_vector_items(schema, |index| items[index]);

        Self {
            sizes,
            items,
            written_at,
        }
    }

    /// Whether the definition at `index` is a table of fixed size that a
    /// vector holds, and that `writeItems()` writes
    fn is_item(&self, index: usize) -> bool {
        self.items[index]
    }

    /// The offset type of the ends that the `writeItems()` of the table at
    /// `index` writes, that of every table that holds a vector of it, or
    /// `None` for a table without one
    fn ends(&self, schema: &Schema, index: usize) -> Option<OffsetType> {
        self.items[index]
            .then(|| schema.vector_offset_type(index))
            .flatten()
    }
}

/// Whether each definition is a table that a reader bounded by a vector item
/// may read: an item of a vector whose table has another offset type, which
/// ends where the item does, or a table that such an item holds, as a field
/// or in a vector of any offset type, which reads within the item too. Their
/// getters check a struct against the reader's end, where every other table's
/// read it from the bytes, which end where its reader does.
fn within_bounded_items(schema: &Schema) -> Vec<bool> {
    let mut within = vec![false; schema.definitions.len()];
    let mut stack: Vec<usize> = (0..schema.definitions.len())
        .filter(|&index| {
            schema.definition(index).is_table()
                && schema.is_item(index)
                && schema.item_bounds(index) != ItemBounds::InPlace
        })
        .collect();

    while let Some(index) = stack.pop() {
        if !within[index] {
            within[index] = true;
            stack.extend(schema.definition(index).held_tables());
        }
    }

    within
}

/// How a definition's getters find and read its fields
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reads {
    /// A message, from the offsets after its header
    Root,
    /// A nested table, from the offsets at its position
    Nested,
    /// A nested table that a reader bounded by a vector item may read
    WithinItem,
}

/// Each table in a fixed-size item has its own `write()`, so check each
/// narrow table separately, even inside a table with uint32 offsets.
fn fits_field_limit(schema: &Schema, index: usize) -> bool {
    let definition = schema.definition(index);
    let fields = &definition.fields;
    if definition.offset_type() != OffsetType::Uint32 && fields.len() > MAX_NARROW_FIELDS {
        return false;
    }

    fields.iter().all(|field| match field.field_type {
        FieldType::Table(nested) => fits_field_limit(schema, nested),
        _ => true,
    })
}

/// The scalars that the table at `index` writes in place with `VarHandle`s
/// when a vector's writer reserved its bytes: its offsets, the ends of a
/// vector of it, and its own scalars. Those of single bytes need no handle.
fn scalars_written_at<'a>(
    schema: &'a Schema,
    fixed: &FixedItems,
    index: usize,
) -> impl Iterator<Item = Scalar> + 'a {
    let definition = schema.definition(index);
    let offsets = fixed.written_at[index].then(|| offset_scalar(definition.offset_type()));
    let ends = fixed.ends(schema, index).map(offset_scalar);

    offsets
        .into_iter()
        .chain(ends)
        .chain(scalars_of(definition))
}

/// The scalar that an offset, a count or an item's end of an offset type is
/// written as
const fn offset_scalar(offset_type: OffsetType) -> Scalar {
    match offset_type {
        OffsetType::Uint8 => Scalar::Uint8,
        OffsetType::Uint16 => Scalar::Uint16,
        OffsetType::Uint32 => Scalar::Uint32,
    }
}

/// Writes an offset or an item's end, which its table's length keeps within
/// its offset type, little-endian
fn offset_write(offset_type: OffsetType, at: &str, value: &str) -> String {
    match offset_type {
        OffsetType::Uint8 => format!("bytes[{at}] = (byte) {value};"),
        OffsetType::Uint16 => format!("INT16.set(bytes, {at}, (short) {value});"),
        OffsetType::Uint32 => format!("INT32.set(bytes, {at}, {value});"),
    }
}

pub fn generate(schema: &Schema, header: &str, options: &Options) -> Vec<GeneratedFile> {
    // Java reads `\u` as a Unicode escape even in comments, such as in a
    // path on Windows, unless it's an escape of the backslash itself, which
    // javac doesn't read on
    let header = format!("// {}", header.replace("\\u", "\\u005cu"));
    let runtime = options.runtime.as_deref().unwrap_or(RUNTIME);
    let package = options
        .package
        .as_ref()
        .map_or(PACKAGE, JavaPackage::as_str);

    // A file's writer, after its header and package
    let start = || {
        let mut writer = CodeWriter::new(STYLE.indent);
        writer.line(&header);
        writer.line(format!("package {package};"));
        writer.blank();
        writer
    };
    let file = |name: &str, contents: String| GeneratedFile {
        path: format!("{}/{name}.java", package.replace('.', "/")),
        contents,
    };

    let fixed = FixedItems::new(schema);
    let within_items = within_bounded_items(schema);
    let mut files = Vec::new();
    for enumeration in &schema.enums {
        let mut writer = start();
        enum_class(&mut writer, enumeration);
        files.push(file(&enumeration.name, writer.finish()));
    }

    for (index, definition) in schema.definitions.iter().enumerate() {
        let mut writer = start();
        match definition.kind {
            Kind::Message(layout) => {
                imports(&mut writer, runtime, schema, &fixed, index);
                message(&mut writer, schema, &fixed, definition, layout);
            }
            Kind::Table(_) => {
                imports(&mut writer, runtime, schema, &fixed, index);
                let reads = if within_items[index] {
                    Reads::WithinItem
                } else {
                    Reads::Nested
                };
                table(&mut writer, schema, &fixed, index, reads);
            }
            Kind::Struct(_) => {
                writer.line(format!("import {runtime}.DecodeException;"));
                // Whose `float16Bits()` rounds the struct's float16s
                if has_float16(definition) {
                    writer.line(format!("import {runtime}.TableWriter;"));
                }
                writer.blank();
                handle_imports(&mut writer);
                writer.line("import java.nio.ByteBuffer;");
                writer.line("import java.nio.ByteOrder;");
                writer.blank();
                structure(&mut writer, schema, definition);
            }
        }
        files.push(file(&definition.name, writer.finish()));

        if schema.is_item(index) {
            let mut writer = start();
            let view = if definition.is_struct() {
                struct_array_view(&mut writer, runtime, definition)
            } else {
                vector_view(&mut writer, runtime, definition, schema.item_bounds(index))
            };
            files.push(file(&view, writer.finish()));
        }
    }

    files
}

/// Whether a struct holds a float16 of its own, which its `write()` rounds
/// with the runtime's `TableWriter.float16Bits()`
fn has_float16(definition: &Definition) -> bool {
    definition
        .fields
        .iter()
        .any(|field| field.field_type == FieldType::Scalar(Scalar::Float16))
}

/// An enum: a class of a constant of each value, by its name in
/// `UPPER_SNAKE_CASE`, which no keyword is, of the primitive type that the
/// getters of its fields return and its writers take. A field holds any value
/// of its integer type, which it reads without a lookup, and compares with
/// the constants as they are, which a `switch` takes as its labels.
fn enum_class(writer: &mut CodeWriter, enumeration: &Enum) {
    let name = &enumeration.name;
    let underlying = enumeration.underlying;
    let constant_type = scalar_type(underlying);

    let mut docs = schema_docs(&enumeration.docs);
    if !docs.is_empty() {
        docs.push(String::new());
    }
    docs.extend([
        format!(
            "Constants of the values that `{name}` names. A field of it is {}, which",
            article(constant_type)
        ),
        format!("holds any `{}`, named or not.", underlying.name()),
    ]);

    writer.lines(&javadoc(&docs));
    writer.open(format!("public final class {name} {{"));
    for value in &enumeration.values {
        let (literal, docs) = enum_value(value);
        writer.lines(&javadoc(&docs));
        writer.line(format!(
            "public static final {constant_type} {} = {literal};",
            value.name.to_ascii_uppercase()
        ));
    }
    writer.blank();
    writer.line(format!("private {name}() {{}}"));
    writer.close("}");
}

/// A value of an enum as a Java literal, with an `L` where it doesn't fit an
/// `int`, as `FORMAT_VERSION` has, and its documentation. A `uint64` beyond a
/// `long`'s greatest is the `long` with its bits, as the getters return it,
/// which the documentation says.
fn enum_value(value: &EnumValue) -> (String, Vec<String>) {
    let bits = i64::try_from(value.value).unwrap_or_else(|_| {
        u64::try_from(value.value)
            .expect("the checker keeps a value within int64 and uint64")
            .cast_signed()
    });
    let suffix = if i32::try_from(bits).is_ok() { "" } else { "L" };

    let mut docs = schema_docs(&value.docs);
    if i128::from(bits) != value.value {
        if !docs.is_empty() {
            docs.push(String::new());
        }
        docs.push(format!("`{}`, as a `long` with the same bits", value.value));
    }

    (format!("{bits}{suffix}"), docs)
}

/// The view of a vector of a table, a lazy `List` whose `get()` reads an
/// item from its end and the end of the item before it, checked against the
/// count that the view read once, and returns the view's class name
fn vector_view(
    writer: &mut CodeWriter,
    runtime: &str,
    definition: &Definition,
    bounds: ItemBounds,
) -> String {
    let table = &definition.name;
    let name = format!("{table}Vector");

    writer.line(format!("import {runtime}.DecodeException;"));
    writer.line(format!("import {runtime}.TableReader;"));
    writer.blank();
    writer.line("import java.util.AbstractList;");
    writer.line("import java.util.RandomAccess;");
    writer.blank();

    writer.lines(&javadoc(&[format!(
        "A vector of `{table}`s, which reads each item when it's asked for"
    )]));
    writer.open(format!(
        "public final class {name} extends AbstractList<{table}> implements RandomAccess {{"
    ));
    writer.line("private final TableReader reader;");
    writer.line("private final int position;");
    writer.line("private final int size;");
    writer.blank();
    writer.lines(&javadoc(&[
        "Views the vector at `position`, as its parent's getter finds it".to_owned(),
        String::new(),
        "@throws DecodeException if the vector's count or the ends of its items aren't within the"
            .to_owned(),
        "    bytes".to_owned(),
    ]));
    writer.open(format!("{name}(TableReader reader, int position) {{"));
    writer.line("this.reader = reader;");
    writer.line("this.position = position;");
    writer.line("this.size = reader.getVectorLength(position);");
    writer.close("}");
    writer.blank();

    view_size(writer, "items");

    writer.lines(&javadoc(&[
        "Reads item `index`, without reading the others".to_owned(),
        String::new(),
        "@throws DecodeException if the item ends before it starts or past the bytes".to_owned(),
        "@throws IndexOutOfBoundsException if the vector has no item `index`".to_owned(),
    ]));
    writer.line("@Override");
    writer.open(format!("public {table} get(int index) {{"));
    if bounds == ItemBounds::InPlace {
        writer.line(format!(
            "return new {table}(reader, reader.getVectorItemOffset(position, size, index));"
        ));
    } else {
        // The item's start and its end, each read once
        writer.line("var range = reader.getVectorItemRange(position, size, index);");
        writer.line("var end = (int) (range >>> Integer.SIZE);");
        writer.blank();
        writer.line(format!(
            "return new {table}(reader.forVectorItem({table}.OFFSET_TYPE, end), (int) range);"
        ));
    }
    writer.close("}");
    writer.blank();

    vector_iterator(writer, table, bounds);
    writer.close("}");

    name
}

/// A vector view's `iterator()`, which carries each item's end to the next
/// item as its start, so that it reads one end for each item, where `get()`
/// reads two
fn vector_iterator(writer: &mut CodeWriter, table: &str, bounds: ItemBounds) {
    writer.lines(&javadoc(&[
        "{@return an iterator of the items in order}, which reads each item's end once, as the"
            .to_owned(),
        "next item's start, where `get()` reads the ends of an item and the one before it. Its"
            .to_owned(),
        "`next()` throws a `DecodeException` if the item ends before it starts or past the"
            .to_owned(),
        "bytes.".to_owned(),
    ]));
    // Qualified, so that a schema can declare its own `Iterator` and
    // `NoSuchElementException`
    writer.line("@Override");
    writer.open(format!("public java.util.Iterator<{table}> iterator() {{"));
    writer.open("return new java.util.Iterator<>() {");
    writer.line("private int index = 0;");
    // Item 0 starts where the items do, so that every item takes the same
    // path. Reading it with `getVectorItemOffset()` instead, a call once in
    // 100 items, which C2 left out of line, kept the reader from escape
    // analysis: reading a vector of 100 tables took 17% longer than with
    // `get()`, and allocated 88 bytes.
    writer.line("// Where item index starts, which is where the item before it ends");
    writer.line("private int start = reader.getVectorItemsStart(position, size);");
    writer.blank();
    writer.line("@Override");
    writer.open("public boolean hasNext() {");
    writer.line("return index < size;");
    writer.close("}");
    writer.blank();
    writer.line("@Override");
    writer.open(format!("public {table} next() {{"));
    writer.open("if (index >= size) {");
    writer.line("throw new java.util.NoSuchElementException();");
    writer.close("}");
    writer.blank();
    writer.line("var item = start;");
    writer.line("start = reader.getVectorItemEnd(position, index++, item);");
    writer.blank();
    if bounds == ItemBounds::InPlace {
        writer.line(format!("return new {table}(reader, item);"));
    } else {
        writer.line(format!(
            "return new {table}(reader.forVectorItem({table}.OFFSET_TYPE, start), item);"
        ));
    }
    writer.close("}");
    writer.close("};");
    writer.close("}");
}

/// The view of an array of a struct, a lazy `List` whose `get()` reads a
/// struct from a view of their bytes, and returns the view's class name
fn struct_array_view(writer: &mut CodeWriter, runtime: &str, definition: &Definition) -> String {
    let structure = &definition.name;
    let name = format!("{structure}Array");

    writer.line(format!("import {runtime}.DecodeException;"));
    writer.line(format!("import {runtime}.TableReader;"));
    writer.blank();
    writer.line("import java.util.AbstractList;");
    writer.line("import java.util.Objects;");
    writer.line("import java.util.RandomAccess;");
    writer.blank();

    writer.lines(&javadoc(&[format!(
        "An array of `{structure}`s, which reads each struct when it's asked for"
    )]));
    writer.open(format!(
        "public final class {name} extends AbstractList<{structure}> implements RandomAccess {{"
    ));
    writer.line("private final java.nio.ByteBuffer view;");
    writer.line("private final int size;");
    writer.blank();
    writer.lines(&javadoc(&[
        "Views the array at `position`, as its parent's getter finds it".to_owned(),
        String::new(),
        "@throws DecodeException if the array's count or its structs aren't within the bytes"
            .to_owned(),
    ]));
    writer.open(format!("{name}(TableReader reader, int position) {{"));
    writer.line(format!(
        "this.view = reader.getStructArray(position, {structure}.SIZE);"
    ));
    writer.line(format!("this.size = view.remaining() / {structure}.SIZE;"));
    writer.close("}");
    writer.blank();

    view_size(writer, "structs");

    writer.lines(&javadoc(&[
        "Reads struct `index`".to_owned(),
        String::new(),
        "@throws IndexOutOfBoundsException if the array has no struct `index`".to_owned(),
    ]));
    writer.line("@Override");
    writer.open(format!("public {structure} get(int index) {{"));
    writer.line("Objects.checkIndex(index, size);");
    writer.line(format!(
        "return {structure}.readUnchecked(view, index * {structure}.SIZE);"
    ));
    writer.close("}");
    writer.close("}");

    name
}

/// A view's `size()`, of the number of items that it read when it was made
fn view_size(writer: &mut CodeWriter, items: &str) {
    writer.lines(&javadoc(&[format!("{{@return the number of {items}}}")]));
    writer.line("@Override");
    writer.open("public int size() {");
    writer.line("return size;");
    writer.close("}");
    writer.blank();
}

/// The imports of the `VarHandle`s that write scalars into bytes, but for
/// `ByteOrder`'s, which follows them
fn handle_imports(writer: &mut CodeWriter) {
    writer.line("import java.lang.invoke.MethodHandles;");
    writer.line("import java.lang.invoke.VarHandle;");
}

/// The imports of the message or table at `index`
fn imports(
    writer: &mut CodeWriter,
    runtime: &str,
    schema: &Schema,
    fixed: &FixedItems,
    index: usize,
) {
    let definition = schema.definition(index);
    let written_at = fixed.written_at[index];
    let layout = match definition.kind {
        Kind::Message(layout) => Some(layout),
        Kind::Table(_) | Kind::Struct(_) => None,
    };
    let has = |predicate: fn(FieldType) -> bool| {
        definition
            .fields
            .iter()
            .any(|field| predicate(field.field_type))
    };
    // A vector of tables or of strings, which a `Fields` record holds in a `List`
    let has_list =
        has(|field_type| matches!(field_type, FieldType::Vector(_) | FieldType::StringVector));
    let has_string_vector = has(|field_type| field_type == FieldType::StringVector);
    let has_view = has(|field_type| {
        matches!(
            field_type,
            FieldType::Vector(_) | FieldType::StructArray(_) | FieldType::StringVector
        )
    });

    let mut names = Vec::new();
    // A versioned message's constructor throws it, and the getters of views
    // document it
    if has_view || layout.is_some_and(|layout| layout.version.is_some()) {
        names.push("DecodeException");
    }
    if schema.changes_offsets(index)
        || layout.is_some_and(|layout| layout.offset_type != OffsetType::Uint32)
    {
        names.push("OffsetType");
    }
    // The getter of a vector of strings returns the runtime's view
    if has_string_vector {
        names.push("StringVector");
    }
    // Messages make a sizer, and tables take a sizer and a writer
    if layout.is_some() {
        names.push("TableLayout");
    }
    names.push("TableReader");
    names.push("TableSizer");
    // Tables take a writer, and a message of an array of structs alone takes
    // its fill
    if layout.is_none() || struct_fill(schema, definition).is_some() {
        names.push("TableWriter");
    }
    for name in names {
        writer.line(format!("import {runtime}.{name};"));
    }

    if definition.fields.iter().any(is_nullable) {
        writer.blank();
        writer.line("import org.jspecify.annotations.Nullable;");
    }

    // A table of fixed size that a vector holds writes a list of its items
    let writes_items = fixed.is_item(index);
    // A table of single bytes and uint8 offsets writes them without handles
    let has_handles = written_at
        && scalars_written_at(schema, fixed, index).any(|scalar| var_handle(scalar).is_some());
    if has_handles || has_list {
        writer.blank();
    }
    if has_handles {
        handle_imports(writer);
        writer.line("import java.nio.ByteOrder;");
    }
    if has_list || writes_items {
        writer.line("import java.util.List;");
    }
    writer.blank();
}

/// Whether a field's getter or its component of the `Fields` record may be
/// `null`: an optional field's component, boxed for a scalar, and the getter
/// of a field that may be missing, but for a scalar's, which returns its
/// default
fn is_nullable(field: &Field) -> bool {
    field.optional || (field.may_be_missing() && !matches!(field.field_type, FieldType::Scalar(_)))
}

/// A versioned message's `versionOf()`, which reads the version in a header
/// without checking it, so that an application can choose the reader of that
/// version before it constructs one
fn version_of(writer: &mut CodeWriter, layout: Layout) {
    writer.lines(&doc_comment(&[
        "Returns the format version in the header of {@code bytes}, without checking it, so that an"
            .to_owned(),
        "application can choose the reader of that version".to_owned(),
        String::new(),
        "@throws DecodeException if the header doesn't fit in {@code bytes}".to_owned(),
    ]));
    writer.open("public static long versionOf(byte[] bytes) {");
    writer.line(format!(
        "return new TableReader(bytes, LAYOUT).{};",
        version_getter(layout)
    ));
    writer.close("}");
}

fn message(
    writer: &mut CodeWriter,
    schema: &Schema,
    fixed: &FixedItems,
    definition: &Definition,
    layout: Layout,
) {
    let name = &definition.name;

    writer.lines(&javadoc(&schema_docs(&definition.docs)));
    writer.open(format!("public final class {name} {{"));
    if let Some(version) = layout.version {
        writer.lines(&doc_comment(&[FORMAT_VERSION_DOC.to_owned()]));
        writer.line(format!(
            "public static final long FORMAT_VERSION = {};",
            version_literal(version)
        ));
        writer.blank();
    }
    if let Some(since) = layout.since {
        writer.lines(&javadoc(&[
            "The first version of the format that the constructor reads, from whose tables the"
                .to_owned(),
            "fields that later versions added are missing".to_owned(),
        ]));
        writer.line(format!(
            "public static final long FIRST_VERSION = {};",
            version_literal(since)
        ));
        writer.blank();
    }
    layout_constant(writer, layout);
    writer.blank();
    writer.line("private final TableReader reader;");
    // Held for the getters of the fields that later versions added
    let holds_version = definition.holds_version();
    if holds_version {
        writer.lines(&javadoc(&[
            "The version of the bytes, from `FIRST_VERSION` to `FORMAT_VERSION`".to_owned(),
        ]));
        writer.line("private final long version;");
    }
    writer.blank();

    constructor(writer, name, layout, holds_version);
    writer.blank();

    if layout.version.is_some() {
        version_of(writer, layout);
        writer.blank();
    }

    writer.lines(&javadoc(&[format!(
        "Writes {} with every field",
        article(name)
    )]));
    writer.open("public static byte[] serialize(Fields fields) {");
    serialize_body(writer, schema, fixed, definition, Output::NewBytes);
    writer.close("}");
    writer.blank();

    writer.lines(&javadoc(&[
        format!(
            "Writes {} with every field into the start of",
            article(name)
        ),
        "`bytes`, as `serialize()` writes it into new bytes, and returns its length. The".to_owned(),
        "bytes needn't be zero, and those after the message keep their values. The caller owns them:"
            .to_owned(),
        "writing into them again, as the next message does, overwrites this one, and what a reader of"
            .to_owned(),
        "them reads. `TableSizer.writer(byte[])` says when reusing bytes pays off.".to_owned(),
        String::new(),
        "@return the number of bytes that hold the message, from the start of `bytes`".to_owned(),
        "@throws IllegalArgumentException if `bytes` are shorter than the message, before any of"
            .to_owned(),
        "    them is written".to_owned(),
    ]));
    writer.open("public static int serializeInto(Fields fields, byte[] bytes) {");
    serialize_body(writer, schema, fixed, definition, Output::GivenBytes);
    writer.close("}");

    if let Some(structure) = struct_fill(schema, definition) {
        writer.blank();
        serialize_structs(writer, name, &structure.name);
    }

    getters(writer, schema, definition, Reads::Root);
    writer.blank();
    fields_record(writer, schema, definition);
    writer.close("}");
}

/// A version as a `long`, as the runtime reads and writes versions, since a
/// version of the offset type `uint32` may not fit in an `int`
fn version_literal(version: u32) -> String {
    if i32::try_from(version).is_ok() {
        version.to_string()
    } else {
        format!("{version}L")
    }
}

/// The schema fixes the position and width of the unsigned version slot.
fn version_getter(layout: Layout) -> String {
    let width = pascal_case(layout.offset_type.name());
    format!("get{width}({})", layout.version_position())
}

/// A message's constructor keeps the version for fields added later.
fn constructor(writer: &mut CodeWriter, name: &str, layout: Layout, holds_version: bool) {
    if layout.reads_all_versions() {
        writer.lines(&doc_comment(&[
            "@throws DecodeException if the header doesn't fit in {@code bytes}".to_owned(),
        ]));
    } else if layout.since.is_some() {
        writer.lines(&doc_comment(&[
            "@throws DecodeException if {@code bytes} are in a format version before".to_owned(),
            "    {@code FIRST_VERSION} or after {@code FORMAT_VERSION}".to_owned(),
        ]));
    } else if layout.version.is_some() {
        writer.lines(&doc_comment(&[
            "@throws DecodeException if {@code bytes} are in another format version".to_owned(),
        ]));
    }
    writer.open(format!("public {name}(byte[] bytes) {{"));
    writer.line("this.reader = new TableReader(bytes, LAYOUT);");

    if layout.version.is_some() {
        writer.blank();
        let getter = version_getter(layout);
        if let Some(check) = layout.version_check() {
            writer.line(format!("long version = reader.{getter};"));
            let condition = version_mismatch(check, "version", "FIRST_VERSION", "FORMAT_VERSION");
            writer.open(format!("if ({condition}) {{"));
            let error = if layout.since.is_some() {
                call(
                    "DecodeException.versionOutsideRange",
                    vec![
                        text("version"),
                        text("FIRST_VERSION"),
                        text("FORMAT_VERSION"),
                    ],
                )
            } else {
                call(
                    "DecodeException.unsupportedVersion",
                    vec![text("version"), text("FORMAT_VERSION")],
                )
            };
            writer.statement(&STYLE, "throw ", &error, ";");
            writer.close("}");
            if holds_version {
                writer.line("this.version = version;");
            }
        } else if holds_version {
            writer.line(format!("this.version = reader.{getter};"));
        } else {
            writer.line(format!("reader.{getter};"));
        }
    }
    writer.close("}");
}

/// The struct of a message's `serialize(count, fill)`: the struct of its
/// only field, an array of structs, if it has a static `write()` to fill it
/// with
fn struct_fill<'a>(schema: &'a Schema, definition: &Definition) -> Option<&'a Definition> {
    let [field] = definition.fields.as_slice() else {
        return None;
    };
    let FieldType::StructArray(index) = field.field_type else {
        return None;
    };

    let structure = schema.definition(index);
    has_static_write(structure).then_some(structure)
}

/// A message of an array of structs alone also has `serialize(count, fill)`,
/// named after `TableBuilder.setVector(count, fields, fill)`, whose `fill`
/// writes each struct straight into the table with the struct's static
/// `write()`, from whatever the caller holds, rather than from records of the
/// structs in an array
fn serialize_structs(writer: &mut CodeWriter, name: &str, structure: &str) {
    writer.lines(&javadoc(&[
        format!(
            "Writes {} of `count` structs, each of which `fill` writes straight into",
            article(name)
        ),
        format!("the table with `{structure}.write(bytes, offset, ...)`, without records of them:"),
        String::new(),
        "{@snippet :".to_owned(),
        format!("{name}.serialize(items.size(), (index, bytes, offset) -> {{"),
        "    var item = items.get(index);".to_owned(),
        format!("    {structure}.write(bytes, offset, ...); // the item's values"),
        "});".to_owned(),
        "}".to_owned(),
        String::new(),
        "@param fill writes struct `index` at `offset` in the table's `bytes`, which may not be zero"
            .to_owned(),
        "@throws IllegalArgumentException if `count` is negative".to_owned(),
    ]));
    writer.open("public static byte[] serialize(int count, TableWriter.StructFill fill) {");
    let arguments = vec![text("1"), text("LAYOUT")];
    writer.statement(
        &STYLE,
        "var sizer = ",
        &call("new TableSizer", arguments),
        ";",
    );
    writer.line(format!(
        "sizer.addStructArray(count, {structure}.SIZE, {structure}.ALIGNMENT);"
    ));
    writer.blank();
    writer.line("var writer = sizer.writer();");
    writer.line(format!(
        "writer.setStructs(0, count, {structure}.SIZE, {structure}.ALIGNMENT, fill);"
    ));
    writer.blank();
    writer.line("return writer.bytes();");
    writer.close("}");
}

/// Where a message's `serialize()` or `serializeInto()` writes it
#[derive(Clone, Copy)]
enum Output {
    /// New bytes of its length, which `serialize()` returns
    NewBytes,
    /// The start of the caller's `bytes`, whose length `serializeInto()`
    /// returns
    GivenBytes,
}

/// The body of a message's `serialize()` or `serializeInto()`: the sizer, the
/// writer into its output, the fields, and what the method returns
fn serialize_body(
    writer: &mut CodeWriter,
    schema: &Schema,
    fixed: &FixedItems,
    definition: &Definition,
    output: Output,
) {
    let arguments = vec![text(definition.fields.len().to_string()), text("LAYOUT")];
    writer.statement(
        &STYLE,
        "var sizer = ",
        &call("new TableSizer", arguments),
        ";",
    );
    sizes(writer, schema, fixed, definition);
    writer.blank();
    writer.line(match output {
        Output::NewBytes => "var writer = sizer.writer();",
        Output::GivenBytes => "var writer = sizer.writer(bytes);",
    });
    writes(writer, schema, fixed, definition);
    writer.blank();
    writer.line(match output {
        Output::NewBytes => "return writer.bytes();",
        Output::GivenBytes => "return writer.byteLength();",
    });
}

/// The layout, from the runtime's builder of layouts
fn layout_constant(writer: &mut CodeWriter, layout: Layout) {
    let mut options = Vec::new();
    if layout.sized {
        options.push(".sized(true)".to_owned());
    }
    if layout.version.is_some() {
        options.push(".version(FORMAT_VERSION)".to_owned());
    }
    if layout.offset_type != OffsetType::Uint32 {
        options.push(format!(
            ".offsetType(OffsetType.{})",
            layout.offset_type.name().to_ascii_uppercase()
        ));
    }

    if options.is_empty() {
        writer.line("private static final TableLayout LAYOUT = TableLayout.DEFAULT;");
        return;
    }
    writer.line("private static final TableLayout LAYOUT = TableLayout.builder()");
    writer.indent();
    for option in options {
        writer.line(option);
    }
    writer.line(".build();");
    writer.dedent();
}

fn table(writer: &mut CodeWriter, schema: &Schema, fixed: &FixedItems, index: usize, reads: Reads) {
    let definition = schema.definition(index);
    let name = &definition.name;

    writer.lines(&javadoc(&schema_docs(&definition.docs)));
    writer.open(format!("public final class {name} {{"));
    writer.lines(&javadoc(&[
        format!(
            "The alignment that a parent pads {} to: the largest",
            article(name)
        ),
        "alignment of its arrays and nested tables, or 1".to_owned(),
    ]));
    writer.line(format!(
        "public static final int ALIGNMENT = {};",
        schema.table_alignment(index)
    ));
    if schema.changes_offsets(index) {
        let offset_type = definition.offset_type().name().to_ascii_uppercase();
        writer.blank();
        writer.lines(&javadoc(&[format!(
            "The offset type of every `{name}`, which differs from that of a table that holds it"
        )]));
        writer.line(format!(
            "static final OffsetType OFFSET_TYPE = OffsetType.{offset_type};"
        ));
    }
    if fixed.is_item(index) {
        let size = fixed.sizes.table(index).expect("a table of fixed size");
        writer.blank();
        writer.lines(&javadoc(&[format!(
            "The byte length of every `{name}`, whose fields' sizes the schema fixes"
        )]));
        writer.line(format!("static final int SIZE = {size};"));
    }
    writer.blank();
    if fixed.written_at[index] {
        var_handles(
            writer,
            "// In a vector's items, fields lie at fixed offsets, so they're written in place, little-endian",
            scalars_written_at(schema, fixed, index),
        );
    }
    writer.line("private final TableReader reader;");
    writer.line("private final int position;");
    writer.blank();
    writer.open(format!("{name}(TableReader reader, int position) {{"));
    writer.line("this.reader = reader;");
    writer.line("this.position = position;");
    writer.close("}");
    writer.blank();

    nested_size_and_write(writer, schema, fixed, index);
    getters(writer, schema, definition, reads);
    writer.blank();
    fields_record(writer, schema, definition);
    writer.close("}");
}

/// The static methods with which a parent sizes and writes a nested table
fn nested_size_and_write(
    writer: &mut CodeWriter,
    schema: &Schema,
    fixed: &FixedItems,
    index: usize,
) {
    let definition = schema.definition(index);
    let name = &definition.name;
    let fields = definition.fields.len();
    let (start, end) = if schema.changes_offsets(index) {
        (
            format!("startTable({fields}, OFFSET_TYPE)"),
            "endTableWithOffsetType",
        )
    } else {
        (format!("startTable({fields})"), "endTable")
    };

    writer.lines(&javadoc(&[
        format!(
            "Adds {} to its parent's sizer, after the field or",
            article(name)
        ),
        "vector that holds it".to_owned(),
    ]));
    writer.open("public static void size(TableSizer sizer, Fields fields) {");
    writer.line(format!("var parent = sizer.{start};"));
    sizes(writer, schema, fixed, definition);
    writer.line(format!("sizer.{end}(parent);"));
    writer.close("}");
    writer.blank();

    writer.lines(&javadoc(&[
        format!(
            "Writes {} where its parent's writer is, after the",
            article(name)
        ),
        "field or vector that holds it".to_owned(),
    ]));
    writer.open("public static void write(TableWriter writer, Fields fields) {");
    writer.line(format!("var parent = writer.{start};"));
    writes(writer, schema, fixed, definition);
    writer.line(format!("writer.{end}(parent);"));
    writer.close("}");

    if fixed.written_at[index] {
        writer.blank();
        write_at(writer, schema, fixed, definition);
    }
    if let Some(ends) = fixed.ends(schema, index) {
        writer.blank();
        write_items(writer, definition, ends);
    }
}

/// The package-private `write()` of a table of fixed size that a vector
/// holds, or that such a table nests, which writes its offsets and its fields
/// at the positions that the schema fixes, from the table's own in the bytes
/// that the vector reserved, as a struct writes its scalars
fn write_at(writer: &mut CodeWriter, schema: &Schema, fixed: &FixedItems, definition: &Definition) {
    let prefix = fixed
        .sizes
        .prefix(schema, definition)
        .expect("a table of fixed size has positions within its size");

    writer.lines(&javadoc(&[
        format!(
            "Writes {} at `offset` in `bytes`, which must hold it: its",
            article(&definition.name)
        ),
        "offsets and its fields, at the positions that the schema fixes".to_owned(),
    ]));
    writer.open("static void write(Fields fields, byte[] bytes, int offset) {");
    let offset_type = definition.offset_type();
    for (index, position) in prefix.positions().iter().enumerate() {
        let slot = offset_expression("offset", prefix.slot(index));
        writer.line(offset_write(offset_type, &slot, &position.to_string()));
    }
    for (field, &position) in definition.fields.iter().zip(prefix.positions()) {
        let value = format!("fields.{}()", identifier(&field.name));
        let at = offset_expression("offset", position);
        writer.line(match field.field_type {
            FieldType::Scalar(scalar) => format!("{};", struct_write(scalar, &at, &value)),
            FieldType::Struct(_) => format!("{value}.write(bytes, {at});"),
            FieldType::Table(table) => {
                format!(
                    "{}.write({value}, bytes, {at});",
                    schema.definition(table).name
                )
            }
            _ => unreachable!("a table of fixed size holds only fields of fixed sizes"),
        });
    }
    writer.close("}");
}

/// The package-private `writeItems()` of a table of fixed size that a vector
/// holds, which the runtime's `setFixedVector()` calls to fill the bytes that
/// it reserved. The loop is here rather than in the runtime, so that the JIT
/// compiles it for the lists of this item alone. Each end is written with its
/// item, since a pass of its own over the ends was slower in Go, C# and Swift.
/// The ends are of the offset type `ends`, that of the table that holds the
/// vector, whose sizer keeps the last of them within it.
fn write_items(writer: &mut CodeWriter, definition: &Definition, ends: OffsetType) {
    let name = &definition.name;

    writer.lines(&javadoc(&[
        format!("Writes the items of a vector of `{name}`s and their ends into `bytes`, where its"),
        "parent's writer reserved them after the vector's count at `vector`".to_owned(),
        String::new(),
        "@return where the last item ends in `bytes`".to_owned(),
    ]));
    writer.open("static int writeItems(List<Fields> items, byte[] bytes, int vector) {");
    writer.line("var slot = vector;");
    let width = ends.size();
    let (first_end, next_slot) = if width == 1 {
        ("items.size() + 1".to_owned(), "slot++;".to_owned())
    } else {
        (
            format!("(items.size() + 1) * {width}"),
            format!("slot += {width};"),
        )
    };
    writer.line(format!("var end = {first_end};"));
    writer.open("for (var item : items) {");
    writer.line("write(item, bytes, vector + end);");
    writer.line("end += SIZE;");
    writer.line(next_slot);
    writer.line(offset_write(ends, "slot", "end"));
    writer.close("}");
    writer.blank();
    writer.line("return vector + end;");
    writer.close("}");
}

#[allow(clippy::too_many_lines)]
fn structure(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    let name = &definition.name;
    // Each field, its offset in the struct, and its own struct's size
    let mut offset = 0;
    let fields: Vec<(String, FieldType, usize)> = definition
        .fields
        .iter()
        .map(|field| {
            let at = offset;
            offset += match field.field_type {
                FieldType::Scalar(scalar) => usize::from(scalar.size()),
                FieldType::Struct(index) => schema.definition(index).struct_layout().size,
                _ => unreachable!("structs hold scalars and structs only"),
            };
            (identifier(&field.name), field.field_type, at)
        })
        .collect();

    writer.lines(&javadoc(&schema_docs(&definition.docs)));
    let components = fields
        .iter()
        .map(|(field, field_type, _)| text(format!("{} {field}", value_type(*field_type, schema))))
        .collect();
    writer.statement(
        &STYLE,
        "public ",
        &call(format!("record {name}"), components),
        " {",
    );
    writer.indent();
    writer.lines(&javadoc(&[format!("The byte length of {}", article(name))]));
    writer.line(format!(
        "public static final int SIZE = {};",
        definition.struct_layout().size
    ));
    writer.blank();
    writer.lines(&javadoc(&[format!(
        "The alignment of an array of {}: its largest scalar's size",
        article(name)
    )]));
    writer.line(format!(
        "public static final int ALIGNMENT = {};",
        definition.struct_layout().alignment
    ));
    writer.blank();

    var_handles(
        writer,
        "// The fields lie at fixed offsets, so they're read and written in place, little-endian",
        scalars_of(definition),
    );

    writer.lines(&javadoc(&[
        format!("Reads {} at `offset` in `bytes`", article(name)),
        String::new(),
        "@throws DecodeException if `bytes` end before it does".to_owned(),
    ]));
    struct_reader(writer, schema, name, &fields, StructInput::Bytes);
    writer.blank();

    writer.lines(&javadoc(&[
        format!(
            "Reads {} at `offset` in a little-endian view, such as of an array of them",
            article(name)
        ),
        String::new(),
        "@throws DecodeException if the view ends before it does".to_owned(),
    ]));
    struct_reader(writer, schema, name, &fields, StructInput::View);
    writer.blank();

    writer.lines(&javadoc(&[format!(
        "{{@return the bytes of `{name}`s one after another, as an array of them holds them}}"
    )]));
    writer.open(format!(
        "public static byte[] serializeArray({name}[] items) {{"
    ));
    writer.line("var bytes = new byte[items.length * SIZE];");
    writer.open("for (int i = 0; i < items.length; i++) {");
    writer.line("items[i].write(bytes, i * SIZE);");
    writer.close("}");
    writer.blank();
    writer.line("return bytes;");
    writer.close("}");
    writer.blank();

    writer.open("public byte[] serialize() {");
    writer.line("var bytes = new byte[SIZE];");
    writer.line("write(bytes, 0);");
    writer.blank();
    writer.line("return bytes;");
    writer.close("}");
    writer.blank();

    // The scalars' writes, at their offsets
    let write_scalars = |writer: &mut CodeWriter| {
        for (field, field_type, at) in &fields {
            let at = offset_expression("offset", *at);
            match field_type {
                FieldType::Scalar(scalar) => {
                    writer.line(format!("{};", struct_write(*scalar, &at, field)));
                }
                FieldType::Struct(_) => writer.line(format!("{field}.write(bytes, {at});")),
                _ => unreachable!("structs hold scalars and structs only"),
            }
        }
    };

    // A static write of the struct's values, from which a caller writes
    // what it holds, such as in a message's fill, without creating a record,
    // and which the record's write calls
    let static_write = has_static_write(definition);
    if static_write {
        writer.lines(&javadoc(&[
            format!(
                "Writes {} of these values at `offset` in `bytes`, which must hold it,",
                article(name)
            ),
            "without creating one".to_owned(),
        ]));
        let parameters = ["byte[] bytes".to_owned(), "int offset".to_owned()]
            .into_iter()
            .chain(fields.iter().map(|(field, field_type, _)| {
                format!("{} {field}", value_type(*field_type, schema))
            }))
            .map(text)
            .collect();
        writer.statement(
            &STYLE,
            "public ",
            &call("static void write", parameters),
            " {",
        );
        writer.indent();
        write_scalars(writer);
        writer.close("}");
        writer.blank();
    }

    writer.lines(&javadoc(&[format!(
        "Writes the `{name}` at `offset` in `bytes`, which must hold it"
    )]));
    writer.open("public void write(byte[] bytes, int offset) {");
    if static_write {
        let values = ["bytes".to_owned(), "offset".to_owned()]
            .into_iter()
            .chain(fields.iter().map(|(field, _, _)| field.clone()))
            .map(text)
            .collect();
        writer.statement(&STYLE, "", &call("write", values), ";");
    } else {
        write_scalars(writer);
    }
    writer.close("}");
    writer.close("}");
}

#[derive(Clone, Copy)]
enum StructInput {
    Bytes,
    View,
}

/// Check the whole struct once. A nested struct lies within it, and an
/// array view checks the index before reading an element. Checking each
/// element again made reading an array of 100 structs 3% slower.
fn struct_reader(
    writer: &mut CodeWriter,
    schema: &Schema,
    name: &str,
    fields: &[(String, FieldType, usize)],
    input: StructInput,
) {
    let (parameter, source, length, location) = match input {
        StructInput::Bytes => ("byte[] bytes", "bytes", "bytes.length", "`bytes`"),
        StructInput::View => (
            "ByteBuffer view",
            "view",
            "view.limit()",
            "a little-endian view",
        ),
    };
    writer.open(format!(
        "public static {name} read({parameter}, int offset) {{"
    ));
    struct_bounds_check(writer, length);
    writer.line(format!("return readUnchecked({source}, offset);"));
    writer.close("}");
    writer.blank();

    writer.lines(&javadoc(&[
        format!("Reads {} at `offset` in {location}.", article(name)),
        "The caller has checked that the whole struct fits.".to_owned(),
    ]));
    writer.open(format!(
        "static {name} readUnchecked({parameter}, int offset) {{"
    ));
    let reads = fields
        .iter()
        .map(|(_, field_type, at)| {
            let at = offset_expression("offset", *at);
            text(match field_type {
                FieldType::Scalar(scalar) => match input {
                    StructInput::Bytes => struct_read(*scalar, &at),
                    StructInput::View => view_read(*scalar, &at),
                },
                FieldType::Struct(index) => {
                    let nested = &schema.definition(*index).name;
                    format!("{nested}.readUnchecked({source}, {at})")
                }
                _ => unreachable!("structs hold scalars and structs only"),
            })
        })
        .collect();
    writer.statement(&STYLE, "return ", &call(format!("new {name}"), reads), ";");
    writer.close("}");
}

/// The scalars that a struct or a table holds itself, rather than in the
/// structs and tables nested in it
fn scalars_of(definition: &Definition) -> impl Iterator<Item = Scalar> + '_ {
    let types = definition.fields.iter().map(|field| field.field_type);
    types.filter_map(|field_type| match field_type {
        FieldType::Scalar(scalar) => Some(scalar),
        _ => None,
    })
}

/// The constants of the `VarHandle`s that access `scalars` in bytes, one for
/// each width and kind, after a `comment` on what lies there, or nothing for
/// scalars of single bytes
fn var_handles(writer: &mut CodeWriter, comment: &str, scalars: impl IntoIterator<Item = Scalar>) {
    let mut handles: Vec<&str> = Vec::new();
    for (handle, array) in scalars.into_iter().filter_map(var_handle) {
        if handles.contains(&handle) {
            continue;
        }

        if handles.is_empty() {
            writer.line(comment);
        }
        handles.push(handle);
        writer.line(format!("private static final VarHandle {handle} ="));
        writer.indent();
        writer.line(format!(
            "MethodHandles.byteArrayViewVarHandle({array}.class, ByteOrder.LITTLE_ENDIAN);"
        ));
        writer.dedent();
    }

    if !handles.is_empty() {
        writer.blank();
    }
}

/// Whether a struct declares a static `write()` of its values, which take
/// a Java method's parameter slots after the bytes and the offset: the JVM's
/// 255, which a record's constructor shares with `this`, as the checker
/// counts them
fn has_static_write(definition: &Definition) -> bool {
    let slots: usize = definition
        .fields
        .iter()
        .map(|field| java_parameter_slots(field.field_type))
        .sum();

    slots + 2 <= MAX_JAVA_PARAMETER_SLOTS + 1
}

fn fields_record(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    writer.lines(&javadoc(&[format!(
        "The fields of {}, to write",
        article(&definition.name)
    )]));
    // An optional field is null where the table leaves it out, so an
    // optional scalar is boxed
    let components = definition
        .fields
        .iter()
        .map(|field| {
            let input = match field.field_type {
                FieldType::Scalar(scalar) if field.optional => nullable(boxed_type(scalar)),
                field_type if field.optional => nullable(&input_type(field_type, schema)),
                field_type => input_type(field_type, schema),
            };
            text(format!("{input} {}", identifier(&field.name)))
        })
        .collect();

    // A record of arrays compares them by identity, which doesn't matter for
    // values that are only written
    let has_array = definition.fields.iter().any(|field| {
        matches!(
            field.field_type,
            FieldType::Array(_) | FieldType::StructArray(_)
        )
    });
    if has_array {
        writer.line("@SuppressWarnings(\"ArrayRecordComponent\") // Written, not compared");
    }
    writer.statement(&STYLE, "public ", &call("record Fields", components), " {}");
}

/// The calls that add a table's fields to its sizer, in order
fn sizes(writer: &mut CodeWriter, schema: &Schema, fixed: &FixedItems, definition: &Definition) {
    for field in &definition.fields {
        if !field.optional {
            size(writer, schema, fixed, field);
            continue;
        }

        // An absent field adds nothing: its offset is counted with the
        // table's others
        writer.open(format!(
            "if (fields.{}() != null) {{",
            identifier(&field.name)
        ));
        size(writer, schema, fixed, field);
        writer.close("}");
    }
}

/// The calls that add a field to its table's sizer
fn size(writer: &mut CodeWriter, schema: &Schema, fixed: &FixedItems, field: &Field) {
    let value = format!("fields.{}()", identifier(&field.name));
    let (method, arguments) = match field.field_type {
        FieldType::StringVector => ("addStringVector".to_owned(), vec![text(value)]),
        FieldType::Scalar(scalar) => (format!("add{}", method_name(scalar)), vec![]),
        FieldType::Array(Scalar::Bool) => (
            "addBoolArray".to_owned(),
            vec![text(format!("{value}.length"))],
        ),
        FieldType::Array(scalar) => (
            format!("add{}Array", method_name(scalar)),
            vec![text(format!("{value}.length"))],
        ),
        FieldType::String => ("addString".to_owned(), vec![text(value)]),
        FieldType::Struct(index) => {
            let structure = &schema.definition(index).name;
            (
                "addStruct".to_owned(),
                vec![text(format!("{structure}.SIZE"))],
            )
        }
        FieldType::StructArray(index) => {
            let structure = &schema.definition(index).name;
            (
                "addStructArray".to_owned(),
                vec![
                    text(format!("{value}.length")),
                    text(format!("{structure}.SIZE")),
                    text(format!("{structure}.ALIGNMENT")),
                ],
            )
        }
        FieldType::Table(index) => {
            let table = &schema.definition(index).name;
            if schema.table_may_need_padding(index) {
                writer.line(format!("sizer.addTable({table}.ALIGNMENT);"));
            }
            writer.statement(
                &STYLE,
                "",
                &call(format!("{table}.size"), vec![text("sizer"), text(value)]),
                ";",
            );
            return;
        }
        FieldType::Vector(index) => {
            let table = &schema.definition(index).name;
            if fixed.is_item(index) {
                let arguments = vec![
                    text(format!("{value}.size()")),
                    text(format!("{table}.SIZE")),
                ];
                let call = call("sizer.addFixedVector", arguments);
                writer.statement(&STYLE, "", &call, ";");
                return;
            }

            writer.line(format!("sizer.addVector({value}.size());"));
            writer.open(format!("for (var item : {value}) {{"));
            if let Some(alignment) = schema.item_alignment(field) {
                writer.line(format!("sizer.addTable({alignment});"));
            }
            writer.line(format!("{table}.size(sizer, item);"));
            writer.close("}");
            return;
        }
    };
    writer.statement(&STYLE, "", &call(format!("sizer.{method}"), arguments), ";");
}

/// The calls that write a table's fields, in order, each with its index
fn writes(writer: &mut CodeWriter, schema: &Schema, fixed: &FixedItems, definition: &Definition) {
    for (index, field) in definition.fields.iter().enumerate() {
        if !field.optional {
            write(writer, schema, fixed, index, field);
            continue;
        }

        writer.open(format!(
            "if (fields.{}() == null) {{",
            identifier(&field.name)
        ));
        writer.line(format!("writer.setAbsent({index});"));
        writer.close("} else {");
        writer.indent();
        write(writer, schema, fixed, index, field);
        writer.close("}");
    }
}

/// The calls that write field `index` of a table
fn write(
    writer: &mut CodeWriter,
    schema: &Schema,
    fixed: &FixedItems,
    index: usize,
    field: &Field,
) {
    let value = format!("fields.{}()", identifier(&field.name));
    let position = text(index.to_string());
    let (method, arguments) = match field.field_type {
        FieldType::StringVector => ("setStringVector".to_owned(), vec![position, text(value)]),
        FieldType::Scalar(Scalar::Bool) => (
            "setUint8".to_owned(),
            vec![position, text(format!("(short) ({value} ? 1 : 0)"))],
        ),
        FieldType::Scalar(scalar) => (
            format!("set{}", method_name(scalar)),
            vec![position, text(value)],
        ),
        // Bools, which the writer writes as bytes of 1 and 0
        FieldType::Array(Scalar::Bool) => ("setBoolArray".to_owned(), vec![position, text(value)]),
        FieldType::Array(scalar) => (
            format!("set{}Array", method_name(scalar)),
            vec![position, text(value)],
        ),
        FieldType::String => ("setString".to_owned(), vec![position, text(value)]),
        FieldType::Struct(_) => (
            "setStruct".to_owned(),
            vec![position, text(format!("{value}.serialize()"))],
        ),
        // Each struct is written straight into the table, rather than
        // into an array of their bytes that's then copied, which took
        // 1.5 times as long to write 100 structs
        FieldType::StructArray(struct_index) => {
            let structure = &schema.definition(struct_index).name;
            (
                "setStructs".to_owned(),
                vec![
                    position,
                    text(value),
                    text(format!("{structure}.SIZE")),
                    text(format!("{structure}.ALIGNMENT")),
                    text(format!("{structure}::write")),
                ],
            )
        }
        FieldType::Table(table_index) => {
            let table = &schema.definition(table_index).name;
            writer.line(format!("writer.setTable({index}, {table}.ALIGNMENT);"));
            writer.statement(
                &STYLE,
                "",
                &call(format!("{table}.write"), vec![text("writer"), text(value)]),
                ";",
            );
            return;
        }
        FieldType::Vector(table_index) if fixed.is_item(table_index) => {
            let table = &schema.definition(table_index).name;
            (
                "setFixedVector".to_owned(),
                vec![position, text(value), text(format!("{table}::writeItems"))],
            )
        }
        FieldType::Vector(table_index) => {
            // The vector's locals are named after the field's index, since
            // its name may be a keyword or another local's
            let table = &schema.definition(table_index).name;
            let vector = format!("vector{index}");
            let written = format!("written{index}");
            let alignment = schema.item_alignment(field);
            let start = if let Some(alignment) = alignment {
                writer.line(format!("var count{index} = {value}.size();"));
                call(
                    "writer.setVectorAligned",
                    vec![
                        position,
                        text(format!("count{index}")),
                        text(alignment.to_string()),
                    ],
                )
            } else {
                call(
                    "writer.setVector",
                    vec![position, text(format!("{value}.size()"))],
                )
            };
            writer.statement(&STYLE, &format!("var {vector} = "), &start, ";");
            // Iterated rather than indexed, since get() of a List without
            // random access, such as a LinkedList, walks the list
            writer.line(format!("var {written} = 0;"));
            writer.open(format!("for (var item : {value}) {{"));
            writer.line(format!("{table}.write(writer, item);"));
            if let Some(alignment) = alignment {
                writer.line(format!(
                    "writer.setItemEndAligned({vector}, {written}++, count{index}, {alignment});"
                ));
            } else {
                writer.line(format!("writer.setItemEnd({vector}, {written}++);"));
            }
            writer.close("}");
            return;
        }
    };
    writer.statement(
        &STYLE,
        "",
        &call(format!("writer.{method}"), arguments),
        ";",
    );
}

fn getters(writer: &mut CodeWriter, schema: &Schema, definition: &Definition, reads: Reads) {
    let is_root = reads == Reads::Root;
    for (index, field) in definition.fields.iter().enumerate() {
        let offset = if is_root {
            format!("reader.rootOffset({index})")
        } else {
            format!("reader.fieldOffset(position, {index})")
        };

        // A scalar that may be missing returns its default, as a primitive,
        // and every other field that may be missing returns null
        let default = match field.field_type {
            FieldType::Scalar(scalar) => field.default.map(|value| java_literal(value, scalar)),
            _ => None,
        };
        let value_type = value_type(field.field_type, schema);
        let returned = if field.may_be_missing() && default.is_none() {
            nullable(&value_type)
        } else {
            value_type
        };

        let mut docs = getter_docs(field, schema);
        if let Some(default) = &default {
            if !docs.is_empty() {
                docs.push(String::new());
            }
            docs.push(format!(
                "`{default}` when the table doesn't hold it, as `{}()` tells",
                presence_method_name(field)
            ));
        }

        writer.blank();
        writer.lines(&javadoc(&docs));
        writer.open(format!(
            "public {returned} {}() {{",
            identifier(&field.name)
        ));
        let missing = default.as_deref().unwrap_or("null");
        let read_offset = missing_checks(
            writer,
            definition.presence(index),
            is_root,
            &offset,
            missing,
        );
        read(writer, schema, definition, reads, field, &read_offset);
        writer.close("}");

        if let FieldType::Array(scalar) = field.field_type {
            array_view_getter(writer, definition, index, field, scalar, is_root, &offset);
        }
        if default.is_some() {
            presence_method(writer, definition, index, field, is_root, &offset);
        }
    }
}

/// The statement that returns a field's value from its position, `offset`
fn read(
    writer: &mut CodeWriter,
    schema: &Schema,
    parent: &Definition,
    reads: Reads,
    field: &Field,
    offset: &str,
) {
    match field.field_type {
        // The runtime's view, which reads each string when it's asked for, as
        // the views of vectors of tables read their items
        FieldType::StringVector => {
            writer.line(format!("return new StringVector(reader, {offset});"));
        }
        FieldType::Scalar(Scalar::Bool) => {
            writer.line(format!("return reader.getUint8({offset}) != 0;"));
        }
        FieldType::Scalar(scalar) => {
            writer.line(format!(
                "return reader.get{}({offset});",
                method_name(scalar)
            ));
        }
        // A bool for each byte, true where it isn't 0, whose bytes the view
        // reads in place
        FieldType::Array(Scalar::Bool) => {
            writer.line(format!("return reader.getBoolArray({offset});"));
        }
        FieldType::Array(scalar) => {
            writer.line(format!(
                "return reader.get{}Array({offset});",
                method_name(scalar)
            ));
        }
        FieldType::String => writer.line(format!("return reader.getString({offset});")),
        FieldType::Struct(index) => {
            let structure = &schema.definition(index).name;
            if reads == Reads::WithinItem {
                // The item may end before the backing array does. Its limit
                // proves the struct fits both, so check only the item.
                let within = call(
                    "reader.structOffset",
                    vec![text(offset), text(format!("{structure}.SIZE"))],
                );
                let read = call(
                    format!("{structure}.readUnchecked"),
                    vec![text("reader.bytes()"), within],
                );
                writer.statement(&STYLE, "return ", &read, ";");
            } else {
                writer.line(format!(
                    "return {structure}.read(reader.bytes(), {offset});"
                ));
            }
        }
        // The view, which reads each item when it's asked for, so that a
        // reader of some items doesn't read the others, and C2's escape
        // analysis removes the readers and records of those it reads in a
        // loop, which a list or array of every item would hold
        FieldType::StructArray(_) | FieldType::Vector(_) => {
            writer.line(format!(
                "return new {}(reader, {offset});",
                value_type(field.field_type, schema)
            ));
        }
        FieldType::Table(table) => {
            let nested = schema.definition(table);
            let table = &nested.name;
            if parent.offset_type() == nested.offset_type() {
                writer.line(format!("return new {table}(reader, {offset});"));
            } else {
                let reader = call(
                    "reader.withOffsetType",
                    vec![text(format!("{table}.OFFSET_TYPE"))],
                );
                let read = call(format!("new {table}"), vec![reader, text(offset)]);
                writer.statement(&STYLE, "return ", &read, ";");
            }
        }
    }
}

/// A getter's Javadoc: the field's documentation, and for a field of an enum
/// or an array of them, the enum, which the type that it returns doesn't
/// name, and for a vector or an array of structs, that the getter returns a
/// view whose items are read, and fail, when they're asked for
fn getter_docs(field: &Field, schema: &Schema) -> Vec<String> {
    let mut docs = schema_docs(&field.docs);
    if let Some(index) = field.enumeration {
        let name = &schema.enumeration(index).name;
        if !docs.is_empty() {
            docs.push(String::new());
        }
        docs.push(match field.field_type {
            FieldType::Array(_) => format!("Values of {{@link {name}}}, named or not"),
            _ => format!("A value of {{@link {name}}}, named or not"),
        });
    }

    let (view, items) = match field.field_type {
        FieldType::Vector(_) => (ITEMS_VIEW, "the items' ends"),
        FieldType::StructArray(_) => (ITEMS_VIEW, "the structs"),
        FieldType::StringVector => (STRINGS_VIEW, "the strings' ends"),
        _ => return docs,
    };

    if !docs.is_empty() {
        docs.push(String::new());
    }
    docs.extend(view.iter().map(|&line| line.to_owned()));
    docs.extend([
        String::new(),
        format!("@throws DecodeException if the count or {items} aren't within the bytes"),
    ]);

    docs
}

/// What the getter of a vector or an array of structs says of its view
const ITEMS_VIEW: [&str; 2] = [
    "Views the items, reading each one when it's asked for, so that an item whose bytes are",
    "corrupt throws a `DecodeException` when it's read, rather than here",
];

/// What the getter of a vector of strings says of its view
const STRINGS_VIEW: [&str; 2] = [
    "Views the strings, reading each one when it's asked for, so that a string whose bytes are",
    "corrupt throws a `DecodeException` when it's read, rather than here",
];

/// Writes the getter of the view of an array of scalars, `<field>View()`,
/// beside its getter, which copies them. An array of bools is viewed as the
/// bytes of a `uint8` array, which its getter reads into bools, and an array
/// of float16s as their bits, which its getter widens to floats, since the
/// JDK has no buffer of float16s. The view of an array that may be missing
/// is `null` where the table doesn't hold it, as the array is, so that a
/// caller tells it from an empty one alike.
fn array_view_getter(
    writer: &mut CodeWriter,
    definition: &Definition,
    index: usize,
    field: &Field,
    scalar: Scalar,
    is_root: bool,
    offset: &str,
) {
    let getter = identifier(&field.name);
    let elements = format!("Views the elements of `{getter}()` in place, read-only, without");

    let mut docs = schema_docs(&field.docs);
    if !docs.is_empty() {
        docs.push(String::new());
    }
    match signed_type(scalar) {
        Some(signed) => docs.extend([
            elements,
            format!("copying them, as `{signed}`s with the same bits"),
        ]),
        None => docs.push(format!("{elements} copying them")),
    }
    match scalar {
        Scalar::Bool => docs.extend([
            String::new(),
            "A byte for each bool, which is true where it isn't 0".to_owned(),
        ]),
        Scalar::Float16 => docs.extend([
            String::new(),
            format!("`Float.float16ToFloat()` widens each to the `float` that `{getter}()` reads"),
        ]),
        _ => {}
    }

    // Qualified, so that a schema can declare its own `FloatBuffer`
    let mut view = format!("java.nio.{}", nio_buffer(scalar));
    if field.may_be_missing() {
        view = nullable(&view);
        docs.push(String::new());
        docs.push(format!(
            "Returns `null` when the table doesn't hold them, as `{getter}()` does"
        ));
    }

    writer.blank();
    writer.lines(&javadoc(&docs));
    writer.open(format!(
        "public {view} {}View() {{",
        camel_case(&field.name)
    ));
    let offset = missing_checks(writer, definition.presence(index), is_root, offset, "null");
    writer.line(format!(
        "return reader.get{}ArrayView({offset});",
        method_name(scalar)
    ));
    writer.close("}");
}

/// Writes the method that tells whether the table holds a scalar that may be
/// missing, `has<Field>()`, whose getter returns its default otherwise
fn presence_method(
    writer: &mut CodeWriter,
    definition: &Definition,
    index: usize,
    field: &Field,
    is_root: bool,
    offset: &str,
) {
    writer.blank();
    writer.lines(&javadoc(&[format!(
        "Whether the table holds `{}()`, which returns its default otherwise",
        identifier(&field.name)
    )]));
    writer.open(format!(
        "public boolean {}() {{",
        presence_method_name(field)
    ));

    let presence = definition.presence(index);
    let since = presence.added.map(|added| since_condition(added, is_root));
    match (since, presence.checks_offset) {
        (Some(since), false) => writer.line(format!("return {};", since.present)),
        (since, true) => {
            if let Some(since) = since {
                writer.open(format!("if ({}) {{", since.missing));
                writer.line("return false;");
                writer.close("}");
                writer.blank();
            }
            writer.line(format!("return {offset} != {};", absent_offset(is_root)));
        }
        (None, false) => unreachable!("a field that may be missing has a check"),
    }
    writer.close("}");
}

/// The name of `has<Field>()`, which the checker keeps from the fields' own
fn presence_method_name(field: &Field) -> String {
    identifier(&format!("has_{}", field.name))
}

/// The checks before the read of a field that may be missing, which return
/// `missing` when the table doesn't hold it, as `presence` describes them,
/// and return the expression of its offset after them: `offset`, or a local
/// that a check read it into. A required field has none, and is read from
/// `offset` as before.
fn missing_checks(
    writer: &mut CodeWriter,
    presence: Presence,
    is_root: bool,
    offset: &str,
    missing: &str,
) -> String {
    if let Some(added) = presence.added {
        let since = since_condition(added, is_root);
        writer.open(format!("if ({}) {{", since.missing));
        writer.line(format!("return {missing};"));
        writer.close("}");
        writer.blank();
    }

    if !presence.checks_offset {
        return offset.to_owned();
    }

    writer.line(format!("var offset = {offset};"));
    writer.open(format!("if (offset == {}) {{", absent_offset(is_root)));
    writer.line(format!("return {missing};"));
    writer.close("}");
    writer.blank();

    "offset".to_owned()
}

/// What `rootOffset()` returns for an absent field, 0, and what
/// `fieldOffset()` returns for one of a nested table: the table's position
const fn absent_offset(is_root: bool) -> &'static str {
    if is_root { "0" } else { "position" }
}

/// The conditions on which a field that a later version or revision added
/// is missing from a table, and present
struct SinceCondition {
    missing: String,
    present: String,
}

/// The conditions of a field that `added`, in the reader of a message, at
/// the root, or of a nested table, whose offsets count from its position
fn since_condition(added: Added, is_root: bool) -> SinceCondition {
    let (first, end) = match added {
        Added::Version(since) => {
            let since = version_literal(since);
            return SinceCondition {
                missing: format!("version < {since}"),
                present: format!("version >= {since}"),
            };
        }
        Added::Revision { end } if is_root => ("reader.rootOffset(0)", end),
        Added::Revision { end } => ("reader.fieldOffset(position, 0) - position", end),
    };

    SinceCondition {
        missing: format!("{first} < {end}"),
        present: format!("{first} >= {end}"),
    }
}

/// A scalar's default as a Java literal of its getter's type: a `long`'s
/// with `L`, and a `uint64` above `Long.MAX_VALUE` in hexadecimal, as the
/// `long` of its bits, which the getter returns, and a `float`'s with `f`,
/// whose shortest digits Java reads as the same `float`
fn java_literal(value: ScalarValue, scalar: Scalar) -> String {
    match value {
        ScalarValue::Bool(value) => value.to_string(),
        ScalarValue::Integer(value) => match scalar {
            Scalar::Uint32 | Scalar::Int64 | Scalar::Uint64 => match i64::try_from(value) {
                Ok(value) => format!("{value}L"),
                Err(_) => format!("0x{value:x}L"),
            },
            _ => value.to_string(),
        },
        // A float32's default is the float32 nearest to the schema's, exactly,
        // and a float16's the float16, which a float holds exactly too
        #[allow(clippy::cast_possible_truncation)]
        ScalarValue::Float(value) if scalar != Scalar::Float64 => format!("{:?}f", value as f32),
        ScalarValue::Float(value) => format!("{value:?}"),
    }
}

/// A type that may be `null`, with `JSpecify`'s `@Nullable` where Java takes
/// a type's annotation: before an array's brackets, and before the simple
/// name of a qualified type, such as a nested `Fields` record
fn nullable(java_type: &str) -> String {
    if let Some(element) = java_type.strip_suffix("[]") {
        return format!("{element} @Nullable []");
    }

    let name_end = java_type.find('<').unwrap_or(java_type.len());
    match java_type[..name_end].rfind('.') {
        Some(dot) => format!("{}.@Nullable {}", &java_type[..dot], &java_type[dot + 1..]),
        None => format!("@Nullable {java_type}"),
    }
}

/// The JDK's buffer that views an array of scalars, of the signed type of
/// their size
const fn nio_buffer(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool | Scalar::Int8 | Scalar::Uint8 => "ByteBuffer",
        Scalar::Int16 | Scalar::Uint16 | Scalar::Float16 => "ShortBuffer",
        Scalar::Int32 | Scalar::Uint32 => "IntBuffer",
        Scalar::Int64 | Scalar::Uint64 => "LongBuffer",
        Scalar::Float32 => "FloatBuffer",
        Scalar::Float64 => "DoubleBuffer",
    }
}

/// The signed type of an unsigned scalar's size, or of a float16's, which a
/// view holds its elements in, with the same bits, as the runtime's view
/// getters do
const fn signed_type(scalar: Scalar) -> Option<&'static str> {
    match scalar {
        Scalar::Uint8 => Some("byte"),
        Scalar::Uint16 | Scalar::Float16 => Some("short"),
        Scalar::Uint32 => Some("int"),
        Scalar::Uint64 => Some("long"),
        _ => None,
    }
}

/// A schema's documentation as Javadoc's HTML, outside code spans: with
/// `&`, `<` and `>` as entities, and `@` too, so that it can't start a tag,
/// such as `@deprecated`, which would deprecate the class, or `{@link}`, but
/// means itself as it does in the schema
fn schema_docs(docs: &[String]) -> Vec<String> {
    let html = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('@', "&#64;")
    };
    docs.iter()
        .map(|line| escape_outside_code_spans(line, html))
        .collect()
}

/// Javadoc, with Markdown's code spans as `{@code ...}`
fn javadoc(docs: &[String]) -> Vec<String> {
    // Java reads `\u` as a Unicode escape even in comments
    let docs: Vec<String> = docs
        .iter()
        .map(|line| code_spans(&line.replace("\\u", "&#92;u")))
        .collect();
    doc_comment(&docs)
}

fn code_spans(line: &str) -> String {
    let mut converted = String::new();
    for (index, part) in line.split('`').enumerate() {
        if index % 2 == 1 {
            let _ = write!(converted, "{{@code {part}}}");
        } else {
            converted.push_str(part);
        }
    }
    converted
}

fn identifier(name: &str) -> String {
    let name = camel_case(name);
    if KEYWORDS.contains(&name.as_str()) || MEMBERS.contains(&name.as_str()) {
        format!("{name}_")
    } else {
        name
    }
}

/// `Float32` in `getFloat32()`, as the runtime names its getters and setters,
/// and `Uint8` for a bool, which a uint8 stores
fn method_name(scalar: Scalar) -> String {
    let name = scalar.stored().name();
    name[..1].to_ascii_uppercase() + &name[1..]
}

/// Unsigned values widen to the next signed type, as the runtime returns
/// them, except `uint64`, which is a `long` with its bits, and a float16 to a
/// `float`, which holds it exactly and which writers round to a float16
const fn scalar_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "boolean",
        Scalar::Int8 => "byte",
        Scalar::Uint8 | Scalar::Int16 => "short",
        Scalar::Uint16 | Scalar::Int32 => "int",
        Scalar::Uint32 | Scalar::Int64 | Scalar::Uint64 => "long",
        Scalar::Float16 | Scalar::Float32 => "float",
        Scalar::Float64 => "double",
    }
}

/// The box of a scalar's type, which a `Fields` record holds an optional
/// scalar in, so that `null` leaves it out
const fn boxed_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "Boolean",
        Scalar::Int8 => "Byte",
        Scalar::Uint8 | Scalar::Int16 => "Short",
        Scalar::Uint16 | Scalar::Int32 => "Integer",
        Scalar::Uint32 | Scalar::Int64 | Scalar::Uint64 => "Long",
        Scalar::Float16 | Scalar::Float32 => "Float",
        Scalar::Float64 => "Double",
    }
}

fn value_type(field_type: FieldType, schema: &Schema) -> String {
    match field_type {
        FieldType::StringVector => "StringVector".to_owned(),
        FieldType::Scalar(scalar) => scalar_type(scalar).to_owned(),
        FieldType::Array(scalar) => format!("{}[]", scalar_type(scalar)),
        FieldType::String => "String".to_owned(),
        FieldType::Struct(index) | FieldType::Table(index) => schema.definition(index).name.clone(),
        // The views that the generated code declares for the items' types
        FieldType::StructArray(index) => format!("{}Array", schema.definition(index).name),
        FieldType::Vector(index) => format!("{}Vector", schema.definition(index).name),
    }
}

fn input_type(field_type: FieldType, schema: &Schema) -> String {
    match field_type {
        FieldType::StringVector => "List<String>".to_owned(),
        FieldType::StructArray(index) => format!("{}[]", schema.definition(index).name),
        FieldType::Table(index) => format!("{}.Fields", schema.definition(index).name),
        FieldType::Vector(index) => format!("List<{}.Fields>", schema.definition(index).name),
        _ => value_type(field_type, schema),
    }
}

/// The `VarHandle` constant that reads a scalar, and the array type it views,
/// for those wider than a byte: a float16's bits are a short's
const fn var_handle(scalar: Scalar) -> Option<(&'static str, &'static str)> {
    match scalar {
        Scalar::Bool | Scalar::Int8 | Scalar::Uint8 => None,
        Scalar::Int16 | Scalar::Uint16 | Scalar::Float16 => Some(("INT16", "short[]")),
        Scalar::Int32 | Scalar::Uint32 => Some(("INT32", "int[]")),
        Scalar::Int64 | Scalar::Uint64 => Some(("INT64", "long[]")),
        Scalar::Float32 => Some(("FLOAT32", "float[]")),
        Scalar::Float64 => Some(("FLOAT64", "double[]")),
    }
}

fn offset_expression(base: &str, offset: usize) -> String {
    if offset == 0 {
        base.to_owned()
    } else {
        format!("{base} + {offset}")
    }
}

/// Writes the check that a struct read at `offset` ends within `length`
/// bytes, which throws a `DecodeException` as the runtime's reads do
fn struct_bounds_check(writer: &mut CodeWriter, length: &str) {
    writer.open(format!("if (offset < 0 || offset > {length} - SIZE) {{"));
    let error = call(
        "DecodeException.outOfRange",
        vec![text("offset"), text("SIZE"), text(length)],
    );
    writer.statement(&STYLE, "throw ", &error, ";");
    writer.close("}");
    writer.blank();
}

fn struct_read(scalar: Scalar, at: &str) -> String {
    match scalar {
        Scalar::Bool => format!("bytes[{at}] != 0"),
        Scalar::Int8 => format!("bytes[{at}]"),
        Scalar::Uint8 => format!("(short) Byte.toUnsignedInt(bytes[{at}])"),
        Scalar::Int16 => format!("(short) INT16.get(bytes, {at})"),
        Scalar::Uint16 => format!("Short.toUnsignedInt((short) INT16.get(bytes, {at}))"),
        Scalar::Int32 => format!("(int) INT32.get(bytes, {at})"),
        Scalar::Uint32 => format!("Integer.toUnsignedLong((int) INT32.get(bytes, {at}))"),
        Scalar::Int64 | Scalar::Uint64 => format!("(long) INT64.get(bytes, {at})"),
        Scalar::Float16 => format!("Float.float16ToFloat((short) INT16.get(bytes, {at}))"),
        Scalar::Float32 => format!("(float) FLOAT32.get(bytes, {at})"),
        Scalar::Float64 => format!("(double) FLOAT64.get(bytes, {at})"),
    }
}

/// Reads a scalar from a little-endian view, as the runtime's getters widen
/// it
fn view_read(scalar: Scalar, at: &str) -> String {
    match scalar {
        Scalar::Bool => format!("view.get({at}) != 0"),
        Scalar::Int8 => format!("view.get({at})"),
        Scalar::Uint8 => format!("(short) Byte.toUnsignedInt(view.get({at}))"),
        Scalar::Int16 => format!("view.getShort({at})"),
        Scalar::Uint16 => format!("Short.toUnsignedInt(view.getShort({at}))"),
        Scalar::Int32 => format!("view.getInt({at})"),
        Scalar::Uint32 => format!("Integer.toUnsignedLong(view.getInt({at}))"),
        Scalar::Int64 | Scalar::Uint64 => format!("view.getLong({at})"),
        Scalar::Float16 => format!("Float.float16ToFloat(view.getShort({at}))"),
        Scalar::Float32 => format!("view.getFloat({at})"),
        Scalar::Float64 => format!("view.getDouble({at})"),
    }
}

/// Writes a scalar, little-endian, a float16 rounded as the runtime's
/// `setFloat16()` rounds it
fn struct_write(scalar: Scalar, at: &str, field: &str) -> String {
    match scalar {
        Scalar::Bool => format!("bytes[{at}] = (byte) ({field} ? 1 : 0)"),
        Scalar::Int8 => format!("bytes[{at}] = {field}"),
        Scalar::Uint8 => format!("bytes[{at}] = (byte) {field}"),
        Scalar::Int16 => format!("INT16.set(bytes, {at}, {field})"),
        Scalar::Uint16 => format!("INT16.set(bytes, {at}, (short) {field})"),
        Scalar::Int32 => format!("INT32.set(bytes, {at}, {field})"),
        Scalar::Uint32 => format!("INT32.set(bytes, {at}, (int) {field})"),
        Scalar::Int64 | Scalar::Uint64 => format!("INT64.set(bytes, {at}, {field})"),
        Scalar::Float16 => format!("INT16.set(bytes, {at}, TableWriter.float16Bits({field}))"),
        Scalar::Float32 => format!("FLOAT32.set(bytes, {at}, {field})"),
        Scalar::Float64 => format!("FLOAT64.set(bytes, {at}, {field})"),
    }
}

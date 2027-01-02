//! Python for `tafla`. Messages and tables are classes that read
//! fields lazily from their bytes, written from `TypedDict`s of their fields,
//! and structs are frozen dataclasses packed with `struct`. Vectors and
//! arrays of structs are read through views of their items, and vectors of
//! strings through the runtime's `StringVector`, whose strings
//! `field_values()` and `fields()` read into a list. A table's leading
//! fields of fixed size, and a string after them, are written in one call,
//! from the runtime's `FixedFields`, as is a nested table of such fields and
//! then only arrays of numbers. The leading fields are read in one call by
//! `field_values()`, which reads every field's value into a tuple, nested
//! tables' included, and by `fields()`. A message of only such fields is
//! written and read without a writer or a reader. Messages, tables and
//! structs of scalars are also written from tuples of their values. An enum
//! is an `IntEnum` of the values that it names, and a field of it is an
//! `int`, as a field of its integer type is, which any integer reads as.
//!
//! A field that may be missing, optional or added `since` a version, is read
//! by its getter after checks that find whether the table holds it, and is
//! `None` otherwise, or a scalar's default, which `has_<field>()` tells
//! apart. A table with such a field, and one that holds such a table, has
//! none of the methods that read its fields at once, which would read them
//! without those checks.

use std::collections::HashSet;

use super::prose::{FORMAT_VERSION_DOC, article};
use super::writer::{CodeWriter, Expr, Style, call, text};
use super::{GeneratedFile, Options};
use crate::model::{
    Added, Definition, Enum, Field, FieldType, ItemBounds, Kind, Layout, OffsetType, Presence,
    Scalar, ScalarValue, Schema, VersionCheck,
};

/// The runtime's package, unless [`Options::runtime`] names another
const RUNTIME: &str = "tafla";

const STYLE: Style = Style {
    width: 88,
    indent: "    ",
    trailing_comma: true,
    hug_arguments: true,
    max_arguments_width: None,
};

/// Python keywords and soft keywords, which names get a `_` after
const KEYWORDS: [&str; 38] = [
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "case", "class",
    "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if",
    "import", "in", "is", "lambda", "match", "nonlocal", "not", "or", "pass", "raise", "return",
    "try", "type", "while", "with", "yield",
];

/// Names that a field's getter or attribute would shadow, which names get a
/// `_` after too: the classes' own methods, such as `fields()`, the
/// parameter of `serialize()` beside its keyword arguments, and the built-in
/// types that getters return, which their annotations find in the class
const MEMBERS: [&str; 18] = [
    "bool",
    "cls",
    "field_values",
    "fields",
    "float",
    "int",
    "list",
    "memoryview",
    "read",
    "read_array",
    "read_array_values",
    "read_values",
    "serialize",
    "serialize_array",
    "serialize_values",
    "str",
    "version_of",
    "write",
];

pub fn generate(
    schema: &Schema,
    stem: &str,
    header: &str,
    options: &Options,
) -> Vec<GeneratedFile> {
    let runtime = options.runtime.as_deref().unwrap_or(RUNTIME);
    // Keep custom runtimes on the public reader API. Passing a position
    // to a scalar getter costs an extra Python argument on the native path.
    let version_getter = if runtime == RUNTIME {
        "_version_slot()"
    } else {
        "version()"
    };

    let mut writer = CodeWriter::new(STYLE.indent);
    writer.line(format!("# {header}"));
    writer.blank();
    imports(&mut writer, schema, runtime);
    let missing = MissingFields::new(schema);

    for enumeration in &schema.enums {
        writer.blanks(2);
        int_enum(&mut writer, enumeration);
    }

    for (index, definition) in schema.definitions.iter().enumerate() {
        writer.blanks(2);
        match definition.kind {
            Kind::Message(layout) => {
                message(&mut writer, schema, &missing, index, layout, version_getter);
            }
            Kind::Table(_) => table(&mut writer, schema, &missing, index),
            Kind::Struct(_) => structure(&mut writer, schema, definition),
        }

        writer.blanks(2);
        if definition.is_struct() {
            fields_protocol(&mut writer, schema, definition);
        } else {
            fields_type(&mut writer, schema, definition);
            // The tuple of values that only field_values() reads
            if !missing.holds(index) {
                writer.blanks(2);
                values_type(&mut writer, schema, definition);
            }
        }

        if schema.is_item(index) {
            writer.blanks(2);
            if definition.is_struct() {
                struct_array_view(&mut writer, schema, definition);
            } else {
                vector_view(&mut writer, schema, &missing, index);
            }
        }
    }

    vec![GeneratedFile {
        path: format!("{stem}.py"),
        contents: writer.finish(),
    }]
}

#[allow(clippy::too_many_lines)]
fn imports(writer: &mut CodeWriter, schema: &Schema, runtime: &str) {
    let has = |predicate: fn(&Definition) -> bool| schema.definitions.iter().any(predicate);
    let has_message = has(|definition| matches!(definition.kind, Kind::Message(_)));
    let has_table = has(|definition| matches!(definition.kind, Kind::Message(_) | Kind::Table(_)));
    let has_nested = has(Definition::is_table);
    let has_struct = has(Definition::is_struct);
    let has_field = |predicate: fn(FieldType) -> bool| {
        schema
            .definitions
            .iter()
            .flat_map(|definition| &definition.fields)
            .any(|field| predicate(field.field_type))
    };
    let has_array = has_field(|field_type| matches!(field_type, FieldType::Array(_)));
    // Arrays of integers and floats, which their writers take as buffers too
    let has_typed_array = has_field(
        |field_type| matches!(field_type, FieldType::Array(scalar) if scalar != Scalar::Bool),
    );
    // Vectors and arrays of structs have views, which iterate their items
    let has_view = has_field(|field_type| {
        matches!(field_type, FieldType::Vector(_) | FieldType::StructArray(_))
    });
    // Vectors of strings are read through the runtime's view, and written
    // from a sequence of strings
    let has_string_vector = has_field(|field_type| field_type == FieldType::StringVector);
    let has_sequence = has_struct || has_view || has_string_vector;
    // A TypedDict's optional fields are NotRequired
    let has_optional = schema
        .definitions
        .iter()
        .flat_map(|definition| &definition.fields)
        .any(|field| field.optional);
    let checks_version = has(|definition| {
        definition
            .layout()
            .is_some_and(|layout| layout.version_check().is_some())
    });

    let mut abc = Vec::new();
    if has_message || has_typed_array || has_struct {
        abc.push("Buffer");
    }
    if has_array {
        abc.push("Iterable");
    }
    if has_view {
        abc.push("Iterator");
    }
    if has_sequence {
        abc.push("Sequence");
    }

    let mut typing = Vec::new();
    if has_struct {
        typing.push("ClassVar");
    }
    if has_message || has_nested {
        typing.push("Final");
    }
    if has_struct {
        typing.push("Literal");
    }
    if has_optional {
        typing.push("NotRequired");
    }
    if has_struct {
        typing.push("Protocol");
        typing.push("Self");
    }
    if has_table {
        typing.push("TypedDict");
    }
    if has_message {
        typing.push("Unpack");
    }

    let mut runtime_names = Vec::new();
    if checks_version || has_struct {
        runtime_names.push("DecodeError");
    }
    // By a name that no declaration takes, since declarations start with a
    // letter: the `TypedDict` of a table named `Fixed` is `FixedFields` too
    if (0..schema.definitions.len()).any(|index| described_fields(schema, index) > 0) {
        runtime_names.push("FixedFields as _FixedFields");
    }
    if has_string_vector {
        runtime_names.push("StringVector");
    }
    if has_message || (0..schema.definitions.len()).any(|index| schema.changes_offsets(index)) {
        runtime_names.push("TableLayout");
    }
    if has_table {
        runtime_names.push("TableReader");
        runtime_names.push("TableWriter");
    }
    // Which rounds the float16s of structs to the bits that they pack
    if has(|definition| {
        definition.is_struct()
            && definition
                .fields
                .iter()
                .any(|field| field.field_type == FieldType::Scalar(Scalar::Float16))
    }) {
        runtime_names.push("float16_bits");
    }

    let standard: Vec<(&str, Vec<&str>)> = vec![
        ("collections.abc", abc),
        (
            "dataclasses",
            if has_struct {
                vec!["dataclass"]
            } else {
                vec![]
            },
        ),
        (
            "struct",
            if has_struct {
                vec!["Struct", "error"]
            } else {
                vec![]
            },
        ),
        ("typing", typing),
    ];
    // Structs' protocols declare their fields with `builtins.property`, by
    // a name that no field takes, since fields start with a letter. A field
    // named `property` or `builtins` would otherwise hide the decorator from
    // the fields after it in the class.
    if has_struct {
        writer.line("import builtins as _builtins");
    }
    // Enums name `enum.IntEnum` through its module, which no declaration can
    // be named after, rather than import a name that one could take
    if !schema.enums.is_empty() {
        writer.line("import enum");
    }
    for (module, names) in standard {
        if !names.is_empty() {
            from_import(writer, module, &names);
        }
    }
    // A schema without definitions imports nothing
    if !runtime_names.is_empty() {
        writer.blank();
        from_import(writer, runtime, &runtime_names);
    }
}

fn from_import(writer: &mut CodeWriter, module: &str, names: &[&str]) {
    let statement = format!("from {module} import {}", names.join(", "));
    if statement.len() <= STYLE.width {
        writer.line(statement);
        return;
    }

    writer.open(format!("from {module} import ("));
    for name in names {
        writer.line(format!("{name},"));
    }
    writer.close(")");
}

/// An enum: an `IntEnum` of the values that the schema names, by their names
/// in `UPPER_SNAKE_CASE`, which no keyword and no member of `IntEnum` is
/// written in, so none needs escaping. Each value's documentation follows it,
/// as an attribute's docstring does.
///
/// Fields of the enum stay `int`s: a member is an `int`, so the writers take
/// it as it is, and a reader returns the integer that it read, which equals
/// its member if the enum names it. Looking the member up, as `Level(value)`,
/// would cost every read a call, and raise `ValueError` for an integer that
/// the enum doesn't name.
fn int_enum(writer: &mut CodeWriter, enumeration: &Enum) {
    writer.open(format!("class {}(enum.IntEnum):", enumeration.name));
    docstring(writer, &enumeration.docs);
    writer.blank();

    for value in &enumeration.values {
        writer.line(format!(
            "{} = {}",
            value.name.to_ascii_uppercase(),
            value.value
        ));
        docstring(writer, &value.docs);
    }
    writer.dedent();
}

fn message(
    writer: &mut CodeWriter,
    schema: &Schema,
    missing: &MissingFields,
    index: usize,
    layout: Layout,
    version_getter: &str,
) {
    let definition = schema.definition(index);
    let name = &definition.name;

    writer.open(format!("class {name}:"));
    docstring(writer, &definition.docs);
    writer.blank();
    // A message holds the version that it read for the getters of the
    // fields that later versions added
    let holds_version = definition.holds_version();
    if holds_version {
        writer.line("__slots__ = (\"_reader\", \"_version\")");
    } else {
        writer.line("__slots__ = (\"_reader\",)");
    }
    writer.blank();

    if let Some(version) = layout.version {
        writer.line(format!("FORMAT_VERSION: Final = {version}"));
        docstring(writer, &[FORMAT_VERSION_DOC.to_owned()]);
        writer.blank();
    }
    if let Some(since) = layout.since {
        writer.line(format!("FIRST_VERSION: Final = {since}"));
        docstring(
            writer,
            &[
                "The first version of the format that the constructor reads. The getters of"
                    .to_owned(),
                "the fields that later versions added return `None`, or a scalar's default,"
                    .to_owned(),
                "for the tables of earlier versions".to_owned(),
            ],
        );
        writer.blank();
    }
    writer.statement(&STYLE, "_LAYOUT: Final = ", &layout_expression(layout), "");
    let fixed = fixed_fields(schema, index);
    if fixed > 0 {
        let description = fixed_description(schema, definition, fixed, Some("_LAYOUT"));
        writer.statement(&STYLE, "_FIXED_FIELDS: Final = ", &description, "");
    }
    writer.blank();

    constructor(writer, layout, holds_version, version_getter);
    writer.blank();

    if layout.version.is_some() {
        version_of(writer, version_getter);
        writer.blank();
    }

    serialize(writer, schema, definition, fixed);
    if has_serialize_values(schema, missing, index) {
        writer.blank();
        serialize_values(writer, schema, index);
    }

    getters(writer, schema, definition, true);
    if has_fields(schema, missing, index) {
        field_reader(writer, schema, missing, index, true, Form::Fields);
    }
    if !missing.holds(index) {
        field_reader(writer, schema, missing, index, true, Form::Values);
        if fixed > 0 && fixed == definition.fields.len() {
            read_values(writer, schema, definition, layout);
        } else {
            read_values_by_reader(writer, schema, index, layout, version_getter);
        }
    }
    writer.dedent();
}

/// A message's constructor keeps the version for fields added later.
fn constructor(writer: &mut CodeWriter, layout: Layout, holds_version: bool, version_getter: &str) {
    writer.open("def __init__(self, data: Buffer) -> None:");
    if layout.reads_all_versions() {
        docstring(
            writer,
            &[
                "Raises `TypeError` if `data` isn't C-contiguous, and `DecodeError` if".to_owned(),
                "the header doesn't fit in it.".to_owned(),
            ],
        );
    } else if layout.since.is_some() {
        docstring(
            writer,
            &[
                "Raises `TypeError` if `data` isn't C-contiguous, and `DecodeError` if".to_owned(),
                "it's in a format version before `FIRST_VERSION` or after".to_owned(),
                "`FORMAT_VERSION`.".to_owned(),
            ],
        );
    } else if layout.version.is_some() {
        docstring(
            writer,
            &[
                "Raises `TypeError` if `data` isn't C-contiguous, and `DecodeError` if".to_owned(),
                "it's in another format version.".to_owned(),
            ],
        );
    } else {
        docstring(
            writer,
            &["Raises `TypeError` if `data` isn't C-contiguous.".to_owned()],
        );
    }
    writer.line(format!("self._reader = {}", table_reader(layout, "self")));
    if layout.version.is_some() {
        writer.blank();
        version_check(
            writer,
            layout,
            &format!("self._reader.{version_getter}"),
            "self",
            holds_version,
        );
    }
    writer.dedent();
}

/// Both the constructor and `read_values()` must read the header, even
/// when all its versions are supported.
fn version_check(
    writer: &mut CodeWriter,
    layout: Layout,
    read: &str,
    owner: &str,
    holds_version: bool,
) {
    let Some(check) = layout.version_check() else {
        if holds_version {
            writer.line(format!("self._version = {read}"));
        } else {
            writer.line(read);
        }
        return;
    };

    writer.line(format!("version = {read}"));
    let condition = match check {
        VersionCheck::Exact => format!("version != {owner}.FORMAT_VERSION"),
        VersionCheck::AtLeast => format!("version < {owner}.FIRST_VERSION"),
        VersionCheck::AtMost => format!("version > {owner}.FORMAT_VERSION"),
        VersionCheck::Between => {
            format!("not {owner}.FIRST_VERSION <= version <= {owner}.FORMAT_VERSION")
        }
    };
    writer.open(format!("if {condition}:"));
    let error = if layout.since.is_some() {
        call(
            "DecodeError.version_outside_range",
            vec![
                text("version=version"),
                text(format!("first={owner}.FIRST_VERSION")),
                text(format!("last={owner}.FORMAT_VERSION")),
            ],
        )
    } else {
        call(
            "DecodeError.unsupported_version",
            vec![
                text("version=version"),
                text(format!("supported={owner}.FORMAT_VERSION")),
            ],
        )
    };
    writer.statement(&STYLE, "raise ", &error, "");
    writer.dedent();
    if holds_version {
        writer.line("self._version = version");
    }
}

/// The `read_values()` of a message with other fields than fixed ones, which
/// reads them as `field_values()` does, from a `TableReader` of its own,
/// without an instance of the message, and checks its version as the
/// constructor does
fn read_values_by_reader(
    writer: &mut CodeWriter,
    schema: &Schema,
    index: usize,
    layout: Layout,
    version_getter: &str,
) {
    let definition = schema.definition(index);
    let name = &definition.name;
    let fixed = fixed_fields(schema, index);
    let mut reads = Reads::new(schema, Form::Values);
    let mut elements = reads.unpacked(definition, fixed, "values", &mut 0);
    let rest = reads.read(definition, fixed, None);
    elements.extend(rest);

    writer.blank();
    writer.line("@classmethod");
    let parameters = ["cls", "data: Buffer"].map(str::to_owned);
    def_line(
        writer,
        "read_values",
        &parameters,
        &values_alias(definition),
    );
    writer.indent();
    let docs = vec![
        "Reads every field's value from `data` as `field_values()` reads them,".to_owned(),
        format!("without creating {}.", article(name)),
        String::new(),
        "Raises `TypeError` if `data` isn't C-contiguous, and `DecodeError` for".to_owned(),
        decode_error_docs(layout).to_owned(),
    ];
    docstring(writer, &docs);
    writer.line(format!("reader = {}", table_reader(layout, "cls")));
    if layout.version.is_some() {
        version_check(
            writer,
            layout,
            &format!("reader.{version_getter}"),
            "cls",
            false,
        );
    }
    if fixed > 0 {
        writer.line("values = reader.get_fields(0, cls._FIXED_FIELDS)");
        writer.open("if values is None:");
        writer.line("return cls(data).field_values()");
        writer.dedent();
        writer.blank();
    }
    return_reads(writer, &reads, &elements, Form::Values, false);
    writer.dedent();
}

/// The end of the docstring of a message's `read_values()`: the bytes that
/// it raises `DecodeError` for, which its constructor would raise for too
fn decode_error_docs(layout: Layout) -> &'static str {
    if layout.version_check().is_none() {
        "bytes that the getters can't read."
    } else if layout.since.is_some() {
        "bytes that the getters can't read or of a version that it doesn't read."
    } else {
        "bytes that the getters can't read or of another format version."
    }
}

/// A message of only fixed fields' `read_values()`, which reads their values
/// as `field_values()` reads them, in one call and without an instance of
/// the message, or through an instance's getters when the message's offsets
/// aren't the ones that its writer writes, or its version isn't the
/// message's, which the instance raises for, or reads when it's an earlier
/// one of the versions that the message reads
fn read_values(writer: &mut CodeWriter, schema: &Schema, definition: &Definition, layout: Layout) {
    writer.blank();
    writer.line("@classmethod");
    let alias = values_alias(definition);
    let parameters = ["cls", "data: Buffer"].map(str::to_owned);
    def_line(writer, "read_values", &parameters, &alias);
    writer.indent();
    let docs = vec![
        "Reads every field's value from `data` at once, as `field_values()`".to_owned(),
        format!(
            "reads them, without creating {}.",
            article(&definition.name)
        ),
        String::new(),
        "Raises `TypeError` if `data` isn't C-contiguous, and `DecodeError` for".to_owned(),
        decode_error_docs(layout).to_owned(),
    ];
    docstring(writer, &docs);
    let mut arguments = vec![text("data"), text("cls._FIXED_FIELDS")];
    // The fixed fields start after the entire header. If every version is
    // supported, a successful unpack already proves that the slot fits.
    if layout.version_check().is_some() {
        arguments.push(text("cls.FORMAT_VERSION"));
    }
    writer.statement(
        &STYLE,
        "values = ",
        &call("TableReader.read_fields", arguments),
        "",
    );
    writer.open("if values is None:");
    writer.line("return cls(data).field_values()");
    writer.dedent();
    writer.blank();
    return_converted(writer, schema, definition, "return ", "values");
    writer.dedent();
}

/// A message's `serialize()`, which writes it from its fields, the first
/// `fixed` of them with its `FixedFields`
fn serialize(writer: &mut CodeWriter, schema: &Schema, definition: &Definition, fixed: usize) {
    let name = &definition.name;
    // A message of only fixed fields is written whole in one call, into
    // bytes of its own
    let whole = fixed > 0 && fixed == definition.fields.len();

    writer.line("@classmethod");
    writer.statement(
        &STYLE,
        "def ",
        &call(
            "serialize",
            vec![text("cls"), text(format!("**fields: Unpack[{name}Fields]"))],
        ),
        if whole {
            " -> bytes:"
        } else {
            " -> memoryview:"
        },
    );
    writer.indent();
    if whole {
        docstring(
            writer,
            &[format!(
                "Writes {} with every field, in one call, into bytes of its own",
                article(name)
            )],
        );
        let arguments = fixed_arguments(schema, definition, fixed, "cls");
        let write = call("TableWriter.write_fields", arguments);
        writer.statement(&STYLE, "return ", &write, "");
        writer.dedent();
        return;
    }
    docstring(
        writer,
        &[format!("Writes {} with every field", article(name))],
    );
    let arguments = vec![
        text(definition.fields.len().to_string()),
        text("cls._LAYOUT"),
    ];
    writer.statement(&STYLE, "writer = ", &call("TableWriter", arguments), "");
    if fixed > 0 {
        set_fixed_fields(
            writer,
            schema,
            definition,
            fixed,
            "writer.set_fields",
            "cls",
        );
    }
    writes(writer, schema, definition, fixed);
    writer.blank();
    writer.line("return writer.bytes()");
    writer.dedent();
}

/// A versioned message's `version_of()`, which reads the version in a header
/// without checking it, so that an application can choose the reader of that
/// version before it constructs one
fn version_of(writer: &mut CodeWriter, version_getter: &str) {
    writer.line("@classmethod");
    writer.open("def version_of(cls, data: Buffer) -> int:");
    docstring(
        writer,
        &[
            "Returns the format version in the header of `data`, without checking".to_owned(),
            "it, so that an application can choose the reader of that version.".to_owned(),
            "Raises `TypeError` if `data` isn't C-contiguous, and `DecodeError` if".to_owned(),
            "the header doesn't fit in it.".to_owned(),
        ],
    );
    writer.line(format!(
        "return TableReader(data, cls._LAYOUT).{version_getter}"
    ));
    writer.dedent();
}

fn table(writer: &mut CodeWriter, schema: &Schema, missing: &MissingFields, index: usize) {
    let definition = schema.definition(index);
    let name = &definition.name;

    writer.open(format!("class {name}:"));
    if !definition.docs.is_empty() {
        docstring(writer, &definition.docs);
        writer.blank();
    }
    writer.line("__slots__ = (\"_position\", \"_reader\")");
    writer.blank();

    let alignment = schema.table_alignment(index);
    writer.line(format!("ALIGNMENT: Final = {alignment}"));
    docstring(
        writer,
        &[
            format!(
                "The alignment that a parent pads {} to: the largest",
                article(name)
            ),
            "alignment of its arrays and nested tables, or 1".to_owned(),
        ],
    );
    writer.blank();

    let changes_offsets = schema.changes_offsets(index);
    if changes_offsets {
        let layout = Layout::nested(definition.offset_type());
        writer.statement(&STYLE, "_LAYOUT: Final = ", &layout_expression(layout), "");
        writer.blank();
    }
    let described = described_fields(schema, index);
    if described > 0 {
        let layout = changes_offsets.then_some("_LAYOUT");
        let description = fixed_description(schema, definition, described, layout);
        writer.statement(&STYLE, "_FIXED_FIELDS: Final = ", &description, "");
        writer.blank();
    }

    writer.open("def __init__(self, reader: TableReader, position: int) -> None:");
    docstring(
        writer,
        &["Reads the table at `position`, as its parent's getter finds it".to_owned()],
    );
    writer.line("self._reader = reader");
    writer.line("self._position = position");
    writer.dedent();
    writer.blank();

    writer.line("@staticmethod");
    writer.open(format!(
        "def write(writer: TableWriter, fields: {name}Fields) -> None:"
    ));
    docstring(
        writer,
        &[
            format!(
                "Writes {} where its parent's writer is, after the",
                article(name)
            ),
            "field or vector that holds it".to_owned(),
        ],
    );
    table_write(writer, schema, index, described);
    writer.dedent();

    getters(writer, schema, definition, false);
    if has_fields(schema, missing, index) {
        field_reader(writer, schema, missing, index, false, Form::Fields);
    }
    if !missing.holds(index) {
        field_reader(writer, schema, missing, index, false, Form::Values);
    }
    writer.dedent();
}

/// The body of a table's `write()`, which writes its fields where its
/// parent's writer is, the `described` first of them with its `FixedFields`
fn table_write(writer: &mut CodeWriter, schema: &Schema, index: usize, described: usize) {
    let definition = schema.definition(index);
    let name = &definition.name;
    let changes_offsets = schema.changes_offsets(index);

    // A table whose fields its `FixedFields` describes whole is written
    // whole, without the calls that start and end it. One of another offset
    // type than a parent's is written by the call that takes its offset
    // type from the layout of its `FixedFields`, and checks its length
    // against it.
    if described == definition.fields.len() {
        let method = match (is_array_table(schema, index), changes_offsets) {
            (true, false) => "writer.write_array_table",
            (true, true) => "writer.write_array_table_with_offset_type",
            (false, false) => "writer.write_table",
            (false, true) => "writer.write_table_with_offset_type",
        };
        set_fixed_fields(writer, schema, definition, described, method, name);
    } else {
        // The leading fields of a table of another offset type than a
        // parent's are still packed in one call, between the calls that
        // take and restore the offset type around its other fields'
        // setters, which a table of its parent's offset type has too
        let fields = definition.fields.len();
        if changes_offsets {
            let offset_type = format!("\"{}\"", definition.offset_type().name());
            let start = call(
                "writer.start_table_with_offset_type",
                vec![text(fields.to_string()), text(offset_type)],
            );
            writer.statement(&STYLE, "parent = ", &start, "");
        } else {
            writer.line(format!("parent = writer.start_table({fields})"));
        }
        if described > 0 {
            set_fixed_fields(
                writer,
                schema,
                definition,
                described,
                "writer.set_fields",
                name,
            );
        }
        writes(writer, schema, definition, described);
        writer.line(if changes_offsets {
            "writer.end_table_with_offset_type(parent)"
        } else {
            "writer.end_table(parent)"
        });
    }
}

/// Raises, in the handler of the `error` that a `Struct`'s `iter_unpack()`
/// raises for `data` that isn't a whole number of structs, the `DecodeError`
/// of a read of the last struct, which the bytes end within
fn raise_partial_struct(writer: &mut CodeWriter) {
    writer.line("length = memoryview(data).nbytes");
    let error = call(
        "DecodeError.out_of_range",
        vec![
            text("length - length % cls.SIZE"),
            text("cls.SIZE"),
            text("length"),
        ],
    );
    writer.statement(&STYLE, "raise ", &error, " from cause");
}

#[allow(clippy::too_many_lines)]
fn structure(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    let name = &definition.name;
    let scalars = schema.struct_scalars(definition);
    let format: String = scalars.iter().copied().map(struct_code).collect();
    // Packed through a Struct of their own, from their bits
    let has_float16 = scalars.contains(&Scalar::Float16);
    let packing = packing_struct(has_float16);
    // The struct's values as its Struct unpacks them, a struct within it as
    // a struct of its own
    let construction = construction(schema, definition, "cls", &mut 0);
    // The runtime builds the error, which formats an offset of any size
    let does_not_fit = call(
        "DecodeError.out_of_range",
        vec![
            text("offset"),
            text("cls.SIZE"),
            text("memoryview(data).nbytes"),
        ],
    );
    let values_do_not_fit = call(
        "ValueError",
        vec![text(format!("\"{name}'s values don't fit its fields\""))],
    );
    let not_contiguous = call(
        "TypeError",
        vec![text(format!(
            "\"{name} can't read a buffer that isn't C-contiguous\""
        ))],
    );

    writer.line("@dataclass(frozen=True, slots=True, init=False)");
    writer.open(format!("class {name}:"));
    docstring(writer, &definition.docs);
    writer.blank();
    writer.line(format!(
        "SIZE: ClassVar[int] = {}",
        definition.struct_layout().size
    ));
    docstring(writer, &[format!("The byte length of {}", article(name))]);
    let alignment = definition.struct_layout().alignment;
    writer.line(format!(
        "ALIGNMENT: ClassVar[Literal[{alignment}]] = {alignment}"
    ));
    docstring(
        writer,
        &[format!(
            "The alignment of an array of {}: its largest scalar's size",
            article(name)
        )],
    );
    writer.line(format!("_STRUCT: ClassVar[Struct] = Struct(\"<{format}\")"));
    if has_float16 {
        // Struct's `e` raises OverflowError for a float from 65,520, rather
        // than rounding it to infinity, and keeps the top bits of a NaN's
        // payload, so float16s are packed from their bits, which
        // float16_bits() rounds, and unpacked by `e`, which widens them
        // exactly
        let packing: String = scalars
            .iter()
            .map(|&scalar| {
                if scalar == Scalar::Float16 {
                    'H'
                } else {
                    struct_code(scalar)
                }
            })
            .collect();
        writer.line(format!(
            "_PACKING: ClassVar[Struct] = Struct(\"<{packing}\")"
        ));
        docstring(
            writer,
            &[
                "Packs the float16s' bits, which `float16_bits()` rounds them to, as".to_owned(),
                "`TableWriter.set_float16()` does".to_owned(),
            ],
        );
    }
    writer.blank();
    for field in &definition.fields {
        writer.line(format!(
            "{}: {}",
            identifier(&field.name),
            value_type(field.field_type, schema)
        ));
        docstring(writer, &field.docs);
    }
    writer.blank();

    initializer(writer, schema, definition);
    writer.blank();

    writer.line("@classmethod");
    writer.open("def read(cls, data: Buffer, offset: int = 0) -> Self:");
    docstring(
        writer,
        &[
            format!("Reads {} at `offset` in `data`.", article(name)),
            String::new(),
            "Raises `DecodeError` if `offset` is negative or `data` ends before it,".to_owned(),
            "and `TypeError` if `data` isn't C-contiguous.".to_owned(),
        ],
    );
    // unpack_from() counts a negative offset from the end of the data, raises
    // OverflowError for one beyond a C ssize_t, and BufferError for data that
    // isn't C-contiguous
    writer.open("if offset < 0:");
    writer.statement(&STYLE, "raise ", &does_not_fit, "");
    writer.dedent();
    writer.blank();
    writer.open("try:");
    writer.line("values = cls._STRUCT.unpack_from(data, offset)");
    writer.dedent();
    writer.open("except (error, OverflowError) as cause:");
    writer.statement(&STYLE, "raise ", &does_not_fit, " from cause");
    writer.dedent();
    writer.open("except BufferError as cause:");
    writer.statement(&STYLE, "raise ", &not_contiguous, " from cause");
    writer.dedent();
    writer.blank();
    writer.statement(&STYLE, "return ", &construction, "");
    writer.dedent();
    writer.blank();

    writer.line("@classmethod");
    writer.open("def read_array(cls, data: Buffer) -> list[Self]:");
    docstring(
        writer,
        &[
            format!("Reads the `{name}`s one after another in `data`."),
            String::new(),
            "Raises `DecodeError` if `data` isn't a whole number of them, and".to_owned(),
            "`TypeError` if it isn't C-contiguous.".to_owned(),
        ],
    );
    writer.open("try:");
    // As Ruff breaks it: on one line, or the brackets' contents on a line of
    // their own, or the construction and the loop on lines of their own
    let element = format!(
        "{} for values in cls._STRUCT.iter_unpack(data)",
        construction.flat()
    );
    let comprehension = format!("return [{element}]");
    if writer.fits(&STYLE, &comprehension) {
        writer.line(comprehension);
    } else {
        writer.open("return [");
        if writer.fits(&STYLE, &element) {
            writer.line(element);
        } else {
            writer.statement(&STYLE, "", &construction, "");
            writer.line("for values in cls._STRUCT.iter_unpack(data)");
        }
        writer.close("]");
    }
    writer.dedent();
    writer.open("except error as cause:");
    raise_partial_struct(writer);
    writer.dedent();
    writer.open("except BufferError as cause:");
    writer.statement(&STYLE, "raise ", &not_contiguous, " from cause");
    writer.dedent();
    writer.dedent();
    writer.blank();

    writer.open("def serialize(self) -> bytes:");
    docstring(
        writer,
        &[
            format!("Returns the bytes of {}.", article(name)),
            String::new(),
            "Raises `ValueError` if a field's value doesn't fit its type.".to_owned(),
        ],
    );
    let mut fields = Vec::new();
    push_values(schema, definition, "self", &mut fields);
    // struct raises its error for an integer out of range and OverflowError
    // for a float too large, neither of which is the runtime's ValueError
    writer.open("try:");
    writer.statement(
        &STYLE,
        "return ",
        &call(format!("self.{packing}.pack"), fields),
        "",
    );
    writer.dedent();
    writer.open("except (error, OverflowError) as cause:");
    writer.statement(&STYLE, "raise ", &values_do_not_fit, " from cause");
    writer.dedent();
    writer.dedent();
    writer.blank();

    writer.line("@classmethod");
    writer.statement(
        &STYLE,
        "def ",
        &call(
            "serialize_array",
            vec![text("cls"), text(format!("items: Sequence[{name}Fields]"))],
        ),
        " -> bytearray:",
    );
    writer.indent();
    docstring(
        writer,
        &[
            format!("Returns the bytes of `{name}`s, or of any other objects of their"),
            "fields, one after another, as an array of them holds them.".to_owned(),
            String::new(),
            "Raises `ValueError` if a field's value doesn't fit its type.".to_owned(),
        ],
    );
    // The size and the method in locals, rather than looked up on the class
    // for each struct, which took 13% longer
    writer.line("size = cls.SIZE");
    writer.line(format!("pack_into = cls.{packing}.pack_into"));
    writer.line("data = bytearray(len(items) * size)");
    let mut arguments = vec![text("data"), text("index * size")];
    push_values(schema, definition, "item", &mut arguments);
    writer.open("try:");
    writer.open("for index, item in enumerate(items):");
    writer.statement(&STYLE, "", &call("pack_into", arguments), "");
    writer.dedent();
    writer.dedent();
    writer.open("except (error, OverflowError) as cause:");
    writer.statement(&STYLE, "raise ", &values_do_not_fit, " from cause");
    writer.dedent();
    writer.blank();
    writer.line("return data");
    writer.dedent();
    if has_struct_values(definition) {
        struct_values(writer, schema, definition, has_float16);
    }
    writer.dedent();

    writer.blanks(2);
    slot_setters(writer, definition);
}

/// A struct's `__init__()`, which sets each field's slot through the setter
/// that `slot_setters()` binds after the class. A frozen dataclass's own
/// `__init__()` sets each through `object.__setattr__()`, around the class's
/// `__setattr__()`, which raises: creating 100 `Triple`s took 24.1 µs that
/// way and 15.6 µs this way, and writing and reading an array of them 25%
/// and 23% less. The class stays a frozen dataclass of the same fields.
fn initializer(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    let name = &definition.name;
    let fields: Vec<String> = definition
        .fields
        .iter()
        .map(|field| identifier(&field.name))
        .collect();
    // Fields are snake_case, so none takes `_self`, which the instance is
    // named when a field takes `self`, as in a dataclass's own __init__()
    let instance = if fields.iter().any(|field| field == "self") {
        "_self"
    } else {
        "self"
    };

    let mut parameters = vec![text(instance)];
    for (field, identifier) in definition.fields.iter().zip(&fields) {
        let value_type = value_type(field.field_type, schema);
        parameters.push(text(format!("{identifier}: {value_type}")));
    }
    writer.statement(&STYLE, "def ", &call("__init__", parameters), " -> None:");
    writer.indent();
    docstring(
        writer,
        &["Sets each slot directly, not through `object.__setattr__()`".to_owned()],
    );
    for field in &fields {
        let setter = call(
            slot_setter(name, field),
            vec![text(instance), text(field.as_str())],
        );
        writer.statement(&STYLE, "", &setter, "");
    }
    writer.dedent();
}

/// Binds the `__set__()` of each slot's member descriptor, which `__init__()`
/// calls, to a module-level name after the class, since a dataclass with
/// slots replaces the class that its body defines
fn slot_setters(writer: &mut CodeWriter, definition: &Definition) {
    let name = &definition.name;
    for field in &definition.fields {
        let field = identifier(&field.name);
        let setter = slot_setter(name, &field);
        let line = format!("{setter} = {name}.__dict__[\"{field}\"].__set__");
        if writer.fits(&STYLE, &line) {
            writer.line(line);
        } else {
            // As Ruff breaks it, at the subscript
            writer.open(format!("{setter} = {name}.__dict__["));
            writer.line(format!("\"{field}\""));
            writer.close("].__set__");
        }
    }
}

/// The module-level name of the setter of `field`'s slot in the struct
/// `name`, which nothing else in the module takes: declarations are
/// `PascalCase` without `_`, so `_<name>_` starts no other struct's setters,
/// and fields are `snake_case`, and imports don't start with `_`
fn slot_setter(name: &str, field: &str) -> String {
    format!("_{name}_{field}")
}

/// The view of a vector of a table, which reads each item when it's asked
/// for, from the item's end and the end of the item before it, and every
/// item's fields at once, when the table has `fields()`
fn vector_view(writer: &mut CodeWriter, schema: &Schema, missing: &MissingFields, index: usize) {
    let definition = schema.definition(index);
    let table = &definition.name;

    writer.open(format!("class {table}Vector:"));
    docstring(
        writer,
        &[
            format!("A vector of `{table}`s, which reads each item when it's asked for, so"),
            "an item whose bytes are corrupt raises `DecodeError` when it's read, rather"
                .to_owned(),
            "than when its parent's getter returns the vector".to_owned(),
        ],
    );
    writer.blank();
    writer.line("__slots__ = (\"_length\", \"_position\", \"_reader\")");
    writer.blank();

    writer.open("def __init__(self, reader: TableReader, position: int) -> None:");
    docstring(
        writer,
        &[
            "Views the vector at `position`, as its parent's getter finds it.".to_owned(),
            String::new(),
            "Raises `DecodeError` if the vector's count or the ends of its items lie".to_owned(),
            "outside the bytes.".to_owned(),
        ],
    );
    writer.line("self._reader = reader");
    writer.line("self._position = position");
    writer.line("self._length = reader.get_vector_length(position)");
    writer.dedent();
    writer.blank();

    view_length(writer);

    let readable = !missing.holds(index);
    let fixed = readable && is_fixed(schema, index);
    vector_items(writer, definition, schema.item_bounds(index), fixed);

    if readable {
        vector_readers(writer, schema, index, fixed);
    }
    writer.dedent();
}

/// Random and sequential reads. Only a table shared between vectors with
/// different bounds needs to inspect the parent's offsets. An item of
/// another offset type than its vector's is read by a reader of its own
/// bytes, which end where the item does, as the format bounds it, so each
/// such item costs a view of its bytes and a reader. The runtime's calls
/// that read every item of fixed size at once, `get_vector_fields()` and
/// `iter_vector_fields()`, bound each item themselves, without either.
fn vector_items(writer: &mut CodeWriter, definition: &Definition, bounds: ItemBounds, fixed: bool) {
    let table = &definition.name;
    writer.open(format!("def __getitem__(self, index: int) -> {table}:"));
    docstring(
        writer,
        &[
            "Reads item `index`, without reading the others, counting from the end if".to_owned(),
            "it's negative.".to_owned(),
            String::new(),
            "Raises `IndexError` if the vector has no item `index`, and".to_owned(),
            "`DecodeError` if the item lies outside the bytes.".to_owned(),
        ],
    );
    writer.open("if index < 0:");
    writer.line("index += self._length");
    writer.dedent();
    // The count that the constructor checked, rather than reading it again
    let size = definition.offset_type().size();
    let arguments = vec![text("self._position"), text("self._length"), text("index")];
    if bounds == ItemBounds::ByOffsetType {
        writer.open(format!("if self._reader.offset_size() != {size}:"));
    }
    if bounds != ItemBounds::InPlace {
        let item = call("self._reader.get_vector_item", arguments.clone());
        writer.statement(&STYLE, "data = ", &item, "");
        writer.line(format!(
            "return {table}(TableReader(data, {table}._LAYOUT), 0)"
        ));
    }
    if bounds == ItemBounds::ByOffsetType {
        writer.dedent();
    }
    if bounds != ItemBounds::Bounded {
        let offset = call("self._reader.get_vector_item_offset", arguments);
        writer.statement(&STYLE, "offset = ", &offset, "");
        writer.line(format!("return {table}(self._reader, offset)"));
    }
    writer.dedent();
    writer.blank();

    writer.open(format!("def __iter__(self) -> Iterator[{table}]:"));
    docstring(
        writer,
        &[
            "Reads the items one after another, after reading every item's end.".to_owned(),
            String::new(),
            "Raises `DecodeError` if an item lies outside the bytes, before reading any."
                .to_owned(),
        ],
    );
    // The fallback from get_vector_fields() needs the same iterator,
    // even when a parent reads all the fields without creating a view.
    let position = if fixed {
        shared_vector_reader(writer, "_items", "Iterator", table);
        "position"
    } else {
        writer.line("reader = self._reader");
        "self._position"
    };
    if bounds == ItemBounds::ByOffsetType {
        writer.open(format!("if reader.offset_size() != {size}:"));
    }
    if bounds != ItemBounds::InPlace {
        writer.open(format!(
            "for data in reader.get_vector_item_bytes({position}):"
        ));
        writer.line(format!(
            "yield {table}(TableReader(data, {table}._LAYOUT), 0)"
        ));
        writer.dedent();
    }
    if bounds == ItemBounds::ByOffsetType {
        writer.line("return");
        writer.dedent();
        writer.blank();
    }
    if bounds != ItemBounds::Bounded {
        writer.open(format!(
            "for offset in reader.get_vector_offsets({position}):"
        ));
        writer.line(format!("yield {table}(reader, offset)"));
        writer.dedent();
    }
    writer.dedent();
}

/// Delegate a view's method to a reader that a parent can also call directly.
fn shared_vector_reader(writer: &mut CodeWriter, method: &str, result: &'static str, item: &str) {
    writer.line(format!(
        "return self.{method}(self._reader, self._position)"
    ));
    writer.dedent();
    writer.blank();

    writer.line("@staticmethod");
    def_line(
        writer,
        method,
        &["reader: TableReader".to_owned(), "position: int".to_owned()],
        &Annotation::Generic(result, vec![Annotation::Name(item.to_owned())]),
    );
    writer.indent();
}

/// Reads the values of every item of a vector of `table` in one call, and
/// opens the block for items that it can't read so
fn vector_fields(writer: &mut CodeWriter, table: &str, reader: &str, position: &str) {
    let read = call(
        format!("{reader}.get_vector_fields"),
        vec![text(position), text(format!("{table}._FIXED_FIELDS"))],
    );
    writer.statement(&STYLE, "items = ", &read, "");
    writer.open("if items is None:");
}

/// The view of an array of a struct, which reads each struct when it's
/// asked for, from a view of their bytes
fn struct_array_view(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    let structure = &definition.name;

    writer.open(format!("class {structure}Array:"));
    docstring(
        writer,
        &[format!(
            "An array of `{structure}`s, which reads each struct when it's asked for"
        )],
    );
    writer.blank();
    writer.line("__slots__ = (\"_data\",)");
    writer.blank();

    writer.open("def __init__(self, reader: TableReader, position: int) -> None:");
    docstring(
        writer,
        &[
            "Views the array at `position`, as its parent's getter finds it.".to_owned(),
            String::new(),
            "Raises `DecodeError` if the array lies outside the bytes.".to_owned(),
        ],
    );
    writer.line(format!(
        "self._data = reader.get_struct_array(position, {structure}.SIZE)"
    ));
    writer.dedent();
    writer.blank();

    writer.open("def __len__(self) -> int:");
    writer.line(format!("return len(self._data) // {structure}.SIZE"));
    writer.dedent();
    writer.blank();

    // The structs' values as their Struct unpacks them, as read_array()
    // reads them
    let construction = construction(schema, definition, structure, &mut 0);
    writer.open(format!("def __getitem__(self, index: int) -> {structure}:"));
    docstring(
        writer,
        &[
            "Reads struct `index`, counting from the end if it's negative.".to_owned(),
            String::new(),
            "Raises `IndexError` if the array has no struct `index`.".to_owned(),
        ],
    );
    struct_item_values(writer, structure, "values = ");
    writer.statement(&STYLE, "return ", &construction, "");
    writer.dedent();
    writer.blank();

    writer.open(format!("def __iter__(self) -> Iterator[{structure}]:"));
    docstring(writer, &["Reads the structs one after another".to_owned()]);
    writer.open(format!(
        "for values in {structure}._STRUCT.iter_unpack(self._data):"
    ));
    writer.statement(&STYLE, "yield ", &construction, "");
    writer.dedent();
    writer.dedent();

    if has_struct_values(definition) {
        struct_array_values(writer, schema, definition);
    }
    writer.dedent();
}

/// The methods of the view of an array of a struct of scalars that read the
/// structs' values into tuples, as `read_values()` reads one, without
/// creating their dataclasses: one struct's, every struct's at once, and
/// every struct's one after another
fn struct_array_values(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    let structure = &definition.name;
    let types = value_types(schema, definition);

    writer.blank();
    def_line(
        writer,
        "item_field_values",
        &["self".to_owned(), "index: int".to_owned()],
        &tuple_annotation(types.clone()),
    );
    writer.indent();
    docstring(
        writer,
        &[
            format!("Reads the values of struct `index`, as `{structure}.read_values()` reads"),
            "them, counting from the end if it's negative.".to_owned(),
            String::new(),
            "Raises `IndexError` if the array has no struct `index`.".to_owned(),
        ],
    );
    struct_item_values(writer, structure, "return ");
    writer.dedent();

    writer.blank();
    def_line(
        writer,
        "field_values",
        &["self".to_owned()],
        &Annotation::Generic("list", vec![tuple_annotation(types.clone())]),
    );
    writer.indent();
    docstring(
        writer,
        &[format!(
            "Reads every struct's values at once, as `{structure}.read_values()` reads each"
        )],
    );
    writer.line(format!(
        "return list({structure}._STRUCT.iter_unpack(self._data))"
    ));
    writer.dedent();

    writer.blank();
    def_line(
        writer,
        "iter_field_values",
        &["self".to_owned()],
        &Annotation::Generic("Iterator", vec![tuple_annotation(types)]),
    );
    writer.indent();
    docstring(
        writer,
        &[
            "Reads every struct's values one after another, as `field_values()` reads".to_owned(),
            "them into a list".to_owned(),
        ],
    );
    writer.line(format!(
        "return {structure}._STRUCT.iter_unpack(self._data)"
    ));
    writer.dedent();
}

/// Unpacks the values of struct `index` of an array's view, after `prefix`.
/// `struct` reads a negative offset from the end of the array's bytes, which
/// are a whole number of structs, and raises `struct.error` for an offset
/// outside them, or `OverflowError` for one beyond a C `ssize_t`, so its
/// check of the offset is the check of the index.
fn struct_item_values(writer: &mut CodeWriter, structure: &str, prefix: &str) {
    writer.open("try:");
    writer.statement(
        &STYLE,
        prefix,
        &call(
            format!("{structure}._STRUCT.unpack_from"),
            vec![
                text("self._data"),
                text(format!("index * {structure}.SIZE")),
            ],
        ),
        "",
    );
    writer.dedent();
    // The message leaves out the caller's index, as a list's does, since
    // converting one of more digits than Python's limit to a string fails
    writer.open("except error, OverflowError:");
    writer.statement(
        &STYLE,
        "raise ",
        &call(
            "IndexError",
            vec![text(
                "f\"Struct index is outside the array of {len(self)}\"",
            )],
        ),
        " from None",
    );
    writer.dedent();
}

/// A view's `__len__()`, of the length that it read when it was made
fn view_length(writer: &mut CodeWriter) {
    writer.open("def __len__(self) -> int:");
    writer.line("return self._length");
    writer.dedent();
    writer.blank();
}

/// The call that makes a struct of the values that its `Struct` unpacks, from
/// `values[*index]` on, which it moves past them. Each is a positional
/// argument, even in a struct of scalars alone: Python 3.14 specializes such a
/// call to enter the class's `__init__` directly, but not `cls(*values)`, with
/// which reading 100 structs of three scalars took 5% longer.
fn construction(
    schema: &Schema,
    definition: &Definition,
    constructor: &str,
    index: &mut usize,
) -> Expr {
    let arguments = definition
        .fields
        .iter()
        .map(|field| match field.field_type {
            FieldType::Scalar(_) => {
                let value = text(format!("values[{index}]"));
                *index += 1;
                value
            }
            FieldType::Struct(inner) => {
                let inner = schema.definition(inner);
                construction(schema, inner, &inner.name, index)
            }
            _ => unreachable!("structs hold scalars and structs only"),
        })
        .collect();

    call(constructor, arguments)
}

/// The name of the `Struct` that packs a struct: `_STRUCT`, which unpacks it
/// too, or `_PACKING` for one with float16s, which packs their bits
const fn packing_struct(has_float16: bool) -> &'static str {
    if has_float16 { "_PACKING" } else { "_STRUCT" }
}

/// A struct's scalar `value` as its packing `Struct` takes it: a float16's
/// bits, and any other as it is
fn packed_value(scalar: Scalar, value: String) -> Expr {
    if scalar == Scalar::Float16 {
        call("float16_bits", vec![text(value)])
    } else {
        text(value)
    }
}

/// Pushes the attributes of a struct's scalars, those of a struct within it
/// in its place, as its packing `Struct` packs them
fn push_values(schema: &Schema, definition: &Definition, owner: &str, values: &mut Vec<Expr>) {
    for field in &definition.fields {
        let attribute = format!("{owner}.{}", identifier(&field.name));
        match field.field_type {
            FieldType::Scalar(scalar) => values.push(packed_value(scalar, attribute)),
            FieldType::Struct(inner) => {
                push_values(schema, schema.definition(inner), &attribute, values);
            }
            _ => unreachable!("structs hold scalars and structs only"),
        }
    }
}

/// The protocol of a struct's fields, which an array of it is written from:
/// the struct's own attributes, or those of any object of the same names, as
/// properties, which read-only attributes such as a frozen dataclass's have.
/// It's a `Protocol` rather than the dataclass, so that an application's own
/// objects type-check.
fn fields_protocol(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    let name = &definition.name;

    writer.open(format!("class {name}Fields(Protocol):"));
    docstring(
        writer,
        &[
            format!(
                "The fields of {}, which an array of them is written from: the",
                article(name)
            ),
            format!(
                "attributes of {}, or of any other object with attributes of",
                article(name)
            ),
            "the same names and types".to_owned(),
        ],
    );
    for field in &definition.fields {
        let value_type = match field.field_type {
            FieldType::Scalar(scalar) => scalar_type(scalar).to_owned(),
            FieldType::Struct(index) => format!("{}Fields", schema.definition(index).name),
            _ => unreachable!("structs hold scalars and structs only"),
        };
        let signature = format!("def {}(self) -> {value_type}:", identifier(&field.name));

        writer.blank();
        writer.line("@_builtins.property");
        if field.docs.is_empty() {
            writer.line(format!("{signature} ..."));
        } else {
            writer.open(signature);
            docstring(writer, &field.docs);
            writer.dedent();
        }
    }
    writer.dedent();
}

fn fields_type(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    writer.open(format!("class {}Fields(TypedDict):", definition.name));
    docstring(
        writer,
        &[format!(
            "The fields of {}, to write",
            article(&definition.name)
        )],
    );
    writer.blank();
    for field in &definition.fields {
        // An optional field may be left out, or `None`, as its getter
        // returns it for a table without it
        let input = input_type(field.field_type, schema);
        writer.line(if field.optional {
            format!("{}: NotRequired[{input} | None]", identifier(&field.name))
        } else {
            format!("{}: {input}", identifier(&field.name))
        });
        docstring(writer, &field.docs);
    }
    writer.dedent();
}

/// The calls that write a table's fields, from its field `first`, after the
/// fields that `FixedFields` packs, each with its index. An optional field
/// that `fields` leaves out, or holds as `None`, is written as absent.
fn writes(writer: &mut CodeWriter, schema: &Schema, definition: &Definition, first: usize) {
    for (index, field) in definition.fields.iter().enumerate().skip(first) {
        let key = identifier(&field.name);
        if !field.optional {
            let value = format!("fields[\"{key}\"]");
            write(writer, schema, index, field, &value);
            continue;
        }

        // A local of the value, which a type checker narrows from `None`,
        // and which no other local of the method takes
        writer.line(format!("value = fields.get(\"{key}\")"));
        writer.open("if value is None:");
        writer.line(format!("writer.set_absent({index})"));
        writer.dedent();
        writer.open("else:");
        write(writer, schema, index, field, "value");
        writer.dedent();
    }
}

/// The calls that write field `index` of a table, of `field_type`, from
/// `value`
fn write(writer: &mut CodeWriter, schema: &Schema, index: usize, field: &Field, value: &str) {
    let position = text(index.to_string());
    let (method, arguments) = match field.field_type {
        FieldType::Scalar(Scalar::Bool) => (
            "set_uint8".to_owned(),
            vec![position, text(format!("1 if {value} else 0"))],
        ),
        FieldType::Scalar(scalar) => (
            format!("set_{}", scalar.name()),
            vec![position, text(value)],
        ),
        FieldType::Array(scalar) => (
            format!("set_{}_array", scalar.name()),
            vec![position, text(value)],
        ),
        FieldType::String => ("set_string".to_owned(), vec![position, text(value)]),
        FieldType::StringVector => ("set_string_vector".to_owned(), vec![position, text(value)]),
        FieldType::Struct(_) => (
            "set_struct".to_owned(),
            vec![position, call(format!("{value}.serialize"), vec![])],
        ),
        FieldType::StructArray(struct_index) => {
            let structure = &schema.definition(struct_index).name;
            (
                "set_struct_array".to_owned(),
                vec![
                    position,
                    call(format!("{structure}.serialize_array"), vec![text(value)]),
                    text(format!("{structure}.SIZE")),
                    text(format!("{structure}.ALIGNMENT")),
                ],
            )
        }
        FieldType::Table(table_index) => {
            let table = &schema.definition(table_index).name;
            writer.line(format!("writer.set_table({index}, {table}.ALIGNMENT)"));
            writer.statement(
                &STYLE,
                "",
                &call(format!("{table}.write"), vec![text("writer"), text(value)]),
                "",
            );
            return;
        }
        FieldType::Vector(table_index) if is_fixed(schema, table_index) => {
            vector_tables(writer, schema, table_index, position, value);
            return;
        }
        FieldType::Vector(table_index) => {
            let table = &schema.definition(table_index).name;
            let count = call("len", vec![text(value)]);
            let alignment = schema.item_alignment(field);
            let start = if let Some(alignment) = alignment {
                writer.statement(&STYLE, "count = ", &count, "");
                call(
                    "writer.set_vector_aligned",
                    vec![position, text("count"), text(alignment.to_string())],
                )
            } else {
                call("writer.set_vector", vec![position, count])
            };
            writer.statement(&STYLE, "vector = ", &start, "");
            writer.open(format!("for i, item in enumerate({value}):"));
            writer.line(format!("{table}.write(writer, item)"));
            if let Some(alignment) = alignment {
                writer.line(format!(
                    "writer.set_item_end_aligned(vector, i, count, {alignment})"
                ));
            } else {
                writer.line("writer.set_item_end(vector, i)");
            }
            writer.dedent();
            return;
        }
    };
    writer.statement(&STYLE, "", &call(format!("writer.{method}"), arguments), "");
}

/// Writes a vector of tables that `FixedFields` describes whole, from
/// `value`, its items' `TypedDict`s, in one call that takes each item's values
/// as `write_table()` does, and its string after them
fn vector_tables(
    writer: &mut CodeWriter,
    schema: &Schema,
    table_index: usize,
    position: Expr,
    value: &str,
) {
    let table = schema.definition(table_index);
    let mut values = Vec::new();
    push_fixed_values(schema, table, table.fields.len(), "item", &mut values);
    if let Some(last) = table.fields.last()
        && last.field_type == FieldType::String
    {
        values.push(format!("item[\"{}\"]", identifier(&last.name)));
    }

    comprehension(
        writer,
        "items = ",
        &tuple_flat(&values),
        &format!("for item in {value}"),
        |writer| tuple_statement(writer, "", &values),
    );
    let arguments = vec![
        position,
        text(format!("{}._FIXED_FIELDS", table.name)),
        text("items"),
    ];
    writer.statement(&STYLE, "", &call("writer.set_vector_tables", arguments), "");
}

/// The most fields, those of nested tables included, that one `FixedFields`
/// describes. Tables may nest another in many fields, and that one the next,
/// so describing every nested table whole would grow the generated code and
/// the work of generating it with the product of their fields.
const MAX_FIXED_FIELDS: usize = 32;

/// How many of the leading fields of the message or table at `index` its
/// `FixedFields` describes, for `TableWriter` to pack with their offsets in
/// one call: those of fixed size, whose offsets depend on no value, and a
/// string after them, up to [`MAX_FIXED_FIELDS`]. It's 0 when packing them
/// wouldn't save a call: for fewer than two, unless they're a whole table's,
/// which its parent then writes without starting and ending it.
fn fixed_fields(schema: &Schema, index: usize) -> usize {
    let definition = schema.definition(index);
    if definition.is_struct() {
        return 0;
    }

    let (mut packed, budget) = fixed_prefix(schema, definition);
    if let Some(field) = definition.fields.get(packed)
        && field.field_type == FieldType::String
        && !field.optional
        && budget > 0
    {
        packed += 1;
    }

    let is_whole_table = definition.is_table() && packed == definition.fields.len();
    if packed >= 2 || (is_whole_table && packed > 0) {
        packed
    } else {
        0
    }
}

/// The number of a definition's leading fields of fixed size, up to
/// [`MAX_FIXED_FIELDS`] with those of nested tables included, and how many
/// more fields one `FixedFields` could describe
fn fixed_prefix(schema: &Schema, definition: &Definition) -> (usize, usize) {
    let mut budget = MAX_FIXED_FIELDS;
    let mut packed = 0;
    for field in &definition.fields {
        let Some(count) = fixed_count(schema, definition.offset_type(), field, budget) else {
            break;
        };
        budget -= count;
        packed += 1;
    }

    (packed, budget)
}

/// Whether the definition at `index` is a nested table whose fields after
/// those of fixed size, which may be none, are all required arrays of
/// numbers, at least one, so that `TableWriter.write_array_table()` writes it
/// in one call, or `write_array_table_with_offset_type()` when it has
/// another offset type than a parent's. The runtime pads each array as it
/// writes it, so their elements may be of any sizes in any order, unlike
/// those of [`ArrayTail`](super::fixed::ArrayTail). An array of bools, whose
/// values its setter converts by their truth, isn't one of numbers.
fn is_array_table(schema: &Schema, index: usize) -> bool {
    let definition = schema.definition(index);
    if !definition.is_table() {
        return false;
    }

    let (fixed, _) = fixed_prefix(schema, definition);
    let arrays = &definition.fields[fixed..];
    !arrays.is_empty()
        && arrays.iter().all(|field| {
            matches!(field.field_type, FieldType::Array(scalar) if scalar != Scalar::Bool)
                && !field.optional
        })
}

/// How many of the fields of the message or table at `index` its
/// `FixedFields` describes for its writer: every field of a table that ends
/// in arrays of numbers, and otherwise the leading ones of [`fixed_fields`],
/// which are those that readers read in one call either way
fn described_fields(schema: &Schema, index: usize) -> usize {
    if is_array_table(schema, index) {
        schema.definition(index).fields.len()
    } else {
        fixed_fields(schema, index)
    }
}

/// The number of fields that a field adds to a `FixedFields`, itself and a
/// nested table's fields, when its bytes are of a size that the schema fixes
/// and they're at most `budget`: a scalar's, a struct's, or a nested table's
/// whose fields all are, which has no arrays to align. An optional field's
/// aren't, since a writer may leave it out. A field added `since` a version
/// is, since writers write every field, and only readers check for it. Each
/// step spends some of the budget or ends, so this ends soon, however tables
/// nest.
fn fixed_count(
    schema: &Schema,
    offsets: OffsetType,
    field: &Field,
    budget: usize,
) -> Option<usize> {
    if budget == 0 || field.optional {
        return None;
    }

    match field.field_type {
        FieldType::Scalar(_) | FieldType::Struct(_) => Some(1),
        FieldType::Table(index) => {
            // A FixedFields packs and unpacks a nested table's offsets with
            // the width of the table that holds it, in one Struct, so a
            // nested table of another offset type isn't described with its
            // parent's fields. Describing it there would take a width for
            // each nested table in both runtimes' packers and readers, and
            // a check of its own length against its own offset type, for a
            // call saved: its `write()` writes it in one call of its own,
            // `write_table_with_offset_type()`, and its reader reads it in
            // one, `get_fields()`.
            let table = schema.definition(index);
            if table.offset_type() != offsets {
                return None;
            }

            let mut count = 1;
            for field in &table.fields {
                count += fixed_count(schema, offsets, field, budget - count)?;
            }
            Some(count)
        }
        FieldType::Array(_)
        | FieldType::String
        | FieldType::StringVector
        | FieldType::StructArray(_)
        | FieldType::Vector(_) => None,
    }
}

/// The `FixedFields` of a table's first `count` fields, each a scalar's
/// `struct` format code, a struct's size, or a nested table's own, and then
/// the string or the arrays' type codes, with a message's `layout`
fn fixed_description(
    schema: &Schema,
    definition: &Definition,
    count: usize,
    layout: Option<&str>,
) -> Expr {
    let mut arguments = vec![text(definition.fields.len().to_string())];
    let mut string = false;
    let mut arrays = String::new();
    for field in &definition.fields[..count] {
        arguments.push(match field.field_type {
            FieldType::Scalar(scalar) => text(format!("\"{}\"", struct_code(scalar))),
            FieldType::Struct(index) => text(format!(
                "\"{}s\"",
                schema.definition(index).struct_layout().size
            )),
            FieldType::Table(index) => {
                let nested = schema.definition(index);
                fixed_description(schema, nested, nested.fields.len(), None)
            }
            FieldType::String => {
                string = true;
                continue;
            }
            FieldType::Array(scalar) => {
                arrays.push(struct_code(scalar));
                continue;
            }
            FieldType::StringVector | FieldType::StructArray(_) | FieldType::Vector(_) => {
                unreachable!("only fields of fixed size, a string and arrays are described")
            }
        });
    }

    if string {
        arguments.push(text("string=True"));
    }
    if !arrays.is_empty() {
        arguments.push(text(format!("arrays=\"{arrays}\"")));
    }
    if let Some(layout) = layout {
        arguments.push(text(format!("layout={layout}")));
    }
    call("_FixedFields", arguments)
}

/// The call that writes a table's first `count` fields with its
/// `FixedFields`: their values, each nested table's in place of it, and the
/// string's or the arrays'
fn set_fixed_fields(
    writer: &mut CodeWriter,
    schema: &Schema,
    definition: &Definition,
    count: usize,
    method: &str,
    owner: &str,
) {
    let arguments = fixed_arguments(schema, definition, count, owner);
    writer.statement(&STYLE, "", &call(method, arguments), "");
}

/// The arguments of a call that writes a table's first `count` fields with
/// its `FixedFields`, from its `TypedDict` of `fields`: the `FixedFields`,
/// the tuple of their values, each nested table's in place of it and the
/// arrays last, and the string's
fn fixed_arguments(
    schema: &Schema,
    definition: &Definition,
    count: usize,
    owner: &str,
) -> Vec<Expr> {
    let mut values = Vec::new();
    push_fixed_values(schema, definition, count, "fields", &mut values);

    let mut arguments = vec![text(format!("{owner}._FIXED_FIELDS"))];
    // A tuple of one value needs its comma
    arguments.push(match values.as_slice() {
        [value] => text(format!("({value},)")),
        _ => call("", values.into_iter().map(text).collect()),
    });
    let last = &definition.fields[count - 1];
    if last.field_type == FieldType::String {
        arguments.push(text(format!("fields[\"{}\"]", identifier(&last.name))));
    }
    arguments
}

/// Appends the values of a table's first `count` fields, but a string's,
/// from `fields`, with those of a nested table in place of it
fn push_fixed_values(
    schema: &Schema,
    definition: &Definition,
    count: usize,
    fields: &str,
    values: &mut Vec<String>,
) {
    for field in &definition.fields[..count] {
        let value = format!("{fields}[\"{}\"]", identifier(&field.name));
        match field.field_type {
            FieldType::Scalar(_) | FieldType::Array(_) => values.push(value),
            FieldType::Struct(_) => values.push(format!("{value}.serialize()")),
            FieldType::Table(index) => {
                let nested = schema.definition(index);
                push_fixed_values(schema, nested, nested.fields.len(), &value, values);
            }
            // The string is an argument of its own
            FieldType::String => {}
            FieldType::StringVector | FieldType::StructArray(_) | FieldType::Vector(_) => {
                unreachable!("only fields of fixed size, a string and arrays are described")
            }
        }
    }
}

/// Whether the message at `index` has `serialize_values()`, which writes it
/// from the values that `field_values()` reads: whether its fields are
/// scalars, strings, arrays, vectors of strings, whose strings it reads into
/// lists, and vectors of tables of fixed size without structs, whose items'
/// values its vectors' views read into the tuples that
/// `TableWriter.set_vector_tables()` writes, as `TableReader.get_fields()`
/// reads them. A struct's value would be its bytes there, and a nested
/// table's values would be written by code of its own. A message that holds
/// fields that may be missing has no `field_values()` to write from.
fn has_serialize_values(schema: &Schema, missing: &MissingFields, index: usize) -> bool {
    let definition = schema.definition(index);
    matches!(definition.kind, Kind::Message(_))
        && !missing.holds(index)
        && definition
            .fields
            .iter()
            .all(|field| match field.field_type {
                FieldType::Scalar(_)
                | FieldType::String
                | FieldType::StringVector
                | FieldType::Array(_) => true,
                FieldType::Vector(item) => {
                    let table = schema.definition(item);
                    is_fixed(schema, item) && !holds_struct(schema, table, table.fields.len())
                }
                FieldType::Struct(_) | FieldType::StructArray(_) | FieldType::Table(_) => false,
            })
}

/// Whether a struct is of scalars alone, whose values `read_values()` reads
/// into a tuple, as its `Struct` unpacks them, and `serialize_values()` takes.
/// A tuple of a struct within it would hold its scalars in place of it, so
/// those have the dataclass alone.
fn has_struct_values(definition: &Definition) -> bool {
    definition
        .fields
        .iter()
        .all(|field| matches!(field.field_type, FieldType::Scalar(_)))
}

/// The types of a definition's values, as a tuple of them holds them
fn value_types(schema: &Schema, definition: &Definition) -> Vec<String> {
    definition
        .fields
        .iter()
        .map(|field| value_type(field.field_type, schema))
        .collect()
}

/// A field's name as a parameter of a method that writes it from its value,
/// with a `_` after it when the method has a local of that name. The
/// parameters are positional only, so callers don't see it.
fn parameter(field: &Field, locals: &[&str]) -> String {
    let name = identifier(&field.name);
    if locals.contains(&name.as_str()) {
        format!("{name}_")
    } else {
        name
    }
}

/// What a table's `field_values()` or `fields()` reads its fields into
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    /// A tuple of each field's value as its getter returns it, but a nested
    /// table's, whose values are in place of it when they're all of fixed
    /// size, as `TableReader.get_fields()` reads them, and in a tuple of their
    /// own otherwise
    Values,
    /// The `TypedDict` that the table is written from, with the items of its
    /// vectors and arrays of structs
    Fields,
}

impl Form {
    /// The method of a nested table's reader that reads it in this form
    const fn method(self) -> &'static str {
        match self {
            Self::Values => "field_values",
            Self::Fields => "fields",
        }
    }
}

/// A field's value in what `field_values()` or `fields()` returns
enum Element {
    /// The value at a slot of [`Reads::slots`], spliced in place of the field
    /// in a tuple when it's the values of a nested table of fixed size
    Value {
        key: String,
        slot: usize,
        spliced: bool,
    },
    /// A nested table's fields, read in the same call, in place of it in a
    /// tuple when they're all of fixed size
    Table {
        key: String,
        flat: bool,
        elements: Vec<Element>,
    },
}

/// The expression of a value, which reads the bytes when `reads`, and the
/// local that it's assigned to when a later read must follow it
struct Slot {
    expression: Expr,
    hint: String,
    reads: bool,
    local: Option<String>,
}

/// The most fields of nested tables that a `field_values()` or `fields()`
/// reads in its own call, rather than through the nested tables' readers, so
/// that tables nested in many fields don't grow the generated code with the
/// product of their fields
const MAX_INLINE_FIELDS: usize = 32;

/// The reads of a table's `field_values()` or `fields()`, in the order that
/// its getters read them, so that it raises the getters' first error, and the
/// locals of the positions of the nested tables that it reads itself, which
/// the reads before them are assigned to locals before
struct Reads<'a> {
    schema: &'a Schema,
    form: Form,
    slots: Vec<Slot>,
    /// The locals that are assigned before the result, in order
    statements: Vec<(String, Expr)>,
    names: HashSet<String>,
    budget: usize,
}

impl<'a> Reads<'a> {
    fn new(schema: &'a Schema, form: Form) -> Self {
        Self {
            schema,
            form,
            slots: Vec::new(),
            statements: Vec::new(),
            // The method's own names
            names: ["self", "reader", "values"].map(str::to_owned).into(),
            budget: MAX_INLINE_FIELDS,
        }
    }

    fn value(&mut self, key: String, expression: Expr, reads: bool, spliced: bool) -> Element {
        self.slots.push(Slot {
            expression,
            hint: key.clone(),
            reads,
            local: None,
        });
        Element::Value {
            key,
            slot: self.slots.len() - 1,
            spliced,
        }
    }

    /// A local's name after `hint`, which no other name of the method takes
    fn local(&mut self, hint: &str) -> String {
        let mut name = hint.to_owned();
        let mut suffix = 2;
        while !self.names.insert(name.clone()) {
            name = format!("{hint}_{suffix}");
            suffix += 1;
        }
        name
    }

    /// Assigns each read so far to a local, so that it reads the bytes before
    /// what's assigned next
    fn hoist(&mut self) {
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            if !slot.reads || slot.local.is_some() {
                continue;
            }
            let (hint, expression) = (slot.hint.clone(), slot.expression.clone());
            let name = self.local(&hint);
            self.statements.push((name.clone(), expression));
            self.slots[index].local = Some(name);
        }
    }

    /// The elements of the first `count` fields of `definition`, which
    /// `TableReader.get_fields()` read into `values` from `next` on, with
    /// structs as their bytes
    fn unpacked(
        &mut self,
        definition: &Definition,
        count: usize,
        values: &str,
        next: &mut usize,
    ) -> Vec<Element> {
        let mut elements = Vec::new();
        for field in &definition.fields[..count] {
            let key = identifier(&field.name);
            let value = match field.field_type {
                FieldType::Table(index) => {
                    let nested = self.schema.definition(index);
                    let elements = self.unpacked(nested, nested.fields.len(), values, next);
                    Element::Table {
                        key,
                        flat: true,
                        elements,
                    }
                }
                FieldType::Struct(index) => {
                    let structure = &self.schema.definition(index).name;
                    let read = format!("{structure}.read({values}[{next}])");
                    *next += 1;
                    self.value(key, text(read), false, false)
                }
                _ => {
                    let value = format!("{values}[{next}]");
                    *next += 1;
                    self.value(key, text(value), false, false)
                }
            };
            elements.push(value);
        }
        elements
    }

    /// The elements of the fields of `definition` from `first` on, read from
    /// the table at `position`, or from the root when it's `None`
    fn read(
        &mut self,
        definition: &Definition,
        first: usize,
        position: Option<&str>,
    ) -> Vec<Element> {
        let schema = self.schema;
        let mut elements = Vec::new();
        for (index, field) in definition.fields.iter().enumerate().skip(first) {
            let key = identifier(&field.name);
            let offset = match position {
                None => call("reader.root_offset", vec![text(index.to_string())]),
                Some(position) => call(
                    "reader.field_offset",
                    vec![text(position), text(index.to_string())],
                ),
            };

            let read = match field.field_type {
                FieldType::Scalar(Scalar::Bool) => text(format!(
                    "{} != 0",
                    call("reader.get_uint8", vec![offset]).flat()
                )),
                FieldType::Scalar(scalar) => {
                    call(format!("reader.get_{}", scalar.name()), vec![offset])
                }
                FieldType::Array(scalar) => {
                    call(format!("reader.get_{}_array", scalar.name()), vec![offset])
                }
                FieldType::String => call("reader.get_string", vec![offset]),
                // Every string, in a list, rather than the getter's view
                FieldType::StringVector => call("reader.get_strings", vec![offset]),
                FieldType::Struct(index) => {
                    let structure = &schema.definition(index).name;
                    let bytes = call(
                        "reader.get_struct",
                        vec![offset, text(format!("{structure}.SIZE"))],
                    );
                    call(format!("{structure}.read"), vec![bytes])
                }
                FieldType::StructArray(index) => {
                    let structure = &schema.definition(index).name;
                    match self.form {
                        Form::Values => {
                            call(format!("{structure}Array"), vec![text("reader"), offset])
                        }
                        Form::Fields => {
                            let bytes = call(
                                "reader.get_struct_array",
                                vec![offset, text(format!("{structure}.SIZE"))],
                            );
                            call(format!("{structure}.read_array"), vec![bytes])
                        }
                    }
                }
                FieldType::Vector(index) => {
                    let table = &schema.definition(index).name;
                    let method = match self.form {
                        Form::Values => format!("{table}Vector"),
                        Form::Fields => format!("{table}Vector._read_fields"),
                    };
                    call(method, vec![text("reader"), offset])
                }
                FieldType::Table(index) => {
                    let nested = schema.definition(index);
                    let flat = is_flat(schema, index);
                    // A nested table without leading fields of fixed size is
                    // read here, from its position, and any other by its
                    // reader, which reads those in one call. One of another
                    // offset type is read by its own reader too, since this
                    // one reads offsets of its own table's width alone.
                    if !flat
                        && definition.offset_type() == nested.offset_type()
                        && fixed_fields(schema, index) == 0
                        && nested.fields.len() <= self.budget
                    {
                        self.budget -= nested.fields.len();
                        self.hoist();
                        let local = self.local(&key);
                        self.statements.push((local.clone(), offset));
                        let nested = self.read(nested, 0, Some(&local));
                        elements.push(Element::Table {
                            key,
                            flat: false,
                            elements: nested,
                        });
                        continue;
                    }

                    let reader = nested_reader(definition, nested, "reader", offset);
                    let receiver = if definition.offset_type() == nested.offset_type() {
                        reader.flat()
                    } else {
                        self.hoist();
                        let local = self.local(&key);
                        self.statements.push((local.clone(), reader));
                        local
                    };
                    let read = call(format!("{receiver}.{}", self.form.method()), vec![]);
                    let spliced = flat && self.form == Form::Values;
                    elements.push(self.value(key, read, true, spliced));
                    continue;
                }
            };
            elements.push(self.value(key, read, true, false));
        }
        elements
    }

    /// One field when the fixed prefix cannot be unpacked. A collection's
    /// read is independent of that prefix. Reuse its expression before any
    /// assignment to a local, so we don't need a view just to collect it.
    fn fallback(&self, field: &Field, element: &Element) -> (String, Expr) {
        let name = identifier(&field.name);
        let value = match (field.field_type, element) {
            (
                FieldType::Vector(_) | FieldType::StructArray(_) | FieldType::StringVector,
                Element::Value { slot, .. },
            ) => self.slots[*slot].expression.clone(),
            (FieldType::Table(index), _) => {
                let splice = self.form == Form::Values && is_flat(self.schema, index);
                let prefix = if splice { "*" } else { "" };
                text(format!("{prefix}self.{name}().{}()", self.form.method()))
            }
            _ => text(format!("self.{name}()")),
        };
        (name, value)
    }

    /// The expression of a slot: its local, or its read
    fn expression(&self, slot: usize) -> Expr {
        let slot = &self.slots[slot];
        slot.local
            .as_ref()
            .map_or_else(|| slot.expression.clone(), |local| text(local.clone()))
    }

    /// The tuple of `elements`, as `field_values()` returns it
    fn tuple(&self, elements: &[Element]) -> Expr {
        let mut items = Vec::new();
        self.push_items(elements, &mut items);
        tuple_of(items)
    }

    fn push_items(&self, elements: &[Element], items: &mut Vec<Expr>) {
        for element in elements {
            match element {
                Element::Value { slot, spliced, .. } => {
                    let expression = self.expression(*slot);
                    items.push(if *spliced {
                        text(format!("*{}", expression.flat()))
                    } else {
                        expression
                    });
                }
                Element::Table {
                    flat: true,
                    elements,
                    ..
                } => self.push_items(elements, items),
                Element::Table { elements, .. } => items.push(self.tuple(elements)),
            }
        }
    }

    /// The dict of `elements`, as `fields()` returns it
    fn dict(&self, elements: &[Element]) -> DictValue {
        let entries = elements
            .iter()
            .map(|element| match element {
                Element::Value { key, slot, .. } => {
                    (key.clone(), DictValue::Expr(self.expression(*slot)))
                }
                Element::Table { key, elements, .. } => (key.clone(), self.dict(elements)),
            })
            .collect();
        DictValue::Dict(entries)
    }
}

/// A tuple of `items`, which breaks over lines as a call's arguments do, with
/// a comma after a sole item
fn tuple_of(items: Vec<Expr>) -> Expr {
    match items.as_slice() {
        [] => text("()"),
        [item] => text(format!("({},)", item.flat())),
        _ => call("", items),
    }
}

/// Whether a nested table's fields are all of fixed size, which its
/// `FixedFields` describes whole, unless it has none, so that its values lie
/// in place of it in its parent's, as `TableReader.get_fields()` reads them
fn is_flat(schema: &Schema, index: usize) -> bool {
    fixed_fields(schema, index) == schema.definition(index).fields.len()
}

/// Whether a `FixedFields` describes the items of the vector whole
fn is_fixed(schema: &Schema, index: usize) -> bool {
    fixed_fields(schema, index) > 0 && is_flat(schema, index)
}

/// Whether the message or table at `index` has `fields()`, which reads the
/// items of its vectors too: whether every vector that it or a table nested
/// in it holds is of tables of fixed size, which hold no vectors. Reading
/// the items of others could read without end, since corrupted bytes can
/// make an item hold the vector that holds it, or read more items than the
/// bytes hold, since the items of a vector can hold the same vector. Those
/// tables have `field_values()` alone, which returns views of vectors. A
/// table that holds fields that may be missing has neither.
fn has_fields(schema: &Schema, missing: &MissingFields, index: usize) -> bool {
    if missing.holds(index) {
        return false;
    }

    // Each nested table once, since tables may nest the same one in many
    // fields of each other
    let mut tables = vec![index];
    let mut seen = HashSet::from([index]);
    while let Some(table) = tables.pop() {
        for field in &schema.definition(table).fields {
            match field.field_type {
                FieldType::Vector(item) if !is_flat(schema, item) => return false,
                // The checker has rejected tables that hold themselves
                FieldType::Table(nested) if seen.insert(nested) => tables.push(nested),
                _ => {}
            }
        }
    }
    true
}

/// Which messages and tables may lack a field, optional or added `since` a
/// version, or hold a table that may, nested in them or as a vector's item,
/// at any depth. Their getters read such a field once checks find it in the
/// table, which `field_values()`, `fields()`, `read_values()` and a vector's
/// readers of every item would read without, as `TableReader.get_fields()`
/// reads, so such a table has none of them, and neither has
/// `serialize_values()`, which writes what `field_values()` reads, nor the
/// `FieldValues` alias of their tuple. Its vector's view reads each item when
/// it's asked for, through the item's getters.
struct MissingFields {
    /// By each definition's index, and `false` for every struct
    tables: Vec<bool>,
}

impl MissingFields {
    /// Finds the messages and tables that hold fields that may be missing. A
    /// table holds them once a table that it holds does, which may be
    /// declared after it, or be the table itself through a vector, so
    /// they're found from the tables that may lack a field of their own,
    /// through the tables that hold those, each table once, rather than by a
    /// search from each table, which a long chain or cycle of vectors makes
    /// quadratic.
    fn new(schema: &Schema) -> Self {
        let definitions = &schema.definitions;
        let mut holders = vec![Vec::new(); definitions.len()];
        let mut found = Vec::new();
        for (index, definition) in definitions.iter().enumerate() {
            if definition.has_missing_fields() {
                found.push(index);
            }
            for held in definition.held_tables() {
                holders[held].push(index);
            }
        }

        let mut tables = vec![false; definitions.len()];
        while let Some(index) = found.pop() {
            if !tables[index] {
                tables[index] = true;
                found.extend(&holders[index]);
            }
        }

        Self { tables }
    }

    /// Whether the message or table at `index` may lack a field, or holds a
    /// table that may
    fn holds(&self, index: usize) -> bool {
        self.tables[index]
    }
}

/// The annotation of the values of the fields of `definition`, as
/// `field_values()` returns them
fn values_annotation(schema: &Schema, definition: &Definition) -> Annotation {
    let mut types = Vec::new();
    push_value_types(schema, definition, &mut types);
    Annotation::Generic("tuple", types)
}

/// Pushes the types of a table's values, a nested table's in place of it
/// when its fields are all of fixed size, which are few, and otherwise its
/// alias, so that the types of tables nested in many fields of each other
/// don't grow with the product of their fields
fn push_value_types(schema: &Schema, definition: &Definition, types: &mut Vec<Annotation>) {
    for field in &definition.fields {
        match field.field_type {
            FieldType::Table(index) if is_flat(schema, index) => {
                push_value_types(schema, schema.definition(index), types);
            }
            FieldType::Table(index) => types.push(values_alias(schema.definition(index))),
            // The bools that get_bool_array() reads, rather than the bytes
            // that the getter returns
            FieldType::Array(Scalar::Bool) => {
                types.push(Annotation::Name("list[bool]".to_owned()));
            }
            // Every string, which `field_values()` reads into a list
            FieldType::StringVector => types.push(Annotation::Generic(
                "list",
                vec![Annotation::Name("str".to_owned())],
            )),
            field_type => types.push(Annotation::Name(value_type(field_type, schema))),
        }
    }
}

/// The alias of the tuple of a table's values, `<Name>FieldValues`, which
/// `field_values()` returns
fn values_alias(definition: &Definition) -> Annotation {
    Annotation::Name(format!("{}FieldValues", definition.name))
}

/// Declares a table's `<Name>FieldValues`, the alias of the tuple of its
/// values, as Ruff breaks it: on one line, or its types within the brackets,
/// all on one line when they fit and one on each otherwise
fn values_type(writer: &mut CodeWriter, schema: &Schema, definition: &Definition) {
    let Annotation::Generic(generic, types) = values_annotation(schema, definition) else {
        unreachable!("the values are a tuple")
    };
    let prefix = format!("type {}FieldValues = ", definition.name);
    let flat: Vec<String> = types.iter().map(Annotation::flat).collect();
    let line = format!("{prefix}{generic}[{}]", flat.join(", "));
    if types.is_empty() || writer.fits(&STYLE, &line) {
        writer.line(format!(
            "{prefix}{}",
            values_annotation(schema, definition).flat()
        ));
        return;
    }

    writer.open(format!("{prefix}{generic}["));
    let together = flat.join(", ");
    if types.len() == 1 || writer.fits(&STYLE, &together) {
        writer.line(together);
    } else {
        for value_type in flat {
            writer.line(format!("{value_type},"));
        }
    }
    writer.close("]");
}

/// Whether the first `count` fields of `definition` hold a struct, nested
/// tables' included, which `TableReader.get_fields()` reads as its bytes
fn holds_struct(schema: &Schema, definition: &Definition, count: usize) -> bool {
    definition.fields[..count]
        .iter()
        .any(|field| match field.field_type {
            FieldType::Struct(_) => true,
            FieldType::Table(index) => {
                let nested = schema.definition(index);
                holds_struct(schema, nested, nested.fields.len())
            }
            _ => false,
        })
}

/// A message's or table's `field_values()` or `fields()`, which reads its
/// leading fields of fixed size in one call when its offsets are the ones
/// that its writer writes, and its other fields after them, those of nested
/// tables included, in the order that its getters read them, so that its
/// values and errors are theirs. When its offsets aren't the ones that its
/// writer writes, it falls back to getters, keeping the direct reads of
/// collections that would otherwise need temporary views.
fn field_reader(
    writer: &mut CodeWriter,
    schema: &Schema,
    missing: &MissingFields,
    index: usize,
    is_root: bool,
    form: Form,
) {
    let definition = schema.definition(index);
    let fixed = fixed_fields(schema, index);
    let mut reads = Reads::new(schema, form);
    let mut elements = reads.unpacked(definition, fixed, "values", &mut 0);
    let rest = reads.read(definition, fixed, (!is_root).then_some("self._position"));
    elements.extend(rest);

    writer.blank();
    let annotation = match form {
        Form::Values => values_alias(definition),
        Form::Fields => Annotation::Name(format!("{}Fields", definition.name)),
    };
    def_line(writer, form.method(), &["self".to_owned()], &annotation);
    writer.indent();
    docstring(writer, &reader_docs(schema, missing, index, is_root, form));

    // The leading fields of fixed size, as get_fields() returns them when
    // they're all the fields and none is a struct, which is read from its bytes
    let unpacked_whole = fixed > 0
        && fixed == definition.fields.len()
        && !holds_struct(schema, definition, fixed)
        && form == Form::Values;
    let reader = if fixed == definition.fields.len() {
        "self._reader"
    } else {
        writer.line("reader = self._reader");
        "reader"
    };
    if fixed > 0 {
        let position = if is_root { "0" } else { "self._position" };
        writer.line(format!(
            "values = {reader}.get_fields({position}, self._FIXED_FIELDS)"
        ));
        writer.open("if values is None:");
        getter_fallback(writer, definition, &reads, &elements);
        writer.dedent();
        writer.blank();
    }

    return_reads(writer, &reads, &elements, form, unpacked_whole);
    writer.dedent();
}

/// Assigns the locals of `reads`, and returns its `elements` in `form`, or
/// `values`, which `TableReader.get_fields()` returned, when they're those
fn return_reads(
    writer: &mut CodeWriter,
    reads: &Reads<'_>,
    elements: &[Element],
    form: Form,
    unpacked_whole: bool,
) {
    for (name, expression) in &reads.statements {
        writer.statement(&STYLE, &format!("{name} = "), expression, "");
    }
    if unpacked_whole {
        writer.line("return values");
    } else {
        match form {
            Form::Values => writer.statement(&STYLE, "return ", &reads.tuple(elements), ""),
            Form::Fields => dict_statement(writer, "return ", &reads.dict(elements)),
        }
    }
}

/// Returns the fields' values or fields as the getters read them, for a table
/// whose offsets aren't the ones that its writer writes
fn getter_fallback(
    writer: &mut CodeWriter,
    definition: &Definition,
    reads: &Reads<'_>,
    elements: &[Element],
) {
    let fields = definition
        .fields
        .iter()
        .zip(elements)
        .map(|(field, element)| reads.fallback(field, element));

    match reads.form {
        Form::Values => {
            let items = fields.map(|(_, value)| value).collect();
            writer.statement(&STYLE, "return ", &tuple_of(items), "");
        }
        Form::Fields => {
            let entries = fields
                .map(|(key, value)| (key, DictValue::Expr(value)))
                .collect();
            dict_statement(writer, "return ", &DictValue::Dict(entries));
        }
    }
}

/// The docstring of a `field_values()` or `fields()`, which describes the
/// values of the kinds of fields that the table holds
fn reader_docs(
    schema: &Schema,
    missing: &MissingFields,
    index: usize,
    is_root: bool,
    form: Form,
) -> Vec<String> {
    let definition = schema.definition(index);
    let holds = |predicate: fn(FieldType) -> bool| {
        definition
            .fields
            .iter()
            .any(|field| predicate(field.field_type))
    };
    let tables = holds(|field_type| matches!(field_type, FieldType::Table(_)));
    let items =
        holds(|field_type| matches!(field_type, FieldType::Vector(_) | FieldType::StructArray(_)));
    let vectors = holds(|field_type| matches!(field_type, FieldType::Vector(_)));
    // Whose getters return their bytes, which these read as bools
    let bools = holds(|field_type| field_type == FieldType::Array(Scalar::Bool));
    let string_vectors = holds(|field_type| field_type == FieldType::StringVector);

    let mut docs: Vec<String> = match form {
        // The values that serialize_values() takes, but for a vector's view
        Form::Values if is_root && has_serialize_values(schema, missing, index) && !vectors => {
            vec![
                "Reads every field's value at once into a tuple, in the fields' order, as"
                    .to_owned(),
                "`serialize_values()` takes them, as `fields()` reads them into a dict.".to_owned(),
            ]
        }
        // An array of bools' value is its bools, and a vector of strings' its
        // strings, rather than the bytes and the view that their getters
        // return
        Form::Values if bools || string_vectors => {
            let mut clauses = Vec::new();
            if bools {
                clauses.push("an array of bools' as a list of its bools");
            }
            if string_vectors {
                clauses.push("a vector of strings' as a list of its strings");
            }
            if tables {
                clauses.push(
                    "a nested table's as its values, in place of it when they're all of fixed \
                     size, and in a tuple of their own otherwise",
                );
            }
            wrap(&format!(
                "Reads every field's value into a tuple, in the fields' order, as its getter \
                 returns it, but {}.",
                join_clauses(&clauses)
            ))
        }
        Form::Values if tables => vec![
            "Reads every field's value into a tuple, in the fields' order, as its getter"
                .to_owned(),
            "returns it, but a nested table's: its values, in place of it when they're".to_owned(),
            "all of fixed size, and in a tuple of their own otherwise.".to_owned(),
        ],
        Form::Values => vec![
            "Reads every field's value into a tuple, in the fields' order, as its getter"
                .to_owned(),
            "returns it.".to_owned(),
        ],
        Form::Fields => {
            let written_by = if is_root { "serialize()" } else { "write()" };
            let mut clauses = Vec::new();
            if tables {
                clauses.push("a nested table's fields as its `fields()` reads them");
            }
            if items {
                clauses.push("the items of vectors and arrays of structs in lists");
            }
            if string_vectors {
                clauses.push("the strings of vectors of strings in lists");
            }
            let with = if clauses.is_empty() {
                String::new()
            } else {
                format!(", with {}", join_clauses(&clauses))
            };
            wrap(&format!(
                "Reads every field at once, as `{written_by}` takes them{with}."
            ))
        }
    };

    if fixed_fields(schema, index) > 0 {
        docs.extend([
            String::new(),
            "It reads the leading fields of fixed size in one call when the table's".to_owned(),
        ]);
        if items || string_vectors {
            docs.extend([
                "offsets are those that its writer writes, and otherwise through their".to_owned(),
                "getters. It raises `DecodeError` for bytes the getters can't read.".to_owned(),
            ]);
        } else {
            docs.extend([
                "offsets are those that its writer writes, and otherwise every field".to_owned(),
                "through the getters, which raise `DecodeError` for bytes they can't read."
                    .to_owned(),
            ]);
        }
    } else if !definition.fields.is_empty() {
        docs.extend([
            String::new(),
            "It raises `DecodeError` for bytes that the getters can't read, as they do.".to_owned(),
        ]);
    }
    docs
}

/// The clauses of a sentence's list, with `, and` before the last of them
fn join_clauses(clauses: &[&str]) -> String {
    match clauses {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

/// The lines of a docstring's paragraph, wrapped at 76 characters, which the
/// docstring's indentation keeps within the formatter's width
fn wrap(paragraph: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in paragraph.split(' ') {
        if !line.is_empty() && line.len() + 1 + word.len() > 76 {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines.push(line);
    lines
}

/// A vector view's `field_values()` and `item_field_values()`, which read
/// its items' values as their table's `field_values()` reads each, and its
/// `fields()` when the table is of fixed size, which reads every item's fields
/// as the table's `fields()` reads each. A table of fixed size reads every
/// item in one call when the items' offsets are those that their writer
/// writes, and otherwise item by item.
fn vector_readers(writer: &mut CodeWriter, schema: &Schema, index: usize, fixed: bool) {
    let definition = schema.definition(index);
    let table = &definition.name;
    let values = values_alias(definition);

    vector_item_values(writer, schema, index, &values);

    writer.blank();
    let list = Annotation::Generic("list", vec![values]);
    def_line(writer, "field_values", &["self".to_owned()], &list);
    writer.indent();
    docstring(
        writer,
        &[
            format!("Reads every item's values at once, as `{table}.field_values()` reads"),
            "each, in one call when the items' offsets are those that their writer".to_owned(),
            "writes, and otherwise item by item".to_owned(),
        ],
    );
    if fixed {
        vector_fields(writer, table, "self._reader", "self._position");
        writer.line("return [item.field_values() for item in self]");
        writer.dedent();
        writer.blank();
        if holds_struct(schema, definition, definition.fields.len()) {
            let mut reads = Reads::new(schema, Form::Values);
            let elements = reads.unpacked(definition, definition.fields.len(), "values", &mut 0);
            let element = reads.tuple(&elements);
            comprehension(
                writer,
                "return ",
                &element.flat(),
                "for values in items",
                |writer| writer.statement(&STYLE, "", &element, ""),
            );
        } else {
            writer.line("return items");
        }
    } else {
        writer.line("return [item.field_values() for item in self]");
    }
    writer.dedent();

    vector_iter_values(writer, schema, index);

    if !fixed {
        return;
    }
    writer.blank();
    writer.open(format!("def fields(self) -> list[{table}Fields]:"));
    docstring(
        writer,
        &[
            format!("Reads every item's fields at once, as `{table}.fields()` reads each,"),
            "in one call when the items' offsets are those that their writer writes,".to_owned(),
            "and otherwise item by item".to_owned(),
        ],
    );
    // The bulk read checks the count and ends, including on a retained
    // view whose bytes may have changed since construction.
    shared_vector_reader(writer, "_read_fields", "list", &format!("{table}Fields"));
    vector_fields(writer, table, "reader", "position");
    comprehension(
        writer,
        "return ",
        "item.fields()",
        &format!("for item in {table}Vector._items(reader, position)"),
        |writer| writer.line("item.fields()"),
    );
    writer.dedent();
    writer.blank();
    let mut reads = Reads::new(schema, Form::Fields);
    let elements = reads.unpacked(definition, definition.fields.len(), "values", &mut 0);
    let element = reads.dict(&elements);
    comprehension(
        writer,
        "return ",
        &element.flat(),
        "for values in items",
        |writer| dict_statement(writer, "", &element),
    );
    writer.dedent();
}

/// A vector view's `iter_field_values()`, which iterates over its items'
/// values as its table's `field_values()` reads each: through the runtime's
/// `iter_vector_fields()` for a table of fixed size without structs, which
/// reads each item's end when it reaches it, and without creating a reader
/// of each item but those whose offsets aren't the ones that their writer
/// writes, and through the items' readers for any other table
fn vector_iter_values(writer: &mut CodeWriter, schema: &Schema, index: usize) {
    let definition = schema.definition(index);
    let table = &definition.name;
    let direct =
        is_fixed(schema, index) && !holds_struct(schema, definition, definition.fields.len());

    writer.blank();
    let iterator = Annotation::Generic("Iterator", vec![values_alias(definition)]);
    def_line(writer, "iter_field_values", &["self".to_owned()], &iterator);
    writer.indent();
    if direct {
        docstring(
            writer,
            &[
                format!("Reads every item's values one after another, as `{table}.field_values()`"),
                "reads each, reading each item when it reaches it, so that it raises".to_owned(),
                "`DecodeError` for an item that doesn't lie within the bytes when it".to_owned(),
                "reaches it".to_owned(),
            ],
        );
        writer.line("reader = self._reader");
        let mut arguments = vec![
            text("self._position"),
            text(format!("{table}._FIXED_FIELDS")),
        ];
        if schema.item_bounds(index) == ItemBounds::InPlace {
            arguments.push(text(format!(
                "lambda offset: {table}(reader, offset).field_values()"
            )));
        } else {
            // The item's position alone doesn't tell the fallback where it ends.
            arguments.extend([text("self.item_field_values"), text("by_index=True")]);
        }
        let read = call("reader.iter_vector_fields", arguments);
        writer.statement(&STYLE, "return ", &read, "");
    } else {
        docstring(
            writer,
            &[format!(
                "Reads every item's values one after another, as `{table}.field_values()` reads each"
            )],
        );
        writer.line("return (item.field_values() for item in self)");
    }
    writer.dedent();
}

/// A vector view's `item_field_values()`, which reads one item's values, as
/// its table's `field_values()` reads them, without reading the others
fn vector_item_values(writer: &mut CodeWriter, schema: &Schema, index: usize, values: &Annotation) {
    let definition = schema.definition(index);
    let table = &definition.name;

    writer.blank();
    def_line(
        writer,
        "item_field_values",
        &["self".to_owned(), "index: int".to_owned()],
        values,
    );
    writer.indent();
    docstring(
        writer,
        &[
            format!("Reads the values of item `index`, as `{table}.field_values()` reads"),
            "them, without reading the others, counting from the end if it's negative.".to_owned(),
            String::new(),
            "Raises `IndexError` if the vector has no item `index`, and `DecodeError`".to_owned(),
            "for bytes that the item's getters can't read.".to_owned(),
        ],
    );
    // An item of another offset type than its vector's is read through its
    // own reader, which `__getitem__()` creates over the item's bytes: one
    // item's read doesn't repay a call of the runtime's that would bound it
    // and read its fields in one, as `get_vector_fields()` does for all
    if is_fixed(schema, index) && schema.item_bounds(index) == ItemBounds::InPlace {
        writer.open("if index < 0:");
        writer.line("index += self._length");
        writer.dedent();
        writer.statement(
            &STYLE,
            "offset = ",
            &call(
                "self._reader.get_vector_item_offset",
                vec![text("self._position"), text("self._length"), text("index")],
            ),
            "",
        );
        writer.statement(
            &STYLE,
            "values = ",
            &call(
                "self._reader.get_fields",
                vec![text("offset"), text(format!("{table}._FIXED_FIELDS"))],
            ),
            "",
        );
        writer.open("if values is None:");
        writer.line(format!(
            "return {table}(self._reader, offset).field_values()"
        ));
        writer.dedent();
        writer.blank();
        return_converted(writer, schema, definition, "return ", "values");
    } else {
        writer.line("return self[index].field_values()");
    }
    writer.dedent();
}

/// Returns, after `prefix`, the values of a table of fixed size that
/// `TableReader.get_fields()` read into `values`, with each struct read from
/// its bytes
fn return_converted(
    writer: &mut CodeWriter,
    schema: &Schema,
    definition: &Definition,
    prefix: &str,
    values: &str,
) {
    if holds_struct(schema, definition, definition.fields.len()) {
        let mut reads = Reads::new(schema, Form::Values);
        let elements = reads.unpacked(definition, definition.fields.len(), values, &mut 0);
        writer.statement(&STYLE, prefix, &reads.tuple(&elements), "");
    } else {
        writer.line(format!("{prefix}{values}"));
    }
}

/// A message's `serialize_values()`, which writes it from its fields' values
/// in their order, as positional arguments, as `field_values()` returns them,
/// but a vector's as its items' values, as its view's `field_values()` returns
/// them
fn serialize_values(writer: &mut CodeWriter, schema: &Schema, index: usize) {
    let definition = schema.definition(index);
    let name = &definition.name;
    let names: Vec<String> = definition
        .fields
        .iter()
        .map(|field| parameter(field, &["writer"]))
        .collect();
    let parameters = values_parameters(schema, definition, &names);
    let has_vector = definition
        .fields
        .iter()
        .any(|field| matches!(field.field_type, FieldType::Vector(_)));

    // A message of only fixed fields is written whole in one call, into
    // bytes of its own
    let fixed = fixed_fields(schema, index);
    let whole = fixed > 0 && fixed == definition.fields.len();

    writer.line("@classmethod");
    let returned = if whole { "bytes" } else { "memoryview" };
    def_line(
        writer,
        "serialize_values",
        &parameters,
        &Annotation::Name(returned.to_owned()),
    );
    writer.indent();
    let mut docs = vec![format!(
        "Writes {} from every field's value, in their order, as",
        article(name)
    )];
    if has_vector {
        docs.extend([
            "`field_values()` returns them, but a vector's as its items' values, as its".to_owned(),
            "view's `field_values()` returns them".to_owned(),
        ]);
    } else {
        docs.push("`field_values()` returns them".to_owned());
    }
    docstring(writer, &docs);
    if whole {
        let arguments = fixed_value_arguments(definition, &names, fixed);
        let write = call("TableWriter.write_fields", arguments);
        writer.statement(&STYLE, "return ", &write, "");
        writer.dedent();
        return;
    }
    let arguments = vec![
        text(definition.fields.len().to_string()),
        text("cls._LAYOUT"),
    ];
    writer.statement(&STYLE, "writer = ", &call("TableWriter", arguments), "");

    // The leading fields of fixed size in one call, a string's as an argument
    // of its own, after the packed values
    if fixed > 0 {
        let arguments = fixed_value_arguments(definition, &names, fixed);
        writer.statement(&STYLE, "", &call("writer.set_fields", arguments), "");
    }
    for (index, field) in definition.fields.iter().enumerate().skip(fixed) {
        let value = names[index].clone();
        let position = text(index.to_string());
        let (method, arguments) = match field.field_type {
            FieldType::Scalar(Scalar::Bool) => (
                "set_uint8".to_owned(),
                vec![position, text(format!("1 if {value} else 0"))],
            ),
            FieldType::Scalar(scalar) => (
                format!("set_{}", scalar.name()),
                vec![position, text(value)],
            ),
            FieldType::Array(scalar) => (
                format!("set_{}_array", scalar.name()),
                vec![position, text(value)],
            ),
            FieldType::String => ("set_string".to_owned(), vec![position, text(value)]),
            FieldType::StringVector => {
                ("set_string_vector".to_owned(), vec![position, text(value)])
            }
            FieldType::Vector(item) => (
                "set_vector_tables".to_owned(),
                vec![
                    position,
                    text(format!("{}._FIXED_FIELDS", schema.definition(item).name)),
                    text(value),
                ],
            ),
            FieldType::Struct(_) | FieldType::StructArray(_) | FieldType::Table(_) => {
                unreachable!("messages of these fields have no serialize_values()")
            }
        };
        writer.statement(&STYLE, "", &call(format!("writer.{method}"), arguments), "");
    }
    writer.blank();
    writer.line("return writer.bytes()");
    writer.dedent();
}

/// The parameters of a message's `serialize_values()`, after `cls`: each
/// field's value by its parameter's name, and a vector's items' values,
/// positional only
fn values_parameters(schema: &Schema, definition: &Definition, names: &[String]) -> Vec<String> {
    let mut parameters = vec!["cls".to_owned()];
    for (field, name) in definition.fields.iter().zip(names) {
        let value_type = match field.field_type {
            FieldType::Vector(item) => {
                format!("Sequence[{}]", values_alias(schema.definition(item)).flat())
            }
            field_type => input_type(field_type, schema),
        };
        parameters.push(format!("{name}: {value_type}"));
    }
    parameters.push("/".to_owned());
    parameters
}

/// The arguments of a call that writes a message's first `count` fields
/// with its `FixedFields`, from their values by their parameters' `names`:
/// the `FixedFields`, the tuple of their values, and a string's after it
fn fixed_value_arguments(definition: &Definition, names: &[String], count: usize) -> Vec<Expr> {
    let has_string = definition.fields[count - 1].field_type == FieldType::String;
    let packed = tuple_expr(&names[..count - usize::from(has_string)]);
    let mut arguments = vec![text("cls._FIXED_FIELDS"), packed];
    if has_string {
        arguments.push(text(names[count - 1].clone()));
    }
    arguments
}

/// A struct of scalars' `read_values()`, `read_array_values()` and
/// `serialize_values()`, which read its values into tuples, as its `Struct`
/// unpacks them, and write it from them, without its dataclass
#[allow(clippy::too_many_lines)]
fn struct_values(
    writer: &mut CodeWriter,
    schema: &Schema,
    definition: &Definition,
    has_float16: bool,
) {
    let name = &definition.name;
    let types = value_types(schema, definition);
    let does_not_fit = call(
        "DecodeError.out_of_range",
        vec![
            text("offset"),
            text("cls.SIZE"),
            text("memoryview(data).nbytes"),
        ],
    );
    let not_contiguous = call(
        "TypeError",
        vec![text(format!(
            "\"{name} can't read a buffer that isn't C-contiguous\""
        ))],
    );

    writer.blank();
    writer.line("@classmethod");
    let parameters = ["cls", "data: Buffer", "offset: int = 0"].map(str::to_owned);
    def_line(
        writer,
        "read_values",
        &parameters,
        &tuple_annotation(types.clone()),
    );
    writer.indent();
    docstring(
        writer,
        &[
            format!(
                "Reads the values of {} at `offset` in `data`, in its fields'",
                article(name)
            ),
            "order, as `read()` reads them, and raises as it does".to_owned(),
        ],
    );
    writer.open("if offset < 0:");
    writer.statement(&STYLE, "raise ", &does_not_fit, "");
    writer.dedent();
    writer.blank();
    writer.open("try:");
    writer.line("return cls._STRUCT.unpack_from(data, offset)");
    writer.dedent();
    writer.open("except (error, OverflowError) as cause:");
    writer.statement(&STYLE, "raise ", &does_not_fit, " from cause");
    writer.dedent();
    writer.open("except BufferError as cause:");
    writer.statement(&STYLE, "raise ", &not_contiguous, " from cause");
    writer.dedent();
    writer.dedent();

    writer.blank();
    writer.line("@classmethod");
    let parameters = ["cls", "data: Buffer"].map(str::to_owned);
    let annotation = Annotation::Generic("list", vec![tuple_annotation(types.clone())]);
    def_line(writer, "read_array_values", &parameters, &annotation);
    writer.indent();
    docstring(
        writer,
        &[
            format!("Reads the values of the `{name}`s one after another in `data`, as"),
            "`read_array()` reads them, and raises as it does".to_owned(),
        ],
    );
    writer.open("try:");
    writer.line("return list(cls._STRUCT.iter_unpack(data))");
    writer.dedent();
    writer.open("except error as cause:");
    raise_partial_struct(writer);
    writer.dedent();
    writer.open("except BufferError as cause:");
    writer.statement(&STYLE, "raise ", &not_contiguous, " from cause");
    writer.dedent();
    writer.dedent();

    // The values are parameters, positional only, so that a field named
    // after the struct module's error, which the method catches, or the
    // runtime's float16_bits(), which it calls, takes another name, which
    // callers don't see
    let names: Vec<String> = definition
        .fields
        .iter()
        .map(|field| parameter(field, &["error", "float16_bits"]))
        .collect();
    let mut parameters = vec!["cls".to_owned()];
    for (name, value_type) in names.iter().zip(&types) {
        parameters.push(format!("{name}: {value_type}"));
    }
    parameters.push("/".to_owned());

    writer.blank();
    writer.line("@classmethod");
    let annotation = Annotation::Name("bytes".to_owned());
    def_line(writer, "serialize_values", &parameters, &annotation);
    writer.indent();
    docstring(
        writer,
        &[
            format!(
                "Returns the bytes of {} of these values, in its fields' order,",
                article(name)
            ),
            "as `read_values()` returns them.".to_owned(),
            String::new(),
            "Raises `ValueError` if a value doesn't fit its field's type.".to_owned(),
        ],
    );
    let values_do_not_fit = call(
        "ValueError",
        vec![text(format!("\"{name}'s values don't fit its fields\""))],
    );
    let values = definition
        .fields
        .iter()
        .zip(&names)
        .map(|(field, name)| match field.field_type {
            FieldType::Scalar(scalar) => packed_value(scalar, name.clone()),
            _ => unreachable!("only structs of scalars alone have values"),
        })
        .collect();
    let pack = call(format!("cls.{}.pack", packing_struct(has_float16)), values);
    writer.open("try:");
    writer.statement(&STYLE, "return ", &pack, "");
    writer.dedent();
    writer.open("except (error, OverflowError) as cause:");
    writer.statement(&STYLE, "raise ", &values_do_not_fit, " from cause");
    writer.dedent();
    writer.dedent();
}

/// A tuple of `values`, as Python writes one: with a comma after a sole value
fn tuple_flat(values: &[String]) -> String {
    match values {
        [value] => format!("({value},)"),
        _ => format!("({})", values.join(", ")),
    }
}

/// A tuple of `values`, which breaks over lines as a call's arguments do,
/// unless it's of one value
fn tuple_expr(values: &[String]) -> Expr {
    match values {
        [value] => text(format!("({value},)")),
        _ => call("", values.iter().map(text).collect()),
    }
}

/// Writes `prefix` + a tuple of `values`, broken over lines when it doesn't fit
fn tuple_statement(writer: &mut CodeWriter, prefix: &str, values: &[String]) {
    writer.statement(&STYLE, prefix, &tuple_expr(values), "");
}

/// Writes `prefix` + a list comprehension of an element and its `clause`, as
/// Ruff breaks it: on one line, or its contents on a line of their own, or
/// the element, which `write_element` writes, and the clause on lines of
/// their own
fn comprehension(
    writer: &mut CodeWriter,
    prefix: &str,
    element: &str,
    clause: &str,
    write_element: impl FnOnce(&mut CodeWriter),
) {
    let contents = format!("{element} {clause}");
    let line = format!("{prefix}[{contents}]");
    if writer.fits(&STYLE, &line) {
        writer.line(line);
        return;
    }

    writer.open(format!("{prefix}["));
    if writer.fits(&STYLE, &contents) {
        writer.line(contents);
    } else {
        write_element(writer);
        writer.line(clause);
    }
    writer.close("]");
}

/// A type annotation: a name, or a generic of type arguments, such as a tuple
/// of values, which Ruff breaks within its brackets when it doesn't fit, an
/// argument on each line, each broken in turn when it doesn't fit, and a
/// comma after each but a sole one
enum Annotation {
    Name(String),
    Generic(&'static str, Vec<Annotation>),
}

impl Annotation {
    fn flat(&self) -> String {
        match self {
            Self::Name(name) => name.clone(),
            Self::Generic(name, arguments) if arguments.is_empty() => format!("{name}[()]"),
            Self::Generic(name, arguments) => {
                let arguments: Vec<String> = arguments.iter().map(Self::flat).collect();
                format!("{name}[{}]", arguments.join(", "))
            }
        }
    }

    /// Writes `prefix` + the annotation + `suffix`, broken as Ruff breaks it
    fn write(&self, writer: &mut CodeWriter, prefix: &str, suffix: &str) {
        let line = format!("{prefix}{}{suffix}", self.flat());
        match self {
            Self::Generic(name, arguments)
                if !arguments.is_empty() && !writer.fits(&STYLE, &line) =>
            {
                writer.open(format!("{prefix}{name}["));
                let comma = if arguments.len() > 1 { "," } else { "" };
                for argument in arguments {
                    argument.write(writer, "", comma);
                }
                writer.close(format!("]{suffix}"));
            }
            _ => writer.line(line),
        }
    }
}

/// The annotation of a tuple of `types`
fn tuple_annotation(types: Vec<String>) -> Annotation {
    Annotation::Generic("tuple", types.into_iter().map(Annotation::Name).collect())
}

/// A method's `def` line, as Ruff breaks it: on one line, or with its
/// parameters on lines of their own, all on one when they fit, or one on
/// each, and a sole one with a comma, and then its return annotation, which
/// is broken in turn when it doesn't fit
fn def_line(writer: &mut CodeWriter, name: &str, parameters: &[String], annotation: &Annotation) {
    let together = parameters.join(", ");
    let line = format!("def {name}({together}) -> {}:", annotation.flat());
    if writer.fits(&STYLE, &line) {
        writer.line(line);
        return;
    }

    writer.open(format!("def {name}("));
    if parameters.len() > 1 && writer.fits(&STYLE, &together) {
        writer.line(together);
    } else {
        for parameter in parameters {
            writer.line(format!("{parameter},"));
        }
    }
    writer.dedent();

    annotation.write(writer, ") -> ", ":");
}

/// A value of a `TypedDict` of fields that `fields()` returns: an
/// expression, or a nested table's fields
enum DictValue {
    /// A value that breaks over lines as a call does
    Expr(Expr),
    Dict(Vec<(String, DictValue)>),
}

impl DictValue {
    fn flat(&self) -> String {
        match self {
            Self::Expr(expression) => expression.flat(),
            Self::Dict(entries) => {
                let entries: Vec<String> = entries
                    .iter()
                    .map(|(key, value)| format!("\"{key}\": {}", value.flat()))
                    .collect();
                format!("{{{}}}", entries.join(", "))
            }
        }
    }
}

/// Writes `prefix` + a dict + `suffix`, broken over lines as Ruff breaks it,
/// an entry on each line, when it doesn't fit
fn dict_statement(writer: &mut CodeWriter, prefix: &str, value: &DictValue) {
    dict_lines(writer, prefix, value, "");
}

fn dict_lines(writer: &mut CodeWriter, prefix: &str, value: &DictValue, suffix: &str) {
    let line = format!("{prefix}{}{suffix}", value.flat());
    match value {
        DictValue::Dict(entries) if !entries.is_empty() && !writer.fits(&STYLE, &line) => {
            writer.open(format!("{prefix}{{"));
            for (key, value) in entries {
                dict_lines(writer, &format!("\"{key}\": "), value, ",");
            }
            writer.close(format!("}}{suffix}"));
        }
        DictValue::Expr(expression) => writer.statement(&STYLE, prefix, expression, suffix),
        DictValue::Dict(_) => writer.line(line),
    }
}

fn getters(writer: &mut CodeWriter, schema: &Schema, definition: &Definition, is_root: bool) {
    for (index, field) in definition.fields.iter().enumerate() {
        // A scalar that may be missing returns its default rather than None,
        // so that its type stays the scalar's
        let default = match field.field_type {
            FieldType::Scalar(_) => field.default.map(python_literal),
            _ => None,
        };
        let read_type = value_type(field.field_type, schema);
        let returned = if field.may_be_missing() && default.is_none() {
            format!("{read_type} | None")
        } else {
            read_type
        };
        let mut docs = getter_docs(field);
        if let Some(default) = &default {
            if !docs.is_empty() {
                docs.push(String::new());
            }
            docs.extend(wrap(&format!(
                "`{default}` when the table doesn't hold it, as `{}()` tells",
                presence_method_name(field)
            )));
        }

        writer.blank();
        writer.open(format!(
            "def {}(self) -> {returned}:",
            identifier(&field.name)
        ));
        docstring(writer, &docs);

        // A field that may be missing is read from its offset once the
        // checks find it in the table; every other field as before
        let offset = offset_expression(is_root, index);
        let offset = if field.may_be_missing() {
            let missing = default.as_deref().unwrap_or("None");
            missing_checks(writer, definition.presence(index), is_root, offset, missing)
        } else {
            offset
        };

        match field.field_type {
            FieldType::Scalar(Scalar::Bool) => {
                return_bool(writer, &call("self._reader.get_uint8", vec![offset]));
            }
            FieldType::Scalar(scalar) => {
                let get = call(format!("self._reader.get_{}", scalar.name()), vec![offset]);
                writer.statement(&STYLE, "return ", &get, "");
            }
            // The bytes of an array of bools, in place, as an array of
            // uint8s' getter reads them
            FieldType::Array(Scalar::Bool) => {
                let get = call("self._reader.get_uint8_array", vec![offset]);
                writer.statement(&STYLE, "return ", &get, "");
            }
            FieldType::Array(scalar) => {
                let get = call(
                    format!("self._reader.get_{}_array", scalar.name()),
                    vec![offset],
                );
                writer.statement(&STYLE, "return ", &get, "");
            }
            FieldType::String => {
                writer.statement(
                    &STYLE,
                    "return ",
                    &call("self._reader.get_string", vec![offset]),
                    "",
                );
            }
            FieldType::Struct(index) => {
                let structure = &schema.definition(index).name;
                let bytes = call(
                    "self._reader.get_struct",
                    vec![offset, text(format!("{structure}.SIZE"))],
                );
                let read = call(format!("{structure}.read"), vec![bytes]);
                writer.statement(&STYLE, "return ", &read, "");
            }
            FieldType::Table(index) => {
                let read =
                    nested_reader(definition, schema.definition(index), "self._reader", offset);
                writer.statement(&STYLE, "return ", &read, "");
            }
            // The view of a vector, of strings or of tables, or of an array
            // of structs, which reads each item when it's asked for
            FieldType::StringVector | FieldType::StructArray(_) | FieldType::Vector(_) => {
                let view = value_type(field.field_type, schema);
                let read = call(view, vec![text("self._reader"), offset]);
                writer.statement(&STYLE, "return ", &read, "");
            }
        }
        writer.dedent();

        if default.is_some() {
            presence_method(writer, definition, index, field, is_root);
        }
    }
}

/// The name of the method that tells whether a table holds a scalar that may
/// be missing, `has_<field>()`, which the checker keeps every field from
fn presence_method_name(field: &Field) -> String {
    identifier(&format!("has_{}", field.name))
}

/// The method that tells whether the table holds a scalar that may be
/// missing, `has_<field>()`, whose getter returns its default otherwise
fn presence_method(
    writer: &mut CodeWriter,
    definition: &Definition,
    index: usize,
    field: &Field,
    is_root: bool,
) {
    writer.blank();
    writer.open(format!(
        "def {}(self) -> bool:",
        presence_method_name(field)
    ));
    docstring(
        writer,
        &[format!(
            "Whether the table holds `{}`",
            identifier(&field.name)
        )],
    );

    let presence = definition.presence(index);
    let since = presence.added.map(|added| since_condition(added, is_root));
    match (since, presence.checks_offset) {
        (Some(since), false) => writer.line(format!("return {}", since.present)),
        (since, true) => {
            if let Some(since) = since {
                writer.open(format!("if {}:", since.missing));
                writer.line("return False");
                writer.dedent();
                writer.blank();
            }
            let absent = if is_root { "0" } else { "self._position" };
            let offset = offset_expression(is_root, index);
            writer.statement(&STYLE, "return ", &offset, &format!(" != {absent}"));
        }
        (None, false) => unreachable!("a field that may be missing has a check"),
    }
    writer.dedent();
}

/// The checks before the read of a field that may be missing, which return
/// `missing` when the table doesn't hold it, as `presence` describes them.
/// A nested table's reader finds an absent field's offset at the table's own
/// position.
///
/// Returns the expression of the field's position after them: `offset`, the
/// read of it, or the local that a check read it into.
fn missing_checks(
    writer: &mut CodeWriter,
    presence: Presence,
    is_root: bool,
    offset: Expr,
    missing: &str,
) -> Expr {
    if let Some(added) = presence.added {
        writer.open(format!("if {}:", since_condition(added, is_root).missing));
        writer.line(format!("return {missing}"));
        writer.dedent();
        writer.blank();
    }

    if !presence.checks_offset {
        return offset;
    }

    writer.statement(&STYLE, "offset = ", &offset, "");
    let absent = if is_root { "0" } else { "self._position" };
    writer.open(format!("if offset == {absent}:"));
    writer.line(format!("return {missing}"));
    writer.dedent();
    writer.blank();

    text("offset")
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
            return SinceCondition {
                missing: format!("self._version < {since}"),
                present: format!("self._version >= {since}"),
            };
        }
        Added::Revision { end } if is_root => ("self._reader.root_offset(0)", end),
        Added::Revision { end } => (
            "self._reader.field_offset(self._position, 0) - self._position",
            end,
        ),
    };

    SinceCondition {
        missing: format!("{first} < {end}"),
        present: format!("{first} >= {end}"),
    }
}

/// A scalar's default as a Python literal: `True` or `False`, an integer,
/// or a float as `repr()` writes it but for an exponent's `+`, with a `.0`
/// where it has neither a fraction nor an exponent, so that it's a float
fn python_literal(value: ScalarValue) -> String {
    match value {
        ScalarValue::Bool(true) => "True".to_owned(),
        ScalarValue::Bool(false) => "False".to_owned(),
        ScalarValue::Integer(value) => value.to_string(),
        // The shortest digits that read back as the value, as repr()'s
        ScalarValue::Float(value) => format!("{value:?}"),
    }
}

/// The docstring of a field's getter: the schema's, and for an array of bools,
/// whose getter returns its bytes, what those hold, after a blank line when
/// the schema has one
fn getter_docs(field: &Field) -> Vec<String> {
    let mut docs = field.docs.clone();
    if field.field_type == FieldType::Array(Scalar::Bool) {
        if !docs.is_empty() {
            docs.push(String::new());
        }
        docs.push("A byte for each bool, which is true where it isn't 0".to_owned());
    }
    docs
}

/// The position of field `index`, in the root table or a nested one
fn offset_expression(is_root: bool, index: usize) -> Expr {
    if is_root {
        call("self._reader.root_offset", vec![text(index.to_string())])
    } else {
        call(
            "self._reader.field_offset",
            vec![text("self._position"), text(index.to_string())],
        )
    }
}

/// A docstring, with Markdown's code spans as reStructuredText's, and
/// backslashes and quotes escaped so that the text can't end the string
fn docstring(writer: &mut CodeWriter, docs: &[String]) {
    let docs: Vec<String> = docs
        .iter()
        .map(|line| {
            line.replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('`', "``")
        })
        .collect();
    match docs.as_slice() {
        [] => {}
        [line] => writer.line(format!("\"\"\"{line}\"\"\"")),
        [first, rest @ ..] => {
            writer.line(format!("\"\"\"{first}"));
            for line in rest {
                writer.line(line);
            }
            writer.line("\"\"\"");
        }
    }
}

/// A field has no end of its own. Its reader shares the parent's bytes,
/// with a new layout only when its offsets have another width: a
/// `TableReader` reads slots of one width, which it takes when it's
/// created, so that no getter chooses a width for each read. A nested table
/// of another offset type so costs a reader of its own, which then reads
/// its fields as any other does, its fixed fields in one call of
/// `get_fields()`.
fn nested_reader(parent: &Definition, nested: &Definition, reader: &str, offset: Expr) -> Expr {
    let source = if parent.offset_type() == nested.offset_type() {
        text(reader)
    } else {
        call(
            "TableReader",
            vec![
                text(format!("{reader}.bytes()")),
                text(format!("{}._LAYOUT", nested.name)),
            ],
        )
    };
    call(nested.name.clone(), vec![source, offset])
}

/// A `TableReader` of `data` in a message's layout, which `owner`, `self` or
/// `cls`, holds as `_LAYOUT`. The default layout is the reader's own
/// default, so the call leaves it out.
fn table_reader(layout: Layout, owner: &str) -> String {
    if layout.is_default() {
        "TableReader(data)".to_owned()
    } else {
        format!("TableReader(data, {owner}._LAYOUT)")
    }
}

/// The layout of a message, whose version is the class's `FORMAT_VERSION`
fn layout_expression(layout: Layout) -> Expr {
    if layout.is_default() {
        return text("TableLayout.DEFAULT");
    }

    let mut arguments = Vec::new();
    if layout.sized {
        arguments.push(text("sized=True"));
    }
    if layout.version.is_some() {
        arguments.push(text("version=FORMAT_VERSION"));
    }
    if layout.offset_type != OffsetType::Uint32 {
        arguments.push(text(format!(
            "offset_type=\"{}\"",
            layout.offset_type.name()
        )));
    }

    call("TableLayout", arguments)
}

fn identifier(name: &str) -> String {
    if KEYWORDS.contains(&name) || MEMBERS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_owned()
    }
}

/// The type that a field's getter returns
fn value_type(field_type: FieldType, schema: &Schema) -> String {
    match field_type {
        FieldType::Scalar(scalar) => scalar_type(scalar).to_owned(),
        // The bytes of an array of bools, which its getter reads in place
        FieldType::Array(Scalar::Bool) => "memoryview[int]".to_owned(),
        FieldType::Array(scalar) => format!("memoryview[{}]", scalar_type(scalar)),
        FieldType::String => "str".to_owned(),
        // A view of the strings, which reads each one when it's asked for
        FieldType::StringVector => "StringVector".to_owned(),
        FieldType::Struct(index) | FieldType::Table(index) => schema.definition(index).name.clone(),
        // Views, which read each item when it's asked for
        FieldType::Vector(index) => format!("{}Vector", schema.definition(index).name),
        FieldType::StructArray(index) => format!("{}Array", schema.definition(index).name),
    }
}

fn input_type(field_type: FieldType, schema: &Schema) -> String {
    match field_type {
        FieldType::Scalar(scalar) => scalar_type(scalar).to_owned(),
        // Bools, which the writer writes as bytes of 1 and 0
        FieldType::Array(Scalar::Bool) => "Iterable[bool]".to_owned(),
        FieldType::Array(scalar) => format!("Buffer | Iterable[{}]", scalar_type(scalar)),
        FieldType::String => "str".to_owned(),
        FieldType::StringVector => "Sequence[str]".to_owned(),
        // Structs are written from their dataclasses
        FieldType::Struct(index) => schema.definition(index).name.clone(),
        // Arrays of structs are written from any objects of their fields
        FieldType::StructArray(index) => {
            format!("Sequence[{}Fields]", schema.definition(index).name)
        }
        FieldType::Table(index) => format!("{}Fields", schema.definition(index).name),
        FieldType::Vector(index) => format!("Sequence[{}Fields]", schema.definition(index).name),
    }
}

/// Returns the bool that `read` reads from its byte, true when it isn't 0, in
/// parentheses when it doesn't fit on a line, as Ruff breaks a comparison
fn return_bool(writer: &mut CodeWriter, read: &Expr) {
    let line = format!("return {} != 0", read.flat());
    if writer.fits(&STYLE, &line) {
        writer.line(line);
    } else {
        writer.open("return (");
        writer.statement(&STYLE, "", read, " != 0");
        writer.close(")");
    }
}

const fn scalar_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "bool",
        Scalar::Float16 | Scalar::Float32 | Scalar::Float64 => "float",
        _ => "int",
    }
}

/// The `struct` module's format character, which is little-endian with `<`
///
/// `?` packs a bool's truth as 1 or 0, and unpacks any byte but 0 as `True`.
const fn struct_code(scalar: Scalar) -> char {
    match scalar {
        Scalar::Bool => '?',
        Scalar::Int8 => 'b',
        Scalar::Uint8 => 'B',
        Scalar::Int16 => 'h',
        Scalar::Uint16 => 'H',
        Scalar::Int32 => 'i',
        Scalar::Uint32 => 'I',
        Scalar::Int64 => 'q',
        Scalar::Uint64 => 'Q',
        Scalar::Float16 => 'e',
        Scalar::Float32 => 'f',
        Scalar::Float64 => 'd',
    }
}

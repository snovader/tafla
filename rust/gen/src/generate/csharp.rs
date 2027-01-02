//! C# for the runtime's namespace `Tafla`, one file per schema, of C# 14 for
//! .NET 10. Messages and tables are `readonly ref struct`s that read their
//! fields lazily through a `TableReader`, which reads a span of their bytes in
//! place, and are written from `readonly record struct`s of their fields, which a `TableSizer` counts and a `TableWriter`
//! then writes, nested tables and vector items in place. A message's
//! `Serialize()` encodes its own strings once, into the thread's
//! `StringScratch`, which gives the sizer their lengths, and copies them
//! into the table, and returns its fields' `SerializeCounted()` for strings
//! that may take more room than a scratch has. A `StringCursor` continues
//! the scratch with its vectors of strings, its own and those of its nested
//! tables and vectors' items, while they fit, which the nested tables that
//! hold them take in `AddTo()` and `WriteTo()` beside the sizer and the
//! writer. Its `SerializeTo()` writes it forward into the memory of a
//! caller's `IBufferWriter<byte>`, with a `BufferWriterTable`, taken with
//! room for the most bytes that it can take, so that each string is encoded
//! once, straight into the table, without a sizer. Structs are `readonly
//! record struct`s, read from and written into spans of their bytes with
//! `BinaryPrimitives`. Enums are C# `enum`s of their integer types, which
//! hold any integer of the type, as a field of an enum does, so that a field
//! of one reads and writes its integer with a cast, which costs nothing.
//!
//! The code names everything outside the schema in full, from `global::`, so
//! that no declaration of a schema can hide a name that it uses, and it never
//! names one of the schema's types where a property could hide it: within a
//! type of a definition's fields, as a static member's qualifier. It reads a
//! struct with its constructor, and an enum with a cast, whose types a
//! property can't hide, and writes the sizes and alignments of structs and
//! nested tables as numbers, so that a field may take the name of any
//! declaration but its own.
//!
//! A field that may be missing, optional or added `since` a version, reads as
//! C#'s missing value where a table lacks it: a string as `null`, a struct as
//! a `null` of its `Nullable<T>`, and a scalar as its default. Spans, views
//! and nested tables' readers are `ref struct`s, which can't be nullable, so
//! they read as empty, or as the default reader, as properties of every other
//! field read their values. Beside the scalars and `ref struct`s, a
//! `Has<Field>` property tells whether the table holds the field. An optional
//! field is nullable in its definition's fields, and left out when it's null.

use std::collections::BTreeMap;

use super::fixed::{ArrayTail, FixedPrefix, FixedSizes};
use super::prose::{FORMAT_VERSION_DOC, indefinite_article, length_error};
use super::room::{
    FieldRoom, VaryingRoom, has_varying_items, offsets_room, room_bytes, varying_items,
};
use super::strings::NestedStrings;
use super::writer::{CodeWriter, Style, call, text};
use super::{GeneratedFile, Options, version_mismatch};
use crate::model::{
    Added, Definition, Enum, Field, FieldType, ItemBounds, Kind, Layout, OffsetType, Scalar,
    ScalarValue, Schema,
};
use crate::naming::pascal_case;

/// The runtime's namespace, unless [`Options::runtime`] names another
const RUNTIME: &str = "Tafla";

const INDENT: &str = "    ";

/// The longest table that the generated code lays out itself, whose
/// positions an `int` holds, as spans of bytes count them
const MAX_LAID_OUT: usize = i32::MAX as usize;

/// Reserve both the ends and the tables together through this item size.
/// On .NET 10 separate reservations were faster for some wider tables.
const MAX_FIXED_VECTOR_ITEM: usize = 128;

/// Estimate the stores in a serializer's loops by counting one item and
/// its end per vector. On .NET 10 arm64, two 112-byte items were faster
/// in place. Two 128-byte items and eight 28-byte items benefited from
/// separate loops. This is a code size heuristic, independent of counts.
const SHARED_VECTOR_BYTES: usize = 256;

/// The most room that the runtime's `BufferWriterTable` asks a buffer writer
/// for, its `MaxRoom`, the most bytes of a .NET array
const BUFFER_WRITER_MAX_ROOM: u64 = 0x7FFF_FFC7;

/// Layout attributes and byte copies for arrays of structs
const INTEROP: &str = "global::System.Runtime.InteropServices";

/// Inlining gives a reader or writer the constant length of its caller's span.
const INLINE: &str = "[global::System.Runtime.CompilerServices.MethodImpl(global::System.Runtime.CompilerServices.MethodImplOptions.AggressiveInlining)]";

/// The standard library's little-endian reads and writes of scalars
const BINARY_PRIMITIVES: &str = "global::System.Buffers.Binary.BinaryPrimitives";

/// How the code breaks calls, one argument per line and the closing
/// parenthesis on a line of its own, as the runtime's code does. `dotnet
/// format` keeps the lines as they're broken.
const STYLE: Style = Style {
    width: 120,
    indent: INDENT,
    trailing_comma: false,
    hug_arguments: false,
    max_arguments_width: None,
};

/// The members that the generated types declare or inherit beside the
/// properties of the fields, which a property of the same name would clash
/// with or hide, so fields named after them take a `_` after their name:
/// those of `object`, the private `PrintMembers()` of a record, a message's
/// `FormatVersion`, `FirstVersion`, `VersionOf()` and `TableLayout`, the
/// `Serialize()`, `SerializeInto()`, `SerializeTo()` and `SerializeCounted()` of its fields, the
/// `AddTo()` and `WriteTo()` with which a table's fields are written in its parent, and a
/// message's in its counted bodies, a table's `MaxByteLength()`, or `PutTo()`, with which a
/// table of fields of fixed sizes is written whole, and a struct's `Size`, `Alignment`, `Write()` and `SerializeArray()`. A
/// field named after its own definition or its definition's fields takes one
/// too, since C# reserves a type's name for its constructors. `reserved.rs`
/// keeps declarations from taking the names of these members, which their
/// own types would declare. The `Has<Field>` properties, whose names depend
/// on the schema, take the `_` themselves, as `presence_member()` names them.
const MEMBERS: [&str; 24] = [
    "AddTo",
    "Alignment",
    "Equals",
    "Finalize",
    "FirstVersion",
    "FormatVersion",
    "GetHashCode",
    "GetType",
    "MaxByteLength",
    "MemberwiseClone",
    "PrintMembers",
    "PutTo",
    "ReferenceEquals",
    "Serialize",
    "SerializeArray",
    "SerializeCounted",
    "SerializeInto",
    "SerializeTo",
    "Size",
    "TableLayout",
    "ToString",
    "VersionOf",
    "Write",
    "WriteTo",
];

/// C#'s keywords, which a namespace's names take an `@` before, as a verbatim
/// identifier, and `global`, which would read as the alias of the global
/// namespace
const KEYWORDS: [&str; 78] = [
    "abstract",
    "as",
    "base",
    "bool",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "checked",
    "class",
    "const",
    "continue",
    "decimal",
    "default",
    "delegate",
    "do",
    "double",
    "else",
    "enum",
    "event",
    "explicit",
    "extern",
    "false",
    "finally",
    "fixed",
    "float",
    "for",
    "foreach",
    "global",
    "goto",
    "if",
    "implicit",
    "in",
    "int",
    "interface",
    "internal",
    "is",
    "lock",
    "long",
    "namespace",
    "new",
    "null",
    "object",
    "operator",
    "out",
    "override",
    "params",
    "private",
    "protected",
    "public",
    "readonly",
    "ref",
    "return",
    "sbyte",
    "sealed",
    "short",
    "sizeof",
    "stackalloc",
    "static",
    "string",
    "struct",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "uint",
    "ulong",
    "unchecked",
    "unsafe",
    "ushort",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
];

pub fn generate(
    schema: &Schema,
    stem: &str,
    header: &str,
    options: &Options,
) -> Vec<GeneratedFile> {
    let name = type_name_of(stem);
    let path = format!("{name}.cs");
    let namespace = options.package.as_ref().map_or(name, |package| {
        package
            .as_str()
            .split('.')
            .map(namespace_name)
            .collect::<Vec<_>>()
            .join(".")
    });
    let generator = Generator {
        schema,
        fixed: FixedSizes::new(schema, MAX_LAID_OUT),
        strings: NestedStrings::new(schema),
        runtime: format!("global::{}", options.runtime.as_deref().unwrap_or(RUNTIME)),
    };

    // The header that C#'s tools take as generated code, whose analyzers and
    // formatting they leave to the generator
    let mut writer = CodeWriter::new(INDENT);
    writer.line("// <auto-generated>");
    writer.line(format!("// {header}"));
    writer.line("// </auto-generated>");
    if schema.definitions.is_empty() && schema.enums.is_empty() {
        return vec![GeneratedFile {
            path,
            contents: writer.finish(),
        }];
    }

    writer.blank();
    // Code that a tool generates has nullable annotations only when it says so
    writer.line("#nullable enable");
    writer.line("#pragma warning disable CS1591 // Members that the schema doesn't document");
    writer.blank();
    writer.line(format!("namespace {namespace};"));

    for enumeration in &schema.enums {
        writer.blank();
        enum_declaration(&mut writer, enumeration);
    }

    for (index, definition) in schema.definitions.iter().enumerate() {
        writer.blank();
        match definition.kind {
            Kind::Message(layout) => {
                generator.message(&mut writer, definition, layout);
                writer.blank();
                generator.fields(&mut writer, index);
            }
            Kind::Table(_) => {
                generator.table(&mut writer, index);
                writer.blank();
                generator.fields(&mut writer, index);
            }
            Kind::Struct(_) => generator.structure(&mut writer, definition, schema.is_item(index)),
        }

        if schema.is_item(index) {
            writer.blank();
            if definition.is_struct() {
                struct_array_view(&mut writer, definition);
            } else {
                generator.vector_view(&mut writer, index);
            }
        }
    }

    vec![GeneratedFile {
        path,
        contents: writer.finish(),
    }]
}

/// How a table writes fixed vectors and the ends of their items.
#[derive(Clone, Copy)]
struct VectorWriters {
    shared: bool,
    offsets: OffsetType,
}

struct Generator<'a> {
    schema: &'a Schema,
    /// The byte length of each table whose fields' sizes the schema fixes,
    /// which the code writes whole rather than field by field
    fixed: FixedSizes,
    /// Which tables hold vectors of strings, which a message's `Serialize()`
    /// encodes into a scratch with a `StringCursor` as it sizes them
    strings: NestedStrings,
    /// The runtime's namespace from `global::`, which its types are named in
    runtime: String,
}

impl Generator<'_> {
    /// A type of the runtime, named in full
    fn runtime_type(&self, name: &str) -> String {
        format!("{}.{name}", self.runtime)
    }

    /// A message's reader, which reads its fields from bytes that it keeps
    fn message(&self, writer: &mut CodeWriter, definition: &Definition, layout: Layout) {
        let name = &definition.name;
        let table_layout = self.runtime_type("TableLayout");
        let decode_exception = self.runtime_type("DecodeException");

        summary(writer, &schema_docs(&definition.docs));
        open_block(writer, format!("public readonly ref struct {name}"));
        if let Some(version) = layout.version {
            summary(writer, &[format!("{FORMAT_VERSION_DOC}.")]);
            writer.line(format!("public const uint FormatVersion = {version};"));
            writer.blank();
        }
        if let Some(since) = layout.since {
            summary(
                writer,
                &[
                    "The first version of the format that the constructor reads, whose tables lack the fields that later"
                        .to_owned(),
                    "versions added.".to_owned(),
                ],
            );
            writer.line(format!("public const uint FirstVersion = {since};"));
            writer.blank();
        }
        writer.line(format!(
            "internal static readonly {table_layout} TableLayout = {};",
            self.layout_expression(layout)
        ));
        writer.blank();
        writer.line(format!(
            "private readonly {} _reader;",
            self.runtime_type("TableReader")
        ));
        let holds_version = definition.holds_version();
        if holds_version {
            writer.line("private readonly uint _version;");
        }
        writer.blank();

        self.constructor(writer, name, layout, holds_version);

        if layout.version.is_some() {
            writer.blank();
            summary(
                writer,
                &[
                    "Returns the format version in the header of <paramref name=\"bytes\"/>, without checking it, so that"
                        .to_owned(),
                    "an application can choose the reader of that version.".to_owned(),
                ],
            );
            writer.line(format!(
                "/// <exception cref=\"{decode_exception}\">The bytes don't hold the header.</exception>"
            ));
            writer.line("public static uint VersionOf(global::System.ReadOnlySpan<byte> bytes) =>");
            writer.indent();
            writer.line(format!(
                "new {}(bytes, TableLayout).{};",
                self.runtime_type("TableReader"),
                version_getter(layout)
            ));
            writer.dedent();
        }

        self.getters(writer, definition, true);
        writer.close("}");
    }

    /// A message's constructor, which checks a versioned message's version:
    /// that it's the message's own, or within the versions that it reads
    /// when it has a first version, which it then holds when the getters of
    /// the fields that later versions added need it
    fn constructor(
        &self,
        writer: &mut CodeWriter,
        name: &str,
        layout: Layout,
        holds_version: bool,
    ) {
        let decode_exception = self.runtime_type("DecodeException");

        summary(
            writer,
            &[format!(
                "Reads {} {} from <paramref name=\"bytes\"/>, in place, rather than copying them.",
                indefinite_article(name),
                cref(name)
            )],
        );
        if layout.reads_all_versions() {
            writer.line(format!(
                "/// <exception cref=\"{decode_exception}\">The bytes don't hold the header.</exception>"
            ));
        } else if layout.since.is_some() {
            writer.line(format!("/// <exception cref=\"{decode_exception}\">"));
            writer.line(
                "/// The bytes don't hold the header, or are in a format version before <see cref=\"FirstVersion\"/> or after",
            );
            writer.line("/// <see cref=\"FormatVersion\"/>.");
            writer.line("/// </exception>");
        } else if layout.version.is_some() {
            writer.line(format!(
                "/// <exception cref=\"{decode_exception}\">The bytes don't hold the header, or are in another format version.</exception>"
            ));
        }
        writer.line(format!(
            "public {name}(global::System.ReadOnlySpan<byte> bytes)"
        ));
        writer.line("{");
        writer.indent();
        let reader = self.runtime_type("TableReader");
        // The one-argument constructor lets the JIT see the default layout
        // when it inlines a getter, including the offset width. A message
        // of `uint8` or `uint16` offsets gives its layout, and its getters
        // choose the width of each offset and count as they read it. That
        // stays: a constant width for them would take a reader for each
        // offset type in the runtime, or the width as an argument of every
        // getter, on the path of `uint32` offsets too.
        if layout.is_default() {
            writer.line(format!("_reader = new {reader}(bytes);"));
        } else {
            writer.line(format!("_reader = new {reader}(bytes, TableLayout);"));
        }
        if layout.version.is_some() {
            writer.blank();
            let getter = version_getter(layout);
            if let Some(check) = layout.version_check() {
                writer.line(format!("var version = _reader.{getter};"));
                let condition = version_mismatch(check, "version", "FirstVersion", "FormatVersion");
                writer.line(format!("if ({condition})"));
                writer.line("{");
                writer.indent();
                writer.line(format!(
                    "throw {decode_exception}.UnsupportedVersion(version, FormatVersion);"
                ));
                writer.close("}");
                if holds_version {
                    writer.blank();
                    writer.line("_version = version;");
                }
            } else if holds_version {
                writer.line(format!("_version = _reader.{getter};"));
            } else {
                writer.line(format!("_ = _reader.{getter};"));
            }
        }
        writer.close("}");
    }

    /// A nested table's reader, which reads its fields at its position in
    /// its parent's reader
    fn table(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let reader = self.runtime_type("TableReader");

        summary(writer, &schema_docs(&definition.docs));
        open_block(writer, format!("public readonly ref struct {name}"));
        let offsets = definition.offset_type();
        let own_layout = self.schema.changes_offsets(index) || offsets != OffsetType::Uint32;
        if own_layout {
            writer.line(format!(
                "internal static readonly {} TableLayout = {};",
                self.runtime_type("TableLayout"),
                self.layout_expression(Layout::nested(offsets))
            ));
            writer.blank();
        }
        writer.line(format!("private readonly {reader} _reader;"));
        writer.line("private readonly int _position;");
        writer.blank();
        writer.line(format!("internal {name}({reader} reader, int position)"));
        writer.line("{");
        writer.indent();
        if own_layout {
            // The vector bounds the bytes before supplying this reader. A
            // table field can keep its parent's bytes and absolute position.
            // A table of `uint8` or `uint16` offsets makes its reader here
            // even under parents of its own offset type, since a vector's
            // view hands it a reader of the default layout. That stays: it
            // copies the span and the layout's three bytes, and there's no
            // call to save, as there is in the writer.
            writer.line(format!(
                "_reader = new {reader}(reader.Bytes, TableLayout);"
            ));
        } else {
            writer.line("_reader = reader;");
        }
        writer.line("_position = position;");
        writer.close("}");

        self.getters(writer, definition, false);
        writer.close("}");
    }

    /// The layout of a message, as an expression of the runtime's
    /// `TableLayout`
    fn layout_expression(&self, layout: Layout) -> String {
        let mut properties = Vec::new();
        if layout.sized {
            properties.push("Sized = true".to_owned());
        }
        if layout.version.is_some() {
            properties.push("Version = FormatVersion".to_owned());
        }
        if layout.offset_type != OffsetType::Uint32 {
            properties.push(format!(
                "OffsetType = {}.{}",
                self.runtime_type("OffsetType"),
                offset_type_name(layout.offset_type)
            ));
        }

        if properties.is_empty() {
            format!("{}.Default", self.runtime_type("TableLayout"))
        } else {
            format!("new() {{ {} }}", properties.join(", "))
        }
    }

    /// The properties that read a message's or table's fields, by their
    /// offsets from the root or from the table's position
    fn getters(&self, writer: &mut CodeWriter, definition: &Definition, is_root: bool) {
        for (index, field) in definition.fields.iter().enumerate() {
            let offset = if is_root {
                format!("_reader.RootOffset({index})")
            } else {
                format!("_reader.FieldOffset(_position, {index})")
            };

            writer.blank();
            if field.may_be_missing() {
                self.missing_getter(writer, definition, index, is_root, &offset);
                continue;
            }

            self.getter_docs(writer, field, None);
            expression_body(
                writer,
                &format!(
                    "public {} {}",
                    self.value_type(field),
                    member(&field.name, &definition.name)
                ),
                &self.read(field, &offset),
            );
        }
    }

    /// The expression that reads a field of `field_type` at `offset`, the
    /// expression of its position
    fn read(&self, field: &Field, offset: &str) -> String {
        match field.field_type {
            FieldType::StringVector => format!("_reader.GetStringVector({offset})"),
            FieldType::Scalar(Scalar::Bool) => format!("_reader.GetUInt8({offset}) != 0"),
            FieldType::Scalar(scalar) => to_enum(
                self.enum_name(field),
                format!("_reader.Get{}({offset})", method_name(scalar)),
            ),
            FieldType::Array(scalar) => {
                format!("_reader.Get{}Array({offset})", method_name(scalar))
            }
            FieldType::String => format!("_reader.GetString({offset})"),
            FieldType::Struct(index) => format!(
                "new(_reader.GetStruct({offset}, {}), 0)",
                self.struct_size(index)
            ),
            FieldType::StructArray(index) => format!(
                "new(_reader.GetStructArray({offset}, {}))",
                self.struct_size(index)
            ),
            FieldType::Table(_) => format!("new(_reader, {offset})"),
            FieldType::Vector(_) => format!("new(_reader.GetVector({offset}))"),
        }
    }

    /// The getter of field `index`, which may be missing from a table: it
    /// returns the field's missing value when the checks that
    /// [`Definition::presence()`] describes find the table without it, and reads it otherwise. A value that the table could hold
    /// too, a scalar's default or a `ref struct` that's empty, comes with the
    /// property that tells whether the table holds it.
    fn missing_getter(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        index: usize,
        is_root: bool,
        offset: &str,
    ) {
        let field = &definition.fields[index];
        let property = member(&field.name, &definition.name);
        let presence =
            has_presence_member(field.field_type).then(|| presence_member(&field.name, definition));
        let missing = self.missing_value(field, presence.as_deref());
        let absent = if is_root { "0" } else { "_position" };
        let checks = definition.presence(index);
        let since = checks.added.map(|added| since_condition(added, is_root));
        let checks_offset = checks.checks_offset;

        self.getter_docs(writer, field, Some(missing.docs));
        open_block(writer, format!("public {} {property}", missing.returned));
        open_block(writer, "get");
        if let Some(since) = &since {
            open_block(writer, format!("if ({})", since.missing));
            writer.line(format!("return {};", missing.value));
            writer.close("}");
            writer.blank();
        }
        let position = if checks_offset {
            writer.line(format!("var offset = {offset};"));
            open_block(writer, format!("if (offset == {absent})"));
            writer.line(format!("return {};", missing.value));
            writer.close("}");
            writer.blank();
            "offset"
        } else {
            offset
        };
        writer.line(format!("return {};", self.read(field, position)));
        writer.close("}");
        writer.close("}");

        let Some(presence) = presence else {
            return;
        };
        let mut conditions = Vec::new();
        if let Some(since) = since {
            conditions.push(since.present);
        }
        if checks_offset {
            conditions.push(format!("{offset} != {absent}"));
        }
        writer.blank();
        presence_property(writer, &presence, &property, &conditions.join(" && "));
    }

    /// What the getter of a field that may be missing returns when the table
    /// doesn't hold it: its type, its value and their documentation, which
    /// names `presence`, the property that tells whether the table holds it,
    /// if the field has one
    fn missing_value(&self, field: &Field, presence: Option<&str>) -> MissingValue {
        let told = presence.map_or_else(String::new, |presence| {
            format!(", as <see cref=\"{presence}\"/> tells")
        });

        match field.field_type {
            FieldType::Scalar(scalar) => {
                let default = field
                    .default
                    .expect("a scalar that may be missing has a default");
                // An enum's default is a value of the enum, cast from its
                // integer, which C# converts implicitly only from 0
                let value = match self.enum_name(field) {
                    Some(name) => format!("({name})({})", literal(default, scalar)),
                    None => literal(default, scalar),
                };
                MissingValue {
                    returned: self.value_type(field),
                    docs: format!("<c>{value}</c> when the table doesn't hold it{told}."),
                    value,
                }
            }
            FieldType::String | FieldType::Struct(_) => MissingValue {
                returned: format!("{}?", self.value_type(field)),
                value: "null".to_owned(),
                docs: "Null when the table doesn't hold it.".to_owned(),
            },
            FieldType::Table(_) => MissingValue {
                returned: self.value_type(field),
                value: "default".to_owned(),
                docs: format!(
                    "The default reader, whose reads throw a {}, when the table doesn't hold it{told}.",
                    cref(&self.runtime_type("DecodeException"))
                ),
            },
            FieldType::Array(_)
            | FieldType::StringVector
            | FieldType::StructArray(_)
            | FieldType::Vector(_) => MissingValue {
                returned: self.value_type(field),
                value: "default".to_owned(),
                docs: format!("Empty when the table doesn't hold it{told}."),
            },
        }
    }

    /// A getter's documentation: the field's, what it returns when the table
    /// doesn't hold it, when it may be missing, and for a vector, a vector of
    /// strings or an array of structs, that the getter returns a view whose
    /// items are read when they're asked for, and for an array of bools, that
    /// it returns their bytes
    fn getter_docs(&self, writer: &mut CodeWriter, field: &Field, missing: Option<String>) {
        let mut docs = schema_docs(&field.docs);
        if let Some(missing) = missing {
            if !docs.is_empty() {
                docs.push(String::new());
            }
            docs.push(missing);
        }
        let (note, exception) = match field.field_type {
            FieldType::Vector(_) => (
                format!(
                    "Views the items, reading each one when it's asked for, so that an item whose bytes are corrupt throws a {} when it's read, rather than here.",
                    cref(&self.runtime_type("DecodeException"))
                ),
                Some("The vector's count or the ends of its items don't lie within the bytes."),
            ),
            FieldType::StructArray(_) => (
                "Views the structs in place, reading each one when it's asked for.".to_owned(),
                Some("The array's count or its structs don't lie within the bytes."),
            ),
            FieldType::Array(Scalar::Bool) => (
                "A byte for each bool, which is true where it isn't 0".to_owned(),
                None,
            ),
            FieldType::StringVector => (
                format!(
                    "Views the strings, reading each one when it's asked for, so that a string whose bytes are corrupt throws a {} when it's read, rather than here.",
                    cref(&self.runtime_type("DecodeException"))
                ),
                Some("The vector's count or the ends of its strings don't lie within the bytes."),
            ),
            _ => {
                summary(writer, &docs);
                return;
            }
        };

        if !docs.is_empty() {
            docs.push(String::new());
        }
        docs.push(note);
        summary(writer, &docs);
        if let Some(exception) = exception {
            writer.line(format!(
                "/// <exception cref=\"{}\">{exception}</exception>",
                self.runtime_type("DecodeException")
            ));
        }
    }

    /// The fields of a message or table, a `readonly record struct` with a
    /// required property of each field, but a nullable one of each optional
    /// field, which `null` leaves out, and the methods that write them: a
    /// message's `Serialize()` and `SerializeInto()`, and a table's `AddTo()`
    /// and `WriteTo()`, which its parent calls
    fn fields(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;

        summary(
            writer,
            &[format!(
                "The fields of {} {}, to write.",
                indefinite_article(name),
                cref(name)
            )],
        );
        open_block(
            writer,
            format!("public readonly record struct {name}Fields"),
        );
        for (index, field) in definition.fields.iter().enumerate() {
            if index > 0 {
                writer.blank();
            }

            let input = self.input_type(field);
            let property = member(&field.name, name);
            if !field.optional {
                summary(writer, &schema_docs(&field.docs));
                writer.line(format!(
                    "public required {input} {property} {{ get; init; }}"
                ));
                continue;
            }

            // An empty ReadOnlyMemory is its default, so only null tells it
            // from an empty array, vector or array of structs
            let mut docs = schema_docs(&field.docs);
            if !docs.is_empty() {
                docs.push(String::new());
            }
            docs.push(match field.field_type {
                FieldType::Array(_) | FieldType::StructArray(_) | FieldType::Vector(_) => {
                    "Left out of the table when it's null, rather than when it's empty.".to_owned()
                }
                _ => "Left out of the table when it's null.".to_owned(),
            });
            summary(writer, &docs);
            writer.line(format!("public {input}? {property} {{ get; init; }}"));
        }
        writer.blank();

        match definition.kind {
            Kind::Message(layout) => self.serialize(writer, definition, layout),
            Kind::Table(_) => match self.fixed.table(index) {
                Some(size) => self.put_to(writer, index, size),
                None => self.add_to_and_write_to(writer, index),
            },
            Kind::Struct(_) => unreachable!("structs are their own fields"),
        }
        if let Some(vectors) = self.shared_vectors(definition) {
            for (table, size) in vectors.collect::<BTreeMap<_, _>>() {
                writer.blank();
                self.vector_writer(writer, table, size, definition.offset_type());
            }
        }
        writer.close("}");
    }

    /// A message's `Serialize()` into new bytes and `SerializeInto()` the
    /// caller's
    fn serialize(&self, writer: &mut CodeWriter, definition: &Definition, layout: Layout) {
        let name = &definition.name;
        let whole = self.whole_message(definition);
        // A message of only fields of fixed sizes, which it writes whole, has
        // a constant length within its offset type
        let constant = whole.as_ref().is_some_and(|whole| whole.string.is_none());
        let build_exception = format!(
            "/// <exception cref=\"{}\">The message is {}.</exception>",
            self.runtime_type("BuildException"),
            length_error(definition, &self.fixed, layout.offset_type.name())
        );

        summary(
            writer,
            &[format!(
                "Writes {} {} with every field into new bytes of its length.",
                indefinite_article(name),
                cref(name)
            )],
        );
        if !constant {
            writer.line(&build_exception);
        }
        writer.line("public byte[] Serialize()");
        writer.line("{");
        writer.indent();
        let strings = EncodedStrings::of(definition);
        let cursor = self.message_cursor(definition, false);
        let counted = self.message_cursor(definition, true);
        // A message with strings of its own that isn't written whole writes
        // them in `SerializeInto()` and in `SerializeCounted()` alike, with
        // the same sizer and writer, which add and write its fields in its
        // `AddTo()` and `WriteTo()`
        let split = !strings.is_empty() && whole.is_none();
        if !strings.is_empty() {
            self.serialize_encoded(
                writer,
                definition,
                layout,
                whole.as_ref(),
                &strings,
                cursor.as_ref(),
            );
        } else if let Some(cursor) = &cursor {
            self.serialize_nested(writer, definition, cursor);
        } else {
            match &whole {
                Some(whole) => {
                    self.serialize_whole(writer, definition, layout, whole, WholeInto::New);
                }
                None => self.serialize_body(writer, definition, false, None),
            }
        }
        writer.close("}");
        writer.blank();

        let exception = (!constant).then_some(build_exception.as_str());
        self.serialize_into(writer, definition, exception, split, counted.as_ref());
        writer.blank();

        self.serialize_to(
            writer,
            definition,
            layout,
            whole.as_ref(),
            exception,
            counted.as_ref(),
        );

        if !strings.is_empty() {
            writer.blank();
            self.serialize_counted(
                writer,
                definition,
                layout,
                whole.as_ref(),
                exception,
                counted.as_ref(),
            );
        }
        if split {
            writer.blank();
            self.message_add_to_and_write_to(writer, definition, counted.as_ref());
        }

        if let Some(prefix) = self.message_prefix(definition) {
            writer.blank();
            summary(
                writer,
                &["Writes the leading fixed fields and their offsets.".to_owned()],
            );
            // The caller knows the exact span length. Inlining lets the JIT
            // remove the bounds checks at each position. With 8–32 doubles
            // before an array and a string, the hint saved 10–16% and
            // reduced the total code of the writers on .NET 10 and 11 arm64.
            writer.line(INLINE);
            open_block(
                writer,
                "private void PutTo(global::System.Span<byte> bytes)",
            );
            Self::write_prefix(writer, definition, &prefix);
            writer.close("}");
        }
    }

    /// The first fixed fields of a message, which its sizer and writer take
    /// together: at least two, as one field saves no writer call. A message
    /// that `Serialize()` and `SerializeTo()` write whole, without a sizer
    /// and a writer, has them for its `SerializeInto()`.
    fn message_prefix(&self, definition: &Definition) -> Option<FixedPrefix> {
        if !matches!(definition.kind, Kind::Message(_)) {
            return None;
        }
        let prefix = self.fixed.prefix(self.schema, definition)?;
        (prefix.positions().len() >= 2 && prefix.fits(MAX_LAID_OUT)).then_some(prefix)
    }

    /// A message's `SerializeInto()` the caller's bytes, which throws the
    /// `build_exception` when its length isn't constant, with the body that
    /// [`Self::serialize_split`] writes when its strings are counted in
    /// `SerializeCounted()` too
    fn serialize_into(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        build_exception: Option<&str>,
        split: bool,
        cursor: Option<&Cursor>,
    ) {
        let name = &definition.name;
        summary(
            writer,
            &[
                format!(
                    "Writes {} {} with every field into the start of <paramref name=\"bytes\"/>, as",
                    indefinite_article(name),
                    cref(name)
                ),
                "<see cref=\"Serialize\"/> writes it into new bytes, and returns its length. The bytes needn't be zero,"
                    .to_owned(),
                "and those after the message keep their values. The caller owns them: writing into them again, as the"
                    .to_owned(),
                "next message does, overwrites this one, and what a reader of them reads.".to_owned(),
            ],
        );
        writer.line(
            "/// <returns>The number of bytes that hold the message, from the start of <paramref name=\"bytes\"/>.</returns>",
        );
        writer.line(
            "/// <exception cref=\"global::System.ArgumentException\">The bytes are shorter than the message, before any of them is written.</exception>",
        );
        if let Some(build_exception) = build_exception {
            writer.line(build_exception);
        }
        writer.line("public int SerializeInto(byte[] bytes)");
        writer.line("{");
        writer.indent();
        self.counted_cursor(writer, cursor);
        if split {
            self.serialize_split(writer, definition, true, cursor);
        } else {
            self.serialize_body(writer, definition, true, cursor);
        }
        writer.close("}");
    }

    /// The body of a message's `SerializeInto()` or, not `into` the caller's
    /// bytes, `SerializeCounted()`: the sizer and the writer, which its
    /// `AddTo()` and `WriteTo()` add and write the fields with, and what the
    /// method returns. The body has no branch, since one gives a method data
    /// for the JIT's dynamic PGO, which made it inline the nested tables'
    /// `AddTo()` and `WriteTo()` into `SerializeInto()` and slowed it.
    fn serialize_split(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        into: bool,
        cursor: Option<&Cursor>,
    ) {
        let strings = if cursor.is_some() {
            ", ref strings"
        } else {
            ""
        };
        self.new_sizer(writer, definition);
        writer.line(format!("AddTo(ref sizer{strings});"));
        writer.blank();

        create_writer(writer, into);
        writer.line(format!("WriteTo(ref writer{strings});"));
        writer.blank();
        return_written(writer, into);
    }

    /// The private `AddTo()` and `WriteTo()` of a message that
    /// [`Self::serialize_split`] writes, which add its fields to its sizer
    /// and write them with its writer, counting its strings, as a table's add
    /// and write its fields in its parent
    fn message_add_to_and_write_to(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        cursor: Option<&Cursor>,
    ) {
        let name = &definition.name;
        let parameter = if cursor.is_some() {
            format!(", ref {} strings", self.runtime_type("StringCursor"))
        } else {
            String::new()
        };

        summary(
            writer,
            &[format!(
                "Adds the fields of {} {} to its sizer, counting its strings.",
                indefinite_article(name),
                cref(name)
            )],
        );
        writer.line(format!(
            "private void AddTo(ref {} sizer{parameter})",
            self.runtime_type("TableSizer")
        ));
        writer.line("{");
        writer.indent();
        self.sizes(writer, definition, &[], cursor);
        writer.close("}");
        writer.blank();

        summary(
            writer,
            &[format!(
                "Writes the fields of {} {} with its writer, encoding its strings.",
                indefinite_article(name),
                cref(name)
            )],
        );
        writer.line(format!(
            "private void WriteTo(ref {} writer{parameter})",
            self.runtime_type("TableWriter")
        ));
        writer.line("{");
        writer.indent();
        self.writes(writer, definition, &[], cursor, "strings");
        writer.close("}");
    }

    /// The cursor of a message's vectors of strings: its own, and those of
    /// its nested tables and vectors of tables. It has none when it holds no
    /// vector of strings. A `counted` body, which counts every string, adds
    /// and writes the message's own vectors of strings with its sizer and
    /// writer, and has a cursor only for its tables, whose `AddTo()` and
    /// `WriteTo()` take one.
    fn message_cursor(&self, definition: &Definition, counted: bool) -> Option<Cursor> {
        definition
            .fields
            .iter()
            .any(|field| match field.field_type {
                FieldType::String => false,
                FieldType::StringVector => !counted,
                field_type => self.strings.field(field_type),
            })
            .then_some(Cursor { vectors: !counted })
    }

    /// The local `strings` of a body that counts every string and encodes it
    /// into the table: a cursor without a scratch, which the nested tables'
    /// `AddTo()` and `WriteTo()` take
    fn counted_cursor(&self, writer: &mut CodeWriter, cursor: Option<&Cursor>) {
        if cursor.is_some() {
            writer.line(format!(
                "var strings = default({});",
                self.runtime_type("StringCursor")
            ));
        }
    }

    /// The body of the `Serialize()` of a message that has no strings of its
    /// own, but holds vectors of strings: the cursor encodes them into the
    /// thread's scratch as the sizer adds them, while they fit in it, and the
    /// writer copies them from there, so that no string is read twice. It
    /// rents the scratch only once one fits. Those that don't are counted and
    /// encoded into the table, so the message needs no other method for them.
    fn serialize_nested(&self, writer: &mut CodeWriter, definition: &Definition, cursor: &Cursor) {
        writer.line(
            "// The strings are encoded once, into the thread's scratch, and copied into the table",
        );
        writer.line(format!(
            "var strings = {}.Lazy();",
            self.runtime_type("StringCursor")
        ));
        self.serialize_sized(
            writer,
            definition,
            false,
            &[],
            Some(cursor),
            Some("strings"),
        );
    }

    /// The `SerializeCounted()` of a message with strings of its own, which
    /// its `Serialize()` returns when they may take more room than a scratch
    /// has: it counts each string's UTF-8 for the table's length and then
    /// encodes it into the table, as `SerializeInto()` does. It's a method
    /// of its own, which the JIT is told not to inline, so that the code of
    /// `Serialize()` holds only the path that nearly every message takes.
    fn serialize_counted(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        layout: Layout,
        whole: Option<&WholeMessage>,
        build_exception: Option<&str>,
        cursor: Option<&Cursor>,
    ) {
        let name = &definition.name;
        summary(
            writer,
            &[
                format!(
                    "Writes {} {} as <see cref=\"Serialize\"/> does, when its strings may take more room than a",
                    indefinite_article(name),
                    cref(name)
                ),
                format!(
                    "{} has: each string's UTF-8 is counted, for the message's length, and then encoded",
                    cref(&self.runtime_type("StringScratch"))
                ),
                "into its bytes.".to_owned(),
            ],
        );
        if let Some(build_exception) = build_exception {
            writer.line(build_exception);
        }
        writer.line(
            "[global::System.Runtime.CompilerServices.MethodImpl(global::System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]",
        );
        writer.line("private byte[] SerializeCounted()");
        writer.line("{");
        writer.indent();
        self.counted_cursor(writer, cursor);
        match whole {
            Some(whole) => self.serialize_whole(writer, definition, layout, whole, WholeInto::New),
            None => self.serialize_split(writer, definition, false, cursor),
        }
        writer.close("}");
    }

    /// A message's `SerializeTo()`, which writes it into the memory of a
    /// caller's `IBufferWriter<byte>`, taken with room for the most bytes
    /// that the message can take, and advances the buffer writer past it:
    /// forward, field by field, with each string encoded once, straight into
    /// the table, without a sizer, or at positions that the generator works
    /// out, as `Serialize()` writes a message whole. Its nested tables'
    /// vectors of strings are written with a `cursor` without a scratch, as
    /// `SerializeInto()` writes them. A message whose room is more than an
    /// array's is written by `Serialize()`, and copied.
    fn serialize_to(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        layout: Layout,
        whole: Option<&WholeMessage>,
        build_exception: Option<&str>,
        cursor: Option<&Cursor>,
    ) {
        let name = &definition.name;
        let table = self.runtime_type("BufferWriterTable");
        let fields = definition.fields.len();

        Self::serialize_to_docs(writer, name, &table);
        if let Some(build_exception) = build_exception {
            writer.line(build_exception);
        }
        open_block(
            writer,
            "public int SerializeTo(global::System.Buffers.IBufferWriter<byte> bufferWriter)",
        );

        let offset_type = self.offset_type(layout);
        let (fixed, terms) = match whole {
            Some(whole) => match &whole.string {
                // The string's room holds its count
                Some(string) => (
                    room_bytes(whole.prefix.end()),
                    vec![format!(
                        "{}.Room({string}, {offset_type})",
                        self.runtime_type("StringScratch")
                    )],
                ),
                None => (room_bytes(whole.length), Vec::new()),
            },
            None => self.rooms(definition, layout.header_size(), layout.offset_type),
        };
        // A message whose fixed bytes alone are more than an array's room is
        // always written into new bytes
        if fixed > BUFFER_WRITER_MAX_ROOM {
            writer.line(format!("return {table}.Write(bufferWriter, Serialize());"));
            writer.close("}");
            return;
        }

        let loops = whole.is_none() && has_varying_items(&self.fixed, definition);
        let room = if terms.is_empty() && !loops {
            fixed.to_string()
        } else {
            let mut sum_terms = vec![format!("{fixed}L")];
            sum_terms.extend(terms);
            sum(writer, "var room = ", &sum_terms);
            if loops {
                self.room_loops(writer, definition);
                writer.blank();
            }
            open_block(writer, format!("if (room > {table}.MaxRoom)"));
            writer.line(
                "// A message whose room is more than an array's is written into new bytes, and copied",
            );
            writer.line(format!("return {table}.Write(bufferWriter, Serialize());"));
            writer.close("}");
            writer.blank();
            "room".to_owned()
        };

        writer.line(format!("var table = {table}.Get(bufferWriter, {room});"));
        if let Some(whole) = whole {
            self.serialize_whole(writer, definition, layout, whole, WholeInto::BufferWriter);
        } else {
            self.counted_cursor(writer, cursor);
            writer.line(format!(
                "var writer = table.CreateWriter({fields}, {name}.TableLayout);"
            ));
            self.writes(writer, definition, &[], cursor, "strings");
            writer.blank();
            writer.line(format!(
                "return table.Finish(in writer, {fields}, {name}.TableLayout);"
            ));
        }
        writer.close("}");
    }

    /// The documentation of a message's `SerializeTo()`
    fn serialize_to_docs(writer: &mut CodeWriter, name: &str, table: &str) {
        summary(
            writer,
            &[
                format!(
                    "Writes {} {} with every field into the memory that <paramref name=\"bufferWriter\"/> gives,",
                    indefinite_article(name),
                    cref(name)
                ),
                "and advances it past the message, as <see cref=\"Serialize\"/> writes it into new bytes.".to_owned(),
            ],
        );
        writer.line("/// <remarks>");
        for line in [
            "It asks the buffer writer for the most bytes that the message can take, by the lengths of its".to_owned(),
            "strings and arrays, 3 bytes for each UTF-16 code unit of a string, and writes the message into".to_owned(),
            format!(
                "them, with a {}, without counting the strings. A message whose room is",
                cref(table)
            ),
            format!("more than <see cref=\"{table}.MaxRoom\"/> bytes is written by <see cref=\"Serialize\"/>, and copied."),
            "A buffer writer that can't give the room, such as one of a fixed buffer that's nearly full,".to_owned(),
            "throws as its <c>GetMemory()</c> does, even for a message that its memory would hold, which".to_owned(),
            "<see cref=\"Serialize\"/> writes. A <c>PipeWriter</c> gives a message whose room is more than".to_owned(),
            "what's left of its block a block of its own, of the room rounded up to a power of 2.".to_owned(),
            "The buffer writer isn't advanced when the message is too long, or its fields are invalid.".to_owned(),
        ] {
            writer.line(format!("/// {line}"));
        }
        writer.line("/// </remarks>");
        writer.line(
            "/// <returns>The message's length, by which the buffer writer advanced.</returns>",
        );
        writer.line(
            "/// <exception cref=\"global::System.ArgumentNullException\"><paramref name=\"bufferWriter\"/> is null.</exception>",
        );
        writer.line(
            "/// <exception cref=\"global::System.ArgumentException\">The buffer writer returned memory of fewer bytes than it was asked for, which <see cref=\"global::System.Buffers.IBufferWriter{T}\"/> doesn't allow, and isn't advanced.</exception>",
        );
    }

    /// The most bytes that a table's fields take, with its `header` bytes
    /// and its offsets, with counts, ends and offsets of `offset_type`: the
    /// bytes of fields of fixed sizes, and the most padding of its arrays
    /// and nested tables, which it returns as a number, and the terms of the
    /// fields whose sizes vary, each a `long`. A string's term is the
    /// runtime's `StringScratch.Room()`, which counts its count. An optional
    /// field's fixed bytes are counted whether it's present or not, and its
    /// term is 0 when it's null. The items of vectors of tables of varying
    /// sizes are added by [`Self::room_loops`].
    fn rooms(
        &self,
        definition: &Definition,
        header: usize,
        offset_type: OffsetType,
    ) -> (u64, Vec<String>) {
        let scratch = self.runtime_type("StringScratch");
        let width = offset_type.size();
        let runtime_offset_type = format!(
            "{}.{}",
            self.runtime_type("OffsetType"),
            offset_type_name(offset_type)
        );
        let mut fixed = offsets_room(header, definition.fields.len(), width);
        let mut terms = Vec::new();
        for field in &definition.fields {
            let property = member(&field.name, &definition.name);
            let value = if field.optional {
                present(field.field_type, &property)
            } else {
                property.clone()
            };
            let room = FieldRoom::of(self.schema, &self.fixed, field, width);
            fixed = fixed.saturating_add(room.fixed);
            let term = match room.varying {
                VaryingRoom::None => None,
                VaryingRoom::String { .. } => {
                    Some(format!("{scratch}.Room({value}, {runtime_offset_type})"))
                }
                VaryingRoom::StringVector => Some(format!(
                    "{scratch}.VectorRoom({value}.Span, {runtime_offset_type})"
                )),
                VaryingRoom::Elements { size: stride } | VaryingRoom::Items { stride } => {
                    Some(times(stride, &format!("{value}.Length")))
                }
                VaryingRoom::Table(_) => Some(format!("{value}.MaxByteLength()")),
            };
            if let Some(term) = term {
                terms.push(if field.optional {
                    format!("({property} is null ? 0 : {term})")
                } else {
                    term
                });
            }
        }

        (fixed, terms)
    }

    /// The loops that add the rooms of the items of a table's vectors of
    /// tables whose sizes vary to its `room`
    fn room_loops(&self, writer: &mut CodeWriter, definition: &Definition) {
        for field in &definition.fields {
            if varying_items(&self.fixed, field.field_type).is_none() {
                continue;
            }

            let property = member(&field.name, &definition.name);
            let value = if field.optional {
                open_block(writer, format!("if ({property} is not null)"));
                present(field.field_type, &property)
            } else {
                property
            };
            open_block(
                writer,
                format!("foreach (ref readonly var item in {value}.Span)"),
            );
            writer.line("room += item.MaxByteLength();");
            writer.close("}");
            if field.optional {
                writer.close("}");
            }
        }
    }

    /// The layout of a message that `Serialize()` writes whole, when its
    /// fields' sizes are all fixed but for a string after them, and their
    /// positions lie within its offset type, as they do unless the message is
    /// always too long for it. A message with an optional field has no
    /// positions of its own, since a writer may leave the field out.
    fn whole_message(&self, definition: &Definition) -> Option<WholeMessage> {
        let prefix = self.fixed.prefix(self.schema, definition)?;
        let length = prefix.whole(MAX_LAID_OUT)?;
        let string = prefix.has_string().then(|| {
            member(
                &definition.fields[definition.fields.len() - 1].name,
                &definition.name,
            )
        });
        Some(WholeMessage {
            prefix,
            length,
            string,
        })
    }

    /// A message's method that writes it whole, each field and its offset at
    /// a position that the generator works out, without a sizer and a
    /// writer: its `Serialize()`, into the bytes that the runtime's
    /// `TableWriter.CreateTableBytes()` returns with the header, or its
    /// `SerializeTo()`, into a `BufferWriterTable`, which writes the header
    /// last
    fn serialize_whole(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        layout: Layout,
        whole: &WholeMessage,
        into: WholeInto,
    ) {
        self.whole_bytes(writer, definition, layout, whole, into);
        writer.blank();

        Self::write_offsets(writer, &whole.prefix, whole.prefix.whole_positions());
        Self::write_fields(writer, definition, &whole.prefix);
        if let Some(property) = &whole.string {
            self.whole_string(writer, layout, property, whole.prefix.end(), into);
        }
        writer.blank();
        if into == WholeInto::BufferWriter {
            // The string, encoded straight into the table, ends it
            let length = if whole.string.is_some() {
                "end".to_owned()
            } else {
                whole.length.to_string()
            };
            writer.line(format!(
                "return table.Finish({}, {}.TableLayout, {length});",
                definition.fields.len(),
                definition.name
            ));
        } else {
            writer.line("return table;");
        }
    }

    /// The locals `table` and `bytes` of a message's method that writes it
    /// whole `into` bytes: new bytes with its header, of its length with
    /// that of its string, which it counts or a scratch encoded, or a
    /// `BufferWriterTable`, taken already, whose header it writes last
    fn whole_bytes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        layout: Layout,
        whole: &WholeMessage,
        into: WholeInto,
    ) {
        if into == WholeInto::BufferWriter {
            writer.line("global::System.Span<byte> bytes = table.Bytes;");
            return;
        }

        let mut length = whole.length.to_string();
        if let Some(string) = &whole.string {
            if into == WholeInto::Encoded {
                // The string's count and its UTF-8, which the scratch holds
                // as the table does, after the fields before it
                writer.line(format!(
                    "var end = strings.Encode(0, {string}, {});",
                    self.offset_type(layout)
                ));
                length = format!("{} + (long)end", whole.prefix.end());
            } else {
                writer.line(format!(
                    "var length = {}.Utf8Length({string});",
                    self.runtime_type("TableSizer")
                ));
                length = format!("{length} + length");
            }
        }
        let arguments = vec![
            text(definition.fields.len().to_string()),
            text(format!("{}.TableLayout", definition.name)),
            text(length),
        ];
        writer.statement(
            &STYLE,
            "var table = ",
            &call(
                format!("{}.CreateTableBytes", self.runtime_type("TableWriter")),
                arguments,
            ),
            ";",
        );
        writer.line("global::System.Span<byte> bytes = table;");
    }

    /// The writes of the string `property` that ends a message written whole
    /// `into` bytes, at position `at`: its count, which `whole_bytes()`
    /// counted, and its UTF-8, encoded into the table, or copied from the
    /// `StringScratch` that encoded them, or both encoded straight into a
    /// `BufferWriterTable`
    fn whole_string(
        &self,
        writer: &mut CodeWriter,
        layout: Layout,
        property: &str,
        at: usize,
        into: WholeInto,
    ) {
        match into {
            WholeInto::New => {
                let (slot, count) = match layout.offset_type {
                    OffsetType::Uint8 => (Scalar::Uint8, "(byte)length"),
                    OffsetType::Uint16 => (Scalar::Uint16, "(ushort)length"),
                    OffsetType::Uint32 => (Scalar::Uint32, "(uint)length"),
                };
                writer.line(scalar_write(slot, at, count));
                writer.line(format!(
                    "global::System.Text.Encoding.UTF8.GetBytes({property}, bytes[{}..]);",
                    at + layout.offset_type.size()
                ));
            }
            WholeInto::Encoded => {
                writer.line(format!(
                    "strings.Encoded(0, end).CopyTo({});",
                    bytes_from(at)
                ));
                writer.line("strings.Return();");
            }
            WholeInto::BufferWriter => writer.line(format!(
                "var end = table.Encode({at}, {property}, {});",
                self.offset_type(layout)
            )),
        }
    }

    /// The body of the `Serialize()` of a message with `strings` of its own,
    /// which encodes them once, into the thread's scratch of the runtime's
    /// `StringScratch`, so that the table's length follows from the lengths
    /// of their UTF-8 without counting it, and copies them into the table,
    /// the strings of adjacent fields at once. Strings that may take more
    /// room than a scratch has, by their lengths alone, are counted and then
    /// encoded into the table, as `SerializeInto()` writes them, by the
    /// message's `SerializeCounted()`.
    fn serialize_encoded(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        layout: Layout,
        whole: Option<&WholeMessage>,
        strings: &[EncodedStrings],
        cursor: Option<&Cursor>,
    ) {
        let scratch = self.runtime_type("StringScratch");
        // Where a cursor encodes the message's other strings after its own,
        // it's `strings`, and the scratch that it continues is `scratch`
        let local = if cursor.is_some() {
            "scratch"
        } else {
            "strings"
        };

        let rooms: Vec<String> = strings
            .iter()
            .flat_map(|run| run.first..run.first + run.count)
            .map(|index| {
                let field = &definition.fields[index];
                let property = member(&field.name, &definition.name);
                let room = format!("{scratch}.Room({property}, {})", self.offset_type(layout));
                if field.optional {
                    format!("({property} is null ? 0 : {room})")
                } else {
                    room
                }
            })
            .collect();
        sum(writer, "var room = ", &rooms);

        open_block(writer, format!("if (room <= {scratch}.MaxRoom)"));
        writer.line(
            "// The strings are encoded once, into the thread's scratch, and copied into the table",
        );
        writer.line(format!("var {local} = {scratch}.Rent(room);"));
        if let Some(whole) = whole {
            self.serialize_whole(writer, definition, layout, whole, WholeInto::Encoded);
        } else {
            self.encodes(writer, definition, layout, strings, local);
            if cursor.is_some() {
                let end = strings.last().expect("a message's runs").end();
                writer.line(format!(
                    "var strings = new {}(scratch, {end});",
                    self.runtime_type("StringCursor")
                ));
            }
            writer.blank();
            self.serialize_sized(writer, definition, false, strings, cursor, Some(local));
        }
        writer.close("}");
        writer.blank();

        writer.line(
            "// Strings that may take more room than a scratch has are counted, and then encoded",
        );
        writer.line("return SerializeCounted();");
    }

    /// The calls that encode a message's `strings` into the scratch, one
    /// after another, and the locals of where the strings of each run of
    /// adjacent fields end
    fn encodes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        layout: Layout,
        strings: &[EncodedStrings],
        scratch: &str,
    ) {
        let offset_type = self.offset_type(layout);
        for run in strings {
            let end = run.end();
            for index in run.first..run.first + run.count {
                let field = &definition.fields[index];
                let property = member(&field.name, &definition.name);
                let (target, start) = if index == run.first {
                    (format!("var {end} = "), run.start.clone())
                } else {
                    (format!("{end} = "), end.clone())
                };
                let encode = format!("{scratch}.Encode({start}, {property}, {offset_type})");
                // An absent string takes no bytes, so the run ends where it starts
                let value = if field.optional {
                    format!("{property} is null ? {start} : {encode}")
                } else {
                    encode
                };
                assignment(writer, &target, &value);
            }
        }
    }

    /// The runtime's name of a layout's offset type, which the strings in a
    /// scratch have their counts in
    fn offset_type(&self, layout: Layout) -> String {
        format!(
            "{}.{}",
            self.runtime_type("OffsetType"),
            offset_type_name(layout.offset_type)
        )
    }

    /// The body of a message's `Serialize()` or, `into` the caller's bytes,
    /// `SerializeInto()`: the sizer, the writer, the fields, and what the
    /// method returns
    fn serialize_body(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        into: bool,
        cursor: Option<&Cursor>,
    ) {
        self.serialize_sized(writer, definition, into, &[], cursor, None);
    }

    /// The body of [`Self::serialize_body`], which takes the `strings` that a
    /// scratch holds from it, and the message's other strings from its
    /// `cursor`. Where the body encodes strings, into the local `scratch`, it
    /// returns the scratch once they're written, and the cursor, which holds
    /// it then, starts copying the strings that it encoded once the writer
    /// is made.
    fn serialize_sized(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        into: bool,
        strings: &[EncodedStrings],
        cursor: Option<&Cursor>,
        scratch: Option<&str>,
    ) {
        let encodes = scratch.is_some();
        let scratch = scratch.unwrap_or("strings");
        self.new_sizer(writer, definition);
        self.sizes(writer, definition, strings, cursor);
        writer.blank();

        create_writer(writer, into);
        if encodes && cursor.is_some() {
            writer.line("strings.Rewind();");
        }
        self.writes(writer, definition, strings, cursor, scratch);
        if encodes {
            writer.line("strings.Return();");
        }
        writer.blank();
        return_written(writer, into);
    }

    /// The local `sizer` of a message's table
    fn new_sizer(&self, writer: &mut CodeWriter, definition: &Definition) {
        let arguments = vec![
            text(definition.fields.len().to_string()),
            text(format!("{}.TableLayout", definition.name)),
        ];
        writer.statement(
            &STYLE,
            "var sizer = ",
            &call(
                format!("new {}", self.runtime_type("TableSizer")),
                arguments,
            ),
            ";",
        );
    }

    /// Writes a nested table's prefix at fixed positions, then advances by
    /// the actual length of each array. The padding is counted from the
    /// table's own start, so it's the same for a field's table and an item
    /// of an aligned vector, whatever the offset type of the table that
    /// holds it. A table of `uint8` or `uint16` offsets names its offset
    /// type to `TableWriter.WriteArray`, whose overload without one writes
    /// four-byte offsets and counts, as tables of `uint32` offsets call it.
    fn write_arrays(&self, writer: &mut CodeWriter, definition: &Definition, tail: &ArrayTail) {
        writer.line("var bytes = writer.ReserveTableBytes((int)MaxByteLength());");
        let prefix = tail.prefix();
        Self::write_prefix(writer, definition, prefix);
        let runtime = self.runtime_type("TableWriter");
        let offsets = definition.offset_type();
        let narrow = (offsets != OffsetType::Uint32).then(|| {
            format!(
                "{}.{}",
                self.runtime_type("OffsetType"),
                offset_type_name(offsets)
            )
        });
        let first = prefix.end().to_string();
        for (i, array) in tail.arrays().iter().enumerate() {
            let property = member(&definition.fields[array.field()].name, &definition.name);
            let slot = prefix.slot(array.field());
            let assign = if i + 1 == tail.arrays().len() {
                ""
            } else if i == 0 {
                "var position = "
            } else {
                "position = "
            };
            let mut args = vec![text("bytes")];
            args.extend(narrow.as_deref().map(text));
            args.extend([
                text(slot.to_string()),
                text(if i == 0 { first.as_str() } else { "position" }),
                text(format!("{property}.Span")),
            ]);
            if array.padding() != 0 {
                args.push(text(format!("padding: {}", array.padding())));
            }
            writer.statement(
                &STYLE,
                assign,
                &call(format!("{runtime}.WriteArray"), args),
                ";",
            );
        }
    }

    /// A table's `AddTo()`, which adds its fields to its parent's sizer, and
    /// `WriteTo()`, which writes them where its parent's writer is
    fn add_to_and_write_to(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let fields = definition.fields.len();
        let changes_offsets = self.schema.changes_offsets(index);
        let parent = if changes_offsets { "parent" } else { "sizer" };

        // A table shared by several parents has just one AddTo and WriteTo.
        // Keep the separate child layout if any parent changes offset type.
        let tail = self.fixed.array_tail(self.schema, definition, MAX_LAID_OUT);

        // A table that holds vectors of strings takes the cursor of its
        // message's vectors, which encodes them into a scratch or counts them
        let cursor = self
            .strings
            .table(index)
            .then_some(Cursor { vectors: true });
        let parameter = if cursor.is_some() {
            format!(", ref {} strings", self.runtime_type("StringCursor"))
        } else {
            String::new()
        };

        summary(
            writer,
            &[format!(
                "Adds {} {} to its parent's sizer, after the field or vector that holds it.",
                indefinite_article(name),
                cref(name)
            )],
        );
        writer.line(format!(
            "internal void AddTo(ref {} {parent}{parameter})",
            self.runtime_type("TableSizer")
        ));
        writer.line("{");
        writer.indent();
        if let Some(tail) = &tail {
            let mut fixed = tail.length();
            if changes_offsets {
                // A sizer of its own, as for any table whose offset type
                // differs from a parent's, which checks the table's length
                // against its own offset type, and has counted its offsets
                self.new_sizer(writer, definition);
                fixed -= tail.prefix().slot(fields);
            }
            writer.line(format!("sizer.AddTableBytes(1, {fixed});"));
            for array in tail.arrays() {
                let property = member(&definition.fields[array.field()].name, name);
                writer.line(format!(
                    "sizer.AddTableBytes({property}.Length, {});",
                    array.size()
                ));
            }
            if changes_offsets {
                writer.line("parent.AddTableBytes(1, sizer.GetByteLength());");
            }
        } else if changes_offsets {
            // A sizer of its own checks the child's limit before the parent
            // adds any padding for a following item.
            self.new_sizer(writer, definition);
            self.sizes(writer, definition, &[], cursor.as_ref());
            writer.line("parent.AddTableBytes(1, sizer.GetByteLength());");
        } else {
            writer.line(format!("var parent = sizer.StartTable({fields});"));
            self.sizes(writer, definition, &[], cursor.as_ref());
            writer.line("sizer.EndTable(parent);");
        }
        writer.close("}");
        writer.blank();

        summary(
            writer,
            &[format!(
                "Writes {} {} where its parent's writer is, after the field or vector that holds it.",
                indefinite_article(name),
                cref(name)
            )],
        );
        writer.line(format!(
            "internal void WriteTo(ref {} writer{parameter})",
            self.runtime_type("TableWriter")
        ));
        writer.line("{");
        writer.indent();
        if let Some(tail) = &tail {
            self.write_arrays(writer, definition, tail);
        } else {
            // A table without an array tail has fields at positions that
            // depend on its values, so the writer writes each, and holds
            // the table's offset type while it does.
            if changes_offsets {
                writer.line(format!(
                    "var parent = writer.StartTable({fields}, {name}.TableLayout.OffsetType);"
                ));
            } else {
                writer.line(format!("var parent = writer.StartTable({fields});"));
            }
            self.writes(writer, definition, &[], cursor.as_ref(), "strings");
            writer.line("writer.EndTable(parent);");
        }
        writer.close("}");
        writer.blank();

        self.max_byte_length(writer, index, tail.as_ref());
    }

    /// A table's `MaxByteLength()`, the most bytes that it takes in its
    /// parent, by the lengths of its strings and arrays, for the
    /// `SerializeTo()` of a message that holds it, as `AddTo()` adds its
    /// bytes to its parent's sizer. A table with an array tail reserves
    /// exactly that length in `WriteTo()`. If the upper bound exceeds a child's
    /// offset type, ask the message to size it exactly before writing.
    fn max_byte_length(&self, writer: &mut CodeWriter, index: usize, tail: Option<&ArrayTail>) {
        let definition = self.schema.definition(index);
        let offsets = definition.offset_type();
        // The check is the limit of the table's own offset type, which a
        // buffer writer's table has no sizer to make: it holds for a table
        // with an array tail too, whose room is its exact length.
        let check = self.schema.changes_offsets(index) && offsets != OffsetType::Uint32;
        let name = &definition.name;
        let bytes = if tail.is_some() {
            "the exact number of bytes"
        } else {
            "the most bytes"
        };
        summary(
            writer,
            &[format!(
                "Returns {bytes} that {} {} takes in its parent, after the field or vector that holds it.",
                indefinite_article(name),
                cref(name)
            )],
        );

        let (fixed, mut terms) = self.rooms(definition, 0, offsets);
        // The schema fixes the padding of a table that ends in these arrays,
        // so its length is exact, as WriteTo() needs it to reserve the table
        let fixed = tail.map_or(fixed, |tail| room_bytes(tail.length()));
        // Any room past an array's makes its message's room so, so the
        // constant stays within a `long`
        terms.insert(0, format!("{}L", fixed.min(BUFFER_WRITER_MAX_ROOM + 1)));
        if !check && !has_varying_items(&self.fixed, definition) {
            expression_body(writer, "internal long MaxByteLength()", &terms.join(" + "));
            return;
        }

        open_block(writer, "internal long MaxByteLength()");
        sum(writer, "var room = ", &terms);
        self.room_loops(writer, definition);
        writer.blank();
        if check {
            let buffer = self.runtime_type("BufferWriterTable");
            writer.line(format!(
                "return room <= {} ? room : {buffer}.MaxRoom + 1L;",
                offsets.max_value()
            ));
        } else {
            writer.line("return room;");
        }
        writer.close("}");
    }

    /// The `PutTo()` of a table whose fields' sizes the schema fixes, which
    /// writes it whole, its offsets and its fields at positions that the
    /// generator works out, where its parent's writer reserved its bytes. It
    /// has no padding, since it holds no arrays, and its parent's sizer adds
    /// its constant length, for every item of a vector of it at once.
    fn put_to(&self, writer: &mut CodeWriter, index: usize, size: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;

        summary(
            writer,
            &[format!(
                "Writes {} {} whole, its offsets and its fields, into the start of <paramref name=\"bytes\"/>, which hold its {size} bytes, where its parent's writer reserved them.",
                indefinite_article(name),
                cref(name)
            )],
        );
        // The vector loop gives PutTo an exact-length span. Inlining
        // lets the JIT prove each store fits. Without the hint, .NET 10
        // on arm64 kept a call per item for a table of seven scalars.
        if size <= MAX_FIXED_VECTOR_ITEM && self.schema.is_item(index) {
            writer.line(INLINE);
        }
        open_block(
            writer,
            "internal void PutTo(global::System.Span<byte> bytes)",
        );

        // Each field lies after the offsets and the fields before it
        let prefix = self
            .fixed
            .prefix(self.schema, definition)
            .expect("a table of fixed fields has positions within its size");
        Self::write_prefix(writer, definition, &prefix);
        writer.close("}");
    }

    /// The offsets and values of the fields whose positions the schema fixes
    fn write_prefix(writer: &mut CodeWriter, definition: &Definition, prefix: &FixedPrefix) {
        Self::write_offsets(writer, prefix, prefix.positions().iter().copied());
        Self::write_fields(writer, definition, prefix);
    }

    /// The offsets of a table's first fields, which lie at `positions`: those
    /// of its prefix, and of the string after it in a message written whole
    fn write_offsets(
        writer: &mut CodeWriter,
        prefix: &FixedPrefix,
        positions: impl Iterator<Item = usize>,
    ) {
        let slot = match prefix.width() {
            1 => Scalar::Uint8,
            2 => Scalar::Uint16,
            4 => Scalar::Uint32,
            _ => unreachable!("an offset has one, two or four bytes"),
        };
        for (index, position) in positions.enumerate() {
            writer.line(scalar_write(
                slot,
                prefix.slot(index),
                &position.to_string(),
            ));
        }
    }

    /// The values of the fields whose positions the schema fixes
    fn write_fields(writer: &mut CodeWriter, definition: &Definition, prefix: &FixedPrefix) {
        for (field, &at) in definition.fields.iter().zip(prefix.positions()) {
            let property = member(&field.name, &definition.name);
            writer.line(match field.field_type {
                FieldType::Scalar(scalar) => {
                    field_write(scalar, field.enumeration.is_some(), at, &property)
                }
                FieldType::Struct(_) => format!("{property}.Write({});", bytes_from(at)),
                FieldType::Table(_) => format!("{property}.PutTo({});", bytes_from(at)),
                _ => unreachable!("a table of fixed fields holds only fields of fixed sizes"),
            });
        }
    }

    /// The calls that add a table's fields to its sizer, in order: those of
    /// `strings`, which a scratch holds, by the lengths that they have there,
    /// a run of adjacent fields at once, and an absent one among them as 0.
    fn sizes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        strings: &[EncodedStrings],
        cursor: Option<&Cursor>,
    ) {
        let mut first = 0;
        if let Some(prefix) = self.message_prefix(definition) {
            writer.line(format!("sizer.AddTableBytes(1, {});", prefix.bytes()));
            first = prefix.positions().len();
        }
        for (index, field) in definition.fields.iter().enumerate().skip(first) {
            if let Some(run) = EncodedStrings::holding(strings, index) {
                if index == run.first {
                    writer.line(format!("sizer.AddEncodedStrings({});", run.length()));
                }
                continue;
            }

            let property = member(&field.name, &definition.name);
            if !field.optional {
                self.size(writer, field, &property, cursor);
                continue;
            }

            // An absent field adds nothing: its offset is counted with the
            // table's others
            open_block(writer, format!("if ({property} is not null)"));
            self.size(writer, field, &present(field.field_type, &property), cursor);
            writer.close("}");
        }
    }

    /// The calls that add a field of `field_type` to its table's sizer, whose
    /// value is `value`
    fn size(&self, writer: &mut CodeWriter, field: &Field, value: &str, cursor: Option<&Cursor>) {
        // A table that holds vectors of strings adds them with the cursor
        let strings = |index| {
            if self.strings.table(index) {
                ", ref strings"
            } else {
                ""
            }
        };
        let call = match field.field_type {
            FieldType::StringVector => match cursor {
                Some(cursor) if cursor.vectors => {
                    format!("strings.AddStringVector(ref sizer, {value}.Span);")
                }
                _ => format!("sizer.AddStringVector({value}.Span);"),
            },
            FieldType::Scalar(scalar) => format!("sizer.Add{}();", method_name(scalar)),
            FieldType::Array(Scalar::Bool) => format!("sizer.AddBoolArray({value}.Length);"),
            FieldType::Array(scalar) => {
                format!("sizer.Add{}Array({value}.Length);", method_name(scalar))
            }
            FieldType::String => format!("sizer.AddString({value});"),
            FieldType::Struct(index) => {
                format!("sizer.AddStruct(size: {});", self.struct_size(index))
            }
            FieldType::StructArray(index) => format!(
                "sizer.AddStructArray({value}.Length, size: {}, alignment: {});",
                self.struct_size(index),
                self.schema.definition(index).struct_layout().alignment
            ),
            FieldType::Table(index) => {
                if let Some(alignment) = self.schema.padding_alignment(index) {
                    writer.line(format!("sizer.AddTable(alignment: {alignment});"));
                }
                match self.fixed.table(index) {
                    Some(size) => format!("sizer.AddTableBytes(1, size: {size});"),
                    None => format!("{value}.AddTo(ref sizer{});", strings(index)),
                }
            }
            FieldType::Vector(index) => {
                writer.line(format!("sizer.AddVector({value}.Length);"));
                // Tables of fixed fields are all of the same length
                if let Some(size) = self.fixed.table(index) {
                    writer.line(format!(
                        "sizer.AddTableBytes({value}.Length, size: {size});"
                    ));
                    return;
                }
                writer.line(format!("foreach (ref readonly var item in {value}.Span)"));
                writer.line("{");
                writer.indent();
                if let Some(alignment) = self.schema.item_alignment(field) {
                    writer.line(format!("sizer.AddTable(alignment: {alignment});"));
                }
                writer.line(format!("item.AddTo(ref sizer{});", strings(index)));
                writer.close("}");
                return;
            }
        };
        writer.line(call);
    }

    /// The fixed item types and sizes to give a separate loop, or `None`
    /// to write them directly in each serializer. Inlining many copies of
    /// `PutTo()` into the same method increases stack traffic.
    fn shared_vectors<'a>(
        &'a self,
        definition: &'a Definition,
    ) -> Option<impl Iterator<Item = (usize, usize)> + 'a> {
        let vectors = definition.fields.iter().filter_map(|field| {
            let FieldType::Vector(table) = field.field_type else {
                return None;
            };
            let size = self.fixed.table(table)?;
            (size <= MAX_FIXED_VECTOR_ITEM).then_some((table, size))
        });
        let mut bytes = 0;
        for (_, size) in vectors.clone() {
            bytes += definition.offset_type().size() + size;
            if bytes >= SHARED_VECTOR_BYTES {
                return Some(vectors);
            }
        }
        None
    }

    /// The calls that write a table's fields, in order, each with its index:
    /// an optional field as absent when it's null, and those of `strings`
    /// with a copy from the scratch that holds them, a run of adjacent
    /// fields at once.
    fn writes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        strings: &[EncodedStrings],
        cursor: Option<&Cursor>,
        scratch: &str,
    ) {
        let vectors = VectorWriters {
            shared: self.shared_vectors(definition).is_some(),
            offsets: definition.offset_type(),
        };
        let mut first = 0;
        if let Some(prefix) = self.message_prefix(definition) {
            writer.line(format!("PutTo(writer.ReservePrefix({}));", prefix.end()));
            first = prefix.positions().len();
        }
        for (index, field) in definition.fields.iter().enumerate().skip(first) {
            let property = member(&field.name, &definition.name);
            if let Some(run) = EncodedStrings::holding(strings, index) {
                if index != run.first {
                    continue;
                }

                let write = format!(
                    "writer.SetEncodedStrings({index}, count: {}, {scratch}.Encoded({}, {}));",
                    run.count,
                    run.start,
                    run.end()
                );
                if !field.optional {
                    writer.line(write);
                    continue;
                }

                open_block(writer, format!("if ({property} is null)"));
                writer.line(format!("writer.SetAbsent({index});"));
                writer.close("}");
                open_block(writer, "else");
                writer.line(write);
                writer.close("}");
                continue;
            }

            if !field.optional {
                self.write(writer, index, field, &property, cursor, vectors);
                continue;
            }

            open_block(writer, format!("if ({property} is null)"));
            writer.line(format!("writer.SetAbsent({index});"));
            writer.close("}");
            open_block(writer, "else");
            self.write(
                writer,
                index,
                field,
                &present(field.field_type, &property),
                cursor,
                vectors,
            );
            writer.close("}");
        }
    }

    /// The calls that write field `index`, whose value is `value`. The locals
    /// of a vector or an array of structs are named after the field's index,
    /// so that they're distinct.
    fn write(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        field: &Field,
        value: &str,
        cursor: Option<&Cursor>,
        vectors: VectorWriters,
    ) {
        // A table that holds vectors of strings writes them with the cursor
        let strings = |table| {
            if self.strings.table(table) {
                ", ref strings"
            } else {
                ""
            }
        };
        let call = match field.field_type {
            FieldType::StringVector => match cursor {
                Some(cursor) if cursor.vectors => {
                    format!("strings.SetStringVector(ref writer, {index}, {value}.Span);")
                }
                _ => format!("writer.SetStringVector({index}, {value}.Span);"),
            },
            FieldType::Scalar(Scalar::Bool) => {
                format!("writer.SetUInt8({index}, {value} ? (byte)1 : (byte)0);")
            }
            FieldType::Scalar(scalar) => format!(
                "writer.Set{}({index}, {});",
                method_name(scalar),
                from_enum(scalar, field.enumeration.is_some(), value)
            ),
            // Bools, which the writer writes as bytes of 1 and 0
            FieldType::Array(Scalar::Bool) => {
                format!("writer.SetBoolArray({index}, {value}.Span);")
            }
            FieldType::Array(scalar) => {
                format!(
                    "writer.Set{}Array({index}, {value}.Span);",
                    method_name(scalar)
                )
            }
            FieldType::String => format!("writer.SetString({index}, {value});"),
            FieldType::Struct(structure) => format!(
                "{value}.Write(writer.ReserveStruct({index}, size: {}));",
                self.struct_size(structure)
            ),
            FieldType::StructArray(structure) => {
                write_struct_array(writer, self.schema.definition(structure), index, value);
                return;
            }
            FieldType::Table(table) => {
                writer.line(format!(
                    "writer.SetTable({index}, alignment: {});",
                    self.schema.table_alignment(table)
                ));
                match self.fixed.table(table) {
                    Some(size) => format!("{value}.PutTo(writer.ReserveTableBytes({size}));"),
                    None => format!("{value}.WriteTo(ref writer{});", strings(table)),
                }
            }
            FieldType::Vector(table) => {
                let size = self.fixed.table(table);
                Self::write_vector(
                    writer,
                    index,
                    value,
                    size,
                    strings(table),
                    vectors,
                    self.schema.item_alignment(field),
                );
                return;
            }
        };
        writer.line(call);
    }

    /// Writes each item and its end. Small fixed items share a reservation.
    fn write_vector(
        writer: &mut CodeWriter,
        index: usize,
        value: &str,
        size: Option<usize>,
        strings: &str,
        vectors: VectorWriters,
        alignment: Option<u8>,
    ) {
        let small = size.filter(|&n| n <= MAX_FIXED_VECTOR_ITEM);
        if small.is_some() && vectors.shared {
            writer.line(format!("WriteTo(ref writer, {index}, {value}.Span);"));
            return;
        }

        writer.line(format!("var items{index} = {value}.Span;"));
        if let Some(bytes) = small {
            let position = index.to_string();
            Self::write_fixed_vector(writer, &position, &position, bytes, vectors.offsets);
            return;
        }
        let write = match size {
            Some(bytes) => format!("items{index}[item].PutTo(writer.ReserveTableBytes({bytes}));"),
            None => format!("items{index}[item].WriteTo(ref writer{strings});"),
        };
        let (start, end) = match alignment {
            Some(align) => (
                format!("SetVectorAligned({index}, items{index}.Length, {align})"),
                format!("SetItemEndAligned(vector{index}, item, items{index}.Length, {align})"),
            ),
            None => (
                format!("SetVector({index}, items{index}.Length)"),
                format!("SetItemEnd(vector{index}, item)"),
            ),
        };
        writer.line(format!("var vector{index} = writer.{start};"));
        open_block(
            writer,
            format!("for (var item = 0; item < items{index}.Length; item++)"),
        );
        writer.line(write);
        writer.line(format!("writer.{end};"));
        writer.close("}");
    }

    /// One overload per item type, shared by the table's serializers.
    fn vector_writer(
        &self,
        writer: &mut CodeWriter,
        table: usize,
        size: usize,
        offsets: OffsetType,
    ) {
        let name = &self.schema.definition(table).name;
        let table_writer = self.runtime_type("TableWriter");
        open_block(
            writer,
            format!(
                "private static void WriteTo(ref {table_writer} writer, int index, global::System.ReadOnlySpan<{name}Fields> items)"
            ),
        );
        Self::write_fixed_vector(writer, "index", "", size, offsets);
        writer.close("}");
    }

    /// Writes a vector of fixed tables into the two ranges reserved for
    /// its ends and its tables, advancing both after each item.
    fn write_fixed_vector(
        writer: &mut CodeWriter,
        position: &str,
        suffix: &str,
        size: usize,
        offsets: OffsetType,
    ) {
        let width = offsets.size();
        writer.line(format!(
            "var tables{suffix} = writer.ReserveFixedVector({position}, items{suffix}.Length, {size}, out var ends{suffix});"
        ));
        writer.line(format!(
            "var end{suffix} = (uint)(ends{suffix}.Length + {width});"
        ));
        open_block(
            writer,
            format!("for (var item = 0; item < items{suffix}.Length; item++)"),
        );
        writer.line(format!(
            "items{suffix}[item].PutTo(tables{suffix}[..{size}]);"
        ));
        writer.line(format!("end{suffix} += {size};"));
        writer.line(match offsets {
            OffsetType::Uint8 => format!("ends{suffix}[0] = (byte)end{suffix};"),
            OffsetType::Uint16 => format!(
                "{BINARY_PRIMITIVES}.WriteUInt16LittleEndian(ends{suffix}, (ushort)end{suffix});"
            ),
            OffsetType::Uint32 => {
                format!("{BINARY_PRIMITIVES}.WriteUInt32LittleEndian(ends{suffix}, end{suffix});")
            }
        });
        writer.line(format!("ends{suffix} = ends{suffix}[{width}..];"));
        writer.line(format!("tables{suffix} = tables{suffix}[{size}..];"));
        writer.close("}");
    }

    /// A struct: a `readonly record struct` of its scalars and structs, read
    /// from the start of a span of bytes by its constructor and written into
    /// one, little-endian
    fn structure(&self, writer: &mut CodeWriter, definition: &Definition, array_item: bool) {
        let name = &definition.name;
        let layout = definition.struct_layout();
        let fields = self.struct_fields(definition);

        let bulk = array_item && can_copy_struct(definition);
        summary(writer, &schema_docs(&definition.docs));
        if bulk {
            // Pin the offsets of the backing fields, so that a byte copy
            // never depends on the order the compiler lays them out in.
            writer.statement(
                &STYLE,
                "[",
                &call(
                    format!("{INTEROP}.StructLayout"),
                    vec![
                        text(format!("{INTEROP}.LayoutKind.Explicit")),
                        text(format!("Size = {}", layout.size)),
                    ],
                ),
                "]",
            );
        }
        open_block(writer, format!("public readonly record struct {name}"));
        summary(
            writer,
            &[format!(
                "The byte length of {} {}.",
                indefinite_article(name),
                cref(name)
            )],
        );
        writer.line(format!("public const int Size = {};", layout.size));
        writer.blank();
        summary(
            writer,
            &[format!(
                "The alignment of an array of {}s: its largest scalar's size.",
                cref(name)
            )],
        );
        writer.line(format!(
            "public const int Alignment = {};",
            layout.alignment
        ));
        writer.blank();

        self.struct_constructor(writer, name, &fields);
        for (index, field) in definition.fields.iter().enumerate() {
            writer.blank();
            summary(writer, &schema_docs(&field.docs));
            if bulk {
                writer.line(format!(
                    "[field: {INTEROP}.FieldOffset({})]",
                    fields[index].offset
                ));
            }
            writer.line(format!(
                "public required {} {} {{ get; init; }}",
                self.value_type(field),
                fields[index].property
            ));
        }
        writer.blank();

        struct_writes(writer, name, &fields, bulk);
        writer.close("}");
    }

    /// A struct's fields, each with its property, its enum and its offset in
    /// the struct
    fn struct_fields(&self, definition: &Definition) -> Vec<StructField<'_>> {
        let mut offset = 0;
        definition
            .fields
            .iter()
            .map(|field| {
                let at = offset;
                offset += match field.field_type {
                    FieldType::Scalar(scalar) => usize::from(scalar.size()),
                    FieldType::Struct(index) => self.struct_size(index),
                    _ => unreachable!("structs hold scalars and structs only"),
                };
                StructField {
                    property: member(&field.name, &definition.name),
                    field_type: field.field_type,
                    enumeration: self.enum_name(field),
                    offset: at,
                }
            })
            .collect()
    }

    /// Emits two constructors for reading a struct from a span.
    ///
    /// The public constructor and field getters both check the whole
    /// struct with `GetStruct()`. A nested struct or array element already
    /// fits, so it uses the internal constructor directly.
    fn struct_constructor(&self, writer: &mut CodeWriter, name: &str, fields: &[StructField]) {
        let decode_exception = self.runtime_type("DecodeException");
        let reader = self.runtime_type("TableReader");

        summary(
            writer,
            &[format!(
                "Reads {} {} from the start of <paramref name=\"bytes\"/>.",
                indefinite_article(name),
                cref(name)
            )],
        );
        writer.line(format!(
            "/// <exception cref=\"{decode_exception}\">The bytes are shorter than {} {}.</exception>",
            indefinite_article(name),
            cref(name)
        ));
        writer.line("[global::System.Diagnostics.CodeAnalysis.SetsRequiredMembers]");
        open_block(
            writer,
            format!("public {name}(global::System.ReadOnlySpan<byte> bytes)"),
        );
        writer.line(format!("var reader = new {reader}(bytes);"));
        writer.line("this = new(reader.GetStruct(0, Size), 0);");
        writer.close("}");
        writer.blank();

        writer.line("// The caller has checked that the whole struct fits at offset.");
        writer.line("[global::System.Diagnostics.CodeAnalysis.SetsRequiredMembers]");
        // Inline into the caller with its exact span so the JIT can drop
        // the scalar bounds checks. Without this hint .NET 10 arm64 kept
        // them in a 256-byte Block of four Quads.
        writer.line(INLINE);
        open_block(
            writer,
            format!("internal {name}(global::System.ReadOnlySpan<byte> bytes, int offset)"),
        );
        writer.line("bytes = bytes[offset..];");
        for field in fields {
            let value = match field.field_type {
                FieldType::Scalar(scalar) => {
                    to_enum(field.enumeration, scalar_read(scalar, field.offset))
                }
                FieldType::Struct(_) => format!("new(bytes, {})", field.offset),
                _ => unreachable!("structs hold scalars and structs only"),
            };
            assignment(writer, &format!("{} = ", field.property), &value);
        }
        writer.close("}");
    }

    /// The view of a vector of a table, a `ref struct` over the runtime's
    /// `Vector`, whose indexer reads an item from its end and the end of the
    /// item before it, and whose enumerator reads each item's end once. It
    /// holds the bytes as its reader does, so it lives no longer than them,
    /// and implements no collection interface, which a `ref struct` can't be
    /// used through, but `foreach` reads it.
    fn vector_view(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let table = &definition.name;
        let name = format!("{table}Vector");
        let reader = self.runtime_type("TableReader");
        let decode_exception = self.runtime_type("DecodeException");

        summary(
            writer,
            &[format!(
                "A vector of {}s, which reads each item when it's asked for.",
                cref(table)
            )],
        );
        open_block(writer, format!("public readonly ref struct {name}"));
        writer.line(format!(
            "private readonly {} _vector;",
            self.runtime_type("Vector")
        ));
        writer.blank();
        writer.line(format!(
            "internal {name}({} vector)",
            self.runtime_type("Vector")
        ));
        writer.line("{");
        writer.indent();
        writer.line("_vector = vector;");
        writer.close("}");
        writer.blank();
        summary(writer, &["The number of items.".to_owned()]);
        writer.line("public int Count => _vector.Count;");
        writer.blank();
        summary(
            writer,
            &["Reads item <paramref name=\"index\"/>, without reading the others.".to_owned()],
        );
        writer.line(format!(
            "/// <exception cref=\"{decode_exception}\">The item ends before it starts or past the bytes.</exception>"
        ));
        writer.line(
            "/// <exception cref=\"global::System.ArgumentOutOfRangeException\">The vector has no item <paramref name=\"index\"/>.</exception>",
        );
        // An item of another offset type than its vector's is read within
        // its end, as SPEC.md requires, rather than in place: the slice is
        // the format's rule, not a slower route to generalise.
        let (get, items) = match self.schema.item_bounds(index) {
            ItemBounds::InPlace => ("GetInPlace(index)".to_owned(), "ItemsInPlace()".to_owned()),
            ItemBounds::Bounded => ("Get(index)".to_owned(), "Items()".to_owned()),
            ItemBounds::ByOffsetType => (
                format!("GetTable(index, {table}.TableLayout.OffsetType)"),
                format!("Tables({table}.TableLayout.OffsetType)"),
            ),
        };
        expression_body(
            writer,
            &format!("public {table} this[int index]"),
            &format!("new(new {reader}(_vector.{get}), 0)"),
        );
        writer.blank();
        summary(
            writer,
            &[
                "Returns an enumerator of the items in order, which reads each item's end once."
                    .to_owned(),
            ],
        );
        writer.line(format!(
            "public Enumerator GetEnumerator() => new(_vector.{items}.GetEnumerator());"
        ));
        writer.blank();

        self.vector_enumerator(writer, table, &name);
        writer.close("}");
    }

    /// The enumerator of a vector's view, a `ref struct` that wraps the
    /// runtime's enumerator of the items' bytes and reads each item that it
    /// reaches, which `foreach` takes by its members
    fn vector_enumerator(&self, writer: &mut CodeWriter, table: &str, name: &str) {
        let reader = self.runtime_type("TableReader");
        let decode_exception = self.runtime_type("DecodeException");

        summary(
            writer,
            &[
                format!(
                    "Reads the items of {} {} in order. Its <see cref=\"MoveNext\"/> throws a",
                    indefinite_article(name),
                    cref(name)
                ),
                format!(
                    "{} if the item ends before it starts or past the bytes, and can move on to the next item after it.",
                    cref(&decode_exception)
                ),
            ],
        );
        open_block(writer, "public ref struct Enumerator");
        writer.line(format!(
            "private {} _items;",
            self.runtime_type("VectorItemEnumerator")
        ));
        writer.blank();
        writer.line(format!(
            "internal Enumerator({} items)",
            self.runtime_type("VectorItemEnumerator")
        ));
        writer.line("{");
        writer.indent();
        writer.line("_items = items;");
        writer.line("Current = default;");
        writer.close("}");
        writer.blank();
        summary(
            writer,
            &["The item that <see cref=\"MoveNext\"/> moved to.".to_owned()],
        );
        writer.line(format!("public {table} Current {{ get; private set; }}"));
        writer.blank();
        summary(
            writer,
            &["Moves to the next item, and returns false after the last.".to_owned()],
        );
        writer.line(format!(
            "/// <exception cref=\"{decode_exception}\">The item ends before it starts or past the bytes.</exception>"
        ));
        writer.line("public bool MoveNext()");
        writer.line("{");
        writer.indent();
        writer.line("if (!_items.MoveNext())");
        writer.line("{");
        writer.indent();
        writer.line("return false;");
        writer.close("}");
        writer.blank();
        writer.line(format!(
            "Current = new {table}(new {reader}(_items.Current), 0);"
        ));
        writer.line("return true;");
        writer.close("}");
        writer.close("}");
    }

    /// The bytes of the struct at `index`
    fn struct_size(&self, index: usize) -> usize {
        self.schema.definition(index).struct_layout().size
    }

    /// The name of a field's enum, when it has one
    fn enum_name(&self, field: &Field) -> Option<&str> {
        field
            .enumeration
            .map(|index| self.schema.enumeration(index).name.as_str())
    }

    /// The type of a field's getter. An array of enums reads as a span of
    /// their integer type, in place, as an array of that type does, and an
    /// array of bools as a span of its bytes, as a `[uint8]` does, since a
    /// .NET bool of a byte other than 1 or 0 misbehaves.
    fn value_type(&self, field: &Field) -> String {
        match field.field_type {
            // The runtime's view of the strings, which reads each one when it's
            // asked for
            FieldType::StringVector => self.runtime_type("StringVector"),
            FieldType::Scalar(scalar) => self
                .enum_name(field)
                .unwrap_or(scalar_type(scalar))
                .to_owned(),
            FieldType::Array(scalar) => {
                format!(
                    "global::System.ReadOnlySpan<{}>",
                    scalar_type(scalar.stored())
                )
            }
            FieldType::String => "string".to_owned(),
            FieldType::Struct(index) | FieldType::Table(index) => {
                self.schema.definition(index).name.clone()
            }
            // The views that the generated code declares for the items' types
            FieldType::StructArray(index) => format!("{}Array", self.schema.definition(index).name),
            FieldType::Vector(index) => format!("{}Vector", self.schema.definition(index).name),
        }
    }

    /// The type of a field in its definition's fields, which hold arrays,
    /// structs, items and strings of a vector as ranges of memory that they
    /// don't copy
    fn input_type(&self, field: &Field) -> String {
        match field.field_type {
            FieldType::Array(scalar) => {
                format!("global::System.ReadOnlyMemory<{}>", scalar_type(scalar))
            }
            FieldType::StringVector => "global::System.ReadOnlyMemory<string>".to_owned(),
            FieldType::StructArray(index) => format!(
                "global::System.ReadOnlyMemory<{}>",
                self.schema.definition(index).name
            ),
            FieldType::Table(index) => format!("{}Fields", self.schema.definition(index).name),
            FieldType::Vector(index) => format!(
                "global::System.ReadOnlyMemory<{}Fields>",
                self.schema.definition(index).name
            ),
            _ => self.value_type(field),
        }
    }
}

/// The `StringCursor` of a message's vectors of strings, the local
/// `strings` of its serializers and the parameter of its nested tables'
/// `AddTo()` and `WriteTo()`, which encodes them into a scratch as the sizer
/// adds them and copies them as the writer writes them, or counts them and
/// encodes them into the table
struct Cursor {
    /// Whether the table's vectors of strings are the cursor's: those of
    /// every table but a message whose body counts its strings
    vectors: bool,
}

/// A message written whole, its length but for the string after the
/// prefix, and that string's property
struct WholeMessage {
    prefix: FixedPrefix,
    length: usize,
    string: Option<String>,
}

/// The bytes that a message's method writes it whole into
#[derive(Clone, Copy, PartialEq, Eq)]
enum WholeInto {
    /// New bytes, of the length of the string that it counts, for its
    /// `Serialize()` and `SerializeCounted()`
    New,
    /// New bytes, of the length of the string that a `StringScratch`
    /// encoded, which it copies, for its `Serialize()`
    Encoded,
    /// A `BufferWriterTable`, which has room for the string, encoded
    /// straight into it, for its `SerializeTo()`
    BufferWriter,
}

/// A run of a message's string fields that follow one another, which its
/// `Serialize()` encodes into a scratch one after another, as they lie in the
/// table, and writes with one copy. An optional string is a run of its own,
/// since the table holds it only when it isn't null. The strings of nested
/// tables and vectors' items aren't among them: their tables count them and
/// encode them into the table. The message's `StringCursor` encodes its
/// vectors of strings after the runs.
struct EncodedStrings {
    /// The index of the run's first field
    first: usize,
    /// The number of its fields
    count: usize,
    /// Where the run starts in the scratch: 0, or the local of where the run
    /// before it ends
    start: String,
}

impl EncodedStrings {
    /// The runs of the string fields of `definition`, in order
    fn of(definition: &Definition) -> Vec<Self> {
        let mut runs: Vec<Self> = Vec::new();
        let mut extends = false;
        for (index, field) in definition.fields.iter().enumerate() {
            if field.field_type != FieldType::String {
                extends = false;
                continue;
            }

            match runs.last_mut() {
                Some(run) if extends && !field.optional => run.count += 1,
                _ => {
                    let start = runs.last().map_or_else(|| "0".to_owned(), Self::end);
                    runs.push(Self {
                        first: index,
                        count: 1,
                        start,
                    });
                }
            }
            extends = !field.optional;
        }

        runs
    }

    /// The run of `runs` that holds field `index`
    fn holding(runs: &[Self], index: usize) -> Option<&Self> {
        runs.iter()
            .find(|run| (run.first..run.first + run.count).contains(&index))
    }

    /// The local of where the run ends in the scratch, named after its first
    /// field's index, so that the runs' are distinct
    fn end(&self) -> String {
        format!("end{}", self.first)
    }

    /// The length of the run's strings in the scratch, and in the table
    fn length(&self) -> String {
        if self.start == "0" {
            self.end()
        } else {
            format!("{} - {}", self.end(), self.start)
        }
    }
}

/// What the getter of a field that may be missing returns when the table
/// doesn't hold it: the getter's type, the value, and the documentation that
/// says so
struct MissingValue {
    returned: String,
    value: String,
    docs: String,
}

/// The property `presence` that tells whether the table holds the field of
/// `property`, which holds when every one of `conditions` does
fn presence_property(writer: &mut CodeWriter, presence: &str, property: &str, conditions: &str) {
    summary(
        writer,
        &[format!(
            "Whether the table holds <see cref=\"{property}\"/>."
        )],
    );
    expression_body(writer, &format!("public bool {presence}"), conditions);
}

/// Writes an array directly into the space the table reserves for it.
fn write_struct_array(writer: &mut CodeWriter, definition: &Definition, index: usize, value: &str) {
    let layout = definition.struct_layout();
    let size = layout.size;
    let alignment = layout.alignment;
    writer.line(format!("var structs{index} = {value}.Span;"));
    writer.statement(
        &STYLE,
        &format!("var bytes{index} = "),
        &call(
            "writer.ReserveStructArray",
            vec![
                text(index.to_string()),
                text(format!("structs{index}.Length")),
                text(format!("size: {size}")),
                text(format!("alignment: {alignment}")),
            ],
        ),
        ";",
    );

    // MemoryMarshal.Write avoids the variable-length copy for one item.
    // On .NET 10 and 11 moving the scalar loop into a helper cost about
    // 4 ns per empty write as the JIT stopped inlining the reservation.
    let bulk = can_copy_struct(definition);
    if bulk {
        open_block(
            writer,
            format!(
                "if (global::System.BitConverter.IsLittleEndian && structs{index}.Length >= 2)"
            ),
        );
        writer.line(format!(
            "{INTEROP}.MemoryMarshal.AsBytes(structs{index}).CopyTo(bytes{index});"
        ));
        writer.close("}");
        open_block(
            writer,
            format!(
                "else if (global::System.BitConverter.IsLittleEndian && structs{index}.Length == 1)"
            ),
        );
        writer.line(format!(
            "{INTEROP}.MemoryMarshal.Write(bytes{index}, in structs{index}[0]);"
        ));
        writer.close("}");
        open_block(writer, "else");
    }
    open_block(
        writer,
        format!("for (var index = 0; index < structs{index}.Length; index++)"),
    );
    writer.line(format!(
        "structs{index}[index].Write(bytes{index}.Slice(index * {size}, {size}));"
    ));
    writer.close("}");
    if bulk {
        writer.close("}");
    }
}

/// A run of equally wide, naturally aligned primitives, with no gaps
/// and no representation conversion on little-endian hosts.
fn can_copy_struct(definition: &Definition) -> bool {
    let width = definition.struct_layout().alignment;
    !definition.fields.is_empty()
        && definition
            .fields
            .iter()
            .all(|field| match field.field_type {
                FieldType::Scalar(Scalar::Bool | Scalar::Float16) => false,
                FieldType::Scalar(scalar) => field.enumeration.is_none() && scalar.size() == width,
                _ => false,
            })
}

/// A field of a struct, with its property, the name of its enum, if it has
/// one, and its offset in the struct
struct StructField<'a> {
    property: String,
    field_type: FieldType,
    enumeration: Option<&'a str>,
    offset: usize,
}

/// A struct's `SerializeArray()` of structs, `Serialize()` of itself and
/// `Write()` into the start of a span
fn struct_writes(writer: &mut CodeWriter, name: &str, fields: &[StructField], bulk: bool) {
    summary(
        writer,
        &[format!(
            "Returns the bytes of <paramref name=\"structs\"/> one after another, as an array of {}s holds them.",
            cref(name)
        )],
    );
    writer.line(
        "/// <exception cref=\"global::System.OverflowException\">They take more bytes than an <see cref=\"int\"/> counts.</exception>",
    );
    open_block(
        writer,
        format!("public static byte[] SerializeArray(global::System.ReadOnlySpan<{name}> structs)"),
    );
    if bulk {
        open_block(writer, "if (structs.Length == 1)");
        writer.line("return structs[0].Serialize();");
        writer.close("}");
        writer.blank();
        open_block(writer, "if (global::System.BitConverter.IsLittleEndian)");
        writer.line(format!(
            "return {INTEROP}.MemoryMarshal.AsBytes(structs).ToArray();"
        ));
        writer.close("}");
        writer.blank();
    }
    writer.line("var bytes = new byte[checked(structs.Length * Size)];");
    open_block(
        writer,
        "for (var index = 0; index < structs.Length; index++)",
    );
    writer.line("structs[index].Write(new global::System.Span<byte>(bytes, index * Size, Size));");
    writer.close("}");
    writer.blank();
    writer.line("return bytes;");
    writer.close("}");
    writer.blank();

    summary(
        writer,
        &[format!(
            "Returns the bytes of the {}: its scalars, little-endian, one after another.",
            cref(name)
        )],
    );
    open_block(writer, "public byte[] Serialize()");
    writer.line("var bytes = new byte[Size];");
    writer.line("Write(bytes);");
    writer.blank();
    writer.line("return bytes;");
    writer.close("}");
    writer.blank();

    summary(
        writer,
        &[format!(
            "Writes the {} into the start of <paramref name=\"bytes\"/>.",
            cref(name)
        )],
    );
    writer.line(format!(
        "/// <exception cref=\"global::System.ArgumentOutOfRangeException\">The bytes are shorter than {} {}, before any of them is written.</exception>",
        indefinite_article(name),
        cref(name)
    ));
    open_block(writer, "public void Write(global::System.Span<byte> bytes)");
    writer.line(
        "global::System.ArgumentOutOfRangeException.ThrowIfLessThan(bytes.Length, Size, nameof(bytes));",
    );
    writer.blank();
    for field in fields {
        writer.line(match field.field_type {
            FieldType::Scalar(scalar) => field_write(
                scalar,
                field.enumeration.is_some(),
                field.offset,
                &field.property,
            ),
            FieldType::Struct(_) => {
                format!("{}.Write({});", field.property, bytes_from(field.offset))
            }
            _ => unreachable!("structs hold scalars and structs only"),
        });
    }
    writer.close("}");
}

/// Reads a scalar at `offset` in `bytes`, little-endian. An `int8` is the
/// byte's bits, converted `unchecked`, since a project that compiles the code
/// with overflow checking would otherwise throw an `OverflowException` for a
/// byte past 127, which no bytes may make a read throw.
fn scalar_read(scalar: Scalar, offset: usize) -> String {
    match scalar {
        Scalar::Bool => format!("bytes[{offset}] != 0"),
        Scalar::Int8 => format!("unchecked((sbyte)bytes[{offset}])"),
        Scalar::Uint8 => format!("bytes[{offset}]"),
        scalar => format!(
            "{BINARY_PRIMITIVES}.Read{}LittleEndian({})",
            binary_name(scalar),
            bytes_from(offset)
        ),
    }
}

/// Writes `value`, a scalar, at `offset` in `bytes`, little-endian: a
/// statement. A negative `int8` is written as its bits, `unchecked`, as it's
/// read.
fn scalar_write(scalar: Scalar, offset: usize, value: &str) -> String {
    match scalar {
        Scalar::Bool => format!("bytes[{offset}] = {value} ? (byte)1 : (byte)0;"),
        Scalar::Int8 => format!("bytes[{offset}] = unchecked((byte){value});"),
        Scalar::Uint8 => format!("bytes[{offset}] = {value};"),
        scalar => format!(
            "{BINARY_PRIMITIVES}.Write{}LittleEndian({}, {value});",
            binary_name(scalar),
            bytes_from(offset)
        ),
    }
}

/// Writes a scalar field's `property` at `offset` in `bytes`, as
/// [`scalar_write()`] writes a value: a statement. A field of an enum is cast
/// to the enum's integer type first, except an `int8`'s, which
/// [`scalar_write()`] converts to the byte of its bits as it does an `int8`.
fn field_write(scalar: Scalar, enumerated: bool, offset: usize, property: &str) -> String {
    if scalar == Scalar::Int8 {
        scalar_write(scalar, offset, property)
    } else {
        scalar_write(scalar, offset, &from_enum(scalar, enumerated, property))
    }
}

/// `value`, an integer that a scalar field holds, as the field's enum, when
/// it has one: a cast, which costs nothing and converts any integer, named or
/// not, without overflow checking, since the enum's type is the integer's.
/// C# parses it as a cast whatever the enum's name, since the value starts
/// with a name or `unchecked`.
fn to_enum(enumeration: Option<&str>, value: String) -> String {
    match enumeration {
        Some(name) => format!("({name}){value}"),
        None => value,
    }
}

/// A scalar field's `property` as a value of the scalar's type: cast from
/// the field's enum, which costs nothing and never overflows, when it has one
fn from_enum(scalar: Scalar, enumerated: bool, property: &str) -> String {
    if enumerated {
        format!("({}){property}", scalar_type(scalar))
    } else {
        property.to_owned()
    }
}

/// An enum: a C# `enum` of the enum's integer type, with a member of each
/// value by its name in `PascalCase`, which is never one of C#'s keywords. C#
/// lets a member take the enum's own name, or that of a method of
/// `System.Enum` or `object`, such as `ToString`, without a warning: the
/// member hides the method only where it isn't called, so `Word.ToString` is
/// the value and `word.ToString()` the method.
fn enum_declaration(writer: &mut CodeWriter, enumeration: &Enum) {
    summary(writer, &schema_docs(&enumeration.docs));
    open_block(
        writer,
        format!(
            "public enum {} : {}",
            enumeration.name,
            scalar_type(enumeration.underlying)
        ),
    );
    for (index, value) in enumeration.values.iter().enumerate() {
        if index > 0 {
            writer.blank();
        }
        summary(writer, &schema_docs(&value.docs));
        // C# reads `-9223372036854775808`, int64's least, as a `long`, though
        // `9223372036854775808` alone is a `ulong`
        writer.line(format!("{} = {},", pascal_case(&value.name), value.value));
    }
    writer.close("}");
}

/// The view of an array of a struct, a `ref struct` over the array's bytes in
/// place, whose indexer and enumerator read a struct each. Its sizes are
/// numbers, so that a struct named after one of its members, such as `Count`,
/// can't hide them.
fn struct_array_view(writer: &mut CodeWriter, definition: &Definition) {
    let structure = &definition.name;
    let name = format!("{structure}Array");
    let size = definition.struct_layout().size;

    summary(
        writer,
        &[format!(
            "An array of {}s in place, which reads each struct when it's asked for.",
            cref(structure)
        )],
    );
    open_block(writer, format!("public readonly ref struct {name}"));
    writer.line("private readonly global::System.ReadOnlySpan<byte> _bytes;");
    writer.blank();
    writer.line(format!(
        "internal {name}(global::System.ReadOnlySpan<byte> bytes)"
    ));
    writer.line("{");
    writer.indent();
    writer.line("_bytes = bytes;");
    writer.close("}");
    writer.blank();
    summary(writer, &["The number of structs.".to_owned()]);
    writer.line(format!("public int Count => _bytes.Length / {size};"));
    writer.blank();
    summary(
        writer,
        &["Reads struct <paramref name=\"index\"/>.".to_owned()],
    );
    writer.line(
        "/// <exception cref=\"global::System.ArgumentOutOfRangeException\">The array has no struct <paramref name=\"index\"/>.</exception>",
    );
    writer.line(format!("public {structure} this[int index]"));
    writer.line("{");
    writer.indent();
    writer.line("get");
    writer.line("{");
    writer.indent();
    writer.line("global::System.ArgumentOutOfRangeException.ThrowIfNegative(index);");
    writer.line(
        "global::System.ArgumentOutOfRangeException.ThrowIfGreaterThanOrEqual(index, Count);",
    );
    writer.blank();
    // Keep an exact slice here, in ToArray and in Current. Passing the
    // whole array and an offset made indexed reads of nested structs
    // about 50% slower on .NET 10 arm64.
    writer.line(format!(
        "return new {structure}(_bytes.Slice(index * {size}, {size}), 0);"
    ));
    writer.close("}");
    writer.close("}");
    writer.blank();

    struct_array_to_array(writer, definition);
    writer.blank();

    summary(
        writer,
        &["Returns an enumerator of the structs in order.".to_owned()],
    );
    writer.line("public Enumerator GetEnumerator() => new(_bytes);");
    writer.blank();

    struct_array_enumerator(writer, structure, &name, size);
    writer.close("}");
}

/// The view's `ToArray()`, which reads all its structs at once.
fn struct_array_to_array(writer: &mut CodeWriter, definition: &Definition) {
    let structure = &definition.name;
    let size = definition.struct_layout().size;
    let bulk = can_copy_struct(definition);
    let description = if bulk {
        "Copies the elements into a new array. An empty result may be shared."
    } else {
        "Reads every struct into a new array."
    };
    summary(writer, &[description.to_owned()]);
    open_block(writer, format!("public {structure}[] ToArray()"));
    if bulk {
        open_block(writer, format!("if (_bytes.Length == {size})"));
        writer.line(format!("return [new {structure}(_bytes, 0)];"));
        writer.close("}");
        writer.blank();
        open_block(writer, "if (_bytes.IsEmpty)");
        writer.line("return [];");
        writer.close("}");
        writer.blank();
    }
    writer.line(format!("var structs = new {structure}[Count];"));
    if bulk {
        open_block(writer, "if (global::System.BitConverter.IsLittleEndian)");
        // The wire bytes may be unaligned, so view the destination as
        // bytes instead of casting the source to a span of structs.
        writer.statement(
            &STYLE,
            "",
            &call(
                "_bytes.CopyTo",
                vec![call(
                    format!("{INTEROP}.MemoryMarshal.AsBytes"),
                    vec![text(format!(
                        "new global::System.Span<{structure}>(structs)"
                    ))],
                )],
            ),
            ";",
        );
        writer.line("return structs;");
        writer.close("}");
        writer.blank();
    }
    open_block(
        writer,
        "for (var index = 0; index < structs.Length; index++)",
    );
    writer.line(format!(
        "structs[index] = new {structure}(_bytes.Slice(index * {size}, {size}), 0);"
    ));
    writer.close("}");
    writer.blank();
    writer.line("return structs;");
    writer.close("}");
}

/// The enumerator of the view of an array of structs, a `ref struct` that
/// reads each struct that it reaches
fn struct_array_enumerator(writer: &mut CodeWriter, structure: &str, name: &str, size: usize) {
    summary(
        writer,
        &[format!(
            "Reads the structs of {} {} in order.",
            indefinite_article(name),
            cref(name)
        )],
    );
    open_block(writer, "public ref struct Enumerator");
    writer.line("private readonly global::System.ReadOnlySpan<byte> _bytes;");
    writer.blank();
    writer.line("/// <summary>Where the current struct starts</summary>");
    writer.line("private int _start;");
    writer.blank();
    writer.line("internal Enumerator(global::System.ReadOnlySpan<byte> bytes)");
    writer.line("{");
    writer.indent();
    writer.line("_bytes = bytes;");
    writer.line(format!("_start = -{size};"));
    writer.close("}");
    writer.blank();
    summary(
        writer,
        &["The struct that <see cref=\"MoveNext\"/> moved to.".to_owned()],
    );
    writer.line(format!(
        "public readonly {structure} Current => new(_bytes.Slice(_start, {size}), 0);"
    ));
    writer.blank();
    summary(
        writer,
        &["Moves to the next struct, and returns false after the last.".to_owned()],
    );
    writer.line("public bool MoveNext()");
    writer.line("{");
    writer.indent();
    writer.line(format!("var next = _start + {size};"));
    writer.line("if (next >= _bytes.Length)");
    writer.line("{");
    writer.indent();
    writer.line("return false;");
    writer.close("}");
    writer.blank();
    writer.line("_start = next;");
    writer.line("return true;");
    writer.close("}");
    writer.close("}");
}

/// The local `writer` of a message's sized body, made by its `sizer`, which
/// writes `into` the caller's `bytes` or into new bytes
fn create_writer(writer: &mut CodeWriter, into: bool) {
    writer.line(if into {
        "var writer = sizer.CreateWriter(bytes);"
    } else {
        "var writer = sizer.CreateWriter();"
    });
}

/// What a message's sized body returns: the length of the table written
/// `into` the caller's bytes, as `SerializeInto()` returns, or the new bytes
fn return_written(writer: &mut CodeWriter, into: bool) {
    writer.line(if into {
        "return writer.ByteLength;"
    } else {
        "return writer.Bytes;"
    });
}

/// A line that declares a type, and the `{` of its block on a line of its
/// own, after which the block's lines are indented
fn open_block(writer: &mut CodeWriter, declaration: impl AsRef<str>) {
    writer.line(declaration);
    writer.line("{");
    writer.indent();
}

/// `declaration => value;` of a property or method, broken after the `=>`
/// when it doesn't fit on one line
fn expression_body(writer: &mut CodeWriter, declaration: &str, value: &str) {
    let line = format!("{declaration} => {value};");
    if writer.fits(&STYLE, &line) {
        writer.line(line);
        return;
    }

    writer.line(format!("{declaration} =>"));
    writer.indent();
    writer.line(format!("{value};"));
    writer.dedent();
}

/// `target value;`, broken after the `=` of `target` when it doesn't fit on
/// one line
fn assignment(writer: &mut CodeWriter, target: &str, value: &str) {
    let line = format!("{target}{value};");
    if writer.fits(&STYLE, &line) {
        writer.line(line);
        return;
    }

    writer.line(target.trim_end());
    writer.indent();
    writer.line(format!("{value};"));
    writer.dedent();
}

/// `target` and the sum of `terms`, each on a line of its own after the `=`
/// of `target` when they don't fit on one line
fn sum(writer: &mut CodeWriter, target: &str, terms: &[String]) {
    let line = format!("{target}{};", terms.join(" + "));
    if writer.fits(&STYLE, &line) {
        writer.line(line);
        return;
    }

    writer.line(target.trim_end());
    writer.indent();
    for (index, term) in terms.iter().enumerate() {
        let sign = if index == 0 { "" } else { "+ " };
        let end = if index + 1 == terms.len() { ";" } else { "" };
        writer.line(format!("{sign}{term}{end}"));
    }
    writer.dedent();
}

/// `count` items of `size` bytes, in a `long`, of which a byte each is
/// `count` itself, which a sum that starts with a `long` makes one
fn times(size: u64, count: &str) -> String {
    if size == 1 {
        count.to_owned()
    } else {
        format!("{size}L * {count}")
    }
}

/// The bytes of a struct from `offset`, as a span
fn bytes_from(offset: usize) -> String {
    if offset == 0 {
        "bytes".to_owned()
    } else {
        format!("bytes[{offset}..]")
    }
}

/// A `<summary>` of lines of XML text, on one line when it's one line, and
/// each paragraph, which an empty line ends, in a `<para>` when it has several
fn summary(writer: &mut CodeWriter, lines: &[String]) {
    let paragraphs: Vec<&[String]> = lines
        .split(String::is_empty)
        .filter(|paragraph| !paragraph.is_empty())
        .collect();

    match paragraphs.as_slice() {
        [] => {}
        [[line]] => writer.line(format!("/// <summary>{line}</summary>")),
        [paragraph] => {
            writer.line("/// <summary>");
            for line in *paragraph {
                writer.line(format!("/// {line}"));
            }
            writer.line("/// </summary>");
        }
        paragraphs => {
            writer.line("/// <summary>");
            for paragraph in paragraphs {
                writer.line("/// <para>");
                for line in *paragraph {
                    writer.line(format!("/// {line}"));
                }
                writer.line("/// </para>");
            }
            writer.line("/// </summary>");
        }
    }
}

/// A schema's documentation as the XML of C#'s documentation comments, with
/// Markdown's code spans as `<c>` elements. A code span starts at every other
/// backtick, and ends at the next or at the end of the line.
fn schema_docs(docs: &[String]) -> Vec<String> {
    docs.iter()
        .map(|line| {
            let mut converted = String::with_capacity(line.len());
            for (index, part) in line.split('`').enumerate() {
                if index % 2 == 1 {
                    converted.push_str("<c>");
                    converted.push_str(&xml_text(part));
                    converted.push_str("</c>");
                } else {
                    converted.push_str(&xml_text(part));
                }
            }
            converted.trim_end().to_owned()
        })
        .collect()
}

/// Text in XML, with `&`, `<` and `>` as entities, and U+FFFE and U+FFFF,
/// which XML can't hold even as references, as replacement characters
fn xml_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\u{FFFE}' | '\u{FFFF}' => escaped.push(char::REPLACEMENT_CHARACTER),
            character => escaped.push(character),
        }
    }
    escaped
}

/// A reference to a type in documentation
fn cref(name: &str) -> String {
    format!("<see cref=\"{name}\"/>")
}

/// A field's property, in `PascalCase`, which can't be a keyword, with a `_`
/// after it if it would clash with a member of the generated code or name its
/// own definition's reader or fields
fn member(name: &str, definition: &str) -> String {
    let member = pascal_case(name);
    let names_its_type = member
        .strip_prefix(definition)
        .is_some_and(|rest| rest.is_empty() || rest == "Fields");
    if MEMBERS.contains(&member.as_str()) || names_its_type {
        format!("{member}_")
    } else {
        member
    }
}

/// The value of an optional field that isn't null, from its property: a
/// string's, which C# knows isn't null once it's compared, and the value of
/// every other field's `Nullable<T>`
fn present(field_type: FieldType, property: &str) -> String {
    match field_type {
        FieldType::String => property.to_owned(),
        _ => format!("{property}.GetValueOrDefault()"),
    }
}

/// Whether a field that may be missing has a `Has<Field>` property, since
/// its getter returns a value that a table could hold too when the table
/// lacks it: a scalar's default, or an empty span, view or default reader.
/// A string and a struct read as `null`, which tells.
const fn has_presence_member(field_type: FieldType) -> bool {
    !matches!(field_type, FieldType::String | FieldType::Struct(_))
}

/// The property that tells whether a table holds a field, `Has<Field>`, with
/// a `_` after it for as long as it would clash with another member of the
/// reader: its type's name, which C# reserves for constructors, or another
/// field's property. The checker keeps fields from taking the names of those
/// of scalars, but a field of any other type may take one.
fn presence_member(field: &str, definition: &Definition) -> String {
    let mut name = pascal_case(&format!("has_{field}"));
    while name == definition.name
        || definition
            .fields
            .iter()
            .any(|other| member(&other.name, &definition.name) == name)
    {
        name.push('_');
    }

    name
}

/// The conditions on which a field that a later version or revision of its
/// table added is missing from a table, and present
struct SinceCondition {
    missing: String,
    present: String,
}

/// The conditions of a field that `added`, in the reader of a message, at
/// the root, or of a nested table, whose offsets count from its position.
/// The offset of a field that a later revision added may still be 0, as
/// padding before an aligned first value reads, which the getter checks
/// once it's read.
fn since_condition(added: Added, is_root: bool) -> SinceCondition {
    let (first, end) = match added {
        Added::Version(since) => {
            return SinceCondition {
                missing: format!("_version < {since}"),
                present: format!("_version >= {since}"),
            };
        }
        Added::Revision { end } if is_root => ("_reader.RootOffset(0)", end),
        Added::Revision { end } => ("_reader.FieldOffset(_position, 0) - _position", end),
    };

    SinceCondition {
        missing: format!("{first} < {end}"),
        present: format!("{first} >= {end}"),
    }
}

/// A scalar's default as a C# expression of its type: an integer as it is,
/// which converts to its type as a constant, a `float32` with an `f`, in the
/// fewest digits that read back as it, and a `float16` as that `float` cast
/// to a `Half`, which C# converts to only explicitly
fn literal(value: ScalarValue, scalar: Scalar) -> String {
    match value {
        ScalarValue::Bool(value) => value.to_string(),
        ScalarValue::Integer(value) => value.to_string(),
        // The default is the float16 nearest the schema's value already,
        // which a float holds exactly, so the cast doesn't round it
        #[allow(clippy::cast_possible_truncation)]
        ScalarValue::Float(value) if scalar == Scalar::Float16 => {
            format!("(global::System.Half){:?}f", value as f32)
        }
        // The default is the float32 nearest the schema's value already
        #[allow(clippy::cast_possible_truncation)]
        ScalarValue::Float(value) if scalar == Scalar::Float32 => format!("{:?}f", value as f32),
        ScalarValue::Float(value) => format!("{value:?}"),
    }
}

/// The type and file name of a schema's file name, in `PascalCase`: its runs
/// of ASCII letters and digits, each from a capital letter, after `Schema`
/// when it doesn't start with a letter, such as `PointCloud` of
/// `point_cloud`. It's the schema's namespace, unless `--package` names one.
fn type_name_of(stem: &str) -> String {
    let name: String = stem
        .split(|character: char| !character.is_ascii_alphanumeric())
        .map(|word| {
            let mut characters = word.chars();
            characters.next().map_or_default(|first| {
                first.to_ascii_uppercase().to_string() + characters.as_str()
            })
        })
        .collect();

    if name.starts_with(|character: char| character.is_ascii_alphabetic()) {
        name
    } else {
        format!("Schema{name}")
    }
}

/// One of `--package`'s names in a namespace: with a `_` for each `$`, which
/// Java's names may hold and C#'s can't, and as a verbatim identifier, after
/// an `@`, when it's a keyword
fn namespace_name(name: &str) -> String {
    let name = name.replace('$', "_");
    if KEYWORDS.contains(&name.as_str()) {
        format!("@{name}")
    } else {
        name
    }
}

/// The schema fixes the position and width of the unsigned version slot.
fn version_getter(layout: Layout) -> String {
    let width = offset_type_name(layout.offset_type);
    format!("Get{width}({})", layout.version_position())
}

/// The name of an offset type in the runtime's `OffsetType`
const fn offset_type_name(offset_type: OffsetType) -> &'static str {
    match offset_type {
        OffsetType::Uint8 => "UInt8",
        OffsetType::Uint16 => "UInt16",
        OffsetType::Uint32 => "UInt32",
    }
}

/// `Float32` in `GetFloat32()`, as the runtime names its getters and setters,
/// and `UInt8` for a bool, which a uint8 stores
const fn method_name(scalar: Scalar) -> &'static str {
    match scalar.stored() {
        Scalar::Bool | Scalar::Uint8 => "UInt8",
        Scalar::Int8 => "Int8",
        Scalar::Int16 => "Int16",
        Scalar::Uint16 => "UInt16",
        Scalar::Int32 => "Int32",
        Scalar::Uint32 => "UInt32",
        Scalar::Int64 => "Int64",
        Scalar::Uint64 => "UInt64",
        Scalar::Float16 => "Float16",
        Scalar::Float32 => "Float32",
        Scalar::Float64 => "Float64",
    }
}

/// `UInt32` in `BinaryPrimitives.ReadUInt32LittleEndian()`, of the scalars
/// wider than a byte
fn binary_name(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Int16 => "Int16",
        Scalar::Uint16 => "UInt16",
        Scalar::Int32 => "Int32",
        Scalar::Uint32 => "UInt32",
        Scalar::Int64 => "Int64",
        Scalar::Uint64 => "UInt64",
        Scalar::Float16 => "Half",
        Scalar::Float32 => "Single",
        Scalar::Float64 => "Double",
        Scalar::Bool | Scalar::Int8 | Scalar::Uint8 => {
            unreachable!("a byte is read and written as it is")
        }
    }
}

/// C#'s type of a scalar, which has unsigned types of every width, and
/// `System.Half` for a float16, which the runtime reads and writes as its bits
const fn scalar_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "bool",
        Scalar::Int8 => "sbyte",
        Scalar::Uint8 => "byte",
        Scalar::Int16 => "short",
        Scalar::Uint16 => "ushort",
        Scalar::Int32 => "int",
        Scalar::Uint32 => "uint",
        Scalar::Int64 => "long",
        Scalar::Uint64 => "ulong",
        Scalar::Float16 => "global::System.Half",
        Scalar::Float32 => "float",
        Scalar::Float64 => "double",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_type_name_of() {
        let cases = [
            ("shapes", "Shapes"),
            ("all_types", "AllTypes"),
            ("point-cloud.v1", "PointCloudV1"),
            ("pointCloud", "PointCloud"),
            ("_hidden", "Hidden"),
            ("2d", "Schema2d"),
            ("", "Schema"),
            ("été", "T"),
        ];

        for (stem, name) in cases {
            assert_eq!(type_name_of(stem), name, "{stem}");
        }
    }

    #[test]
    fn test_namespace_name() {
        assert_eq!(namespace_name("Example"), "Example");
        assert_eq!(namespace_name("event"), "@event");
        assert_eq!(namespace_name("global"), "@global");
        assert_eq!(namespace_name("a$b"), "a_b");
    }

    /// An array of bools reads as its bytes, in place, with a note after the
    /// field's own documentation, and is written from bools
    #[test]
    fn test_arrays_of_bools_read_their_bytes_and_write_bools() {
        let source = "message Flags {\n    /// Set ones\n    set: [bool];\n    other: [bool];\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "flags", "header", &Options::default())[0].contents;

        let documented = "    /// <summary>
    /// <para>
    /// Set ones
    /// </para>
    /// <para>
    /// A byte for each bool, which is true where it isn't 0
    /// </para>
    /// </summary>
    public global::System.ReadOnlySpan<byte> Set => _reader.GetUInt8Array(_reader.RootOffset(0));
";
        let undocumented =
            "    /// <summary>A byte for each bool, which is true where it isn't 0</summary>
    public global::System.ReadOnlySpan<byte> Other => _reader.GetUInt8Array(_reader.RootOffset(1));
";
        assert!(code.contains(documented), "{code}");
        assert!(code.contains(undocumented), "{code}");
        assert!(
            code.contains("public required global::System.ReadOnlyMemory<bool> Set { get; init; }"),
            "{code}"
        );
        assert!(code.contains("sizer.AddBoolArray(Set.Length);"), "{code}");
        assert!(
            code.contains("writer.SetBoolArray(1, Other.Span);"),
            "{code}"
        );
    }

    /// A message's own strings are encoded into a scratch, those of adjacent
    /// fields as one run and an optional one as a run of its own, and written
    /// with a copy of each run, where `SerializeCounted()` and
    /// `SerializeInto()` count them. A nested table without strings takes no
    /// cursor.
    #[test]
    fn test_serialize_encodes_a_messages_strings_in_runs() {
        let source = "message Entry {\n    key: string;\n    name: string;\n    count: uint32;\n    \
                      note: string?;\n    values: [uint8];\n    inner: Inner;\n}\n\
                      table Inner {\n    count: uint32;\n    values: [uint8];\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "entries", "header", &Options::default())[0].contents;

        let room = "        var room =
            global::Tafla.StringScratch.Room(Key, global::Tafla.OffsetType.UInt32)
            + global::Tafla.StringScratch.Room(Name, global::Tafla.OffsetType.UInt32)
            + (Note is null ? 0 : global::Tafla.StringScratch.Room(Note, global::Tafla.OffsetType.UInt32));
        if (room <= global::Tafla.StringScratch.MaxRoom)
        {
";
        let encodes = "            var strings = global::Tafla.StringScratch.Rent(room);
            var end0 = strings.Encode(0, Key, global::Tafla.OffsetType.UInt32);
            end0 = strings.Encode(end0, Name, global::Tafla.OffsetType.UInt32);
            var end3 = Note is null ? end0 : strings.Encode(end0, Note, global::Tafla.OffsetType.UInt32);
";
        let sizes = "            sizer.AddEncodedStrings(end0);
            sizer.AddUInt32();
            sizer.AddEncodedStrings(end3 - end0);
            sizer.AddUInt8Array(Values.Length);
";
        let writes = "            writer.SetEncodedStrings(0, count: 2, strings.Encoded(0, end0));
            writer.SetUInt32(2, Count);
            if (Note is null)
            {
                writer.SetAbsent(3);
            }
            else
            {
                writer.SetEncodedStrings(3, count: 1, strings.Encoded(end0, end3));
            }
            writer.SetUInt8Array(4, Values.Span);
            writer.SetTable(5, alignment: 1);
            Inner.WriteTo(ref writer);
            strings.Return();

            return writer.Bytes;
        }

        // Strings that may take more room than a scratch has are counted, and then encoded
        return SerializeCounted();
";
        for expected in [room, encodes, sizes, writes] {
            assert!(code.contains(expected), "{expected}\n{code}");
        }

        // The strings are counted where a scratch has no room for them, by
        // SerializeCounted(), which the JIT doesn't inline, and by
        // SerializeInto(), which share the message's AddTo() and WriteTo(),
        // and encoded straight into the table by SerializeTo()
        let counted = "    [global::System.Runtime.CompilerServices.MethodImpl(global::System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    private byte[] SerializeCounted()
    {
        var sizer = new global::Tafla.TableSizer(6, Entry.TableLayout);
        AddTo(ref sizer);

        var writer = sizer.CreateWriter();
        WriteTo(ref writer);

        return writer.Bytes;
    }
";
        let into = "        var writer = sizer.CreateWriter(bytes);
        WriteTo(ref writer);
";
        let add_to = "    private void AddTo(ref global::Tafla.TableSizer sizer)
    {
        sizer.AddString(Key);
";
        for expected in [counted, into, add_to] {
            assert!(code.contains(expected), "{expected}\n{code}");
        }
        assert_eq!(code.matches("sizer.AddString(Key);").count(), 1, "{code}");
        assert_eq!(code.matches("writer.SetString(1, Name);").count(), 2);
        assert_eq!(code.matches("StringScratch.Rent").count(), 1);
        assert!(!code.contains("StringCursor"), "{code}");
    }

    /// A message of fixed fields and a string after them is written whole,
    /// with the string copied from the scratch after them, in its layout's
    /// offset type
    #[test]
    fn test_serialize_encodes_the_string_of_a_message_written_whole() {
        let source = "message Tag (offset_type: uint16) {\n    id: uint32;\n    name: string;\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "tags", "header", &Options::default())[0].contents;

        let whole = "            var strings = global::Tafla.StringScratch.Rent(room);
            var end = strings.Encode(0, Name, global::Tafla.OffsetType.UInt16);
            var table = global::Tafla.TableWriter.CreateTableBytes(2, Tag.TableLayout, 8 + (long)end);
            global::System.Span<byte> bytes = table;

            global::System.Buffers.Binary.BinaryPrimitives.WriteUInt16LittleEndian(bytes, 4);
            global::System.Buffers.Binary.BinaryPrimitives.WriteUInt16LittleEndian(bytes[2..], 8);
            global::System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(bytes[4..], Id);
            strings.Encoded(0, end).CopyTo(bytes[8..]);
            strings.Return();

            return table;
        }

        // Strings that may take more room than a scratch has are counted, and then encoded
        return SerializeCounted();
";
        assert!(code.contains(whole), "{code}");

        let counted = "    private byte[] SerializeCounted()
    {
        var length = global::Tafla.TableSizer.Utf8Length(Name);
";
        assert!(code.contains(counted), "{code}");
    }

    /// A message without strings of its own encodes its vectors of strings,
    /// and those of its nested tables and vectors' items, with a cursor that
    /// rents the thread's scratch once one fits, which its nested tables that
    /// hold vectors of strings take, while a table's own strings are counted,
    /// and `SerializeInto()` counts every string, with a cursor without a
    /// scratch for its tables, and the message has no `SerializeCounted()`
    #[test]
    fn test_serialize_of_a_message_with_vectors_of_strings_encodes_them_with_a_cursor() {
        let source = "message Catalog {\n    id: uint32;\n    names: [string];\n    entries: [Entry];\n    \
                      first: Entry;\n    point: Point;\n    note: Note;\n}\n\
                      table Entry {\n    name: string;\n    tags: [string];\n}\n\
                      table Point {\n    x: float32;\n    values: [uint8];\n}\n\
                      table Note {\n    text: string;\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "catalogs", "header", &Options::default())[0].contents;

        let serialize = "    public byte[] Serialize()
    {
        // The strings are encoded once, into the thread's scratch, and copied into the table
        var strings = global::Tafla.StringCursor.Lazy();
        var sizer = new global::Tafla.TableSizer(6, Catalog.TableLayout);
        sizer.AddUInt32();
        strings.AddStringVector(ref sizer, Names.Span);
        sizer.AddVector(Entries.Length);
        foreach (ref readonly var item in Entries.Span)
        {
            item.AddTo(ref sizer, ref strings);
        }
        First.AddTo(ref sizer, ref strings);
        Point.AddTo(ref sizer);
        Note.AddTo(ref sizer);

        var writer = sizer.CreateWriter();
        strings.Rewind();
        writer.SetUInt32(0, Id);
        strings.SetStringVector(ref writer, 1, Names.Span);
";
        let returned = "        Note.WriteTo(ref writer);
        strings.Return();

        return writer.Bytes;
    }
";
        let into = "    public int SerializeInto(byte[] bytes)
    {
        var strings = default(global::Tafla.StringCursor);
        var sizer = new global::Tafla.TableSizer(6, Catalog.TableLayout);
        sizer.AddUInt32();
        sizer.AddStringVector(Names.Span);
";
        let entry = "    internal void AddTo(ref global::Tafla.TableSizer sizer, ref global::Tafla.StringCursor strings)
    {
        var parent = sizer.StartTable(2);
        sizer.AddString(Name);
        strings.AddStringVector(ref sizer, Tags.Span);
        sizer.EndTable(parent);
    }
";
        let note = "    internal void AddTo(ref global::Tafla.TableSizer sizer)
    {
        var parent = sizer.StartTable(1);
        sizer.AddString(Text);
        sizer.EndTable(parent);
    }
";
        for expected in [serialize, returned, into, entry, note] {
            assert!(code.contains(expected), "{expected}\n{code}");
        }
        assert!(code.contains("writer.SetString(0, Name);"), "{code}");
        assert!(
            code.contains("strings.SetStringVector(ref writer, 1, Tags.Span);"),
            "{code}"
        );
        assert!(
            code.contains("writer.SetStringVector(1, Names.Span);"),
            "{code}"
        );
        assert_eq!(code.matches("strings.Rewind();").count(), 1, "{code}");
        assert_eq!(
            code.matches("item.AddTo(ref sizer, ref strings);").count(),
            2
        );
        assert!(!code.contains("StringScratch.Rent"), "{code}");
        assert!(!code.contains("SerializeCounted"), "{code}");
    }

    /// A message whose strings are a table's own strings, without a vector of
    /// strings, takes no cursor: they're counted and encoded into the table
    #[test]
    fn test_serialize_of_a_message_with_only_nested_strings_counts_them() {
        let source = "message Shelf {\n    id: uint32;\n    books: [Book];\n}\n\
                      table Book {\n    title: string;\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "shelves", "header", &Options::default())[0].contents;

        assert!(!code.contains("StringCursor"), "{code}");
        assert!(!code.contains("StringScratch.Rent"), "{code}");
        assert_eq!(code.matches("sizer.AddString(Title);").count(), 1, "{code}");
    }

    /// A message with strings of its own and a vector of strings in a nested
    /// table encodes its own into the scratch, which the cursor then
    /// continues with the vector, and its `SerializeCounted()` counts both,
    /// with a cursor without a scratch for the table
    #[test]
    fn test_serialize_continues_the_messages_own_strings_with_a_cursor() {
        let source = "message Page {\n    title: string;\n    body: Body;\n}\n\
                      table Body {\n    text: string;\n    lines: [string];\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "pages", "header", &Options::default())[0].contents;

        let encodes = "            var scratch = global::Tafla.StringScratch.Rent(room);
            var end0 = scratch.Encode(0, Title, global::Tafla.OffsetType.UInt32);
            var strings = new global::Tafla.StringCursor(scratch, end0);

            var sizer = new global::Tafla.TableSizer(2, Page.TableLayout);
            sizer.AddEncodedStrings(end0);
            Body.AddTo(ref sizer, ref strings);

            var writer = sizer.CreateWriter();
            strings.Rewind();
            writer.SetEncodedStrings(0, count: 1, scratch.Encoded(0, end0));
            writer.SetTable(1, alignment: 1);
            Body.WriteTo(ref writer, ref strings);
            strings.Return();
";
        let counted = "    private byte[] SerializeCounted()
    {
        var strings = default(global::Tafla.StringCursor);
        var sizer = new global::Tafla.TableSizer(2, Page.TableLayout);
        AddTo(ref sizer, ref strings);

        var writer = sizer.CreateWriter();
        WriteTo(ref writer, ref strings);

        return writer.Bytes;
    }
";
        let write_to = "    private void WriteTo(ref global::Tafla.TableWriter writer, ref global::Tafla.StringCursor strings)
    {
        writer.SetString(0, Title);
        writer.SetTable(1, alignment: 1);
        Body.WriteTo(ref writer, ref strings);
    }
";
        let body = "        sizer.AddString(Text);
        strings.AddStringVector(ref sizer, Lines.Span);
";
        for expected in [encodes, counted, write_to, body] {
            assert!(code.contains(expected), "{expected}\n{code}");
        }
        assert_eq!(code.matches("strings.Return();").count(), 1, "{code}");
    }

    /// A message's `SerializeTo()` takes the memory of a caller's buffer
    /// writer with the most bytes that the message can take, the rooms of
    /// its strings in its offset type, the lengths of its arrays and its
    /// nested tables' `MaxByteLength()`, those of a vector's items in a loop,
    /// writes it into that memory with a writer, encoding each string there,
    /// and copies a message whose room is more than an array's from new bytes
    #[test]
    fn test_serialize_to_writes_a_message_into_a_buffer_writer() {
        let source = "message Entry {\n    key: string;\n    note: string?;\n    values: [float64];\n    \
                      inner: Inner;\n    items: [Inner]?;\n    tags: [Tag];\n}\n\n\
                      table Inner {\n    name: string;\n    ids: [uint16];\n}\n\n\
                      table Tag {\n    labels: [string];\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "entries", "header", &Options::default())[0].contents;

        // 6 offsets of 4 bytes, the array's count and padding, and the
        // vectors' counts: the nested table, of 2 offsets, a count and its
        // padding, is aligned to 4 already
        let room = "    public int SerializeTo(global::System.Buffers.IBufferWriter<byte> bufferWriter)
    {
        var room =
            44L
            + global::Tafla.StringScratch.Room(Key, global::Tafla.OffsetType.UInt32)
            + (Note is null ? 0 : global::Tafla.StringScratch.Room(Note, global::Tafla.OffsetType.UInt32))
            + 8L * Values.Length
            + Inner.MaxByteLength()
            + (Items is null ? 0 : 4L * Items.GetValueOrDefault().Length)
            + 4L * Tags.Length;
        if (Items is not null)
        {
            foreach (ref readonly var item in Items.GetValueOrDefault().Span)
            {
                room += item.MaxByteLength();
            }
        }
        foreach (ref readonly var item in Tags.Span)
        {
            room += item.MaxByteLength();
        }

        if (room > global::Tafla.BufferWriterTable.MaxRoom)
        {
            // A message whose room is more than an array's is written into new bytes, and copied
            return global::Tafla.BufferWriterTable.Write(bufferWriter, Serialize());
        }

        var table = global::Tafla.BufferWriterTable.Get(bufferWriter, room);
        var strings = default(global::Tafla.StringCursor);
        var writer = table.CreateWriter(6, Entry.TableLayout);
        writer.SetString(0, Key);
";
        let tags = "            items5[item].WriteTo(ref writer, ref strings);\n";
        let finish = "        return table.Finish(in writer, 6, Entry.TableLayout);
    }
";
        let inner = "    internal long MaxByteLength() =>
        13L + global::Tafla.StringScratch.Room(Name, global::Tafla.OffsetType.UInt32) + 2L * Ids.Length;
";
        let tag = "    internal long MaxByteLength() =>
        4L + global::Tafla.StringScratch.VectorRoom(Labels.Span, global::Tafla.OffsetType.UInt32);
";
        for expected in [room, tags, finish, inner, tag] {
            assert!(code.contains(expected), "{expected}\n{code}");
        }
    }

    /// A message written whole is written into a buffer writer's memory at
    /// the same positions, its string encoded straight into it, with a
    /// room of its count in the message's offset type, and one of fixed
    /// fields alone takes a constant room
    #[test]
    fn test_serialize_to_writes_a_message_whole_into_a_buffer_writer() {
        let source = "message Tag (offset_type: uint8) {\n    id: uint32;\n    name: string;\n}\n\n\
                      message Point (offset_type: uint16) {\n    x: float32;\n    y: float32;\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "tags", "header", &Options::default())[0].contents;

        let tag = "        var room = 6L + global::Tafla.StringScratch.Room(Name, global::Tafla.OffsetType.UInt8);
        if (room > global::Tafla.BufferWriterTable.MaxRoom)
        {
            // A message whose room is more than an array's is written into new bytes, and copied
            return global::Tafla.BufferWriterTable.Write(bufferWriter, Serialize());
        }

        var table = global::Tafla.BufferWriterTable.Get(bufferWriter, room);
        global::System.Span<byte> bytes = table.Bytes;

        bytes[0] = 2;
        bytes[1] = 6;
        global::System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(bytes[2..], Id);
        var end = table.Encode(6, Name, global::Tafla.OffsetType.UInt8);

        return table.Finish(2, Tag.TableLayout, end);
";
        let point =
            "    public int SerializeTo(global::System.Buffers.IBufferWriter<byte> bufferWriter)
    {
        var table = global::Tafla.BufferWriterTable.Get(bufferWriter, 12);
";
        for expected in [tag, point] {
            assert!(code.contains(expected), "{expected}\n{code}");
        }
        assert!(code.contains("        return table.Finish(2, Point.TableLayout, 12);\n"));
    }

    #[test]
    fn test_literal() {
        let cases = [
            (ScalarValue::Bool(true), Scalar::Bool, "true"),
            (ScalarValue::Integer(-1), Scalar::Int64, "-1"),
            (
                ScalarValue::Integer(i128::from(i64::MIN)),
                Scalar::Int64,
                "-9223372036854775808",
            ),
            (
                ScalarValue::Integer(i128::from(u64::MAX)),
                Scalar::Uint64,
                "18446744073709551615",
            ),
            // A float32's default is the float32 nearest the schema's value
            (
                ScalarValue::Float(f64::from(0.1_f32)),
                Scalar::Float32,
                "0.1f",
            ),
            (
                ScalarValue::Float(f64::from(f32::MAX)),
                Scalar::Float32,
                "3.4028235e38f",
            ),
            // A float16's is the float16 nearest it, cast from its float
            (
                ScalarValue::Float(1.5),
                Scalar::Float16,
                "(global::System.Half)1.5f",
            ),
            (
                ScalarValue::Float(-0.0),
                Scalar::Float16,
                "(global::System.Half)-0.0f",
            ),
            (ScalarValue::Float(-0.5), Scalar::Float64, "-0.5"),
            (ScalarValue::Float(-0.0), Scalar::Float64, "-0.0"),
            (ScalarValue::Float(7.0), Scalar::Float64, "7.0"),
            (ScalarValue::Float(1e100), Scalar::Float64, "1e100"),
        ];

        for (value, scalar, expected) in cases {
            assert_eq!(literal(value, scalar), expected, "{value:?}");
        }
    }

    #[test]
    fn test_schema_docs() {
        assert_eq!(
            schema_docs(&["A <b> & `x < y` and `open".to_owned()]),
            ["A &lt;b&gt; &amp; <c>x &lt; y</c> and <c>open</c>"]
        );
    }
}

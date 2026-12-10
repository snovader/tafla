//! Go for the module `github.com/snovader/tafla/go`. Messages and tables are
//! readers that hold their bytes and read fields lazily, returning strings and
//! arrays in place; they're written from structs of their fields, which a
//! `TableSizer` sizes and a `TableWriter` writes, nested tables in place.
//! Structs are plain structs of exported fields, read and written at fixed
//! offsets, which implement `encoding`'s binary marshaling interfaces. An
//! array of a struct whose Go struct lies in memory as its bytes do is read
//! in place too, where the bytes are aligned to it on a little-endian host.
//! A float16 is read and written as a float32, which holds every float16,
//! rounded to the nearest float16 when it's written, and an array of float16s
//! as `tafla.Float16`s, their bits, in place, as other arrays are.
//! An enum is a defined type of its integer type, which holds any integer of
//! that type, with a constant of the type for each of its values, named
//! `<Enum><Value>`. A field of an enum is read and written as the enum's
//! type, by a conversion that compiles to nothing, and an array of enums as
//! an array of their integer type.
//!
//! Each schema generates a package of its own, in one file named after the
//! package, so that a schema's file name can't make the file a test or
//! constrain its build, as a `_test` or `_windows` suffix would. A command
//! that generates Go takes one schema, since two packages can't share the
//! directory that it writes to.
//!
//! The fields whose sizes the schema fixes, scalars, structs and nested
//! tables of only such fields, the generated code lays out itself, as it lays
//! out structs, since Go's compiler keeps a sizer's and a writer's fields in
//! memory rather than in registers at every field: a table's first such
//! fields, which the sizer and the writer take together, a nested table of
//! only such fields, which they take whole, and a message of only such
//! fields and a string after them, which the generated code writes into the
//! bytes that `tafla.AppendTable()` returns, without a sizer and a writer.
//!
//! A field that may be missing from a table, optional or added `since` a
//! version, is read after checks that find it there. A scalar's getter
//! returns its default where the table lacks it, and its `Has<Field>()`
//! tells whether the table holds it; any other field's getter returns
//! whether the table holds it after its value, as Go's comma-ok reads do, so
//! that no caller takes the zero value of a nested table, which reads nothing,
//! for one that the table holds. An optional field is written from a
//! `tafla.Optional`, whose zero value is absent.
//!
//! Everything that a schema names is exported, in `PascalCase`, beside the
//! functions and constants of messages, `New<Message>`, `<Message>VersionOf`,
//! `<Message>FormatVersion` and `<Message>FirstVersion`, and of structs,
//! `Read<Struct>`, which the checker keeps declarations from taking, as it
//! keeps the constant of an enum's value from taking any name of the
//! package. The generated code's own helpers are unexported methods, and
//! each struct's `read<Struct>()`, which can't clash with them.

use super::fixed::FixedSizes;
use super::prose::indefinite_article;
use super::writer::CodeWriter;
use super::{GeneratedFile, Options};
use crate::model::{
    Added, Definition, Enum, Field, FieldType, Kind, Layout, NESTED_OFFSET_SIZE, OffsetType,
    Presence, Scalar, ScalarValue, Schema, strongly_connected_components,
};

/// The runtime's module, unless [`Options::runtime`] names another. The
/// generated code imports it as `tafla`, whatever its path's last element.
const RUNTIME: &str = "github.com/snovader/tafla/go";

/// Go's keywords, which a package can't be named, nor can an importable one
/// be named `main`
const KEYWORDS: [&str; 25] = [
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];

/// The methods that the generated types declare beside a schema's fields,
/// which exported fields and getters would clash with, so names take a `_`
/// after them: the binary marshaling methods of structs and of messages'
/// fields, the readers' `Fields()` and `ReadFields()`, which read a table
/// whole, and the
/// methods whose signatures `go vet` checks, which a getter
/// that takes no arguments and returns an error too would fail. They're Go's
/// names, which a field's exported name is compared with, since several
/// fields' names can export as one: `marshal_j_s_o_n` as `MarshalJSON`.
const MEMBERS: [&str; 24] = [
    "AppendBinary",
    "As",
    "Fields",
    "Format",
    "GobDecode",
    "GobEncode",
    "Is",
    "MarshalBinary",
    "MarshalJSON",
    "MarshalXML",
    "Peek",
    "ReadByte",
    "ReadFields",
    "ReadFrom",
    "ReadRune",
    "Scan",
    "Seek",
    "UnmarshalBinary",
    "UnmarshalJSON",
    "UnmarshalXML",
    "UnreadByte",
    "UnreadRune",
    "WriteByte",
    "WriteTo",
];

/// The receivers of the generated methods, which no local or parameter takes
const READER: &str = "t";
const FIELDS: &str = "f";
const STRUCT: &str = "s";
const VIEW: &str = "v";

/// The error that a getter returns, in documentation
const DECODE_ERROR: &str = "[*tafla.DecodeError]";

pub fn generate(
    schema: &Schema,
    stem: &str,
    file_name: &str,
    options: &Options,
) -> Vec<GeneratedFile> {
    let runtime = options.runtime.as_deref().unwrap_or(RUNTIME);
    let generator = Generator::new(schema);
    let package = package_name(stem);

    let mut writer = CodeWriter::new("\t");
    // The form that tools such as linters recognize as generated code
    writer.line(format!(
        "// Code generated by tafla-gen from {file_name}. DO NOT EDIT."
    ));
    writer.blank();
    writer.line(format!("package {package}"));
    generator.imports(&mut writer, runtime);

    for enumeration in &schema.enums {
        enumeration_type(&mut writer, enumeration);
    }

    for (index, definition) in schema.definitions.iter().enumerate() {
        match definition.kind {
            Kind::Message(layout) => generator.message(&mut writer, definition, layout),
            Kind::Table => generator.table(&mut writer, definition),
            Kind::Struct(_) => generator.structure(&mut writer, definition),
        }
        if !definition.is_struct() {
            if generator.readable_whole[index] {
                generator.fields_reader(&mut writer, index);
                generator.read_fields(&mut writer, index);
            }
            generator.fields_struct(&mut writer, index);
        }

        if schema.is_item(index) {
            if definition.is_struct() {
                struct_array_view(&mut writer, definition, lies_in_place(schema, index));
            } else {
                vector_view(&mut writer, definition);
            }
        }
    }

    // Named after the package, which is made of lowercase letters and
    // digits, and can end in `_`, so that Go's tools don't take a suffix of
    // the schema's file name as a build constraint
    vec![GeneratedFile {
        path: format!("{package}.go"),
        contents: writer.finish(),
    }]
}

/// The package of the code generated from the schema `stem`: its ASCII
/// letters and digits, in lowercase, as Go names packages. A keyword, or
/// `main`, which names a program rather than a package to import, takes a
/// `_` after it, and a name that would be empty or start with a digit is
/// prefixed with `schema`.
fn package_name(stem: &str) -> String {
    let name: String = stem
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_lowercase())
        .collect();

    if name.is_empty() || name.starts_with(|character: char| character.is_ascii_digit()) {
        format!("schema{name}")
    } else if KEYWORDS.contains(&name.as_str()) || name == "main" {
        format!("{name}_")
    } else {
        name
    }
}

struct Generator<'a> {
    schema: &'a Schema,
    /// The byte length of each table whose fields' sizes the schema fixes,
    /// which the generated code writes whole
    fixed: FixedSizes,
    /// Whether each message or table has `Fields()`, which reads it whole:
    /// one that allocates in proportion to its bytes, however corrupted,
    /// when it's read whole
    readable_whole: Vec<bool>,
    /// Whether each message or table that `Fields()` reads whole reads its
    /// fields in `readFields()`, into a pointer, which `readable_into()`
    /// decides
    reads_into: Vec<bool>,
    /// Whether each definition is a table that a field of another holds
    nested: Vec<bool>,
    /// What the fast path of `Fields()` reads of each table, inline
    fast: Vec<FastReads>,
}

/// The most fields that the fast path of `Fields()` reads inline for a
/// nested table or an item, its own and those of the tables that it reads
/// inline. A larger one is read through its own `Fields()`, so that the
/// fast path's code grows with the schema's fields, and not with every path
/// through its nested tables.
const MAX_FAST_INLINE: usize = 16;

/// What the fast path of a table's `Fields()` reads: the fields that it reads
/// inline, its own and those of its nested tables that it reads inline, and
/// whether it, or such a table, reads a field through the reader, or needs
/// its position in the message, for the reader or for a nested table that it
/// reads through that table's `Fields()`
#[derive(Clone, Copy, Default)]
struct FastReads {
    fields: usize,
    reader: bool,
    position: bool,
}

/// The longest that the generated code lays out a table's fields, so that
/// their positions are constants that an `int` holds on 32-bit hosts too.
/// Longer ones, which no table that fits in memory there holds, it writes
/// with the runtime's sizer and writer.
const MAX_LAID_OUT: usize = i32::MAX as usize;

/// The fields of a message or table that the generated code lays out itself,
/// rather than the runtime's sizer and writer: its first fields of fixed size,
/// when there are at least two, which they take together, or a message's
/// fields when they're all of fixed size but a string after them
struct Plan {
    /// The byte length of a message's header slots, before its offsets
    header: usize,
    /// The offset size of the table's header slots, offsets and counts
    width: usize,
    /// How many of the first fields the generated code lays out
    fixed: usize,
    /// The byte length of those fields, after the offsets
    bytes: usize,
    /// Whether they're the whole message's but a string after them, which
    /// the generated code writes without a sizer and a writer
    whole: bool,
}

impl Plan {
    /// Where the fields that the generated code lays out end, from the
    /// table's start: after its header, its offsets and those fields
    const fn end(&self, fields: usize) -> usize {
        self.header + fields * self.width + self.bytes
    }
}

/// The locals of the generated code that writes a table's fields, which the
/// first field that needs each declares: a bool's byte, the bytes of an
/// array of structs and a vector's position
#[derive(Default)]
struct Locals {
    boolean: bool,
    structs: bool,
    vector: bool,
}

/// The state of the fast path that `Fields()` generates: the statement that
/// it runs where a read fails, the nested tables, locals and values that it
/// has named, and the locals that it has declared in the current scope
struct Fast {
    fail: String,
    tables: usize,
    locals: usize,
    values: usize,
    declared_position: bool,
    declared_err: bool,
}

/// Where the fast path reads a table's fields: from the slice `table`, which
/// starts at the table and holds at least its slots, from `slots`, and which
/// lies at `base`, an expression, in the message, into `into`
#[derive(Clone, Copy)]
struct FastTable<'s> {
    table: &'s str,
    slots: usize,
    base: &'s str,
    into: Into<'s>,
}

/// Where the fast path puts the fields of a table that it reads: into the
/// members of a struct of fields, `members`, an expression, as an item of a
/// vector, or into locals, of the struct that `Fields()` returns
#[derive(Clone, Copy)]
enum Into<'s> {
    Members(&'s str),
    Locals,
}

/// A member of the struct of fields that `Fields()` returns from its fast
/// path: a field and the local that holds its value, or a nested table and
/// its own members, which the fast path read inline
enum Member {
    Local {
        name: String,
        local: String,
    },
    Table {
        name: String,
        fields_type: String,
        members: Vec<Member>,
    },
}

/// A read of a field of `Fields()` or `readFields()` at `position`, an
/// expression, into `member`, which runs `fail`, a statement that returns,
/// if it fails
#[derive(Clone, Copy)]
struct WholeRead<'s> {
    member: &'s str,
    position: &'s str,
    fail: &'s str,
}

impl Fast {
    fn new(fail: String) -> Self {
        Fast {
            fail,
            tables: 0,
            locals: 0,
            values: 0,
            declared_position: false,
            declared_err: false,
        }
    }

    /// Declares `err` in the current scope, unless it is
    fn declare_err(&mut self, writer: &mut CodeWriter) {
        if !self.declared_err {
            writer.line("var err error");
            self.declared_err = true;
        }
    }
}

impl<'a> Generator<'a> {
    fn new(schema: &'a Schema) -> Self {
        let readable_whole = readable_whole(schema);
        let (nested, holds) = nested_tables(schema);
        Generator {
            schema,
            fixed: FixedSizes::new(schema, MAX_LAID_OUT),
            reads_into: readable_into(schema, &readable_whole, &nested, &holds),
            readable_whole,
            nested,
            fast: fast_reads(schema),
        }
    }

    /// The byte length of a field whose size the schema fixes: a scalar, a
    /// struct, or a table of only such fields, which has no padding
    fn fixed_size(&self, field_type: FieldType) -> Option<usize> {
        self.fixed.field(self.schema, field_type)
    }

    /// The fields of a message or table that the generated code lays out
    /// itself, which fit in its offset type
    fn plan(&self, definition: &Definition) -> Plan {
        let (header, width, max_length) = match definition.kind {
            Kind::Message(layout) => {
                let width = layout.offset_type.size();
                let slots = layout.header_slots();
                (slots * width, width, layout.offset_type.max_value())
            }
            Kind::Table | Kind::Struct(_) => {
                (0, NESTED_OFFSET_SIZE, OffsetType::Uint32.max_value())
            }
        };
        let max_length =
            usize::try_from(max_length).map_or(MAX_LAID_OUT, |max| max.min(MAX_LAID_OUT));

        let mut fixed = 0;
        let mut bytes = 0_usize;
        for field in &definition.fields {
            // A field that a writer may leave out has no position of its own
            if field.optional {
                break;
            }
            let Some(size) = self.fixed_size(field.field_type) else {
                break;
            };
            fixed += 1;
            bytes = bytes.saturating_add(size);
        }

        let fits = header
            .saturating_add(definition.fields.len().saturating_mul(width))
            .saturating_add(bytes)
            <= max_length;
        let rest = &definition.fields[fixed..];
        let whole = matches!(definition.kind, Kind::Message(_))
            && fits
            && (rest.is_empty()
                || (rest.len() == 1
                    && rest[0].field_type == FieldType::String
                    && !rest[0].optional));

        // Fewer than two fields together save no call
        let laid_out = whole || (fits && fixed >= 2);
        Plan {
            header,
            width,
            fixed: if laid_out { fixed } else { 0 },
            bytes: if laid_out { bytes } else { 0 },
            whole,
        }
    }

    fn imports(&self, writer: &mut CodeWriter, runtime: &str) {
        let definitions = &self.schema.definitions;
        // A schema without definitions imports nothing
        if definitions.is_empty() {
            return;
        }

        let struct_scalars: Vec<Scalar> = definitions
            .iter()
            .filter(|definition| definition.is_struct())
            .flat_map(|definition| &definition.fields)
            .filter_map(|field| match field.field_type {
                FieldType::Scalar(scalar) => Some(scalar),
                _ => None,
            })
            .collect();

        // The scalars and offsets that the generated code writes itself
        let (laid_out_scalars, wide_offsets) = self.laid_out();

        // The scalars that Fields() reads on its fast path, which reads every
        // offset with binary too
        let fast_scalars: Vec<Scalar> = (0..definitions.len())
            .filter(|&index| self.reads_fast(index))
            .flat_map(|index| &definitions[index].fields)
            .filter_map(|field| match field.field_type {
                FieldType::Scalar(scalar) => Some(scalar),
                _ => None,
            })
            .collect();
        let reads_fast = (0..definitions.len()).any(|index| self.reads_fast(index));
        let scalars = || {
            struct_scalars
                .iter()
                .chain(&laid_out_scalars)
                .chain(&fast_scalars)
        };

        let mut standard = Vec::new();
        if wide_offsets || reads_fast || scalars().any(|scalar| scalar.size() > 1) {
            standard.push("encoding/binary");
        }
        if (0..definitions.len()).any(|index| self.schema.is_item(index)) {
            standard.push("iter");
        }
        // A float's negative zero, which Go's constants don't have, is a
        // default from its bits
        let negative_zero = definitions
            .iter()
            .flat_map(|definition| &definition.fields)
            .filter_map(|field| field.default)
            .any(|default| matches!(default, ScalarValue::Float(value) if is_negative_zero(value)));
        if negative_zero
            || scalars().any(|scalar| matches!(scalar, Scalar::Float32 | Scalar::Float64))
        {
            standard.push("math");
        }

        writer.blank();
        writer.open("import (");
        for package in &standard {
            writer.line(format!("\"{package}\""));
        }
        if !standard.is_empty() {
            writer.blank();
        }
        writer.line(format!("tafla \"{}\"", go_string(runtime)));
        writer.close(")");
    }

    /// The scalars of the fields that the generated code lays out itself, and
    /// whether it writes offsets wider than a byte
    fn laid_out(&self) -> (Vec<Scalar>, bool) {
        let mut scalars = Vec::new();
        let mut wide_offsets = false;
        for (index, definition) in self.schema.definitions.iter().enumerate() {
            if definition.is_struct() {
                continue;
            }

            let (fields, width) = if self.fixed.table(index).is_some() {
                (definition.fields.as_slice(), NESTED_OFFSET_SIZE)
            } else {
                let plan = self.plan(definition);
                // A string after a message's fields has its offset and count
                let count = if plan.whole {
                    definition.fields.len()
                } else {
                    plan.fixed
                };
                (&definition.fields[..count], plan.width)
            };

            wide_offsets |= !fields.is_empty() && width > 1;
            scalars.extend(fields.iter().filter_map(|field| match field.field_type {
                FieldType::Scalar(scalar) => Some(scalar),
                _ => None,
            }));
        }

        (scalars, wide_offsets)
    }

    fn message(&self, writer: &mut CodeWriter, definition: &Definition, layout: Layout) {
        let name = &definition.name;

        writer.blank();
        writer.lines(&go_doc(&definition.docs));
        writer.open(format!("type {name} struct {{"));
        // A message holds the version that it read for the getters of the
        // fields that later versions added, which compare it
        if definition.holds_version() {
            writer.line("bytes   []byte");
            writer.line("version uint32");
        } else {
            writer.line("bytes []byte");
        }
        writer.close("}");

        if let Some(version) = layout.version {
            writer.blank();
            writer.lines(&prose(&[
                format!("{name}FormatVersion is the version of the format, which the header"),
                format!("carries and [New{name}] checks."),
            ]));
            writer.line(format!("const {name}FormatVersion uint32 = {version}"));

            if let Some(since) = layout.since {
                writer.blank();
                writer.lines(&prose(&[
                    format!("{name}FirstVersion is the first version of the format that"),
                    format!("[New{name}] reads, whose getters find the fields that later versions"),
                    "added missing.".to_owned(),
                ]));
                writer.line(format!("const {name}FirstVersion uint32 = {since}"));
            }

            constructor(writer, name, layout.since, definition.holds_version());

            writer.blank();
            writer.lines(&prose(&[
                format!("{name}VersionOf returns the format version in the header of bytes,"),
                "without checking it, so that an application can choose the reader of".to_owned(),
                format!("that version. It fails with a {DECODE_ERROR} if the header"),
                "doesn't fit in bytes.".to_owned(),
            ]));
            writer.open(format!(
                "func {name}VersionOf(bytes []byte) (uint32, error) {{"
            ));
            writer.line(format!(
                "return tafla.NewTableReader(bytes, {name}{{}}.layout()).Version()"
            ));
            writer.close("}");
        } else {
            writer.blank();
            writer.lines(&prose(&[
                format!(
                    "New{name} reads {} from bytes, which it keeps rather",
                    article(name)
                ),
                "than copying them.".to_owned(),
            ]));
            writer.open(format!("func New{name}(bytes []byte) {name} {{"));
            writer.line(format!("return {name}{{bytes: bytes}}"));
            writer.close("}");
        }

        writer.blank();
        writer.lines(&prose(&[format!(
            "layout returns the layout of {}, which its getters read it in",
            article(name)
        )]));
        writer.open(format!("func ({name}) layout() tafla.TableLayout {{"));
        writer.line(format!("return {}", layout_expression(layout, name)));
        writer.close("}");

        self.getters(writer, definition, Some(layout));
    }

    fn table(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &definition.name;

        writer.blank();
        writer.lines(&go_doc(&definition.docs));
        writer.open(format!("type {name} struct {{"));
        writer.line("bytes    []byte");
        writer.line("position int");
        writer.close("}");

        self.getters(writer, definition, None);
    }

    /// The getter of each field of a message, of `layout`, or of a nested
    /// table, without one
    fn getters(&self, writer: &mut CodeWriter, definition: &Definition, layout: Option<Layout>) {
        let name = &definition.name;

        for (index, field) in definition.fields.iter().enumerate() {
            // A field that may be missing is read after the checks that find
            // it in the table, and every other as before, without them
            if field.may_be_missing() {
                self.missing_getter(writer, definition, index, layout);
                continue;
            }

            let getter = exported(&field.name);
            let value_type = self.value_type(field);

            writer.blank();
            writer.lines(&go_doc(&getter_docs(&getter, field, None)));
            writer.open(format!(
                "func ({READER} {name}) {getter}() ({value_type}, error) {{"
            ));
            let offset = field_offset(layout, index);
            if reads_with_reader(&offset, field.field_type) {
                writer.line(reader_line(layout));
            }
            find_field(writer, &offset, &zero_value(field.field_type, &value_type));

            match field.field_type {
                // A view, which reads each string when it's asked for
                FieldType::StringVector => writer.line("return reader.GetStringVector(position)"),
                FieldType::Scalar(scalar) => {
                    read_scalar_value(writer, scalar, self.enumeration(field));
                }
                // An array of bools is read as its bytes, as an array of
                // uint8s, which `method()` names it by
                FieldType::Array(scalar) => {
                    writer.line(format!(
                        "return reader.Get{}Array(position)",
                        method(scalar)
                    ));
                }
                FieldType::String => writer.line("return reader.GetString(position)"),
                FieldType::Struct(index) => {
                    let structure = self.schema.definition(index);
                    let size = structure.struct_layout().size;
                    writer.line(format!("bytes, err := reader.GetStruct(position, {size})"));
                    return_on_error(writer, &format!("{}{{}}", structure.name));
                    writer.line(format!("return read{}(bytes), nil", structure.name));
                }
                // The runtime returns no bytes and the zero vector with an
                // error, so the view of them is the zero view
                FieldType::StructArray(index) => {
                    let size = self.schema.definition(index).struct_layout().size;
                    writer.line(format!(
                        "bytes, err := reader.GetStructArray(position, {size})"
                    ));
                    writer.line(format!("return {value_type}{{bytes: bytes}}, err"));
                }
                FieldType::Table(index) => {
                    let table = &self.schema.definition(index).name;
                    writer.line(format!(
                        "return {table}{{bytes: {READER}.bytes, position: position}}, nil"
                    ));
                }
                FieldType::Vector(_) => {
                    writer.line("vector, err := reader.GetVector(position)");
                    writer.line(format!("return {value_type}{{vector: vector}}, err"));
                }
            }
            writer.close("}");
        }
    }

    /// The getter of field `index`, which may be missing from a table, and
    /// is read once the checks find it there. A scalar's returns its default
    /// where the table doesn't hold it, and its `Has<Field>()` tells whether
    /// the table does; any other field's returns whether the table holds it
    /// after its value, which is the zero value where it doesn't.
    fn missing_getter(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        index: usize,
        layout: Option<Layout>,
    ) {
        let name = &definition.name;
        let field = &definition.fields[index];
        let getter = exported(&field.name);
        let value_type = self.value_type(field);
        let zero = zero_value(field.field_type, &value_type);

        // What the getter returns when the table doesn't hold the field, and
        // with the error of a read that fails
        let (results, missing, failed, docs) = match field.field_type {
            FieldType::Scalar(scalar) => {
                let Some(default) = field.default else {
                    unreachable!("the checker gives a scalar that may be missing a default")
                };
                let presence = exported(&format!("has_{}", field.name));
                let docs = format!(
                    "returns {} when the table doesn't hold it, as [{name}.{presence}] tells",
                    doc_literal(default, scalar)
                );
                let missing = format!("{}, nil", default_literal(default, scalar));
                (
                    format!("({value_type}, error)"),
                    missing,
                    zero.clone(),
                    docs,
                )
            }
            _ => (
                format!("({value_type}, bool, error)"),
                format!("{zero}, false, nil"),
                format!("{zero}, false"),
                "returns the zero value and false when the table doesn't hold it".to_owned(),
            ),
        };

        writer.blank();
        writer.lines(&go_doc(&getter_docs(&getter, field, Some(&docs))));
        writer.open(format!("func ({READER} {name}) {getter}() {results} {{"));
        let offset = field_offset(layout, index);
        let reader = reads_with_reader(&offset, field.field_type);
        let checks = definition.presence(index);
        missing_checks(writer, checks, index, layout, reader, &missing, &failed);
        if checks.checks_offset {
            writer.open(format!("if position == {} {{", absent_position(layout)));
            writer.line(format!("return {missing}"));
            writer.close("}");
            writer.blank();
        }

        match field.field_type {
            FieldType::Scalar(scalar) => {
                read_scalar_value(writer, scalar, self.enumeration(field));
            }
            FieldType::StringVector => {
                let read = "reader.GetStringVector(position)";
                declare_read(writer, "value", read, &failed);
                writer.line("return value, true, nil");
            }
            FieldType::Array(scalar) => {
                let read = format!("reader.Get{}Array(position)", method(scalar));
                declare_read(writer, "value", &read, &failed);
                writer.line("return value, true, nil");
            }
            FieldType::String => {
                declare_read(writer, "value", "reader.GetString(position)", &failed);
                writer.line("return value, true, nil");
            }
            FieldType::Struct(index) => {
                let structure = self.schema.definition(index);
                let size = structure.struct_layout().size;
                let read = format!("reader.GetStruct(position, {size})");
                declare_read(writer, "bytes", &read, &failed);
                writer.line(format!("return read{}(bytes), true, nil", structure.name));
            }
            FieldType::StructArray(index) => {
                let size = self.schema.definition(index).struct_layout().size;
                let read = format!("reader.GetStructArray(position, {size})");
                declare_read(writer, "bytes", &read, &failed);
                writer.line(format!("return {value_type}{{bytes: bytes}}, true, nil"));
            }
            FieldType::Table(index) => {
                let table = &self.schema.definition(index).name;
                writer.line(format!(
                    "return {table}{{bytes: {READER}.bytes, position: position}}, true, nil"
                ));
            }
            FieldType::Vector(_) => {
                declare_read(writer, "vector", "reader.GetVector(position)", &failed);
                writer.line(format!("return {value_type}{{vector: vector}}, true, nil"));
            }
        }
        writer.close("}");

        if matches!(field.field_type, FieldType::Scalar(_)) {
            presence_method(writer, definition, index, layout);
        }
    }

    fn structure(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &definition.name;
        let size = definition.struct_layout().size;

        writer.blank();
        writer.lines(&go_doc(&definition.docs));
        writer.open(format!("type {name} struct {{"));
        let fields: Vec<(&[String], String, String)> = definition
            .fields
            .iter()
            .map(|field| {
                (
                    field.docs.as_slice(),
                    exported(&field.name),
                    self.input_type(field),
                )
            })
            .collect();
        aligned_members(writer, &fields);
        writer.close("}");

        let mut docs = vec![
            format!(
                "MarshalBinary returns the {size} bytes of {}: its scalars,",
                article(name)
            ),
            "little-endian, one after another.".to_owned(),
        ];
        if has_float16(definition) {
            docs.push(ROUNDED.to_owned());
        }
        docs.push("It never fails.".to_owned());

        writer.blank();
        writer.lines(&prose(&docs));
        writer.open(format!(
            "func ({STRUCT} {name}) MarshalBinary() ([]byte, error) {{"
        ));
        // Its bytes are its length exactly, which put() writes every one of,
        // rather than appended to, which would zero them and check their
        // capacity again
        writer.line(format!("bytes := make([]byte, {size})"));
        writer.line(format!("{STRUCT}.put(bytes)"));
        writer.line("return bytes, nil");
        writer.close("}");

        writer.blank();
        writer.lines(&prose(&[
            format!(
                "AppendBinary appends the {size} bytes of {} to bytes, as",
                article(name)
            ),
            format!("[{name}.MarshalBinary] writes them, and returns the extended bytes. It"),
            "never fails.".to_owned(),
        ]));
        writer.open(format!(
            "func ({STRUCT} {name}) AppendBinary(bytes []byte) ([]byte, error) {{"
        ));
        writer.line("start := len(bytes)");
        writer.line(format!("bytes = append(bytes, make([]byte, {size})...)"));
        writer.line(format!("{STRUCT}.put(bytes[start:])"));
        writer.line("return bytes, nil");
        writer.close("}");

        writer.blank();
        writer.lines(&prose(&[
            format!(
                "UnmarshalBinary reads {} from the start of bytes. It fails",
                article(name)
            ),
            format!("with a {DECODE_ERROR} if bytes are shorter than {size}."),
        ]));
        writer.open(format!(
            "func ({STRUCT} *{name}) UnmarshalBinary(bytes []byte) error {{"
        ));
        writer.open(format!("if len(bytes) < {size} {{"));
        writer.line(format!(
            "return &tafla.DecodeError{{Kind: tafla.OutOfRange, ByteLength: {size}, Available: len(bytes)}}"
        ));
        writer.close("}");
        writer.blank();
        writer.line(format!("*{STRUCT} = read{name}(bytes)"));
        writer.line("return nil");
        writer.close("}");

        writer.blank();
        writer.lines(&prose(&[
            format!(
                "Read{name} reads {} from the start of bytes and returns it,",
                article(name)
            ),
            "which the compiler can keep in registers, where".to_owned(),
            format!("[{name}.UnmarshalBinary] reads into a struct in memory. It fails with a"),
            format!("{DECODE_ERROR} if bytes are shorter than {size}."),
        ]));
        writer.open(format!("func Read{name}(bytes []byte) ({name}, error) {{"));
        writer.open(format!("if len(bytes) < {size} {{"));
        writer.line(format!(
            "return {name}{{}}, &tafla.DecodeError{{Kind: tafla.OutOfRange, ByteLength: {size}, Available: len(bytes)}}"
        ));
        writer.close("}");
        writer.blank();
        writer.line(format!("return read{name}(bytes), nil"));
        writer.close("}");

        self.struct_access(writer, definition, true);
        self.struct_access(writer, definition, false);
    }

    /// A struct's `read<Struct>()`, which reads its scalars from bytes, or
    /// its `put()`, which writes them into bytes, each at its offset, and a
    /// struct within it with its own function or method. The read returns
    /// the struct, rather than reading into a pointer's, so that where it's
    /// inlined the compiler can keep a small struct's scalars in registers
    /// rather than in memory, where a struct whose address is taken lies. It's
    /// a function, unexported, which can't clash with a schema's names, since
    /// they're exported.
    fn struct_access(&self, writer: &mut CodeWriter, definition: &Definition, read: bool) {
        let name = &definition.name;
        let size = definition.struct_layout().size;

        writer.blank();
        if read {
            writer.lines(&prose(&[
                format!(
                    "read{name} reads the scalars of {} from the start of bytes,",
                    article(name)
                ),
                format!("which hold at least its {size} bytes"),
            ]));
            writer.open(format!("func read{name}(bytes []byte) {name} {{"));
        } else {
            writer.lines(&prose(&[
                format!(
                    "put writes the scalars of {} into the start of bytes,",
                    article(name)
                ),
                format!("which hold at least its {size} bytes"),
            ]));
            writer.open(format!("func ({STRUCT} *{name}) put(bytes []byte) {{"));
        }
        // The last byte bounds every access, so that the compiler checks it
        // alone
        writer.line(format!("_ = bytes[{}]", size - 1));
        if read {
            writer.line(format!("var {STRUCT} {name}"));
        }

        let mut offset = 0;
        for field in &definition.fields {
            let member = format!("{STRUCT}.{}", exported(&field.name));
            let at = if offset == 0 {
                "bytes".to_owned()
            } else {
                format!("bytes[{offset}:]")
            };

            match field.field_type {
                FieldType::Scalar(scalar) => {
                    let enumeration = self.enumeration(field);
                    if read {
                        let value = read_scalar(scalar, enumeration, offset);
                        writer.line(format!("{member} = {value}"));
                    } else {
                        put_scalar(writer, scalar, enumeration, &member, "bytes", offset);
                    }
                    offset += usize::from(scalar.size());
                }
                FieldType::Struct(index) => {
                    let structure = self.schema.definition(index);
                    if read {
                        writer.line(format!("{member} = read{}({at})", structure.name));
                    } else {
                        writer.line(format!("{member}.put({at})"));
                    }
                    offset += structure.struct_layout().size;
                }
                _ => unreachable!("structs hold scalars and structs only"),
            }
        }
        if read {
            writer.line(format!("return {STRUCT}"));
        }
        writer.close("}");
    }

    /// A message's or table's `Fields()`, which reads every field at once
    /// into the struct of fields that writes it, in one function, rather
    /// than through a getter's call for each field. A table's reads them in
    /// `readFields()`, which the `Fields()` of a table that holds it calls
    /// with its member.
    fn fields_reader(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let layout = match definition.kind {
            Kind::Message(layout) => Some(layout),
            Kind::Table | Kind::Struct(_) => None,
        };
        let fields_type = format!("{name}Fields");
        let zero = format!("{fields_type}{{}}");

        writer.blank();
        writer.lines(&prose(&fields_docs(definition)));
        writer.open(format!(
            "func ({READER} {name}) Fields() ({fields_type}, error) {{"
        ));
        if self.reads_fast(index) {
            self.fast_fields(writer, index);
            writer.close("}");
            checked_fields(writer, name);
        }

        // A nested table reads its fields into its parent's, in place,
        // rather than returning a struct of them that its parent copies, and
        // its own Fields() calls the same function
        let zero = if self.reads_into[index] {
            writer.line(format!("var fields {fields_type}"));
            writer.open(format!(
                "if err := {READER}.readFields(&fields); err != nil {{"
            ));
            writer.line(format!("return {zero}, err"));
            writer.close("}");
            writer.blank();
            writer.line("return fields, nil");
            writer.close("}");

            writer.blank();
            let holders = if self.nested[index] {
                ", which a table that holds it reads into its own"
            } else {
                ""
            };
            writer.lines(&prose(&[format!(
                "readFields reads every field of {} into fields, as Fields reads \
                 them{holders}.",
                article(name)
            )]));
            writer.open(format!(
                "func ({READER} {name}) readFields(fields *{fields_type}) error {{"
            ));
            String::new()
        } else {
            zero
        };

        let offsets: Vec<String> = (0..definition.fields.len())
            .map(|index| field_offset(layout, index))
            .collect();
        if definition
            .fields
            .iter()
            .zip(&offsets)
            .any(|(field, offset)| reads_with_reader(offset, field.field_type))
        {
            writer.line(reader_line(layout));
        }
        if !zero.is_empty() {
            writer.line(format!("var fields {fields_type}"));
        }

        let mut declared_boolean = false;
        for (index, (field, offset)) in definition.fields.iter().zip(&offsets).enumerate() {
            writer.blank();
            if index == 0 {
                declare_read(writer, "position", offset, &zero);
            } else {
                assign_read(writer, "position", offset, &zero);
            }
            let read = WholeRead {
                member: &format!("fields.{}", exported(&field.name)),
                position: "position",
                fail: &return_error(&zero),
            };
            self.read_whole_field(writer, index, field, &read, &mut declared_boolean);
        }

        writer.blank();
        if zero.is_empty() {
            writer.line("return nil");
        } else {
            writer.line("return fields, nil");
        }
        writer.close("}");
    }

    /// The lines of `Fields()`, or a table's `readFields()`, that make a
    /// field's `read`, and declare `boolean` for the first bool, which
    /// `declared_boolean` tracks. `index` tells apart the locals of the
    /// fields of one function.
    fn read_whole_field(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        field: &Field,
        read: &WholeRead,
        declared_boolean: &mut bool,
    ) {
        let WholeRead {
            member,
            position,
            fail,
        } = *read;
        let get = |getter: &str| format!("reader.{getter}({position})");

        match field.field_type {
            FieldType::StringVector => {
                let local = format!("strings{index}");
                declare_or(writer, &local, &get("GetStringVector"), fail);
                assign_or(writer, member, &format!("{local}.Strings()"), fail);
            }
            FieldType::Scalar(Scalar::Bool) => {
                if !*declared_boolean {
                    writer.line("var boolean uint8");
                    *declared_boolean = true;
                }
                assign_or(writer, "boolean", &get("GetUint8"), fail);
                writer.line(format!("{member} = boolean != 0"));
            }
            // Widened from its bits, as its getter widens them
            FieldType::Scalar(Scalar::Float16) => {
                let local = format!("bits{index}");
                declare_or(writer, &local, &get("GetUint16"), fail);
                writer.line(format!("{member} = tafla.Float16({local}).Float32()"));
            }
            FieldType::Scalar(scalar) => {
                let getter = get(&format!("Get{}", method(scalar)));
                match self.enumeration(field) {
                    // The getter returns the enum's integer type, which a
                    // local holds until it's converted
                    Some(enumeration) => {
                        let local = format!("enum{index}");
                        declare_or(writer, &local, &getter, fail);
                        writer.line(format!("{member} = {}({local})", enumeration.name));
                    }
                    None => assign_or(writer, member, &getter, fail),
                }
            }
            FieldType::Array(Scalar::Uint8) => {
                assign_or(writer, member, &get("GetUint8Array"), fail);
            }
            // New bools, true where their bytes aren't 0
            FieldType::Array(Scalar::Bool) => {
                assign_or(writer, member, &get("GetBoolArray"), fail);
            }
            FieldType::Array(scalar) => {
                let local = format!("array{index}");
                declare_or(
                    writer,
                    &local,
                    &get(&format!("Get{}Array", method(scalar))),
                    fail,
                );
                writer.line(format!("{member} = {local}.Slice()"));
            }
            FieldType::String => assign_or(writer, member, &get("GetString"), fail),
            FieldType::Struct(struct_index) => {
                let structure = self.schema.definition(struct_index);
                let size = structure.struct_layout().size;
                let local = format!("struct{index}");
                let getter = format!("reader.GetStruct({}, {size})", among_arguments(position));
                declare_or(writer, &local, &getter, fail);
                writer.line(format!("{member} = read{}({local})", structure.name));
            }
            FieldType::StructArray(struct_index) => {
                let structure = self.schema.definition(struct_index);
                let size = structure.struct_layout().size;
                let local = format!("structs{index}");
                let getter = format!(
                    "reader.GetStructArray({}, {size})",
                    among_arguments(position)
                );
                declare_or(writer, &local, &getter, fail);
                writer.line(format!(
                    "{member} = {}Array{{bytes: {local}}}.Slice()",
                    structure.name
                ));
            }
            // In parentheses, since a composite literal in an if statement's
            // header would start its block
            // Into the member, in place, as the table's own Fields() reads it
            FieldType::Table(table_index) => {
                let table = &self.schema.definition(table_index).name;
                writer.open(format!(
                    "if err = ({table}{{bytes: {READER}.bytes, position: {position}}}).readFields(&{member}); err != nil {{"
                ));
                writer.line(fail);
                writer.close("}");
            }
            // Each item is read in place, from its bytes and those after it
            // in the message
            FieldType::Vector(table_index) => {
                let table = &self.schema.definition(table_index).name;
                let local = format!("vector{index}");
                declare_or(writer, &local, &get("GetVector"), fail);
                writer.line(format!(
                    "{member} = make([]{table}Fields, 0, {local}.Len())"
                ));
                writer.open(format!("for bytes, err := range {local}.ItemsInPlace() {{"));
                fail_on_error(writer, fail);
                let item = format!("({table}{{bytes: bytes}}).Fields()");
                declare_or(writer, "item", &item, fail);
                writer.line(format!("{member} = append({member}, item)"));
                writer.close("}");
            }
        }
    }

    /// Whether `Fields()` of the message or table `index` reads on a fast
    /// path first: one that `Fields()` reads whole, with fields, whose
    /// offsets are uint32s, as a nested table's are
    fn reads_fast(&self, index: usize) -> bool {
        let definition = self.schema.definition(index);
        let uint32 = match definition.kind {
            Kind::Message(layout) => layout.offset_type == OffsetType::Uint32,
            Kind::Table => true,
            Kind::Struct(_) => false,
        };
        uint32 && self.readable_whole[index] && !definition.fields.is_empty()
    }

    /// Whether the fast path of a table that holds the table `index` reads it
    /// inline, rather than through its `Fields()`
    fn fast_inline(&self, index: usize) -> bool {
        self.fast[index].fields <= MAX_FAST_INLINE
    }

    /// The body of `Fields()` that reads on the fast path: it reads every
    /// offset and fixed-size value itself, after one comparison of each
    /// with the bytes past its table, and its nested tables, and the items
    /// of its vectors from their uint32 ends, inline, rather than through a
    /// call for each. Its other fields it reads through the reader. Where
    /// any read fails, it reads the table again through `checkedFields()`,
    /// for the error of the first field that fails. Each offset is compared
    /// with the bytes past its table rather than added to the table's
    /// position, so that no sum overflows an `int` on a 32-bit host, where
    /// an offset past the largest `int` reads as negative and fails.
    ///
    /// It reads each field, and each field of a nested table that it reads
    /// inline, into a local, and returns them in one composite literal,
    /// rather than storing each into a struct of fields as it reads it. Go
    /// returns a struct that doesn't fit in registers from the stack, in
    /// loads of 16 bytes, and stores each field as it's assigned, a scalar
    /// or a slice's capacity in 8 bytes, so that a load of the struct
    /// straddled two stores, which a store can't forward to a load. The
    /// composite literal is stored whole, in the 16-byte pairs that it's
    /// loaded in. The Go comparison's document of 100 rows read in 0.94–0.95
    /// of the time, in Go 1.27 on an Apple M2 Pro, with 16 instructions more.
    fn fast_fields(&self, writer: &mut CodeWriter, index: usize) {
        let fail = format!("return {READER}.checkedFields()");
        let members = self.fast_path(writer, index, Into::Locals, &fail);

        writer.blank();
        fields_literal(
            writer,
            "return ",
            &format!("{}Fields", self.schema.definition(index).name),
            &members,
            ", nil",
        );
    }

    /// The fast path of `Fields()` or `ReadFields()`, which reads the fields
    /// of the message or table `index` into `into`, and runs `fail`, a
    /// statement that returns, where a read fails, and the members that it
    /// read into locals
    fn fast_path(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        into: Into,
        fail: &str,
    ) -> Vec<Member> {
        let definition = self.schema.definition(index);
        let slots = definition.fields.len() * NESTED_OFFSET_SIZE;
        let mut fast = Fast::new(fail.to_owned());

        let layout = match definition.kind {
            Kind::Message(layout) => Some(layout),
            Kind::Table | Kind::Struct(_) => None,
        };
        if self.fast[index].reader {
            writer.line(reader_line(layout));
        }

        writer.blank();
        let base = format!("{READER}.position");
        let place = if let Some(layout) = layout {
            // Its fields' offsets follow its header
            let header = layout.header_slots() * NESTED_OFFSET_SIZE;
            writer.line(format!("table := {READER}.bytes"));
            writer.open(format!("if len(table) < {} {{", header + slots));
            writer.line(fail);
            writer.close("}");
            FastTable {
                table: "table",
                slots: header,
                base: "0",
                into,
            }
        } else {
            writer.open(format!(
                "if {READER}.position < 0 || {READER}.position > len({READER}.bytes)-{slots} {{"
            ));
            writer.line(fail);
            writer.close("}");
            writer.line(format!("table := {READER}.bytes[{READER}.position:]"));
            FastTable {
                table: "table",
                slots: 0,
                base: &base,
                into,
            }
        };
        self.fast_table(writer, index, &place, &mut fast)
    }

    /// A message's or table's `ReadFields()`, which reads every field into a
    /// pointer to its struct of fields, as `Fields()` reads them, rather than
    /// returning them. Go returns a struct that doesn't fit in registers on
    /// the stack, which its caller copies again into its own, in loads that
    /// straddle the stores of the return. With a fast path, `ReadFields()`
    /// reads into the pointer on its own, and otherwise through `Fields()`.
    /// It leaves the struct zero where it fails, as `Fields()` returns it.
    fn read_fields(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let fields_type = format!("{name}Fields");

        writer.blank();
        writer.lines(&prose(&[format!(
            "ReadFields reads every field of {} into fields, as [{name}.Fields] \
             reads them, rather than returning them, which Go copies through the \
             stack when they don't fit in registers. It fails as Fields does, and \
             then leaves fields zero.",
            article(name)
        )]));
        writer.open(format!(
            "func ({READER} {name}) ReadFields(fields *{fields_type}) error {{"
        ));
        if !self.reads_fast(index) {
            writer.line("var err error");
            writer.line(format!("*fields, err = {READER}.Fields()"));
            writer.line("return err");
            writer.close("}");
            return;
        }

        let fail = format!("return {READER}.checkedReadFields(fields)");
        self.fast_path(writer, index, Into::Members("fields"), &fail);
        writer.blank();
        writer.line("return nil");
        writer.close("}");

        writer.blank();
        writer.lines(&prose(&[format!(
            "checkedReadFields reads every field of {} into fields as \
             checkedFields reads them, where ReadFields' own reads fail. It isn't \
             inlined, which keeps it out of ReadFields' code.",
            article(name)
        )]));
        writer.line("//");
        writer.line("//go:noinline");
        writer.open(format!(
            "func ({READER} {name}) checkedReadFields(fields *{fields_type}) error {{"
        ));
        writer.line("var err error");
        writer.line(format!("*fields, err = {READER}.checkedFields()"));
        writer.line("return err");
        writer.close("}");
    }

    /// The fast path's reads of the fields of the table `index`, where
    /// `place` puts them, and the members that it read into locals
    fn fast_table(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        place: &FastTable,
        fast: &mut Fast,
    ) -> Vec<Member> {
        let definition = self.schema.definition(index);
        let FastTable {
            table,
            slots,
            base,
            into,
        } = *place;
        let fail = fast.fail.clone();
        let fail = fail.as_str();
        // The position of a field in the message, for the reader
        let in_message = if base == "0" {
            "position".to_owned()
        } else {
            format!("{base} + position")
        };

        let mut members = Vec::new();
        for (field_index, field) in definition.fields.iter().enumerate() {
            let name = exported(&field.name);
            let slot = at(table, slots + field_index * NESTED_OFFSET_SIZE);
            let read = format!("int(binary.LittleEndian.Uint32({slot}))");
            writer.blank();
            if fast.declared_position {
                writer.line(format!("position = {read}"));
            } else {
                writer.line(format!("position := {read}"));
                fast.declared_position = true;
            }

            // The bytes from the field's position that it needs
            let size = match field.field_type {
                FieldType::Scalar(scalar) => usize::from(scalar.size()),
                FieldType::Struct(structure) => {
                    self.schema.definition(structure).struct_layout().size
                }
                FieldType::Table(nested) => {
                    self.schema.definition(nested).fields.len() * NESTED_OFFSET_SIZE
                }
                // At least none, so that its position in the message doesn't
                // overflow
                _ => 0,
            };
            let past = if size == 0 {
                format!("len({table})")
            } else {
                format!("len({table})-{size}")
            };
            writer.open(format!("if position < 0 || position > {past} {{"));
            writer.line(fail);
            writer.close("}");

            // A nested table read inline reads into its own members
            if let FieldType::Table(nested) = field.field_type
                && self.fast_inline(nested)
            {
                let nested_definition = self.schema.definition(nested);
                if nested_definition.fields.is_empty() {
                    continue;
                }
                match into {
                    Into::Members(parent) => {
                        let member = format!("{parent}.{name}");
                        let into = Into::Members(&member);
                        self.fast_nested(writer, nested, table, &in_message, into, fast);
                    }
                    Into::Locals => {
                        let nested_members =
                            self.fast_nested(writer, nested, table, &in_message, into, fast);
                        members.push(Member::Table {
                            name,
                            fields_type: format!("{}Fields", nested_definition.name),
                            members: nested_members,
                        });
                    }
                }
                continue;
            }

            if let Some(member) = self.fast_field(writer, field, table, &in_message, into, fast) {
                members.push(member);
            }
        }

        members
    }

    /// The fast path's read of `field` at `position` in the slice `table`,
    /// and at `in_message` in the message, into `into`, other than of a
    /// nested table that it reads inline, and its member where it reads it
    /// into a local
    fn fast_field(
        &self,
        writer: &mut CodeWriter,
        field: &Field,
        table: &str,
        in_message: &str,
        into: Into,
        fast: &mut Fast,
    ) -> Option<Member> {
        let fail = fast.fail.clone();
        let fail = fail.as_str();

        // A scalar or a struct is declared with its value, and any other
        // field before its read assigns it
        let member = match into {
            Into::Members(parent) => format!("{parent}.{}", exported(&field.name)),
            Into::Locals => {
                fast.values += 1;
                let local = format!("value{}", fast.values);
                if !matches!(
                    field.field_type,
                    FieldType::Scalar(_) | FieldType::Struct(_)
                ) {
                    writer.line(format!("var {local} {}", self.input_type(field)));
                }
                local
            }
        };
        let assign = |value: &str| match into {
            Into::Members(_) => format!("{member} = {value}"),
            Into::Locals => format!("{member} := {value}"),
        };

        match field.field_type {
            FieldType::Scalar(scalar) => {
                let value = read_scalar_at(scalar, self.enumeration(field), table, "position");
                writer.line(assign(&value));
            }
            FieldType::Struct(structure) => {
                let name = &self.schema.definition(structure).name;
                writer.line(assign(&format!("read{name}({table}[position:])")));
            }
            // Read through its own Fields(), since it reads too many
            // fields to read inline
            FieldType::Table(nested) => {
                fast.declare_err(writer);
                let name = &self.schema.definition(nested).name;
                let read =
                    format!("({name}{{bytes: {READER}.bytes, position: {in_message}}}).Fields()");
                assign_or(writer, &member, &read, &fast.fail);
            }
            FieldType::Vector(item) => {
                self.fast_vector(writer, item, table, in_message, &member, fast);
            }
            _ => {
                // A read that declares a local declares err with it
                let declares = match field.field_type {
                    FieldType::Array(scalar) => !matches!(scalar, Scalar::Uint8 | Scalar::Bool),
                    FieldType::StringVector | FieldType::StructArray(_) => true,
                    _ => false,
                };
                if declares {
                    fast.declared_err = true;
                } else {
                    fast.declare_err(writer);
                }
                fast.locals += 1;
                let read = WholeRead {
                    member: &member,
                    position: in_message,
                    fail,
                };
                // The fast path reads every scalar itself, so none of
                // these reads declares a boolean
                self.read_whole_field(writer, fast.locals, field, &read, &mut false);
            }
        }

        match into {
            Into::Members(_) => None,
            Into::Locals => Some(Member::Local {
                name: exported(&field.name),
                local: member,
            }),
        }
    }

    /// The fast path's inline reads of the nested table `nested` at
    /// `position` in the slice `table`, and at `in_message` in the message,
    /// into `into`, and the members that it read into locals
    fn fast_nested(
        &self,
        writer: &mut CodeWriter,
        nested: usize,
        table: &str,
        in_message: &str,
        into: Into,
        fast: &mut Fast,
    ) -> Vec<Member> {
        fast.tables += 1;
        let nested_table = format!("table{}", fast.tables);
        writer.line(format!("{nested_table} := {table}[position:]"));
        let nested_base = if self.fast[nested].position {
            let name = format!("base{}", fast.tables);
            writer.line(format!("{name} := {in_message}"));
            name
        } else {
            String::new()
        };
        let place = FastTable {
            table: &nested_table,
            slots: 0,
            base: &nested_base,
            into,
        };
        self.fast_table(writer, nested, &place, fast)
    }

    /// The fast path's reads of a vector of the table `item` at `position`
    /// in the slice `table`, and at `in_message` in the message, into
    /// `member`: the reader checks its count and ends, and each item is read
    /// inline, from the bytes from its start to the message's end, between
    /// its end and the one before it, which are uint32s
    fn fast_vector(
        &self,
        writer: &mut CodeWriter,
        item: usize,
        table: &str,
        in_message: &str,
        member: &str,
        fast: &mut Fast,
    ) {
        let definition = self.schema.definition(item);
        let fail = fast.fail.clone();
        let fail = fail.as_str();
        fast.locals += 1;
        let n = fast.locals;

        writer.line(format!("vector{n}, err := reader.GetVector({in_message})"));
        fast.declared_err = true;
        fail_on_error(writer, fail);
        writer.line(format!("items{n} := {table}[position:]"));
        let inline = self.fast_inline(item);
        let reads_with_reader = inline && self.fast[item].position;
        if reads_with_reader {
            writer.line(format!("itemsBase{n} := {in_message}"));
        }
        writer.line(format!(
            "{member} = make([]{}Fields, vector{n}.Len())",
            definition.name
        ));
        // After the count and the ends
        writer.line(format!("start{n} := 4 * (len({member}) + 1)"));
        writer.open(format!("for index{n} := range {member} {{"));
        writer.line(format!(
            "end := int(binary.LittleEndian.Uint32(items{n}[4*index{n}+4:]))"
        ));
        writer.open(format!("if end < start{n} || end > len(items{n}) {{"));
        writer.line(fail);
        writer.close("}");

        fast.tables += 1;
        let item_table = format!("table{}", fast.tables);
        writer.line(format!("{item_table} := items{n}[start{n}:]"));
        let item_base = if reads_with_reader {
            let name = format!("base{}", fast.tables);
            writer.line(format!("{name} := itemsBase{n} + start{n}"));
            name
        } else {
            String::new()
        };
        writer.line(format!("start{n} = end"));
        if !inline {
            assign_or(
                writer,
                &format!("{member}[index{n}]"),
                &format!("({}{{bytes: {item_table}}}).Fields()", definition.name),
                fail,
            );
            writer.close("}");
            return;
        }
        writer.line(format!("item{n} := &{member}[index{n}]"));

        let slots = definition.fields.len() * NESTED_OFFSET_SIZE;
        if slots > 0 {
            writer.open(format!("if len({item_table}) < {slots} {{"));
            writer.line(fail);
            writer.close("}");
        }

        // The loop's body is a scope of its own, where err isn't declared
        let declared_err = std::mem::replace(&mut fast.declared_err, false);
        let item_member = format!("item{n}");
        let place = FastTable {
            table: &item_table,
            slots: 0,
            base: &item_base,
            into: Into::Members(&item_member),
        };
        self.fast_table(writer, item, &place, fast);
        fast.declared_err = declared_err;
        writer.close("}");
    }

    /// The struct of the values that write a message or table, with the
    /// methods that write it: a message's binary marshaling, and a nested
    /// table's methods with which its parent sizes and writes it
    fn fields_struct(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;

        let mut docs = vec![format!(
            "{name}Fields are the fields of {}, to write.",
            article(name)
        )];
        if has_float16(definition) {
            docs.push(ROUNDED.to_owned());
        }

        writer.blank();
        writer.lines(&prose(&docs));
        writer.open(format!("type {name}Fields struct {{"));
        // An optional field is absent unless it's set
        let fields: Vec<(&[String], String, String)> = definition
            .fields
            .iter()
            .map(|field| {
                let input_type = self.input_type(field);
                let field_type = if field.optional {
                    format!("tafla.Optional[{input_type}]")
                } else {
                    input_type
                };
                (field.docs.as_slice(), exported(&field.name), field_type)
            })
            .collect();
        aligned_members(writer, &fields);
        writer.close("}");

        match definition.kind {
            Kind::Message(layout) => self.marshal(writer, definition, layout),
            Kind::Table => match self.fixed.table(index) {
                Some(size) => self.put_table(writer, definition, size),
                None => self.size_and_write(writer, definition),
            },
            Kind::Struct(_) => unreachable!("structs are written by their own methods"),
        }
    }

    /// A message's binary marshaling, which sizes its fields and then writes
    /// them into bytes of that length
    fn marshal(&self, writer: &mut CodeWriter, definition: &Definition, layout: Layout) {
        let name = &definition.name;
        let fields = definition.fields.len();

        // An absent optional field has an offset of 0, and no value
        let every_field = if definition.fields.iter().any(|field| field.optional) {
            "with every field but the absent optional ones, whose offsets are 0"
        } else {
            "with every field"
        };
        writer.blank();
        writer.lines(&prose(&[
            format!(
                "MarshalBinary writes {} {every_field}. It fails with a",
                article(name)
            ),
            format!(
                "[*tafla.BuildError] if it's longer than its offset type, {}, addresses.",
                layout.offset_type.name()
            ),
        ]));
        writer.open(format!(
            "func ({FIELDS} {name}Fields) MarshalBinary() ([]byte, error) {{"
        ));
        writer.line(format!("return {FIELDS}.AppendBinary(nil)"));
        writer.close("}");

        writer.blank();
        writer.lines(&prose(&[
            format!(
                "AppendBinary appends {} with every field to bytes, as",
                article(name)
            ),
            format!("[{name}Fields.MarshalBinary] writes it, and returns the extended bytes,"),
            "into their capacity when they have room. It fails as MarshalBinary does.".to_owned(),
        ]));
        writer.open(format!(
            "func ({FIELDS} {name}Fields) AppendBinary(bytes []byte) ([]byte, error) {{"
        ));
        let plan = self.plan(definition);
        if plan.whole {
            self.append_whole(writer, definition, &plan);
            writer.close("}");
            return;
        }

        writer.line(format!(
            "sizer, err := tafla.NewTableSizer({fields}, {name}{{}}.layout())"
        ));
        return_on_error(writer, "nil");
        self.sizes(writer, definition, "&sizer");
        writer.blank();
        writer.line("writer, err := sizer.AppendWriter(bytes)");
        return_on_error(writer, "nil");
        self.writes(writer, definition, "&writer");
        writer.blank();
        writer.line("return writer.Bytes()");
        writer.close("}");
    }

    /// The body of `AppendBinary()` of a message whose fields are all of fixed
    /// size but a string after them, which it lays out in the bytes that the
    /// runtime appends and writes the header of
    fn append_whole(&self, writer: &mut CodeWriter, definition: &Definition, plan: &Plan) {
        let name = &definition.name;
        let fields = definition.fields.len();
        let string = definition.fields.get(plan.fixed);

        // Only the string's length isn't fixed
        let end = plan.end(fields);
        let length = match string {
            Some(field) => format!(
                "{}+uint64(len({FIELDS}.{}))",
                end + plan.width,
                exported(&field.name)
            ),
            None => end.to_string(),
        };
        let table = if fields == 0 { "_" } else { "table" };
        writer.line(format!(
            "bytes, {table}, err := tafla.AppendTable(bytes, {fields}, {name}{{}}.layout(), {length})"
        ));
        return_on_error(writer, "nil");

        if fields > 0 {
            writer.blank();
            self.put_fixed(writer, "table", definition, plan, string);
        }
        writer.blank();
        writer.line("return bytes, nil");
    }

    /// A table's `put()`, which writes a nested table of only fields of fixed
    /// size, of `size` bytes, whole: its offsets and its fields
    fn put_table(&self, writer: &mut CodeWriter, definition: &Definition, size: usize) {
        let name = &definition.name;
        let fields = definition.fields.len();

        writer.blank();
        writer.lines(&prose(&[
            format!(
                "put writes {} whole, its offsets and its fields, into the start",
                article(name)
            ),
            format!("of bytes, which hold at least its {size} bytes, where its parent's"),
            "writer reserved them".to_owned(),
        ]));
        writer.open(format!(
            "func ({FIELDS} *{name}Fields) put(bytes []byte) {{"
        ));
        let plan = Plan {
            header: 0,
            width: NESTED_OFFSET_SIZE,
            fixed: fields,
            bytes: size - fields * NESTED_OFFSET_SIZE,
            whole: true,
        };
        if fields > 0 {
            self.put_fixed(writer, "bytes", definition, &plan, None);
        }
        writer.close("}");
    }

    /// The lines that write the offsets and values of the fields that `plan`
    /// lays out into `bytes`, which hold the table from its start, and then
    /// those of `string`, the string after them, when it's given
    fn put_fixed(
        &self,
        writer: &mut CodeWriter,
        bytes: &str,
        definition: &Definition,
        plan: &Plan,
        string: Option<&Field>,
    ) {
        let fields = &definition.fields[..plan.fixed];
        let end = plan.end(definition.fields.len());

        // The last byte before the string's bounds every access, so that the
        // compiler checks it alone
        let last = if string.is_some() {
            end + plan.width
        } else {
            end
        };
        writer.line(format!("_ = {bytes}[{}]", last - 1));

        // The fields follow the header and the offsets
        let mut position = plan.header + definition.fields.len() * plan.width;
        let mut positions = Vec::with_capacity(fields.len());
        for field in fields {
            positions.push(position);
            position += self.fixed_size(field.field_type).unwrap_or_default();
        }
        for (index, &position) in positions.iter().enumerate() {
            put_slot(
                writer,
                bytes,
                plan.width,
                plan.header + index * plan.width,
                &position.to_string(),
            );
        }
        if string.is_some() {
            put_slot(
                writer,
                bytes,
                plan.width,
                plan.header + fields.len() * plan.width,
                &end.to_string(),
            );
        }

        for (field, &position) in fields.iter().zip(&positions) {
            let member = format!("{FIELDS}.{}", exported(&field.name));
            match field.field_type {
                FieldType::Scalar(scalar) => {
                    let enumeration = self.enumeration(field);
                    put_scalar(writer, scalar, enumeration, &member, bytes, position);
                }
                FieldType::Struct(_) | FieldType::Table(_) => {
                    writer.line(format!("{member}.put({})", at(bytes, position)));
                }
                _ => unreachable!("only fields of fixed size are laid out"),
            }
        }

        if let Some(field) = string {
            let member = format!("{FIELDS}.{}", exported(&field.name));
            let count = format!("uint{}(len({member}))", 8 * plan.width);
            put_slot(writer, bytes, plan.width, end, &count);
            writer.line(format!("copy({bytes}[{}:], {member})", end + plan.width));
        }
    }

    /// The methods with which a nested table's parent sizes and writes it
    fn size_and_write(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &definition.name;
        let fields = definition.fields.len();

        writer.blank();
        writer.lines(&prose(&[
            format!(
                "size adds {} to its parent's sizer, after the field or vector",
                article(name)
            ),
            "that holds it".to_owned(),
        ]));
        writer.open(format!(
            "func ({FIELDS} *{name}Fields) size(sizer *tafla.TableSizer) {{"
        ));
        writer.line(format!("parent := sizer.StartTable({fields})"));
        self.sizes(writer, definition, "sizer");
        writer.line("sizer.EndTable(parent)");
        writer.close("}");

        writer.blank();
        writer.lines(&prose(&[
            format!(
                "write writes {} where its parent's writer is, after the field",
                article(name)
            ),
            "or vector that holds it".to_owned(),
        ]));
        writer.open(format!(
            "func ({FIELDS} *{name}Fields) write(writer *tafla.TableWriter) {{"
        ));
        writer.line(format!("parent := writer.StartTable({fields})"));
        self.writes(writer, definition, "writer");
        writer.line("writer.EndTable(parent)");
        writer.close("}");
    }

    /// The calls that add a table's fields to its sizer, in order, with
    /// `sizer`, the expression of the sizer that nested tables take
    fn sizes(&self, writer: &mut CodeWriter, definition: &Definition, sizer: &str) {
        let plan = self.plan(definition);
        if plan.fixed > 0 {
            writer.line(format!("sizer.AddFields({}, {})", plan.fixed, plan.bytes));
        }

        for field in &definition.fields[plan.fixed..] {
            let value = format!("{FIELDS}.{}", exported(&field.name));
            if !field.optional {
                self.size(writer, field.field_type, &value, sizer);
                continue;
            }

            // An absent field takes no bytes but its offset, which the sizer
            // counts the field with
            let local = if self.sized_by_value(field.field_type) {
                "value"
            } else {
                "_"
            };
            writer.open(format!("if {local}, ok := {value}.Get(); ok {{"));
            self.size(writer, field.field_type, "value", sizer);
            writer.close("} else {");
            writer.indent();
            writer.line("sizer.AddAbsent()");
            writer.close("}");
        }
    }

    /// The calls that add a field of `field_type`, whose value is `value`,
    /// to its table's sizer
    fn size(&self, writer: &mut CodeWriter, field_type: FieldType, value: &str, sizer: &str) {
        match field_type {
            FieldType::Scalar(scalar) => {
                writer.line(format!("sizer.Add{}()", method(scalar.stored())));
            }
            FieldType::StringVector => writer.line(format!("sizer.AddStringVector({value})")),
            FieldType::Array(Scalar::Bool) => {
                writer.line(format!("sizer.AddBoolArray(len({value}))"));
            }
            FieldType::Array(scalar) => {
                writer.line(format!("sizer.Add{}Array(len({value}))", method(scalar)));
            }
            FieldType::String => writer.line(format!("sizer.AddString({value})")),
            FieldType::Struct(index) => {
                let size = self.schema.definition(index).struct_layout().size;
                writer.line(format!("sizer.AddStruct({size})"));
            }
            FieldType::StructArray(index) => {
                let layout = self.schema.definition(index).struct_layout();
                writer.line(format!(
                    "sizer.AddStructArray(len({value}), {}, {})",
                    layout.size,
                    alignment_constant(layout.alignment)
                ));
            }
            FieldType::Table(index) => {
                let alignment = self.schema.table_alignment(index);
                writer.line(format!("sizer.AddTable({})", alignment_constant(alignment)));
                match self.fixed.table(index) {
                    Some(size) => writer.line(format!("sizer.AddTableBytes(1, {size})")),
                    None => writer.line(format!("{value}.size({sizer})")),
                }
            }
            FieldType::Vector(index) => {
                writer.line(format!("sizer.AddVector(len({value}))"));
                if let Some(size) = self.fixed.table(index) {
                    writer.line(format!("sizer.AddTableBytes(len({value}), {size})"));
                } else {
                    writer.open(format!("for index := range {value} {{"));
                    writer.line(format!("{value}[index].size({sizer})"));
                    writer.close("}");
                }
            }
        }
    }

    /// Whether `size()` adds a field of `field_type` from its value, rather
    /// than from its type alone, as a scalar, a struct and a table of fixed
    /// size are
    fn sized_by_value(&self, field_type: FieldType) -> bool {
        match field_type {
            FieldType::Scalar(_) | FieldType::Struct(_) => false,
            FieldType::Table(index) => self.fixed.table(index).is_none(),
            FieldType::Array(_)
            | FieldType::String
            | FieldType::StringVector
            | FieldType::StructArray(_)
            | FieldType::Vector(_) => true,
        }
    }

    /// The calls that write a table's fields, each with its index, in the
    /// order that `sizes()` added them, with `table_writer`, the expression of
    /// the writer that nested tables take
    fn writes(&self, writer: &mut CodeWriter, definition: &Definition, table_writer: &str) {
        let mut locals = Locals::default();

        let plan = self.plan(definition);
        if plan.fixed > 0 {
            writer.line(format!("fixed := writer.ReserveFields({})", plan.bytes));
            self.put_fixed(writer, "fixed", definition, &plan, None);
        }

        for (index, field) in definition.fields.iter().enumerate().skip(plan.fixed) {
            let value = format!("{FIELDS}.{}", exported(&field.name));
            if !field.optional {
                self.write(writer, index, field, &value, table_writer, &mut locals);
                continue;
            }

            // In a block of its own, whose locals are its own
            writer.open(format!("if value, ok := {value}.Get(); ok {{"));
            let mut block = Locals::default();
            self.write(writer, index, field, "value", table_writer, &mut block);
            writer.close("} else {");
            writer.indent();
            writer.line(format!("writer.SetAbsent({index})"));
            writer.close("}");
        }
    }

    /// The calls that write field `index`, whose value is `value`,
    /// declaring the `locals` that it's the first to need
    fn write(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        field: &Field,
        value: &str,
        table_writer: &str,
        locals: &mut Locals,
    ) {
        match field.field_type {
            FieldType::StringVector => {
                writer.line(format!("writer.SetStringVector({index}, {value})"));
            }
            FieldType::Scalar(Scalar::Bool) => {
                if locals.boolean {
                    writer.line("boolean = 0");
                } else {
                    writer.line("var boolean uint8");
                    locals.boolean = true;
                }
                writer.open(format!("if {value} {{"));
                writer.line("boolean = 1");
                writer.close("}");
                writer.line(format!("writer.SetUint8({index}, boolean)"));
            }
            FieldType::Scalar(scalar) => {
                // The setter takes an enum as its integer type
                let value = if field.enumeration.is_some() {
                    format!("{}({value})", scalar_type(scalar))
                } else {
                    value.to_owned()
                };
                writer.line(format!("writer.Set{}({index}, {value})", method(scalar)));
            }
            // Bools, which the writer writes as bytes of 1 and 0
            FieldType::Array(Scalar::Bool) => {
                writer.line(format!("writer.SetBoolArray({index}, {value})"));
            }
            FieldType::Array(scalar) => {
                writer.line(format!(
                    "writer.Set{}Array({index}, {value})",
                    method(scalar)
                ));
            }
            FieldType::String => writer.line(format!("writer.SetString({index}, {value})")),
            FieldType::Struct(struct_index) => {
                let size = self.schema.definition(struct_index).struct_layout().size;
                writer.line(format!(
                    "{value}.put(writer.ReserveStruct({index}, {size}))"
                ));
            }
            // The structs are written into the bytes that the writer
            // reserves for them, without collecting them first
            FieldType::StructArray(struct_index) => {
                let layout = self.schema.definition(struct_index).struct_layout();
                let assign = if locals.structs { "=" } else { ":=" };
                locals.structs = true;
                writer.line(format!(
                    "structs {assign} writer.ReserveStructArray({index}, len({value}), {}, {})",
                    layout.size,
                    alignment_constant(layout.alignment)
                ));
                writer.open(format!("for item := range {value} {{"));
                writer.line(format!("{value}[item].put(structs[item*{}:])", layout.size));
                writer.close("}");
            }
            FieldType::Table(table_index) => {
                let alignment = self.schema.table_alignment(table_index);
                writer.line(format!(
                    "writer.SetTable({index}, {})",
                    alignment_constant(alignment)
                ));
                match self.fixed.table(table_index) {
                    Some(size) => {
                        writer.line(format!("{value}.put(writer.ReserveTableBytes({size}))"));
                    }
                    None => writer.line(format!("{value}.write({table_writer})")),
                }
            }
            FieldType::Vector(item_index) => {
                let assign = if locals.vector { "=" } else { ":=" };
                locals.vector = true;
                writer.line(format!(
                    "vector {assign} writer.SetVector({index}, len({value}))"
                ));
                writer.open(format!("for item := range {value} {{"));
                match self.fixed.table(item_index) {
                    Some(size) => writer.line(format!(
                        "{value}[item].put(writer.ReserveTableBytes({size}))"
                    )),
                    None => writer.line(format!("{value}[item].write({table_writer})")),
                }
                writer.line("writer.SetItemEnd(vector, item)");
                writer.close("}");
            }
        }
    }

    /// The enum of a scalar field or of an array's elements, if it has one
    fn enumeration(&self, field: &Field) -> Option<&'a Enum> {
        field
            .enumeration
            .map(|index| self.schema.enumeration(index))
    }

    /// The Go type of a scalar field: its enum, or the scalar's type
    fn scalar_field_type(&self, field: &Field, scalar: Scalar) -> &'a str {
        match self.enumeration(field) {
            Some(enumeration) => &enumeration.name,
            None => scalar_type(scalar),
        }
    }

    /// The type that a field's getter returns. An array of enums is a view
    /// of their integer type, as it lies in the bytes, an array of bools
    /// their bytes, which `GetUint8Array()` reads in place, and an array of
    /// float16s a view of their bits.
    fn value_type(&self, field: &Field) -> String {
        match field.field_type {
            // A view of the strings, which reads each one when it's asked for
            FieldType::StringVector => "tafla.StringVector".to_owned(),
            FieldType::Scalar(scalar) => self.scalar_field_type(field, scalar).to_owned(),
            FieldType::Array(Scalar::Uint8 | Scalar::Bool) => "[]byte".to_owned(),
            FieldType::Array(scalar) => format!("tafla.ArrayView[{}]", element_type(scalar)),
            FieldType::String => "string".to_owned(),
            FieldType::Struct(index) | FieldType::Table(index) => {
                self.schema.definition(index).name.clone()
            }
            FieldType::StructArray(index) => format!("{}Array", self.schema.definition(index).name),
            FieldType::Vector(index) => format!("{}Vector", self.schema.definition(index).name),
        }
    }

    /// The type of a field in the struct that writes it. An array of enums
    /// is a slice of their integer type, which is written in bulk, an array
    /// of bools a slice of bools, and an array of float16s a slice of their
    /// bits, as a view of them returns them.
    fn input_type(&self, field: &Field) -> String {
        match field.field_type {
            FieldType::StringVector => "[]string".to_owned(),
            FieldType::Scalar(scalar) => self.scalar_field_type(field, scalar).to_owned(),
            FieldType::Array(Scalar::Uint8) => "[]byte".to_owned(),
            FieldType::Array(scalar) => format!("[]{}", element_type(scalar)),
            FieldType::String => "string".to_owned(),
            FieldType::Struct(index) => self.schema.definition(index).name.clone(),
            FieldType::StructArray(index) => format!("[]{}", self.schema.definition(index).name),
            FieldType::Table(index) => format!("{}Fields", self.schema.definition(index).name),
            FieldType::Vector(index) => format!("[]{}Fields", self.schema.definition(index).name),
        }
    }
}

/// The documentation of a message's or table's `Fields()`
fn fields_docs(definition: &Definition) -> Vec<String> {
    let name = &definition.name;
    let fields_type = format!("{name}Fields");
    let mut docs = vec![
        format!(
            "Fields reads every field of {} at once, into the [{fields_type}]",
            article(name)
        ),
        "that it's written from, as its getters read them, and its nested tables".to_owned(),
        "and the items of its vectors as their Fields() reads them. Its strings,".to_owned(),
        "and its arrays and arrays of structs as their Slice() returns them,".to_owned(),
        "share the bytes.".to_owned(),
    ];
    // Whose getters return their bytes
    if definition
        .fields
        .iter()
        .any(|field| field.field_type == FieldType::Array(Scalar::Bool))
    {
        docs.push("Its arrays of bools are new bools, true where a byte isn't 0.".to_owned());
    }
    docs.push(format!(
        "It fails with a {DECODE_ERROR} if a field lies outside the bytes."
    ));
    docs
}

/// The start of `checkedFields()`, whose body reads a message's or table's
/// fields as `Fields()` did before its fast path
fn checked_fields(writer: &mut CodeWriter, name: &str) {
    writer.blank();
    writer.lines(&prose(&[format!(
        "checkedFields reads every field of {} as its getters read them, for \
         the error of the first field that fails, where Fields' own reads \
         fail. It isn't inlined, which keeps it out of Fields' code.",
        article(name)
    )]));
    writer.line("//");
    writer.line("//go:noinline");
    writer.open(format!(
        "func ({READER} {name}) checkedFields() ({name}Fields, error) {{"
    ));
}

/// The expression of the offset of field `index` of a message, of `layout`,
/// or of a nested table, without one: a call that returns its position and
/// an error. Uint32 offsets, which nested tables have, are read with the
/// runtime's `Uint32FieldOffset()`, which inlines, from the slot that follows
/// the table's position or the message's header, and other messages' with
/// the reader's `RootOffset()`.
fn field_offset(layout: Option<Layout>, index: usize) -> String {
    match layout {
        None => {
            let slot = if index == 0 {
                format!("{READER}.position")
            } else {
                format!("{READER}.position+{}", index * NESTED_OFFSET_SIZE)
            };
            format!("tafla.Uint32FieldOffset({READER}.bytes, {READER}.position, {slot})")
        }
        Some(layout) if layout.offset_type == OffsetType::Uint32 => {
            let slots = layout.header_slots();
            let slot = (slots + index) * NESTED_OFFSET_SIZE;
            format!("tafla.Uint32FieldOffset({READER}.bytes, 0, {slot})")
        }
        Some(_) => format!("reader.RootOffset({index})"),
    }
}

/// Whether reading a field, whose offset `offset` reads, takes a reader: to
/// read the offset, or the field's value, which every field has but a nested
/// table
fn reads_with_reader(offset: &str, field_type: FieldType) -> bool {
    offset.starts_with("reader.") || !matches!(field_type, FieldType::Table(_))
}

/// The line that creates the reader that a message's or nested table's
/// fields are read with, in its layout, a constant, rather than one that the
/// reader holds, so that its reads compile for that layout's offset type
/// where they're inlined
fn reader_line(layout: Option<Layout>) -> String {
    match layout {
        Some(_) => format!("reader := tafla.NewTableReader({READER}.bytes, {READER}.layout())"),
        None => format!("reader := tafla.NewTableReader({READER}.bytes, tafla.TableLayout{{}})"),
    }
}

/// Whether each definition is a table that a field of another holds, and
/// whether each holds such a table
fn nested_tables(schema: &Schema) -> (Vec<bool>, Vec<bool>) {
    let mut nested = vec![false; schema.definitions.len()];
    let mut holds = vec![false; schema.definitions.len()];
    for (index, definition) in schema.definitions.iter().enumerate() {
        for field in &definition.fields {
            if let FieldType::Table(table) = field.field_type {
                nested[table] = true;
                holds[index] = true;
            }
        }
    }
    (nested, holds)
}

/// What the fast path of each table's `Fields()` reads, from those of the
/// tables nested in it, which the checker keeps from nesting themselves, so
/// that each is computed once. A vector's items are read in their own loop,
/// and count as one field.
fn fast_reads(schema: &Schema) -> Vec<FastReads> {
    fn reads(schema: &Schema, index: usize, memo: &mut [Option<FastReads>]) -> FastReads {
        if let Some(reads) = memo[index] {
            return reads;
        }

        let mut own = FastReads::default();
        for field in &schema.definition(index).fields {
            own.fields += 1;
            match field.field_type {
                FieldType::Scalar(_) | FieldType::Struct(_) => {}
                FieldType::Table(nested) => {
                    let nested = reads(schema, nested, memo);
                    if nested.fields <= MAX_FAST_INLINE {
                        own.fields += nested.fields;
                        own.reader |= nested.reader;
                        own.position |= nested.position;
                    } else {
                        own.position = true;
                    }
                }
                _ => {
                    own.reader = true;
                    own.position = true;
                }
            }
        }

        memo[index] = Some(own);
        own
    }

    let mut memo = vec![None; schema.definitions.len()];
    (0..schema.definitions.len())
        .map(|index| reads(schema, index, &mut memo))
        .collect()
}

/// Whether each message or table that `Fields()` reads whole reads its
/// fields in `readFields()`, into a pointer, as its own `Fields()` and that of
/// a table that holds it call it: each nested table, and each message or table
/// that holds one, but the items of vectors. A struct of fields returned whole
/// is zeroed and copied by each caller, and on the stack when it doesn't fit
/// in registers, as the Go comparison's document's columns don't: reading the
/// document into a pointer, as well as its columns, took 0.92 of the time
/// that returning it took, in Go 1.27 on an Apple M2 Pro. An item of a vector
/// that holds a table returns its struct, small enough for registers, which
/// read the vector of 100 nested tables 2–3% faster than a pointer.
fn readable_into(
    schema: &Schema,
    readable_whole: &[bool],
    nested: &[bool],
    holds: &[bool],
) -> Vec<bool> {
    (0..schema.definitions.len())
        .map(|index| {
            readable_whole[index] && (nested[index] || holds[index] && !schema.is_item(index))
        })
        .collect()
}

/// Whether each definition is a message or table that `Fields()` reads
/// whole: one whose nested tables have `Fields()` too, and whose vectors hold
/// tables that do and allocate nothing when they're read whole, so that what
/// reading it allocates stays in proportion to its bytes, however corrupted.
/// A table with a field that may be missing has no `Fields()` yet, and
/// neither has a table that holds it, since `Fields()` reads every field
/// without the checks that find such a field in the table.
/// An item could otherwise allocate an array, or a vector, that corrupted
/// offsets lead every item to, as many times as there are items, and a
/// table that holds itself, which only a vector can, could be read as deep
/// as its bytes lead. A table that allocates nothing has only scalars,
/// strings and arrays of bytes, which are read in place, structs and nested
/// tables of the same, and no vectors, so no table that holds itself has
/// `Fields()`, nor a table that holds one.
fn readable_whole(schema: &Schema) -> Vec<bool> {
    let tables = |definition: &Definition| {
        definition
            .fields
            .iter()
            .filter_map(|field| match field.field_type {
                FieldType::Table(index) | FieldType::Vector(index) => Some(index),
                _ => None,
            })
            .collect::<Vec<_>>()
            .into_iter()
    };
    let components = strongly_connected_components(&schema.definitions, tables);

    // A component completes after those that it reaches, so each table's
    // nested tables and items come before it in the order of their
    // components. Those that it lies in a component with don't, and are
    // taken as neither, which they're not, since they hold it through a
    // vector.
    let count = schema.definitions.len();
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|&index| components[index]);

    let mut allocates_nothing = vec![false; count];
    let mut whole = vec![false; count];
    for index in order {
        let definition = schema.definition(index);
        if definition.is_struct() {
            continue;
        }

        allocates_nothing[index] = definition
            .fields
            .iter()
            .all(|field| match field.field_type {
                FieldType::Scalar(_)
                | FieldType::String
                | FieldType::Array(Scalar::Uint8)
                | FieldType::Struct(_) => true,
                FieldType::Table(nested) => allocates_nothing[nested],
                // A vector of strings allocates a slice of its strings
                FieldType::Array(_)
                | FieldType::StringVector
                | FieldType::StructArray(_)
                | FieldType::Vector(_) => false,
            });
        whole[index] = !definition.has_missing_fields()
            && definition
                .fields
                .iter()
                .all(|field| match field.field_type {
                    FieldType::Table(nested) => whole[nested],
                    FieldType::Vector(item) => allocates_nothing[item] && whole[item],
                    _ => true,
                });
    }

    whole
}

/// Whether the Go struct of the struct `index` lies in memory as its bytes
/// do, on every platform, so that an array of it can be read in place. Go
/// lays out a struct's fields in order, each at the next multiple of its
/// alignment, which is its size, but 4 for 64-bit scalars on 32-bit
/// platforms, and a struct's alignment is its largest field's, which its
/// size is a multiple of. A struct's bytes have no padding, so they lie as
/// its Go struct does when each scalar's offset is a multiple of its size,
/// each struct within it, which must lie so too, at a multiple of its
/// alignment, and its size is a multiple of its alignment, its largest
/// scalar's size. No bool lies in place, since Go reads a bool from a byte
/// other than 0 or 1 as neither, and no float16, which is a float32 in Go.
fn lies_in_place(schema: &Schema, index: usize) -> bool {
    let definition = schema.definition(index);
    let mut offset: usize = 0;
    for field in &definition.fields {
        let (size, alignment) = match field.field_type {
            // Nor a float16, whose member is a float32, twice its size
            FieldType::Scalar(Scalar::Bool | Scalar::Float16) => return false,
            FieldType::Scalar(scalar) => (usize::from(scalar.size()), usize::from(scalar.size())),
            FieldType::Struct(nested) => {
                if !lies_in_place(schema, nested) {
                    return false;
                }
                let layout = schema.definition(nested).struct_layout();
                (layout.size, usize::from(layout.alignment))
            }
            _ => unreachable!("a struct holds only scalars and structs"),
        };
        if !offset.is_multiple_of(alignment) {
            return false;
        }
        offset += size;
    }

    let layout = definition.struct_layout();
    layout.size.is_multiple_of(usize::from(layout.alignment))
}

/// A versioned message's `New<Message>`, which reads its version and
/// checks it: that it's the message's own, or from its first version,
/// `since`, to its own, which it then holds when `holds_version`
fn constructor(writer: &mut CodeWriter, name: &str, since: Option<u32>, holds_version: bool) {
    let mut docs = vec![
        format!(
            "New{name} reads {} from bytes, which it keeps rather",
            article(name)
        ),
        format!("than copying them. It fails with a {DECODE_ERROR} if bytes are"),
    ];
    if since.is_some() {
        docs.push(format!(
            "in a format version before [{name}FirstVersion] or after [{name}FormatVersion]."
        ));
    } else {
        docs.push("in another format version.".to_owned());
    }
    writer.blank();
    writer.lines(&prose(&docs));

    writer.open(format!("func New{name}(bytes []byte) ({name}, error) {{"));
    writer.line(format!("version, err := {name}VersionOf(bytes)"));
    writer.open("if err != nil {");
    writer.line(format!("return {name}{{}}, err"));
    writer.close("}");
    // A first version of 0 leaves no version before it, whose unsigned
    // comparison staticcheck would find always false
    let rejected = match since {
        Some(0) => format!("version > {name}FormatVersion"),
        Some(_) => format!("version < {name}FirstVersion || version > {name}FormatVersion"),
        None => format!("version != {name}FormatVersion"),
    };
    writer.open(format!("if {rejected} {{"));
    writer.line(format!(
        "return {name}{{}}, tafla.NewUnsupportedVersionError(version, {name}FormatVersion)"
    ));
    writer.close("}");
    writer.blank();
    if holds_version {
        writer.line(format!(
            "return {name}{{bytes: bytes, version: version}}, nil"
        ));
    } else {
        writer.line(format!("return {name}{{bytes: bytes}}, nil"));
    }
    writer.close("}");
}

/// The `Has<Field>()` of field `index`, a scalar that may be missing,
/// which tells whether the table holds it, as the checks of its getter
/// find it
fn presence_method(
    writer: &mut CodeWriter,
    definition: &Definition,
    index: usize,
    layout: Option<Layout>,
) {
    let name = &definition.name;
    let field = &definition.fields[index];
    let getter = exported(&field.name);
    let presence = exported(&format!("has_{}", field.name));

    // A field that a later version added is missing from a table of an
    // earlier one, which the message's version alone tells
    let checks = definition.presence(index);
    let by_version = match checks {
        Presence {
            added: Some(Added::Version(since)),
            checks_offset: false,
        } => Some(since),
        _ => None,
    };
    let docs = match by_version {
        Some(since) => format!(
            "{presence} returns whether the table holds [{name}.{getter}], which a table of a \
             version before {since} doesn't. It never fails."
        ),
        None => format!(
            "{presence} returns whether the table holds [{name}.{getter}]. It fails with a \
             {DECODE_ERROR} if the field's offset lies outside the bytes."
        ),
    };

    writer.blank();
    writer.lines(&go_doc(&wrap(&docs)));
    writer.open(format!(
        "func ({READER} {name}) {presence}() (bool, error) {{"
    ));
    if let Some(since) = by_version {
        writer.line(format!("return {READER}.version >= {since}, nil"));
    } else {
        let offset = field_offset(layout, index);
        let reader = offset.starts_with("reader.");
        missing_checks(writer, checks, index, layout, reader, "false, nil", "false");
        writer.line(format!(
            "return position != {}, nil",
            absent_position(layout)
        ));
    }
    writer.close("}");
}

/// The lines that find field `index` of a table, which may be missing from
/// it, as `presence` describes, returning `missing` when it is, and `failed`
/// and the error of a read that fails, and then read its offset into
/// `position`, with the reader that `reader` says that they need. The first
/// value of a table that a later revision added the field to starts at its
/// first field's offset, which is read into `first`; its offset is then
/// read, which is 0 when it lies in the padding before an aligned first
/// value, and which the caller compares with an absent field's.
fn missing_checks(
    writer: &mut CodeWriter,
    presence: Presence,
    index: usize,
    layout: Option<Layout>,
    reader: bool,
    missing: &str,
    failed: &str,
) {
    if let Some(Added::Version(since)) = presence.added {
        writer.open(format!("if {READER}.version < {since} {{"));
        writer.line(format!("return {missing}"));
        writer.close("}");
        writer.blank();
    }

    if reader {
        writer.line(reader_line(layout));
    }
    if let Some(Added::Revision { end }) = presence.added {
        // A nested table's first value lies at a position in the bytes
        // that hold it, which counts from the table's own position
        let first = match layout {
            Some(_) => "first".to_owned(),
            None => format!("first-{READER}.position"),
        };
        declare_read(writer, "first", &field_offset(layout, 0), failed);
        writer.open(format!("if {first} < {end} {{"));
        writer.line(format!("return {missing}"));
        writer.close("}");
        writer.blank();
    }

    find_field(writer, &field_offset(layout, index), failed);
}

/// The position that the offset of an absent field leads to: 0 at the root,
/// of a message, and a nested table's own position, which its offsets count
/// from
fn absent_position(layout: Option<Layout>) -> String {
    match layout {
        Some(_) => "0".to_owned(),
        None => format!("{READER}.position"),
    }
}

/// The lines that read and return a scalar at `position`, with its error
fn read_scalar_value(writer: &mut CodeWriter, scalar: Scalar, enumeration: Option<&Enum>) {
    if scalar == Scalar::Bool {
        writer.line("value, err := reader.GetUint8(position)");
        writer.line("return value != 0, err");
    } else if scalar == Scalar::Float16 {
        // Its bits, widened here, where they inline, rather than by the
        // reader's GetFloat16(), which is too large to
        writer.line("value, err := reader.GetUint16(position)");
        writer.line("return tafla.Float16(value).Float32(), err");
    } else if let Some(enumeration) = enumeration {
        // The getter returns the enum, which the runtime reads as its integer
        writer.line(format!(
            "value, err := reader.Get{}(position)",
            method(scalar)
        ));
        writer.line(format!("return {}(value), err", enumeration.name));
    } else {
        writer.line(format!("return reader.Get{}(position)", method(scalar)));
    }
}

/// A scalar's default as a Go expression of its type: a constant, but for a
/// float's negative zero, which Go's constants don't have, and which is read
/// from its bits. A `float32`'s is the shortest decimal that rounds to it.
fn default_literal(value: ScalarValue, scalar: Scalar) -> String {
    match value {
        ScalarValue::Float(value) if is_negative_zero(value) => {
            // A float16 reads as a float32
            if scalar == Scalar::Float64 {
                "math.Float64frombits(0x8000_0000_0000_0000)".to_owned()
            } else {
                "math.Float32frombits(0x8000_0000)".to_owned()
            }
        }
        _ => doc_literal(value, scalar),
    }
}

/// A scalar's default as its documentation gives it
fn doc_literal(value: ScalarValue, scalar: Scalar) -> String {
    match value {
        ScalarValue::Bool(value) => value.to_string(),
        ScalarValue::Integer(value) => value.to_string(),
        ScalarValue::Float(value) if is_negative_zero(value) => "-0".to_owned(),
        // The checker holds a float32's default as the float32 nearest to it,
        // and a float16's as the float16, which a float32 holds exactly
        #[allow(clippy::cast_possible_truncation)]
        ScalarValue::Float(value) if scalar != Scalar::Float64 => format!("{:?}", value as f32),
        ScalarValue::Float(value) => format!("{value:?}"),
    }
}

fn is_negative_zero(value: f64) -> bool {
    value == 0.0 && value.is_sign_negative()
}

/// The lines that declare `local`, of the value of `read`, a call that
/// returns it and an error, running `fail`, a statement that returns, if it
/// fails
fn declare_or(writer: &mut CodeWriter, local: &str, read: &str, fail: &str) {
    writer.line(format!("{local}, err := {read}"));
    fail_on_error(writer, fail);
}

/// A position, an expression, as gofmt writes it among a call's arguments,
/// where a sum isn't spaced
fn among_arguments(position: &str) -> String {
    position.replace(" + ", "+")
}

/// The lines that assign `value` and the error of `read`, a call that
/// returns them, running `fail`, a statement that returns, if it fails
fn assign_or(writer: &mut CodeWriter, value: &str, read: &str, fail: &str) {
    writer.open(format!("if {value}, err = {read}; err != nil {{"));
    writer.line(fail);
    writer.close("}");
}

/// The lines that run `fail`, a statement that returns, if `err` is set
fn fail_on_error(writer: &mut CodeWriter, fail: &str) {
    writer.open("if err != nil {");
    writer.line(fail);
    writer.close("}");
}

/// The lines that find a field's position from `offset`, a call that returns
/// it and an error, returning `zero` and the error if it fails
fn find_field(writer: &mut CodeWriter, offset: &str, zero: &str) {
    writer.line(format!("position, err := {offset}"));
    return_on_error(writer, zero);
}

/// The lines that assign `value` and the error of `read`, a call that
/// returns them, returning `zero` and the error if it fails
fn assign_read(writer: &mut CodeWriter, value: &str, read: &str, zero: &str) {
    writer.open(format!("if {value}, err = {read}; err != nil {{"));
    writer.line(return_error(zero));
    writer.close("}");
}

/// The lines that declare `local`, of the value of `read`, a call that
/// returns it and an error, returning `zero` and the error if it fails
fn declare_read(writer: &mut CodeWriter, local: &str, read: &str, zero: &str) {
    writer.line(format!("{local}, err := {read}"));
    return_on_error(writer, zero);
}

fn return_on_error(writer: &mut CodeWriter, zero: &str) {
    writer.open("if err != nil {");
    writer.line(return_error(zero));
    writer.close("}");
}

/// The statement that returns `zero` and `err`, or `err` alone where `zero`
/// is empty, as a function that returns only an error does
fn return_error(zero: &str) -> String {
    if zero.is_empty() {
        "return err".to_owned()
    } else {
        format!("return {zero}, err")
    }
}

/// The documentation of a field's getter: the field's own, and what the
/// getter returns, when the table doesn't hold the field too, which
/// `missing` tells after its subject, and when it fails. The getter of a
/// vector, a vector of strings or an array of structs returns a view, which
/// reads each item when it's asked for.
fn getter_docs(getter: &str, field: &Field, missing: Option<&str>) -> Vec<String> {
    let (views, condition) = match field.field_type {
        FieldType::Vector(_) => (
            Some("the vector's items"),
            "if the field, or the vector's count or the ends of its items, lie outside \
             the bytes. An item fails with one when it's read if its own bytes are corrupt.",
        ),
        FieldType::StructArray(_) => (
            Some("the array's structs"),
            "if the field or its structs lie outside the bytes.",
        ),
        FieldType::StringVector => (
            Some("the vector's strings"),
            "if the field, or the vector's count or the ends of its strings, lie outside \
             the bytes. A string fails with one when it's read if it lies outside the bytes \
             or isn't valid UTF-8.",
        ),
        _ => (None, "if the field lies outside the bytes."),
    };

    let mut lines = field.docs.clone();
    let note = match field.field_type {
        FieldType::Array(Scalar::Bool) => {
            Some("A byte for each bool, which is true where it isn't 0")
        }
        FieldType::Scalar(Scalar::Float16) => {
            Some("A float16, widened to a float32, which holds it exactly")
        }
        FieldType::Array(Scalar::Float16) => {
            Some("The bits of each float16, which Float32() widens")
        }
        _ => None,
    };
    if let Some(note) = note {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(note.to_owned());
    }
    if !lines.is_empty() {
        lines.push(String::new());
    }
    let mut subject = if lines.is_empty() { getter } else { "It" };
    let mut sentences = Vec::new();
    if let Some(items) = views {
        sentences.push(format!(
            "{subject} views {items}, reading each one when it's asked for."
        ));
        subject = "It";
    }
    if let Some(missing) = missing {
        sentences.push(format!("{subject} {missing}."));
        subject = "It";
    }
    sentences.push(format!("{subject} fails with a {DECODE_ERROR} {condition}"));
    lines.extend(wrap(&sentences.join(" ")));
    lines
}

/// The width of the text of a top-level comment, after `// `, which the
/// generated prose wraps at, as Go's code is commonly wrapped at 80 columns
const COMMENT_WIDTH: usize = 77;

/// The lines of a doc comment of the generated code's own prose, given in
/// parts that it joins with spaces and wraps at [`COMMENT_WIDTH`], which gofmt
/// keeps, since it doesn't reflow comments
fn prose(parts: &[String]) -> Vec<String> {
    go_doc(&wrap(&parts.join(" ")))
}

/// Text wrapped at [`COMMENT_WIDTH`], between its words
fn wrap(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > COMMENT_WIDTH {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// A composite literal of the struct of fields `fields_type`, after `prefix`
/// and before `suffix` on its first and last lines, with a line for each
/// member, aligned as gofmt aligns them: the values of a run of consecutive
/// members on one line each start in one column. A nested table's literal,
/// on lines of its own, ends a run, and so does a name much longer or shorter
/// than those before it, as `KeyRuns` decides.
fn fields_literal(
    writer: &mut CodeWriter,
    prefix: &str,
    fields_type: &str,
    members: &[Member],
    suffix: &str,
) {
    writer.open(format!("{prefix}{fields_type}{{"));

    let mut runs = KeyRuns::default();
    let mut run = Vec::new();
    for member in members {
        match member {
            Member::Local { name, local } => {
                if runs.starts_run(name.len()) {
                    key_run(writer, &mut run);
                }
                run.push((name.as_str(), local.as_str()));
            }
            Member::Table {
                name,
                fields_type,
                members,
            } => {
                runs.starts_run(0);
                key_run(writer, &mut run);
                fields_literal(writer, &format!("{name}: "), fields_type, members, ",");
            }
        }
    }
    key_run(writer, &mut run);

    writer.close(format!("}}{suffix}"));
}

/// The lines of a run of a composite literal's members, each a name and the
/// local that holds its value, whose values start in one column, and which
/// it leaves empty for the next run
fn key_run(writer: &mut CodeWriter, run: &mut Vec<(&str, &str)>) {
    let width = run
        .iter()
        .map(|(name, _)| name.len() + 1)
        .max()
        .unwrap_or(0);
    for (name, local) in run.drain(..) {
        writer.line(format!("{:width$} {local},", format!("{name}:")));
    }
}

/// gofmt's rule for which keys of a composite literal, with an element on
/// each line, it aligns the values of, from `exprList()` of Go 1.27's
/// `go/printer`. A key starts a run of its own after an element on several
/// lines, and where it or the key before it is longer than 40 bytes and it's
/// at least 2.5 times as long, or at most 1/2.5 times as long, as the mean of
/// the keys of the run so far. Otherwise it joins the run of the key before
/// it. The mean is gofmt's approximation of the geometric mean, from
/// `log2ish()` and `exp2ish()`, so that a key at the threshold falls on the
/// side that gofmt puts it.
#[derive(Default)]
struct KeyRuns {
    previous: usize,
    log_sum: f64,
    count: u32,
}

impl KeyRuns {
    /// Whether the next key, of `size` bytes, starts a run: 0 for the key of
    /// an element on several lines, which is in no run
    fn starts_run(&mut self, size: usize) -> bool {
        const SMALL: usize = 40;
        const RATIO: f64 = 2.5;

        // A name's length is far below the 2^53 that an f64 holds exactly
        #[expect(clippy::cast_precision_loss)]
        let length = size as f64;
        let previous = std::mem::replace(&mut self.previous, size);

        let starts = if previous == 0 || size == 0 {
            true
        } else if previous <= SMALL && size <= SMALL {
            false
        } else {
            let ratio = length / exp2ish(self.log_sum / f64::from(self.count));
            RATIO * ratio <= 1.0 || RATIO <= ratio
        };

        if starts {
            self.log_sum = 0.0;
            self.count = 0;
        }
        if size > 0 {
            self.log_sum += log2ish(size);
            self.count += 1;
        }

        starts
    }
}

/// gofmt's approximation of the base-2 logarithm of `size`, which is at
/// least 1: its exponent, and its fraction in place of the fraction's
/// logarithm
fn log2ish(size: usize) -> f64 {
    let exponent = usize::BITS - size.leading_zeros();
    // A name's length is far below the 2^53 that an f64 holds exactly
    #[expect(clippy::cast_precision_loss)]
    let fraction = size as f64 / 2f64.powi(exponent.cast_signed());

    f64::from(exponent) + 2.0 * (fraction - 1.0)
}

/// gofmt's approximation of 2 to the power of `exponent`, the inverse of
/// `log2ish()`
fn exp2ish(exponent: f64) -> f64 {
    let whole = exponent.floor();
    // A mean of `log2ish()` of lengths is within 0 to 64
    #[expect(clippy::cast_possible_truncation)]
    let power = 2f64.powi(whole as i32);

    (1.0 + exponent - whole) * power
}

/// The fields of a struct or the constants of a block, each a name and what
/// follows it, a field's type or a constant's type and value, after its
/// documentation, which isn't reformatted, and aligned as gofmt aligns them:
/// what follows the names of consecutive members starts in one column, and a
/// comment between two members starts another run of them
fn aligned_members(writer: &mut CodeWriter, members: &[(&[String], String, String)]) {
    let mut start = 0;
    while start < members.len() {
        let mut end = start + 1;
        while end < members.len() && members[end].0.is_empty() {
            end += 1;
        }
        let width = members[start..end]
            .iter()
            .map(|(_, name, _)| name.len())
            .max()
            .unwrap_or(0);

        for (docs, name, rest) in &members[start..end] {
            for line in *docs {
                writer.line(format!("// {line}").trim_end());
            }
            writer.line(format!("{name:width$} {rest}"));
        }
        start = end;
    }
}

/// An enum: a defined type of its integer type, so that a field of it holds
/// any integer of that type, and a block of typed constants, one for each
/// value that the schema names, `<Enum><Value>`, which no keyword of Go's
/// can be. Each value is the schema's integer as it's written, since Go's
/// constants hold every integer from an int64's least to a uint64's greatest.
fn enumeration_type(writer: &mut CodeWriter, enumeration: &Enum) {
    let name = &enumeration.name;
    let underlying = scalar_type(enumeration.underlying);

    writer.blank();
    writer.lines(&go_doc(&enumeration.docs));
    writer.line(format!("type {name} {underlying}"));

    // Every constant has the enum's type, so their values align as their
    // types do
    let constants: Vec<(&[String], String, String)> = enumeration
        .values
        .iter()
        .map(|value| {
            (
                value.docs.as_slice(),
                format!("{name}{}", pascal_case(&value.name)),
                format!("{name} = {}", value.value),
            )
        })
        .collect();

    writer.blank();
    writer.lines(&prose(&[
        format!("The values of [{name}] that the schema names. A field of it holds any"),
        format!("{underlying}, whether it's one of them or not."),
    ]));
    writer.open("const (");
    aligned_members(writer, &constants);
    writer.close(")");
}

/// The view of a vector of a table, which reads each item when it's asked
/// for, from the item's end and the end of the item before it
fn vector_view(writer: &mut CodeWriter, definition: &Definition) {
    let table = &definition.name;
    let view = format!("{table}Vector");

    writer.blank();
    writer.lines(&prose(&[format!(
        "{view} is a vector of [{table}]s, which reads each item when it's asked for."
    )]));
    writer.open(format!("type {view} struct {{"));
    writer.line("vector tafla.Vector");
    writer.close("}");

    writer.blank();
    writer.lines(&prose(&["Len returns the number of items.".to_owned()]));
    writer.open(format!("func ({VIEW} {view}) Len() int {{"));
    writer.line(format!("return {VIEW}.vector.Len()"));
    writer.close("}");

    writer.blank();
    writer.lines(&prose(&[
        "Get reads item index, without reading the others. It fails with a".to_owned(),
        format!("{DECODE_ERROR} if the item lies outside the bytes, and panics if"),
        "index is out of range, as indexing a slice does.".to_owned(),
    ]));
    writer.open(format!(
        "func ({VIEW} {view}) Get(index int) ({table}, error) {{"
    ));
    writer.line(format!("bytes, err := {VIEW}.vector.GetInPlace(index)"));
    writer.line(format!("return {table}{{bytes: bytes}}, err"));
    writer.close("}");

    writer.blank();
    writer.lines(&prose(&[
        "All returns an iterator over the items, which reads each item's end".to_owned(),
        "once. An item that fails doesn't keep the others from being read.".to_owned(),
    ]));
    writer.open(format!(
        "func ({VIEW} {view}) All() iter.Seq2[{table}, error] {{"
    ));
    writer.open(format!("return func(yield func({table}, error) bool) {{"));
    writer.open(format!(
        "for bytes, err := range {VIEW}.vector.ItemsInPlace() {{"
    ));
    writer.open(format!("if !yield({table}{{bytes: bytes}}, err) {{"));
    writer.line("return");
    writer.close("}");
    writer.close("}");
    writer.close("}");
    writer.close("}");
}

/// The view of an array of a struct, which reads each struct when it's
/// asked for, from their bytes, or all of them at once, in place where the
/// struct `lies_in_place`
fn struct_array_view(writer: &mut CodeWriter, definition: &Definition, lies_in_place: bool) {
    let structure = &definition.name;
    let view = format!("{structure}Array");
    let size = definition.struct_layout().size;

    writer.blank();
    writer.lines(&prose(&[format!(
        "{view} is an array of [{structure}]s, which reads each struct when it's asked for, \
         or all of them at once with Slice(), in place where it can."
    )]));
    writer.open(format!("type {view} struct {{"));
    writer.line("bytes []byte");
    writer.close("}");

    writer.blank();
    writer.lines(&prose(&["Len returns the number of structs.".to_owned()]));
    writer.open(format!("func ({VIEW} {view}) Len() int {{"));
    writer.line(format!("return len({VIEW}.bytes) / {size}"));
    writer.close("}");

    writer.blank();
    writer.lines(&prose(&[
        "Get reads struct index. It panics if index is out of range, as".to_owned(),
        "indexing a slice does.".to_owned(),
    ]));
    writer.open(format!(
        "func ({VIEW} {view}) Get(index int) {structure} {{"
    ));
    writer.line(format!(
        "return read{structure}({VIEW}.bytes[index*{size}:])"
    ));
    writer.close("}");

    // It advances through the bytes, whose length bounds each read, rather
    // than finding each struct at its index
    writer.blank();
    writer.lines(&prose(&[
        "All returns an iterator over the indices and structs, which reads each".to_owned(),
        "struct from the bytes in turn.".to_owned(),
    ]));
    writer.open(format!(
        "func ({VIEW} {view}) All() iter.Seq2[int, {structure}] {{"
    ));
    writer.open(format!("return func(yield func(int, {structure}) bool) {{"));
    writer.line(format!("bytes := {VIEW}.bytes"));
    writer.open(format!("for index := 0; len(bytes) >= {size}; index++ {{"));
    writer.open(format!("if !yield(index, read{structure}(bytes)) {{"));
    writer.line("return");
    writer.close("}");
    writer.line(format!("bytes = bytes[{size}:]"));
    writer.close("}");
    writer.close("}");
    writer.close("}");

    writer.blank();
    if lies_in_place {
        writer.lines(&prose(&[
            "AsSlice returns the structs in place, and true, or nil and false when".to_owned(),
            format!("they aren't aligned to [{structure}] in memory or the host is big-endian."),
            "An empty array is always in place. The slice shares the table's bytes,".to_owned(),
            "so it changes when they do, and writing to it writes to them.".to_owned(),
        ]));
        writer.open(format!(
            "func ({VIEW} {view}) AsSlice() ([]{structure}, bool) {{"
        ));
        writer.line(format!(
            "return tafla.StructsInPlace[{structure}]({VIEW}.bytes)"
        ));
    } else {
        writer.lines(&prose(&[
            format!(
                "AsSlice returns nil and false: the fields of {} don't",
                article(structure)
            ),
            "lie in memory as its bytes hold them, so its structs are never in place.".to_owned(),
        ]));
        writer.open(format!(
            "func ({VIEW} {view}) AsSlice() ([]{structure}, bool) {{"
        ));
        writer.line("return nil, false");
    }
    writer.close("}");

    writer.blank();
    writer.lines(&prose(&[
        format!("Slice returns the structs in place when [{view}.AsSlice] can, and"),
        "otherwise a copy. Treat the slice as read-only: whether it shares the".to_owned(),
        "table's bytes depends on the host and on where the bytes lie, so writing".to_owned(),
        "to it may write to the table.".to_owned(),
    ]));
    writer.open(format!("func ({VIEW} {view}) Slice() []{structure} {{"));
    writer.open(format!("if structs, ok := {VIEW}.AsSlice(); ok {{"));
    writer.line("return structs");
    writer.close("}");
    writer.blank();
    writer.line(format!(
        "structs := make([]{structure}, len({VIEW}.bytes)/{size})"
    ));
    writer.open("for index := range structs {");
    writer.line(format!(
        "structs[index] = read{structure}({VIEW}.bytes[index*{size}:])"
    ));
    writer.close("}");
    writer.line("return structs");
    writer.close("}");
}

/// The expression that reads a scalar at `offset` in `bytes`, as its
/// `enumeration` when it has one, which the unsigned integer that holds its
/// bits converts to as it converts to a signed integer
fn read_scalar(scalar: Scalar, enumeration: Option<&Enum>, offset: usize) -> String {
    read_scalar_at(scalar, enumeration, "bytes", &offset.to_string())
}

/// The expression that reads a scalar at `offset`, an expression, in the
/// slice `bytes`, as [`read_scalar`] reads it
fn read_scalar_at(scalar: Scalar, enumeration: Option<&Enum>, bytes: &str, offset: &str) -> String {
    let at = if offset == "0" {
        bytes.to_owned()
    } else {
        format!("{bytes}[{offset}:]")
    };
    let bits = |size: u8| format!("binary.LittleEndian.Uint{}({at})", 8 * size);

    if let Some(enumeration) = enumeration {
        let unsigned = match scalar.size() {
            1 => format!("{bytes}[{offset}]"),
            size => bits(size),
        };
        return format!("{}({unsigned})", enumeration.name);
    }

    match scalar {
        Scalar::Bool => format!("{bytes}[{offset}] != 0"),
        Scalar::Int8 => format!("int8({bytes}[{offset}])"),
        Scalar::Uint8 => format!("{bytes}[{offset}]"),
        Scalar::Int16 | Scalar::Int32 | Scalar::Int64 => {
            format!("{}({})", scalar_type(scalar), bits(scalar.size()))
        }
        Scalar::Uint16 | Scalar::Uint32 | Scalar::Uint64 => bits(scalar.size()),
        Scalar::Float16 => format!("tafla.Float16({}).Float32()", bits(2)),
        Scalar::Float32 => format!("math.Float32frombits({})", bits(4)),
        Scalar::Float64 => format!("math.Float64frombits({})", bits(8)),
    }
}

/// The lines that write the scalar `member` at `offset` in the slice `bytes`.
/// A member of an `enumeration` is of the enum's type, which converts to the
/// unsigned integer that holds its bits, as a signed integer does.
fn put_scalar(
    writer: &mut CodeWriter,
    scalar: Scalar,
    enumeration: Option<&Enum>,
    member: &str,
    bytes: &str,
    offset: usize,
) {
    let at = at(bytes, offset);
    let put =
        |size: u8, value: String| format!("binary.LittleEndian.PutUint{}({at}, {value})", 8 * size);

    match scalar {
        Scalar::Bool => {
            writer.line(format!("{bytes}[{offset}] = 0"));
            writer.open(format!("if {member} {{"));
            writer.line(format!("{bytes}[{offset}] = 1"));
            writer.close("}");
        }
        Scalar::Uint8 if enumeration.is_none() => {
            writer.line(format!("{bytes}[{offset}] = {member}"));
        }
        Scalar::Int8 | Scalar::Uint8 => writer.line(format!("{bytes}[{offset}] = byte({member})")),
        Scalar::Uint16 | Scalar::Uint32 | Scalar::Uint64 if enumeration.is_none() => {
            writer.line(put(scalar.size(), member.to_owned()));
        }
        Scalar::Int16
        | Scalar::Uint16
        | Scalar::Int32
        | Scalar::Uint32
        | Scalar::Int64
        | Scalar::Uint64 => {
            let size = scalar.size();
            writer.line(put(size, format!("uint{}({member})", 8 * size)));
        }
        Scalar::Float16 => writer.line(put(
            2,
            format!("uint16(tafla.Float16FromFloat32({member}))"),
        )),
        Scalar::Float32 => writer.line(put(4, format!("math.Float32bits({member})"))),
        Scalar::Float64 => writer.line(put(8, format!("math.Float64bits({member})"))),
    }
}

/// The lines that write an offset, a count or a length, `value`, in `width`
/// bytes at `position` in the slice `bytes`
fn put_slot(writer: &mut CodeWriter, bytes: &str, width: usize, position: usize, value: &str) {
    match width {
        1 => writer.line(format!("{bytes}[{position}] = {value}")),
        2 => writer.line(format!(
            "binary.LittleEndian.PutUint16({}, {value})",
            at(bytes, position)
        )),
        _ => writer.line(format!(
            "binary.LittleEndian.PutUint32({}, {value})",
            at(bytes, position)
        )),
    }
}

/// The slice `bytes` from `offset`
fn at(bytes: &str, offset: usize) -> String {
    if offset == 0 {
        bytes.to_owned()
    } else {
        format!("{bytes}[{offset}:]")
    }
}

/// The layout of message `name`, as an expression of the runtime's, whose
/// version is the message's `FormatVersion` constant
fn layout_expression(layout: Layout, name: &str) -> String {
    let mut expression = "tafla.TableLayout{}".to_owned();
    if layout.sized {
        expression.push_str(".Sized()");
    }
    if layout.version.is_some() {
        expression.push_str(".WithVersion(");
        expression.push_str(name);
        expression.push_str("FormatVersion)");
    }
    match layout.offset_type {
        OffsetType::Uint8 => expression.push_str(".WithOffsetType(tafla.Uint8)"),
        OffsetType::Uint16 => expression.push_str(".WithOffsetType(tafla.Uint16)"),
        OffsetType::Uint32 => {}
    }
    expression
}

/// The zero value of the type that a field's getter returns, `value_type`,
/// which it returns with an error. An enum's is its integer type's.
fn zero_value(field_type: FieldType, value_type: &str) -> String {
    match field_type {
        FieldType::Scalar(Scalar::Bool) => "false".to_owned(),
        FieldType::Scalar(_) => "0".to_owned(),
        FieldType::String => "\"\"".to_owned(),
        FieldType::Array(Scalar::Uint8 | Scalar::Bool) => "nil".to_owned(),
        FieldType::Array(_)
        | FieldType::StringVector
        | FieldType::Struct(_)
        | FieldType::StructArray(_)
        | FieldType::Table(_)
        | FieldType::Vector(_) => format!("{value_type}{{}}"),
    }
}

/// The Go type of a scalar: its own, but for a float16, which Go has none
/// of, a float32, which holds every float16
const fn scalar_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Float16 => "float32",
        _ => scalar.name(),
    }
}

/// The Go type of an array's elements, which the runtime reads in place: the
/// scalar's, but for a float16, the runtime's `Float16`, its bits
const fn element_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Float16 => "tafla.Float16",
        _ => scalar_type(scalar),
    }
}

/// The sentence of a struct's or table's documentation that says how it
/// writes its float16s
const ROUNDED: &str = "Its float16s are written rounded to the nearest float16, as \
     [tafla.Float16FromFloat32] rounds them.";

/// Whether a struct, message or table has a float16 scalar, which it writes
/// rounded
fn has_float16(definition: &Definition) -> bool {
    definition
        .fields
        .iter()
        .any(|field| field.field_type == FieldType::Scalar(Scalar::Float16))
}

/// The name of a scalar in the runtime's getters and setters, such as
/// `Float32` in `GetFloat32()`
fn method(scalar: Scalar) -> String {
    pascal_case(scalar.stored().name())
}

/// The runtime's constant of an alignment of `bytes`
fn alignment_constant(bytes: u8) -> String {
    format!("tafla.Align{bytes}")
}

/// A field's exported name, in `PascalCase`, with a `_` after it if it would
/// clash with a method that the generated types declare
fn exported(name: &str) -> String {
    let exported = pascal_case(name);
    if MEMBERS.contains(&exported.as_str()) {
        format!("{exported}_")
    } else {
        exported
    }
}

/// A `snake_case` name in `PascalCase`, as Go exports it. Like `camelCase`,
/// it drops the underscores, which the checker keeps names distinct without.
fn pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            characters
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + characters.as_str())
                .unwrap_or_default()
        })
        .collect()
}

/// "a [Name]" or "an [Name]", the name linked in documentation
fn article(name: &str) -> String {
    format!("{} [{name}]", indefinite_article(name))
}

/// A Go string literal's contents, with backslashes and quotes escaped
fn go_string(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The lines of a doc comment of `docs`, as gofmt leaves them: gofmt
/// reformats the doc comments of top-level declarations, as `go/doc/comment`
/// parses and prints them, which this follows. It finds the same blocks:
/// paragraphs, headings, including the old style of a line alone between
/// paragraphs, code, which is indented and printed after a tab, and lists,
/// which are indented too, and prints them with gofmt's indentation and
/// blank lines. In paragraphs, gofmt prints two backticks as “ and two
/// single quotes as ”, and link definitions, lines of `[text]: url` alone in
/// a paragraph, after the other blocks. Trailing spaces are trimmed, as in
/// every comment.
///
/// gofmt prints some comments in a form that it would print otherwise again,
/// such as code after a list, which it reads as the list's again, so the
/// comment is reformatted until gofmt would leave it as it is.
fn go_doc(docs: &[String]) -> Vec<String> {
    let mut comment = format_doc(docs);
    // Each round joins blocks, so a few rounds end it
    for _ in 0..8 {
        let text: Vec<String> = comment
            .iter()
            .map(|line| {
                let text = &line[2..];
                text.strip_prefix(' ').unwrap_or(text).to_owned()
            })
            .collect();
        let again = format_doc(&text);
        if again == comment {
            break;
        }
        comment = again;
    }
    comment
}

/// The lines of a doc comment of `docs` as gofmt prints them once
fn format_doc(docs: &[String]) -> Vec<String> {
    let text = docs.join("\n");
    let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let lines = unindent(&lines);
    let blocks = parse_blocks(&lines);

    let mut printed = Vec::new();
    let mut link_definitions = Vec::new();
    let mut printed_blocks = 0;
    for block in &blocks {
        if let Block::Links(definitions) = block {
            link_definitions.extend(definitions.iter().cloned());
            continue;
        }
        if printed_blocks > 0 && block.blank_before() {
            printed.push(String::new());
        }
        block.print(&mut printed);
        printed_blocks += 1;
    }

    if !link_definitions.is_empty() {
        // Used link definitions first, then the others, which gofmt only
        // tells apart by the links in the text, as in `[text]`
        let text_lines = printed.join("\n");
        let (used, unused): (Vec<_>, Vec<_>) = link_definitions
            .into_iter()
            .partition(|(text, _)| text_lines.contains(&format!("[{text}]")));
        for group in [used, unused] {
            if group.is_empty() {
                continue;
            }
            printed.push(String::new());
            for (text, url) in group {
                printed.push(format!("[{text}]: {url}"));
            }
        }
    }

    printed
        .into_iter()
        .map(|line| {
            let line = line.trim_end();
            if line.is_empty() {
                "//".to_owned()
            } else if line.starts_with('\t') {
                format!("//{line}")
            } else {
                format!("// {line}")
            }
        })
        .collect()
}

/// A block of a doc comment, as `go/doc/comment` parses it
enum Block {
    Paragraph(Vec<String>),
    Heading(String),
    Code(Vec<String>),
    List(List),
    /// Link definitions, `[text]: url`, which are printed last
    Links(Vec<(String, String)>),
}

struct List {
    /// Whether a blank line came before the list
    blank_before: bool,
    /// Whether a blank line came between its items
    blank_between: bool,
    /// The number of each item, or `None` in a bullet list, and the lines of
    /// each of its paragraphs
    items: Vec<(Option<String>, Vec<Vec<String>>)>,
}

impl Block {
    /// Whether gofmt prints a blank line before the block, as it does before
    /// every block but a list that had none before it, and whose items have
    /// none between them
    fn blank_before(&self) -> bool {
        match self {
            Self::List(list) => list.blank_before || list.blank_between,
            _ => true,
        }
    }

    fn print(&self, out: &mut Vec<String>) {
        match self {
            Self::Paragraph(lines) => out.extend(lines.iter().map(|line| quotes(line))),
            Self::Heading(text) => out.push(format!("# {text}")),
            Self::Code(lines) => {
                for line in lines {
                    if line.is_empty() {
                        out.push(String::new());
                    } else {
                        out.push(format!("\t{line}"));
                    }
                }
            }
            Self::List(list) => {
                for (index, (number, paragraphs)) in list.items.iter().enumerate() {
                    if index > 0 && list.blank_between {
                        out.push(String::new());
                    }
                    let marker = match number {
                        Some(number) => format!(" {number}. "),
                        None => "  - ".to_owned(),
                    };
                    for (paragraph, lines) in paragraphs.iter().enumerate() {
                        if paragraph > 0 {
                            out.push(String::new());
                        }
                        for (line_index, line) in lines.iter().enumerate() {
                            let prefix = if paragraph == 0 && line_index == 0 {
                                marker.as_str()
                            } else {
                                "    "
                            };
                            out.push(format!("{prefix}{}", quotes(line)));
                        }
                    }
                }
            }
            Self::Links(_) => {}
        }
    }
}

/// Text as gofmt prints it in a paragraph: with two backticks as “ and two
/// single quotes as ”, but in runs of three or more backticks
fn quotes(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("``") {
            if after.starts_with('`') {
                let run = rest.len() - rest.trim_start_matches('`').len();
                out.push_str(&rest[..run]);
                rest = &rest[run..];
            } else {
                out.push('“');
                rest = after;
            }
        } else if let Some(after) = rest.strip_prefix("''") {
            out.push('”');
            rest = after;
        } else {
            let character = rest.chars().next().unwrap_or_default();
            out.push(character);
            rest = &rest[character.len_utf8()..];
        }
    }
    out
}

fn is_indented(line: &str) -> bool {
    line.starts_with([' ', '\t'])
}

fn leading_space(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The lines without the space and tabs that they all start with, blank
/// lines empty, and without leading and trailing blank lines
fn unindent(lines: &[String]) -> Vec<String> {
    let is_blank = |line: &String| line.is_empty();
    let start = lines.iter().position(|line| !is_blank(line));
    let Some(start) = start else {
        return Vec::new();
    };
    let end = lines
        .iter()
        .rposition(|line| !is_blank(line))
        .unwrap_or(start)
        + 1;
    let lines = &lines[start..end];

    let mut prefix = leading_space(&lines[0]).to_owned();
    for line in &lines[1..] {
        if !line.is_empty() {
            let common = prefix
                .bytes()
                .zip(leading_space(line).bytes())
                .take_while(|(a, b)| a == b)
                .count();
            prefix.truncate(common);
        }
    }

    let mut out: Vec<String> = lines
        .iter()
        .map(|line| {
            let line = line.strip_prefix(prefix.as_str()).unwrap_or(line);
            if line.trim().is_empty() {
                String::new()
            } else {
                line.to_owned()
            }
        })
        .collect();
    while out.first().is_some_and(String::is_empty) {
        out.remove(0);
    }
    while out.last().is_some_and(String::is_empty) {
        out.pop();
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpanKind {
    Code,
    Heading,
    List,
    OldHeading,
    Paragraph,
}

/// The blocks of unindented lines, as `go/doc/comment`'s `Parse` finds them
fn parse_blocks(lines: &[String]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut previous_end = 0;
    for (start, end, kind) in parse_spans(lines) {
        let span = &lines[start..end];
        blocks.push(match kind {
            SpanKind::List => Block::List(parse_list(span, previous_end < start)),
            SpanKind::Code => Block::Code(unindent(span)),
            SpanKind::OldHeading => Block::Heading(span[0].trim().to_owned()),
            SpanKind::Heading => Block::Heading(span[0][1..].trim().to_owned()),
            SpanKind::Paragraph => match parse_links(span) {
                Some(definitions) => Block::Links(definitions),
                None => Block::Paragraph(span.to_vec()),
            },
        });
        previous_end = end;
    }
    blocks
}

/// The spans of lines of each kind, as `go/doc/comment`'s `parseSpans`
/// finds them, with its heuristics for unindented lists and code
fn parse_spans(lines: &[String]) -> Vec<(usize, usize, SpanKind)> {
    let mut spans = Vec::new();
    let mut index = 0;
    let mut force_indent = 0;

    'spans: loop {
        while index < lines.len() && lines[index].is_empty() {
            index += 1;
        }
        if index >= lines.len() {
            break;
        }

        let start = index;
        let mut end;
        let kind = if index < force_indent || is_indented(&lines[index]) {
            // Ends before the next unindented line, but for the items of an
            // unindented list up to the first blank line
            let mut unindented_list = is_list(&lines[index]) && index < force_indent;
            index += 1;
            while index < lines.len()
                && (lines[index].is_empty()
                    || index < force_indent
                    || is_indented(&lines[index])
                    || (unindented_list && is_list(&lines[index])))
            {
                if lines[index].is_empty() {
                    unindented_list = false;
                }
                index += 1;
            }

            end = index;
            while end > start && lines[end - 1].is_empty() {
                end -= 1;
            }
            // An unindented closing brace ends a code block that was meant
            // to be indented
            if end < lines.len() && lines[end].starts_with('}') {
                end += 1;
            }

            if is_list(&lines[start]) {
                SpanKind::List
            } else {
                SpanKind::Code
            }
        } else {
            index += 1;
            while index < lines.len() && !lines[index].is_empty() && !is_indented(&lines[index]) {
                index += 1;
            }
            end = index;

            // Unindented lines followed by indented ones, without a blank
            // line, may be the start of a list or code that wasn't indented
            if index < lines.len() && !lines[index].is_empty() && !is_list(&lines[index]) {
                if is_list(&lines[index - 1]) {
                    force_indent = end;
                    end -= 1;
                    while end > start && is_list(&lines[end - 1]) {
                        end -= 1;
                    }
                } else if lines[index - 1].ends_with('{') || lines[index - 1].ends_with('\\') {
                    force_indent = end;
                    end -= 1;
                }

                if start == end && force_indent > start {
                    index = start;
                    continue 'spans;
                }
            }

            if end - start == 1 && is_heading(&lines[start]) {
                SpanKind::Heading
            } else if end - start == 1 && is_old_heading(lines, start) {
                SpanKind::OldHeading
            } else {
                SpanKind::Paragraph
            }
        };

        spans.push((start, end, kind));
        index = end;
    }

    spans
}

/// Whether a line is a heading of the form `# Text`
fn is_heading(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.len() >= 2
        && bytes[0] == b'#'
        && (bytes[1] == b' ' || bytes[1] == b'\t')
        && line.trim() != "#"
}

/// Whether line `index` is an old-style heading: a line alone between blank
/// lines, before a paragraph, that starts with a capital letter and ends with
/// a letter or digit, with no punctuation but parentheses and commas, a `'`
/// only in `'s`, and a `.` only before other than a space
fn is_old_heading(lines: &[String], index: usize) -> bool {
    if index == 0
        || !lines[index - 1].is_empty()
        || index + 2 >= lines.len()
        || !lines[index + 1].is_empty()
        || !leading_space(&lines[index + 2]).is_empty()
    {
        return false;
    }

    let line = lines[index].trim();
    let Some(first) = line.chars().next() else {
        return false;
    };
    if !first.is_alphabetic() || !first.is_uppercase() {
        return false;
    }
    let last = line.chars().next_back().unwrap_or(first);
    if !last.is_alphabetic() && !last.is_numeric() {
        return false;
    }
    if line.contains(|character| ";:!?+*/=[]{}_^°&§~%#@<\">\\".contains(character)) {
        return false;
    }

    for (position, _) in line.match_indices('\'') {
        let after = &line[position + 1..];
        if after != "s" && !after.starts_with("s ") {
            return false;
        }
    }
    for (position, _) in line.match_indices('.') {
        let after = &line[position + 1..];
        if after.is_empty() || after.starts_with(' ') {
            return false;
        }
    }

    true
}

/// The number of a list item's marker, or `None` for a bullet, and the rest
/// of the line, if the line starts with a marker after any indentation
fn list_marker(line: &str) -> Option<(Option<String>, &str)> {
    let line = line.trim();
    let first = line.chars().next()?;

    let (number, rest) = if matches!(first, '•' | '*' | '+' | '-') {
        (None, &line[first.len_utf8()..])
    } else if first.is_ascii_digit() {
        let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let after = &line[digits..];
        if !after.starts_with(['.', ')']) {
            return None;
        }
        (Some(line[..digits].to_owned()), &after[1..])
    } else {
        return None;
    };

    if !is_indented(rest) || rest.trim().is_empty() {
        return None;
    }
    Some((number, rest))
}

fn is_list(line: &str) -> bool {
    list_marker(line).is_some()
}

/// A list, as `go/doc/comment`'s `list` parses it: an item starts at a line
/// with a marker of the first item's kind, and its paragraphs are its lines
/// up to the next marker, split at blank lines
fn parse_list(lines: &[String], blank_before: bool) -> List {
    let numbered = list_marker(&lines[0]).is_some_and(|(number, _)| number.is_some());
    let mut list = List {
        blank_before,
        blank_between: false,
        items: Vec::new(),
    };
    let mut text: Vec<String> = Vec::new();

    let flush = |list: &mut List, text: &mut Vec<String>| {
        if let Some(item) = list.items.last_mut()
            && !text.is_empty()
        {
            item.1.push(std::mem::take(text));
        }
        text.clear();
    };

    for line in lines {
        let mut line = line.as_str();
        if let Some((number, rest)) = list_marker(line)
            && number.is_some() == numbered
        {
            flush(&mut list, &mut text);
            list.items.push((number, Vec::new()));
            line = rest;
        }
        let line = line.trim();
        if line.is_empty() {
            list.blank_between = true;
            flush(&mut list, &mut text);
            continue;
        }
        text.push(line.to_owned());
    }
    flush(&mut list, &mut text);

    // An item of several paragraphs is printed with blank lines between
    // every item, as gofmt prints such a list
    if list
        .items
        .iter()
        .any(|(_, paragraphs)| paragraphs.len() != 1)
    {
        list.blank_between = true;
    }
    list
}

/// The link definitions of a paragraph whose every line is one, as
/// `[text]: url` with a scheme
fn parse_links(lines: &[String]) -> Option<Vec<(String, String)>> {
    lines
        .iter()
        .map(|line| {
            let rest = line.strip_prefix('[')?;
            let close = rest.find("]:")?;
            let after = &rest[close + 2..];
            if after.len() < 2 || !after.starts_with([' ', '\t']) {
                return None;
            }
            let url = after.trim();
            let scheme = &url[..url.find("://")?];
            let is_scheme = !scheme.is_empty()
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
            is_scheme.then(|| (rest[..close].to_owned(), url.to_owned()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Doc comments as the generator writes them, which gofmt leaves as they
    /// are: each expected comment is gofmt's output of the docs
    // A table of cases, each a few lines
    #[allow(clippy::too_many_lines)]
    #[test]
    fn test_go_doc_as_gofmt_prints_it() {
        let cases: [(&[&str], &[&str]); 8] = [
            // An old-style heading, a line alone between paragraphs
            (
                &["A heading test", "", "Header layout", "", "More text."],
                &[
                    "// A heading test",
                    "//",
                    "// # Header layout",
                    "//",
                    "// More text.",
                ],
            ),
            // Unindented list markers, which are text
            (
                &[
                    "Unindented list:",
                    "- item one",
                    "- item two",
                    "1. numbered",
                    "Text after.",
                ],
                &[
                    "// Unindented list:",
                    "// - item one",
                    "// - item two",
                    "// 1. numbered",
                    "// Text after.",
                ],
            ),
            // An indented list, and code
            (
                &[
                    "Indented:",
                    "  - item one",
                    "  - item two",
                    "    continued",
                    "After list.",
                    "   code line",
                    "     deeper",
                    "back to text.",
                ],
                &[
                    "// Indented:",
                    "//   - item one",
                    "//   - item two",
                    "//     continued",
                    "//",
                    "// After list.",
                    "//",
                    "//\tcode line",
                    "//\t  deeper",
                    "//",
                    "// back to text.",
                ],
            ),
            // Headings, quotes and code after a tab
            (
                &[
                    "# Explicit heading",
                    "text",
                    "",
                    "# Heading",
                    "",
                    "Text with ``quotes'' and ```fences``` and 'single'",
                    "\ttab code",
                ],
                &[
                    "// # Explicit heading",
                    "// text",
                    "//",
                    "// # Heading",
                    "//",
                    "// Text with “quotes” and ```fences``` and 'single'",
                    "//",
                    "//\ttab code",
                ],
            ),
            // Link definitions, which go last
            (
                &[
                    "Text [link] and `code` and [Name].",
                    "",
                    "[link]: https://example.com",
                    "[other]: https://example.org",
                    "",
                    "Last.",
                ],
                &[
                    "// Text [link] and `code` and [Name].",
                    "//",
                    "// Last.",
                    "//",
                    "// [link]: https://example.com",
                    "//",
                    "// [other]: https://example.org",
                ],
            ),
            // Lines that are all indented alike
            (
                &["    all indented", "    lines"],
                &["// all indented", "// lines"],
            ),
            // A list of paragraphs, and code after a list, which gofmt reads as
            // the list's
            (
                &[
                    "A list with paragraphs:",
                    "",
                    "  - first",
                    "",
                    "    second paragraph",
                    "  - next",
                    "",
                    "1) one",
                    "   2) two",
                    "",
                    "End {",
                    "    code",
                    "}",
                ],
                &[
                    "// A list with paragraphs:",
                    "//",
                    "//   - first",
                    "//",
                    "//     second paragraph",
                    "//",
                    "//   - next",
                    "//",
                    "// 1) one",
                    "//",
                    "//  2. two",
                    "//",
                    "//     End {",
                    "//     code",
                    "//     }",
                ],
            ),
            // Code that wasn't indented: a function, and a line continued
            (
                &[
                    "Ends with a func:",
                    "func main() {",
                    "\tfmt.Println(\"hi\")",
                    "}",
                    "And a backslash \\",
                    "    continued",
                ],
                &[
                    "// Ends with a func:",
                    "//",
                    "//\tfunc main() {",
                    "//\t\tfmt.Println(\"hi\")",
                    "//\t}",
                    "//",
                    "//\tAnd a backslash \\",
                    "//\t    continued",
                ],
            ),
        ];

        for (docs, expected) in cases {
            let docs: Vec<String> = docs.iter().map(|&line| line.to_owned()).collect();
            assert_eq!(go_doc(&docs), expected, "{docs:?}");
        }
    }

    #[test]
    fn test_package_names() {
        let cases = [
            ("shapes", "shapes"),
            ("all_types", "alltypes"),
            ("My-Schema", "myschema"),
            ("2d", "schema2d"),
            ("", "schema"),
            ("type", "type_"),
            ("main", "main_"),
            ("Main", "main_"),
            ("events_windows", "eventswindows"),
            ("shapes_test", "shapestest"),
            ("_hidden", "hidden"),
        ];

        for (stem, package) in cases {
            assert_eq!(package_name(stem), package, "{stem}");
        }
    }
}

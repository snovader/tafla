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
//! In a message without a header, several required strings can follow the
//! fixed fields at any offset width. The writer counts their bytes together
//! and writes them in a loop.
//! A nested table of only such fields and then arrays of numbers, whose
//! padding the schema fixes, is reserved whole too, and each array written
//! where the one before it ends.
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

use super::fixed::{ArrayTail, FixedPrefix, FixedSizes, TailArray};
use super::prose::{indefinite_article, length_error};
use super::writer::CodeWriter;
use super::{GeneratedFile, Options};
use crate::model::{
    Added, Definition, Enum, Field, FieldType, ItemBounds, Kind, Layout, OffsetType, Presence,
    Scalar, ScalarValue, Schema, strongly_connected_components,
};
use crate::naming::pascal_case;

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
/// fields, the readers' `Fields()`, which reads a table whole, and the
/// methods whose signatures `go vet` checks, which a getter
/// that takes no arguments and returns an error too would fail. They're Go's
/// names, which a field's exported name is compared with, since several
/// fields' names can export as one: `marshal_j_s_o_n` as `MarshalJSON`.
const MEMBERS: [&str; 23] = [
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
            Kind::Table(_) => generator.table(&mut writer, definition),
            Kind::Struct(_) => generator.structure(&mut writer, definition),
        }
        if !definition.is_struct() {
            if generator.readable_whole[index] {
                generator.fields_reader(&mut writer, index);
            }
            generator.fields_struct(&mut writer, index);
        }

        if schema.is_item(index) {
            if definition.is_struct() {
                struct_array_view(&mut writer, definition, lies_in_place(schema, index));
            } else {
                vector_view(&mut writer, definition, schema.item_bounds(index));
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

impl FastReads {
    /// A table that needs the outer reader or its position can share
    /// those only when the offset types and bounds agree. Inlined
    /// scalars and structs read from the table's own slice.
    ///
    /// A table of another offset type that reads a string, an array or a
    /// vector is left to its own `Fields()`, which is its own fast path, in
    /// its own layout and bounds: one call for the table, not one for each
    /// field. Reading it inline would take a second reader and base in each
    /// scope that holds one, for that call alone.
    fn inline(self, same_offsets: bool) -> bool {
        self.fields <= MAX_FAST_INLINE && (same_offsets || !self.position)
    }
}

/// The longest that the generated code lays out a table's fields, so that
/// their positions are constants that an `int` holds on 32-bit hosts too.
/// Longer ones, which no table that fits in memory there holds, it writes
/// with the runtime's sizer and writer.
const MAX_LAID_OUT: usize = i32::MAX as usize;

/// The fields of a message or table that the generated code lays out itself,
/// rather than the runtime's sizer and writer: its first fields of fixed size,
/// when there are at least two, which they take together, or a message's
/// fields when only its trailing strings have variable size
struct Plan {
    /// The fields that the generated code lays out, at their positions, or
    /// `None` when it lays out none
    prefix: Option<FixedPrefix>,
    /// For a message written whole, its byte length including the counts
    /// of any trailing strings, but excluding their contents
    whole_length: Option<usize>,
}

impl Plan {
    /// How many of the first fields the generated code lays out
    fn fixed(&self) -> usize {
        self.prefix
            .as_ref()
            .map_or(0, |prefix| prefix.positions().len())
    }
}

/// The fixed part of a message that `AppendTable` can reserve in one call.
/// The shared layout already handles a single trailing string at any width.
/// Several strings are laid out in a loop, at the width of any offset type,
/// in a message without a header. One with a header keeps the sizer's calls.
fn whole_length(definition: &Definition, prefix: &FixedPrefix) -> Option<usize> {
    let Kind::Message(layout) = definition.kind else {
        return None;
    };
    if let Some(length) = prefix.whole(MAX_LAID_OUT) {
        return Some(length);
    }

    // Bound the local slice to 512 bytes of string headers on 64-bit hosts.
    let strings = &definition.fields[prefix.positions().len()..];
    if layout.header_slots() != 0
        || !(2..=32).contains(&strings.len())
        || strings
            .iter()
            .any(|field| field.optional || field.field_type != FieldType::String)
    {
        return None;
    }

    let counts = prefix.width() * strings.len();
    prefix
        .fits(MAX_LAID_OUT - counts)
        .then(|| prefix.end() + counts)
}

/// The locals of the generated code that writes a table's fields, which the
/// first field that needs each declares: a bool's byte, the bytes of an
/// array of structs and a vector's position
#[derive(Default)]
struct Locals {
    /// The width of each end in a fixed-size vector
    width: usize,
    boolean: bool,
    structs: bool,
    vector: bool,
}

/// A failed read on the fast path goes to the one call of `checkedFields()`.
const GOTO_CHECKED: &str = "goto checked";

/// The nested tables, locals and values that the fast path of `Fields()`
/// has named, and the locals that it has declared in the current scope
#[derive(Default)]
struct Fast {
    /// Width of the counts and ends read through the shared reader
    width: usize,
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

impl Fast {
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
        Generator {
            schema,
            fixed: FixedSizes::new(schema, MAX_LAID_OUT),
            readable_whole,
            fast: fast_reads(schema),
        }
    }

    /// The fields of a message or table that the generated code lays out
    /// itself, which fit in its offset type
    fn plan(&self, definition: &Definition) -> Plan {
        let Some(prefix) = self.fixed.prefix(self.schema, definition) else {
            return Plan {
                prefix: None,
                whole_length: None,
            };
        };

        let whole_length = whole_length(definition, &prefix);
        // Fewer than two fields together save no call
        let laid_out =
            whole_length.is_some() || (prefix.fits(MAX_LAID_OUT) && prefix.positions().len() >= 2);
        Plan {
            prefix: laid_out.then_some(prefix),
            whole_length,
        }
    }

    /// The fields of the nested table at `index` that its `write()` reserves
    /// whole: any fields of fixed size, and then only arrays of numbers. The
    /// lines that write them spell out its offsets and counts at the width of
    /// its own offset type, whichever its parent's is, since the bytes that
    /// the parent's writer reserves for it hold nothing of the parent's.
    ///
    /// A table that's longer than its offset type addresses while its arrays
    /// are empty keeps the writer's calls: its sizer fails for every value,
    /// and the positions of its first array aren't constants of its offsets'
    /// type, which Go wouldn't compile.
    fn array_tail(&self, index: usize) -> Option<ArrayTail> {
        let definition = self.schema.definition(index);
        let limit = usize::try_from(definition.offset_type().max_value()).unwrap_or(usize::MAX);

        self.fixed
            .array_tail(self.schema, definition, MAX_LAID_OUT.min(limit))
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
        // offset wider than a byte with binary too
        let fast_scalars: Vec<Scalar> = (0..definitions.len())
            .filter(|&index| self.readable_whole[index])
            .flat_map(|index| &definitions[index].fields)
            .filter_map(|field| match field.field_type {
                FieldType::Scalar(scalar) => Some(scalar),
                _ => None,
            })
            .collect();
        let wide_fast = (0..definitions.len()).any(|index| {
            self.readable_whole[index] && definitions[index].offset_type() != OffsetType::Uint8
        });
        let scalars = || {
            struct_scalars
                .iter()
                .chain(&laid_out_scalars)
                .chain(&fast_scalars)
        };
        let writes_ends = || {
            definitions
                .iter()
                .filter(|definition| {
                    !definition.is_struct() && definition.offset_type() != OffsetType::Uint8
                })
                .flat_map(|d| &d.fields)
                .any(|field| self.short_vector_size(field.field_type).is_some())
        };

        let mut standard = Vec::new();
        if wide_offsets || wide_fast || scalars().any(|scalar| scalar.size() > 1) || writes_ends() {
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

            // The fields that are laid out, and how many of their offsets
            // `put_offsets()` writes, which it may assign as a literal
            let (fields, width, offsets) = if self.fixed.table(index).is_some() {
                let fields = definition.fields.as_slice();
                (fields, definition.offset_type().size(), fields.len())
            } else if let Some(tail) = self.array_tail(index) {
                // The arrays too, whose offsets and counts are written one by
                // one, after the prefix's, and whose elements the runtime
                // writes
                let prefix = tail.prefix();
                let offsets = prefix.positions().len();
                (definition.fields.as_slice(), prefix.width(), offsets)
            } else {
                let plan = self.plan(definition);
                // The writer also puts each trailing string's offset and count
                let count = if plan.whole_length.is_some() {
                    definition.fields.len()
                } else {
                    plan.fixed()
                };
                let width = plan.prefix.as_ref().map_or(0, FixedPrefix::width);
                (&definition.fields[..count], width, count)
            };

            wide_offsets |=
                !fields.is_empty() && width > 1 && !uses_offset_literal(definition, offsets);
            scalars.extend(fields.iter().filter_map(|field| match field.field_type {
                FieldType::Scalar(scalar) => Some(scalar),
                _ => None,
            }));
        }

        (scalars, wide_offsets)
    }

    /// Reserve the whole vector when its tables are small. Beyond 32
    /// bytes, carrying both slices across calls to put can cost more than
    /// advancing the writer for each table.
    fn short_vector_size(&self, field_type: FieldType) -> Option<usize> {
        let FieldType::Vector(index) = field_type else {
            return None;
        };
        self.fixed.table(index).filter(|&size| size <= 32)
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

        self.getters(writer, definition);
    }

    fn table(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &definition.name;

        writer.blank();
        writer.lines(&go_doc(&definition.docs));
        writer.open(format!("type {name} struct {{"));
        writer.line("bytes    []byte");
        writer.line("position int");
        writer.close("}");

        self.getters(writer, definition);
    }

    /// The getter of each field of a message or nested table
    fn getters(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &definition.name;

        for (index, field) in definition.fields.iter().enumerate() {
            // A field that may be missing is read after the checks that find
            // it in the table, and every other as before, without them
            if field.may_be_missing() {
                self.missing_getter(writer, definition, index);
                continue;
            }

            let getter = exported(&field.name);
            let value_type = self.value_type(field);

            writer.blank();
            writer.lines(&go_doc(&getter_docs(&getter, field, None)));
            writer.open(format!(
                "func ({READER} {name}) {getter}() ({value_type}, error) {{"
            ));
            let offset = field_offset(definition, index);
            if reads_with_reader(field.field_type) {
                writer.line(reader_line(definition));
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
    fn missing_getter(&self, writer: &mut CodeWriter, definition: &Definition, index: usize) {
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
        let reader = reads_with_reader(field.field_type);
        let checks = definition.presence(index);
        missing_checks(writer, checks, index, definition, reader, &missing, &failed);
        if checks.checks_offset {
            writer.open(format!("if position == {} {{", absent_position(definition)));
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
            presence_method(writer, definition, index);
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
    /// into the struct of fields that writes it, on its fast path, in one
    /// function, and its `checkedFields()`, which reads them through its
    /// getters where a read on the fast path fails, for the getters' error
    fn fields_reader(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let fields_type = format!("{name}Fields");
        let zero = format!("{fields_type}{{}}");

        writer.blank();
        writer.lines(&prose(&fields_docs(definition)));
        writer.open(format!(
            "func ({READER} {name}) Fields() ({fields_type}, error) {{"
        ));
        // A block lets every failed read jump to the same return without
        // jumping over the declaration of a local that's still in scope.
        // Otherwise Go emits the call and the copy of the result at each check.
        writer.open("{");
        self.fast_fields(writer, index);
        writer.close("}");
        writer.dedent();
        writer.line("checked:");
        writer.indent();
        writer.line(format!("return {READER}.checkedFields()"));
        writer.close("}");

        checked_fields(writer, name, self.fast[index].reader);
        writer.line(format!("var fields {fields_type}"));
        writer.line("var err error");
        let fail = return_error(&zero);
        for (index, field) in definition.fields.iter().enumerate() {
            writer.blank();
            self.checked_field(writer, index, field, &fail);
        }
        writer.blank();
        writer.line("return fields, nil");
        writer.close("}");
    }

    /// The lines of `checkedFields()` that read a field
    /// through its getter into its member, returning the getter's error, as
    /// `fail` does, where it fails. `index` tells apart the locals of the
    /// fields of one function.
    fn checked_field(&self, writer: &mut CodeWriter, index: usize, field: &Field, fail: &str) {
        let name = exported(&field.name);
        let member = format!("fields.{name}");
        let getter = format!("{READER}.{name}()");
        let local = format!("value{index}");

        match field.field_type {
            FieldType::Scalar(_)
            | FieldType::String
            | FieldType::Struct(_)
            | FieldType::Array(Scalar::Uint8) => assign_or(writer, &member, &getter, fail),
            FieldType::StringVector => {
                declare_or(writer, &local, &getter, fail);
                assign_or(writer, &member, &format!("{local}.Strings()"), fail);
            }
            FieldType::Array(Scalar::Bool) => {
                declare_or(writer, &local, &getter, fail);
                writer.line(format!("{member} = make([]bool, len({local}))"));
                writer.open(format!("for index, value := range {local} {{"));
                writer.line(format!("{member}[index] = value != 0"));
                writer.close("}");
            }
            FieldType::Array(_) | FieldType::StructArray(_) => {
                declare_or(writer, &local, &getter, fail);
                writer.line(format!("{member} = {local}.Slice()"));
            }
            FieldType::Table(_) => {
                declare_or(writer, &local, &getter, fail);
                // Not through its Fields(), whose fast path would read it
                // again, doubling the reads at each level of nesting
                assign_or(writer, &member, &format!("{local}.checkedFields()"), fail);
            }
            FieldType::Vector(table_index) => {
                let table = &self.schema.definition(table_index).name;
                declare_or(writer, &local, &getter, fail);
                writer.line(format!(
                    "{member} = make([]{table}Fields, 0, {local}.Len())"
                ));
                writer.open(format!("for table, err := range {local}.All() {{"));
                fail_on_error(writer, fail);
                declare_or(writer, "item", "table.Fields()", fail);
                writer.line(format!("{member} = append({member}, item)"));
                writer.close("}");
            }
        }
    }

    /// Reads a string, an array or a vector of strings at `position` through
    /// the reader into `member` on the fast path of `Fields()`. `index` tells
    /// apart the locals of the fields of one function.
    fn read_whole_field(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        field: &Field,
        member: &str,
        position: &str,
    ) {
        let get = |getter: &str| format!("reader.{getter}({position})");

        match field.field_type {
            FieldType::StringVector => {
                let local = format!("strings{index}");
                declare_or(writer, &local, &get("GetStringVector"), GOTO_CHECKED);
                assign_or(writer, member, &format!("{local}.Strings()"), GOTO_CHECKED);
            }
            FieldType::Array(Scalar::Uint8) => {
                assign_or(writer, member, &get("GetUint8Array"), GOTO_CHECKED);
            }
            // New bools, true where their bytes aren't 0
            FieldType::Array(Scalar::Bool) => {
                assign_or(writer, member, &get("GetBoolArray"), GOTO_CHECKED);
            }
            FieldType::Array(scalar) => {
                let local = format!("array{index}");
                declare_or(
                    writer,
                    &local,
                    &get(&format!("Get{}Array", method(scalar))),
                    GOTO_CHECKED,
                );
                writer.line(format!("{member} = {local}.Slice()"));
            }
            FieldType::String => assign_or(writer, member, &get("GetString"), GOTO_CHECKED),
            FieldType::StructArray(struct_index) => {
                let structure = self.schema.definition(struct_index);
                let size = structure.struct_layout().size;
                let local = format!("structs{index}");
                let getter = format!(
                    "reader.GetStructArray({}, {size})",
                    among_arguments(position)
                );
                declare_or(writer, &local, &getter, GOTO_CHECKED);
                writer.line(format!(
                    "{member} = {}Array{{bytes: {local}}}.Slice()",
                    structure.name
                ));
            }
            _ => unreachable!("the fast path reads the others itself"),
        }
    }

    /// The body of `Fields()` that reads on the fast path: it reads every
    /// offset and fixed-size value itself, after one comparison of each
    /// with the bytes past its table, and its nested tables, and the items
    /// of its vectors from their ends, inline, rather than through a
    /// call for each. Its other fields it reads through the reader. Where
    /// any read fails, it reads the table again through `checkedFields()`,
    /// for the error of the first field that fails. Each offset is compared
    /// with the bytes past its table rather than added to the table's
    /// position, so that no sum overflows an `int` on a 32-bit host, where
    /// a uint32 offset past the largest `int` reads as negative and fails.
    /// A table of uint8 or uint16 offsets reads them at their width.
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
        let definition = self.schema.definition(index);
        let offset_size = definition.offset_type().size();
        let slots = definition.fields.len() * offset_size;
        let mut fast = Fast {
            width: offset_size,
            ..Fast::default()
        };

        let layout = match definition.kind {
            Kind::Message(layout) => Some(layout),
            Kind::Table(_) | Kind::Struct(_) => None,
        };
        if self.fast[index].reader {
            writer.line(reader_line(definition));
        }

        writer.blank();
        let base = format!("{READER}.position");
        let place = if let Some(layout) = layout {
            // Its fields' offsets follow its header
            let header = layout.header_slots() * offset_size;
            writer.line(format!("table := {READER}.bytes"));
            writer.open(format!("if len(table) < {} {{", header + slots));
            writer.line(GOTO_CHECKED);
            writer.close("}");
            FastTable {
                table: "table",
                slots: header,
                base: "0",
                into: Into::Locals,
            }
        } else {
            writer.open(format!(
                "if {READER}.position < 0 || {READER}.position > len({READER}.bytes)-{slots} {{"
            ));
            writer.line(GOTO_CHECKED);
            writer.close("}");
            writer.line(format!("table := {READER}.bytes[{READER}.position:]"));
            FastTable {
                table: "table",
                slots: 0,
                base: &base,
                into: Into::Locals,
            }
        };
        let members = self.fast_table(writer, index, &place, &mut fast);

        writer.blank();
        fields_literal(
            writer,
            "return ",
            &format!("{}Fields", definition.name),
            &members,
            ", nil",
        );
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
        // The position of a field in the message, for the reader
        let in_message = if base == "0" {
            "position".to_owned()
        } else {
            format!("{base} + position")
        };

        let offset_type = definition.offset_type();
        let mut members = Vec::new();
        for (field_index, field) in definition.fields.iter().enumerate() {
            let name = exported(&field.name);
            let slot = slots + field_index * offset_type.size();
            let read = match offset_type {
                OffsetType::Uint8 => format!("int({table}[{slot}])"),
                OffsetType::Uint16 => {
                    format!("int(binary.LittleEndian.Uint16({}))", at(table, slot))
                }
                OffsetType::Uint32 => {
                    format!("int(binary.LittleEndian.Uint32({}))", at(table, slot))
                }
            };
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
                    let child = self.schema.definition(nested);
                    child.fields.len() * child.offset_type().size()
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
            writer.line(GOTO_CHECKED);
            writer.close("}");

            // A nested table read inline reads into its own members
            if let FieldType::Table(nested) = field.field_type
                && self.fast[nested]
                    .inline(self.schema.definition(nested).offset_type() == offset_type)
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
                assign_or(writer, &member, &read, GOTO_CHECKED);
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
                self.read_whole_field(writer, fast.locals, field, &member, in_message);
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
    /// from its start through the message's end or its own, depending
    /// on whether its offset type matches the parent's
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
        fast.locals += 1;
        let n = fast.locals;

        writer.line(format!("vector{n}, err := reader.GetVector({in_message})"));
        fast.declared_err = true;
        fail_on_error(writer, GOTO_CHECKED);
        writer.line(format!("items{n} := {table}[position:]"));
        let width = fast.width;
        let item_width = definition.offset_type().size();
        let same_offsets = item_width == width;
        let inline = self.fast[item].inline(same_offsets);
        let reads_with_reader = inline && self.fast[item].position;
        if reads_with_reader {
            writer.line(format!("itemsBase{n} := {in_message}"));
        }
        writer.line(format!(
            "{member} = make([]{}Fields, vector{n}.Len())",
            definition.name
        ));
        // After the count and the ends
        writer.line(format!("start{n} := {width} * (len({member}) + 1)"));
        writer.open(format!("for index{n} := range {member} {{"));
        let end = if width == 1 {
            format!("items{n}[index{n}+1]")
        } else {
            format!(
                "binary.LittleEndian.Uint{}(items{n}[{width}*index{n}+{width}:])",
                8 * width
            )
        };
        writer.line(format!("end := int({end})"));
        writer.open(format!("if end < start{n} || end > len(items{n}) {{"));
        writer.line(GOTO_CHECKED);
        writer.close("}");

        fast.tables += 1;
        let item_table = format!("table{}", fast.tables);
        let bound = if same_offsets { "" } else { "end:end" };
        writer.line(format!("{item_table} := items{n}[start{n}:{bound}]"));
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
                GOTO_CHECKED,
            );
            writer.close("}");
            return;
        }
        writer.line(format!("item{n} := &{member}[index{n}]"));

        let slots = definition.fields.len() * item_width;
        if slots > 0 {
            writer.open(format!("if len({item_table}) < {slots} {{"));
            writer.line(GOTO_CHECKED);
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
            Kind::Table(_) => match self.fixed.table(index) {
                Some(size) => self.put_table(writer, definition, size),
                None => self.size_and_write(writer, index),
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
                "[*tafla.BuildError] if it's {}.",
                length_error(definition, &self.fixed, layout.offset_type.name())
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
        if let (Some(length), Some(prefix)) = (plan.whole_length, &plan.prefix) {
            self.append_whole(writer, definition, prefix, length);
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

    /// Reserve the whole message once, then write the fixed fields and
    /// any strings after them. One string needs neither a slice nor a loop.
    fn append_whole(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        prefix: &FixedPrefix,
        length: usize,
    ) {
        let name = &definition.name;
        let fields = definition.fields.len();
        let fixed = prefix.positions().len();
        let strings = &definition.fields[fixed..];
        let length = match strings {
            [] => length.to_string(),
            [field] => format!("{length}+uint64(len({FIELDS}.{}))", exported(&field.name)),
            _ => {
                writer.open("values := []string{");
                for field in strings {
                    writer.line(format!("{FIELDS}.{},", exported(&field.name)));
                }
                writer.close("}");

                // Saturate at TableSizer's `past` so that even a sum too
                // large for uint64 gives the same TooLong error.
                writer.line(format!("length := uint64({length})"));
                writer.open("for _, value := range values {");
                writer.line("length = min(length+uint64(len(value)), 1<<62)");
                writer.close("}");
                writer.blank();
                "length".to_owned()
            }
        };

        let table = if fields == 0 { "_" } else { "table" };
        writer.line(format!(
            "bytes, {table}, err := tafla.AppendTable(bytes, {fields}, {name}{{}}.layout(), {length})"
        ));
        return_on_error(writer, "nil");

        if fields > 0 {
            writer.blank();
            if strings.len() <= 1 {
                self.put_fixed(writer, "table", definition, prefix, strings.first());
            } else {
                if fixed > 0 {
                    self.put_fixed(writer, "table", definition, prefix, None);
                }
                put_strings(writer, prefix);
            }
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
        let prefix = self
            .fixed
            .prefix(self.schema, definition)
            .expect("a table written whole has positions within its size");
        if fields > 0 {
            self.put_fixed(writer, "bytes", definition, &prefix, None);
        }
        writer.close("}");
    }

    /// The lines that write the offsets and values of the fields of `prefix`
    /// into `bytes`, which hold the table from its start, and then those of
    /// `string`, the string after them, when it's given
    fn put_fixed(
        &self,
        writer: &mut CodeWriter,
        bytes: &str,
        definition: &Definition,
        prefix: &FixedPrefix,
        string: Option<&Field>,
    ) {
        let end = prefix.end();
        let width = prefix.width();

        // The last byte before the string's bounds every access, so that the
        // compiler checks it alone
        let last = if string.is_some() { end + width } else { end };
        writer.line(format!("_ = {bytes}[{}]", last - 1));

        put_offsets(writer, bytes, definition, prefix);
        if string.is_some() {
            put_slot(
                writer,
                bytes,
                width,
                prefix.slot(prefix.positions().len()),
                &end.to_string(),
            );
        }

        self.put_values(writer, bytes, definition, prefix);
        if let Some(field) = string {
            let member = format!("{FIELDS}.{}", exported(&field.name));
            let count = format!("uint{}(len({member}))", 8 * width);
            put_slot(writer, bytes, width, end, &count);
            writer.line(format!("copy({bytes}[{}:], {member})", end + width));
        }
    }

    /// The lines that write the values of the fields of `prefix` into `bytes`,
    /// which hold the table from its start
    fn put_values(
        &self,
        writer: &mut CodeWriter,
        bytes: &str,
        definition: &Definition,
        prefix: &FixedPrefix,
    ) {
        for (field, &position) in definition.fields.iter().zip(prefix.positions()) {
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
    }

    /// The methods with which a nested table's parent sizes and writes it
    fn size_and_write(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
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
        // A table of another offset type than its parent's is started with
        // it, in the sizer, which then checks the table's length against it,
        // and in the writer
        let start = if self.schema.changes_offsets(index) {
            let offsets = definition.offset_type();
            format!("StartTableWithOffsetType({fields}, tafla.{offsets:?})")
        } else {
            format!("StartTable({fields})")
        };
        writer.open(format!(
            "func ({FIELDS} *{name}Fields) size(sizer *tafla.TableSizer) {{"
        ));
        let tail = self.array_tail(index);
        if let Some(tail) = &tail {
            if self.schema.changes_offsets(index) {
                // Started and ended for the sizer's check of the table's
                // length against its own offset type alone. The start counts
                // the table's offsets, at their width.
                writer.line(format!("parent := sizer.{start}"));
                size_arrays(writer, definition, tail, tail.prefix().slot(fields));
                writer.line("sizer.EndTable(parent)");
            } else {
                size_arrays(writer, definition, tail, 0);
            }
        } else {
            writer.line(format!("parent := sizer.{start}"));
            self.sizes(writer, definition, "sizer");
            writer.line("sizer.EndTable(parent)");
        }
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
        if let Some(tail) = &tail {
            self.write_arrays(writer, definition, tail);
        } else {
            writer.line(format!("parent := writer.{start}"));
            self.writes(writer, definition, "writer");
            writer.line("writer.EndTable(parent)");
        }
        writer.close("}");
    }

    /// The lines that write a nested table of fixed fields and then arrays
    /// into bytes that its parent's writer reserves in one call, of the length
    /// that `size_arrays()` added. The first array lies at a position that the
    /// schema fixes, and each other where the one before it ends.
    fn write_arrays(&self, writer: &mut CodeWriter, definition: &Definition, tail: &ArrayTail) {
        let prefix = tail.prefix();
        let elements = |array: &TailArray| {
            let count = format!("len({})", array_member(definition, array));
            match array.size() {
                1 => count,
                size => format!("{size}*{count}"),
            }
        };

        // The sizer checked the sum of the same terms, so it fits in an int
        let length = tail
            .arrays()
            .iter()
            .fold(tail.length().to_string(), |length, array| {
                format!("{length} + {}", elements(array))
            });
        writer.line(format!("bytes := writer.ReserveTableBytes({length})"));
        // The bytes hold at least the table of empty arrays, so that the
        // compiler checks every constant position at once
        writer.line(format!("_ = bytes[{}]", tail.length() - 1));
        put_offsets(writer, "bytes", definition, prefix);
        self.put_values(writer, "bytes", definition, prefix);

        // The table's offsets and counts are of its own offset type. The
        // sizer checked the table's length against it, so each position and
        // count fits in it.
        let width = prefix.width();
        let unsigned = format!("uint{}", 8 * width);
        let last = tail.arrays().len() - 1;
        for (index, array) in tail.arrays().iter().enumerate() {
            let member = array_member(definition, array);
            let count = format!("{unsigned}(len({member}))");
            let slot = prefix.slot(array.field());
            writer.blank();

            if index == 0 {
                let position = prefix.end() + array.padding();
                if array.padding() > 0 {
                    writer.line(format!("clear(bytes[{}:{position}])", prefix.end()));
                }
                put_slot(writer, "bytes", width, slot, &position.to_string());
                put_slot(writer, "bytes", width, position, &count);

                let start = position + width;
                writer.line(format!("tafla.PutElements(bytes[{start}:], {member})"));
                if index < last {
                    writer.line(format!("position := {start} + {}", elements(array)));
                }
                continue;
            }

            if array.padding() > 0 {
                let padding = array.padding();
                writer.line(format!("clear(bytes[position : position+{padding}])"));
                writer.line(format!("position += {padding}"));
            }
            put_slot(
                writer,
                "bytes",
                width,
                slot,
                &format!("{unsigned}(position)"),
            );
            put_slot_at(writer, "bytes", width, "position", &count);
            writer.line(format!(
                "tafla.PutElements(bytes[position+{width}:], {member})"
            ));
            if index < last {
                writer.line(format!("position += {width} + {}", elements(array)));
            }
        }
    }

    /// The calls that add a table's fields to its sizer, in order, with
    /// `sizer`, the expression of the sizer that nested tables take
    fn sizes(&self, writer: &mut CodeWriter, definition: &Definition, sizer: &str) {
        let plan = self.plan(definition);
        if let Some(prefix) = plan.prefix.as_ref().filter(|_| plan.fixed() > 0) {
            writer.line(format!(
                "sizer.AddFields({}, {})",
                prefix.positions().len(),
                prefix.bytes()
            ));
        }

        for field in &definition.fields[plan.fixed()..] {
            let value = format!("{FIELDS}.{}", exported(&field.name));
            if !field.optional {
                self.size(writer, field, &value, sizer);
                continue;
            }

            // An absent field takes no bytes but its offset, which the
            // table's offsets count
            let local = if self.sized_by_value(field.field_type) {
                "value"
            } else {
                "_"
            };
            writer.open(format!("if {local}, ok := {value}.Get(); ok {{"));
            self.size(writer, field, "value", sizer);
            writer.close("}");
        }
    }

    /// The calls that add a field to its table's sizer
    fn size(&self, writer: &mut CodeWriter, field: &Field, value: &str, sizer: &str) {
        match field.field_type {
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
                    if let Some(alignment) = self.schema.item_alignment(field) {
                        writer.line(format!("sizer.AddTable({})", alignment_constant(alignment)));
                    }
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
        let mut locals = Locals {
            width: definition.offset_type().size(),
            ..Locals::default()
        };

        let plan = self.plan(definition);
        if let Some(prefix) = plan.prefix.as_ref().filter(|_| plan.fixed() > 0) {
            writer.line(format!("fixed := writer.ReserveFields({})", prefix.bytes()));
            self.put_fixed(writer, "fixed", definition, prefix, None);
        }

        for (index, field) in definition.fields.iter().enumerate().skip(plan.fixed()) {
            let value = format!("{FIELDS}.{}", exported(&field.name));
            if !field.optional {
                self.write(writer, index, field, &value, table_writer, &mut locals);
                continue;
            }

            // In a block of its own, whose locals are its own
            writer.open(format!("if value, ok := {value}.Get(); ok {{"));
            let mut block = Locals {
                width: definition.offset_type().size(),
                ..Locals::default()
            };
            self.write(writer, index, field, "value", table_writer, &mut block);
            writer.close("} else {");
            writer.indent();
            writer.line(format!("writer.SetAbsent({index})"));
            writer.close("}");
        }
    }

    /// The lines that write field `index`, an array of the structs at
    /// `struct_index`, into the bytes that the writer reserves for them,
    /// without collecting them first
    fn write_struct_array(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        struct_index: usize,
        value: &str,
        locals: &mut Locals,
    ) {
        let layout = self.schema.definition(struct_index).struct_layout();
        let assign = if locals.structs { "=" } else { ":=" };
        locals.structs = true;
        writer.line(format!(
            "structs {assign} writer.ReserveStructArray({index}, len({value}), {}, {})",
            layout.size,
            alignment_constant(layout.alignment)
        ));
        // Structs that lie in memory as their bytes do are copied at
        // once, where the host is little-endian
        let copied = lies_in_place(self.schema, struct_index);
        if copied {
            writer.open(format!("if !tafla.CopyStructs(structs, {value}) {{"));
        }
        writer.open(format!("for item := range {value} {{"));
        writer.line(format!("{value}[item].put(structs[item*{}:])", layout.size));
        writer.close("}");
        if copied {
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
            FieldType::StructArray(struct_index) => {
                self.write_struct_array(writer, index, struct_index, value, locals);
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
                if let Some(size) = self.short_vector_size(field.field_type) {
                    Self::write_fixed_vector(writer, index, value, size, locals.width);
                    return;
                }
                let assign = if locals.vector { "=" } else { ":=" };
                locals.vector = true;
                let alignment = self.schema.item_alignment(field).map(alignment_constant);
                if let Some(align) = &alignment {
                    writer.line(format!(
                        "vector {assign} writer.SetVectorAligned({index}, len({value}), {align})"
                    ));
                } else {
                    writer.line(format!(
                        "vector {assign} writer.SetVector({index}, len({value}))"
                    ));
                }
                writer.open(format!("for item := range {value} {{"));
                match self.fixed.table(item_index) {
                    Some(size) => writer.line(format!(
                        "{value}[item].put(writer.ReserveTableBytes({size}))"
                    )),
                    None => writer.line(format!("{value}[item].write({table_writer})")),
                }
                if let Some(align) = alignment {
                    writer.line(format!(
                        "writer.SetItemEndAligned(vector, item, len({value}), {align})"
                    ));
                } else {
                    writer.line("writer.SetItemEnd(vector, item)");
                }
                writer.close("}");
            }
        }
    }

    /// Writes each fixed table and its relative end. Giving both
    /// destinations their exact length and capacity avoids carrying two
    /// changing slice descriptors across a call to `put`.
    fn write_fixed_vector(
        writer: &mut CodeWriter,
        index: usize,
        value: &str,
        size: usize,
        width: usize,
    ) {
        writer.line(format!(
            "ends{index}, tables{index} := writer.ReserveFixedVector({index}, len({value}), {size})"
        ));
        writer.line(format!("first{index} := len(ends{index}) + {width}"));
        writer.open(format!("for item := range {value} {{"));
        writer.line(format!("start := item * {size}"));
        writer.line(format!("end := start + {size}"));
        writer.line(format!("{value}[item].put(tables{index}[start:end:end])"));
        if width == 1 {
            writer.line(format!("ends{index}[item] = byte(first{index} + end)"));
        } else {
            let bits = width * 8;
            writer.line(format!("slot := item * {width}"));
            writer.line(format!(
                "binary.LittleEndian.PutUint{bits}(ends{index}[slot:slot+{width}:slot+{width}], uint{bits}(first{index}+end))"
            ));
        }
        writer.close("}");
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
/// fields through its getters
fn checked_fields(writer: &mut CodeWriter, name: &str, uses_reader: bool) {
    writer.blank();
    writer.lines(&prose(&[format!(
        "checkedFields reads every field of {} as its getters read them, for \
         the error of the first field that fails, where Fields' own reads \
         fail. It isn't inlined, which keeps it out of Fields' code.",
        article(name)
    )]));
    writer.line("//");
    writer.line("//go:noinline");

    // After a call to TableReader, passing a pointer keeps Go from
    // reloading the receiver at each jump to the shared return. A reader
    // of fixed fields can keep the receiver in registers throughout.
    let pointer = if uses_reader { "*" } else { "" };
    writer.open(format!(
        "func ({READER} {pointer}{name}) checkedFields() ({name}Fields, error) {{"
    ));
}

/// The position of a field and its error, which the runtime's function for
/// the table's offset type reads, from the table's own start or the
/// message's header. Each inlines, where `TableReader`'s `FieldOffset()` and
/// `RootOffset()`, which read every offset type, are calls.
fn field_offset(definition: &Definition, index: usize) -> String {
    let offsets = definition.offset_type();
    let width = offsets.size();
    match definition.kind {
        Kind::Table(_) => {
            let slot = if index == 0 {
                format!("{READER}.position")
            } else {
                format!("{READER}.position+{}", index * width)
            };
            format!("tafla.{offsets:?}FieldOffset({READER}.bytes, {READER}.position, {slot})")
        }
        Kind::Message(layout) => {
            let slot = (layout.header_slots() + index) * width;
            format!("tafla.{offsets:?}FieldOffset({READER}.bytes, 0, {slot})")
        }
        Kind::Struct(_) => unreachable!("structs have no offsets"),
    }
}

/// Whether reading a field takes a reader, for its value, which every field
/// has but a nested table. Its offset is read without one.
fn reads_with_reader(field_type: FieldType) -> bool {
    !matches!(field_type, FieldType::Table(_))
}

/// The line that creates the reader that a message's or nested table's
/// fields are read with, in its layout, a constant, rather than one that the
/// reader holds, so that its reads compile for that layout's offset type
/// where they're inlined
fn reader_line(definition: &Definition) -> String {
    let layout = if definition.is_table() {
        layout_expression(Layout::nested(definition.offset_type()), &definition.name)
    } else {
        format!("{READER}.layout()")
    };
    format!("reader := tafla.NewTableReader({READER}.bytes, {layout})")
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
                    let same_offsets = schema.definition(index).offset_type()
                        == schema.definition(nested).offset_type();
                    let nested = reads(schema, nested, memo);
                    if nested.inline(same_offsets) {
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
    let components = strongly_connected_components(&schema.definitions, Definition::held_tables);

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
/// do, on every platform, so that an array of it can be read in place, and
/// written as a copy of its memory, which then holds no padding. Go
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
fn presence_method(writer: &mut CodeWriter, definition: &Definition, index: usize) {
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
        // Only the field's offset is read, which takes no reader
        missing_checks(
            writer,
            checks,
            index,
            definition,
            false,
            "false, nil",
            "false",
        );
        writer.line(format!(
            "return position != {}, nil",
            absent_position(definition)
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
    definition: &Definition,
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
        writer.line(reader_line(definition));
    }
    if let Some(Added::Revision { end }) = presence.added {
        // A nested table's first value lies at a position in the bytes
        // that hold it, which counts from the table's own position
        let first = if definition.is_table() {
            format!("first-{READER}.position")
        } else {
            "first".to_owned()
        };
        declare_read(writer, "first", &field_offset(definition, 0), failed);
        writer.open(format!("if {first} < {end} {{"));
        writer.line(format!("return {missing}"));
        writer.close("}");
        writer.blank();
    }

    find_field(writer, &field_offset(definition, index), failed);
}

/// The position that the offset of an absent field leads to: 0 at the root,
/// of a message, and a nested table's own position, which its offsets count
/// from
fn absent_position(definition: &Definition) -> String {
    if definition.is_table() {
        format!("{READER}.position")
    } else {
        "0".to_owned()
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
/// returns it and an error, running `fail` if it fails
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
/// returns them, running `fail` if it fails
fn assign_or(writer: &mut CodeWriter, value: &str, read: &str, fail: &str) {
    writer.open(format!("if {value}, err = {read}; err != nil {{"));
    writer.line(fail);
    writer.close("}");
}

/// The lines that run `fail` if `err` is set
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
    let exponent = size.bit_width();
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
fn vector_view(writer: &mut CodeWriter, definition: &Definition, bounds: ItemBounds) {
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
    let offsets = definition.offset_type();
    let (get, items) = match bounds {
        ItemBounds::InPlace => ("GetInPlace(index)".to_owned(), "ItemsInPlace()".to_owned()),
        ItemBounds::Bounded => ("Get(index)".to_owned(), "Items()".to_owned()),
        ItemBounds::ByOffsetType => (
            format!("GetTable(index, tafla.{offsets:?})"),
            format!("Tables(tafla.{offsets:?})"),
        ),
    };
    writer.line(format!("bytes, err := {VIEW}.vector.{get}"));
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
        "{VIEW}.vector.{items}(func(bytes []byte, err error) bool {{"
    ));
    writer.line(format!("return yield({table}{{bytes: bytes}}, err)"));
    writer.close("})");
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

/// A nested table written whole starts with its offsets. From three
/// fields on, assigning them together keeps more put methods small enough for
/// Go to inline.
fn uses_offset_literal(definition: &Definition, fields: usize) -> bool {
    matches!(definition.kind, Kind::Table(_)) && fields >= 3 && fields == definition.fields.len()
}

/// The nonzero bytes of the little-endian offsets, keyed by their position
/// in a Go array literal. The assignment zeros every other byte, even when
/// the caller reuses storage.
fn offset_literal(positions: &[usize], width: usize) -> String {
    use std::fmt::Write as _;

    let mut offsets = String::new();
    for (index, &position) in positions.iter().enumerate() {
        let offset = u32::try_from(position).expect("a fixed table fits in its offsets");
        for (byte_index, byte) in offset.to_le_bytes().into_iter().enumerate() {
            if byte == 0 {
                continue;
            }

            if !offsets.is_empty() {
                offsets.push_str(", ");
            }
            let at = index * width + byte_index;
            write!(offsets, "{at}: {byte}").expect("writing to a string");
        }
    }
    offsets
}

/// The lines that write the offsets of the fields of `prefix`, a table's first
/// fields, into the slice `bytes`, which holds the table from its start
fn put_offsets(
    writer: &mut CodeWriter,
    bytes: &str,
    definition: &Definition,
    prefix: &FixedPrefix,
) {
    let positions = prefix.positions();
    let width = prefix.width();
    if uses_offset_literal(definition, positions.len()) {
        // Assign the whole array. Go 1.23 on arm64 calls memmove for
        // copy from a string even with a known length above 8 bytes.
        let length = positions.len() * width;
        writer.line(format!(
            "*(*[{length}]byte)({bytes}) = [{length}]byte{{{}}}",
            offset_literal(positions, width)
        ));
        return;
    }

    for (index, position) in positions.iter().enumerate() {
        put_slot(
            writer,
            bytes,
            width,
            prefix.slot(index),
            &position.to_string(),
        );
    }
}

/// The calls that add a nested table of fixed fields and then arrays to its
/// parent's sizer: its length while its arrays are empty, less the `counted`
/// bytes of it that the sizer has already added, and then each array's
/// elements. The sizer adds them up without overflowing, and fails for a
/// table too long for its offsets as for any other field.
fn size_arrays(writer: &mut CodeWriter, definition: &Definition, tail: &ArrayTail, counted: usize) {
    writer.line(format!(
        "sizer.AddTableBytes(1, {})",
        tail.length() - counted
    ));
    for array in tail.arrays() {
        writer.line(format!(
            "sizer.AddTableBytes(len({}), {})",
            array_member(definition, array),
            array.size()
        ));
    }
}

/// The slice of an array of an [`ArrayTail`], in the struct of the fields of
/// its table, `definition`
fn array_member(definition: &Definition, array: &TailArray) -> String {
    let field = &definition.fields[array.field()];
    format!("{FIELDS}.{}", exported(&field.name))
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

/// The lines that write an offset, a count or a length, `value`, in `width`
/// bytes in the slice `bytes`, as `put_slot()` does, at `position`, the
/// expression of a position known only as the table is written
fn put_slot_at(writer: &mut CodeWriter, bytes: &str, width: usize, position: &str, value: &str) {
    if width == 1 {
        writer.line(format!("{bytes}[{position}] = {value}"));
    } else {
        writer.line(format!(
            "binary.LittleEndian.PutUint{}({bytes}[{position}:], {value})",
            8 * width
        ));
    }
}

/// The offsets and length-prefixed strings after a fixed prefix, whose
/// offsets and counts are as wide as the message's offset type. `AppendTable`
/// checked the message's length against it, so each position and count fits
/// in it.
fn put_strings(writer: &mut CodeWriter, prefix: &FixedPrefix) {
    let width = prefix.width();
    let unsigned = format!("uint{}", 8 * width);
    let index = if width == 1 {
        "i".to_owned()
    } else {
        format!("{width}*i")
    };
    let slot = match prefix.slot(prefix.positions().len()) {
        0 => index,
        start => format!("{start}+{index}"),
    };

    writer.line(format!("position := {}", prefix.end()));
    writer.open("for i, value := range values {");
    put_slot_at(
        writer,
        "table",
        width,
        &slot,
        &format!("{unsigned}(position)"),
    );
    put_slot_at(
        writer,
        "table",
        width,
        "position",
        &format!("{unsigned}(len(value))"),
    );
    writer.line(format!("position += {width}"));
    writer.line("position += copy(table[position:position+len(value)], value)");
    writer.close("}");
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

/// "a [Name]" or "an [Name]", the name linked in documentation
fn article(name: &str) -> String {
    format!("{} [{name}]", indefinite_article(name))
}

/// A Go string literal's contents, with backslashes and quotes escaped
fn go_string(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The lines of a doc comment of `docs`, each line after `// `. gofmt
/// reformats some doc comments of top-level declarations, as
/// `go/doc/comment` parses and prints them: indented lines, as code or
/// lists, two backticks or single quotes, as “ and ”, runs of blank lines,
/// a line alone between paragraphs, as a heading, and link definitions
/// before other text. Such docs are written as they are, as every target
/// writes its docs, and gofmt reformats them, as the README says.
fn go_doc(docs: &[String]) -> Vec<String> {
    docs.iter()
        .flat_map(|line| line.split('\n'))
        .map(|line| format!("// {line}").trim_end().to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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

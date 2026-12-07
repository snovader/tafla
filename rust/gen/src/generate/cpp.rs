//! C++ for `tafla`'s header-only runtime, in a header of C++20. Messages and
//! tables are views that read fields lazily from bytes that the caller owns,
//! as `std::string_view`s, `tafla::ArrayView`s and `tafla::StringVector`s of
//! strings, arrays and vectors of strings; they're written from structs of
//! their fields, which hold a vector of strings as a span of
//! `std::string_view`s, and which a `TableSizer` sizes and its unchecked
//! writer writes, nested tables in place. Beside the fields
//! struct of a table with vectors or arrays of structs, a template in the
//! namespace `generic` takes them as views of any items that convert into
//! theirs, rather than as spans of their own, and writes them with a
//! `TableWriter`, which checks each write.
//! Structs are aggregates read and written at fixed offsets.
//!
//! An enum is an `enum class` of its integer type, which holds any value of
//! that type, named or not, so that its fields read any integer. They're
//! `static_cast` from and to that type as they're read and written. An array
//! of enums is read and written as an array of their integer type, since a
//! view or a span of integers can't be read as one of enums without a copy.
//!
//! An array of bools is read as its bytes in place, as a `uint8` array is,
//! since a byte other than 0 or 1 is no `bool`, which
//! `tafla::Bools::from_bytes()` reads as bools. It's written from a span of
//! bools.
//!
//! A float16 is a `float`, which is written rounded to the nearest float16
//! and read widened, and an array of them is read in place and written as
//! `tafla::Float16`s, the runtime's type of a float16's bits, which convert
//! from and to `float`.
//!
//! The fields whose sizes the schema fixes, scalars, structs and nested
//! tables of only such fields, the generated code lays out itself, as Go's
//! does: a message of only such fields, and a string after them, is written
//! whole into bytes of its length, each field at a constant position, without
//! a sizer and a writer, and a nested table of only such fields has a
//! `to_bytes()` with which such a message writes it, and with which
//! `TableWriter::set_fixed_vector()` writes a vector of them, sized at once.
//!
//! A field that may be missing, an optional one or one that a later version
//! or revision added, is read after the checks that find it in the table:
//! its getter returns a `std::optional` of what it reads otherwise, or a
//! scalar's default, which `has_<field>()` tells apart. A fields struct holds
//! an optional field in a `std::optional`, whose `std::nullopt` writes it as
//! absent, so a message with one is never written whole.
//!
//! A header declares its classes before any of their members' definitions,
//! which follow them, so that tables can name each other in any order,
//! including through vectors that hold their own table. Structs, and the
//! structs of tables' fields, which hold others by value, come after those
//! that they hold.

use std::collections::HashSet;

use super::fixed::FixedSizes;
use super::prose::indefinite_article;
use super::writer::{CodeWriter, comment_text, escape_outside_code_spans};
use super::{GeneratedFile, Options};
use crate::model::{
    Added, Definition, Enum, Field, FieldType, Kind, Layout, NESTED_OFFSET_SIZE, OffsetType,
    Presence, Scalar, ScalarValue, Schema, strongly_connected_components,
};

/// The runtime's header, unless [`Options::runtime`] names another
const RUNTIME: &str = "tafla/tafla.hpp";

const INDENT: &str = "    ";

/// The column limit of clang-format's style in `cpp/.clang-format`, within
/// which comments stay
const WIDTH: usize = 120;

/// C++20's keywords and alternative tokens, which names take a `_` after
const KEYWORDS: [&str; 96] = [
    "alignas",
    "alignof",
    "and",
    "and_eq",
    "asm",
    "auto",
    "bitand",
    "bitor",
    "bool",
    "break",
    "case",
    "catch",
    "char",
    "char16_t",
    "char32_t",
    "char8_t",
    "class",
    "co_await",
    "co_return",
    "co_yield",
    "compl",
    "concept",
    "const",
    "const_cast",
    "consteval",
    "constexpr",
    "constinit",
    "continue",
    "decltype",
    "default",
    "delete",
    "do",
    "double",
    "dynamic_cast",
    "else",
    "enum",
    "explicit",
    "export",
    "extern",
    "false",
    "final",
    "float",
    "for",
    "friend",
    "goto",
    "if",
    "import",
    "inline",
    "int",
    "long",
    "module",
    "mutable",
    "namespace",
    "new",
    "noexcept",
    "not",
    "not_eq",
    "nullptr",
    "operator",
    "or",
    "or_eq",
    "override",
    "private",
    "protected",
    "public",
    "register",
    "reinterpret_cast",
    "requires",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "static_assert",
    "static_cast",
    "struct",
    "switch",
    "template",
    "this",
    "thread_local",
    "throw",
    "true",
    "try",
    "typedef",
    "typeid",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "wchar_t",
    "while",
    "xor",
    "xor_eq",
];

/// The namespaces that the generated code names, which its own namespace
/// can't take, since a name of it would hide them
const NAMESPACES: [&str; 2] = ["std", "tafla"];

/// The macros in `snake_case` that a header that the generated code
/// includes, or that it's included beside, may define, so names take a `_`
/// after them too: the C standard library's; those that compilers predefine
/// for their platforms outside strict ISO modes, such as GNU's `-std=gnu++20`,
/// which `CMAKE_CXX_EXTENSIONS` selects by default; `major()` and `minor()`
/// of glibc's `<sys/types.h>`; and
/// `min()`, `max()` and the empty or type macros of `<windows.h>`
const MACROS: [&str; 32] = [
    "assert",
    "cdecl",
    "errno",
    "far",
    "hyper",
    "i386",
    "interface",
    "linux",
    "m68k",
    "major",
    "makedev",
    "max",
    "mc68000",
    "mc68020",
    "min",
    "minor",
    "mips",
    "near",
    "offsetof",
    "pascal",
    "setjmp",
    "small",
    "sparc",
    "stderr",
    "stdin",
    "stdout",
    "sun",
    "unix",
    "va_arg",
    "va_copy",
    "va_end",
    "va_start",
];

/// The macros of the C standard library in `PascalCase`, which a header that
/// the generated code includes may define, so that types and namespaces take
/// a `_` after them. Platforms define more, such as POSIX's `EPERM` and
/// `SIGHUP`.
const TYPE_MACROS: [&str; 14] = [
    "BUFSIZ", "EDOM", "EILSEQ", "EOF", "ERANGE", "INFINITY", "NAN", "NULL", "SIGABRT", "SIGFPE",
    "SIGILL", "SIGINT", "SIGSEGV", "SIGTERM",
];

/// The most fields that a table's `size()` and `write()` write, with those
/// of the tables nested in it that they inline, for them to be inlined into
/// their parent's in turn. Forcing every table's inline would copy a table's
/// code into each field that holds it, so that tables that hold others in
/// pairs, a few levels deep, compiled for minutes.
const INLINE_FIELDS: usize = 64;

/// The longest table that the generated code lays out itself: the longest
/// that `uint32` offsets address, whose positions a `std::size_t` holds on
/// 32-bit hosts too
const MAX_LAID_OUT: usize = u32::MAX as usize;

/// The members that the generated code declares beside the fields, which a
/// field of the same name would clash with, so names take a `_` after them
/// too: a struct's `read()`, `from_bytes()`, `to_bytes()` and
/// `array_to_bytes()`, a fields struct's `serialize()`, `serialize_into()`,
/// `size()` and `write()`, and a versioned message's `version_of()`
const MEMBERS: [&str; 9] = [
    "array_to_bytes",
    "from_bytes",
    "read",
    "serialize",
    "serialize_into",
    "size",
    "to_bytes",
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
    let namespace = match &options.package {
        Some(package) => package
            .as_str()
            .split('.')
            .map(namespace_of)
            .collect::<Vec<_>>()
            .join("::"),
        None => namespace_of(stem),
    };
    let recursive = recursive_tables(schema);
    let generator = Generator {
        schema,
        inlined: inlined_tables(schema, &recursive),
        fixed: FixedSizes::new(schema, MAX_LAID_OUT),
        generic: generic_fields(schema, &namespace),
        namespace: namespace.clone(),
    };

    let mut writer = CodeWriter::new(INDENT);
    writer.line(format!("// {header}"));
    // A schema without declarations includes nothing
    if schema.definitions.is_empty() && schema.enums.is_empty() {
        return vec![GeneratedFile {
            path: format!("{stem}.hpp"),
            contents: writer.finish(),
        }];
    }

    writer.blank();
    writer.line("#pragma once");
    writer.blank();
    generator.includes(&mut writer, runtime);
    writer.blank();
    writer.line(format!("namespace {namespace} {{"));

    // The enums, which depend on nothing, before the definitions that hold
    // them
    for enumeration in &schema.enums {
        writer.blank();
        enum_class(&mut writer, enumeration);
    }

    let tables: Vec<usize> = nesting_order(schema, |definition| !definition.is_struct());
    let structs: Vec<usize> = nesting_order(schema, Definition::is_struct);

    // Every table's reader and fields struct, so that they and the views can
    // name each other
    if !tables.is_empty() {
        writer.blank();
        for &index in &tables {
            writer.line(format!(
                "class {};",
                type_name(&schema.definition(index).name)
            ));
        }
        for &index in &tables {
            writer.line(format!(
                "struct {}Fields;",
                type_name(&schema.definition(index).name)
            ));
        }
    }

    for &index in &structs {
        writer.blank();
        generator.structure(&mut writer, index);
    }

    view_aliases(&mut writer, schema);

    for &index in &tables {
        writer.blank();
        let definition = schema.definition(index);
        match definition.kind {
            Kind::Message(layout) => generator.message(&mut writer, definition, layout),
            Kind::Table => generator.table(&mut writer, definition),
            Kind::Struct(_) => unreachable!("structs are written before tables"),
        }
        writer.blank();
        generator.fields_struct(&mut writer, index, false);
        if generator.is_generic(index) {
            writer.blank();
            generator.fields_struct(&mut writer, index, true);
        }
    }

    for &index in &tables {
        generator.definitions(&mut writer, index);
    }

    writer.blank();
    writer.line(format!("}}  // namespace {namespace}"));

    vec![GeneratedFile {
        path: format!("{stem}.hpp"),
        contents: writer.finish(),
    }]
}

struct Generator<'a> {
    schema: &'a Schema,
    /// Whether each table's `size()` and `write()` are forced inline into
    /// their parent's, by its index
    inlined: Vec<bool>,
    /// The byte length of each nested table whose fields' sizes the schema
    /// fixes, which a message written whole and a vector of them write with
    /// its `to_bytes()`
    fixed: FixedSizes,
    /// The fields of each definition that a generic fields struct takes as
    /// views of any items, by their position: its vectors and arrays of
    /// structs
    generic: Vec<Vec<Option<GenericField>>>,
    /// The namespace of the schema's code, in which a generic fields struct
    /// names the fields structs of the tables that it holds
    namespace: String,
}

/// A vector or an array of structs of a generic fields struct, which takes a
/// view of any items that convert into its item, through a type parameter
/// whose default is a span of the item, as Rust's generic fields take a slice
/// of any type that converts into it
struct GenericField {
    /// The type parameter: `T`, `U`, `V`, `W`, `T5`, `T6` and so on, but
    /// for the schema's names
    parameter: String,
    /// What its items convert into, as the generic fields struct names it:
    /// the struct, or the table's fields struct
    item: String,
    /// The documentation of the field's type, after the field's own
    doc: String,
}

/// A message that the generated code writes whole, into bytes of its length,
/// without a sizer and a writer: its fields' sizes are all fixed, but for a
/// string after them, and they fit in its offset type with the string's
/// count, so that only the string's length can make it too long
struct Whole<'a> {
    /// The width of the message's header slots, offsets and counts
    width: usize,
    /// The position of each field of fixed size, after the header and the
    /// offsets
    positions: Vec<usize>,
    /// Where those fields end, and the string's count starts
    end: usize,
    /// The string after them, and its index
    string: Option<(usize, &'a Field)>,
}

impl Whole<'_> {
    /// The message's length without the string's bytes
    fn fixed_length(&self) -> usize {
        match self.string {
            Some(_) => self.end + self.width,
            None => self.end,
        }
    }
}

impl Generator<'_> {
    /// The standard headers that the code includes, and the runtime's.
    /// `std::optional` holds an optional field to write and a field that a
    /// getter may find missing, but for a scalar, which reads as its default,
    /// and `std::ranges::size()` counts the items of a generic fields
    /// struct's views. A schema of only enums includes only `<cstdint>`, of
    /// their integer types.
    fn includes(&self, writer: &mut CodeWriter, runtime: &str) {
        if self.schema.definitions.is_empty() {
            writer.line("#include <cstdint>");
            return;
        }

        let any_optional = self
            .schema
            .definitions
            .iter()
            .flat_map(|definition| &definition.fields)
            .any(|field| {
                field.optional || matches!(self.missing_of(field), Some(Missing::Nullopt))
            });
        let any_generic = (0..self.schema.definitions.len()).any(|index| self.is_generic(index));
        for include in [
            "cstddef",
            "cstdint",
            "optional",
            "ranges",
            "span",
            "string_view",
            "vector",
        ] {
            let included = match include {
                "optional" => any_optional,
                "ranges" => any_generic,
                _ => true,
            };
            if included {
                writer.line(format!("#include <{include}>"));
            }
        }
        writer.blank();
        writer.line(format!("#include <{runtime}>"));
    }

    /// The definitions of a table's getters and of the functions that write
    /// it, from its plain fields struct and from its generic one
    fn definitions(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        self.getter_definitions(writer, definition);

        let forms: &[bool] = if self.is_generic(index) {
            &[false, true]
        } else {
            &[false]
        };
        for &in_generic in forms {
            match definition.kind {
                Kind::Message(layout) => self.serialize(writer, index, layout, in_generic),
                Kind::Table => self.size_and_write(writer, index, in_generic),
                Kind::Struct(_) => unreachable!("structs are written before tables"),
            }
        }
        if definition.kind == Kind::Table && self.fixed.table(index).is_some() {
            self.table_to_bytes(writer, definition);
        }
    }

    fn message(&self, writer: &mut CodeWriter, definition: &Definition, layout: Layout) {
        let name = &type_name(&definition.name);

        cpp_doc(writer, &definition.docs);
        writer.line(format!("class {name} {{"));
        writer.line("public:");
        writer.indent();
        if let Some(version) = layout.version {
            cpp_doc(
                writer,
                &["The version of the format, which the header carries and the constructor checks"
                    .to_owned()],
            );
            writer.line(format!(
                "static constexpr std::uint32_t FORMAT_VERSION = {version};"
            ));
            writer.blank();
        }
        if let Some(since) = layout.since {
            cpp_doc(
                writer,
                &["The first version of the format that the constructor reads, whose getters \
                   return `std::nullopt`, or a scalar's default, for the fields that later versions \
                   added"
                    .to_owned()],
            );
            writer.line(format!(
                "static constexpr std::uint32_t FIRST_VERSION = {since};"
            ));
            writer.blank();
        }

        cpp_doc(
            writer,
            &["The layout of the table, which its writer writes and its reader reads".to_owned()],
        );
        assignment(
            writer,
            "static constexpr auto LAYOUT",
            &layout_expression(layout),
        );
        writer.blank();

        if layout.version.is_some() {
            let versions = if layout.since.is_some() {
                "a format version before `FIRST_VERSION` or after `FORMAT_VERSION`"
            } else {
                "another format version"
            };
            cpp_doc(
                writer,
                &[format!(
                    "Reads {} from `bytes`, which it views, or throws a `tafla::DecodeError` if \
                     they're in {versions}",
                    article(name)
                )],
            );
            writer.line(format!(
                "explicit {name}(std::span<const std::uint8_t> bytes);"
            ));
            writer.blank();
            cpp_doc(
                writer,
                &[
                    "Returns the format version in the header of `bytes`, without checking it, so \
                     that an application can choose the reader of that version, or throws a \
                     `tafla::DecodeError` if the header doesn't fit in `bytes`"
                        .to_owned(),
                ],
            );
            writer.line(
                "[[nodiscard]] static std::uint32_t version_of(std::span<const std::uint8_t> bytes);",
            );
        } else {
            cpp_doc(
                writer,
                &[format!(
                    "Reads {} from `bytes`, which it views",
                    article(name)
                )],
            );
            writer.line(format!(
                "explicit constexpr {name}(std::span<const std::uint8_t> bytes) noexcept : bytes_(bytes) {{}}"
            ));
        }

        self.getter_declarations(writer, definition);
        writer.dedent();
        writer.blank();
        writer.line("private:");
        writer.indent();
        writer.line("std::span<const std::uint8_t> bytes_;");
        if definition.holds_version() {
            let doc = "The version that the constructor read, from which the getters of the \
                       fields that later versions added find them missing";
            cpp_doc(writer, &[doc.to_owned()]);
            writer.line("std::uint32_t version_;");
        }
        writer.dedent();
        writer.line("};");
    }

    fn table(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &type_name(&definition.name);

        cpp_doc(writer, &definition.docs);
        writer.line(format!("class {name} {{"));
        writer.line("public:");
        writer.indent();
        cpp_doc(
            writer,
            &[
                "Reads the table at `position` in `bytes`, as its parent's getter finds it. It \
                 holds the bytes from the table's start, which the positions of its decode errors \
                 count from."
                    .to_owned(),
            ],
        );
        writer.line(format!(
            "constexpr {name}(std::span<const std::uint8_t> bytes, std::size_t position) noexcept"
        ));
        // From the table's start, so that its getters read its offsets at
        // constant positions; a position past the bytes reads as no bytes
        writer.line(format!(
            "{INDENT}: bytes_(position <= bytes.size() ? bytes.subspan(position) : std::span<const std::uint8_t>()) {{}}"
        ));
        writer.blank();
        cpp_doc(
            writer,
            &[
                "Reads an empty table, whose getters throw a `tafla::DecodeError`, so that a \
                 `std::vector` of them can be sized before they're read"
                    .to_owned(),
            ],
        );
        writer.line(format!("constexpr {name}() noexcept = default;"));

        self.getter_declarations(writer, definition);
        writer.dedent();
        writer.blank();
        writer.line("private:");
        writer.indent();
        writer.line("std::span<const std::uint8_t> bytes_;");
        writer.dedent();
        writer.line("};");
    }

    fn getter_declarations(&self, writer: &mut CodeWriter, definition: &Definition) {
        for field in &definition.fields {
            let name = identifier(&field.name);
            let missing = self.missing_of(field);
            let mut docs = self.member_docs(field);
            if field.field_type == FieldType::Array(Scalar::Bool) {
                if !docs.is_empty() {
                    docs.push(String::new());
                }
                docs.push("A byte for each bool, which is true where it isn't 0".to_owned());
            }
            if !docs.is_empty() {
                docs.push(String::new());
            }
            let getter_doc = getter_doc(field.field_type);
            docs.push(match &missing {
                None => getter_doc.to_owned(),
                Some(Missing::Nullopt) => {
                    format!("`std::nullopt` when the table doesn't hold the field. {getter_doc}")
                }
                Some(Missing::Default(default)) => format!(
                    "`{default}` when the table doesn't hold the field, as `{}()` tells. \
                     {getter_doc}",
                    presence_method(field)
                ),
            });

            // Inlined where they're called, as `TableReader`'s getters are, so
            // that the reader stays in registers and its layout's constants
            // fold, rather than a getter that the compiler leaves out of line,
            // such as a string's with its UTF-8 validation, taking the
            // reader's address
            writer.blank();
            cpp_doc(writer, &docs);
            writer.line(format!(
                "[[nodiscard]] TAFLA_ALWAYS_INLINE {} {name}() const;",
                self.getter_type(field)
            ));

            if let Some(Missing::Default(_)) = missing {
                writer.blank();
                cpp_doc(
                    writer,
                    &[format!(
                        "Whether the table holds `{name}`, which throws a `tafla::DecodeError` as \
                         `{name}()` does"
                    )],
                );
                writer.line(format!(
                    "[[nodiscard]] TAFLA_ALWAYS_INLINE bool {}() const;",
                    presence_method(field)
                ));
            }
        }
    }

    /// The definitions of a message's or table's getters, after every
    /// declaration. Each reads with a reader in the table's layout, a
    /// constant, so that its reads compile for that layout's offset type.
    fn getter_definitions(&self, writer: &mut CodeWriter, definition: &Definition) {
        let class = &type_name(&definition.name);
        let is_root = matches!(definition.kind, Kind::Message(_));
        let reader = if is_root {
            "const ::tafla::TableReader reader(bytes_, LAYOUT);"
        } else {
            "const ::tafla::TableReader reader(bytes_, ::tafla::TableLayout());"
        };

        if let Kind::Message(layout) = definition.kind
            && layout.version.is_some()
        {
            version_definitions(writer, class, layout, definition.holds_version());
        }

        for (index, field) in definition.fields.iter().enumerate() {
            let name = identifier(&field.name);
            let offset = if is_root {
                format!("reader.root_offset({index})")
            } else {
                format!("reader.field_offset(0, {index})")
            };

            writer.blank();
            writer.line(format!(
                "inline {} {class}::{name}() const {{",
                self.getter_type(field)
            ));
            writer.indent();
            // A field that may be missing is read once the checks find it in
            // the table; every other field as before
            if let Some(missing) = self.missing_of(field) {
                let checks = MissingChecks::of(definition, index, missing.value());
                checks.before_reader(writer);
                writer.line(reader);
                checks.before_offset(writer);
                writer.line(format!("const auto position = {offset};"));
                checks.of_offset(writer, "position");
            } else {
                writer.line(reader);
                writer.line(format!("const auto position = {offset};"));
            }
            let read = match field.field_type {
                FieldType::StringVector => "reader.get_string_vector(position)".to_owned(),
                FieldType::Scalar(Scalar::Bool) => "reader.get_uint8(position) != 0".to_owned(),
                FieldType::Scalar(scalar) => {
                    self.as_enum(field, format!("reader.get_{}(position)", scalar.name()))
                }
                // An array of bools as its bytes, in place, since a byte
                // other than 0 or 1 is no `bool`
                FieldType::Array(Scalar::Bool) => "reader.get_uint8_array(position)".to_owned(),
                FieldType::Array(scalar) => format!("reader.get_{}_array(position)", scalar.name()),
                FieldType::String => "reader.get_string(position)".to_owned(),
                FieldType::Struct(structure) => {
                    let structure = &type_name(&self.schema.definition(structure).name);
                    format!(
                        "{structure}::from_bytes(reader.get_struct(position, {structure}::SIZE).data())"
                    )
                }
                // From the table's bytes, which `get_table()` checks lie
                // within the bytes, so that its reader is a view of them
                // without a select of no bytes past them, whose result the
                // nested table's reads would wait for
                FieldType::Table(table) => {
                    let table = &type_name(&self.schema.definition(table).name);
                    format!("{table}(reader.get_table(position), 0)")
                }
                FieldType::Vector(_) => {
                    let view = self.value_type(field);
                    format!("{view}(reader.get_vector(position))")
                }
                FieldType::StructArray(structure) => {
                    let view = self.value_type(field);
                    let structure = &type_name(&self.schema.definition(structure).name);
                    format!("{view}(reader.get_struct_array(position, {structure}::SIZE))")
                }
            };
            writer.line(format!("return {read};"));
            writer.dedent();
            writer.line("}");

            if let Some(Missing::Default(_)) = self.missing_of(field) {
                let checks = MissingChecks::of(definition, index, "false");
                writer.blank();
                writer.line(format!(
                    "inline bool {class}::{}() const {{",
                    presence_method(field)
                ));
                writer.indent();
                checks.presence(writer, reader, &offset);
                writer.dedent();
                writer.line("}");
            }
        }
    }

    /// A struct: its fields, its size and alignment, and the functions that
    /// read and write it at fixed offsets
    fn structure(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &type_name(&definition.name);
        let layout = definition.struct_layout();

        cpp_doc(writer, &definition.docs);
        writer.line(format!("struct {name} {{"));
        writer.indent();
        for field in &definition.fields {
            cpp_doc(writer, &field.docs);
            writer.line(format!(
                "{} {}{{}};",
                self.input_type(field, false),
                identifier(&field.name)
            ));
        }
        writer.blank();

        cpp_doc(writer, &[format!("The byte length of {}", article(name))]);
        writer.line(format!(
            "static constexpr std::size_t SIZE = {};",
            layout.size
        ));
        writer.blank();
        cpp_doc(
            writer,
            &[format!(
                "The alignment of an array of {}: its largest scalar's size",
                article(name)
            )],
        );
        writer.line(format!(
            "static constexpr ::tafla::Alignment ALIGNMENT = {};",
            alignment(layout.alignment)
        ));
        writer.blank();

        struct_read(writer, name);
        self.struct_from_bytes(writer, definition);
        self.struct_to_bytes(writer, definition);
        struct_array_to_bytes(writer, name);

        writer.line(format!(
            "friend bool operator==(const {name}&, const {name}&) = default;"
        ));
        writer.dedent();
        writer.line("};");
    }

    /// A struct's `from_bytes()`, which reads its fields at their offsets
    fn struct_from_bytes(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &type_name(&definition.name);

        cpp_doc(
            writer,
            &[format!(
                "Reads {} from its `SIZE` bytes at `bytes`, such as those of an array of them",
                article(name)
            )],
        );
        writer.line(format!(
            "[[nodiscard]] static {name} from_bytes(const std::uint8_t* bytes) noexcept {{"
        ));
        writer.indent();
        writer.line("return {");
        writer.indent();
        let mut offset = 0;
        for field in &definition.fields {
            let at = at_offset("bytes", offset);
            let read = match field.field_type {
                FieldType::Scalar(Scalar::Bool) => format!("bytes[{offset}] != 0"),
                FieldType::Scalar(Scalar::Float16) => {
                    format!("::tafla::load_le<::tafla::Float16>({at}).to_float()")
                }
                FieldType::Scalar(scalar) => self.as_enum(
                    field,
                    format!("::tafla::load_le<{}>({at})", scalar_type(scalar)),
                ),
                FieldType::Struct(inner) => {
                    format!(
                        "{}::from_bytes({at})",
                        type_name(&self.schema.definition(inner).name)
                    )
                }
                _ => unreachable!("structs hold scalars and structs only"),
            };
            writer.line(format!(".{} = {read},", identifier(&field.name)));
            offset += self.field_size(field.field_type);
        }
        writer.dedent();
        writer.line("};");
        writer.dedent();
        writer.line("}");
        writer.blank();
    }

    /// A struct's `to_bytes()`, which writes its fields at their offsets
    fn struct_to_bytes(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &type_name(&definition.name);

        cpp_doc(
            writer,
            &[format!(
                "Writes the `SIZE` bytes of {} at `bytes_`",
                article(name)
            )],
        );
        writer.line("void to_bytes(std::uint8_t* bytes_) const noexcept {");
        writer.indent();
        let mut offset = 0;
        for field in &definition.fields {
            let name = identifier(&field.name);
            let at = at_offset("bytes_", offset);
            match field.field_type {
                FieldType::Scalar(Scalar::Bool) => {
                    writer.line(format!(
                        "bytes_[{offset}] = static_cast<std::uint8_t>({name});"
                    ));
                }
                FieldType::Scalar(scalar) => writer.line(format!(
                    "::tafla::store_le({at}, {});",
                    as_stored(field, scalar, &name)
                )),
                FieldType::Struct(_) => writer.line(format!("{name}.to_bytes({at});")),
                _ => unreachable!("structs hold scalars and structs only"),
            }
            offset += self.field_size(field.field_type);
        }
        writer.dedent();
        writer.line("}");
        writer.blank();
    }

    /// The struct of the values that write a message or table, and the
    /// declarations of the functions that write it, or, `in_generic`, its
    /// generic fields struct beside it: a template in the namespace
    /// `generic`, which takes its vectors and arrays of structs as views of
    /// any items that convert into theirs. A generic fields struct's
    /// defaults, the items it converts into and its nested tables are the
    /// plain fields structs, so that no type names a generic one's type
    /// parameters within its own: Clang finds the functions of a type's
    /// iterators through every type in its template arguments, which, where
    /// a table holds the next one's views twice, as deep as tables nest,
    /// took time that doubled with each level.
    fn fields_struct(&self, writer: &mut CodeWriter, index: usize, in_generic: bool) {
        let definition = self.schema.definition(index);
        let name = &type_name(&definition.name);

        if in_generic {
            writer.line("namespace generic {");
            writer.blank();
            let (fields, plural) = self.generic_prose(index);
            let (views, spans, their) = if plural {
                ("views", "spans", "their")
            } else {
                ("a view", "a span", "its")
            };
            cpp_doc(
                writer,
                &[format!(
                    "The fields of {}, to write, as `{name}Fields` holds them, but whose {fields} \
                     can be {views} of any items that convert into {their} items rather than \
                     {spans} of them",
                    article(name)
                )],
            );
            let parameters: Vec<String> = self.generic[index]
                .iter()
                .flatten()
                .map(|field| {
                    format!(
                        "class {} = std::span<const {}>",
                        field.parameter, field.item
                    )
                })
                .collect();
            writer.line(format!("template <{}>", parameters.join(", ")));
        } else {
            cpp_doc(
                writer,
                &[format!("The fields of {}, to write", article(name))],
            );
        }
        writer.line(format!("struct {name}Fields {{"));
        writer.indent();
        for (position, field) in definition.fields.iter().enumerate() {
            // A nested table's fields struct initializes its own fields, so
            // it takes no `{}`, which Clang checks again for each struct
            // that holds it, in time that doubled with each level of nesting.
            // An optional one's `std::optional` takes it, which starts empty
            // without the table's fields, so that a caller may leave it out
            // without GCC's `-Wmissing-field-initializers`.
            let required_table = matches!(field.field_type, FieldType::Table(_)) && !field.optional;
            let initializer = if required_table { "" } else { "{}" };
            let field_type =
                if let Some(generic_field) = self.generic_field(index, position, in_generic) {
                    let mut docs = field.docs.clone();
                    if !docs.is_empty() {
                        docs.push(String::new());
                    }
                    docs.push(generic_field.doc.clone());
                    cpp_doc(writer, &docs);
                    generic_field.parameter.clone()
                } else {
                    cpp_doc(writer, &self.member_docs(field));
                    self.input_type(field, in_generic)
                };
            // `std::nullopt` writes an optional field as absent
            let field_type = if field.optional {
                format!("std::optional<{field_type}>")
            } else {
                field_type
            };
            writer.line(format!(
                "{field_type} {}{initializer};",
                identifier(&field.name)
            ));
        }
        writer.blank();
        self.writer_declarations(writer, index, in_generic);
        writer.dedent();
        writer.line("};");
        if in_generic {
            writer.blank();
            writer.line("}  // namespace generic");
        }
    }

    /// The declarations of the functions with which a fields struct writes
    /// its message, or with which a parent writes its table, from its plain
    /// fields struct or, `in_generic`, its generic one
    fn writer_declarations(&self, writer: &mut CodeWriter, index: usize, in_generic: bool) {
        let definition = self.schema.definition(index);
        let name = &type_name(&definition.name);
        match definition.kind {
            Kind::Message(layout) => {
                // A message written whole is a few constant stores and the
                // string's copy, inlined into its caller as the runtime's
                // copy is. Clang called it out of line once the copy took
                // up to 16 bytes inline, which made an empty string and
                // those of more than 16 bytes 3 to 4% slower to write.
                let inline = if self.whole(definition, layout).is_some() {
                    "TAFLA_ALWAYS_INLINE "
                } else {
                    ""
                };
                cpp_doc(
                    writer,
                    &[format!(
                        "Writes {} with every field, or throws a `tafla::BuildError` if it's longer \
                         than its offset type, `{}`, addresses",
                        article(name),
                        layout.offset_type.name()
                    )],
                );
                writer.line(format!(
                    "[[nodiscard]] {inline}::tafla::Bytes serialize() const;"
                ));
                writer.blank();
                cpp_doc(
                    writer,
                    &[format!(
                        "Writes {} as `serialize()` does, but into the start of `bytes_` rather \
                         than into new bytes, and returns its length, the number of bytes that \
                         hold it, leaving the bytes after it as they were. Throws \
                         `std::invalid_argument` if `bytes_` are shorter than it, before writing \
                         any of them.",
                        article(name)
                    )],
                );
                writer.line(format!(
                    "[[nodiscard]] {inline}std::size_t serialize_into(std::span<std::uint8_t> bytes_) const;"
                ));
            }
            Kind::Table => {
                cpp_doc(
                    writer,
                    &[format!(
                        "The alignment that a parent pads {} to: the largest alignment of its \
                         arrays and nested tables, or 1",
                        article(name)
                    )],
                );
                writer.line(format!(
                    "static constexpr ::tafla::Alignment ALIGNMENT = {};",
                    alignment(self.schema.table_alignment(index))
                ));
                writer.blank();
                cpp_doc(
                    writer,
                    &[format!(
                        "Adds {} to its parent's sizer, after the field or vector that holds it",
                        article(name)
                    )],
                );
                // Inlined into their parent's, so that the parent's sizer
                // and writer stay in registers, but for a table that holds
                // itself, which they'd inline without end, and a table whose
                // code inlined would be long
                let inline = if self.inlined[index] {
                    "TAFLA_ALWAYS_INLINE "
                } else {
                    ""
                };
                writer.line(format!(
                    "{inline}void size(::tafla::TableSizer& sizer_) const;"
                ));
                writer.blank();
                Self::table_write_declaration(writer, name, inline, in_generic);

                if let Some(size) = self.fixed.table(index) {
                    fixed_table_declarations(writer, name, size);
                }
            }
            Kind::Struct(_) => unreachable!("structs are written by their own functions"),
        }
    }

    /// The declaration of the function with which a parent writes a table:
    /// from a generic fields struct, with a `TableWriter`, and from a plain
    /// one, with a writer of either checking
    fn table_write_declaration(
        writer: &mut CodeWriter,
        name: &str,
        inline: &str,
        in_generic: bool,
    ) {
        if in_generic {
            cpp_doc(
                writer,
                &[format!(
                    "Writes {} where its parent's writer is, after the field or vector that \
                     holds it",
                    article(name)
                )],
            );
            writer.line(format!(
                "{inline}void write(::tafla::TableWriter& writer_) const;"
            ));
            return;
        }

        cpp_doc(
            writer,
            &[format!(
                "Writes {} where its parent's writer is, after the field or vector that holds \
                 it: a `tafla::TableWriter`, which checks each write, as a generic fields \
                 struct's is, or the unchecked writer that a plain fields struct's \
                 `serialize()` writes with",
                article(name)
            )],
        );
        writer.line("template <bool Checked>");
        writer.line(format!(
            "{inline}void write(::tafla::BasicTableWriter<Checked>& writer_) const;"
        ));
    }

    /// The generic fields of a definition, as its documentation names them,
    /// and whether they're more than one
    fn generic_prose(&self, index: usize) -> (String, bool) {
        let names: Vec<String> = self
            .schema
            .definition(index)
            .fields
            .iter()
            .zip(&self.generic[index])
            .filter(|(_, generic)| generic.is_some())
            .map(|(field, _)| format!("`{}`", identifier(&field.name)))
            .collect();

        let fields = match names.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => names.concat(),
        };
        (fields, names.len() > 1)
    }

    /// The field at `position` of a definition's generic fields struct, when
    /// `in_generic` and it takes a view of any items
    fn generic_field(
        &self,
        index: usize,
        position: usize,
        in_generic: bool,
    ) -> Option<&GenericField> {
        if in_generic {
            self.generic[index][position].as_ref()
        } else {
            None
        }
    }

    /// Whether a definition has a generic fields struct: whether any of its
    /// fields takes a view of any items
    fn is_generic(&self, index: usize) -> bool {
        self.generic[index].iter().any(Option::is_some)
    }

    /// The type parameters of a generic fields struct, as the definitions of
    /// its members declare them
    fn type_parameters(&self, index: usize) -> String {
        self.generic[index]
            .iter()
            .flatten()
            .map(|field| format!("class {}", field.parameter))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// A fields struct's name, as the definitions of its members qualify it:
    /// a generic one's with its namespace and its type parameters
    fn fields_class(&self, index: usize, in_generic: bool) -> String {
        let name = type_name(&self.schema.definition(index).name);
        if !in_generic {
            return format!("{name}Fields");
        }

        let parameters: Vec<&str> = self.generic[index]
            .iter()
            .flatten()
            .map(|field| field.parameter.as_str())
            .collect();
        format!("generic::{name}Fields<{}>", parameters.join(", "))
    }

    /// The `template <...>` that the definition of a generic fields struct's
    /// member starts with
    fn member_template(&self, writer: &mut CodeWriter, index: usize, in_generic: bool) {
        if in_generic {
            writer.line(format!("template <{}>", self.type_parameters(index)));
        }
    }

    /// The checks of a generic fields struct's views, at the start of each
    /// of its members' bodies, and a blank line after them. A view that isn't
    /// one, such as a `std::vector`, which the fields struct would hold a
    /// copy of, fails them, rather than an expression of the body. The type
    /// parameters aren't constrained instead, since the defaults would be
    /// checked where they're declared, before the items are complete.
    fn view_checks(&self, writer: &mut CodeWriter, index: usize, in_generic: bool) {
        if !in_generic {
            return;
        }
        for field in self.generic[index].iter().flatten() {
            writer.line(format!(
                "static_assert(::tafla::ViewOf<{}, {}>);",
                field.parameter, field.item
            ));
        }
        writer.blank();
    }

    /// A table's plain fields struct, as a fields struct names it: qualified
    /// within the namespace `generic`, where the name of the table's generic
    /// fields struct would hide it
    fn fields_type(&self, table: usize, in_generic: bool) -> String {
        fields_type(
            &type_name(&self.schema.definition(table).name),
            &self.namespace,
            in_generic && self.is_generic(table),
        )
    }

    /// A message's `serialize()` and `serialize_into()`, each of which sizes
    /// its fields and then writes them, into new bytes of that length or the
    /// start of the caller's, or writes them whole
    fn serialize(&self, writer: &mut CodeWriter, index: usize, layout: Layout, in_generic: bool) {
        let definition = self.schema.definition(index);
        let class = self.fields_class(index, in_generic);
        // A generic fields struct has vectors or arrays of structs, so its
        // message is never written whole
        let whole = self.whole(definition, layout);
        // A message written whole writes through its own `bytes_`, a pointer
        let given = if whole.is_some() { "given_" } else { "bytes_" };

        writer.blank();
        self.member_template(writer, index, in_generic);
        writer.line(format!(
            "inline ::tafla::Bytes {class}::serialize() const {{"
        ));
        self.serialize_body(
            writer,
            index,
            layout,
            whole.as_ref(),
            (Output::NewBytes, in_generic),
        );
        writer.line("}");

        writer.blank();
        self.member_template(writer, index, in_generic);
        writer.line(format!(
            "inline std::size_t {class}::serialize_into(std::span<std::uint8_t> {given}) const {{"
        ));
        self.serialize_body(
            writer,
            index,
            layout,
            whole.as_ref(),
            (Output::GivenBytes, in_generic),
        );
        writer.line("}");
    }

    /// The body of a message's `serialize()` or `serialize_into()`, of its
    /// plain fields struct or, `in_generic`, its generic one: the sizer, the
    /// writer into its output, the fields, and what it returns. Each is
    /// written whole, rather than calling a function that the other shares,
    /// so that `serialize()` stays as it was.
    ///
    /// A plain fields struct writes with the sizer's unchecked writer: its
    /// strings, spans and nested fields are the same when they're written
    /// as when they were sized, since nothing of the caller's runs between,
    /// so no write fails a check of the room or of an index. A generic one
    /// converts each item with the caller's code again as it writes it,
    /// which may give another item than it sized, so its writer checks
    /// each write and fails rather than writing past the bytes.
    fn serialize_body(
        &self,
        writer: &mut CodeWriter,
        index: usize,
        layout: Layout,
        whole: Option<&Whole>,
        (output, in_generic): (Output, bool),
    ) {
        let definition = self.schema.definition(index);
        let name = &type_name(&definition.name);
        let fields = definition.fields.len();

        writer.indent();
        if let Some(whole) = whole {
            serialize_whole(writer, definition, layout, whole, output);
            writer.dedent();
            return;
        }

        self.view_checks(writer, index, in_generic);
        writer.line(format!(
            "::tafla::TableSizer sizer_({fields}, {name}::LAYOUT);"
        ));
        self.sizes(writer, index, in_generic);
        writer.blank();
        writer.line(match (output, in_generic) {
            (Output::NewBytes, false) => "auto writer_ = sizer_.unchecked_writer();",
            (Output::GivenBytes, false) => "auto writer_ = sizer_.unchecked_writer(bytes_);",
            (Output::NewBytes, true) => "auto writer_ = sizer_.writer();",
            (Output::GivenBytes, true) => "auto writer_ = sizer_.writer(bytes_);",
        });
        self.writes(writer, index, in_generic);
        writer.blank();
        writer.line(match output {
            Output::NewBytes => "return writer_.finish();",
            Output::GivenBytes => "return writer_.finish_into();",
        });
        writer.dedent();
    }

    /// How the generated code writes a message whole, when its fields' sizes
    /// are all fixed but for a string after them, and they fit in its offset
    /// type with the string's count
    fn whole<'a>(&self, definition: &'a Definition, layout: Layout) -> Option<Whole<'a>> {
        // A field that may be left out has no position of its own. A field
        // added since a version is written as any other.
        if definition.fields.iter().any(|field| field.optional) {
            return None;
        }

        let width = layout.offset_type.size();
        let slots = layout.header_slots();
        let (fixed, string) = match definition.fields.split_last() {
            Some((last, rest)) if last.field_type == FieldType::String => {
                (rest, Some((rest.len(), last)))
            }
            _ => (definition.fields.as_slice(), None),
        };

        // The fields follow the header and the offsets
        let start = (slots + definition.fields.len()).checked_mul(width)?;
        let (positions, end) = self.lay_out(fixed, start)?;
        let whole = Whole {
            width,
            positions,
            end,
            string,
        };
        let max = usize::try_from(layout.offset_type.max_value()).unwrap_or(usize::MAX);
        (whole.fixed_length() <= max).then_some(whole)
    }

    /// The positions of fields of fixed size, one after another from `start`,
    /// and where they end, or nothing if a field's size isn't fixed or the
    /// positions overflow. A nested table of only such fields has an
    /// alignment of 1, so that its parent's writer pads it with nothing.
    fn lay_out(&self, fields: &[Field], start: usize) -> Option<(Vec<usize>, usize)> {
        let mut position = start;
        let mut positions = Vec::with_capacity(fields.len());
        for field in fields {
            let size = self.fixed.field(self.schema, field.field_type)?;
            if let FieldType::Table(index) = field.field_type {
                debug_assert_eq!(self.schema.table_alignment(index), 1);
            }
            positions.push(position);
            position = position.checked_add(size)?;
        }
        Some((positions, position))
    }

    /// A nested table's `to_bytes()`, which writes the table of only fields
    /// of fixed size whole, at constant positions from its start, as its
    /// parent's writer would write it after its offset
    fn table_to_bytes(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &type_name(&definition.name);

        writer.blank();
        writer.line(format!(
            "inline void {name}Fields::to_bytes(std::uint8_t* bytes_) const noexcept {{"
        ));
        writer.indent();
        let start = definition.fields.len() * NESTED_OFFSET_SIZE;
        let (positions, _) = self
            .lay_out(&definition.fields, start)
            .expect("a table written whole has only fields of fixed size");
        put_offsets(writer, NESTED_OFFSET_SIZE, 0, &positions);
        put_fields(writer, &definition.fields, &positions);
        writer.dedent();
        writer.line("}");
    }

    /// The functions with which a nested table's parent sizes and writes it
    fn size_and_write(&self, writer: &mut CodeWriter, index: usize, in_generic: bool) {
        let class = self.fields_class(index, in_generic);
        let fields = self.schema.definition(index).fields.len();

        writer.blank();
        self.member_template(writer, index, in_generic);
        writer.line(format!(
            "inline void {class}::size(::tafla::TableSizer& sizer_) const {{"
        ));
        writer.indent();
        self.view_checks(writer, index, in_generic);
        writer.line(format!(
            "const auto parent_ = sizer_.start_table({fields});"
        ));
        self.sizes(writer, index, in_generic);
        writer.line("sizer_.end_table(parent_);");
        writer.dedent();
        writer.line("}");

        writer.blank();
        self.member_template(writer, index, in_generic);
        if in_generic {
            writer.line(format!(
                "inline void {class}::write(::tafla::TableWriter& writer_) const {{"
            ));
        } else {
            writer.line("template <bool Checked>");
            writer.line(format!(
                "inline void {class}::write(::tafla::BasicTableWriter<Checked>& writer_) const {{"
            ));
        }
        writer.indent();
        self.view_checks(writer, index, in_generic);
        writer.line(format!(
            "const auto parent_ = writer_.start_table({fields});"
        ));
        self.writes(writer, index, in_generic);
        writer.line("writer_.end_table(parent_);");
        writer.dedent();
        writer.line("}");
    }

    /// The calls that add a table's fields to `sizer_`, in order, from its
    /// plain fields struct or, `in_generic`, its generic one. The locals and
    /// parameters end with a `_`, which no field's name does. An optional
    /// field is added when it holds a value; an absent one takes no bytes
    /// but its offset, which the table's others are counted with.
    fn sizes(&self, writer: &mut CodeWriter, index: usize, in_generic: bool) {
        let definition = self.schema.definition(index);
        for (position, field) in definition.fields.iter().enumerate() {
            let generic = self.generic_field(index, position, in_generic);
            let value = Value::of(field);
            if !field.optional {
                self.size(writer, field, (generic, in_generic), &value);
                continue;
            }

            writer.line(format!("if ({}.has_value()) {{", value.name));
            writer.indent();
            self.size(writer, field, (generic, in_generic), &value);
            writer.dedent();
            writer.line("}");
        }
    }

    /// The calls that add a field to `sizer_`. A generic field's view is
    /// counted with `std::ranges::size()`, and each of its items converted
    /// into the vector's table's fields as it's sized, by a reference of its
    /// own rather than the loop's, which GCC's `-Wrange-loop-construct` warns
    /// of when it binds a converted item. A vector of tables of fixed size is
    /// added by its count alone.
    fn size(
        &self,
        writer: &mut CodeWriter,
        field: &Field,
        (generic, in_generic): (Option<&GenericField>, bool),
        value: &Value,
    ) {
        match field.field_type {
            FieldType::StringVector => {
                writer.line(format!("sizer_.add_string_vector({});", value.get()));
            }
            FieldType::Scalar(scalar) => {
                writer.line(format!("sizer_.add_{}();", scalar.stored().name()));
            }
            FieldType::Array(scalar) => {
                writer.line(format!(
                    "sizer_.add_{}_array({});",
                    scalar.name(),
                    value.member("size()")
                ));
            }
            FieldType::String => writer.line(format!("sizer_.add_string({});", value.get())),
            FieldType::Struct(structure) => {
                let structure = &type_name(&self.schema.definition(structure).name);
                writer.line(format!("sizer_.add_struct({structure}::SIZE);"));
            }
            FieldType::StructArray(structure) => {
                let structure = &type_name(&self.schema.definition(structure).name);
                let count = if generic.is_some() {
                    format!("std::ranges::size({})", value.get())
                } else {
                    value.member("size()")
                };
                writer.line(format!(
                    "sizer_.add_struct_array({count}, {structure}::SIZE, {structure}::ALIGNMENT);"
                ));
            }
            FieldType::Table(table) => {
                let table = self.fields_type(table, in_generic);
                writer.line(format!("sizer_.add_table({table}::ALIGNMENT);"));
                writer.line(format!("{};", value.member("size(sizer_)")));
            }
            // Tables of the same length are added at once
            FieldType::Vector(table) if self.fixed.table(table).is_some() => {
                let count = if generic.is_some() {
                    format!("std::ranges::size({})", value.get())
                } else {
                    value.member("size()")
                };
                let table = self.fields_type(table, in_generic);
                writer.line(format!("sizer_.add_fixed_vector({count}, {table}::SIZE);"));
            }
            FieldType::Vector(_) => {
                if let Some(generic) = generic {
                    writer.line(format!(
                        "sizer_.add_vector(std::ranges::size({}));",
                        value.get()
                    ));
                    writer.line(format!("for (const auto& element_ : {}) {{", value.get()));
                    writer.line(format!("{INDENT}const {}& item_ = element_;", generic.item));
                } else {
                    writer.line(format!("sizer_.add_vector({});", value.member("size()")));
                    writer.line(format!("for (const auto& item_ : {}) {{", value.get()));
                }
                writer.line(format!("{INDENT}item_.size(sizer_);"));
                writer.line("}");
            }
        }
    }

    /// The calls that write a table's fields with `writer_`, each with its
    /// index, in the order that `sizes()` added them, from its plain fields
    /// struct or, `in_generic`, its generic one. An optional field without a
    /// value is written as absent.
    fn writes(&self, writer: &mut CodeWriter, index: usize, in_generic: bool) {
        let definition = self.schema.definition(index);
        for (position, field) in definition.fields.iter().enumerate() {
            let generic = self.generic_field(index, position, in_generic);
            let value = Value::of(field);
            if !field.optional {
                self.write(writer, position, field, (generic, in_generic), &value);
                continue;
            }

            writer.line(format!("if ({}.has_value()) {{", value.name));
            writer.indent();
            self.write(writer, position, field, (generic, in_generic), &value);
            writer.dedent();
            writer.line("} else {");
            writer.line(format!("{INDENT}writer_.set_absent({position});"));
            writer.line("}");
        }
    }

    /// The calls that write field `position` with `writer_`. A generic
    /// field's view is iterated rather than indexed, with the items' index
    /// beside it, so that any view that can be iterated more than once will
    /// do. A vector of tables of fixed size is written whole by the runtime,
    /// which writes at most the count that it takes as it starts.
    fn write(
        &self,
        writer: &mut CodeWriter,
        position: usize,
        field: &Field,
        (generic, in_generic): (Option<&GenericField>, bool),
        value: &Value,
    ) {
        let get = value.get();
        match field.field_type {
            FieldType::StringVector => {
                writer.line(format!("writer_.set_string_vector({position}, {get});"));
            }
            FieldType::Scalar(Scalar::Bool) => writer.line(format!(
                "writer_.set_uint8({position}, static_cast<std::uint8_t>({get}));"
            )),
            FieldType::Scalar(scalar) => writer.line(format!(
                "writer_.set_{}({position}, {});",
                scalar.name(),
                as_integer(field, scalar, &get)
            )),
            FieldType::Array(scalar) => writer.line(format!(
                "writer_.set_{}_array({position}, {get});",
                scalar.name()
            )),
            FieldType::String => {
                writer.line(format!("writer_.set_string({position}, {get});"));
            }
            FieldType::Struct(_) => {
                writer.line(format!("writer_.set_struct({position}, {get});"));
            }
            FieldType::StructArray(structure) => {
                if generic.is_some() {
                    let structure = &type_name(&self.schema.definition(structure).name);
                    writer.line(format!(
                        "writer_.set_structs<{structure}>({position}, {get});"
                    ));
                } else {
                    writer.line(format!("writer_.set_structs({position}, {get});"));
                }
            }
            FieldType::Table(table) => {
                let table = self.fields_type(table, in_generic);
                writer.line(format!(
                    "writer_.set_table({position}, {table}::ALIGNMENT);"
                ));
                writer.line(format!("{};", value.member("write(writer_)")));
            }
            // Tables of the same length are written whole, one after another.
            // A plain table's write() takes a writer of either checking, so
            // the call names the member template as one.
            FieldType::Vector(table) if self.fixed.table(table).is_some() => {
                let table = self.fields_type(table, in_generic);
                writer.line(format!(
                    "writer_.template set_fixed_vector<{table}>({position}, {get});"
                ));
            }
            FieldType::Vector(_) => {
                // Named by the field's position, so that the vectors of a
                // table don't clash
                let vector = format!("vector{position}_");
                if let Some(generic) = generic {
                    writer.line(format!(
                        "const auto {vector} = writer_.set_vector({position}, std::ranges::size({get}));"
                    ));
                    writer.line(format!(
                        "for (std::size_t index_ = 0; const auto& element_ : {get}) {{"
                    ));
                    writer.indent();
                    writer.line(format!("const {}& item_ = element_;", generic.item));
                    writer.line("item_.write(writer_);");
                    writer.line(format!("writer_.set_item_end({vector}, index_);"));
                    writer.line("++index_;");
                } else {
                    let size = value.member("size()");
                    writer.line(format!(
                        "const auto {vector} = writer_.set_vector({position}, {size});"
                    ));
                    writer.line(format!(
                        "for (std::size_t index_ = 0; index_ < {size}; ++index_) {{"
                    ));
                    writer.indent();
                    writer.line(format!("{}[index_].write(writer_);", value.indexed()));
                    writer.line(format!("writer_.set_item_end({vector}, index_);"));
                }
                writer.dedent();
                writer.line("}");
            }
        }
    }

    fn field_size(&self, field_type: FieldType) -> usize {
        match field_type {
            FieldType::Scalar(scalar) => usize::from(scalar.size()),
            FieldType::Struct(index) => self.schema.definition(index).struct_layout().size,
            _ => unreachable!("structs hold scalars and structs only"),
        }
    }

    /// The type that a field's getter returns: what it reads, or a
    /// `std::optional` of it when the field may be missing, but for a scalar,
    /// which reads as its default
    fn getter_type(&self, field: &Field) -> String {
        let value = self.value_type(field);
        match self.missing_of(field) {
            Some(Missing::Nullopt) => format!("std::optional<{value}>"),
            Some(Missing::Default(_)) | None => value,
        }
    }

    /// The type that a getter reads
    fn value_type(&self, field: &Field) -> String {
        let name = |index: usize| type_name(&self.schema.definition(index).name);

        match field.field_type {
            FieldType::StringVector => "::tafla::StringVector".to_owned(),
            FieldType::Scalar(scalar) => self.scalar_field_type(field, scalar),
            // Bytes in place, and an array of bools as its bytes
            FieldType::Array(Scalar::Uint8 | Scalar::Bool) => {
                "std::span<const std::uint8_t>".to_owned()
            }
            FieldType::Array(scalar) => format!("::tafla::ArrayView<{}>", element_type(scalar)),
            FieldType::String => "std::string_view".to_owned(),
            FieldType::Struct(index) | FieldType::Table(index) => name(index),
            FieldType::StructArray(index) => format!("{}Array", name(index)),
            FieldType::Vector(index) => format!("{}Vector", name(index)),
        }
    }

    /// The type of a field of a struct or of a fields struct, which names a
    /// table's fields struct as a generic fields struct does when
    /// `in_generic`. The arrays of structs of a fields struct are generic, and
    /// take their type parameters' names instead.
    fn input_type(&self, field: &Field, in_generic: bool) -> String {
        let name = |index: usize| type_name(&self.schema.definition(index).name);
        let fields = |index: usize| {
            fields_type(
                &name(index),
                &self.namespace,
                in_generic && self.is_generic(index),
            )
        };

        match field.field_type {
            FieldType::StringVector => "std::span<const std::string_view>".to_owned(),
            FieldType::Scalar(scalar) => self.scalar_field_type(field, scalar),
            FieldType::Array(scalar) => format!("std::span<const {}>", element_type(scalar)),
            FieldType::String => "std::string_view".to_owned(),
            FieldType::Struct(index) => name(index),
            FieldType::StructArray(index) => format!("std::span<const {}>", name(index)),
            FieldType::Table(index) => fields(index),
            FieldType::Vector(index) => format!("std::span<const {}>", fields(index)),
        }
    }

    /// The type of a scalar field: its enum, or its scalar's type
    fn scalar_field_type(&self, field: &Field, scalar: Scalar) -> String {
        match field.enumeration {
            Some(index) => type_name(&self.schema.enumeration(index).name),
            None => scalar_type(scalar).to_owned(),
        }
    }

    /// `read`, an expression of a scalar field's integer, as the field's
    /// enum, with a `static_cast` that any integer of the type converts
    /// through unchecked, or as it is for a field of no enum
    fn as_enum(&self, field: &Field, read: String) -> String {
        match field.enumeration {
            Some(index) => format!(
                "static_cast<{}>({read})",
                type_name(&self.schema.enumeration(index).name)
            ),
            None => read,
        }
    }

    /// A field's documentation, as its member and its getter carry it, with
    /// the enum of an array of enums, whose type names their integer type
    /// alone
    /// What the getter of a field returns for a table that doesn't hold it,
    /// when it may be missing: an optional field, or one that a later version
    /// or revision added. An enum's default is a value of the enum.
    fn missing_of(&self, field: &Field) -> Option<Missing> {
        if !field.may_be_missing() {
            return None;
        }

        Some(match field.field_type {
            FieldType::Scalar(scalar) => {
                let default = field
                    .default
                    .expect("a scalar that may be missing has a default");
                let literal = cpp_literal(default, scalar);
                Missing::Default(match field.enumeration {
                    Some(index) => format!(
                        "static_cast<{}>({literal})",
                        type_name(&self.schema.enumeration(index).name)
                    ),
                    None => literal,
                })
            }
            _ => Missing::Nullopt,
        })
    }

    fn member_docs(&self, field: &Field) -> Vec<String> {
        let mut docs = field.docs.clone();
        if let (FieldType::Array(scalar), Some(index)) = (field.field_type, field.enumeration) {
            if !docs.is_empty() {
                docs.push(String::new());
            }
            docs.push(format!(
                "`{}`s, as the `{}`s that store them",
                type_name(&self.schema.enumeration(index).name),
                scalar_type(scalar)
            ));
        }
        docs
    }
}

/// The fields of each definition that its generic fields struct takes as
/// views of any items, by their position: its vectors and arrays of structs.
/// Each converts its items into the vector's table's plain fields struct,
/// which the namespace `namespace` qualifies when that table has a generic
/// one too, whose name hides it within the namespace `generic`.
fn generic_fields(schema: &Schema, namespace: &str) -> Vec<Vec<Option<GenericField>>> {
    let takes_view = |field: &Field| {
        matches!(
            field.field_type,
            FieldType::StructArray(_) | FieldType::Vector(_)
        )
    };
    let generic: Vec<bool> = schema
        .definitions
        .iter()
        .map(|definition| definition.fields.iter().any(takes_view))
        .collect();
    // The type parameters don't take a name of the schema's, which a
    // generic fields struct's members name
    let declared: HashSet<String> = schema
        .definitions
        .iter()
        .map(|definition| &definition.name)
        .chain(schema.enums.iter().map(|enumeration| &enumeration.name))
        .map(|name| type_name(name))
        .collect();

    schema
        .definitions
        .iter()
        .map(|definition| {
            let mut names = ["T", "U", "V", "W"]
                .into_iter()
                .map(str::to_owned)
                .chain((5_usize..).map(|number| format!("T{number}")))
                .filter(|name| !declared.contains(name));

            definition
                .fields
                .iter()
                .map(|field| {
                    if !takes_view(field) {
                        return None;
                    }

                    let parameter = names.next().expect("the names never run out");
                    let (item, items) = match field.field_type {
                        FieldType::StructArray(structure) => {
                            let structure = type_name(&schema.definition(structure).name);
                            let items = format!("`{structure}`s");
                            (structure, items)
                        }
                        FieldType::Vector(table) => {
                            let name = type_name(&schema.definition(table).name);
                            let items = format!("`{name}Fields`");
                            (fields_type(&name, namespace, generic[table]), items)
                        }
                        _ => unreachable!("only vectors and arrays of structs take views"),
                    };
                    let doc = format!(
                        "A view of {items}, or of any items that convert into them, such as \
                         `std::views::transform()` of the caller's own: a `std::span` of {items} \
                         unless `{parameter}` is another"
                    );
                    Some(GenericField {
                        parameter,
                        item,
                        doc,
                    })
                })
                .collect()
        })
        .collect()
}

/// The name of a table's plain fields struct, `<Name>Fields`, qualified by
/// `namespace` when `qualified`: within the namespace `generic`, where the
/// table's generic fields struct hides it
fn fields_type(name: &str, namespace: &str, qualified: bool) -> String {
    if qualified {
        format!("::{namespace}::{name}Fields")
    } else {
        format!("{name}Fields")
    }
}

/// The documentation of the getter of a field: of a vector or an array of
/// structs, which returns a view of its items that reads each one when it's
/// asked for, or of any other field
const fn getter_doc(field_type: FieldType) -> &'static str {
    match field_type {
        FieldType::Vector(_) => {
            "Views the items, reading each one when it's asked for, which throws a \
             `tafla::DecodeError` if its bytes are corrupt, and `to_vector()` reads every item. \
             Throws a `tafla::DecodeError` if the field, or the vector's count or the ends of its \
             items, lie outside the bytes."
        }
        FieldType::StructArray(_) => {
            "Views the structs, reading each one when it's asked for, and `to_vector()` reads \
             every struct. Throws a `tafla::DecodeError` if the field or its structs lie outside \
             the bytes."
        }
        FieldType::StringVector => {
            "Views the strings, reading each one when it's asked for, which throws a \
             `tafla::DecodeError` if it lies outside the bytes or isn't valid UTF-8, and \
             `to_vector()` reads every string. Throws a `tafla::DecodeError` if the field, or the \
             vector's count or the ends of its strings, lie outside the bytes."
        }
        _ => "Throws a `tafla::DecodeError` if the field lies outside the bytes",
    }
}

/// What the getter of a field that may be missing returns for a table that
/// doesn't hold it
enum Missing {
    /// `std::nullopt`, of a getter that returns a `std::optional` of what it
    /// returns otherwise: a string, an array, a struct, a nested table, a
    /// vector or an array of structs
    Nullopt,
    /// A scalar's default, as a literal of C++, where `has_<field>()` tells
    /// whether the table holds it. A getter that returned a
    /// `std::optional` would make every caller check it, where a default
    /// reads as any value.
    Default(String),
}

impl Missing {
    fn value(&self) -> &str {
        match self {
            Self::Nullopt => "std::nullopt",
            Self::Default(default) => default,
        }
    }
}

/// The name of the method that tells whether a table holds a scalar that may
/// be missing, `has_<field>`, which the checker keeps from every field's name
fn presence_method(field: &Field) -> String {
    identifier(&format!("has_{}", field.name))
}

/// The checks with which a getter finds a field that may be missing before
/// it reads it, as [`Definition::presence()`] describes them, returning what
/// it returns for a table that doesn't hold it. An absent field's offset is
/// 0, from the start of its table, where a nested table's bytes start too.
///
/// Each check that returns is followed by a blank line.
struct MissingChecks<'a> {
    presence: Presence,
    /// The offset of the table's first value, from the table's start
    first: &'static str,
    missing: &'a str,
}

impl<'a> MissingChecks<'a> {
    fn of(definition: &Definition, index: usize, missing: &'a str) -> Self {
        let first = match definition.kind {
            Kind::Message(_) => "reader.root_offset(0)",
            Kind::Table | Kind::Struct(_) => "reader.field_offset(0, 0)",
        };

        Self {
            presence: definition.presence(index),
            first,
            missing,
        }
    }

    /// The check of the version, before the getter's reader
    fn before_reader(&self, writer: &mut CodeWriter) {
        if let Some(Added::Version(since)) = self.presence.added {
            self.return_if(writer, &format!("version_ < {since}"));
        }
    }

    /// The check of where the table's first value starts, before the field's
    /// offset is read
    fn before_offset(&self, writer: &mut CodeWriter) {
        if let Some(Added::Revision { end }) = self.presence.added {
            self.return_if(writer, &format!("{} < {end}", self.first));
        }
    }

    /// The check of the field's offset, the local `position`
    fn of_offset(&self, writer: &mut CodeWriter, position: &str) {
        if self.presence.checks_offset {
            self.return_if(writer, &format!("{position} == 0"));
        }
    }

    fn return_if(&self, writer: &mut CodeWriter, condition: &str) {
        writer.line(format!("if ({condition}) {{"));
        writer.line(format!("{INDENT}return {};", self.missing));
        writer.line("}");
        writer.blank();
    }

    /// The body of `has_<field>()`, whose checks return `false`, with
    /// `reader` and the expression of the field's `offset`
    fn presence(&self, writer: &mut CodeWriter, reader: &str, offset: &str) {
        if let Presence {
            added: Some(Added::Version(since)),
            checks_offset: false,
        } = self.presence
        {
            writer.line(format!("return version_ >= {since};"));
            return;
        }

        self.before_reader(writer);
        writer.line(reader);
        self.before_offset(writer);
        writer.line(format!("return {offset} != 0;"));
    }
}

/// A scalar's default as a literal of C++: an unsigned integer's with a `U`,
/// which a `uint64` past the largest `long long` needs, the least `int64` as
/// `INT64_MIN`, whose digits alone no literal holds, and a float's in the
/// fewest digits that read back as it, which a `float32`'s `F` reads as that
/// `float32`
fn cpp_literal(value: ScalarValue, scalar: Scalar) -> String {
    match value {
        ScalarValue::Bool(value) => value.to_string(),
        ScalarValue::Integer(value) if value == i128::from(i64::MIN) => "INT64_MIN".to_owned(),
        ScalarValue::Integer(value) => match scalar {
            Scalar::Uint8 | Scalar::Uint16 | Scalar::Uint32 | Scalar::Uint64 => format!("{value}U"),
            _ => value.to_string(),
        },
        // The checker holds a `float32`'s default as the `float32` nearest
        // to it, and a `float16`'s as the `float16`, which convert exactly
        #[allow(clippy::cast_possible_truncation)]
        ScalarValue::Float(value) if scalar != Scalar::Float64 => format!("{:?}F", value as f32),
        ScalarValue::Float(value) => format!("{value:?}"),
    }
}

/// Where a message's `serialize()` or `serialize_into()` writes it
#[derive(Clone, Copy)]
enum Output {
    /// New bytes of its length, which `serialize()` returns
    NewBytes,
    /// The start of the caller's `bytes_`, whose length `serialize_into()`
    /// returns
    GivenBytes,
}

/// How the code that sizes and writes a field names its value: a member of
/// the fields struct, or the value that an optional one holds, which its
/// check found
struct Value {
    name: String,
    optional: bool,
}

impl Value {
    fn of(field: &Field) -> Self {
        Self {
            name: identifier(&field.name),
            optional: field.optional,
        }
    }

    /// The value, as an argument or a range
    fn get(&self) -> String {
        if self.optional {
            format!("*{}", self.name)
        } else {
            self.name.clone()
        }
    }

    /// A member of the value
    fn member(&self, member: &str) -> String {
        if self.optional {
            format!("{}->{member}", self.name)
        } else {
            format!("{}.{member}", self.name)
        }
    }

    /// The value, to index
    fn indexed(&self) -> String {
        if self.optional {
            format!("(*{})", self.name)
        } else {
            self.name.clone()
        }
    }
}

/// The declarations of the `SIZE` and `to_bytes()` of a nested table of
/// `size` bytes of only fields of fixed size, which a message written whole
/// and a vector of such tables write it with
fn fixed_table_declarations(writer: &mut CodeWriter, name: &str, size: usize) {
    writer.blank();
    cpp_doc(
        writer,
        &[format!(
            "The byte length of {} written whole: its offsets and its fields",
            article(name)
        )],
    );
    writer.line(format!("static constexpr std::size_t SIZE = {size};"));
    writer.blank();
    cpp_doc(
        writer,
        &[format!(
            "Writes the `SIZE` bytes of {}, its offsets and its fields, at `bytes_`, as its \
             parent's writer would after its offset",
            article(name)
        )],
    );
    writer.line("void to_bytes(std::uint8_t* bytes_) const noexcept;");
}

/// The body of `serialize()` or `serialize_into()` of a message that the
/// generated code writes whole: it allocates the message's length, or checks
/// that the given bytes hold it, and writes its header, its offsets, its
/// fields and the string after them at their positions. Only the string's
/// length can make it too long for its offsets, which throws the
/// `tafla::BuildError` that `TableSizer` throws, naming the string.
fn serialize_whole(
    writer: &mut CodeWriter,
    definition: &Definition,
    layout: Layout,
    whole: &Whole,
    output: Output,
) {
    let fixed_length = whole.fixed_length();
    let fields = &definition.fields[..whole.positions.len()];

    let length = allocate_whole(writer, layout, whole, output);
    if let Output::NewBytes = output {
        writer.line("std::uint8_t* const bytes_ = table_.data();");
    }
    writer.blank();

    // The header: the length, and then the version
    let mut slot = 0;
    if layout.sized {
        put_slot(writer, whole.width, slot, length);
        slot += whole.width;
    }
    if let Some(version) = layout.version {
        let version = usize::try_from(version).expect("a version fits in a usize");
        put_slot(writer, whole.width, slot, SlotValue::Constant(version));
        slot += whole.width;
    }

    // The string's offset is where its count starts, after the other fields
    put_offsets(writer, whole.width, slot, &whole.positions);
    if whole.string.is_some() {
        let string_slot = slot + whole.positions.len() * whole.width;
        put_slot(
            writer,
            whole.width,
            string_slot,
            SlotValue::Constant(whole.end),
        );
    }
    put_fields(writer, fields, &whole.positions);

    if let Some((_, field)) = whole.string {
        let string = identifier(&field.name);
        let size = format!("{string}.size()");
        put_slot(writer, whole.width, whole.end, SlotValue::Expression(&size));
        // Copied as `TableWriter` copies a string, up to 16 bytes inline, from
        // data that may be null when the string is empty
        writer.line(format!(
            "::tafla::copy_bytes({}, {string}.data(), {string}.size());",
            at_offset("bytes_", fixed_length)
        ));
    }

    writer.blank();
    match (output, length) {
        (Output::NewBytes, _) => writer.line("return table_;"),
        (Output::GivenBytes, SlotValue::Constant(length)) => {
            writer.line(format!("return {length};"));
        }
        (Output::GivenBytes, SlotValue::Expression(length)) => {
            writer.line(format!("return static_cast<std::size_t>({length});"));
        }
    }
}

/// The lines that allocate the bytes of a message written whole, `table_`,
/// or find them at the start of the given bytes, after checking that a
/// string after its fields leaves it within its offsets, and the expression
/// of its length
fn allocate_whole(
    writer: &mut CodeWriter,
    layout: Layout,
    whole: &Whole,
    output: Output,
) -> SlotValue<'static> {
    let fixed_length = whole.fixed_length();
    let Some((index, field)) = whole.string else {
        match output {
            Output::NewBytes => writer.line(format!(
                "auto table_ = ::tafla::Bytes::for_overwrite({fixed_length});"
            )),
            Output::GivenBytes => room_in_given(writer, &fixed_length.to_string()),
        }
        return SlotValue::Constant(fixed_length);
    };

    // Counted in 64 bits, as `TableSizer` counts it, which no string's
    // length wraps. The check is of the string's length against the room that
    // the fixed fields leave, which `whole()` found they fit in, rather than
    // of the sum, so that the compiler knows the sum is in range and isn't 0:
    // once `serialize()` is inlined, GCC's `-Wnull-dereference` otherwise
    // warns of the stores into no bytes that a wrapped sum would allocate.
    let string = identifier(&field.name);
    let fixed = u64::try_from(fixed_length).expect("a fixed length fits in a u64");
    let room = layout.offset_type.max_value() - fixed;
    writer.line(format!(
        "const std::uint64_t length_ = {fixed_length}U + std::uint64_t{{{string}.size()}};"
    ));
    writer.line(format!("if ({string}.size() > {room}U) [[unlikely]] {{"));
    writer.line(format!(
        "{INDENT}throw ::tafla::BuildError::too_long({index}, length_, ::tafla::OffsetType::{});",
        layout.offset_type.name()
    ));
    writer.line("}");
    match output {
        Output::NewBytes => writer.line(
            "auto table_ = ::tafla::Bytes::for_overwrite(static_cast<std::size_t>(length_));",
        ),
        Output::GivenBytes => room_in_given(writer, "static_cast<std::size_t>(length_)"),
    }
    SlotValue::Expression("length_")
}

/// The line that finds the start of the given bytes, `given_`, as
/// `bytes_`, after the runtime checks that they hold a message of `length`
/// bytes
fn room_in_given(writer: &mut CodeWriter, length: &str) {
    writer.line(format!(
        "std::uint8_t* const bytes_ = ::tafla::room_for_table(given_, {length});"
    ));
}

/// The value of a header slot, an offset or a count that the generated code
/// writes
#[derive(Clone, Copy)]
enum SlotValue<'a> {
    /// A position or a version that the generator works out
    Constant(usize),
    /// An expression of the message's length or a string's, which fits in the
    /// slot
    Expression(&'a str),
}

/// The lines that write the offsets of fields at `positions` from the
/// table's start, into its slots of `width` bytes from `first`
fn put_offsets(writer: &mut CodeWriter, width: usize, first: usize, positions: &[usize]) {
    for (index, position) in positions.iter().enumerate() {
        put_slot(
            writer,
            width,
            first + index * width,
            SlotValue::Constant(*position),
        );
    }
}

/// The line that writes a header slot, an offset or a count, `value`, in
/// `width` bytes at `position` in `bytes_`
fn put_slot(writer: &mut CodeWriter, width: usize, position: usize, value: SlotValue) {
    let slot = match width {
        1 => "std::uint8_t",
        2 => "std::uint16_t",
        _ => "std::uint32_t",
    };
    let value = match value {
        SlotValue::Constant(value) => format!("{slot}{{{value}}}"),
        SlotValue::Expression(value) => format!("static_cast<{slot}>({value})"),
    };

    if width == 1 {
        writer.line(format!("bytes_[{position}] = {value};"));
    } else {
        writer.line(format!(
            "::tafla::store_le({}, {value});",
            at_offset("bytes_", position)
        ));
    }
}

/// The lines that write fields of fixed size at their `positions` in
/// `bytes_`, from the members of the fields struct
fn put_fields(writer: &mut CodeWriter, fields: &[Field], positions: &[usize]) {
    for (field, &position) in fields.iter().zip(positions) {
        let name = identifier(&field.name);
        let at = at_offset("bytes_", position);
        match field.field_type {
            FieldType::Scalar(Scalar::Bool) => writer.line(format!(
                "bytes_[{position}] = static_cast<std::uint8_t>({name});"
            )),
            FieldType::Scalar(scalar) => writer.line(format!(
                "::tafla::store_le({at}, {});",
                as_stored(field, scalar, &name)
            )),
            FieldType::Struct(_) | FieldType::Table(_) => {
                writer.line(format!("{name}.to_bytes({at});"));
            }
            _ => unreachable!("only fields of fixed size are written whole"),
        }
    }
}

/// `value`, a scalar field's member, as the integer that stores it: an
/// enum's with a `static_cast` to its integer type, which the runtime's
/// setters and `store_le()` take, or as it is for a field of no enum
fn as_integer(field: &Field, scalar: Scalar, value: &str) -> String {
    if field.enumeration.is_some() {
        format!("static_cast<{}>({value})", scalar_type(scalar))
    } else {
        value.to_owned()
    }
}

/// `value`, a scalar field's member, as the value that `store_le()` writes: a
/// float16's `float` rounded to a `tafla::Float16`, or its integer
fn as_stored(field: &Field, scalar: Scalar, value: &str) -> String {
    if scalar == Scalar::Float16 {
        format!("::tafla::Float16({value})")
    } else {
        as_integer(field, scalar, value)
    }
}

/// An enum, as an `enum class` of its integer type, with the schema's
/// documentation of it and of each value. An enum class of a fixed type
/// holds any value of that type, so that a field of the enum reads any
/// integer, named or not, as its documentation says.
fn enum_class(writer: &mut CodeWriter, enumeration: &Enum) {
    let name = &type_name(&enumeration.name);
    let integer = scalar_type(enumeration.underlying);
    let mut docs = enumeration.docs.clone();
    if !docs.is_empty() {
        docs.push(String::new());
    }
    docs.push(format!(
        "A value of `{name}`: one that it names, or any other `{integer}`"
    ));

    cpp_doc(writer, &docs);
    writer.line(format!("enum class {name} : {integer} {{"));
    writer.indent();
    for value in &enumeration.values {
        cpp_doc(writer, &value.docs);
        writer.line(format!(
            "{} = {},",
            enumerator(&value.name),
            enumerator_value(value.value)
        ));
    }
    writer.dedent();
    writer.line("};");
}

/// An enum value's integer as a C++ expression. A literal has no sign, so
/// `int64`'s least, whose magnitude no `long long` holds, is written as
/// `INT64_MIN` is, one less than its negated greatest, and an integer beyond
/// `long long`'s greatest takes a `U`, for an unsigned type that holds it.
fn enumerator_value(value: i128) -> String {
    if value == i128::from(i64::MIN) {
        format!("{} - 1", i64::MIN + 1)
    } else if value > i128::from(i64::MAX) {
        format!("{value}U")
    } else {
        value.to_string()
    }
}

/// The definitions of a versioned message's constructor, which checks the
/// version: that it's the message's own, or within the versions that it
/// reads when it has a first version, which it then holds in `version_` when
/// the getters of the fields that later versions added need it; and of
/// `version_of()`
fn version_definitions(writer: &mut CodeWriter, class: &str, layout: Layout, holds_version: bool) {
    writer.blank();
    let version = if holds_version {
        // Broken before the initializers when it's too long, as clang-format
        // breaks it
        let signature = format!("inline {class}::{class}(std::span<const std::uint8_t> bytes)");
        let initializers = ": bytes_(bytes), version_(version_of(bytes)) {";
        if signature.len() + 1 + initializers.len() <= WIDTH {
            writer.line(format!("{signature} {initializers}"));
        } else {
            writer.line(signature);
            writer.line(format!("{INDENT}{initializers}"));
        }
        writer.indent();
        "version_"
    } else {
        writer.line(format!(
            "inline {class}::{class}(std::span<const std::uint8_t> bytes) : bytes_(bytes) {{"
        ));
        writer.indent();
        writer.line("const auto version = version_of(bytes);");
        "version"
    };

    if layout.since.is_some() {
        writer.line(format!(
            "if ({version} < FIRST_VERSION || {version} > FORMAT_VERSION) {{"
        ));
        writer.line(format!(
            "{INDENT}throw ::tafla::DecodeError::unsupported_version({version}, FIRST_VERSION, FORMAT_VERSION);"
        ));
    } else {
        writer.line("if (version != FORMAT_VERSION) {");
        writer.line(format!(
            "{INDENT}throw ::tafla::DecodeError::unsupported_version(version, FORMAT_VERSION);"
        ));
    }
    writer.line("}");
    writer.dedent();
    writer.line("}");
    writer.blank();
    writer.line(format!(
        "inline std::uint32_t {class}::version_of(std::span<const std::uint8_t> bytes) {{"
    ));
    writer.line(format!(
        "{INDENT}return ::tafla::TableReader(bytes, LAYOUT).version();"
    ));
    writer.line("}");
}

/// A struct's `read()`, which checks that the bytes hold it
fn struct_read(writer: &mut CodeWriter, name: &str) {
    cpp_doc(
        writer,
        &[format!(
            "Reads {} from the start of `bytes`, or throws a `tafla::DecodeError` if they're \
             shorter than `SIZE`",
            article(name)
        )],
    );
    writer.line(format!(
        "[[nodiscard]] static {name} read(std::span<const std::uint8_t> bytes) {{"
    ));
    writer.indent();
    writer.line("if (bytes.size() < SIZE) {");
    writer.line(format!(
        "{INDENT}throw ::tafla::DecodeError::out_of_range(0, SIZE, bytes.size());"
    ));
    writer.line("}");
    writer.line("return from_bytes(bytes.data());");
    writer.dedent();
    writer.line("}");
    writer.blank();
}

/// A struct's `array_to_bytes()`, which writes an array's structs
fn struct_array_to_bytes(writer: &mut CodeWriter, name: &str) {
    cpp_doc(
        writer,
        &[format!(
            "Writes `{name}`s one after another, as an array of them holds them"
        )],
    );
    writer.line(format!(
        "[[nodiscard]] static std::vector<std::uint8_t> array_to_bytes(std::span<const {name}> items) {{"
    ));
    writer.indent();
    writer.line("std::vector<std::uint8_t> bytes(items.size() * SIZE);");
    writer.line("for (std::size_t index = 0; index < items.size(); ++index) {");
    writer.line(format!(
        "{INDENT}items[index].to_bytes(bytes.data() + index * SIZE);"
    ));
    writer.line("}");
    writer.line("return bytes;");
    writer.dedent();
    writer.line("}");
    writer.blank();
}

/// The views of the items of vectors and arrays of structs, as aliases of the
/// runtime's views, which read the items when they're asked for, when the
/// items are complete
fn view_aliases(writer: &mut CodeWriter, schema: &Schema) {
    for (index, definition) in schema.definitions.iter().enumerate() {
        if !schema.is_item(index) {
            continue;
        }

        writer.blank();
        let name = &type_name(&definition.name);
        if definition.is_struct() {
            cpp_doc(
                writer,
                &[format!(
                    "An array of `{name}`s, which reads each struct when it's asked for"
                )],
            );
            writer.line(format!("using {name}Array = ::tafla::StructArray<{name}>;"));
        } else {
            cpp_doc(
                writer,
                &[format!(
                    "A vector of `{name}`s, which reads each item when it's asked for"
                )],
            );
            writer.line(format!(
                "using {name}Vector = ::tafla::TableVector<{name}>;"
            ));
        }
    }
}

/// Whether each definition is a table that can hold itself, through vectors
/// and nested tables, which a vector of its own type, or of a table that
/// nests it, makes it
fn recursive_tables(schema: &Schema) -> Vec<bool> {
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

    // Counted once, so that a schema of many definitions takes linear time
    let mut sizes = vec![0_usize; schema.definitions.len()];
    for &component in &components {
        sizes[component] += 1;
    }

    (0..schema.definitions.len())
        .map(|index| {
            sizes[components[index]] > 1
                || tables(schema.definition(index)).any(|nested| nested == index)
        })
        .collect()
}

/// Whether each table's `size()` and `write()` are forced inline into their
/// parent's: those of a table that doesn't hold itself, whose code, with
/// that of the tables that it inlines in turn, writes at most
/// [`INLINE_FIELDS`] fields. The code of a function that's forced inline is
/// then at most that long, wherever it's inlined, and the code of the
/// others is that of their own fields, with that of the tables they inline,
/// so that the code of a schema grows linearly with its definitions.
fn inlined_tables(schema: &Schema, recursive: &[bool]) -> Vec<bool> {
    let nested = |index: usize| {
        schema
            .definition(index)
            .fields
            .iter()
            .filter_map(|field| match field.field_type {
                FieldType::Table(nested) | FieldType::Vector(nested) => Some(nested),
                _ => None,
            })
    };

    // The fields that each table's functions write, counted after those of
    // the tables nested in it, which, but for tables that hold themselves,
    // nest without cycles. A stack, rather than recursion, visits them,
    // since vectors may nest tables arbitrarily deep.
    let mut fields: Vec<Option<usize>> = vec![None; schema.definitions.len()];
    for root in 0..schema.definitions.len() {
        let mut stack = vec![(root, false)];
        while let Some((index, counted_nested)) = stack.pop() {
            if fields[index].is_some() || recursive[index] {
                continue;
            }
            if !counted_nested {
                stack.push((index, true));
                stack.extend(nested(index).map(|table| (table, false)));
                continue;
            }

            let written = schema
                .definition(index)
                .fields
                .iter()
                .map(|field| match field.field_type {
                    FieldType::Table(table) | FieldType::Vector(table) => match fields[table] {
                        Some(inlined) if inlined <= INLINE_FIELDS => inlined.saturating_add(1),
                        _ => 1,
                    },
                    _ => 1,
                })
                .fold(0, usize::saturating_add);
            fields[index] = Some(written);
        }
    }

    fields
        .iter()
        .map(|written| written.is_some_and(|written| written <= INLINE_FIELDS))
        .collect()
}

/// The definitions that `selected` selects, each after those that it holds
/// in place: the tables nested in a table, whose fields structs hold theirs,
/// and the structs in a struct. Otherwise they keep the schema's order.
/// Neither nests itself, and both nest at most 64 deep, which the checker
/// ensures, so the search ends soon.
fn nesting_order(schema: &Schema, selected: impl Fn(&Definition) -> bool) -> Vec<usize> {
    fn visit(schema: &Schema, index: usize, visited: &mut [bool], order: &mut Vec<usize>) {
        if visited[index] {
            return;
        }
        visited[index] = true;

        for field in &schema.definition(index).fields {
            if let FieldType::Table(nested) | FieldType::Struct(nested) = field.field_type {
                visit(schema, nested, visited, order);
            }
        }
        order.push(index);
    }

    let mut visited = vec![false; schema.definitions.len()];
    let mut order = Vec::new();
    for (index, definition) in schema.definitions.iter().enumerate() {
        if selected(definition) {
            visit(schema, index, &mut visited, &mut order);
        }
    }

    order.retain(|&index| selected(schema.definition(index)));
    order
}

/// The namespace of a schema's file name, or of one of `--package`'s names,
/// which takes a `_` for each run of characters other than ASCII letters and
/// digits, and starts with `schema_` when it doesn't start with a letter,
/// since C++ reserves names that start with `_` and have `__`
fn namespace_of(stem: &str) -> String {
    let mut name = String::with_capacity(stem.len());
    for character in stem.chars() {
        if character.is_ascii_alphanumeric() {
            name.push(character);
        } else if !name.ends_with('_') {
            name.push('_');
        }
    }

    if !name.starts_with(|character: char| character.is_ascii_alphabetic()) {
        name = format!("schema_{}", name.trim_start_matches('_'));
    }
    namespace_name(&name)
}

/// One of a namespace's names, with a `_` after a keyword, a macro or a
/// namespace that the generated code names
fn namespace_name(name: &str) -> String {
    if NAMESPACES.contains(&name) {
        format!("{name}_")
    } else {
        type_name(&identifier(name))
    }
}

/// `declaration = value;`, broken after the `=` when it doesn't fit, as
/// clang-format breaks it
fn assignment(writer: &mut CodeWriter, declaration: &str, value: &str) {
    let line = format!("{declaration} = {value};");
    if writer.indentation() + line.len() <= WIDTH {
        writer.line(line);
        return;
    }

    writer.line(format!("{declaration} ="));
    writer.line(format!("{INDENT}{value};"));
}

/// A C++ expression of the message's layout, whose version is the class's
/// `FORMAT_VERSION`
fn layout_expression(layout: Layout) -> String {
    let mut expression = "::tafla::TableLayout()".to_owned();
    if layout.sized {
        expression.push_str(".sized()");
    }
    if layout.version.is_some() {
        expression.push_str(".with_version(FORMAT_VERSION)");
    }
    match layout.offset_type {
        OffsetType::Uint8 => expression.push_str(".with_offset_type(::tafla::OffsetType::uint8)"),
        OffsetType::Uint16 => expression.push_str(".with_offset_type(::tafla::OffsetType::uint16)"),
        OffsetType::Uint32 => {}
    }
    expression
}

/// `bytes` at `offset` from their start
fn at_offset(bytes: &str, offset: usize) -> String {
    if offset == 0 {
        bytes.to_owned()
    } else {
        format!("{bytes} + {offset}")
    }
}

/// A Doxygen comment of a declaration's documentation. Its text outside
/// Markdown's code spans escapes the characters that start Doxygen's commands
/// and HTML, and `*/` is written as an HTML entity so that it doesn't end the
/// comment. A block comment ends where it says, whatever its lines end with,
/// where a line comment that ends with `\` would continue on the next line.
fn cpp_doc(writer: &mut CodeWriter, docs: &[String]) {
    let lines: Vec<String> = docs
        .iter()
        .map(|line| comment_text(&escape_outside_code_spans(line, doxygen_text)))
        .collect();

    match lines.as_slice() {
        [] => {}
        [line] if writer.indentation() + line.chars().count() + 7 <= WIDTH => {
            writer.line(format!("/** {line} */"));
        }
        lines => {
            writer.line("/**");
            for line in lines {
                for wrapped in wrap(line, WIDTH - 3 - writer.indentation()) {
                    writer.line(format!(" * {wrapped}").trim_end());
                }
            }
            writer.line(" */");
        }
    }
}

/// Breaks a line of a comment at spaces into lines of at most `width`
/// characters, as clang-format reflows comments, but for words longer than
/// that
fn wrap(line: &str, width: usize) -> Vec<String> {
    if line.chars().count() <= width {
        return vec![line.to_owned()];
    }

    let mut lines = Vec::new();
    let mut current = String::new();
    for word in line.split(' ') {
        let length = current.chars().count() + 1 + word.chars().count();
        if !current.is_empty() && length > width {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    lines.push(current);
    lines
}

/// Text that Doxygen reads as it's written: `\` and `@` start its commands,
/// and `<` and `&` its HTML
fn doxygen_text(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\\' | '@' | '<' | '>' | '&') {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

fn identifier(name: &str) -> String {
    if KEYWORDS.contains(&name) || MACROS.contains(&name) || MEMBERS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_owned()
    }
}

/// An enum's value, with a `_` after a keyword or a macro, as a field's
/// name takes. An enum class declares nothing beside its values, so they
/// keep the names of the members that the generated code declares.
fn enumerator(name: &str) -> String {
    if KEYWORDS.contains(&name) || MACROS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_owned()
    }
}

/// A definition's name, with a `_` after a macro's, which the names of its
/// fields struct and views start with too
fn type_name(name: &str) -> String {
    if TYPE_MACROS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_owned()
    }
}

/// "a `Name`" or "an `Name`"
fn article(name: &str) -> String {
    format!("{} `{name}`", indefinite_article(name))
}

const fn scalar_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "bool",
        Scalar::Int8 => "std::int8_t",
        Scalar::Uint8 => "std::uint8_t",
        Scalar::Int16 => "std::int16_t",
        Scalar::Uint16 => "std::uint16_t",
        Scalar::Int32 => "std::int32_t",
        Scalar::Uint32 => "std::uint32_t",
        Scalar::Int64 => "std::int64_t",
        Scalar::Uint64 => "std::uint64_t",
        // A float16 is a `float` as it's set and read, and only arrays and
        // the code that writes its bits use `tafla::Float16`
        Scalar::Float16 | Scalar::Float32 => "float",
        Scalar::Float64 => "double",
    }
}

/// The type of an array's elements, which its view reads in place: a
/// float16's `tafla::Float16`, or the scalar's type
const fn element_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Float16 => "::tafla::Float16",
        _ => scalar_type(scalar),
    }
}

/// The runtime's `Alignment` of `bytes`
fn alignment(bytes: u8) -> &'static str {
    match bytes {
        1 => "::tafla::Alignment::one",
        2 => "::tafla::Alignment::two",
        4 => "::tafla::Alignment::four",
        _ => "::tafla::Alignment::eight",
    }
}

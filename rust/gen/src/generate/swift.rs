//! Swift for `Tafla`. Messages and tables are nonescapable views of their
//! bytes, whose throwing getters read fields lazily, and vectors and arrays of
//! structs views that read each item when it's asked for, as the runtime's
//! `StringVector` reads each string of a vector of strings; they're written
//! from structs of their fields, which a `TableSizer` sizes and a
//! `TableWriter` writes, nested tables in place. Structs are plain structs
//! read and written at fixed offsets.
//!
//! The views' lifetimes depend on their bytes', which Swift 6.2 to 6.4
//! declare with the experimental feature `Lifetimes` and `@_lifetime`, so the
//! target that holds the generated code enables the feature, as the runtime's
//! does. Code that uses the views needs nothing.
//!
//! What reads is `@inlinable`, as the runtime's getters are, and the views'
//! stored properties are `@usableFromInline`: the package manager's release
//! build optimizes each module on its own, so that otherwise each getter of
//! each item would be a call into the generated module. The getters, a
//! versioned message's initializer and a vector's subscript are
//! `@inline(__always)` too, as the runtime's reads are: the optimizer judges
//! a getter by its size before the caller's layout folds its offset type's
//! switches away, and left the getters out of line once the runtime's reads
//! were inlined into them. The views and
//! structs are `@frozen`, so that a module built with library evolution, as a
//! binary framework is, can still set their stored properties in an
//! inlinable initializer. That commits them to those properties: a view's
//! bytes, a table's position in them, and a struct's fields, which the format
//! fixes. A message's `serialize()` isn't inlinable: the optimizer doesn't
//! inline it into its caller, which then calls the same code. Nested tables'
//! `write(to:)` is forced inline into their parent's, as the writer's methods
//! are, so that the root's layout, a constant in its `serialize()`, is the
//! layout of the tables nested in it too: out of line, each nested table
//! loads the writer's offset type and switches on it at each field. So is the
//! `add(to:)` of a variable-size vector item and the tables nested in it,
//! which its parent calls for each item. The `add(to:)` of a table that's sized
//! once is left to the optimizer: forced inline, that of a document's columns
//! made its `serialize()` some 5% slower, though shorter, in the time of the
//! runtime's array writes that followed it, before such tables were reserved
//! whole, as below. A table sized per item has its `add(to:)` forced inline
//! where it's nested once too. A table that holds itself, or whose code with
//! that of the tables inlined into it writes many fields, is left to the
//! optimizer, as C++'s are.
//!
//! A message's `layout` is an inlinable computed property, which builds the
//! layout in the code that reads with it, as the runtime's
//! `TableLayout.default` is. A caller reaches a `static let` of another
//! module through an accessor that it can't see into, and the getters inlined
//! into it would then load the layout's offset type from memory and switch on
//! it at each field, rather than know it. For the same reason a view holds
//! its bytes rather than a reader, and each getter makes the reader of its
//! type's layout: a function that takes a view as a parameter, as a caller's
//! helper that reads an item does, would otherwise load the stored reader's
//! layout and switch on it at each read, and then grow too large to inline
//! into its loop. Each nested table has its own constant offset type.
//!
//! An enum is a `RawRepresentable` struct of its integer, whose values are
//! inlinable computed static properties, for the same reason, so that a value
//! is a constant in the code that names it. Its initializer takes any
//! integer, so a field of the enum reads any integer of its type, named or
//! not, as the integer, wrapped where it's read and unwrapped where it's
//! written. An array of an enum is an array of its integer type, which is how
//! the bytes hold it.
//!
//! A field that may be missing, optional or added `since` a version, reads as
//! `nil`, the views of its bytes too, since `Optional` holds a nonescapable
//! view and keeps its lifetime, or as a scalar's default, with `has<Field>`.
//! For a vector of tables of fixed size, the sizer counts all the items
//! at once. The writer reserves each item's bytes as for a struct, and
//! stores its offsets and fields where the schema fixes them. A nested table
//! whose fields of fixed size, if any, are followed only by arrays of numbers
//! whose padding the schema fixes, an [`ArrayTail`], is reserved whole too,
//! and its arrays stored one after another: through the writer, each array
//! took a call that padded it, checked its room and switched on the offset
//! type. Such a table has any offset type: the offsets and counts stored are
//! as wide as its own, and the sizer checks its length against that type
//! where a parent has another. Other tables go through the sizer and the
//! writer field by field.

use super::fixed::{ArrayTail, FixedPrefix, FixedSizes, TailArray};
use super::inlining::{in_vector_items, inlined_tables, with_nested_tables};
use super::prose::{FORMAT_VERSION_DOC, indefinite_article, length_error};
use super::writer::{CodeWriter, Style, call, text};
use super::{GeneratedFile, Options};
use crate::model::{
    Added, Definition, Enum, Field, FieldType, ItemBounds, Kind, Layout, OffsetType, Scalar,
    ScalarValue, Schema, VersionCheck,
};
use crate::naming::camel_case;

/// The runtime's module, unless [`Options::runtime`] names another
const RUNTIME: &str = "Tafla";

/// swift-format's configuration in `swift/.swift-format`, whose line length
/// is 120. It keeps a call or a declaration broken before each argument and
/// its closing parenthesis, which is how a line that doesn't fit is broken.
const STYLE: Style = Style {
    width: 120,
    indent: "    ",
    trailing_comma: false,
    hug_arguments: false,
    max_arguments_width: None,
};

/// The keywords that a declaration's name can't be, which names take in
/// backticks, as Swift escapes them, but for `self`, which `MEMBERS` lists:
/// those of declarations, statements, expressions and types. Others are
/// keywords only where the grammar expects them.
const KEYWORDS: [&str; 55] = [
    "as",
    "associatedtype",
    "await",
    "borrowing",
    "break",
    "case",
    "catch",
    "class",
    "consuming",
    "continue",
    "default",
    "defer",
    "deinit",
    "do",
    "else",
    "enum",
    "extension",
    "fallthrough",
    "false",
    "fileprivate",
    "for",
    "func",
    "guard",
    "if",
    "import",
    "in",
    "init",
    "inout",
    "internal",
    "is",
    "let",
    "nil",
    "nonisolated",
    "open",
    "operator",
    "precedencegroup",
    "private",
    "protocol",
    "public",
    "repeat",
    "rethrows",
    "return",
    "static",
    "struct",
    "subscript",
    "super",
    "switch",
    "throw",
    "throws",
    "true",
    "try",
    "typealias",
    "var",
    "where",
    "while",
];

/// The names that fields take a `_` after: `serialize()` of fields structs
/// and structs, which a property of its name clashes with, and `self`, which
/// an initializer's parameter of its name would hide, even in backticks. The
/// properties of messages and tables, `_bytes`, `_position` and `_reader`,
/// start with a `_`, which no field does.
const MEMBERS: [&str; 2] = ["self", "serialize"];

pub fn generate(
    schema: &Schema,
    stem: &str,
    header: &str,
    options: &Options,
) -> Vec<GeneratedFile> {
    let runtime = options.runtime.as_deref().unwrap_or(RUNTIME);
    let fixed = FixedSizes::new(schema, MAX_LAID_OUT);
    // A fixed-size item has a separate writer that isn't forced inline,
    // and its vector is sized in one call.
    let per_item = |index| fixed.table(index).is_none();
    let generator = Generator {
        schema,
        inlined: inlined_tables(schema, INLINE_FIELDS, per_item),
        sized_per_item: in_vector_items(schema, per_item),
        written_at_offsets: written_at_offsets(schema, &fixed),
        fixed,
    };

    let mut writer = CodeWriter::new(STYLE.indent);
    writer.line(format!("// {header}"));
    // A schema without definitions imports nothing, since enums need only the
    // standard library
    if !schema.definitions.is_empty() {
        writer.blank();
        writer.line(format!("import {runtime}"));
    }

    for enumeration in &schema.enums {
        writer.blank();
        enumeration_struct(&mut writer, enumeration);
    }

    for (index, definition) in schema.definitions.iter().enumerate() {
        writer.blank();
        match definition.kind {
            Kind::Message(layout) => generator.message(&mut writer, definition, layout),
            Kind::Table(_) => generator.table(&mut writer, definition),
            Kind::Struct(_) => generator.structure(&mut writer, index),
        }
        if !definition.is_struct() {
            writer.blank();
            generator.fields_struct(&mut writer, index);
        }

        if schema.is_item(index) {
            writer.blank();
            if definition.is_struct() {
                struct_array_view(&mut writer, definition);
            } else {
                vector_view(&mut writer, definition, schema.item_bounds(index));
            }
        }
    }

    vec![GeneratedFile {
        path: format!("{stem}.swift"),
        contents: writer.finish(),
    }]
}

/// The most fields that a table's `add(to:)` and `write(to:)` write, with
/// those of the tables nested in it that they inline, for them to be inlined
/// into their parent's in turn, as [`inlined_tables()`] describes. Fewer than
/// C++'s, since a field takes some 50 to 90 instructions with the writer's
/// checks: Swift 6.4 compiled the code of `cpp/tests/nesting.tafla`, when it
/// nested tables 64 deep, in 174 s
/// with C++'s 64, in 82 s with 16 and in 45 s with 8, against 32 s with no
/// table forced inline.
const INLINE_FIELDS: usize = 8;

/// The longest table, or part of one before its arrays' elements, that the
/// generated code lays out itself, whose positions an `Int` holds on a 32-bit
/// host too
const MAX_LAID_OUT: usize = i32::MAX as usize;

struct Generator<'a> {
    schema: &'a Schema,
    /// Whether each table's `write(to:)` is forced inline into its parent's,
    /// by its index
    inlined: Vec<bool>,
    /// Whether each table's parent sizes it for each item of a vector, so that
    /// its `add(to:)` is forced inline too if its `write(to:)` is
    sized_per_item: Vec<bool>,
    /// Whether each table needs a writer at fixed offsets, and each struct's
    /// is called by inlined code, as [`written_at_offsets()`] finds
    written_at_offsets: Vec<bool>,
    /// Table sizes that fit a Swift `Int` even on 32-bit hosts
    fixed: FixedSizes,
}

/// How a getter reads its field
enum Read {
    /// In one expression of the field's position, which the runtime's
    /// getter reads at
    Expression(String),
    /// From `field`, the field's position, in a statement after the one that
    /// finds it
    FromPosition(String),
}

impl Generator<'_> {
    fn message(&self, writer: &mut CodeWriter, definition: &Definition, layout: Layout) {
        let name = &definition.name;

        swift_doc(writer, &definition.docs);
        writer.line("@frozen");
        writer.open(format!("public struct {name}: ~Escapable {{"));
        if let Some(version) = layout.version {
            swift_doc(writer, &[FORMAT_VERSION_DOC]);
            writer.line(format!(
                "public static let formatVersion: UInt32 = {version}"
            ));
            writer.blank();
        }
        if let Some(since) = layout.since {
            swift_doc(
                writer,
                &[
                    "The first version of the format that the initializer reads. The getters of the fields that",
                    "later versions added return `nil`, or a scalar's default, for a table of an earlier version.",
                ],
            );
            writer.line(format!("public static let firstVersion: UInt32 = {since}"));
            writer.blank();
        }
        swift_doc(
            writer,
            &[format!(
                "The layout that {} is written and read in",
                article(name)
            )],
        );
        writer.line("@inlinable");
        writer.line(format!(
            "public static var layout: TableLayout {{ {} }}",
            layout_expression(layout)
        ));
        writer.blank();
        writer.line("@usableFromInline");
        writer.line("let _bytes: RawSpan");
        let holds_version = definition.holds_version();
        if holds_version {
            swift_doc(
                writer,
                &["The version that the header carries, from `firstVersion` to `formatVersion`"],
            );
            writer.line("@usableFromInline");
            writer.line("let _version: UInt32");
        }
        writer.blank();

        if layout.version.is_some() {
            versioned_initializer(writer, name, layout, holds_version);
            writer.blank();

            swift_doc(
                writer,
                &[
                    "Returns the format version in the header of `bytes`, without checking it, so that an",
                    "application can choose the reader of that version.",
                    "",
                    "Throws a `DecodeError` if the header doesn't fit in `bytes`.",
                ],
            );
            writer.line("@inlinable");
            writer.open(
                "public static func version(of bytes: RawSpan) throws(DecodeError) -> UInt32 {",
            );
            let width = layout.offset_type.name();
            let position = layout.version_position();
            let read = format!("TableReader(bytes, layout: Self.layout).{width}(at: {position})");
            if layout.offset_type == OffsetType::Uint32 {
                writer.line(format!("try {read}"));
            } else {
                writer.line(format!("try UInt32({read})"));
            }
            writer.close("}");
        } else {
            swift_doc(
                writer,
                &[format!(
                    "Reads {} from `bytes`, which it can't outlive",
                    article(name)
                )],
            );
            writer.line("@inlinable");
            writer.line("@_lifetime(copy bytes)");
            writer.open("public init(_ bytes: RawSpan) {");
            writer.line("_bytes = bytes");
            writer.close("}");
        }

        writer.blank();
        reader_property(
            writer,
            "TableReader(_bytes, layout: Self.layout)",
            "The reader of the bytes in `layout`, made where a getter is inlined",
        );
        self.getters(writer, definition, true);
        writer.close("}");
    }

    fn table(&self, writer: &mut CodeWriter, definition: &Definition) {
        swift_doc(writer, &definition.docs);
        writer.line("@frozen");
        writer.open(format!("public struct {}: ~Escapable {{", definition.name));
        writer.line("@usableFromInline");
        writer.line("let _bytes: RawSpan");
        writer.line("@usableFromInline");
        writer.line("let _position: Int");
        writer.blank();

        swift_doc(
            writer,
            &["Reads the table at `position` in `bytes`, as its parent's getter finds it"],
        );
        writer.line("@inlinable");
        writer.line("@_lifetime(copy bytes)");
        writer.open("init(bytes: RawSpan, position: Int) {");
        writer.line("_bytes = bytes");
        writer.line("_position = position");
        writer.close("}");

        writer.blank();
        let offsets = definition.offset_type();
        if offsets == OffsetType::Uint32 {
            reader_property(
                writer,
                "TableReader(_bytes)",
                "The reader of the bytes in the default layout, made where a getter is inlined",
            );
        } else {
            let layout = layout_expression(Layout::nested(offsets));
            reader_property(
                writer,
                &format!("TableReader(_bytes, layout: {layout})"),
                "The reader of the table's bytes, made where a getter is inlined",
            );
        }
        self.getters(writer, definition, false);
        writer.close("}");
    }

    /// A getter of each field, which reads it from the bytes, of the root
    /// table or of a table nested at `position`
    fn getters(&self, writer: &mut CodeWriter, definition: &Definition, root: bool) {
        for (index, field) in definition.fields.iter().enumerate() {
            writer.blank();

            let position = if root {
                format!("_reader.rootOffset({index})")
            } else {
                format!("_reader.fieldOffset({index}, inTableAt: _position)")
            };
            let (value_type, read) = self.read(field, &position);
            // Views of the bytes depend on the reader's
            let is_view = matches!(
                field.field_type,
                FieldType::Array(_)
                    | FieldType::StructArray(_)
                    | FieldType::Table(_)
                    | FieldType::Vector(_)
                    | FieldType::StringVector
            );

            // A scalar that may be missing returns its default, and every
            // other field that may be missing `nil`
            let default = match field.field_type {
                FieldType::Scalar(_) if field.may_be_missing() => field
                    .default
                    .map(|value| self.scalar_value(field, swift_literal(value))),
                _ => None,
            };
            let returned = if field.may_be_missing() && default.is_none() {
                format!("{value_type}?")
            } else {
                value_type
            };

            let mut docs = field.docs.clone();
            if let Some(default) = &default {
                if !docs.is_empty() {
                    docs.push(String::new());
                }
                docs.push(format!(
                    "`{default}` when the table doesn't hold it, as `{}` tells.",
                    presence_identifier(field)
                ));
            }
            if !docs.is_empty() {
                docs.push(String::new());
            }
            docs.extend(self.getter_docs(field.field_type));
            swift_doc(writer, &docs);

            writer.line("@inlinable");
            writer.line("@inline(__always)");
            writer.open(format!(
                "public var {}: {returned} {{",
                identifier(&field.name)
            ));
            if is_view {
                writer.line("@_lifetime(copy self)");
            }
            if field.may_be_missing() {
                writer.open("get throws(DecodeError) {");
                let missing = default.as_deref().unwrap_or("nil");
                self.missing_read(writer, definition, index, &position, missing);
                writer.close("}");
            } else {
                match read {
                    // On a line of its own where it's too long for the
                    // getter's, as a field of an enum with a long name is
                    Read::Expression(expression) => {
                        let getter = format!("get throws(DecodeError) {{ {expression} }}");
                        if writer.fits(&STYLE, &getter) {
                            writer.line(getter);
                        } else {
                            writer.open("get throws(DecodeError) {");
                            writer.line(expression);
                            writer.close("}");
                        }
                    }
                    Read::FromPosition(statement) => {
                        writer.open("get throws(DecodeError) {");
                        writer.line(format!("let field = try {position}"));
                        writer.line(format!("return {statement}"));
                        writer.close("}");
                    }
                }
            }
            writer.close("}");

            if default.is_some() {
                writer.blank();
                presence_property(writer, definition, index, &position);
            }
        }
    }

    /// The body of the getter of field `index`, which may be missing, at
    /// `position`: the checks that return `missing` when the table doesn't
    /// hold it, which [`Definition::presence()`] describes, and then the read
    /// of its value at its offset
    fn missing_read(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        index: usize,
        position: &str,
        missing: &str,
    ) {
        let field = &definition.fields[index];
        let presence = definition.presence(index);

        if let Some(added) = presence.added {
            let present = since_condition(added, definition.layout().is_some());
            writer.open(format!("guard {present} else {{"));
            writer.line(format!("return {missing}"));
            writer.close("}");
            writer.blank();
        }

        // A field that a later version added, but that every table of that
        // version holds, is read as a required field is
        if !presence.checks_offset {
            match self.read(field, position).1 {
                Read::Expression(expression) => writer.line(format!("return {expression}")),
                Read::FromPosition(statement) => {
                    writer.line(format!("let field = try {position}"));
                    writer.line(format!("return {statement}"));
                }
            }
            return;
        }

        writer.line(format!("let field = try {position}"));
        writer.open(format!(
            "guard field != {} else {{",
            absent_offset(definition)
        ));
        writer.line(format!("return {missing}"));
        writer.close("}");
        writer.blank();

        let (Read::Expression(read) | Read::FromPosition(read)) = self.read(field, "field").1;
        writer.line(format!("return {read}"));
    }

    /// The type that a getter returns, and how it reads its field at
    /// `position`
    fn read(&self, field: &Field, position: &str) -> (String, Read) {
        match field.field_type {
            // A view of the strings, which reads each one when it's asked for
            FieldType::StringVector => (
                "StringVector".to_owned(),
                Read::Expression(format!("try _reader.stringVector(at: {position})")),
            ),
            FieldType::Scalar(Scalar::Bool) => (
                "Bool".to_owned(),
                Read::Expression(format!("try _reader.uint8(at: {position}) != 0")),
            ),
            FieldType::Scalar(scalar) => {
                let integer = format!("_reader.{}(at: {position})", scalar.name());
                (
                    self.scalar_type(field, scalar).to_owned(),
                    Read::Expression(format!("try {}", self.scalar_value(field, integer))),
                )
            }
            // An array of bools as its bytes in place, as a `uint8` array,
            // since a byte other than 0 and 1 isn't a `Bool`, and of float16s
            // as their bits, which `Float(_:)` widens
            FieldType::Array(scalar) => (
                format!("ArrayView<{}>", element_type(scalar)),
                Read::Expression(format!(
                    "try _reader.{}Array(at: {position})",
                    scalar.stored().name()
                )),
            ),
            FieldType::String => (
                "String".to_owned(),
                Read::Expression(format!("try _reader.string(at: {position})")),
            ),
            FieldType::Struct(index) => {
                let name = &self.schema.definition(index).name;
                (
                    name.clone(),
                    Read::FromPosition(format!(
                        "try {name}(_reader.struct(at: field, size: {name}.size), at: 0)"
                    )),
                )
            }
            FieldType::StructArray(index) => {
                let name = &self.schema.definition(index).name;
                (
                    format!("{name}Array"),
                    Read::FromPosition(format!(
                        "try {name}Array(_reader.structArray(at: field, size: {name}.size))"
                    )),
                )
            }
            FieldType::Table(index) => {
                let name = &self.schema.definition(index).name;
                (
                    name.clone(),
                    Read::FromPosition(format!("{name}(bytes: _bytes, position: field)")),
                )
            }
            FieldType::Vector(index) => {
                let name = &self.schema.definition(index).name;
                (
                    format!("{name}Vector"),
                    Read::FromPosition(format!("try {name}Vector(_reader.vector(at: field))")),
                )
            }
        }
    }

    /// What a getter throws, and what its view reads later
    fn getter_docs(&self, field_type: FieldType) -> Vec<String> {
        match field_type {
            FieldType::Vector(index) => vec![
                format!(
                    "A view of the items, which reads each `{}` when it's asked for, and throws then if",
                    self.schema.definition(index).name
                ),
                "its bytes are corrupt.".to_owned(),
                String::new(),
                "Throws a `DecodeError` if the field, or the vector's count or the ends of its items, lie"
                    .to_owned(),
                "outside the bytes.".to_owned(),
            ],
            FieldType::StructArray(index) => vec![
                format!(
                    "A view of the structs, which reads each `{}` when it's asked for.",
                    self.schema.definition(index).name
                ),
                String::new(),
                "Throws a `DecodeError` if the field, or its structs, lie outside the bytes.".to_owned(),
            ],
            FieldType::Array(Scalar::Bool) => vec![
                "A byte for each bool, which is true where it isn't 0.".to_owned(),
                String::new(),
                "Throws a `DecodeError` if the field lies outside the bytes.".to_owned(),
            ],
            FieldType::Array(Scalar::Float16) => vec![
                "The float16s in place, each of which `Float(_:)` widens.".to_owned(),
                String::new(),
                "Throws a `DecodeError` if the field lies outside the bytes.".to_owned(),
            ],
            FieldType::StringVector => vec![
                "A view of the strings, which reads each string when it's asked for, and throws then if"
                    .to_owned(),
                "its bytes are corrupt or aren't valid UTF-8; `Array(_:)` reads every string.".to_owned(),
                String::new(),
                "Throws a `DecodeError` if the field, or the vector's count or the ends of its strings,"
                    .to_owned(),
                "lie outside the bytes.".to_owned(),
            ],
            _ => vec!["Throws a `DecodeError` if the field lies outside the bytes.".to_owned()],
        }
    }

    /// A struct of the values that write a message or a table, with the
    /// methods that write them
    fn fields_struct(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;

        swift_doc(
            writer,
            &[format!("The fields of {}, to write", article(name))],
        );
        writer.open(format!("public struct {name}Fields: Hashable, Sendable {{"));
        if definition.is_table() {
            swift_doc(
                writer,
                &[
                    format!(
                        "The alignment that a parent pads {} to: the largest alignment of its arrays",
                        article(name)
                    ),
                    "and nested tables, or 1".to_owned(),
                ],
            );
            writer.line(format!(
                "public static let alignment: Alignment = {}",
                alignment(self.schema.table_alignment(index))
            ));
            writer.blank();
        }
        self.properties(writer, &definition.fields);
        writer.blank();
        self.initializer(writer, &definition.fields);
        writer.blank();

        match definition.kind {
            Kind::Message(layout) => self.serialize(writer, definition, layout),
            Kind::Table(_) => self.size_and_write(writer, index),
            Kind::Struct(_) => unreachable!("structs are written by their own methods"),
        }
        writer.close("}");
    }

    /// The stored properties of a fields struct or a struct
    fn properties(&self, writer: &mut CodeWriter, fields: &[Field]) {
        for field in fields {
            swift_doc(writer, &field.docs);
            writer.line(format!(
                "public var {}: {}",
                identifier(&field.name),
                self.property_type(field)
            ));
        }
    }

    /// The memberwise initializer, which a public struct declares itself,
    /// since Swift's own is internal. An optional field's parameter defaults
    /// to `nil`, which leaves the field out.
    fn initializer(&self, writer: &mut CodeWriter, fields: &[Field]) {
        let parameters = fields
            .iter()
            .map(|field| {
                let default = if field.optional { " = nil" } else { "" };
                text(format!(
                    "{}: {}{default}",
                    identifier(&field.name),
                    self.property_type(field)
                ))
            })
            .collect();
        writer.statement(&STYLE, "public ", &call("init", parameters), " {");
        writer.indent();
        for field in fields {
            let name = identifier(&field.name);
            writer.line(format!("self.{name} = {name}"));
        }
        writer.close("}");
    }

    fn serialize(&self, writer: &mut CodeWriter, definition: &Definition, layout: Layout) {
        let name = &definition.name;

        swift_doc(
            writer,
            &[
                format!("Writes {} with every field.", article(name)),
                String::new(),
                format!(
                    "Throws a `BuildError` if it's {}.",
                    length_error(
                        definition,
                        &self.fixed,
                        &format!("`{}`", layout.offset_type.name())
                    )
                ),
            ],
        );
        writer.open("public func serialize() throws(BuildError) -> [UInt8] {");
        let arguments = vec![
            text(format!("fields: {}", definition.fields.len())),
            text(format!("layout: {name}.layout")),
        ];
        writer.statement(
            &STYLE,
            "var sizer = try ",
            &call("TableSizer", arguments),
            "",
        );
        self.adds(writer, definition);
        writer.blank();

        writer.open("return try sizer.bytes { writer in");
        self.writes(writer, definition);
        writer.close("}");
        writer.close("}");
    }

    /// The methods with which a table's parent sizes and writes it in place
    fn size_and_write(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let count = definition.fields.len();
        let offsets = if self.schema.changes_offsets(index) {
            format!(", offsetType: .{}", definition.offset_type().name())
        } else {
            String::new()
        };
        // Inlined into their parent's, so that the root's layout stays a
        // constant, but for a table that holds itself, which they'd inline
        // without end, and a table whose code inlined would be long. Sizing
        // is inlined only where it's repeated for each item.
        let inlined = self.inlined[index];
        let sizing_inlined = inlined && self.sized_per_item[index];

        swift_doc(
            writer,
            &[format!(
                "Adds {} to its parent's sizer, after the field or vector that holds it",
                article(name)
            )],
        );
        if sizing_inlined {
            always_inline(writer);
        }
        writer.open("public func add(to sizer: inout TableSizer) {");
        let tail = self.fixed.array_tail(self.schema, definition, MAX_LAID_OUT);
        if let Some(tail) = &tail {
            let checked = self.schema.changes_offsets(index);
            add_array_table(writer, definition, tail, checked);
        } else {
            writer.line(format!(
                "let parent = sizer.startTable(fields: {count}{offsets})"
            ));
            self.adds(writer, definition);
            writer.line("sizer.endTable(parent)");
        }
        writer.close("}");
        writer.blank();

        swift_doc(
            writer,
            &[format!(
                "Writes {} where its parent's writer is, after the field or vector that holds it",
                article(name)
            )],
        );
        if inlined {
            always_inline(writer);
        }
        writer.open("public func write(to writer: inout TableWriter) {");
        if let Some(tail) = &tail {
            write_array_table(writer, definition, tail);
        } else {
            writer.line(format!(
                "let parent = writer.startTable(fields: {count}{offsets})"
            ));
            self.writes(writer, definition);
            writer.line("writer.endTable(parent)");
        }
        writer.close("}");

        if self.written_at_offsets[index] {
            writer.blank();
            self.fixed_table_writer(writer, definition);
        }
    }

    /// The offsets and fields of a table of fixed size, at any offset of the
    /// bytes reserved for a vector's item or a table that ends in arrays.
    fn fixed_table_writer(&self, writer: &mut CodeWriter, definition: &Definition) {
        let prefix = self
            .fixed
            .prefix(self.schema, definition)
            .expect("a fixed table");
        swift_doc(
            writer,
            &[
                "Stores the table's offsets and fields in `bytes` starting at `offset`, little-endian",
            ],
        );
        // A table's public @inline(always) writer can call this method, in
        // the loop over a vector or for a table that ends in arrays, as it
        // can a struct's. Such a caller is @inlinable in Swift 6.3.
        writer.line("@usableFromInline");
        writer.open("func write(to bytes: StructWriter, at offset: Int) {");
        store_prefix(writer, definition, &prefix, "bytes", fixed_offset);
        writer.close("}");
    }

    /// Adds each field to `sizer`, with what decides its length. An optional
    /// field that's absent adds nothing: its offset is counted with the
    /// table's others.
    fn adds(&self, writer: &mut CodeWriter, definition: &Definition) {
        for field in &definition.fields {
            let name = identifier(&field.name);
            if !field.optional {
                self.add(writer, field, &format!("self.{name}"));
                continue;
            }

            // A scalar's or a struct's length doesn't depend on its value,
            // which a local would leave unused
            if matches!(
                field.field_type,
                FieldType::Scalar(_) | FieldType::Struct(_)
            ) {
                writer.open(format!("if self.{name} != nil {{"));
            } else {
                writer.open(format!("if let value = self.{name} {{"));
            }
            self.add(writer, field, "value");
            writer.close("}");
        }
    }

    /// Adds a field of `value` to `sizer`
    fn add(&self, writer: &mut CodeWriter, field: &Field, value: &str) {
        match field.field_type {
            FieldType::StringVector => writer.line(format!("sizer.addStringVector({value})")),
            FieldType::Scalar(scalar) => {
                writer.line(format!("sizer.add{}()", method(scalar.stored())));
            }
            FieldType::Array(Scalar::Bool) => {
                writer.line(format!("sizer.addBoolArray(count: {value}.count)"));
            }
            FieldType::Array(scalar) => {
                writer.line(format!(
                    "sizer.add{}Array(count: {value}.count)",
                    method(scalar)
                ));
            }
            FieldType::String => writer.line(format!("sizer.addString({value})")),
            FieldType::Struct(index) => {
                let structure = &self.schema.definition(index).name;
                writer.line(format!("sizer.addStruct(size: {structure}.size)"));
            }
            FieldType::StructArray(index) => {
                let structure = &self.schema.definition(index).name;
                let arguments = vec![
                    text(format!("count: {value}.count")),
                    text(format!("size: {structure}.size")),
                    text(format!("alignment: {structure}.alignment")),
                ];
                writer.statement(&STYLE, "", &call("sizer.addStructArray", arguments), "");
            }
            FieldType::Table(index) => {
                if self.schema.table_may_need_padding(index) {
                    let table = &self.schema.definition(index).name;
                    writer.line(format!(
                        "sizer.addTable(alignment: {table}Fields.alignment)"
                    ));
                }
                writer.line(format!("{value}.add(to: &sizer)"));
            }
            FieldType::Vector(index) => {
                if let Some(size) = self.fixed.table(index) {
                    writer.line(format!(
                        "sizer.addVector(count: {value}.count, tableSize: {size})"
                    ));
                } else {
                    writer.line(format!("sizer.addVector(count: {value}.count)"));
                    writer.open(format!("for item in {value} {{"));
                    if let Some(alignment) = self.schema.item_alignment(field).map(alignment) {
                        writer.line(format!("sizer.addTable(alignment: {alignment})"));
                    }
                    writer.line("item.add(to: &sizer)");
                    writer.close("}");
                }
            }
        }
    }

    /// Writes each field with `writer`, by its index, and an optional field
    /// that's absent as such
    fn writes(&self, writer: &mut CodeWriter, definition: &Definition) {
        for (index, field) in definition.fields.iter().enumerate() {
            let name = identifier(&field.name);
            if !field.optional {
                self.write(writer, index, field, &format!("self.{name}"));
                continue;
            }

            // The local hides no field, which the calls name through `self`,
            // nor any type, whose names are `PascalCase`
            writer.open(format!("if let value = self.{name} {{"));
            self.write(writer, index, field, "value");
            writer.close("} else {");
            writer.indent();
            writer.line(format!("writer.setAbsent({index})"));
            writer.close("}");
        }
    }

    /// Writes field `index` of `value` with `writer`
    fn write(&self, writer: &mut CodeWriter, index: usize, field: &Field, value: &str) {
        match field.field_type {
            FieldType::StringVector => {
                writer.line(format!("writer.setStringVector({index}, {value})"));
            }
            FieldType::Scalar(Scalar::Bool) => {
                writer.line(format!("writer.setUInt8({index}, {value} ? 1 : 0)"));
            }
            // An enum's integer, which the runtime writes
            FieldType::Scalar(scalar) => {
                let integer = if field.enumeration.is_some() {
                    format!("{value}.rawValue")
                } else {
                    value.to_owned()
                };
                writer.line(format!("writer.set{}({index}, {integer})", method(scalar)));
            }
            // Bools, which the writer writes as bytes of 1 and 0
            FieldType::Array(Scalar::Bool) => {
                writer.line(format!("writer.setBoolArray({index}, {value})"));
            }
            FieldType::Array(scalar) => {
                writer.line(format!(
                    "writer.set{}Array({index}, {value})",
                    method(scalar)
                ));
            }
            FieldType::String => writer.line(format!("writer.setString({index}, {value})")),
            FieldType::Struct(_) => {
                writer.line(format!("writer.setStruct({index})"));
                writer.line(format!("{value}.write(to: &writer)"));
            }
            FieldType::StructArray(item) => {
                let structure = &self.schema.definition(item).name;
                let arguments = vec![
                    text(index.to_string()),
                    text(format!("count: {value}.count")),
                    text(format!("alignment: {structure}.alignment")),
                ];
                writer.statement(&STYLE, "", &call("writer.setStructArray", arguments), "");
                writer.open(format!("for item in {value} {{"));
                writer.line("item.write(to: &writer)");
                writer.close("}");
            }
            FieldType::Table(item) => {
                let table = &self.schema.definition(item).name;
                writer.line(format!(
                    "writer.setTable({index}, alignment: {table}Fields.alignment)"
                ));
                writer.line(format!("{value}.write(to: &writer)"));
            }
            FieldType::Vector(table) => {
                // Named after the field's index, since a table may hold
                // several vectors
                let mut start = vec![
                    text(index.to_string()),
                    text(format!("count: {value}.count")),
                ];
                let mut end = vec![text(format!("vector{index}")), text("item: index")];
                if let Some(alignment) = self.schema.item_alignment(field).map(alignment) {
                    start.push(text(format!("alignment: {alignment}")));
                    end.push(text(format!("count: {value}.count")));
                    end.push(text(format!("alignment: {alignment}")));
                }
                writer.statement(
                    &STYLE,
                    &format!("let vector{index} = "),
                    &call("writer.setVector", start),
                    "",
                );
                writer.open(format!("for (index, item) in {value}.enumerated() {{"));
                if let Some(size) = self.fixed.table(table) {
                    writer.line(format!(
                        "item.write(to: writer.writeStruct(size: {size}), at: 0)"
                    ));
                } else {
                    writer.line("item.write(to: &writer)");
                }
                writer.statement(&STYLE, "", &call("writer.setItemEnd", end), "");
                writer.close("}");
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn structure(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let layout = definition.struct_layout();

        swift_doc(writer, &definition.docs);
        writer.line("@frozen");
        writer.open(format!("public struct {name}: Hashable, Sendable {{"));
        swift_doc(writer, &[format!("The byte length of {}", article(name))]);
        writer.line(format!("public static let size = {}", layout.size));
        swift_doc(
            writer,
            &[format!(
                "The alignment of an array of `{name}`s: its largest scalar's size"
            )],
        );
        writer.line(format!(
            "public static let alignment: Alignment = {}",
            alignment(layout.alignment)
        ));
        writer.blank();
        self.properties(writer, &definition.fields);
        writer.blank();
        self.initializer(writer, &definition.fields);
        writer.blank();

        swift_doc(
            writer,
            &[
                format!("Reads {} from the start of `bytes`.", article(name)),
                String::new(),
                "Throws a `DecodeError` if `bytes` are shorter than `size`.".to_owned(),
            ],
        );
        writer.line("@inlinable");
        writer.open("public init(_ bytes: RawSpan) throws(DecodeError) {");
        writer.line("self.init(try TableReader(bytes).struct(at: 0, size: Self.size), at: 0)");
        writer.close("}");
        writer.blank();

        swift_doc(
            writer,
            &[format!(
                "Reads {} at `offset` in `bytes`, which hold its scalars there",
                article(name)
            )],
        );
        writer.line("@inlinable");
        writer.open("init(_ bytes: RawSpan, at offset: Int) {");
        for (field, at) in self.struct_offsets(definition) {
            let field_name = identifier(&field.name);
            let value = match field.field_type {
                FieldType::Scalar(Scalar::Bool) => {
                    format!("UInt8(littleEndianBytes: bytes, at: {at}) != 0")
                }
                FieldType::Scalar(Scalar::Float16) => {
                    format!("Float(Float16Bits(littleEndianBytes: bytes, at: {at}))")
                }
                FieldType::Scalar(scalar) => {
                    let integer =
                        format!("{}(littleEndianBytes: bytes, at: {at})", swift_type(scalar));
                    self.scalar_value(field, integer)
                }
                FieldType::Struct(index) => {
                    format!("{}(bytes, at: {at})", self.schema.definition(index).name)
                }
                _ => unreachable!("structs hold scalars and structs only"),
            };
            writer.line(format!("self.{field_name} = {value}"));
        }
        writer.close("}");
        writer.blank();

        swift_doc(
            writer,
            &[format!(
                "The bytes of {}: its scalars, little-endian, one after another",
                article(name)
            )],
        );
        writer.open("public func serialize() -> [UInt8] {");
        writer.open(
            "StructWriter.bytes(of: Swift.CollectionOfOne(self), size: Self.size) { item, bytes in",
        );
        writer.line("item.write(to: bytes, at: 0)");
        writer.close("}");
        writer.close("}");
        writer.blank();

        swift_doc(
            writer,
            &[format!(
                "The bytes of an array of `{name}`s, as a table holds them: theirs, one after another"
            )],
        );
        writer.open("public static func serializeArray(_ items: [Self]) -> [UInt8] {");
        writer.open("StructWriter.bytes(of: items, size: Self.size) { item, bytes in");
        writer.line("item.write(to: bytes, at: 0)");
        writer.close("}");
        writer.close("}");
        writer.blank();

        swift_doc(
            writer,
            &[
                "Writes the scalars where `writer` is, little-endian, after the `setStruct(_:)` or the",
                "`setStructArray(_:count:alignment:)` of the field that holds them",
            ],
        );
        writer.open("public func write(to writer: inout TableWriter) {");
        writer.line("self.write(to: writer.writeStruct(size: Self.size), at: 0)");
        writer.close("}");
        writer.blank();

        // The struct's scalars are stored at constant offsets into the bytes
        // that the writer reserved once for the whole struct, so that each
        // store's check of its offset folds away
        swift_doc(
            writer,
            &["Stores the scalars into `bytes` at `offset`, little-endian"],
        );
        if self.written_at_offsets[index] {
            writer.line("@usableFromInline");
        }
        writer.open("func write(to bytes: StructWriter, at offset: Int) {");
        for (field, at) in self.struct_offsets(definition) {
            store_fixed(writer, field, "bytes", &at);
        }
        writer.close("}");
        writer.close("}");
    }

    /// Each field of a struct, with the expression of its offset in the
    /// struct's bytes, from the variable `offset` of the struct's start:
    /// the sum of the sizes of the fields before it
    fn struct_offsets<'d>(&self, definition: &'d Definition) -> Vec<(&'d Field, String)> {
        let mut offset = 0;
        let mut fields = Vec::with_capacity(definition.fields.len());
        for field in &definition.fields {
            fields.push((field, fixed_offset(offset)));

            offset += match field.field_type {
                FieldType::Scalar(scalar) => usize::from(scalar.size()),
                FieldType::Struct(index) => self.schema.definition(index).struct_layout().size,
                _ => unreachable!("structs hold scalars and structs only"),
            };
        }
        fields
    }

    /// The type of a field's property in a fields struct or a struct, which
    /// is optional when the field is, so that `nil` leaves it out
    fn property_type(&self, field: &Field) -> String {
        let input = self.input_type(field);
        if field.optional {
            format!("{input}?")
        } else {
            input
        }
    }

    /// The type of a field in a fields struct or a struct
    fn input_type(&self, field: &Field) -> String {
        match field.field_type {
            FieldType::StringVector => "[String]".to_owned(),
            FieldType::Scalar(scalar) => self.scalar_type(field, scalar).to_owned(),
            FieldType::Array(scalar) => format!("[{}]", swift_type(scalar)),
            FieldType::String => "String".to_owned(),
            FieldType::Struct(index) => self.schema.definition(index).name.clone(),
            FieldType::StructArray(index) => format!("[{}]", self.schema.definition(index).name),
            FieldType::Table(index) => format!("{}Fields", self.schema.definition(index).name),
            FieldType::Vector(index) => format!("[{}Fields]", self.schema.definition(index).name),
        }
    }

    /// The type of a scalar field: its enum, or the scalar's own
    fn scalar_type(&self, field: &Field, scalar: Scalar) -> &str {
        match field.enumeration {
            Some(index) => &self.schema.enumeration(index).name,
            None => swift_type(scalar),
        }
    }

    /// The value of a scalar field from `integer`, the expression that reads
    /// its integer: the value of its enum, which wraps any integer, or the
    /// integer itself
    fn scalar_value(&self, field: &Field, integer: String) -> String {
        match field.enumeration {
            Some(index) => format!(
                "{}(rawValue: {integer})",
                self.schema.enumeration(index).name
            ),
            None => integer,
        }
    }
}

/// A position relative to the start of a struct or a fixed-size table
fn fixed_offset(position: usize) -> String {
    if position == 0 {
        "offset".to_owned()
    } else {
        format!("offset + {position}")
    }
}

/// The offsets and values of the fields of `prefix`, the first of
/// `definition`, stored into `bytes`, an expression of a `StructWriter`, at
/// the expressions that `at` gives of their positions in the table
fn store_prefix(
    writer: &mut CodeWriter,
    definition: &Definition,
    prefix: &FixedPrefix,
    bytes: &str,
    at: impl Fn(usize) -> String,
) {
    let bits = prefix.width() * 8;
    for (index, position) in prefix.positions().iter().enumerate() {
        let slot = at(prefix.slot(index));
        writer.line(format!("{bytes}.store(UInt{bits}({position}), at: {slot})"));
    }
    for (field, &position) in definition.fields.iter().zip(prefix.positions()) {
        store_fixed(writer, field, bytes, &at(position));
    }
}

/// One field of a struct or of a table's fixed fields, stored into `bytes`,
/// an expression of a `StructWriter`, at `at`
fn store_fixed(writer: &mut CodeWriter, field: &Field, bytes: &str, at: &str) {
    let field_name = identifier(&field.name);
    writer.line(match field.field_type {
        FieldType::Scalar(Scalar::Bool) => {
            format!("{bytes}.store(UInt8(self.{field_name} ? 1 : 0), at: {at})")
        }
        FieldType::Scalar(Scalar::Float16) => {
            format!("{bytes}.store(Float16Bits(self.{field_name}), at: {at})")
        }
        FieldType::Scalar(_) => {
            format!("{bytes}.store({}, at: {at})", scalar_integer(field))
        }
        FieldType::Struct(_) | FieldType::Table(_) => {
            format!("self.{field_name}.write(to: {bytes}, at: {at})")
        }
        _ => unreachable!("fixed fields hold scalars, structs or fixed tables"),
    });
}

/// The calls that add a nested table of fixed fields and then arrays to its
/// parent's sizer: its length while its arrays are empty, and then each
/// array's elements. The sizer adds them up without overflowing.
///
/// A table of its parent's offset type is no longer than its parent, whose
/// length the sizer checks. One that some parent holds in another offset type
/// is `checked` against its own: the sizer starts and ends it as it does a
/// table added field by field, with the same error for one too long, around
/// its offsets, which the start adds, and the rest of its length.
fn add_array_table(
    writer: &mut CodeWriter,
    definition: &Definition,
    tail: &ArrayTail,
    checked: bool,
) {
    let mut empty = tail.length();
    if checked {
        let fields = definition.fields.len();
        writer.line(format!(
            "let parent = sizer.startTable(fields: {fields}, offsetType: .{})",
            definition.offset_type().name()
        ));
        empty -= tail.prefix().slot(fields);
    }

    writer.line(format!("sizer.addStruct(size: {empty})"));
    for array in tail.arrays() {
        writer.line(format!(
            "sizer.addStruct(size: {})",
            elements_size(definition, array)
        ));
    }
    if checked {
        writer.line("sizer.endTable(parent)");
    }
}

/// The lines that write a nested table of fixed fields and then arrays into
/// bytes that its parent's writer reserves in one call, of the length that
/// [`add_array_table()`] added.
fn write_array_table(writer: &mut CodeWriter, definition: &Definition, tail: &ArrayTail) {
    let prefix = tail.prefix();

    // The sizer checked the sum of the same terms, so it doesn't overflow.
    // Each array adds its elements in a statement of its own: Swift's type
    // checker took some 6 s for an expression of 8 of them.
    let empty = tail.length() - prefix.end();
    let (first, rest) = tail.arrays().split_first().expect("a tail has an array");
    let keyword = if rest.is_empty() { "let" } else { "var" };
    writer.line(format!(
        "{keyword} arrays = {empty} &+ {}",
        elements_size(definition, first)
    ));
    for array in rest {
        writer.line(format!("arrays &+= {}", elements_size(definition, array)));
    }
    writer.blank();
    writer.line(format!(
        "var table = writer.writeArrayTable(fixed: {}, arrays: arrays)",
        prefix.end()
    ));

    store_prefix(writer, definition, prefix, "table.fixed", |position| {
        position.to_string()
    });
    for array in tail.arrays() {
        let field = &definition.fields[array.field()];
        let mut arguments = vec![text(format!("self.{}", identifier(&field.name)))];
        if array.padding() > 0 {
            arguments.push(text(format!("padding: {}", array.padding())));
        }
        arguments.push(text(format!("offsetAt: {}", prefix.slot(array.field()))));
        // The runtime's default is the default offset type's integer
        if definition.offset_type() != OffsetType::Uint32 {
            arguments.push(text(format!("offsets: UInt{}.self", prefix.width() * 8)));
        }

        let method = match field.field_type {
            FieldType::Array(Scalar::Float16) => "table.storeFloat16Array",
            _ => "table.storeArray",
        };
        writer.statement(&STYLE, "", &call(method, arguments), "");
    }
}

/// The byte length of the elements of an array of an [`ArrayTail`], which
/// fits in an `Int`, as an array's length in memory does
fn elements_size(definition: &Definition, array: &TailArray) -> String {
    let count = format!(
        "self.{}.count",
        identifier(&definition.fields[array.field()].name)
    );
    match array.size() {
        1 => count,
        size => format!("{size} &* {count}"),
    }
}

/// The tables and structs that code inlined into other modules writes at
/// fixed offsets: the items of vectors of tables of fixed size, and the
/// fields before the arrays of a table that's reserved whole, with the tables
/// nested in either, which these write in turn
fn written_at_offsets(schema: &Schema, fixed: &FixedSizes) -> Vec<bool> {
    let items = (0..schema.definitions.len())
        .filter(|&index| schema.is_item(index) && fixed.table(index).is_some());
    let before_arrays = schema.definitions.iter().flat_map(|definition| {
        let tail = fixed.array_tail(schema, definition, MAX_LAID_OUT);
        let fields = tail.map_or(0, |tail| tail.prefix().positions().len());

        definition.fields[..fields]
            .iter()
            .filter_map(|field| match field.field_type {
                FieldType::Table(index) | FieldType::Struct(index) => Some(index),
                _ => None,
            })
    });

    with_nested_tables(schema, items.chain(before_arrays))
}

/// The integer of a scalar field of `self`, which the runtime writes: an
/// enum's `rawValue`, or the scalar itself
fn scalar_integer(field: &Field) -> String {
    let name = identifier(&field.name);
    if field.enumeration.is_some() {
        format!("self.{name}.rawValue")
    } else {
        format!("self.{name}")
    }
}

/// An enum: a struct of its integer, which it holds as `rawValue`, with a
/// static property of each value that it names, by its name in `camelCase`,
/// escaped as a field's is. The initializer wraps any integer, without
/// failing, since a field of the enum holds any integer of its type, and the
/// properties are inlinable, so that each is a constant where it's named.
fn enumeration_struct(writer: &mut CodeWriter, enumeration: &Enum) {
    let name = &enumeration.name;
    let integer = swift_type(enumeration.underlying);

    swift_doc(writer, &enumeration.docs);
    writer.line("@frozen");
    writer.open(format!(
        "public struct {name}: RawRepresentable, Hashable, Sendable {{"
    ));
    swift_doc(writer, &["The integer that stores the value"]);
    writer.line(format!("public let rawValue: {integer}"));
    writer.blank();

    swift_doc(
        writer,
        &[format!(
            "The value of `rawValue`, which needn't be one that `{name}` names, since a field of it holds any `{integer}`"
        )],
    );
    writer.line("@inlinable");
    writer.open(format!("public init(rawValue: {integer}) {{"));
    writer.line("self.rawValue = rawValue");
    writer.close("}");

    for value in &enumeration.values {
        let member = identifier(&value.name);
        let constant = format!("Self(rawValue: {})", value.value);

        writer.blank();
        swift_doc(writer, &value.docs);
        writer.line("@inlinable");
        let property = format!("public static var {member}: Self {{ {constant} }}");
        // On a line of its own where it's too long for the property's
        if writer.fits(&STYLE, &property) {
            writer.line(property);
        } else {
            writer.open(format!("public static var {member}: Self {{"));
            writer.line(constant);
            writer.close("}");
        }
    }
    writer.close("}");
}

/// Forces the declaration after it inline: with `@inline(always)` from
/// Swift 6.3, which inlines every direct call or fails to compile, and
/// otherwise with `@inline(__always)`, which the optimizer weighs against the
/// callee's size, and declined for a table of three arrays in Swift 6.4.
/// `#if compiler` keeps Swift 6.2 from parsing the attribute that it doesn't
/// know. On a public function, `@inline(always)` implies `@inlinable`.
fn always_inline(writer: &mut CodeWriter) {
    writer.open("#if compiler(>=6.3)");
    writer.line("@inline(always)");
    writer.close("#else");
    writer.indent();
    writer.line("@inline(__always)");
    writer.close("#endif");
}

/// The reader of a message's or table's bytes, made where a getter reads
/// them. The layout is the type's own, so it's a constant in every caller
/// that the getters are inlined into, even one that takes the message or table
/// as a parameter, where a stored reader's layout would be loaded and
/// switched on at every read.
fn reader_property(writer: &mut CodeWriter, reader: &str, doc: &str) {
    swift_doc(writer, &[doc]);
    writer.line("@inlinable");
    writer.line("@inline(__always)");
    writer.open("var _reader: TableReader {");
    writer.line("@_lifetime(copy self)");
    writer.line(format!("get {{ {reader} }}"));
    writer.close("}");
}

/// A versioned message's initializer, which keeps the version for fields
/// added later
fn versioned_initializer(writer: &mut CodeWriter, name: &str, layout: Layout, holds_version: bool) {
    let check = layout.version_check();
    let throws = if check.is_none() {
        "Throws a `DecodeError` if the header doesn't fit in `bytes`."
    } else if layout.since.is_some() {
        "Throws a `DecodeError` if `bytes` are in a format version before `firstVersion` or after `formatVersion`."
    } else {
        "Throws a `DecodeError` if `bytes` are in another format version."
    };
    swift_doc(
        writer,
        &[
            format!(
                "Reads {} from `bytes`, which it can't outlive.",
                article(name)
            ),
            String::new(),
            throws.to_owned(),
        ],
    );
    writer.line("@inlinable");
    writer.line("@inline(__always)");
    writer.line("@_lifetime(copy bytes)");
    writer.open("public init(_ bytes: RawSpan) throws(DecodeError) {");
    writer.line("_bytes = bytes");
    writer.blank();
    if let Some(check) = check {
        writer.line("let version = try Self.version(of: bytes)");
        let supported = "let supported = Self.firstVersion...Self.formatVersion";
        if check == VersionCheck::Between {
            writer.line(supported);
        }
        writer.open(match check {
            VersionCheck::Exact => "guard version == Self.formatVersion else {",
            VersionCheck::AtLeast => "guard version >= Self.firstVersion else {",
            VersionCheck::AtMost => "guard version <= Self.formatVersion else {",
            VersionCheck::Between => "guard supported.contains(version) else {",
        });
        if layout.since.is_some() {
            if check != VersionCheck::Between {
                writer.line(supported);
            }
            writer.line("throw .versionOutsideRange(version: version, supported: supported)");
        } else {
            writer
                .line("throw .unsupportedVersion(version: version, supported: Self.formatVersion)");
        }
        writer.close("}");
        if holds_version {
            writer.line("_version = version");
        }
    } else if holds_version {
        writer.line("_version = try Self.version(of: bytes)");
    } else {
        writer.line("_ = try Self.version(of: bytes)");
    }
    writer.close("}");
}

/// The view of a vector of a table, which reads each item in place when it's
/// asked for
fn vector_view(writer: &mut CodeWriter, definition: &Definition, bounds: ItemBounds) {
    let name = &definition.name;

    swift_doc(
        writer,
        &[format!(
            "A vector of `{name}`s, which reads each item when it's asked for"
        )],
    );
    writer.line("@frozen");
    writer.open(format!("public struct {name}Vector: ~Escapable {{"));
    writer.line("@usableFromInline");
    writer.line("let vector: Vector");
    writer.blank();
    writer.line("@inlinable");
    writer.line("@_lifetime(copy vector)");
    writer.open("init(_ vector: Vector) {");
    writer.line("self.vector = vector");
    writer.close("}");
    writer.blank();
    swift_doc(writer, &["The number of items"]);
    writer.line("@inlinable");
    writer.line("public var count: Int { vector.count }");
    writer.blank();
    writer.line("@inlinable");
    writer.line("public var isEmpty: Bool { vector.isEmpty }");
    writer.blank();
    swift_doc(writer, &["The indices of the items, from 0 to `count`"]);
    writer.line("@inlinable");
    writer.line("public var indices: Swift.Range<Int> { vector.indices }");
    writer.blank();
    swift_doc(
        writer,
        &[
            "Reads item `index`, without reading the others. `index` must be one of `indices`: an index",
            "outside them is a programming error, which stops the program, as `Array`'s subscript does.",
            "",
            "Throws a `DecodeError` if the item lies outside the bytes.",
        ],
    );
    writer.line("@inlinable");
    writer.line("@inline(__always)");
    writer.open(format!("public subscript(index: Int) -> {name} {{"));
    writer.line("@_lifetime(copy self)");
    writer.open("get throws(DecodeError) {");
    let item = match bounds {
        ItemBounds::InPlace => "vector.itemInPlace(at: index)".to_owned(),
        ItemBounds::Bounded => "vector.item(at: index)".to_owned(),
        ItemBounds::ByOffsetType => format!(
            "vector.item(at: index, offsetType: .{})",
            definition.offset_type().name()
        ),
    };
    let read = call(
        name.clone(),
        vec![text(format!("bytes: {item}")), text("position: 0")],
    );
    writer.statement(&STYLE, "try ", &read, "");
    writer.close("}");
    writer.close("}");
    writer.close("}");
}

/// The view of an array of a struct, which reads each struct when it's asked
/// for, and an array's initializer that reads them all
fn struct_array_view(writer: &mut CodeWriter, definition: &Definition) {
    let name = &definition.name;

    swift_doc(
        writer,
        &[format!(
            "An array of `{name}`s, which reads each struct when it's asked for"
        )],
    );
    writer.line("@frozen");
    writer.open(format!("public struct {name}Array: ~Escapable {{"));
    swift_doc(writer, &["The structs' bytes, one after another"]);
    writer.line("public let bytes: RawSpan");
    writer.blank();
    writer.line("@inlinable");
    writer.line("@_lifetime(copy bytes)");
    writer.open("init(_ bytes: RawSpan) {");
    writer.line("self.bytes = bytes");
    writer.close("}");
    writer.blank();
    swift_doc(writer, &["The number of structs"]);
    writer.line("@inlinable");
    writer.line(format!(
        "public var count: Int {{ bytes.byteCount / {name}.size }}"
    ));
    writer.blank();
    writer.line("@inlinable");
    writer.line("public var isEmpty: Bool { bytes.isEmpty }");
    writer.blank();
    swift_doc(writer, &["The indices of the structs, from 0 to `count`"]);
    writer.line("@inlinable");
    writer.line("public var indices: Swift.Range<Int> { 0..<count }");
    writer.blank();
    swift_doc(
        writer,
        &[
            "Reads struct `index`, which must be one of `indices`: an index outside them is a programming",
            "error, which stops the program, as `Array`'s subscript does.",
        ],
    );
    writer.line("@inlinable");
    writer.open(format!("public subscript(index: Int) -> {name} {{"));
    writer.line("precondition(UInt(bitPattern: index) < UInt(count), \"Index out of range\")");
    writer.blank();
    // The initializer reads the struct's own bytes, which the precondition
    // keeps within the array's, so that its loads' checks compare their
    // offsets with the struct's size, a constant, and fold away. Checked
    // against the array's length, they stay in a loop over the indices for
    // every struct wherever the compiler can't see where the bytes came
    // from, such as in a function that takes the view, and keep the loop
    // from being vectorized
    writer.line("// The precondition keeps the struct within the bytes");
    writer.line(format!("let offset = index &* {name}.size"));
    writer.line(format!(
        "return {name}(bytes.extracting(unchecked: offset..<offset &+ {name}.size), at: 0)"
    ));
    writer.close("}");
    writer.close("}");
    writer.blank();

    // `Element` is the array's own here, which the checker keeps a struct
    // from being named
    writer.open(format!("extension Array where Element == {name} {{"));
    swift_doc(
        writer,
        &["Reads every struct of an array read from a table, into an array of their own"],
    );
    writer.line("@inlinable");
    writer.open(format!("public init(_ view: borrowing {name}Array) {{"));
    writer.line("self = view.indices.map { view[$0] }");
    writer.close("}");
    writer.close("}");
}

/// The property that tells whether a table holds field `index`, a scalar that
/// may be missing, whose getter returns its default otherwise:
/// `has<Field>`, which makes the getter's checks, at `position`
fn presence_property(
    writer: &mut CodeWriter,
    definition: &Definition,
    index: usize,
    position: &str,
) {
    let field = &definition.fields[index];
    let presence = definition.presence(index);
    let is_root = definition.layout().is_some();
    let since = presence.added.map(|added| since_condition(added, is_root));
    let reads_offset = presence.checks_offset;

    let name = camel_case(&field.name);
    let docs = if reads_offset {
        vec![
            format!("Whether the table holds `{name}`."),
            String::new(),
            "Throws a `DecodeError` if an offset that it reads lies outside the bytes.".to_owned(),
        ]
    } else {
        vec![format!("Whether the table holds `{name}`")]
    };
    swift_doc(writer, &docs);

    writer.line("@inlinable");
    writer.line("@inline(__always)");
    writer.open(format!(
        "public var {}: Bool {{",
        presence_identifier(field)
    ));
    let absent = absent_offset(definition);
    match (since, reads_offset) {
        (Some(present), false) => writer.line(format!("get throws(DecodeError) {{ {present} }}")),
        (None, true) => writer.line(format!(
            "get throws(DecodeError) {{ try {position} != {absent} }}"
        )),
        (Some(present), true) => {
            writer.open("get throws(DecodeError) {");
            writer.open(format!("guard {present} else {{"));
            writer.line("return false");
            writer.close("}");
            writer.blank();
            writer.line(format!("return try {position} != {absent}"));
            writer.close("}");
        }
        (None, false) => unreachable!("a field that may be missing has a check"),
    }
    writer.close("}");
}

/// The condition on which a table holds a field that `added`, in the reader
/// of a message, at the root, or of a nested table, whose offsets count
/// from its position. The offset of a field that a later revision added may
/// still be 0, as padding before an aligned first value reads, which the
/// getter checks then.
fn since_condition(added: Added, is_root: bool) -> String {
    match added {
        Added::Version(since) => format!("_version >= {since}"),
        Added::Revision { end } if is_root => format!("try _reader.rootOffset(0) >= {end}"),
        Added::Revision { end } => {
            format!("try _reader.fieldOffset(0, inTableAt: _position) - _position >= {end}")
        }
    }
}

/// The position that an absent field's offset reads as: 0 in the root, and a
/// nested table's own position in it, since its offsets count from there
fn absent_offset(definition: &Definition) -> &'static str {
    if definition.layout().is_some() {
        "0"
    } else {
        "_position"
    }
}

/// The name of the property that tells whether a table holds a scalar that
/// may be missing, `has<Field>`
fn presence_identifier(field: &Field) -> String {
    identifier(&format!("has_{}", field.name))
}

/// A scalar's default as a Swift literal, which the getter's return type
/// converts: a float's as the shortest literal of the `Double` that holds
/// it, which holds a `float32`'s default exactly, so that its conversion to
/// a `Float` doesn't round it again
fn swift_literal(value: ScalarValue) -> String {
    match value {
        ScalarValue::Bool(value) => value.to_string(),
        ScalarValue::Integer(value) => value.to_string(),
        ScalarValue::Float(value) => format!("{value:?}"),
    }
}

/// A field's or an enum value's name in `camelCase`, with a `_` after it if
/// it would clash with a member of the generated code, or in backticks if
/// it's a keyword. A value takes the name that a field of its name would, so
/// `self` takes a `_`, which also keeps `Level.self` the type's, and
/// `serialize` does too, though an enum has no `serialize()`. Swift reads
/// other keywords in backticks as static members, `init` among them.
fn identifier(name: &str) -> String {
    let name = camel_case(name);
    if MEMBERS.contains(&name.as_str()) {
        format!("{name}_")
    } else if KEYWORDS.contains(&name.as_str()) {
        format!("`{name}`")
    } else {
        name
    }
}

/// A declaration's name in code, after its indefinite article
fn article(name: &str) -> String {
    format!("{} `{name}`", indefinite_article(name))
}

/// Documentation comments of `lines`, Markdown as the schema's are
fn swift_doc(writer: &mut CodeWriter, lines: &[impl AsRef<str>]) {
    for line in lines {
        let line = line.as_ref();
        if line.is_empty() {
            writer.line("///");
        } else {
            writer.line(format!("/// {line}"));
        }
    }
}

/// The layout of a message, with the arguments that differ from
/// `TableLayout`'s defaults, whose version is the type's `formatVersion`
fn layout_expression(layout: Layout) -> String {
    let mut arguments = Vec::new();
    if layout.sized {
        arguments.push("sized: true");
    }
    if layout.version.is_some() {
        arguments.push("version: formatVersion");
    }
    match layout.offset_type {
        OffsetType::Uint8 => arguments.push("offsetType: .uint8"),
        OffsetType::Uint16 => arguments.push("offsetType: .uint16"),
        OffsetType::Uint32 => {}
    }

    if arguments.is_empty() {
        "TableLayout.default".to_owned()
    } else {
        format!("TableLayout({})", arguments.join(", "))
    }
}

/// The runtime's `Alignment` of `bytes`
fn alignment(bytes: u8) -> &'static str {
    match bytes {
        1 => ".one",
        2 => ".two",
        4 => ".four",
        8 => ".eight",
        _ => unreachable!("alignments are 1, 2, 4 or 8 bytes"),
    }
}

/// The Swift type of a scalar
const fn swift_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "Bool",
        Scalar::Int8 => "Int8",
        Scalar::Uint8 => "UInt8",
        Scalar::Int16 => "Int16",
        Scalar::Uint16 => "UInt16",
        Scalar::Int32 => "Int32",
        Scalar::Uint32 => "UInt32",
        Scalar::Int64 => "Int64",
        Scalar::Uint64 => "UInt64",
        // A float16 is read and written as a `Float`, which holds every
        // float16, since Swift's `Float16` isn't available on macOS on x86_64
        Scalar::Float16 | Scalar::Float32 => "Float",
        Scalar::Float64 => "Double",
    }
}

/// The element type of an array's view: a bool's byte, a float16's bits, or
/// the scalar's own type
const fn element_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Float16 => "Float16Bits",
        scalar => swift_type(scalar.stored()),
    }
}

/// The scalar's name in the runtime's adders and setters, such as `UInt8`
/// in `addUInt8()` and `Float32` in `setFloat32Array(_:_:)`
const fn method(scalar: Scalar) -> &'static str {
    match scalar {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identifiers() {
        assert_eq!(identifier("value"), "value");
        assert_eq!(identifier("max_value"), "maxValue");
        assert_eq!(identifier("class"), "`class`");
        assert_eq!(identifier("in"), "`in`");
        assert_eq!(identifier("self"), "self_");
        assert_eq!(identifier("reader"), "reader");
        assert_eq!(identifier("position"), "position");
        assert_eq!(identifier("serialize"), "serialize_");
        // Keywords only where the grammar expects them
        assert_eq!(identifier("get"), "get");
        assert_eq!(identifier("type"), "type");
    }

    /// A getter of an enum, or a value of one, too long for its line puts
    /// its expression on a line of its own, as swift-format breaks it
    #[test]
    fn test_long_lines_break_within_their_braces() {
        let value = "a_value_whose_name_takes_a_line_of_its_own_beyond_the_others_values";
        let source = format!(
            "message Root {{ nested: Nested; }}\n\
             table Nested {{ priority: Priority; }}\n\
             enum Priority: uint64 {{ {value} = 18446744073709551615; }}\n"
        );
        let schema = crate::parse(&source).unwrap();
        let code = &generate(&schema, "long", "header", &Options::default())[0].contents;

        let getter = "\
        get throws(DecodeError) {
            try Priority(rawValue: _reader.uint64(at: _reader.fieldOffset(0, inTableAt: _position)))
        }
";
        assert!(code.contains(getter), "{code}");
        let constant = format!(
            "    public static var {}: Self {{\n        Self(rawValue: 18446744073709551615)\n    }}\n",
            camel_case(value)
        );
        assert!(code.contains(&constant), "{code}");
    }

    /// An array of bools reads its bytes in place, as a `[uint8]` does,
    /// after the field's own documentation, and is written from bools
    #[test]
    fn test_bool_arrays_read_their_bytes_and_write_bools() {
        let source = "message Flags {\n    /// The flags\n    flags: [bool];\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "flags", "header", &Options::default())[0].contents;

        let getter = "    \
    /// The flags
    ///
    /// A byte for each bool, which is true where it isn't 0.
    ///
    /// Throws a `DecodeError` if the field lies outside the bytes.
    @inlinable
    @inline(__always)
    public var flags: ArrayView<UInt8> {
        @_lifetime(copy self)
        get throws(DecodeError) { try _reader.uint8Array(at: _reader.rootOffset(0)) }
    }
";
        assert!(code.contains(getter), "{code}");
        assert!(code.contains("    public var flags: [Bool]\n"), "{code}");
        assert!(
            code.contains("sizer.addBoolArray(count: self.flags.count)\n"),
            "{code}"
        );
        assert!(
            code.contains("writer.setBoolArray(0, self.flags)\n"),
            "{code}"
        );
    }

    /// A float16 is a `Float` in getters, fields structs and structs, which
    /// read its bits and round to them, and an array of them reads its bits
    /// in place
    #[test]
    fn test_float16s_are_floats_and_arrays_their_bits() {
        let source = "message Half {\n    value: float16;\n    values: [float16];\n    pair: Pair;\n}\n\
                      struct Pair {\n    flag: uint8;\n    value: float16;\n}\n";
        let schema = crate::parse(source).unwrap();
        let code = &generate(&schema, "half", "header", &Options::default())[0].contents;

        let getters = [
            "    public var value: Float {\n        \
             get throws(DecodeError) { try _reader.float16(at: _reader.rootOffset(0)) }\n",
            "    /// The float16s in place, each of which `Float(_:)` widens.\n",
            "    public var values: ArrayView<Float16Bits> {\n        @_lifetime(copy self)\n        \
             get throws(DecodeError) { try _reader.float16Array(at: _reader.rootOffset(1)) }\n",
        ];
        for getter in getters {
            assert!(code.contains(getter), "{getter}\n{code}");
        }

        let lines = [
            "    public var value: Float\n",
            "    public var values: [Float]\n",
            "sizer.addFloat16()\n",
            "sizer.addFloat16Array(count: self.values.count)\n",
            "writer.setFloat16(0, self.value)\n",
            "writer.setFloat16Array(1, self.values)\n",
            "self.value = Float(Float16Bits(littleEndianBytes: bytes, at: offset + 1))\n",
            "StructWriter.bytes(of: Swift.CollectionOfOne(self), size: Self.size) { item, bytes in\n",
            "bytes.store(Float16Bits(self.value), at: offset + 1)\n",
            "public static let alignment: Alignment = .two\n",
        ];
        for line in lines {
            assert!(code.contains(line), "{line}\n{code}");
        }
    }

    #[test]
    fn test_keywords_are_sorted_and_distinct() {
        assert!(KEYWORDS.array_windows().all(|[left, right]| left < right));
        assert!(MEMBERS.array_windows().all(|[left, right]| left < right));
        assert!(MEMBERS.iter().all(|member| !KEYWORDS.contains(member)));
    }

    #[test]
    fn test_literals() {
        assert_eq!(swift_literal(ScalarValue::Bool(true)), "true");
        assert_eq!(swift_literal(ScalarValue::Integer(-128)), "-128");
        assert_eq!(
            swift_literal(ScalarValue::Integer(i128::from(u64::MAX))),
            "18446744073709551615"
        );
        assert_eq!(swift_literal(ScalarValue::Float(-0.0)), "-0.0");
        assert_eq!(swift_literal(ScalarValue::Float(1.0)), "1.0");
        assert_eq!(swift_literal(ScalarValue::Float(1e300)), "1e300");
        // A float32's default, which the Double holds exactly
        assert_eq!(
            swift_literal(ScalarValue::Float(f64::from(0.1_f32))),
            "0.10000000149011612"
        );
    }

    #[test]
    fn test_layouts() {
        let layout = |sized, version, offset_type| Layout {
            sized,
            version,
            since: None,
            offset_type,
        };
        assert_eq!(
            layout_expression(layout(false, None, OffsetType::Uint32)),
            "TableLayout.default"
        );
        assert_eq!(
            layout_expression(layout(true, Some(1), OffsetType::Uint8)),
            "TableLayout(sized: true, version: formatVersion, offsetType: .uint8)"
        );
    }
}

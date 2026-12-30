//! TypeScript, and JavaScript with `JSDoc` types, for `tafla`. Messages
//! and tables are classes that read fields lazily from their bytes, and are
//! written from interfaces of their fields. Structs are read eagerly. The
//! fields whose sizes the schema fixes are written at positions that the
//! generator works out: nested tables of them whole, and messages of them,
//! and a string after them, without a sizer and a writer. A message's
//! `serialize()` encodes its strings once, into the runtime's string scratch,
//! which gives the table's length without counting their UTF-8 first. Its
//! `serializeInto()` writes it forward, without a sizer, each string encoded
//! straight into the caller's bytes, when they have room for the most bytes
//! that its fields can take, and counts the table first in any other bytes.

use super::fixed::{FixedPrefix, FixedSizes};
use super::prose::article;
use super::room::{
    FieldRoom, VaryingRoom, has_varying_items, offsets_room, room_bytes, varying_items,
};
use super::strings::NestedStrings;
use super::writer::{
    CodeWriter, Expr, Style, call, comment_text, doc_comment, escape_outside_code_spans, text,
};
use super::{GeneratedFile, Options};
use crate::model::{
    Added, Definition, Enum, Field, FieldType, ItemBounds, Kind, Layout, OffsetType, Presence,
    Scalar, ScalarValue, Schema, strongly_connected_components,
};
use crate::naming::{camel_case, pascal_case};
use std::collections::BTreeSet;

/// The runtime's module, unless [`Options::runtime`] names another
const RUNTIME: &str = "tafla";

/// The runtime's entry of the functions that only generated code calls, for
/// nested tables of another offset type than their parent's. A module that
/// [`Options::runtime`] names exports them itself, as the runtime's one
/// module does, which is the file that a vendored copy is.
const GENERATED_RUNTIME: &str = "tafla/generated";

const STYLE: Style = Style {
    width: 80,
    indent: "    ",
    trailing_comma: false,
    hug_arguments: false,
    max_arguments_width: None,
};

/// Members that classes define or inherit, which names take a `_` after: the
/// constructor and the other methods of `Object.prototype`, which a getter
/// would replace, `fields`, which reads every field of a table, and `then`,
/// which would make a reader a thenable that `await` and `Promise.resolve()`
/// call and never settle
const MEMBERS: [&str; 9] = [
    "constructor",
    "fields",
    "hasOwnProperty",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "then",
    "toLocaleString",
    "toString",
    "valueOf",
];

/// The most bytes of UTF-8 that a UTF-16 code unit takes, a string's room
/// for each in a forward write: the runtime's `MAX_UNIT_BYTES`, as a test
/// checks
const MAX_UNIT_BYTES: usize = 3;

/// The most bytes of UTF-8 of a character, a surrogate pair's, which a
/// message's room for a forward write has spare, with which Node's `Buffer`
/// knows that it wrote the last string whole
const MAX_CHARACTER_BYTES: u64 = 4;

/// The longest nested table that the generated code writes whole, the
/// longest that `uint32` offsets address
const MAX_WHOLE_TABLE: usize = 0xffff_ffff;

/// V8 keeps new byte arrays of up to this length on its heap until a
/// `DataView` asks for their `ArrayBuffer`. Writing a small standalone array
/// with `writeAt()` avoids both creating the view and moving the bytes.
const MAX_ON_HEAP_BYTES: usize = 64;

/// A short array can hold many small structs. Writing 64 one-byte structs
/// with `writeAt()` took 14% longer in a Node 26 sweep. Raising the cap
/// to 32 slowed longer arrays of two-byte structs in Firefox.
const MAX_SHORT_STRUCTS: usize = 16;

/// The shortest run of structs, or of nested tables of fixed size, in bytes,
/// that the generated code writes through a `DataView` rather than with the
/// runtime's write functions. A `DataView` writes each scalar about 2 ns
/// faster, but takes about 56 ns to create over bytes outside V8's heap, and
/// 120 ns over bytes of up to 64 that V8 keeps on its heap until something
/// asks for their `ArrayBuffer`, which a table holding a run this long never
/// is. In Node 27, the two broke even at 8 structs of three float32s, 96
/// bytes, and between 4 and 8 tables of three float32s, 112 and 224 bytes.
const MIN_VIEW_RUN: usize = 128;

/// The read of a field's value, which `suffix` follows
struct Read<'d> {
    field: &'d Field,
    expression: Expr,
    suffix: &'static str,
}

/// Where a table's `fields()` reads it from
#[derive(Clone, Copy)]
enum TableAt {
    /// A message's root, through its reader
    Root,
    /// A nested table's position, as its static `read()` takes it
    Position,
    /// Fixed fields read with the parent's reader and an explicit end
    Bounded,
    /// A fixed table's in-place reads when it also has bounded callers.
    /// Its public constructor and static read accept an optional end.
    Shared,
}

impl TableAt {
    fn takes_end(self) -> bool {
        matches!(self, Self::Bounded | Self::Shared)
    }
}

/// How to read a table or struct nested in another definition
#[derive(Clone, Copy)]
enum ReadAs {
    /// A reader for the nested value
    Reader,
    /// All of its fields, as a static `read()` reads them
    Fields,
}

/// Where a message's generated serializer writes it
#[derive(Clone, Copy)]
enum Output {
    /// Into new bytes, as `serialize()` does
    New,
    /// Into new bytes or the caller's, as the `#serializeSized()` of a
    /// message with strings does, which counts them, where its `serialize()`
    /// encodes them into the string scratch, and its `serializeInto()`
    /// writes forward into bytes with room for the most that its fields can
    /// take
    Sized,
    /// Into the caller's bytes, as `serializeInto()` does
    Into,
    /// Into the caller's bytes, as the `#serializeIntoSized()` of a message
    /// written field by field without strings does, which counts the table,
    /// where its `serializeInto()` writes it forward into bytes with room for
    /// the most that its fields can take. A message with strings counts it
    /// with its `#serializeSized()`
    IntoSized,
}

impl Output {
    /// Whether the bytes are new, and so zero. A message that
    /// `#serializeSized()` writes into the caller's bytes too is written
    /// field by field, through the writer alone, which writes every byte.
    const fn is_new(self) -> bool {
        matches!(self, Self::New | Self::Sized)
    }
}

pub fn generate(
    schema: &Schema,
    stem: &str,
    header: &str,
    options: &Options,
    typed: bool,
) -> Vec<GeneratedFile> {
    let fixed = FixedSizes::new(schema, MAX_WHOLE_TABLE);
    let runtime = options.runtime.as_deref().unwrap_or(RUNTIME);
    let generator = Generator {
        schema,
        declared: declared_names(schema),
        typed,
        reads: Reads::of(schema),
        runs: Runs::of(schema, &fixed),
        shared_writers: shared_writers(schema, &fixed),
        wholes: whole_messages(schema, &fixed),
        fixed,
        strings: NestedStrings::new(schema),
        standard_runtime: runtime == RUNTIME,
    };

    let mut writer = CodeWriter::new(STYLE.indent);
    writer.line(format!("// {header}"));
    writer.blank();
    generator.imports(&mut writer, runtime);

    for enumeration in &schema.enums {
        writer.blank();
        generator.enumeration(&mut writer, enumeration);
    }

    for class in class_order(schema) {
        writer.blank();
        match class {
            Class::Definition(index) => {
                let definition = schema.definition(index);
                match definition.kind {
                    Kind::Message(layout) => generator.message(&mut writer, index, layout),
                    Kind::Table(_) => generator.table(&mut writer, index),
                    Kind::Struct(_) => generator.structure(&mut writer, index),
                }
                writer.blank();
                generator.fields_type(&mut writer, definition);
            }
            Class::View(index) => {
                let definition = schema.definition(index);
                if matches!(definition.kind, Kind::Struct(_)) {
                    generator.struct_array_view(&mut writer, definition);
                } else {
                    generator.vector_view(&mut writer, index);
                }
            }
        }
    }

    let extension = if typed { "ts" } else { "js" };
    vec![GeneratedFile {
        path: format!("{}.{extension}", module_name(stem)),
        contents: writer.finish(),
    }]
}

/// The name of a schema's module, its file name in kebab-case, as TypeScript
/// and JavaScript name modules: with a `-` for each `_`, and its other
/// characters as they are, such as `point-cloud` of `point_cloud.v1.tafla`
fn module_name(stem: &str) -> String {
    stem.replace('_', "-")
}

/// A class of the generated module
#[derive(Clone, Copy)]
enum Class {
    /// A message's, table's or struct's, with the interface of its fields
    Definition(usize),
    /// The view of a vector of tables, or of an array of structs, that holds
    /// the definition
    View(usize),
}

impl Class {
    /// Its position among every possible class of the schema
    fn slot(self) -> usize {
        match self {
            Self::Definition(index) => 2 * index,
            Self::View(index) => 2 * index + 1,
        }
    }
}

/// The classes in the schema's order, except that each comes after the
/// classes that its code reads: a table after its nested tables and structs,
/// the views of its vectors and arrays of structs and the vectors' items, and
/// a view after its items.
///
/// A method that reads an exported class declared after its own, as
/// `new Pair()` in a getter of `Item` does, checks first that the class is
/// initialized. V8's optimizing compiler lets the receiver of a method
/// escape wherever the method can throw, as that check can, for the stack
/// trace's `getThis()`. So a getter of a nested table, even inlined into a
/// loop, kept its parent's reader on the heap, and summing a vector of 100
/// nested tables through `get(i).pair()` allocated 4 KB. V8 reads a class
/// declared before the method without a check.
///
/// Only vectors nest a table in itself, so a cycle of tables passes through
/// a view, which comes before its items. Its `get()` then checks its items'
/// class, and keeps the view, made once per vector, on the heap, rather than
/// the getters of the items that create it.
fn class_order(schema: &Schema) -> Vec<Class> {
    let definitions = &schema.definitions;
    let components = strongly_connected_components(definitions, Definition::held_tables);

    // The tables that a table of their own component holds in a vector,
    // whose views lie in a cycle
    let mut view_first = vec![false; definitions.len()];
    for (index, definition) in definitions.iter().enumerate() {
        for field in &definition.fields {
            if let FieldType::Vector(item) = field.field_type
                && components[item] == components[index]
            {
                view_first[item] = true;
            }
        }
    }

    // The classes that a class reads, which come before it. A table's static
    // `size()` and `write()` read the class of its vectors' items, which
    // comes before it unless both lie in a cycle, where only those static
    // methods check it. Without those edges in cycles, and the edges from
    // the views first to their items, the classes have no cycles.
    let read = |class: Class| -> std::vec::IntoIter<Class> {
        let mut classes = Vec::new();
        match class {
            Class::Definition(index) => {
                for field in &definitions[index].fields {
                    match field.field_type {
                        FieldType::Table(nested) | FieldType::Struct(nested) if nested != index => {
                            classes.push(Class::Definition(nested));
                        }
                        FieldType::Vector(item) => {
                            classes.push(Class::View(item));
                            if components[item] != components[index] {
                                classes.push(Class::Definition(item));
                            }
                        }
                        FieldType::StructArray(item) => classes.push(Class::View(item)),
                        _ => {}
                    }
                }
            }
            Class::View(index) if !view_first[index] => classes.push(Class::Definition(index)),
            Class::View(_) => {}
        }
        classes.into_iter()
    };

    // Each class is visited once, from a stack rather than by recursion, so
    // that long chains of them don't overflow it
    let mut order = Vec::with_capacity(2 * definitions.len());
    let mut visited = vec![false; 2 * definitions.len()];
    let mut stack = Vec::new();
    let roots = (0..definitions.len()).flat_map(|index| {
        let view = schema.is_item(index).then_some(Class::View(index));
        std::iter::once(Class::Definition(index)).chain(view)
    });

    for root in roots {
        if std::mem::replace(&mut visited[root.slot()], true) {
            continue;
        }
        stack.push((root, read(root)));

        while let Some((class, unvisited)) = stack.last_mut() {
            let class = *class;
            if let Some(next) = unvisited.find(|next| !visited[next.slot()]) {
                visited[next.slot()] = true;
                stack.push((next, read(next)));
            } else {
                order.push(class);
                stack.pop();
            }
        }
    }

    order
}

/// The names of the enums and classes that a schema's module declares. The
/// types of definitions' fields, such as `PointFields`, take no built-in's
/// name.
fn declared_names(schema: &Schema) -> BTreeSet<String> {
    let mut names: BTreeSet<_> = schema.enums.iter().map(|item| item.name.clone()).collect();
    for (index, definition) in schema.definitions.iter().enumerate() {
        names.insert(definition.name.clone());
        if schema.is_item(index) {
            names.insert(view_name(definition));
        }
    }

    names
}

/// The class of the view of an array of structs or a vector of tables
fn view_name(definition: &Definition) -> String {
    let suffix = if definition.is_struct() {
        "Array"
    } else {
        "Vector"
    };

    format!("{}{suffix}", definition.name)
}

struct Generator<'a> {
    schema: &'a Schema,
    /// The names of the enums and classes that the module declares
    declared: BTreeSet<String>,
    /// TypeScript, rather than JavaScript with `JSDoc`
    typed: bool,
    reads: Reads,
    /// The byte length of each nested table whose fields' sizes the schema
    /// fixes, which the generated code writes whole
    fixed: FixedSizes,
    /// Variable-size tables written under both matching and different
    /// offset types. Only these need a second entry for the same width.
    shared_writers: Vec<bool>,
    runs: Runs,
    /// How the generated code writes each message whole, by each
    /// definition's index, and `None` for every other definition
    wholes: Vec<Option<WholeMessage>>,
    /// Which tables hold vectors of strings, which a message's `serialize()`
    /// encodes into the string scratch as its sizer adds them
    strings: NestedStrings,
    /// Whether the code imports tafla's runtime, whose `TableLayout.DEFAULT`
    /// and `TableLayout.create()` have no side effects, so that a message's
    /// layout can be marked as removable
    standard_runtime: bool,
}

/// A table that changes offset type needs its own length check. If a
/// parent of the same width also holds it, that parent already checks the
/// length of both. Keep the two starts only for tables sized by their
/// values. A fixed-size table is written whole or can never fit.
fn shared_writers(schema: &Schema, fixed: &FixedSizes) -> Vec<bool> {
    let mut shared = vec![false; schema.definitions.len()];
    for parent in &schema.definitions {
        for child in parent.held_tables() {
            shared[child] |= parent.offset_type() == schema.definition(child).offset_type();
        }
    }
    for (index, same_width) in shared.iter_mut().enumerate() {
        *same_width = *same_width
            && schema.changes_offsets(index)
            && fixed.table(index).is_none()
            && schema.definition(index).fields.iter().any(size_reads_value);
    }
    shared
}

/// Which structs and nested tables the generated code writes in runs, one
/// after another: those that arrays of structs and vectors of tables of
/// fixed size hold, and the structs and tables in them
struct Runs {
    /// Items of arrays and vectors, which get `writeItemsAt()`
    items: Vec<bool>,
    /// Items and what they hold, which get `writeView()`
    viewed: Vec<bool>,
    /// Whether a `writeView()` writes a float16, which needs `float16Bits()`
    float16: bool,
}

impl Runs {
    fn of(schema: &Schema, fixed: &FixedSizes) -> Self {
        let mut items = vec![false; schema.definitions.len()];
        for field in schema
            .definitions
            .iter()
            .flat_map(|definition| &definition.fields)
        {
            match field.field_type {
                FieldType::StructArray(index) => items[index] = true,
                FieldType::Vector(index) if fixed.table(index).is_some() => items[index] = true,
                _ => {}
            }
        }

        // Structs and tables of fixed size hold neither themselves nor
        // anything but structs and such tables, and each is visited once
        let mut viewed = items.clone();
        let mut float16 = false;
        let mut pending: Vec<usize> = (0..items.len()).filter(|&index| items[index]).collect();
        while let Some(index) = pending.pop() {
            for field in &schema.definition(index).fields {
                float16 |= field.field_type == FieldType::Scalar(Scalar::Float16);
                if let FieldType::Struct(nested) | FieldType::Table(nested) = field.field_type
                    && !viewed[nested]
                {
                    viewed[nested] = true;
                    pending.push(nested);
                }
            }
        }

        Self {
            items,
            viewed,
            float16,
        }
    }
}

/// How the generated code writes a message whole, at constant positions,
/// without a sizer and a writer: one of fields whose sizes the schema fixes,
/// and a string after them, which fits in its offset type
struct WholeMessage {
    /// Its fields of fixed size, which are all of them but the string
    prefix: FixedPrefix,
    /// Its byte length, but for the string's bytes
    length: usize,
}

impl WholeMessage {
    /// Whether a string after its fields ends it
    fn has_string(&self) -> bool {
        self.prefix.has_string()
    }
}

/// How the generated code writes each message whole, by each definition's
/// index, and `None` for every other definition
fn whole_messages(schema: &Schema, fixed: &FixedSizes) -> Vec<Option<WholeMessage>> {
    fixed.whole_messages(schema, |_, prefix| {
        let length = prefix.whole(usize::MAX)?;
        Some(WholeMessage { prefix, length })
    })
}

/// Which tables `fields()` reads whole in one call, which allocates in
/// proportion to the bytes. Every table that a vector holds would read its
/// strings, arrays and vectors each time, which corrupted offsets can point
/// at the same bytes for every item, or at the vector itself, so a vector's
/// items are read whole only when each takes the same bytes to read.
struct Reads {
    /// Tables of scalars, structs and such tables, whose reads take the same
    /// bytes whatever the bytes hold
    fixed: Vec<bool>,
    /// Tables whose `fields()` reads them whole: those whose vectors hold
    /// only fixed tables
    whole: Vec<bool>,
    /// Fixed tables read with an explicit end, including any fixed tables
    /// inside them. They need no new `DataView` to change offset width.
    bounded: Vec<bool>,
    /// Bounded tables that can also read in place, without an end.
    /// A fixed table may need both reads, even several fields deep.
    shared: Vec<bool>,
}

impl Reads {
    fn of(schema: &Schema) -> Self {
        let tables = schema.definitions.len();
        let mut fixed = vec![None; tables];
        let mut whole = vec![None; tables];
        for index in 0..tables {
            Self::fixed(schema, index, &mut fixed);
            Self::whole(schema, index, &mut fixed, &mut whole);
        }

        let bounded = Self::with_descendants(
            schema,
            (0..tables)
                .filter(|&index| fixed[index] == Some(true) && schema.changes_offsets(index)),
        );

        // Start at readers without an end. Through a fixed table, only
        // another field of the same width can keep reading in place.
        // Visit each table once, even when many parents share it.
        let mut shared = vec![false; tables];
        let mut pending: Vec<_> = (0..tables).filter(|&index| !bounded[index]).collect();
        while let Some(index) = pending.pop() {
            let parent = schema.definition(index);
            for child in parent.held_tables() {
                if bounded[child]
                    && !shared[child]
                    && parent.offset_type() == schema.definition(child).offset_type()
                {
                    shared[child] = true;
                    pending.push(child);
                }
            }
        }

        Self {
            fixed: fixed.into_iter().map(|fixed| fixed == Some(true)).collect(),
            whole: whole.into_iter().map(|whole| whole == Some(true)).collect(),
            bounded,
            shared,
        }
    }

    /// The fixed tables at these roots and all the tables they hold.
    fn with_descendants(schema: &Schema, roots: impl Iterator<Item = usize>) -> Vec<bool> {
        let mut marked = vec![false; schema.definitions.len()];
        let mut pending: Vec<_> = roots.collect();
        while let Some(index) = pending.pop() {
            if !marked[index] {
                marked[index] = true;
                pending.extend(schema.definition(index).held_tables());
            }
        }
        marked
    }

    fn at(&self, index: usize) -> TableAt {
        if !self.bounded[index] {
            TableAt::Position
        } else if self.shared[index] {
            TableAt::Shared
        } else {
            TableAt::Bounded
        }
    }

    // Each is worked out once, since a table can nest another in many
    // fields, and walking every path would take exponential time. Only
    // vectors can nest a table in itself, and neither follows one into a
    // table that isn't fixed, so both end.

    fn fixed(schema: &Schema, index: usize, fixed: &mut [Option<bool>]) -> bool {
        if let Some(known) = fixed[index] {
            return known;
        }

        // A field that may be missing is read after a check, by its getter
        let mut result = !schema.definition(index).has_missing_fields();
        if !result {
            fixed[index] = Some(false);
            return false;
        }

        for field in &schema.definition(index).fields {
            result = match field.field_type {
                FieldType::Scalar(_) | FieldType::Struct(_) => true,
                FieldType::Table(table) => Self::fixed(schema, table, fixed),
                _ => false,
            };
            if !result {
                break;
            }
        }
        fixed[index] = Some(result);

        result
    }

    fn whole(
        schema: &Schema,
        index: usize,
        fixed: &mut [Option<bool>],
        whole: &mut [Option<bool>],
    ) -> bool {
        if let Some(known) = whole[index] {
            return known;
        }

        let mut result = !schema.definition(index).has_missing_fields();
        if !result {
            whole[index] = Some(false);
            return false;
        }

        for field in &schema.definition(index).fields {
            result = match field.field_type {
                FieldType::Table(table) => Self::whole(schema, table, fixed, whole),
                FieldType::Vector(table) => Self::fixed(schema, table, fixed),
                _ => true,
            };
            if !result {
                break;
            }
        }
        whole[index] = Some(result);

        result
    }
}

impl Generator<'_> {
    /// The runtime's functions that the code imports, in natural order
    fn function_imports(&self) -> Vec<String> {
        let wholes = &self.wholes;
        let has_whole_string = wholes.iter().flatten().any(WholeMessage::has_string);
        let has_runs = self.runs.items.iter().any(|&item| item);
        // A table's arrays of scalars add their elements to its room with
        // arrayRoom(), and its vectors of strings with stringVectorRoom()
        let has_arrays = self
            .schema
            .definitions
            .iter()
            .flat_map(|definition| &definition.fields)
            .any(|field| matches!(field.field_type, FieldType::Array(_)));

        let mut values = Vec::new();
        if has_arrays {
            values.push("arrayRoom".to_owned());
        }
        let scratch = self.scratch_functions(wholes);
        let has_scratch = !scratch.is_empty() || self.has_scratch_vectors();
        values.extend(scratch);
        if self.runs.float16 {
            // Before holdsScratchStrings() and after the other scratch
            // functions, which the natural order puts it between
            let position = values.partition_point(|name| name.as_str() < "float16Bits");
            values.insert(position, "float16Bits".to_owned());
        }
        values.extend(self.read_functions());
        if self.has_string_vectors() {
            values.push("stringVectorRoom".to_owned());
        }
        if has_scratch {
            values.push("takeStringScratch".to_owned());
        }
        if has_whole_string {
            values.push("utf8Length".to_owned());
        }
        if has_runs {
            values.push("viewOf".to_owned());
        }
        values.extend(self.write_functions(wholes));
        if has_whole_string {
            values.push("writeUtf8".to_owned());
        }
        values
    }

    fn imports(&self, writer: &mut CodeWriter, runtime: &str) {
        let kinds = |predicate: fn(&Kind) -> bool| {
            self.schema
                .definitions
                .iter()
                .any(|definition| predicate(&definition.kind))
        };
        let has_message = kinds(|kind| matches!(kind, Kind::Message(_)));
        let has_nested = kinds(|kind| matches!(kind, Kind::Table(_)));
        let has_table = has_message || has_nested;
        let has_struct = kinds(|kind| matches!(kind, Kind::Struct(_)));
        let versioned = kinds(|kind| {
            matches!(
                kind,
                Kind::Message(Layout {
                    version: Some(_),
                    ..
                })
            )
        });

        // Messages written field by field make sizers and forward writers,
        // messages written whole make bytes with TableWriter's static
        // functions, and tables take sizers and writers
        let wholes = &self.wholes;
        let has_whole = wholes.iter().any(Option::is_some);
        let has_sized = self
            .schema
            .definitions
            .iter()
            .zip(wholes)
            .any(|(definition, whole)| {
                matches!(definition.kind, Kind::Message(_)) && whole.is_none()
            });

        // A lowercase namespace keeps scalar view names available to
        // schemas. Static member access lets bundlers drop unused classes.
        if self
            .schema
            .definitions
            .iter()
            .flat_map(|d| &d.fields)
            .any(|field| matches!(field.field_type, FieldType::Array(scalar) if scalar.size() > 1))
        {
            writer.line(format!("import * as views from '{runtime}';"));
        }

        // The names are listed in the order that the TypeScript project's
        // oxlint configuration checks: functions, then classes, then types,
        // each in natural order, such as `writeUint8` before `writeUint16`
        let mut values = self.function_imports();
        let mut nested = self.nested_functions();
        let aligned = self.aligned_functions();
        if !self.standard_runtime {
            // Another runtime is one module, which exports these too. The
            // getters follow float16Bits, the others precede it, and the
            // writes of aligned vectors follow the reads.
            let (reads, others): (Vec<_>, Vec<_>) = nested
                .iter()
                .cloned()
                .partition(|name| name.starts_with("get"));
            for functions in [others, reads, aligned.clone()] {
                let Some(first) = functions.first() else {
                    continue;
                };
                let position = values.partition_point(|name| name < first);
                values.splice(position..position, functions);
            }
        }

        // (class, whether it's only a type here)
        let mut classes = Vec::new();
        if versioned {
            classes.push(("DecodeError", false));
        }
        if self.has_string_vectors() {
            classes.push(("StringVector", false));
        }
        if has_struct {
            classes.push(("StructWriter", false));
        }
        if has_message || (0..self.schema.definitions.len()).any(|i| self.needs_layout(i)) {
            classes.push(("TableLayout", false));
        }
        if has_table {
            classes.push(("TableReader", !has_message));
        }
        if has_sized || has_nested {
            classes.push(("TableSizer", !has_sized));
        }
        if has_whole || has_sized || has_nested {
            classes.push(("TableWriter", !(has_whole || has_sized)));
        }

        let (types, classes): (Vec<_>, Vec<_>) =
            classes.into_iter().partition(|&(_, type_only)| type_only);
        values.extend(classes.into_iter().map(|(name, _)| name.to_owned()));
        let mut types: Vec<&str> = types.into_iter().map(|(name, _)| name).collect();
        // TypeScript imports types with the values, and JavaScript in JSDoc
        if self.typed {
            values.extend(types.drain(..).map(|name| format!("type {name}")));
        }

        if !types.is_empty() {
            writer.line(format!(
                "/** @import {{ {} }} from '{runtime}' */",
                types.join(", ")
            ));
        }
        import_statement(writer, &values, runtime);
        if self.standard_runtime {
            nested.extend(aligned);
            import_statement(writer, &nested, GENERATED_RUNTIME);
        }
    }

    /// The functions of the runtime's entry for generated code that write
    /// the aligned vectors of tables, if the schema has any
    fn aligned_functions(&self) -> Vec<String> {
        let aligns = self
            .schema
            .definitions
            .iter()
            .flat_map(|definition| &definition.fields)
            .any(|field| self.schema.item_alignment(field).is_some());

        if aligns {
            vec![
                "setItemEndAligned".to_owned(),
                "setVectorAligned".to_owned(),
            ]
        } else {
            Vec::new()
        }
    }

    /// The functions of the runtime's entry for generated code that the code
    /// imports, in natural order: the end of a table written with its own
    /// offset type, and the reads of tables whose offset type differs from
    /// their parent's
    fn nested_functions(&self) -> Vec<String> {
        let ends = (0..self.schema.definitions.len())
            .any(|index| self.schema.changes_offsets(index) && self.fixed.table(index).is_none());

        ends.then(|| "endTableWithOffsetType".to_owned())
            .into_iter()
            .chain(self.nested_reads())
            .collect()
    }

    /// The runtime's functions of its string scratch, but for
    /// `takeStringScratch`, which the others imply, in the order that the
    /// runtime exports them. A message with strings of its own encodes them
    /// into the scratch: one written whole its string's UTF-8, and any other
    /// its strings with their counts, after which it asks whether the
    /// scratch still holds them if sizing it read its fields.
    fn scratch_functions(&self, wholes: &[Option<WholeMessage>]) -> Vec<String> {
        let scratches = |whole: bool, checked: bool| {
            self.schema
                .definitions
                .iter()
                .zip(wholes)
                .any(|(definition, written_whole)| {
                    matches!(definition.kind, Kind::Message(_))
                        && has_strings(definition)
                        && written_whole.is_some() == whole
                        && (!checked || sizes_by_values(definition))
                })
        };

        let mut functions = Vec::new();
        if scratches(true, false) || scratches(false, false) {
            functions.push("copyScratchStrings".to_owned());
        }
        if scratches(false, false) {
            functions.push("encodeScratchString".to_owned());
        }
        if scratches(true, false) {
            functions.push("encodeScratchUtf8".to_owned());
        }
        if scratches(false, true) {
            functions.push("holdsScratchStrings".to_owned());
        }

        functions
    }

    /// Whether a message of the schema holds vectors of strings, which its
    /// `serialize()` has its sizer encode into the string scratch
    fn has_scratch_vectors(&self) -> bool {
        self.schema
            .definitions
            .iter()
            .any(|definition| self.holds_scratch_vectors(definition))
    }

    /// Whether `definition` is a message that holds vectors of strings: its
    /// own, or in its tables
    fn holds_scratch_vectors(&self, definition: &Definition) -> bool {
        matches!(definition.kind, Kind::Message(_))
            && definition
                .fields
                .iter()
                .any(|field| self.strings.field(field.field_type))
    }

    /// Whether a table of the schema holds a vector of strings, whose
    /// getter returns the runtime's `StringVector`
    fn has_string_vectors(&self) -> bool {
        self.schema
            .definitions
            .iter()
            .flat_map(|definition| &definition.fields)
            .any(|field| field.field_type == FieldType::StringVector)
    }

    /// The reads of tables whose offset type differs from their parent's,
    /// each a function of its own, so that a bundle holds only the reads of
    /// the offset types that its schema declares
    fn nested_reads(&self) -> impl Iterator<Item = String> {
        let mut field_widths = 0;
        let mut table_reader = false;
        let mut item_widths = 0;
        let mut shared_bounds = false;
        let mut item_end = false;
        let mut item_reader = false;
        for (index, definition) in self.schema.definitions.iter().enumerate() {
            let bounded = self.reads.bounded[index];
            if bounded {
                // The three slot widths, 1, 2 and 4, are distinct bits.
                field_widths |= definition.offset_type().size();
            }

            let vector = definition.is_table() && self.schema.is_item(index);
            item_end |= vector && bounded;
            if vector && self.schema.item_bounds(index) != ItemBounds::InPlace {
                if !bounded {
                    item_reader = true;
                } else if let Some(width) = self.schema.bounded_vector_offset_type(index) {
                    item_widths |= width.size();
                } else {
                    shared_bounds = true;
                }
            }
            table_reader |= definition.fields.iter().any(|field| {
                matches!(field.field_type, FieldType::Table(child)
                    if !self.reads.bounded[child]
                    && self.schema.definition(child).offset_type() != definition.offset_type()
                )
            });
        }

        let fields = |width: OffsetType| {
            (field_widths & width.size() != 0).then_some(bounded_field_reader(width))
        };
        let bounds = |width: OffsetType| {
            (item_widths & width.size() != 0).then_some(bounded_item_reader(Some(width)))
        };
        [
            fields(OffsetType::Uint8),
            fields(OffsetType::Uint16),
            fields(OffsetType::Uint32),
            table_reader.then_some("getTableReader"),
            shared_bounds.then_some(bounded_item_reader(None)),
            bounds(OffsetType::Uint8),
            bounds(OffsetType::Uint16),
            bounds(OffsetType::Uint32),
            item_end.then_some("getVectorItemEnd"),
            item_reader.then_some("getVectorItemReader"),
        ]
        .into_iter()
        .flatten()
        .map(str::to_owned)
    }

    /// Reads of structs and small messages straight from the bytes, in the
    /// order that the runtime exports the functions
    fn read_functions(&self) -> Vec<String> {
        // A bool is read and written as the uint8 that stores it
        let mut stored = Vec::new();
        let mut strings = false;
        for definition in &self.schema.definitions {
            if reads_from_bytes(definition) {
                // Every field starts with a read of its offset.
                stored.push(Scalar::Uint32);
            } else if !definition.is_struct() {
                continue;
            }

            for field in &definition.fields {
                match field.field_type {
                    FieldType::Scalar(scalar) => stored.push(scalar.stored()),
                    FieldType::String => strings = true,
                    _ => {}
                }
            }
        }

        let mut functions = scalar_functions("read", &stored);
        if strings {
            let at = functions.partition_point(|name| name.as_str() < "readString");
            functions.insert(at, "readString".to_owned());
        }

        functions
    }

    /// The write functions of the scalars that structs, nested tables of
    /// fixed size and messages written whole hold, such as `writeUint32`, in
    /// the order that the runtime exports them. Their offsets are written as
    /// bytes.
    fn write_functions(&self, wholes: &[Option<WholeMessage>]) -> Vec<String> {
        let stored: Vec<Scalar> = self
            .schema
            .definitions
            .iter()
            .enumerate()
            .filter(|&(index, definition)| match definition.kind {
                Kind::Struct(_) => true,
                Kind::Table(_) => self.fixed.table(index).is_some(),
                Kind::Message(_) => wholes[index].is_some(),
            })
            .flat_map(|(_, definition)| &definition.fields)
            .filter_map(|field| match field.field_type {
                FieldType::Scalar(scalar) => Some(scalar.stored()),
                _ => None,
            })
            .collect();

        scalar_functions("write", &stored)
    }

    /// The static layout of a message or nested table, which the class
    /// creates as it's defined.
    ///
    /// A bundler keeps a class whose static fields may have side effects,
    /// and with it the runtime's code that the class reads, wherever a
    /// consumer imports any other class of the module. For all that a bundler
    /// knows, reading `TableLayout.DEFAULT` or the class's `FORMAT_VERSION`
    /// may have side effects, as may calling `TableLayout.create()`, and a
    /// `@__PURE__` annotation of the call covers neither read. So the layout
    /// is the result of an arrow function, called at once and annotated as a
    /// whole, which a bundler leaves out with the class when nothing reads
    /// the class, and which runs as the class is defined wherever something
    /// does, or a build leaves the annotation out.
    ///
    /// Only tafla's runtime promises that its layouts have no side effects,
    /// so another runtime's layout is created as it's written.
    fn layout(&self, writer: &mut CodeWriter, layout: Layout, name: &str, member: &str) {
        let initializer = format!("{}{member} = ", self.static_readonly());
        let expression = layout_expression(layout, name);
        if !self.standard_runtime {
            writer.statement(&STYLE, &initializer, &expression, ";");
            return;
        }

        let annotated = format!("{initializer}/* @__PURE__ */ (() =>");
        let flat = format!("{annotated} {})();", expression.flat());
        if writer.fits(&STYLE, &flat) {
            writer.line(flat);
        } else {
            // As oxfmt breaks it: the arrow's body on a line of its own
            writer.line(annotated);
            writer.indent();
            writer.statement(&STYLE, "", &expression, ")();");
            writer.dedent();
        }
    }

    fn message(&self, writer: &mut CodeWriter, index: usize, layout: Layout) {
        let definition = self.schema.definition(index);
        let name = &definition.name;

        writer.lines(&doc_comment(&schema_docs(&definition.docs)));
        writer.open(format!("export class {name} {{"));

        if let Some(version) = layout.version {
            writer.lines(&doc_comment(&[
                "The version of the format, which the header carries and the".to_owned(),
                "constructor checks".to_owned(),
            ]));
            writer.line(format!(
                "{}FORMAT_VERSION = {version};",
                self.static_readonly()
            ));
            writer.blank();
        }
        if let Some(since) = layout.since {
            writer.lines(&doc_comment(&[
                "The first version of the format that the constructor reads, which".to_owned(),
                "returns `undefined` for the fields that later versions added".to_owned(),
            ]));
            writer.line(format!(
                "{}FIRST_VERSION = {since};",
                self.static_readonly()
            ));
            writer.blank();
        }

        self.layout(writer, layout, name, "#LAYOUT");
        writer.blank();
        self.private_field(writer, "reader", "TableReader");
        let holds_version = definition.holds_version();
        if holds_version {
            self.private_field(writer, "version", "number");
        }
        writer.blank();

        self.constructor(writer, name, layout, holds_version);
        writer.blank();

        if layout.version.is_some() {
            self.version_of(writer, name);
            writer.blank();
        }

        self.serializer(writer, index, layout, Output::New);
        writer.blank();
        if has_strings(definition) {
            self.serializer(writer, index, layout, Output::Sized);
            writer.blank();
        }
        if self.wholes[index].is_some() {
            self.serializer(writer, index, layout, Output::Into);
        } else {
            self.forward_serializer(writer, index, layout);
            if !has_strings(definition) {
                writer.blank();
                self.serializer(writer, index, layout, Output::IntoSized);
            }
        }

        if self.reads.whole[index] {
            writer.blank();
            self.message_read(writer, definition);
        }
        self.getters(writer, definition, TableAt::Root);
        if self.reads.whole[index] {
            writer.blank();
            self.fields_reader(writer, definition, TableAt::Root);
        }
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
        let bytes = self.built_in("Uint8Array");
        let mut tags = vec![format!("@param {{{bytes}}} bytes")];
        if layout.since.is_some() {
            tags.push("@throws {DecodeError} If `bytes` are in a format version before".to_owned());
            tags.push("`FIRST_VERSION` or after `FORMAT_VERSION`.".to_owned());
        } else if layout.version.is_some() {
            tags.push("@throws {DecodeError} If `bytes` are in another format version.".to_owned());
        }
        self.doc(writer, &[], &tags);
        writer.open(format!("constructor(bytes{}) {{", self.annotation(&bytes)));
        writer.statement(
            &STYLE,
            "this._reader = ",
            &call(
                "new TableReader",
                vec![text("bytes"), text(format!("{name}.#LAYOUT"))],
            ),
            ";",
        );
        if layout.since.is_some() {
            writer.blank();
            writer.line("const version = this._reader.version();");
            let first = format!("version < {name}.FIRST_VERSION");
            let last = format!("version > {name}.FORMAT_VERSION");
            let condition = format!("if ({first} || {last}) {{");
            // In a constructor, indented twice, or as oxfmt breaks a
            // condition wider than that, an operand to a line
            if 2 * STYLE.indent.len() + condition.len() <= STYLE.width {
                writer.open(condition);
            } else {
                writer.line("if (");
                writer.indent();
                writer.line(format!("{first} ||"));
                writer.line(last);
                writer.dedent();
                writer.open(") {");
            }
            let detail = Expr::Object(vec![
                ("kind".to_owned(), "'version-outside-range'".to_owned()),
                ("version".to_owned(), "version".to_owned()),
                ("first".to_owned(), format!("{name}.FIRST_VERSION")),
                ("last".to_owned(), format!("{name}.FORMAT_VERSION")),
            ]);
            writer.statement(
                &STYLE,
                "throw ",
                &call("new DecodeError", vec![detail]),
                ";",
            );
            writer.close("}");
            if holds_version {
                writer.line("this._version = version;");
            }
        } else if layout.version.is_some() {
            writer.blank();
            writer.line("const version = this._reader.version();");
            writer.open(format!("if (version !== {name}.FORMAT_VERSION) {{"));
            let detail = Expr::Object(vec![
                ("kind".to_owned(), "'unsupported-version'".to_owned()),
                ("version".to_owned(), "version".to_owned()),
                ("supported".to_owned(), format!("{name}.FORMAT_VERSION")),
            ]);
            writer.statement(
                &STYLE,
                "throw ",
                &call("new DecodeError", vec![detail]),
                ";",
            );
            writer.close("}");
        }
        writer.close("}");
    }

    /// A message's `serialize()`, which writes it into new bytes, or its
    /// `serializeInto()`, which writes it into the caller's. Each has a body
    /// of its own, rather than calling one that both share, so that adding
    /// `serializeInto()` leaves `serialize()`'s code, and how V8 inlines the
    /// writers' calls into it, as it was.
    fn serializer(&self, writer: &mut CodeWriter, index: usize, layout: Layout, output: Output) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        self.serializer_signature(writer, index, output);

        let scratch = matches!(output, Output::New) && has_strings(definition);
        if let Some(whole) = &self.wholes[index] {
            if scratch {
                self.whole_message_scratch_writes(writer, definition, whole);
            } else {
                self.whole_message_writes(writer, definition, whole, output);
            }
            writer.close("}");
            return;
        }

        let strings = scratch.then(|| {
            let strings = ScratchStrings::of(definition, layout);
            strings.encodes(writer, name);
            writer.blank();
            strings
        });

        let mut arguments = vec![
            text(definition.fields.len().to_string()),
            text(format!("{name}.#LAYOUT")),
        ];
        let scratch_vectors =
            matches!(output, Output::New) && self.holds_scratch_vectors(definition);
        let sizer = if scratch_vectors {
            if let Some(strings) = &strings {
                arguments.extend(strings.continues());
            } else {
                writer.line(
                    "// Its vectors of strings are encoded once, into the string scratch, as",
                );
                writer.line("// the sizer adds them, and copied into the table");
                arguments.extend([text("takeStringScratch(0, 0)"), text("0")]);
            }
            "TableSizer.withStringScratch"
        } else {
            "new TableSizer"
        };
        writer.statement(&STYLE, "const sizer = ", &call(sizer, arguments), ";");
        match &strings {
            Some(strings) => self.scratch_sizes(writer, definition, strings),
            None => self.sizes(writer, definition),
        }
        writer.blank();
        writer.line(match output {
            // Its writer copies the vectors that the sizer encoded
            Output::New if scratch_vectors => "const writer = sizer.stringScratchWriter();",
            Output::New => "const writer = sizer.writer();",
            Output::Sized | Output::Into | Output::IntoSized => {
                "const writer = sizer.writer(bytes);"
            }
        });
        match &strings {
            Some(strings) => {
                strings.copies(writer, name);
                strings.offsets(writer);
                writer.blank();
                self.scratch_writes(writer, definition, strings);
            }
            None => self.writes(writer, definition),
        }
        writer.blank();
        writer.line("return writer.bytes();");
        writer.close("}");
    }

    /// The documentation and signature of a message's `#serializeSized()`,
    /// which `serializeInto()` also calls for a message written field by
    /// field, with the caller's bytes
    fn sized_signature(&self, writer: &mut CodeWriter, index: usize) {
        let bytes = self.built_in("Uint8Array");
        let name = &self.schema.definition(index).name;
        let fields = ("fields", format!("{name}Fields"));

        // A message written whole writes into the caller's bytes with its
        // `serializeInto()` alone
        if self.wholes[index].is_some() {
            self.doc(
                writer,
                &[
                    format!(
                        "Writes {} with every field, as `serialize()` does when",
                        article(name)
                    ),
                    "its strings may need more room than the string scratch keeps, or".to_owned(),
                    "the scratch was taken while it sized the table: it counts each".to_owned(),
                    "string's UTF-8, and then encodes it. It reads again the fields that"
                        .to_owned(),
                    "`serialize()` read before it, so their getters run once more".to_owned(),
                ],
                &[
                    format!("@param {{{name}Fields}} fields"),
                    format!("@returns {{{bytes}}}"),
                ],
            );
            self.signature(writer, "static #serializeSized", &[fields], &bytes);
            return;
        }
        self.doc(
            writer,
            &wrap(&format!(
                "Writes {} with every field, as `serialize()` does when its \
                     strings may need more room than the string scratch keeps, or the \
                     scratch was taken while it sized the table, and as \
                     `serializeInto()` does when `bytes` may be shorter than the most \
                     bytes that its fields can take: it counts each string's UTF-8, \
                     and then encodes it. It reads again the fields that its caller \
                     read before it, so their getters run once more",
                article(name)
            )),
            &[
                format!("@param {{{name}Fields}} fields"),
                format!("@param {{{bytes}}} [bytes] Bytes to write into from their start,"),
                "rather than new bytes".to_owned(),
                format!("@returns {{{bytes}}}"),
                "@throws {RangeError} If `bytes` are shorter than the table, before".to_owned(),
                "any of them is written.".to_owned(),
            ],
        );
        self.signature(
            writer,
            "static #serializeSized",
            &[fields, ("bytes?", bytes.clone())],
            &bytes,
        );
    }

    /// The documentation of a message's serializer, and its signature, which
    /// opens it
    fn serializer_signature(&self, writer: &mut CodeWriter, index: usize, output: Output) {
        let bytes = self.built_in("Uint8Array");
        let name = &self.schema.definition(index).name;
        let fields = ("fields", format!("{name}Fields"));

        match output {
            Output::New => {
                self.doc(
                    writer,
                    &[format!("Writes {} with every field", article(name))],
                    &[
                        format!("@param {{{name}Fields}} fields"),
                        format!("@returns {{{bytes}}}"),
                    ],
                );
                self.signature(writer, "static serialize", &[fields], &bytes);
            }
            Output::Sized => self.sized_signature(writer, index),
            Output::Into => {
                self.doc(
                    writer,
                    &wrap(&self.forward_doc(index)),
                    &[
                        format!("@param {{{name}Fields}} fields"),
                        format!("@param {{{bytes}}} bytes"),
                        format!("@returns {{{bytes}}}"),
                        "@throws {RangeError} If `bytes` are shorter than the table, before"
                            .to_owned(),
                        "any of them is written.".to_owned(),
                    ],
                );
                self.signature(
                    writer,
                    "static serializeInto",
                    &[fields, ("bytes", bytes.clone())],
                    &bytes,
                );
            }
            Output::IntoSized => {
                self.doc(
                    writer,
                    &wrap(&format!(
                        "Writes {} with every field into the start of `bytes`, as \
                         `serializeInto()` does when they may be shorter than the most \
                         bytes that its fields can take: it counts the table's bytes, \
                         and then writes them. It reads again the fields that \
                         `serializeInto()` read for their lengths, so their getters \
                         run once more",
                        article(name)
                    )),
                    &[
                        format!("@param {{{name}Fields}} fields"),
                        format!("@param {{{bytes}}} bytes"),
                        format!("@returns {{{bytes}}}"),
                        "@throws {RangeError} If `bytes` are shorter than the table, before"
                            .to_owned(),
                        "any of them is written.".to_owned(),
                    ],
                );
                self.signature(
                    writer,
                    "static #serializeIntoSized",
                    &[fields, ("bytes", bytes.clone())],
                    &bytes,
                );
            }
        }
    }

    /// The prose of a message's `serializeInto()`, which tells, but for a
    /// message of fields of fixed sizes alone, what room its fields need to
    /// be written in one pass
    fn forward_doc(&self, index: usize) -> String {
        let name = article(&self.schema.definition(index).name);
        let mut doc = format!(
            "Writes {name} with every field into the start of `bytes`, rather \
             than into new bytes, and returns the view of them that holds it. \
             The view, and what's read from it, change when the bytes are \
             written again. Reusing bytes saves allocating and zeroing new \
             ones, which takes longest for large tables."
        );
        match &self.wholes[index] {
            Some(whole) if !whole.has_string() => {}
            Some(_) => doc.push_str(
                " Bytes with room for 3 bytes of UTF-8 for each UTF-16 code unit \
                 of its string, and 4 to spare, have it encoded once, straight \
                 into them, rather than counted first.",
            ),
            None => {
                doc.push_str(
                    " Bytes with room for the most bytes that its fields can take \
                     are written in one pass, without counting the table first",
                );
                doc.push_str(if self.holds_strings(index) {
                    ": that room counts 3 bytes of UTF-8 for each UTF-16 code \
                     unit of a string, and 4 to spare, and each string is encoded \
                     once, straight into the bytes."
                } else {
                    "."
                });
                doc.push_str(
                    " The getters of its fields may be read more than once, as \
                     many times as the bytes' length takes, so they're to return \
                     the same values each time.",
                );
            }
        }

        doc
    }

    /// Whether the table of `index`, or a table that it nests, has a string
    /// or a vector of strings
    fn holds_strings(&self, index: usize) -> bool {
        let mut seen = vec![false; self.schema.definitions.len()];
        let mut pending = vec![index];
        while let Some(index) = pending.pop() {
            if std::mem::replace(&mut seen[index], true) {
                continue;
            }
            for field in &self.schema.definition(index).fields {
                match field.field_type {
                    FieldType::String | FieldType::StringVector => return true,
                    FieldType::Table(nested) | FieldType::Vector(nested) => pending.push(nested),
                    _ => {}
                }
            }
        }

        false
    }

    /// A message's `serializeInto()`, which writes it forward into the
    /// caller's bytes with a `TableWriter.forward()`, field by field, each
    /// string encoded straight into the table, when they have room for the
    /// most bytes that its fields can take, and that room is no longer than
    /// its offset type addresses, so that the table fits before any byte is
    /// written. Into any other bytes, `#serializeSized()` counts it first,
    /// or `#serializeIntoSized()` for a message without strings, with a
    /// sizer, which throws before writing for a table that doesn't fit, or
    /// a count that isn't one, whose room is NaN.
    fn forward_serializer(&self, writer: &mut CodeWriter, index: usize, layout: Layout) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let fields = definition.fields.len();
        self.serializer_signature(writer, index, Output::Into);

        let width = layout.offset_type.size();
        let (fixed, mut terms) = self.rooms(definition, layout.header_size(), width);
        terms.insert(0, fixed.saturating_add(MAX_CHARACTER_BYTES).to_string());
        let loops = has_varying_items(&self.fixed, definition);
        sum_statement(
            writer,
            if loops {
                "let room = "
            } else {
                "const room = "
            },
            &terms,
        );
        self.room_loops(writer, definition);
        writer.open(format!(
            "if (!(room <= bytes.length && room <= {})) {{",
            max_length(layout.offset_type.size())
        ));
        let sized = call(
            format!(
                "{name}.{}",
                if has_strings(definition) {
                    "#serializeSized"
                } else {
                    "#serializeIntoSized"
                }
            ),
            vec![text("fields"), text("bytes")],
        );
        writer.statement(&STYLE, "return ", &sized, ";");
        writer.close("}");
        writer.blank();

        let forward = call(
            "TableWriter.forward",
            vec![
                text("bytes"),
                text(fields.to_string()),
                text(format!("{name}.#LAYOUT")),
            ],
        );
        writer.statement(&STYLE, "const writer = ", &forward, ";");
        self.writes(writer, definition);
        writer.blank();
        writer.line(format!("return writer.finish({name}.#LAYOUT);"));
        writer.close("}");
    }

    /// The most bytes that a table's fields take, with its `header` bytes
    /// and its offsets, of `width` bytes: the bytes of fields of fixed
    /// sizes, each string's count, and the most padding of its arrays and
    /// nested tables, which it returns as a number, and the terms of the
    /// fields whose sizes vary. An optional field's fixed bytes are counted
    /// whether it's present or not, and its term is 0 when it's missing.
    /// The items of vectors of tables of varying sizes are added by
    /// [`Generator::room_loops`].
    fn rooms(&self, definition: &Definition, header: usize, width: usize) -> (u64, Vec<String>) {
        let mut fixed = offsets_room(header, definition.fields.len(), width);
        let mut terms = Vec::new();
        for field in &definition.fields {
            let value = format!("fields.{}", identifier(&field.name));
            let room = FieldRoom::of(self.schema, &self.fixed, field, width);
            fixed = fixed.saturating_add(room.fixed);
            let term = match room.varying {
                VaryingRoom::None => None,
                VaryingRoom::String { count } => {
                    fixed = fixed.saturating_add(count);
                    Some(format!("{MAX_UNIT_BYTES} * {value}.length"))
                }
                VaryingRoom::StringVector => Some(format!("stringVectorRoom({value}, {width})")),
                // An array-like's length may be any number, which
                // arrayRoom() makes a NaN room unless it's a count
                VaryingRoom::Elements { size } => {
                    Some(format!("arrayRoom({value}.length, {size})"))
                }
                VaryingRoom::Items { stride } => Some(times(stride, &format!("{value}.length"))),
                VaryingRoom::Table(index) => {
                    let table = &self.schema.definition(index).name;
                    Some(format!("{table}.room({value})"))
                }
            };
            if let Some(term) = term {
                terms.push(if field.optional {
                    format!("({value} == null ? 0 : {term})")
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
            let Some(index) = varying_items(&self.fixed, field.field_type) else {
                continue;
            };

            let value = format!("fields.{}", identifier(&field.name));
            if field.optional {
                writer.open(format!("if ({value} != null) {{"));
            }
            writer.open(format!("for (const item of {value}) {{"));
            writer.line(format!(
                "room += {}.room(item);",
                self.schema.definition(index).name
            ));
            writer.close("}");
            if field.optional {
                writer.close("}");
            }
        }
    }

    /// A nested table's static `room()`, the most bytes that it takes after
    /// the field or vector that holds it, which a message's `serializeInto()`
    /// adds to its own
    fn room(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let width = definition.offset_type().size();
        let (fixed, mut terms) = self.rooms(definition, 0, width);
        let loops = has_varying_items(&self.fixed, definition);
        // A room that the fields' lengths don't change, as of a table of
        // optional scalars, doesn't read them, and noUnusedParameters
        // would reject a parameter that isn't read
        let parameter = if terms.is_empty() && !loops {
            "_fields"
        } else {
            "fields"
        };
        self.doc(
            writer,
            &[
                format!(
                    "The most bytes that {} takes after the field or vector that",
                    article(name)
                ),
                "holds it, for a forward write of its message".to_owned(),
            ],
            &[
                format!("@param {{{name}Fields}} {parameter}"),
                "@returns {number}".to_owned(),
            ],
        );
        self.signature(
            writer,
            "static room",
            &[(parameter, format!("{name}Fields"))],
            "number",
        );

        terms.insert(0, fixed.to_string());
        // When the bound exceeds the child's limit the actual length
        // might still fit. Force the message through its checked sizer.
        let check = self.schema.changes_offsets(index) && width < 4;
        if loops || check {
            let declaration = if loops {
                "let room = "
            } else {
                "const room = "
            };
            sum_statement(writer, declaration, &terms);
            self.room_loops(writer, definition);
            writer.blank();
            if check {
                // A schema can declare Infinity. Use the same numeric
                // expression that bundlers emit for the unshadowed global.
                writer.line(format!(
                    "return room <= {} ? room : 1 / 0;",
                    max_length(width)
                ));
            } else {
                writer.line("return room;");
            }
        } else {
            return_sum(writer, &terms);
        }
        writer.close("}");
    }

    /// The body of the `serialize()` of a message that's written whole, with
    /// a string after its fields of fixed size: the string's UTF-8 is
    /// encoded into the string scratch, which gives the table's length, and
    /// copied from it before any other field is read, since a getter of the
    /// caller's could serialize another message into the scratch. Its count
    /// is written into the table, as `#serializeSized()` writes it.
    fn whole_message_scratch_writes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        whole: &WholeMessage,
    ) {
        let name = &definition.name;
        // Named after the field's index, since its name may be a reserved
        // word
        let index = definition.fields.len() - 1;
        let string = format!("string{index}");
        let length = format!("length{index}");
        writer.line(format!(
            "const {string} = fields.{};",
            identifier(&definition.fields[index].name)
        ));
        writer.open(format!(
            "if (takeStringScratch({string}.length, 0) === 0) {{"
        ));
        writer.line(format!("return {name}.#serializeSized(fields);"));
        writer.close("}");
        writer.line(format!("const {length} = encodeScratchUtf8(0, {string});"));
        writer.blank();

        let table = call(
            "TableWriter.tableBytes",
            vec![
                text(definition.fields.len().to_string()),
                text(format!("{name}.#LAYOUT")),
                text(format!("{} + {length}", whole.length)),
            ],
        );
        writer.statement(&STYLE, "const table = ", &table, ";");
        let copy = call(
            "copyScratchStrings",
            vec![
                text("0"),
                text(&length),
                text("table"),
                text(whole.length.to_string()),
            ],
        );
        writer.statement(&STYLE, "", &copy, ";");
        writer.blank();

        let prefix = &whole.prefix;
        for (index, position) in prefix.whole_positions().enumerate() {
            let offset = Slot::Constant(position);
            slot_stores(
                writer,
                "table",
                None,
                prefix.slot(index),
                prefix.width(),
                &offset,
                Output::New,
            );
        }
        writer.blank();
        for (field, position) in definition.fields.iter().zip(prefix.whole_positions()) {
            if field.field_type == FieldType::String {
                let count = Slot::Local(&length);
                slot_stores(
                    writer,
                    "table",
                    None,
                    position,
                    prefix.width(),
                    &count,
                    Output::New,
                );
            } else {
                let write = self.fixed_write(field, "table", text(position.to_string()));
                writer.statement(&STYLE, "", &write, ";");
            }
        }

        writer.blank();
        writer.line("return table;");
    }

    /// The body of a message's serializer that writes it whole: into the
    /// bytes that the runtime's `TableWriter.tableBytes()` returns with the
    /// header, its offsets and fields at constant positions, and then the
    /// string after them. The string is read once, as its length must be
    /// the length of what's written. `serializeInto()` encodes it first,
    /// straight into the caller's bytes, which gives the table's length,
    /// when they have room for 3 bytes of UTF-8 for each of its UTF-16 code
    /// units, and that room is no longer than the offset type addresses, so
    /// that `tableBytes()` can't throw after it's written. Into any other
    /// bytes, its UTF-8 is counted first.
    fn whole_message_writes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        whole: &WholeMessage,
        output: Output,
    ) {
        let name = &definition.name;
        // Named after the field's index, since its name may be a reserved
        // word
        let prefix = &whole.prefix;
        let string = prefix.has_string().then(|| {
            let index = definition.fields.len() - 1;
            let field = &definition.fields[index];
            let local = format!("string{index}");
            writer.line(format!(
                "const {local} = fields.{};",
                identifier(&field.name)
            ));
            local
        });

        let forward = matches!(output, Output::Into) && string.is_some();
        let mut length = whole.length.to_string();
        if let Some(string) = &string {
            if forward {
                let local = forward_string_length(writer, definition, whole, string);
                length = format!("{length} + {local}");
            } else {
                length = format!("{length} + utf8Length({string})");
            }
        }
        let mut arguments = vec![
            text(definition.fields.len().to_string()),
            text(format!("{name}.#LAYOUT")),
        ];
        arguments.push(text(length));
        if let Output::Into = output {
            arguments.push(text("bytes"));
        }
        writer.statement(
            &STYLE,
            "const table = ",
            &call("TableWriter.tableBytes", arguments),
            ";",
        );
        writer.blank();

        for (index, position) in prefix.whole_positions().enumerate() {
            slot_stores(
                writer,
                "table",
                None,
                prefix.slot(index),
                prefix.width(),
                &Slot::Constant(position),
                output,
            );
        }
        writer.blank();
        for (index, (field, position)) in definition
            .fields
            .iter()
            .zip(prefix.whole_positions())
            .enumerate()
        {
            match &string {
                Some(string) if field.field_type == FieldType::String => {
                    // The string's length is what's written of it
                    let length = format!("length{index}");
                    let bytes = text((position + prefix.width()).to_string());
                    let encode = call("writeUtf8", vec![text("table"), bytes, text(string)]);
                    if forward {
                        // Written already, where it's written into the bytes first
                        writer.open("if (!forward) {");
                        writer.statement(&STYLE, "", &encode, ";");
                        writer.close("}");
                    } else {
                        writer.statement(&STYLE, &format!("const {length} = "), &encode, ";");
                    }
                    slot_stores(
                        writer,
                        "table",
                        None,
                        position,
                        prefix.width(),
                        &Slot::Local(&length),
                        output,
                    );
                }
                _ => {
                    let write = self.fixed_write(field, "table", text(position.to_string()));
                    writer.statement(&STYLE, "", &write, ";");
                }
            }
        }

        writer.blank();
        writer.line("return table;");
    }

    /// The write of a field whose size the schema fixes at `position` in
    /// `bytes`: a scalar's with the runtime's write function, and a struct's
    /// or a nested table's with its `writeAt()`
    fn fixed_write(&self, field: &Field, bytes: &str, position: Expr) -> Expr {
        let value = format!("fields.{}", identifier(&field.name));
        match field.field_type {
            FieldType::Scalar(scalar) => call(
                format!("write{}", scalar_method(scalar)),
                vec![text(bytes), position, stored_value(scalar, &value)],
            ),
            FieldType::Struct(index) | FieldType::Table(index) => call(
                format!("{}.writeAt", self.schema.definition(index).name),
                vec![text(bytes), position, text(value)],
            ),
            _ => unreachable!("fields of fixed size are scalars, structs and such tables"),
        }
    }

    /// The write of a field whose size the schema fixes at `position` in a
    /// `DataView`, `view`, as [`Generator::fixed_write`] writes it into bytes
    fn fixed_view_write(&self, field: &Field, position: Expr) -> Expr {
        let value = format!("fields.{}", identifier(&field.name));
        match field.field_type {
            // DataView.setFloat16() can keep a NaN's sign and payload. Use
            // the same bits as writeFloat16() and StructWriter.setFloat16().
            FieldType::Scalar(Scalar::Float16) => call(
                "view.setUint16",
                vec![
                    position,
                    call("float16Bits", vec![text(value)]),
                    text("true"),
                ],
            ),
            FieldType::Scalar(scalar) => {
                let mut arguments = vec![position, stored_value(scalar, &value)];
                // A byte has no byte order
                if scalar.size() > 1 {
                    arguments.push(text("true"));
                }
                call(format!("view.set{}", data_view_method(scalar)), arguments)
            }
            FieldType::Struct(index) | FieldType::Table(index) => call(
                format!("{}.writeView", self.schema.definition(index).name),
                vec![text("view"), position, text(value)],
            ),
            _ => unreachable!("fields of fixed size are scalars, structs and such tables"),
        }
    }

    /// Whether a nested table holds a static `LAYOUT`, with which its
    /// parents read it through a `TableReader` of its own: a table whose
    /// offset type differs from a parent's, unless it's read within a bound
    /// through its parent's reader. Writes take its offset type alone.
    fn needs_layout(&self, index: usize) -> bool {
        self.schema.changes_offsets(index) && !self.reads.bounded[index]
    }

    fn table(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;

        writer.lines(&doc_comment(&schema_docs(&definition.docs)));
        writer.open(format!("export class {name} {{"));
        let at = self.reads.at(index);
        if self.needs_layout(index) {
            self.layout(
                writer,
                Layout::nested(definition.offset_type()),
                name,
                "LAYOUT",
            );
            writer.blank();
        }
        // A static of JavaScript is a number, rather than the literal that
        // addTable() and setTable() take, without its type
        let alignment = self.schema.table_alignment(index);
        self.doc(
            writer,
            &[
                format!(
                    "The alignment that a parent pads {} to: the largest",
                    article(name)
                ),
                "alignment of its arrays and nested tables, or 1".to_owned(),
            ],
            &[format!("@type {{{alignment}}}")],
        );
        writer.line(format!(
            "{}ALIGNMENT = {alignment};",
            self.static_readonly()
        ));
        writer.blank();
        if let Some(size) = self.fixed.table(index) {
            self.doc(
                writer,
                &[
                    format!(
                        "The byte length of {}: its offsets and its fields, whose sizes",
                        article(name)
                    ),
                    "the schema fixes, so that its parent writes it whole".to_owned(),
                ],
                &[],
            );
            writer.line(format!("{}SIZE = {size};", self.static_readonly()));
            writer.blank();
        }
        self.table_constructor(writer, at);
        writer.blank();

        let whole = self.reads.whole[index];
        if whole {
            self.static_read(writer, definition, at);
            writer.blank();
        }
        if self.fixed.table(index).is_some() {
            self.whole_table(writer, index);
        } else {
            self.nested_size_and_write(writer, index);
            writer.blank();
            self.room(writer, index);
        }
        if matches!(at, TableAt::Shared) {
            self.shared_offsets(writer, definition.offset_type());
        }
        self.getters(writer, definition, at);
        if whole {
            writer.blank();
            self.fields_reader(writer, definition, at);
        }
        writer.close("}");

        if matches!(at, TableAt::Shared) {
            self.shared_reads(writer, definition);
        }
        if self.shared_writers[index] {
            self.in_place_writes(writer, definition);
        }
    }

    /// The position of a nested table in its parent's reader, with an
    /// explicit end only where a change of width can bound the table.
    fn table_constructor(&self, writer: &mut CodeWriter, at: TableAt) {
        let end = if matches!(at, TableAt::Shared) {
            Some(("end", "number | undefined"))
        } else if at.takes_end() {
            Some(("end", "number"))
        } else {
            None
        };
        self.reader_fields(writer, false, end);
        writer.blank();

        let (parameters, tags) = read_parameters(at);
        self.doc(
            writer,
            &["Reads the table at `position`, as its parent's getter finds it".to_owned()],
            &tags,
        );
        self.signature(writer, "constructor", &parameters, "");
        writer.line("this._reader = reader;");
        writer.line("this._position = position;");
        if at.takes_end() {
            writer.line("this._end = end;");
        }
        writer.close("}");
    }

    /// A message's static `read()`, for callers who need every field once.
    /// The instance keeps its `DataView` for repeated reads.
    fn message_read(&self, writer: &mut CodeWriter, definition: &Definition) {
        let bytes = self.built_in("Uint8Array");
        let name = &definition.name;
        self.doc(
            writer,
            &["Reads every field, as `fields()` does, in one call".to_owned()],
            &[
                format!("@param {{{bytes}}} bytes"),
                format!("@returns {{{name}Fields}}"),
                "@throws {DecodeError} If the message can't be read.".to_owned(),
            ],
        );
        self.signature(
            writer,
            "static read",
            &[("bytes", bytes.clone())],
            &format!("{name}Fields"),
        );

        if reads_from_bytes(definition) {
            let reads: Vec<_> = definition
                .fields
                .iter()
                .enumerate()
                .map(|(index, field)| read_from_bytes(field, index))
                .collect();
            return_object(writer, &reads);
        } else {
            writer.line(format!("return new {name}(bytes).fields();"));
        }
        writer.close("}");
    }

    /// A table's `fields()`, which reads every field at once: a message's
    /// from its root, and a nested table's with its static `read()`
    fn fields_reader(&self, writer: &mut CodeWriter, definition: &Definition, at: TableAt) {
        let name = &definition.name;

        self.doc(
            writer,
            &[
                format!("Reads every field into the `{name}Fields` that writes it, nested"),
                "tables and the items of vectors and arrays of structs included".to_owned(),
            ],
            &[format!("@returns {{{name}Fields}}")],
        );
        writer.open(format!(
            "fields(){} {{",
            self.annotation(&format!("{name}Fields"))
        ));
        if matches!(at, TableAt::Root) {
            return_object(writer, &self.table_reads(definition, at));
        } else {
            let end = if at.takes_end() { ", this._end" } else { "" };
            writer.line(format!(
                "return {name}.read(this._reader, this._position{end});"
            ));
        }
        writer.close("}");
    }

    /// A nested table's static `read()`, which reads every field at once
    /// without creating an instance of it, for its parent's `fields()` and a
    /// view's
    fn static_read(&self, writer: &mut CodeWriter, definition: &Definition, at: TableAt) {
        let name = &definition.name;
        let (parameters, mut tags) = read_parameters(at);
        tags.push(format!("@returns {{{name}Fields}}"));

        self.doc(
            writer,
            &[
                "Reads every field of the table at `position`, as `fields()` does,".to_owned(),
                format!("without creating {}", article(name)),
            ],
            &tags,
        );
        self.signature(writer, "static read", &parameters, &format!("{name}Fields"));
        if matches!(at, TableAt::Shared) {
            writer.open("if (end == null) {");
            writer.statement(
                &STYLE,
                "return ",
                &call(
                    format!("read{name}InPlace"),
                    vec![text("reader"), text("position")],
                ),
                ";",
            );
            writer.close("}");
            writer.blank();
            writer.statement(
                &STYLE,
                "return ",
                &call(
                    format!("read{name}Within"),
                    vec![text("reader"), text("position"), text("end")],
                ),
                ";",
            );
        } else {
            return_object(writer, &self.table_reads(definition, at));
        }
        writer.close("}");
    }

    /// Keep a single public type and its writers. A reader per kind of
    /// parent lets V8 inline both walks even when both parents are used
    /// together. A callback per slot more than doubled the time in Node 26.
    fn shared_reads(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &definition.name;
        for (at, parameters, suffix) in [
            (TableAt::Shared, TableAt::Position, "InPlace"),
            (TableAt::Bounded, TableAt::Bounded, "Within"),
        ] {
            let (parameters, mut tags) = read_parameters(parameters);
            tags.push(format!("@returns {{{name}Fields}}"));
            writer.blank();
            self.doc(writer, &[], &tags);
            self.signature(
                writer,
                &format!("function read{name}{suffix}"),
                &parameters,
                &format!("{name}Fields"),
            );
            return_object(writer, &self.table_reads(definition, at));
            writer.close("}");
        }
    }

    /// Keep a single shape for a table shared between vector widths.
    /// A separate subclass for bounded items added a second allocation
    /// per item and slowed a loop over both kinds of vector by 70% in
    /// Node 26. The byte offset is known at generation time.
    fn shared_offsets(&self, writer: &mut CodeWriter, width: OffsetType) {
        let size = width.size();
        let bits = size * 8;
        let mut arguments = vec![text("slot")];
        if size > 1 {
            arguments.push(text("true"));
        }
        let get = call(format!("reader.view().getUint{bits}"), arguments);

        writer.blank();
        self.offset_signature(writer, "_offset");
        writer.line("const reader = this._reader;");
        writer.line("const position = this._position;");
        writer.line("const end = this._end;");
        writer.line("const slot = position + offset;");
        writer.blank();
        writer.open("try {");
        writer.open(format!("if (end == null || slot <= end - {size}) {{"));
        writer.statement(&STYLE, "const field = position + ", &get, ";");
        writer.open("if (end == null || size == null || field <= end - size) {");
        writer.line("return field;");
        writer.close("}");
        writer.close("}");
        writer.close("} catch {");
        writer.indent();
        writer.line("// The runtime checks the slot again to report a DecodeError.");
        writer.close("}");
        writer.blank();
        writer.line("return this._offsetWithin(offset, size);");
        writer.close("}");

        // Keep the diagnosis outside the getter's inlining budget.
        writer.blank();
        self.offset_signature(writer, "_offsetWithin");
        let index = if size == 1 {
            "offset".to_owned()
        } else {
            format!("offset / {size}")
        };
        let read = call(
            bounded_field_reader(width),
            vec![
                text("this._reader"),
                text("this._position"),
                text(index),
                text("this._end ?? this._reader.bytes().length"),
                text("size"),
            ],
        );
        writer.statement(&STYLE, "return ", &read, ";");
        writer.close("}");
    }

    fn offset_signature(&self, writer: &mut CodeWriter, name: &str) {
        self.doc(
            writer,
            &[],
            &[
                "@private".to_owned(),
                "@param {number} offset".to_owned(),
                "@param {number} [size]".to_owned(),
                "@returns {number}".to_owned(),
            ],
        );
        let method = if self.typed {
            format!("private {name}")
        } else {
            name.to_owned()
        };
        self.signature(
            writer,
            &method,
            &[
                ("offset", "number".to_owned()),
                ("size?", "number".to_owned()),
            ],
            "number",
        );
    }

    /// A slot of a table read within its vector item's end. Check a scalar
    /// or struct's bytes here, but leave a table's to its own getters.
    fn bounded_offset(
        &self,
        definition: &Definition,
        index: usize,
        reader: &str,
        position: &str,
        end: &str,
    ) -> Expr {
        let mut arguments = vec![
            text(reader),
            text(position),
            text(index.to_string()),
            text(end),
        ];
        self.append_field_size(&mut arguments, &definition.fields[index]);
        call(bounded_field_reader(definition.offset_type()), arguments)
    }

    fn append_field_size(&self, arguments: &mut Vec<Expr>, field: &Field) {
        match field.field_type {
            FieldType::Scalar(scalar) => arguments.push(text(scalar.size().to_string())),
            FieldType::Struct(item) => arguments.push(text(
                self.schema
                    .definition(item)
                    .struct_layout()
                    .size
                    .to_string(),
            )),
            FieldType::Table(_) => {}
            _ => unreachable!("a bounded read holds fixed fields"),
        }
    }

    /// The same table can be read from a field or a vector. Choose its
    /// entry by the bounds at the call site, including an enclosing item's
    /// end even where the parent's and child's widths match.
    fn nested_method(&self, index: usize, read: ReadAs, bounded: bool) -> String {
        let name = &self.schema.definition(index).name;
        match (read, self.reads.shared[index], bounded) {
            (ReadAs::Reader, _, _) => format!("new {name}"),
            (ReadAs::Fields, true, true) => format!("read{name}Within"),
            (ReadAs::Fields, true, false) => format!("read{name}InPlace"),
            (ReadAs::Fields, false, _) => format!("{name}.read"),
        }
    }

    /// A table of fixed fields can keep reading from its parent's view
    /// even across changes of width, up to the same end.
    fn nested_read(
        &self,
        parent: &Definition,
        index: usize,
        at: TableAt,
        read: ReadAs,
        offset: Expr,
    ) -> Expr {
        let child = self.schema.definition(index);
        let name = &child.name;
        let as_fields = matches!(read, ReadAs::Fields);
        let reader = if !as_fields || matches!(at, TableAt::Root) {
            "this._reader"
        } else {
            "reader"
        };
        let same = child.offset_type() == parent.offset_type();
        let bounded = matches!(at, TableAt::Bounded) || !same;
        let arguments = if !bounded {
            let mut args = vec![text(reader), offset];
            if !as_fields && matches!(at, TableAt::Shared) {
                args.push(text("this._end"));
            }
            args
        } else if self.reads.bounded[index] {
            let end = match (at, read) {
                (TableAt::Bounded, ReadAs::Reader) => text("this._end"),
                (TableAt::Bounded, ReadAs::Fields) => text("end"),
                (TableAt::Shared, ReadAs::Reader) => {
                    text("this._end ?? this._reader.bytes().length")
                }
                _ => text(format!("{reader}.bytes().length")),
            };
            vec![text(reader), offset, end]
        } else {
            let layout = text(format!("{name}.LAYOUT"));
            vec![
                call("getTableReader", vec![text(reader), offset, layout]),
                text("0"),
            ]
        };

        call(self.nested_method(index, read, bounded), arguments)
    }

    /// The reads of every field of a table, in order, each of which reads a
    /// nested table, vector or array of structs whole
    fn table_reads<'d>(&self, definition: &'d Definition, at: TableAt) -> Vec<Read<'d>> {
        let reader = match at {
            TableAt::Root => "this._reader",
            TableAt::Position | TableAt::Bounded | TableAt::Shared => "reader",
        };

        definition
            .fields
            .iter()
            .enumerate()
            .map(|(index, field)| {
                let offset = match at {
                    TableAt::Root => call(
                        format!("{reader}.rootOffset"),
                        vec![text(index.to_string())],
                    ),
                    TableAt::Shared => {
                        let width = definition.offset_type().size();
                        let bits = 8 * width;
                        let slot = index * width;
                        let slot = if slot == 0 {
                            "position".to_owned()
                        } else {
                            format!("position + {slot}")
                        };
                        text(format!("position + reader.getUint{bits}({slot})"))
                    }
                    TableAt::Bounded => {
                        self.bounded_offset(definition, index, reader, "position", "end")
                    }
                    TableAt::Position => call(
                        format!("{reader}.fieldOffset"),
                        vec![text("position"), text(index.to_string())],
                    ),
                };
                let mut suffix = "";
                let read = match field.field_type {
                    FieldType::Scalar(scalar) => call(
                        format!("{reader}.get{}", scalar_method(scalar)),
                        vec![offset],
                    ),
                    // A bool for each byte, true where it isn't 0
                    FieldType::Array(Scalar::Bool) => {
                        call(format!("{reader}.getBoolArray"), vec![offset])
                    }
                    FieldType::StringVector => call(format!("{reader}.getStrings"), vec![offset]),
                    FieldType::Array(scalar) => call(
                        format!("{reader}.get{}Array", scalar_method(scalar)),
                        vec![offset],
                    ),
                    FieldType::String => call(format!("{reader}.getString"), vec![offset]),
                    FieldType::Struct(index) => call(
                        format!("{}.read", self.schema.definition(index).name),
                        vec![text(format!("{reader}.bytes()")), offset],
                    ),
                    FieldType::Table(index) => {
                        self.nested_read(definition, index, at, ReadAs::Fields, offset)
                    }
                    // The view's fields(), which reads every item
                    FieldType::StructArray(_) | FieldType::Vector(_) => {
                        suffix = ".fields()";
                        let view =
                            self.view_constructor(definition, field, &self.value_type(field));
                        call(view, vec![text(reader), offset])
                    }
                };
                Read {
                    field,
                    expression: read,
                    suffix,
                }
            })
            .collect()
    }

    /// The parent knows which start and end to use, even for an item
    /// of a vector. Keep that choice out of the loop.
    fn nested_writer(&self, parent: OffsetType, index: usize, method: &str) -> String {
        let table = self.schema.definition(index);
        if self.shared_writers[index] && parent == table.offset_type() {
            format!("{method}{}InPlace", table.name)
        } else {
            format!("{}.{method}", table.name)
        }
    }

    /// The static functions with which a parent sizes and writes a nested
    /// table
    fn nested_size_and_write(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;
        let fields = definition.fields.len();
        // A shared table keeps the checked start and end for callers
        // without a known parent. Its other entry takes the same fields.
        let changes = self.schema.changes_offsets(index);
        let start = |writer: &mut CodeWriter, target: &str| {
            let offset_type = if changes {
                format!(", '{}'", definition.offset_type().name())
            } else {
                String::new()
            };
            writer.line(format!(
                "const parent = {target}.startTable({fields}{offset_type});"
            ));
        };
        let end = |writer: &mut CodeWriter, target: &str| {
            if changes {
                writer.line(format!("endTableWithOffsetType({target}, parent);"));
            } else {
                writer.line(format!("{target}.endTable(parent);"));
            }
        };
        // The length of a table of scalars and structs doesn't depend on
        // their values
        let sized_by_values = definition.fields.iter().any(size_reads_value);
        let share_body = self.shared_writers[index] && share_writer_body(definition);
        let values = if sized_by_values { "fields" } else { "_fields" };
        self.doc(
            writer,
            &[
                format!(
                    "Adds {} to its parent's sizer, after the field or",
                    article(name)
                ),
                "vector that holds it".to_owned(),
            ],
            &[
                "@param {TableSizer} sizer".to_owned(),
                format!("@param {{{name}Fields}} {values}"),
                "@returns {void}".to_owned(),
            ],
        );
        writer.open(format!(
            "static size(sizer{}, {values}{}){} {{",
            self.annotation("TableSizer"),
            self.annotation(&format!("{name}Fields")),
            self.annotation("void")
        ));
        start(writer, "sizer");
        if share_body {
            writer.line(format!("size{name}Fields(sizer, fields);"));
        } else {
            self.sizes(writer, definition);
        }
        end(writer, "sizer");
        writer.close("}");
        writer.blank();

        self.doc(
            writer,
            &[
                format!(
                    "Writes {} where its parent's writer is, after the",
                    article(name)
                ),
                "field or vector that holds it".to_owned(),
            ],
            &[
                "@param {TableWriter} writer".to_owned(),
                format!("@param {{{name}Fields}} fields"),
                "@returns {void}".to_owned(),
            ],
        );
        writer.open(format!(
            "static write(writer{}, fields{}){} {{",
            self.annotation("TableWriter"),
            self.annotation(&format!("{name}Fields")),
            self.annotation("void")
        ));
        start(writer, "writer");
        if share_body {
            writer.line(format!("write{name}Fields(writer, fields);"));
        } else {
            self.writes(writer, definition);
        }
        end(writer, "writer");
        writer.close("}");
    }

    /// An in-place start needs a parent of the same offset type. Keep
    /// these functions local to the module since only the generated
    /// callers can assume that.
    fn in_place_writes(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = &definition.name;
        let fields = definition.fields.len();
        let share_body = share_writer_body(definition);
        for (method, target, class) in [
            ("size", "sizer", "TableSizer"),
            ("write", "writer", "TableWriter"),
        ] {
            let parameters = [
                (target, class.to_owned()),
                ("fields", format!("{name}Fields")),
            ];
            let tags = [
                format!("@param {{{class}}} {target}"),
                format!("@param {{{name}Fields}} fields"),
                "@returns {void}".to_owned(),
            ];
            let body = format!("{method}{name}Fields");
            let emit_fields = |writer: &mut CodeWriter| {
                if method == "size" {
                    self.sizes(writer, definition);
                } else {
                    self.writes(writer, definition);
                }
            };
            if share_body {
                writer.blank();
                self.doc(writer, &[], &tags);
                self.signature(writer, &format!("function {body}"), &parameters, "void");
                emit_fields(writer);
                writer.close("}");
            }

            writer.blank();
            self.doc(writer, &[], &tags);
            self.signature(
                writer,
                &format!("function {method}{name}InPlace"),
                &parameters,
                "void",
            );
            writer.line(format!("const parent = {target}.startTable({fields});"));
            if share_body {
                writer.line(format!("{body}({target}, fields);"));
            } else {
                emit_fields(writer);
            }
            writer.line(format!("{target}.endTable(parent);"));
            writer.close("}");
        }
    }

    /// The static functions with which a parent sizes and writes a nested
    /// table whose fields' sizes the schema fixes, as the `SIZE` bytes of its
    /// offsets and its fields, which `writeAt()` writes whole
    fn whole_table(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let name = &definition.name;

        self.doc(
            writer,
            &[
                format!(
                    "Adds {} to its parent's sizer, after the field or",
                    article(name)
                ),
                "vector that holds it".to_owned(),
            ],
            &[
                "@param {TableSizer} sizer".to_owned(),
                format!("@param {{{name}Fields}} _fields"),
                "@returns {void}".to_owned(),
            ],
        );
        writer.open(format!(
            "static size(sizer{}, _fields{}){} {{",
            self.annotation("TableSizer"),
            self.annotation(&format!("{name}Fields")),
            self.annotation("void")
        ));
        writer.line(format!("sizer.addTableBytes(1, {name}.SIZE);"));
        writer.close("}");
        writer.blank();

        self.doc(
            writer,
            &[
                format!(
                    "Writes {} where its parent's writer is, after the",
                    article(name)
                ),
                "field that holds it".to_owned(),
            ],
            &[
                "@param {TableWriter} writer".to_owned(),
                format!("@param {{{name}Fields}} fields"),
                "@returns {void}".to_owned(),
            ],
        );
        writer.open(format!(
            "static write(writer{}, fields{}){} {{",
            self.annotation("TableWriter"),
            self.annotation(&format!("{name}Fields")),
            self.annotation("void")
        ));
        let reserve = call(
            "writer.reserveTableBytes",
            vec![text(format!("{name}.SIZE"))],
        );
        writer.statement(
            &STYLE,
            "",
            &call(
                format!("{name}.writeAt"),
                vec![text("writer.target()"), reserve, text("fields")],
            ),
            ";",
        );
        writer.close("}");
        writer.blank();

        self.whole_table_write_at(writer, definition);
        if self.runs.viewed[index] {
            writer.blank();
            self.write_view(writer, definition);
        }
        if self.runs.items[index] {
            writer.blank();
            self.write_items_at(writer, definition);
        }
    }

    /// A nested table's `writeAt()`, which writes its offsets, and then its
    /// fields at them, one after another, as a writer would
    fn whole_table_write_at(&self, writer: &mut CodeWriter, definition: &Definition) {
        let bytes = self.built_in("Uint8Array");
        let name = &definition.name;

        self.doc(
            writer,
            &[
                format!(
                    "Writes {} at `offset` in `bytes`, as its parent holds it: its",
                    article(name)
                ),
                "offsets, and then its fields at them".to_owned(),
            ],
            &[
                format!("@param {{{bytes}}} bytes"),
                "@param {number} offset".to_owned(),
                format!("@param {{{name}Fields}} fields"),
                "@returns {void}".to_owned(),
                format!("@throws {{RangeError}} If `bytes` end before the `{name}` does."),
            ],
        );
        self.signature(
            writer,
            "static writeAt",
            &[
                ("bytes", bytes.clone()),
                ("offset", "number".to_owned()),
                ("fields", format!("{name}Fields")),
            ],
            "void",
        );
        for (slot, position) in self.whole_table_offsets(definition) {
            slot_stores(
                writer,
                "bytes",
                Some("offset"),
                slot,
                definition.offset_type().size(),
                &Slot::Constant(position),
                Output::Into,
            );
        }
        writer.blank();
        for (field, (_, position)) in definition
            .fields
            .iter()
            .zip(self.whole_table_offsets(definition))
        {
            let write = self.fixed_write(field, "bytes", struct_position("offset", position));
            writer.statement(&STYLE, "", &write, ";");
        }
        writer.close("}");
    }

    /// The position of each offset of a nested table of fixed size, and the
    /// offset that it holds, from the table's start
    fn whole_table_offsets(&self, definition: &Definition) -> Vec<(usize, usize)> {
        let prefix = self
            .fixed
            .prefix(self.schema, definition)
            .expect("a whole table's positions fit in its size");

        let positions = prefix.positions().iter().copied();
        positions
            .enumerate()
            .map(|(index, position)| (prefix.slot(index), position))
            .collect()
    }

    /// The `writeView()` of a struct or a nested table of fixed size, which
    /// writes it through a `DataView` as `writeAt()` writes it into bytes, so
    /// that `writeItemsAt()` can write a long run of them through one
    fn write_view(&self, writer: &mut CodeWriter, definition: &Definition) {
        let view = self.built_in("DataView");
        let name = &definition.name;

        self.doc(
            writer,
            &[
                format!(
                    "Writes {} at `offset` in `view`, as `writeAt()` writes it",
                    article(name)
                ),
                "into bytes".to_owned(),
            ],
            &[
                format!("@param {{{view}}} view"),
                "@param {number} offset".to_owned(),
                format!("@param {{{name}Fields}} fields"),
                "@returns {void}".to_owned(),
                format!("@throws {{RangeError}} If `view` ends before the `{name}` does."),
            ],
        );
        self.signature(
            writer,
            "static writeView",
            &[
                ("view", view),
                ("offset", "number".to_owned()),
                ("fields", format!("{name}Fields")),
            ],
            "void",
        );
        let mut statements = Vec::new();
        if definition.is_struct() {
            let mut offset = 0;
            for field in &definition.fields {
                statements.push(self.fixed_view_write(field, struct_position("offset", offset)));
                offset += self
                    .fixed
                    .field(self.schema, field.field_type)
                    .expect("structs hold scalars and structs only");
            }
        } else {
            let offsets = self.whole_table_offsets(definition);
            let width = definition.offset_type().size();
            for &(slot, position) in &offsets {
                let mut arguments =
                    vec![struct_position("offset", slot), text(position.to_string())];
                if width > 1 {
                    arguments.push(text("true"));
                }
                statements.push(call(format!("view.setUint{}", width * 8), arguments));
            }
            for (field, (_, position)) in definition.fields.iter().zip(offsets) {
                statements.push(self.fixed_view_write(field, struct_position("offset", position)));
            }
        }
        for statement in statements {
            writer.statement(&STYLE, "", &statement, ";");
        }
        writer.close("}");
    }

    /// The `writeItemsAt()` of a struct or a nested table of fixed size that
    /// an array or a vector holds, which writes the items one after another:
    /// a short run with `writeAt()`, and a long one through a `DataView` with
    /// `writeView()`
    fn write_items_at(&self, writer: &mut CodeWriter, definition: &Definition) {
        let bytes = self.built_in("Uint8Array");
        let name = &definition.name;
        let holder = if definition.is_struct() {
            "an array"
        } else {
            "a vector"
        };

        self.doc(
            writer,
            &[
                format!("Writes `{name}`s one after another at `offset` in `bytes`, as {holder}"),
                format!("of them holds them. A run shorter than {MIN_VIEW_RUN} bytes is written with the"),
                "runtime's write functions, and a longer one through a `DataView`, which"
                    .to_owned(),
                "writes each scalar faster but takes longer to create.".to_owned(),
            ],
            &[
                format!("@param {{{bytes}}} bytes"),
                "@param {number} offset".to_owned(),
                format!("@param {{readonly {name}Fields[]}} items"),
                "@returns {void}".to_owned(),
                format!("@throws {{RangeError}} If `bytes` end before the last `{name}` does."),
            ],
        );
        self.signature(
            writer,
            "static writeItemsAt",
            &[
                ("bytes", bytes.clone()),
                ("offset", "number".to_owned()),
                ("items", format!("readonly {name}Fields[]")),
            ],
            "void",
        );
        writer.line("const count = items.length;");
        writer.line(format!("const length = count * {name}.SIZE;"));
        writer.open(format!("if (length < {MIN_VIEW_RUN}) {{"));
        writer.open("for (let i = 0; i < count; i++) {");
        writer.statement(
            &STYLE,
            "",
            &call(
                format!("{name}.writeAt"),
                vec![
                    text("bytes"),
                    text(format!("offset + i * {name}.SIZE")),
                    text("items[i]"),
                ],
            ),
            ";",
        );
        writer.close("}");
        writer.blank();
        writer.line("return;");
        writer.close("}");
        writer.blank();
        writer.line("const view = viewOf(bytes, offset, length);");
        writer.open("for (let i = 0; i < count; i++) {");
        writer.statement(
            &STYLE,
            "",
            &call(
                format!("{name}.writeView"),
                vec![
                    text("view"),
                    text(format!("i * {name}.SIZE")),
                    text("items[i]"),
                ],
            ),
            ";",
        );
        writer.close("}");
        writer.close("}");
    }

    /// `serializeArray()` writes into fresh bytes: a short array with
    /// `writeAt()`, and a longer one through one `StructWriter`, whose faster
    /// writes cover the cost of making its `DataView`. Both loops lie in the
    /// method. A function of its own for the long loop adds a call to every
    /// write, and `JavaScriptCore` inlines calls 5 deep: in its shell, 100
    /// structs of three float16s then took 1.48 µs rather than 611 ns.
    fn serialize_array(&self, writer: &mut CodeWriter, definition: &Definition, bytes: &str) {
        let name = &definition.name;

        self.doc(
            writer,
            &[format!(
                "Writes `{name}`s one after another, as an array of them holds them"
            )],
            &[
                format!("@param {{readonly {name}Fields[]}} items"),
                format!("@returns {{{bytes}}}"),
            ],
        );
        self.signature(
            writer,
            "static serializeArray",
            &[("items", format!("readonly {name}Fields[]"))],
            bytes,
        );
        writer.statement(
            &STYLE,
            "const bytes = ",
            &call(
                format!("new {bytes}"),
                vec![text(format!("items.length * {name}.SIZE"))],
            ),
            ";",
        );

        writer.blank();

        if let Some(limit) = short_array_limit(definition) {
            writer.open(format!("if (items.length > {limit}) {{"));
            write_long_array(writer, name);
            writer.close("} else {");
            writer.indent();
            writer.line("let offset = 0;");
            writer.open("for (const fields of items) {");
            writer.statement(
                &STYLE,
                "",
                &call(
                    format!("{name}.writeAt"),
                    vec![text("bytes"), text("offset"), text("fields")],
                ),
                ";",
            );
            writer.line(format!("offset += {name}.SIZE;"));
            writer.close("}");
            writer.close("}");
        } else {
            write_long_array(writer, name);
        }

        writer.blank();
        writer.line("return bytes;");
        writer.close("}");
    }

    #[allow(clippy::too_many_lines)]
    fn structure(&self, writer: &mut CodeWriter, index: usize) {
        let bytes = self.built_in("Uint8Array");
        let definition = self.schema.definition(index);
        let name = &definition.name;

        writer.lines(&doc_comment(&schema_docs(&definition.docs)));
        writer.open(format!("export class {name} {{"));
        writer.lines(&doc_comment(&[format!(
            "The byte length of {}",
            article(name)
        )]));
        writer.line(format!(
            "{}SIZE = {};",
            self.static_readonly(),
            definition.struct_layout().size
        ));
        writer.blank();
        // A static of JavaScript is a number, rather than the literal that
        // setStructArray() takes, without its type
        let alignment = definition.struct_layout().alignment;
        self.doc(
            writer,
            &[format!(
                "The alignment of an array of `{name}`: its largest scalar's size"
            )],
            &[format!("@type {{{alignment}}}")],
        );
        writer.line(format!(
            "{}ALIGNMENT = {alignment};",
            self.static_readonly()
        ));
        writer.blank();
        for field in &definition.fields {
            self.private_field(writer, &identifier(&field.name), &self.value_type(field));
        }
        writer.blank();

        self.doc(
            writer,
            &[
                format!(
                    "Reads {} at `offset` in `bytes`, eagerly, so that it",
                    article(name)
                ),
                "doesn't keep them alive".to_owned(),
            ],
            &[
                format!("@param {{{bytes}}} bytes"),
                "@param {number} [offset]".to_owned(),
                format!("@throws {{DecodeError}} If `bytes` end before the `{name}` does."),
            ],
        );
        writer.open(format!(
            "constructor(bytes{}, offset = 0) {{",
            self.annotation(&bytes)
        ));
        // The runtime's read functions, which check each read, skip making a
        // TableReader and its DataView, which took five times as long
        for Read {
            field,
            expression: read,
            ..
        } in self.struct_reads(definition, ReadAs::Reader, "bytes", "offset")
        {
            let target = format!("this._{} = ", identifier(&field.name));
            match field.field_type {
                FieldType::Scalar(Scalar::Bool) => assign_bool(writer, &target, &read, ";"),
                _ => writer.statement(&STYLE, &target, &read, ";"),
            }
        }
        writer.close("}");
        writer.blank();

        self.doc(
            writer,
            &[
                format!(
                    "Reads the fields of {} at `offset` in `bytes`,",
                    article(name)
                ),
                format!("without creating {}", article(name)),
            ],
            &[
                format!("@param {{{bytes}}} bytes"),
                "@param {number} [offset]".to_owned(),
                format!("@returns {{{name}Fields}}"),
                format!("@throws {{DecodeError}} If `bytes` end before the `{name}` does."),
            ],
        );
        writer.statement(
            &STYLE,
            "",
            &call(
                "static read",
                vec![
                    text(format!("bytes{}", self.annotation(&bytes))),
                    text("offset = 0"),
                ],
            ),
            &format!("{} {{", self.annotation(&format!("{name}Fields"))),
        );
        writer.indent();
        return_object(
            writer,
            &self.struct_reads(definition, ReadAs::Fields, "bytes", "offset"),
        );
        writer.close("}");
        writer.blank();

        self.doc(
            writer,
            &[format!("Writes {}", article(name))],
            &[
                format!("@param {{{name}Fields}} fields"),
                format!("@returns {{{bytes}}}"),
            ],
        );
        // Each call writes into new bytes with the runtime's write functions,
        // which it returns, rather than with a StructWriter that every call
        // shares, whose bytes it would copy. A call from within another, from
        // a getter of its fields or a valueOf() that a write converts, then
        // writes bytes of its own. In Node 26, writing the comparison suites'
        // Sample took 31 ns so, and 30 ns with the shared writer.
        self.signature(
            writer,
            "static serialize",
            &[("fields", format!("{name}Fields"))],
            &bytes,
        );
        writer.statement(
            &STYLE,
            "const bytes = ",
            &call(format!("new {bytes}"), vec![text(format!("{name}.SIZE"))]),
            ";",
        );
        writer.line(format!("{name}.writeAt(bytes, 0, fields);"));
        writer.blank();
        writer.line("return bytes;");
        writer.close("}");
        writer.blank();

        self.serialize_array(writer, definition, &bytes);
        writer.blank();

        self.doc(
            writer,
            &[format!("Writes {} at the writer's position", article(name))],
            &[
                "@param {StructWriter} writer".to_owned(),
                format!("@param {{{name}Fields}} fields"),
                "@returns {void}".to_owned(),
            ],
        );
        self.signature(
            writer,
            "static write",
            &[
                ("writer", "StructWriter".to_owned()),
                ("fields", format!("{name}Fields")),
            ],
            "void",
        );
        for field in &definition.fields {
            let value = format!("fields.{}", identifier(&field.name));
            match field.field_type {
                FieldType::Scalar(scalar) => {
                    let value = stored_value(scalar, &value);
                    writer.statement(
                        &STYLE,
                        "",
                        &call(format!("writer.set{}", scalar_method(scalar)), vec![value]),
                        ";",
                    );
                }
                FieldType::Struct(index) => {
                    let inner = &self.schema.definition(index).name;
                    writer.line(format!("{inner}.write(writer, {value});"));
                }
                _ => unreachable!("structs hold scalars and structs only"),
            }
        }
        writer.close("}");
        writer.blank();

        self.doc(
            writer,
            &[format!("Writes {} at `offset` in `bytes`", article(name))],
            &[
                format!("@param {{{bytes}}} bytes"),
                "@param {number} offset".to_owned(),
                format!("@param {{{name}Fields}} fields"),
                "@returns {void}".to_owned(),
                format!("@throws {{RangeError}} If `bytes` end before the `{name}` does."),
            ],
        );
        self.signature(
            writer,
            "static writeAt",
            &[
                ("bytes", bytes.clone()),
                ("offset", "number".to_owned()),
                ("fields", format!("{name}Fields")),
            ],
            "void",
        );
        let mut offset = 0;
        for field in &definition.fields {
            let write = self.fixed_write(field, "bytes", struct_position("offset", offset));
            writer.statement(&STYLE, "", &write, ";");
            offset += self
                .fixed
                .field(self.schema, field.field_type)
                .expect("structs hold scalars and structs only");
        }
        writer.close("}");

        if self.runs.viewed[index] {
            writer.blank();
            self.write_view(writer, definition);
        }
        if self.runs.items[index] {
            writer.blank();
            self.write_items_at(writer, definition);
        }

        for field in &definition.fields {
            let field_name = identifier(&field.name);
            writer.blank();
            self.getter_doc(writer, &schema_docs(&field.docs), &self.value_type(field));
            writer.open(format!(
                "{field_name}(){} {{",
                self.annotation(&self.value_type(field))
            ));
            writer.line(format!("return this._{field_name};"));
            writer.close("}");
        }
        writer.close("}");
    }

    /// The reads of a struct's fields at `offset` in `bytes`, in order, with a
    /// bool's byte to compare with 0, and a struct's as its `read` says
    fn struct_reads<'d>(
        &self,
        definition: &'d Definition,
        read: ReadAs,
        bytes: &str,
        base: &str,
    ) -> Vec<Read<'d>> {
        let mut offset = 0;
        let mut reads = Vec::new();
        for field in &definition.fields {
            let position = struct_position(base, offset);
            let (expression, size) = match field.field_type {
                FieldType::Scalar(scalar) => (
                    call(
                        format!("read{}", scalar_method(scalar)),
                        vec![text(bytes), position],
                    ),
                    usize::from(scalar.size()),
                ),
                FieldType::Struct(index) => {
                    let inner = self.schema.definition(index);
                    let callee = match read {
                        ReadAs::Reader => format!("new {}", inner.name),
                        ReadAs::Fields => format!("{}.read", inner.name),
                    };
                    (
                        call(callee, vec![text(bytes), position]),
                        inner.struct_layout().size,
                    )
                }
                _ => unreachable!("structs hold scalars and structs only"),
            };
            reads.push(Read {
                field,
                expression,
                suffix: "",
            });
            offset += size;
        }

        reads
    }

    /// Only a fixed item read both in place and within its own end
    /// needs two vector views. Variable items have their own reader.
    fn shared_vector(&self, index: usize) -> bool {
        self.reads.bounded[index] && self.schema.item_bounds(index) == ItemBounds::ByOffsetType
    }

    /// Keep a parent's indexed and whole-vector reads on the same view.
    /// The public constructor still accepts either kind of parent.
    fn view_constructor(&self, parent: &Definition, field: &Field, view: &str) -> String {
        if let FieldType::Vector(index) = field.field_type
            && self.shared_vector(index)
            && parent.offset_type() != self.schema.definition(index).offset_type()
        {
            format!("new _Bounded{view}")
        } else {
            format!("new {view}")
        }
    }

    /// The view of a vector of a table, which reads each item when it's
    /// asked for, from the item's end and the end of the item before it
    fn vector_view(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let table = &definition.name;

        writer.lines(&doc_comment(&[format!(
            "A vector of `{table}`s, which reads each item when it's asked for"
        )]));
        let view = view_name(definition);
        let shared = self.shared_vector(index);
        writer.open(format!("export class {view} {{"));
        self.reader_fields(writer, shared, Some(("length", "number")));
        writer.blank();

        self.doc(
            writer,
            &["Views the vector at `position`, as its parent's getter finds it".to_owned()],
            &[
                "@param {TableReader} reader".to_owned(),
                "@param {number} position".to_owned(),
                "@throws {DecodeError} If the vector's count or the ends of its items lie"
                    .to_owned(),
                "outside the bytes.".to_owned(),
            ],
        );
        writer.open(format!(
            "constructor(reader{}, position{}) {{",
            self.annotation("TableReader"),
            self.annotation("number")
        ));
        writer.line("this._reader = reader;");
        writer.line("this._position = position;");
        writer.line("this._length = reader.getVectorLength(position);");
        writer.close("}");
        writer.blank();

        self.view_length(writer, "The number of items");
        writer.blank();

        self.vector_get(writer, index, false);
        if self.reads.fixed[index] {
            writer.blank();
            self.vector_fields(writer, index);
        }
        writer.close("}");

        // Keep the two parents' calls separate. With both widths in
        // use, one loop for both took twice as long in Node 26. Sharing
        // get() also slowed the in-place walk by more than half.
        if shared {
            writer.blank();
            writer.open(format!("class _Bounded{view} extends {view} {{"));
            self.vector_get(writer, index, true);
            writer.blank();
            let modifier = self.override_method(writer);
            let fields = self.annotation(&format!("{table}Fields[]"));
            writer.open(format!("{modifier}fields(){fields} {{"));
            writer.line("return this._fieldsWithin();");
            writer.close("}");
            writer.close("}");
        }
    }

    /// One item at the count checked by the vector's constructor.
    fn vector_get(&self, writer: &mut CodeWriter, index: usize, bounded_view: bool) {
        let definition = self.schema.definition(index);
        let table = &definition.name;
        let mut tags = vec![
            "@param {number} index".to_owned(),
            format!("@returns {{{table}}}"),
        ];
        if bounded_view {
            tags.insert(0, "@override".to_owned());
            self.doc(writer, &[], &tags);
        } else {
            tags.extend([
                "@throws {RangeError} If the vector has no item `index`.".to_owned(),
                "@throws {DecodeError} If the item lies outside the bytes.".to_owned(),
            ]);
            self.doc(
                writer,
                &["Reads item `index`, without reading the others".to_owned()],
                &tags,
            );
        }
        let modifier = if bounded_view && self.typed {
            "override "
        } else {
            ""
        };
        writer.open(format!(
            "{modifier}get(index{}){} {{",
            self.annotation("number"),
            self.annotation(table)
        ));
        let bounds = self.schema.item_bounds(index);
        let bounded = self.reads.bounded[index];
        let shared = bounded && bounds == ItemBounds::ByOffsetType;
        let reader = if shared {
            writer.line("const reader = this._reader;");
            "reader"
        } else {
            "this._reader"
        };
        let arguments = || vec![text("this._position"), text("this._length"), text("index")];
        let in_place = || {
            let offset = call(format!("{reader}.getVectorItemOffset"), arguments());
            call(format!("new {table}"), vec![text(reader), offset])
        };

        // Choose the view once per item. Within that view each field,
        // including every nested table, knows its bounds.
        if bounds == ItemBounds::ByOffsetType && !bounded_view {
            let width = definition.offset_type().size();
            writer.open(format!("if ({reader}.offsetSize() === {width}) {{"));
            writer.statement(&STYLE, "return ", &in_place(), ";");
            writer.close("}");
            if shared {
                writer.blank();
            }
        }

        let item = if bounds == ItemBounds::InPlace {
            in_place()
        } else if bounded {
            let mut args = arguments();
            args.insert(0, text(reader));
            let bounds = bounded_item_reader(self.schema.bounded_vector_offset_type(index));
            writer.statement(&STYLE, "const item = ", &call(bounds, args), ";");
            writer.blank();
            let args = vec![text(reader), text("item.start"), text("item.end")];
            call(self.nested_method(index, ReadAs::Reader, true), args)
        } else {
            let mut args = arguments();
            args.insert(0, text(reader));
            args.push(text(format!("{table}.LAYOUT")));
            let reader = call("getVectorItemReader", args);
            call(format!("new {table}"), vec![reader, text("0")])
        };
        writer.statement(&STYLE, "return ", &item, ";");
        writer.close("}");
    }

    /// A vector's `fields()`, which reads every item's fields
    fn vector_fields(&self, writer: &mut CodeWriter, index: usize) {
        let definition = self.schema.definition(index);
        let table = &definition.name;
        self.view_fields(
            writer,
            table,
            &["@throws {DecodeError} If an item lies outside the bytes.".to_owned()],
        );
        // A field of another width can share the table even when every
        // vector reads in place. Keep the single pass over those vectors:
        // collecting all the ends first would allocate an array and could
        // report a later item's bad end before an earlier item's bad field.
        if !self.reads.bounded[index] {
            self.vector_from_offsets(writer, index);
            writer.close("}");
            return;
        }

        let bounds = self.schema.item_bounds(index);
        // A caller can also construct the public view directly. Dispatch
        // once before the loop and share the checked loop with the subclass.
        if bounds == ItemBounds::ByOffsetType {
            let width = definition.offset_type().size();
            writer.open(format!("if (this._reader.offsetSize() !== {width}) {{"));
            writer.line("return this._fieldsWithin();");
            writer.close("}");
            writer.blank();
            self.vector_loop(writer, index, false);
            writer.close("}");
            writer.blank();

            self.doc(
                writer,
                &[],
                &[
                    "@protected".to_owned(),
                    format!("@returns {{{table}Fields[]}}"),
                ],
            );
            let method = if self.typed {
                "protected _fieldsWithin"
            } else {
                "_fieldsWithin"
            };
            self.signature(writer, method, &[], &format!("{table}Fields[]"));
        }
        self.vector_loop(writer, index, bounds != ItemBounds::InPlace);
        writer.close("}");
    }

    /// The ordinary view when the item never needs an explicit end.
    fn vector_from_offsets(&self, writer: &mut CodeWriter, index: usize) {
        let table = &self.schema.definition(index).name;
        writer.statement(
            &STYLE,
            "const offsets = ",
            &call(
                "this._reader.getVectorOffsets",
                vec![text("this._position")],
            ),
            ";",
        );
        writer.statement(
            &STYLE,
            "const items = ",
            &self.new_array(table, "offsets.length"),
            ";",
        );
        writer.blank();
        writer.open("for (let i = 0; i < offsets.length; i++) {");
        let arguments = vec![text("this._reader"), text("offsets[i]")];
        let method = self.nested_method(index, ReadAs::Fields, false);
        writer.statement(&STYLE, "items[i] = ", &call(method, arguments), ";");
        writer.close("}");
        writer.blank();
        writer.line("return items;");
    }

    /// Opens a view's `fields()`, which reads every item's fields at once
    fn view_fields(&self, writer: &mut CodeWriter, item: &str, throws: &[String]) {
        let mut tags = vec![format!("@returns {{{item}Fields[]}}")];
        tags.extend_from_slice(throws);
        self.doc(
            writer,
            &[format!(
                "Reads the `{item}Fields` of every item, from the first to the last"
            )],
            &tags,
        );
        writer.open(format!(
            "fields(){} {{",
            self.annotation(&format!("{item}Fields[]"))
        ));
    }

    /// One end per item and no array of offsets. Keep the loop with its
    /// table so that V8 can inline the same read on every iteration even
    /// when a message holds vectors of several table types.
    fn vector_loop(&self, writer: &mut CodeWriter, index: usize, bounded: bool) {
        let definition = self.schema.definition(index);
        let table = &definition.name;
        writer.line("const reader = this._reader;");
        writer.line("const position = this._position;");
        writer.line("const count = this._length;");
        let size = if bounded {
            writer.line("const size = reader.offsetSize();");
            "size".to_owned()
        } else {
            definition.offset_type().size().to_string()
        };
        writer.statement(
            &STYLE,
            "const items = ",
            &self.new_array(table, "count"),
            ";",
        );
        writer.line(format!("let start = position + (count + 1) * {size};"));
        writer.blank();

        writer.open("for (let i = 0; i < count; i++) {");
        writer.line("const end = getVectorItemEnd(reader, position, i, start);");
        let method = self.nested_method(index, ReadAs::Fields, bounded);
        let mut arguments = vec![text("reader"), text("start")];
        if bounded {
            arguments.push(text("end"));
        }
        writer.statement(&STYLE, "items[i] = ", &call(method, arguments), ";");
        writer.line("start = end;");
        writer.close("}");
        writer.blank();
        writer.line("return items;");
    }

    /// A new array of `length` items of a type, whose type TypeScript gives
    fn new_array(&self, item: &str, length: &str) -> Expr {
        if self.typed {
            text(format!("new Array<{item}Fields>({length})"))
        } else {
            // A JSDoc cast types the array, which would otherwise be `any[]`.
            // Its expression takes the parentheses that the cast needs, and
            // breaks within them as a call's lone argument does.
            call(
                format!("/** @type {{{item}Fields[]}} */ "),
                vec![text(format!("new Array({length})"))],
            )
        }
    }

    /// The view of an array of a struct, which reads each struct when it's
    /// asked for, from a view of their bytes
    fn struct_array_view(&self, writer: &mut CodeWriter, definition: &Definition) {
        let structure = &definition.name;
        // Struct `index`'s offset in the array's bytes, which bound its reads,
        // rather than a check of `index` in each getter, which took 12% longer
        // to sum an array's structs field by field
        let offset = format!("index * {}", definition.struct_layout().size);

        writer.lines(&doc_comment(&[
            format!("An array of `{structure}`s, which reads each struct when it's asked for."),
            String::new(),
            "Its getters take a struct's index, an integer, which they check only by".to_owned(),
            "reading within the array's bytes.".to_owned(),
        ]));
        writer.open(format!("export class {} {{", view_name(definition)));
        self.private_field(writer, "bytes", &self.built_in("Uint8Array"));
        self.private_field(writer, "length", "number");
        writer.blank();

        self.doc(
            writer,
            &["Views the array at `position`, as its parent's getter finds it".to_owned()],
            &[
                "@param {TableReader} reader".to_owned(),
                "@param {number} position".to_owned(),
                "@throws {DecodeError} If the array lies outside the bytes.".to_owned(),
            ],
        );
        writer.open(format!(
            "constructor(reader{}, position{}) {{",
            self.annotation("TableReader"),
            self.annotation("number")
        ));
        writer.statement(
            &STYLE,
            "this._bytes = ",
            &call(
                "reader.getStructArray",
                vec![text("position"), text(format!("{structure}.SIZE"))],
            ),
            ";",
        );
        writer.line(format!(
            "this._length = this._bytes.length / {structure}.SIZE;"
        ));
        writer.close("}");
        writer.blank();

        self.view_length(writer, "The number of structs");
        writer.blank();

        self.doc(
            writer,
            &["Reads struct `index`".to_owned()],
            &[
                "@param {number} index".to_owned(),
                format!("@returns {{{structure}}}"),
                "@throws {DecodeError} If the array has no struct `index`.".to_owned(),
            ],
        );
        writer.open(format!(
            "get(index{}){} {{",
            self.annotation("number"),
            self.annotation(structure)
        ));
        writer.statement(
            &STYLE,
            "return ",
            &call(
                format!("new {structure}"),
                vec![text("this._bytes"), text(&offset)],
            ),
            ";",
        );
        writer.close("}");

        let reads = self.struct_reads(definition, ReadAs::Reader, "this._bytes", &offset);
        for Read {
            field,
            expression: read,
            ..
        } in reads
        {
            let return_type = self.value_type(field);
            writer.blank();
            self.struct_getter_doc(writer, field, &return_type);
            writer.open(format!(
                "{}(index{}){} {{",
                view_identifier(&field.name),
                self.annotation("number"),
                self.annotation(&return_type)
            ));
            if field.field_type == FieldType::Scalar(Scalar::Bool) {
                return_bool(writer, &read);
            } else {
                writer.statement(&STYLE, "return ", &read, ";");
            }
            writer.close("}");
        }
        writer.blank();

        self.struct_array_fields(writer, definition);
        writer.close("}");
    }

    /// An array of structs' `fields()`, which reads every struct's fields
    fn struct_array_fields(&self, writer: &mut CodeWriter, definition: &Definition) {
        let structure = &definition.name;

        self.view_fields(writer, structure, &[]);
        // The struct's reads in the loop, from the bytes in a local, rather
        // than its read() of this._bytes, which took a quarter longer
        writer.line("const bytes = this._bytes;");
        writer.statement(
            &STYLE,
            "const items = ",
            &self.new_array(structure, "this._length"),
            ";",
        );
        writer.blank();
        writer.open("for (let i = 0; i < items.length; i++) {");
        writer.line(format!(
            "const offset = i * {};",
            definition.struct_layout().size
        ));
        let reads = self.struct_reads(definition, ReadAs::Fields, "bytes", "offset");
        write_object(writer, "items[i] = ", &reads);
        writer.close("}");
        writer.blank();
        writer.line("return items;");
        writer.close("}");
    }

    /// A view's `length()`, which it read when it was made
    fn view_length(&self, writer: &mut CodeWriter, summary: &str) {
        self.getter_doc(writer, &[summary.to_owned()], "number");
        writer.open(format!("length(){} {{", self.annotation("number")));
        writer.line("return this._length;");
        writer.close("}");
    }

    /// The interface, or `JSDoc` typedef, of the values that write a definition
    fn fields_type(&self, writer: &mut CodeWriter, definition: &Definition) {
        let name = format!("{}Fields", definition.name);
        let summary = format!("The fields of {}, to write", article(&definition.name));

        if self.typed {
            writer.lines(&doc_comment(&[summary]));
            writer.open(format!("export interface {name} {{"));
            for field in &definition.fields {
                writer.lines(&doc_comment(&schema_docs(&field.docs)));
                // `undefined` too, so that a getter's result passes through
                // where `exactOptionalPropertyTypes` holds
                let input = self.input_type(field);
                writer.line(if field.optional {
                    format!("{}?: {input} | undefined;", identifier(&field.name))
                } else {
                    format!("{}: {input};", identifier(&field.name))
                });
            }
            writer.close("}");
        } else {
            let mut lines = vec![
                summary,
                String::new(),
                format!("@typedef {{object}} {name}"),
            ];
            for field in &definition.fields {
                let description = schema_docs(&field.docs).join(" ");
                let name = identifier(&field.name);
                let property = format!(
                    "@property {{{}}} {} {description}",
                    self.input_type(field),
                    if field.optional {
                        format!("[{name}]")
                    } else {
                        name
                    }
                );
                lines.push(property.trim_end().to_owned());
            }
            writer.lines(&doc_comment(&lines));
        }
    }

    /// An enum: an object of its values by their names in `PascalCase`, and
    /// a type of the same name, an alias of its integer type, since a field
    /// of the enum holds any integer of that type. The object is frozen, so
    /// that its values are constants, of literal types.
    ///
    /// Most bundlers keep a call that they don't know to have no side
    /// effects, so the call that freezes the object is annotated, and a
    /// bundler leaves out an enum that nothing reads. The call is the
    /// language's own, on an object that nothing else holds, so it's
    /// annotated whichever runtime the module imports.
    fn enumeration(&self, writer: &mut CodeWriter, enumeration: &Enum) {
        let name = &enumeration.name;
        let underlying = enumeration.underlying;

        writer.lines(&doc_comment(&schema_docs(&enumeration.docs)));

        let declaration = format!("export const {name} =");
        let call = "/* @__PURE__ */ globalThis.Object.freeze(";
        let flat = format!("{declaration} {call}");
        if writer.fits(&STYLE, &format!("{flat}{{")) {
            writer.open(format!("{flat}{{"));
            enum_values(writer, enumeration);
            writer.close("});");
        } else if writer.fits(&STYLE, &flat) {
            // As oxfmt breaks it where only the brace doesn't fit
            writer.open(flat);
            writer.open("{");
            enum_values(writer, enumeration);
            writer.close("}");
            writer.close(");");
        } else {
            // As oxfmt breaks a longer one: after the `=`
            writer.open(declaration);
            writer.open(format!("{call}{{"));
            enum_values(writer, enumeration);
            writer.close("});");
            writer.dedent();
        }

        let summary = format!(
            "A value of {{@link {name}}}: one that it names, or any other `{}`",
            underlying.name()
        );
        writer.blank();
        if self.typed {
            writer.lines(&doc_comment(&[summary]));
            writer.line(format!("export type {name} = {};", scalar_type(underlying)));
        } else {
            let typedef = format!("@typedef {{{}}} {name}", scalar_type(underlying));
            writer.lines(&doc_comment(&[summary, String::new(), typedef]));
        }
    }

    /// The calls that add a table's fields to its sizer, in order
    fn sizes(&self, writer: &mut CodeWriter, definition: &Definition) {
        for field in &definition.fields {
            self.present_size(writer, definition.offset_type(), field);
        }
    }

    /// The calls that add a message's fields to its sizer, in order, when
    /// its strings were encoded into the string scratch: each run of them
    /// is added by its length there, and its position kept for its copy
    fn scratch_sizes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        strings: &ScratchStrings,
    ) {
        for (index, field) in definition.fields.iter().enumerate() {
            if field.field_type != FieldType::String {
                self.present_size(writer, definition.offset_type(), field);
            } else if let Some(run) = strings.run_from(index) {
                writer.line(format!(
                    "const run{index} = sizer.addStringRun({});",
                    run.byte_length()
                ));
            }
        }
    }

    /// The calls that add a field to its table's sizer, if it's present
    fn present_size(&self, writer: &mut CodeWriter, parent: OffsetType, field: &Field) {
        if !field.optional {
            self.size(writer, parent, field);
            return;
        }

        // An absent field adds nothing: its offset is counted with the
        // table's others
        writer.open(format!(
            "if (fields.{} != null) {{",
            identifier(&field.name)
        ));
        self.size(writer, parent, field);
        writer.close("}");
    }

    /// The calls that add a field to its table's sizer
    fn size(&self, writer: &mut CodeWriter, parent: OffsetType, field: &Field) {
        {
            let value = format!("fields.{}", identifier(&field.name));
            let (method, arguments) = match field.field_type {
                FieldType::Scalar(scalar) => (format!("add{}", scalar_method(scalar)), vec![]),
                FieldType::Array(Scalar::Bool) => (
                    "addBoolArray".to_owned(),
                    vec![text(format!("{value}.length"))],
                ),
                FieldType::Array(scalar) => (
                    format!("add{}Array", scalar_method(scalar)),
                    vec![text(format!("{value}.length"))],
                ),
                FieldType::String => ("addString".to_owned(), vec![text(value)]),
                FieldType::StringVector => ("addStringVector".to_owned(), vec![text(value)]),
                FieldType::Struct(index) => {
                    let structure = &self.schema.definition(index).name;
                    (
                        "addStruct".to_owned(),
                        vec![text(format!("{structure}.SIZE"))],
                    )
                }
                FieldType::StructArray(index) => {
                    let structure = &self.schema.definition(index).name;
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
                    let table = &self.schema.definition(index).name;
                    writer.line(format!("sizer.addTable({table}.ALIGNMENT);"));
                    writer.statement(
                        &STYLE,
                        "",
                        &call(
                            self.nested_writer(parent, index, "size"),
                            vec![text("sizer"), text(value)],
                        ),
                        ";",
                    );
                    return;
                }
                FieldType::Vector(index) => {
                    let table = &self.schema.definition(index).name;
                    writer.line(format!("sizer.addVector({value}.length);"));
                    // Items of the same length are added at once
                    if self.fixed.table(index).is_some() {
                        let arguments = vec![
                            text(format!("{value}.length")),
                            text(format!("{table}.SIZE")),
                        ];
                        writer.statement(&STYLE, "", &call("sizer.addTableBytes", arguments), ";");
                        return;
                    }
                    writer.open(format!("for (const item of {value}) {{"));
                    if self.schema.item_alignment(field).is_some() {
                        writer.line(format!("sizer.addTable({table}.ALIGNMENT);"));
                    }
                    let size = self.nested_writer(parent, index, "size");
                    writer.line(format!("{size}(sizer, item);"));
                    writer.close("}");
                    return;
                }
            };
            writer.statement(&STYLE, "", &call(format!("sizer.{method}"), arguments), ";");
        }
    }

    /// The calls that write a table's fields, in order
    fn writes(&self, writer: &mut CodeWriter, definition: &Definition) {
        for (index, field) in definition.fields.iter().enumerate() {
            self.present_write(writer, definition.offset_type(), index, field);
        }
    }

    /// The calls that write a message's fields, in order, when its strings
    /// were copied from the string scratch, with their offsets: the writer
    /// moves past each run
    fn scratch_writes(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        strings: &ScratchStrings,
    ) {
        for (index, field) in definition.fields.iter().enumerate() {
            if field.field_type != FieldType::String {
                self.present_write(writer, definition.offset_type(), index, field);
            } else if let Some(run) = strings.run_from(index) {
                writer.line(format!("writer.reserveStringRun({});", run.byte_length()));
            }
        }
    }

    /// The calls that write field `index` of a table, or leave it out if
    /// it's absent
    fn present_write(
        &self,
        writer: &mut CodeWriter,
        parent: OffsetType,
        index: usize,
        field: &Field,
    ) {
        if !field.optional {
            self.write(writer, parent, index, field);
            return;
        }

        writer.open(format!(
            "if (fields.{} == null) {{",
            identifier(&field.name)
        ));
        writer.line(format!("writer.setAbsent({index});"));
        writer.close("} else {");
        writer.indent();
        self.write(writer, parent, index, field);
        writer.close("}");
    }

    /// The calls that write field `index` of a table
    fn write(&self, writer: &mut CodeWriter, parent: OffsetType, index: usize, field: &Field) {
        {
            let value = format!("fields.{}", identifier(&field.name));
            let position = text(index.to_string());
            let (method, arguments) = match field.field_type {
                FieldType::Scalar(scalar) => (
                    format!("set{}", scalar_method(scalar)),
                    vec![position, stored_value(scalar, &value)],
                ),
                FieldType::Array(Scalar::Bool) => {
                    ("setBoolArray".to_owned(), vec![position, text(value)])
                }
                FieldType::Array(scalar) => (
                    format!("set{}Array", scalar_method(scalar)),
                    vec![position, text(value)],
                ),
                FieldType::String => ("setString".to_owned(), vec![position, text(value)]),
                FieldType::StringVector => {
                    ("setStringVector".to_owned(), vec![position, text(value)])
                }
                FieldType::Struct(struct_index) => {
                    let structure = &self.schema.definition(struct_index).name;
                    (
                        "setStruct".to_owned(),
                        vec![
                            position,
                            call(format!("{structure}.serialize"), vec![text(value)]),
                        ],
                    )
                }
                FieldType::StructArray(struct_index) => {
                    // Written into the table's bytes where the writer
                    // reserves them, rather than into bytes of their own
                    let structure = &self.schema.definition(struct_index).name;
                    let reserve = call(
                        "writer.reserveStructArray",
                        vec![
                            position,
                            text(format!("{value}.length")),
                            text(format!("{structure}.SIZE")),
                            text(format!("{structure}.ALIGNMENT")),
                        ],
                    );
                    items_writes(writer, index, structure, &reserve, &value);
                    return;
                }
                FieldType::Table(table_index) => {
                    let table = &self.schema.definition(table_index).name;
                    writer.line(format!("writer.setTable({index}, {table}.ALIGNMENT);"));
                    writer.statement(
                        &STYLE,
                        "",
                        &call(
                            self.nested_writer(parent, table_index, "write"),
                            vec![text("writer"), text(value)],
                        ),
                        ";",
                    );
                    return;
                }
                FieldType::Vector(table_index) if self.fixed.table(table_index).is_some() => {
                    let table = &self.schema.definition(table_index).name;
                    let reserve = call(
                        "writer.reserveTableVector",
                        vec![
                            position,
                            text(format!("{value}.length")),
                            text(format!("{table}.SIZE")),
                        ],
                    );
                    items_writes(writer, index, table, &reserve, &value);
                    return;
                }
                FieldType::Vector(table_index) => {
                    self.write_vector(writer, parent, index, field, table_index, &value);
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
    }

    /// Writes each variable-size table and its end. The first item's
    /// padding, if any, precedes the vector's count.
    fn write_vector(
        &self,
        writer: &mut CodeWriter,
        parent: OffsetType,
        index: usize,
        field: &Field,
        table_index: usize,
        value: &str,
    ) {
        let table = &self.schema.definition(table_index).name;
        let vector = format!("vector{index}");
        let mut start = vec![text(index.to_string()), text(format!("{value}.length"))];
        let mut end = vec![text(&vector), text("i")];
        let (set_vector, set_end) = if self.schema.item_alignment(field).is_some() {
            start.insert(0, text("writer"));
            start.push(text(format!("{table}.ALIGNMENT")));
            end.insert(0, text("writer"));
            end.push(text(format!("{value}.length")));
            end.push(text(format!("{table}.ALIGNMENT")));
            ("setVectorAligned", "setItemEndAligned")
        } else {
            ("writer.setVector", "writer.setItemEnd")
        };
        writer.statement(
            &STYLE,
            &format!("const {vector} = "),
            &call(set_vector, start),
            ";",
        );
        writer.open(format!("for (let i = 0; i < {value}.length; i++) {{"));
        let write = self.nested_writer(parent, table_index, "write");
        writer.line(format!("{write}(writer, {value}[i]);"));
        writer.statement(&STYLE, "", &call(set_end, end), ";");
        writer.close("}");
    }

    /// The position of a field in an instance getter
    fn getter_offset(&self, definition: &Definition, index: usize, at: TableAt) -> Expr {
        match at {
            TableAt::Root => call("this._reader.rootOffset", vec![text(index.to_string())]),
            TableAt::Position => call(
                "this._reader.fieldOffset",
                vec![text("this._position"), text(index.to_string())],
            ),
            TableAt::Shared => {
                let offset = index * definition.offset_type().size();
                let mut arguments = vec![text(offset.to_string())];
                self.append_field_size(&mut arguments, &definition.fields[index]);
                call("this._offset", arguments)
            }
            TableAt::Bounded => self.bounded_offset(
                definition,
                index,
                "this._reader",
                "this._position",
                "this._end",
            ),
        }
    }

    fn getters(&self, writer: &mut CodeWriter, definition: &Definition, at: TableAt) {
        let root = matches!(at, TableAt::Root);
        for (index, field) in definition.fields.iter().enumerate() {
            let offset = self.getter_offset(definition, index, at);
            let return_type = self.value_type(field);
            // A scalar that may be missing returns its default rather than
            // undefined, since V8 boxes a number that it merges with
            // another type, which took 1.5 times as long to read
            let default = match field.field_type {
                FieldType::Scalar(scalar) => field.default.map(|value| ts_literal(value, scalar)),
                _ => None,
            };
            let returned = if field.may_be_missing() && default.is_none() {
                format!("{return_type} | undefined")
            } else {
                return_type.clone()
            };

            writer.blank();
            self.getter_doc(writer, &getter_docs(field, default.as_deref()), &returned);
            writer.open(format!(
                "{}(){} {{",
                identifier(&field.name),
                self.annotation(&returned)
            ));

            // A field that may be missing is read from its offset once the
            // checks find it in the table; every other field as before
            let missing = default.as_deref().unwrap_or("undefined");
            let read_offset = offset.clone();
            let offset = if field.may_be_missing() {
                missing_checks(writer, definition.presence(index), root, offset, missing)
            } else {
                offset
            };

            match field.field_type {
                FieldType::Scalar(scalar) => {
                    let get = call(
                        format!("this._reader.get{}", scalar_method(scalar)),
                        vec![offset],
                    );
                    if scalar == Scalar::Bool {
                        return_bool(writer, &get);
                    } else {
                        writer.statement(&STYLE, "return ", &get, ";");
                    }
                }
                FieldType::Array(scalar) => {
                    let get = call(
                        format!("this._reader.get{}Array", scalar_method(scalar)),
                        vec![offset],
                    );
                    writer.statement(&STYLE, "return ", &get, ";");
                }
                FieldType::String => {
                    writer.statement(
                        &STYLE,
                        "return ",
                        &call("this._reader.getString", vec![offset]),
                        ";",
                    );
                }
                FieldType::Struct(index) => {
                    let structure = &self.schema.definition(index).name;
                    let read = call(
                        format!("new {structure}"),
                        vec![text("this._reader.bytes()"), offset],
                    );
                    writer.statement(&STYLE, "return ", &read, ";");
                }
                FieldType::Table(table) => {
                    let read = self.nested_read(definition, table, at, ReadAs::Reader, offset);
                    writer.statement(&STYLE, "return ", &read, ";");
                }
                FieldType::StringVector | FieldType::StructArray(_) | FieldType::Vector(_) => {
                    // A view, which reads each item when it's asked for
                    let view = self.view_constructor(definition, field, &return_type);
                    let read = call(view, vec![text("this._reader"), offset]);
                    writer.statement(&STYLE, "return ", &read, ";");
                }
            }

            writer.close("}");

            if default.is_some() {
                self.presence_method(writer, definition, index, field, root, &read_offset);
            } else if let FieldType::Array(scalar) = field.field_type
                && scalar.size() > 1
            {
                self.array_view(
                    writer,
                    field,
                    scalar,
                    definition.presence(index),
                    root,
                    read_offset,
                );
            }
        }
    }

    /// The lazy counterpart to an array getter that may copy unaligned
    /// elements. Both getters return undefined for the same missing fields.
    fn array_view(
        &self,
        writer: &mut CodeWriter,
        field: &Field,
        scalar: Scalar,
        presence: Presence,
        root: bool,
        offset: Expr,
    ) {
        let name = camel_case(&field.name);
        let class = format!("views.{}View", scalar_method(scalar));
        let result = if field.may_be_missing() {
            format!("{class} | undefined")
        } else {
            class.clone()
        };

        writer.blank();
        self.getter_doc(
            writer,
            &[format!(
                "Views the elements of `{}()` without copying them",
                identifier(&field.name)
            )],
            &result,
        );
        writer.open(format!("{name}View(){} {{", self.annotation(&result)));
        let position = missing_checks(writer, presence, root, offset, "undefined");
        let view = call(format!("new {class}"), vec![text("this._reader"), position]);
        writer.statement(&STYLE, "return ", &view, ";");
        writer.close("}");
    }

    /// The method that tells whether the table holds a scalar that may be
    /// missing, `has<Field>()`, whose getter returns the default otherwise
    fn presence_method(
        &self,
        writer: &mut CodeWriter,
        definition: &Definition,
        index: usize,
        field: &Field,
        root: bool,
        offset: &Expr,
    ) {
        writer.blank();
        self.doc(
            writer,
            &[format!(
                "Whether the table holds `{}`",
                camel_case(&field.name)
            )],
            &["@returns {boolean}".to_owned()],
        );
        writer.open(format!(
            "{}(){} {{",
            identifier(&format!("has_{}", field.name)),
            self.annotation("boolean")
        ));

        let presence = definition.presence(index);
        let since = presence.added.map(|added| since_condition(added, root));
        match (since, presence.checks_offset) {
            (Some(since), false) => writer.line(format!("return {};", since.present)),
            (since, true) => {
                if let Some(since) = since {
                    writer.open(format!("if ({}) {{", since.missing));
                    writer.line("return false;");
                    writer.close("}");
                    writer.blank();
                }
                let absent = if root { "0" } else { "this._position" };
                writer.statement(&STYLE, "return ", offset, &format!(" !== {absent};"));
            }
            (None, false) => unreachable!("a field that may be missing has a check"),
        }
        writer.close("}");
    }

    /// The documentation of a view's getter of a field of struct `index`,
    /// with its parameter and return type in JavaScript
    fn struct_getter_doc(&self, writer: &mut CodeWriter, field: &Field, return_type: &str) {
        let mut docs = schema_docs(&field.docs);
        if !docs.is_empty() {
            docs.push(String::new());
        }
        docs.push(format!(
            "Reads `{}` of struct `index`, without reading the others",
            identifier(&field.name)
        ));
        let tags = [
            "@param {number} index".to_owned(),
            format!("@returns {{{return_type}}}"),
            "@throws {DecodeError} If the array has no struct `index`.".to_owned(),
        ];
        self.doc(writer, &docs, &tags);
    }

    /// An override inherits the documentation of the public getter.
    fn override_method(&self, writer: &mut CodeWriter) -> &'static str {
        if self.typed {
            "override "
        } else {
            writer.line("/** @override */");
            ""
        }
    }

    /// A getter's documentation, with its return type in JavaScript
    fn getter_doc(&self, writer: &mut CodeWriter, docs: &[String], return_type: &str) {
        if self.typed {
            writer.lines(&doc_comment(docs));
            return;
        }

        // `@returns {type} description` on one line when it fits
        if let [line] = docs {
            let folded = format!("/** @returns {{{return_type}}} {} */", comment_text(line));
            if writer_fits(writer, &folded) {
                writer.line(folded);
                return;
            }
        }
        let tags = [format!("@returns {{{return_type}}}")];
        self.doc(writer, docs, &tags);
    }

    /// Documentation with `JSDoc` type tags, which TypeScript leaves out. A
    /// line that doesn't start with `@` continues the tag before it.
    /// A versioned message's `versionOf()`, which reads the version in a
    /// header without checking it, so that an application can choose the
    /// reader of that version before it constructs one
    fn version_of(&self, writer: &mut CodeWriter, name: &str) {
        let bytes = self.built_in("Uint8Array");
        self.doc(
            writer,
            &[
                "Returns the format version in the header of `bytes`, without checking".to_owned(),
                "it, so that an application can choose the reader of that version".to_owned(),
            ],
            &[
                format!("@param {{{bytes}}} bytes"),
                "@returns {number}".to_owned(),
                "@throws {DecodeError} If the header doesn't fit in `bytes`.".to_owned(),
            ],
        );
        writer.open(format!(
            "static versionOf(bytes{}){} {{",
            self.annotation(&bytes),
            self.annotation("number")
        ));
        writer.statement(
            &STYLE,
            "return ",
            &call(
                "new TableReader",
                vec![text("bytes"), text(format!("{name}.#LAYOUT"))],
            ),
            ".version();",
        );
        writer.close("}");
    }

    fn doc(&self, writer: &mut CodeWriter, docs: &[String], tags: &[String]) {
        let mut kept = false;
        let tags: Vec<&String> = tags
            .iter()
            .filter(|tag| {
                if tag.starts_with('@') {
                    kept = !self.typed || tag.starts_with("@throws");
                }
                kept
            })
            .collect();

        let mut lines = docs.to_vec();
        if !lines.is_empty() && !tags.is_empty() {
            lines.push(String::new());
        }
        lines.extend(tags.into_iter().cloned());
        writer.lines(&doc_comment(&lines));
    }

    /// The view and its bounded subclass, if any, share one constructor.
    fn reader_fields(&self, writer: &mut CodeWriter, inherited: bool, last: Option<(&str, &str)>) {
        if self.typed {
            let access = if inherited { "protected" } else { "private" };
            writer.line(format!("declare {access} readonly _reader: TableReader;"));
            writer.line(format!("declare {access} readonly _position: number;"));
            if let Some((name, ty)) = last {
                writer.line(format!("declare {access} readonly _{name}: {ty};"));
            }
        }
    }

    /// Declares a field that the constructor assigns, without defining it.
    /// A `#name` field, or any field that the class defines, is first
    /// `undefined` and then assigned, so V8 holds it as mutable and of any
    /// type, and reads through it took up to 17% longer. TypeScript's
    /// `private declare` emits nothing, and JavaScript declares nothing: its
    /// types, which its doc comments give, follow from the constructor's
    /// assignment.
    fn private_field(&self, writer: &mut CodeWriter, name: &str, field_type: &str) {
        if self.typed {
            writer.line(format!("declare private readonly _{name}: {field_type};"));
        }
    }

    fn static_readonly(&self) -> &'static str {
        if self.typed {
            "static readonly "
        } else {
            "static "
        }
    }

    /// Opens a method of `parameters`, each a name and its type, broken over
    /// lines when it's too long, as oxfmt breaks it
    fn signature(
        &self,
        writer: &mut CodeWriter,
        method: &str,
        parameters: &[(&str, String)],
        return_type: &str,
    ) {
        let parameters = parameters
            .iter()
            .map(|(name, parameter_type)| {
                // An optional parameter, `name?`, is optional in its JSDoc alone
                // in JavaScript
                let name = if self.typed {
                    name
                } else {
                    name.trim_end_matches('?')
                };
                text(format!("{name}{}", self.annotation(parameter_type)))
            })
            .collect();
        writer.statement(
            &STYLE,
            "",
            &call(method, parameters),
            &format!("{} {{", self.annotation(return_type)),
        );
        writer.indent();
    }

    fn annotation(&self, type_name: &str) -> String {
        if self.typed && !type_name.is_empty() {
            format!(": {type_name}")
        } else {
            String::new()
        }
    }

    /// The type that a getter returns. An array of enums is the typed array of
    /// their integer type, which has no type of its elements to name the enum.
    fn value_type(&self, field: &Field) -> String {
        let schema = self.schema;
        match field.field_type {
            FieldType::Scalar(scalar) => element_type(field, scalar, schema).to_owned(),
            // The bytes of an array of bools, read in place
            FieldType::Array(scalar) => self.built_in(typed_array(scalar)),
            FieldType::String => "string".to_owned(),
            // A view of the strings, which reads each one when it's asked for
            FieldType::StringVector => "StringVector".to_owned(),
            FieldType::Struct(index) | FieldType::Table(index) => {
                schema.definition(index).name.clone()
            }
            // A view of the items, which reads each one when it's asked for
            FieldType::Vector(index) | FieldType::StructArray(index) => {
                view_name(schema.definition(index))
            }
        }
    }

    /// The type that a field's setter takes
    fn input_type(&self, field: &Field) -> String {
        let schema = self.schema;
        match field.field_type {
            FieldType::Scalar(scalar) => element_type(field, scalar, schema).to_owned(),
            // Bools, which the writer writes as bytes of 1 and 0
            FieldType::Array(Scalar::Bool) => "readonly boolean[]".to_owned(),
            // An array rather than any array-like, which a string is too
            FieldType::StringVector => "readonly string[]".to_owned(),
            FieldType::Array(scalar) => {
                format!(
                    "ArrayLike<{}> | {}",
                    element_type(field, scalar, schema),
                    self.built_in(typed_array(scalar))
                )
            }
            FieldType::String => "string".to_owned(),
            FieldType::Struct(index) | FieldType::Table(index) => {
                format!("{}Fields", schema.definition(index).name)
            }
            FieldType::StructArray(index) | FieldType::Vector(index) => {
                format!("readonly {}Fields[]", schema.definition(index).name)
            }
        }
    }

    /// The built-in `name` of JavaScript, as the module refers to it: through
    /// `globalThis` where the module declares a class or an enum of that
    /// name, which would hide it.
    ///
    /// Every typed array and `DataView` that the code names goes through
    /// this. A schema can declare a `DataView` or a `Float16Array`, and the
    /// view of an array of its `Uint8`s is a `Uint8Array`. Its other names are
    /// in `reserved.rs`, which no target lets a schema declare, and which
    /// these stay out of, since schemas may already use them. `Object`, which
    /// enums freeze, always goes through `globalThis`.
    fn built_in(&self, name: &str) -> String {
        if self.declared.contains(name) {
            format!("globalThis.{name}")
        } else {
            name.to_owned()
        }
    }
}

/// Encodes the string of a message written whole straight into the caller's
/// bytes, where they have room for the most that it can take, and otherwise
/// counts its UTF-8, and returns the local that holds its length
fn forward_string_length(
    writer: &mut CodeWriter,
    definition: &Definition,
    whole: &WholeMessage,
    string: &str,
) -> String {
    let index = definition.fields.len() - 1;
    let local = format!("length{index}");
    let room = room_bytes(whole.length).saturating_add(MAX_CHARACTER_BYTES);
    writer.line(format!(
        "const room = {room} + {MAX_UNIT_BYTES} * {string}.length;"
    ));
    writer.line(format!(
        "const forward = room <= bytes.length && room <= {};",
        max_length(whole.prefix.width())
    ));

    let start = whole.length;
    let line = format!(
        "const {local} = forward ? writeUtf8(bytes, {start}, {string}) : utf8Length({string});"
    );
    if fits(2, &line) {
        writer.line(line);
    } else {
        writer.line(format!("const {local} = forward"));
        writer.indent();
        writer.line(format!("? writeUtf8(bytes, {start}, {string})"));
        writer.line(format!(": utf8Length({string});"));
        writer.dedent();
    }
    local
}

/// The most fields of a message that `read()` reads straight from the bytes.
/// The range checks and loads of a few fields cost less than a reader and its
/// `DataView`, and those of a wider message cost more.
const DIRECT_FIELDS: usize = 8;

/// The same limit where every field is a string or stored as a uint8, whose
/// loads are the cheapest. Wider loads took longer in `WebKit`, and signed
/// ones could allocate more in V8.
const DIRECT_BYTE_FIELDS: usize = 16;

/// Whether a message's `read()` reads its fields straight from the bytes,
/// rather than through a reader
fn reads_from_bytes(definition: &Definition) -> bool {
    let fields = &definition.fields;
    let limit = if fields.iter().all(is_string_or_byte) {
        DIRECT_BYTE_FIELDS
    } else {
        DIRECT_FIELDS
    };

    matches!(definition.kind, Kind::Message(layout) if layout.is_default())
        && (1..=limit).contains(&fields.len())
        && fields.iter().all(|field| {
            !field.may_be_missing()
                && matches!(field.field_type, FieldType::Scalar(_) | FieldType::String)
        })
}

/// Whether a field is a string, or a scalar stored as a uint8, such as a bool
fn is_string_or_byte(field: &Field) -> bool {
    match field.field_type {
        FieldType::String => true,
        FieldType::Scalar(scalar) => scalar.stored() == Scalar::Uint8,
        _ => false,
    }
}

/// Read the offset in the message even for a field the writer lays out at
/// a constant position.
fn read_from_bytes(field: &Field, index: usize) -> Read<'_> {
    let function = match field.field_type {
        FieldType::Scalar(scalar) => format!("read{}", scalar_method(scalar)),
        FieldType::String => "readString".to_owned(),
        _ => unreachable!("only strings and scalars are read straight from the bytes"),
    };
    let position = call(
        "readUint32",
        vec![text("bytes"), text((4 * index).to_string())],
    );
    Read {
        field,
        expression: call(function, vec![text("bytes"), position]),
        suffix: "",
    }
}

/// Whether a message holds a string field of its own, which its
/// `serialize()` encodes into the runtime's string scratch. The strings of
/// its nested tables and vectors are counted and then encoded, as before.
fn has_strings(definition: &Definition) -> bool {
    definition
        .fields
        .iter()
        .any(|field| field.field_type == FieldType::String)
}

/// A required scalar or struct takes the same space for every value.
fn size_reads_value(field: &Field) -> bool {
    field.optional
        || !matches!(
            field.field_type,
            FieldType::Scalar(_) | FieldType::Struct(_)
        )
}

/// Whether sizing a message's fields other than its strings reads the
/// fields that its `serialize()` was given: whether one may be left out, or
/// is anything but a scalar or a struct. Reading them can run a getter of
/// the caller's, which could serialize another message into the string
/// scratch, so the `serialize()` then asks whether the scratch still holds
/// its strings.
fn sizes_by_values(definition: &Definition) -> bool {
    definition
        .fields
        .iter()
        .any(|field| field.field_type != FieldType::String && size_reads_value(field))
}

/// A message's own string fields, as the `serialize()` of a message that
/// isn't written whole encodes them into the runtime's string scratch: one
/// after another from position 0, each as its count and its UTF-8, so that
/// the strings of fields that follow one another lie there as they do in the
/// table, and one copy moves the run
struct ScratchStrings {
    /// The width of a string's count, and of an offset
    width: usize,
    /// The position of the table's first offset, after its header
    header: usize,
    /// Whether the `serialize()` asks if the scratch still holds the
    /// strings before it copies them, and so keeps its take's number
    checked: bool,
    strings: Vec<ScratchString>,
}

/// A string field in the string scratch. Its locals are named after the
/// field's index, since its name may be a reserved word.
struct ScratchString {
    index: usize,
    /// The field, as `fields` holds it
    name: String,
    optional: bool,
    /// The local that holds the string
    local: String,
    /// The position where it starts: 0, or the local of the end of the
    /// string before it
    start: String,
    /// The local of the position after it
    end: String,
    /// The index of the first field of its run, which the local of the
    /// run's position in the table is named after
    run: usize,
    /// The position where its run starts
    run_start: String,
}

impl ScratchString {
    /// The expression of its offset in the table: its run's position
    /// there, and its own from the start of the run
    fn offset(&self) -> String {
        let run = format!("run{}", self.run);
        if self.start == self.run_start {
            run
        } else {
            format!("{run} + {}", span(&self.run_start, &self.start))
        }
    }
}

/// The strings of fields that follow one another
struct StringRun<'a> {
    start: &'a str,
    end: &'a str,
}

impl StringRun<'_> {
    /// The expression of the bytes of its strings' counts and UTF-8
    fn byte_length(&self) -> String {
        span(self.start, self.end)
    }
}

/// The expression of the bytes from `start` to `end` in the string scratch
fn span(start: &str, end: &str) -> String {
    if start == "0" {
        end.to_owned()
    } else {
        format!("{end} - {start}")
    }
}

impl ScratchStrings {
    fn of(definition: &Definition, layout: Layout) -> Self {
        let mut strings: Vec<ScratchString> = Vec::new();
        for (index, field) in definition.fields.iter().enumerate() {
            if field.field_type != FieldType::String {
                continue;
            }

            let before = strings.last();
            let start = before.map_or_else(|| "0".to_owned(), |before| before.end.clone());
            let (run, run_start) = match before {
                Some(before) if before.index + 1 == index => (before.run, before.run_start.clone()),
                _ => (index, start.clone()),
            };
            strings.push(ScratchString {
                index,
                name: identifier(&field.name),
                optional: field.optional,
                local: format!("string{index}"),
                start,
                end: format!("end{index}"),
                run,
                run_start,
            });
        }

        Self {
            width: layout.offset_type.size(),
            header: layout.header_size(),
            checked: sizes_by_values(definition),
            strings,
        }
    }

    /// The run that the string of field `index` starts, if the field before
    /// it isn't a string too
    fn run_from(&self, index: usize) -> Option<StringRun<'_>> {
        let first = self
            .strings
            .iter()
            .find(|string| string.index == index && string.run == index)?;
        let last = self
            .strings
            .iter()
            .rfind(|string| string.run == index)
            .unwrap_or(first);

        Some(StringRun {
            start: &first.start,
            end: &last.end,
        })
    }

    /// Reads each string into a local, takes the scratch for them, or
    /// returns what `#serializeSized()` writes if they may not fit, and
    /// encodes them. Every string is read before the scratch is taken, and
    /// nothing of the caller's runs while they're encoded.
    fn encodes(&self, writer: &mut CodeWriter, message: &str) {
        for string in &self.strings {
            writer.line(format!("const {} = fields.{};", string.local, string.name));
        }

        // A string that's left out takes no units, and no count, whose
        // bytes the room has anyway
        let single = self.strings.len() == 1;
        let units: Vec<String> = self
            .strings
            .iter()
            .map(|string| match (string.optional, single) {
                (false, _) => format!("{}.length", string.local),
                (true, true) => format!("{0} == null ? 0 : {0}.length", string.local),
                // As an operand of the sum
                (true, false) => format!("({0} == null ? 0 : {0}.length)", string.local),
            })
            .collect();
        let count_bytes = self.strings.len() * self.width;
        let take = |units: &str| format!("takeStringScratch({units}, {count_bytes})");
        let condition = |take: &str| {
            if self.checked {
                format!("const strings = {take};")
            } else {
                format!("if ({take} === 0) {{")
            }
        };
        // In a method, indented twice
        let mut line = condition(&take(&units.join(" + ")));
        if !fits(2, &line) {
            sum_statement(writer, "const units = ", &units);
            line = condition(&take("units"));
        }
        if self.checked {
            writer.line(line);
            writer.open("if (strings === 0) {");
        } else {
            writer.open(line);
        }
        writer.line(format!("return {message}.#serializeSized(fields);"));
        writer.close("}");

        for string in &self.strings {
            let encode = call(
                "encodeScratchString",
                vec![
                    text(&string.start),
                    text(&string.local),
                    text(self.width.to_string()),
                ],
            );
            if string.optional {
                writer.line(format!("let {} = {};", string.end, string.start));
                writer.open(format!("if ({} != null) {{", string.local));
                writer.statement(&STYLE, &format!("{} = ", string.end), &encode, ";");
                writer.close("}");
            } else {
                writer.statement(&STYLE, &format!("const {} = ", string.end), &encode, ";");
            }
        }
    }

    /// Has the sizer encode the message's vectors of strings, its own and
    /// those of its tables, into the scratch after its own strings, which
    /// its writer then copies. Sizing such a message reads its fields, so it
    /// keeps its take.
    ///
    /// Returns the take and the position that `TableSizer.withStringScratch()`
    /// takes for them.
    fn continues(&self) -> [Expr; 2] {
        debug_assert!(self.checked);
        let end = &self.strings.last().expect("a string").end;
        [text("strings"), text(end.as_str())]
    }

    /// Copies each run from the scratch to its position in the table, which
    /// the sizer returned, once the writer has the table's bytes, and before
    /// any other field is written, whose getter could serialize another
    /// message. If sizing the table read the caller's fields, it first
    /// returns what `#serializeSized()` writes when the scratch was taken
    /// since.
    fn copies(&self, writer: &mut CodeWriter, message: &str) {
        if self.checked {
            writer.open("if (!holdsScratchStrings(strings)) {");
            writer.line(format!("return {message}.#serializeSized(fields);"));
            writer.close("}");
        }

        writer.line("const table = writer.target();");
        for string in &self.strings {
            let Some(run) = self.run_from(string.index) else {
                continue;
            };
            let copy = call(
                "copyScratchStrings",
                vec![
                    text(run.start),
                    text(run.end),
                    text("table"),
                    text(format!("run{}", string.index)),
                ],
            );
            writer.statement(&STYLE, "", &copy, ";");
        }
    }

    /// Writes each string's offset in its field's slot, a byte at a time,
    /// as the offsets of a message written whole are written. A string
    /// that's left out keeps the 0 of the table's new bytes, which marks it
    /// absent.
    fn offsets(&self, writer: &mut CodeWriter) {
        for string in &self.strings {
            if string.optional {
                writer.open(format!("if ({} != null) {{", string.local));
            }

            // A local, unless the offset is that of its run
            let mut offset = string.offset();
            if self.width > 1 && offset.contains(' ') {
                let local = format!("offset{}", string.index);
                writer.line(format!("const {local} = {offset};"));
                offset = local;
            }
            let slot = self.header + string.index * self.width;
            let stored = Slot::Local(&offset);
            slot_stores(
                writer,
                "table",
                None,
                slot,
                self.width,
                &stored,
                Output::New,
            );

            if string.optional {
                writer.close("}");
            }
        }
    }
}

/// Whether `line` fits in the width when it's indented `levels` times
fn fits(levels: usize, line: &str) -> bool {
    levels * STYLE.indent.len() + line.len() <= STYLE.width
}

/// Writes `prefix` and the sum of `operands` as a statement of a method's
/// body, which is indented twice, broken as oxfmt breaks it: after the
/// prefix when it's too long for a line, and then at each operand
fn sum_statement(writer: &mut CodeWriter, prefix: &str, operands: &[String]) {
    let sum = operands.join(" + ");
    if fits(2, &format!("{prefix}{sum};")) {
        writer.line(format!("{prefix}{sum};"));
        return;
    }

    writer.line(prefix.trim_end());
    writer.indent();
    if fits(3, &format!("{sum};")) {
        writer.line(format!("{sum};"));
    } else {
        let last = operands.len() - 1;
        for (index, operand) in operands.iter().enumerate() {
            writer.line(if index < last {
                format!("{operand} +")
            } else {
                format!("{operand};")
            });
        }
    }
    writer.dedent();
}

/// Writes a statement that returns the sum of `operands`, in a method's
/// body, which is indented twice, broken as oxfmt breaks it: in parentheses
/// when it's too long for a line, since a line break after `return` would
/// end the statement, and then at each operand
fn return_sum(writer: &mut CodeWriter, operands: &[String]) {
    let sum = operands.join(" + ");
    if fits(2, &format!("return {sum};")) {
        writer.line(format!("return {sum};"));
        return;
    }

    writer.line("return (");
    writer.indent();
    if fits(3, &sum) {
        writer.line(sum);
    } else {
        let last = operands.len() - 1;
        for (index, operand) in operands.iter().enumerate() {
            writer.line(if index < last {
                format!("{operand} +")
            } else {
                operand.clone()
            });
        }
    }
    writer.dedent();
    writer.line(");");
}

/// The lines of a doc comment's paragraph, wrapped at 70 characters, which
/// a class member's indentation keeps within the formatter's width
fn wrap(paragraph: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in paragraph.split(' ') {
        if !line.is_empty() && line.len() + 1 + word.len() > 70 {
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

/// `count` items of `size` bytes, as an expression
fn times(size: u64, count: &str) -> String {
    if size == 1 {
        count.to_owned()
    } else {
        format!("{size} * {count}")
    }
}

/// The longest table that offsets of `width` bytes address
fn max_length(width: usize) -> u64 {
    (1u64 << (8 * width)) - 1
}

/// The checks before the read of a field that may be missing, which
/// return `missing` when the table doesn't hold it, as `presence`
/// describes them. A nested table's reader finds an absent field's
/// offset at the table's own position.
///
/// Returns the expression of the field's offset after them: `offset`,
/// once a check reads it, or the read itself.
fn missing_checks(
    writer: &mut CodeWriter,
    presence: Presence,
    root: bool,
    offset: Expr,
    missing: &str,
) -> Expr {
    if let Some(added) = presence.added {
        writer.open(format!("if ({}) {{", since_condition(added, root).missing));
        writer.line(format!("return {missing};"));
        writer.close("}");
        writer.blank();
    }

    if !presence.checks_offset {
        return offset;
    }

    writer.statement(&STYLE, "const offset = ", &offset, ";");
    let absent = if root { "0" } else { "this._position" };
    writer.open(format!("if (offset === {absent}) {{"));
    writer.line(format!("return {missing};"));
    writer.close("}");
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
/// the `root`, or of a nested table, whose offsets count from its position
fn since_condition(added: Added, root: bool) -> SinceCondition {
    let (first, end) = match added {
        Added::Version(since) => {
            return SinceCondition {
                missing: format!("this._version < {since}"),
                present: format!("this._version >= {since}"),
            };
        }
        Added::Revision { end } if root => ("this._reader.rootOffset(0)", end),
        Added::Revision { end } => (
            "this._reader.fieldOffset(this._position, 0) - this._position",
            end,
        ),
    };

    SinceCondition {
        missing: format!("{first} < {end}"),
        present: format!("{first} >= {end}"),
    }
}

/// A scalar's default as a literal of TypeScript and JavaScript: a 64-bit
/// integer's as a `bigint`, and a float's without a fraction of zeros or an
/// exponent where it has none
fn ts_literal(value: ScalarValue, scalar: Scalar) -> String {
    match value {
        ScalarValue::Bool(value) => value.to_string(),
        ScalarValue::Integer(value) if matches!(scalar, Scalar::Int64 | Scalar::Uint64) => {
            format!("{value}n")
        }
        ScalarValue::Integer(value) => value.to_string(),
        ScalarValue::Float(value) => number_literal(value),
    }
}

fn number_literal(value: f64) -> String {
    if value == 0.0 && value.is_sign_negative() {
        "-0".to_owned()
    } else if value.fract() == 0.0 && value.abs() < 1e16 {
        format!("{value}")
    } else {
        format!("{value:?}")
    }
}

fn writer_fits(_writer: &CodeWriter, line: &str) -> bool {
    // Getters are indented once, in a class
    STYLE.indent.len() + line.len() <= STYLE.width
}

/// The most structs that `serializeArray()` writes with `writeAt()`, or
/// none for a struct too long for one to stay on V8's heap
fn short_array_limit(definition: &Definition) -> Option<usize> {
    let size = definition.struct_layout().size;

    (size <= MAX_ON_HEAP_BYTES).then(|| (MAX_ON_HEAP_BYTES / size).min(MAX_SHORT_STRUCTS))
}

/// The loop of `serializeArray()` that writes every struct through one
/// `StructWriter` over `bytes`
fn write_long_array(writer: &mut CodeWriter, name: &str) {
    writer.line("const writer = new StructWriter(bytes);");
    writer.open("for (const fields of items) {");
    writer.line(format!("{name}.write(writer, fields);"));
    writer.close("}");
}

/// The writes of field `index`, an array of structs or a vector of tables of
/// fixed size, `item`s, in `value`: the writer's `reserve` of them, whose
/// position the local takes, named after the field's index, since its name
/// may be a reserved word, and then the items' writes
fn items_writes(writer: &mut CodeWriter, index: usize, item: &str, reserve: &Expr, value: &str) {
    let items = format!("items{index}");
    writer.statement(&STYLE, &format!("const {items} = "), reserve, ";");
    writer.statement(
        &STYLE,
        "",
        &call(
            format!("{item}.writeItemsAt"),
            vec![text("writer.target()"), text(items), text(value)],
        ),
        ";",
    );
}

/// The values of an enum's object, by their names, with their documentation
fn enum_values(writer: &mut CodeWriter, enumeration: &Enum) {
    let is_big = scalar_type(enumeration.underlying) == "bigint";

    for (index, value) in enumeration.values.iter().enumerate() {
        let last = index + 1 == enumeration.values.len();
        writer.lines(&doc_comment(&schema_docs(&value.docs)));
        writer.line(format!(
            "{}: {}{}{}",
            pascal_case(&value.name),
            value.value,
            if is_big { "n" } else { "" },
            if last { "" } else { "," }
        ));
    }
}

/// A schema's documentation for `JSDoc`, with `@` outside code spans as an
/// HTML entity, which editors render as `@`, so that it can't start a tag,
/// such as `@deprecated` or `@internal`, which TypeScript reads, or `@type`,
/// which would change the type of JavaScript
fn schema_docs(docs: &[String]) -> Vec<String> {
    docs.iter()
        .map(|line| escape_outside_code_spans(line, |text| text.replace('@', "&#64;")))
        .collect()
}

/// The own members of an array of structs' view, which the getters of its
/// structs' fields take a `_` after, beside those that every class does
const VIEW_MEMBERS: [&str; 3] = ["fields", "get", "length"];

/// The name of the getter of its structs' field on an array of structs' view
fn view_identifier(name: &str) -> String {
    let name = identifier(name);
    if VIEW_MEMBERS.contains(&name.as_str()) {
        format!("{name}_")
    } else {
        name
    }
}

fn identifier(name: &str) -> String {
    let name = camel_case(name);
    if MEMBERS.contains(&name.as_str()) {
        format!("{name}_")
    } else {
        name
    }
}

/// The layout of message `name`, whose version is the class's
/// `FORMAT_VERSION`
fn layout_expression(layout: Layout, name: &str) -> Expr {
    let mut entries = Vec::new();
    if layout.sized {
        entries.push(("sized".to_owned(), "true".to_owned()));
    }
    if layout.version.is_some() {
        entries.push(("version".to_owned(), format!("{name}.FORMAT_VERSION")));
    }
    if layout.offset_type != OffsetType::Uint32 {
        entries.push((
            "offsetType".to_owned(),
            format!("'{}'", layout.offset_type.name()),
        ));
    }

    if entries.is_empty() {
        text("TableLayout.DEFAULT")
    } else {
        call("TableLayout.create", vec![Expr::Object(entries)])
    }
}

/// Where a struct's field lies, `offset` bytes into the struct
fn struct_position(base: &str, offset: usize) -> Expr {
    if offset == 0 {
        text(base)
    } else {
        text(format!("{base} + {offset}"))
    }
}

/// Imports `values` from `module`, on one line if it fits. No values import
/// nothing, as for a schema without definitions.
fn import_statement(writer: &mut CodeWriter, values: &[String], module: &str) {
    if values.is_empty() {
        return;
    }

    let statement = format!("import {{ {} }} from '{module}';", values.join(", "));
    if statement.len() <= STYLE.width {
        writer.line(statement);
    } else {
        writer.open("import {");
        let last = values.len() - 1;
        for (index, value) in values.iter().enumerate() {
            writer.line(if index < last {
                format!("{value},")
            } else {
                value.clone()
            });
        }
        writer.close(format!("}} from '{module}';"));
    }
}

/// Keep loops and longer field lists in one place. For a float32 and a
/// nested table, a call between the start and end took 14% longer on
/// `JavaScriptCore`, and cost more compressed bytes than the fields.
fn share_writer_body(definition: &Definition) -> bool {
    definition.fields.len() > 2
        || definition.fields.iter().any(|field| {
            matches!(
                field.field_type,
                FieldType::Vector(_) | FieldType::StructArray(_) | FieldType::StringVector
            )
        })
}

/// A constructor and a one-call read take the same position and end.
fn read_parameters(at: TableAt) -> (Vec<(&'static str, String)>, Vec<String>) {
    let mut parameters = vec![
        ("reader", "TableReader".to_owned()),
        ("position", "number".to_owned()),
    ];
    let mut tags = vec![
        "@param {TableReader} reader".to_owned(),
        "@param {number} position".to_owned(),
    ];
    match at {
        TableAt::Bounded => {
            parameters.push(("end", "number".to_owned()));
            tags.push("@param {number} end The end of the bytes the table may read".to_owned());
        }
        TableAt::Shared => {
            parameters.push(("end?", "number".to_owned()));
            tags.push(
                "@param {number} [end] The end of a bounded read. Omit to read in place."
                    .to_owned(),
            );
        }
        TableAt::Position | TableAt::Root => {}
    }
    (parameters, tags)
}

/// A bounded table shares its parent's reader, but the schema determines
/// the width of its own slots, including in a table nested in another item.
const fn bounded_field_reader(offset_type: OffsetType) -> &'static str {
    match offset_type {
        OffsetType::Uint8 => "fieldOffset8",
        OffsetType::Uint16 => "fieldOffset16",
        OffsetType::Uint32 => "fieldOffset32",
    }
}

/// The count and ends use the vector's offset type, independently of
/// the fields in each item. Only a shared item can need a run-time choice.
const fn bounded_item_reader(offset_type: Option<OffsetType>) -> &'static str {
    match offset_type {
        Some(OffsetType::Uint8) => "getVectorItemBounds8",
        Some(OffsetType::Uint16) => "getVectorItemBounds16",
        Some(OffsetType::Uint32) => "getVectorItemBounds32",
        None => "getVectorItemBounds",
    }
}

/// The functions of `verb` for each of the `stored` scalars once, such as
/// `readUint32`, in the order that the runtime exports them
fn scalar_functions(verb: &str, stored: &[Scalar]) -> Vec<String> {
    let mut scalars: Vec<Scalar> = Scalar::ALL
        .into_iter()
        .filter(|scalar| stored.contains(scalar))
        .collect();
    // `float32` before `float64`, `int8` before `int16`, and so on
    scalars.sort_by_key(|scalar| {
        let name = scalar.name();
        let digits = name
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(name.len());
        (&name[..digits], scalar.size())
    });

    scalars
        .into_iter()
        .map(|scalar| format!("{verb}{}", scalar_method(scalar)))
        .collect()
}

/// The value of an offset or a length that generated code writes as bytes
enum Slot<'a> {
    /// An offset that the generator works out
    Constant(usize),
    /// A local that holds a length
    Local(&'a str),
}

/// Writes `value`, an offset or a length of `width` bytes, little-endian at
/// `slot` from `base`, or from the start, in `bytes`, a byte at a time. The
/// runtime's write functions convert a value through a `DataView` and check
/// its range, which made writing a record of 60 bytes take 0.120 µs rather
/// than 0.100 µs in Node 27. The slots lie within the bytes, which the table's
/// writes of its fields check.
///
/// New bytes, `Output::New`, are zero, so a constant's zero bytes are left
/// out of them: a record's offsets of 4 bytes were 12 of its 20 stores, and
/// 96 of the 317 bytes of bytecode of its `serialize()`, which V8 counts
/// against the bytecode that it inlines into the function that calls it.
fn slot_stores(
    writer: &mut CodeWriter,
    bytes: &str,
    base: Option<&str>,
    slot: usize,
    width: usize,
    value: &Slot,
    output: Output,
) {
    for byte in 0..width {
        let position = match base {
            Some(base) => struct_position(base, slot + byte).flat(),
            None => (slot + byte).to_string(),
        };
        let stored = match value {
            Slot::Constant(constant) => {
                let stored = (constant >> (8 * byte)) & 0xff;
                if stored == 0 && output.is_new() {
                    continue;
                }
                stored.to_string()
            }
            Slot::Local(local) if byte == 0 => (*local).to_owned(),
            Slot::Local(local) => format!("{local} >>> {}", 8 * byte),
        };
        writer.line(format!("{bytes}[{position}] = {stored};"));
    }
}

/// `Float32` in `setFloat32()` of a `DataView`, `BigInt64` for an `int64`,
/// and `Uint8` for a bool
fn data_view_method(scalar: Scalar) -> String {
    match scalar.stored() {
        Scalar::Int64 => "BigInt64".to_owned(),
        Scalar::Uint64 => "BigUint64".to_owned(),
        stored => scalar_method(stored),
    }
}

/// `Float32` in `getFloat32()`, and `Uint8` for a bool, which a uint8 stores
fn scalar_method(scalar: Scalar) -> String {
    let name = scalar.stored().name();
    name[..1].to_ascii_uppercase() + &name[1..]
}

/// The value that a setter of a scalar takes: a bool's 1 or 0
fn stored_value(scalar: Scalar, value: &str) -> Expr {
    match scalar {
        Scalar::Bool => text(format!("{value} ? 1 : 0")),
        _ => text(value),
    }
}

/// Returns the bool that `read` reads from its byte, true when it isn't 0, in
/// parentheses when it doesn't fit on a line, as oxfmt breaks a comparison
fn return_bool(writer: &mut CodeWriter, read: &Expr) {
    let line = format!("return {} !== 0;", read.flat());
    if writer.fits(&STYLE, &line) {
        writer.line(line);
    } else {
        writer.open("return (");
        writer.statement(&STYLE, "", read, " !== 0");
        writer.close(");");
    }
}

/// Returns an object of each field's value that `reads` reads, a bool's
/// compared with 0, broken over a line for each, as oxfmt keeps an object
/// that's broken after its brace
fn return_object(writer: &mut CodeWriter, reads: &[Read]) {
    write_object(writer, "return ", reads);
}

/// Writes `target` and an object of each field's value that `reads` reads, as
/// [`return_object`] returns it
fn write_object(writer: &mut CodeWriter, target: &str, reads: &[Read]) {
    writer.open(format!("{target}{{"));
    for (index, read) in reads.iter().enumerate() {
        let comma = if index + 1 < reads.len() { "," } else { "" };
        let key = format!("{}: ", identifier(&read.field.name));
        if read.field.field_type == FieldType::Scalar(Scalar::Bool) {
            assign_bool(writer, &key, &read.expression, comma);
        } else {
            let suffix = format!("{}{comma}", read.suffix);
            writer.statement(&STYLE, &key, &read.expression, &suffix);
        }
    }
    writer.close("};");
}

/// Assigns the bool that `read` reads from its byte to `target`, broken after
/// the `=` or `:` when it doesn't fit on a line, as oxfmt breaks a comparison,
/// and ends it with `suffix`
fn assign_bool(writer: &mut CodeWriter, target: &str, read: &Expr, suffix: &str) {
    let line = format!("{target}{} !== 0{suffix}", read.flat());
    if writer.fits(&STYLE, &line) {
        writer.line(line);
    } else {
        writer.line(target.trim_end());
        writer.indent();
        writer.statement(&STYLE, "", read, &format!(" !== 0{suffix}"));
        writer.dedent();
    }
}

/// The documentation of a field's getter: the schema's, what an array of
/// bools' bytes hold, and the `default` that a scalar that may be missing
/// returns when the table doesn't hold it
fn getter_docs(field: &Field, default: Option<&str>) -> Vec<String> {
    let mut docs = schema_docs(&field.docs);
    if field.field_type == FieldType::Array(Scalar::Bool) {
        if !docs.is_empty() {
            docs.push(String::new());
        }
        docs.push("A byte for each bool, which is true where it isn't 0".to_owned());
    }
    if let Some(default) = default {
        let presence = identifier(&format!("has_{}", field.name));
        docs.push(format!(
            "`{default}` when the table doesn't hold it, as `{presence}()` tells"
        ));
    }
    docs
}

/// The type of a scalar field or of an array's elements: the field's enum,
/// which is an alias of its integer type, or the scalar's type
fn element_type<'a>(field: &Field, scalar: Scalar, schema: &'a Schema) -> &'a str {
    match field.enumeration {
        Some(index) => &schema.enumeration(index).name,
        None => scalar_type(scalar),
    }
}

const fn scalar_type(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Bool => "boolean",
        Scalar::Int64 | Scalar::Uint64 => "bigint",
        _ => "number",
    }
}

const fn typed_array(scalar: Scalar) -> &'static str {
    match scalar {
        Scalar::Int8 => "Int8Array",
        // A byte for each bool
        Scalar::Bool | Scalar::Uint8 => "Uint8Array",
        Scalar::Int16 => "Int16Array",
        Scalar::Uint16 => "Uint16Array",
        Scalar::Int32 => "Int32Array",
        Scalar::Uint32 => "Uint32Array",
        Scalar::Int64 => "BigInt64Array",
        Scalar::Uint64 => "BigUint64Array",
        Scalar::Float16 => "Float16Array",
        Scalar::Float32 => "Float32Array",
        Scalar::Float64 => "Float64Array",
    }
}

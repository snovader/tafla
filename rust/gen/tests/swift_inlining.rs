//! Which nested tables' `write(to:)` generated Swift forces inline into their
//! parent's: those that write at most 8 fields, with the fields of the tables
//! that they inline in turn, and don't hold themselves. The example schemas'
//! tables are all within the limit, so their golden code would stay the same
//! without it, and a schema of tables nested many levels deep would then
//! compile for minutes. Their `add(to:)` is forced inline too where their
//! parent sizes them for each item of a vector.

mod common;

use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

/// Swift also compiles and runs this schema. In Swift 6.3 and later a
/// public `@inline(always)` writer must be able to call the item writer
/// from outside its module.
#[test]
fn the_swift_tests_compile_the_generated_nested_vector_writer() {
    let path = "swift/Tests/inlining.tafla";
    let root = Path::new(REPOSITORY);
    let source = std::fs::read_to_string(root.join(path)).unwrap();
    let files = compile(path, &source, Target::Swift, &Options::default()).unwrap();

    assert_no_differences(&compare_tree(&root.join("swift/Tests/inlining"), &files));
}

/// What `always_inline()` writes before a method that's forced inline
const FORCED_INLINE: &str = "\
    #if compiler(>=6.3)
        @inline(always)
    #else
        @inline(__always)
    #endif
";

const METHODS: [&str; 2] = [
    "    public func add(to sizer: inout TableSizer) {\n",
    "    public func write(to writer: inout TableWriter) {\n",
];

fn generate(schema: &str) -> String {
    let files = compile("inlining.tafla", schema, Target::Swift, &Options::default()).unwrap();

    files.into_iter().map(|file| file.contents).collect()
}

/// A table of `scalars` fields of a byte each, and then a field of each of
/// the types in `nested`
fn table(name: &str, scalars: usize, nested: &[&str]) -> String {
    let scalars = (0..scalars).map(|index| format!("    scalar{index}: uint8;\n"));
    let nested = nested
        .iter()
        .enumerate()
        .map(|(index, field_type)| format!("    nested{index}: {field_type};\n"));
    let fields: String = scalars.chain(nested).collect();

    format!("table {name} {{\n{fields}}}\n")
}

/// Whether the code forces `table`'s `add(to:)` and `write(to:)` inline
fn forces_inline(code: &str, table: &str) -> [bool; 2] {
    let declaration = format!("public struct {table}Fields: Hashable, Sendable {{\n");
    let start = code
        .find(&declaration)
        .unwrap_or_else(|| panic!("no `{table}Fields` in:\n{code}"));
    let fields = &code[start..];

    METHODS.map(|method| {
        let at = fields
            .find(method)
            .unwrap_or_else(|| panic!("`{table}Fields` lacks `{}`", method.trim()));
        fields[..at].ends_with(FORCED_INLINE)
    })
}

/// Asserts that the code of `schema` forces the `write(to:)` of the tables
/// `forced` inline and not that of the tables `called`, and the `add(to:)` of
/// those of `forced` that are in `sized_per_item` but no other
fn assert_forced(schema: &str, forced: &[&str], called: &[&str], sized_per_item: &[&str]) {
    let code = generate(schema);

    for table in forced {
        let [add, write] = forces_inline(&code, table);
        assert!(write, "`{table}`'s write(to:) isn't forced inline:\n{code}");
        assert_eq!(
            add,
            sized_per_item.contains(table),
            "`{table}`'s add(to:) is forced inline: {add}\n{code}"
        );
    }
    for table in called {
        assert_eq!(
            forces_inline(&code, table),
            [false, false],
            "`{table}` is forced inline:\n{code}"
        );
    }
}

#[test]
fn forces_a_table_of_8_fields_inline_and_leaves_one_of_9_to_the_optimizer() {
    let schema = [
        "message Root {\n    eight: Eight;\n    nine: Nine;\n}\n".to_owned(),
        table("Eight", 8, &[]),
        table("Nine", 9, &[]),
    ]
    .concat();

    assert_forced(&schema, &["Eight"], &["Nine"], &[]);
}

/// A nested table that's inlined counts as its fields and the field that
/// holds it, whether that's a table or a vector of variable-size tables
#[test]
fn counts_the_fields_of_the_tables_inlined_into_a_table() {
    let schema = [
        "message Root {\n    within: Within;\n    vector: WithinVector;\n    past: Past;\n    vector_past: PastVector;\n}\n"
            .to_owned(),
        table("Four", 4, &[]),
        table("Variable", 3, &["string"]),
        table("Within", 3, &["Four"]),
        table("WithinVector", 3, &["[Variable]"]),
        table("Past", 4, &["Four"]),
        table("PastVector", 4, &["[Variable]"]),
    ]
    .concat();

    assert_forced(
        &schema,
        &["Four", "Variable", "Within", "WithinVector"],
        &["Past", "PastVector"],
        &["Variable"],
    );
}

/// A fixed-size vector calls a separate item writer. Its fields count
/// only where the same table is written as a single nested table.
#[test]
fn counts_a_vector_of_fixed_tables_as_one_field() {
    let schema = [
        "message Root { groups: [Group]; one: Single; }\n".to_owned(),
        table("Group", 7, &["[Entry]"]),
        table("Single", 7, &["Entry"]),
        table("Entry", 1, &[]),
    ]
    .concat();

    assert_forced(&schema, &["Group", "Entry"], &["Single"], &["Group"]);
}

/// A table past the limit is called, so its parent counts it as one field
#[test]
fn counts_a_table_that_is_called_as_one_field() {
    let schema = [
        "message Root {\n    holder: Holder;\n}\n".to_owned(),
        table("Nine", 9, &[]),
        table("Holder", 7, &["Nine"]),
    ]
    .concat();

    assert_forced(&schema, &["Holder"], &["Nine"], &[]);
}

/// A variable-size item and the tables it contains are sized for each item,
/// even if they're also used outside a vector. The vector of fixed-size
/// tables within the item is sized in one call.
#[test]
fn forces_sizing_inline_only_for_tables_sized_for_each_item() {
    let schema = [
        "message Root {\n    once: Once;\n    items: [Item];\n    item: Item;\n}\n".to_owned(),
        table("Once", 2, &[]),
        table("Item", 1, &["Pair", "[Fixed]"]),
        table("Pair", 2, &[]),
        table("Fixed", 1, &[]),
    ]
    .concat();

    assert_forced(
        &schema,
        &["Once", "Item", "Pair", "Fixed"],
        &[],
        &["Item", "Pair"],
    );
}

/// Forced inline, the methods of tables that hold themselves would inline
/// without end, which `@inline(always)` fails to compile
#[test]
fn leaves_tables_that_hold_themselves_to_the_optimizer() {
    let schema = [
        "message Root {\n    tree: Tree;\n    looped: Looped;\n}\n".to_owned(),
        table("Tree", 1, &["[Tree]"]),
        table("Looped", 1, &["[Chained]", "Leaf"]),
        table("Chained", 1, &["Looped"]),
        table("Leaf", 1, &[]),
    ]
    .concat();

    // Leaf is sized for each item of Looped's vector of Chained, which holds
    // a Looped in turn
    assert_forced(
        &schema,
        &["Leaf"],
        &["Tree", "Looped", "Chained"],
        &["Leaf"],
    );
}

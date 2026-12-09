//! The fast path of the generated Go's `Fields()` reads a nested table, or a
//! vector's item, inline while it reads at most 16 fields, its own and those
//! of the tables that it reads inline, and through the table's own `Fields()`
//! past that. The example schemas' tables stay within 16 fields, so these
//! cover the others.

use std::fmt::Write as _;

use tafla_gen::{Options, Target, compile};

/// A schema whose message holds a table of 16 fields and one of 17, each
/// nested, as a vector's items, and within a nested table of 2 fields
fn schema() -> String {
    let mut source = "\
message Root {
    within: Within;
    over: Over;
    withins: [Within];
    overs: [Over];
    holder: Holder;
}

/// 2 fields of its own, and those of the table of 17 that it doesn't read
/// inline
table Holder {
    id: uint8;
    over: Over;
}
"
    .to_owned();

    for (name, fields) in [("Within", 16), ("Over", 17)] {
        writeln!(source, "table {name} {{").unwrap();
        for field in 0..fields {
            writeln!(source, "    f{field}: uint32;").unwrap();
        }
        source.push_str("}\n");
    }

    source
}

/// The body of the generated `Fields()` of `table`, without the
/// `checkedFields()` that follows it
fn fields_body<'a>(go: &'a str, table: &str) -> &'a str {
    let declaration = format!("func (t {table}) Fields() ({table}Fields, error) {{\n");
    let start = go.find(&declaration).expect("Fields() is declared") + declaration.len();
    let end = start + go[start..].find("\n}\n").expect("Fields() ends");

    &go[start..end]
}

#[test]
fn go_reads_a_table_of_more_than_16_fields_through_its_own_fields() {
    let target = Target::from_name("go").unwrap();
    let files = compile("fields.tafla", &schema(), target, &Options::default()).unwrap();
    let go: String = files.into_iter().map(|file| file.contents).collect();
    let root = fields_body(&go, "Root");

    // 16 fields are read inline, nested and as each item, with no reader of
    // their table
    assert!(
        root.contains("fields.Within.F15 = binary.LittleEndian.Uint32("),
        "{root}"
    );
    assert!(
        root.contains("fields.Withins = make([]WithinFields, "),
        "{root}"
    );
    assert!(
        root.contains(".F15 = binary.LittleEndian.Uint32(table"),
        "{root}"
    );
    assert!(!root.contains("Within{"), "{root}");

    // 17 are read by their table's Fields(): at the field's position, from an
    // item's bytes, and at its position in the message where the table that
    // holds it is read inline
    assert!(
        root.contains("fields.Over, err = (Over{bytes: t.bytes, position: position}).Fields()"),
        "{root}"
    );
    assert!(root.contains("fields.Overs[index"), "{root}");
    assert!(root.contains("], err = (Over{bytes: table"), "{root}");
    assert!(root.contains("fields.Holder.Id = table"), "{root}");
    assert!(
        root.contains("fields.Holder.Over, err = (Over{bytes: t.bytes, position: base"),
        "{root}"
    );

    // Each read that fails leaves the error to checkedFields()
    assert!(!root.contains("return RootFields{}, err"), "{root}");
    assert!(go.contains("func (t Root) checkedFields() (RootFields, error) {\n"));
}

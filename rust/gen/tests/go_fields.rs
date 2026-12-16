//! The fast path of the generated Go's `ReadFields()` reads a nested table,
//! or a vector's item, inline while it reads at most 16 fields, its own and
//! those of the tables that it reads inline, and through the table's own
//! `ReadFields()` past that. The example schemas' tables stay within 16
//! fields, so these cover the others.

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

/// The body of the generated function of `table` that `declaration`, its
/// signature after the receiver, declares
fn body<'a>(go: &'a str, table: &str, declaration: &str) -> &'a str {
    let declaration = format!("func (t {table}) {declaration} {{\n");
    let start = go.find(&declaration).expect("the function is declared") + declaration.len();
    let end = start + go[start..].find("\n}\n").expect("the function ends");

    &go[start..end]
}

#[test]
fn go_reads_a_table_of_more_than_16_fields_through_its_own_read_fields() {
    let target = Target::from_name("go").unwrap();
    let files = compile("fields.tafla", &schema(), target, &Options::default()).unwrap();
    let go: String = files.into_iter().map(|file| file.contents).collect();
    let root = body(&go, "Root", "ReadFields(fields *RootFields) error");

    // 16 fields are read inline, nested, into the members of the struct of
    // fields, and of each item, with no reader of their table
    assert!(
        root.contains("fields.Within.F0 = binary.LittleEndian.Uint32(table1[position:])"),
        "{root}"
    );
    assert!(
        root.contains("fields.Within.F15 = binary.LittleEndian.Uint32(table1[position:])"),
        "{root}"
    );
    assert!(
        root.contains("fields.Withins = make([]WithinFields, "),
        "{root}"
    );
    assert!(
        root.contains("item1.F15 = binary.LittleEndian.Uint32(table"),
        "{root}"
    );
    assert!(!root.contains("Within{"), "{root}");

    // 17 are read by their table's ReadFields(), into their member: at the
    // field's position, from an item's bytes, and at its position in the
    // message where the table that holds it is read inline
    assert!(
        root.contains(
            "if err = (Over{bytes: t.bytes, position: position}).ReadFields(&fields.Over); err != nil {"
        ),
        "{root}"
    );
    assert!(
        root.contains(
            "if err = (Over{bytes: table3}).ReadFields(&fields.Overs[index2]); err != nil {"
        ),
        "{root}"
    );
    assert!(
        root.contains("fields.Holder.Id = table4[position]"),
        "{root}"
    );
    assert!(
        root.contains(
            "if err = (Over{bytes: t.bytes, position: base4 + position}).ReadFields(&fields.Holder.Over); err != nil {"
        ),
        "{root}"
    );
    assert!(!root.contains("Fields()"), "{root}");

    // Each read that fails leaves the error to checkedReadFields(), which
    // reads through checkedFields()
    assert!(!root.contains("return err"), "{root}");
    assert!(
        root.contains("return t.checkedReadFields(fields)"),
        "{root}"
    );
    assert!(go.contains("func (t Root) checkedFields() (RootFields, error) {\n"));
}

/// `Fields()` of a table that `ReadFields()` reads on a fast path reads through
/// it, so that the fast path is generated once
#[test]
fn go_reads_fields_through_read_fields() {
    let target = Target::from_name("go").unwrap();
    let files = compile("fields.tafla", &schema(), target, &Options::default()).unwrap();
    let go: String = files.into_iter().map(|file| file.contents).collect();

    for table in ["Root", "Holder", "Within", "Over"] {
        let fields = body(&go, table, &format!("Fields() ({table}Fields, error)"));
        assert_eq!(
            fields,
            format!(
                "\tvar fields {table}Fields\n\terr := t.ReadFields(&fields)\n\treturn fields, err"
            ),
        );
    }
}

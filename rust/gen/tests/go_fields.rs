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

    // 16 fields are read inline, nested, into locals that it returns, and as
    // each item, with no reader of their table
    assert!(
        root.contains("value16 := binary.LittleEndian.Uint32(table1[position:])"),
        "{root}"
    );
    assert!(
        root.contains("\tWithin: WithinFields{\n\t\t\tF0:  value1,\n"),
        "{root}"
    );
    assert!(root.contains("\t\t\tF15: value16,\n\t\t},\n"), "{root}");
    assert!(root.contains("value18 = make([]WithinFields, "), "{root}");
    assert!(
        root.contains("item1.F15 = binary.LittleEndian.Uint32(table"),
        "{root}"
    );
    assert!(!root.contains("Within{"), "{root}");

    // 17 are read by their table's Fields(): at the field's position, from an
    // item's bytes, and at its position in the message where the table that
    // holds it is read inline
    assert!(
        root.contains("value17, err = (Over{bytes: t.bytes, position: position}).Fields()"),
        "{root}"
    );
    assert!(
        root.contains("value19[index2], err = (Over{bytes: table3}).Fields()"),
        "{root}"
    );
    assert!(root.contains("value20 := table4[position]"), "{root}");
    assert!(
        root.contains("value21, err = (Over{bytes: t.bytes, position: base4 + position}).Fields()"),
        "{root}"
    );
    assert!(
        root.contains(
            "\t\tOver:    value17,\n\t\tWithins: value18,\n\t\tOvers:   value19,\n\t\tHolder: HolderFields{\n\t\t\tId:   value20,\n\t\t\tOver: value21,\n"
        ),
        "{root}"
    );
    assert!(!root.contains("fields."), "{root}");

    // Each read that fails leaves the error to checkedFields()
    assert!(!root.contains("return RootFields{}, err"), "{root}");
    assert!(go.contains("func (t Root) checkedFields() (RootFields, error) {\n"));
}

/// gofmt starts a new run of aligned values at a key longer than 40 bytes
/// that is much longer than those before it, and at a much shorter key after
/// it, and aligns keys of a similar length, whatever their length
#[test]
fn go_aligns_the_returned_fields_as_gofmt_does_around_a_long_name() {
    let source = "\
message Wide {
    a: uint8;
    a_field_with_a_name_that_is_much_longer_than_forty_bytes: uint32;
    another_field_with_a_name_longer_than_forty_bytes: uint32;
    b: uint8;
    count: uint8;
}
";
    let target = Target::from_name("go").unwrap();
    let files = compile("wide.tafla", source, target, &Options::default()).unwrap();
    let go: String = files.into_iter().map(|file| file.contents).collect();
    let wide = fields_body(&go, "Wide");

    let literal = "\
\treturn WideFields{
\t\tA: value1,
\t\tAFieldWithANameThatIsMuchLongerThanFortyBytes: value2,
\t\tAnotherFieldWithANameLongerThanFortyBytes:     value3,
\t\tB:     value4,
\t\tCount: value5,
\t}, nil";
    assert!(wide.ends_with(literal), "{wide}");
}

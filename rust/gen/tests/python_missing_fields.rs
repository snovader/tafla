//! A Python message or table that may lack a field, optional or added
//! `since` a version, or that holds a table that may, in place or as a
//! vector's item, at any depth, has none of the methods that read its fields
//! at once: `field_values()`, `fields()`, `read_values()` and
//! `serialize_values()`, its `FieldValues` alias, and its vector's readers of
//! every item. These cover chains, diamonds and cycles of tables, declared in
//! either order, beside tables that hold no such field.

#![cfg(feature = "python")]

use std::fmt::Write as _;

use tafla_gen::{Options, Target, compile};

/// What a table that may be missing a field is given, at the chain's end
#[derive(Clone, Copy)]
enum Missing {
    None,
    Optional,
    Since,
}

/// A message holding `T0` and a `Sibling`, where each `Ti` holds a vector of
/// the next, and the last holds a vector of `T0`, closing a cycle, or a
/// scalar. The last may lack a field. `Lone` is held by nothing, and the
/// blocks are declared in reverse when `reversed`.
fn chain(length: usize, cycle: bool, missing: Missing, reversed: bool) -> String {
    let mut blocks = vec![
        "message Root {\n    head: T0;\n    other: Sibling;\n}\n".to_owned(),
        "table Sibling {\n    a: uint32;\n    leaves: [Leaf];\n}\n".to_owned(),
        "table Leaf {\n    c: uint16;\n}\n".to_owned(),
        "table Lone {\n    v: uint64;\n    leaves: [Leaf];\n}\n".to_owned(),
    ];
    for index in 0..length {
        let last = index == length - 1;
        let mut block = format!("table T{index} {{\n");
        if !last {
            writeln!(block, "    next: [T{}];", index + 1).unwrap();
        } else if cycle {
            block.push_str("    next: [T0];\n");
        }
        match missing {
            Missing::Optional if last => block.push_str("    x: uint32?;\n"),
            Missing::Since if last => block.push_str("    x: uint32;\n    y: uint16 (since: 2);\n"),
            _ => block.push_str("    x: uint32;\n"),
        }
        block.push_str("}\n");
        blocks.push(block);
    }

    if reversed {
        blocks.reverse();
    }
    blocks.join("\n")
}

/// `Root` holds `A` and `B`, which both hold `C`, in place and as a
/// vector's item, `F` and `G` hold each other's vectors and `F` its own,
/// and `D`, `E` and the message `Other` hold no table that may lack a field.
/// `Flat` is a message that `serialize_values()` writes unless its item may
/// lack one.
fn diamond(missing: bool, reversed: bool) -> String {
    let optional = if missing { "?" } else { "" };
    let mut blocks = vec![
        "message Root {\n    a: A;\n    b: B;\n    d: D;\n    f: F;\n}\n".to_owned(),
        "table A {\n    cs: [C];\n    x: uint8;\n}\n".to_owned(),
        "table B {\n    c: C;\n    cs: [C];\n}\n".to_owned(),
        format!("table C {{\n    v: uint32{optional};\n    s: string;\n}}\n"),
        "table D {\n    es: [E];\n    n: uint32;\n}\n".to_owned(),
        "table E {\n    k: uint16;\n}\n".to_owned(),
        "table F {\n    fs: [F];\n    gs: [G];\n}\n".to_owned(),
        format!("table G {{\n    fs: [F];\n    h: uint8{optional};\n}}\n"),
        "message Other {\n    e: E;\n    es: [E];\n}\n".to_owned(),
        "message Flat {\n    n: uint32;\n    items: [Item];\n}\n".to_owned(),
        format!("table Item {{\n    k: uint16{optional};\n}}\n"),
    ];

    if reversed {
        blocks.reverse();
    }
    blocks.join("\n")
}

fn python(schema: &str) -> String {
    let target = Target::from_name("python").unwrap();
    let files = compile("missing.tafla", schema, target, &Options::default()).unwrap();
    files.into_iter().map(|file| file.contents).collect()
}

/// The lines of the class `name`, up to the next declaration
fn class_body<'a>(python: &'a str, name: &str) -> &'a str {
    let declaration = format!("\nclass {name}:\n");
    let start = python.find(&declaration).expect("the class is declared");
    let body = &python[start + declaration.len()..];
    let end = [body.find("\nclass "), body.find("\ntype ")]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(body.len());

    &body[..end]
}

fn has_method(python: &str, class: &str, method: &str) -> bool {
    class_body(python, class).contains(&format!("    def {method}("))
}

/// Asserts that `table` has `fields()`, which a table has only when it holds
/// no field that may be missing, and whose vectors, its own and those of the
/// tables nested in it, are all of tables of fixed size
fn assert_fields(python: &str, table: &str, expected: bool) {
    assert_eq!(
        has_method(python, table, "fields"),
        expected,
        "{table}.fields()"
    );
}

/// Asserts that `table` reads its fields at once, and its vector's view
/// every item's, exactly when it holds no field that may be missing
fn assert_reads_at_once(python: &str, table: &str, expected: bool) {
    let alias = format!("\ntype {table}FieldValues = ");
    assert_eq!(python.contains(&alias), expected, "{table}FieldValues");
    assert_eq!(
        has_method(python, table, "field_values"),
        expected,
        "{table}.field_values()"
    );

    if python.contains(&format!("\nclass {table}Vector:\n")) {
        let view = format!("{table}Vector");
        for method in ["field_values", "iter_field_values", "item_field_values"] {
            assert_eq!(
                has_method(python, &view, method),
                expected,
                "{view}.{method}()"
            );
        }
    }
}

#[test]
fn tables_on_a_chain_or_cycle_to_a_missing_field_read_through_getters() {
    for length in [1, 2, 5, 64] {
        for cycle in [false, true] {
            for missing in [Missing::None, Missing::Optional, Missing::Since] {
                for reversed in [false, true] {
                    let python = python(&chain(length, cycle, missing, reversed));
                    let at_once = matches!(missing, Missing::None);

                    for index in 0..length {
                        let table = format!("T{index}");
                        assert_reads_at_once(&python, &table, at_once);
                        // Only the last table of a chain is of fixed size, so
                        // only it and the table before it hold no other vector
                        let fields = at_once && !cycle && index + 2 >= length;
                        assert_fields(&python, &table, fields);
                    }
                    assert_reads_at_once(&python, "Root", at_once);
                    assert_fields(&python, "Root", at_once && !cycle && length <= 2);
                    assert_eq!(has_method(&python, "Root", "read_values"), at_once);
                    for unaffected in ["Sibling", "Leaf", "Lone"] {
                        assert_reads_at_once(&python, unaffected, true);
                        assert_fields(&python, unaffected, true);
                    }
                }
            }
        }
    }
}

#[test]
fn tables_that_share_a_table_with_a_missing_field_read_through_getters() {
    for reversed in [false, true] {
        for missing in [false, true] {
            let python = python(&diamond(missing, reversed));

            for table in ["Root", "A", "B", "C", "F", "G", "Flat", "Item"] {
                assert_reads_at_once(&python, table, !missing);
            }
            for message in ["Root", "Flat"] {
                assert_eq!(has_method(&python, message, "read_values"), !missing);
            }
            assert_eq!(has_method(&python, "Flat", "serialize_values"), !missing);
            for table in ["Flat", "Item"] {
                assert_fields(&python, table, !missing);
            }

            for unaffected in ["D", "E", "Other"] {
                assert_reads_at_once(&python, unaffected, true);
                assert_fields(&python, unaffected, true);
            }
            assert!(has_method(&python, "Other", "read_values"));
        }
    }
}

/// `T` holds a vector of itself, and `V` holds `T` only as a vector's item
#[test]
fn a_table_holding_its_own_vector_reads_through_getters_when_it_may_lack_a_field() {
    for missing in [false, true] {
        let optional = if missing { "?" } else { "" };
        let python = python(&format!(
            "message Root {{\n    t: T;\n    u: U;\n    v: V;\n}}\n\n\
             table T {{\n    ts: [T];\n    x: uint32{optional};\n}}\n\n\
             table U {{\n    y: uint32;\n}}\n\n\
             table V {{\n    ts: [T];\n}}\n"
        ));

        for table in ["Root", "T", "V"] {
            assert_reads_at_once(&python, table, !missing);
        }
        assert_reads_at_once(&python, "U", true);
        assert_fields(&python, "U", true);
    }
}

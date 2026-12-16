//! A TypeScript or JavaScript message's `serializeBorrowed()` lends it from
//! the table scratch that its caller gives it, which has room for 64 KiB,
//! but for a message of fixed fields alone that's longer, which it always
//! writes into new bytes, as `serialize()` does: its code then leaves the
//! scratch unused, and imports none of the scratch's functions.

use tafla_gen::{Options, Target, compile};

/// A struct of 4 structs of 120 float64s, 3,840 bytes, within the paths to
/// a struct's scalars and the parameters of a Java record, and a message of
/// 18 and a uint8, 69,121 bytes and its offsets
fn large() -> String {
    let scalars: Vec<String> = (0..120)
        .map(|index| format!("f{index}: float64;"))
        .collect();
    let rows: Vec<String> = (0..4).map(|index| format!("r{index}: Row;")).collect();
    let blocks: Vec<String> = (0..18).map(|index| format!("b{index}: Block;")).collect();

    format!(
        "struct Row {{\n{}\n}}\n\nstruct Block {{\n{}\n}}\n\n\
         message Large {{\n{}\nlast: uint8;\n}}\n",
        scalars.join("\n"),
        rows.join("\n"),
        blocks.join("\n")
    )
}

/// A message that's lent from the scratch
const SMALL: &str = "\
message Small {
    id: uint32;
}
";

fn generate(target: &str, schema: &str) -> String {
    let target = Target::from_name(target).unwrap();
    let files = compile("borrowed.tafla", schema, target, &Options::default())
        .unwrap_or_else(|errors| panic!("{errors:?}"));

    files.into_iter().map(|file| file.contents).collect()
}

#[test]
fn a_message_of_fixed_fields_longer_than_the_scratch_imports_none_of_its_functions() {
    let schema = large();
    for target in ["typescript", "javascript"] {
        let code = generate(target, &schema);

        assert!(
            code.contains("return Large.serialize(fields);"),
            "{target}:\n{code}"
        );
        assert!(
            code.contains("with every field into new bytes, as `serialize()`"),
            "{target}:\n{code}"
        );
        assert!(
            code.contains("_scratch: TableScratch")
                || code.contains("serializeBorrowed(_scratch, fields)"),
            "{target}:\n{code}"
        );
        assert!(!code.contains("takeTableScratch"), "{target}:\n{code}");
        assert!(!code.contains("lendTableScratch"), "{target}:\n{code}");
    }
}

#[test]
fn a_message_lent_beside_one_longer_than_the_scratch_imports_its_functions() {
    let schema = format!("{}\n{SMALL}", large());
    for target in ["typescript", "javascript"] {
        let code = generate(target, &schema);

        assert!(code.contains("lendTableScratch,"), "{target}:\n{code}");
        assert!(code.contains("takeTableScratch,"), "{target}:\n{code}");
        assert!(
            code.contains("const bytes = takeTableScratch(scratch, 8);"),
            "{target}:\n{code}"
        );
    }
}

/// A table of optional scalars alone, whose room the fields don't change
const OPTIONAL_SCALARS: &str = "\
table Child {
    a: uint32?;
    b: float64?;
}

message Parent {
    child: Child;
    label: string;
}
";

#[test]
fn a_table_whose_room_is_constant_names_its_parameter_unused() {
    for target in ["typescript", "javascript"] {
        let code = generate(target, OPTIONAL_SCALARS);

        // noUnusedParameters rejects a parameter named without `_` that
        // isn't read
        assert!(
            code.contains("static room(_fields: ChildFields): number {")
                || code.contains("static room(_fields) {"),
            "{target}:\n{code}"
        );
        assert!(
            code.contains("Child.room(fields.child)"),
            "{target}:\n{code}"
        );
    }
}

//! The code generated from the example schemas in `schemas/`, compiled
//! against `tafla` so that clippy and rustfmt check it.
//!
//! [`messages`] lists every message of the schemas in one table, and checks
//! each property of them once over it: a message is written as
//! `TableBuilder` writes the same fields, reads them back wherever its bytes
//! lie, through its views by index and in order, reads corrupted and
//! arbitrary bytes as values or decode errors, and a versioned message reads
//! the versions that it reads and rejects every other. [`structs`] does the
//! same for every struct. Each schema's module holds its entries in the
//! tables, how they're drawn, written, described and read, and the tests of
//! what holds for one message, struct or enum alone.

#[path = "../common/mod.rs"]
mod common;
#[path = "../tables/mod.rs"]
mod tables;

mod messages;
mod structs;

mod all_types;
mod fixed_fields;
mod layouts;
mod presence;
mod shapes;

use std::collections::BTreeSet;

use common::example_schemas;

/// The schema and name of each message and each struct that the schemas in
/// `schemas/` declare. The schemas, rather than the generated code, tell a
/// message from a table nested in one, which the generated Rust writes alike
/// but for the visibility of its reader's constructor.
struct Declared {
    messages: BTreeSet<(String, String)>,
    structs: BTreeSet<(String, String)>,
}

impl Declared {
    fn from_example_schemas() -> Self {
        let mut declared = Declared {
            messages: BTreeSet::new(),
            structs: BTreeSet::new(),
        };

        for schema in example_schemas() {
            let parsed = tafla_gen::parse(&schema.source)
                .unwrap_or_else(|errors| panic!("{}: {errors:?}", schema.file_name));

            for definition in parsed.definitions {
                let names = if definition.layout().is_some() {
                    &mut declared.messages
                } else if definition.is_struct() {
                    &mut declared.structs
                } else {
                    continue;
                };
                names.insert((schema.name.clone(), definition.name));
            }
        }

        declared
    }
}

/// Checks that `listed` holds every one of the schemas' `kind` in
/// `declared`, and nothing else, naming those missing and those extra
fn check_listed(kind: &str, declared: &BTreeSet<(String, String)>, listed: &[(&str, &str)]) {
    let listed: BTreeSet<(String, String)> = listed
        .iter()
        .map(|&(schema, name)| (schema.to_owned(), name.to_owned()))
        .collect();

    let missing: Vec<_> = declared.difference(&listed).collect();
    let extra: Vec<_> = listed.difference(declared).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "Each {kind} of a schema is listed: {missing:?} are missing, and {extra:?} aren't declared"
    );
}

/// A new message or struct of a schema, or a new schema, can't be left out
/// of the tables. `fixed_fields`' `Overflow`, which is always too long, has
/// tests of its own.
#[test]
fn the_tables_list_every_message_and_struct_of_the_schemas() {
    let overflow = ("fixed_fields", fixed_fields::OVERFLOW.name);

    let declared = Declared::from_example_schemas();

    let messages = [messages::MESSAGES, &[overflow]].concat();
    check_listed("message", &declared.messages, &messages);
    check_listed("struct", &declared.structs, structs::STRUCTS);
}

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
use std::fs;

const SCHEMAS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../schemas");

/// The schema and name of each message or struct that a schema in
/// `schemas/` declares with `keyword`. The schemas, rather than the generated
/// code, tell a message from a table nested in one, which the generated Rust
/// writes alike but for the visibility of its reader's constructor.
fn declared(keyword: &str) -> BTreeSet<(String, String)> {
    let mut declared = BTreeSet::new();

    for entry in fs::read_dir(SCHEMAS).unwrap() {
        let path = entry.unwrap().path();
        let schema = path.file_stem().unwrap().to_str().unwrap().to_owned();
        let source = fs::read_to_string(&path).unwrap();

        let names = source.lines().filter_map(|line| {
            let declaration = line.strip_prefix(keyword)?.strip_prefix(' ')?;
            declaration.split([' ', '(', '{']).next()
        });
        declared.extend(names.map(|name| (schema.clone(), name.to_owned())));
    }

    declared
}

/// Checks that `listed` holds every message or struct that the schemas
/// declare with `keyword`, and nothing else, naming those missing and those
/// extra
fn check_listed(keyword: &str, listed: &[(&str, &str)]) {
    let listed: BTreeSet<(String, String)> = listed
        .iter()
        .map(|&(schema, name)| (schema.to_owned(), name.to_owned()))
        .collect();
    let declared = declared(keyword);

    let missing: Vec<_> = declared.difference(&listed).collect();
    let extra: Vec<_> = listed.difference(&declared).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "Each {keyword} of a schema is listed: {missing:?} are missing, and {extra:?} aren't declared"
    );
}

/// A new message or struct of a schema, or a new schema, can't be left out
/// of the tables. `fixed_fields`' `Overflow`, which is always too long, has
/// tests of its own.
#[test]
fn the_tables_list_every_message_and_struct_of_the_schemas() {
    let overflow = ("fixed_fields", fixed_fields::OVERFLOW.name);

    check_listed("message", &[messages::MESSAGES, &[overflow]].concat());
    check_listed("struct", structs::STRUCTS);
}

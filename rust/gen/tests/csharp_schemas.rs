//! The C# generated from each of the C# tests' own schemas matches the file
//! that they compile and run, in a directory of the schema's name beside it:
//! `csharp/tests/names.tafla`, of names that would clash in C#, in a
//! namespace of keywords, and `csharp/tests/cursor.tafla`, of the vectors
//! of strings that a message's `StringCursor` encodes. `TAFLA_GEN_UPDATE=1`
//! rewrites them.

mod common;

use std::fs;
use std::path::Path;

use common::{REPOSITORY, assert_no_differences, compare_tree};
use tafla_gen::{Options, Target, compile};

/// Each schema's name, and the package of its namespace
const SCHEMAS: [(&str, &str); 2] = [("names", "Names.event.global"), ("cursor", "Cursor")];

#[test]
fn generated_code_of_the_csharp_tests_schemas_matches_their_files() {
    let Some(target) = Target::from_name("csharp") else {
        return; // A build without the C# target
    };
    let tests = Path::new(REPOSITORY).join("csharp/tests");

    for (name, package) in SCHEMAS {
        let file_name = format!("csharp/tests/{name}.tafla");
        let source = fs::read_to_string(tests.join(format!("{name}.tafla"))).unwrap();
        let options = Options {
            runtime: None,
            package: Some(package.parse().unwrap()),
        };
        let files = compile(&file_name, &source, target, &options)
            .unwrap_or_else(|_| panic!("{file_name} has errors"));

        assert_no_differences(&compare_tree(&tests.join(name), &files));
    }
}

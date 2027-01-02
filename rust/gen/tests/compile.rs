//! The library's `compile()`: where generated files go, what they import, and
//! targets by name.

use std::fmt::Write;

use tafla_gen::{GeneratedFile, JavaPackage, Options, Target, compile};

const SCHEMA: &str = "message Point { x: float64; pair: Pair; }\ntable Pair { a: uint8; }\n";

fn generate(file_name: &str, source: &str, target: &str, options: &Options) -> Vec<GeneratedFile> {
    let target = Target::from_name(target).unwrap();
    compile(file_name, source, target, options).unwrap()
}

fn paths(files: &[GeneratedFile]) -> Vec<&str> {
    files.iter().map(|file| file.path.as_str()).collect()
}

#[test]
fn imports_the_runtime_that_the_options_name() {
    for (target, runtime, import) in [
        ("typescript", "./tafla.ts", "} from './tafla.ts';\n"),
        ("javascript", "./tafla.js", "} from './tafla.js';\n"),
        (
            "python",
            "tables.tafla",
            // Too long for one line, with the name that `FixedFields` is
            // imported by
            "from tables.tafla import (\n",
        ),
        (
            "java",
            "org.example.tafla",
            "import org.example.tafla.TableReader;\n",
        ),
        ("rust", "crate::tafla", "use crate::tafla::{"),
        ("cpp", "vendor/tafla.hpp", "\n#include <vendor/tafla.hpp>\n"),
        ("swift", "VendoredTafla", "\nimport VendoredTafla\n"),
        (
            "csharp",
            "Vendor.Tafla",
            " _reader = new global::Vendor.Tafla.TableReader(bytes);\n",
        ),
    ] {
        let options = Options {
            runtime: Some(runtime.to_owned()),
            package: None,
        };

        for file in generate("point.tafla", SCHEMA, target, &options) {
            assert!(
                file.contents.contains(import),
                "{target}: {}",
                file.contents
            );
        }
    }
}

/// Items of `uint8` offsets in a table of `uint16` offsets, which hold a
/// string, so that they're sized, written and read through the runtime
const NESTED_OFFSET_TYPES: &str = "message Catalog (offset_type: uint16) { items: [Item]; first: Item; }\n\
    table Item (offset_type: uint8) { name: string; }\n";

/// TypeScript and JavaScript import what only tables of another offset type
/// than their parent's call from the runtime's entry for generated code,
/// and another runtime's from its one module, among its other functions
#[test]
fn typescript_imports_the_functions_of_nested_offset_types_from_the_generated_entry() {
    let entry = "import {\n    endTableWithOffsetType,\n    finishTable,\n    forwardWriter,\n    getTableReader,\n    \
        getVectorItemReader,\n    newTableReader,\n    newTableSizer,\n    schemaLayout\n\
        } from 'tafla/generated';\n";

    for target in ["typescript", "javascript"] {
        let [file] = &generate(
            "list.tafla",
            NESTED_OFFSET_TYPES,
            target,
            &Options::default(),
        )[..] else {
            panic!("{target} generates one module");
        };
        assert!(file.contents.contains(entry), "{target}: {}", file.contents);
        assert!(
            file.contents.contains("startTable(1, 'uint8');\n")
                && file
                    .contents
                    .contains("endTableWithOffsetType(writer, parent);\n"),
            "{target}: {}",
            file.contents
        );

        let options = Options {
            runtime: Some("./tafla.js".to_owned()),
            package: None,
        };
        let [file] = &generate("list.tafla", NESTED_OFFSET_TYPES, target, &options)[..] else {
            panic!("{target} generates one module");
        };
        let names = ["    endTableWithOffsetType,\n", "    getTableReader,\n"];
        let positions = names.map(|name| file.contents.find(name));
        assert!(
            !file.contents.contains("tafla/generated")
                && positions[0].is_some()
                && positions[0] < positions[1],
            "{target}: {}",
            file.contents
        );

        // A schema that declares no offset type calls none of them
        let [file] = &generate("point.tafla", SCHEMA, target, &Options::default())[..] else {
            panic!("{target} generates one module");
        };
        assert!(
            file.contents.contains("newTableBytes")
                && !file.contents.contains("OffsetType")
                && !file.contents.contains("getTableReader")
                && !file.contents.contains("getVectorItemReader"),
            "{target}: {}",
            file.contents
        );
    }
}

#[test]
fn typescript_imports_add_table_only_for_alignments_greater_than_one() {
    for (element, padded) in [("uint8", false), ("uint16", true)] {
        let schema = format!(
            "message Record {{ detail: Detail; }}
             table Detail {{ column: Column?; }}
             table Column {{ values: [{element}]; }}"
        );

        for target in ["typescript", "javascript"] {
            let [file] = &generate("record.tafla", &schema, target, &Options::default())[..] else {
                panic!("{target} generates one module");
            };
            let code = &file.contents;
            assert_eq!(code.contains("    addTable,\n"), padded, "{target}: {code}");
            // Detail inherits the alignment of its optional child.
            assert_eq!(
                code.contains("addTable(sizer, DETAIL_ALIGNMENT);"),
                padded,
                "{target}: {code}"
            );
            assert!(
                code.contains("setTable(writer, 0, DETAIL_ALIGNMENT);"),
                "{target}: {code}"
            );
        }
    }
}

/// A vector whose items are padded for their arrays, of tables of their
/// parent's offset type, so that the reads need no nested layout
const ALIGNED_VECTOR: &str = "message Book { pages: [Page] (aligned); }\n\
    table Page { values: [float64]; id: uint8; }\n";

/// TypeScript and JavaScript import the writes of an aligned vector from
/// the runtime's entry for generated code, and another runtime's from its
/// one module, and a schema without such a vector imports neither
#[test]
fn typescript_imports_the_writes_of_aligned_vectors_from_the_generated_entry() {
    let entry = "import {\n    arrayRoom,\n    finishTable,\n    forwardWriter,\n    \
        newTableReader,\n    newTableSizer,\n    schemaLayout,\n    \
        setItemEndAligned,\n    setVectorAligned\n} from 'tafla/generated';\n";
    let unaligned = ALIGNED_VECTOR.replace(" (aligned)", "");

    for target in ["typescript", "javascript"] {
        let [file] = &generate("book.tafla", ALIGNED_VECTOR, target, &Options::default())[..]
        else {
            panic!("{target} generates one module");
        };
        assert!(file.contents.contains(entry), "{target}: {}", file.contents);
        assert!(
            file.contents.contains("addTable(sizer, PAGE_ALIGNMENT);\n")
                && file.contents.contains("setVectorAligned(")
                && file.contents.contains("setItemEndAligned("),
            "{target}: {}",
            file.contents
        );

        let options = Options {
            runtime: Some("./tafla.js".to_owned()),
            package: None,
        };
        let [file] = &generate("book.tafla", ALIGNED_VECTOR, target, &options)[..] else {
            panic!("{target} generates one module");
        };
        let names = ["    setItemEndAligned,\n", "    setVectorAligned,\n"];
        let positions = names.map(|name| file.contents.find(name));
        assert!(
            !file.contents.contains("tafla/generated")
                && positions[0].is_some()
                && positions[0] < positions[1],
            "{target}: {}",
            file.contents
        );

        let [file] = &generate("book.tafla", &unaligned, target, &Options::default())[..] else {
            panic!("{target} generates one module");
        };
        assert!(
            file.contents.contains("setVector(")
                && file.contents.contains("setItemEnd(")
                && !file.contents.contains("Aligned"),
            "{target}: {}",
            file.contents
        );
    }
}

/// A vector's view chooses how it reads an item as it runs only where the
/// item's table is also held by a table of its own offset type
#[test]
fn typescript_views_choose_an_items_bounds_only_for_parents_of_both_kinds() {
    let choice = "if (this._reader.offsetSize() === 1) {";
    let shared =
        format!("{NESTED_OFFSET_TYPES}message Brief (offset_type: uint8) {{ items: [Item]; }}\n");

    for target in ["typescript", "javascript"] {
        for (schema, chooses) in [(NESTED_OFFSET_TYPES, false), (shared.as_str(), true)] {
            for file in generate("list.tafla", schema, target, &Options::default()) {
                assert_eq!(
                    file.contents.contains(choice),
                    chooses,
                    "{target}: {}",
                    file.contents
                );
            }
        }
    }
}

/// A reader that accepts every version still documents `DecodeError` for a
/// short header, but only the runtime raises it. An unused import would
/// fail the consumer's lint or type checks.
#[test]
fn imports_decode_error_only_if_a_version_can_be_rejected() {
    for (first, last, imports_error) in [(0, 255, false), (0, 254, true), (255, 255, true)] {
        let schema = format!(
            "message Point (offset_type: uint8, version: {last}, since: {first}) {{ x: int16; }}"
        );
        for target in ["typescript", "javascript", "python"] {
            let files = generate("point.tafla", &schema, target, &Options::default());
            let (imports, _) = files[0].contents.split_once("class Point").unwrap();
            assert_eq!(
                imports.contains("DecodeError"),
                imports_error,
                "{target}: {schema}"
            );
        }
    }
}

/// An unused `JSDoc` import fails a consumer's `noUnusedLocals` check.
/// A private TypeScript field always names the reader. JavaScript infers
/// that field, but still names the reader in functions' signatures.
#[test]
fn imports_the_reader_type_only_where_the_module_names_it() {
    for (schema, js_needs_reader) in [
        ("message Point { x: float64; }", false),
        ("message Point (version: 0) { x: float64; }", true),
        (
            "message Point (sized, version: 2, since: 1) { x: float64; y: float64 (since: 2); }",
            false,
        ),
        (
            "message Points { items: [Point]; } struct Point { x: float64; }",
            true,
        ),
    ] {
        for (target, import, needed) in [
            ("typescript", "type TableReader", true),
            ("javascript", "@import { TableReader", js_needs_reader),
        ] {
            let [file] = &generate("point.tafla", schema, target, &Options::default())[..] else {
                panic!("{target} generates one module");
            };
            assert_eq!(file.contents.contains(import), needed, "{target}: {schema}");
        }
    }
}

/// Only tafla's runtime supplies private layouts and promises that their
/// initializers have no side effects. Keep custom runtimes' public calls.
#[test]
fn marks_a_layout_removable_only_with_taflas_runtime() {
    let schema = "message Point { x: float64; }\nmessage Line (sized) { y: float64; }\n";
    let removable = [
        "const POINT_LAYOUT = /* @__PURE__ */ schemaLayout();\n",
        "const LINE_LAYOUT = /* @__PURE__ */ schemaLayout({ sized: true });\n",
    ];
    let created = [
        "const POINT_LAYOUT = TableLayout.DEFAULT;\n",
        "const LINE_LAYOUT = TableLayout.create({ sized: true });\n",
    ];

    for (target, runtime, layouts) in [
        ("typescript", None, removable),
        ("javascript", None, removable),
        ("typescript", Some("tafla"), removable),
        ("typescript", Some("./tafla.ts"), created),
        ("javascript", Some("./tafla.js"), created),
    ] {
        let options = Options {
            runtime: runtime.map(str::to_owned),
            package: None,
        };

        for file in generate("point.tafla", schema, target, &options) {
            assert!(
                layouts.iter().all(|layout| file.contents.contains(layout)),
                "{target}, {runtime:?}: {}",
                file.contents
            );
        }
    }
}

#[test]
fn imports_taflas_runtimes_by_default() {
    for (target, import) in [
        ("typescript", "} from 'tafla';\n"),
        ("javascript", "} from 'tafla';\n"),
        (
            "python",
            "from tafla import FixedFields as _FixedFields, TableLayout, TableReader, TableWriter\n",
        ),
        ("java", "import io.github.snovader.tafla.TableReader;\n"),
        ("rust", "use tafla::{"),
        ("cpp", "\n#include <tafla/generated.hpp>\n"),
        ("swift", "\nimport Tafla\n"),
        (
            "csharp",
            " _reader = new global::Tafla.TableReader(bytes);\n",
        ),
    ] {
        for file in generate("point.tafla", SCHEMA, target, &Options::default()) {
            assert!(
                file.contents.contains(import),
                "{target}: {}",
                file.contents
            );
        }
    }
}

/// The lines of a C++ header that include the runtime, by default or as the
/// options name it: those of a header with a `/` or `.`, which the standard
/// headers that it includes have neither of
fn cpp_runtime_includes(source: &str, runtime: Option<&str>) -> Vec<String> {
    let options = Options {
        runtime: runtime.map(str::to_owned),
        package: None,
    };
    let files = generate("point.tafla", source, "cpp", &options);

    files[0]
        .contents
        .lines()
        .filter(|line| line.starts_with("#include <") && line.contains(['/', '.']))
        .map(str::to_owned)
        .collect()
}

#[test]
fn cpp_includes_the_runtime_without_its_builder_or_only_the_header_that_the_options_name() {
    for (runtime, include) in [
        (None, "#include <tafla/generated.hpp>"),
        (Some("tafla/tafla.hpp"), "#include <tafla/tafla.hpp>"),
        (Some("vendor/tables.h"), "#include <vendor/tables.h>"),
    ] {
        assert_eq!(
            cpp_runtime_includes(SCHEMA, runtime),
            [include],
            "{runtime:?}"
        );
    }
}

#[test]
fn cpp_of_a_schema_that_needs_no_runtime_includes_none_that_the_options_name() {
    for source in ["", "enum Level: uint8 { low = 0; }"] {
        for runtime in [None, Some("tafla/tafla.hpp"), Some("vendor/tables.h")] {
            assert!(
                cpp_runtime_includes(source, runtime).is_empty(),
                "{source:?} {runtime:?}"
            );
        }
    }
}

/// The Rust module's `use` statement of the runtime
fn rust_import(runtime: &str) -> String {
    let options = Options {
        runtime: Some(runtime.to_owned()),
        package: None,
    };
    let files = generate("point.tafla", SCHEMA, "rust", &options);
    let contents = &files[0].contents;

    let start = contents.find(&format!("use {runtime}::")).unwrap();
    let end = start + contents[start..].find(";\n").unwrap();
    contents[start..=end].to_owned()
}

#[test]
fn rust_imports_break_where_rustfmt_breaks_them() {
    // rustfmt keeps a `use` statement with a list on one line up to 98
    // columns, and breaks one of 99 into a line for each brace
    let width_without_runtime = rust_import("r").len() - 1;

    for (width, lines) in [(98, 1), (99, 3)] {
        let runtime = "r".repeat(width - width_without_runtime);
        let import = rust_import(&runtime);
        assert_eq!(import.lines().count(), lines, "{import}");
    }
}

#[test]
fn rust_imports_fill_lines_as_rustfmt_fills_them() {
    // Every name that the module imports. rustfmt fills a line to 99 columns,
    // a column less than its `max_width`, so `TableSizer`, which would end the
    // first line at column 100, starts the second
    let source = "\
struct Pair { a: uint8; }
table Nested { a: uint8; }
message Every (offset_type: uint8) { a: [uint16]; }
message Vectors { nested: Nested; items: [Nested]; }
";
    let files = generate("every.tafla", source, "rust", &Options::default());

    let expected = "use tafla::{
    Alignment, ArrayView, BuildError, DecodeError, OffsetType, TableLayout, TableReader,
    TableSizer, TableWriter, Vector,
};
";
    assert!(
        files[0].contents.contains(expected),
        "{}",
        files[0].contents
    );
}

#[test]
fn java_classes_are_in_the_generated_package_by_default() {
    let files = generate("point.tafla", SCHEMA, "java", &Options::default());

    assert_eq!(
        paths(&files),
        ["generated/Point.java", "generated/Pair.java"]
    );
    for file in &files {
        assert!(file.contents.contains("\npackage generated;\n"));
    }
}

#[test]
fn java_classes_are_in_the_package_that_the_options_name() {
    let options = Options {
        runtime: None,
        package: Some("org.example.tables".parse().unwrap()),
    };

    let files = generate("point.tafla", SCHEMA, "java", &options);

    assert_eq!(
        paths(&files),
        [
            "org/example/tables/Point.java",
            "org/example/tables/Pair.java"
        ]
    );
    for file in &files {
        assert!(file.contents.contains("\npackage org.example.tables;\n"));
    }
}

#[test]
fn other_targets_ignore_the_package() {
    let options = Options {
        runtime: None,
        package: Some("org.example.tables".parse().unwrap()),
    };

    for target in ["typescript", "javascript", "python", "rust"] {
        let with_package = generate("point.tafla", SCHEMA, target, &options);
        let without = generate("point.tafla", SCHEMA, target, &Options::default());
        assert_eq!(with_package, without, "{target}");
    }
}

#[test]
fn the_cpp_namespace_is_the_package_or_the_schemas_name() {
    let namespace = |file_name: &str, package: Option<&str>| {
        let options = Options {
            runtime: None,
            package: package.map(|package| package.parse().unwrap()),
        };
        let files = generate(file_name, SCHEMA, "cpp", &options);
        let contents = &files[0].contents;

        let start = contents.find("\nnamespace ").unwrap() + "\nnamespace ".len();
        let end = start + contents[start..].find(" {\n").unwrap();
        contents[start..end].to_owned()
    };

    assert_eq!(
        namespace("point.tafla", Some("org.example.tables")),
        "org::example::tables"
    );
    assert_eq!(
        namespace("point.tafla", Some("std.tafla.delete")),
        "std_::tafla_::delete_"
    );
    assert_eq!(
        namespace("point.tafla", Some("a._Upper.b__c.$d")),
        "a::schema_Upper::b_c::schema_d"
    );
    assert_eq!(
        namespace("point.tafla", Some("linux.EOF.min")),
        "linux_::EOF_::min_"
    );
    for (file_name, expected) in [
        ("schemas/point_cloud.v1.tafla", "point_cloud"),
        ("point-cloud.tafla", "point_cloud"),
        ("my--points.tafla", "my_points"),
        ("1st.tafla", "schema_1st"),
        ("_points.tafla", "schema_points"),
        ("tafla.tafla", "tafla_"),
        ("namespace.tafla", "namespace_"),
        ("errno.tafla", "errno_"),
        ("EOF.tafla", "EOF_"),
        ("unix.tafla", "unix_"),
        ("punktwolke_ä.tafla", "punktwolke_"),
    ] {
        assert_eq!(namespace(file_name, None), expected, "{file_name}");
    }
}

/// The macros of C's headers, such as `EOF` and `NULL`, are names of only
/// C++'s generated code, which renames the messages, tables, structs and
/// enums named after them, so every target generates code for a schema that
/// declares them
#[test]
fn declarations_named_after_c_macros_generate_for_every_target() {
    let source = "message NAN { eof: EOF; nulls: [NULL]; signal: SIGINT; }\n\
                  table EOF { x: uint8; }\n\
                  struct NULL { x: float64; }\n\
                  enum SIGINT: uint8 { a = 0; }\n";

    for name in Target::names() {
        let files = generate("macros.tafla", source, name, &Options::default());
        assert_ne!(files, Vec::new(), "{name}");
    }

    let header = &generate("macros.tafla", source, "cpp", &Options::default())[0].contents;
    for declaration in [
        "class NAN_ {",
        "class EOF_ {",
        "struct NULL_ {",
        "enum class SIGINT_ : std::uint8_t {",
    ] {
        assert!(header.contains(declaration), "{declaration}");
    }
}

#[test]
fn the_csharp_namespace_is_the_package_or_the_schemas_name() {
    let namespace = |file_name: &str, package: Option<&str>| {
        let options = Options {
            runtime: None,
            package: package.map(|package| package.parse().unwrap()),
        };
        let files = generate(file_name, SCHEMA, "csharp", &options);
        let contents = &files[0].contents;

        let start = contents.find("\nnamespace ").unwrap() + "\nnamespace ".len();
        let end = start + contents[start..].find(";\n").unwrap();
        contents[start..end].to_owned()
    };

    assert_eq!(
        namespace("point.tafla", Some("Org.Example.Tables")),
        "Org.Example.Tables"
    );
    // C#'s keywords and `global` as verbatim identifiers, and Java's `$`,
    // which C# names can't hold
    assert_eq!(
        namespace("point.tafla", Some("org.event.global.$d.a$b")),
        "org.@event.@global._d.a_b"
    );
    for (file_name, expected) in [
        ("schemas/point_cloud.v1.tafla", "PointCloud"),
        ("point-cloud.tafla", "PointCloud"),
        ("my--points.tafla", "MyPoints"),
        ("1st.tafla", "Schema1st"),
        ("_points.tafla", "Points"),
        ("class.tafla", "Class"),
        ("punktwolke_ä.tafla", "Punktwolke"),
    ] {
        assert_eq!(namespace(file_name, None), expected, "{file_name}");
    }
}

#[test]
fn a_java_package_is_identifiers_separated_by_dots() {
    for name in ["generated", "org.example.tables", "a1.$b._c", "org.Example"] {
        let package: JavaPackage = name.parse().unwrap();
        assert_eq!(package.as_str(), name);
    }
}

#[test]
fn a_java_package_names_no_other_directory_than_its_own() {
    for name in [
        "",
        ".generated",
        "generated.",
        "org..example",
        "/generated",
        "../generated",
        "org/example",
        r"org\example",
        "C:generated",
        "my-tables",
        "1st",
        "org.class.tables",
        "_",
        "éxample",
    ] {
        let error = name.parse::<JavaPackage>().unwrap_err();
        assert_eq!(
            error.to_string(),
            format!(
                "`{name}` isn't a Java package, which is identifiers in ASCII separated by \
                 dots, such as `com.example.shapes`"
            )
        );
    }
}

#[test]
fn files_are_named_after_the_schema_and_name_it() {
    let file_name = "schemas/v1/point_cloud.v1.tafla";

    for (target, path) in [
        ("typescript", "point-cloud.ts"),
        ("javascript", "point-cloud.js"),
        ("python", "point_cloud.py"),
        ("rust", "point_cloud.rs"),
        ("cpp", "point_cloud.hpp"),
        ("swift", "point_cloud.swift"),
        ("csharp", "PointCloud.cs"),
    ] {
        let files = generate(file_name, SCHEMA, target, &Options::default());

        assert_eq!(paths(&files), [path]);
        assert!(
            files[0].contents.contains(
                "Generated by tafla-gen from schemas/v1/point_cloud.v1.tafla. Do not edit."
            )
        );
    }
}

#[test]
fn typescript_and_javascript_modules_take_a_hyphen_for_each_underscore() {
    for (file_name, module) in [
        ("point_cloud.tafla", "point-cloud"),
        ("point-cloud.tafla", "point-cloud"),
        ("pointCloud.tafla", "pointCloud"),
        ("points_2d.tafla", "points-2d"),
    ] {
        for (target, extension) in [("typescript", "ts"), ("javascript", "js")] {
            let files = generate(file_name, SCHEMA, target, &Options::default());
            assert_eq!(
                paths(&files),
                [format!("{module}.{extension}")],
                "{file_name}"
            );
        }
    }
}

#[test]
fn go_files_are_named_after_their_package_which_no_suffix_constrains() {
    // Go takes a file name's suffix of an operating system or architecture
    // as a build constraint, and one of `_test` as a test, and a package
    // named `main` as a program
    for (file_name, path, package) in [
        (
            "schemas/v1/point_cloud.v1.tafla",
            "pointcloud.go",
            "pointcloud",
        ),
        ("events_windows.tafla", "eventswindows.go", "eventswindows"),
        (
            "frames_linux_arm64.tafla",
            "frameslinuxarm64.go",
            "frameslinuxarm64",
        ),
        ("shapes_test.tafla", "shapestest.go", "shapestest"),
        ("_hidden.tafla", "hidden.go", "hidden"),
        ("main.tafla", "main_.go", "main_"),
    ] {
        let files = generate(file_name, SCHEMA, "go", &Options::default());

        assert_eq!(paths(&files), [path], "{file_name}");
        assert!(
            files[0]
                .contents
                .contains(&format!("\npackage {package}\n")),
            "{file_name}"
        );
    }
}

#[test]
fn files_are_named_after_the_schema_without_its_windows_directory() {
    for file_name in [
        r"schemas\v1\point_cloud.v1.tafla",
        r"C:\schemas\point_cloud.tafla",
        "C:point_cloud.tafla",
    ] {
        for (target, path) in [
            ("typescript", "point-cloud.ts"),
            ("python", "point_cloud.py"),
            ("rust", "point_cloud.rs"),
            ("cpp", "point_cloud.hpp"),
            ("swift", "point_cloud.swift"),
            ("csharp", "PointCloud.cs"),
        ] {
            let files = generate(file_name, SCHEMA, target, &Options::default());
            assert_eq!(paths(&files), [path], "{file_name}");
        }
    }
}

#[test]
fn a_header_names_any_path_in_one_comment() {
    // A Windows directory that Java would read as a Unicode escape, a newline
    // that would end the comment, and a control of the direction of text,
    // which rustc rejects in comments
    let file_name = "schemas\\util\\a\nimport os\u{202E}\\point.tafla";
    let shown = "schemas\\util\\a\u{FFFD}import os\u{FFFD}\\point.tafla";

    for (target, comment, shown) in [
        ("typescript", "//", shown.to_owned()),
        ("javascript", "//", shown.to_owned()),
        ("python", "#", shown.to_owned()),
        ("java", "//", shown.replace("\\u", "\\u005cu")),
        ("rust", "//", shown.to_owned()),
        ("cpp", "//", shown.to_owned()),
        ("swift", "//", shown.to_owned()),
        ("csharp", "//", shown.to_owned()),
    ] {
        for file in generate(file_name, SCHEMA, target, &Options::default()) {
            // C#'s tools take a comment that starts with `<auto-generated>` as
            // marking generated code, which this one is within
            let mut lines = file.contents.lines();
            if target == "csharp" {
                assert_eq!(lines.next(), Some("// <auto-generated>"));
            }
            let header = lines.next().unwrap();
            assert_eq!(
                header,
                format!("{comment} Generated by tafla-gen from {shown}. Do not edit."),
                "{target}"
            );
        }
    }
}

#[test]
fn a_schema_without_definitions_generates_modules_without_imports() {
    let source = "// Nothing yet\n";
    let header = "Generated by tafla-gen from empty.tafla. Do not edit.";

    for (target, contents) in [
        ("typescript", format!("// {header}\n")),
        ("javascript", format!("// {header}\n")),
        ("python", format!("# {header}\n")),
        ("rust", format!("// {header}\n")),
        ("cpp", format!("// {header}\n")),
        ("swift", format!("// {header}\n")),
        (
            "csharp",
            format!("// <auto-generated>\n// {header}\n// </auto-generated>\n"),
        ),
    ] {
        let files = generate("empty.tafla", source, target, &Options::default());
        assert_eq!(files[0].contents, contents, "{target}");
    }
    // Java has a file per definition, so none for an empty schema
    let files = generate("empty.tafla", source, "java", &Options::default());
    assert_eq!(files, Vec::new());
}

#[test]
fn go_imports_encoding_binary_and_math_for_the_fields_that_it_lays_out() {
    // Go writes a message's fields of fixed size itself, with
    // encoding/binary for offsets and scalars wider than a byte, and math
    // for floats, and others with the runtime's writer. Fields() reads those
    // itself, with encoding/binary for every offset wider than a byte, and
    // math for floats, and others with the reader.
    for (source, binary, math) in [
        (
            "message M (offset_type: uint8) { b: bool; s: string; }",
            false,
            false,
        ),
        ("message M (offset_type: uint16) { a: uint8; }", true, false),
        ("message M (offset_type: uint8) { a: int16; }", true, false),
        ("message M (offset_type: uint8) { a: float32; }", true, true),
        ("message M { a: float32; s: [uint8]; }", true, true),
        ("message M { s: [uint8]; }", true, false),
        // A later revision reads through the runtime. Only a table with
        // fewer than three offsets still needs binary to write these bytes.
        ("table T { a: bool; b: uint8 (since: 2); }", true, false),
        (
            "table T { a: bool; b: uint8; c: uint8 (since: 2); }",
            false,
            false,
        ),
        // The vector needs binary for its ends even when its items don't.
        (
            "message M { ts: [T]?; }\ntable T { a: bool; b: uint8; c: uint8 (since: 2); }",
            true,
            false,
        ),
        (
            "message M { a: [uint8]; }\ntable T { a: float64; }",
            true,
            true,
        ),
    ] {
        let files = generate("m.tafla", source, "go", &Options::default());
        let imports = |package: &str| files[0].contents.contains(&format!("\"{package}\""));
        assert_eq!(imports("encoding/binary"), binary, "{source}");
        assert_eq!(imports("math"), math, "{source}");
    }
}

#[test]
fn go_writes_each_line_of_a_doc_comment_as_a_line_comment() {
    // As the schema holds it, blank and indented lines too, without the
    // reformatting of gofmt, which the README describes
    let source = "/// A point, in two lines\n/// of prose.\n///\n///     an indented line\n\
                  /// - an item\nmessage Point { x: uint8; }\n";

    let files = generate("point.tafla", source, "go", &Options::default());

    let comment = "\n// A point, in two lines\n// of prose.\n//\n//     an indented line\n\
                   // - an item\ntype Point struct {\n";
    assert!(files[0].contents.contains(comment), "{}", files[0].contents);
}

#[test]
fn tables_nested_in_many_fields_of_each_other_generate() {
    // Each table nests the next in three fields, so a generator that walks
    // every path through them would take 3^40 steps
    let mut source = String::new();
    for index in 0..40 {
        let next = index + 1;
        writeln!(
            source,
            "table Level{index} {{ a: Level{next}; b: Level{next}; c: Level{next}; }}"
        )
        .unwrap();
    }
    source.push_str("table Level40 { value: uint8; }\n");

    for name in Target::names() {
        let files = generate("levels.tafla", &source, name, &Options::default());
        assert_ne!(files, Vec::new(), "{name}");
    }
}

#[test]
fn targets_are_found_by_name_or_abbreviation() {
    let names: Vec<&str> = Target::names().collect();
    assert_eq!(
        names,
        [
            "typescript",
            "javascript",
            "python",
            "java",
            "rust",
            "go",
            "cpp",
            "swift",
            "csharp"
        ]
    );

    for (abbreviation, name) in [
        ("ts", "typescript"),
        ("js", "javascript"),
        ("py", "python"),
        ("rs", "rust"),
        ("cs", "csharp"),
    ] {
        assert_eq!(Target::from_name(abbreviation), Target::from_name(name));
    }
    assert_eq!(Target::from_name("TypeScript"), None);
    assert_eq!(Target::from_name("cobol"), None);
}

#[test]
fn empty_attributes_give_the_default_layout() {
    let with_attributes = "message Point () { x: uint8; }";
    let without = "message Point { x: uint8; }";

    for name in Target::names() {
        assert_eq!(
            generate("point.tafla", with_attributes, name, &Options::default()),
            generate("point.tafla", without, name, &Options::default()),
            "{name}"
        );
    }
}

#[test]
fn csharp_declares_the_enums_of_a_schema_without_definitions() {
    let source = "enum Level: int8 { low = -1; }\n";

    let files = generate("levels.tafla", source, "csharp", &Options::default());

    let declaration = "namespace Levels;\n\npublic enum Level : sbyte\n{\n    Low = -1,\n}\n";
    assert!(
        files[0].contents.ends_with(declaration),
        "{}",
        files[0].contents
    );
}

#[test]
fn cpp_declares_the_enums_of_a_schema_without_definitions_with_only_cstdint() {
    let files = generate(
        "levels.tafla",
        "enum Level: uint8 { low = 0; }",
        "cpp",
        &Options::default(),
    );

    assert_eq!(
        files[0].contents,
        "// Generated by tafla-gen from levels.tafla. Do not edit.\n\
         \n\
         #pragma once\n\
         \n\
         #include <cstdint>\n\
         \n\
         namespace levels {\n\
         /** A value of `Level`: one that it names, or any other `std::uint8_t` */\n\
         enum class Level : std::uint8_t {\n\
         \x20   low = 0,\n\
         };\n\
         \n\
         }  // namespace levels\n"
    );
}

/// The Rust generated from a message and a struct with a field of an enum
/// of `uint8`, whose names are as long as given: the field's all `x`, and the
/// enum's `E` and then `x`
fn rust_of_enum(field_length: usize, enum_length: usize) -> String {
    let field = "x".repeat(field_length);
    let name = format!("E{}", "x".repeat(enum_length - 1));
    let source = format!(
        "message Holder {{ {field}: {name}; }}\n\
         struct Pair {{ {field}: {name}; }}\n\
         enum {name}: uint8 {{ a = 0; }}\n"
    );
    let files = generate("holder.tafla", &source, "rust", &Options::default());

    files[0].contents.clone()
}

#[test]
fn rust_getters_of_enums_break_where_rustfmt_breaks_them() {
    // rustfmt keeps a chain of calls on one line up to 60 columns, which the
    // read of an enum of 31 characters is
    let one_line = "\n        reader.get_u8(position).map(Exxxxxxxxxxxxxxxxxxxxxxxxxxxxxx)\n";
    let broken = "
        reader
            .get_u8(position)
            .map(Exxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx)
";

    let (fits, wider) = (rust_of_enum(1, 31), rust_of_enum(1, 32));
    assert!(fits.contains(one_line), "{fits}");
    assert!(wider.contains(broken), "{wider}");
}

#[test]
fn rust_structs_break_the_reads_of_enums_where_rustfmt_breaks_them() {
    // rustfmt breaks the argument of the integer's `from_le_bytes()` while
    // the line of both calls is at most 98 columns, which leaves two for the
    // `),` that ends the enum's, as it is with a field of 20 characters of an
    // enum of 45, and the enum's own argument when the line is wider
    let name = format!("E{}", "x".repeat(44));
    let inner = format!(
        "
            xxxxxxxxxxxxxxxxxxxx: {name}(u8::from_le_bytes(
                bytes[0..1].try_into().unwrap_or_default(),
            )),
"
    );
    let outer = format!(
        "
            xxxxxxxxxxxxxxxxxxxxx: {name}(
                u8::from_le_bytes(bytes[0..1].try_into().unwrap_or_default()),
            ),
"
    );

    let (fits, wider) = (rust_of_enum(20, 45), rust_of_enum(21, 45));
    assert!(fits.contains(&inner), "{fits}");
    assert!(wider.contains(&outer), "{wider}");
}

#[test]
fn rust_writes_the_integers_of_enums_in_tables_and_messages_that_it_writes_whole() {
    // A message and a nested table of fields of fixed sizes, which the
    // generated code lays out itself rather than through a `TableWriter`
    let source = "\
message Whole { level: Level; fixed: Fixed; }
table Fixed { level: Level; }
enum Level: uint16 { low = 0; }
";
    let files = generate("whole.tafla", source, "rust", &Options::default());

    for write in [
        "        fixed[8..10].copy_from_slice(&self.level.0.to_le_bytes());\n",
        "        bytes[4..6].copy_from_slice(&self.level.0.to_le_bytes());\n",
    ] {
        assert!(files[0].contents.contains(write), "{}", files[0].contents);
    }
}

#[test]
fn python_imports_the_runtimes_fixed_fields_by_a_name_that_no_table_declares() {
    // The fields of a table `Fixed` are a `TypedDict` named `FixedFields`,
    // as the runtime's class that describes them is
    let source = "\
message Whole { fixed: Fixed; count: uint32; }
table Fixed { a: uint32; b: uint32; }
";
    let files = generate("whole.tafla", source, "python", &Options::default());
    let module = &files[0].contents;

    for line in [
        "from tafla import FixedFields as _FixedFields, TableLayout, TableReader, TableWriter\n",
        "    _FIXED_FIELDS: Final = _FixedFields(2, \"I\", \"I\")\n",
        "class FixedFields(TypedDict):\n",
    ] {
        assert!(module.contains(line), "{module}");
    }
    assert!(!module.contains(" = FixedFields("), "{module}");
}

#[test]
fn type_parameters_take_no_name_that_an_enum_declares() {
    // The items of `pairs` are of any type `T`, unless the schema declares a
    // `T`, as an enum here
    let source = "\
message Pairs { pairs: [Pair]; level: T; }
struct Pair { a: uint8; }
enum T: uint8 { low = 0; }
";
    for (target, declaration) in [
        ("rust", "pub struct PairsFields<'a, U = Pair> {"),
        (
            "cpp",
            "template <class U = std::span<const Pair>>\nstruct PairsFields {",
        ),
    ] {
        let files = generate("pairs.tafla", source, target, &Options::default());
        assert!(
            files[0].contents.contains(declaration),
            "{}",
            files[0].contents
        );
    }
}

#[test]
fn enums_freeze_with_the_global_object_in_javascript_and_typescript() {
    // `Object.freeze()` in an enum named `Object` would read the enum before
    // it's initialized, and in any enum, a message named `Object`, which has
    // no `freeze()`
    for (source, declaration) in [
        (
            "enum Object: uint8 { first = 0; }",
            "export const Object = /* @__PURE__ */ globalThis.Object.freeze({",
        ),
        (
            "message Object { level: Level; }\nenum Level: uint8 { low = 0; }",
            "export const Level = /* @__PURE__ */ globalThis.Object.freeze({",
        ),
    ] {
        for target in ["javascript", "typescript"] {
            let files = generate("objects.tafla", source, target, &Options::default());
            assert!(
                files[0].contents.contains(declaration),
                "{}",
                files[0].contents
            );
        }
    }
}

/// Freezing an enum's object has no side effects, whichever runtime the module
/// imports, unlike a layout, which only tafla's runtime creates without any
#[test]
fn marks_an_enum_removable_with_any_runtime() {
    let source = "message Point { level: Level; }\nenum Level: uint8 { low = 0; }";
    let removable = "export const Level = /* @__PURE__ */ globalThis.Object.freeze({\n";

    for (target, runtime) in [
        ("typescript", None),
        ("javascript", None),
        ("typescript", Some("./tafla.ts")),
        ("javascript", Some("./tafla.js")),
    ] {
        let options = Options {
            runtime: runtime.map(str::to_owned),
            package: None,
        };

        for file in generate("point.tafla", source, target, &options) {
            assert!(
                file.contents.contains(removable),
                "{target}, {runtime:?}: {}",
                file.contents
            );
        }
    }
}

#[test]
fn breaks_an_enum_of_a_long_name_as_oxfmt_does() {
    // oxfmt fills a line to 80 columns, which the declaration of an enum of a
    // name of 22 characters takes with the brace that opens its object, and
    // one of 23 without it
    for (length, declaration) in [
        (
            22,
            "export const NAME = /* @__PURE__ */ globalThis.Object.freeze({
    Low: 0,
    High: 1
});
",
        ),
        (
            23,
            "export const NAME = /* @__PURE__ */ globalThis.Object.freeze(
    {
        Low: 0,
        High: 1
    }
);
",
        ),
        (
            24,
            "export const NAME =
    /* @__PURE__ */ globalThis.Object.freeze({
        Low: 0,
        High: 1
    });
",
        ),
    ] {
        let name = format!("L{}", "e".repeat(length - 1));
        let source = format!("enum {name}: uint8 {{ low = 0; high = 1; }}");
        let declaration = declaration.replace("NAME", &name);

        for target in ["javascript", "typescript"] {
            let files = generate("levels.tafla", &source, target, &Options::default());
            assert!(
                files[0].contents.contains(&declaration),
                "{}",
                files[0].contents
            );
        }
    }
}

/// Tables nested in pairs: `T0` of a `uint64`, each table after it of two
/// fields of the one before, up to `T{last}`, and a message `Top` of fields
/// of the types in `top`. Each table's length is its offsets and its fields,
/// `s(0) = 12` and `s(i) = 2 × s(i - 1) + 8`, which is `20 × 2^i - 8`, so
/// `T28` is longer than `uint32` offsets address, and four `T26` are too,
/// although each is not.
fn tables_in_pairs(last: usize, top: &[String]) -> String {
    let mut source = "table T0 { x: uint64; }\n".to_owned();
    for index in 1..=last {
        let child = index - 1;
        writeln!(source, "table T{index} {{ a: T{child}; b: T{child}; }}").unwrap();
    }
    let fields: Vec<String> = top
        .iter()
        .enumerate()
        .map(|(index, field_type)| format!("f{index}: {field_type};"))
        .collect();
    writeln!(source, "message Top {{ {} }}", fields.join(" ")).unwrap();

    source
}

/// The byte length of `T{index}` of [`tables_in_pairs()`]
fn length_in_pairs(index: usize) -> u64 {
    20 * (1 << index) - 8
}

/// The fields of a `Top` of [`tables_in_pairs()`] up to `T26` whose tables,
/// each of which is written whole, end 4 bytes before `uint32` offsets
/// address no more, where the count of a string after them begins: only the
/// count makes the message too long for its offsets
fn tables_before_a_string_count() -> Vec<String> {
    let tables = [
        26, 26, 26, 23, 22, 19, 18, 15, 14, 11, 10, 7, 6, 3, 2, 1, 0, 0,
    ];
    let mut top: Vec<String> = tables.iter().map(|index| format!("T{index}")).collect();
    top.push("string".to_owned());

    // The offsets, and then the tables
    let lengths: u64 = tables.into_iter().map(length_in_pairs).sum();
    let end = 4 * top.len() as u64 + lengths;
    assert_eq!(end, (1 << 32) - 4);

    top
}

/// The targets whose generated code lays out fields of fixed size itself
const LAYING_OUT: [&str; 6] = ["typescript", "javascript", "rust", "go", "cpp", "csharp"];

/// Whether `code` of `target` writes the message `name` of `fields` fields
/// whole, at positions that the generator works out, rather than with the
/// runtime's sizer and writer
fn written_whole(target: &str, code: &str, name: &str, fields: usize) -> bool {
    match target {
        "typescript" | "javascript" => {
            let (_, serializer) = code
                .split_once(&format!("export function serialize{name}("))
                .unwrap();
            let (body, _) = serializer.split_once("\n}").unwrap();
            body.contains("newTableBytes(")
        }
        "rust" => !code.contains(&format!("TableSizer::new({fields}, {name}::LAYOUT)")),
        "go" => code.contains(&format!(
            "tafla.AppendTable(bytes, {fields}, {name}{{}}.layout(),"
        )),
        "cpp" => !code.contains(&format!(
            "::tafla::TableSizer sizer_({fields}, {name}::LAYOUT)"
        )),
        "csharp" => code.contains(&format!(
            "TableWriter.CreateTableBytes({fields}, {name}.TableLayout,"
        )),
        _ => unreachable!("{target} lays out no fields"),
    }
}

/// The lengths of the nested tables that `code` of `target` writes whole, in
/// the order that it declares them, or `None` for Go, which states them in
/// prose
fn whole_table_lengths(target: &str, code: &str) -> Option<Vec<u64>> {
    let marker = match target {
        "typescript" | "javascript" => "_SIZE = ",
        "rust" => "pub const SIZE: usize = ",
        "cpp" => "static constexpr std::size_t SIZE = ",
        "csharp" => "which hold its ",
        _ => return None,
    };
    let lengths = code.split(marker).skip(1).map(|rest| {
        let digits: String = rest
            .chars()
            .take_while(|&c| c.is_ascii_digit() || c == '_')
            .filter(char::is_ascii_digit)
            .collect();
        digits.parse().unwrap()
    });

    Some(lengths.collect())
}

/// The longest nested table that each target writes whole
fn longest_whole_table(target: &str) -> u64 {
    match target {
        "rust" => 8192,
        "go" | "csharp" => i32::MAX as u64,
        _ => u64::from(u32::MAX),
    }
}

#[test]
fn tables_longer_than_their_offsets_address_are_written_field_by_field() {
    // `T28` is longer than `uint32` offsets address, so neither it nor `Top`
    // is written whole, while the tables in them are, up to each target's
    // longest. Four `T26` fit field by field, but not together, and other
    // tables fit with a string's offset, but not with its count.
    let pairs = |index: usize, fields: usize| vec![format!("T{index}"); fields];
    for (last, top) in [
        (28, pairs(28, 1)),
        (26, pairs(26, 4)),
        (26, tables_before_a_string_count()),
    ] {
        let source = tables_in_pairs(last, &top);
        let fields = top.len();

        for target in Target::names() {
            let files = generate("pairs.tafla", &source, target, &Options::default());
            assert_ne!(files, Vec::new(), "{target}");
            if !LAYING_OUT.contains(&target) {
                continue;
            }

            let code = &files[0].contents;
            assert!(!written_whole(target, code, "Top", fields), "{target}");
            let expected: Vec<u64> = (0..=last)
                .map(length_in_pairs)
                .take_while(|&length| length <= longest_whole_table(target))
                .collect();
            if let Some(lengths) = whole_table_lengths(target, code) {
                assert_eq!(lengths, expected, "{target}");
            }
        }
    }
}

#[test]
fn forward_rooms_count_tables_longer_than_a_32_bit_usize() {
    // TypeScript's serializeInto() writes a message forward only into bytes
    // with its room, so a room that a 32-bit generator wrapped, as the
    // WebAssembly module's did, would write a message too long for its
    // offsets: each room here is more than `uint32` offsets address
    let pairs = |index: usize, fields: usize| vec![format!("T{index}"); fields];
    let four = 4 * 4 + 4 * length_in_pairs(26) + 4;
    let count = (1u64 << 32) + 4;
    for (last, top, rooms) in [
        (
            28,
            pairs(28, 1),
            vec![
                "const room = 8 + roomT28(fields.f0);".to_owned(),
                format!("return {};", length_in_pairs(28)),
            ],
        ),
        (26, pairs(26, 4), vec![format!("const room = {four};")]),
        (
            26,
            tables_before_a_string_count(),
            vec![format!("const room = {count} + 3 * fields.f18.length;")],
        ),
    ] {
        let source = tables_in_pairs(last, &top);
        for target in ["typescript", "javascript"] {
            let files = generate("pairs.tafla", &source, target, &Options::default());
            let code = &files[0].contents;
            for room in &rooms {
                assert!(code.contains(room.as_str()), "{room} in {target}");
            }
        }
    }
}

#[test]
fn rooms_of_tables_and_vectors_add_up_past_32_bits() {
    // Four T26 take more than 32 bits, though each
    // table fits in them, as T27 does in TypeScript, whose vector's items
    // have a stride of their end and their bytes. C# lays out no table past
    // an `int`'s length, so its T27 has a MaxByteLength() of its own, and
    // the fixed bytes alone are more than a buffer writer's MaxRoom.
    let top = ["T26", "T26", "T26", "T26", "[T27]", "[T26]?"].map(str::to_owned);
    let source = tables_in_pairs(27, &top);
    // The offsets, the tables and the vectors' counts
    let fixed = 4 * 6 + 4 * length_in_pairs(26) + 4 + 4;
    assert!(fixed > u64::from(u32::MAX));

    let room = format!(
        "const room = {} + {} * fields.f4.length + (fields.f5 == null ? 0 : {} * fields.f5.length);",
        fixed + 4,
        4 + length_in_pairs(27),
        4 + length_in_pairs(26),
    );
    for target in ["typescript", "javascript"] {
        let files = generate("pairs.tafla", &source, target, &Options::default());
        // As one line, though it's broken at each term
        let code = files[0].contents.split_whitespace().collect::<Vec<_>>();
        assert!(code.join(" ").contains(&room), "{room} in {target}");
    }

    let files = generate("pairs.tafla", &source, "csharp", &Options::default());
    let code = &files[0].contents;
    let serialize_to = &code[code.find("public int SerializeTo(").unwrap()..];
    let body = &serialize_to[..serialize_to.find("\n    }").unwrap()];
    assert!(
        body.contains("return global::Tafla.BufferWriterTable.Write(bufferWriter, Serialize());"),
        "{body}"
    );
    assert!(!body.contains("BufferWriterTable.Get("), "{body}");
}

#[test]
fn messages_are_written_whole_up_to_the_last_byte_of_their_offset_type() {
    // A struct of `n` bytes in `uint16`s and a `uint8`
    let padding = |n: usize| {
        let mut fields: Vec<String> = (0..n / 2).map(|i| format!("w{i}: uint16;")).collect();
        if n % 2 == 1 {
            fields.push("b: uint8;".to_owned());
        }
        format!("struct P{n} {{ {} }}\n", fields.join(" "))
    };
    let mut source: String = (250..=255).map(padding).collect();
    // Each message's length, its header and offsets included, is in its
    // name, but for a string's bytes, whose count takes the last byte
    for (name, attributes, fields, whole) in [
        ("Fixed255", "", "a: P254;", true),
        ("Fixed256", "", "a: P255;", false),
        ("String255", "", "a: P252; s: string;", true),
        ("String256", "", "a: P253; s: string;", false),
        (
            "Header255",
            "sized, version: 1, ",
            "a: P250; b: uint8;",
            true,
        ),
        (
            "Header256",
            "sized, version: 1, ",
            "a: P251; b: uint8;",
            false,
        ),
        (
            "HeaderString255",
            "sized, version: 1, ",
            "a: P250; s: string;",
            true,
        ),
        (
            "HeaderString256",
            "sized, version: 1, ",
            "a: P251; s: string;",
            false,
        ),
    ] {
        writeln!(
            source,
            "message {name} ({attributes}offset_type: uint8) {{ {fields} }}"
        )
        .unwrap();
        let count = fields.matches(';').count();

        for target in LAYING_OUT {
            let files = generate("bounds.tafla", &source, target, &Options::default());
            let code = &files[0].contents;
            assert_eq!(
                written_whole(target, code, name, count),
                whole,
                "{name} in {target}"
            );
        }
    }
}

#[test]
fn messages_are_written_whole_with_every_required_field_and_no_optional_one() {
    // Nested tables of fixed size, in several fields, and fields of later
    // versions that are required are written whole, at their positions,
    // but a message with an optional field isn't
    let source = "\
table A { x: uint8; y: uint64; }
table B { a: A; b: A; z: uint16; }
table C { b: B; b2: B; a: A; }
message Nested { c: C; c2: C; b: B; s: string; }
message Versioned (version: 2, since: 1) { a: uint32; b: uint16 (since: 2); s: string (since: 2); }
message OptionalTail { a: uint8; b: uint16; c: uint32?; }
message OptionalString { a: uint8; b: uint16; s: string?; }
message OptionalAdded (version: 2, since: 1) { a: uint32; b: uint16 (since: 2); c: uint8? (since: 2); }
";
    for target in LAYING_OUT {
        let files = generate("presence.tafla", source, target, &Options::default());
        let code = &files[0].contents;

        for (name, fields, whole) in [
            ("Nested", 4, true),
            ("Versioned", 3, true),
            ("OptionalTail", 3, false),
            ("OptionalString", 3, false),
            ("OptionalAdded", 3, false),
        ] {
            assert_eq!(
                written_whole(target, code, name, fields),
                whole,
                "{name} in {target}"
            );
        }
    }

    // A is 17 bytes, B 48 and C 125. Nested's string's count follows its
    // offsets and fields at 16 + 2 × 125 + 48 = 314, and Versioned's the
    // version, its offsets and its fields, at 4 + 12 + 6 = 22.
    let go = &generate("presence.tafla", source, "go", &Options::default())[0].contents;
    for whole in [
        "tafla.AppendTable(bytes, 4, Nested{}.layout(), 318+uint64(len(f.S)))",
        "tafla.AppendTable(bytes, 3, Versioned{}.layout(), 26+uint64(len(f.S)))",
    ] {
        assert!(go.contains(whole), "{go}");
    }
    // Go lays out the fields before an optional one together
    assert_eq!(go.matches("sizer.AddFields(2, 3)").count(), 2, "{go}");
    assert!(go.contains("sizer.AddFields(2, 6)"), "{go}");
}

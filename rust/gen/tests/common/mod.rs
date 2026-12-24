//! Files that the tests compare the generator's output with: the example
//! schemas at the root of the repository, their generated code in the test
//! tree of each target's language, and the invalid schemas in
//! `tests/diagnostics`.
//!
//! Setting `TAFLA_GEN_UPDATE=1` rewrites the expected files from what the
//! generator writes, rather than comparing them.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tafla_gen::{GeneratedFile, Options, Target};

/// The root of the repository, where the generator's tests run the CLI so
/// that it names the example schemas as `schemas/<name>.tafla`
pub const REPOSITORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

pub const DIAGNOSTICS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/diagnostics");

/// Where a target's golden files lie: a directory of each example schema
/// under `root`, relative to the repository, and `subdirectory` of it when
/// targets share the root. `schemas` names the example schemas whose code
/// the target keeps, when it keeps only some.
pub struct GoldenRoot {
    pub target: &'static str,
    pub root: &'static str,
    pub subdirectory: Option<&'static str>,
    pub schemas: Option<&'static [&'static str]>,
}

impl GoldenRoot {
    /// Whether the target keeps the golden files of the schema `schema`
    pub fn holds(&self, schema: &str) -> bool {
        self.schemas.is_none_or(|schemas| schemas.contains(&schema))
    }
}

/// Every target's golden files. They lie in the test tree of the target's
/// language, whose tests run them against its runtime and whose
/// checks type-check, lint and format-check them; `tests/wasm/check.mjs`
/// keeps the same table.
pub const GOLDEN_ROOTS: [GoldenRoot; 9] = [
    GoldenRoot {
        target: "typescript",
        root: "typescript/core/test/generated",
        subdirectory: Some("typescript"),
        schemas: None,
    },
    GoldenRoot {
        target: "javascript",
        root: "typescript/core/test/generated",
        subdirectory: Some("javascript"),
        // The JavaScript of the other schemas is their TypeScript without
        // the types, as typescript/gen/test/javascript.test.ts checks
        schemas: Some(&["all_types", "presence", "shapes"]),
    },
    GoldenRoot {
        target: "python",
        root: "python/core/tests/generated",
        subdirectory: None,
        schemas: None,
    },
    GoldenRoot {
        target: "java",
        root: "java/core/src/test/java/io/github/snovader/tafla/test/generated",
        subdirectory: None,
        schemas: None,
    },
    // tests/generated_<schema>.rs compile and run these
    GoldenRoot {
        target: "rust",
        root: "rust/gen/tests/golden",
        subdirectory: Some("rust"),
        schemas: None,
    },
    // A package of each schema, which the tests beside them run
    GoldenRoot {
        target: "go",
        root: "go/tests/generated",
        subdirectory: None,
        schemas: None,
    },
    // cpp/tests/generated compiles and runs these
    GoldenRoot {
        target: "cpp",
        root: "cpp/tests/generated",
        subdirectory: None,
        schemas: None,
    },
    // A module of each schema, which swift/Package.swift declares, and
    // whose tests lie in swift/Tests/TaflaTests/Generated
    GoldenRoot {
        target: "swift",
        root: "swift/Tests/Generated",
        subdirectory: None,
        schemas: None,
    },
    // A library of their own, which csharp/tests/Tafla.Tests runs
    GoldenRoot {
        target: "csharp",
        root: "csharp/tests/Tafla.Generated",
        subdirectory: None,
        schemas: None,
    },
];

/// The package of the Java test module that holds the classes generated from
/// each example schema, in a package of the schema's name
const JAVA_PACKAGE: &str = "io.github.snovader.tafla.test.generated";

/// The golden files of an example schema's code for a target
pub struct Golden {
    /// The directory that holds the files and nothing else
    pub directory: PathBuf,
    /// The options that generate them
    pub options: Options,
    /// The directory of the generated paths that `directory` stands for,
    /// such as the directory of a Java package, or empty
    pub prefix: String,
}

/// Where the golden files of the target of the full name `target` lie
pub fn golden_root(target: &str) -> &'static GoldenRoot {
    GOLDEN_ROOTS
        .iter()
        .find(|root| root.target == target)
        .unwrap_or_else(|| panic!("no golden files for {target}"))
}

impl Golden {
    pub fn of(schema: &str, target: &str) -> Self {
        let root = golden_root(target);
        let mut directory = Path::new(REPOSITORY).join(root.root).join(schema);
        if let Some(subdirectory) = root.subdirectory {
            directory.push(subdirectory);
        }

        if target != "java" {
            return Self {
                directory,
                options: Options::default(),
                prefix: String::new(),
            };
        }

        let package = format!("{JAVA_PACKAGE}.{schema}");
        Self {
            directory,
            prefix: format!("{}/", package.replace('.', "/")),
            options: Options {
                runtime: None,
                package: Some(package.parse().unwrap()),
            },
        }
    }

    /// The generated files, by their paths relative to `directory`
    pub fn relative(&self, files: Vec<GeneratedFile>) -> Vec<GeneratedFile> {
        files
            .into_iter()
            .map(|file| GeneratedFile {
                path: file
                    .path
                    .strip_prefix(&self.prefix)
                    .unwrap_or_else(|| panic!("{} isn't under {}", file.path, self.prefix))
                    .to_owned(),
                contents: file.contents,
            })
            .collect()
    }
}

/// A schema of the benchmarks, relative to the repository, and the suites
/// whose codecs tafla-gen generates from it
pub struct BenchmarkSchema {
    pub schema: &'static str,
    pub suites: &'static [BenchmarkSuite],
}

/// A suite's codec of a benchmark schema: its target, and the directory,
/// relative to the repository, under which its generated code lies and
/// nothing else
pub struct BenchmarkSuite {
    pub target: &'static str,
    pub directory: &'static str,
    /// The package of the Java classes, which are in its directory under
    /// `directory`
    pub package: Option<&'static str>,
}

/// The schemas of the benchmarks and their suites. The suites of every
/// language that has them generate their codecs from the shared schemas in
/// `benchmarks/schemas/`, so that they run the same workloads, write and
/// read the same table of strings and the same lists. Only TypeScript has
/// the suite of optional fields and versions and the tests of strings that
/// follow one another and of names that hide built-ins, whose schemas lie
/// beside their code.
pub const BENCHMARK_SCHEMAS: [BenchmarkSchema; 9] = [
    BenchmarkSchema {
        schema: "benchmarks/schemas/workloads.tafla",
        suites: &[
            BenchmarkSuite {
                target: "typescript",
                directory: "typescript/benchmarks/comparison/generated/tafla",
                package: None,
            },
            BenchmarkSuite {
                target: "python",
                directory: "python/benchmarks/src/tafla_benchmarks/generated/tafla",
                package: None,
            },
            BenchmarkSuite {
                target: "java",
                directory: "java/benchmarks/src/main/java",
                package: Some("io.github.snovader.tafla.benchmarks.generated.tafla"),
            },
            BenchmarkSuite {
                target: "rust",
                directory: "rust/benchmarks/src/codecs/tafla_gen",
                package: None,
            },
            BenchmarkSuite {
                target: "go",
                directory: "go/benchmarks/generated/tafla",
                package: None,
            },
            BenchmarkSuite {
                target: "cpp",
                directory: "cpp/benchmarks/generated/tafla",
                package: None,
            },
            BenchmarkSuite {
                target: "csharp",
                directory: "csharp/benchmarks/Tafla.Benchmarks/Generated/TaflaGen",
                package: None,
            },
            BenchmarkSuite {
                target: "swift",
                directory: "swift/benchmarks/Sources/GeneratedTafla",
                package: None,
            },
        ],
    },
    BenchmarkSchema {
        schema: "benchmarks/schemas/strings.tafla",
        suites: &[
            BenchmarkSuite {
                target: "typescript",
                directory: "typescript/benchmarks/strings/generated/tafla",
                package: None,
            },
            BenchmarkSuite {
                target: "java",
                directory: "java/benchmarks/src/main/java",
                package: Some("io.github.snovader.tafla.benchmarks.generated.strings"),
            },
            BenchmarkSuite {
                target: "rust",
                directory: "rust/benchmarks/src/codecs/tafla_gen_strings",
                package: None,
            },
            BenchmarkSuite {
                target: "go",
                directory: "go/benchmarks/generated/strings",
                package: None,
            },
            BenchmarkSuite {
                target: "cpp",
                directory: "cpp/benchmarks/generated/strings",
                package: None,
            },
            BenchmarkSuite {
                target: "csharp",
                directory: "csharp/benchmarks/Tafla.Benchmarks/Generated/Strings",
                package: None,
            },
            BenchmarkSuite {
                target: "swift",
                directory: "swift/benchmarks/Sources/GeneratedStrings",
                package: None,
            },
        ],
    },
    BenchmarkSchema {
        schema: "benchmarks/schemas/lists.tafla",
        suites: &[
            BenchmarkSuite {
                target: "typescript",
                directory: "typescript/benchmarks/strings/lists/generated",
                package: None,
            },
            BenchmarkSuite {
                target: "python",
                directory: "python/benchmarks/src/tafla_benchmarks/generated/lists",
                package: None,
            },
            BenchmarkSuite {
                target: "java",
                directory: "java/benchmarks/src/main/java",
                package: Some("io.github.snovader.tafla.benchmarks.generated.lists"),
            },
            BenchmarkSuite {
                target: "rust",
                directory: "rust/benchmarks/src/lists/generated",
                package: None,
            },
            BenchmarkSuite {
                target: "go",
                directory: "go/benchmarks/generated/lists",
                package: None,
            },
            BenchmarkSuite {
                target: "cpp",
                directory: "cpp/benchmarks/generated/lists",
                package: None,
            },
            BenchmarkSuite {
                target: "csharp",
                directory: "csharp/benchmarks/Tafla.Benchmarks/Generated/Lists",
                package: None,
            },
            BenchmarkSuite {
                target: "swift",
                directory: "swift/benchmarks/Sources/GeneratedLists",
                package: None,
            },
        ],
    },
    BenchmarkSchema {
        schema: "typescript/benchmarks/presence/presence.tafla",
        suites: &[BenchmarkSuite {
            target: "typescript",
            directory: "typescript/benchmarks/presence/generated/tafla",
            package: None,
        }],
    },
    // The TypeScript runtime's tests run this code, since only the
    // TypeScript that tafla-gen generates encodes strings that follow one
    // another as runs
    BenchmarkSchema {
        schema: "typescript/core/test/string-runs/string-runs.tafla",
        suites: &[BenchmarkSuite {
            target: "typescript",
            directory: "typescript/core/test/string-runs/generated",
            package: None,
        }],
    },
    // The TypeScript runtime's tests type-check and run this code, whose
    // schemas' names would hide built-ins of JavaScript. The JavaScript is
    // kept too, since its JSDoc exports the types of enums in its own way.
    BenchmarkSchema {
        schema: "typescript/core/test/built-ins/nested.tafla",
        suites: &[
            BenchmarkSuite {
                target: "typescript",
                directory: "typescript/core/test/built-ins/generated/nested/typescript",
                package: None,
            },
            BenchmarkSuite {
                target: "javascript",
                directory: "typescript/core/test/built-ins/generated/nested/javascript",
                package: None,
            },
        ],
    },
    BenchmarkSchema {
        schema: "typescript/core/test/built-ins/tables.tafla",
        suites: &[
            BenchmarkSuite {
                target: "typescript",
                directory: "typescript/core/test/built-ins/generated/tables/typescript",
                package: None,
            },
            BenchmarkSuite {
                target: "javascript",
                directory: "typescript/core/test/built-ins/generated/tables/javascript",
                package: None,
            },
        ],
    },
    BenchmarkSchema {
        schema: "typescript/core/test/built-ins/values.tafla",
        suites: &[
            BenchmarkSuite {
                target: "typescript",
                directory: "typescript/core/test/built-ins/generated/values/typescript",
                package: None,
            },
            BenchmarkSuite {
                target: "javascript",
                directory: "typescript/core/test/built-ins/generated/values/javascript",
                package: None,
            },
        ],
    },
    BenchmarkSchema {
        schema: "typescript/core/test/built-ins/views.tafla",
        suites: &[
            BenchmarkSuite {
                target: "typescript",
                directory: "typescript/core/test/built-ins/generated/views/typescript",
                package: None,
            },
            BenchmarkSuite {
                target: "javascript",
                directory: "typescript/core/test/built-ins/generated/views/javascript",
                package: None,
            },
        ],
    },
];

impl BenchmarkSchema {
    pub fn source(&self) -> String {
        read(&Path::new(REPOSITORY).join(self.schema))
    }
}

impl BenchmarkSuite {
    pub fn golden(&self) -> Golden {
        let Some(package) = self.package else {
            return Golden {
                directory: Path::new(REPOSITORY).join(self.directory),
                options: Options::default(),
                prefix: String::new(),
            };
        };

        let prefix = format!("{}/", package.replace('.', "/"));
        Golden {
            directory: Path::new(REPOSITORY).join(self.directory).join(&prefix),
            options: Options {
                runtime: None,
                package: Some(package.parse().unwrap()),
            },
            prefix,
        }
    }
}

pub fn update() -> bool {
    std::env::var_os("TAFLA_GEN_UPDATE").is_some_and(|value| value == "1")
}

/// An example schema at the root of the repository
pub struct Schema {
    /// The file name without its extension
    pub name: String,
    /// The path from the root of the repository, which generated files name
    pub file_name: String,
    pub source: String,
}

pub fn example_schemas() -> Vec<Schema> {
    let directory = Path::new(REPOSITORY).join("schemas");
    files_with_extension(&directory, "tafla")
        .into_iter()
        .map(|(name, path)| Schema {
            file_name: format!("schemas/{name}.tafla"),
            source: read(&path),
            name,
        })
        .collect()
}

/// The targets, with their full names
pub fn targets() -> Vec<(&'static str, Target)> {
    Target::names()
        .map(|name| (name, Target::from_name(name).unwrap()))
        .collect()
}

/// The files with `extension` in `directory`, by name without the extension
pub fn files_with_extension(directory: &Path, extension: &str) -> Vec<(String, PathBuf)> {
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("{}: {error}", directory.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .map(|path| (path.file_stem().unwrap().to_str().unwrap().to_owned(), path))
        .collect();
    files.sort();
    files
}

/// Python's cache of compiled modules, which it writes beside the generated
/// modules that its tests import
pub const PYTHON_CACHE: &str = "__pycache__";

/// Every file under `directory`, by its path from there with `/`
/// separators, or nothing if the directory doesn't exist
pub fn read_tree(directory: &Path) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    if directory.exists() {
        read_tree_into(directory, "", &mut files);
    }
    files
}

fn read_tree_into(directory: &Path, prefix: &str, files: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        let relative = format!("{prefix}{name}");

        if name == PYTHON_CACHE {
            continue;
        }
        if path.is_dir() {
            read_tree_into(&path, &format!("{relative}/"), files);
        } else {
            files.insert(relative, read(&path));
        }
    }
}

/// Compares generated files with the files under `directory`, or replaces
/// those with them when updating. Returns a description of each difference.
pub fn compare_tree(directory: &Path, files: &[GeneratedFile]) -> Vec<String> {
    let generated: BTreeMap<String, String> = files
        .iter()
        .map(|file| (file.path.clone(), file.contents.clone()))
        .collect();

    if update() {
        if directory.exists() {
            fs::remove_dir_all(directory).unwrap();
        }
        for (path, contents) in &generated {
            write(&directory.join(path), contents);
        }
        return Vec::new();
    }

    let expected = read_tree(directory);
    let mut differences = Vec::new();
    for (path, contents) in &generated {
        match expected.get(path) {
            None => differences.push(format!("{}/{path} is missing", directory.display())),
            Some(expected) => {
                if let Some(difference) = first_difference(expected, contents) {
                    differences.push(format!("{}/{path}: {difference}", directory.display()));
                }
            }
        }
    }
    for path in expected.keys() {
        if !generated.contains_key(path) {
            differences.push(format!(
                "{}/{path} isn't generated any more",
                directory.display()
            ));
        }
    }

    differences
}

/// Compares a file with what was expected, or replaces it when updating
pub fn compare_file(path: &Path, actual: &str) -> Option<String> {
    if update() {
        write(path, actual);
        return None;
    }

    let expected = fs::read_to_string(path).unwrap_or_default();
    first_difference(&expected, actual)
        .map(|difference| format!("{}: {difference}", path.display()))
}

/// The first line where `actual` differs from `expected`, if it does
pub fn first_difference(expected: &str, actual: &str) -> Option<String> {
    if expected == actual {
        return None;
    }

    let mut expected_lines = expected.split('\n');
    let mut actual_lines = actual.split('\n');
    for line in 1.. {
        let (expected_line, actual_line) = (expected_lines.next(), actual_lines.next());
        if expected_line != actual_line {
            return Some(format!(
                "line {line} is {actual_line:?} rather than {expected_line:?}"
            ));
        }
    }
    unreachable!("the strings differ")
}

/// Fails with every difference, and how to accept them
pub fn assert_no_differences(differences: &[String]) {
    assert!(
        differences.is_empty(),
        "{}\n\nRun the tests with TAFLA_GEN_UPDATE=1 to accept the generator's output",
        differences.join("\n")
    );
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

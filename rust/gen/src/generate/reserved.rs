//! The names that each target's generated code imports or relies on beside a
//! schema's declarations, which a declaration can't take, since it would
//! clash with them or hide them. They're listed here rather than in each
//! target's generator, which a build can leave out, since the checker
//! rejects them in every build, so that a schema that one build accepts
//! generates code for every target.
//!
//! Only names that start with a capital letter are listed, since
//! declarations are `PascalCase`. `tests/diagnostics.rs` checks that every
//! such name that the code generated from the example schemas imports is
//! listed.

/// The runtime's classes that TypeScript and JavaScript import, and the
/// globals that they read arrays and check indices with
const TYPESCRIPT: &[&str] = &[
    "Array",
    "ArrayLike",
    "BigInt64Array",
    "BigUint64Array",
    "DecodeError",
    "Float32Array",
    "Float64Array",
    "Int16Array",
    "Int32Array",
    "Int8Array",
    "Number",
    "RangeError",
    "StringVector",
    "StructWriter",
    "TableLayout",
    "TableReader",
    "TableSizer",
    "TableWriter",
    "Uint16Array",
    "Uint32Array",
    "Uint8Array",
];

/// The names that Python imports from the runtime, `collections.abc`,
/// `typing` and `struct`, the built-in exceptions that it raises and catches,
/// and the keywords that start with a capital letter
const PYTHON: &[&str] = &[
    "Buffer",
    "BufferError",
    "ClassVar",
    "DecodeError",
    "False",
    "Final",
    "FixedFields",
    "IndexError",
    "Iterable",
    "Iterator",
    "Literal",
    "None",
    "NotRequired",
    "OverflowError",
    "Protocol",
    "Self",
    "Sequence",
    "StringVector",
    "Struct",
    "TableLayout",
    "TableReader",
    "TableWriter",
    "True",
    "TypeError",
    "TypedDict",
    "Unpack",
    "ValueError",
];

/// The names that Java imports from the runtime, `java.util`,
/// `java.lang.invoke`, `java.nio` and `JSpecify`, whose `Nullable` annotates
/// what may be missing, the classes of `java.lang` that it names, which a
/// class of its package would hide, such as the boxes of optional scalars,
/// and `Fields`, the record nested in each message and table, which would
/// hide a declaration of that name. It names `java.util.Arrays` in full
/// instead, since a schema may well declare `Arrays`.
const JAVA: &[&str] = &[
    "AbstractList",
    "Boolean",
    "Byte",
    "ByteBuffer",
    "ByteOrder",
    "DecodeException",
    "Double",
    "Fields",
    "Float",
    "IndexOutOfBoundsException",
    "Integer",
    "List",
    "Long",
    "MethodHandles",
    "Nullable",
    "Objects",
    "OffsetType",
    "Override",
    "RandomAccess",
    "Short",
    "String",
    "StringVector",
    "SuppressWarnings",
    "TableLayout",
    "TableReader",
    "TableSizer",
    "TableWriter",
    "VarHandle",
];

/// The names that Rust imports from the runtime, the types and traits of the
/// prelude that it names, which a struct of the same name would hide, and
/// `Self`, a keyword
const RUST: &[&str] = &[
    "Alignment",
    "ArrayView",
    "BuildError",
    "DecodeError",
    "ExactSizeIterator",
    "F16",
    "OffsetType",
    "Option",
    "Result",
    "Self",
    "StringVector",
    "TableLayout",
    "TableReader",
    "TableSizer",
    "TableWriter",
    "Vec",
    "Vector",
];

/// The variants of the prelude that Rust makes and matches, which an enum of
/// the same name would hide, since its tuple struct is a function too, as
/// the struct of named fields of a message, table or struct isn't
const RUST_ENUM: &[&str] = &["Err", "None", "Ok", "Some"];

/// The macros of the C standard library that a name can take, which a header
/// that C++'s generated code includes may define. C++ names the runtime and
/// the standard library in full, as `::tafla::` and `std::`, so nothing else
/// would clash. Platforms define more, such as POSIX's `EPERM` and `SIGHUP`.
const CPP: &[&str] = &[
    "BUFSIZ", "EDOM", "EILSEQ", "EOF", "ERANGE", "INFINITY", "NAN", "NULL", "SIGABRT", "SIGFPE",
    "SIGILL", "SIGINT", "SIGSEGV", "SIGTERM",
];

/// The names that Swift imports, the runtime's module and its types, the
/// types of the standard library that it names, which a struct of the same
/// name would hide, the protocols that its types conform to or suppress,
/// `Element`, which is `Array`'s own in the extension that reads an array of
/// structs, whatever a schema declares, and `Any` and `Self`, keywords. It
/// names `Swift.Range` in full instead, since a schema may well declare
/// `Range`, and so `Swift`, the standard library's module.
const SWIFT: &[&str] = &[
    "Alignment",
    "Any",
    "Array",
    "ArrayView",
    "Bool",
    "BuildError",
    "DecodeError",
    "Double",
    "Element",
    "Escapable",
    "Float",
    "Float16Bits",
    "Hashable",
    "Int",
    "Int16",
    "Int32",
    "Int64",
    "Int8",
    "RawRepresentable",
    "RawSpan",
    "Self",
    "Sendable",
    "String",
    "StringVector",
    "Swift",
    "TableLayout",
    "TableReader",
    "TableSizer",
    "TableWriter",
    "Tafla",
    "UInt16",
    "UInt32",
    "UInt64",
    "UInt8",
    "Vector",
];

/// The members that C#'s generated types declare beside their fields, which
/// a type of the same name can't declare: a struct's `Size`, `Write()`,
/// `Serialize()` and `SerializeArray()` and the members that a record
/// declares, `Equals()`, `GetHashCode()`, `ToString()` and `PrintMembers()`,
/// a versioned message's `FormatVersion` and `VersionOf()`, and the
/// `FirstVersion` of one that reads earlier versions, `To`, whose array's
/// view, `ToArray`, declares `ToArray()`, and `Enumerator`, which each view of
/// a vector or an array of structs nests, and which would hide a declaration
/// of that name within it. The `SerializeInto()`, `SerializeBorrowed()`,
/// `SerializeTo()` and `SerializeCounted()` of a message's fields would hide
/// its reader within them, whose `TableLayout` they name. C# names the runtime and the standard
/// library in full, from `global::`, so nothing else would clash.
const CSHARP: &[&str] = &[
    "Enumerator",
    "Equals",
    "FirstVersion",
    "FormatVersion",
    "GetHashCode",
    "PrintMembers",
    "Serialize",
    "SerializeArray",
    "SerializeBorrowed",
    "SerializeCounted",
    "SerializeInto",
    "SerializeTo",
    "Size",
    "To",
    "ToString",
    "VersionOf",
    "Write",
];

/// Each target's names, after the names of the targets that use them
const RESERVED: [(&[&str], &[&str]); 7] = [
    (&["TypeScript", "JavaScript"], TYPESCRIPT),
    (&["Python"], PYTHON),
    (&["Java"], JAVA),
    (&["Rust"], RUST),
    (&["C++"], CPP),
    (&["Swift"], SWIFT),
    (&["C#"], CSHARP),
];

/// What a schema declares by a name, which decides the names that it can't
/// take
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Declared {
    /// A message, table or struct
    Definition,
    Enum,
}

/// The targets whose generated code uses `name`, which a declaration of
/// `declared` can't take, in the order that the README lists them, and then
/// Rust for a name that only an enum can't take
pub fn targets_using(name: &str, declared: Declared) -> Vec<&'static str> {
    let enum_names = (declared == Declared::Enum).then_some((&["Rust"][..], RUST_ENUM));

    RESERVED
        .into_iter()
        .chain(enum_names)
        .filter(|(_, names)| names.contains(&name))
        .flat_map(|(targets, _)| targets.iter().copied())
        .collect()
}

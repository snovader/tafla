//! Go reads an array of structs in place, and writes it as a copy of its
//! memory, only where its Go struct lies in memory as its bytes do on every
//! platform, so that it has no padding: each scalar at a multiple of its
//! size, which is its alignment but for 64-bit scalars on 32-bit platforms,
//! each struct within it lying so too, at a multiple of its alignment, and
//! its size a multiple of its alignment, with no bool, nor a float16, which
//! is a float32 in Go. The example schemas' structs lie at offsets of 4 bytes
//! or less, so these cover the others.

use tafla_gen::{Options, Target, compile};

const SCHEMA: &str = "\
message Arrays {
    aligned: [Aligned];
    wide_after_narrow: [WideAfterNarrow];
    padded: [Padded];
    flag: [Flag];
    nested: [Nested];
    odd_within: [OddWithin];
    padded_within: [PaddedWithin];
    single_bytes: [SingleBytes];
    halves: [Halves];
}

/// At 0, 8, 12, 14 and 15
struct Aligned {
    a: float64;
    b: uint32;
    c: uint16;
    d: int8;
    e: uint8;
}

/// A uint64 at 4, where 64-bit platforms would pad it to 8
struct WideAfterNarrow {
    a: uint32;
    b: uint64;
}

/// 6 bytes aligned to 4, which Go would pad to 8
struct Padded {
    a: uint32;
    b: uint16;
}

struct Flag {
    a: uint8;
    b: bool;
}

/// A struct of uint16s at 2, a multiple of its alignment
struct Nested {
    a: uint16;
    pair: Pair;
}

struct Pair {
    x: uint16;
    y: uint16;
}

/// Odd, aligned to 2, at 1
struct OddWithin {
    a: uint8;
    odd: Odd;
}

struct Odd {
    a: uint8;
    b: uint16;
}

/// Its scalars lie at 0, 4 and 6, each a multiple of its size, and its 8
/// bytes are a multiple of its alignment, but Go pads the Padded within it
/// to 8
struct PaddedWithin {
    padded: Padded;
    c: uint16;
}

/// float16s at 0 and 2, which Go holds as float32s
struct Halves {
    a: float16;
    b: float16;
}

/// Single bytes, aligned to 1
struct SingleBytes {
    a: int8;
    b: uint8;
    c: uint8;
}
";

/// The statement that the generated `<Struct>Array.AsSlice()` returns
fn as_slice_returns(go: &str, structure: &str) -> String {
    let declaration = format!("func (v {structure}Array) AsSlice() ([]{structure}, bool) {{\n");
    let start = go.find(&declaration).expect("AsSlice() is declared") + declaration.len();
    let end = start + go[start..].find('\n').unwrap();

    go[start..end].trim().to_owned()
}

/// Whether the generated writer copies the memory of the array in the field
/// `field` where the host is little-endian, rather than only writing each of
/// its structs, which every writer can: the copy is the condition of the
/// loop that writes them, on the line before it
fn copies(go: &str, field: &str) -> bool {
    let write = go
        .find(&format!("f.{field}[item].put(structs[item*"))
        .unwrap_or_else(|| panic!("{field} is written struct by struct on a big-endian host"));
    // From the line of the write, which ends at its indentation, upwards
    let mut before = go[..write].lines().rev().skip(1).map(str::trim);

    let each = format!("for item := range f.{field} {{");
    assert_eq!(before.next(), Some(each.as_str()), "{field}");

    let copy = format!("if !tafla.CopyStructs(structs, f.{field}) {{");
    before.next() == Some(copy.as_str())
}

#[test]
fn go_reads_in_place_and_copies_an_array_only_where_its_struct_lies_as_its_bytes() {
    let files = compile("in_place.tafla", SCHEMA, Target::Go, &Options::default()).unwrap();
    let go: String = files.into_iter().map(|file| file.contents).collect();

    for structure in ["Aligned", "Nested", "SingleBytes"] {
        assert_eq!(
            as_slice_returns(&go, structure),
            format!("return tafla.StructsInPlace[{structure}](v.bytes)"),
            "{structure}"
        );
        // Each array's field is named after its struct
        assert!(copies(&go, structure), "{structure}");
    }
    for structure in [
        "WideAfterNarrow",
        "Padded",
        "Flag",
        "OddWithin",
        "PaddedWithin",
        "Halves",
    ] {
        assert_eq!(
            as_slice_returns(&go, structure),
            "return nil, false",
            "{structure}"
        );
        assert!(!copies(&go, structure), "{structure}");
    }
}

/// An enum is a Go type of its integer type, which lies in memory as the
/// integer does, so an array of a struct of enums is read in place and
/// copied where one of their integer types would be
const ENUMS: &str = "\
message Arrays {
    aligned: [Aligned];
    odd: [Odd];
}

/// At 0, 4, 6 and 7
struct Aligned {
    wide: Wide;
    narrow: Narrow;
    single: Single;
    pair: Pair;
}

struct Pair {
    single: Single;
}

/// A Narrow at 1
struct Odd {
    single: Single;
    narrow: Narrow;
}

enum Wide: uint32 {
    one = 1;
}

enum Narrow: int16 {
    one = 1;
}

enum Single: uint8 {
    one = 1;
}
";

#[test]
fn go_reads_and_copies_an_array_of_a_struct_of_enums_as_one_of_their_integer_types() {
    let files = compile("in_place.tafla", ENUMS, Target::Go, &Options::default()).unwrap();
    let go: String = files.into_iter().map(|file| file.contents).collect();

    assert_eq!(
        as_slice_returns(&go, "Aligned"),
        "return tafla.StructsInPlace[Aligned](v.bytes)"
    );
    assert!(copies(&go, "Aligned"));
    assert_eq!(as_slice_returns(&go, "Odd"), "return nil, false");
    assert!(!copies(&go, "Odd"));
}

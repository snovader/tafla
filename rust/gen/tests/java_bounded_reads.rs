//! Java reads a struct straight from the reader's bytes, `X.read(bytes,
//! position)`, which checks the read against the bytes' end. A reader that a
//! vector item of another offset type bounds ends before the bytes do, so
//! only the tables that such a reader may read check their structs against
//! its end, with `structOffset()`: the items of a vector whose table has
//! another offset type, and the tables nested in those items. Every other
//! table, and so every table of a schema of `uint32` offsets alone, keeps the
//! read without that check, and gets none of the calls that read a table of
//! another offset type.

use tafla_gen::{Options, Target, compile};

const SCHEMA: &str = "\
/// The default offsets throughout
message Plain {
    mark: Mark;
    child: Child;
    children: [Child];
}

table Child {
    mark: Mark;
}

message Narrow (offset_type: uint16) {
    mark: Mark;
    items: [Item];
    same: [Same];
    held: Held;
}

/// An item of another offset type than its vector's table
table Item (offset_type: uint8) {
    mark: Mark;
    inner: Inner;
    wide: Wide;
}

/// Read in place within an item
table Inner (offset_type: uint8) {
    mark: Mark;
}

/// Of another offset type again, within an item
table Wide {
    mark: Mark;
    leaves: [Leaf];
}

/// An item read in place, in a vector that lies within an item
table Leaf {
    mark: Mark;
}

/// An item of its vector's table's offset type, read in place
table Same (offset_type: uint16) {
    mark: Mark;
}

/// A table field of another offset type, which reads as far as its parent
table Held (offset_type: uint8) {
    mark: Mark;
}

struct Mark {
    x: float32;
}
";

/// The calls that only code for a table of another offset type than its
/// parent's makes
const NESTED_OFFSET_TYPE_CALLS: [&str; 6] = [
    "OFFSET_TYPE",
    "withOffsetType",
    "forVectorItem",
    "getVectorItemRange",
    "endTableWithOffsetType",
    "structOffset",
];

/// The generated class `name`
fn class(files: &[tafla_gen::GeneratedFile], name: &str) -> String {
    let path = format!("/{name}.java");
    let file = files
        .iter()
        .find(|file| file.path.ends_with(&path))
        .unwrap_or_else(|| panic!("{name}.java is generated"));

    file.contents.clone()
}

/// The statement of the getter `mark()` of the generated class
fn mark_getter(java: &str) -> &str {
    let declaration = "public Mark mark() {\n";
    let start = java.find(declaration).expect("mark() is declared") + declaration.len();
    let end = start + java[start..].find(";\n").unwrap() + 1;

    java[start..end].trim()
}

#[test]
fn java_checks_a_struct_against_the_readers_end_only_within_a_bounded_item() {
    let files = compile("bounded.tafla", SCHEMA, Target::Java, &Options::default()).unwrap();

    for (name, offset) in [
        ("Plain", "reader.rootOffset(0)"),
        ("Child", "reader.fieldOffset(position, 0)"),
        ("Narrow", "reader.rootOffset(0)"),
        ("Same", "reader.fieldOffset(position, 0)"),
        ("Held", "reader.fieldOffset(position, 0)"),
    ] {
        let java = class(&files, name);

        assert_eq!(
            mark_getter(&java),
            format!("return Mark.read(reader.bytes(), {offset});"),
            "{name}"
        );
        assert!(!java.contains("structOffset"), "{name}");
    }

    for name in ["Item", "Inner", "Wide", "Leaf"] {
        let java = class(&files, name);

        // The same read, of a position that the reader checked, on lines of its own
        let getter = mark_getter(&java);
        let read: Vec<&str> = getter.lines().map(str::trim).collect();

        assert_eq!(
            read,
            [
                "return Mark.read(",
                "reader.bytes(),",
                "reader.structOffset(reader.fieldOffset(position, 0), Mark.SIZE)",
                ");"
            ],
            "{name}"
        );
    }
}

#[test]
fn java_reads_tables_of_the_default_offsets_alone_as_it_did_without_nested_offset_types() {
    let files = compile("bounded.tafla", SCHEMA, Target::Java, &Options::default()).unwrap();

    for name in ["Plain", "Child", "ChildVector"] {
        let java = class(&files, name);

        for call in NESTED_OFFSET_TYPE_CALLS {
            assert!(!java.contains(call), "{name} has {call}");
        }
    }

    let plain = class(&files, "Plain");
    assert!(plain.contains("return new Child(reader, reader.rootOffset(1));"));
    let children = class(&files, "ChildVector");
    assert!(
        children.contains(
            "return new Child(reader, reader.getVectorItemOffset(position, size, index));"
        )
    );
}

#[test]
fn java_bounds_only_the_items_of_another_offset_type_than_their_vectors_table() {
    let files = compile("bounded.tafla", SCHEMA, Target::Java, &Options::default()).unwrap();

    let items = class(&files, "ItemVector");
    assert!(items.contains("var range = reader.getVectorItemRange(position, size, index);"));
    assert!(
        items
            .contains("return new Item(reader.forVectorItem(Item.OFFSET_TYPE, end), (int) range);")
    );
    assert!(
        items.contains("return new Item(reader.forVectorItem(Item.OFFSET_TYPE, start), item);")
    );

    for name in ["SameVector", "LeafVector"] {
        let java = class(&files, name);

        assert!(!java.contains("forVectorItem"), "{name}");
        assert!(!java.contains("getVectorItemRange"), "{name}");
    }

    // A table field of another offset type reads as far as its parent does
    let narrow = class(&files, "Narrow");
    assert!(narrow.contains(
        "return new Held(reader.withOffsetType(Held.OFFSET_TYPE), reader.rootOffset(3));"
    ));
    let item = class(&files, "Item");
    assert!(item.contains("return new Inner(reader, reader.fieldOffset(position, 1));"));
    assert!(item.contains(
        "return new Wide(reader.withOffsetType(Wide.OFFSET_TYPE), reader.fieldOffset(position, 2));"
    ));
}

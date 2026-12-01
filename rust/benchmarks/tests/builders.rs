//! Checks that every way of writing each of the builders suite's shapes
//! writes the same table, of the size that the other languages' suites
//! write, and that it reads back as the shape, the long vector included

use tafla_benchmarks::builders::{
    self, Chain, Shape, chains, nestings, string_items, trees, uint32_items,
};

fn check<S: Shape>(shape: &S) {
    builders::check(shape).unwrap_or_else(|error| panic!("{error}"));
}

/// The shapes' names, in the order that the suite times them, and whether
/// only a long run times them
fn names_and_lengths() -> Vec<(String, bool)> {
    let mut shapes = Vec::new();
    shapes.extend(chains().iter().map(|s| (s.name().to_owned(), s.is_long())));
    shapes.extend(trees().iter().map(|s| (s.name().to_owned(), s.is_long())));
    let (uint32s, strings) = (uint32_items(), string_items());
    shapes.push((uint32s.name().to_owned(), uint32s.is_long()));
    shapes.push((strings.name().to_owned(), strings.is_long()));
    shapes.extend(
        nestings()
            .iter()
            .map(|s| (s.name().to_owned(), s.is_long())),
    );

    shapes
}

#[test]
fn shapes_are_the_other_languages() {
    let expected = [
        ("chain of 10", false),
        ("chain of 200", false),
        ("chain of 400", false),
        ("deep tree (depth 12, fanout 2)", false),
        ("wide tree (depth 4, fanout 10)", false),
        ("vector of 100,000 tables of a uint32", true),
        ("vector of 5,000 tables of a string", false),
        ("padded nesting of depth 1", false),
        ("padded nesting of depth 10", false),
        ("padded nesting of depth 100", false),
        ("padded nesting of depth 400", false),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|&(name, long)| (name.to_owned(), long))
        .collect();

    assert_eq!(names_and_lengths(), expected);
}

/// The byte length of the table that `shape`'s first way writes, which
/// every way writes, as the tests below check
fn size<S: Shape>(shape: &S) -> (String, usize) {
    let bytes = (S::VARIANTS[0].write)(shape).unwrap();

    (shape.name().to_owned(), bytes.len())
}

#[test]
fn shapes_write_the_other_languages_sizes() {
    let mut sizes = Vec::new();
    sizes.extend(chains().iter().map(size));
    sizes.extend(trees().iter().map(size));
    sizes.push(size(&uint32_items()));
    sizes.push(size(&string_items()));
    sizes.extend(nestings().iter().map(size));

    let expected = [
        ("chain of 10", 1_228),
        ("chain of 200", 22_508),
        ("chain of 400", 44_908),
        ("deep tree (depth 12, fanout 2)", 294_888),
        ("wide tree (depth 4, fanout 10)", 542_216),
        ("vector of 100,000 tables of a uint32", 1_200_008),
        ("vector of 5,000 tables of a string", 1_600_008),
        ("padded nesting of depth 1", 104_080),
        ("padded nesting of depth 10", 104_224),
        ("padded nesting of depth 100", 105_664),
        ("padded nesting of depth 400", 110_464),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|&(name, size)| (name.to_owned(), size))
        .collect();

    assert_eq!(sizes, expected);
}

#[test]
fn chains_write_the_same_table_every_way() {
    chains().iter().for_each(check);
}

#[test]
fn trees_write_the_same_table_every_way() {
    trees().iter().for_each(check);
}

#[test]
fn vectors_write_the_same_table_every_way() {
    check(&uint32_items());
    check(&string_items());
}

#[test]
fn nestings_write_the_same_table_every_way() {
    nestings().iter().for_each(check);
}

#[test]
fn check_rejects_a_table_of_another_shape() {
    let [short, long, ..] = &chains()[..] else {
        panic!("There are chains of two lengths");
    };
    let bytes = (Chain::VARIANTS[0].write)(short).unwrap();

    assert!(long.read(&bytes).is_err());
}

#[test]
fn a_chain_rejects_a_longer_chain() {
    let short = &chains()[0];
    let long = Chain {
        name: "chain of 11".to_owned(),
        depth: short.depth + 1,
        value: short.value.clone(),
    };
    let bytes = (Chain::VARIANTS[0].write)(&long).unwrap();

    long.read(&bytes).unwrap();
    assert!(short.read(&bytes).is_err());
}

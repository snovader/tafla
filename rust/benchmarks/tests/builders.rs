//! Checks that every way of writing each of the builders suite's shapes
//! writes the same table, and that it reads back as the shape, the long
//! shapes included

use tafla_benchmarks::builders::{
    self, Chain, Shape, chains, nestings, string_items, trees, uint32_items,
};

/// The deepest shapes nest 2,000 tables, which an unoptimized build writes
/// and drops in recursive calls deeper than a test thread's 2 MiB stack
const STACK_SIZE: usize = 64 << 20;

/// Runs `test` on a thread with room for the deepest shapes
fn with_deep_stack(test: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(test)
        .unwrap()
        .join()
        .unwrap();
}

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
        ("chain of 2,000", true),
        ("deep tree (depth 12, fanout 2)", false),
        ("wide tree (depth 4, fanout 10)", false),
        ("vector of 100,000 tables of a uint32", true),
        ("vector of 5,000 tables of a string", false),
        ("padded nesting of depth 1", false),
        ("padded nesting of depth 10", false),
        ("padded nesting of depth 100", false),
        ("padded nesting of depth 1,000", true),
    ];
    let expected: Vec<_> = expected
        .iter()
        .map(|&(name, long)| (name.to_owned(), long))
        .collect();

    assert_eq!(names_and_lengths(), expected);
}

#[test]
fn chains_write_the_same_table_every_way() {
    with_deep_stack(|| chains().iter().for_each(check));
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
    with_deep_stack(|| nestings().iter().for_each(check));
}

#[test]
fn check_rejects_a_table_of_another_shape() {
    let [short, long, ..] = &chains()[..] else {
        panic!("There are chains of two lengths");
    };
    let bytes = (Chain::VARIANTS[0].write)(short).unwrap();

    assert!(long.read(&bytes).is_err());
}

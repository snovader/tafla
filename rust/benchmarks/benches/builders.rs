//! Times how `TableBuilder` writes tables nested in one another, from
//! builders of their own and in place, as README.md describes. Its results
//! go to `criterion-builders` in the target directory, apart from the
//! comparison's, and `cargo run --bin report -- target/criterion-builders`
//! prints each benchmark's fastest sample.
//!
//! Each group times every way of writing its shape, and then the builders'
//! way again, as an A/A pair of the same code. `BUILDERS_LONG=1` times the
//! long shape too, the vector of 100,000 tables. `BUILDERS_REVERSE=1` runs
//! each group's ways in reverse order, so that rounds saved with
//! `--save-baseline` alternate it.

use std::env;
use std::hint::black_box;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use tafla_benchmarks::builders::{
    self, BUILDERS, Shape, Variant, chains, float64_arrays, int16_arrays, large_items, nestings,
    padded_document, rejected_vector, short_string_fields, small_items, string_fields,
    string_items, trees, uint8_arrays, uint32_fields, uint32_items,
};
use tafla_benchmarks::codec::Error;
use tafla_benchmarks::results::criterion_directory;

criterion_group! {
    name = benches;
    // As the comparison's: 50 samples over a second, after a warm-up of
    // half a second. Criterion's automatic sampling grows the samples
    // linearly where a call is short enough, and gives every sample the
    // same number of calls where it isn't, as for the long shape's calls of
    // several milliseconds, whose samples can take longer than a second
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(1))
        .sample_size(50)
        .nresamples(1000)
        .output_directory(&criterion_directory("criterion-builders"));
    targets = shapes
}

criterion_main!(benches);

/// What a run times, from the environment
#[derive(Clone, Copy)]
struct Options {
    long: bool,
    reverse: bool,
}

/// Times every shape, in the order that results list them
fn shapes(criterion: &mut Criterion) {
    let options = Options {
        long: is_set("BUILDERS_LONG"),
        reverse: is_set("BUILDERS_REVERSE"),
    };

    for shape in chains() {
        time(criterion, &shape, options);
    }
    for shape in trees() {
        time(criterion, &shape, options);
    }
    time(criterion, &uint32_items(), options);
    time(criterion, &string_items(), options);
    for shape in nestings() {
        time(criterion, &shape, options);
    }

    for shape in uint8_arrays() {
        time(criterion, &shape, options);
    }
    time(criterion, &int16_arrays(), options);
    time(criterion, &float64_arrays(), options);
    for shape in string_fields() {
        time(criterion, &shape, options);
    }
    time(criterion, &padded_document(), options);
    for shape in short_string_fields() {
        time(criterion, &shape, options);
    }
    time(criterion, &small_items(), options);
    time(criterion, &large_items(), options);
    time(criterion, &uint32_fields(), options);
    time(criterion, &rejected_vector(), options);
}

/// The builders' way, timed again: an A/A pair that shows the harness's
/// noise between two timings of the same code. Every way runs in the same
/// loop, through a function pointer, so the pair doesn't show what a loop's
/// address adds to a time.
const BUILDERS_AA: &str = "builders A/A";

/// Times each way of writing `shape`, and the builders' way again, after
/// checking that they all write the same table, unless it's long and the
/// run isn't
fn time<S: Shape>(criterion: &mut Criterion, shape: &S, options: Options) {
    if shape.is_long() && !options.long {
        return;
    }
    checked(builders::check(shape));

    let builders = S::VARIANTS
        .iter()
        .find(|variant| variant.name == BUILDERS)
        .expect("Every shape is written with builders");
    let again = Variant {
        name: BUILDERS_AA,
        write: builders.write,
    };

    let mut variants: Vec<_> = S::VARIANTS.iter().collect();
    variants.push(&again);
    if options.reverse {
        variants.reverse();
    }

    let mut group = criterion.benchmark_group(shape.name());
    for variant in variants {
        group.bench_function(variant.name, |bencher| {
            bencher.iter(|| (variant.write)(black_box(shape)));
        });
    }
    group.finish();
}

/// Whether the environment variable `name` is `1`
fn is_set(name: &str) -> bool {
    env::var_os(name).is_some_and(|value| value == "1")
}

/// Stops the benchmarks before timing a shape that failed its check
fn checked<T>(result: Result<T, Error>) -> T {
    result.unwrap_or_else(|error| panic!("{error}"))
}

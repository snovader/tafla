//! Times how `TableBuilder` writes tables nested in one another, from
//! builders of their own and in place, as README.md describes. Its results
//! go to `criterion-builders` in the target directory, apart from the
//! comparison's, and `cargo run --bin report -- target/criterion-builders`
//! prints each benchmark's fastest sample.
//!
//! `BUILDERS_LONG=1` times the long shapes too: the chain of 2,000 tables,
//! the vector of 100,000 tables, and the nesting of depth 1,000.
//! `BUILDERS_REVERSE=1` runs each group's ways in reverse order, so that
//! rounds saved with `--save-baseline` alternate it.

use std::env;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use tafla_benchmarks::builders::{
    self, Shape, chains, nestings, string_items, trees, uint32_items,
};
use tafla_benchmarks::codec::Error;

criterion_group! {
    name = benches;
    // As the comparison's: 50 samples over a second, which grow linearly
    // from about a millisecond, after a warm-up of half a second
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(1))
        .sample_size(50)
        .nresamples(1000)
        .output_directory(&output_directory());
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
}

/// Times each way of writing `shape`, after checking that they all write
/// the same table, unless it's long and the run isn't
fn time<S: Shape>(criterion: &mut Criterion, shape: &S, options: Options) {
    if shape.is_long() && !options.long {
        return;
    }
    checked(builders::check(shape));

    let mut variants: Vec<_> = S::VARIANTS.iter().collect();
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

/// Where Criterion writes the suite's results: `$CRITERION_HOME`, as it
/// writes the comparison's, or else `criterion-builders` in the target
/// directory, so that the report reads them apart from the comparison's
fn output_directory() -> PathBuf {
    if let Some(home) = env::var_os("CRITERION_HOME") {
        return PathBuf::from(home);
    }

    env::var_os("CARGO_TARGET_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../target"),
            PathBuf::from,
        )
        .join("criterion-builders")
}

/// Stops the benchmarks before timing a shape that failed its check
fn checked<T>(result: Result<T, Error>) -> T {
    result.unwrap_or_else(|error| panic!("{error}"))
}

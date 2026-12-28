//! Times how tafla-gen's code writes vectors of 100 small items of narrow
//! offsets, of 16 and of 32 bytes, as the packed words that it generates and
//! field by field, as it generates them without packing, as README.md
//! describes. Its results go to `criterion-packed-items` in the target
//! directory, apart from the comparison's, and
//! `cargo run --bin report -- target/criterion-packed-items` prints each
//! benchmark's fastest sample.

use std::hint::black_box;
use std::time::Duration;

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, Criterion, criterion_group, criterion_main};
use tafla_benchmarks::codec::Error;
use tafla_benchmarks::for_each_item_codec;
use tafla_benchmarks::packed_items::{self, ITEMS, ItemCodec, large_items, small_items};
use tafla_benchmarks::results::criterion_directory;

type Group<'a> = BenchmarkGroup<'a, WallTime>;

criterion_group! {
    name = benches;
    // As the comparison's: 50 samples over a second, which grow linearly
    // from about a millisecond, after a warm-up of half a second
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(1))
        .sample_size(50)
        .nresamples(1000)
        .output_directory(&criterion_directory("criterion-packed-items"));
    targets = items
}

criterion_main!(benches);

/// Writes each vector and reads every item of it, with each way, after
/// checking that it reads back what it wrote, in the bytes that the code
/// without packing writes
fn items(criterion: &mut Criterion) {
    let count = u16::try_from(ITEMS).expect("the vectors hold 100 items");
    let small = small_items(count);
    let large = large_items(count);
    for_each_item_codec!(|codec, _name| checked(packed_items::check(codec, &small, &large)));

    let name = format!("vector of {ITEMS} packed items of 16 bytes");
    group(criterion, &format!("{name}: serialize"), |group| {
        for_each_item_codec!(|codec, name| {
            group.bench_function(name, |bencher| {
                bencher.iter(|| codec.serialize_small(black_box(&small)));
            });
        });
    });
    group(criterion, &format!("{name}: deserialize"), |group| {
        for_each_item_codec!(|codec, name| {
            let bytes = checked(codec.serialize_small(&small));
            group.bench_function(name, |bencher| {
                bencher.iter(|| codec.deserialize_small(black_box(&bytes)));
            });
        });
    });

    let name = format!("vector of {ITEMS} packed items of 32 bytes");
    group(criterion, &format!("{name}: serialize"), |group| {
        for_each_item_codec!(|codec, name| {
            group.bench_function(name, |bencher| {
                bencher.iter(|| codec.serialize_large(black_box(&large)));
            });
        });
    });
    group(criterion, &format!("{name}: deserialize"), |group| {
        for_each_item_codec!(|codec, name| {
            let bytes = checked(codec.serialize_large(&large));
            group.bench_function(name, |bencher| {
                bencher.iter(|| codec.deserialize_large(black_box(&bytes)));
            });
        });
    });
}

/// Runs a group of benchmarks, which `add` adds a way at a time, so that the
/// ways run one after another
fn group(criterion: &mut Criterion, name: &str, add: impl FnOnce(&mut Group<'_>)) {
    let mut group = criterion.benchmark_group(name);
    add(&mut group);
    group.finish();
}

/// The value of a result, or a panic with its error, which ends the run
/// before anything is timed
fn checked<T>(result: Result<T, Error>) -> T {
    result.unwrap_or_else(|error| panic!("{error}"))
}

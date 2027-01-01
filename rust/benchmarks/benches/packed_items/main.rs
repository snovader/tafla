//! Times the same narrow vectors with and without word packing.
//! `PACKED_ITEMS_UNPACKED_FIRST=1` swaps the first two timings of each
//! group. The last repeats the packed code as an A/A control.

mod items;

use std::env;
use std::hint::black_box;
use std::time::Duration;

use criterion::{Bencher, Criterion, criterion_group, criterion_main};
use items::{Packed, PairListShape, Unpacked};
use tafla_benchmarks::codec::{Codec, Workload};
use tafla_benchmarks::results::criterion_directory;
use tafla_benchmarks::workloads::{self, LIST_ITEMS, NarrowListShape, Shape};

criterion_group! {
    name = benches;
    // The comparison's configuration, as `benches/comparison.rs` explains it
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(1))
        .sample_size(50)
        .nresamples(1000)
        .output_directory(&criterion_directory("criterion-packed-items"));
    targets = vectors
}

criterion_main!(benches);

fn vectors(criterion: &mut Criterion) {
    let list = workloads::list(LIST_ITEMS);
    let pairs = items::pairs(&list);
    items::check::<PairListShape>(&pairs).unwrap();
    items::check::<NarrowListShape>(&list).unwrap();

    measure::<PairListShape>(criterion, 12, &pairs);
    measure::<NarrowListShape>(criterion, 16, &list);
}

fn measure<S: Shape>(criterion: &mut Criterion, size: usize, input: &S::Value<'_>)
where
    Packed: Workload<S>,
    Unpacked: Workload<S>,
{
    let name = format!("vector of {LIST_ITEMS} packed items of {size} bytes");
    group(
        criterion,
        &format!("{name}: serialize"),
        |b| b.iter(|| Packed.serialize(black_box(input))),
        |b| b.iter(|| Unpacked.serialize(black_box(input))),
    );

    // Both codecs read the same bytes. Only the writers differ.
    let bytes = Packed.serialize(input).unwrap();
    let bytes = bytes.as_ref();
    group(
        criterion,
        &format!("{name}: deserialize"),
        |b| b.iter(|| Packed.deserialize(black_box(bytes))),
        |b| b.iter(|| Unpacked.deserialize(black_box(bytes))),
    );
}

fn group(
    criterion: &mut Criterion,
    name: &str,
    packed: impl Fn(&mut Bencher<'_>),
    unpacked: impl Fn(&mut Bencher<'_>),
) {
    let mut group = criterion.benchmark_group(name);
    if env::var_os("PACKED_ITEMS_UNPACKED_FIRST").is_some_and(|value| value == "1") {
        group.bench_function(Unpacked::NAME, unpacked);
        group.bench_function(Packed::NAME, &packed);
    } else {
        group.bench_function(Packed::NAME, &packed);
        group.bench_function(Unpacked::NAME, unpacked);
    }
    group.bench_function("tafla-gen packed A/A", &packed);
    group.finish();
}

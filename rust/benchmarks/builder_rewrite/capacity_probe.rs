// Times what the comparison suite's capacity costs, apart: the estimate,
// the allocation of each size, and the codecs' writes with a capacity
// computed, given, or none, for the rows that got slower with it: tafla's
// tables of 16 short strings, and tafla's and rkyv's vector of 100 items.
// Each variant runs in a loop of its own, in groups whose variants rotate
// and reverse every other round, after warm-up rounds, and it prints each
// one's fastest and median round. Options: `--rounds` (30), `--warm-up` (5)
// and `--sample-ms` (10).
//
// `capacity_trace` includes this file with a global allocator that notes
// each allocation, and with `--trace` prints the sizes that each write
// allocates and the size class that macOS's `malloc()` gives each size.
// These are comments rather than a module's documentation so that it can.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rkyv::api::high::to_bytes_in;
use rkyv::rancor;
use rkyv::util::AlignedVec;
use tafla::{BuildError, InPlaceTable, TableBuilder, TableLayout};
use tafla_benchmarks::codec::Workload;
use tafla_benchmarks::codecs::{Rkyv, Tafla};
use tafla_benchmarks::string_workloads::{self, COUNT, Strings, StringsShape};
use tafla_benchmarks::workloads::{self, Item, LIST_ITEMS, List, ListShape, SAMPLE, Sample, SampleShape, Shape};

static TRACING: AtomicBool = AtomicBool::new(false);
static TRACE: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[allow(dead_code)]
struct Tracing;

#[allow(dead_code)]
fn note(entry: impl FnOnce() -> String) {
    if TRACING.load(Ordering::Relaxed) {
        TRACING.store(false, Ordering::Relaxed);
        TRACE.lock().unwrap().push(entry());
        TRACING.store(true, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for Tracing {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(|| format!("alloc {}", layout.size()));
        unsafe { System.alloc(layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(|| format!("realloc {}→{}", layout.size(), new_size));
        unsafe { System.realloc(pointer, layout, new_size) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        note(|| format!("free {}", layout.size()));
        unsafe { System.dealloc(pointer, layout) }
    }
}

// The writes, each compiled on its own

#[inline(never)]
fn strings_new(input: &Strings<'_>) -> Result<Vec<u8>, BuildError> {
    let mut builder = TableBuilder::new(COUNT, TableLayout::DEFAULT)?;
    for string in &input.items {
        builder.set_str(string.as_ref())?;
    }
    builder.into_bytes()
}

#[inline(never)]
fn strings_estimated(input: &Strings<'_>) -> Result<Vec<u8>, BuildError> {
    let buffer = Vec::with_capacity(StringsShape::capacity(input));
    let mut builder = TableBuilder::with_buffer(buffer, COUNT, TableLayout::DEFAULT)?;
    for string in &input.items {
        builder.set_str(string.as_ref())?;
    }
    builder.into_bytes()
}

#[inline(never)]
fn strings_given(input: &Strings<'_>, capacity: usize) -> Result<Vec<u8>, BuildError> {
    let buffer = Vec::with_capacity(capacity);
    let mut builder = TableBuilder::with_buffer(buffer, COUNT, TableLayout::DEFAULT)?;
    for string in &input.items {
        builder.set_str(string.as_ref())?;
    }
    builder.into_bytes()
}

#[inline(never)]
fn strings_new_copy(input: &Strings<'_>) -> Result<Vec<u8>, BuildError> {
    let mut builder = TableBuilder::new(COUNT, TableLayout::DEFAULT)?;
    for string in &input.items {
        builder.set_str(string.as_ref())?;
    }
    builder.into_bytes()
}

#[inline(never)]
fn strings_estimated_copy(input: &Strings<'_>) -> Result<Vec<u8>, BuildError> {
    let buffer = Vec::with_capacity(StringsShape::capacity(input));
    let mut builder = TableBuilder::with_buffer(buffer, COUNT, TableLayout::DEFAULT)?;
    for string in &input.items {
        builder.set_str(string.as_ref())?;
    }
    builder.into_bytes()
}

/// An estimate that reads the first string's length alone
#[inline(never)]
fn strings_estimated_from_first(input: &Strings<'_>) -> Result<Vec<u8>, BuildError> {
    let buffer = Vec::with_capacity(128 + COUNT * (input.items[0].len() + 16));
    let mut builder = TableBuilder::with_buffer(buffer, COUNT, TableLayout::DEFAULT)?;
    for string in &input.items {
        builder.set_str(string.as_ref())?;
    }
    builder.into_bytes()
}

#[inline(never)]
fn strings_estimate(input: &Strings<'_>) -> usize {
    StringsShape::capacity(input)
}

#[inline(never)]
fn allocate(capacity: usize) -> Vec<u8> {
    Vec::with_capacity(capacity)
}

#[inline(never)]
fn allocate_aligned(capacity: usize) -> AlignedVec {
    AlignedVec::with_capacity(capacity)
}

fn set_item(table: &mut InPlaceTable<'_>, item: &Item) -> Result<(), BuildError> {
    table.set_f32(item.value)?;
    table.set_table_with(2, |pair| {
        pair.set_f32(item.first)?;
        pair.set_f32(item.second)
    })
}

#[inline(never)]
fn list_new(input: &List) -> Result<Vec<u8>, BuildError> {
    let items = &input.items;
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
    builder.set_vector_with(items.len(), 2, |index, item| set_item(item, &items[index]))?;
    builder.into_bytes()
}

#[inline(never)]
fn list_new_copy(input: &List) -> Result<Vec<u8>, BuildError> {
    let items = &input.items;
    let mut builder = TableBuilder::new(1, TableLayout::DEFAULT)?;
    builder.set_vector_with(items.len(), 2, |index, item| set_item(item, &items[index]))?;
    builder.into_bytes()
}

#[inline(never)]
fn list_given(input: &List, capacity: usize) -> Result<Vec<u8>, BuildError> {
    let items = &input.items;
    let mut builder = TableBuilder::with_buffer(Vec::with_capacity(capacity), 1, TableLayout::DEFAULT)?;
    builder.set_vector_with(items.len(), 2, |index, item| set_item(item, &items[index]))?;
    builder.into_bytes()
}

#[inline(never)]
fn list_codec(input: &List) -> Vec<u8> {
    <Tafla as Workload<ListShape>>::serialize(Tafla, input).unwrap()
}

#[inline(never)]
fn rkyv_list_default(input: &List) -> AlignedVec {
    rkyv::to_bytes::<rancor::Error>(input).unwrap()
}

#[inline(never)]
fn rkyv_list_default_copy(input: &List) -> AlignedVec {
    rkyv::to_bytes::<rancor::Error>(input).unwrap()
}

#[inline(never)]
fn rkyv_list_given(input: &List, capacity: usize) -> AlignedVec {
    to_bytes_in::<_, rancor::Error>(input, AlignedVec::with_capacity(capacity)).unwrap()
}

#[inline(never)]
fn rkyv_list_codec(input: &List) -> AlignedVec {
    <Rkyv as Workload<ListShape>>::serialize(Rkyv, input).unwrap()
}

#[inline(never)]
fn rkyv_sample_default(input: &Sample) -> AlignedVec {
    rkyv::to_bytes::<rancor::Error>(input).unwrap()
}

#[inline(never)]
fn rkyv_sample_given(input: &Sample, capacity: usize) -> AlignedVec {
    to_bytes_in::<_, rancor::Error>(input, AlignedVec::with_capacity(capacity)).unwrap()
}

// Timing

type Loop = Box<dyn FnMut(u64) -> Duration>;

struct Timer {
    group: String,
    name: String,
    run: Loop,
    iterations: u64,
    times: Vec<f64>,
}

fn timer<T, F>(group: &str, name: String, call: F) -> Timer
where
    F: Fn() -> T + 'static,
{
    Timer {
        group: group.to_owned(),
        name,
        run: Box::new(move |iterations| {
            let start = Instant::now();
            for _ in 0..iterations {
                black_box(call());
            }
            start.elapsed()
        }),
        iterations: 0,
        times: Vec::new(),
    }
}

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

fn timers() -> Vec<Timer> {
    let mut timers = Vec::new();

    let shapes = ["empty", "8 chars of ASCII", "16 chars of ASCII", "8 chars of 3 bytes", "64 chars of ASCII"];
    let workloads: &'static Vec<_> = leak(string_workloads::string_workloads());
    for shape in shapes {
        let workload = workloads.iter().find(|workload| workload.name == shape).unwrap();
        let input: &'static Strings<'static> = leak(workload.input());
        let estimate = StringsShape::capacity(input);
        let room = strings_new(input).unwrap().capacity();
        let length = strings_new(input).unwrap().len();
        let group = format!("strings {shape} (table {length} B, new() room {room} B, estimate {estimate} B)");

        timers.push(timer(&group, "new()".into(), move || strings_new(black_box(input))));
        timers.push(timer(&group, "new() (copy)".into(), move || strings_new_copy(black_box(input))));
        timers.push(timer(&group, "estimated".into(), move || strings_estimated(black_box(input))));
        timers.push(timer(&group, "estimated (copy)".into(), move || strings_estimated_copy(black_box(input))));
        timers.push(timer(&group, "estimated from the first string".into(), move || {
            strings_estimated_from_first(black_box(input))
        }));
        timers.push(timer(&group, format!("given {estimate} (estimate's size)"), move || {
            strings_given(black_box(input), black_box(estimate))
        }));
        timers.push(timer(&group, format!("given {room} (new()'s size)"), move || {
            strings_given(black_box(input), black_box(room))
        }));
        let exact = length.next_multiple_of(16);
        timers.push(timer(&group, format!("given {exact} (table's length)"), move || {
            strings_given(black_box(input), black_box(exact))
        }));
        timers.push(timer(&group, "estimate alone".into(), move || strings_estimate(black_box(input))));
        for size in [room, estimate, exact] {
            timers.push(timer(&group, format!("allocation of {size} alone"), move || allocate(black_box(size))));
        }
    }

    let list: &'static List = leak(workloads::list(LIST_ITEMS));
    let estimate = ListShape::capacity(list);
    let length = list_new(list).unwrap().len();
    let room = list_new(list).unwrap().capacity();
    let group = format!("tafla vector (table {length} B, new() ends at {room} B, estimate {estimate} B)");
    timers.push(timer(&group, "new()".into(), move || list_new(black_box(list))));
    timers.push(timer(&group, "new() (copy)".into(), move || list_new_copy(black_box(list))));
    timers.push(timer(&group, "codec (estimated)".into(), move || list_codec(black_box(list))));
    timers.push(timer(&group, format!("given {estimate}"), move || list_given(black_box(list), black_box(estimate))));
    let exact = length.next_multiple_of(16);
    timers.push(timer(&group, format!("given {exact} (table's length)"), move || {
        list_given(black_box(list), black_box(exact))
    }));
    for size in [estimate, exact, 256, 1024, 4096] {
        timers.push(timer(&group, format!("allocation of {size} alone"), move || allocate(black_box(size))));
    }

    let archive = rkyv_list_default(list).len();
    let group = format!("rkyv vector (archive {archive} B, estimate {estimate} B)");
    timers.push(timer(&group, "to_bytes()".into(), move || rkyv_list_default(black_box(list))));
    timers.push(timer(&group, "to_bytes() (copy)".into(), move || rkyv_list_default_copy(black_box(list))));
    timers.push(timer(&group, "codec (estimated)".into(), move || rkyv_list_codec(black_box(list))));
    timers.push(timer(&group, format!("given {estimate}"), move || rkyv_list_given(black_box(list), black_box(estimate))));
    let exact = archive.next_multiple_of(16);
    timers.push(timer(&group, format!("given {exact} (archive's length)"), move || {
        rkyv_list_given(black_box(list), black_box(exact))
    }));
    timers.push(timer(&group, "given 2048 (to_bytes()'s size)".into(), move || {
        rkyv_list_given(black_box(list), black_box(2048))
    }));
    for size in [estimate, exact, 2048] {
        timers.push(timer(&group, format!("aligned allocation of {size} alone"), move || {
            allocate_aligned(black_box(size))
        }));
    }

    let sample: &'static Sample = leak(SAMPLE);
    let estimate = SampleShape::capacity(sample);
    let archive = rkyv_sample_default(sample).len();
    let group = format!("rkyv fixed-size record (archive {archive} B, estimate {estimate} B)");
    timers.push(timer(&group, "to_bytes()".into(), move || rkyv_sample_default(black_box(sample))));
    timers.push(timer(&group, format!("given {estimate}"), move || {
        rkyv_sample_given(black_box(sample), black_box(estimate))
    }));
    let exact = archive.next_multiple_of(16);
    timers.push(timer(&group, format!("given {exact} (archive's length)"), move || {
        rkyv_sample_given(black_box(sample), black_box(exact))
    }));

    timers
}

fn trace() {
    let workloads = string_workloads::string_workloads();
    let list = workloads::list(LIST_ITEMS);
    let mut calls: Vec<(String, Box<dyn Fn()>)> = Vec::new();
    for workload in &workloads {
        if !["empty", "8 chars of ASCII", "16 chars of ASCII", "8 chars of 3 bytes", "64 chars of ASCII"].contains(&workload.name) {
            continue;
        }
        let input = workload.input();
        let estimate = StringsShape::capacity(&input);
        let first = input.clone();
        calls.push((format!("strings {}: new()", workload.name), Box::new(move || drop(strings_new(&first)))));
        calls.push((format!("strings {}: estimated", workload.name), Box::new(move || drop(strings_given(&input, estimate)))));
    }
    let leaked: &'static List = leak(list);
    calls.push(("tafla vector: new()".into(), Box::new(move || drop(list_new(leaked)))));
    calls.push(("tafla vector: codec".into(), Box::new(move || drop(list_codec(leaked)))));
    calls.push(("rkyv vector: to_bytes()".into(), Box::new(move || drop(rkyv_list_default(leaked)))));
    calls.push(("rkyv vector: codec".into(), Box::new(move || drop(rkyv_list_codec(leaked)))));
    calls.push(("rkyv fixed-size record: to_bytes()".into(), Box::new(|| drop(rkyv_sample_default(&SAMPLE)))));
    calls.push(("rkyv fixed-size record: given 128".into(), Box::new(|| drop(rkyv_sample_given(&SAMPLE, 128)))));

    for (name, call) in &calls {
        call();
        TRACING.store(true, Ordering::Relaxed);
        call();
        TRACING.store(false, Ordering::Relaxed);
        let entries = std::mem::take(&mut *TRACE.lock().unwrap());
        println!("{name}: {}", entries.join(", "));
    }

    unsafe extern "C" {
        fn malloc_size(pointer: *const u8) -> usize;
    }
    for size in [256, 384, 512, 640, 768, 1008, 1024, 1088, 1208, 1216, 2048, 4096, 4928] {
        let vec: Vec<u8> = Vec::with_capacity(size);
        // SAFETY: the Vec's pointer is malloc's, for a size above zero
        let class = unsafe { malloc_size(vec.as_ptr()) };
        println!("malloc({size}) holds {class}");
    }
}

fn main() {
    if std::env::args().any(|argument| argument == "--trace") {
        trace();
        return;
    }
    let argument = |name: &str, default: u64| {
        let arguments: Vec<String> = std::env::args().collect();
        arguments
            .iter()
            .position(|argument| argument == name)
            .map_or(default, |index| arguments[index + 1].parse().unwrap())
    };
    let rounds = argument("--rounds", 30) as usize;
    let warm_up = argument("--warm-up", 5) as usize;
    let sample = Duration::from_millis(argument("--sample-ms", 10));

    let mut timers = timers();
    for timer in &mut timers {
        let mut iterations = 1;
        loop {
            let elapsed = (timer.run)(iterations);
            if elapsed >= sample / 4 {
                timer.iterations = (iterations as f64 * sample.as_secs_f64() / elapsed.as_secs_f64()).ceil() as u64;
                break;
            }
            iterations *= 2;
        }
    }

    let mut groups: Vec<String> = Vec::new();
    for timer in &timers {
        if !groups.contains(&timer.group) {
            groups.push(timer.group.clone());
        }
    }

    for round in 0..warm_up + rounds {
        for group in &groups {
            let mut order: Vec<usize> = (0..timers.len()).filter(|&index| &timers[index].group == group).collect();
            let shift = round % order.len();
            order.rotate_left(shift);
            if round % 2 == 1 {
                order.reverse();
            }
            for index in order {
                let timer = &mut timers[index];
                let elapsed = (timer.run)(timer.iterations);
                if round >= warm_up {
                    timer.times.push(elapsed.as_secs_f64() * 1e9 / timer.iterations as f64);
                }
            }
        }
    }

    for group in &groups {
        println!("## {group}");
        for timer in timers.iter_mut().filter(|timer| &timer.group == group) {
            timer.times.sort_by(f64::total_cmp);
            let fastest = timer.times[0];
            let median = timer.times[timer.times.len() / 2];
            println!("{}\t{fastest:.2}\t{median:.2}", timer.name);
        }
    }
}

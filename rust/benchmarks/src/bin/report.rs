//! Prints each benchmark's fastest sample, from the results that the last
//! `cargo bench` left in Criterion's directory, with its ratio to its group's
//! reference and the median sample. The other languages' comparisons report
//! the fastest too, since load from other processes only slows samples down.
//! The reference is tafla's codec in the comparisons' groups and the writer
//! in place in the nested writes', which get a table of their own.
//!
//! `--markdown` prints tables of the fastest samples instead, as README.md
//! shows them. `--baseline <name>` reads the results that Criterion's
//! `--save-baseline <name>` saved rather than the last, and with several
//! names pools their samples, as of rounds that ran the codecs in
//! alternating order: each benchmark's fastest and median sample over every
//! round, in the order that the first named round ran them. It's an error
//! if a benchmark is in some of the named rounds and not in the others, as
//! after a mistyped name or a round cut short. An argument
//! other than these is Criterion's directory, which is `$CRITERION_HOME`, or
//! `criterion` in `$CARGO_TARGET_DIR` or the workspace's `target` by
//! default.

use std::collections::HashMap;
use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;
use tafla_benchmarks::builders::BUILDERS;
use tafla_benchmarks::codec::Codec;
use tafla_benchmarks::codecs::{InPlace, Tafla};
use tafla_benchmarks::lists::{ListCodec, TaflaGenStrings};
use tafla_benchmarks::results::criterion_directory;

/// The results that Criterion keeps of a benchmark's last run
const LAST_RUN: &str = "new";

/// The benchmarks that the others of their group are compared with, which
/// each suite's groups run first: tafla's codec in the comparisons, the
/// vector of strings in the lists suite, the builders in the builders suite,
/// and the writer in place in the nested writes. A group's reference is the
/// first of these that it has, whatever order its benchmarks ran in, so the
/// builders suite's groups, which have a way in place too, compare with the
/// builders. A group that has none, as after a run that filtered it out,
/// shows no ratios.
const REFERENCES: [&str; 4] = [
    <Tafla as Codec>::NAME,
    <TaflaGenStrings as ListCodec>::NAME,
    BUILDERS,
    <InPlace as Codec>::NAME,
];

/// One benchmark's results
struct Benchmark {
    group: String,
    codec: String,
    /// The fastest sample's time per call, in nanoseconds
    fastest: f64,
    /// The median sample's time per call, in nanoseconds
    median: f64,
    /// The first run read that has the benchmark, and when its samples were
    /// written, which order the benchmarks as they ran
    order: (usize, SystemTime),
}

/// The benchmarks of one group, in the order they ran
struct Group {
    name: String,
    benchmarks: Vec<Benchmark>,
}

impl Group {
    /// The benchmark that the group's others are compared with, if it has
    /// one of the [`REFERENCES`]
    fn reference(&self) -> Option<&Benchmark> {
        REFERENCES.iter().find_map(|&name| {
            self.benchmarks
                .iter()
                .find(|benchmark| benchmark.codec == name)
        })
    }
}

/// The part of Criterion's `benchmark.json` that names a benchmark
#[derive(Deserialize)]
struct BenchmarkId {
    group_id: String,
    function_id: Option<String>,
}

/// Criterion's `sample.json`: each sample's calls and total nanoseconds
#[derive(Deserialize)]
struct Samples {
    iters: Vec<f64>,
    times: Vec<f64>,
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut markdown = false;
    let mut baselines = Vec::new();
    let mut directory = None;

    let mut arguments = env::args().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--markdown" {
            markdown = true;
        } else if argument == "--baseline" {
            baselines.push(arguments.next().ok_or("--baseline takes a name")?);
        } else {
            directory = Some(PathBuf::from(argument));
        }
    }
    if baselines.is_empty() {
        baselines.push(LAST_RUN.to_string());
    }

    let directory = directory.unwrap_or_else(|| criterion_directory("criterion"));
    let groups = read_groups(&directory, &baselines)?;
    if groups.is_empty() {
        return Err(format!(
            "No results of {} in {}; run `cargo bench` first",
            baselines.join(", "),
            directory.display()
        )
        .into());
    }

    if markdown {
        print_table(&groups);
    } else {
        print_groups(&groups);
    }

    Ok(())
}

/// Reads every benchmark's results of the runs that `runs` names, grouped,
/// in the order they ran
fn read_groups(directory: &Path, runs: &[String]) -> Result<Vec<Group>, Box<dyn Error>> {
    let mut benchmarks = Vec::new();
    for group in fs::read_dir(directory)? {
        for function in fs::read_dir(group?.path())? {
            if let Some(benchmark) = read_benchmark(&function?.path(), runs)? {
                benchmarks.push(benchmark);
            }
        }
    }

    benchmarks.sort_by_key(|benchmark| benchmark.order);

    let mut groups: Vec<Group> = Vec::new();
    let mut indices = HashMap::new();
    for benchmark in benchmarks {
        let index = *indices.entry(benchmark.group.clone()).or_insert_with(|| {
            groups.push(Group {
                name: benchmark.group.clone(),
                benchmarks: Vec::new(),
            });
            groups.len() - 1
        });

        groups[index].benchmarks.push(benchmark);
    }

    Ok(groups)
}

/// Reads a benchmark's samples of each run that `runs` names, pooled, or
/// nothing if none of them has the benchmark, as another bench's
///
/// # Errors
///
/// If some of the runs have the benchmark and others don't, since their
/// pooled samples would pass for those of every run.
fn read_benchmark(function: &Path, runs: &[String]) -> Result<Option<Benchmark>, Box<dyn Error>> {
    let mut first = None;
    let mut missing = Vec::new();
    let mut per_call = Vec::new();

    for (index, run) in runs.iter().enumerate() {
        let results = function.join(run);
        let path = results.join("sample.json");
        if !path.is_file() {
            missing.push(run.as_str());
            continue;
        }

        if first.is_none() {
            let id: BenchmarkId =
                serde_json::from_slice(&fs::read(results.join("benchmark.json"))?)?;
            first = Some((id, (index, fs::metadata(&path)?.modified()?)));
        }

        let samples: Samples = serde_json::from_slice(&fs::read(&path)?)?;
        per_call.extend(
            samples
                .times
                .iter()
                .zip(&samples.iters)
                .map(|(time, calls)| time / calls),
        );
    }

    let Some((id, order)) = first else {
        return Ok(None);
    };
    if !missing.is_empty() {
        return Err(format!(
            "{} has no results of {}",
            function.display(),
            missing.join(", ")
        )
        .into());
    }

    per_call.sort_by(f64::total_cmp);
    let (Some(&fastest), Some(&median)) = (per_call.first(), per_call.get(per_call.len() / 2))
    else {
        return Err(format!("{} has no samples", function.display()).into());
    };

    Ok(Some(Benchmark {
        group: id.group_id,
        codec: id.function_id.unwrap_or_default(),
        fastest,
        median,
        order,
    }))
}

fn print_groups(groups: &[Group]) {
    for (index, table) in tables(groups).iter().enumerate() {
        if index > 0 {
            println!();
        }
        println!("{:28} {:>12} {:>12}", "", "fastest", "median");

        for group in table {
            println!("\n{}", group.name);

            let reference = group.reference();
            for benchmark in &group.benchmarks {
                let relative = reference.map_or_else(String::new, |reference| {
                    ratio(benchmark.fastest / reference.fastest)
                });

                println!(
                    "  {:26} {:>9} µs {:>9} µs {:>8}",
                    benchmark.codec,
                    microseconds(benchmark.fastest),
                    microseconds(benchmark.median),
                    relative,
                );
            }
        }
    }

    print_spread(groups);
}

/// The groups that share a reference, a table for each, in the order that
/// their first groups ran: the comparison's groups and then the nested
/// writes'. Groups without a reference share a table of their own.
fn tables(groups: &[Group]) -> Vec<Vec<&Group>> {
    let mut tables: Vec<(Option<&str>, Vec<&Group>)> = Vec::new();
    for group in groups {
        let reference = group.reference().map(|benchmark| benchmark.codec.as_str());

        match tables.iter_mut().find(|(other, _)| *other == reference) {
            Some((_, table)) => table.push(group),
            None => tables.push((reference, vec![group])),
        }
    }

    tables.into_iter().map(|(_, table)| table).collect()
}

/// Summarizes how far the medians lie above the fastest samples, which load
/// from other processes widens
fn print_spread(groups: &[Group]) {
    let spreads: Vec<f64> = groups
        .iter()
        .flat_map(|group| &group.benchmarks)
        .map(|benchmark| benchmark.median / benchmark.fastest - 1.0)
        .collect();
    let within = spreads.iter().filter(|&&spread| spread <= 0.05).count();
    let widest = spreads.iter().copied().fold(0.0, f64::max);

    println!(
        "\nThe median was within 5% of the fastest sample for {within} of {} benchmarks, and at most {:.0}% above it.",
        spreads.len(),
        widest * 100.0
    );
}

/// Prints a Markdown table of the fastest samples for each of the
/// [`tables()`], with a column per codec in the order they ran, and each
/// one's ratio to the group's reference
fn print_table(groups: &[Group]) {
    for (index, table) in tables(groups).iter().enumerate() {
        if index > 0 {
            println!();
        }

        let codecs = columns(table);
        println!("| Benchmark | {} |", codecs.join(" | "));
        println!("| --- |{}", " ---: |".repeat(codecs.len()));

        for group in table {
            let cells: Vec<String> = codecs
                .iter()
                .map(|&codec| table_cell(group, codec))
                .collect();

            println!("| {} | {} |", group.name, cells.join(" | "));
        }
    }
}

/// The codecs of a table's groups, in the order that they first ran
fn columns<'a>(table: &[&'a Group]) -> Vec<&'a str> {
    let mut codecs: Vec<&str> = Vec::new();
    for benchmark in table.iter().flat_map(|group| &group.benchmarks) {
        if !codecs.contains(&benchmark.codec.as_str()) {
            codecs.push(&benchmark.codec);
        }
    }

    codecs
}

/// The codec's fastest sample in the group, with its ratio to the group's
/// reference, or nothing if the group has no benchmark of the codec
fn table_cell(group: &Group, codec: &str) -> String {
    let Some(benchmark) = group.benchmarks.iter().find(|b| b.codec == codec) else {
        return String::new();
    };

    let time = microseconds(benchmark.fastest);
    match group.reference() {
        Some(reference) if reference.codec != benchmark.codec => {
            format!("{time} ({})", ratio(benchmark.fastest / reference.fastest))
        }
        _ => time,
    }
}

/// Formats nanoseconds as microseconds: three significant digits below 1 µs,
/// and three or one decimals above, as the other languages' tables show them
fn microseconds(nanoseconds: f64) -> String {
    let microseconds = nanoseconds / 1000.0;
    let decimals = if microseconds >= 10.0 {
        1
    } else if microseconds >= 1.0 {
        3
    } else {
        significant_decimals(microseconds, 3)
    };

    format!("{microseconds:.decimals$}")
}

/// Formats a ratio with two decimals, or three significant digits beyond them
fn ratio(ratio: f64) -> String {
    let decimals = if ratio >= 100.0 {
        0
    } else if ratio >= 10.0 {
        1
    } else if ratio >= 0.1 {
        2
    } else {
        significant_decimals(ratio, 2)
    };

    format!("{ratio:.decimals$}×")
}

/// The decimals that show `digits` significant digits of `value`, below 1
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn significant_decimals(value: f64, digits: usize) -> usize {
    if value <= 0.0 {
        return digits;
    }

    // -log10 of a value in (0, 1) is positive and small
    let leading_zeros = (-value.log10()).floor() as usize;
    leading_zeros + digits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(name: &str, codecs: &[&str]) -> Group {
        let benchmarks = codecs
            .iter()
            .zip(1..)
            .map(|(codec, rank)| Benchmark {
                group: name.to_string(),
                codec: (*codec).to_string(),
                fastest: 150.0 * f64::from(rank),
                median: 150.0 * f64::from(rank),
                order: (0, SystemTime::UNIX_EPOCH),
            })
            .collect();

        Group {
            name: name.to_string(),
            benchmarks,
        }
    }

    fn names<'a>(table: &[&'a Group]) -> Vec<&'a str> {
        table.iter().map(|group| group.name.as_str()).collect()
    }

    #[test]
    fn a_mixed_run_has_a_table_for_each_reference() {
        let groups = [
            group("record: serialize", &["tafla", "tafla-gen", "prost"]),
            group(
                "nested writes: document of 100 rows",
                &["in place", "separate builders", "borrowed builders"],
            ),
            group("fixed-size record: serialize", &["tafla", "le-bytes"]),
            group(
                "nested writes: vector of 100 nested tables",
                &["in place", "separate builders", "borrowed builders"],
            ),
        ];

        let tables = tables(&groups);

        assert_eq!(tables.len(), 2);
        assert_eq!(
            names(&tables[0]),
            ["record: serialize", "fixed-size record: serialize"]
        );
        assert_eq!(
            columns(&tables[0]),
            ["tafla", "tafla-gen", "prost", "le-bytes"]
        );
        assert_eq!(
            names(&tables[1]),
            [
                "nested writes: document of 100 rows",
                "nested writes: vector of 100 nested tables"
            ]
        );
        assert_eq!(
            columns(&tables[1]),
            ["in place", "separate builders", "borrowed builders"]
        );
    }

    #[test]
    fn ratios_are_to_the_reference_whatever_ran_first() {
        let group = group(
            "nested writes: document of 100 rows",
            &["separate builders", "in place"],
        );

        assert_eq!(
            group.reference().map(|b| b.codec.as_str()),
            Some("in place")
        );
        assert_eq!(table_cell(&group, "in place"), "0.300");
        assert_eq!(table_cell(&group, "separate builders"), "0.150 (0.50×)");
    }

    #[test]
    fn a_group_without_its_reference_shows_no_ratios() {
        let groups = [
            group(
                "nested writes: document of 100 rows",
                &["in place", "separate builders"],
            ),
            group(
                "nested writes: vector of 100 nested tables",
                &["separate builders", "borrowed builders"],
            ),
        ];

        let tables = tables(&groups);

        assert!(groups[1].reference().is_none());
        assert_eq!(tables.len(), 2);
        assert_eq!(table_cell(&groups[1], "borrowed builders"), "0.300");
        assert_eq!(table_cell(&groups[1], "in place"), "");
    }
}

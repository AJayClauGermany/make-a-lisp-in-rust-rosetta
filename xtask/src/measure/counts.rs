//! The metrics that are counted while a workload runs once: allocations and
//! instructions. The workloads are the timed ones; see `crates/mal/benches`.

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use super::{Context, VALGRIND, bench_executable, in_parallel, succeed};
use crate::Result;
use crate::run::Measurement;
use crate::scale_sizes::{elements, is_scale};

/// `<slot>/<name>` or `stack/<label>`, and the workload, for ids that belong to
/// a target.
fn split<'a>(context: &Context, id: &'a str) -> Option<(&'a str, &'a str)> {
    let end = id.match_indices('/').nth(1)?.0;
    let (implementation, workload) = (&id[..end], &id[end + 1..]);
    context
        .targets
        .iter()
        .any(|t| t.id == implementation)
        .then_some((implementation, workload))
}

/// Run a counting bench and return what it prints, without the header. Counts do
/// not mind company, so the stacks, of which there can be a thousand, are
/// divided among several processes: one output each.
fn count(context: &Context, command: impl Fn(usize) -> Command + Sync) -> Result<Vec<Vec<String>>> {
    // The rest of the context cannot be shared between threads.
    let stacks = &context.stacks;
    let shards = match stacks {
        Some(_) => std::thread::available_parallelism().map_or(1, usize::from),
        None => 1,
    };
    let shards: Vec<usize> = (0..shards).collect();
    in_parallel(&shards, |_, shard| {
        let mut command = command(*shard);
        if let Some((spec, _)) = stacks {
            command.env("MAL_STACKS", spec);
            command.env("MAL_SHARD", format!("{shard}/{}", shards.len()));
        }
        let stdout = String::from_utf8(succeed(&mut command)?)?;
        Ok(stdout.lines().skip(1).map(str::to_owned).collect())
    })
}

/// M8, M9 and the memory half of M18.
pub fn allocations(context: &Context) -> Result<Vec<Measurement>> {
    context
        .tools
        .borrow_mut()
        .insert("dhat".to_owned(), locked_version(context, "dhat")?);
    let bench = bench_executable(context, "allocations", true)?;
    // Randomly seeded hash tries allocate a little differently each time.
    let mut samples: BTreeMap<(String, String, &str), Vec<f64>> = BTreeMap::new();
    for _ in 0..context.samples(5) {
        for line in count(context, |_| Command::new(&bench))?.iter().flatten() {
            let columns: Vec<&str> = line.split('\t').collect();
            let [id, blocks, bytes, peak] = columns[..] else {
                return Err(format!("unexpected output from the allocation bench: {line}").into());
            };
            let Some((implementation, workload)) = split(context, id) else {
                continue;
            };
            let mut push = |metric, value| {
                let key = (implementation.to_owned(), workload.to_owned(), metric);
                samples.entry(key).or_default().push(value);
            };
            let bytes: f64 = bytes.parse()?;
            if is_scale(workload) {
                push("scale.bytes", bytes / elements(workload)?);
            } else {
                push("alloc.blocks", blocks.parse()?);
                push("alloc.bytes", bytes);
                push("alloc.peak", peak.parse()?);
            }
        }
    }
    Ok(measurements(samples))
}

/// M10.
pub fn instructions(context: &Context) -> Result<Vec<Measurement>> {
    context.need(&VALGRIND)?;
    let name = match context.stacks {
        Some(_) => "stack_instructions",
        None => "instructions",
    };
    let bench = bench_executable(context, name, false)?;
    let dir = context.target.join("measure").join("callgrind");
    let mut samples: BTreeMap<(String, String, &str), Vec<f64>> = BTreeMap::new();
    // A thousand stacks take a quarter of an hour each time.
    let full = if context.stacks.is_some() { 3 } else { 5 };
    for _ in 0..context.samples(full) {
        if dir.is_dir() {
            fs::remove_dir_all(&dir)?;
        }
        fs::create_dir_all(&dir)?;
        // Named without a dot, which callgrind puts before the number.
        let out = |shard: usize| dir.join(format!("out{shard}"));
        let printed = count(context, |shard| {
            let mut command = Command::new("valgrind");
            command
                .args(["--tool=callgrind", "--cache-sim=yes"])
                .arg(format!("--callgrind-out-file={}", out(shard).display()))
                .arg(format!("--zero-before={MEASURED}"))
                .arg(format!("--dump-after={MEASURED}"))
                .arg(&bench);
            command
        })?;
        // The nth dump is the nth workload; one more is written on exit, to
        // the name without a number.
        let workloads = printed.iter().flatten().count();
        let dumps = fs::read_dir(&dir)?.count();
        if dumps != workloads + printed.len() {
            return Err(format!(
                "callgrind wrote {dumps} dumps for {workloads} workloads; is `{MEASURED}` inlined?"
            )
            .into());
        }
        let ids = printed
            .iter()
            .enumerate()
            .flat_map(|(shard, ids)| ids.iter().zip(1..).map(move |(id, n)| (shard, n, id)));
        for (shard, n, id) in ids {
            let Some((implementation, workload)) = split(context, id) else {
                continue;
            };
            let dump = fs::read_to_string(out(shard).with_extension(n.to_string()))?;
            let totals = totals(&dump)?;
            let sum =
                |events: &[&str]| -> f64 { events.iter().filter_map(|e| totals.get(e)).sum() };
            for (metric, value) in [
                ("instr.count", sum(&["Ir"])),
                ("instr.l1_miss", sum(&["I1mr", "D1mr", "D1mw"])),
            ] {
                let key = (implementation.to_owned(), workload.to_owned(), metric);
                samples.entry(key).or_default().push(value);
            }
        }
    }
    Ok(measurements(samples))
}

/// `mal_bench::MEASURED`, which this crate only depends on for tests.
const MEASURED: &str = "mal_bench::counting::measured";

/// The totals of one callgrind dump by event. Trailing zeros are left out of
/// the file.
fn totals(dump: &str) -> Result<BTreeMap<&str, f64>> {
    let line = |prefix: &str| {
        dump.lines()
            .find_map(|line| line.strip_prefix(prefix))
            .ok_or_else(|| format!("callgrind dump has no `{prefix}` line"))
    };
    let events = line("events:")?.split_whitespace();
    let values = line("totals:")?.split_whitespace();
    events
        .zip(values.chain(std::iter::repeat("0")))
        .map(|(event, value)| Ok((event, value.parse()?)))
        .collect()
}

fn measurements(samples: BTreeMap<(String, String, &str), Vec<f64>>) -> Vec<Measurement> {
    samples
        .into_iter()
        .map(|((implementation, workload, metric), mut values)| {
            // Exact counts need no repetition to be believed.
            if values.iter().all(|v| v.to_bits() == values[0].to_bits()) {
                values.truncate(1);
            }
            Measurement::sampled(metric, &implementation, values).on(&workload)
        })
        .collect()
}

/// The version of a library in `Cargo.lock`.
fn locked_version(context: &Context, name: &str) -> Result<String> {
    let lock = fs::read_to_string(context.root.join("Cargo.lock"))?;
    lock.split("[[package]]")
        .find(|package| package.contains(&format!("name = \"{name}\"\n")))
        .and_then(|package| package.split("version = \"").nth(1)?.split('"').next())
        .map(str::to_owned)
        .ok_or_else(|| format!("{name} is not in Cargo.lock").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_totals_with_trailing_zeros_left_out() {
        let dump = "events: Ir Dr Dw I1mr\nfn=(1)\n1 2\ntotals: 206 50\n";
        let totals = totals(dump).unwrap();
        assert!((totals["Ir"] - 206.0).abs() < 1e-9);
        assert!(totals["I1mr"].abs() < 1e-9);
        assert!(super::totals("events: Ir\n").is_err());
    }

    #[test]
    fn the_measured_function_is_the_harness_one() {
        assert_eq!(MEASURED, mal_bench::MEASURED);
    }
}

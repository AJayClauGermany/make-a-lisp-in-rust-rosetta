//! The catalogue: every metric that can be recorded, and how to read it.
//!
//! The description behind it is `docs/src/metrics.md`; `id` refers to its table. A
//! metric is added here and in the [`measure`](crate::measure) group that
//! collects it; the scorecards and the explorer pick it up from this list.

use crate::report::{duration, significant};

/// Which direction is good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Better {
    /// A smaller value is better.
    Lower,
    /// A larger value is better.
    Higher,
}

impl Better {
    /// The word used on the pages and in the explorer's data.
    pub const fn label(self) -> &'static str {
        match self {
            Better::Lower => "lower",
            Better::Higher => "higher",
        }
    }
}

/// How far a number travels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stability {
    /// Depends only on the source and `Cargo.lock`.
    Exact,
    /// Repeats on the same compiler, target and CPU features.
    Toolchain,
    /// Only comparable on the same quiet host.
    Machine,
    /// Changes by itself; dated by the run that recorded it.
    Snapshot,
}

impl Stability {
    /// The word used in the documentation.
    pub const fn label(self) -> &'static str {
        match self {
            Stability::Exact => "exact",
            Stability::Toolchain => "toolchain",
            Stability::Machine => "machine",
            Stability::Snapshot => "snapshot",
        }
    }
}

/// One thing that is measured.
#[derive(Debug, Clone, Copy)]
pub struct Metric {
    /// The key in a run file, `<group>.<what>`.
    pub key: &'static str,
    /// The row of the metrics page's catalogue it belongs to.
    pub id: &'static str,
    /// The name shown.
    pub title: &'static str,
    /// The name on a radar axis, for metrics worth one by default.
    pub axis: Option<&'static str>,
    /// The unit values are recorded in.
    pub unit: &'static str,
    /// Which direction is good.
    pub better: Better,
    /// How far the number travels.
    pub stability: Stability,
    /// Added to both sides before dividing by `std`, in the metric's unit: a
    /// count can be zero, and "none against one" should read as a small
    /// difference and not as an infinite one. Zero where values cannot be.
    pub smooth: f64,
    /// Compare only the largest size of each `<what>/<size>` workload.
    pub largest_size: bool,
    /// Whether dividing by `std`'s value means anything.
    pub ratio: bool,
    /// Whether it does for parts as well. Their `std` choices share one
    /// package, so its build time belongs to none of them.
    pub part_ratio: bool,
    /// Whether the number is steady enough to ask if combinations add up.
    pub combines: bool,
    /// One sentence on what the number is.
    pub what: &'static str,
}

const BASE: Metric = Metric {
    key: "",
    id: "",
    title: "",
    axis: None,
    unit: "",
    better: Better::Lower,
    stability: Stability::Toolchain,
    smooth: 0.0,
    largest_size: false,
    ratio: true,
    part_ratio: true,
    combines: true,
    what: "",
};

/// The key of the run times, which are recorded as `benchmarks`, not as
/// `measurements`.
pub const TIME: &str = "time.mean";

/// Every metric, in the order they are shown.
pub const ALL: &[Metric] = &[
    Metric {
        key: TIME,
        id: "M1",
        title: "Run time",
        axis: Some("Speed"),
        unit: "ns",
        stability: Stability::Machine,
        what: "Criterion's mean time per iteration",
        ..BASE
    },
    Metric {
        key: "instr.count",
        id: "M10",
        title: "Instructions",
        axis: Some("Instructions"),
        unit: "instr",
        what: "instructions executed per iteration, counted by Valgrind's callgrind",
        ..BASE
    },
    Metric {
        key: "instr.l1_miss",
        id: "M10",
        title: "L1 cache misses",
        unit: "misses",
        smooth: 10.0,
        // A few dozen misses that move with where the linker puts the code.
        combines: false,
        what: "first-level instruction and data cache misses per iteration, simulated by callgrind",
        ..BASE
    },
    Metric {
        key: "alloc.blocks",
        id: "M8",
        title: "Allocations",
        axis: Some("Allocations"),
        unit: "blocks",
        smooth: 1.0,
        what: "heap allocations per iteration, counted by dhat",
        ..BASE
    },
    Metric {
        key: "alloc.bytes",
        id: "M8",
        title: "Bytes allocated",
        unit: "B",
        smooth: 16.0,
        what: "bytes requested from the allocator per iteration",
        ..BASE
    },
    Metric {
        key: "alloc.peak",
        id: "M9",
        title: "Peak heap",
        axis: Some("Peak heap"),
        unit: "B",
        smooth: 16.0,
        what: "most bytes live at once during an iteration, on top of what was live before it",
        ..BASE
    },
    Metric {
        key: "scale.time",
        id: "M18",
        title: "Time at the largest size",
        axis: Some("Large inputs"),
        unit: "ns/elem",
        stability: Stability::Machine,
        largest_size: true,
        what: "time per element (item, binding or byte) at growing input sizes; compared at the largest",
        ..BASE
    },
    Metric {
        key: "scale.bytes",
        id: "M18",
        title: "Bytes allocated at the largest size",
        unit: "B/elem",
        smooth: 1.0,
        largest_size: true,
        what: "bytes allocated per element at growing input sizes; compared at the largest",
        ..BASE
    },
    Metric {
        key: "run.suite",
        id: "M15",
        title: "mal test suite",
        axis: Some("Test suite"),
        unit: "ms",
        stability: Stability::Machine,
        what: "wall-clock time of one process evaluating every form of the mal tests for steps 2 to A",
        ..BASE
    },
    Metric {
        key: "run.startup",
        id: "M16",
        title: "Start-up",
        axis: Some("Start-up"),
        unit: "ms",
        stability: Stability::Machine,
        what: "wall-clock time of a process that is given no input",
        ..BASE
    },
    Metric {
        key: "run.rss",
        id: "M17",
        title: "Resident memory",
        axis: Some("Resident memory"),
        unit: "KiB",
        stability: Stability::Machine,
        what: "peak resident memory of the process (VmHWM), idle and after the test suite",
        ..BASE
    },
    Metric {
        key: "limit.depth",
        id: "M19",
        title: "Deepest nesting",
        axis: Some("Nesting depth"),
        unit: "levels",
        better: Better::Higher,
        what: "deepest input or recursion survived on the main thread's stack",
        ..BASE
    },
    Metric {
        key: "size.binary",
        id: "M13",
        title: "Binary size",
        axis: Some("Binary size"),
        unit: "B",
        what: "size of a stripped release interpreter with only this swapped in",
        ..BASE
    },
    Metric {
        key: "size.llvm_lines",
        id: "M14",
        title: "Generated LLVM IR",
        unit: "lines",
        what: "lines of unoptimised LLVM IR in the adapter and in the interpreter instantiated with it",
        ..BASE
    },
    Metric {
        key: "build.release",
        id: "M11",
        title: "Clean build, release",
        axis: Some("Build time"),
        unit: "s",
        stability: Stability::Machine,
        part_ratio: false,
        what: "building the adapter and all its dependencies from nothing",
        ..BASE
    },
    Metric {
        key: "build.debug",
        id: "M11",
        title: "Clean build, debug",
        unit: "s",
        stability: Stability::Machine,
        part_ratio: false,
        what: "the same without optimisation",
        ..BASE
    },
    Metric {
        key: "build.rebuild",
        id: "M12",
        title: "Rebuild",
        axis: Some("Rebuild time"),
        unit: "s",
        stability: Stability::Machine,
        part_ratio: false,
        what: "a debug build after touching the adapter",
        ..BASE
    },
    Metric {
        key: "deps.count",
        id: "M4",
        title: "Dependencies",
        axis: Some("Dependencies"),
        unit: "crates",
        stability: Stability::Exact,
        smooth: 1.0,
        what: "third-party crates compiled, build-time ones included",
        ..BASE
    },
    Metric {
        key: "deps.build_scripts",
        id: "M5",
        title: "Build scripts",
        unit: "crates",
        stability: Stability::Exact,
        smooth: 1.0,
        what: "of those, the ones that run a build script",
        ..BASE
    },
    Metric {
        key: "deps.proc_macros",
        id: "M5",
        title: "Procedural macros",
        unit: "crates",
        stability: Stability::Exact,
        smooth: 1.0,
        what: "of those, the ones that are procedural macros",
        ..BASE
    },
    Metric {
        key: "deps.unsafe",
        id: "M21",
        title: "Unsafe code",
        axis: Some("Unsafe code"),
        unit: "exprs",
        stability: Stability::Exact,
        smooth: 10.0,
        what: "expressions inside `unsafe` in the dependencies that end up in the binary, counted by cargo-geiger",
        ..BASE
    },
    Metric {
        key: "adapter.lines",
        id: "M7",
        title: "Adapter code",
        axis: Some("Adapter code"),
        unit: "lines",
        stability: Stability::Exact,
        what: "non-blank, non-comment, non-test lines needed to fit the trait, grammars included",
        ..BASE
    },
    Metric {
        key: "deps.msrv",
        id: "M6",
        title: "Minimum Rust version",
        unit: "",
        stability: Stability::Exact,
        ratio: false,
        what: "highest `rust-version` any dependency declares",
        ..BASE
    },
    Metric {
        key: "deps.licences",
        id: "M6",
        title: "Licences",
        unit: "",
        stability: Stability::Exact,
        ratio: false,
        what: "licence expressions of the dependencies",
        ..BASE
    },
    Metric {
        key: "context.downloads",
        id: "M20",
        title: "Recent downloads",
        unit: "downloads",
        better: Better::Higher,
        stability: Stability::Snapshot,
        ratio: false,
        what: "crates.io downloads of the headline crate over the last 90 days",
        ..BASE
    },
];

/// The metric with this key.
pub fn find(key: &str) -> Option<&'static Metric> {
    ALL.iter().find(|metric| metric.key == key)
}

/// The geometric mean over the workloads of `value / std`, or `None` if there
/// is nothing to compare. `pairs` is `(value, std)` per workload.
#[allow(clippy::cast_precision_loss)] // A few dozen workloads.
pub fn ratio(metric: &Metric, pairs: &[(f64, f64)]) -> Option<f64> {
    let logs: Vec<f64> = pairs
        .iter()
        .map(|(value, std)| (value + metric.smooth, std + metric.smooth))
        .filter(|(value, std)| *value > 0.0 && *std > 0.0)
        .map(|(value, std)| (value / std).ln())
        .collect();
    (metric.ratio && !logs.is_empty()).then(|| (logs.iter().sum::<f64>() / logs.len() as f64).exp())
}

/// A value in the metric's unit, scaled for reading.
pub fn format(metric: &Metric, value: f64) -> String {
    let scaled = |divisor: f64, unit: &str| format!("{} {unit}", significant(value / divisor));
    match metric.unit {
        "ns" => duration(value),
        "ns/elem" => format!("{}/elem", duration(value)),
        "ms" => duration(value * 1e6),
        "s" => duration(value * 1e9),
        "B" if value >= 1e6 => scaled(1e6, "MB"),
        "B" if value >= 1e3 => scaled(1e3, "kB"),
        "KiB" if value >= 1024.0 => scaled(1024.0, "MiB"),
        "" => count(value),
        unit => format!("{} {unit}", count(value)),
    }
}

/// The same for a narrow cell: things that are counted go without their name.
pub fn brief(metric: &Metric, value: f64) -> String {
    match metric.unit {
        "ns" | "ns/elem" | "ms" | "s" | "B" | "KiB" => format(metric, value),
        _ => count(value),
    }
}

/// With thousands separators, and decimals only if there are any.
pub fn count(value: f64) -> String {
    if value.fract() != 0.0 && value < 1000.0 {
        return significant(value);
    }
    let digits = format!("{value:.0}");
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_scaled_for_reading() {
        let show = |key, value| format(find(key).unwrap(), value);
        assert_eq!(show("run.suite", 12.5), "12.5 ms");
        assert_eq!(show("build.debug", 0.5), "500 ms");
        assert_eq!(show("size.binary", 491_944.0), "492 kB");
        assert_eq!(show("alloc.peak", 96.0), "96 B");
        assert_eq!(show("limit.depth", 131_072.0), "131,072 levels");
        assert_eq!(show("scale.bytes", 41.25), "41.2 B/elem");
        assert_eq!(show("deps.count", 0.0), "0 crates");
        assert_eq!(brief(find("limit.depth").unwrap(), 19_968.0), "19,968");
        assert_eq!(brief(find("build.debug").unwrap(), 2.0), "2.00 s");
    }

    #[test]
    fn keys_are_unique_and_described() {
        for (i, metric) in ALL.iter().enumerate() {
            assert!(find(metric.key).is_some_and(|m| m.title == metric.title));
            assert!(!ALL[..i].iter().any(|m| m.key == metric.key));
            assert!(!metric.what.is_empty() && metric.id.starts_with('M'));
        }
    }

    #[test]
    fn zero_counts_compare_without_infinities() {
        let blocks = find("alloc.blocks").unwrap();
        let ratio = |pairs: &[(f64, f64)]| ratio(blocks, pairs).unwrap();
        assert!((ratio(&[(0.0, 0.0)]) - 1.0).abs() < 1e-9);
        assert!((ratio(&[(1.0, 0.0)]) - 2.0).abs() < 1e-9);
        assert!((ratio(&[(7.0, 0.0), (0.0, 7.0)]) - 1.0).abs() < 1e-9);
        assert!(super::ratio(blocks, &[]).is_none());
        assert!(super::ratio(find("deps.msrv").unwrap(), &[(85.0, 70.0)]).is_none());
    }
}

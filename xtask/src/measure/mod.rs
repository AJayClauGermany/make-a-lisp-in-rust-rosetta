//! `cargo xtask measure`: record everything that is not Criterion's run time.
//!
//! Metrics are collected in groups, one module each. A group takes the
//! subjects (every row and part, from the registry) and returns
//! [`Measurement`]s; anything it cannot measure it returns as skipped, with
//! the reason. The run file is written again after every group, so a run that
//! is interrupted keeps what it has.

mod behaviour;
mod build;
mod context;
mod counts;
mod meta;
mod probe;
mod scale;
mod size;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::run::Measurement;
use crate::subject::Subject;
use crate::{Result, bench, report, workspace_root};

/// What a group needs to know.
pub struct Context {
    /// The workspace root.
    root: PathBuf,
    /// Cargo's target directory. Scratch files go below it.
    target: PathBuf,
    /// The cargo to call.
    cargo: OsString,
    /// What to measure.
    subjects: Vec<Subject>,
    /// Take as few samples as possible: to see that everything works, not to
    /// publish.
    quick: bool,
    /// The versions of the tools used so far.
    tools: RefCell<BTreeMap<String, String>>,
}

impl Context {
    /// `full` samples, or one when only checking that things work.
    fn samples(&self, full: usize) -> usize {
        if self.quick { 1 } else { full }
    }

    /// Cargo, run in the workspace and without the network.
    fn cargo(&self, args: &[&str]) -> Command {
        let mut command = Command::new(&self.cargo);
        command.args(args).current_dir(&self.root);
        command.env("CARGO_NET_OFFLINE", "true");
        command
    }

    /// Record the version of a tool this group is about to use, or say how to
    /// get it.
    fn need(&self, tool: &Tool) -> Result<()> {
        let version = tool
            .version()
            .ok_or_else(|| format!("{} not found; {}", tool.name, tool.install))?;
        self.tools
            .borrow_mut()
            .insert(tool.name.to_owned(), version);
        Ok(())
    }
}

/// An external program.
struct Tool {
    name: &'static str,
    /// Prints the version.
    command: &'static [&'static str],
    /// Which groups want it.
    group: &'static str,
    install: &'static str,
}

impl Tool {
    /// The first line it prints that has a digit in it.
    fn version(&self) -> Option<String> {
        let output = Command::new(self.command[0])
            .args(&self.command[1..])
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .find(|line| line.contains(|c: char| c.is_ascii_digit()))
            .map(|line| line.trim().to_owned())
    }
}

const VALGRIND: Tool = Tool {
    name: "valgrind",
    command: &["valgrind", "--version"],
    group: "instr",
    install: "install it with the system's package manager (Linux only)",
};
const LLVM_LINES: Tool = Tool {
    name: "cargo-llvm-lines",
    command: &["cargo", "llvm-lines", "--version"],
    group: "size",
    install: "cargo install --locked cargo-llvm-lines",
};
const GEIGER: Tool = Tool {
    name: "cargo-geiger",
    command: &["cargo", "geiger", "--version"],
    group: "unsafe",
    install: "cargo install --locked cargo-geiger",
};
const CURL: Tool = Tool {
    name: "curl",
    command: &["curl", "--version"],
    group: "downloads",
    install: "install it with the system's package manager",
};

type Collect = fn(&Context) -> Result<Vec<Measurement>>;

/// The groups: name, what it collects, the metrics it is responsible for.
/// Counts come first and timings last, so that a machine left alone after
/// starting a run is quiet by the time it matters.
const GROUPS: &[(&str, &str, &[&str], Collect)] = &[
    (
        "meta",
        "dependencies, build scripts, MSRV, licences and adapter lines",
        &[
            "deps.count",
            "deps.build_scripts",
            "deps.proc_macros",
            "deps.msrv",
            "deps.licences",
            "adapter.lines",
        ],
        meta::collect,
    ),
    (
        "alloc",
        "heap allocations and peak heap, with dhat",
        &["alloc.blocks", "alloc.bytes", "alloc.peak", "scale.bytes"],
        counts::allocations,
    ),
    (
        "instr",
        "instructions and simulated cache misses, with callgrind",
        &["instr.count", "instr.l1_miss"],
        counts::instructions,
    ),
    (
        "size",
        "binary size and LLVM IR of an interpreter built for each",
        &["size.binary", "size.llvm_lines"],
        size::collect,
    ),
    (
        "unsafe",
        "unsafe code in the dependencies, with cargo-geiger",
        &["deps.unsafe"],
        context::unsafe_code,
    ),
    (
        "downloads",
        "recent downloads, from the crates.io API",
        &["context.downloads"],
        context::downloads,
    ),
    (
        "behaviour",
        "test-suite time, start-up, resident memory and nesting limits",
        &["run.suite", "run.startup", "run.rss", "limit.depth"],
        behaviour::collect,
    ),
    (
        "build",
        "clean build and rebuild times",
        &["build.debug", "build.release", "build.rebuild"],
        build::collect,
    ),
    (
        "scale",
        "run time at growing input sizes, with Criterion",
        &["scale.time"],
        scale::collect,
    ),
];

/// The `measure` part of the usage text.
pub const USAGE: &str = "\
  measure <GROUP>... [--only ID,...] [--quick] [--host NAME] [--no-report]
          Record metrics other than run time for every row and part, each
          alone with std for the rest. Groups: meta, alloc, instr, size,
          unsafe, downloads, behaviour, build, scale, or `all`. --only takes
          ids such as reader/nom, or `std` for the baselines; the std of
          every slot named is always included. --quick takes one sample, to
          check that everything works
  measure --tools
          Show which external tools are installed, and how to get the others";

/// `measure ...`.
pub fn run(args: &[String]) -> Result<()> {
    if args == ["--tools"] {
        tools();
        return Ok(());
    }
    let mut wanted: Vec<&str> = Vec::new();
    let (mut only, mut quick, mut host, mut report_after) = (None, false, None, true);
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--only" => only = Some(iter.next().ok_or("--only needs ids, e.g. reader/nom")?),
            "--host" => host = Some(iter.next().ok_or("--host needs a value")?.clone()),
            "--quick" => quick = true,
            "--no-report" => report_after = false,
            "all" => wanted.extend(GROUPS.iter().map(|(name, ..)| name)),
            name if GROUPS.iter().any(|(group, ..)| *group == name) => wanted.push(name),
            other => return Err(format!("unknown argument `{other}`\n\n{USAGE}").into()),
        }
    }
    if wanted.is_empty() {
        return Err(format!("nothing to measure\n\n{USAGE}").into());
    }

    let root = workspace_root();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let context = Context {
        target: bench::target_dir(&root, &cargo)?,
        cargo,
        subjects: select(Subject::all(&root)?, only.map(String::as_str))?,
        quick,
        tools: RefCell::default(),
        root,
    };
    let command = ["cargo", "xtask", "measure"]
        .into_iter()
        .map(str::to_owned)
        .chain(args.iter().cloned())
        .collect();
    let mut run = bench::new_run(&context.root, host, command);
    let mut incomplete = Vec::new();
    for (name, what, metrics, collect) in GROUPS {
        if !wanted.contains(name) {
            continue;
        }
        eprintln!("== {name}: {what}");
        let start = Instant::now();
        match collect(&context) {
            Ok(measurements) => {
                let skipped = measurements.iter().filter(|m| m.skipped.is_some()).count();
                eprintln!(
                    "   {} values, {skipped} skipped, in {:.0?}",
                    measurements.len() - skipped,
                    start.elapsed()
                );
                run.measurements.extend(measurements);
            }
            Err(e) => {
                eprintln!("   skipped: {e}");
                incomplete.push(format!("{name}: {e}"));
                let reason = e.to_string();
                run.measurements.extend(
                    metrics
                        .iter()
                        .map(|metric| Measurement::skipped(metric, "*", reason.clone())),
                );
            }
        }
        run.tools.clone_from(&context.tools.borrow());
        run.save(&context.root)?;
    }
    eprintln!(
        "recorded {} measurements in runs/{}",
        run.measurements.len(),
        run.id
    );
    if report_after {
        report::run(&[])?;
    }
    if incomplete.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "not everything was measured:\n  {}",
            incomplete.join("\n  ")
        )
        .into())
    }
}

/// The subjects `only` names, and the baseline of each of their slots.
fn select(all: Vec<Subject>, only: Option<&str>) -> Result<Vec<Subject>> {
    let Some(only) = only else { return Ok(all) };
    let ids: Vec<&str> = only.split(',').map(str::trim).collect();
    let mut slots = Vec::new();
    for id in &ids {
        let before = slots.len();
        slots.extend(
            all.iter()
                .filter(|s| s.id() == *id || (*id == "std" && s.is_baseline()))
                .map(|s| s.slot),
        );
        if slots.len() == before {
            return Err(format!("`{id}` is not a row or part; see `mal --list`").into());
        }
    }
    Ok(all
        .into_iter()
        .filter(|s| ids.contains(&s.id().as_str()) || (s.is_baseline() && slots.contains(&s.slot)))
        .collect())
}

fn tools() {
    for tool in [VALGRIND, LLVM_LINES, GEIGER, CURL] {
        match tool.version() {
            Some(version) => println!("ok       {:<17} {version}", tool.name),
            None => println!(
                "missing  {:<17} needed by `{}`; {}",
                tool.name, tool.group, tool.install
            ),
        }
    }
}

/// Run a command to its end, silently unless it fails.
fn succeed(command: &mut Command) -> Result<Vec<u8>> {
    let output = command
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("running {}: {e}", command.get_program().to_string_lossy()))?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines: Vec<&str> = stderr.lines().collect();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    Err(format!("{command:?} failed with {}:\n{tail}", output.status).into())
}

/// The path cargo prints for the executable of a `cargo bench --no-run`.
fn bench_executable(context: &Context, name: &str, strip: bool) -> Result<PathBuf> {
    let args = [
        "bench",
        "--package",
        "mal",
        "--bench",
        name,
        "--no-run",
        "--message-format=json",
    ];
    let mut command = context.cargo(&args);
    if !strip {
        command.env("CARGO_PROFILE_BENCH_STRIP", "none");
    }
    let stdout = succeed(&mut command)?;
    String::from_utf8_lossy(&stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .find(|message| message["target"]["name"] == name && message["executable"].is_string())
        .and_then(|message| message["executable"].as_str().map(PathBuf::from))
        .ok_or_else(|| format!("cargo built no executable for bench {name}").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics;

    #[test]
    fn every_metric_has_exactly_one_group() {
        let mut keys: Vec<&str> = GROUPS.iter().flat_map(|(_, _, m, _)| *m).copied().collect();
        keys.push(metrics::TIME);
        keys.sort_unstable();
        let mut all: Vec<&str> = metrics::ALL.iter().map(|m| m.key).collect();
        all.sort_unstable();
        assert_eq!(keys, all);
        for (name, ..) in GROUPS {
            assert!(USAGE.contains(name), "{name} is not in the usage text");
        }
    }

    #[test]
    fn selecting_always_brings_the_baseline() {
        let all = Subject::all(&workspace_root()).unwrap();
        let ids = |only: &str| -> Vec<String> {
            select(all.clone(), Some(only))
                .unwrap()
                .iter()
                .map(Subject::id)
                .collect()
        };
        assert_eq!(ids("reader/nom"), ["reader/std", "reader/nom"]);
        assert_eq!(ids("env/std"), ["env/std"]);
        assert!(ids("std").iter().all(|id| id.ends_with("/std")));
        assert!(select(all.clone(), Some("reader/nope")).is_err());
    }
}

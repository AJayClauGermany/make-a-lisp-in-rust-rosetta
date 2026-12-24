//! `cargo xtask measure`: record everything that is not Criterion's run time.
//!
//! Metrics are collected in groups, one module each. A group takes the
//! subjects (every row and part, from the registry), or the stacks of
//! `--stacks`, and returns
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
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use mal::stack::StackSet;

use crate::run::Measurement;
use crate::subject::{Subject, Target};
use crate::{Result, bench, report, workspace_root};

/// What a group needs to know.
pub struct Context {
    /// The workspace root.
    root: PathBuf,
    /// Cargo's target directory. Scratch files go below it.
    target: PathBuf,
    /// The cargo to call.
    cargo: OsString,
    /// The rows and parts to measure; none when measuring stacks.
    subjects: Vec<Subject>,
    /// The interpreters to measure: one per subject, or one per stack.
    targets: Vec<Target>,
    /// The spec and the set of the stacks to measure, if it is stacks.
    stacks: Option<(String, StackSet)>,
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

/// The groups that say something about a stack. Downloads belong to a crate,
/// and the growing inputs to a component.
const STACK_GROUPS: [&str; 7] = [
    "meta",
    "alloc",
    "instr",
    "size",
    "unsafe",
    "behaviour",
    "build",
];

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
  measure <GROUP>... [--only ID,... | --stacks SPEC] [--quick] [--host NAME]
          [--no-report]
          Record metrics other than run time for every row and part, each
          alone with std for the rest. Groups: meta, alloc, instr, size,
          unsafe, downloads, behaviour, build, scale, or `all`. --only takes
          ids such as reader/nom, or `std` for the baselines; the std of
          every slot named is always included. --stacks measures whole
          interpreters built from combinations instead, along with the rows
          and parts they are made of; `all` then leaves out downloads and
          scale. --quick takes one sample, to check that everything works
  measure --tools
          Show which external tools are installed, and how to get the others";

/// What the command line asks for.
#[derive(Default)]
struct Options<'a> {
    /// The groups.
    wanted: Vec<&'a str>,
    /// `--only`.
    only: Option<&'a str>,
    /// `--stacks`: the spec, and its stacks with the ones they are made of.
    stacks: Option<(String, StackSet)>,
    quick: bool,
    host: Option<String>,
    no_report: bool,
}

impl<'a> Options<'a> {
    fn parse(args: &'a [String]) -> Result<Self> {
        let mut options = Self::default();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--only" => {
                    options.only = Some(iter.next().ok_or("--only needs ids, e.g. reader/nom")?);
                }
                "--stacks" => {
                    let spec = iter.next().ok_or("--stacks needs a spec, e.g. `sweep`")?;
                    let set = StackSet::parse(spec)?.with_singles();
                    options.stacks = Some((spec.clone(), set));
                }
                "--host" => {
                    options.host = Some(iter.next().ok_or("--host needs a value")?.clone());
                }
                "--quick" => options.quick = true,
                "--no-report" => options.no_report = true,
                "all" => options.wanted.extend(GROUPS.iter().map(|(name, ..)| name)),
                name if GROUPS.iter().any(|(group, ..)| *group == name) => {
                    options.wanted.push(name);
                }
                other => return Err(format!("unknown argument `{other}`\n\n{USAGE}").into()),
            }
        }
        if options.wanted.is_empty() {
            return Err(format!("nothing to measure\n\n{USAGE}").into());
        }
        if options.stacks.is_some() {
            if options.only.is_some() {
                return Err("--only and --stacks both say what to measure".into());
            }
            if args.iter().any(|arg| arg == "all") {
                options.wanted.retain(|group| STACK_GROUPS.contains(group));
            }
            if let Some(group) = options.wanted.iter().find(|g| !STACK_GROUPS.contains(g)) {
                return Err(format!("`{group}` says nothing about a stack").into());
            }
        }
        Ok(options)
    }

    /// The subjects and the targets to measure.
    fn targets(&self, root: &Path) -> Result<(Vec<Subject>, Vec<Target>)> {
        if let Some((_, set)) = &self.stacks {
            eprintln!("measuring {} stacks", set.stacks().len());
            return Ok((Vec::new(), Target::stacks(root, set)?));
        }
        let subjects = select(Subject::all(root)?, self.only)?;
        let targets = subjects.iter().map(Target::alone).collect();
        Ok((subjects, targets))
    }
}

/// `measure ...`.
pub fn run(args: &[String]) -> Result<()> {
    if args == ["--tools"] {
        tools();
        return Ok(());
    }
    let options = Options::parse(args)?;
    let root = workspace_root();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let (subjects, targets) = options.targets(&root)?;
    let context = Context {
        target: bench::target_dir(&root, &cargo)?,
        cargo,
        subjects,
        targets,
        stacks: options.stacks,
        quick: options.quick,
        tools: RefCell::default(),
        root,
    };
    let command = ["cargo", "xtask", "measure"]
        .into_iter()
        .map(str::to_owned)
        .chain(args.iter().cloned())
        .collect();
    let mut run = bench::new_run(&context.root, options.host, command);
    let mut incomplete = Vec::new();
    for (name, what, metrics, collect) in GROUPS {
        if !options.wanted.contains(name) {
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
    if !options.no_report {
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

/// Call `f` for every item, one thread per CPU, and return the results in the
/// items' order. An item's worker is its index modulo the number of workers.
fn in_parallel<I: Sync, T: Send>(
    items: &[I],
    f: impl Fn(usize, &I) -> Result<T> + Sync,
) -> Result<Vec<T>> {
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let mut results: Vec<(usize, std::result::Result<T, String>)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..workers)
            .map(|worker| {
                let f = &f;
                scope.spawn(move || {
                    items
                        .iter()
                        .enumerate()
                        .skip(worker)
                        .step_by(workers)
                        .map(|(i, item)| (i, f(worker, item).map_err(|e| e.to_string())))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().expect("a worker panicked"))
            .collect()
    });
    results.sort_by_key(|(i, _)| *i);
    results
        .into_iter()
        .map(|(_, result)| result.map_err(Into::into))
        .collect()
}

/// The path cargo prints for the executable of a `cargo bench --no-run`, with
/// the stacks to measure compiled in.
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
    if let Some((_, set)) = &context.stacks {
        let features = set
            .features()
            .map_err(|stack| format!("{stack} only runs through trait objects"))?;
        if !features.is_empty() {
            command.args(["--features", &features.join(",")]);
        }
    }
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
    fn stacks_leave_out_what_belongs_to_one_crate() {
        let parse = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            Options::parse(&args)
                .map(|o| o.wanted.join(" "))
                .map_err(|e| e.to_string())
        };
        assert_eq!(
            parse(&["all", "--stacks", "sweep"]).unwrap(),
            STACK_GROUPS.join(" ")
        );
        assert!(parse(&["scale", "--stacks", "sweep"]).is_err());
        assert!(parse(&["meta", "--stacks", "sweep", "--only", "std"]).is_err());
        assert!(parse(&["--stacks", "sweep"]).is_err());
        assert_eq!(parse(&["meta", "--only", "std"]).unwrap(), "meta");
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

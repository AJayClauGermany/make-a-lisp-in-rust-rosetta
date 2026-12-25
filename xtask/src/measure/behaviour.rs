//! M15 to M17 and M19: what a whole interpreter process does. Each target is
//! run as its probe, so nothing else is in the process.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use mal_traits::{Component, Part, Step};

use super::probe::{Probes, STATUS_VAR, Worker};
use super::{Context, in_parallel};
use crate::Result;
use crate::run::Measurement;
use crate::subject::{Slot, Target};

/// Processes per target for the timings.
const RUNS: usize = 100;
/// The same when there are hundreds of stacks.
const STACK_RUNS: usize = 30;
/// The deepest nesting tried. Something that gets this far has no limit worth
/// reporting.
const DEEPEST: usize = 1 << 17;
/// How long one nesting probe may take.
const TIMEOUT: Duration = Duration::from_secs(20);

struct Probe<'a> {
    target: &'a Target,
    binary: PathBuf,
}

pub fn collect(context: &Context) -> Result<Vec<Measurement>> {
    let binaries = Probes::generate(context)?.each(Worker::build)?;
    let built: Vec<Probe> = context
        .targets
        .iter()
        .zip(binaries)
        .map(|(target, binary)| Probe { target, binary })
        .collect();

    let dir = context.target.join("measure");
    let empty = dir.join("empty.mal");
    fs::write(&empty, "")?;
    let suite = dir.join("suite.mal");
    let tests = context.root.join("crates/mal/tests/mal/tests");
    fs::write(&suite, suite_forms(&tests)?)?;

    let (all, able): (Vec<&Probe>, Vec<&Probe>) = (
        built.iter().filter(|p| starts(p)).collect(),
        built.iter().filter(|p| p.target.runs_programs()).collect(),
    );
    let runs = context.samples(match context.stacks {
        Some(_) => STACK_RUNS,
        None => RUNS,
    });
    let mut out = Vec::new();
    out.extend(time("run.startup", &all, &empty, &tests, runs)?);
    out.extend(time("run.suite", &able, &suite, &tests, runs)?);
    for probe in &all {
        out.push(memory(probe, "idle", &empty, &tests, &dir)?);
    }
    for probe in &able {
        out.push(memory(probe, "suite", &suite, &tests, &dir)?);
    }
    // Where the stack ends does not depend on what else the machine does.
    let depths = in_parallel(&able, |worker, probe| {
        let dir = dir.join(format!("depth-{worker}"));
        fs::create_dir_all(&dir)?;
        Nesting::of(&probe.target.slots)
            .into_iter()
            .map(|nesting| depth(probe, nesting, &dir))
            .collect::<Result<Vec<_>>>()
    })?;
    out.extend(depths.into_iter().flatten());
    for probe in &built {
        let id = &probe.target.id;
        let reason = "does not evaluate, so it cannot run programs";
        if !starts(probe) {
            out.push(Measurement::skipped("run.startup", id, reason));
        }
        if !probe.target.runs_programs() {
            out.push(Measurement::skipped("run.suite", id, reason));
        }
    }
    Ok(out)
}

/// Whether the interpreter comes up at all. Evaluating its prelude takes a
/// reader for the whole of mal; the echo has no prelude.
fn starts(probe: &Probe) -> bool {
    probe.target.runs_programs() || probe.target.is_echo()
}

/// The forms of the mal tests for steps 2 to A, in order: what the conformance
/// tests send, without the expected results. Step 0 and 1 test interpreters
/// that do not evaluate.
fn suite_forms(tests: &Path) -> Result<String> {
    let mut forms = String::new();
    for step in Step::ALL.into_iter().filter(|s| *s >= Step::Eval) {
        let text = fs::read_to_string(tests.join(format!("{}.mal", step.name())))?;
        for line in text.lines() {
            if !line.trim().is_empty() && !line.starts_with(';') {
                forms.push_str(line);
                forms.push('\n');
            }
        }
    }
    Ok(forms)
}

fn command(probe: &Probe, input: &Path, cwd: &Path) -> Result<Command> {
    let mut command = Command::new(&probe.binary);
    command
        .stdin(File::open(input).map_err(|e| format!("{}: {e}", input.display()))?)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .current_dir(cwd);
    Ok(command)
}

/// Time whole processes. The probes take turns, so a slow spell of the
/// machine hits all of them and not one.
fn time(
    metric: &str,
    probes: &[&Probe],
    input: &Path,
    cwd: &Path,
    runs: usize,
) -> Result<Vec<Measurement>> {
    let mut samples = vec![Vec::with_capacity(runs); probes.len()];
    // The first round only fills the page cache.
    for round in 0..=runs {
        for (probe, samples) in probes.iter().zip(&mut samples) {
            let mut command = command(probe, input, cwd)?;
            let start = Instant::now();
            let status = command.status()?;
            let elapsed = start.elapsed().as_secs_f64() * 1e3;
            check(probe, metric, status)?;
            if round > 0 {
                samples.push(elapsed);
            }
        }
    }
    Ok(probes
        .iter()
        .zip(samples)
        .map(|(probe, samples)| Measurement::sampled(metric, &probe.target.id, samples))
        .collect())
}

fn check(probe: &Probe, what: &str, status: ExitStatus) -> Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(format!("{}: {what}: the probe ended with {status}", probe.target.id).into())
    }
}

/// The kernel's high-water mark of the process.
fn memory(
    probe: &Probe,
    workload: &str,
    input: &Path,
    cwd: &Path,
    dir: &Path,
) -> Result<Measurement> {
    let id = &probe.target.id;
    if !Path::new("/proc/self/status").exists() {
        return Ok(Measurement::skipped("run.rss", id, "needs Linux's /proc").on(workload));
    }
    let file = dir.join("status.txt");
    let status = command(probe, input, cwd)?
        .env(STATUS_VAR, &file)
        .status()?;
    check(probe, "run.rss", status)?;
    let text = fs::read_to_string(&file)?;
    let kib = text
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .and_then(|rest| rest.split_whitespace().next()?.parse().ok())
        .ok_or("the kernel reports no VmHWM")?;
    Ok(Measurement::new("run.rss", id, kib).on(workload))
}

/// What is nested to find a target's limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Nesting {
    /// Source text: `((((...))))`, read but not evaluated or printed.
    Read,
    /// A value, built by a loop, printed.
    Print,
    /// Calls that are not tail calls.
    Call,
}

impl Nesting {
    /// The kinds of nesting the slots have something to do with.
    fn of(slots: &[Slot]) -> BTreeSet<Self> {
        slots
            .iter()
            .filter_map(|slot| Self::for_slot(*slot))
            .collect()
    }

    fn for_slot(slot: Slot) -> Option<Self> {
        match slot {
            Slot::Component(Component::Reader) | Slot::Part(Part::Lexer) => Some(Self::Read),
            Slot::Component(Component::Printer) => Some(Self::Print),
            Slot::Component(Component::Env | Component::Evaluator)
            | Slot::Part(Part::Symbols | Part::ScopeMap | Part::Hasher | Part::StackGuard) => {
                Some(Self::Call)
            }
            _ => None,
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Print => "print",
            Self::Call => "call",
        }
    }

    /// A program that nests this deep and then prints `survived`.
    fn program(self, depth: usize) -> String {
        let nest = match self {
            Self::Read => format!(
                "(do (quote {}{}) nil)",
                "(".repeat(depth),
                ")".repeat(depth)
            ),
            Self::Print => format!(
                "(do (def! nest (fn* (n x) (if (= n 0) x (nest (- n 1) (list x))))) (nest {depth} nil))"
            ),
            Self::Call => format!(
                "(do (def! deep (fn* (n) (if (= n 0) 0 (+ 1 (deep (- n 1)))))) (deep {depth}))"
            ),
        };
        format!("{nest}\n:survived\n")
    }
}

/// How one attempt ended.
enum Outcome {
    Survived,
    Failed(String),
}

/// M19: double the depth until it fails, then halve the interval until it is
/// within about 1%.
fn depth(probe: &Probe, nesting: Nesting, dir: &Path) -> Result<Measurement> {
    let id = &probe.target.id;
    let (mut good, mut bad, mut failure) = (0, 0, String::new());
    let mut next = 64;
    while next <= DEEPEST {
        match attempt(probe, nesting, next, dir)? {
            Outcome::Survived => good = next,
            Outcome::Failed(how) => {
                (bad, failure) = (next, how);
                break;
            }
        }
        next *= 2;
    }
    if bad == 0 {
        return Ok(count(good, id, nesting).with_text("no limit found"));
    }
    while bad - good > (good / 100).max(1) {
        let middle = usize::midpoint(good, bad);
        match attempt(probe, nesting, middle, dir)? {
            Outcome::Survived => good = middle,
            Outcome::Failed(how) => (bad, failure) = (middle, how),
        }
    }
    Ok(count(good, id, nesting).with_text(failure))
}

#[allow(clippy::cast_precision_loss)] // At most DEEPEST.
fn count(depth: usize, id: &str, nesting: Nesting) -> Measurement {
    Measurement::new("limit.depth", id, depth as f64).on(nesting.name())
}

fn attempt(probe: &Probe, nesting: Nesting, depth: usize, dir: &Path) -> Result<Outcome> {
    let input = dir.join("depth.mal");
    fs::write(&input, nesting.program(depth))?;
    let mut child = command(probe, &input, dir)?
        .stdout(Stdio::piped())
        .spawn()?;
    // Printing a deep list fills the pipe, so it is read while waiting.
    let mut stdout = child.stdout.take().ok_or("the probe has no stdout")?;
    let reader = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stdout.read_to_end(&mut text);
        text
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() > TIMEOUT {
            child.kill()?;
            child.wait()?;
            return Ok(Outcome::Failed(format!("takes over {TIMEOUT:?}")));
        }
        std::thread::sleep(Duration::from_millis(1));
    };
    let output = reader
        .join()
        .map_err(|_| "reading the probe's output panicked")?;
    if !status.success() {
        // Rust reports a stack overflow and aborts.
        return Ok(Outcome::Failed("crashes the process".to_owned()));
    }
    let output = String::from_utf8_lossy(&output);
    Ok(match output.lines().find(|line| line.contains("Error: ")) {
        Some(_) => Outcome::Failed("reports an error".to_owned()),
        None if output.contains(":survived") => Outcome::Survived,
        None => Outcome::Failed("stops without a result".to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nesting_programs_are_one_line_each() {
        assert_eq!(
            Nesting::Read.program(2),
            "(do (quote (())) nil)\n:survived\n"
        );
        for nesting in [Nesting::Print, Nesting::Call] {
            assert_eq!(nesting.program(7).lines().count(), 2);
        }
    }

    #[test]
    fn the_suite_is_forms_only() {
        let tests = crate::workspace_root().join("crates/mal/tests/mal/tests");
        let forms = suite_forms(&tests).unwrap();
        assert!(forms.lines().count() > 500);
        assert!(!forms.lines().any(|line| line.starts_with(';')));
    }
}

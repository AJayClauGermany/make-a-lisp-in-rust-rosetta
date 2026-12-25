//! `cargo xtask bench`: run the benchmarks and record them as a run.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::run::{self, Benchmark, Host, Run, Toolchain};
use crate::{Result, report, workspace_root};

/// The stacks to benchmark for `spec`, with the ones they are compared to.
fn stack_set(spec: &str) -> Result<mal::stack::StackSet> {
    Ok(mal::stack::StackSet::parse(spec)?.with_singles())
}

/// The `cargo bench` arguments that choose the bench target, and the
/// environment variables it reads.
type Target = (Vec<String>, Vec<(String, String)>);

fn target(stacks: Option<&str>, parts: bool) -> Result<Target> {
    let bench = |name: &str| vec!["--bench".to_owned(), name.to_owned()];
    match (stacks, parts) {
        (None, false) => Ok((bench("components"), Vec::new())),
        (None, true) => Ok((bench("parts"), Vec::new())),
        (Some(_), true) => Err("--stacks and --parts are separate runs".into()),
        (Some(spec), false) => {
            // Checked here so a typo fails before building.
            let set = stack_set(spec)?;
            eprintln!("benchmarking {} stacks", set.stacks().len());
            let mut target = bench("stacks");
            let features = set.features().map_err(|stack| {
                format!(
                    "{stack} only runs through trait objects, which would be measured along \
                     with it"
                )
            })?;
            if !features.is_empty() {
                target.extend(["--features".to_owned(), features.join(",")]);
            }
            Ok((target, vec![("MAL_STACKS".to_owned(), spec.to_owned())]))
        }
    }
}

/// One round of each benchmark: the one at the lower quartile of its times.
///
/// Other load on the machine comes in spells of minutes, and rounds that visit
/// every benchmark in turn give each of them the same chance to be hit. Most of
/// what it does is slow things down, so the median is too high. But a machine
/// with idle neighbours also has a few moments of being too fast, and the
/// minimum finds those.
fn typical_rounds(rounds: Vec<Vec<Benchmark>>) -> Vec<Benchmark> {
    let mut by_id: BTreeMap<String, Vec<Benchmark>> = BTreeMap::new();
    for benchmark in rounds.into_iter().flatten() {
        by_id
            .entry(benchmark.id.clone())
            .or_default()
            .push(benchmark);
    }
    by_id
        .into_values()
        .map(|mut times| {
            times.sort_by(|a, b| a.mean_ns.total_cmp(&b.mean_ns));
            times.swap_remove((times.len() - 1) / 4)
        })
        .collect()
}

/// Parse the `bench` arguments, run the benchmarks and save the run.
pub fn run(args: &[String]) -> Result<()> {
    let mut host_override = None;
    let mut report_after = true;
    let mut stacks: Option<String> = None;
    let mut parts = false;
    let mut rounds = 1_usize;
    let mut criterion_args = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--host" => {
                host_override = Some(iter.next().ok_or("--host needs a value")?.clone());
            }
            "--no-report" => report_after = false,
            "--parts" => parts = true,
            "--rounds" => {
                rounds = iter
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n > 0)
                    .ok_or("--rounds needs a number from 1")?;
            }
            "--stacks" => {
                stacks = Some(
                    iter.next()
                        .ok_or("--stacks needs a spec, e.g. `sweep`")?
                        .clone(),
                );
            }
            "--" => {
                criterion_args.extend(iter.by_ref().cloned());
            }
            other => return Err(format!("unknown argument `{other}` for bench").into()),
        }
    }

    let (target, env) = target(stacks.as_deref(), parts)?;

    let root = workspace_root();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let criterion_dir = target_dir(&root, &cargo)?.join("criterion");

    let mut command: Vec<String> = env.iter().map(|(k, v)| format!("{k}={v:?}")).collect();
    command.extend([
        "cargo".to_owned(),
        "bench".to_owned(),
        "--package".to_owned(),
        "mal".to_owned(),
    ]);
    command.extend(target);
    command.extend(["--".to_owned(), "--noplot".to_owned()]);
    command.extend(criterion_args);
    eprintln!("$ {}", command.join(" "));
    let cargo_at = command
        .iter()
        .position(|a| a == "cargo")
        .expect("command runs cargo");
    let mut measured = Vec::with_capacity(rounds);
    for round in 1..=rounds {
        if rounds > 1 {
            eprintln!("round {round} of {rounds}");
        }
        // Only this round's results may be collected after it.
        if criterion_dir.is_dir() {
            fs::remove_dir_all(&criterion_dir)?;
        }
        let status = Command::new(&cargo)
            .args(&command[cargo_at + 1..])
            .envs(env.iter().cloned())
            .current_dir(&root)
            .status()
            .map_err(|e| format!("running cargo bench: {e}"))?;
        if !status.success() {
            return Err(format!("cargo bench failed with {status}").into());
        }
        measured.push(run::collect_criterion(&criterion_dir)?);
    }
    let benchmarks = typical_rounds(measured);
    if benchmarks.is_empty() {
        return Err(format!("no benchmarks found under {}", criterion_dir.display()).into());
    }

    if rounds > 1 {
        // The command of one round would not say how many there were.
        command = ["cargo", "xtask", "bench"].map(str::to_owned).to_vec();
        command.extend(args.iter().cloned());
    }
    let mut run = new_run(&root, host_override, command);
    run.benchmarks = benchmarks;
    let path = run.save(&root)?;
    eprintln!(
        "recorded {} benchmarks in {}",
        run.benchmarks.len(),
        path.display()
    );

    if report_after {
        report::run(&[])?;
    }
    Ok(())
}

/// A run recorded now, on this machine, with nothing in it yet.
pub fn new_run(root: &Path, host_override: Option<String>, command: Vec<String>) -> Run {
    let (date, time, recorded_at) = timestamp();
    let host = host(host_override);
    Run {
        schema: run::SCHEMA,
        id: format!("{date}-{time}-{}", host.name),
        recorded_at,
        host,
        toolchain: Toolchain {
            rustc: rustc_version(),
        },
        commit: git(root, &["rev-parse", "--short=12", "HEAD"]),
        // Runs recorded earlier and not committed yet do not change what is
        // measured.
        dirty: git(
            root,
            &["status", "--porcelain", "--", ".", ":!runs", ":!docs"],
        )
        .is_some_and(|s| !s.is_empty()),
        command,
        benchmarks: Vec::new(),
        tools: BTreeMap::new(),
        lockfile: git(root, &["hash-object", "Cargo.lock"]),
        measurements: Vec::new(),
    }
}

/// Ask cargo where the target directory is, honouring `CARGO_TARGET_DIR`
/// and `.cargo/config.toml`.
pub fn target_dir(root: &Path, cargo: &std::ffi::OsStr) -> Result<PathBuf> {
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("running cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err("cargo metadata failed".into());
    }
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let dir = metadata["target_directory"]
        .as_str()
        .ok_or("cargo metadata has no target_directory")?;
    Ok(PathBuf::from(dir))
}

fn host(name_override: Option<String>) -> Host {
    let raw = name_override
        .or_else(|| {
            Command::new("hostname")
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        })
        .or_else(|| {
            fs::read_to_string("/etc/hostname")
                .ok()
                .map(|s| s.trim().to_owned())
        })
        .or_else(|| std::env::var("HOSTNAME").ok())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    Host {
        name: sanitise(&raw),
        os: std::env::consts::OS.to_owned(),
        arch: std::env::consts::ARCH.to_owned(),
        cpus: std::thread::available_parallelism().map_or(1, usize::from),
        cpu_model: cpu_model(),
    }
}

/// Lowercase letters, digits and hyphens only, so the name is safe as part
/// of a directory name on every platform.
fn sanitise(name: &str) -> String {
    let mut out: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    let out = out.trim_matches('-');
    if out.is_empty() {
        "unknown".to_owned()
    } else {
        out.to_owned()
    }
}

fn cpu_model() -> Option<String> {
    if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
        if let Some(line) = cpuinfo.lines().find(|l| l.starts_with("model name")) {
            if let Some((_, model)) = line.split_once(':') {
                return Some(model.trim().to_owned());
            }
        }
    }
    Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn rustc_version() -> String {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    Command::new(rustc)
        .arg("-vV")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "unknown".to_owned())
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

/// The current UTC time as `(yyyymmdd, hhmmss, RFC 3339)`.
fn timestamp() -> (String, String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (y, m, d) = civil_from_days(i64::try_from(secs / 86_400).unwrap_or(0));
    let (hh, mm, ss) = (secs % 86_400 / 3600, secs % 3600 / 60, secs % 60);
    (
        format!("{y:04}{m:02}{d:02}"),
        format!("{hh:02}{mm:02}{ss:02}"),
        format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z"),
    )
}

/// Days since 1970-01-01 to a proleptic Gregorian date (Howard Hinnant's
/// `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        assert_eq!(civil_from_days(20_759), (2026, 11, 2));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn the_round_at_the_lower_quartile_is_kept() {
        let means = |rounds: &[f64]| -> Vec<f64> {
            let rounds = rounds
                .iter()
                .map(|mean| vec![crate::interactions::tests::time("std", "fib", *mean)])
                .collect();
            typical_rounds(rounds).iter().map(|b| b.mean_ns).collect()
        };
        assert_eq!(means(&[10.0]), [10.0]);
        assert_eq!(means(&[13.0, 10.0, 12.0]), [10.0]);
        assert_eq!(means(&[13.0, 5.0, 30.0, 10.0, 12.0]), [10.0]);
    }

    #[test]
    fn host_names_are_path_safe() {
        assert_eq!(sanitise("My Laptop.local"), "my-laptop-local");
        assert_eq!(sanitise("---"), "unknown");
        assert_eq!(sanitise("runner_42"), "runner-42");
    }
}

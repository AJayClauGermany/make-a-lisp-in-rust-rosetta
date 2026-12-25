//! Repository tasks, invoked as `cargo xtask <command>` through the alias in
//! `.cargo/config.toml`.
//!
//! * `bench`: run the Criterion benchmarks, store the results as one run
//!   under `runs/`, and regenerate the results page.
//! * `measure`: record every other metric (allocations, instructions, sizes,
//!   build times, ...) as a run.
//! * `report`: regenerate the results, scorecards, combinations and explorer
//!   pages from the newest runs (or check that they are current, for CI).
//! * `compare`: print two recorded runs side by side.
//!
//! The binary and library crates of the comparison are kept dependency-free;
//! this crate is where the tooling dependencies (serde, `serde_json`) live.

mod bench;
mod chart;
mod combinations;
mod explorer;
mod interactions;
mod measure;
mod metrics;
mod parts;
mod report;
mod run;
mod scale_sizes;
mod scorecards;
mod scores;
mod stacks;
mod subject;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Any failure: the message is printed and the process exits non-zero.
pub type Error = Box<dyn std::error::Error>;
/// Result alias for task functions.
pub type Result<T> = std::result::Result<T, Error>;

const USAGE_BEFORE: &str = "\
Usage: cargo xtask <COMMAND>

Commands:
  bench [--host NAME] [--no-report] [--rounds N] [--stacks SPEC | --parts] [-- <criterion args>]
          Run `cargo bench -p mal`, record the results under runs/<id>/,
          and regenerate docs/src/results.md. With --stacks, benchmark whole
          interpreters built from combinations of rows instead of the
          components: SPEC is `sweep` (each row swapped into std alone),
          `all`, or e.g. 'reader=nom,winnow env=*' (see docs/src/stacks.md).
          With --parts, benchmark the parts inside the components.
          With --rounds, go through all of them N times and keep the lower
          quartile of each";

const USAGE_AFTER: &str = "\
  report [--check]
          Regenerate results.md, scorecards.md, combinations.md and explorer.md
          under docs/src/ from the newest runs under runs/.
          With --check, exit 1 instead if a page would change
  compare <RUN> <RUN>
          Print the benchmarks two runs have in common, with the change
  help    Print this help";

fn usage() -> String {
    format!("{USAGE_BEFORE}\n{}\n{USAGE_AFTER}", measure::USAGE)
}

/// The repository root: the parent of this crate's directory.
///
/// # Panics
///
/// If the crate has been moved out of its `xtask/` directory under the
/// workspace root, which the alias in `.cargo/config.toml` relies on anyway.
pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the workspace root")
        .to_path_buf()
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("bench") => bench::run(&args[1..]),
        Some("measure") => measure::run(&args[1..]),
        Some("report") => report::run(&args[1..]),
        Some("compare") => report::compare(&args[1..]),
        Some("help" | "-h" | "--help") => {
            println!("{}", usage());
            Ok(())
        }
        Some(other) => Err(format!("unknown command `{other}`\n\n{}", usage()).into()),
        None => Err(usage().into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

//! M13 and M14: what a probe weighs, and how much code it makes rustc
//! generate.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use super::probe::{self, Probes, Worker};
use super::{Context, LLVM_LINES, succeed};
use crate::Result;
use crate::run::Measurement;
use crate::subject::PARTS_PACKAGE;

pub fn collect(context: &Context) -> Result<Vec<Measurement>> {
    let probes = Probes::generate(context)?;
    let llvm_lines = context.need(&LLVM_LINES).map_err(|e| e.to_string());
    let packages: BTreeSet<&str> = context
        .targets
        .iter()
        .flat_map(|target| &target.packages)
        .map(|package| package.name.as_str())
        .filter(|name| *name != PARTS_PACKAGE && llvm_lines.is_ok())
        .collect();
    let packages: Vec<&str> = packages.into_iter().collect();
    let libraries: BTreeMap<&str, f64> = packages
        .iter()
        .copied()
        .zip(probes.packages(&packages, |worker, name| lines(worker, name, &["--lib"]))?)
        .collect();
    let measured = probes.each(|worker, target| {
        let id = &target.id;
        #[allow(clippy::cast_precision_loss)] // A few megabytes.
        let bytes = fs::metadata(worker.build(target)?)?.len() as f64;
        let lines = match &llvm_lines {
            Ok(()) => {
                // The IR of the probe, where the generic code is instantiated,
                // plus that of the adapters' own crates, where the code that is
                // not generic is. `mal-parts` is left out: every probe is built
                // with it, and it is the same in all.
                let name = probe::package(target);
                let adapters: f64 = target
                    .packages
                    .iter()
                    .filter_map(|package| libraries.get(package.name.as_str()))
                    .sum();
                let lines = adapters + lines(worker, &name, &["--bin", &name])?;
                Measurement::new("size.llvm_lines", id, lines)
            }
            Err(reason) => Measurement::skipped("size.llvm_lines", id, reason.clone()),
        };
        Ok([Measurement::new("size.binary", id, bytes), lines])
    })?;
    Ok(measured.into_iter().flatten().collect())
}

/// The lines of IR of one target of a package.
fn lines(worker: &Worker, package: &str, kind: &[&str]) -> Result<f64> {
    let mut args = vec!["llvm-lines", "--release", "--package", package];
    args.extend(kind);
    total(&String::from_utf8(succeed(&mut worker.cargo(&args))?)?)
}

/// `cargo llvm-lines` prints `  25193               734                (TOTAL)`
/// under its header.
fn total(output: &str) -> Result<f64> {
    output
        .lines()
        .find(|line| line.trim_end().ends_with("(TOTAL)"))
        .and_then(|line| line.split_whitespace().next()?.parse().ok())
        .ok_or_else(|| "cargo llvm-lines printed no total".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_total() {
        let output = "  Lines          Copies       Function name\n  -----  \n  8241           205          (TOTAL)\n   100 (1.2%, 1.2%)  2 (1.0%)  f\n";
        assert!((total(output).unwrap() - 8241.0).abs() < 1e-9);
        assert!(total("").is_err());
    }
}

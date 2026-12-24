//! M13 and M14: what a probe weighs, and how much code it makes rustc
//! generate.

use std::fs;

use super::probe::{self, Probes, Worker};
use super::{Context, LLVM_LINES, succeed};
use crate::Result;
use crate::run::Measurement;
use crate::subject::{PARTS_PACKAGE, Target};

pub fn collect(context: &Context) -> Result<Vec<Measurement>> {
    let probes = Probes::generate(context)?;
    let llvm_lines = context.need(&LLVM_LINES).map_err(|e| e.to_string());
    let measured = probes.each(|worker, target| {
        let id = &target.id;
        #[allow(clippy::cast_precision_loss)] // A few megabytes.
        let bytes = fs::metadata(worker.build(target)?)?.len() as f64;
        let lines = match &llvm_lines {
            Ok(()) => Measurement::new("size.llvm_lines", id, lines(worker, target)?),
            Err(reason) => Measurement::skipped("size.llvm_lines", id, reason.clone()),
        };
        Ok([Measurement::new("size.binary", id, bytes), lines])
    })?;
    Ok(measured.into_iter().flatten().collect())
}

/// The IR of the probe, where the generic code is instantiated, plus that of
/// the adapters' own crates, where the code that is not generic is. `mal-parts`
/// is left out: every probe is built with it, and it is the same in all.
fn lines(worker: &Worker, target: &Target) -> Result<f64> {
    let count = |package: &str, kind: &[&str]| -> Result<f64> {
        let mut args = vec!["llvm-lines", "--release", "--package", package];
        args.extend(kind);
        total(&String::from_utf8(succeed(&mut worker.cargo(&args))?)?)
    };
    let name = probe::package(target);
    let mut lines = count(&name, &["--bin", &name])?;
    for package in target.packages.iter().filter(|p| p.name != PARTS_PACKAGE) {
        lines += count(&package.name, &["--lib"])?;
    }
    Ok(lines)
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

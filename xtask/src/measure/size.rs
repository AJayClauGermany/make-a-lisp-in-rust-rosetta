//! M13 and M14: what a probe weighs, and how much code it makes rustc
//! generate.

use std::fs;

use super::probe::{self, Probes, Worker};
use super::{Context, LLVM_LINES, succeed};
use crate::Result;
use crate::run::Measurement;
use crate::subject::{PARTS_PACKAGE, Subject};

pub fn collect(context: &Context) -> Result<Vec<Measurement>> {
    let probes = Probes::generate(context)?;
    let llvm_lines = context.need(&LLVM_LINES).map_err(|e| e.to_string());
    let measured = probes.each(|worker, subject| {
        let id = subject.id();
        #[allow(clippy::cast_precision_loss)] // A few megabytes.
        let bytes = fs::metadata(worker.build(subject)?)?.len() as f64;
        let lines = match &llvm_lines {
            Ok(()) => Measurement::new("size.llvm_lines", &id, lines(worker, subject)?),
            Err(reason) => Measurement::skipped("size.llvm_lines", &id, reason.clone()),
        };
        Ok([Measurement::new("size.binary", &id, bytes), lines])
    })?;
    Ok(measured.into_iter().flatten().collect())
}

/// The IR of the probe, where the generic code is instantiated, plus that of
/// the adapter's own crate, where the code that is not generic is. `mal-parts`
/// is left out: every probe is built with it, and it is the same in all.
fn lines(worker: &Worker, subject: &Subject) -> Result<f64> {
    let count = |package: &str, target: &[&str]| -> Result<f64> {
        let mut args = vec!["llvm-lines", "--release", "--package", package];
        args.extend(target);
        total(&String::from_utf8(succeed(&mut worker.cargo(&args))?)?)
    };
    let name = probe::package(subject);
    let probe = count(&name, &["--bin", &name])?;
    let library = match &subject.package {
        Some(package) if package.name != PARTS_PACKAGE => count(&package.name, &["--lib"])?,
        _ => 0.0,
    };
    Ok(probe + library)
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

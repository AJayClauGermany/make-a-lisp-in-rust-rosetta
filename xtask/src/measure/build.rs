//! M11 and M12: how long an implementation takes to compile.

use std::collections::BTreeSet;
use std::fs;
use std::time::{Instant, SystemTime};

use super::{Context, succeed};
use crate::Result;
use crate::run::Measurement;
use crate::subject::Package;

/// Builds per package and profile.
const BUILDS: usize = 3;

/// Seconds per build, one list per metric.
#[derive(Default, Clone)]
struct Samples {
    debug: Vec<f64>,
    release: Vec<f64>,
    rebuild: Vec<f64>,
}

pub fn collect(context: &Context) -> Result<Vec<Measurement>> {
    // What is built together: a package, or all those of a stack.
    let builds: BTreeSet<&[Package]> = context
        .targets
        .iter()
        .map(|t| t.packages.as_slice())
        .filter(|packages| !packages.is_empty())
        .collect();
    let mut samples = vec![Samples::default(); builds.len()];
    // In turns, so a slow spell of the machine hits every one.
    for round in 0..context.samples(BUILDS) {
        eprintln!("   round {} of {} builds", round + 1, builds.len());
        for (packages, samples) in builds.iter().zip(&mut samples) {
            clean_builds(context, packages, samples)?;
        }
    }
    let mut out = Vec::new();
    for target in &context.targets {
        let id = &target.id;
        let Some(at) = builds.iter().position(|p| *p == target.packages) else {
            for metric in ["build.debug", "build.release", "build.rebuild"] {
                let reason = "part of the `mal` crate, not a package of its own";
                out.push(Measurement::skipped(metric, id, reason));
            }
            continue;
        };
        let Samples {
            debug,
            release,
            rebuild,
        } = samples[at].clone();
        for (metric, samples) in [
            ("build.debug", debug),
            ("build.release", release),
            ("build.rebuild", rebuild),
        ] {
            out.push(Measurement::sampled(metric, id, samples));
        }
    }
    Ok(out)
}

/// One build of each kind from an empty target directory. The registry
/// sources are on disk already: compiling the workspace put them there.
fn clean_builds(context: &Context, packages: &[Package], samples: &mut Samples) -> Result<()> {
    let target = context.target.join("measure").join("build");
    let empty = || -> Result<()> {
        if target.is_dir() {
            fs::remove_dir_all(&target)?;
        }
        Ok(())
    };
    let build = |args: &[&str]| -> Result<f64> {
        let mut command = context.cargo(&["build", "--locked"]);
        for package in packages {
            command.args(["--package", &package.name]);
        }
        command.args(args).env("CARGO_TARGET_DIR", &target);
        let start = Instant::now();
        succeed(&mut command)?;
        Ok(start.elapsed().as_secs_f64())
    };
    empty()?;
    samples.release.push(build(&["--release"])?);
    empty()?;
    samples.debug.push(build(&[])?);
    // As if it had been edited: cargo goes by the modification time.
    for package in packages {
        fs::File::options()
            .append(true)
            .open(package.dir.join("src/lib.rs"))?
            .set_modified(SystemTime::now())?;
    }
    samples.rebuild.push(build(&[])?);
    empty()
}

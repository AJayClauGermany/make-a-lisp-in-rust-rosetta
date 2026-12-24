//! M18: run time at growing input sizes, with Criterion.

use std::fs;

use super::{Context, bench_executable, succeed};
use crate::Result;
use crate::run::{Measurement, collect_criterion};
use crate::scale_sizes::elements;
use crate::subject::Subject;

pub fn collect(context: &Context) -> Result<Vec<Measurement>> {
    let bench = bench_executable(context, "scaling", true)?;
    // Not `target/criterion`: `cargo xtask bench` empties that.
    let dir = context.target.join("measure").join("criterion");
    if dir.is_dir() {
        fs::remove_dir_all(&dir)?;
    }
    let ids: Vec<String> = context.subjects.iter().map(Subject::id).collect();
    let mut command = std::process::Command::new(bench);
    command
        .args(["--bench", "--noplot"])
        .arg(format!("^({})/", ids.join("|")))
        .env("CRITERION_HOME", &dir);
    if context.quick {
        command.arg("--quick");
    } else {
        command.args(["--warm-up-time", "0.5", "--measurement-time", "1.5"]);
        command.args(["--sample-size", "50"]);
    }
    succeed(&mut command)?;
    collect_criterion(&dir)?
        .into_iter()
        .map(|b| {
            let per_element = 1.0 / elements(&b.workload)?;
            let implementation = format!("{}/{}", b.component, b.implementation);
            let value = b.mean_ns * per_element;
            let mut m = Measurement::new("scale.time", &implementation, value).on(&b.workload);
            m.spread = Some(Measurement::new("", "", b.std_dev_ns * per_element).value).flatten();
            Ok(m)
        })
        .collect()
}

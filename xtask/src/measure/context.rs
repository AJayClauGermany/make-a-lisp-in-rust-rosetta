//! M20 and M21: what is known about the crates themselves.

use std::collections::BTreeMap;
use std::process::Command;
use std::time::Duration;

use super::{CURL, Context, GEIGER, meta, succeed};
use crate::Result;
use crate::run::Measurement;

/// crates.io asks crawlers for at most one request a second.
const PAUSE: Duration = Duration::from_millis(1100);

/// M20. The only group that needs the network; it sends crate names.
pub fn downloads(context: &Context) -> Result<Vec<Measurement>> {
    context.need(&CURL)?;
    let mut known: BTreeMap<&str, f64> = BTreeMap::new();
    let mut out = Vec::new();
    for subject in &context.subjects {
        let id = subject.id();
        let Some(headline) = subject.crates.first() else {
            let reason = "standard library only";
            out.push(Measurement::skipped("context.downloads", &id, reason));
            continue;
        };
        if !known.contains_key(headline.name) {
            if !known.is_empty() {
                std::thread::sleep(PAUSE);
            }
            known.insert(headline.name, recent_downloads(headline.name)?);
        }
        out.push(
            Measurement::new("context.downloads", &id, known[headline.name])
                .with_text(headline.name),
        );
    }
    Ok(out)
}

fn recent_downloads(name: &str) -> Result<f64> {
    let stdout = succeed(
        Command::new("curl")
            .args(["--silent", "--show-error", "--fail", "--max-time", "30"])
            .args(["--retry", "3", "--user-agent", "cargo-xtask"])
            .arg(format!("https://crates.io/api/v1/crates/{name}")),
    )?;
    let reply: serde_json::Value = serde_json::from_slice(&stdout)?;
    reply["crate"]["recent_downloads"]
        .as_f64()
        .ok_or_else(|| format!("crates.io says nothing about {name}'s downloads").into())
}

/// M21. One scan of everything `mal` links, divided among the implementations
/// by what each depends on.
pub fn unsafe_code(context: &Context) -> Result<Vec<Measurement>> {
    context.need(&GEIGER)?;
    let mut command = context.cargo(&["geiger", "--output-format", "Json"]);
    command
        .current_dir(context.root.join("crates/mal"))
        .env("CARGO_TARGET_DIR", context.target.join("measure/geiger"));
    // It exits with an error if any file does not parse, even a test fixture of
    // a dependency, so the report is what counts.
    let output = command
        .output()
        .map_err(|e| format!("running cargo geiger: {e}"))?;
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        format!(
            "cargo geiger reported nothing: {}",
            stderr.lines().last().unwrap_or_default()
        )
    })?;
    let scanned: BTreeMap<(String, String), f64> = report["packages"]
        .as_array()
        .ok_or("cargo geiger's report has no packages")?
        .iter()
        .filter_map(|entry| {
            let id = &entry["package"]["id"];
            let used = &entry["unsafety"]["used"]["exprs"]["unsafe_"];
            Some((
                (
                    id["name"].as_str()?.to_owned(),
                    id["version"].as_str()?.to_owned(),
                ),
                used.as_f64()?,
            ))
        })
        .collect();

    let mut trees = BTreeMap::new();
    let mut out = Vec::new();
    for subject in &context.subjects {
        let id = subject.id();
        let Some(package) = &subject.package else {
            out.push(Measurement::new("deps.unsafe", &id, 0.0));
            continue;
        };
        if !trees.contains_key(package) {
            // Neither build scripts nor macros end up in the binary.
            let tree = meta::third_party(context, package, "normal,no-proc-macro")?;
            trees.insert(package, tree);
        }
        let (found, missing): (Vec<_>, Vec<_>) = trees[package]
            .iter()
            .partition(|id| scanned.contains_key(id));
        let total = found.iter().map(|id| scanned[*id]).sum();
        let measurement = Measurement::new("deps.unsafe", &id, total);
        out.push(if missing.is_empty() {
            measurement
        } else {
            let names: Vec<&str> = missing.iter().map(|(name, _)| name.as_str()).collect();
            measurement.with_text(format!("not scanned: {}", names.join(", ")))
        });
    }
    Ok(out)
}

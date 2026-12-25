//! What can be read off the sources and `Cargo.lock` without running
//! anything: M4 to M7.

use std::collections::{BTreeMap, BTreeSet};

use super::{Context, succeed};
use crate::Result;
use crate::run::Measurement;
use crate::subject::{Package, adapter_lines};

/// One third-party package of the dependency graph.
#[derive(Debug, Clone, Default)]
struct Dependency {
    build_script: bool,
    proc_macro: bool,
    rust_version: Option<String>,
    licence: Option<String>,
}

/// `name version`, as `cargo tree` prints it without the `v`.
type Id = (String, String);

pub fn collect(context: &Context) -> Result<Vec<Measurement>> {
    let known = packages(context)?;
    let mut trees = Trees::new(context, "normal,build");
    let mut out = Vec::new();
    // For a stack this is the sum of its rows' and says nothing new.
    for subject in &context.subjects {
        let id = subject.id();
        out.push(match adapter_lines(subject) {
            #[allow(clippy::cast_precision_loss)] // A few hundred lines.
            Ok(lines) => Measurement::new("adapter.lines", &id, lines as f64),
            Err(e) => Measurement::skipped("adapter.lines", &id, e.to_string()),
        });
    }
    for target in &context.targets {
        let id = &target.id;
        let ids = trees.below(&target.packages)?;
        let deps: Vec<&Dependency> = ids.iter().filter_map(|id| known.get(id)).collect();
        if deps.len() != ids.len() {
            return Err(format!("cargo metadata does not know every dependency of {id}").into());
        }
        out.extend(describe(id, &deps));
    }
    Ok(out)
}

#[allow(clippy::cast_precision_loss)] // Dependency counts.
fn describe(id: &str, deps: &[&Dependency]) -> Vec<Measurement> {
    let count = |f: fn(&Dependency) -> bool| deps.iter().filter(|d| f(d)).count() as f64;
    let mut out = vec![
        Measurement::new("deps.count", id, deps.len() as f64),
        Measurement::new("deps.build_scripts", id, count(|d| d.build_script)),
        Measurement::new("deps.proc_macros", id, count(|d| d.proc_macro)),
    ];
    if deps.is_empty() {
        for metric in ["deps.msrv", "deps.licences"] {
            out.push(Measurement::skipped(metric, id, "no dependencies"));
        }
        return out;
    }
    let declared: Vec<&str> = deps
        .iter()
        .filter_map(|d| d.rust_version.as_deref())
        .collect();
    out.push(
        match declared
            .iter()
            .max_by_key(|version| minor(version).unwrap_or(0))
        {
            Some(highest) => Measurement {
                value: minor(highest).map(f64::from),
                ..Measurement::default()
            }
            .with_text(format!(
                "{highest} ({} of {} declare one)",
                declared.len(),
                deps.len()
            )),
            None => Measurement {
                skipped: Some("no dependency declares one".to_owned()),
                ..Measurement::default()
            },
        }
        .named("deps.msrv", id),
    );
    let licences: BTreeSet<&str> = deps
        .iter()
        .map(|d| d.licence.as_deref().unwrap_or("none declared"))
        .collect();
    let text = licences.iter().copied().collect::<Vec<_>>().join("; ");
    out.push(Measurement::new("deps.licences", id, licences.len() as f64).with_text(text));
    out
}

impl Measurement {
    fn named(mut self, metric: &str, implementation: &str) -> Self {
        metric.clone_into(&mut self.metric);
        implementation.clone_into(&mut self.implementation);
        self
    }
}

/// The 85 of Rust 1.85.0.
fn minor(version: &str) -> Option<u32> {
    version.split('.').nth(1)?.parse().ok()
}

/// Every third-party package in the lock file's graph.
fn packages(context: &Context) -> Result<BTreeMap<Id, Dependency>> {
    let stdout = succeed(&mut context.cargo(&["metadata", "--format-version", "1", "--locked"]))?;
    let metadata: serde_json::Value = serde_json::from_slice(&stdout)?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata has no packages")?;
    let text = |value: &serde_json::Value| value.as_str().map(str::to_owned);
    Ok(packages
        .iter()
        .filter(|p| p["source"].is_string())
        .filter_map(|p| {
            let has_kind = |kind: &str| {
                p["targets"].as_array().is_some_and(|targets| {
                    targets
                        .iter()
                        .filter_map(|t| t["kind"].as_array())
                        .flatten()
                        .any(|k| k == kind)
                })
            };
            Some((
                (text(&p["name"])?, text(&p["version"])?),
                Dependency {
                    build_script: has_kind("custom-build"),
                    proc_macro: has_kind("proc-macro"),
                    rust_version: text(&p["rust_version"]),
                    licence: text(&p["license"]),
                },
            ))
        })
        .collect())
}

/// The third-party packages below ours, each looked up once.
pub struct Trees<'a> {
    context: &'a Context,
    edges: &'static str,
    known: BTreeMap<Package, BTreeSet<Id>>,
}

impl<'a> Trees<'a> {
    /// Along these kinds of edges.
    pub fn new(context: &'a Context, edges: &'static str) -> Self {
        Self {
            context,
            edges,
            known: BTreeMap::new(),
        }
    }

    /// Everything below any of `packages`; what they share counts once. None
    /// is below the baselines in `mal`, which use the standard library only.
    pub fn below(&mut self, packages: &[Package]) -> Result<BTreeSet<Id>> {
        let mut all = BTreeSet::new();
        for package in packages {
            if !self.known.contains_key(package) {
                let ids = third_party(self.context, package, self.edges)?;
                self.known.insert(package.clone(), ids);
            }
            all.extend(self.known[package].iter().cloned());
        }
        Ok(all)
    }
}

/// The third-party packages below `package`, on this platform, along the given
/// kinds of edges. `cargo tree` and not the graph in `cargo metadata`, because
/// that merges the features every workspace member asks for.
fn third_party(context: &Context, package: &Package, edges: &str) -> Result<BTreeSet<Id>> {
    let args = [
        "tree",
        "--locked",
        "--package",
        &package.name,
        "--edges",
        edges,
        "--prefix",
        "none",
        "--no-dedupe",
        "--format",
        "{p}",
    ];
    let stdout = succeed(&mut context.cargo(&args))?;
    Ok(String::from_utf8(stdout)?
        .lines()
        .filter_map(tree_line)
        .collect())
}

/// `serde_derive v1.0.2 (proc-macro)`; a path in brackets marks our own.
fn tree_line(line: &str) -> Option<Id> {
    let mut words = line.split(' ');
    let (name, version) = (words.next()?, words.next()?.strip_prefix('v')?);
    let ours = words.any(|w| w.starts_with("(/") || w.contains(":\\"));
    (!ours).then(|| (name.to_owned(), version.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_lines_leave_out_the_workspace() {
        let id = |name: &str, version: &str| Some((name.to_owned(), version.to_owned()));
        assert_eq!(tree_line("nom v8.0.0"), id("nom", "8.0.0"));
        assert_eq!(
            tree_line("pest_derive v2.9.5 (proc-macro)"),
            id("pest_derive", "2.9.5")
        );
        assert_eq!(tree_line("reader-nom v0.1.0 (/home/x/reader/nom)"), None);
        assert_eq!(tree_line(""), None);
    }

    #[test]
    fn msrv_is_the_highest_declared() {
        let dep = |version: Option<&str>| Dependency {
            rust_version: version.map(str::to_owned),
            licence: Some("MIT".into()),
            ..Dependency::default()
        };
        let (a, b, c) = (dep(Some("1.9.0")), dep(Some("1.71")), dep(None));
        let out = describe("reader/x", &[&a, &b, &c]);
        let msrv = out.iter().find(|m| m.metric == "deps.msrv").unwrap();
        assert_eq!(msrv.value, Some(71.0));
        assert_eq!(msrv.text.as_deref(), Some("1.71 (2 of 3 declare one)"));
        assert_eq!(describe("reader/std", &[])[0].value, Some(0.0));
    }
}

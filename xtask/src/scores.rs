//! Every metric of every implementation, joined over the recorded runs: what
//! the scorecards and the explorer are drawn from.
//!
//! Each implementation is taken from the newest run that measured both it and
//! `std`, and compared with the `std` of that run. A run of one new crate thus
//! adds to the older numbers instead of hiding them, and values from two
//! machines are never divided by each other.

use std::collections::BTreeMap;

use mal_traits::CrateRef;

use crate::chart::BASELINE;
use crate::metrics::{self, Better, Metric};
use crate::run::{Measurement, Run};
use crate::scale_sizes::size;
use crate::subject::Slot;

/// The implementation a failed group records its reason under.
const EVERYTHING: &str = "*";

/// One implementation as the pages describe it.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub name: &'static str,
    pub crates: &'static [CrateRef],
    pub notes: &'static str,
    /// The highest mal step, which only rows have.
    pub step: Option<&'static str>,
}

/// One value, and `std`'s for the same workload in the same run.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// Empty for metrics without workloads.
    pub workload: String,
    pub value: f64,
    pub std: Option<f64>,
    pub spread: Option<f64>,
    pub text: Option<String>,
}

/// What is known about one implementation in one metric.
#[derive(Debug, Clone, PartialEq)]
pub enum Score {
    Measured {
        /// The run it comes from.
        run: String,
        /// Sorted by workload; sizes in numeric order.
        points: Vec<Point>,
        /// Text without a number: licences, a version.
        text: Option<String>,
    },
    Skipped(String),
}

impl Score {
    pub fn points(&self) -> &[Point] {
        match self {
            Self::Measured { points, .. } => points,
            Self::Skipped(_) => &[],
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Measured { text, points, .. } => text
                .as_deref()
                .or_else(|| points.iter().find_map(|p| p.text.as_deref())),
            Self::Skipped(_) => None,
        }
    }

    /// The value over `std`'s, as the geometric mean over the workloads.
    pub fn ratio(&self, metric: &Metric) -> Option<f64> {
        let points = self.points();
        let pairs: Vec<(f64, f64)> = points
            .iter()
            .filter(|p| !metric.largest_size || is_largest(p, points))
            .filter_map(|p| Some((p.value, p.std?)))
            .collect();
        metrics::ratio(metric, &pairs)
    }
}

/// How many times as costly as `std`: the ratio turned so that more is worse
/// for every metric.
pub fn cost(metric: &Metric, ratio: f64) -> f64 {
    match metric.better {
        Better::Lower => ratio,
        Better::Higher => 1.0 / ratio,
    }
}

fn is_largest(point: &Point, all: &[Point]) -> bool {
    let key = |p: &Point| {
        size(&p.workload).map(|(what, n)| (what.to_owned(), n.parse::<u64>().unwrap_or(0)))
    };
    let Some((what, n)) = key(point) else {
        return true;
    };
    !all.iter()
        .filter_map(key)
        .any(|(other, m)| other == what && m > n)
}

/// One component or part.
pub struct SlotScores {
    pub slot: Slot,
    pub title: String,
    pub entries: Vec<Entry>,
    /// By metric key and implementation name.
    scores: BTreeMap<(&'static str, &'static str), Score>,
}

impl SlotScores {
    pub fn get(&self, metric: &Metric, name: &'static str) -> Option<&Score> {
        self.scores.get(&(metric.key, name))
    }

    /// Whether any implementation was measured for this metric.
    pub fn has(&self, metric: &Metric) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(self.get(metric, entry.name), Some(Score::Measured { .. })))
    }

    /// The runs the numbers come from, newest first.
    pub fn runs(&self) -> Vec<&str> {
        let mut runs: Vec<&str> = self
            .scores
            .values()
            .filter_map(|score| match score {
                Score::Measured { run, .. } => Some(run.as_str()),
                Score::Skipped(_) => None,
            })
            .collect();
        runs.sort_unstable();
        runs.dedup();
        runs.reverse();
        runs
    }
}

/// Every slot that has something to compare `std` with.
pub fn collect(runs: &[Run]) -> Vec<SlotScores> {
    let indexed: Vec<Indexed> = runs.iter().map(Indexed::new).collect();
    Slot::all()
        .map(|slot| {
            let entries = entries(slot);
            let mut scores = BTreeMap::new();
            for metric in metrics::ALL {
                for entry in &entries {
                    if let Some(score) = score(&indexed, slot, entry.name, metric) {
                        scores.insert((metric.key, entry.name), score);
                    }
                }
            }
            SlotScores {
                slot,
                title: title(slot),
                entries,
                scores,
            }
        })
        .filter(|slot| slot.entries.len() > 1)
        .collect()
}

fn title(slot: Slot) -> String {
    match slot {
        Slot::Component(component) => component.title().to_owned(),
        Slot::Part(part) => {
            let name = part.slug().replace('-', " ");
            let mut chars = name.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// `std` first, then the registry's order.
fn entries(slot: Slot) -> Vec<Entry> {
    let mut entries: Vec<Entry> = match slot {
        Slot::Component(component) => mal::registry::all()
            .into_iter()
            .filter(|imp| imp.component == component)
            .map(|imp| Entry {
                name: imp.name,
                crates: imp.crates,
                notes: imp.notes,
                step: Some(imp.highest_step.name()),
            })
            .collect(),
        Slot::Part(part) => mal::parts::implementations(part)
            .iter()
            .map(|imp| Entry {
                name: imp.name,
                crates: imp.crates,
                notes: imp.notes,
                step: None,
            })
            .collect(),
    };
    entries.sort_by_key(|entry| entry.name != BASELINE);
    entries
}

/// The measurements of a run by metric, slot and implementation.
struct Indexed<'a> {
    run: &'a Run,
    measurements: BTreeMap<(&'a str, &'a str, &'a str), Vec<&'a Measurement>>,
}

impl<'a> Indexed<'a> {
    fn new(run: &'a Run) -> Self {
        let mut measurements: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for m in &run.measurements {
            let (slot, name) = m
                .implementation
                .split_once('/')
                .unwrap_or((&m.implementation, ""));
            measurements
                .entry((m.metric.as_str(), slot, name))
                .or_default()
                .push(m);
        }
        Self { run, measurements }
    }

    /// The points of one implementation, without `std`'s values.
    fn points(&self, slot: Slot, name: &'static str, metric: &Metric) -> Vec<Point> {
        if metric.key == metrics::TIME {
            return self
                .run
                .benchmarks
                .iter()
                .filter(|b| b.component == slot.slug() && b.implementation == name)
                .map(|b| Point {
                    workload: b.workload.clone(),
                    value: b.mean_ns,
                    std: None,
                    spread: Some(b.std_dev_ns),
                    text: None,
                })
                .collect();
        }
        self.of(slot, name, metric)
            .iter()
            .filter_map(|m| {
                Some(Point {
                    workload: m.workload.clone().unwrap_or_default(),
                    value: m.value?,
                    std: None,
                    spread: m.spread,
                    text: m.text.clone(),
                })
            })
            .collect()
    }

    fn of(&self, slot: Slot, name: &'static str, metric: &Metric) -> &[&'a Measurement] {
        self.measurements
            .get(&(metric.key, slot.slug(), name))
            .map_or(&[], Vec::as_slice)
    }
}

/// The newest run in which the implementation can be compared with `std`, or
/// else the newest that has it at all.
fn score(runs: &[Indexed], slot: Slot, name: &'static str, metric: &Metric) -> Option<Score> {
    let comparable = |indexed: &&Indexed| !indexed.points(slot, BASELINE, metric).is_empty();
    let measured = |indexed: &&Indexed| {
        !indexed.points(slot, name, metric).is_empty()
            || indexed
                .of(slot, name, metric)
                .iter()
                .any(|m| m.text.is_some())
    };
    let Some(indexed) = runs
        .iter()
        .find(|run| measured(run) && comparable(run))
        .or_else(|| runs.iter().find(measured))
    else {
        return reason(runs, slot, name, metric).map(Score::Skipped);
    };
    let std = if metric.part_ratio || matches!(slot, Slot::Component(_)) {
        indexed.points(slot, BASELINE, metric)
    } else {
        Vec::new()
    };
    let mut points = indexed.points(slot, name, metric);
    for point in &mut points {
        point.std = std
            .iter()
            .find(|s| s.workload == point.workload)
            .map(|s| s.value);
    }
    points.sort_by_cached_key(|p| match size(&p.workload) {
        Some((what, n)) => (what.to_owned(), n.parse::<u64>().unwrap_or(0)),
        None => (p.workload.clone(), 0),
    });
    Some(Score::Measured {
        run: indexed.run.id.clone(),
        points,
        text: indexed
            .of(slot, name, metric)
            .iter()
            .find(|m| m.value.is_none())
            .and_then(|m| m.text.clone()),
    })
}

/// Why the newest run that tried did not measure this.
fn reason(runs: &[Indexed], slot: Slot, name: &'static str, metric: &Metric) -> Option<String> {
    runs.iter().find_map(|indexed| {
        let everything = indexed.measurements.get(&(metric.key, EVERYTHING, ""));
        indexed
            .of(slot, name, metric)
            .iter()
            .chain(everything.into_iter().flatten())
            .find_map(|m| m.skipped.clone())
    })
}

#[cfg(test)]
pub mod tests {
    use mal_traits::{Component, Part};

    use super::*;

    fn run(id: &str, measurements: Vec<Measurement>) -> Run {
        Run {
            id: id.to_owned(),
            measurements,
            ..Run::default()
        }
    }

    /// Two runs: all readers' sizes, then only `nom` again on another machine.
    pub fn example() -> Vec<Run> {
        let size = |name: &str, value| Measurement::new("size.binary", name, value);
        vec![
            run(
                "2",
                vec![size("reader/std", 1000.0), size("reader/nom", 3000.0)],
            ),
            run(
                "1",
                vec![
                    size("reader/std", 100.0),
                    size("reader/nom", 200.0),
                    size("reader/pest", 400.0),
                    Measurement::skipped("run.suite", "reader/lexpr", "cannot evaluate"),
                    Measurement::skipped("deps.unsafe", "*", "cargo-geiger not found"),
                    Measurement::new("scale.time", "hasher/std", 10.0).on("scale/get/16"),
                    Measurement::new("scale.time", "hasher/std", 10.0).on("scale/get/1024"),
                    Measurement::new("scale.time", "hasher/fnv", 1.0).on("scale/get/16"),
                    Measurement::new("scale.time", "hasher/fnv", 20.0).on("scale/get/1024"),
                    Measurement::new("limit.depth", "reader/std", 100.0).on("read"),
                    Measurement::new("limit.depth", "reader/nom", 400.0)
                        .on("read")
                        .with_text("crashes the process"),
                ],
            ),
        ]
    }

    fn slot(slot: Slot) -> SlotScores {
        collect(&example())
            .into_iter()
            .find(|s| s.slot == slot)
            .unwrap()
    }

    #[test]
    fn each_implementation_is_compared_within_its_own_run() {
        let reader = slot(Slot::Component(Component::Reader));
        let metric = metrics::find("size.binary").unwrap();
        let ratio = |name| reader.get(metric, name).unwrap().ratio(metric).unwrap();
        assert!((ratio("nom") - 3.0).abs() < 1e-9);
        assert!((ratio("pest") - 4.0).abs() < 1e-9);
        assert_eq!(reader.runs(), ["2", "1"]);
        assert!(reader.get(metric, "chumsky").is_none());
        assert!(reader.has(metric));
        assert_eq!(reader.entries[0].name, BASELINE);
    }

    #[test]
    fn reasons_for_skipping_are_found() {
        let reader = slot(Slot::Component(Component::Reader));
        let reason = |key, name| match reader.get(metrics::find(key).unwrap(), name) {
            Some(Score::Skipped(reason)) => reason.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(reason("run.suite", "lexpr"), "cannot evaluate");
        assert_eq!(reason("deps.unsafe", "nom"), "cargo-geiger not found");
        assert!(!reader.has(metrics::find("deps.unsafe").unwrap()));
    }

    #[test]
    fn scaling_is_compared_at_the_largest_size() {
        let hasher = slot(Slot::Part(Part::Hasher));
        let metric = metrics::find("scale.time").unwrap();
        let fnv = hasher.get(metric, "fnv").unwrap();
        assert!((fnv.ratio(metric).unwrap() - 2.0).abs() < 1e-9);
        assert_eq!(fnv.points()[0].workload, "scale/get/16");
    }

    /// The `std` parts share a package, so their build time compares nothing.
    #[test]
    fn parts_have_no_build_ratio() {
        let build = |name, value| Measurement::new("build.debug", name, value);
        let slots = collect(&[run(
            "1",
            vec![
                build("hasher/std", 2.0),
                build("hasher/fnv", 1.0),
                build("env/std", 2.0),
                build("env/fnv", 1.0),
            ],
        )]);
        let metric = metrics::find("build.debug").unwrap();
        let ratio = |slot: Slot| {
            let slot = slots.iter().find(|s| s.slot == slot).unwrap();
            slot.get(metric, "fnv").unwrap().ratio(metric)
        };
        assert_eq!(ratio(Slot::Part(Part::Hasher)), None);
        assert_eq!(ratio(Slot::Component(Component::Env)), Some(0.5));
    }

    #[test]
    fn more_is_better_for_some() {
        let depth = metrics::find("limit.depth").unwrap();
        assert!((cost(depth, 4.0) - 0.25).abs() < 1e-9);
        assert!((cost(metrics::find("size.binary").unwrap(), 4.0) - 4.0).abs() < 1e-9);
    }
}

//! What a stack should cost if its rows did not affect each other, and how far
//! off that is.
//!
//! The assumption tested is that every row adds its own cost. A reader and an
//! environment take turns, so their times add up, and so do the bytes they
//! allocate and the code they bring along. Per workload, a stack is therefore
//! *predicted* to cost what the `std` stack costs plus, for each row, what
//! swapping in only that row adds or saves. For a part it is what the part adds
//! to the row that takes it. The *interaction* is measured over predicted.
//!
//! Every number that goes into one comparison comes from one run.

use std::collections::BTreeMap;

use mal::select::{Selection, Slot};
use mal::stack;
use mal_traits::Part;

use crate::chart::BASELINE;
use crate::metrics::{self, Metric, Stability};
use crate::report::STACK;
use crate::run::Run;

/// The deepest nesting the recorder tries, so no prediction goes beyond it.
const DEEPEST: f64 = 131_072.0;

/// The values of one stack by workload.
type Values<'a> = BTreeMap<&'a str, f64>;

/// The stacks of one run in one metric, by label.
struct RunValues<'a> {
    id: &'a str,
    stacks: BTreeMap<&'a str, Values<'a>>,
}

/// Which family of combinations a stack belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// Rows of two components.
    RowPair,
    /// Rows of three components.
    RowTriple,
    /// Parts of the environment.
    EnvParts,
    /// Parts of the printer.
    PrinterParts,
    /// Anything else, such as a row together with a part.
    Mixed,
}

impl Kind {
    /// Every kind, in the order shown.
    pub const ALL: [Self; 5] = [
        Self::RowPair,
        Self::RowTriple,
        Self::EnvParts,
        Self::PrinterParts,
        Self::Mixed,
    ];

    /// The name shown.
    pub const fn title(self) -> &'static str {
        match self {
            Self::RowPair => "two rows",
            Self::RowTriple => "three rows",
            Self::EnvParts => "environment parts",
            Self::PrinterParts => "printer parts",
            Self::Mixed => "other",
        }
    }
}

/// One measured stack in one metric.
#[derive(Debug, Clone)]
pub struct Combined<'a> {
    /// The stack's label.
    pub label: &'a str,
    /// What was chosen for it; see [`choices`].
    pub choices: Vec<Slot>,
    /// The kind of combination, if it is one.
    pub kind: Option<Kind>,
    /// The run it is taken from.
    pub run: &'a str,
    /// Its value over the `std` stack's.
    pub ratio: f64,
    /// The predicted value over the `std` stack's. Only for combinations.
    pub predicted: Option<f64>,
    /// Measured over predicted.
    pub interaction: Option<f64>,
    /// For three choices: measured over what the three pairs predict.
    pub beyond_pairs: Option<f64>,
}

/// Interactions smaller than this (as a fraction) are not worth a look: the
/// spread of a timing, or the odd allocation of a count.
pub fn threshold(metric: &Metric) -> f64 {
    match metric.stability {
        // Whole processes: probes that run the same code differ by 2% (standard
        // deviation), and an interaction compares four of them.
        _ if metric.key.starts_with("run.") => 0.1,
        Stability::Machine => 0.05,
        // Whether two names share a node of a hash trie depends on the random
        // seed. In a small program one such node is a sixth of the peak.
        _ if metric.key == "alloc.peak" => 0.05,
        // Every stack is in one binary, and what several of them call is not
        // always inlined: a map lookup is worth up to 5%.
        _ if metric.key == "instr.count" => 0.05,
        _ => 0.01,
    }
}

/// How far from 1 an interaction is.
pub fn deviation(interaction: f64) -> f64 {
    (interaction - 1.0).abs()
}

/// What was chosen for a stack: the slots that are not `std`, without the rows
/// that are only there because a chosen part needs them.
pub fn choices(selection: &Selection) -> Vec<Slot> {
    let changed = stack::changed(selection);
    let implied = |slot: &Slot| {
        changed.iter().any(|other| match other {
            Slot::Part(part) => {
                Slot::Component(part.component()) == *slot
                    && stack::row_taking(*part) == Some(selection.get(*slot))
            }
            Slot::Component(_) => false,
        })
    };
    changed.iter().copied().filter(|s| !implied(s)).collect()
}

fn kind(choices: &[Slot]) -> Option<Kind> {
    if choices.len() < 2 {
        return None;
    }
    let all_rows = choices.iter().all(|s| matches!(s, Slot::Component(_)));
    let all_of = |parts: &[Part]| {
        choices
            .iter()
            .all(|s| matches!(s, Slot::Part(part) if parts.contains(part)))
    };
    Some(match choices.len() {
        2 if all_rows => Kind::RowPair,
        3 if all_rows => Kind::RowTriple,
        _ if all_of(&[Part::Symbols, Part::ScopeMap, Part::Hasher]) => Kind::EnvParts,
        _ if all_of(&[Part::IntFormat, Part::Escape]) => Kind::PrinterParts,
        _ => Kind::Mixed,
    })
}

/// The labels whose difference is the effect of each slot that is not `std`:
/// with it alone, and without it.
fn effects(selection: &Selection) -> Vec<(String, String)> {
    stack::changed(selection)
        .into_iter()
        .map(|slot| {
            let mut with = Selection::default();
            with.set(slot, selection.get(slot));
            let mut without = with.clone();
            without.set(slot, BASELINE);
            (stack::label(&with), stack::label(&without))
        })
        .collect()
}

/// The label of `selection` with only some of its choices. The rows its parts
/// need stay.
fn reduced(selection: &Selection, choices: &[Slot], keep: &[usize]) -> String {
    let mut out = selection.clone();
    for (i, slot) in choices.iter().enumerate() {
        if !keep.contains(&i) {
            out.set(*slot, BASELINE);
        }
    }
    stack::label(&out)
}

/// Whether costs add up for this metric at all. A minimum Rust version is a
/// maximum and licences are a set. The few dozen cache misses of a workload
/// move with where the linker puts the code, too much to tell.
pub fn is_additive(metric: &Metric) -> bool {
    metric.ratio && metric.key != "instr.l1_miss"
}

/// Bytes of stack per level add up; levels do not.
fn is_reciprocal(metric: &Metric) -> bool {
    metric.key == "limit.depth"
}

/// The sum of `plus` minus the sum of `minus`, in the terms in which the metric
/// adds up.
fn sum(metric: &Metric, plus: &[f64], minus: &[f64]) -> f64 {
    if is_reciprocal(metric) {
        let total =
            plus.iter().map(|v| 1.0 / v).sum::<f64>() - minus.iter().map(|v| 1.0 / v).sum::<f64>();
        return 1.0 / total.max(1.0 / DEEPEST);
    }
    // Two savings can add up to more than there is to save.
    (plus.iter().sum::<f64>() - minus.iter().sum::<f64>()).max(0.0)
}

impl RunValues<'_> {
    fn get(&self, label: &str, workload: &str) -> Option<f64> {
        self.stacks.get(label)?.get(workload).copied()
    }

    /// `sum` of the stacks called `plus` and `minus`, if all were measured.
    fn sum(
        &self,
        metric: &Metric,
        workload: &str,
        plus: &[String],
        minus: &[String],
    ) -> Option<f64> {
        let values = |labels: &[String]| -> Option<Vec<f64>> {
            labels.iter().map(|l| self.get(l, workload)).collect()
        };
        Some(sum(metric, &values(plus)?, &values(minus)?))
    }

    /// Whether the run has every one of `labels`.
    fn has(&self, labels: &[String]) -> bool {
        labels.iter().all(|l| self.stacks.contains_key(l.as_str()))
    }
}

/// The stacks each run has in `metric`, newest first.
fn index<'a>(runs: &'a [Run], metric: &Metric) -> Vec<RunValues<'a>> {
    runs.iter()
        .filter_map(|run| {
            let mut stacks: BTreeMap<&str, Values> = BTreeMap::new();
            if metric.key == metrics::TIME {
                for b in run.benchmarks.iter().filter(|b| b.component == STACK) {
                    stacks
                        .entry(&b.implementation)
                        .or_default()
                        .insert(&b.workload, b.mean_ns);
                }
            }
            for m in run.measurements.iter().filter(|m| m.metric == metric.key) {
                if let (Some((STACK, label)), Some(value)) =
                    (m.implementation.split_once('/'), m.value)
                {
                    stacks
                        .entry(label)
                        .or_default()
                        .insert(m.workload.as_deref().unwrap_or_default(), value);
                }
            }
            stacks.contains_key(BASELINE).then_some(RunValues {
                id: &run.id,
                stacks,
            })
        })
        .collect()
}

/// Every stack measured in `metric` along with the `std` stack, by label. Each
/// is taken from the newest run (`runs` is newest first) that has what it is
/// compared with, or else from the newest that has it.
pub fn combine<'a>(runs: &'a [Run], metric: &Metric) -> Vec<Combined<'a>> {
    let indexed = index(runs, metric);
    let mut labels: Vec<&str> = indexed
        .iter()
        .flat_map(|run| run.stacks.keys().copied())
        .collect();
    labels.sort_unstable();
    labels.dedup();
    labels
        .into_iter()
        .filter_map(|label| stack_in(&indexed, metric, label))
        .collect()
}

fn stack_in<'a>(runs: &[RunValues<'a>], metric: &Metric, label: &'a str) -> Option<Combined<'a>> {
    let selection = stack::from_label(label).ok()?;
    let chosen = choices(&selection);
    let kind = kind(&chosen);
    let (mut plus, mut minus): (Vec<String>, Vec<String>) = effects(&selection).into_iter().unzip();
    plus.push(BASELINE.to_owned());
    // Whatever is on both sides needs no measurement.
    minus.retain(|label| match plus.iter().position(|l| l == label) {
        Some(at) => {
            plus.remove(at);
            false
        }
        None => true,
    });

    let has = |run: &&RunValues| run.stacks.contains_key(label);
    let run = runs
        .iter()
        .filter(has)
        .find(|run| run.has(&plus) && run.has(&minus))
        .or_else(|| runs.iter().find(has))?;

    let own = &run.stacks[label];
    // (measured, std), (predicted, std) and (measured, predicted).
    let (mut ratio, mut predicted, mut interaction) = (Vec::new(), Vec::new(), Vec::new());
    for (workload, value) in own {
        let Some(std) = run.get(BASELINE, workload) else {
            continue;
        };
        ratio.push((*value, std));
        if let (Some(_), Some(sum)) = (kind, run.sum(metric, workload, &plus, &minus)) {
            predicted.push((sum, std));
            interaction.push((*value, sum));
        }
    }

    let mut beyond = Vec::new();
    if chosen.len() == 3 {
        let without = |keep: &[usize]| reduced(&selection, &chosen, keep);
        let plus = [
            without(&[0, 1]),
            without(&[0, 2]),
            without(&[1, 2]),
            without(&[]),
        ];
        let minus = [without(&[0]), without(&[1]), without(&[2])];
        for (workload, value) in own {
            if let Some(sum) = run.sum(metric, workload, &plus, &minus) {
                beyond.push((*value, sum));
            }
        }
    }

    Some(Combined {
        label,
        choices: chosen,
        kind,
        run: run.id,
        ratio: metrics::ratio(metric, &ratio)?,
        predicted: metrics::ratio(metric, &predicted),
        interaction: metrics::ratio(metric, &interaction),
        beyond_pairs: metrics::ratio(metric, &beyond),
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::run::{Benchmark, Measurement};

    pub fn time(label: &str, workload: &str, mean: f64) -> Benchmark {
        Benchmark {
            id: format!("stack/{label}/{workload}"),
            component: STACK.into(),
            implementation: label.into(),
            workload: workload.into(),
            mean_ns: mean,
            median_ns: mean,
            std_dev_ns: 1.0,
            throughput: None,
        }
    }

    pub fn timed(id: &str, benchmarks: Vec<Benchmark>) -> Run {
        Run {
            id: id.into(),
            benchmarks,
            ..Run::default()
        }
    }

    pub fn measured(id: &str, metric: &str, values: &[(&str, f64)]) -> Run {
        Run {
            id: id.into(),
            measurements: values
                .iter()
                .map(|(label, value)| Measurement::new(metric, &format!("stack/{label}"), *value))
                .collect(),
            ..Run::default()
        }
    }

    fn find<'a>(all: &'a [Combined<'a>], label: &str) -> &'a Combined<'a> {
        all.iter().find(|c| c.label == label).unwrap()
    }

    fn close(value: Option<f64>, expected: f64) {
        assert!(
            value.is_some_and(|v| (v - expected).abs() < 1e-9),
            "{value:?} is not {expected}"
        );
    }

    fn metric(key: &str) -> &'static Metric {
        metrics::find(key).unwrap()
    }

    #[test]
    fn rows_are_predicted_to_add_what_they_add_alone() {
        let runs = [timed(
            "1",
            vec![
                time("std", "a", 100.0),
                time("std", "b", 10.0),
                time("reader=nom", "a", 150.0),
                time("reader=nom", "b", 10.0),
                time("env=fnv", "a", 80.0),
                time("env=fnv", "b", 10.0),
                // a: 100 + 50 - 20 = 130 predicted, half of that measured;
                // b: as predicted. The mean of 1/2 and 1 is 1/sqrt(2).
                time("reader=nom,env=fnv", "a", 65.0),
                time("reader=nom,env=fnv", "b", 10.0),
            ],
        )];
        let all = combine(&runs, metric(metrics::TIME));
        let pair = find(&all, "reader=nom,env=fnv");
        assert_eq!(pair.kind, Some(Kind::RowPair));
        close(pair.interaction, 0.5_f64.sqrt());
        close(pair.predicted, 1.3_f64.sqrt());
        close(Some(pair.ratio), 0.65_f64.sqrt());
        let single = find(&all, "reader=nom");
        assert_eq!((single.kind, single.predicted), (None, None));
    }

    #[test]
    fn parts_are_compared_with_the_row_that_takes_them() {
        let runs = [measured(
            "1",
            "instr.count",
            &[
                ("std", 100.0),
                ("env=parts", 110.0),
                ("env=parts,symbols=lasso", 130.0),
                ("env=parts,hasher=fnv", 60.0),
                // 100 + 10 + 20 - 50 = 80.
                ("env=parts,symbols=lasso,hasher=fnv", 100.0),
            ],
        )];
        let all = combine(&runs, metric("instr.count"));
        // The row is there for the part and not a choice, so this is no pair.
        assert_eq!(find(&all, "env=parts,hasher=fnv").kind, None);
        let both = find(&all, "env=parts,symbols=lasso,hasher=fnv");
        assert_eq!(both.kind, Some(Kind::EnvParts));
        assert_eq!(both.choices.len(), 2);
        close(both.predicted, 0.8);
        close(both.interaction, 1.25);
    }

    #[test]
    fn three_rows_are_also_compared_with_their_pairs() {
        let runs = [measured(
            "1",
            "size.binary",
            &[
                ("std", 100.0),
                ("reader=nom", 120.0),
                ("printer=itoa", 110.0),
                ("env=fnv", 105.0),
                ("reader=nom,printer=itoa", 125.0),
                ("reader=nom,env=fnv", 125.0),
                ("printer=itoa,env=fnv", 115.0),
                // Rows alone: 100 + 20 + 10 + 5 = 135. With the pairs:
                // 125 + 125 + 115 - 120 - 110 - 105 + 100 = 130.
                ("reader=nom,printer=itoa,env=fnv", 130.0),
            ],
        )];
        let all = combine(&runs, metric("size.binary"));
        let three = find(&all, "reader=nom,printer=itoa,env=fnv");
        assert_eq!(three.kind, Some(Kind::RowTriple));
        close(three.predicted, 1.35);
        close(three.interaction, 130.0 / 135.0);
        close(three.beyond_pairs, 1.0);
        assert_eq!(find(&all, "reader=nom,env=fnv").beyond_pairs, None);
    }

    #[test]
    fn nesting_adds_up_in_stack_per_level() {
        let runs = [measured(
            "1",
            "limit.depth",
            &[
                ("std", 1000.0),
                ("reader=nom", 500.0),
                ("env=fnv", 500.0),
                // 1/1000 + 1/1000 + 1/1000 per level.
                ("reader=nom,env=fnv", 250.0),
                ("stack-guard=stacker", 131_072.0),
                ("reader=stacker", 131_072.0),
                // Less than nothing per level is no limit.
                ("reader=stacker,stack-guard=stacker", 131_072.0),
            ],
        )];
        let all = combine(&runs, metric("limit.depth"));
        close(find(&all, "reader=nom,env=fnv").interaction, 0.75);
        close(
            find(&all, "reader=stacker,stack-guard=stacker").interaction,
            1.0,
        );
    }

    #[test]
    fn everything_compared_comes_from_one_run() {
        // The newer run lacks a single, so the pair comes from the older one.
        let runs = [
            measured(
                "2",
                "deps.count",
                &[
                    ("std", 1.0),
                    ("reader=nom", 9.0),
                    ("reader=nom,env=fnv", 9.0),
                ],
            ),
            measured(
                "1",
                "deps.count",
                &[
                    ("std", 0.0),
                    ("reader=nom", 2.0),
                    ("env=fnv", 1.0),
                    ("reader=nom,env=fnv", 2.0),
                ],
            ),
            // No `std`, so of no use.
            measured("0", "deps.count", &[("env=lasso", 3.0)]),
        ];
        let all = combine(&runs, metric("deps.count"));
        let pair = find(&all, "reader=nom,env=fnv");
        assert_eq!(pair.run, "1");
        // One is added to both sides: (2 + 1) / (3 + 1).
        close(pair.interaction, 0.75);
        assert_eq!(find(&all, "reader=nom").run, "2");
        assert!(all.iter().all(|c| c.label != "env=lasso"));
    }

    #[test]
    fn a_missing_single_leaves_no_prediction() {
        let runs = [measured(
            "1",
            "alloc.blocks",
            &[("std", 9.0), ("reader=nom,env=fnv", 19.0)],
        )];
        let all = combine(&runs, metric("alloc.blocks"));
        let pair = find(&all, "reader=nom,env=fnv");
        close(Some(pair.ratio), 2.0);
        assert_eq!((pair.predicted, pair.interaction), (None, None));
    }
}

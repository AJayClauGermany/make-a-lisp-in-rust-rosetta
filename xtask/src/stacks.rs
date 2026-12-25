//! The stacks section of the results page: whole interpreters built from
//! combinations of rows, and whether rows interact.
//!
//! A stack's *ratio* is the geometric mean, over the workloads both were
//! measured on, of its time divided by the `std` stack's. What it is predicted
//! to be, and the *interaction*, come from [`interactions`]: below 1 the rows do
//! better together than apart (the compiler found something across them, or
//! they share work); above 1 they get in each other's way.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::interactions::{self, Combined, deviation, threshold};
use crate::metrics::{self, Metric};
use crate::report::{REPOSITORY, STACK, duration};
use crate::run::{Benchmark, Run};
use crate::{chart, combinations};

/// More stacks than this and only the interesting ones are listed: the charts
/// would be wider than the page, and the table longer than anybody reads.
const MAX_LISTED: usize = 40;

/// How many of the fastest, and how many of those that interact, are listed
/// then.
const MAX_OF_EACH: usize = 20;

/// `ln(stack / std)` per workload, for the workloads both measured.
pub fn log_ratios(stack: &[&Benchmark], std: &[&Benchmark]) -> BTreeMap<String, f64> {
    stack
        .iter()
        .filter_map(|b| {
            let base = std.iter().find(|x| x.workload == b.workload)?;
            (b.mean_ns > 0.0 && base.mean_ns > 0.0)
                .then(|| (b.workload.clone(), (b.mean_ns / base.mean_ns).ln()))
        })
        .collect()
}

/// `e` to the mean of `logs`, or `None` if there are none.
#[allow(clippy::cast_precision_loss)] // A handful of workloads.
pub fn geo_mean(logs: impl IntoIterator<Item = f64>) -> Option<f64> {
    let logs: Vec<f64> = logs.into_iter().collect();
    (!logs.is_empty()).then(|| (logs.iter().sum::<f64>() / logs.len() as f64).exp())
}

/// Render the section from the newest run that measured stacks.
///
/// # Panics
///
/// If run time is not in the catalogue of metrics.
pub fn render(out: &mut String, run: Option<&Run>) {
    out.push_str("## Stacks\n\n");
    out.push_str(
        "A stack is a whole interpreter built from one row of each component and\n\
         compiled as one unit, so these numbers include what the compiler made of\n\
         the combination. Each stack is timed on the evaluation programs and the\n\
         REPL session, and compared with the all-`std` stack. *Ratio* is the\n\
         geometric mean of its time over the `std` stack's; for a stack of several\n\
         non-`std` rows, *predicted* adds to `std` what each row adds or saves on\n\
         its own, and *interaction* is measured over predicted: below 1× the rows\n\
         do better together than apart, above 1× worse. Interactions within 5%\n\
         are marked as noise. See [Stacks](stacks.md) for how to run other\n\
         combinations, and [Combinations](combinations.md) for every metric.\n\n",
    );
    let Some(run) = run else {
        out.push_str(
            "No stack run has been recorded yet. `cargo xtask bench --stacks sweep`\n\
             records the `std` stack and every row swapped into it alone;\n\
             `cargo xtask bench --stacks 'reader=* env=*'` records combinations.\n\n",
        );
        return;
    };
    let results = format!("{REPOSITORY}/blob/main/runs/{}/results.json", run.id);
    let _ = writeln!(
        out,
        "From run [`{}`]({results}) on `{}`.\n",
        run.id, run.host.name
    );

    let metric = metrics::find(metrics::TIME).expect("run time is a metric");
    let mut rows = interactions::combine(std::slice::from_ref(run), metric);
    rows.sort_by(|a, b| {
        a.ratio
            .total_cmp(&b.ratio)
            .then_with(|| a.label.cmp(b.label))
    });

    if rows.len() > MAX_LISTED {
        let shown = interesting(&rows, metric);
        let _ = writeln!(
            out,
            "It has {} stacks. Listed are the {MAX_OF_EACH} fastest, `std`, and the {MAX_OF_EACH} strongest\n\
             interactions beyond {}, if there are any. The [combinations page]({})\n\
             has every pair, and [`results.json`]({results}) every benchmark.\n",
            rows.len(),
            combinations::percent(threshold(metric)),
            combinations::LINK,
        );
        render_table(out, &shown, metric);
        return;
    }

    let mut by_label: BTreeMap<&str, Vec<&Benchmark>> = BTreeMap::new();
    for b in run.benchmarks.iter().filter(|b| b.component == STACK) {
        by_label.entry(&b.implementation).or_default().push(b);
    }
    let order: Vec<&str> = rows.iter().map(|r| r.label).collect();
    let measured: Vec<&Benchmark> = by_label.values().flatten().copied().collect();
    if let Some(charts) = chart::render("Stacks", &order, &measured) {
        out.push_str(&charts);
        out.push('\n');
    }
    render_table(out, &rows.iter().collect::<Vec<_>>(), metric);

    out.push_str("<details><summary>Every stack benchmark</summary>\n\n");
    out.push_str("| stack | workload | mean | std dev |\n|---|---|---:|---:|\n");
    for row in &rows {
        for b in &by_label[row.label] {
            let _ = writeln!(
                out,
                "| `{}` | `{}` | {} | {} |",
                row.label,
                b.workload,
                duration(b.mean_ns),
                duration(b.std_dev_ns)
            );
        }
    }
    out.push_str("\n</details>\n\n");
}

/// The fastest stacks, `std`, and the ones with the strongest interactions, in
/// the order of `rows`.
fn interesting<'a, 'b>(rows: &'b [Combined<'a>], metric: &Metric) -> Vec<&'b Combined<'a>> {
    let mut strongest: Vec<(f64, &str)> = rows
        .iter()
        .filter_map(|row| Some((deviation(row.interaction?), row.label)))
        .filter(|(deviation, _)| *deviation > threshold(metric))
        .collect();
    strongest.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    strongest.truncate(MAX_OF_EACH);
    rows.iter()
        .enumerate()
        .filter(|(i, row)| {
            *i < MAX_OF_EACH
                || row.label == chart::BASELINE
                || strongest.iter().any(|(_, label)| *label == row.label)
        })
        .map(|(_, row)| row)
        .collect()
}

/// The ratio / predicted / interaction table.
fn render_table(out: &mut String, rows: &[&Combined], metric: &Metric) {
    out.push_str("| stack | ratio | predicted | interaction |\n|---|---:|---:|---|\n");
    for row in rows {
        let (predicted, interaction) = match (row.predicted, row.interaction) {
            (Some(p), Some(i)) => {
                let verdict = combinations::verdict(metric, i).unwrap_or("noise");
                (format!("{p:.3}×"), format!("{i:.3}× ({verdict})"))
            }
            _ if row.kind.is_some() => ("-".to_owned(), "singles not measured".to_owned()),
            _ => ("-".to_owned(), String::new()),
        };
        let _ = writeln!(
            out,
            "| `{}` | {:.3}× | {predicted} | {interaction} |",
            row.label, row.ratio
        );
    }
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interactions::tests::{time as bench, timed};

    #[test]
    fn interaction_is_measured_over_the_sum_of_singles() {
        let run = timed(
            "20260102-030405-box",
            vec![
                bench("std", "rep/fib", 100.0),
                bench("reader=nom", "rep/fib", 110.0),
                bench("env=fnv", "rep/fib", 80.0),
                // Predicted 100 + 10 - 20 = 90; measured 70: better together.
                bench("reader=nom,env=fnv", "rep/fib", 70.0),
                // No single for printer=itoa.
                bench("printer=itoa,env=fnv", "rep/fib", 75.0),
            ],
        );
        let mut out = String::new();
        render(&mut out, Some(&run));
        assert!(
            out.contains("| `reader=nom,env=fnv` | 0.700× | 0.900× | 0.778× (better together) |"),
            "{out}"
        );
        assert!(out.contains("| `printer=itoa,env=fnv` | 0.750× | - | singles not measured |"));
        assert!(out.contains("| `std` | 1.000× | - |  |"));
        // Sorted fastest first.
        assert!(out.find("| `reader=nom,env=fnv`").unwrap() < out.find("| `std` |").unwrap());
        assert!(out.contains("Every stack benchmark"));
    }

    #[test]
    fn a_long_list_is_cut_to_what_matters() {
        let mut benchmarks = vec![bench("std", "w", 100.0), bench("printer=itoa", "w", 100.0)];
        let singles = mal::stack::names(mal_traits::Component::Env.into(), mal_traits::Step::Mal);
        let readers = ["nom", "pest", "peg", "winnow"];
        for reader in readers {
            benchmarks.push(bench(&format!("reader={reader}"), "w", 200.0));
        }
        for env in &singles[1..] {
            benchmarks.push(bench(&format!("env={env}"), "w", 100.0));
            for reader in readers {
                // Predicted 200; only the pair of peg and fnv is off.
                let time = if (reader, *env) == ("peg", "fnv") {
                    300.0
                } else {
                    200.0
                };
                benchmarks.push(bench(&format!("reader={reader},env={env}"), "w", time));
            }
        }
        let mut out = String::new();
        render(&mut out, Some(&timed("1", benchmarks)));
        assert!(!out.contains("Every stack benchmark"));
        assert!(out.contains("| `std` |"));
        assert!(
            out.contains("| `reader=peg,env=fnv` | 3.000× | 2.000× | 1.500× (worse together) |")
        );
        assert_eq!(out.matches("| `").count(), MAX_OF_EACH + 1);
    }

    #[test]
    fn says_how_to_record_when_nothing_is_measured() {
        let mut out = String::new();
        render(&mut out, None);
        assert!(out.contains("cargo xtask bench --stacks sweep"));
    }
}

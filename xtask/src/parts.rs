//! The parts section of the results page: the jobs inside the components,
//! each timed with every other part of its component left at `std`.

use std::fmt::Write as _;

use mal_traits::Part;

use crate::chart;
use crate::report::{duration, throughput};
use crate::run::{Benchmark, Run};
use crate::stacks::{geo_mean, log_ratios};

/// What `mal_bench::HIDING` is: the `std` stack compiled as one piece, and
/// behind trait objects.
const HIDING: &str = "hiding";

/// Whether `b` was recorded by the parts benchmarks.
pub fn is_part(b: &Benchmark) -> bool {
    b.component == HIDING || Part::ALL.iter().any(|part| part.slug() == b.component)
}

/// Render the section from the newest run that measured parts.
pub fn render(out: &mut String, run: Option<&Run>) {
    out.push_str("## Parts\n\n");
    out.push_str(
        "A [part](parts.md) is one job inside a component. Each implementation is\n\
         timed inside its component's `parts` row, with every other part at `std`,\n\
         so within a table only the part differs. *Ratio* is the geometric mean of\n\
         its time over the `std` part's. Lexers run the reader's workloads;\n\
         symbols, scope maps and hashers the environment's; stack guards and\n\
         observers the evaluation programs; the rest are called directly.\n\n",
    );
    let Some(run) = run else {
        out.push_str(
            "No run of the parts has been recorded yet; `cargo xtask bench --parts`\n\
             records one.\n\n",
        );
        return;
    };
    let _ = writeln!(
        out,
        "From run [`{}`]({}/blob/main/runs/{}/results.json) on `{}`: `{}`.\n",
        run.id,
        env!("CARGO_PKG_REPOSITORY"),
        run.id,
        run.host.name,
        run.command.join(" ")
    );

    for part in Part::ALL {
        let registered = mal::parts::implementations(part);
        let measured = of(run, part.slug());
        let _ = writeln!(out, "### {part}\n\n{}.\n", sentence(part.description()));
        if measured.is_empty() {
            out.push_str("Not timed.\n\n");
            continue;
        }
        let names: Vec<&str> = registered.iter().map(|imp| imp.name).collect();
        section(out, part.slug(), &names, &measured, |name| {
            registered
                .iter()
                .find(|imp| imp.name == name)
                .map_or("", |imp| imp.notes)
        });
    }

    let measured = of(run, HIDING);
    if !measured.is_empty() {
        out.push_str(
            "### Hiding the implementation\n\n\
             The `std` stack compiled as one piece, and the same stack with every\n\
             component behind a trait object: what running a combination that this\n\
             build has no compiled copy of costs.\n\n",
        );
        section(out, HIDING, &["std", "hidden"], &measured, |name| {
            if name == "std" {
                "monomorphised (`mal::stack`)"
            } else {
                "trait objects (`mal::dynamic`)"
            }
        });
    }
}

fn of<'a>(run: &'a Run, slot: &str) -> Vec<&'a Benchmark> {
    run.benchmarks
        .iter()
        .filter(|b| b.component == slot)
        .collect()
}

fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The ratios, a chart, and every number behind them.
fn section<'a>(
    out: &mut String,
    title: &str,
    names: &[&str],
    measured: &[&Benchmark],
    notes: impl Fn(&str) -> &'a str,
) {
    let of = |name: &str| -> Vec<&Benchmark> {
        measured
            .iter()
            .copied()
            .filter(|b| b.implementation == name)
            .collect()
    };
    let std = of(chart::BASELINE);
    out.push_str("| implementation | ratio | notes |\n|---|---:|---|\n");
    for name in names {
        let ratio = geo_mean(log_ratios(&of(name), &std).into_values())
            .map_or_else(|| "*not measured*".to_owned(), |r| format!("{r:.2}×"));
        let _ = writeln!(out, "| {name} | {ratio} | {} |", chart::esc(notes(name)));
    }
    out.push('\n');
    if let Some(charts) = chart::render(title, names, measured) {
        out.push_str(&charts);
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "<details><summary>Every {title} benchmark</summary>\n\n\
         | implementation | workload | mean | std dev | throughput |\n|---|---|---:|---:|---:|"
    );
    for name in names {
        for b in of(name) {
            let _ = writeln!(
                out,
                "| {name} | `{}` | {} | {} | {} |",
                b.workload,
                duration(b.mean_ns),
                duration(b.std_dev_ns),
                throughput(b)
            );
        }
    }
    out.push_str("\n</details>\n\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_are_told_from_components_and_stacks() {
        let bench = |component: &str| Benchmark {
            id: String::new(),
            component: component.into(),
            implementation: "std".into(),
            workload: "w".into(),
            mean_ns: 1.0,
            median_ns: 1.0,
            std_dev_ns: 0.0,
            throughput: None,
        };
        assert!(is_part(&bench("hasher")));
        assert!(is_part(&bench("hiding")));
        assert!(!is_part(&bench("reader")));
        assert!(!is_part(&bench("stack")));
        assert_eq!(HIDING, mal_bench::HIDING);
    }

    #[test]
    fn sections_show_ratios_and_what_is_missing() {
        let bench = |name: &str, mean_ns: f64| Benchmark {
            id: format!("hasher/{name}/w"),
            component: "hasher".into(),
            implementation: name.into(),
            workload: "w".into(),
            mean_ns,
            median_ns: mean_ns,
            std_dev_ns: 0.0,
            throughput: None,
        };
        let (std, fnv) = (bench("std", 10.0), bench("fnv", 5.0));
        let mut out = String::new();
        section(
            &mut out,
            "hasher",
            &["std", "fnv", "ahash"],
            &[&std, &fnv],
            |_| "note",
        );
        assert!(out.contains("| fnv | 0.50× | note |"), "{out}");
        assert!(out.contains("| ahash | *not measured* | note |"), "{out}");
        assert!(out.contains("| fnv | `w` | 5.00 ns |"), "{out}");
    }
}

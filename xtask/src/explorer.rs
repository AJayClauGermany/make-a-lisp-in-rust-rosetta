//! The explorer page: pick implementations of one component or part and see
//! them on every axis at once.
//!
//! The page is generated Markdown around the data as JSON; `docs/src/explorer.js`
//! and `explorer.css` draw it in the browser, with no library. The same
//! numbers are on the scorecards for readers without JavaScript.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::Result;
use crate::chart::BASELINE;
use crate::metrics::{ALL, Metric};
use crate::scores::{Score, SlotScores};

#[derive(Serialize)]
struct Data<'a> {
    baseline: &'a str,
    metrics: Vec<MetricData>,
    slots: Vec<SlotData<'a>>,
}

#[derive(Serialize)]
struct MetricData {
    key: &'static str,
    title: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    axis: Option<&'static str>,
    unit: &'static str,
    better: &'static str,
    smooth: f64,
    /// Compare only the largest size.
    largest: bool,
    what: &'static str,
}

#[derive(Serialize)]
struct SlotData<'a> {
    slug: &'static str,
    title: &'a str,
    part: bool,
    names: Vec<&'static str>,
    notes: Vec<&'static str>,
    scores: BTreeMap<&'static str, Scores<'a>>,
}

/// One metric of one slot. Lists run parallel to `names`, inner ones to
/// `workloads`.
#[derive(Serialize)]
struct Scores<'a> {
    workloads: Vec<&'a str>,
    ratios: Vec<Option<f64>>,
    values: Vec<Option<Vec<Option<f64>>>>,
    /// `std`'s values for the implementations that come from another run than
    /// the `std` in `values`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    std: BTreeMap<usize, Vec<Option<f64>>>,
    /// Remarks and reasons for not measuring.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    remarks: BTreeMap<usize, &'a str>,
}

/// Four significant digits: this is for looking at.
fn short(value: f64) -> f64 {
    format!("{value:.3e}").parse().unwrap_or(value)
}

/// Metrics that can be drawn.
fn drawable() -> impl Iterator<Item = &'static Metric> {
    ALL.iter().filter(|metric| metric.ratio)
}

fn scores<'a>(slot: &'a SlotScores, metric: &'static Metric) -> Scores<'a> {
    // Keyed by the points' own order, which puts sizes in numeric order.
    let mut workloads: Vec<&str> = Vec::new();
    for entry in &slot.entries {
        for point in slot.get(metric, entry.name).map_or(&[][..], Score::points) {
            if !workloads.contains(&point.workload.as_str()) {
                workloads.push(&point.workload);
            }
        }
    }
    let mut out = Scores {
        ratios: Vec::new(),
        values: Vec::new(),
        std: BTreeMap::new(),
        remarks: BTreeMap::new(),
        workloads,
    };
    let std_run = match slot.get(metric, BASELINE) {
        Some(Score::Measured { run, .. }) => Some(run),
        _ => None,
    };
    for (i, entry) in slot.entries.iter().enumerate() {
        let score = slot.get(metric, entry.name);
        let Some(score @ Score::Measured { run, points, .. }) = score else {
            out.ratios.push(None);
            out.values.push(None);
            if let Some(Score::Skipped(reason)) = score {
                out.remarks.insert(i, reason);
            }
            continue;
        };
        let along = |value: &dyn Fn(&crate::scores::Point) -> Option<f64>| {
            out.workloads
                .iter()
                .map(|w| points.iter().find(|p| p.workload == *w).and_then(value))
                .map(|v| v.map(short))
                .collect::<Vec<_>>()
        };
        let values = along(&|p| Some(p.value));
        let std = along(&|p| p.std);
        out.values.push(Some(values));
        if std_run != Some(run) && std.iter().any(Option::is_some) {
            out.std.insert(i, std);
        }
        out.ratios.push(score.ratio(metric).map(short));
        if let Some(text) = score.text() {
            out.remarks.insert(i, text);
        }
    }
    out
}

/// Render the page.
pub fn render(slots: &[SlotScores]) -> Result<String> {
    let data = Data {
        baseline: BASELINE,
        metrics: drawable()
            .map(|m| MetricData {
                key: m.key,
                title: m.title,
                axis: m.axis,
                unit: m.unit,
                better: m.better.label(),
                smooth: m.smooth,
                largest: m.largest_size,
                what: m.what,
            })
            .collect(),
        slots: slots
            .iter()
            .map(|slot| SlotData {
                slug: slot.slot.slug(),
                title: &slot.title,
                part: matches!(slot.slot, crate::subject::Slot::Part(_)),
                names: slot.entries.iter().map(|e| e.name).collect(),
                notes: slot.entries.iter().map(|e| e.notes).collect(),
                scores: drawable()
                    .map(|metric| (metric.key, scores(slot, metric)))
                    .filter(|(_, s)| s.values.iter().any(Option::is_some))
                    .collect(),
            })
            .collect(),
    };
    // One slot per line keeps the diffs readable, and `<` cannot end the
    // script element early.
    let json = serde_json::to_string(&data)?
        .replace('<', "\\u003c")
        .replace("{\"slug\":", "\n{\"slug\":")
        .replace("\"slots\":", "\n\"slots\":");
    Ok(format!(
        "# Explorer\n\n\
         <!-- Generated by `cargo xtask report` from the runs under `runs/`. Do not edit\n\
         by hand: CI checks that this page matches the generator. To change it, edit\n\
         `xtask/src/explorer.rs`, `docs/src/explorer.js` and `docs/src/explorer.css`. -->\n\n\
         Pick a component or part, switch its implementations on and off, and see\n\
         where each is better or worse than `{BASELINE}`. The address of this page follows\n\
         the selection, so a comparison can be linked. The\n\
         [scorecards](scorecards.md) have the same numbers as tables, and\n\
         [Metrics](metrics.md) says how they are measured.\n\n\
         <link rel=\"stylesheet\" href=\"explorer.css\">\n\
         <div class=\"mx\"><noscript>The explorer needs JavaScript; the scorecards do not.</noscript></div>\n\
         <script type=\"application/json\" class=\"mx-data\">\n{json}\n</script>\n\
         <script src=\"explorer.js\"></script>\n\n\
         ## Reading the radar\n\n\
         Each axis is one metric as a ratio to `{BASELINE}` on a logarithmic scale, turned so\n\
         that **further out is always better**. The dashed ring is `{BASELINE}`. Anything\n\
         beyond the chosen range is drawn at its edge as a hollow marker. A gap means the metric was\n\
         not measured. The area of a shape means nothing: it depends on which axes\n\
         are shown and in what order.\n"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scores::{self, tests::example};

    fn data(page: &str) -> serde_json::Value {
        let json = page.split("class=\"mx-data\">").nth(1).unwrap();
        serde_json::from_str(json.split("</script>").next().unwrap()).unwrap()
    }

    #[test]
    fn data_lists_run_parallel() {
        let page = render(&scores::collect(&example())).unwrap();
        let data = data(&page);
        for slot in data["slots"].as_array().unwrap() {
            let names = slot["names"].as_array().unwrap().len();
            for (key, scores) in slot["scores"].as_object().unwrap() {
                assert!(ALL.iter().any(|m| m.key == key));
                assert_eq!(scores["ratios"].as_array().unwrap().len(), names);
                let workloads = scores["workloads"].as_array().unwrap().len();
                for values in scores["values"].as_array().unwrap() {
                    assert!(values.is_null() || values.as_array().unwrap().len() == workloads);
                }
            }
        }
        let reader = &data["slots"][0];
        assert_eq!(reader["slug"], "reader");
        let size = &reader["scores"]["size.binary"];
        let at = |name: &str| {
            let names = reader["names"].as_array().unwrap();
            names.iter().position(|n| n == name).unwrap()
        };
        assert_eq!(size["ratios"][at("nom")], 3.0);
        // From the older run, so it brings that run's `std` along.
        assert_eq!(size["ratios"][at("pest")], 4.0);
        assert_eq!(size["std"][at("pest").to_string()][0], 100.0);
        assert!(size["std"].get(at("nom").to_string()).is_none());
        assert_eq!(
            reader["scores"]["limit.depth"]["remarks"][at("nom").to_string()],
            "crashes the process"
        );
    }

    #[test]
    fn renders_before_anything_is_recorded() {
        let page = render(&scores::collect(&[])).unwrap();
        assert!(data(&page)["slots"].as_array().unwrap().len() > 5);
    }
}

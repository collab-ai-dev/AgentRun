//! One table of several runs, a line for each: the arms of a comparison side by side, each run
//! over a node of its own settings.

use std::collections::BTreeSet;
use std::path::PathBuf;

use clap::Args;
use serde_json::Value;
use snafu::ResultExt as _;

use crate::density::error::{BadFileSnafu, ReadFileSnafu, Result};

/// The flags of the table.
#[derive(Clone, Debug, Args)]
pub struct PartsArgs {
    /// The reports of the runs.
    #[arg(required = true)]
    pub reports: Vec<PathBuf>,
}

/// The table of the runs that `args` names, tab-separated, with a header.
pub fn parts(args: &PartsArgs) -> Result<String> {
    let mut reports = Vec::new();
    for path in &args.reports {
        let text = std::fs::read_to_string(path).context(ReadFileSnafu { path })?;
        let report: Value = match serde_json::from_str(&text) {
            Ok(report) => report,
            Err(error) => {
                return BadFileSnafu {
                    path,
                    reason: error.to_string(),
                }
                .fail();
            }
        };
        if report["bench"] != "density" {
            return BadFileSnafu {
                path,
                reason: "it is no report of the density bench",
            }
            .fail();
        }
        reports.push(report);
    }
    Ok(table(&reports))
}

fn table(reports: &[Value]) -> String {
    let kinds: BTreeSet<&str> = reports
        .iter()
        .flat_map(|report| report["windows"].as_array().into_iter().flatten())
        .filter_map(|window| window["tally"]["kinds"].as_object())
        .flat_map(|kinds| kinds.keys().map(String::as_str))
        .collect();
    let mut header: Vec<String> = [
        "arm",
        "backend",
        "start",
        "sandboxes",
        "templates",
        "idle_mib",
        "worked_mib",
        "rested_mib",
        "faults",
    ]
    .map(str::to_owned)
    .to_vec();
    header.extend(kinds.iter().map(|kind| format!("{kind}_p50_ms")));
    let mut text = header.join("\t") + "\n";
    for report in reports {
        text.push_str(&row(report, &kinds).join("\t"));
        text.push('\n');
    }
    text
}

fn row(report: &Value, kinds: &BTreeSet<&str>) -> Vec<String> {
    let settings = &report["settings"];
    let none = || "-".to_owned();
    let word = |value: &Value| match value {
        Value::String(text) if text.is_empty() => none(),
        Value::String(text) => text.replace(['\t', '\n'], " "),
        Value::Null => none(),
        value => value.to_string(),
    };
    let windows: Vec<&Value> = (report["windows"].as_array().into_iter().flatten()).collect();
    // The last window of each sort: a guest still fills up in the first ones.
    let of = |kinds: &[&str]| {
        (windows.iter().rev()).find(|window| kinds.iter().any(|kind| window["kind"] == *kind))
    };
    let leaf =
        |kinds: &[&str]| of(kinds).map_or_else(none, |window| word(&window["cost"]["leaf_mib"]));
    let worked = of(&["work", "replay"]);
    let mut row = vec![
        word(&settings["arm"]),
        word(&report["burst"]["backend"]),
        word(&settings["start"]),
        word(&report["burst"]["usable"]),
        word(&settings["templates"]),
        leaf(&["idle"]),
        leaf(&["work", "replay"]),
        leaf(&["quiet"]),
        report["faults"].as_array().map_or(0, Vec::len).to_string(),
    ];
    row.extend(kinds.iter().map(|kind| {
        (worked.and_then(|window| window["tally"]["kinds"][kind]["guest_us"]["p50"].as_f64()))
            .map_or_else(none, |us| format!("{:.1}", us / 1e3))
    }));
    row
}

#[cfg(test)]
#[path = "parts.test.rs"]
mod tests;

//! What a run of the density bench writes: its report, and a log of the same parts, one JSON
//! object a line, each written as it happens. A run that is killed keeps every window it ended.

use std::fs::File;
use std::io::Write as _;
use std::path::Path;

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use snafu::ResultExt as _;

use crate::density::error::{Result, WriteFileSnafu};

/// The spread of times, in whole microseconds: nearest rank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Spread {
    pub count: usize,
    pub p50: u64,
    pub p75: u64,
    pub p90: u64,
    pub p99: u64,
    pub max: u64,
}

impl Spread {
    /// The spread of `times`; `None` where there are none.
    pub fn of(mut times: Vec<u64>) -> Option<Self> {
        times.sort_unstable();
        let max = *times.last()?;
        let rank = |percent: usize| {
            let rank = (percent * times.len()).div_ceil(100).max(1);
            times.get(rank - 1).copied().unwrap_or(max)
        };
        Some(Spread {
            count: times.len(),
            p50: rank(50),
            p75: rank(75),
            p90: rank(90),
            p99: rank(99),
            max,
        })
    }
}

/// The events that a run repeats: the report lists them, and holds the others once.
const LISTED: [&str; 3] = ["window", "sample", "vcpu_wait"];
/// The events that only the log holds: there is one for each command.
const LOGGED: [&str; 2] = ["played", "create"];

/// The report of a run as it grows, and its log.
#[derive(Debug)]
pub struct Journal {
    log: Option<File>,
    report: Mutex<Map<String, Value>>,
}

impl Journal {
    /// A journal whose log is `log`, made anew.
    pub fn open(log: Option<&Path>) -> Result<Self> {
        let log = (log)
            .map(|path| File::create(path).context(WriteFileSnafu { path }))
            .transpose()?;
        Ok(Journal {
            log,
            report: Mutex::default(),
        })
    }

    /// Keeps `part` as `event`. A log that takes no more lines ends nothing: the report has the
    /// same parts.
    pub fn keep(&self, event: &str, part: impl Serialize) {
        let part = serde_json::to_value(part).unwrap_or(Value::Null);
        let mut report = self.report.lock();
        if let Some(mut log) = self.log.as_ref() {
            let line = json!({"event": event, event: part}).to_string() + "\n";
            // One write of a whole line: a run that is killed leaves no half of one.
            let _ = log.write_all(line.as_bytes());
        }
        if LISTED.contains(&event) {
            let list = report
                .entry(format!("{event}s"))
                .or_insert_with(|| json!([]));
            if let Some(list) = list.as_array_mut() {
                list.push(part);
            }
        } else if !LOGGED.contains(&event) {
            report.insert(event.to_owned(), part);
        }
    }

    /// The report as it stands.
    pub fn report(&self) -> Value {
        Value::Object(self.report.lock().clone())
    }
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;

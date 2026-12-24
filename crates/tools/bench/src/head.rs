//! What every report of a bench opens with: the tree and the binary it measured, the host and its
//! load at the start and at the end, what the run counts for, and its metrics by name.
//!
//! The name of a metric is the same in every run of a bench with the same arguments, so that two
//! reports are compared metric by metric (`scripts/bench-compare.py`).

use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::authority::{Authority, Conditions, decide};
use crate::host::{Host, Pressure, SeenProcess, command_output, other_runs};

/// The version of the reports; results of two versions are not compared.
pub const SCHEMA: u32 = 2;

/// The binary that ran.
#[derive(Clone, Debug, Serialize)]
pub struct Build {
    /// The tree the binary was built from, where the build named it. Not the tree the run is in:
    /// of two binaries in one run, each names its own.
    pub commit: Option<&'static str>,
    /// `release`, or `debug` for a build with debug assertions.
    pub profile: &'static str,
    pub binary_sha256: Option<String>,
}

impl Build {
    fn read() -> Self {
        let binary = std::env::current_exe().and_then(std::fs::read).ok();
        Build {
            commit: option_env!("AGENTRUN_BUILD_COMMIT"),
            profile: if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            },
            binary_sha256: binary.map(|bytes| hex::encode(Sha256::digest(bytes))),
        }
    }
}

/// The host at one moment.
#[derive(Clone, Debug, Serialize)]
pub struct Moment {
    pub at: String,
    /// The processes that ran or waited to run, averaged over one, five and fifteen minutes.
    pub load: Option<[f64; 3]>,
    pub pressure: Option<Pressure>,
    /// The VMMs, nodes and benches that ran beside this one; `None` where the host's process table
    /// could not be read.
    pub other_runs: Option<Vec<SeenProcess>>,
}

impl Moment {
    fn now() -> Self {
        let load = if cfg!(target_os = "linux") {
            std::fs::read_to_string("/proc/loadavg").ok()
        } else {
            command_output("sysctl", &["-n", "vm.loadavg"])
        };
        Moment {
            at: jiff::Timestamp::now().to_string(),
            load: load.as_deref().and_then(loads),
            pressure: Pressure::read(),
            other_runs: other_runs(),
        }
    }

    fn quiet(&self) -> bool {
        self.other_runs.as_ref().is_some_and(Vec::is_empty)
    }
}

/// The three averages of `/proc/loadavg`, or of `sysctl vm.loadavg`, which puts them in braces.
fn loads(text: &str) -> Option<[f64; 3]> {
    let mut words = text
        .split_whitespace()
        .filter(|word| !matches!(*word, "{" | "}"))
        .map(|word| word.parse().ok());
    Some([words.next()??, words.next()??, words.next()??])
}

/// Which way a metric is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Better {
    Lower,
    Higher,
}

/// One figure of a report.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Metric {
    pub value: f64,
    pub unit: &'static str,
    pub better: Better,
}

/// The figures of a report, by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Metrics(BTreeMap<String, Metric>);

impl Metrics {
    /// A figure that is better when it is lower: a time, a size. One that was not measured is
    /// left out.
    pub fn lower(&mut self, name: impl Into<String>, value: Option<f64>, unit: &'static str) {
        self.put(name.into(), value, unit, Better::Lower);
    }

    /// A figure that is better when it is higher: a rate.
    pub fn higher(&mut self, name: impl Into<String>, value: Option<f64>, unit: &'static str) {
        self.put(name.into(), value, unit, Better::Higher);
    }

    fn put(&mut self, name: String, value: Option<f64>, unit: &'static str, better: Better) {
        if let Some(value) = value.filter(|value| value.is_finite()) {
            self.0.insert(
                name,
                Metric {
                    value,
                    unit,
                    better,
                },
            );
        }
    }

    /// The figure of a name.
    pub fn get(&self, name: &str) -> Option<&Metric> {
        self.0.get(name)
    }

    /// Whether no figure was measured.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A result that names its figures.
pub trait Figures {
    /// Puts every figure of the result into `metrics`, each under a name of its own.
    fn figures(&self, metrics: &mut Metrics);
}

/// A whole report: its head, its figures by name, and the result as the bench shaped it.
#[derive(Debug, Serialize)]
pub struct Report<T> {
    #[serde(flatten)]
    pub head: Head,
    pub metrics: Metrics,
    #[serde(flatten)]
    pub result: T,
}

/// The result of a bench that is a list of cells.
#[derive(Debug, Serialize)]
pub struct Cells<'a, C> {
    pub cells: &'a [C],
}

impl<C: Figures> Figures for Cells<'_, C> {
    fn figures(&self, metrics: &mut Metrics) {
        for cell in self.cells {
            cell.figures(metrics);
        }
    }
}

/// The head of a report.
#[derive(Clone, Debug, Serialize)]
pub struct Head {
    pub schema: u32,
    pub bench: String,
    pub build: Build,
    /// The commit of the tree the run was started in.
    pub commit: Option<String>,
    /// That tree differed from its commit.
    pub dirty: Option<bool>,
    pub command: Vec<String>,
    pub host: Host,
    pub start: Moment,
    pub end: Option<Moment>,
    pub authority: Authority,
    /// Every reason that kept the authority from a higher one.
    pub authority_reasons: Vec<&'static str>,
}

impl Head {
    /// The head of a run of `bench` that starts now. Until it is closed the run counts for nothing.
    pub fn open(bench: impl Into<String>, attested_exclusive: bool) -> Self {
        Head {
            schema: SCHEMA,
            bench: bench.into(),
            build: Build::read(),
            commit: command_output("git", &["rev-parse", "HEAD"]),
            dirty: std::process::Command::new("git")
                .args(["status", "--porcelain", "--untracked-files=no"])
                .output()
                .ok()
                .filter(|output| output.status.success())
                .map(|output| !output.stdout.trim_ascii().is_empty()),
            command: std::env::args().collect(),
            host: Host::read(attested_exclusive),
            start: Moment::now(),
            end: None,
            authority: Authority::NotAuthoritative,
            authority_reasons: vec!["the run did not end"],
        }
    }

    /// Ends the run and answers its report.
    pub fn report<T: Figures>(mut self, result: T) -> Report<T> {
        self.close();
        let mut metrics = Metrics::default();
        result.figures(&mut metrics);
        Report {
            head: self,
            metrics,
            result,
        }
    }

    /// Ends the run and prints the report of its cells.
    pub fn print<C: Figures + Serialize>(self, cells: &[C]) -> serde_json::Result<()> {
        println!(
            "{}",
            serde_json::to_string_pretty(&self.report(Cells { cells }))?
        );
        Ok(())
    }

    /// Notes the host at the end of the run and decides what the run counts for.
    pub fn close(&mut self) {
        let end = Moment::now();
        let complete = |moment: &Moment| moment.pressure.is_some_and(|p| p.complete());
        let decision = decide(&Conditions {
            debug_build: cfg!(debug_assertions),
            linux: cfg!(target_os = "linux"),
            nested_guest: self.host.nested_guest,
            simulated_vmm: false,
            attested_exclusive: self.host.attested_exclusive,
            pressure_readable: complete(&self.start) && complete(&end),
            stall_within_baseline: None,
            other_runs_seen: !(self.start.quiet() && end.quiet()),
        });
        self.host.shared = decision.authority != Authority::Exclusive;
        self.authority = decision.authority;
        self.authority_reasons = decision.reasons;
        self.end = Some(end);
    }
}

#[cfg(test)]
#[path = "head.test.rs"]
mod tests;

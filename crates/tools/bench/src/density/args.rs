//! The density bench's flags, and the refusals of a bad mix.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;

use crate::density::compare::CompareArgs;
use crate::density::guest::{AppTemplate, Kit};
use crate::density::lives::Lives;
use crate::density::mix::Mix;
use crate::density::parts::PartsArgs;

/// A host full of sandboxes that work, and what each of them costs.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-density", version)]
pub struct DensityArgs {
    #[command(subcommand)]
    pub command: Command,
}

/// What the bench does.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Makes sandboxes on a node that is up, has them rest and work, and reports what each costs.
    Run(Box<RunArgs>),
    /// Compares the commands of two runs call by call.
    Compare(CompareArgs),
    /// Makes one table of the reports of several runs, a line for each.
    Parts(PartsArgs),
}

/// How a sandbox starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// From its template's startup checkpoint.
    Restore,
    Boot,
}

/// What runs a command in a guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shell {
    /// The image's own shell service, behind its gateway.
    Service,
    /// The guest's agent, for an image that has no service: a sandbox is usable once it runs a
    /// command.
    Agent,
}

/// The flags of a run.
#[derive(Clone, Debug, Args, Serialize)]
pub struct RunArgs {
    /// The node's API.
    #[arg(long, default_value = "http://127.0.0.1:2670")]
    pub endpoint: String,
    /// The file of the caller's bearer token.
    #[arg(long)]
    #[serde(skip)]
    pub token_file: PathBuf,
    /// A template and the id its business service answers; repeated.
    #[arg(long = "template", value_name = "NAME[=ID]", conflicts_with = "kit")]
    pub templates: Vec<String>,
    /// The directory of a kit with its `templates.json`.
    #[arg(long)]
    pub kit: Option<PathBuf>,
    /// How many sandboxes.
    #[arg(long)]
    pub creates: u32,
    #[arg(long, value_enum, default_value_t = Start::Restore)]
    pub start: Start,
    /// The vCPUs of a boot.
    #[arg(long, default_value_t = 2)]
    pub vcpus: u32,
    /// The memory of a boot, in MiB.
    #[arg(long, default_value_t = 4096)]
    pub mem_mib: u32,
    #[arg(long, value_enum, default_value_t = Shell::Service)]
    pub shell: Shell,
    /// The guest port of the image's gateway.
    #[arg(long, default_value_t = 8080)]
    pub gateway_port: u16,
    /// The guest port of the business's own service.
    #[arg(long, default_value_t = 9900)]
    pub business_port: u16,
    #[arg(long, default_value_t = 300)]
    pub create_timeout_secs: u64,
    /// A sandbox is usable within this time of its create's request.
    #[arg(long, default_value_t = 300)]
    pub usable_timeout_secs: u64,
    /// The time between two calls of a step that has no answer yet.
    #[arg(long, default_value_t = 100)]
    pub poll_ms: u64,
    /// The window without work before the first one with work.
    #[arg(long, default_value_t = 120)]
    pub idle_secs: u64,
    /// The window without work after the last one with work.
    #[arg(long, default_value_t = 120)]
    pub quiet_secs: u64,
    /// The wait after the deletes, before what is left is read.
    #[arg(long, default_value_t = 30)]
    pub settle_secs: u64,
    /// The commands: light, heavy, read, all, walks, even, or KIND=SHARE,...
    #[arg(long, default_value = "walks")]
    #[serde(serialize_with = "shown")]
    pub mix: Mix,
    /// Each create asks its guest to give back its kernel's caches after so much rest; 0 asks
    /// nothing.
    #[arg(long, default_value_t = 0)]
    pub idle_reclaim_secs: u32,
    /// The mean pauses between two commands of a sandbox, one group of windows for each.
    #[arg(long, value_delimiter = ',', value_name = "SECS,...")]
    pub gaps_secs: Vec<f64>,
    /// The length of a window with work.
    #[arg(long, default_value_t = 300)]
    pub window_secs: u64,
    /// The windows for each mean pause.
    #[arg(long, default_value_t = 1)]
    pub windows: u32,
    /// The share of the sandboxes that work at a time; the working ones change with each window.
    #[arg(long, default_value_t = 100)]
    pub working_percent: u32,
    /// The limit of one command: 120 s, or 360 s in a replay.
    #[arg(long)]
    pub call_timeout_secs: Option<u64>,
    /// The median life of a sandbox; with --life-p99-secs.
    #[arg(long, requires = "life_p99_secs")]
    pub life_median_secs: Option<f64>,
    /// The life that 99 of 100 sandboxes stay below; with --life-median-secs.
    #[arg(long, requires = "life_median_secs")]
    pub life_p99_secs: Option<f64>,
    /// A directory of recorded work, one file for each template, named by its id.
    #[arg(long, conflicts_with = "gaps_secs")]
    pub replay: Option<PathBuf>,
    #[arg(long, default_value_t = 6)]
    pub replay_windows: u32,
    /// Replaces a sandbox after so many commands; 0 is never.
    #[arg(long, default_value_t = 0)]
    pub replace_after_commands: u32,
    /// The time between two readings of the host.
    #[arg(long, default_value_t = 5)]
    pub series_secs: u64,
    /// How many VMMs are looked at closely at the end of a window.
    #[arg(long, default_value_t = 64)]
    pub sharing_sample: usize,
    /// The run ends where less of the host's memory is available.
    #[arg(long, default_value_t = 10)]
    pub min_available_percent: u32,
    /// The node's system directory, which tells its empty VMMs from guests.
    #[arg(long)]
    pub system_dir: Option<PathBuf>,
    /// The node's cgroup, whose child `vms` holds a leaf for each VMM.
    #[arg(long)]
    pub cgroup: Option<PathBuf>,
    /// The node's configuration file, which tells its processes from another node's.
    #[arg(long)]
    pub node_config: Option<PathBuf>,
    /// Proves that each guest is a guest of its own.
    #[arg(long)]
    pub verify_instances: bool,
    /// Has the creates open their connections in the burst.
    #[arg(long)]
    pub connect_in_burst: bool,
    /// The operator attests that nothing else runs on the host.
    #[arg(long)]
    pub exclusive_host: bool,
    /// What was built and measured, for the report.
    #[arg(long)]
    pub commit: Option<String>,
    /// The report; standard output without it.
    #[arg(long)]
    pub output: Option<PathBuf>,
    /// The run's parts as they happen, one JSON object a line.
    #[arg(long)]
    pub log: Option<PathBuf>,
    /// The table of the commands that ran, one line each, which `compare` reads.
    #[arg(long)]
    pub played: Option<PathBuf>,
    /// The log of the programs of others that ran on the host, which `compare` reads.
    #[arg(long)]
    pub others: Option<PathBuf>,
    /// What this run is called among others, in the table that `parts` makes.
    #[arg(long, default_value = "")]
    pub arm: String,
    /// The node's log: the line in which it said the settings that its guests' memory depends on
    /// at its start is copied into the report.
    #[arg(long)]
    pub node_log: Option<PathBuf>,
    /// At the end of each window this many guests are asked what they keep: the free lists of their
    /// CPUs, the names their kernels remember, their page cache. After a rest they are also looked
    /// at for 30 s: which of their programs still work.
    #[arg(long, default_value_t = 0)]
    pub guest_sample: usize,
    /// Once the work is over, this many sandboxes are paused and resumed.
    #[arg(long, default_value_t = 0)]
    pub pause_sample: usize,
    /// How often the time that the guests' vCPUs wait for a CPU is read; 0 never.
    #[arg(long, default_value_t = 0)]
    pub vcpu_wait_secs: u64,
}

fn shown<S: serde::Serializer>(value: impl std::fmt::Display, to: S) -> Result<S::Ok, S::Error> {
    to.collect_str(&value)
}

impl RunArgs {
    /// Refuses a mix of flags that means nothing.
    pub fn check(&self) -> Result<(), String> {
        let ranges = [
            (self.creates >= 1, "--creates is at least 1"),
            (
                (1..=100).contains(&self.working_percent),
                "--working-percent is 1 to 100",
            ),
            (
                (1..=99).contains(&self.min_available_percent),
                "--min-available-percent is 1 to 99",
            ),
            (
                self.gaps_secs
                    .iter()
                    .all(|gap| gap.is_finite() && *gap > 0.0),
                "--gaps-secs are above 0",
            ),
            (self.window_secs >= 1, "--window-secs is at least 1"),
            (self.series_secs >= 1, "--series-secs is at least 1"),
            (
                self.poll_ms >= 1 && self.usable_timeout_secs >= 1 && self.create_timeout_secs >= 1,
                "--poll-ms, --create-timeout-secs and --usable-timeout-secs are at least 1",
            ),
            (
                self.windows >= 1 && self.replay_windows >= 1,
                "--windows and --replay-windows are at least 1",
            ),
            (
                self.replay.is_none() || self.shell == Shell::Service,
                "--replay plays recordings of the image's shell service",
            ),
            (
                self.replay.is_none() || self.replace_after_commands == 0,
                "a replay replaces a sandbox at the end of its recording, not --replace-after-commands",
            ),
        ];
        if let Some((_, why)) = ranges.iter().find(|(holds, _)| !holds) {
            return Err((*why).to_owned());
        }
        self.lives()?;
        Ok(())
    }

    /// The lives of the sandboxes; `None` where they live as long as the run.
    pub fn lives(&self) -> Result<Option<Lives>, String> {
        match (self.life_median_secs, self.life_p99_secs) {
            (Some(median), Some(p99)) => Lives::new(median, p99).map(Some),
            _ => Ok(None),
        }
    }

    /// The limit of one command.
    pub fn call_timeout(&self) -> Duration {
        let of_kind = if self.replay.is_some() { 360 } else { 120 };
        Duration::from_secs(self.call_timeout_secs.unwrap_or(of_kind))
    }

    /// The templates of the run, and the ports of the kit where one names them.
    pub fn templates(&self) -> Result<(Vec<AppTemplate>, u16, u16), String> {
        if let Some(dir) = &self.kit {
            let kit = Kit::read(dir)?;
            return Ok((kit.templates, kit.gateway_port, kit.business_port));
        }
        let templates = self
            .templates
            .iter()
            .map(|text| match text.split_once('=') {
                Some((name, id)) if !name.is_empty() && !id.is_empty() => Ok(AppTemplate {
                    name: name.to_owned(),
                    id: id.to_owned(),
                }),
                None if self.shell == Shell::Agent && !text.is_empty() => Ok(AppTemplate {
                    name: text.clone(),
                    id: text.clone(),
                }),
                _ => Err(format!(
                    "--template {text:?}: NAME=ID, the id that its business service answers"
                )),
            })
            .collect::<Result<Vec<_>, String>>()?;
        if templates.is_empty() {
            return Err("a run needs --kit, or --template".to_owned());
        }
        Ok((templates, self.gateway_port, self.business_port))
    }
}

#[cfg(test)]
#[path = "args.test.rs"]
mod tests;

//! One run against a node that is up: all sandboxes created at once, a window at rest, the windows
//! with work, a window at rest again, and the deletes, with what a sandbox costs at the end of
//! each.
//!
//! - Every part is kept as it happens, so a run that is stopped keeps what it measured.
//! - The run guards its host: it stops before the memory is gone, deletes what it made and says
//!   why it ended.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_sdk::data_plane::ExecRequest;
use agentrun_sdk::{Client, PageQuery, RetryPolicy, SandboxId};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{Value, json};
use snafu::ResultExt as _;
use tokio::sync::Barrier;
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::authority::{Conditions, decide};
use crate::density::args::RunArgs;
use crate::density::beside::{Others, VcpuTimes};
use crate::density::compare::{OTHERS_EVERY_MS, heading};
use crate::density::error::{ReadFileSnafu, Result, UsageSnafu, WriteFileSnafu};
use crate::density::guest::{self, class_of};
use crate::density::kept::{self, Kept};
use crate::density::lives::{Replacement, Turnover};
use crate::density::mix;
use crate::density::pauses;
use crate::density::place::{
    Followed, Held, Load, Place, Played, Window, Work, append, follow, serves,
};
use crate::density::replay::Recordings;
use crate::density::report::{Journal, Spread};
use crate::density::restless;
use crate::density::sample::{Cost, HostSample, Sources, Vitals, spread_over};
use crate::density::windows::{Climb, Steady, climb};
use crate::head::{Figures, Head, Metrics};
use crate::host::{Pressure, other_runs};

/// The sandboxes that are asked one more thing at a time, after the work.
const WAVE: usize = 50;
/// The share of a run's commands that may fail before the run is no measurement.
const FAILED_MOST: f64 = 0.01;
/// Memory pressure above this, for so many readings of the guard in a row, is a host that
/// thrashes: every later time would be false.
const THRASHING_AVG10: f64 = 20.0;
const THRASHING_READINGS: u32 = 12;
/// How long the sandboxes rest before some of them are paused.
const REST_BEFORE_PAUSES: Duration = Duration::from_secs(60);
/// What a node's log line begins with that says the settings its guests' memory depends on.
const MEMORY_SETTINGS: &str = "what a guest's memory depends on:";
/// How often the guard reads the host.
const GUARD_EVERY: Duration = Duration::from_secs(5);

/// Why a run ended before its last window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    Memory,
    Pressure,
    Signal,
}

/// What the guard decides by one reading of the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Go,
    /// No new command starts, and the run ends.
    Stop(Why),
    /// So little is left that the commands that run are given up as well.
    Drop(Why),
}

/// The guard of the host that a run fills.
#[derive(Debug)]
pub struct Guard {
    min_available_percent: f64,
    thrashing: u32,
}

impl Guard {
    /// A guard that stops a run under `min_available_percent` of available memory.
    pub fn new(min_available_percent: u32) -> Self {
        Guard {
            min_available_percent: f64::from(min_available_percent),
            thrashing: 0,
        }
    }

    /// Judges one reading.
    pub fn judge(&mut self, vitals: &Vitals) -> Verdict {
        match vitals.available_percent() {
            Some(left) if left < self.min_available_percent / 2.0 => {
                return Verdict::Drop(Why::Memory);
            }
            Some(left) if left < self.min_available_percent => return Verdict::Stop(Why::Memory),
            _ => {}
        }
        let pressed = vitals
            .pressure_memory_some_avg10
            .is_some_and(|avg| avg > THRASHING_AVG10);
        self.thrashing = if pressed { self.thrashing + 1 } else { 0 };
        if self.thrashing >= THRASHING_READINGS {
            Verdict::Stop(Why::Pressure)
        } else {
            Verdict::Go
        }
    }
}

/// The report of a run and what is wrong with it.
#[derive(Debug)]
pub struct Outcome {
    pub report: Value,
    /// Each reason for which the run counts for nothing, or left something behind.
    pub faults: Vec<String>,
}

/// The parts of a report, and the figures that two reports are compared by.
#[derive(Debug, Serialize)]
struct Parts {
    #[serde(flatten)]
    parts: Value,
    #[serde(skip)]
    figures: Vec<(&'static str, Option<f64>, &'static str)>,
}

impl Figures for Parts {
    fn figures(&self, metrics: &mut Metrics) {
        for (name, value, unit) in &self.figures {
            metrics.lower(*name, *value, unit);
        }
    }
}

fn usage(message: String) -> crate::density::error::DensityError {
    UsageSnafu { message }.build()
}

/// The benches that run beside this one. The node that is measured and its VMMs are no other run.
fn other_benches() -> Option<usize> {
    let runs = other_runs()?;
    Some(
        runs.iter()
            .filter(|run| run.name.starts_with("agentrun-bench"))
            .count(),
    )
}

/// A run as it goes.
struct Run {
    args: RunArgs,
    load: Arc<Load>,
    journal: Arc<Journal>,
    sources: Sources,
    baseline: HostSample,
    places: Vec<Place>,
    /// The next window with work, from 0.
    number: u32,
    leaf_mib: Vec<f64>,
    calls: u64,
    failed: u64,
    undeleted: Vec<SandboxId>,
    faults: Vec<String>,
    stopped: Arc<Mutex<Option<Why>>>,
}

/// Runs the load of `args`.
pub async fn run(args: &RunArgs) -> Result<Outcome> {
    args.check().map_err(usage)?;
    let (templates, gateway_port, business_port) = args.templates().map_err(usage)?;
    let token = std::fs::read_to_string(&args.token_file).context(ReadFileSnafu {
        path: &args.token_file,
    })?;
    let recordings = match &args.replay {
        Some(dir) => {
            let ids = templates.iter().map(|template| template.id.as_str());
            Some(Recordings::read(dir, ids)?)
        }
        None => None,
    };
    let client = Client::builder(&args.endpoint)
        .token(token.trim())
        .retry_policy(RetryPolicy::NONE)
        .request_timeout(Duration::from_secs(args.create_timeout_secs))
        .build()
        .map_err(|error| usage(format!("{}: {error}", args.endpoint)))?;
    let journal = Arc::new(Journal::open(args.log.as_deref())?);
    let commands = recordings
        .as_ref()
        .map_or_else(mix::digest, Recordings::digest);
    if let Some(path) = &args.played {
        let now = u64::try_from(jiff::Timestamp::now().as_millisecond()).unwrap_or(0);
        std::fs::write(path, heading(&commands, now)).context(WriteFileSnafu { path })?;
    }
    if let Some(path) = &args.others {
        std::fs::write(path, "unix_ms\twhat\twho\n").context(WriteFileSnafu { path })?;
    }
    let head = Head::open("density", args.exclusive_host);
    let (benches, pressure) = (other_benches(), Pressure::read());
    let mut settings = serde_json::to_value(args).unwrap_or(Value::Null);
    settings["templates"] = json!(templates.len());
    settings["commands_digest"] = json!(commands);
    settings["node"] = json!(args.node_log.as_deref().and_then(said_settings));
    journal.keep("settings", settings);
    let load = Arc::new(Load {
        start: args.start,
        vcpus: args.vcpus,
        mem_mib: args.mem_mib,
        shell: args.shell,
        gateway_port,
        business_port,
        create_timeout: Duration::from_secs(args.create_timeout_secs),
        usable_timeout: Duration::from_secs(args.usable_timeout_secs),
        poll: Duration::from_millis(args.poll_ms),
        call_timeout: args.call_timeout(),
        idle_reclaim_secs: args.idle_reclaim_secs,
        mix: args.mix.clone(),
        places: args.creates,
        working_percent: args.working_percent,
        lives: args.lives().map_err(usage)?,
        recordings,
        replace_after: args.replace_after_commands,
        ..Load::new(client, templates)
    });
    let sources = Sources {
        system_dir: args.system_dir.clone(),
        cgroup: args.cgroup.clone(),
        node_config: args.node_config.clone(),
        closely: args.sharing_sample,
    };
    let baseline = sample(&sources, &load, true).await;
    journal.keep("baseline", baseline.line(&baseline));
    let mut run = Run {
        args: args.clone(),
        load,
        journal,
        sources,
        baseline,
        places: Vec::new(),
        number: 0,
        leaf_mib: Vec::new(),
        calls: 0,
        failed: 0,
        undeleted: Vec::new(),
        faults: Vec::new(),
        stopped: Arc::default(),
    };
    let mut watches = run.watch();
    run.measure().await;
    watches.shutdown().await;
    let judged = climb(&run.leaf_mib, run.args.working_percent);
    let mut report = head.report(run.parts(&judged));
    let decision = decide(&Conditions {
        debug_build: cfg!(debug_assertions),
        linux: cfg!(target_os = "linux"),
        nested_guest: report.head.host.nested_guest,
        simulated_vmm: false,
        attested_exclusive: args.exclusive_host,
        pressure_readable: pressure.as_ref().is_some_and(Pressure::complete)
            && Pressure::read().as_ref().is_some_and(Pressure::complete),
        stall_within_baseline: None,
        other_runs_seen: benches
            .zip(other_benches())
            .is_none_or(|(before, after)| before + after > 0),
    });
    report.head.host.shared = !decision.authority.is_authoritative();
    report.head.authority = decision.authority;
    report.head.authority_reasons = decision.reasons;
    Ok(Outcome {
        report: serde_json::to_value(&report).unwrap_or(Value::Null),
        faults: run.faults,
    })
}

/// What the node of the log at `path` said last of the settings that its guests' memory depends on.
fn said_settings(path: &Path) -> Option<String> {
    let log = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&log);
    let (_, said) = text.rsplit_once(MEMORY_SETTINGS)?;
    Some(said.lines().next()?.trim().to_owned())
}

/// A sample of the host, away from the runtime's own threads: it reads a file for each VMM.
async fn sample(sources: &Sources, load: &Load, closely: bool) -> HostSample {
    let (sources, began) = (sources.clone(), load.began.into_std());
    tokio::task::spawn_blocking(move || HostSample::take(&sources, began, closely))
        .await
        .unwrap_or_default()
}

/// Appends the programs of others that run now to the log at `path`.
fn note_others(others: &mut Others, sources: &Sources, path: &Path) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut lines = String::new();
    let at = jiff::Timestamp::now().as_millisecond();
    for (what, who) in others.read(sources) {
        lines.push_str(&format!("{at}\t{what}\t{who}\n"));
    }
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)?
        .write_all(lines.as_bytes())
}

/// Has the run end: no command starts any more.
fn stop(load: &Load, stopped: &Mutex<Option<Why>>, why: Why) {
    stopped.lock().get_or_insert(why);
    load.stop.cancel();
}

impl Run {
    /// The tasks beside the load: the series, the guard, and the signals that end the run.
    fn watch(&self) -> JoinSet<()> {
        let mut watches = JoinSet::new();
        let (load, journal) = (Arc::clone(&self.load), Arc::clone(&self.journal));
        let every = Duration::from_secs(self.args.series_secs);
        let mut before = self.baseline.vitals.clone();
        watches.spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                let now = Vitals::take(load.began.into_std());
                journal.keep("sample", now.line(&before));
                before = now;
            }
        });
        let (load, stopped) = (Arc::clone(&self.load), Arc::clone(&self.stopped));
        let mut guard = Guard::new(self.args.min_available_percent);
        watches.spawn(async move {
            loop {
                match guard.judge(&Vitals::take(load.began.into_std())) {
                    Verdict::Go => {}
                    Verdict::Stop(why) => stop(&load, &stopped, why),
                    Verdict::Drop(why) => {
                        stop(&load, &stopped, why);
                        load.drop_calls.cancel();
                        return;
                    }
                }
                tokio::time::sleep(GUARD_EVERY).await;
            }
        });
        if let Some(path) = self.args.others.clone() {
            let sources = self.sources.clone();
            let mut others = Others::default();
            watches.spawn(async move {
                loop {
                    let (sources, path) = (sources.clone(), path.clone());
                    let read = tokio::task::spawn_blocking(move || {
                        // A log that takes no more lines is no reason to end the run.
                        let _ = note_others(&mut others, &sources, &path);
                        others
                    });
                    others = read.await.unwrap_or_default();
                    tokio::time::sleep(Duration::from_millis(OTHERS_EVERY_MS)).await;
                }
            });
        }
        if self.args.vcpu_wait_secs > 0 {
            let every = Duration::from_secs(self.args.vcpu_wait_secs);
            let (sources, load) = (self.sources.clone(), Arc::clone(&self.load));
            let journal = Arc::clone(&self.journal);
            watches.spawn(async move {
                let mut before: Option<VcpuTimes> = None;
                loop {
                    let sources = sources.clone();
                    let read = tokio::task::spawn_blocking(move || VcpuTimes::take(&sources));
                    let now = read.await.unwrap_or_default();
                    if let Some(before) = &before {
                        let at_secs = load.began.elapsed().as_secs_f64();
                        let mut line = json!(now.since(before));
                        line["at_secs"] = json!((at_secs * 10.0).round() / 10.0);
                        journal.keep("vcpu_wait", line);
                    }
                    before = Some(now);
                    tokio::time::sleep(every).await;
                }
            });
        }
        let (load, stopped) = (Arc::clone(&self.load), Arc::clone(&self.stopped));
        watches.spawn(async move {
            use tokio::signal::unix::{SignalKind, signal};
            let (Ok(mut interrupt), Ok(mut terminate)) = (
                signal(SignalKind::interrupt()),
                signal(SignalKind::terminate()),
            ) else {
                return;
            };
            for again in [false, true] {
                tokio::select! {
                    _ = interrupt.recv() => {}
                    _ = terminate.recv() => {}
                }
                stop(&load, &stopped, Why::Signal);
                // The first signal waits for the commands that run, the second does not.
                if again {
                    load.drop_calls.cancel();
                }
            }
        });
        watches
    }

    fn held(&self) -> usize {
        (self.places.iter())
            .filter(|place| place.held.is_some())
            .count()
    }

    fn goes_on(&self) -> bool {
        !self.load.stop.is_cancelled()
    }

    async fn measure(&mut self) {
        self.burst().await;
        self.rest("idle", self.args.idle_secs).await;
        if self.args.verify_instances && self.goes_on() {
            self.verify_instances().await;
        }
        let gaps: Vec<Option<f64>> = match &self.args.replay {
            Some(_) => vec![None; self.args.replay_windows as usize],
            None => (self.args.gaps_secs.iter())
                .flat_map(|gap| vec![Some(*gap); self.args.windows as usize])
                .collect(),
        };
        if gaps.iter().any(Option::is_some) && self.goes_on() {
            self.check_mix().await;
        }
        for gap in gaps {
            if !self.goes_on() {
                break;
            }
            self.work(gap).await;
        }
        let worked = Instant::now();
        if self.number > 0 && self.goes_on() {
            self.rest("quiet", self.args.quiet_secs).await;
        }
        if self.args.pause_sample > 0 {
            // The pages of the last commands are written back by then.
            self.load.rest_until(worked + REST_BEFORE_PAUSES).await;
            if self.goes_on() {
                self.pause_some().await;
            }
        }
        self.end().await;
    }

    /// Every create at once. Each task holds a connection to the node before the first is sent.
    async fn burst(&mut self) {
        let creates = self.args.creates;
        let barrier = Arc::new(Barrier::new(creates as usize));
        let connects = !self.args.connect_in_burst;
        let mut tasks = JoinSet::new();
        for index in 0..creates {
            let (load, barrier) = (Arc::clone(&self.load), Arc::clone(&barrier));
            tasks.spawn(async move {
                if connects {
                    // The two waits have every connection be opened, none used twice.
                    barrier.wait().await;
                    let _ = load.client.list_templates(&PageQuery::default()).await;
                }
                barrier.wait().await;
                let template = &load.templates[index as usize % load.templates.len()];
                (index, follow(&load, template, Instant::now()).await)
            });
        }
        let mut followed: Vec<(u32, Followed)> = tasks.join_all().await;
        followed.sort_by_key(|(index, _)| *index);
        let templates = self.load.templates.len();
        let mut failures: BTreeMap<String, u64> = BTreeMap::new();
        for (index, one) in &mut followed {
            self.journal.keep(
                "create",
                json!({
                    "place": index, "create_us": one.create_us, "ready_us": one.ready_us,
                    "shell_us": one.shell_us, "usable_us": one.usable_us,
                    "failure": one.failure.as_ref().map(|(step, why)| format!("{step}: {why}")),
                    "runs": one.runs,
                }),
            );
            let mut held = one.held.take();
            if let Some((step, why)) = &one.failure {
                *failures.entry(format!("{step}: {why}")).or_default() += 1;
                if let Some(failed) = held.take()
                    && self.load.delete(&failed.id).await.is_err()
                {
                    self.undeleted.push(failed.id);
                }
            }
            self.places.push(Place::new(*index, templates, held));
        }
        let spread = |of: fn(&Followed) -> Option<u64>| {
            Spread::of(followed.iter().filter_map(|(_, one)| of(one)).collect())
        };
        let count = |of: fn(&Followed) -> bool| followed.iter().filter(|(_, one)| of(one)).count();
        let (created, usable) = (
            count(|one| one.create_us.is_some()),
            count(|one| one.usable_us.is_some()),
        );
        let wrong = count(|one| one.wrong_template);
        self.journal.keep(
            "burst",
            json!({
                "asked": creates, "created": created, "usable": usable, "wrong_template": wrong,
                "backend": followed.iter().find_map(|(_, one)| one.backend.clone()),
                "create_us": spread(|one| one.create_us), "ready_us": spread(|one| one.ready_us),
                "shell_us": spread(|one| one.shell_us), "usable_us": spread(|one| one.usable_us),
                "failures": failures,
            }),
        );
        if usable != creates as usize {
            self.faults.push(format!(
                "{creates} sandboxes were asked for, {created} created and {usable} usable: {failures:?}"
            ));
        }
        if wrong > 0 {
            self.faults
                .push(format!("{wrong} sandboxes run another template"));
        }
    }

    /// What some of the guests keep. It is asked once the window's sample is taken: to ask takes
    /// memory itself.
    async fn kept(&self) -> Option<Kept> {
        if self.args.guest_sample == 0 {
            return None;
        }
        Some(kept::read(&self.load, &self.some_guests()).await)
    }

    /// The guests that are asked, spread over all.
    fn some_guests(&self) -> Vec<SandboxId> {
        let held: Vec<SandboxId> = (self.places.iter())
            .filter_map(|place| place.held.as_ref().map(|held| held.id))
            .collect();
        spread_over(&held, self.args.guest_sample)
    }

    /// A window without work, of the kind `kind`.
    async fn rest(&mut self, kind: &'static str, seconds: u64) {
        if seconds == 0 || !self.goes_on() {
            return;
        }
        let start = sample(&self.sources, &self.load, true).await;
        let held = self.held();
        self.load
            .rest_until(Instant::now() + Duration::from_secs(seconds))
            .await;
        let end = sample(&self.sources, &self.load, true).await;
        let took = end.vitals.at_secs - start.vitals.at_secs;
        let cost = Cost::of(&self.baseline, &start, &end, held as f64, took);
        let kept = self.kept().await;
        let mut restless = None;
        if self.args.guest_sample > 0 {
            restless = Some(restless::read(&self.load, &self.some_guests()).await);
        }
        self.journal.keep("sample", end.line(&start));
        self.journal.keep(
            "window",
            json!({
                "kind": kind, "from_secs": start.vitals.at_secs, "seconds": took,
                "held_start": held, "held_end": held, "cost": cost, "guests": kept,
                "restless": restless,
            }),
        );
    }

    /// Runs every kind of the mix once, in one sandbox: a kind that the image cannot run would
    /// fail every one of its commands, and the run would measure something else.
    async fn check_mix(&mut self) {
        let load = Arc::clone(&self.load);
        let Some(place) = self.places.iter_mut().find(|place| place.held.is_some()) else {
            return;
        };
        let mut took = BTreeMap::new();
        let mut failed = Vec::new();
        for kind in load.mix.kinds() {
            match place.probe(&load, kind).await {
                Ok(us) => {
                    took.insert(kind.as_str(), us);
                }
                Err(why) => failed.push(format!("{}: {why}", kind.as_str())),
            }
        }
        self.journal
            .keep("mix_check", json!({"guest_us": took, "failed": failed}));
        if !failed.is_empty() {
            self.faults.push(format!(
                "the image does not run the mix, and no window with work was run: {failed:?}"
            ));
            load.stop.cancel();
        }
    }

    /// The next window with work: a mean pause of the mix, or recorded work.
    async fn work(&mut self, gap_secs: Option<f64>) {
        let start = sample(&self.sources, &self.load, true).await;
        let held_start = self.held();
        let opens = Instant::now();
        let window = Window {
            number: self.number,
            gap_secs,
            opens,
            deadline: opens + Duration::from_secs(self.args.window_secs),
        };
        self.number += 1;
        let mut tasks = JoinSet::new();
        for mut place in std::mem::take(&mut self.places) {
            let load = Arc::clone(&self.load);
            tasks.spawn(async move {
                let work = place.work(&load, window).await;
                (place, work)
            });
        }
        let mut done: Vec<(Place, Work)> = tasks.join_all().await;
        done.sort_by_key(|(place, _)| place.index());
        let end = sample(&self.sources, &self.load, true).await;
        let took = end.vitals.at_secs - start.vitals.at_secs;
        let mut played = Vec::new();
        let mut replacements: Vec<Replacement> = Vec::new();
        let mut given_up = 0;
        for (place, work) in done {
            self.places.push(place);
            played.extend(work.played);
            replacements.extend(work.replacements);
            self.undeleted.extend(work.undeleted);
            given_up += work.stopped;
        }
        let held_end = self.held();
        for one in &played {
            self.journal.keep("played", one);
        }
        if let Some(path) = &self.args.played
            && let Err(error) = append(path, &played)
        {
            self.faults
                .push(format!("the played table {}: {error}", path.display()));
        }
        let tally = Tally::of(&played);
        self.calls += tally.calls;
        self.failed += tally.failed;
        let held = (held_start + held_end) as f64 / 2.0;
        let cost = Cost::of(&self.baseline, &start, &end, held, took);
        self.leaf_mib.push(cost.leaf_mib);
        let kept = self.kept().await;
        self.journal.keep("sample", end.line(&start));
        self.journal.keep(
            "window",
            json!({
                "kind": if gap_secs.is_some() { "work" } else { "replay" },
                "number": window.number + 1, "gap_secs": gap_secs,
                "from_secs": start.vitals.at_secs, "seconds": took,
                "held_start": held_start, "held_end": held_end,
                "commands_a_second": tally.calls as f64 / took.max(1e-3),
                "tally": tally, "stopped": given_up,
                "turnover": Turnover::of(&replacements), "cost": cost, "guests": kept,
            }),
        );
    }

    /// Pauses and resumes some of the sandboxes, beside all the others.
    async fn pause_some(&mut self) {
        let held: Vec<Held> = (self.places.iter())
            .filter_map(|place| place.held.clone())
            .collect();
        let pauses = pauses::sample(&self.load, &held, self.args.pause_sample).await;
        if !pauses.failures.is_empty() {
            self.faults.push(format!(
                "of {} sandboxes, these were not paused and resumed: {:?}",
                pauses.asked, pauses.failures
            ));
        }
        self.journal.keep("pauses", &pauses);
    }

    /// Writes a mark of its own into each guest, then reads every mark back: a guest that shows
    /// another's shares its memory with it.
    async fn verify_instances(&mut self) {
        let ids: Vec<SandboxId> = (self.places.iter())
            .filter_map(|place| place.held.as_ref().map(|held| held.id))
            .collect();
        let mut wrong: BTreeMap<String, u64> = BTreeMap::new();
        for writes in [true, false] {
            for wave in ids.chunks(WAVE) {
                let mut asked = JoinSet::new();
                for id in wave {
                    let (load, id) = (Arc::clone(&self.load), *id);
                    asked.spawn(async move {
                        let mark = id.to_string();
                        let argv = if writes {
                            guest::write_mark(&mark)
                        } else {
                            guest::read_mark()
                        };
                        let shown = tokio::time::timeout(guest::CALL, exec(&load, &id, &argv))
                            .await
                            .unwrap_or_else(|_| Err("no answer".to_owned()))?;
                        let holds = if writes {
                            guest::parse_facts(&shown).is_some()
                        } else {
                            guest::parse_mark(&shown) == Some(mark)
                        };
                        if holds {
                            Ok(())
                        } else if writes {
                            Err("its facts do not parse".to_owned())
                        } else {
                            Err("it shows another mark than its own".to_owned())
                        }
                    });
                }
                for failed in asked.join_all().await.into_iter().filter_map(Result::err) {
                    *wrong.entry(failed).or_default() += 1;
                }
            }
        }
        self.journal
            .keep("instances", json!({"asked": ids.len(), "failures": wrong}));
        if !wrong.is_empty() {
            self.faults.push(format!(
                "guests that are not guests of their own: {wrong:?}"
            ));
        }
    }

    /// Asks every sandbox once more, deletes them all at once, and reads what is left.
    async fn end(&mut self) {
        let dropped = self.load.drop_calls.is_cancelled();
        let mut serving = 0;
        let mut silent: BTreeMap<String, u64> = BTreeMap::new();
        let mut helds: Vec<_> = (self.places.iter_mut())
            .filter_map(|place| place.held.take())
            .collect();
        // A host that is out of memory is not asked for more.
        if !dropped {
            let mut asked = JoinSet::new();
            let turns = Arc::new(tokio::sync::Semaphore::new(WAVE));
            for mut held in helds.clone() {
                let (load, turns) = (Arc::clone(&self.load), Arc::clone(&turns));
                asked.spawn(async move {
                    let _turn = turns.acquire().await;
                    serves(&load, &mut held).await
                });
            }
            for answer in asked.join_all().await {
                match answer {
                    Ok(()) => serving += 1,
                    Err(why) => *silent.entry(why).or_default() += 1,
                }
            }
        }
        let mut left: Vec<SandboxId> = helds.drain(..).map(|held| held.id).collect();
        left.append(&mut self.undeleted);
        for _ in 0..2 {
            let mut deletes = JoinSet::new();
            for id in std::mem::take(&mut left) {
                let load = Arc::clone(&self.load);
                deletes.spawn(async move { (id, load.delete(&id).await) });
            }
            left = (deletes.join_all().await.into_iter())
                .filter_map(|(id, deleted)| deleted.is_err().then_some(id))
                .collect();
        }
        tokio::time::sleep(Duration::from_secs(self.args.settle_secs)).await;
        let after = sample(&self.sources, &self.load, false).await;
        let vmms = (after.guests().0).saturating_sub(self.baseline.guests().0);
        let available = |sample: &HostSample| {
            let kib = sample.vitals.meminfo_kib.get("MemAvailable");
            kib.copied().unwrap_or(0) as f64 / 1024.0
        };
        self.journal.keep(
            "residue",
            json!({
                "available_mib": (available(&self.baseline) - available(&after)).round(),
                "vmms": vmms, "undeleted": left.len(),
                "serving_after": serving, "failures_after": silent,
            }),
        );
        if !silent.is_empty() {
            self.faults
                .push(format!("sandboxes that no longer serve: {silent:?}"));
        }
        if !left.is_empty() || vmms > 0 {
            self.faults.push(format!(
                "{} sandboxes could not be deleted, and {vmms} VMMs are left",
                left.len()
            ));
        }
        if self.failed as f64 > self.calls as f64 * FAILED_MOST {
            self.faults
                .push(format!("{} of {} commands failed", self.failed, self.calls));
        }
        let why = *self.stopped.lock();
        if let Some(why) = why {
            self.journal
                .keep("stopped", json!({"why": why, "window": self.number}));
            self.faults.push(format!(
                "the run was stopped in window {}: {why:?}",
                self.number
            ));
        }
    }

    /// The report's parts, with whether the memory of a guest stood still.
    fn parts(&mut self, judged: &Climb) -> Parts {
        if self.number > 0 {
            self.journal.keep("climb", judged);
        }
        if judged.steady == Steady::NotSteady {
            self.faults.push(format!(
                "the memory of a guest still climbs, by {:.1} MiB a window: no density",
                judged.slope_mib_a_window.unwrap_or_default()
            ));
        }
        self.journal.keep("faults", &self.faults);
        let parts = self.journal.report();
        let usable = parts["burst"]["usable_us"].clone();
        let ms = |key: &str| usable[key].as_f64().map(|us| us / 1e3);
        let idle = (parts["windows"].as_array())
            .and_then(|windows| windows.iter().find(|window| window["kind"] == "idle"))
            .and_then(|window| window["cost"]["leaf_mib"].as_f64());
        let figures = vec![
            ("burst.usable.p50", ms("p50"), "ms"),
            ("burst.usable.p99", ms("p99"), "ms"),
            ("idle.leaf", idle, "MiB"),
            ("work.leaf", judged.mean_leaf_mib, "MiB"),
        ];
        Parts { parts, figures }
    }
}

/// Runs `argv` with the guest's agent: what it printed.
async fn exec(load: &Load, id: &SandboxId, argv: &[String]) -> Result<String, String> {
    let agent = (load.client.agent(id).await).map_err(|error| class_of(&error))?;
    let output = agent
        .run(&ExecRequest::new(argv.iter().map(String::as_str)))
        .await
        .map_err(|error| class_of(&error))?;
    if output.exit_code == 0 {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!("exited {}", output.exit_code))
    }
}

/// The commands of a window, by their kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Tally {
    pub calls: u64,
    pub failed: u64,
    pub kinds: BTreeMap<String, KindTally>,
    pub failures: BTreeMap<String, u64>,
}

/// The commands of one kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct KindTally {
    pub count: u64,
    pub failed: u64,
    /// The commands' own time in the guest.
    pub guest_us: Option<Spread>,
    /// From the request to the answer.
    pub call_us: Option<Spread>,
}

impl Tally {
    /// The tally of `played`: what succeeded is timed, what failed is counted.
    pub fn of(played: &[Played]) -> Self {
        let mut tally = Tally::default();
        let mut times: BTreeMap<&str, (Vec<u64>, Vec<u64>)> = BTreeMap::new();
        for one in played {
            tally.calls += 1;
            let kind = tally.kinds.entry(one.kind.clone()).or_default();
            kind.count += 1;
            match (&one.failure, one.guest_us) {
                (None, Some(guest_us)) => {
                    let (guest, call) = times.entry(&one.kind).or_default();
                    guest.push(guest_us);
                    call.push(one.took_us);
                }
                (failure, _) => {
                    kind.failed += 1;
                    tally.failed += 1;
                    let class = failure.clone().unwrap_or_default();
                    *tally
                        .failures
                        .entry(format!("{}: {class}", one.kind))
                        .or_default() += 1;
                }
            }
        }
        for (kind, (guest, call)) in times {
            if let Some(tally) = tally.kinds.get_mut(kind) {
                tally.guest_us = Spread::of(guest);
                tally.call_us = Spread::of(call);
            }
        }
        tally
    }
}

/// Writes `report` to `path`, or to standard output.
pub fn write(report: &Value, path: Option<&Path>) -> Result<()> {
    use std::io::Write as _;
    let text = format!("{report:#}\n");
    match path {
        Some(path) => std::fs::write(path, text).context(WriteFileSnafu { path }),
        None => (std::io::stdout().lock().write_all(text.as_bytes())).context(WriteFileSnafu {
            path: "standard output",
        }),
    }
}

/// The one line for a reader of what the run came to.
pub fn summary(report: &Value) -> String {
    let burst = &report["burst"];
    let ms = |key: &str| burst["usable_us"][key].as_f64().unwrap_or(0.0) / 1e3;
    let mut text = format!(
        "{} of {} sandboxes usable, p50 {:.0} ms, p99 {:.0} ms",
        burst["usable"],
        burst["asked"],
        ms("p50"),
        ms("p99")
    );
    for window in report["windows"].as_array().into_iter().flatten() {
        let cost = &window["cost"];
        text.push_str(&format!(
            "\n{} {}: {} held, {} MiB each by the leaves, {} by the host, {} CPUs busy, {} % available",
            window["kind"].as_str().unwrap_or_default(),
            window["number"].as_u64().map(|n| n.to_string()).unwrap_or_default(),
            window["held_end"],
            cost["leaf_mib"],
            cost["host_mib"],
            cost["busy_cpus"],
            cost["available_percent"],
        ));
    }
    text
}

#[cfg(test)]
#[path = "run.test.rs"]
mod tests;

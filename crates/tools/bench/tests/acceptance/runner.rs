//! The runner: every scenario of the catalog, each run on a thread of its own with a time bound,
//! or reported as needing a Linux/KVM host with its reason; a scoreboard of every one, written as
//! JSON; and an exit status that fails when any scenario that ran failed.
//!
//! Arguments follow the test harness's: names (substrings) select scenarios, `--exact` matches
//! them whole, `--skip NAME` leaves one out, `--list` prints the catalog, `--test-threads N`
//! bounds how many run at once, and `--require ID[,ID]` fails the run unless each scenario it names
//! passed: a release names what it may not ship without, and a host that cannot run it is no pass.
//! Other flags of the standard harness are accepted and ignored.
//!
//! Each worker runs its scenarios in a slot of the host of its own ([`crate::slot`]): the node
//! names, planes and network accounts no other worker or run uses. The run takes its slots before
//! the first scenario, one worker per slot it holds (fewer than asked where fewer are free), and
//! fails once, running no scenario, where it can take none. Over a real backend a scenario that
//! never answered would still run its nodes under its slot's names and load the host under the
//! scenarios after it: its worker stops those nodes and keeps the slot, and the scenario's thread
//! starts no process again. Where a node does not stop, the worker leaves the slot to it and goes
//! on in another free one, or stops.
//!
//! A scenario that judges the whole process ([`Scenario::apart`]) runs after the workers' others,
//! alone: the simulated cells and nodes of a run share one process and its metrics.
//!
//! A host that sleeps during a run (a Mac, or the VM a Mac runs) pauses the run and moves its wall
//! clock on at the wake, so every wall-clock deadline passes at once and every timing is void. A
//! watcher compares the wall clock with the monotonic clock (which a sleep does not move) every
//! [`CLOCK_TICK`] and counts each step of the wall clock past [`CLOCK_JUMP`] (a drift, which a VM's
//! clock shows by a few percent, is no step); the scoreboard records the steps, for the run and
//! for each scenario. On macOS the runner holds `caffeinate` for its own life, so the host stays
//! awake while it runs (a closed lid on battery still sleeps).

use std::collections::VecDeque;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;

/// What a scenario answers: `Err` names the first expectation it found broken.
pub type Outcome = Result<(), String>;

/// What a roll-up answers: `Ok` passes with a note the scoreboard keeps, `Err` names what broke.
pub type Summary = Result<String, String>;

/// What a roll-up reads of the run: every other scenario's verdict, and the catalog's IDs and
/// releases.
pub struct Run<'a> {
    pub verdicts: &'a [Verdict],
    pub catalog: &'a [(&'static str, &'static str)],
}

impl Run<'_> {
    /// The verdict of scenario `id`, where it ran in this run.
    pub fn verdict(&self, id: &str) -> Option<&Verdict> {
        self.verdicts.iter().find(|verdict| verdict.id == id)
    }
}

/// The statuses of a scenario this run did not admit: it reported why, and is no failure.
pub const NOT_ADMITTED: [&str; 7] = [
    "needs-linux",
    "needs-host",
    "sim-only",
    "unbuilt",
    "needs-backend",
    "needs-symbols",
    "not-admitted",
];

/// How a scenario is run.
pub enum Kind {
    /// Runs on this host.
    Run(fn() -> Outcome),
    /// Needs a Linux/KVM host: what a mock here would not test of ours.
    NeedsLinux(&'static str),
    /// A roll-up: runs after every other scenario of the run, over their verdicts.
    After(fn(&Run<'_>) -> Summary),
    /// Runs here once the part of the product it checks is built; the reason names its issue.
    /// Every scenario of the catalog runs today; the kind stays for the next one that cannot.
    #[allow(dead_code)]
    Unbuilt(&'static str),
}

/// One scenario of the catalog.
pub struct Scenario {
    /// Its identifier: `<group>.<name>`.
    pub id: &'static str,
    /// The release that names it (`R1` to `R4`).
    pub release: &'static str,
    /// What it checks, in a line.
    pub title: &'static str,
    /// How it runs.
    pub kind: Kind,
    /// Its time bound.
    pub bound: Duration,
    /// Whether it runs with no other scenario beside it, after all of those.
    pub apart: bool,
}

impl Scenario {
    /// A scenario run here, within the default bound.
    pub const fn run(
        id: &'static str,
        release: &'static str,
        title: &'static str,
        body: fn() -> Outcome,
    ) -> Scenario {
        Scenario {
            id,
            release,
            title,
            kind: Kind::Run(body),
            bound: Duration::from_secs(180),
            apart: false,
        }
    }

    /// A roll-up of other scenarios' verdicts, run after them.
    pub const fn after(
        id: &'static str,
        release: &'static str,
        title: &'static str,
        body: fn(&Run<'_>) -> Summary,
    ) -> Scenario {
        Scenario {
            id,
            release,
            title,
            kind: Kind::After(body),
            bound: Duration::ZERO,
            apart: false,
        }
    }

    /// A scenario that needs a Linux/KVM host.
    pub const fn linux(
        id: &'static str,
        release: &'static str,
        title: &'static str,
        reason: &'static str,
    ) -> Scenario {
        Scenario {
            id,
            release,
            title,
            kind: Kind::NeedsLinux(reason),
            bound: Duration::ZERO,
            apart: false,
        }
    }

    /// A scenario that runs here but checks a part of the product not built yet.
    #[allow(dead_code)]
    pub const fn unbuilt(
        id: &'static str,
        release: &'static str,
        title: &'static str,
        reason: &'static str,
    ) -> Scenario {
        Scenario {
            id,
            release,
            title,
            kind: Kind::Unbuilt(reason),
            bound: Duration::ZERO,
            apart: false,
        }
    }

    /// The same scenario under another time bound.
    pub const fn within(mut self, bound: Duration) -> Scenario {
        self.bound = bound;
        self
    }

    /// The same scenario with no other beside it: it judges what belongs to the whole process,
    /// the gauges of every simulated cell and node among it.
    pub const fn apart(mut self) -> Scenario {
        self.apart = true;
        self
    }
}

/// How a scenario ended.
#[derive(Clone, Debug)]
pub struct Verdict {
    pub id: &'static str,
    pub release: &'static str,
    pub title: &'static str,
    pub status: &'static str,
    pub reason: String,
    pub seconds: f64,
    /// The seconds the wall clock stepped away from the monotonic clock while it ran.
    pub clock_gap: f64,
}

/// How often the watcher compares the two clocks.
pub const CLOCK_TICK: Duration = Duration::from_millis(500);

/// A step of the wall clock away from the monotonic clock within one tick past which it counts:
/// the host slept, or the wall clock was set.
pub const CLOCK_JUMP: Duration = Duration::from_secs(2);

/// The milliseconds of every step the watcher counted since the run began.
static STEPPED_MS: AtomicU64 = AtomicU64::new(0);

/// The seconds the wall clock stepped since the run began.
fn stepped() -> f64 {
    STEPPED_MS.load(Ordering::Acquire) as f64 / 1000.0
}

/// Starts the watcher: every tick, the wall clock's move beyond the monotonic clock's (either
/// way) counts where it passes [`CLOCK_JUMP`].
fn watch_clocks() {
    let _ = std::thread::Builder::new()
        .name("clock-watcher".to_owned())
        .spawn(|| {
            let (mut wall, mut monotonic) = (SystemTime::now(), Instant::now());
            loop {
                std::thread::sleep(CLOCK_TICK);
                let (now_wall, now_monotonic) = (SystemTime::now(), Instant::now());
                let moved = match now_wall.duration_since(wall) {
                    Ok(moved) => moved.as_secs_f64(),
                    Err(back) => -back.duration().as_secs_f64(),
                };
                let step = (moved - now_monotonic.duration_since(monotonic).as_secs_f64()).abs();
                if step > CLOCK_JUMP.as_secs_f64() {
                    STEPPED_MS.fetch_add((step * 1000.0) as u64, Ordering::AcqRel);
                }
                (wall, monotonic) = (now_wall, now_monotonic);
            }
        });
}

/// On macOS, keeps the host awake while this process lives: `caffeinate` waits for its end.
fn keep_awake() {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("caffeinate")
            .args(["-dims", "-w", &std::process::id().to_string()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

#[derive(Debug, Default)]
struct Args {
    filters: Vec<String>,
    skips: Vec<String>,
    exact: bool,
    list: bool,
    threads: Option<usize>,
    ignored_only: bool,
    /// The scenarios the run fails without, whatever kept them from a pass.
    required: Vec<String>,
}

/// Why each of `required` is no pass of `verdicts`.
fn unmet(required: &[String], verdicts: &[Verdict]) -> Vec<String> {
    required
        .iter()
        .filter_map(
            |id| match verdicts.iter().find(|verdict| verdict.id == id) {
                Some(verdict) if verdict.status == "pass" => None,
                Some(verdict) => Some(format!("{id}: {} ({})", verdict.status, verdict.reason)),
                None => Some(format!("{id}: not run")),
            },
        )
        .collect()
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--exact" => args.exact = true,
            "--list" => args.list = true,
            "--ignored" => args.ignored_only = true,
            "--backend" => {
                let _ = words.next();
            }
            "--skip" => {
                if let Some(name) = words.next() {
                    args.skips.push(name);
                }
            }
            "--require" => {
                if let Some(ids) = words.next() {
                    args.required.extend(ids.split(',').map(str::to_owned));
                }
            }
            "--test-threads" => {
                args.threads = words.next().and_then(|n| n.parse().ok());
            }
            // Flags of the standard harness that take a value.
            "--color" | "--format" | "--logfile" | "-Z" | "--shuffle-seed" | "--report-time" => {
                let _ = words.next();
            }
            other => {
                if let Some(n) = other.strip_prefix("--test-threads=") {
                    args.threads = n.parse().ok();
                } else if let Some(name) = other.strip_prefix("--skip=") {
                    args.skips.push(name.to_owned());
                } else if let Some(ids) = other.strip_prefix("--require=") {
                    args.required.extend(ids.split(',').map(str::to_owned));
                } else if other.starts_with("--backend=") {
                } else if !other.starts_with('-') {
                    args.filters.push(other.to_owned());
                }
            }
        }
    }
    args
}

fn selected(args: &Args, id: &str) -> bool {
    let matches = |name: &String| {
        if args.exact {
            id == name
        } else {
            id.contains(name.as_str())
        }
    };
    (args.filters.is_empty() || args.filters.iter().any(matches))
        && !args.skips.iter().any(|skip| id.contains(skip.as_str()))
}

/// Where the scoreboard goes: `AGENTRUN_ACCEPTANCE_SCOREBOARD`, else the integration tests'
/// temporary directory.
fn scoreboard_path() -> PathBuf {
    std::env::var_os("AGENTRUN_ACCEPTANCE_SCOREBOARD").map_or_else(
        || PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("acceptance-scoreboard.json"),
        PathBuf::from,
    )
}

fn message(panic: &(dyn std::any::Any + Send)) -> String {
    if let Some(text) = panic.downcast_ref::<String>() {
        text.clone()
    } else if let Some(text) = panic.downcast_ref::<&str>() {
        (*text).to_owned()
    } else {
        "panicked".to_owned()
    }
}

/// Runs one scenario in slot `slot` on a thread of its own within its bound, and answers whether
/// it never answered. A scenario past its bound is a failure; its thread is left behind, as a
/// hung run's would be.
fn run_one(scenario: &Scenario, body: fn() -> Outcome, slot: u32) -> (Verdict, bool) {
    let started = Instant::now();
    let stepped_before = stepped();
    let (sender, receiver) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name(scenario.id.to_owned())
        .spawn(move || {
            crate::slot::enter(slot);
            let result = std::panic::catch_unwind(body);
            let _ = sender.send(result);
        });
    let mut hung = false;
    let (status, reason) = match spawned {
        Err(error) => (
            "fail",
            format!("the scenario's thread did not start: {error}"),
        ),
        Ok(_) => match receiver.recv_timeout(scenario.bound) {
            Ok(Ok(Ok(()))) => ("pass", String::new()),
            Ok(Ok(Err(reason))) if reason.starts_with(crate::real::SIM_ONLY) => {
                ("sim-only", reason[crate::real::SIM_ONLY.len()..].to_owned())
            }
            Ok(Ok(Err(reason))) if reason.starts_with(crate::real::REAL_ONLY) => (
                "needs-linux",
                reason[crate::real::REAL_ONLY.len()..].to_owned(),
            ),
            Ok(Ok(Err(reason))) if reason.starts_with(crate::real::NEEDS_HOST) => (
                "needs-host",
                reason[crate::real::NEEDS_HOST.len()..].to_owned(),
            ),
            Ok(Ok(Err(reason))) if reason.starts_with(crate::real::OTHER_BACKEND) => (
                "needs-backend",
                reason[crate::real::OTHER_BACKEND.len()..].to_owned(),
            ),
            Ok(Ok(Err(reason))) if reason.contains(crate::real::NEEDS_KILL_POINTS) => {
                ("needs-symbols", reason)
            }
            Ok(Ok(Err(reason))) => ("fail", reason),
            Ok(Err(panic)) => ("fail", format!("panicked: {}", message(&*panic))),
            Err(_) => {
                hung = true;
                (
                    "fail",
                    format!(
                        "no answer within {} s (a hung step)",
                        scenario.bound.as_secs()
                    ),
                )
            }
        },
    };
    let verdict = Verdict {
        id: scenario.id,
        release: scenario.release,
        title: scenario.title,
        status,
        reason,
        seconds: started.elapsed().as_secs_f64(),
        clock_gap: stepped() - stepped_before,
    };
    (verdict, hung)
}

/// The prefix of a roll-up's answer where none of its parts could run in this run.
pub const NOT_ADMITTED_PREFIX: &str = "not admitted: ";

fn print_verdict(verdict: &Verdict) {
    let shown = match verdict.status {
        "pass" if verdict.reason.is_empty() => "ok".to_owned(),
        "pass" => format!("ok ({})", verdict.reason),
        "fail" => "FAILED".to_owned(),
        "sim-only" => format!("ignored, simulated backend only: {}", verdict.reason),
        "unbuilt" => format!("ignored, not built yet: {}", verdict.reason),
        "needs-host" => format!("ignored, needs another host: {}", verdict.reason),
        "needs-backend" => format!("ignored, needs another backend: {}", verdict.reason),
        "needs-symbols" => format!(
            "ignored, needs a node built with its kill points' symbols: {}",
            verdict.reason
        ),
        "not-admitted" => format!("ignored, not admitted: {}", verdict.reason),
        _ => format!("ignored, needs Linux/KVM: {}", verdict.reason),
    };
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "test {} ... {shown}", verdict.id);
}

fn json_text(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

fn write_scoreboard(path: &PathBuf, verdicts: &[Verdict], clock_gap: f64) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let host = format!(
        "{} {} ({:?} backend)",
        std::env::consts::OS,
        std::env::consts::ARCH,
        crate::real::backend()
    );
    let count = |status: &str| verdicts.iter().filter(|v| v.status == status).count();
    let mut text = String::from("{\n");
    text.push_str(&format!("  \"host\": {},\n", json_text(&host)));
    text.push_str(&format!(
        "  \"clock_gap\": {clock_gap:.2},\n  \"clock_jumped\": {},\n",
        clock_gap > 0.0
    ));
    text.push_str(&format!(
        "  \"counts\": {{\"pass\": {}, \"fail\": {}, \"needs-linux\": {}, \"needs-host\": {}, \"sim-only\": {}, \"unbuilt\": {}, \"needs-backend\": {}, \"needs-symbols\": {}, \"not-admitted\": {}}},\n",
        count("pass"),
        count("fail"),
        count("needs-linux"),
        count("needs-host"),
        count("sim-only"),
        count("unbuilt"),
        count("needs-backend"),
        count("needs-symbols"),
        count("not-admitted")
    ));
    text.push_str("  \"scenarios\": [\n");
    for (at, verdict) in verdicts.iter().enumerate() {
        text.push_str(&format!(
            "    {{\"scenario\": {}, \"release\": {}, \"title\": {}, \"status\": {}, \"reason\": {}, \"seconds\": {:.2}, \"clock_gap\": {:.2}}}{}\n",
            json_text(verdict.id),
            json_text(verdict.release),
            json_text(verdict.title),
            json_text(verdict.status),
            json_text(&verdict.reason),
            verdict.seconds,
            verdict.clock_gap,
            if at + 1 == verdicts.len() { "" } else { "," }
        ));
    }
    text.push_str("  ]\n}\n");
    std::fs::write(path, text)
}

/// Runs the scenarios of `queue` in `slot`, one after another, and gives the slot back when none
/// is left; none where the slot is left to a scenario that never answered, and no other is free.
fn work(
    mut slot: crate::slot::Slot,
    queue: &Mutex<VecDeque<Scenario>>,
    verdicts: &Mutex<Vec<Verdict>>,
) -> Option<crate::slot::Slot> {
    loop {
        let Some(scenario) = queue.lock().pop_front() else {
            return Some(slot);
        };
        let mut hung = false;
        let verdict = match scenario.kind {
            // Over a real backend a scenario of a Linux/KVM host is one no body runs
            // yet, not one the run's host lacks.
            Kind::NeedsLinux(reason) if crate::real::is_real() => Verdict {
                id: scenario.id,
                release: scenario.release,
                title: scenario.title,
                status: "unbuilt",
                reason: format!("no body runs it on a real backend yet; {reason}"),
                seconds: 0.0,
                clock_gap: 0.0,
            },
            Kind::NeedsLinux(reason) => Verdict {
                id: scenario.id,
                release: scenario.release,
                title: scenario.title,
                status: "needs-linux",
                reason: reason.to_owned(),
                seconds: 0.0,
                clock_gap: 0.0,
            },
            Kind::Unbuilt(reason) => Verdict {
                id: scenario.id,
                release: scenario.release,
                title: scenario.title,
                status: "unbuilt",
                reason: reason.to_owned(),
                seconds: 0.0,
                clock_gap: 0.0,
            },
            Kind::Run(body) => {
                let (verdict, never_answered) = run_one(&scenario, body, slot.index);
                hung = never_answered;
                verdict
            }
            // Roll-ups were partitioned out before the workers.
            Kind::After(_) => continue,
        };
        print_verdict(&verdict);
        verdicts.lock().push(verdict);
        // A scenario that never answered still holds its nodes, under its slot's
        // names: over a real backend they are stopped, so it cannot load the host
        // under the scenarios after it, and the worker keeps the slot. Where a node
        // does not stop, the worker goes on in another slot, or stops.
        if hung && crate::real::is_real() {
            let index = slot.index;
            crate::slot::abandon(scenario.id);
            match crate::node::stop_slot_nodes(&crate::slot::names(index)) {
                Ok(stopped) => println!(
                    "slot {index}: stopped {stopped} nodes of {}, which never answered",
                    scenario.id
                ),
                Err(left) => {
                    println!("slot {index}: {left}");
                    slot.leave();
                    match crate::slot::claim(1, false) {
                        Ok(mut more) if !more.is_empty() => slot = more.remove(0),
                        Ok(_) | Err(_) => {
                            println!(
                                "a worker stops: slot {index} is left to a scenario that never answered, and no other is free"
                            );
                            return None;
                        }
                    }
                }
            }
        }
    }
}

/// Runs the catalog as the arguments select and exits.
pub fn main(catalog: Vec<Scenario>) -> ! {
    let args = parse_args();
    if args.list {
        for scenario in &catalog {
            println!("{}: test", scenario.id);
        }
        std::process::exit(0);
    }
    let listed: Vec<(&'static str, &'static str)> = catalog
        .iter()
        .map(|scenario| (scenario.id, scenario.release))
        .collect();
    // Roll-ups run last, over the verdicts of every other scenario of the run.
    let (rollups, chosen): (Vec<Scenario>, Vec<Scenario>) = catalog
        .into_iter()
        .filter(|scenario| selected(&args, scenario.id))
        .partition(|scenario| matches!(scenario.kind, Kind::After(_)));
    if args.ignored_only {
        // No scenario is ignored: a check that cannot run is reported, never ignored.
        println!(
            "\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        );
        std::process::exit(0);
    }
    let threads = args
        .threads
        .or_else(|| {
            std::env::var("RUST_TEST_THREADS")
                .ok()
                .and_then(|n| n.parse().ok())
        })
        .unwrap_or(2)
        .max(1);
    // Every worker's slot is taken before the first scenario: a host that has none to give fails
    // the run once, with the reason, rather than each scenario on its own.
    let slots = match crate::slot::claim(threads, true) {
        Ok(slots) => slots,
        Err(why) => {
            println!("\nthe run takes no slot of this host: {why}\n");
            println!(
                "test result: FAILED. 0 passed; {} failed; 0 ignored; 0 measured; 0 filtered out\n",
                chosen.len() + rollups.len()
            );
            let _ = std::io::stdout().flush();
            std::process::exit(101);
        }
    };
    crate::cli::prepare(chosen.iter().map(|scenario| scenario.id));
    keep_awake();
    watch_clocks();
    println!("\nrunning {} tests", chosen.len() + rollups.len());
    let verdicts: Arc<Mutex<Vec<Verdict>>> = Arc::default();
    let (apart, beside): (Vec<Scenario>, Vec<Scenario>) =
        chosen.into_iter().partition(|scenario| scenario.apart);
    let queue: Arc<Mutex<VecDeque<Scenario>>> = Arc::new(Mutex::new(beside.into_iter().collect()));
    let workers: Vec<_> = slots
        .into_iter()
        .map(|slot| {
            let queue = Arc::clone(&queue);
            let verdicts = Arc::clone(&verdicts);
            std::thread::spawn(move || work(slot, &queue, &verdicts))
        })
        .collect();
    let mut free: Vec<_> = workers
        .into_iter()
        .filter_map(|worker| worker.join().ok().flatten())
        .collect();
    // Then the scenarios that stand alone, one after another.
    queue.lock().extend(apart);
    if let Some(slot) = free.pop() {
        work(slot, &queue, &verdicts);
    }
    // Scenarios no worker could run: every worker's slot was left to a scenario that never
    // answered.
    for scenario in queue.lock().drain(..) {
        verdicts.lock().push(Verdict {
            id: scenario.id,
            release: scenario.release,
            title: scenario.title,
            status: "fail",
            reason: "not run: every worker's slot was left to a scenario that never answered, and no other slot was free".to_owned(),
            seconds: 0.0,
            clock_gap: 0.0,
        });
    }
    let mut verdicts = verdicts.lock().clone();
    for rollup in rollups {
        let Kind::After(body) = rollup.kind else {
            continue;
        };
        let started = Instant::now();
        let answer = body(&Run {
            verdicts: &verdicts,
            catalog: &listed,
        });
        let (status, reason) = match answer {
            Ok(note) => ("pass", note),
            Err(reason) if reason.starts_with(crate::real::OTHER_BACKEND) => (
                "needs-backend",
                reason[crate::real::OTHER_BACKEND.len()..].to_owned(),
            ),
            Err(reason) if reason.starts_with(crate::real::NEEDS_HOST) => (
                "needs-host",
                reason[crate::real::NEEDS_HOST.len()..].to_owned(),
            ),
            Err(reason) if reason.starts_with(NOT_ADMITTED_PREFIX) => (
                "not-admitted",
                reason[NOT_ADMITTED_PREFIX.len()..].to_owned(),
            ),
            Err(reason) => ("fail", reason),
        };
        let verdict = Verdict {
            id: rollup.id,
            release: rollup.release,
            title: rollup.title,
            status,
            reason,
            seconds: started.elapsed().as_secs_f64(),
            clock_gap: 0.0,
        };
        print_verdict(&verdict);
        verdicts.push(verdict);
    }
    verdicts.sort_by_key(|verdict| verdict.id);
    let failed: Vec<&Verdict> = verdicts.iter().filter(|v| v.status == "fail").collect();
    let passed = verdicts.iter().filter(|v| v.status == "pass").count();
    let linux = verdicts
        .iter()
        .filter(|v| NOT_ADMITTED.contains(&v.status))
        .count();
    if !failed.is_empty() {
        println!("\nfailures:\n");
        for verdict in &failed {
            println!("---- {} ----\n{}\n", verdict.id, verdict.reason);
        }
        println!("failures:");
        for verdict in &failed {
            println!("    {}", verdict.id);
        }
    }
    let unmet = unmet(&args.required, &verdicts);
    if !unmet.is_empty() {
        println!("\nrequired and not passed:");
        for what in &unmet {
            println!("    {what}");
        }
    }
    let clock_gap = stepped();
    if clock_gap > 0.0 {
        println!(
            "\nthe wall clock stepped {clock_gap:.0} s away from the monotonic clock: the host slept or its clock was set during the run, so its timings and wall-clock deadlines are void; the scoreboard marks the scenarios it reached"
        );
    }
    let path = scoreboard_path();
    match write_scoreboard(&path, &verdicts, clock_gap) {
        Ok(()) => println!("\nscoreboard: {}", path.display()),
        Err(error) => println!(
            "\nthe scoreboard was not written to {}: {error}",
            path.display()
        ),
    }
    let sound = failed.is_empty() && unmet.is_empty();
    println!(
        "\ntest result: {}. {passed} passed; {} failed; {linux} ignored; 0 measured; 0 filtered out\n",
        if sound { "ok" } else { "FAILED" },
        failed.len()
    );
    let _ = std::io::stdout().flush();
    crate::node::remove_leftovers();
    // Scenario threads that never answered hold nodes that would never stop: the process ends
    // without waiting for them.
    std::process::exit(if sound { 0 } else { 101 })
}

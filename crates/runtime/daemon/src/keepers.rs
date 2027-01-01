//! The keepers of the remote process's backings, in the control process: every second a pass
//! asks the remote process who serves and which backings it holds, with the devices each reads
//! through and the requests each answered, reads the kernel's count of requests in flight of
//! each device once, judges them by the keepers' rules ([`agentrun_remote::Keeper`]) and ends
//! each VM whose backing was lost (`backing_lost`), a backing that the process lists no longer
//! among them. Beside the passes, so that a slow close holds up no judgement, the closes that failed
//! are asked again, and the backings a crash left over are closed: those of which the node's rows
//! prove that no VM of theirs can run ([`Engine::is_left_over`]).
//!
//! A remote process that does not serve (down, hung, recovering, another major) has its guests
//! stalled, not lost: nothing is judged and nothing is closed. A list that is not answered
//! judges nothing either and leaves every clock where it was.
//!
//! While it serves, the pass also tells it the manifests the node holds: the whole index to a
//! process not yet told, then the step of what was learned since.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node::{BackingEnd, Engine, METRICS, progress};
use agentrun_node_channel::remote::v1 as wire;
use agentrun_remote::keeper::{
    DeviceKey, EndReason, KeeperSettings, Observed, ProcessState, SeenDevice,
};
use agentrun_remote::{BackingKey, BackingKind, Keeper};
use agentrun_vmm_driver::Driver;
use tokio_util::sync::CancellationToken;

/// How often the keepers pass.
pub const KEEPER_EVERY: Duration = Duration::from_secs(1);

/// What one pass did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeeperPass {
    /// Whether the remote process served: nothing is judged otherwise.
    pub serving: bool,
    /// Whether it serves after a pass that found none or another, or at the first pass: what failed
    /// meanwhile is to be tried again.
    pub serves_again: bool,
    /// The runs ended, and why.
    pub ended: Vec<(SandboxId, u64, EndReason)>,
    /// The backings closed since the last pass: those whose close was owed, and those left over.
    pub closed: Vec<Closed>,
    /// The held manifests told, where the pass told any.
    pub told_held: Option<usize>,
    /// The longest a device held requests without answering one.
    pub oldest_unanswered: Duration,
}

/// Reads the kernel's count of requests in flight on a device.
pub trait InFlight: Send + std::fmt::Debug {
    /// The requests in flight on `device`; none where it cannot be read, or where its ID names
    /// another disk by now.
    fn read(&mut self, device: DeviceKey) -> Option<u64>;

    /// Forgets every device but `kept`.
    fn keep_only(&mut self, kept: &HashMap<DeviceKey, Option<u64>>);
}

/// The counts in sysfs (`<root>/ublkb<id>/inflight`), each file kept open and read again from
/// its start. A device's file is opened once its disk's sequence number is the one asked for.
#[derive(Debug)]
pub struct SysfsInFlight {
    root: PathBuf,
    open: HashMap<DeviceKey, File>,
}

impl SysfsInFlight {
    /// The counts under `root`: `/sys/block` on a host.
    pub fn under(root: PathBuf) -> Self {
        SysfsInFlight {
            root,
            open: HashMap::new(),
        }
    }

    fn open(&self, device: DeviceKey) -> Option<File> {
        let dir = self.root.join(format!("ublkb{}", device.id));
        let sequence = std::fs::read_to_string(dir.join("diskseq")).ok()?;
        if sequence.trim().parse::<u64>().ok()? != device.disk_sequence {
            return None;
        }
        File::open(dir.join("inflight")).ok()
    }
}

/// The sum of the reads and the writes in flight that `text` names.
fn in_flight_of(text: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(text).ok()?;
    let mut counts = text.split_whitespace().map(|n| n.parse::<u64>().ok());
    let (reads, writes) = (counts.next()??, counts.next()??);
    Some(reads.saturating_add(writes))
}

impl InFlight for SysfsInFlight {
    fn read(&mut self, device: DeviceKey) -> Option<u64> {
        if !self.open.contains_key(&device) {
            let file = self.open(device)?;
            self.open.insert(device, file);
        }
        let mut buffer = [0u8; 64];
        let read = self.open.get(&device)?.read_at(&mut buffer, 0);
        let count = read.ok().and_then(|n| in_flight_of(&buffer[..n]));
        if count.is_none() {
            // A device that went: its next read opens what has its ID then.
            self.open.remove(&device);
        }
        count
    }

    fn keep_only(&mut self, kept: &HashMap<DeviceKey, Option<u64>>) {
        self.open.retain(|device, _| kept.contains_key(device));
    }
}

/// A backing that was closed.
pub type Closed = (BackingKind, SandboxId, u64);

/// The closes of backings left over that run side by side.
const CLOSES_AT_ONCE: usize = 8;

/// The keepers: their memory across passes and the channel they ask.
#[derive(Debug)]
pub struct BackingKeepers {
    channel: RemoteChannel,
    keeper: Keeper,
    in_flight: Box<dyn InFlight>,
    /// The process that the last pass found serving.
    served: Option<(i32, u64)>,
    /// The closes that run beside the passes, one round of them at a time.
    closes: Option<JoinHandle<Vec<Closed>>>,
}

/// One backing that no run's VM can stand on any more.
#[derive(Debug)]
struct LeftOver {
    kind: BackingKind,
    sandbox: SandboxId,
    execution: u64,
    backing: u64,
}

/// Closes `left`, [`CLOSES_AT_ONCE`] of them side by side; answers those closed. Blocking.
fn close_all(channel: &RemoteChannel, left: &[LeftOver]) -> Vec<Closed> {
    let (next, closed) = (AtomicUsize::new(0), parking_lot::Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..left.len().min(CLOSES_AT_ONCE) {
            scope.spawn(|| {
                while let Some(one) = left.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let (sandbox, execution) = (one.sandbox, one.execution);
                    match channel.close(wire_kind(one.kind), sandbox, execution, Some(one.backing)) {
                        Ok(()) => closed.lock().push((one.kind, sandbox, execution)),
                        Err(error) => {
                            tracing::warn!(%sandbox, execution, %error, "a backing left over was not closed");
                        }
                    }
                }
            });
        }
    });
    closed.into_inner()
}

fn backing_end(reason: EndReason) -> BackingEnd {
    match reason {
        EndReason::Hung => BackingEnd::Hung,
        EndReason::Ended => BackingEnd::Ended,
        EndReason::NotReopened => BackingEnd::NotReopened,
    }
}

fn kind_of(kind: i32) -> Option<BackingKind> {
    match wire::BackingKind::try_from(kind) {
        Ok(wire::BackingKind::Memory) => Some(BackingKind::Memory),
        Ok(wire::BackingKind::Rootfs) => Some(BackingKind::Rootfs),
        _ => None,
    }
}

fn judged_kind(kind: agentrun_node::subsystems::BackingKind) -> BackingKind {
    match kind {
        agentrun_node::subsystems::BackingKind::Memory => BackingKind::Memory,
        agentrun_node::subsystems::BackingKind::Rootfs => BackingKind::Rootfs,
    }
}

fn wire_kind(kind: BackingKind) -> wire::BackingKind {
    match kind {
        BackingKind::Memory => wire::BackingKind::Memory,
        BackingKind::Rootfs => wire::BackingKind::Rootfs,
    }
}

impl BackingKeepers {
    /// Keepers asking the remote process at `channel`, judging by `settings`, reading the
    /// counts in flight in `/sys/block`.
    pub fn new(channel: RemoteChannel, settings: KeeperSettings) -> Self {
        let sysfs = SysfsInFlight::under(PathBuf::from("/sys/block"));
        BackingKeepers::reading(channel, settings, Box::new(sysfs))
    }

    /// Keepers that read the counts in flight through `in_flight`.
    pub fn reading(
        channel: RemoteChannel,
        settings: KeeperSettings,
        in_flight: Box<dyn InFlight>,
    ) -> Self {
        BackingKeepers {
            channel,
            keeper: Keeper::new(settings),
            in_flight,
            served: None,
            closes: None,
        }
    }

    /// Waits for the closes that run and answers what they closed. Blocking.
    pub fn finish_closes(&mut self) -> Vec<Closed> {
        let Some(closes) = self.closes.take() else {
            return Vec::new();
        };
        closes.join().unwrap_or_else(|_| {
            tracing::error!("the closes of a keeper pass panicked; the next pass asks again");
            Vec::new()
        })
    }

    /// Asks again for the closes that `engine` owes and closes `left`, beside the passes. One round
    /// runs at a time: what it does not come to is found by the pass after it.
    fn start_closes<D: Driver + 'static>(&mut self, engine: &Engine<D>, left: Vec<LeftOver>) {
        if self.closes.is_some() || (left.is_empty() && !engine.owes_closes()) {
            return;
        }
        let (engine, channel) = (engine.clone(), self.channel.clone());
        let closes = std::thread::Builder::new()
            .name("backing-closes".to_owned())
            .spawn(move || {
                let mut closed = close_all(&channel, &left);
                let owed = engine.close_owed_backings().into_iter();
                closed.extend(
                    owed.map(|(kind, sandbox, execution)| (judged_kind(kind), sandbox, execution)),
                );
                closed
            });
        match closes {
            Ok(closes) => self.closes = Some(closes),
            Err(error) => {
                tracing::warn!(%error, "no thread closes the backings left over; the next pass asks again");
            }
        }
    }

    /// One pass over `engine`'s runs at `now`. Blocking.
    pub fn pass<D: Driver + 'static>(
        &mut self,
        engine: &Engine<D>,
        now: tokio::time::Instant,
    ) -> KeeperPass {
        let mut report = KeeperPass::default();
        if self.closes.as_ref().is_some_and(JoinHandle::is_finished) {
            report.closed = self.finish_closes();
        }
        let process = match self.channel.hello() {
            Ok(status) if status.phase == wire::Phase::Serving as i32 => ProcessState::Serving {
                pid: status.pid,
                start_time: status.start_time,
            },
            _ => ProcessState::NotServing,
        };
        let listed = match process {
            ProcessState::Serving { .. } => self.channel.list(),
            ProcessState::NotServing => Ok(Vec::new()),
        };
        let serves = match process {
            ProcessState::Serving { pid, start_time } => Some((pid, start_time)),
            ProcessState::NotServing => None,
        };
        report.serving = serves.is_some();
        report.serves_again = serves.is_some() && serves != self.served;
        self.served = serves;
        let listed = match listed {
            Ok(listed) => listed,
            Err(error) => {
                // Nothing is judged and no clock moves: a list that fails is no sign of a device.
                tracing::warn!(%error, "the remote process's backings were not listed");
                return report;
            }
        };
        if let ProcessState::Serving { pid, start_time } = process
            && let Some(update) = engine.held_update((pid, start_time))
        {
            let entries = update.learned.len();
            let replace = update.replace;
            match self.channel.held_manifests(update) {
                Ok(position) => {
                    tracing::debug!(
                        entries,
                        replace,
                        epoch = position.epoch,
                        seq = position.seq,
                        "the held manifests are told"
                    );
                    engine.held_answered(Some((position.epoch, position.seq)));
                }
                Err(error) => {
                    tracing::warn!(%error, "the held manifests were not told");
                    engine.held_answered(None);
                }
            }
            report.told_held = Some(entries);
        }
        // Each backing of a running execution of the node is judged; one left over is closed.
        // Each device's count in flight is read once, however many backings read through it.
        let mut observed = Vec::new();
        let mut left_over = Vec::new();
        let mut named: HashSet<BackingKey> = HashSet::with_capacity(listed.len());
        let mut ends: HashMap<BackingKey, &str> = HashMap::new();
        let mut counts: HashMap<DeviceKey, Option<u64>> = HashMap::new();
        for summary in &listed {
            let (Some(kind), Ok(sandbox)) =
                (kind_of(summary.kind), SandboxId::parse(&summary.sandbox))
            else {
                continue;
            };
            named.insert(BackingKey {
                kind,
                sandbox,
                execution: summary.execution,
            });
            // A start or a restore holds its backings before its row runs: its VM may run on
            // them already.
            let held = engine.holds_backings(sandbox, summary.execution);
            if held {
                let mut devices = Vec::with_capacity(summary.devices.len());
                for device in &summary.devices {
                    let key = DeviceKey {
                        id: device.device_id,
                        disk_sequence: device.disk_sequence,
                    };
                    let in_flight = *counts
                        .entry(key)
                        .or_insert_with(|| self.in_flight.read(key));
                    devices.push(SeenDevice {
                        device: key,
                        in_flight,
                        answered: device.answered,
                    });
                }
                let key = BackingKey {
                    kind,
                    sandbox,
                    execution: summary.execution,
                };
                if summary.ended {
                    ends.insert(key.clone(), &summary.end_reason);
                }
                observed.push(Observed {
                    key,
                    ended: summary.ended,
                    served: true,
                    devices,
                });
            } else if report.serving && engine.is_left_over(sandbox, summary.execution) {
                left_over.push(LeftOver {
                    kind,
                    sandbox,
                    execution: summary.execution,
                    backing: summary.backing,
                });
            }
        }
        let stands = |key: &BackingKey| engine.stands_on_backings(key.sandbox, key.execution);
        for key in self.keeper.missing(process, &named, stands) {
            ends.insert(key.clone(), "the remote process holds no record of it");
            observed.push(Observed {
                key,
                ended: false,
                served: false,
                devices: Vec::new(),
            });
        }
        self.in_flight.keep_only(&counts);
        let verdicts = self.keeper.pass(now, process, &observed);
        report.oldest_unanswered = self.keeper.oldest_unanswered(now);
        METRICS
            .backing_oldest_unanswered_seconds
            .set(i64::try_from(report.oldest_unanswered.as_secs()).unwrap_or(i64::MAX));
        for (key, verdict) in verdicts {
            let reason = verdict.reason;
            if let Some(hung) = verdict.device {
                tracing::warn!(
                    sandbox = %key.sandbox,
                    execution = key.execution,
                    device = hung.device.id,
                    disk_sequence = hung.device.disk_sequence,
                    in_flight = hung.in_flight,
                    answered = hung.answered,
                    unmoved_secs = hung.unmoved.as_secs(),
                    "a device holds its guest's requests and answers none"
                );
            }
            if let Some(why) = ends.get(&key) {
                tracing::warn!(
                    sandbox = %key.sandbox,
                    execution = key.execution,
                    kind = ?key.kind,
                    why,
                    "a backing that a run reads through ended"
                );
            }
            match engine.end_lost_backing(key.sandbox, key.execution) {
                Ok(true) => {
                    METRICS.backing_ends_total.with(backing_end(reason)).inc();
                    report.ended.push((key.sandbox, key.execution, reason));
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(sandbox = %key.sandbox, execution = key.execution, %error, "a run whose backing was lost did not end");
                }
            }
        }
        if report.serving {
            self.start_closes(engine, left_over);
        }
        report
    }
}

/// Runs the keepers every [`KEEPER_EVERY`] until `stop`, each pass on a blocking thread; a pass
/// that panics is followed by the next. Tells `serves_again` after each pass that found the remote
/// process serving after it did not.
pub async fn keep<D: Driver + 'static>(
    mut keepers: BackingKeepers,
    engine: Engine<D>,
    serves_again: impl Fn() + Send,
    stop: CancellationToken,
) {
    let mut tick = tokio::time::interval(KEEPER_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let marks = Arc::clone(engine.progress());
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => {
                marks.ended(progress::KEEPERS);
                return;
            }
        }
        let now = tokio::time::Instant::now();
        // A pass that never comes back leaves the mark where it is.
        marks.moved(progress::KEEPERS, "a pass");
        let engine = engine.clone();
        let passed = tokio::task::spawn_blocking(move || {
            // A pass that panics loses nothing: the keepers come back, and the next tick passes.
            let report = catch_unwind(AssertUnwindSafe(|| keepers.pass(&engine, now)));
            (keepers, report)
        })
        .await;
        match passed {
            Ok((back, Ok(report))) => {
                keepers = back;
                if report.serves_again {
                    serves_again();
                }
                for (sandbox, execution, reason) in report.ended {
                    tracing::warn!(%sandbox, execution, ?reason, "a keeper ended a run");
                }
            }
            Ok((back, Err(_))) => {
                keepers = back;
                tracing::error!("a keeper pass panicked; the next one runs at the next tick");
            }
            // Only a runtime that stops cancels the blocking task.
            Err(error) => {
                tracing::warn!(%error, "a keeper pass was cancelled; the keepers stop");
                marks.ended(progress::KEEPERS);
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "keepers.test.rs"]
mod tests;

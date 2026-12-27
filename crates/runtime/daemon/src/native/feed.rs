//! The management feeds to the egress worker groups: one connection to each group's
//! `management.sock`, the admissions placed in that group, and what each worker answers.
//!
//! - Every `Admit` and `Retire` of the network plane comes here ([`EgressFeeds`] is the
//!   plane's admission link). An admission goes to the group its execution was placed in
//!   before its gates opened; one restated with no place (a restart) is placed now.
//! - A feed states everything first: the group's admissions and the ones it is retiring, then
//!   the policy content and binding of each admission's digest once a connection, then each
//!   `Admit` with the hub's namespace descriptor attached to its frame's first byte.
//! - A lost connection leaves authorized traffic running; the maintenance pass dials again and
//!   replays the group's admissions, which the worker takes with the baseline it kept.
//! - A restart moves and cuts nothing: before any feed is dialled, each group's worker is asked
//!   what it serves ([`EgressFeeds::attach`]), each execution's place is taken back in that
//!   group, and the admissions are stated to the worker as held until recovery has restated
//!   the node's own ([`EgressFeeds::settle`]); only then is what a worker serves beyond them
//!   retired.
//! - A worker's `Retired` tells the slot stock the admission is gone and ends the plane's
//!   retirement. It frees the execution's place where the execution has no other admission: one
//!   that closed and opened again in a run has two for a while, and one place. A `Retire` for
//!   an admission no group holds is retired at once.
//!
//! - An `Admit` that carries an export table is preceded by an `ExportImage` for each image it
//!   names, the image's file attached read-only; an export call's `ExportAdd` likewise, and it
//!   waits for the worker's `ExportAdded` of its ask, until its deadline.
//! - A live policy update's `PolicyTransfer` is the one message that waits: [`EgressFeeds::transfer`]
//!   queues it on the feed of the group that serves the admission (its replacement placed in
//!   the same group) and waits for the worker's `PolicyTransferAck` of that operation, admission
//!   and phase on that connection, until the update's deadline; a connection that ends answers
//!   every transfer waiting on it with a failure.
//!
//! - What a worker answers to an `Admit` is kept beside the admission's place until its worker's
//!   connection ends or the admission is stated again: a start whose guest mounts through the
//!   worker's listeners waits for it ([`EgressFeeds::await_served`]).
//! - A guest's traffic is the worker's difference of two readings of its TAP this process makes:
//!   the writer thread reads the counters as it writes each `Admit`, off the create's path, and
//!   [`EgressFeeds::usage`] reads them again for its ask.
//!
//! Nothing else here waits for a worker: a send queues a frame for the feed's writer thread.

use std::io::{IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use agentrun_node::egress::{AssignRefusal, EgressSupervisor, ExecutionKey, WorkerGroup};
use agentrun_node::subsystems::{NetLink, NetPlane};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};
use prost::Message as _;
use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};

use super::PolicySource;

/// An admission's key: its epoch's number and its mark.
pub type Key = (u64, u32);

/// The management socket of group `group` under the run directory.
pub fn management_socket(run_dir: &Path, group: &Uuid) -> PathBuf {
    run_dir
        .join("net")
        .join("e")
        .join(group.to_string())
        .join("management.sock")
}

fn key_of(key: &wire::AdmissionKey) -> Option<Key> {
    let epoch = key.network_epoch.strip_prefix('e')?.parse().ok()?;
    Some((epoch, key.mark))
}

fn wire_key((epoch, mark): Key) -> wire::AdmissionKey {
    wire::AdmissionKey {
        network_epoch: format!("e{epoch}"),
        mark,
    }
}

fn envelope(message: wire::to_net::Message) -> wire::ToNet {
    wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(message),
    }
}

/// One frame and the descriptor its kind carries.
struct Outgoing {
    frame: Frame,
    descriptor: Option<OwnedFd>,
}

/// What a feed's writer thread writes.
enum Frame {
    /// A frame encoded already.
    Encoded(Vec<u8>),
    /// An admission, encoded as it is written with the counters its TAP has then.
    Admit(Box<wire::Admit>),
}

/// How the counters of the hub's TAP of a name are read; none where they cannot be.
pub type TapCounters = Arc<dyn Fn(&str) -> Option<wire::LinkCounters> + Send + Sync>;

/// The most usage asks waiting for their answers at a time.
const MAX_USAGE_ASKS: usize = 64;

/// A usage ask waiting for its answer on one connection.
struct UsageWaiter {
    connection: u64,
    answer: mpsc::SyncSender<Option<wire::GuestTraffic>>,
}

/// Writes one frame, its descriptor attached to its first byte.
fn write_frame(
    stream: &UnixStream,
    frame: &[u8],
    descriptor: Option<&OwnedFd>,
) -> std::io::Result<()> {
    let mut sent = 0;
    if let Some(descriptor) = descriptor {
        let descriptors = [descriptor.as_fd()];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        if !control.push(SendAncillaryMessage::ScmRights(&descriptors)) {
            return Err(std::io::Error::other(
                "a descriptor does not fit its message",
            ));
        }
        sent = sendmsg(
            stream,
            &[IoSlice::new(frame)],
            &mut control,
            SendFlags::empty(),
        )?;
    }
    let mut writer = stream;
    writer.write_all(&frame[sent..])
}

/// A live connection of a feed.
struct Connection {
    id: u64,
    frames: mpsc::Sender<Outgoing>,
    ended: Arc<AtomicBool>,
}

/// What a transfer's acknowledgement is matched by: its operation, the replacement's key and
/// the phase.
type TransferKey = (Vec<u8>, Key, i32);

/// A transfer waiting for its acknowledgement on one connection.
struct Waiter {
    connection: u64,
    answer: mpsc::SyncSender<Result<(), String>>,
}

/// The feed of one group.
struct Feed {
    socket: PathBuf,
    connection: Option<Connection>,
    /// The policy digests this connection was given content and a binding for.
    prepared: AHashSet<String>,
}

impl Feed {
    fn live(&self) -> Option<&Connection> {
        self.connection
            .as_ref()
            .filter(|connection| !connection.ended.load(Ordering::Acquire))
    }
}

/// Where an admission is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placed {
    execution: ExecutionKey,
    group: Uuid,
}

/// What became of an admission since it was last stated.
struct Answer {
    /// The connection whose worker answered; none where no worker had a place for it.
    connection: Option<u64>,
    /// The admission is served, its listeners bound; or why it is not.
    outcome: Result<(), String>,
}

#[derive(Default)]
struct FeedState {
    placed: AHashMap<Key, Placed>,
    /// What each admission's worker answered, until the admission is stated again.
    answers: AHashMap<Key, Answer>,
    /// What the groups' workers served when this process took them back, until the plane
    /// states or retires each, or recovery ends.
    adopted: AHashMap<Key, Placed>,
    retiring: AHashMap<Key, Placed>,
    feeds: AHashMap<Uuid, Feed>,
    waiters: AHashMap<TransferKey, Waiter>,
    /// Export additions waiting for their answer, by ask.
    export_waiters: AHashMap<u64, Waiter>,
    /// Usage asks waiting for their answer, by ask.
    usage_waiters: AHashMap<u64, UsageWaiter>,
}

/// Where a worker's confirmation of a retirement goes besides the plane and the supervisor.
pub type OnRetired = Arc<dyn Fn(Key) + Send + Sync>;

/// The hub's namespace descriptor, a copy for each `Admit`.
pub type HubDescriptor = Arc<dyn Fn() -> Result<OwnedFd, BoxError> + Send + Sync>;

/// The feeds of every egress worker group.
pub struct EgressFeeds {
    run_dir: PathBuf,
    supervisor: OnceLock<Arc<EgressSupervisor>>,
    plane: Arc<NetPlane>,
    hub: HubDescriptor,
    policies: Arc<dyn PolicySource>,
    on_retired: OnRetired,
    state: Mutex<FeedState>,
    /// Told when an admission is answered, retired, or its worker's connection ends.
    answered: Condvar,
    connections: std::sync::atomic::AtomicU64,
    /// The directory of the toolkit images an export table names.
    images: OnceLock<PathBuf>,
    /// How a TAP's counters are read; none counts no guest's traffic.
    counters: OnceLock<TapCounters>,
    asks: std::sync::atomic::AtomicU64,
    /// The feeds themselves, so an admission can dial its group's worker.
    me: std::sync::Weak<EgressFeeds>,
}

impl std::fmt::Debug for EgressFeeds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.state.lock();
        f.debug_struct("EgressFeeds")
            .field("placed", &state.placed.len())
            .field("feeds", &state.feeds.len())
            .finish_non_exhaustive()
    }
}

impl EgressFeeds {
    /// The feeds of the groups whose sockets are under `run_dir`, replaying `plane`'s
    /// admissions with `hub` and the content `policies` resolves.
    pub fn new(
        run_dir: impl Into<PathBuf>,
        plane: Arc<NetPlane>,
        hub: HubDescriptor,
        policies: Arc<dyn PolicySource>,
        on_retired: OnRetired,
    ) -> Arc<EgressFeeds> {
        Arc::new_cyclic(|me| EgressFeeds {
            run_dir: run_dir.into(),
            supervisor: OnceLock::new(),
            plane,
            hub,
            policies,
            on_retired,
            state: Mutex::new(FeedState::default()),
            answered: Condvar::new(),
            connections: std::sync::atomic::AtomicU64::new(1),
            images: OnceLock::new(),
            counters: OnceLock::new(),
            asks: std::sync::atomic::AtomicU64::new(1),
            me: me.clone(),
        })
    }

    /// Hands export images from `dir` (one file per digest, named by its hex); set once.
    pub fn serve_images_from(&self, dir: PathBuf) {
        let _ = self.images.set(dir);
    }

    /// Counts guests' traffic from what `counters` reads; set once.
    pub fn count_with(&self, counters: TapCounters) {
        let _ = self.counters.set(counters);
    }

    /// The bytes of `frame` as it is written now; none where it does not encode.
    fn encoded(&self, frame: Frame) -> Option<Vec<u8>> {
        let mut admit = match frame {
            Frame::Encoded(bytes) => return Some(bytes),
            Frame::Admit(admit) => admit,
        };
        admit.counters = self.counters_of(&admit.interface);
        encode_frame(&envelope(wire::to_net::Message::Admit(*admit)))
            .inspect_err(|error| tracing::error!(%error, "an admission does not encode"))
            .ok()
    }

    /// The counters of the TAP `interface` now; none where no reader is set or it cannot read
    /// them.
    fn counters_of(&self, interface: &str) -> Option<wire::LinkCounters> {
        (!interface.is_empty())
            .then(|| self.counters.get())
            .flatten()
            .and_then(|read| read(interface))
    }

    /// What crossed the network interface of the guest of admission `key`, as its worker counts
    /// it from the admission's baseline to its TAP's counters now; none where the counters are
    /// not read, no connected worker serves it, it has no baseline, 64 asks wait already or the
    /// worker does not answer by `deadline`.
    pub fn usage(&self, key: Key, deadline: Instant) -> Option<wire::GuestTraffic> {
        let interface = self.plane.admit_of(key.0, key.1)?.interface;
        let counters = self.counters_of(&interface)?;
        let ask = self.asks.fetch_add(1, Ordering::AcqRel);
        let (answer, answered) = mpsc::sync_channel(1);
        {
            let mut state = self.state.lock();
            if state.usage_waiters.len() >= MAX_USAGE_ASKS {
                return None;
            }
            let placed = state.placed.get(&key).copied()?;
            let feed = self.feed(&mut state, placed.group);
            let connection = feed.live()?.id;
            let message = wire::to_net::Message::Usage(wire::UsageAsk {
                ask,
                key: Some(wire_key(key)),
                counters: Some(counters),
            });
            let frame = encode_frame(&envelope(message)).ok()?;
            Self::queue(
                feed,
                vec![Outgoing {
                    frame: Frame::Encoded(frame),
                    descriptor: None,
                }],
            );
            state
                .usage_waiters
                .insert(ask, UsageWaiter { connection, answer });
        }
        let traffic = answered
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
            .flatten();
        self.state.lock().usage_waiters.remove(&ask);
        traffic
    }

    /// A worker answered a usage ask on connection `connection`.
    fn usage_answered(&self, connection: u64, answer: &wire::UsageAnswer) {
        let state = self.state.lock();
        if let Some(waiter) = state
            .usage_waiters
            .get(&answer.ask)
            .filter(|waiter| waiter.connection == connection)
        {
            let _ = waiter.answer.try_send(answer.traffic);
        }
    }

    /// The frames that hand the worker each image `entries` name: its digest and length, its
    /// file attached read-only. An image the node does not hold is logged and left out: the
    /// worker then refuses the table that names it.
    fn image_frames(&self, entries: &[wire::ExportEntry]) -> Vec<Outgoing> {
        let mut out = Vec::new();
        let mut seen: Vec<&[u8]> = Vec::new();
        for entry in entries {
            if seen.contains(&entry.digest.as_slice()) {
                continue;
            }
            seen.push(&entry.digest);
            let Some(dir) = self.images.get() else {
                tracing::warn!("no toolkit image directory: an export image is not handed over");
                continue;
            };
            let name: String = entry
                .digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            let path = dir.join(name);
            let opened = std::fs::File::open(&path).and_then(|file| {
                let length = file.metadata()?.len();
                Ok((OwnedFd::from(file), length))
            });
            let (file, length) = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "an export image is not held");
                    continue;
                }
            };
            let message = wire::to_net::Message::ExportImage(wire::ExportImage {
                digest: entry.digest.clone(),
                length,
            });
            match encode_frame(&envelope(message)) {
                Ok(frame) => out.push(Outgoing {
                    frame: Frame::Encoded(frame),
                    descriptor: Some(file),
                }),
                Err(error) => tracing::error!(%error, "an export image does not encode"),
            }
        }
        out
    }

    /// Adds `entries` to the export table of the served admission `key` and waits for the
    /// worker's answer until `deadline`: each image handed over first.
    pub fn add_exports(
        &self,
        key: Key,
        entries: Vec<wire::ExportEntry>,
        deadline: Instant,
    ) -> Result<(), String> {
        let ask = self.asks.fetch_add(1, Ordering::AcqRel);
        let (answer, answered) = mpsc::sync_channel(1);
        {
            let mut state = self.state.lock();
            let placed = state
                .placed
                .get(&key)
                .copied()
                .ok_or_else(|| "no egress worker group serves the admission".to_owned())?;
            let mut frames = self.image_frames(&entries);
            let feed = self.feed(&mut state, placed.group);
            let Some(connection) = feed.live().map(|connection| connection.id) else {
                return Err("the egress worker's feed is not connected".to_owned());
            };
            let message = wire::to_net::Message::ExportAdd(wire::ExportAdd {
                ask,
                key: Some(wire_key(key)),
                entries,
            });
            let frame = encode_frame(&envelope(message)).map_err(|error| error.to_string())?;
            frames.push(Outgoing {
                frame: Frame::Encoded(frame),
                descriptor: None,
            });
            Self::queue(feed, frames);
            state
                .export_waiters
                .insert(ask, Waiter { connection, answer });
        }
        let outcome = answered
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|_| Err("the egress worker did not answer in time".to_owned()));
        self.state.lock().export_waiters.remove(&ask);
        outcome
    }

    /// A worker answered an export addition on connection `connection`.
    fn export_answered(&self, connection: u64, added: &wire::ExportAdded) {
        let state = self.state.lock();
        if let Some(waiter) = state
            .export_waiters
            .get(&added.ask)
            .filter(|waiter| waiter.connection == connection)
        {
            let _ = waiter.answer.try_send(match &added.refused {
                None => Ok(()),
                Some(reason) => Err(reason.clone()),
            });
        }
    }

    /// The supervisor that places executions in groups; set once. Before it places anything
    /// and before any feed is dialled, what the workers of the groups it took back serve is
    /// taken back with them.
    pub fn attach(&self, supervisor: Arc<EgressSupervisor>) {
        if self.supervisor.get().is_some() {
            return;
        }
        self.adopt(&supervisor);
        let _ = self.supervisor.set(supervisor);
    }

    /// Asks the worker of each group `supervisor` holds what it serves, and takes each
    /// execution's place back in that group. A worker that does not answer, or answers as
    /// another group or version, gives nothing back: its admissions are placed as they come.
    fn adopt(&self, supervisor: &EgressSupervisor) {
        let mut workers = 0usize;
        let mut adopted = 0usize;
        for (group, version, ..) in supervisor.groups() {
            let inventory = match inspect(&management_socket(&self.run_dir, &group)) {
                Ok(inventory) => inventory,
                Err(error) => {
                    tracing::debug!(%group, %error, "an egress worker answers no inventory");
                    continue;
                }
            };
            let named = inventory.worker.as_ref().is_some_and(|worker| {
                worker.id.as_slice() == group.as_bytes().as_slice() && worker.version == version
            });
            if !named {
                tracing::warn!(%group, "an egress worker answers as another group or version: nothing of it is taken back");
                continue;
            }
            workers += 1;
            let mut state = self.state.lock();
            for held in &inventory.admissions {
                let (Some(key), Ok(sandbox)) = (
                    held.key.as_ref().and_then(key_of),
                    SandboxId::parse(&held.sandbox_id),
                ) else {
                    continue;
                };
                let execution = ExecutionKey {
                    epoch: key.0,
                    sandbox,
                    generation: held.generation,
                };
                if supervisor.adopt(execution, group) {
                    state.adopted.insert(key, Placed { execution, group });
                    adopted += 1;
                }
            }
        }
        if workers > 0 {
            tracing::info!(
                workers,
                adopted,
                "the egress workers' admissions are taken back in their groups"
            );
        }
    }

    /// Recovery has restated every admission the node holds: an admission a worker still
    /// serves beyond them is none of the node's. Its place is freed, and its worker is stated
    /// its admissions again, which retires the rest. Answers the admissions let go.
    pub fn settle(&self) -> usize {
        let Some(supervisor) = self.supervisor.get() else {
            return 0;
        };
        let (left, stops) = {
            let mut state = self.state.lock();
            let left: Vec<Placed> = state.adopted.drain().map(|(_, placed)| placed).collect();
            let stops: Vec<WorkerGroup> = left
                .iter()
                .filter_map(|gone| self.vacated(&state, &gone.execution))
                .collect();
            let groups: AHashSet<Uuid> = left.iter().map(|gone| gone.group).collect();
            for group in groups {
                let frame = Self::state_frame(&state, group);
                let feed = self.feed(&mut state, group);
                if let Ok(frame) = frame {
                    Self::queue(feed, vec![frame]);
                }
            }
            (left.len(), stops)
        };
        // Outside the feeds' lock: an older group's last place stops its worker, and so does
        // an older group that serves nothing.
        for group in &stops {
            supervisor.stop(group);
        }
        supervisor.stop_idle();
        if left > 0 {
            tracing::info!(
                left,
                "admissions no sandbox of the node holds are retired from their egress workers"
            );
        }
        left
    }

    /// The `State` of group `group`: the admissions placed in it and the ones taken back with
    /// it, and the ones it is retiring.
    fn state_frame(state: &FeedState, group: Uuid) -> std::io::Result<Outgoing> {
        let of_group = |held: &AHashMap<Key, Placed>| -> Vec<wire::AdmissionKey> {
            held.iter()
                .filter(|(_, placed)| placed.group == group)
                .map(|(key, _)| wire_key(*key))
                .collect()
        };
        let mut admissions = of_group(&state.placed);
        admissions.extend(of_group(&state.adopted));
        let message = wire::to_net::Message::State(wire::State {
            routes: Vec::new(),
            admissions,
            retiring: of_group(&state.retiring),
        });
        encode_frame(&envelope(message))
            .map(|frame| Outgoing {
                frame: Frame::Encoded(frame),
                descriptor: None,
            })
            .map_err(|error| std::io::Error::other(error.to_string()))
    }

    /// Places `execution` in a prepared group of the active version for its admission `key`, in
    /// memory alone; the refusal says why none has a place.
    pub fn assign(&self, key: Key, execution: ExecutionKey) -> Result<Uuid, String> {
        self.place(&mut self.state.lock(), key, execution)
    }

    /// The admission `key` [`EgressFeeds::assign`] placed is not opened after all: its place is
    /// free again where no other admission of the execution holds it.
    pub fn unassign(&self, key: Key) {
        let stop = {
            let mut state = self.state.lock();
            let gone = state.placed.remove(&key);
            gone.and_then(|gone| self.vacated(&state, &gone.execution))
        };
        self.stop(stop);
    }

    /// The group that holds the place of `key`'s execution: the one that has it, or one with
    /// room. The supervisor is asked under the feeds' lock, so that no confirmation frees the
    /// place of the execution between the two.
    fn place(
        &self,
        state: &mut FeedState,
        key: Key,
        execution: ExecutionKey,
    ) -> Result<Uuid, String> {
        if let Some(placed) = state.placed.get(&key) {
            return Ok(placed.group);
        }
        // An admission its worker served across the restart: it is the node's again.
        if let Some(placed) = state.adopted.remove(&key) {
            state.placed.insert(key, placed);
            return Ok(placed.group);
        }
        let Some(supervisor) = self.supervisor.get() else {
            return Err("the egress worker supervisor is not running yet".to_owned());
        };
        let group = supervisor
            .assign(execution)
            .map_err(|refusal| match refusal {
                AssignRefusal::NoPlace => "no prepared egress worker group has a place".to_owned(),
                AssignRefusal::NoVersion => "no egress worker version is active".to_owned(),
            })?;
        state.placed.insert(key, Placed { execution, group });
        Ok(group)
    }

    /// Frees the place of `execution` where no admission of it is left, served or retiring: an
    /// execution whose admission closed and opened again has two, and one place. Answers the
    /// group that is owed a stop.
    fn vacated(&self, state: &FeedState, execution: &ExecutionKey) -> Option<WorkerGroup> {
        let held = [&state.placed, &state.adopted, &state.retiring]
            .into_iter()
            .flat_map(|admissions| admissions.values())
            .any(|placed| placed.execution == *execution);
        if held {
            return None;
        }
        self.supervisor.get()?.vacate(execution)
    }

    /// Stops the group a vacated place owed a stop, outside the feeds' lock: it waits for the
    /// service manager.
    fn stop(&self, group: Option<WorkerGroup>) {
        if let (Some(group), Some(supervisor)) = (group, self.supervisor.get()) {
            supervisor.stop(&group);
        }
    }

    /// The admissions placed and the ones retiring.
    pub fn counts(&self) -> (usize, usize) {
        let state = self.state.lock();
        (state.placed.len(), state.retiring.len())
    }

    /// Whether group `group`'s feed is connected.
    pub fn connected(&self, group: &Uuid) -> bool {
        self.state
            .lock()
            .feeds
            .get(group)
            .is_some_and(|feed| feed.live().is_some())
    }

    fn feed<'a>(&self, state: &'a mut FeedState, group: Uuid) -> &'a mut Feed {
        state.feeds.entry(group).or_insert_with(|| Feed {
            socket: management_socket(&self.run_dir, &group),
            connection: None,
            prepared: AHashSet::new(),
        })
    }

    /// The frames of an `Admit`: the policy's content and binding first where this connection
    /// has not had them, then the admission with the hub attached.
    fn admit_frames(&self, feed: &mut Feed, admit: wire::Admit) -> Vec<Outgoing> {
        let mut out = Vec::new();
        let digest = admit
            .identity
            .as_ref()
            .map(|identity| identity.policy_digest.clone())
            .unwrap_or_default();
        if !digest.is_empty()
            && !feed.prepared.contains(&digest)
            && let Some(policy) = self.policies.resolve(&digest)
        {
            for message in policy.messages(&digest) {
                if let Ok(frame) = encode_frame(&envelope(message)) {
                    out.push(Outgoing {
                        frame: Frame::Encoded(frame),
                        descriptor: None,
                    });
                }
            }
            feed.prepared.insert(digest);
        }
        let descriptor = match (self.hub)() {
            Ok(descriptor) => descriptor,
            Err(error) => {
                tracing::warn!(%error, "the hub's descriptor is not there: the admission waits");
                return out;
            }
        };
        // Each image the admission's table names reaches the worker before the table.
        if let Some(exports) = &admit.exports {
            out.extend(self.image_frames(&exports.entries));
        }
        out.push(Outgoing {
            frame: Frame::Admit(Box::new(admit)),
            descriptor: Some(descriptor),
        });
        out
    }

    fn queue(feed: &Feed, frames: Vec<Outgoing>) {
        if let Some(connection) = feed.live() {
            for frame in frames {
                // A connection that ended drops what it is sent: the next one replays.
                let _ = connection.frames.send(frame);
            }
        }
    }

    fn admit(&self, admit: wire::Admit) {
        let Some(identity) = admit.identity.clone() else {
            return;
        };
        let Some(key) = key_of(&wire::AdmissionKey {
            network_epoch: identity.network_epoch.clone(),
            mark: identity.mark,
        }) else {
            return;
        };
        let Ok(sandbox) = SandboxId::parse(&identity.sandbox_id) else {
            return;
        };
        let execution = ExecutionKey {
            epoch: key.0,
            sandbox,
            generation: identity.generation,
        };
        let mut state = self.state.lock();
        state.answers.remove(&key);
        let group = match self.place(&mut state, key, execution) {
            Ok(group) => group,
            Err(reason) => {
                tracing::warn!(%sandbox, mark = key.1, %reason, "an admission has no egress worker: it is not served");
                state.answers.insert(
                    key,
                    Answer {
                        connection: None,
                        outcome: Err(reason),
                    },
                );
                self.answered.notify_all();
                return;
            }
        };
        let feed = self.feed(&mut state, group);
        if feed.live().is_some() {
            let frames = self.admit_frames(feed, admit);
            Self::queue(feed, frames);
            return;
        }
        drop(state);
        // A group prepared since the last maintenance pass has no feed yet: it is dialled now,
        // and the dial states all of the group's admissions, this one with them. A failed dial
        // is left to the next pass.
        if let Some(feeds) = self.me.upgrade()
            && let Err(error) = feeds.dial(group)
        {
            tracing::debug!(%group, %error, "an admission's egress worker is not connected yet");
        }
    }

    fn retire(&self, key: Key) {
        let mut state = self.state.lock();
        state.answers.remove(&key);
        self.answered.notify_all();
        let held = state.placed.remove(&key);
        let Some(placed) = held.or_else(|| state.adopted.remove(&key)) else {
            drop(state);
            // No group serves it: nothing of it is left in the hub.
            self.confirm(key);
            return;
        };
        state.retiring.insert(key, placed);
        let feed = self.feed(&mut state, placed.group);
        let message = wire::to_net::Message::Retire(wire::Retire {
            key: Some(wire_key(key)),
        });
        if let Ok(frame) = encode_frame(&envelope(message)) {
            Self::queue(
                feed,
                vec![Outgoing {
                    frame: Frame::Encoded(frame),
                    descriptor: None,
                }],
            );
        }
    }

    /// A worker confirmed the admission `key` is retired: its execution's place is free where
    /// it was the execution's last, and the plane and the slot stock are told.
    pub fn confirm(&self, key: Key) {
        let stop = {
            let mut state = self.state.lock();
            let gone = state.retiring.remove(&key);
            gone.and_then(|gone| self.vacated(&state, &gone.execution))
        };
        self.stop(stop);
        self.plane.retired(&wire_key(key));
        (self.on_retired)(key);
    }

    /// Sends a live update's `phase` of the transfer from `previous` to `next` to the worker
    /// that serves `previous`, and waits for its acknowledgement until `deadline`. A `Prepare`
    /// places the replacement in the same group, and sends the replacement's policy first
    /// where the connection has not had it.
    pub fn transfer(
        &self,
        previous: &wire::AdmissionIdentity,
        next: &wire::AdmissionIdentity,
        phase: wire::PolicyTransferPhase,
        operation: &[u8; 16],
        deadline: Instant,
    ) -> Result<(), String> {
        let key = |identity: &wire::AdmissionIdentity| {
            key_of(&wire::AdmissionKey {
                network_epoch: identity.network_epoch.clone(),
                mark: identity.mark,
            })
            .ok_or_else(|| "a transfer names an admission of no epoch".to_owned())
        };
        let (previous_key, next_key) = (key(previous)?, key(next)?);
        let waiting = (operation.to_vec(), next_key, phase as i32);
        let (answer, answered) = mpsc::sync_channel(1);
        {
            let mut state = self.state.lock();
            let placed = state
                .placed
                .get(&previous_key)
                .or_else(|| state.placed.get(&next_key))
                .copied()
                .ok_or_else(|| "no egress worker group serves the admission".to_owned())?;
            if phase == wire::PolicyTransferPhase::Prepare {
                state.placed.insert(next_key, placed);
            }
            let feed = self.feed(&mut state, placed.group);
            let Some(connection) = feed.live().map(|connection| connection.id) else {
                return Err("the egress worker's feed is not connected".to_owned());
            };
            let mut frames = Vec::new();
            let digest = next.policy_digest.clone();
            if !digest.is_empty()
                && !feed.prepared.contains(&digest)
                && let Some(policy) = self.policies.resolve(&digest)
            {
                for message in policy.messages(&digest) {
                    if let Ok(frame) = encode_frame(&envelope(message)) {
                        frames.push(Outgoing {
                            frame: Frame::Encoded(frame),
                            descriptor: None,
                        });
                    }
                }
                feed.prepared.insert(digest);
            }
            let budget = deadline.saturating_duration_since(Instant::now());
            let message = wire::to_net::Message::PolicyTransfer(wire::PolicyTransfer {
                operation: operation.to_vec(),
                previous: Some(previous.clone()),
                next: Some(next.clone()),
                phase: phase as i32,
                budget_ms: u32::try_from(budget.as_millis()).unwrap_or(u32::MAX),
            });
            let frame = encode_frame(&envelope(message)).map_err(|error| error.to_string())?;
            frames.push(Outgoing {
                frame: Frame::Encoded(frame),
                descriptor: None,
            });
            Self::queue(feed, frames);
            state
                .waiters
                .insert(waiting.clone(), Waiter { connection, answer });
        }
        let outcome = answered
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|_| Err("the egress worker did not acknowledge in time".to_owned()));
        self.state.lock().waiters.remove(&waiting);
        outcome
    }

    /// The transfer from `previous` to `next` is published: the execution's place is the
    /// replacement's from now on, and so is what its worker answered.
    pub fn transferred(&self, previous: Key, next: Key) {
        let mut state = self.state.lock();
        if let Some(placed) = state.placed.remove(&previous) {
            state.placed.entry(next).or_insert(placed);
        }
        if let Some(answer) = state.answers.remove(&previous) {
            state.answers.entry(next).or_insert(answer);
        }
        self.answered.notify_all();
    }

    /// A transfer to `next` was abandoned: the replacement holds no place.
    pub fn abandoned(&self, next: Key) {
        let mut state = self.state.lock();
        state.placed.remove(&next);
        state.answers.remove(&next);
        self.answered.notify_all();
    }

    /// The worker of connection `connection` answered the admission `key`. An answer of a
    /// connection its group no longer has says nothing: the next one was stated the admission
    /// again.
    fn admission_answered(&self, connection: u64, key: Key, outcome: Result<(), String>) {
        let mut state = self.state.lock();
        let current = state
            .placed
            .get(&key)
            .and_then(|placed| state.feeds.get(&placed.group))
            .and_then(|feed| feed.connection.as_ref())
            .is_some_and(|current| current.id == connection);
        if current {
            state.answers.insert(
                key,
                Answer {
                    connection: Some(connection),
                    outcome,
                },
            );
            self.answered.notify_all();
        }
    }

    /// Waits until the worker of the admission `key` serves it, its listeners bound: at once
    /// where it said so already. An error says why it is not served: its worker refused it, no
    /// group has a place for it, or no answer came by `deadline`. A connection that ends takes
    /// its answers with it, and the wait goes on over the next one, which is stated the
    /// admission again.
    pub fn await_served(&self, key: Key, deadline: Instant) -> Result<(), String> {
        let mut state = self.state.lock();
        let mut in_time = true;
        loop {
            if let Some(answer) = state.answers.get(&key) {
                return answer.outcome.clone();
            }
            if !state.placed.contains_key(&key) && !state.adopted.contains_key(&key) {
                return Err("no egress worker group serves the admission".to_owned());
            }
            if !in_time {
                return Err("the egress worker did not answer the admission in time".to_owned());
            }
            in_time = !self.answered.wait_until(&mut state, deadline).timed_out();
        }
    }

    /// A worker acknowledged a transfer on connection `connection`.
    fn acknowledged(&self, connection: u64, ack: &wire::PolicyTransferAck) {
        let Some(key) = ack.key.as_ref().and_then(key_of) else {
            return;
        };
        // A published replacement is served by the listeners of the admission it replaces, and
        // its worker says no more of it than this.
        if ack.error.is_none() && ack.phase == wire::PolicyTransferPhase::Publish as i32 {
            self.admission_answered(connection, key, Ok(()));
        }
        let state = self.state.lock();
        if let Some(waiter) = state
            .waiters
            .get(&(ack.operation.clone(), key, ack.phase))
            .filter(|waiter| waiter.connection == connection)
        {
            let _ = waiter.answer.try_send(match &ack.error {
                None => Ok(()),
                Some(error) => Err(error.clone()),
            });
        }
    }

    /// Connection `connection` ended: every transfer and export addition waiting on it fails,
    /// every usage ask is answered with nothing, and what its worker said of its admissions is
    /// forgotten.
    fn ended(&self, connection: u64) {
        let mut state = self.state.lock();
        state
            .answers
            .retain(|_, answer| answer.connection != Some(connection));
        for waiter in state.usage_waiters.values() {
            if waiter.connection == connection {
                let _ = waiter.answer.try_send(None);
            }
        }
        for waiter in state.waiters.values().chain(state.export_waiters.values()) {
            if waiter.connection == connection {
                let _ = waiter
                    .answer
                    .try_send(Err("the egress worker's feed ended".to_owned()));
            }
        }
    }

    /// One maintenance pass: a feed for every group the supervisor holds, each one not
    /// connected dialled again, and the feeds of groups that went dropped. Answers the feeds
    /// connected by this pass.
    pub fn maintain(self: &Arc<Self>) -> usize {
        let Some(supervisor) = self.supervisor.get() else {
            return 0;
        };
        let groups: Vec<Uuid> = supervisor
            .groups()
            .into_iter()
            .map(|(group, ..)| group)
            .collect();
        let mut connected = 0;
        for group in &groups {
            if self.connected(group) {
                continue;
            }
            match self.dial(*group) {
                Ok(()) => connected += 1,
                Err(error) => {
                    tracing::debug!(%group, %error, "an egress worker's feed is not connected")
                }
            }
        }
        let wanted: AHashSet<Uuid> = groups.into_iter().collect();
        self.state
            .lock()
            .feeds
            .retain(|group, _| wanted.contains(group));
        connected
    }

    /// Dials group `group`'s worker and states everything its feed holds: the group's
    /// admissions and its retiring ones, then each admission again.
    pub fn dial(self: &Arc<Self>, group: Uuid) -> std::io::Result<()> {
        let socket = management_socket(&self.run_dir, &group);
        let stream = UnixStream::connect(&socket)?;
        let reader = stream.try_clone()?;
        let (frames, queued) = mpsc::channel::<Outgoing>();
        let ended = Arc::new(AtomicBool::new(false));
        let writer_ended = Arc::clone(&ended);
        let writing = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("egress-feed-writer".to_owned())
            .spawn(move || {
                while let Ok(Outgoing { frame, descriptor }) = queued.recv() {
                    let Some(feeds) = writing.upgrade() else {
                        break;
                    };
                    let Some(frame) = feeds.encoded(frame) else {
                        continue;
                    };
                    drop(feeds);
                    if let Err(error) = write_frame(&stream, &frame, descriptor.as_ref()) {
                        tracing::info!(%error, "an egress worker's feed ended");
                        break;
                    }
                }
                writer_ended.store(true, Ordering::Release);
                let _ = stream.shutdown(std::net::Shutdown::Both);
            })?;
        let feeds = Arc::downgrade(self);
        let reader_ended = Arc::clone(&ended);
        let id = self.connections.fetch_add(1, Ordering::AcqRel);
        std::thread::Builder::new()
            .name("egress-feed-reader".to_owned())
            .spawn(move || {
                read_answers(reader, &feeds, id);
                reader_ended.store(true, Ordering::Release);
                if let Some(feeds) = feeds.upgrade() {
                    feeds.ended(id);
                }
            })?;
        let mut state = self.state.lock();
        let admissions: Vec<Key> = state
            .placed
            .iter()
            .filter(|(_, placed)| placed.group == group)
            .map(|(key, _)| *key)
            .collect();
        // Each is stated again below, and its worker answers again.
        for key in &admissions {
            state.answers.remove(key);
        }
        // What was taken back with the group is stated as held, so the first state of a
        // restart cuts nothing recovery has yet to restate.
        let first = Self::state_frame(&state, group);
        let feed = self.feed(&mut state, group);
        feed.socket = socket;
        feed.prepared.clear();
        feed.connection = Some(Connection {
            id,
            frames,
            ended: Arc::clone(&ended),
        });
        let mut out = Vec::new();
        match first {
            Ok(frame) => out.push(frame),
            Err(error) => {
                ended.store(true, Ordering::Release);
                return Err(error);
            }
        }
        for (epoch, mark) in admissions {
            if let Some(admit) = self.plane.admit_of(epoch, mark) {
                out.extend(self.admit_frames(feed, admit));
            }
        }
        Self::queue(feed, out);
        Ok(())
    }
}

/// How long an inspection waits for a worker: one that does not answer gives nothing back.
const INSPECT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Asks the worker at `socket` what it serves, on a connection of its own: the one message an
/// inspection takes, answered with the worker's inventory.
fn inspect(socket: &Path) -> std::io::Result<wire::Inventory> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(INSPECT_WAIT))?;
    stream.set_write_timeout(Some(INSPECT_WAIT))?;
    let ask = wire::to_net::Message::Inspect(wire::Inspect {});
    let frame =
        encode_frame(&envelope(ask)).map_err(|error| std::io::Error::other(error.to_string()))?;
    stream.write_all(&frame)?;
    let mut header = [0u8; FRAME_HEADER_BYTES];
    stream.read_exact(&mut header)?;
    let length = frame_length(header).map_err(|error| std::io::Error::other(error.to_string()))?;
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body)?;
    let answer = wire::FromNet::decode(body.as_slice())
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    match answer.message {
        Some(wire::from_net::Message::Inventory(inventory)) => Ok(inventory),
        Some(wire::from_net::Message::Refused(refused)) => {
            Err(std::io::Error::other(refused.reason))
        }
        _ => Err(std::io::Error::other("the worker answered no inventory")),
    }
}

/// Reads a worker's answers until its connection ends.
fn read_answers(mut reader: UnixStream, feeds: &std::sync::Weak<EgressFeeds>, connection: u64) {
    loop {
        let mut header = [0u8; FRAME_HEADER_BYTES];
        if reader.read_exact(&mut header).is_err() {
            return;
        }
        let Ok(length) = frame_length(header) else {
            return;
        };
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let Ok(message) = wire::FromNet::decode(body.as_slice()) else {
            return;
        };
        let Some(feeds) = feeds.upgrade() else {
            return;
        };
        match message.message {
            Some(wire::from_net::Message::Retired(retired)) => {
                if let Some(key) = retired.key.as_ref().and_then(key_of) {
                    feeds.confirm(key);
                }
            }
            Some(wire::from_net::Message::AdmitRefused(refused)) => {
                let mark = refused.key.as_ref().map(|key| key.mark);
                tracing::warn!(?mark, reason = %refused.reason, "an egress worker refused an admission");
                if let Some(key) = refused.key.as_ref().and_then(key_of) {
                    feeds.admission_answered(connection, key, Err(refused.reason));
                }
            }
            Some(wire::from_net::Message::Admitted(admitted)) => {
                let mark = admitted.key.as_ref().map(|key| key.mark);
                tracing::debug!(?mark, "an egress worker serves an admission");
                if let Some(key) = admitted.key.as_ref().and_then(key_of) {
                    feeds.admission_answered(connection, key, Ok(()));
                }
            }
            Some(wire::from_net::Message::PolicyTransferAck(ack)) => {
                feeds.acknowledged(connection, &ack);
            }
            Some(wire::from_net::Message::ExportAdded(added)) => {
                feeds.export_answered(connection, &added);
            }
            Some(wire::from_net::Message::Usage(answer)) => {
                feeds.usage_answered(connection, &answer);
            }
            Some(wire::from_net::Message::Refused(refused)) => {
                tracing::warn!(reason = %refused.reason, "an egress worker refused its feed");
                return;
            }
            _ => {}
        }
    }
}

impl NetLink for EgressFeeds {
    fn send(&self, message: wire::ToNet) {
        match message.message {
            Some(wire::to_net::Message::Admit(admit)) => self.admit(admit),
            Some(wire::to_net::Message::Retire(retire)) => {
                if let Some(key) = retire.key.as_ref().and_then(key_of) {
                    self.retire(key);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "feed.test.rs"]
mod tests;

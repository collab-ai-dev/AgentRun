//! The management feeds to the egress worker groups: one connection to each group's
//! `management.sock`, the admissions placed in that group, and what each worker answers.
//!
//! - Every `Admit` and `Retire` of the network plane comes here ([`EgressFeeds`] is the
//!   plane's admission link). An admission goes to the group its execution was placed in
//!   before its gates opened; one restated with no place (a restart) is placed now.
//! - A feed states everything first: the group's admissions and the ones it is retiring, then
//!   the policy of each admission, then its `Admit` with the hub's namespace descriptor attached
//!   to its frame's first byte.
//! - A worker holds a policy for as long as an admission runs under it. So a policy's binding
//!   goes before each message that needs it, and its documents where the worker may lack them: it
//!   keeps those a connection sent until it is told to forget them, which this side does before
//!   there are more than [`DOCUMENTS_IN_WAIT`].
//! - A lost connection leaves authorized traffic running; the maintenance pass dials again and
//!   replays the group's admissions, which the worker takes with the baseline it kept.
//! - A worker beats each second from the loop that serves its feed. A connection that says
//!   nothing for [`SILENT_AFTER`] is ended. Each frame tells the supervisor that the group is
//!   ready, and the end of a connection or a dial that fails that it is not: such a group takes
//!   no new execution and keeps its own.
//! - An admission its worker refused, or that found no place, is offered again from the
//!   maintenance pass, after 1 s and then twice as long each time, 30 s at most. One whose
//!   group went, its process gone for good, is placed in another.
//! - A restart moves and cuts nothing: before any feed is dialled, each group's worker is asked
//!   what it serves ([`EgressFeeds::attach`]), and each execution's place is taken back in that
//!   group. One a worker does not name has its place in the group its admission was recorded
//!   with, whether that worker answers or not: a group whose worker did not say what it serves
//!   is not dialled before recovery ended, since a state that names less would end the rest.
//!   The admissions taken back are stated to the worker as held until recovery has restated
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
//! Nothing else here waits for a worker: a send queues a frame for the feed's writer thread, which
//! opens the descriptor the frame carries as it writes it. A worker so far behind that
//! [`MOST_QUEUED`] frames wait for it loses its connection, and the next one states what holds.

use std::io::{IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use agentrun_egress::DOCUMENTS_IN_WAIT;
use agentrun_error::BoxError;
use agentrun_identity::{SandboxId, Uuid};
use agentrun_net::{AdmissionOutcome, NET_METRICS, WorkerCounts};
use agentrun_network_policy::PolicyDigest;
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

/// What a feed's writer thread writes. It holds no descriptor while it waits: the writer opens
/// the one its kind carries, off the create's path and outside the feeds' lock.
enum Frame {
    /// A frame encoded already, without a descriptor.
    Encoded(Vec<u8>),
    /// The toolkit image of a digest, with its length and its file.
    Image(Vec<u8>),
    /// An admission, with the counters its TAP has as it is written and the hub.
    Admit(Box<wire::Admit>),
}

/// The most frames that wait for a feed's writer, beyond what its connection began with: every
/// admission of its group stated again.
const MOST_QUEUED: usize = 4_096;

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
    frames: mpsc::Sender<Frame>,
    /// The frames that wait for the writer, and the most that may.
    waiting: Arc<AtomicUsize>,
    most: usize,
    stream: Arc<UnixStream>,
    ended: Arc<AtomicBool>,
}

impl Connection {
    /// Ends the connection: its reader and its writer see that it is over.
    fn end(&self) {
        self.ended.store(true, Ordering::Release);
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

/// What a transfer's acknowledgement is matched by: its operation, the replacement's key and
/// the phase.
type TransferKey = (Vec<u8>, Key, i32);

/// A transfer waiting for its acknowledgement on one connection.
struct Waiter {
    connection: u64,
    answer: mpsc::SyncSender<Result<(), String>>,
}

/// How long a connection may say nothing: a worker beats each second.
pub const SILENT_AFTER: Duration = Duration::from_secs(5);

/// When an admission no worker serves is offered again: first, and at most.
const OFFERED_AGAIN: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));

/// The groups whose workers are asked at a time.
const ASKED_AT_ONCE: usize = 16;

/// An admission no worker serves: refused, not sent, or with no place.
struct Unserved {
    /// When it is offered again.
    next: Instant,
    /// How long it waited for that.
    wait: Duration,
}

/// An admission its worker was told to retire.
struct Retiring {
    placed: Placed,
    since: Instant,
}

/// An admission to retire that nothing here knows the group of.
struct Owed {
    /// The groups whose worker may serve it, and did not say yet that it does not.
    by: AHashSet<Uuid>,
    since: Instant,
}

/// The feed of one group.
struct Feed {
    socket: PathBuf,
    connection: Option<Connection>,
    /// The policy documents that the worker holds for this connection, whatever it serves.
    documents: AHashSet<PolicyDigest>,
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

impl FeedState {
    /// The admission `key` is not served: it is offered again.
    fn not_served(&mut self, key: Key) {
        self.unserved.entry(key).or_insert_with(|| Unserved {
            next: Instant::now() + OFFERED_AGAIN.0,
            wait: OFFERED_AGAIN.0,
        });
    }

    /// Whether `connection` is the one group `group` has now.
    fn is_current(&self, connection: u64, group: Uuid) -> bool {
        let feed = self.feeds.get(&group);
        feed.and_then(|feed| feed.connection.as_ref())
            .is_some_and(|current| current.id == connection)
    }

    /// The feed of the group that serves `key`, while `connection` is the one it has.
    fn feed_of(&mut self, key: Key, connection: u64) -> Option<&mut Feed> {
        let group = self.placed.get(&key)?.group;
        self.feeds.get_mut(&group).filter(|feed| {
            let current = feed.connection.as_ref();
            current.is_some_and(|current| current.id == connection)
        })
    }

    /// Whether an admission of `execution` is left, served or retiring.
    fn holds(&self, execution: &ExecutionKey) -> bool {
        let served = self.placed.values().chain(self.adopted.values());
        served
            .chain(self.retiring.values().map(|retiring| &retiring.placed))
            .any(|placed| placed.execution == *execution)
    }
}

#[derive(Default)]
struct FeedState {
    placed: AHashMap<Key, Placed>,
    /// What each admission's worker answered, until the admission is stated again.
    answers: AHashMap<Key, Answer>,
    /// What the groups' workers served when this process took them back, until the plane
    /// states or retires each, or recovery ends.
    adopted: AHashMap<Key, Placed>,
    retiring: AHashMap<Key, Retiring>,
    /// The groups taken back whose worker did not say what it serves, until recovery ended.
    unasked: AHashSet<Uuid>,
    /// The groups an earlier process prepared, until their worker was first heard: it may serve
    /// what nothing here names.
    unheard: AHashSet<Uuid>,
    /// Admissions to retire that no group is known to serve, by the unheard groups whose worker
    /// may: each is asked, and the last answer confirms the retirement.
    owed: AHashMap<Key, Owed>,
    /// Admissions of the plane that no worker serves, offered again as they fall due.
    unserved: AHashMap<Key, Unserved>,
    feeds: AHashMap<Uuid, Feed>,
    waiters: AHashMap<TransferKey, Waiter>,
    /// Export additions waiting for their answer, by ask.
    export_waiters: AHashMap<u64, Waiter>,
    /// Usage asks waiting for their answer, by ask.
    usage_waiters: AHashMap<u64, UsageWaiter>,
}

/// Where a worker's confirmation of a retirement goes besides the plane and the supervisor.
pub type OnRetired = Arc<dyn Fn(Key) + Send + Sync>;

/// Asks the host's page cache for the whole image, so its first reader in a guest waits for no
/// disk. It answers before the reads end, and an image that is cached costs a look at its pages.
fn read_ahead(image: &std::fs::File) {
    #[cfg(target_os = "linux")]
    let _ = rustix::fs::fadvise(image, 0, None, rustix::fs::Advice::WillNeed);
    // macOS has no such call.
    #[cfg(not(target_os = "linux"))]
    let _ = image;
}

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

    /// The bytes of `frame` as it is written now and the descriptor it carries; none where there
    /// is nothing to write.
    fn opened(&self, frame: Frame) -> Option<(Vec<u8>, Option<OwnedFd>)> {
        let (message, descriptor) = match frame {
            Frame::Encoded(bytes) => return Some((bytes, None)),
            Frame::Image(digest) => self.image(digest)?,
            Frame::Admit(mut admit) => {
                let hub = match (self.hub)() {
                    Ok(hub) => hub,
                    Err(error) => {
                        tracing::warn!(%error, "the hub's descriptor is not there: the admission waits");
                        self.not_sent(admit.identity.as_ref());
                        return None;
                    }
                };
                admit.counters = self.counters_of(&admit.interface);
                (wire::to_net::Message::Admit(*admit), hub)
            }
        };
        encode_frame(&envelope(message))
            .inspect_err(
                |error| tracing::error!(%error, "a frame for an egress worker does not encode"),
            )
            .ok()
            .map(|bytes| (bytes, Some(descriptor)))
    }

    /// The admission of `identity` did not go out: it is offered again, where it is still placed.
    fn not_sent(&self, identity: Option<&wire::AdmissionIdentity>) {
        let key = identity.and_then(|identity| {
            key_of(&wire::AdmissionKey {
                network_epoch: identity.network_epoch.clone(),
                mark: identity.mark,
            })
        });
        let mut state = self.state.lock();
        if let Some(key) = key.filter(|key| state.placed.contains_key(key)) {
            state.not_served(key);
        }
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
            Self::queue(feed, vec![Frame::Encoded(frame)]);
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

    /// The frames that hand the worker each image `entries` name, once each.
    fn image_frames(entries: &[wire::ExportEntry]) -> Vec<Frame> {
        let mut seen = AHashSet::new();
        entries
            .iter()
            .filter(|entry| seen.insert(entry.digest.as_slice()))
            .map(|entry| Frame::Image(entry.digest.clone()))
            .collect()
    }

    /// What hands the worker the image of `digest`: its digest and length, and its file, opened
    /// read-only. An image the node does not hold is logged and left out: the worker serves the
    /// table without it, and refuses an entry that is added for it.
    fn image(&self, digest: Vec<u8>) -> Option<(wire::to_net::Message, OwnedFd)> {
        let Some(dir) = self.images.get() else {
            tracing::warn!("no toolkit image directory: an export image is not handed over");
            return None;
        };
        let name: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        let path = dir.join(name);
        let opened = std::fs::File::open(&path).and_then(|file| {
            let length = file.metadata()?.len();
            read_ahead(&file);
            Ok((OwnedFd::from(file), length))
        });
        match opened {
            Ok((file, length)) => {
                let image = wire::ExportImage { digest, length };
                Some((wire::to_net::Message::ExportImage(image), file))
            }
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "an export image is not held");
                None
            }
        }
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
            let mut frames = Self::image_frames(&entries);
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
            frames.push(Frame::Encoded(frame));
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

    /// Asks the worker of each ready group `supervisor` holds what it serves, several at once,
    /// and takes each execution's place back in that group. What a worker that does not answer
    /// serves is placed as it is restated, in the group its admission was recorded with.
    fn adopt(&self, supervisor: &EgressSupervisor) {
        let mut workers = 0usize;
        let mut adopted = 0usize;
        let groups: AHashSet<Uuid> = supervisor.groups().iter().map(|(id, ..)| *id).collect();
        {
            let mut state = self.state.lock();
            state.unasked = groups;
            // A group this process prepared serves nothing yet.
            state.unheard = supervisor.taken_back().into_iter().collect();
        }
        for some in supervisor.ready_groups().chunks(ASKED_AT_ONCE) {
            let inventories: Vec<Option<wire::Inventory>> = std::thread::scope(|scope| {
                let asked: Vec<_> = some
                    .iter()
                    .map(|group| scope.spawn(|| inventory_of(&self.run_dir, group)))
                    .collect();
                asked
                    .into_iter()
                    .zip(some)
                    .map(|(asked, group)| match asked.join() {
                        Ok(Ok(inventory)) => Some(inventory),
                        Ok(Err(error)) => {
                            tracing::warn!(group = %group.id, %error, "an egress worker answers no inventory");
                            None
                        }
                        Err(_) => None,
                    })
                    .collect()
            });
            let mut state = self.state.lock();
            for (group, inventory) in some.iter().zip(inventories) {
                let Some(inventory) = inventory else {
                    continue;
                };
                workers += 1;
                state.unasked.remove(&group.id);
                state.unheard.remove(&group.id);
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
                    let group = group.id;
                    if supervisor.adopt(execution, group) {
                        state.adopted.insert(key, Placed { execution, group });
                        adopted += 1;
                    }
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
    /// serves beyond them is none of the node's, and its worker is told to retire it. Its place
    /// is free once that is confirmed. Answers the admissions let go.
    pub fn settle(&self) -> usize {
        let Some(supervisor) = self.supervisor.get() else {
            return 0;
        };
        let left = {
            let mut state = self.state.lock();
            state.unasked.clear();
            let since = Instant::now();
            let left: Vec<(Key, Placed)> = state.adopted.drain().collect();
            let groups: AHashSet<Uuid> = left.iter().map(|(_, gone)| gone.group).collect();
            let leaving = left.iter().copied();
            state
                .retiring
                .extend(leaving.map(|(key, placed)| (key, Retiring { placed, since })));
            for group in groups {
                let frame = Self::state_frame(&state, group);
                let feed = self.feed(&mut state, group);
                if let Ok(frame) = frame {
                    Self::queue(feed, vec![frame]);
                }
            }
            left.len()
        };
        supervisor.recovered();
        if left > 0 {
            tracing::info!(
                left,
                "admissions no sandbox of the node holds are retired from their egress workers"
            );
        }
        left
    }

    /// The `State` of group `group`: the admissions placed in it and the ones taken back with
    /// it, and the ones it is retiring or may have to.
    fn state_frame(state: &FeedState, group: Uuid) -> std::io::Result<Frame> {
        let of_group = |(key, placed): (&Key, &Placed)| -> Option<wire::AdmissionKey> {
            (placed.group == group).then(|| wire_key(*key))
        };
        let served = state.placed.iter().chain(&state.adopted);
        let retiring = state.retiring.iter();
        let owed = state
            .owed
            .iter()
            .filter(|(_, owed)| owed.by.contains(&group));
        let message = wire::to_net::Message::State(wire::State {
            routes: Vec::new(),
            admissions: served.filter_map(of_group).collect(),
            retiring: retiring
                .filter_map(|(key, retiring)| of_group((key, &retiring.placed)))
                .chain(owed.map(|(key, _)| wire_key(*key)))
                .collect(),
        });
        encode_frame(&envelope(message))
            .map(Frame::Encoded)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }

    /// Places `execution` in a ready group of the active version for its admission `key`, in
    /// memory alone; the refusal says why none has a place.
    pub fn assign(&self, key: Key, execution: ExecutionKey) -> Result<Uuid, String> {
        self.place(&mut self.state.lock(), key, execution, None)
    }

    /// The admission `key` [`EgressFeeds::assign`] placed is not opened after all: its place is
    /// free again where no other admission of the execution holds it.
    pub fn unassign(&self, key: Key) {
        let mut state = self.state.lock();
        if let Some(gone) = state.placed.remove(&key) {
            self.vacated(&state, &gone.execution);
        }
    }

    /// The group that holds the place of `key`'s execution: the one that has it, the one the
    /// node recorded with the admission where the supervisor still holds that, or one with
    /// room. A recorded group is the execution's whether its worker is heard or not: it may
    /// serve it still. The supervisor is asked under the feeds' lock, so that no confirmation frees the
    /// place of the execution between the two.
    fn place(
        &self,
        state: &mut FeedState,
        key: Key,
        execution: ExecutionKey,
        recorded: Option<Uuid>,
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
        let group = match recorded.filter(|group| supervisor.adopt(execution, *group)) {
            Some(group) => group,
            None => supervisor
                .assign(execution)
                .map_err(|refusal| match refusal {
                    AssignRefusal::NoPlace => "no ready egress worker group has a place".to_owned(),
                    AssignRefusal::NoVersion => "no egress worker version is active".to_owned(),
                })?,
        };
        state.placed.insert(key, Placed { execution, group });
        Ok(group)
    }

    /// Frees the place of `execution` where no admission of it is left, served or retiring: an
    /// execution whose admission closed and opened again has two, and one place.
    fn vacated(&self, state: &FeedState, execution: &ExecutionKey) {
        if !state.holds(execution)
            && let Some(supervisor) = self.supervisor.get()
        {
            supervisor.release(execution);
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
            documents: AHashSet::new(),
        })
    }

    /// The frames that bring the worker of `feed` the policy `digest`: the documents it may lack,
    /// then what composes them.
    fn policy_frames(&self, feed: &mut Feed, digest: &str) -> Vec<Frame> {
        use wire::to_net::Message;
        if digest.is_empty() {
            return Vec::new();
        }
        let Some(policy) = self.policies.resolve(digest) else {
            return Vec::new();
        };
        let documents = policy.documents();
        let mut messages = Vec::new();
        let sent = &mut feed.documents;
        let lacking = documents
            .iter()
            .filter(|held| !sent.contains(held.digest()));
        if sent.len() + lacking.count() > DOCUMENTS_IN_WAIT {
            messages.push(Message::ForgetPolicyContent(wire::ForgetPolicyContent {}));
            sent.clear();
        }
        for document in documents {
            if sent.insert(*document.digest()) {
                messages.push(Message::PolicyContent(wire::PolicyContent {
                    digest: document.digest().to_string(),
                    canonical: document.canonical_bytes().into_bytes(),
                }));
            }
        }
        messages.push(Message::PolicyBinding(policy.stated(digest)));
        messages
            .into_iter()
            .filter_map(|message| encode_frame(&envelope(message)).ok())
            .map(Frame::Encoded)
            .collect()
    }

    /// Queues an `Admit` on `feed`: its policy first, then each image its table names, then the
    /// admission.
    fn queue_admit(&self, feed: &mut Feed, admit: wire::Admit) {
        let digest = admit
            .identity
            .as_ref()
            .map(|identity| &identity.policy_digest);
        let mut out = match digest {
            Some(digest) => self.policy_frames(feed, digest),
            None => Vec::new(),
        };
        if let Some(exports) = &admit.exports {
            out.extend(Self::image_frames(&exports.entries));
        }
        out.push(Frame::Admit(Box::new(admit)));
        Self::queue(feed, out);
    }

    /// Queues `frames` for the writer of `feed`, in order. A connection that ended drops what it
    /// is sent, and one with no room for more ends: the next one replays.
    fn queue(feed: &Feed, frames: Vec<Frame>) {
        let Some(connection) = feed.live() else {
            return;
        };
        if connection.waiting.load(Ordering::Acquire) >= connection.most {
            tracing::warn!(socket = %feed.socket.display(), "an egress worker is too far behind: its feed ends and is stated anew");
            connection.end();
            return;
        }
        connection.waiting.fetch_add(frames.len(), Ordering::AcqRel);
        for frame in frames {
            // The writer of a connection that ended is gone.
            let _ = connection.frames.send(frame);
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
        let recorded = self.plane.group_of(key.0, key.1);
        let mut state = self.state.lock();
        state.answers.remove(&key);
        let group = match self.place(&mut state, key, execution, recorded) {
            Ok(group) => group,
            Err(reason) => {
                tracing::warn!(%sandbox, mark = key.1, %reason, "an admission has no egress worker: it is offered again");
                state.not_served(key);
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
            self.queue_admit(feed, admit);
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
        state.unserved.remove(&key);
        self.answered.notify_all();
        let held = state.placed.remove(&key);
        let Some(placed) = held.or_else(|| state.adopted.remove(&key)) else {
            // Told already: its worker's answer is waited for.
            if state.retiring.contains_key(&key) || state.owed.contains_key(&key) {
                return;
            }
            if !state.unheard.is_empty() {
                let by = state.unheard.clone();
                for group in &by {
                    self.queue_retire(&mut state, *group, key);
                }
                let since = Instant::now();
                state.owed.insert(key, Owed { by, since });
                return;
            }
            drop(state);
            // No group serves it: nothing of it is left in the hub.
            self.confirm(key);
            return;
        };
        let since = Instant::now();
        state.retiring.insert(key, Retiring { placed, since });
        self.queue_retire(&mut state, placed.group, key);
    }

    /// Tells the worker of `group` to retire `key`, where it is connected: a later connection
    /// states it.
    fn queue_retire(&self, state: &mut FeedState, group: Uuid, key: Key) {
        let message = wire::to_net::Message::Retire(wire::Retire {
            key: Some(wire_key(key)),
        });
        if let Ok(frame) = encode_frame(&envelope(message)) {
            Self::queue(self.feed(state, group), vec![Frame::Encoded(frame)]);
        }
    }

    /// The worker of `group` says that nothing of the admission `key` is left with it.
    fn retired_by(&self, group: Uuid, key: Key) {
        {
            let mut state = self.state.lock();
            if let Some(owed) = state.owed.get_mut(&key) {
                owed.by.remove(&group);
                if !owed.by.is_empty() {
                    return;
                }
                state.owed.remove(&key);
            }
        }
        self.confirm(key);
    }

    /// The admission `key` is retired, as its worker confirmed or as no worker serves it: its
    /// execution's place is free where it was the execution's last, and the plane and the slot
    /// stock are told.
    pub fn confirm(&self, key: Key) {
        {
            let mut state = self.state.lock();
            if let Some(gone) = state.retiring.remove(&key) {
                self.vacated(&state, &gone.placed.execution);
            }
        }
        self.plane.retired(&wire_key(key));
        (self.on_retired)(key);
    }

    /// Ends the connection of the group that serves `key` and dials its worker anew, which
    /// states what the node permits: a worker that did not acknowledge that a live update was
    /// given up gives its sockets their marks back then.
    pub fn restate(self: &Arc<Self>, key: Key) {
        let group = {
            let mut state = self.state.lock();
            let held = state.placed.get(&key).or_else(|| state.adopted.get(&key));
            let Some(placed) = held.copied() else {
                return;
            };
            if let Some(feed) = state.feeds.get_mut(&placed.group)
                && let Some(connection) = feed.connection.take()
            {
                // Its writer ends with the last sender, and shuts the stream down.
                connection.ended.store(true, Ordering::Release);
            }
            placed.group
        };
        if let Err(error) = self.dial(group) {
            tracing::debug!(%group, %error, "an egress worker is not connected again yet");
        }
    }

    /// Sends a live update's `phase` of the transfer from `previous` to `next` to the worker
    /// that serves `previous`, and waits for its acknowledgement until `deadline`. A `Prepare`
    /// places the replacement in the same group, and sends the replacement's policy first.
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
                .or_else(|| state.adopted.get(&previous_key))
                .copied()
                .ok_or_else(|| "no egress worker group serves the admission".to_owned())?;
            let prepares = phase == wire::PolicyTransferPhase::Prepare;
            if prepares {
                state.placed.insert(next_key, placed);
            }
            let feed = self.feed(&mut state, placed.group);
            let Some(connection) = feed.live().map(|connection| connection.id) else {
                return Err("the egress worker's feed is not connected".to_owned());
            };
            let mut frames = Vec::new();
            if prepares {
                frames = self.policy_frames(feed, &next.policy_digest);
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
            frames.push(Frame::Encoded(frame));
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
        state.unserved.remove(&previous);
        self.answered.notify_all();
    }

    /// A transfer to `next` was abandoned: the replacement holds no place.
    pub fn abandoned(&self, next: Key) {
        let mut state = self.state.lock();
        state.placed.remove(&next);
        state.adopted.remove(&next);
        state.answers.remove(&next);
        self.answered.notify_all();
    }

    /// The worker of connection `connection` answered the admission `key`. An answer of a
    /// connection its group no longer has says nothing: the next one was stated the admission
    /// again. A refused admission is offered again, its policy's content with it.
    fn admission_answered(&self, connection: u64, key: Key, outcome: Result<(), String>) {
        let mut guard = self.state.lock();
        let state = &mut *guard;
        let Some(feed) = state.feed_of(key, connection) else {
            return;
        };
        if outcome.is_ok() {
            state.unserved.remove(&key);
        } else {
            // What the worker lacks may be a document: the next offer brings each again.
            feed.documents.clear();
            state.not_served(key);
        }
        state.answers.insert(
            key,
            Answer {
                connection: Some(connection),
                outcome,
            },
        );
        self.answered.notify_all();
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
        let mut state = self.state.lock();
        if ack.error.is_some()
            && let Some(feed) = state.feed_of(key, connection)
        {
            feed.documents.clear();
        }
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

    /// A frame came over connection `connection` of group `group`: its worker is heard.
    fn heard(&self, connection: u64, group: Uuid) {
        let mut state = self.state.lock();
        if !state.is_current(connection, group) {
            return;
        }
        state.unheard.remove(&group);
        if let Some(supervisor) = self.supervisor.get() {
            supervisor.set_ready(&group, true);
        }
    }

    /// Connection `connection` of group `group` ended, and where the group has no newer one its
    /// worker is not heard: every transfer and export addition waiting on it fails,
    /// every usage ask is answered with nothing, and what its worker said of its admissions is
    /// forgotten.
    fn ended(&self, connection: u64, group: Uuid) {
        let mut state = self.state.lock();
        if state.is_current(connection, group)
            && let Some(supervisor) = self.supervisor.get()
        {
            supervisor.set_ready(&group, false);
        }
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

    /// One maintenance pass: what a group that went held is placed again, a feed for every
    /// group the supervisor holds, each one not connected dialled again, and every admission no
    /// worker serves offered again as it falls due. Answers the feeds connected by this pass.
    pub fn maintain(self: &Arc<Self>) -> usize {
        let Some(supervisor) = self.supervisor.get() else {
            return 0;
        };
        self.leave_gone_groups(supervisor);
        let mut connected = 0;
        for (group, ..) in supervisor.groups() {
            if self.connected(&group) {
                continue;
            }
            match self.dial(group) {
                Ok(()) => connected += 1,
                Err(error) => {
                    tracing::debug!(%group, %error, "an egress worker's feed is not connected")
                }
            }
        }
        self.offer_again(Instant::now());
        self.observe(supervisor);
        connected
    }

    /// Drops the feeds of the groups the supervisor holds no more. A group goes with admissions
    /// only once its process is gone for good, so nothing of them is left: a retiring one is
    /// retired, and a served one is placed in another group.
    fn leave_gone_groups(&self, supervisor: &EgressSupervisor) {
        let (moved, retired) = {
            let mut state = self.state.lock();
            // Asked under the feeds' lock: nothing is placed in a group this look does not see.
            let held: AHashSet<Uuid> = supervisor.groups().iter().map(|(id, ..)| *id).collect();
            state.feeds.retain(|group, _| held.contains(group));
            state
                .adopted
                .retain(|_, placed| held.contains(&placed.group));
            let gone = |placed: &Placed| !held.contains(&placed.group);
            let placed = state.placed.iter();
            let moved: Vec<Key> = placed
                .filter(|(_, placed)| gone(placed))
                .map(|(key, _)| *key)
                .collect();
            for key in &moved {
                state.placed.remove(key);
            }
            let retiring = state.retiring.iter();
            let mut retired: Vec<Key> = retiring
                .filter(|(_, retiring)| gone(&retiring.placed))
                .map(|(key, _)| *key)
                .collect();
            state.unheard.retain(|group| held.contains(group));
            state.owed.retain(|key, owed| {
                owed.by.retain(|group| held.contains(group));
                if owed.by.is_empty() {
                    retired.push(*key);
                }
                !owed.by.is_empty()
            });
            (moved, retired)
        };
        for key in retired {
            self.confirm(key);
        }
        if !moved.is_empty() {
            tracing::warn!(
                admissions = moved.len(),
                "the egress worker groups of these admissions are gone: they are placed in others"
            );
        }
        for (epoch, mark) in moved {
            if let Some(admit) = self.plane.admit_of(epoch, mark) {
                self.admit(admit);
            }
        }
    }

    /// Offers every admission no worker serves again that is due at `now`.
    fn offer_again(&self, now: Instant) {
        let due: Vec<Key> = {
            let mut state = self.state.lock();
            let waiting = state.unserved.iter_mut();
            waiting
                .filter(|(_, unserved)| unserved.next <= now)
                .map(|(key, unserved)| {
                    unserved.wait = (unserved.wait * 2).min(OFFERED_AGAIN.1);
                    unserved.next = now + unserved.wait;
                    *key
                })
                .collect()
        };
        for (epoch, mark) in due {
            match self.plane.admit_of(epoch, mark) {
                Some(admit) => self.admit(admit),
                None => {
                    self.state.lock().unserved.remove(&(epoch, mark));
                }
            }
        }
    }

    /// Records the admissions, the groups and their places in the process's metrics.
    fn observe(&self, supervisor: &EgressSupervisor) {
        let (open, retiring, oldest, unserved) = {
            let state = self.state.lock();
            let retiring = state.retiring.values().map(|retiring| retiring.since);
            let owed = state.owed.values().map(|owed| owed.since);
            (
                state.placed.len() + state.adopted.len(),
                state.retiring.len() + state.owed.len(),
                retiring.chain(owed).min(),
                state.unserved.len(),
            )
        };
        let census = supervisor.census();
        NET_METRICS.admissions(open as u64, retiring as u64);
        NET_METRICS.oldest_retirement(oldest.map(|since| since.elapsed()));
        NET_METRICS.workers(&WorkerCounts {
            ready: census.ready as u64,
            silent: census.silent as u64,
            preparing: census.preparing as u64,
            draining: census.draining as u64,
            stopping: census.stopping as u64,
            used: census.used as u64,
            free: census.free as u64,
            version_blocked: census.blocked,
            unserved: unserved as u64,
        });
    }

    /// Dials group `group`'s worker and states everything its feed holds: the group's
    /// admissions and its retiring ones, then each admission again. Refused while recovery has
    /// not restated the admissions of a group whose worker did not say what it serves.
    pub fn dial(self: &Arc<Self>, group: Uuid) -> std::io::Result<()> {
        if self.state.lock().unasked.contains(&group) {
            return Err(std::io::Error::other(
                "recovery has not restated what its worker may serve",
            ));
        }
        let socket = management_socket(&self.run_dir, &group);
        let (stream, peer) = connect(&socket).inspect_err(|_| {
            if let Some(supervisor) = self.supervisor.get() {
                supervisor.set_ready(&group, false);
            }
        })?;
        stream.set_read_timeout(Some(SILENT_AFTER))?;
        let stream = Arc::new(stream);
        let reader = Arc::clone(&stream);
        let writer = Arc::clone(&stream);
        let (frames, queued) = mpsc::channel::<Frame>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let written = Arc::clone(&waiting);
        let ended = Arc::new(AtomicBool::new(false));
        let writer_ended = Arc::clone(&ended);
        let writing = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("egress-feed-writer".to_owned())
            .spawn(move || {
                while let Ok(frame) = queued.recv() {
                    written.fetch_sub(1, Ordering::AcqRel);
                    let Some(feeds) = writing.upgrade() else {
                        break;
                    };
                    let Some((frame, descriptor)) = feeds.opened(frame) else {
                        continue;
                    };
                    drop(feeds);
                    if let Err(error) = write_frame(&writer, &frame, descriptor.as_ref()) {
                        tracing::info!(%error, "an egress worker's feed ended");
                        break;
                    }
                }
                writer_ended.store(true, Ordering::Release);
                let _ = writer.shutdown(std::net::Shutdown::Both);
            })?;
        let feeds = Arc::downgrade(self);
        let reader_ended = Arc::clone(&ended);
        let id = self.connections.fetch_add(1, Ordering::AcqRel);
        std::thread::Builder::new()
            .name("egress-feed-reader".to_owned())
            .spawn(move || {
                read_answers(&reader, &feeds, (id, group), peer);
                reader_ended.store(true, Ordering::Release);
                // The worker serves one connection at a time: it sees that this one is over.
                let _ = reader.shutdown(std::net::Shutdown::Both);
                if let Some(feeds) = feeds.upgrade() {
                    feeds.ended(id, group);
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
        feed.documents.clear();
        feed.connection = Some(Connection {
            id,
            frames,
            waiting,
            most: usize::MAX,
            stream,
            ended: Arc::clone(&ended),
        });
        match first {
            Ok(frame) => Self::queue(feed, vec![frame]),
            Err(error) => {
                ended.store(true, Ordering::Release);
                return Err(error);
            }
        }
        for key in admissions {
            if let Some(admit) = self.plane.admit_of(key.0, key.1) {
                self.queue_admit(feed, admit);
            }
        }
        if let Some(connection) = &mut feed.connection {
            connection.most = connection.waiting.load(Ordering::Acquire) + MOST_QUEUED;
        }
        Ok(())
    }
}

/// How long an inspection waits for a worker: one that does not answer gives nothing back.
const INSPECT_WAIT: Duration = Duration::from_secs(2);

/// Connects to the management socket `socket`. Its directory belongs to the workers' account:
/// what listens there under another, root apart, is no worker. Answers the process that
/// listens, where the host names it.
fn connect(socket: &Path) -> std::io::Result<(UnixStream, Option<i32>)> {
    use std::os::unix::fs::MetadataExt;
    let stream = UnixStream::connect(socket)?;
    let Some((uid, pid)) = peer_of(&stream)? else {
        return Ok((stream, None));
    };
    let owner = match socket.parent() {
        Some(dir) => std::fs::metadata(dir)?.uid(),
        None => uid,
    };
    if uid != owner && uid != 0 {
        return Err(std::io::Error::other(format!(
            "uid {uid} listens at a socket of uid {owner}"
        )));
    }
    Ok((stream, Some(pid)))
}

/// The account and the process that listen at the other end of `stream`.
#[cfg(target_os = "linux")]
fn peer_of(stream: &UnixStream) -> std::io::Result<Option<(u32, i32)>> {
    let peer = rustix::net::sockopt::socket_peercred(stream)?;
    Ok(Some((
        peer.uid.as_raw(),
        rustix::process::Pid::as_raw(Some(peer.pid)),
    )))
}

/// Only Linux names both.
#[cfg(not(target_os = "linux"))]
fn peer_of(_stream: &UnixStream) -> std::io::Result<Option<(u32, i32)>> {
    Ok(None)
}

/// Whether the process that says `status` of itself is the one that listens at its socket.
fn is_peer(status: Option<&wire::Status>, peer: Option<i32>) -> bool {
    match (status, peer) {
        (Some(status), Some(peer)) => status.pid == peer,
        (status, None) => status.is_some(),
        (None, Some(_)) => false,
    }
}

/// Whether the worker of `group` under `run_dir` answers an inspection as that group.
pub fn answers(run_dir: &Path, group: &WorkerGroup) -> bool {
    inventory_of(run_dir, group)
        .inspect_err(
            |error| tracing::info!(group = %group.id, %error, "an egress worker does not answer"),
        )
        .is_ok()
}

/// Asks the worker of `group` what it serves, on a connection of its own: the one message an
/// inspection takes, answered with the worker's inventory. One that answers as another group,
/// version or process is not the group's worker.
fn inventory_of(run_dir: &Path, group: &WorkerGroup) -> std::io::Result<wire::Inventory> {
    let (mut stream, peer) = connect(&management_socket(run_dir, &group.id))?;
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
    let inventory = match answer.message {
        Some(wire::from_net::Message::Inventory(inventory)) => inventory,
        Some(wire::from_net::Message::Refused(refused)) => {
            return Err(std::io::Error::other(refused.reason));
        }
        _ => return Err(std::io::Error::other("the worker answered no inventory")),
    };
    let named = inventory.worker.as_ref().is_some_and(|worker| {
        worker.id.as_slice() == group.id.as_bytes().as_slice() && worker.version == group.version
    });
    if !named || !is_peer(inventory.status.as_ref(), peer) {
        return Err(std::io::Error::other(
            "it answers as another group, version or process",
        ));
    }
    Ok(inventory)
}

/// Reads the answers of the worker of a group over one connection, until it ends or says nothing
/// for [`SILENT_AFTER`]. `peer` is the process that listens at the worker's socket.
fn read_answers(
    mut reader: &UnixStream,
    feeds: &std::sync::Weak<EgressFeeds>,
    (connection, group): (u64, Uuid),
    peer: Option<i32>,
) {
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
        if !matches!(message.message, Some(wire::from_net::Message::Refused(_))) {
            feeds.heard(connection, group);
        }
        match message.message {
            Some(wire::from_net::Message::Beat(beat)) => {
                if !is_peer(beat.status.as_ref(), peer) {
                    tracing::warn!(%group, "an egress worker beats as another process");
                    return;
                }
            }
            Some(wire::from_net::Message::Retired(retired)) => {
                NET_METRICS.answer(AdmissionOutcome::Retired);
                if let Some(key) = retired.key.as_ref().and_then(key_of) {
                    feeds.retired_by(group, key);
                }
            }
            Some(wire::from_net::Message::AdmitRefused(refused)) => {
                let mark = refused.key.as_ref().map(|key| key.mark);
                NET_METRICS.answer(AdmissionOutcome::Refused);
                tracing::warn!(?mark, reason = %refused.reason, "an egress worker refused an admission: it is offered again");
                if let Some(key) = refused.key.as_ref().and_then(key_of) {
                    feeds.admission_answered(connection, key, Err(refused.reason));
                }
            }
            Some(wire::from_net::Message::Admitted(admitted)) => {
                NET_METRICS.answer(AdmissionOutcome::Admitted);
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

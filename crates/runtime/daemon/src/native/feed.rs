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
//! - A worker's `Retired` frees the execution's place, tells the slot stock the admission is
//!   gone, and ends the plane's retirement. A `Retire` for an admission no group holds is
//!   retired at once.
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
use agentrun_node::egress::{AssignRefusal, EgressSupervisor, ExecutionKey};
use agentrun_node::subsystems::{NetLink, NetPlane};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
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
    frame: Vec<u8>,
    descriptor: Option<OwnedFd>,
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

#[derive(Default)]
struct FeedState {
    placed: AHashMap<Key, Placed>,
    retiring: AHashMap<Key, Placed>,
    feeds: AHashMap<Uuid, Feed>,
    waiters: AHashMap<TransferKey, Waiter>,
    /// Export additions waiting for their answer, by ask.
    export_waiters: AHashMap<u64, Waiter>,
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
    connections: std::sync::atomic::AtomicU64,
    /// The directory of the toolkit images an export table names.
    images: OnceLock<PathBuf>,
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
            connections: std::sync::atomic::AtomicU64::new(1),
            images: OnceLock::new(),
            asks: std::sync::atomic::AtomicU64::new(1),
            me: me.clone(),
        })
    }

    /// Hands export images from `dir` (one file per digest, named by its hex); set once.
    pub fn serve_images_from(&self, dir: PathBuf) {
        let _ = self.images.set(dir);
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
                    frame,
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
                frame,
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

    /// The supervisor that places executions in groups; set once.
    pub fn attach(&self, supervisor: Arc<EgressSupervisor>) {
        let _ = self.supervisor.set(supervisor);
    }

    /// Places `execution` in a prepared group of the active version, in memory alone; the
    /// refusal says why none has a place.
    pub fn assign(&self, key: Key, execution: ExecutionKey) -> Result<Uuid, String> {
        let Some(supervisor) = self.supervisor.get() else {
            return Err("the egress worker supervisor is not running yet".to_owned());
        };
        let group = supervisor
            .assign(execution)
            .map_err(|refusal| match refusal {
                AssignRefusal::NoPlace => "no prepared egress worker group has a place".to_owned(),
                AssignRefusal::NoVersion => "no egress worker version is active".to_owned(),
            })?;
        self.state
            .lock()
            .placed
            .insert(key, Placed { execution, group });
        Ok(group)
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
                        frame,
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
        match encode_frame(&envelope(wire::to_net::Message::Admit(admit))) {
            Ok(frame) => out.push(Outgoing {
                frame,
                descriptor: Some(descriptor),
            }),
            Err(error) => tracing::error!(%error, "an admission does not encode"),
        }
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
        let placed = self.state.lock().placed.get(&key).copied();
        let group = match placed {
            Some(placed) => placed.group,
            None => {
                let known = self
                    .supervisor
                    .get()
                    .and_then(|supervisor| supervisor.group_of(&execution));
                match known {
                    Some(group) => {
                        self.state
                            .lock()
                            .placed
                            .insert(key, Placed { execution, group });
                        group
                    }
                    None => match self.assign(key, execution) {
                        Ok(group) => group,
                        Err(reason) => {
                            tracing::warn!(%sandbox, mark = key.1, %reason, "an admission has no egress worker: it is not served");
                            return;
                        }
                    },
                }
            }
        };
        let mut state = self.state.lock();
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
        let Some(placed) = state.placed.remove(&key) else {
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
                    frame,
                    descriptor: None,
                }],
            );
        }
    }

    /// A worker confirmed the admission `key` is retired: its execution's place is free, and
    /// the plane and the slot stock are told.
    pub fn confirm(&self, key: Key) {
        let placed = self.state.lock().retiring.remove(&key);
        if let (Some(placed), Some(supervisor)) = (placed, self.supervisor.get()) {
            supervisor.release(&placed.execution);
        }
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
                            frame,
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
                frame,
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
    /// replacement's from now on.
    pub fn transferred(&self, previous: Key, next: Key) {
        let mut state = self.state.lock();
        if let Some(placed) = state.placed.remove(&previous) {
            state.placed.entry(next).or_insert(placed);
        }
    }

    /// A transfer to `next` was abandoned: the replacement holds no place.
    pub fn abandoned(&self, next: Key) {
        self.state.lock().placed.remove(&next);
    }

    /// A worker acknowledged a transfer on connection `connection`.
    fn acknowledged(&self, connection: u64, ack: &wire::PolicyTransferAck) {
        let Some(key) = ack.key.as_ref().and_then(key_of) else {
            return;
        };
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

    /// Connection `connection` ended: every transfer and export addition waiting on it fails.
    fn ended(&self, connection: u64) {
        let state = self.state.lock();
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
        std::thread::Builder::new()
            .name("egress-feed-writer".to_owned())
            .spawn(move || {
                while let Ok(outgoing) = queued.recv() {
                    if let Err(error) =
                        write_frame(&stream, &outgoing.frame, outgoing.descriptor.as_ref())
                    {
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
        let retiring: Vec<Key> = state
            .retiring
            .iter()
            .filter(|(_, placed)| placed.group == group)
            .map(|(key, _)| *key)
            .collect();
        let feed = self.feed(&mut state, group);
        feed.socket = socket;
        feed.prepared.clear();
        feed.connection = Some(Connection {
            id,
            frames,
            ended: Arc::clone(&ended),
        });
        let mut out = Vec::new();
        let first = wire::to_net::Message::State(wire::State {
            routes: Vec::new(),
            admissions: admissions.iter().copied().map(wire_key).collect(),
            retiring: retiring.iter().copied().map(wire_key).collect(),
        });
        match encode_frame(&envelope(first)) {
            Ok(frame) => out.push(Outgoing {
                frame,
                descriptor: None,
            }),
            Err(error) => {
                ended.store(true, Ordering::Release);
                return Err(std::io::Error::other(error.to_string()));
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
            }
            Some(wire::from_net::Message::Admitted(admitted)) => {
                let mark = admitted.key.as_ref().map(|key| key.mark);
                tracing::debug!(?mark, "an egress worker serves an admission");
            }
            Some(wire::from_net::Message::PolicyTransferAck(ack)) => {
                feeds.acknowledged(connection, &ack);
            }
            Some(wire::from_net::Message::ExportAdded(added)) => {
                feeds.export_answered(connection, &added);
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

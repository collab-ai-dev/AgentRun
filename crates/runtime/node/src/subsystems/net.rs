//! The network plane over the network channel: routes are a projection of sandbox rows, sent as
//! each row commits; the network process's beats tell idle pause which sandboxes have sessions;
//! the capture's hold of a guest closes its data plane to new sessions.
//!
//! - [`NetPlane`] observes every committed row change ([`RowObserver`]) and keeps the route table
//!   the next connection's `State` states whole. A `warm` row is routed as `creating`; an ended or
//!   removed row is unrouted. Each route carries the row's `auto_resume`, for a VM with a
//!   display its desktop devices beside its VMM, and for a sandbox whose template runs the SDK
//!   daemon its SDK route: open with the daemon's credential while the daemon is ready. The
//!   owner's acknowledgment of a drained close is kept for the daemon's replacement.
//! - It is the engine's [`NetworkPlane`] (the data plane held around a capture) and its
//!   [`SessionActivity`] (from the beats).
//! - It carries the node's native egress admissions: an `Admit` for each admission the node
//!   recorded open (restated after the next connection's `State`, which lists them), a `Retire`
//!   for each it closed, listed as retiring until the network process says it is `Retired`. A
//!   slot's facts (the hub, the TAP, the listeners and the gateway) complete each `Admit` once
//!   the topology tells them ([`NetPlane::set_slot`]).
//! - [`NetConnection`] is the management connection to `<run_dir>/net/net.sock`: `State` first,
//!   then the changes, from a writer thread so an observer never blocks its writer; a reader
//!   thread takes beats and answers resume asks.
//! - A beat proves the network process serves. Once the node watches for one
//!   ([`NetPlane::watch_link`]), a plane that has heard none for [`NET_GRACE`] is unserved, and
//!   the node's traffic degraded, until the next beat.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::net::IpAddr;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;

use agentrun_artifact_format::{Bootstrap, GuestProfile};
use agentrun_error::BoxError;
use agentrun_identity::SandboxId;
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use agentrun_node_store::{NodeState, RowChange, RowObserver, SandboxEntry};
use agentrun_vmm_driver::jail::run_dir::{FRAMEBUFFER_LINK, RunDir, TABLET_SOCKET};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use prost::Message;

use crate::subsystems::{
    EgressAdmission, IdleHold, NET_BEAT_BOUND, NET_GRACE, NetworkPlane, SessionActivity,
};

/// What the topology knows of a sandbox's slot that an `Admit` carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotFacts {
    /// The hub's namespace, which the admission's descriptor must be.
    pub jail: wire::NamespaceIdentity,
    /// The slot's TAP in the hub.
    pub interface: String,
    /// The slot generation's listeners.
    pub listeners: Vec<wire::Listener>,
    /// The guest's gateway, which a live mount's forward listens on.
    pub gateway: IpAddr,
}

/// An admission's key: its epoch's number and its mark.
type AdmissionKey = (u64, u32);

fn key_of(admission: &EgressAdmission) -> AdmissionKey {
    (admission.epoch, admission.mark)
}

fn wire_key((epoch, mark): AdmissionKey) -> wire::AdmissionKey {
    wire::AdmissionKey {
        network_epoch: format!("e{epoch}"),
        mark,
    }
}

fn address(ip: IpAddr) -> Vec<u8> {
    match ip {
        IpAddr::V4(v4) => v4.octets().to_vec(),
        IpAddr::V6(v6) => v6.octets().to_vec(),
    }
}

/// The `Admit` of an admission, with what the slot's facts add.
fn admit_message(admission: &EgressAdmission, slot: Option<&SlotFacts>) -> wire::Admit {
    let gateway = slot.map_or(IpAddr::from([0, 0, 0, 0]), |slot| slot.gateway);
    wire::Admit {
        identity: Some(wire::AdmissionIdentity {
            network_epoch: format!("e{}", admission.epoch),
            sandbox_id: admission.sandbox.to_string(),
            generation: admission.generation,
            admission: admission.admission,
            mark: admission.mark,
            policy_digest: admission.policy_digest.clone(),
        }),
        open_flows: admission.flows.and_then(|flows| flows.open()),
        jail: slot.map(|slot| slot.jail),
        interface: slot.map(|slot| slot.interface.clone()).unwrap_or_default(),
        listeners: slot.map(|slot| slot.listeners.clone()).unwrap_or_default(),
        forwards: admission
            .forwards
            .iter()
            .map(|(guest, host)| wire::Forward {
                guest: Some(wire::Listener {
                    address: address(gateway),
                    port: u32::from(*guest),
                }),
                host: Some(wire::Listener {
                    address: vec![127, 0, 0, 1],
                    port: u32::from(*host),
                }),
            })
            .collect(),
        exports: admission.exports.as_ref().map(|entries| wire::Exports {
            guests: vec![wire::Listener {
                address: address(gateway),
                port: u32::from(crate::entry::toolkits::EXPORT_PORT),
            }],
            entries: entries.iter().filter_map(export_entry).collect(),
        }),
        counters: None,
    }
}

/// The SHA-256 bytes of a `sha256:<hex>` digest.
pub fn digest_bytes(digest: &str) -> Option<[u8; 32]> {
    let hex = digest.strip_prefix("sha256:")?;
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(at * 2..at * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// One entry of an export table as the network channel carries it.
pub fn export_entry(entry: &crate::subsystems::ExportTableEntry) -> Option<wire::ExportEntry> {
    Some(wire::ExportEntry {
        index: entry.index,
        tree: match entry.tree {
            crate::subsystems::ExportTree::Mounts => wire::ExportTree::Mounts as i32,
            crate::subsystems::ExportTree::Exports => wire::ExportTree::Exports as i32,
        },
        name: entry.name.clone(),
        digest: digest_bytes(&entry.digest)?.to_vec(),
        toolkit: entry.toolkit.clone(),
    })
}

/// Where the network plane sends: a connection to the network process, or nothing yet.
pub trait NetLink: Send + Sync {
    /// Sends one message; never blocks the caller.
    fn send(&self, message: wire::ToNet);
}

/// A link that drops what it is sent: the plane before its first connection, which states
/// everything when it comes.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLink;

impl NetLink for NoLink {
    fn send(&self, _message: wire::ToNet) {}
}

/// A link that keeps what it is sent, for tests.
#[derive(Debug, Default)]
pub struct KeptLink {
    sent: Mutex<Vec<wire::ToNet>>,
}

impl KeptLink {
    /// What was sent, taken.
    pub fn take(&self) -> Vec<wire::ToNet> {
        std::mem::take(&mut *self.sent.lock())
    }
}

impl NetLink for KeptLink {
    fn send(&self, message: wire::ToNet) {
        self.sent.lock().push(message);
    }
}

fn to_net(message: wire::to_net::Message) -> wire::ToNet {
    wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(message),
    }
}

/// The Unix time in milliseconds.
fn unix_ms() -> i64 {
    use crate::clock::Clock as _;
    crate::clock::SystemClock.now_ms()
}

/// The lifecycle a route names for a row's state; none for a row that is not routed.
fn lifecycle(state: NodeState) -> Option<wire::Lifecycle> {
    use wire::Lifecycle as L;
    Some(match state {
        NodeState::Creating | NodeState::Warm => L::Creating,
        NodeState::Restoring => L::CreatingFromArtifact,
        NodeState::Running => L::Running,
        NodeState::Snapshotting => L::Snapshotting,
        NodeState::Forking => L::Forking,
        NodeState::Pausing => L::Pausing,
        NodeState::Paused => L::PausedLocalReady,
        NodeState::Archiving => L::Archiving,
        NodeState::Resuming => L::Resuming,
        NodeState::RollingBack => L::RollingBack,
        NodeState::Killing => L::Killing,
        NodeState::Quarantined => L::Quarantined,
        NodeState::Ended => return None,
    })
}

fn data_plane(held: bool) -> i32 {
    if held {
        wire::DataPlane::Held as i32
    } else {
        wire::DataPlane::Open as i32
    }
}

/// The route of a row, or none where the row is not routed. The row says all of it: nothing here
/// asks the file system, for a commit's observer calls it under its shard's writer.
pub fn route_of(guests: &Guests, entry: &SandboxEntry, held: bool) -> Option<wire::Route> {
    let state = lifecycle(entry.state)?;
    let record = &entry.record;
    let run_dir = record
        .backend_id
        .map(|backend| RunDir::new(&guests.system_dir, backend));
    let vsock = run_dir
        .as_ref()
        .map(|dir| dir.vsock_socket().into_os_string().into_encoded_bytes());
    let device = |dir: &RunDir, name| dir.path().join(name).into_os_string().into_encoded_bytes();
    let desktop = (run_dir.as_ref())
        .filter(|_| record.display)
        .map(|dir| wire::DesktopDevices {
            framebuffer: device(dir, FRAMEBUFFER_LINK),
            tablet: device(dir, TABLET_SOCKET),
        });
    let resume_mode = matches!(entry.state, NodeState::Paused | NodeState::Archiving).then(|| {
        let cold = record
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| snapshot.memory_form == "filesystem_only");
        if cold {
            wire::ResumeMode::ColdBoot as i32
        } else {
            wire::ResumeMode::MemoryRestore as i32
        }
    });
    Some(wire::Route {
        sandbox_id: entry.sandbox_id.to_string(),
        state: state as i32,
        resume_mode,
        vsock,
        tenancy: record.tenancy.0,
        execution_id: record
            .execution_id
            .map(|execution| execution.uuid().as_bytes().to_vec())
            .unwrap_or_default(),
        sdk: crate::envd::sdk_route(record),
        data_plane: data_plane(held),
        auto_resume: Some(record.lifecycle.auto_resume),
        desktop,
        desktop_system: guests.desktop as i32,
    })
}

/// What a node's routes say of every guest alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guests {
    /// Where the VMMs' run directories are.
    pub system_dir: PathBuf,
    /// Whose desktop the guests show.
    pub desktop: wire::DesktopSystem,
}

impl Guests {
    /// The guests of `profile`, whose VMMs' run directories are under `system_dir`.
    pub fn new(system_dir: impl Into<PathBuf>, profile: &GuestProfile) -> Self {
        Guests {
            system_dir: system_dir.into(),
            desktop: desktop_of(profile),
        }
    }
}

/// Whose desktop a guest of `profile` shows.
fn desktop_of(profile: &GuestProfile) -> wire::DesktopSystem {
    match profile.bootstrap {
        Bootstrap::AndroidInit => wire::DesktopSystem::Android,
        _ if profile.desktop => wire::DesktopSystem::Macos,
        _ => wire::DesktopSystem::Unspecified,
    }
}

/// A sandbox's sessions, as the beats report them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sessions {
    Busy,
    IdleSince(i64),
}

impl Sessions {
    /// What the network process says of a sandbox.
    fn stated(activity: &wire::Activity) -> Option<(SandboxId, Self)> {
        let sandbox = SandboxId::parse(&activity.sandbox_id).ok()?;
        let now = match activity.idle.as_ref()? {
            wire::activity::Idle::Busy(_) => Sessions::Busy,
            wire::activity::Idle::Since(since) => Sessions::IdleSince(since.saturating_mul(1_000)),
        };
        Some((sandbox, now))
    }

    /// The same sessions once the process that relayed them is gone, at `now_ms`.
    fn ended(self, now_ms: i64) -> Self {
        match self {
            Sessions::Busy => Sessions::IdleSince(now_ms),
            idle => idle,
        }
    }
}

/// A network process that handed over to the next one: it relays the sessions it has to their
/// end, so its routes still change and its sessions still count.
struct Leaving {
    connection: u64,
    link: Arc<dyn NetLink>,
    sessions: AHashMap<SandboxId, Sessions>,
}

struct PlaneState {
    /// The connection routes go to, and its number.
    link: Arc<dyn NetLink>,
    connection: u64,
    /// Whether its process said that it handed over: the next connection leaves it in place.
    handed_over: bool,
    leaving: Option<Leaving>,
    routes: BTreeMap<SandboxId, wire::Route>,
    rows: AHashMap<SandboxId, Arc<SandboxEntry>>,
    /// The sandboxes whose egress is closed.
    held: AHashSet<SandboxId>,
    /// The guests that a snapshot has without a filesystem of theirs, by how many hold them.
    parted: AHashMap<SandboxId, u32>,
    sessions: AHashMap<SandboxId, Sessions>,
    admissions: BTreeMap<AdmissionKey, EgressAdmission>,
    retiring: BTreeSet<AdmissionKey>,
    slots: AHashMap<SandboxId, SlotFacts>,
    /// The highest epoch of each sandbox's SDK route the owner acknowledged drained.
    drained: AHashMap<SandboxId, u64>,
    /// The asks whether a sandbox is idle that wait for an answer, and the number of the next.
    idle_asks: AHashMap<u64, mpsc::Sender<()>>,
    next_idle_ask: u64,
}

impl PlaneState {
    fn over(link: Arc<dyn NetLink>) -> Self {
        PlaneState {
            link,
            connection: 0,
            handed_over: false,
            leaving: None,
            routes: BTreeMap::new(),
            rows: AHashMap::new(),
            held: AHashSet::new(),
            parted: AHashMap::new(),
            sessions: AHashMap::new(),
            admissions: BTreeMap::new(),
            retiring: BTreeSet::new(),
            slots: AHashMap::new(),
            drained: AHashMap::new(),
            idle_asks: AHashMap::new(),
            next_idle_ask: 1,
        }
    }

    /// The sessions that the process of `connection` reports: the one that serves, or one that is
    /// leaving.
    fn sessions_of(&mut self, connection: u64) -> Option<&mut AHashMap<SandboxId, Sessions>> {
        if self.connection == connection {
            return Some(&mut self.sessions);
        }
        let leaving = self.leaving.as_mut();
        leaving
            .filter(|leaving| leaving.connection == connection)
            .map(|leaving| &mut leaving.sessions)
    }

    /// Whether no new session goes to the guest of `sandbox`.
    fn holds(&self, sandbox: &SandboxId) -> bool {
        self.held.contains(sandbox) || self.parted.contains_key(sandbox)
    }

    /// Everything the node routes.
    fn stated(&self) -> wire::ToNet {
        to_net(wire::to_net::Message::State(wire::State {
            routes: self.routes.values().cloned().collect(),
            admissions: self.admissions.keys().copied().map(wire_key).collect(),
            retiring: self.retiring.iter().copied().map(wire_key).collect(),
        }))
    }

    /// Sends a route's change to the network process, and to one that is leaving.
    fn send_route(&self, message: wire::to_net::Message) {
        if let Some(leaving) = &self.leaving {
            leaving.link.send(to_net(message.clone()));
        }
        self.link.send(to_net(message));
    }

    /// The network process that was leaving is gone, and the sessions it relayed with it.
    fn left(&mut self) {
        let Some(leaving) = self.leaving.take() else {
            return;
        };
        let now = unix_ms();
        for (sandbox, sessions) in leaving.sessions {
            let Sessions::IdleSince(closed) = sessions.ended(now) else {
                continue;
            };
            let held = self
                .sessions
                .entry(sandbox)
                .or_insert(Sessions::IdleSince(closed));
            if let Sessions::IdleSince(since) = held {
                *since = (*since).max(closed);
            }
        }
    }

    fn admits(&self) -> Vec<wire::ToNet> {
        self.admissions
            .values()
            .map(|admission| {
                to_net(wire::to_net::Message::Admit(admit_message(
                    admission,
                    self.slots.get(&admission.sandbox),
                )))
            })
            .collect()
    }
}

/// Told of each acknowledgement that a sandbox's SDK route, closed at an epoch, is drained.
pub type DrainedHook = Box<dyn Fn(SandboxId, u64) + Send + Sync>;

/// The network plane over the network channel.
///
/// Its routes change and are sent under one lock, so a connection hears each route's changes in
/// the order they were made, and nothing between its first statement and the changes after it.
pub struct NetPlane {
    guests: Guests,
    /// Where admissions go where they are not the network process's: the egress workers'
    /// feeds.
    admissions_to: Mutex<Option<Arc<dyn NetLink>>>,
    state: Mutex<PlaneState>,
    sdk_drained: std::sync::RwLock<Option<DrainedHook>>,
    /// The network process's last proof that it serves. None on a node that watches no network
    /// process.
    served: Mutex<Option<Served>>,
}

/// When the network process last proved it serves.
#[derive(Clone, Copy, Debug)]
struct Served {
    /// The start of the watch, then each beat.
    at: std::time::Instant,
    /// Whether a beat ever came.
    beaten: bool,
}

impl std::fmt::Debug for NetPlane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetPlane")
            .field("routes", &self.state.lock().routes.len())
            .finish_non_exhaustive()
    }
}

impl NetPlane {
    /// The plane of a node of Linux guests whose VMMs' run directories are under `system_dir`,
    /// sending on `link`.
    pub fn new(system_dir: impl Into<PathBuf>, link: Arc<dyn NetLink>) -> Self {
        NetPlane {
            guests: Guests::new(system_dir, &agentrun_artifact_format::profile::LINUX),
            admissions_to: Mutex::new(None),
            state: Mutex::new(PlaneState::over(link)),
            sdk_drained: std::sync::RwLock::new(None),
            served: Mutex::new(None),
        }
    }

    /// The same plane of a node whose guests are of `profile`.
    pub fn of_guests(mut self, profile: &GuestProfile) -> Self {
        self.guests.desktop = desktop_of(profile);
        self
    }

    /// Sends on `link` from now on; a new connection states everything first, then each
    /// admission it permits, where admissions are its own. Answers the connection's number,
    /// which what it hears names. The connection before it goes, unless its process said that it
    /// handed over: that one hears each route until its connection ends.
    pub fn relink(&self, link: Arc<dyn NetLink>) -> u64 {
        let own_admissions = self.admissions_to.lock().is_none();
        let mut state = self.state.lock();
        link.send(state.stated());
        if own_admissions {
            for admit in state.admits() {
                link.send(admit);
            }
        }
        let before = std::mem::replace(&mut state.link, link);
        let connection = state.connection;
        state.connection += 1;
        if std::mem::take(&mut state.handed_over) {
            state.left();
            state.leaving = Some(Leaving {
                connection,
                link: before,
                sessions: std::mem::take(&mut state.sessions),
            });
        } else {
            // A process that still has them says so with its next beat.
            let now = unix_ms();
            for sessions in state.sessions.values_mut() {
                *sessions = sessions.ended(now);
            }
        }
        state.connection
    }

    /// The process of `connection` handed over: its successor accepts the next connection, and
    /// it only relays what it has to the end.
    pub fn handed_over(&self, connection: u64) {
        let mut state = self.state.lock();
        if state.connection == connection {
            state.handed_over = true;
        }
    }

    /// `connection` ended.
    pub fn ended(&self, connection: u64) {
        let mut state = self.state.lock();
        if state
            .leaving
            .as_ref()
            .is_some_and(|leaving| leaving.connection == connection)
        {
            state.left();
        }
    }

    /// Sends every `Admit` and `Retire` on `link` from now on (the egress workers' feeds),
    /// never to the network process; each admission the plane permits is sent there now.
    pub fn route_admissions(&self, link: Arc<dyn NetLink>) {
        // Installed first: a change from here on goes there too, and the feeds, which read the
        // plane themselves, take a statement twice.
        *self.admissions_to.lock() = Some(Arc::clone(&link));
        let admits = self.state.lock().admits();
        for admit in admits {
            link.send(admit);
        }
    }

    /// Adds `entries` to the export table of the admission keyed `(epoch, mark)`, as the plane
    /// restates it from now on; an entry it holds already is kept once. Sends nothing. The
    /// caller asks the serving worker for them after this: whether or not that answer arrives,
    /// the next statement carries them.
    pub fn add_exports(
        &self,
        epoch: u64,
        mark: u32,
        entries: &[crate::subsystems::ExportTableEntry],
    ) {
        let mut state = self.state.lock();
        if let Some(admission) = state.admissions.get_mut(&(epoch, mark)) {
            let table = admission.exports.get_or_insert_with(Vec::new);
            for entry in entries {
                if !table.contains(entry) {
                    table.push(entry.clone());
                }
            }
        }
    }

    /// The `Admit` of the admission keyed `(epoch, mark)` as the plane would send it now, with
    /// its slot's facts; none where the plane does not permit it.
    pub fn admit_of(&self, epoch: u64, mark: u32) -> Option<wire::Admit> {
        let state = self.state.lock();
        let admission = state.admissions.get(&(epoch, mark))?;
        Some(admit_message(
            admission,
            state.slots.get(&admission.sandbox),
        ))
    }

    /// The egress worker group the node recorded for the admission of `epoch` and `mark`.
    pub fn group_of(&self, epoch: u64, mark: u32) -> Option<agentrun_identity::Uuid> {
        self.state.lock().admissions.get(&(epoch, mark))?.group
    }

    /// The admissions the node permits now, by epoch and mark.
    pub fn admissions(&self) -> Vec<EgressAdmission> {
        self.state.lock().admissions.values().cloned().collect()
    }

    /// The admissions retired and not yet said to be gone, by epoch and mark.
    pub fn retiring(&self) -> Vec<(u64, u32)> {
        self.state.lock().retiring.iter().copied().collect()
    }

    /// A live update transferred the admission `previous` to `next`: the plane permits the
    /// replacement from now on, and its worker re-keyed what it serves (nothing is sent).
    pub fn transferred(&self, previous: (u64, u32), next: &EgressAdmission) {
        let mut state = self.state.lock();
        state.admissions.remove(&previous);
        state.admissions.insert(key_of(next), next.clone());
    }

    /// The network process says nothing of an admission is left.
    pub fn retired(&self, key: &wire::AdmissionKey) {
        let Some(epoch) = key
            .network_epoch
            .strip_prefix('e')
            .and_then(|digits| digits.parse::<u64>().ok())
        else {
            return;
        };
        self.state.lock().retiring.remove(&(epoch, key.mark));
    }

    /// Whether the plane holds the facts of the slot of `sandbox`.
    pub fn slot_known(&self, sandbox: &SandboxId) -> bool {
        self.state.lock().slots.contains_key(sandbox)
    }

    /// The topology tells a slot's facts: the sandbox's admissions are sent again with them.
    pub fn set_slot(&self, sandbox: SandboxId, slot: SlotFacts) {
        let admits: Vec<wire::Admit> = {
            let mut state = self.state.lock();
            state.slots.insert(sandbox, slot);
            let slot = state.slots.get(&sandbox);
            state
                .admissions
                .values()
                .filter(|admission| admission.sandbox == sandbox)
                .map(|admission| admit_message(admission, slot))
                .collect()
        };
        for admit in admits {
            self.send_admission(wire::to_net::Message::Admit(admit));
        }
    }

    /// Seeds the table with the rows the store holds now (its open), before the observer sees
    /// changes.
    pub fn seed(&self, rows: &[Arc<SandboxEntry>]) {
        let mut state = self.state.lock();
        for row in rows {
            let held = state.holds(&row.sandbox_id);
            if let Some(route) = route_of(&self.guests, row, held) {
                state.routes.insert(row.sandbox_id, route);
                state.rows.insert(row.sandbox_id, Arc::clone(row));
            }
        }
    }

    /// Everything the node routes now: the first message of a management connection.
    pub fn state(&self) -> wire::ToNet {
        self.state.lock().stated()
    }

    /// The route of a sandbox, as the table holds it.
    pub fn route(&self, sandbox: &SandboxId) -> Option<wire::Route> {
        self.state.lock().routes.get(sandbox).cloned()
    }

    /// Sends a change of an admission where admissions go. The workers' feeds read the plane
    /// themselves, so its lock is not held.
    fn send_admission(&self, message: wire::to_net::Message) {
        let link = match &*self.admissions_to.lock() {
            Some(link) => Arc::clone(link),
            None => Arc::clone(&self.state.lock().link),
        };
        link.send(to_net(message));
    }

    /// Takes `route`, the projection of the row `entry`, and sends it where it changed.
    fn reroute(
        state: &mut PlaneState,
        sandbox: SandboxId,
        entry: Option<Arc<SandboxEntry>>,
        route: Option<wire::Route>,
    ) {
        let held = state.holds(&sandbox);
        let message = match (route, entry) {
            (Some(mut route), Some(entry)) => {
                route.data_plane = data_plane(held);
                state.rows.insert(sandbox, entry);
                if state.routes.get(&sandbox) == Some(&route) {
                    return;
                }
                state.routes.insert(sandbox, route.clone());
                wire::to_net::Message::Route(wire::RouteChange { route: Some(route) })
            }
            _ => {
                state.rows.remove(&sandbox);
                state.held.remove(&sandbox);
                state.parted.remove(&sandbox);
                state.sessions.remove(&sandbox);
                state.drained.remove(&sandbox);
                if let Some(leaving) = &mut state.leaving {
                    leaving.sessions.remove(&sandbox);
                }
                if state.routes.remove(&sandbox).is_none() {
                    return;
                }
                wire::to_net::Message::Unroute(wire::Unroute {
                    sandbox_id: sandbox.to_string(),
                })
            }
        };
        state.send_route(message);
    }

    /// Changes who holds `sandbox`, and states its route again.
    fn hold(&self, sandbox: SandboxId, change: impl FnOnce(&mut PlaneState)) {
        let mut state = self.state.lock();
        change(&mut state);
        let held = state.holds(&sandbox);
        if let Some(entry) = state.rows.get(&sandbox).cloned() {
            let route = route_of(&self.guests, &entry, held);
            NetPlane::reroute(&mut state, sandbox, Some(entry), route);
        }
    }

    /// The owner says on `connection` that a sandbox's SDK route, closed at an epoch, has nothing
    /// in flight. Of a sandbox whose row is gone it says nothing: nobody waits, and nobody would
    /// forget it. A process that handed over knows nothing of its successor's calls.
    pub fn sdk_closed(&self, connection: u64, closed: &wire::SdkClosed) {
        let Ok(sandbox) = SandboxId::parse(&closed.sandbox_id) else {
            return;
        };
        {
            let mut state = self.state.lock();
            if state.connection != connection
                || state.handed_over
                || !state.rows.contains_key(&sandbox)
            {
                return;
            }
            let epoch = state.drained.entry(sandbox).or_insert(closed.epoch);
            *epoch = (*epoch).max(closed.epoch);
        }
        let hook = self
            .sdk_drained
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(hook) = &*hook {
            hook(sandbox, closed.epoch);
        }
    }

    /// Starts the watch for the network process's beats: from now the plane is unserved once
    /// [`NET_GRACE`] passes with none. A watch that runs keeps its last proof.
    pub fn watch_link(&self) {
        self.served.lock().get_or_insert_with(|| Served {
            at: std::time::Instant::now(),
            beaten: false,
        });
    }

    /// Whether, at `now`, the watched network process has not beaten for [`NET_GRACE`].
    pub fn unserved_at(&self, now: std::time::Instant) -> bool {
        self.served
            .lock()
            .is_some_and(|served| now.saturating_duration_since(served.at) >= NET_GRACE)
    }

    /// Whether, at `now`, the network process serves: its last beat is no older than
    /// [`NET_BEAT_BOUND`].
    pub fn up_at(&self, now: std::time::Instant) -> bool {
        self.served.lock().is_some_and(|served| {
            served.beaten && now.saturating_duration_since(served.at) < NET_BEAT_BOUND
        })
    }

    /// Takes a beat of `connection`: its network process serves, and each sandbox's session
    /// activity. The beat of a process that handed over says only the latter.
    pub fn beat(&self, connection: u64, beat: &wire::Beat) {
        let mut state = self.state.lock();
        if state.connection == connection {
            *self.served.lock() = Some(Served {
                at: std::time::Instant::now(),
                beaten: true,
            });
        }
        let Some(sessions) = state.sessions_of(connection) else {
            return;
        };
        sessions.extend(beat.activity.iter().filter_map(Sessions::stated));
    }

    /// Takes the answer of `connection` to an ask whether a sandbox is idle.
    pub fn idle(&self, connection: u64, answer: &wire::IdleAnswer) {
        let mut state = self.state.lock();
        let Some(sessions) = state.sessions_of(connection) else {
            return;
        };
        sessions.extend(answer.activity.iter().filter_map(Sessions::stated));
        if let Some(asker) = state.idle_asks.get(&answer.ask) {
            // One that waits no more has its time over.
            let _ = asker.send(());
        }
    }
}

impl RowObserver for NetPlane {
    fn committed(&self, change: &RowChange) {
        // Before the lock, which the commits of every shard take.
        let route = (change.after.as_ref()).and_then(|entry| route_of(&self.guests, entry, false));
        let mut state = self.state.lock();
        NetPlane::reroute(&mut state, change.sandbox_id, change.after.clone(), route);
    }
}

impl NetworkPlane for NetPlane {
    fn hand_over(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.open_egress(sandbox)
    }

    fn close_egress(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.hold(sandbox, |state| {
            state.held.insert(sandbox);
        });
        Ok(())
    }

    fn open_egress(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.hold(sandbox, |state| {
            state.held.remove(&sandbox);
        });
        Ok(())
    }

    fn hold_sessions(&self, sandbox: SandboxId) {
        self.hold(sandbox, |state| {
            *state.parted.entry(sandbox).or_insert(0) += 1;
        });
    }

    fn let_sessions(&self, sandbox: SandboxId) {
        self.hold(sandbox, |state| {
            if let Some(holders) = state.parted.get_mut(&sandbox) {
                *holders -= 1;
                if *holders == 0 {
                    state.parted.remove(&sandbox);
                }
            }
        });
    }

    fn release(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        let mut state = self.state.lock();
        state.held.remove(&sandbox);
        state.sessions.remove(&sandbox);
        if let Some(leaving) = &mut state.leaving {
            leaving.sessions.remove(&sandbox);
        }
        state.slots.remove(&sandbox);
        Ok(())
    }

    fn admit(&self, admission: &EgressAdmission) -> Result<(), BoxError> {
        let message = {
            let mut state = self.state.lock();
            let key = key_of(admission);
            state.retiring.remove(&key);
            state.admissions.insert(key, admission.clone());
            admit_message(admission, state.slots.get(&admission.sandbox))
        };
        self.send_admission(wire::to_net::Message::Admit(message));
        Ok(())
    }

    fn retire(&self, _sandbox: SandboxId, epoch: u64, mark: u32) -> Result<(), BoxError> {
        {
            let mut state = self.state.lock();
            state.admissions.remove(&(epoch, mark));
            state.retiring.insert((epoch, mark));
        }
        self.send_admission(wire::to_net::Message::Retire(wire::Retire {
            key: Some(wire_key((epoch, mark))),
        }));
        Ok(())
    }
}

impl SessionActivity for NetPlane {
    fn up(&self) -> bool {
        self.up_at(std::time::Instant::now())
    }

    fn unserved(&self) -> bool {
        self.unserved_at(std::time::Instant::now())
    }

    fn has_open_session(&self, sandbox: SandboxId) -> bool {
        let state = self.state.lock();
        let leaving = state.leaving.as_ref().map(|leaving| &leaving.sessions);
        [Some(&state.sessions), leaving]
            .into_iter()
            .flatten()
            .any(|sessions| sessions.get(&sandbox) == Some(&Sessions::Busy))
    }

    fn last_session_close_ms(&self, sandbox: SandboxId) -> Option<i64> {
        let state = self.state.lock();
        let leaving = state.leaving.as_ref().map(|leaving| &leaving.sessions);
        [Some(&state.sessions), leaving]
            .into_iter()
            .flatten()
            .filter_map(|sessions| match sessions.get(&sandbox) {
                Some(Sessions::IdleSince(ms)) => Some(*ms),
                _ => None,
            })
            .max()
    }

    fn sdk_drained(&self, sandbox: SandboxId, epoch: u64) -> bool {
        self.state
            .lock()
            .drained
            .get(&sandbox)
            .is_some_and(|acknowledged| *acknowledged >= epoch)
    }

    fn on_sdk_drained(&self, hook: DrainedHook) {
        *self
            .sdk_drained
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(hook);
    }

    fn answers(&self) -> bool {
        // A node that watches no network process has nobody who opens a session.
        if self.served.lock().is_none() {
            return true;
        }
        // The successor of one that handed over cannot be asked before it is connected.
        self.up() && !self.state.lock().handed_over
    }

    fn hold_if_idle(&self, sandbox: SandboxId, within: std::time::Duration) -> IdleHold {
        if self.served.lock().is_some() {
            if !self.answers() {
                return IdleHold::Unanswered;
            }
            let (answer, answers) = mpsc::channel();
            let (ask, asked) = {
                let mut state = self.state.lock();
                let ask = state.next_idle_ask;
                state.next_idle_ask += 1;
                state.idle_asks.insert(ask, answer);
                let message = to_net(wire::to_net::Message::Idle(wire::IdleAsk {
                    ask,
                    sandbox_id: sandbox.to_string(),
                }));
                // One that is leaving takes requests on the connections that it still has.
                let leaving = state.leaving.as_ref().map(|leaving| &leaving.link);
                let asked = [Some(&state.link), leaving].into_iter().flatten();
                (ask, asked.map(|link| link.send(message.clone())).count())
            };
            let until = std::time::Instant::now() + within;
            let heard = (0..asked).all(|_| {
                let left = until.saturating_duration_since(std::time::Instant::now());
                answers.recv_timeout(left).is_ok()
            });
            self.state.lock().idle_asks.remove(&ask);
            if !heard {
                return IdleHold::Unanswered;
            }
        }
        if self.has_open_session(sandbox) {
            return IdleHold::InUse;
        }
        IdleHold::Held
    }

    fn state_again(&self, sandbox: SandboxId) {
        let state = self.state.lock();
        if let Some(route) = state.routes.get(&sandbox).cloned() {
            state.send_route(wire::to_net::Message::Route(wire::RouteChange {
                route: Some(route),
            }));
        }
    }
}

/// How the control process answers a resume ask: it sends the reply when the resume came to its
/// end, and returns at once, for the beats come behind the ask.
pub type ResumeAnswer = Arc<dyn Fn(wire::Resume, ResumeReply) + Send + Sync>;

/// The answer to one resume ask, on the connection that asked.
#[derive(Debug)]
pub struct ResumeReply {
    connection: std::sync::Weak<dyn NetLink>,
    ask: u64,
}

impl ResumeReply {
    /// The reply to `ask` on `connection`.
    pub fn new(connection: std::sync::Weak<dyn NetLink>, ask: u64) -> Self {
        ResumeReply { connection, ask }
    }

    /// Answers the ask. A connection that went in the meantime hears nothing.
    pub fn send(self, outcome: wire::resumed::Outcome) {
        if let Some(connection) = self.connection.upgrade() {
            connection.send(to_net(wire::to_net::Message::Resumed(wire::Resumed {
                ask: self.ask,
                outcome: Some(outcome),
            })));
        }
    }
}

/// The bytes that wait for the network process at most: one that stopped reading is let go of, and
/// its next connection states everything.
const MAX_QUEUED_BYTES: usize = 64 << 20;

/// The management connection to the network process.
pub struct NetConnection {
    frames: mpsc::Sender<Vec<u8>>,
    queued: Arc<std::sync::atomic::AtomicUsize>,
    stream: UnixStream,
    ended: Arc<std::sync::atomic::AtomicBool>,
    handed_over: std::sync::atomic::AtomicBool,
    served: std::sync::atomic::AtomicBool,
    refusal: Mutex<Option<String>>,
}

impl std::fmt::Debug for NetConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetConnection").finish_non_exhaustive()
    }
}

impl NetLink for NetConnection {
    fn send(&self, message: wire::ToNet) {
        match encode_frame(&message) {
            Ok(frame) => {
                let len = frame.len();
                let before = self
                    .queued
                    .fetch_add(len, std::sync::atomic::Ordering::Relaxed);
                // The first frame states every route, however many there are.
                if before > 0 && before.saturating_add(len) > MAX_QUEUED_BYTES {
                    if !self.ended() {
                        tracing::warn!(queued = before, "the network process stopped reading");
                    }
                    self.end();
                    return;
                }
                // A connection that ended drops what it is sent: the next states everything.
                let _ = self.frames.send(frame);
            }
            Err(error) => {
                tracing::error!(%error, "a message to the network process does not encode")
            }
        }
    }
}

impl NetConnection {
    /// Whether the connection ended: its peer went, or it refused the connection. The plane
    /// then waits for the next connection, which states everything again.
    pub fn ended(&self) -> bool {
        self.ended.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Ends the connection.
    pub fn end(&self) {
        self.ended.store(true, std::sync::atomic::Ordering::Release);
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }

    /// Whether a beat came on it: its process serves this node.
    pub fn served(&self) -> bool {
        self.served.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Why its process refused it, where it did.
    pub fn refusal(&self) -> Option<String> {
        self.refusal.lock().clone()
    }

    /// Whether its process handed over to a successor, which accepts the next connection. This
    /// one goes on beside that until its process is gone.
    pub fn handed_over(&self) -> bool {
        self.handed_over.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Dials the network process at `socket`, states `plane`'s routes first and links the plane
    /// to the connection; beats go to the plane and resume asks to `resume`. What is stated has the
    /// credential of every guest's SDK daemon, so where `account` names the network process's
    /// user, one that another user serves is told nothing.
    pub fn connect(
        socket: &Path,
        plane: &Arc<NetPlane>,
        resume: ResumeAnswer,
        account: Option<u32>,
    ) -> std::io::Result<Arc<NetConnection>> {
        let stream = UnixStream::connect(socket)?;
        if let Some(account) = account {
            check_server(&stream, account)?;
        }
        let mut writer = stream.try_clone()?;
        let mut reader = stream;
        let (frames, waiting) = mpsc::channel::<Vec<u8>>();
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let queued = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let connection = Arc::new(NetConnection {
            frames,
            queued: Arc::clone(&queued),
            stream: reader.try_clone()?,
            ended: Arc::clone(&ended),
            handed_over: std::sync::atomic::AtomicBool::new(false),
            served: std::sync::atomic::AtomicBool::new(false),
            refusal: Mutex::new(None),
        });
        let number = plane.relink(Arc::clone(&connection) as Arc<dyn NetLink>);
        let writer_ended = Arc::clone(&ended);
        std::thread::Builder::new()
            .name("net-writer".to_owned())
            .spawn(move || {
                while let Ok(frame) = waiting.recv() {
                    if writer.write_all(&frame).is_err() {
                        break;
                    }
                    queued.fetch_sub(frame.len(), std::sync::atomic::Ordering::Relaxed);
                }
                writer_ended.store(true, std::sync::atomic::Ordering::Release);
                let _ = writer.shutdown(std::net::Shutdown::Both);
            })?;
        let weak_plane = Arc::downgrade(plane);
        let answers = Arc::downgrade(&connection);
        std::thread::Builder::new()
            .name("net-reader".to_owned())
            .spawn(move || {
                let _ended = EndOnDrop {
                    ended,
                    plane: weak_plane.clone(),
                    number,
                };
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
                    match message.message {
                        Some(wire::from_net::Message::Beat(beat)) => {
                            if let Some(connection) = answers.upgrade() {
                                let served = &connection.served;
                                served.store(true, std::sync::atomic::Ordering::Release);
                            }
                            if let Some(plane) = weak_plane.upgrade() {
                                plane.beat(number, &beat);
                            }
                        }
                        Some(wire::from_net::Message::Resume(ask)) => {
                            let reply = ResumeReply::new(answers.clone(), ask.ask);
                            resume(ask, reply);
                        }
                        Some(wire::from_net::Message::Retired(retired)) => {
                            if let (Some(plane), Some(key)) = (weak_plane.upgrade(), retired.key) {
                                plane.retired(&key);
                            }
                        }
                        Some(wire::from_net::Message::SdkClosed(closed)) => {
                            if let Some(plane) = weak_plane.upgrade() {
                                plane.sdk_closed(number, &closed);
                            }
                        }
                        Some(wire::from_net::Message::Idle(answer)) => {
                            if let Some(plane) = weak_plane.upgrade() {
                                plane.idle(number, &answer);
                            }
                        }
                        Some(wire::from_net::Message::HandedOver(_)) => {
                            if let (Some(plane), Some(connection)) =
                                (weak_plane.upgrade(), answers.upgrade())
                            {
                                plane.handed_over(number);
                                connection
                                    .handed_over
                                    .store(true, std::sync::atomic::Ordering::Release);
                            }
                        }
                        Some(wire::from_net::Message::Refused(refused)) => {
                            if let Some(connection) = answers.upgrade() {
                                *connection.refusal.lock() = Some(refused.reason);
                            }
                            return;
                        }
                        _ => {}
                    }
                }
            })?;
        Ok(connection)
    }
}

/// Refuses a peer that is neither the user `account` nor root, who may read what is told anyway.
#[cfg(target_os = "linux")]
fn check_server(stream: &UnixStream, account: u32) -> std::io::Result<()> {
    let peer = agentrun_net::channel::frames::peer_uid(stream).map_err(std::io::Error::other)?;
    if peer == account || peer == 0 {
        return Ok(());
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!("the user {peer} serves the network channel, and not {account}"),
    ))
}

/// This system does not say who serves a socket.
#[cfg(not(target_os = "linux"))]
fn check_server(_stream: &UnixStream, _account: u32) -> std::io::Result<()> {
    Ok(())
}

/// Marks a connection ended when its reader goes, whatever way it goes.
struct EndOnDrop {
    ended: Arc<std::sync::atomic::AtomicBool>,
    plane: std::sync::Weak<NetPlane>,
    number: u64,
}

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.ended.store(true, std::sync::atomic::Ordering::Release);
        if let Some(plane) = self.plane.upgrade() {
            plane.ended(self.number);
        }
    }
}

#[cfg(test)]
#[path = "net.test.rs"]
mod tests;

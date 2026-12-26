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

use agentrun_error::BoxError;
use agentrun_identity::SandboxId;
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, FRAME_HEADER_BYTES, encode_frame, frame_length};
use agentrun_node_store::{NodeState, RowChange, RowObserver, SandboxEntry};
use agentrun_vmm_driver::jail::run_dir::RunDir;
use ahash::{AHashMap, AHashSet};
use parking_lot::{Condvar, Mutex};
use prost::Message;

use crate::subsystems::{
    EgressAdmission, NET_BEAT_BOUND, NET_GRACE, NetworkPlane, SessionActivity,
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

/// The desktop devices' names in a VMM's run directory.
pub const FRAMEBUFFER: &str = "framebuffer";
/// The tablet's datagram socket.
pub const TABLET: &str = "tablet.sock";
/// The mouse's datagram socket.
pub const MOUSE: &str = "mouse.sock";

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

/// The route of a row, or none where the row is not routed.
pub fn route_of(system_dir: &Path, entry: &SandboxEntry, held: bool) -> Option<wire::Route> {
    let state = lifecycle(entry.state)?;
    let record = &entry.record;
    let run_dir = record
        .backend_id
        .map(|backend| RunDir::new(system_dir, backend));
    let vsock = run_dir
        .as_ref()
        .map(|dir| dir.vsock_socket().into_os_string().into_encoded_bytes());
    let desktop = run_dir.as_ref().and_then(|dir| {
        let framebuffer = dir.path().join(FRAMEBUFFER);
        framebuffer.exists().then(|| wire::DesktopDevices {
            framebuffer: framebuffer.into_os_string().into_encoded_bytes(),
            tablet: dir
                .path()
                .join(TABLET)
                .into_os_string()
                .into_encoded_bytes(),
            mouse: dir.path().join(MOUSE).into_os_string().into_encoded_bytes(),
        })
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
        data_plane: if held {
            wire::DataPlane::Held
        } else {
            wire::DataPlane::Open
        } as i32,
        auto_resume: Some(record.lifecycle.auto_resume),
        desktop,
    })
}

/// A sandbox's sessions, as the beats report them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sessions {
    Busy,
    IdleSince(i64),
}

#[derive(Debug, Default)]
struct PlaneState {
    routes: BTreeMap<SandboxId, wire::Route>,
    rows: AHashMap<SandboxId, Arc<SandboxEntry>>,
    held: AHashSet<SandboxId>,
    sessions: AHashMap<SandboxId, Sessions>,
    admissions: BTreeMap<AdmissionKey, EgressAdmission>,
    retiring: BTreeSet<AdmissionKey>,
    slots: AHashMap<SandboxId, SlotFacts>,
}

impl PlaneState {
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

/// The network plane over the network channel.
pub struct NetPlane {
    system_dir: PathBuf,
    link: Mutex<Arc<dyn NetLink>>,
    /// Where admissions go where they are not the network process's: the egress workers'
    /// feeds.
    admissions_to: Mutex<Option<Arc<dyn NetLink>>>,
    state: Mutex<PlaneState>,
    /// The highest epoch of each sandbox's SDK route the owner acknowledged drained.
    sdk_drained: Mutex<AHashMap<SandboxId, u64>>,
    sdk_acknowledged: Condvar,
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
    /// The plane of a node whose VMMs' run directories are under `system_dir`, sending on
    /// `link`.
    pub fn new(system_dir: impl Into<PathBuf>, link: Arc<dyn NetLink>) -> Self {
        NetPlane {
            system_dir: system_dir.into(),
            link: Mutex::new(link),
            admissions_to: Mutex::new(None),
            state: Mutex::new(PlaneState::default()),
            sdk_drained: Mutex::new(AHashMap::new()),
            sdk_acknowledged: Condvar::new(),
            served: Mutex::new(None),
        }
    }

    /// Sends on `link` from now on; a new connection states everything first, then each
    /// admission it permits, where admissions are its own.
    pub fn relink(&self, link: Arc<dyn NetLink>) {
        let state = self.state();
        let admits = if self.admissions_to.lock().is_some() {
            Vec::new()
        } else {
            self.state.lock().admits()
        };
        link.send(state);
        for admit in admits {
            link.send(admit);
        }
        *self.link.lock() = link;
    }

    /// Sends every `Admit` and `Retire` on `link` from now on (the egress workers' feeds),
    /// never to the network process; each admission the plane permits is sent there now.
    pub fn route_admissions(&self, link: Arc<dyn NetLink>) {
        let admits = self.state.lock().admits();
        for admit in admits {
            link.send(admit);
        }
        *self.admissions_to.lock() = Some(link);
    }

    /// Adds `entries` to the export table of the admission keyed `(epoch, mark)`, as the plane
    /// restates it from now on; an entry it holds already is kept once. Sends nothing: the
    /// caller added them to the serving worker's table itself.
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
            self.send(wire::to_net::Message::Admit(admit));
        }
    }

    /// Seeds the table with the rows the store holds now (its open), before the observer sees
    /// changes.
    pub fn seed(&self, rows: &[Arc<SandboxEntry>]) {
        let mut state = self.state.lock();
        for row in rows {
            let held = state.held.contains(&row.sandbox_id);
            if let Some(route) = route_of(&self.system_dir, row, held) {
                state.routes.insert(row.sandbox_id, route);
                state.rows.insert(row.sandbox_id, Arc::clone(row));
            }
        }
    }

    /// Everything the node routes now: the first message of a management connection.
    pub fn state(&self) -> wire::ToNet {
        let state = self.state.lock();
        to_net(wire::to_net::Message::State(wire::State {
            routes: state.routes.values().cloned().collect(),
            admissions: state.admissions.keys().copied().map(wire_key).collect(),
            retiring: state.retiring.iter().copied().map(wire_key).collect(),
        }))
    }

    /// The route of a sandbox, as the table holds it.
    pub fn route(&self, sandbox: &SandboxId) -> Option<wire::Route> {
        self.state.lock().routes.get(sandbox).cloned()
    }

    fn send(&self, message: wire::to_net::Message) {
        let admission = matches!(
            message,
            wire::to_net::Message::Admit(_) | wire::to_net::Message::Retire(_)
        );
        let link = match &*self.admissions_to.lock() {
            Some(link) if admission => Arc::clone(link),
            _ => Arc::clone(&*self.link.lock()),
        };
        link.send(to_net(message));
    }

    /// Projects the row again and sends its route where it changed.
    fn reroute(&self, sandbox: SandboxId, entry: Option<Arc<SandboxEntry>>) {
        let message = {
            let mut state = self.state.lock();
            let held = state.held.contains(&sandbox);
            let route = entry
                .as_ref()
                .and_then(|entry| route_of(&self.system_dir, entry, held));
            match (route, entry) {
                (Some(route), Some(entry)) => {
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
                    state.sessions.remove(&sandbox);
                    self.sdk_drained.lock().remove(&sandbox);
                    if state.routes.remove(&sandbox).is_none() {
                        return;
                    }
                    wire::to_net::Message::Unroute(wire::Unroute {
                        sandbox_id: sandbox.to_string(),
                    })
                }
            }
        };
        self.send(message);
    }

    fn set_held(&self, sandbox: SandboxId, held: bool) {
        let entry = {
            let mut state = self.state.lock();
            if held {
                state.held.insert(sandbox);
            } else {
                state.held.remove(&sandbox);
            }
            state.rows.get(&sandbox).cloned()
        };
        if entry.is_some() {
            self.reroute(sandbox, entry);
        }
    }

    /// The owner says a sandbox's SDK route, closed at an epoch, has nothing in flight. Of a
    /// sandbox whose row is gone it says nothing: nobody waits, and nobody would forget it.
    pub fn sdk_closed(&self, closed: &wire::SdkClosed) {
        let Ok(sandbox) = SandboxId::parse(&closed.sandbox_id) else {
            return;
        };
        // The rows' lock is held over the note, as where a row goes with its note.
        let state = self.state.lock();
        if !state.rows.contains_key(&sandbox) {
            return;
        }
        let mut drained = self.sdk_drained.lock();
        let epoch = drained.entry(sandbox).or_insert(closed.epoch);
        *epoch = (*epoch).max(closed.epoch);
        drop(drained);
        self.sdk_acknowledged.notify_all();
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

    /// Takes a beat: the network process serves, and each sandbox's session activity.
    pub fn beat(&self, beat: &wire::Beat) {
        *self.served.lock() = Some(Served {
            at: std::time::Instant::now(),
            beaten: true,
        });
        let mut state = self.state.lock();
        for activity in &beat.activity {
            let Ok(sandbox) = SandboxId::parse(&activity.sandbox_id) else {
                continue;
            };
            let sessions = match activity.idle {
                Some(wire::activity::Idle::Busy(_)) => Sessions::Busy,
                Some(wire::activity::Idle::Since(since)) => {
                    Sessions::IdleSince(since.saturating_mul(1_000))
                }
                None => continue,
            };
            state.sessions.insert(sandbox, sessions);
        }
    }
}

impl RowObserver for NetPlane {
    fn committed(&self, change: &RowChange) {
        self.reroute(change.sandbox_id, change.after.clone());
    }
}

impl NetworkPlane for NetPlane {
    fn hand_over(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.set_held(sandbox, false);
        Ok(())
    }

    fn close_egress(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.set_held(sandbox, true);
        Ok(())
    }

    fn open_egress(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.set_held(sandbox, false);
        Ok(())
    }

    fn release(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        let mut state = self.state.lock();
        state.held.remove(&sandbox);
        state.sessions.remove(&sandbox);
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
        self.send(wire::to_net::Message::Admit(message));
        Ok(())
    }

    fn retire(&self, _sandbox: SandboxId, epoch: u64, mark: u32) -> Result<(), BoxError> {
        {
            let mut state = self.state.lock();
            state.admissions.remove(&(epoch, mark));
            state.retiring.insert((epoch, mark));
        }
        self.send(wire::to_net::Message::Retire(wire::Retire {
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
        self.state.lock().sessions.get(&sandbox) == Some(&Sessions::Busy)
    }

    fn last_session_close_ms(&self, sandbox: SandboxId) -> Option<i64> {
        match self.state.lock().sessions.get(&sandbox) {
            Some(Sessions::IdleSince(ms)) => Some(*ms),
            _ => None,
        }
    }

    fn sdk_drained(&self, sandbox: SandboxId, epoch: u64, deadline: std::time::Instant) -> bool {
        let mut drained = self.sdk_drained.lock();
        loop {
            if drained
                .get(&sandbox)
                .is_some_and(|acknowledged| *acknowledged >= epoch)
            {
                return true;
            }
            if self
                .sdk_acknowledged
                .wait_until(&mut drained, deadline)
                .timed_out()
            {
                return drained
                    .get(&sandbox)
                    .is_some_and(|acknowledged| *acknowledged >= epoch);
            }
        }
    }
}

/// What the control process answers a resume ask with.
pub type ResumeAnswer = Box<dyn Fn(&wire::Resume) -> wire::resumed::Outcome + Send + Sync>;

/// The management connection to the network process.
pub struct NetConnection {
    frames: mpsc::Sender<Vec<u8>>,
    ended: Arc<std::sync::atomic::AtomicBool>,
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

    /// Dials the network process at `socket`, states `plane`'s routes first and links the plane
    /// to the connection; beats go to the plane and resume asks to `resume`, each answered from
    /// a thread of its own so a resume never holds the beats behind it.
    pub fn connect(
        socket: &Path,
        plane: &Arc<NetPlane>,
        resume: ResumeAnswer,
    ) -> std::io::Result<Arc<NetConnection>> {
        let stream = UnixStream::connect(socket)?;
        let mut writer = stream.try_clone()?;
        let mut reader = stream;
        let (frames, queued) = mpsc::channel::<Vec<u8>>();
        let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let connection = Arc::new(NetConnection {
            frames,
            ended: Arc::clone(&ended),
        });
        plane.relink(Arc::clone(&connection) as Arc<dyn NetLink>);
        let writer_ended = Arc::clone(&ended);
        std::thread::Builder::new()
            .name("net-writer".to_owned())
            .spawn(move || {
                while let Ok(frame) = queued.recv() {
                    if writer.write_all(&frame).is_err() {
                        break;
                    }
                }
                writer_ended.store(true, std::sync::atomic::Ordering::Release);
                let _ = writer.shutdown(std::net::Shutdown::Both);
            })?;
        let weak_plane = Arc::downgrade(plane);
        let answers = Arc::downgrade(&connection);
        let resume: Arc<dyn Fn(&wire::Resume) -> wire::resumed::Outcome + Send + Sync> =
            Arc::from(resume);
        std::thread::Builder::new()
            .name("net-reader".to_owned())
            .spawn(move || {
                let _ended = EndOnDrop(ended);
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
                            if let Some(plane) = weak_plane.upgrade() {
                                plane.beat(&beat);
                            }
                        }
                        Some(wire::from_net::Message::Resume(ask)) => {
                            let resume = Arc::clone(&resume);
                            let answers = answers.clone();
                            let spawned = std::thread::Builder::new()
                                .name("net-resume".to_owned())
                                .spawn(move || {
                                    let outcome = resume(&ask);
                                    if let Some(connection) = answers.upgrade() {
                                        connection.send(to_net(wire::to_net::Message::Resumed(
                                            wire::Resumed {
                                                ask: ask.ask,
                                                outcome: Some(outcome),
                                            },
                                        )));
                                    }
                                });
                            if let Err(error) = spawned {
                                tracing::warn!(%error, "a resume ask was not answered");
                            }
                        }
                        Some(wire::from_net::Message::Retired(retired)) => {
                            if let (Some(plane), Some(key)) = (weak_plane.upgrade(), retired.key) {
                                plane.retired(&key);
                            }
                        }
                        Some(wire::from_net::Message::SdkClosed(closed)) => {
                            if let Some(plane) = weak_plane.upgrade() {
                                plane.sdk_closed(&closed);
                            }
                        }
                        Some(wire::from_net::Message::Refused(refused)) => {
                            tracing::warn!(reason = %refused.reason, "the network process refused the connection");
                            return;
                        }
                        _ => {}
                    }
                }
            })?;
        Ok(connection)
    }
}

/// Marks a connection ended when its reader goes, whatever way it goes.
struct EndOnDrop(Arc<std::sync::atomic::AtomicBool>);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
#[path = "net.test.rs"]
mod tests;

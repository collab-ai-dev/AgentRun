//! The planes that arrive at later milestones, each behind the calls the lifecycle makes of it,
//! with a type that does nothing for a node that runs no such plane.

use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, BackendId, OperationId, SandboxId, Tenancy};
use agentrun_mounts::live::GuestLiveMount;
use agentrun_mounts::{CaptureKind, Declaration, LiveFsCapture, Unattended};

/// An admission the network plane serves: one lifetime of one run's permission to use the
/// network, named by its mark within its epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EgressAdmission {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The network epoch the mark was handed out in.
    pub epoch: u64,
    /// The socket mark.
    pub mark: u32,
    /// The run of the sandbox's network record.
    pub generation: u64,
    /// The count of admissions within that run, from 1.
    pub admission: u64,
    /// The effective policy digest, fixed for the admission's life.
    pub policy_digest: String,
    /// The live mounts' forwards: the gateway port the guest dials, the server's loopback port.
    pub forwards: Vec<(u16, u16)>,
    /// The export table the network process serves on the export port of the guest's gateway:
    /// the run's toolkit mounts and exports. None where the run has neither a toolkit mount nor
    /// an export path.
    pub exports: Option<Vec<ExportTableEntry>>,
    /// What the guest's flows are held to where the sandbox has limits of its own.
    pub flows: Option<agentrun_domain::FlowLimits>,
    /// The egress worker group its execution was placed in, as the node recorded it: a restart
    /// finds the group whether its worker answers then or not.
    pub group: Option<agentrun_identity::Uuid>,
}

/// The tree of the export server an entry is listed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportTree {
    /// The toolkit mounts, named by their indexes.
    Mounts,
    /// The exports, named as the export calls named them.
    Exports,
}

/// One entry of an admission's export table.
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ExportTableEntry {
    /// The entry's index: mount `i` takes `i`, an export the count of entries before it.
    pub index: u32,
    /// Its tree.
    pub tree: ExportTree,
    /// Its name in the tree.
    pub name: String,
    /// The image's digest, `sha256:<hex>`.
    pub digest: String,
    /// The image's size in bytes.
    pub size_bytes: u64,
    /// The toolkit's artifact ID.
    pub toolkit: String,
}

/// A live policy update of one run as the network plane carries it out: the admission that
/// stands, the one that replaces it (another mark of the same run, under the new digest), and
/// the kernel evidence's fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyTransfer {
    /// The update's operation, 16 bytes.
    pub operation: [u8; 16],
    /// The run's fence, 32 bytes.
    pub fence: [u8; 32],
    /// The binding revision the update moves to.
    pub revision: u64,
    /// The binding revision that stands, which an abandoned update states again.
    pub previous_revision: u64,
    /// The admission that stands.
    pub previous: EgressAdmission,
    /// The admission that replaces it.
    pub next: EgressAdmission,
    /// When every step must have answered.
    pub deadline: std::time::Instant,
}

/// A step of a live policy update.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PolicyStep {
    /// Write the evidence `staged`.
    Stage,
    /// Have the worker prepare the transfer, and wait for its acknowledgement.
    Prepare,
    /// Transfer the hub gate, then commit the root transaction (evidence `committed`); a lost
    /// or refused answer reads the evidence back.
    Commit,
    /// Have the worker publish the replacement, and wait for its acknowledgement.
    Publish,
    /// Undo an update the kernel did not commit: the next mark cut, the worker told to close the
    /// transfer, the evidence restating the binding that stands.
    Abandon,
    /// Cut both marks (the hub's and the host's gates) and record the evidence `closed`.
    Close,
}

/// The kernel evidence of a run's binding as the network plane reads it back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyEvidence {
    /// The operation that wrote it, 16 bytes.
    pub operation: [u8; 16],
    /// The run's fence.
    pub fence: [u8; 32],
    /// The binding revision.
    pub revision: u64,
    /// The admission mark.
    pub mark: u32,
    /// `s` (staged), `a` (committed) or `c` (closed).
    pub phase: char,
    /// The effective digest.
    pub digest: String,
}

/// What a VM of the native network is given: its NIC, and the guest link its cold boot's line
/// names. Both are the same on every slot and node, so a checkpoint stays valid wherever it is
/// restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeGuest {
    /// The NIC: the guest's MAC, one queue pair (a slot's TAP has one queue).
    pub nic: agentrun_vmm_ir::Nic,
    /// The guest link.
    pub network: agentrun_vmm_driver::GuestNetwork,
}

/// The slot a run holds, as its admission's record names it: a control process that is killed
/// records no stock, and the next one takes the slots of the guests that run on by this.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldSlot {
    /// The slot's name.
    pub name: String,
    /// Its TAP.
    pub tap: String,
    /// Its generation's conntrack zone.
    pub zone: u16,
    /// Its generation's subnet.
    pub subnet: u32,
    /// The digest of the plan it was built by.
    pub plan: String,
}

/// What crossed a guest's network interface, from the guest's side, since `since_ms`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetworkTraffic {
    /// Bytes the guest received.
    pub to_guest_bytes: u64,
    /// Packets the guest received.
    pub to_guest_packets: u64,
    /// Bytes the guest sent.
    pub from_guest_bytes: u64,
    /// Packets the guest sent.
    pub from_guest_packets: u64,
    /// Since when they are counted, Unix milliseconds.
    pub since_ms: i64,
}

/// The native network as the lifecycle drives it: a slot's egress closes before a capture or a
/// kill and opens again where the guest runs on; the network is handed to a started VM and
/// released once its run ended, and what it lent a VMM goes back only after that VMM exited.
pub trait NetworkPlane: Send + Sync {
    /// Hands the network to a started VM.
    fn hand_over(&self, sandbox: SandboxId) -> Result<(), BoxError>;
    /// Closes the sandbox's egress.
    fn close_egress(&self, sandbox: SandboxId) -> Result<(), BoxError>;
    /// Opens the sandbox's egress again: a capture failed with the guest running.
    fn open_egress(&self, sandbox: SandboxId) -> Result<(), BoxError>;
    /// Lets no new session to the guest until as many calls of [`NetworkPlane::let_sessions`]
    /// came: the guest is without a filesystem of its own for a while. Its egress stays open.
    fn hold_sessions(&self, _sandbox: SandboxId) {}
    /// Takes one [`NetworkPlane::hold_sessions`] back.
    fn let_sessions(&self, _sandbox: SandboxId) {}
    /// Releases the sandbox's network after its run ended. A VMM that took its network may
    /// still be exiting: what it was lent goes back only after [`NetworkPlane::vmm_exited`].
    fn release(&self, sandbox: SandboxId) -> Result<(), BoxError>;

    /// The VM of `sandbox`'s run is about to be held stopped for a handoff: the run keeps its
    /// network though its row pauses, until [`NetworkPlane::held_runs_on`] or
    /// [`NetworkPlane::held_ended`]. Told before the row pauses.
    fn hold_run(&self, _sandbox: SandboxId) {}

    /// The handoff did not commit and the held VM runs again, its row running: the run's row says
    /// again what becomes of its network.
    fn held_runs_on(&self, _sandbox: SandboxId) {}

    /// The held VM ended: what [`NetworkPlane::hold_run`] kept is released, and nothing a later
    /// run of the sandbox was lent.
    fn held_ended(&self, _sandbox: SandboxId) {}

    /// The VMM `backend` of run `generation` of `sandbox` was launched (or adopted at a
    /// restart): it holds what the run was lent until its exit is told.
    fn vmm_launched(&self, _sandbox: SandboxId, _generation: u64, _backend: BackendId) {}

    /// The slot run `generation` of `sandbox` holds; none where it holds none, or where the
    /// plane lends no slot.
    fn held_slot(&self, _sandbox: SandboxId, _generation: u64) -> Option<HeldSlot> {
        None
    }

    /// Whether a VMM of run `generation` of `sandbox` that a restart adopted runs on a network
    /// the plane does not hold: its slot was lost with the earlier process, so what its guest
    /// sends reaches nothing.
    fn lost_slot(&self, _sandbox: SandboxId, _generation: u64) -> bool {
        false
    }

    /// The VMM `backend` of run `generation` of `sandbox` exited.
    fn vmm_exited(&self, _sandbox: SandboxId, _generation: u64, _backend: BackendId) {}

    /// Copies of the TAP queues a VMM adopted at a restart holds, taken back from it for run
    /// `generation` of `sandbox`: the run's network holds its queue again, which the stopped
    /// process's exit closed. A plane with no queue to hold drops them.
    fn take_back_queues(
        &self,
        _sandbox: SandboxId,
        _generation: u64,
        _queues: Vec<std::os::fd::OwnedFd>,
    ) {
    }

    /// Binds run `generation` of `sandbox` to the policy `policy_digest` names, with no
    /// admission: stock whose egress is withheld. The binding permits nothing, since no gate
    /// opens for it; an admission of the run under the same digest finds it bound. An error is
    /// the kernel's refusal, or a digest nothing resolves: the slot stays denied.
    fn bind(
        &self,
        _sandbox: SandboxId,
        _generation: u64,
        _policy_digest: &str,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Queues an admission the node recorded open, and does not wait until it is served. Its
    /// queueing never fails: an error is the kernel's refusal of the admission's binding or
    /// gates, and the admission does not stand.
    fn admit(&self, _admission: &EgressAdmission) -> Result<(), BoxError> {
        Ok(())
    }

    /// Waits until the network process serves `admission`, its listeners bound: what the guest
    /// is asked to mount through them finds them there. An error says why it is not served, or
    /// that no answer came by `deadline`. A plane that hears of no worker answers at once.
    fn await_served(
        &self,
        _admission: &EgressAdmission,
        _deadline: std::time::Instant,
    ) -> std::result::Result<(), String> {
        Ok(())
    }

    /// Retires the admission of `sandbox` named by `mark` in `epoch`: its gates close and the
    /// network process is told to stop serving it. An error is the kernel's refusal of the cut:
    /// the admission stays closing.
    fn retire(&self, _sandbox: SandboxId, _epoch: u64, _mark: u32) -> Result<(), BoxError> {
        Ok(())
    }

    /// Places the admission's execution in a ready egress worker group before anything records
    /// it open, in memory alone, and answers the group; none on a plane that has no workers.
    /// The refusal says why no place is left: the start is refused as retryable, and nothing
    /// was opened.
    fn assign(
        &self,
        _admission: &EgressAdmission,
    ) -> Result<Option<agentrun_identity::Uuid>, String> {
        Ok(None)
    }

    /// Gives back the place [`NetworkPlane::assign`] took for an admission that was not
    /// recorded, and so never opens.
    fn unassign(&self, _admission: &EgressAdmission) {}

    /// Whether this plane carries a live policy update: a node whose admissions no egress
    /// worker serves refuses one before any side effect.
    fn transfers_policy(&self) -> bool {
        false
    }

    /// Runs one step of a live policy update of `sandbox`; the refusal says why it did not
    /// apply.
    fn policy_step(
        &self,
        _sandbox: SandboxId,
        _transfer: &PolicyTransfer,
        _step: PolicyStep,
    ) -> Result<(), BoxError> {
        Err(BoxError::new(crate::error::EngineError::Unsupported {
            what: "a live policy update on a node whose egress no worker serves".to_owned(),
            location: snafu::location!(),
        }))
    }

    /// The kernel evidence of the binding of `sandbox`'s slot generation, where any stands.
    fn policy_evidence(&self, _sandbox: SandboxId) -> Result<Option<PolicyEvidence>, BoxError> {
        Ok(None)
    }

    /// The address a guest reaches the node's servers at (live mounts, the export server): its
    /// gateway. None on a node with no native network.
    fn gateway(&self) -> Option<std::net::IpAddr> {
        None
    }

    /// The NIC and guest link of a VM that binds a network. None on a node with no native
    /// network: its VMs take no NIC.
    fn native_guest(&self) -> Option<NativeGuest> {
        None
    }

    /// The admissions of `epoch` retired and not yet said by the network process to be gone.
    fn retiring_admissions(&self, _epoch: u64) -> usize {
        0
    }

    /// The proof that nothing of the epoch of the node's mark `range` holds a socket: its TCP
    /// connections cut, then what is left listed. A plane with no sockets of its own proves it
    /// at once.
    fn prove_epoch_retired(
        &self,
        _range: agentrun_net::MarkRange,
    ) -> Result<agentrun_net::EpochProof, BoxError> {
        Ok(agentrun_net::EpochProof::default())
    }

    /// Adds `entries` to the export table of the served admission `admission`, its images
    /// handed to the network process first, and waits for the network process to answer until
    /// `deadline`; the refusal says why they were not added.
    fn add_exports(
        &self,
        _admission: &EgressAdmission,
        _entries: &[ExportTableEntry],
        _deadline: std::time::Instant,
    ) -> Result<(), String> {
        Err("no egress worker serves an export table on this node".to_owned())
    }

    /// What crossed the network interface of the guest of `admission` since the plane counts it;
    /// none where no egress worker counts it or none answers by `deadline`.
    fn usage(
        &self,
        _admission: &EgressAdmission,
        _deadline: std::time::Instant,
    ) -> Option<NetworkTraffic> {
        None
    }

    /// What the plane holds of the node's native network, from memory and with no call to the
    /// kernel; none where the node has none.
    fn network_state(&self) -> Option<crate::subsystems::NetworkState> {
        None
    }

    /// The slots that runs hold: of the `most` sandboxes that come after `after` in their order.
    fn held_slots(
        &self,
        _after: Option<SandboxId>,
        _most: usize,
    ) -> Vec<crate::subsystems::HeldSlotState> {
        Vec::new()
    }

    /// A start of a VM that somebody waits for began: what builds and destroys slots makes way
    /// for it. Every one has its [`NetworkPlane::start_ended`], however it ends.
    fn start_began(&self) {}

    /// A start told of by [`NetworkPlane::start_began`] ended.
    fn start_ended(&self) {}

    /// Run `generation` of `sandbox` takes, as its slot, the slot `token` a pooled VMM process
    /// the start claimed was born holding; the start's lend then finds it. Refused (false) where
    /// the run holds a slot already or the plane keeps no such slot: the start sends the process
    /// back. A plane with no native network keeps none.
    fn take_pooled(&self, _sandbox: SandboxId, _generation: u64, _token: u64) -> bool {
        false
    }

    /// Lends a VM about to start for run `generation` of `sandbox` the network its NIC takes:
    /// the slot's TAP queue (a copy for each of its `queues`) and the hub, waiting for a slot
    /// no longer than `until`. None on a node with no native network.
    fn lend(
        &self,
        _sandbox: SandboxId,
        _generation: u64,
        _queues: usize,
        _until: std::time::Instant,
    ) -> Result<Option<LentNetwork>, BoxError> {
        Ok(None)
    }
}

/// What a VM's start is lent of the native network: copies of its slot's TAP queue and the
/// hub's namespace, held by the control process until the VMM took its own copies.
#[derive(Debug)]
pub struct LentNetwork {
    /// One TAP queue copy for each queue pair of the VM's NIC.
    pub queues: Vec<agentrun_vmm_driver::EndpointOwner>,
    /// The hub's namespace.
    pub namespace: agentrun_vmm_driver::EndpointOwner,
}

impl LentNetwork {
    /// The attachment a start request carries, each endpoint observed again under this
    /// process's `epoch`.
    pub fn attachment(
        &self,
        epoch: agentrun_identity::ProcessEpoch,
    ) -> agentrun_vmm_driver::Result<agentrun_vmm_driver::NetworkAttachment<'_>> {
        let queues = self
            .queues
            .iter()
            .map(|queue| queue.lend(epoch))
            .collect::<agentrun_vmm_driver::Result<Vec<_>>>()?;
        Ok(agentrun_vmm_driver::NetworkAttachment::JailTaps {
            queues,
            namespace: self.namespace.lend(epoch)?,
        })
    }
}

/// A node with no native network.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoNetwork;

impl NetworkPlane for NoNetwork {
    fn hand_over(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn close_egress(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn open_egress(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    fn release(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }
}

/// The capture policy of the live mounts of a start that names none, and of a sandbox whose mounts
/// were read back from the ledger.
pub(crate) const DEFAULT_LIVE_FS: LiveFsCapture = LiveFsCapture::DetachOnPause;

/// The live mounts a start or a take binds: the request's declarations and the capture policy of
/// its live filesystems.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LiveMounts {
    /// The request's live mounts, bound to the version's slots.
    pub mounts: Vec<Declaration>,
    /// The `live_fs` capture policy; none takes the plane's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<LiveFsCapture>,
    /// How long the workload's hold before each pause may take (`live_fs.hold_budget_ms`); none
    /// takes the node's budget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold_budget_ms: Option<u32>,
}

impl LiveMounts {
    /// The capture policy: the one named, else the plane's default.
    pub fn capture(&self) -> LiveFsCapture {
        self.live_fs.unwrap_or(DEFAULT_LIVE_FS)
    }

    /// Whether the start binds no live mount.
    pub fn is_empty(&self) -> bool {
        self.mounts.is_empty()
    }
}

/// What a start's live mounts give it once set up: the forwards its network admission opens
/// (the guest's gateway port to the mount's server on the node's loopback) and what the guest
/// mounts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MountedLive {
    /// Each forward: the gateway port the guest dials, the server's loopback port.
    pub forwards: Vec<(u16, u16)>,
    /// What the guest mounts.
    pub guest: Vec<GuestLiveMount>,
    /// The scratch disks' drives, in name order, after the template's data disks: each names
    /// its shape's shared base, over which the start's assembly lays the sandbox's delta.
    pub data_disks: Vec<agentrun_vmm_ir::DataDisk>,
    /// The scratch disks as the guest mounts them, each at its drive's position among
    /// `data_disks`.
    pub scratch: Vec<agentrun_mounts::GuestScratch>,
    /// The guest's mount of each scratch disk, once the VM's drives are laid out.
    pub blocks: Vec<agentrun_guest_wire::operations::MountBlockRequest>,
    /// The live filesystems' virtio-fs devices, which join a boot's specification.
    pub filesystems: Vec<agentrun_vmm_ir::FsAttachment>,
    /// The live filesystems as the readiness barrier mounts them.
    pub guest_filesystems: Vec<agentrun_mounts::plane::GuestFilesystem>,
}

/// What a capture has the guest unmount before it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureUnmounts {
    /// The live mounts the guest unmounts strictly; the capture's release stops their servers.
    pub live: Vec<String>,
    /// The scratch disks the guest unmounts strictly, in name order: the capture drops them.
    pub scratch: Vec<agentrun_mounts::GuestScratch>,
}

impl CaptureUnmounts {
    /// Whether the guest unmounts nothing.
    pub fn is_empty(&self) -> bool {
        self.live.is_empty() && self.scratch.is_empty()
    }
}

/// Why a start's or a take's live mounts were refused.
#[derive(Debug)]
pub enum MountRefusal {
    /// A provider has no room for them now: a take gives its stock back.
    NoRoom {
        /// The provider.
        provider: String,
        /// Why.
        reason: String,
    },
    /// The node can never serve them: another node may.
    Infeasible {
        /// The provider that this node does not serve for anyone; none where the request alone
        /// asks for what the node has not.
        provider: Option<String>,
        /// What was refused.
        reason: String,
    },
    /// The sandbox's lifecycle asks a capture its mounts' policy never allows: no node takes it.
    NotCapturable {
        /// The reason, and what it names.
        reason: String,
    },
    /// The declaration is not one a node could serve.
    Invalid {
        /// What was refused.
        reason: String,
    },
    /// The plane failed.
    Failed(BoxError),
}

impl std::fmt::Display for MountRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MountRefusal::NoRoom { provider, reason } => {
                write!(f, "provider {provider} has no room: {reason}")
            }
            MountRefusal::Infeasible { reason, .. }
            | MountRefusal::NotCapturable { reason }
            | MountRefusal::Invalid { reason } => {
                write!(f, "{reason}")
            }
            MountRefusal::Failed(error) => write!(f, "the mount plane failed: {error}"),
        }
    }
}

/// What a capture leaves out of a guest's mounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// A pause: the live mounts under `detach_on_pause`, and the scratch disks where it drops
    /// them.
    Pause {
        /// Whether the checkpoint drops the scratch disks.
        drops_scratch: bool,
    },
    /// A snapshot, which another sandbox may start from: every live mount, whose server is this
    /// sandbox's, and every scratch disk.
    Source,
}

/// The mount plane as the lifecycle drives it: whether a sandbox can be captured, what
/// its guest unmounts for that, and the servers of its live mounts.
pub trait MountPlane: Send + Sync {
    /// Refuses a capture of `sandbox` that its mounts' policy forbids, with the reason.
    fn capturable(&self, sandbox: SandboxId, capture: CaptureKind) -> Result<(), String>;

    /// Refuses a lifecycle of `sandbox` that asks a capture its mounts' policy forbids.
    fn check_unattended(&self, sandbox: SandboxId, unattended: Unattended) -> Result<(), String> {
        unattended
            .kinds()
            .try_for_each(|capture| self.capturable(sandbox, capture))
    }
    /// Releases the sandbox's mount sessions after its run ended.
    fn release(&self, sandbox: SandboxId) -> Result<(), BoxError>;

    /// Builds the base of a scratch disk of `shape` where none stands, so that the first start
    /// that mounts one does not wait for it.
    fn prepare_scratch_base(&self, _shape: agentrun_mounts::ScratchShape) -> Result<(), BoxError> {
        Ok(())
    }

    /// Removes each scratch base that no mount session holds, that was not handed out lately and
    /// whose file name `is_named` does not know; answers how many went and their bytes on disk.
    fn evict_scratch_bases(
        &self,
        _is_named: &dyn Fn(&str) -> bool,
    ) -> Result<(usize, u64), BoxError> {
        Ok((0, 0))
    }

    /// Releases the live mounts' servers of a sandbox whose pause capture stopped its VM: each
    /// server uploads what it holds and stops. The sandbox keeps its count, so a resume here
    /// still finds room.
    fn release_servers(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    /// Has the servers of the live mounts that `sandbox` may write send their stores everything
    /// they hold, by `deadline`, and serve on; answers the changes the stores still lack.
    fn flush_servers(
        &self,
        _sandbox: SandboxId,
        _deadline: std::time::Instant,
    ) -> Result<u64, BoxError> {
        Ok(0)
    }

    /// The changes of a paused `sandbox` that the stores of its live mounts still lack at
    /// `deadline`: its servers were released, and one that could not send everything is tried
    /// again.
    fn stores_lack(
        &self,
        _sandbox: SandboxId,
        _deadline: std::time::Instant,
    ) -> Result<u64, BoxError> {
        Ok(0)
    }

    /// Starts again the node's daemon of each filesystem of the sandbox whose daemon ended
    /// (one serves a single connection), before a run adds its devices again.
    fn rebind_filesystems(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }

    /// Takes a place at the server of each of `providers`, one for each live mount of a sandbox
    /// that is to move here: every place or none. The admission of its restore takes them over.
    fn await_live(
        &self,
        _sandbox: SandboxId,
        providers: &[agentrun_domain::ProviderName],
    ) -> Result<(), MountRefusal> {
        if providers.is_empty() {
            Ok(())
        } else {
            Err(MountRefusal::Infeasible {
                provider: None,
                reason: "this node runs no mount plane".to_owned(),
            })
        }
    }

    /// Gives back the places of a sandbox that did not move here. One that did keeps its own.
    fn end_awaited(&self, _sandbox: SandboxId) {}

    /// Admits a start's or a take's mounts before anything is written, as what `start` may
    /// carry: each provider is registered and has room, which the sandbox holds until its
    /// release, and its policy allows the captures its lifecycle asks (`unattended`).
    fn admit_live(
        &self,
        _sandbox: SandboxId,
        _start: agentrun_mounts::StartKind,
        mounts: &LiveMounts,
        _unattended: Unattended,
    ) -> Result<(), MountRefusal> {
        if mounts.is_empty() {
            Ok(())
        } else {
            Err(MountRefusal::Infeasible {
                provider: None,
                reason: "this node runs no mount plane".to_owned(),
            })
        }
    }

    /// Sets up the admitted live mounts under `operation`: their rows, their servers, armed for
    /// the run at `generation` of `tenancy`.
    fn set_up_live(
        &self,
        _sandbox: SandboxId,
        _operation: OperationId,
        _tenancy: agentrun_identity::Tenancy,
        _generation: agentrun_identity::ExecutionGeneration,
    ) -> Result<MountedLive, BoxError> {
        Ok(MountedLive::default())
    }

    /// What a capture has the guest unmount before it, while the network still reaches the
    /// live mounts' servers.
    fn capture_unmounts(&self, _sandbox: SandboxId, _cut: Cut) -> CaptureUnmounts {
        CaptureUnmounts::default()
    }

    /// The guest paths of the live mounts that a capture of `sandbox` keeps mounted and that its
    /// guest may write, in name order: what the guest stored there is written back before the
    /// capture, for another server answers after the restore. None on a backend whose guests
    /// mount nothing.
    fn kept_writable(&self, _sandbox: SandboxId) -> Vec<String> {
        Vec::new()
    }

    /// Holds the guest's mounts of the scratch disks a capture's unmount parked, for the guest
    /// to mount again where it runs on from the capture.
    fn hold_remounts(
        &self,
        _sandbox: SandboxId,
        _blocks: Vec<agentrun_guest_wire::operations::MountBlockRequest>,
    ) {
    }

    /// The live filesystems a checkpoint of `sandbox` detaches around its capture and attaches
    /// again after it: each device and where the guest mounts it, in name order. None on a
    /// backend whose guests mount nothing.
    fn checkpoint_filesystems(
        &self,
        _sandbox: SandboxId,
    ) -> Vec<agentrun_mounts::checkpoint::LiveFilesystem> {
        Vec::new()
    }

    /// Holds the live filesystems a capture detached, for the run that goes on from it to
    /// attach again.
    fn hold_detached(
        &self,
        _sandbox: SandboxId,
        _filesystems: Vec<agentrun_mounts::checkpoint::LiveFilesystem>,
    ) {
    }

    /// Takes what [`MountPlane::hold_detached`] held.
    fn take_detached(
        &self,
        _sandbox: SandboxId,
    ) -> Vec<agentrun_mounts::checkpoint::LiveFilesystem> {
        Vec::new()
    }

    /// Takes what [`MountPlane::hold_remounts`] held.
    fn take_remounts(
        &self,
        _sandbox: SandboxId,
    ) -> Vec<agentrun_guest_wire::operations::MountBlockRequest> {
        Vec::new()
    }

    /// The guest mounted its live mounts: they are active.
    /// Restores what a restarted process knows of `sandbox`'s mounts from its row: the live
    /// mounts its start admitted and their capture policy, so a paused sandbox whose servers
    /// were released resumes with them and a capture follows its policy, and the scratch disks
    /// a restore's checkpoint carried, so a capture drops them.
    fn restore(&self, _sandbox: SandboxId, _mounts: &LiveMounts) {}

    /// Whether the plane knows what a previous process left of its mounts, so that a run it held
    /// can take them up again.
    fn reconciled(&self) -> bool {
        true
    }

    /// The sandboxes whose mounts the plane holds (what the ledger read back included).
    fn holders(&self) -> Vec<SandboxId> {
        Vec::new()
    }

    fn activate(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }
}

/// A node with no mount plane: no sandbox declares a mount.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoMounts;

impl MountPlane for NoMounts {
    fn capturable(&self, _sandbox: SandboxId, _capture: CaptureKind) -> Result<(), String> {
        Ok(())
    }

    fn release(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }
}

/// What became of the wish to pause a sandbox because nobody uses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleHold {
    /// No session is open, and a new one waits until the sandbox's route changes.
    Held,
    /// A session is open.
    InUse,
    /// Nobody said so in time.
    Unanswered,
}

/// The data-plane sessions of a sandbox, as the network process reports them: idle pause reads
/// them.
pub trait SessionActivity: Send + Sync {
    /// Whether a data-plane session of the sandbox is open.
    fn has_open_session(&self, sandbox: SandboxId) -> bool;
    /// When the sandbox's last data-plane session closed, in Unix milliseconds.
    fn last_session_close_ms(&self, sandbox: SandboxId) -> Option<i64>;

    /// Whether the owner acknowledged that the sandbox's SDK route, closed at `epoch`, has
    /// nothing in flight. A plane with no data plane has nothing in flight.
    fn sdk_drained(&self, _sandbox: SandboxId, _epoch: u64) -> bool {
        true
    }

    /// Tells `hook` of each such acknowledgement from now on. A plane whose answer never changes
    /// tells it nothing.
    fn on_sdk_drained(&self, _hook: super::DrainedHook) {}

    /// States the sandbox's route to its owner again: the owner acknowledges a closed one anew,
    /// and lets the sessions go on that it holds.
    fn state_again(&self, _sandbox: SandboxId) {}

    /// Whether who opens the sessions can be asked now ([`SessionActivity::hold_if_idle`]).
    fn answers(&self) -> bool {
        true
    }

    /// Asks who opens the sessions, for `within` at most, whether the sandbox has none now, and
    /// where it has none to let no new one to it: each waits until the sandbox's route changes or
    /// is stated again. What was heard of it counts from then on.
    fn hold_if_idle(&self, sandbox: SandboxId, _within: std::time::Duration) -> IdleHold {
        if self.has_open_session(sandbox) {
            return IdleHold::InUse;
        }
        IdleHold::Held
    }

    /// Whether the network process serves now, by its beats. Never on a node that runs none.
    fn up(&self) -> bool {
        false
    }

    /// Whether the network process has not served for [`NET_GRACE`]: the node then reports its
    /// traffic as degraded. Never on a node that runs no network process.
    fn unserved(&self) -> bool {
        false
    }
}

/// How long the network process may not serve before the node's traffic is degraded: a restart
/// or a hot upgrade never outlasts it.
pub const NET_GRACE: std::time::Duration = std::time::Duration::from_secs(30);

/// How long after its last beat the network process still counts as up: a beat comes each
/// second, so a late or lost one, or a hot upgrade's new connection, does not take it down.
pub const NET_BEAT_BOUND: std::time::Duration = std::time::Duration::from_secs(3);

/// A node with no data plane: no session is ever open.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoSessions;

impl SessionActivity for NoSessions {
    fn has_open_session(&self, _sandbox: SandboxId) -> bool {
        false
    }

    fn last_session_close_ms(&self, _sandbox: SandboxId) -> Option<i64> {
        None
    }
}

/// Publication and archives as the lifecycle drives them: a kill and a resume stop a sandbox's
/// publication in flight; a publication's steps run through the remote process.
pub trait Publication: Send + Sync {
    /// Stops the sandbox's publication or archive in flight, if one runs.
    fn stop(&self, sandbox: SandboxId) -> Result<(), BoxError>;

    /// Carries out one step of the publication of `artifact` (a checkpoint of `sandbox`) under
    /// the job's `fence`; answers the step's outcome record.
    fn publish(
        &self,
        _sandbox: SandboxId,
        _artifact: ArtifactId,
        _fence: u64,
        _step: &serde_json::Value,
    ) -> Result<serde_json::Value, BoxError> {
        Err(BoxError::new(crate::error::EngineError::Unsupported {
            what: "a publication on a node that publishes nothing".to_owned(),
            location: snafu::location!(),
        }))
    }

    /// The node recorded the outcome of the job's last step: the publisher forgets it.
    fn acknowledge(&self, _artifact: ArtifactId, _fence: u64) -> Result<(), BoxError> {
        Ok(())
    }

    /// Stops whatever step of the job of `artifact` runs under `fence` or below: the job was
    /// cancelled.
    fn cancel(&self, _artifact: ArtifactId, _fence: u64) -> Result<(), BoxError> {
        Ok(())
    }

    /// Gives up the uploads a job that ended left open: each object key and its upload.
    fn abort_uploads(
        &self,
        _uploads: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), BoxError> {
        Ok(())
    }

    /// Whether the publisher carries a running handoff's rounds: it encodes each round as one
    /// more generation of the memory chain named for the handoff's checkpoint, and the stop's
    /// capture over that chain. Where it does not, a handoff takes no round and its stop
    /// captures every page.
    fn encodes_rounds(&self) -> bool {
        false
    }

    /// Whether the publisher's store holds the memory chain `chain` whole (its document and
    /// every object it names), with room for a round and the stop over it. A guest whose memory
    /// stands on another checkpoint's chain takes rounds only where its chain is held so.
    fn holds_chain(&self, chain: agentrun_identity::ChainIdentity) -> bool {
        let _ = chain;
        false
    }

    /// Encodes one round of a running handoff: its pages as one more generation over the
    /// round before, and the root's chain at its cut, laid out for the node's peers.
    fn encode_round(&self, round: &RoundEncode<'_>) -> Result<EncodedRound, BoxError> {
        let _ = round;
        Err(BoxError::new(crate::error::EngineError::Unsupported {
            what: "a round's encode on a node that encodes no round".to_owned(),
            location: snafu::location!(),
        }))
    }

    /// Encodes the held capture taken after a running handoff's rounds as the last generation
    /// of their chain; answers the chain.
    fn encode_stop(
        &self,
        stop: &StopEncode<'_>,
    ) -> Result<agentrun_identity::ChainIdentity, BoxError> {
        let _ = stop;
        Err(BoxError::new(crate::error::EngineError::Unsupported {
            what: "a stop's encode on a node that encodes no round".to_owned(),
            location: snafu::location!(),
        }))
    }
}

/// The held capture of a running handoff taken after rounds, to encode as the last generation
/// of the rounds' chain.
#[derive(Clone, Copy, Debug)]
pub struct StopEncode<'a> {
    /// The handoff's checkpoint, which the chain is named for.
    pub artifact: ArtifactId,
    /// The capture's directory.
    pub dir: &'a std::path::Path,
    /// The layout of its memory: the diff file, the VMM's state and the regions.
    pub layout: &'a agentrun_vmm_driver::MemoryImageLayout,
    /// The CPU template the checkpoint names.
    pub cpu_template: &'a str,
    /// The chain of the last round.
    pub parent: agentrun_identity::ChainIdentity,
}

/// One round of a running handoff to encode.
#[derive(Clone, Copy, Debug)]
pub struct RoundEncode<'a> {
    /// The sandbox moved.
    pub sandbox: SandboxId,
    /// The handoff's checkpoint, which the chain is named for.
    pub artifact: ArtifactId,
    /// The round's number, from 1.
    pub round: u32,
    /// The directory the driver wrote the round into.
    pub dir: &'a std::path::Path,
    /// The chain of the round before; at the first round, the chain the guest's memory stands
    /// on, or none for a booted guest's.
    pub parent: Option<agentrun_identity::ContentDigest>,
    /// The parent is the chain the guest's memory stands on, another checkpoint's: the first
    /// round of a guest that did not boot.
    pub lineage: bool,
    /// The root's chain at this round's cut, where it was cut, as the stop will send it.
    pub root: Option<&'a agentrun_publication::LocalDisk>,
    /// Raised once nobody waits for the round: its encode is not asked again.
    pub given_up: &'a agentrun_publication::Stop,
}

/// An encoded round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodedRound {
    /// The memory chain's document, the round its newest generation.
    pub memory_chain: agentrun_identity::ContentDigest,
    /// The root's chain document at the round's cut, where it was cut and published.
    pub rootfs_chain: Option<agentrun_identity::ContentDigest>,
    /// The layers of that chain that this node does not hold.
    pub rootfs_base: Option<agentrun_publication::ChainBase>,
}

/// `archives:handoff-round`: the target of a running handoff is asked to fetch a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandoffRound {
    /// The migration.
    pub migration: agentrun_identity::Uuid,
    /// The sandbox moved.
    pub sandbox: SandboxId,
    /// The handoff's checkpoint.
    pub artifact: ArtifactId,
    /// The round's number, from 1.
    pub round: u32,
    /// The round's memory chain.
    pub memory_chain: agentrun_identity::ContentDigest,
    /// The root's chain at the round's cut.
    pub rootfs_chain: Option<agentrun_identity::ContentDigest>,
    /// The layers of that chain that the source does not hold.
    pub rootfs_base: Option<agentrun_publication::ChainBase>,
    /// The root's index in the device layout, where it was cut.
    pub rootfs_drive: Option<u32>,
    /// When the target gives the fetch up, Unix milliseconds.
    pub deadline_ms: i64,
}

/// What the target's fetch of a round came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoundFetched {
    /// The objects the round names.
    pub objects: u64,
    /// Their bytes.
    pub bytes: u64,
    /// The bytes the target took from the source.
    pub fetched_bytes: u64,
}

/// An archive's attempt as the node commits or abandons it in the control store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveAttempt {
    /// The paused sandbox.
    pub sandbox: SandboxId,
    /// The checkpoint archived.
    pub artifact: ArtifactId,
    /// The run's tenancy.
    pub tenancy: u64,
    /// The attempt's number.
    pub attempt: u32,
    /// The archived pause's operation, where an operation owns the archive.
    pub operation: Option<OperationId>,
    /// The attempt's `commit_not_after`, Unix milliseconds.
    pub commit_not_after_ms: i64,
    /// The publication's root, where it is stored.
    pub location: Option<String>,
    /// The copies the root binds.
    pub copies: Vec<agentrun_publication::SentCopy>,
    /// A handoff's canonical root, kept for the node's peers (its publication went to no
    /// origin).
    pub held_root: Option<String>,
    /// The manifest's digest.
    pub manifest_digest: Option<agentrun_identity::ContentDigest>,
    /// The handoff the archive commits, where it commits one: its commit is
    /// `archives:handoff`.
    pub handoff: Option<crate::engine::HandoffRecord>,
}

/// A decoded answer of the control store to an archive's commit or abandon.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ArchiveAnswer {
    /// The archive committed: the sandbox is archived.
    Committed,
    /// Another archive superseded this one: the sandbox stays paused.
    Superseded,
    /// The sandbox was deleted: the node kills it.
    Deleted,
    /// The attempt was abandoned.
    Abandoned,
    /// The attempt passed its `commit_not_after`: settled through an abandon.
    Expired,
    /// A handoff's commit the cell refused before asking the store (the target refused to
    /// hold the closure): settled through an abandon, since an earlier copy of the commit may
    /// have applied.
    Refused,
    /// A condemnation took the copies the commit names of these objects, or the root's own where
    /// none is named. Nothing was written: the publication stores new ones, and the same attempt
    /// commits again.
    StaleCopies(Vec<agentrun_artifact_format::ObjectName>),
}

/// An archive or a handoff that did not commit, as the operation that waits for it is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedCommit {
    /// The archived pause, or the migration.
    pub operation: OperationId,
    /// The sandbox.
    pub sandbox: SandboxId,
    /// Why it did not commit.
    pub reason: String,
    /// Where a handoff left the sandbox; none for an archive, whose sandbox stays where it is.
    pub outcome: Option<crate::entry::HandoffOutcome>,
}

/// A run that ended at its node and may have an anchor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedRun {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The run's tenancy.
    pub tenancy: Tenancy,
    /// The kill that ended it; none where the node ended it on its own.
    pub kill: Option<OperationId>,
    /// A commit of the run may have been sent although it never moved.
    pub commit_may_land: bool,
}

/// A replica round's commit, as the owner node sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplicaRound {
    /// The protected sandbox.
    pub sandbox: SandboxId,
    /// The run's tenancy.
    pub tenancy: u64,
    /// The round.
    pub round: u64,
    /// The round's checkpoint (the recovery checkpoint of the round's operation).
    pub artifact: ArtifactId,
    /// The round's operation.
    pub operation: OperationId,
    /// The publication's root.
    pub location: Option<String>,
    /// The copies the root binds.
    pub copies: Vec<agentrun_publication::SentCopy>,
    /// The manifest's digest.
    pub manifest_digest: Option<agentrun_identity::ContentDigest>,
}

/// A decoded answer to a replica commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReplicaAnswer {
    /// The anchor holds the round's replica.
    Committed,
    /// An earlier round than the anchor holds: the round is dropped.
    Stale,
    /// A resume of the sandbox is pending: the round is dropped and the next is tried.
    Pending,
    /// The anchor moved on (another owner or tenancy, an archive): the rounds of this tenancy
    /// stop.
    Superseded,
    /// The sandbox is deleted: the rounds stop.
    Deleted,
}

/// The node-to-cell calls of an archive. A transport error is never an answer: the node sends
/// the call again.
pub trait ArchiveAuthority: Send + Sync {
    /// Whether the node archives at all: a managed node that reaches its control store.
    fn available(&self) -> bool;
    /// `archives:commit`.
    fn commit(&self, attempt: &ArchiveAttempt) -> Result<ArchiveAnswer, BoxError>;
    /// `archives:abandon`.
    fn abandon(&self, attempt: &ArchiveAttempt) -> Result<ArchiveAnswer, BoxError>;
    /// `archives:fail`: tells the operation of an archive, or the migration of a handoff, that no
    /// commit comes. Answers whether the cell is done with it: it has taken the word, or it
    /// knows of nothing that waits for it.
    fn fail(&self, failed: &FailedCommit) -> Result<bool, BoxError>;
    /// Whether a handoff's closure reaches its target over the peer transport alone: the node
    /// states a peer endpoint, which the target's hold imports from. Else the handoff's
    /// publication goes to the origin, which the target reads.
    fn handoffs_to_peers(&self) -> bool {
        false
    }
    /// `archives:handoff`: the commit of a handoff's attempt.
    fn handoff(&self, attempt: &ArchiveAttempt) -> Result<ArchiveAnswer, BoxError> {
        let _ = attempt;
        Err(no_archives())
    }
    /// `archives:handoff-round`: the cell asks the plan's target to fetch a round of a running
    /// handoff from this node. An error is a round the target did not take.
    fn handoff_round(&self, round: &HandoffRound) -> Result<RoundFetched, BoxError> {
        let _ = round;
        Err(no_archives())
    }
    /// `replicas:commit`: the round's replica on the anchor.
    fn replica_commit(&self, round: &ReplicaRound) -> Result<ReplicaAnswer, BoxError> {
        let _ = round;
        Err(no_archives())
    }
    /// `runs:ended`: the run is over at its node; answers whether no anchor names it any more
    /// (`false`: a restore of the sandbox is pending, and decides first).
    fn run_ended(&self, run: &EndedRun) -> Result<bool, BoxError> {
        let _ = run;
        Err(no_archives())
    }
    /// `kept-copies:check`: whether the store still names `artifact` as what `sandbox` starts
    /// from.
    fn copy_needed(&self, sandbox: SandboxId, artifact: ArtifactId) -> Result<bool, BoxError> {
        let _ = (sandbox, artifact);
        Err(no_archives())
    }
    /// `replicas:release`: the owner ended the run on its own; answers whether the anchor let
    /// the replica go (`false`: superseded).
    fn replica_release(&self, sandbox: SandboxId, tenancy: u64) -> Result<bool, BoxError> {
        let _ = (sandbox, tenancy);
        Err(no_archives())
    }
}

/// A node with no control store to archive to: a standalone node.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoArchives;

impl ArchiveAuthority for NoArchives {
    fn available(&self) -> bool {
        false
    }

    fn commit(&self, _attempt: &ArchiveAttempt) -> Result<ArchiveAnswer, BoxError> {
        Err(no_archives())
    }

    fn abandon(&self, _attempt: &ArchiveAttempt) -> Result<ArchiveAnswer, BoxError> {
        Err(no_archives())
    }

    fn fail(&self, _failed: &FailedCommit) -> Result<bool, BoxError> {
        Ok(true)
    }
}

fn no_archives() -> BoxError {
    BoxError::new(crate::error::EngineError::Unsupported {
        what: "an archive on a node with no control store".to_owned(),
        location: snafu::location!(),
    })
}

/// A node that publishes nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPublication;

impl Publication for NoPublication {
    fn stop(&self, _sandbox: SandboxId) -> Result<(), BoxError> {
        Ok(())
    }
}

//! Backings: what the remote process serves one execution from, a root's disk as a read-only
//! block device and a memory chain as a memory device, opened over the remote channel.
//!
//! An open keeps its connection as the backing's handoff: the control process sends the
//! expected VMM on it, and the remote process writes one byte each time it publishes a record
//! the control process waits on. The connection closing is the first sign the backing ended;
//! the control process closing its end ends nothing. A root's open hands the block device's
//! descriptor over with its answer; a memory open answers its owner record, and the device it
//! presents is in its records' directory. A root backing may also serve an overlay's lower
//! images, beside its disk or alone, each from a device of its own that its owner record names.
//!
//! A start asks for backings through [`ServedBackings`]: [`RemoteBackings`] over the remote
//! channel fills in what the remote process requires of the node (the records' paths under the
//! system directory, the control incarnation), so a specification names only what it reads.

use std::io::{ErrorKind, Read as _};
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Instant;

use agentrun_artifact_format::GenerationBitmap;
use agentrun_error::BoxError;
use agentrun_identity::SandboxId;
use agentrun_net::NetError;
use agentrun_net::channel::frames::{FrameReader, send_frame};
use agentrun_node_channel::records::backing::{
    ArmedPagerReceipt, DiskReadRecord, MEMORY_ARMED, MEMORY_DEVICE, MEMORY_OWNER, MEMORY_READS,
    MemoryBackingOwner, MemoryBackingSpec, MemoryReadRecord, PART_DESCRIPTOR,
    PresentedMemoryDevice, ROOT_OWNER, ROOT_READS, RootfsBackingOwner, RootfsBackingSpec,
};
use agentrun_node_channel::remote::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame};
use parking_lot::Mutex;
use prost::Message as _;

use crate::error::EngineError;
use crate::subsystems::remote::{HEALTH_POLL, OPEN_BOUND, RemoteChannel};

/// What a backing serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackingKind {
    /// One execution's memory, from a memory device.
    Memory,
    /// One execution's root disk, from a read-only block device.
    Rootfs,
}

impl BackingKind {
    /// The directory of its records under the system directory.
    pub fn dir_name(self) -> &'static str {
        match self {
            BackingKind::Memory => "memory-backings",
            BackingKind::Rootfs => "root-backings",
        }
    }

    fn wire(self) -> wire::BackingKind {
        match self {
            BackingKind::Memory => wire::BackingKind::Memory,
            BackingKind::Rootfs => wire::BackingKind::Rootfs,
        }
    }
}

/// The records' directory of one execution's backing of `kind` under `system_dir`.
pub fn records_dir(
    system_dir: &Path,
    kind: BackingKind,
    sandbox: SandboxId,
    execution: u64,
) -> PathBuf {
    system_dir
        .join(kind.dir_name())
        .join(format!("{sandbox}-{execution}"))
}

/// The VMM a backing's guest runs in, as the remote process checks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExpectedVmm {
    /// Its process.
    pub pid: i32,
    /// Its start time, in clock ticks since boot.
    pub start_time: u64,
    /// The uid it runs as.
    pub uid: u32,
}

/// The handoff of one open backing: the open's connection, kept for the backing's life.
#[derive(Debug)]
pub struct BackingConnection {
    stream: Mutex<UnixStream>,
}

fn refused(what: &str, reason: impl Into<String>, retryable: bool) -> EngineError {
    EngineError::RemoteRefused {
        what: what.to_owned(),
        reason: reason.into(),
        retryable,
        location: snafu::location!(),
    }
}

impl BackingConnection {
    fn new(stream: UnixStream) -> Self {
        BackingConnection {
            stream: Mutex::new(stream),
        }
    }

    /// Tells the backing the VMM its guest runs in.
    pub fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<(), EngineError> {
        let message = wire::BackingMessage {
            version: Some(ContractVersion::REMOTE.into()),
            message: Some(wire::backing_message::Message::ExpectedVmm(
                wire::ExpectedVmm {
                    pid: vmm.pid,
                    start_time: vmm.start_time,
                    uid: vmm.uid,
                },
            )),
        };
        let mut stream = self.stream.lock();
        send_frame(&mut stream, &message, None)
            .map_err(|error| refused("an expected VMM", error.to_string(), true))
    }

    /// Whether the remote process closed its end: the backing ended, or its process did.
    /// Reads the wake bytes it finds and never waits.
    pub fn ended(&self) -> bool {
        let mut stream = self.stream.lock();
        if stream.set_nonblocking(true).is_err() {
            return false;
        }
        let mut bytes = [0u8; 256];
        let ended = loop {
            match stream.read(&mut bytes) {
                Ok(0) => break true,
                Ok(_) => continue,
                Err(error) if error.kind() == ErrorKind::WouldBlock => break false,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break true,
            }
        };
        let _ = stream.set_nonblocking(false);
        ended
    }
}

/// A root backing the remote process opened: its device's descriptor and the records it wrote.
#[derive(Debug)]
pub struct OpenedRoot {
    /// The backing's number, which a close names.
    pub backing: u64,
    /// The serving process.
    pub pid: i32,
    /// Its start time.
    pub start_time: u64,
    /// The block device, open read-only.
    pub device: OwnedFd,
    /// The owner record, which names the device's node.
    pub owner: RootfsBackingOwner,
    /// The handoff.
    pub connection: BackingConnection,
}

/// A memory backing the remote process opened: its owner and the device it presents.
#[derive(Debug)]
pub struct OpenedMemory {
    /// The owner record.
    pub owner: MemoryBackingOwner,
    /// The memory device it presents; none for a pager.
    pub device: Option<PresentedMemoryDevice>,
    /// The handoff.
    pub connection: BackingConnection,
}

fn read_record<T: serde::de::DeserializeOwned>(path: &Path, what: &str) -> Result<T, EngineError> {
    let bytes = std::fs::read(path).map_err(|error| {
        refused(
            what,
            format!("{} is not read: {error}", path.display()),
            true,
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|error| {
        refused(
            what,
            format!("{} does not decode: {error}", path.display()),
            false,
        )
    })
}

/// A memory backing's open sent, its answer not yet read: the remote process opens the device
/// while the start lays its disks out, and [`SentMemory::receive`] reads the answer after them.
#[derive(Debug)]
pub struct SentMemory {
    channel: RemoteChannel,
    stream: UnixStream,
    state_dir: PathBuf,
}

impl SentMemory {
    /// Reads the answer of the sent open: the backing's owner, and the device its records name.
    pub fn receive(self) -> Result<OpenedMemory, EngineError> {
        const WHAT: &str = "a memory backing's open";
        let (answer, _reader, stream) = self.channel.receive(WHAT, self.stream)?;
        let wire::answer::Answer::Opened(record) = answer else {
            return Err(refused(WHAT, format!("answered {answer:?}"), false));
        };
        let owner: MemoryBackingOwner = serde_json::from_slice(&record.json).map_err(|error| {
            refused(
                WHAT,
                format!("an owner that does not decode: {error}"),
                false,
            )
        })?;
        let device_path = self.state_dir.join(MEMORY_DEVICE);
        let device = match std::fs::symlink_metadata(&device_path) {
            Ok(_) => Some(read_record::<PresentedMemoryDevice>(&device_path, WHAT)?),
            Err(_) => None,
        };
        if let Some(device) = &device
            && device.backing != owner.backing
        {
            return Err(refused(
                WHAT,
                format!(
                    "the device record names backing {}, not {}",
                    device.backing, owner.backing
                ),
                true,
            ));
        }
        Ok(OpenedMemory {
            owner,
            device,
            connection: BackingConnection::new(stream),
        })
    }
}

impl RemoteChannel {
    /// Reads an open's answer from `stream` with the descriptors it carries, unless the process
    /// is judged hung or down before.
    fn receive(
        &self,
        what: &str,
        stream: UnixStream,
    ) -> Result<(wire::answer::Answer, FrameReader, UnixStream), EngineError> {
        let mut reader = FrameReader::new();
        let until = Instant::now() + OPEN_BOUND;
        let silent = |error: NetError| {
            refused(
                what,
                format!("the remote process did not answer: {error}"),
                true,
            )
        };
        let body = loop {
            if let Some(body) = reader.next_frame().map_err(silent)? {
                break body;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(refused(what, "the remote process missed its bound", true));
            }
            let _ = stream.set_read_timeout(Some(left.min(HEALTH_POLL)));
            match reader.fill(&stream) {
                Ok(0) => {
                    return Err(refused(
                        what,
                        "the remote process closed before it answered",
                        true,
                    ));
                }
                Ok(_) => {}
                Err(NetError::System { error, .. })
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    self.admit(what)?;
                }
                Err(NetError::System { error, .. }) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(silent(error)),
            }
        };
        let answer = wire::Answer::decode(body.as_slice()).map_err(|error| {
            refused(
                what,
                format!("an answer that does not decode: {error}"),
                false,
            )
        })?;
        ContractVersion::REMOTE
            .admit(answer.version.map(ContractVersion::from))
            .map_err(|error| refused(what, error.to_string(), false))?;
        let _ = stream.set_read_timeout(None);
        match answer.answer {
            Some(wire::answer::Answer::Refused(refusal)) => {
                Err(refused(what, refusal.reason, refusal.retryable))
            }
            Some(wire::answer::Answer::Unsupported(unsupported)) => {
                Err(refused(what, unsupported.reason, false))
            }
            Some(answer) => Ok((answer, reader, stream)),
            None => Err(refused(what, "an answer with no member", false)),
        }
    }

    /// Sends an open and reads its answer with the descriptors it carries.
    fn open(
        &self,
        what: &str,
        request: wire::request::Request,
    ) -> Result<(wire::answer::Answer, FrameReader, UnixStream), EngineError> {
        let stream = self.send(what, request)?;
        self.receive(what, stream)
    }

    /// Sends an open on a connection of its own, bounded for its answer.
    fn send(&self, what: &str, request: wire::request::Request) -> Result<UnixStream, EngineError> {
        let mut stream = self.connect(what)?;
        let frame = encode_frame(&wire::Request {
            version: Some(ContractVersion::REMOTE.into()),
            request: Some(request),
        })
        .map_err(|error| refused(what, error.to_string(), false))?;
        stream
            .set_write_timeout(Some(OPEN_BOUND))
            .map_err(|error| refused(what, error.to_string(), true))?;
        std::io::Write::write_all(&mut stream, &frame)
            .map_err(|error| refused(what, format!("the request was not sent: {error}"), true))?;
        Ok(stream)
    }

    /// Opens one execution's root backing: the remote process joins or starts the device of
    /// the chain `spec` names and hands its descriptor over.
    pub fn open_rootfs(&self, spec: &RootfsBackingSpec) -> Result<OpenedRoot, EngineError> {
        const WHAT: &str = "a root backing's open";
        let bytes =
            serde_json::to_vec(spec).map_err(|error| refused(WHAT, error.to_string(), false))?;
        let (answer, mut reader, stream) = self.open(
            WHAT,
            wire::request::Request::OpenRootfs(wire::OpenRootfs { spec: bytes }),
        )?;
        let wire::answer::Answer::OpenedRootfs(opened) = answer else {
            return Err(refused(WHAT, format!("answered {answer:?}"), false));
        };
        let device = reader
            .take_descriptor()
            .ok_or_else(|| refused(WHAT, "the answer carries no device", false))?;
        let owner: RootfsBackingOwner = read_record(&spec.owner_path, WHAT)?;
        if owner.backing != opened.backing {
            return Err(refused(
                WHAT,
                format!(
                    "the owner record names backing {}, not {}",
                    owner.backing, opened.backing
                ),
                true,
            ));
        }
        Ok(OpenedRoot {
            backing: opened.backing,
            pid: opened.pid,
            start_time: opened.start_time,
            device,
            owner,
            connection: BackingConnection::new(stream),
        })
    }

    /// Opens one execution's memory backing: the remote process joins or starts the memory
    /// device of the chain `spec` names; its records name the device.
    pub fn open_memory(&self, spec: &MemoryBackingSpec) -> Result<OpenedMemory, EngineError> {
        self.send_memory(spec)?.receive()
    }

    /// Sends one execution's memory backing's open, reading no answer: the answer is read by
    /// [`SentMemory::receive`], after what the start does meanwhile.
    pub fn send_memory(&self, spec: &MemoryBackingSpec) -> Result<SentMemory, EngineError> {
        const WHAT: &str = "a memory backing's open";
        let bytes =
            serde_json::to_vec(spec).map_err(|error| refused(WHAT, error.to_string(), false))?;
        let stream = self.send(
            WHAT,
            wire::request::Request::OpenMemory(wire::OpenMemory { spec: bytes }),
        )?;
        Ok(SentMemory {
            channel: self.clone(),
            stream,
            state_dir: spec.state_dir.clone(),
        })
    }
}

/// The incarnation of a read-only block device, as a writer's descriptor binds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceIncarnation {
    /// The block device's `dev_t`.
    pub device_number: u64,
    /// Its size in bytes.
    pub size: u64,
    /// The kernel's disk sequence number.
    pub disk_sequence: u64,
}

/// What a served backing keeps open for its run: the handoff, and the device's descriptor.
pub trait BackingHold: Send + Sync + std::fmt::Debug {
    /// Whether the backing ended.
    fn ended(&self) -> bool;

    /// Tells the backing the VMM its guest runs in.
    fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<(), BoxError>;

    /// The VMM that the backing's pager is armed for; none until it is, or where it has no pager.
    fn armed_for(&self) -> Result<Option<i32>, BoxError> {
        Ok(None)
    }
}

/// A root's disk a backing serves.
#[derive(Debug)]
pub struct ServedRoot {
    /// The backing's number.
    pub backing: u64,
    /// The block device's node.
    pub node: PathBuf,
    /// The incarnation the node opened.
    pub device: DeviceIncarnation,
    /// Each lower image's device node, in the order the spec names the lowers.
    pub lowers: Vec<PathBuf>,
    /// What the run keeps open.
    pub hold: Box<dyn BackingHold>,
}

/// Memory a backing serves.
#[derive(Debug)]
pub struct ServedMemory {
    /// The backing's number.
    pub backing: u64,
    /// The memory device's node; where a pager serves the memory, the socket it takes its VMM at.
    pub node: PathBuf,
    /// Whether a pager serves the memory, and no device.
    pub paged: bool,
    /// A part device's descriptor, as the remote process wrote it: the part's map.
    pub descriptor: Option<PathBuf>,
    /// The node of the device of the generations below a part, where the part's device
    /// presents its base too.
    pub base: Option<PathBuf>,
    /// What the run keeps open.
    pub hold: Box<dyn BackingHold>,
}

/// A memory backing's open sent before what a start does meanwhile; [`PendingMemory::wait`]
/// reads its answer. One that is never waited for still holds what the remote process opened:
/// a start waits for every open it sent, whatever else failed, so its run closes it.
pub trait PendingMemory: Send + std::fmt::Debug {
    /// Reads the open's answer.
    fn wait(self: Box<Self>) -> Result<ServedMemory, BoxError>;
}

/// An open answered at its send.
#[derive(Debug)]
struct Answered(Result<ServedMemory, BoxError>);

impl PendingMemory for Answered {
    fn wait(self: Box<Self>) -> Result<ServedMemory, BoxError> {
        self.0
    }
}

/// Where a start's backings come from: the remote process.
pub trait ServedBackings: Send + Sync + std::fmt::Debug {
    /// Whether backings serve now: the remote process serves and presents devices. A node
    /// whose remote process presents none lays every published disk out and refuses served
    /// memory.
    fn serves(&self) -> bool {
        true
    }

    /// Whether the remote process serves now and a pager of its may serve a run's memory in place
    /// of a device.
    fn pages(&self) -> bool {
        false
    }

    /// Why no further backing is opened now: the remote process is hung or down, or the host has
    /// next to no room for its devices. None while one may be opened.
    fn withdrawn(&self) -> Option<String> {
        None
    }

    /// Opens the root backing `spec` names. The paths and the incarnation are filled in here.
    fn open_root(&self, spec: RootfsBackingSpec) -> Result<ServedRoot, BoxError>;

    /// Opens the memory backing `spec` names. The paths and the incarnation are filled in here.
    fn open_memory(&self, spec: MemoryBackingSpec) -> Result<ServedMemory, BoxError>;

    /// Sends the open of the memory backing `spec` names, reading its answer at
    /// [`PendingMemory::wait`]; backings that cannot send alone open it at once.
    fn send_memory<'a>(
        &'a self,
        spec: MemoryBackingSpec,
    ) -> Result<Box<dyn PendingMemory + 'a>, BoxError> {
        Ok(Box::new(Answered(self.open_memory(spec))))
    }

    /// The pages of its image of `pages` pages that the paged guest of one execution gave back, as
    /// its pager recorded them. Asked while the guest is stopped.
    fn given_back(
        &self,
        sandbox: SandboxId,
        execution: u64,
        pages: u64,
    ) -> Result<GenerationBitmap, BoxError> {
        let _ = (sandbox, execution);
        Ok(GenerationBitmap::new(pages))
    }

    /// Closes one execution's backing of `kind`; `backing` names the one the caller means.
    fn close(
        &self,
        kind: BackingKind,
        sandbox: SandboxId,
        execution: u64,
        backing: Option<u64>,
    ) -> Result<(), BoxError>;

    /// Whether the records of one execution's backing of `kind` say that it ended for another
    /// reason than its close. False where it has none, or none that can be read.
    fn has_ended(&self, kind: BackingKind, sandbox: SandboxId, execution: u64) -> bool {
        let _ = (kind, sandbox, execution);
        false
    }

    /// Has one execution's memory backing publish its read record now, and reads it; none where
    /// its device keeps none.
    fn memory_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<Option<MemoryReadRecord>, BoxError> {
        let _ = (sandbox, execution);
        Ok(None)
    }

    /// Has one execution's root backing publish its read record now, and reads it; none where
    /// its device keeps none.
    fn disk_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<Option<DiskReadRecord>, BoxError> {
        let _ = (sandbox, execution);
        Ok(None)
    }

    /// Has one execution's root backing publish the read records of its `lowers` recording
    /// lower images now, and reads them, in attach order; none for an image whose device keeps
    /// none.
    fn lower_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
        lowers: usize,
    ) -> Result<Vec<Option<DiskReadRecord>>, BoxError> {
        let _ = (sandbox, execution);
        Ok(vec![None; lowers])
    }
}

/// How long the answer to whether the remote process presents devices is kept.
pub const SERVES_KEPT: std::time::Duration = std::time::Duration::from_secs(5);

/// The node's backings: the remote process's, over its channel.
#[derive(Debug)]
pub struct RemoteBackings {
    channel: RemoteChannel,
    system_dir: PathBuf,
    incarnation: String,
    serves: Mutex<Option<(std::time::Instant, Offer)>>,
}

/// What a remote process that is not judged by its beats yet said of itself.
#[derive(Clone, Copy, Debug, Default)]
struct Offer {
    devices: bool,
    pages: bool,
}

#[derive(Debug)]
struct RemoteHold {
    connection: BackingConnection,
    // The device stays open while the run holds it: its descriptor is the node's own lease.
    _device: Option<OwnedFd>,
    /// Where its pager publishes that it is armed.
    armed: Option<PathBuf>,
}

impl BackingHold for RemoteHold {
    fn ended(&self) -> bool {
        self.connection.ended()
    }

    fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<(), BoxError> {
        self.connection.expect_vmm(vmm).map_err(BoxError::new)
    }

    fn armed_for(&self) -> Result<Option<i32>, BoxError> {
        let Some(path) = &self.armed else {
            return Ok(None);
        };
        // Renamed into its place: one that is there is whole.
        if std::fs::symlink_metadata(path).is_err() {
            return Ok(None);
        }
        let receipt: ArmedPagerReceipt =
            read_record(path, "a pager's receipt").map_err(BoxError::new)?;
        Ok(Some(receipt.vmm))
    }
}

impl RemoteBackings {
    /// The backings of the remote process at `channel`, whose records live under
    /// `system_dir`, opened by the control incarnation `incarnation`.
    pub fn new(channel: RemoteChannel, system_dir: &Path, incarnation: impl Into<String>) -> Self {
        RemoteBackings {
            channel,
            system_dir: system_dir.to_path_buf(),
            incarnation: incarnation.into(),
            serves: Mutex::new(None),
        }
    }

    /// What the remote process says of itself, asked at most once in a while: a process that does
    /// not answer, or recovers, offers nothing now.
    fn offer(&self) -> Offer {
        if let Some((at, offer)) = *self.serves.lock()
            && at.elapsed() < SERVES_KEPT
        {
            return offer;
        }
        let offer = match self.channel.hello() {
            Ok(status) if status.phase == wire::Phase::Serving as i32 => Offer {
                devices: status.devices.is_some(),
                pages: status.pages_memory,
            },
            _ => Offer::default(),
        };
        *self.serves.lock() = Some((std::time::Instant::now(), offer));
        offer
    }

    /// The channel.
    pub fn channel(&self) -> &RemoteChannel {
        &self.channel
    }

    /// Has one execution's backing of `kind` publish its read record `name` now, and reads it;
    /// none where it published none.
    fn flushed<T: serde::de::DeserializeOwned>(
        &self,
        kind: BackingKind,
        sandbox: SandboxId,
        execution: u64,
        name: &str,
    ) -> Result<Option<T>, BoxError> {
        self.channel
            .flush_reads(kind.wire(), sandbox, execution)
            .map_err(BoxError::new)?;
        let path = records_dir(&self.system_dir, kind, sandbox, execution).join(name);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => read_record(&path, "a backing's read record")
                .map(Some)
                .map_err(BoxError::new),
            Err(_) => Ok(None),
        }
    }
}

#[cfg(target_os = "linux")]
fn incarnation_of(device: &OwnedFd) -> Result<DeviceIncarnation, BoxError> {
    let identity = agentrun_chains::identify_device(&device.as_fd()).map_err(BoxError::new)?;
    Ok(DeviceIncarnation {
        device_number: identity.device_number,
        size: identity.size,
        disk_sequence: identity.disk_sequence,
    })
}

#[cfg(not(target_os = "linux"))]
fn incarnation_of(device: &OwnedFd) -> Result<DeviceIncarnation, BoxError> {
    // A block device's identity is read with Linux's block ioctls alone.
    let _ = device.as_fd();
    Err(BoxError::new(EngineError::Unsupported {
        what: "a served device on a host without Linux's block ioctls".to_owned(),
        location: snafu::location!(),
    }))
}

/// A memory backing's open the remote process was sent, its answer read at the wait.
#[derive(Debug)]
struct RemotePending<'a> {
    backings: &'a RemoteBackings,
    spec: MemoryBackingSpec,
    sent: SentMemory,
}

impl PendingMemory for RemotePending<'_> {
    fn wait(self: Box<Self>) -> Result<ServedMemory, BoxError> {
        let RemotePending {
            backings,
            spec,
            sent,
        } = *self;
        let opened = sent.receive().map_err(BoxError::new)?;
        backings.served_memory(&spec, opened)
    }
}

impl RemoteBackings {
    /// The memory `opened` serves for `spec`: refused, and closed, where it presents no memory
    /// device, or a part's device presents no descriptor or no device of its base.
    fn served_memory(
        &self,
        spec: &MemoryBackingSpec,
        opened: OpenedMemory,
    ) -> Result<ServedMemory, BoxError> {
        if spec.device.is_none() {
            return Ok(ServedMemory {
                backing: opened.owner.backing,
                node: spec.listener_path.clone(),
                paged: true,
                descriptor: None,
                base: None,
                hold: Box::new(RemoteHold {
                    connection: opened.connection,
                    _device: None,
                    armed: Some(spec.state_dir.join(MEMORY_ARMED)),
                }),
            });
        }
        let Some(device) = opened.device else {
            let _ = self.close(
                BackingKind::Memory,
                spec.sandbox,
                spec.execution,
                Some(opened.owner.backing),
            );
            return Err(BoxError::new(refused(
                "a memory backing's open",
                "the backing presents no memory device",
                false,
            )));
        };
        // A part's device presents the part's descriptor beside its record, and the device of
        // its base where the spec names no base the node maps.
        let part = spec.device.as_ref().filter(|device| device.part.is_some());
        let descriptor = part.map(|_| spec.state_dir.join(PART_DESCRIPTOR));
        let over_device = part.is_some_and(|asked| asked.base.is_none());
        let base = over_device.then(|| device.base.clone()).flatten();
        let missing = if descriptor
            .as_ref()
            .is_some_and(|path| std::fs::symlink_metadata(path).is_err())
        {
            Some("a part's device presents no descriptor")
        } else if over_device && base.is_none() {
            Some("a part's device presents no device of its base")
        } else {
            None
        };
        if let Some(reason) = missing {
            let _ = self.close(
                BackingKind::Memory,
                spec.sandbox,
                spec.execution,
                Some(opened.owner.backing),
            );
            return Err(BoxError::new(refused(
                "a memory backing's open",
                reason,
                false,
            )));
        }
        Ok(ServedMemory {
            backing: opened.owner.backing,
            node: device.block_device,
            paged: false,
            descriptor,
            base,
            hold: Box::new(RemoteHold {
                connection: opened.connection,
                _device: None,
                armed: None,
            }),
        })
    }
}

impl ServedBackings for RemoteBackings {
    fn withdrawn(&self) -> Option<String> {
        let health = self.channel.health()?;
        let (judged, reason) = health.judged();
        if judged.withdrawn() {
            return Some(reason);
        }
        health
            .room_low()
            .then(|| "the host's ublk devices are nearly all taken".to_owned())
    }

    fn serves(&self) -> bool {
        // The beats judge the process once one is read; a hello only before.
        if let Some(health) = self.channel.health() {
            let (judged, _) = health.judged();
            if judged != crate::subsystems::Health::Unknown {
                return judged.serves();
            }
        }
        self.offer().devices
    }

    fn pages(&self) -> bool {
        if let Some(health) = self.channel.health()
            && health.judged().0 != crate::subsystems::Health::Unknown
        {
            return health.pages();
        }
        self.offer().pages
    }

    fn open_root(&self, mut spec: RootfsBackingSpec) -> Result<ServedRoot, BoxError> {
        let dir = records_dir(
            &self.system_dir,
            BackingKind::Rootfs,
            spec.sandbox,
            spec.execution,
        );
        spec.owner_path = dir.join(ROOT_OWNER);
        spec.incarnation.clone_from(&self.incarnation);
        let opened = self.channel.open_rootfs(&spec).map_err(BoxError::new)?;
        let device = match incarnation_of(&opened.device) {
            Ok(device) => device,
            Err(error) => {
                let backing = opened.backing;
                // The device's delete waits for this open of it.
                drop(opened);
                let _ = self.close(
                    BackingKind::Rootfs,
                    spec.sandbox,
                    spec.execution,
                    Some(backing),
                );
                return Err(error);
            }
        };
        Ok(ServedRoot {
            backing: opened.backing,
            node: opened.owner.block_device.clone(),
            device,
            // Each lower image's device, in the order of the spec's lowers.
            lowers: opened.owner.lower_bases.clone(),
            hold: Box::new(RemoteHold {
                connection: opened.connection,
                _device: Some(opened.device),
                armed: None,
            }),
        })
    }

    fn open_memory(&self, spec: MemoryBackingSpec) -> Result<ServedMemory, BoxError> {
        self.send_memory(spec)?.wait()
    }

    fn given_back(
        &self,
        sandbox: SandboxId,
        execution: u64,
        pages: u64,
    ) -> Result<GenerationBitmap, BoxError> {
        let dir = records_dir(&self.system_dir, BackingKind::Memory, sandbox, execution);
        let records = agentrun_pager::Records::in_dir(&dir);
        records.captured(pages).map_err(BoxError::new)
    }

    fn send_memory<'a>(
        &'a self,
        mut spec: MemoryBackingSpec,
    ) -> Result<Box<dyn PendingMemory + 'a>, BoxError> {
        let dir = records_dir(
            &self.system_dir,
            BackingKind::Memory,
            spec.sandbox,
            spec.execution,
        );
        spec.listener_path = dir.join("pager.sock");
        spec.state_dir = dir;
        spec.incarnation.clone_from(&self.incarnation);
        let sent = self.channel.send_memory(&spec).map_err(BoxError::new)?;
        Ok(Box::new(RemotePending {
            backings: self,
            spec,
            sent,
        }))
    }

    fn close(
        &self,
        kind: BackingKind,
        sandbox: SandboxId,
        execution: u64,
        backing: Option<u64>,
    ) -> Result<(), BoxError> {
        self.channel
            .close(kind.wire(), sandbox, execution, backing)
            .map_err(BoxError::new)
    }

    fn has_ended(&self, kind: BackingKind, sandbox: SandboxId, execution: u64) -> bool {
        #[derive(serde::Deserialize)]
        struct Owner {
            ended: bool,
        }
        let name = match kind {
            BackingKind::Memory => MEMORY_OWNER,
            BackingKind::Rootfs => ROOT_OWNER,
        };
        let path = records_dir(&self.system_dir, kind, sandbox, execution).join(name);
        read_record::<Owner>(&path, "a backing's owner").is_ok_and(|owner| owner.ended)
    }

    fn memory_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<Option<MemoryReadRecord>, BoxError> {
        self.flushed(BackingKind::Memory, sandbox, execution, MEMORY_READS)
    }

    fn disk_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<Option<DiskReadRecord>, BoxError> {
        self.flushed(BackingKind::Rootfs, sandbox, execution, ROOT_READS)
    }

    fn lower_reads(
        &self,
        sandbox: SandboxId,
        execution: u64,
        lowers: usize,
    ) -> Result<Vec<Option<DiskReadRecord>>, BoxError> {
        let mut out = Vec::with_capacity(lowers);
        for index in 0..lowers {
            // One flush publishes every image's record: the first read asks it.
            let read = if index == 0 {
                self.flushed(
                    BackingKind::Rootfs,
                    sandbox,
                    execution,
                    &agentrun_node_channel::records::backing::lower_reads(index),
                )?
            } else {
                let path = records_dir(&self.system_dir, BackingKind::Rootfs, sandbox, execution)
                    .join(agentrun_node_channel::records::backing::lower_reads(index));
                match std::fs::symlink_metadata(&path) {
                    Ok(_) => {
                        Some(read_record(&path, "a backing's read record").map_err(BoxError::new)?)
                    }
                    Err(_) => None,
                }
            };
            out.push(read);
        }
        Ok(out)
    }
}

#[cfg(test)]
#[path = "backings.test.rs"]
mod tests;

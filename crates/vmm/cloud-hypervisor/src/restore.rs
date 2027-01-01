//! The restore: the one `vm.restore` request and the staging of the checkpoint it names.
//!
//! Upstream restores the host paths its `config.json` saved, and `vm.restore` has no path
//! override, so the node stages the checkpoint for the new VM before it asks: it makes `restore/`
//! in the VM's delta directory (one already there refuses the restore), hard-links every file of
//! the checkpoint into it except the manifest, `config.json` and the drive files (never a copy: a
//! memory file can be gigabytes), rewrites `config.json` for this VM, and names `restore/` in
//! `source_url`. The VMM, in its own account, reads each staged file of the checkpoint by its
//! group ([`share_staged`]). A memory device is named by a node the node makes there for a jailed
//! VMM, read by that VMM's own group alone, or else by a symbolic link: a hard link of a node of
//! `/dev` would cross filesystems.
//!
//! Every option of the request is in force only while that request runs, and `resume` is always
//! false: the guest runs only at the node's `vm.resume`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::BorrowedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use agentrun_block_sys::DataExtents;
use agentrun_error::Disposition;
use agentrun_vmm_driver::jail::device_nodes::make_device_node;
use agentrun_vmm_driver::{DriverError, Result};
use serde_json::{Map, Value};

use crate::api::model::{
    DiskConfig, ImageType, MemoryRestoreMode, PmemConfig, RateLimiterConfig, RestoreBody,
    RestoredNet,
};
use crate::desktop::DesktopDevices;

/// The checkpoint's Cloud Hypervisor configuration.
pub const CONFIG_FILE: &str = "config.json";
/// The checkpoint's memory file.
pub const MEMORY_FILE: &str = "memory-ranges";
/// The staging directory's name in the VM's delta directory.
pub const RESTORE_DIR: &str = "restore";
/// The checkpoint's own manifest, never staged.
pub const SANDBOX_MANIFEST_FILE: &str = "sandbox-manifest.json";

/// The CPU profile the VMM runs where none is named: the host's own.
pub const HOST_PROFILE: &str = "Host";

const OPERATION: &str = "restore";

fn refuse<T>(reason: impl Into<String>) -> Result<T> {
    Err(DriverError::unsupported(OPERATION, reason))
}

/// The configuration value that names the CPU profile file `path`.
pub fn profile_value(path: &Path) -> Value {
    serde_json::json!({ "File": path.display().to_string() })
}

/// Whether a checkpoint's saved CPU profile names a file. The VMM saves the profile it ran as
/// `"Host"` (or none at all) where none applied, else as `{"File": <path>}`; any other shape is
/// one this node cannot rewrite, refused.
fn saved_profile(profile: Option<&Value>) -> Result<bool> {
    match profile {
        None | Some(Value::Null) => Ok(false),
        Some(Value::String(name)) if name == HOST_PROFILE => Ok(false),
        Some(Value::Object(map))
            if map.len() == 1 && map.get("File").is_some_and(Value::is_string) =>
        {
            Ok(true)
        }
        Some(other) => refuse(format!(
            "the checkpoint's CPU profile {other} is neither \"{HOST_PROFILE}\" nor a file"
        )),
    }
}

fn io_failed(error: io::Error) -> DriverError {
    DriverError::io(OPERATION, Disposition::NotApplied, error)
}

/// The data runs of a memory file of this host, in bytes: in order, none empty, none past the
/// file. A restore told its runs seeks no hole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryRuns {
    runs: Vec<[u64; 2]>,
}

impl MemoryRuns {
    /// Runs checked against a file of `file_size` bytes: each at or after the end of the one
    /// before, none empty, none past the file.
    pub fn new(runs: Vec<[u64; 2]>, file_size: u64) -> Result<Self> {
        let mut end = 0u64;
        for [offset, length] in &runs {
            if *length == 0 {
                return refuse("an empty memory run");
            }
            if *offset < end {
                return refuse("memory runs out of order");
            }
            let Some(run_end) = offset.checked_add(*length) else {
                return refuse("a memory run past the largest offset");
            };
            if run_end > file_size {
                return refuse("a memory run past the memory file");
            }
            end = run_end;
        }
        Ok(MemoryRuns { runs })
    }

    /// The data runs of the file at `path` as `cache` keeps them, found once per file and
    /// checked against its size: none where the cache names none (the VMM then seeks the
    /// file's holes itself).
    pub fn cached(
        cache: &agentrun_vmm_driver::data_runs::DataRunCache,
        path: &std::path::Path,
    ) -> Result<Option<Self>> {
        let Some(runs) = cache.runs(path) else {
            return Ok(None);
        };
        let size = std::fs::metadata(path).map_err(io_failed)?.len();
        MemoryRuns::new(runs.to_vec(), size).map(Some)
    }

    /// The data runs of `file`, found with `SEEK_DATA` and `SEEK_HOLE`.
    pub fn of_file(file: &File) -> Result<Self> {
        let size = file.metadata().map_err(io_failed)?.len();
        let runs = DataExtents::collect(file, 0..size).map_err(|error| {
            crate::error::backend_error(OPERATION, Disposition::NotApplied, error)
        })?;
        MemoryRuns::new(
            runs.into_iter()
                .filter(|run| run.end > run.start)
                .map(|run| [run.start, run.end - run.start])
                .collect(),
            size,
        )
    }

    /// The runs, as `[offset, length]`.
    pub fn runs(&self) -> &[[u64; 2]] {
        &self.runs
    }
}

/// One NIC of a restore: its ID and its TAP queues, which it takes as its owner left them.
#[derive(Debug)]
pub struct RestoredNic<'a> {
    pub id: String,
    pub queues: Vec<BorrowedFd<'a>>,
}

/// A `vm.restore` request: its body's options and the descriptors it lends, in their order.
#[derive(Debug)]
pub struct RestoreRequest<'a> {
    /// The staged checkpoint directory.
    pub source: PathBuf,
    pub mode: MemoryRestoreMode,
    /// The memory file's data runs, where it is a file of this host.
    pub runs: Option<MemoryRuns>,
    pub nics: Vec<RestoredNic<'a>>,
    /// A Linux or Android guest keeps its saved clock.
    pub clock_continues: bool,
    /// The memory is a device, or the restore maps it privately.
    pub chained: bool,
    /// The run table of a layered memory.
    pub run_table: Option<BorrowedFd<'a>>,
    /// The layers of a layered memory, newest first.
    pub layers: Vec<BorrowedFd<'a>>,
    /// The VMM's pagemap, lent last.
    pub pagemap: Option<BorrowedFd<'a>>,
}

impl RestoreRequest<'_> {
    /// Checks that each option has what it requires.
    pub fn check(&self) -> Result<()> {
        let private = self.mode == MemoryRestoreMode::CopyOnWrite;
        if self.chained && self.pagemap.is_none() {
            return refuse("a chained memory needs the VMM's pagemap");
        }
        if self.pagemap.is_some() && !private {
            return refuse("a pagemap needs a copy-on-write restore");
        }
        if self.runs.is_some() && !private {
            return refuse("memory runs need a copy-on-write restore");
        }
        match (self.run_table.is_some(), self.layers.is_empty()) {
            (true, false) if !private => {
                return refuse("memory layers need a copy-on-write restore");
            }
            (true, true) => return refuse("a run table and no layer"),
            (false, false) => return refuse("memory layers and no run table"),
            _ => {}
        }
        if self.nics.iter().any(|nic| nic.queues.is_empty()) {
            return refuse("a NIC with no TAP queue");
        }
        Ok(())
    }

    /// The request's body.
    pub fn body(&self) -> RestoreBody {
        let layers = u32::try_from(self.layers.len()).unwrap_or(u32::MAX);
        RestoreBody {
            source_url: file_url(&self.source),
            memory_restore_mode: self.mode,
            resume: false,
            memory_chained: self.chained,
            memory_runs: self.runs.as_ref().map(|runs| runs.runs().to_vec()),
            net_fds: self
                .nics
                .iter()
                .map(|nic| RestoredNet {
                    id: nic.id.clone(),
                    num_fds: u32::try_from(nic.queues.len()).unwrap_or(u32::MAX),
                })
                .collect(),
            net_queues_owned: !self.nics.is_empty(),
            clock_continues: self.clock_continues,
            irq_routes_at_once: true,
            memory_layers: (self.run_table.is_some()).then_some(layers),
            pagemap: self.pagemap.is_some(),
        }
    }

    /// The descriptors in the order the VMM takes them: each NIC's queues, the run table, the
    /// layers newest first, the pagemap last.
    pub fn descriptors(&self) -> Vec<BorrowedFd<'_>> {
        let mut out: Vec<BorrowedFd<'_>> = Vec::new();
        for nic in &self.nics {
            out.extend(nic.queues.iter().copied());
        }
        out.extend(self.run_table);
        out.extend(self.layers.iter().copied());
        out.extend(self.pagemap);
        out
    }
}

/// A `file://` URL of a directory.
pub fn file_url(dir: &Path) -> String {
    format!("file://{}", dir.display())
}

/// Whether a checkpoint file is staged by link: everything but the manifest, `config.json`
/// (rewritten), the drive files and their indexes (this node lays out its own chain), and a
/// temporary file.
pub fn staged_by_link(name: &str) -> bool {
    !(name == SANDBOX_MANIFEST_FILE
        || name == CONFIG_FILE
        || name.starts_with("drive-")
        || name.starts_with('.')
        || name.ends_with(".cow")
        || name.ends_with(".img")
        || name.ends_with(".index")
        || name.ends_with(".tmp"))
}

/// What `config.json` becomes for this VM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigRewrite {
    /// This VMM's own vsock socket.
    pub vsock_socket: PathBuf,
    /// A desktop guest's framebuffer file, and where its pointers' sockets are made.
    pub desktop: Option<DesktopDevices>,
    /// This node's CPU profile file of the VM's template, where one applies.
    pub cpu_profile: Option<PathBuf>,
    /// Every drive of this VM, as this node lays it out.
    pub disks: Vec<DiskConfig>,
    /// Every pmem device of this VM, at this node's file of its image: its decoded copy or the
    /// device that serves it. The checkpoint names the files of the node that captured it.
    pub pmem: Vec<PmemConfig>,
    /// Each NIC of this VM.
    pub nics: Vec<NicRewrite>,
}

/// What a restored NIC becomes for this VM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NicRewrite {
    /// The NIC's ID.
    pub id: String,
    /// Its egress limiter.
    pub limiter: RateLimiterConfig,
    /// The TAP queues the restore lends it, each as one descriptor.
    pub queues: usize,
}

fn object<'v>(value: &'v mut Value, what: &str) -> Result<&'v mut Map<String, Value>> {
    match value.as_object_mut() {
        Some(map) => Ok(map),
        None => refuse(format!("the checkpoint's {what} is not an object")),
    }
}

fn set_limiter(entry: &mut Map<String, Value>, limiter: &Option<RateLimiterConfig>) -> Result<()> {
    match limiter {
        Some(limiter) if !limiter.is_empty() => {
            let value = serde_json::to_value(limiter)
                .map_err(|error| DriverError::unsupported(OPERATION, error.to_string()))?;
            entry.insert("rate_limiter_config".to_string(), value);
        }
        _ => {
            entry.remove("rate_limiter_config");
        }
    }
    Ok(())
}

impl ConfigRewrite {
    /// Rewrites a checkpoint's configuration for this VM: no filesystem (they are added after the
    /// restore), this VMM's sockets, this node's profile (a checkpoint and a node that disagree on
    /// having one refuse), each pmem device at this node's file once its size is checked, each
    /// drive at this node's path once its saved engine is checked, and the limits of the root,
    /// each writable disk and each NIC written whole.
    pub fn apply(&self, config: &mut Value) -> Result<()> {
        let root = object(config, "configuration")?;
        root.insert("fs".to_string(), Value::Array(Vec::new()));
        if let Some(vsock) = root.get_mut("vsock").filter(|v| !v.is_null()) {
            object(vsock, "vsock")?.insert(
                "socket".to_string(),
                Value::String(self.vsock_socket.display().to_string()),
            );
        } else {
            return refuse("the checkpoint has no vsock device");
        }
        self.rewrite_desktop(root)?;
        let Some(cpus) = root.get_mut("cpus") else {
            return refuse("the checkpoint has no vCPU configuration");
        };
        let cpus = object(cpus, "vCPU configuration")?;
        let saved_profile = saved_profile(cpus.get("profile"))?;
        match (&self.cpu_profile, saved_profile) {
            (Some(profile), true) => {
                cpus.insert("profile".to_string(), profile_value(profile));
            }
            (None, false) => {}
            (Some(_), false) => {
                return refuse("the checkpoint has no CPU profile and this node applies one");
            }
            (None, true) => {
                return refuse("the checkpoint has a CPU profile and this node applies none");
            }
        }
        self.rewrite_pmem(root)?;
        self.rewrite_disks(root)?;
        self.rewrite_nets(root)
    }

    /// Points a desktop guest's display at this VM's framebuffer and each pointer, by its kind, at
    /// its own socket. A checkpoint and a VM that disagree on having them refuse: the VMM would
    /// else open the files of the VM that was captured.
    fn rewrite_desktop(&self, root: &mut Map<String, Value>) -> Result<()> {
        let has_display = root
            .get("display")
            .is_some_and(|display| !display.is_null());
        let has_inputs = match root.get("input") {
            None | Some(Value::Null) => false,
            Some(Value::Array(inputs)) => !inputs.is_empty(),
            Some(_) => return refuse("the checkpoint's pointers are not a list"),
        };
        let Some(desktop) = &self.desktop else {
            if has_display || has_inputs {
                return refuse("the checkpoint has a desktop and this node gives this VM none");
            }
            return Ok(());
        };
        let Some(display) = root.get_mut("display").filter(|display| !display.is_null()) else {
            return refuse("the checkpoint has no display and this VM one");
        };
        object(display, "display")?.insert(
            "path".to_string(),
            Value::String(desktop.framebuffer.display().to_string()),
        );
        let ours = desktop.inputs();
        let Some(Value::Array(inputs)) = root.get_mut("input") else {
            return refuse("the checkpoint has no pointers and this VM two");
        };
        if inputs.len() != ours.len() {
            return refuse(format!(
                "the checkpoint has {} pointers and this VM {}",
                inputs.len(),
                ours.len()
            ));
        }
        for (saved, own) in inputs.iter_mut().zip(ours) {
            let saved = object(saved, "pointer")?;
            let kind = serde_json::to_value(own.kind)
                .map_err(|error| DriverError::unsupported(OPERATION, error.to_string()))?;
            if saved.get("kind") != Some(&kind) {
                return refuse(format!(
                    "the checkpoint has another pointer where this VM has a {}",
                    kind.as_str().unwrap_or_default()
                ));
            }
            saved.insert(
                "socket".to_string(),
                Value::String(own.socket.display().to_string()),
            );
        }
        Ok(())
    }

    /// Points each saved pmem device at this node's file of its image. A device is matched by its
    /// ID; one of another size, or one that is not a read-only lower, is not this VM's.
    fn rewrite_pmem(&self, root: &mut Map<String, Value>) -> Result<()> {
        let saved = match root.get_mut("pmem") {
            Some(Value::Array(pmem)) => pmem,
            None | Some(Value::Null) if self.pmem.is_empty() => return Ok(()),
            None | Some(Value::Null) => {
                return refuse(format!(
                    "the checkpoint has no pmem device and this VM {}",
                    self.pmem.len()
                ));
            }
            _ => return refuse("the checkpoint's pmem devices are not a list"),
        };
        if saved.len() != self.pmem.len() {
            return refuse(format!(
                "the checkpoint has {} pmem devices and this VM {}",
                saved.len(),
                self.pmem.len()
            ));
        }
        for entry in saved.iter_mut() {
            let entry = object(entry, "pmem device")?;
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let not_this_vm = || {
                refuse(format!(
                    "the checkpoint's pmem device `{id}` is not this VM's"
                ))
            };
            let Some(device) = self.pmem.iter().find(|device| device.id == id) else {
                return not_this_vm();
            };
            let size = entry.get("size").and_then(Value::as_u64);
            let read_only = entry.get("discard_writes").and_then(Value::as_bool);
            if size != Some(device.size) || read_only != Some(true) || !device.discard_writes {
                return not_this_vm();
            }
            entry.insert(
                "file".to_string(),
                Value::String(device.file.display().to_string()),
            );
        }
        Ok(())
    }

    fn rewrite_disks(&self, root: &mut Map<String, Value>) -> Result<()> {
        let saved = match root.get_mut("disks") {
            Some(Value::Array(disks)) => disks,
            None | Some(Value::Null) if self.disks.is_empty() => return Ok(()),
            _ => return refuse("the checkpoint's drives are not a list"),
        };
        if saved.len() != self.disks.len() {
            return refuse(format!(
                "the checkpoint has {} drives and this VM {}",
                saved.len(),
                self.disks.len()
            ));
        }
        for entry in saved.iter_mut() {
            let entry = object(entry, "drive")?;
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let Some(disk) = self.disks.iter().find(|disk| disk.id == id) else {
                return refuse(format!("the checkpoint's drive `{id}` is not this VM's"));
            };
            let saved_engine = entry
                .get("image_type")
                .cloned()
                .and_then(|value| serde_json::from_value::<ImageType>(value).ok())
                .unwrap_or(ImageType::Raw);
            if saved_engine != disk.image_type {
                return refuse(format!(
                    "the checkpoint's drive `{id}` was saved under {saved_engine:?}, not {:?}",
                    disk.image_type
                ));
            }
            entry.insert(
                "path".to_string(),
                Value::String(disk.path.display().to_string()),
            );
            entry.insert(
                "image_type".to_string(),
                serde_json::to_value(disk.image_type)
                    .map_err(|error| DriverError::unsupported(OPERATION, error.to_string()))?,
            );
            entry.insert("direct".to_string(), Value::Bool(disk.direct));
            entry.insert("backing_files".to_string(), Value::Bool(disk.backing_files));
            set_limiter(entry, &disk.rate_limiter_config)?;
        }
        Ok(())
    }

    fn rewrite_nets(&self, root: &mut Map<String, Value>) -> Result<()> {
        let saved = match root.get_mut("net") {
            Some(Value::Array(nets)) => nets,
            None | Some(Value::Null) if self.nics.is_empty() => return Ok(()),
            _ => return refuse("the checkpoint's NICs are not a list"),
        };
        if saved.len() != self.nics.len() {
            return refuse(format!(
                "the checkpoint has {} NICs and this VM {}",
                saved.len(),
                self.nics.len()
            ));
        }
        for entry in saved.iter_mut() {
            let entry = object(entry, "NIC")?;
            let id = entry
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let Some(nic) = self.nics.iter().find(|nic| nic.id == id) else {
                return refuse(format!("the checkpoint's NIC `{id}` is not this VM's"));
            };
            // The NIC takes the descriptors the restore lends: one placeholder for each, which
            // the VMM fills with the lent queues in turn. A TAP named by path would be opened
            // in the jail, which refuses it.
            entry.remove("tap");
            entry.insert(
                "fds".to_string(),
                Value::Array(vec![Value::from(-1); nic.queues]),
            );
            let limiter = &nic.limiter;
            let limited = !limiter.is_empty();
            set_limiter(entry, &Some(*limiter))?;
            entry.insert("tx_rate_limit_only".to_string(), Value::Bool(limited));
        }
        Ok(())
    }
}

/// Where a restore's memory comes from, as staged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagedMemory<'a> {
    /// The checkpoint's own memory file.
    Checkpoint,
    /// Another file (a local image, a layered memory's base), linked read-only as
    /// `memory-ranges`; a memory device's node is named there by a symbolic link.
    Linked(&'a Path),
    /// A memory device, made a node of its own as `memory-ranges` (where the jail lets the VMM
    /// ask its size), readable by the restoring VMM's own group alone (`0440`, user 0's).
    Device(&'a Path, u32),
}

/// Lets the restoring VMM read each file of the staged checkpoint `dir` that came from the
/// checkpoint: every VMM's `group` (where one is given) reads it, and its owner writes it only
/// where it wrote it before, so a sealed file keeps no write bit. A memory file linked from
/// elsewhere keeps its own owner and mode.
pub fn share_staged(dir: &Path, memory: StagedMemory<'_>, group: Option<u32>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file()
            || (entry.file_name() == MEMORY_FILE && memory != StagedMemory::Checkpoint)
        {
            continue;
        }
        let path = entry.path();
        if let Some(gid) = group {
            std::os::unix::fs::lchown(&path, None, Some(gid))?;
        }
        let owner_writes = entry.metadata()?.permissions().mode() & 0o200;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o440 | owner_writes))?;
    }
    Ok(())
}

/// Stages `checkpoint` for this VM in `<delta_dir>/restore/` and answers its path. A staging that
/// fails removes what it made; one that finds `restore/` already there refuses.
pub fn stage(
    checkpoint: &Path,
    delta_dir: &Path,
    memory: StagedMemory<'_>,
    rewrite: &ConfigRewrite,
) -> Result<PathBuf> {
    let dir = delta_dir.join(RESTORE_DIR);
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return refuse(format!("{} is already there", dir.display()));
        }
        Err(error) => return Err(io_failed(error)),
    }
    match stage_into(checkpoint, &dir, memory, rewrite) {
        Ok(()) => Ok(dir),
        Err(error) => {
            let _ = fs::remove_dir_all(&dir);
            Err(error)
        }
    }
}

fn stage_into(
    checkpoint: &Path,
    dir: &Path,
    memory: StagedMemory<'_>,
    rewrite: &ConfigRewrite,
) -> Result<()> {
    let config_bytes = fs::read(checkpoint.join(CONFIG_FILE)).map_err(io_failed)?;
    let mut config: Value = serde_json::from_slice(&config_bytes).map_err(|error| {
        DriverError::unsupported(
            OPERATION,
            format!("the checkpoint's {CONFIG_FILE}: {error}"),
        )
    })?;
    rewrite.apply(&mut config)?;
    for entry in fs::read_dir(checkpoint).map_err(io_failed)? {
        let entry = entry.map_err(io_failed)?;
        let name = entry.file_name();
        let Some(text) = name.to_str() else {
            continue;
        };
        if !staged_by_link(text) || !entry.file_type().map_err(io_failed)?.is_file() {
            continue;
        }
        if text == MEMORY_FILE && memory != StagedMemory::Checkpoint {
            continue;
        }
        link(&entry.path(), &dir.join(text))?;
    }
    let to = dir.join(MEMORY_FILE);
    match memory {
        StagedMemory::Checkpoint => {}
        StagedMemory::Linked(path) => match device_number(path).map_err(io_failed)? {
            // A device node is named, not linked: a hard link of a node of `/dev` would cross
            // filesystems, and a node of the VM's own a jailed VMM is given instead.
            Some(_) => std::os::unix::fs::symlink(path, &to).map_err(io_failed)?,
            None => link(path, &to)?,
        },
        StagedMemory::Device(device, group) => {
            make_device_node(device, &to, Some(group)).map_err(|error| {
                DriverError::io(
                    OPERATION,
                    Disposition::NotApplied,
                    io::Error::new(
                        error.kind(),
                        format!("the memory device's node in the staged checkpoint: {error}"),
                    ),
                )
            })?;
        }
    }
    let bytes = serde_json::to_vec(&config)
        .map_err(|error| DriverError::unsupported(OPERATION, error.to_string()))?;
    write_atomically(&dir.join(CONFIG_FILE), &bytes).map_err(io_failed)
}

fn link(from: &Path, to: &Path) -> Result<()> {
    fs::hard_link(from, to).map_err(|error| {
        DriverError::io(
            OPERATION,
            Disposition::NotApplied,
            io::Error::new(
                error.kind(),
                format!(
                    "{} cannot be linked into the staged checkpoint: {error}",
                    from.display()
                ),
            ),
        )
    })
}

/// The device number of `path` where it is a block device.
fn device_number(path: &Path) -> io::Result<Option<u64>> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let meta = fs::metadata(path)?;
    Ok(meta.file_type().is_block_device().then(|| meta.rdev()))
}

/// Writes `bytes` to a temporary name beside `path` and renames it in place. No sync: the file
/// is read once by a VMM of this boot.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&temporary)?;
    let written = file.write_all(bytes);
    drop(file);
    if let Err(error) = written.and_then(|()| fs::rename(&temporary, path)) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

/// Removes a staging directory once its restore answered.
pub fn unstage(dir: &Path) {
    if let Err(error) = fs::remove_dir_all(dir)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(dir = %dir.display(), %error, "a staged checkpoint cannot be removed");
    }
}

/// The data extents of a memory file, for the driver crate's cache of data runs.
pub(crate) fn find_extents(file: &File, size: u64) -> Option<Vec<std::ops::Range<u64>>> {
    DataExtents::collect(file, 0..size).ok()
}

#[cfg(test)]
#[path = "restore.test.rs"]
mod tests;

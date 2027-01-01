//! Discovery and adoption.
//!
//! `discover` lists the backend's run directories under `vms/`, skips pool stock (a `pool.json`
//! with no `owner.json`), and reports each VM whose owner claim matches its process (pid, start
//! ticks, network namespace inode), each live API socket with no valid claim (for quarantine),
//! and each run directory whose VMM is gone (the node removes it and retires its leaf). `adopt`
//! checks the claim, the block engine and the tracking mode again.
//!
//! One directory never fails the rest, and none is called gone on a failed read: where a file of
//! it cannot be read, its VMM is gone only where the kernel says that its cgroup leaf holds no
//! process, and is in doubt otherwise. The look waits for no VMM: the leaf and `/proc` answer
//! without it, and the socket is asked whether something listens, not whether it accepts.
//!
//! The classification is pure over a [`HostView`]: the Linux view reads `/proc`; a test or the
//! simulated backend gives its own.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, SandboxId, TenantId};
use agentrun_vmm_ir::{IoEngine, MemoryState, OWNER_MANIFEST_FILE, OwnerKey, OwnerManifest};

use crate::endpoint::FileIdentity;
use snafu::ResultExt;

use crate::error::{AdoptionRefusedSnafu, DescriptionSnafu, DriverError, Result};
use crate::jail::cgroup::CgroupLeaf;
use crate::jail::run_dir::VMM_SUBDIR;
use crate::pool::{POOL_MARKER_FILE, PoolMarker};

/// What discovery reads of the host's processes and files.
pub trait HostView {
    /// A live process's start time in clock ticks; none where no such process runs.
    fn start_ticks(&self, pid: u32) -> Option<u64>;

    /// The device and inode of a live process's network namespace.
    fn process_netns(&self, pid: u32) -> Option<FileIdentity>;

    /// The user a live process runs as.
    fn process_uid(&self, pid: u32) -> Option<u32>;

    /// The device and inode of the file at a path.
    fn path_identity(&self, path: &Path) -> Option<FileIdentity> {
        FileIdentity::of_path(path).ok()
    }
}

/// Whether something is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    There,
    NotThere,
    /// The look failed: it tells neither.
    Unknown,
}

/// One run directory as discovery found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunDirEntry {
    pub backend_id: BackendId,
    pub dir: PathBuf,
    /// The owner manifest's bytes, where the file exists.
    pub owner: Option<Vec<u8>>,
    /// The pool marker's bytes, where the file exists.
    pub pool_marker: Option<Vec<u8>>,
    /// Why one of the two files could not be read, where it could not.
    pub unread: Option<String>,
    /// Whether something listens on the VMM's API socket.
    pub api_socket: Presence,
    /// Whether a process is in the VMM's cgroup leaf.
    pub process: Presence,
}

impl RunDirEntry {
    /// Whether the kernel says that no VMM of this directory is left.
    fn is_empty(&self) -> bool {
        match self.process {
            Presence::NotThere => self.api_socket != Presence::There,
            Presence::There => false,
            Presence::Unknown => self.unread.is_none() && self.api_socket == Presence::NotThere,
        }
    }
}

/// A VM whose owner claim matches its process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredVm {
    pub backend_id: BackendId,
    pub run_dir: PathBuf,
    pub manifest: OwnerManifest,
}

/// Why a live VMM has no owner the node can trust.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnownedReason {
    /// No owner manifest and no pool marker: a start that was cut off before it named its VMM.
    NoManifest,
    /// A file of its run directory could not be read, or the look at its process failed: nothing
    /// is proved of it, and it is looked at again.
    InDoubt(String),
    /// The manifest does not decode.
    ManifestUnreadable(String),
    /// The manifest names another backend ID than its directory.
    ManifestElsewhere,
    /// The claim does not verify against the node's key.
    ClaimDoesNotVerify,
    /// The live process is not the manifest's (pid reused, or another start time).
    ProcessMismatch,
    /// The process runs in another network namespace than the manifest's.
    NamespaceMismatch,
}

/// A live VMM the node quarantines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnownedVmm {
    pub backend_id: BackendId,
    pub run_dir: PathBuf,
    pub reason: UnownedReason,
}

/// A run directory whose VMM is gone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoneVm {
    pub backend_id: BackendId,
    pub run_dir: PathBuf,
}

/// A pooled process a previous control process left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolLeftover {
    pub backend_id: BackendId,
    pub run_dir: PathBuf,
    /// The marker, where it decodes.
    pub marker: Option<PoolMarker>,
}

/// What `discover` found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Discovery {
    pub owned: Vec<DiscoveredVm>,
    pub unowned: Vec<UnownedVmm>,
    pub gone: Vec<GoneVm>,
    pub pool_leftovers: Vec<PoolLeftover>,
}

/// Classifies run directories. Two live VMMs that claim one backend ID refuse the start.
pub fn classify(
    entries: Vec<RunDirEntry>,
    key: &OwnerKey,
    host: &dyn HostView,
) -> Result<Discovery> {
    let mut found = Discovery::default();
    for entry in entries {
        classify_one(entry, key, host, &mut found);
    }
    let mut seen: HashMap<BackendId, &Path> = HashMap::new();
    for vm in &found.owned {
        if let Some(other) = seen.insert(vm.manifest.backend_id, &vm.run_dir) {
            return Err(DriverError::failed(
                "discover",
                Disposition::NotApplied,
                format!(
                    "two live VMMs claim {}: {} and {}",
                    vm.manifest.backend_id,
                    other.display(),
                    vm.run_dir.display()
                ),
            ));
        }
    }
    Ok(found)
}

fn classify_one(entry: RunDirEntry, key: &OwnerKey, host: &dyn HostView, found: &mut Discovery) {
    let empty = entry.is_empty();
    let RunDirEntry {
        backend_id,
        dir,
        owner,
        pool_marker,
        unread,
        api_socket,
        process,
    } = entry;
    let unowned = |reason| UnownedVmm {
        backend_id,
        run_dir: dir.clone(),
        reason,
    };
    let gone = || GoneVm {
        backend_id,
        run_dir: dir.clone(),
    };
    if let Some(reason) = unread {
        if empty {
            found.gone.push(gone());
        } else {
            found.unowned.push(unowned(UnownedReason::InDoubt(reason)));
        }
        return;
    }
    let Some(owner) = owner else {
        if let Some(marker) = pool_marker {
            found.pool_leftovers.push(PoolLeftover {
                backend_id,
                run_dir: dir.clone(),
                marker: serde_json::from_slice(&marker).ok(),
            });
        } else if empty {
            found.gone.push(gone());
        } else if process == Presence::There || api_socket == Presence::There {
            found.unowned.push(unowned(UnownedReason::NoManifest));
        } else {
            let reason = "whether its VMM runs is not known".to_owned();
            found.unowned.push(unowned(UnownedReason::InDoubt(reason)));
        }
        return;
    };
    let manifest = match OwnerManifest::decode(&owner) {
        Ok(manifest) => manifest,
        Err(error) => {
            if empty {
                found.gone.push(gone());
            } else {
                found
                    .unowned
                    .push(unowned(UnownedReason::ManifestUnreadable(
                        error.to_string(),
                    )));
            }
            return;
        }
    };
    let process_live = host.start_ticks(manifest.pid) == Some(manifest.process_start_ticks);
    let live = process_live || !empty;
    let reason = if manifest.backend_id != backend_id {
        Some(UnownedReason::ManifestElsewhere)
    } else if manifest.owner_lease.verify(key).is_err() {
        Some(UnownedReason::ClaimDoesNotVerify)
    } else if !process_live {
        Some(UnownedReason::ProcessMismatch)
    } else if !same_namespace(&manifest, host) {
        Some(UnownedReason::NamespaceMismatch)
    } else {
        None
    };
    match reason {
        None => found.owned.push(DiscoveredVm {
            backend_id,
            run_dir: dir,
            manifest,
        }),
        Some(reason) if live => found.unowned.push(unowned(reason)),
        Some(_) => found.gone.push(gone()),
    }
}

fn same_namespace(manifest: &OwnerManifest, host: &dyn HostView) -> bool {
    match (
        host.process_netns(manifest.pid),
        host.path_identity(manifest.netns_path.as_path()),
    ) {
        (Some(process), Some(path)) => process == path,
        _ => false,
    }
}

/// What a row expects of the VMM it adopts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdoptionExpectation {
    pub sandbox_id: SandboxId,
    pub tenant: Option<TenantId>,
    /// The row's execution generation.
    pub generation: u64,
    /// Firecracker: the node's block engine.
    pub io_engine: Option<IoEngine>,
    /// Firecracker: the node's dirty-page tracking (forced for a layered memory).
    pub track_dirty_pages: Option<bool>,
    /// Cloud Hypervisor: the VMM account the process must run as.
    pub vmm_uid: Option<u32>,
    /// The VMM is bound to be ended: one that does not answer its API is bound all the same.
    pub to_end: bool,
}

/// Checks a discovered VM again before a handle is bound to it: the claim verifies and names the
/// row's sandbox, tenant and execution generation, the process still matches, and the block
/// engine, the tracking mode and the account are the node's.
pub fn check_adoption(
    found: &DiscoveredVm,
    key: &OwnerKey,
    expect: &AdoptionExpectation,
    host: &dyn HostView,
) -> Result<()> {
    let manifest = &found.manifest;
    let refuse = |reason: &str| -> Result<()> {
        AdoptionRefusedSnafu {
            backend_id: found.backend_id.to_string(),
            reason: reason.to_string(),
        }
        .fail()
    };
    if manifest.owner_lease.verify(key).is_err() {
        return refuse("the owner claim does not verify");
    }
    if !manifest
        .owner_lease
        .names_run(expect.sandbox_id, expect.tenant, expect.generation)
    {
        return refuse("the claim names another sandbox, tenant or execution generation");
    }
    if host.start_ticks(manifest.pid) != Some(manifest.process_start_ticks) {
        return refuse("the process is not the manifest's");
    }
    if !same_namespace(manifest, host) {
        return refuse("the process runs in another network namespace");
    }
    if let Some(engine) = expect.io_engine
        && manifest.io_engine != Some(engine)
    {
        return refuse("the block engine is not the node's");
    }
    let layered = matches!(manifest.memory, MemoryState::Layered { .. });
    let tracking = expect.track_dirty_pages.map(|t| t || layered);
    if let Some(tracking) = tracking
        && manifest.track_dirty_pages != Some(tracking)
    {
        return refuse("the dirty-page tracking is not the node's");
    }
    if let Some(uid) = expect.vmm_uid
        && host.process_uid(manifest.pid) != Some(uid)
    {
        return refuse("the process does not run as its VMM account");
    }
    Ok(())
}

/// Lists the run directories under `vms_dir` whose names are backend IDs. `api_socket` is the
/// name of the VMM's API socket in its run directory, `process` whether the VMM's cgroup leaf
/// holds a process. Only the listing itself can fail.
pub fn scan_run_dirs(
    vms_dir: &Path,
    api_socket: &str,
    process: &dyn Fn(BackendId) -> Presence,
) -> io::Result<Vec<RunDirEntry>> {
    let mut entries = Vec::new();
    let listing = match fs::read_dir(vms_dir) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(entries),
        Err(error) => return Err(error),
    };
    for item in listing {
        let item = item?;
        let Some(backend_id) = item
            .file_name()
            .to_str()
            .and_then(|name| BackendId::parse(name).ok())
        else {
            continue;
        };
        // A listing that tells no type leaves it to the files in it.
        if item.file_type().is_ok_and(|kind| !kind.is_dir()) {
            continue;
        }
        let dir = item.path();
        // The marker first: a start writes the manifest before it removes the marker, so a VMM
        // that passes from one to the other meanwhile is seen with one of them at least.
        let mut unread = None;
        let mut read = |file: &str| {
            read_if_present(&dir.join(file)).unwrap_or_else(|error| {
                unread.get_or_insert_with(|| format!("{file}: {error}"));
                None
            })
        };
        let pool_marker = read(POOL_MARKER_FILE);
        let owner = read(OWNER_MANIFEST_FILE);
        // Until its load is done a VMM's socket stands in the directory that it alone writes.
        let api_socket = match listens(&dir.join(api_socket)) {
            Presence::NotThere => listens(&dir.join(VMM_SUBDIR).join(api_socket)),
            seen => seen,
        };
        entries.push(RunDirEntry {
            backend_id,
            owner,
            pool_marker,
            unread,
            api_socket,
            process: process(backend_id),
            dir,
        });
    }
    entries.sort_by_key(|entry| entry.backend_id);
    Ok(entries)
}

/// Whether something listens on the Unix socket at `path`. A connection that would have to wait
/// is one to a listener whose queue is full.
fn listens(path: &Path) -> Presence {
    use rustix::io::Errno;
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, connect, socket};
    let connected = SocketAddrUnix::new(path).and_then(|address| {
        let socket = socket(AddressFamily::UNIX, SocketType::STREAM, None)?;
        rustix::io::ioctl_fionbio(&socket, true)?;
        connect(&socket, &address)
    });
    match connected {
        Ok(()) | Err(Errno::AGAIN | Errno::INPROGRESS) => Presence::There,
        Err(Errno::NOENT | Errno::NOTDIR | Errno::CONNREFUSED | Errno::NOTSOCK) => {
            Presence::NotThere
        }
        Err(_) => Presence::Unknown,
    }
}

fn read_if_present(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Ends the VMM of a start that was cut off before it named it: every process of `leaf`, then
/// the run directory. No later start can adopt a process that no file names. The files are looked
/// at again first: a manifest or a marker that stands, or that cannot be looked at, keeps the VMM.
/// `leaf` stays for its keeper to retire.
pub fn end_nameless(leaf: &CgroupLeaf, run_dir: &Path, within: Duration) -> Result<()> {
    const OPERATION: &str = "end a VMM that no file names";
    let failed = |error| DriverError::io(OPERATION, Disposition::NotApplied, error);
    for file in [POOL_MARKER_FILE, OWNER_MANIFEST_FILE] {
        match fs::symlink_metadata(run_dir.join(file)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(failed(error)),
            Ok(_) => {
                return Err(DriverError::failed(
                    OPERATION,
                    Disposition::NotApplied,
                    format!("{} has its {file}", run_dir.display()),
                ));
            }
        }
    }
    if leaf.process() != Presence::NotThere {
        leaf.kill().map_err(failed)?;
        let until = Instant::now() + within;
        while leaf.process() != Presence::NotThere {
            if Instant::now() >= until {
                return Err(DriverError::failed(
                    OPERATION,
                    Disposition::Indeterminate,
                    format!(
                        "a process of {} outlives its SIGKILL",
                        leaf.path().display()
                    ),
                ));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    remove_run_dir(run_dir).map_err(failed)
}

/// Writes an owner manifest into a run directory: a temporary file of mode 0600, renamed into
/// place. No sync: a host reset ends every VMM the manifest could name.
pub fn write_owner_manifest(run_dir: &Path, manifest: &OwnerManifest) -> Result<()> {
    let bytes = manifest.encode().context(DescriptionSnafu {
        operation: "the owner manifest",
    })?;
    let temporary = run_dir.join(format!("{OWNER_MANIFEST_FILE}.tmp"));
    let write = || -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        fs::rename(&temporary, run_dir.join(OWNER_MANIFEST_FILE))
    };
    write().map_err(|error| DriverError::io("the owner manifest", Disposition::NotApplied, error))
}

/// Removes the run directory of a VM whose VMM is gone, and the framebuffer its link names with
/// the VM's display directory: they are the run's, outside the directory, and the file holds its
/// memory until it goes. What is already gone is no failure.
pub fn remove_run_dir(run_dir: &Path) -> io::Result<()> {
    let display = match fs::read_link(run_dir.join(crate::jail::run_dir::FRAMEBUFFER_LINK)) {
        Ok(target) => remove_display(&target, run_dir),
        Err(_) => Ok(()),
    };
    gone(fs::remove_dir_all(run_dir))?;
    display
}

/// Removes the framebuffer `file` and the directory it lies in, where that is the VM's own: the
/// one of the run directory's name.
fn remove_display(file: &Path, run_dir: &Path) -> io::Result<()> {
    gone(fs::remove_file(file))?;
    match file.parent() {
        Some(dir) if dir.file_name() == run_dir.file_name() => gone(fs::remove_dir(dir)),
        _ => Ok(()),
    }
}

/// The outcome of a removal, where nothing left to remove is one.
fn gone(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// The start time, in clock ticks, of a `/proc/<pid>/stat` line: field 22, counted after the
/// command name, which may itself hold spaces and parentheses.
pub fn parse_start_ticks(stat: &str) -> Option<u64> {
    let after = &stat[stat.rfind(')')? + 1..];
    // Field 3 (the state) is the first after the command; the start time is field 22.
    after.split_ascii_whitespace().nth(22 - 3)?.parse().ok()
}

/// The real user of a `/proc/<pid>/status` text.
pub fn parse_status_uid(status: &str) -> Option<u32> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_ascii_whitespace()
        .next()?
        .parse()
        .ok()
}

/// The host as `/proc` shows it.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcFs;

#[cfg(target_os = "linux")]
impl HostView for ProcFs {
    fn start_ticks(&self, pid: u32) -> Option<u64> {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        parse_start_ticks(&stat)
    }

    fn process_netns(&self, pid: u32) -> Option<FileIdentity> {
        FileIdentity::of_path(Path::new(&format!("/proc/{pid}/ns/net"))).ok()
    }

    fn process_uid(&self, pid: u32) -> Option<u32> {
        let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        parse_status_uid(&status)
    }
}

#[cfg(test)]
#[path = "discovery.test.rs"]
mod tests;

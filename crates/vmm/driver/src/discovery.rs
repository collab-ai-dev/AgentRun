//! Discovery and adoption.
//!
//! `discover` lists the backend's run directories under `vms/`, skips pool stock (a `pool.json`
//! with no `owner.json`), and reports each VM whose owner claim matches its process (pid, start
//! ticks, network namespace inode), each live API socket with no valid claim (for quarantine),
//! and each run directory whose VMM is gone (the node removes it and retires its leaf). `adopt`
//! checks the claim, the block engine and the tracking mode again.
//!
//! The classification is pure over a [`HostView`]: the Linux view reads `/proc`; a test or the
//! simulated backend gives its own.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, SandboxId, TenantId};
use agentrun_vmm_ir::{IoEngine, MemoryState, OWNER_MANIFEST_FILE, OwnerKey, OwnerManifest};

use crate::endpoint::FileIdentity;
use snafu::ResultExt;

use crate::error::{AdoptionRefusedSnafu, DescriptionSnafu, DriverError, Result};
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

/// One run directory as discovery found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunDirEntry {
    pub backend_id: BackendId,
    pub dir: PathBuf,
    /// The owner manifest's bytes, where the file exists.
    pub owner: Option<Vec<u8>>,
    /// The pool marker's bytes, where the file exists.
    pub pool_marker: Option<Vec<u8>>,
    /// Whether the VMM's API socket accepts a connection.
    pub api_socket_live: bool,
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
    /// No owner manifest and no pool marker.
    NoManifest,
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
    let RunDirEntry {
        backend_id,
        dir,
        owner,
        pool_marker,
        api_socket_live,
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
    let Some(owner) = owner else {
        if let Some(marker) = pool_marker {
            found.pool_leftovers.push(PoolLeftover {
                backend_id,
                run_dir: dir.clone(),
                marker: serde_json::from_slice(&marker).ok(),
            });
        } else if api_socket_live {
            found.unowned.push(unowned(UnownedReason::NoManifest));
        } else {
            found.gone.push(gone());
        }
        return;
    };
    let manifest = match OwnerManifest::decode(&owner) {
        Ok(manifest) => manifest,
        Err(error) => {
            if api_socket_live {
                found
                    .unowned
                    .push(unowned(UnownedReason::ManifestUnreadable(
                        error.to_string(),
                    )));
            } else {
                found.gone.push(gone());
            }
            return;
        }
    };
    let process_live = host.start_ticks(manifest.pid) == Some(manifest.process_start_ticks);
    let live = process_live || api_socket_live;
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
/// name of the VMM's API socket in its run directory.
pub fn scan_run_dirs(vms_dir: &Path, api_socket: &str) -> io::Result<Vec<RunDirEntry>> {
    let mut entries = Vec::new();
    let listing = match fs::read_dir(vms_dir) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(entries),
        Err(error) => return Err(error),
    };
    for item in listing {
        let item = item?;
        if !item.file_type()?.is_dir() {
            continue;
        }
        let Some(backend_id) = item
            .file_name()
            .to_str()
            .and_then(|name| BackendId::parse(name).ok())
        else {
            continue;
        };
        let dir = item.path();
        entries.push(RunDirEntry {
            backend_id,
            owner: read_if_present(&dir.join(OWNER_MANIFEST_FILE))?,
            pool_marker: read_if_present(&dir.join(POOL_MARKER_FILE))?,
            api_socket_live: UnixStream::connect(dir.join(api_socket)).is_ok(),
            dir,
        });
    }
    entries.sort_by_key(|entry| entry.backend_id);
    Ok(entries)
}

fn read_if_present(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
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

/// Removes the run directory of a VM whose VMM is gone, and the framebuffer its link names: the
/// file is the run's, outside the directory, and holds its memory until it goes. A framebuffer
/// already gone is no failure.
pub fn remove_run_dir(run_dir: &Path) -> io::Result<()> {
    let framebuffer = match fs::read_link(run_dir.join(crate::jail::run_dir::FRAMEBUFFER_LINK)) {
        Ok(target) => match fs::remove_file(&target) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        },
        Err(_) => Ok(()),
    };
    match fs::remove_dir_all(run_dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        other => other?,
    }
    framebuffer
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

//! The guest's storage mounts the node asks for after readiness: live filesystems over virtio-fs
//! (`mount_filesystems`, `unmount_filesystems`), scratch disks (`mount_block`, `unmount_block`),
//! live mounts over NFSv3 (`mount_nfs`, `unmount_nfs`), the toolkit mounts (`mount_toolkits`) and
//! the tree of exports (`mount_export`).
//!
//! - A live filesystem is mounted by its tag (`virtiofs`, `nodev`, `nosuid`, read-only where
//!   asked) once its device has appeared, waiting at most 10 s for it; one found mounted from its
//!   tag is kept. Its unmount is strict: a busy filesystem refuses, naming its holders.
//! - A live mount goes over the read-only placeholder at its path: an empty `tmpfs` where none
//!   is, then the export, `vers=3`, `hard`, `nolock`, `noacl`, `nosharecache`, `nodev`, `nosuid`,
//!   synchronous, read-only where asked, cached or not as the request says. A mount made at the
//!   request's generation is kept; one made at an earlier generation is from before a restore and
//!   is detached with `MNT_FORCE` and `MNT_DETACH` before it is mounted again; one strictly
//!   unmounted is mounted again over its placeholder.
//! - The toolkit mounts: the export server's tree of toolkit mounts once, read-only over NFSv3,
//!   at `/run/agentrun-storage/toolkits`, then each mount, a read-only bind for `ro` and for `rw`
//!   an overlay whose upper is on the root's disk (`index=off,metacopy=off,redirect_dir=nofollow,
//!   xino=off`), its upper's root given the attributes of the toolkit's root. A mount found in
//!   place is kept; nothing is detached, since a restored guest's handles stay valid on any node.
//! - The tree of exports, mounted at the export path over its placeholder at the first export,
//!   and each export's name looked up through it.
//! - A scratch disk mounted from its device (ext4 with `noinit_itable`), a fresh one's root given
//!   its owner and mode; its strict unmount names up to eight holders where the filesystem is
//!   busy, then flushes the device and parks the path under an empty read-only `tmpfs`, so a write
//!   in the gap fails with `EROFS`.
//!
//! - In a sentry guest every path a request names is a tenant path: its mount lands at its place
//!   in the tenant tree ([`Places`]), resolved within the tree, and a disk's owner is read from
//!   the tenant's `/etc/passwd` and given in the tenant's IDs. Before a strict unmount the
//!   sentry's copy of the mount is released ([`Release`]), so a tenant that holds a file of it
//!   keeps the unmount busy; a detach releases it detached.
//!
//! Every system call goes through [`MountSys`], so the decisions are tested anywhere and the
//! calls themselves on Linux alone.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::nfs::{
    EXPORT_TREE_CACHE, TOOLKIT_TREE_CACHE, live_options, nfs_data, nfs_source, tree_options,
};
use agentrun_guest_wire::operations::{
    BlockFilesystem, MountBlockRequest, MountBlockResponse, MountExportRequest,
    MountExportResponse, MountFilesystemsRequest, MountFilesystemsResponse, MountNfsRequest,
    MountNfsResponse, MountToolkitsRequest, MountToolkitsResponse, MountedFilesystem, NfsMount,
    PlaceNfsPlaceholdersRequest, PlaceNfsPlaceholdersResponse, ToolkitGuestMount,
    ToolkitGuestMountMode, UnmountBlockRequest, UnmountBlockResponse, UnmountFilesystemsRequest,
    UnmountFilesystemsResponse, UnmountNfsRequest, UnmountNfsResponse, WriteBackBlockRequest,
    WriteBackBlockResponse,
};
use parking_lot::Mutex;

use crate::mounts::{MountLine, parse_mountinfo};
use crate::placeholders::PLACEHOLDER_SOURCE;
use crate::within::Places;

mod write_back;

use write_back::WriteBacks;

/// Where the root's own disk is mounted, under the overlay the guest sees as its root.
pub use agentrun_guest_wire::boot::STORAGE_ROOT as ROOT_DISK_PATH;

/// Where the tree of toolkit mounts is mounted.
pub const TOOLKITS_TREE: &str = "/run/agentrun-storage/toolkits";
/// Where a writable toolkit mount's upper lives: on the root's disk.
pub const TOOLKIT_UPPERS: &str = "/run/agentrun-storage/root/toolkit-uppers";
/// Where the uppers live on a root that is a whole disk, with no storage mount.
pub const TOOLKIT_UPPERS_ON_ROOT: &str = "/var/lib/agentrun/toolkit-uppers";
/// The source the overlay of a writable toolkit mount names.
const TOOLKIT_SOURCE: &str = "agentrun-toolkit";
/// The source a parked scratch path's `tmpfs` names.
pub const PARKED_SOURCE: &str = "agentrun-parked";
/// The most holders a busy unmount names.
pub const MAX_HOLDERS: usize = 8;

/// The longest a live filesystem's mount waits for its device to appear.
pub const FILESYSTEM_TAG_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The overlay options of a writable toolkit mount: its upper a plain tree.
pub const TOOLKIT_OVERLAY: &str = "index=off,metacopy=off,redirect_dir=nofollow,xino=off";

/// The mount flags a mount takes beside its data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// `MS_RDONLY`.
    pub read_only: bool,
    /// `MS_NODEV`.
    pub nodev: bool,
    /// `MS_NOSUID`.
    pub nosuid: bool,
    /// `MS_NOEXEC`.
    pub noexec: bool,
    /// `MS_SYNCHRONOUS`.
    pub synchronous: bool,
    /// `MS_NOATIME`; false leaves the kernel's `relatime`.
    pub noatime: bool,
}

/// A directory's mode, owner and group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attributes {
    /// Permission bits.
    pub mode: u32,
    /// Owner.
    pub uid: u32,
    /// Group.
    pub gid: u32,
}

/// The system calls the storage mounts make.
pub trait MountSys: Send + Sync {
    /// The mount table (`/proc/self/mountinfo`).
    fn mountinfo(&self) -> io::Result<String>;
    /// `mount(2)`.
    fn mount(
        &self,
        source: &str,
        target: &str,
        fstype: &str,
        flags: Flags,
        data: &str,
    ) -> io::Result<()>;
    /// A bind mount of `source` at `target`, read-only where asked.
    fn bind(&self, source: &str, target: &str, read_only: bool) -> io::Result<()>;
    /// `umount2(2)`: strict, or forced and detached.
    fn unmount(&self, target: &str, force_detach: bool) -> io::Result<()>;
    /// Makes a directory and its parents.
    fn make_dir(&self, path: &str) -> io::Result<()>;
    /// A directory's attributes.
    fn attributes(&self, path: &str) -> io::Result<Attributes>;
    /// Sets a directory's mode, and its owner where given.
    fn set_attributes(
        &self,
        path: &str,
        mode: Option<u32>,
        owner: Option<(u32, u32)>,
    ) -> io::Result<()>;
    /// Looks a path up: an error where it is not there, or where nobody can tell.
    fn lookup(&self, path: &str) -> io::Result<()>;
    /// Renames a directory within its filesystem.
    fn rename(&self, from: &str, to: &str) -> io::Result<()>;
    /// Flushes a block device's dirty data.
    fn flush_device(&self, device: &str) -> io::Result<()>;
    /// Writes back the filesystem mounted at `path`, where it is the one of `device`: `syncfs`
    /// on the path's own descriptor, which may block for as long as the disk is slow. False
    /// where another filesystem is mounted there, and nothing was written back.
    fn write_back(&self, path: &str, device: &str) -> io::Result<bool>;
    /// Up to [`MAX_HOLDERS`] processes that hold something under `path`.
    fn holders(&self, path: &str) -> Vec<String>;
    /// A text file of the image (`/etc/passwd`).
    fn read_text(&self, path: &str) -> io::Result<String>;
}

/// Runs `work` and adds what it took to `spent`.
fn timed<T>(spent: &mut Duration, work: impl FnOnce() -> T) -> T {
    let begun = Instant::now();
    let done = work();
    *spent += begun.elapsed();
    done
}

fn micros(spent: Duration) -> u64 {
    u64::try_from(spent.as_micros()).unwrap_or(u64::MAX)
}

/// A live mount the agent made.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Live {
    generation: u64,
    path: String,
    /// Where it was mounted from, and how.
    from: Origin,
    mounted: bool,
    /// The guest was restored since: the server is gone, and another sandbox may run in this
    /// memory now, whose generations count from the start.
    stale: bool,
}

/// What one live mount is mounted from, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Origin {
    server: IpAddr,
    port: u16,
    read_only: bool,
    options: String,
}

impl Origin {
    /// Mounts it at `at`.
    fn mount(&self, sys: &dyn MountSys, at: &str) -> io::Result<()> {
        let flags = Flags {
            read_only: self.read_only,
            nodev: true,
            nosuid: true,
            noexec: false,
            synchronous: true,
            noatime: false,
        };
        let data = nfs_data(self.server, self.port, &self.options);
        sys.mount(&nfs_source(self.server, "/"), at, "nfs", flags, &data)
    }
}

impl std::fmt::Display for Origin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let access = if self.read_only { "ro" } else { "rw" };
        write!(f, "{}:{} {access},{}", self.server, self.port, self.options)
    }
}

/// The longest a cached live mount may keep an attribute, in seconds.
const CACHE_SECS_MAX: u32 = 3_600;

/// How long an unmount of a disk waits for the write-backs of that disk before it answers
/// that the disk is busy: a write-back that hangs in a slow disk must not hold a capture.
pub const WRITE_BACK_UNMOUNT_WAIT: Duration = Duration::from_secs(10);

/// A scratch disk the agent mounted.
#[derive(Clone, Debug)]
struct Block {
    device: String,
    path: String,
    mounted: bool,
    /// The write-backs of this mount of it.
    backs: Arc<WriteBacks>,
}

/// Why the sentry's copy of a mount was not released.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Released {
    /// A tenant holds a file of it: the processes that hold it, as `<pid> (<command>)`.
    Busy(Vec<String>),
    /// Another failure.
    Failed(String),
}

/// What a sentry guest does before an unmount: the sentry's copy of the mount released.
pub trait Release: Send + Sync {
    /// Releases the sentry's copy of the mount at the tenant path `path`: strictly, refusing
    /// while a tenant holds a file of it, or detached.
    fn release(&self, path: &str, strict: bool) -> Result<(), Released>;
}

/// What the agent mounted, by name.
#[derive(Default)]
pub struct Storage {
    places: Places,
    release: Option<Arc<dyn Release>>,
    live: Mutex<HashMap<String, Live>>,
    blocks: Mutex<HashMap<String, Block>>,
    /// Whether scratch disks mount `noatime`, as the boot says.
    disk_noatime: bool,
    /// How long an unmount waits for a disk's write-backs; none is the default.
    write_back_wait: Option<Duration>,
    /// The root's own device, as the boot names it; none where the root is no disk.
    root_device: Option<String>,
    /// The write-backs of the root, which no unmount closes.
    root_backs: Arc<WriteBacks>,
}

impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Storage")
            .field("places", &self.places)
            .field("release", &self.release.is_some())
            .finish_non_exhaustive()
    }
}

fn invalid(message: impl Into<String>) -> AgentError {
    agentrun_agent_core::invalid(message)
}

fn failed(what: &str, error: io::Error) -> AgentError {
    agentrun_agent_core::internal(format!("{what}: {error}"))
}

/// The path a request names, checked as a placeholder's is.
fn path_of(path: &str) -> Result<String, AgentError> {
    crate::placeholders::checked(path).map_err(invalid)
}

/// The server a request names: an address literal.
fn server_of(server: &str) -> Result<IpAddr, AgentError> {
    server
        .parse()
        .map_err(|_| invalid(format!("the server {server:?} is not an address")))
}

fn port_of(port: u32) -> Result<u16, AgentError> {
    u16::try_from(port)
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| invalid(format!("the port {port} is not a port")))
}

/// What `mount` is mounted from, checked: an address, a port, and a cache bound of a cached mount
/// alone.
fn origin_of(mount: &NfsMount) -> Result<Origin, AgentError> {
    if !mount.cache && (mount.cache_secs.is_some() || mount.cache_lookups.is_some()) {
        return Err(invalid(format!(
            "the live mount {} names a cache bound and is not cached",
            mount.name
        )));
    }
    if let Some(secs) = mount.cache_secs
        && !(1..=CACHE_SECS_MAX).contains(&secs)
    {
        return Err(invalid(format!(
            "the live mount {} is cached for {secs} s, and 1 to {CACHE_SECS_MAX} are allowed",
            mount.name
        )));
    }
    Ok(Origin {
        server: server_of(&mount.server)?,
        port: port_of(mount.port)?,
        read_only: mount.read_only,
        options: live_options(mount),
    })
}

/// The topmost mount at `path`.
fn top<'a>(mounts: &'a [MountLine], path: &str) -> Option<&'a MountLine> {
    mounts.iter().rev().find(|mount| mount.point == path)
}

fn is_nfs(mount: &MountLine) -> bool {
    mount.filesystem == "nfs" || mount.filesystem == "nfs4"
}

/// Whether `there` is the toolkit mount `mount`, made before: a bind of `lower` for one that is
/// read-only, an overlay over it for one that is not. An NFS mount names its source down to the
/// directory it was bound from.
fn is_toolkit(there: &MountLine, mount: &ToolkitGuestMount, lower: &str) -> bool {
    match mount.mode {
        ToolkitGuestMountMode::Ro => {
            is_nfs(there) && there.source.ends_with(&format!(":/mounts/{}", mount.index))
        }
        ToolkitGuestMountMode::Rw => {
            let below = format!("lowerdir={lower}");
            there.filesystem == "overlay"
                && there.source == TOOLKIT_SOURCE
                && there.super_options.contains(&below)
        }
    }
}

/// Makes the upper of a writable toolkit, whose root takes the attributes of the toolkit's. It
/// gets its name once it has them: one that is there has been written to, and keeps what its user
/// gave it.
fn make_upper(sys: &dyn MountSys, lower: &str, base: &str, upper: &str) -> Result<(), AgentError> {
    match sys.lookup(upper) {
        Ok(()) => return Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(failed(&format!("cannot look {upper} up"), error)),
    }
    let making = format!("{base}/upper.new");
    sys.make_dir(&making)
        .map_err(|error| failed(&format!("cannot make {making}"), error))?;
    let root = sys
        .attributes(lower)
        .map_err(|error| failed(&format!("cannot read {lower}"), error))?;
    sys.set_attributes(&making, Some(root.mode), Some((root.uid, root.gid)))
        .map_err(|error| failed(&format!("cannot set {making}"), error))?;
    sys.rename(&making, upper)
        .map_err(|error| failed(&format!("cannot name {upper}"), error))
}

/// Whether `path` holds a placeholder (or a parked scratch path's `tmpfs`) on top.
fn holds_placeholder(mounts: &[MountLine], path: &str) -> bool {
    top(mounts, path).is_some_and(|mount| {
        mount.filesystem == "tmpfs"
            && (mount.source == PLACEHOLDER_SOURCE || mount.source == PARKED_SOURCE)
    })
}

/// The flags of an empty read-only `tmpfs`.
const EMPTY_TMPFS: Flags = Flags {
    read_only: true,
    nodev: true,
    nosuid: true,
    noexec: true,
    synchronous: false,
    noatime: false,
};

/// Resolves a scratch root's owner against the image's `passwd`: a name, or a decimal uid it
/// lists; answers the uid and its primary group.
pub fn resolve_owner(owner: &str, passwd: &str) -> Option<(u32, u32)> {
    let numeric = owner.bytes().all(|byte| byte.is_ascii_digit()) && !owner.is_empty();
    passwd.lines().find_map(|line| {
        let fields: Vec<&str> = line.split(':').collect();
        if fields.len() < 4 || line.starts_with('#') {
            return None;
        }
        let uid: u32 = fields[2].parse().ok()?;
        let gid: u32 = fields[3].parse().ok()?;
        let named = fields[0] == owner || (numeric && owner.parse::<u32>().ok() == Some(uid));
        named.then_some((uid, gid))
    })
}

impl Storage {
    /// An agent that mounted nothing, whose paths land where `places` puts them, releasing the
    /// sentry's copy of a mount through `release` in a sentry guest.
    pub fn new(places: Places, release: Option<Arc<dyn Release>>) -> Self {
        Storage {
            places,
            release,
            ..Storage::default()
        }
    }

    /// The root's disk, which a write-back without a name writes back; none where the root is
    /// no disk of this guest.
    pub fn with_root_device_of(mut self, device: Option<String>) -> Self {
        self.root_device = device;
        self
    }

    /// Scratch disks mount `noatime` where `noatime`, else with the kernel's `relatime`.
    pub fn with_disk_noatime(mut self, noatime: bool) -> Self {
        self.disk_noatime = noatime;
        self
    }

    /// Releases the sentry's copy of the mount at `path` (`what`), where a sentry runs.
    /// Bounds an unmount's wait for the write-backs of its disk.
    pub fn with_write_back_wait(mut self, wait: Duration) -> Self {
        self.write_back_wait = Some(wait);
        self
    }

    fn release(&self, path: &str, strict: bool, what: &str) -> Result<(), AgentError> {
        let Some(release) = &self.release else {
            return Ok(());
        };
        release
            .release(path, strict)
            .map_err(|released| match released {
                Released::Busy(holders) => busy(what, &holders),
                Released::Failed(why) => agentrun_agent_core::internal(format!(
                    "cannot release the sentry's copy of {what}: {why}"
                )),
            })
    }

    /// Answers `place_nfs_placeholders`: every path the request names, each holding a
    /// placeholder (or an export over one) when it answers.
    pub fn place_placeholders(
        &self,
        sys: &dyn MountSys,
        request: &PlaceNfsPlaceholdersRequest,
    ) -> Result<PlaceNfsPlaceholdersResponse, AgentError> {
        let mounts = self.mounts(sys)?;
        let needed = crate::placeholders::needed(&request.guest_paths, &mounts, &self.places)
            .map_err(invalid)?;
        for path in needed {
            self.place(sys, &path, PLACEHOLDER_SOURCE)?;
        }
        let guest_paths = request
            .guest_paths
            .iter()
            .map(|path| path_of(path))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PlaceNfsPlaceholdersResponse { guest_paths })
    }

    fn mounts(&self, sys: &dyn MountSys) -> Result<Vec<MountLine>, AgentError> {
        sys.mountinfo()
            .map(|text| parse_mountinfo(&text))
            .map_err(|error| failed("cannot read the mounts", error))
    }

    /// Mounts an empty read-only `tmpfs` at the tenant path `path` from `source`, its directory
    /// made first.
    fn place(&self, sys: &dyn MountSys, path: &str, source: &str) -> Result<(), AgentError> {
        let at = self.places.at(path);
        sys.make_dir(&at)
            .map_err(|error| failed(&format!("cannot make {path}"), error))?;
        sys.mount(source, &at, "tmpfs", EMPTY_TMPFS, "size=4k,mode=0755")
            .map_err(|error| failed(&format!("a placeholder at {path}"), error))
    }

    /// A restore took place: every live mount the memory holds is one of the run it was captured
    /// from. Each is mounted again when it is asked for, whatever its generation is.
    pub fn restored(&self) {
        for held in self.live.lock().values_mut() {
            held.stale = true;
        }
    }

    /// Answers `mount_nfs`. The whole request is checked before anything is mounted: one that is
    /// refused leaves the guest's mounts as they were.
    pub fn mount_nfs(
        &self,
        sys: &dyn MountSys,
        request: &MountNfsRequest,
    ) -> Result<MountNfsResponse, AgentError> {
        if request.generation == 0 {
            return Err(invalid("a live mount's generation is above 0"));
        }
        let mut live = self.live.lock();
        let mounts = self.mounts(sys)?;
        let replaced = request.servers_replaced.unwrap_or(false);
        let mut wanted: Vec<(&NfsMount, String, Origin)> = Vec::with_capacity(request.mounts.len());
        for mount in &request.mounts {
            let path = path_of(&mount.guest_path)?;
            let from = origin_of(mount)?;
            if wanted.iter().any(|(other, ..)| other.name == mount.name) {
                return Err(invalid(format!("two live mounts named {}", mount.name)));
            }
            if wanted.iter().any(|(_, other, _)| *other == path) {
                return Err(invalid(format!("two live mounts at {path}")));
            }
            let on_top = top(&mounts, &self.places.at(&path));
            let held = live.get(&mount.name);
            if let Some(held) = held.filter(|held| !held.stale) {
                if held.path != path {
                    return Err(agentrun_agent_core::conflict(format!(
                        "the live mount {} is mounted at {}, not at {path}",
                        mount.name, held.path
                    )));
                }
                if held.mounted && held.generation > request.generation {
                    return Err(agentrun_agent_core::conflict(format!(
                        "the live mount {} is mounted at a later generation",
                        mount.name
                    )));
                }
                let current = held.mounted
                    && held.generation == request.generation
                    && on_top.is_some_and(is_nfs);
                if current && !replaced {
                    if held.from != from {
                        return Err(agentrun_agent_core::conflict(format!(
                            "the live mount {} is mounted from {}, not from {from}",
                            mount.name, held.from
                        )));
                    }
                    continue;
                }
            }
            // A path that was a live mount's before is one again, whatever was put over it since.
            if held.is_none()
                && let Some(other) = on_top.filter(|top| !is_nfs(top) && top.filesystem != "tmpfs")
            {
                return Err(agentrun_agent_core::conflict(format!(
                    "{path} holds a filesystem of type {}: the live mount {} would hide it",
                    other.filesystem, mount.name
                )));
            }
            wanted.push((mount, path, from));
        }
        let mut spent = Duration::ZERO;
        for (mount, path, from) in wanted {
            let at = self.places.at(&path);
            let what = format!("the live mount {}", mount.name);
            // Another run's mount of the name, where this one has it elsewhere.
            let elsewhere = live.get(&mount.name).filter(|held| held.path != path);
            if let Some(held) = elsewhere {
                self.detach_nfs(sys, &mounts, &held.path, &what)?;
            }
            // Made before a restore, or of a server that another replaced: its server is gone.
            let below = if self.detach_nfs(sys, &mounts, &path, &what)? {
                &self.mounts(sys)?
            } else {
                &mounts
            };
            if !holds_placeholder(below, &at) {
                self.place(sys, &path, PLACEHOLDER_SOURCE)?;
            }
            timed(&mut spent, || from.mount(sys, &at))
                .map_err(|error| failed(&format!("cannot mount {what}"), error))?;
            let mounted = Live {
                generation: request.generation,
                path,
                from,
                mounted: true,
                stale: false,
            };
            live.insert(mount.name.clone(), mounted);
        }
        Ok(MountNfsResponse {
            names: request
                .mounts
                .iter()
                .map(|mount| mount.name.clone())
                .collect(),
            mount_us: Some(micros(spent)),
        })
    }

    /// Detaches the NFS mount that `mounts` shows on top at the tenant path `path`, waiting for
    /// no server and no holder; answers whether there was one.
    fn detach_nfs(
        &self,
        sys: &dyn MountSys,
        mounts: &[MountLine],
        path: &str,
        what: &str,
    ) -> Result<bool, AgentError> {
        let at = self.places.at(path);
        if !top(mounts, &at).is_some_and(is_nfs) {
            return Ok(false);
        }
        self.release(path, false, what)?;
        sys.unmount(&at, true)
            .map_err(|error| failed(&format!("cannot detach {path}"), error))?;
        Ok(true)
    }

    /// Answers `unmount_nfs`: each mount unmounted strictly, its placeholder left in place. A
    /// busy one refuses, naming its holders, and what this request unmounted before it is mounted
    /// again: the guest runs on with the mounts it had. One of the run before a restore is
    /// detached, for no server answers it.
    pub fn unmount_nfs(
        &self,
        sys: &dyn MountSys,
        request: &UnmountNfsRequest,
    ) -> Result<UnmountNfsResponse, AgentError> {
        let mut live = self.live.lock();
        let mounts = self.mounts(sys)?;
        let mut unmounted: Vec<&String> = Vec::with_capacity(request.names.len());
        for name in &request.names {
            let Some(held) = live.get_mut(name).filter(|held| held.mounted) else {
                continue;
            };
            let at = self.places.at(&held.path);
            if top(&mounts, &at).is_some_and(is_nfs) {
                let what = format!("the live mount {name}");
                let gone = self.release(&held.path, !held.stale, &what).and_then(|()| {
                    sys.unmount(&at, held.stale)
                        .map_err(|error| busy_or_failed(sys, &at, &what, error))
                });
                if let Err(refused) = gone {
                    self.take_back(sys, &mut live, &unmounted);
                    return Err(refused);
                }
                unmounted.push(name);
            }
            held.mounted = false;
        }
        Ok(UnmountNfsResponse {
            names: request.names.clone(),
        })
    }

    /// Mounts again the live mounts `names`, which a refused request had unmounted. One that is
    /// not mounted is left to the node, which asks for it again.
    fn take_back(&self, sys: &dyn MountSys, live: &mut HashMap<String, Live>, names: &[&String]) {
        for name in names {
            if let Some(held) = live.get_mut(*name).filter(|held| !held.stale) {
                match held.from.mount(sys, &self.places.at(&held.path)) {
                    Ok(()) => held.mounted = true,
                    Err(error) => {
                        crate::log::line(&format!(
                            "the live mount {name} was not mounted again: {error}"
                        ));
                    }
                }
            }
        }
    }

    /// Answers `mount_toolkits`.
    pub fn mount_toolkits(
        &self,
        sys: &dyn MountSys,
        request: &MountToolkitsRequest,
    ) -> Result<MountToolkitsResponse, AgentError> {
        let server = server_of(&request.server)?;
        let port = port_of(request.port)?;
        let mut targets = Vec::with_capacity(request.mounts.len());
        for mount in &request.mounts {
            let path = path_of(&mount.path)?;
            if mount.mode == ToolkitGuestMountMode::Rw
                && (mount.toolkit.is_empty()
                    || mount.toolkit.contains('/')
                    || mount.toolkit.starts_with('.'))
            {
                return Err(invalid(format!(
                    "the toolkit {:?} names no upper",
                    mount.toolkit
                )));
            }
            targets.push((mount, path));
        }
        let mut spent = Duration::ZERO;
        let mounts = self.mounts(sys)?;
        if !top(&mounts, TOOLKITS_TREE).is_some_and(is_nfs) {
            sys.make_dir(TOOLKITS_TREE)
                .map_err(|error| failed("cannot make the toolkits' tree", error))?;
            let flags = Flags {
                read_only: true,
                nodev: true,
                nosuid: true,
                ..Flags::default()
            };
            let (source, data) = (
                nfs_source(server, "/mounts"),
                nfs_data(server, port, &tree_options(TOOLKIT_TREE_CACHE)),
            );
            timed(&mut spent, || {
                sys.mount(&source, TOOLKITS_TREE, "nfs", flags, &data)
            })
            .map_err(|error| failed("cannot mount the toolkits' tree", error))?;
        }
        let uppers = if top(&mounts, agentrun_guest_wire::boot::STORAGE_ROOT).is_some() {
            TOOLKIT_UPPERS
        } else {
            TOOLKIT_UPPERS_ON_ROOT
        };
        let mut paths = Vec::with_capacity(targets.len());
        for (mount, path) in targets {
            let at = self.places.at(&path);
            let mounts = self.mounts(sys)?;
            let lower = format!("{TOOLKITS_TREE}/{}", mount.index);
            match top(&mounts, &at) {
                // In place already: kept.
                Some(there) if is_toolkit(there, mount, &lower) => {
                    paths.push(path);
                    continue;
                }
                // The image's own, a `/tmp` say: the toolkit covers it.
                None => {}
                Some(there) if there.filesystem == "tmpfs" => {}
                Some(there) => {
                    return Err(agentrun_agent_core::conflict(format!(
                        "{path} holds a filesystem of type {} from {}: the toolkit {} would hide it",
                        there.filesystem, there.source, mount.toolkit
                    )));
                }
            }
            sys.make_dir(&at)
                .map_err(|error| failed(&format!("cannot make {path}"), error))?;
            match mount.mode {
                ToolkitGuestMountMode::Ro => timed(&mut spent, || sys.bind(&lower, &at, true))
                    .map_err(|error| failed(&format!("cannot bind {lower}"), error))?,
                ToolkitGuestMountMode::Rw => {
                    let base = format!("{uppers}/{}", mount.toolkit);
                    let upper = format!("{base}/upper");
                    let work = format!("{base}/work");
                    make_upper(sys, &lower, &base, &upper)?;
                    sys.make_dir(&work)
                        .map_err(|error| failed(&format!("cannot make {work}"), error))?;
                    // An overlay does not take `nodev` from its lower tree.
                    let flags = Flags {
                        nodev: true,
                        ..Flags::default()
                    };
                    let data = format!(
                        "lowerdir={lower},upperdir={upper},workdir={work},{TOOLKIT_OVERLAY}"
                    );
                    timed(&mut spent, || {
                        sys.mount(TOOLKIT_SOURCE, &at, "overlay", flags, &data)
                    })
                    .map_err(|error| {
                        failed(&format!("cannot mount the toolkit at {path}"), error)
                    })?;
                }
            }
            paths.push(path);
        }
        Ok(MountToolkitsResponse {
            paths,
            mount_us: Some(micros(spent)),
        })
    }

    /// Answers `mount_export`.
    pub fn mount_export(
        &self,
        sys: &dyn MountSys,
        request: &MountExportRequest,
    ) -> Result<MountExportResponse, AgentError> {
        let server = server_of(&request.server)?;
        let port = port_of(request.port)?;
        let path = path_of(&request.path)?;
        if request.name.is_empty()
            || request.name.contains('/')
            || request.name == "."
            || request.name == ".."
        {
            return Err(invalid(format!(
                "the export {:?} is not one name",
                request.name
            )));
        }
        let at = self.places.at(&path);
        let mounts = self.mounts(sys)?;
        if !top(&mounts, &at).is_some_and(is_nfs) {
            if !holds_placeholder(&mounts, &at) {
                self.place(sys, &path, PLACEHOLDER_SOURCE)?;
            }
            sys.mount(
                &nfs_source(server, "/exports"),
                &at,
                "nfs",
                Flags {
                    read_only: true,
                    nodev: true,
                    nosuid: true,
                    ..Flags::default()
                },
                &nfs_data(server, port, &tree_options(EXPORT_TREE_CACHE)),
            )
            .map_err(|error| failed("cannot mount the exports' tree", error))?;
        }
        let exported = format!("{path}/{}", request.name);
        match sys.lookup(&self.places.at(&exported)) {
            Ok(()) => Ok(MountExportResponse { path: exported }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(agentrun_agent_core::not_found(format!(
                    "the export {} is not in the tree",
                    request.name
                )))
            }
            // The server may have it: a stale handle, or an image that cannot be read.
            Err(error) => Err(failed(
                &format!("cannot look the export {} up", request.name),
                error,
            )),
        }
    }

    /// The devices of the scratch disks the agent mounted.
    pub fn scratch_devices(&self) -> Vec<String> {
        self.blocks
            .lock()
            .values()
            .map(|block| block.device.clone())
            .collect()
    }

    /// Answers `mount_block`.
    pub fn mount_block(
        &self,
        sys: &dyn MountSys,
        request: &MountBlockRequest,
    ) -> Result<MountBlockResponse, AgentError> {
        let path = path_of(&request.guest_path)?;
        if !request.device.starts_with("/dev/") || request.device.contains("..") {
            return Err(invalid(format!(
                "the device {:?} is not a device",
                request.device
            )));
        }
        let owner = match request.root.as_ref().and_then(|root| root.owner.as_ref()) {
            Some(owner) => {
                let passwd = sys
                    .read_text(&self.places.at("/etc/passwd"))
                    .unwrap_or_default();
                let found = resolve_owner(owner, &passwd).ok_or_else(|| {
                    invalid(format!("the image lists no user {owner:?} to own the disk"))
                })?;
                Some(self.places.owner(found))
            }
            None => None,
        };
        let mode = request.root.as_ref().and_then(|root| root.mode);
        if mode.is_some_and(|mode| mode > 0o7777) {
            return Err(invalid("a disk root's mode is past 0o7777"));
        }
        let at = self.places.at(&path);
        let mut blocks = self.blocks.lock();
        if let Some(held) = blocks.get(&request.name) {
            if held.device != request.device || held.path != path {
                return Err(invalid(format!(
                    "the scratch disk {} is mounted from {} at {}",
                    request.name, held.device, held.path
                )));
            }
            let mounts = self.mounts(sys)?;
            if held.mounted
                && top(&mounts, &at).is_some_and(|mount| !holds_placeholder(&mounts, &mount.point))
            {
                return Ok(MountBlockResponse {
                    name: request.name.clone(),
                    guest_path: path,
                });
            }
        }
        let mounts = self.mounts(sys)?;
        if holds_placeholder(&mounts, &at) {
            self.release(&path, false, &format!("the parked {path}"))?;
            sys.unmount(&at, false)
                .map_err(|error| failed(&format!("cannot take the parked {path} away"), error))?;
        }
        sys.make_dir(&at)
            .map_err(|error| failed(&format!("cannot make {path}"), error))?;
        let data = match request.fs {
            BlockFilesystem::Ext4 => "noinit_itable",
            BlockFilesystem::Xfs => "",
        };
        sys.mount(
            &request.device,
            &at,
            request.fs.as_str(),
            Flags {
                nodev: true,
                nosuid: true,
                noatime: self.disk_noatime,
                ..Flags::default()
            },
            data,
        )
        .map_err(|error| failed(&format!("cannot mount {}", request.device), error))?;
        if (mode.is_some() || owner.is_some())
            && let Err(error) = sys.set_attributes(&at, mode, owner)
        {
            let _ = sys.unmount(&at, false);
            return Err(failed(
                &format!("cannot give {path} its owner and mode"),
                error,
            ));
        }
        blocks.insert(
            request.name.clone(),
            Block {
                device: request.device.clone(),
                path: path.clone(),
                mounted: true,
                backs: Arc::default(),
            },
        );
        Ok(MountBlockResponse {
            name: request.name.clone(),
            guest_path: path,
        })
    }

    /// Answers `mount_filesystems`: each virtio-fs tag mounted at its path, once its device
    /// appeared.
    pub fn mount_filesystems(
        &self,
        sys: &dyn MountSys,
        request: &MountFilesystemsRequest,
    ) -> Result<MountFilesystemsResponse, AgentError> {
        let mut mounted = Vec::with_capacity(request.mounts.len());
        for mount in &request.mounts {
            let path = path_of(&mount.mount_point)?;
            if mount.tag.is_empty()
                || !mount
                    .tag
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            {
                return Err(invalid(format!("the tag {:?} is not a tag", mount.tag)));
            }
            let at = self.places.at(&path);
            let mounts = self.mounts(sys)?;
            let found = top(&mounts, &at)
                .is_some_and(|line| line.filesystem == "virtiofs" && line.source == mount.tag);
            if !found {
                sys.make_dir(&at)
                    .map_err(|error| failed(&format!("cannot make {path}"), error))?;
                let flags = Flags {
                    read_only: mount.read_only,
                    nodev: true,
                    nosuid: true,
                    noexec: false,
                    synchronous: false,
                    noatime: false,
                };
                let deadline = std::time::Instant::now() + FILESYSTEM_TAG_WAIT;
                loop {
                    match sys.mount(&mount.tag, &at, "virtiofs", flags, "") {
                        Ok(()) => break,
                        // The device has not appeared yet: virtio-fs knows no such tag.
                        Err(error)
                            if matches!(error.raw_os_error(), Some(2 | 19 | 22))
                                && std::time::Instant::now() < deadline =>
                        {
                            std::thread::sleep(std::time::Duration::from_millis(20));
                        }
                        Err(error) => {
                            return Err(failed(
                                &format!("cannot mount the filesystem {} at {path}", mount.tag),
                                error,
                            ));
                        }
                    }
                }
            }
            mounted.push(MountedFilesystem {
                mount_point: path,
                read_only: mount.read_only,
                tag: mount.tag.clone(),
            });
        }
        Ok(MountFilesystemsResponse { mounts: mounted })
    }

    /// Answers `unmount_filesystems`: each filesystem unmounted strictly, a busy one refusing
    /// with its holders; one not mounted is unmounted already.
    pub fn unmount_filesystems(
        &self,
        sys: &dyn MountSys,
        request: &UnmountFilesystemsRequest,
    ) -> Result<UnmountFilesystemsResponse, AgentError> {
        let mut tags = Vec::with_capacity(request.mounts.len());
        for mount in &request.mounts {
            let path = path_of(&mount.mount_point)?;
            let at = self.places.at(&path);
            let mounts = self.mounts(sys)?;
            if top(&mounts, &at)
                .is_some_and(|line| line.filesystem == "virtiofs" && line.source == mount.tag)
            {
                let what = format!("the filesystem {}", mount.tag);
                self.release(&path, true, &what)?;
                sys.unmount(&at, false)
                    .map_err(|error| busy_or_failed(sys, &at, &what, error))?;
            }
            tags.push(mount.tag.clone());
        }
        Ok(UnmountFilesystemsResponse { tags })
    }

    /// Answers `write_back_block`: the disk's filesystem written back while every program runs
    /// on. No lock of the table is held while it runs or waits.
    pub fn write_back_block(
        &self,
        sys: &dyn MountSys,
        request: &WriteBackBlockRequest,
    ) -> Result<WriteBackBlockResponse, AgentError> {
        let Some(name) = request.name.as_ref() else {
            return self.write_back_root(sys);
        };
        let (call, device, path) = {
            let blocks = self.blocks.lock();
            let Some(held) = blocks.get(name).filter(|held| held.mounted) else {
                return Err(agentrun_agent_core::not_found(format!(
                    "the scratch disk {name} is not mounted"
                )));
            };
            // Counted under the table's lock, which then goes: an unmount that comes from here
            // on waits for this call.
            let Some(call) = held.backs.enter() else {
                return Err(agentrun_agent_core::conflict(format!(
                    "the scratch disk {name} is being unmounted"
                )));
            };
            (call, held.device.clone(), held.path.clone())
        };
        let at = self.places.at(&path);
        call.run(|| match sys.write_back(&at, &device) {
            Ok(true) => Ok(()),
            Ok(false) => Err(agentrun_agent_core::conflict(format!(
                "the scratch disk {name} has another filesystem mounted over its path {path}"
            ))),
            Err(error) => Err(failed(&format!("cannot write {device} back"), error)),
        })?;
        Ok(WriteBackBlockResponse {
            name: Some(name.clone()),
        })
    }

    /// Writes back the filesystem under the root's overlay, which holds the overlay's upper
    /// files: `syncfs` of the overlay itself writes nothing where it was mounted `volatile`,
    /// and the direct way is right in both cases.
    fn write_back_root(&self, sys: &dyn MountSys) -> Result<WriteBackBlockResponse, AgentError> {
        let device = self.root_device.as_ref().ok_or_else(|| {
            agentrun_agent_core::not_found(
                "the root is no disk of this guest: its command line names none",
            )
        })?;
        let backs = Arc::clone(&self.root_backs);
        let call = backs.enter().ok_or_else(|| {
            agentrun_agent_core::conflict("the root's write-backs are closed".to_owned())
        })?;
        call.run(|| match sys.write_back(ROOT_DISK_PATH, device) {
            Ok(true) => Ok(()),
            Ok(false) => Err(agentrun_agent_core::conflict(format!(
                "another filesystem is mounted over the root's disk at {ROOT_DISK_PATH}"
            ))),
            Err(error) => Err(failed(&format!("cannot write {device} back"), error)),
        })?;
        Ok(WriteBackBlockResponse { name: None })
    }

    /// Answers `unmount_block`.
    pub fn unmount_block(
        &self,
        sys: &dyn MountSys,
        request: &UnmountBlockRequest,
    ) -> Result<UnmountBlockResponse, AgentError> {
        // The write-backs of this disk end first, and none begins while it is unmounted. The
        // wait holds no lock of the table: every other disk is mounted and listed meanwhile.
        let backs = self
            .blocks
            .lock()
            .get(&request.name)
            .filter(|held| held.mounted)
            .map(|held| Arc::clone(&held.backs));
        let _closed = match backs {
            Some(backs) => {
                let wait = self.write_back_wait.unwrap_or(WRITE_BACK_UNMOUNT_WAIT);
                if !backs.close(wait) {
                    return Err(agentrun_agent_core::conflict(format!(
                        "the scratch disk {} is busy: it is being written back",
                        request.name
                    )));
                }
                Some(Closed(backs))
            }
            None => None,
        };
        let mut blocks = self.blocks.lock();
        let Some(held) = blocks.get_mut(&request.name) else {
            return Ok(UnmountBlockResponse {
                name: request.name.clone(),
                device: None,
            });
        };
        if held.mounted {
            let at = self.places.at(&held.path);
            let mounts = self.mounts(sys)?;
            if top(&mounts, &at).is_some_and(|mount| mount.source == held.device) {
                let what = format!("the scratch disk {}", request.name);
                self.release(&held.path, true, &what)?;
                sys.unmount(&at, false)
                    .map_err(|error| busy_or_failed(sys, &at, &what, error))?;
            }
            sys.flush_device(&held.device)
                .map_err(|error| failed(&format!("cannot flush {}", held.device), error))?;
            self.place(sys, &held.path, PARKED_SOURCE)?;
            held.mounted = false;
        }
        Ok(UnmountBlockResponse {
            name: request.name.clone(),
            device: Some(held.device.clone()),
        })
    }
}

/// A disk whose write-backs an unmount closed: they are taken again when the unmount ends,
/// for a disk that stayed mounted. A disk that was unmounted answers them `not_found`, and its
/// next mount has write-backs of its own.
struct Closed(Arc<WriteBacks>);

impl Drop for Closed {
    fn drop(&mut self) {
        self.0.reopen();
    }
}

/// A busy unmount of `what`, naming its holders.
fn busy(what: &str, holders: &[String]) -> AgentError {
    agentrun_agent_core::conflict(format!(
        "{what} is busy: held by {}",
        if holders.is_empty() {
            "an unnamed process".to_owned()
        } else {
            holders.join(", ")
        }
    ))
}

/// A refused unmount: busy, naming its holders, or another failure.
fn busy_or_failed(sys: &dyn MountSys, path: &str, what: &str, error: io::Error) -> AgentError {
    if error.raw_os_error() == Some(16) {
        busy(what, &sys.holders(path))
    } else {
        failed(&format!("cannot unmount {what}"), error)
    }
}

/// The kernel's mounts, on Linux. A path below the tenant tree is resolved within the tree: a
/// mount lands on the directory so opened, through its descriptor; a directory is made one
/// component at a time; a strict unmount refuses a path that passes a link.
#[derive(Clone, Debug, Default)]
pub struct KernelMounts {
    // Off Linux no call reaches the kernel, so no path is resolved.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    tree: Option<String>,
}

impl KernelMounts {
    /// The kernel's mounts where `places` puts a request's paths.
    pub fn new(places: &Places) -> KernelMounts {
        KernelMounts {
            tree: places.tree_path().map(str::to_owned),
        }
    }

    /// The tree and the tenant path of `path`, where it is in the tree.
    #[cfg(target_os = "linux")]
    fn within(&self, path: &str) -> Option<(&str, String)> {
        let tree = self.tree.as_deref()?;
        crate::within::tenant_path(path, tree).map(|rest| (tree, rest))
    }

    /// Opens `path` as a call's target: within the tree where it is in it.
    #[cfg(target_os = "linux")]
    fn target(&self, path: &str) -> io::Result<Target> {
        use rustix::fs::{Mode, OFlags};
        Ok(match self.within(path) {
            Some((tree, rest)) => Target::Opened(crate::within::resolve::open(
                tree,
                &rest,
                OFlags::PATH,
                Mode::empty(),
            )?),
            None => Target::Path(path.to_owned()),
        })
    }
}

/// A call's target: a path of the agent's, or a file opened within the tree.
#[cfg(target_os = "linux")]
enum Target {
    Path(String),
    Opened(std::os::fd::OwnedFd),
}

#[cfg(target_os = "linux")]
impl Target {
    /// The path a call takes to reach it.
    fn path(&self) -> String {
        match self {
            Target::Path(path) => path.clone(),
            Target::Opened(fd) => crate::within::resolve::through(fd),
        }
    }

    /// Opens it for reading or for a change of its attributes.
    fn file(&self) -> io::Result<std::fs::File> {
        use rustix::fs::{Mode, OFlags};
        let fd = rustix::fs::open(
            self.path().as_str(),
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        Ok(std::fs::File::from(fd))
    }
}

#[cfg(target_os = "linux")]
impl MountSys for KernelMounts {
    fn mountinfo(&self) -> io::Result<String> {
        std::fs::read_to_string("/proc/self/mountinfo")
    }

    fn mount(
        &self,
        source: &str,
        target: &str,
        fstype: &str,
        flags: Flags,
        data: &str,
    ) -> io::Result<()> {
        use rustix::mount::MountFlags;
        let mut bits = MountFlags::empty();
        for (on, bit) in [
            (flags.read_only, MountFlags::RDONLY),
            (flags.nodev, MountFlags::NODEV),
            (flags.nosuid, MountFlags::NOSUID),
            (flags.noexec, MountFlags::NOEXEC),
            (flags.synchronous, MountFlags::SYNCHRONOUS),
            (flags.noatime, MountFlags::NOATIME),
        ] {
            if on {
                bits |= bit;
            }
        }
        let data = std::ffi::CString::new(data).map_err(|_| io::ErrorKind::InvalidInput)?;
        let target = self.target(target)?;
        rustix::mount::mount(
            source,
            target.path().as_str(),
            fstype,
            bits,
            data.as_c_str(),
        )
        .map_err(io::Error::from)
    }

    fn bind(&self, source: &str, target: &str, read_only: bool) -> io::Result<()> {
        use rustix::mount::MountFlags;
        rustix::mount::mount_bind(source, self.target(target)?.path().as_str())?;
        if read_only {
            // The bind's own root, opened again now that it is mounted.
            let bound = self.target(target)?.path();
            let flags =
                MountFlags::BIND | MountFlags::RDONLY | MountFlags::NODEV | MountFlags::NOSUID;
            if let Err(error) = rustix::mount::mount_remount(bound.as_str(), flags, c"") {
                let _ = rustix::mount::unmount(bound.as_str(), rustix::mount::UnmountFlags::DETACH);
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn unmount(&self, target: &str, force_detach: bool) -> io::Result<()> {
        use rustix::mount::UnmountFlags;
        if force_detach {
            // A detach does not mind the descriptor that reaches it.
            let target = self.target(target)?;
            return rustix::mount::unmount(
                target.path().as_str(),
                UnmountFlags::FORCE | UnmountFlags::DETACH,
            )
            .map_err(io::Error::from);
        }
        // A descriptor would hold the mount busy: the path is checked for links, then unmounted
        // by its name.
        if let Some((tree, rest)) = self.within(target) {
            crate::within::resolve::without_links(tree, &rest)?;
        }
        rustix::mount::unmount(target, UnmountFlags::NOFOLLOW).map_err(io::Error::from)
    }

    fn make_dir(&self, path: &str) -> io::Result<()> {
        match self.within(path) {
            Some((tree, rest)) => crate::within::resolve::make_dirs(tree, &rest, 0o755),
            None => std::fs::create_dir_all(path),
        }
    }

    fn attributes(&self, path: &str) -> io::Result<Attributes> {
        use std::os::unix::fs::MetadataExt;
        let metadata = self.target(path)?.file()?.metadata()?;
        Ok(Attributes {
            mode: metadata.mode() & 0o7777,
            uid: metadata.uid(),
            gid: metadata.gid(),
        })
    }

    fn set_attributes(
        &self,
        path: &str,
        mode: Option<u32>,
        owner: Option<(u32, u32)>,
    ) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let file = self.target(path)?.file()?;
        if let Some((uid, gid)) = owner {
            std::os::unix::fs::fchown(&file, Some(uid), Some(gid))?;
        }
        if let Some(mode) = mode {
            file.set_permissions(std::fs::Permissions::from_mode(mode))?;
        }
        Ok(())
    }

    fn lookup(&self, path: &str) -> io::Result<()> {
        match self.within(path) {
            Some((tree, rest)) => crate::within::resolve::open(
                tree,
                &rest,
                rustix::fs::OFlags::PATH | rustix::fs::OFlags::NOFOLLOW,
                rustix::fs::Mode::empty(),
            )
            .map(drop),
            None => std::fs::symlink_metadata(path).map(drop),
        }
    }

    // Both names are the agent's own, outside every tenant tree.
    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    // A strict unmount before a capture cuts the disk for consistency: its dirty data must be
    // on the device before the host takes or drops it.
    #[allow(clippy::disallowed_methods)]
    fn flush_device(&self, device: &str) -> io::Result<()> {
        std::fs::OpenOptions::new()
            .read(true)
            .open(device)?
            .sync_all()
    }

    fn write_back(&self, path: &str, device: &str) -> io::Result<bool> {
        let mounted = self.target(path)?.file()?;
        // What is at the path may be another filesystem than the disk's, mounted over it.
        if rustix::fs::fstat(&mounted)?.st_dev != rustix::fs::stat(device)?.st_rdev {
            return Ok(false);
        }
        rustix::fs::syncfs(&mounted)?;
        Ok(true)
    }

    fn holders(&self, path: &str) -> Vec<String> {
        holders_in("/proc", path)
    }

    fn read_text(&self, path: &str) -> io::Result<String> {
        use std::io::Read as _;
        let mut text = String::new();
        self.target(path)?.file()?.read_to_string(&mut text)?;
        Ok(text)
    }
}

#[cfg(not(target_os = "linux"))]
impl MountSys for KernelMounts {
    fn mountinfo(&self) -> io::Result<String> {
        Err(unsupported())
    }

    fn mount(&self, _: &str, _: &str, _: &str, _: Flags, _: &str) -> io::Result<()> {
        Err(unsupported())
    }

    fn bind(&self, _: &str, _: &str, _: bool) -> io::Result<()> {
        Err(unsupported())
    }

    fn unmount(&self, _: &str, _: bool) -> io::Result<()> {
        Err(unsupported())
    }

    fn make_dir(&self, _: &str) -> io::Result<()> {
        Err(unsupported())
    }

    fn attributes(&self, _: &str) -> io::Result<Attributes> {
        Err(unsupported())
    }

    fn set_attributes(&self, _: &str, _: Option<u32>, _: Option<(u32, u32)>) -> io::Result<()> {
        Err(unsupported())
    }

    fn lookup(&self, _: &str) -> io::Result<()> {
        Err(unsupported())
    }

    fn rename(&self, _: &str, _: &str) -> io::Result<()> {
        Err(unsupported())
    }

    fn flush_device(&self, _: &str) -> io::Result<()> {
        Err(unsupported())
    }

    fn write_back(&self, _: &str, _: &str) -> io::Result<bool> {
        Err(unsupported())
    }

    fn holders(&self, _: &str) -> Vec<String> {
        Vec::new()
    }

    fn read_text(&self, _: &str) -> io::Result<String> {
        Err(unsupported())
    }
}

#[cfg(not(target_os = "linux"))]
fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "mounts are made on Linux alone")
}

/// Up to [`MAX_HOLDERS`] processes under `proc` whose working directory, root or an open file is
/// at or under `path`, as `<pid> (<command>)`; where there is none, those that map a file of it,
/// which holds a mount too once the file is closed.
pub fn holders_in(proc: &str, path: &str) -> Vec<String> {
    let holders = processes_in(proc, |dir| {
        let mut links: Vec<std::path::PathBuf> = vec![dir.join("cwd"), dir.join("root")];
        if let Ok(fds) = std::fs::read_dir(dir.join("fd")) {
            links.extend(fds.flatten().map(|fd| fd.path()));
        }
        links
            .iter()
            .filter_map(|link| std::fs::read_link(link).ok())
            .any(|target| is_under(&target.to_string_lossy(), path))
    });
    if !holders.is_empty() {
        return holders;
    }
    processes_in(proc, |dir| {
        std::fs::read_to_string(dir.join("maps")).is_ok_and(|maps| {
            maps.lines()
                .filter_map(|line| line.find('/').map(|at| &line[at..]))
                .any(|file| is_under(file, path))
        })
    })
}

/// Whether `target` is `path` or lies under it.
fn is_under(target: &str, path: &str) -> bool {
    target
        .strip_prefix(path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Up to [`MAX_HOLDERS`] processes under `proc` whose directory `holds` accepts.
fn processes_in(proc: &str, holds: impl Fn(&std::path::Path) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(proc) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        else {
            continue;
        };
        let dir = entry.path();
        if holds(&dir) {
            let command = std::fs::read_to_string(dir.join("comm")).unwrap_or_default();
            out.push(format!("{pid} ({})", command.trim()));
            if out.len() == MAX_HOLDERS {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "storage.test.rs"]
mod tests;

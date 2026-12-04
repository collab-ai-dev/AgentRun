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
//! Every system call goes through [`MountSys`], so the decisions are tested anywhere and the
//! calls themselves on Linux alone.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{
    BlockFilesystem, MountBlockRequest, MountBlockResponse, MountExportRequest,
    MountExportResponse, MountFilesystemsRequest, MountFilesystemsResponse, MountNfsRequest,
    MountNfsResponse, MountToolkitsRequest, MountToolkitsResponse, MountedFilesystem,
    ToolkitGuestMountMode, UnmountBlockRequest, UnmountBlockResponse, UnmountFilesystemsRequest,
    UnmountFilesystemsResponse, UnmountNfsRequest, UnmountNfsResponse,
};
use parking_lot::Mutex;

use crate::mounts::{MountLine, parse_mountinfo};
use crate::placeholders::PLACEHOLDER_SOURCE;

/// Where the tree of toolkit mounts is mounted.
pub const TOOLKITS_TREE: &str = "/run/agentrun-storage/toolkits";
/// Where a writable toolkit mount's upper lives: on the root's disk.
pub const TOOLKIT_UPPERS: &str = "/run/agentrun-storage/root/toolkit-uppers";
/// Where the uppers live on a root that is a whole disk, with no storage mount.
pub const TOOLKIT_UPPERS_ON_ROOT: &str = "/var/lib/agentrun/toolkit-uppers";
/// The source a parked scratch path's `tmpfs` names.
pub const PARKED_SOURCE: &str = "agentrun-parked";
/// The most holders a busy unmount names.
pub const MAX_HOLDERS: usize = 8;

/// The longest a live filesystem's mount waits for its device to appear.
pub const FILESYSTEM_TAG_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The cache options of the tree of toolkit mounts.
pub const TOOLKIT_TREE_CACHE: &str =
    "acregmin=3600,acregmax=3600,acdirmin=3600,acdirmax=3600,lookupcache=all";
/// The cache options of the tree of exports.
pub const EXPORT_TREE_CACHE: &str = "acregmin=3600,acregmax=3600,lookupcache=positive";
/// A cached live mount: attributes up to 60 s, every lookup cached, no close-to-open check.
pub const LIVE_CACHED: &str =
    "acregmin=3,acregmax=60,acdirmin=30,acdirmax=60,lookupcache=all,nocto";
/// An uncached live mount.
pub const LIVE_UNCACHED: &str = "noac,lookupcache=none";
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
    /// Whether a path exists (a lookup through it).
    fn exists(&self, path: &str) -> bool;
    /// Flushes a block device's dirty data.
    fn flush_device(&self, device: &str) -> io::Result<()>;
    /// Up to [`MAX_HOLDERS`] processes that hold something under `path`.
    fn holders(&self, path: &str) -> Vec<String>;
    /// A text file of the image (`/etc/passwd`).
    fn read_text(&self, path: &str) -> io::Result<String>;
}

/// A live mount the agent made.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Live {
    generation: u64,
    path: String,
    mounted: bool,
}

/// A scratch disk the agent mounted.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Block {
    device: String,
    path: String,
    mounted: bool,
}

/// What the agent mounted, by name.
#[derive(Debug, Default)]
pub struct Storage {
    live: Mutex<HashMap<String, Live>>,
    blocks: Mutex<HashMap<String, Block>>,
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

/// The NFSv3 data of a mount from `server:port`, the NFS and MOUNT protocols both on that port so
/// the guest asks no port mapper, with `options` after.
pub fn nfs_data(server: IpAddr, port: u16, options: &str) -> String {
    let proto = if server.is_ipv6() { "tcp6" } else { "tcp" };
    format!(
        "vers=3,addr={server},proto={proto},port={port},mountaddr={server},mountvers=3,mountproto={proto},mountport={port},{options}"
    )
}

/// The source of an NFS mount of `path` on `server`.
pub fn nfs_source(server: IpAddr, path: &str) -> String {
    match server {
        IpAddr::V4(v4) => format!("{v4}:{path}"),
        IpAddr::V6(v6) => format!("[{v6}]:{path}"),
    }
}

/// The options of a live mount: hard, no locks or ACLs, a superblock of its own, cached or not.
pub fn live_options(cached: bool) -> String {
    format!(
        "hard,nolock,noacl,nosharecache,{}",
        if cached { LIVE_CACHED } else { LIVE_UNCACHED }
    )
}

/// The options of a tree of the export server.
pub fn tree_options(cache: &str) -> String {
    format!("{cache},nocto,noacl,hard,nolock,rsize=1048576")
}

/// The topmost mount at `path`.
fn top<'a>(mounts: &'a [MountLine], path: &str) -> Option<&'a MountLine> {
    mounts.iter().rev().find(|mount| mount.point == path)
}

fn is_nfs(mount: &MountLine) -> bool {
    mount.filesystem == "nfs" || mount.filesystem == "nfs4"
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
    /// An agent that mounted nothing.
    pub fn new() -> Self {
        Storage::default()
    }

    fn mounts(&self, sys: &dyn MountSys) -> Result<Vec<MountLine>, AgentError> {
        sys.mountinfo()
            .map(|text| parse_mountinfo(&text))
            .map_err(|error| failed("cannot read the mounts", error))
    }

    /// Mounts an empty read-only `tmpfs` at `path` from `source`, its directory made first.
    fn place(&self, sys: &dyn MountSys, path: &str, source: &str) -> Result<(), AgentError> {
        sys.make_dir(path)
            .map_err(|error| failed(&format!("cannot make {path}"), error))?;
        sys.mount(source, path, "tmpfs", EMPTY_TMPFS, "size=4k,mode=0755")
            .map_err(|error| failed(&format!("a placeholder at {path}"), error))
    }

    /// Answers `mount_nfs`.
    pub fn mount_nfs(
        &self,
        sys: &dyn MountSys,
        request: &MountNfsRequest,
    ) -> Result<MountNfsResponse, AgentError> {
        let mut checked = Vec::with_capacity(request.mounts.len());
        for mount in &request.mounts {
            checked.push((
                mount,
                path_of(&mount.guest_path)?,
                server_of(&mount.server)?,
                port_of(mount.port)?,
            ));
        }
        let mut live = self.live.lock();
        for (mount, path, server, port) in checked {
            let mounts = self.mounts(sys)?;
            let held = live.get(&mount.name).cloned();
            let on_top_nfs = top(&mounts, &path).is_some_and(is_nfs);
            if let Some(held) = &held
                && held.path != path
            {
                return Err(invalid(format!(
                    "the live mount {} is mounted at {}",
                    mount.name, held.path
                )));
            }
            match &held {
                Some(held)
                    if held.mounted && held.generation == request.generation && on_top_nfs =>
                {
                    continue;
                }
                Some(held) if held.generation > request.generation && held.mounted => {
                    return Err(agentrun_agent_core::conflict(format!(
                        "the live mount {} is mounted at a later generation",
                        mount.name
                    )));
                }
                _ => {}
            }
            if on_top_nfs {
                // Made before a restore: its server is gone.
                sys.unmount(&path, true)
                    .map_err(|error| failed(&format!("cannot detach {path}"), error))?;
            }
            let mounts = self.mounts(sys)?;
            if !holds_placeholder(&mounts, &path) {
                self.place(sys, &path, PLACEHOLDER_SOURCE)?;
            }
            let flags = Flags {
                read_only: mount.read_only,
                nodev: true,
                nosuid: true,
                noexec: false,
                synchronous: true,
            };
            sys.mount(
                &nfs_source(server, "/"),
                &path,
                "nfs",
                flags,
                &nfs_data(server, port, &live_options(mount.cache)),
            )
            .map_err(|error| {
                failed(
                    &format!("cannot mount the live mount {}", mount.name),
                    error,
                )
            })?;
            live.insert(
                mount.name.clone(),
                Live {
                    generation: request.generation,
                    path,
                    mounted: true,
                },
            );
        }
        Ok(MountNfsResponse {
            names: request
                .mounts
                .iter()
                .map(|mount| mount.name.clone())
                .collect(),
        })
    }

    /// Answers `unmount_nfs`: each mount unmounted strictly, its placeholder left in place; a
    /// busy one refuses, naming its holders, and what was unmounted before it stays unmounted
    /// (the guest runs on; a later `mount_nfs` mounts it again).
    pub fn unmount_nfs(
        &self,
        sys: &dyn MountSys,
        request: &UnmountNfsRequest,
    ) -> Result<UnmountNfsResponse, AgentError> {
        let mut live = self.live.lock();
        for name in &request.names {
            let Some(held) = live.get_mut(name) else {
                continue;
            };
            if !held.mounted {
                continue;
            }
            let mounts = self.mounts(sys)?;
            if top(&mounts, &held.path).is_some_and(is_nfs) {
                sys.unmount(&held.path, false).map_err(|error| {
                    busy_or_failed(sys, &held.path, &format!("the live mount {name}"), error)
                })?;
            }
            held.mounted = false;
        }
        Ok(UnmountNfsResponse {
            names: request.names.clone(),
        })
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
        let mounts = self.mounts(sys)?;
        if !top(&mounts, TOOLKITS_TREE).is_some_and(is_nfs) {
            sys.make_dir(TOOLKITS_TREE)
                .map_err(|error| failed("cannot make the toolkits' tree", error))?;
            sys.mount(
                &nfs_source(server, "/mounts"),
                TOOLKITS_TREE,
                "nfs",
                Flags {
                    read_only: true,
                    nodev: true,
                    nosuid: true,
                    ..Flags::default()
                },
                &nfs_data(server, port, &tree_options(TOOLKIT_TREE_CACHE)),
            )
            .map_err(|error| failed("cannot mount the toolkits' tree", error))?;
        }
        let uppers = if top(&mounts, agentrun_guest_wire::boot::STORAGE_ROOT).is_some() {
            TOOLKIT_UPPERS
        } else {
            TOOLKIT_UPPERS_ON_ROOT
        };
        let mut paths = Vec::with_capacity(targets.len());
        for (mount, path) in targets {
            let mounts = self.mounts(sys)?;
            if top(&mounts, &path).is_some() {
                // In place already: kept.
                paths.push(path);
                continue;
            }
            let lower = format!("{TOOLKITS_TREE}/{}", mount.index);
            sys.make_dir(&path)
                .map_err(|error| failed(&format!("cannot make {path}"), error))?;
            match mount.mode {
                ToolkitGuestMountMode::Ro => sys
                    .bind(&lower, &path, true)
                    .map_err(|error| failed(&format!("cannot bind {lower}"), error))?,
                ToolkitGuestMountMode::Rw => {
                    let base = format!("{uppers}/{}", mount.toolkit);
                    let upper = format!("{base}/upper");
                    let work = format!("{base}/work");
                    for dir in [&upper, &work] {
                        sys.make_dir(dir)
                            .map_err(|error| failed(&format!("cannot make {dir}"), error))?;
                    }
                    let root = sys
                        .attributes(&lower)
                        .map_err(|error| failed(&format!("cannot read {lower}"), error))?;
                    sys.set_attributes(&upper, Some(root.mode), Some((root.uid, root.gid)))
                        .map_err(|error| failed(&format!("cannot set {upper}"), error))?;
                    sys.mount(
                        "agentrun-toolkit",
                        &path,
                        "overlay",
                        Flags::default(),
                        &format!(
                            "lowerdir={lower},upperdir={upper},workdir={work},{TOOLKIT_OVERLAY}"
                        ),
                    )
                    .map_err(|error| {
                        failed(&format!("cannot mount the toolkit at {path}"), error)
                    })?;
                }
            }
            paths.push(path);
        }
        Ok(MountToolkitsResponse { paths })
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
        let mounts = self.mounts(sys)?;
        if !top(&mounts, &path).is_some_and(is_nfs) {
            if !holds_placeholder(&mounts, &path) {
                self.place(sys, &path, PLACEHOLDER_SOURCE)?;
            }
            sys.mount(
                &nfs_source(server, "/exports"),
                &path,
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
        if !sys.exists(&exported) {
            return Err(agentrun_agent_core::not_found(format!(
                "the export {} is not in the tree",
                request.name
            )));
        }
        Ok(MountExportResponse { path: exported })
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
                let passwd = sys.read_text("/etc/passwd").unwrap_or_default();
                Some(resolve_owner(owner, &passwd).ok_or_else(|| {
                    invalid(format!("the image lists no user {owner:?} to own the disk"))
                })?)
            }
            None => None,
        };
        let mode = request.root.as_ref().and_then(|root| root.mode);
        if mode.is_some_and(|mode| mode > 0o7777) {
            return Err(invalid("a disk root's mode is past 0o7777"));
        }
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
                && top(&mounts, &path)
                    .is_some_and(|mount| !holds_placeholder(&mounts, &mount.point))
            {
                return Ok(MountBlockResponse {
                    name: request.name.clone(),
                    guest_path: path,
                });
            }
        }
        let mounts = self.mounts(sys)?;
        if holds_placeholder(&mounts, &path) {
            sys.unmount(&path, false)
                .map_err(|error| failed(&format!("cannot take the parked {path} away"), error))?;
        }
        sys.make_dir(&path)
            .map_err(|error| failed(&format!("cannot make {path}"), error))?;
        let data = match request.fs {
            BlockFilesystem::Ext4 => "noinit_itable",
            BlockFilesystem::Xfs => "",
        };
        sys.mount(
            &request.device,
            &path,
            request.fs.as_str(),
            Flags {
                nodev: true,
                nosuid: true,
                ..Flags::default()
            },
            data,
        )
        .map_err(|error| failed(&format!("cannot mount {}", request.device), error))?;
        if (mode.is_some() || owner.is_some())
            && let Err(error) = sys.set_attributes(&path, mode, owner)
        {
            let _ = sys.unmount(&path, false);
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
            let mounts = self.mounts(sys)?;
            let found = top(&mounts, &path)
                .is_some_and(|line| line.filesystem == "virtiofs" && line.source == mount.tag);
            if !found {
                sys.make_dir(&path)
                    .map_err(|error| failed(&format!("cannot make {path}"), error))?;
                let flags = Flags {
                    read_only: mount.read_only,
                    nodev: true,
                    nosuid: true,
                    noexec: false,
                    synchronous: false,
                };
                let deadline = std::time::Instant::now() + FILESYSTEM_TAG_WAIT;
                loop {
                    match sys.mount(&mount.tag, &path, "virtiofs", flags, "") {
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
            let mounts = self.mounts(sys)?;
            if top(&mounts, &path)
                .is_some_and(|line| line.filesystem == "virtiofs" && line.source == mount.tag)
            {
                sys.unmount(&path, false).map_err(|error| {
                    busy_or_failed(sys, &path, &format!("the filesystem {}", mount.tag), error)
                })?;
            }
            tags.push(mount.tag.clone());
        }
        Ok(UnmountFilesystemsResponse { tags })
    }

    /// Answers `unmount_block`.
    pub fn unmount_block(
        &self,
        sys: &dyn MountSys,
        request: &UnmountBlockRequest,
    ) -> Result<UnmountBlockResponse, AgentError> {
        let mut blocks = self.blocks.lock();
        let Some(held) = blocks.get_mut(&request.name) else {
            return Ok(UnmountBlockResponse {
                name: request.name.clone(),
                device: None,
            });
        };
        if held.mounted {
            let mounts = self.mounts(sys)?;
            if top(&mounts, &held.path).is_some_and(|mount| mount.source == held.device) {
                sys.unmount(&held.path, false).map_err(|error| {
                    busy_or_failed(
                        sys,
                        &held.path,
                        &format!("the scratch disk {}", request.name),
                        error,
                    )
                })?;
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

/// A refused unmount: busy, naming its holders, or another failure.
fn busy_or_failed(sys: &dyn MountSys, path: &str, what: &str, error: io::Error) -> AgentError {
    if error.raw_os_error() == Some(16) {
        let holders = sys.holders(path);
        agentrun_agent_core::conflict(format!(
            "{what} is busy: held by {}",
            if holders.is_empty() {
                "an unnamed process".to_owned()
            } else {
                holders.join(", ")
            }
        ))
    } else {
        failed(&format!("cannot unmount {what}"), error)
    }
}

/// The kernel's mounts, on Linux.
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelMounts;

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
        ] {
            if on {
                bits |= bit;
            }
        }
        let data = std::ffi::CString::new(data).map_err(|_| io::ErrorKind::InvalidInput)?;
        rustix::mount::mount(source, target, fstype, bits, data.as_c_str()).map_err(io::Error::from)
    }

    fn bind(&self, source: &str, target: &str, read_only: bool) -> io::Result<()> {
        use rustix::mount::MountFlags;
        rustix::mount::mount_bind(source, target)?;
        if read_only {
            let flags =
                MountFlags::BIND | MountFlags::RDONLY | MountFlags::NODEV | MountFlags::NOSUID;
            if let Err(error) = rustix::mount::mount_remount(target, flags, c"") {
                let _ = rustix::mount::unmount(target, rustix::mount::UnmountFlags::DETACH);
                return Err(error.into());
            }
        }
        Ok(())
    }

    fn unmount(&self, target: &str, force_detach: bool) -> io::Result<()> {
        use rustix::mount::UnmountFlags;
        let flags = if force_detach {
            UnmountFlags::FORCE | UnmountFlags::DETACH
        } else {
            UnmountFlags::empty()
        };
        rustix::mount::unmount(target, flags).map_err(io::Error::from)
    }

    fn make_dir(&self, path: &str) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }

    fn attributes(&self, path: &str) -> io::Result<Attributes> {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::metadata(path)?;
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
        if let Some((uid, gid)) = owner {
            std::os::unix::fs::chown(path, Some(uid), Some(gid))?;
        }
        if let Some(mode) = mode {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
        }
        Ok(())
    }

    fn exists(&self, path: &str) -> bool {
        std::fs::symlink_metadata(path).is_ok()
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

    fn holders(&self, path: &str) -> Vec<String> {
        holders_in("/proc", path)
    }

    fn read_text(&self, path: &str) -> io::Result<String> {
        std::fs::read_to_string(path)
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

    fn exists(&self, _: &str) -> bool {
        false
    }

    fn flush_device(&self, _: &str) -> io::Result<()> {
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
/// at or under `path`, as `<pid> (<command>)`.
pub fn holders_in(proc: &str, path: &str) -> Vec<String> {
    let under = |target: &std::path::Path| {
        let target = target.to_string_lossy();
        target == path || target.starts_with(&format!("{path}/"))
    };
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
        let mut links: Vec<std::path::PathBuf> = vec![dir.join("cwd"), dir.join("root")];
        if let Ok(fds) = std::fs::read_dir(dir.join("fd")) {
            links.extend(fds.flatten().map(|fd| fd.path()));
        }
        let holds = links
            .iter()
            .filter_map(|link| std::fs::read_link(link).ok())
            .any(|target| under(&target));
        if holds {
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

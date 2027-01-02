//! Workspaces: an overlay over a base directory, which a sandbox writes into, and whose changes are
//! read as an image layer, committed to the base or dropped as a whole.
//!
//! The upper is a directory of root's alone on the root's disk: an overlay takes none on an overlay.
//! The base is opened once, over no link, and its descriptor is the overlay's lower. One user at a
//! time holds a workspace, a process or a request; every other is refused, and may try again. A
//! commit ends the workspace. One that failed on its way leaves it, and repeats what it did when it
//! is asked again.

use std::collections::HashMap;
use std::io::{Error, ErrorKind, Write};
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use agentrun_guest_wire::operations::{
    WorkspaceCommitResponse, WorkspaceCreateRequest, WorkspaceCreateResponse,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode};
use parking_lot::Mutex;

/// The most workspaces a guest has: each keeps a mount and a descriptor.
pub const WORKSPACES_MOST: usize = 64;
/// How deep the directories of a workspace's changes may lie in each other.
pub const DEEP_MOST: usize = 128;
/// Where the uppers live on a root with a disk of its own under it, and on one that is a disk.
const ON_STORAGE: &str = "/run/agentrun-storage/root/workspaces";
const ON_ROOT: &str = "/var/lib/agentrun/workspaces";
/// Where the overlays are mounted: a guest user that knows a workspace's ID reaches it.
const VIEWS: &str = "/run/agentrun-workspaces";

/// Where a guest's workspaces lie.
#[derive(Clone, Debug)]
pub(crate) struct Places {
    /// The uppers, each under its workspace's ID.
    pub uppers: PathBuf,
    /// What is on its way out, each under a name of its own.
    pub leaving: PathBuf,
    /// The overlays, each under its workspace's ID.
    pub views: PathBuf,
}

/// A workspace.
#[derive(Debug)]
struct Made {
    /// The directory it was made over, as it was opened then.
    base: OwnedFd,
    /// Whether a process or a request has it.
    is_held: AtomicBool,
    /// Whether its overlay is mounted: not where a commit failed, and the mount after it too.
    is_mounted: AtomicBool,
}

/// The guest's workspaces.
#[derive(Debug)]
pub struct Workspaces {
    places: Places,
    /// None for one that is being made.
    made: Mutex<HashMap<String, Option<Arc<Made>>>>,
    left: AtomicU64,
}

/// A workspace that nobody else has until this is dropped.
#[derive(Debug)]
pub(crate) struct Held {
    made: Arc<Made>,
    /// Where its overlay is mounted.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) view: String,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.made.is_held.store(false, Ordering::Release);
    }
}

fn unknown(id: &str) -> AgentError {
    agentrun_agent_core::not_found(format!("the guest has no workspace `{id}`"))
}

/// The refusal of a workspace that somebody has: the same request may succeed later.
fn busy(id: &str) -> AgentError {
    AgentError {
        code: AgentErrorCode::Conflict,
        message: format!("the workspace `{id}` is in use"),
        retryable: true,
    }
}

fn failed(what: &str, error: &Error) -> AgentError {
    let why = format!("{what}: {error}");
    match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded | ErrorKind::OutOfMemory => {
            agentrun_agent_core::exhausted(why)
        }
        ErrorKind::Unsupported => agentrun_agent_core::unsupported(why),
        _ => agentrun_agent_core::internal(why),
    }
}

impl Workspaces {
    /// The guest's own. What an earlier boot left is taken away meanwhile, on a thread of its own.
    pub fn of_guest() -> Arc<Workspaces> {
        let storage = Path::new(agentrun_guest_wire::boot::STORAGE_ROOT);
        let uppers = if storage.is_dir() {
            ON_STORAGE
        } else {
            ON_ROOT
        };
        let workspaces = Arc::new(Workspaces::at(Places {
            uppers: uppers.into(),
            leaving: format!("{uppers}.leaving").into(),
            views: VIEWS.into(),
        }));
        // A guest that never had one pays two looks.
        let places = &workspaces.places;
        if places.uppers.is_dir() || places.leaving.is_dir() {
            let _ = workspaces.leave(&places.uppers);
            let clearing = Arc::clone(&workspaces);
            let started = std::thread::Builder::new()
                .name("agentrun-clear".to_owned())
                .spawn(move || clearing.clear());
            if let Err(error) = started {
                crate::log::line(&format!("an earlier boot's workspaces stay: {error}"));
            }
        }
        workspaces
    }

    pub(crate) fn at(places: Places) -> Workspaces {
        Workspaces {
            places,
            made: Mutex::default(),
            left: AtomicU64::new(0),
        }
    }

    /// Answers `create_workspace`. Blocks.
    pub(crate) fn create(
        &self,
        request: &WorkspaceCreateRequest,
    ) -> Result<WorkspaceCreateResponse, AgentError> {
        crate::within::absolute(&request.base_path)?;
        let id = match &request.workspace_id {
            Some(id) => id.clone(),
            None => fresh_id()?,
        };
        {
            let mut made = self.made.lock();
            if made.contains_key(&id) {
                return Err(agentrun_agent_core::conflict(format!(
                    "the workspace `{id}` exists"
                )));
            }
            if made.len() >= WORKSPACES_MOST {
                return Err(agentrun_agent_core::exhausted(format!(
                    "the guest has {WORKSPACES_MOST} workspaces, its most"
                )));
            }
            made.insert(id.clone(), None);
        }
        let result = self.make(&id, &request.base_path);
        let mut made = self.made.lock();
        match result {
            Ok(whole) => {
                made.insert(id.clone(), Some(Arc::new(whole)));
                Ok(WorkspaceCreateResponse { workspace_id: id })
            }
            Err(error) => {
                made.remove(&id);
                Err(error)
            }
        }
    }

    fn make(&self, id: &str, base: &str) -> Result<Made, AgentError> {
        let opened = system::open_base(base).map_err(|error| {
            let why = format!("cannot make a workspace over {base}: {error}");
            match error.raw_os_error() {
                Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP) => {
                    agentrun_agent_core::invalid(why)
                }
                _ => failed("cannot open the base", &error),
            }
        })?;
        let made = system::lay(&self.places, id, &opened);
        if let Err(error) = made {
            let _ = self.drop_changes(id);
            return Err(failed(
                &format!("cannot make a workspace over {base}"),
                &error,
            ));
        }
        Ok(Made {
            base: opened,
            is_held: AtomicBool::new(false),
            is_mounted: AtomicBool::new(true),
        })
    }

    /// Has the workspace `id` for its one user.
    pub(crate) fn hold(&self, id: &str) -> Result<Held, AgentError> {
        let made = self.made.lock();
        let made = match made.get(id) {
            None => return Err(unknown(id)),
            Some(None) => return Err(busy(id)),
            Some(Some(made)) => Arc::clone(made),
        };
        if made.is_held.swap(true, Ordering::AcqRel) {
            return Err(busy(id));
        }
        Ok(Held {
            made,
            view: self.places.views.join(id).to_string_lossy().into_owned(),
        })
    }

    /// Has the workspace `id` for a process, which needs its overlay.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn hold_for_process(&self, id: &str) -> Result<Held, AgentError> {
        let held = self.hold(id)?;
        if !held.made.is_mounted.load(Ordering::Acquire) {
            system::mount(&self.places, id, &held.made.base)
                .map_err(|error| failed("cannot mount the workspace", &error))?;
            held.made.is_mounted.store(true, Ordering::Release);
        }
        Ok(held)
    }

    /// Writes the changes of the workspace `id` to `out` as an image layer of at most `most` bytes;
    /// answers the layer's. Blocks.
    pub(crate) fn diff(&self, id: &str, out: &mut dyn Write, most: u64) -> Result<u64, AgentError> {
        let _held = self.hold(id)?;
        system::diff(&self.places, id, out, most).map_err(|error| {
            let why = format!("cannot read the changes of the workspace `{id}`");
            if (error.get_ref()).is_some_and(|inner| inner.is::<crate::layer::TooLarge>()) {
                // The same again would be as large.
                return agentrun_agent_core::conflict(format!("{why}: {error}"));
            }
            failed(&why, &error)
        })
    }

    /// Writes the changes of the workspace `id` into its base and ends it. Blocks.
    pub(crate) fn commit(&self, id: &str) -> Result<WorkspaceCommitResponse, AgentError> {
        let held = self.hold(id)?;
        if held.made.is_mounted.load(Ordering::Acquire) {
            system::unmount(&self.places, id, false).map_err(|error| match error.kind() {
                ErrorKind::ResourceBusy => busy(id),
                _ => failed("cannot unmount the workspace", &error),
            })?;
            held.made.is_mounted.store(false, Ordering::Release);
        }
        match system::commit(&self.places, id, &held.made.base) {
            Ok((files_changed, bytes_written)) => {
                self.forget(id);
                Ok(WorkspaceCommitResponse {
                    bytes_written,
                    files_changed,
                    workspace_id: id.to_owned(),
                })
            }
            Err(error) => {
                if system::mount(&self.places, id, &held.made.base).is_ok() {
                    held.made.is_mounted.store(true, Ordering::Release);
                }
                Err(failed(
                    &format!("the commit of the workspace `{id}` broke off"),
                    &error,
                ))
            }
        }
    }

    /// Drops the workspace `id` with its changes; answers whether there was one. Blocks.
    pub(crate) fn delete(&self, id: &str) -> Result<bool, AgentError> {
        let held = match self.hold(id) {
            Ok(held) => held,
            Err(error) if error.code == AgentErrorCode::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        if held.made.is_mounted.load(Ordering::Acquire) {
            // Whoever still stands in it keeps what it holds, and nobody reaches it any more.
            system::unmount(&self.places, id, true)
                .map_err(|error| failed("cannot unmount the workspace", &error))?;
            held.made.is_mounted.store(false, Ordering::Release);
        }
        self.forget(id);
        Ok(true)
    }

    /// Takes away what lies under the ID of a workspace that is no more, then the ID itself.
    fn forget(&self, id: &str) {
        if let Err(error) = self.drop_changes(id) {
            crate::log::line(&format!("the changes of a workspace stay: {error}"));
        }
        self.made.lock().remove(id);
    }

    fn drop_changes(&self, id: &str) -> std::io::Result<()> {
        let _ = std::fs::remove_dir(self.places.views.join(id));
        self.leave(&self.places.uppers.join(id))?;
        self.clear();
        Ok(())
    }

    /// Moves `path` out of the way at once, for [`Workspaces::clear`] to take it away.
    fn leave(&self, path: &Path) -> std::io::Result<()> {
        if !path.exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.places.leaving)?;
        loop {
            let name = self.left.fetch_add(1, Ordering::Relaxed).to_string();
            let to = self.places.leaving.join(name);
            // What an earlier boot left there has the same names.
            if !to.exists() {
                return std::fs::rename(path, to);
            }
        }
    }

    /// Takes away what is on its way out.
    fn clear(&self) {
        if let Err(error) = system::clear(&self.places.leaving) {
            crate::log::line(&format!("a workspace's changes stay on the disk: {error}"));
        }
    }
}

/// An ID for a workspace whose caller named none.
fn fresh_id() -> Result<String, AgentError> {
    let uuid = std::fs::read_to_string("/proc/sys/kernel/random/uuid")
        .map_err(|error| failed("cannot name a workspace", &error))?;
    Ok(uuid.trim().replace('-', ""))
}

#[cfg(not(target_os = "linux"))]
mod system {
    use std::io::{ErrorKind, Result, Write};
    use std::os::fd::OwnedFd;
    use std::path::Path;

    use super::Places;

    pub(super) fn open_base(_: &str) -> Result<OwnedFd> {
        Err(ErrorKind::Unsupported.into())
    }

    pub(super) fn lay(_: &Places, _: &str, _: &OwnedFd) -> Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub(super) fn mount(_: &Places, _: &str, _: &OwnedFd) -> Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub(super) fn unmount(_: &Places, _: &str, _: bool) -> Result<()> {
        Err(ErrorKind::Unsupported.into())
    }

    pub(super) fn diff(_: &Places, _: &str, _: &mut dyn Write, _: u64) -> Result<u64> {
        Err(ErrorKind::Unsupported.into())
    }

    pub(super) fn commit(_: &Places, _: &str, _: &OwnedFd) -> Result<(u64, u64)> {
        Err(ErrorKind::Unsupported.into())
    }

    pub(super) fn clear(_: &Path) -> Result<()> {
        Ok(())
    }
}

/// The overlays and the walks. A walk goes from descriptor to descriptor and over no link: what
/// runs in the guest may change the base meanwhile, and no name of it leads the walk elsewhere.
#[cfg(target_os = "linux")]
pub(crate) mod system {
    use std::ffi::{CStr, CString};
    use std::fs::File;
    use std::io::{Error, ErrorKind, Result, Write};
    use std::os::fd::{AsFd as _, AsRawFd as _, OwnedFd};
    use std::path::Path;

    use rustix::fs::{
        AtFlags, CWD, Dir, FileType, Gid, Mode, OFlags, ResolveFlags, Stat, Timespec, Timestamps,
        Uid,
    };
    use rustix::io::Errno;
    use rustix::mount::{MountFlags, UnmountFlags};

    use super::{DEEP_MOST, Places};
    use crate::layer::{Attributes, Kind, Layer};

    /// The source that a workspace's overlay names.
    const SOURCE: &str = "agentrun-workspace";
    const OPAQUE: &str = "trusted.overlay.opaque";
    const WHITEOUT: &str = "trusted.overlay.whiteout";
    /// What a file of a commit is called until it has its name; the workspace's ID follows, so that
    /// two commits into one directory do not meet.
    const COMING: &str = ".agentrun-commit-";

    const DIRECTORY: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);

    /// Opens the directory `path`, over no link.
    pub(crate) fn open_base(path: &str) -> Result<OwnedFd> {
        Ok(rustix::fs::openat2(
            CWD,
            path,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_MAGICLINKS,
        )?)
    }

    /// Makes the directory `path` of root's alone, and those above it where they are missing.
    fn make_own(path: &Path, mode: u32) -> Result<()> {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
        if let Some(above) = path.parent() {
            std::fs::create_dir_all(above)?;
        }
        match std::fs::DirBuilder::new().mode(mode).create(path) {
            Err(error) if error.kind() != ErrorKind::AlreadyExists => return Err(error),
            _ => {}
        }
        // Whatever the agent's own mask is.
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }

    /// Makes the directories of the workspace `id` and mounts it over `base`.
    pub(crate) fn lay(places: &Places, id: &str, base: &OwnedFd) -> Result<()> {
        make_own(&places.uppers, 0o700)?;
        make_own(&places.views, 0o711)?;
        let own = places.uppers.join(id);
        make_own(&own, 0o700)?;
        make_own(&own.join("work"), 0o700)?;
        let upper = own.join("upper");
        make_own(&upper, 0o700)?;
        // The overlay's root is the upper's, and looks as the base does.
        let upper = File::open(&upper)?;
        let of = rustix::fs::fstat(base)?;
        rustix::fs::fchown(
            &upper,
            Some(Uid::from_raw(of.st_uid)),
            Some(Gid::from_raw(of.st_gid)),
        )?;
        rustix::fs::fchmod(&upper, Mode::from_raw_mode(of.st_mode))?;
        make_own(&places.views.join(id), 0o711)?;
        mount(places, id, base)
    }

    pub(crate) fn mount(places: &Places, id: &str, base: &OwnedFd) -> Result<()> {
        let own = places.uppers.join(id);
        let options = format!(
            "lowerdir=/proc/self/fd/{},upperdir={},workdir={},{}",
            base.as_raw_fd(),
            own.join("upper").display(),
            own.join("work").display(),
            crate::storage::TOOLKIT_OVERLAY
        );
        let options = CString::new(options)?;
        Ok(rustix::mount::mount(
            SOURCE,
            places.views.join(id),
            "overlay",
            MountFlags::NODEV | MountFlags::NOSUID,
            options.as_c_str(),
        )?)
    }

    pub(crate) fn unmount(places: &Places, id: &str, detach: bool) -> Result<()> {
        let mut flags = UnmountFlags::NOFOLLOW;
        if detach {
            flags |= UnmountFlags::DETACH;
        }
        match rustix::mount::unmount(places.views.join(id), flags) {
            // The guest's root took it away itself.
            Ok(()) | Err(Errno::INVAL) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn open_upper(places: &Places, id: &str) -> Result<OwnedFd> {
        let upper = places.uppers.join(id).join("upper");
        Ok(rustix::fs::open(upper, DIRECTORY, Mode::empty())?)
    }

    /// The names in a directory, in their order.
    fn names(dir: &OwnedFd) -> Result<Vec<CString>> {
        let mut names = Vec::new();
        for entry in Dir::read_from(dir)? {
            let entry = entry?;
            if !matches!(entry.file_name().to_bytes(), b"." | b"..") {
                names.push(entry.file_name().to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    fn kind_of(stat: &Stat) -> FileType {
        FileType::from_raw_mode(stat.st_mode)
    }

    fn look(dir: &OwnedFd, name: &CStr) -> rustix::io::Result<Stat> {
        rustix::fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)
    }

    /// The value of an overlay's own attribute, as far as one byte; none where there is none.
    fn mark(fd: &OwnedFd, name: &str) -> Result<Option<u8>> {
        let mut value = [0u8; 8];
        match rustix::fs::fgetxattr(fd, name, &mut value[..]) {
            Ok(0) => Ok(Some(0)),
            Ok(_) => Ok(Some(value[0])),
            Err(Errno::NODATA | Errno::NOTSUP) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// An entry of an upper.
    enum Found {
        /// The name is gone: a character device 0/0, or an empty file with a mark.
        Gone,
        /// A directory, and whether it took the place of all that was there.
        Directory(OwnedFd, bool),
        File(File),
        Link(CString),
        Fifo,
        Socket,
    }

    fn find(dir: &OwnedFd, name: &CStr, stat: &Stat) -> Result<Found> {
        Ok(match kind_of(stat) {
            FileType::CharacterDevice if stat.st_rdev == 0 => Found::Gone,
            FileType::Directory => {
                let opened = rustix::fs::openat(dir, name, DIRECTORY, Mode::empty())?;
                let is_whole = mark(&opened, OPAQUE)? == Some(b'y');
                Found::Directory(opened, is_whole)
            }
            FileType::RegularFile => {
                // Who knows the workspace's ID may have put a pipe in its place meanwhile, whose
                // open would wait for a writer.
                let flags = OFlags::RDONLY | OFlags::NONBLOCK;
                let flags = flags | OFlags::NOFOLLOW | OFlags::CLOEXEC;
                let opened = rustix::fs::openat(dir, name, flags, Mode::empty())?;
                if stat.st_size == 0 && mark(&opened, WHITEOUT)?.is_some() {
                    Found::Gone
                } else {
                    Found::File(opened.into())
                }
            }
            FileType::Symlink => Found::Link(rustix::fs::readlinkat(dir, name, Vec::new())?),
            FileType::Fifo => Found::Fifo,
            FileType::Socket => Found::Socket,
            _ => {
                // A sandbox makes no device: it is on a mount without them and has no capability.
                return Err(Error::other(format!("{name:?} is a device")));
            }
        })
    }

    fn too_deep() -> Error {
        Error::other(format!(
            "more than {DEEP_MOST} directories lie in each other"
        ))
    }

    pub(crate) fn diff(places: &Places, id: &str, out: &mut dyn Write, most: u64) -> Result<u64> {
        let mut layer = Layer::new(out, most);
        add(&mut layer, &open_upper(places, id)?, &mut Vec::new(), 0)?;
        layer.end()
    }

    /// Adds what lies in `dir`, whose path is `path`: empty, or with a slash at its end.
    fn add(layer: &mut Layer<'_>, dir: &OwnedFd, path: &mut Vec<u8>, deep: usize) -> Result<()> {
        if deep > DEEP_MOST {
            return Err(too_deep());
        }
        let before = path.len();
        for name in names(dir)? {
            let stat = look(dir, &name)?;
            let of = Attributes {
                mode: stat.st_mode & 0o7777,
                uid: stat.st_uid,
                gid: stat.st_gid,
                changed: u64::try_from(stat.st_mtime).unwrap_or(0),
            };
            let found = find(dir, &name, &stat)?;
            if matches!(found, Found::Gone) {
                path.extend_from_slice(b".wh.");
            }
            path.extend_from_slice(name.to_bytes());
            match found {
                Found::Gone => layer.entry(path, Kind::File(0), Attributes::default())?,
                Found::Directory(opened, is_whole) => {
                    path.push(b'/');
                    layer.entry(path, Kind::Directory, of)?;
                    if is_whole {
                        let all = [path, &b".wh..wh..opq"[..]].concat();
                        layer.entry(&all, Kind::File(0), Attributes::default())?;
                    }
                    add(layer, &opened, path, deep + 1)?;
                }
                Found::File(mut file) => {
                    let size = u64::try_from(stat.st_size).unwrap_or(0);
                    layer.entry(path, Kind::File(size), of)?;
                    layer.content(&mut file, size)?;
                }
                Found::Link(target) => layer.entry(path, Kind::Link(target.to_bytes()), of)?,
                Found::Fifo => layer.entry(path, Kind::Fifo, of)?,
                // A layer holds none.
                Found::Socket => {}
            }
            path.truncate(before);
        }
        Ok(())
    }

    /// Writes the changes of the workspace `id` into `base`; answers the files that changed and the
    /// bytes that were written.
    pub(crate) fn commit(places: &Places, id: &str, base: &OwnedFd) -> Result<(u64, u64)> {
        let upper = open_upper(places, id)?;
        let base = rustix::fs::openat(base, c".", DIRECTORY, Mode::empty())?;
        let mut commit = Commit {
            coming: CString::new(format!("{COMING}{id}"))?,
            files: 0,
            bytes: 0,
        };
        commit.merge(&upper, &base, 0)?;
        commit.take_attributes(&rustix::fs::fstat(&upper)?, &base)?;
        Ok((commit.files, commit.bytes))
    }

    struct Commit {
        coming: CString,
        files: u64,
        bytes: u64,
    }

    impl Commit {
        /// Writes what lies in `upper` into `base`.
        fn merge(&mut self, upper: &OwnedFd, base: &OwnedFd, deep: usize) -> Result<()> {
            if deep > DEEP_MOST {
                return Err(too_deep());
            }
            for name in names(upper)? {
                let stat = look(upper, &name)?;
                match find(upper, &name, &stat)? {
                    Found::Gone => {
                        if remove(base, &name, 0)? {
                            self.files += 1;
                        }
                    }
                    Found::Directory(from, is_whole) => {
                        let into = self.directory(base, &name, is_whole)?;
                        self.merge(&from, &into, deep + 1)?;
                        self.take_attributes(&stat, &into)?;
                    }
                    Found::File(mut from) => {
                        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL;
                        let flags = flags | OFlags::NOFOLLOW | OFlags::CLOEXEC;
                        self.make_way(base);
                        let own_alone = Mode::RUSR | Mode::WUSR;
                        let to = rustix::fs::openat(base, &self.coming, flags, own_alone)?;
                        let mut to = File::from(to);
                        self.bytes += std::io::copy(&mut from, &mut to)?;
                        own(&to, &stat)?;
                        rustix::fs::fchmod(&to, plain(&stat))?;
                        rustix::fs::futimens(&to, &times(&stat))?;
                        self.place(base, &name)?;
                    }
                    Found::Link(target) => {
                        self.make_way(base);
                        rustix::fs::symlinkat(target, base, &self.coming)?;
                        own_by_name(base, &self.coming, &stat)?;
                        self.place(base, &name)?;
                    }
                    Found::Fifo => {
                        self.make_way(base);
                        let mode = plain(&stat);
                        rustix::fs::mknodat(base, &self.coming, FileType::Fifo, mode, 0)?;
                        own_by_name(base, &self.coming, &stat)?;
                        self.place(base, &name)?;
                    }
                    // Nobody listens on it any more.
                    Found::Socket => {}
                }
            }
            Ok(())
        }

        /// Removes what a commit that broke off left.
        fn make_way(&self, base: &OwnedFd) {
            let _ = rustix::fs::unlinkat(base, &self.coming, AtFlags::empty());
        }

        /// Gives what was written its name, in the place of whatever has it.
        fn place(&mut self, base: &OwnedFd, name: &CStr) -> Result<()> {
            if let Ok(there) = look(base, name)
                && kind_of(&there) == FileType::Directory
            {
                remove(base, name, 0)?;
            }
            rustix::fs::renameat(base, &self.coming, base, name)?;
            self.files += 1;
            Ok(())
        }

        /// The directory `name` of `base` that the upper's goes into: the base's own, or a new one
        /// where the base has none or the upper's takes the place of all that was there.
        fn directory(&mut self, base: &OwnedFd, name: &CStr, is_whole: bool) -> Result<OwnedFd> {
            if is_whole {
                remove(base, name, 0)?;
            }
            match rustix::fs::openat(base, name, DIRECTORY, Mode::empty()) {
                Ok(there) => return Ok(there),
                Err(Errno::NOENT) => {}
                Err(Errno::NOTDIR | Errno::LOOP) => {
                    return Err(Error::other(format!(
                        "{name:?} of the base is a directory no more"
                    )));
                }
                Err(error) => return Err(error.into()),
            }
            rustix::fs::mkdirat(base, name, Mode::RWXU)?;
            self.files += 1;
            Ok(rustix::fs::openat(base, name, DIRECTORY, Mode::empty())?)
        }

        /// Gives a directory of the base the owner and the mode of the upper's, where they differ.
        fn take_attributes(&self, of: &Stat, to: &OwnedFd) -> Result<()> {
            let there = rustix::fs::fstat(to)?;
            if (there.st_uid, there.st_gid) != (of.st_uid, of.st_gid) {
                own(to, of)?;
            }
            if there.st_mode != of.st_mode {
                rustix::fs::fchmod(to, plain(of))?;
            }
            Ok(())
        }
    }

    fn own(fd: impl std::os::fd::AsFd, of: &Stat) -> Result<()> {
        Ok(rustix::fs::fchown(
            fd,
            Some(Uid::from_raw(of.st_uid)),
            Some(Gid::from_raw(of.st_gid)),
        )?)
    }

    fn own_by_name(base: &OwnedFd, name: &CStr, of: &Stat) -> Result<()> {
        Ok(rustix::fs::chownat(
            base,
            name,
            Some(Uid::from_raw(of.st_uid)),
            Some(Gid::from_raw(of.st_gid)),
            AtFlags::SYMLINK_NOFOLLOW,
        )?)
    }

    /// The mode without setuid and setgid, which a command of a sandbox gives nobody.
    fn plain(of: &Stat) -> Mode {
        Mode::from_raw_mode(of.st_mode & 0o1777)
    }

    fn times(of: &Stat) -> Timestamps {
        let changed = Timespec {
            tv_sec: of.st_mtime,
            tv_nsec: i64::try_from(of.st_mtime_nsec).unwrap_or(0),
        };
        Timestamps {
            last_access: changed,
            last_modification: changed,
        }
    }

    /// Removes `name` with everything in it; answers whether it was there.
    fn remove(dir: &OwnedFd, name: &CStr, deep: usize) -> Result<bool> {
        if deep > DEEP_MOST {
            return Err(too_deep());
        }
        match rustix::fs::unlinkat(dir, name, AtFlags::empty()) {
            Ok(()) => return Ok(true),
            Err(Errno::NOENT) => return Ok(false),
            Err(Errno::ISDIR | Errno::PERM) => {}
            Err(error) => return Err(error.into()),
        }
        let inner = rustix::fs::openat(dir, name, DIRECTORY, Mode::empty())?;
        for entry in names(&inner)? {
            remove(&inner, &entry, deep + 1)?;
        }
        rustix::fs::unlinkat(dir, name, AtFlags::REMOVEDIR)?;
        Ok(true)
    }

    /// Removes everything in the directory `path`, however deep it lies: a directory's own ones are
    /// first moved up to `path`, so that a few descriptors do.
    pub(crate) fn clear(path: &Path) -> Result<()> {
        let top = match rustix::fs::open(path, DIRECTORY, Mode::empty()) {
            Ok(top) => top,
            Err(Errno::NOENT) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let mut moved = 0u64;
        loop {
            let found = names(&top)?;
            if found.is_empty() {
                return Ok(());
            }
            for name in found {
                match rustix::fs::unlinkat(&top, &name, AtFlags::empty()) {
                    // Another clear may have been quicker.
                    Ok(()) | Err(Errno::NOENT) => continue,
                    Err(Errno::ISDIR | Errno::PERM) => {}
                    Err(error) => return Err(error.into()),
                }
                let dir = match rustix::fs::openat(&top, &name, DIRECTORY, Mode::empty()) {
                    Ok(dir) => dir,
                    Err(Errno::NOENT) => continue,
                    Err(error) => return Err(error.into()),
                };
                for entry in names(&dir)? {
                    match rustix::fs::unlinkat(&dir, &entry, AtFlags::empty()) {
                        Ok(()) | Err(Errno::NOENT) => continue,
                        Err(Errno::ISDIR | Errno::PERM) => {}
                        Err(error) => return Err(error.into()),
                    }
                    moved += 1;
                    let up = format!("{}.{moved}", top.as_fd().as_raw_fd());
                    match rustix::fs::renameat(&dir, &entry, &top, up.as_str()) {
                        // A name that is taken: the next round has another.
                        Ok(())
                        | Err(Errno::NOENT | Errno::NOTEMPTY | Errno::EXIST | Errno::NOTDIR) => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                match rustix::fs::unlinkat(&top, &name, AtFlags::REMOVEDIR) {
                    Ok(()) | Err(Errno::NOENT | Errno::NOTEMPTY) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "workspaces.test.rs"]
mod tests;

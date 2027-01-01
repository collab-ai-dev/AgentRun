//! Where the paths a request names land. An ordinary guest takes each path as it is; a sentry
//! guest resolves every one within the tenant tree, so a link the tenant made cannot lead a
//! request out of it.
//!
//! - **Places**: the tenant path `/p` is the agent's `<tree>/p`. With the tenant's user namespace
//!   the tenant's ID `n` is the guest's `n` plus the range's first, so a file the agent makes for
//!   the tenant is its root's: the range's first ID.
//! - **Resolution** (Linux): a path is opened from a descriptor of the tree with
//!   `RESOLVE_IN_ROOT`, as the tree's own root would resolve it. A mount lands on the directory
//!   so opened, through its descriptor; a directory is made one component at a time, each below
//!   the descriptor of the one before; a strict unmount refuses a path that passes a link.
//! - **Files**: an upload, a download and a stat open their file the same way. An atomic upload
//!   writes its file below the directory that its target lies in, a link followed within the tree,
//!   and renames it there; a file an upload creates is the tenant root's.

use agentrun_agent_core::{DownloadSource, UploadOpen, UploadSink};
use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{FileStatRequest, FileStatResponse};

/// Where a request's paths land.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    tree: Option<String>,
    /// The guest's ID of the tenant's ID 0.
    first_id: u32,
}

impl Places {
    /// An ordinary guest: every path as it is.
    pub fn root() -> Places {
        Places::default()
    }

    /// A sentry guest whose tenant tree is `tree`; `ranged` where the tenant's IDs are a range of
    /// the guest's.
    pub fn tree(tree: &str, ranged: bool) -> Places {
        Places {
            tree: Some(tree.trim_end_matches('/').to_owned()),
            first_id: if ranged {
                crate::tenant::RANGE_FIRST
            } else {
                0
            },
        }
    }

    /// The tenant tree, in a sentry guest.
    pub fn tree_path(&self) -> Option<&str> {
        self.tree.as_deref()
    }

    /// The agent's path of the tenant path `path`.
    pub fn at(&self, path: &str) -> String {
        match &self.tree {
            None => path.to_owned(),
            Some(tree) if path == "/" => tree.clone(),
            Some(tree) => format!("{tree}{path}"),
        }
    }

    /// The guest's IDs of the tenant's `(uid, gid)`.
    pub fn owner(&self, (uid, gid): (u32, u32)) -> (u32, u32) {
        (
            uid.saturating_add(self.first_id),
            gid.saturating_add(self.first_id),
        )
    }

    /// The owner of a file the agent creates for the tenant, where it is not the agent's own.
    pub fn created_owner(&self) -> Option<(u32, u32)> {
        (self.first_id != 0).then_some((self.first_id, self.first_id))
    }
}

/// The tenant path of `point`, a path at or below `tree`.
pub fn tenant_path(point: &str, tree: &str) -> Option<String> {
    let tree = tree.strip_suffix('/').unwrap_or(tree);
    let rest = point.strip_prefix(tree)?;
    if rest.is_empty() {
        Some("/".to_owned())
    } else if rest.starts_with('/') {
        Some(rest.to_owned())
    } else {
        None
    }
}

/// Opens an upload's file where the request's path lands.
pub fn open_upload(places: &Places, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
    match places.tree_path() {
        None => agentrun_agent_core::files::open_upload(open),
        Some(tree) => tree_files::open_upload(tree, places.created_owner(), open),
    }
}

/// Opens a download's file where the request's path lands.
pub fn open_download(
    places: &Places,
    path: &str,
) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
    match places.tree_path() {
        None => agentrun_agent_core::files::open_download(path),
        Some(tree) => tree_files::open_download(tree, path),
    }
}

/// A path's metadata where the request's path lands.
pub fn stat(places: &Places, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
    match places.tree_path() {
        None => agentrun_agent_core::files::stat(request),
        Some(tree) => tree_files::stat(tree, request),
    }
}

/// Refuses a path that is not absolute.
pub(crate) fn absolute(path: &str) -> Result<(), AgentError> {
    if path.starts_with('/') {
        Ok(())
    } else {
        Err(agentrun_agent_core::invalid("a path is absolute"))
    }
}

/// Resolution within the tree.
#[cfg(target_os = "linux")]
pub mod resolve {
    use std::io;
    use std::os::fd::{AsRawFd as _, OwnedFd};

    use agentrun_agent_core::files::LINKS_MOST;
    use rustix::fs::{Mode, OFlags, ResolveFlags};

    /// `path` relative to the tree's root: `.` for the root itself.
    pub fn relative(path: &str) -> &str {
        let rest = path.trim_start_matches('/');
        if rest.is_empty() { "." } else { rest }
    }

    /// Opens the tenant path `path` as the tree's root resolves it.
    pub fn open(tree: &str, path: &str, flags: OFlags, mode: Mode) -> io::Result<OwnedFd> {
        open_with(tree, path, flags, mode, ResolveFlags::empty())
    }

    /// Opens `path` as the tree's root resolves it, with `extra` resolution flags.
    pub fn open_with(
        tree: &str,
        path: &str,
        flags: OFlags,
        mode: Mode,
        extra: ResolveFlags,
    ) -> io::Result<OwnedFd> {
        let root = rustix::fs::open(
            tree,
            OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        rustix::fs::openat2(
            &root,
            relative(path),
            flags | OFlags::CLOEXEC,
            mode,
            ResolveFlags::IN_ROOT | ResolveFlags::NO_MAGICLINKS | extra,
        )
        .map_err(Into::into)
    }

    /// The path through which a call reaches what `fd` opened.
    pub fn through(fd: &OwnedFd) -> String {
        format!("/proc/self/fd/{}", fd.as_raw_fd())
    }

    /// Makes the tenant path `path` and its missing parents with `mode`, each below the
    /// descriptor of the one before; answers an error where it is not a directory.
    pub fn make_dirs(tree: &str, path: &str, mode: u32) -> io::Result<()> {
        let mut made = String::new();
        for component in path.split('/').filter(|part| !part.is_empty()) {
            let parent = open(tree, &made, OFlags::PATH | OFlags::DIRECTORY, Mode::empty())?;
            match rustix::fs::mkdirat(&parent, component, Mode::from_raw_mode(mode)) {
                Ok(()) | Err(rustix::io::Errno::EXIST) => {}
                Err(error) => return Err(error.into()),
            }
            made.push('/');
            made.push_str(component);
        }
        open(tree, &made, OFlags::PATH | OFlags::DIRECTORY, Mode::empty()).map(drop)
    }

    /// The tenant path that `path` names once its links are followed within the tree, whether or
    /// not a file is there.
    pub fn landed(tree: &str, path: &str) -> io::Result<String> {
        let mut path = path.to_owned();
        for _ in 0..LINKS_MOST {
            let flags = OFlags::PATH | OFlags::NOFOLLOW;
            let found = match open(tree, &path, flags, Mode::empty()) {
                Ok(found) => found,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(path),
                Err(error) => return Err(error),
            };
            // Of the opened link itself; of anything else it is an error.
            let Ok(link) = rustix::fs::readlinkat(&found, "", Vec::new()) else {
                return Ok(path);
            };
            let link = String::from_utf8(link.into_bytes())
                .map_err(|_| io::Error::other("a link to a name that is not UTF-8"))?;
            path = match (link.starts_with('/'), path.rsplit_once('/')) {
                (false, Some((parent, _))) => format!("{parent}/{link}"),
                _ => link,
            };
        }
        Err(io::Error::other("too many links lead to the file"))
    }

    /// Refuses a tenant path that passes a link, or whose last component is one.
    pub fn without_links(tree: &str, path: &str) -> io::Result<()> {
        open_with(
            tree,
            path,
            OFlags::PATH,
            Mode::empty(),
            ResolveFlags::NO_SYMLINKS,
        )
        .map(drop)
    }
}

/// The files of a request within the tree.
#[cfg(target_os = "linux")]
mod tree_files {
    use std::fs::{File, Metadata};
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::{FileExt as _, PermissionsExt as _};

    use agentrun_agent_core::files::{
        DEFAULT_MODE, download_of, in_place, io_refusal, movable, replaceable, settle, stat_answer,
    };
    use agentrun_agent_core::{DownloadSource, UploadOpen, UploadSink};
    use agentrun_guest_wire::AgentError;
    use agentrun_guest_wire::operations::{FileStatRequest, FileStatResponse, TransferCommit};
    use rustix::fs::{AtFlags, Gid, Mode, OFlags, Uid};

    use super::{absolute, resolve};

    fn metadata(tree: &str, path: &str, follow: bool) -> io::Result<Metadata> {
        let flags = if follow {
            OFlags::PATH
        } else {
            OFlags::PATH | OFlags::NOFOLLOW
        };
        File::from(resolve::open(tree, path, flags, Mode::empty())?).metadata()
    }

    fn give(file: &File, (uid, gid): (u32, u32)) -> io::Result<()> {
        rustix::fs::fchown(file, Some(Uid::from_raw(uid)), Some(Gid::from_raw(gid)))
            .map_err(Into::into)
    }

    /// An atomic upload's file beside its target, below its directory's descriptor: removed with
    /// this unless it was renamed.
    struct Beside {
        dir: OwnedFd,
        name: String,
        renamed: bool,
    }

    impl Beside {
        /// Creates the file `name` below `dir`. One that an agent before this left there goes; a
        /// link is never written through.
        fn create(dir: OwnedFd, name: String) -> io::Result<(Beside, File)> {
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let create = || rustix::fs::openat(&dir, &name, flags, Mode::from_raw_mode(0o600));
            let file = match create() {
                Err(rustix::io::Errno::EXIST) => {
                    rustix::fs::unlinkat(&dir, &name, AtFlags::empty())?;
                    create()?
                }
                created => created?,
            };
            let renamed = false;
            Ok((Beside { dir, name, renamed }, File::from(file)))
        }
    }

    impl Drop for Beside {
        fn drop(&mut self) {
            if !self.renamed {
                let _ = rustix::fs::unlinkat(&self.dir, &self.name, AtFlags::empty());
            }
        }
    }

    struct Atomic {
        file: File,
        beside: Beside,
        tree: String,
        name: String,
        target: String,
        mode: Option<u32>,
        owner: Option<(u32, u32)>,
    }

    impl UploadSink for Atomic {
        fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
            self.file.write_all_at(data, offset)
        }

        fn commit(mut self: Box<Self>) -> io::Result<()> {
            let replaced = metadata(&self.tree, &self.target, true).ok();
            settle(&self.file, replaced.as_ref(), self.mode, self.owner)?;
            let dir = &self.beside.dir;
            rustix::fs::renameat(dir, &self.beside.name, dir, &self.name)?;
            self.beside.renamed = true;
            Ok(())
        }

        fn abort(self: Box<Self>) {}
    }

    pub fn open_upload(
        tree: &str,
        owner: Option<(u32, u32)>,
        open: &UploadOpen,
    ) -> Result<Box<dyn UploadSink>, AgentError> {
        let path = open.path.as_str();
        absolute(path)?;
        let refuse = |error: io::Error| io_refusal(&error, path);
        let exists = match metadata(tree, path, true) {
            Ok(found) => {
                movable(&found, path)?;
                if open.commit == TransferCommit::Atomic {
                    replaceable(&found, path)?;
                }
                true
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && open.create => false,
            Err(error) => return Err(refuse(error)),
        };
        match open.commit {
            TransferCommit::InPlace => {
                let mut flags = OFlags::WRONLY | OFlags::NOCTTY;
                if open.create {
                    flags |= OFlags::CREATE;
                }
                if open.truncate {
                    flags |= OFlags::TRUNC;
                }
                let mode = Mode::from_raw_mode(open.mode.unwrap_or(DEFAULT_MODE));
                let file = File::from(resolve::open(tree, path, flags, mode).map_err(refuse)?);
                if let Some(mode) = open.mode {
                    file.set_permissions(std::fs::Permissions::from_mode(mode))
                        .map_err(refuse)?;
                }
                if !exists && let Some(owner) = owner {
                    give(&file, owner).map_err(refuse)?;
                }
                Ok(in_place(file))
            }
            TransferCommit::Atomic => {
                let target = resolve::landed(tree, path).map_err(refuse)?;
                let (parent, name) = target
                    .rsplit_once('/')
                    .filter(|(_, name)| !name.is_empty() && *name != "." && *name != "..")
                    .ok_or_else(|| agentrun_agent_core::invalid("an atomic upload names a file"))?;
                let dir = resolve::open(
                    tree,
                    parent,
                    OFlags::PATH | OFlags::DIRECTORY,
                    Mode::empty(),
                )
                .map_err(refuse)?;
                let temporary = format!(".{name}.agentrun-upload.{}", open.transfer_id);
                let (beside, file) = Beside::create(dir, temporary).map_err(refuse)?;
                Ok(Box::new(Atomic {
                    file,
                    beside,
                    tree: tree.to_owned(),
                    name: name.to_owned(),
                    mode: open.mode,
                    owner,
                    target,
                }))
            }
        }
    }

    pub fn open_download(
        tree: &str,
        path: &str,
    ) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        absolute(path)?;
        let refuse = |error: io::Error| io_refusal(&error, path);
        let found = metadata(tree, path, true).map_err(refuse)?;
        movable(&found, path)?;
        let file = resolve::open(tree, path, OFlags::RDONLY | OFlags::NOCTTY, Mode::empty())
            .map_err(refuse)?;
        download_of(File::from(file), &found, path)
    }

    pub fn stat(tree: &str, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        absolute(&request.path)?;
        let found = metadata(
            tree,
            &request.path,
            request.follow_symlinks.unwrap_or(false),
        )
        .map_err(|error| io_refusal(&error, &request.path))?;
        Ok(stat_answer(&request.path, &found))
    }
}

/// The files of a request below the tree: this system resolves no path within a root, and runs
/// no sentry guest.
#[cfg(not(target_os = "linux"))]
mod tree_files {
    use agentrun_agent_core::{DownloadSource, UploadOpen, UploadSink};
    use agentrun_guest_wire::AgentError;
    use agentrun_guest_wire::operations::{FileStatRequest, FileStatResponse};

    use super::absolute;

    fn below(tree: &str, path: &str) -> String {
        format!("{}{path}", tree.trim_end_matches('/'))
    }

    pub fn open_upload(
        tree: &str,
        _owner: Option<(u32, u32)>,
        open: &UploadOpen,
    ) -> Result<Box<dyn UploadSink>, AgentError> {
        absolute(&open.path)?;
        let mut below_tree = open.clone();
        below_tree.path = below(tree, &open.path);
        agentrun_agent_core::files::open_upload(&below_tree)
    }

    pub fn open_download(
        tree: &str,
        path: &str,
    ) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        absolute(path)?;
        agentrun_agent_core::files::open_download(&below(tree, path))
    }

    pub fn stat(tree: &str, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        absolute(&request.path)?;
        let mut below_tree = request.clone();
        below_tree.path = below(tree, &request.path);
        agentrun_agent_core::files::stat(&below_tree).map(|mut answer| {
            answer.path.clone_from(&request.path);
            answer
        })
    }
}

#[cfg(test)]
#[path = "within.test.rs"]
mod tests;

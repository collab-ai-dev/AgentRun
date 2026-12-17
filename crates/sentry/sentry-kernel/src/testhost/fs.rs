//! The test host's part of the files subsystem: an in-memory file tree behind real descriptors.
//!
//! Each filesystem is a map of inodes; a **guest mount** is a filesystem and a directory of it as
//! its root, with its own `ro` and `noexec`, and every lookup stays inside one guest mount. A
//! lookup takes the resolve flags as the guest kernel's `openat2` does (`RESOLVE_BENEATH`,
//! `RESOLVE_NO_XDEV`, `RESOLVE_NO_SYMLINKS`) and checks the search right of each directory it
//! passes in the identity the thread wears last (root's when none). Descriptors come from 60,000
//! up and are never reused. Every request is logged.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{HostLog, TestHost, TestSpace, locked};
use crate::fs::types::{
    AT_REMOVEDIR, FileId, LauncherBind, O_ACCMODE, O_CREAT, O_DIRECTORY, O_EXCL, O_NOFOLLOW,
    O_PATH, O_TMPFILE, O_TMPFILE_BIT, O_TRUNC, RENAME_EXCHANGE, RENAME_NOREPLACE, RESOLVE_BENEATH,
    RESOLVE_NO_SYMLINKS, RESOLVE_NO_XDEV, S_IFDIR, S_IFIFO, S_IFLNK, S_IFMT, S_IFREG, S_IFSOCK,
    Stat, StatFs, make_dev,
};
use crate::fs::{HostFs, MadeMount, SpaceFs};
use crate::platform::{Errno, FileIdentity, SysResult};

/// The first descriptor of a file.
pub const FD_FS: i32 = 60_000;

/// What the files part of the host was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FsLog {
    Open(i32, Vec<u8>, u32, u64),
    Stat(i32, Vec<u8>, u64, bool),
    Readlink(i32, Vec<u8>),
    Access(i32, Vec<u8>, u32),
    Mkdir(i32, Vec<u8>, u32),
    Mknod(i32, Vec<u8>, u32),
    Unlink(i32, Vec<u8>, u32),
    Symlink(Vec<u8>, i32, Vec<u8>),
    Link(i32, i32, Vec<u8>),
    Rename(i32, Vec<u8>, i32, Vec<u8>, u32),
    Chmod(i32, u32),
    Chown(i32, u32, u32),
    Utimens(i32),
    Truncate(i32, i64),
    Statfs(i32),
    Getdents(i32),
    Flush(i32),
    Retire(i32),
    CloseAnswer(i32),
    Copy(i32, bool, bool),
    DupMin(i32, i32),
    /// A guest mount's last view mount dropped: its token.
    Release(u64),
    EmptyTrash,
    /// A change of a guest mount: its root, set, clear.
    Change(i32, u32, u32),
    /// A tenant tmpfs: its attributes and options.
    Tmpfs(u32, Vec<u8>),
    Reconfigure(u64, Vec<u8>),
    /// A tenant ramfs directory: its mode and owner.
    Ramfs(u32, Option<(u32, u32)>),
    /// An extended attribute request: the descriptor, whether it went through the descriptor's
    /// own link, and the name (empty for a list).
    Xattr(i32, bool, Vec<u8>),
    Syncfs(i32),
    Handle(i32, u32),
}

impl FsLog {
    /// Whether this request looked a path up.
    pub fn is_lookup(&self) -> bool {
        matches!(
            self,
            FsLog::Open(..) | FsLog::Stat(..) | FsLog::Readlink(..) | FsLog::Access(..)
        )
    }
}

#[derive(Clone, Debug)]
enum Data {
    Dir(BTreeMap<Vec<u8>, u64>),
    File(Vec<u8>),
    Link(Vec<u8>),
    Node,
}

#[derive(Clone, Debug)]
struct Inode {
    mode: u32,
    uid: u32,
    gid: u32,
    nlink: u64,
    data: Data,
    /// A directory's parent.
    parent: u64,
    time: i64,
    /// A guest mount lies on this directory: a lookup under `RESOLVE_NO_XDEV` that enters it
    /// answers `EXDEV`.
    xdev: bool,
}

impl Inode {
    fn is_dir(&self) -> bool {
        self.mode & S_IFMT == S_IFDIR
    }
}

#[derive(Clone, Copy, Debug)]
struct GuestMount {
    dev: u64,
    root: u64,
    ro: bool,
    noexec: bool,
    /// The token of a mount the view's requests made; 0 for the script's own.
    token: u64,
    /// The last view mount that showed it dropped.
    released: bool,
}

#[derive(Clone, Debug)]
struct Desc {
    gm: usize,
    ino: u64,
    flags: u32,
    pos: usize,
}

#[derive(Debug, Default)]
struct Mem {
    inodes: HashMap<(u64, u64), Inode>,
    next_ino: u64,
    devs: u64,
    mounts: Vec<GuestMount>,
    fds: HashMap<i32, Desc>,
    next_fd: i32,
    clock: i64,
    /// The extended attributes of each inode.
    xattrs: HashMap<(u64, u64), BTreeMap<Vec<u8>, Vec<u8>>>,
}

/// What a lookup found: the parent directory, the last name, and its inode when it exists.
struct Found {
    gm: usize,
    parent: u64,
    name: Vec<u8>,
    ino: Option<u64>,
}

/// The files subsystem's scripts and its in-memory tree.
#[derive(Debug, Default)]
pub struct FsScript {
    mem: Mutex<Mem>,
    binds: Mutex<Vec<LauncherBind>>,
    log: Mutex<Vec<FsLog>>,
    close_answers: Mutex<HashMap<i32, Errno>>,
    flush_devs: Mutex<Vec<u64>>,
    flush_answer: Mutex<Option<Errno>>,
    room: Mutex<Option<(i32, Errno)>>,
    no_copies: AtomicBool,
    /// The answer of the next guest mount changes, in order.
    change_answers: Mutex<VecDeque<Errno>>,
    /// The tokens in the trash, until it is emptied.
    trash: Mutex<Vec<u64>>,
    /// The filesystem that holds the ramfs directories.
    scratch_dev: Mutex<Option<u64>>,
    /// Whether every file's filesystem may serve the switcher's answers, and the asks so far.
    direct: AtomicBool,
    pub direct_asks: std::sync::atomic::AtomicUsize,
}

const ROOT_CAPS: u64 = u64::MAX;
const CAP_CHOWN: u64 = 1;
const CAP_DAC_OVERRIDE: u64 = 1 << 1;
const CAP_DAC_READ_SEARCH: u64 = 1 << 2;
const CAP_FOWNER: u64 = 1 << 3;

fn root_identity() -> FileIdentity {
    FileIdentity {
        fsuid: 0,
        fsgid: 0,
        groups: Vec::new(),
        caps: ROOT_CAPS,
    }
}

/// Whether `id` may `want` (4 read, 2 write, 1 search or execute) the inode.
fn may(id: &FileIdentity, i: &Inode, want: u32) -> bool {
    if want == 0 {
        return true;
    }
    if id.caps & CAP_DAC_OVERRIDE != 0 {
        return want & 1 == 0 || i.is_dir() || i.mode & 0o111 != 0;
    }
    if id.caps & CAP_DAC_READ_SEARCH != 0 && want & 2 == 0 && (want & 1 == 0 || i.is_dir()) {
        return true;
    }
    let bits = if i.uid == id.fsuid {
        (i.mode >> 6) & 7
    } else if i.gid == id.fsgid || id.groups.contains(&i.gid) {
        (i.mode >> 3) & 7
    } else {
        i.mode & 7
    };
    bits & want == want
}

fn names(path: &[u8]) -> VecDeque<Vec<u8>> {
    path.split(|&b| b == b'/')
        .filter(|n| !n.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

impl Mem {
    fn tick(&mut self) -> i64 {
        self.clock += 1;
        self.clock
    }

    fn inode(&self, dev: u64, ino: u64) -> SysResult<&Inode> {
        self.inodes.get(&(dev, ino)).ok_or(Errno::ENOENT)
    }

    fn inode_mut(&mut self, dev: u64, ino: u64) -> SysResult<&mut Inode> {
        self.inodes.get_mut(&(dev, ino)).ok_or(Errno::ENOENT)
    }

    fn new_inode(&mut self, dev: u64, inode: Inode) -> u64 {
        self.next_ino += 1;
        let ino = self.next_ino;
        self.inodes.insert((dev, ino), inode);
        ino
    }

    fn desc(&self, fd: i32) -> SysResult<Desc> {
        self.fds.get(&fd).cloned().ok_or(Errno::EBADF)
    }

    fn new_fd(&mut self, d: Desc) -> i32 {
        if self.next_fd < FD_FS {
            self.next_fd = FD_FS;
        }
        let fd = self.next_fd;
        self.next_fd += 1;
        self.fds.insert(fd, d);
        fd
    }

    fn child(&self, dev: u64, dir: u64, name: &[u8]) -> SysResult<Option<u64>> {
        match &self.inode(dev, dir)?.data {
            Data::Dir(e) => Ok(e.get(name).copied()),
            _ => Err(Errno::ENOTDIR),
        }
    }

    /// The guest kernel's lookup inside one guest mount.
    fn lookup(
        &self,
        id: &FileIdentity,
        dirfd: i32,
        path: &[u8],
        resolve: u64,
        follow: bool,
    ) -> SysResult<Found> {
        let d = self.desc(dirfd)?;
        let gm = self.mounts[d.gm];
        let dev = gm.dev;
        let mut cur = d.ino;
        let mut depth: i64 = 0;
        if path.starts_with(b"/") {
            if resolve & RESOLVE_BENEATH != 0 {
                return Err(Errno::EXDEV);
            }
            cur = gm.root;
        }
        let mut todo = names(path);
        let mut links = 0;
        let mut parent = cur;
        let mut last_name = Vec::new();
        while let Some(n) = todo.pop_front() {
            let last = todo.is_empty();
            let ci = self.inode(dev, cur)?;
            if !ci.is_dir() {
                return Err(Errno::ENOTDIR);
            }
            if !may(id, ci, 1) {
                return Err(Errno::EACCES);
            }
            if n == b"." {
                parent = cur;
                last_name = n;
                continue;
            }
            if n == b".." {
                if cur == gm.root || (resolve & RESOLVE_BENEATH != 0 && depth == 0) {
                    if resolve & (RESOLVE_BENEATH | RESOLVE_NO_XDEV) != 0 {
                        return Err(Errno::EXDEV);
                    }
                } else {
                    cur = ci.parent;
                    depth -= 1;
                }
                parent = cur;
                last_name = n;
                continue;
            }
            let Some(c) = self.child(dev, cur, &n)? else {
                if last {
                    return Ok(Found {
                        gm: d.gm,
                        parent: cur,
                        name: n,
                        ino: None,
                    });
                }
                return Err(Errno::ENOENT);
            };
            let child = self.inode(dev, c)?;
            if child.xdev && resolve & RESOLVE_NO_XDEV != 0 {
                return Err(Errno::EXDEV);
            }
            if let Data::Link(text) = &child.data
                && (!last || follow)
            {
                {
                    if resolve & RESOLVE_NO_SYMLINKS != 0 {
                        return Err(Errno::ELOOP);
                    }
                    links += 1;
                    if links > 40 {
                        return Err(Errno::ELOOP);
                    }
                    if text.starts_with(b"/") {
                        if resolve & RESOLVE_BENEATH != 0 {
                            return Err(Errno::EXDEV);
                        }
                        cur = gm.root;
                        depth = 0;
                    }
                    let mut more = names(text);
                    more.extend(todo);
                    todo = more;
                    continue;
                }
            }
            if last {
                return Ok(Found {
                    gm: d.gm,
                    parent: cur,
                    name: n,
                    ino: Some(c),
                });
            }
            cur = c;
            depth += 1;
        }
        let _ = (&parent, &last_name);
        Ok(Found {
            gm: d.gm,
            parent: self.inode(dev, cur)?.parent,
            name: Vec::new(),
            ino: Some(cur),
        })
    }

    fn stat(&self, dev: u64, ino: u64) -> SysResult<Stat> {
        let i = self.inode(dev, ino)?;
        let size = match &i.data {
            Data::Dir(_) => 4096,
            Data::File(b) => b.len() as i64,
            Data::Link(t) => t.len() as i64,
            Data::Node => 0,
        };
        Ok(Stat {
            dev: make_dev(8, dev as u32),
            ino,
            nlink: i.nlink,
            mode: i.mode,
            uid: i.uid,
            gid: i.gid,
            rdev: 0,
            size,
            blksize: 4096,
            blocks: (size + 511) / 512,
            atime: (i.time, 0),
            mtime: (i.time, 0),
            ctime: (i.time, 0),
        })
    }

    /// The parent directory of a name change: a directory descriptor, with its guest mount.
    fn dir_of(&self, fd: i32) -> SysResult<(usize, u64, u64)> {
        let d = self.desc(fd)?;
        let dev = self.mounts[d.gm].dev;
        if !self.inode(dev, d.ino)?.is_dir() {
            return Err(Errno::ENOTDIR);
        }
        Ok((d.gm, dev, d.ino))
    }

    /// The checks of a new name in `dir`: the search right, an existing name `EEXIST`, a
    /// read-only mount `EROFS`, the write right.
    fn may_create(&self, id: &FileIdentity, fd: i32, name: &[u8]) -> SysResult<(u64, u64)> {
        let (gm, dev, dir) = self.dir_of(fd)?;
        let di = self.inode(dev, dir)?;
        if !may(id, di, 1) {
            return Err(Errno::EACCES);
        }
        if di.nlink == 0 {
            return Err(Errno::ENOENT);
        }
        if self.child(dev, dir, name)?.is_some() {
            return Err(Errno::EEXIST);
        }
        if self.mounts[gm].ro {
            return Err(Errno::EROFS);
        }
        if !may(id, di, 3) {
            return Err(Errno::EACCES);
        }
        Ok((dev, dir))
    }

    fn add_entry(&mut self, dev: u64, dir: u64, name: &[u8], ino: u64) -> SysResult<()> {
        let t = self.tick();
        let d = self.inode_mut(dev, dir)?;
        d.time = t;
        match &mut d.data {
            Data::Dir(e) => {
                e.insert(name.to_vec(), ino);
                Ok(())
            }
            _ => Err(Errno::ENOTDIR),
        }
    }

    fn remove_entry(&mut self, dev: u64, dir: u64, name: &[u8]) -> SysResult<u64> {
        let d = self.inode_mut(dev, dir)?;
        match &mut d.data {
            Data::Dir(e) => e.remove(name).ok_or(Errno::ENOENT),
            _ => Err(Errno::ENOTDIR),
        }
    }

    fn owner_or_fowner(&self, id: &FileIdentity, i: &Inode) -> bool {
        id.caps & CAP_FOWNER != 0 || i.uid == id.fsuid
    }

    /// The inode a path names inside filesystem `dev`, for the scripts.
    fn at(&self, dev: u64, root: u64, path: &[u8]) -> Option<u64> {
        let mut cur = root;
        for n in names(path) {
            cur = self.child(dev, cur, &n).ok()??;
        }
        Some(cur)
    }
}

impl FsScript {
    fn record(&self, entry: FsLog) {
        locked(&self.log).push(entry);
    }

    /// What the files part of the host was asked.
    pub fn log(&self) -> Vec<FsLog> {
        locked(&self.log).clone()
    }

    /// The lookups it was asked.
    pub fn lookups(&self) -> Vec<FsLog> {
        self.log().into_iter().filter(FsLog::is_lookup).collect()
    }

    pub fn clear_log(&self) {
        locked(&self.log).clear();
    }

    /// A new filesystem whose root directory is `0755` and root's; answers its device.
    pub fn mkfs(&self) -> u64 {
        let mut m = locked(&self.mem);
        m.devs += 1;
        let dev = m.devs;
        let root = Inode {
            mode: S_IFDIR | 0o755,
            uid: 0,
            gid: 0,
            nlink: 2,
            data: Data::Dir(BTreeMap::new()),
            parent: 0,
            time: 0,
            xdev: false,
        };
        let ino = m.new_inode(dev, root);
        if let Ok(r) = m.inode_mut(dev, ino) {
            r.parent = ino;
        }
        // The root's inode is the first of its filesystem.
        m.inodes.insert(
            (dev, 0),
            Inode {
                mode: 0,
                uid: 0,
                gid: 0,
                nlink: 0,
                data: Data::Node,
                parent: ino,
                time: 0,
                xdev: false,
            },
        );
        dev
    }

    fn root_of(m: &Mem, dev: u64) -> u64 {
        m.inodes.get(&(dev, 0)).map_or(0, |i| i.parent)
    }

    /// Adds a node at `path` of filesystem `dev`, its parent existing.
    fn add(&self, dev: u64, path: &[u8], mode: u32, data: Data) -> u64 {
        let mut m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        let (dir, name) = match path.iter().rposition(|&b| b == b'/') {
            Some(i) => (&path[..i], &path[i + 1..]),
            None => (&b""[..], path),
        };
        let Some(parent) = m.at(dev, root, dir) else {
            panic!(
                "no directory {} in filesystem {dev}",
                String::from_utf8_lossy(dir)
            );
        };
        let is_dir = mode & S_IFMT == S_IFDIR;
        let ino = m.new_inode(
            dev,
            Inode {
                mode,
                uid: 0,
                gid: 0,
                nlink: if is_dir { 2 } else { 1 },
                data,
                parent,
                time: 0,
                xdev: false,
            },
        );
        if is_dir && let Ok(p) = m.inode_mut(dev, parent) {
            p.nlink += 1;
        }
        let _ = m.add_entry(dev, parent, name, ino);
        ino
    }

    /// A directory at `path` (absolute inside the filesystem).
    pub fn dir(&self, dev: u64, path: &[u8], mode: u32) {
        self.add(dev, path, S_IFDIR | mode, Data::Dir(BTreeMap::new()));
    }

    /// A regular file.
    pub fn file(&self, dev: u64, path: &[u8], content: &[u8], mode: u32) {
        self.add(dev, path, S_IFREG | mode, Data::File(content.to_vec()));
    }

    /// A link.
    pub fn link(&self, dev: u64, path: &[u8], target: &[u8]) {
        self.add(dev, path, S_IFLNK | 0o777, Data::Link(target.to_vec()));
    }

    /// A node of another type (a FIFO, a socket, a device).
    pub fn node(&self, dev: u64, path: &[u8], mode: u32) {
        self.add(dev, path, mode, Data::Node);
    }

    /// Gives a node an extended attribute, whatever its name.
    pub fn set_xattr(&self, dev: u64, path: &[u8], name: &[u8], value: &[u8]) {
        let mut m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        if let Some(ino) = m.at(dev, root, path) {
            m.xattrs
                .entry((dev, ino))
                .or_default()
                .insert(name.to_vec(), value.to_vec());
        }
    }

    /// The extended attributes of a node.
    pub fn xattrs(&self, dev: u64, path: &[u8]) -> BTreeMap<Vec<u8>, Vec<u8>> {
        let m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        m.at(dev, root, path)
            .and_then(|ino| m.xattrs.get(&(dev, ino)).cloned())
            .unwrap_or_default()
    }

    /// Gives a node an owner.
    pub fn chown(&self, dev: u64, path: &[u8], uid: u32, gid: u32) {
        let mut m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        if let Some(ino) = m.at(dev, root, path)
            && let Ok(i) = m.inode_mut(dev, ino)
        {
            i.uid = uid;
            i.gid = gid;
        }
    }

    /// Marks a directory as a guest mount crossing.
    pub fn xdev(&self, dev: u64, path: &[u8]) {
        let mut m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        if let Some(ino) = m.at(dev, root, path)
            && let Ok(i) = m.inode_mut(dev, ino)
        {
            i.xdev = true;
        }
    }

    /// A guest mount of directory `path` of filesystem `dev`, and an `O_PATH` descriptor of its
    /// root.
    pub fn mount(&self, dev: u64, path: &[u8], ro: bool, noexec: bool) -> i32 {
        let mut m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        let Some(ino) = m.at(dev, root, path) else {
            panic!("no directory {} to mount", String::from_utf8_lossy(path));
        };
        m.mounts.push(GuestMount {
            dev,
            root: ino,
            ro,
            noexec,
            token: 0,
            released: false,
        });
        let gm = m.mounts.len() - 1;
        m.new_fd(Desc {
            gm,
            ino,
            flags: O_PATH | O_DIRECTORY,
            pos: 0,
        })
    }

    /// A launcher bind at `path` of the view, rooted at descriptor `root`.
    pub fn bind(&self, path: &[u8], root: i32, flags: u32) {
        locked(&self.binds).push(LauncherBind {
            path: path.to_vec(),
            root,
            file: None,
            flags,
            fs_type: b"ext4".to_vec(),
            source: b"/dev/vda".to_vec(),
        });
    }

    /// A launcher bind of one file: the directory's descriptor and the file's name.
    pub fn bind_file(&self, path: &[u8], dir: i32, name: &[u8], flags: u32) {
        locked(&self.binds).push(LauncherBind {
            path: path.to_vec(),
            root: dir,
            file: Some(name.to_vec()),
            flags,
            fs_type: b"ext4".to_vec(),
            source: b"/dev/vda".to_vec(),
        });
    }

    /// The content of a regular file, or `None`.
    pub fn read(&self, dev: u64, path: &[u8]) -> Option<Vec<u8>> {
        let m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        let ino = m.at(dev, root, path)?;
        match &m.inode(dev, ino).ok()?.data {
            Data::File(b) => Some(b.clone()),
            Data::Link(t) => Some(t.clone()),
            _ => None,
        }
    }

    /// The stat of a node, or `None`.
    pub fn stat(&self, dev: u64, path: &[u8]) -> Option<Stat> {
        let m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        let ino = m.at(dev, root, path)?;
        m.stat(dev, ino).ok()
    }

    /// The names of a directory, sorted.
    pub fn list(&self, dev: u64, path: &[u8]) -> Vec<Vec<u8>> {
        let m = locked(&self.mem);
        let root = Self::root_of(&m, dev);
        let Some(ino) = m.at(dev, root, path) else {
            return Vec::new();
        };
        match m.inode(dev, ino).map(|i| &i.data) {
            Ok(Data::Dir(e)) => e.keys().cloned().collect(),
            _ => Vec::new(),
        }
    }

    /// The bytes of the regular file a descriptor names, and whether its guest mount is
    /// `noexec`.
    pub fn content(&self, fd: i32) -> Option<(Vec<u8>, bool)> {
        let m = locked(&self.mem);
        let d = m.fds.get(&fd)?;
        let g = m.mounts[d.gm];
        match &m.inode(g.dev, d.ino).ok()?.data {
            Data::File(b) => Some((b.clone(), g.noexec)),
            _ => Some((Vec::new(), g.noexec)),
        }
    }

    /// The flags a descriptor was opened with.
    pub fn open_flags(&self, fd: i32) -> Option<u32> {
        locked(&self.mem).fds.get(&fd).map(|d| d.flags)
    }

    /// The device and inode a descriptor names.
    pub fn named(&self, fd: i32) -> Option<(u64, u64)> {
        let m = locked(&self.mem);
        let d = m.fds.get(&fd)?;
        Some((m.mounts[d.gm].dev, d.ino))
    }

    /// The next close of `fd` answers `errno`.
    pub fn script_close_answer(&self, fd: i32, errno: Errno) {
        locked(&self.close_answers).insert(fd, errno);
    }

    /// Files of filesystem `dev` flush at each close, the flush answering `answer`.
    pub fn flushes(&self, dev: u64, answer: Option<Errno>) {
        locked(&self.flush_devs).push(dev);
        *locked(&self.flush_answer) = answer;
    }

    /// Whether `runs_direct` answers yes.
    pub fn runs_direct(&self, yes: bool) {
        self.direct.store(yes, Ordering::SeqCst);
    }

    /// The room's duplicate answers `other` for a number past `max`.
    pub fn script_room(&self, max: i32, other: Errno) {
        *locked(&self.room) = Some((max, other));
    }

    /// The broker makes no copy (`ENODEV`).
    pub fn no_copies(&self) {
        self.no_copies.store(true, Ordering::SeqCst);
    }

    /// The next change of a guest mount answers `errno`.
    pub fn script_change(&self, errno: Errno) {
        locked(&self.change_answers).push_back(errno);
    }

    /// The tokens of the guest mounts the view's requests made and no view mount shows any more,
    /// whose trash was emptied.
    pub fn released(&self) -> Vec<u64> {
        let m = locked(&self.mem);
        m.mounts
            .iter()
            .filter(|g| g.token != 0 && g.released)
            .map(|g| g.token)
            .collect()
    }

    /// The tokens of the guest mounts the view's requests made that a view mount still shows.
    pub fn live_tokens(&self) -> Vec<u64> {
        let m = locked(&self.mem);
        m.mounts
            .iter()
            .filter(|g| g.token != 0 && !g.released)
            .map(|g| g.token)
            .collect()
    }

    /// The tokens in the trash.
    pub fn trash(&self) -> Vec<u64> {
        locked(&self.trash).clone()
    }

    /// Whether the guest mount of descriptor `fd` is read-only and noexec.
    pub fn guest_flags(&self, fd: i32) -> Option<(bool, bool)> {
        let m = locked(&self.mem);
        let d = m.fds.get(&fd)?;
        let g = m.mounts.get(d.gm)?;
        Some((g.ro, g.noexec))
    }

    /// A new guest mount of a whole new filesystem, as the view's requests make one.
    fn new_guest(&self, m: &mut Mem, dev: u64, root: u64, ro: bool, noexec: bool) -> MadeMount {
        let token = (m.mounts.len() as u64) + 1;
        m.mounts.push(GuestMount {
            dev,
            root,
            ro,
            noexec,
            token,
            released: false,
        });
        let gm = m.mounts.len() - 1;
        let fd = m.new_fd(Desc {
            gm,
            ino: root,
            flags: O_PATH | O_DIRECTORY,
            pos: 0,
        });
        MadeMount { root: fd, token }
    }
}

impl TestHost {
    /// The identity the calling host thread wore last; root's when none.
    fn worn(&self) -> FileIdentity {
        let log = locked(&self.log);
        for e in log.iter().rev() {
            if let HostLog::Wear(id) = e {
                return id.clone().unwrap_or_else(root_identity);
            }
        }
        root_identity()
    }

    /// A new descriptor of the object `fd` names, opened read-only through the sentry's own link
    /// of it in the worn identity (`EACCES` when that identity may not read it); `other` makes it
    /// name another inode of the same filesystem, as a link that changed would.
    pub(crate) fn fs_reopen(&self, fd: i32, other: bool) -> SysResult<i32> {
        self.fs_reopen_as(fd, other, false)
    }

    /// [`TestHost::fs_reopen`]; `path_only`: a path open, which asks no right of the object.
    pub(crate) fn fs_reopen_as(&self, fd: i32, other: bool, path_only: bool) -> SysResult<i32> {
        use crate::fs::types::O_RDONLY;
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let dev = m.mounts[d.gm].dev;
        if !path_only && !may(&id, m.inode(dev, d.ino)?, 4) {
            return Err(Errno::EACCES);
        }
        let ino = if other {
            let i = m.inode(dev, d.ino)?.clone();
            let t = m.tick();
            m.new_inode(dev, Inode { time: t, ..i })
        } else {
            d.ino
        };
        Ok(m.new_fd(Desc {
            gm: d.gm,
            ino,
            flags: O_RDONLY,
            pos: 0,
        }))
    }
}

impl HostFs for TestHost {
    fn reopen(&self, fd: i32, flags: u32) -> SysResult<(i32, FileId)> {
        let path_only = flags & crate::fs::types::O_PATH != 0;
        let new = self.fs_reopen_as(fd, false, path_only)?;
        let mut m = locked(&self.fs.mem);
        let d = m.desc(new)?;
        let dev = m.mounts[d.gm].dev;
        let kind = m.inode(dev, d.ino)?.mode & crate::fs::types::S_IFMT;
        let ino = d.ino;
        if let Some(desc) = m.fds.get_mut(&new) {
            desc.flags = flags;
        }
        Ok((new, FileId { kind, dev, ino }))
    }

    fn retire(&self, fd: i32) {
        self.fs.record(FsLog::Retire(fd));
    }

    fn close_answer(&self, fd: i32) -> SysResult<()> {
        self.fs.record(FsLog::CloseAnswer(fd));
        let answered = locked(&self.log).contains(&HostLog::Close(fd));
        if !answered {
            return Ok(());
        }
        match locked(&self.fs.close_answers).remove(&fd) {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn flush(&self, fd: i32) -> SysResult<()> {
        self.fs.record(FsLog::Flush(fd));
        match *locked(&self.fs.flush_answer) {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    fn runs_direct(&self, _fd: i32, _dev: Option<u64>) -> bool {
        self.fs.direct_asks.fetch_add(1, Ordering::SeqCst);
        self.fs.direct.load(Ordering::SeqCst)
    }

    fn flushes_at_close(&self, fd: i32, known: Option<u64>) -> bool {
        // A known device is the stat's form of the test filesystem's device.
        match known {
            Some(k) => locked(&self.fs.flush_devs)
                .iter()
                .any(|&d| make_dev(8, d as u32) == k),
            None => {
                let named = self.fs.named(fd).map(|(d, _)| d);
                named.is_some_and(|d| locked(&self.fs.flush_devs).contains(&d))
            }
        }
    }

    fn dup_min(&self, fd: i32, min: i32) -> SysResult<i32> {
        self.fs.record(FsLog::DupMin(fd, min));
        match *locked(&self.fs.room) {
            Some((max, other)) if min > max => Err(other),
            _ => Ok(min),
        }
    }

    fn launcher_binds(&self) -> Vec<LauncherBind> {
        locked(&self.fs.binds).clone()
    }

    fn mount_copy(&self, source: i32, ro: bool, noexec: bool) -> SysResult<MadeMount> {
        self.fs.record(FsLog::Copy(source, ro, noexec));
        if self.fs.no_copies.load(Ordering::SeqCst) {
            return Err(Errno::ENODEV);
        }
        self.empty_trash();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(source)?;
        let src = m.mounts[d.gm];
        Ok(self
            .fs
            .new_guest(&mut m, src.dev, d.ino, ro || src.ro, noexec || src.noexec))
    }

    fn mount_release(&self, token: u64) {
        self.fs.record(FsLog::Release(token));
        locked(&self.fs.trash).push(token);
    }

    fn empty_trash(&self) {
        let tokens = std::mem::take(&mut *locked(&self.fs.trash));
        if tokens.is_empty() {
            return;
        }
        self.fs.record(FsLog::EmptyTrash);
        let mut m = locked(&self.fs.mem);
        for g in m.mounts.iter_mut() {
            if g.token != 0 && tokens.contains(&g.token) {
                g.released = true;
            }
        }
    }

    fn mount_change(&self, root: i32, set: u32, clear: u32) -> SysResult<()> {
        self.fs.record(FsLog::Change(root, set, clear));
        if self.fs.no_copies.load(Ordering::SeqCst) {
            return Err(Errno::ENODEV);
        }
        if let Some(e) = locked(&self.fs.change_answers).pop_front() {
            return Err(e);
        }
        let mut m = locked(&self.fs.mem);
        let d = m.desc(root)?;
        let g = &mut m.mounts[d.gm];
        if set & 1 != 0 {
            g.ro = true;
        }
        if clear & 1 != 0 {
            g.ro = false;
        }
        if set & 8 != 0 {
            g.noexec = true;
        }
        if clear & 8 != 0 {
            g.noexec = false;
        }
        Ok(())
    }

    fn mount_tmpfs(&self, attrs: u32, options: &[u8]) -> SysResult<MadeMount> {
        self.fs.record(FsLog::Tmpfs(attrs, options.to_vec()));
        if self.fs.no_copies.load(Ordering::SeqCst) {
            return Err(Errno::ENODEV);
        }
        self.empty_trash();
        let dev = self.fs.mkfs();
        let mut m = locked(&self.fs.mem);
        let root = FsScript::root_of(&m, dev);
        let id = self.worn();
        if let Ok(r) = m.inode_mut(dev, root) {
            r.mode = S_IFDIR | 0o1777;
            r.uid = id.fsuid;
            r.gid = id.fsgid;
        }
        Ok(self
            .fs
            .new_guest(&mut m, dev, root, attrs & 1 != 0, attrs & 8 != 0))
    }

    fn tmpfs_reconfigure(&self, token: u64, options: &[u8]) -> SysResult<()> {
        self.fs.record(FsLog::Reconfigure(token, options.to_vec()));
        if let Some(e) = locked(&self.fs.change_answers).pop_front() {
            return Err(e);
        }
        Ok(())
    }

    fn mount_ramfs(&self, mode: u32, owner: Option<(u32, u32)>) -> SysResult<MadeMount> {
        self.fs.record(FsLog::Ramfs(mode, owner));
        if self.fs.no_copies.load(Ordering::SeqCst) {
            return Err(Errno::ENODEV);
        }
        let dev = {
            let mut d = locked(&self.fs.scratch_dev);
            match *d {
                Some(dev) => dev,
                None => {
                    let dev = self.fs.mkfs();
                    *d = Some(dev);
                    dev
                }
            }
        };
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let root = FsScript::root_of(&m, dev);
        let (uid, gid) = owner.unwrap_or((id.fsuid, id.fsgid));
        let ino = m.new_inode(
            dev,
            Inode {
                mode: S_IFDIR | (mode & 0o7777),
                uid,
                gid,
                nlink: 2,
                data: Data::Dir(BTreeMap::new()),
                parent: root,
                time: 0,
                xdev: false,
            },
        );
        let name = format!("m{ino}");
        m.add_entry(dev, root, name.as_bytes(), ino)?;
        Ok(self.fs.new_guest(&mut m, dev, ino, false, false))
    }

    fn open_at(
        &self,
        dir: i32,
        path: &[u8],
        flags: u32,
        mode: u32,
        resolve: u64,
    ) -> SysResult<(i32, FileId)> {
        self.fs
            .record(FsLog::Open(dir, path.to_vec(), flags, resolve));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let follow = flags & O_NOFOLLOW == 0 && flags & (O_CREAT | O_EXCL) != O_CREAT | O_EXCL;
        let found = m.lookup(&id, dir, path, resolve, follow)?;
        let gm = m.mounts[found.gm];
        let dev = gm.dev;
        let ino = match found.ino {
            None if flags & O_CREAT != 0 => {
                let pi = m.inode(dev, found.parent)?;
                if pi.nlink == 0 {
                    return Err(Errno::ENOENT);
                }
                if gm.ro {
                    return Err(Errno::EROFS);
                }
                if !may(&id, pi, 3) {
                    return Err(Errno::EACCES);
                }
                let t = m.tick();
                let ino = m.new_inode(
                    dev,
                    Inode {
                        mode: S_IFREG | (mode & 0o7777),
                        uid: id.fsuid,
                        gid: id.fsgid,
                        nlink: 1,
                        data: Data::File(Vec::new()),
                        parent: found.parent,
                        time: t,
                        xdev: false,
                    },
                );
                m.add_entry(dev, found.parent, &found.name, ino)?;
                ino
            }
            None => return Err(Errno::ENOENT),
            Some(ino) => {
                if flags & (O_CREAT | O_EXCL) == O_CREAT | O_EXCL {
                    return Err(Errno::EEXIST);
                }
                let i = m.inode(dev, ino)?.clone();
                if i.mode & S_IFMT == S_IFLNK && flags & O_PATH == 0 {
                    return Err(Errno::ELOOP);
                }
                if flags & O_DIRECTORY != 0 && !i.is_dir() {
                    return Err(Errno::ENOTDIR);
                }
                if flags & O_TMPFILE == O_TMPFILE {
                    if gm.ro {
                        return Err(Errno::EROFS);
                    }
                    let t = m.tick();
                    let tmp = m.new_inode(
                        dev,
                        Inode {
                            mode: S_IFREG | (mode & 0o7777),
                            uid: id.fsuid,
                            gid: id.fsgid,
                            nlink: 0,
                            data: Data::File(Vec::new()),
                            parent: ino,
                            time: t,
                            xdev: false,
                        },
                    );
                    let fd = m.new_fd(Desc {
                        gm: found.gm,
                        ino: tmp,
                        flags,
                        pos: 0,
                    });
                    return Ok((
                        fd,
                        FileId {
                            kind: S_IFREG,
                            dev: make_dev(8, dev as u32),
                            ino: tmp,
                        },
                    ));
                }
                if flags & O_PATH == 0 {
                    let acc = flags & O_ACCMODE;
                    let writes = acc == 1 || acc == 2 || flags & O_TRUNC != 0;
                    if i.is_dir() && writes {
                        return Err(Errno::EISDIR);
                    }
                    let want = match acc {
                        0 => 4,
                        1 => 2,
                        _ => 6,
                    } | if flags & O_TRUNC != 0 { 2 } else { 0 };
                    if !may(&id, &i, want) {
                        return Err(Errno::EACCES);
                    }
                    if writes && gm.ro && matches!(i.mode & S_IFMT, S_IFREG | S_IFDIR) {
                        return Err(Errno::EROFS);
                    }
                    if flags & O_TRUNC != 0
                        && let Ok(x) = m.inode_mut(dev, ino)
                        && let Data::File(b) = &mut x.data
                    {
                        b.clear();
                    }
                }
                ino
            }
        };
        let kind = m.inode(dev, ino)?.mode & S_IFMT;
        let _ = O_TMPFILE_BIT;
        let fd = m.new_fd(Desc {
            gm: found.gm,
            ino,
            flags,
            pos: 0,
        });
        Ok((
            fd,
            FileId {
                kind,
                dev: make_dev(8, dev as u32),
                ino,
            },
        ))
    }

    fn stat_at(&self, dir: i32, path: &[u8], resolve: u64, follow: bool) -> SysResult<Stat> {
        self.fs
            .record(FsLog::Stat(dir, path.to_vec(), resolve, follow));
        let id = self.worn();
        let m = locked(&self.fs.mem);
        if path.is_empty() {
            let d = m.desc(dir)?;
            return m.stat(m.mounts[d.gm].dev, d.ino);
        }
        let found = m.lookup(&id, dir, path, resolve, follow)?;
        let ino = found.ino.ok_or(Errno::ENOENT)?;
        m.stat(m.mounts[found.gm].dev, ino)
    }

    fn readlink_at(&self, dir: i32, path: &[u8], resolve: u64, buf: &mut [u8]) -> SysResult<usize> {
        self.fs.record(FsLog::Readlink(dir, path.to_vec()));
        let id = self.worn();
        let m = locked(&self.fs.mem);
        let (dev, ino) = if path.is_empty() {
            let d = m.desc(dir)?;
            (m.mounts[d.gm].dev, d.ino)
        } else {
            let found = m.lookup(&id, dir, path, resolve, false)?;
            (m.mounts[found.gm].dev, found.ino.ok_or(Errno::ENOENT)?)
        };
        match &m.inode(dev, ino)?.data {
            Data::Link(t) => {
                let n = t.len().min(buf.len());
                buf[..n].copy_from_slice(&t[..n]);
                Ok(n)
            }
            _ => Err(Errno::EINVAL),
        }
    }

    fn access_at(&self, dir: i32, path: &[u8], mode: u32, resolve: u64) -> SysResult<()> {
        self.fs.record(FsLog::Access(dir, path.to_vec(), mode));
        let id = self.worn();
        let m = locked(&self.fs.mem);
        let (gm, ino) = if path.is_empty() {
            let d = m.desc(dir)?;
            (d.gm, d.ino)
        } else {
            let found = m.lookup(&id, dir, path, resolve, true)?;
            (found.gm, found.ino.ok_or(Errno::ENOENT)?)
        };
        let g = m.mounts[gm];
        let i = m.inode(g.dev, ino)?;
        if mode & 2 != 0 && g.ro && matches!(i.mode & S_IFMT, S_IFREG | S_IFDIR | S_IFLNK) {
            return Err(Errno::EROFS);
        }
        if mode & 1 != 0 && g.noexec && i.mode & S_IFMT == S_IFREG {
            return Err(Errno::EACCES);
        }
        if !may(&id, i, mode & 7) {
            return Err(Errno::EACCES);
        }
        Ok(())
    }

    fn mkdir_at(&self, dir: i32, name: &[u8], mode: u32) -> SysResult<()> {
        self.fs.record(FsLog::Mkdir(dir, name.to_vec(), mode));
        assert!(!name.contains(&b'/'), "a name change names one name");
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let (dev, parent) = m.may_create(&id, dir, name)?;
        let t = m.tick();
        let ino = m.new_inode(
            dev,
            Inode {
                mode: S_IFDIR | (mode & 0o7777),
                uid: id.fsuid,
                gid: id.fsgid,
                nlink: 2,
                data: Data::Dir(BTreeMap::new()),
                parent,
                time: t,
                xdev: false,
            },
        );
        m.add_entry(dev, parent, name, ino)?;
        m.inode_mut(dev, parent)?.nlink += 1;
        Ok(())
    }

    fn mknod_at(&self, dir: i32, name: &[u8], mode: u32, _dev: u64) -> SysResult<()> {
        self.fs.record(FsLog::Mknod(dir, name.to_vec(), mode));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let (dev, parent) = m.may_create(&id, dir, name)?;
        let data = match mode & S_IFMT {
            S_IFREG => Data::File(Vec::new()),
            S_IFIFO | S_IFSOCK => Data::Node,
            _ => return Err(Errno::EPERM),
        };
        let t = m.tick();
        let ino = m.new_inode(
            dev,
            Inode {
                mode,
                uid: id.fsuid,
                gid: id.fsgid,
                nlink: 1,
                data,
                parent,
                time: t,
                xdev: false,
            },
        );
        m.add_entry(dev, parent, name, ino)
    }

    fn unlink_at(&self, dir: i32, name: &[u8], flags: u32) -> SysResult<()> {
        self.fs.record(FsLog::Unlink(dir, name.to_vec(), flags));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let (gm, dev, parent) = m.dir_of(dir)?;
        let pi = m.inode(dev, parent)?;
        if !may(&id, pi, 1) {
            return Err(Errno::EACCES);
        }
        let ino = m.child(dev, parent, name)?.ok_or(Errno::ENOENT)?;
        let i = m.inode(dev, ino)?.clone();
        if flags & AT_REMOVEDIR != 0 {
            if !i.is_dir() {
                return Err(Errno::ENOTDIR);
            }
            if matches!(&i.data, Data::Dir(e) if !e.is_empty()) {
                return Err(Errno::ENOTEMPTY);
            }
        } else if i.is_dir() {
            return Err(Errno::EISDIR);
        }
        if m.mounts[gm].ro {
            return Err(Errno::EROFS);
        }
        if !may(&id, m.inode(dev, parent)?, 3) {
            return Err(Errno::EACCES);
        }
        m.remove_entry(dev, parent, name)?;
        let t = m.tick();
        let x = m.inode_mut(dev, ino)?;
        x.time = t;
        if x.is_dir() {
            x.nlink = 0;
            m.inode_mut(dev, parent)?.nlink -= 1;
        } else {
            x.nlink -= 1;
        }
        Ok(())
    }

    fn symlink_at(&self, target: &[u8], dir: i32, name: &[u8]) -> SysResult<()> {
        self.fs
            .record(FsLog::Symlink(target.to_vec(), dir, name.to_vec()));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let (dev, parent) = m.may_create(&id, dir, name)?;
        let t = m.tick();
        let ino = m.new_inode(
            dev,
            Inode {
                mode: S_IFLNK | 0o777,
                uid: id.fsuid,
                gid: id.fsgid,
                nlink: 1,
                data: Data::Link(target.to_vec()),
                parent,
                time: t,
                xdev: false,
            },
        );
        m.add_entry(dev, parent, name, ino)
    }

    fn link_at(&self, fd: i32, dir: i32, name: &[u8]) -> SysResult<()> {
        self.fs.record(FsLog::Link(fd, dir, name.to_vec()));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let src = m.desc(fd)?;
        let (gm, dev, parent) = m.dir_of(dir)?;
        if gm != src.gm {
            return Err(Errno::EXDEV);
        }
        if m.inode(dev, src.ino)?.is_dir() {
            return Err(Errno::EPERM);
        }
        m.may_create(&id, dir, name)?;
        m.add_entry(dev, parent, name, src.ino)?;
        m.inode_mut(dev, src.ino)?.nlink += 1;
        Ok(())
    }

    fn rename_at(
        &self,
        old_dir: i32,
        old: &[u8],
        new_dir: i32,
        new: &[u8],
        flags: u32,
    ) -> SysResult<()> {
        self.fs.record(FsLog::Rename(
            old_dir,
            old.to_vec(),
            new_dir,
            new.to_vec(),
            flags,
        ));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let (ogm, dev, op) = m.dir_of(old_dir)?;
        let (ngm, _, np) = m.dir_of(new_dir)?;
        if ogm != ngm {
            return Err(Errno::EXDEV);
        }
        let src = m.child(dev, op, old)?.ok_or(Errno::ENOENT)?;
        let dst = m.child(dev, np, new)?;
        if flags & RENAME_NOREPLACE != 0 && dst.is_some() {
            return Err(Errno::EEXIST);
        }
        if flags & RENAME_EXCHANGE != 0 && dst.is_none() {
            return Err(Errno::ENOENT);
        }
        if m.mounts[ogm].ro {
            return Err(Errno::EROFS);
        }
        for d in [op, np] {
            if !may(&id, m.inode(dev, d)?, 3) {
                return Err(Errno::EACCES);
            }
        }
        let src_dir = m.inode(dev, src)?.is_dir();
        // A directory may not move below itself.
        if src_dir {
            let mut at = np;
            loop {
                if at == src {
                    return Err(Errno::EINVAL);
                }
                let up = m.inode(dev, at)?.parent;
                if up == at {
                    break;
                }
                at = up;
            }
        }
        if Some(src) == dst {
            return Ok(());
        }
        if flags & RENAME_EXCHANGE != 0 {
            let dst = dst.ok_or(Errno::ENOENT)?;
            m.add_entry(dev, op, old, dst)?;
            m.add_entry(dev, np, new, src)?;
            m.inode_mut(dev, src)?.parent = np;
            m.inode_mut(dev, dst)?.parent = op;
            return Ok(());
        }
        if let Some(d) = dst {
            let di = m.inode(dev, d)?.clone();
            match (src_dir, di.is_dir()) {
                (true, false) => return Err(Errno::ENOTDIR),
                (false, true) => return Err(Errno::EISDIR),
                (true, true) if matches!(&di.data, Data::Dir(e) if !e.is_empty()) => {
                    return Err(Errno::ENOTEMPTY);
                }
                _ => {}
            }
            let x = m.inode_mut(dev, d)?;
            if di.is_dir() {
                x.nlink = 0;
                m.inode_mut(dev, np)?.nlink -= 1;
            } else {
                x.nlink -= 1;
            }
        }
        m.remove_entry(dev, op, old)?;
        m.add_entry(dev, np, new, src)?;
        if src_dir {
            m.inode_mut(dev, src)?.parent = np;
            m.inode_mut(dev, op)?.nlink -= 1;
            m.inode_mut(dev, np)?.nlink += 1;
        }
        Ok(())
    }

    fn chmod_fd(&self, fd: i32, mode: u32) -> SysResult<()> {
        self.fs.record(FsLog::Chmod(fd, mode));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let g = m.mounts[d.gm];
        let i = m.inode(g.dev, d.ino)?;
        if !m.owner_or_fowner(&id, i) {
            return Err(Errno::EPERM);
        }
        if g.ro {
            return Err(Errno::EROFS);
        }
        let x = m.inode_mut(g.dev, d.ino)?;
        x.mode = (x.mode & S_IFMT) | (mode & 0o7777);
        Ok(())
    }

    fn chown_fd(&self, fd: i32, uid: u32, gid: u32) -> SysResult<()> {
        self.fs.record(FsLog::Chown(fd, uid, gid));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let g = m.mounts[d.gm];
        let i = m.inode(g.dev, d.ino)?;
        let may_chown = id.caps & CAP_CHOWN != 0
            || (i.uid == id.fsuid
                && (uid == u32::MAX || uid == i.uid)
                && (gid == u32::MAX || gid == id.fsgid || id.groups.contains(&gid)));
        if !may_chown {
            return Err(Errno::EPERM);
        }
        if g.ro {
            return Err(Errno::EROFS);
        }
        let x = m.inode_mut(g.dev, d.ino)?;
        if uid != u32::MAX {
            x.uid = uid;
        }
        if gid != u32::MAX {
            x.gid = gid;
        }
        Ok(())
    }

    fn utimens_fd(&self, fd: i32, times: Option<[(i64, i64); 2]>) -> SysResult<()> {
        self.fs.record(FsLog::Utimens(fd));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let g = m.mounts[d.gm];
        let i = m.inode(g.dev, d.ino)?;
        if times.is_some() && !m.owner_or_fowner(&id, i) {
            return Err(Errno::EPERM);
        }
        if times.is_none() && !m.owner_or_fowner(&id, i) && !may(&id, i, 2) {
            return Err(Errno::EACCES);
        }
        if g.ro {
            return Err(Errno::EROFS);
        }
        let t = match times {
            Some(t) => t[1].0,
            None => m.tick(),
        };
        m.inode_mut(g.dev, d.ino)?.time = t;
        Ok(())
    }

    fn truncate_fd(&self, fd: i32, len: i64) -> SysResult<()> {
        self.fs.record(FsLog::Truncate(fd, len));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let g = m.mounts[d.gm];
        let i = m.inode(g.dev, d.ino)?;
        if i.is_dir() {
            return Err(Errno::EISDIR);
        }
        if !may(&id, i, 2) {
            return Err(Errno::EACCES);
        }
        if g.ro {
            return Err(Errno::EROFS);
        }
        if let Data::File(b) = &mut m.inode_mut(g.dev, d.ino)?.data {
            b.resize(usize::try_from(len).map_err(|_| Errno::EINVAL)?, 0);
        }
        Ok(())
    }

    fn fstatfs(&self, fd: i32) -> SysResult<StatFs> {
        self.fs.record(FsLog::Statfs(fd));
        let m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let g = m.mounts[d.gm];
        Ok(StatFs {
            fs_type: 0xEF53,
            bsize: 4096,
            blocks: 1000,
            bfree: 500,
            bavail: 500,
            files: 100,
            ffree: 50,
            fsid: [g.dev as i32, 0],
            namelen: 255,
            frsize: 4096,
            flags: if g.ro { 0x1021 } else { 0x1020 },
        })
    }

    fn getdents64(&self, fd: i32, buf: &mut [u8]) -> SysResult<usize> {
        self.fs.record(FsLog::Getdents(fd));
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let dev = m.mounts[d.gm].dev;
        let i = m.inode(dev, d.ino)?;
        let Data::Dir(entries) = &i.data else {
            return Err(Errno::ENOTDIR);
        };
        let mut all: Vec<(Vec<u8>, u64)> = vec![(b".".to_vec(), d.ino), (b"..".to_vec(), i.parent)];
        all.extend(entries.iter().map(|(k, v)| (k.clone(), *v)));
        let mut at = 0;
        let mut pos = d.pos;
        while pos < all.len() {
            let (name, ino) = &all[pos];
            let reclen = (19 + name.len() + 1 + 7) & !7;
            if at + reclen > buf.len() {
                if at == 0 {
                    return Err(Errno::EINVAL);
                }
                break;
            }
            let kind = m.inode(dev, *ino).map_or(0, |x| match x.mode & S_IFMT {
                S_IFDIR => 4,
                S_IFREG => 8,
                S_IFLNK => 10,
                S_IFIFO => 1,
                S_IFSOCK => 12,
                _ => 0,
            });
            let rec = &mut buf[at..at + reclen];
            rec.fill(0);
            rec[0..8].copy_from_slice(&ino.to_ne_bytes());
            rec[8..16].copy_from_slice(&((pos + 1) as i64).to_ne_bytes());
            rec[16..18].copy_from_slice(&(reclen as u16).to_ne_bytes());
            rec[18] = kind;
            rec[19..19 + name.len()].copy_from_slice(name);
            at += reclen;
            pos += 1;
        }
        if let Some(x) = m.fds.get_mut(&fd) {
            x.pos = pos;
        }
        Ok(at)
    }

    fn xattr_get(&self, fd: i32, opath: bool, name: &[u8], buf: &mut [u8]) -> SysResult<usize> {
        self.fs.record(FsLog::Xattr(fd, opath, name.to_vec()));
        let id = self.worn();
        let m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let dev = m.mounts[d.gm].dev;
        let i = m.inode(dev, d.ino)?;
        if name.starts_with(b"user.") {
            if !i.is_dir() && i.mode & S_IFMT != S_IFREG {
                return Err(Errno::ENODATA);
            }
            if !may(&id, i, 4) {
                return Err(Errno::EACCES);
            }
        }
        let value = m
            .xattrs
            .get(&(dev, d.ino))
            .and_then(|x| x.get(name))
            .ok_or(Errno::ENODATA)?;
        if buf.is_empty() {
            return Ok(value.len());
        }
        if buf.len() < value.len() {
            return Err(Errno::ERANGE);
        }
        buf[..value.len()].copy_from_slice(value);
        Ok(value.len())
    }

    fn xattr_set(
        &self,
        fd: i32,
        opath: bool,
        name: &[u8],
        value: &[u8],
        flags: u32,
    ) -> SysResult<()> {
        self.fs.record(FsLog::Xattr(fd, opath, name.to_vec()));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let g = m.mounts[d.gm];
        let i = m.inode(g.dev, d.ino)?;
        if g.ro {
            return Err(Errno::EROFS);
        }
        if name.starts_with(b"user.") {
            if !i.is_dir() && i.mode & S_IFMT != S_IFREG {
                return Err(Errno::EPERM);
            }
            if !may(&id, i, 2) {
                return Err(Errno::EACCES);
            }
        } else if !m.owner_or_fowner(&id, i) {
            return Err(Errno::EPERM);
        }
        let names = m.xattrs.entry((g.dev, d.ino)).or_default();
        let exists = names.contains_key(name);
        if flags & 1 != 0 && exists {
            return Err(Errno::EEXIST);
        }
        if flags & 2 != 0 && !exists {
            return Err(Errno::ENODATA);
        }
        names.insert(name.to_vec(), value.to_vec());
        Ok(())
    }

    fn xattr_list(&self, fd: i32, opath: bool, buf: &mut [u8]) -> SysResult<usize> {
        self.fs.record(FsLog::Xattr(fd, opath, Vec::new()));
        let m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let dev = m.mounts[d.gm].dev;
        let mut list = Vec::new();
        for name in m
            .xattrs
            .get(&(dev, d.ino))
            .into_iter()
            .flat_map(BTreeMap::keys)
        {
            list.extend_from_slice(name);
            list.push(0);
        }
        if buf.is_empty() {
            return Ok(list.len());
        }
        if buf.len() < list.len() {
            return Err(Errno::ERANGE);
        }
        buf[..list.len()].copy_from_slice(&list);
        Ok(list.len())
    }

    fn xattr_remove(&self, fd: i32, opath: bool, name: &[u8]) -> SysResult<()> {
        self.fs.record(FsLog::Xattr(fd, opath, name.to_vec()));
        let id = self.worn();
        let mut m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        let g = m.mounts[d.gm];
        let i = m.inode(g.dev, d.ino)?;
        if g.ro {
            return Err(Errno::EROFS);
        }
        if name.starts_with(b"user.") && !may(&id, i, 2) {
            return Err(Errno::EACCES);
        }
        m.xattrs
            .get_mut(&(g.dev, d.ino))
            .and_then(|x| x.remove(name))
            .map(drop)
            .ok_or(Errno::ENODATA)
    }

    fn syncfs(&self, fd: i32) -> SysResult<()> {
        self.fs.record(FsLog::Syncfs(fd));
        Ok(())
    }

    /// A handle of 8 bytes, the inode, of type 1; a smaller room answers the 8 it needs with
    /// the type 255.
    fn name_to_handle(
        &self,
        fd: i32,
        room: u32,
        _fid: bool,
    ) -> SysResult<crate::fs::handle::FileHandle> {
        self.fs.record(FsLog::Handle(fd, room));
        let m = locked(&self.fs.mem);
        let d = m.desc(fd)?;
        if room < 8 {
            return Ok(crate::fs::handle::FileHandle {
                kind: 255,
                size: 8,
                bytes: Vec::new(),
                overflow: true,
            });
        }
        Ok(crate::fs::handle::FileHandle {
            kind: 1,
            size: 8,
            bytes: d.ino.to_ne_bytes().to_vec(),
            overflow: false,
        })
    }
}

impl SpaceFs for TestSpace {}

/// A test world whose view holds one filesystem bound at `/`, and a caller over its first
/// process: paths and buffers live in the test space from `0x10_0000` up.
pub struct Caller {
    pub world: super::World,
    pub ctx: crate::context::ThreadContext,
    pub dev: u64,
    space: std::sync::Arc<TestSpace>,
    next: u64,
}

impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller").field("dev", &self.dev).finish()
    }
}

impl Caller {
    /// A world whose filesystem `build` fills, bound read-write at `/`.
    pub fn new(build: impl FnOnce(&FsScript, u64)) -> Caller {
        Caller::with_binds(|fs, dev| {
            build(fs, dev);
            let root = fs.mount(dev, b"", false, false);
            fs.bind(b"/", root, 0);
        })
    }

    /// A world whose filesystem and binds `build` makes.
    pub fn with_binds(build: impl FnOnce(&FsScript, u64)) -> Caller {
        let host = TestHost::new();
        let dev = host.fs.mkfs();
        build(&host.fs, dev);
        let world = super::World::with(host, crate::sys::CallTable::build());
        Caller::over(
            world,
            dev,
            &crate::spawn::SpawnRequest {
                argv: vec![b"/bin/true".to_vec()],
                ..crate::spawn::SpawnRequest::default()
            },
        )
    }

    /// A caller over a new process of `world` made by `req`.
    pub fn over(world: super::World, dev: u64, req: &crate::spawn::SpawnRequest) -> Caller {
        let made = world
            .made_with(req)
            .unwrap_or_else(|e| panic!("a process over the test host: {e}"));
        let ctx = crate::context::ThreadContext::new(
            std::sync::Arc::clone(&world.kernel),
            std::sync::Arc::clone(&made.thread),
            std::sync::Arc::clone(&made.process),
            std::sync::Arc::clone(&made.space),
        );
        made.thread.set_host_tid(4242);
        let space = world.space_of(&ctx);
        Caller {
            world,
            ctx,
            dev,
            space,
            next: 0x10_0000,
        }
    }

    /// The byte at `addr` of the caller's space faults from now on.
    pub fn space_fault_at(&self, addr: u64) {
        self.space.fault_at(addr);
    }

    /// No byte of the caller's space faults.
    pub fn space_fault_clear(&self) {
        self.space.clear_fault();
    }

    /// Whether the caller's space leaves the answers' writes to the thread's next enter.
    pub fn space_defers(&self, on: bool) {
        self.space
            .defers
            .store(on, std::sync::atomic::Ordering::SeqCst);
    }

    /// The requests of the caller's space so far.
    pub fn space_log(&self) -> Vec<super::SpaceLog> {
        self.space.log()
    }

    /// The test host.
    pub fn host(&self) -> &TestHost {
        &self.world.host
    }

    /// The files part of the test host.
    pub fn fs(&self) -> &FsScript {
        &self.world.host.fs
    }

    /// Room for `len` bytes, aligned to 16.
    pub fn alloc(&mut self, len: usize) -> u64 {
        let at = self.next;
        self.next += ((len as u64) + 16 + 15) & !15;
        at
    }

    /// A NUL-terminated string in the space.
    pub fn str(&mut self, s: &[u8]) -> u64 {
        let at = self.alloc(s.len() + 1);
        let mut v = s.to_vec();
        v.push(0);
        self.space.poke(at, &v);
        at
    }

    /// Bytes in the space.
    pub fn bytes(&mut self, b: &[u8]) -> u64 {
        let at = self.alloc(b.len());
        self.space.poke(at, b);
        at
    }

    /// Reads the space.
    pub fn read(&self, addr: u64, len: usize) -> Vec<u8> {
        let mut b = vec![0u8; len];
        crate::platform::SpaceCore::read(&*self.space, addr, &mut b)
            .unwrap_or_else(|e| panic!("a read of the test space: {e}"));
        b
    }

    /// Serves call `nr` with these arguments.
    pub fn call(&mut self, nr: u32, args: &[u64]) -> SysResult<u64> {
        let mut a = [0u64; 6];
        a[..args.len()].copy_from_slice(args);
        self.ctx.regs.set_args(a);
        self.ctx.call.nr = u64::from(nr);
        crate::sys::dispatch(&mut self.ctx, u64::from(nr))
    }

    /// `openat(AT_FDCWD, path, flags, mode)`.
    pub fn open(&mut self, path: &[u8], flags: u32, mode: u32) -> SysResult<i32> {
        let p = self.str(path);
        self.call(
            crate::sys::nr::OPENAT,
            &[(-100i64) as u64, p, u64::from(flags), u64::from(mode)],
        )
        .map(|fd| fd as i32)
    }

    /// `newfstatat(dirfd, path, buf, flags)`, the answer parsed.
    pub fn stat_at(&mut self, dirfd: i32, path: &[u8], flags: u32) -> SysResult<Stat> {
        let p = self.str(path);
        let buf = self.alloc(144);
        self.call(
            crate::sys::nr::NEWFSTATAT,
            &[i64::from(dirfd) as u64, p, buf, u64::from(flags)],
        )?;
        Ok(parse_stat(&self.read(buf, 144)))
    }

    /// `stat(path)`.
    pub fn stat(&mut self, path: &[u8]) -> SysResult<Stat> {
        self.stat_at(-100, path, 0)
    }

    /// `lstat(path)`.
    pub fn lstat(&mut self, path: &[u8]) -> SysResult<Stat> {
        self.stat_at(-100, path, crate::fs::types::AT_SYMLINK_NOFOLLOW)
    }

    /// A call of one path argument and further plain arguments.
    pub fn path_call(&mut self, nr: u32, path: &[u8], rest: &[u64]) -> SysResult<u64> {
        let p = self.str(path);
        let mut args = vec![p];
        args.extend_from_slice(rest);
        self.call(nr, &args)
    }

    /// A call of two path arguments.
    pub fn two_paths(&mut self, nr: u32, a: &[u8], b: &[u8]) -> SysResult<u64> {
        let (pa, pb) = (self.str(a), self.str(b));
        self.call(nr, &[pa, pb])
    }

    /// `readlink(path)`.
    pub fn readlink(&mut self, path: &[u8]) -> SysResult<Vec<u8>> {
        let buf = self.alloc(4096);
        let n = self.path_call(crate::sys::nr::READLINK, path, &[buf, 4096])?;
        Ok(self.read(buf, n as usize))
    }

    /// `getcwd`.
    pub fn getcwd(&mut self) -> SysResult<Vec<u8>> {
        let buf = self.alloc(4096);
        let n = self.call(crate::sys::nr::GETCWD, &[buf, 4096])?;
        let mut v = self.read(buf, n as usize);
        v.pop();
        Ok(v)
    }

    /// Every name of the directory `fd` names, read by `getdents64` with a small buffer.
    pub fn dents(&mut self, fd: i32) -> SysResult<Vec<(Vec<u8>, u8)>> {
        let mut out = Vec::new();
        loop {
            let buf = self.alloc(128);
            let n = self.call(crate::sys::nr::GETDENTS64, &[fd as u64, buf, 128])? as usize;
            if n == 0 {
                return Ok(out);
            }
            let b = self.read(buf, n);
            let mut at = 0;
            while at < n {
                let reclen = usize::from(u16::from_ne_bytes([b[at + 16], b[at + 17]]));
                let name = &b[at + 19..at + reclen];
                let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                out.push((name[..end].to_vec(), b[at + 18]));
                at += reclen;
            }
        }
    }

    /// Wears the identity of a user with no capability.
    pub fn become_user(&mut self, uid: u32, gid: u32) {
        let creds = crate::task::Credentials::for_spawn(uid, gid, &[], None, false, None)
            .unwrap_or_else(|e| panic!("credentials of a user: {e}"));
        drop(self.ctx.thread.creds.commit(std::sync::Arc::new(creds)));
        crate::serve::wear_identity(&mut self.ctx)
            .unwrap_or_else(|e| panic!("a wear of the test host: {e}"));
    }
}

/// A `struct stat` as the call wrote it.
pub fn parse_stat(b: &[u8]) -> Stat {
    let w = |at: usize| {
        let mut x = [0u8; 8];
        x.copy_from_slice(&b[at..at + 8]);
        u64::from_ne_bytes(x)
    };
    let h = |at: usize| {
        let mut x = [0u8; 4];
        x.copy_from_slice(&b[at..at + 4]);
        u32::from_ne_bytes(x)
    };
    Stat {
        dev: w(0),
        ino: w(8),
        nlink: w(16),
        mode: h(24),
        uid: h(28),
        gid: h(32),
        rdev: w(40),
        size: w(48) as i64,
        blksize: w(56) as i64,
        blocks: w(64) as i64,
        atime: (w(72) as i64, w(80) as i64),
        mtime: (w(88) as i64, w(96) as i64),
        ctime: (w(104) as i64, w(112) as i64),
    }
}

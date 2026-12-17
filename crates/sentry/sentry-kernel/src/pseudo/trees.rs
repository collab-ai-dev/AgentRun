//! The nodes of the sentry trees (`/proc`, `/sys`, `/dev` and devpts) and their open files: the
//! files subsystem's view reaches them through [`fs::trees::Trees`](crate::fs::trees::Trees).
//!
//! A node is resolved from its path inside its tree at each lookup. A file renders at its open
//! and again at each read from offset 0; a file of a process's directory holds its process, so
//! once the process ended and was reaped a render answers `ESRCH`.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::trees::{Node as ViewNode, Tree, Trees};
use crate::fs::types::{
    O_CREAT, O_DIRECTORY, O_TRUNC, S_IFCHR, S_IFDIR, S_IFLNK, S_IFREG, Stat, make_dev,
};
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    Device, FileRef, O_ACCMODE, O_RDONLY, SentryFile, SentryKind, Sink, sentry_file,
};
use crate::io::rw::{SEEK_CUR, SEEK_END, SEEK_SET};
use crate::io::{GuestSys, SysTree};
use crate::lock::Lock;
use crate::platform::{Errno, SysResult};
use crate::pseudo::proc::{self, GUEST_FILES, NS_NAMES, OWN_FILES, PID_DIRS, PID_FILES};
use crate::pseudo::{dev, devpts, inode, pty};
use crate::task::{Process, Thread};

/// The anonymous devices of the trees.
pub const PROC_MINOR: u32 = 0xFFF00;
pub const SYS_MINOR: u32 = 0xFFF01;
pub const DEV_MINOR: u32 = 0xFFF03;
pub const DEVPTS_MINOR: u32 = 0xFFF10;
/// The device of the empty directory that covers a masked path: a filesystem of its own.
pub const EMPTY_MINOR: u32 = 24;

/// `d_type` values.
pub const DT_DIR: u8 = 4;
pub const DT_CHR: u8 = 2;
pub const DT_REG: u8 = 8;
pub const DT_LNK: u8 = 10;

/// The files of `/sys/kernel/mm/transparent_hugepage`.
const THP: [(&str, &str); 3] = [
    ("enabled", "always [madvise] never\n"),
    ("hpage_pmd_size", "2097152\n"),
    (
        "shmem_enabled",
        "always within_size advise [never] deny force\n",
    ),
];

/// A directory of a tree.
#[derive(Clone, Debug)]
pub enum Dir {
    ProcRoot,
    /// A process's directory, or a thread's under `task/`.
    Pid(Arc<Process>, Option<Arc<Thread>>),
    Task(Arc<Process>),
    Fd(Arc<Process>),
    Fdinfo(Arc<Process>),
    /// A process's `ns` directory.
    Ns(Arc<Process>),
    /// A process's `net` directory.
    Net(Arc<Process>, Option<Arc<Thread>>),
    /// A directory of `/proc/sys`, by its path below it.
    Sysctl(Vec<u8>),
    /// A directory of fixed entries.
    Fixed(&'static [&'static str], &'static [u8]),
    DevRoot,
    /// The root of a devpts instance, by its number.
    DevptsRoot(u32),
    /// `/proc/pressure`: the guest's files that it has.
    Pressure,
    /// `/sys/devices/system`: `cpu` and `node` where the guest has them.
    System,
    /// A directory of a guest sysfs tree, by its path below the tree's root.
    GuestSys(SysTree, Vec<u8>),
    /// The root of an mqueue mount: the queues of the reader's IPC namespace.
    Mqueue,
}

/// The cgroup2 files `/sys/fs/cgroup` shows where the sentry's cgroup has them.
pub const CGROUP_FILES: [&str; 22] = [
    "cgroup.controllers",
    "cgroup.type",
    "cpu.max",
    "cpu.pressure",
    "cpu.stat",
    "cpu.weight",
    "cpuset.cpus.effective",
    "cpuset.mems.effective",
    "io.pressure",
    "memory.current",
    "memory.events",
    "memory.high",
    "memory.low",
    "memory.max",
    "memory.min",
    "memory.peak",
    "memory.pressure",
    "memory.stat",
    "memory.swap.current",
    "memory.swap.max",
    "pids.current",
    "pids.max",
];

/// The node of a guest sysfs tree at `path` (names below the tree's root).
fn guest_sys_node(ctx: &ThreadContext, tree: SysTree, path: &[&[u8]]) -> SysResult<Node> {
    // The cgroup directory shows its root and the listed files alone.
    if tree == SysTree::Cgroup {
        match path {
            [] => {}
            [name] if find(&CGROUP_FILES, name).is_some() => {}
            _ => return Err(Errno::ENOENT),
        }
    }
    let joined = path.join(&b'/');
    let got = match ctx.kernel.host().guest_sys(tree, &joined) {
        // With no cgroup2 the place stays, an empty directory, as sysfs keeps it.
        Err(_) if tree == SysTree::Cgroup && joined.is_empty() => {
            return Ok(Node::Dir(Dir::GuestSys(tree, joined)));
        }
        got => got?,
    };
    match got {
        GuestSys::Dir(_) if tree == SysTree::Cgroup && !joined.is_empty() => Err(Errno::ENOENT),
        GuestSys::Dir(_) => Ok(Node::Dir(Dir::GuestSys(tree, joined))),
        GuestSys::File(_) => Ok(Node::File(FileNode::GuestSys(tree, joined))),
    }
}

/// The files of `/proc/pressure`, as the guest names them below its `/proc`.
pub const PRESSURE: [&str; 4] = [
    "pressure/cpu",
    "pressure/io",
    "pressure/memory",
    "pressure/irq",
];

/// The files of `/proc/pressure` the guest has.
fn pressure_files(ctx: &ThreadContext) -> Vec<&'static str> {
    PRESSURE
        .iter()
        .copied()
        .filter(|n| ctx.kernel.host().guest_proc(n.as_bytes()).is_ok())
        .collect()
}

/// A file of a tree.
#[derive(Clone, Debug)]
pub enum FileNode {
    /// A root file of `/proc` of the sentry's own.
    Own(&'static str),
    /// A root file of `/proc` whose content is the guest's.
    Guest(&'static str),
    Pid(Arc<Process>, Option<Arc<Thread>>, &'static str),
    Fdinfo(Arc<Process>, i32),
    /// A file of a process's `net` directory.
    Net(Arc<Process>, Option<Arc<Thread>>, &'static str),
    Sysctl(Vec<u8>),
    /// A file of `/sys` of fixed text.
    Sys(&'static str),
    /// A file of a guest sysfs tree, by its path below the tree's root.
    GuestSys(SysTree, Vec<u8>),
    /// `/proc/<pid>/mem`.
    Mem(Arc<Process>),
    /// A queue of an mqueue mount, by its name.
    Queue(Vec<u8>),
}

/// A device node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevNode {
    Plain(Device),
    Tty,
    Ptmx,
    /// Terminal `index` of the devpts instance `instance`.
    Pts {
        instance: u32,
        index: u32,
    },
}

/// A node of a tree.
#[derive(Clone, Debug)]
pub enum Node {
    Dir(Dir),
    File(FileNode),
    Link(Vec<u8>),
    Device(DevNode),
    /// A magic link to a view path (`exe`): a walk continues from the object itself.
    Magic(Vec<u8>),
    /// A namespace's file (`ns/<name>`): it reads as its link text and opens as the namespace.
    Ns(crate::proc::ns::NsRef),
    /// `fd/N`: its link text and its open file; a real file of a stored view path opens by that
    /// path, any other object as itself.
    Fd {
        text: Vec<u8>,
        file: Arc<OpenFile>,
        by_path: bool,
    },
}

/// A path a link of `/proc` shows, as a reader with a root of its own sees it: below that root, from
/// it; a path outside it as it is.
pub(crate) fn below_reader_root(ctx: &ThreadContext, text: Vec<u8>) -> Vec<u8> {
    // A place in a detached tree shows from that tree's root.
    if let Some(place) = crate::fs::view::place_of(&text) {
        let rest = &text[place.len()..];
        return if rest.is_empty() {
            b"/".to_vec()
        } else {
            rest.to_vec()
        };
    }
    let root = ctx.thread.fs.context.get().state().root.clone();
    let Some(root) = root.filter(|r| **r != *b"/") else {
        return text;
    };
    match text.strip_prefix(&*root) {
        Some([]) => b"/".to_vec(),
        Some(rest) if rest.starts_with(b"/") => rest.to_vec(),
        _ => text,
    }
}

/// Whether an open of the node at `inner` of `tree` through a `nodev` mount answers `EACCES`:
/// every name of `/dev` but its root and `pts`, `shm` and `fd` with what lies below them, and
/// every name of a devpts instance but its root.
pub fn nodev_refuses(tree: Tree, inner: &[u8]) -> bool {
    match tree {
        Tree::Dev => !matches!(
            names(inner).first().copied(),
            None | Some(b"pts") | Some(b"shm") | Some(b"fd")
        ),
        Tree::Devpts(_) => !names(inner).is_empty(),
        _ => false,
    }
}

/// The open file a descriptor's link (`fd/N` of a process) at `inner` of `tree` leads to.
pub fn file_of_link(ctx: &ThreadContext, tree: Tree, inner: &[u8]) -> Option<Arc<OpenFile>> {
    match resolve(ctx, tree, inner) {
        Ok(Node::Fd { file, .. }) => Some(file),
        _ => None,
    }
}

/// The devpts instances whose devices are told apart.
const DEVPTS_INSTANCES: u32 = 0xE0;

/// The tree's anonymous device.
fn tree_dev(tree: Tree) -> u64 {
    make_dev(
        0,
        match tree {
            Tree::Proc => PROC_MINOR,
            Tree::Sys => SYS_MINOR,
            Tree::Devpts(n) => DEVPTS_MINOR + n % DEVPTS_INSTANCES,
            Tree::Empty => EMPTY_MINOR,
            _ => DEV_MINOR,
        },
    )
}

/// The device and inode of `/dev/<name>`, which an open file of that node answers as its path
/// does.
pub fn device_identity(name: &str) -> (u64, u64) {
    let mut inner = Vec::with_capacity(name.len() + 1);
    inner.push(b'/');
    inner.extend_from_slice(name.as_bytes());
    (tree_dev(Tree::Dev), inode(&canonical(Tree::Dev, &inner)))
}

/// The process of an open `/proc/<id>` directory, which takes a signal as the process's pidfd
/// would; a thread's directory below `task` is none.
pub fn process_dir_of(file: &OpenFile) -> Option<Arc<Process>> {
    let d = crate::io::file::object_as::<PseudoDir>(file)?;
    let Dir::Pid(p, t) = &d.dir else {
        return None;
    };
    let below_task = || {
        file.path
            .as_deref()
            .is_some_and(|path| path.split(|&b| b == b'/').any(|n| n == b"task"))
    };
    (d.tree == Tree::Proc && (t.is_none() || !below_task())).then(|| Arc::clone(p))
}

/// Whether `dev` is the device of a devpts instance, whose filesystem keeps no extended
/// attributes.
pub fn is_devpts(dev: u64) -> bool {
    use crate::fs::types::{major_of, minor_of};
    major_of(dev) == 0 && (DEVPTS_MINOR..DEVPTS_MINOR + DEVPTS_INSTANCES).contains(&minor_of(dev))
}

/// The device and inode of terminal `index` of devpts instance `instance`, as a stat of its path
/// answers them.
pub fn pts_identity(instance: u32, index: u32) -> (u64, u64) {
    (tree_dev(Tree::Devpts(instance)), u64::from(index) + 3)
}

/// The device and inode of `/dev/ptmx`, which a master opened through it keeps.
pub fn ptmx_identity() -> (u64, u64) {
    (tree_dev(Tree::Dev), inode(&canonical(Tree::Dev, b"/ptmx")))
}

fn names(inner: &[u8]) -> Vec<&[u8]> {
    inner
        .split(|&b| b == b'/')
        .filter(|n| !n.is_empty() && *n != b".")
        .collect()
}

/// A decimal name with no leading zero.
fn number(name: &[u8]) -> Option<i32> {
    if name.is_empty()
        || (name.len() > 1 && name[0] == b'0')
        || !name.iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    std::str::from_utf8(name).ok()?.parse().ok()
}

fn find(list: &[&'static str], name: &[u8]) -> Option<&'static str> {
    list.iter().copied().find(|n| n.as_bytes() == name)
}

/// Resolves the node at `inner` of `tree`.
pub fn resolve(ctx: &ThreadContext, tree: Tree, inner: &[u8]) -> SysResult<Node> {
    let path = names(inner);
    match tree {
        Tree::Proc => resolve_proc(ctx, &path),
        Tree::Sys => resolve_sys(ctx, &path),
        Tree::Dev => resolve_dev(ctx, &path),
        Tree::Devpts(n) => resolve_devpts(ctx, n, &path),
        Tree::Mqueue => match path.as_slice() {
            [] => Ok(Node::Dir(Dir::Mqueue)),
            [name] if crate::ipc::mq::tree_queue(ctx, name).is_some() => {
                Ok(Node::File(FileNode::Queue(name.to_vec())))
            }
            [_] => Err(Errno::ENOENT),
            _ => Err(Errno::ENOTDIR),
        },
        // The cover of a masked path: an empty directory.
        Tree::Empty => match path.as_slice() {
            [] => Ok(Node::Dir(Dir::Fixed(&[], b"/"))),
            _ => Err(Errno::ENOENT),
        },
        _ => Err(Errno::ENOENT),
    }
}

fn resolve_proc(ctx: &ThreadContext, path: &[&[u8]]) -> SysResult<Node> {
    let Some((&first, rest)) = path.split_first() else {
        return Ok(Node::Dir(Dir::ProcRoot));
    };
    match first {
        b"self" if rest.is_empty() => {
            return Ok(Node::Link(
                proc::local(ctx, ctx.process.id()).to_string().into_bytes(),
            ));
        }
        b"self" => {
            let mut p = vec![ctx.process.id().to_string().into_bytes()];
            p.extend(rest.iter().map(|n| n.to_vec()));
            let refs: Vec<&[u8]> = p.iter().map(Vec::as_slice).collect();
            return resolve_pid_global(ctx, &refs);
        }
        b"thread-self" if rest.is_empty() => {
            return Ok(Node::Link(
                format!(
                    "{}/task/{}",
                    proc::local(ctx, ctx.process.id()),
                    proc::local(ctx, ctx.thread.id())
                )
                .into_bytes(),
            ));
        }
        // A name below `thread-self`: the calling thread's directory under its process's `task`.
        b"thread-self" => {
            let mut p = vec![
                ctx.process.id().to_string().into_bytes(),
                b"task".to_vec(),
                proc::local(ctx, ctx.thread.id()).to_string().into_bytes(),
            ];
            p.extend(rest.iter().map(|n| n.to_vec()));
            let refs: Vec<&[u8]> = p.iter().map(Vec::as_slice).collect();
            return resolve_pid_global(ctx, &refs);
        }
        b"mounts" if rest.is_empty() => return Ok(Node::Link(b"self/mounts".to_vec())),
        b"net" if rest.is_empty() => return Ok(Node::Link(b"self/net".to_vec())),
        // A name below the `net` link: the caller's own `net`, as the link names it.
        b"net" => {
            let mut p = vec![ctx.process.id().to_string().into_bytes(), b"net".to_vec()];
            p.extend(rest.iter().map(|n| n.to_vec()));
            let refs: Vec<&[u8]> = p.iter().map(Vec::as_slice).collect();
            return resolve_pid_global(ctx, &refs);
        }
        b"fs" if rest.is_empty() => return Ok(Node::Dir(Dir::Fixed(&[], b"/fs"))),
        b"pressure" => {
            let has = pressure_files(ctx);
            return match rest {
                [] if !has.is_empty() => Ok(Node::Dir(Dir::Pressure)),
                [name] => has
                    .into_iter()
                    .find(|n| n.strip_prefix("pressure/").map(str::as_bytes) == Some(*name))
                    .map(|n| Node::File(FileNode::Guest(n)))
                    .ok_or(Errno::ENOENT),
                _ => Err(Errno::ENOENT),
            };
        }
        b"sys" => return resolve_sysctl(ctx, rest),
        _ => {}
    }
    if rest.is_empty() {
        if let Some(n) = find(&GUEST_FILES, first) {
            return Ok(Node::File(FileNode::Guest(n)));
        }
        if let Some(n) = find(&OWN_FILES, first) {
            return Ok(Node::File(FileNode::Own(n)));
        }
    }
    let local = number(first).ok_or(Errno::ENOENT)?;
    let global = ctx.process.pidns().global_id(local).ok_or(Errno::ENOENT)?;
    let mut p = vec![global.to_string().into_bytes()];
    p.extend(rest.iter().map(|n| n.to_vec()));
    let refs: Vec<&[u8]> = p.iter().map(Vec::as_slice).collect();
    resolve_pid_global(ctx, &refs)
}

/// The process and the thread a global ID names: a process's ID names the process; any other
/// thread's ID names its thread.
fn task_of(ctx: &ThreadContext, global: i32) -> Option<(Arc<Process>, Option<Arc<Thread>>)> {
    let table = ctx.kernel.table.lock();
    if let Some(p) = table.process(global) {
        return Some((Arc::clone(p), None));
    }
    let t = Arc::clone(table.thread(global)?);
    drop(table);
    let p = t.process()?;
    Some((p, Some(t)))
}

fn resolve_pid_global(ctx: &ThreadContext, path: &[&[u8]]) -> SysResult<Node> {
    let global = number(path[0]).ok_or(Errno::ENOENT)?;
    let (p, t) = task_of(ctx, global).ok_or(Errno::ENOENT)?;
    // `/proc/<tid>` of a thread that leads no process holds its process's `task` too.
    if t.is_some() && path.get(1) == Some(&&b"task"[..]) {
        return resolve_task(ctx, p, None, &path[1..]);
    }
    resolve_task(ctx, p, t, &path[1..])
}

/// The thread whose places (`cwd`, `root`) a process's directory shows: the named thread, else
/// the process's first; none for a zombie or an ended thread.
fn places_of(p: &Process, t: Option<&Arc<Thread>>) -> Option<Arc<Thread>> {
    if p.state.lock().zombie.is_some() {
        return None;
    }
    let thread = t.cloned().or_else(|| p.threads().into_iter().next())?;
    thread.alive().then_some(thread)
}

fn resolve_task(
    ctx: &ThreadContext,
    p: Arc<Process>,
    t: Option<Arc<Thread>>,
    rest: &[&[u8]],
) -> SysResult<Node> {
    let Some((&name, rest)) = rest.split_first() else {
        return Ok(Node::Dir(Dir::Pid(p, t)));
    };
    if find(&proc::READ_RIGHT, name).is_some() && !proc::may_read(ctx, &p) {
        return Err(Errno::EACCES);
    }
    match name {
        b"mem" if rest.is_empty() => Ok(Node::File(FileNode::Mem(p))),
        b"task" if t.is_none() => match rest {
            [] => Ok(Node::Dir(Dir::Task(p))),
            [tid, more @ ..] => {
                let local = number(tid).ok_or(Errno::ENOENT)?;
                let global = ctx.process.pidns().global_id(local).ok_or(Errno::ENOENT)?;
                let thread = p
                    .threads()
                    .into_iter()
                    .find(|x| x.id() == global)
                    .ok_or(Errno::ENOENT)?;
                resolve_task(ctx, p, Some(thread), more)
            }
        },
        b"fd" => match rest {
            [] => Ok(Node::Dir(Dir::Fd(p))),
            [n] => {
                let fd = number(n).ok_or(Errno::ENOENT)?;
                let table = proc::table_of(&p).ok_or(Errno::ENOENT)?;
                let file = table.get(fd).ok_or(Errno::ENOENT)?;
                let text = below_reader_root(ctx, proc::fd_link(ctx, &file, fd));
                let by_path = file.real.is_some()
                    && matches!(file.kind, FileKind::Directory | FileKind::Fifo)
                    && file.view_path().is_some_and(|p| *p == *text);
                Ok(Node::Fd {
                    text,
                    file,
                    by_path,
                })
            }
            // A name past the link: the walk goes on from the descriptor's own place.
            _ => Err(Errno::ELOOP),
        },
        b"fdinfo" => match rest {
            [] => Ok(Node::Dir(Dir::Fdinfo(p))),
            [n] => {
                let fd = number(n).ok_or(Errno::ENOENT)?;
                let table = proc::table_of(&p).ok_or(Errno::ENOENT)?;
                table.get(fd).ok_or(Errno::ENOENT)?;
                Ok(Node::File(FileNode::Fdinfo(p, fd)))
            }
            _ => Err(Errno::ENOTDIR),
        },
        b"net" => {
            let ns = net_of(ctx, &p, t.as_ref());
            match rest {
                [] => Ok(Node::Dir(Dir::Net(p, t))),
                [n] => {
                    let name = crate::net::procnet::find(&ns, n)?;
                    Ok(Node::File(FileNode::Net(p, t, name)))
                }
                _ => Err(Errno::ENOTDIR),
            }
        }
        b"ns" => match rest {
            [] => Ok(Node::Dir(Dir::Ns(p))),
            [n] => {
                let name = find(&NS_NAMES, n).ok_or(Errno::ENOENT)?;
                crate::proc::ns::namespace_of(&ctx.kernel, &p, t.as_ref(), name)
                    .map(Node::Ns)
                    .ok_or(Errno::ENOENT)
            }
            _ => Err(Errno::ELOOP),
        },
        // A name past a place's link: the walk goes on from the place.
        b"cwd" | b"root" | b"exe" if !rest.is_empty() => Err(Errno::ELOOP),
        // The places, as the reader's root shows them.
        b"cwd" => {
            let thread = places_of(&p, t.as_ref()).ok_or(Errno::ENOENT)?;
            let cwd = thread.fs.context.get().cwd();
            Ok(Node::Link(below_reader_root(ctx, cwd)))
        }
        b"root" => {
            let thread = places_of(&p, t.as_ref()).ok_or(Errno::ENOENT)?;
            let state = thread.fs.context.get().state();
            let root = state
                .root
                .as_deref()
                .map_or_else(|| b"/".to_vec(), <[u8]>::to_vec);
            Ok(Node::Link(below_reader_root(ctx, root)))
        }
        b"exe" => {
            let s = p.state.lock();
            // A zombie has no image any more.
            let exe = if s.zombie.is_some() {
                Vec::new()
            } else {
                s.exec.exe.clone()
            };
            drop(s);
            if exe.is_empty() {
                Err(Errno::ENOENT)
            } else {
                Ok(Node::Magic(exe))
            }
        }
        b"children" if rest.is_empty() && t.is_some() => {
            Ok(Node::File(FileNode::Pid(p, t, "children")))
        }
        _ if rest.is_empty() => {
            let n = find(&PID_FILES, name).ok_or(Errno::ENOENT)?;
            Ok(Node::File(FileNode::Pid(p, t, n)))
        }
        _ => Err(Errno::ENOENT),
    }
}

/// The network namespace of a process's directory: its thread's, else its first thread's.
fn net_of(
    ctx: &ThreadContext,
    p: &Process,
    t: Option<&Arc<Thread>>,
) -> Arc<crate::net::NetNamespace> {
    let thread = t.cloned().or_else(|| p.threads().into_iter().next());
    match thread {
        Some(th) => crate::net::namespace_of(&ctx.kernel, &th),
        None => Arc::clone(&ctx.kernel.net.first),
    }
}

fn resolve_sysctl(ctx: &ThreadContext, rest: &[&[u8]]) -> SysResult<Node> {
    let path = rest.join(&b'/');
    if proc::sysctl_dir(&path).is_some() {
        return Ok(Node::Dir(Dir::Sysctl(path)));
    }
    if proc::sysctl(&path).is_some() {
        return Ok(Node::File(FileNode::Sysctl(path)));
    }
    match super::sysctl::lookup(ctx, &path) {
        Some(true) => Ok(Node::Dir(Dir::Sysctl(path))),
        Some(false) => Ok(Node::File(FileNode::Sysctl(path))),
        None => Err(Errno::ENOENT),
    }
}

fn resolve_sys(ctx: &ThreadContext, path: &[&[u8]]) -> SysResult<Node> {
    static ROOT: [&str; 3] = ["devices", "fs", "kernel"];
    static DEVICES: [&str; 1] = ["system"];
    static KERNEL: [&str; 1] = ["mm"];
    static MM: [&str; 1] = ["transparent_hugepage"];
    static THP_NAMES: [&str; 3] = ["enabled", "hpage_pmd_size", "shmem_enabled"];
    static FS: [&str; 1] = ["cgroup"];
    Ok(Node::Dir(match path {
        [] => Dir::Fixed(&ROOT, b"/"),
        [b"devices"] => Dir::Fixed(&DEVICES, b"/devices"),
        [b"devices", b"system"] => Dir::System,
        [b"devices", b"system", b"cpu", rest @ ..] => {
            return guest_sys_node(ctx, SysTree::Cpu, rest);
        }
        [b"devices", b"system", b"node", rest @ ..] => {
            return guest_sys_node(ctx, SysTree::Node, rest);
        }
        [b"kernel"] => Dir::Fixed(&KERNEL, b"/kernel"),
        [b"kernel", b"mm"] => Dir::Fixed(&MM, b"/kernel/mm"),
        [b"kernel", b"mm", b"transparent_hugepage"] => {
            Dir::Fixed(&THP_NAMES, b"/kernel/mm/transparent_hugepage")
        }
        [b"kernel", b"mm", b"transparent_hugepage", name] => {
            let (n, _) = THP
                .iter()
                .find(|(n, _)| n.as_bytes() == *name)
                .ok_or(Errno::ENOENT)?;
            return Ok(Node::File(FileNode::Sys(n)));
        }
        [b"fs"] => Dir::Fixed(&FS, b"/fs"),
        [b"fs", b"cgroup", rest @ ..] => return guest_sys_node(ctx, SysTree::Cgroup, rest),
        [b"hypervisor"] => Dir::Fixed(&[], b"/hypervisor"),
        _ => return Err(Errno::ENOENT),
    }))
}

/// The entries of `/dev`.
pub const DEV_NAMES: [&str; 13] = [
    "null", "zero", "full", "random", "urandom", "tty", "ptmx", "pts", "shm", "fd", "stdin",
    "stdout", "stderr",
];

fn resolve_dev(ctx: &ThreadContext, path: &[&[u8]]) -> SysResult<Node> {
    Ok(match path {
        // `pts` is the first devpts instance.
        [b"pts", rest @ ..] => return resolve_devpts(ctx, 0, rest),
        [] => Node::Dir(Dir::DevRoot),
        [b"null"] => Node::Device(DevNode::Plain(Device::Null)),
        [b"zero"] => Node::Device(DevNode::Plain(Device::Zero)),
        [b"full"] => Node::Device(DevNode::Plain(Device::Full)),
        [b"random"] => Node::Device(DevNode::Plain(Device::Random)),
        [b"urandom"] => Node::Device(DevNode::Plain(Device::Urandom)),
        [b"tty"] => Node::Device(DevNode::Tty),
        [b"ptmx"] => Node::Device(DevNode::Ptmx),
        [b"shm"] => Node::Dir(Dir::Fixed(&[], b"/shm")),
        [b"fd"] => Node::Link(b"/proc/self/fd".to_vec()),
        [b"stdin"] => Node::Link(b"/proc/self/fd/0".to_vec()),
        [b"stdout"] => Node::Link(b"/proc/self/fd/1".to_vec()),
        [b"stderr"] => Node::Link(b"/proc/self/fd/2".to_vec()),
        // A name past a link: the walk follows the link.
        [b"fd" | b"stdin" | b"stdout" | b"stderr", _, ..] => return Err(Errno::ELOOP),
        _ => return Err(Errno::ENOENT),
    })
}

fn resolve_devpts(ctx: &ThreadContext, instance: u32, path: &[&[u8]]) -> SysResult<Node> {
    match path {
        [] => Ok(Node::Dir(Dir::DevptsRoot(instance))),
        [b"ptmx"] => Ok(Node::Device(DevNode::Ptmx)),
        [n] => {
            let i = number(n).ok_or(Errno::ENOENT)?;
            let index = u32::try_from(i).map_err(|_| Errno::ENOENT)?;
            devpts::instance(ctx, instance)?
                .terminal(index)
                .ok_or(Errno::ENOENT)?;
            Ok(Node::Device(DevNode::Pts { instance, index }))
        }
        _ => Err(Errno::ENOENT),
    }
}

/// A `chmod` (`Some` mode) or `chown` (`Some` IDs, -1 kept) of a devpts terminal's node: the
/// owner or `CAP_FOWNER` changes the mode; `CAP_CHOWN` the owner, and the owner its group to one of
/// its own (`EPERM`). `None` for a node that is no terminal.
pub fn change_terminal(
    ctx: &ThreadContext,
    tree: Tree,
    inner: &[u8],
    mode: Option<u32>,
    ids: Option<(u32, u32)>,
) -> Option<SysResult<()>> {
    let Ok(Node::Device(DevNode::Pts { instance, index })) = resolve(ctx, tree, inner) else {
        return None;
    };
    let t = match devpts::instance(ctx, instance).map(|d| d.terminal(index)) {
        Ok(Some(t)) => t,
        Ok(None) => return Some(Err(Errno::ENOENT)),
        Err(e) => return Some(Err(e)),
    };
    let creds = ctx.creds();
    let mut node = t.node.lock();
    let (uid, gid, old_mode) = *node;
    let owner = creds.fsuid == uid;
    if let Some(m) = mode {
        if !owner && !creds.has(crate::task::cred::CAP_FOWNER) {
            return Some(Err(Errno::EPERM));
        }
        *node = (uid, gid, m & 0o7777);
    }
    if let Some((new_uid, new_gid)) = ids {
        let new_uid = if new_uid == u32::MAX { uid } else { new_uid };
        let new_gid = if new_gid == u32::MAX { gid } else { new_gid };
        let chown = creds.has(crate::task::cred::CAP_CHOWN);
        let own_group = new_gid == creds.fsgid || creds.groups.contains(&new_gid);
        if (new_uid != uid && !chown) || (new_gid != gid && !chown && !(owner && own_group)) {
            return Some(Err(Errno::EPERM));
        }
        *node = (new_uid, new_gid, old_mode);
    }
    Some(Ok(()))
}

/// The devpts instance a node of `tree` at `inner` belongs to: a devpts tree's own, the first for
/// `/dev/pts` and below it, none elsewhere.
fn devpts_instance_of(tree: Tree, inner: &[u8]) -> Option<u32> {
    match tree {
        Tree::Devpts(n) => Some(n),
        Tree::Dev if names(inner).first() == Some(&&b"pts"[..]) => Some(0),
        _ => None,
    }
}

/// The path an open of a node records: its canonical path, with `self` and `thread-self` of
/// `/proc` named by the opener's IDs.
fn opened_path(ctx: &ThreadContext, tree: Tree, inner: &[u8]) -> Vec<u8> {
    let path = canonical(tree, inner);
    if tree != Tree::Proc {
        return path;
    }
    let pid = proc::local(ctx, ctx.process.id());
    let own = |p: &[u8], with: String| -> Option<Vec<u8>> {
        let rest = path.strip_prefix(p)?;
        if !(rest.is_empty() || rest.starts_with(b"/")) {
            return None;
        }
        let mut out = format!("/proc/{with}").into_bytes();
        out.extend_from_slice(rest);
        Some(out)
    };
    own(b"/proc/self", pid.to_string())
        .or_else(|| {
            let tid = proc::local(ctx, ctx.thread.id());
            own(b"/proc/thread-self", format!("{pid}/task/{tid}"))
        })
        .unwrap_or(path)
}

/// The place of a node of canonical `path` below the view mount `m` it was opened through: the
/// mount's place, then the node's path below the mount's root in the tree. Only a mount of
/// `/proc`, `/sys` or `/dev` (the files of devpts and mqueue keep their view path at open).
pub fn place_below(m: &crate::fs::view::Mount, path: &[u8]) -> Option<Vec<u8>> {
    let crate::fs::view::Source::Tree { tree, inner } = &m.source else {
        return None;
    };
    if !matches!(tree, Tree::Proc | Tree::Sys | Tree::Dev) {
        return None;
    }
    let below = |p: &[u8], prefix: &[u8]| -> Option<Vec<u8>> {
        let rest = p.strip_prefix(prefix)?;
        (rest.is_empty() || rest.starts_with(b"/")).then(|| rest.to_vec())
    };
    let rel = below(path, &canonical(*tree, b""))?;
    let inner: Vec<u8> = names(inner)
        .iter()
        .flat_map(|n| [&b"/"[..], n].concat())
        .collect();
    let rest = below(&rel, &inner)?;
    let mut out = m.path.to_vec();
    if out.as_slice() == b"/" && !rest.is_empty() {
        out.clear();
    }
    out.extend_from_slice(&rest);
    Some(out)
}

/// The name of a node a path-only open made, with no device opened: its stat.
#[derive(Debug)]
struct NodeName(Stat);

impl crate::fs::fd::FileObject for NodeName {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn stat(&self) -> SysResult<Stat> {
        Ok(self.0)
    }
}

/// The canonical path of a node in its tree, for its inode.
fn canonical(tree: Tree, inner: &[u8]) -> Vec<u8> {
    let mut p = match tree {
        Tree::Proc => b"/proc".to_vec(),
        Tree::Sys => b"/sys".to_vec(),
        Tree::Dev => b"/dev".to_vec(),
        _ => b"/dev/pts".to_vec(),
    };
    for n in names(inner) {
        p.push(b'/');
        p.extend_from_slice(n);
    }
    p
}

/// The owner of a directory: a process's directories show the process's effective IDs whatever
/// its dumpability; any other is root's.
fn dir_owner(d: &Dir) -> (u32, u32) {
    let p = match d {
        Dir::Pid(p, _) | Dir::Task(p) | Dir::Fd(p) | Dir::Fdinfo(p) | Dir::Ns(p) => p,
        Dir::Net(p, _) => p,
        _ => return (0, 0),
    };
    let c = p.credentials();
    (c.euid, c.egid)
}

/// The stat of a node.
pub fn stat_of(ctx: &ThreadContext, tree: Tree, inner: &[u8], node: &Node) -> SysResult<Stat> {
    let root = names(inner).is_empty();
    let ino = if root {
        1
    } else {
        inode(&canonical(tree, inner))
    };
    // `/dev/pts` shows the first devpts instance, with its device.
    let instance = devpts_instance_of(tree, inner);
    let devpts = instance.is_some();
    let dev = match instance {
        Some(n) => tree_dev(Tree::Devpts(n)),
        None => tree_dev(tree),
    };
    let base = Stat {
        dev,
        ino,
        nlink: 1,
        blksize: 4096,
        ..Stat::default()
    };
    Ok(match node {
        // An mqueue mount's root is sticky and open to all, as the kernel makes it.
        Node::Dir(Dir::Mqueue) => Stat {
            nlink: 2,
            mode: S_IFDIR | 0o1777,
            ..base
        },
        // A queue's file shows the queue's owner and mode; its size is the kernel's 80.
        Node::File(FileNode::Queue(name)) => {
            let q = crate::ipc::mq::tree_queue(ctx, name).ok_or(Errno::ENOENT)?;
            Stat {
                mode: S_IFREG | u32::from(q.mode),
                uid: q.uid,
                gid: q.gid,
                size: 80,
                ..base
            }
        }
        Node::Dir(d) => {
            let (uid, gid) = dir_owner(d);
            Stat {
                // A directory counts 2 links plus one for each directory in it: a process's
                // directory and its `task` count theirs.
                nlink: match d {
                    Dir::Task(_) | Dir::Pid(..) => {
                        2 + list(ctx, d).map_or(0, |v| v.iter().filter(|e| e.1 == DT_DIR).count())
                            as u64
                    }
                    _ => 2,
                },
                mode: S_IFDIR
                    | match d {
                        Dir::Ns(_) => 0o511,
                        _ if devpts => 0o755,
                        _ => 0o555,
                    },
                uid,
                gid,
                ..base
            }
        }
        Node::Magic(text) => Stat {
            mode: S_IFLNK | 0o777,
            size: text.len() as i64,
            ..base
        },
        Node::Ns(ns) => Stat {
            mode: S_IFLNK | 0o777,
            size: ns.link(&ctx.kernel).len() as i64,
            ..base
        },
        // `fd` links have size 0.
        Node::Fd { .. } => Stat {
            mode: S_IFLNK | 0o777,
            size: 0,
            ..base
        },
        Node::Link(text) => Stat {
            mode: S_IFLNK | 0o777,
            size: if names(inner).first() == Some(&&b"fd"[..])
                || inner.windows(4).any(|w| w == b"/fd/")
            {
                0
            } else {
                text.len() as i64
            },
            ..base
        },
        Node::File(f) => {
            let writable = match f {
                FileNode::Pid(_, _, n) => proc::PID_WRITABLE.contains(n),
                FileNode::Sysctl(p) => super::sysctl::writable(p),
                _ => false,
            };
            // A process's files show its owner while it is dumpable, else root.
            let (uid, gid) = match f {
                FileNode::Pid(p, _, _) | FileNode::Mem(p) if p.state.lock().dumpable => {
                    let c = p.credentials();
                    (c.euid, c.egid)
                }
                _ => (0, 0),
            };
            let mode = match f {
                FileNode::Mem(_) => 0o600,
                _ if writable => 0o644,
                _ => 0o444,
            };
            Stat {
                mode: S_IFREG | mode,
                uid,
                gid,
                size: if tree == Tree::Sys { 4096 } else { 0 },
                ..base
            }
        }
        Node::Device(d) => {
            let (rdev, mode, uid, gid, ino) = match d {
                DevNode::Plain(device) => {
                    let df = dev::DevFile::new(*device);
                    (make_dev(1, df.minor()), 0o666, 0, 0, ino)
                }
                DevNode::Tty => (make_dev(5, 0), 0o666, 0, 0, ino),
                DevNode::Ptmx => (
                    make_dev(5, 2),
                    if let Some(n) = instance {
                        devpts::instance(ctx, n)?.options.ptmxmode
                    } else {
                        0o666
                    },
                    0,
                    0,
                    if devpts { 2 } else { ino },
                ),
                DevNode::Pts { instance, index } => {
                    let t = devpts::instance(ctx, *instance)?
                        .terminal(*index)
                        .ok_or(Errno::ENOENT)?;
                    let (uid, gid, mode) = *t.node.lock();
                    (pty::pts_dev(*index), mode, uid, gid, u64::from(*index) + 3)
                }
            };
            Stat {
                mode: S_IFCHR | mode,
                rdev,
                uid,
                gid,
                ino,
                ..base
            }
        }
    })
}

/// The entries of a directory, `.` and `..` not counted: name and type.
pub fn list(ctx: &ThreadContext, dir: &Dir) -> SysResult<Vec<(Vec<u8>, u8)>> {
    // A directory of a process that has been reaped lists nothing: `ENOENT`.
    if let Dir::Pid(p, _) | Dir::Task(p) | Dir::Fd(p) | Dir::Fdinfo(p) | Dir::Net(p, _) = dir
        && p.state.lock().reaped
    {
        return Err(Errno::ENOENT);
    }
    let mut out: Vec<(Vec<u8>, u8)> = Vec::new();
    let mut add = |n: &str, t: u8| out.push((n.as_bytes().to_vec(), t));
    match dir {
        Dir::ProcRoot => {
            let mut pids: Vec<i32> = {
                let table = ctx.kernel.table.lock();
                table.processes().map(|p| p.id()).collect()
            };
            pids.retain(|&g| ctx.process.pidns().local_id(g).is_some());
            let mut locals: Vec<i32> = pids
                .iter()
                .filter_map(|&g| ctx.process.pidns().local_id(g))
                .collect();
            locals.sort_unstable();
            for l in locals {
                add(&l.to_string(), DT_DIR);
            }
            add("self", DT_LNK);
            add("thread-self", DT_LNK);
            for n in [
                "swaps",
                "diskstats",
                "partitions",
                "vmstat",
                "zoneinfo",
                "buddyinfo",
                "interrupts",
                "softirqs",
            ] {
                add(n, DT_REG);
            }
            if !pressure_files(ctx).is_empty() {
                add("pressure", DT_DIR);
            }
            for n in [
                "modules",
                "cgroups",
                "cpuinfo",
                "meminfo",
                "stat",
                "uptime",
                "loadavg",
                "filesystems",
                "devices",
                "version",
                "cmdline",
            ] {
                add(n, DT_REG);
            }
            add("mounts", DT_LNK);
            add("net", DT_LNK);
            add("sys", DT_DIR);
            add("fs", DT_DIR);
        }
        Dir::Pid(_, t) => {
            for n in PID_FILES {
                add(n, DT_REG);
            }
            for n in proc::PID_LINKS {
                add(n, DT_LNK);
            }
            for n in PID_DIRS {
                add(n, DT_DIR);
            }
            add("mem", DT_REG);
            if t.is_none() {
                add("task", DT_DIR);
            } else {
                add("children", DT_REG);
            }
        }
        Dir::Task(p) => {
            let mut ids: Vec<i32> = p
                .threads()
                .iter()
                .filter_map(|t| ctx.process.pidns().local_id(t.id()))
                .collect();
            ids.sort_unstable();
            for id in ids {
                add(&id.to_string(), DT_DIR);
            }
        }
        Dir::Fd(p) | Dir::Fdinfo(p) => {
            let kind = if matches!(dir, Dir::Fd(_)) {
                DT_LNK
            } else {
                DT_REG
            };
            if let Some(table) = proc::table_of(p) {
                // In number order, so a listing in several reads meets each number once.
                let mut numbers: Vec<i32> = table.numbers().into_iter().collect();
                numbers.sort_unstable();
                for n in numbers {
                    add(&n.to_string(), kind);
                }
            }
        }
        Dir::Ns(_) => {
            for n in NS_NAMES {
                add(n, DT_LNK);
            }
        }
        Dir::Net(p, t) => {
            for n in crate::net::procnet::names(&net_of(ctx, p, t.as_ref())) {
                add(n, DT_REG);
            }
        }
        Dir::Sysctl(path) => {
            for n in proc::sysctl_dir(path).unwrap_or(&[]) {
                let mut child = path.clone();
                if !child.is_empty() {
                    child.push(b'/');
                }
                child.extend_from_slice(n.as_bytes());
                let t = if proc::sysctl_dir(&child).is_some() {
                    DT_DIR
                } else {
                    DT_REG
                };
                add(n, t);
            }
        }
        Dir::Fixed(entries, _) => {
            for n in entries.iter() {
                let t = if THP.iter().any(|(x, _)| x == n) {
                    DT_REG
                } else {
                    DT_DIR
                };
                add(n, t);
            }
        }
        Dir::DevRoot => {
            for n in DEV_NAMES {
                let t = match n {
                    "pts" | "shm" => DT_DIR,
                    "fd" | "stdin" | "stdout" | "stderr" => DT_LNK,
                    _ => DT_CHR,
                };
                add(n, t);
            }
        }
        Dir::Pressure => {
            for n in pressure_files(ctx) {
                add(n.trim_start_matches("pressure/"), DT_REG);
            }
        }
        Dir::System => {
            for (name, tree) in [("cpu", SysTree::Cpu), ("node", SysTree::Node)] {
                if ctx.kernel.host().guest_sys(tree, b"").is_ok() {
                    add(name, DT_DIR);
                }
            }
        }
        Dir::GuestSys(tree, path) => {
            let got = match ctx.kernel.host().guest_sys(*tree, path) {
                Err(_) if *tree == SysTree::Cgroup && path.is_empty() => GuestSys::Dir(Vec::new()),
                got => got?,
            };
            if let GuestSys::Dir(entries) = got {
                for (name, dir) in entries {
                    let name = String::from_utf8_lossy(&name).into_owned();
                    if *tree == SysTree::Cgroup
                        && (dir || find(&CGROUP_FILES, name.as_bytes()).is_none())
                    {
                        continue;
                    }
                    add(&name, if dir { DT_DIR } else { DT_REG });
                }
            }
        }
        Dir::DevptsRoot(n) => {
            add("ptmx", DT_CHR);
            for i in devpts::instance(ctx, *n)?.indexes() {
                add(&i.to_string(), DT_CHR);
            }
        }
        Dir::Mqueue => {
            for name in crate::ipc::mq::tree_names(ctx) {
                out.push((name, DT_REG));
            }
        }
    }
    Ok(out)
}

/// Renders a file node.
pub fn render(ctx: &ThreadContext, node: &FileNode) -> SysResult<Vec<u8>> {
    let reaped = |p: &Process| p.state.lock().reaped;
    match node {
        // Its content is read through its own file.
        FileNode::Mem(_) => Ok(Vec::new()),
        FileNode::Queue(name) => crate::ipc::mq::tree_queue(ctx, name)
            .map(|q| q.status(|p| proc::local(ctx, p.id())))
            .ok_or(Errno::ENOENT),
        FileNode::Own(n) => proc::root_file(ctx, n),
        FileNode::Guest(n) => ctx.kernel.host().guest_proc(n.as_bytes()),
        FileNode::Pid(p, t, n) => {
            // The ID maps and `setgroups` read on after the process is gone.
            if reaped(p) && !matches!(*n, "uid_map" | "gid_map" | "setgroups") {
                return Err(Errno::ESRCH);
            }
            match *n {
                "status" => proc::status(ctx, p, t.as_ref()),
                "stat" => proc::stat(ctx, p, t.as_ref()),
                "limits" => Ok(proc::limits(p)),
                "io" => Ok(proc::io(ctx, p, t.as_ref())),
                "children" => {
                    let mut kids: Vec<i32> = p
                        .state
                        .lock()
                        .children
                        .iter()
                        .map(|c| proc::local(ctx, c.id()))
                        .collect();
                    kids.sort_unstable();
                    Ok(kids
                        .iter()
                        .map(|k| format!("{k} "))
                        .collect::<String>()
                        .into_bytes())
                }
                other => proc::small(ctx, p, t.as_ref(), other),
            }
        }
        FileNode::Net(p, t, n) => {
            if reaped(p) {
                return Err(Errno::ESRCH);
            }
            crate::net::procnet::render(&ctx.kernel, &net_of(ctx, p, t.as_ref()), n)
        }
        FileNode::Fdinfo(p, fd) => {
            let table = proc::table_of(p).ok_or(Errno::ESRCH)?;
            let file = table.get(*fd).ok_or(Errno::ENOENT)?;
            let cloexec = table.cloexec(*fd).unwrap_or(false);
            Ok(proc::fdinfo(&file, cloexec))
        }
        FileNode::Sysctl(path) => match path.as_slice() {
            b"fs/nr_open" | b"fs/mount-max" | b"vm/max_map_count" => {
                let v = ctx.kernel.pseudo.sysctl_value(path);
                Ok(format!("{v}\n").into_bytes())
            }
            _ => super::sysctl::render(ctx, path),
        },
        FileNode::Sys(n) => THP
            .iter()
            .find(|(x, _)| x == n)
            .map(|(_, v)| v.as_bytes().to_vec())
            .ok_or(Errno::ENOENT),
        FileNode::GuestSys(tree, path) => match ctx.kernel.host().guest_sys(*tree, path)? {
            GuestSys::File(bytes) => Ok(bytes),
            GuestSys::Dir(_) => Err(Errno::EISDIR),
        },
    }
}

/// How `SEEK_END` answers for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SeekEnd {
    /// From 0: a `/proc/sys` file and a process's `environ`, `cmdline` and `auxv`.
    Zero,
    /// From 4,096: a file of `/sys`.
    Page,
    /// `EINVAL`: every other `/proc` file (the kernel's seq files).
    Invalid,
}

/// An open file of a tree: its node, its content and its position.
#[derive(Debug)]
pub struct PseudoFile {
    node: FileNode,
    sentry_kind: SentryKind,
    content: Lock<Vec<u8>>,
    pos: Lock<u64>,
    seek_end: SeekEnd,
    splice: bool,
    /// The opener's credentials: a write of an ID map needs the opener's rights too.
    opener: Option<Arc<crate::task::Credentials>>,
    /// The node's stat at the open, which `fstat` answers.
    stat: Option<Stat>,
    /// The node's mirror, opened beside it while a mirror watch sees the node.
    mirror: Option<crate::platform::HostFd>,
    /// The change watch of a sysctl or of `mounts` and `mountinfo`, with the events the file
    /// answers when nothing changed.
    watch: Option<(Arc<crate::change::ChangeWatch>, i16)>,
}

/// Repeats a read (`IN_ACCESS`) or a write (`IN_MODIFY`) of a mirrored node on its mirror.
fn touch_mirror(ctx: &ThreadContext, mirror: Option<&crate::platform::HostFd>, write: bool) {
    let Some(m) = mirror else {
        return;
    };
    let host = ctx.kernel.host();
    if write {
        let _ = host.io_write(m.raw(), b"\n", Some(0));
    } else {
        let _ = host.io_read(m.raw(), &mut [0u8; 1], Some(0));
    }
}

/// The mirror of the node at `path`, opened with the node while a mirror watch sees it.
fn open_mirror(ctx: &ThreadContext, path: &[u8], flags: u32) -> Option<crate::platform::HostFd> {
    if !ctx.kernel.io.mirrors.mirrored(path) {
        return None;
    }
    let host = Arc::clone(ctx.kernel.host());
    let fd = host.mirror_open(path, flags).ok()?;
    Some(crate::platform::HostFd::new(fd, host))
}

impl PseudoFile {
    fn new(node: FileNode, content: Vec<u8>) -> PseudoFile {
        let (sentry_kind, seek_end, splice) = match &node {
            FileNode::Mem(_) => (SentryKind::ProcMem, SeekEnd::Invalid, false),
            FileNode::Sysctl(_) => (SentryKind::Proc { sysctl: true }, SeekEnd::Zero, true),
            FileNode::Sys(_) | FileNode::GuestSys(..) => (SentryKind::Sys, SeekEnd::Page, true),
            FileNode::Pid(_, _, n) if matches!(*n, "environ" | "cmdline" | "auxv") => {
                (SentryKind::Proc { sysctl: false }, SeekEnd::Zero, false)
            }
            FileNode::Pid(_, _, n) => (
                SentryKind::Proc { sysctl: false },
                SeekEnd::Invalid,
                matches!(*n, "mounts" | "mountinfo"),
            ),
            FileNode::Own(n) | FileNode::Guest(n) => (
                SentryKind::Proc { sysctl: false },
                SeekEnd::Invalid,
                proc::ROOT_SPLICE.contains(n),
            ),
            FileNode::Fdinfo(..) | FileNode::Net(..) | FileNode::Queue(_) => {
                (SentryKind::Proc { sysctl: false }, SeekEnd::Invalid, false)
            }
        };
        PseudoFile {
            node,
            sentry_kind,
            content: Lock::with_class(content, "pseudo::trees content"),
            pos: Lock::with_class(0, "pseudo::trees position"),
            seek_end,
            splice,
            opener: None,
            stat: None,
            mirror: None,
            watch: None,
        }
    }

    /// Renders again: a refresh that answers `EACCES` keeps the old content; `ENOENT` becomes
    /// `ESRCH`.
    fn refresh(&self, ctx: &ThreadContext) -> SysResult<()> {
        match render(ctx, &self.node) {
            Ok(c) => {
                *self.content.lock() = c;
                Ok(())
            }
            Err(e) if e == Errno::EACCES => Ok(()),
            Err(e) if e == Errno::ENOENT => Err(Errno::ESRCH),
            Err(e) => Err(e),
        }
    }
}

impl PseudoFile {
    /// A write of the node itself.
    fn write_node(
        &self,
        ctx: &mut ThreadContext,
        _file: &OpenFile,
        data: &[u8],
        offset: Option<u64>,
    ) -> SysResult<usize> {
        match &self.node {
            FileNode::Pid(p, t, n) if matches!(*n, "uid_map" | "gid_map" | "setgroups") => {
                if p.state.lock().reaped {
                    return Err(Errno::ESRCH);
                }
                let opener = self.opener.clone().unwrap_or_else(|| ctx.creds().to_arc());
                let at = offset.unwrap_or_else(|| *self.pos.lock());
                let n = crate::proc::userns::write_file(ctx, &opener, p, t.as_ref(), n, data, at)?;
                if offset.is_none() {
                    *self.pos.lock() = at + n as u64;
                }
                Ok(n)
            }
            FileNode::Pid(p, _, n) => {
                if p.state.lock().reaped {
                    return Err(Errno::ESRCH);
                }
                proc::write_pid_file(ctx, p, n, data)
            }
            FileNode::Sysctl(path) => ctx.kernel.pseudo.write_sysctl(ctx, path, data),
            _ => Err(Errno::EIO),
        }
    }
}

/// The most bytes one read of a pseudo file gives.
const MAX_READ: usize = 1 << 20;

impl SentryFile for PseudoFile {
    fn kind(&self) -> SentryKind {
        self.sentry_kind
    }

    fn stat(&self) -> SysResult<Stat> {
        Ok(self.stat.unwrap_or(Stat {
            mode: S_IFREG | 0o444,
            nlink: 1,
            blksize: 4096,
            ..Stat::default()
        }))
    }

    fn read(
        &self,
        ctx: &mut ThreadContext,
        _file: &OpenFile,
        sink: &mut dyn Sink,
        count: usize,
        offset: Option<u64>,
    ) -> SysResult<usize> {
        let mut pos = self.pos.lock();
        let at = offset.unwrap_or(*pos);
        if at == 0 {
            self.refresh(ctx)?;
        }
        let content = self.content.lock();
        let start = (at as usize).min(content.len());
        let end = start + count.min(MAX_READ).min(content.len() - start);
        let n = sink.take(&content[start..end])?;
        if offset.is_none() {
            *pos = at + n as u64;
        }
        drop(content);
        touch_mirror(ctx, self.mirror.as_ref(), false);
        Ok(n)
    }

    fn write(
        &self,
        ctx: &mut ThreadContext,
        file: &OpenFile,
        data: &[u8],
        offset: Option<u64>,
    ) -> SysResult<usize> {
        let n = self.write_node(ctx, file, data, offset)?;
        touch_mirror(ctx, self.mirror.as_ref(), true);
        Ok(n)
    }

    fn unread(&self, n: u64) {
        let mut pos = self.pos.lock();
        *pos = pos.saturating_sub(n);
    }
    fn ioctl(
        &self,
        ctx: &mut ThreadContext,
        _file: &FileRef,
        request: u32,
        arg: u64,
    ) -> SysResult<u64> {
        if request != crate::io::ioctl::FIONREAD {
            return Err(Errno::ENOTTY);
        }
        // The size is the node's, as the kernel reads the inode's size: 0 for `/proc`, a page
        // for a `/sys` attribute.
        let size = match &self.stat {
            Some(st) => st.size.max(0) as u64,
            None => match self.seek_end {
                SeekEnd::Page => 4096,
                SeekEnd::Zero | SeekEnd::Invalid => 0,
            },
        };
        let pos = *self.pos.lock();
        crate::io::ioctl::fionread_of(ctx, arg, size, pos)
    }

    fn seek(&self, offset: i64, whence: u32) -> SysResult<u64> {
        let mut pos = self.pos.lock();
        let base: i64 = match whence {
            SEEK_SET => 0,
            SEEK_CUR => *pos as i64,
            SEEK_END => match self.seek_end {
                SeekEnd::Zero => 0,
                SeekEnd::Page => 4096,
                SeekEnd::Invalid => return Err(Errno::EINVAL),
            },
            _ => return Err(Errno::EINVAL),
        };
        let new = base.checked_add(offset).ok_or(Errno::EINVAL)?;
        if new < 0 {
            return Err(Errno::EINVAL);
        }
        *pos = new as u64;
        Ok(new as u64)
    }

    fn gives_splice(&self) -> bool {
        self.splice
    }

    fn poll_source(&self) -> crate::io::file::PollSource {
        match self.watch.as_ref().and_then(|(w, _)| w.eventfd()) {
            Some(fd) => crate::io::file::PollSource::Fd(fd),
            None => crate::io::file::PollSource::Always(crate::io::file::DEFAULT_POLLMASK),
        }
    }

    /// A change not taken answers its events once; else the file's own.
    fn ready(&self, _events: i16) -> Option<i16> {
        let (w, base) = self.watch.as_ref()?;
        Some(if w.take() {
            crate::change::CHANGED | *base
        } else {
            *base
        })
    }

    fn change_watch(&self) -> Option<&Arc<crate::change::ChangeWatch>> {
        self.watch.as_ref().map(|(w, _)| w)
    }

    fn takes_splice(&self) -> bool {
        matches!(
            self.sentry_kind,
            SentryKind::Sys | SentryKind::Proc { sysctl: true }
        )
    }

    fn fsync(&self) -> SysResult<()> {
        if self.sentry_kind == SentryKind::Sys {
            Ok(())
        } else {
            Err(Errno::EINVAL)
        }
    }
}

/// An open directory of a tree.
#[derive(Debug)]
pub struct PseudoDir {
    dir: Dir,
    tree: Tree,
    pos: Lock<u64>,
    /// The directory's stat at the open, which `fstat` answers.
    stat: Stat,
    /// The directory's mirror, opened beside it while a mirror watch sees it.
    mirror: Option<crate::platform::HostFd>,
}

impl PseudoDir {
    /// The entries, `.` and `..` not counted; a listing repeats on the mirror.
    pub fn entries(&self, ctx: &ThreadContext) -> SysResult<Vec<(Vec<u8>, u8)>> {
        if let Some(m) = &self.mirror {
            let host = ctx.kernel.host();
            let _ = host.io_lseek(m.raw(), 0, SEEK_SET);
            let _ = host.getdents64(m.raw(), &mut [0u8; 512]);
        }
        list(ctx, &self.dir)
    }
}

impl SentryFile for PseudoDir {
    fn kind(&self) -> SentryKind {
        SentryKind::PseudoDir
    }

    fn stat(&self) -> SysResult<Stat> {
        Ok(self.stat)
    }

    fn read(
        &self,
        _ctx: &mut ThreadContext,
        _file: &OpenFile,
        _sink: &mut dyn Sink,
        _count: usize,
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        Err(Errno::EISDIR)
    }

    fn seek(&self, offset: i64, whence: u32) -> SysResult<u64> {
        let mut pos = self.pos.lock();
        let base: i64 = match whence {
            SEEK_SET => 0,
            SEEK_CUR => *pos as i64,
            SEEK_END if self.tree == Tree::Dev => return Err(Errno::EINVAL),
            SEEK_END => 0,
            _ => return Err(Errno::EINVAL),
        };
        let new = base.checked_add(offset).ok_or(Errno::EINVAL)?;
        if new < 0 {
            return Err(Errno::EINVAL);
        }
        *pos = new as u64;
        Ok(new as u64)
    }

    fn fsync(&self) -> SysResult<()> {
        if matches!(self.tree, Tree::Dev | Tree::Devpts(_)) {
            Ok(())
        } else {
            Err(Errno::EINVAL)
        }
    }

    fn list(&self, ctx: &ThreadContext) -> Option<SysResult<Vec<crate::io::file::Entry>>> {
        Some(self.entries(ctx))
    }

    fn gone(&self) -> bool {
        match &self.dir {
            Dir::Pid(p, _) | Dir::Task(p) | Dir::Fd(p) | Dir::Fdinfo(p) | Dir::Net(p, _) => {
                p.state.lock().reaped
            }
            _ => false,
        }
    }
}

/// The change watch of a file that has a change source: the host and domain names, every other
/// sysctl (which nothing notifies, so always ready), and `mounts` and `mountinfo` (the view of the
/// process's first thread, whose readable events are `POLLIN | POLLRDNORM`).
fn change_watch(
    ctx: &ThreadContext,
    f: &FileNode,
) -> Option<(Arc<crate::change::ChangeWatch>, i16)> {
    let host = ctx.kernel.host();
    let pseudo = &ctx.kernel.pseudo;
    match f {
        FileNode::Sysctl(p) => {
            let source = match p.as_slice() {
                b"kernel/hostname" => &pseudo.host_name,
                b"kernel/domainname" => &pseudo.domain_name,
                _ => &pseudo.sysctls,
            };
            Some((source.watch(host), crate::io::file::DEFAULT_POLLMASK))
        }
        FileNode::Pid(p, t, n) if matches!(*n, "mounts" | "mountinfo") => {
            let thread = t.clone().or_else(|| p.threads().into_iter().next())?;
            let view = thread.fs.context.get().state().view.clone();
            Some((
                view.changes().watch(host),
                crate::platform::POLLIN | crate::io::file::POLLRDNORM,
            ))
        }
        _ => None,
    }
}

/// Opens the node at `inner` of `tree`.
pub fn open(ctx: &mut ThreadContext, tree: Tree, inner: &[u8], flags: u32) -> SysResult<FileRef> {
    let node = resolve(ctx, tree, inner)?;
    let status = crate::fs::fd::open_status(flags);
    let path: Arc<[u8]> = Arc::from(opened_path(ctx, tree, inner).as_slice());
    match node {
        Node::Link(_) | Node::Magic(_) | Node::Fd { by_path: true, .. } => Err(Errno::ELOOP),
        // An object no path opens: a regular file or a memfd opens again through its descriptor;
        // a socket opens only as a path; anything else is the same open file.
        Node::Fd { file, .. } => {
            if file.kind == FileKind::Socket && flags & crate::io::file::O_PATH == 0 {
                return Err(Errno::ENXIO);
            }
            if matches!(file.kind, FileKind::Regular | FileKind::MemFd)
                && let Some(real) = file.raw()
            {
                return super::fdopen::reopen(ctx, &file, real, flags);
            }
            if flags & O_DIRECTORY != 0
                && !matches!(file.kind, FileKind::Directory | FileKind::PseudoDir)
            {
                return Err(Errno::ENOTDIR);
            }
            Ok(file)
        }
        Node::Ns(ns) => Ok(crate::proc::ns::ns_file(&ctx.kernel, ns, status)),
        Node::Dir(dir) => {
            // No directory opens to be written, truncated or made.
            if flags & O_ACCMODE != O_RDONLY || flags & (O_TRUNC | O_CREAT) != 0 {
                return Err(Errno::EISDIR);
            }
            let stat = stat_of(ctx, tree, inner, &Node::Dir(dir.clone()))?;
            let d = Arc::new(PseudoDir {
                dir,
                tree,
                pos: Lock::with_class(0, "pseudo::trees position"),
                stat,
                mirror: open_mirror(ctx, &path, O_DIRECTORY),
            });
            Ok(sentry_file(FileKind::PseudoDir, status, d, Some(path)))
        }
        Node::File(FileNode::Queue(name)) => {
            if flags & O_DIRECTORY != 0 {
                return Err(Errno::ENOTDIR);
            }
            crate::ipc::mq::open_in_tree(ctx, &name, flags, path)
        }
        Node::File(FileNode::Mem(p)) => {
            if flags & O_DIRECTORY != 0 {
                return Err(Errno::ENOTDIR);
            }
            let stat = stat_of(ctx, tree, inner, &Node::File(FileNode::Mem(Arc::clone(&p)))).ok();
            let mem = Arc::new(super::mem::ProcMem::open(&p).with_stat(stat));
            Ok(sentry_file(FileKind::Pseudo, status, mem, Some(path)))
        }
        Node::File(f) => {
            if flags & O_DIRECTORY != 0 {
                return Err(Errno::ENOTDIR);
            }
            let content = match render(ctx, &f) {
                Ok(c) => c,
                Err(e) if e == Errno::ENOENT => return Err(Errno::ENOENT),
                Err(e) => return Err(e),
            };
            if flags & O_ACCMODE != O_RDONLY {
                if let FileNode::Sysctl(p) = &f
                    && super::sysctl::writable(p)
                    && !super::sysctl::may_write(ctx, p)
                {
                    return Err(Errno::EACCES);
                }
                let st = stat_of(ctx, tree, inner, &Node::File(f.clone()))?;
                let creds = ctx.creds();
                let dac = creds.has(crate::task::cred::CAP_DAC_OVERRIDE);
                if st.mode & 0o200 == 0 {
                    // A `/proc` file with no write mode opens with `CAP_DAC_OVERRIDE` alone, and
                    // its writes answer `EIO`; no capability overrides a `/proc/sys` mode.
                    if tree != Tree::Proc || matches!(f, FileNode::Sysctl(_)) || !dac {
                        return Err(Errno::EACCES);
                    }
                } else if let FileNode::Pid(p, t, n) = &f {
                    // A writable file of a process's directory opens for the owner of the
                    // directory's files; a thread's `comm` for each thread of its own process.
                    let own_comm = *n == "comm" && t.is_some() && Arc::ptr_eq(p, &ctx.process);
                    if st.uid != creds.fsuid && !dac && !own_comm {
                        return Err(Errno::EACCES);
                    }
                }
            }
            let stat = stat_of(ctx, tree, inner, &Node::File(f.clone())).ok();
            let watch = change_watch(ctx, &f);
            let mut file = PseudoFile::new(f, content);
            file.watch = watch;
            file.opener = Some(ctx.creds().to_arc());
            file.stat = stat;
            file.mirror = open_mirror(ctx, &path, flags & O_ACCMODE);
            let file = Arc::new(file);
            Ok(sentry_file(FileKind::Pseudo, status, file, Some(path)))
        }
        Node::Device(d) => {
            if flags & O_DIRECTORY != 0 {
                return Err(Errno::ENOTDIR);
            }
            // A path open of a terminal's node opens no terminal: it names the node.
            if flags & crate::io::file::O_PATH != 0 && !matches!(d, DevNode::Plain(_)) {
                let stat = stat_of(ctx, tree, inner, &Node::Device(d))?;
                return Ok(OpenFile::new(crate::fs::fd::OpenFileInit {
                    kind: FileKind::PathOnly,
                    status,
                    real: None,
                    path: Some(path),
                    mount: 0,
                    id: crate::fs::types::FileId {
                        kind: stat.mode & crate::fs::types::S_IFMT,
                        dev: stat.dev,
                        ino: stat.ino,
                    },
                    object: Some(Arc::new(NodeName(stat))),
                }));
            }
            match d {
                DevNode::Plain(device) => Ok(dev::open(device, flags)),
                DevNode::Tty => {
                    let first = Arc::clone(&ctx.kernel.pseudo.devpts);
                    pty::open_tty(ctx, &first, flags)
                }
                DevNode::Ptmx => {
                    let n = match devpts_instance_of(tree, inner) {
                        Some(n) => n,
                        // `/dev/ptmx`: the instance at the `pts` beside it.
                        None => {
                            devpts::dev_mount_path(ctx).map_or(0, |dev| devpts::beside(ctx, &dev))
                        }
                    };
                    let devpts = devpts::instance(ctx, n)?;
                    pty::open_master(ctx, &devpts, flags)
                }
                DevNode::Pts { instance, index } => {
                    let devpts = devpts::instance(ctx, instance)?;
                    let t = devpts.terminal(index).ok_or(Errno::ENOENT)?;
                    let (uid, gid, mode) = *t.node.lock();
                    let creds = ctx.creds();
                    let want = match flags & O_ACCMODE {
                        0 => 0o4,
                        1 => 0o2,
                        _ => 0o6,
                    };
                    let bits = if creds.fsuid == uid {
                        mode >> 6
                    } else if creds.fsgid == gid || creds.groups.contains(&gid) {
                        mode >> 3
                    } else {
                        mode
                    } & 0o7;
                    let admin = creds.has(crate::task::cred::CAP_DAC_OVERRIDE);
                    if bits & want != want && !admin {
                        return Err(Errno::EACCES);
                    }
                    pty::open_slave(ctx, &devpts, &t, flags)
                }
            }
        }
    }
}

/// The pseudo files' trees, as the view reaches them.
#[derive(Debug, Default)]
pub struct PseudoTrees;

impl Trees for PseudoTrees {
    fn lookup(&self, ctx: &ThreadContext, tree: Tree, inner: &[u8]) -> SysResult<ViewNode> {
        let node = resolve(ctx, tree, inner)?;
        match node {
            Node::Link(text) => Ok(ViewNode::Link(text)),
            Node::Magic(path) => Ok(ViewNode::Magic(Some(path))),
            Node::Ns(ns) => Ok(ViewNode::Magic(Some(ns.link(&ctx.kernel)))),
            Node::Fd {
                text,
                by_path: true,
                ..
            } => Ok(ViewNode::Magic(Some(text))),
            Node::Fd { text, file, .. } => {
                let host = ctx.kernel.host();
                let stat = file
                    .raw()
                    .and_then(|real| crate::fs::HostFs::fstat(&**host, real).ok())
                    .or_else(|| file.object.as_ref().and_then(|o| o.stat().ok()))
                    .unwrap_or(Stat {
                        mode: 0o600,
                        nlink: 1,
                        blksize: 4096,
                        ..Stat::default()
                    });
                let in_tree = matches!(file.kind, FileKind::Pseudo | FileKind::PseudoDir);
                Ok(ViewNode::Object {
                    text,
                    stat,
                    in_tree,
                })
            }
            other => Ok(ViewNode::Plain(stat_of(ctx, tree, inner, &other)?)),
        }
    }

    fn open(
        &self,
        ctx: &mut ThreadContext,
        tree: Tree,
        inner: &[u8],
        flags: u32,
        _mode: u32,
    ) -> SysResult<Arc<OpenFile>> {
        open(ctx, tree, inner, flags)
    }
}

#[cfg(test)]
#[path = "trees.test.rs"]
mod tests;

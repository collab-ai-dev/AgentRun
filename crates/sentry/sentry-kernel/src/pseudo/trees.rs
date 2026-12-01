//! The nodes of the sentry trees (`/proc`, `/sys`, `/dev` and devpts) and their open files: the
//! files subsystem's view reaches them through [`fs::trees::Trees`](crate::fs::trees::Trees).
//!
//! A node is resolved from its path inside its tree at each lookup. A file renders at its open
//! and again at each read from offset 0; a file of a process's directory holds its process, so
//! once the process ended and was reaped a render answers `ESRCH`.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::trees::{Node as ViewNode, Tree, Trees};
use crate::fs::types::{O_DIRECTORY, S_IFCHR, S_IFDIR, S_IFLNK, S_IFREG, Stat, make_dev};
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    Device, FileRef, O_ACCMODE, O_RDONLY, SentryFile, SentryKind, Sink, sentry_file,
};
use crate::io::rw::{SEEK_CUR, SEEK_END, SEEK_SET};
use crate::lock::Lock;
use crate::platform::{Errno, SysResult};
use crate::pseudo::proc::{self, GUEST_FILES, NS_NAMES, OWN_FILES, PID_DIRS, PID_FILES};
use crate::pseudo::{dev, inode, pty};
use crate::task::{Process, Thread};

/// The anonymous devices of the trees.
pub const PROC_MINOR: u32 = 0xFFF00;
pub const SYS_MINOR: u32 = 0xFFF01;
pub const DEV_MINOR: u32 = 0xFFF03;
pub const DEVPTS_MINOR: u32 = 0xFFF10;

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
    Ns,
    /// A directory of `/proc/sys`, by its path below it.
    Sysctl(Vec<u8>),
    /// A directory of fixed entries.
    Fixed(&'static [&'static str], &'static [u8]),
    DevRoot,
    DevptsRoot,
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
    Sysctl(Vec<u8>),
    /// A file of `/sys` of fixed text.
    Sys(&'static str),
}

/// A device node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevNode {
    Plain(Device),
    Tty,
    Ptmx,
    Pts(u32),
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
}

/// The tree's anonymous device.
fn tree_dev(tree: Tree) -> u64 {
    make_dev(
        0,
        match tree {
            Tree::Proc => PROC_MINOR,
            Tree::Sys => SYS_MINOR,
            Tree::Devpts => DEVPTS_MINOR,
            _ => DEV_MINOR,
        },
    )
}

fn names(inner: &[u8]) -> Vec<&[u8]> {
    inner
        .split(|&b| b == b'/')
        .filter(|n| !n.is_empty() && *n != b".")
        .collect()
}

/// A decimal name with no leading zero.
fn number(name: &[u8]) -> Option<i32> {
    if name.is_empty() || (name.len() > 1 && name[0] == b'0') {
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
        Tree::Sys => resolve_sys(&path),
        Tree::Dev => resolve_dev(&path),
        Tree::Devpts => resolve_devpts(ctx, &path),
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
        b"mounts" if rest.is_empty() => return Ok(Node::Link(b"self/mounts".to_vec())),
        b"net" if rest.is_empty() => return Ok(Node::Link(b"self/net".to_vec())),
        b"fs" if rest.is_empty() => return Ok(Node::Dir(Dir::Fixed(&[], b"/fs"))),
        b"sys" => return resolve_sysctl(rest),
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
    resolve_task(ctx, p, t, &path[1..])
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
    match name {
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
                Ok(Node::Link(proc::fd_link(ctx, &file, fd)))
            }
            _ => Err(Errno::ENOTDIR),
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
        b"ns" => match rest {
            [] => Ok(Node::Dir(Dir::Ns)),
            [n] => {
                let name = find(&NS_NAMES, n).ok_or(Errno::ENOENT)?;
                crate::proc::ns::namespace_of(&ctx.kernel, &p, t.as_ref(), name)
                    .map(Node::Ns)
                    .ok_or(Errno::ENOENT)
            }
            _ => Err(Errno::ENOTDIR),
        },
        b"cwd" if rest.is_empty() => {
            let thread = t.clone().or_else(|| p.threads().into_iter().next());
            let cwd = thread.map_or(b"/".to_vec(), |t| t.fs.context.get().cwd());
            Ok(Node::Link(cwd))
        }
        b"root" if rest.is_empty() => Ok(Node::Link(b"/".to_vec())),
        b"exe" if rest.is_empty() => {
            let exe = p.state.lock().exec.exe.clone();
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

fn resolve_sysctl(rest: &[&[u8]]) -> SysResult<Node> {
    let path = rest.join(&b'/');
    if proc::sysctl_dir(&path).is_some() {
        return Ok(Node::Dir(Dir::Sysctl(path)));
    }
    let writable = matches!(
        path.as_slice(),
        b"kernel/hostname"
            | b"kernel/domainname"
            | b"fs/nr_open"
            | b"fs/mount-max"
            | b"vm/max_map_count"
    );
    if proc::sysctl(&path).is_some() || writable {
        return Ok(Node::File(FileNode::Sysctl(path)));
    }
    Err(Errno::ENOENT)
}

fn resolve_sys(path: &[&[u8]]) -> SysResult<Node> {
    static ROOT: [&str; 3] = ["devices", "fs", "kernel"];
    static DEVICES: [&str; 1] = ["system"];
    static KERNEL: [&str; 1] = ["mm"];
    static MM: [&str; 1] = ["transparent_hugepage"];
    static THP_NAMES: [&str; 3] = ["enabled", "hpage_pmd_size", "shmem_enabled"];
    static FS: [&str; 1] = ["cgroup"];
    Ok(Node::Dir(match path {
        [] => Dir::Fixed(&ROOT, b"/"),
        [b"devices"] => Dir::Fixed(&DEVICES, b"/devices"),
        [b"devices", b"system"] => Dir::Fixed(&[], b"/devices/system"),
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
        [b"fs", b"cgroup"] => Dir::Fixed(&[], b"/fs/cgroup"),
        [b"hypervisor"] => Dir::Fixed(&[], b"/hypervisor"),
        _ => return Err(Errno::ENOENT),
    }))
}

/// The entries of `/dev`.
pub const DEV_NAMES: [&str; 13] = [
    "null", "zero", "full", "random", "urandom", "tty", "ptmx", "pts", "shm", "fd", "stdin",
    "stdout", "stderr",
];

fn resolve_dev(path: &[&[u8]]) -> SysResult<Node> {
    Ok(match path {
        [] => Node::Dir(Dir::DevRoot),
        [b"null"] => Node::Device(DevNode::Plain(Device::Null)),
        [b"zero"] => Node::Device(DevNode::Plain(Device::Zero)),
        [b"full"] => Node::Device(DevNode::Plain(Device::Full)),
        [b"random"] => Node::Device(DevNode::Plain(Device::Random)),
        [b"urandom"] => Node::Device(DevNode::Plain(Device::Urandom)),
        [b"tty"] => Node::Device(DevNode::Tty),
        [b"ptmx"] => Node::Device(DevNode::Ptmx),
        [b"pts"] => Node::Dir(Dir::Fixed(&[], b"/pts")),
        [b"shm"] => Node::Dir(Dir::Fixed(&[], b"/shm")),
        [b"fd"] => Node::Link(b"/proc/self/fd".to_vec()),
        [b"stdin"] => Node::Link(b"/proc/self/fd/0".to_vec()),
        [b"stdout"] => Node::Link(b"/proc/self/fd/1".to_vec()),
        [b"stderr"] => Node::Link(b"/proc/self/fd/2".to_vec()),
        _ => return Err(Errno::ENOENT),
    })
}

fn resolve_devpts(ctx: &ThreadContext, path: &[&[u8]]) -> SysResult<Node> {
    match path {
        [] => Ok(Node::Dir(Dir::DevptsRoot)),
        [b"ptmx"] => Ok(Node::Device(DevNode::Ptmx)),
        [n] => {
            let i = number(n).ok_or(Errno::ENOENT)?;
            let i = u32::try_from(i).map_err(|_| Errno::ENOENT)?;
            ctx.kernel.pseudo.devpts.terminal(i).ok_or(Errno::ENOENT)?;
            Ok(Node::Device(DevNode::Pts(i)))
        }
        _ => Err(Errno::ENOENT),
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

/// The stat of a node.
pub fn stat_of(ctx: &ThreadContext, tree: Tree, inner: &[u8], node: &Node) -> SysResult<Stat> {
    let root = names(inner).is_empty();
    let ino = if root {
        1
    } else {
        inode(&canonical(tree, inner))
    };
    let dev = tree_dev(tree);
    let base = Stat {
        dev,
        ino,
        nlink: 1,
        blksize: 4096,
        ..Stat::default()
    };
    Ok(match node {
        Node::Dir(_) => Stat {
            nlink: 2,
            mode: S_IFDIR | if tree == Tree::Devpts { 0o755 } else { 0o555 },
            ..base
        },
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
                FileNode::Sysctl(p) => matches!(
                    p.as_slice(),
                    b"kernel/hostname"
                        | b"kernel/domainname"
                        | b"fs/nr_open"
                        | b"fs/mount-max"
                        | b"vm/max_map_count"
                ),
                _ => false,
            };
            let (uid, gid) = match f {
                FileNode::Pid(p, _, _) => {
                    let c = p.credentials();
                    (c.euid, c.egid)
                }
                _ => (0, 0),
            };
            Stat {
                mode: S_IFREG | if writable { 0o644 } else { 0o444 },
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
                    if tree == Tree::Devpts {
                        ctx.kernel.pseudo.devpts.options.ptmxmode
                    } else {
                        0o666
                    },
                    0,
                    0,
                    if tree == Tree::Devpts { 2 } else { ino },
                ),
                DevNode::Pts(n) => {
                    let t = ctx.kernel.pseudo.devpts.terminal(*n).ok_or(Errno::ENOENT)?;
                    let (uid, gid, mode) = *t.node.lock();
                    (pty::pts_dev(*n), mode, uid, gid, u64::from(*n) + 3)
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
        Dir::Pid(p, t) => {
            for n in PID_FILES {
                add(n, DT_REG);
            }
            for n in proc::PID_LINKS {
                add(n, DT_LNK);
            }
            for n in PID_DIRS {
                add(n, DT_DIR);
            }
            if t.is_none() {
                add("task", DT_DIR);
            } else {
                add("children", DT_REG);
            }
            let _ = p;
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
                for n in table.numbers() {
                    add(&n.to_string(), kind);
                }
            }
        }
        Dir::Ns => {
            for n in NS_NAMES {
                add(n, DT_LNK);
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
        Dir::DevptsRoot => {
            add("ptmx", DT_CHR);
            for i in ctx.kernel.pseudo.devpts.indexes() {
                add(&i.to_string(), DT_CHR);
            }
        }
    }
    Ok(out)
}

/// Renders a file node.
pub fn render(ctx: &ThreadContext, node: &FileNode) -> SysResult<Vec<u8>> {
    let reaped = |p: &Process| p.state.lock().reaped;
    match node {
        FileNode::Own(n) => proc::root_file(ctx, n),
        FileNode::Guest(n) => ctx.kernel.host().guest_proc(n.as_bytes()),
        FileNode::Pid(p, t, n) => {
            if reaped(p) {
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
        FileNode::Fdinfo(p, fd) => {
            let table = proc::table_of(p).ok_or(Errno::ESRCH)?;
            let file = table.get(*fd).ok_or(Errno::ENOENT)?;
            let cloexec = table.cloexec(*fd).unwrap_or(false);
            Ok(proc::fdinfo(&file, cloexec))
        }
        FileNode::Sysctl(path) => match path.as_slice() {
            b"kernel/hostname" | b"kernel/domainname" => {
                let names = ctx.kernel.pseudo.names.lock();
                let mut v = if path.as_slice() == b"kernel/hostname" {
                    names.0.clone()
                } else {
                    names.1.clone()
                };
                v.push(b'\n');
                Ok(v)
            }
            b"fs/nr_open" | b"fs/mount-max" | b"vm/max_map_count" => {
                let v = ctx.kernel.pseudo.sysctl_value(path);
                Ok(format!("{v}\n").into_bytes())
            }
            _ => proc::sysctl(path).ok_or(Errno::ENOENT),
        },
        FileNode::Sys(n) => THP
            .iter()
            .find(|(x, _)| x == n)
            .map(|(_, v)| v.as_bytes().to_vec())
            .ok_or(Errno::ENOENT),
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
}

impl PseudoFile {
    fn new(node: FileNode, content: Vec<u8>) -> PseudoFile {
        let (sentry_kind, seek_end, splice) = match &node {
            FileNode::Sysctl(_) => (SentryKind::Proc { sysctl: true }, SeekEnd::Zero, true),
            FileNode::Sys(_) => (SentryKind::Sys, SeekEnd::Page, true),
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
            FileNode::Fdinfo(..) => (SentryKind::Proc { sysctl: false }, SeekEnd::Invalid, false),
        };
        PseudoFile {
            node,
            sentry_kind,
            content: Lock::with_class(content, "pseudo::trees content"),
            pos: Lock::with_class(0, "pseudo::trees position"),
            seek_end,
            splice,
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

/// The most bytes one read of a pseudo file gives.
const MAX_READ: usize = 1 << 20;

impl SentryFile for PseudoFile {
    fn kind(&self) -> SentryKind {
        self.sentry_kind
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
        Ok(n)
    }

    fn write(
        &self,
        ctx: &mut ThreadContext,
        _file: &OpenFile,
        data: &[u8],
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        match &self.node {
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
        let size = self.content.lock().len() as u64;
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
}

impl PseudoDir {
    /// The entries, `.` and `..` not counted.
    pub fn entries(&self, ctx: &ThreadContext) -> SysResult<Vec<(Vec<u8>, u8)>> {
        list(ctx, &self.dir)
    }
}

impl SentryFile for PseudoDir {
    fn kind(&self) -> SentryKind {
        SentryKind::PseudoDir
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
        if matches!(self.tree, Tree::Dev | Tree::Devpts) {
            Ok(())
        } else {
            Err(Errno::EINVAL)
        }
    }

    fn list(&self, ctx: &ThreadContext) -> Option<SysResult<Vec<crate::io::file::Entry>>> {
        Some(self.entries(ctx))
    }
}

/// Opens the node at `inner` of `tree`.
pub fn open(ctx: &mut ThreadContext, tree: Tree, inner: &[u8], flags: u32) -> SysResult<FileRef> {
    let node = resolve(ctx, tree, inner)?;
    let status = crate::fs::fd::open_status(flags);
    let path: Arc<[u8]> = Arc::from(canonical(tree, inner).as_slice());
    match node {
        Node::Link(_) | Node::Magic(_) => Err(Errno::ELOOP),
        Node::Ns(ns) => Ok(crate::proc::ns::ns_file(&ctx.kernel, ns, status)),
        Node::Dir(dir) => {
            if flags & O_ACCMODE != O_RDONLY {
                return Err(Errno::EISDIR);
            }
            let d = Arc::new(PseudoDir {
                dir,
                tree,
                pos: Lock::with_class(0, "pseudo::trees position"),
            });
            Ok(sentry_file(FileKind::PseudoDir, status, d, Some(path)))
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
                let st = stat_of(ctx, tree, inner, &Node::File(f.clone()))?;
                if st.mode & 0o200 == 0 {
                    return Err(Errno::EACCES);
                }
            }
            let file = Arc::new(PseudoFile::new(f, content));
            Ok(sentry_file(FileKind::Pseudo, status, file, Some(path)))
        }
        Node::Device(d) => {
            if flags & O_DIRECTORY != 0 {
                return Err(Errno::ENOTDIR);
            }
            let devpts = Arc::clone(&ctx.kernel.pseudo.devpts);
            match d {
                DevNode::Plain(device) => Ok(dev::open(device, flags)),
                DevNode::Tty => pty::open_tty(ctx, &devpts, flags),
                DevNode::Ptmx => pty::open_master(ctx, &devpts, flags),
                DevNode::Pts(n) => {
                    let t = devpts.terminal(n).ok_or(Errno::ENOENT)?;
                    let (uid, gid, mode) = *t.node.lock();
                    let creds = ctx.thread.creds.get();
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

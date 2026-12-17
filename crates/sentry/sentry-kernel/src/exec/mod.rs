//! Exec: the ELF loader, the program's stack and auxiliary vector, `execve` and `execveat`, the
//! old address space of an exec and its sweep, and the launcher's first program.
//!
//! **Owner: step S4 (processes and memory, with `mm` and `proc`).** It plugs in at [`register`]
//! (`execve`, `execveat`), the spawn's hook [`load`] (step 10, after the program search), and its
//! parts of the state objects (`kernel.exec`: the sweep; `state.exec`: the executable path). The
//! old-space slot itself is the core's ([`OldSpace`](crate::task::OldSpace)).
//!
//! - [`elf`]: the parse and the load of segments;
//! - [`stack`]: the stack image and the auxiliary vector;
//! - [`args`]: the strings of an exec and the `#!` line;
//! - [`sweep`]: the sweep of old address spaces;
//! - [`launch`]: the launcher's `--exec` entry and its end wait.

pub mod args;
pub mod elf;
pub mod launch;
pub mod stack;
pub mod sweep;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use self::args::{SCRIPT_HEAD, SCRIPT_LEVELS, UserReader, budget, shebang};
use self::elf::{Elf, Loaded};
use self::stack::AuxInputs;
use crate::context::{ThreadContext, Worn, published};
use crate::fs::FileKind;
use crate::fs::types::{MNT_NOEXEC, MNT_NOSUID, O_ACCMODE, O_PATH, O_WRONLY, VIEW_SCOPE};
use crate::mm::SpaceMap;
use crate::mm::place;
use crate::mm::record::{
    AddressMap, MapFile, Mapping, Named, PAGE, PROT_EXEC, PROT_READ, PROT_WRITE, page_down, page_up,
};
use crate::platform::{Errno, Host, HostFd, Regs, Space, SysResult};
use crate::serve::settle_identity;
use crate::sys::{CallTable, nr};
use crate::task::ExitStatus;
use crate::task::cred::ROOT_CAPS;
use crate::task::rlimit::{RLIM_INFINITY, RLIMIT_AS, RLIMIT_STACK};
use crate::task::thread::WORK_TRACED;
use crate::wait::{Deadline, WaitEnd, Watch};
use crate::{fs, proc, ptrace, signals, time};

pub use sweep::Sweep;

/// Registers the exec calls.
pub(crate) fn register(table: &mut CallTable) {
    table.handle(nr::EXECVE, execve);
    table.handle(nr::EXECVEAT, execveat);
}

/// `S_IFMT` and `S_IFREG`.
pub const S_IFMT: u32 = 0o170_000;
pub const S_IFREG: u32 = 0o100_000;
/// `AT_FDCWD`, `AT_EMPTY_PATH`, `AT_SYMLINK_NOFOLLOW`.
pub const AT_FDCWD: i32 = -100;
pub const AT_EMPTY_PATH: u32 = 0x1000;
pub const AT_SYMLINK_NOFOLLOW: u32 = 0x100;
/// The least and the most of the stack an exec maps.
pub const STACK_MIN: u64 = 128 << 10;
pub const STACK_MAX: u64 = 128 << 20;
/// The image is written in requests of at most this many bytes.
pub const WRITE_PIECE: usize = 1 << 20;
/// The personality bits a set-ID file clears: `READ_IMPLIES_EXEC`, `ADDR_NO_RANDOMIZE`,
/// `ADDR_COMPAT_LAYOUT`, `MMAP_PAGE_ZERO`.
pub const PER_CLEAR_ON_SETID: u32 = 0x0040_0000 | 0x0004_0000 | 0x0020_0000 | 0x0010_0000;
/// `ADDR_NO_RANDOMIZE`.
pub const ADDR_NO_RANDOMIZE: u32 = 0x0004_0000;
/// The first wait for the other threads' end at an exec, and the longest.
pub const DETHREAD_FIRST_NS: u64 = 10_000_000;
pub const DETHREAD_LONGEST_NS: u64 = 1_000_000_000;

/// A program an exec opened, as the host answers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExecFile {
    pub fd: i32,
    /// The mode, with its type bits.
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub dev: u64,
    pub ino: u64,
    pub size: u64,
    /// The program's mount is `noexec`.
    pub noexec: bool,
    /// The program's mount is `nosuid`.
    pub nosuid: bool,
    /// The worn identity may not read the program: the image makes the process undumpable.
    pub unreadable: bool,
}

/// The sentry-wide part, `kernel.exec`.
#[derive(Debug, Default)]
pub struct KernelPart {
    /// The sweep of old address spaces.
    pub sweep: Sweep,
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        Ok(KernelPart::default())
    }
}

/// The process's part, `process.exec`.
#[derive(Debug, Default)]
pub struct ProcessPart {}

/// The part under the process's state lock, `state.exec`.
#[derive(Debug, Default)]
pub struct StatePart {
    /// The executable's path.
    pub exe: Vec<u8>,
}

/// The thread's part, `thread.exec`.
#[derive(Debug, Default)]
pub struct ThreadPart {}

/// The context's part, `ctx.exec`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// An opened program: its descriptor, closed at its drop, and what the host answered.
#[derive(Debug)]
struct Opened {
    fd: HostFd,
    file: ExecFile,
    path: Vec<u8>,
}

impl Opened {
    fn read(&self, host: &dyn Host, offset: u64, buf: &mut [u8]) -> SysResult<usize> {
        host.exec_read(self.fd.raw(), offset, buf)
    }

    fn map_file(&self) -> Arc<MapFile> {
        Arc::new(MapFile {
            fd: self.fd.clone(),
            path: self.path.as_slice().into(),
            dev: self.file.dev,
            ino: self.file.ino,
            sysv: None,
        })
    }
}

/// Where an exec's first program comes from: a path from a directory (`AT_FDCWD` for the working
/// directory), or a descriptor's own object (`AT_EMPTY_PATH`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Origin<'a> {
    Path { dirfd: i32, path: &'a [u8] },
    Fd(i32),
}

impl Origin<'_> {
    /// The name the exec gives the program (the stack's executable name, a script's argument):
    /// the path as given from the working directory or when it is absolute, else
    /// `/dev/fd/N/path`, or `/dev/fd/N` for a descriptor alone.
    fn name(&self) -> Vec<u8> {
        match *self {
            Origin::Path { dirfd, path } if dirfd == AT_FDCWD || path.first() == Some(&b'/') => {
                path.to_vec()
            }
            Origin::Path { dirfd, path } => {
                let mut n = format!("/dev/fd/{dirfd}/").into_bytes();
                n.extend_from_slice(path);
                n
            }
            Origin::Fd(fd) => format!("/dev/fd/{fd}").into_bytes(),
        }
    }

    /// The descriptor the program's name derives from: none from the working directory or for
    /// an absolute path.
    fn descriptor(&self) -> Option<i32> {
        match *self {
            Origin::Path { dirfd, path } if dirfd == AT_FDCWD || path.first() == Some(&b'/') => {
                None
            }
            Origin::Path { dirfd, .. } | Origin::Fd(dirfd) => Some(dirfd),
        }
    }
}

/// The path made absolute against the directory `dirfd` names (the working directory for
/// `AT_FDCWD`).
fn absolute(ctx: &mut ThreadContext, dirfd: i32, path: &[u8]) -> SysResult<Vec<u8>> {
    if path.first() == Some(&b'/') {
        return Ok(path.to_vec());
    }
    let mut full = if dirfd == AT_FDCWD {
        ctx.thread.fs.context.get().cwd()
    } else {
        let file = fs::fd::file(ctx, dirfd)?;
        fs::path::dir_base(&file)?.path.to_vec()
    };
    if !full.ends_with(b"/") {
        full.push(b'/');
    }
    full.extend_from_slice(path.strip_prefix(b"./").unwrap_or(path));
    Ok(full)
}

/// What the lookup of a program opened: a descriptor read-only, or, where that open answered
/// `EACCES`, an `O_PATH` descriptor whose execute right the worn identity holds.
#[derive(Debug)]
enum Found {
    Read(ExecFile),
    Checked(HostFd, ExecFile),
    /// A followed descriptor's link (`/proc/<id>/fd/<n>`): the descriptor's file.
    Held(Arc<fs::fd::OpenFile>),
}

/// The checks of an opened program: a regular file (a trailing `/` on another `ENOTDIR`), no
/// trailing `/`, a mount that may execute.
fn check_program(file: &ExecFile, trailing: bool) -> SysResult<()> {
    if file.mode & S_IFMT != S_IFREG {
        return Err(if trailing {
            Errno::ENOTDIR
        } else {
            Errno::EACCES
        });
    }
    if trailing {
        return Err(Errno::ENOTDIR);
    }
    if file.noexec {
        return Err(Errno::EACCES);
    }
    Ok(())
}

/// Opens a program: a regular file of a mount that may execute, a trailing `/` `ENOTDIR`. A host
/// that opens below a directory of the view gets the directory and the name the caller's lookup
/// resolved (its view, its links, its root); the view mount it resolved adds its `noexec` and
/// decides `nosuid`, and the executable's path is the resolved one. A program the worn identity
/// may execute but not read is opened again as the sentry. `follow` follows a last name that is
/// a link (else it answers `ELOOP`).
fn open(ctx: &mut ThreadContext, dirfd: i32, path: &[u8], follow: bool) -> SysResult<Opened> {
    let host = Arc::clone(ctx.kernel.host());
    let (found, full, view_flags) = if host.exec_opens_at() {
        let (found, t) = open_in_view(ctx, dirfd, path, follow)?;
        (found, t.path, Some(t.mount.flags))
    } else {
        let full = absolute(ctx, dirfd, path)?;
        (Found::Read(host.exec_open(&full)?), full, None)
    };
    let (fd, mut file, checked) = match found {
        Found::Read(f) => (HostFd::new(f.fd, Arc::clone(&host)), f, false),
        Found::Checked(fd, f) => (fd, f, true),
        Found::Held(file) => return open_held(ctx, &file, full),
    };
    if let Some(flags) = view_flags {
        file.noexec |= flags & MNT_NOEXEC != 0;
        file.nosuid = flags & MNT_NOSUID != 0;
    }
    check_program(&file, path.ends_with(b"/"))?;
    let (fd, file) = if checked {
        reopen_as_sentry(ctx, fd, file)?
    } else {
        (fd, file)
    };
    Ok(Opened {
        fd,
        file,
        path: full,
    })
}

/// The lookup of a program through the caller's view: the fast attempt, then the walk, which
/// follows every link (a magic link of the sentry's `/proc` to its object too). The resolved
/// name opens on the host below its mount's root or an anchor under the view scope, read-only;
/// where that open answers `EACCES`, it opens `O_PATH` and the host checks the execute right
/// through it. A node of a sentry tree is no program (`EACCES`); a link there sends the lookup to
/// the walk.
fn open_in_view(
    ctx: &mut ThreadContext,
    dirfd: i32,
    path: &[u8],
    follow: bool,
) -> SysResult<(Found, fs::path::Target)> {
    fs::path::resolve(ctx, dirfd, path, follow, |ctx, t| {
        if let Some(tree) = t.tree() {
            let inner = fs::path::tree_path(&t.rel);
            if let Some(file) = crate::pseudo::trees::file_of_link(ctx, tree, &inner) {
                return Ok((Found::Held(file), t.clone()));
            }
            fs::path::stat_target(ctx, t, true)?;
            return Err(Errno::EACCES);
        }
        let (dir, _) = t.real(Errno::EACCES)?;
        let host = ctx.kernel.host();
        match host.exec_open_at(dir, t.open_rel(), VIEW_SCOPE) {
            Ok(file) => Ok((Found::Read(file), t.clone())),
            Err(e) if e == Errno::EACCES => {
                let (fd, _) = host.open_at(dir, t.open_rel(), O_PATH, 0, VIEW_SCOPE)?;
                let fd = HostFd::new(fd, Arc::clone(host));
                let mut file = host.exec_check(fd.raw())?;
                file.unreadable = true;
                Ok((Found::Checked(fd, file), t.clone()))
            }
            Err(e) => Err(e),
        }
    })
}

/// An execute-only program: opened again in the sentry's own identity through the link of the
/// descriptor that was checked, which must name the same device and inode (`EACCES`); the thread
/// then wears its own identity again, and a failure of that ends the process by `SIGKILL`. A
/// sentry of one user holds no other identity: `EACCES`.
fn reopen_as_sentry(
    ctx: &mut ThreadContext,
    checked: HostFd,
    file: ExecFile,
) -> SysResult<(HostFd, ExecFile)> {
    let host = Arc::clone(ctx.kernel.host());
    if host.one_user().is_some() {
        return Err(Errno::EACCES);
    }
    let opened = match host.wear(None) {
        Ok(()) => {
            ctx.worn = Worn::Own;
            host.exec_reopen(checked.raw())
        }
        Err(_) => {
            ctx.worn = Worn::Unknown;
            Err(Errno::EACCES)
        }
    }
    .map(|f| (HostFd::new(f.fd, Arc::clone(&host)), f));
    drop(checked);
    if !settle_identity(ctx) {
        return Err(Errno::EACCES);
    }
    let (fd, again) = opened?;
    if again.dev != file.dev || again.ino != file.ino || again.mode & S_IFMT != S_IFREG {
        return Err(Errno::EACCES);
    }
    Ok((
        fd,
        ExecFile {
            fd: again.fd,
            noexec: file.noexec || again.noexec,
            nosuid: file.nosuid,
            unreadable: file.unreadable,
            ..again
        },
    ))
}

/// The program of a descriptor alone (`AT_EMPTY_PATH`). The path is the file's own.
fn open_fd(ctx: &mut ThreadContext, n: i32) -> SysResult<Opened> {
    if n == AT_FDCWD {
        return Err(Errno::EACCES);
    }
    let file = fs::fd::file(ctx, n)?;
    let path = match &file.path {
        Some(p) => p.to_vec(),
        None => crate::pseudo::proc::fd_link(ctx, &file, n),
    };
    open_held(ctx, &file, path)
}

/// The program of an open file (a descriptor alone, or a followed descriptor's link): a regular
/// file or a memfd, else `EACCES`; a `noexec` view mount of its open `EACCES`; no set-ID
/// identity for a file with no record of its mount. A readable descriptor serves the exec
/// itself; an `O_PATH` or write-only one is opened again as the sentry.
fn open_held(
    ctx: &mut ThreadContext,
    file: &Arc<fs::fd::OpenFile>,
    path: Vec<u8>,
) -> SysResult<Opened> {
    if !matches!(file.kind, FileKind::Regular | FileKind::MemFd) {
        return Err(Errno::EACCES);
    }
    let real = file.real.clone().ok_or(Errno::EACCES)?;
    let mount = if file.mount != 0 {
        fs::meta::mount_of(ctx, file.mount, file.path.as_deref())
    } else {
        None
    };
    let host = Arc::clone(ctx.kernel.host());
    let mut checked = host.exec_check(real.raw())?;
    match &mount {
        Some(m) => {
            checked.noexec |= m.has(MNT_NOEXEC);
            checked.nosuid = m.has(MNT_NOSUID);
        }
        None => checked.nosuid = true,
    }
    check_program(&checked, false)?;
    let status = file.status();
    let (fd, exec) = if status & O_PATH != 0 || status & O_ACCMODE == O_WRONLY {
        reopen_as_sentry(ctx, real, checked)?
    } else {
        (real, checked)
    };
    Ok(Opened {
        fd,
        file: exec,
        path,
    })
}

/// Step 1 of an exec: scripts resolved, the ELF parsed, the interpreter opened and parsed.
#[derive(Debug)]
struct Prepared {
    program: Opened,
    elf: Elf,
    interp: Option<(Opened, Elf)>,
    argv: Vec<Vec<u8>>,
    /// The name of the program: the executable's name of the stack.
    given: Vec<u8>,
    /// The base name `comm` takes: the given name's, or for a descriptor alone the image's own.
    comm: Vec<u8>,
    /// A file of the exec the worn identity may not read: the process becomes undumpable.
    unreadable: bool,
    /// The owner (uid, gid) of each file the identity may not read.
    unreadable_owners: Vec<(u32, u32)>,
}

fn prepare(
    ctx: &mut ThreadContext,
    origin: Origin<'_>,
    follow: bool,
    argv: Vec<Vec<u8>>,
) -> SysResult<Prepared> {
    let host = Arc::clone(ctx.kernel.host());
    let given = origin.name();
    // A name derived from a close-on-exec descriptor is gone after the exec: no script runs
    // through it.
    let inaccessible = origin
        .descriptor()
        .is_some_and(|fd| ctx.thread.fs.files.get().cloexec(fd).unwrap_or(false));
    let mut argv = argv;
    let mut target = given.clone();
    let mut levels = 0;
    let mut unreadable = false;
    let mut unreadable_owners = Vec::new();
    let mut comm = basename(&given).to_vec();
    let program = loop {
        let opened = if levels == 0 {
            match origin {
                Origin::Fd(fd) => {
                    let o = open_fd(ctx, fd)?;
                    comm = basename(o.path.strip_suffix(b" (deleted)").unwrap_or(&o.path)).to_vec();
                    o
                }
                Origin::Path { dirfd, path } => open(ctx, dirfd, path, follow)?,
            }
        } else {
            open(ctx, AT_FDCWD, &target, true)?
        };
        let mut head = [0u8; SCRIPT_HEAD];
        let mut n = 0;
        while n < head.len() {
            let got = opened.read(&*host, n as u64, &mut head[n..])?;
            if got == 0 {
                break;
            }
            n += got;
        }
        // Only the program that runs (and its ELF interpreter) decides the dump flag: a script
        // the identity may not read runs a readable interpreter, which stays dumpable.
        match shebang(&head[..n])? {
            None => {
                if opened.file.unreadable {
                    unreadable = true;
                    unreadable_owners.push((opened.file.uid, opened.file.gid));
                }
                break opened;
            }
            Some(line) => {
                if levels == 0 && inaccessible {
                    return Err(Errno::ENOENT);
                }
                levels += 1;
                if levels > SCRIPT_LEVELS {
                    return Err(Errno::ELOOP);
                }
                let mut next = vec![line.interp.clone()];
                next.extend(line.arg);
                next.push(target.clone());
                next.extend(argv.into_iter().skip(1));
                argv = next;
                target = line.interp;
            }
        }
    };
    let elf = elf::parse(&mut |off, buf| program.read(&*host, off, buf), false)?;
    let interp = match &elf.interp {
        Some(p) => {
            let opened = open(ctx, AT_FDCWD, p, true).map_err(|e| {
                if e == Errno::ENOEXEC {
                    Errno::ELIBBAD
                } else {
                    e
                }
            })?;
            if opened.file.unreadable {
                unreadable = true;
                unreadable_owners.push((opened.file.uid, opened.file.gid));
            }
            let ie = elf::parse(&mut |off, buf| opened.read(&*host, off, buf), true)?;
            Some((opened, ie))
        }
        None => None,
    };
    Ok(Prepared {
        program,
        elf,
        interp,
        argv,
        given,
        comm,
        unreadable,
        unreadable_owners,
    })
}

/// Whether a live thread of another process shares the caller's filesystem context
/// (`CLONE_FS`): such an exec is unsafe, as the kernel judges it. One count decides the common
/// case of no sharing.
fn fs_shared_outside(ctx: &ThreadContext) -> bool {
    let mine = ctx.thread.fs.context.get();
    // The slot's reference and this one.
    if Arc::strong_count(&mine) <= 2 {
        return false;
    }
    let table = ctx.kernel.table.lock();
    table.threads().any(|t| {
        t.alive()
            && t.process().is_some_and(|p| !Arc::ptr_eq(&p, &ctx.process))
            && Arc::ptr_eq(&t.fs.context.get(), &mine)
    })
}

/// The user namespace a new image's memory belongs to: `ns`, walked up while some file the
/// exec could not read has an owner or group the namespace does not map.
fn memory_userns(
    ns: &crate::task::userns::NsRef,
    owners: &[(u32, u32)],
) -> crate::task::userns::NsRef {
    use crate::task::userns::{from_kernel_gid, from_kernel_uid};
    let mut ns = ns.clone();
    while ns.is_some()
        && owners.iter().any(|&(uid, gid)| {
            from_kernel_uid(&ns, uid).is_none() || from_kernel_gid(&ns, gid).is_none()
        })
    {
        ns = ns.as_ref().and_then(|n| n.parent().clone());
    }
    ns
}

/// The base name of a path.
fn basename(path: &[u8]) -> &[u8] {
    path.rsplit(|&b| b == b'/').next().unwrap_or(path)
}

/// Loads the program at `path` into the thread's space for a spawn: the process's first image.
/// Every error reaches the caller, which ends the process.
pub fn load(
    ctx: &mut ThreadContext,
    path: &[u8],
    argv: &[Vec<u8>],
    envp: &[Vec<u8>],
) -> SysResult<()> {
    let argv = if argv.is_empty() {
        vec![Vec::new()]
    } else {
        argv.to_vec()
    };
    let origin = Origin::Path {
        dirfd: AT_FDCWD,
        path,
    };
    let prepared = prepare(ctx, origin, true, argv)?;
    install(ctx, prepared, envp, true)
}

/// `execve`.
pub fn execve(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (path, argv, envp) = (ctx.arg(0), ctx.arg(1), ctx.arg(2));
    exec_call(ctx, path, argv, envp, None)
}

/// `execveat`: a path from a directory descriptor, or a descriptor's own object with
/// `AT_EMPTY_PATH`.
pub fn execveat(ctx: &mut ThreadContext) -> SysResult<u64> {
    let dirfd = ctx.arg_i32(0);
    let (path, argv, envp) = (ctx.arg(1), ctx.arg(2), ctx.arg(3));
    let flags = ctx.arg_u32(4);
    exec_call(ctx, path, argv, envp, Some((dirfd, flags)))
}

fn exec_call(
    ctx: &mut ThreadContext,
    path_addr: u64,
    argv_addr: u64,
    envp_addr: u64,
    at: Option<(i32, u32)>,
) -> SysResult<u64> {
    let stack_limit = ctx.process.state.lock().rlimits.get(RLIMIT_STACK).soft;
    let mut reader = UserReader::new(ctx);
    let mut path = Vec::new();
    if !ctx.space.copied_string(path_addr, &mut path) {
        path = reader.string(path_addr, args::PATH_MAX + 1, Errno::ENAMETOOLONG)?;
    }
    if path.is_empty() && at.is_none_or(|(_, f)| f & AT_EMPTY_PATH == 0) {
        return Err(Errno::ENOENT);
    }
    proc::check_deferred_nproc(ctx)?;
    let mut follow = true;
    if let Some((_, flags)) = at {
        if flags & !(AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW) != 0 {
            return Err(Errno::EINVAL);
        }
        follow = flags & AT_SYMLINK_NOFOLLOW == 0;
    }
    let mut room = budget(stack_limit);
    let mut argv = reader.vector(argv_addr, &mut room)?;
    let envp = reader.vector(envp_addr, &mut room)?;
    if argv.is_empty() {
        if room < 9 {
            return Err(Errno::E2BIG);
        }
        argv.push(Vec::new());
    }
    drop(reader);
    let origin = match at {
        Some((dirfd, _)) if path.is_empty() => Origin::Fd(dirfd),
        Some((dirfd, _)) => Origin::Path { dirfd, path: &path },
        None => Origin::Path {
            dirfd: AT_FDCWD,
            path: &path,
        },
    };
    let prepared = prepare(ctx, origin, follow, argv)?;
    install(ctx, prepared, &envp, false)?;
    Ok(0)
}

/// Ends the process by `SIGSEGV` after the point of no return.
fn segv(ctx: &mut ThreadContext) -> SysResult<()> {
    proc::exit_group(
        ctx,
        ExitStatus::Signaled {
            signo: signals::SIGSEGV,
            core: true,
        },
    );
    Ok(())
}

/// Steps 2 to 13 of an exec.
fn install(ctx: &mut ThreadContext, p: Prepared, envp: &[Vec<u8>], first: bool) -> SysResult<()> {
    let host = Arc::clone(ctx.kernel.host());
    // 2. The new address space, the program its executable.
    let space: Arc<dyn Space> = if first {
        Arc::clone(&ctx.space)
    } else {
        host.create_space()?
    };
    space.set_exe(p.program.fd.raw())?;
    // 3. The new map, 32 random bytes, the places.
    let (stack_limit, as_limit, personality) = {
        let s = ctx.process.state.lock();
        (
            s.rlimits.get(RLIMIT_STACK).soft,
            s.rlimits.get(RLIMIT_AS).soft,
            s.proc.personality,
        )
    };
    let mut seed = [0u8; 32];
    host.exec_random(&mut seed)?;
    let setid = p.program.file.mode & 0o4000 != 0
        || (p.program.file.mode & 0o2000 != 0 && p.program.file.mode & 0o010 != 0);
    let randomize = personality & ADDR_NO_RANDOMIZE == 0 || setid;
    let mut map = AddressMap::new(host.reserved_ranges());
    map.layout = place::layout(randomize.then_some(&seed), stack_limit);
    map.add_vdso(space.vdso());
    // 4. The segments: past this point a failure ends the process.
    let loaded = match load_images(&*space, &mut map, &p) {
        Ok(l) => l,
        Err(e) if first => return Err(e),
        Err(_) => return segv(ctx),
    };
    // 5. The other threads end.
    let old_tid = ctx.thread.id();
    if !first {
        end_other_threads(ctx)?;
    }
    // 6 and 7. The credentials, under the credential guard.
    let shared_fs = fs_shared_outside(ctx);
    let guard = ctx.process.cred_guard.lock();
    let old = ctx.creds();
    let honor = !p.program.file.nosuid && !old.no_new_privs;
    let traced = ctx.thread.work() & WORK_TRACED != 0;
    let decided = old.for_exec(
        p.program.file.uid,
        p.program.file.gid,
        p.program.file.mode,
        honor,
        old.no_new_privs || traced || shared_fs,
        // The sixteen of a root tenant in the first namespace; all in a namespace a process made.
        if old.userns.is_some() {
            old.caps.bounding
        } else {
            ROOT_CAPS & old.caps.bounding
        },
    );
    // 8. The stack.
    let random: [u8; 16] = {
        let mut r = [0u8; 16];
        r.copy_from_slice(&seed[..16]);
        r
    };
    let aux = AuxInputs {
        phdr: loaded.0.phdr,
        phnum: loaded.0.phnum,
        base: loaded.1.map_or(0, |i| i.base),
        entry: loaded.0.entry,
        uid: decided.creds.ruid,
        euid: decided.creds.euid,
        gid: decided.creds.rgid,
        egid: decided.creds.egid,
        secure: decided.secure,
        vdso: space.vdso(),
        minsigstksz: host.exec_minsigstksz(),
    };
    let sp = match build_stack(
        &*space,
        &mut map,
        &p,
        envp,
        &random,
        &aux,
        stack_limit,
        as_limit,
        p.elf.exec_stack,
    ) {
        Ok(sp) => sp,
        Err(e) if first => return Err(e),
        Err(_) => {
            drop(guard);
            return segv(ctx);
        }
    };
    // 9. Dumpability, the credentials, `comm`, the executable path.
    {
        let mut s = ctx.process.state.lock();
        s.dumpable = !p.unreadable && old.euid == old.ruid && old.egid == old.rgid;
        // The memory's user namespace: the caller's, or for a file it may not read whose owner
        // that namespace does not map, the nearest ancestor that maps it.
        s.mm_userns = memory_userns(&old.userns, &p.unreadable_owners);
        if decided.secure {
            s.pdeath_signal = 0;
        }
        if honor && setid {
            s.proc.personality &= !PER_CLEAR_ON_SETID;
        }
        s.set_comm(&p.comm);
        // The execing thread takes the program's name, whatever name it had given itself.
        ctx.thread.proc.set_name(&p.comm);
        s.exec.exe = p.program.path.clone();
        if !first {
            s.proc.execed = true;
        }
    }
    proc::commit_creds(ctx, decided.creds, true);
    // 10. The map swaps; the guard is released; the old map drops with no lock held.
    let old_map = ctx
        .process
        .mm
        .map
        .replace(Arc::new(crate::lock::Lock::new(map)));
    drop(guard);
    let shared_map = Arc::strong_count(&old_map) > 1;
    // The old image's most resident memory stays the process's.
    let old_peak = old_map.lock().peak_resident.saturating_mul(PAGE / 1024);
    {
        let mut s = ctx.process.state.lock();
        s.ended_maxrss_kb = s.ended_maxrss_kb.max(old_peak);
    }
    drop(old_map);
    ctx.space.drop_copied();
    withdraw_answers(ctx);
    // 11. The old address space, off the exec's path.
    if !first {
        let old_space = std::mem::replace(&mut ctx.space, Arc::clone(&space));
        drop(ctx.thread.set_space(Some(Arc::clone(&space))));
        keep_old_space(ctx, old_space, shared_map);
    }
    // 12. The signal actions, the alternate stack, the descriptors, the registers.
    signals::exec_reset(&ctx.process, &ctx.thread);
    if !first {
        fs::exec_files(ctx);
    }
    if host.fpu_set(None).is_err() && !first {
        return segv(ctx);
    }
    ctx.regs = Regs {
        rip: loaded.1.map_or(loaded.0.entry, |i| i.entry),
        rsp: sp,
        rflags: 0x202,
        ..Regs::default()
    };
    // The child-TID address and the robust list are cleared with no write: the old address
    // space is gone.
    ctx.thread.futex.clear_child_tid.store(0, Ordering::Release);
    ctx.thread.futex.robust_list.store(0, Ordering::Release);
    if !first {
        ctx.set_final_rax(0);
    }
    // 13. The exec count, the POSIX timers, the `vfork` parent, the trace's event.
    ctx.process.bump_exec_count();
    if !first {
        time::exec_timers(&ctx.kernel, &ctx.process);
    }
    proc::release_vfork(ctx);
    if !first {
        ptrace::exec_traced(ctx, old_tid);
    }
    Ok(())
}

/// Step 4: the program's segments, then the interpreter's, then the start of `brk`.
fn load_images(
    space: &dyn Space,
    map: &mut AddressMap,
    p: &Prepared,
) -> SysResult<(Loaded, Option<Loaded>)> {
    let write = |a: u64, b: &[u8]| space.write(a, b);
    let prog = elf::load(space, &write, map, &p.elf, &p.program.map_file(), false)?;
    let interp = match &p.interp {
        Some((o, e)) => Some(elf::load(space, &write, map, e, &o.map_file(), true)?),
        None => None,
    };
    let start = page_up(prog.brk).ok_or(Errno::ENOMEM)? + map.layout.brk_gap;
    map.brk_start = start;
    map.brk_end = start;
    map.data_len = prog.data_len;
    map.code = prog.code;
    map.data = prog.data;
    Ok((prog, interp))
}

/// Step 8: maps the stack below the stack ceiling and writes the image in 1 MiB requests;
/// answers the stack pointer.
#[allow(clippy::too_many_arguments)]
fn build_stack(
    space: &dyn Space,
    map: &mut AddressMap,
    p: &Prepared,
    envp: &[Vec<u8>],
    random: &[u8; 16],
    aux: &AuxInputs,
    stack_limit: u64,
    as_limit: u64,
    exec_stack: bool,
) -> SysResult<u64> {
    let size = stack_size(stack_limit, as_limit, map.mapped());
    let at = map
        .find_free(size, map.layout.stack_ceiling)
        .ok_or(Errno::ENOMEM)?;
    let prot = PROT_READ | PROT_WRITE | if exec_stack { PROT_EXEC } else { 0 };
    space.map(&SpaceMap {
        addr: at,
        len: size,
        prot,
        noreserve: true,
        ..SpaceMap::default()
    })?;
    map.cut(at, at + size);
    map.insert(Mapping::named(at, at + size, prot, Named::Stack));
    let image = stack::build(at + size, at, &p.argv, envp, &p.given, random, aux)?;
    for (i, chunk) in image.bytes.chunks(WRITE_PIECE).enumerate() {
        space.write(image.sp + (i * WRITE_PIECE) as u64, chunk)?;
    }
    map.stack = (at, at + size);
    map.args = image.args;
    map.env = image.env;
    map.auxv = image.auxv;
    Ok(image.sp)
}

/// The stack's size: `RLIMIT_STACK` clamped to 128 KiB and 128 MiB and rounded down to a page,
/// then at most what `RLIMIT_AS` leaves, never below 128 KiB.
pub fn stack_size(stack_limit: u64, as_limit: u64, mapped: u64) -> u64 {
    let mut size = page_down(stack_limit.clamp(STACK_MIN, STACK_MAX));
    if as_limit != RLIM_INFINITY {
        size = size.min(page_down(as_limit.saturating_sub(mapped)));
    }
    size.max(STACK_MIN)
}

/// Withdraws the thread's published answers.
fn withdraw_answers(ctx: &mut ThreadContext) {
    let bits = ctx.answers.published;
    let calls: [(u8, &[u32]); 6] = [
        (published::PROCESS_ID, &[nr::GETPID]),
        (published::THREAD_ID, &[nr::GETTID]),
        (published::YIELD, &[nr::SCHED_YIELD]),
        (published::FUTEX, &[nr::FUTEX]),
        (
            published::FILE_CALLS,
            &[nr::READ, nr::PREAD64, nr::LSEEK, nr::FSTAT],
        ),
        (published::SINK_WRITE, &[nr::WRITE]),
    ];
    for (bit, numbers) in calls {
        if bits & bit != 0 {
            for n in numbers {
                ctx.space.publish(u64::from(*n), None);
            }
        }
    }
    ctx.answers.published = 0;
}

/// Step 11: keeps the old address space in the thread's slot, unless another process uses its
/// map, or the thread keeps an earlier one; then lists it for the sweep.
fn keep_old_space(ctx: &mut ThreadContext, old: Arc<dyn Space>, shared_map: bool) {
    if shared_map || ctx.thread.old_space.kept_at().is_some() {
        drop(old);
        return;
    }
    let now = ctx.kernel.now_ns().max(1);
    let before = ctx.thread.old_space.keep(old, now);
    drop(before);
    ctx.kernel.exec.sweep.list(&ctx.kernel, &ctx.thread, now);
}

/// Step 5: the first exec wins; the others are interrupted, and the caller waits until it is
/// the only thread, looking again after 10 ms, then twice as long each time, at most 1 s. A
/// fatal signal or the process's end stops the wait with `ERESTARTNOINTR`.
fn end_other_threads(ctx: &mut ThreadContext) -> SysResult<()> {
    let others = {
        let mut s = ctx.process.state.lock();
        if s.exec_tid != 0 || s.exiting.is_some() {
            return Err(Errno::ERESTARTNOINTR);
        }
        let others: Vec<_> = s
            .threads
            .iter()
            .filter(|t| !Arc::ptr_eq(t, &ctx.thread))
            .cloned()
            .collect();
        if others.is_empty() {
            return Ok(());
        }
        s.exec_tid = ctx.thread.id();
        ctx.process.update_attention(&s);
        others
    };
    let host = Arc::clone(ctx.kernel.host());
    for t in &others {
        t.interrupt(&*host, ctx.kernel.log());
    }
    drop(others);
    // A thread that sleeps on in a killable sleep of the guest is ended in its place, now and at
    // each timeout of the wait.
    proc::end_in_place(&ctx.kernel, &ctx.process);
    let mut pause = DETHREAD_FIRST_NS;
    let answer = loop {
        let deadline = Deadline {
            at_ns: ctx.kernel.now_ns().saturating_add(pause),
            slack: false,
        };
        let process = Arc::clone(&ctx.process);
        let me = Arc::clone(&ctx.thread);
        let got = ctx
            .thread
            .block_until(&host, Some(deadline), Watch::Park, |_| {
                let s = process.state.lock();
                if s.exiting.is_some() {
                    return Some(Err(Errno::ERESTARTNOINTR));
                }
                (s.threads.len() == 1 && Arc::ptr_eq(&s.threads[0], &me)).then_some(Ok(()))
            });
        match got {
            Ok(r) => break r,
            Err(WaitEnd::Timeout) => {
                pause = (pause * 2).min(DETHREAD_LONGEST_NS);
                proc::end_in_place(&ctx.kernel, &ctx.process);
            }
            Err(WaitEnd::Interrupted) => break Err(Errno::ERESTARTNOINTR),
            Err(WaitEnd::Error(e)) => break Err(e),
        }
    };
    {
        let mut s = ctx.process.state.lock();
        s.exec_tid = 0;
        ctx.process.update_attention(&s);
    }
    answer?;
    proc::take_leader_id(ctx);
    Ok(())
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;

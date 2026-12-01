//! The real host: `/proc`, the cgroup files, signals, the pseudo-terminal and the starts of the
//! sentry and of the runtime's helpers; the Linux-only steps answer a typed refusal elsewhere.

use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::path::Path;
use std::process::{Command, Stdio};

use agentrun_sentry_control::TerminalSize;
use rustix::fs::{Mode, OFlags};
use rustix::io::FdFlags;

use crate::error::{Error, IoContext, refused};
use crate::host::{
    Console, EnterRequest, HelperStart, Host, SentryStart, SystemHost, UserNs, View, ViewRequest,
    cmdline_has, parse_own_cgroup, parse_stat_start,
};
use crate::spec::UserNamespace;

/// The word of the kernel's command line that asks the indirect branch barrier.
pub const BRANCH_BARRIER: &str = "agentrun_sentry_branch_barrier=on";

#[cfg(not(target_os = "linux"))]
fn not_linux(what: &str) -> Error {
    refused(format!("{what}: the runtime needs a Linux guest kernel"))
}

impl Host for SystemHost {
    fn start_time(&self, pid: i32) -> Option<u64> {
        if pid <= 0 {
            return None;
        }
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        parse_stat_start(&stat)
    }

    fn signal(&self, pid: i32, signal: i32) -> io::Result<()> {
        crate::sys::kill(pid, signal)
    }

    fn first_argument(&self, pid: i32) -> Option<Vec<u8>> {
        let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        Some(cmdline.split(|b| *b == 0).next()?.to_vec())
    }

    fn own_cgroup(&self) -> io::Result<String> {
        let text = std::fs::read_to_string("/proc/self/cgroup")?;
        parse_own_cgroup(&text).ok_or_else(|| io::Error::other("/proc/self/cgroup has no line 0::"))
    }

    fn own_pid(&self) -> i32 {
        i32::try_from(std::process::id()).unwrap_or(i32::MAX)
    }

    fn cgroup_read(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn cgroup_write(&self, path: &Path, value: &str) -> io::Result<()> {
        let mut f = OpenOptions::new().write(true).open(path)?;
        f.write_all(value.as_bytes())
    }

    fn cgroup_make(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir(path)
    }

    fn cgroup_remove(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_dir(path)
    }

    fn user_namespace(&self, plan: &UserNamespace) -> Result<Option<UserNs>, Error> {
        #[cfg(target_os = "linux")]
        {
            crate::userns::user_namespace(plan)
        }
        #[cfg(not(target_os = "linux"))]
        match plan {
            UserNamespace::None => Ok(None),
            _ => Err(not_linux("a user namespace")),
        }
    }

    fn prepare_view(&self, request: &ViewRequest<'_>) -> Result<View, Error> {
        #[cfg(target_os = "linux")]
        {
            crate::view::prepare(request)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = request;
            Err(not_linux("the mount area"))
        }
    }

    fn detach_area(&self, area: &Path) -> Result<(), Error> {
        #[cfg(target_os = "linux")]
        {
            crate::view::detach(area)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = area;
            Ok(())
        }
    }

    fn enter(&self, request: &EnterRequest<'_>) -> Result<(), Error> {
        #[cfg(target_os = "linux")]
        {
            crate::enter::enter(request)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = request;
            Err(not_linux("the container's namespaces"))
        }
    }

    fn read_ahead(&self, program: &Path) {
        let _ = agentrun_sentry_memory::read_ahead(program);
    }

    fn open_aspace(&self) -> Result<OwnedFd, Error> {
        rustix::fs::open("/dev/aspace", OFlags::RDWR | OFlags::CLOEXEC, Mode::empty()).map_err(
            |_| refused("open /dev/aspace: the guest kernel needs the switcher and aspace=on"),
        )
    }

    fn branch_barrier(&self) -> bool {
        std::fs::read_to_string("/proc/cmdline").is_ok_and(|c| cmdline_has(&c, BRANCH_BARRIER))
    }

    fn open_console(&self, size: Option<TerminalSize>) -> Result<Console, Error> {
        open_pty(size)
    }

    fn take_terminal(&self, slave: BorrowedFd<'_>) -> Result<(), Error> {
        let _ = rustix::process::setsid();
        rustix::process::ioctl_tiocsctty(slave)
            .io_context(|| "take the console as the controlling terminal".to_owned())
    }

    fn start_sentry(&self, start: &SentryStart<'_>) -> Result<i32, Error> {
        for fd in &start.fds {
            rustix::io::fcntl_setfd(fd, FdFlags::empty())
                .io_context(|| "make a descriptor inheritable".to_owned())?;
        }
        let log = start
            .log
            .try_clone()
            .io_context(|| "open the sentry's log".to_owned())?;
        let child = Command::new(start.program)
            .args(&start.args)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log))
            .spawn()
            .io_context(|| format!("start {}", start.program.display()));
        for fd in &start.fds {
            let _ = rustix::io::fcntl_setfd(fd, FdFlags::CLOEXEC);
        }
        let child = child?;
        i32::try_from(child.id()).map_err(|_| refused("the sentry's PID is out of range"))
    }

    fn start_helper(&self, start: &HelperStart<'_>) -> Result<(i32, File), Error> {
        let (r, w) = pipe_cloexec()?;
        rustix::io::fcntl_setfd(&w, FdFlags::empty())
            .io_context(|| "make a descriptor inheritable".to_owned())?;
        let mut command = Command::new(start.program);
        command
            .args(&start.before)
            .arg("--ready-fd")
            .arg(w.as_raw_fd().to_string())
            .args(&start.after)
            .env_clear();
        if start.null_stdio {
            command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        }
        #[cfg(target_os = "linux")]
        if let Some(userns) = start.userns {
            crate::sys::join_userns_before_exec(&mut command, userns.as_raw_fd());
        }
        #[cfg(not(target_os = "linux"))]
        if start.userns.is_some() {
            return Err(not_linux("a user namespace"));
        }
        let child = command
            .spawn()
            .io_context(|| format!("start {}", start.program.display()))?;
        drop(w);
        let pid = i32::try_from(child.id()).map_err(|_| refused("a PID is out of range"))?;
        Ok((pid, File::from(r)))
    }

    fn run_dump(&self, program: &Path, args: &[String]) -> Result<i32, Error> {
        let status = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .status()
            .io_context(|| format!("start {}", program.display()))?;
        Ok(status.code().unwrap_or(1))
    }
}

/// Opens a pseudo-terminal: the master `O_RDWR | O_NOCTTY | O_CLOEXEC`, granted and unlocked, the
/// slave opened the same way, made raw, and sized when a size is given.
pub fn open_pty(size: Option<TerminalSize>) -> Result<Console, Error> {
    use rustix::pty::OpenptFlags;
    let what = || "open a console".to_owned();
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
    let master = rustix::pty::openpt(flags).io_context(what)?;
    rustix::io::fcntl_setfd(&master, FdFlags::CLOEXEC).io_context(what)?;
    rustix::pty::grantpt(&master).io_context(what)?;
    rustix::pty::unlockpt(&master).io_context(what)?;
    let name = rustix::pty::ptsname(&master, Vec::new()).io_context(what)?;
    let slave = rustix::fs::open(
        name.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .io_context(what)?;
    let mut termios = rustix::termios::tcgetattr(&slave).io_context(what)?;
    termios.make_raw();
    rustix::termios::tcsetattr(&slave, rustix::termios::OptionalActions::Now, &termios)
        .io_context(what)?;
    if let Some(size) = size {
        set_size(slave.as_fd(), size)?;
    }
    Ok(Console { master, slave })
}

/// A pipe whose two ends are close-on-exec.
pub fn pipe_cloexec() -> Result<(OwnedFd, OwnedFd), Error> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let pair = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)
        .io_context(|| "pipe".to_owned())?;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let pair = {
        let pair = rustix::pipe::pipe().io_context(|| "pipe".to_owned())?;
        for fd in [&pair.0, &pair.1] {
            rustix::io::fcntl_setfd(fd, FdFlags::CLOEXEC).io_context(|| "pipe".to_owned())?;
        }
        pair
    };
    Ok(pair)
}

/// Sets a terminal's size.
pub fn set_size(fd: BorrowedFd<'_>, size: TerminalSize) -> Result<(), Error> {
    let winsize = rustix::termios::Winsize {
        ws_row: size.rows,
        ws_col: size.columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    rustix::termios::tcsetwinsize(fd, winsize).io_context(|| "size the console".to_owned())
}

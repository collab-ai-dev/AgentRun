//! Starting one child from what was made ready for it.
//!
//! Everything a child reads before it runs its program is made before the child exists. On Linux
//! the child then shares the agent's memory until it runs the program (`CLONE_VM`, `CLONE_VFORK`):
//! nothing of the agent is copied and none of its pages is write-protected, whoever the child
//! runs as. So the child makes system calls only. It allocates nothing and takes no lock, which
//! another thread of the agent may hold, and it runs on a stack of its own. The thread that starts
//! it waits until the program runs or the child gave up; the agent's other threads run on. Why a
//! child gave up stands in the shared memory.
//!
//! A child that takes a user's IDs is that user's process while it still shares the agent's memory.
//! The user can end it, and cannot look into it: the change of IDs makes the memory one that only
//! a process with `CAP_SYS_PTRACE` may trace or read.

use std::ffi::CString;
use std::io::{Error, Result};
use std::os::fd::OwnedFd;

use crate::confine::Confine;

/// Where a program named without a path is looked for, in an environment without a `PATH`.
const DEFAULT_PATH: &str = "/usr/local/bin:/bin:/usr/bin";

/// What a child that could not enter its command's cgroup answers: only a number comes back from
/// it, and no step of a start fails with this one.
pub(crate) const NOT_ENTERED: i32 = libc::EOWNERDEAD;

/// The IDs a child takes, as the kernel's types.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) struct Ids {
    pub uid: rustix::process::Uid,
    pub gid: rustix::process::Gid,
    pub groups: Vec<rustix::process::Gid>,
}

/// What a child does before it runs its program.
pub(crate) struct Hook {
    /// The file through which the child enters its command's cgroup.
    pub door: Option<OwnedFd>,
    /// A child that cannot enter does not run.
    pub must_enter: bool,
    /// A session of its own with its input as its terminal, else a process group of its own.
    pub pty: bool,
    pub oom_score_adj: Option<Vec<u8>>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub ids: Option<Ids>,
    /// What the child gives up around its change of IDs.
    pub confine: Confine,
}

impl Hook {
    /// Runs in the child, its input and its directory in place: system calls only.
    fn run(&self) -> Result<()> {
        if let Some(door) = &self.door {
            let entered = rustix::io::write(door, b"0");
            if self.must_enter && entered.is_err() {
                return Err(Error::from_raw_os_error(NOT_ENTERED));
            }
        }
        if self.pty {
            rustix::process::setsid()?;
            rustix::process::ioctl_tiocsctty(rustix::stdio::stdin())?;
        } else {
            rustix::process::setpgid(None, None)?;
        }
        if let Some(value) = &self.oom_score_adj {
            let fd = rustix::fs::open(
                c"/proc/self/oom_score_adj",
                rustix::fs::OFlags::WRONLY | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
            )?;
            rustix::io::write(&fd, value)?;
        }
        #[cfg(target_os = "linux")]
        self.confine.before_ids()?;
        #[cfg(target_os = "linux")]
        if let Some(ids) = &self.ids {
            // The groups are set before the IDs drop the right to change them. The calling thread
            // is the whole process.
            rustix::thread::set_thread_groups(&ids.groups)?;
            rustix::thread::set_thread_res_gid(ids.gid, ids.gid, ids.gid)?;
            rustix::thread::set_thread_res_uid(ids.uid, ids.uid, ids.uid)?;
        }
        #[cfg(target_os = "linux")]
        self.confine.after_ids()?;
        #[cfg(not(target_os = "linux"))]
        if self.confine != Confine::Free {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        Ok(())
    }
}

/// A child to start.
pub(crate) struct Launch {
    /// The program as it was named, which is the name it sees, and its arguments.
    pub argv: Vec<String>,
    /// The whole of its environment, each name once.
    pub environment: Vec<(String, String)>,
    pub directory: String,
    /// Its input, its output and its errors.
    pub stdio: [OwnedFd; 3],
    /// What the program gets beside them, each under its own number.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub kept: Vec<OwnedFd>,
    pub hook: Hook,
}

impl Launch {
    /// The files that may be the program, in the order that the child tries them: as its user and
    /// from its directory.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn programs(&self) -> Vec<String> {
        let name = self.argv.first().map_or("", String::as_str);
        if name.is_empty() || name.contains('/') {
            return vec![name.to_owned()];
        }
        let path = (self.environment.iter())
            .find(|(held, _)| held == "PATH")
            .map_or(DEFAULT_PATH, |(_, path)| path);
        path.split(':')
            .map(|dir| match dir {
                "" => name.to_owned(),
                dir => format!("{dir}/{name}"),
            })
            .collect()
    }
}

/// `texts` as the kernel reads them.
fn strings(texts: impl IntoIterator<Item = String>) -> Result<Vec<CString>> {
    (texts.into_iter())
        .map(|text| CString::new(text).map_err(Error::from))
        .collect()
}

#[cfg(target_os = "linux")]
pub(crate) use linux::{Child, start};

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::io::{Error, Result};
    use std::mem::MaybeUninit;
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::ptr;
    use std::sync::atomic::{AtomicI32, Ordering};

    use super::{Hook, Launch, strings};

    /// The child's stack: a few frames, those of a build without optimization too.
    const STACK_BYTES: usize = 64 << 10;

    /// A child that was started and not reaped.
    #[derive(Debug)]
    pub(crate) struct Child {
        pid: rustix::process::Pid,
    }

    impl Child {
        pub fn id(&self) -> u32 {
            self.pid.as_raw_nonzero().get().unsigned_abs()
        }

        /// Waits for its end and takes its status.
        pub fn wait(&mut self) -> Result<()> {
            use rustix::process::{WaitId, WaitIdOptions, waitid};
            rustix::io::retry_on_intr(|| waitid(WaitId::Pid(self.pid), WaitIdOptions::EXITED))?;
            Ok(())
        }
    }

    /// What the child reads, all of it made before it exists.
    struct Ready<'a> {
        programs: &'a [CString],
        /// Ends with a null pointer, and so does `environment`.
        argv: *const *const c_char,
        environment: *const *const c_char,
        directory: &'a CString,
        stdio: &'a [OwnedFd; 3],
        kept: &'a [OwnedFd],
        hook: &'a Hook,
        /// Why the child gave up, as an OS error; 0 until then.
        failed: AtomicI32,
    }

    /// The addresses of `texts`, and the null pointer that ends them.
    fn addresses(texts: &[CString]) -> Vec<*const c_char> {
        (texts.iter().map(|text| text.as_ptr()))
            .chain([ptr::null()])
            .collect()
    }

    /// Starts `launch` as a child of the calling thread; answers it with its pidfd. An error is the
    /// child's own reason, and no child is left.
    #[allow(unsafe_code)]
    pub(crate) fn start(mut launch: Launch) -> Result<(Child, OwnedFd)> {
        let programs = strings(launch.programs())?;
        let argv = strings(std::mem::take(&mut launch.argv))?;
        let environment = strings(
            std::mem::take(&mut launch.environment)
                .into_iter()
                .map(|(name, value)| format!("{name}={value}")),
        )?;
        let directory = CString::new(std::mem::take(&mut launch.directory))?;
        // The child puts these in the places 0, 1 and 2, none of which may be one of them.
        let [input, output, errors] = launch.stdio;
        let stdio = [above(input)?, above(output)?, above(errors)?];
        let (argv_at, environment_at) = (addresses(&argv), addresses(&environment));
        let ready = Ready {
            programs: &programs,
            argv: argv_at.as_ptr(),
            environment: environment_at.as_ptr(),
            directory: &directory,
            stdio: &stdio,
            kept: &launch.kept,
            hook: &launch.hook,
            failed: AtomicI32::new(0),
        };
        let mut stack: Vec<MaybeUninit<u8>> = Vec::with_capacity(STACK_BYTES);
        // A stack grows down from an address of 16 bytes' alignment.
        let end = stack.as_mut_ptr().wrapping_add(STACK_BYTES);
        let end = end.wrapping_sub(end.addr() % 16);
        let mut pidfd: c_int = -1;
        let flags = libc::CLONE_VM | libc::CLONE_VFORK | libc::CLONE_PIDFD | libc::SIGCHLD;
        let signals = Masked::all();
        // SAFETY: `end` is the end of `STACK_BYTES` bytes that nothing else uses, and `ready`, what
        // it points to and the stack outlive the child's use of them: with `CLONE_VFORK` this call
        // comes back only once the child runs a program of its own memory, or ended. The child
        // makes system calls only and writes nothing of the agent's but `ready.failed` and this
        // thread's `errno`. No signal handler of the agent runs in it: every signal waits until
        // the child has none left. `pidfd` is where the kernel writes the descriptor.
        let pid = unsafe {
            libc::clone(
                child,
                end.cast(),
                flags,
                (&raw const ready).cast_mut().cast(),
                &raw mut pidfd,
            )
        };
        let cloned = match pid {
            -1 => Err(Error::last_os_error()),
            pid => rustix::process::Pid::from_raw(pid)
                .ok_or_else(|| Error::from(std::io::ErrorKind::InvalidData)),
        };
        drop(signals);
        let mut born = Child { pid: cloned? };
        // SAFETY: the kernel made this descriptor for the clone that succeeded; nothing else has it.
        let pidfd = unsafe { OwnedFd::from_raw_fd(pidfd) };
        match ready.failed.load(Ordering::Acquire) {
            0 => Ok((born, pidfd)),
            reason => {
                // It ended by itself; what it said counts, whoever took its status.
                let _ = born.wait();
                Err(Error::from_raw_os_error(reason))
            }
        }
    }

    /// `fd`, or a copy of it, above the places of a process's input, output and errors.
    fn above(fd: OwnedFd) -> Result<OwnedFd> {
        if fd.as_raw_fd() > 2 {
            return Ok(fd);
        }
        Ok(rustix::io::fcntl_dupfd_cloexec(&fd, 3)?)
    }

    /// The calling thread takes no signal until this is dropped.
    struct Masked(libc::sigset_t);

    impl Masked {
        #[allow(unsafe_code)]
        fn all() -> Masked {
            // SAFETY: both sets are valid for what these calls write, and a set of zeros is one.
            unsafe {
                let mut every: libc::sigset_t = std::mem::zeroed();
                let mut before: libc::sigset_t = std::mem::zeroed();
                libc::sigfillset(&raw mut every);
                libc::pthread_sigmask(libc::SIG_SETMASK, &raw const every, &raw mut before);
                Masked(before)
            }
        }
    }

    impl Drop for Masked {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: the set is the one that the kernel gave for this thread.
            unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &raw const self.0, ptr::null_mut()) };
        }
    }

    /// The child: what it returns is the status it ends with where no program ran.
    #[allow(unsafe_code)]
    extern "C" fn child(ready: *mut c_void) -> c_int {
        // SAFETY: the address of the `Ready` of the thread that waits for this child.
        let ready = unsafe { &*ready.cast::<Ready<'_>>() };
        let reason = match ready.prepare() {
            Ok(()) => ready.run(),
            Err(error) => error.raw_os_error().unwrap_or(libc::EIO),
        };
        ready.failed.store(reason, Ordering::Release);
        127
    }

    impl Ready<'_> {
        /// Puts the process in order for its program.
        fn prepare(&self) -> Result<()> {
            let [input, output, errors] = self.stdio;
            rustix::stdio::dup2_stdin(input)?;
            rustix::stdio::dup2_stdout(output)?;
            rustix::stdio::dup2_stderr(errors)?;
            // The child has descriptors of its own, so the agent's stay as they are.
            for kept in self.kept {
                rustix::io::fcntl_setfd(kept, rustix::io::FdFlags::empty())?;
            }
            rustix::process::chdir(self.directory)?;
            self.hook.run()?;
            take_signals_again();
            Ok(())
        }

        /// Runs the program: the first of the files that the kernel takes. Answers why none was.
        #[allow(unsafe_code)]
        fn run(&self) -> i32 {
            let mut reason = libc::ENOENT;
            for program in self.programs {
                // SAFETY: each address is that of a text or a list of texts that ends as the call
                // expects it, all of which the waiting thread keeps.
                unsafe { libc::execve(program.as_ptr(), self.argv, self.environment) };
                match Error::last_os_error().raw_os_error() {
                    Some(libc::ENOENT | libc::ENOTDIR) => {}
                    Some(libc::EACCES) => reason = libc::EACCES,
                    Some(other) => return other,
                    None => return libc::EIO,
                }
            }
            reason
        }
    }

    /// Gives every signal that the agent handles its default, and the broken pipe's, which the
    /// agent ignores; then lets signals come. A handler would run on the agent's memory.
    #[allow(unsafe_code)]
    fn take_signals_again() {
        // SAFETY: the sets and actions are valid for what these calls read and write, and zeros are
        // the default action with an empty set. The handlers are this process's own copy.
        unsafe {
            for signal in 1..=64 {
                // The agent has no handler of an abort, and a C library locks its action.
                if signal == libc::SIGABRT {
                    continue;
                }
                let mut action: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, ptr::null(), &raw mut action) != 0 {
                    continue;
                }
                let is_handled = ![libc::SIG_DFL, libc::SIG_IGN].contains(&action.sa_sigaction);
                if is_handled || signal == libc::SIGPIPE {
                    let default: libc::sigaction = std::mem::zeroed();
                    libc::sigaction(signal, &raw const default, ptr::null_mut());
                }
            }
            let none: libc::sigset_t = std::mem::zeroed();
            libc::pthread_sigmask(libc::SIG_SETMASK, &raw const none, ptr::null_mut());
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) use elsewhere::{Child, start};

/// Another system's child is a fork of the process: no guest of AgentRun runs this agent there.
#[cfg(not(target_os = "linux"))]
mod elsewhere {
    use std::io::{Error, Result};
    use std::os::unix::process::CommandExt as _;
    use std::process::{Command, Stdio};

    use super::{Launch, strings};

    pub(crate) use std::process::Child;

    /// Starts `launch`; answers the child.
    #[allow(unsafe_code)]
    pub(crate) fn start(launch: Launch) -> Result<(Child, ())> {
        // What holds a null byte is refused before a child exists, as on Linux.
        strings(launch.argv.iter().cloned())?;
        let (Some(program), arguments) = (launch.argv.first(), launch.argv.get(1..)) else {
            return Err(Error::from_raw_os_error(libc::ENOENT));
        };
        let mut command = Command::new(program);
        command
            .args(arguments.unwrap_or_default())
            .env_clear()
            .envs(launch.environment)
            .current_dir(&launch.directory);
        let [input, output, errors] = launch.stdio;
        command
            .stdin(Stdio::from(input))
            .stdout(Stdio::from(output))
            .stderr(Stdio::from(errors));
        let hook = launch.hook;
        // SAFETY: the hook runs in the forked child before its program. It makes system calls
        // only, on data made before the fork, takes no lock and allocates nothing.
        unsafe { command.pre_exec(move || hook.run()) };
        Ok((command.spawn()?, ()))
    }
}

#[cfg(test)]
#[path = "launch.test.rs"]
mod tests;

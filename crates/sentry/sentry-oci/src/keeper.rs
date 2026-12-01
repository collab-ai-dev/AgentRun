//! `__keeper`: a pod's sandbox container runs no sentry and no program of its image. The keeper
//! holds the pod's namespaces: it blocks `SIGTERM`, `SIGINT` and `SIGCHLD`, writes `ok`, and waits
//! on them: `SIGTERM` or `SIGINT` ends it with 0, `SIGCHLD` reaps every ended child. Any other
//! signal takes its default action.

use std::os::fd::{FromRawFd as _, OwnedFd};

use rustix::process::WaitOptions;

use crate::error::{Error, IoContext};
use crate::sys;

/// Runs the keeper; answers its exit status.
pub fn run(ready_fd: Option<i32>) -> Result<i32, Error> {
    let signals = [libc::SIGTERM, libc::SIGINT, libc::SIGCHLD];
    sys::block(&signals).io_context(|| "block the keeper's signals".to_owned())?;
    if let Some(fd) = ready_fd {
        #[allow(unsafe_code)]
        // SAFETY: the runtime that started the keeper passed this descriptor open for it alone.
        let ready = unsafe { OwnedFd::from_raw_fd(fd) };
        rustix::io::write(&ready, b"ok\n").io_context(|| "report ready".to_owned())?;
    }
    loop {
        match sys::wait(&signals).io_context(|| "wait for a signal".to_owned())? {
            libc::SIGCHLD => while let Ok(Some(_)) = rustix::process::wait(WaitOptions::NOHANG) {},
            _ => return Ok(0),
        }
    }
}

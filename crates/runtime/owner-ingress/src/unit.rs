//! What the network process asks of the service manager whose unit it runs in.

use std::io;
use std::os::fd::BorrowedFd;
use std::time::{Duration, Instant};

/// The unit of the process. Each call returns once the service manager has heard it, or after a
/// bound: what comes next relies on it.
pub trait Unit: Send + Sync + 'static {
    /// The unit's main process is `pid` from here on, and it serves.
    fn main_process(&self, pid: u32);

    /// The unit keeps `fd` across a restart, under `name`.
    fn keep(&self, name: &str, fd: BorrowedFd<'_>);

    /// The unit closes what it keeps under `name`, perhaps a moment after this returns
    /// ([`bind_once_closed`]).
    fn forget(&self, name: &str);
}

/// How long a bind waits for a listener that the unit was told to forget.
const CLOSED_WITHIN: Duration = Duration::from_secs(2);

/// The listener of `bind`, tried again for a moment while its address is in use: the service
/// manager closes what it forgets beside its other work.
pub fn bind_once_closed<L>(bind: impl Fn() -> io::Result<L>) -> io::Result<L> {
    let until = Instant::now() + CLOSED_WITHIN;
    loop {
        match bind() {
            Err(error) if error.kind() == io::ErrorKind::AddrInUse && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(10));
            }
            bound => return bound,
        }
    }
}

/// A process that no service manager runs.
impl Unit for () {
    fn main_process(&self, _pid: u32) {}

    fn keep(&self, _name: &str, _fd: BorrowedFd<'_>) {}

    fn forget(&self, _name: &str) {}
}

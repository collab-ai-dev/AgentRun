//! The process's open descriptors: enough of them before it serves, one kept back for the moment
//! there are none, and how many are open.

use std::fs::File;
use std::io;
use std::time::Duration;

use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use snafu::ensure;
use tokio_util::sync::CancellationToken;

use crate::error::{DescriptorsSnafu, IngressError};
use crate::metrics::{DescriptorKind, METRICS};

/// What the process opens beside the sockets of clients and owners: its listeners, the calls to
/// the API servers, idle connections to owners, files.
const BESIDE: u64 = 1_024;

/// How often the open descriptors are counted.
const COUNT_PERIOD: Duration = Duration::from_secs(15);

/// The descriptors a replica of these bounds may need: each relay has a socket of its own to a
/// cleartext owner beside its client's.
pub fn descriptors_needed(client_connections: usize, relays: usize) -> u64 {
    u64::try_from(client_connections.saturating_add(relays)).unwrap_or(u64::MAX / 2) + BESIDE
}

/// Refuses where the process cannot have `need` descriptors; reads the limit and changes nothing.
pub fn check_descriptors(need: u64) -> Result<(), IngressError> {
    let hard = getrlimit(Resource::Nofile).maximum;
    ensure!(
        hard.is_none_or(|hard| hard >= need),
        DescriptorsSnafu {
            need,
            hard: hard.unwrap_or(u64::MAX),
        }
    );
    Ok(())
}

/// Raises the process's limit so that it may open `need` descriptors, as far as the system lets
/// it: up to the hard limit where that is one, else to `need`.
pub fn raise_descriptors(need: u64) -> Result<(), IngressError> {
    check_descriptors(need)?;
    let limit = getrlimit(Resource::Nofile);
    let wanted = limit.maximum.unwrap_or(need);
    if limit.current.is_some_and(|current| current < wanted) {
        let raise = |current| {
            setrlimit(
                Resource::Nofile,
                Rlimit {
                    current: Some(current),
                    maximum: limit.maximum,
                },
            )
        };
        // A system may have a bound of its own below the hard limit.
        if raise(wanted).or_else(|_| raise(need)).is_err() {
            return DescriptorsSnafu {
                need,
                hard: limit.current.unwrap_or(0),
            }
            .fail();
        }
    }
    let limit = getrlimit(Resource::Nofile).current.unwrap_or(u64::MAX);
    METRICS
        .descriptors
        .with(DescriptorKind::Limit)
        .set(i64::try_from(limit).unwrap_or(i64::MAX));
    Ok(())
}

/// A descriptor kept back. When none is left, `accept` fails and the backlog stands: this one
/// closed lets one connection in, which is closed at once, so its client hears of it.
#[derive(Debug)]
pub(crate) struct Spare(Option<File>);

impl Spare {
    pub(crate) fn new() -> Self {
        Spare(File::open("/dev/null").ok())
    }

    /// Whether `error` says that no descriptor is left.
    pub(crate) fn is_needed(error: &io::Error) -> bool {
        matches!(
            error
                .raw_os_error()
                .map(rustix::io::Errno::from_raw_os_error),
            Some(rustix::io::Errno::MFILE | rustix::io::Errno::NFILE)
        )
    }

    /// Gives the descriptor up for one `accept`, whose connection is closed at once.
    pub(crate) async fn shed(&mut self, listener: &tokio::net::TcpListener) {
        self.0 = None;
        if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_millis(50), listener.accept()).await
        {
            METRICS.shed_connections_total.inc();
        }
        self.0 = File::open("/dev/null").ok();
    }
}

fn open_descriptors() -> io::Result<usize> {
    let directory = if cfg!(target_os = "linux") {
        "/proc/self/fd"
    } else {
        "/dev/fd"
    };
    // The one that reads the directory is no longer open.
    Ok(std::fs::read_dir(directory)?.count().saturating_sub(1))
}

/// Counts the open descriptors until `stop`.
pub async fn count_descriptors(stop: CancellationToken) {
    loop {
        if let Ok(Ok(open)) = tokio::task::spawn_blocking(open_descriptors).await {
            METRICS
                .descriptors
                .with(DescriptorKind::Open)
                .set(i64::try_from(open).unwrap_or(i64::MAX));
        }
        tokio::select! {
            () = tokio::time::sleep(COUNT_PERIOD) => {}
            () = stop.cancelled() => return,
        }
    }
}

#[cfg(test)]
#[path = "descriptors.test.rs"]
mod tests;

//! Which disk a device is: what the kernel tells of it in sysfs, read with no open of the block
//! device. An open of a device whose server died waits for the dead server's last close, which
//! waits for a read that only the device's next server answers.

use std::io;
use std::os::fd::AsFd;
use std::time::Duration;

use agentrun_block_sys::BlockIdentity;
use snafu::ResultExt;

use crate::error::{BlockSnafu, IoSnafu, Result, SettingsSnafu};
use crate::served::DeviceNodes;
use crate::shape::SECTOR;

/// The block layer's own timeout of a request, where a device states none.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// What a recovery waits past the device's request timeout.
pub const RECOVERY_QUIESCE_MARGIN: Duration = Duration::from_secs(10);

/// A disk of the kernel's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskIdentity {
    /// Its sequence number. The kernel gives no two disks of one boot the same, also where they
    /// have the same device ID one after the other.
    pub sequence: u64,
    /// Its bytes.
    pub bytes: u64,
}

/// The number that `path` holds; none where there is no such file.
fn number(path: &str) -> Result<Option<u64>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                || error.raw_os_error() == Some(rustix::io::Errno::NODEV.raw_os_error()) =>
        {
            return Ok(None);
        }
        Err(error) => {
            return Err(error).context(IoSnafu {
                op: format!("read {path}"),
            });
        }
    };
    text.trim().parse().map(Some).map_err(|_| {
        SettingsSnafu {
            reason: format!("{path} holds `{}`", text.trim()),
        }
        .build()
    })
}

/// The disk of device `dev_id`; none where the device has no disk: it was added and never
/// started, or it is stopped.
pub fn disk_identity(nodes: &dyn DeviceNodes, dev_id: u32) -> Result<Option<DiskIdentity>> {
    let Some(sequence) = number(&nodes.sequence_file(dev_id))? else {
        return Ok(None);
    };
    let Some(sectors) = number(&nodes.size_file(dev_id))? else {
        return Ok(None);
    };
    Ok(Some(DiskIdentity {
        sequence,
        bytes: sectors.saturating_mul(SECTOR),
    }))
}

/// The sequence number of the disk that `device` is open on, as the descriptor itself tells it: the
/// path it was opened by may lead to another disk by now.
pub fn opened_sequence(device: &impl AsFd) -> Result<u64> {
    let identity = BlockIdentity::read(device).context(BlockSnafu)?;
    Ok(identity.disk_sequence)
}

/// The requests in flight on block device `dev_id`; 0 where it is gone.
pub fn in_flight(dev_id: u32) -> u64 {
    let path = format!("/sys/block/ublkb{dev_id}/inflight");
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let counts = text.split_whitespace();
    counts.filter_map(|n| n.parse::<u64>().ok()).sum()
}

/// How long a recovery of device `dev_id` waits for the driver to notice that its server died.
/// The driver learns of it at once where it holds a fetch of the device. Where every tag of a
/// queue was being served it holds none, and learns of it from the block layer's timeout of the
/// oldest request.
pub fn quiesce_wait(nodes: &dyn DeviceNodes, dev_id: u32) -> Duration {
    let stated = number(&nodes.timeout_file(dev_id)).ok().flatten();
    stated.map_or(REQUEST_TIMEOUT, Duration::from_millis) + RECOVERY_QUIESCE_MARGIN
}

#[cfg(test)]
#[path = "identity.test.rs"]
mod tests;

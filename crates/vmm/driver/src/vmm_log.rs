//! The VMM log: `vms/<id>/vmm.log`, the VMM's standard descriptors being `/dev/null`.
//!
//! The node reads the last 8 KiB on two paths, a start or restore it abandons and a kill that
//! finds the VMM exited other than by the driver's own `SIGKILL`, and logs it in one warning
//! with control characters replaced.
//! The log goes with the VM's run directory.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

/// The file name of the VMM log in a run directory.
pub const VMM_LOG_FILE: &str = "vmm.log";

/// How much of the log's end the node reads.
pub const LOG_TAIL_BYTES: u64 = 8 << 10;

/// Reads up to `max` bytes of a file's end as text: invalid UTF-8 replaced, and each control
/// character a space, so the tail fits one log line. A missing file reads as empty.
pub fn read_tail(path: &Path, max: u64) -> io::Result<String> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(error) => return Err(error),
    };
    let len = file.metadata()?.len();
    let start = len.saturating_sub(max);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity(usize::try_from(len - start).unwrap_or(0));
    file.take(max).read_to_end(&mut bytes)?;
    Ok(sanitize(&String::from_utf8_lossy(&bytes)))
}

/// Replaces each control character with a space.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Logs the end of a VMM's log in one warning: why the node read it, and the text.
pub fn warn_tail(backend_id: &str, why: &str, log: &Path) {
    match read_tail(log, LOG_TAIL_BYTES) {
        Ok(tail) => tracing::warn!(backend_id, why, log = %tail, "the VMM's log"),
        Err(error) => tracing::warn!(backend_id, why, %error, "the VMM's log cannot be read"),
    }
}

#[cfg(test)]
#[path = "vmm_log.test.rs"]
mod tests;

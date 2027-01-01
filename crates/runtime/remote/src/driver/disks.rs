//! Shared disk bases: one read-only device for each source's disk chain and device shape, which
//! every execution whose root backing serves that chain from that source joins. A burst of
//! restores of one checkpoint adds and starts one device, decodes the chain once, and fills one
//! page cache.
//!
//! - **The key** is [`disk_key`]: the source is in it, so a start of another source founds its own
//!   base, reads under its own grants and records its own first reads; the founder's grants,
//!   tenant and checkpoint are not, so every checkpoint of one source over one chain shares it.
//! - **The founder** opens the chain and brings the device up; a joiner opens nothing. A
//!   replacement's first reopen takes the device back by its record; later reopens join it.
//! - **The read record** is the device's: what all its members read first, since the page cache
//!   answers a member's read of a block another read first. Any member's flush publishes it as
//!   `worker.reads`, so the cut of one that joined carries it too, its founder gone or not.
//! - **A failed base** ends every member through the shared device's end; the last member's
//!   close deletes it.

use agentrun_ublk::DeviceShape;
use sha2::{Digest, Sha256};

/// The key of the shared base serving `source`'s disk chain whose canonical text is `manifest`,
/// read under `read_admission`, as a device of `shape`: the first 16 bytes, in lowercase hex, of a
/// SHA-256 over `disk`, the JSON of the source, the chain text and the admission, then the queue
/// count, the queue depth and the largest request, each little-endian.
pub fn disk_key(
    source: &str,
    manifest: &str,
    read_admission: Option<&serde_json::Value>,
    shape: DeviceShape,
) -> String {
    let mut hash = Sha256::new();
    hash.update(b"disk");
    hash.update(serde_json::to_vec(&(source, manifest, read_admission)).unwrap_or_default());
    hash.update(shape.queues.to_le_bytes());
    hash.update(shape.queue_depth.to_le_bytes());
    hash.update(shape.max_io_bytes.to_le_bytes());
    hash.finalize()
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
#[path = "disks.test.rs"]
mod tests;

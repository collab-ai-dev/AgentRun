//! The boot snapshot file: the store's answers a replica starts from while the store is away.
//!
//! The file is one line of JSON that describes it, then its body. The line holds the format, when
//! it was written, by whom, and the SHA-256 of the body. A file of another format, one that was
//! cut or edited, one that somebody else may write, and one larger than [`MAX_BYTES`] is refused
//! with the reason: it decides whom the replica admits.

use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_internal_api::boundary::from_value;
use agentrun_internal_api::models as internal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{ApiError, Result};
use crate::registry::ReadStart;

/// The format this build writes and reads.
const FORMAT: u32 = 2;

/// The largest file read.
pub const MAX_BYTES: u64 = 64 << 20;

/// The store's answers a replica holds.
#[derive(Clone, Debug, PartialEq)]
pub struct BootSnapshot {
    /// The registered tenants.
    pub tenants: Vec<internal::TenantRecord>,
    /// The policy snapshot.
    pub policies: internal::TenantPolicySnapshot,
    /// The node registry.
    pub nodes: internal::NodeRegistrySnapshot,
    /// When the read of the node registry began: a sandbox ID older than this was made by a node
    /// the registry names, or by one that left.
    pub nodes_read: ReadStart,
    /// The tools releases, where the store has answered them.
    pub tools: Option<internal::ToolsReleases>,
    /// What is known of the network policies that the tenants' policies name as their ceilings.
    pub ceilings: Vec<internal::NetworkPolicyMetadata>,
}

/// A boot snapshot read from its file.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptSnapshot {
    /// What the file holds.
    pub snapshot: BootSnapshot,
    /// When it was written, in Unix milliseconds.
    pub written_at_ms: u64,
}

impl KeptSnapshot {
    /// How old the file is at `now_ms`.
    pub fn age(&self, now_ms: u64) -> Duration {
        Duration::from_millis(now_ms.saturating_sub(self.written_at_ms))
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: u32,
    written_at_ms: u64,
    replica_id: String,
    policy_revision: u64,
    node_revision: u64,
    body_sha256: String,
}

/// Which format a file names, whatever else its first line holds.
#[derive(Debug, Deserialize)]
struct Format {
    format: u32,
}

#[derive(Debug, Serialize)]
struct Body<'a> {
    tenants: &'a [internal::TenantRecord],
    policies: &'a internal::TenantPolicySnapshot,
    nodes: &'a internal::NodeRegistrySnapshot,
    nodes_read_at_ms: u64,
    tools: &'a Option<internal::ToolsReleases>,
    ceilings: &'a [internal::NetworkPolicyMetadata],
}

/// A body before its models are checked.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBody {
    tenants: Vec<Value>,
    policies: Value,
    nodes: Value,
    nodes_read_at_ms: u64,
    tools: Option<Value>,
    ceilings: Vec<Value>,
}

/// Removes a file that did not take its final name.
struct Temporary(Option<PathBuf>);

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The SHA-256 of `bytes` in hexadecimal digits.
pub(crate) fn hex_sha256(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Writes a file of a header line and a body at `path`: a new file only its owner reads, renamed
/// over the old one. It is not synced to the disk; a file a power cut tears is refused by its
/// digest, and costs what a missing one costs.
pub(crate) fn replace_file(path: &Path, header: &[u8], body: &[u8]) -> Result<()> {
    let file_error = |error| ApiError::File {
        what: path.display().to_string(),
        error,
        location: snafu::location!(),
    };
    // A replica that cannot write here would start all the same, and not again without the store.
    if let Some(parent) = path.parent() {
        let mut made = std::fs::DirBuilder::new();
        made.recursive(true).mode(0o700);
        made.create(parent).map_err(file_error)?;
    }
    // Its own name in the same directory: another replica on the host, or the process this one
    // follows, may be writing its own at this moment.
    let unique = agentrun_identity::Uuid::now_v7();
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{unique}.tmp"));
    let at = path.with_file_name(name);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&at)
        .map_err(file_error)?;
    let mut temporary = Temporary(Some(at.clone()));
    for part in [header, b"\n", body] {
        file.write_all(part).map_err(file_error)?;
    }
    std::fs::rename(&at, path).map_err(file_error)?;
    temporary.0 = None;
    Ok(())
}

/// The bytes of the file at `path`, `None` where there is none. A file that is larger than `max`,
/// that is not a regular one, or that another user owns or may write is refused: what a replica
/// starts from decides whom it serves. `what` names the file in a refusal.
pub(crate) fn read_own_file(path: &Path, what: &str, max: u64) -> Result<Option<Vec<u8>>> {
    let refuse = |why: String| ApiError::config(format!("{what} {}: {why}", path.display()));
    let file_error = |error| ApiError::File {
        what: path.display().to_string(),
        error,
        location: snafu::location!(),
    };
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(file_error(error)),
    };
    let metadata = file.metadata().map_err(file_error)?;
    if !metadata.is_file() {
        return Err(refuse("it is not a regular file".to_owned()));
    }
    if metadata.uid() != rustix::process::geteuid().as_raw() || metadata.mode() & 0o022 != 0 {
        return Err(refuse(format!(
            "another user owns or may write it (owner {}, mode {:o})",
            metadata.uid(),
            metadata.mode() & 0o777
        )));
    }
    let mut bytes = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(file_error)?;
    if bytes.len() as u64 > max {
        return Err(refuse(format!("it is larger than {max} bytes")));
    }
    Ok(Some(bytes))
}

impl BootSnapshot {
    /// Writes the snapshot to `path`, in place of the one there.
    pub fn write(&self, path: &Path, replica_id: &str, now_ms: u64) -> Result<()> {
        let encode = |error| ApiError::Encode {
            what: "boot snapshot",
            error,
            location: snafu::location!(),
        };
        let body = serde_json::to_vec(&Body {
            tenants: &self.tenants,
            policies: &self.policies,
            nodes: &self.nodes,
            nodes_read_at_ms: self.nodes_read.unix_ms,
            tools: &self.tools,
            ceilings: &self.ceilings,
        })
        .map_err(encode)?;
        let header = serde_json::to_vec(&Header {
            format: FORMAT,
            written_at_ms: now_ms,
            replica_id: replica_id.to_owned(),
            policy_revision: self.policies.revision,
            node_revision: self.nodes.revision,
            body_sha256: hex_sha256(&body),
        })
        .map_err(encode)?;
        replace_file(path, &header, &body)
    }

    /// Reads the snapshot at `path`; `None` when there is no file.
    pub fn read(path: &Path) -> Result<Option<KeptSnapshot>> {
        let refuse =
            |why: String| ApiError::config(format!("the boot snapshot {}: {why}", path.display()));
        let Some(bytes) = read_own_file(path, "the boot snapshot", MAX_BYTES)? else {
            return Ok(None);
        };
        let split = bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or_else(|| refuse("it has no header line".to_owned()))?;
        let (header, body) = (&bytes[..split], &bytes[split + 1..]);
        let named: Format = serde_json::from_slice(header)
            .map_err(|error| refuse(format!("its header does not read: {error}")))?;
        if named.format != FORMAT {
            return Err(refuse(format!(
                "it has format {}, and this build reads {FORMAT}",
                named.format
            )));
        }
        let header: Header = serde_json::from_slice(header)
            .map_err(|error| refuse(format!("its header does not read: {error}")))?;
        if hex_sha256(body) != header.body_sha256 {
            return Err(refuse(
                "its digest does not match: it was cut or changed".to_owned(),
            ));
        }
        let wrong = |error: String| refuse(format!("its body does not read: {error}"));
        let body: RawBody = serde_json::from_slice(body).map_err(|e| wrong(e.to_string()))?;
        Ok(Some(KeptSnapshot {
            snapshot: BootSnapshot {
                tenants: body
                    .tenants
                    .into_iter()
                    .map(from_value::<internal::TenantRecord>)
                    .collect::<std::result::Result<_, _>>()
                    .map_err(|e| wrong(e.to_string()))?,
                policies: from_value(body.policies).map_err(|e| wrong(e.to_string()))?,
                nodes: from_value(body.nodes).map_err(|e| wrong(e.to_string()))?,
                nodes_read: ReadStart {
                    monotonic_ns: None,
                    unix_ms: body.nodes_read_at_ms,
                },
                tools: body
                    .tools
                    .map(from_value)
                    .transpose()
                    .map_err(|e| wrong(e.to_string()))?,
                ceilings: body
                    .ceilings
                    .into_iter()
                    .map(from_value)
                    .collect::<std::result::Result<_, _>>()
                    .map_err(|e| wrong(e.to_string()))?,
            },
            written_at_ms: header.written_at_ms,
        }))
    }
}

#[cfg(test)]
#[path = "boot.test.rs"]
mod tests;

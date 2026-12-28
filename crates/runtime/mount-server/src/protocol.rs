//! The control socket's messages: one JSON object a line each way, a request answered by one
//! response. The socket is `<dir>/control.sock` in a directory only the node's account reaches;
//! on Linux the daemon also refuses a peer of another uid.
//!
//! A session's credential crosses the socket once, in the `start` that starts its server; no
//! answer, manifest, log or error carries it back.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{InvalidSnafu, Result};

/// The protocol's version, which `hello` answers.
pub const PROTOCOL_VERSION: u32 = 1;

/// The longest line either side reads.
pub const MAX_LINE_BYTES: usize = 256 << 10;

/// The longest session ID: it names the session's files.
pub const MAX_SESSION_BYTES: usize = 96;

/// The control socket's name in the daemon's directory.
pub const CONTROL_SOCKET: &str = "control.sock";

/// A session's ID as the mount ledger names it (`prov-<hex>`): 1 to 96 of `[a-z0-9-]`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SessionName(String);

impl SessionName {
    /// Checks `text` as a session's ID.
    pub fn parse(text: &str) -> Result<Self> {
        let good = !text.is_empty()
            && text.len() <= MAX_SESSION_BYTES
            && text
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !text.starts_with('-');
        if !good {
            return InvalidSnafu {
                what: "a session ID",
                reason: "1 to 96 of [a-z0-9-], not starting with -",
            }
            .fail();
        }
        Ok(SessionName(text.to_owned()))
    }

    /// The ID's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SessionName {
    type Error = crate::MountServerError;

    fn try_from(text: String) -> Result<Self> {
        SessionName::parse(&text)
    }
}

impl From<SessionName> for String {
    fn from(name: SessionName) -> String {
        name.0
    }
}

impl fmt::Display for SessionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The store a session serves: a bucket of an S3-compatible endpoint and a prefix in it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreSpec {
    /// The store's endpoint (`https://host[:port][/base]`).
    pub endpoint: String,
    /// The signing region; absent takes `us-east-1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// The store's product: `aws` addresses a bucket by its virtual host, any other by path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// The bucket: the mount's volume.
    pub bucket: String,
    /// The prefix in the bucket: the mount's subpath, empty or ending in `/`.
    #[serde(default)]
    pub prefix: String,
}

/// A credential on its way to the daemon. Its `Debug` shows nothing of it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// A credential of this text.
    pub fn new(text: impl Into<String>) -> Self {
        Secret(text.into())
    }

    /// The text, for the store's signer alone.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

/// What starts one session's server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartSession {
    pub session: SessionName,
    /// The operation the start belongs to: a stop names it, and ends no server of another.
    pub operation: String,
    pub store: StoreSpec,
    /// Every write procedure answers `NFS3ERR_ROFS`.
    pub read_only: bool,
    /// Nobody else writes the volume while the session holds it: its store is listed once.
    #[serde(default)]
    pub exclusive: bool,
    /// The most bytes the session's cache holds of files it does not owe the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_max_bytes: Option<u64>,
    /// The mode of a file whose object says none; `0o666` where unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_mode: Option<u32>,
    /// Whether the objects of the store say the mode, the owner and the times of their files, and
    /// which are links; they do where unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_attributes: Option<bool>,
    /// The store's credential, as the node's credentials file holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Secret>,
}

/// A request to the daemon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// Who the daemon is.
    Hello,
    /// Starts a session's server, or answers the one that runs. A session the daemon knows only
    /// by its manifest (a daemon that restarted) adopts its cache and what it owes the store.
    Start(StartSession),
    /// What all its servers owe their stores now.
    Stats,
    /// Whether a session's server runs.
    Status { session: SessionName },
    /// Uploads what the session's server holds, and has it serve on.
    Flush { session: SessionName },
    /// Uploads what the session's server holds, stops it and forgets the session. Refused where
    /// the server that runs was not started by `operation`: a stop its caller gave up can come
    /// after the session started again.
    Stop {
        session: SessionName,
        operation: String,
    },
}

/// What the servers of a daemon owe their stores.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owing {
    /// The changes: files to send, markers to store and objects to delete.
    pub changes: u64,
    /// The bytes of those files.
    pub bytes: u64,
    /// How long the oldest of those files is owed, in seconds.
    pub oldest_secs: u64,
}

impl Owing {
    /// What both owe together.
    pub fn and(self, other: Owing) -> Owing {
        Owing {
            changes: self.changes.saturating_add(other.changes),
            bytes: self.bytes.saturating_add(other.bytes),
            oldest_secs: self.oldest_secs.max(other.oldest_secs),
        }
    }
}

/// Where a session stands in the daemon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum SessionState {
    /// Its server serves on this loopback port.
    Running { port: u16 },
    /// A manifest names it and no server runs: the daemon restarted under it. `pending` counts
    /// what its cache owes the store.
    Stopped { pending: u64 },
    /// A start or a stop of it is at work: what comes of it is not told yet.
    Changing,
    /// The daemon knows nothing of it.
    Absent,
}

/// Whose a failure is: what the node answers its caller hangs on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    /// The request's: a store that refuses the credential or has no such bucket, or a value that
    /// is not one. It fails on every node.
    Request,
    /// The host's, the daemon's or the store's: another node may serve the same request.
    #[default]
    #[serde(other)]
    Host,
}

/// The daemon's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Hello {
        pid: u32,
        /// The process's start, in clock ticks after boot where the host tells it, else 0.
        start_time: u64,
        version: u32,
    },
    Started {
        port: u16,
        /// The session's cache came from a manifest of an earlier daemon.
        adopted: bool,
        /// An earlier daemon left a cache that cannot be trusted: it is kept aside on the node's
        /// disk, and what it owed the store is not sent.
        set_aside: bool,
    },
    Status(SessionState),
    Stats(Owing),
    Flushed {
        /// The changes the store still lacks: what it refused or did not take, and what the guest
        /// wrote meanwhile.
        owed: u64,
    },
    Stopped {
        /// The files and directory markers it sent the store at the stop.
        uploaded: u64,
        /// The files that met another writer's version while the session was served: each is
        /// stored under a name of its own beside it.
        conflicts: u64,
    },
    /// A stop found no server and a cache that owes the store: nothing holds the session's
    /// credential, so a start of the session has to adopt the cache first.
    Owes {
        /// The changes the store lacks.
        changes: u64,
    },
    /// The request failed; the text is scrubbed of the session's credential.
    Error {
        message: String,
        /// Whose the failure is.
        #[serde(default)]
        fault: Fault,
    },
}

/// Encodes a message as one line.
pub fn encode<T: Serialize>(message: &T) -> Result<Vec<u8>> {
    let mut line = serde_json::to_vec(message).map_err(|error| {
        InvalidSnafu {
            what: "a control message",
            reason: error.to_string(),
        }
        .build()
    })?;
    line.push(b'\n');
    Ok(line)
}

/// Replaces every piece of `credential` in `text`: the whole value, each line, and each line's
/// value after `=` or `:`, where at least four bytes long.
pub fn scrub(text: &str, credential: Option<&Secret>) -> String {
    let Some(credential) = credential else {
        return text.to_owned();
    };
    let value = credential.expose();
    let mut pieces: Vec<&str> = vec![value.trim()];
    for line in value.lines() {
        let line = line.trim();
        pieces.push(line);
        if let Some((_, rest)) = line.split_once(['=', ':']) {
            pieces.push(rest.trim());
        }
    }
    pieces.retain(|piece| piece.len() >= 4);
    pieces.sort_by_key(|piece| std::cmp::Reverse(piece.len()));
    let mut scrubbed = text.to_owned();
    for piece in pieces {
        if scrubbed.contains(piece) {
            scrubbed = scrubbed.replace(piece, "[redacted]");
        }
    }
    scrubbed
}

#[cfg(test)]
#[path = "protocol.test.rs"]
mod tests;

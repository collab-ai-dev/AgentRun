//! Credentials of live mounts. A `secret_ref` names `<credentials_dir>/<tenant>/<ref>`: a plain
//! file of the node's user with no group or world bits. Its bytes go only to the call that
//! starts the server; no command line, environment, copy, log or guest holds them, and an error
//! answer is scrubbed of every credential value.

use std::fmt;
use std::io::Read;
use std::path::PathBuf;

use rustix::fs::{FileType, Mode, OFlags};
use rustix::io::Errno;

use crate::declaration::SecretRef;
use crate::domain::MountDomain;
use crate::error::{CredentialFault, CredentialSnafu, Result};

/// The largest credential file the node reads.
pub const MAX_CREDENTIAL_BYTES: u64 = 64 << 10;

/// What a scrubbed error shows in place of a credential value.
pub const REDACTED: &str = "[redacted]";

/// The shortest piece of a credential that scrubbing replaces: shorter pieces (a `1`, a `true`)
/// would scrub ordinary words of a message.
const MIN_SCRUBBED_BYTES: usize = 4;

/// A credential's bytes. Its `Debug` shows only the reference.
pub struct Credential {
    secret_ref: SecretRef,
    value: Box<[u8]>,
}

impl Credential {
    /// A credential of these bytes.
    pub fn new(secret_ref: SecretRef, value: impl Into<Box<[u8]>>) -> Self {
        Credential {
            secret_ref,
            value: value.into(),
        }
    }

    /// The reference it was read from.
    pub fn secret_ref(&self) -> &SecretRef {
        &self.secret_ref
    }

    /// The bytes, for the one call that starts a server.
    pub fn expose(&self) -> &[u8] {
        &self.value
    }

    /// Replaces every piece of this credential in `text`: the whole value, each line, and the
    /// value of each `key=value` or `key: value` line.
    pub fn scrub(&self, text: &str) -> String {
        let value = String::from_utf8_lossy(&self.value);
        let mut pieces: Vec<&str> = vec![value.trim()];
        for line in value.lines() {
            let line = line.trim();
            pieces.push(line);
            if let Some((_, rest)) = line.split_once(['=', ':']) {
                pieces.push(rest.trim());
            }
        }
        pieces.retain(|piece| piece.len() >= MIN_SCRUBBED_BYTES);
        // Longest first, so a line is replaced before a value inside it.
        pieces.sort_by_key(|piece| std::cmp::Reverse(piece.len()));
        let mut scrubbed = text.to_string();
        for piece in pieces {
            if scrubbed.contains(piece) {
                scrubbed = scrubbed.replace(piece, REDACTED);
            }
        }
        scrubbed
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credential")
            .field("secret_ref", &self.secret_ref)
            .finish_non_exhaustive()
    }
}

/// The node's credentials directory (`mounts.credentials_dir`).
#[derive(Clone, Debug, Default)]
pub struct Credentials {
    dir: Option<PathBuf>,
}

impl Credentials {
    /// The credentials under `dir`; none, and every mount naming a secret is refused.
    pub fn new(dir: Option<PathBuf>) -> Self {
        Credentials { dir }
    }

    /// Reads the credential `secret` of a domain's tenant. The file is opened without following
    /// a link and checked on its descriptor: a plain file, the node's, no group or world bits.
    pub fn read(&self, domain: MountDomain, secret: &SecretRef) -> Result<Credential> {
        let fail = |fault| {
            CredentialSnafu {
                secret_ref: secret.as_str().to_string(),
                fault,
            }
            .fail()
        };
        let Some(dir) = &self.dir else {
            return fail(CredentialFault::NoDirectory);
        };
        let path = dir.join(domain.tenant().as_str()).join(secret.as_str());
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NOCTTY;
        let fd = match rustix::fs::open(&path, flags, Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NOENT | Errno::NOTDIR) => return fail(CredentialFault::Missing),
            Err(Errno::LOOP) => return fail(CredentialFault::NotPlainFile),
            Err(_) => return fail(CredentialFault::Unreadable),
        };
        let Ok(stat) = rustix::fs::fstat(&fd) else {
            return fail(CredentialFault::Unreadable);
        };
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return fail(CredentialFault::NotPlainFile);
        }
        if stat.st_uid != rustix::process::geteuid().as_raw() {
            return fail(CredentialFault::NotTheNodes);
        }
        if rustix::fs::Mode::from_raw_mode(stat.st_mode)
            .intersects(rustix::fs::Mode::RWXG | rustix::fs::Mode::RWXO)
        {
            return fail(CredentialFault::OpenToOthers);
        }
        let mut value = Vec::new();
        let read = std::fs::File::from(fd)
            .take(MAX_CREDENTIAL_BYTES + 1)
            .read_to_end(&mut value);
        if read.is_err() || value.len() as u64 > MAX_CREDENTIAL_BYTES {
            return fail(CredentialFault::Unreadable);
        }
        Ok(Credential::new(secret.clone(), value))
    }
}

#[cfg(test)]
#[path = "credential.test.rs"]
mod tests;

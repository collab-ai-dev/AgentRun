//! SHA-256 names (`sha256:` + 64 hex digits) and the canonical request digest.

use std::fmt;
use std::str::FromStr;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{FloatInBodySnafu, IdentityError, Refusal, Result, refuse};
use crate::uuid::text_serde;

fn parse_sha256(kind: &'static str, text: &str) -> Result<[u8; 32]> {
    let Some(hex) = text.strip_prefix("sha256:") else {
        return refuse(kind, Refusal::InvalidFormat);
    };
    if hex.len() != 64 {
        return refuse(kind, Refusal::InvalidLength);
    }
    if !hex.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return refuse(kind, Refusal::InvalidCharacter);
    }
    let mut out = [0u8; 32];
    hex::decode_to_slice(hex, &mut out).or_else(|_| refuse(kind, Refusal::InvalidCharacter))?;
    Ok(out)
}

macro_rules! sha256_name {
    ($(#[$meta:meta])* $name:ident, $kind:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name([u8; 32]);

        impl $name {
            /// The name of this digest.
            pub const fn from_bytes(bytes: [u8; 32]) -> Self {
                $name(bytes)
            }

            /// The SHA-256 of `data`.
            pub fn of_bytes(data: &[u8]) -> Self {
                $name(Sha256::digest(data).into())
            }

            /// The digest's 32 bytes.
            pub const fn as_bytes(&self) -> &[u8; 32] {
                &self.0
            }

            /// Parses `sha256:` + 64 lower-case hexadecimal digits.
            pub fn parse(text: &str) -> Result<Self> {
                parse_sha256($kind, text).map($name)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "sha256:{}", hex::encode(self.0))
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self)
            }
        }

        impl FromStr for $name {
            type Err = IdentityError;

            fn from_str(text: &str) -> Result<Self> {
                $name::parse(text)
            }
        }

        text_serde!($name);
    };
}

sha256_name!(
    /// The SHA-256 of the canonical bytes of a manifest.
    ContentDigest,
    "content digest"
);

sha256_name!(
    /// The digest a replay of a mutation is compared by.
    SemanticDigest,
    "semantic digest"
);

sha256_name!(
    /// The SHA-256 of a chain's canonical document (a block manifest or a memory manifest).
    ChainIdentity,
    "chain identity"
);

sha256_name!(
    /// The name of an object named by the SHA-256 of its bytes.
    ObjectDigest,
    "object digest"
);

/// A route that takes an idempotency key, by its operation name. A route outside this list
/// takes no key, so it has no digest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DigestRoute {
    SandboxesPause,
    SandboxesResume,
    SandboxesRollback,
    SandboxesResize,
    SandboxesTouch,
    SandboxesSnapshot,
    SandboxesFork,
    SandboxesPatch,
    SandboxesKill,
    SandboxesEnvironmentUpdate,
    SandboxesNetworkPolicyUpdate,
    SandboxesApplicationRestart,
    SandboxesExports,
    SandboxesTemplate,
    SandboxesDiskVersionsTake,
    SandboxesDiskVersionsRules,
    SandboxesDiskVersionsAmend,
    SandboxesDiskVersionsDelete,
    SnapshotsDelete,
    TemplatesDelete,
    TemplatesDistribution,
    TemplatesStartup,
    ToolkitsCreate,
    ToolkitsDelete,
    ToolkitsDistribution,
    NetworkPoliciesPublish,
    NetworkPoliciesRevoke,
    NetworkPoliciesRetire,
    WarmProfilesPut,
    WarmProfilesDelete,
    MigrationsCreate,
}

impl DigestRoute {
    /// Every route that takes a key.
    pub const ALL: &'static [DigestRoute] = &[
        DigestRoute::SandboxesPause,
        DigestRoute::SandboxesResume,
        DigestRoute::SandboxesRollback,
        DigestRoute::SandboxesResize,
        DigestRoute::SandboxesTouch,
        DigestRoute::SandboxesSnapshot,
        DigestRoute::SandboxesFork,
        DigestRoute::SandboxesPatch,
        DigestRoute::SandboxesKill,
        DigestRoute::SandboxesEnvironmentUpdate,
        DigestRoute::SandboxesNetworkPolicyUpdate,
        DigestRoute::SandboxesApplicationRestart,
        DigestRoute::SandboxesExports,
        DigestRoute::SandboxesTemplate,
        DigestRoute::SandboxesDiskVersionsTake,
        DigestRoute::SandboxesDiskVersionsRules,
        DigestRoute::SandboxesDiskVersionsAmend,
        DigestRoute::SandboxesDiskVersionsDelete,
        DigestRoute::SnapshotsDelete,
        DigestRoute::TemplatesDelete,
        DigestRoute::TemplatesDistribution,
        DigestRoute::TemplatesStartup,
        DigestRoute::ToolkitsCreate,
        DigestRoute::ToolkitsDelete,
        DigestRoute::ToolkitsDistribution,
        DigestRoute::NetworkPoliciesPublish,
        DigestRoute::NetworkPoliciesRevoke,
        DigestRoute::NetworkPoliciesRetire,
        DigestRoute::WarmProfilesPut,
        DigestRoute::WarmProfilesDelete,
        DigestRoute::MigrationsCreate,
    ];

    /// The route's operation name.
    pub const fn as_str(self) -> &'static str {
        match self {
            DigestRoute::SandboxesPause => "sandboxes.pause",
            DigestRoute::SandboxesResume => "sandboxes.resume",
            DigestRoute::SandboxesRollback => "sandboxes.rollback",
            DigestRoute::SandboxesResize => "sandboxes.resize",
            DigestRoute::SandboxesTouch => "sandboxes.touch",
            DigestRoute::SandboxesSnapshot => "sandboxes.snapshot",
            DigestRoute::SandboxesFork => "sandboxes.fork",
            DigestRoute::SandboxesPatch => "sandboxes.patch",
            DigestRoute::SandboxesKill => "sandboxes.kill",
            DigestRoute::SandboxesEnvironmentUpdate => "sandboxes.environment.update",
            DigestRoute::SandboxesNetworkPolicyUpdate => "sandboxes.network_policy.update",
            DigestRoute::SandboxesApplicationRestart => "sandboxes.application_restart",
            DigestRoute::SandboxesExports => "sandboxes.exports",
            DigestRoute::SandboxesTemplate => "sandboxes.template",
            DigestRoute::SandboxesDiskVersionsTake => "sandboxes.disk_versions.take",
            DigestRoute::SandboxesDiskVersionsRules => "sandboxes.disk_versions.rules",
            DigestRoute::SandboxesDiskVersionsAmend => "sandboxes.disk_versions.amend",
            DigestRoute::SandboxesDiskVersionsDelete => "sandboxes.disk_versions.delete",
            DigestRoute::SnapshotsDelete => "snapshots.delete",
            DigestRoute::TemplatesDelete => "templates.delete",
            DigestRoute::TemplatesDistribution => "templates.distribution",
            DigestRoute::TemplatesStartup => "templates.startup",
            DigestRoute::ToolkitsCreate => "toolkits.create",
            DigestRoute::ToolkitsDelete => "toolkits.delete",
            DigestRoute::ToolkitsDistribution => "toolkits.distribution",
            DigestRoute::NetworkPoliciesPublish => "network_policies.publish",
            DigestRoute::NetworkPoliciesRevoke => "network_policies.revoke",
            DigestRoute::NetworkPoliciesRetire => "network_policies.retire",
            DigestRoute::WarmProfilesPut => "warm_profiles.put",
            DigestRoute::WarmProfilesDelete => "warm_profiles.delete",
            DigestRoute::MigrationsCreate => "migrations.create",
        }
    }

    /// The route of an operation name.
    pub fn parse(text: &str) -> Result<Self> {
        DigestRoute::ALL
            .iter()
            .copied()
            .find(|route| route.as_str() == text)
            .map_or_else(|| refuse("route", Refusal::InvalidFormat), Ok)
    }
}

impl fmt::Display for DigestRoute {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// `canon(body)`: JSON with object keys sorted by byte value, no insignificant whitespace,
/// arrays in their order, integers only in plain decimal. An absent optional field and an
/// explicit `null` are the same: a `null` member of an object is removed. A floating-point
/// number is refused.
pub fn canon(body: &Value) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(128);
    write_canon(body, &mut out)?;
    Ok(out)
}

fn write_canon(value: &Value, out: &mut Vec<u8>) -> Result<()> {
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(n) => {
            if n.is_f64() {
                return FloatInBodySnafu.fail();
            }
            out.extend_from_slice(n.to_string().as_bytes());
        }
        Value::String(s) => write_string(s, out),
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_canon(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(members) => {
            let mut keys: Vec<&String> = members
                .iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, _)| k)
                .collect();
            keys.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push(b'{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_string(key, out);
                out.push(b':');
                if let Some(v) = members.get(key) {
                    write_canon(v, out)?;
                }
            }
            out.push(b'}');
        }
    }
    Ok(())
}

fn write_string(s: &str, out: &mut Vec<u8>) {
    out.push(b'"');
    for &b in s.as_bytes() {
        match b {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x09 => out.extend_from_slice(b"\\t"),
            0x0a => out.extend_from_slice(b"\\n"),
            0x0c => out.extend_from_slice(b"\\f"),
            0x0d => out.extend_from_slice(b"\\r"),
            0x00..=0x1f => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                out.extend_from_slice(b"\\u00");
                out.push(HEX[usize::from(b >> 4)]);
                out.push(HEX[usize::from(b & 0x0f)]);
            }
            _ => out.push(b),
        }
    }
    out.push(b'"');
}

/// The semantic digest of a request: `"sha256:" + hex(SHA-256("agentrun-request-v1" || 0x00 ||
/// route || 0x00 || canon(body)))`. `body` holds no transport-only field; a route with no body
/// hashes `{}`.
pub fn request_digest(route: DigestRoute, body: &Value) -> Result<SemanticDigest> {
    let mut hasher = Sha256::new();
    hasher.update(b"agentrun-request-v1\x00");
    hasher.update(route.as_str().as_bytes());
    hasher.update([0u8]);
    hasher.update(canon(body)?);
    Ok(SemanticDigest::from_bytes(hasher.finalize().into()))
}

#[cfg(test)]
#[path = "digest.test.rs"]
mod tests;

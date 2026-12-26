//! Warm keys: the identity of warm stock.
//!
//! A warm key names what a sandbox of stock was built from and for: its source, its start, its
//! shape, its guest network shape, its class and its limits. The labels, the lifecycle and the
//! policy of a take are not in the key: a take binds them. Every party that names stock derives
//! the key here, and the key travels as its text (the fact plane carries it as a string). The
//! scheduler holds that text alone, as `agentrun_scheduling::WarmKeyText`, which every key's
//! text makes.
//!
//! | Form | Text |
//! |---|---|
//! | Restore | `restore:{startup checkpoint artifact ID}:{egress mode}.{adapter profile version}:{class}:{scope}` |
//! | Boot | `boot:{template artifact ID}:{start}:{vcpus}x{mem_mib}:{egress mode}.{adapter profile version}:{class}:{scope}` |
//! | Frozen | `frozen:{digest of the running key}` |
//!
//! `{start}` is the start digest's 64 hexadecimal digits, or `none` for a boot with no start.
//! `{scope}` is `l` and 16 hexadecimal digits of the digest of the limits, or, for stock of a
//! profile that names a network, `n` and 16 hexadecimal digits of the digest of the limits and
//! the network together: stock built under a network the profile no longer names is then under a
//! key no resolution names. Inside a key a digest is bare lower-case hexadecimal, so `:` only
//! ever separates parts. A key is 1 to 240 bytes; every key these forms make fits.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::str::FromStr;

use agentrun_identity::{ArtifactId, canon};
use serde_json::Value;
use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::class::{SandboxClass, SandboxLimits};
use crate::error::{DomainError, IdentitySnafu, Result, invalid};
use crate::network::GuestNetworkShape;
use crate::shape::Size;
use crate::text::{parse_hex, parse_u32, parse_u64, text_serde};

/// The most bytes of a warm profile's ID.
pub const WARM_PROFILE_ID_MAX_BYTES: usize = 63;

/// The ID a tenant gives a warm profile: a lowercase letter or a digit, then up to 62 lowercase
/// letters, digits, `.`, `_` and `-`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WarmProfileId(Box<str>);

impl WarmProfileId {
    /// Parses a profile ID.
    pub fn parse(text: &str) -> Result<Self> {
        const WHAT: &str = "warm profile ID";
        let b = text.as_bytes();
        if b.is_empty() || b.len() > WARM_PROFILE_ID_MAX_BYTES {
            return invalid(WHAT, "an ID is 1 to 63 characters");
        }
        if !b
            .iter()
            .all(|&c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
        {
            return invalid(WHAT, "a character is outside [a-z0-9._-]");
        }
        if !b[0].is_ascii_alphanumeric() {
            return invalid(WHAT, "the first character is not a letter or digit");
        }
        Ok(WarmProfileId(text.into()))
    }

    /// The ID's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for WarmProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for WarmProfileId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WarmProfileId({})", self.0)
    }
}

impl FromStr for WarmProfileId {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        WarmProfileId::parse(text)
    }
}

text_serde!(WarmProfileId);

/// The most bytes of a warm key's text.
pub const WARM_KEY_MAX_BYTES: usize = 240;

const WHAT: &str = "warm key";

fn sha256(domain: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(domain);
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().into()
}

/// The digest of a template version's start: SHA-256 over `"agentrun-warm-start\0"` and the
/// canonical JSON of the start. Its text is 64 lower-case hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StartDigest([u8; 32]);

impl StartDigest {
    /// The digest of these bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        StartDigest(bytes)
    }

    /// The digest of a start given as its JSON; a floating-point number is refused.
    pub fn of_start(start: &Value) -> Result<Self> {
        let canonical = canon(start).context(IdentitySnafu { what: "start" })?;
        Ok(StartDigest(sha256(b"agentrun-warm-start\0", &[&canonical])))
    }

    /// Parses 64 lower-case hexadecimal digits.
    pub fn parse(text: &str) -> Result<Self> {
        parse_hex::<32>("start digest", text).map(StartDigest)
    }

    /// The digest's bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for StartDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex::encode(self.0))
    }
}

impl fmt::Debug for StartDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "StartDigest({self})")
    }
}

text_serde!(StartDigest);

/// The limits part of a warm key: the limits alone, or the limits and the network of the
/// profile that covers the stock.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WarmScope {
    names_network: bool,
    digest: [u8; 8],
}

impl WarmScope {
    /// The scope of stock under `limits` whose profile names no network: the first 8 bytes of
    /// SHA-256 over `"agentrun-warm-limits\0"` and the limits' canonical bytes.
    pub fn of_limits(limits: &SandboxLimits) -> Self {
        let digest = sha256(b"agentrun-warm-limits\0", &[&limits.canonical_bytes()]);
        WarmScope {
            names_network: false,
            digest: first8(&digest),
        }
    }

    /// The scope of stock of a profile that names `network` (the network input as JSON): the
    /// first 8 bytes of SHA-256 over `"agentrun-warm-network\0"` and the canonical JSON of
    /// `{"limits": limits, "network": network}`. A null network or a floating-point number is
    /// refused.
    pub fn of_network(limits: &SandboxLimits, network: &Value) -> Result<Self> {
        if network.is_null() {
            return invalid("network", "a profile's network is not null");
        }
        let network = canon(network).context(IdentitySnafu { what: "network" })?;
        let digest = sha256(
            b"agentrun-warm-network\0",
            &[
                b"{\"limits\":",
                &limits.canonical_bytes(),
                b",\"network\":",
                &network,
                b"}",
            ],
        );
        Ok(WarmScope {
            names_network: true,
            digest: first8(&digest),
        })
    }

    /// A scope of these parts.
    pub const fn from_parts(names_network: bool, digest: [u8; 8]) -> Self {
        WarmScope {
            names_network,
            digest,
        }
    }

    /// Parses `l` or `n` and 16 lower-case hexadecimal digits.
    pub fn parse(text: &str) -> Result<Self> {
        let (names_network, digest) = match text.as_bytes().first() {
            Some(b'l') => (false, &text[1..]),
            Some(b'n') => (true, &text[1..]),
            _ => return invalid("warm scope", "not `l` or `n` and a digest"),
        };
        Ok(WarmScope {
            names_network,
            digest: parse_hex::<8>("warm scope", digest)?,
        })
    }

    /// Whether the scope includes a profile's network.
    pub const fn names_network(&self) -> bool {
        self.names_network
    }

    /// The 8 bytes of the digest.
    pub const fn digest(&self) -> [u8; 8] {
        self.digest
    }
}

fn first8(digest: &[u8; 32]) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&digest[..8]);
    out
}

impl fmt::Display for WarmScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tag = if self.names_network { "n" } else { "l" };
        write!(f, "{tag}{}", hex::encode(self.digest))
    }
}

impl fmt::Debug for WarmScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WarmScope({self})")
    }
}

/// What stock starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WarmSource {
    /// A restore of a version's startup checkpoint.
    Restore {
        /// The startup checkpoint.
        checkpoint: ArtifactId,
    },
    /// A boot of a version's template.
    Boot {
        /// The template's artifact.
        template: ArtifactId,
        /// The digest of the version's start, `None` for a boot with no start.
        start: Option<StartDigest>,
        /// The size stock runs at; stock is never resizable.
        size: Size,
    },
}

/// A key of running stock: its source, its guest network shape, its class and its scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RunningWarmKey {
    source: WarmSource,
    network: GuestNetworkShape,
    class: SandboxClass,
    scope: WarmScope,
}

impl RunningWarmKey {
    /// The source.
    pub const fn source(&self) -> &WarmSource {
        &self.source
    }

    /// The guest network shape.
    pub const fn network(&self) -> GuestNetworkShape {
        self.network
    }

    /// The class.
    pub const fn class(&self) -> SandboxClass {
        self.class
    }

    /// The limits part.
    pub const fn scope(&self) -> WarmScope {
        self.scope
    }

    fn render(&self) -> String {
        let mut text = String::with_capacity(WARM_KEY_MAX_BYTES);
        let tail = format!("{}:{}:{}", self.network, self.class.as_str(), self.scope);
        match &self.source {
            WarmSource::Restore { checkpoint } => {
                text.push_str("restore:");
                text.push_str(&checkpoint.to_string());
            }
            WarmSource::Boot {
                template,
                start,
                size,
            } => {
                text.push_str("boot:");
                text.push_str(&template.to_string());
                text.push(':');
                match start {
                    Some(start) => text.push_str(&start.to_string()),
                    None => text.push_str("none"),
                }
                text.push(':');
                text.push_str(&size.to_string());
            }
        }
        text.push(':');
        text.push_str(&tail);
        text
    }
}

/// The two kinds of key: running stock, and frozen stock (a local checkpoint of running stock).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WarmKeyForm {
    /// Running stock.
    Running(RunningWarmKey),
    /// Frozen stock: the digest of its running key's text.
    Frozen([u8; 32]),
}

/// A warm key: its canonical text and the parts it names. Two keys are equal, ordered and hashed
/// by their text.
#[derive(Clone)]
pub struct WarmKey {
    text: Box<str>,
    form: WarmKeyForm,
}

impl WarmKey {
    /// The key of running stock restored from a startup checkpoint.
    pub fn restore(
        checkpoint: ArtifactId,
        network: GuestNetworkShape,
        class: SandboxClass,
        scope: WarmScope,
    ) -> Self {
        WarmKey::running(RunningWarmKey {
            source: WarmSource::Restore { checkpoint },
            network,
            class,
            scope,
        })
    }

    /// The key of running stock booted from a template at a size.
    pub fn boot(
        template: ArtifactId,
        start: Option<StartDigest>,
        size: Size,
        network: GuestNetworkShape,
        class: SandboxClass,
        scope: WarmScope,
    ) -> Self {
        WarmKey::running(RunningWarmKey {
            source: WarmSource::Boot {
                template,
                start,
                size,
            },
            network,
            class,
            scope,
        })
    }

    fn running(key: RunningWarmKey) -> Self {
        // An artifact ID is at most 50 bytes and every number at most 20 digits, so a running
        // key is at most 206 bytes.
        WarmKey {
            text: key.render().into_boxed_str(),
            form: WarmKeyForm::Running(key),
        }
    }

    /// The key of frozen stock of this running key: `frozen:` and the digest of this key's text
    /// (SHA-256 over `"agentrun-warm-frozen\0"` and the text). A frozen key has no frozen key.
    pub fn frozen(&self) -> Result<Self> {
        if matches!(self.form, WarmKeyForm::Frozen(_)) {
            return invalid(WHAT, "a frozen key names a running key, not a frozen one");
        }
        let digest = sha256(b"agentrun-warm-frozen\0", &[self.text.as_bytes()]);
        Ok(WarmKey {
            text: format!("frozen:{}", hex::encode(digest)).into_boxed_str(),
            form: WarmKeyForm::Frozen(digest),
        })
    }

    /// Parses a key's text, refusing every spelling but the canonical one.
    pub fn parse(text: &str) -> Result<Self> {
        if text.is_empty() || text.len() > WARM_KEY_MAX_BYTES {
            return invalid(WHAT, "a key is 1 to 240 bytes");
        }
        let key = if let Some(digest) = text.strip_prefix("frozen:") {
            let digest = parse_hex::<32>(WHAT, digest)?;
            WarmKey {
                text: text.into(),
                form: WarmKeyForm::Frozen(digest),
            }
        } else if let Some(rest) = text.strip_prefix("restore:") {
            let [checkpoint, network, class, scope] = split::<4>(rest)?;
            WarmKey::restore(
                artifact(checkpoint)?,
                GuestNetworkShape::parse(network)?,
                SandboxClass::parse(class)?,
                WarmScope::parse(scope)?,
            )
        } else if let Some(rest) = text.strip_prefix("boot:") {
            let [template, start, size, network, class, scope] = split::<6>(rest)?;
            let start = match start {
                "none" => None,
                digest => Some(StartDigest::parse(digest)?),
            };
            WarmKey::boot(
                artifact(template)?,
                start,
                parse_size(size)?,
                GuestNetworkShape::parse(network)?,
                SandboxClass::parse(class)?,
                WarmScope::parse(scope)?,
            )
        } else {
            return invalid(WHAT, "not `restore:`, `boot:` or `frozen:`");
        };
        if &*key.text != text {
            return invalid(WHAT, "not the canonical spelling");
        }
        Ok(key)
    }

    /// The key's text.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The parts the key names.
    pub const fn form(&self) -> &WarmKeyForm {
        &self.form
    }

    /// The running key's parts, or `None` for a frozen key.
    pub const fn running_key(&self) -> Option<&RunningWarmKey> {
        match &self.form {
            WarmKeyForm::Running(key) => Some(key),
            WarmKeyForm::Frozen(_) => None,
        }
    }

    /// Whether the key names frozen stock.
    pub const fn is_frozen(&self) -> bool {
        matches!(self.form, WarmKeyForm::Frozen(_))
    }
}

fn split<const N: usize>(rest: &str) -> Result<[&str; N]> {
    let mut parts = [""; N];
    let mut fields = rest.split(':');
    for part in &mut parts {
        match fields.next() {
            Some(field) => *part = field,
            None => return invalid(WHAT, "too few parts"),
        }
    }
    if fields.next().is_some() {
        return invalid(WHAT, "too many parts");
    }
    Ok(parts)
}

fn artifact(text: &str) -> Result<ArtifactId> {
    ArtifactId::parse(text).context(IdentitySnafu { what: WHAT })
}

fn parse_size(text: &str) -> Result<Size> {
    let Some((vcpus, mem_mib)) = text.split_once('x') else {
        return invalid(WHAT, "a size is `{vcpus}x{mem_mib}`");
    };
    Size::new(parse_u32("vcpus", vcpus)?, parse_u64("mem_mib", mem_mib)?)
}

impl PartialEq for WarmKey {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for WarmKey {}

impl PartialOrd for WarmKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for WarmKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.text.cmp(&other.text)
    }
}

impl Hash for WarmKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.text.hash(state);
    }
}

impl fmt::Display for WarmKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl fmt::Debug for WarmKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WarmKey({})", self.text)
    }
}

impl FromStr for WarmKey {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        WarmKey::parse(text)
    }
}

impl TryFrom<&str> for WarmKey {
    type Error = DomainError;

    fn try_from(text: &str) -> Result<Self> {
        WarmKey::parse(text)
    }
}

text_serde!(WarmKey);

#[cfg(test)]
#[path = "warm.test.rs"]
mod tests;

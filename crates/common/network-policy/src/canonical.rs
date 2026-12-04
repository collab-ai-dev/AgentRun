//! Canonical bytes, the content digest, and the canonical policy a node holds.
//!
//! Layout: the header; the `u8` allow tag, then the allow rules for the mode `rules` only; the deny
//! rules; the `u8` audit tag. A rules list is a `u32` count, then rules. A rule is the `u8`
//! transport, the domain list, the CIDR list and the port list, each a `u32` count then entries. A
//! domain is the `u8` kind, a `u32` length and the ASCII bytes; a CIDR is the `u8` family, the 4
//! or 16 network address bytes and the `u8` prefix length; a range is a `u16` first and a `u16`
//! last. Integers are unsigned big-endian, with no padding, terminator or trailing byte.

use std::borrow::Cow;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use snafu::ensure;

use crate::cidr::{Cidr, Family};
use crate::document::Verdict;
use crate::document::{Allow, Audit, MAX_DOCUMENT_BYTES, MAX_RULES, PolicyDocument};
use crate::domain::{DomainKind, DomainName, DomainPattern};
use crate::error::{
    DigestMismatchSnafu, InvalidNameSnafu, MalformedBytesSnafu, NotCanonicalSnafu, Result,
};
use crate::rule::{Flow, MAX_CIDRS, MAX_DOMAINS, MAX_PORT_RANGES, MatchRule, PortRange, Transport};

/// The header of the canonical bytes: `agentrun-network-policy`, a zero byte and the format, 2.
pub const HEADER: &[u8] = b"agentrun-network-policy\x00\x02";

/// The canonical bytes of a normalized document.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct CanonicalBytes(Vec<u8>);

impl CanonicalBytes {
    /// The bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The bytes, owned.
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }

    /// The content digest: SHA-256 of the bytes.
    pub fn digest(&self) -> PolicyDigest {
        PolicyDigest::of(&self.0)
    }

    /// The number of bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Always false: the bytes hold at least the header.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl AsRef<[u8]> for CanonicalBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for CanonicalBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CanonicalBytes({})", hex::encode(&self.0))
    }
}

/// The content digest of a policy: SHA-256 of its canonical bytes, written `sha256:` and 64
/// lowercase hexadecimal digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PolicyDigest([u8; 32]);

impl PolicyDigest {
    const PREFIX: &'static str = "sha256:";

    /// The digest of `bytes`.
    pub fn of(bytes: &[u8]) -> Self {
        PolicyDigest(Sha256::digest(bytes).into())
    }

    /// A digest from its 32 bytes.
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        PolicyDigest(bytes)
    }

    /// The digest's 32 bytes.
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Parses `sha256:` and 64 lowercase hexadecimal digits.
    pub fn parse(text: &str) -> Result<Self> {
        let refuse = || {
            InvalidNameSnafu {
                kind: "policy digest",
                text,
            }
            .build()
        };
        let digits = text.strip_prefix(Self::PREFIX).ok_or_else(refuse)?;
        if digits.len() != 64
            || !digits
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(refuse());
        }
        let mut bytes = [0u8; 32];
        hex::decode_to_slice(digits, &mut bytes).map_err(|_| refuse())?;
        Ok(PolicyDigest(bytes))
    }
}

impl fmt::Display for PolicyDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", Self::PREFIX, hex::encode(self.0))
    }
}

impl fmt::Debug for PolicyDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for PolicyDigest {
    type Err = crate::PolicyError;

    fn from_str(text: &str) -> Result<Self> {
        PolicyDigest::parse(text)
    }
}

impl Serialize for PolicyDigest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for PolicyDigest {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <Cow<'de, str>>::deserialize(deserializer)?;
        PolicyDigest::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Encodes a normalized document.
pub(crate) fn encode(document: &PolicyDocument) -> CanonicalBytes {
    let mut out = Vec::with_capacity(document.encoded_len());
    out.extend_from_slice(HEADER);
    out.push(document.allow().tag());
    if let Allow::Rules(rules) = document.allow() {
        encode_rules(rules, &mut out);
    }
    encode_rules(document.deny(), &mut out);
    out.push(document.audit().tag());
    CanonicalBytes(out)
}

fn encode_rules(rules: &[MatchRule], out: &mut Vec<u8>) {
    push_count(rules.len(), out);
    for rule in rules {
        out.push(rule.transport().tag());
        push_count(rule.domains().len(), out);
        for pattern in rule.domains() {
            out.push(pattern.kind().tag());
            push_count(pattern.name().len(), out);
            out.extend_from_slice(pattern.name().as_str().as_bytes());
        }
        push_count(rule.cidrs().len(), out);
        for cidr in rule.cidrs() {
            out.push(cidr.family().tag());
            match cidr.network() {
                IpAddr::V4(address) => out.extend_from_slice(&address.octets()),
                IpAddr::V6(address) => out.extend_from_slice(&address.octets()),
            }
            out.push(cidr.prefix());
        }
        push_count(rule.ports().len(), out);
        for range in rule.ports() {
            out.extend_from_slice(&range.first().to_be_bytes());
            out.extend_from_slice(&range.last().to_be_bytes());
        }
    }
}

/// Pushes a count as a `u32`. Every count of a normalized document is bounded far below
/// `u32::MAX` (the whole encoding fits 1 MiB).
fn push_count(count: usize, out: &mut Vec<u8>) {
    let count = u32::try_from(count).unwrap_or(u32::MAX);
    out.extend_from_slice(&count.to_be_bytes());
}

/// Decodes canonical bytes into the document they encode. Bytes that are malformed, or that
/// decode to a document whose canonical bytes differ from them, are refused: only the one
/// canonical encoding of each document is accepted.
pub(crate) fn decode(bytes: &[u8]) -> Result<PolicyDocument> {
    let mut reader = Reader { bytes, offset: 0 };
    ensure!(
        bytes.len() <= MAX_DOCUMENT_BYTES,
        MalformedBytesSnafu {
            offset: MAX_DOCUMENT_BYTES,
            reason: "the bytes are longer than a normalized document may be"
        }
    );
    let header = reader.take(HEADER.len())?;
    if header != HEADER {
        return reader.fail(0, "the header is not the policy header of format 2");
    }
    let tag_offset = reader.offset;
    let allow = match reader.u8()? {
        0 => Allow::Unrestricted,
        1 => Allow::None,
        2 => Allow::Rules(reader.rules()?),
        _ => return reader.fail(tag_offset, "unknown allow tag"),
    };
    let deny = reader.rules()?;
    let audit_offset = reader.offset;
    let audit = match Audit::from_tag(reader.u8()?) {
        Some(audit) => audit,
        None => return reader.fail(audit_offset, "unknown audit tag"),
    };
    if reader.offset != bytes.len() {
        return reader.fail(reader.offset, "trailing bytes");
    }
    let document = PolicyDocument::new(allow, deny, audit).map_err(|_| {
        MalformedBytesSnafu {
            offset: bytes.len(),
            reason: "the decoded rules do not form a valid document",
        }
        .build()
    })?;
    ensure!(
        document.canonical_bytes().as_bytes() == bytes,
        NotCanonicalSnafu
    );
    Ok(document)
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn fail<T>(&self, offset: usize, reason: &'static str) -> Result<T> {
        MalformedBytesSnafu { offset, reason }.fail()
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .offset
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len());
        match end {
            Some(end) => {
                let taken = &self.bytes[self.offset..end];
                self.offset = end;
                Ok(taken)
            }
            None => self.fail(self.offset, "the bytes end early"),
        }
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16> {
        let bytes = self.take(2)?;
        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32> {
        let bytes = self.take(4)?;
        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn count(&mut self, limit: usize) -> Result<usize> {
        let offset = self.offset;
        let count = self.u32()?;
        match usize::try_from(count) {
            Ok(count) if count <= limit => Ok(count),
            _ => self.fail(offset, "a count is over its bound"),
        }
    }

    fn rules(&mut self) -> Result<Vec<MatchRule>> {
        let count = self.count(MAX_RULES)?;
        let mut rules = Vec::with_capacity(count);
        for _ in 0..count {
            rules.push(self.rule()?);
        }
        Ok(rules)
    }

    fn rule(&mut self) -> Result<MatchRule> {
        let start = self.offset;
        let transport = match Transport::from_tag(self.u8()?) {
            Some(transport) => transport,
            None => return self.fail(start, "unknown transport tag"),
        };
        let count = self.count(MAX_DOMAINS)?;
        let mut domains = Vec::with_capacity(count.min(self.remaining() / 6));
        for _ in 0..count {
            domains.push(self.domain()?);
        }
        let count = self.count(MAX_CIDRS)?;
        let mut cidrs = Vec::with_capacity(count.min(self.remaining() / 6));
        for _ in 0..count {
            cidrs.push(self.cidr()?);
        }
        let count = self.count(MAX_PORT_RANGES)?;
        let mut ports = Vec::with_capacity(count.min(self.remaining() / 4));
        for _ in 0..count {
            let offset = self.offset;
            let (first, last) = (self.u16()?, self.u16()?);
            match PortRange::new(first, last) {
                Ok(range) => ports.push(range),
                Err(_) => return self.fail(offset, "an invalid port range"),
            }
        }
        match MatchRule::new(transport, domains, cidrs, ports) {
            Ok(rule) => Ok(rule),
            Err(_) => self.fail(start, "an invalid rule"),
        }
    }

    fn domain(&mut self) -> Result<DomainPattern> {
        let start = self.offset;
        let kind = match DomainKind::from_tag(self.u8()?) {
            Some(kind) => kind,
            None => return self.fail(start, "unknown domain kind"),
        };
        let len = self.u32()?;
        let len = usize::try_from(len).unwrap_or(usize::MAX);
        let text = self.take(len)?;
        let name = std::str::from_utf8(text)
            .ok()
            .filter(|text| text.is_ascii())
            .and_then(|text| DomainName::parse(text).ok());
        match name {
            Some(name) => Ok(match kind {
                DomainKind::Exact => DomainPattern::exact(name),
                DomainKind::Subdomains => DomainPattern::subdomains(name),
            }),
            None => self.fail(start, "an invalid domain name"),
        }
    }

    fn cidr(&mut self) -> Result<Cidr> {
        let start = self.offset;
        let family = match Family::from_tag(self.u8()?) {
            Some(family) => family,
            None => return self.fail(start, "unknown address family"),
        };
        let address = self.take(family.address_len())?;
        let address = match family {
            Family::V4 => <[u8; 4]>::try_from(address)
                .ok()
                .map(|octets| IpAddr::V4(Ipv4Addr::from(octets))),
            Family::V6 => <[u8; 16]>::try_from(address)
                .ok()
                .map(|octets| IpAddr::V6(Ipv6Addr::from(octets))),
        };
        let prefix = self.u8()?;
        match address.map(|address| Cidr::new(address, prefix)) {
            Some(Ok(cidr)) => Ok(cidr),
            _ => self.fail(start, "an invalid network"),
        }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.offset
    }
}

/// A policy as a node holds it: a normalized document with its content digest.
///
/// It is the unit content is pinned, cached and judged by; the canonical bytes are encoded again
/// on demand rather than kept, since every prepared policy stays resident.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CanonicalPolicy {
    document: PolicyDocument,
    digest: PolicyDigest,
}

impl CanonicalPolicy {
    /// The canonical policy of a document.
    pub fn new(document: PolicyDocument) -> Self {
        let digest = document.digest();
        CanonicalPolicy { document, digest }
    }

    /// Parses, validates and normalizes a serialized (JSON) document.
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        PolicyDocument::from_json(bytes).map(CanonicalPolicy::new)
    }

    /// Decodes canonical bytes; only the canonical encoding of a valid document is accepted.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self> {
        let document = decode(bytes)?;
        Ok(CanonicalPolicy {
            document,
            digest: PolicyDigest::of(bytes),
        })
    }

    /// Decodes canonical bytes that must have the digest `expected`, as content read from a
    /// cache or a checkpoint is checked against the digest its request names.
    pub fn from_canonical_bytes_checked(bytes: &[u8], expected: &PolicyDigest) -> Result<Self> {
        let actual = PolicyDigest::of(bytes);
        ensure!(
            actual == *expected,
            DigestMismatchSnafu {
                expected: *expected,
                actual
            }
        );
        let document = decode(bytes)?;
        Ok(CanonicalPolicy {
            document,
            digest: actual,
        })
    }

    /// The normalized document.
    pub fn document(&self) -> &PolicyDocument {
        &self.document
    }

    /// The content digest.
    pub fn digest(&self) -> &PolicyDigest {
        &self.digest
    }

    /// The canonical bytes, encoded again.
    pub fn canonical_bytes(&self) -> CanonicalBytes {
        self.document.canonical_bytes()
    }

    /// Judges a flow by this policy alone.
    pub fn judge_flow(&self, flow: &Flow<'_>) -> Verdict {
        self.document.judge_flow(flow)
    }
}

#[cfg(test)]
#[path = "canonical.test.rs"]
mod tests;

//! Domain names and domain patterns: normalization and matching.
//!
//! A name is normalized once, when it is parsed: one terminal dot is stripped; a name of lowercase
//! letters, digits, dots and hyphens with no `--` at the third and fourth position of a label is
//! taken as it is (after ASCII lowercasing); every other name goes through UTS #46 (nontransitional,
//! `UseSTD3ASCIIRules` false, hyphens allowed, length not checked by the mapping) to Punycode ASCII.
//! The result must be at most 253 bytes of labels of 1 to 63 letters, digits and interior hyphens,
//! and no IP address: a flow to an address proves no name.

use std::borrow::Cow;
use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use idna::AsciiDenyList;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{InvalidDomainSnafu, Result};

/// The longest normalized name, in bytes, without a terminal dot.
pub const MAX_NAME_LEN: usize = 253;

/// The longest label of a name, in bytes.
pub const MAX_LABEL_LEN: usize = 63;

/// A normalized DNS name: lowercase IDNA ASCII without a terminal dot.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DomainName(Box<str>);

impl DomainName {
    /// Normalizes `text` into a name, or refuses it.
    pub fn parse(text: &str) -> Result<Self> {
        match normalize(text) {
            Ok(name) => Ok(DomainName(name)),
            Err(reason) => InvalidDomainSnafu {
                domain: text,
                reason,
            }
            .fail(),
        }
    }

    /// The name's ASCII text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name's length in bytes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Always false: a name has at least one label.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each proper parent of the name, nearest first: `a.b.example.com` gives `b.example.com`,
    /// `example.com` and `com`.
    pub fn parents(&self) -> impl Iterator<Item = &str> + '_ {
        let text: &str = &self.0;
        text.match_indices('.')
            .map(move |(dot, _)| &text[dot + 1..])
    }

    /// Whether this name lies strictly below `parent` (`a.example.com` below `example.com`).
    pub fn is_strictly_below(&self, parent: &DomainName) -> bool {
        let name = self.as_str();
        let parent = parent.as_str();
        name.len() > parent.len() + 1
            && name.ends_with(parent)
            && name.as_bytes()[name.len() - parent.len() - 1] == b'.'
    }
}

impl fmt::Display for DomainName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for DomainName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl FromStr for DomainName {
    type Err = crate::PolicyError;

    fn from_str(text: &str) -> Result<Self> {
        DomainName::parse(text)
    }
}

/// What a domain pattern matches. The discriminant is the pattern's tag in the canonical bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DomainKind {
    /// The name itself, nothing else.
    Exact = 0,
    /// Every name strictly below the name, not the name itself (`*.example.com`).
    Subdomains = 1,
}

impl DomainKind {
    /// The kind's tag in the canonical bytes.
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// The kind of a tag, if any.
    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(DomainKind::Exact),
            1 => Some(DomainKind::Subdomains),
            _ => None,
        }
    }
}

/// A domain selector of a rule: an exact name, or `*.` and a suffix.
///
/// Patterns order exact patterns before suffixes, then by ASCII name.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DomainPattern {
    kind: DomainKind,
    name: DomainName,
}

impl DomainPattern {
    /// Parses a pattern: `*` is allowed only as a whole leading label.
    pub fn parse(text: &str) -> Result<Self> {
        match text.strip_prefix("*.") {
            Some(suffix) => match normalize(suffix) {
                Ok(name) => Ok(DomainPattern::subdomains(DomainName(name))),
                Err(reason) => InvalidDomainSnafu {
                    domain: text,
                    reason,
                }
                .fail(),
            },
            None => DomainName::parse(text).map(DomainPattern::exact),
        }
    }

    /// A pattern that matches `name` only.
    pub fn exact(name: DomainName) -> Self {
        DomainPattern {
            kind: DomainKind::Exact,
            name,
        }
    }

    /// A pattern that matches every name strictly below `name`.
    pub fn subdomains(name: DomainName) -> Self {
        DomainPattern {
            kind: DomainKind::Subdomains,
            name,
        }
    }

    /// The pattern's kind.
    pub fn kind(&self) -> DomainKind {
        self.kind
    }

    /// The pattern's name (the suffix of a `*.` pattern).
    pub fn name(&self) -> &DomainName {
        &self.name
    }

    /// Whether the pattern matches `name`.
    pub fn matches(&self, name: &DomainName) -> bool {
        match self.kind {
            DomainKind::Exact => self.name == *name,
            DomainKind::Subdomains => name.is_strictly_below(&self.name),
        }
    }
}

impl fmt::Display for DomainPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            DomainKind::Exact => write!(f, "{}", self.name),
            DomainKind::Subdomains => write!(f, "*.{}", self.name),
        }
    }
}

impl fmt::Debug for DomainPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.to_string())
    }
}

impl FromStr for DomainPattern {
    type Err = crate::PolicyError;

    fn from_str(text: &str) -> Result<Self> {
        DomainPattern::parse(text)
    }
}

impl Serialize for DomainPattern {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for DomainPattern {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <Cow<'de, str>>::deserialize(deserializer)?;
        DomainPattern::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// Whether any pattern of `patterns` matches `name`. `patterns` is sorted and deduplicated, as a
/// normalized rule holds them: exact patterns by name, then suffixes by name.
pub(crate) fn matches_any(patterns: &[DomainPattern], name: &DomainName) -> bool {
    let split = patterns.partition_point(|pattern| pattern.kind == DomainKind::Exact);
    let (exact, subdomains) = patterns.split_at(split);
    if exact
        .binary_search_by(|pattern| pattern.name.as_str().cmp(name.as_str()))
        .is_ok()
    {
        return true;
    }
    if subdomains.is_empty() {
        return false;
    }
    name.parents().any(|parent| {
        subdomains
            .binary_search_by(|pattern| pattern.name.as_str().cmp(parent))
            .is_ok()
    })
}

/// Normalizes a name, or gives the reason it is refused.
fn normalize(text: &str) -> std::result::Result<Box<str>, &'static str> {
    let text = text.strip_suffix('.').unwrap_or(text);
    if text.is_empty() {
        return Err("the name is empty");
    }
    let lowered: Cow<'_, str> = if text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Cow::Owned(text.to_ascii_lowercase())
    } else {
        Cow::Borrowed(text)
    };
    let ascii = if is_plain_ascii(&lowered) {
        lowered
    } else {
        match idna::domain_to_ascii_cow(text.as_bytes(), AsciiDenyList::EMPTY) {
            Ok(mapped) if mapped.bytes().any(|byte| byte.is_ascii_uppercase()) => {
                Cow::Owned(mapped.to_ascii_lowercase())
            }
            Ok(mapped) => Cow::Owned(mapped.into_owned()),
            Err(_) => return Err("not a valid internationalized name"),
        }
    };
    if ascii.parse::<IpAddr>().is_ok() {
        return Err("an IP address is no name: a rule names it as a network");
    }
    check_labels(&ascii)?;
    Ok(ascii.into_owned().into_boxed_str())
}

/// A name of lowercase letters, digits, dots and hyphens with no `--` at the third and fourth
/// position of any label: taken as it is, without the UTS #46 mapping.
fn is_plain_ascii(name: &str) -> bool {
    name.bytes().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'.'
    }) && name
        .split('.')
        .all(|label| label.as_bytes().get(2..4) != Some(b"--"))
}

/// Checks the length of a mapped name and that each label is 1 to 63 letters, digits and
/// interior hyphens.
fn check_labels(name: &str) -> std::result::Result<(), &'static str> {
    if name.len() > MAX_NAME_LEN {
        return Err("the name is longer than 253 bytes");
    }
    for label in name.split('.') {
        let bytes = label.as_bytes();
        let (Some(&first), Some(&last)) = (bytes.first(), bytes.last()) else {
            return Err("a label is empty");
        };
        if bytes.len() > MAX_LABEL_LEN {
            return Err("a label is longer than 63 bytes");
        }
        if !bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        {
            return Err("a label holds a character other than a letter, a digit or a hyphen");
        }
        if first == b'-' || last == b'-' {
            return Err("a label starts or ends with a hyphen");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "domain.test.rs"]
mod tests;

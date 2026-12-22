//! Small values the scheduling vocabulary shares: instants, domains, node keys and warm key texts.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use agentrun_identity::{InstanceId, NodeId};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Result, SchedulingError, invalid};
use crate::name::{Met, Name, Names};

/// An instant as Unix milliseconds. Every time the policy reads is a parameter of this type; the
/// crate never reads a clock.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct UnixMs(pub u64);

impl UnixMs {
    /// The instant `ms` milliseconds later, saturating.
    pub const fn plus(self, ms: u64) -> UnixMs {
        UnixMs(self.0.saturating_add(ms))
    }

    /// The milliseconds from `earlier` to this instant; 0 when `earlier` is later.
    pub const fn since(self, earlier: UnixMs) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

impl fmt::Display for UnixMs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}ms", self.0)
    }
}

/// The longest domain ID, in bytes.
pub const MAX_DOMAIN_ID_LEN: usize = 63;

/// A placement domain: 1 to 63 characters of `[a-z0-9-]`, first and last alphanumeric. Every
/// create carries its domain, and only nodes of that domain take it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DomainId(Name);

thread_local! {
    static MET: Met = const { Met::new(std::collections::BTreeSet::new()) };
}

static DOMAINS: Names = Names::new(&MET);

impl Default for DomainId {
    fn default() -> Self {
        DomainId::default_domain()
    }
}

impl DomainId {
    /// The domain of a node that names none.
    pub const DEFAULT: &'static str = "default";

    /// Parses a domain ID.
    pub fn parse(text: &str) -> Result<Self> {
        let bytes = text.as_bytes();
        let (Some(first), Some(last)) = (bytes.first(), bytes.last()) else {
            return invalid("domain ID", "empty");
        };
        if bytes.len() > MAX_DOMAIN_ID_LEN {
            return invalid("domain ID", "longer than 63 bytes");
        }
        let allowed = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        if !bytes.iter().all(|byte| allowed(byte) || *byte == b'-') {
            return invalid("domain ID", "a character outside [a-z0-9-]");
        }
        if !allowed(first) || !allowed(last) {
            return invalid("domain ID", "a hyphen at either end");
        }
        Ok(DomainId(DOMAINS.name(text)))
    }

    /// The default domain.
    pub fn default_domain() -> Self {
        DomainId(DOMAINS.name(Self::DEFAULT))
    }

    /// The ID's text.
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

macro_rules! text_value {
    ($name:ident) => {
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(self.as_str(), f)
            }
        }

        impl FromStr for $name {
            type Err = SchedulingError;

            fn from_str(text: &str) -> Result<Self> {
                $name::parse(text)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
                $name::parse(&text).map_err(serde::de::Error::custom)
            }
        }
    };
}

text_value!(DomainId);

impl fmt::Debug for DomainId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DomainId({})", self.as_str())
    }
}

/// A node as the engine's membership names it: its ID and its boot incarnation. A node that
/// restarts its host is another key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeKey {
    /// The node.
    pub node_id: NodeId,
    /// Its boot incarnation.
    pub incarnation: InstanceId,
}

impl NodeKey {
    /// The key of `node_id` at `incarnation`.
    pub fn new(node_id: NodeId, incarnation: InstanceId) -> Self {
        NodeKey {
            node_id,
            incarnation,
        }
    }
}

impl fmt::Display for NodeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.node_id, self.incarnation)
    }
}

/// The longest warm key text, in bytes: the bound of a warm key's canonical text.
pub const MAX_WARM_KEY_TEXT_LEN: usize = 240;

/// The text of a warm key, as the scheduler holds it: printable ASCII without spaces, 1 to 240
/// bytes. The scheduler compares keys and never parses one. A warm key is derived and parsed by
/// `agentrun_domain::WarmKey`; its canonical text (`WarmKey::as_str`) always makes a
/// `WarmKeyText`, so `WarmKeyText::parse(key.as_str())` is the conversion.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WarmKeyText(Arc<str>);

impl WarmKeyText {
    /// Parses a warm key's text.
    pub fn parse(text: &str) -> Result<Self> {
        Self::parse_shared(text.into())
    }

    /// Parses a warm key's text and keeps the copy it is given.
    pub fn parse_shared(text: Arc<str>) -> Result<Self> {
        if text.is_empty() || text.len() > MAX_WARM_KEY_TEXT_LEN {
            return invalid("warm key", "not 1 to 240 bytes");
        }
        if !text.bytes().all(|byte| byte.is_ascii_graphic()) {
            return invalid("warm key", "a byte that is not printable ASCII");
        }
        Ok(WarmKeyText(text))
    }

    /// The key's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

text_value!(WarmKeyText);

impl fmt::Debug for WarmKeyText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WarmKeyText({})", self.0)
    }
}

/// The former name of [`WarmKeyText`], kept only while its last users move to the new name.
pub type WarmKey = WarmKeyText;

#[cfg(test)]
#[path = "value.test.rs"]
mod tests;

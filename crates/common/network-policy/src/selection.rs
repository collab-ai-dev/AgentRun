//! Policy names and references, and a sandbox's selection of policy versions.

use std::borrow::Cow;
use std::collections::HashSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use snafu::{ResultExt, ensure};

use crate::document::{MAX_DOCUMENT_BYTES, PolicyDocument};
use crate::error::{
    DocumentTooLargeSnafu, DuplicateReferenceSnafu, InvalidNameSnafu, ParseSnafu, PolicyError,
    Result, TooManyReferencesSnafu,
};
use crate::rule::present;

/// The most named references a selection holds, restrictions and grants together.
pub const MAX_REFERENCES: usize = 16;

/// The longest policy ID and the longest version, in bytes.
pub const MAX_NAME_LEN: usize = 64;

/// A tenant's policy ID: a lowercase letter, then up to 63 lowercase letters, digits, `_` and `-`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PolicyId(Box<str>);

impl PolicyId {
    /// Parses a policy ID.
    pub fn parse(text: &str) -> Result<Self> {
        let bytes = text.as_bytes();
        let valid = bytes.len() <= MAX_NAME_LEN
            && bytes.first().is_some_and(u8::is_ascii_lowercase)
            && bytes.iter().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            });
        ensure!(
            valid,
            InvalidNameSnafu {
                kind: "policy ID",
                text
            }
        );
        Ok(PolicyId(text.into()))
    }

    /// The ID's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A version of a policy, named exactly: a letter or digit, then up to 63 letters, digits, `.`,
/// `_` and `-`. A version is a fixed label; no version floats to another.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PolicyVersion(Box<str>);

impl PolicyVersion {
    /// Parses a version.
    pub fn parse(text: &str) -> Result<Self> {
        let bytes = text.as_bytes();
        let valid = bytes.len() <= MAX_NAME_LEN
            && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            && bytes
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
        ensure!(
            valid,
            InvalidNameSnafu {
                kind: "policy version",
                text
            }
        );
        Ok(PolicyVersion(text.into()))
    }

    /// The version's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

macro_rules! text_name {
    ($name:ident) => {
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(&*self.0, f)
            }
        }

        impl FromStr for $name {
            type Err = PolicyError;

            fn from_str(text: &str) -> Result<Self> {
                $name::parse(text)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(&self.0)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = <Cow<'de, str>>::deserialize(deserializer)?;
                $name::parse(&text).map_err(serde::de::Error::custom)
            }
        }
    };
}

text_name!(PolicyId);
text_name!(PolicyVersion);

/// A reference to one exact version of a tenant's policy.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyReference {
    /// The policy.
    pub policy_id: PolicyId,
    /// Its exact version.
    pub version: PolicyVersion,
}

impl PolicyReference {
    /// A reference to `version` of `policy_id`.
    pub fn new(policy_id: PolicyId, version: PolicyVersion) -> Self {
        PolicyReference { policy_id, version }
    }
}

impl fmt::Display for PolicyReference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.policy_id, self.version)
    }
}

/// A sandbox's choice of policies.
///
/// The restrictions intersect; the grants form one union intersected with every restriction; the
/// inline content intersects. A missing grant list is neutral; an explicitly empty one allows
/// nothing. An empty selection (no restriction, no grant list, no inline content) allows
/// everything the tenant's ceiling and the node's deny set leave. Every reference names an exact
/// version, at most [`MAX_REFERENCES`] in all, and none twice in one list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Selection {
    restrictions: Vec<PolicyReference>,
    grants: Option<Vec<PolicyReference>>,
    inline: Option<PolicyDocument>,
}

impl Selection {
    /// A selection from its parts, validated.
    pub fn new(
        restrictions: Vec<PolicyReference>,
        grants: Option<Vec<PolicyReference>>,
        inline: Option<PolicyDocument>,
    ) -> Result<Self> {
        let count = restrictions.len() + grants.as_ref().map_or(0, Vec::len);
        ensure!(
            count <= MAX_REFERENCES,
            TooManyReferencesSnafu {
                count,
                limit: MAX_REFERENCES
            }
        );
        check_unique("restrictions", &restrictions)?;
        if let Some(grants) = &grants {
            check_unique("grants", grants)?;
        }
        Ok(Selection {
            restrictions,
            grants,
            inline,
        })
    }

    /// The empty selection.
    pub fn empty() -> Self {
        Selection::default()
    }

    /// Parses and validates a serialized (JSON) selection.
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_DOCUMENT_BYTES,
            DocumentTooLargeSnafu {
                size: bytes.len(),
                limit: MAX_DOCUMENT_BYTES
            }
        );
        let wire: WireSelection =
            serde_json::from_slice(bytes).context(ParseSnafu { what: "selection" })?;
        Selection::new(wire.restrictions, wire.grants, wire.inline)
    }

    /// The restrictions, which intersect.
    pub fn restrictions(&self) -> &[PolicyReference] {
        &self.restrictions
    }

    /// The grants, one union; `None` when the selection names no grant list.
    pub fn grants(&self) -> Option<&[PolicyReference]> {
        self.grants.as_deref()
    }

    /// The inline content, which intersects.
    pub fn inline(&self) -> Option<&PolicyDocument> {
        self.inline.as_ref()
    }

    /// Every named reference: restrictions, then grants.
    pub fn references(&self) -> impl Iterator<Item = &PolicyReference> {
        self.restrictions.iter().chain(self.grants.iter().flatten())
    }

    /// Whether the selection constrains nothing.
    pub fn is_empty(&self) -> bool {
        self.restrictions.is_empty() && self.grants.is_none() && self.inline.is_none()
    }
}

fn check_unique(list: &'static str, references: &[PolicyReference]) -> Result<()> {
    let mut seen = HashSet::with_capacity(references.len());
    for reference in references {
        ensure!(
            seen.insert(reference),
            DuplicateReferenceSnafu {
                list,
                reference: reference.to_string()
            }
        );
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireSelection {
    restrictions: Vec<PolicyReference>,
    #[serde(default, deserialize_with = "present")]
    grants: Option<Vec<PolicyReference>>,
    #[serde(default, deserialize_with = "present")]
    inline: Option<PolicyDocument>,
}

impl<'de> Deserialize<'de> for Selection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = WireSelection::deserialize(deserializer)?;
        Selection::new(wire.restrictions, wire.grants, wire.inline)
            .map_err(serde::de::Error::custom)
    }
}

impl Serialize for Selection {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct View<'a> {
            restrictions: &'a [PolicyReference],
            #[serde(skip_serializing_if = "Option::is_none")]
            grants: Option<&'a [PolicyReference]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            inline: Option<&'a PolicyDocument>,
        }
        View {
            restrictions: &self.restrictions,
            grants: self.grants.as_deref(),
            inline: self.inline.as_ref(),
        }
        .serialize(serializer)
    }
}

#[cfg(test)]
#[path = "selection.test.rs"]
mod tests;

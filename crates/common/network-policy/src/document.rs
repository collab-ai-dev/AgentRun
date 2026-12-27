//! The policy document: parsing, validation, normalization and judging by one document.

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize, Serializer};
use snafu::{ResultExt, ensure};

use crate::canonical::{self, CanonicalBytes, PolicyDigest};
use crate::domain::DomainName;
use crate::error::{
    AllowRulesSnafu, DocumentTooLargeSnafu, NormalizedTooLargeSnafu, ParseSnafu, PolicyError,
    Result, TooManyRulesSnafu,
};
use crate::rule::{Flow, MatchRule, Transport, WireRule, WireRuleView, present};

/// The largest serialized document, and the largest normalized one, in bytes.
pub const MAX_DOCUMENT_BYTES: usize = 1 << 20;

/// The most rules of the allow list, and of the deny list.
pub const MAX_RULES: usize = 1_024;

/// What a document allows before its denies apply. The discriminant of the mode is its tag in the
/// canonical bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Allow {
    /// Every destination.
    Unrestricted,
    /// No destination.
    None,
    /// The destinations a rule selects, and nothing else. Never empty.
    Rules(Vec<MatchRule>),
}

impl Allow {
    /// The mode's tag in the canonical bytes.
    pub fn tag(&self) -> u8 {
        self.mode().tag()
    }

    /// The mode, without its rules.
    pub fn mode(&self) -> AllowMode {
        match self {
            Allow::Unrestricted => AllowMode::Unrestricted,
            Allow::None => AllowMode::None,
            Allow::Rules(_) => AllowMode::Rules,
        }
    }

    /// The allow rules; empty unless the mode is `rules`.
    pub fn rules(&self) -> &[MatchRule] {
        match self {
            Allow::Rules(rules) => rules,
            Allow::Unrestricted | Allow::None => &[],
        }
    }
}

/// The mode of an allow list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AllowMode {
    /// Every destination.
    Unrestricted = 0,
    /// No destination.
    None = 1,
    /// The destinations the rules select.
    Rules = 2,
}

impl AllowMode {
    /// The mode's tag in the canonical bytes.
    pub const fn tag(self) -> u8 {
        self as u8
    }
}

/// What the node records of each flow and DNS query a policy judges. Levels order from `none`
/// to `full`; a composition records at the highest level of its documents.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Audit {
    /// Nothing.
    #[default]
    None = 0,
    /// Each decision and each flow's end, never a payload.
    Metadata = 1,
    /// Also the names of an HTTP request's headers.
    Full = 2,
}

impl Audit {
    /// The level's tag in the canonical bytes.
    pub const fn tag(self) -> u8 {
        self as u8
    }

    /// The level of a tag, if any.
    pub const fn from_tag(tag: u8) -> Option<Self> {
        match tag {
            0 => Some(Audit::None),
            1 => Some(Audit::Metadata),
            2 => Some(Audit::Full),
            _ => None,
        }
    }
}

/// What a policy decides for a flow, a DNS query or a DNS answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// Allowed.
    Allowed,
    /// An explicit deny rule selects it; a deny overrides every grant.
    Denied,
    /// No grant allows it.
    NotAllowed,
}

impl Verdict {
    /// Whether the verdict allows.
    pub const fn is_allowed(self) -> bool {
        matches!(self, Verdict::Allowed)
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Verdict::Allowed => "allowed",
            Verdict::Denied => "denied",
            Verdict::NotAllowed => "not_allowed",
        })
    }
}

/// A validated, normalized policy document: a finite immutable policy with no references.
///
/// The rules of each list are normalized, sorted and deduplicated, and the normalized form fits
/// [`MAX_DOCUMENT_BYTES`] in its canonical bytes. Two documents with the same meaning compare
/// equal and have the same canonical bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PolicyDocument {
    allow: Allow,
    deny: Vec<MatchRule>,
    audit: Audit,
}

impl PolicyDocument {
    /// A document from its parts, normalized: `rules` holds at least one rule, each list at most
    /// [`MAX_RULES`], and the normalized form fits [`MAX_DOCUMENT_BYTES`].
    pub fn new(allow: Allow, deny: Vec<MatchRule>, audit: Audit) -> Result<Self> {
        let allow = match allow {
            Allow::Rules(rules) => {
                ensure!(!rules.is_empty(), AllowRulesSnafu);
                Allow::Rules(normalize_rules("allow", rules)?)
            }
            other => other,
        };
        let deny = normalize_rules("deny", deny)?;
        let document = PolicyDocument { allow, deny, audit };
        let size = document.encoded_len();
        ensure!(
            size <= MAX_DOCUMENT_BYTES,
            NormalizedTooLargeSnafu {
                size,
                limit: MAX_DOCUMENT_BYTES
            }
        );
        Ok(document)
    }

    /// Parses, validates and normalizes a serialized (JSON) document. Unknown fields, a `null`
    /// in place of a field, and an explicitly empty list are refused.
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_DOCUMENT_BYTES,
            DocumentTooLargeSnafu {
                size: bytes.len(),
                limit: MAX_DOCUMENT_BYTES
            }
        );
        let wire: WireDocument =
            serde_json::from_slice(bytes).context(ParseSnafu { what: "document" })?;
        PolicyDocument::try_from(wire)
    }

    /// The allow list.
    pub fn allow(&self) -> &Allow {
        &self.allow
    }

    /// The deny rules, normalized.
    pub fn deny(&self) -> &[MatchRule] {
        &self.deny
    }

    /// The audit level.
    pub fn audit(&self) -> Audit {
        self.audit
    }

    /// Whether any rule, allow or deny, names a domain.
    pub fn has_domain_rules(&self) -> bool {
        self.allow
            .rules()
            .iter()
            .chain(self.deny.iter())
            .any(MatchRule::has_domains)
    }

    /// The canonical bytes of the document.
    pub fn canonical_bytes(&self) -> CanonicalBytes {
        canonical::encode(self)
    }

    /// The content digest: SHA-256 of the canonical bytes.
    pub fn digest(&self) -> PolicyDigest {
        self.canonical_bytes().digest()
    }

    /// About how many bytes the document holds in memory: several times its canonical ones where
    /// its names are short, or it lists addresses.
    pub fn footprint(&self) -> usize {
        let rules = self.allow.rules().iter().chain(&self.deny);
        size_of::<PolicyDocument>() + rules.map(MatchRule::footprint).sum::<usize>()
    }

    /// The length of the canonical bytes.
    pub fn encoded_len(&self) -> usize {
        let rules = |rules: &[MatchRule]| -> usize {
            4 + rules.iter().map(MatchRule::encoded_len).sum::<usize>()
        };
        let allow = match &self.allow {
            Allow::Rules(list) => rules(list),
            Allow::Unrestricted | Allow::None => 0,
        };
        canonical::HEADER.len() + 1 + allow + rules(&self.deny) + 1
    }

    /// Judges a flow by this document alone: an explicit deny wins, then the allow list decides.
    pub fn judge_flow(&self, flow: &Flow<'_>) -> Verdict {
        if self.denies_flow(flow) {
            Verdict::Denied
        } else if self.allows_flow(flow) {
            Verdict::Allowed
        } else {
            Verdict::NotAllowed
        }
    }

    /// Judges a DNS query name before it is forwarded.
    ///
    /// A deny acts on a query only where its transport is `any` and it names domains only (a deny
    /// with CIDRs acts once the answer's addresses are known). The name passes the allow list
    /// where a rule's domains match it, or where a rule names no domains: the answers are then
    /// judged against that rule's CIDRs. Transport and ports are ignored.
    pub fn judge_query(&self, name: &DomainName) -> Verdict {
        if self.denies_query(name) {
            Verdict::Denied
        } else if self.passes_query(name) {
            Verdict::Allowed
        } else {
            Verdict::NotAllowed
        }
    }

    /// Judges one address of a DNS answer to the query `name`, as a (name, address) pair.
    ///
    /// A deny acts where its transport is `any` and its selectors hold the pair. The allow list
    /// allows the pair where a rule's selectors hold it, ignoring transport and ports.
    pub fn judge_answer(&self, name: &DomainName, address: IpAddr) -> Verdict {
        if self.denies_answer(name, address) {
            Verdict::Denied
        } else if self.allows_answer(name, address) {
            Verdict::Allowed
        } else {
            Verdict::NotAllowed
        }
    }

    pub(crate) fn denies_flow(&self, flow: &Flow<'_>) -> bool {
        self.deny.iter().any(|rule| rule.matches(flow))
    }

    pub(crate) fn allows_flow(&self, flow: &Flow<'_>) -> bool {
        match &self.allow {
            Allow::Unrestricted => true,
            Allow::None => false,
            Allow::Rules(rules) => rules.iter().any(|rule| rule.matches(flow)),
        }
    }

    pub(crate) fn denies_query(&self, name: &DomainName) -> bool {
        self.deny.iter().any(|rule| {
            rule.transport() == Transport::Any && rule.cidrs().is_empty() && rule.matches_name(name)
        })
    }

    pub(crate) fn passes_query(&self, name: &DomainName) -> bool {
        match &self.allow {
            Allow::Unrestricted => true,
            Allow::None => false,
            Allow::Rules(rules) => rules
                .iter()
                .any(|rule| !rule.has_domains() || rule.matches_name(name)),
        }
    }

    pub(crate) fn denies_answer(&self, name: &DomainName, address: IpAddr) -> bool {
        self.deny.iter().any(|rule| {
            rule.transport() == Transport::Any && rule.matches_destination(Some(name), address)
        })
    }

    pub(crate) fn allows_answer(&self, name: &DomainName, address: IpAddr) -> bool {
        match &self.allow {
            Allow::Unrestricted => true,
            Allow::None => false,
            Allow::Rules(rules) => rules
                .iter()
                .any(|rule| rule.matches_destination(Some(name), address)),
        }
    }
}

fn normalize_rules(list: &'static str, mut rules: Vec<MatchRule>) -> Result<Vec<MatchRule>> {
    ensure!(
        rules.len() <= MAX_RULES,
        TooManyRulesSnafu {
            list,
            count: rules.len(),
            limit: MAX_RULES
        }
    );
    rules.sort_unstable();
    rules.dedup();
    Ok(rules)
}

/// A document as the wire spells it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WireDocument {
    allow: WireAllow,
    deny: Vec<WireRule>,
    #[serde(default)]
    audit: Audit,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireAllow {
    mode: AllowMode,
    #[serde(default, deserialize_with = "present")]
    rules: Option<Vec<WireRule>>,
}

impl TryFrom<WireDocument> for PolicyDocument {
    type Error = PolicyError;

    fn try_from(wire: WireDocument) -> Result<Self> {
        let rules = match (wire.allow.mode, wire.allow.rules) {
            (AllowMode::Rules, Some(rules)) if !rules.is_empty() => Some(rules),
            (AllowMode::Unrestricted | AllowMode::None, None) => None,
            _ => return AllowRulesSnafu.fail(),
        };
        // The counts are checked before any rule is parsed.
        for (list, count) in [
            ("allow", rules.as_ref().map_or(0, Vec::len)),
            ("deny", wire.deny.len()),
        ] {
            ensure!(
                count <= MAX_RULES,
                TooManyRulesSnafu {
                    list,
                    count,
                    limit: MAX_RULES
                }
            );
        }
        let allow = match (wire.allow.mode, rules) {
            (AllowMode::Rules, Some(rules)) => Allow::Rules(
                rules
                    .into_iter()
                    .map(MatchRule::try_from)
                    .collect::<Result<_>>()?,
            ),
            (AllowMode::None, _) => Allow::None,
            _ => Allow::Unrestricted,
        };
        let deny = wire
            .deny
            .into_iter()
            .map(MatchRule::try_from)
            .collect::<Result<_>>()?;
        PolicyDocument::new(allow, deny, wire.audit)
    }
}

impl<'de> Deserialize<'de> for PolicyDocument {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = WireDocument::deserialize(deserializer)?;
        PolicyDocument::try_from(wire).map_err(serde::de::Error::custom)
    }
}

impl Serialize for PolicyDocument {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct AllowView<'a> {
            mode: AllowMode,
            #[serde(skip_serializing_if = "Option::is_none")]
            rules: Option<Vec<WireRuleView<'a>>>,
        }
        #[derive(Serialize)]
        struct DocumentView<'a> {
            allow: AllowView<'a>,
            deny: Vec<WireRuleView<'a>>,
            audit: Audit,
        }
        let rules = match &self.allow {
            Allow::Rules(rules) => Some(rules.iter().map(WireRuleView::from).collect()),
            Allow::Unrestricted | Allow::None => None,
        };
        DocumentView {
            allow: AllowView {
                mode: self.allow.mode(),
                rules,
            },
            deny: self.deny.iter().map(WireRuleView::from).collect(),
            audit: self.audit,
        }
        .serialize(serializer)
    }
}

#[cfg(test)]
#[path = "document.test.rs"]
mod tests;

//! Template references: what a start, a warm profile or a record names as its template.

use std::fmt;
use std::str::FromStr;

use agentrun_identity::{TemplateName, TemplateVersion, TenantId};
use snafu::ResultExt;

use crate::error::{DomainError, IdentitySnafu, Result, invalid};
use crate::text::text_serde;

/// The most bytes of a template reference's text.
pub const TEMPLATE_REF_MAX_BYTES: usize = 256;

/// The most bytes of a node-local template name.
pub const LOCAL_TEMPLATE_NAME_MAX_BYTES: usize = 128;

const LOCAL_WHAT: &str = "node-local template name";

/// The name of a template a node's own configuration names (a standalone or development node):
/// 1 to 128 characters of `[a-z0-9._-]`, the first a letter or digit. It has no owner, no version,
/// no access rule and no warm stock, and the control plane never resolves it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocalTemplateName(Box<str>);

impl LocalTemplateName {
    /// Parses a bare name.
    pub fn parse(text: &str) -> Result<Self> {
        let b = text.as_bytes();
        if b.is_empty() || b.len() > LOCAL_TEMPLATE_NAME_MAX_BYTES {
            return invalid(LOCAL_WHAT, "a name is 1 to 128 characters");
        }
        if !b
            .iter()
            .all(|&c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-'))
        {
            return invalid(LOCAL_WHAT, "a character is outside [a-z0-9._-]");
        }
        if !b[0].is_ascii_alphanumeric() {
            return invalid(LOCAL_WHAT, "the first character is not a letter or digit");
        }
        Ok(LocalTemplateName(text.into()))
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for LocalTemplateName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for LocalTemplateName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LocalTemplateName({})", self.0)
    }
}

impl FromStr for LocalTemplateName {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        LocalTemplateName::parse(text)
    }
}

text_serde!(LocalTemplateName);

/// A reference to a template, in one of three spellings:
///
/// | Spelling | Meaning | Resolved by |
/// |---|---|---|
/// | `owner/name` | The registered name: a boot takes its latest version, a startup restore the highest version with a ready startup checkpoint | The API server's catalog |
/// | `owner/name@N` | Version `N` of the registered name | The API server's catalog |
/// | `name` | A template the node's own configuration names | The node |
///
/// A version never changes content: its start, its mount slots and its tools pin (one image of
/// one tools release, and the kernel of that release for its backend) belong to the version. So
/// `owner/name@N` names the same bytes and the same start forever, while `owner/name` follows the
/// name.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TemplatePin {
    /// A registered name, at whichever version the start resolves.
    Latest(TemplateName),
    /// One version of a registered name.
    Version(TemplateVersion),
    /// A node-local template.
    Local(LocalTemplateName),
}

impl TemplatePin {
    /// Parses a reference. Text with a `/` is a registered reference (`@N` names a version);
    /// text without one is a node-local name.
    pub fn parse(text: &str) -> Result<Self> {
        const WHAT: &str = "template reference";
        if text.is_empty() || text.len() > TEMPLATE_REF_MAX_BYTES {
            return invalid(WHAT, "a reference is 1 to 256 bytes");
        }
        if !text.contains('/') {
            return LocalTemplateName::parse(text).map(TemplatePin::Local);
        }
        if text.contains('@') {
            TemplateVersion::parse(text)
                .map(TemplatePin::Version)
                .context(IdentitySnafu { what: WHAT })
        } else {
            TemplateName::parse(text)
                .map(TemplatePin::Latest)
                .context(IdentitySnafu { what: WHAT })
        }
    }

    /// The registered name, or `None` for a node-local template.
    pub fn name(&self) -> Option<&TemplateName> {
        match self {
            TemplatePin::Latest(name) => Some(name),
            TemplatePin::Version(version) => Some(version.name()),
            TemplatePin::Local(_) => None,
        }
    }

    /// The owning tenant of a registered reference.
    pub fn owner(&self) -> Option<TenantId> {
        self.name().map(TemplateName::tenant)
    }

    /// The version number a reference pins, if it pins one.
    pub fn version(&self) -> Option<u32> {
        match self {
            TemplatePin::Version(version) => Some(version.version()),
            TemplatePin::Latest(_) | TemplatePin::Local(_) => None,
        }
    }

    /// Whether the reference names a registered template.
    pub const fn is_registered(&self) -> bool {
        !matches!(self, TemplatePin::Local(_))
    }

    /// The reference where only a registered template is accepted (a warm profile's source);
    /// a node-local name is refused.
    pub fn registered(self) -> Result<RegisteredPin> {
        match self {
            TemplatePin::Latest(name) => Ok(RegisteredPin::Latest(name)),
            TemplatePin::Version(version) => Ok(RegisteredPin::Version(version)),
            TemplatePin::Local(_) => invalid(
                "template reference",
                "a node-local name is refused where a registered template is required",
            ),
        }
    }
}

impl fmt::Display for TemplatePin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TemplatePin::Latest(name) => fmt::Display::fmt(name, f),
            TemplatePin::Version(version) => fmt::Display::fmt(version, f),
            TemplatePin::Local(name) => fmt::Display::fmt(name, f),
        }
    }
}

impl fmt::Debug for TemplatePin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TemplatePin({self})")
    }
}

impl FromStr for TemplatePin {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        TemplatePin::parse(text)
    }
}

impl From<RegisteredPin> for TemplatePin {
    fn from(pin: RegisteredPin) -> Self {
        match pin {
            RegisteredPin::Latest(name) => TemplatePin::Latest(name),
            RegisteredPin::Version(version) => TemplatePin::Version(version),
        }
    }
}

text_serde!(TemplatePin);

/// A reference to a registered template: `owner/name` or `owner/name@N`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegisteredPin {
    /// A registered name, at whichever version the start resolves.
    Latest(TemplateName),
    /// One version of a registered name.
    Version(TemplateVersion),
}

impl RegisteredPin {
    /// Parses `owner/name` or `owner/name@N`; a node-local name is refused.
    pub fn parse(text: &str) -> Result<Self> {
        TemplatePin::parse(text)?.registered()
    }

    /// The registered name.
    pub fn name(&self) -> &TemplateName {
        match self {
            RegisteredPin::Latest(name) => name,
            RegisteredPin::Version(version) => version.name(),
        }
    }

    /// The version number the reference pins, if it pins one.
    pub fn version(&self) -> Option<u32> {
        match self {
            RegisteredPin::Version(version) => Some(version.version()),
            RegisteredPin::Latest(_) => None,
        }
    }
}

impl fmt::Display for RegisteredPin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegisteredPin::Latest(name) => fmt::Display::fmt(name, f),
            RegisteredPin::Version(version) => fmt::Display::fmt(version, f),
        }
    }
}

impl fmt::Debug for RegisteredPin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RegisteredPin({self})")
    }
}

impl FromStr for RegisteredPin {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        RegisteredPin::parse(text)
    }
}

text_serde!(RegisteredPin);

/// Whether the tenant `reader` may read a version of `owner`'s: its owner, everybody where it is
/// published, and whom it is granted to.
pub fn template_readable(reader: &str, owner: &str, published: bool, grants: &[String]) -> bool {
    reader == owner || published || grants.iter().any(|granted| granted == reader)
}

#[cfg(test)]
#[path = "template.test.rs"]
mod tests;

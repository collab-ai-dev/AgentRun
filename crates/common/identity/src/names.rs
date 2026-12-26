//! Identities that are names: tenants, nodes, templates, tools releases and backends.

use std::fmt;
use std::str::FromStr;

use crate::base36::is_base36;
use crate::error::{IdentityError, Refusal, Result, refuse};
use crate::uuid::text_serde;

/// Checks a DNS-label-like name: 1 to `max` characters of `[a-z0-9-]`, first and last
/// alphanumeric.
fn check_label(kind: &'static str, text: &str, max: usize) -> Result<()> {
    let b = text.as_bytes();
    if b.is_empty() || b.len() > max {
        return refuse(kind, Refusal::InvalidLength);
    }
    if !b.iter().all(|&c| is_base36(c) || c == b'-') {
        return refuse(kind, Refusal::InvalidCharacter);
    }
    if !is_base36(b[0]) || !is_base36(b[b.len() - 1]) {
        return refuse(kind, Refusal::InvalidFormat);
    }
    Ok(())
}

/// Checks exactly 8 base36 characters.
fn check_base36_8(kind: &'static str, text: &str) -> Result<[u8; 8]> {
    let b = text.as_bytes();
    if b.len() != 8 {
        return refuse(kind, Refusal::InvalidLength);
    }
    if !b.iter().all(|&c| is_base36(c)) {
        return refuse(kind, Refusal::InvalidCharacter);
    }
    let mut out = [0u8; 8];
    out.copy_from_slice(b);
    Ok(out)
}

/// The words a draw reads at most. A uniform source gives a value out of range with probability
/// 0.36, so 64 in a row do not happen in the life of a cell.
pub const DRAWS_MAX: usize = 64;

macro_rules! base36_8 {
    ($(#[$meta:meta])* $name:ident, $kind:literal) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name([u8; 8]);

        impl $name {
            /// Parses exactly 8 characters of `[0-9a-z]`.
            pub fn parse(text: &str) -> Result<Self> {
                check_base36_8($kind, text).map($name)
            }

            /// The identity of 8 ASCII bytes, checked.
            pub fn from_ascii(bytes: [u8; 8]) -> Result<Self> {
                if bytes.iter().all(|&c| is_base36(c)) {
                    Ok($name(bytes))
                } else {
                    refuse($kind, Refusal::InvalidCharacter)
                }
            }

            /// The 8 ASCII bytes.
            pub const fn as_ascii(&self) -> &[u8; 8] {
                &self.0
            }

            /// The identity as text.
            pub fn as_str(&self) -> &str {
                // The bytes are base36 ASCII by construction.
                std::str::from_utf8(&self.0).unwrap_or_default()
            }

            /// The identity of a value in `[0, 36^8)`, as 8 fixed-width base36 characters.
            pub fn from_value(mut value: u64) -> Option<Self> {
                if value >= 36u64.pow(8) {
                    return None;
                }
                let mut out = [b'0'; 8];
                for slot in out.iter_mut().rev() {
                    *slot = crate::base36::ALPHABET[(value % 36) as usize];
                    value /= 36;
                }
                Some($name(out))
            }

            /// A uniform draw from `[0, 36^8)`: the low 42 bits of a random word, and of the next
            /// word while they are not below `36^8`. A remainder would favour small values. `None`
            /// when the source gave [`DRAWS_MAX`] words out of range, as only a broken one does.
            pub fn draw<E>(
                mut word: impl FnMut() -> std::result::Result<u64, E>,
            ) -> std::result::Result<Option<Self>, E> {
                for _ in 0..DRAWS_MAX {
                    let value = word()? & ((1 << 42) - 1);
                    if let Some(drawn) = Self::from_value(value) {
                        return Ok(Some(drawn));
                    }
                }
                Ok(None)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.as_str())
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

base36_8!(
    /// A tenant ID: 8 base36 characters, drawn uniformly from `[0, 36^8)`; never reused.
    TenantId,
    "tenant ID"
);

base36_8!(
    /// A node tag: 8 base36 characters a node draws once for its node ID. A routing hint in a
    /// sandbox ID; it never decides an owner.
    NodeTag,
    "node tag"
);

macro_rules! string_name {
    ($(#[$meta:meta])* $name:ident, $kind:literal, $check:expr) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            /// Parses the name.
            pub fn parse(text: &str) -> Result<Self> {
                let check: fn(&str) -> Result<()> = $check;
                check(text)?;
                Ok($name(text.to_owned()))
            }

            /// The name as text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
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

string_name!(
    /// A tenant name: 1 to 63 characters of `[a-z0-9-]`, first and last alphanumeric.
    TenantName,
    "tenant name",
    |text| check_label("tenant name", text, 63)
);

string_name!(
    /// A node ID: 1 to 63 characters of `[a-z0-9-]`, first and last alphanumeric.
    NodeId,
    "node ID",
    |text| check_label("node ID", text, 63)
);

string_name!(
    /// A tools release: 1 to 64 characters, the first of `[a-z0-9]`, the rest of `[a-z0-9._-]`.
    ToolsRelease,
    "tools release",
    check_tools_release
);

fn check_tools_release(text: &str) -> Result<()> {
    const KIND: &str = "tools release";
    let b = text.as_bytes();
    if b.is_empty() || b.len() > 64 {
        return refuse(KIND, Refusal::InvalidLength);
    }
    if !is_base36(b[0]) {
        return refuse(KIND, Refusal::InvalidCharacter);
    }
    if !b[1..]
        .iter()
        .all(|&c| is_base36(c) || matches!(c, b'.' | b'_' | b'-'))
    {
        return refuse(KIND, Refusal::InvalidCharacter);
    }
    Ok(())
}

/// Checks a template's own name: 1 to 128 characters of `[a-z0-9._-]`, first alphanumeric.
fn check_template_local_name(text: &str) -> Result<()> {
    const KIND: &str = "template name";
    let b = text.as_bytes();
    if b.is_empty() || b.len() > 128 {
        return refuse(KIND, Refusal::InvalidLength);
    }
    if !b
        .iter()
        .all(|&c| is_base36(c) || matches!(c, b'.' | b'_' | b'-'))
    {
        return refuse(KIND, Refusal::InvalidCharacter);
    }
    if !is_base36(b[0]) {
        return refuse(KIND, Refusal::InvalidFormat);
    }
    Ok(())
}

/// A template name: `{tenant}/{name}`, the routes' `{owner}/{name}` with the owner the tenant
/// ID.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TemplateName {
    tenant: TenantId,
    name: String,
}

impl TemplateName {
    /// A template name of `tenant` with its own `name`.
    pub fn new(tenant: TenantId, name: &str) -> Result<Self> {
        check_template_local_name(name)?;
        Ok(TemplateName {
            tenant,
            name: name.to_owned(),
        })
    }

    /// Parses `{tenant}/{name}`.
    pub fn parse(text: &str) -> Result<Self> {
        let Some((tenant, name)) = text.split_once('/') else {
            return refuse("template name", Refusal::InvalidFormat);
        };
        TemplateName::new(TenantId::parse(tenant)?, name)
    }

    /// The owning tenant.
    pub const fn tenant(&self) -> TenantId {
        self.tenant
    }

    /// The template's own name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl fmt::Display for TemplateName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.tenant, self.name)
    }
}

impl fmt::Debug for TemplateName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TemplateName({self})")
    }
}

impl FromStr for TemplateName {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        TemplateName::parse(text)
    }
}

text_serde!(TemplateName);

/// A template version: `{tenant}/{name}@{n}`, `n` a u32 from 1. A version is immutable.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TemplateVersion {
    name: TemplateName,
    version: u32,
}

impl TemplateVersion {
    /// Version `version` of `name`; 0 is refused.
    pub fn new(name: TemplateName, version: u32) -> Result<Self> {
        if version == 0 {
            return refuse("template version", Refusal::OutOfRange);
        }
        Ok(TemplateVersion { name, version })
    }

    /// Parses `{tenant}/{name}@{n}`.
    pub fn parse(text: &str) -> Result<Self> {
        let Some((name, n)) = text.rsplit_once('@') else {
            return refuse("template version", Refusal::InvalidFormat);
        };
        let version = parse_u64_text("template version", n)?;
        let Ok(version) = u32::try_from(version) else {
            return refuse("template version", Refusal::OutOfRange);
        };
        TemplateVersion::new(TemplateName::parse(name)?, version)
    }

    /// The template name.
    pub fn name(&self) -> &TemplateName {
        &self.name
    }

    /// The version number, from 1.
    pub const fn version(&self) -> u32 {
        self.version
    }
}

impl fmt::Display for TemplateVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}@{}", self.name, self.version)
    }
}

impl fmt::Debug for TemplateVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TemplateVersion({self})")
    }
}

impl FromStr for TemplateVersion {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        TemplateVersion::parse(text)
    }
}

text_serde!(TemplateVersion);

/// Parses u64 text: decimal, no sign, no leading zero except for `0`.
pub fn parse_u64_text(kind: &'static str, text: &str) -> Result<u64> {
    let b = text.as_bytes();
    if b.is_empty() || b.len() > 20 {
        return refuse(kind, Refusal::InvalidLength);
    }
    if !b.iter().all(u8::is_ascii_digit) {
        return refuse(kind, Refusal::InvalidCharacter);
    }
    if b.len() > 1 && b[0] == b'0' {
        return refuse(kind, Refusal::InvalidFormat);
    }
    text.parse::<u64>()
        .or_else(|_| refuse(kind, Refusal::OutOfRange))
}

/// The VMM kind a backend ID names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BackendKind {
    Firecracker,
    CloudHypervisor,
}

impl BackendKind {
    const fn prefix(self) -> &'static str {
        match self {
            BackendKind::Firecracker => "fc-",
            BackendKind::CloudHypervisor => "ch-",
        }
    }
}

/// A backend ID: `fc-` or `ch-`, 16 lower-case hex digits (a random u64 the control process
/// draws at each start), `-`, and the decimal sequence of the VMMs it starts, from 1. It names
/// one VMM's run directory and cgroup leaf.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BackendId {
    kind: BackendKind,
    start: u64,
    sequence: u64,
}

impl BackendId {
    /// The backend ID of the `sequence`th VMM (from 1) a control process start `start` made.
    pub fn new(kind: BackendKind, start: u64, sequence: u64) -> Result<Self> {
        if sequence == 0 {
            return refuse("backend ID", Refusal::OutOfRange);
        }
        Ok(BackendId {
            kind,
            start,
            sequence,
        })
    }

    /// Parses a backend ID.
    pub fn parse(text: &str) -> Result<Self> {
        const KIND: &str = "backend ID";
        let kind = if text.starts_with("fc-") {
            BackendKind::Firecracker
        } else if text.starts_with("ch-") {
            BackendKind::CloudHypervisor
        } else {
            return refuse(KIND, Refusal::InvalidFormat);
        };
        let rest = &text[3..];
        let Some((hex, sequence)) = rest.split_once('-') else {
            return refuse(KIND, Refusal::InvalidFormat);
        };
        if hex.len() != 16 {
            return refuse(KIND, Refusal::InvalidLength);
        }
        if !hex.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            return refuse(KIND, Refusal::InvalidCharacter);
        }
        let start = u64::from_str_radix(hex, 16).or_else(|_| refuse(KIND, Refusal::OutOfRange))?;
        let sequence = parse_u64_text(KIND, sequence)?;
        BackendId::new(kind, start, sequence)
    }

    /// The VMM kind.
    pub const fn kind(&self) -> BackendKind {
        self.kind
    }

    /// The random u64 of the control process start that made it.
    pub const fn start(&self) -> u64 {
        self.start
    }

    /// The sequence of the VMM among those its start made, from 1.
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }
}

impl fmt::Display for BackendId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{:016x}-{}",
            self.kind().prefix(),
            self.start,
            self.sequence
        )
    }
}

impl fmt::Debug for BackendId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BackendId({self})")
    }
}

impl FromStr for BackendId {
    type Err = IdentityError;

    fn from_str(text: &str) -> Result<Self> {
        BackendId::parse(text)
    }
}

text_serde!(BackendId);

#[cfg(test)]
#[path = "names.test.rs"]
mod tests;

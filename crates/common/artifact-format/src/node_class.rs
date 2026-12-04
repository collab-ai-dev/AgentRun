//! A node class: the restore format key and CPU template a startup checkpoint is built for.

use crate::error::{Result, check_limit, invalid};
use crate::json::{Reader, Writer};
use crate::names::{MAX_SHORT_TEXT, check_text};

/// The separator of a restore format family's parts (U+001F), which no part may contain.
pub const FAMILY_SEPARATOR: char = '\u{1f}';
/// The longest restore format family.
pub const MAX_FAMILY_BYTES: usize = 512;
/// The largest revision (the wire's non-negative int64).
pub const MAX_REVISION: u64 = i64::MAX as u64;

/// The kind of vCPU a saved state comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Virt {
    Hardware,
    Pvm,
}

impl Virt {
    /// The text of the kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            Virt::Hardware => "hardware",
            Virt::Pvm => "pvm",
        }
    }
}

/// The state family of a restore format: a versioned format or a build.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum StateFamily {
    /// `v<major>`, the revision being the minor.
    Versioned { major: u64 },
    /// `b<build id>`, the revision 0.
    Build { id: String },
}

/// A restore format key, projected to a family that must match and a revision the reader must
/// reach.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RestoreFormat {
    family: String,
    revision: u64,
    virt: Option<Virt>,
}

impl RestoreFormat {
    /// The format of these parts: the family is the layout tag, the KVM ABI class and the state
    /// family joined by U+001F.
    pub fn new(
        layout_tag: &str,
        kvm_abi_class: &str,
        state: &StateFamily,
        revision: u64,
        virt: Option<Virt>,
    ) -> Result<Self> {
        let state_text = match state {
            StateFamily::Versioned { major } => format!("v{major}"),
            StateFamily::Build { id } => format!("b{id}"),
        };
        let mut family = String::with_capacity(layout_tag.len() + kvm_abi_class.len() + 24);
        family.push_str(layout_tag);
        family.push(FAMILY_SEPARATOR);
        family.push_str(kvm_abi_class);
        family.push(FAMILY_SEPARATOR);
        family.push_str(&state_text);
        RestoreFormat::from_parts(family, revision, virt)
    }

    /// The format of a family's text, a revision and a vCPU kind, checked.
    pub fn from_parts(family: String, revision: u64, virt: Option<Virt>) -> Result<Self> {
        check_text("a restore format family", &family, MAX_FAMILY_BYTES)?;
        check_limit("a restore format revision", revision, MAX_REVISION)?;
        let parts: Vec<&str> = family.split(FAMILY_SEPARATOR).collect();
        let [layout, abi, state] = parts.as_slice() else {
            return invalid("a restore format family", "not three parts");
        };
        if layout.is_empty() || abi.is_empty() {
            return invalid("a restore format family", "an empty part");
        }
        match state.split_at_checked(1) {
            Some(("v", major))
                if !major.is_empty()
                    && major.bytes().all(|b| b.is_ascii_digit())
                    && (major.len() == 1 || !major.starts_with('0')) => {}
            Some(("b", id)) if !id.is_empty() => {
                if revision != 0 {
                    return invalid("a restore format", "a build's revision must be 0");
                }
            }
            _ => {
                return invalid(
                    "a restore format family",
                    "a state family not v<major> or b<build>",
                );
            }
        }
        Ok(RestoreFormat {
            family,
            revision,
            virt,
        })
    }

    /// The family.
    pub fn family(&self) -> &str {
        &self.family
    }

    /// The revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The vCPU kind, where it is stated.
    pub fn virt(&self) -> Option<Virt> {
        self.virt
    }

    /// Whether a node of format `self` reads a checkpoint of format `saved`: the families are
    /// equal and this revision reaches the saved one.
    pub fn reads(&self, saved: &RestoreFormat) -> bool {
        self.family == saved.family && self.revision >= saved.revision
    }
}

/// A node class: a restore format key and a CPU template. Two classes compare by value; a
/// class has no shorter text form.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NodeClass {
    pub restore_format: RestoreFormat,
    pub cpu_template: String,
}

impl NodeClass {
    /// Encodes `{restore_format: {family, revision, virt?}, cpu_template}`.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(128 + self.restore_format.family.len());
        w.begin_object();
        w.key("restore_format");
        w.begin_object();
        w.key("family");
        w.str(&self.restore_format.family);
        w.key("revision");
        w.u64(self.restore_format.revision);
        if let Some(virt) = self.restore_format.virt {
            w.key("virt");
            w.str(virt.as_str());
        }
        w.end_object();
        w.key("cpu_template");
        w.str(&self.cpu_template);
        w.end_object();
        w.into_bytes()
    }

    /// Decodes the encoding of [`NodeClass::encode`].
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes)?;
        let mut m = r.object()?;
        r.key(&mut m, "restore_format")?;
        let mut f = r.object()?;
        r.key(&mut f, "family")?;
        let family = r.string()?;
        r.key(&mut f, "revision")?;
        let revision = r.u64()?;
        let virt = if r.optional_key(&mut f, "virt")? {
            match &*r.str()? {
                "hardware" => Some(Virt::Hardware),
                "pvm" => Some(Virt::Pvm),
                other => return invalid("a restore format", format!("unknown virt `{other}`")),
            }
        } else {
            None
        };
        r.end_object(f)?;
        r.key(&mut m, "cpu_template")?;
        let cpu_template = r.string()?;
        r.end_object(m)?;
        r.finish()?;
        check_text("a CPU template", &cpu_template, MAX_SHORT_TEXT)?;
        Ok(NodeClass {
            restore_format: RestoreFormat::from_parts(family, revision, virt)?,
            cpu_template,
        })
    }
}

#[cfg(test)]
#[path = "node_class.test.rs"]
mod tests;

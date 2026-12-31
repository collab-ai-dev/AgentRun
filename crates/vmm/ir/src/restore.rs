//! The restore format key: the VMM state format and the host's KVM ABI class.
//!
//! A key projects to a family that must match and a revision the reader must reach
//! ([`RestoreFormat`]); placement and the driver use the same projection. A key is never a
//! version string compared for containment.

use std::fmt;
use std::str::FromStr;

use agentrun_artifact_format::{FAMILY_SEPARATOR, RestoreFormat, StateFamily, Virt};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::capability::IoEngine;
use crate::error::{FormatSnafu, Result, VmmIrError, invalid};

/// The longest layout tag.
pub const MAX_LAYOUT_TAG_BYTES: usize = 64;

/// The host's KVM ABI class: `linux-<major>.<minor>` of the host kernel, with `-pvm` on a PVM
/// host (a PVM vCPU's saved state is not a hardware vCPU's), or `none` where no KVM runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum KvmAbiClass {
    /// No KVM: the simulated backend.
    None,
    /// A Linux host kernel's KVM.
    Linux { major: u32, minor: u32, pvm: bool },
}

impl KvmAbiClass {
    /// Parses `none`, `linux-<major>.<minor>` or `linux-<major>.<minor>-pvm`, each number
    /// decimal with no leading zero.
    pub fn parse(text: &str) -> Result<Self> {
        if text == "none" {
            return Ok(KvmAbiClass::None);
        }
        let Some(rest) = text.strip_prefix("linux-") else {
            return invalid("a KVM ABI class", "not `none` or `linux-<major>.<minor>`");
        };
        let (version, pvm) = match rest.strip_suffix("-pvm") {
            Some(version) => (version, true),
            None => (rest, false),
        };
        let Some((major, minor)) = version.split_once('.') else {
            return invalid("a KVM ABI class", "no `.` between major and minor");
        };
        Ok(KvmAbiClass::Linux {
            major: decimal(major)?,
            minor: decimal(minor)?,
            pvm,
        })
    }

    /// The vCPU kind a saved state of this class comes from, where a KVM runs.
    pub const fn virt(self) -> Option<Virt> {
        match self {
            KvmAbiClass::None => None,
            KvmAbiClass::Linux { pvm: false, .. } => Some(Virt::Hardware),
            KvmAbiClass::Linux { pvm: true, .. } => Some(Virt::Pvm),
        }
    }
}

fn decimal(text: &str) -> Result<u32> {
    if text.is_empty()
        || !text.bytes().all(|b| b.is_ascii_digit())
        || (text.len() > 1 && text.starts_with('0'))
    {
        return invalid("a KVM ABI class", "a number with a sign or a leading zero");
    }
    text.parse()
        .or_else(|_| invalid("a KVM ABI class", "a number out of range"))
}

impl fmt::Display for KvmAbiClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KvmAbiClass::None => f.write_str("none"),
            KvmAbiClass::Linux { major, minor, pvm } => {
                write!(f, "linux-{major}.{minor}")?;
                if *pvm {
                    f.write_str("-pvm")?;
                }
                Ok(())
            }
        }
    }
}

impl FromStr for KvmAbiClass {
    type Err = VmmIrError;

    fn from_str(text: &str) -> Result<Self> {
        KvmAbiClass::parse(text)
    }
}

impl TryFrom<String> for KvmAbiClass {
    type Error = VmmIrError;

    fn try_from(text: String) -> Result<Self> {
        KvmAbiClass::parse(&text)
    }
}

impl From<KvmAbiClass> for String {
    fn from(class: KvmAbiClass) -> Self {
        class.to_string()
    }
}

/// A VMM's state format.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StateFormat {
    /// A versioned format: a reader of the same major reads every minor up to its own.
    Versioned { major: u64, minor: u64 },
    /// A build's own format: only that build reads it.
    Build { id: String },
}

/// A restore format key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawKey", into = "RawKey")]
pub struct RestoreFormatKey {
    layout_tag: String,
    kvm_abi: KvmAbiClass,
    state: StateFormat,
    projected: RestoreFormat,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawKey {
    layout_tag: String,
    kvm_abi_class: KvmAbiClass,
    state: StateFormat,
}

impl RestoreFormatKey {
    /// A key of these parts, checked by its projection.
    pub fn new(layout_tag: String, kvm_abi: KvmAbiClass, state: StateFormat) -> Result<Self> {
        if layout_tag.is_empty()
            || layout_tag.len() > MAX_LAYOUT_TAG_BYTES
            || !layout_tag.bytes().all(|b| b.is_ascii_graphic())
        {
            return invalid("a layout tag", "1 to 64 visible ASCII characters");
        }
        let (family, revision) = match &state {
            StateFormat::Versioned { major, minor } => {
                (StateFamily::Versioned { major: *major }, *minor)
            }
            StateFormat::Build { id } => {
                if id.contains(FAMILY_SEPARATOR) {
                    return invalid("a build ID", "it holds the family separator");
                }
                (StateFamily::Build { id: id.clone() }, 0)
            }
        };
        let projected = RestoreFormat::new(
            &layout_tag,
            &kvm_abi.to_string(),
            &family,
            revision,
            kvm_abi.virt(),
        )
        .context(FormatSnafu {
            what: "a restore format key",
        })?;
        Ok(RestoreFormatKey {
            layout_tag,
            kvm_abi,
            state,
            projected,
        })
    }

    /// Firecracker's key: its state format (major, minor) probed from the binary, under the
    /// layout tag of its block engine.
    pub fn firecracker(
        io_engine: IoEngine,
        kvm_abi: KvmAbiClass,
        major: u64,
        minor: u64,
    ) -> Result<Self> {
        RestoreFormatKey::new(
            format!("fc-v1/{}", io_engine.as_str()),
            kvm_abi,
            StateFormat::Versioned { major, minor },
        )
    }

    /// Cloud Hypervisor's key: its release line (`v55`), which reads only its own states.
    pub fn cloud_hypervisor(kvm_abi: KvmAbiClass, release_line: u64) -> Result<Self> {
        RestoreFormatKey::new(
            "ch-v1".to_string(),
            kvm_abi,
            StateFormat::Versioned {
                major: release_line,
                minor: 0,
            },
        )
    }

    /// This key on a node whose guests' state is marked with `mark`: another node reads what it
    /// saves only where its guests have the same. None leaves the key as it is.
    pub fn of_guests(self, mark: Option<&str>) -> Result<Self> {
        match mark {
            None => Ok(self),
            Some(mark) => RestoreFormatKey::new(
                format!("{}/{mark}", self.layout_tag),
                self.kvm_abi,
                self.state,
            ),
        }
    }

    /// The simulated backend's key: versioned 1.0, KVM ABI class `none`.
    pub fn simulated() -> Result<Self> {
        RestoreFormatKey::new(
            "sim-v1".to_string(),
            KvmAbiClass::None,
            StateFormat::Versioned { major: 1, minor: 0 },
        )
    }

    /// The layout tag.
    pub fn layout_tag(&self) -> &str {
        &self.layout_tag
    }

    /// The KVM ABI class.
    pub fn kvm_abi(&self) -> KvmAbiClass {
        self.kvm_abi
    }

    /// The state format.
    pub fn state(&self) -> &StateFormat {
        &self.state
    }

    /// The projection placement and the driver compare.
    pub fn projected(&self) -> &RestoreFormat {
        &self.projected
    }

    /// Whether a node of this key reads a checkpoint saved under `saved`: the families are
    /// equal and this revision reaches the saved one.
    pub fn reads(&self, saved: &RestoreFormatKey) -> bool {
        self.projected.reads(&saved.projected)
    }
}

impl TryFrom<RawKey> for RestoreFormatKey {
    type Error = VmmIrError;

    fn try_from(raw: RawKey) -> Result<Self> {
        RestoreFormatKey::new(raw.layout_tag, raw.kvm_abi_class, raw.state)
    }
}

impl From<RestoreFormatKey> for RawKey {
    fn from(key: RestoreFormatKey) -> Self {
        RawKey {
            layout_tag: key.layout_tag,
            kvm_abi_class: key.kvm_abi,
            state: key.state,
        }
    }
}

#[cfg(test)]
#[path = "restore.test.rs"]
mod tests;

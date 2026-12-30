//! The tools image attestation: the manifest every tools image carries beside it as
//! `<image>.manifest`, in `key=value` lines. A node refuses an image whose manifest does not
//! check out; whether the image's bytes hash to its digest, and whether an SDK daemon's version
//! and commit are a pair the node qualifies, are the node's checks against what this answers.

use std::collections::BTreeMap;
use std::fmt;

use snafu::ensure;

use crate::boot::{INIT_PATH, TOOLS_MOUNT};
use crate::error::{AttestationSnafu, Error};
use crate::version::GuestWireVersion;

/// What kind of tools image a manifest attests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolsFormat {
    /// A Linux tools drive.
    ToolsErofs,
    /// A Windows or macOS agent disk.
    AgentDiskFat32,
}

impl ToolsFormat {
    /// The format's text in a manifest.
    pub const fn as_str(self) -> &'static str {
        match self {
            ToolsFormat::ToolsErofs => "tools-erofs",
            ToolsFormat::AgentDiskFat32 => "agent-disk-fat32",
        }
    }
}

/// A tools release's version, `major.minor.patch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ToolsVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl ToolsVersion {
    /// The tools version this build describes.
    pub const CURRENT: ToolsVersion = ToolsVersion::new(2, 7, 0);
    /// The lowest a node boots: the init mounts the writable root, and the agent its scratch
    /// disks, as the access-time argument says.
    pub const MIN_BOOTED: ToolsVersion = ToolsVersion::new(2, 2, 0);
    /// The lowest a node boots with the SDK daemon: the agent answers the guest's metadata
    /// address.
    pub const MIN_WITH_ENVD: ToolsVersion = ToolsVersion::new(2, 3, 0);
    /// The lowest whose root keeps the versions a disk version of the root needs: the init
    /// mounts the root's overlay without `volatile` where the boot says so, and the agent
    /// writes the disk under it back.
    pub const MIN_WITH_ROOT_SYNCS: ToolsVersion = ToolsVersion::new(2, 7, 0);

    /// A version.
    pub const fn new(major: u32, minor: u32, patch: u32) -> ToolsVersion {
        ToolsVersion {
            major,
            minor,
            patch,
        }
    }

    fn parse(text: &str) -> Option<ToolsVersion> {
        let mut parts = text.split('.').map(|part| {
            (!part.is_empty()
                && part.len() <= 5
                && part.bytes().all(|b| b.is_ascii_digit())
                && (part == "0" || !part.starts_with('0')))
            .then(|| part.parse().ok())
            .flatten()
        });
        let version = ToolsVersion::new(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }
}

impl fmt::Display for ToolsVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The SDK daemon a tools drive carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvdAttestation {
    pub sha256: String,
    pub version: String,
    pub commit: String,
}

/// The user-space kernel a tools drive carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentryAttestation {
    pub sha256: String,
    /// Its OCI runtime, where carried.
    pub oci_sha256: Option<String>,
    /// The switcher interface revision the sentry requires.
    pub revision: String,
}

/// A Linux tools drive's attestation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolsDriveAttestation {
    pub tools_version: ToolsVersion,
    pub agent_wire_version: GuestWireVersion,
    /// The image's own digest; the bytes must hash to it.
    pub tools_sha256: String,
    pub busybox_sha256: String,
    pub agent_sha256: String,
    pub guest_init_sha256: String,
    pub envd: Option<EnvdAttestation>,
    pub sentry: Option<SentryAttestation>,
    /// Every other key (input digests, agent features): recorded, informational.
    pub recorded: BTreeMap<String, String>,
}

/// A Windows or macOS agent disk's attestation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentDiskAttestation {
    pub guest_os: String,
    pub volume_label: String,
    pub disk_guid: String,
    pub partition_guid: String,
    /// The disk's own digest; the bytes must hash to it.
    pub disk_sha256: String,
    pub agent_sha256: String,
    pub helper_sha256: String,
    pub agent_wire_version: GuestWireVersion,
    /// Every other key: recorded, informational.
    pub recorded: BTreeMap<String, String>,
}

/// The volume label of every system's agent disk.
pub const AGENT_DISK_LABEL: &str = "ARAGENT";

/// A system's agent disk as the system finds it: one FAT32 volume [`AGENT_DISK_LABEL`] under a
/// disk GUID and a partition GUID fixed for the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AgentDiskIdentity {
    /// The system, as an attestation's `guest_os` names it.
    pub guest_os: &'static str,
    /// The disk's GUID.
    pub disk_guid: &'static str,
    /// The partition's GUID, which names its volume.
    pub partition_guid: &'static str,
}

/// The Windows agent disk.
pub const WINDOWS_AGENT_DISK: AgentDiskIdentity = AgentDiskIdentity {
    guest_os: "windows",
    disk_guid: "4e5b0495-0000-4000-8000-000000000101",
    partition_guid: "4e5b0495-0000-4000-8000-000000000102",
};

/// The macOS agent disk.
pub const MACOS_AGENT_DISK: AgentDiskIdentity = AgentDiskIdentity {
    guest_os: "macos",
    disk_guid: "4e5b0495-0000-4000-8000-000000000201",
    partition_guid: "4e5b0495-0000-4000-8000-000000000202",
};

impl AgentDiskIdentity {
    /// The agent disk of the system `guest_os` names; none for a system with no agent disk.
    pub fn of(guest_os: &str) -> Option<AgentDiskIdentity> {
        [WINDOWS_AGENT_DISK, MACOS_AGENT_DISK]
            .into_iter()
            .find(|identity| identity.guest_os == guest_os)
    }
}

impl AgentDiskAttestation {
    /// Checks that the disk is `guest_os`'s agent disk: of that system, labelled
    /// [`AGENT_DISK_LABEL`], under the system's own disk and partition GUIDs.
    pub fn check_system(&self, guest_os: &str) -> Result<(), Error> {
        let Some(identity) = AgentDiskIdentity::of(guest_os) else {
            return refuse("guest_os", "a system with no agent disk");
        };
        ensure!(
            self.guest_os == identity.guest_os,
            AttestationSnafu {
                key: "guest_os",
                reason: format!("{} is not {}", self.guest_os, identity.guest_os),
            }
        );
        for (key, value, want) in [
            ("volume_label", &self.volume_label, AGENT_DISK_LABEL),
            ("disk_guid", &self.disk_guid, identity.disk_guid),
            (
                "partition_guid",
                &self.partition_guid,
                identity.partition_guid,
            ),
        ] {
            ensure!(
                value == want,
                AttestationSnafu {
                    key,
                    reason: format!("{value} is not {want}"),
                }
            );
        }
        Ok(())
    }
}

/// A tools image's attestation, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolsAttestation {
    Drive(ToolsDriveAttestation),
    AgentDisk(AgentDiskAttestation),
}

impl ToolsAttestation {
    /// The image's format.
    pub fn format(&self) -> ToolsFormat {
        match self {
            ToolsAttestation::Drive(_) => ToolsFormat::ToolsErofs,
            ToolsAttestation::AgentDisk(_) => ToolsFormat::AgentDiskFat32,
        }
    }

    /// The wire its agent speaks.
    pub fn agent_wire_version(&self) -> GuestWireVersion {
        match self {
            ToolsAttestation::Drive(drive) => drive.agent_wire_version,
            ToolsAttestation::AgentDisk(disk) => disk.agent_wire_version,
        }
    }

    /// The digest the image's bytes must hash to.
    pub fn image_sha256(&self) -> &str {
        match self {
            ToolsAttestation::Drive(drive) => &drive.tools_sha256,
            ToolsAttestation::AgentDisk(disk) => &disk.disk_sha256,
        }
    }

    /// Refuses an image whose bytes hash to `actual` (lowercase hex) and not to its digest.
    pub fn check_image_digest(&self, actual: &str) -> Result<(), Error> {
        ensure!(
            actual == self.image_sha256(),
            AttestationSnafu {
                key: "tools_sha256",
                reason: format!("the image's bytes hash to {actual}"),
            }
        );
        Ok(())
    }

    /// Reads and checks a manifest's `key=value` lines.
    pub fn parse(text: &str) -> Result<ToolsAttestation, Error> {
        let mut fields = Fields::read(text)?;
        let format = fields.take("format")?;
        let attestation = match format.as_str() {
            "tools-erofs" => ToolsAttestation::Drive(drive(&mut fields)?),
            "agent-disk-fat32" => ToolsAttestation::AgentDisk(agent_disk(&mut fields)?),
            _ => return refuse("format", "neither tools-erofs nor agent-disk-fat32"),
        };
        Ok(attestation)
    }
}

fn drive(fields: &mut Fields) -> Result<ToolsDriveAttestation, Error> {
    for (key, want) in [
        ("schema_version", "1"),
        ("guest_roots", "overlay-layers"),
        ("guest_init", INIT_PATH),
        ("guest_tools", TOOLS_MOUNT),
    ] {
        let value = fields.take(key)?;
        ensure!(
            value == want,
            AttestationSnafu {
                key,
                reason: format!("{value} is not {want}"),
            }
        );
    }
    let text = fields.take("tools_version")?;
    let Some(tools_version) = ToolsVersion::parse(&text) else {
        return refuse("tools_version", "not major.minor.patch");
    };
    ensure!(
        tools_version.major == 2 && tools_version >= ToolsVersion::MIN_BOOTED,
        AttestationSnafu {
            key: "tools_version",
            reason: format!("{tools_version}: a node boots 2.2 and later of major 2"),
        }
    );
    let agent_wire_version = wire(fields)?;
    let tools_sha256 = fields.digest("tools_sha256")?;
    let busybox_sha256 = fields.digest("busybox_sha256")?;
    let agent_sha256 = fields.digest("agent_sha256")?;
    let guest_init_sha256 = fields.digest("guest_init_sha256")?;

    let envd_sha256 = fields.take("envd_sha256")?;
    let envd = if envd_sha256 == "none" {
        None
    } else {
        ensure!(
            is_digest(&envd_sha256),
            AttestationSnafu {
                key: "envd_sha256",
                reason: "neither none nor 64 lowercase hex digits",
            }
        );
        ensure!(
            tools_version >= ToolsVersion::MIN_WITH_ENVD,
            AttestationSnafu {
                key: "tools_version",
                reason: format!("{tools_version}: the SDK daemon needs 2.3 or later"),
            }
        );
        let guest_envd = fields.take("guest_envd")?;
        let path = format!("{TOOLS_MOUNT}/bin/envd");
        ensure!(
            guest_envd == path,
            AttestationSnafu {
                key: "guest_envd",
                reason: format!("{guest_envd} is not {path}"),
            }
        );
        Some(EnvdAttestation {
            sha256: envd_sha256,
            version: fields.take("envd_version")?,
            commit: fields.take("envd_commit")?,
        })
    };

    let sentry = match fields.optional_digest("sentry_sha256")? {
        None => None,
        Some(sha256) => Some(SentryAttestation {
            sha256,
            oci_sha256: fields.optional_digest("sentry_oci_sha256")?,
            revision: fields.take("sentry_revision")?,
        }),
    };
    if sentry.is_none() {
        ensure!(
            !fields.has("sentry_oci_sha256") && !fields.has("sentry_revision"),
            AttestationSnafu {
                key: "sentry_sha256",
                reason: "a sentry's runtime or revision without the sentry",
            }
        );
    }
    Ok(ToolsDriveAttestation {
        tools_version,
        agent_wire_version,
        tools_sha256,
        busybox_sha256,
        agent_sha256,
        guest_init_sha256,
        envd,
        sentry,
        recorded: std::mem::take(&mut fields.0),
    })
}

fn agent_disk(fields: &mut Fields) -> Result<AgentDiskAttestation, Error> {
    Ok(AgentDiskAttestation {
        guest_os: fields.take("guest_os")?,
        volume_label: fields.take("volume_label")?,
        disk_guid: fields.take("disk_guid")?,
        partition_guid: fields.take("partition_guid")?,
        disk_sha256: fields.digest("disk_sha256")?,
        agent_sha256: fields.digest("agent_sha256")?,
        helper_sha256: fields.digest("helper_sha256")?,
        agent_wire_version: wire(fields)?,
        recorded: std::mem::take(&mut fields.0),
    })
}

/// `agent_wire_version`: a version of a major the node speaks.
fn wire(fields: &mut Fields) -> Result<GuestWireVersion, Error> {
    let text = fields.take("agent_wire_version")?;
    let Ok(version) = text.parse::<GuestWireVersion>() else {
        return refuse("agent_wire_version", "not major.minor");
    };
    ensure!(
        GuestWireVersion::speaks_major(version.major),
        AttestationSnafu {
            key: "agent_wire_version",
            reason: format!("{version}: a major this node does not speak"),
        }
    );
    Ok(version)
}

fn is_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn refuse<T>(key: &str, reason: &str) -> Result<T, Error> {
    AttestationSnafu { key, reason }.fail()
}

/// A manifest's fields, taken one by one; what is left is recorded.
struct Fields(BTreeMap<String, String>);

impl Fields {
    fn read(text: &str) -> Result<Fields, Error> {
        let mut map = BTreeMap::new();
        for line in text.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
            let Some((key, value)) = line.split_once('=') else {
                return refuse(line, "a line is key=value");
            };
            ensure!(
                !key.is_empty() && map.insert(key.to_string(), value.to_string()).is_none(),
                AttestationSnafu {
                    key,
                    reason: "a key is named once",
                }
            );
        }
        Ok(Fields(map))
    }

    fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    fn take(&mut self, key: &str) -> Result<String, Error> {
        match self.0.remove(key) {
            Some(value) if !value.is_empty() => Ok(value),
            _ => refuse(key, "required"),
        }
    }

    fn digest(&mut self, key: &str) -> Result<String, Error> {
        let value = self.take(key)?;
        ensure!(
            is_digest(&value),
            AttestationSnafu {
                key,
                reason: "not 64 lowercase hex digits",
            }
        );
        Ok(value)
    }

    fn optional_digest(&mut self, key: &str) -> Result<Option<String>, Error> {
        if self.has(key) {
            self.digest(key).map(Some)
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
#[path = "attestation.test.rs"]
mod tests;

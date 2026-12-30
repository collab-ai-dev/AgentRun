// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// DataDisk : The one disk of a sandbox that keeps disk versions: an ext4 disk of its own at `path`, beside the root. It holds the tenant's work, so a call that would lose it (a snapshot or pause that leaves it out, a template from the sandbox) is refused as `not_capturable`. Only a boot takes it.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DataDisk {
    /// Where the guest sees the disk: absolute, and not over, under or equal to a mount, a toolkit or an export.
    #[serde(rename = "path")]
    pub path: String,
    /// With `from_version`, exactly that version's size.
    #[serde(rename = "size_gib")]
    pub size_gib: u32,
    /// For a fresh disk alone: the owner of its root, a name or a uid.
    #[serde(rename = "owner", skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    /// For a fresh disk alone: the mode of its root.
    #[serde(rename = "mode", skip_serializing_if = "Option::is_none")]
    pub mode: Option<u64>,
    /// The ID of a disk version: its sandbox's ID and a UUID of its own. One spelling.
    #[serde(rename = "from_version", skip_serializing_if = "Option::is_none")]
    pub from_version: Option<String>,
}

impl DataDisk {
    /// The one disk of a sandbox that keeps disk versions: an ext4 disk of its own at `path`, beside the root. It holds the tenant's work, so a call that would lose it (a snapshot or pause that leaves it out, a template from the sandbox) is refused as `not_capturable`. Only a boot takes it.
    pub fn new(path: String, size_gib: u32) -> DataDisk {
        DataDisk {
            path,
            size_gib,
            owner: None,
            mode: None,
            from_version: None,
        }
    }
}

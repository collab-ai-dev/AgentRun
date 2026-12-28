//! What an object's metadata say of its file: its kind and mode, its owner and its times, under
//! the names that the file gateways of object stores give them. A program that reads or writes
//! the bucket itself needs no other table.
//!
//! | Name | Value |
//! |---|---|
//! | `file-permissions` | the kind and the mode in octal, as `stat` has them: `0100644`, or `0120777` for a symbolic link, whose target is the object's content |
//! | `file-owner`, `file-group` | the numbers of the user and the group |
//! | `file-mtime`, `file-atime` | nanoseconds since 1970 and `ns`; without it they are milliseconds |

use serde::{Deserialize, Serialize};

use crate::store::Metadata;
use crate::volume::{Kind, Time};

const PERMISSIONS: &str = "file-permissions";
const OWNER: &str = "file-owner";
const GROUP: &str = "file-group";
const MODIFIED: &str = "file-mtime";
const ACCESSED: &str = "file-atime";

/// The bits of a mode that say the kind, and what they are for each.
const KIND_BITS: u32 = 0o170_000;
const FILE: u32 = 0o100_000;
const DIR: u32 = 0o040_000;
const LINK: u32 = 0o120_000;

/// The bits of a mode that are no kind.
pub const MODE_BITS: u32 = 0o7777;

/// The mode, the owner and the times of a file, where something says them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stated {
    /// It is a symbolic link.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub link: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atime: Option<Time>,
}

impl Stated {
    /// What `metadata` say. A value that is none of its name's says nothing.
    pub fn of(metadata: &Metadata) -> Stated {
        let text = |name: &str| metadata.get(name).map(|value| value.trim());
        let number = |name: &str| text(name)?.parse::<u32>().ok();
        let time = |name: &str| {
            let value = text(name)?;
            let nanos = match value.strip_suffix("ns") {
                Some(nanos) => nanos.trim_end().parse::<u64>().ok()?,
                None => value.parse::<u64>().ok()?.checked_mul(1_000_000)?,
            };
            Some(Time {
                seconds: u32::try_from(nanos / 1_000_000_000).ok()?,
                nanos: (nanos % 1_000_000_000) as u32,
            })
        };
        let bits = text(PERMISSIONS).and_then(|bits| u32::from_str_radix(bits, 8).ok());
        Stated {
            link: bits.is_some_and(|bits| bits & KIND_BITS == LINK),
            mode: bits.map(|bits| bits & MODE_BITS),
            uid: number(OWNER),
            gid: number(GROUP),
            mtime: time(MODIFIED),
            atime: time(ACCESSED),
        }
    }

    /// The metadata that say it of a node of `kind`.
    pub fn metadata(&self, kind: Kind) -> Metadata {
        let bits = match kind {
            Kind::File => FILE,
            Kind::Dir => DIR,
            Kind::Link => LINK,
        };
        let time = |at: Time| {
            let nanos = u64::from(at.seconds) * 1_000_000_000 + u64::from(at.nanos);
            format!("{nanos}ns")
        };
        let said = [
            (PERMISSIONS, self.mode.map(|m| format!("{:07o}", bits | m))),
            (OWNER, self.uid.map(|uid| uid.to_string())),
            (GROUP, self.gid.map(|gid| gid.to_string())),
            (MODIFIED, self.mtime.map(time)),
            (ACCESSED, self.atime.map(time)),
        ];
        let said = said.into_iter();
        said.filter_map(|(name, value)| Some((name.to_owned(), value?)))
            .collect()
    }
}

#[cfg(test)]
#[path = "stated.test.rs"]
mod tests;

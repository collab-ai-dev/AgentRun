//! Object keys: every upload writes a physical copy under a key no other upload uses.
//!
//! | Key | Holds |
//! |---|---|
//! | `<prefix>objects/<name>.<copy>` | One physical copy of an object |
//! | `<prefix>roots/sha256:<hex>.<copy>` | One physical copy of a publication root |
//!
//! `<name>` is the object's content name (`sha256:<hex>`) or its assigned name
//! (`uuid7:<tenant>-<uuid>`); `<copy>` is the UUIDv7 the uploader minted. A key never carries the
//! origin's prefix: the backend adds it.

use std::fmt;

use agentrun_artifact_format::{CopyEntry, ObjectName};
use agentrun_identity::{CopyId, ObjectDigest};

use crate::error::{Result, config};

/// The directory of object copies.
pub const OBJECTS_DIR: &str = "objects/";
/// The directory of root copies.
pub const ROOTS_DIR: &str = "roots/";

/// One physical copy of an object: its name and the copy an upload minted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PhysicalCopy {
    /// The object's name.
    pub name: ObjectName,
    /// The copy.
    pub copy: CopyId,
}

impl PhysicalCopy {
    /// A copy of `name`.
    pub const fn new(name: ObjectName, copy: CopyId) -> Self {
        PhysicalCopy { name, copy }
    }

    /// A new copy of `name`, under a copy ID minted now.
    pub fn mint(name: ObjectName) -> Self {
        PhysicalCopy {
            name,
            copy: CopyId::new_v7(),
        }
    }

    /// The copy's key, relative to the origin's prefix: `objects/<name>.<copy>`.
    pub fn key(&self) -> String {
        format!("{OBJECTS_DIR}{}.{}", self.name, self.copy)
    }
}

impl From<CopyEntry> for PhysicalCopy {
    fn from(entry: CopyEntry) -> Self {
        PhysicalCopy {
            name: entry.name,
            copy: entry.copy,
        }
    }
}

impl fmt::Display for PhysicalCopy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{OBJECTS_DIR}{}.{}", self.name, self.copy)
    }
}

/// One physical copy of a publication root, named by the SHA-256 of its stored bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RootCopy {
    /// The root's name.
    pub root: ObjectDigest,
    /// The copy.
    pub copy: CopyId,
}

impl RootCopy {
    /// The copy's key, relative to the origin's prefix: `roots/sha256:<hex>.<copy>`.
    pub fn key(&self) -> String {
        format!("{ROOTS_DIR}{}.{}", self.root, self.copy)
    }
}

impl fmt::Display for RootCopy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{ROOTS_DIR}{}.{}", self.root, self.copy)
    }
}

/// The copy a key names: what a listing of the origin finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CopyKey {
    /// A copy of an object.
    Object(PhysicalCopy),
    /// A copy of a root.
    Root(RootCopy),
}

impl CopyKey {
    /// The key relative to the origin's prefix.
    pub fn key(&self) -> String {
        match self {
            CopyKey::Object(copy) => copy.key(),
            CopyKey::Root(copy) => copy.key(),
        }
    }

    /// Parses a key relative to the origin's prefix; `None` for a key no upload writes.
    pub fn parse(key: &str) -> Option<CopyKey> {
        if let Some(rest) = key.strip_prefix(OBJECTS_DIR) {
            let (name, copy) = rest.rsplit_once('.')?;
            let name = ObjectName::parse(name).ok()?;
            let copy = CopyId::parse(copy).ok()?;
            return Some(CopyKey::Object(PhysicalCopy { name, copy }));
        }
        let rest = key.strip_prefix(ROOTS_DIR)?;
        let (root, copy) = rest.rsplit_once('.')?;
        let root = ObjectDigest::parse(root).ok()?;
        let copy = CopyId::parse(copy).ok()?;
        Some(CopyKey::Root(RootCopy { root, copy }))
    }
}

impl fmt::Display for CopyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CopyKey::Object(copy) => fmt::Display::fmt(copy, f),
            CopyKey::Root(copy) => fmt::Display::fmt(copy, f),
        }
    }
}

/// Checks an origin's ID: 1 to 63 lower-case letters, digits and inner hyphens.
pub fn check_origin_id(id: &str) -> Result<()> {
    let bytes = id.as_bytes();
    let edge = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    let ok = !bytes.is_empty()
        && bytes.len() <= 63
        && bytes.first().copied().is_some_and(edge)
        && bytes.last().copied().is_some_and(edge)
        && bytes.iter().all(|&c| edge(c) || c == b'-');
    if ok {
        Ok(())
    } else {
        config(format!(
            "origin ID {id:?} is not 1 to 63 lower-case letters, digits and inner hyphens"
        ))
    }
}

/// An artifact's durable location, `origin://<origin-id>/<root key>`. It names no endpoint and
/// no credential: every node configures the origin under the same ID with its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DurableLocation {
    origin: String,
    root: RootCopy,
}

impl DurableLocation {
    /// The location of `root` on the origin `origin`.
    pub fn new(origin: &str, root: RootCopy) -> Result<Self> {
        check_origin_id(origin)?;
        Ok(DurableLocation {
            origin: origin.to_owned(),
            root,
        })
    }

    /// Parses `origin://<origin-id>/roots/sha256:<hex>.<copy>`.
    pub fn parse(text: &str) -> Result<Self> {
        let Some(rest) = text.strip_prefix("origin://") else {
            return config(format!("{text:?} is not an origin:// location"));
        };
        let Some((origin, key)) = rest.split_once('/') else {
            return config(format!("{text:?} names no root key"));
        };
        let Some(CopyKey::Root(root)) = CopyKey::parse(key) else {
            return config(format!("{text:?} does not name a root copy"));
        };
        DurableLocation::new(origin, root)
    }

    /// The origin's ID.
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The root copy.
    pub fn root(&self) -> RootCopy {
        self.root
    }
}

impl fmt::Display for DurableLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "origin://{}/{}", self.origin, self.root)
    }
}

#[cfg(test)]
#[path = "key.test.rs"]
mod tests;

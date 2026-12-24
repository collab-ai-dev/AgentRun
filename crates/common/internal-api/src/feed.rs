//! The place of a reader in one of the store's feeds.

use std::fmt;

/// How far a feed was read: a revision, and the history it is of. The mark of a reader that has
/// read nothing is the default one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FeedMark {
    /// The feed epoch; empty where nothing was read.
    pub epoch: String,
    /// The revision, which compares with those of the same epoch alone.
    pub revision: u64,
}

impl FeedMark {
    /// The mark of `revision` in `epoch`.
    pub fn new(epoch: impl Into<String>, revision: u64) -> Self {
        FeedMark {
            epoch: epoch.into(),
            revision,
        }
    }

    /// The epoch, where anything was read.
    pub fn known_epoch(&self) -> Option<&str> {
        Some(self.epoch.as_str()).filter(|epoch| !epoch.is_empty())
    }

    /// Whether a reader at this mark has read `other`: it is of the same history, and not later.
    pub fn passed(&self, other: &FeedMark) -> bool {
        self.epoch == other.epoch && self.revision >= other.revision
    }

    /// The mark an entity tag without its quotes names.
    pub fn parse(text: &str) -> Option<Self> {
        let (epoch, revision) = text.rsplit_once('.')?;
        let named = !epoch.is_empty()
            && epoch
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b'-');
        let revision = revision.parse().ok().filter(|_| named)?;
        Some(FeedMark::new(epoch, revision))
    }

    /// The entity tag of an answer at this mark.
    pub fn etag(&self) -> String {
        format!("\"{self}\"")
    }
}

impl fmt::Display for FeedMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.epoch, self.revision)
    }
}

#[cfg(test)]
#[path = "feed.test.rs"]
mod tests;

//! An origin's physical copies as a listing finds them, and the object keys the store API names
//! them by.
//!
//! The origin holds one copy per upload (`objects/<name>.<copy>`, `roots/sha256:<hex>.<copy>`); the
//! store API names an object (`blobs/<name>`, `roots/sha256:<hex>`). A condemnation takes objects,
//! and its delete takes exactly the copies of its objects that its listing took: those uploaded at
//! least the minimum age before the listing. A copy uploaded after the listing (a republication)
//! is never one of them, whatever its object.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use agentrun_origin::{CopyKey, ListedObject, OBJECTS_DIR, Origin, OriginError, ROOTS_DIR};

/// The store API's key of the object a copy is of.
pub fn object_key(copy: &CopyKey) -> String {
    match copy {
        CopyKey::Object(copy) => format!("blobs/{}", copy.name),
        CopyKey::Root(copy) => format!("{ROOTS_DIR}{}", copy.root),
    }
}

/// One physical copy a listing found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedCopy {
    /// The copy.
    pub copy: CopyKey,
    /// Its upload: the origin's last-modified time.
    pub uploaded: SystemTime,
}

/// The copies of an origin, by the key of their object.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OriginListing {
    objects: BTreeMap<String, Vec<ListedCopy>>,
    /// Keys no upload writes, or whose upload time the origin did not say: never candidates.
    skipped: usize,
}

impl OriginListing {
    /// Lists every copy of `origin`, page by page.
    pub async fn read(origin: &Origin) -> Result<Self, OriginError> {
        let mut listing = OriginListing::default();
        for prefix in [OBJECTS_DIR, ROOTS_DIR] {
            let mut token: Option<String> = None;
            loop {
                let page = origin.list(prefix, token.as_deref()).await?;
                listing.extend(page.objects);
                match page.next {
                    Some(next) => token = Some(next),
                    None => break,
                }
            }
        }
        Ok(listing)
    }

    /// The listing of these stored objects.
    pub fn of(objects: impl IntoIterator<Item = ListedObject>) -> Self {
        let mut listing = OriginListing::default();
        listing.extend(objects);
        listing
    }

    fn extend(&mut self, objects: impl IntoIterator<Item = ListedObject>) {
        for object in objects {
            let (Some(copy), Some(uploaded)) = (CopyKey::parse(&object.key), object.last_modified)
            else {
                self.skipped += 1;
                continue;
            };
            self.objects
                .entry(object_key(&copy))
                .or_default()
                .push(ListedCopy { copy, uploaded });
        }
    }

    /// The copies found.
    pub fn copies(&self) -> usize {
        self.objects.values().map(Vec::len).sum()
    }

    /// The keys that are no copy or whose upload time is unknown.
    pub fn skipped(&self) -> usize {
        self.skipped
    }

    /// The objects a condemnation listed at `listed_at` may take: each object with a copy
    /// uploaded at least `min_age` before, the oldest such copy first, then by key.
    pub fn candidates(&self, listed_at: SystemTime, min_age: Duration) -> Vec<String> {
        let Some(bound) = listed_at.checked_sub(min_age) else {
            return Vec::new();
        };
        let mut aged: Vec<(SystemTime, &String)> = self
            .objects
            .iter()
            .filter_map(|(key, copies)| {
                copies
                    .iter()
                    .filter(|c| c.uploaded <= bound)
                    .map(|c| c.uploaded)
                    .min()
                    .map(|oldest| (oldest, key))
            })
            .collect();
        aged.sort();
        aged.into_iter().map(|(_, key)| key.clone()).collect()
    }

    /// The copies of `objects` that a condemnation listed at `listed_at` took: those uploaded at
    /// least `min_age` before it.
    pub fn copies_taken(
        &self,
        objects: &[String],
        listed_at: SystemTime,
        min_age: Duration,
    ) -> Vec<CopyKey> {
        let Some(bound) = listed_at.checked_sub(min_age) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for key in objects {
            if let Some(copies) = self.objects.get(key) {
                out.extend(
                    copies
                        .iter()
                        .filter(|c| c.uploaded <= bound)
                        .map(|c| c.copy),
                );
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;

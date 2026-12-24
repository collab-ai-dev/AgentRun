//! An origin's physical copies as a listing finds them, and the object keys the store API names
//! them by.
//!
//! The origin holds one copy per upload (`objects/<name>.<copy>`, `roots/sha256:<hex>.<copy>`); the
//! store API names an object (`blobs/<name>`, `roots/sha256:<hex>`). A condemnation takes objects,
//! each with the copies its listing took: those uploaded at least the minimum age before the
//! listing. Its delete takes exactly these. A copy uploaded later (a republication) is never one of
//! them, whatever its object.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use agentrun_identity::{CopyId, ObjectDigest};
use agentrun_internal_api::models::{Condemnation, CondemnedObject};
use agentrun_origin::{
    CopyKey, ListedObject, OBJECTS_DIR, ObjectName, Origin, OriginError, PhysicalCopy, ROOTS_DIR,
    RootCopy,
};

/// The copies of one object a condemnation takes at most; a later round takes the others.
pub const COPIES_MAX: usize = 256;

/// The store API's key of the object a copy is of.
pub fn object_key(copy: &CopyKey) -> String {
    match copy {
        CopyKey::Object(copy) => format!("blobs/{}", copy.name),
        CopyKey::Root(copy) => format!("{ROOTS_DIR}{}", copy.root),
    }
}

/// The copy a condemnation's candidate names.
fn copy_of(key: &str, copy: &str) -> Option<CopyKey> {
    let copy = CopyId::parse(copy).ok()?;
    if let Some(name) = key.strip_prefix("blobs/") {
        let name = ObjectName::parse(name).ok()?;
        return Some(CopyKey::Object(PhysicalCopy { name, copy }));
    }
    let root = ObjectDigest::parse(key.strip_prefix(ROOTS_DIR)?).ok()?;
    Some(CopyKey::Root(RootCopy { root, copy }))
}

/// The copies a decided condemnation took of its doomed objects, but for those of `kept`.
pub fn condemned_copies(c: &Condemnation, kept: &BTreeSet<String>) -> Vec<CopyKey> {
    let doomed: BTreeSet<&str> = c.doomed.iter().map(String::as_str).collect();
    let taken = c
        .candidates
        .iter()
        .filter(|object| doomed.contains(object.key.as_str()) && !kept.contains(&object.key));
    let mut out: Vec<CopyKey> = taken
        .flat_map(|object| object.copies.iter().filter_map(|c| copy_of(&object.key, c)))
        .collect();
    out.sort();
    out.dedup();
    out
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

    /// The objects a condemnation listed at `listed_at` may take, the oldest first, then by key:
    /// each with its copies uploaded at least `min_age` before, of which it has one or more.
    pub fn candidates(&self, listed_at: SystemTime, min_age: Duration) -> Vec<CondemnedObject> {
        let Some(bound) = listed_at.checked_sub(min_age) else {
            return Vec::new();
        };
        let mut aged: Vec<(SystemTime, CondemnedObject)> = Vec::new();
        for (key, copies) in &self.objects {
            let mut old: Vec<&ListedCopy> = copies.iter().filter(|c| c.uploaded <= bound).collect();
            old.sort_by_key(|c| (c.uploaded, c.copy));
            old.truncate(COPIES_MAX);
            let Some(oldest) = old.first().map(|c| c.uploaded) else {
                continue;
            };
            let copies = old.iter().map(|c| copy_id(&c.copy)).collect();
            aged.push((oldest, CondemnedObject::new(key.clone(), copies)));
        }
        aged.sort_by(|a, b| (a.0, &a.1.key).cmp(&(b.0, &b.1.key)));
        aged.into_iter().map(|(_, object)| object).collect()
    }
}

/// The ID a copy's key ends with.
fn copy_id(copy: &CopyKey) -> String {
    match copy {
        CopyKey::Object(copy) => copy.copy.to_string(),
        CopyKey::Root(root) => root.copy.to_string(),
    }
}

#[cfg(test)]
#[path = "copies.test.rs"]
mod tests;

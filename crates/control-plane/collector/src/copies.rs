//! An origin's physical copies as a listing finds them, and the object keys the store API names
//! them by.
//!
//! The origin holds one copy per upload (`objects/<name>.<copy>`, `roots/sha256:<hex>.<copy>`); the
//! store API names an object (`blobs/<name>`, `roots/sha256:<hex>`). A condemnation takes objects,
//! each with the copies its listing took: those uploaded at least the minimum age before the
//! listing. Its delete takes exactly these. A copy uploaded later (a republication) is never one of
//! them, whatever its object.
//!
//! An origin may hold any number of copies, so nothing here holds a listing: a walk reads page after
//! page in the order of the keys, and a later one goes on where it ended.

use std::collections::{BTreeSet, VecDeque};
use std::time::{Duration, SystemTime};

use agentrun_identity::{CopyId, ObjectDigest};
use agentrun_internal_api::models::{Condemnation, CondemnedObject};
use agentrun_origin::{
    CopyKey, ListFrom, ListedObject, OBJECTS_DIR, ObjectName, Origin, PhysicalCopy, ROOTS_DIR,
    RootCopy,
};
use snafu::ResultExt;
use tokio::time::Instant;

use crate::error::{CollectorError, OriginSnafu, OutOfOrderSnafu};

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

/// The directories that hold copies, in the order of their keys.
const DIRS: [&str; 2] = [OBJECTS_DIR, ROOTS_DIR];

/// The least time between two listing calls of a walk: it takes as long as it takes, and leaves
/// the origin to the nodes' reads.
pub const LIST_EVERY: Duration = Duration::from_millis(100);

/// One physical copy a walk met.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedCopy {
    /// Its key at the origin.
    pub key: String,
    /// The copy.
    pub copy: CopyKey,
    /// Its bytes.
    pub size: u64,
    /// Its upload: the origin's last-modified time, where it said one.
    pub uploaded: Option<SystemTime>,
}

/// An object and the first copies a walk met of it, in the order of their IDs, which is the order
/// they were made in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectCopies {
    /// The object's key at the store API.
    pub object: String,
    /// At most [`COPIES_MAX`] of its copies.
    pub copies: Vec<ListedCopy>,
    /// The key of its last copy, after which another walk goes on.
    pub last: String,
}

impl ObjectCopies {
    /// What a condemnation of a listing begun at `listed_at` may take of the object, and its
    /// bytes: the copies uploaded at least `min_age` before. A copy whose upload time is not
    /// known is none of them.
    pub fn candidate(
        &self,
        listed_at: SystemTime,
        min_age: Duration,
    ) -> Option<(CondemnedObject, u64)> {
        let bound = listed_at.checked_sub(min_age)?;
        let is_old = |copy: &&ListedCopy| copy.uploaded.is_some_and(|at| at <= bound);
        let old: Vec<&ListedCopy> = self.copies.iter().filter(is_old).collect();
        if old.is_empty() {
            return None;
        }
        let bytes = old.iter().map(|copy| copy.size).sum();
        let copies = old.iter().map(|copy| copy_id(&copy.copy)).collect();
        Some((CondemnedObject::new(self.object.clone(), copies), bytes))
    }
}

/// Where a walk's next page begins.
#[derive(Clone, Debug)]
enum Place {
    Start,
    Page(String),
    After(String),
}

/// A walk over an origin's copies in the order of their keys, with one page of them in memory.
/// Every copy of an object stands beside the others.
#[derive(Debug)]
pub struct Walk<'a> {
    origin: &'a Origin,
    /// The directories not walked to their end yet, and where in the first of them.
    dirs: &'static [&'static str],
    place: Place,
    page: VecDeque<ListedObject>,
    /// The first copy of the next object, read to see that the one before has no more.
    ahead: Option<ListedCopy>,
    /// The key met last.
    last: String,
    called: Option<Instant>,
    copies: u64,
    skipped: u64,
}

impl<'a> Walk<'a> {
    /// A walk over `origin` from its first copy, or from the one after the key `after`.
    pub fn new(origin: &'a Origin, after: Option<&str>) -> Self {
        let (dirs, place) = match after {
            None => (&DIRS[..], Place::Start),
            Some(key) => {
                let behind = DIRS
                    .iter()
                    .take_while(|dir| !key.starts_with(**dir) && **dir < key);
                (&DIRS[behind.count()..], Place::After(key.to_owned()))
            }
        };
        Walk {
            origin,
            dirs,
            place,
            page: VecDeque::new(),
            ahead: None,
            last: after.unwrap_or_default().to_owned(),
            called: None,
            copies: 0,
            skipped: 0,
        }
    }

    /// The copies met so far.
    pub fn copies(&self) -> u64 {
        self.copies
    }

    /// The keys met so far that no upload writes, or whose upload time the origin did not say:
    /// never candidates.
    pub fn skipped(&self) -> u64 {
        self.skipped
    }

    /// Reads the next page; `false` at the end.
    async fn read(&mut self) -> Result<bool, CollectorError> {
        let Some(dir) = self.dirs.first() else {
            return Ok(false);
        };
        if let Some(called) = self.called {
            tokio::time::sleep_until(called + LIST_EVERY).await;
        }
        self.called = Some(Instant::now());
        let from = match &self.place {
            Place::Start => None,
            Place::Page(token) => Some(ListFrom::Page(token)),
            Place::After(key) => Some(ListFrom::After(key)),
        };
        let page = self.origin.list_from(dir, from).await;
        let page = page.context(OriginSnafu)?;
        self.page = page.objects.into();
        self.place = match page.next {
            Some(next) => Place::Page(next),
            None => {
                self.dirs = &self.dirs[1..];
                Place::Start
            }
        };
        Ok(true)
    }

    /// The next copy; none at the end.
    pub async fn next_copy(&mut self) -> Result<Option<ListedCopy>, CollectorError> {
        loop {
            let Some(listed) = self.page.pop_front() else {
                if self.read().await? {
                    continue;
                }
                return Ok(None);
            };
            if listed.key <= self.last {
                return OutOfOrderSnafu { key: listed.key }.fail();
            }
            self.last.clone_from(&listed.key);
            let Some(copy) = CopyKey::parse(&listed.key) else {
                self.skipped += 1;
                continue;
            };
            self.skipped += u64::from(listed.last_modified.is_none());
            self.copies += 1;
            return Ok(Some(ListedCopy {
                key: listed.key,
                copy,
                size: listed.size,
                uploaded: listed.last_modified,
            }));
        }
    }

    /// The next object with its copies; none at the end.
    pub async fn next_object(&mut self) -> Result<Option<ObjectCopies>, CollectorError> {
        let first = match self.ahead.take() {
            Some(copy) => Some(copy),
            None => self.next_copy().await?,
        };
        let Some(first) = first else {
            return Ok(None);
        };
        let mut met = ObjectCopies {
            object: object_key(&first.copy),
            last: first.key.clone(),
            copies: vec![first],
        };
        loop {
            match self.next_copy().await? {
                Some(copy) if object_key(&copy.copy) == met.object => {
                    met.last.clone_from(&copy.key);
                    if met.copies.len() < COPIES_MAX {
                        met.copies.push(copy);
                    }
                }
                next => {
                    self.ahead = next;
                    return Ok(Some(met));
                }
            }
        }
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

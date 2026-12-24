//! Names of the kinds a cell has few of, kept once for the life of the process: a copy copies a
//! pointer, and two of them compare by it.
//!
//! A counted pointer would not do: every copy writes the count, which lies beside the text that
//! every core reads. What peers send is bounded, so a table takes [`MOST_NAMES`] names and a name
//! past them owns its text.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::sync::{PoisonError, RwLock};
use std::thread::LocalKey;

/// The most names of one kind that are kept.
const MOST_NAMES: usize = 4_096;

/// The names of one kind a thread has met: the lock of the table is taken once for each name and
/// thread.
pub(crate) type Met = RefCell<BTreeSet<&'static str>>;

/// The names of one kind.
#[derive(Debug)]
pub(crate) struct Names {
    kept: RwLock<BTreeSet<&'static str>>,
    met: &'static LocalKey<Met>,
}

impl Names {
    pub(crate) const fn new(met: &'static LocalKey<Met>) -> Self {
        Names {
            kept: RwLock::new(BTreeSet::new()),
            met,
        }
    }

    /// The name `text` spells. The caller has checked it.
    pub(crate) fn name(&self, text: &str) -> Name {
        if let Some(kept) = self.met.with_borrow(|met| met.get(text).copied()) {
            return Name::Kept(kept);
        }
        let kept = {
            let mut names = self.kept.write().unwrap_or_else(PoisonError::into_inner);
            match names.get(text).copied() {
                Some(kept) => kept,
                None if names.len() < MOST_NAMES => {
                    let kept: &'static str = Box::leak(Box::from(text));
                    names.insert(kept);
                    kept
                }
                None => return Name::Own(text.into()),
            }
        };
        self.met.with_borrow_mut(|met| met.insert(kept));
        Name::Kept(kept)
    }
}

/// A name of one kind. Its order and its hash are those of its text.
#[derive(Clone)]
pub(crate) enum Name {
    Kept(&'static str),
    Own(Box<str>),
}

impl Name {
    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Name::Kept(text) => text,
            Name::Own(text) => text,
        }
    }
}

impl PartialEq for Name {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Name::Kept(left), Name::Kept(right)) => std::ptr::eq(*left, *right),
            _ => self.as_str() == other.as_str(),
        }
    }
}

impl Eq for Name {}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Name {
    fn cmp(&self, other: &Self) -> Ordering {
        if self == other {
            return Ordering::Equal;
        }
        self.as_str().cmp(other.as_str())
    }
}

impl Hash for Name {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

#[cfg(test)]
#[path = "name.test.rs"]
mod tests;

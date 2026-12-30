//! When a file of the node's decoded stores, or the record of a template, was last looked up.
//!
//! A start, a pull and a layout find an image by its path a while before a row or a link says
//! that they stand on it. So each tells of the path before it looks there, and the disk guard
//! takes nothing that was told of within [`KEEP_USED`]. What the guard takes goes under the lock
//! that the telling takes: whoever told of a path first keeps it, and whoever tells of it later
//! finds it gone and makes it again.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use ahash::AHashMap;
use parking_lot::Mutex;

/// How long a path is kept after somebody looked there: longer than a pull may take, from the
/// first image it finds to the record that names them all.
pub(crate) const KEEP_USED: Duration = Duration::from_secs(15 * 60);

/// The paths whose last use is remembered once [`KEEP_USED`] is over, for the order in which
/// they go.
const REMEMBERED: usize = 8_192;

/// The last use of each path of this process: the paths are absolute, so the stores of two
/// engines share none.
static USED: LazyLock<Mutex<AHashMap<PathBuf, Instant>>> = LazyLock::new(Mutex::default);

/// Tells that `path` is looked up now, by someone who may stand on it: before the look, never
/// after it.
pub(crate) fn uses(path: &Path) {
    let now = Instant::now();
    let mut used = USED.lock();
    if let Some(at) = used.get_mut(path) {
        *at = now;
        return;
    }
    if used.len() >= REMEMBERED {
        used.retain(|_, at| now.saturating_duration_since(*at) < KEEP_USED);
    }
    used.insert(path.to_path_buf(), now);
}

/// When `path` was last looked up in this process, where that is remembered.
pub(crate) fn last_use(path: &Path) -> Option<Instant> {
    USED.lock().get(path).copied()
}

/// Runs `take`, which removes what stands at `path`, unless the path was used within
/// [`KEEP_USED`] before `since` or after it: none then. `since` is a moment before the caller
/// read what else names the path. `take` runs under the lock, so it does nothing slow.
pub(crate) fn unless_used<T>(path: &Path, since: Instant, take: impl FnOnce() -> T) -> Option<T> {
    let mut used = USED.lock();
    let is_used = used
        .get(path)
        .is_some_and(|at| since.saturating_duration_since(*at) < KEEP_USED);
    if is_used {
        return None;
    }
    used.remove(path);
    Some(take())
}

/// Forgets the last use of `path`, as if [`KEEP_USED`] were over and the process another one.
#[cfg(test)]
pub(crate) fn forget(path: &Path) {
    USED.lock().remove(path);
}

#[cfg(test)]
#[path = "image_uses.test.rs"]
mod tests;

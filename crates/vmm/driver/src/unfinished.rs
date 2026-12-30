//! What a spawn has made so far.
//!
//! A spawn makes a run directory, a leaf and directories of its own before its process, and the
//! process before it is known to serve. [`Unfinished`] owns them from the first: dropped before
//! [`Unfinished::finish`], it ends the process, removes the directories and retires the leaf. So
//! no step that fails, now or in a later change, leaves a process or a leaf behind.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::exits::WatchedProcess;
use crate::jail::cgroup::{CgroupLeaf, LeafKeeper};
use crate::jail::run_dir::RunDir;

/// How long an unfinished spawn's process has to exit of its `SIGKILL`.
pub const UNFINISHED_EXIT: Duration = Duration::from_secs(2);

/// Ends the process of a spawn; answers whether its exit was seen.
pub type EndProcess = Box<dyn FnOnce() -> bool + Send>;

/// A spawn that has not finished.
pub struct Unfinished<'a> {
    keeper: &'a LeafKeeper<CgroupLeaf>,
    run_dir: RunDir,
    leaf: CgroupLeaf,
    own_dirs: Vec<PathBuf>,
    process: Option<EndProcess>,
    finished: bool,
}

impl std::fmt::Debug for Unfinished<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unfinished")
            .field("run_dir", &self.run_dir)
            .field("own_dirs", &self.own_dirs)
            .field("process", &self.process.is_some())
            .finish_non_exhaustive()
    }
}

impl<'a> Unfinished<'a> {
    /// A spawn that will make `run_dir`, `own_dirs` and `leaf`, whether or not any is there yet:
    /// a ready leaf is settled with the rest.
    pub fn new(
        keeper: &'a LeafKeeper<CgroupLeaf>,
        run_dir: RunDir,
        leaf: CgroupLeaf,
        own_dirs: Vec<PathBuf>,
    ) -> Self {
        Unfinished {
            keeper,
            run_dir,
            leaf,
            own_dirs,
            process: None,
            finished: false,
        }
    }

    /// The spawn has its process, which `end` ends.
    pub fn runs(&mut self, end: EndProcess) {
        self.process = Some(end);
    }

    /// The spawn has the process `process`.
    pub fn runs_watched(&mut self, process: &Arc<WatchedProcess>) {
        let process = Arc::clone(process);
        self.runs(Box::new(move || {
            let _ = process.kill();
            process.exit().wait(UNFINISHED_EXIT).is_some()
        }));
    }

    /// The spawn stands: all of it is the caller's.
    pub fn finish(mut self) {
        self.finished = true;
    }
}

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        let exited = self.process.take().is_none_or(|end| end());
        let _ = self.run_dir.remove();
        for dir in &self.own_dirs {
            remove_own_dir(dir);
        }
        // Retired and never reused. A process whose exit was not seen gives its leaf 5 s to empty.
        self.keeper.retire(self.leaf.clone(), !exited);
    }
}

/// Removes a directory a VMM was given for itself, and what a start laid out in it.
pub fn remove_own_dir(dir: &Path) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(dir = %dir.display(), %error, "a VMM's own directory was not removed");
        }
    }
}

#[cfg(test)]
#[path = "unfinished.test.rs"]
mod tests;

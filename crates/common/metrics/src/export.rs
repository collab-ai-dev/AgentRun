//! The export of a registry to files: once at exit, and every interval.

use std::fmt;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use snafu::{OptionExt, ResultExt, ensure};

use crate::encoder::TextEncoder;
use crate::error::{
    CreateDirectorySnafu, Error, IntervalTooShortSnafu, NoParentSnafu, RelativePathSnafu,
    RenameFileSnafu, SamePathSnafu, SpawnThreadSnafu, ThreadPanickedSnafu, WriteFileSnafu,
};
use crate::registry::Registry;

/// The shortest interval of the periodic export, in seconds.
pub const MIN_PERIODIC_INTERVAL_SECS: u64 = 10;

/// Where and when a process writes its registry to files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportSettings {
    /// Whether the registry is written once at exit.
    pub exit_snapshot: bool,
    /// The file of the exit snapshot; absolute. The file it replaces is kept with `.last` added
    /// to its name.
    pub exit_file: PathBuf,
    /// The periodic export; off when `None`.
    pub periodic: Option<PeriodicExport>,
}

/// The periodic export: the registry written every interval to one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodicExport {
    /// The interval, in seconds; at least [`MIN_PERIODIC_INTERVAL_SECS`].
    pub interval_secs: u64,
    /// The file; absolute, and not the exit file.
    pub file: PathBuf,
}

impl ExportSettings {
    /// The defaults for a process whose run directory is `run_dir`: the exit snapshot on, to
    /// `<run_dir>/metrics/exit.prom`, and no periodic export.
    pub fn defaults(run_dir: &Path) -> Self {
        Self {
            exit_snapshot: true,
            exit_file: run_dir.join("metrics").join("exit.prom"),
            periodic: None,
        }
    }

    /// Checks the settings: each path in use is absolute, the two paths differ, and the
    /// periodic interval is at least [`MIN_PERIODIC_INTERVAL_SECS`].
    pub fn validate(&self) -> Result<(), Error> {
        if self.exit_snapshot {
            ensure!(
                self.exit_file.is_absolute(),
                RelativePathSnafu {
                    path: &self.exit_file
                }
            );
        }
        if let Some(periodic) = &self.periodic {
            ensure!(
                periodic.file.is_absolute(),
                RelativePathSnafu {
                    path: &periodic.file
                }
            );
            ensure!(
                periodic.interval_secs >= MIN_PERIODIC_INTERVAL_SECS,
                IntervalTooShortSnafu {
                    interval_secs: periodic.interval_secs,
                    minimum: MIN_PERIODIC_INTERVAL_SECS,
                }
            );
            ensure!(
                !self.exit_snapshot || periodic.file != self.exit_file,
                SamePathSnafu {
                    path: &periodic.file
                }
            );
        }
        Ok(())
    }
}

/// Writes the registry to `path` in one step: the text goes to a sibling file, which then takes
/// the place of `path`, so a reader never sees half a snapshot. Creates the parent directory.
pub fn write_snapshot(registry: &Registry, path: &Path) -> Result<(), Error> {
    write_replacing(registry, path, false)
}

/// Writes the registry to `path` as [`write_snapshot`] does, keeping the file it replaces with
/// `.last` added to its name.
pub fn write_exit_snapshot(registry: &Registry, path: &Path) -> Result<(), Error> {
    write_replacing(registry, path, true)
}

fn write_replacing(registry: &Registry, path: &Path, keep_last: bool) -> Result<(), Error> {
    let parent = path.parent().context(NoParentSnafu { path })?;
    std::fs::create_dir_all(parent).context(CreateDirectorySnafu { path: parent })?;
    let text = TextEncoder::encode_to_string(registry);
    let staged = with_suffix(path, ".tmp");
    std::fs::write(&staged, text.as_bytes()).context(WriteFileSnafu { path: &staged })?;
    if keep_last {
        let last = with_suffix(path, ".last");
        match std::fs::rename(path, &last) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).context(RenameFileSnafu {
                    from: path,
                    to: &last,
                });
            }
        }
    }
    std::fs::rename(&staged, path).context(RenameFileSnafu {
        from: &staged,
        to: path,
    })
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// The export of one process's registry: the periodic thread while the process runs, and the exit
/// snapshot when it finishes.
///
/// [`Exporter::finish`] writes the exit snapshot; dropping an exporter only stops the periodic
/// thread.
pub struct Exporter {
    registry: &'static Registry,
    settings: ExportSettings,
    periodic: Option<Periodic>,
}

impl Exporter {
    /// Checks the settings and starts the periodic export, if any, on a thread of its own
    /// (`metrics-export`).
    pub fn start(registry: &'static Registry, settings: ExportSettings) -> Result<Self, Error> {
        settings.validate()?;
        let periodic = match &settings.periodic {
            Some(periodic) => Some(Periodic::spawn(
                registry,
                periodic.file.clone(),
                Duration::from_secs(periodic.interval_secs),
            )?),
            None => None,
        };
        Ok(Self {
            registry,
            settings,
            periodic,
        })
    }

    /// The periodic snapshots written so far.
    pub fn periodic_writes(&self) -> u64 {
        self.periodic.as_ref().map_or(0, Periodic::writes)
    }

    /// The periodic snapshots that could not be written so far.
    pub fn periodic_failures(&self) -> u64 {
        self.periodic.as_ref().map_or(0, Periodic::failures)
    }

    /// Stops the periodic export and writes the exit snapshot, if it is on.
    pub fn finish(mut self) -> Result<(), Error> {
        if let Some(periodic) = self.periodic.take() {
            periodic.stop()?;
        }
        if self.settings.exit_snapshot {
            write_exit_snapshot(self.registry, &self.settings.exit_file)?;
        }
        Ok(())
    }
}

impl Drop for Exporter {
    fn drop(&mut self) {
        if let Some(periodic) = self.periodic.take() {
            // Nothing can act on the error of a stop during a drop; `finish` reports it.
            let _ = periodic.stop();
        }
    }
}

impl fmt::Debug for Exporter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exporter")
            .field("settings", &self.settings)
            .field("periodic_writes", &self.periodic_writes())
            .field("periodic_failures", &self.periodic_failures())
            .finish()
    }
}

/// What the exporter and its periodic thread share.
struct Shared {
    stopped: Mutex<bool>,
    wake: Condvar,
    writes: AtomicU64,
    failures: AtomicU64,
}

/// The periodic thread.
pub(crate) struct Periodic {
    shared: Arc<Shared>,
    handle: JoinHandle<()>,
}

impl Periodic {
    pub(crate) fn spawn(
        registry: &'static Registry,
        file: PathBuf,
        interval: Duration,
    ) -> Result<Self, Error> {
        let shared = Arc::new(Shared {
            stopped: Mutex::new(false),
            wake: Condvar::new(),
            writes: AtomicU64::new(0),
            failures: AtomicU64::new(0),
        });
        let thread_shared = Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("metrics-export".to_owned())
            .spawn(move || run_periodic(registry, &file, interval, &thread_shared))
            .context(SpawnThreadSnafu)?;
        Ok(Self { shared, handle })
    }

    pub(crate) fn writes(&self) -> u64 {
        self.shared.writes.load(Ordering::Relaxed)
    }

    pub(crate) fn failures(&self) -> u64 {
        self.shared.failures.load(Ordering::Relaxed)
    }

    pub(crate) fn stop(self) -> Result<(), Error> {
        *self.shared.stopped.lock() = true;
        self.shared.wake.notify_all();
        self.handle.join().ok().context(ThreadPanickedSnafu)
    }
}

fn run_periodic(registry: &Registry, file: &Path, interval: Duration, shared: &Shared) {
    let mut next = Instant::now().checked_add(interval);
    loop {
        {
            let mut stopped = shared.stopped.lock();
            while !*stopped {
                match next {
                    Some(deadline) => {
                        if shared.wake.wait_until(&mut stopped, deadline).timed_out() {
                            break;
                        }
                    }
                    None => shared.wake.wait(&mut stopped),
                }
            }
            if *stopped {
                return;
            }
        }
        match write_snapshot(registry, file) {
            Ok(()) => shared.writes.fetch_add(1, Ordering::Relaxed),
            Err(_) => shared.failures.fetch_add(1, Ordering::Relaxed),
        };
        let now = Instant::now();
        next = next
            .and_then(|deadline| deadline.checked_add(interval))
            .map(|deadline| deadline.max(now));
    }
}

#[cfg(test)]
#[path = "export.test.rs"]
mod tests;

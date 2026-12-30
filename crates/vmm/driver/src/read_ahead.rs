//! The read-ahead of a restored guest's first reads from a flat memory image: the runs the
//! image's entry records, advised `POSIX_FADV_WILLNEED` in 128 KiB steps on a thread of their
//! own. One reading of an image stands for 2 s, so a burst of restores of one image reads it
//! once. A reading starts only while fewer than `burst_restores_at` restores are unanswered and
//! fewer readings than that run; a threshold of 0 turns the read-ahead off, as it turns the read
//! advice off. Only a Linux host advises anything.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::driver::ByteRun;
use crate::pool_metrics::{METRICS, ReadAheadResult};

/// The bytes of one advice.
pub const READ_AHEAD_STEP: u64 = 128 << 10;

/// How long one reading of an image stands for every restore of it.
pub const READ_AHEAD_STANDS: Duration = Duration::from_secs(2);

/// The read-ahead of one driver.
#[derive(Debug)]
pub struct ReadAhead {
    threshold: u32,
    running: Arc<AtomicU32>,
    /// The images read within the last [`READ_AHEAD_STANDS`], with when.
    recent: Mutex<Vec<(PathBuf, Instant)>>,
}

/// A reading admitted: counted among the running until it is dropped.
#[derive(Debug)]
pub struct ReadTicket {
    running: Arc<AtomicU32>,
}

impl Drop for ReadTicket {
    fn drop(&mut self) {
        self.running.fetch_sub(1, Ordering::AcqRel);
    }
}

impl ReadAhead {
    /// The read-ahead of a driver whose threshold is `burst_restores_at`.
    pub fn new(burst_restores_at: u32) -> Self {
        ReadAhead {
            threshold: burst_restores_at,
            running: Arc::new(AtomicU32::new(0)),
            recent: Mutex::new(Vec::new()),
        }
    }

    /// The readings running now.
    pub fn running(&self) -> u32 {
        self.running.load(Ordering::Acquire)
    }

    /// Admits a reading of `image` at `now` while `unanswered` restores are unanswered: none
    /// where the read-ahead is off, the burst or the readings reached the threshold, or the image
    /// was read within the last 2 s.
    pub fn admit(&self, image: &Path, unanswered: u32, now: Instant) -> Option<ReadTicket> {
        if self.threshold == 0 {
            return None;
        }
        let answer = self.admitted(image, unanswered, now);
        METRICS.read_ahead(match &answer {
            Ok(_) => ReadAheadResult::Started,
            Err(why) => *why,
        });
        answer.ok()
    }

    fn admitted(
        &self,
        image: &Path,
        unanswered: u32,
        now: Instant,
    ) -> Result<ReadTicket, ReadAheadResult> {
        if unanswered >= self.threshold {
            return Err(ReadAheadResult::Burst);
        }
        let mut recent = self.recent.lock();
        recent.retain(|(_, at)| now.saturating_duration_since(*at) < READ_AHEAD_STANDS);
        if recent.iter().any(|(path, _)| path == image) {
            return Err(ReadAheadResult::SameImage);
        }
        self.running
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |running| {
                (running < self.threshold).then_some(running + 1)
            })
            .map_err(|_| ReadAheadResult::Burst)?;
        recent.push((image.to_path_buf(), now));
        Ok(ReadTicket {
            running: Arc::clone(&self.running),
        })
    }

    /// Reads `runs` of `image` ahead on a thread of their own where a reading is admitted;
    /// answers whether one started.
    pub fn start(&self, image: &Path, runs: &[ByteRun], unanswered: u32) -> bool {
        if runs.is_empty() {
            return false;
        }
        let Some(ticket) = self.admit(image, unanswered, Instant::now()) else {
            return false;
        };
        let image = image.to_path_buf();
        let runs = runs.to_vec();
        // A thread that does not start drops its ticket with the closure.
        std::thread::Builder::new()
            .name("vmm-read-ahead".to_owned())
            .spawn(move || {
                let _ticket = ticket;
                advise(&image, &runs);
            })
            .is_ok()
    }
}

/// The steps of `runs`: each cut into pieces of at most [`READ_AHEAD_STEP`] bytes, in order.
pub fn steps(runs: &[ByteRun]) -> impl Iterator<Item = ByteRun> + '_ {
    runs.iter().flat_map(|run| {
        let end = run.offset.saturating_add(run.len);
        (run.offset..end)
            .step_by(usize::try_from(READ_AHEAD_STEP).unwrap_or(usize::MAX))
            .map(move |offset| ByteRun {
                offset,
                len: (end - offset).min(READ_AHEAD_STEP),
            })
    })
}

#[cfg(target_os = "linux")]
fn advise(image: &Path, runs: &[ByteRun]) {
    let Ok(file) = std::fs::File::open(image) else {
        return;
    };
    let started = std::time::Instant::now();
    let (mut steps_asked, mut bytes) = (0u64, 0u64);
    for step in steps(runs) {
        let _ = rustix::fs::fadvise(
            &file,
            step.offset,
            std::num::NonZeroU64::new(step.len),
            rustix::fs::Advice::WillNeed,
        );
        steps_asked += 1;
        bytes = bytes.saturating_add(step.len);
    }
    // The advice only asks the page cache: the reads run on after it answers.
    tracing::info!(
        image = %image.display(),
        runs = runs.len(),
        steps = steps_asked,
        bytes,
        took_ms = started.elapsed().as_millis(),
        "an image's first reads are asked ahead"
    );
}

#[cfg(not(target_os = "linux"))]
fn advise(_image: &Path, _runs: &[ByteRun]) {}

#[cfg(test)]
#[path = "read_ahead.test.rs"]
mod tests;

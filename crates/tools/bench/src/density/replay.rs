//! Recorded work, played again: the calls that an agent made of its sandbox, each after the pause
//! that it had.
//!
//! - A sandbox plays one recording from its first call to its last, then ends: each call reads
//!   what the ones before it wrote. The one that takes its place plays the template's next one.
//! - A life stretches the pauses, never the calls.
//! - The pause after a call counts from its end, or from when it would have ended where it was
//!   recorded: a faster host does not shorten the pause.
//! - Between two windows the replay stands still. Were the calls that came due then made together,
//!   the window would open with a burst that no agent makes.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use snafu::ResultExt as _;

use crate::density::error::{BadFileSnafu, ReadFileSnafu, Result};

/// One call of a recording.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// The pause before it, from the end of the call before.
    pub gap_ms: u64,
    /// How long it took where it was recorded.
    pub recorded_ms: u64,
    /// What it does: `network` calls ask others, and are judged apart.
    pub kind: String,
    /// The shell command.
    pub command: String,
}

/// The calls of one attempt at a task, in order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    /// Where it comes from.
    pub name: String,
    pub steps: Vec<Step>,
}

/// The recordings of each template, by its id.
#[derive(Clone, Debug, Default)]
pub struct Recordings(BTreeMap<String, Vec<Arc<Recording>>>);

impl Recordings {
    /// Reads `<id>.json` of `dir` for each of `ids`. A template without a recording, and a
    /// recording without a call, are refused.
    pub fn read<'a>(dir: &Path, ids: impl Iterator<Item = &'a str>) -> Result<Self> {
        let mut recordings = BTreeMap::new();
        for id in ids {
            let path = dir.join(format!("{id}.json"));
            let text = std::fs::read(&path).context(ReadFileSnafu { path: &path })?;
            let read: Vec<Recording> = match serde_json::from_slice(&text) {
                Ok(read) => read,
                Err(error) => {
                    return BadFileSnafu {
                        path,
                        reason: error.to_string(),
                    }
                    .fail();
                }
            };
            if read.is_empty() || read.iter().any(|one| one.steps.is_empty()) {
                return BadFileSnafu {
                    path,
                    reason: "a template needs a recording, and a recording a call",
                }
                .fail();
            }
            recordings.insert(id.to_owned(), read.into_iter().map(Arc::new).collect());
        }
        Ok(Recordings(recordings))
    }

    /// The digest of every call: two runs whose digests differ played other work.
    pub fn digest(&self) -> String {
        let mut digest = Sha256::new();
        let mut part = |text: &str| {
            digest.update((text.len() as u64).to_be_bytes());
            digest.update(text.as_bytes());
        };
        for (id, recordings) in &self.0 {
            for recording in recordings {
                part(id);
                part(&recording.name);
                for step in &recording.steps {
                    part(&format!("{} {}", step.gap_ms, step.recorded_ms));
                    part(&step.kind);
                    part(&step.command);
                }
            }
        }
        hex::encode(digest.finalize())
    }

    /// The recording that the sandbox of `turn` plays of the template `id`.
    pub fn of_turn(&self, id: &str, turn: u32) -> Option<Arc<Recording>> {
        let of_template = self.0.get(id)?;
        of_template
            .get(turn as usize % of_template.len().max(1))
            .cloned()
    }
}

/// How far a sandbox is in its recording. Its times count from the start of the run.
#[derive(Clone, Debug)]
pub struct Player {
    recording: Arc<Recording>,
    next: usize,
    stretch: f64,
    due: Duration,
    /// When the replay stood still, where it does.
    stood: Option<Duration>,
}

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

impl Player {
    /// A sandbox that begins `recording` at `now`. `life`, in seconds, is its whole life; `part`,
    /// from 0 to 1, is how much of the recording's time passes before its first call: sandboxes
    /// that are created together do not work in step.
    pub fn begin(recording: Arc<Recording>, life: Option<f64>, part: f64, now: Duration) -> Self {
        let sum = |of: fn(&Step) -> u64| -> f64 {
            recording.steps.iter().map(of).sum::<u64>() as f64 / 1e3
        };
        let (gaps, calls) = (sum(|step| step.gap_ms), sum(|step| step.recorded_ms));
        let stretch = match life {
            Some(life) if gaps > 0.0 => ((life - calls) / gaps).max(0.0),
            _ => 1.0,
        };
        let first = recording.steps.first().map_or(0, |step| step.gap_ms);
        let wait = part * (gaps * stretch + calls) + first as f64 / 1e3 * stretch;
        Player {
            recording,
            next: 0,
            stretch,
            due: now + Duration::from_secs_f64(wait),
            stood: None,
        }
    }

    /// The recording's name.
    pub fn name(&self) -> &str {
        &self.recording.name
    }

    /// The next call, its number and when it is due; `None` once the last one was made.
    pub fn upcoming(&self) -> Option<(usize, &Step, Duration)> {
        let step = self.recording.steps.get(self.next)?;
        Some((self.next, step, self.due))
    }

    /// The next call began at `began` and ended at `ended`.
    pub fn made(&mut self, began: Duration, ended: Duration) {
        let recorded = self.recording.steps.get(self.next);
        let until = began + recorded.map_or(Duration::ZERO, |step| ms(step.recorded_ms));
        self.next += 1;
        if let Some(step) = self.recording.steps.get(self.next) {
            self.due = ended.max(until) + ms(step.gap_ms).mul_f64(self.stretch);
        }
    }

    /// The window ended at `now`: the replay stands still.
    pub fn stand(&mut self, now: Duration) {
        self.stood = Some(now);
    }

    /// The next window opened at `now`: every due time moves by the time that the replay stood.
    pub fn resume(&mut self, now: Duration) {
        if let Some(stood) = self.stood.take() {
            self.due += now.saturating_sub(stood);
        }
    }
}

#[cfg(test)]
#[path = "replay.test.rs"]
mod tests;

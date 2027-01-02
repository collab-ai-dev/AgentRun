//! The remote process's health, judged by the beats of its watch.
//!
//! A watch beats every [`BEAT`]. A process that misses [`MISSED_BEATS`] of them is hung, and so is
//! one whose shared state leaves a probe unanswered for [`UNANSWERED_HUNG`] while its beats flow.
//! One whose process or connection ended is down at once, and one that runs and speaks another
//! major version is told apart from it. The backings of a hung or down process, or of one of
//! another version, are withdrawn: every exchange but the watch is refused at once and retryably,
//! so a create fails fast and placement chooses another node.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1 as wire;
use parking_lot::Mutex;

use crate::error::EngineError;
use crate::metrics::RemoteHealthLabel;
use crate::subsystems::RemoteChannel;

/// The watch's beat interval.
pub const BEAT: Duration = Duration::from_millis(500);
/// The beats a process misses before it is hung.
pub const MISSED_BEATS: u32 = 10;
/// The silence after which a process is hung: [`MISSED_BEATS`] beats.
pub const HUNG_AFTER: Duration = Duration::from_millis(500 * MISSED_BEATS as u64);
/// How long a probe of the shared state stays unanswered, while beats flow, before the process
/// is hung.
pub const UNANSWERED_HUNG: Duration = Duration::from_secs(5);
const REDIAL_FIRST: Duration = Duration::from_millis(100);
const REDIAL_MOST: Duration = Duration::from_secs(1);

/// The judgement of the remote process.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// No beat read yet.
    Unknown,
    /// It serves and presents devices.
    Serving,
    /// It beats but serves nothing now: it recovers, or presents no device.
    NotServing,
    /// It stopped beating, or its shared state stalls.
    Hung,
    /// Its watch ended, and no beat was read since.
    Down,
    /// It runs and speaks another major version of the channel, which this build refuses.
    OtherVersion,
}

impl Health {
    /// Whether backings serve now.
    pub fn serves(self) -> bool {
        self == Health::Serving
    }

    /// Whether its backings are withdrawn: refused at once.
    pub fn withdrawn(self) -> bool {
        matches!(self, Health::Hung | Health::Down | Health::OtherVersion)
    }

    fn text(self) -> &'static str {
        match self {
            Health::Unknown => "unknown",
            Health::Serving => "serving",
            Health::NotServing => "not_serving",
            Health::Hung => "hung",
            Health::Down => "down",
            Health::OtherVersion => "other_version",
        }
    }

    fn label(self) -> RemoteHealthLabel {
        match self {
            Health::Unknown => RemoteHealthLabel::Unknown,
            Health::Serving => RemoteHealthLabel::Serving,
            Health::NotServing => RemoteHealthLabel::NotServing,
            Health::Hung => RemoteHealthLabel::Hung,
            Health::Down => RemoteHealthLabel::Down,
            Health::OtherVersion => RemoteHealthLabel::OtherVersion,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Beat {
    at: Instant,
    serving: bool,
    devices: bool,
    pages: bool,
    unanswered: Duration,
    room_low: bool,
}

/// How a watch ended.
#[derive(Debug)]
struct Ended {
    reason: String,
    /// By the version of what answered.
    is_version: bool,
}

#[derive(Debug, Default)]
struct Seen {
    dialed: Option<Instant>,
    beat: Option<Beat>,
    /// Since when beats flow with no gap over two beats.
    flowing: Option<Instant>,
    /// How the last watch ended, until the next beat.
    ended: Option<Ended>,
}

/// What the node's watch of the remote process saw, and its judgement.
#[derive(Debug, Default)]
pub struct RemoteHealth {
    seen: Mutex<Seen>,
    stopped: AtomicBool,
    reported: Mutex<Option<Health>>,
}

impl RemoteHealth {
    /// A health that has seen nothing.
    pub fn new() -> Self {
        RemoteHealth::default()
    }

    /// A watch was dialed at `at`: what an earlier one saw goes, but that it ended. The service
    /// manager keeps the socket of a process that is gone, so a dial alone proves nobody there.
    pub fn dialed(&self, at: Instant) {
        let mut seen = self.seen.lock();
        *seen = Seen {
            dialed: Some(at),
            ended: seen.ended.take(),
            ..Seen::default()
        };
    }

    /// A beat of `status` was read at `at`.
    pub fn beat(&self, at: Instant, status: &wire::Status) {
        let mut seen = self.seen.lock();
        // Unanswered time counts only while beats flow: the first beats after a stop carry its
        // age.
        let gap = seen
            .beat
            .is_none_or(|last| at.saturating_duration_since(last.at) > BEAT * 2);
        if gap {
            seen.flowing = Some(at);
        }
        seen.beat = Some(Beat {
            at,
            serving: status.phase == wire::Phase::Serving as i32,
            devices: status.devices.is_some(),
            pages: status.pages_memory,
            unanswered: Duration::from_millis(status.unanswered_ms),
            room_low: status.device_room_low,
        });
        seen.ended = None;
    }

    /// The watch ended, or no dial reaches the process, for `reason`.
    pub fn ended(&self, reason: impl Into<String>) {
        self.end(reason.into(), false);
    }

    /// The watch ended, or no dial reaches the process, by `error`, which may be the version of a
    /// process that runs.
    pub fn ended_by(&self, error: &EngineError) {
        let is_version = matches!(error, EngineError::RemoteVersion { .. });
        self.end(error.to_string(), is_version);
    }

    fn end(&self, reason: String, is_version: bool) {
        *self.seen.lock() = Seen {
            ended: Some(Ended { reason, is_version }),
            ..Seen::default()
        };
    }

    /// The judgement at `now`, with its reason.
    pub fn judge(&self, now: Instant) -> (Health, String) {
        let seen = self.seen.lock();
        if let Some(Ended { reason, is_version }) = &seen.ended {
            // One that refuses a version does so at once: a dial that hears nothing found none.
            let heard = |dialed| now.saturating_duration_since(dialed) < HUNG_AFTER;
            if *is_version && seen.dialed.is_none_or(heard) {
                return (Health::OtherVersion, reason.clone());
            }
            return (
                Health::Down,
                format!("no beat since its watch ended: {reason}"),
            );
        }
        let Some(dialed) = seen.dialed else {
            return (Health::Unknown, "no watch is dialed yet".to_owned());
        };
        let last = seen.beat.map_or(dialed, |beat| beat.at.max(dialed));
        let silent = now.saturating_duration_since(last);
        if silent >= HUNG_AFTER {
            return (
                Health::Hung,
                format!(
                    "no beat for {} ms, past {MISSED_BEATS} missed beats",
                    silent.as_millis()
                ),
            );
        }
        let Some(beat) = seen.beat else {
            return (Health::Unknown, "no beat yet".to_owned());
        };
        let flowing = now.saturating_duration_since(seen.flowing.unwrap_or(beat.at));
        let stalled = beat.unanswered.min(flowing);
        if stalled >= UNANSWERED_HUNG {
            return (
                Health::Hung,
                format!(
                    "its shared state left a probe unanswered for {} ms",
                    stalled.as_millis()
                ),
            );
        }
        if !beat.serving {
            return (Health::NotServing, "it recovers".to_owned());
        }
        if !beat.devices {
            return (Health::NotServing, "it presents no device".to_owned());
        }
        (Health::Serving, "it serves".to_owned())
    }

    /// The judgement now.
    pub fn judged(&self) -> (Health, String) {
        self.judge(Instant::now())
    }

    /// Whether it serves now and pages guests' memory, with devices or without.
    pub fn pages(&self) -> bool {
        let (judged, _) = self.judged();
        matches!(judged, Health::Serving | Health::NotServing)
            && (self.seen.lock().beat).is_some_and(|beat| beat.serving && beat.pages)
    }

    /// Whether the last beat said that the host holds nearly as many ublk devices as its driver
    /// allows. A process that is not heard of is judged by its silence.
    pub fn room_low(&self) -> bool {
        self.seen.lock().beat.is_some_and(|beat| beat.room_low)
    }

    /// Ends the watch thread at its next read.
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    /// Watches the remote process at `channel` on a thread of its own, which ends once the
    /// health is dropped or stopped.
    pub fn watch(channel: RemoteChannel) -> std::io::Result<Arc<RemoteHealth>> {
        let health = Arc::new(RemoteHealth::new());
        let weak = Arc::downgrade(&health);
        std::thread::Builder::new()
            .name("remote-health".to_owned())
            .spawn(move || watch_loop(&weak, &channel))?;
        Ok(health)
    }

    /// Sets the gauges, and logs a change of judgement.
    fn report(&self) {
        let (health, reason) = self.judged();
        crate::metrics::METRICS
            .remote_up
            .set(i64::from(health.serves()));
        let mut reported = self.reported.lock();
        if *reported == Some(health) {
            return;
        }
        let gauge = &crate::metrics::METRICS.remote_health;
        if let Some(before) = *reported {
            gauge.with(before.label()).set(0);
        }
        gauge.with(health.label()).set(1);
        let from = reported.map_or("unknown", Health::text);
        *reported = Some(health);
        if health.withdrawn() {
            tracing::warn!(from, to = health.text(), %reason, "the remote process's backings are withdrawn");
        } else {
            tracing::info!(from, to = health.text(), %reason, "the remote process's health moved");
        }
    }

    fn live(weak: &Weak<RemoteHealth>) -> Option<Arc<RemoteHealth>> {
        weak.upgrade()
            .filter(|health| !health.stopped.load(Ordering::Relaxed))
    }
}

fn watch_loop(weak: &Weak<RemoteHealth>, channel: &RemoteChannel) {
    let mut redial = REDIAL_FIRST;
    loop {
        let dialed = channel.watch();
        {
            let Some(health) = RemoteHealth::live(weak) else {
                return;
            };
            match &dialed {
                Ok(_) => health.dialed(Instant::now()),
                Err(error) => health.ended_by(error),
            }
            health.report();
        }
        if let Ok(mut watch) = dialed {
            loop {
                // No strong hold across the read: a dropped health ends the thread.
                let read = watch.beat_within(BEAT);
                let Some(health) = RemoteHealth::live(weak) else {
                    return;
                };
                match read {
                    Ok(Some(status)) => {
                        health.beat(Instant::now(), &status);
                        redial = REDIAL_FIRST;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        health.ended_by(&error);
                        health.report();
                        break;
                    }
                }
                health.report();
            }
        }
        std::thread::sleep(redial);
        redial = (redial * 2).min(REDIAL_MOST);
    }
}

#[cfg(test)]
#[path = "health.test.rs"]
mod tests;

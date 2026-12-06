//! The guest's sentries as diagnostics read them: the sentry the agent itself started, read
//! through the agent's own connection and its log ring, and the sentries of the index the OCI
//! runtime keeps, read from outside through their control sockets and log files.
//!
//! - **The agent's sentry** comes first in an answer, where one started: an [`OwnSentry`] names
//!   its log ring (whole lines, positions since the sentry's first byte) and answers its checks.
//!   With no running sentry it is reported with its last lines and why. Its cursor is
//!   `agent:<ring serial>`, so the next sentry's log is a new source.
//! - **The index** is read through the sentry control crate's [`SentryIndex`]: by rising pid,
//!   only the entries whose file name is their `pid=` and whose process's first argument ends in
//!   `agentrun-sentry`, so an entry a crashed launcher left is passed over. The OCI runtime is
//!   the index's only writer; the agent writes no entry of it.
//! - **A drain** answers within 384 KiB and 10 s, at most 64 sentries while 8 KiB of room
//!   remains, each wait at most the smaller of the time left and 5 s. Metrics past half the room
//!   are dropped with an error; the log gets half of the text room, at most 64 KiB, the newest
//!   whole lines past the cursor.
//! - **Cursors**, one a sentry (`agent:<ring serial>`, `oci:<waiter pid>`): an answer's offer
//!   names where each log was read to, and the next request's confirmation of that offer moves
//!   the cursor there; a log shorter than its cursor is a new one and starts again; bytes passed
//!   over, or lost from the ring before a read, count as dropped; at most 8 offers stay open; the
//!   cursors of gone sentries are dropped.
//! - **Dumps** answer within 896 KiB: the newest 16 KiB of each log, the metrics and check, and
//!   each sentry's dump read through its waiter; a dump cut short says so and names how to ask
//!   for one sentry alone. The agent's sentry is dumped where no container is named.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{
    SentryDiagnostics, SentryHealth, SentryLauncher, SentryMetric, SentryMetricKind, SentryStuck,
};
pub use agentrun_sentry_control::IndexEntry;
use agentrun_sentry_control::{
    ControlClient, HealthReport, MetricKind, MetricSample, Reply, Request, SentryIndex,
};

/// The OCI runtime's index of its sentries.
pub const INDEX: &str = agentrun_sentry_control::INDEX_DIR;
/// A drain's room in an answer.
pub const DRAIN_ROOM: usize = 384 << 10;
/// A dump answer's room.
pub const DUMP_ROOM: usize = 896 << 10;
/// A drain's deadline.
pub const DRAIN_DEADLINE: Duration = Duration::from_secs(10);
/// The longest wait for one sentry.
pub const SENTRY_WAIT: Duration = Duration::from_secs(5);
/// The sentries an answer names at most.
pub const SENTRIES_MOST: usize = 64;
/// What a drain says of the agent's sentry where none runs.
pub const ENDED: &str = "the sentry ended; its log holds its last lines";
/// The room an answer keeps for one more sentry.
const ROOM_FOR_ONE: usize = 8 << 10;
/// The most log one sentry's report carries.
const LOG_MOST: usize = 64 << 10;
/// The log a dump carries.
const DUMP_LOG: usize = 16 << 10;
/// The longest error text.
const ERROR_MOST: usize = 1024;
/// The offers open at once.
const OFFERS_OPEN: usize = 8;

/// The log of the agent's sentry as its ring holds it now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnLog {
    /// The ring's serial: one a sentry start.
    pub serial: u64,
    /// The position of the ring's first byte since the sentry's first byte; a line starts there,
    /// and the bytes before it left the ring.
    pub first: u64,
    /// The bytes the ring holds.
    pub bytes: Vec<u8>,
    /// Whether the sentry runs.
    pub running: bool,
}

impl OwnLog {
    /// The position past the ring's last byte.
    pub fn length(&self) -> u64 {
        self.first
            .saturating_add(u64::try_from(self.bytes.len()).unwrap_or(u64::MAX))
    }
}

/// The sentry the agent started, as a drain reads it from inside the agent.
pub trait OwnSentry: Send + Sync {
    /// The log of the latest sentry, running or ended; none where none started.
    fn log(&self) -> Option<OwnLog>;

    /// Asks the running sentry through the agent's connection and waits at most `wait` for the
    /// reply (a late reply is dropped); why not where none runs or none came.
    fn ask(&self, request: &Request, wait: Duration) -> Result<Reply, String>;

    /// The waiter's pid and the control socket of the running sentry, for a dump.
    fn dump_target(&self) -> Option<(i32, PathBuf)>;

    /// The check a look of a leased recording asks, which paces the sentry's watchdog: the
    /// answer is not kept, a finding is the sentry's log line.
    fn pace(&self) {
        let _ = self.ask(&Request::Health, SENTRY_WAIT);
    }
}

/// The sentries of the index at `index`, by rising pid: entries named by their `pid=` whose
/// process (read under `proc`) runs `agentrun-sentry`.
pub fn read_index(index: &Path, proc: &Path) -> Vec<IndexEntry> {
    SentryIndex::at(index).list_under(proc)
}

/// One sentry's log cursor: where the confirmed answers read to and the bytes they dropped, and
/// each open offer with where it read to and the bytes dropped by then.
#[derive(Debug, Default)]
struct Cursor {
    confirmed: u64,
    dropped: u64,
    offers: VecDeque<(u64, u64, u64)>,
}

/// The log cursors of the guest's sentries, by key.
#[derive(Debug, Default)]
pub struct Cursors {
    cursors: BTreeMap<String, Cursor>,
}

impl Cursors {
    /// Confirms `offer` for every sentry: each cursor moves to where that offer read its log.
    pub fn confirm(&mut self, offer: u64) {
        for cursor in self.cursors.values_mut() {
            if let Some(position) = cursor.offers.iter().position(|(held, ..)| *held == offer) {
                (_, cursor.confirmed, cursor.dropped) = cursor.offers[position];
                cursor.offers.drain(..=position);
            }
        }
    }

    /// Reads the log at `path` past the cursor of `key`, at most `room` bytes of whole lines,
    /// the newest where more waits, and records where `offer` read to. Answers the text and the
    /// bytes dropped since the sentry started.
    pub fn read(
        &mut self,
        key: &str,
        path: &Path,
        room: usize,
        offer: u64,
    ) -> std::io::Result<(String, u64)> {
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        self.read_with(key, 0, length, room, offer, |from| {
            file.seek(SeekFrom::Start(from))?;
            let mut bytes = Vec::new();
            (&mut file).take(length - from).read_to_end(&mut bytes)?;
            Ok(bytes)
        })
    }

    /// [`Cursors::read`] over the agent's log ring.
    pub fn read_ring(&mut self, key: &str, log: &OwnLog, room: usize, offer: u64) -> (String, u64) {
        let read = self.read_with(key, log.first, log.length(), room, offer, |from| {
            let at = usize::try_from(from.saturating_sub(log.first)).unwrap_or(usize::MAX);
            Ok(log.bytes.get(at..).unwrap_or_default().to_vec())
        });
        read.unwrap_or_default()
    }

    /// Reads a log that holds its bytes from `first` (a line's start; the ones before it were
    /// lost) to `length`, `fetch` answering the bytes from a position to the end.
    fn read_with(
        &mut self,
        key: &str,
        first: u64,
        length: u64,
        room: usize,
        offer: u64,
        fetch: impl FnOnce(u64) -> std::io::Result<Vec<u8>>,
    ) -> std::io::Result<(String, u64)> {
        let cursor = self.cursors.entry(key.to_string()).or_default();
        if length < cursor.confirmed {
            // A log shorter than its cursor is a new one.
            *cursor = Cursor::default();
        }
        let start = cursor.confirmed;
        let room = u64::try_from(room).unwrap_or(u64::MAX);
        let from = start
            .max(length.saturating_sub(room))
            .max(first)
            .min(length);
        let bytes = fetch(from)?;
        // Whole lines only: a cut first line is passed over, an unended last one waits. A read
        // from where the kept bytes begin starts on a line.
        let mut begin = 0;
        if from > start && from != first && !bytes.is_empty() {
            begin = bytes
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(bytes.len(), |at| at + 1);
        }
        let end = bytes
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(begin, |at| at + 1)
            .max(begin);
        // Bytes passed over since the confirmed read; an offer sent again counts them once.
        let skipped = from.saturating_sub(start) + u64::try_from(begin).unwrap_or(0);
        let dropped = cursor.dropped.saturating_add(skipped);
        let read_to = from + u64::try_from(end).unwrap_or(0);
        if cursor.offers.len() >= OFFERS_OPEN {
            cursor.offers.pop_front();
        }
        cursor
            .offers
            .push_back((offer, read_to.max(start), dropped));
        Ok((
            String::from_utf8_lossy(&bytes[begin..end]).into_owned(),
            dropped,
        ))
    }

    /// Drops the cursors of sentries no longer named.
    pub fn keep_only(&mut self, keys: &[String]) {
        self.cursors.retain(|key, _| keys.contains(key));
    }
}

/// The key of a sentry's cursor.
pub fn key_of(entry: &IndexEntry) -> String {
    format!("oci:{}", entry.pid)
}

/// The key of the cursor of the agent's sentry.
pub fn own_key(log: &OwnLog) -> String {
    format!("agent:{}", log.serial)
}

fn cut(text: &str, most: usize) -> String {
    let mut end = text.len().min(most);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}

fn health_of(report: HealthReport) -> SentryHealth {
    SentryHealth {
        timeout_ms: report.bound_ms,
        table_busy: report.table_busy,
        stuck: report
            .items
            .into_iter()
            .map(|item| SentryStuck {
                stuck_ms: item.stuck_ms,
                pid: item.thread.as_ref().map(|thread| i64::from(thread.pid)),
                tid: item.thread.as_ref().map(|thread| i64::from(thread.tid)),
                host_tid: item
                    .thread
                    .as_ref()
                    .map(|thread| i64::from(thread.host_tid)),
                comm: item.thread.as_ref().map(|thread| thread.comm.clone()),
                call: item.thread.as_ref().and_then(|thread| thread.call),
                request: (!item.request.is_empty()).then_some(item.request),
            })
            .collect(),
        async_stuck_ms: Some(report.async_stuck_ms),
    }
}

fn metric_of(sample: MetricSample) -> SentryMetric {
    SentryMetric {
        name: sample.name,
        kind: match sample.kind {
            MetricKind::Counter => SentryMetricKind::Counter,
            MetricKind::Gauge => SentryMetricKind::Gauge,
        },
        labels: sample.labels.into_iter().collect(),
        value: sample.value,
    }
}

fn metric_size(metric: &SentryMetric) -> usize {
    48 + metric.name.len()
        + metric
            .labels
            .iter()
            .map(|(name, value)| name.len() + value.len() + 8)
            .sum::<usize>()
}

/// A sentry's check and metrics, each asked through `call`, or why not.
fn ask_with(
    mut call: impl FnMut(&Request) -> Result<Reply, String>,
) -> (Option<SentryHealth>, Vec<SentryMetric>, Vec<String>) {
    let mut errors = Vec::new();
    let health = match call(&Request::Health) {
        Ok(Reply::Health(report)) => Some(health_of(report)),
        Ok(other) => {
            errors.push(format!("the check answered {}", other.kind()));
            None
        }
        Err(error) => {
            errors.push(format!("the check failed: {error}"));
            None
        }
    };
    let metrics = match call(&Request::Metrics) {
        Ok(Reply::Metrics(samples)) => samples.into_iter().map(metric_of).collect(),
        Ok(other) => {
            errors.push(format!("the metrics answered {}", other.kind()));
            Vec::new()
        }
        Err(error) => {
            errors.push(format!("the metrics failed: {error}"));
            Vec::new()
        }
    };
    (health, metrics, errors)
}

/// What a sentry answers through its socket: its check and its metrics, or why not.
fn ask(socket: &Path, wait: Duration) -> (Option<SentryHealth>, Vec<SentryMetric>, Vec<String>) {
    let mut client = match ControlClient::connect(socket, Some(wait.max(Duration::from_millis(1))))
    {
        Ok(client) => client,
        Err(error) => {
            return (
                None,
                Vec::new(),
                vec![format!("the sentry did not answer: {error}")],
            );
        }
    };
    ask_with(|request| client.call(request, &[]).map_err(|error| error.to_string()))
}

/// What the agent's sentry answers through the agent's connection, each wait at most `wait`;
/// with none running, why.
fn ask_own(
    own: &dyn OwnSentry,
    running: bool,
    wait: Duration,
) -> (Option<SentryHealth>, Vec<SentryMetric>, Vec<String>) {
    if !running {
        return (None, Vec::new(), vec![ENDED.to_string()]);
    }
    ask_with(|request| own.ask(request, wait.max(Duration::from_millis(1))))
}

fn no_health() -> SentryHealth {
    SentryHealth {
        timeout_ms: 0,
        table_busy: false,
        stuck: Vec::new(),
        async_stuck_ms: None,
    }
}

/// Fits metrics into `room` bytes: past it they are dropped with an error.
fn fit_metrics(
    metrics: Vec<SentryMetric>,
    room: usize,
    errors: &mut Vec<String>,
) -> Vec<SentryMetric> {
    let total: usize = metrics.iter().map(metric_size).sum();
    if total <= room {
        return metrics;
    }
    errors.push(format!(
        "{} metrics of {total} bytes passed the answer's room",
        metrics.len()
    ));
    Vec::new()
}

fn error_text(errors: Vec<String>) -> Option<String> {
    (!errors.is_empty()).then(|| cut(&errors.join("; "), ERROR_MOST))
}

/// A drain of the agent's sentry, where one started, then of every sentry the index names,
/// under `offer`. Blocks.
pub fn drain(
    index: &Path,
    proc: &Path,
    own: Option<&dyn OwnSentry>,
    cursors: &mut Cursors,
    offer: u64,
) -> Vec<SentryDiagnostics> {
    let started = Instant::now();
    let own_log = own.and_then(OwnSentry::log);
    let entries = read_index(index, proc);
    let mut keys: Vec<String> = entries.iter().map(key_of).collect();
    keys.extend(own_log.as_ref().map(own_key));
    cursors.keep_only(&keys);
    let mut room = DRAIN_ROOM;
    let mut reports = Vec::new();
    if let (Some(own), Some(log)) = (own, own_log) {
        let left = DRAIN_DEADLINE.saturating_sub(started.elapsed());
        let (health, metrics, mut errors) = ask_own(own, log.running, left.min(SENTRY_WAIT));
        let metrics = fit_metrics(metrics, room / 2, &mut errors);
        let used_metrics: usize = metrics.iter().map(metric_size).sum();
        let text_room = (room - used_metrics) / 2;
        let (text, dropped) =
            cursors.read_ring(&own_key(&log), &log, text_room.min(LOG_MOST), offer);
        room = room.saturating_sub(used_metrics + text.len() + 512);
        reports.push(SentryDiagnostics {
            launcher: SentryLauncher::Agent,
            container: None,
            log: text,
            log_dropped_bytes: dropped,
            metrics,
            health: health.unwrap_or_else(no_health),
            dump: None,
            error: error_text(errors),
        });
    }
    for entry in entries.iter().take(SENTRIES_MOST - reports.len()) {
        let left = DRAIN_DEADLINE.saturating_sub(started.elapsed());
        if room < ROOM_FOR_ONE || left.is_zero() {
            break;
        }
        let (health, metrics, mut errors) = ask(&entry.socket, left.min(SENTRY_WAIT));
        let metrics = fit_metrics(metrics, room / 2, &mut errors);
        let used_metrics: usize = metrics.iter().map(metric_size).sum();
        let text_room = (room - used_metrics) / 2;
        let (log, dropped) =
            match cursors.read(&key_of(entry), &entry.log, text_room.min(LOG_MOST), offer) {
                Ok(read) => read,
                Err(error) => {
                    errors.push(format!("the log did not read: {error}"));
                    (String::new(), 0)
                }
            };
        room = room.saturating_sub(used_metrics + log.len() + 512);
        reports.push(SentryDiagnostics {
            launcher: SentryLauncher::Oci,
            container: Some(cut(&entry.container, 1024)),
            log,
            log_dropped_bytes: dropped,
            metrics,
            health: health.unwrap_or_else(no_health),
            dump: None,
            error: error_text(errors),
        });
    }
    reports
}

/// The newest whole lines of `bytes`, at most `most` bytes; `whole` where the first byte starts
/// a line.
fn newest_of(bytes: &[u8], most: usize, whole: bool) -> String {
    let from = bytes.len().saturating_sub(most);
    let tail = &bytes[from..];
    let begin = if from > 0 || !whole {
        tail.iter()
            .position(|byte| *byte == b'\n')
            .map_or(tail.len(), |at| at + 1)
    } else {
        0
    };
    String::from_utf8_lossy(&tail[begin..]).into_owned()
}

/// The newest whole lines of the log at `path`, at most `most` bytes.
fn newest_lines(path: &Path, most: usize) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    let from = length.saturating_sub(u64::try_from(most).unwrap_or(u64::MAX));
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(newest_of(&bytes, bytes.len(), from == 0))
}

/// A dump's text within the room left after `used` bytes, cut with a line that names how to ask
/// for the one sentry (`alone`) where it does not fit.
fn fit_dump(text: String, room: usize, used: usize, alone: &str) -> String {
    let most = room.saturating_sub(used).min(1 << 20);
    if text.len() > most {
        format!(
            "{}\n[cut at {most} bytes: ask for {alone} alone]\n",
            cut(&text, most.saturating_sub(128))
        )
    } else {
        text
    }
}

/// The dump of the agent's sentry where no container is named, then of every sentry the index
/// names, only those of `containers` where named. Blocks.
pub fn dumps(
    index: &Path,
    proc: &Path,
    own: Option<&dyn OwnSentry>,
    containers: Option<&[String]>,
) -> Vec<SentryDiagnostics> {
    let started = Instant::now();
    let mut room = DUMP_ROOM;
    let mut reports = Vec::new();
    if containers.is_none()
        && let Some(own) = own
        && let Some(log) = own.log()
    {
        let (health, metrics, mut errors) = ask_own(own, log.running, SENTRY_WAIT);
        let metrics = fit_metrics(metrics, room / 4, &mut errors);
        let text = newest_of(&log.bytes, DUMP_LOG, true);
        let dump = match own.dump_target() {
            Some((pid, socket)) => match dump_of(pid, &socket) {
                Ok(dump) => {
                    let used = text.len() + metrics.iter().map(metric_size).sum::<usize>() + 1024;
                    Some(fit_dump(dump, room, used, "the agent's sentry"))
                }
                Err(error) => {
                    errors.push(format!("the dump failed: {error}"));
                    None
                }
            },
            None => None,
        };
        room = room.saturating_sub(
            text.len()
                + dump.as_ref().map_or(0, String::len)
                + metrics.iter().map(metric_size).sum::<usize>(),
        );
        reports.push(SentryDiagnostics {
            launcher: SentryLauncher::Agent,
            container: None,
            log: text,
            log_dropped_bytes: 0,
            metrics,
            health: health.unwrap_or_else(no_health),
            dump,
            error: error_text(errors),
        });
    }
    let entries: Vec<IndexEntry> = read_index(index, proc)
        .into_iter()
        .filter(|entry| containers.is_none_or(|names| names.contains(&entry.container)))
        .take(SENTRIES_MOST - reports.len())
        .collect();
    for entry in &entries {
        let left = DRAIN_DEADLINE.saturating_sub(started.elapsed());
        let (health, metrics, mut errors) = if left.is_zero() {
            (
                None,
                Vec::new(),
                vec!["the dump's time ran out".to_string()],
            )
        } else {
            ask(&entry.socket, left.min(SENTRY_WAIT))
        };
        let metrics = fit_metrics(metrics, room / 4, &mut errors);
        let log = newest_lines(&entry.log, DUMP_LOG).unwrap_or_else(|error| {
            errors.push(format!("the log did not read: {error}"));
            String::new()
        });
        let dump = match dump_of(entry.pid, &entry.socket) {
            Ok(text) => {
                let used = log.len() + metrics.iter().map(metric_size).sum::<usize>() + 1024;
                Some(fit_dump(
                    text,
                    room,
                    used,
                    &format!("the sentry of container {}", entry.container),
                ))
            }
            Err(error) => {
                errors.push(format!("the dump failed: {error}"));
                None
            }
        };
        room = room.saturating_sub(
            log.len()
                + dump.as_ref().map_or(0, String::len)
                + metrics.iter().map(metric_size).sum::<usize>(),
        );
        reports.push(SentryDiagnostics {
            launcher: SentryLauncher::Oci,
            container: Some(cut(&entry.container, 1024)),
            log,
            log_dropped_bytes: 0,
            metrics,
            health: health.unwrap_or_else(no_health),
            dump,
            error: error_text(errors),
        });
    }
    reports
}

/// One sentry's dump, read from outside it through its waiter `pid` and its control socket.
fn dump_of(pid: i32, socket: &Path) -> Result<String, String> {
    let options = agentrun_sentry_control::dump::DumpOptions {
        pid,
        control: Some(socket.to_path_buf()),
        symbols: None,
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    agentrun_sentry_control::dump::run(&options, &mut out, &mut err)
        .map_err(|error| error.to_string())?;
    let mut text = String::from_utf8_lossy(&out).into_owned();
    if !err.is_empty() {
        text.push_str(&String::from_utf8_lossy(&err));
    }
    Ok(text)
}

#[cfg(test)]
#[path = "sentries.test.rs"]
mod tests;

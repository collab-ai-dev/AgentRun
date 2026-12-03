//! The guest's sentries as diagnostics read them from outside: the index the OCI runtime keeps of
//! the sentries it starts, each sentry's log past a cursor that answers confirm, its metrics and
//! its watchdog's check through its control socket, and its dump.
//!
//! - **The index.** `/run/agentrun-sentry-index/<waiter pid>` holds `pid=`, `container=`,
//!   `socket=` and `log=` lines; an entry is taken, by rising pid, only where its file name is its
//!   `pid=` and that process's first argument ends in `agentrun-sentry`, so an entry a crashed
//!   launcher left is passed over.
//! - **A drain** answers within 384 KiB and 10 s, at most 64 sentries while 8 KiB of room
//!   remains, each wait at most the smaller of the time left and 5 s. Metrics past half the room
//!   are dropped with an error; the log gets half of the text room, at most 64 KiB, the newest
//!   whole lines past the cursor.
//! - **Cursors**, one a sentry (`oci:<waiter pid>`): an answer's offer names where each log was
//!   read to, and the next request's confirmation of that offer moves the cursor there; a log
//!   shorter than its cursor is a new one and starts again; bytes passed over count as dropped;
//!   at most 8 offers stay open; the cursors of gone sentries are dropped.
//! - **Dumps** answer within 896 KiB: the newest 16 KiB of each log, the metrics and check, and
//!   each sentry's dump read through its waiter; a dump cut short says so and names how to ask
//!   for one sentry alone.

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::{
    SentryDiagnostics, SentryHealth, SentryLauncher, SentryMetric, SentryMetricKind, SentryStuck,
};
use agentrun_sentry_control::{
    ControlClient, HealthReport, MetricKind, MetricSample, Reply, Request,
};

/// The OCI runtime's index of its sentries.
pub const INDEX: &str = "/run/agentrun-sentry-index";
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

/// One sentry the index names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    /// The sentry's waiter.
    pub pid: i32,
    /// Its OCI container.
    pub container: String,
    /// Its control socket.
    pub socket: PathBuf,
    /// Its log file.
    pub log: PathBuf,
}

/// Parses one entry: its `pid=`, `container=`, `socket=` and `log=` lines.
pub fn parse_entry(text: &str) -> Option<IndexEntry> {
    let mut fields: BTreeMap<&str, &str> = BTreeMap::new();
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            fields.insert(key, value);
        }
    }
    Some(IndexEntry {
        pid: fields.get("pid")?.parse().ok()?,
        container: (*fields.get("container")?).to_string(),
        socket: PathBuf::from(fields.get("socket")?),
        log: PathBuf::from(fields.get("log")?),
    })
}

/// The sentries of the index at `index`, by rising pid: entries named by their `pid=` whose
/// process (read under `proc`) runs `agentrun-sentry`.
pub fn read_index(index: &Path, proc: &Path) -> Vec<IndexEntry> {
    let Ok(entries) = std::fs::read_dir(index) else {
        return Vec::new();
    };
    let mut found: Vec<IndexEntry> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.parse::<i32>().ok()?;
            let parsed = parse_entry(&std::fs::read_to_string(entry.path()).ok()?)?;
            (parsed.pid == name).then_some(parsed)
        })
        .filter(|entry| {
            std::fs::read(proc.join(entry.pid.to_string()).join("cmdline")).is_ok_and(|cmdline| {
                cmdline
                    .split(|byte| *byte == 0)
                    .next()
                    .is_some_and(|first| first.ends_with(b"agentrun-sentry"))
            })
        })
        .collect();
    found.sort_by_key(|entry| entry.pid);
    found
}

/// One sentry's log cursor.
#[derive(Debug, Default)]
struct Cursor {
    confirmed: u64,
    dropped: u64,
    offers: VecDeque<(u64, u64)>,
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
            if let Some(position) = cursor.offers.iter().position(|(held, _)| *held == offer) {
                cursor.confirmed = cursor.offers[position].1;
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
        let cursor = self.cursors.entry(key.to_string()).or_default();
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        if length < cursor.confirmed {
            // A log shorter than its cursor is a new one.
            *cursor = Cursor::default();
        }
        let start = cursor.confirmed;
        let room = u64::try_from(room).unwrap_or(u64::MAX);
        let from = start.max(length.saturating_sub(room));
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(length - from).read_to_end(&mut bytes)?;
        // Whole lines only: a cut first line is passed over, an unended last one waits.
        let mut begin = 0;
        if from > start && !bytes.is_empty() {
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
        let skipped = (from - start) + u64::try_from(begin).unwrap_or(0);
        cursor.dropped = cursor.dropped.saturating_add(skipped);
        let read_to = from + u64::try_from(end).unwrap_or(0);
        if cursor.offers.len() >= OFFERS_OPEN {
            cursor.offers.pop_front();
        }
        cursor.offers.push_back((offer, read_to.max(start)));
        Ok((
            String::from_utf8_lossy(&bytes[begin..end]).into_owned(),
            cursor.dropped,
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

/// What a sentry answers through its socket: its check and its metrics, or why not.
fn ask(socket: &Path, wait: Duration) -> (Option<SentryHealth>, Vec<SentryMetric>, Vec<String>) {
    let mut errors = Vec::new();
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
    let health = match client.call(&Request::Health, &[]) {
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
    let metrics = match client.call(&Request::Metrics, &[]) {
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

/// A drain of every sentry the index names, under `offer`. Blocks.
pub fn drain(
    index: &Path,
    proc: &Path,
    cursors: &mut Cursors,
    offer: u64,
) -> Vec<SentryDiagnostics> {
    let started = Instant::now();
    let entries = read_index(index, proc);
    cursors.keep_only(&entries.iter().map(key_of).collect::<Vec<_>>());
    let mut room = DRAIN_ROOM;
    let mut reports = Vec::new();
    for entry in entries.iter().take(SENTRIES_MOST) {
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

/// The newest whole lines of the log at `path`, at most `most` bytes.
fn newest_lines(path: &Path, most: usize) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    let from = length.saturating_sub(u64::try_from(most).unwrap_or(u64::MAX));
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let begin = if from > 0 {
        bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(bytes.len(), |at| at + 1)
    } else {
        0
    };
    Ok(String::from_utf8_lossy(&bytes[begin..]).into_owned())
}

/// The dump of every sentry the index names, only those of `containers` where named. Blocks.
pub fn dumps(index: &Path, proc: &Path, containers: Option<&[String]>) -> Vec<SentryDiagnostics> {
    let started = Instant::now();
    let mut room = DUMP_ROOM;
    let mut reports = Vec::new();
    let entries: Vec<IndexEntry> = read_index(index, proc)
        .into_iter()
        .filter(|entry| containers.is_none_or(|names| names.contains(&entry.container)))
        .take(SENTRIES_MOST)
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
        let dump = match dump_of(entry) {
            Ok(text) => {
                let used = log.len() + metrics.iter().map(metric_size).sum::<usize>() + 1024;
                let most = room.saturating_sub(used).min(1 << 20);
                if text.len() > most {
                    Some(format!(
                        "{}\n[cut at {most} bytes: ask for the sentry of container {} alone]\n",
                        cut(&text, most.saturating_sub(128)),
                        entry.container
                    ))
                } else {
                    Some(text)
                }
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

/// One sentry's dump, read from outside it through its waiter and its control socket.
fn dump_of(entry: &IndexEntry) -> Result<String, String> {
    let options = agentrun_sentry_control::dump::DumpOptions {
        pid: entry.pid,
        control: Some(entry.socket.clone()),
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

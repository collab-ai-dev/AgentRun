//! The replies the sentry sends, kinds 101 to 108. A reply carries its request's ID.

use crate::error::{Error, UnknownKindSnafu, UnknownMetricKindSnafu};
use crate::frame::{FRAME_BOUND, encode_frame};
use crate::wire::{Decoder, Encoder, LABEL_PREALLOC, LIST_PREALLOC, THREAD_PREALLOC};

/// One process of a `List` or `Holders` reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcessEntry {
    pub pid: i32,
    pub parent: i32,
    pub comm: String,
    /// 0 when the count could not be read.
    pub resident_pages: u64,
    pub oom_score_adj: i16,
}

/// The kind of a metric sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricKind {
    Counter = 0,
    Gauge = 1,
}

/// One sample of a `Metrics` reply. A histogram travels as its bucket, sum and count counters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricSample {
    pub name: String,
    pub kind: MetricKind,
    pub labels: Vec<(String, String)>,
    pub value: u64,
}

/// One tenant thread as the watchdog and `Threads` show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadInfo {
    pub pid: i32,
    pub tid: i32,
    pub host_tid: i32,
    pub comm: String,
    pub in_application: bool,
    pub waiting: bool,
    /// The call it serves, if any.
    pub call: Option<u64>,
    pub enters: u32,
}

impl ThreadInfo {
    fn encode(&self, e: &mut Encoder) {
        e.i32(self.pid);
        e.i32(self.tid);
        e.i32(self.host_tid);
        e.str(&self.comm);
        let flags = u8::from(self.in_application)
            | (u8::from(self.waiting) << 1)
            | (u8::from(self.call.is_some()) << 2);
        e.u8(flags);
        e.u64(self.call.unwrap_or(0));
        e.u32(self.enters);
    }

    fn decode(d: &mut Decoder<'_>) -> Result<ThreadInfo, Error> {
        let pid = d.i32()?;
        let tid = d.i32()?;
        let host_tid = d.i32()?;
        let comm = d.string()?;
        let flags = d.u8()?;
        let call = d.u64()?;
        let enters = d.u32()?;
        Ok(ThreadInfo {
            pid,
            tid,
            host_tid,
            comm,
            in_application: flags & 1 != 0,
            waiting: flags & 2 != 0,
            call: (flags & 4 != 0).then_some(call),
            enters,
        })
    }
}

/// One stop the watchdog's check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HealthItem {
    pub thread: Option<ThreadInfo>,
    /// The request kind's name, empty for none.
    pub request: String,
    pub stuck_ms: u64,
}

/// The `Health` reply: the watchdog's check now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HealthReport {
    pub bound_ms: u64,
    pub table_busy: bool,
    pub async_stuck_ms: u64,
    pub items: Vec<HealthItem>,
}

/// The `Threads` reply.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThreadsReport {
    pub table_busy: bool,
    pub threads: Vec<ThreadInfo>,
}

/// A reply of the control channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Hello { version: u32 },
    Spawned { pid: i32 },
    Done,
    Failed { errno: i32 },
    List(Vec<ProcessEntry>),
    Metrics(Vec<MetricSample>),
    Health(HealthReport),
    Threads(ThreadsReport),
}

impl Reply {
    pub const HELLO: u8 = 101;
    pub const SPAWNED: u8 = 102;
    pub const DONE: u8 = 103;
    pub const FAILED: u8 = 104;
    pub const LIST: u8 = 105;
    pub const METRICS: u8 = 106;
    pub const HEALTH: u8 = 107;
    pub const THREADS: u8 = 108;

    /// The kind on the wire.
    pub fn kind(&self) -> u8 {
        match self {
            Reply::Hello { .. } => Self::HELLO,
            Reply::Spawned { .. } => Self::SPAWNED,
            Reply::Done => Self::DONE,
            Reply::Failed { .. } => Self::FAILED,
            Reply::List(_) => Self::LIST,
            Reply::Metrics(_) => Self::METRICS,
            Reply::Health(_) => Self::HEALTH,
            Reply::Threads(_) => Self::THREADS,
        }
    }

    /// The payload.
    pub fn encode_payload(&self, e: &mut Encoder) {
        match self {
            Reply::Hello { version } => e.u32(*version),
            Reply::Spawned { pid } => e.i32(*pid),
            Reply::Done => {}
            Reply::Failed { errno } => e.i32(*errno),
            Reply::List(entries) => {
                e.count(entries.len());
                for p in entries {
                    e.i32(p.pid);
                    e.i32(p.parent);
                    e.str(&p.comm);
                    e.u64(p.resident_pages);
                    e.i16(p.oom_score_adj);
                }
            }
            Reply::Metrics(samples) => {
                e.count(samples.len());
                for s in samples {
                    e.str(&s.name);
                    e.u8(s.kind as u8);
                    e.count(s.labels.len());
                    for (k, v) in &s.labels {
                        e.str(k);
                        e.str(v);
                    }
                    e.u64(s.value);
                }
            }
            Reply::Health(h) => {
                e.u64(h.bound_ms);
                e.bool(h.table_busy);
                e.u64(h.async_stuck_ms);
                e.count(h.items.len());
                for item in &h.items {
                    e.bool(item.thread.is_some());
                    if let Some(t) = &item.thread {
                        t.encode(e);
                    }
                    e.str(&item.request);
                    e.u64(item.stuck_ms);
                }
            }
            Reply::Threads(t) => {
                e.bool(t.table_busy);
                e.count(t.threads.len());
                for info in &t.threads {
                    info.encode(e);
                }
            }
        }
    }

    /// The whole frame of this reply to request `id`. A reply above the frame bound is replaced
    /// by `Failed{EMSGSIZE}` with the same ID.
    pub fn encode(&self, id: u32) -> Vec<u8> {
        let frame = encode_frame(id, self.kind(), |e| self.encode_payload(e));
        if frame.len() - 4 > FRAME_BOUND as usize {
            return Reply::Failed {
                errno: crate::EMSGSIZE,
            }
            .encode(id);
        }
        frame
    }

    /// Decodes a reply of `kind`; any kind but a reply's is refused.
    pub fn decode(kind: u8, payload: &[u8]) -> Result<Reply, Error> {
        let d = &mut Decoder::new(payload);
        Ok(match kind {
            Self::HELLO => Reply::Hello { version: d.u32()? },
            Self::SPAWNED => Reply::Spawned { pid: d.i32()? },
            Self::DONE => Reply::Done,
            Self::FAILED => Reply::Failed { errno: d.i32()? },
            Self::LIST => Reply::List(d.list(LIST_PREALLOC, |d| {
                Ok(ProcessEntry {
                    pid: d.i32()?,
                    parent: d.i32()?,
                    comm: d.string()?,
                    resident_pages: d.u64()?,
                    oom_score_adj: d.i16()?,
                })
            })?),
            Self::METRICS => Reply::Metrics(d.list(LIST_PREALLOC, |d| {
                let name = d.string()?;
                let kind = match d.u8()? {
                    0 => MetricKind::Counter,
                    1 => MetricKind::Gauge,
                    kind => return UnknownMetricKindSnafu { kind }.fail(),
                };
                let labels = d.list(LABEL_PREALLOC, |d| Ok((d.string()?, d.string()?)))?;
                Ok(MetricSample {
                    name,
                    kind,
                    labels,
                    value: d.u64()?,
                })
            })?),
            Self::HEALTH => Reply::Health(HealthReport {
                bound_ms: d.u64()?,
                table_busy: d.bool()?,
                async_stuck_ms: d.u64()?,
                items: d.list(LIST_PREALLOC, |d| {
                    let thread = if d.bool()? {
                        Some(ThreadInfo::decode(d)?)
                    } else {
                        None
                    };
                    Ok(HealthItem {
                        thread,
                        request: d.string()?,
                        stuck_ms: d.u64()?,
                    })
                })?,
            }),
            Self::THREADS => Reply::Threads(ThreadsReport {
                table_busy: d.bool()?,
                threads: d.list(THREAD_PREALLOC, ThreadInfo::decode)?,
            }),
            kind => return UnknownKindSnafu { kind }.fail(),
        })
    }
}

#[cfg(test)]
#[path = "reply.test.rs"]
mod tests;

//! The requests a launcher sends, kinds 1 to 15.

use crate::error::{Error, UnknownKindSnafu};
use crate::frame::encode_frame;
use crate::wire::{Decoder, Encoder, LIST_PREALLOC};

/// A terminal's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TerminalSize {
    pub rows: u16,
    pub columns: u16,
}

/// The five capability sets of a spawned process.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapabilitySets {
    pub bounding: u64,
    pub effective: u64,
    pub permitted: u64,
    pub inheritable: u64,
    pub ambient: u64,
}

/// One resource limit of a spawned process.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rlimit {
    pub resource: u32,
    pub soft: u64,
    pub hard: u64,
}

/// A classic BPF program of 8-byte `sock_filter` entries, with its "log" flag.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeccompFilter {
    pub program: Vec<u8>,
    pub log: bool,
}

impl SeccompFilter {
    /// The bytes of one `sock_filter` entry.
    pub const ENTRY: usize = 8;

    /// Whether the program has whole entries and at least one; the sentry answers `EINVAL`
    /// otherwise.
    pub fn is_whole(&self) -> bool {
        !self.program.is_empty() && self.program.len().is_multiple_of(Self::ENTRY)
    }
}

/// `Spawn`: a process to start, its fields in wire order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spawn {
    pub argv: Vec<Vec<u8>>,
    pub envp: Vec<Vec<u8>>,
    pub cwd: String,
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
    /// The number each attached descriptor becomes, in arrival order. A terminal spawn takes
    /// exactly two descriptors instead (input, then output) and its targets are not read.
    pub targets: Vec<i32>,
    pub terminal: Option<TerminalSize>,
    pub new_session: bool,
    pub held: bool,
    pub init: bool,
    pub tied: bool,
    pub capabilities: Option<CapabilitySets>,
    pub no_new_privs: bool,
    /// Absent is `022`; the sentry masks it with `0o777`.
    pub umask: Option<u32>,
    pub rlimits: Vec<Rlimit>,
    /// The sentry clamps it to -1,000..1,000.
    pub oom_score_adj: Option<i16>,
    pub seccomp: Option<SeccompFilter>,
    pub read_only_paths: Vec<Vec<u8>>,
    pub masked_paths: Vec<Vec<u8>>,
    pub new_pid_ns: bool,
    pub pid_ns_of: Option<i32>,
}

impl Spawn {
    /// The descriptors the spawn takes from the connection: two for a terminal, else one for
    /// each target.
    pub fn descriptors(&self) -> usize {
        if self.terminal.is_some() {
            2
        } else {
            self.targets.len()
        }
    }

    /// The umask the process starts with.
    pub fn effective_umask(&self) -> u32 {
        self.umask.unwrap_or(0o022) & 0o777
    }

    /// The `oom_score_adj` the process starts with, clamped.
    pub fn effective_oom_score_adj(&self) -> Option<i16> {
        self.oom_score_adj.map(|v| v.clamp(-1000, 1000))
    }

    fn encode(&self, e: &mut Encoder) {
        e.byte_list(&self.argv);
        e.byte_list(&self.envp);
        e.str(&self.cwd);
        e.u32(self.uid);
        e.u32(self.gid);
        e.count(self.groups.len());
        for g in &self.groups {
            e.u32(*g);
        }
        e.count(self.targets.len());
        for t in &self.targets {
            e.i32(*t);
        }
        e.option(self.terminal.as_ref(), |e, t| {
            e.u16(t.rows);
            e.u16(t.columns);
        });
        e.bool(self.new_session);
        e.bool(self.held);
        e.bool(self.init);
        e.bool(self.tied);
        e.option(self.capabilities.as_ref(), |e, c| {
            e.u64(c.bounding);
            e.u64(c.effective);
            e.u64(c.permitted);
            e.u64(c.inheritable);
            e.u64(c.ambient);
        });
        e.bool(self.no_new_privs);
        e.option(self.umask.as_ref(), |e, u| e.u32(*u));
        e.count(self.rlimits.len());
        for r in &self.rlimits {
            e.u32(r.resource);
            e.u64(r.soft);
            e.u64(r.hard);
        }
        e.option(self.oom_score_adj.as_ref(), |e, v| e.i16(*v));
        e.option(self.seccomp.as_ref(), |e, f| {
            e.bytes(&f.program);
            e.bool(f.log);
        });
        e.byte_list(&self.read_only_paths);
        e.byte_list(&self.masked_paths);
        e.bool(self.new_pid_ns);
        e.option(self.pid_ns_of.as_ref(), |e, p| e.i32(*p));
    }

    fn decode(d: &mut Decoder<'_>) -> Result<Spawn, Error> {
        Ok(Spawn {
            argv: d.byte_list(LIST_PREALLOC)?,
            envp: d.byte_list(LIST_PREALLOC)?,
            cwd: d.string()?,
            uid: d.u32()?,
            gid: d.u32()?,
            groups: d.list(LIST_PREALLOC, |d| d.u32())?,
            targets: d.list(LIST_PREALLOC, |d| d.i32())?,
            terminal: d.option(|d| {
                Ok(TerminalSize {
                    rows: d.u16()?,
                    columns: d.u16()?,
                })
            })?,
            new_session: d.bool()?,
            held: d.bool()?,
            init: d.bool()?,
            tied: d.bool()?,
            capabilities: d.option(|d| {
                Ok(CapabilitySets {
                    bounding: d.u64()?,
                    effective: d.u64()?,
                    permitted: d.u64()?,
                    inheritable: d.u64()?,
                    ambient: d.u64()?,
                })
            })?,
            no_new_privs: d.bool()?,
            umask: d.option(|d| d.u32())?,
            rlimits: d.list(LIST_PREALLOC, |d| {
                Ok(Rlimit {
                    resource: d.u32()?,
                    soft: d.u64()?,
                    hard: d.u64()?,
                })
            })?,
            oom_score_adj: d.option(|d| d.i16())?,
            seccomp: d.option(|d| {
                Ok(SeccompFilter {
                    program: d.bytes()?,
                    log: d.bool()?,
                })
            })?,
            read_only_paths: d.byte_list(LIST_PREALLOC)?,
            masked_paths: d.byte_list(LIST_PREALLOC)?,
            new_pid_ns: d.bool()?,
            pid_ns_of: d.option(|d| d.i32())?,
        })
    }
}

/// A request of the control channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Hello {
        version: u32,
    },
    Spawn(Box<Spawn>),
    Signal {
        pid: i32,
        signal: u32,
        group: bool,
    },
    Resize {
        pid: i32,
        rows: u16,
        columns: u16,
    },
    List,
    Metrics,
    KillSession {
        session: i32,
    },
    AddBind {
        path: String,
        below: String,
    },
    RemoveBind {
        path: String,
    },
    Release {
        pid: i32,
    },
    Holders {
        path: String,
        limit: u32,
    },
    /// Bit 0 the call metrics, bit 1 the dispatch latency; answered by `Done`.
    MetricsSet {
        switches: u8,
    },
    Health,
    Threads,
    /// Answered by `Done`.
    MemoryGuard {
        early_kill: bool,
    },
}

impl Request {
    pub const HELLO: u8 = 1;
    pub const SPAWN: u8 = 2;
    pub const SIGNAL: u8 = 3;
    pub const RESIZE: u8 = 4;
    pub const LIST: u8 = 5;
    pub const METRICS: u8 = 6;
    pub const KILL_SESSION: u8 = 7;
    pub const ADD_BIND: u8 = 8;
    pub const REMOVE_BIND: u8 = 9;
    pub const RELEASE: u8 = 10;
    pub const HOLDERS: u8 = 11;
    pub const METRICS_SET: u8 = 12;
    pub const HEALTH: u8 = 13;
    pub const THREADS: u8 = 14;
    pub const MEMORY_GUARD: u8 = 15;

    /// The kind on the wire.
    pub fn kind(&self) -> u8 {
        match self {
            Request::Hello { .. } => Self::HELLO,
            Request::Spawn(_) => Self::SPAWN,
            Request::Signal { .. } => Self::SIGNAL,
            Request::Resize { .. } => Self::RESIZE,
            Request::List => Self::LIST,
            Request::Metrics => Self::METRICS,
            Request::KillSession { .. } => Self::KILL_SESSION,
            Request::AddBind { .. } => Self::ADD_BIND,
            Request::RemoveBind { .. } => Self::REMOVE_BIND,
            Request::Release { .. } => Self::RELEASE,
            Request::Holders { .. } => Self::HOLDERS,
            Request::MetricsSet { .. } => Self::METRICS_SET,
            Request::Health => Self::HEALTH,
            Request::Threads => Self::THREADS,
            Request::MemoryGuard { .. } => Self::MEMORY_GUARD,
        }
    }

    /// The name a `Health` reply gives a request in progress.
    pub fn name(&self) -> &'static str {
        Self::name_of(self.kind()).unwrap_or("")
    }

    /// The name of a request kind, or `None` for a kind the version does not have.
    pub fn name_of(kind: u8) -> Option<&'static str> {
        Some(match kind {
            Self::HELLO => "hello",
            Self::SPAWN => "spawn",
            Self::SIGNAL => "signal",
            Self::RESIZE => "resize",
            Self::LIST => "list",
            Self::METRICS => "metrics",
            Self::KILL_SESSION => "kill-session",
            Self::ADD_BIND => "add-bind",
            Self::REMOVE_BIND => "remove-bind",
            Self::RELEASE => "release",
            Self::HOLDERS => "holders",
            Self::METRICS_SET => "metrics-set",
            Self::HEALTH => "health",
            Self::THREADS => "threads",
            Self::MEMORY_GUARD => "memory-guard",
            _ => return None,
        })
    }

    /// The descriptors that ride with this request.
    pub fn descriptors(&self) -> usize {
        match self {
            Request::Spawn(s) => s.descriptors(),
            _ => 0,
        }
    }

    /// The payload.
    pub fn encode_payload(&self, e: &mut Encoder) {
        match self {
            Request::Hello { version } => e.u32(*version),
            Request::Spawn(s) => s.encode(e),
            Request::Signal { pid, signal, group } => {
                e.i32(*pid);
                e.u32(*signal);
                e.bool(*group);
            }
            Request::Resize { pid, rows, columns } => {
                e.i32(*pid);
                e.u16(*rows);
                e.u16(*columns);
            }
            Request::List | Request::Metrics | Request::Health | Request::Threads => {}
            Request::KillSession { session } => e.i32(*session),
            Request::AddBind { path, below } => {
                e.str(path);
                e.str(below);
            }
            Request::RemoveBind { path } => e.str(path),
            Request::Release { pid } => e.i32(*pid),
            Request::Holders { path, limit } => {
                e.str(path);
                e.u32(*limit);
            }
            Request::MetricsSet { switches } => e.u8(*switches),
            Request::MemoryGuard { early_kill } => e.bool(*early_kill),
        }
    }

    /// The whole frame of this request with ID `id`.
    pub fn encode(&self, id: u32) -> Vec<u8> {
        encode_frame(id, self.kind(), |e| self.encode_payload(e))
    }

    /// Decodes a request of `kind` from its payload; an unknown kind is refused.
    pub fn decode(kind: u8, payload: &[u8]) -> Result<Request, Error> {
        let d = &mut Decoder::new(payload);
        Ok(match kind {
            Self::HELLO => Request::Hello { version: d.u32()? },
            Self::SPAWN => Request::Spawn(Box::new(Spawn::decode(d)?)),
            Self::SIGNAL => Request::Signal {
                pid: d.i32()?,
                signal: d.u32()?,
                group: d.bool()?,
            },
            Self::RESIZE => Request::Resize {
                pid: d.i32()?,
                rows: d.u16()?,
                columns: d.u16()?,
            },
            Self::LIST => Request::List,
            Self::METRICS => Request::Metrics,
            Self::KILL_SESSION => Request::KillSession { session: d.i32()? },
            Self::ADD_BIND => Request::AddBind {
                path: d.string()?,
                below: d.string()?,
            },
            Self::REMOVE_BIND => Request::RemoveBind { path: d.string()? },
            Self::RELEASE => Request::Release { pid: d.i32()? },
            Self::HOLDERS => Request::Holders {
                path: d.string()?,
                limit: d.u32()?,
            },
            Self::METRICS_SET => Request::MetricsSet { switches: d.u8()? },
            Self::HEALTH => Request::Health,
            Self::THREADS => Request::Threads,
            Self::MEMORY_GUARD => Request::MemoryGuard {
                early_kill: d.bool()?,
            },
            kind => return UnknownKindSnafu { kind }.fail(),
        })
    }
}

/// Whether `name` is a plain name `AddBind` takes below its bind point: 1 to 64 bytes of
/// `[A-Za-z0-9._-]`, not `.` or `..`.
pub fn is_plain_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

#[cfg(test)]
#[path = "request.test.rs"]
mod tests;

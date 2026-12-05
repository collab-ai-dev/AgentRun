//! The log: a record has a time, a level, an event name and typed fields. With `--log-fd` a
//! record is one JSON line built in a 1,024-byte buffer on the stack; without it only error
//! records are written, as `agentrun-sentry: <event>: k=v ...` text on standard error. The
//! writer takes no lock and allocates nothing, so a signal handler writes through it; each limit
//! kind (refused, control, watchdog) has a bucket of 20 records refilled one a second, under a lock
//! of its own.

use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_sentry_kernel::log::{Level, Limit, LogSink, Value};
use parking_lot::Mutex;

/// A line's bound.
pub const LINE: usize = 1024;
/// A bucket's records.
pub const BURST: u32 = 20;
/// Fields a record with a `suppressed` count keeps before it.
pub const KEPT_FIELDS: usize = 7;

/// Where lines go: a descriptor the log writes whole lines to.
pub trait Out: Send + Sync + std::fmt::Debug {
    /// One write: the bytes written, or the errno.
    fn write(&self, buf: &[u8]) -> Result<usize, i32>;
}

/// The wall clock: seconds since the epoch and microseconds.
pub type Clock = fn() -> (i64, u32);

/// The real-time clock, through the standard library (a `clock_gettime` the filter allows).
pub fn wall_clock() -> (i64, u32) {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => (d.as_secs() as i64, d.subsec_micros()),
        Err(_) => (0, 0),
    }
}

#[derive(Debug)]
struct BucketState {
    tokens: u32,
    last: i64,
    held: u64,
}

#[derive(Debug)]
struct Bucket {
    state: Mutex<BucketState>,
}

impl Bucket {
    fn new() -> Bucket {
        Bucket {
            state: Mutex::new(BucketState {
                tokens: BURST,
                last: i64::MIN,
                held: 0,
            }),
        }
    }

    /// Whether a record passes at `now` seconds; a pass answers the count it takes.
    fn take(&self, now: i64) -> Option<u64> {
        let mut s = self.state.lock();
        if s.last == i64::MIN {
            s.last = now;
        }
        let secs = now.saturating_sub(s.last);
        if secs > 0 {
            s.tokens = (s.tokens as i64 + secs).min(i64::from(BURST)) as u32;
            s.last = now;
        }
        if s.tokens == 0 {
            s.held += 1;
            return None;
        }
        s.tokens -= 1;
        Some(std::mem::take(&mut s.held))
    }

    fn held(&self) -> u64 {
        self.state.lock().held
    }
}

/// The sentry's log.
#[derive(Debug)]
pub struct Log {
    json: Option<Box<dyn Out>>,
    text: Box<dyn Out>,
    clock: Clock,
    buckets: [Bucket; 3],
    lost: AtomicU64,
}

impl Log {
    /// A log whose JSON lines go to `json` (the `--log-fd`), or, without one, whose error records
    /// go to `text` (standard error).
    pub fn new(json: Option<Box<dyn Out>>, text: Box<dyn Out>, clock: Clock) -> Log {
        Log {
            json,
            text,
            clock,
            buckets: [Bucket::new(), Bucket::new(), Bucket::new()],
            lost: AtomicU64::new(0),
        }
    }

    /// Lines whose write failed.
    pub fn lost(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }

    /// The records of a kind that its rate held back since the last one that passed.
    pub fn suppressed(&self, limit: Limit) -> u64 {
        bucket_index(limit).map_or(0, |i| self.buckets[i].held())
    }

    /// Tests only: holds the lock of every limit kind until the answer is dropped.
    #[cfg(test)]
    pub(crate) fn hold_limits(&self) -> impl Sized + '_ {
        self.buckets.each_ref().map(|b| b.state.lock())
    }

    /// Writes one record.
    pub fn write(&self, level: Level, limit: Limit, event: &str, fields: &[(&str, Value<'_>)]) {
        let (secs, micros) = (self.clock)();
        let mut suppressed = 0;
        if let Some(i) = bucket_index(limit) {
            match self.buckets[i].take(secs) {
                Some(n) => suppressed = n,
                None => return,
            }
        }
        let mut buf = [0u8; LINE];
        let len = match &self.json {
            Some(_) => json_line(&mut buf, (secs, micros), level, event, fields, suppressed),
            None if level == Level::Error => text_line(&mut buf, event, fields),
            None => return,
        };
        let out: &dyn Out = match &self.json {
            Some(o) => &**o,
            None => &*self.text,
        };
        if !write_all(out, &buf[..len]) {
            self.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl LogSink for Log {
    fn record(&self, level: Level, limit: Limit, event: &str, fields: &[(&str, Value<'_>)]) {
        self.write(level, limit, event, fields);
    }
}

fn bucket_index(limit: Limit) -> Option<usize> {
    match limit {
        Limit::None => None,
        Limit::Refused => Some(0),
        Limit::Control => Some(1),
        Limit::Watchdog => Some(2),
    }
}

/// Writes a whole line: a short write goes on, `EINTR` retries, any other failure or a write of
/// 0 bytes drops the rest.
fn write_all(out: &dyn Out, mut buf: &[u8]) -> bool {
    while !buf.is_empty() {
        match out.write(buf) {
            Ok(0) => return false,
            Ok(n) => buf = &buf[n.min(buf.len())..],
            Err(4) => {}
            Err(_) => return false,
        }
    }
    true
}

/// A fixed buffer that refuses what does not fit, keeping `reserve` bytes for the line's end.
struct Cursor<'a> {
    buf: &'a mut [u8],
    at: usize,
    reserve: usize,
}

impl Cursor<'_> {
    fn room(&self) -> usize {
        self.buf.len().saturating_sub(self.at + self.reserve)
    }

    fn put(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() > self.room() {
            return false;
        }
        self.buf[self.at..self.at + bytes.len()].copy_from_slice(bytes);
        self.at += bytes.len();
        true
    }

    /// Puts a number in decimal.
    fn num(&mut self, v: i128) -> bool {
        let mut digits = [0u8; 40];
        let mut n = v.unsigned_abs();
        let mut i = digits.len();
        loop {
            i -= 1;
            digits[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        if v < 0 {
            i -= 1;
            digits[i] = b'-';
        }
        self.put(&digits[i..])
    }

    /// Puts a JSON string, cut where the room ends (the closing quote always fits).
    fn string(&mut self, s: &str) -> bool {
        if !self.put(b"\"") {
            return false;
        }
        self.reserve += 1;
        for c in s.chars() {
            let mut tmp = [0u8; 6];
            let enc: &[u8] = match c {
                '"' => b"\\\"",
                '\\' => b"\\\\",
                '\n' => b"\\n",
                '\r' => b"\\r",
                '\t' => b"\\t",
                c if (c as u32) < 0x20 => {
                    let hex = b"0123456789abcdef";
                    tmp = *b"\\u0000";
                    tmp[4] = hex[(c as usize >> 4) & 0xf];
                    tmp[5] = hex[c as usize & 0xf];
                    &tmp
                }
                c => c.encode_utf8(&mut tmp[..4]).as_bytes(),
            };
            if !self.put(enc) {
                break;
            }
        }
        self.reserve -= 1;
        self.put(b"\"")
    }
}

/// The days since the epoch as a civil date.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYY-MM-DDTHH:MM:SS.uuuuuuZ`.
pub fn timestamp(secs: i64, micros: u32) -> [u8; 27] {
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let sod = secs.rem_euclid(86_400);
    let mut out = *b"0000-00-00T00:00:00.000000Z";
    let mut put = |at: usize, v: u64, width: usize| {
        let mut v = v;
        for i in (0..width).rev() {
            out[at + i] = b'0' + (v % 10) as u8;
            v /= 10;
        }
    };
    put(0, y.clamp(0, 9999) as u64, 4);
    put(5, u64::from(m), 2);
    put(8, u64::from(d), 2);
    put(11, (sod / 3600) as u64, 2);
    put(14, (sod / 60 % 60) as u64, 2);
    put(17, (sod % 60) as u64, 2);
    put(20, u64::from(micros.min(999_999)), 6);
    out
}

fn level_name(level: Level) -> &'static str {
    match level {
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Error => "error",
    }
}

/// One JSON line into `buf`; answers its length. With a `suppressed` count, the record keeps its
/// first 7 fields and carries the count after them.
pub fn json_line(
    buf: &mut [u8; LINE],
    (secs, micros): (i64, u32),
    level: Level,
    event: &str,
    fields: &[(&str, Value<'_>)],
    suppressed: u64,
) -> usize {
    let mut c = Cursor {
        buf: &mut buf[..],
        at: 0,
        reserve: 2,
    };
    c.put(b"{\"time\":\"");
    c.put(&timestamp(secs, micros));
    c.put(b"\",\"level\":\"");
    c.put(level_name(level).as_bytes());
    c.put(b"\",\"event\":");
    c.string(event);
    let kept = if suppressed > 0 {
        &fields[..fields.len().min(KEPT_FIELDS)]
    } else {
        fields
    };
    let mut all = kept.iter().map(|&(k, v)| (k, v)).collect::<FieldIter<'_>>();
    if suppressed > 0 {
        all.extra = Some(("suppressed", Value::Uint(suppressed)));
    }
    for (key, value) in all {
        let mark = c.at;
        let ok = c.put(b",")
            && c.string(key)
            && c.put(b":")
            && match value {
                Value::Int(v) => c.num(i128::from(v)),
                Value::Uint(v) => c.num(i128::from(v)),
                Value::Str(s) => c.string(s),
            };
        if !ok {
            c.at = mark;
            break;
        }
    }
    c.reserve = 0;
    c.put(b"}\n");
    c.at
}

/// The fields of a record, then the `suppressed` count; no allocation.
struct FieldIter<'a> {
    fields: [(&'a str, Value<'a>); KEPT_FIELDS * 4],
    len: usize,
    next: usize,
    extra: Option<(&'a str, Value<'a>)>,
}

impl<'a> FromIterator<(&'a str, Value<'a>)> for FieldIter<'a> {
    fn from_iter<I: IntoIterator<Item = (&'a str, Value<'a>)>>(iter: I) -> Self {
        let mut f = FieldIter {
            fields: [("", Value::Uint(0)); KEPT_FIELDS * 4],
            len: 0,
            next: 0,
            extra: None,
        };
        for item in iter {
            if f.len < f.fields.len() {
                f.fields[f.len] = item;
                f.len += 1;
            }
        }
        f
    }
}

impl<'a> Iterator for FieldIter<'a> {
    type Item = (&'a str, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        if self.next < self.len {
            self.next += 1;
            return Some(self.fields[self.next - 1]);
        }
        self.extra.take()
    }
}

/// One text line: `agentrun-sentry: <event>: k=v ...`, a `message` field by its value alone.
pub fn text_line(buf: &mut [u8; LINE], event: &str, fields: &[(&str, Value<'_>)]) -> usize {
    let mut c = Cursor {
        buf: &mut buf[..],
        at: 0,
        reserve: 1,
    };
    let put_text = |c: &mut Cursor<'_>, s: &str| {
        for ch in s.chars() {
            let mut tmp = [0u8; 4];
            if !c.put(ch.encode_utf8(&mut tmp).as_bytes()) {
                return false;
            }
        }
        true
    };
    let _ = c.put(b"agentrun-sentry: ") && put_text(&mut c, event) && c.put(b":");
    for &(k, v) in fields {
        let ok = c.put(b" ")
            && (k == "message" || (put_text(&mut c, k) && c.put(b"=")))
            && match v {
                Value::Int(n) => c.num(i128::from(n)),
                Value::Uint(n) => c.num(i128::from(n)),
                Value::Str(s) => put_text(&mut c, s),
            };
        if !ok {
            break;
        }
    }
    c.reserve = 0;
    c.put(b"\n");
    c.at
}

#[cfg(test)]
#[path = "log.test.rs"]
mod tests;

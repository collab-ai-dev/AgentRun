//! How the agent's sentry ended, as its processes' ends tell the node: the kind from the status of
//! the sentry's parent, which waits for the sentry and takes its status as its own, and the place
//! of a panic from the log.

use std::time::Duration;

use agentrun_guest_wire::operations::{SentryEnd, SentryEndKind};
use serde::Deserialize;

use super::ring::LogRing;

/// How long a sentry whose connection ended has to end by itself before the agent ends it: one
/// that lives on closed the connection alone.
pub const OWN_END: Duration = Duration::from_millis(500);
/// How long the log's last lines may take once no process holds its pipe.
const LAST_LINES: Duration = Duration::from_secs(1);
/// The status of an end by signal N is this plus N.
pub const SIGNALLED: i32 = 128;
/// The status that the sentry's panic hook ends it with.
const PANICKED: i32 = 134;
/// The bytes of a place.
const PLACE_MOST: usize = 256;

/// The signals of a fault: `SIGILL`, `SIGBUS`, `SIGFPE` and `SIGSEGV`.
const FAULTS: [i32; 4] = [4, 7, 8, 11];
const SIGKILL: i32 = 9;
/// What the kernel ends a thread with that made a call its filter refuses.
const SIGSYS: i32 = 31;

/// How the sentry ended whose parent ended with `status` by itself, none where the agent ended it,
/// and which logged to `log`. Waits for the log's end after a panic.
pub fn end_of(status: Option<i32>, log: &LogRing) -> SentryEnd {
    let kind = kind_of(status);
    let panicked_at = (kind == SentryEndKind::Panic)
        .then(|| panicked_at(&log.last_lines(LAST_LINES)))
        .flatten();
    SentryEnd { kind, panicked_at }
}

fn kind_of(status: Option<i32>) -> SentryEndKind {
    let Some(status) = status else {
        return SentryEndKind::Stopped;
    };
    match status - SIGNALLED {
        _ if status == PANICKED => SentryEndKind::Panic,
        SIGSYS => SentryEndKind::RefusedCall,
        SIGKILL => SentryEndKind::Killed,
        signal if FAULTS.contains(&signal) => SentryEndKind::Fault,
        _ => SentryEndKind::Exit,
    }
}

/// A line of the log, as far as it tells of a panic.
#[derive(Deserialize)]
struct Line {
    event: String,
    file: Option<String>,
    line: Option<u32>,
}

/// The place of the log's first panic, which ended the sentry. Its message is left out: it is the
/// log's alone.
fn panicked_at(log: &[u8]) -> Option<String> {
    let mut lines = log
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Line>(line).ok());
    let panic = lines.find(|line| line.event == "panic")?;
    let place = format!("{}:{}", panic.file?, panic.line?);
    // The end of a long path tells more than its start.
    let mut from = place.len().saturating_sub(PLACE_MOST);
    while !place.is_char_boundary(from) {
        from += 1;
    }
    Some(place.get(from..)?.to_owned())
}

#[cfg(test)]
#[path = "ended.test.rs"]
mod tests;

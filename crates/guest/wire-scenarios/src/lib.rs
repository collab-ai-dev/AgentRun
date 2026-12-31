#![forbid(unsafe_code)]
//! The wire scenarios: one list of frame exchanges that every guest agent answers alike.
//!
//! Two servers implement the guest wire: the agent core below the Linux and macOS agents, and
//! the Windows agent's own. Each agent's tests exercise what its system does, so a rule of the
//! wire that one server keeps and the other does not shows in neither. Each agent runs this
//! list over real processes and files of its test's host: idempotency and its bounded
//! retention, output replayed by offset, input taken once by offset, transfers under credit and
//! their atomic commit. Only the commands and the paths differ between the systems.

mod error;
mod guest;
mod system;

use agentrun_guest_wire::operations::{AttachResponse, FileKind, OutputStreamName};
use agentrun_guest_wire::{AgentErrorCode, AgentResponse};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::error::{BrokenSnafu, ConnectSnafu, ScenarioSnafu};
use crate::guest::{Ended, Guest, Moved, fresh_key, hold};

pub use crate::error::{Error, Fault};
pub use crate::guest::Stream;
pub use crate::system::{Commands, System};

/// What the agent under test keeps of what ended, by count. A caller reads these from the
/// agent's own bounds, so that a scenario passes each of them by a few and by no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retention {
    /// Exited executions.
    pub executions: usize,
    /// Ended uploads.
    pub uploads: usize,
}

/// Larger than an agent's upload window and than the download window asked for, so that both
/// directions wait for credit; no multiple of a frame.
const TRANSFER_BYTES: usize = (5 << 20) + 7;

/// Opens one more connection to the guest under test.
pub type Connect<'a> = dyn FnMut() -> std::io::Result<Box<dyn Stream>> + 'a;

struct Run<'a> {
    connect: &'a mut Connect<'a>,
    system: &'a System,
    retention: Retention,
}

impl Run<'_> {
    fn guest(&mut self) -> Result<Guest, Fault> {
        Guest::greet((self.connect)().context(ConnectSnafu)?)
    }
}

type Scenario = fn(&mut Run<'_>, &mut Guest) -> Result<(), Fault>;

/// The list, each scenario by its name.
const SCENARIOS: [(&str, Scenario); 7] = [
    ("output_and_exit", output_and_exit),
    ("retried_start", retried_start),
    ("reused_key", reused_key),
    ("attach_from_offset", attach_from_offset),
    ("input_once", input_once),
    ("transfers", transfers),
    ("bounded_retention", bounded_retention),
];

/// Runs every scenario against the guest that `connect` opens connections to, in order, up to
/// the first that fails.
pub fn run<'a>(
    connect: &'a mut Connect<'a>,
    system: &'a System,
    retention: Retention,
) -> Result<(), Error> {
    let mut run = Run {
        connect,
        system,
        retention,
    };
    for (scenario, play) in SCENARIOS {
        run.guest()
            .and_then(|mut guest| play(&mut run, &mut guest))
            .context(ScenarioSnafu { scenario })?;
    }
    Ok(())
}

fn ended(status: i64, out: &str, err: &str) -> Ended {
    Ended {
        status,
        out: out.as_bytes().to_vec(),
        err: err.as_bytes().to_vec(),
    }
}

/// A command's output and errors arrive by offset from 0, then its exit status.
fn output_and_exit(run: &mut Run<'_>, guest: &mut Guest) -> Result<(), Fault> {
    let execution = guest.start(&run.system.output("out-marker", "err-marker", 7))?;
    let saw = guest.finish(execution)?;
    hold(
        saw == ended(7, "out-marker", "err-marker"),
        "a command's output and exit status arrive whole",
        &saw,
    )
}

/// A start retried under its key on another connection finds the first attempt: the same
/// answer, and its output from the first byte.
fn retried_start(run: &mut Run<'_>, guest: &mut Guest) -> Result<(), Fault> {
    let key = fresh_key();
    let argv = run.system.output("retried", "", 0);
    let first = guest.execute(&key, &argv)?;
    hold(first.started, "a new key starts its command", &first)?;
    let mut other = run.guest()?;
    let again = other.execute(&key, &argv)?;
    hold(
        again == first,
        "a retried start is answered as the first",
        &again,
    )?;
    let saw = other.finish(first.execution_id)?;
    hold(
        saw == ended(0, "retried", ""),
        "a retried start replays the output from the first byte",
        &saw,
    )
}

/// A key reused for another request is refused, and runs nothing.
fn reused_key(run: &mut Run<'_>, guest: &mut Guest) -> Result<(), Fault> {
    let key = fresh_key();
    let first = guest.execute(&key, &run.system.succeed())?;
    guest.finish(first.execution_id)?;
    let refused = guest.refusal(
        &key,
        "a key names one request",
        json!({"operation": "execute", "payload": {"argv": run.system.output("other", "", 0)}}),
    )?;
    hold(
        refused.code == AgentErrorCode::Conflict,
        "a key reused for another request is a conflict",
        &refused,
    )
}

fn attach(execution: u64, output: Option<Value>) -> Value {
    let mut payload = json!({"kind": "execution", "id": execution});
    if let Some(output) = output {
        payload["output"] = output;
    }
    json!({"operation": "attach", "payload": payload})
}

fn attached(guest: &mut Guest, request: Value) -> Result<AttachResponse, Fault> {
    match guest.request(&fresh_key(), "an attach", request)? {
        AgentResponse::Attached(attached) => Ok(attached),
        other => BrokenSnafu {
            rule: "an attach is answered with the replay's offsets",
            saw: format!("{other:?}"),
        }
        .fail(),
    }
}

/// An attach replays each stream from the offset it names, an unnamed one from its first kept
/// byte, and then the exit of a process that has ended.
fn attach_from_offset(run: &mut Run<'_>, guest: &mut Guest) -> Result<(), Fault> {
    let execution = guest.start(&run.system.output("0123456789", "", 3))?;
    guest.finish(execution)?;
    let answer = attached(
        guest,
        attach(execution, Some(json!([{"stream": "stdout", "offset": 4}]))),
    )?;
    let replays = |stream: OutputStreamName| {
        answer
            .output
            .iter()
            .find(|replay| replay.stream == stream)
            .map(|replay| (replay.from, replay.to))
    };
    hold(
        replays(OutputStreamName::Stdout) == Some((4, 10))
            && replays(OutputStreamName::Stderr) == Some((0, 0))
            && answer.exit_code == Some(3),
        "an attach names what it replays of each stream, and the exit",
        &answer,
    )?;
    let saw = guest.finish_from(execution, [4, 0])?;
    hold(
        saw == ended(3, "456789", ""),
        "an attach replays from the offset asked for",
        &saw,
    )?;
    let unknown = guest.refusal(
        &fresh_key(),
        "an attach finds only what the agent keeps",
        attach(1 << 53, None),
    )?;
    hold(
        unknown.code == AgentErrorCode::NotFound,
        "an attach to an unknown execution finds nothing",
        &unknown,
    )
}

/// Input is taken once by offset: a resent overlap reaches the process once.
fn input_once(run: &mut Run<'_>, guest: &mut Guest) -> Result<(), Fault> {
    let execution = guest.start(&run.system.copy_input())?;
    guest.input(execution, 0, b"abc", false)?;
    guest.input(execution, 0, b"abcdef", true)?;
    let saw = guest.finish(execution)?;
    hold(
        saw == ended(0, "abcdef", ""),
        "input sent again reaches the process once",
        &saw,
    )
}

/// An upload under credit commits whole with its digest, is a regular file of its size, and
/// comes back under credit with the same bytes.
fn transfers(run: &mut Run<'_>, guest: &mut Guest) -> Result<(), Fault> {
    let path = run.system.path(&fresh_key());
    let data: Vec<u8> = (0..TRANSFER_BYTES).map(|at| (at % 251) as u8).collect();
    let whole = Moved {
        bytes: data.len() as u64,
        sha256: Some(hex::encode(Sha256::digest(&data))),
    };
    let moved = guest.upload(&path, &data)?;
    hold(
        moved == whole,
        "an upload answers with its size and digest",
        &moved,
    )?;
    let stat = guest.request(
        &fresh_key(),
        "a stat",
        json!({"operation": "stat_file", "payload": {"path": path}}),
    )?;
    hold(
        matches!(&stat, AgentResponse::FileStat(stat)
            if stat.kind == FileKind::Regular && stat.size == whole.bytes),
        "an uploaded file is a regular one of its size",
        &stat,
    )?;
    let (received, moved) = guest.download(&path)?;
    hold(
        received == data && moved == whole,
        "a download brings the uploaded bytes back",
        &(received.len(), moved),
    )?;
    remove(run, guest, &path)
}

fn remove(run: &Run<'_>, guest: &mut Guest, path: &str) -> Result<(), Fault> {
    let execution = guest.start(&run.system.remove(path))?;
    guest.finish(execution).map(drop)
}

/// Exits and uploads are kept by count and not for the agent's life: starts and uploads past
/// every bound run, and the oldest exits are forgotten. A key outlives its execution's record,
/// so a late retry never runs the command again.
fn bounded_retention(run: &mut Run<'_>, guest: &mut Guest) -> Result<(), Fault> {
    let argv = run.system.succeed();
    let key = fresh_key();
    let first = guest.execute(&key, &argv)?;
    guest.finish(first.execution_id)?;
    // An agent may forget as an execution starts or as it ends: two past the bound serve both.
    let mut last = first.execution_id;
    for _ in 0..run.retention.executions + 1 {
        last = guest.start(&argv)?;
        guest.finish(last)?;
    }
    let forgotten = guest.refusal(
        &fresh_key(),
        "the oldest exits are forgotten",
        attach(first.execution_id, None),
    )?;
    hold(
        forgotten.code == AgentErrorCode::NotFound,
        "a forgotten execution is not found",
        &forgotten,
    )?;
    let kept = attached(guest, attach(last, None))?;
    hold(kept.exit_code == Some(0), "the last exits are kept", &kept)?;
    guest.finish(last)?;
    let again = guest.execute(&key, &argv)?;
    hold(
        again == first,
        "a start retried past its execution's record runs nothing again",
        &again,
    )?;
    let path = run.system.path(&fresh_key());
    for turn in 0..run.retention.uploads + 1 {
        let text = turn.to_string();
        let moved = guest.upload(&path, text.as_bytes())?;
        hold(
            moved.bytes == text.len() as u64,
            "an upload past the records kept still commits",
            &moved,
        )?;
    }
    remove(run, guest, &path)
}

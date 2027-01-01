//! A program that the network process runs in a guest: the desktop helper of macOS, or a command
//! in Android.
//!
//! - Each has a connection of its own to the agent and is started by the wire's exec, so no
//!   session of a tenant is in its way. The end of its input is a frame: the agent takes a
//!   half-closed connection for a host that has gone.
//! - **How far a start came decides what the caller may do again.** [`Failed`] keeps apart a
//!   program that never started, one that the guest does not have, and one that may have done its
//!   work.
//! - A program belongs to the sandbox and outlives a connection that breaks. One that runs past
//!   its time is ended, and each of them ends by itself where nobody asks it anything.

use std::convert::Infallible;
use std::time::Duration;

use agentrun_agent_link::{GuestSession, ProcessEvent, SessionConfig, SessionError};
use agentrun_guest_wire::operations::{ExecRequest, OutputStream};
use agentrun_guest_wire::{AgentErrorCode, Hello, IdempotencyKey};
use agentrun_identity::Uuid;
use bytes::Bytes;
use tokio::time::{Instant, timeout_at};

use crate::guest::GuestStream;

/// What is kept of a program's words on standard error: it says its reason first.
const REASON_BYTES: usize = 1 << 10;
/// How much of a program's output is on its way at once: a picture has megabytes.
const OUTPUT_WINDOW: u64 = 1 << 20;

/// A program and what it may do.
#[derive(Clone, Debug)]
pub(crate) struct Program {
    /// Its command line. No word of a tenant's is in it.
    pub argv: Vec<String>,
    /// All of its standard input.
    pub input: Bytes,
    /// The most that it may write to standard output.
    pub most: usize,
    /// Whether its command line alone says what to do: a start that is not answered may then have
    /// done it. A program that reads its orders does nothing without them.
    pub is_told_by_arguments: bool,
}

/// How a program ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ended {
    /// Its exit status; -1 for one that never ran.
    pub status: i64,
    /// Its standard output.
    pub output: Vec<u8>,
    /// The beginning of its standard error, as one line.
    pub reason: String,
}

/// Why nobody knows how a program ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// Nothing was started, and a later try may be better.
    NotNow(String),
    /// Nothing was started, and nothing ever will be: the guest has no such program.
    Missing(String),
    /// It ran, or may have run, and its end is not known.
    Unknown(String),
}

/// Runs `program` over `stream`, a connection to the guest's agent, to its end or `deadline`.
pub(crate) async fn run<S: GuestStream>(
    stream: S,
    program: Program,
    deadline: Instant,
) -> Result<Ended, Failed> {
    let config = SessionConfig {
        output_window: OUTPUT_WINDOW,
        ..SessionConfig::default()
    };
    let session = GuestSession::handshake(stream, &Hello::fresh(), config, left(deadline))
        .await
        .map_err(|error| Failed::NotNow(error.to_string()))?;
    // Each run is one of its own: nothing here asks for the same start twice.
    let key =
        IdempotencyKey::try_from(format!("net-{}", Uuid::now_v7())).map_err(Failed::NotNow)?;
    let exec = ExecRequest {
        argv: program.argv,
        cwd: None,
        env: None,
        run_as: None,
        confinement: None,
        name: None,
        supervision: None,
        whole_tree: None,
        oom_score_adj: None,
        output_window: None,
    };
    let mut events = match session.execute(key, exec, deadline).await {
        Ok((_, Some(events))) => events,
        Ok((_, None)) => return Err(Failed::NotNow("another start has its key".to_owned())),
        Err(error) => return Err(not_started(&error, program.is_told_by_arguments)),
    };
    let input = events.take_input();
    // It goes out beside the output's way in: a program may write before it read all of it. One
    // that does not arrive ends with the session, or with the program, which the events say.
    let feed = async {
        if let Some(mut input) = input {
            let _ = input.send(program.input, true).await;
        }
        std::future::pending::<Infallible>().await
    };
    let read = async {
        let mut output = Vec::new();
        let mut reason = Vec::new();
        while let Some(event) = events.next().await {
            match event {
                ProcessEvent::Output {
                    stream: OutputStream::Stderr,
                    data,
                    ..
                } => {
                    let room = REASON_BYTES.saturating_sub(reason.len()).min(data.len());
                    reason.extend_from_slice(&data[..room]);
                }
                ProcessEvent::Output { data, .. } => {
                    if output.len() + data.len() > program.most {
                        let why = format!("it wrote more than {} bytes", program.most);
                        return Err(Failed::Unknown(why));
                    }
                    output.extend_from_slice(&data);
                }
                ProcessEvent::Exit(result) => {
                    return match result.setup_error {
                        Some(error) => Err(Failed::Missing(one_line(error.as_bytes()))),
                        None => Ok(Ended {
                            status: result.exit_code,
                            output,
                            reason: one_line(&reason),
                        }),
                    };
                }
                ProcessEvent::SessionExit(_) | ProcessEvent::InputRefused { .. } => {}
            }
        }
        let why = "the connection to its agent broke".to_owned();
        Err(Failed::Unknown(why))
    };
    let work = async {
        tokio::select! {
            ended = read => ended,
            never = feed => match never {},
        }
    };
    let ended = timeout_at(deadline, work)
        .await
        .unwrap_or_else(|_| Err(Failed::Unknown("it did not end in time".to_owned())));
    if matches!(ended, Err(Failed::Unknown(_))) {
        // It would go on with nobody to read it. The order is out once its end is here.
        let ending = async {
            events.kill(None);
            while events.next().await.is_some() {}
        };
        let _ = tokio::time::timeout(KILL_TIMEOUT, ending).await;
    }
    ended
}

/// How long a program may take to be ended.
const KILL_TIMEOUT: Duration = Duration::from_secs(1);

fn left(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

/// What an exec that was not accepted says of its program.
fn not_started(error: &SessionError, is_told_by_arguments: bool) -> Failed {
    let why = error.to_string();
    match error {
        SessionError::Refused { refusal, .. } => match refusal.code {
            AgentErrorCode::Indeterminate => Failed::Unknown(why),
            _ if refusal.retryable => Failed::NotNow(why),
            _ => Failed::Missing(why),
        },
        SessionError::WireTooOld { .. } => Failed::Missing(why),
        _ if is_told_by_arguments => Failed::Unknown(why),
        _ => Failed::NotNow(why),
    }
}

/// A guest's words as one line, without the control characters that a terminal would obey.
pub(crate) fn one_line(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let words = text
        .split_whitespace()
        .map(|word| word.replace(char::is_control, ""));
    words.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "program.test.rs"]
mod tests;

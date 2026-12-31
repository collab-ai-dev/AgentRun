//! A clone's desktop: the service revokes the access a clone inherited by running the one-shot
//! desktop helper with a fork request, which disables the account, disconnects the copied
//! transport and deletes the copied certificate and key. The helper runs as an execution does, in
//! a job object that ends with it. The service links no desktop library: it only writes the
//! helper's request and reads its answer.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use agentrun_desktop_protocol::{DesktopRequest, Helper, HelperAnswer, HelperExit, HelperRequest};
use agentrun_guest_wire::{AgentError, AgentErrorCode};

use crate::platform::Spawned;
use crate::refusal::{internal, retryable};

/// The folder of a desktop's ownership record, which the helper keeps.
pub const DESKTOP_FOLDER: &str = r"C:\Program Files\AgentRun\desktop";

/// The ownership record a desktop's helper publishes: present once a desktop was opened.
pub const OWNERSHIP_RECORD: &str = r"C:\Program Files\AgentRun\desktop\ownership.json";

/// How long the service waits for the helper, which itself waits up to 30 s for each of two
/// services of Windows and more for the sessions it ends.
pub const HELPER_DEADLINE: Duration = Duration::from_secs(90);

/// How long a helper that was killed has to be gone.
const KILLED_DEADLINE: Duration = Duration::from_secs(5);

/// The most of the helper's error text that a refusal carries.
const MAX_ERROR_TEXT_BYTES: usize = 4096;

/// The stack of a thread that waits for the helper or one of its pipes.
const THREAD_STACK: usize = 64 << 10;

/// Whether the guest holds a desktop's ownership record.
pub fn has_desktop(record: &Path) -> bool {
    record.exists()
}

/// Whether `argv` runs the desktop's helper, by the name of its file: a path of Windows says the
/// same in either case and with either separator.
pub fn is_helper(argv: &[String]) -> bool {
    let name = |path: &str| {
        let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
        name.to_ascii_lowercase()
    };
    (argv.first()).is_some_and(|program| name(program) == name(Helper::Windows.path()))
}

/// Reads a pipe to its end on a thread and keeps its first `limit` bytes.
fn collect(mut pipe: Box<dyn Read + Send>, limit: usize) -> std::io::Result<JoinHandle<Vec<u8>>> {
    std::thread::Builder::new()
        .name("agentrun-desktop-pipe".to_string())
        .stack_size(THREAD_STACK)
        .spawn(move || {
            let mut kept = Vec::new();
            let _ = (&mut pipe).take(limit as u64).read_to_end(&mut kept);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            kept
        })
}

/// Has `helper`, a helper that just started, revoke the access that the clone `sandbox_id`
/// inherited. It is ended with everything it started where it takes longer than `deadline`: it
/// must not change the account while the node asks again.
pub fn revoke(helper: Spawned, sandbox_id: &str, deadline: Duration) -> Result<(), AgentError> {
    let control = Arc::clone(&helper.control);
    let answered = ask(helper, sandbox_id, deadline);
    if answered.is_err() {
        let _ = control.kill();
    }
    answered
}

fn ask(helper: Spawned, sandbox_id: &str, deadline: Duration) -> Result<(), AgentError> {
    let request = HelperRequest::Windows(DesktopRequest::Fork {
        sandbox_id: sandbox_id.to_string(),
    });
    let input = request
        .encode()
        .map_err(|error| internal(format!("cannot encode the fork request: {error}")))?;
    let Spawned {
        mut stdin,
        stdout,
        stderr,
        control,
        ..
    } = helper;
    let thread = |error: std::io::Error| internal(format!("cannot wait for the helper: {error}"));
    // One byte past the longest answer, so that a longer one is refused and not cut.
    let answer = collect(
        stdout,
        agentrun_desktop_protocol::bounds::MAX_HELPER_ANSWER_BYTES + 1,
    )
    .map_err(thread)?;
    let errors = collect(stderr, MAX_ERROR_TEXT_BYTES).map_err(thread)?;
    let (ended, end) = std::sync::mpsc::channel();
    {
        let control = Arc::clone(&control);
        std::thread::Builder::new()
            .name("agentrun-desktop-wait".to_string())
            .stack_size(THREAD_STACK)
            .spawn(move || {
                let _ = ended.send(control.wait());
            })
            .map_err(thread)?;
    }
    // A helper that ended before it read its request says why by its status.
    let _ = stdin.write_all(&input);
    drop(stdin);
    let status = match end.recv_timeout(deadline) {
        Ok(status) => Some(status.map_err(thread)?),
        Err(_) => {
            let _ = control.kill();
            let _ = end.recv_timeout(KILLED_DEADLINE);
            None
        }
    };
    // What it left behind would hold its pipes open.
    control.end_descendants();
    let text = String::from_utf8_lossy(&errors.join().unwrap_or_default())
        .trim()
        .to_string();
    let why = |what: String| match text.is_empty() {
        true => what,
        false => format!("{what}: {text}"),
    };
    let Some(status) = status else {
        return Err(retryable(
            AgentErrorCode::Internal,
            why("the desktop helper did not answer within its deadline".to_string()),
        ));
    };
    let exit = HelperExit::from_code(status.cast_signed());
    if exit != HelperExit::Answered {
        return Err(AgentError {
            code: AgentErrorCode::Internal,
            message: why(format!(
                "the desktop helper refused the fork with status {}",
                exit.code()
            )),
            retryable: exit.is_retryable(),
        });
    }
    match request.decode_answer(&answer.join().unwrap_or_default()) {
        Ok(HelperAnswer::Descriptor(_)) => Ok(()),
        Ok(HelperAnswer::Accessibility(_)) => Err(internal("the helper answered another kind")),
        Err(error) => Err(internal(format!("the helper's answer is refused: {error}"))),
    }
}

#[cfg(test)]
#[path = "desktop.test.rs"]
mod tests;

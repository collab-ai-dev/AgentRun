//! A clone's desktop: the service revokes the access a clone inherited by running the one-shot
//! desktop helper with a fork request, which disables the account, disconnects the copied
//! transport and deletes the copied certificate and key. The service links no desktop library:
//! it only writes the helper's request and reads its answer.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use agentrun_desktop_protocol::{DesktopRequest, Helper, HelperAnswer, HelperExit, HelperRequest};
use agentrun_guest_wire::AgentError;

use crate::refusal::{internal, retryable};

/// The folder of a desktop's ownership record, which the helper keeps.
pub const DESKTOP_FOLDER: &str = r"C:\Program Files\AgentRun\desktop";

/// The ownership record a desktop's helper publishes: present once a desktop was opened.
pub const OWNERSHIP_RECORD: &str = r"C:\Program Files\AgentRun\desktop\ownership.json";

/// How long the service waits for the helper.
pub const HELPER_DEADLINE: Duration = Duration::from_secs(60);

/// Whether the guest holds a desktop's ownership record.
pub fn has_desktop(record: &Path) -> bool {
    record.exists()
}

/// Runs the helper at `helper` with a fork request for `sandbox_id`, within `deadline`.
pub fn revoke(helper: &Path, sandbox_id: &str, deadline: Duration) -> Result<(), AgentError> {
    let request = HelperRequest::Windows(DesktopRequest::Fork {
        sandbox_id: sandbox_id.to_string(),
    });
    debug_assert_eq!(request.helper(), Helper::Windows);
    let input = request
        .encode()
        .map_err(|error| internal(format!("cannot encode the fork request: {error}")))?;
    let mut child = Command::new(helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| internal(format!("cannot start the desktop helper: {error}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&input);
    }
    let output = child.stdout.take();
    let reader = std::thread::Builder::new()
        .name("agentrun-desktop-answer".to_string())
        .spawn(move || {
            let mut answer = Vec::new();
            if let Some(mut output) = output {
                let limit = agentrun_desktop_protocol::bounds::MAX_HELPER_ANSWER_BYTES as u64;
                let _ = (&mut output).take(limit + 1).read_to_end(&mut answer);
            }
            answer
        });
    let reader = match reader {
        Ok(reader) => reader,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(internal(format!(
                "cannot read the helper's answer: {error}"
            )));
        }
    };
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(retryable(
                    agentrun_guest_wire::AgentErrorCode::Internal,
                    "the desktop helper did not answer within its deadline",
                ));
            }
            Err(error) => return Err(internal(format!("cannot wait for the helper: {error}"))),
        }
    };
    let answer = reader.join().unwrap_or_default();
    let exit = HelperExit::from_code(status.code().unwrap_or(-1));
    if exit != HelperExit::Answered {
        return Err(AgentError {
            code: agentrun_guest_wire::AgentErrorCode::Internal,
            message: format!(
                "the desktop helper refused the fork with status {}",
                exit.code()
            ),
            retryable: exit.is_retryable(),
        });
    }
    match request.decode_answer(&answer) {
        Ok(HelperAnswer::Descriptor(_)) => Ok(()),
        Ok(HelperAnswer::Accessibility(_)) => Err(internal("the helper answered another kind")),
        Err(error) => Err(internal(format!("the helper's answer is refused: {error}"))),
    }
}

#[cfg(test)]
#[path = "desktop.test.rs"]
mod tests;

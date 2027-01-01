//! The one-shot helper: one bounded request read from standard input within a deadline, one
//! answer written to standard output, an exit status, and nothing kept between requests but the
//! ownership record.

use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::Duration;

use agentrun_desktop_protocol::bounds::MAX_HELPER_REQUEST_BYTES;
use agentrun_desktop_protocol::{Helper, HelperAnswer, HelperExit, HelperRequest};
use snafu::ResultExt;

use crate::error::{Error, RequestDeadlineSnafu, RequestSnafu, refused, system};
use crate::setup;
use crate::store::{LOCK_WAIT, RecordStore};
use crate::system::DesktopSystem;

/// How long the helper waits for its request.
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(10);

/// Reads the one request from `input` within `deadline`: at most one byte past the bound, so a
/// larger request is refused by its decode.
pub fn read_request(
    input: impl Read + Send + 'static,
    deadline: Duration,
) -> Result<Vec<u8>, Error> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("agentrun-desktop-request".to_string())
        .spawn(move || {
            let mut bytes = Vec::new();
            let limit = MAX_HELPER_REQUEST_BYTES as u64 + 1;
            let read = input.take(limit).read_to_end(&mut bytes).map(|_| bytes);
            let _ = sender.send(read);
        })
        .map_err(system("start the request reader"))?;
    match receiver.recv_timeout(deadline) {
        Ok(read) => read.map_err(system("read the request")),
        Err(_) => RequestDeadlineSnafu {
            seconds: deadline.as_secs(),
        }
        .fail(),
    }
}

/// Serves one request's bytes: the answer's bytes.
pub fn serve(
    bytes: &[u8],
    store: &RecordStore,
    system: &dyn DesktopSystem,
) -> Result<Vec<u8>, Error> {
    let request = HelperRequest::decode(Helper::Windows, bytes).context(RequestSnafu)?;
    let HelperRequest::Windows(desktop) = &request else {
        return Err(refused("the Windows helper takes only a desktop request"));
    };
    let lock = store.lock(LOCK_WAIT)?;
    let descriptor = setup::handle(desktop, &lock, system)?;
    let answer = HelperAnswer::Descriptor(descriptor)
        .encode()
        .context(RequestSnafu)?;
    // The answer is checked as a client checks it.
    request.decode_answer(&answer).context(RequestSnafu)?;
    Ok(answer)
}

/// Runs the helper over `input` and `output`: its exit, and the refusal behind it.
pub fn run(
    input: impl Read + Send + 'static,
    output: &mut dyn Write,
    store: &RecordStore,
    system: &dyn DesktopSystem,
    deadline: Duration,
) -> (HelperExit, Option<Error>) {
    let answered = read_request(input, deadline)
        .and_then(|bytes| serve(&bytes, store, system))
        .and_then(|answer| {
            output
                .write_all(&answer)
                .and_then(|()| output.flush())
                .map_err(system_write)
        });
    match answered {
        Ok(()) => (HelperExit::Answered, None),
        Err(error) => (HelperExit::Refused, Some(error)),
    }
}

fn system_write(error: std::io::Error) -> Error {
    system("write the answer")(error)
}

#[cfg(test)]
#[path = "helper.test.rs"]
mod tests;

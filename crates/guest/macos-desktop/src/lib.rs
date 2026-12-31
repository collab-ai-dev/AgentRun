//! `agentrun-desktop-macos`, the one-shot accessibility helper of a macOS guest. The agent starts
//! it through an authenticated exec; it reads one bounded request from standard input within a
//! deadline, answers once on standard output, keeps nothing between requests, and exits with a
//! status that says whether to retry.
//!
//! - [`request`]: the request read with its deadline and decoded against its bounds.
//! - [`serve`]: the seven operations over an [`Accessibility`] API and a [`Keyboard`]: a tree read
//!   depth first under a depth and an element count (a child that is one of its own ancestors is
//!   left out), the element at a point and its path, `AXPress`, `AXValue`, focus, and keys. A
//!   request's element is resolved again from its path and refused where its role changed.
//! - [`keys`]: typed text as Unicode key events, then each chord, one key per interval.
//! - [`answer`]: the answer encoded within its bound; a tree read too large for it is cut and
//!   says so.
//! - The macOS implementations bind the system's frameworks; without the session's
//!   Accessibility grant (or PostEvent, for keys) the helper refuses before it reads or posts
//!   anything. An application that does not answer its accessibility messages exits 75.

#![deny(unsafe_code)]

pub mod answer;
pub mod error;
pub mod keys;
#[cfg(target_os = "macos")]
mod macos;
pub mod request;
pub mod serve;

use std::io::Write;

pub use agentrun_desktop_protocol::HelperExit;
pub use error::Error;
pub use serve::{Accessibility, Attributes, Keyboard, serve};

/// Runs the helper over the process's standard streams: the exit status to end with.
pub fn run() -> HelperExit {
    let mut stdout = std::io::stdout().lock();
    match helper(std::io::stdin(), &mut stdout) {
        Ok(()) => HelperExit::Answered,
        Err(error) => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "agentrun-desktop-macos: {error}");
            error.exit()
        }
    }
}

fn helper<R, W>(stdin: R, stdout: &mut W) -> Result<(), Error>
where
    R: std::io::Read + Send + 'static,
    W: Write,
{
    use snafu::ResultExt;

    let bytes = request::read_request(stdin, request::REQUEST_DEADLINE)?;
    let request = request::decode(&bytes)?;
    let answer = system_serve(&request)?;
    let bytes = answer::encode(answer)?;
    stdout.write_all(&bytes).context(error::StdoutSnafu)?;
    stdout.flush().context(error::StdoutSnafu)
}

#[cfg(target_os = "macos")]
fn system_serve(
    request: &agentrun_desktop_protocol::AccessibilityRequest,
) -> Result<agentrun_desktop_protocol::AccessibilityAnswer, Error> {
    let accessibility = macos::MacAccessibility::new()?;
    let keyboard = macos::MacKeyboard::new();
    serve(request, &accessibility, &keyboard)
}

#[cfg(not(target_os = "macos"))]
fn system_serve(
    _request: &agentrun_desktop_protocol::AccessibilityRequest,
) -> Result<agentrun_desktop_protocol::AccessibilityAnswer, Error> {
    error::UnsupportedSnafu {
        action: "read an accessibility tree",
    }
    .fail()
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;

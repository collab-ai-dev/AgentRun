//! One-shot helpers: one bounded request on standard input, one answer on standard output, and an
//! exit status that says whether to retry.

use snafu::ensure;

use crate::accessibility::{AccessibilityAnswer, AccessibilityRequest};
use crate::bounds::{
    MACOS_HELPER_PATH, MAX_HELPER_ANSWER_BYTES, MAX_HELPER_REQUEST_BYTES, WINDOWS_HELPER_PATH,
};
use crate::codec;
use crate::error::{AnswerMismatchSnafu, Result};
use crate::windows::{CertificateDescriptor, DesktopRequest, DesktopState};

/// A desktop helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Helper {
    /// `agentrun-desktop-windows`: the account, the RDP listener and its certificate.
    Windows,
    /// `agentrun-desktop-macos`: the accessibility tree and key events.
    MacOs,
}

impl Helper {
    /// Where the helper is installed in its guest.
    pub const fn path(self) -> &'static str {
        match self {
            Helper::Windows => WINDOWS_HELPER_PATH,
            Helper::MacOs => MACOS_HELPER_PATH,
        }
    }

    /// The helper's name.
    pub const fn name(self) -> &'static str {
        match self {
            Helper::Windows => "agentrun-desktop-windows",
            Helper::MacOs => "agentrun-desktop-macos",
        }
    }
}

/// How a helper exited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HelperExit {
    /// 0: the answer is on standard output.
    Answered,
    /// 75 (`EX_TEMPFAIL`): an application did not answer its accessibility messages; the SDK
    /// returns the retryable `accessibility_busy`.
    Busy,
    /// 1: any other refusal.
    Refused,
    /// A status the contract does not name: the helper failed.
    Other(i32),
}

impl HelperExit {
    /// The status of a busy application.
    pub const BUSY: i32 = 75;
    /// The status of any other refusal.
    pub const REFUSED: i32 = 1;

    /// The exit of status `code`.
    pub const fn from_code(code: i32) -> Self {
        match code {
            0 => HelperExit::Answered,
            Self::BUSY => HelperExit::Busy,
            Self::REFUSED => HelperExit::Refused,
            other => HelperExit::Other(other),
        }
    }

    /// The exit's status.
    pub const fn code(self) -> i32 {
        match self {
            HelperExit::Answered => 0,
            HelperExit::Busy => Self::BUSY,
            HelperExit::Refused => Self::REFUSED,
            HelperExit::Other(code) => code,
        }
    }

    /// Whether the same request may succeed later.
    pub const fn is_retryable(self) -> bool {
        matches!(self, HelperExit::Busy)
    }
}

/// A request to a desktop helper. Each helper reads only its own kind.
#[derive(Clone, Debug, PartialEq)]
pub enum HelperRequest {
    /// To the Windows helper.
    Windows(DesktopRequest),
    /// To the macOS helper.
    MacOs(AccessibilityRequest),
}

/// A helper's answer.
#[derive(Clone, Debug, PartialEq)]
pub enum HelperAnswer {
    /// The Windows helper's descriptor.
    Descriptor(CertificateDescriptor),
    /// The macOS helper's answer.
    Accessibility(AccessibilityAnswer),
}

const REQUEST: &str = "a helper request";
const ANSWER: &str = "a helper answer";

impl HelperRequest {
    /// The helper that serves the request.
    pub const fn helper(&self) -> Helper {
        match self {
            HelperRequest::Windows(_) => Helper::Windows,
            HelperRequest::MacOs(_) => Helper::MacOs,
        }
    }

    /// Decodes the request `helper` read from standard input: at most 8,192 bytes, its fields
    /// within their bounds.
    pub fn decode(helper: Helper, bytes: &[u8]) -> Result<Self> {
        match helper {
            Helper::Windows => {
                codec::decode(REQUEST, bytes, MAX_HELPER_REQUEST_BYTES).map(HelperRequest::Windows)
            }
            Helper::MacOs => {
                codec::decode(REQUEST, bytes, MAX_HELPER_REQUEST_BYTES).map(HelperRequest::MacOs)
            }
        }
    }

    /// Checks the request's bounds and encodes it for the helper's standard input.
    pub fn encode(&self) -> Result<Vec<u8>> {
        match self {
            HelperRequest::Windows(request) => {
                codec::encode(REQUEST, request, MAX_HELPER_REQUEST_BYTES)
            }
            HelperRequest::MacOs(request) => {
                codec::encode(REQUEST, request, MAX_HELPER_REQUEST_BYTES)
            }
        }
    }

    /// Decodes the helper's answer to this request (at most 8 MiB) and checks that it fits:
    /// the descriptor of the grant the request names, `ready` with a certificate after an open,
    /// `closed` after a close; the accessibility answer the operation is answered with.
    pub fn decode_answer(&self, bytes: &[u8]) -> Result<HelperAnswer> {
        match self {
            HelperRequest::Windows(request) => {
                let descriptor: CertificateDescriptor =
                    codec::decode(ANSWER, bytes, MAX_HELPER_ANSWER_BYTES)?;
                check_descriptor(request, &descriptor)?;
                Ok(HelperAnswer::Descriptor(descriptor))
            }
            HelperRequest::MacOs(request) => {
                let answer: AccessibilityAnswer =
                    codec::decode(ANSWER, bytes, MAX_HELPER_ANSWER_BYTES)?;
                request.check_answer(&answer)?;
                Ok(HelperAnswer::Accessibility(answer))
            }
        }
    }
}

impl HelperAnswer {
    /// Checks the answer's bounds and encodes it for the helper's standard output.
    pub fn encode(&self) -> Result<Vec<u8>> {
        match self {
            HelperAnswer::Descriptor(descriptor) => {
                codec::encode(ANSWER, descriptor, MAX_HELPER_ANSWER_BYTES)
            }
            HelperAnswer::Accessibility(answer) => {
                codec::encode(ANSWER, answer, MAX_HELPER_ANSWER_BYTES)
            }
        }
    }
}

fn check_descriptor(request: &DesktopRequest, descriptor: &CertificateDescriptor) -> Result<()> {
    if let Some(grant_id) = request.grant_id() {
        ensure!(
            *grant_id == descriptor.grant_id,
            AnswerMismatchSnafu {
                reason: format!(
                    "the descriptor of grant {} answers a request for grant {grant_id}",
                    descriptor.grant_id
                ),
            }
        );
    }
    match request {
        DesktopRequest::Open { .. } => ensure!(
            descriptor.state == DesktopState::Ready && descriptor.certificate_sha256.is_some(),
            AnswerMismatchSnafu {
                reason: "an open is answered without a ready desktop and its certificate"
                    .to_string(),
            }
        ),
        DesktopRequest::Close { .. } => ensure!(
            descriptor.state == DesktopState::Closed,
            AnswerMismatchSnafu {
                reason: "a close is answered with a desktop that is not closed".to_string(),
            }
        ),
        DesktopRequest::Inspect { .. } | DesktopRequest::Fork { .. } => {}
    }
    Ok(())
}

#[cfg(test)]
#[path = "helper.test.rs"]
mod tests;

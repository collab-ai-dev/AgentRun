//! The desktop helper of a macOS guest, run by the node for one request.
//!
//! - The node knows where the helper is, how it is started and what its exit says, so a client
//!   knows none of them, and one that may use a desktop and run no command can ask it too.
//! - Everything about a request is checked before its sandbox is woken.
//! - The request goes in on standard input. A start that was not answered has then done nothing,
//!   for a helper without its request does nothing.

use std::sync::Arc;
use std::time::Duration;

use agentrun_desktop_protocol::bounds::{MACOS_HELPER_PATH, MAX_HELPER_ANSWER_BYTES};
use agentrun_desktop_protocol::{AccessibilityRequest, HelperExit, HelperRequest};
use agentrun_error::DataPlaneCode;
use http::Method;
use tokio::time::Instant;

use super::pointer::{Stopped, Wheel};
use crate::guest::{AGENT_PORT, GuestDial, GuestStream};
use crate::program::{self, Failed, Program};
use crate::refusal::{Refusal, RefusalReason};
use crate::route::Route;
use crate::service::Ingress;

/// The bound of one accessibility request, its wait for the one before it included. A tree read
/// gives up after 30 seconds of its own.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// The bound of one turn of the wheel: a page scrolled later than that is another page.
const WHEEL_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a request to the helper has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Unanswered {
    /// Nothing was done, and the same request may be answered later.
    NotNow(String),
    /// The guest has no helper.
    Missing(String),
    /// The helper refused it: the element is gone, or another one now.
    Refused(String),
    /// It may have been done.
    Unknown(String),
}

impl Unanswered {
    /// The refusal of `request`, whose end is known only where it reads.
    pub(crate) fn refusal(self, request: &AccessibilityRequest) -> Refusal {
        match self {
            Unanswered::NotNow(why) => Refusal::unavailable(RefusalReason::Guest, why),
            Unanswered::Missing(why) => super::unsupported(why),
            Unanswered::Refused(why) => {
                Refusal::code(DataPlaneCode::GuestRefused, RefusalReason::Guest, why)
            }
            Unanswered::Unknown(why) => {
                let method = if request.is_read() {
                    Method::GET
                } else {
                    Method::POST
                };
                Refusal::outcome_unknown(&method, why)
            }
        }
    }
}

/// Asks the helper of the guest behind `stream`, a connection to its agent, `request`: the bytes
/// of its answer, which are one to this request.
pub(crate) async fn ask<S: GuestStream>(
    stream: S,
    request: &AccessibilityRequest,
    deadline: Instant,
) -> Result<Vec<u8>, Unanswered> {
    let wrapped = HelperRequest::MacOs(request.clone());
    let input = wrapped
        .encode()
        .map_err(|error| Unanswered::Refused(error.to_string()))?;
    let program = Program {
        argv: vec![MACOS_HELPER_PATH.to_owned()],
        input: input.into(),
        most: MAX_HELPER_ANSWER_BYTES,
        is_told_by_arguments: false,
    };
    let ended = program::run(stream, program, deadline)
        .await
        .map_err(|failed| match failed {
            Failed::NotNow(why) => Unanswered::NotNow(format!("the desktop helper: {why}")),
            Failed::Missing(why) => {
                Unanswered::Missing(format!("the guest's tools hold no desktop helper: {why}"))
            }
            Failed::Unknown(why) => Unanswered::Unknown(format!("the desktop helper: {why}")),
        })?;
    let exit = HelperExit::from_code(i32::try_from(ended.status).unwrap_or(i32::MAX));
    match exit {
        HelperExit::Answered => match wrapped.decode_answer(&ended.output) {
            Ok(_) => Ok(ended.output),
            Err(error) => Err(Unanswered::Unknown(format!(
                "the desktop helper answered something else: {error}"
            ))),
        },
        // The application may have taken the action and answered nothing.
        HelperExit::Busy if request.is_read() => Err(Unanswered::NotNow(ended.reason)),
        HelperExit::Busy => Err(Unanswered::Unknown(ended.reason)),
        HelperExit::Refused => Err(Unanswered::Refused(ended.reason)),
        HelperExit::Other(code) => Err(Unanswered::Unknown(format!(
            "the desktop helper ended with status {code}: {}",
            ended.reason
        ))),
    }
}

/// The wheel of the guest that `route` reaches: its helper posts the turn.
pub(crate) struct GuestWheel<D> {
    pub(crate) ingress: Arc<Ingress<D>>,
    pub(crate) route: Arc<Route>,
}

impl<D: GuestDial> Wheel for GuestWheel<D> {
    async fn turn(&self, up: i32, right: i32) -> Result<(), Stopped> {
        let deadline = Instant::now() + WHEEL_TIMEOUT;
        let stream = self
            .ingress
            .dial_port(&self.route, AGENT_PORT)
            .await
            .map_err(|refusal| Stopped::NotNow(refusal.message().to_owned()))?;
        match ask(
            stream,
            &AccessibilityRequest::Scroll { up, right },
            deadline,
        )
        .await
        {
            Ok(_) => Ok(()),
            Err(Unanswered::NotNow(why)) => Err(Stopped::NotNow(why)),
            // A guest that may post no events turns no wheel until its image is another.
            Err(Unanswered::Missing(why) | Unanswered::Refused(why)) => Err(Stopped::Never(why)),
            Err(Unanswered::Unknown(_)) => Err(Stopped::Midway),
        }
    }
}

#[cfg(test)]
#[path = "helper.test.rs"]
mod tests;

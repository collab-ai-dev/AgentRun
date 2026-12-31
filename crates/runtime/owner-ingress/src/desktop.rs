//! Desktop routes: a desktop guest's screen and pointer, served from the VM's display and
//! pointer devices, as the route names them, with no guest service and no session.
//!
//! [`screen`] answers a picture of the display, and [`pointer`] does a list of actions. Both
//! count as use of the sandbox: a guest that is only looked at and clicked on has no session,
//! and would else be paused under its user.

use std::path::PathBuf;

use agentrun_desktop_protocol::bounds::MAX_HELPER_REQUEST_BYTES;
use agentrun_error::DataPlaneCode;
use bytes::Bytes;
use http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, HeaderValue, IF_NONE_MATCH};
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Limited};
use hyper::body::Body as HttpBody;

use crate::body::{Body, BodyError, empty, full};
use crate::clock::unix_secs;
use crate::metrics::{METRICS, PointerOutcome, ScreenOutcome};
use crate::refusal::{Refusal, RefusalReason};
use crate::request::{Parsed, Target};
use crate::table::Slot;

pub mod pointer;
pub mod screen;

use pointer::Stopped;
use screen::{Look, ScreenError, Screens};

/// Where a desktop guest's devices are, as its route names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopPaths {
    /// The framebuffer file the VMM maps into the guest.
    pub framebuffer: PathBuf,
    /// The tablet's datagram socket: absolute moves, buttons, touch.
    pub tablet: PathBuf,
    /// The mouse's datagram socket: relative moves, buttons, the wheel.
    pub mouse: PathBuf,
}

/// Serves a screen or pointer request of a running sandbox.
pub(crate) async fn serve<B>(
    request: Request<B>,
    parsed: &Parsed,
    slot: &Slot,
    screens: &Screens,
) -> Result<Response<Body>, Refusal>
where
    B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
    B::Error: Into<BodyError>,
{
    let route = &slot.route;
    let paths = match (&route.desktop, route.vsock.is_some()) {
        (Some(desktop), true) => desktop.clone(),
        (None, true) => return Err(no_display()),
        (_, false) => {
            return Err(Refusal::unavailable(
                RefusalReason::Guest,
                "no VMM serves the guest",
            ));
        }
    };
    match parsed.target {
        Target::Screen => {
            let known = request.headers().get(IF_NONE_MATCH).cloned();
            slot.sessions.mark_active(unix_secs());
            show(&paths, known, slot, screens).await
        }
        _ => {
            let body = Limited::new(request.into_body(), MAX_HELPER_REQUEST_BYTES)
                .collect()
                .await
                .map_err(|_| Refusal::invalid("the pointer request is too large or broken"))?
                .to_bytes();
            let plan = pointer::plan_of(&body).map_err(Refusal::invalid)?;
            point(plan, paths, slot).await
        }
    }
}

async fn show(
    paths: &DesktopPaths,
    known: Option<HeaderValue>,
    slot: &Slot,
    screens: &Screens,
) -> Result<Response<Body>, Refusal> {
    let known = known.as_ref().and_then(screen::tag_of);
    let look = screens
        .look(&slot.sessions.screen, &paths.framebuffer, known)
        .await;
    let (tag, png) = match look {
        Ok(Look::Same(tag)) => (tag, None),
        Ok(Look::New(tag, png)) => (tag, Some(png)),
        Err(error) => {
            METRICS
                .desktop_screens_total
                .with(match error {
                    ScreenError::Busy => ScreenOutcome::Busy,
                    ScreenError::NoDisplay | ScreenError::Unreadable => ScreenOutcome::Failed,
                })
                .inc();
            return Err(match error {
                ScreenError::Busy => busy("the node reads as many screens as it may at once"),
                ScreenError::NoDisplay => no_display(),
                ScreenError::Unreadable => unavailable("the framebuffer cannot be read"),
            });
        }
    };
    let mut response = match png {
        Some(png) => {
            METRICS
                .desktop_screens_total
                .with(ScreenOutcome::Sent)
                .inc();
            let mut response = Response::new(full(png));
            let headers = response.headers_mut();
            headers.insert(CONTENT_TYPE, HeaderValue::from_static("image/png"));
            response
        }
        None => {
            METRICS
                .desktop_screens_total
                .with(ScreenOutcome::Unchanged)
                .inc();
            let mut response = Response::new(empty());
            *response.status_mut() = StatusCode::NOT_MODIFIED;
            response
        }
    };
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(ETAG, screen::etag(tag));
    Ok(response)
}

/// Does the plan in a task that the request does not own: a client that goes away in the middle
/// of a drag leaves no button down.
async fn point(
    plan: Vec<pointer::Step>,
    paths: DesktopPaths,
    slot: &Slot,
) -> Result<Response<Body>, Refusal> {
    let Some(turn) = slot.sessions.point() else {
        METRICS
            .desktop_pointers_total
            .with(PointerOutcome::Busy)
            .inc();
        return Err(busy("another pointer request of the sandbox runs"));
    };
    slot.sessions.mark_active(unix_secs());
    let ended = slot.sessions.bind(slot.route.run);
    let done = tokio::spawn(async move {
        let outcome = pointer::send_plan(&plan, &paths, &ended).await;
        // At its end again: a plan of many actions takes seconds.
        turn.sessions().mark_active(unix_secs());
        drop(turn);
        outcome
    })
    .await;
    let outcome = done.unwrap_or(Err(Stopped::Midway(0)));
    METRICS
        .desktop_pointers_total
        .with(match outcome {
            Ok(()) => PointerOutcome::Done,
            Err(Stopped::Full) => PointerOutcome::Busy,
            Err(Stopped::NoDevice | Stopped::Gone | Stopped::Midway(_)) => PointerOutcome::Failed,
        })
        .inc();
    match outcome {
        Ok(()) => {
            let mut response = Response::new(empty());
            *response.status_mut() = StatusCode::NO_CONTENT;
            Ok(response)
        }
        Err(Stopped::NoDevice) => Err(no_display()),
        Err(Stopped::Full) => Err(busy("the guest does not take events now")),
        Err(Stopped::Gone) => Err(unavailable("no VMM serves the guest's pointer")),
        // A part of it is done: the same request again would do that part twice.
        Err(Stopped::Midway(sent)) => Err(Refusal::outcome_unknown(
            &Method::POST,
            format!("the pointer request stopped after {sent} of its steps"),
        )),
    }
}

fn no_display() -> Refusal {
    Refusal::code(
        DataPlaneCode::Unsupported,
        RefusalReason::Request,
        "the VM has no display",
    )
}

fn unavailable(message: &'static str) -> Refusal {
    Refusal::unavailable(RefusalReason::Guest, message)
}

/// Nothing was done, and the same request may succeed in a moment.
fn busy(message: &'static str) -> Refusal {
    Refusal::code(
        DataPlaneCode::ConnectionLimit,
        RefusalReason::Limit,
        message,
    )
    .with_retry_after_secs(1)
}

#[cfg(test)]
#[path = "desktop.test.rs"]
mod tests;

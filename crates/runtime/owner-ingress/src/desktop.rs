//! Desktop routes: a desktop guest's screen, its pointer, and the elements and keys of its
//! applications.
//!
//! - [`screen`] answers a picture, and [`pointer`] does a list of actions. A macOS guest's are the
//!   VM's own display and tablet, which work in a guest whose agent does not; Android's are its own
//!   programs ([`android`]). Neither opens a session, and neither wakes a paused sandbox: who only
//!   looks never does. Both count as use of the sandbox, which would else be paused under its user.
//! - [`helper`] asks the guest's desktop helper about elements and keys. Who asks for them is about
//!   to work, so such a request is a session like any other, and wakes a paused sandbox.
//! - **What a failure says decides whether a click is done twice.** A request that did nothing may
//!   be sent again; one that pressed something, or may have, never says so.

use std::path::PathBuf;
use std::sync::Arc;

use agentrun_desktop_protocol::bounds::MAX_HELPER_REQUEST_BYTES;
use agentrun_desktop_protocol::{AccessibilityRequest, Helper, HelperRequest, PointerRequest};
use agentrun_error::DataPlaneCode;
use bytes::Bytes;
use http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, HeaderValue, IF_NONE_MATCH};
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Limited};
use hyper::body::Body as HttpBody;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_util::sync::CancellationToken;

use crate::body::{Body, BodyError, empty, full};
use crate::clock::unix_secs;
use crate::guest::GuestDial;
use crate::metrics::{HelperOutcome, METRICS, PointerOutcome, ScreenOutcome};
use crate::program::{self, Failed};
use crate::refusal::{Refusal, RefusalReason};
use crate::request::{Parsed, Target};
use crate::route::{DesktopSystem, Route};
use crate::service::Ingress;
use crate::session::SessionPermit;
use crate::table::Slot;

mod android;
mod helper;
pub mod pointer;
pub mod screen;

use helper::{GuestWheel, Unanswered};
use pointer::Stopped;
use screen::{Look, ScreenError, Source};

/// Where a macOS guest's devices are, as its route names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopPaths {
    /// The framebuffer file the VMM maps into the guest.
    pub framebuffer: PathBuf,
    /// The tablet's datagram socket: absolute moves, buttons, touch.
    pub tablet: PathBuf,
}

/// Serves a screen or pointer request of a running sandbox.
pub(crate) async fn serve<D, B>(
    ingress: &Arc<Ingress<D>>,
    mut request: Request<B>,
    parsed: &Parsed,
    slot: &Slot,
) -> Result<Response<Body>, Refusal>
where
    D: GuestDial,
    B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
    B::Error: Into<BodyError>,
{
    let route = &slot.route;
    if route.vsock.is_none() {
        return Err(unavailable("no VMM serves the guest"));
    }
    let is_android = route.desktop_system == DesktopSystem::Android;
    if parsed.target == Target::Screen {
        let source = match &route.desktop {
            _ if is_android => android_screen(ingress, route),
            Some(paths) => Source::Framebuffer(paths.framebuffer.clone()),
            None => return Err(no_display()),
        };
        let known = request.headers().get(IF_NONE_MATCH).cloned();
        slot.sessions.mark_active(unix_secs());
        return show(ingress, source, known, slot).await;
    }
    if route.desktop.is_none() && !is_android {
        return Err(no_display());
    }
    let body = body_of(ingress, &mut request).await?;
    if is_android {
        let request = PointerRequest::decode(&body);
        let request = request.map_err(|error| Refusal::invalid(error.to_string()))?;
        let touches = android::touches(&request).map_err(Refusal::invalid)?;
        uses(slot)?;
        let (ingress, route) = (Arc::clone(ingress), Arc::clone(route));
        return at_turn(slot, async move {
            let stream = ingress
                .dial_agent(&route)
                .await
                .map_err(|refusal| Stopped::NotNow(refusal.message().to_owned()))?;
            let deadline = Instant::now() + touches.within;
            android::touched(program::run(stream, touches.program(), deadline).await)
        })
        .await;
    }
    let Some(paths) = route.desktop.clone() else {
        return Err(no_display());
    };
    let plan = pointer::plan_of(&body).map_err(Refusal::invalid)?;
    let wheel = GuestWheel {
        ingress: Arc::clone(ingress),
        route: Arc::clone(route),
    };
    let ended = uses(slot)?;
    let work = async move { pointer::send_plan(&plan, &paths, &ended, &wheel).await };
    at_turn(slot, work).await
}

/// The body of a request, within the bound of its bytes and of its time.
async fn body_of<D, B>(ingress: &Ingress<D>, request: &mut Request<B>) -> Result<Bytes, Refusal>
where
    B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
    B::Error: Into<BodyError>,
{
    let body = Limited::new(request.body_mut(), MAX_HELPER_REQUEST_BYTES).collect();
    match timeout(ingress.config.handshake_timeout, body).await {
        Ok(Ok(body)) => Ok(body.to_bytes()),
        Ok(Err(_)) | Err(_) => Err(Refusal::invalid(
            "the request is too large, too slow or broken",
        )),
    }
}

/// What Android writes of its screen.
fn android_screen<D: GuestDial>(ingress: &Arc<Ingress<D>>, route: &Arc<Route>) -> Source {
    let (ingress, route) = (Arc::clone(ingress), Arc::clone(route));
    Source::Guest(Box::pin(async move {
        let not_now = |why: String| ScreenError::NotNow(why);
        let stream = ingress
            .dial_agent(&route)
            .await
            .map_err(|refusal| not_now(refusal.message().to_owned()))?;
        let deadline = Instant::now() + android::PICTURE_TIMEOUT;
        match program::run(stream, android::screencap(), deadline).await {
            Ok(ended) => android::picture(ended).map_err(not_now),
            Err(Failed::Missing(why)) => Err(ScreenError::Never(why)),
            // It only reads: whatever became of it, it may be asked again.
            Err(Failed::NotNow(why) | Failed::Unknown(why)) => Err(not_now(why)),
        }
    }))
}

async fn show<D>(
    ingress: &Ingress<D>,
    source: Source,
    known: Option<HeaderValue>,
    slot: &Slot,
) -> Result<Response<Body>, Refusal> {
    let known = known.as_ref().and_then(screen::tag_of);
    let look = (ingress.screens)
        .look(&slot.sessions.screen, source, known)
        .await;
    let (tag, png) = match look {
        Ok(Look::Same(tag)) => (tag, None),
        Ok(Look::New(tag, png)) => (tag, Some(png)),
        Err(error) => {
            METRICS
                .desktop_screens_total
                .with(match error {
                    ScreenError::Busy => ScreenOutcome::Busy,
                    _ => ScreenOutcome::Failed,
                })
                .inc();
            return Err(match error {
                ScreenError::Busy => busy("the node reads as many screens as it may at once"),
                ScreenError::NoDisplay => no_display(),
                ScreenError::Unreadable => unavailable("the framebuffer cannot be read"),
                ScreenError::NotNow(why) => Refusal::unavailable(RefusalReason::Guest, why),
                ScreenError::Never(why) => unsupported(why),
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

/// Marks the sandbox in use by a pointer request, and answers what ends it with its run. Said
/// before it binds: the pause of an idle sandbox either reads it, or refuses it here.
fn uses(slot: &Slot) -> Result<CancellationToken, Refusal> {
    slot.sessions.mark_active(unix_secs());
    let bound = slot.sessions.bind(slot.route.run);
    bound.map_err(|_| crate::service::moved_on())
}

/// Does the actions of a pointer request, `work`, at the sandbox's one turn, in a task that the
/// request does not own: a client that goes away in the middle of a drag leaves no button down.
async fn at_turn(
    slot: &Slot,
    work: impl Future<Output = Result<(), Stopped>> + Send + 'static,
) -> Result<Response<Body>, Refusal> {
    let Some(turn) = slot.sessions.point() else {
        METRICS
            .desktop_pointers_total
            .with(PointerOutcome::Busy)
            .inc();
        return Err(busy("another pointer request of the sandbox runs"));
    };
    let done = tokio::spawn(async move {
        let outcome = work.await;
        // At its end again: a plan of many actions takes seconds.
        turn.sessions().mark_active(unix_secs());
        drop(turn);
        outcome
    })
    .await;
    let outcome = done.unwrap_or(Err(Stopped::Midway));
    METRICS
        .desktop_pointers_total
        .with(match outcome {
            Ok(()) => PointerOutcome::Done,
            Err(Stopped::Full | Stopped::NotNow(_)) => PointerOutcome::Busy,
            Err(_) => PointerOutcome::Failed,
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
        Err(Stopped::NotNow(why)) => Err(Refusal::unavailable(RefusalReason::Guest, why)),
        Err(Stopped::Never(why)) => Err(unsupported(why)),
        // A part of it is done: the same request again would do that part twice.
        Err(Stopped::Midway) => Err(Refusal::outcome_unknown(
            &Method::POST,
            "the pointer request stopped after a part of it was done, or may have been",
        )),
    }
}

/// An accessibility request that was checked, and until when it is answered.
pub(crate) struct Question {
    request: AccessibilityRequest,
    deadline: Instant,
}

/// Checks an accessibility request of the guest behind `route`, which may be paused.
pub(crate) async fn question<D, B>(
    ingress: &Ingress<D>,
    request: &mut Request<B>,
    route: &Route,
) -> Result<Question, Refusal>
where
    B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
    B::Error: Into<BodyError>,
{
    let deadline = Instant::now() + helper::REQUEST_TIMEOUT;
    if route.desktop_system != DesktopSystem::Macos {
        return Err(unsupported("the guest has no desktop helper"));
    }
    let body = body_of(ingress, request).await?;
    match HelperRequest::decode(Helper::MacOs, &body) {
        Ok(HelperRequest::MacOs(request)) => Ok(Question { request, deadline }),
        Ok(HelperRequest::Windows(_)) => Err(Refusal::invalid("the request is another helper's")),
        Err(error) => Err(Refusal::invalid(error.to_string())),
    }
}

/// Answers an accessibility request of a running guest, in the turn of its helper.
pub(crate) async fn answer<D: GuestDial>(
    ingress: &Arc<Ingress<D>>,
    slot: &Slot,
    question: Question,
    permit: SessionPermit,
) -> Result<Response<Body>, Refusal> {
    let Question { request, deadline } = question;
    let run_ended = permit.ended();
    let asked = async {
        let Ok(_turn) = timeout_at(deadline, slot.sessions.helper.lock()).await else {
            let why = "other requests of the sandbox hold its desktop helper";
            return Err(Unanswered::NotNow(why.to_owned()));
        };
        let stream = ingress
            .dial_agent(&slot.route)
            .await
            .map_err(|refusal| Unanswered::NotNow(refusal.message().to_owned()))?;
        helper::ask(stream, &request, deadline).await
    };
    let outcome = tokio::select! {
        outcome = asked => outcome,
        () = run_ended.cancelled() => Err(Unanswered::Unknown("the sandbox's run ended".to_owned())),
    };
    METRICS
        .desktop_accessibility_total
        .with(match &outcome {
            Ok(_) => HelperOutcome::Done,
            Err(Unanswered::NotNow(_)) => HelperOutcome::Busy,
            Err(Unanswered::Missing(_) | Unanswered::Refused(_)) => HelperOutcome::Refused,
            Err(Unanswered::Unknown(_)) => HelperOutcome::Unknown,
        })
        .inc();
    let bytes = outcome.map_err(|unanswered| unanswered.refusal(&request))?;
    let mut response = Response::new(full(Bytes::from(bytes)));
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

fn no_display() -> Refusal {
    unsupported("the VM has no display")
}

/// What the guest does not do, now or later.
fn unsupported(why: impl Into<std::borrow::Cow<'static, str>>) -> Refusal {
    Refusal::code(DataPlaneCode::Unsupported, RefusalReason::Request, why)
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

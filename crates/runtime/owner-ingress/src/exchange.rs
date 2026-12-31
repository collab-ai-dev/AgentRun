//! The internal route's exchange with a guest port: HTTP/1.1 over the forwarder's stream, or a
//! WebSocket upgrade relayed byte for byte once the guest answered `101`.
//!
//! The request leaves in one write with the dial of its stream, so the exchange first hears what
//! became of the dial, and then waits for the answer's head.

use std::sync::Arc;

use agentrun_agent_link::{Dialed, EarlyForward};
use agentrun_relay::{
    BodyProgress, HeadBounds, Heard, HeardIo, NOT_SWITCHED_HEADER, StallBody, Unanswered,
    WatchedBody, await_head,
};
use agentrun_tls::{HEAD_BYTES, HEAD_HEADERS, HOP_HEAD_BYTES, header_bytes};
use base64::Engine as _;
use bytes::Bytes;
use http::header::{
    AUTHORIZATION, HOST, HeaderValue, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY,
    SEC_WEBSOCKET_VERSION,
};
use http::{Request, Response, StatusCode, Uri, Version};
use http_body_util::BodyExt;
use hyper::body::Body as HttpBody;
use hyper_util::rt::TokioIo;
use tokio::time::timeout_at;

use crate::body::{Body, BodyError};
use crate::dialing::Dialing;
use crate::guest::{DialCause, DialFailure, GuestDial, GuestStream};
use crate::headers::{self, ACCESS_TOKEN_HEADER, ForwardedFor};
use crate::metrics::{METRICS, RelayKind};
use crate::refusal::{Refusal, RefusalReason};
use crate::relay::{Ends, Liveness, relay};
use crate::request::{Parsed, WEBSOCKET_UPGRADE};
use crate::sdk::SdkPass;
use crate::sdk_calls::{SdkCall, SdkOutcome};
use crate::service::{Ingress, OpenedForwarded, ended, scheme_text, upgrade_response, upgraded};
use crate::session::SessionPermit;

/// A guest's answer that the hop to the public ingress would not carry.
const HEAD_TOO_LARGE: &str = "guest head too large: more than 64 KiB, or more than 256 headers";

/// What the exchange carries beside the request.
#[derive(Debug)]
pub(crate) struct Exchange<'a> {
    pub(crate) parsed: &'a Parsed,
    pub(crate) port: u16,
    pub(crate) path_and_query: &'a str,
    pub(crate) forwarded: Option<&'a OpenedForwarded>,
    /// The pass of a call on the SDK route.
    pub(crate) pass: Option<SdkPass>,
    pub(crate) call: &'a mut SdkCall,
    /// The dial that goes out with the request.
    pub(crate) dialing: Dialing,
}

/// Sends `request` to the guest over `guest`, the forwarder's stream with its dial still to be
/// sent, and answers what the guest answers, its headers filtered.
pub(crate) async fn exchange<D, B, S>(
    ingress: &Arc<Ingress<D>>,
    mut request: Request<B>,
    mut guest: EarlyForward<S>,
    permit: SessionPermit,
    exchange: Exchange<'_>,
) -> Result<Response<Body>, Refusal>
where
    D: GuestDial,
    B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
    B::Error: Into<BodyError>,
    S: GuestStream,
{
    let http2 = request.version() == Version::HTTP_2;
    let upgrade = exchange.parsed.upgrade.as_deref() == Some(WEBSOCKET_UPGRADE);
    let client_upgrade = upgrade.then(|| hyper::upgrade::on(&mut request));

    let heard = Arc::new(Heard::default());
    let dialed = guest.dialed();
    let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
        .max_headers(HEAD_HEADERS)
        .max_buf_size(HOP_HEAD_BYTES as usize)
        .handshake::<_, StallBody<WatchedBody<B, Arc<BodyProgress>>>>(TokioIo::new(HeardIo::new(
            guest,
            Arc::clone(&heard),
        )))
        .await
        .map_err(|_| Refusal::unavailable(RefusalReason::Guest, "the guest port's HTTP failed"))?;
    // The session lasts as long as the exchange with the guest. The task that drives it holds the
    // permit, not the answer's body: nobody asks a body for more while its client reads nothing.
    let session = Arc::new(permit);
    let own = session.ended().child_token();
    // The credential of the daemon this connection was made to, and of no other.
    let sdk = exchange.pass.is_some();
    let credential = exchange.pass.as_ref().map(|pass| pass.credential().clone());
    let bounds = HeadBounds {
        body_idle: ingress.config.stream_idle_timeout,
        head: ingress.config.response_header_timeout,
    };
    let driver = {
        let (session, own, pass) = (Arc::clone(&session), own.clone(), exchange.pass);
        async move {
            let closed = pass.as_ref().map(SdkPass::closed);
            let is_cut = || {
                if pass.is_some() {
                    METRICS.sdk_cuts_total.inc();
                }
            };
            // The connection to the guest ends with this: only then may its pass go.
            tokio::select! {
                biased;
                () = own.cancelled() => is_cut(),
                () = ended(closed.as_ref()) => is_cut(),
                _ = connection.with_upgrades() => {}
                () = heard.silence(bounds.body_idle.max(bounds.head)) => {
                    METRICS.silent_exchanges_total.inc();
                    tracing::debug!("an exchange with a guest moved no byte for its bound");
                }
            }
            drop(pass);
            drop(session);
        }
    };

    let (mut head, body) = request.into_parts();
    let basic = sdk
        .then(|| head.headers.get(AUTHORIZATION).cloned())
        .flatten();
    let host = exchange
        .forwarded
        .map(|forwarded| forwarded.host.clone())
        .filter(|host| !host.is_empty())
        .unwrap_or_else(|| format!("127.0.0.1:{}", exchange.port));
    headers::to_guest(
        &mut head.headers,
        upgrade.then_some(WEBSOCKET_UPGRADE),
        exchange.forwarded.map(|forwarded| ForwardedFor {
            client: &forwarded.client,
            scheme: scheme_text(forwarded.scheme),
            host: &forwarded.host,
        }),
    );
    if let Ok(value) = HeaderValue::from_str(&host) {
        head.headers.insert(HOST, value);
    }
    if let Some(basic) = basic {
        head.headers.insert(AUTHORIZATION, basic);
    }
    if let Some(credential) = credential {
        head.headers.insert(ACCESS_TOKEN_HEADER, credential);
    }
    let client_key = head.headers.contains_key(SEC_WEBSOCKET_KEY);
    if upgrade && !client_key {
        // An HTTP/2 WebSocket carries no key; the guest's HTTP/1.1 handshake needs one.
        let key = base64::engine::general_purpose::STANDARD
            .encode(agentrun_identity::Uuid::now_v7().as_bytes());
        if let Ok(value) = HeaderValue::from_str(&key) {
            head.headers.insert(SEC_WEBSOCKET_KEY, value);
        }
        head.headers
            .entry(SEC_WEBSOCKET_VERSION)
            .or_insert(HeaderValue::from_static("13"));
    }
    head.method = exchange.parsed.method.clone();
    head.version = Version::HTTP_11;
    head.uri = exchange
        .path_and_query
        .parse::<Uri>()
        .map_err(|_| Refusal::invalid("the forwarded path is not a URI path"))?;
    head.extensions = http::Extensions::new();
    let progress = Arc::new(BodyProgress::new(body.is_end_stream()));
    let sandbox = exchange.parsed.sandbox_id;
    let body = StallBody::new(
        WatchedBody::new(body, Arc::clone(&progress)),
        http2.then(|| ingress.stalls.watch(sandbox, own)),
    );
    let outbound = Request::from_parts(head, body);

    // Once the request went, the guest may have acted on it: only a request that comes back whole
    // was never sent.
    let method = &exchange.parsed.method;
    // The request waits in the client before the task that drives the connection starts, so the
    // first write takes it along with the dial.
    exchange.call.sent();
    let answer = sender.try_send_request(outbound);
    tokio::spawn(driver);
    let dialing = exchange.dialing;
    match timeout_at(dialing.deadline, dialed).await {
        Ok(Ok(Dialed::Open)) => {
            dialing.reached();
            dialing.opened();
            exchange.call.step(SdkOutcome::GuestFailed);
        }
        Ok(Ok(Dialed::Refused(refusal))) => {
            dialing.reached();
            return Err(dialing.refused(refusal));
        }
        Ok(Ok(Dialed::Unreached(why))) => {
            return Err(dialing.unreached(&DialFailure::new(DialCause::Refused, why)));
        }
        // The guest has the request, or may still take it: nobody said that its port did not.
        Ok(Ok(Dialed::Lost(_)) | Err(_)) | Err(_) => {
            dialing.unanswered();
            exchange.call.step(SdkOutcome::GuestFailed);
            return Err(Refusal::outcome_unknown(
                method,
                "the guest's forwarder did not answer",
            ));
        }
    }
    let mut response = await_head(answer, &progress, bounds)
        .await
        .map_err(|unanswered| {
            let message = match unanswered {
                Unanswered::Head => "the guest's response head timed out",
                Unanswered::BodyIdle => "the request's body stood still",
            };
            Refusal::outcome_unknown(method, message)
        })?
        .map_err(|failed| {
            if failed.message().is_some() {
                Refusal::unavailable(RefusalReason::Guest, "the guest port closed the connection")
            } else if failed.error().is_parse_too_large() {
                Refusal::outcome_unknown(method, HEAD_TOO_LARGE)
            } else {
                Refusal::outcome_unknown(method, "the guest port's HTTP failed")
            }
        })?;
    if header_bytes(response.headers()) > HEAD_BYTES {
        return Err(Refusal::outcome_unknown(method, HEAD_TOO_LARGE));
    }

    if let Some(client_upgrade) = client_upgrade
        && response.status() == StatusCode::SWITCHING_PROTOCOLS
    {
        let guest_upgrade = hyper::upgrade::on(&mut response);
        let mut answer = std::mem::take(response.headers_mut());
        headers::from_guest(&mut answer, true, sdk);
        if !client_key {
            // It answers the key made here, which the client never saw. A client that sent a key,
            // over HTTP/2 the public ingress on behalf of an HTTP/1.1 one, must get the guest's
            // answer to it, or its handshake fails.
            answer.remove(SEC_WEBSOCKET_ACCEPT);
        }
        let liveness = Liveness::Idle(ingress.config.stream_idle_timeout);
        let ends = Ends {
            run: session.ended(),
            stop: ingress.stops.sessions.clone(),
            stalls: http2.then(|| (Arc::clone(&ingress.stalls), sandbox)),
        };
        tokio::spawn(async move {
            let both = tokio::join!(
                upgraded(client_upgrade, &ends),
                upgraded(guest_upgrade, &ends),
            );
            let (Some(client), Some(guest)) = both else {
                tracing::debug!(%sandbox, target = "ingress", "an upgrade was not completed");
                return;
            };
            let outcome = relay(client, guest, liveness, ends).await;
            outcome.told(RelayKind::Web, sandbox);
            drop(session);
        });
        return Ok(upgrade_response(http2, WEBSOCKET_UPGRADE, answer));
    }

    headers::from_guest(response.headers_mut(), false, sdk);
    if http2 && upgrade {
        // The peer asked with a CONNECT, whose `2xx` would say that the tunnel is open.
        let status = response.status();
        response
            .headers_mut()
            .insert(NOT_SWITCHED_HEADER, HeaderValue::from(status.as_u16()));
        if status.is_success() {
            *response.status_mut() = StatusCode::NOT_IMPLEMENTED;
        }
    }
    let (mut head, body) = response.into_parts();
    // The version is this hop's. An answer that kept a guest's HTTP/1.0 would end the caller's
    // connection with it, and a body of no stated length would end as a cut one does.
    head.version = Version::HTTP_11;
    Ok(Response::from_parts(
        head,
        body.map_err(BodyError::from).boxed(),
    ))
}

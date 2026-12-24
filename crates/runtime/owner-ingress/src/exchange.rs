//! The internal route's exchange with a guest port: HTTP/1.1 over the forwarder's stream, or a
//! WebSocket upgrade relayed byte for byte once the guest answered `101`.

use std::sync::Arc;

use agentrun_relay::{BodyProgress, HeadBounds, Unanswered, WatchedBody, await_head};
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

use crate::body::{Body, BodyError, SessionBody};
use crate::guest::{GuestDial, GuestStream};
use crate::headers::{self, ACCESS_TOKEN_HEADER, ForwardedFor};
use crate::refusal::{Refusal, RefusalReason};
use crate::relay::{Liveness, relay};
use crate::request::{Parsed, WEBSOCKET_UPGRADE};
use crate::route::SdkRoute;
use crate::sdk::SdkFlight;
use crate::service::{Ingress, OpenedForwarded, scheme_text, upgrade_response};
use crate::session::SessionPermit;

/// What the exchange carries beside the request.
#[derive(Debug)]
pub(crate) struct Exchange<'a> {
    pub(crate) parsed: &'a Parsed,
    pub(crate) port: u16,
    pub(crate) path_and_query: &'a str,
    pub(crate) forwarded: Option<&'a OpenedForwarded>,
    pub(crate) sdk: Option<&'a SdkRoute>,
    pub(crate) flight: Option<SdkFlight>,
}

/// Sends `request` to the guest over `guest`, the forwarder's stream, and answers what the
/// guest answers, its headers filtered.
pub(crate) async fn exchange<D, B, S>(
    ingress: &Arc<Ingress<D>>,
    mut request: Request<B>,
    guest: S,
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

    let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
        .handshake::<_, WatchedBody<B, Arc<BodyProgress>>>(TokioIo::new(guest))
        .await
        .map_err(|_| Refusal::unavailable(RefusalReason::Guest, "the guest port's HTTP failed"))?;
    let ended = permit.ended();
    tokio::spawn(async move {
        tokio::select! {
            _ = connection.with_upgrades() => {}
            () = ended.cancelled() => {}
        }
    });

    let (mut head, body) = request.into_parts();
    let basic = exchange
        .sdk
        .and_then(|_| head.headers.get(AUTHORIZATION).cloned());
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
    if let Some(sdk) = exchange.sdk {
        if let Some(basic) = basic {
            head.headers.insert(AUTHORIZATION, basic);
        }
        if let Some(value) = sdk
            .credential
            .as_deref()
            .and_then(|credential| HeaderValue::from_str(credential).ok())
        {
            head.headers.insert(ACCESS_TOKEN_HEADER, value);
        }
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
    let outbound = Request::from_parts(head, WatchedBody::new(body, Arc::clone(&progress)));
    let bounds = HeadBounds {
        body_idle: ingress.config.stream_idle_timeout,
        head: ingress.config.response_header_timeout,
    };

    // Once the request went, the guest may have acted on it: only a request that comes back whole
    // was never sent.
    let method = &exchange.parsed.method;
    let mut response = await_head(sender.try_send_request(outbound), &progress, bounds)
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
            } else {
                Refusal::outcome_unknown(method, "the guest port's HTTP failed")
            }
        })?;

    let sdk = exchange.sdk.is_some();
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
        let stop = ingress.stops.sessions.clone();
        let sandbox = exchange.parsed.sandbox_id;
        let flight = exchange.flight;
        tokio::spawn(async move {
            let (client, guest) = match tokio::join!(client_upgrade, guest_upgrade) {
                (Ok(client), Ok(guest)) => (TokioIo::new(client), TokioIo::new(guest)),
                _ => {
                    tracing::debug!(%sandbox, target = "ingress", "an upgrade failed");
                    return;
                }
            };
            let outcome = relay(client, guest, liveness, permit.ended(), stop).await;
            tracing::debug!(
                %sandbox, target = "ingress", up = outcome.up, down = outcome.down,
                end = ?outcome.end, "a stream ended"
            );
            drop((permit, flight));
        });
        return Ok(upgrade_response(http2, WEBSOCKET_UPGRADE, answer));
    }

    headers::from_guest(response.headers_mut(), false, sdk);
    let (head, body) = response.into_parts();
    let body = SessionBody::new(body, permit, exchange.flight);
    Ok(Response::from_parts(head, body.boxed()))
}

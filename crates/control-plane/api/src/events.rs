//! `GET /v1/operations/{id}/events`: a server-sent event stream of an operation's latest snapshot.
//!
//! The store keeps one row per operation and no history, so the stream polls it every second and
//! sends `event: operation` with `id` the revision whenever the revision moved by one, a keep-alive
//! comment when 15 s passed with nothing sent, and `event: revision_gap` followed by the stream's
//! end when more than one revision passed between two polls. An end state does not end the stream.

use std::convert::Infallible;
use std::time::Duration;

use agentrun_api::models::Operation;
use agentrun_identity::TenantId;
use axum::body::{Body, Bytes};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use crate::routes::State;

/// How often the stream polls the store.
pub const POLL: Duration = Duration::from_secs(1);

/// The longest silence before a keep-alive comment.
pub const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// The text of one `operation` event.
pub fn operation_event(operation: &Operation) -> Bytes {
    let data = serde_json::to_string(operation).unwrap_or_default();
    Bytes::from(format!(
        "event: operation\nid: {}\ndata: {data}\n\n",
        operation.revision
    ))
}

/// The text of the `revision_gap` event.
pub fn gap_event(revision: u64) -> Bytes {
    Bytes::from(format!(
        "event: revision_gap\nid: {revision}\ndata: {{}}\n\n"
    ))
}

/// The stream of an operation whose snapshot at the open is `first`, for a client that holds
/// revision `last` (0 when it holds none).
pub fn stream(
    state: State,
    tenant: TenantId,
    operation: agentrun_identity::Uuid,
    first: Operation,
    last: u64,
) -> Response {
    let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(16);
    tokio::spawn(async move {
        let mut held = last;
        if first.revision > held {
            if tx.send(Ok(operation_event(&first))).await.is_err() {
                return;
            }
            held = first.revision;
        }
        let mut quiet = Duration::ZERO;
        loop {
            tokio::time::sleep(POLL).await;
            quiet += POLL;
            match state.service.operation(tenant, operation).await {
                Ok(now) if now.revision == held => {}
                Ok(now) if now.revision == held + 1 => {
                    held = now.revision;
                    quiet = Duration::ZERO;
                    if tx.send(Ok(operation_event(&now))).await.is_err() {
                        return;
                    }
                    continue;
                }
                Ok(now) => {
                    let _ = tx.send(Ok(gap_event(now.revision))).await;
                    return;
                }
                Err(error) => {
                    tracing::debug!(error = %error, "an operation stream's poll failed");
                }
            }
            if quiet >= KEEP_ALIVE {
                quiet = Duration::ZERO;
                if tx
                    .send(Ok(Bytes::from_static(b": keep-alive\n\n")))
                    .await
                    .is_err()
                {
                    return;
                }
            }
        }
    });
    let mut response = Response::new(Body::from_stream(ReceiverStream::new(rx)));
    *response.status_mut() = StatusCode::OK;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

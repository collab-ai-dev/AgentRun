//! `GET /v1/operations/{id}/events`: a server-sent event stream of an operation's latest snapshot.
//!
//! One task of the replica reads every operation that has a stream, once a second and many in one
//! call, so what the store is asked depends on the operations that run and not on who looks at
//! them. A stream sends `event: operation` with `id` the revision whenever a newer snapshot was
//! read, and a keep-alive comment when 15 s passed with nothing sent. A snapshot replaces the ones
//! before it, so a client that misses some misses nothing.
//!
//! A stream ends after an end state, half an hour after its open, when the replica stops, and when
//! the credential it was opened with is no longer admitted, which each event and each keep-alive
//! asks again.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models::{Operation, OperationState};
use agentrun_error::PublicCode;
use agentrun_identity::{TenantId, Uuid};
use agentrun_internal_api::models::{OperationKnown, OperationQuery};
use ahash::AHashMap;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use parking_lot::Mutex;
use tokio::sync::{Notify, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::auth::Auth;
use crate::convert;
use crate::error::{ApiError, Result};
use crate::metrics::{REPLICA_METRICS, Scope};
use crate::store::StoreClient;
use crate::template_catalog::TemplateCatalog;

/// How often the operations that have a stream are read.
pub const POLL: Duration = Duration::from_secs(1);

/// The longest silence before a keep-alive comment.
pub const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// The longest life of a stream.
pub const LIFE: Duration = Duration::from_secs(30 * 60);

/// The operations one read of the store names.
pub const READ_MAX: usize = 512;

/// What a refused open is told to wait.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// How many streams a replica holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamBounds {
    /// Of one tenant.
    pub tenant: usize,
    /// Of all.
    pub replica: usize,
}

#[derive(Debug, Default)]
struct Held {
    operations: AHashMap<Uuid, watch::Sender<Arc<Operation>>>,
    tenants: AHashMap<TenantId, usize>,
    streams: usize,
}

/// The operations that have a stream on this replica, and the places the streams take.
#[derive(Debug)]
pub struct OperationWatch {
    store: Arc<StoreClient>,
    templates: Arc<TemplateCatalog>,
    bounds: StreamBounds,
    held: Mutex<Held>,
    opened: Notify,
}

/// The place of one stream, given back when dropped.
#[derive(Debug)]
pub struct Place {
    watch: Arc<OperationWatch>,
    tenant: TenantId,
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut held = self.watch.held.lock();
        held.streams = held.streams.saturating_sub(1);
        if let Some(streams) = held.tenants.get_mut(&self.tenant) {
            *streams -= 1;
            if *streams == 0 {
                held.tenants.remove(&self.tenant);
            }
        }
        note(held.streams);
    }
}

fn note(streams: usize) {
    REPLICA_METRICS
        .operation_streams
        .set(i64::try_from(streams).unwrap_or(i64::MAX));
}

/// Whether the operation can change no more.
fn is_over(operation: &Operation) -> bool {
    matches!(
        operation.state,
        OperationState::Succeeded | OperationState::Failed | OperationState::Cancelled
    )
}

impl OperationWatch {
    /// No stream yet.
    pub fn new(
        store: Arc<StoreClient>,
        templates: Arc<TemplateCatalog>,
        bounds: StreamBounds,
    ) -> Self {
        OperationWatch {
            store,
            templates,
            bounds,
            held: Mutex::default(),
            opened: Notify::new(),
        }
    }

    /// The place of one more stream of `tenant`, before anything is read for it.
    pub fn place(self: &Arc<Self>, tenant: TenantId) -> Result<Place> {
        let mut held = self.held.lock();
        let streams = held.tenants.get(&tenant).copied().unwrap_or_default();
        let (scope, words) = if streams >= self.bounds.tenant {
            (Scope::Tenant, "the tenant has too many event streams")
        } else if held.streams >= self.bounds.replica {
            (Scope::Replica, "the server has too many event streams")
        } else {
            held.streams += 1;
            held.tenants.insert(tenant, streams + 1);
            note(held.streams);
            return Ok(Place {
                watch: Arc::clone(self),
                tenant,
            });
        };
        drop(held);
        REPLICA_METRICS
            .operation_streams_refused_total
            .with(scope)
            .inc();
        Err(ApiError::refused(PublicCode::RateLimited, words).with_retry_after(RETRY_AFTER))
    }

    /// The snapshots of `operation` from `now` on, read just before.
    fn follow(&self, operation: Uuid, now: Operation) -> watch::Receiver<Arc<Operation>> {
        let mut held = self.held.lock();
        if let Some(latest) = held.operations.get(&operation) {
            newer(latest, now);
            return latest.subscribe();
        }
        let (latest, follower) = watch::channel(Arc::new(now));
        held.operations.insert(operation, latest);
        drop(held);
        self.opened.notify_one();
        follower
    }

    /// The operations that still have a stream, each with the revision held of it.
    fn followed(&self) -> Vec<OperationKnown> {
        let mut held = self.held.lock();
        held.operations
            .retain(|_, latest| latest.receiver_count() > 0);
        held.operations
            .iter()
            .filter(|(_, latest)| !is_over(&latest.borrow()))
            .map(|(id, latest)| OperationKnown {
                operation_id: *id,
                revision: latest.borrow().revision,
            })
            .collect()
    }

    /// Reads the operations that have a stream once a second, for as long as there are any.
    pub async fn run(self: Arc<Self>) {
        loop {
            let followed = self.followed();
            if followed.is_empty() {
                self.opened.notified().await;
            }
            tokio::time::sleep(POLL).await;
            for operations in followed.chunks(READ_MAX) {
                self.read(operations.to_vec()).await;
            }
        }
    }

    async fn read(&self, operations: Vec<OperationKnown>) {
        let answer = self
            .store
            .changed_operations(&OperationQuery { operations })
            .await;
        let changed = match answer {
            Ok(answer) => answer.operations,
            Err(error) => {
                tracing::debug!(error = %error, "the operations that have a stream were not read");
                return;
            }
        };
        let mut read = Vec::with_capacity(changed.len());
        for view in &changed {
            self.templates.heard_of(view);
            match convert::operation(view) {
                Ok(operation) => read.push((view.operation_id, operation)),
                Err(error) => tracing::warn!(
                    operation = %view.operation_id,
                    error = %error,
                    "an operation does not read"
                ),
            }
        }
        let held = self.held.lock();
        for (id, operation) in read {
            if let Some(latest) = held.operations.get(&id) {
                newer(latest, operation);
            }
        }
    }
}

/// Installs a snapshot that is newer than the held one.
fn newer(latest: &watch::Sender<Arc<Operation>>, operation: Operation) {
    latest.send_if_modified(|held| {
        let is_newer = operation.revision > held.revision;
        if is_newer {
            *held = Arc::new(operation);
        }
        is_newer
    });
}

/// The text of one `operation` event.
pub fn operation_event(operation: &Operation) -> Bytes {
    let data = serde_json::to_string(operation).unwrap_or_default();
    Bytes::from(format!(
        "event: operation\nid: {}\ndata: {data}\n\n",
        operation.revision
    ))
}

/// Who opens a stream, and what ends it.
#[derive(Clone, Debug)]
pub struct Opener {
    /// The credential, asked again for as long as the stream lives.
    pub credential: HeaderMap,
    /// What admits it.
    pub auth: Arc<Auth>,
    /// The replica stops.
    pub stopping: CancellationToken,
}

/// One stream.
#[derive(Debug)]
struct Stream {
    /// Held for as long as the client reads.
    _place: Place,
    opener: Opener,
    latest: watch::Receiver<Arc<Operation>>,
    /// The newest revision the client holds.
    held: u64,
    until: Instant,
    /// When a silent stream says that it lives.
    quiet_until: Instant,
    over: bool,
}

impl Stream {
    fn is_admitted(&self) -> bool {
        self.opener.auth.tenant(&self.opener.credential).is_ok()
    }

    /// The next bytes of the body; none at its end.
    async fn next(mut self) -> Option<(std::result::Result<Bytes, Infallible>, Self)> {
        if self.over {
            return None;
        }
        loop {
            let now = Arc::clone(&self.latest.borrow_and_update());
            if now.revision > self.held {
                if !self.is_admitted() {
                    return None;
                }
                self.held = now.revision;
                self.over = is_over(&now);
                self.quiet_until = Instant::now() + KEEP_ALIVE;
                return Some((Ok(operation_event(&now)), self));
            }
            let last_words = tokio::select! {
                () = self.opener.stopping.cancelled() => true,
                () = tokio::time::sleep_until(self.until) => true,
                () = tokio::time::sleep_until(self.quiet_until) => false,
                changed = self.latest.changed() => match changed {
                    Ok(()) => continue,
                    Err(_) => return None,
                },
            };
            if last_words {
                self.over = true;
                return Some((Ok(Bytes::from_static(b": open the stream again\n\n")), self));
            }
            if !self.is_admitted() {
                return None;
            }
            self.quiet_until = Instant::now() + KEEP_ALIVE;
            return Some((Ok(Bytes::from_static(b": keep-alive\n\n")), self));
        }
    }
}

/// The stream of an operation whose snapshot at the open is `first`, for a client that holds
/// revision `last` (0 when it holds none). A client that holds the end state is answered `204`:
/// there is nothing to wait for.
pub fn stream(
    place: Place,
    opener: Opener,
    operation: Uuid,
    first: Operation,
    last: u64,
) -> Response {
    if is_over(&first) && first.revision == last {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NO_CONTENT;
        return response;
    }
    let latest = place.watch.follow(operation, first);
    let now = Instant::now();
    let stream = Stream {
        _place: place,
        opener,
        latest,
        held: last,
        until: now + LIFE,
        quiet_until: now + KEEP_ALIVE,
        over: false,
    };
    let mut response = Response::new(Body::from_stream(futures_util::stream::unfold(
        stream,
        Stream::next,
    )));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

#[cfg(test)]
#[path = "events.test.rs"]
mod tests;

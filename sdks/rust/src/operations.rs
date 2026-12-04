//! The operation and snapshot routes, and an operation's event stream.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use agentrun_api::models::{Operation, OperationState, Snapshot, SnapshotList};
use http::Method;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use snafu::{IntoError, ResultExt};
use tokio::time::Instant;

use crate::client::Client;
use crate::endpoint::segment;
use crate::error::{DecodeSnafu, ProtocolSnafu, ReadBodySnafu, Result, TimeoutSnafu};
use crate::page::{Page, PageQuery, Pager};
use crate::sse::{SseEvent, SseParser};

/// The longest silence of an event stream: the server sends a keep-alive every 15 s.
const STREAM_SILENCE: Duration = Duration::from_secs(45);

/// Whether an operation's state is an end state.
pub fn is_terminal(state: OperationState) -> bool {
    matches!(
        state,
        OperationState::Succeeded | OperationState::Failed | OperationState::Cancelled
    )
}

/// One event of an operation's stream.
#[derive(Clone, Debug, PartialEq)]
pub enum OperationEvent {
    /// The operation's latest snapshot; its revision is the event's ID.
    Snapshot(Box<Operation>),
    /// More than one revision passed between two polls: the stream ends, and the client
    /// refetches the snapshot.
    RevisionGap,
}

/// An operation's server-sent event stream. An end state does not end it; a revision gap does.
pub struct OperationEvents {
    body: Incoming,
    parser: SseParser,
    queue: VecDeque<SseEvent>,
    ended: bool,
    last_event_id: Option<u64>,
}

impl fmt::Debug for OperationEvents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OperationEvents")
            .field("ended", &self.ended)
            .field("last_event_id", &self.last_event_id)
            .finish()
    }
}

impl OperationEvents {
    /// The ID of the last event received: the revision to resume from with `Last-Event-ID`.
    pub fn last_event_id(&self) -> Option<u64> {
        self.last_event_id
    }

    /// The next event, or `None` once the stream ended.
    pub async fn next(&mut self) -> Option<Result<OperationEvent>> {
        loop {
            if let Some(event) = self.queue.pop_front() {
                match self.decode(event) {
                    Ok(Some(event)) => return Some(Ok(event)),
                    Ok(None) => continue,
                    Err(error) => {
                        self.ended = true;
                        return Some(Err(error));
                    }
                }
            }
            if self.ended {
                return None;
            }
            let frame = match tokio::time::timeout(STREAM_SILENCE, self.body.frame()).await {
                Err(_) => {
                    self.ended = true;
                    return Some(
                        TimeoutSnafu {
                            timeout: STREAM_SILENCE,
                        }
                        .fail(),
                    );
                }
                Ok(None) => {
                    self.ended = true;
                    return None;
                }
                Ok(Some(Err(error))) => {
                    self.ended = true;
                    let error: Box<dyn std::error::Error + Send + Sync> = Box::new(error);
                    return Some(Err(ReadBodySnafu.into_error(error)));
                }
                Ok(Some(Ok(frame))) => frame,
            };
            if let Ok(data) = frame.into_data() {
                match self.parser.push(&data) {
                    Ok(events) => self.queue.extend(events),
                    Err(_) => {
                        self.ended = true;
                        return Some(
                            ProtocolSnafu {
                                reason: "an event stream line is longer than 1 MiB".to_string(),
                            }
                            .fail(),
                        );
                    }
                }
            }
        }
    }

    fn decode(&mut self, event: SseEvent) -> Result<Option<OperationEvent>> {
        if let Some(id) = event.id.as_deref().and_then(|id| id.parse::<u64>().ok()) {
            self.last_event_id = Some(id);
        }
        match event.event.as_str() {
            "operation" => {
                let operation: Operation =
                    serde_json::from_str(&event.data).context(DecodeSnafu { what: "Operation" })?;
                Ok(Some(OperationEvent::Snapshot(Box::new(operation))))
            }
            "revision_gap" => {
                self.ended = true;
                self.queue.clear();
                Ok(Some(OperationEvent::RevisionGap))
            }
            // An event type this client does not know is skipped.
            _ => Ok(None),
        }
    }
}

/// An operation's path, from its ID as an [`Operation`] spells it.
fn operation_path(id: &str) -> Result<String> {
    Ok(format!("/v1/operations/{}", segment("operation ID", id)?))
}

impl Client {
    /// `GET /v1/operations/{id}`: the operation's snapshot.
    pub async fn get_operation(&self, id: &str) -> Result<Operation> {
        self.send(self.call(Method::GET, operation_path(id)?, &[200]))
            .await?
            .json("Operation")
    }

    /// `GET /v1/operations/{id}/events`: the operation's event stream, from `last_event_id`
    /// (a revision) where given.
    pub async fn operation_events(
        &self,
        id: &str,
        last_event_id: Option<u64>,
    ) -> Result<OperationEvents> {
        let mut call = self.call(
            Method::GET,
            format!("{}/events", operation_path(id)?),
            &[200],
        );
        call.accept = "text/event-stream";
        call.last_event_id = last_event_id;
        let response = self.open(call).await?;
        Ok(OperationEvents {
            body: response.into_body(),
            parser: SseParser::default(),
            queue: VecDeque::new(),
            ended: false,
            last_event_id,
        })
    }

    /// Polls an operation every `interval` until it reaches an end state, and answers it
    /// whatever that state is; past `timeout` answers [`crate::Error::Timeout`].
    pub async fn wait_operation(
        &self,
        id: &str,
        interval: Duration,
        timeout: Duration,
    ) -> Result<Operation> {
        let deadline = Instant::now() + timeout;
        loop {
            let operation = self.get_operation(id).await?;
            if is_terminal(operation.state) {
                return Ok(operation);
            }
            let now = Instant::now();
            if now >= deadline {
                return TimeoutSnafu { timeout }.fail();
            }
            tokio::time::sleep(interval.min(deadline - now)).await;
        }
    }

    /// `GET /v1/snapshots`: one page of the ready checkpoints the tenant may read.
    pub async fn list_snapshots(&self, page: &PageQuery) -> Result<SnapshotList> {
        let mut call = self.call(Method::GET, "/v1/snapshots".to_string(), &[200]);
        call.query = page.encoded()?;
        self.send(call).await?.json("SnapshotList")
    }

    /// Every snapshot, page by page.
    pub fn iter_snapshots(&self, page: PageQuery) -> Pager<Snapshot> {
        let client = self.clone();
        Pager::new(page.cursor.clone(), move |cursor| {
            let client = client.clone();
            let page = PageQuery {
                cursor,
                limit: page.limit,
            };
            async move {
                let list = client.list_snapshots(&page).await?;
                Ok(Page::whole(list.snapshots, list.next_cursor))
            }
        })
    }

    /// `GET /v1/snapshots/{artifact_id}`.
    pub async fn get_snapshot(&self, artifact_id: &str) -> Result<Snapshot> {
        let path = format!("/v1/snapshots/{}", segment("artifact ID", artifact_id)?);
        self.send(self.call(Method::GET, path, &[200]))
            .await?
            .json("Snapshot")
    }

    /// `DELETE /v1/snapshots/{artifact_id}`: answers the record; a released artifact answers
    /// its record again.
    pub async fn delete_snapshot(&self, artifact_id: &str) -> Result<Snapshot> {
        let path = format!("/v1/snapshots/{}", segment("artifact ID", artifact_id)?);
        self.send(self.keyed(Method::DELETE, path, &[200])?)
            .await?
            .json("Snapshot")
    }
}

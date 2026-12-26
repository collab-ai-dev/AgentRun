//! The fact stream: `NodeFacts.Subscribe`.
//!
//! A consumer opens the stream with `FactSubscribe`; the node refuses another major
//! (`failed_precondition`, `retry-after: 5`), a subscription naming no section or an unknown one
//! (`invalid_argument`), and a stream past its limit (`resource_exhausted`, `retry-after: 5`),
//! before it sends any fact. It then sends the inventory, a full state report and a roster
//! reset, and from there a state report at each move of the node's state, each beat and each
//! ack, a roster delta at each committed change, and a full report at each resync. The states
//! are the node's one publisher's: a stream that is behind sends the newest, with every change
//! since the one it sent last. `sequence` rises strictly; a payload over 512 bytes is deflated
//! where that makes it smaller.

mod feed;
mod holdings;
pub(crate) mod inventory;
mod provider;
mod publisher;
mod report;
mod roster;

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_fact_wire::node::v1 as facts;
use agentrun_fact_wire::node::v1::node_facts_server::NodeFacts;
use agentrun_fact_wire::{FACT_PLANE, FactPayload, MAX_FRAME_BYTES, compress};
use agentrun_node::{FactPlane, METRICS, Phase};
use agentrun_vmm_driver::Driver;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tonic::{Request, Response, Status, Streaming};

pub use feed::{FeedState, FeedStream, StateFeed};
pub use holdings::{Holding, Holdings, TemplateHoldings};
pub use inventory::NetworkReach;
pub(crate) use inventory::inventory;
pub use provider::ProviderInventorySource;
pub(crate) use publisher::{State, StatePublisher};
pub(crate) use report::{CatalogIndex, ReportSources, StateEncoder, TenantOrdinals};
pub use roster::RosterFeed;

use crate::error::NodeApiError;
use crate::server::Shared;

/// The wait a refused stream advises, in seconds.
const RETRY_AFTER_SECS: &str = "5";

/// Frames a stream holds unread before its writer waits.
const STREAM_FRAMES: usize = 64;

/// How often a woken stream looks for the stamps of the changes that woke it.
const SETTLE_TRIES: usize = 20;

/// The pause between two looks.
const SETTLE_PAUSE: std::time::Duration = std::time::Duration::from_millis(1);

/// A status with `retry-after`.
pub(crate) fn retry_status(mut status: Status) -> Status {
    if let Ok(value) = RETRY_AFTER_SECS.parse() {
        status.metadata_mut().insert("retry-after", value);
    }
    status
}

/// The gRPC status of an error of the interfaces.
pub(crate) fn status_of(error: &NodeApiError) -> Status {
    match error {
        NodeApiError::Unauthenticated { .. } => Status::unauthenticated(error.to_string()),
        NodeApiError::NotServing { .. } => retry_status(Status::unavailable(error.to_string())),
        NodeApiError::Invalid { .. } | NodeApiError::Body { .. } => {
            Status::invalid_argument(error.to_string())
        }
        NodeApiError::Unsupported { .. } => Status::failed_precondition(error.to_string()),
        _ => Status::internal(error.to_string()),
    }
}

/// Checks a stream's or call's credential and the node's phase.
pub(crate) fn admit<D: Driver + 'static, T>(
    shared: &Shared<D>,
    request: &Request<T>,
) -> Result<(), Status> {
    let value = request
        .metadata()
        .get("authorization")
        .and_then(|value| value.to_str().ok());
    shared
        .credentials
        .control_value(value)
        .map_err(|error| status_of(&error))?;
    if shared.engine.phase() == Phase::Inventory {
        return Err(retry_status(Status::unavailable(
            "the node is taking inventory",
        )));
    }
    Ok(())
}

/// A frame of a fact payload, deflated where that is worth it; a payload the frame bound cannot
/// carry is refused.
pub(crate) fn fact_frame(sequence: u64, payload: FactPayload) -> Result<facts::NodeFact, Status> {
    let compressed = compress(&payload).map_err(|error| Status::internal(error.to_string()))?;
    let payload = match (compressed, payload) {
        (Some(compressed), _) => facts::node_fact::Payload::Compressed(compressed),
        (None, FactPayload::Inventory(inventory)) => {
            facts::node_fact::Payload::Inventory(*inventory)
        }
        (None, FactPayload::State(report)) => facts::node_fact::Payload::State(*report),
        (None, FactPayload::Roster(delta)) => facts::node_fact::Payload::Roster(*delta),
    };
    let frame = facts::NodeFact {
        sequence,
        payload: Some(payload),
    };
    if prost::Message::encoded_len(&frame) > MAX_FRAME_BYTES {
        return Err(Status::resource_exhausted(
            "a fact over the frame bound of 4 MiB",
        ));
    }
    Ok(frame)
}

/// One open stream's place under the node's stream limit.
pub(crate) struct StreamPlace(Arc<AtomicUsize>);

impl StreamPlace {
    /// A place, where fewer than `limit` streams are open.
    pub(crate) fn take(open: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        let mut current = open.load(Ordering::SeqCst);
        loop {
            if current >= limit.max(1) {
                return None;
            }
            match open.compare_exchange(current, current + 1, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => return Some(StreamPlace(Arc::clone(open))),
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for StreamPlace {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Checks the sections a reader subscribes to: at least one, each known.
pub(crate) fn sections(sections: &[i32]) -> Result<Vec<i32>, Status> {
    if sections.is_empty() {
        return Err(Status::invalid_argument("a subscription names no section"));
    }
    for section in sections {
        match facts::StateSection::try_from(*section) {
            Ok(facts::StateSection::Unspecified) | Err(_) => {
                return Err(Status::invalid_argument(format!(
                    "a subscription names an unknown section {section}"
                )));
            }
            Ok(_) => {}
        }
    }
    Ok(sections.to_vec())
}

fn consumer_id(id: &str) -> Result<(), Status> {
    let valid = (1..=64).contains(&id.len())
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        });
    if valid {
        Ok(())
    } else {
        Err(Status::invalid_argument(
            "a consumer ID is 1 to 64 bytes of [a-z0-9._-]",
        ))
    }
}

/// The fact stream server.
pub struct FactStreamServer<D: Driver + 'static> {
    shared: Arc<Shared<D>>,
}

impl<D: Driver + 'static> FactStreamServer<D> {
    pub(crate) fn new(shared: Arc<Shared<D>>) -> Self {
        FactStreamServer { shared }
    }
}

impl<D: Driver + 'static> std::fmt::Debug for FactStreamServer<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FactStreamServer").finish_non_exhaustive()
    }
}

type FactStream = Pin<Box<ReceiverStream<Result<facts::NodeFact, Status>>>>;

#[tonic::async_trait]
impl<D: Driver + 'static> NodeFacts for FactStreamServer<D> {
    type SubscribeStream = FactStream;

    async fn subscribe(
        &self,
        request: Request<Streaming<facts::FactRequest>>,
    ) -> Result<Response<Self::SubscribeStream>, Status> {
        admit(&self.shared, &request)?;
        let Some(place) =
            StreamPlace::take(&self.shared.streams, self.shared.settings.fact_streams)
        else {
            return Err(retry_status(Status::resource_exhausted(
                "the node serves its most fact streams",
            )));
        };
        let mut inbound = request.into_inner();
        let first = tokio::time::timeout(self.shared.settings.opening_wait, inbound.message())
            .await
            .map_err(|_| Status::deadline_exceeded("no subscription arrived"))??;
        let Some(facts::FactRequest {
            body: Some(facts::fact_request::Body::Subscribe(subscribe)),
        }) = first
        else {
            return Err(Status::invalid_argument(
                "the stream does not open with a subscription",
            ));
        };
        if let Err(error) = FACT_PLANE.admit(subscribe.version.as_ref()) {
            return Err(retry_status(Status::failed_precondition(error.to_string())));
        }
        consumer_id(&subscribe.consumer_id)?;
        let sections = sections(&subscribe.sections)?;
        let (sender, receiver) = mpsc::channel(STREAM_FRAMES);
        let shared = Arc::clone(&self.shared);
        tokio::spawn(async move {
            let _place = place;
            if let Err(status) = serve(shared, sections, inbound, &sender).await {
                let _ = sender.send(Err(status)).await;
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(receiver))))
    }
}

/// One stream's writer state.
struct Writer<'a> {
    sender: &'a mpsc::Sender<Result<facts::NodeFact, Status>>,
    sequence: u64,
}

impl Writer<'_> {
    /// Sends a payload; `false` once the consumer went away.
    async fn send(&mut self, payload: FactPayload) -> Result<bool, Status> {
        self.sequence += 1;
        let frame = fact_frame(self.sequence, payload)?;
        Ok(self.sender.send(Ok(frame)).await.is_ok())
    }
}

async fn serve<D: Driver + 'static>(
    shared: Arc<Shared<D>>,
    sections: Vec<i32>,
    mut inbound: Streaming<facts::FactRequest>,
    sender: &mpsc::Sender<Result<facts::NodeFact, Status>>,
) -> Result<(), Status> {
    let own = shared.engine.identity().node_tag();
    let mut writer = Writer {
        sender,
        sequence: 0,
    };
    let mut ordinals = TenantOrdinals::default();
    let mut encoder = StateEncoder::new(sections);
    let mut cursor: Option<u64> = None;
    let mut states = shared.publisher.subscribe();
    let mut state = shared.state().await.map_err(|error| status_of(&error))?;
    let mut sent_inventory = None;
    let mut full = true;
    let mut report_now = true;
    loop {
        if report_now {
            if let Some(newer) = states.borrow_and_update().clone() {
                state = newer;
            }
            // An inventory that moved (the remote process started or stopped serving) goes
            // before the report.
            let revision = state.inventory.inventory_revision;
            if sent_inventory != Some(revision) {
                sent_inventory = Some(revision);
                let inventory = facts::NodeInventory::clone(&state.inventory);
                if !writer.send(FactPayload::inventory(inventory)).await? {
                    return Ok(());
                }
            }
            let report = encoder
                .report(&state.published, full, &mut ordinals)
                .map_err(|error| status_of(&error))?;
            full = false;
            if report.tenants_reset {
                restarted(FactPlane::Facts);
            }
            if !writer.send(FactPayload::state(report)).await? {
                return Ok(());
            }
        }
        shared
            .roster
            .advance(shared.engine.store().roster_cursor().0);
        if let Some(delta) = shared
            .roster
            .delta(cursor, own, &mut ordinals)
            .map_err(|error| status_of(&error))?
        {
            cursor = Some(delta.to_seq);
            if !writer.send(FactPayload::roster(delta)).await? {
                return Ok(());
            }
        }
        let changed = shared.roster.changed().notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        shared
            .roster
            .advance(shared.engine.store().roster_cursor().0);
        if shared.roster.newer_than(cursor) {
            report_now = false;
            continue;
        }
        tokio::select! {
            message = inbound.message() => match message? {
                Some(facts::FactRequest { body: Some(facts::fact_request::Body::Ack(_)) }) => {
                    shared.publish_now(false);
                    report_now = true;
                }
                Some(facts::FactRequest { body: Some(facts::fact_request::Body::Resync(_)) }) => {
                    shared.publish_now(false);
                    full = true;
                    report_now = true;
                }
                Some(facts::FactRequest { body: Some(facts::fact_request::Body::Subscribe(_)) }) => {
                    return Err(Status::invalid_argument("a second subscription"));
                }
                Some(facts::FactRequest { body: None }) => {
                    return Err(Status::invalid_argument("a request with no body"));
                }
                None => return Ok(()),
            },
            Ok(()) = states.changed() => {
                report_now = true;
            }
            () = &mut changed => {
                settle(&shared).await;
                report_now = false;
            }
            () = sender.closed() => return Ok(()),
        }
    }
}

/// Counts a stream whose dictionaries began again.
pub(crate) fn restarted(stream: FactPlane) {
    METRICS.stream_dictionary_restarts_total.with(stream).inc();
}

/// Waits a little for the changes just committed to be published: the store hands a change to
/// its observers before it publishes the change's stamp.
async fn settle<D: Driver + 'static>(shared: &Shared<D>) {
    for _ in 0..SETTLE_TRIES {
        shared
            .roster
            .advance(shared.engine.store().roster_cursor().0);
        if !shared.roster.has_pending() {
            return;
        }
        tokio::time::sleep(SETTLE_PAUSE).await;
    }
}

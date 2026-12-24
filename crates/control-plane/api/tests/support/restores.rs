//! The restores of a fake node, answered as a real one answers them: a restore is on record before
//! anything of it is fetched, `unknown` is said only of one the node never heard of, and a fence
//! is granted only where nothing is recorded.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models as internal;
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use serde_json::json;

use super::life::refusing;
use super::{FakeNode, refusal};

/// How a restore stands at its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    Restoring,
    Running,
    Failed,
}

/// What the node does with the next restore it is sent.
pub enum Next {
    /// Refuses it, before or after it is on record.
    Refuse { code: &'static str, on_record: bool },
    /// Takes it on, says that it does not know the end of it, and does not end it.
    Hold,
    /// Takes it on, and neither ends nor answers it.
    Mute,
    /// Ends it after this time, and answers then.
    Slow(Duration),
    /// Breaks the call off at once, and runs the restore after this time.
    Broken(Duration),
}

#[derive(Default)]
pub struct Restores {
    /// The latest restore of each sandbox: its tenancy, its operation and how it stands.
    attempts: Mutex<HashMap<String, (u64, agentrun_identity::Uuid, Stands)>>,
    /// The highest tenancy that each sandbox is refused at.
    fenced: Mutex<HashMap<String, u64>>,
    /// The creates that must not start.
    pub cancelled: Mutex<HashSet<String>>,
    pub next: Mutex<VecDeque<Next>>,
    /// The restores it was sent.
    pub sent: Mutex<Vec<internal::NodeRestoreRequest>>,
    /// The closures it holds for others, by their artifact.
    pub closures: Mutex<HashSet<String>>,
    /// The sandboxes whose rows are gone and whose samples it still keeps, with their tenants.
    pub samples: Mutex<HashMap<String, String>>,
    /// How it refuses the next closures it is told to hold: the code, and whether to ask again.
    pub no_closure: Mutex<VecDeque<(&'static str, bool)>>,
}

impl Restores {
    /// Puts a restore on record.
    pub fn put(&self, id: &str, tenancy: u64, operation: agentrun_identity::Uuid, stands: Stands) {
        let attempt = (tenancy, operation, stands);
        self.attempts.lock().insert(id.to_owned(), attempt);
    }

    /// How the restore of `id` at `tenancy` stands; none where the node never heard of it.
    pub fn stands(&self, id: &str, tenancy: u64) -> Option<Stands> {
        if let Some((at, _, stands)) = self.attempts.lock().get(id)
            && *at == tenancy
        {
            return Some(*stands);
        }
        let fenced = self.fenced.lock().get(id).is_some_and(|at| *at >= tenancy);
        fenced.then_some(Stands::Failed)
    }

    /// Whether a restore of `id` is under way.
    pub fn restoring(&self, id: &str) -> bool {
        let attempts = self.attempts.lock();
        attempts
            .get(id)
            .is_some_and(|(_, _, stands)| *stands == Stands::Restoring)
    }

    /// Ends a restore that still fetches: a kill came. Answers whether there was one.
    pub fn end_accepted(&self, id: &str) -> bool {
        match self.attempts.lock().get_mut(id) {
            Some((_, _, stands)) if *stands == Stands::Restoring => {
                *stands = Stands::Failed;
                true
            }
            _ => false,
        }
    }
}

/// The verbs of a checkpoint's closure: a node is told to hold one, and to let go of it.
pub async fn closure_verb(
    State(node): State<Arc<FakeNode>>,
    headers: HeaderMap,
    Path(segment): Path<String>,
    body: Bytes,
) -> Response {
    if !node.authorized(&headers) {
        return refusal(StatusCode::UNAUTHORIZED, "unauthenticated");
    }
    let restores = &node.restores;
    match segment.rsplit_once(':') {
        Some((artifact, "hold")) => {
            let hold: internal::NodeArtifactHoldRequest = serde_json::from_slice(&body).unwrap();
            assert_eq!(hold.held.artifact_id, artifact);
            if let Some((code, retryable)) = restores.no_closure.lock().pop_front() {
                return refusing(StatusCode::CONFLICT, code, retryable);
            }
            let already_held = !restores.closures.lock().insert(artifact.to_owned());
            Json(internal::NodeArtifactHoldResult {
                artifact_id: artifact.to_owned(),
                already_held,
                objects: 2,
                bytes: 8_192,
            })
            .into_response()
        }
        Some((artifact, "release")) => {
            let dropped = restores.closures.lock().remove(artifact);
            Json(json!({"artifact_id": artifact, "dropped": dropped})).into_response()
        }
        _ => refusal(StatusCode::NOT_FOUND, "not_found"),
    }
}

/// The verbs of a sandbox that are about its restores and its creates.
pub async fn verb(node: &Arc<FakeNode>, id: &str, verb: &str, body: &[u8]) -> Response {
    let restores = &node.restores;
    match verb {
        "restore" => {
            let request: internal::NodeRestoreRequest = serde_json::from_slice(body).unwrap();
            restore(node, id, &request).await
        }
        "restore-status" => {
            let asked: internal::NodeRestoreAttempt = serde_json::from_slice(body).unwrap();
            let state = match restores.stands(id, asked.tenancy.parse().unwrap()) {
                Some(Stands::Restoring) => "restoring",
                Some(Stands::Running) => "running",
                Some(Stands::Failed) => "failed",
                None => "unknown",
            };
            let ready = (state == "running").then(|| node.ready(&node.records.lock()[id]));
            Json(json!({"state": state, "ready": ready})).into_response()
        }
        "fence-restore" => {
            let fence: internal::NodeRestoreFence = serde_json::from_slice(body).unwrap();
            let tenancy = fence.tenancy.parse().unwrap();
            let outcome = match restores.stands(id, tenancy) {
                Some(Stands::Restoring) => "restoring",
                Some(Stands::Running) => "running",
                Some(Stands::Failed) => "failed",
                None => {
                    restores.fenced.lock().insert(id.to_owned(), tenancy);
                    "fenced"
                }
            };
            let ready = (outcome == "running").then(|| node.ready(&node.records.lock()[id]));
            Json(json!({"outcome": outcome, "ready": ready})).into_response()
        }
        "cancel-create" => {
            let held = node.records.lock().get(id).cloned();
            let ready = held.filter(|r| r.state != internal::NodeSandboxLifecycle::TerminalLocal);
            if ready.is_none() {
                restores.cancelled.lock().insert(id.to_owned());
            }
            let outcome = if ready.is_some() { "ready" } else { "ended" };
            Json(json!({"outcome": outcome, "sandbox": ready})).into_response()
        }
        _ => refusal(StatusCode::NOT_FOUND, "not_found"),
    }
}

async fn restore(
    node: &Arc<FakeNode>,
    id: &str,
    request: &internal::NodeRestoreRequest,
) -> Response {
    let tenancy: u64 = request.tenancy.parse().unwrap();
    let restores = &node.restores;
    restores.sent.lock().push(request.clone());
    match restores.stands(id, tenancy) {
        Some(Stands::Failed) => return refusing(StatusCode::CONFLICT, "attempt_cancelled", false),
        Some(Stands::Running) => {
            return Json(node.ready(&node.records.lock()[id])).into_response();
        }
        _ => {}
    }
    let next = restores.next.lock().pop_front();
    let taken = |stands| restores.put(id, tenancy, request.operation_id, stands);
    match next {
        Some(Next::Refuse { code, on_record }) => {
            if on_record {
                taken(Stands::Failed);
            }
            refusing(StatusCode::SERVICE_UNAVAILABLE, code, true)
        }
        Some(Next::Hold) => {
            taken(Stands::Restoring);
            unknown_end()
        }
        Some(Next::Mute) => {
            taken(Stands::Restoring);
            std::future::pending().await
        }
        Some(Next::Slow(time)) => {
            taken(Stands::Restoring);
            tokio::time::sleep(time).await;
            finish(node, id, request)
        }
        Some(Next::Broken(time)) => {
            taken(Stands::Restoring);
            let (node, id, request) = (Arc::clone(node), id.to_owned(), request.clone());
            tokio::spawn(async move {
                tokio::time::sleep(time).await;
                finish(&node, &id, &request);
            });
            unknown_end()
        }
        None => {
            taken(Stands::Restoring);
            finish(node, id, request)
        }
    }
}

fn unknown_end() -> Response {
    refusing(
        StatusCode::SERVICE_UNAVAILABLE,
        "operation_outcome_ambiguous",
        true,
    )
}

/// The restore ends in a run, unless it was refused or killed meanwhile.
fn finish(node: &FakeNode, id: &str, request: &internal::NodeRestoreRequest) -> Response {
    let tenancy: u64 = request.tenancy.parse().unwrap();
    if node.restores.stands(id, tenancy) != Some(Stands::Restoring) {
        return refusing(StatusCode::CONFLICT, "attempt_cancelled", false);
    }
    let record = restored(node, id, request);
    if let Some(migration) = request.inbound_hold {
        node.inbound.lock().remove(&migration);
    }
    node.hold(record.clone());
    (node.restores).put(id, tenancy, request.operation_id, Stands::Running);
    Json(node.ready(&record)).into_response()
}

/// The record of the run that `request` restored.
fn restored(
    node: &FakeNode,
    id: &str,
    request: &internal::NodeRestoreRequest,
) -> internal::NodeSandboxRecord {
    let mut record = node.record(&id.parse().unwrap());
    record.tenancy.clone_from(&request.tenancy);
    record.execution_id = Some(request.execution_id);
    record.resources = request.restore_spec.resources.clone();
    record.expires_at = request.expires_at;
    record.replica_period_secs = request.replica_period_secs;
    record
}

//! Wakes: the resumes that the network process asks for when a request meets a paused sandbox.
//!
//! A wake starts a guest, so it waits for a place of the start lane behind the creates and the
//! resumes that came before it, and holds no thread while it waits. A burst of traffic to many
//! paused sandboxes is refused past a bound, with a time to ask again, instead of making every
//! start of the node wait behind it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_error::ErrorExt as _;
use agentrun_identity::{ExecutionId, OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::net::v1::resumed::Outcome;
use agentrun_vmm_driver::Driver;

use crate::engine::{Engine, LaneKind};
use crate::entry::Mutation;
use crate::error::EngineError;
use crate::subsystems::ResumeAnswer;

/// The wakes that wait or run at once for each place of the start lane.
pub const WAKES_FOR_A_PLACE: usize = 4;
/// The longest wait that a refused wake is told, in seconds. A start takes about one.
const LONGEST_WAIT_SECS: usize = 10;

/// One wake counted among those that wait or run, until this goes.
struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// How the control process answers the network process's resume asks, on `runtime`.
pub fn answer_wakes<D: Driver + 'static>(
    engine: Engine<D>,
    runtime: tokio::runtime::Handle,
) -> ResumeAnswer {
    let places = engine.lanes().lane(LaneKind::Starts).bound();
    let under_way = Arc::new(AtomicUsize::new(0));
    Arc::new(move |ask, reply| {
        let before = under_way.fetch_add(1, Ordering::Relaxed);
        let counted = Counted(Arc::clone(&under_way));
        if before >= places.saturating_mul(WAKES_FOR_A_PLACE) {
            let secs = (before / places).clamp(1, LONGEST_WAIT_SECS);
            let ms = u64::try_from(secs * 1_000).unwrap_or(u64::MAX);
            reply.send(refused("too many paused sandboxes wake at once", Some(ms)));
            return;
        }
        let engine = engine.clone();
        runtime.spawn(async move {
            let of_lane = engine.clone();
            let ran = of_lane
                .lanes()
                .run(LaneKind::Starts, move || {
                    let _counted = counted;
                    wake(&engine, &ask)
                })
                .await;
            reply.send(ran.unwrap_or_else(|error| {
                tracing::warn!(%error, "a wake did not run");
                refused("the resume did not run", None)
            }));
        });
    })
}

/// Runs the traffic resume of the paused run that a request found, under the operation derived
/// from it: every request of one pause joins one resume.
fn wake<D: Driver + 'static>(engine: &Engine<D>, ask: &wire::Resume) -> Outcome {
    let Ok(sandbox) = SandboxId::parse(&ask.sandbox_id) else {
        return refused("the ask names no sandbox", None);
    };
    let Ok(bytes) = <[u8; 16]>::try_from(ask.paused_execution_id.as_slice()) else {
        return refused("the ask names no paused run", None);
    };
    let execution = ExecutionId::from_uuid(Uuid::from_bytes(bytes));
    let operation = OperationId::traffic_resume(sandbox, ask.paused_tenancy, execution);
    let mutation = Mutation {
        operation_id: operation,
        digest: SemanticDigest::of_bytes(operation.uuid().as_bytes()),
        run: Some(execution),
    };
    match engine.wake(sandbox, mutation) {
        Ok(view) => Outcome::Resumed(wire::ResumedTo {
            tenancy: view.entry().record.tenancy.0,
            execution_id: view
                .execution_id()
                .map(|execution| execution.uuid().as_bytes().to_vec())
                .unwrap_or_default(),
        }),
        Err(error @ (EngineError::OnlyExplicit { .. } | EngineError::Archived { .. })) => {
            tracing::debug!(ask = ask.ask, %sandbox, %error, "traffic does not wake the sandbox");
            Outcome::Refused(wire::ResumeRefused {
                reason: "only an explicit resume resumes the sandbox".to_owned(),
                retry_after_ms: None,
                explicit_resume_required: true,
            })
        }
        Err(error) => {
            // Its text may name what is the host's own: this log alone has it.
            tracing::info!(ask = ask.ask, %sandbox, %error, "a wake was refused");
            let after = error.retry_after();
            let ms = after.map(|after| u64::try_from(after.as_millis()).unwrap_or(u64::MAX));
            refused("the resume was refused", ms)
        }
    }
}

fn refused(reason: &str, retry_after_ms: Option<u64>) -> Outcome {
    Outcome::Refused(wire::ResumeRefused {
        reason: reason.to_owned(),
        retry_after_ms,
        explicit_resume_required: false,
    })
}

#[cfg(test)]
#[path = "wakes.test.rs"]
mod tests;

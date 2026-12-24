//! What one reconcile of a resource does, over the public API and the Kubernetes API behind
//! traits.
//!
//! | Rule | Behavior |
//! |---|---|
//! | Identity | Each sandbox carries the label `agentrun.io/operator-key` (`k8s:{uid}:1`, a replica adds its index). The status says when a create was sent and which sandbox it made, so the cell is asked for the label only where that is open |
//! | Absence | "No such sandbox" follows only from a list that every node answered. Without one nothing is made and nothing is ended |
//! | More than asked | The surplus is ended: the operator never waits for a person to do it |
//! | Finalizer | It is there before the first create, and goes when a whole list is empty |
//! | Immutability | After a create only `pause` of a `Sandbox`, and `replicas` and `shardSize` of a `SandboxBatch`, may change |

mod batch;
mod lookup;
mod pass;
mod sandbox;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models::{
    BootSource, CreateSandboxRequest, CreateSource, RestoreFrom, RestoreSource, SandboxState,
    SnapshotRestore, boot_source, restore_source, snapshot_restore,
};
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use k8s_openapi::jiff::Timestamp;
use tokio::sync::Semaphore;

use crate::api::{ApiResult, SandboxApi};
use crate::crd::{OPERATOR_BATCH_LABEL, OPERATOR_KEY_LABEL};

pub use batch::{next_shard, replica_index};
pub use lookup::{LIST_PAGES, LIST_TIME, complete};
pub use pass::{Owned, Place, Reason, Truth, Writer, set_condition};

/// Between two looks at a resource that is as asked.
pub const STABLE: Duration = Duration::from_secs(60);

/// Between two looks at a resource that changes.
pub const CHANGING: Duration = Duration::from_secs(5);

/// The next look where this pass found work for another at once.
pub const SOON: Duration = Duration::from_secs(1);

/// Between two looks at a sandbox that ended: it does not come back.
pub const GONE: Duration = Duration::from_secs(600);

/// What a create may need beyond its call before a list shows its sandbox.
const SETTLE_MARGIN: Duration = Duration::from_secs(30);

/// The creates on their way at once: of a batch, and of all the resources of the operator.
pub const BATCH_CREATES: usize = 16;
const ALL_CREATES: usize = 64;

/// The kills on their way at once of one resource.
const KILLS: usize = 16;

/// How one pass ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The resource is as asked, or stays as it is until someone acts.
    Settled,
    /// Something changes: look again after this long.
    Changing(Duration),
    /// Something was refused: try again after this long.
    Refused(Duration),
    /// What the resource has could not be learned: ask again after this long.
    Unknown(Duration),
    /// Its sandbox ended.
    Ended,
    /// The resource is let go.
    Released,
}

impl Outcome {
    /// When to look again; a released resource never.
    pub fn wait(self) -> Option<Duration> {
        match self {
            Outcome::Settled => Some(STABLE),
            Outcome::Changing(wait) | Outcome::Refused(wait) | Outcome::Unknown(wait) => Some(wait),
            Outcome::Ended => Some(GONE),
            Outcome::Released => None,
        }
    }
}

/// The time of day, which the tests set.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// The operator: the two APIs and what its resources share.
pub struct Operator<A, W> {
    api: A,
    writer: W,
    clock: Clock,
    creates: Semaphore,
    /// After this long a create whose answer was lost shows in a list, or made nothing.
    unsettled_for: Duration,
}

impl<A, W: std::fmt::Debug> std::fmt::Debug for Operator<A, W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Operator")
            .field("writer", &self.writer)
            .field("unsettled_for", &self.unsettled_for)
            .finish_non_exhaustive()
    }
}

impl<A: SandboxApi, W: Writer> Operator<A, W> {
    /// An operator whose creates wait `call_timeout` at most.
    pub fn new(api: A, writer: W, call_timeout: Duration, clock: Clock) -> Self {
        Operator {
            api,
            writer,
            clock,
            creates: Semaphore::new(ALL_CREATES),
            unsettled_for: call_timeout + SETTLE_MARGIN,
        }
    }

    fn now(&self) -> Timestamp {
        (self.clock)()
    }

    /// How long a create sent at `sent` may still show in no list; `None` once it would.
    fn unsettled_for(&self, sent: Option<&str>) -> Option<Duration> {
        let sent: Timestamp = sent?.parse().ok()?;
        let since = self.now().duration_since(sent).as_secs_f64();
        let window = self.unsettled_for.as_secs_f64();
        // A time far ahead is no time of this operator's: a clock was set back since.
        (since.abs() < window).then(|| Duration::from_secs_f64((window - since).min(window)))
    }

    async fn end_one(&self, (id, key): (String, String)) -> ApiResult<()> {
        self.api.kill(&id, &key).await
    }

    /// Ends sandboxes, each named with its key, [`KILLS`] at once. One that is not there is ended.
    /// The first refusal is answered, once every call that was sent has ended.
    async fn end_all(&self, doomed: Vec<(String, String)>) -> ApiResult<()> {
        let mut waiting = doomed.into_iter();
        let mut sent = FuturesUnordered::new();
        let mut first = Ok(());
        loop {
            while first.is_ok()
                && sent.len() < KILLS
                && let Some(next) = waiting.next()
            {
                sent.push(self.end_one(next));
            }
            match sent.next().await {
                None => return first,
                Some(Err(error)) if first.is_ok() && !error.absent() => first = Err(error),
                Some(_) => {}
            }
        }
    }
}

/// Whether nobody asked for a change of this state: the sandbox stays in it by itself.
fn rests(state: SandboxState) -> bool {
    matches!(
        state,
        SandboxState::Running | SandboxState::Paused | SandboxState::Quarantined
    )
}

/// The label that `labels` may not set, where they do: by it a sandbox belongs to a resource.
fn reserved(labels: &BTreeMap<String, String>) -> Option<&'static str> {
    [OPERATOR_KEY_LABEL, OPERATOR_BATCH_LABEL]
        .into_iter()
        .find(|label| labels.contains_key(*label))
}

/// The create of a resource's sandbox, labelled with its operator key.
pub fn create_request(
    template: &str,
    from_snapshot: Option<&str>,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
    labels: &BTreeMap<String, String>,
    key: &str,
    batch: Option<&str>,
) -> CreateSandboxRequest {
    let source = match from_snapshot {
        Some(snapshot) => CreateSource::RestoreSource(RestoreSource {
            kind: restore_source::Kind::Restore,
            from: RestoreFrom::SnapshotRestore(SnapshotRestore {
                kind: snapshot_restore::Kind::Snapshot,
                snapshot: snapshot.to_owned(),
            }),
            template: template.to_owned(),
            remote_memory: None,
            root: None,
        }),
        None => CreateSource::BootSource(BootSource {
            kind: boot_source::Kind::Boot,
            template: template.to_owned(),
            vcpus,
            mem_mib,
            vcpus_resize: None,
            mem_resize: None,
        }),
    };
    let own = [
        Some((OPERATOR_KEY_LABEL, key)),
        batch.map(|b| (OPERATOR_BATCH_LABEL, b)),
    ];
    let own = own.into_iter().flatten();
    CreateSandboxRequest {
        source,
        labels: Some(
            labels
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .chain(own)
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        ),
        ..CreateSandboxRequest::default()
    }
}

#[cfg(test)]
#[path = "testkit.test.rs"]
mod testkit;

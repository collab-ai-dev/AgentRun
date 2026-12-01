//! An operation lease: it fences every side effect of one pass. The pass renews it every third of
//! its TTL beside its work and sends nothing more once a renewal fails or the last renewal's TTL
//! runs out by this process's monotonic clock; the store refuses a write after the lease passed.

use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{OperationLease, OperationLeaseRequest};
use parking_lot::Mutex;
use tokio::task::JoinHandle;

use crate::clock::Clock;
use crate::error::{LeaseLostSnafu, Result};
use crate::store::StoreApi;

#[derive(Debug)]
struct State {
    until: Duration,
    lost: bool,
}

/// A held operation lease, renewed in the background until dropped.
pub struct Lease {
    operation_id: agentrun_identity::Uuid,
    holder: String,
    fence: u64,
    state: Arc<Mutex<State>>,
    clock: Arc<dyn Clock>,
    renewer: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Lease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lease")
            .field("operation_id", &self.operation_id)
            .field("holder", &self.holder)
            .field("fence", &self.fence)
            .finish_non_exhaustive()
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(task) = self.renewer.take() {
            task.abort();
        }
    }
}

/// What an acquisition found.
#[derive(Debug)]
pub enum Acquired {
    /// This pass holds the lease.
    Held(Lease),
    /// Another pass holds it.
    Elsewhere,
}

fn kept(clock: &dyn Clock, sent: Duration, answer: &OperationLease, ttl: Duration) -> Duration {
    let remaining = answer.lease_until.saturating_sub(clock.now_ms()).max(0);
    let remaining = Duration::from_millis(u64::try_from(remaining).unwrap_or(0));
    sent + remaining.min(ttl)
}

impl Lease {
    /// Acquires the lease of `operation_id` for `holder`, renewing it every third of `ttl` in a
    /// task of its own.
    pub async fn acquire<S: StoreApi + Clone>(
        store: &S,
        clock: Arc<dyn Clock>,
        operation_id: agentrun_identity::Uuid,
        holder: &str,
        ttl: Duration,
    ) -> Result<Acquired> {
        let request = OperationLeaseRequest {
            holder: holder.to_owned(),
            ttl_secs: ttl.as_secs().max(1),
        };
        let sent = clock.monotonic();
        let answer = store
            .lease_operation(operation_id, &request)
            .await
            .map_err(|source| crate::error::AdminError::Call {
                what: "lease an operation",
                source,
                location: snafu::location!(),
            })?;
        if answer.holder != holder {
            return Ok(Acquired::Elsewhere);
        }
        let state = Arc::new(Mutex::new(State {
            until: kept(&*clock, sent, &answer, ttl),
            lost: false,
        }));
        let renewer = tokio::spawn(renew(
            store.clone(),
            Arc::clone(&clock),
            operation_id,
            request,
            ttl,
            answer.fence,
            Arc::clone(&state),
        ));
        Ok(Acquired::Held(Lease {
            operation_id,
            holder: holder.to_owned(),
            fence: answer.fence,
            state,
            clock,
            renewer: Some(renewer),
        }))
    }

    /// A lease held without a renewer, for a pass's decisions in tests.
    pub fn fixed(
        operation_id: agentrun_identity::Uuid,
        holder: &str,
        fence: u64,
        until: Duration,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Lease {
            operation_id,
            holder: holder.to_owned(),
            fence,
            state: Arc::new(Mutex::new(State { until, lost: false })),
            clock,
            renewer: None,
        }
    }

    /// The operation.
    pub fn operation_id(&self) -> agentrun_identity::Uuid {
        self.operation_id
    }

    /// The holder the pass writes under.
    pub fn holder(&self) -> &str {
        &self.holder
    }

    /// The lease's fence.
    pub fn fence(&self) -> u64 {
        self.fence
    }

    /// Whether the lease still fences a side effect.
    pub fn valid(&self) -> bool {
        let s = self.state.lock();
        !s.lost && s.until > self.clock.monotonic()
    }

    /// Fails once the lease no longer fences a side effect.
    pub fn check(&self) -> Result<()> {
        if self.valid() {
            Ok(())
        } else {
            LeaseLostSnafu {
                operation_id: self.operation_id,
            }
            .fail()
        }
    }

    /// Marks the lease lost (a write was refused as not holding it).
    pub fn lose(&self) {
        self.state.lock().lost = true;
    }
}

async fn renew<S: StoreApi>(
    store: S,
    clock: Arc<dyn Clock>,
    operation_id: agentrun_identity::Uuid,
    request: OperationLeaseRequest,
    ttl: Duration,
    fence: u64,
    state: Arc<Mutex<State>>,
) {
    let period = ttl / 3;
    loop {
        tokio::time::sleep(period).await;
        let sent = clock.monotonic();
        match store.lease_operation(operation_id, &request).await {
            Ok(answer) if answer.holder == request.holder && answer.fence == fence => {
                let mut s = state.lock();
                s.until = s.until.max(kept(&*clock, sent, &answer, ttl));
            }
            Ok(_) => {
                state.lock().lost = true;
                return;
            }
            Err(error) => {
                // A failed renewal sends nothing more: the pass ends at its next check.
                tracing::debug!(%operation_id, error = %error, "an operation lease renewal failed");
                state.lock().lost = true;
                return;
            }
        }
    }
}

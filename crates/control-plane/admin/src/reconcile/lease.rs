//! An operation lease: it fences every side effect of one pass. The pass renews it every third of
//! its TTL beside its work.
//!
//! | State | A new side effect | The write of a finished result |
//! |---|---|---|
//! | Held: the last renewal's TTL runs | Yes | Yes |
//! | Uncertain: a renewal got no answer, or the TTL ran out, and nobody else was seen | No | Yes: the store checks the holder and the fence |
//! | Lost: the store named another holder or fence, or refused a write | No | No |
//!
//! The holder counts from the moment that it sent the request, on its monotonic clock, for the
//! TTL that it asked for. The store adds the TTL when the request arrives, so its lease ends no
//! earlier, and no clock of another host is compared.

use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{OperationLease, OperationLeaseRequest};
use parking_lot::Mutex;
use tokio::task::JoinHandle;

use crate::clock::Clock;
use crate::error::{LeaseLostSnafu, Result};
use crate::store::StoreApi;

/// The waits before a renewal is sent again that got no answer; the last one repeats.
const RENEW_AGAIN: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

#[derive(Debug)]
struct State {
    until: Duration,
    /// The last renewal got no answer.
    unanswered: bool,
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
    /// Another pass holds it, for about this long.
    Elsewhere(Duration),
}

/// How long another holder's lease runs, by the wall clocks: between a second and `ttl`, so a
/// clock that differs costs one question too early or a few seconds.
fn elsewhere(clock: &dyn Clock, answer: &OperationLease, ttl: Duration) -> Duration {
    let left = answer.lease_until.saturating_sub(clock.now_ms());
    let left = Duration::from_millis(u64::try_from(left).unwrap_or(0));
    left.min(ttl).max(Duration::from_secs(1))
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
        if !answer.granted {
            return Ok(Acquired::Elsewhere(elsewhere(&*clock, &answer, ttl)));
        }
        let state = Arc::new(Mutex::new(State {
            until: sent + ttl,
            unanswered: false,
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
            state: Arc::new(Mutex::new(State {
                until,
                unanswered: false,
                lost: false,
            })),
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

    /// Whether the lease fences a new side effect.
    pub fn valid(&self) -> bool {
        let s = self.state.lock();
        !s.lost && !s.unanswered && s.until > self.clock.monotonic()
    }

    /// Whether the store may still take the pass's results: nobody else was seen to hold the
    /// lease. The store decides.
    pub fn writable(&self) -> bool {
        !self.state.lock().lost
    }

    /// Fails once the lease no longer fences a side effect.
    pub fn check(&self) -> Result<()> {
        self.ensure(self.valid())
    }

    /// Fails once the store cannot take the pass's results any more.
    pub fn check_write(&self) -> Result<()> {
        self.ensure(self.writable())
    }

    fn ensure(&self, held: bool) -> Result<()> {
        if held {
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
    let mut failures = 0usize;
    loop {
        let wait = match failures.checked_sub(1) {
            None => ttl / 3,
            Some(n) => RENEW_AGAIN[n.min(RENEW_AGAIN.len() - 1)],
        };
        tokio::time::sleep(wait).await;
        let sent = clock.monotonic();
        match store.lease_operation(operation_id, &request).await {
            Ok(answer) if answer.granted && answer.fence == fence => {
                failures = 0;
                let mut s = state.lock();
                s.until = s.until.max(sent + ttl);
                s.unanswered = false;
            }
            Ok(_) => {
                state.lock().lost = true;
                return;
            }
            Err(error) if error.is_final() => {
                tracing::debug!(%operation_id, error = %error, "an operation lease renewal was refused");
                state.lock().lost = true;
                return;
            }
            Err(error) => {
                // Nothing new is sent, and what was sent can still be written down: the store
                // holds the lease until its TTL runs out.
                tracing::debug!(%operation_id, error = %error, "an operation lease renewal got no answer");
                failures += 1;
                state.lock().unanswered = true;
            }
        }
    }
}

#[cfg(test)]
#[path = "lease.test.rs"]
mod tests;

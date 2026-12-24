//! How many API server replicas share the tenants' request budgets.
//!
//! Each replica says every [`BEAT`] in the derived state that it lives, and counts the replicas
//! that said so within [`ALIVE`]. Two counts in a row that agree replace the number of the
//! configuration, so that neither a replica that starts nor a store that restarted without its
//! data moves a budget. With the store away the last count stays; before the first one, and
//! without a shared store, the configured number divides. No request waits for any of it.

use std::time::Duration;

use agentrun_metrics::LabelSet;
use parking_lot::Mutex;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::config::REPLICAS_MAX;
use crate::derived::Derived;
use crate::metrics::REPLICA_METRICS;
use crate::rate::TenantRate;

/// How often a replica says that it lives.
pub const BEAT: Duration = Duration::from_secs(5);

/// How long a replica counts after it last said so.
pub const ALIVE: Duration = Duration::from_secs(20);

/// How often a configured number that is not the count is reported.
const WARN_EVERY: Duration = Duration::from_secs(3_600);

/// Where a number of replicas comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "source")]
pub enum ReplicaSource {
    /// The configuration states it.
    Configured,
    /// The replicas counted each other.
    Observed,
}

#[derive(Debug)]
struct Count {
    configured: u32,
    /// The last count that two reads in a row agreed on.
    observed: Option<u32>,
    /// The last read.
    read: Option<u32>,
    warned: Option<Instant>,
}

/// The number of replicas, as one of them knows it.
#[derive(Debug)]
pub struct ReplicaCount {
    count: Mutex<Count>,
}

impl ReplicaCount {
    /// The configured number, until the replicas counted each other.
    pub fn new(configured: u32) -> Self {
        let count = ReplicaCount {
            count: Mutex::new(Count {
                configured,
                observed: None,
                read: None,
                warned: None,
            }),
        };
        count.configure(configured);
        count
    }

    /// What a budget is divided by.
    pub fn now(&self) -> u32 {
        let count = self.count.lock();
        count.observed.unwrap_or(count.configured)
    }

    /// Takes the number a configuration states.
    pub fn configure(&self, configured: u32) {
        self.count.lock().configured = configured;
        REPLICA_METRICS
            .replicas
            .with(ReplicaSource::Configured)
            .set(i64::from(configured));
    }

    /// Takes one count of the replicas that live.
    fn read(&self, alive: u32) {
        let alive = alive.clamp(1, REPLICAS_MAX);
        let mut count = self.count.lock();
        if count.read.replace(alive) != Some(alive) {
            return;
        }
        if count.observed != Some(alive) {
            tracing::info!(
                replicas = alive,
                before = count.observed.unwrap_or(count.configured),
                "the replicas counted each other: each holds that share of a tenant's budgets"
            );
            count.observed = Some(alive);
            REPLICA_METRICS
                .replicas
                .with(ReplicaSource::Observed)
                .set(i64::from(alive));
        }
        if alive != count.configured
            && count
                .warned
                .is_none_or(|warned| warned.elapsed() >= WARN_EVERY)
        {
            count.warned = Some(Instant::now());
            tracing::warn!(
                configured = count.configured,
                observed = alive,
                "placement.replicas is not the number of replicas that run: a replica that starts \
                 while Redis is away grants another share of each budget"
            );
        }
    }

    /// Says that `replica` lives, and divides the budgets of `rate` by the replicas that do.
    pub async fn beat(&self, replica: &str, derived: &Derived, rate: &TenantRate) {
        match derived.beat(replica, true, ALIVE).await {
            Ok(alive) => self.read(alive),
            Err(error) => tracing::debug!(error = %error, "the replicas were not counted"),
        }
        rate.divide(self.now());
    }

    /// Beats until `stopping`, and then says that the replica leaves. It never ends.
    pub async fn follow(
        &self,
        replica: &str,
        derived: &Derived,
        rate: &TenantRate,
        stopping: &CancellationToken,
    ) {
        if derived.is_shared() {
            let beats = async {
                loop {
                    self.beat(replica, derived, rate).await;
                    tokio::time::sleep(BEAT).await;
                }
            };
            stopping.run_until_cancelled(beats).await;
            if let Err(error) = derived.beat(replica, false, ALIVE).await {
                tracing::debug!(error = %error, "the other replicas count this one a while longer");
            }
        }
        std::future::pending().await
    }
}

#[cfg(test)]
#[path = "replicas.test.rs"]
mod tests;

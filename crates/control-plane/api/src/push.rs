//! The replica's duty to bring the store to its configuration.
//!
//! A replica installs what its file says at once, whatever the store does, and owes the store the
//! policies of that file until it has taken them. [`PolicyPush`] holds what is wanted and what is
//! settled, and one task sends the difference: a push the store did not answer is tried again with
//! a growing pause, one a retry cannot change is reported and dropped, and a newer configuration
//! replaces what is left of the older one.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::ErrorExt;
use agentrun_identity::TenantId;
use agentrun_internal_api::models::{InternalErrorCode, TenantPolicy};
use parking_lot::Mutex;
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::clock::Clock;
use crate::error::{ApiError, Peer, Result};
use crate::metrics::{API_EVENTS, ApiEvent, REPLICA_METRICS};
use crate::policy::PolicyHolder;
use crate::store::StoreClient;

/// Calls to the store that run at once for a configuration's tenants.
pub const AT_ONCE: usize = 16;

/// The first pause after a push the store did not take, and the longest.
const PAUSES: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));

/// A tenant's policy as the configuration states it.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    /// The tenant's configured name.
    pub name: String,
    /// The policy; when it is written is the store's to say.
    pub policy: TenantPolicy,
}

#[derive(Debug, Default)]
struct Duty {
    wanted: BTreeMap<TenantId, Wanted>,
    /// What the store last took, or refused for good.
    settled: BTreeMap<TenantId, TenantPolicy>,
}

impl Duty {
    fn left(&self) -> Vec<(TenantId, Wanted)> {
        self.wanted
            .iter()
            .filter(|(tenant, wanted)| {
                self.settled
                    .get(tenant)
                    .is_none_or(|settled| !same(settled, &wanted.policy))
            })
            .map(|(tenant, wanted)| (*tenant, wanted.clone()))
            .collect()
    }
}

/// Whether two policies say the same, whenever they were written.
fn same(a: &TenantPolicy, b: &TenantPolicy) -> bool {
    let mut a = a.clone();
    a.updated_at = b.updated_at;
    a == *b
}

/// Why `wanted` cannot replace `held`: it would take a decision of a later epoch, or a later
/// revision of the operator's settings, back. The store refuses the same; a reload asks first, so
/// that it changes nothing.
pub fn goes_back(held: &TenantPolicy, wanted: &TenantPolicy) -> Option<String> {
    if wanted.auth_epoch < held.auth_epoch {
        return Some(format!(
            "auth_epoch goes back from {} to {}",
            held.auth_epoch, wanted.auth_epoch
        ));
    }
    if wanted.auth_epoch > held.auth_epoch {
        return None;
    }
    if wanted.revoked != held.revoked || wanted.network_ceiling != held.network_ceiling {
        return Some(format!(
            "a change of revoked or of network_ceiling needs an auth_epoch above {}",
            held.auth_epoch
        ));
    }
    let held = held.config_revision?;
    match wanted.config_revision {
        Some(wanted) if wanted >= held => None,
        wanted => Some(format!(
            "config_revision goes back from {held} to {}",
            wanted.unwrap_or(0)
        )),
    }
}

/// Runs `run` for each of `items`, at most `at_once` at a time, and answers what each answered.
pub async fn each<T, R, F>(items: Vec<T>, at_once: usize, run: impl Fn(T) -> F) -> Vec<R>
where
    R: Send + 'static,
    F: Future<Output = R> + Send + 'static,
{
    let mut results = Vec::with_capacity(items.len());
    let mut running = JoinSet::new();
    for item in items {
        if running.len() >= at_once.max(1)
            && let Some(Ok(result)) = running.join_next().await
        {
            results.push(result);
        }
        running.spawn(run(item));
    }
    while let Some(ended) = running.join_next().await {
        if let Ok(result) = ended {
            results.push(result);
        }
    }
    results
}

/// What became of one push.
enum Pushed {
    /// The store holds the policy.
    Taken,
    /// The store refuses it, and would again.
    Refused(ApiError),
    /// The store did not say: it is asked again.
    Unanswered(ApiError),
}

/// Whether a refusal stands however often the same policy is sent.
fn stands(error: &ApiError) -> bool {
    matches!(
        error,
        ApiError::Answered {
            code: InternalErrorCode::AuthEpochConflict
                | InternalErrorCode::InvalidRequest
                | InternalErrorCode::LifecycleConflict
                | InternalErrorCode::UnsupportedCombination,
            ..
        }
    )
}

/// The policies a replica owes the store.
#[derive(Debug)]
pub struct PolicyPush {
    store: Arc<StoreClient>,
    policies: Arc<PolicyHolder>,
    clock: Arc<dyn Clock>,
    duty: Mutex<Duty>,
    changed: Notify,
}

impl PolicyPush {
    /// Nothing owed yet.
    pub fn new(
        store: Arc<StoreClient>,
        policies: Arc<PolicyHolder>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        PolicyPush {
            store,
            policies,
            clock,
            duty: Mutex::new(Duty::default()),
            changed: Notify::new(),
        }
    }

    /// Owes the store `wanted` from now on, in place of what was owed before. Asks the store
    /// nothing.
    pub fn want(&self, wanted: BTreeMap<TenantId, Wanted>) {
        let left = {
            let mut duty = self.duty.lock();
            duty.settled.retain(|tenant, _| wanted.contains_key(tenant));
            duty.wanted = wanted;
            duty.left().len()
        };
        self.note(left);
        self.changed.notify_one();
    }

    /// The tenants whose policy the store has neither taken nor refused.
    pub fn unpushed(&self) -> Vec<String> {
        let duty = self.duty.lock();
        duty.left().into_iter().map(|(_, w)| w.name).collect()
    }

    /// The tenants whose file is older than the store: the file's epoch is below the policy's.
    fn stale(&self) -> usize {
        let Some(view) = self.policies.view() else {
            return 0;
        };
        let duty = self.duty.lock();
        duty.wanted
            .iter()
            .filter(|(tenant, wanted)| {
                view.get(**tenant)
                    .is_some_and(|held| held.auth_epoch > wanted.policy.auth_epoch)
            })
            .count()
    }

    fn note(&self, left: usize) {
        REPLICA_METRICS
            .policies_unpushed
            .set(i64::try_from(left).unwrap_or(i64::MAX));
        REPLICA_METRICS
            .policies_stale
            .set(i64::try_from(self.stale()).unwrap_or(i64::MAX));
    }

    fn settle(&self, tenant: TenantId, policy: TenantPolicy) {
        self.duty.lock().settled.insert(tenant, policy);
    }

    /// Reads the policy snapshot where the store has a newer one than the replica holds, and
    /// installs it. What another feed epoch answers is another history of the store: a backup of
    /// it, or another database. What the one before took says nothing of this one, so every policy
    /// is owed again.
    pub async fn refresh(&self) -> Result<bool> {
        let held = self.policies.mark();
        match self.store.policy_snapshot(held.as_ref()).await? {
            Some(snapshot) => {
                let other = held.is_some_and(|held| held.epoch != snapshot.epoch);
                let installed = self.policies.install(snapshot);
                if other && installed {
                    tracing::warn!(
                        "the store answers from another history: every policy is compared again"
                    );
                    self.duty.lock().settled.clear();
                    self.changed.notify_one();
                }
                Ok(installed)
            }
            None => {
                self.policies.vouched_ago(Duration::ZERO);
                Ok(false)
            }
        }
    }

    /// Sends each owed policy once and answers how many are left. What the store holds already is
    /// settled by reading it, so a replica that starts with the file its cell runs writes nothing.
    pub async fn round(&self) -> Result<usize> {
        let left = self.duty.lock().left();
        if left.is_empty() {
            self.note(0);
            return Ok(0);
        }
        self.refresh().await?;
        let view = self.policies.view();
        let mut to_send = Vec::new();
        for (tenant, wanted) in left {
            match view.as_ref().and_then(|view| view.get(tenant)) {
                Some(held) if same(held, &wanted.policy) => self.settle(tenant, wanted.policy),
                _ => to_send.push((tenant, wanted)),
            }
        }
        let wrote = !to_send.is_empty();
        let now = i64::try_from(self.clock.unix_ms()).unwrap_or(i64::MAX);
        let ended = each(to_send, AT_ONCE, |(tenant, wanted)| {
            let store = Arc::clone(&self.store);
            async move {
                let mut policy = wanted.policy.clone();
                policy.updated_at = now;
                let pushed = push_one(&store, &wanted.name, tenant, &policy).await;
                (tenant, wanted, pushed)
            }
        })
        .await;
        for (tenant, wanted, pushed) in ended {
            match pushed {
                Pushed::Taken => self.settle(tenant, wanted.policy),
                Pushed::Refused(error) => {
                    API_EVENTS.record(ApiEvent::PolicyRefused);
                    tracing::error!(
                        tenant = %wanted.name, error = %error,
                        "the store refuses the tenant's configured policy and keeps its own"
                    );
                    self.settle(tenant, wanted.policy);
                }
                Pushed::Unanswered(error) => {
                    tracing::info!(tenant = %wanted.name, error = %error, "a policy waits for the store");
                }
            }
        }
        if wrote {
            // This replica serves by its own write now, not at its next look.
            self.refresh().await?;
        }
        let left = self.duty.lock().left().len();
        self.note(left);
        Ok(left)
    }

    /// Pushes what is owed, each time it changes, until nothing is left.
    pub async fn run(self: Arc<Self>) {
        loop {
            let mut pause = PAUSES.0;
            loop {
                let left = match self.round().await {
                    Ok(left) => left,
                    Err(error) => {
                        tracing::info!(error = %error, "the policies wait for the store");
                        self.duty.lock().left().len()
                    }
                };
                self.note(left);
                if left == 0 {
                    break;
                }
                tokio::select! {
                    () = tokio::time::sleep(pause) => pause = (pause * 2).min(PAUSES.1),
                    () = self.changed.notified() => pause = PAUSES.0,
                }
            }
            self.changed.notified().await;
        }
    }
}

async fn push_one(
    store: &StoreClient,
    name: &str,
    tenant: TenantId,
    policy: &TenantPolicy,
) -> Pushed {
    let error = match store.put_policy(policy).await {
        Ok(_) => return Pushed::Taken,
        Err(error) => error,
    };
    if stands(&error) {
        return Pushed::Refused(error);
    }
    let unknown = matches!(
        &error,
        ApiError::Answered {
            peer: Peer::Store,
            code: InternalErrorCode::NotFound,
            ..
        }
    );
    if !unknown {
        return Pushed::Unanswered(error);
    }
    // A store that lost the tenant is asked to register it again. Under another ID it is another
    // tenant, and what this one owns is not to be served to it.
    match store.register_tenant(name).await {
        Ok(record) if record.tenant_id == tenant.to_string() => Pushed::Unanswered(error),
        Ok(record) => Pushed::Refused(ApiError::config(format!(
            "the store knows tenant {name} as {} and no longer as {tenant}",
            record.tenant_id
        ))),
        Err(again) => {
            tracing::debug!(status = ?again.status_code(), "a tenant was not registered again");
            Pushed::Unanswered(error)
        }
    }
}

#[cfg(test)]
#[path = "push.test.rs"]
mod tests;

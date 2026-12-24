//! One pass over a `SandboxBatch`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use agentrun_api::models::{Sandbox, SandboxState};
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use tokio::time::MissedTickBehavior;

use super::lookup::{complete, is_made_of, keep};
use super::pass::{Pass, Reason, Truth, Writer};
use super::{BATCH_CREATES, CHANGING, Operator, Outcome, SOON, create_request, reserved, rests};
use crate::api::{ApiError, ApiResult, SandboxApi};
use crate::crd::{
    AppliedBatchSpec, MAX_SHARD, OPERATOR_BATCH_LABEL, OPERATOR_KEY_LABEL, SandboxBatch,
    SandboxBatchSpec, kill_key, replica_key, sandbox_key,
};
use crate::error::Result;
use crate::metrics::METRICS;

/// Between two writes of the progress of a shard.
const PROGRESS: Duration = Duration::from_secs(5);

type BatchPass<'a, A, W> = Pass<'a, SandboxBatch, A, W>;

/// The replica index a batch's sandbox names, if its key is the batch's.
pub fn replica_index(sandbox: &Sandbox, uid: &str) -> Option<u32> {
    let key = sandbox.labels.get(OPERATOR_KEY_LABEL)?;
    let rest = key.strip_prefix(&format!("k8s:{uid}:1:"))?;
    rest.parse().ok()
}

/// The replicas the next shard creates: the missing indices of the lowest shard that misses any.
pub fn next_shard(replicas: u32, shard_size: u32, present: &BTreeSet<u32>) -> Vec<u32> {
    let shard = shard_size.clamp(1, MAX_SHARD);
    let Some(first) = (0..replicas).find(|i| !present.contains(i)) else {
        return Vec::new();
    };
    let start = first - first % shard;
    (start..(start + shard).min(replicas))
        .filter(|i| !present.contains(i))
        .collect()
}

/// What the cell holds for a batch.
#[derive(Default)]
struct Held {
    /// The replicas asked for, by index.
    replicas: BTreeMap<u32, Sandbox>,
    /// The sandboxes to end, the highest index first.
    surplus: Vec<Sandbox>,
    /// How many of them share an index with a replica.
    duplicates: usize,
    /// The indexes that a sandbox of someone else claims.
    foreign: BTreeMap<u32, String>,
}

impl Held {
    fn of(found: Vec<Sandbox>, uid: &str, replicas: u32, applied: &AppliedBatchSpec) -> Self {
        let mut held = Held::default();
        let mut by_index: BTreeMap<u32, Vec<Sandbox>> = BTreeMap::new();
        for sandbox in found {
            let Some(index) = replica_index(&sandbox, uid) else {
                continue;
            };
            if is_made_of(&sandbox, &applied.template, applied.vcpus, applied.mem_mib) {
                by_index.entry(index).or_default().push(sandbox);
            } else if index < replicas {
                held.foreign.insert(index, sandbox.sandbox_id);
            }
        }
        for (index, mut sandboxes) in by_index.into_iter().rev() {
            if index < replicas
                && let Some(kept) = keep(&mut sandboxes, None)
            {
                held.replicas.insert(index, kept);
                held.duplicates += sandboxes.len();
            }
            held.surplus.extend(sandboxes);
        }
        held
    }
}

/// What a shard's creates came to.
#[derive(Default)]
struct Made {
    /// Creates refused for good.
    failed: u32,
    /// The first refusal, which ends the shard.
    error: Option<ApiError>,
}

impl<A: SandboxApi, W: Writer> Operator<A, W> {
    /// Reconciles one `SandboxBatch`.
    pub async fn batch(&self, obj: &SandboxBatch) -> Result<Outcome> {
        let mut pass = Pass::of(self, obj)?;
        let spec = &obj.spec;
        if obj.metadata.deletion_timestamp.is_some() {
            return self.delete_batch(pass, spec).await;
        }
        pass.hold().await?;
        if let Some(label) = reserved(&spec.labels) {
            let message = format!("the label {label} is the operator's to set");
            pass.say(Truth::False, Reason::ReservedLabel, &message);
            return pass.end(Outcome::Settled).await;
        }
        let asked = AppliedBatchSpec::of(spec);
        if pass
            .status
            .applied_spec
            .as_ref()
            .is_some_and(|a| *a != asked)
        {
            pass.say(
                Truth::False,
                Reason::ImmutableField,
                "only replicas and shardSize may change after the first create",
            );
            return pass.end(Outcome::Settled).await;
        }
        pass.status.failed = 0;
        // Nothing was sent before the first create, so there is nothing to ask for.
        let found = match pass.status.sent_through {
            0 => Ok(Vec::new()),
            _ => {
                let batch = sandbox_key(&pass.place.uid);
                complete(&self.api, OPERATOR_BATCH_LABEL, &batch).await
            }
        };
        match found {
            Ok(found) => {
                let held = Held::of(found, &pass.place.uid, spec.replicas, &asked);
                self.keep_batch(pass, spec, held).await
            }
            Err(error) => self.extend_blind(pass, spec, &error).await,
        }
    }

    /// Without a whole list: creates only replicas that were never sent one.
    async fn extend_blind(
        &self,
        mut pass: BatchPass<'_, A, W>,
        spec: &SandboxBatchSpec,
        unknown: &ApiError,
    ) -> Result<Outcome> {
        if unknown.unauthorized() {
            return pass.refused(unknown).await;
        }
        let sent: BTreeSet<u32> = (0..pass.status.sent_through).collect();
        let shard = next_shard(spec.replicas, spec.shard_size, &sent);
        if shard.is_empty() {
            return pass.refused(unknown).await;
        }
        let ids = pass.status.sandbox_ids.clone();
        let ready = pass.status.ready;
        let mut made = BTreeMap::new();
        let outcome = self
            .create_shard(&mut pass, spec, shard, &mut made, (&ids, ready))
            .await?;
        let error = outcome.error.as_ref().unwrap_or(unknown);
        pass.status.failed = outcome.failed;
        pass.refused(error).await
    }

    /// With all the batch has: ends what is too much, then creates the lowest missing shard.
    async fn keep_batch(
        &self,
        mut pass: BatchPass<'_, A, W>,
        spec: &SandboxBatchSpec,
        held: Held,
    ) -> Result<Outcome> {
        let Held {
            mut replicas,
            mut surplus,
            duplicates,
            foreign,
        } = held;
        // Until then not even a list that showed one speaks for the next, which another API server
        // may answer.
        let sent = pass.status.create_started_at.as_deref();
        if self.unsettled_for(sent).is_none() {
            pass.status.unsettled.clear();
            pass.status.create_started_at = None;
        }
        show(&mut pass, &[], 0, &replicas);

        // A shard at most in one pass, so that the creates have their turn.
        surplus.truncate(MAX_SHARD as usize);
        let ended = surplus.len();
        if ended > 0 {
            if let Err(error) = self.end_all(keyed(&pass, &surplus)).await {
                return pass.refused(&error).await;
            }
            let ids: Vec<&str> = surplus.iter().map(|s| s.sandbox_id.as_str()).collect();
            let note = format!(
                "ended {ended} sandboxes beyond the replicas: {}",
                ids.join(", ")
            );
            METRICS
                .duplicates_removed_total
                .add(u64::try_from(duplicates.min(ended)).unwrap_or(0));
            let reason = match duplicates {
                0 => Reason::ScaledDown,
                _ => Reason::DuplicateRemoved,
            };
            pass.tell(reason, note).await;
        }

        let taken = replicas
            .keys()
            .chain(foreign.keys())
            .chain(&pass.status.unsettled)
            .copied()
            .collect();
        let shard = next_shard(spec.replicas, spec.shard_size, &taken);
        let is_growing = !shard.is_empty();
        if is_growing {
            let made = self
                .create_shard(&mut pass, spec, shard, &mut replicas, (&[], 0))
                .await?;
            pass.status.failed = made.failed;
            if let Some(error) = made.error {
                return pass.refused(&error).await;
            }
        }
        if ended == 0
            && !is_growing
            && let Some((index, id)) = foreign.first_key_value()
        {
            let message =
                format!("the sandbox {id} claims replica {index} and is not what the batch makes");
            pass.say(Truth::False, Reason::ForeignSandbox, &message);
            return pass.end(Outcome::Settled).await;
        }
        let message = format!("{} of {} replicas run", pass.status.ready, spec.replicas);
        if ended == 0 && pass.status.ready == spec.replicas {
            pass.say(Truth::True, Reason::BatchReady, "every replica runs");
            return pass.end(Outcome::Settled).await;
        }
        pass.say(Truth::False, Reason::BatchProgressing, &message);
        let is_still =
            replicas.len() == spec.replicas as usize && replicas.values().all(|s| rests(s.state));
        pass.end(match () {
            // More to end, or to make.
            () if ended > 0 || is_growing => Outcome::Changing(SOON),
            () if is_still => Outcome::Settled,
            () => Outcome::Changing(CHANGING),
        })
        .await
    }

    /// Creates the replicas of `shard`, [`BATCH_CREATES`] at once. That they were sent is on record
    /// before the first is, and how far they are every few seconds. The first refusal ends the
    /// shard: what is refused for one is refused for the next.
    async fn create_shard(
        &self,
        pass: &mut BatchPass<'_, A, W>,
        spec: &SandboxBatchSpec,
        shard: Vec<u32>,
        replicas: &mut BTreeMap<u32, Sandbox>,
        (before, ready_before): (&[String], u32),
    ) -> Result<Made> {
        let Some(last) = shard.last() else {
            return Ok(Made::default());
        };
        let status = &mut pass.status;
        status.applied_spec = Some(AppliedBatchSpec::of(spec));
        status.sent_through = status.sent_through.max(last + 1);
        status.unsettled.extend(&shard);
        status.unsettled.sort_unstable();
        status.create_started_at = Some(self.now().to_string());
        let message = format!("{} replicas are being made", shard.len());
        pass.say(Truth::False, Reason::BatchProgressing, &message);
        pass.write_first().await?;

        let uid = pass.place.uid.clone();
        let batch = sandbox_key(&uid);
        let mut waiting = shard.into_iter();
        let mut sent = FuturesUnordered::new();
        let mut made = Made::default();
        let mut progress = tokio::time::interval(PROGRESS);
        progress.set_missed_tick_behavior(MissedTickBehavior::Delay);
        progress.tick().await;
        loop {
            while made.error.is_none()
                && sent.len() < BATCH_CREATES
                && let Some(index) = waiting.next()
            {
                sent.push(self.create_replica(&uid, &batch, spec, index));
            }
            tokio::select! {
                next = sent.next() => {
                    let Some((index, answer)) = next else { break };
                    match answer {
                        // It stays unsettled: a list may lag its answer.
                        Ok(sandbox) => {
                            replicas.insert(index, sandbox);
                        }
                        Err(error) => {
                            if error.settles_a_create() {
                                pass.status.unsettled.retain(|i| *i != index);
                                made.failed += u32::from(error.is_final());
                            }
                            made.error.get_or_insert(error);
                        }
                    }
                }
                _ = progress.tick() => {
                    // A create may leave as late as now, and is in doubt from then on.
                    pass.status.create_started_at = Some(self.now().to_string());
                    show(pass, before, ready_before, replicas);
                    // The creates go on without it, and the pass writes again at its end.
                    if let Err(error) = pass.write().await {
                        tracing::warn!(%error, "the progress of a batch was not written");
                    }
                }
            }
        }
        // What was not sent is not in doubt.
        let unsent: BTreeSet<u32> = waiting.collect();
        pass.status.unsettled.retain(|i| !unsent.contains(i));
        pass.status.create_started_at =
            (!pass.status.unsettled.is_empty()).then(|| self.now().to_string());
        show(pass, before, ready_before, replicas);
        Ok(made)
    }

    async fn create_replica(
        &self,
        uid: &str,
        batch: &str,
        spec: &SandboxBatchSpec,
        index: u32,
    ) -> (u32, ApiResult<Sandbox>) {
        // Never closed, so there is always a place in the end.
        let _permit = self.creates.acquire().await;
        let request = create_request(
            &spec.template,
            None,
            spec.vcpus,
            spec.mem_mib,
            &spec.labels,
            &replica_key(uid, index),
            Some(batch),
        );
        (index, self.api.create(&request).await)
    }

    /// Ends every sandbox of a batch that is being deleted, then lets the batch go.
    async fn delete_batch(
        &self,
        mut pass: BatchPass<'_, A, W>,
        spec: &SandboxBatchSpec,
    ) -> Result<Outcome> {
        if !pass.is_held() {
            return Ok(Outcome::Released);
        }
        let batch = sandbox_key(&pass.place.uid);
        let asked = AppliedBatchSpec::of(spec);
        let applied = pass.status.applied_spec.clone().unwrap_or(asked);
        let found = match complete(&self.api, OPERATOR_BATCH_LABEL, &batch).await {
            Ok(found) => found,
            Err(error) => {
                // A node that does not answer holds up none of the replicas on record.
                let ids = &pass.status.sandbox_ids;
                let some: Vec<String> = ids.iter().take(MAX_SHARD as usize).cloned().collect();
                let uid = pass.place.uid.clone();
                let doomed = some.iter().map(|id| (id.clone(), kill_key(&uid, id)));
                if self.end_all(doomed.collect()).await.is_ok() {
                    pass.status.sandbox_ids.retain(|id| !some.contains(id));
                }
                return pass.refused(&error).await;
            }
        };
        // What a list shows is ended here, so no later list matters for it.
        let shown: BTreeSet<u32> = found
            .iter()
            .filter_map(|s| replica_index(s, &pass.place.uid))
            .collect();
        pass.status.unsettled.retain(|index| !shown.contains(index));
        let mut held = Held::of(found, &pass.place.uid, 0, &applied);
        let left = held.surplus.len();
        if left > 0 {
            held.surplus.truncate(MAX_SHARD as usize);
            if let Err(error) = self.end_all(keyed(&pass, &held.surplus)).await {
                return pass.refused(&error).await;
            }
            pass.status.ready = 0;
            pass.status.sandbox_ids.clear();
            let message = format!("{left} sandboxes are being ended");
            pass.say(Truth::False, Reason::Deleting, &message);
            return pass.end(Outcome::Changing(SOON)).await;
        }
        if !pass.status.unsettled.is_empty()
            && let Some(left) = self.unsettled_for(pass.status.create_started_at.as_deref())
        {
            pass.say(
                Truth::Unknown,
                Reason::CreateUnsettled,
                "no list shows yet what every create made",
            );
            return pass.end(Outcome::Unknown(left.min(2 * CHANGING))).await;
        }
        pass.release().await
    }
}

/// Each sandbox with the key of its kill.
fn keyed<A: SandboxApi, W: Writer>(
    pass: &BatchPass<'_, A, W>,
    sandboxes: &[Sandbox],
) -> Vec<(String, String)> {
    let uid = &pass.place.uid;
    sandboxes
        .iter()
        .map(|s| (s.sandbox_id.clone(), kill_key(uid, &s.sandbox_id)))
        .collect()
}

/// Puts the replicas into the status, after those `before` that a list did not confirm.
fn show<A: SandboxApi, W: Writer>(
    pass: &mut BatchPass<'_, A, W>,
    before: &[String],
    ready_before: u32,
    replicas: &BTreeMap<u32, Sandbox>,
) {
    let ids = replicas.values().map(|s| s.sandbox_id.clone());
    pass.status.sandbox_ids = before.iter().cloned().chain(ids).collect();
    let running = replicas
        .values()
        .filter(|s| s.state == SandboxState::Running)
        .count();
    pass.status.ready = ready_before + u32::try_from(running).unwrap_or(u32::MAX - ready_before);
}

#[cfg(test)]
#[path = "batch.test.rs"]
mod tests;

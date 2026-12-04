//! What one reconcile of a resource does, over the public API and the Kubernetes API behind
//! traits.
//!
//! | Rule | Behavior |
//! |---|---|
//! | Identity | Each sandbox carries the label `agentrun.io/operator-key` (`k8s:{uid}:1`, a replica adds its index); before a create the operator lists the tenant's sandboxes with it and reuses the one it finds; a second match stops with `ControlPlaneRejected` |
//! | Immutability | After a create, a change to `template`, `fromSnapshot`, `vcpus`, `memMib` or `labels` is refused with a condition; only `pause` may change |
//! | Mutations | A kill, pause or resume carries `k8s:{uid}:{generation}:{verb}`, so a retried reconcile of one generation repeats one operation |
//! | Requeue | Every reconcile requeues after 5 s |
//! | Errors | The condition is set to `ControlPlaneRejected` first; the reconcile then requeues after the error's `retry_after`, else 10 s |

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::time::Duration;

use agentrun_api::models::{
    BootSource, CreateSandboxRequest, CreateSource, RestoreFrom, RestoreSource, Sandbox,
    SandboxState, SnapshotRestore, boot_source, restore_source, snapshot_restore,
};
use kube::ResourceExt;

use crate::api::{ApiError, SandboxApi};
use crate::crd::{
    AppliedSpec, Condition, FINALIZER, MAX_SHARD, OPERATOR_BATCH_LABEL, OPERATOR_KEY_LABEL,
    Sandbox as SandboxResource, SandboxBatch, SandboxBatchStatus, SandboxStatus, idempotency_key,
    replica_key, sandbox_key,
};
use crate::error::{MissingSnafu, Result};

/// The requeue of every reconcile.
pub const REQUEUE: Duration = Duration::from_secs(5);

/// Pages a lookup reads at most.
pub const LIST_PAGES: usize = 64;

/// The Kubernetes writes a reconcile makes.
pub trait Writer: Send + Sync + 'static {
    /// Replaces a `Sandbox`'s status.
    fn sandbox_status(
        &self,
        namespace: &str,
        name: &str,
        status: &SandboxStatus,
    ) -> impl Future<Output = Result<()>> + Send;

    /// Replaces a `SandboxBatch`'s status.
    fn batch_status(
        &self,
        namespace: &str,
        name: &str,
        status: &SandboxBatchStatus,
    ) -> impl Future<Output = Result<()>> + Send;

    /// Sets a `Sandbox`'s finalizers, at the resource version read.
    fn finalizers(
        &self,
        namespace: &str,
        name: &str,
        finalizers: &[String],
        resource_version: Option<&str>,
    ) -> impl Future<Output = Result<()>> + Send;
}

/// Sets the condition `type_`, keeping its transition time while its status holds.
pub fn set_condition(
    conditions: &mut Vec<Condition>,
    type_: &str,
    ready: bool,
    reason: &str,
    message: &str,
    generation: i64,
    now: &str,
) {
    let status = if ready { "True" } else { "False" };
    let since = conditions
        .iter()
        .find(|c| c.type_ == type_ && c.status == status)
        .map_or_else(|| now.to_owned(), |c| c.last_transition_time.clone());
    conditions.retain(|c| c.type_ != type_);
    conditions.push(Condition {
        type_: type_.to_owned(),
        status: status.to_owned(),
        reason: reason.to_owned(),
        message: message.to_owned(),
        observed_generation: generation,
        last_transition_time: since,
    });
}

/// A sandbox state's text, as the API answers it.
pub fn phase(state: SandboxState) -> String {
    serde_json::to_value(state)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The create of a resource's sandbox, labelled with its operator key.
pub fn create_request(
    template: &str,
    from_snapshot: Option<&str>,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
    labels: &BTreeMap<String, String>,
    key: (&str, &str),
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
    let mut all: std::collections::HashMap<String, String> =
        labels.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    all.insert(key.0.to_owned(), key.1.to_owned());
    if let Some(batch) = batch {
        all.insert(OPERATOR_BATCH_LABEL.to_owned(), batch.to_owned());
    }
    CreateSandboxRequest {
        source,
        labels: Some(all),
        ..CreateSandboxRequest::default()
    }
}

/// Every sandbox of the tenant whose label `key` is `value`.
pub async fn lookup<A: SandboxApi>(
    api: &A,
    key: &str,
    value: &str,
) -> std::result::Result<Vec<Sandbox>, ApiError> {
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..LIST_PAGES {
        let page = api.list(key, value, cursor.as_deref()).await?;
        out.extend(page.sandboxes);
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    Ok(out)
}

/// The outcome of one reconcile: when to look again.
pub type Requeue = Duration;

struct Meta {
    namespace: String,
    name: String,
    uid: String,
    generation: i64,
}

fn meta<K: kube::Resource>(obj: &K) -> Result<Meta> {
    let m = obj.meta();
    let (Some(namespace), Some(name), Some(uid)) =
        (m.namespace.clone(), m.name.clone(), m.uid.clone())
    else {
        return MissingSnafu {
            what: "a namespace, a name or a UID",
        }
        .fail();
    };
    Ok(Meta {
        namespace,
        name,
        uid,
        generation: m.generation.unwrap_or(0),
    })
}

async fn rejected<W: Writer>(
    writer: &W,
    m: &Meta,
    mut status: SandboxStatus,
    error: &ApiError,
    now: &str,
) -> Result<Requeue> {
    status.observed_generation = m.generation;
    set_condition(
        &mut status.conditions,
        "Ready",
        false,
        "ControlPlaneRejected",
        &error.to_string(),
        m.generation,
        now,
    );
    writer
        .sandbox_status(&m.namespace, &m.name, &status)
        .await?;
    Ok(error.requeue())
}

/// Reconciles one `Sandbox`.
pub async fn reconcile_sandbox<A: SandboxApi, W: Writer>(
    api: &A,
    writer: &W,
    obj: &SandboxResource,
    now: &str,
) -> Result<Option<Requeue>> {
    let m = meta(obj)?;
    let spec = &obj.spec;
    let mut status = obj.status.clone().unwrap_or_default();
    let key = sandbox_key(&m.uid);
    let ours = obj.finalizers().iter().any(|f| f == FINALIZER);

    if obj.metadata.deletion_timestamp.is_some() {
        if !ours {
            return Ok(None);
        }
        let id = match &status.sandbox_id {
            Some(id) => Some(id.clone()),
            None => match lookup(api, OPERATOR_KEY_LABEL, &key).await {
                Ok(found) => found.first().map(|s| s.sandbox_id.clone()),
                Err(e) => return rejected(writer, &m, status, &e, now).await.map(Some),
            },
        };
        if let Some(id) = id {
            let kill_key = idempotency_key(&m.uid, m.generation, "kill");
            match api.kill(&id, &kill_key).await {
                Ok(()) => {}
                Err(e) if e.absent() => {}
                Err(e) => return rejected(writer, &m, status, &e, now).await.map(Some),
            }
        }
        let rest: Vec<String> = obj
            .finalizers()
            .iter()
            .filter(|f| *f != FINALIZER)
            .cloned()
            .collect();
        writer
            .finalizers(
                &m.namespace,
                &m.name,
                &rest,
                obj.metadata.resource_version.as_deref(),
            )
            .await?;
        return Ok(None);
    }

    if !ours {
        let mut all = obj.finalizers().to_vec();
        all.push(FINALIZER.to_owned());
        writer
            .finalizers(
                &m.namespace,
                &m.name,
                &all,
                obj.metadata.resource_version.as_deref(),
            )
            .await?;
    }

    status.observed_generation = m.generation;
    if let Some(applied) = &status.applied_spec
        && *applied != AppliedSpec::of(spec)
    {
        set_condition(
            &mut status.conditions,
            "Ready",
            false,
            "ImmutableField",
            "only pause may change after the sandbox was created",
            m.generation,
            now,
        );
        writer
            .sandbox_status(&m.namespace, &m.name, &status)
            .await?;
        return Ok(Some(REQUEUE));
    }

    let sandbox = match status.sandbox_id.clone() {
        Some(id) => match api.get(&id).await {
            Ok(s) => s,
            Err(e) if e.absent() => {
                status.phase = "gone".to_owned();
                set_condition(
                    &mut status.conditions,
                    "Ready",
                    false,
                    "SandboxGone",
                    "the sandbox has ended",
                    m.generation,
                    now,
                );
                writer
                    .sandbox_status(&m.namespace, &m.name, &status)
                    .await?;
                return Ok(Some(REQUEUE));
            }
            Err(e) => return rejected(writer, &m, status, &e, now).await.map(Some),
        },
        None => {
            let found = match lookup(api, OPERATOR_KEY_LABEL, &key).await {
                Ok(found) => found,
                Err(e) => return rejected(writer, &m, status, &e, now).await.map(Some),
            };
            match found.len() {
                0 => {
                    let request = create_request(
                        &spec.template,
                        spec.from_snapshot.as_deref(),
                        spec.vcpus,
                        spec.mem_mib,
                        &spec.labels,
                        (OPERATOR_KEY_LABEL, &key),
                        None,
                    );
                    match api.create(&request).await {
                        Ok(s) => s,
                        Err(e) => return rejected(writer, &m, status, &e, now).await.map(Some),
                    }
                }
                1 => found
                    .into_iter()
                    .next()
                    .ok_or_else(|| MissingSnafu { what: "a sandbox" }.build())?,
                n => {
                    let message = format!("{n} sandboxes carry this resource's key");
                    set_condition(
                        &mut status.conditions,
                        "Ready",
                        false,
                        "ControlPlaneRejected",
                        &message,
                        m.generation,
                        now,
                    );
                    writer
                        .sandbox_status(&m.namespace, &m.name, &status)
                        .await?;
                    return Ok(Some(REQUEUE));
                }
            }
        }
    };
    status.sandbox_id = Some(sandbox.sandbox_id.clone());
    if status.applied_spec.is_none() {
        status.applied_spec = Some(AppliedSpec::of(spec));
    }

    // Pause and resume.
    let desired = spec.pause.unwrap_or(false);
    let mut state = sandbox.state;
    if desired && state == SandboxState::Running {
        let k = idempotency_key(&m.uid, m.generation, "pause");
        if let Err(e) = api.pause(&sandbox.sandbox_id, &k).await {
            return rejected(writer, &m, status, &e, now).await.map(Some);
        }
        status.operation_id = Some(k);
        state = SandboxState::Pausing;
    } else if !desired && state == SandboxState::Paused {
        let k = idempotency_key(&m.uid, m.generation, "resume");
        match api.resume(&sandbox.sandbox_id, &k).await {
            Ok(s) => state = s.state,
            Err(e) => return rejected(writer, &m, status, &e, now).await.map(Some),
        }
        status.operation_id = Some(k);
    }
    status.applied_pause = Some(desired);
    status.phase = phase(state);
    status.endpoint = sandbox.data_plane.as_ref().map(|d| d.endpoint.clone());
    let ready =
        (desired && state == SandboxState::Paused) || (!desired && state == SandboxState::Running);
    if ready {
        set_condition(
            &mut status.conditions,
            "Ready",
            true,
            "SandboxReady",
            "the sandbox is as asked",
            m.generation,
            now,
        );
    } else {
        set_condition(
            &mut status.conditions,
            "Ready",
            false,
            "SandboxProgressing",
            &format!("the sandbox is {}", status.phase),
            m.generation,
            now,
        );
    }
    writer
        .sandbox_status(&m.namespace, &m.name, &status)
        .await?;
    Ok(Some(REQUEUE))
}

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

/// Reconciles one `SandboxBatch`.
pub async fn reconcile_batch<A: SandboxApi, W: Writer>(
    api: &A,
    writer: &W,
    obj: &SandboxBatch,
    now: &str,
) -> Result<Option<Requeue>> {
    let m = meta(obj)?;
    let spec = &obj.spec;
    let mut status = obj.status.clone().unwrap_or_default();
    status.observed_generation = m.generation;
    let batch = sandbox_key(&m.uid);
    let found = match lookup(api, OPERATOR_BATCH_LABEL, &batch).await {
        Ok(found) => found,
        Err(e) => {
            set_condition(
                &mut status.conditions,
                "Ready",
                false,
                "ControlPlaneRejected",
                &e.to_string(),
                m.generation,
                now,
            );
            writer.batch_status(&m.namespace, &m.name, &status).await?;
            return Ok(Some(e.requeue()));
        }
    };
    let mut by_index: BTreeMap<u32, Vec<Sandbox>> = BTreeMap::new();
    let mut stray = 0usize;
    for s in found {
        match replica_index(&s, &m.uid) {
            Some(i) if i < spec.replicas => by_index.entry(i).or_default().push(s),
            _ => stray += 1,
        }
    }
    let duplicates = by_index.values().filter(|v| v.len() > 1).count();
    if stray > 0 || duplicates > 0 {
        let message =
            format!("{stray} sandboxes beyond the replicas, {duplicates} replicas held twice");
        set_condition(
            &mut status.conditions,
            "Ready",
            false,
            "ControlPlaneRejected",
            &message,
            m.generation,
            now,
        );
        writer.batch_status(&m.namespace, &m.name, &status).await?;
        return Ok(Some(REQUEUE));
    }
    let present: BTreeSet<u32> = by_index.keys().copied().collect();
    let mut failed = 0u32;
    let mut error: Option<ApiError> = None;
    for index in next_shard(spec.replicas, spec.shard_size, &present) {
        let key = replica_key(&m.uid, index);
        let request = create_request(
            &spec.template,
            None,
            spec.vcpus,
            spec.mem_mib,
            &spec.labels,
            (OPERATOR_KEY_LABEL, &key),
            Some(&batch),
        );
        match api.create(&request).await {
            Ok(s) => {
                by_index.insert(index, vec![s]);
            }
            Err(e) => {
                if let ApiError::Refused {
                    retryable: false, ..
                } = e
                {
                    failed += 1;
                }
                error = Some(e);
            }
        }
    }
    status.sandbox_ids = by_index
        .values()
        .filter_map(|v| v.first().map(|s| s.sandbox_id.clone()))
        .collect();
    status.ready = u32::try_from(
        by_index
            .values()
            .filter(|v| v.first().is_some_and(|s| s.state == SandboxState::Running))
            .count(),
    )
    .unwrap_or(u32::MAX);
    status.failed = failed;
    if let Some(e) = &error {
        set_condition(
            &mut status.conditions,
            "Ready",
            false,
            "ControlPlaneRejected",
            &e.to_string(),
            m.generation,
            now,
        );
    } else if status.ready == spec.replicas {
        set_condition(
            &mut status.conditions,
            "Ready",
            true,
            "BatchReady",
            "every replica runs",
            m.generation,
            now,
        );
    } else {
        let message = format!("{} of {} replicas run", status.ready, spec.replicas);
        set_condition(
            &mut status.conditions,
            "Ready",
            false,
            "BatchProgressing",
            &message,
            m.generation,
            now,
        );
    }
    writer.batch_status(&m.namespace, &m.name, &status).await?;
    Ok(Some(error.map_or(REQUEUE, |e| e.requeue())))
}

#[cfg(test)]
#[path = "reconcile.test.rs"]
mod tests;

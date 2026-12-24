//! The operator's resources, in the group `agentrun.io`, version `v1alpha1`, namespaced:
//!
//! | Resource | Spec | What the operator does |
//! |---|---|---|
//! | `Sandbox` (`sbx`) | `template`, `fromSnapshot`, `pause`, `vcpus`, `memMib`, `labels` | Creates a boot or a snapshot restore; keeps it paused or running as `pause` says; ends it through a finalizer |
//! | `SandboxBatch` (`sbatch`) | `template`, `replicas`, `vcpus`, `memMib`, `shardSize`, `labels` | Keeps as many sandboxes as `replicas` says, made in shards of at most 128; ends them through a finalizer |
//!
//! Unknown fields are refused: the operator decodes every spec strictly, and the API server
//! refuses them under strict field validation.

use std::collections::BTreeMap;

use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The finalizer a `Sandbox` carries until its sandbox is killed.
pub const FINALIZER: &str = "operator.agentrun.io/sandbox";

/// The finalizer a `SandboxBatch` carries until its sandboxes are killed.
pub const BATCH_FINALIZER: &str = "operator.agentrun.io/batch";

/// The label each created sandbox carries, built from the resource's UID.
pub const OPERATOR_KEY_LABEL: &str = "agentrun.io/operator-key";

/// The label each replica of a batch carries, naming its batch.
pub const OPERATOR_BATCH_LABEL: &str = "agentrun.io/operator-batch";

/// The largest shard of a batch.
pub const MAX_SHARD: u32 = 128;

/// A sandbox's desired state.
#[derive(
    CustomResource, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema,
)]
#[kube(
    group = "agentrun.io",
    version = "v1alpha1",
    kind = "Sandbox",
    plural = "sandboxes",
    shortname = "sbx",
    namespaced,
    status = "SandboxStatus",
    derive = "PartialEq",
    printcolumn = r#"{"name":"Phase","type":"string","jsonPath":".status.phase"}"#,
    printcolumn = r#"{"name":"Sandbox","type":"string","jsonPath":".status.sandboxId"}"#
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SandboxSpec {
    /// The template, `owner/name` or `owner/name@N`.
    pub template: String,
    /// A snapshot (an artifact ID) to restore instead of booting the template.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_snapshot: Option<String>,
    /// `true` keeps the sandbox paused: it is paused again where something resumed it. `false`
    /// keeps it running: it is resumed where it paused. Without the field the operator does
    /// neither, so the sandbox may pause when it is idle and run again when it is used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause: Option<bool>,
    /// Virtual CPUs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    /// Memory in MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    /// Labels of the sandbox.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
}

/// The spec fields a create used; only `pause` may change after it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppliedSpec {
    pub template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_snapshot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
}

impl AppliedSpec {
    /// The fields of `spec` a create uses.
    pub fn of(spec: &SandboxSpec) -> Self {
        AppliedSpec {
            template: spec.template.clone(),
            from_snapshot: spec.from_snapshot.clone(),
            vcpus: spec.vcpus,
            mem_mib: spec.mem_mib,
            labels: spec.labels.clone(),
        }
    }
}

/// A condition of a resource.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    /// The condition's type: `Ready`.
    #[serde(rename = "type")]
    pub type_: String,
    /// `True`, `False` or `Unknown`.
    pub status: String,
    /// A reason in CamelCase.
    pub reason: String,
    /// A human message.
    pub message: String,
    /// The generation the condition was set from.
    pub observed_generation: i64,
    /// When the status last changed, RFC 3339.
    pub last_transition_time: String,
}

/// A sandbox's observed state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SandboxStatus {
    /// The generation this status was set from.
    #[serde(default)]
    pub observed_generation: i64,
    /// The sandbox's state as the API answers it.
    #[serde(default)]
    pub phase: String,
    /// The sandbox's ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox_id: Option<String>,
    /// Its data-plane endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// The operation of its last pause or resume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    /// The spec fields the create used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_spec: Option<AppliedSpec>,
    /// The pause last applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_pause: Option<bool>,
    /// When a create was sent whose answer is not recorded, RFC 3339. A sandbox may exist while
    /// this is set and `sandboxId` is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create_started_at: Option<String>,
    /// Conditions.
    #[serde(default)]
    pub conditions: Vec<Condition>,
}

/// A batch of identical sandboxes.
#[derive(
    CustomResource, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema,
)]
#[kube(
    group = "agentrun.io",
    version = "v1alpha1",
    kind = "SandboxBatch",
    plural = "sandboxbatches",
    shortname = "sbatch",
    namespaced,
    status = "SandboxBatchStatus",
    derive = "PartialEq",
    printcolumn = r#"{"name":"Ready","type":"integer","jsonPath":".status.ready"}"#
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SandboxBatchSpec {
    /// The template, `owner/name` or `owner/name@N`.
    pub template: String,
    /// How many sandboxes.
    #[serde(default)]
    pub replicas: u32,
    /// Virtual CPUs of each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    /// Memory in MiB of each.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    /// Replicas created per shard, at most 128.
    #[serde(default = "default_shard")]
    pub shard_size: u32,
    /// Labels of each sandbox.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
}

fn default_shard() -> u32 {
    MAX_SHARD
}

/// The spec fields a batch's replicas are made with; only `replicas` and `shardSize` may change
/// after the first create.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppliedBatchSpec {
    pub template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
}

impl AppliedBatchSpec {
    /// The fields of `spec` a create uses.
    pub fn of(spec: &SandboxBatchSpec) -> Self {
        AppliedBatchSpec {
            template: spec.template.clone(),
            vcpus: spec.vcpus,
            mem_mib: spec.mem_mib,
            labels: spec.labels.clone(),
        }
    }
}

/// A batch's observed state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SandboxBatchStatus {
    /// The generation this status was set from.
    #[serde(default)]
    pub observed_generation: i64,
    /// The replicas' sandbox IDs, by index.
    #[serde(default)]
    pub sandbox_ids: Vec<String>,
    /// Replicas running.
    #[serde(default)]
    pub ready: u32,
    /// Replicas whose create the last pass saw refused for good.
    #[serde(default)]
    pub failed: u32,
    /// The spec fields the creates used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_spec: Option<AppliedBatchSpec>,
    /// Every index below this one may have been sent a create; none above it was.
    #[serde(default)]
    pub sent_through: u32,
    /// The indexes that were sent a create lately. None of them is sent another before every list
    /// would show the first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unsettled: Vec<u32>,
    /// When the last of them was sent, RFC 3339.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create_started_at: Option<String>,
    /// Conditions.
    #[serde(default)]
    pub conditions: Vec<Condition>,
}

/// The operator key of a `Sandbox`.
pub fn sandbox_key(uid: &str) -> String {
    format!("k8s:{uid}:1")
}

/// The operator key of a batch's replica.
pub fn replica_key(uid: &str, index: u32) -> String {
    format!("k8s:{uid}:1:{index}")
}

/// The idempotency key of a pause or a resume: one per generation of the resource and `state` it
/// leaves. A sandbox that pauses twice under one generation is resumed twice, and a call that is
/// sent again because its answer was lost is still one.
pub fn change_key(uid: &str, generation: i64, verb: &str, state: &str) -> String {
    format!("k8s:{uid}:{generation}:{verb}:{state}")
}

/// The idempotency key of a kill, which names the sandbox: a resource may have to end several.
pub fn kill_key(uid: &str, sandbox_id: &str) -> String {
    format!("k8s:{uid}:kill:{sandbox_id}")
}

#[cfg(test)]
#[path = "crd.test.rs"]
mod tests;

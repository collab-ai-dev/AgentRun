//! The operator's resources, in the group `agentrun.io`, version `v1alpha1`, namespaced:
//!
//! | Resource | Spec | What the operator does |
//! |---|---|---|
//! | `Sandbox` (`sbx`) | `template`, `fromSnapshot`, `pause`, `vcpus`, `memMib`, `labels` | Creates a boot or a snapshot restore; pauses or resumes on `pause`; deletes through a finalizer |
//! | `SandboxBatch` (`sbatch`) | `template`, `replicas`, `vcpus`, `memMib`, `shardSize`, `labels` | Creates replicas in shards of at most 128 |
//!
//! Unknown fields are refused: the operator decodes every spec strictly, and the API server
//! refuses them under strict field validation.

use std::collections::BTreeMap;

use kube::CustomResource;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The finalizer a `Sandbox` carries until its sandbox is killed.
pub const FINALIZER: &str = "operator.agentrun.io/sandbox";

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
    /// Whether the sandbox should be paused.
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
    /// Replicas whose create was refused for good.
    #[serde(default)]
    pub failed: u32,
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

/// A mutation's idempotency key: one per resource generation and verb.
pub fn idempotency_key(uid: &str, generation: i64, verb: &str) -> String {
    format!("k8s:{uid}:{generation}:{verb}")
}

#[cfg(test)]
#[path = "crd.test.rs"]
mod tests;

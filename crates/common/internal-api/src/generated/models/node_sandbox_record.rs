// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSandboxRecord {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "execution_id", deserialize_with = "Option::deserialize")]
    pub execution_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "template_ref")]
    pub template_ref: String,
    #[serde(rename = "tools_image", skip_serializing_if = "Option::is_none")]
    pub tools_image: Option<String>,
    #[serde(rename = "envd", skip_serializing_if = "Option::is_none")]
    pub envd: Option<models::SandboxSdkDaemon>,
    #[serde(rename = "backend")]
    pub backend: models::NodeBackend,
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
    #[serde(rename = "state")]
    pub state: models::NodeSandboxLifecycle,
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "owner")]
    pub owner: models::NodeInstanceKey,
    #[serde(rename = "seq")]
    pub seq: String,
    #[serde(rename = "resources")]
    pub resources: models::ResourceRequest,
    #[serde(rename = "vcpus_max", skip_serializing_if = "Option::is_none")]
    pub vcpus_max: Option<u32>,
    #[serde(rename = "mem_resize", skip_serializing_if = "Option::is_none")]
    pub mem_resize: Option<models::MemResize>,
    #[serde(rename = "class")]
    pub class: models::SandboxClass,
    #[serde(rename = "limits")]
    pub limits: models::SandboxLimits,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    #[serde(rename = "idle_reclaim", skip_serializing_if = "Option::is_none")]
    pub idle_reclaim: Option<models::SandboxIdleReclaimRequest>,
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "effective_lifecycle")]
    pub effective_lifecycle: models::LifecyclePolicy,
    #[serde(rename = "effective_network")]
    pub effective_network: models::NodeEffectiveNetwork,
    #[serde(rename = "pause_kind", deserialize_with = "Option::deserialize")]
    pub pause_kind: Option<models::PauseKind>,
    #[serde(rename = "resume_mode", deserialize_with = "Option::deserialize")]
    pub resume_mode: Option<models::ResumeMode>,
    #[serde(
        rename = "checkpoint_artifact_id",
        deserialize_with = "Option::deserialize"
    )]
    pub checkpoint_artifact_id: Option<String>,
    #[serde(rename = "memory_base", skip_serializing_if = "Option::is_none")]
    pub memory_base: Option<String>,
    #[serde(rename = "application_start", skip_serializing_if = "Option::is_none")]
    pub application_start: Option<models::ApplicationStart>,
    #[serde(rename = "warm_key", skip_serializing_if = "Option::is_none")]
    pub warm_key: Option<String>,
    #[serde(rename = "end_reason", skip_serializing_if = "Option::is_none")]
    pub end_reason: Option<models::SandboxEndReason>,
    #[serde(rename = "ended_here", skip_serializing_if = "Option::is_none")]
    pub ended_here: Option<bool>,
    /// The run ended, and the control store may hold an anchor of it, or may come to hold one, although its tenancy is 0: a commit of its archive, its handoff or a replica may have been sent.
    #[serde(rename = "archive_in_flight", skip_serializing_if = "Option::is_none")]
    pub archive_in_flight: Option<bool>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "kept_versions", skip_serializing_if = "Option::is_none")]
    pub kept_versions: Option<models::NodeKeptVersions>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
    #[serde(rename = "toolkit_mounts", skip_serializing_if = "Option::is_none")]
    pub toolkit_mounts: Option<Vec<models::NodeToolkitMount>>,
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
    #[serde(rename = "exports", skip_serializing_if = "Option::is_none")]
    pub exports: Option<Vec<models::NodeExport>>,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
    /// When the last replica of this tenancy was committed, by the node's clock; absent before it, and where the anchor moved on without this run.
    #[serde(rename = "replicated_at", skip_serializing_if = "Option::is_none")]
    pub replicated_at: Option<i64>,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
}

impl NodeSandboxRecord {
    pub fn new(
        sandbox_id: String,
        execution_id: Option<agentrun_identity::Uuid>,
        tenant_id: String,
        template_ref: String,
        backend: models::NodeBackend,
        cpu_template: String,
        state: models::NodeSandboxLifecycle,
        tenancy: String,
        owner: models::NodeInstanceKey,
        seq: String,
        resources: models::ResourceRequest,
        class: models::SandboxClass,
        limits: models::SandboxLimits,
        labels: std::collections::HashMap<String, String>,
        effective_lifecycle: models::LifecyclePolicy,
        effective_network: models::NodeEffectiveNetwork,
        pause_kind: Option<models::PauseKind>,
        resume_mode: Option<models::ResumeMode>,
        checkpoint_artifact_id: Option<String>,
        created_at: i64,
        updated_at: i64,
        expires_at: i64,
    ) -> NodeSandboxRecord {
        NodeSandboxRecord {
            sandbox_id,
            execution_id,
            tenant_id,
            template_ref,
            tools_image: None,
            envd: None,
            backend,
            cpu_template,
            state,
            tenancy,
            owner,
            seq,
            resources,
            vcpus_max: None,
            mem_resize: None,
            class,
            limits,
            diagnostics: None,
            memory_guard: None,
            idle_reclaim: None,
            labels,
            effective_lifecycle,
            effective_network,
            pause_kind,
            resume_mode,
            checkpoint_artifact_id,
            memory_base: None,
            application_start: None,
            warm_key: None,
            end_reason: None,
            ended_here: None,
            archive_in_flight: None,
            mounts: None,
            kept_versions: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
            exports: None,
            replica_period_secs: None,
            replicated_at: None,
            created_at,
            updated_at,
            expires_at,
        }
    }
}

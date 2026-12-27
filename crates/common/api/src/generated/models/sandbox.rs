// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// Sandbox : A sandbox. `env` is never answered back.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Sandbox {
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    /// A template version (`owner/name@N`), a template name (`owner/name`: the latest version, or for a startup restore the highest version with a ready startup checkpoint), or a bare name.
    #[serde(rename = "template")]
    pub template: String,
    #[serde(rename = "tools_image", skip_serializing_if = "Option::is_none")]
    pub tools_image: Option<String>,
    #[serde(rename = "state")]
    pub state: models::SandboxState,
    /// True when the paused sandbox's checkpoint is archived; it then has no owner node.
    #[serde(rename = "archived")]
    pub archived: bool,
    /// The current run, for correlation only; null while paused.
    #[serde(rename = "execution_id", deserialize_with = "Option::deserialize")]
    pub execution_id: Option<String>,
    #[serde(rename = "backend")]
    pub backend: models::Backend,
    #[serde(rename = "cpu_template", deserialize_with = "Option::deserialize")]
    pub cpu_template: Option<String>,
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "disk_mib")]
    pub disk_mib: u64,
    #[serde(rename = "vcpus_resize", deserialize_with = "Option::deserialize")]
    pub vcpus_resize: Option<models::VcpusResize>,
    #[serde(rename = "mem_resize", deserialize_with = "Option::deserialize")]
    pub mem_resize: Option<models::MemResize>,
    #[serde(rename = "class")]
    pub class: models::SandboxClass,
    #[serde(rename = "limits")]
    pub limits: models::SandboxLimits,
    /// At most 128 string labels, and 16,384 bytes of names and values.
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "effective_lifecycle")]
    pub effective_lifecycle: models::LifecyclePolicy,
    #[serde(rename = "effective_network")]
    pub effective_network: models::EffectiveNetwork,
    /// How it paused; null while running.
    #[serde(rename = "pause_kind", deserialize_with = "Option::deserialize")]
    pub pause_kind: Option<models::PauseKind>,
    /// How it resumes; null while running.
    #[serde(rename = "resume_mode", deserialize_with = "Option::deserialize")]
    pub resume_mode: Option<models::ResumeMode>,
    /// The checkpoint it resumes from, while paused.
    #[serde(
        rename = "checkpoint_artifact_id",
        deserialize_with = "Option::deserialize"
    )]
    pub checkpoint_artifact_id: Option<String>,
    /// Whether a replica or an archive protects it.
    #[serde(rename = "survives_node_failure")]
    pub survives_node_failure: bool,
    /// Of a sandbox with `replica_period_secs`: when its last replica was committed, in Unix milliseconds. What it did since is lost with its host. An idle guest takes no replica, so an old time may be current. Absent before the first replica, without protection, and while it is archived.
    #[serde(rename = "replicated_at_ms", skip_serializing_if = "Option::is_none")]
    pub replicated_at_ms: Option<u64>,
    #[serde(rename = "served_from", skip_serializing_if = "Option::is_none")]
    pub served_from: Option<models::ServedFrom>,
    /// On a create's and a take's answer: the first connect ticket.
    #[serde(rename = "connect_ticket", skip_serializing_if = "Option::is_none")]
    pub connect_ticket: Option<String>,
    /// On a create's and a take's answer: the end of the first connect ticket, in Unix milliseconds.
    #[serde(rename = "ticket_expires_at", skip_serializing_if = "Option::is_none")]
    pub ticket_expires_at: Option<u64>,
    #[serde(rename = "application_start", skip_serializing_if = "Option::is_none")]
    pub application_start: Option<models::ApplicationStart>,
    /// The mounts its create declared, as a mount slot completed them. Absent without one.
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::MountDeclaration>>,
    /// The toolkits it mounts, each with its mode. Absent without one.
    #[serde(rename = "toolkits", skip_serializing_if = "Option::is_none")]
    pub toolkits: Option<Vec<models::ToolkitMountRequest>>,
    /// Its export path, under which an export mounts a toolkit while it runs. Absent without one.
    #[serde(rename = "exports", skip_serializing_if = "Option::is_none")]
    pub exports: Option<String>,
    #[serde(rename = "data_plane", skip_serializing_if = "Option::is_none")]
    pub data_plane: Option<models::DataPlane>,
    #[serde(rename = "created_at_ms")]
    pub created_at_ms: u64,
    #[serde(rename = "updated_at_ms")]
    pub updated_at_ms: u64,
    /// Null while paused: the TTL bounds running time only.
    #[serde(rename = "expires_at_ms", deserialize_with = "Option::deserialize")]
    pub expires_at_ms: Option<u64>,
}

impl std::fmt::Debug for Sandbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sandbox")
            .field("sandbox_id", &self.sandbox_id)
            .field("tenant_id", &self.tenant_id)
            .field("template", &self.template)
            .field("tools_image", &self.tools_image)
            .field("state", &self.state)
            .field("archived", &self.archived)
            .field("execution_id", &self.execution_id)
            .field("backend", &self.backend)
            .field("cpu_template", &self.cpu_template)
            .field("vcpus", &self.vcpus)
            .field("mem_mib", &self.mem_mib)
            .field("disk_mib", &self.disk_mib)
            .field("vcpus_resize", &self.vcpus_resize)
            .field("mem_resize", &self.mem_resize)
            .field("class", &self.class)
            .field("limits", &self.limits)
            .field("labels", &self.labels)
            .field("effective_lifecycle", &self.effective_lifecycle)
            .field("effective_network", &self.effective_network)
            .field("pause_kind", &self.pause_kind)
            .field("resume_mode", &self.resume_mode)
            .field("checkpoint_artifact_id", &self.checkpoint_artifact_id)
            .field("survives_node_failure", &self.survives_node_failure)
            .field("replicated_at_ms", &self.replicated_at_ms)
            .field("served_from", &self.served_from)
            .field(
                "connect_ticket",
                &self.connect_ticket.as_ref().map(|_| "(secret)"),
            )
            .field("ticket_expires_at", &self.ticket_expires_at)
            .field("application_start", &self.application_start)
            .field("mounts", &self.mounts)
            .field("toolkits", &self.toolkits)
            .field("exports", &self.exports)
            .field("data_plane", &self.data_plane)
            .field("created_at_ms", &self.created_at_ms)
            .field("updated_at_ms", &self.updated_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

impl Sandbox {
    /// A sandbox. `env` is never answered back.
    pub fn new(
        sandbox_id: String,
        tenant_id: String,
        template: String,
        state: models::SandboxState,
        archived: bool,
        execution_id: Option<String>,
        backend: models::Backend,
        cpu_template: Option<String>,
        vcpus: u32,
        mem_mib: u64,
        disk_mib: u64,
        vcpus_resize: Option<models::VcpusResize>,
        mem_resize: Option<models::MemResize>,
        class: models::SandboxClass,
        limits: models::SandboxLimits,
        labels: std::collections::HashMap<String, String>,
        effective_lifecycle: models::LifecyclePolicy,
        effective_network: models::EffectiveNetwork,
        pause_kind: Option<models::PauseKind>,
        resume_mode: Option<models::ResumeMode>,
        checkpoint_artifact_id: Option<String>,
        survives_node_failure: bool,
        created_at_ms: u64,
        updated_at_ms: u64,
        expires_at_ms: Option<u64>,
    ) -> Sandbox {
        Sandbox {
            sandbox_id,
            tenant_id,
            template,
            tools_image: None,
            state,
            archived,
            execution_id,
            backend,
            cpu_template,
            vcpus,
            mem_mib,
            disk_mib,
            vcpus_resize,
            mem_resize,
            class,
            limits,
            labels,
            effective_lifecycle,
            effective_network,
            pause_kind,
            resume_mode,
            checkpoint_artifact_id,
            survives_node_failure,
            replicated_at_ms: None,
            served_from: None,
            connect_ticket: None,
            ticket_expires_at: None,
            application_start: None,
            mounts: None,
            toolkits: None,
            exports: None,
            data_plane: None,
            created_at_ms,
            updated_at_ms,
            expires_at_ms,
        }
    }
}

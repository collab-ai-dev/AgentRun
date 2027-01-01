// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxRestoreSpec {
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
    #[serde(rename = "resources")]
    pub resources: models::ResourceRequest,
    #[serde(rename = "class")]
    pub class: models::SandboxClass,
    #[serde(rename = "limits")]
    pub limits: models::SandboxLimits,
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "effective_lifecycle")]
    pub effective_lifecycle: models::LifecyclePolicy,
    #[serde(rename = "effective_network")]
    pub effective_network: models::NodeEffectiveNetwork,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(
        rename = "environment_revision",
        skip_serializing_if = "Option::is_none"
    )]
    pub environment_revision: Option<u64>,
    #[serde(
        rename = "environment_reader_gid",
        skip_serializing_if = "Option::is_none"
    )]
    pub environment_reader_gid: Option<u64>,
    #[serde(rename = "application", skip_serializing_if = "Option::is_none")]
    pub application: Option<models::TemplateStart>,
    #[serde(rename = "env", skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "vcpus_max", skip_serializing_if = "Option::is_none")]
    pub vcpus_max: Option<u32>,
    #[serde(rename = "mem_resize", skip_serializing_if = "Option::is_none")]
    pub mem_resize: Option<models::MemResize>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
    #[serde(rename = "toolkit_mounts", skip_serializing_if = "Option::is_none")]
    pub toolkit_mounts: Option<Vec<models::NodeToolkitMount>>,
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
    #[serde(rename = "exports", skip_serializing_if = "Option::is_none")]
    pub exports: Option<Vec<models::NodeExport>>,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    #[serde(rename = "idle_reclaim", skip_serializing_if = "Option::is_none")]
    pub idle_reclaim: Option<models::SandboxIdleReclaimRequest>,
}

impl std::fmt::Debug for SandboxRestoreSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxRestoreSpec")
            .field("template_ref", &self.template_ref)
            .field("tools_image", &self.tools_image)
            .field("envd", &self.envd)
            .field("backend", &self.backend)
            .field("cpu_template", &self.cpu_template)
            .field("resources", &self.resources)
            .field("class", &self.class)
            .field("limits", &self.limits)
            .field("labels", &self.labels)
            .field("effective_lifecycle", &self.effective_lifecycle)
            .field("effective_network", &self.effective_network)
            .field("created_at", &self.created_at)
            .field("environment_revision", &self.environment_revision)
            .field("environment_reader_gid", &self.environment_reader_gid)
            .field("application", &self.application)
            .field("env", &self.env.as_ref().map(|_| "(secret)"))
            .field("vcpus_max", &self.vcpus_max)
            .field("mem_resize", &self.mem_resize)
            .field("mounts", &self.mounts)
            .field("live_fs", &self.live_fs)
            .field("toolkit_mounts", &self.toolkit_mounts)
            .field("export_path", &self.export_path)
            .field("exports", &self.exports)
            .field("diagnostics", &self.diagnostics)
            .field("memory_guard", &self.memory_guard)
            .field("idle_reclaim", &self.idle_reclaim)
            .finish()
    }
}

impl SandboxRestoreSpec {
    pub fn new(
        template_ref: String,
        backend: models::NodeBackend,
        cpu_template: String,
        resources: models::ResourceRequest,
        class: models::SandboxClass,
        limits: models::SandboxLimits,
        labels: std::collections::HashMap<String, String>,
        effective_lifecycle: models::LifecyclePolicy,
        effective_network: models::NodeEffectiveNetwork,
        created_at: i64,
    ) -> SandboxRestoreSpec {
        SandboxRestoreSpec {
            template_ref,
            tools_image: None,
            envd: None,
            backend,
            cpu_template,
            resources,
            class,
            limits,
            labels,
            effective_lifecycle,
            effective_network,
            created_at,
            environment_revision: None,
            environment_reader_gid: None,
            application: None,
            env: None,
            vcpus_max: None,
            mem_resize: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
            exports: None,
            diagnostics: None,
            memory_guard: None,
            idle_reclaim: None,
        }
    }
}

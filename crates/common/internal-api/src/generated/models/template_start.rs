// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateStart {
    #[serde(rename = "stop", skip_serializing_if = "Option::is_none")]
    pub stop: Option<models::ApplicationStop>,
    /// Read-only group for the platform guest environment file; absent restricts it to root.
    #[serde(
        rename = "environment_reader_gid",
        skip_serializing_if = "Option::is_none"
    )]
    pub environment_reader_gid: Option<u64>,
    #[serde(rename = "argv")]
    pub argv: Vec<String>,
    #[serde(rename = "env")]
    pub env: std::collections::HashMap<String, String>,
    #[serde(rename = "cwd", skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(rename = "user", skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(rename = "readiness")]
    pub readiness: models::TemplateReadiness,
    #[serde(rename = "liveness", skip_serializing_if = "Option::is_none")]
    pub liveness: Option<models::TemplateLiveness>,
    #[serde(rename = "restart", skip_serializing_if = "Option::is_none")]
    pub restart: Option<models::TemplateRestart>,
    #[serde(rename = "envd", skip_serializing_if = "Option::is_none")]
    pub envd: Option<bool>,
    #[serde(rename = "sentry", skip_serializing_if = "Option::is_none")]
    pub sentry: Option<bool>,
    #[serde(rename = "sentry_options", skip_serializing_if = "Option::is_none")]
    pub sentry_options: Option<models::TemplateSentryOptions>,
    #[serde(rename = "disk_atime", skip_serializing_if = "Option::is_none")]
    pub disk_atime: Option<models::DiskAtime>,
    #[serde(rename = "dev_shm_mib", skip_serializing_if = "Option::is_none")]
    pub dev_shm_mib: Option<u32>,
    #[serde(rename = "hooks", skip_serializing_if = "Option::is_none")]
    pub hooks: Option<models::TemplateHooks>,
    /// Commands that a startup build runs once its guest is ready, so that what they leave in memory and what they read are in the checkpoint. They run as the application does, in this order, twice in a build; no other start runs them.
    #[serde(rename = "prime", skip_serializing_if = "Option::is_none")]
    pub prime: Option<Vec<models::TemplatePrimeCommand>>,
}

impl std::fmt::Debug for TemplateStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TemplateStart")
            .field("stop", &self.stop)
            .field("environment_reader_gid", &self.environment_reader_gid)
            .field("argv", &self.argv)
            .field("env", &"(secret)")
            .field("cwd", &self.cwd)
            .field("user", &self.user)
            .field("readiness", &self.readiness)
            .field("liveness", &self.liveness)
            .field("restart", &self.restart)
            .field("envd", &self.envd)
            .field("sentry", &self.sentry)
            .field("sentry_options", &self.sentry_options)
            .field("disk_atime", &self.disk_atime)
            .field("dev_shm_mib", &self.dev_shm_mib)
            .field("hooks", &self.hooks)
            .field("prime", &self.prime)
            .finish()
    }
}

impl TemplateStart {
    pub fn new(
        argv: Vec<String>,
        env: std::collections::HashMap<String, String>,
        readiness: models::TemplateReadiness,
    ) -> TemplateStart {
        TemplateStart {
            stop: None,
            environment_reader_gid: None,
            argv,
            env,
            cwd: None,
            user: None,
            readiness,
            liveness: None,
            restart: None,
            envd: None,
            sentry: None,
            sentry_options: None,
            disk_atime: None,
            dev_shm_mib: None,
            hooks: None,
            prime: None,
        }
    }
}

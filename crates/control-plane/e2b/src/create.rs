//! The create translation: a `NewSandbox` as a native create, every field checked before any native
//! operation runs.

use std::collections::HashMap;

use agentrun_api::models::{
    BootSource, CreateSandboxRequest, CreateSource, ExpiryAction, LifecycleRequest, LiveFs,
    MountDeclaration, NetworkInput, PauseKind, RestoreFrom, RestoreSource, StartupRestore,
    boot_source, restore_source, startup_restore,
};
use agentrun_domain::{TTL_SECS_MAX, TemplatePin, check_env, check_labels};
use agentrun_identity::TenantId;
use snafu::ResultExt;

use crate::backend::ResolvedTemplate;
use crate::config::DEFAULT_TIMEOUT_SECS;
use crate::egress::{self, Egress};
use crate::error::{FieldNotServedSnafu, InvalidFieldSnafu, Result, invalid};
use crate::mounts;
use crate::template::template_pin;
use crate::wire::models::NewSandbox;

/// The most bytes of an environment variable's name.
pub const ENV_NAME_MAX_BYTES: usize = 256;

/// The most bytes of an environment variable's value.
pub const ENV_VALUE_MAX_BYTES: usize = 32_768;

/// The prefix of the names the platform keeps for itself.
pub const RESERVED_ENV_PREFIX: &str = "AGENTRUN_INTERNAL_";

/// A create, translated and checked, before its template is resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatePlan {
    /// The template reference.
    pub template: TemplatePin,
    /// The `templateID` as sent, which the answer carries as `alias`.
    pub alias: String,
    /// The lifecycle.
    pub lifecycle: LifecycleRequest,
    /// The labels; `None` for none.
    pub labels: Option<HashMap<String, String>>,
    /// The environment; `None` for none, so the template's defaults apply.
    pub env: Option<HashMap<String, String>>,
    /// The live mounts and the live filesystem that carries them.
    pub mounts: Option<(Vec<MountDeclaration>, LiveFs)>,
    /// The egress the create asks.
    pub egress: Egress,
}

impl CreatePlan {
    /// Translates a create's body for `caller`.
    pub fn new(body: NewSandbox, caller: TenantId) -> Result<Self> {
        if body.mcp.is_some() {
            return FieldNotServedSnafu { field: "mcp" }.fail();
        }
        if let Some(network) = &body.network {
            if network.mask_request_host.is_some() {
                return FieldNotServedSnafu {
                    field: "network.maskRequestHost",
                }
                .fail();
            }
            if network.rules.is_some() {
                return FieldNotServedSnafu {
                    field: "network.rules",
                }
                .fail();
            }
        }
        // `secure` and `network.allowPublicTraffic` are accepted and ignored: the daemon always requires its
        // credential.
        let template = template_pin(&body.template_id, caller)?;
        let lifecycle = lifecycle(&body)?;
        let labels = match body.metadata {
            Some(labels) if !labels.is_empty() => {
                check_labels(labels.len()).context(InvalidFieldSnafu { field: "metadata" })?;
                Some(labels)
            }
            _ => None,
        };
        let env = match body.env_vars {
            Some(env) if !env.is_empty() => {
                check_env_vars(&env)?;
                Some(env)
            }
            _ => None,
        };
        let mounts = mounts::live_mounts(body.volume_mounts.as_deref().unwrap_or_default())?;
        let egress = egress::translate(body.allow_internet_access, body.network.as_ref())?;
        Ok(CreatePlan {
            template,
            alias: body.template_id,
            lifecycle,
            labels,
            env,
            mounts,
            egress,
        })
    }

    /// The native create of the plan, starting from `source`, with `network` where the egress asks one.
    pub fn request(
        self,
        source: CreateSource,
        network: Option<NetworkInput>,
    ) -> CreateSandboxRequest {
        let mut request = CreateSandboxRequest::new(source);
        request.lifecycle = Some(self.lifecycle);
        request.labels = self.labels;
        request.env = self.env;
        request.network = network;
        if let Some((mounts, live_fs)) = self.mounts {
            request.mounts = Some(mounts);
            request.live_fs = Some(live_fs);
        }
        request
    }
}

/// The start of a resolved template: a restore where a startup checkpoint of the version is ready on at
/// least one node (a failed restore never falls back to a boot), otherwise a boot.
pub fn source(template: &ResolvedTemplate) -> CreateSource {
    let version = template.version.to_string();
    if template.startup_ready {
        CreateSource::RestoreSource(RestoreSource::new(
            restore_source::Kind::Restore,
            RestoreFrom::StartupRestore(StartupRestore::new(startup_restore::Kind::Startup)),
            version,
        ))
    } else {
        CreateSource::BootSource(BootSource::new(boot_source::Kind::Boot, version))
    }
}

fn lifecycle(body: &NewSandbox) -> Result<LifecycleRequest> {
    let ttl = body.timeout.unwrap_or(DEFAULT_TIMEOUT_SECS);
    if ttl == 0 || ttl > TTL_SECS_MAX {
        return invalid("timeout: 1 to 604,800 seconds");
    }
    let auto_pause = body.auto_pause == Some(true);
    let mut lifecycle = LifecycleRequest::new();
    lifecycle.ttl_secs = Some(ttl);
    lifecycle.on_expiry = Some(if auto_pause {
        ExpiryAction::Pause
    } else {
        ExpiryAction::Kill
    });
    if auto_pause && body.auto_pause_memory == Some(false) {
        lifecycle.expiry_pause_kind = Some(PauseKind::FilesystemOnly);
    }
    lifecycle.auto_resume = Some(body.auto_resume.as_ref().is_some_and(|r| r.enabled));
    Ok(lifecycle)
}

/// Checks an environment under the native rules: at most 128 entries, names of `[A-Za-z_][A-Za-z0-9_]*`
/// and at most 256 bytes, values of at most 32,768 bytes, 131,072 bytes in all, and no reserved name.
pub fn check_env_vars(env: &HashMap<String, String>) -> Result<()> {
    for (name, value) in env {
        let b = name.as_bytes();
        let well_formed = !b.is_empty()
            && b.len() <= ENV_NAME_MAX_BYTES
            && (b[0].is_ascii_alphabetic() || b[0] == b'_')
            && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_');
        if !well_formed {
            return invalid(format!(
                "envVars: the name {name:?} is not 1 to 256 bytes of [A-Za-z_][A-Za-z0-9_]*"
            ));
        }
        if name.starts_with(RESERVED_ENV_PREFIX) {
            return invalid(format!("envVars: the name {name:?} is reserved"));
        }
        if value.len() > ENV_VALUE_MAX_BYTES {
            return invalid(format!(
                "envVars: the value of {name:?} is longer than 32,768 bytes"
            ));
        }
    }
    check_env(
        env.iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    )
    .context(InvalidFieldSnafu { field: "envVars" })
}

#[cfg(test)]
#[path = "create.test.rs"]
mod tests;

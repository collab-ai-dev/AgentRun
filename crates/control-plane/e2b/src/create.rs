//! The create translation: a `NewSandbox` as a native create, every field checked before any native
//! operation runs.

use std::collections::HashMap;

use agentrun_api::models::{
    BootSource, CreateSandboxRequest, CreateSource, ExpiryAction, LifecycleRequest, NetworkInput,
    PauseKind, RestoreFrom, RestoreSource, StartupRestore, boot_source, restore_source,
    startup_restore,
};
use agentrun_domain::{TTL_SECS_MAX, TemplatePin, check_env, check_labels};
use agentrun_identity::TenantId;
use snafu::ResultExt;

use crate::backend::{ResolvedTemplate, Startup};
use crate::config::DEFAULT_TIMEOUT_SECS;
use crate::egress::{self, Egress};
use crate::error::{FieldNotServedSnafu, InvalidFieldSnafu, Result, invalid};
use crate::mounts::Volumes;
use crate::template::template_pin;
use crate::wire::models::NewSandbox;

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
    /// The volumes it mounts.
    pub volumes: Volumes,
    /// The egress the create asks.
    pub egress: Egress,
}

impl CreatePlan {
    /// Translates a create's body for `caller`.
    pub fn new(body: NewSandbox, caller: TenantId) -> Result<Self> {
        if body.mcp.as_ref().is_some_and(asks_something) {
            return FieldNotServedSnafu { field: "mcp" }.fail();
        }
        if let Some(network) = &body.network {
            if network.mask_request_host.is_some() {
                return FieldNotServedSnafu {
                    field: "network.maskRequestHost",
                }
                .fail();
            }
            if network.rules.as_ref().is_some_and(asks_something) {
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
                check_labels(labels.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                    .context(InvalidFieldSnafu { field: "metadata" })?;
                Some(labels)
            }
            _ => None,
        };
        let env = match body.env_vars {
            Some(env) if !env.is_empty() => {
                check_env(env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
                    .context(InvalidFieldSnafu { field: "envVars" })?;
                Some(env)
            }
            _ => None,
        };
        let volumes = Volumes::parse(body.volume_mounts.as_deref().unwrap_or_default())?;
        let egress = egress::translate(body.allow_internet_access, body.network.as_ref())?;
        Ok(CreatePlan {
            template,
            alias: body.template_id,
            lifecycle,
            labels,
            env,
            volumes,
            egress,
        })
    }

    /// The native create of the plan: a start of the resolved `template` under `network`, its volumes bound
    /// to the version's mount slots.
    pub fn request(
        self,
        template: &ResolvedTemplate,
        network: NetworkInput,
    ) -> Result<CreateSandboxRequest> {
        let mounts = self.volumes.declared(&template.mount_slots)?;
        let mut request = CreateSandboxRequest::new(source(template, template.version.to_string()));
        request.lifecycle = Some(self.lifecycle);
        request.labels = self.labels;
        request.env = self.env;
        request.network = Some(network);
        if let Some((mounts, live_fs)) = mounts {
            request.mounts = Some(mounts);
            request.live_fs = Some(live_fs);
        }
        Ok(request)
    }
}

/// The start of a resolved template, spelled `reference`: a restore where a live node restores a startup
/// checkpoint of the version, otherwise a boot. The choice is made once, before the create: a restore that
/// failed is not repeated as a boot, for its caller would wait twice.
pub fn source(template: &ResolvedTemplate, reference: String) -> CreateSource {
    if template.startup == Startup::Restorable {
        restore(reference)
    } else {
        CreateSource::BootSource(BootSource::new(boot_source::Kind::Boot, reference))
    }
}

/// A restore of a startup checkpoint of the template spelled `reference`.
pub fn restore(reference: String) -> CreateSource {
    CreateSource::RestoreSource(RestoreSource::new(
        restore_source::Kind::Restore,
        RestoreFrom::StartupRestore(StartupRestore::new(startup_restore::Kind::Startup)),
        reference,
    ))
}

/// Whether the value of a field that is not served asks for anything: a map with no entry does not.
fn asks_something(value: &serde_json::Value) -> bool {
    value.as_object().is_none_or(|map| !map.is_empty())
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

#[cfg(test)]
#[path = "create.test.rs"]
mod tests;

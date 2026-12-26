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

use crate::backend::{ResolvedTemplate, Size, Startup};
use crate::config::DEFAULT_TIMEOUT_SECS;
use crate::egress::{self, Egress};
use crate::error::{FieldNotServedSnafu, InvalidFieldSnafu, OneSizeSnafu, Result, invalid};
use crate::mounts::Volumes;
use crate::template::template_pin;
use crate::wire::models::{NewSandbox, NewSandboxV2};

/// The seconds a sandbox gets where a create of a later release names none.
pub const DEFAULT_TIMEOUT_SECS_V2: u64 = 300;

/// The size a call names; a part it leaves out is the start's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AskedSize {
    /// `cpuCount`.
    pub vcpus: Option<u32>,
    /// `memoryMB`, in MiB.
    pub mem_mib: Option<u64>,
}

impl AskedSize {
    /// The size of a body's `cpuCount` and `memoryMB`.
    pub fn new(cpu_count: Option<u64>, memory_mb: Option<u64>) -> Result<Self> {
        let vcpus = match cpu_count.map(u32::try_from).transpose() {
            Ok(vcpus) => vcpus,
            Err(_) => return invalid("cpuCount: more vCPUs than any sandbox has"),
        };
        Ok(AskedSize {
            vcpus,
            mem_mib: memory_mb,
        })
    }

    /// The first field that names another size than `size`.
    pub fn differs_from(&self, size: Size) -> Option<&'static str> {
        if self.vcpus.is_some_and(|vcpus| vcpus != size.vcpus) {
            return Some("cpuCount");
        }
        let other_memory = self.mem_mib.is_some_and(|mem_mib| mem_mib != size.mem_mib);
        other_memory.then_some("memoryMB")
    }
}

/// How a create starts from its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// A restore of a startup checkpoint of the version.
    Restore,
    /// A boot of the version's disk, at the size named; a part that is `None` is the default.
    Boot(AskedSize),
}

/// A create of a later release as one of the qualified release, and the size it names.
pub fn of_v2(body: NewSandboxV2) -> Result<(NewSandbox, AskedSize)> {
    // Every field is named: one added later fails the build here, and is not dropped.
    let NewSandboxV2 {
        template_id,
        timeout,
        cpu_count,
        memory_mb,
        auto_pause,
        auto_pause_memory,
        auto_resume,
        paused_retention_seconds,
        secure,
        allow_internet_access,
        network,
        metadata,
        env_vars,
        mcp,
        volume_mounts,
    } = body;
    if paused_retention_seconds.is_some() {
        return FieldNotServedSnafu {
            field: "pausedRetentionSeconds",
        }
        .fail();
    }
    let size = AskedSize::new(cpu_count, memory_mb)?;
    let body = NewSandbox {
        template_id,
        timeout: Some(timeout.unwrap_or(DEFAULT_TIMEOUT_SECS_V2)),
        auto_pause,
        auto_pause_memory,
        auto_resume,
        secure,
        allow_internet_access,
        network,
        metadata,
        env_vars,
        mcp,
        volume_mounts,
    };
    Ok((body, size))
}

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

    /// The native create of the plan: the `start` of the resolved `template` under `network`, its volumes
    /// bound to the version's mount slots.
    pub fn request(
        self,
        template: &ResolvedTemplate,
        start: Start,
        network: NetworkInput,
    ) -> Result<CreateSandboxRequest> {
        let mounts = self.volumes.declared(&template.mount_slots)?;
        let mut request = CreateSandboxRequest::new(source(start, template.version.to_string()));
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

/// How a create of `size` starts from the resolved `template`: a restore where a live node restores a startup
/// checkpoint of the version that has the size, otherwise a boot. The choice is made once, before the create:
/// a restore that failed is not repeated as a boot, for its caller would wait twice.
pub fn start(template: &ResolvedTemplate, size: AskedSize) -> Result<(Startup, Start)> {
    if template.startup != Startup::Restorable {
        return Ok((template.startup, Start::Boot(size)));
    }
    // A size nothing states is not the one that is named.
    let other = match template.size {
        Some(has) => size.differs_from(has),
        None => match (size.vcpus, size.mem_mib) {
            (Some(_), _) => Some("cpuCount"),
            (None, Some(_)) => Some("memoryMB"),
            (None, None) => None,
        },
    };
    let Some(field) = other else {
        return Ok((Startup::Restorable, Start::Restore));
    };
    if !template.boots {
        return OneSizeSnafu {
            field,
            template: template.version.to_string(),
            has: match template.size {
                Some(has) => format!("{} vCPUs and {} MiB", has.vcpus, has.mem_mib),
                None => "a size of its own".to_owned(),
            },
        }
        .fail();
    }
    // What the create leaves out stays as the version's start has it.
    let boot = AskedSize {
        vcpus: size.vcpus.or(template.size.map(|has| has.vcpus)),
        mem_mib: size.mem_mib.or(template.size.map(|has| has.mem_mib)),
    };
    Ok((Startup::OtherSize, Start::Boot(boot)))
}

/// The native source of `start`, of the template spelled `reference`.
pub fn source(start: Start, reference: String) -> CreateSource {
    match start {
        Start::Restore => restore(reference),
        Start::Boot(size) => {
            let mut boot = BootSource::new(boot_source::Kind::Boot, reference);
            boot.vcpus = size.vcpus;
            boot.mem_mib = size.mem_mib;
            CreateSource::BootSource(boot)
        }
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

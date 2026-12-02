//! A node-configured template's startup checkpoint: the template booted at a shape, ready, its
//! `before_checkpoint` hook run, captured, and the build sandbox ended. A start of the template
//! from its startup checkpoint is a restore of that capture; until one exists it answers
//! `snapshot_not_ready`.
//!
//! - A build runs synchronously in its caller's place; a build of a template whose build runs is
//!   refused, retryable. A later build replaces the earlier checkpoint, which is released once
//!   the new one is recorded.
//! - The build sandbox belongs to the node's own tenant, which no tenant bearer names: the
//!   checkpoint is the template's, restored by every tenant that starts it.
//! - The record is kept in the node database's metadata, by template name.

use agentrun_domain::{SandboxClass, SandboxLimits, Size};
use agentrun_identity::{ArtifactId, OperationId, SandboxId, SemanticDigest, TenantId, Uuid};
use agentrun_node_store::WriterUse;
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::Engine;
use crate::entry::{CreateRequest, LifecyclePolicy, Mutation, SnapshotRequest, StartSource};
use crate::error::{EngineError, Result, StoreSnafu};

/// The metadata key prefix of a template's startup checkpoint.
const KEY_PREFIX: &str = "startup-checkpoint:";

/// The node's own tenant: the owner of what the node builds for itself, `00000000`, which no
/// tenant bearer names.
pub fn node_tenant() -> Result<TenantId> {
    TenantId::from_value(0).ok_or_else(|| EngineError::invalid("the node's own tenant"))
}

/// A template's startup checkpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StartupCheckpoint {
    /// The template.
    pub template: String,
    /// The checkpoint a start of the template restores.
    pub artifact_id: ArtifactId,
    /// The vCPUs it was built at.
    pub vcpus: u32,
    /// The memory it was built at, in MiB.
    pub mem_mib: u64,
    /// When it was built, Unix milliseconds.
    pub built_at_ms: i64,
}

/// A build's place: a template's build at a time; leaving gives the place back.
struct Building<'a> {
    builds: &'a parking_lot::Mutex<ahash::AHashSet<String>>,
    template: String,
}

impl Drop for Building<'_> {
    fn drop(&mut self) {
        self.builds.lock().remove(&self.template);
    }
}

fn key(template: &str) -> String {
    format!("{KEY_PREFIX}{template}")
}

fn mutation(operation: OperationId, what: &str) -> Mutation {
    Mutation {
        operation_id: operation,
        digest: SemanticDigest::of_bytes(format!("{what}:{operation}").as_bytes()),
        run: None,
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The startup checkpoint of `template`, where one was built.
    pub fn startup_checkpoint(&self, template: &str) -> Result<Option<StartupCheckpoint>> {
        self.core.check_alive()?;
        let text = self
            .core
            .store
            .node()
            .read(|view| view.metadata(&key(template)))
            .context(StoreSnafu)?;
        text.map(|text| {
            serde_json::from_str(&text).map_err(|error| EngineError::Record {
                what: "a startup checkpoint",
                error,
                location: snafu::location!(),
            })
        })
        .transpose()
    }

    /// The checkpoint a start of `template` from its startup checkpoint restores; refused
    /// `snapshot_not_ready` until one exists.
    pub fn startup_artifact(&self, template: &str) -> Result<ArtifactId> {
        self.startup_checkpoint(template)?
            .map(|startup| startup.artifact_id)
            .ok_or_else(|| EngineError::SnapshotNotReady {
                template: template.to_owned(),
                location: snafu::location!(),
            })
    }

    /// Builds the startup checkpoint of the held template `template` at `size`: a boot, ready,
    /// captured with its `before_checkpoint` hook run, then ended. A build during another build
    /// of the template is refused, retryable; an aborting hook fails the build.
    pub fn build_startup(&self, template: &str, size: Size) -> Result<StartupCheckpoint> {
        let core = &self.core;
        core.check_alive()?;
        if core.assembly.resolve_template(template).is_err() {
            return Err(EngineError::TemplateNotFound {
                template: template.to_owned(),
                location: snafu::location!(),
            });
        }
        if !core.startup_builds.lock().insert(template.to_owned()) {
            return Err(EngineError::recovering(format!(
                "a startup build of {template} runs: retry once it ended"
            )));
        }
        let _building = Building {
            builds: &core.startup_builds,
            template: template.to_owned(),
        };
        let sandbox = SandboxId::standalone_create(node_tenant()?, core.identity.node_tag());
        let operation = OperationId::from_uuid(Uuid::now_v7());
        let request = CreateRequest {
            sandbox_id: sandbox,
            placement_operation_id: None,
            target_instance: None,
            not_after_ms: None,
            budget: core.settings.max_create_budget,
            digest: SemanticDigest::of_bytes(format!("startup:{template}:{operation}").as_bytes()),
            source: StartSource::Template {
                reference: template.to_owned(),
            },
            size: Some(size),
            vcpus_resize: None,
            mem_resize: None,
            class: SandboxClass::LatencySensitive,
            limits: SandboxLimits::UNLIMITED,
            lifecycle: LifecyclePolicy::default(),
            labels: std::collections::BTreeMap::new(),
            metadata: std::collections::BTreeMap::new(),
            disk_mib: None,
        };
        self.create(request)?;
        let captured = self.snapshot(
            sandbox,
            SnapshotRequest {
                mutation: mutation(operation, "startup-capture"),
                hook_timeout_ms: None,
            },
        );
        // The build sandbox ends whatever the capture did; a kill that is not recorded yet is
        // recorded by the sweep.
        let kill = OperationId::from_uuid(Uuid::now_v7());
        if let Err(error) = self.kill(sandbox, mutation(kill, "startup-end")) {
            tracing::warn!(%sandbox, %error, "a startup build's sandbox did not end");
        } else if let Err(error) = self.delete_row(sandbox, None) {
            tracing::debug!(%sandbox, %error, "a startup build's row stays until the sweep");
        }
        let captured = captured?;
        let startup = StartupCheckpoint {
            template: template.to_owned(),
            artifact_id: captured.artifact_id,
            vcpus: size.vcpus(),
            mem_mib: size.mem_mib(),
            built_at_ms: core.now_ms(),
        };
        let earlier = self.startup_checkpoint(template)?;
        let text = serde_json::to_string(&startup).map_err(|error| EngineError::Record {
            what: "a startup checkpoint",
            error,
            location: snafu::location!(),
        })?;
        core.store
            .node()
            .write(WriterUse::Metadata, |txn| {
                txn.put_metadata(&key(template), &text)
            })
            .context(StoreSnafu)?;
        if let Some(earlier) = earlier.filter(|earlier| earlier.artifact_id != startup.artifact_id)
            && let Err(error) = self.release_artifact(node_tenant()?, earlier.artifact_id)
        {
            tracing::warn!(template, %error, "an earlier startup checkpoint was not released");
        }
        Ok(startup)
    }
}

#[cfg(test)]
#[path = "startup.test.rs"]
mod tests;

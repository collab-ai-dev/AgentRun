//! What the node's guests cannot be asked, refused before anything of the request is taken. A
//! guest whose agent has no such step would refuse it late, after its VM ran, or carry it out in
//! part. The guests of a node are of one runtime, so its profile answers for each of them.

use agentrun_artifact_format::{GuestOperation, GuestProfile};
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, Engine};
use crate::entry::warm::WarmSpec;
use crate::entry::{CreateRequest, StartOptions, StartSource};
use crate::error::{EngineError, Result};

fn unsupported(what: String) -> EngineError {
    EngineError::Unsupported {
        what,
        location: snafu::location!(),
    }
}

impl<D: Driver + 'static> Core<D> {
    /// The profile of the node's guests.
    pub(crate) fn guest_profile(&self) -> &'static GuestProfile {
        self.settings.guest_profile()
    }

    /// Refuses `operation` where the node's guests cannot do it.
    pub(crate) fn admit_operation(&self, operation: GuestOperation) -> Result<()> {
        self.guest_profile().require(operation).map_err(unsupported)
    }

    /// Refuses a lifecycle whose expiry pauses as `expiry_pause_kind` says, where that captures
    /// the disks alone and the node's guests cannot be captured so.
    pub(crate) fn admit_expiry(&self, expiry_pause_kind: Option<&str>) -> Result<()> {
        match expiry_pause_kind {
            Some(crate::entry::disk_pause::FILESYSTEM_ONLY) => {
                self.admit_operation(GuestOperation::DiskSnapshot)
            }
            _ => Ok(()),
        }
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Refuses a create that asks its guest for what the node's guests cannot do. Answers the
    /// options it starts under where they are not the given ones: the period of replicas is the
    /// tenant's, for all its sandboxes, and a guest that has none runs without.
    pub(crate) fn admit_create(
        &self,
        request: &CreateRequest,
        warm: Option<&WarmSpec>,
        options: &StartOptions,
    ) -> Result<Option<StartOptions>> {
        let core = &self.core;
        let profile = core.guest_profile();
        if profile.refuses.is_empty() {
            return Ok(None);
        }
        let start = match (&options.start, &request.source) {
            (Some(start), _) => Some(start.clone()),
            (None, StartSource::Template { reference }) => self.template_start(reference),
            (None, _) => None,
        };
        let start = start.as_ref();
        let of_start = |key: &str| {
            start
                .and_then(|start| start.get(key))
                .is_some_and(|part| match part {
                    serde_json::Value::Array(items) => !items.is_empty(),
                    serde_json::Value::Object(members) => members.values().any(|v| !v.is_null()),
                    _ => false,
                })
        };
        let asked = [
            (GuestOperation::WarmStart, warm.is_some()),
            (
                GuestOperation::Mount,
                !options.mounts.is_empty()
                    || options.disk_versions.is_some()
                    || options.durable_version.is_some()
                    || !options.toolkits.is_empty(),
            ),
            // Not the disk's size: every placement names what it charged for the disk, and such a
            // guest's disk is its image's whatever that was.
            (
                GuestOperation::Resize,
                request.vcpus_resize.is_some() || request.mem_resize.is_some(),
            ),
            (
                GuestOperation::TemplateStart,
                of_start("argv") || options.restart_application,
            ),
            (GuestOperation::Hooks, of_start("hooks")),
            (
                GuestOperation::Environment,
                !options.environment.is_empty() || of_start("env"),
            ),
        ];
        for (operation, _) in asked.into_iter().filter(|(_, asked)| *asked) {
            core.admit_operation(operation)?;
        }
        // A guest whose agent gives no memory back has no guard over it either.
        if options.early_kill.is_some() && !profile.reclaim {
            return Err(unsupported(
                "the guest runtime does not support a memory guard".to_owned(),
            ));
        }
        core.admit_expiry(request.lifecycle.expiry_pause_kind.as_deref())?;
        let unprotected =
            options.replica_period_secs.is_some() && !profile.admits(GuestOperation::Replica);
        Ok(unprotected.then(|| StartOptions {
            replica_period_secs: None,
            ..options.clone()
        }))
    }
}

#[cfg(test)]
#[path = "guest_operations.test.rs"]
mod tests;

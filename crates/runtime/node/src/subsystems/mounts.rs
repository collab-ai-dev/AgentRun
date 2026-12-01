//! The engine's mount plane over the node's mount plane (`agentrun-mounts`): whether a sandbox
//! can be captured, by its live mounts' capture policy; its live mounts released before a
//! capture and acquired again after one the guest runs on from; and its teardown once its run
//! ended.
//!
//! The mounts of each sandbox are told to the adapter when its create sets them up
//! ([`PlaneMounts::attach`]); a sandbox the adapter was told nothing of has no mount.

use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::{ExecutionGeneration, OperationId, SandboxId, Tenancy};
use agentrun_mounts::{
    AdmissionRequest, CaptureKind, Declaration, LiveFsCapture, MountError, MountSet,
    RemountGeneration, StartKind, Verdict,
};
use agentrun_vmm_ir::GuestOs;
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::subsystems::{LiveMounts, MountPlane, MountRefusal, MountedLive};

/// The capture policy of live filesystems a start that names none takes.
const DEFAULT_LIVE_FS: LiveFsCapture = LiveFsCapture::DetachOnPause;

fn refusal(error: MountError) -> MountRefusal {
    match error {
        MountError::Infeasible {
            provider, reason, ..
        } if !reason.contains("does not register") => MountRefusal::NoRoom {
            provider,
            reason: reason.to_owned(),
        },
        MountError::Infeasible {
            provider, reason, ..
        } => MountRefusal::Infeasible {
            reason: format!("provider {provider}: {reason}"),
        },
        MountError::NodeInfeasible { what, reason, .. } => MountRefusal::Infeasible {
            reason: format!("{what}: {reason}"),
        },
        MountError::Invalid { .. }
        | MountError::Unsupported { .. }
        | MountError::NotCapturableRefusal { .. } => MountRefusal::Infeasible {
            reason: error.to_string(),
        },
        other => MountRefusal::Failed(BoxError::new(other)),
    }
}

/// A sandbox's mounts as its create set them up.
#[derive(Clone, Debug)]
struct Mounted {
    set: MountSet,
    policy: LiveFsCapture,
}

/// The engine's mount plane over the node's.
pub struct PlaneMounts {
    plane: Arc<agentrun_mounts::MountPlane>,
    mounted: Mutex<AHashMap<SandboxId, Mounted>>,
}

impl std::fmt::Debug for PlaneMounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlaneMounts")
            .field("sandboxes", &self.mounted.lock().len())
            .finish_non_exhaustive()
    }
}

impl PlaneMounts {
    /// The adapter over `plane`.
    pub fn new(plane: Arc<agentrun_mounts::MountPlane>) -> Self {
        PlaneMounts {
            plane,
            mounted: Mutex::new(AHashMap::new()),
        }
    }

    /// The node's mount plane.
    pub fn plane(&self) -> &Arc<agentrun_mounts::MountPlane> {
        &self.plane
    }

    /// Tells the adapter the mounts `sandbox`'s create set up, under `policy`.
    pub fn attach(&self, sandbox: SandboxId, set: MountSet, policy: LiveFsCapture) {
        self.mounted.lock().insert(sandbox, Mounted { set, policy });
    }

    fn mounted(&self, sandbox: &SandboxId) -> Option<Mounted> {
        self.mounted.lock().get(sandbox).cloned()
    }

    fn live(set: &MountSet) -> Vec<Declaration> {
        set.live().cloned().collect()
    }
}

impl MountPlane for PlaneMounts {
    fn capturable(&self, sandbox: SandboxId) -> Result<(), String> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Ok(());
        };
        match self
            .plane
            .check_capture(&mounted.set, mounted.policy, CaptureKind::UserPause)
        {
            Ok(Verdict::Allowed | Verdict::AllowedOnceUnheld) => Ok(()),
            Ok(Verdict::Refused(reason)) => Err(reason.as_str().to_owned()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn detach(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Ok(());
        };
        if mounted.policy == LiveFsCapture::DetachOnPause && mounted.set.live().next().is_some() {
            self.plane.release_live(sandbox).map_err(BoxError::new)?;
        }
        Ok(())
    }

    fn reattach(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Ok(());
        };
        let live = Self::live(&mounted.set);
        if mounted.policy == LiveFsCapture::DetachOnPause && !live.is_empty() {
            self.plane
                .resume_live(sandbox, &live, OperationId::new_create())
                .map_err(BoxError::new)?;
        }
        Ok(())
    }

    fn release(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        if self.mounted.lock().remove(&sandbox).is_none() {
            return Ok(());
        }
        self.plane
            .teardown(sandbox)
            .map(drop)
            .map_err(BoxError::new)
    }

    fn admit_live(&self, sandbox: SandboxId, mounts: &LiveMounts) -> Result<(), MountRefusal> {
        if mounts.is_empty() {
            return Ok(());
        }
        let policy = mounts.live_fs.unwrap_or(DEFAULT_LIVE_FS);
        let admitted = self
            .plane
            .admit(&AdmissionRequest {
                sandbox,
                start: StartKind::Take,
                template: &[],
                request: &mounts.mounts,
                live_fs: Some(policy),
                os: GuestOs::Linux,
                networked: true,
                on_expiry_pause: false,
                replication: false,
            })
            .map_err(refusal)?;
        self.attach(sandbox, admitted.set, policy);
        Ok(())
    }

    fn set_up_live(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        tenancy: Tenancy,
        generation: ExecutionGeneration,
    ) -> Result<MountedLive, BoxError> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Ok(MountedLive::default());
        };
        self.plane
            .prepare(sandbox, &mounted.set)
            .and_then(|()| self.plane.acquire(sandbox, operation))
            .and_then(|()| {
                self.plane
                    .arm(sandbox, RemountGeneration::new(tenancy, generation))
            })
            .map(|armed| MountedLive {
                forwards: armed
                    .forwards
                    .iter()
                    .map(|forward| (forward.gateway_port, forward.server_port))
                    .collect(),
                guest: armed.guest.live,
            })
            .map_err(BoxError::new)
    }

    fn activate(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        if self.mounted(&sandbox).is_none() {
            return Ok(());
        }
        self.plane.activate(sandbox).map_err(BoxError::new)
    }
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;

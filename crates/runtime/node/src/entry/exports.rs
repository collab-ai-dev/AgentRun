//! The export call: a tenant's toolkit added, read-only, under a running sandbox's export path.
//!
//! The owner runs it under the sandbox's lock, so an export never overlaps a capture. It holds
//! the image (fetched from the durable origin where the node lacks it), writes the export into
//! the row, adds the entry to the egress worker's table, and has the agent mount the tree of
//! exports at the export path (at the first export) and look the new name up through it. The
//! same toolkit and name again answers the exports as they are, after the table and the guest
//! are brought to the row again; so a call that a crash cut after its row commit is finished
//! by its retry. An export takes the count of entries before it as its index: the guest's
//! handles carry it.

use std::time::{Duration, Instant};

use agentrun_identity::{SandboxId, TenantId};
use agentrun_node_store::{NodeState, WriterUse};
use agentrun_vmm_driver::Driver;

use crate::engine::{Engine, section};
use crate::entry::live_row;
use crate::entry::reads::{ExportEntry, ExportsView};
use crate::entry::toolkits::{
    EXPORT_PORT, MAX_EXPORTS, ToolkitImageRef, export_entry, exports_of, toolkits_of,
};
use crate::error::{EngineError, NotFoundSnafu, Result};
use crate::kp;

/// The most entries of an admission's export table.
const MAX_TABLE_ENTRIES: usize = 24;

/// How long the worker and the guest each have to answer.
const STEP_BOUND: Duration = Duration::from_secs(30);

/// An export call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    /// The caller's tenant: another tenant's sandbox is not found.
    pub tenant: TenantId,
    /// The toolkit's artifact ID.
    pub toolkit: String,
    /// The directory name under the export path.
    pub name: String,
    /// The toolkit image's digest, `sha256:<hex>`.
    pub digest: String,
    /// Its size in bytes.
    pub size_bytes: u64,
    /// The copy of the image at the durable origin, where the cell names one.
    pub copy: Option<String>,
    /// The call's budget for the image's fetch.
    pub budget: Duration,
}

/// Whether `name` is one plain directory name.
fn check_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 255
        || name.contains('/')
        || name.contains('\0')
        || name == "."
        || name == ".."
    {
        return Err(EngineError::invalid(format!(
            "an export name `{name}` is not one directory name"
        )));
    }
    Ok(())
}

impl<D: Driver + 'static> Engine<D> {
    /// Adds the export `request` names to the running sandbox `sandbox`; answers its export
    /// path and every export.
    pub fn export(&self, sandbox: SandboxId, request: ExportRequest) -> Result<ExportsView> {
        let core = &self.core;
        core.check_alive()?;
        check_name(&request.name)?;
        let _lock = core.lock(sandbox, crate::engine::Access::Mutate)?;
        let entry = live_row(core, sandbox)?;
        if entry.record.tenant_id != request.tenant {
            return Err(NotFoundSnafu { sandbox }.build());
        }
        let mut view = exports_of(&entry);
        let Some(path) = view.export_path.clone() else {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "an export of a sandbox with no export path",
            ));
        };
        if entry.state != NodeState::Running {
            return Err(EngineError::conflict(sandbox, entry.state, "an export"));
        }
        let same = view
            .exports
            .iter()
            .find(|held| held.toolkit == request.toolkit || held.name == request.name)
            .cloned();
        let added = match same {
            Some(held) if held.toolkit == request.toolkit && held.name == request.name => held,
            Some(_) => {
                return Err(EngineError::conflict(
                    sandbox,
                    entry.state,
                    "an export of a toolkit under another name, or of a name for another toolkit",
                ));
            }
            None => {
                if view.exports.len() >= MAX_EXPORTS {
                    return Err(EngineError::conflict(
                        sandbox,
                        entry.state,
                        "an export past the sandbox's 16",
                    ));
                }
                let mounts = toolkits_of(&entry);
                let index = mounts.len() + view.exports.len();
                if index >= MAX_TABLE_ENTRIES {
                    return Err(EngineError::conflict(
                        sandbox,
                        entry.state,
                        "an export past the table's 24 entries",
                    ));
                }
                // The image first: a fetch that fails leaves nothing written.
                let deadline_ms = u64::try_from(core.now_ms())
                    .unwrap_or(0)
                    .saturating_add(u64::try_from(request.budget.as_millis()).unwrap_or(0));
                self.hold_toolkit(
                    &ToolkitImageRef {
                        digest: request.digest.clone(),
                        size_bytes: request.size_bytes,
                        copy: request.copy.clone(),
                    },
                    deadline_ms,
                )?;
                let added = ExportEntry {
                    toolkit: request.toolkit.clone(),
                    name: request.name.clone(),
                    digest: request.digest.clone(),
                    size_bytes: request.size_bytes,
                    copy: request.copy.clone(),
                    index: u32::try_from(index).unwrap_or(u32::MAX),
                };
                view.exports.push(added.clone());
                let mut draft = entry.to_draft();
                draft.updated_at_ms = core.now_ms();
                draft.record.exports = section(&view)?;
                let operation = agentrun_identity::OperationId::new_create();
                core.commit(&operation, WriterUse::Step, sandbox, Some(draft), &[], None)?;
                kp::kp_x1(&operation);
                added
            }
        };
        // The worker's table, then the guest: both answer the same again.
        let (_, admission) = crate::entry::admit::standing(core, &sandbox)?
            .filter(|(phase, _)| *phase == agentrun_net::AdmissionPhase::Open)
            .ok_or_else(|| EngineError::Recorded {
                operation: agentrun_identity::OperationId::new_create(),
                code: agentrun_error::InternalCode::NetworkUnavailable,
                message: format!("sandbox {sandbox} has no open admission to serve its exports"),
                retryable: true,
                location: snafu::location!(),
            })?;
        core.network
            .add_exports(
                &admission,
                &[export_entry(&added)],
                Instant::now() + STEP_BOUND,
            )
            .map_err(|reason| EngineError::Recorded {
                operation: agentrun_identity::OperationId::new_create(),
                code: agentrun_error::InternalCode::NetworkUnavailable,
                message: format!("the export server took no entry: {reason}"),
                retryable: true,
                location: snafu::location!(),
            })?;
        let (backend, generation) = core.live.filed(&sandbox).ok_or_else(|| {
            EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
        })?;
        let target = core
            .target(&entry, backend, generation)
            .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
        core.guest
            .mount_export(
                &target,
                EXPORT_PORT,
                &path,
                &request.name,
                Instant::now() + STEP_BOUND,
            )
            .map_err(|error| crate::restore::guest_failure(sandbox, error))?;
        Ok(view)
    }
}

#[cfg(test)]
#[path = "exports.test.rs"]
mod tests;

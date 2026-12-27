//! The export call: a tenant's toolkit added, read-only, under a running sandbox's export path.
//!
//! It holds the image first (fetched from the durable origin where the node lacks it). The rest it
//! does under the sandbox's lock, so an export never overlaps a capture: it writes the export into
//! the row, adds the entry to the egress worker's table, and has the agent mount the tree of
//! exports at the export path (at the first export) and look the new name up through it. The
//! same toolkit and name again answers the exports as they are, after the table and the guest
//! are brought to the row again; so a call that a crash cut after its row commit is finished
//! by its retry. An export takes the count of entries before it as its index: the guest's
//! handles carry it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{SandboxId, TenantId};
use agentrun_node_store::{NodeState, SandboxEntry, WriterUse};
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

impl<D: Driver + 'static> Engine<D> {
    /// Adds the export `request` names to the running sandbox `sandbox`; answers its export
    /// path and every export.
    pub fn export(&self, sandbox: SandboxId, request: ExportRequest) -> Result<ExportsView> {
        let core = &self.core;
        core.check_alive()?;
        agentrun_domain::check_export_name(&request.name)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let until = Instant::now() + request.budget;
        // The image first, and before the lock: a fetch that fails leaves nothing written, and one
        // that is slow keeps no kill or pause of the sandbox waiting.
        self.export_of(sandbox, &request)?;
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
        let _lock = core
            .lock_until(sandbox, crate::engine::Access::Mutate, until)?
            .ok_or_else(|| {
                unserved(format!(
                    "another operation of sandbox {sandbox} still goes on"
                ))
            })?;
        // What was found before the lock may have changed.
        let Exporting {
            entry,
            mut view,
            path,
            standing,
        } = self.export_of(sandbox, &request)?;
        let added = match standing {
            Some(held) => held,
            None => {
                let index = toolkits_of(&entry).len() + view.exports.len();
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
            .ok_or_else(|| {
                unserved(format!(
                    "sandbox {sandbox} has no open admission to serve its exports"
                ))
            })?;
        core.network
            .add_exports(
                &admission,
                &[export_entry(&added)],
                Instant::now() + STEP_BOUND,
            )
            .map_err(|reason| unserved(format!("the export server took no entry: {reason}")))?;
        let (backend, generation) = core.live.filed(&sandbox).ok_or_else(|| {
            EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
        })?;
        let target = core
            .target(&entry, backend, generation)
            .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
        // A key of this call alone: the guest answers one it knows as it did then, a refusal too.
        let key = agentrun_identity::OperationId::new_create().to_string();
        core.guest
            .mount_export(
                &target,
                EXPORT_PORT,
                &path,
                &request.name,
                &key,
                Instant::now() + STEP_BOUND,
            )
            .map_err(|error| crate::restore::guest_failure(sandbox, error))?;
        Ok(view)
    }

    /// What the export `request` finds of its sandbox, or why it is refused. One that finds its
    /// sandbox on the move is asked again: the node it moves to takes the export.
    fn export_of(&self, sandbox: SandboxId, request: &ExportRequest) -> Result<Exporting> {
        let core = &self.core;
        let entry = live_row(core, sandbox)?;
        if entry.record.tenant_id != request.tenant {
            return Err(NotFoundSnafu { sandbox }.build());
        }
        let refused = |what: &'static str| Err(EngineError::conflict(sandbox, entry.state, what));
        let view = exports_of(&entry);
        let Some(path) = view.export_path.clone() else {
            return refused("an export of a sandbox with no export path");
        };
        if core.mobility.is_moving(&sandbox)
            || entry.state == NodeState::Paused && self.handoff_of(&sandbox)?.is_some()
        {
            return Err(EngineError::ArchiveSettling {
                sandbox,
                reason: "it moves to another node".to_owned(),
                location: snafu::location!(),
            });
        }
        if entry.state != NodeState::Running {
            return refused("an export");
        }
        let standing = view
            .exports
            .iter()
            .find(|held| held.toolkit == request.toolkit || held.name == request.name)
            .cloned();
        match &standing {
            Some(held) if held.toolkit != request.toolkit || held.name != request.name => {
                return refused(
                    "an export of a toolkit under another name, or of a name for another toolkit",
                );
            }
            Some(_) => {}
            None if view.exports.len() >= MAX_EXPORTS => {
                return refused("an export past the sandbox's 16");
            }
            None if toolkits_of(&entry).len() + view.exports.len() >= MAX_TABLE_ENTRIES => {
                return refused("an export past the table's 24 entries");
            }
            None => {}
        }
        Ok(Exporting {
            entry,
            view,
            path,
            standing,
        })
    }
}

/// An export the node cannot serve now, and may in a moment.
fn unserved(message: String) -> EngineError {
    EngineError::Recorded {
        operation: agentrun_identity::OperationId::new_create(),
        code: agentrun_error::InternalCode::NetworkUnavailable,
        message,
        retryable: true,
        location: snafu::location!(),
    }
}

/// What an export finds of its sandbox.
struct Exporting {
    entry: Arc<SandboxEntry>,
    view: ExportsView,
    path: String,
    /// The same export, made before.
    standing: Option<ExportEntry>,
}

/// Has the guest of `target` hold the export path of `start`: the exports a run before this one
/// had, each looked up through the tree, once the run's admission is `served`; else the empty
/// placeholder. Each guest mount is asked for under `key`.
pub(crate) fn place<D: Driver + 'static>(
    core: &crate::engine::Core<D>,
    target: &crate::subsystems::GuestTarget,
    start: &crate::entry::toolkits::ToolkitStart,
    key: &str,
    served: bool,
    deadline: Instant,
) -> Result<()> {
    let Some(path) = &start.export_path else {
        return Ok(());
    };
    let placed = match start.exports.as_slice() {
        exports if served && !exports.is_empty() => exports.iter().try_for_each(|export| {
            core.guest
                .mount_export(target, EXPORT_PORT, path, &export.name, key, deadline)
        }),
        _ => core
            .guest
            .place_placeholders(target, std::slice::from_ref(path), deadline),
    };
    placed.map_err(|error| crate::restore::guest_failure(target.sandbox_id, error))
}

#[cfg(test)]
#[path = "exports.test.rs"]
pub(crate) mod tests;

//! The node's mount plane as the control process composes it: the providers the node file
//! names, the mount ledger over the node store, the plane's settings, the engine's adapter over
//! the plane, and the plane's reconciliation at start.
//!
//! - Host directories, external sockets and the scratch bases (`scratch-bases/` of the first
//!   data directory) are registered always; the exporter where `vmm.virtiofsd` names a binary;
//!   one live mount provider per `mounts.providers.<name>` that this build can serve.
//! - The ledger is the node store's `mount_sessions` and `mount_attachments`, bound to the
//!   store once the engine over it exists ([`NodeMounts::bind`]).
//! - Each sandbox's scratch deltas go to `scratch-deltas/` of the first data directory; no scratch
//!   disk is larger than the guest volume the node sells.
//! - Reconciliation runs after inventory and before the settling phase ([`NodeMounts::start`]):
//!   a session's outcome depends on whether a VM still holds its device. A failed pass runs again
//!   after 1 s doubling to 60 s; until one reads the whole ledger, a start that declares a device
//!   mount is refused, retryable.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_domain::ProviderName;
use agentrun_identity::SandboxId;
use agentrun_mounts::credential::Credentials;
use agentrun_mounts::declaration::ScratchFs;
use agentrun_mounts::reconcile::{ReconcileReport, reconcile_retry_delay};
use agentrun_mounts::scratch::{
    BaseFormatter, MkfsFormatter, SCRATCH_BASES_DIR, ScratchBases, SparseDeltas,
};
use agentrun_mounts::{LiveProviderSpec, MountError, PlaneSettings, Provider, Providers};
use agentrun_node::subsystems::{MountPlane, PlaneMounts, StoreLedger};
use agentrun_node::{Engine, EngineSettings, InventoryReport, SettleReport};
use agentrun_node_config::{MountProvider, NodeConfiguration};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::{Backend, HostPath};

use crate::error::{DaemonError, Result, boxed};

/// The directory of each sandbox's scratch deltas, under the first data directory.
pub const SCRATCH_DELTAS_DIR: &str = "scratch-deltas";

/// The live mount providers a build serves: the provider of each `mounts.providers.<name>`.
pub trait LiveProviders: Send + Sync {
    /// The provider `name` that `settings` configure; none where this build serves no provider
    /// of its kind.
    fn provider(&self, name: &ProviderName, settings: &MountProvider) -> Option<Arc<dyn Provider>>;
}

/// The live mount providers of this build: none. No mount server ships with it, so a provider
/// the node file names is not registered, and a start that names it is refused as infeasible
/// before any side effect, which placement remembers.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLiveProviders;

impl LiveProviders for NoLiveProviders {
    fn provider(
        &self,
        _name: &ProviderName,
        _settings: &MountProvider,
    ) -> Option<Arc<dyn Provider>> {
        None
    }
}

/// The base of a scratch disk on a backend whose guests mount none (the simulated one): a sparse
/// file of the size, which nothing formats.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnformattedBases;

impl BaseFormatter for UnformattedBases {
    fn format(&self, _fs: ScratchFs, _file: &Path) -> std::result::Result<(), String> {
        Ok(())
    }
}

/// What the mount plane is composed of beside the node file.
#[derive(Clone, Debug)]
pub struct MountInputs<'a> {
    /// The node file.
    pub configuration: &'a NodeConfiguration,
    /// What the node's backend serves.
    pub matrix: &'a agentrun_vmm_ir::CapabilityMatrix,
    /// The first data directory.
    pub data_dir: &'a Path,
    /// The guest volume the node sells, in bytes.
    pub sellable_disk_bytes: u64,
}

/// The node's mount plane, the ledger it writes, and the engine's adapter over it.
#[derive(Debug)]
pub struct NodeMounts {
    plane: Arc<agentrun_mounts::MountPlane>,
    ledger: Arc<StoreLedger>,
    adapter: Arc<PlaneMounts>,
}

fn host_path(path: &Path) -> Result<HostPath> {
    HostPath::from_path(path).map_err(boxed("name a directory of the mount plane"))
}

impl NodeMounts {
    /// The mount plane of the node `driver` runs on, over the settings the engine is built with.
    pub fn compose<D: Driver>(
        configuration: &NodeConfiguration,
        driver: &D,
        data_dir: &Path,
        settings: &EngineSettings,
    ) -> Result<NodeMounts> {
        NodeMounts::compose_with(
            &MountInputs {
                configuration,
                matrix: driver.capabilities(),
                data_dir,
                sellable_disk_bytes: settings.ceiling.disk_mib().saturating_mul(1 << 20),
            },
            &NoLiveProviders,
        )
    }

    /// The mount plane of `inputs`, its live mount providers built by `live`.
    pub fn compose_with(inputs: &MountInputs<'_>, live: &dyn LiveProviders) -> Result<NodeMounts> {
        let configuration = inputs.configuration;
        let simulated = inputs.matrix.backend == Backend::Simulated;
        let formatter: Arc<dyn BaseFormatter> = if simulated {
            Arc::new(UnformattedBases)
        } else {
            Arc::new(MkfsFormatter::default())
        };
        let bases = ScratchBases::new(
            host_path(&inputs.data_dir.join(SCRATCH_BASES_DIR))?,
            formatter,
        );
        let mut providers = Providers::new(Arc::new(bases));
        if let Some(virtiofsd) = &configuration.vmm.virtiofsd {
            providers =
                providers.with_exporter(Arc::new(agentrun_mounts::exporter::Exporter::new(
                    virtiofsd.clone(),
                    exporter_dir(&configuration.node.run_dir),
                )));
        }
        for (name, settings) in &configuration.mounts.providers {
            let name = ProviderName::parse(name).map_err(boxed("read mounts.providers"))?;
            match live.provider(&name, settings) {
                Some(provider) => {
                    providers = providers.with_live(
                        name,
                        LiveProviderSpec {
                            driver: provider_driver(settings).to_owned(),
                            max_mounts: settings.max_mounts,
                            node_local: false,
                        },
                        provider,
                    );
                }
                None => tracing::warn!(
                    provider = %name,
                    "this build serves no live mount provider of the kind the node file names; \
                     a start that names it is refused as infeasible"
                ),
            }
        }
        let plane_settings = PlaneSettings::new(
            host_path(&inputs.data_dir.join(SCRATCH_DELTAS_DIR))?,
            inputs.sellable_disk_bytes,
        );
        let ledger = Arc::new(StoreLedger::new());
        let plane = Arc::new(agentrun_mounts::MountPlane::new(
            Arc::clone(&ledger) as _,
            providers,
            Credentials::new(configuration.mounts.credentials_dir.clone()),
            Arc::new(SparseDeltas),
            inputs.matrix.clone(),
            plane_settings,
        ));
        let adapter = Arc::new(PlaneMounts::new(Arc::clone(&plane)));
        Ok(NodeMounts {
            plane,
            ledger,
            adapter,
        })
    }

    /// The engine's mount plane.
    pub fn engine_plane(&self) -> Arc<dyn MountPlane> {
        Arc::clone(&self.adapter) as _
    }

    /// The node's mount plane.
    pub fn plane(&self) -> &Arc<agentrun_mounts::MountPlane> {
        &self.plane
    }

    /// Binds the ledger to the node store of `engine`, which is built over this plane, and reads
    /// back the mounts each sandbox holds, before inventory ends a run.
    pub fn bind<D: Driver + 'static>(&self, engine: &Engine<D>) -> Result<()> {
        if !self.ledger.bind(engine) {
            return Err(DaemonError::refused(
                "the mount ledger is bound to another engine",
            ));
        }
        if let Err(error) = self.adapter.recover() {
            // The pass that reads the whole ledger reads them back.
            tracing::warn!(%error, "the mounts sandboxes hold were not read back yet");
        }
        Ok(())
    }

    /// One reconciliation pass against the VMs `engine` holds after inventory; a pass that read
    /// the whole ledger reads back the mounts each sandbox holds.
    pub fn reconcile<D: Driver + 'static>(
        &self,
        engine: &Engine<D>,
    ) -> std::result::Result<ReconcileReport, MountError> {
        let holding: HashSet<SandboxId> = engine
            .live_vms()
            .into_iter()
            .map(|(sandbox, _, _)| sandbox)
            .chain(
                engine
                    .launches_held()
                    .into_iter()
                    .map(|(_, sandbox)| sandbox),
            )
            .collect();
        let report = self
            .plane
            .reconcile(&|sandbox: &SandboxId| holding.contains(sandbox))?;
        if let Err(error) = self.adapter.recover() {
            tracing::warn!(%error, "the mounts sandboxes hold were not read back");
        }
        Ok(report)
    }

    /// Reconciles once; where the pass fails, runs it again on a thread of its own after 1 s
    /// doubling to 60 s until one reads the whole ledger or the engine halts. Answers whether the
    /// first pass did.
    pub fn reconcile_at_start<D: Driver + 'static>(self: &Arc<Self>, engine: &Engine<D>) -> bool {
        match self.reconcile(engine) {
            Ok(report) => {
                tracing::info!(?report, "mount sessions reconciled");
                return true;
            }
            Err(error) => tracing::warn!(%error, "a mount reconciliation pass failed"),
        }
        let mounts = Arc::clone(self);
        let engine = engine.clone();
        let spawned = std::thread::Builder::new()
            .name("mount-reconcile".to_owned())
            .spawn(move || {
                let mut failures = 1u32;
                while engine.is_alive() && !mounts.plane.is_reconciled() {
                    std::thread::sleep(reconcile_retry_delay(failures));
                    match mounts.reconcile(&engine) {
                        Ok(report) => tracing::info!(?report, "mount sessions reconciled"),
                        Err(error) => {
                            failures = failures.saturating_add(1);
                            tracing::warn!(%error, failures, "a mount reconciliation pass failed");
                        }
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "no thread runs the mount reconciliation again");
        }
        false
    }

    /// The engine's recovery with the mount plane's reconciliation in its place: inventory, the
    /// reconciliation of the mount sessions, then the settling phase within its deadline.
    pub fn start<D: Driver + 'static>(
        self: &Arc<Self>,
        engine: &Engine<D>,
    ) -> agentrun_node::Result<(InventoryReport, SettleReport)> {
        let inventory = engine.recover()?;
        self.reconcile_at_start(engine);
        let settled = engine.settle(engine.settings().settle_deadline);
        Ok((inventory, settled))
    }
}

/// Where the exporter's daemons keep their sockets and owner manifests: the run directory, which
/// a host reboot clears as the node store forgets the mount ledger.
pub fn exporter_dir(run_dir: &Path) -> PathBuf {
    run_dir.join("virtiofsd")
}

/// The driver a provider's sessions name.
fn provider_driver(settings: &MountProvider) -> &'static str {
    match settings.kind {
        agentrun_node_config::ProviderKind::S3 => "s3",
    }
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;

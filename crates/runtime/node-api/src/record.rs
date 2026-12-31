//! A sandbox row as the wire answers it: the node record of the node control API, the ready
//! answer of a resume or a rollback, and the public record of a standalone node.
//!
//! The engine runs no native network yet: a row's effective network is the binding of a run that
//! holds none (no requirement, no restriction, the packet profile).

use std::collections::HashMap;

use agentrun_api::models as public;
use agentrun_identity::{SemanticDigest, canon};
use agentrun_internal_api::models as internal;
use agentrun_launch::Resource;
use agentrun_node::{Engine, SandboxView};
use agentrun_node_store::{
    ChargeClass, ExpiryAction, LifecycleRecord, NodeState, ServedFrom, StartKind,
};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::error::{EncodeSnafu, NodeApiError, Result};

/// The node a record names as its owner, and how it is reached.
#[derive(Clone, Debug)]
pub(crate) struct Owner {
    /// The node.
    pub(crate) node_id: String,
    /// The incarnation.
    pub(crate) instance: agentrun_identity::Uuid,
    /// The backend the node runs.
    pub(crate) backend: internal::NodeBackend,
    /// The data-plane address.
    pub(crate) data_plane: String,
}

impl Owner {
    /// The owner of a node's records.
    pub(crate) fn of<D: Driver + 'static>(engine: &Engine<D>, data_plane: &str) -> Self {
        let identity = engine.identity();
        let backend = match engine.driver().capabilities().backend.as_str() {
            "firecracker" => internal::NodeBackend::Firecracker,
            "cloud-hypervisor" => internal::NodeBackend::CloudHv,
            _ => internal::NodeBackend::Simulated,
        };
        Owner {
            node_id: identity.node_id().to_string(),
            instance: identity.instance().uuid(),
            backend,
            data_plane: data_plane.to_owned(),
        }
    }

    fn key(&self) -> internal::NodeInstanceKey {
        internal::NodeInstanceKey {
            node_id: self.node_id.clone(),
            instance_uid: self.instance,
        }
    }
}

/// A UUID of its one text spelling.
pub(crate) fn parse_uuid(what: &str, text: &str) -> Result<agentrun_identity::Uuid> {
    agentrun_identity::Uuid::parse(text)
        .map_err(|_| NodeApiError::invalid(format!("{what} is not a UUID")))
}

/// The node state's lifecycle on the wire: its stored name.
pub(crate) fn lifecycle_state(state: NodeState) -> internal::NodeSandboxLifecycle {
    use NodeState as S;
    use internal::NodeSandboxLifecycle as L;
    match state {
        S::Creating => L::Creating,
        S::Restoring => L::CreatingFromArtifact,
        S::Warm => L::Warm,
        S::Running => L::Running,
        S::Snapshotting => L::Snapshotting,
        S::Forking => L::Forking,
        S::Pausing => L::Pausing,
        S::Paused => L::PausedLocalReady,
        S::Archiving => L::Archiving,
        S::Resuming => L::Resuming,
        S::RollingBack => L::RollingBack,
        S::Killing => L::Killing,
        S::Quarantined => L::Quarantined,
        S::Ended => L::TerminalLocal,
    }
}

/// The node state a wire lifecycle names.
pub(crate) fn node_state(state: internal::NodeSandboxLifecycle) -> NodeState {
    use NodeState as S;
    use internal::NodeSandboxLifecycle as L;
    match state {
        L::Creating => S::Creating,
        L::CreatingFromArtifact => S::Restoring,
        L::Warm => S::Warm,
        L::Running => S::Running,
        L::Snapshotting => S::Snapshotting,
        L::Forking => S::Forking,
        L::Pausing => S::Pausing,
        L::PausedLocalReady => S::Paused,
        L::Archiving => S::Archiving,
        L::Resuming => S::Resuming,
        L::RollingBack => S::RollingBack,
        L::Killing => S::Killing,
        L::Quarantined => S::Quarantined,
        L::TerminalLocal => S::Ended,
    }
}

/// The public state of a node state; an ended row answers `killing`, the last state a client
/// sees of a run that ended.
pub(crate) fn public_state(state: NodeState) -> public::SandboxState {
    use NodeState as S;
    use public::SandboxState as P;
    match state {
        S::Creating | S::Warm => P::Creating,
        S::Restoring => P::Restoring,
        S::Running => P::Running,
        S::Snapshotting => P::Snapshotting,
        S::Forking => P::Forking,
        S::Pausing => P::Pausing,
        S::Paused => P::Paused,
        S::Archiving => P::Archiving,
        S::Resuming => P::Resuming,
        S::RollingBack => P::RollingBack,
        S::Killing | S::Ended => P::Killing,
        S::Quarantined => P::Quarantined,
    }
}

/// A value of a generated enumeration by its wire spelling; `None` for a spelling it lacks.
pub(crate) fn spelled<T: serde::de::DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).ok()
}

/// A model of another document's model of the same shape.
pub(crate) fn same_shape<T: serde::Serialize, U: serde::de::DeserializeOwned>(
    what: &'static str,
    value: &T,
) -> Result<U> {
    let value = serde_json::to_value(value).context(EncodeSnafu { what })?;
    serde_json::from_value(value)
        .map_err(|error| NodeApiError::invalid(format!("{what} does not convert: {error}")))
}

fn lifecycle(record: &LifecycleRecord) -> internal::LifecyclePolicy {
    internal::LifecyclePolicy {
        ttl_secs: record.ttl_secs,
        on_expiry: Some(match record.on_expiry {
            ExpiryAction::Kill => internal::ExpiryAction::Kill,
            ExpiryAction::Pause => internal::ExpiryAction::Pause,
        }),
        auto_resume: Some(record.auto_resume),
        expiry_pause_kind: record.expiry_pause_kind.as_deref().and_then(spelled),
        idle_timeout_secs: record.idle_timeout_secs,
    }
}

/// The binding of a run that holds no native network.
pub(crate) fn no_network() -> Result<internal::NodeEffectiveNetwork> {
    let policy = internal::NetworkPolicyBinding {
        mandatory_epoch: 0,
        ceiling: None,
        restrictions: Vec::new(),
        grants: None,
        inline_digest: None,
    };
    let value = serde_json::to_value(&policy).context(EncodeSnafu {
        what: "a network binding",
    })?;
    let bytes = canon(&value).map_err(|error| NodeApiError::invalid(error.to_string()))?;
    Ok(internal::NodeEffectiveNetwork {
        egress_mode: internal::EgressMode::Native,
        policy_digest: SemanticDigest::of_bytes(&bytes).to_string(),
        required_capabilities: Vec::new(),
        adapter_profile_version: 1,
        inspection: internal::NetworkInspectionProfile::Packet,
        policy,
        binding_revision: 1,
        dns: None,
    })
}

/// The network a row's record states: the digest and the revision in force, and the rest as
/// the binding's caller stated it. A run with no native network states the empty binding; so
/// does a binding that keeps no statement, under its own digest.
fn effective_network(
    entry: &agentrun_node_store::SandboxEntry,
) -> Result<internal::NodeEffectiveNetwork> {
    match stated_network(entry)? {
        Some(network) => Ok(network),
        None => no_network(),
    }
}

/// The network a row's record states, where its run holds one.
pub(crate) fn stated_network(
    entry: &agentrun_node_store::SandboxEntry,
) -> Result<Option<internal::NodeEffectiveNetwork>> {
    let Some(row) = agentrun_node::row_network(entry) else {
        return Ok(None);
    };
    let stated = row
        .stated
        .and_then(|stated| serde_json::from_value::<internal::NodeEffectiveNetwork>(stated.0).ok());
    let mut network = match stated {
        Some(network) => network,
        None => no_network()?,
    };
    network.policy_digest = row.policy_digest;
    network.binding_revision = row.revision;
    Ok(Some(network))
}

/// The recording a row's create asked for, as the archive of the sandbox carries it to the node
/// that resumes it.
fn diagnostics(ask: agentrun_node::DiagnosticsAsk) -> internal::SandboxDiagnosticsRequest {
    internal::SandboxDiagnosticsRequest {
        enabled: true,
        period_secs: ask.period_secs,
        top_n: ask.top_n,
        watermark_percent: ask.watermark_percent,
        include_cmdline: Some(ask.include_cmdline),
    }
}

fn served_from(served: ServedFrom) -> internal::ServedFrom {
    match served {
        ServedFrom::Warm => internal::ServedFrom::Warm,
        ServedFrom::Snapshot => internal::ServedFrom::Snapshot,
        ServedFrom::Template => internal::ServedFrom::Template,
    }
}

/// How a row's create was served, on the wire.
pub(crate) fn served_from_of(view: &SandboxView) -> Option<internal::ServedFrom> {
    view.entry().record.served_from.map(served_from)
}

/// The disk a row's sandbox holds, in MiB: what it is charged while it may hold a VM.
pub(crate) fn disk_mib<D: Driver + 'static>(engine: &Engine<D>, view: &SandboxView) -> u64 {
    engine
        .with_book(|book| {
            book.charge_in(&view.entry().record, ChargeClass::Full)
                .get(Resource::Disk)
        })
        .max(1)
}

/// What the engine knows of a run beside its row.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Beside {
    /// The disk its row is charged.
    pub(crate) disk_mib: u64,
    /// What its scratch disks are charged beside it.
    pub(crate) scratch_mib: u64,
    /// When its last replica was committed.
    pub(crate) replicated_at: Option<i64>,
}

/// What `engine` knows of the run of `view` beside its row; it reads no store.
pub(crate) fn beside<D: Driver + 'static>(engine: &Engine<D>, view: &SandboxView) -> Beside {
    let scratch_mib = agentrun_node::scratch_mib_of(&view.entry().record);
    Beside {
        // The root's alone: a resume elsewhere sizes its root by it.
        disk_mib: disk_mib(engine, view).saturating_sub(scratch_mib).max(1),
        scratch_mib,
        replicated_at: engine.replicated_at_ms(view),
    }
}

/// Whether the row stands on a checkpoint of its disks alone, which resumes by a cold boot.
pub(crate) fn disks_alone(view: &SandboxView) -> bool {
    view.entry()
        .record
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.memory_form == "filesystem_only")
}

/// The pause kind and the resume mode of a checkpoint.
fn pause_shape(view: &SandboxView) -> (internal::PauseKind, internal::ResumeMode) {
    if disks_alone(view) {
        (
            internal::PauseKind::FilesystemOnly,
            internal::ResumeMode::ColdBoot,
        )
    } else {
        (
            internal::PauseKind::Memory,
            internal::ResumeMode::MemoryRestore,
        )
    }
}

/// The node record of a row.
pub(crate) fn node_record(
    view: &SandboxView,
    owner: &Owner,
    known: Beside,
) -> Result<internal::NodeSandboxRecord> {
    let entry = view.entry();
    let record = &entry.record;
    let size = view.size();
    let paused = matches!(entry.state, NodeState::Paused | NodeState::Archiving);
    let mem_resize = record
        .mem_resize
        .map(|resize| {
            same_shape(
                "a memory resize",
                &agentrun_api::models::MemResize::from(resize),
            )
        })
        .transpose()?;
    let (mounts, live_fs) = agentrun_node::row_live_mounts(entry)
        .map(|kept| crate::start::kept_mounts(&kept))
        .transpose()?
        .unzip();
    let toolkits = agentrun_node::row_toolkits(entry)
        .map(|kept| crate::start::kept_toolkits(&kept))
        .unwrap_or_default();
    let kept = agentrun_node::row_kept_versions(entry)?;
    Ok(internal::NodeSandboxRecord {
        sandbox_id: entry.sandbox_id.to_string(),
        execution_id: view.execution_id().map(|id| id.uuid()),
        tenant_id: record.tenant_id.to_string(),
        template_ref: record.start.template_version.clone().unwrap_or_default(),
        tools_image: record.tools_image.clone(),
        envd: agentrun_node::EnvdRun::of(record).map(|run| {
            let defaults = run.defaults();
            internal::SandboxSdkDaemon {
                user: defaults.user,
                cwd: defaults.workdir,
            }
        }),
        backend: owner.backend,
        cpu_template: if record.cpu_template.is_empty() {
            "default".to_owned()
        } else {
            record.cpu_template.clone()
        },
        state: lifecycle_state(entry.state),
        tenancy: record.tenancy.0.to_string(),
        owner: owner.key(),
        seq: entry.seq.map_or(1, |seq| seq.0.max(1)).to_string(),
        resources: internal::ResourceRequest {
            vcpus: size.vcpus(),
            mem_mib: size.mem_mib(),
            disk_mib: known.disk_mib,
            scratch_mib: (known.scratch_mib > 0).then_some(known.scratch_mib),
        },
        vcpus_max: record.vcpus_max,
        mem_resize,
        class: match record.class() {
            agentrun_domain::SandboxClass::LatencySensitive => {
                internal::SandboxClass::LatencySensitive
            }
            agentrun_domain::SandboxClass::BestEffort => internal::SandboxClass::BestEffort,
        },
        limits: same_shape("limits", &record.limits())?,
        diagnostics: agentrun_node::row_diagnostics(entry).map(diagnostics),
        memory_guard: record
            .early_kill
            .map(|early_kill| internal::SandboxMemoryGuardRequest { early_kill }),
        idle_reclaim: record
            .idle_reclaim
            .map(|ask| internal::SandboxIdleReclaimRequest {
                after_secs: ask.after_secs(),
                min_growth_mib: Some(ask.min_growth_mib()),
                max_cpu_millicores: Some(ask.max_cpu_millicores()),
            }),
        labels: record.labels.clone().into_iter().collect::<HashMap<_, _>>(),
        effective_lifecycle: lifecycle(&record.lifecycle),
        effective_network: effective_network(entry)?,
        pause_kind: paused.then_some(pause_shape(view).0),
        resume_mode: paused.then_some(pause_shape(view).1),
        checkpoint_artifact_id: view.checkpoint().map(|id| id.to_string()),
        memory_base: record.memory_base.map(|base| base.to_string()),
        application_start: None,
        warm_key: view.warm_key(),
        end_reason: record.end_reason.as_deref().and_then(spelled),
        ended_here: record.ended_here,
        archive_in_flight: record.commit_may_land.then_some(true),
        mounts,
        kept_versions: kept.any().then_some(internal::NodeKeptVersions {
            data_disk: kept.data_disk,
            root: kept.root,
        }),
        live_fs,
        toolkit_mounts: toolkits.mounts,
        export_path: toolkits.export_path,
        exports: toolkits.exports,
        replica_period_secs: record.replica_period_secs,
        replicated_at: known.replicated_at,
        created_at: record.created_at_ms,
        updated_at: entry.updated_at_ms,
        expires_at: expires_at(view),
    })
}

/// The running deadline a record states; the largest value while none runs.
fn expires_at(view: &SandboxView) -> i64 {
    view.deadline_ms()
}

/// The outcome of the application's start on a create served `served` by a start of `kind`:
/// started where the caller had it replaced, or where a boot launched the one its template
/// declares; restored where the guest runs on as its checkpoint or its stock held it; none
/// where a boot had none to launch.
fn start_outcome(
    served: Option<ServedFrom>,
    kind: StartKind,
    application: bool,
    restarted: bool,
) -> internal::ApplicationStart {
    match (served, kind) {
        _ if restarted => internal::ApplicationStart::Started,
        (Some(ServedFrom::Warm), _) | (_, StartKind::Restore) => {
            internal::ApplicationStart::Restored
        }
        (_, StartKind::Boot) if application => internal::ApplicationStart::Started,
        (_, StartKind::Boot) => internal::ApplicationStart::None,
    }
}

/// The node record a create or a take answers: the row, with the outcome of its application's
/// start. `restarted` where the caller asked for the application replaced.
pub(crate) fn created_record(
    view: &SandboxView,
    owner: &Owner,
    known: Beside,
    restarted: bool,
) -> Result<internal::NodeSandboxRecord> {
    let mut record = node_record(view, owner, known)?;
    record.application_start = Some(created_start(view, restarted));
    Ok(record)
}

/// The outcome of the application's start on the create or the take that made `view`.
fn created_start(view: &SandboxView, restarted: bool) -> internal::ApplicationStart {
    let row = &view.entry().record;
    start_outcome(
        row.served_from,
        row.start.kind,
        view.boots_application(),
        restarted,
    )
}

/// The outcome of the application's start on a resume or a rollback of `view`: a cold boot starts
/// the application as a boot does.
fn resumed_start(view: &SandboxView, restarted: bool) -> internal::ApplicationStart {
    if restarted || disks_alone(view) {
        internal::ApplicationStart::Started
    } else {
        internal::ApplicationStart::Restored
    }
}

/// The ready answer of a resume, a rollback or an archived restore: the row as it stands.
/// `restarted` where the caller asked for the application replaced, which the ready guest then
/// started anew.
pub(crate) fn resume_ready(
    view: &SandboxView,
    owner: &Owner,
    known: Beside,
    restarted: bool,
) -> Result<internal::NodeResumeReady> {
    let mut sandbox = node_record(view, owner, known)?;
    sandbox.application_start = Some(resumed_start(view, restarted));
    Ok(internal::NodeResumeReady {
        sandbox,
        resume_mode: pause_shape(view).1,
        data_plane: internal::DataPlaneEndpoint {
            mode: internal::data_plane_endpoint::Mode::Redirect,
            endpoint: owner.data_plane.clone(),
            protocol: internal::data_plane_endpoint::Protocol::SandboxVsockHttpUpgradeV1,
        },
    })
}

/// The public record a standalone node's create answers, a fork's child among them: the row, with
/// what served it and the outcome of its application's start, which no other answer has.
/// `restarted` where the caller asked for the application replaced.
pub(crate) fn public_created(
    view: &SandboxView,
    owner: &Owner,
    known: Beside,
    restarted: bool,
) -> Result<public::Sandbox> {
    let mut sandbox = public_sandbox(view, owner, known)?;
    sandbox.served_from = served_from_of(view)
        .map(|served| same_shape("a source", &served))
        .transpose()?;
    sandbox.application_start = Some(same_shape(
        "an application's start",
        &created_start(view, restarted),
    )?);
    Ok(sandbox)
}

/// The public record a standalone node's resume or rollback answers: the row, with the outcome of
/// its application's start.
pub(crate) fn public_resumed(
    view: &SandboxView,
    owner: &Owner,
    known: Beside,
    restarted: bool,
) -> Result<public::Sandbox> {
    let mut sandbox = public_sandbox(view, owner, known)?;
    sandbox.application_start = Some(same_shape(
        "an application's start",
        &resumed_start(view, restarted),
    )?);
    Ok(sandbox)
}

/// The public record of a row on a standalone node.
pub(crate) fn public_sandbox(
    view: &SandboxView,
    owner: &Owner,
    known: Beside,
) -> Result<public::Sandbox> {
    let node = node_record(view, owner, known)?;
    let entry = view.entry();
    let deadline = view.deadline_ms();
    Ok(public::Sandbox {
        sandbox_id: node.sandbox_id,
        tenant_id: node.tenant_id,
        template: node.template_ref,
        tools_image: node.tools_image,
        state: public_state(entry.state),
        archived: false,
        execution_id: node.execution_id.map(|id| id.to_string()),
        backend: same_shape("a backend", &node.backend)?,
        cpu_template: Some(node.cpu_template),
        vcpus: node.resources.vcpus,
        mem_mib: node.resources.mem_mib,
        disk_mib: node.resources.disk_mib,
        vcpus_resize: node
            .vcpus_max
            .map(|max_vcpus| public::VcpusResize { max_vcpus }),
        mem_resize: node
            .mem_resize
            .as_ref()
            .map(|resize| same_shape("a memory resize", resize))
            .transpose()?,
        class: same_shape("a class", &node.class)?,
        limits: same_shape("limits", &node.limits)?,
        labels: node.labels,
        effective_lifecycle: same_shape("a lifecycle", &node.effective_lifecycle)?,
        effective_network: public::EffectiveNetwork {
            egress_mode: same_shape("an egress mode", &node.effective_network.egress_mode)?,
            adapter_profile_version: node.effective_network.adapter_profile_version,
            inspection: same_shape("an inspection", &node.effective_network.inspection)?,
            policy_digest: node.effective_network.policy_digest,
            policy: public::NetworkPolicySelection {
                restrictions: Vec::new(),
                grants: None,
                inline: None,
            },
            dns: node
                .effective_network
                .dns
                .as_ref()
                .map(|dns| same_shape("a network's DNS servers", dns))
                .transpose()?,
            binding_revision: node.effective_network.binding_revision,
        },
        pause_kind: node
            .pause_kind
            .map(|kind| same_shape("a pause kind", &kind))
            .transpose()?,
        resume_mode: node
            .resume_mode
            .map(|mode| same_shape("a resume mode", &mode))
            .transpose()?,
        checkpoint_artifact_id: node.checkpoint_artifact_id,
        survives_node_failure: false,
        replicated_at_ms: None,
        served_from: None,
        connect_ticket: None,
        ticket_expires_at: None,
        application_start: None,
        mounts: node
            .mounts
            .filter(|mounts| !mounts.is_empty())
            .map(|mounts| same_shape("mounts", &mounts))
            .transpose()?,
        // A standalone node knows no toolkit: its creates name none.
        toolkits: None,
        exports: None,
        data_plane: (!owner.data_plane.is_empty() && entry.state == NodeState::Running).then(
            || public::DataPlane {
                mode: public::data_plane::Mode::Redirect,
                endpoint: owner.data_plane.clone(),
                protocol: public::data_plane::Protocol::SandboxVsockHttpUpgradeV1,
            },
        ),
        created_at_ms: u64::try_from(entry.record.created_at_ms).unwrap_or(0),
        updated_at_ms: u64::try_from(entry.updated_at_ms).unwrap_or(0),
        expires_at_ms: (deadline != i64::MAX && entry.state.has_deadline())
            .then(|| u64::try_from(deadline).unwrap_or(0)),
    })
}

#[cfg(test)]
#[path = "record.test.rs"]
mod tests;

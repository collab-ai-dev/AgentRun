//! The bodies of the node-to-cell calls, built from what the node holds, and the node's reading
//! of their answers. The transport and the node's credential are the composing binary's.
//!
//! - Registration (`nodes/register`): the node's identity, addresses, tag, catalog, what it
//!   sells and its capabilities, nothing that changes per beat ([`NodeApi::registration`]). An
//!   accepted answer is adopted in order: the node marks its tag accepted, holds every
//!   condemnation the answer carries that is not purged (a decided one claims nothing, and the
//!   copies it dooms are read no more), then clears a tag conflict
//!   ([`NodeApi::adopt_registration`]). A tag bound to another node is drawn again before acceptance ([`NodeApi::redraw_tag`]); a node ID
//!   bound to another tag closes the admission fence ([`NodeApi::tag_conflict`]).
//! - Archives (`archives:commit`, `archives:abandon`, `archives:fail`): from the paused row, the
//!   checkpoint's record as its seal wrote it, and its publication's status.
//! - Durable disk versions (`disk-versions:commit`): from the version's record in its store.
//! - The lists of disk versions (`disk-versions:report`, `disk-versions:roster`): what changed of
//!   them, and the digest of each.
//!
//! The node records no compatibility or boot fingerprint of a checkpoint: each is the canonical
//! digest of what the node does record (the backend, the CPU template and the agent wire; the
//! boot shape), so two checkpoints the node could restore alike carry the same one.

use std::collections::HashMap;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{CopyId, NodeTag, ObjectDigest, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::policies::PolicyCatalog;
use agentrun_node::subsystems::ArchiveAttempt;
use agentrun_node::versions::{CommitAnswer, ListChange, RosterPage, VersionCommit};
use agentrun_node::{
    CondemnationMode, CondemnedObject, Engine, FenceReason, LaneKind, PublicationStatus,
    VersionView,
};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::error::{LaunchSnafu, NodeApiError, Result};
use crate::record::{Owner, beside, node_record, same_shape};
use crate::server::NodeApi;
use crate::start::{digest_of, inline_content};

/// The expiry a commit states: a running handoff's is the deadline its run had at the stop,
/// which the target keeps; any other is the row's `row`.
fn committed_expiry(handoff: Option<&agentrun_node::HandoffRecord>, row: i64) -> i64 {
    handoff
        .and_then(|handoff| handoff.running_deadline_ms)
        .unwrap_or(row)
}

/// The keys of a node record a restore specification carries.
const SPEC_KEYS: [&str; 22] = [
    "template_ref",
    "tools_image",
    "envd",
    "backend",
    "cpu_template",
    "resources",
    "class",
    "limits",
    "labels",
    "effective_lifecycle",
    "effective_network",
    "created_at",
    "vcpus_max",
    "mem_resize",
    "mounts",
    "live_fs",
    "toolkit_mounts",
    "export_path",
    "exports",
    "diagnostics",
    "memory_guard",
    "idle_reclaim",
];

/// The restore specification of a node record: its keys a restore carries. The record of a sandbox
/// that keeps disk versions has none.
pub(crate) fn restore_spec(
    record: &internal::NodeSandboxRecord,
) -> Result<internal::SandboxRestoreSpec> {
    // The specification carries no versions, and a restore lays no disk that keeps them: a
    // sandbox restored from it would have lost its data disk without a word.
    if record.kept_versions.is_some() {
        return Err(NodeApiError::unsupported(format!(
            "a restore of sandbox {}: it keeps disk versions, which stay on its node",
            record.sandbox_id
        )));
    }
    let value = serde_json::to_value(record)
        .map_err(|error| NodeApiError::invalid(format!("a node record: {error}")))?;
    let kept: serde_json::Map<String, serde_json::Value> = value
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, value)| SPEC_KEYS.contains(&key.as_str()) && !value.is_null())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    serde_json::from_value(serde_json::Value::Object(kept))
        .map_err(|error| NodeApiError::invalid(format!("a restore specification: {error}")))
}

fn backend_name(backend: internal::NodeBackend) -> &'static str {
    match backend {
        internal::NodeBackend::Firecracker => "firecracker",
        internal::NodeBackend::CloudHv => "cloud-hv",
        internal::NodeBackend::Simulated => "simulated",
    }
}

/// The fingerprint of what restores a checkpoint: the backend, its CPU template and its agent's
/// wire.
fn compatibility(backend: &str, cpu_template: &str, agent_wire: &str) -> Result<String> {
    let compatibility = HashMap::from([
        ("backend", backend.to_owned()),
        ("cpu_template", cpu_template.to_owned()),
        ("agent_wire", agent_wire.to_owned()),
    ]);
    Ok(digest_of("a compatibility", &compatibility)?.to_string())
}

/// A checkpoint the node sealed, as an operation's disposition names it: its identity, what
/// restores it, and the incarnation that sealed it.
pub(crate) fn sealed_descriptor<D: Driver + 'static>(
    engine: &Engine<D>,
    owner: &Owner,
    artifact: &agentrun_identity::ArtifactId,
) -> Result<internal::SealedArtifactDescriptor> {
    let checkpoint = engine.checkpoint_record(artifact)?;
    let agent_wire = format!("{}.0", checkpoint.agent_wire);
    Ok(internal::SealedArtifactDescriptor {
        artifact_id: artifact.to_string(),
        tenant_id: artifact.tenant().to_string(),
        compatibility_fingerprint: compatibility(
            backend_name(owner.backend),
            &checkpoint.cpu_template,
            &agent_wire,
        )?,
        cpu_template: checkpoint.cpu_template.clone(),
        restore_format: agentrun_node::restore_format_of(&checkpoint.restore_format),
        agent_wire,
        memory_base: checkpoint.memory_base.map(|base| base.to_string()),
        boot_fingerprint: digest_of("a boot shape", &checkpoint.boot_shape)?.to_string(),
        origin: internal::NodeInstanceKey {
            node_id: owner.node_id.clone(),
            instance_uid: owner.instance,
        },
        operation_id: checkpoint.operation_id.uuid(),
    })
}

/// The copies a publication's root binds, as a transition names them for the store to bind; none
/// where no origin holds the publication.
pub(crate) fn copy_list<T>(
    copies: &[T],
    parts: impl Fn(&T) -> (String, String, bool),
) -> Option<Vec<internal::ObjectCopyRef>> {
    (!copies.is_empty()).then(|| {
        copies
            .iter()
            .map(|copy| {
                let (name, copy, new) = parts(copy);
                internal::ObjectCopyRef {
                    name,
                    copy,
                    new: Some(new),
                }
            })
            .collect()
    })
}

/// The archived checkpoint as the commit names it.
fn archive_artifact<D: Driver + 'static>(
    engine: &Engine<D>,
    owner: &Owner,
    attempt: &ArchiveAttempt,
    status: Option<&PublicationStatus>,
) -> Result<internal::ArchiveArtifact> {
    let checkpoint = engine.checkpoint_record(&attempt.artifact)?;
    let content = status
        .and_then(|status| status.content.as_ref())
        .ok_or_else(|| {
            NodeApiError::invalid(format!(
                "the archive of {} has no encoded publication",
                attempt.artifact
            ))
        })?;
    let manifest: internal::ArtifactManifest = serde_json::from_str(&content.manifest)
        .map_err(|error| NodeApiError::invalid(format!("the archive's manifest: {error}")))?;
    let backend = backend_name(owner.backend);
    let agent_wire = format!("{}.0", checkpoint.agent_wire);
    let copies: Vec<_> = status.iter().flat_map(|s| s.bound_copies()).collect();
    Ok(internal::ArchiveArtifact {
        artifact_id: attempt.artifact.to_string(),
        pause_operation_id: checkpoint.operation_id.uuid(),
        manifest,
        manifest_digest: content.manifest_digest.to_string(),
        compatibility_fingerprint: compatibility(backend, &checkpoint.cpu_template, &agent_wire)?,
        cpu_template: checkpoint.cpu_template.clone(),
        // The format of the capture, so a restore of the archive is placed on a node that reads
        // it: this node may write another one since.
        restore_format: agentrun_node::restore_format_of(&checkpoint.restore_format),
        agent_wire,
        memory_base: checkpoint.memory_base.map(|base| base.to_string()),
        boot_fingerprint: digest_of("a boot shape", &checkpoint.boot_shape)?.to_string(),
        vcpus: checkpoint.size.vcpus(),
        mem_mib: checkpoint.size.mem_mib(),
        disk_mib: checkpoint.disk_mib,
        durable_locations: attempt.location.iter().cloned().collect(),
        memory_chain: content
            .memory_chain
            .as_ref()
            .map(|chain| internal::MemoryChainRef {
                document_digest: chain.to_string(),
            }),
        rootfs_chain: content
            .rootfs_chain
            .as_ref()
            .map(|chain| internal::RootfsChainRef {
                document_digest: chain.to_string(),
            }),
        object_digests: copies.iter().map(|copy| copy.name.to_string()).collect(),
        copies: copy_list(&copies, |c| (c.name.to_string(), c.copy.to_string(), c.new)),
        object_count: status
            .and_then(PublicationStatus::object_count)
            .unwrap_or(content.objects),
    })
}

/// Where the node is reached, as its registration states it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NodeAddresses {
    /// The control listener, as a URL (`https://host:port`).
    pub control: String,
    /// The data-plane listener, as a URL.
    pub data_plane: String,
    /// The fact and placement listener, as `host:port`; none where the node serves no facts.
    pub fact: Option<String>,
}

/// The longest beat a registration states, in seconds.
const MAX_BEAT_SECS: u64 = 300;

fn condemnation_mode(mode: internal::CondemnationMode) -> CondemnationMode {
    match mode {
        internal::CondemnationMode::DryRun => CondemnationMode::DryRun,
        internal::CondemnationMode::Observe => CondemnationMode::Observe,
        internal::CondemnationMode::Enforce => CondemnationMode::Enforce,
    }
}

impl<D: Driver + 'static> NodeApi<D> {
    /// The node's registration: its incarnation, tag and `addresses`, its catalog, what it sells
    /// and its capabilities, its restore format, memory backends and root realizations, its
    /// network as `network` states it and its CPU as `cpu` names it (the node fills the
    /// templates), sent at `sent_at_ms`.
    pub fn registration(
        &self,
        addresses: &NodeAddresses,
        network: internal::NetworkCapability,
        cpu: internal::NodeCpuLabel,
        sent_at_ms: i64,
    ) -> Result<internal::NodeRegistrationRequest> {
        let shared = self.shared();
        let engine = &shared.engine;
        let settings = &shared.settings;
        let identity = engine.identity();
        let allocatable = engine
            .settings()
            .ceiling
            .to_resource_vector()
            .context(LaunchSnafu)?
            .iter()
            .map(|(name, quantity)| (name.as_str().to_owned(), quantity))
            .collect();
        let wire = shared.catalog.wire();
        let (current_template, qualified_templates) =
            crate::facts::inventory::cpu_templates(engine, settings);
        let mut remote_memory = settings.memory_backends.clone();
        remote_memory.sort();
        remote_memory.dedup();
        let mut rootfs = settings.root_realizations.clone();
        rootfs.sort();
        rootfs.dedup();
        Ok(internal::NodeRegistrationRequest {
            instance: internal::NodeInstanceKey {
                node_id: identity.node_id().to_string(),
                instance_uid: identity.instance().uuid(),
            },
            node_tag: identity.node_tag().to_string(),
            control_address: addresses.control.clone(),
            data_plane_address: addresses.data_plane.clone(),
            fact_address: addresses.fact.clone(),
            beat_interval_secs: settings.beat_interval.as_secs().clamp(1, MAX_BEAT_SECS),
            sent_at: sent_at_ms,
            catalog: internal::NodeResourceCatalog {
                revision: wire.revision.max(1),
                descriptors: wire
                    .descriptors
                    .iter()
                    .map(|descriptor| descriptor.name.clone())
                    .collect(),
            },
            // What the node's network reaches moves while the node serves: its facts state it.
            capabilities: crate::facts::inventory::capabilities(engine, settings, &[]),
            allocatable,
            network,
            cpu: internal::NodeCpuLabel {
                current_template,
                qualified_templates,
                ..cpu
            },
            restore_format: Some(crate::facts::inventory::restore_format(engine)),
            remote_memory,
            rootfs,
            peer: settings.peer_endpoint.get(),
        })
    }

    /// Adopts an accepted registration, in order: the tag is accepted (never drawn again), every
    /// condemnation the answer carries that is not purged is held, a decided one by the copies it
    /// dooms, then a tag conflict clears, so that nothing admitted after it reads a doomed copy.
    /// Answers the condemnations held. A failure leaves the node unregistered and its fence as it
    /// was, and the registration is sent again.
    pub async fn adopt_registration(
        &self,
        answer: &internal::NodeRegistrationAccepted,
    ) -> Result<usize> {
        let condemnations = answer
            .condemnations
            .iter()
            .filter(|held| {
                held.state != internal::CondemnationState::Purged && held.purged_at.is_none()
            })
            .map(Held::of)
            .collect::<Result<Vec<Held>>>()?;
        self.shared()
            .run(LaneKind::Mutations, move |engine| {
                engine.identity().accept_tag(engine.store())?;
                let held = condemnations.len();
                for condemnation in condemnations {
                    condemnation.hold(engine)?;
                }
                engine.fence().clear(FenceReason::TagConflict);
                Ok(held)
            })
            .await
    }

    /// Draws the node's tag again, as a registration that found it bound to another node does
    /// before the cell accepted it; refused once accepted.
    pub async fn redraw_tag(&self) -> Result<NodeTag> {
        self.shared()
            .run(LaneKind::Mutations, |engine| {
                Ok(engine.identity().redraw_tag(engine.store())?)
            })
            .await
    }

    /// The cell found the node ID bound to another tag: the admission fence closes until a later
    /// registration is accepted.
    pub fn tag_conflict(&self) {
        self.shared().engine.fence().close(FenceReason::TagConflict);
    }

    /// The node's network policy catalog, where a source of the cell fills it.
    pub fn policy_catalog(&self) -> Option<PolicyCatalog> {
        self.shared().settings.policies.clone()
    }

    /// `archives:commit` of `attempt`, whose attempt the node names `attempt_id`.
    pub fn archive_commit(
        &self,
        attempt: &ArchiveAttempt,
        attempt_id: Uuid,
    ) -> Result<internal::ArchiveCommitRequest> {
        let shared = self.shared();
        let engine = &shared.engine;
        let view = engine.get(attempt.sandbox)?;
        let record = node_record(&view, &shared.owner, beside(engine, &view))?;
        let status = engine.publication_status(attempt.artifact)?;
        let restore_spec = restore_spec(&record)?;
        Ok(internal::ArchiveCommitRequest {
            sandbox_id: attempt.sandbox.to_string(),
            operation_id: attempt.operation.map(|operation| operation.uuid()),
            tenancy: attempt.tenancy.to_string(),
            archive_attempt_id: attempt_id,
            commit_not_after: attempt.commit_not_after_ms,
            network_policy_content: inline_content(
                shared.settings.policies.as_ref(),
                &restore_spec.effective_network,
            )?,
            artifact: archive_artifact(engine, &shared.owner, attempt, status.as_ref())?,
            resume_mode: record
                .resume_mode
                .unwrap_or(internal::ResumeMode::MemoryRestore),
            restore_spec,
            expires_at: committed_expiry(attempt.handoff.as_ref(), record.expires_at),
        })
    }
}

/// A condemnation a registration's answer carries, as the node holds it.
struct Held {
    origin: String,
    id: u64,
    mode: CondemnationMode,
    /// It was decided without this node: what it names is being deleted, and no claim is asked.
    decided: bool,
    objects: Vec<CondemnedObject>,
}

impl Held {
    fn of(held: &internal::Condemnation) -> Result<Self> {
        let decided = held.state == internal::CondemnationState::Decided;
        let doomed: ahash::AHashSet<&String> = held.doomed.iter().collect();
        let taken = held
            .candidates
            .iter()
            .filter(|candidate| !decided || doomed.contains(&candidate.key));
        Ok(Held {
            origin: held.origin_id.clone(),
            id: held.condemnation_id,
            mode: condemnation_mode(held.mode),
            decided,
            objects: condemned(taken)?,
        })
    }

    fn hold<D: Driver + 'static>(self, engine: &Engine<D>) -> Result<()> {
        if self.decided {
            engine.hold_decision(&self.origin, self.id, self.mode, self.objects)?;
        } else {
            engine.hold_condemnation(&self.origin, self.id, self.mode, self.objects)?;
        }
        Ok(())
    }
}

/// The objects of a condemnation at the copies it takes.
pub(crate) fn condemned<'a>(
    objects: impl IntoIterator<Item = &'a internal::CondemnedObject>,
) -> Result<Vec<CondemnedObject>> {
    objects
        .into_iter()
        .map(|object| {
            let copies = object.copies.iter().map(|copy| {
                CopyId::parse(copy)
                    .map_err(|_| NodeApiError::invalid(format!("{copy:?} is no copy's ID")))
            });
            Ok(CondemnedObject {
                key: object.key.clone(),
                copies: copies.collect::<Result<_>>()?,
            })
        })
        .collect()
}

/// The canonical root a handoff's peers read: the one its publication kept for them, else (a
/// publication an earlier process sent) the one its durable location
/// `origin://<origin>/roots/sha256:<hex>.<copy>` names.
pub(crate) fn handoff_root(attempt: &ArchiveAttempt) -> Option<String> {
    attempt.held_root.clone().or_else(|| {
        attempt
            .location
            .as_deref()
            .and_then(|location| location.split_once("/roots/"))
            .and_then(|(_, key)| key.split_once('.'))
            .map(|(name, _)| name.to_owned())
    })
}

impl<D: Driver + 'static> NodeApi<D> {
    /// `archives:handoff` of a handoff's `attempt`: the archive's commit, the plan carried
    /// unchanged, the closure held by this node, and the stop as the source measured it.
    pub fn handoff_commit(
        &self,
        attempt: &ArchiveAttempt,
        attempt_id: Uuid,
    ) -> Result<internal::HandoffCommitRequest> {
        let handoff = attempt
            .handoff
            .as_ref()
            .ok_or_else(|| NodeApiError::invalid("the attempt carries no handoff"))?;
        let plan = crate::mobility::handoff_plan(handoff)?;
        let mut commit = self.archive_commit(attempt, attempt_id)?;
        commit.operation_id = None;
        let identity = self.shared().engine.identity();
        let source = internal::NodeInstanceKey {
            node_id: identity.node_id().to_string(),
            instance_uid: identity.instance().uuid(),
        };
        let root = handoff_root(attempt)
            .ok_or_else(|| NodeApiError::invalid("the handoff's publication names no root"))?;
        // Absent after a restart of the control process, which holds no VM: never a guess.
        let source_ms = (self.shared().engine.stopped_for(&attempt.sandbox))
            .map(|lasts| u64::try_from(lasts.as_millis()).unwrap_or(u64::MAX));
        Ok(internal::HandoffCommitRequest {
            commit,
            handoff: plan,
            peers: internal::PeerHeld {
                root,
                holders: vec![source],
            },
            source_ms,
        })
    }

    /// `replicas:commit` of a replica round.
    pub fn replica_commit(
        &self,
        round: &agentrun_node::subsystems::ReplicaRound,
    ) -> Result<internal::ReplicaCommitRequest> {
        let shared = self.shared();
        let engine = &shared.engine;
        let view = engine.get(round.sandbox)?;
        let record = node_record(&view, &shared.owner, beside(engine, &view))?;
        let status = engine.publication_status(round.artifact)?;
        let attempt = ArchiveAttempt {
            sandbox: round.sandbox,
            artifact: round.artifact,
            tenancy: round.tenancy,
            attempt: 1,
            operation: None,
            commit_not_after_ms: 0,
            location: round.location.clone(),
            copies: round.copies.clone(),
            held_root: None,
            manifest_digest: round.manifest_digest,
            handoff: None,
        };
        let restore_spec = restore_spec(&record)?;
        Ok(internal::ReplicaCommitRequest {
            sandbox_id: round.sandbox.to_string(),
            tenancy: round.tenancy.to_string(),
            round: round.round,
            network_policy_content: inline_content(
                shared.settings.policies.as_ref(),
                &restore_spec.effective_network,
            )?,
            artifact: archive_artifact(engine, &shared.owner, &attempt, status.as_ref())?,
            resume_mode: record
                .resume_mode
                .unwrap_or(internal::ResumeMode::MemoryRestore),
            restore_spec,
            expires_at: record.expires_at,
        })
    }
}

/// `archives:fail` of `failed`: the operation is told why its archive did not commit, and a
/// migration where its sandbox is, too.
pub fn archive_fail(
    failed: &agentrun_node::subsystems::FailedCommit,
) -> internal::ArchiveFailRequest {
    use agentrun_node::HandoffOutcome as Left;
    let outcome = failed.outcome.map(|outcome| match outcome {
        Left::RunningOnSource => internal::HandoffOutcome::RunningOnSource,
        Left::PausedOnSource => internal::HandoffOutcome::PausedOnSource,
        Left::Ended => internal::HandoffOutcome::Ended,
    });
    let failure = match failed.reason.as_str() {
        "resumed" | "aborted" => internal::ArchiveFailure::Resumed,
        "sandbox_ended" => internal::ArchiveFailure::SandboxEnded,
        "stop_timeout" => internal::ArchiveFailure::Expired,
        "not_converging" => internal::ArchiveFailure::NotConverging,
        "source_failed" => internal::ArchiveFailure::PublicationFailed,
        _ if outcome.is_some() => internal::ArchiveFailure::TargetFailed,
        _ => internal::ArchiveFailure::PublicationFailed,
    };
    internal::ArchiveFailRequest {
        operation_id: failed.operation.uuid(),
        sandbox_id: failed.sandbox.to_string(),
        failure,
        outcome,
        message: format!("no commit comes: {}", failed.reason),
    }
}

/// The engine's reading of a `replicas:commit` answer.
pub fn replica_answer(
    answer: &internal::ReplicaCommitAnswer,
) -> agentrun_node::subsystems::ReplicaAnswer {
    use agentrun_node::subsystems::ReplicaAnswer as A;
    match answer.outcome {
        internal::ReplicaCommitOutcome::Committed => A::Committed,
        internal::ReplicaCommitOutcome::Stale => A::Stale,
        internal::ReplicaCommitOutcome::Pending => A::Pending,
        internal::ReplicaCommitOutcome::Superseded => A::Superseded,
        internal::ReplicaCommitOutcome::Deleted => A::Deleted,
        // The round ends without a replica, and the next one stores what this one could not name.
        internal::ReplicaCommitOutcome::StaleCopies => A::Stale,
    }
}

/// `disk-versions:commit` of `commit`, whose objects are at `origin`.
pub fn version_commit(
    commit: &VersionCommit<'_>,
    origin: &str,
) -> Result<internal::DiskVersionCommitRequest> {
    let objects = commit.objects.iter().map(|object| {
        // The question before the sending has no copies: it says nothing of them.
        let copy = object.copy.map(|copy| copy.to_string());
        internal::DiskVersionObject {
            new: copy.is_some().then_some(object.new),
            copy,
            ..internal::DiskVersionObject::new(object.name.to_string(), object.bytes)
        }
    });
    Ok(internal::DiskVersionCommitRequest {
        version: same_shape("a disk version", &VersionView::of(commit.version))?,
        origin_id: origin.to_owned(),
        document: commit.document.to_string(),
        objects: objects.collect(),
        commit_not_after: commit.not_after_ms,
        sent: commit.sent,
    })
}

/// The engine's reading of a `disk-versions:commit` answer; none where it lacks what its
/// outcome needs, and then the node asks again.
pub fn version_commit_answer(answer: &internal::DiskVersionCommitAnswer) -> Option<CommitAnswer> {
    use internal::DiskVersionCommitOutcome as Outcome;
    Some(match answer.outcome {
        Outcome::Committed => CommitAnswer::Committed {
            document: ObjectDigest::parse(answer.document.as_deref()?).ok()?,
        },
        Outcome::Fits => CommitAnswer::Fits,
        Outcome::OverQuota => CommitAnswer::OverQuota,
        Outcome::Deleted => CommitAnswer::Deleted,
        Outcome::Expired => CommitAnswer::Expired,
        Outcome::Late => CommitAnswer::Late {
            store_time_ms: answer.store_time_ms?,
        },
        Outcome::Superseded => CommitAnswer::Superseded,
        Outcome::StaleCopies => CommitAnswer::StaleCopies(answer.stale.clone().unwrap_or_default()),
        Outcome::Foreign => CommitAnswer::Foreign,
    })
}

/// `disk-versions:report` of `changes`.
pub fn version_report(changes: &[(SandboxId, ListChange)]) -> Result<internal::DiskVersionReport> {
    let version = |record| same_shape("a disk version", &VersionView::of(record));
    let some = |count: usize| count > 0;
    let mut disks = Vec::with_capacity(changes.len());
    for (sandbox, change) in changes {
        let versions = change
            .versions
            .iter()
            .map(version)
            .collect::<Result<Vec<_>>>()?;
        let ended = change.ended.iter().map(|ended| {
            Ok(internal::EndedDiskVersion::new(
                version(&ended.record)?,
                ended.ended_at_ms,
            ))
        });
        let ended = ended.collect::<Result<Vec<_>>>()?;
        let dropped: Vec<String> = change.dropped.iter().map(ToString::to_string).collect();
        disks.push(internal::DiskVersionListChange {
            base: change.base.clone(),
            gone: change.gone.then_some(true),
            versions: some(versions.len()).then_some(versions),
            ended: some(ended.len()).then_some(ended),
            dropped: some(dropped.len()).then_some(dropped),
            ..internal::DiskVersionListChange::new(
                sandbox.to_string(),
                change.digest.clone(),
                change.size_bytes,
                change.held_bytes,
            )
        });
    }
    Ok(internal::DiskVersionReport::new(disks))
}

/// `disk-versions:roster` of `page`.
pub fn version_roster(page: &RosterPage) -> internal::DiskVersionRoster {
    let disks = page.disks.iter().map(|(sandbox, digest)| {
        internal::DiskVersionRosterEntry::new(sandbox.to_string(), digest.clone())
    });
    internal::DiskVersionRoster {
        after: page.after.map(|sandbox| sandbox.to_string()),
        upto: page.upto.map(|sandbox| sandbox.to_string()),
        ..internal::DiskVersionRoster::new(disks.collect())
    }
}

/// The sandboxes that the cell wants whole; none where one of them is no sandbox's ID.
pub fn version_lists_asked(answer: &internal::DiskVersionReportAnswer) -> Option<Vec<SandboxId>> {
    answer.whole.iter().map(|id| id.parse().ok()).collect()
}

/// `archives:abandon` of `attempt`, whose attempt the node names `attempt_id`.
pub fn archive_abandon(
    attempt: &ArchiveAttempt,
    attempt_id: Uuid,
) -> internal::ArchiveAbandonRequest {
    internal::ArchiveAbandonRequest {
        sandbox_id: attempt.sandbox.to_string(),
        artifact_id: attempt.artifact.to_string(),
        tenancy: attempt.tenancy.to_string(),
        archive_attempt_id: attempt_id,
        commit_not_after: attempt.commit_not_after_ms,
    }
}

/// `runs:ended` of `run`.
pub fn ended_run(run: &agentrun_node::subsystems::EndedRun) -> internal::EndedRunReport {
    internal::EndedRunReport {
        sandbox_id: run.sandbox.to_string(),
        tenancy: run.tenancy.to_string(),
        kill_operation_id: run.kill.map(|kill| kill.uuid()),
        commit_may_land: run.commit_may_land,
    }
}

/// The objects `names` states; none where one is no object's name.
pub(crate) fn object_names(names: &[String]) -> Option<Vec<ObjectName>> {
    names
        .iter()
        .map(|name| ObjectName::parse(name).ok())
        .collect()
}

/// The engine's reading of an `archives:commit` answer.
pub fn commit_answer(
    answer: &internal::ArchiveCommitAnswer,
) -> Option<agentrun_node::subsystems::ArchiveAnswer> {
    use agentrun_node::subsystems::ArchiveAnswer as A;
    Some(match answer.outcome {
        internal::ArchiveCommitOutcome::Committed => A::Committed,
        internal::ArchiveCommitOutcome::Superseded => A::Superseded,
        internal::ArchiveCommitOutcome::Deleted => A::Deleted,
        internal::ArchiveCommitOutcome::Abandoned => A::Abandoned,
        internal::ArchiveCommitOutcome::Expired => A::Expired,
        internal::ArchiveCommitOutcome::StaleCopies => {
            A::StaleCopies(object_names(answer.stale.as_deref().unwrap_or_default())?)
        }
        // Not an answer an archive moves on (the node asks again); a handoff reads a refusal as
        // the target's refusal to hold.
        internal::ArchiveCommitOutcome::Refused => return None,
    })
}

/// The engine's reading of an `archives:abandon` answer.
pub fn abandon_answer(
    answer: &internal::ArchiveAbandonAnswer,
) -> agentrun_node::subsystems::ArchiveAnswer {
    use agentrun_node::subsystems::ArchiveAnswer as A;
    match answer.outcome {
        internal::ArchiveAbandonOutcome::Committed => A::Committed,
        internal::ArchiveAbandonOutcome::Abandoned => A::Abandoned,
    }
}

#[cfg(test)]
#[path = "cell.test.rs"]
mod tests;

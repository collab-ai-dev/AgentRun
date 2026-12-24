// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

//! Boundary validation: a JSON value is checked against its model's schema in the document before it is
//! decoded, so every pattern, length, bound, count and closed value the schema states holds for a decoded
//! model. The models alone enforce field names, types and enumerations only.

#![forbid(unsafe_code)]

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::models;

/// Where a JSON value breaks its schema, and the rule it breaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// The JSON path of the value: `$` for the whole value, `$.a[0]` below it.
    pub at: String,
    /// The rule the value breaks.
    pub rule: &'static str,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.at, self.rule)
    }
}

/// A model whose JSON form a schema of the document constrains.
pub trait Validated {
    /// The model's name in the document.
    const NAME: &'static str;

    /// Checks a JSON value against the model's schema.
    fn validate(value: &Value) -> Result<(), Violation>;
}

/// Checks a JSON value against the schema the document names `name`; `None` when it names none.
pub fn validate(name: &str, value: &Value) -> Option<Result<(), Violation>> {
    let check: fn(&Value, &At<'_>) -> R = match name {
        "AbsentAnchorExpectation" => check_absent_anchor_expectation,
        "ActiveAnchor" => check_active_anchor,
        "ActiveAnchorExpectation" => check_active_anchor_expectation,
        "AgentWire" => check_agent_wire,
        "AnchorCommand" => check_anchor_command,
        "AnchorExpectation" => check_anchor_expectation,
        "AnchorPruneAnswer" => check_anchor_prune_answer,
        "AnchorPruneRequest" => check_anchor_prune_request,
        "AnchorReplica" => check_anchor_replica,
        "AnchorStateQuery" => check_anchor_state_query,
        "AnchorStates" => check_anchor_states,
        "AnchorWrite" => check_anchor_write,
        "ApplicationPhase" => check_application_phase,
        "ApplicationStart" => check_application_start,
        "ApplicationStatus" => check_application_status,
        "ApplicationStop" => check_application_stop,
        "ArchiveAbandonAnswer" => check_archive_abandon_answer,
        "ArchiveAbandonOutcome" => check_archive_abandon_outcome,
        "ArchiveAbandonRequest" => check_archive_abandon_request,
        "ArchiveArtifact" => check_archive_artifact,
        "ArchiveCommitAnswer" => check_archive_commit_answer,
        "ArchiveCommitOutcome" => check_archive_commit_outcome,
        "ArchiveCommitRequest" => check_archive_commit_request,
        "ArchiveFailRequest" => check_archive_fail_request,
        "ArchiveFailure" => check_archive_failure,
        "ArchiveTarget" => check_archive_target,
        "ArchivedAnchor" => check_archived_anchor,
        "ArchivedAnchorCounts" => check_archived_anchor_counts,
        "ArchivedAnchorExpectation" => check_archived_anchor_expectation,
        "ArtifactBlob" => check_artifact_blob,
        "ArtifactId" => check_artifact_id,
        "ArtifactKind" => check_artifact_kind,
        "ArtifactManifest" => check_artifact_manifest,
        "ArtifactProgress" => check_artifact_progress,
        "ArtifactProgressState" => check_artifact_progress_state,
        "ArtifactProviderIdentity" => check_artifact_provider_identity,
        "ArtifactQueryRequest" => check_artifact_query_request,
        "ArtifactReadyAnswer" => check_artifact_ready_answer,
        "ArtifactReadyOutcome" => check_artifact_ready_outcome,
        "ArtifactReadyRequest" => check_artifact_ready_request,
        "ArtifactSealRequest" => check_artifact_seal_request,
        "ArtifactSharing" => check_artifact_sharing,
        "ArtifactStageRequest" => check_artifact_stage_request,
        "ArtifactState" => check_artifact_state,
        "AuthorizedArtifactDescriptor" => check_authorized_artifact_descriptor,
        "AuthorizedArtifactKind" => check_authorized_artifact_kind,
        "BlobDigest" => check_blob_digest,
        "BootFingerprint" => check_boot_fingerprint,
        "BootStart" => check_boot_start,
        "CommittedArtifactDescriptor" => check_committed_artifact_descriptor,
        "Condemnation" => check_condemnation,
        "CondemnationDecisionRequest" => check_condemnation_decision_request,
        "CondemnationList" => check_condemnation_list,
        "CondemnationMode" => check_condemnation_mode,
        "CondemnationPurgeRequest" => check_condemnation_purge_request,
        "CondemnationRecordRequest" => check_condemnation_record_request,
        "CondemnationState" => check_condemnation_state,
        "CondemnedObject" => check_condemned_object,
        "ConfirmAnchorCommand" => check_confirm_anchor_command,
        "CoordinatorPlan" => check_coordinator_plan,
        "CopyId" => check_copy_id,
        "DataPlaneEndpoint" => check_data_plane_endpoint,
        "DataPlaneNode" => check_data_plane_node,
        "DataPlaneNodeTable" => check_data_plane_node_table,
        "DataPlaneOwner" => check_data_plane_owner,
        "DeleteAnchorCommand" => check_delete_anchor_command,
        "DeletedAnchor" => check_deleted_anchor,
        "DeletedReason" => check_deleted_reason,
        "DiskAtime" => check_disk_atime,
        "Disposition" => check_disposition,
        "DistributionLevel" => check_distribution_level,
        "EgressMode" => check_egress_mode,
        "EndedRunAnswer" => check_ended_run_answer,
        "EndedRunOutcome" => check_ended_run_outcome,
        "EndedRunReport" => check_ended_run_report,
        "EnvdVersion" => check_envd_version,
        "EnvironmentStatus" => check_environment_status,
        "EnvironmentUpdateMode" => check_environment_update_mode,
        "Evacuation" => check_evacuation,
        "EvacuationFailure" => check_evacuation_failure,
        "EvacuationPage" => check_evacuation_page,
        "EvacuationProgress" => check_evacuation_progress,
        "EvacuationRequest" => check_evacuation_request,
        "EvacuationStart" => check_evacuation_start,
        "EvacuationState" => check_evacuation_state,
        "ExecReadiness" => check_exec_readiness,
        "ExecutionId" => check_execution_id,
        "ExpiredOperationPage" => check_expired_operation_page,
        "ExpiryAction" => check_expiry_action,
        "FeedEpoch" => check_feed_epoch,
        "GuestDiagnosticCpu" => check_guest_diagnostic_cpu,
        "GuestDiagnosticGuard" => check_guest_diagnostic_guard,
        "GuestDiagnosticMemory" => check_guest_diagnostic_memory,
        "GuestDiagnosticProcess" => check_guest_diagnostic_process,
        "GuestDiagnosticSample" => check_guest_diagnostic_sample,
        "GuestDiagnosticWorkload" => check_guest_diagnostic_workload,
        "GuestHookRun" => check_guest_hook_run,
        "GuestNetworkShape" => check_guest_network_shape,
        "GuestOomKill" => check_guest_oom_kill,
        "GuestSupervisedCommand" => check_guest_supervised_command,
        "GuestSupervisedEnd" => check_guest_supervised_end,
        "HandoffAdoptedMode" => check_handoff_adopted_mode,
        "HandoffAssignRequest" => check_handoff_assign_request,
        "HandoffAttempt" => check_handoff_attempt,
        "HandoffCommitRequest" => check_handoff_commit_request,
        "HandoffConfirmRequest" => check_handoff_confirm_request,
        "HandoffExpiryMode" => check_handoff_expiry_mode,
        "HandoffMode" => check_handoff_mode,
        "HandoffOnTimeout" => check_handoff_on_timeout,
        "HandoffOutcome" => check_handoff_outcome,
        "HandoffPausedMode" => check_handoff_paused_mode,
        "HandoffPlan" => check_handoff_plan,
        "HandoffRecovery" => check_handoff_recovery,
        "HandoffRecoveryPage" => check_handoff_recovery_page,
        "HandoffRestorePlan" => check_handoff_restore_plan,
        "HandoffRoundRequest" => check_handoff_round_request,
        "HandoffRounds" => check_handoff_rounds,
        "HandoffRunningMode" => check_handoff_running_mode,
        "HeldArtifactDescriptor" => check_held_artifact_descriptor,
        "HttpReadiness" => check_http_readiness,
        "InstanceUid" => check_instance_uid,
        "InternalArtifactListResponse" => check_internal_artifact_list_response,
        "InternalArtifactRecord" => check_internal_artifact_record,
        "InternalError" => check_internal_error,
        "InternalErrorCode" => check_internal_error_code,
        "InternalOperationChild" => check_internal_operation_child,
        "InternalOperationView" => check_internal_operation_view,
        "LifecyclePolicy" => check_lifecycle_policy,
        "ManifestDigest" => check_manifest_digest,
        "MemResize" => check_mem_resize,
        "MemResizeMode" => check_mem_resize_mode,
        "MemoryChainRef" => check_memory_chain_ref,
        "MemoryCompression" => check_memory_compression,
        "MigrationError" => check_migration_error,
        "MigrationFailureRequest" => check_migration_failure_request,
        "MigrationReason" => check_migration_reason,
        "MigrationRequest" => check_migration_request,
        "MigrationStep" => check_migration_step,
        "MigrationStop" => check_migration_stop,
        "MigrationView" => check_migration_view,
        "NetworkBindingPhase" => check_network_binding_phase,
        "NetworkBindingStatus" => check_network_binding_status,
        "NetworkCapability" => check_network_capability,
        "NetworkDns" => check_network_dns,
        "NetworkDnsServer" => check_network_dns_server,
        "NetworkInput" => check_network_input,
        "NetworkInspectionProfile" => check_network_inspection_profile,
        "NetworkPolicyAllow" => check_network_policy_allow,
        "NetworkPolicyAllowMode" => check_network_policy_allow_mode,
        "NetworkPolicyAudit" => check_network_policy_audit,
        "NetworkPolicyBinding" => check_network_policy_binding,
        "NetworkPolicyContentRequest" => check_network_policy_content_request,
        "NetworkPolicyCursor" => check_network_policy_cursor,
        "NetworkPolicyDocument" => check_network_policy_document,
        "NetworkPolicyId" => check_network_policy_id,
        "NetworkPolicyMetadata" => check_network_policy_metadata,
        "NetworkPolicyPin" => check_network_policy_pin,
        "NetworkPolicyPortRange" => check_network_policy_port_range,
        "NetworkPolicyRecord" => check_network_policy_record,
        "NetworkPolicyReference" => check_network_policy_reference,
        "NetworkPolicyRule" => check_network_policy_rule,
        "NetworkPolicySelection" => check_network_policy_selection,
        "NetworkPolicySyncMode" => check_network_policy_sync_mode,
        "NetworkPolicySyncRequest" => check_network_policy_sync_request,
        "NetworkPolicySyncResponse" => check_network_policy_sync_response,
        "NetworkPolicyTransport" => check_network_policy_transport,
        "NetworkPolicyVersion" => check_network_policy_version,
        "NetworkPolicyVersionState" => check_network_policy_version_state,
        "NodeAnchorFence" => check_node_anchor_fence,
        "NodeArtifactHoldRequest" => check_node_artifact_hold_request,
        "NodeArtifactHoldResult" => check_node_artifact_hold_result,
        "NodeArtifactPrefetchRequest" => check_node_artifact_prefetch_request,
        "NodeArtifactPrefetchResult" => check_node_artifact_prefetch_result,
        "NodeArtifactReleaseRequest" => check_node_artifact_release_request,
        "NodeArtifactReleaseResult" => check_node_artifact_release_result,
        "NodeBackend" => check_node_backend,
        "NodeBootConfigured" => check_node_boot_configured,
        "NodeBootMarks" => check_node_boot_marks,
        "NodeBootRegistered" => check_node_boot_registered,
        "NodeCancelCreateAnswer" => check_node_cancel_create_answer,
        "NodeCancelCreateOutcome" => check_node_cancel_create_outcome,
        "NodeCancelCreateRequest" => check_node_cancel_create_request,
        "NodeCheckpointFailure" => check_node_checkpoint_failure,
        "NodeCheckpointParentState" => check_node_checkpoint_parent_state,
        "NodeCheckpointSnapshotState" => check_node_checkpoint_snapshot_state,
        "NodeClass" => check_node_class,
        "NodeCondemnation" => check_node_condemnation,
        "NodeCondemnationAck" => check_node_condemnation_ack,
        "NodeContact" => check_node_contact,
        "NodeContactQuery" => check_node_contact_query,
        "NodeContactState" => check_node_contact_state,
        "NodeContactStates" => check_node_contact_states,
        "NodeContacts" => check_node_contacts,
        "NodeContactsRecorded" => check_node_contacts_recorded,
        "NodeCpuLabel" => check_node_cpu_label,
        "NodeCreateOutcome" => check_node_create_outcome,
        "NodeCreateRequest" => check_node_create_request,
        "NodeCreateResponse" => check_node_create_response,
        "NodeCreateTiming" => check_node_create_timing,
        "NodeDiscardRunAnswer" => check_node_discard_run_answer,
        "NodeDiscardRunOutcome" => check_node_discard_run_outcome,
        "NodeDiscardRunRequest" => check_node_discard_run_request,
        "NodeEffectiveNetwork" => check_node_effective_network,
        "NodeExport" => check_node_export,
        "NodeExportRequest" => check_node_export_request,
        "NodeForkSourceRequest" => check_node_fork_source_request,
        "NodeForkSourceSealed" => check_node_fork_source_sealed,
        "NodeId" => check_node_id,
        "NodeImageDigest" => check_node_image_digest,
        "NodeInboundHoldRequest" => check_node_inbound_hold_request,
        "NodeInboundHoldResult" => check_node_inbound_hold_result,
        "NodeInboundReleaseRequest" => check_node_inbound_release_request,
        "NodeInboundReleaseResult" => check_node_inbound_release_result,
        "NodeInstanceKey" => check_node_instance_key,
        "NodeKillRequest" => check_node_kill_request,
        "NodeLiveFs" => check_node_live_fs,
        "NodeLiveFsCapture" => check_node_live_fs_capture,
        "NodeLiveFsDelivery" => check_node_live_fs_delivery,
        "NodeMaterializeOutcome" => check_node_materialize_outcome,
        "NodeMaterializeRequest" => check_node_materialize_request,
        "NodeMaterializeResult" => check_node_materialize_result,
        "NodeMountAccess" => check_node_mount_access,
        "NodeMountCacheLookups" => check_node_mount_cache_lookups,
        "NodeMountCachePreset" => check_node_mount_cache_preset,
        "NodeMountDax" => check_node_mount_dax,
        "NodeMountDaxMode" => check_node_mount_dax_mode,
        "NodeMountDeclaration" => check_node_mount_declaration,
        "NodeMountDeviceProfile" => check_node_mount_device_profile,
        "NodeMountEphemeralFs" => check_node_mount_ephemeral_fs,
        "NodeMountSnapshotPolicy" => check_node_mount_snapshot_policy,
        "NodeMountSource" => check_node_mount_source,
        "NodeMountSourceKind" => check_node_mount_source_kind,
        "NodeMutationRequest" => check_node_mutation_request,
        "NodeNetworkAuthority" => check_node_network_authority,
        "NodeNetworkInput" => check_node_network_input,
        "NodeNetworkPolicyPrepareRequest" => check_node_network_policy_prepare_request,
        "NodeNetworkPolicySyncResponse" => check_node_network_policy_sync_response,
        "NodeNetworkRequirement" => check_node_network_requirement,
        "NodeNotice" => check_node_notice,
        "NodeNoticeBatch" => check_node_notice_batch,
        "NodeNoticeKind" => check_node_notice_kind,
        "NodeNoticePage" => check_node_notice_page,
        "NodeNoticeRequest" => check_node_notice_request,
        "NodeObjectCopy" => check_node_object_copy,
        "NodeObjectVerification" => check_node_object_verification,
        "NodeObjectsVerified" => check_node_objects_verified,
        "NodeOperationAccepted" => check_node_operation_accepted,
        "NodeOperationDisposition" => check_node_operation_disposition,
        "NodeOperationPhase" => check_node_operation_phase,
        "NodePauseRequest" => check_node_pause_request,
        "NodePauseSealed" => check_node_pause_sealed,
        "NodePeerEndpoint" => check_node_peer_endpoint,
        "NodeProbe" => check_node_probe,
        "NodePublicationFailure" => check_node_publication_failure,
        "NodePublicationFailureClass" => check_node_publication_failure_class,
        "NodePublicationPhase" => check_node_publication_phase,
        "NodePublicationRequest" => check_node_publication_request,
        "NodePublicationStatus" => check_node_publication_status,
        "NodePublishStartup" => check_node_publish_startup,
        "NodeRecord" => check_node_record,
        "NodeRegistrationAccepted" => check_node_registration_accepted,
        "NodeRegistrationRequest" => check_node_registration_request,
        "NodeRegistrySnapshot" => check_node_registry_snapshot,
        "NodeResizeRequest" => check_node_resize_request,
        "NodeResourceAmounts" => check_node_resource_amounts,
        "NodeResourceCatalog" => check_node_resource_catalog,
        "NodeRestartApplicationRequest" => check_node_restart_application_request,
        "NodeRestoreAttempt" => check_node_restore_attempt,
        "NodeRestoreFence" => check_node_restore_fence,
        "NodeRestoreFenceAnswer" => check_node_restore_fence_answer,
        "NodeRestoreFenceOutcome" => check_node_restore_fence_outcome,
        "NodeRestoreRequest" => check_node_restore_request,
        "NodeRestoreSnapshotConfigured" => check_node_restore_snapshot_configured,
        "NodeRestoreSnapshotRegistered" => check_node_restore_snapshot_registered,
        "NodeRestoreStartupLocal" => check_node_restore_startup_local,
        "NodeRestoreStartupRegistered" => check_node_restore_startup_registered,
        "NodeRestoreState" => check_node_restore_state,
        "NodeRestoreStatus" => check_node_restore_status,
        "NodeResumeReady" => check_node_resume_ready,
        "NodeResumeRequest" => check_node_resume_request,
        "NodeRollbackRequest" => check_node_rollback_request,
        "NodeRootfsCheckpointAccepted" => check_node_rootfs_checkpoint_accepted,
        "NodeRootfsCheckpointRequest" => check_node_rootfs_checkpoint_request,
        "NodeRunFence" => check_node_run_fence,
        "NodeSandboxExports" => check_node_sandbox_exports,
        "NodeSandboxLifecycle" => check_node_sandbox_lifecycle,
        "NodeSandboxPatchRequest" => check_node_sandbox_patch_request,
        "NodeSandboxQueryRequest" => check_node_sandbox_query_request,
        "NodeSandboxQueryResponse" => check_node_sandbox_query_response,
        "NodeSandboxRecord" => check_node_sandbox_record,
        "NodeSequence" => check_node_sequence,
        "NodeStart" => check_node_start,
        "NodeTag" => check_node_tag,
        "NodeTakeOutcome" => check_node_take_outcome,
        "NodeTakeRequest" => check_node_take_request,
        "NodeTakeResponse" => check_node_take_response,
        "NodeTemplatePrepareRequest" => check_node_template_prepare_request,
        "NodeTemplatePublishRequest" => check_node_template_publish_request,
        "NodeTemplatePublished" => check_node_template_published,
        "NodeToolkitBuild" => check_node_toolkit_build,
        "NodeToolkitBuildRequest" => check_node_toolkit_build_request,
        "NodeToolkitBuildState" => check_node_toolkit_build_state,
        "NodeToolkitFormat" => check_node_toolkit_format,
        "NodeToolkitMount" => check_node_toolkit_mount,
        "NodeToolkitMountMode" => check_node_toolkit_mount_mode,
        "NodeToolkitOwner" => check_node_toolkit_owner,
        "NodeToolkitSource" => check_node_toolkit_source,
        "NodeUpdateEnvironmentRequest" => check_node_update_environment_request,
        "NodeUpdateNetworkPolicyRequest" => check_node_update_network_policy_request,
        "NodeWarmKillOutcome" => check_node_warm_kill_outcome,
        "NodeWarmKillRequest" => check_node_warm_kill_request,
        "NodeWarmKillResponse" => check_node_warm_kill_response,
        "NodeWarmListRequest" => check_node_warm_list_request,
        "NodeWarmListResponse" => check_node_warm_list_response,
        "NodeWarmListed" => check_node_warm_listed,
        "NodeWarmSpec" => check_node_warm_spec,
        "NodeWatchBatch" => check_node_watch_batch,
        "NodeWatchEvent" => check_node_watch_event,
        "NodeWorkload" => check_node_workload,
        "ObjectCompression" => check_object_compression,
        "ObjectCopyRef" => check_object_copy_ref,
        "ObjectReachAnswer" => check_object_reach_answer,
        "ObjectReachQuery" => check_object_reach_query,
        "OperationChanges" => check_operation_changes,
        "OperationChildState" => check_operation_child_state,
        "OperationCreateRequest" => check_operation_create_request,
        "OperationEvent" => check_operation_event,
        "OperationEventBatch" => check_operation_event_batch,
        "OperationFailureRequest" => check_operation_failure_request,
        "OperationId" => check_operation_id,
        "OperationKind" => check_operation_kind,
        "OperationKnown" => check_operation_known,
        "OperationLease" => check_operation_lease,
        "OperationLeaseRequest" => check_operation_lease_request,
        "OperationPhase" => check_operation_phase,
        "OperationQuery" => check_operation_query,
        "OperationStatus" => check_operation_status,
        "OperationUpdateRequest" => check_operation_update_request,
        "OriginCopiesAnswer" => check_origin_copies_answer,
        "OriginCopiesAnswerCopiesItem" => check_origin_copies_answer_copies_item,
        "OriginCopiesRequest" => check_origin_copies_request,
        "OriginId" => check_origin_id,
        "OriginObjectKey" => check_origin_object_key,
        "OriginObjectName" => check_origin_object_name,
        "ParentContinuation" => check_parent_continuation,
        "PauseKind" => check_pause_kind,
        "PauseRetention" => check_pause_retention,
        "PeerHeld" => check_peer_held,
        "PeerHolder" => check_peer_holder,
        "PendingAnchorExpectation" => check_pending_anchor_expectation,
        "PendingRestore" => check_pending_restore,
        "PublishedImage" => check_published_image,
        "PublishedImageRole" => check_published_image_role,
        "PublishedStartupPlan" => check_published_startup_plan,
        "PushedToolkit" => check_pushed_toolkit,
        "PushedToolkits" => check_pushed_toolkits,
        "QualifiedRemoteMemoryBackends" => check_qualified_remote_memory_backends,
        "QualifiedRootfsRealizations" => check_qualified_rootfs_realizations,
        "QuotaMode" => check_quota_mode,
        "RangeDiscoveryCoverage" => check_range_discovery_coverage,
        "RangeDiscoveryInterest" => check_range_discovery_interest,
        "RangeDiscoveryRequest" => check_range_discovery_request,
        "RangeDiscoveryResponse" => check_range_discovery_response,
        "RangePeerMember" => check_range_peer_member,
        "RangeProviderHint" => check_range_provider_hint,
        "ReadinessProbe" => check_readiness_probe,
        "ReadyArtifactDescriptor" => check_ready_artifact_descriptor,
        "ReapLease" => check_reap_lease,
        "ReapLeaseClaim" => check_reap_lease_claim,
        "RecoveryBinding" => check_recovery_binding,
        "RedisDegradeMode" => check_redis_degrade_mode,
        "RegisteredStartupRef" => check_registered_startup_ref,
        "RegisteredTemplateRef" => check_registered_template_ref,
        "RemoteMemoryBackend" => check_remote_memory_backend,
        "RemoteMemoryBackends" => check_remote_memory_backends,
        "ReplicaCommitAnswer" => check_replica_commit_answer,
        "ReplicaCommitOutcome" => check_replica_commit_outcome,
        "ReplicaCommitRequest" => check_replica_commit_request,
        "ReplicaPeriodSecs" => check_replica_period_secs,
        "ReplicaReleaseAnswer" => check_replica_release_answer,
        "ReplicaReleaseOutcome" => check_replica_release_outcome,
        "ReplicaReleaseRequest" => check_replica_release_request,
        "RequestedCompletion" => check_requested_completion,
        "ResourceRequest" => check_resource_request,
        "RestartApplicationRequest" => check_restart_application_request,
        "RestoreActivation" => check_restore_activation,
        "RestoreExpiry" => check_restore_expiry,
        "RestoreFormat" => check_restore_format,
        "ResumeAnchorCommand" => check_resume_anchor_command,
        "ResumeMode" => check_resume_mode,
        "RevertAnchorCommand" => check_revert_anchor_command,
        "RootfsChainBase" => check_rootfs_chain_base,
        "RootfsChainRef" => check_rootfs_chain_ref,
        "RootfsRealization" => check_rootfs_realization,
        "RootfsRealizations" => check_rootfs_realizations,
        "SandboxAnchor" => check_sandbox_anchor,
        "SandboxAnchorSnapshot" => check_sandbox_anchor_snapshot,
        "SandboxClass" => check_sandbox_class,
        "SandboxDiagnostics" => check_sandbox_diagnostics,
        "SandboxDiagnosticsInstance" => check_sandbox_diagnostics_instance,
        "SandboxDiagnosticsRequest" => check_sandbox_diagnostics_request,
        "SandboxDiagnosticsSample" => check_sandbox_diagnostics_sample,
        "SandboxEndReason" => check_sandbox_end_reason,
        "SandboxEnvdUsage" => check_sandbox_envd_usage,
        "SandboxGuestUsage" => check_sandbox_guest_usage,
        "SandboxHostUsage" => check_sandbox_host_usage,
        "SandboxId" => check_sandbox_id,
        "SandboxLimits" => check_sandbox_limits,
        "SandboxMemoryGuardRequest" => check_sandbox_memory_guard_request,
        "SandboxMountAccess" => check_sandbox_mount_access,
        "SandboxNetworkUsage" => check_sandbox_network_usage,
        "SandboxProgress" => check_sandbox_progress,
        "SandboxRestoreSpec" => check_sandbox_restore_spec,
        "SandboxSentryDump" => check_sandbox_sentry_dump,
        "SandboxSentryDumps" => check_sandbox_sentry_dumps,
        "SandboxSentryDumpsRequest" => check_sandbox_sentry_dumps_request,
        "SandboxSentryHealth" => check_sandbox_sentry_health,
        "SandboxSentryLauncher" => check_sandbox_sentry_launcher,
        "SandboxSentryMetric" => check_sandbox_sentry_metric,
        "SandboxSentryReport" => check_sandbox_sentry_report,
        "SandboxSentryStuck" => check_sandbox_sentry_stuck,
        "SandboxUsage" => check_sandbox_usage,
        "SealedArtifactDescriptor" => check_sealed_artifact_descriptor,
        "SealedToolkitSource" => check_sealed_toolkit_source,
        "ServedFrom" => check_served_from,
        "SnapshotReuse" => check_snapshot_reuse,
        "StartupSnapshotOf" => check_startup_snapshot_of,
        "StoreArchiveAbandon" => check_store_archive_abandon,
        "StoreArchiveCommit" => check_store_archive_commit,
        "StoreDistributedTemplates" => check_store_distributed_templates,
        "StoreHandoffCommit" => check_store_handoff_commit,
        "StoreReplicaCommit" => check_store_replica_commit,
        "StoreReplicaRelease" => check_store_replica_release,
        "StoreTemplateDistribution" => check_store_template_distribution,
        "StoreTemplatePage" => check_store_template_page,
        "StoreTemplateProofs" => check_store_template_proofs,
        "StoreTemplateRecord" => check_store_template_record,
        "StoreTemplateRegistration" => check_store_template_registration,
        "StoreTemplateStartupRecord" => check_store_template_startup_record,
        "StoreToolkit" => check_store_toolkit,
        "StoreToolkitBody" => check_store_toolkit_body,
        "StoreToolkitCatalog" => check_store_toolkit_catalog,
        "StoreToolkitState" => check_store_toolkit_state,
        "StoreWarmFailureRecord" => check_store_warm_failure_record,
        "StoreWarmProfile" => check_store_warm_profile,
        "StoreWarmProfileSet" => check_store_warm_profile_set,
        "TcpReadiness" => check_tcp_readiness,
        "TemplateCatalogChanges" => check_template_catalog_changes,
        "TemplateCatalogEntry" => check_template_catalog_entry,
        "TemplateCatalogPage" => check_template_catalog_page,
        "TemplateCatalogVersion" => check_template_catalog_version,
        "TemplateDiskSectors" => check_template_disk_sectors,
        "TemplateExpiryHookAbort" => check_template_expiry_hook_abort,
        "TemplateFilesystem" => check_template_filesystem,
        "TemplateFirmware" => check_template_firmware,
        "TemplateFirmwareBoot" => check_template_firmware_boot,
        "TemplateHook" => check_template_hook,
        "TemplateHookAction" => check_template_hook_action,
        "TemplateHookFailure" => check_template_hook_failure,
        "TemplateHookMode" => check_template_hook_mode,
        "TemplateHooks" => check_template_hooks,
        "TemplateKernelBoot" => check_template_kernel_boot,
        "TemplateLiveness" => check_template_liveness,
        "TemplateLivenessProbe" => check_template_liveness_probe,
        "TemplateMountSlot" => check_template_mount_slot,
        "TemplatePlatform" => check_template_platform,
        "TemplatePublishPlan" => check_template_publish_plan,
        "TemplateReadiness" => check_template_readiness,
        "TemplateRestart" => check_template_restart,
        "TemplateRuntime" => check_template_runtime,
        "TemplateSentryOptions" => check_template_sentry_options,
        "TemplateStart" => check_template_start,
        "TemplateStartup" => check_template_startup,
        "TemplateStartupProducer" => check_template_startup_producer,
        "TemplateTargetAck" => check_template_target_ack,
        "TemplateTargetPush" => check_template_target_push,
        "TemplateTargetRefusal" => check_template_target_refusal,
        "TemplateTools" => check_template_tools,
        "TemplateVmShape" => check_template_vm_shape,
        "Tenancy" => check_tenancy,
        "TenantArchivedCount" => check_tenant_archived_count,
        "TenantId" => check_tenant_id,
        "TenantName" => check_tenant_name,
        "TenantPolicy" => check_tenant_policy,
        "TenantPolicySnapshot" => check_tenant_policy_snapshot,
        "TenantRecord" => check_tenant_record,
        "TenantRegistration" => check_tenant_registration,
        "TenantVirt" => check_tenant_virt,
        "TokenRate" => check_token_rate,
        "ToolkitBuildPlan" => check_toolkit_build_plan,
        "ToolkitFailRequest" => check_toolkit_fail_request,
        "ToolkitHost" => check_toolkit_host,
        "ToolkitHosts" => check_toolkit_hosts,
        "ToolkitPushRequest" => check_toolkit_push_request,
        "ToolkitReadyRequest" => check_toolkit_ready_request,
        "ToolkitStage" => check_toolkit_stage,
        "ToolsImage" => check_tools_image,
        "ToolsKernel" => check_tools_kernel,
        "ToolsRelease" => check_tools_release,
        "ToolsReleaseName" => check_tools_release_name,
        "ToolsReleaseStage" => check_tools_release_stage,
        "ToolsReleaseState" => check_tools_release_state,
        "ToolsReleases" => check_tools_releases,
        "UpdateEnvironmentRequest" => check_update_environment_request,
        "VcpusResize" => check_vcpus_resize,
        "Virt" => check_virt,
        "WarmCreateRequest" => check_warm_create_request,
        "WarmCreated" => check_warm_created,
        "WarmFailure" => check_warm_failure,
        "WarmKey" => check_warm_key,
        "WarmProfileId" => check_warm_profile_id,
        "WarmResolution" => check_warm_resolution,
        "WarmResolutionState" => check_warm_resolution_state,
        "WarmResolveRequest" => check_warm_resolve_request,
        "WarmRestoreStart" => check_warm_restore_start,
        "WarmSource" => check_warm_source,
        "WarmStockKillOutcome" => check_warm_stock_kill_outcome,
        "WarmStockKillRequest" => check_warm_stock_kill_request,
        "WarmStockKillResult" => check_warm_stock_kill_result,
        "WarmStockKilled" => check_warm_stock_killed,
        "WarmStockList" => check_warm_stock_list,
        "WarmStockListRequest" => check_warm_stock_list_request,
        "WarmStockListed" => check_warm_stock_listed,
        "WarmTemplateKind" => check_warm_template_kind,
        "WarmTemplateView" => check_warm_template_view,
        _ => return None,
    };
    Some(check(value, &At::Root))
}

/// Every schema name of the document, sorted.
pub const NAMES: &[&str] = &[
    "AbsentAnchorExpectation",
    "ActiveAnchor",
    "ActiveAnchorExpectation",
    "AgentWire",
    "AnchorCommand",
    "AnchorExpectation",
    "AnchorPruneAnswer",
    "AnchorPruneRequest",
    "AnchorReplica",
    "AnchorStateQuery",
    "AnchorStates",
    "AnchorWrite",
    "ApplicationPhase",
    "ApplicationStart",
    "ApplicationStatus",
    "ApplicationStop",
    "ArchiveAbandonAnswer",
    "ArchiveAbandonOutcome",
    "ArchiveAbandonRequest",
    "ArchiveArtifact",
    "ArchiveCommitAnswer",
    "ArchiveCommitOutcome",
    "ArchiveCommitRequest",
    "ArchiveFailRequest",
    "ArchiveFailure",
    "ArchiveTarget",
    "ArchivedAnchor",
    "ArchivedAnchorCounts",
    "ArchivedAnchorExpectation",
    "ArtifactBlob",
    "ArtifactId",
    "ArtifactKind",
    "ArtifactManifest",
    "ArtifactProgress",
    "ArtifactProgressState",
    "ArtifactProviderIdentity",
    "ArtifactQueryRequest",
    "ArtifactReadyAnswer",
    "ArtifactReadyOutcome",
    "ArtifactReadyRequest",
    "ArtifactSealRequest",
    "ArtifactSharing",
    "ArtifactStageRequest",
    "ArtifactState",
    "AuthorizedArtifactDescriptor",
    "AuthorizedArtifactKind",
    "BlobDigest",
    "BootFingerprint",
    "BootStart",
    "CommittedArtifactDescriptor",
    "Condemnation",
    "CondemnationDecisionRequest",
    "CondemnationList",
    "CondemnationMode",
    "CondemnationPurgeRequest",
    "CondemnationRecordRequest",
    "CondemnationState",
    "CondemnedObject",
    "ConfirmAnchorCommand",
    "CoordinatorPlan",
    "CopyId",
    "DataPlaneEndpoint",
    "DataPlaneNode",
    "DataPlaneNodeTable",
    "DataPlaneOwner",
    "DeleteAnchorCommand",
    "DeletedAnchor",
    "DeletedReason",
    "DiskAtime",
    "Disposition",
    "DistributionLevel",
    "EgressMode",
    "EndedRunAnswer",
    "EndedRunOutcome",
    "EndedRunReport",
    "EnvdVersion",
    "EnvironmentStatus",
    "EnvironmentUpdateMode",
    "Evacuation",
    "EvacuationFailure",
    "EvacuationPage",
    "EvacuationProgress",
    "EvacuationRequest",
    "EvacuationStart",
    "EvacuationState",
    "ExecReadiness",
    "ExecutionId",
    "ExpiredOperationPage",
    "ExpiryAction",
    "FeedEpoch",
    "GuestDiagnosticCpu",
    "GuestDiagnosticGuard",
    "GuestDiagnosticMemory",
    "GuestDiagnosticProcess",
    "GuestDiagnosticSample",
    "GuestDiagnosticWorkload",
    "GuestHookRun",
    "GuestNetworkShape",
    "GuestOomKill",
    "GuestSupervisedCommand",
    "GuestSupervisedEnd",
    "HandoffAdoptedMode",
    "HandoffAssignRequest",
    "HandoffAttempt",
    "HandoffCommitRequest",
    "HandoffConfirmRequest",
    "HandoffExpiryMode",
    "HandoffMode",
    "HandoffOnTimeout",
    "HandoffOutcome",
    "HandoffPausedMode",
    "HandoffPlan",
    "HandoffRecovery",
    "HandoffRecoveryPage",
    "HandoffRestorePlan",
    "HandoffRoundRequest",
    "HandoffRounds",
    "HandoffRunningMode",
    "HeldArtifactDescriptor",
    "HttpReadiness",
    "InstanceUid",
    "InternalArtifactListResponse",
    "InternalArtifactRecord",
    "InternalError",
    "InternalErrorCode",
    "InternalOperationChild",
    "InternalOperationView",
    "LifecyclePolicy",
    "ManifestDigest",
    "MemResize",
    "MemResizeMode",
    "MemoryChainRef",
    "MemoryCompression",
    "MigrationError",
    "MigrationFailureRequest",
    "MigrationReason",
    "MigrationRequest",
    "MigrationStep",
    "MigrationStop",
    "MigrationView",
    "NetworkBindingPhase",
    "NetworkBindingStatus",
    "NetworkCapability",
    "NetworkDns",
    "NetworkDnsServer",
    "NetworkInput",
    "NetworkInspectionProfile",
    "NetworkPolicyAllow",
    "NetworkPolicyAllowMode",
    "NetworkPolicyAudit",
    "NetworkPolicyBinding",
    "NetworkPolicyContentRequest",
    "NetworkPolicyCursor",
    "NetworkPolicyDocument",
    "NetworkPolicyId",
    "NetworkPolicyMetadata",
    "NetworkPolicyPin",
    "NetworkPolicyPortRange",
    "NetworkPolicyRecord",
    "NetworkPolicyReference",
    "NetworkPolicyRule",
    "NetworkPolicySelection",
    "NetworkPolicySyncMode",
    "NetworkPolicySyncRequest",
    "NetworkPolicySyncResponse",
    "NetworkPolicyTransport",
    "NetworkPolicyVersion",
    "NetworkPolicyVersionState",
    "NodeAnchorFence",
    "NodeArtifactHoldRequest",
    "NodeArtifactHoldResult",
    "NodeArtifactPrefetchRequest",
    "NodeArtifactPrefetchResult",
    "NodeArtifactReleaseRequest",
    "NodeArtifactReleaseResult",
    "NodeBackend",
    "NodeBootConfigured",
    "NodeBootMarks",
    "NodeBootRegistered",
    "NodeCancelCreateAnswer",
    "NodeCancelCreateOutcome",
    "NodeCancelCreateRequest",
    "NodeCheckpointFailure",
    "NodeCheckpointParentState",
    "NodeCheckpointSnapshotState",
    "NodeClass",
    "NodeCondemnation",
    "NodeCondemnationAck",
    "NodeContact",
    "NodeContactQuery",
    "NodeContactState",
    "NodeContactStates",
    "NodeContacts",
    "NodeContactsRecorded",
    "NodeCpuLabel",
    "NodeCreateOutcome",
    "NodeCreateRequest",
    "NodeCreateResponse",
    "NodeCreateTiming",
    "NodeDiscardRunAnswer",
    "NodeDiscardRunOutcome",
    "NodeDiscardRunRequest",
    "NodeEffectiveNetwork",
    "NodeExport",
    "NodeExportRequest",
    "NodeForkSourceRequest",
    "NodeForkSourceSealed",
    "NodeId",
    "NodeImageDigest",
    "NodeInboundHoldRequest",
    "NodeInboundHoldResult",
    "NodeInboundReleaseRequest",
    "NodeInboundReleaseResult",
    "NodeInstanceKey",
    "NodeKillRequest",
    "NodeLiveFs",
    "NodeLiveFsCapture",
    "NodeLiveFsDelivery",
    "NodeMaterializeOutcome",
    "NodeMaterializeRequest",
    "NodeMaterializeResult",
    "NodeMountAccess",
    "NodeMountCacheLookups",
    "NodeMountCachePreset",
    "NodeMountDax",
    "NodeMountDaxMode",
    "NodeMountDeclaration",
    "NodeMountDeviceProfile",
    "NodeMountEphemeralFs",
    "NodeMountSnapshotPolicy",
    "NodeMountSource",
    "NodeMountSourceKind",
    "NodeMutationRequest",
    "NodeNetworkAuthority",
    "NodeNetworkInput",
    "NodeNetworkPolicyPrepareRequest",
    "NodeNetworkPolicySyncResponse",
    "NodeNetworkRequirement",
    "NodeNotice",
    "NodeNoticeBatch",
    "NodeNoticeKind",
    "NodeNoticePage",
    "NodeNoticeRequest",
    "NodeObjectCopy",
    "NodeObjectVerification",
    "NodeObjectsVerified",
    "NodeOperationAccepted",
    "NodeOperationDisposition",
    "NodeOperationPhase",
    "NodePauseRequest",
    "NodePauseSealed",
    "NodePeerEndpoint",
    "NodeProbe",
    "NodePublicationFailure",
    "NodePublicationFailureClass",
    "NodePublicationPhase",
    "NodePublicationRequest",
    "NodePublicationStatus",
    "NodePublishStartup",
    "NodeRecord",
    "NodeRegistrationAccepted",
    "NodeRegistrationRequest",
    "NodeRegistrySnapshot",
    "NodeResizeRequest",
    "NodeResourceAmounts",
    "NodeResourceCatalog",
    "NodeRestartApplicationRequest",
    "NodeRestoreAttempt",
    "NodeRestoreFence",
    "NodeRestoreFenceAnswer",
    "NodeRestoreFenceOutcome",
    "NodeRestoreRequest",
    "NodeRestoreSnapshotConfigured",
    "NodeRestoreSnapshotRegistered",
    "NodeRestoreStartupLocal",
    "NodeRestoreStartupRegistered",
    "NodeRestoreState",
    "NodeRestoreStatus",
    "NodeResumeReady",
    "NodeResumeRequest",
    "NodeRollbackRequest",
    "NodeRootfsCheckpointAccepted",
    "NodeRootfsCheckpointRequest",
    "NodeRunFence",
    "NodeSandboxExports",
    "NodeSandboxLifecycle",
    "NodeSandboxPatchRequest",
    "NodeSandboxQueryRequest",
    "NodeSandboxQueryResponse",
    "NodeSandboxRecord",
    "NodeSequence",
    "NodeStart",
    "NodeTag",
    "NodeTakeOutcome",
    "NodeTakeRequest",
    "NodeTakeResponse",
    "NodeTemplatePrepareRequest",
    "NodeTemplatePublishRequest",
    "NodeTemplatePublished",
    "NodeToolkitBuild",
    "NodeToolkitBuildRequest",
    "NodeToolkitBuildState",
    "NodeToolkitFormat",
    "NodeToolkitMount",
    "NodeToolkitMountMode",
    "NodeToolkitOwner",
    "NodeToolkitSource",
    "NodeUpdateEnvironmentRequest",
    "NodeUpdateNetworkPolicyRequest",
    "NodeWarmKillOutcome",
    "NodeWarmKillRequest",
    "NodeWarmKillResponse",
    "NodeWarmListRequest",
    "NodeWarmListResponse",
    "NodeWarmListed",
    "NodeWarmSpec",
    "NodeWatchBatch",
    "NodeWatchEvent",
    "NodeWorkload",
    "ObjectCompression",
    "ObjectCopyRef",
    "ObjectReachAnswer",
    "ObjectReachQuery",
    "OperationChanges",
    "OperationChildState",
    "OperationCreateRequest",
    "OperationEvent",
    "OperationEventBatch",
    "OperationFailureRequest",
    "OperationId",
    "OperationKind",
    "OperationKnown",
    "OperationLease",
    "OperationLeaseRequest",
    "OperationPhase",
    "OperationQuery",
    "OperationStatus",
    "OperationUpdateRequest",
    "OriginCopiesAnswer",
    "OriginCopiesAnswerCopiesItem",
    "OriginCopiesRequest",
    "OriginId",
    "OriginObjectKey",
    "OriginObjectName",
    "ParentContinuation",
    "PauseKind",
    "PauseRetention",
    "PeerHeld",
    "PeerHolder",
    "PendingAnchorExpectation",
    "PendingRestore",
    "PublishedImage",
    "PublishedImageRole",
    "PublishedStartupPlan",
    "PushedToolkit",
    "PushedToolkits",
    "QualifiedRemoteMemoryBackends",
    "QualifiedRootfsRealizations",
    "QuotaMode",
    "RangeDiscoveryCoverage",
    "RangeDiscoveryInterest",
    "RangeDiscoveryRequest",
    "RangeDiscoveryResponse",
    "RangePeerMember",
    "RangeProviderHint",
    "ReadinessProbe",
    "ReadyArtifactDescriptor",
    "ReapLease",
    "ReapLeaseClaim",
    "RecoveryBinding",
    "RedisDegradeMode",
    "RegisteredStartupRef",
    "RegisteredTemplateRef",
    "RemoteMemoryBackend",
    "RemoteMemoryBackends",
    "ReplicaCommitAnswer",
    "ReplicaCommitOutcome",
    "ReplicaCommitRequest",
    "ReplicaPeriodSecs",
    "ReplicaReleaseAnswer",
    "ReplicaReleaseOutcome",
    "ReplicaReleaseRequest",
    "RequestedCompletion",
    "ResourceRequest",
    "RestartApplicationRequest",
    "RestoreActivation",
    "RestoreExpiry",
    "RestoreFormat",
    "ResumeAnchorCommand",
    "ResumeMode",
    "RevertAnchorCommand",
    "RootfsChainBase",
    "RootfsChainRef",
    "RootfsRealization",
    "RootfsRealizations",
    "SandboxAnchor",
    "SandboxAnchorSnapshot",
    "SandboxClass",
    "SandboxDiagnostics",
    "SandboxDiagnosticsInstance",
    "SandboxDiagnosticsRequest",
    "SandboxDiagnosticsSample",
    "SandboxEndReason",
    "SandboxEnvdUsage",
    "SandboxGuestUsage",
    "SandboxHostUsage",
    "SandboxId",
    "SandboxLimits",
    "SandboxMemoryGuardRequest",
    "SandboxMountAccess",
    "SandboxNetworkUsage",
    "SandboxProgress",
    "SandboxRestoreSpec",
    "SandboxSentryDump",
    "SandboxSentryDumps",
    "SandboxSentryDumpsRequest",
    "SandboxSentryHealth",
    "SandboxSentryLauncher",
    "SandboxSentryMetric",
    "SandboxSentryReport",
    "SandboxSentryStuck",
    "SandboxUsage",
    "SealedArtifactDescriptor",
    "SealedToolkitSource",
    "ServedFrom",
    "SnapshotReuse",
    "StartupSnapshotOf",
    "StoreArchiveAbandon",
    "StoreArchiveCommit",
    "StoreDistributedTemplates",
    "StoreHandoffCommit",
    "StoreReplicaCommit",
    "StoreReplicaRelease",
    "StoreTemplateDistribution",
    "StoreTemplatePage",
    "StoreTemplateProofs",
    "StoreTemplateRecord",
    "StoreTemplateRegistration",
    "StoreTemplateStartupRecord",
    "StoreToolkit",
    "StoreToolkitBody",
    "StoreToolkitCatalog",
    "StoreToolkitState",
    "StoreWarmFailureRecord",
    "StoreWarmProfile",
    "StoreWarmProfileSet",
    "TcpReadiness",
    "TemplateCatalogChanges",
    "TemplateCatalogEntry",
    "TemplateCatalogPage",
    "TemplateCatalogVersion",
    "TemplateDiskSectors",
    "TemplateExpiryHookAbort",
    "TemplateFilesystem",
    "TemplateFirmware",
    "TemplateFirmwareBoot",
    "TemplateHook",
    "TemplateHookAction",
    "TemplateHookFailure",
    "TemplateHookMode",
    "TemplateHooks",
    "TemplateKernelBoot",
    "TemplateLiveness",
    "TemplateLivenessProbe",
    "TemplateMountSlot",
    "TemplatePlatform",
    "TemplatePublishPlan",
    "TemplateReadiness",
    "TemplateRestart",
    "TemplateRuntime",
    "TemplateSentryOptions",
    "TemplateStart",
    "TemplateStartup",
    "TemplateStartupProducer",
    "TemplateTargetAck",
    "TemplateTargetPush",
    "TemplateTargetRefusal",
    "TemplateTools",
    "TemplateVmShape",
    "Tenancy",
    "TenantArchivedCount",
    "TenantId",
    "TenantName",
    "TenantPolicy",
    "TenantPolicySnapshot",
    "TenantRecord",
    "TenantRegistration",
    "TenantVirt",
    "TokenRate",
    "ToolkitBuildPlan",
    "ToolkitFailRequest",
    "ToolkitHost",
    "ToolkitHosts",
    "ToolkitPushRequest",
    "ToolkitReadyRequest",
    "ToolkitStage",
    "ToolsImage",
    "ToolsKernel",
    "ToolsRelease",
    "ToolsReleaseName",
    "ToolsReleaseStage",
    "ToolsReleaseState",
    "ToolsReleases",
    "UpdateEnvironmentRequest",
    "VcpusResize",
    "Virt",
    "WarmCreateRequest",
    "WarmCreated",
    "WarmFailure",
    "WarmKey",
    "WarmProfileId",
    "WarmResolution",
    "WarmResolutionState",
    "WarmResolveRequest",
    "WarmRestoreStart",
    "WarmSource",
    "WarmStockKillOutcome",
    "WarmStockKillRequest",
    "WarmStockKillResult",
    "WarmStockKilled",
    "WarmStockList",
    "WarmStockListRequest",
    "WarmStockListed",
    "WarmTemplateKind",
    "WarmTemplateView",
];

/// The values of the document's string enumerations, by schema name, sorted by name.
pub const ENUMERATIONS: &[(&str, &[&str])] = &[
    (
        "ApplicationPhase",
        &[
            "absent", "running", "stopping", "starting", "ready", "failed",
        ],
    ),
    ("ApplicationStart", &["restored", "started", "none"]),
    ("ArchiveAbandonOutcome", &["committed", "abandoned"]),
    (
        "ArchiveCommitOutcome",
        &[
            "committed",
            "superseded",
            "deleted",
            "abandoned",
            "expired",
            "refused",
            "stale_copies",
        ],
    ),
    (
        "ArchiveFailure",
        &[
            "publication_failed",
            "resumed",
            "sandbox_ended",
            "expired",
            "not_converging",
            "target_failed",
        ],
    ),
    ("ArchiveTarget", &["object_storage", "none"]),
    ("ArtifactKind", &["rootfs", "snapshot", "toolkit"]),
    (
        "ArtifactProgressState",
        &[
            "building",
            "sealed",
            "publishing",
            "ready",
            "publication_failed",
        ],
    ),
    ("ArtifactReadyOutcome", &["ready", "stale_copies"]),
    ("ArtifactSharing", &["none", "grants", "publish"]),
    (
        "ArtifactState",
        &[
            "staging", "sealed", "ready", "deleting", "purging", "purged",
        ],
    ),
    (
        "AuthorizedArtifactKind",
        &["sealed", "committed", "ready", "held"],
    ),
    ("CondemnationMode", &["dry_run", "observe", "enforce"]),
    ("CondemnationState", &["recorded", "decided", "purged"]),
    ("DeletedReason", &["killed", "expired"]),
    ("DiskAtime", &["noatime", "relatime"]),
    (
        "Disposition",
        &["applied", "not_applied", "gone", "indeterminate"],
    ),
    ("DistributionLevel", &["head", "hot", "disk", "full"]),
    ("EgressMode", &["native"]),
    ("EndedRunOutcome", &["settled", "pending"]),
    ("EnvironmentUpdateMode", &["replace", "patch"]),
    (
        "EvacuationState",
        &["running", "completed", "incomplete", "cancelled"],
    ),
    ("ExpiryAction", &["kill", "pause"]),
    ("HandoffAdoptedMode", &["running", "paused"]),
    ("HandoffExpiryMode", &["running", "paused"]),
    ("HandoffOnTimeout", &["abort", "force_complete"]),
    (
        "HandoffOutcome",
        &[
            "running_on_target",
            "paused_on_target",
            "running_on_source",
            "paused_on_source",
            "archived",
            "ended",
        ],
    ),
    (
        "InternalErrorCode",
        &[
            "invalid_request",
            "unsupported_combination",
            "unauthenticated",
            "forbidden",
            "not_found",
            "lifecycle_conflict",
            "not_capturable",
            "node_registration_required",
            "idempotency_conflict",
            "operation_superseded",
            "anchor_superseded",
            "auth_epoch_conflict",
            "explicit_resume_required",
            "gone",
            "quota_exceeded",
            "capacity_unavailable",
            "owner_unavailable",
            "create_outcome_ambiguous",
            "operation_outcome_ambiguous",
            "artifact_unavailable",
            "publication_failed",
            "restoring",
            "revision_gap",
            "node_tag_conflict",
            "node_tag_taken",
            "not_here",
            "attempt_cancelled",
            "attempt_expired",
            "snapshot_not_ready",
            "snapshot_not_restorable",
            "no_warm",
            "stock_held",
            "warm_ceiling",
            "warm_not_ready",
            "internal",
        ],
    ),
    ("MemResizeMode", &["grow", "grow_and_shrink"]),
    (
        "MemoryCompression",
        &[
            "none", "lz4", "zstd:1", "zstd:2", "zstd:3", "zstd:4", "zstd:5", "zstd:6", "zstd:7",
            "zstd:8", "zstd:9", "zstd:10", "zstd:11", "zstd:12", "zstd:13", "zstd:14", "zstd:15",
            "zstd:16", "zstd:17", "zstd:18", "zstd:19", "zstd:20", "zstd:21", "zstd:22",
        ],
    ),
    (
        "MigrationReason",
        &[
            "unmovable",
            "operation_in_flight",
            "not_running",
            "no_target",
            "stop_timeout",
            "store_unavailable",
            "target_failed",
            "source_failed",
            "aborted",
            "sandbox_ended",
            "deadline",
            "not_converging",
        ],
    ),
    ("MigrationStep", &["queued", "restoring", "done"]),
    (
        "NetworkBindingPhase",
        &["preparing", "transferring", "applied", "closing", "closed"],
    ),
    ("NetworkInspectionProfile", &["packet", "http_tls_sni"]),
    ("NetworkPolicyAllowMode", &["unrestricted", "none", "rules"]),
    ("NetworkPolicyAudit", &["none", "metadata", "full"]),
    ("NetworkPolicySyncMode", &["baseline", "changes"]),
    (
        "NetworkPolicyTransport",
        &["any", "tcp", "udp", "icmp", "icmpv6"],
    ),
    (
        "NetworkPolicyVersionState",
        &["active", "retired", "revoked"],
    ),
    ("NodeBackend", &["firecracker", "cloud-hv", "simulated"]),
    ("NodeCancelCreateOutcome", &["ended", "ready"]),
    (
        "NodeCheckpointParentState",
        &["running", "stopped", "indeterminate"],
    ),
    (
        "NodeCheckpointSnapshotState",
        &["not_created", "created", "indeterminate"],
    ),
    ("NodeCreateOutcome", &["ready", "rejected"]),
    (
        "NodeDiscardRunOutcome",
        &["discarded", "already_ended", "stale"],
    ),
    (
        "NodeLiveFsCapture",
        &["no_capture", "detach_on_pause", "remount_on_resume"],
    ),
    ("NodeLiveFsDelivery", &["nfs"]),
    (
        "NodeMaterializeOutcome",
        &["ready", "rejected", "indeterminate"],
    ),
    (
        "NodeMountAccess",
        &["read_only", "exclusive", "shared_write"],
    ),
    ("NodeMountCacheLookups", &["all", "positive"]),
    (
        "NodeMountCachePreset",
        &[
            "immutable_long_ttl",
            "exclusive_writeback",
            "shared_conservative",
        ],
    ),
    ("NodeMountDaxMode", &["disabled", "window"]),
    ("NodeMountEphemeralFs", &["ext4", "xfs"]),
    ("NodeMountSnapshotPolicy", &["excluded", "read_only"]),
    (
        "NodeMountSourceKind",
        &[
            "host_directory",
            "external_socket",
            "ephemeral",
            "in_band",
            "provider",
        ],
    ),
    (
        "NodeNetworkRequirement",
        &[
            "egress_connect_v4",
            "egress_connect_v6",
            "nat64",
            "dns",
            "native_ipv4",
            "native_ipv6",
            "native_udp",
        ],
    ),
    (
        "NodeNoticeKind",
        &["release_kept_copy", "cancel_fork_child"],
    ),
    (
        "NodeOperationPhase",
        &[
            "prepared",
            "checkpointing",
            "sealed",
            "restoring",
            "applied",
            "failed",
        ],
    ),
    (
        "NodePublicationFailureClass",
        &["retryable", "blocked", "terminal"],
    ),
    (
        "NodePublicationPhase",
        &[
            "local_checkpoint_sealed",
            "encoding",
            "encoded",
            "uploading",
            "published",
            "failed",
            "cancelled",
        ],
    ),
    (
        "NodeRestoreFenceOutcome",
        &["restoring", "running", "failed", "fenced"],
    ),
    (
        "NodeRestoreState",
        &["restoring", "running", "failed", "unknown"],
    ),
    (
        "NodeSandboxLifecycle",
        &[
            "creating",
            "creating_from_artifact",
            "warm",
            "running",
            "snapshotting",
            "pausing",
            "paused_local_ready",
            "resuming",
            "forking",
            "rolling_back",
            "killing",
            "archiving",
            "quarantined",
            "terminal_local",
        ],
    ),
    ("NodeTakeOutcome", &["taken", "no_warm", "rejected"]),
    ("NodeToolkitBuildState", &["building", "ready", "failed"]),
    (
        "NodeToolkitFormat",
        &["directory", "file", "tar", "tar.gz", "zip"],
    ),
    ("NodeToolkitMountMode", &["ro", "rw"]),
    (
        "NodeWarmKillOutcome",
        &["killed", "taken", "held_for_offer", "busy", "not_found"],
    ),
    (
        "ObjectCompression",
        &[
            "none", "lz4", "zstd:1", "zstd:2", "zstd:3", "zstd:4", "zstd:5", "zstd:6", "zstd:7",
            "zstd:8", "zstd:9", "zstd:10", "zstd:11", "zstd:12", "zstd:13", "zstd:14", "zstd:15",
            "zstd:16", "zstd:17", "zstd:18", "zstd:19", "zstd:20", "zstd:21", "zstd:22",
        ],
    ),
    (
        "OperationChildState",
        &["pending", "ready", "rejected", "indeterminate"],
    ),
    (
        "OperationKind",
        &[
            "pause",
            "fork",
            "template_prepare",
            "template_publish",
            "migrate",
            "toolkit_build",
        ],
    ),
    (
        "OperationPhase",
        &["validating", "checkpointing", "distributing", "finalizing"],
    ),
    (
        "OperationStatus",
        &["accepted", "running", "completed", "failed", "reconciling"],
    ),
    ("ParentContinuation", &["continued", "replaced"]),
    ("PauseKind", &["memory", "filesystem_only"]),
    ("PauseRetention", &["archived", "node_local"]),
    (
        "PublishedImageRole",
        &["disk", "upper", "lower", "metadata"],
    ),
    ("QuotaMode", &["off", "approx"]),
    ("RedisDegradeMode", &["local_rate_limit", "fail_closed"]),
    ("RemoteMemoryBackend", &["device"]),
    (
        "ReplicaCommitOutcome",
        &[
            "committed",
            "stale",
            "pending",
            "superseded",
            "deleted",
            "stale_copies",
        ],
    ),
    ("ReplicaReleaseOutcome", &["released", "superseded"]),
    (
        "RequestedCompletion",
        &[
            "archive_committed",
            "children_terminal",
            "children_terminal_and_artifact_ready",
            "artifact_ready",
            "template_registered",
            "migration_settled",
        ],
    ),
    ("RestoreActivation", &["run", "pause"]),
    ("RestoreExpiry", &["fresh", "inherited"]),
    ("ResumeMode", &["memory_restore", "cold_boot"]),
    ("RootfsRealization", &["served", "assembled"]),
    ("SandboxClass", &["latency_sensitive", "best_effort"]),
    (
        "SandboxEndReason",
        &[
            "disk_pressure",
            "oom_killed",
            "vmm_exited",
            "hook_aborted",
            "backing_lost",
            "host_lost",
        ],
    ),
    (
        "SandboxMountAccess",
        &["read_only", "exclusive", "shared_write"],
    ),
    ("SandboxProgress", &["running_source", "archive_committed"]),
    ("SandboxSentryLauncher", &["agent", "oci"]),
    ("ServedFrom", &["warm", "snapshot", "template"]),
    ("SnapshotReuse", &["once", "many"]),
    ("StartupSnapshotOf", &["source", "version"]),
    (
        "StoreToolkitState",
        &["building", "ready", "failed", "deleted"],
    ),
    ("TemplateExpiryHookAbort", &["kill", "filesystem_only"]),
    ("TemplateFilesystem", &["ext4", "erofs", "whole_disk"]),
    ("TemplateHookFailure", &["ignore", "abort"]),
    ("TemplateHookMode", &["sync", "async"]),
    ("TemplateRestart", &["never", "on_failure", "always"]),
    ("TemplateStartupProducer", &["source", "start"]),
    ("TenantVirt", &["any", "hardware", "pvm"]),
    ("ToolsReleaseState", &["staged", "active", "retired"]),
    ("Virt", &["hardware", "pvm"]),
    (
        "WarmResolutionState",
        &[
            "ready",
            "snapshot_not_ready",
            "snapshot_not_restorable",
            "template_unavailable",
        ],
    ),
    (
        "WarmStockKillOutcome",
        &[
            "killed",
            "taken",
            "held_for_offer",
            "busy",
            "not_found",
            "unavailable",
        ],
    ),
    ("WarmTemplateKind", &["latest", "ready_snapshot"]),
];

/// The values of the string enumeration the document names `name`.
pub fn enumeration(name: &str) -> Option<&'static [&'static str]> {
    ENUMERATIONS
        .binary_search_by(|(n, _)| (*n).cmp(name))
        .ok()
        .map(|i| ENUMERATIONS[i].1)
}

/// Whether every pattern of the document compiles.
pub fn patterns_compile() -> bool {
    [
        &RE_0, &RE_1, &RE_2, &RE_3, &RE_4, &RE_5, &RE_6, &RE_7, &RE_8, &RE_9, &RE_10, &RE_11,
        &RE_12, &RE_13, &RE_14, &RE_15, &RE_16, &RE_17, &RE_18, &RE_19, &RE_20, &RE_21, &RE_22,
        &RE_23, &RE_24, &RE_25, &RE_26, &RE_27, &RE_28,
    ]
    .iter()
    .all(|r| r.is_some())
}

impl Validated for models::AbsentAnchorExpectation {
    const NAME: &'static str = "AbsentAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_absent_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::ActiveAnchor {
    const NAME: &'static str = "ActiveAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_active_anchor(value, &At::Root)
    }
}

impl Validated for models::ActiveAnchorExpectation {
    const NAME: &'static str = "ActiveAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_active_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::AnchorCommand {
    const NAME: &'static str = "AnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_command(value, &At::Root)
    }
}

impl Validated for models::AnchorExpectation {
    const NAME: &'static str = "AnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::AnchorPruneAnswer {
    const NAME: &'static str = "AnchorPruneAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_prune_answer(value, &At::Root)
    }
}

impl Validated for models::AnchorPruneRequest {
    const NAME: &'static str = "AnchorPruneRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_prune_request(value, &At::Root)
    }
}

impl Validated for models::AnchorReplica {
    const NAME: &'static str = "AnchorReplica";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_replica(value, &At::Root)
    }
}

impl Validated for models::AnchorStateQuery {
    const NAME: &'static str = "AnchorStateQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_state_query(value, &At::Root)
    }
}

impl Validated for models::AnchorStates {
    const NAME: &'static str = "AnchorStates";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_states(value, &At::Root)
    }
}

impl Validated for models::AnchorWrite {
    const NAME: &'static str = "AnchorWrite";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_anchor_write(value, &At::Root)
    }
}

impl Validated for models::ApplicationPhase {
    const NAME: &'static str = "ApplicationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_phase(value, &At::Root)
    }
}

impl Validated for models::ApplicationStart {
    const NAME: &'static str = "ApplicationStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_start(value, &At::Root)
    }
}

impl Validated for models::ApplicationStatus {
    const NAME: &'static str = "ApplicationStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_status(value, &At::Root)
    }
}

impl Validated for models::ApplicationStop {
    const NAME: &'static str = "ApplicationStop";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_application_stop(value, &At::Root)
    }
}

impl Validated for models::ArchiveAbandonAnswer {
    const NAME: &'static str = "ArchiveAbandonAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_abandon_answer(value, &At::Root)
    }
}

impl Validated for models::ArchiveAbandonOutcome {
    const NAME: &'static str = "ArchiveAbandonOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_abandon_outcome(value, &At::Root)
    }
}

impl Validated for models::ArchiveAbandonRequest {
    const NAME: &'static str = "ArchiveAbandonRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_abandon_request(value, &At::Root)
    }
}

impl Validated for models::ArchiveArtifact {
    const NAME: &'static str = "ArchiveArtifact";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_artifact(value, &At::Root)
    }
}

impl Validated for models::ArchiveCommitAnswer {
    const NAME: &'static str = "ArchiveCommitAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_commit_answer(value, &At::Root)
    }
}

impl Validated for models::ArchiveCommitOutcome {
    const NAME: &'static str = "ArchiveCommitOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_commit_outcome(value, &At::Root)
    }
}

impl Validated for models::ArchiveCommitRequest {
    const NAME: &'static str = "ArchiveCommitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_commit_request(value, &At::Root)
    }
}

impl Validated for models::ArchiveFailRequest {
    const NAME: &'static str = "ArchiveFailRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_fail_request(value, &At::Root)
    }
}

impl Validated for models::ArchiveFailure {
    const NAME: &'static str = "ArchiveFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_failure(value, &At::Root)
    }
}

impl Validated for models::ArchiveTarget {
    const NAME: &'static str = "ArchiveTarget";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archive_target(value, &At::Root)
    }
}

impl Validated for models::ArchivedAnchor {
    const NAME: &'static str = "ArchivedAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archived_anchor(value, &At::Root)
    }
}

impl Validated for models::ArchivedAnchorCounts {
    const NAME: &'static str = "ArchivedAnchorCounts";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archived_anchor_counts(value, &At::Root)
    }
}

impl Validated for models::ArchivedAnchorExpectation {
    const NAME: &'static str = "ArchivedAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_archived_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::ArtifactBlob {
    const NAME: &'static str = "ArtifactBlob";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_blob(value, &At::Root)
    }
}

impl Validated for models::ArtifactKind {
    const NAME: &'static str = "ArtifactKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_kind(value, &At::Root)
    }
}

impl Validated for models::ArtifactManifest {
    const NAME: &'static str = "ArtifactManifest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_manifest(value, &At::Root)
    }
}

impl Validated for models::ArtifactProgress {
    const NAME: &'static str = "ArtifactProgress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_progress(value, &At::Root)
    }
}

impl Validated for models::ArtifactProgressState {
    const NAME: &'static str = "ArtifactProgressState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_progress_state(value, &At::Root)
    }
}

impl Validated for models::ArtifactProviderIdentity {
    const NAME: &'static str = "ArtifactProviderIdentity";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_provider_identity(value, &At::Root)
    }
}

impl Validated for models::ArtifactQueryRequest {
    const NAME: &'static str = "ArtifactQueryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_query_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactReadyAnswer {
    const NAME: &'static str = "ArtifactReadyAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_ready_answer(value, &At::Root)
    }
}

impl Validated for models::ArtifactReadyOutcome {
    const NAME: &'static str = "ArtifactReadyOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_ready_outcome(value, &At::Root)
    }
}

impl Validated for models::ArtifactReadyRequest {
    const NAME: &'static str = "ArtifactReadyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_ready_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactSealRequest {
    const NAME: &'static str = "ArtifactSealRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_seal_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactSharing {
    const NAME: &'static str = "ArtifactSharing";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_sharing(value, &At::Root)
    }
}

impl Validated for models::ArtifactStageRequest {
    const NAME: &'static str = "ArtifactStageRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_stage_request(value, &At::Root)
    }
}

impl Validated for models::ArtifactState {
    const NAME: &'static str = "ArtifactState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_artifact_state(value, &At::Root)
    }
}

impl Validated for models::AuthorizedArtifactDescriptor {
    const NAME: &'static str = "AuthorizedArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_authorized_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::AuthorizedArtifactKind {
    const NAME: &'static str = "AuthorizedArtifactKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_authorized_artifact_kind(value, &At::Root)
    }
}

impl Validated for models::BootStart {
    const NAME: &'static str = "BootStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_boot_start(value, &At::Root)
    }
}

impl Validated for models::CommittedArtifactDescriptor {
    const NAME: &'static str = "CommittedArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_committed_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::Condemnation {
    const NAME: &'static str = "Condemnation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation(value, &At::Root)
    }
}

impl Validated for models::CondemnationDecisionRequest {
    const NAME: &'static str = "CondemnationDecisionRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_decision_request(value, &At::Root)
    }
}

impl Validated for models::CondemnationList {
    const NAME: &'static str = "CondemnationList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_list(value, &At::Root)
    }
}

impl Validated for models::CondemnationMode {
    const NAME: &'static str = "CondemnationMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_mode(value, &At::Root)
    }
}

impl Validated for models::CondemnationPurgeRequest {
    const NAME: &'static str = "CondemnationPurgeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_purge_request(value, &At::Root)
    }
}

impl Validated for models::CondemnationRecordRequest {
    const NAME: &'static str = "CondemnationRecordRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_record_request(value, &At::Root)
    }
}

impl Validated for models::CondemnationState {
    const NAME: &'static str = "CondemnationState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemnation_state(value, &At::Root)
    }
}

impl Validated for models::CondemnedObject {
    const NAME: &'static str = "CondemnedObject";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_condemned_object(value, &At::Root)
    }
}

impl Validated for models::ConfirmAnchorCommand {
    const NAME: &'static str = "ConfirmAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_confirm_anchor_command(value, &At::Root)
    }
}

impl Validated for models::CoordinatorPlan {
    const NAME: &'static str = "CoordinatorPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_coordinator_plan(value, &At::Root)
    }
}

impl Validated for models::DataPlaneEndpoint {
    const NAME: &'static str = "DataPlaneEndpoint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_endpoint(value, &At::Root)
    }
}

impl Validated for models::DataPlaneNode {
    const NAME: &'static str = "DataPlaneNode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_node(value, &At::Root)
    }
}

impl Validated for models::DataPlaneNodeTable {
    const NAME: &'static str = "DataPlaneNodeTable";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_node_table(value, &At::Root)
    }
}

impl Validated for models::DataPlaneOwner {
    const NAME: &'static str = "DataPlaneOwner";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_data_plane_owner(value, &At::Root)
    }
}

impl Validated for models::DeleteAnchorCommand {
    const NAME: &'static str = "DeleteAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_delete_anchor_command(value, &At::Root)
    }
}

impl Validated for models::DeletedAnchor {
    const NAME: &'static str = "DeletedAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_deleted_anchor(value, &At::Root)
    }
}

impl Validated for models::DeletedReason {
    const NAME: &'static str = "DeletedReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_deleted_reason(value, &At::Root)
    }
}

impl Validated for models::DiskAtime {
    const NAME: &'static str = "DiskAtime";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_atime(value, &At::Root)
    }
}

impl Validated for models::Disposition {
    const NAME: &'static str = "Disposition";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disposition(value, &At::Root)
    }
}

impl Validated for models::DistributionLevel {
    const NAME: &'static str = "DistributionLevel";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_distribution_level(value, &At::Root)
    }
}

impl Validated for models::EgressMode {
    const NAME: &'static str = "EgressMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_egress_mode(value, &At::Root)
    }
}

impl Validated for models::EndedRunAnswer {
    const NAME: &'static str = "EndedRunAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ended_run_answer(value, &At::Root)
    }
}

impl Validated for models::EndedRunOutcome {
    const NAME: &'static str = "EndedRunOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ended_run_outcome(value, &At::Root)
    }
}

impl Validated for models::EndedRunReport {
    const NAME: &'static str = "EndedRunReport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ended_run_report(value, &At::Root)
    }
}

impl Validated for models::EnvironmentStatus {
    const NAME: &'static str = "EnvironmentStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_environment_status(value, &At::Root)
    }
}

impl Validated for models::EnvironmentUpdateMode {
    const NAME: &'static str = "EnvironmentUpdateMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_environment_update_mode(value, &At::Root)
    }
}

impl Validated for models::Evacuation {
    const NAME: &'static str = "Evacuation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation(value, &At::Root)
    }
}

impl Validated for models::EvacuationFailure {
    const NAME: &'static str = "EvacuationFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_failure(value, &At::Root)
    }
}

impl Validated for models::EvacuationPage {
    const NAME: &'static str = "EvacuationPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_page(value, &At::Root)
    }
}

impl Validated for models::EvacuationProgress {
    const NAME: &'static str = "EvacuationProgress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_progress(value, &At::Root)
    }
}

impl Validated for models::EvacuationRequest {
    const NAME: &'static str = "EvacuationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_request(value, &At::Root)
    }
}

impl Validated for models::EvacuationStart {
    const NAME: &'static str = "EvacuationStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_start(value, &At::Root)
    }
}

impl Validated for models::EvacuationState {
    const NAME: &'static str = "EvacuationState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_evacuation_state(value, &At::Root)
    }
}

impl Validated for models::ExecReadiness {
    const NAME: &'static str = "ExecReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_exec_readiness(value, &At::Root)
    }
}

impl Validated for models::ExpiredOperationPage {
    const NAME: &'static str = "ExpiredOperationPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_expired_operation_page(value, &At::Root)
    }
}

impl Validated for models::ExpiryAction {
    const NAME: &'static str = "ExpiryAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_expiry_action(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticCpu {
    const NAME: &'static str = "GuestDiagnosticCpu";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_cpu(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticGuard {
    const NAME: &'static str = "GuestDiagnosticGuard";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_guard(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticMemory {
    const NAME: &'static str = "GuestDiagnosticMemory";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_memory(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticProcess {
    const NAME: &'static str = "GuestDiagnosticProcess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_process(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticSample {
    const NAME: &'static str = "GuestDiagnosticSample";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_sample(value, &At::Root)
    }
}

impl Validated for models::GuestDiagnosticWorkload {
    const NAME: &'static str = "GuestDiagnosticWorkload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_diagnostic_workload(value, &At::Root)
    }
}

impl Validated for models::GuestHookRun {
    const NAME: &'static str = "GuestHookRun";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_hook_run(value, &At::Root)
    }
}

impl Validated for models::GuestNetworkShape {
    const NAME: &'static str = "GuestNetworkShape";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_network_shape(value, &At::Root)
    }
}

impl Validated for models::GuestOomKill {
    const NAME: &'static str = "GuestOomKill";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_oom_kill(value, &At::Root)
    }
}

impl Validated for models::GuestSupervisedCommand {
    const NAME: &'static str = "GuestSupervisedCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_supervised_command(value, &At::Root)
    }
}

impl Validated for models::GuestSupervisedEnd {
    const NAME: &'static str = "GuestSupervisedEnd";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_guest_supervised_end(value, &At::Root)
    }
}

impl Validated for models::HandoffAdoptedMode {
    const NAME: &'static str = "HandoffAdoptedMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_adopted_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffAssignRequest {
    const NAME: &'static str = "HandoffAssignRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_assign_request(value, &At::Root)
    }
}

impl Validated for models::HandoffAttempt {
    const NAME: &'static str = "HandoffAttempt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_attempt(value, &At::Root)
    }
}

impl Validated for models::HandoffCommitRequest {
    const NAME: &'static str = "HandoffCommitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_commit_request(value, &At::Root)
    }
}

impl Validated for models::HandoffConfirmRequest {
    const NAME: &'static str = "HandoffConfirmRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_confirm_request(value, &At::Root)
    }
}

impl Validated for models::HandoffExpiryMode {
    const NAME: &'static str = "HandoffExpiryMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_expiry_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffMode {
    const NAME: &'static str = "HandoffMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffOnTimeout {
    const NAME: &'static str = "HandoffOnTimeout";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_on_timeout(value, &At::Root)
    }
}

impl Validated for models::HandoffOutcome {
    const NAME: &'static str = "HandoffOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_outcome(value, &At::Root)
    }
}

impl Validated for models::HandoffPausedMode {
    const NAME: &'static str = "HandoffPausedMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_paused_mode(value, &At::Root)
    }
}

impl Validated for models::HandoffPlan {
    const NAME: &'static str = "HandoffPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_plan(value, &At::Root)
    }
}

impl Validated for models::HandoffRecovery {
    const NAME: &'static str = "HandoffRecovery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_recovery(value, &At::Root)
    }
}

impl Validated for models::HandoffRecoveryPage {
    const NAME: &'static str = "HandoffRecoveryPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_recovery_page(value, &At::Root)
    }
}

impl Validated for models::HandoffRestorePlan {
    const NAME: &'static str = "HandoffRestorePlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_restore_plan(value, &At::Root)
    }
}

impl Validated for models::HandoffRoundRequest {
    const NAME: &'static str = "HandoffRoundRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_round_request(value, &At::Root)
    }
}

impl Validated for models::HandoffRounds {
    const NAME: &'static str = "HandoffRounds";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_rounds(value, &At::Root)
    }
}

impl Validated for models::HandoffRunningMode {
    const NAME: &'static str = "HandoffRunningMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_handoff_running_mode(value, &At::Root)
    }
}

impl Validated for models::HeldArtifactDescriptor {
    const NAME: &'static str = "HeldArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_held_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::HttpReadiness {
    const NAME: &'static str = "HttpReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_http_readiness(value, &At::Root)
    }
}

impl Validated for models::InternalArtifactListResponse {
    const NAME: &'static str = "InternalArtifactListResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_artifact_list_response(value, &At::Root)
    }
}

impl Validated for models::InternalArtifactRecord {
    const NAME: &'static str = "InternalArtifactRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_artifact_record(value, &At::Root)
    }
}

impl Validated for models::InternalError {
    const NAME: &'static str = "InternalError";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_error(value, &At::Root)
    }
}

impl Validated for models::InternalErrorCode {
    const NAME: &'static str = "InternalErrorCode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_error_code(value, &At::Root)
    }
}

impl Validated for models::InternalOperationChild {
    const NAME: &'static str = "InternalOperationChild";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_operation_child(value, &At::Root)
    }
}

impl Validated for models::InternalOperationView {
    const NAME: &'static str = "InternalOperationView";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_internal_operation_view(value, &At::Root)
    }
}

impl Validated for models::LifecyclePolicy {
    const NAME: &'static str = "LifecyclePolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lifecycle_policy(value, &At::Root)
    }
}

impl Validated for models::MemResize {
    const NAME: &'static str = "MemResize";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mem_resize(value, &At::Root)
    }
}

impl Validated for models::MemResizeMode {
    const NAME: &'static str = "MemResizeMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_mem_resize_mode(value, &At::Root)
    }
}

impl Validated for models::MemoryChainRef {
    const NAME: &'static str = "MemoryChainRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_memory_chain_ref(value, &At::Root)
    }
}

impl Validated for models::MemoryCompression {
    const NAME: &'static str = "MemoryCompression";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_memory_compression(value, &At::Root)
    }
}

impl Validated for models::MigrationError {
    const NAME: &'static str = "MigrationError";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_error(value, &At::Root)
    }
}

impl Validated for models::MigrationFailureRequest {
    const NAME: &'static str = "MigrationFailureRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_failure_request(value, &At::Root)
    }
}

impl Validated for models::MigrationReason {
    const NAME: &'static str = "MigrationReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_reason(value, &At::Root)
    }
}

impl Validated for models::MigrationRequest {
    const NAME: &'static str = "MigrationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_request(value, &At::Root)
    }
}

impl Validated for models::MigrationStep {
    const NAME: &'static str = "MigrationStep";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_step(value, &At::Root)
    }
}

impl Validated for models::MigrationStop {
    const NAME: &'static str = "MigrationStop";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_stop(value, &At::Root)
    }
}

impl Validated for models::MigrationView {
    const NAME: &'static str = "MigrationView";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_migration_view(value, &At::Root)
    }
}

impl Validated for models::NetworkBindingPhase {
    const NAME: &'static str = "NetworkBindingPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_binding_phase(value, &At::Root)
    }
}

impl Validated for models::NetworkBindingStatus {
    const NAME: &'static str = "NetworkBindingStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_binding_status(value, &At::Root)
    }
}

impl Validated for models::NetworkCapability {
    const NAME: &'static str = "NetworkCapability";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_capability(value, &At::Root)
    }
}

impl Validated for models::NetworkDns {
    const NAME: &'static str = "NetworkDns";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_dns(value, &At::Root)
    }
}

impl Validated for models::NetworkDnsServer {
    const NAME: &'static str = "NetworkDnsServer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_dns_server(value, &At::Root)
    }
}

impl Validated for models::NetworkInput {
    const NAME: &'static str = "NetworkInput";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_input(value, &At::Root)
    }
}

impl Validated for models::NetworkInspectionProfile {
    const NAME: &'static str = "NetworkInspectionProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_inspection_profile(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyAllow {
    const NAME: &'static str = "NetworkPolicyAllow";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_allow(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyAllowMode {
    const NAME: &'static str = "NetworkPolicyAllowMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_allow_mode(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyAudit {
    const NAME: &'static str = "NetworkPolicyAudit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_audit(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyBinding {
    const NAME: &'static str = "NetworkPolicyBinding";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_binding(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyContentRequest {
    const NAME: &'static str = "NetworkPolicyContentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_content_request(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyCursor {
    const NAME: &'static str = "NetworkPolicyCursor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_cursor(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyDocument {
    const NAME: &'static str = "NetworkPolicyDocument";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_document(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyMetadata {
    const NAME: &'static str = "NetworkPolicyMetadata";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_metadata(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyPin {
    const NAME: &'static str = "NetworkPolicyPin";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_pin(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyPortRange {
    const NAME: &'static str = "NetworkPolicyPortRange";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_port_range(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyRecord {
    const NAME: &'static str = "NetworkPolicyRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_record(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyReference {
    const NAME: &'static str = "NetworkPolicyReference";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_reference(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyRule {
    const NAME: &'static str = "NetworkPolicyRule";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_rule(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicySelection {
    const NAME: &'static str = "NetworkPolicySelection";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_selection(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicySyncMode {
    const NAME: &'static str = "NetworkPolicySyncMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_sync_mode(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicySyncRequest {
    const NAME: &'static str = "NetworkPolicySyncRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_sync_request(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicySyncResponse {
    const NAME: &'static str = "NetworkPolicySyncResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_sync_response(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyTransport {
    const NAME: &'static str = "NetworkPolicyTransport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_transport(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyVersionState {
    const NAME: &'static str = "NetworkPolicyVersionState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_version_state(value, &At::Root)
    }
}

impl Validated for models::NodeAnchorFence {
    const NAME: &'static str = "NodeAnchorFence";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_anchor_fence(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactHoldRequest {
    const NAME: &'static str = "NodeArtifactHoldRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_hold_request(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactHoldResult {
    const NAME: &'static str = "NodeArtifactHoldResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_hold_result(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactPrefetchRequest {
    const NAME: &'static str = "NodeArtifactPrefetchRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_prefetch_request(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactPrefetchResult {
    const NAME: &'static str = "NodeArtifactPrefetchResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_prefetch_result(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactReleaseRequest {
    const NAME: &'static str = "NodeArtifactReleaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_release_request(value, &At::Root)
    }
}

impl Validated for models::NodeArtifactReleaseResult {
    const NAME: &'static str = "NodeArtifactReleaseResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_artifact_release_result(value, &At::Root)
    }
}

impl Validated for models::NodeBackend {
    const NAME: &'static str = "NodeBackend";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_backend(value, &At::Root)
    }
}

impl Validated for models::NodeBootConfigured {
    const NAME: &'static str = "NodeBootConfigured";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_boot_configured(value, &At::Root)
    }
}

impl Validated for models::NodeBootMarks {
    const NAME: &'static str = "NodeBootMarks";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_boot_marks(value, &At::Root)
    }
}

impl Validated for models::NodeBootRegistered {
    const NAME: &'static str = "NodeBootRegistered";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_boot_registered(value, &At::Root)
    }
}

impl Validated for models::NodeCancelCreateAnswer {
    const NAME: &'static str = "NodeCancelCreateAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cancel_create_answer(value, &At::Root)
    }
}

impl Validated for models::NodeCancelCreateOutcome {
    const NAME: &'static str = "NodeCancelCreateOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cancel_create_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeCancelCreateRequest {
    const NAME: &'static str = "NodeCancelCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cancel_create_request(value, &At::Root)
    }
}

impl Validated for models::NodeCheckpointFailure {
    const NAME: &'static str = "NodeCheckpointFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_checkpoint_failure(value, &At::Root)
    }
}

impl Validated for models::NodeCheckpointParentState {
    const NAME: &'static str = "NodeCheckpointParentState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_checkpoint_parent_state(value, &At::Root)
    }
}

impl Validated for models::NodeCheckpointSnapshotState {
    const NAME: &'static str = "NodeCheckpointSnapshotState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_checkpoint_snapshot_state(value, &At::Root)
    }
}

impl Validated for models::NodeClass {
    const NAME: &'static str = "NodeClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_class(value, &At::Root)
    }
}

impl Validated for models::NodeCondemnation {
    const NAME: &'static str = "NodeCondemnation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_condemnation(value, &At::Root)
    }
}

impl Validated for models::NodeCondemnationAck {
    const NAME: &'static str = "NodeCondemnationAck";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_condemnation_ack(value, &At::Root)
    }
}

impl Validated for models::NodeContact {
    const NAME: &'static str = "NodeContact";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact(value, &At::Root)
    }
}

impl Validated for models::NodeContactQuery {
    const NAME: &'static str = "NodeContactQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact_query(value, &At::Root)
    }
}

impl Validated for models::NodeContactState {
    const NAME: &'static str = "NodeContactState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact_state(value, &At::Root)
    }
}

impl Validated for models::NodeContactStates {
    const NAME: &'static str = "NodeContactStates";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contact_states(value, &At::Root)
    }
}

impl Validated for models::NodeContacts {
    const NAME: &'static str = "NodeContacts";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contacts(value, &At::Root)
    }
}

impl Validated for models::NodeContactsRecorded {
    const NAME: &'static str = "NodeContactsRecorded";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_contacts_recorded(value, &At::Root)
    }
}

impl Validated for models::NodeCpuLabel {
    const NAME: &'static str = "NodeCpuLabel";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_cpu_label(value, &At::Root)
    }
}

impl Validated for models::NodeCreateOutcome {
    const NAME: &'static str = "NodeCreateOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeCreateRequest {
    const NAME: &'static str = "NodeCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_request(value, &At::Root)
    }
}

impl Validated for models::NodeCreateResponse {
    const NAME: &'static str = "NodeCreateResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_response(value, &At::Root)
    }
}

impl Validated for models::NodeCreateTiming {
    const NAME: &'static str = "NodeCreateTiming";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_create_timing(value, &At::Root)
    }
}

impl Validated for models::NodeDiscardRunAnswer {
    const NAME: &'static str = "NodeDiscardRunAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_discard_run_answer(value, &At::Root)
    }
}

impl Validated for models::NodeDiscardRunOutcome {
    const NAME: &'static str = "NodeDiscardRunOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_discard_run_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeDiscardRunRequest {
    const NAME: &'static str = "NodeDiscardRunRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_discard_run_request(value, &At::Root)
    }
}

impl Validated for models::NodeEffectiveNetwork {
    const NAME: &'static str = "NodeEffectiveNetwork";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_effective_network(value, &At::Root)
    }
}

impl Validated for models::NodeExport {
    const NAME: &'static str = "NodeExport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_export(value, &At::Root)
    }
}

impl Validated for models::NodeExportRequest {
    const NAME: &'static str = "NodeExportRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_export_request(value, &At::Root)
    }
}

impl Validated for models::NodeForkSourceRequest {
    const NAME: &'static str = "NodeForkSourceRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_fork_source_request(value, &At::Root)
    }
}

impl Validated for models::NodeForkSourceSealed {
    const NAME: &'static str = "NodeForkSourceSealed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_fork_source_sealed(value, &At::Root)
    }
}

impl Validated for models::NodeInboundHoldRequest {
    const NAME: &'static str = "NodeInboundHoldRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_hold_request(value, &At::Root)
    }
}

impl Validated for models::NodeInboundHoldResult {
    const NAME: &'static str = "NodeInboundHoldResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_hold_result(value, &At::Root)
    }
}

impl Validated for models::NodeInboundReleaseRequest {
    const NAME: &'static str = "NodeInboundReleaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_release_request(value, &At::Root)
    }
}

impl Validated for models::NodeInboundReleaseResult {
    const NAME: &'static str = "NodeInboundReleaseResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_inbound_release_result(value, &At::Root)
    }
}

impl Validated for models::NodeInstanceKey {
    const NAME: &'static str = "NodeInstanceKey";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_instance_key(value, &At::Root)
    }
}

impl Validated for models::NodeKillRequest {
    const NAME: &'static str = "NodeKillRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_kill_request(value, &At::Root)
    }
}

impl Validated for models::NodeLiveFs {
    const NAME: &'static str = "NodeLiveFs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_live_fs(value, &At::Root)
    }
}

impl Validated for models::NodeLiveFsCapture {
    const NAME: &'static str = "NodeLiveFsCapture";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_live_fs_capture(value, &At::Root)
    }
}

impl Validated for models::NodeLiveFsDelivery {
    const NAME: &'static str = "NodeLiveFsDelivery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_live_fs_delivery(value, &At::Root)
    }
}

impl Validated for models::NodeMaterializeOutcome {
    const NAME: &'static str = "NodeMaterializeOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_materialize_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeMaterializeRequest {
    const NAME: &'static str = "NodeMaterializeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_materialize_request(value, &At::Root)
    }
}

impl Validated for models::NodeMaterializeResult {
    const NAME: &'static str = "NodeMaterializeResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_materialize_result(value, &At::Root)
    }
}

impl Validated for models::NodeMountAccess {
    const NAME: &'static str = "NodeMountAccess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_access(value, &At::Root)
    }
}

impl Validated for models::NodeMountCacheLookups {
    const NAME: &'static str = "NodeMountCacheLookups";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_cache_lookups(value, &At::Root)
    }
}

impl Validated for models::NodeMountCachePreset {
    const NAME: &'static str = "NodeMountCachePreset";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_cache_preset(value, &At::Root)
    }
}

impl Validated for models::NodeMountDax {
    const NAME: &'static str = "NodeMountDax";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_dax(value, &At::Root)
    }
}

impl Validated for models::NodeMountDaxMode {
    const NAME: &'static str = "NodeMountDaxMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_dax_mode(value, &At::Root)
    }
}

impl Validated for models::NodeMountDeclaration {
    const NAME: &'static str = "NodeMountDeclaration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_declaration(value, &At::Root)
    }
}

impl Validated for models::NodeMountDeviceProfile {
    const NAME: &'static str = "NodeMountDeviceProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_device_profile(value, &At::Root)
    }
}

impl Validated for models::NodeMountEphemeralFs {
    const NAME: &'static str = "NodeMountEphemeralFs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_ephemeral_fs(value, &At::Root)
    }
}

impl Validated for models::NodeMountSnapshotPolicy {
    const NAME: &'static str = "NodeMountSnapshotPolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_snapshot_policy(value, &At::Root)
    }
}

impl Validated for models::NodeMountSource {
    const NAME: &'static str = "NodeMountSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_source(value, &At::Root)
    }
}

impl Validated for models::NodeMountSourceKind {
    const NAME: &'static str = "NodeMountSourceKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mount_source_kind(value, &At::Root)
    }
}

impl Validated for models::NodeMutationRequest {
    const NAME: &'static str = "NodeMutationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_mutation_request(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkAuthority {
    const NAME: &'static str = "NodeNetworkAuthority";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_authority(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkInput {
    const NAME: &'static str = "NodeNetworkInput";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_input(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkPolicyPrepareRequest {
    const NAME: &'static str = "NodeNetworkPolicyPrepareRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_policy_prepare_request(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkPolicySyncResponse {
    const NAME: &'static str = "NodeNetworkPolicySyncResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_policy_sync_response(value, &At::Root)
    }
}

impl Validated for models::NodeNetworkRequirement {
    const NAME: &'static str = "NodeNetworkRequirement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_network_requirement(value, &At::Root)
    }
}

impl Validated for models::NodeNotice {
    const NAME: &'static str = "NodeNotice";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice(value, &At::Root)
    }
}

impl Validated for models::NodeNoticeBatch {
    const NAME: &'static str = "NodeNoticeBatch";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_batch(value, &At::Root)
    }
}

impl Validated for models::NodeNoticeKind {
    const NAME: &'static str = "NodeNoticeKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_kind(value, &At::Root)
    }
}

impl Validated for models::NodeNoticePage {
    const NAME: &'static str = "NodeNoticePage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_page(value, &At::Root)
    }
}

impl Validated for models::NodeNoticeRequest {
    const NAME: &'static str = "NodeNoticeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_notice_request(value, &At::Root)
    }
}

impl Validated for models::NodeObjectCopy {
    const NAME: &'static str = "NodeObjectCopy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_object_copy(value, &At::Root)
    }
}

impl Validated for models::NodeObjectVerification {
    const NAME: &'static str = "NodeObjectVerification";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_object_verification(value, &At::Root)
    }
}

impl Validated for models::NodeObjectsVerified {
    const NAME: &'static str = "NodeObjectsVerified";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_objects_verified(value, &At::Root)
    }
}

impl Validated for models::NodeOperationAccepted {
    const NAME: &'static str = "NodeOperationAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_operation_accepted(value, &At::Root)
    }
}

impl Validated for models::NodeOperationDisposition {
    const NAME: &'static str = "NodeOperationDisposition";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_operation_disposition(value, &At::Root)
    }
}

impl Validated for models::NodeOperationPhase {
    const NAME: &'static str = "NodeOperationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_operation_phase(value, &At::Root)
    }
}

impl Validated for models::NodePauseRequest {
    const NAME: &'static str = "NodePauseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_pause_request(value, &At::Root)
    }
}

impl Validated for models::NodePauseSealed {
    const NAME: &'static str = "NodePauseSealed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_pause_sealed(value, &At::Root)
    }
}

impl Validated for models::NodePeerEndpoint {
    const NAME: &'static str = "NodePeerEndpoint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_peer_endpoint(value, &At::Root)
    }
}

impl Validated for models::NodeProbe {
    const NAME: &'static str = "NodeProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_probe(value, &At::Root)
    }
}

impl Validated for models::NodePublicationFailure {
    const NAME: &'static str = "NodePublicationFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_failure(value, &At::Root)
    }
}

impl Validated for models::NodePublicationFailureClass {
    const NAME: &'static str = "NodePublicationFailureClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_failure_class(value, &At::Root)
    }
}

impl Validated for models::NodePublicationPhase {
    const NAME: &'static str = "NodePublicationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_phase(value, &At::Root)
    }
}

impl Validated for models::NodePublicationRequest {
    const NAME: &'static str = "NodePublicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_request(value, &At::Root)
    }
}

impl Validated for models::NodePublicationStatus {
    const NAME: &'static str = "NodePublicationStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publication_status(value, &At::Root)
    }
}

impl Validated for models::NodePublishStartup {
    const NAME: &'static str = "NodePublishStartup";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_publish_startup(value, &At::Root)
    }
}

impl Validated for models::NodeRecord {
    const NAME: &'static str = "NodeRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_record(value, &At::Root)
    }
}

impl Validated for models::NodeRegistrationAccepted {
    const NAME: &'static str = "NodeRegistrationAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_registration_accepted(value, &At::Root)
    }
}

impl Validated for models::NodeRegistrationRequest {
    const NAME: &'static str = "NodeRegistrationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_registration_request(value, &At::Root)
    }
}

impl Validated for models::NodeRegistrySnapshot {
    const NAME: &'static str = "NodeRegistrySnapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_registry_snapshot(value, &At::Root)
    }
}

impl Validated for models::NodeResizeRequest {
    const NAME: &'static str = "NodeResizeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resize_request(value, &At::Root)
    }
}

impl Validated for models::NodeResourceCatalog {
    const NAME: &'static str = "NodeResourceCatalog";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resource_catalog(value, &At::Root)
    }
}

impl Validated for models::NodeRestartApplicationRequest {
    const NAME: &'static str = "NodeRestartApplicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restart_application_request(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreAttempt {
    const NAME: &'static str = "NodeRestoreAttempt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_attempt(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreFence {
    const NAME: &'static str = "NodeRestoreFence";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_fence(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreFenceAnswer {
    const NAME: &'static str = "NodeRestoreFenceAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_fence_answer(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreFenceOutcome {
    const NAME: &'static str = "NodeRestoreFenceOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_fence_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreRequest {
    const NAME: &'static str = "NodeRestoreRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_request(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreSnapshotConfigured {
    const NAME: &'static str = "NodeRestoreSnapshotConfigured";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_snapshot_configured(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreSnapshotRegistered {
    const NAME: &'static str = "NodeRestoreSnapshotRegistered";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_snapshot_registered(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreStartupLocal {
    const NAME: &'static str = "NodeRestoreStartupLocal";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_startup_local(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreStartupRegistered {
    const NAME: &'static str = "NodeRestoreStartupRegistered";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_startup_registered(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreState {
    const NAME: &'static str = "NodeRestoreState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_state(value, &At::Root)
    }
}

impl Validated for models::NodeRestoreStatus {
    const NAME: &'static str = "NodeRestoreStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_restore_status(value, &At::Root)
    }
}

impl Validated for models::NodeResumeReady {
    const NAME: &'static str = "NodeResumeReady";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resume_ready(value, &At::Root)
    }
}

impl Validated for models::NodeResumeRequest {
    const NAME: &'static str = "NodeResumeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_resume_request(value, &At::Root)
    }
}

impl Validated for models::NodeRollbackRequest {
    const NAME: &'static str = "NodeRollbackRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_rollback_request(value, &At::Root)
    }
}

impl Validated for models::NodeRootfsCheckpointAccepted {
    const NAME: &'static str = "NodeRootfsCheckpointAccepted";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_rootfs_checkpoint_accepted(value, &At::Root)
    }
}

impl Validated for models::NodeRootfsCheckpointRequest {
    const NAME: &'static str = "NodeRootfsCheckpointRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_rootfs_checkpoint_request(value, &At::Root)
    }
}

impl Validated for models::NodeRunFence {
    const NAME: &'static str = "NodeRunFence";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_run_fence(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxExports {
    const NAME: &'static str = "NodeSandboxExports";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_exports(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxLifecycle {
    const NAME: &'static str = "NodeSandboxLifecycle";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_lifecycle(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxPatchRequest {
    const NAME: &'static str = "NodeSandboxPatchRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_patch_request(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxQueryRequest {
    const NAME: &'static str = "NodeSandboxQueryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_query_request(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxQueryResponse {
    const NAME: &'static str = "NodeSandboxQueryResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_query_response(value, &At::Root)
    }
}

impl Validated for models::NodeSandboxRecord {
    const NAME: &'static str = "NodeSandboxRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_sandbox_record(value, &At::Root)
    }
}

impl Validated for models::NodeStart {
    const NAME: &'static str = "NodeStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_start(value, &At::Root)
    }
}

impl Validated for models::NodeTakeOutcome {
    const NAME: &'static str = "NodeTakeOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_take_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeTakeRequest {
    const NAME: &'static str = "NodeTakeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_take_request(value, &At::Root)
    }
}

impl Validated for models::NodeTakeResponse {
    const NAME: &'static str = "NodeTakeResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_take_response(value, &At::Root)
    }
}

impl Validated for models::NodeTemplatePrepareRequest {
    const NAME: &'static str = "NodeTemplatePrepareRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_template_prepare_request(value, &At::Root)
    }
}

impl Validated for models::NodeTemplatePublishRequest {
    const NAME: &'static str = "NodeTemplatePublishRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_template_publish_request(value, &At::Root)
    }
}

impl Validated for models::NodeTemplatePublished {
    const NAME: &'static str = "NodeTemplatePublished";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_template_published(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitBuild {
    const NAME: &'static str = "NodeToolkitBuild";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_build(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitBuildRequest {
    const NAME: &'static str = "NodeToolkitBuildRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_build_request(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitBuildState {
    const NAME: &'static str = "NodeToolkitBuildState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_build_state(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitFormat {
    const NAME: &'static str = "NodeToolkitFormat";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_format(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitMount {
    const NAME: &'static str = "NodeToolkitMount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_mount(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitMountMode {
    const NAME: &'static str = "NodeToolkitMountMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_mount_mode(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitOwner {
    const NAME: &'static str = "NodeToolkitOwner";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_owner(value, &At::Root)
    }
}

impl Validated for models::NodeToolkitSource {
    const NAME: &'static str = "NodeToolkitSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_toolkit_source(value, &At::Root)
    }
}

impl Validated for models::NodeUpdateEnvironmentRequest {
    const NAME: &'static str = "NodeUpdateEnvironmentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_update_environment_request(value, &At::Root)
    }
}

impl Validated for models::NodeUpdateNetworkPolicyRequest {
    const NAME: &'static str = "NodeUpdateNetworkPolicyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_update_network_policy_request(value, &At::Root)
    }
}

impl Validated for models::NodeWarmKillOutcome {
    const NAME: &'static str = "NodeWarmKillOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_kill_outcome(value, &At::Root)
    }
}

impl Validated for models::NodeWarmKillRequest {
    const NAME: &'static str = "NodeWarmKillRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_kill_request(value, &At::Root)
    }
}

impl Validated for models::NodeWarmKillResponse {
    const NAME: &'static str = "NodeWarmKillResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_kill_response(value, &At::Root)
    }
}

impl Validated for models::NodeWarmListRequest {
    const NAME: &'static str = "NodeWarmListRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_list_request(value, &At::Root)
    }
}

impl Validated for models::NodeWarmListResponse {
    const NAME: &'static str = "NodeWarmListResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_list_response(value, &At::Root)
    }
}

impl Validated for models::NodeWarmListed {
    const NAME: &'static str = "NodeWarmListed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_listed(value, &At::Root)
    }
}

impl Validated for models::NodeWarmSpec {
    const NAME: &'static str = "NodeWarmSpec";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_warm_spec(value, &At::Root)
    }
}

impl Validated for models::NodeWatchBatch {
    const NAME: &'static str = "NodeWatchBatch";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_watch_batch(value, &At::Root)
    }
}

impl Validated for models::NodeWatchEvent {
    const NAME: &'static str = "NodeWatchEvent";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_watch_event(value, &At::Root)
    }
}

impl Validated for models::NodeWorkload {
    const NAME: &'static str = "NodeWorkload";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_workload(value, &At::Root)
    }
}

impl Validated for models::ObjectCompression {
    const NAME: &'static str = "ObjectCompression";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_compression(value, &At::Root)
    }
}

impl Validated for models::ObjectCopyRef {
    const NAME: &'static str = "ObjectCopyRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_copy_ref(value, &At::Root)
    }
}

impl Validated for models::ObjectReachAnswer {
    const NAME: &'static str = "ObjectReachAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_reach_answer(value, &At::Root)
    }
}

impl Validated for models::ObjectReachQuery {
    const NAME: &'static str = "ObjectReachQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_object_reach_query(value, &At::Root)
    }
}

impl Validated for models::OperationChanges {
    const NAME: &'static str = "OperationChanges";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_changes(value, &At::Root)
    }
}

impl Validated for models::OperationChildState {
    const NAME: &'static str = "OperationChildState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_child_state(value, &At::Root)
    }
}

impl Validated for models::OperationCreateRequest {
    const NAME: &'static str = "OperationCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_create_request(value, &At::Root)
    }
}

impl Validated for models::OperationEvent {
    const NAME: &'static str = "OperationEvent";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_event(value, &At::Root)
    }
}

impl Validated for models::OperationEventBatch {
    const NAME: &'static str = "OperationEventBatch";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_event_batch(value, &At::Root)
    }
}

impl Validated for models::OperationFailureRequest {
    const NAME: &'static str = "OperationFailureRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_failure_request(value, &At::Root)
    }
}

impl Validated for models::OperationKind {
    const NAME: &'static str = "OperationKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_kind(value, &At::Root)
    }
}

impl Validated for models::OperationKnown {
    const NAME: &'static str = "OperationKnown";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_known(value, &At::Root)
    }
}

impl Validated for models::OperationLease {
    const NAME: &'static str = "OperationLease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_lease(value, &At::Root)
    }
}

impl Validated for models::OperationLeaseRequest {
    const NAME: &'static str = "OperationLeaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_lease_request(value, &At::Root)
    }
}

impl Validated for models::OperationPhase {
    const NAME: &'static str = "OperationPhase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_phase(value, &At::Root)
    }
}

impl Validated for models::OperationQuery {
    const NAME: &'static str = "OperationQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_query(value, &At::Root)
    }
}

impl Validated for models::OperationStatus {
    const NAME: &'static str = "OperationStatus";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_status(value, &At::Root)
    }
}

impl Validated for models::OperationUpdateRequest {
    const NAME: &'static str = "OperationUpdateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_operation_update_request(value, &At::Root)
    }
}

impl Validated for models::OriginCopiesAnswer {
    const NAME: &'static str = "OriginCopiesAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copies_answer(value, &At::Root)
    }
}

impl Validated for models::OriginCopiesAnswerCopiesItem {
    const NAME: &'static str = "OriginCopiesAnswerCopiesItem";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copies_answer_copies_item(value, &At::Root)
    }
}

impl Validated for models::OriginCopiesRequest {
    const NAME: &'static str = "OriginCopiesRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copies_request(value, &At::Root)
    }
}

impl Validated for models::ParentContinuation {
    const NAME: &'static str = "ParentContinuation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_parent_continuation(value, &At::Root)
    }
}

impl Validated for models::PauseKind {
    const NAME: &'static str = "PauseKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_kind(value, &At::Root)
    }
}

impl Validated for models::PauseRetention {
    const NAME: &'static str = "PauseRetention";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pause_retention(value, &At::Root)
    }
}

impl Validated for models::PeerHeld {
    const NAME: &'static str = "PeerHeld";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_peer_held(value, &At::Root)
    }
}

impl Validated for models::PeerHolder {
    const NAME: &'static str = "PeerHolder";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_peer_holder(value, &At::Root)
    }
}

impl Validated for models::PendingAnchorExpectation {
    const NAME: &'static str = "PendingAnchorExpectation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pending_anchor_expectation(value, &At::Root)
    }
}

impl Validated for models::PendingRestore {
    const NAME: &'static str = "PendingRestore";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pending_restore(value, &At::Root)
    }
}

impl Validated for models::PublishedImage {
    const NAME: &'static str = "PublishedImage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_published_image(value, &At::Root)
    }
}

impl Validated for models::PublishedImageRole {
    const NAME: &'static str = "PublishedImageRole";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_published_image_role(value, &At::Root)
    }
}

impl Validated for models::PublishedStartupPlan {
    const NAME: &'static str = "PublishedStartupPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_published_startup_plan(value, &At::Root)
    }
}

impl Validated for models::PushedToolkit {
    const NAME: &'static str = "PushedToolkit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pushed_toolkit(value, &At::Root)
    }
}

impl Validated for models::PushedToolkits {
    const NAME: &'static str = "PushedToolkits";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_pushed_toolkits(value, &At::Root)
    }
}

impl Validated for models::QuotaMode {
    const NAME: &'static str = "QuotaMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_quota_mode(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryCoverage {
    const NAME: &'static str = "RangeDiscoveryCoverage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_coverage(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryInterest {
    const NAME: &'static str = "RangeDiscoveryInterest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_interest(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryRequest {
    const NAME: &'static str = "RangeDiscoveryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_request(value, &At::Root)
    }
}

impl Validated for models::RangeDiscoveryResponse {
    const NAME: &'static str = "RangeDiscoveryResponse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_discovery_response(value, &At::Root)
    }
}

impl Validated for models::RangePeerMember {
    const NAME: &'static str = "RangePeerMember";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_peer_member(value, &At::Root)
    }
}

impl Validated for models::RangeProviderHint {
    const NAME: &'static str = "RangeProviderHint";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_range_provider_hint(value, &At::Root)
    }
}

impl Validated for models::ReadinessProbe {
    const NAME: &'static str = "ReadinessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_readiness_probe(value, &At::Root)
    }
}

impl Validated for models::ReadyArtifactDescriptor {
    const NAME: &'static str = "ReadyArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ready_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::ReapLease {
    const NAME: &'static str = "ReapLease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reap_lease(value, &At::Root)
    }
}

impl Validated for models::ReapLeaseClaim {
    const NAME: &'static str = "ReapLeaseClaim";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_reap_lease_claim(value, &At::Root)
    }
}

impl Validated for models::RecoveryBinding {
    const NAME: &'static str = "RecoveryBinding";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_recovery_binding(value, &At::Root)
    }
}

impl Validated for models::RedisDegradeMode {
    const NAME: &'static str = "RedisDegradeMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_redis_degrade_mode(value, &At::Root)
    }
}

impl Validated for models::RegisteredStartupRef {
    const NAME: &'static str = "RegisteredStartupRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_registered_startup_ref(value, &At::Root)
    }
}

impl Validated for models::RegisteredTemplateRef {
    const NAME: &'static str = "RegisteredTemplateRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_registered_template_ref(value, &At::Root)
    }
}

impl Validated for models::RemoteMemoryBackend {
    const NAME: &'static str = "RemoteMemoryBackend";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_remote_memory_backend(value, &At::Root)
    }
}

impl Validated for models::ReplicaCommitAnswer {
    const NAME: &'static str = "ReplicaCommitAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_commit_answer(value, &At::Root)
    }
}

impl Validated for models::ReplicaCommitOutcome {
    const NAME: &'static str = "ReplicaCommitOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_commit_outcome(value, &At::Root)
    }
}

impl Validated for models::ReplicaCommitRequest {
    const NAME: &'static str = "ReplicaCommitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_commit_request(value, &At::Root)
    }
}

impl Validated for models::ReplicaReleaseAnswer {
    const NAME: &'static str = "ReplicaReleaseAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_release_answer(value, &At::Root)
    }
}

impl Validated for models::ReplicaReleaseOutcome {
    const NAME: &'static str = "ReplicaReleaseOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_release_outcome(value, &At::Root)
    }
}

impl Validated for models::ReplicaReleaseRequest {
    const NAME: &'static str = "ReplicaReleaseRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_replica_release_request(value, &At::Root)
    }
}

impl Validated for models::RequestedCompletion {
    const NAME: &'static str = "RequestedCompletion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_requested_completion(value, &At::Root)
    }
}

impl Validated for models::ResourceRequest {
    const NAME: &'static str = "ResourceRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resource_request(value, &At::Root)
    }
}

impl Validated for models::RestartApplicationRequest {
    const NAME: &'static str = "RestartApplicationRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restart_application_request(value, &At::Root)
    }
}

impl Validated for models::RestoreActivation {
    const NAME: &'static str = "RestoreActivation";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_activation(value, &At::Root)
    }
}

impl Validated for models::RestoreExpiry {
    const NAME: &'static str = "RestoreExpiry";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_expiry(value, &At::Root)
    }
}

impl Validated for models::RestoreFormat {
    const NAME: &'static str = "RestoreFormat";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_restore_format(value, &At::Root)
    }
}

impl Validated for models::ResumeAnchorCommand {
    const NAME: &'static str = "ResumeAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resume_anchor_command(value, &At::Root)
    }
}

impl Validated for models::ResumeMode {
    const NAME: &'static str = "ResumeMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_resume_mode(value, &At::Root)
    }
}

impl Validated for models::RevertAnchorCommand {
    const NAME: &'static str = "RevertAnchorCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_revert_anchor_command(value, &At::Root)
    }
}

impl Validated for models::RootfsChainBase {
    const NAME: &'static str = "RootfsChainBase";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_chain_base(value, &At::Root)
    }
}

impl Validated for models::RootfsChainRef {
    const NAME: &'static str = "RootfsChainRef";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_chain_ref(value, &At::Root)
    }
}

impl Validated for models::RootfsRealization {
    const NAME: &'static str = "RootfsRealization";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_rootfs_realization(value, &At::Root)
    }
}

impl Validated for models::SandboxAnchor {
    const NAME: &'static str = "SandboxAnchor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_anchor(value, &At::Root)
    }
}

impl Validated for models::SandboxAnchorSnapshot {
    const NAME: &'static str = "SandboxAnchorSnapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_anchor_snapshot(value, &At::Root)
    }
}

impl Validated for models::SandboxClass {
    const NAME: &'static str = "SandboxClass";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_class(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnostics {
    const NAME: &'static str = "SandboxDiagnostics";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnosticsInstance {
    const NAME: &'static str = "SandboxDiagnosticsInstance";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics_instance(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnosticsRequest {
    const NAME: &'static str = "SandboxDiagnosticsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics_request(value, &At::Root)
    }
}

impl Validated for models::SandboxDiagnosticsSample {
    const NAME: &'static str = "SandboxDiagnosticsSample";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_diagnostics_sample(value, &At::Root)
    }
}

impl Validated for models::SandboxEndReason {
    const NAME: &'static str = "SandboxEndReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_end_reason(value, &At::Root)
    }
}

impl Validated for models::SandboxEnvdUsage {
    const NAME: &'static str = "SandboxEnvdUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_envd_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxGuestUsage {
    const NAME: &'static str = "SandboxGuestUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_guest_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxHostUsage {
    const NAME: &'static str = "SandboxHostUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_host_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxLimits {
    const NAME: &'static str = "SandboxLimits";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_limits(value, &At::Root)
    }
}

impl Validated for models::SandboxMemoryGuardRequest {
    const NAME: &'static str = "SandboxMemoryGuardRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_memory_guard_request(value, &At::Root)
    }
}

impl Validated for models::SandboxMountAccess {
    const NAME: &'static str = "SandboxMountAccess";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_mount_access(value, &At::Root)
    }
}

impl Validated for models::SandboxNetworkUsage {
    const NAME: &'static str = "SandboxNetworkUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_network_usage(value, &At::Root)
    }
}

impl Validated for models::SandboxProgress {
    const NAME: &'static str = "SandboxProgress";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_progress(value, &At::Root)
    }
}

impl Validated for models::SandboxRestoreSpec {
    const NAME: &'static str = "SandboxRestoreSpec";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_restore_spec(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryDump {
    const NAME: &'static str = "SandboxSentryDump";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_dump(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryDumps {
    const NAME: &'static str = "SandboxSentryDumps";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_dumps(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryDumpsRequest {
    const NAME: &'static str = "SandboxSentryDumpsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_dumps_request(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryHealth {
    const NAME: &'static str = "SandboxSentryHealth";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_health(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryLauncher {
    const NAME: &'static str = "SandboxSentryLauncher";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_launcher(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryMetric {
    const NAME: &'static str = "SandboxSentryMetric";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_metric(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryReport {
    const NAME: &'static str = "SandboxSentryReport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_report(value, &At::Root)
    }
}

impl Validated for models::SandboxSentryStuck {
    const NAME: &'static str = "SandboxSentryStuck";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sentry_stuck(value, &At::Root)
    }
}

impl Validated for models::SandboxUsage {
    const NAME: &'static str = "SandboxUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_usage(value, &At::Root)
    }
}

impl Validated for models::SealedArtifactDescriptor {
    const NAME: &'static str = "SealedArtifactDescriptor";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sealed_artifact_descriptor(value, &At::Root)
    }
}

impl Validated for models::SealedToolkitSource {
    const NAME: &'static str = "SealedToolkitSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sealed_toolkit_source(value, &At::Root)
    }
}

impl Validated for models::ServedFrom {
    const NAME: &'static str = "ServedFrom";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_served_from(value, &At::Root)
    }
}

impl Validated for models::SnapshotReuse {
    const NAME: &'static str = "SnapshotReuse";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_snapshot_reuse(value, &At::Root)
    }
}

impl Validated for models::StartupSnapshotOf {
    const NAME: &'static str = "StartupSnapshotOf";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_startup_snapshot_of(value, &At::Root)
    }
}

impl Validated for models::StoreArchiveAbandon {
    const NAME: &'static str = "StoreArchiveAbandon";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_archive_abandon(value, &At::Root)
    }
}

impl Validated for models::StoreArchiveCommit {
    const NAME: &'static str = "StoreArchiveCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_archive_commit(value, &At::Root)
    }
}

impl Validated for models::StoreDistributedTemplates {
    const NAME: &'static str = "StoreDistributedTemplates";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_distributed_templates(value, &At::Root)
    }
}

impl Validated for models::StoreHandoffCommit {
    const NAME: &'static str = "StoreHandoffCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_handoff_commit(value, &At::Root)
    }
}

impl Validated for models::StoreReplicaCommit {
    const NAME: &'static str = "StoreReplicaCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_replica_commit(value, &At::Root)
    }
}

impl Validated for models::StoreReplicaRelease {
    const NAME: &'static str = "StoreReplicaRelease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_replica_release(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateDistribution {
    const NAME: &'static str = "StoreTemplateDistribution";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_distribution(value, &At::Root)
    }
}

impl Validated for models::StoreTemplatePage {
    const NAME: &'static str = "StoreTemplatePage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_page(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateProofs {
    const NAME: &'static str = "StoreTemplateProofs";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_proofs(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateRecord {
    const NAME: &'static str = "StoreTemplateRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_record(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateRegistration {
    const NAME: &'static str = "StoreTemplateRegistration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_registration(value, &At::Root)
    }
}

impl Validated for models::StoreTemplateStartupRecord {
    const NAME: &'static str = "StoreTemplateStartupRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_startup_record(value, &At::Root)
    }
}

impl Validated for models::StoreToolkit {
    const NAME: &'static str = "StoreToolkit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit(value, &At::Root)
    }
}

impl Validated for models::StoreToolkitBody {
    const NAME: &'static str = "StoreToolkitBody";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit_body(value, &At::Root)
    }
}

impl Validated for models::StoreToolkitCatalog {
    const NAME: &'static str = "StoreToolkitCatalog";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit_catalog(value, &At::Root)
    }
}

impl Validated for models::StoreToolkitState {
    const NAME: &'static str = "StoreToolkitState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_toolkit_state(value, &At::Root)
    }
}

impl Validated for models::StoreWarmFailureRecord {
    const NAME: &'static str = "StoreWarmFailureRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_warm_failure_record(value, &At::Root)
    }
}

impl Validated for models::StoreWarmProfile {
    const NAME: &'static str = "StoreWarmProfile";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_warm_profile(value, &At::Root)
    }
}

impl Validated for models::StoreWarmProfileSet {
    const NAME: &'static str = "StoreWarmProfileSet";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_warm_profile_set(value, &At::Root)
    }
}

impl Validated for models::TcpReadiness {
    const NAME: &'static str = "TcpReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tcp_readiness(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogChanges {
    const NAME: &'static str = "TemplateCatalogChanges";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_changes(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogEntry {
    const NAME: &'static str = "TemplateCatalogEntry";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_entry(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogPage {
    const NAME: &'static str = "TemplateCatalogPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_page(value, &At::Root)
    }
}

impl Validated for models::TemplateCatalogVersion {
    const NAME: &'static str = "TemplateCatalogVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_catalog_version(value, &At::Root)
    }
}

impl Validated for models::TemplateDiskSectors {
    const NAME: &'static str = "TemplateDiskSectors";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_disk_sectors(value, &At::Root)
    }
}

impl Validated for models::TemplateExpiryHookAbort {
    const NAME: &'static str = "TemplateExpiryHookAbort";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_expiry_hook_abort(value, &At::Root)
    }
}

impl Validated for models::TemplateFilesystem {
    const NAME: &'static str = "TemplateFilesystem";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_filesystem(value, &At::Root)
    }
}

impl Validated for models::TemplateFirmware {
    const NAME: &'static str = "TemplateFirmware";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_firmware(value, &At::Root)
    }
}

impl Validated for models::TemplateFirmwareBoot {
    const NAME: &'static str = "TemplateFirmwareBoot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_firmware_boot(value, &At::Root)
    }
}

impl Validated for models::TemplateHook {
    const NAME: &'static str = "TemplateHook";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook(value, &At::Root)
    }
}

impl Validated for models::TemplateHookAction {
    const NAME: &'static str = "TemplateHookAction";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook_action(value, &At::Root)
    }
}

impl Validated for models::TemplateHookFailure {
    const NAME: &'static str = "TemplateHookFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook_failure(value, &At::Root)
    }
}

impl Validated for models::TemplateHookMode {
    const NAME: &'static str = "TemplateHookMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hook_mode(value, &At::Root)
    }
}

impl Validated for models::TemplateHooks {
    const NAME: &'static str = "TemplateHooks";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_hooks(value, &At::Root)
    }
}

impl Validated for models::TemplateKernelBoot {
    const NAME: &'static str = "TemplateKernelBoot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_kernel_boot(value, &At::Root)
    }
}

impl Validated for models::TemplateLiveness {
    const NAME: &'static str = "TemplateLiveness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_liveness(value, &At::Root)
    }
}

impl Validated for models::TemplateLivenessProbe {
    const NAME: &'static str = "TemplateLivenessProbe";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_liveness_probe(value, &At::Root)
    }
}

impl Validated for models::TemplateMountSlot {
    const NAME: &'static str = "TemplateMountSlot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_mount_slot(value, &At::Root)
    }
}

impl Validated for models::TemplatePlatform {
    const NAME: &'static str = "TemplatePlatform";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_platform(value, &At::Root)
    }
}

impl Validated for models::TemplatePublishPlan {
    const NAME: &'static str = "TemplatePublishPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_publish_plan(value, &At::Root)
    }
}

impl Validated for models::TemplateReadiness {
    const NAME: &'static str = "TemplateReadiness";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_readiness(value, &At::Root)
    }
}

impl Validated for models::TemplateRestart {
    const NAME: &'static str = "TemplateRestart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_restart(value, &At::Root)
    }
}

impl Validated for models::TemplateRuntime {
    const NAME: &'static str = "TemplateRuntime";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_runtime(value, &At::Root)
    }
}

impl Validated for models::TemplateSentryOptions {
    const NAME: &'static str = "TemplateSentryOptions";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_sentry_options(value, &At::Root)
    }
}

impl Validated for models::TemplateStart {
    const NAME: &'static str = "TemplateStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_start(value, &At::Root)
    }
}

impl Validated for models::TemplateStartup {
    const NAME: &'static str = "TemplateStartup";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_startup(value, &At::Root)
    }
}

impl Validated for models::TemplateStartupProducer {
    const NAME: &'static str = "TemplateStartupProducer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_startup_producer(value, &At::Root)
    }
}

impl Validated for models::TemplateTargetAck {
    const NAME: &'static str = "TemplateTargetAck";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_target_ack(value, &At::Root)
    }
}

impl Validated for models::TemplateTargetPush {
    const NAME: &'static str = "TemplateTargetPush";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_target_push(value, &At::Root)
    }
}

impl Validated for models::TemplateTargetRefusal {
    const NAME: &'static str = "TemplateTargetRefusal";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_target_refusal(value, &At::Root)
    }
}

impl Validated for models::TemplateTools {
    const NAME: &'static str = "TemplateTools";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_tools(value, &At::Root)
    }
}

impl Validated for models::TemplateVmShape {
    const NAME: &'static str = "TemplateVmShape";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_vm_shape(value, &At::Root)
    }
}

impl Validated for models::TenantArchivedCount {
    const NAME: &'static str = "TenantArchivedCount";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_archived_count(value, &At::Root)
    }
}

impl Validated for models::TenantPolicy {
    const NAME: &'static str = "TenantPolicy";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_policy(value, &At::Root)
    }
}

impl Validated for models::TenantPolicySnapshot {
    const NAME: &'static str = "TenantPolicySnapshot";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_policy_snapshot(value, &At::Root)
    }
}

impl Validated for models::TenantRecord {
    const NAME: &'static str = "TenantRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_record(value, &At::Root)
    }
}

impl Validated for models::TenantRegistration {
    const NAME: &'static str = "TenantRegistration";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_registration(value, &At::Root)
    }
}

impl Validated for models::TenantVirt {
    const NAME: &'static str = "TenantVirt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tenant_virt(value, &At::Root)
    }
}

impl Validated for models::TokenRate {
    const NAME: &'static str = "TokenRate";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_token_rate(value, &At::Root)
    }
}

impl Validated for models::ToolkitBuildPlan {
    const NAME: &'static str = "ToolkitBuildPlan";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_build_plan(value, &At::Root)
    }
}

impl Validated for models::ToolkitFailRequest {
    const NAME: &'static str = "ToolkitFailRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_fail_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitHosts {
    const NAME: &'static str = "ToolkitHosts";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_hosts(value, &At::Root)
    }
}

impl Validated for models::ToolkitPushRequest {
    const NAME: &'static str = "ToolkitPushRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_push_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitReadyRequest {
    const NAME: &'static str = "ToolkitReadyRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_ready_request(value, &At::Root)
    }
}

impl Validated for models::ToolkitStage {
    const NAME: &'static str = "ToolkitStage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_toolkit_stage(value, &At::Root)
    }
}

impl Validated for models::ToolsImage {
    const NAME: &'static str = "ToolsImage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_image(value, &At::Root)
    }
}

impl Validated for models::ToolsKernel {
    const NAME: &'static str = "ToolsKernel";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_kernel(value, &At::Root)
    }
}

impl Validated for models::ToolsRelease {
    const NAME: &'static str = "ToolsRelease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_release(value, &At::Root)
    }
}

impl Validated for models::ToolsReleaseStage {
    const NAME: &'static str = "ToolsReleaseStage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_release_stage(value, &At::Root)
    }
}

impl Validated for models::ToolsReleaseState {
    const NAME: &'static str = "ToolsReleaseState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_release_state(value, &At::Root)
    }
}

impl Validated for models::ToolsReleases {
    const NAME: &'static str = "ToolsReleases";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_tools_releases(value, &At::Root)
    }
}

impl Validated for models::UpdateEnvironmentRequest {
    const NAME: &'static str = "UpdateEnvironmentRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_update_environment_request(value, &At::Root)
    }
}

impl Validated for models::VcpusResize {
    const NAME: &'static str = "VcpusResize";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_vcpus_resize(value, &At::Root)
    }
}

impl Validated for models::Virt {
    const NAME: &'static str = "Virt";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_virt(value, &At::Root)
    }
}

impl Validated for models::WarmCreateRequest {
    const NAME: &'static str = "WarmCreateRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_create_request(value, &At::Root)
    }
}

impl Validated for models::WarmCreated {
    const NAME: &'static str = "WarmCreated";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_created(value, &At::Root)
    }
}

impl Validated for models::WarmFailure {
    const NAME: &'static str = "WarmFailure";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_failure(value, &At::Root)
    }
}

impl Validated for models::WarmResolution {
    const NAME: &'static str = "WarmResolution";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_resolution(value, &At::Root)
    }
}

impl Validated for models::WarmResolutionState {
    const NAME: &'static str = "WarmResolutionState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_resolution_state(value, &At::Root)
    }
}

impl Validated for models::WarmResolveRequest {
    const NAME: &'static str = "WarmResolveRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_resolve_request(value, &At::Root)
    }
}

impl Validated for models::WarmRestoreStart {
    const NAME: &'static str = "WarmRestoreStart";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_restore_start(value, &At::Root)
    }
}

impl Validated for models::WarmSource {
    const NAME: &'static str = "WarmSource";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_source(value, &At::Root)
    }
}

impl Validated for models::WarmStockKillOutcome {
    const NAME: &'static str = "WarmStockKillOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_kill_outcome(value, &At::Root)
    }
}

impl Validated for models::WarmStockKillRequest {
    const NAME: &'static str = "WarmStockKillRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_kill_request(value, &At::Root)
    }
}

impl Validated for models::WarmStockKillResult {
    const NAME: &'static str = "WarmStockKillResult";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_kill_result(value, &At::Root)
    }
}

impl Validated for models::WarmStockKilled {
    const NAME: &'static str = "WarmStockKilled";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_killed(value, &At::Root)
    }
}

impl Validated for models::WarmStockList {
    const NAME: &'static str = "WarmStockList";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_list(value, &At::Root)
    }
}

impl Validated for models::WarmStockListRequest {
    const NAME: &'static str = "WarmStockListRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_list_request(value, &At::Root)
    }
}

impl Validated for models::WarmStockListed {
    const NAME: &'static str = "WarmStockListed";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_stock_listed(value, &At::Root)
    }
}

impl Validated for models::WarmTemplateKind {
    const NAME: &'static str = "WarmTemplateKind";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_template_kind(value, &At::Root)
    }
}

impl Validated for models::WarmTemplateView {
    const NAME: &'static str = "WarmTemplateView";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_warm_template_view(value, &At::Root)
    }
}

type R = Result<(), Violation>;

#[derive(Clone, Copy)]
enum At<'a> {
    Root,
    Key(&'a At<'a>, &'a str),
    Index(&'a At<'a>, usize),
}

impl At<'_> {
    fn render(&self, out: &mut String) {
        match self {
            At::Root => out.push('$'),
            At::Key(parent, key) => {
                parent.render(out);
                out.push('.');
                out.push_str(key);
            }
            At::Index(parent, i) => {
                parent.render(out);
                out.push_str(&format!("[{i}]"));
            }
        }
    }

    #[cold]
    fn fail(&self, rule: &'static str) -> R {
        let mut at = String::new();
        self.render(&mut at);
        Err(Violation { at, rule })
    }
}

static RE_0: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$").ok());
static RE_1: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").ok());
static RE_2: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{32}$").ok());
static RE_3: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^sha256:[0-9a-f]{64}$").ok());
static RE_4: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").ok());
static RE_5: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$").ok()
});
static RE_6: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f-]+$").ok());
static RE_7: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/").ok());
static RE_8: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_-]{0,63}$").ok());
static RE_9: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").ok());
static RE_10: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,64}$").ok());
static RE_11: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").ok());
static RE_12: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$").ok());
static RE_13: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9.-]*$").ok());
static RE_14: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$").ok());
static RE_15: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,18}$").ok());
static RE_16: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{8}$").ok());
static RE_17: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$").ok()
});
static RE_18: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$").ok()
});
static RE_19: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,19}$").ok());
static RE_20: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
static RE_21: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}$").ok());
static RE_22: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").ok());
static RE_23: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_24: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,19})$").ok());
static RE_25: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$").ok());
static RE_26: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9A-Za-z._+-]+$").ok());
static RE_27: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_28: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,62}$").ok());

#[inline]
fn refuse(bad: bool, at: &At<'_>, rule: &'static str) -> R {
    if bad { at.fail(rule) } else { Ok(()) }
}

fn is_integer(v: &Value) -> bool {
    v.is_i64() || v.is_u64()
}

fn missing(v: &Value, field: &str) -> bool {
    v.as_object().is_some_and(|o| !o.contains_key(field))
}

fn fields_above(v: &Value, n: usize) -> bool {
    v.as_object().is_some_and(|o| o.len() > n)
}

fn items_above(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() > n)
}

fn items_below(v: &Value, n: usize) -> bool {
    v.as_array().is_some_and(|a| a.len() < n)
}

fn unique(v: &Value) -> bool {
    let Some(items) = v.as_array() else {
        return true;
    };
    if items.iter().all(Value::is_string) {
        let mut seen = std::collections::HashSet::with_capacity(items.len());
        return items.iter().all(|i| seen.insert(i.as_str()));
    }
    items
        .iter()
        .enumerate()
        .all(|(n, a)| items[..n].iter().all(|b| a != b))
}

fn chars_above(v: &Value, n: usize) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() > n && s.chars().count() > n)
}

fn chars_below(v: &Value, n: usize) -> bool {
    v.as_str()
        .is_some_and(|s| s.len() < n || s.chars().count() < n)
}

fn fits(re: &LazyLock<Option<Regex>>, v: &Value) -> bool {
    match v.as_str() {
        Some(s) => re.as_ref().is_some_and(|r| r.is_match(s)),
        None => true,
    }
}

fn compare(v: &Value, bound: i128) -> Option<std::cmp::Ordering> {
    let n = v.as_number()?;
    if let Some(i) = n.as_i64() {
        return Some(i128::from(i).cmp(&bound));
    }
    if let Some(u) = n.as_u64() {
        return Some(i128::from(u).cmp(&bound));
    }
    n.as_f64().and_then(|f| f.partial_cmp(&(bound as f64)))
}

fn below(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Less)
}

fn above(v: &Value, bound: i128) -> bool {
    compare(v, bound) == Some(std::cmp::Ordering::Greater)
}

fn check_absent_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1, x2) in v.as_object().into_iter().flatten() {
        let at3 = &At::Key(at, k1);
        match k1.as_str() {
            "kind" => {
                refuse(!(x2.is_string()), at3, "not string")?;
                refuse(
                    !(matches!(x2.as_str(), Some("absent"))),
                    at3,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at3.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_active_anchor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "pending"), at, "missing field pending")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k4, x5) in v.as_object().into_iter().flatten() {
        let at6 = &At::Key(at, k4);
        match k4.as_str() {
            "state" => {
                refuse(!(x5.is_string()), at6, "not string")?;
                refuse(
                    !(matches!(x5.as_str(), Some("active"))),
                    at6,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x5, at6)?;
            }
            "tenant_id" => {
                check_tenant_id(x5, at6)?;
            }
            "tenancy" => {
                check_tenancy(x5, at6)?;
            }
            "owner" => {
                check_node_instance_key(x5, at6)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x5, at6)?;
            }
            "pending" => {
                let matched =
                    usize::from(check_pending_restore(x5, at6).is_ok()) + usize::from(x5.is_null());
                refuse(
                    matched != 1,
                    at6,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "replica" => {
                check_anchor_replica(x5, at6)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x5)), at6, "not integer")?;
            }
            _ => {
                return at6.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_active_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    for (k7, x8) in v.as_object().into_iter().flatten() {
        let at9 = &At::Key(at, k7);
        match k7.as_str() {
            "kind" => {
                refuse(!(x8.is_string()), at9, "not string")?;
                refuse(
                    !(matches!(x8.as_str(), Some("active"))),
                    at9,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x8, at9)?;
            }
            "tenancy" => {
                check_tenancy(x8, at9)?;
            }
            _ => {
                return at9.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_agent_wire(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_0, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
    )?;
    Ok(())
}

fn check_anchor_command(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_resume_anchor_command(v, at).is_ok())
        + usize::from(check_revert_anchor_command(v, at).is_ok())
        + usize::from(check_confirm_anchor_command(v, at).is_ok())
        + usize::from(check_delete_anchor_command(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_absent_anchor_expectation(v, at).is_ok())
        + usize::from(check_archived_anchor_expectation(v, at).is_ok())
        + usize::from(check_active_anchor_expectation(v, at).is_ok())
        + usize::from(check_pending_anchor_expectation(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_anchor_prune_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pruned"), at, "missing field pruned")?;
    refuse(missing(v, "more"), at, "missing field more")?;
    for (k10, x11) in v.as_object().into_iter().flatten() {
        let at12 = &At::Key(at, k10);
        match k10.as_str() {
            "pruned" => {
                refuse(!(is_integer(x11)), at12, "not integer")?;
                refuse(below(x11, 0), at12, "below 0")?;
            }
            "more" => {
                refuse(!(x11.is_boolean()), at12, "not boolean")?;
            }
            _ => {
                return at12.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_prune_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "retention_secs"),
        at,
        "missing field retention_secs",
    )?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    for (k13, x14) in v.as_object().into_iter().flatten() {
        let at15 = &At::Key(at, k13);
        match k13.as_str() {
            "retention_secs" => {
                refuse(!(is_integer(x14)), at15, "not integer")?;
                refuse(below(x14, 86400), at15, "below 86400")?;
            }
            "limit" => {
                refuse(!(is_integer(x14)), at15, "not integer")?;
                refuse(below(x14, 1), at15, "below 1")?;
                refuse(above(x14, 1024), at15, "above 1024")?;
            }
            _ => {
                return at15.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_replica(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "round"), at, "missing field round")?;
    refuse(missing(v, "committed_at"), at, "missing field committed_at")?;
    for (k16, x17) in v.as_object().into_iter().flatten() {
        let at18 = &At::Key(at, k16);
        match k16.as_str() {
            "artifact_id" => {
                check_artifact_id(x17, at18)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x17, at18)?;
            }
            "resume_mode" => {
                check_resume_mode(x17, at18)?;
            }
            "round" => {
                refuse(!(is_integer(x17)), at18, "not integer")?;
                refuse(below(x17, 1), at18, "below 1")?;
            }
            "committed_at" => {
                refuse(!(is_integer(x17)), at18, "not integer")?;
            }
            _ => {
                return at18.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_state_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_ids"), at, "missing field sandbox_ids")?;
    for (k19, x20) in v.as_object().into_iter().flatten() {
        let at21 = &At::Key(at, k19);
        match k19.as_str() {
            "sandbox_ids" => {
                refuse(!(x20.is_array()), at21, "not array")?;
                refuse(items_above(x20, 1024), at21, "more than 1024 items")?;
                for (i, x22) in x20.as_array().into_iter().flatten().enumerate() {
                    let at23 = &At::Index(at21, i);
                    check_sandbox_id(x22, at23)?;
                }
            }
            _ => {
                return at21.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    refuse(missing(v, "ended"), at, "missing field ended")?;
    for (k24, x25) in v.as_object().into_iter().flatten() {
        let at26 = &At::Key(at, k24);
        match k24.as_str() {
            "archived" => {
                refuse(!(x25.is_array()), at26, "not array")?;
                for (i, x27) in x25.as_array().into_iter().flatten().enumerate() {
                    let at28 = &At::Index(at26, i);
                    check_sandbox_id(x27, at28)?;
                }
            }
            "ended" => {
                refuse(!(x25.is_array()), at26, "not array")?;
                for (i, x29) in x25.as_array().into_iter().flatten().enumerate() {
                    let at30 = &At::Index(at26, i);
                    check_sandbox_id(x29, at30)?;
                }
            }
            _ => {
                return at26.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_anchor_write(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "anchor"), at, "missing field anchor")?;
    refuse(missing(v, "replaced"), at, "missing field replaced")?;
    for (k31, x32) in v.as_object().into_iter().flatten() {
        let at33 = &At::Key(at, k31);
        match k31.as_str() {
            "anchor" => {
                check_sandbox_anchor(x32, at33)?;
            }
            "replaced" => {
                let matched = usize::from(check_sandbox_anchor(x32, at33).is_ok())
                    + usize::from(x32.is_null());
                refuse(
                    matched != 1,
                    at33,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at33.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("absent" | "running" | "stopping" | "starting" | "ready" | "failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_application_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("restored" | "started" | "none"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_application_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(
        missing(v, "environment_epoch"),
        at,
        "missing field environment_epoch",
    )?;
    refuse(
        missing(v, "environment_revision"),
        at,
        "missing field environment_revision",
    )?;
    for (k34, x35) in v.as_object().into_iter().flatten() {
        let at36 = &At::Key(at, k34);
        match k34.as_str() {
            "generation" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 0), at36, "below 0")?;
            }
            "phase" => {
                check_application_phase(x35, at36)?;
            }
            "environment_epoch" => {
                refuse(!(x35.is_string()), at36, "not string")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 0), at36, "below 0")?;
            }
            "execution_id" => {
                refuse(!(is_integer(x35)), at36, "not integer")?;
                refuse(below(x35, 0), at36, "below 0")?;
            }
            "failure" => {
                refuse(!(x35.is_string()), at36, "not string")?;
            }
            "operation_id" => {
                refuse(!(x35.is_string()), at36, "not string")?;
            }
            _ => {
                return at36.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_application_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k37, x38) in v.as_object().into_iter().flatten() {
        let at39 = &At::Key(at, k37);
        match k37.as_str() {
            "argv" => {
                refuse(!(x38.is_array()), at39, "not array")?;
                refuse(items_below(x38, 1), at39, "fewer than 1 items")?;
                refuse(items_above(x38, 256), at39, "more than 256 items")?;
                for (i, x40) in x38.as_array().into_iter().flatten().enumerate() {
                    let at41 = &At::Index(at39, i);
                    refuse(!(x40.is_string()), at41, "not string")?;
                    refuse(chars_below(x40, 1), at41, "shorter than 1 characters")?;
                    refuse(chars_above(x40, 4096), at41, "longer than 4096 characters")?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x38)), at39, "not integer")?;
                refuse(below(x38, 100), at39, "below 100")?;
                refuse(above(x38, 60000), at39, "above 60000")?;
            }
            _ => {
                return at39.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_abandon_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k42, x43) in v.as_object().into_iter().flatten() {
        let at44 = &At::Key(at, k42);
        match k42.as_str() {
            "outcome" => {
                check_archive_abandon_outcome(x43, at44)?;
            }
            _ => {
                return at44.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_abandon_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("committed" | "abandoned"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archive_abandon_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(
        missing(v, "archive_attempt_id"),
        at,
        "missing field archive_attempt_id",
    )?;
    refuse(
        missing(v, "commit_not_after"),
        at,
        "missing field commit_not_after",
    )?;
    for (k45, x46) in v.as_object().into_iter().flatten() {
        let at47 = &At::Key(at, k45);
        match k45.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x46, at47)?;
            }
            "artifact_id" => {
                check_artifact_id(x46, at47)?;
            }
            "tenancy" => {
                check_tenancy(x46, at47)?;
            }
            "archive_attempt_id" => {
                check_operation_id(x46, at47)?;
            }
            "commit_not_after" => {
                refuse(!(is_integer(x46)), at47, "not integer")?;
            }
            _ => {
                return at47.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_artifact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "pause_operation_id"),
        at,
        "missing field pause_operation_id",
    )?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(missing(v, "memory_base"), at, "missing field memory_base")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(
        missing(v, "durable_locations"),
        at,
        "missing field durable_locations",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "object_count"), at, "missing field object_count")?;
    for (k48, x49) in v.as_object().into_iter().flatten() {
        let at50 = &At::Key(at, k48);
        match k48.as_str() {
            "artifact_id" => {
                check_artifact_id(x49, at50)?;
            }
            "pause_operation_id" => {
                check_operation_id(x49, at50)?;
            }
            "manifest" => {
                check_artifact_manifest(x49, at50)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x49, at50)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x49.is_string()), at50, "not string")?;
                refuse(chars_below(x49, 1), at50, "shorter than 1 characters")?;
            }
            "cpu_template" => {
                refuse(!(x49.is_string()), at50, "not string")?;
                refuse(chars_below(x49, 1), at50, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x49, at50)?;
            }
            "agent_wire" => {
                check_agent_wire(x49, at50)?;
            }
            "memory_base" => {
                let matched =
                    usize::from(check_artifact_id(x49, at50).is_ok()) + usize::from(x49.is_null());
                refuse(
                    matched != 1,
                    at50,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x49, at50)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 1), at50, "below 1")?;
            }
            "durable_locations" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                refuse(items_below(x49, 0), at50, "fewer than 0 items")?;
                refuse(items_above(x49, 1024), at50, "more than 1024 items")?;
                refuse(!unique(x49), at50, "items repeat")?;
                for (i, x51) in x49.as_array().into_iter().flatten().enumerate() {
                    let at52 = &At::Index(at50, i);
                    refuse(!(x51.is_string()), at52, "not string")?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x49, at50).is_ok())
                    + usize::from(x49.is_null());
                refuse(
                    matched != 1,
                    at50,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x49, at50).is_ok())
                    + usize::from(x49.is_null());
                refuse(
                    matched != 1,
                    at50,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                refuse(items_above(x49, 4096), at50, "more than 4096 items")?;
                for (i, x53) in x49.as_array().into_iter().flatten().enumerate() {
                    let at54 = &At::Index(at50, i);
                    check_object_copy_ref(x53, at54)?;
                }
            }
            "object_digests" => {
                refuse(!(x49.is_array()), at50, "not array")?;
                refuse(items_above(x49, 4096), at50, "more than 4096 items")?;
                refuse(!unique(x49), at50, "items repeat")?;
                for (i, x55) in x49.as_array().into_iter().flatten().enumerate() {
                    let at56 = &At::Index(at50, i);
                    check_origin_object_name(x55, at56)?;
                }
            }
            "object_count" => {
                refuse(!(is_integer(x49)), at50, "not integer")?;
                refuse(below(x49, 0), at50, "below 0")?;
            }
            _ => {
                return at50.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k57, x58) in v.as_object().into_iter().flatten() {
        let at59 = &At::Key(at, k57);
        match k57.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x58, at59)?;
            }
            "stale" => {
                refuse(!(x58.is_array()), at59, "not array")?;
                refuse(items_above(x58, 4096), at59, "more than 4096 items")?;
                for (i, x60) in x58.as_array().into_iter().flatten().enumerate() {
                    let at61 = &At::Index(at59, i);
                    check_origin_object_name(x60, at61)?;
                }
            }
            _ => {
                return at59.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_commit_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "committed"
                    | "superseded"
                    | "deleted"
                    | "abandoned"
                    | "expired"
                    | "refused"
                    | "stale_copies"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archive_commit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(
        missing(v, "archive_attempt_id"),
        at,
        "missing field archive_attempt_id",
    )?;
    refuse(
        missing(v, "commit_not_after"),
        at,
        "missing field commit_not_after",
    )?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k62, x63) in v.as_object().into_iter().flatten() {
        let at64 = &At::Key(at, k62);
        match k62.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x63, at64)?;
            }
            "operation_id" => {
                let matched =
                    usize::from(check_operation_id(x63, at64).is_ok()) + usize::from(x63.is_null());
                refuse(
                    matched != 1,
                    at64,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenancy" => {
                check_tenancy(x63, at64)?;
            }
            "archive_attempt_id" => {
                check_operation_id(x63, at64)?;
            }
            "commit_not_after" => {
                refuse(!(is_integer(x63)), at64, "not integer")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x63, at64)?;
            }
            "artifact" => {
                check_archive_artifact(x63, at64)?;
            }
            "resume_mode" => {
                check_resume_mode(x63, at64)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x63, at64)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x63)), at64, "not integer")?;
            }
            _ => {
                return at64.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "failure"), at, "missing field failure")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k65, x66) in v.as_object().into_iter().flatten() {
        let at67 = &At::Key(at, k65);
        match k65.as_str() {
            "operation_id" => {
                check_operation_id(x66, at67)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x66, at67)?;
            }
            "failure" => {
                check_archive_failure(x66, at67)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x66, at67).is_ok())
                    + usize::from(x66.is_null());
                refuse(
                    matched != 1,
                    at67,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x66.is_string()), at67, "not string")?;
                refuse(chars_above(x66, 4096), at67, "longer than 4096 characters")?;
            }
            _ => {
                return at67.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archive_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "publication_failed"
                    | "resumed"
                    | "sandbox_ended"
                    | "expired"
                    | "not_converging"
                    | "target_failed"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archive_target(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("object_storage" | "none"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_archived_anchor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "reverted_owner"),
        at,
        "missing field reverted_owner",
    )?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k68, x69) in v.as_object().into_iter().flatten() {
        let at70 = &At::Key(at, k68);
        match k68.as_str() {
            "state" => {
                refuse(!(x69.is_string()), at70, "not string")?;
                refuse(
                    !(matches!(x69.as_str(), Some("archived"))),
                    at70,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x69, at70)?;
            }
            "tenant_id" => {
                check_tenant_id(x69, at70)?;
            }
            "tenancy" => {
                check_tenancy(x69, at70)?;
            }
            "artifact_id" => {
                check_artifact_id(x69, at70)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x69, at70)?;
            }
            "source" => {
                check_node_instance_key(x69, at70)?;
            }
            "reverted_owner" => {
                let matched = usize::from(check_node_instance_key(x69, at70).is_ok())
                    + usize::from(x69.is_null());
                refuse(
                    matched != 1,
                    at70,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x69, at70)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x69, at70)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x69)), at70, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x69)), at70, "not integer")?;
            }
            _ => {
                return at70.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archived_anchor_counts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenants"), at, "missing field tenants")?;
    for (k71, x72) in v.as_object().into_iter().flatten() {
        let at73 = &At::Key(at, k71);
        match k71.as_str() {
            "tenants" => {
                refuse(!(x72.is_array()), at73, "not array")?;
                for (i, x74) in x72.as_array().into_iter().flatten().enumerate() {
                    let at75 = &At::Index(at73, i);
                    check_tenant_archived_count(x74, at75)?;
                }
            }
            _ => {
                return at73.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_archived_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    for (k76, x77) in v.as_object().into_iter().flatten() {
        let at78 = &At::Key(at, k76);
        match k76.as_str() {
            "kind" => {
                refuse(!(x77.is_string()), at78, "not string")?;
                refuse(
                    !(matches!(x77.as_str(), Some("archived"))),
                    at78,
                    "not a value of the enumeration",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x77, at78)?;
            }
            "tenancy" => {
                check_tenancy(x77, at78)?;
            }
            _ => {
                return at78.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_blob(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size"), at, "missing field size")?;
    refuse(missing(v, "media_type"), at, "missing field media_type")?;
    for (k79, x80) in v.as_object().into_iter().flatten() {
        let at81 = &At::Key(at, k79);
        match k79.as_str() {
            "name" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(chars_below(x80, 1), at81, "shorter than 1 characters")?;
                refuse(chars_above(x80, 240), at81, "longer than 240 characters")?;
            }
            "digest" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(!fits(&RE_1, x80), at81, "does not match ^[0-9a-f]{64}$")?;
            }
            "size" => {
                refuse(!(is_integer(x80)), at81, "not integer")?;
                refuse(below(x80, 0), at81, "below 0")?;
            }
            "media_type" => {
                refuse(!(x80.is_string()), at81, "not string")?;
                refuse(chars_below(x80, 1), at81, "shorter than 1 characters")?;
                refuse(chars_above(x80, 256), at81, "longer than 256 characters")?;
            }
            _ => {
                return at81.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_2, v),
        at,
        "does not match ^art1-(pub-)?[a-z0-9]{8}-[0-9a-f]{32}$",
    )?;
    Ok(())
}

fn check_artifact_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("rootfs" | "snapshot" | "toolkit"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_manifest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "parent"), at, "missing field parent")?;
    refuse(missing(v, "blobs"), at, "missing field blobs")?;
    for (k82, x83) in v.as_object().into_iter().flatten() {
        let at84 = &At::Key(at, k82);
        match k82.as_str() {
            "version" => {
                refuse(!(is_integer(x83)), at84, "not integer")?;
                refuse(below(x83, 1), at84, "below 1")?;
                refuse(above(x83, 65535), at84, "above 65535")?;
            }
            "artifact_id" => {
                check_artifact_id(x83, at84)?;
            }
            "kind" => {
                check_artifact_kind(x83, at84)?;
            }
            "tenant_id" => {
                check_tenant_id(x83, at84)?;
            }
            "parent" => {
                refuse(
                    !(x83.is_string() || x83.is_null()),
                    at84,
                    "not string or null",
                )?;
                refuse(!fits(&RE_1, x83), at84, "does not match ^[0-9a-f]{64}$")?;
            }
            "blobs" => {
                refuse(!(x83.is_array()), at84, "not array")?;
                refuse(items_below(x83, 1), at84, "fewer than 1 items")?;
                refuse(items_above(x83, 16384), at84, "more than 16384 items")?;
                for (i, x85) in x83.as_array().into_iter().flatten().enumerate() {
                    let at86 = &At::Index(at84, i);
                    check_artifact_blob(x85, at86)?;
                }
            }
            _ => {
                return at84.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_progress(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k87, x88) in v.as_object().into_iter().flatten() {
        let at89 = &At::Key(at, k87);
        match k87.as_str() {
            "state" => {
                check_artifact_progress_state(x88, at89)?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x88, at89).is_ok())
                    + usize::from(x88.is_null());
                refuse(
                    matched != 1,
                    at89,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x88) || x88.is_null()),
                    at89,
                    "not integer or null",
                )?;
                refuse(below(x88, 1), at89, "below 1")?;
            }
            "error" => {
                refuse(
                    !(x88.is_string() || x88.is_null()),
                    at89,
                    "not string or null",
                )?;
            }
            _ => {
                return at89.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_progress_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("building" | "sealed" | "publishing" | "ready" | "publication_failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_provider_identity(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "node_instance_key"),
        at,
        "missing field node_instance_key",
    )?;
    refuse(missing(v, "endpoint_id"), at, "missing field endpoint_id")?;
    for (k90, x91) in v.as_object().into_iter().flatten() {
        let at92 = &At::Key(at, k90);
        match k90.as_str() {
            "node_instance_key" => {
                refuse(!(x91.is_string()), at92, "not string")?;
                refuse(chars_below(x91, 1), at92, "shorter than 1 characters")?;
                refuse(chars_above(x91, 256), at92, "longer than 256 characters")?;
            }
            "endpoint_id" => {
                refuse(!(x91.is_string()), at92, "not string")?;
                refuse(chars_below(x91, 1), at92, "shorter than 1 characters")?;
                refuse(chars_above(x91, 256), at92, "longer than 256 characters")?;
            }
            _ => {
                return at92.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_query_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    for (k93, x94) in v.as_object().into_iter().flatten() {
        let at95 = &At::Key(at, k93);
        match k93.as_str() {
            "tenant_id" => {
                check_tenant_id(x94, at95)?;
            }
            "kind" => {
                let matched = usize::from(check_artifact_kind(x94, at95).is_ok())
                    + usize::from(x94.is_null());
                refuse(
                    matched != 1,
                    at95,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after" => {
                refuse(!(x94.is_string()), at95, "not string")?;
                refuse(chars_above(x94, 128), at95, "longer than 128 characters")?;
            }
            "limit" => {
                refuse(!(is_integer(x94)), at95, "not integer")?;
                refuse(below(x94, 1), at95, "below 1")?;
                refuse(above(x94, 1024), at95, "above 1024")?;
            }
            _ => {
                return at95.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_ready_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    for (k96, x97) in v.as_object().into_iter().flatten() {
        let at98 = &At::Key(at, k96);
        match k96.as_str() {
            "outcome" => {
                check_artifact_ready_outcome(x97, at98)?;
            }
            "record" => {
                let matched = usize::from(check_internal_artifact_record(x97, at98).is_ok())
                    + usize::from(x97.is_null());
                refuse(
                    matched != 1,
                    at98,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stale" => {
                refuse(!(x97.is_array()), at98, "not array")?;
                refuse(items_above(x97, 4096), at98, "more than 4096 items")?;
                for (i, x99) in x97.as_array().into_iter().flatten().enumerate() {
                    let at100 = &At::Index(at98, i);
                    check_origin_object_name(x99, at100)?;
                }
            }
            _ => {
                return at98.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_ready_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ready" | "stale_copies"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_ready_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "durable_locations"),
        at,
        "missing field durable_locations",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "object_count"), at, "missing field object_count")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    for (k101, x102) in v.as_object().into_iter().flatten() {
        let at103 = &At::Key(at, k101);
        match k101.as_str() {
            "operation_id" => {
                check_operation_id(x102, at103)?;
            }
            "manifest" => {
                check_artifact_manifest(x102, at103)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x102, at103)?;
            }
            "durable_locations" => {
                refuse(!(x102.is_array()), at103, "not array")?;
                refuse(items_below(x102, 1), at103, "fewer than 1 items")?;
                refuse(!unique(x102), at103, "items repeat")?;
                for (i, x104) in x102.as_array().into_iter().flatten().enumerate() {
                    let at105 = &At::Index(at103, i);
                    refuse(!(x104.is_string()), at105, "not string")?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x102, at103).is_ok())
                    + usize::from(x102.is_null());
                refuse(
                    matched != 1,
                    at103,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x102, at103).is_ok())
                    + usize::from(x102.is_null());
                refuse(
                    matched != 1,
                    at103,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x102.is_array()), at103, "not array")?;
                refuse(items_above(x102, 4096), at103, "more than 4096 items")?;
                for (i, x106) in x102.as_array().into_iter().flatten().enumerate() {
                    let at107 = &At::Index(at103, i);
                    check_object_copy_ref(x106, at107)?;
                }
            }
            "object_digests" => {
                refuse(!(x102.is_array()), at103, "not array")?;
                refuse(items_above(x102, 4096), at103, "more than 4096 items")?;
                refuse(!unique(x102), at103, "items repeat")?;
                for (i, x108) in x102.as_array().into_iter().flatten().enumerate() {
                    let at109 = &At::Index(at103, i);
                    check_origin_object_name(x108, at109)?;
                }
            }
            "object_count" => {
                refuse(!(is_integer(x102)), at103, "not integer")?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x102) || x102.is_null()),
                    at103,
                    "not integer or null",
                )?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x102) || x102.is_null()),
                    at103,
                    "not integer or null",
                )?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x102) || x102.is_null()),
                    at103,
                    "not integer or null",
                )?;
                refuse(below(x102, 1), at103, "below 1")?;
            }
            _ => {
                return at103.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_seal_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(missing(v, "memory_base"), at, "missing field memory_base")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k110, x111) in v.as_object().into_iter().flatten() {
        let at112 = &At::Key(at, k110);
        match k110.as_str() {
            "operation_id" => {
                check_operation_id(x111, at112)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x111.is_string()), at112, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x111.is_string()), at112, "not string")?;
                refuse(chars_below(x111, 1), at112, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x111, at112)?;
            }
            "agent_wire" => {
                check_agent_wire(x111, at112)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x111, at112).is_ok())
                    + usize::from(x111.is_null());
                refuse(
                    matched != 1,
                    at112,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x111, at112)?;
            }
            "origin" => {
                check_node_instance_key(x111, at112)?;
            }
            _ => {
                return at112.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_sharing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("none" | "grants" | "publish"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_artifact_stage_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "created_by"), at, "missing field created_by")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "parent_id"), at, "missing field parent_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k113, x114) in v.as_object().into_iter().flatten() {
        let at115 = &At::Key(at, k113);
        match k113.as_str() {
            "artifact_id" => {
                check_artifact_id(x114, at115)?;
            }
            "tenant_id" => {
                check_tenant_id(x114, at115)?;
            }
            "created_by" => {
                refuse(!(x114.is_string()), at115, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x114, at115)?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x114, at115).is_ok())
                    + usize::from(x114.is_null());
                refuse(
                    matched != 1,
                    at115,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "operation_id" => {
                check_operation_id(x114, at115)?;
            }
            "toolkit" => {
                check_toolkit_stage(x114, at115)?;
            }
            _ => {
                return at115.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_artifact_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("staging" | "sealed" | "ready" | "deleting" | "purging" | "purged")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_authorized_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k116, x117) in v.as_object().into_iter().flatten() {
        let at118 = &At::Key(at, k116);
        match k116.as_str() {
            "kind" => {
                check_authorized_artifact_kind(x117, at118)?;
            }
            "sealed" => {
                let matched = usize::from(check_sealed_artifact_descriptor(x117, at118).is_ok())
                    + usize::from(x117.is_null());
                refuse(
                    matched != 1,
                    at118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "committed" => {
                let matched = usize::from(check_committed_artifact_descriptor(x117, at118).is_ok())
                    + usize::from(x117.is_null());
                refuse(
                    matched != 1,
                    at118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready" => {
                let matched = usize::from(check_ready_artifact_descriptor(x117, at118).is_ok())
                    + usize::from(x117.is_null());
                refuse(
                    matched != 1,
                    at118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "held" => {
                check_held_artifact_descriptor(x117, at118)?;
            }
            _ => {
                return at118.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_authorized_artifact_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("sealed" | "committed" | "ready" | "held"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_blob_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_boot_fingerprint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_boot_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k119, x120) in v.as_object().into_iter().flatten() {
        let at121 = &At::Key(at, k119);
        match k119.as_str() {
            "kind" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(
                    !(matches!(x120.as_str(), Some("boot"))),
                    at121,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x120.is_string()), at121, "not string")?;
                refuse(chars_below(x120, 1), at121, "shorter than 1 characters")?;
                refuse(chars_above(x120, 256), at121, "longer than 256 characters")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x120)), at121, "not integer")?;
                refuse(below(x120, 1), at121, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x120)), at121, "not integer")?;
                refuse(below(x120, 1), at121, "below 1")?;
            }
            "vcpus_resize" => {
                check_vcpus_resize(x120, at121)?;
            }
            "mem_resize" => {
                check_mem_resize(x120, at121)?;
            }
            _ => {
                return at121.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_committed_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k122, x123) in v.as_object().into_iter().flatten() {
        let at124 = &At::Key(at, k122);
        match k122.as_str() {
            "artifact_id" => {
                check_artifact_id(x123, at124)?;
            }
            "kind" => {
                check_artifact_kind(x123, at124)?;
            }
            "tenant_id" => {
                check_tenant_id(x123, at124)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x123.is_string()), at124, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x123.is_string()), at124, "not string")?;
                refuse(chars_below(x123, 1), at124, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x123, at124)?;
            }
            "agent_wire" => {
                check_agent_wire(x123, at124)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x123, at124).is_ok())
                    + usize::from(x123.is_null());
                refuse(
                    matched != 1,
                    at124,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x123, at124)?;
            }
            "origin" => {
                check_node_instance_key(x123, at124)?;
            }
            _ => {
                return at124.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(
        missing(v, "condemnation_id"),
        at,
        "missing field condemnation_id",
    )?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "listed_at"), at, "missing field listed_at")?;
    refuse(
        missing(v, "deleted_before"),
        at,
        "missing field deleted_before",
    )?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    refuse(
        missing(v, "candidate_count"),
        at,
        "missing field candidate_count",
    )?;
    refuse(missing(v, "doomed"), at, "missing field doomed")?;
    refuse(missing(v, "doomed_count"), at, "missing field doomed_count")?;
    refuse(missing(v, "acknowledged"), at, "missing field acknowledged")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "decided_at"), at, "missing field decided_at")?;
    refuse(missing(v, "purged_at"), at, "missing field purged_at")?;
    for (k125, x126) in v.as_object().into_iter().flatten() {
        let at127 = &At::Key(at, k125);
        match k125.as_str() {
            "origin_id" => {
                check_origin_id(x126, at127)?;
            }
            "condemnation_id" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 1), at127, "below 1")?;
            }
            "fence" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 1), at127, "below 1")?;
            }
            "holder" => {
                refuse(!(x126.is_string()), at127, "not string")?;
            }
            "mode" => {
                check_condemnation_mode(x126, at127)?;
            }
            "state" => {
                check_condemnation_state(x126, at127)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
            }
            "deleted_before" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
            }
            "candidates" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                for (i, x128) in x126.as_array().into_iter().flatten().enumerate() {
                    let at129 = &At::Index(at127, i);
                    check_condemned_object(x128, at129)?;
                }
            }
            "candidate_count" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 0), at127, "below 0")?;
            }
            "doomed" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                refuse(!unique(x126), at127, "items repeat")?;
                for (i, x130) in x126.as_array().into_iter().flatten().enumerate() {
                    let at131 = &At::Index(at127, i);
                    check_origin_object_key(x130, at131)?;
                }
            }
            "doomed_count" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
                refuse(below(x126, 0), at127, "below 0")?;
            }
            "acknowledged" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                for (i, x132) in x126.as_array().into_iter().flatten().enumerate() {
                    let at133 = &At::Index(at127, i);
                    check_node_instance_key(x132, at133)?;
                }
            }
            "artifacts" => {
                refuse(!(x126.is_array()), at127, "not array")?;
                refuse(!unique(x126), at127, "items repeat")?;
                for (i, x134) in x126.as_array().into_iter().flatten().enumerate() {
                    let at135 = &At::Index(at127, i);
                    check_artifact_id(x134, at135)?;
                }
            }
            "deleted" => {
                refuse(!(x126.is_boolean()), at127, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x126)), at127, "not integer")?;
            }
            "decided_at" => {
                refuse(
                    !(is_integer(x126) || x126.is_null()),
                    at127,
                    "not integer or null",
                )?;
            }
            "purged_at" => {
                refuse(
                    !(is_integer(x126) || x126.is_null()),
                    at127,
                    "not integer or null",
                )?;
            }
            _ => {
                return at127.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_decision_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "acknowledged"), at, "missing field acknowledged")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k136, x137) in v.as_object().into_iter().flatten() {
        let at138 = &At::Key(at, k136);
        match k136.as_str() {
            "holder" => {
                refuse(!(x137.is_string()), at138, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x137)), at138, "not integer")?;
                refuse(below(x137, 1), at138, "below 1")?;
            }
            "acknowledged" => {
                refuse(!(x137.is_array()), at138, "not array")?;
                for (i, x139) in x137.as_array().into_iter().flatten().enumerate() {
                    let at140 = &At::Index(at138, i);
                    check_node_instance_key(x139, at140)?;
                }
            }
            "claimed" => {
                refuse(!(x137.is_array()), at138, "not array")?;
                refuse(!unique(x137), at138, "items repeat")?;
                for (i, x141) in x137.as_array().into_iter().flatten().enumerate() {
                    let at142 = &At::Index(at138, i);
                    check_origin_object_key(x141, at142)?;
                }
            }
            _ => {
                return at138.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "condemnations"),
        at,
        "missing field condemnations",
    )?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k143, x144) in v.as_object().into_iter().flatten() {
        let at145 = &At::Key(at, k143);
        match k143.as_str() {
            "condemnations" => {
                refuse(!(x144.is_array()), at145, "not array")?;
                for (i, x146) in x144.as_array().into_iter().flatten().enumerate() {
                    let at147 = &At::Index(at145, i);
                    check_condemnation(x146, at147)?;
                }
            }
            "released" => {
                refuse(!(is_integer(x144)), at145, "not integer")?;
                refuse(below(x144, 0), at145, "below 0")?;
            }
            _ => {
                return at145.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("dry_run" | "observe" | "enforce"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_condemnation_purge_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "deleted"), at, "missing field deleted")?;
    for (k148, x149) in v.as_object().into_iter().flatten() {
        let at150 = &At::Key(at, k148);
        match k148.as_str() {
            "holder" => {
                refuse(!(x149.is_string()), at150, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x149)), at150, "not integer")?;
                refuse(below(x149, 1), at150, "below 1")?;
            }
            "deleted" => {
                refuse(!(x149.is_boolean()), at150, "not boolean")?;
            }
            _ => {
                return at150.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_record_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "listed_at"), at, "missing field listed_at")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k151, x152) in v.as_object().into_iter().flatten() {
        let at153 = &At::Key(at, k151);
        match k151.as_str() {
            "holder" => {
                refuse(!(x152.is_string()), at153, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x152)), at153, "not integer")?;
                refuse(below(x152, 1), at153, "below 1")?;
            }
            "mode" => {
                check_condemnation_mode(x152, at153)?;
            }
            "listed_at" => {
                refuse(!(is_integer(x152)), at153, "not integer")?;
            }
            "candidates" => {
                refuse(!(x152.is_array()), at153, "not array")?;
                refuse(items_above(x152, 50000), at153, "more than 50000 items")?;
                for (i, x154) in x152.as_array().into_iter().flatten().enumerate() {
                    let at155 = &At::Index(at153, i);
                    check_condemned_object(x154, at155)?;
                }
            }
            _ => {
                return at153.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_condemnation_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("recorded" | "decided" | "purged"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_condemned_object(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k156, x157) in v.as_object().into_iter().flatten() {
        let at158 = &At::Key(at, k156);
        match k156.as_str() {
            "key" => {
                check_origin_object_key(x157, at158)?;
            }
            "copies" => {
                refuse(!(x157.is_array()), at158, "not array")?;
                refuse(items_below(x157, 1), at158, "fewer than 1 items")?;
                refuse(items_above(x157, 256), at158, "more than 256 items")?;
                refuse(!unique(x157), at158, "items repeat")?;
                for (i, x159) in x157.as_array().into_iter().flatten().enumerate() {
                    let at160 = &At::Index(at158, i);
                    check_copy_id(x159, at160)?;
                }
            }
            _ => {
                return at158.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_confirm_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k161, x162) in v.as_object().into_iter().flatten() {
        let at163 = &At::Key(at, k161);
        match k161.as_str() {
            "command" => {
                refuse(!(x162.is_string()), at163, "not string")?;
                refuse(
                    !(matches!(x162.as_str(), Some("confirm"))),
                    at163,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x162, at163)?;
            }
            "tenancy" => {
                check_tenancy(x162, at163)?;
            }
            "operation_id" => {
                check_operation_id(x162, at163)?;
            }
            _ => {
                return at163.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_coordinator_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source_node"), at, "missing field source_node")?;
    refuse(missing(v, "target_node"), at, "missing field target_node")?;
    refuse(
        missing(v, "fork_source_request"),
        at,
        "missing field fork_source_request",
    )?;
    refuse(missing(v, "accepted_at"), at, "missing field accepted_at")?;
    for (k164, x165) in v.as_object().into_iter().flatten() {
        let at166 = &At::Key(at, k164);
        match k164.as_str() {
            "source_node" => {
                let matched = usize::from(check_node_instance_key(x165, at166).is_ok())
                    + usize::from(x165.is_null());
                refuse(
                    matched != 1,
                    at166,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node" => {
                let matched = usize::from(check_node_instance_key(x165, at166).is_ok())
                    + usize::from(x165.is_null());
                refuse(
                    matched != 1,
                    at166,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_request" => {
                let matched = usize::from(check_node_fork_source_request(x165, at166).is_ok())
                    + usize::from(x165.is_null());
                refuse(
                    matched != 1,
                    at166,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "accepted_at" => {
                refuse(!(is_integer(x165)), at166, "not integer")?;
                refuse(below(x165, 0), at166, "below 0")?;
            }
            "fork_network_authority" => {
                check_node_network_authority(x165, at166)?;
            }
            "fork_virt" => {
                check_tenant_virt(x165, at166)?;
            }
            "template_prepare_request" => {
                check_node_template_prepare_request(x165, at166)?;
            }
            "template_publish" => {
                check_template_publish_plan(x165, at166)?;
            }
            "migration_on_timeout" => {
                check_handoff_on_timeout(x165, at166)?;
            }
            "toolkit_build" => {
                check_toolkit_build_plan(x165, at166)?;
            }
            _ => {
                return at166.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_copy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_data_plane_endpoint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "endpoint"), at, "missing field endpoint")?;
    refuse(missing(v, "protocol"), at, "missing field protocol")?;
    for (k167, x168) in v.as_object().into_iter().flatten() {
        let at169 = &At::Key(at, k167);
        match k167.as_str() {
            "mode" => {
                refuse(!(x168.is_string()), at169, "not string")?;
                refuse(
                    !(matches!(x168.as_str(), Some("redirect" | "proxy"))),
                    at169,
                    "not a value of the enumeration",
                )?;
            }
            "endpoint" => {
                refuse(!(x168.is_string()), at169, "not string")?;
            }
            "protocol" => {
                refuse(!(x168.is_string()), at169, "not string")?;
                refuse(
                    !(matches!(x168.as_str(), Some("sandbox-vsock-http-upgrade-v1"))),
                    at169,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at169.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_node(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_tag"), at, "missing field node_tag")?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    for (k170, x171) in v.as_object().into_iter().flatten() {
        let at172 = &At::Key(at, k170);
        match k170.as_str() {
            "node_tag" => {
                check_node_tag(x171, at172)?;
            }
            "data_plane_address" => {
                refuse(!(x171.is_string()), at172, "not string")?;
            }
            _ => {
                return at172.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_node_table(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k173, x174) in v.as_object().into_iter().flatten() {
        let at175 = &At::Key(at, k173);
        match k173.as_str() {
            "nodes" => {
                refuse(!(x174.is_array()), at175, "not array")?;
                for (i, x176) in x174.as_array().into_iter().flatten().enumerate() {
                    let at177 = &At::Index(at175, i);
                    check_data_plane_node(x176, at177)?;
                }
            }
            _ => {
                return at175.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_data_plane_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    for (k178, x179) in v.as_object().into_iter().flatten() {
        let at180 = &At::Key(at, k178);
        match k178.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x179, at180)?;
            }
            "data_plane_address" => {
                refuse(!(x179.is_string()), at180, "not string")?;
            }
            _ => {
                return at180.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_delete_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "expect"), at, "missing field expect")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k181, x182) in v.as_object().into_iter().flatten() {
        let at183 = &At::Key(at, k181);
        match k181.as_str() {
            "command" => {
                refuse(!(x182.is_string()), at183, "not string")?;
                refuse(
                    !(matches!(x182.as_str(), Some("delete"))),
                    at183,
                    "not a value of the enumeration",
                )?;
            }
            "expect" => {
                check_anchor_expectation(x182, at183)?;
            }
            "reason" => {
                check_deleted_reason(x182, at183)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x182, at183).is_ok())
                    + usize::from(x182.is_null());
                refuse(
                    matched != 1,
                    at183,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x182, at183).is_ok())
                    + usize::from(x182.is_null());
                refuse(
                    matched != 1,
                    at183,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x182, at183).is_ok())
                    + usize::from(x182.is_null());
                refuse(
                    matched != 1,
                    at183,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x182)), at183, "not integer")?;
            }
            "node_fence" => {
                check_node_anchor_fence(x182, at183)?;
            }
            _ => {
                return at183.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_deleted_anchor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k184, x185) in v.as_object().into_iter().flatten() {
        let at186 = &At::Key(at, k184);
        match k184.as_str() {
            "state" => {
                refuse(!(x185.is_string()), at186, "not string")?;
                refuse(
                    !(matches!(x185.as_str(), Some("deleted"))),
                    at186,
                    "not a value of the enumeration",
                )?;
            }
            "sandbox_id" => {
                check_sandbox_id(x185, at186)?;
            }
            "tenant_id" => {
                check_tenant_id(x185, at186)?;
            }
            "tenancy" => {
                check_tenancy(x185, at186)?;
            }
            "reason" => {
                check_deleted_reason(x185, at186)?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source" => {
                let matched = usize::from(check_node_instance_key(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "restore_spec" => {
                let matched = usize::from(check_sandbox_restore_spec(x185, at186).is_ok())
                    + usize::from(x185.is_null());
                refuse(
                    matched != 1,
                    at186,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "expires_at" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x185)), at186, "not integer")?;
            }
            _ => {
                return at186.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_deleted_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("killed" | "expired"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_atime(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("noatime" | "relatime"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disposition(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("applied" | "not_applied" | "gone" | "indeterminate")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_distribution_level(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("head" | "hot" | "disk" | "full"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_egress_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("native"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_ended_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "outcome" => {
                check_ended_run_outcome(x188, at189)?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_ended_run_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("settled" | "pending"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_ended_run_report(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(
        missing(v, "kill_operation_id"),
        at,
        "missing field kill_operation_id",
    )?;
    refuse(
        missing(v, "commit_may_land"),
        at,
        "missing field commit_may_land",
    )?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x191, at192)?;
            }
            "tenancy" => {
                check_tenancy(x191, at192)?;
            }
            "kill_operation_id" => {
                let matched = usize::from(check_operation_id(x191, at192).is_ok())
                    + usize::from(x191.is_null());
                refuse(
                    matched != 1,
                    at192,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "commit_may_land" => {
                refuse(!(x191.is_boolean()), at192, "not boolean")?;
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_envd_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_5, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
    )?;
    Ok(())
}

fn check_environment_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    refuse(
        missing(v, "agent_applied"),
        at,
        "missing field agent_applied",
    )?;
    refuse(missing(v, "file_applied"), at, "missing field file_applied")?;
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "epoch" => {
                refuse(!(x194.is_string()), at195, "not string")?;
                refuse(!fits(&RE_4, x194), at195, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x194)), at195, "not integer")?;
                refuse(below(x194, 0), at195, "below 0")?;
            }
            "names" => {
                refuse(!(x194.is_array()), at195, "not array")?;
                refuse(items_above(x194, 128), at195, "more than 128 items")?;
                for (i, x196) in x194.as_array().into_iter().flatten().enumerate() {
                    let at197 = &At::Index(at195, i);
                    refuse(!(x196.is_string()), at197, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x194.is_boolean()), at195, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x194.is_boolean()), at195, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x194.is_boolean()), at195, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x194.is_string()), at195, "not string")?;
                refuse(!fits(&RE_4, x194), at195, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x194.is_string()), at195, "not string")?;
                refuse(
                    chars_above(x194, 4096),
                    at195,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x194)), at195, "not integer")?;
                refuse(below(x194, 0), at195, "below 0")?;
                refuse(above(x194, 4294967294), at195, "above 4294967294")?;
            }
            _ => {
                return at195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_environment_update_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("replace" | "patch"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_evacuation_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_evacuation_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "started_at"), at, "missing field started_at")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(missing(v, "started"), at, "missing field started")?;
    refuse(missing(v, "remaining"), at, "missing field remaining")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    refuse(missing(v, "failures"), at, "missing field failures")?;
    refuse(
        missing(v, "failures_dropped"),
        at,
        "missing field failures_dropped",
    )?;
    refuse(
        missing(v, "admission_open_since"),
        at,
        "missing field admission_open_since",
    )?;
    for (k198, x199) in v.as_object().into_iter().flatten() {
        let at200 = &At::Key(at, k198);
        match k198.as_str() {
            "node_id" => {
                check_node_id(x199, at200)?;
            }
            "instance_uid" => {
                check_instance_uid(x199, at200)?;
            }
            "state" => {
                check_evacuation_state(x199, at200)?;
            }
            "started_at" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x199, at200)?;
            }
            "updated_at" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
                refuse(below(x199, 0), at200, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x199, at200).is_ok())
                    + usize::from(x199.is_null());
                refuse(
                    matched != 1,
                    at200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x199, at200).is_ok())
                    + usize::from(x199.is_null());
                refuse(
                    matched != 1,
                    at200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x199.is_array()), at200, "not array")?;
                refuse(items_above(x199, 1024), at200, "more than 1024 items")?;
                for (i, x201) in x199.as_array().into_iter().flatten().enumerate() {
                    let at202 = &At::Index(at200, i);
                    check_evacuation_failure(x201, at202)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
                refuse(below(x199, 0), at200, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x199, at200).is_ok())
                    + usize::from(x199.is_null());
                refuse(
                    matched != 1,
                    at200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at200.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at"), at, "missing field at")?;
    for (k203, x204) in v.as_object().into_iter().flatten() {
        let at205 = &At::Key(at, k203);
        match k203.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x204, at205)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x204, at205)?;
            }
            "reason" => {
                check_migration_reason(x204, at205)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x204, at205).is_ok())
                    + usize::from(x204.is_null());
                refuse(
                    matched != 1,
                    at205,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x204, at205).is_ok())
                    + usize::from(x204.is_null());
                refuse(
                    matched != 1,
                    at205,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
            }
            _ => {
                return at205.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k206, x207) in v.as_object().into_iter().flatten() {
        let at208 = &At::Key(at, k206);
        match k206.as_str() {
            "evacuations" => {
                refuse(!(x207.is_array()), at208, "not array")?;
                for (i, x209) in x207.as_array().into_iter().flatten().enumerate() {
                    let at210 = &At::Index(at208, i);
                    check_evacuation(x209, at210)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x207, at208).is_ok()) + usize::from(x207.is_null());
                refuse(
                    matched != 1,
                    at208,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at208.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_progress_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_evacuation_progress_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation_progress_m3(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    Ok(())
}

fn check_evacuation_progress(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "started"), at, "missing field started")?;
    refuse(missing(v, "remaining"), at, "missing field remaining")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    refuse(missing(v, "failures"), at, "missing field failures")?;
    refuse(
        missing(v, "failures_dropped"),
        at,
        "missing field failures_dropped",
    )?;
    refuse(
        missing(v, "admission_open_since"),
        at,
        "missing field admission_open_since",
    )?;
    for (k211, x212) in v.as_object().into_iter().flatten() {
        let at213 = &At::Key(at, k211);
        match k211.as_str() {
            "instance_uid" => {
                check_instance_uid(x212, at213)?;
            }
            "state" => {
                check_evacuation_state(x212, at213)?;
            }
            "started" => {
                refuse(!(is_integer(x212)), at213, "not integer")?;
                refuse(below(x212, 0), at213, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x212, at213).is_ok())
                    + usize::from(x212.is_null());
                refuse(
                    matched != 1,
                    at213,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x212, at213).is_ok())
                    + usize::from(x212.is_null());
                refuse(
                    matched != 1,
                    at213,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x212.is_array()), at213, "not array")?;
                refuse(items_above(x212, 1024), at213, "more than 1024 items")?;
                for (i, x214) in x212.as_array().into_iter().flatten().enumerate() {
                    let at215 = &At::Index(at213, i);
                    check_evacuation_failure(x214, at215)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x212)), at213, "not integer")?;
                refuse(below(x212, 0), at213, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x212, at213).is_ok())
                    + usize::from(x212.is_null());
                refuse(
                    matched != 1,
                    at213,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at213.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(
        missing(v, "deadline_secs"),
        at,
        "missing field deadline_secs",
    )?;
    for (k216, x217) in v.as_object().into_iter().flatten() {
        let at218 = &At::Key(at, k216);
        match k216.as_str() {
            "node_id" => {
                check_node_id(x217, at218)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x217)), at218, "not integer")?;
                refuse(below(x217, 1), at218, "below 1")?;
                refuse(above(x217, 604800), at218, "above 604800")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x217, at218)?;
            }
            _ => {
                return at218.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k219, x220) in v.as_object().into_iter().flatten() {
        let at221 = &At::Key(at, k219);
        match k219.as_str() {
            "node_id" => {
                check_node_id(x220, at221)?;
            }
            "instance_uid" => {
                check_instance_uid(x220, at221)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x220)), at221, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x220, at221)?;
            }
            _ => {
                return at221.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("running" | "completed" | "incomplete" | "cancelled")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_exec_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    for (k222, x223) in v.as_object().into_iter().flatten() {
        let at224 = &At::Key(at, k222);
        match k222.as_str() {
            "kind" => {
                refuse(!(x223.is_string()), at224, "not string")?;
                refuse(
                    !(matches!(x223.as_str(), Some("exec"))),
                    at224,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x223.is_array()), at224, "not array")?;
                refuse(items_below(x223, 1), at224, "fewer than 1 items")?;
                refuse(items_above(x223, 256), at224, "more than 256 items")?;
                for (i, x225) in x223.as_array().into_iter().flatten().enumerate() {
                    let at226 = &At::Index(at224, i);
                    refuse(!(x225.is_string()), at226, "not string")?;
                    refuse(chars_below(x225, 1), at226, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x225, 4096),
                        at226,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at224.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_execution_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_expired_operation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k227, x228) in v.as_object().into_iter().flatten() {
        let at229 = &At::Key(at, k227);
        match k227.as_str() {
            "operations" => {
                refuse(!(x228.is_array()), at229, "not array")?;
                for (i, x230) in x228.as_array().into_iter().flatten().enumerate() {
                    let at231 = &At::Index(at229, i);
                    check_internal_operation_view(x230, at231)?;
                }
            }
            "next" => {
                refuse(
                    !(x228.is_string() || x228.is_null()),
                    at229,
                    "not string or null",
                )?;
            }
            _ => {
                return at229.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_expiry_action(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("kill" | "pause"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_feed_epoch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 64), at, "longer than 64 characters")?;
    refuse(!fits(&RE_6, v), at, "does not match ^[0-9a-f-]+$")?;
    Ok(())
}

fn check_guest_diagnostic_cpu(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "busy_permille"),
        at,
        "missing field busy_permille",
    )?;
    refuse(
        missing(v, "iowait_permille"),
        at,
        "missing field iowait_permille",
    )?;
    refuse(
        missing(v, "steal_permille"),
        at,
        "missing field steal_permille",
    )?;
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
                refuse(above(x233, 1000), at234, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
                refuse(above(x233, 1000), at234, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 0), at234, "below 0")?;
                refuse(above(x233, 1000), at234, "above 1000")?;
            }
            _ => {
                return at234.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_guard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kills"), at, "missing field early_kills")?;
    refuse(missing(v, "rescues"), at, "missing field rescues")?;
    refuse(missing(v, "rescued"), at, "missing field rescued")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
            }
            "rescued" => {
                refuse(!(x236.is_boolean()), at237, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x236.is_boolean()), at237, "not boolean")?;
            }
            _ => {
                return at237.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_memory(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "total_bytes"), at, "missing field total_bytes")?;
    refuse(missing(v, "free_bytes"), at, "missing field free_bytes")?;
    refuse(
        missing(v, "available_bytes"),
        at,
        "missing field available_bytes",
    )?;
    refuse(
        missing(v, "buffers_bytes"),
        at,
        "missing field buffers_bytes",
    )?;
    refuse(missing(v, "cached_bytes"), at, "missing field cached_bytes")?;
    refuse(missing(v, "shmem_bytes"), at, "missing field shmem_bytes")?;
    refuse(missing(v, "dirty_bytes"), at, "missing field dirty_bytes")?;
    refuse(
        missing(v, "writeback_bytes"),
        at,
        "missing field writeback_bytes",
    )?;
    refuse(missing(v, "anon_bytes"), at, "missing field anon_bytes")?;
    refuse(missing(v, "mapped_bytes"), at, "missing field mapped_bytes")?;
    refuse(missing(v, "slab_bytes"), at, "missing field slab_bytes")?;
    refuse(
        missing(v, "slab_reclaimable_bytes"),
        at,
        "missing field slab_reclaimable_bytes",
    )?;
    refuse(
        missing(v, "page_tables_bytes"),
        at,
        "missing field page_tables_bytes",
    )?;
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            _ => {
                return at240.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_process(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pid"), at, "missing field pid")?;
    refuse(missing(v, "ppid"), at, "missing field ppid")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "comm"), at, "missing field comm")?;
    refuse(missing(v, "rss_bytes"), at, "missing field rss_bytes")?;
    refuse(missing(v, "cpu_ms"), at, "missing field cpu_ms")?;
    refuse(missing(v, "threads"), at, "missing field threads")?;
    refuse(
        missing(v, "oom_score_adj"),
        at,
        "missing field oom_score_adj",
    )?;
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "pid" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 1), at243, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "state" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_above(x242, 1), at243, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_above(x242, 64), at243, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, -1000), at243, "below -1000")?;
                refuse(above(x242, 1000), at243, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_above(x242, 256), at243, "longer than 256 characters")?;
            }
            _ => {
                return at243.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_sample(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "seq"), at, "missing field seq")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "uptime_ms"), at, "missing field uptime_ms")?;
    refuse(missing(v, "trigger"), at, "missing field trigger")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "top_n"), at, "missing field top_n")?;
    refuse(missing(v, "online_cpus"), at, "missing field online_cpus")?;
    refuse(missing(v, "load1_milli"), at, "missing field load1_milli")?;
    refuse(missing(v, "load5_milli"), at, "missing field load5_milli")?;
    refuse(missing(v, "load15_milli"), at, "missing field load15_milli")?;
    refuse(
        missing(v, "procs_running"),
        at,
        "missing field procs_running",
    )?;
    refuse(
        missing(v, "procs_blocked"),
        at,
        "missing field procs_blocked",
    )?;
    refuse(
        missing(v, "process_count"),
        at,
        "missing field process_count",
    )?;
    refuse(missing(v, "thread_count"), at, "missing field thread_count")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    refuse(missing(v, "cpu"), at, "missing field cpu")?;
    refuse(missing(v, "memory"), at, "missing field memory")?;
    refuse(missing(v, "guard"), at, "missing field guard")?;
    refuse(missing(v, "top"), at, "missing field top")?;
    refuse(missing(v, "kills"), at, "missing field kills")?;
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "seq" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "trigger" => {
                refuse(!(x245.is_string()), at246, "not string")?;
                refuse(
                    !(matches!(x245.as_str(), Some("timer" | "event"))),
                    at246,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "truncated" => {
                refuse(!(x245.is_boolean()), at246, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x245, at246)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x245, at246)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x245, at246)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x245, at246)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "top" => {
                refuse(!(x245.is_array()), at246, "not array")?;
                refuse(items_above(x245, 64), at246, "more than 64 items")?;
                for (i, x247) in x245.as_array().into_iter().flatten().enumerate() {
                    let at248 = &At::Index(at246, i);
                    check_guest_diagnostic_process(x247, at248)?;
                }
            }
            "kills" => {
                refuse(!(x245.is_array()), at246, "not array")?;
                refuse(items_above(x245, 32), at246, "more than 32 items")?;
                for (i, x249) in x245.as_array().into_iter().flatten().enumerate() {
                    let at250 = &At::Index(at246, i);
                    check_guest_oom_kill(x249, at250)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x245.is_array()), at246, "not array")?;
                refuse(items_above(x245, 32), at246, "more than 32 items")?;
                for (i, x251) in x245.as_array().into_iter().flatten().enumerate() {
                    let at252 = &At::Index(at246, i);
                    refuse(!(x251.is_string()), at252, "not string")?;
                    refuse(chars_above(x251, 256), at252, "longer than 256 characters")?;
                }
            }
            _ => {
                return at246.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_diagnostic_workload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "current_bytes"),
        at,
        "missing field current_bytes",
    )?;
    refuse(missing(v, "limit_bytes"), at, "missing field limit_bytes")?;
    refuse(missing(v, "anon_bytes"), at, "missing field anon_bytes")?;
    refuse(missing(v, "file_bytes"), at, "missing field file_bytes")?;
    refuse(missing(v, "shmem_bytes"), at, "missing field shmem_bytes")?;
    refuse(missing(v, "kernel_bytes"), at, "missing field kernel_bytes")?;
    refuse(
        missing(v, "file_refaults"),
        at,
        "missing field file_refaults",
    )?;
    refuse(missing(v, "major_faults"), at, "missing field major_faults")?;
    refuse(missing(v, "max_events"), at, "missing field max_events")?;
    refuse(missing(v, "oom_events"), at, "missing field oom_events")?;
    refuse(missing(v, "oom_kills"), at, "missing field oom_kills")?;
    for (k253, x254) in v.as_object().into_iter().flatten() {
        let at255 = &At::Key(at, k253);
        match k253.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x254)), at255, "not integer")?;
                refuse(below(x254, 0), at255, "below 0")?;
            }
            _ => {
                return at255.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_hook_run(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "point" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(
                    !(matches!(x257.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at258,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(
                    !(matches!(
                        x257.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at258,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x257.is_string()), at258, "not string")?;
                refuse(
                    !(matches!(
                        x257.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at258,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            _ => {
                return at258.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_network_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "egress_mode" => {
                check_egress_mode(x260, at261)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 1), at261, "below 1")?;
            }
            _ => {
                return at261.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_oom_kill(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "pid"), at, "missing field pid")?;
    refuse(missing(v, "process"), at, "missing field process")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "scope"), at, "missing field scope")?;
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "pid" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 1), at264, "below 1")?;
            }
            "process" => {
                refuse(!(x263.is_string()), at264, "not string")?;
                refuse(chars_above(x263, 64), at264, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 0), at264, "below 0")?;
            }
            "scope" => {
                refuse(!(x263.is_string()), at264, "not string")?;
                refuse(
                    !(matches!(x263.as_str(), Some("cgroup" | "guest" | "early"))),
                    at264,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 0), at264, "below 0")?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_supervised_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "running"), at, "missing field running")?;
    refuse(missing(v, "restarts"), at, "missing field restarts")?;
    refuse(
        missing(v, "liveness_kills"),
        at,
        "missing field liveness_kills",
    )?;
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "name" => {
                refuse(!(x266.is_string()), at267, "not string")?;
                refuse(chars_below(x266, 1), at267, "shorter than 1 characters")?;
                refuse(chars_above(x266, 128), at267, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x266.is_boolean()), at267, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
                refuse(below(x266, 0), at267, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
                refuse(below(x266, 0), at267, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x266, at267)?;
            }
            _ => {
                return at267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_guest_supervised_end(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exit_code"), at, "missing field exit_code")?;
    refuse(missing(v, "oom_killed"), at, "missing field oom_killed")?;
    refuse(missing(v, "liveness"), at, "missing field liveness")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, -1), at270, "below -1")?;
                refuse(above(x269, 255), at270, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x269.is_boolean()), at270, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x269.is_boolean()), at270, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 0), at270, "below 0")?;
            }
            _ => {
                return at270.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_adopted_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running" | "paused"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_assign_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "expect_tenancy"),
        at,
        "missing field expect_tenancy",
    )?;
    refuse(missing(v, "target"), at, "missing field target")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "expect_tenancy" => {
                check_tenancy(x272, at273)?;
            }
            "target" => {
                check_node_instance_key(x272, at273)?;
            }
            "operation_id" => {
                check_operation_id(x272, at273)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
            }
            "source_closed" => {
                refuse(!(x272.is_boolean()), at273, "not boolean")?;
            }
            _ => {
                return at273.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k274, x275) in v.as_object().into_iter().flatten() {
        let at276 = &At::Key(at, k274);
        match k274.as_str() {
            "owner" => {
                check_node_instance_key(x275, at276)?;
            }
            "tenancy" => {
                check_tenancy(x275, at276)?;
            }
            "operation_id" => {
                check_operation_id(x275, at276)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
            }
            _ => {
                return at276.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_commit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    refuse(missing(v, "handoff"), at, "missing field handoff")?;
    refuse(missing(v, "peers"), at, "missing field peers")?;
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "commit" => {
                check_archive_commit_request(x278, at279)?;
            }
            "handoff" => {
                check_handoff_plan(x278, at279)?;
            }
            "peers" => {
                check_peer_held(x278, at279)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
                refuse(below(x278, 0), at279, "below 0")?;
            }
            _ => {
                return at279.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_confirm_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_handoff_confirm_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(
        missing(v, "activated_at_ms"),
        at,
        "missing field activated_at_ms",
    )?;
    refuse(
        missing(v, "after_commit_ms"),
        at,
        "missing field after_commit_ms",
    )?;
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "owner" => {
                check_node_instance_key(x281, at282)?;
            }
            "tenancy" => {
                check_tenancy(x281, at282)?;
            }
            "operation_id" => {
                check_operation_id(x281, at282)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x281, at282)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x281, at282).is_ok())
                    + usize::from(x281.is_null());
                refuse(
                    matched != 1,
                    at282,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x281, at282).is_ok())
                    + usize::from(x281.is_null());
                refuse(
                    matched != 1,
                    at282,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at282.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_expiry_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running" | "paused"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_mode(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_handoff_running_mode(v, at).is_ok())
        + usize::from(check_handoff_paused_mode(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_handoff_on_timeout(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("abort" | "force_complete"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "running_on_target"
                    | "paused_on_target"
                    | "running_on_source"
                    | "paused_on_source"
                    | "archived"
                    | "ended"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_handoff_paused_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "kind" => {
                refuse(!(x284.is_string()), at285, "not string")?;
                refuse(
                    !(matches!(x284.as_str(), Some("paused"))),
                    at285,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "target"), at, "missing field target")?;
    refuse(
        missing(v, "restore_operation_id"),
        at,
        "missing field restore_operation_id",
    )?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(
        missing(v, "restore_lease_secs"),
        at,
        "missing field restore_lease_secs",
    )?;
    refuse(
        missing(v, "retry_attempts"),
        at,
        "missing field retry_attempts",
    )?;
    refuse(
        missing(v, "retry_window_secs"),
        at,
        "missing field retry_window_secs",
    )?;
    refuse(missing(v, "restore_plan"), at, "missing field restore_plan")?;
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "migration_id" => {
                check_operation_id(x287, at288)?;
            }
            "target" => {
                check_node_instance_key(x287, at288)?;
            }
            "restore_operation_id" => {
                check_operation_id(x287, at288)?;
            }
            "mode" => {
                check_handoff_mode(x287, at288)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 60), at288, "below 60")?;
                refuse(above(x287, 3600), at288, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 2), at288, "below 2")?;
                refuse(above(x287, 16), at288, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x287)), at288, "not integer")?;
                refuse(below(x287, 1), at288, "below 1")?;
                refuse(above(x287, 86400), at288, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x287, at288)?;
            }
            _ => {
                return at288.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(
        missing(v, "expires_at_ms"),
        at,
        "missing field expires_at_ms",
    )?;
    refuse(
        missing(v, "expiry_action"),
        at,
        "missing field expiry_action",
    )?;
    refuse(
        missing(v, "retry_attempts"),
        at,
        "missing field retry_attempts",
    )?;
    refuse(
        missing(v, "retry_until_ms"),
        at,
        "missing field retry_until_ms",
    )?;
    refuse(missing(v, "attempts"), at, "missing field attempts")?;
    refuse(missing(v, "restore_plan"), at, "missing field restore_plan")?;
    refuse(missing(v, "anchor"), at, "missing field anchor")?;
    refuse(missing(v, "peers"), at, "missing field peers")?;
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x290, at291)?;
            }
            "migration_id" => {
                check_operation_id(x290, at291)?;
            }
            "source" => {
                check_node_instance_key(x290, at291)?;
            }
            "artifact_id" => {
                check_artifact_id(x290, at291)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x290, at291)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x290, at291)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x290) || x290.is_null()),
                    at291,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x290, at291).is_ok())
                    + usize::from(x290.is_null());
                refuse(
                    matched != 1,
                    at291,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
            }
            "attempts" => {
                refuse(!(x290.is_array()), at291, "not array")?;
                for (i, x292) in x290.as_array().into_iter().flatten().enumerate() {
                    let at293 = &At::Index(at291, i);
                    check_handoff_attempt(x292, at293)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x290, at291)?;
            }
            "anchor" => {
                check_sandbox_anchor(x290, at291)?;
            }
            "peers" => {
                check_peer_held(x290, at291)?;
            }
            _ => {
                return at291.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k294, x295) in v.as_object().into_iter().flatten() {
        let at296 = &At::Key(at, k294);
        match k294.as_str() {
            "recoveries" => {
                refuse(!(x295.is_array()), at296, "not array")?;
                for (i, x297) in x295.as_array().into_iter().flatten().enumerate() {
                    let at298 = &At::Index(at296, i);
                    check_handoff_recovery(x297, at298)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x295, at296).is_ok())
                    + usize::from(x295.is_null());
                refuse(
                    matched != 1,
                    at296,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at296.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_restore_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "network_authority"),
        at,
        "missing field network_authority",
    )?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k299, x300) in v.as_object().into_iter().flatten() {
        let at301 = &At::Key(at, k299);
        match k299.as_str() {
            "operation_digest" => {
                check_manifest_digest(x300, at301)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x300, at301)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x300, at301)?;
            }
            "network_authority" => {
                check_node_network_authority(x300, at301)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x300)), at301, "not integer")?;
                refuse(below(x300, 0), at301, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x300, at301)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x300, at301)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x300, at301)?;
            }
            _ => {
                return at301.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_round_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "round"), at, "missing field round")?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k302, x303) in v.as_object().into_iter().flatten() {
        let at304 = &At::Key(at, k302);
        match k302.as_str() {
            "migration_id" => {
                check_operation_id(x303, at304)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x303, at304)?;
            }
            "artifact_id" => {
                check_artifact_id(x303, at304)?;
            }
            "round" => {
                refuse(!(is_integer(x303)), at304, "not integer")?;
                refuse(below(x303, 1), at304, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x303, at304)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x303)), at304, "not integer")?;
                refuse(below(x303, 0), at304, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x303, at304)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x303, at304)?;
            }
            _ => {
                return at304.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_rounds(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_rounds"), at, "missing field max_rounds")?;
    refuse(missing(v, "residual_mib"), at, "missing field residual_mib")?;
    refuse(missing(v, "residual_ms"), at, "missing field residual_ms")?;
    refuse(missing(v, "budget_secs"), at, "missing field budget_secs")?;
    refuse(missing(v, "on_timeout"), at, "missing field on_timeout")?;
    for (k305, x306) in v.as_object().into_iter().flatten() {
        let at307 = &At::Key(at, k305);
        match k305.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 32), at307, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 65536), at307, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 60000), at307, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
                refuse(above(x306, 600), at307, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x306, at307)?;
            }
            _ => {
                return at307.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_running_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "stop_timeout_secs"),
        at,
        "missing field stop_timeout_secs",
    )?;
    for (k308, x309) in v.as_object().into_iter().flatten() {
        let at310 = &At::Key(at, k308);
        match k308.as_str() {
            "kind" => {
                refuse(!(x309.is_string()), at310, "not string")?;
                refuse(
                    !(matches!(x309.as_str(), Some("running"))),
                    at310,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
                refuse(above(x309, 3600), at310, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x309, at310)?;
            }
            _ => {
                return at310.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_held_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    for (k311, x312) in v.as_object().into_iter().flatten() {
        let at313 = &At::Key(at, k311);
        match k311.as_str() {
            "artifact_id" => {
                check_artifact_id(x312, at313)?;
            }
            "kind" => {
                check_artifact_kind(x312, at313)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x312, at313)?;
            }
            "tenant_id" => {
                check_tenant_id(x312, at313)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x312.is_string()), at313, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x312.is_string()), at313, "not string")?;
                refuse(chars_below(x312, 1), at313, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x312, at313)?;
            }
            "agent_wire" => {
                check_agent_wire(x312, at313)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x312, at313).is_ok())
                    + usize::from(x312.is_null());
                refuse(
                    matched != 1,
                    at313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x312, at313)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x312)), at313, "not integer")?;
                refuse(below(x312, 1), at313, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x312)), at313, "not integer")?;
                refuse(below(x312, 1), at313, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x312)), at313, "not integer")?;
                refuse(below(x312, 1), at313, "below 1")?;
            }
            "root" => {
                check_blob_digest(x312, at313)?;
            }
            "holders" => {
                refuse(!(x312.is_array()), at313, "not array")?;
                refuse(items_below(x312, 1), at313, "fewer than 1 items")?;
                refuse(items_above(x312, 16), at313, "more than 16 items")?;
                for (i, x314) in x312.as_array().into_iter().flatten().enumerate() {
                    let at315 = &At::Index(at313, i);
                    check_peer_holder(x314, at315)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x312, at313).is_ok())
                    + usize::from(x312.is_null());
                refuse(
                    matched != 1,
                    at313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x312, at313).is_ok())
                    + usize::from(x312.is_null());
                refuse(
                    matched != 1,
                    at313,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at313.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_http_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k316, x317) in v.as_object().into_iter().flatten() {
        let at318 = &At::Key(at, k316);
        match k316.as_str() {
            "kind" => {
                refuse(!(x317.is_string()), at318, "not string")?;
                refuse(
                    !(matches!(x317.as_str(), Some("http"))),
                    at318,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x317)), at318, "not integer")?;
                refuse(below(x317, 1), at318, "below 1")?;
                refuse(above(x317, 65535), at318, "above 65535")?;
            }
            "path" => {
                refuse(!(x317.is_string()), at318, "not string")?;
                refuse(
                    chars_above(x317, 2048),
                    at318,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_7, x317), at318, "does not match ^/")?;
            }
            _ => {
                return at318.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_instance_uid(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_internal_artifact_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k319, x320) in v.as_object().into_iter().flatten() {
        let at321 = &At::Key(at, k319);
        match k319.as_str() {
            "next" => {
                refuse(
                    !(x320.is_string() || x320.is_null()),
                    at321,
                    "not string or null",
                )?;
            }
            "artifacts" => {
                refuse(!(x320.is_array()), at321, "not array")?;
                for (i, x322) in x320.as_array().into_iter().flatten().enumerate() {
                    let at323 = &At::Index(at321, i);
                    check_internal_artifact_record(x322, at323)?;
                }
            }
            _ => {
                return at321.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_artifact_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "created_by"), at, "missing field created_by")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(missing(v, "memory_base"), at, "missing field memory_base")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(missing(v, "parent_id"), at, "missing field parent_id")?;
    refuse(missing(v, "refcount"), at, "missing field refcount")?;
    refuse(
        missing(v, "durable_locations"),
        at,
        "missing field durable_locations",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "recovery"), at, "missing field recovery")?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "deleted_at"), at, "missing field deleted_at")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "artifact_id" => {
                check_artifact_id(x325, at326)?;
            }
            "tenant_id" => {
                check_tenant_id(x325, at326)?;
            }
            "created_by" => {
                refuse(!(x325.is_string()), at326, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x325, at326)?;
            }
            "state" => {
                check_artifact_state(x325, at326)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x325.is_string() || x325.is_null()),
                    at326,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x325.is_string() || x325.is_null()),
                    at326,
                    "not string or null",
                )?;
                refuse(chars_below(x325, 1), at326, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(!unique(x325), at326, "items repeat")?;
                for (i, x327) in x325.as_array().into_iter().flatten().enumerate() {
                    let at328 = &At::Index(at326, i);
                    refuse(!(x327.is_string()), at328, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x325, at326)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x325, at326)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(!unique(x325), at326, "items repeat")?;
                for (i, x329) in x325.as_array().into_iter().flatten().enumerate() {
                    let at330 = &At::Index(at326, i);
                    check_origin_object_name(x329, at330)?;
                }
            }
            "grants" => {
                refuse(!(x325.is_array()), at326, "not array")?;
                refuse(items_above(x325, 1024), at326, "more than 1024 items")?;
                refuse(!unique(x325), at326, "items repeat")?;
                for (i, x331) in x325.as_array().into_iter().flatten().enumerate() {
                    let at332 = &At::Index(at326, i);
                    check_tenant_id(x331, at332)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x325, at326).is_ok())
                    + usize::from(x325.is_null());
                refuse(
                    matched != 1,
                    at326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x325) || x325.is_null()),
                    at326,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
            }
            _ => {
                return at326.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_error(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "retryable"), at, "missing field retryable")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    for (k333, x334) in v.as_object().into_iter().flatten() {
        let at335 = &At::Key(at, k333);
        match k333.as_str() {
            "code" => {
                check_internal_error_code(x334, at335)?;
            }
            "message" => {
                refuse(!(x334.is_string()), at335, "not string")?;
            }
            "public_detail" => {
                refuse(!(x334.is_string()), at335, "not string")?;
                refuse(chars_above(x334, 512), at335, "longer than 512 characters")?;
            }
            "retryable" => {
                refuse(!(x334.is_boolean()), at335, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x334.is_string()), at335, "not string")?;
                refuse(!fits(&RE_4, x334), at335, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at335.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_error_code(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "invalid_request"
                    | "unsupported_combination"
                    | "unauthenticated"
                    | "forbidden"
                    | "not_found"
                    | "lifecycle_conflict"
                    | "not_capturable"
                    | "node_registration_required"
                    | "idempotency_conflict"
                    | "operation_superseded"
                    | "anchor_superseded"
                    | "auth_epoch_conflict"
                    | "explicit_resume_required"
                    | "gone"
                    | "quota_exceeded"
                    | "capacity_unavailable"
                    | "owner_unavailable"
                    | "create_outcome_ambiguous"
                    | "operation_outcome_ambiguous"
                    | "artifact_unavailable"
                    | "publication_failed"
                    | "restoring"
                    | "revision_gap"
                    | "node_tag_conflict"
                    | "node_tag_taken"
                    | "not_here"
                    | "attempt_cancelled"
                    | "attempt_expired"
                    | "snapshot_not_ready"
                    | "snapshot_not_restorable"
                    | "no_warm"
                    | "stock_held"
                    | "warm_ceiling"
                    | "warm_not_ready"
                    | "internal"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_internal_operation_child(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "slot"), at, "missing field slot")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "node_operation_id"),
        at,
        "missing field node_operation_id",
    )?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "slot" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x337, at338)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x337.is_array()), at338, "not array")?;
                refuse(items_above(x337, 8), at338, "more than 8 items")?;
                for (i, x339) in x337.as_array().into_iter().flatten().enumerate() {
                    let at340 = &At::Index(at338, i);
                    check_node_instance_key(x339, at340)?;
                }
            }
            "labels" => {
                refuse(!(x337.is_object()), at338, "not object")?;
                for (k341, x342) in x337.as_object().into_iter().flatten() {
                    let at343 = &At::Key(at338, k341);
                    refuse(!(x342.is_string()), at343, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x337, at338)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x337, at338)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x337, at338).is_ok())
                    + usize::from(x337.is_null());
                refuse(
                    matched != 1,
                    at338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x337, at338)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x337, at338)?;
            }
            _ => {
                return at338.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_internal_operation_view(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "idempotency_key"),
        at,
        "missing field idempotency_key",
    )?;
    refuse(
        missing(v, "request_digest"),
        at,
        "missing field request_digest",
    )?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "status"), at, "missing field status")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(
        missing(v, "requested_completion"),
        at,
        "missing field requested_completion",
    )?;
    refuse(
        missing(v, "coordinator_plan"),
        at,
        "missing field coordinator_plan",
    )?;
    refuse(
        missing(v, "artifact_stage"),
        at,
        "missing field artifact_stage",
    )?;
    refuse(
        missing(v, "artifact_progress"),
        at,
        "missing field artifact_progress",
    )?;
    refuse(
        missing(v, "sandbox_progress"),
        at,
        "missing field sandbox_progress",
    )?;
    refuse(missing(v, "children"), at, "missing field children")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "deadline"), at, "missing field deadline")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k344, x345) in v.as_object().into_iter().flatten() {
        let at346 = &At::Key(at, k344);
        match k344.as_str() {
            "operation_id" => {
                check_operation_id(x345, at346)?;
            }
            "tenant_id" => {
                check_tenant_id(x345, at346)?;
            }
            "idempotency_key" => {
                refuse(!(x345.is_string()), at346, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x345, at346)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x345, at346)?;
            }
            "status" => {
                check_operation_status(x345, at346)?;
            }
            "phase" => {
                check_operation_phase(x345, at346)?;
            }
            "revision" => {
                refuse(!(is_integer(x345)), at346, "not integer")?;
                refuse(below(x345, 1), at346, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x345, at346)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x345.is_array()), at346, "not array")?;
                for (i, x347) in x345.as_array().into_iter().flatten().enumerate() {
                    let at348 = &At::Index(at346, i);
                    check_internal_operation_child(x347, at348)?;
                }
            }
            "result" => {
                refuse(
                    !(x345.is_object() || x345.is_null()),
                    at346,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x345, at346).is_ok())
                    + usize::from(x345.is_null());
                refuse(
                    matched != 1,
                    at346,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x345) || x345.is_null()),
                    at346,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x345)), at346, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x345)), at346, "not integer")?;
            }
            _ => {
                return at346.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k349, x350) in v.as_object().into_iter().flatten() {
        let at351 = &At::Key(at, k349);
        match k349.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x350) || x350.is_null()),
                    at351,
                    "not integer or null",
                )?;
                refuse(below(x350, 1), at351, "below 1")?;
                refuse(above(x350, 604800), at351, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x350, at351)?;
            }
            "auto_resume" => {
                refuse(!(x350.is_boolean()), at351, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x350, at351)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x350)), at351, "not integer")?;
                refuse(below(x350, 0), at351, "below 0")?;
                refuse(above(x350, 604800), at351, "above 604800")?;
            }
            _ => {
                return at351.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_manifest_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_mem_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "max_mib"), at, "missing field max_mib")?;
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "mode" => {
                check_mem_resize_mode(x353, at354)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
                refuse(below(x353, 1), at354, "below 1")?;
            }
            _ => {
                return at354.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_mem_resize_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("grow" | "grow_and_shrink"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_memory_chain_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "document_digest"),
        at,
        "missing field document_digest",
    )?;
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "document_digest" => {
                check_manifest_digest(x356, at357)?;
            }
            _ => {
                return at357.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_memory_compression(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "none"
                    | "lz4"
                    | "zstd:1"
                    | "zstd:2"
                    | "zstd:3"
                    | "zstd:4"
                    | "zstd:5"
                    | "zstd:6"
                    | "zstd:7"
                    | "zstd:8"
                    | "zstd:9"
                    | "zstd:10"
                    | "zstd:11"
                    | "zstd:12"
                    | "zstd:13"
                    | "zstd:14"
                    | "zstd:15"
                    | "zstd:16"
                    | "zstd:17"
                    | "zstd:18"
                    | "zstd:19"
                    | "zstd:20"
                    | "zstd:21"
                    | "zstd:22"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_migration_error(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "code"), at, "missing field code")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "retryable"), at, "missing field retryable")?;
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "code" => {
                refuse(!(x359.is_string()), at360, "not string")?;
                refuse(
                    !(matches!(x359.as_str(), Some("migration_failed"))),
                    at360,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x359, at360)?;
            }
            "message" => {
                refuse(!(x359.is_string()), at360, "not string")?;
            }
            "retryable" => {
                refuse(!(x359.is_boolean()), at360, "not boolean")?;
            }
            _ => {
                return at360.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "caller" => {
                check_node_instance_key(x362, at363)?;
            }
            "reason" => {
                check_migration_reason(x362, at363)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x362, at363).is_ok())
                    + usize::from(x362.is_null());
                refuse(
                    matched != 1,
                    at363,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x362.is_string()), at363, "not string")?;
                refuse(
                    chars_above(x362, 4096),
                    at363,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at363.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "unmovable"
                    | "operation_in_flight"
                    | "not_running"
                    | "no_target"
                    | "stop_timeout"
                    | "store_unavailable"
                    | "target_failed"
                    | "source_failed"
                    | "aborted"
                    | "sandbox_ended"
                    | "deadline"
                    | "not_converging"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_migration_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "target_node_id"),
        at,
        "missing field target_node_id",
    )?;
    refuse(
        missing(v, "source_node_id"),
        at,
        "missing field source_node_id",
    )?;
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x365, at366)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x365, at366).is_ok()) + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x365, at366).is_ok()) + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x365, at366)?;
            }
            _ => {
                return at366.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_step(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("queued" | "restoring" | "done"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_migration_stop_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_migration_stop_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_migration_stop(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source_ms"), at, "missing field source_ms")?;
    refuse(
        missing(v, "after_commit_ms"),
        at,
        "missing field after_commit_ms",
    )?;
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at369.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_migration_view(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "status"), at, "missing field status")?;
    refuse(missing(v, "step"), at, "missing field step")?;
    refuse(
        missing(v, "source_node_id"),
        at,
        "missing field source_node_id",
    )?;
    refuse(
        missing(v, "target_node_id"),
        at,
        "missing field target_node_id",
    )?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "stop"), at, "missing field stop")?;
    refuse(missing(v, "started_at"), at, "missing field started_at")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "migration_id" => {
                check_operation_id(x371, at372)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x371, at372)?;
            }
            "status" => {
                check_operation_status(x371, at372)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x371, at372).is_ok())
                    + usize::from(x371.is_null());
                refuse(
                    matched != 1,
                    at372,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x371, at372).is_ok()) + usize::from(x371.is_null());
                refuse(
                    matched != 1,
                    at372,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x371, at372).is_ok()) + usize::from(x371.is_null());
                refuse(
                    matched != 1,
                    at372,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x371, at372).is_ok())
                    + usize::from(x371.is_null());
                refuse(
                    matched != 1,
                    at372,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x371, at372).is_ok())
                    + usize::from(x371.is_null());
                refuse(
                    matched != 1,
                    at372,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x371, at372).is_ok())
                    + usize::from(x371.is_null());
                refuse(
                    matched != 1,
                    at372,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
            }
            _ => {
                return at372.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_binding_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("preparing" | "transferring" | "applied" | "closing" | "closed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_binding_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "run_id"), at, "missing field run_id")?;
    refuse(
        missing(v, "desired_revision"),
        at,
        "missing field desired_revision",
    )?;
    refuse(
        missing(v, "last_applied_revision"),
        at,
        "missing field last_applied_revision",
    )?;
    refuse(
        missing(v, "recorded_revision"),
        at,
        "missing field recorded_revision",
    )?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(
        missing(v, "observed_at_ms"),
        at,
        "missing field observed_at_ms",
    )?;
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "run_id" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(!fits(&RE_4, x374), at375, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(!fits(&RE_4, x374), at375, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x374, at375)?;
            }
            "active_digest" => {
                check_manifest_digest(x374, at375)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
            }
            "failure" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(
                    chars_above(x374, 4096),
                    at375,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at375.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_capability(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "egress_connect_v4"),
        at,
        "missing field egress_connect_v4",
    )?;
    refuse(
        missing(v, "egress_connect_v6"),
        at,
        "missing field egress_connect_v6",
    )?;
    refuse(missing(v, "nat64"), at, "missing field nat64")?;
    refuse(
        missing(v, "native_guest_families"),
        at,
        "missing field native_guest_families",
    )?;
    refuse(missing(v, "dns"), at, "missing field dns")?;
    refuse(missing(v, "mtu"), at, "missing field mtu")?;
    refuse(
        missing(v, "probe_generation"),
        at,
        "missing field probe_generation",
    )?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    refuse(missing(v, "valid_until"), at, "missing field valid_until")?;
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "egress_connect_v4" => {
                refuse(!(x377.is_boolean()), at378, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x377.is_boolean()), at378, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x377.is_boolean()), at378, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x377.is_array()), at378, "not array")?;
                refuse(!unique(x377), at378, "items repeat")?;
                for (i, x379) in x377.as_array().into_iter().flatten().enumerate() {
                    let at380 = &At::Index(at378, i);
                    refuse(!(x379.is_string()), at380, "not string")?;
                    refuse(
                        !(matches!(x379.as_str(), Some("ipv4" | "ipv6"))),
                        at380,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x377.is_boolean()), at378, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 576), at378, "below 576")?;
                refuse(above(x377, 65535), at378, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 1), at378, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
            }
            _ => {
                return at378.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "servers" => {
                refuse(!(x382.is_array()), at383, "not array")?;
                refuse(items_below(x382, 1), at383, "fewer than 1 items")?;
                refuse(items_above(x382, 3), at383, "more than 3 items")?;
                refuse(!unique(x382), at383, "items repeat")?;
                for (i, x384) in x382.as_array().into_iter().flatten().enumerate() {
                    let at385 = &At::Index(at383, i);
                    check_network_dns_server(x384, at385)?;
                }
            }
            _ => {
                return at383.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k386, x387) in v.as_object().into_iter().flatten() {
        let at388 = &At::Key(at, k386);
        match k386.as_str() {
            "address" => {
                refuse(!(x387.is_string()), at388, "not string")?;
                refuse(chars_below(x387, 2), at388, "shorter than 2 characters")?;
                refuse(chars_above(x387, 45), at388, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
                refuse(below(x387, 1), at388, "below 1")?;
                refuse(above(x387, 65535), at388, "above 65535")?;
            }
            _ => {
                return at388.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_input(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    refuse(missing(v, "inspection"), at, "missing field inspection")?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    for (k389, x390) in v.as_object().into_iter().flatten() {
        let at391 = &At::Key(at, k389);
        match k389.as_str() {
            "egress_mode" => {
                check_egress_mode(x390, at391)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x390)), at391, "not integer")?;
                refuse(below(x390, 1), at391, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x390, at391)?;
            }
            "policy" => {
                check_network_policy_selection(x390, at391)?;
            }
            "dns" => {
                check_network_dns(x390, at391)?;
            }
            _ => {
                return at391.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_inspection_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("packet" | "http_tls_sni"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_allow(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    for (k392, x393) in v.as_object().into_iter().flatten() {
        let at394 = &At::Key(at, k392);
        match k392.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x393, at394)?;
            }
            "rules" => {
                refuse(!(x393.is_array()), at394, "not array")?;
                refuse(items_below(x393, 1), at394, "fewer than 1 items")?;
                refuse(items_above(x393, 1024), at394, "more than 1024 items")?;
                for (i, x395) in x393.as_array().into_iter().flatten().enumerate() {
                    let at396 = &At::Index(at394, i);
                    check_network_policy_rule(x395, at396)?;
                }
            }
            _ => {
                return at394.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_allow_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("unrestricted" | "none" | "rules"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_audit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("none" | "metadata" | "full"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_binding(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "mandatory_epoch"),
        at,
        "missing field mandatory_epoch",
    )?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k397, x398) in v.as_object().into_iter().flatten() {
        let at399 = &At::Key(at, k397);
        match k397.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x398)), at399, "not integer")?;
                refuse(below(x398, 0), at399, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x398, at399)?;
            }
            "restrictions" => {
                refuse(!(x398.is_array()), at399, "not array")?;
                refuse(items_above(x398, 16), at399, "more than 16 items")?;
                refuse(!unique(x398), at399, "items repeat")?;
                for (i, x400) in x398.as_array().into_iter().flatten().enumerate() {
                    let at401 = &At::Index(at399, i);
                    check_network_policy_pin(x400, at401)?;
                }
            }
            "grants" => {
                refuse(!(x398.is_array()), at399, "not array")?;
                refuse(items_above(x398, 16), at399, "more than 16 items")?;
                refuse(!unique(x398), at399, "items repeat")?;
                for (i, x402) in x398.as_array().into_iter().flatten().enumerate() {
                    let at403 = &At::Index(at399, i);
                    check_network_policy_pin(x402, at403)?;
                }
            }
            "inline_digest" => {
                refuse(!(x398.is_string()), at399, "not string")?;
                refuse(
                    !fits(&RE_3, x398),
                    at399,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at399.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k404, x405) in v.as_object().into_iter().flatten() {
        let at406 = &At::Key(at, k404);
        match k404.as_str() {
            "tenant_id" => {
                check_tenant_id(x405, at406)?;
            }
            "digest" => {
                check_manifest_digest(x405, at406)?;
            }
            _ => {
                return at406.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_cursor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "after"), at, "missing field after")?;
    refuse(missing(v, "watermark"), at, "missing field watermark")?;
    for (k407, x408) in v.as_object().into_iter().flatten() {
        let at409 = &At::Key(at, k407);
        match k407.as_str() {
            "tenant_id" => {
                check_tenant_id(x408, at409)?;
            }
            "epoch" => {
                refuse(!(x408.is_string()), at409, "not string")?;
                refuse(!fits(&RE_4, x408), at409, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x408, at409)?;
            }
            "after" => {
                refuse(!(is_integer(x408)), at409, "not integer")?;
                refuse(below(x408, 0), at409, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x408)), at409, "not integer")?;
                refuse(below(x408, 0), at409, "below 0")?;
            }
            _ => {
                return at409.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k410, x411) in v.as_object().into_iter().flatten() {
        let at412 = &At::Key(at, k410);
        match k410.as_str() {
            "allow" => {
                check_network_policy_allow(x411, at412)?;
            }
            "deny" => {
                refuse(!(x411.is_array()), at412, "not array")?;
                refuse(items_above(x411, 1024), at412, "more than 1024 items")?;
                for (i, x413) in x411.as_array().into_iter().flatten().enumerate() {
                    let at414 = &At::Index(at412, i);
                    check_network_policy_rule(x413, at414)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x411, at412)?;
            }
            _ => {
                return at412.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_8, v),
        at,
        "does not match ^[a-z][a-z0-9_-]{0,63}$",
    )?;
    Ok(())
}

fn check_network_policy_metadata(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(
        missing(v, "content_digest"),
        at,
        "missing field content_digest",
    )?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(
        missing(v, "catalog_epoch"),
        at,
        "missing field catalog_epoch",
    )?;
    for (k415, x416) in v.as_object().into_iter().flatten() {
        let at417 = &At::Key(at, k415);
        match k415.as_str() {
            "tenant_id" => {
                check_tenant_id(x416, at417)?;
            }
            "reference" => {
                check_network_policy_reference(x416, at417)?;
            }
            "content_digest" => {
                refuse(!(x416.is_string()), at417, "not string")?;
                refuse(
                    !fits(&RE_3, x416),
                    at417,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x416, at417)?;
            }
            "revision" => {
                refuse(!(is_integer(x416)), at417, "not integer")?;
                refuse(below(x416, 1), at417, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x416.is_string()), at417, "not string")?;
                refuse(!fits(&RE_4, x416), at417, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at417.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_pin(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(
        missing(v, "content_digest"),
        at,
        "missing field content_digest",
    )?;
    for (k418, x419) in v.as_object().into_iter().flatten() {
        let at420 = &At::Key(at, k418);
        match k418.as_str() {
            "reference" => {
                check_network_policy_reference(x419, at420)?;
            }
            "content_digest" => {
                refuse(!(x419.is_string()), at420, "not string")?;
                refuse(
                    !fits(&RE_3, x419),
                    at420,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at420.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k421, x422) in v.as_object().into_iter().flatten() {
        let at423 = &At::Key(at, k421);
        match k421.as_str() {
            "first" => {
                refuse(!(is_integer(x422)), at423, "not integer")?;
                refuse(below(x422, 1), at423, "below 1")?;
                refuse(above(x422, 65535), at423, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x422)), at423, "not integer")?;
                refuse(below(x422, 1), at423, "below 1")?;
                refuse(above(x422, 65535), at423, "above 65535")?;
            }
            _ => {
                return at423.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k424, x425) in v.as_object().into_iter().flatten() {
        let at426 = &At::Key(at, k424);
        match k424.as_str() {
            "metadata" => {
                check_network_policy_metadata(x425, at426)?;
            }
            "document" => {
                check_network_policy_document(x425, at426)?;
            }
            _ => {
                return at426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k427, x428) in v.as_object().into_iter().flatten() {
        let at429 = &At::Key(at, k427);
        match k427.as_str() {
            "policy_id" => {
                check_network_policy_id(x428, at429)?;
            }
            "version" => {
                check_network_policy_version(x428, at429)?;
            }
            _ => {
                return at429.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k430, x431) in v.as_object().into_iter().flatten() {
        let at432 = &At::Key(at, k430);
        match k430.as_str() {
            "domains" => {
                refuse(!(x431.is_array()), at432, "not array")?;
                refuse(items_below(x431, 1), at432, "fewer than 1 items")?;
                refuse(items_above(x431, 16384), at432, "more than 16384 items")?;
                for (i, x433) in x431.as_array().into_iter().flatten().enumerate() {
                    let at434 = &At::Index(at432, i);
                    refuse(!(x433.is_string()), at434, "not string")?;
                    refuse(chars_below(x433, 1), at434, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x433, 1024),
                        at434,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x431.is_array()), at432, "not array")?;
                refuse(items_below(x431, 1), at432, "fewer than 1 items")?;
                refuse(items_above(x431, 16384), at432, "more than 16384 items")?;
                for (i, x435) in x431.as_array().into_iter().flatten().enumerate() {
                    let at436 = &At::Index(at432, i);
                    refuse(!(x435.is_string()), at436, "not string")?;
                    refuse(chars_below(x435, 1), at436, "shorter than 1 characters")?;
                    refuse(chars_above(x435, 64), at436, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x431, at432)?;
            }
            "ports" => {
                refuse(!(x431.is_array()), at432, "not array")?;
                refuse(items_below(x431, 1), at432, "fewer than 1 items")?;
                refuse(items_above(x431, 1024), at432, "more than 1024 items")?;
                for (i, x437) in x431.as_array().into_iter().flatten().enumerate() {
                    let at438 = &At::Index(at432, i);
                    check_network_policy_port_range(x437, at438)?;
                }
            }
            _ => {
                return at432.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k439, x440) in v.as_object().into_iter().flatten() {
        let at441 = &At::Key(at, k439);
        match k439.as_str() {
            "restrictions" => {
                refuse(!(x440.is_array()), at441, "not array")?;
                refuse(items_above(x440, 16), at441, "more than 16 items")?;
                refuse(!unique(x440), at441, "items repeat")?;
                for (i, x442) in x440.as_array().into_iter().flatten().enumerate() {
                    let at443 = &At::Index(at441, i);
                    check_network_policy_reference(x442, at443)?;
                }
            }
            "grants" => {
                refuse(!(x440.is_array()), at441, "not array")?;
                refuse(items_above(x440, 16), at441, "more than 16 items")?;
                refuse(!unique(x440), at441, "items repeat")?;
                for (i, x444) in x440.as_array().into_iter().flatten().enumerate() {
                    let at445 = &At::Index(at441, i);
                    check_network_policy_reference(x444, at445)?;
                }
            }
            "inline" => {
                check_network_policy_document(x440, at441)?;
            }
            _ => {
                return at441.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_sync_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("baseline" | "changes"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_sync_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k446, x447) in v.as_object().into_iter().flatten() {
        let at448 = &At::Key(at, k446);
        match k446.as_str() {
            "tenant_id" => {
                check_tenant_id(x447, at448)?;
            }
            "cursor" => {
                check_network_policy_cursor(x447, at448)?;
            }
            "limit" => {
                refuse(!(is_integer(x447)), at448, "not integer")?;
                refuse(below(x447, 1), at448, "below 1")?;
                refuse(above(x447, 128), at448, "above 128")?;
            }
            "required" => {
                refuse(!(x447.is_array()), at448, "not array")?;
                refuse(items_above(x447, 16), at448, "more than 16 items")?;
                for (i, x449) in x447.as_array().into_iter().flatten().enumerate() {
                    let at450 = &At::Index(at448, i);
                    check_network_policy_reference(x449, at450)?;
                }
            }
            _ => {
                return at448.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_sync_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cursor"), at, "missing field cursor")?;
    refuse(missing(v, "has_more"), at, "missing field has_more")?;
    refuse(missing(v, "reset"), at, "missing field reset")?;
    refuse(missing(v, "changes"), at, "missing field changes")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k451, x452) in v.as_object().into_iter().flatten() {
        let at453 = &At::Key(at, k451);
        match k451.as_str() {
            "cursor" => {
                check_network_policy_cursor(x452, at453)?;
            }
            "has_more" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "reset" => {
                refuse(!(x452.is_boolean()), at453, "not boolean")?;
            }
            "changes" => {
                refuse(!(x452.is_array()), at453, "not array")?;
                refuse(items_above(x452, 128), at453, "more than 128 items")?;
                for (i, x454) in x452.as_array().into_iter().flatten().enumerate() {
                    let at455 = &At::Index(at453, i);
                    check_network_policy_metadata(x454, at455)?;
                }
            }
            "required" => {
                refuse(!(x452.is_array()), at453, "not array")?;
                refuse(items_above(x452, 16), at453, "more than 16 items")?;
                for (i, x456) in x452.as_array().into_iter().flatten().enumerate() {
                    let at457 = &At::Index(at453, i);
                    check_network_policy_record(x456, at457)?;
                }
            }
            _ => {
                return at453.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_transport(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("any" | "tcp" | "udp" | "icmp" | "icmpv6"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_network_policy_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_9, v),
        at,
        "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_network_policy_version_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("active" | "retired" | "revoked"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_anchor_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(
        missing(v, "last_contact_at"),
        at,
        "missing field last_contact_at",
    )?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "reap_fence"), at, "missing field reap_fence")?;
    for (k458, x459) in v.as_object().into_iter().flatten() {
        let at460 = &At::Key(at, k458);
        match k458.as_str() {
            "instance" => {
                check_node_instance_key(x459, at460)?;
            }
            "probe" => {
                check_node_probe(x459, at460)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x459)), at460, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x459.is_string()), at460, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x459)), at460, "not integer")?;
                refuse(below(x459, 1), at460, "below 1")?;
            }
            _ => {
                return at460.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_hold_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "held"), at, "missing field held")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "migration_id" => {
                check_operation_id(x462, at463)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x462, at463)?;
            }
            "tenancy" => {
                check_tenancy(x462, at463)?;
            }
            "held" => {
                check_held_artifact_descriptor(x462, at463)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 0), at463, "below 0")?;
            }
            _ => {
                return at463.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "already_held"), at, "missing field already_held")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k464, x465) in v.as_object().into_iter().flatten() {
        let at466 = &At::Key(at, k464);
        match k464.as_str() {
            "artifact_id" => {
                check_artifact_id(x465, at466)?;
            }
            "already_held" => {
                refuse(!(x465.is_boolean()), at466, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x465)), at466, "not integer")?;
                refuse(below(x465, 0), at466, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x465)), at466, "not integer")?;
                refuse(below(x465, 0), at466, "below 0")?;
            }
            _ => {
                return at466.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_prefetch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k467, x468) in v.as_object().into_iter().flatten() {
        let at469 = &At::Key(at, k467);
        match k467.as_str() {
            "migration_id" => {
                check_operation_id(x468, at469)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x468, at469)?;
            }
            "memory_chain" => {
                check_blob_digest(x468, at469)?;
            }
            "holders" => {
                refuse(!(x468.is_array()), at469, "not array")?;
                refuse(items_below(x468, 1), at469, "fewer than 1 items")?;
                refuse(items_above(x468, 16), at469, "more than 16 items")?;
                for (i, x470) in x468.as_array().into_iter().flatten().enumerate() {
                    let at471 = &At::Index(at469, i);
                    check_peer_holder(x470, at471)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x468)), at469, "not integer")?;
                refuse(below(x468, 0), at469, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x468, at469)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x468, at469)?;
            }
            _ => {
                return at469.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_prefetch_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    refuse(
        missing(v, "fetched_bytes"),
        at,
        "missing field fetched_bytes",
    )?;
    for (k472, x473) in v.as_object().into_iter().flatten() {
        let at474 = &At::Key(at, k472);
        match k472.as_str() {
            "objects" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
                refuse(below(x473, 0), at474, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
                refuse(below(x473, 0), at474, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
                refuse(below(x473, 0), at474, "below 0")?;
            }
            _ => {
                return at474.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k475, x476) in v.as_object().into_iter().flatten() {
        let at477 = &At::Key(at, k475);
        match k475.as_str() {
            "tenant_id" => {
                check_tenant_id(x476, at477)?;
            }
            _ => {
                return at477.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "artifact_id" => {
                check_artifact_id(x479, at480)?;
            }
            "dropped" => {
                refuse(!(x479.is_boolean()), at480, "not boolean")?;
            }
            _ => {
                return at480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_backend(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("firecracker" | "cloud-hv" | "simulated"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_boot_configured(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "kind" => {
                refuse(!(x482.is_string()), at483, "not string")?;
                refuse(
                    !(matches!(x482.as_str(), Some("boot_configured"))),
                    at483,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x482.is_string()), at483, "not string")?;
                refuse(chars_below(x482, 1), at483, "shorter than 1 characters")?;
                refuse(chars_above(x482, 256), at483, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x482, at483)?;
            }
            "mounts" => {
                refuse(!(x482.is_array()), at483, "not array")?;
                refuse(items_above(x482, 64), at483, "more than 64 items")?;
                for (i, x484) in x482.as_array().into_iter().flatten().enumerate() {
                    let at485 = &At::Index(at483, i);
                    check_node_mount_declaration(x484, at485)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x482, at483)?;
            }
            "toolkit_mounts" => {
                refuse(!(x482.is_array()), at483, "not array")?;
                refuse(items_above(x482, 8), at483, "more than 8 items")?;
                for (i, x486) in x482.as_array().into_iter().flatten().enumerate() {
                    let at487 = &At::Index(at483, i);
                    check_node_toolkit_mount(x486, at487)?;
                }
            }
            "export_path" => {
                refuse(!(x482.is_string()), at483, "not string")?;
                refuse(chars_below(x482, 2), at483, "shorter than 2 characters")?;
                refuse(
                    chars_above(x482, 4096),
                    at483,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x482, at483)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x482)), at483, "not integer")?;
                refuse(below(x482, 1), at483, "below 1")?;
                refuse(above(x482, 32), at483, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x482, at483)?;
            }
            _ => {
                return at483.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_marks(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "agent_start_uptime_us"),
        at,
        "missing field agent_start_uptime_us",
    )?;
    refuse(
        missing(v, "ready_uptime_us"),
        at,
        "missing field ready_uptime_us",
    )?;
    for (k488, x489) in v.as_object().into_iter().flatten() {
        let at490 = &At::Key(at, k488);
        match k488.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x489)), at490, "not integer")?;
                refuse(below(x489, 0), at490, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x489)), at490, "not integer")?;
                refuse(below(x489, 0), at490, "below 0")?;
            }
            _ => {
                return at490.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k491, x492) in v.as_object().into_iter().flatten() {
        let at493 = &At::Key(at, k491);
        match k491.as_str() {
            "kind" => {
                refuse(!(x492.is_string()), at493, "not string")?;
                refuse(
                    !(matches!(x492.as_str(), Some("boot_registered"))),
                    at493,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x492, at493)?;
            }
            "application" => {
                check_template_start(x492, at493)?;
            }
            "mounts" => {
                refuse(!(x492.is_array()), at493, "not array")?;
                refuse(items_above(x492, 64), at493, "more than 64 items")?;
                for (i, x494) in x492.as_array().into_iter().flatten().enumerate() {
                    let at495 = &At::Index(at493, i);
                    check_node_mount_declaration(x494, at495)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x492, at493)?;
            }
            "toolkit_mounts" => {
                refuse(!(x492.is_array()), at493, "not array")?;
                refuse(items_above(x492, 8), at493, "more than 8 items")?;
                for (i, x496) in x492.as_array().into_iter().flatten().enumerate() {
                    let at497 = &At::Index(at493, i);
                    check_node_toolkit_mount(x496, at497)?;
                }
            }
            "export_path" => {
                refuse(!(x492.is_string()), at493, "not string")?;
                refuse(chars_below(x492, 2), at493, "shorter than 2 characters")?;
                refuse(
                    chars_above(x492, 4096),
                    at493,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x492.is_array()), at493, "not array")?;
                refuse(items_above(x492, 16), at493, "more than 16 items")?;
                for (i, x498) in x492.as_array().into_iter().flatten().enumerate() {
                    let at499 = &At::Index(at493, i);
                    refuse(!(x498.is_string()), at499, "not string")?;
                    refuse(chars_below(x498, 2), at499, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x498, 4096),
                        at499,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x492, at493)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x492)), at493, "not integer")?;
                refuse(below(x492, 1), at493, "below 1")?;
                refuse(above(x492, 32), at493, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x492, at493)?;
            }
            _ => {
                return at493.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k500, x501) in v.as_object().into_iter().flatten() {
        let at502 = &At::Key(at, k500);
        match k500.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x501, at502)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x501, at502).is_ok())
                    + usize::from(x501.is_null());
                refuse(
                    matched != 1,
                    at502,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at502.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ended" | "ready"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_cancel_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k503, x504) in v.as_object().into_iter().flatten() {
        let at505 = &At::Key(at, k503);
        match k503.as_str() {
            "instance_uid" => {
                refuse(!(x504.is_string()), at505, "not string")?;
                refuse(!fits(&RE_4, x504), at505, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at505.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_checkpoint_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "parent"), at, "missing field parent")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k506, x507) in v.as_object().into_iter().flatten() {
        let at508 = &At::Key(at, k506);
        match k506.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x507, at508)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x507, at508).is_ok())
                    + usize::from(x507.is_null());
                refuse(
                    matched != 1,
                    at508,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x507, at508)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x507, at508).is_ok())
                    + usize::from(x507.is_null());
                refuse(
                    matched != 1,
                    at508,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x507, at508)?;
            }
            _ => {
                return at508.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_checkpoint_parent_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running" | "stopped" | "indeterminate"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_checkpoint_snapshot_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("not_created" | "created" | "indeterminate")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_class(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    for (k509, x510) in v.as_object().into_iter().flatten() {
        let at511 = &At::Key(at, k509);
        match k509.as_str() {
            "restore_format" => {
                check_restore_format(x510, at511)?;
            }
            "cpu_template" => {
                refuse(!(x510.is_string()), at511, "not string")?;
                refuse(chars_below(x510, 1), at511, "shorter than 1 characters")?;
            }
            _ => {
                return at511.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k512, x513) in v.as_object().into_iter().flatten() {
        let at514 = &At::Key(at, k512);
        match k512.as_str() {
            "mode" => {
                check_condemnation_mode(x513, at514)?;
            }
            "candidates" => {
                refuse(!(x513.is_array()), at514, "not array")?;
                refuse(items_above(x513, 50000), at514, "more than 50000 items")?;
                for (i, x515) in x513.as_array().into_iter().flatten().enumerate() {
                    let at516 = &At::Index(at514, i);
                    check_condemned_object(x515, at516)?;
                }
            }
            _ => {
                return at514.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k517, x518) in v.as_object().into_iter().flatten() {
        let at519 = &At::Key(at, k517);
        match k517.as_str() {
            "instance" => {
                check_node_instance_key(x518, at519)?;
            }
            "claimed" => {
                refuse(!(x518.is_array()), at519, "not array")?;
                refuse(!unique(x518), at519, "items repeat")?;
                for (i, x520) in x518.as_array().into_iter().flatten().enumerate() {
                    let at521 = &At::Index(at519, i);
                    check_origin_object_key(x520, at521)?;
                }
            }
            _ => {
                return at519.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k522, x523) in v.as_object().into_iter().flatten() {
        let at524 = &At::Key(at, k522);
        match k522.as_str() {
            "instance" => {
                check_node_instance_key(x523, at524)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x523)), at524, "not integer")?;
            }
            _ => {
                return at524.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k525, x526) in v.as_object().into_iter().flatten() {
        let at527 = &At::Key(at, k525);
        match k525.as_str() {
            "instances" => {
                refuse(!(x526.is_array()), at527, "not array")?;
                refuse(items_above(x526, 1024), at527, "more than 1024 items")?;
                for (i, x528) in x526.as_array().into_iter().flatten().enumerate() {
                    let at529 = &At::Index(at527, i);
                    check_node_instance_key(x528, at529)?;
                }
            }
            _ => {
                return at527.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "admitted"), at, "missing field admitted")?;
    refuse(
        missing(v, "last_contact_at"),
        at,
        "missing field last_contact_at",
    )?;
    for (k530, x531) in v.as_object().into_iter().flatten() {
        let at532 = &At::Key(at, k530);
        match k530.as_str() {
            "instance" => {
                check_node_instance_key(x531, at532)?;
            }
            "admitted" => {
                refuse(!(x531.is_boolean()), at532, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
            }
            _ => {
                return at532.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k533, x534) in v.as_object().into_iter().flatten() {
        let at535 = &At::Key(at, k533);
        match k533.as_str() {
            "contacts" => {
                refuse(!(x534.is_array()), at535, "not array")?;
                for (i, x536) in x534.as_array().into_iter().flatten().enumerate() {
                    let at537 = &At::Index(at535, i);
                    check_node_contact_state(x536, at537)?;
                }
            }
            _ => {
                return at535.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k538, x539) in v.as_object().into_iter().flatten() {
        let at540 = &At::Key(at, k538);
        match k538.as_str() {
            "cell_id" => {
                refuse(!(x539.is_string()), at540, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x539)), at540, "not integer")?;
                refuse(below(x539, 1), at540, "below 1")?;
            }
            "contacts" => {
                refuse(!(x539.is_array()), at540, "not array")?;
                refuse(items_above(x539, 1024), at540, "more than 1024 items")?;
                for (i, x541) in x539.as_array().into_iter().flatten().enumerate() {
                    let at542 = &At::Index(at540, i);
                    check_node_contact(x541, at542)?;
                }
            }
            _ => {
                return at540.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k543, x544) in v.as_object().into_iter().flatten() {
        let at545 = &At::Key(at, k543);
        match k543.as_str() {
            "not_admitted" => {
                refuse(!(x544.is_array()), at545, "not array")?;
                for (i, x546) in x544.as_array().into_iter().flatten().enumerate() {
                    let at547 = &At::Index(at545, i);
                    check_node_instance_key(x546, at547)?;
                }
            }
            _ => {
                return at545.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cpu_label(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vendor"), at, "missing field vendor")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "model"), at, "missing field model")?;
    refuse(
        missing(v, "current_template"),
        at,
        "missing field current_template",
    )?;
    refuse(
        missing(v, "qualified_templates"),
        at,
        "missing field qualified_templates",
    )?;
    for (k548, x549) in v.as_object().into_iter().flatten() {
        let at550 = &At::Key(at, k548);
        match k548.as_str() {
            "vendor" => {
                refuse(!(x549.is_string()), at550, "not string")?;
            }
            "family" => {
                refuse(!(x549.is_string()), at550, "not string")?;
            }
            "model" => {
                refuse(!(x549.is_string()), at550, "not string")?;
            }
            "meltdown" => {
                refuse(!(x549.is_string()), at550, "not string")?;
                refuse(chars_below(x549, 1), at550, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x549.is_string()), at550, "not string")?;
                refuse(chars_below(x549, 1), at550, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x549.is_array()), at550, "not array")?;
                refuse(items_above(x549, 32), at550, "more than 32 items")?;
                refuse(!unique(x549), at550, "items repeat")?;
                for (i, x551) in x549.as_array().into_iter().flatten().enumerate() {
                    let at552 = &At::Index(at550, i);
                    refuse(!(x551.is_string()), at552, "not string")?;
                    refuse(chars_below(x551, 1), at552, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at550.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_create_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ready" | "rejected"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "workload"), at, "missing field workload")?;
    for (k553, x554) in v.as_object().into_iter().flatten() {
        let at555 = &At::Key(at, k553);
        match k553.as_str() {
            "request_id" => {
                refuse(!(x554.is_string()), at555, "not string")?;
                refuse(!fits(&RE_4, x554), at555, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x554, at555)?;
            }
            "resources" => {
                check_resource_request(x554, at555)?;
            }
            "workload" => {
                check_node_workload(x554, at555)?;
            }
            "not_after" => {
                refuse(!(is_integer(x554)), at555, "not integer")?;
                refuse(below(x554, 0), at555, "below 0")?;
            }
            _ => {
                return at555.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_create_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "boot"), at, "missing field boot")?;
    refuse(missing(v, "timing"), at, "missing field timing")?;
    refuse(missing(v, "served_from"), at, "missing field served_from")?;
    for (k556, x557) in v.as_object().into_iter().flatten() {
        let at558 = &At::Key(at, k556);
        match k556.as_str() {
            "outcome" => {
                check_node_create_outcome(x557, at558)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x557, at558).is_ok())
                    + usize::from(x557.is_null());
                refuse(
                    matched != 1,
                    at558,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x557, at558).is_ok())
                    + usize::from(x557.is_null());
                refuse(
                    matched != 1,
                    at558,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x557, at558).is_ok())
                    + usize::from(x557.is_null());
                refuse(
                    matched != 1,
                    at558,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x557, at558).is_ok())
                    + usize::from(x557.is_null());
                refuse(
                    matched != 1,
                    at558,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x557, at558).is_ok())
                    + usize::from(x557.is_null());
                refuse(
                    matched != 1,
                    at558,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_create_timing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "preflight_us"), at, "missing field preflight_us")?;
    refuse(
        missing(v, "creating_commit_us"),
        at,
        "missing field creating_commit_us",
    )?;
    refuse(missing(v, "validate_us"), at, "missing field validate_us")?;
    refuse(missing(v, "vm_start_us"), at, "missing field vm_start_us")?;
    refuse(
        missing(v, "agent_connect_us"),
        at,
        "missing field agent_connect_us",
    )?;
    refuse(
        missing(v, "agent_handshake_us"),
        at,
        "missing field agent_handshake_us",
    )?;
    refuse(
        missing(v, "fs_device_wait_us"),
        at,
        "missing field fs_device_wait_us",
    )?;
    refuse(
        missing(v, "fs_mount_probe_us"),
        at,
        "missing field fs_mount_probe_us",
    )?;
    refuse(
        missing(v, "agent_ready_us"),
        at,
        "missing field agent_ready_us",
    )?;
    refuse(
        missing(v, "running_commit_us"),
        at,
        "missing field running_commit_us",
    )?;
    refuse(missing(v, "total_us"), at, "missing field total_us")?;
    for (k559, x560) in v.as_object().into_iter().flatten() {
        let at561 = &At::Key(at, k559);
        match k559.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x560)), at561, "not integer")?;
                refuse(below(x560, 0), at561, "below 0")?;
            }
            _ => {
                return at561.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x563, at564)?;
            }
            _ => {
                return at564.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("discarded" | "already_ended" | "stale"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_discard_run_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "instance_uid" => {
                refuse(!(x566.is_string()), at567, "not string")?;
                refuse(!fits(&RE_4, x566), at567, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x566, at567)?;
            }
            "execution_id" => {
                check_execution_id(x566, at567)?;
            }
            _ => {
                return at567.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_effective_network(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "policy_digest"),
        at,
        "missing field policy_digest",
    )?;
    refuse(
        missing(v, "required_capabilities"),
        at,
        "missing field required_capabilities",
    )?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    refuse(missing(v, "inspection"), at, "missing field inspection")?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    refuse(
        missing(v, "binding_revision"),
        at,
        "missing field binding_revision",
    )?;
    for (k568, x569) in v.as_object().into_iter().flatten() {
        let at570 = &At::Key(at, k568);
        match k568.as_str() {
            "egress_mode" => {
                check_egress_mode(x569, at570)?;
            }
            "policy_digest" => {
                refuse(!(x569.is_string()), at570, "not string")?;
                refuse(
                    !fits(&RE_3, x569),
                    at570,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x569.is_array()), at570, "not array")?;
                refuse(!unique(x569), at570, "items repeat")?;
                for (i, x571) in x569.as_array().into_iter().flatten().enumerate() {
                    let at572 = &At::Index(at570, i);
                    check_node_network_requirement(x571, at572)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x569)), at570, "not integer")?;
                refuse(below(x569, 1), at570, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x569, at570)?;
            }
            "policy" => {
                check_network_policy_binding(x569, at570)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x569)), at570, "not integer")?;
                refuse(below(x569, 1), at570, "below 1")?;
            }
            "dns" => {
                check_network_dns(x569, at570)?;
            }
            _ => {
                return at570.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_export(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "toolkit" => {
                check_artifact_id(x574, at575)?;
            }
            "name" => {
                refuse(!(x574.is_string()), at575, "not string")?;
                refuse(
                    !fits(&RE_10, x574),
                    at575,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x574, at575)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 1), at575, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
                refuse(above(x574, 23), at575, "above 23")?;
            }
            "copy" => {
                refuse(!(x574.is_string()), at575, "not string")?;
                refuse(!fits(&RE_4, x574), at575, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at575.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_export_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k576, x577) in v.as_object().into_iter().flatten() {
        let at578 = &At::Key(at, k576);
        match k576.as_str() {
            "tenant_id" => {
                check_tenant_id(x577, at578)?;
            }
            "toolkit" => {
                check_artifact_id(x577, at578)?;
            }
            "name" => {
                refuse(!(x577.is_string()), at578, "not string")?;
                refuse(
                    !fits(&RE_10, x577),
                    at578,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x577, at578)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x577)), at578, "not integer")?;
                refuse(below(x577, 1), at578, "below 1")?;
            }
            "copy" => {
                refuse(!(x577.is_string()), at578, "not string")?;
                refuse(!fits(&RE_4, x577), at578, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at578.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_fork_source_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "fan_out"), at, "missing field fan_out")?;
    refuse(
        missing(v, "child_plan_digest"),
        at,
        "missing field child_plan_digest",
    )?;
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "mutation" => {
                check_node_mutation_request(x580, at581)?;
            }
            "artifact_id" => {
                check_artifact_id(x580, at581)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
                refuse(above(x580, 16), at581, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x580, at581)?;
            }
            "memory_compression" => {
                check_memory_compression(x580, at581)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 100), at581, "below 100")?;
                refuse(above(x580, 600000), at581, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x580.is_boolean()), at581, "not boolean")?;
            }
            _ => {
                return at581.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_fork_source_sealed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "continuation"), at, "missing field continuation")?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x583, at584)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x583, at584)?;
            }
            "execution_id" => {
                check_execution_id(x583, at584)?;
            }
            "continuation" => {
                check_parent_continuation(x583, at584)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x583, at584)?;
            }
            _ => {
                return at584.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 63), at, "longer than 63 characters")?;
    refuse(
        !fits(&RE_11, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_node_image_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_node_inbound_hold_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(missing(v, "ceiling_secs"), at, "missing field ceiling_secs")?;
    for (k585, x586) in v.as_object().into_iter().flatten() {
        let at587 = &At::Key(at, k585);
        match k585.as_str() {
            "migration_id" => {
                check_operation_id(x586, at587)?;
            }
            "template_ref" => {
                refuse(!(x586.is_string()), at587, "not string")?;
                refuse(chars_below(x586, 1), at587, "shorter than 1 characters")?;
                refuse(chars_above(x586, 256), at587, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x586, at587)?;
            }
            "egress_mode" => {
                check_egress_mode(x586, at587)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x586)), at587, "not integer")?;
                refuse(below(x586, 1), at587, "below 1")?;
                refuse(above(x586, 86400), at587, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x586.is_object()), at587, "not object")?;
                for (k588, x589) in x586.as_object().into_iter().flatten() {
                    let at590 = &At::Key(at587, k588);
                    refuse(!(is_integer(x589)), at590, "not integer")?;
                    refuse(below(x589, 1), at590, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x586.is_array()), at587, "not array")?;
                refuse(items_above(x586, 24), at587, "more than 24 items")?;
                for (i, x591) in x586.as_array().into_iter().flatten().enumerate() {
                    let at592 = &At::Index(at587, i);
                    check_pushed_toolkit(x591, at592)?;
                }
            }
            _ => {
                return at587.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k593, x594) in v.as_object().into_iter().flatten() {
        let at595 = &At::Key(at, k593);
        match k593.as_str() {
            "migration_id" => {
                check_operation_id(x594, at595)?;
            }
            "held_before" => {
                refuse(!(x594.is_boolean()), at595, "not boolean")?;
            }
            _ => {
                return at595.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k596, x597) in v.as_object().into_iter().flatten() {
        let at598 = &At::Key(at, k596);
        match k596.as_str() {
            "migration_id" => {
                check_operation_id(x597, at598)?;
            }
            _ => {
                return at598.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k599, x600) in v.as_object().into_iter().flatten() {
        let at601 = &At::Key(at, k599);
        match k599.as_str() {
            "released" => {
                refuse(!(x600.is_boolean()), at601, "not boolean")?;
            }
            _ => {
                return at601.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k602, x603) in v.as_object().into_iter().flatten() {
        let at604 = &At::Key(at, k602);
        match k602.as_str() {
            "node_id" => {
                check_node_id(x603, at604)?;
            }
            "instance_uid" => {
                check_instance_uid(x603, at604)?;
            }
            _ => {
                return at604.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k605, x606) in v.as_object().into_iter().flatten() {
        let at607 = &At::Key(at, k605);
        match k605.as_str() {
            "mutation" => {
                check_node_mutation_request(x606, at607)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x606, at607).is_ok())
                    + usize::from(x606.is_null());
                refuse(
                    matched != 1,
                    at607,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at607.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x609, at610)?;
            }
            "capture" => {
                check_node_live_fs_capture(x609, at610)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 1), at610, "below 1")?;
                refuse(above(x609, 600000), at610, "above 600000")?;
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs_capture(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("no_capture" | "detach_on_pause" | "remount_on_resume")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_live_fs_delivery(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("nfs"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_materialize_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ready" | "rejected" | "indeterminate"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_materialize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "slot"), at, "missing field slot")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "virt"), at, "missing field virt")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k611, x612) in v.as_object().into_iter().flatten() {
        let at613 = &At::Key(at, k611);
        match k611.as_str() {
            "request_id" => {
                refuse(!(x612.is_string()), at613, "not string")?;
                refuse(!fits(&RE_4, x612), at613, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x612, at613)?;
            }
            "operation_id" => {
                check_operation_id(x612, at613)?;
            }
            "operation_digest" => {
                check_manifest_digest(x612, at613)?;
            }
            "slot" => {
                refuse(!(is_integer(x612)), at613, "not integer")?;
                refuse(below(x612, 0), at613, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x612, at613)?;
            }
            "tenant_id" => {
                check_tenant_id(x612, at613)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x612, at613)?;
            }
            "virt" => {
                check_tenant_virt(x612, at613)?;
            }
            "resources" => {
                check_resource_request(x612, at613)?;
            }
            "class" => {
                check_sandbox_class(x612, at613)?;
            }
            "limits" => {
                check_sandbox_limits(x612, at613)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x612, at613)?;
            }
            "network" => {
                check_node_network_input(x612, at613)?;
            }
            "labels" => {
                refuse(!(x612.is_object()), at613, "not object")?;
                for (k614, x615) in x612.as_object().into_iter().flatten() {
                    let at616 = &At::Key(at613, k614);
                    refuse(!(x615.is_string()), at616, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x612, at613)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x612, at613)?;
            }
            "archive_target" => {
                check_archive_target(x612, at613)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x612, at613)?;
            }
            _ => {
                return at613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_materialize_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "slot"), at, "missing field slot")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x618, at619)?;
            }
            "slot" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
                refuse(below(x618, 0), at619, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x618, at619).is_ok())
                    + usize::from(x618.is_null());
                refuse(
                    matched != 1,
                    at619,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x618, at619).is_ok())
                    + usize::from(x618.is_null());
                refuse(
                    matched != 1,
                    at619,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at619.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_access(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("read_only" | "exclusive" | "shared_write"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_cache_lookups(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("all" | "positive"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_cache_preset(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("immutable_long_ttl" | "exclusive_writeback" | "shared_conservative")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_dax(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    for (k620, x621) in v.as_object().into_iter().flatten() {
        let at622 = &At::Key(at, k620);
        match k620.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x621, at622)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x621)), at622, "not integer")?;
                refuse(below(x621, 2), at622, "below 2")?;
                refuse(above(x621, 1048576), at622, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x621.is_boolean()), at622, "not boolean")?;
            }
            _ => {
                return at622.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_dax_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("disabled" | "window"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_declaration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "guest_path"), at, "missing field guest_path")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "snapshot_policy"),
        at,
        "missing field snapshot_policy",
    )?;
    for (k623, x624) in v.as_object().into_iter().flatten() {
        let at625 = &At::Key(at, k623);
        match k623.as_str() {
            "name" => {
                refuse(!(x624.is_string()), at625, "not string")?;
                refuse(chars_above(x624, 32), at625, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x624),
                    at625,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x624.is_string()), at625, "not string")?;
                refuse(chars_below(x624, 2), at625, "shorter than 2 characters")?;
                refuse(
                    chars_above(x624, 4096),
                    at625,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x624, at625)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x624, at625)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x624, at625)?;
            }
            "cache" => {
                refuse(!(x624.is_boolean()), at625, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 1), at625, "below 1")?;
                refuse(above(x624, 3600), at625, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x624, at625)?;
            }
            _ => {
                return at625.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_device_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "dax"), at, "missing field dax")?;
    refuse(missing(v, "cache"), at, "missing field cache")?;
    refuse(
        missing(v, "request_queues"),
        at,
        "missing field request_queues",
    )?;
    refuse(missing(v, "queue_size"), at, "missing field queue_size")?;
    for (k626, x627) in v.as_object().into_iter().flatten() {
        let at628 = &At::Key(at, k626);
        match k626.as_str() {
            "dax" => {
                check_node_mount_dax(x627, at628)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x627, at628)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x627)), at628, "not integer")?;
                refuse(below(x627, 1), at628, "below 1")?;
                refuse(above(x627, 64), at628, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x627)), at628, "not integer")?;
                refuse(below(x627, 1), at628, "below 1")?;
                refuse(above(x627, 32768), at628, "above 32768")?;
            }
            _ => {
                return at628.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_ephemeral_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ext4" | "xfs"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_snapshot_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("excluded" | "read_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mount_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k629, x630) in v.as_object().into_iter().flatten() {
        let at631 = &At::Key(at, k629);
        match k629.as_str() {
            "kind" => {
                check_node_mount_source_kind(x630, at631)?;
            }
            "path" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(chars_below(x630, 1), at631, "shorter than 1 characters")?;
                refuse(
                    chars_above(x630, 4096),
                    at631,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(chars_below(x630, 1), at631, "shorter than 1 characters")?;
                refuse(chars_above(x630, 107), at631, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(chars_below(x630, 1), at631, "shorter than 1 characters")?;
                refuse(chars_above(x630, 512), at631, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(chars_above(x630, 64), at631, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x630),
                    at631,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(chars_below(x630, 1), at631, "shorter than 1 characters")?;
                refuse(chars_above(x630, 256), at631, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x630.is_object()), at631, "not object")?;
                for (k632, x633) in x630.as_object().into_iter().flatten() {
                    let at634 = &At::Key(at631, k632);
                    refuse(!(x633.is_string()), at634, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x630)), at631, "not integer")?;
                refuse(below(x630, 1), at631, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x630, at631)?;
            }
            "owner" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(
                    !fits(&RE_14, x630),
                    at631,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x630)), at631, "not integer")?;
                refuse(below(x630, 0), at631, "below 0")?;
                refuse(above(x630, 4095), at631, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x630, at631)?;
            }
            "subpath" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(chars_below(x630, 1), at631, "shorter than 1 characters")?;
                refuse(chars_above(x630, 512), at631, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x630.is_string()), at631, "not string")?;
                refuse(
                    !fits(&RE_9, x630),
                    at631,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at631.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_mount_source_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("host_directory" | "external_socket" | "ephemeral" | "in_band" | "provider")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_mutation_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k635, x636) in v.as_object().into_iter().flatten() {
        let at637 = &At::Key(at, k635);
        match k635.as_str() {
            "request_id" => {
                refuse(!(x636.is_string()), at637, "not string")?;
                refuse(!fits(&RE_4, x636), at637, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x636, at637)?;
            }
            "operation_digest" => {
                check_manifest_digest(x636, at637)?;
            }
            "tenant_id" => {
                check_tenant_id(x636, at637)?;
            }
            _ => {
                return at637.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_authority(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "mandatory_epoch"),
        at,
        "missing field mandatory_epoch",
    )?;
    for (k638, x639) in v.as_object().into_iter().flatten() {
        let at640 = &At::Key(at, k638);
        match k638.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x639, at640)?;
            }
            _ => {
                return at640.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_input(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "egress_mode"), at, "missing field egress_mode")?;
    refuse(
        missing(v, "required_capabilities"),
        at,
        "missing field required_capabilities",
    )?;
    refuse(
        missing(v, "adapter_profile_version"),
        at,
        "missing field adapter_profile_version",
    )?;
    refuse(missing(v, "inspection"), at, "missing field inspection")?;
    refuse(missing(v, "policy"), at, "missing field policy")?;
    for (k641, x642) in v.as_object().into_iter().flatten() {
        let at643 = &At::Key(at, k641);
        match k641.as_str() {
            "egress_mode" => {
                check_egress_mode(x642, at643)?;
            }
            "required_capabilities" => {
                refuse(!(x642.is_array()), at643, "not array")?;
                refuse(!unique(x642), at643, "items repeat")?;
                for (i, x644) in x642.as_array().into_iter().flatten().enumerate() {
                    let at645 = &At::Index(at643, i);
                    check_node_network_requirement(x644, at645)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x642)), at643, "not integer")?;
                refuse(below(x642, 1), at643, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x642, at643)?;
            }
            "policy" => {
                check_network_policy_binding(x642, at643)?;
            }
            "inline" => {
                check_network_policy_document(x642, at643)?;
            }
            "dns" => {
                check_network_dns(x642, at643)?;
            }
            _ => {
                return at643.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k646, x647) in v.as_object().into_iter().flatten() {
        let at648 = &At::Key(at, k646);
        match k646.as_str() {
            "tenant_id" => {
                check_tenant_id(x647, at648)?;
            }
            "required" => {
                refuse(!(x647.is_array()), at648, "not array")?;
                refuse(items_above(x647, 16), at648, "more than 16 items")?;
                refuse(!unique(x647), at648, "items repeat")?;
                for (i, x649) in x647.as_array().into_iter().flatten().enumerate() {
                    let at650 = &At::Index(at648, i);
                    check_network_policy_reference(x649, at650)?;
                }
            }
            _ => {
                return at648.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_sync_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "catalog"), at, "missing field catalog")?;
    refuse(
        missing(v, "mandatory_epoch"),
        at,
        "missing field mandatory_epoch",
    )?;
    refuse(missing(v, "revoked"), at, "missing field revoked")?;
    for (k651, x652) in v.as_object().into_iter().flatten() {
        let at653 = &At::Key(at, k651);
        match k651.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x652, at653)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x652)), at653, "not integer")?;
                refuse(below(x652, 0), at653, "below 0")?;
            }
            "revoked" => {
                refuse(!(x652.is_boolean()), at653, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x652, at653)?;
            }
            _ => {
                return at653.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_requirement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "egress_connect_v4"
                    | "egress_connect_v6"
                    | "nat64"
                    | "dns"
                    | "native_ipv4"
                    | "native_ipv6"
                    | "native_udp"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_notice(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notice_id"), at, "missing field notice_id")?;
    refuse(missing(v, "notice"), at, "missing field notice")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k654, x655) in v.as_object().into_iter().flatten() {
        let at656 = &At::Key(at, k654);
        match k654.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x655)), at656, "not integer")?;
                refuse(below(x655, 1), at656, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x655, at656)?;
            }
            "created_at" => {
                refuse(!(is_integer(x655)), at656, "not integer")?;
            }
            _ => {
                return at656.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k657, x658) in v.as_object().into_iter().flatten() {
        let at659 = &At::Key(at, k657);
        match k657.as_str() {
            "notices" => {
                refuse(!(x658.is_array()), at659, "not array")?;
                refuse(items_below(x658, 1), at659, "fewer than 1 items")?;
                refuse(items_above(x658, 1024), at659, "more than 1024 items")?;
                for (i, x660) in x658.as_array().into_iter().flatten().enumerate() {
                    let at661 = &At::Index(at659, i);
                    check_node_notice_request(x660, at661)?;
                }
            }
            _ => {
                return at659.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("release_kept_copy" | "cancel_fork_child"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_notice_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k662, x663) in v.as_object().into_iter().flatten() {
        let at664 = &At::Key(at, k662);
        match k662.as_str() {
            "notices" => {
                refuse(!(x663.is_array()), at664, "not array")?;
                for (i, x665) in x663.as_array().into_iter().flatten().enumerate() {
                    let at666 = &At::Index(at664, i);
                    check_node_notice(x665, at666)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x663) || x663.is_null()),
                    at664,
                    "not integer or null",
                )?;
                refuse(below(x663, 0), at664, "below 0")?;
            }
            _ => {
                return at664.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_node_notice_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "subject"), at, "missing field subject")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k667, x668) in v.as_object().into_iter().flatten() {
        let at669 = &At::Key(at, k667);
        match k667.as_str() {
            "kind" => {
                check_node_notice_kind(x668, at669)?;
            }
            "subject" => {
                refuse(!(x668.is_string()), at669, "not string")?;
                refuse(chars_below(x668, 1), at669, "shorter than 1 characters")?;
                refuse(chars_above(x668, 128), at669, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x668, at669)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x668, at669).is_ok())
                    + usize::from(x668.is_null());
                refuse(
                    matched != 1,
                    at669,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x668, at669)?;
            }
            _ => {
                return at669.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_object_copy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k670, x671) in v.as_object().into_iter().flatten() {
        let at672 = &At::Key(at, k670);
        match k670.as_str() {
            "name" => {
                check_node_image_digest(x671, at672)?;
            }
            "copy" => {
                check_copy_id(x671, at672)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x671)), at672, "not integer")?;
                refuse(below(x671, 1), at672, "below 1")?;
            }
            _ => {
                return at672.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_object_verification(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(missing(v, "deadline_at"), at, "missing field deadline_at")?;
    for (k673, x674) in v.as_object().into_iter().flatten() {
        let at675 = &At::Key(at, k673);
        match k673.as_str() {
            "origin" => {
                check_origin_id(x674, at675)?;
            }
            "objects" => {
                refuse(!(x674.is_array()), at675, "not array")?;
                refuse(items_below(x674, 1), at675, "fewer than 1 items")?;
                refuse(items_above(x674, 64), at675, "more than 64 items")?;
                for (i, x676) in x674.as_array().into_iter().flatten().enumerate() {
                    let at677 = &At::Index(at675, i);
                    check_node_object_copy(x676, at677)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x674)), at675, "not integer")?;
            }
            _ => {
                return at675.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k678, x679) in v.as_object().into_iter().flatten() {
        let at680 = &At::Key(at, k678);
        match k678.as_str() {
            "verified" => {
                refuse(!(x679.is_array()), at680, "not array")?;
                refuse(items_above(x679, 64), at680, "more than 64 items")?;
                for (i, x681) in x679.as_array().into_iter().flatten().enumerate() {
                    let at682 = &At::Index(at680, i);
                    check_node_image_digest(x681, at682)?;
                }
            }
            _ => {
                return at680.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_operation_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "disposition_url"),
        at,
        "missing field disposition_url",
    )?;
    refuse(
        missing(v, "current_phase"),
        at,
        "missing field current_phase",
    )?;
    for (k683, x684) in v.as_object().into_iter().flatten() {
        let at685 = &At::Key(at, k683);
        match k683.as_str() {
            "operation_id" => {
                check_operation_id(x684, at685)?;
            }
            "disposition_url" => {
                refuse(!(x684.is_string()), at685, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x684, at685)?;
            }
            _ => {
                return at685.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_operation_disposition(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "disposition"), at, "missing field disposition")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "pause_sealed"), at, "missing field pause_sealed")?;
    refuse(
        missing(v, "fork_source_sealed"),
        at,
        "missing field fork_source_sealed",
    )?;
    refuse(
        missing(v, "checkpoint_failure"),
        at,
        "missing field checkpoint_failure",
    )?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(
        missing(v, "template_published"),
        at,
        "missing field template_published",
    )?;
    for (k686, x687) in v.as_object().into_iter().flatten() {
        let at688 = &At::Key(at, k686);
        match k686.as_str() {
            "operation_id" => {
                check_operation_id(x687, at688)?;
            }
            "disposition" => {
                check_disposition(x687, at688)?;
            }
            "phase" => {
                check_node_operation_phase(x687, at688)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x687, at688).is_ok())
                    + usize::from(x687.is_null());
                refuse(
                    matched != 1,
                    at688,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x687, at688).is_ok())
                    + usize::from(x687.is_null());
                refuse(
                    matched != 1,
                    at688,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x687, at688).is_ok())
                    + usize::from(x687.is_null());
                refuse(
                    matched != 1,
                    at688,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x687, at688).is_ok())
                    + usize::from(x687.is_null());
                refuse(
                    matched != 1,
                    at688,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x687, at688).is_ok())
                    + usize::from(x687.is_null());
                refuse(
                    matched != 1,
                    at688,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x687, at688).is_ok())
                    + usize::from(x687.is_null());
                refuse(
                    matched != 1,
                    at688,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x687)), at688, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x687, at688).is_ok())
                    + usize::from(x687.is_null());
                refuse(
                    matched != 1,
                    at688,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at688.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_operation_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("prepared" | "checkpointing" | "sealed" | "restoring" | "applied" | "failed")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_pause_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "retention"), at, "missing field retention")?;
    for (k689, x690) in v.as_object().into_iter().flatten() {
        let at691 = &At::Key(at, k689);
        match k689.as_str() {
            "mutation" => {
                check_node_mutation_request(x690, at691)?;
            }
            "kind" => {
                check_pause_kind(x690, at691)?;
            }
            "retention" => {
                check_pause_retention(x690, at691)?;
            }
            "reuse" => {
                check_snapshot_reuse(x690, at691)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x690)), at691, "not integer")?;
                refuse(below(x690, 1), at691, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x690, at691)?;
            }
            "memory_compression" => {
                check_memory_compression(x690, at691)?;
            }
            "handoff" => {
                check_handoff_plan(x690, at691)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x690)), at691, "not integer")?;
                refuse(below(x690, 100), at691, "below 100")?;
                refuse(above(x690, 600000), at691, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x690.is_boolean()), at691, "not boolean")?;
            }
            _ => {
                return at691.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_pause_sealed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "source_execution_id"),
        at,
        "missing field source_execution_id",
    )?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k692, x693) in v.as_object().into_iter().flatten() {
        let at694 = &At::Key(at, k692);
        match k692.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x693, at694)?;
            }
            "source_execution_id" => {
                check_execution_id(x693, at694)?;
            }
            "tenancy" => {
                check_tenancy(x693, at694)?;
            }
            "state" => {
                refuse(!(x693.is_string()), at694, "not string")?;
                refuse(
                    !(matches!(x693.as_str(), Some("paused_local_ready"))),
                    at694,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x693, at694)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x693, at694)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x693)), at694, "not integer")?;
            }
            _ => {
                return at694.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_peer_endpoint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "endpoint_id"), at, "missing field endpoint_id")?;
    refuse(
        missing(v, "direct_addresses"),
        at,
        "missing field direct_addresses",
    )?;
    for (k695, x696) in v.as_object().into_iter().flatten() {
        let at697 = &At::Key(at, k695);
        match k695.as_str() {
            "endpoint_id" => {
                refuse(!(x696.is_string()), at697, "not string")?;
                refuse(!fits(&RE_1, x696), at697, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x696.is_array()), at697, "not array")?;
                refuse(items_above(x696, 32), at697, "more than 32 items")?;
                for (i, x698) in x696.as_array().into_iter().flatten().enumerate() {
                    let at699 = &At::Index(at697, i);
                    refuse(!(x698.is_string()), at699, "not string")?;
                    refuse(chars_below(x698, 1), at699, "shorter than 1 characters")?;
                    refuse(chars_above(x698, 256), at699, "longer than 256 characters")?;
                }
            }
            _ => {
                return at697.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k700, x701) in v.as_object().into_iter().flatten() {
        let at702 = &At::Key(at, k700);
        match k700.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x701)), at702, "not integer")?;
            }
            "outcome" => {
                refuse(!(x701.is_string()), at702, "not string")?;
                refuse(
                    !(matches!(x701.as_str(), Some("unreachable"))),
                    at702,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at702.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k703, x704) in v.as_object().into_iter().flatten() {
        let at705 = &At::Key(at, k703);
        match k703.as_str() {
            "class" => {
                check_node_publication_failure_class(x704, at705)?;
            }
            "reason" => {
                refuse(!(x704.is_string()), at705, "not string")?;
            }
            _ => {
                return at705.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure_class(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("retryable" | "blocked" | "terminal"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_publication_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "local_checkpoint_sealed"
                    | "encoding"
                    | "encoded"
                    | "uploading"
                    | "published"
                    | "failed"
                    | "cancelled"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_publication_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k706, x707) in v.as_object().into_iter().flatten() {
        let at708 = &At::Key(at, k706);
        match k706.as_str() {
            "operation_id" => {
                check_operation_id(x707, at708)?;
            }
            "fence" => {
                refuse(!(is_integer(x707)), at708, "not integer")?;
                refuse(below(x707, 0), at708, "below 0")?;
            }
            "stale" => {
                refuse(!(x707.is_array()), at708, "not array")?;
                refuse(items_above(x707, 4096), at708, "more than 4096 items")?;
                for (i, x709) in x707.as_array().into_iter().flatten().enumerate() {
                    let at710 = &At::Index(at708, i);
                    check_origin_object_name(x709, at710)?;
                }
            }
            _ => {
                return at708.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(
        missing(v, "durable_location"),
        at,
        "missing field durable_location",
    )?;
    refuse(missing(v, "memory_chain"), at, "missing field memory_chain")?;
    refuse(missing(v, "rootfs_chain"), at, "missing field rootfs_chain")?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "object_count"), at, "missing field object_count")?;
    refuse(missing(v, "failure"), at, "missing field failure")?;
    for (k711, x712) in v.as_object().into_iter().flatten() {
        let at713 = &At::Key(at, k711);
        match k711.as_str() {
            "artifact_id" => {
                check_artifact_id(x712, at713)?;
            }
            "operation_id" => {
                check_operation_id(x712, at713)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x712)), at713, "not integer")?;
                refuse(below(x712, 0), at713, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x712, at713)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x712) || x712.is_null()),
                    at713,
                    "not integer or null",
                )?;
                refuse(below(x712, 1), at713, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x712) || x712.is_null()),
                    at713,
                    "not integer or null",
                )?;
                refuse(below(x712, 1), at713, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x712) || x712.is_null()),
                    at713,
                    "not integer or null",
                )?;
                refuse(below(x712, 1), at713, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x712.is_string() || x712.is_null()),
                    at713,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x712.is_array()), at713, "not array")?;
                refuse(items_above(x712, 4096), at713, "more than 4096 items")?;
                for (i, x714) in x712.as_array().into_iter().flatten().enumerate() {
                    let at715 = &At::Index(at713, i);
                    check_object_copy_ref(x714, at715)?;
                }
            }
            "object_digests" => {
                refuse(!(x712.is_array()), at713, "not array")?;
                refuse(!unique(x712), at713, "items repeat")?;
                for (i, x716) in x712.as_array().into_iter().flatten().enumerate() {
                    let at717 = &At::Index(at713, i);
                    check_origin_object_name(x716, at717)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x712) || x712.is_null()),
                    at713,
                    "not integer or null",
                )?;
                refuse(below(x712, 1), at713, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x712, at713)?;
            }
            _ => {
                return at713.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publish_startup(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "snapshot_artifact_id"),
        at,
        "missing field snapshot_artifact_id",
    )?;
    refuse(
        missing(v, "version_artifact_id"),
        at,
        "missing field version_artifact_id",
    )?;
    refuse(missing(v, "snapshot_of"), at, "missing field snapshot_of")?;
    for (k718, x719) in v.as_object().into_iter().flatten() {
        let at720 = &At::Key(at, k718);
        match k718.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x719, at720)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x719, at720)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x719, at720)?;
            }
            "start" => {
                check_template_start(x719, at720)?;
            }
            "memory_compression" => {
                check_memory_compression(x719, at720)?;
            }
            "tools" => {
                check_template_tools(x719, at720)?;
            }
            _ => {
                return at720.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_record_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_node_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "node_tag"), at, "missing field node_tag")?;
    refuse(
        missing(v, "control_address"),
        at,
        "missing field control_address",
    )?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    refuse(missing(v, "fact_address"), at, "missing field fact_address")?;
    refuse(missing(v, "admitted"), at, "missing field admitted")?;
    refuse(
        missing(v, "beat_interval_secs"),
        at,
        "missing field beat_interval_secs",
    )?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(missing(v, "catalog"), at, "missing field catalog")?;
    refuse(missing(v, "capabilities"), at, "missing field capabilities")?;
    refuse(missing(v, "allocatable"), at, "missing field allocatable")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "cpu"), at, "missing field cpu")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k721, x722) in v.as_object().into_iter().flatten() {
        let at723 = &At::Key(at, k721);
        match k721.as_str() {
            "instance" => {
                check_node_instance_key(x722, at723)?;
            }
            "node_tag" => {
                check_node_tag(x722, at723)?;
            }
            "control_address" => {
                refuse(!(x722.is_string()), at723, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x722.is_string()), at723, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x722, at723).is_ok())
                    + usize::from(x722.is_null());
                refuse(
                    matched != 1,
                    at723,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x722.is_boolean()), at723, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x722)), at723, "not integer")?;
                refuse(below(x722, 1), at723, "below 1")?;
                refuse(above(x722, 300), at723, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x722)), at723, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x722, at723)?;
            }
            "capabilities" => {
                refuse(!(x722.is_array()), at723, "not array")?;
                refuse(!unique(x722), at723, "items repeat")?;
                for (i, x724) in x722.as_array().into_iter().flatten().enumerate() {
                    let at725 = &At::Index(at723, i);
                    refuse(!(x724.is_string()), at725, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x722, at723)?;
            }
            "network" => {
                check_network_capability(x722, at723)?;
            }
            "cpu" => {
                check_node_cpu_label(x722, at723)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x722, at723).is_ok())
                    + usize::from(x722.is_null());
                refuse(
                    matched != 1,
                    at723,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x722, at723)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x722, at723)?;
            }
            "peer" => {
                check_node_peer_endpoint(x722, at723)?;
            }
            _ => {
                return at723.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registration_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "view_epoch"), at, "missing field view_epoch")?;
    refuse(
        missing(v, "condemnations"),
        at,
        "missing field condemnations",
    )?;
    for (k726, x727) in v.as_object().into_iter().flatten() {
        let at728 = &At::Key(at, k726);
        match k726.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x727)), at728, "not integer")?;
                refuse(below(x727, 0), at728, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x727.is_array()), at728, "not array")?;
                for (i, x729) in x727.as_array().into_iter().flatten().enumerate() {
                    let at730 = &At::Index(at728, i);
                    check_condemnation(x729, at730)?;
                }
            }
            _ => {
                return at728.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registration_request_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_node_registration_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "node_tag"), at, "missing field node_tag")?;
    refuse(
        missing(v, "control_address"),
        at,
        "missing field control_address",
    )?;
    refuse(
        missing(v, "data_plane_address"),
        at,
        "missing field data_plane_address",
    )?;
    refuse(missing(v, "fact_address"), at, "missing field fact_address")?;
    refuse(
        missing(v, "beat_interval_secs"),
        at,
        "missing field beat_interval_secs",
    )?;
    refuse(missing(v, "sent_at"), at, "missing field sent_at")?;
    refuse(missing(v, "catalog"), at, "missing field catalog")?;
    refuse(missing(v, "capabilities"), at, "missing field capabilities")?;
    refuse(missing(v, "allocatable"), at, "missing field allocatable")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "cpu"), at, "missing field cpu")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "instance" => {
                check_node_instance_key(x732, at733)?;
            }
            "node_tag" => {
                check_node_tag(x732, at733)?;
            }
            "control_address" => {
                refuse(!(x732.is_string()), at733, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x732.is_string()), at733, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x732, at733).is_ok())
                    + usize::from(x732.is_null());
                refuse(
                    matched != 1,
                    at733,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
                refuse(below(x732, 1), at733, "below 1")?;
                refuse(above(x732, 300), at733, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x732, at733)?;
            }
            "capabilities" => {
                refuse(!(x732.is_array()), at733, "not array")?;
                refuse(!unique(x732), at733, "items repeat")?;
                for (i, x734) in x732.as_array().into_iter().flatten().enumerate() {
                    let at735 = &At::Index(at733, i);
                    refuse(!(x734.is_string()), at735, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x732, at733)?;
            }
            "network" => {
                check_network_capability(x732, at733)?;
            }
            "cpu" => {
                check_node_cpu_label(x732, at733)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x732, at733).is_ok())
                    + usize::from(x732.is_null());
                refuse(
                    matched != 1,
                    at733,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x732, at733)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x732, at733)?;
            }
            "peer" => {
                check_node_peer_endpoint(x732, at733)?;
            }
            _ => {
                return at733.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_registry_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k736, x737) in v.as_object().into_iter().flatten() {
        let at738 = &At::Key(at, k736);
        match k736.as_str() {
            "epoch" => {
                check_feed_epoch(x737, at738)?;
            }
            "revision" => {
                refuse(!(is_integer(x737)), at738, "not integer")?;
                refuse(below(x737, 0), at738, "below 0")?;
            }
            "nodes" => {
                refuse(!(x737.is_array()), at738, "not array")?;
                for (i, x739) in x737.as_array().into_iter().flatten().enumerate() {
                    let at740 = &At::Index(at738, i);
                    check_node_record(x739, at740)?;
                }
            }
            _ => {
                return at738.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resize_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    for (k741, x742) in v.as_object().into_iter().flatten() {
        let at743 = &At::Key(at, k741);
        match k741.as_str() {
            "mutation" => {
                check_node_mutation_request(x742, at743)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x742)), at743, "not integer")?;
                refuse(below(x742, 1), at743, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x742)), at743, "not integer")?;
                refuse(below(x742, 1), at743, "below 1")?;
                refuse(above(x742, 32), at743, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x742)), at743, "not integer")?;
                refuse(below(x742, 1), at743, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x742, at743)?;
            }
            _ => {
                return at743.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k744, x745) in v.as_object().into_iter().flatten() {
        let at746 = &At::Key(at, k744);
        refuse(!(is_integer(x745)), at746, "not integer")?;
        refuse(below(x745, 0), at746, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k747, x748) in v.as_object().into_iter().flatten() {
        let at749 = &At::Key(at, k747);
        match k747.as_str() {
            "revision" => {
                refuse(!(is_integer(x748)), at749, "not integer")?;
                refuse(below(x748, 1), at749, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x748.is_array()), at749, "not array")?;
                for (i, x750) in x748.as_array().into_iter().flatten().enumerate() {
                    let at751 = &At::Index(at749, i);
                    refuse(!(x750.is_string()), at751, "not string")?;
                }
            }
            _ => {
                return at749.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restart_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "run"), at, "missing field run")?;
    refuse(missing(v, "restart"), at, "missing field restart")?;
    for (k752, x753) in v.as_object().into_iter().flatten() {
        let at754 = &At::Key(at, k752);
        match k752.as_str() {
            "mutation" => {
                check_node_mutation_request(x753, at754)?;
            }
            "expected_instance" => {
                check_node_instance_key(x753, at754)?;
            }
            "run" => {
                check_node_run_fence(x753, at754)?;
            }
            "restart" => {
                check_restart_application_request(x753, at754)?;
            }
            _ => {
                return at754.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k755, x756) in v.as_object().into_iter().flatten() {
        let at757 = &At::Key(at, k755);
        match k755.as_str() {
            "tenancy" => {
                check_tenancy(x756, at757)?;
            }
            "operation_id" => {
                check_operation_id(x756, at757)?;
            }
            _ => {
                return at757.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k758, x759) in v.as_object().into_iter().flatten() {
        let at760 = &At::Key(at, k758);
        match k758.as_str() {
            "tenancy" => {
                check_tenancy(x759, at760)?;
            }
            "operation_id" => {
                check_operation_id(x759, at760)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x759)), at760, "not integer")?;
            }
            _ => {
                return at760.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k761, x762) in v.as_object().into_iter().flatten() {
        let at763 = &At::Key(at, k761);
        match k761.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x762, at763)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x762, at763).is_ok())
                    + usize::from(x762.is_null());
                refuse(
                    matched != 1,
                    at763,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at763.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("restoring" | "running" | "failed" | "fenced")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_restore_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "virt"), at, "missing field virt")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "lease_expires_at"),
        at,
        "missing field lease_expires_at",
    )?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(
        missing(v, "network_authority"),
        at,
        "missing field network_authority",
    )?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "restart_application" => {
                refuse(!(x765.is_boolean()), at766, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x765.is_string()), at766, "not string")?;
                refuse(!fits(&RE_4, x765), at766, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x765, at766)?;
            }
            "operation_digest" => {
                check_manifest_digest(x765, at766)?;
            }
            "tenant_id" => {
                check_tenant_id(x765, at766)?;
            }
            "tenancy" => {
                check_tenancy(x765, at766)?;
            }
            "instance_uid" => {
                refuse(!(x765.is_string()), at766, "not string")?;
                refuse(!fits(&RE_4, x765), at766, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x765, at766)?;
            }
            "resume_mode" => {
                check_resume_mode(x765, at766)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x765, at766)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x765, at766)?;
            }
            "virt" => {
                check_tenant_virt(x765, at766)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x765, at766)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x765, at766)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 0), at766, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x765, at766)?;
            }
            "archive_target" => {
                check_archive_target(x765, at766)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x765, at766)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x765, at766)?;
            }
            "expiry" => {
                check_restore_expiry(x765, at766)?;
            }
            "activation" => {
                check_restore_activation(x765, at766)?;
            }
            _ => {
                return at766.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_snapshot_configured(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k767, x768) in v.as_object().into_iter().flatten() {
        let at769 = &At::Key(at, k767);
        match k767.as_str() {
            "kind" => {
                refuse(!(x768.is_string()), at769, "not string")?;
                refuse(
                    !(matches!(x768.as_str(), Some("restore_snapshot_configured"))),
                    at769,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x768.is_string()), at769, "not string")?;
                refuse(chars_below(x768, 1), at769, "shorter than 1 characters")?;
                refuse(chars_above(x768, 256), at769, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x768, at769)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x768, at769)?;
            }
            "mounts" => {
                refuse(!(x768.is_array()), at769, "not array")?;
                refuse(items_above(x768, 64), at769, "more than 64 items")?;
                for (i, x770) in x768.as_array().into_iter().flatten().enumerate() {
                    let at771 = &At::Index(at769, i);
                    check_node_mount_declaration(x770, at771)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x768, at769)?;
            }
            _ => {
                return at769.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_snapshot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k772, x773) in v.as_object().into_iter().flatten() {
        let at774 = &At::Key(at, k772);
        match k772.as_str() {
            "kind" => {
                refuse(!(x773.is_string()), at774, "not string")?;
                refuse(
                    !(matches!(x773.as_str(), Some("restore_snapshot_registered"))),
                    at774,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x773, at774)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x773, at774)?;
            }
            "application" => {
                check_template_start(x773, at774)?;
            }
            "mounts" => {
                refuse(!(x773.is_array()), at774, "not array")?;
                refuse(items_above(x773, 64), at774, "more than 64 items")?;
                for (i, x775) in x773.as_array().into_iter().flatten().enumerate() {
                    let at776 = &At::Index(at774, i);
                    check_node_mount_declaration(x775, at776)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x773, at774)?;
            }
            _ => {
                return at774.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k777, x778) in v.as_object().into_iter().flatten() {
        let at779 = &At::Key(at, k777);
        match k777.as_str() {
            "kind" => {
                refuse(!(x778.is_string()), at779, "not string")?;
                refuse(
                    !(matches!(x778.as_str(), Some("restore_startup_local"))),
                    at779,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x778.is_string()), at779, "not string")?;
                refuse(chars_below(x778, 1), at779, "shorter than 1 characters")?;
                refuse(chars_above(x778, 256), at779, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x778, at779)?;
            }
            "warm" => {
                check_node_warm_spec(x778, at779)?;
            }
            "mounts" => {
                refuse(!(x778.is_array()), at779, "not array")?;
                refuse(items_above(x778, 64), at779, "more than 64 items")?;
                for (i, x780) in x778.as_array().into_iter().flatten().enumerate() {
                    let at781 = &At::Index(at779, i);
                    check_node_mount_declaration(x780, at781)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x778, at779)?;
            }
            "toolkit_mounts" => {
                refuse(!(x778.is_array()), at779, "not array")?;
                refuse(items_above(x778, 8), at779, "more than 8 items")?;
                for (i, x782) in x778.as_array().into_iter().flatten().enumerate() {
                    let at783 = &At::Index(at779, i);
                    check_node_toolkit_mount(x782, at783)?;
                }
            }
            "export_path" => {
                refuse(!(x778.is_string()), at779, "not string")?;
                refuse(chars_below(x778, 2), at779, "shorter than 2 characters")?;
                refuse(
                    chars_above(x778, 4096),
                    at779,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at779.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k784, x785) in v.as_object().into_iter().flatten() {
        let at786 = &At::Key(at, k784);
        match k784.as_str() {
            "kind" => {
                refuse(!(x785.is_string()), at786, "not string")?;
                refuse(
                    !(matches!(x785.as_str(), Some("restore_startup_registered"))),
                    at786,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x785, at786)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x785, at786)?;
            }
            "warm" => {
                check_node_warm_spec(x785, at786)?;
            }
            "application" => {
                check_template_start(x785, at786)?;
            }
            "mounts" => {
                refuse(!(x785.is_array()), at786, "not array")?;
                refuse(items_above(x785, 64), at786, "more than 64 items")?;
                for (i, x787) in x785.as_array().into_iter().flatten().enumerate() {
                    let at788 = &At::Index(at786, i);
                    check_node_mount_declaration(x787, at788)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x785, at786)?;
            }
            "toolkit_mounts" => {
                refuse(!(x785.is_array()), at786, "not array")?;
                refuse(items_above(x785, 8), at786, "more than 8 items")?;
                for (i, x789) in x785.as_array().into_iter().flatten().enumerate() {
                    let at790 = &At::Index(at786, i);
                    check_node_toolkit_mount(x789, at790)?;
                }
            }
            "export_path" => {
                refuse(!(x785.is_string()), at786, "not string")?;
                refuse(chars_below(x785, 2), at786, "shorter than 2 characters")?;
                refuse(
                    chars_above(x785, 4096),
                    at786,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at786.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("restoring" | "running" | "failed" | "unknown")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_restore_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k791, x792) in v.as_object().into_iter().flatten() {
        let at793 = &At::Key(at, k791);
        match k791.as_str() {
            "state" => {
                check_node_restore_state(x792, at793)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x792, at793).is_ok())
                    + usize::from(x792.is_null());
                refuse(
                    matched != 1,
                    at793,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at793.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resume_ready(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "seq"), at, "missing field seq")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(
        missing(v, "effective_network"),
        at,
        "missing field effective_network",
    )?;
    refuse(missing(v, "data_plane"), at, "missing field data_plane")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    refuse(
        missing(v, "application_start"),
        at,
        "missing field application_start",
    )?;
    for (k794, x795) in v.as_object().into_iter().flatten() {
        let at796 = &At::Key(at, k794);
        match k794.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x795, at796)?;
            }
            "execution_id" => {
                check_execution_id(x795, at796)?;
            }
            "tenancy" => {
                check_tenancy(x795, at796)?;
            }
            "seq" => {
                check_node_sequence(x795, at796)?;
            }
            "resume_mode" => {
                check_resume_mode(x795, at796)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x795, at796)?;
            }
            "effective_network" => {
                check_node_effective_network(x795, at796)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x795, at796)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x795)), at796, "not integer")?;
            }
            "application_start" => {
                check_application_start(x795, at796)?;
            }
            "resources" => {
                check_resource_request(x795, at796)?;
            }
            _ => {
                return at796.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resume_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "operation_digest"),
        at,
        "missing field operation_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "network_authority"),
        at,
        "missing field network_authority",
    )?;
    for (k797, x798) in v.as_object().into_iter().flatten() {
        let at799 = &At::Key(at, k797);
        match k797.as_str() {
            "restart_application" => {
                refuse(!(x798.is_boolean()), at799, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x798.is_string()), at799, "not string")?;
                refuse(!fits(&RE_4, x798), at799, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x798, at799)?;
            }
            "operation_digest" => {
                check_manifest_digest(x798, at799)?;
            }
            "tenant_id" => {
                check_tenant_id(x798, at799)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x798, at799)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x798, at799)?;
            }
            "network_authority" => {
                check_node_network_authority(x798, at799)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
                refuse(below(x798, 1), at799, "below 1")?;
                refuse(above(x798, 32), at799, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
                refuse(below(x798, 1), at799, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x798, at799)?;
            }
            _ => {
                return at799.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rollback_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    for (k800, x801) in v.as_object().into_iter().flatten() {
        let at802 = &At::Key(at, k800);
        match k800.as_str() {
            "mutation" => {
                check_node_mutation_request(x801, at802)?;
            }
            "execution_id" => {
                check_execution_id(x801, at802)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x801, at802)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x801, at802)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x801, at802)?;
            }
            _ => {
                return at802.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_accepted(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "blocks"), at, "missing field blocks")?;
    refuse(
        missing(v, "installs_revision"),
        at,
        "missing field installs_revision",
    )?;
    for (k803, x804) in v.as_object().into_iter().flatten() {
        let at805 = &At::Key(at, k803);
        match k803.as_str() {
            "operation_id" => {
                check_operation_id(x804, at805)?;
            }
            "blocks" => {
                refuse(!(is_integer(x804)), at805, "not integer")?;
                refuse(below(x804, 0), at805, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x804)), at805, "not integer")?;
                refuse(below(x804, 1), at805, "below 1")?;
            }
            _ => {
                return at805.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k806, x807) in v.as_object().into_iter().flatten() {
        let at808 = &At::Key(at, k806);
        match k806.as_str() {
            "mutation" => {
                check_node_mutation_request(x807, at808)?;
            }
            _ => {
                return at808.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k809, x810) in v.as_object().into_iter().flatten() {
        let at811 = &At::Key(at, k809);
        match k809.as_str() {
            "tenancy" => {
                check_tenancy(x810, at811)?;
            }
            "execution_id" => {
                check_execution_id(x810, at811)?;
            }
            _ => {
                return at811.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k812, x813) in v.as_object().into_iter().flatten() {
        let at814 = &At::Key(at, k812);
        match k812.as_str() {
            "export_path" => {
                refuse(!(x813.is_string()), at814, "not string")?;
                refuse(chars_below(x813, 2), at814, "shorter than 2 characters")?;
                refuse(
                    chars_above(x813, 4096),
                    at814,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x813.is_array()), at814, "not array")?;
                refuse(items_above(x813, 16), at814, "more than 16 items")?;
                for (i, x815) in x813.as_array().into_iter().flatten().enumerate() {
                    let at816 = &At::Index(at814, i);
                    check_node_export(x815, at816)?;
                }
            }
            _ => {
                return at814.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_lifecycle(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "creating"
                    | "creating_from_artifact"
                    | "warm"
                    | "running"
                    | "snapshotting"
                    | "pausing"
                    | "paused_local_ready"
                    | "resuming"
                    | "forking"
                    | "rolling_back"
                    | "killing"
                    | "archiving"
                    | "quarantined"
                    | "terminal_local"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_sandbox_patch_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k817, x818) in v.as_object().into_iter().flatten() {
        let at819 = &At::Key(at, k817);
        match k817.as_str() {
            "mutation" => {
                check_node_mutation_request(x818, at819)?;
            }
            "labels" => {
                refuse(!(x818.is_object()), at819, "not object")?;
                for (k820, x821) in x818.as_object().into_iter().flatten() {
                    let at822 = &At::Key(at819, k820);
                    refuse(!(x821.is_string()), at822, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x818, at819)?;
            }
            _ => {
                return at819.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "cursor"), at, "missing field cursor")?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    for (k823, x824) in v.as_object().into_iter().flatten() {
        let at825 = &At::Key(at, k823);
        match k823.as_str() {
            "tenant_id" => {
                check_tenant_id(x824, at825)?;
            }
            "cursor" => {
                refuse(
                    !(x824.is_string() || x824.is_null()),
                    at825,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x824)), at825, "not integer")?;
                refuse(below(x824, 1), at825, "below 1")?;
                refuse(above(x824, 1000), at825, "above 1000")?;
            }
            "labels" => {
                refuse(!(x824.is_object()), at825, "not object")?;
                refuse(fields_above(x824, 16), at825, "more than 16 fields")?;
                for (k826, x827) in x824.as_object().into_iter().flatten() {
                    let at828 = &At::Key(at825, k826);
                    refuse(!(x827.is_string()), at828, "not string")?;
                }
            }
            "states" => {
                refuse(!(x824.is_array()), at825, "not array")?;
                refuse(items_above(x824, 32), at825, "more than 32 items")?;
                for (i, x829) in x824.as_array().into_iter().flatten().enumerate() {
                    let at830 = &At::Index(at825, i);
                    check_node_sandbox_lifecycle(x829, at830)?;
                }
            }
            _ => {
                return at825.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k831, x832) in v.as_object().into_iter().flatten() {
        let at833 = &At::Key(at, k831);
        match k831.as_str() {
            "sandboxes" => {
                refuse(!(x832.is_array()), at833, "not array")?;
                for (i, x834) in x832.as_array().into_iter().flatten().enumerate() {
                    let at835 = &At::Index(at833, i);
                    check_node_sandbox_record(x834, at835)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x832.is_string() || x832.is_null()),
                    at833,
                    "not string or null",
                )?;
            }
            _ => {
                return at833.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "seq"), at, "missing field seq")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(
        missing(v, "effective_network"),
        at,
        "missing field effective_network",
    )?;
    refuse(missing(v, "pause_kind"), at, "missing field pause_kind")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(
        missing(v, "checkpoint_artifact_id"),
        at,
        "missing field checkpoint_artifact_id",
    )?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k836, x837) in v.as_object().into_iter().flatten() {
        let at838 = &At::Key(at, k836);
        match k836.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x837, at838)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x837, at838).is_ok())
                    + usize::from(x837.is_null());
                refuse(
                    matched != 1,
                    at838,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x837, at838)?;
            }
            "template_ref" => {
                refuse(!(x837.is_string()), at838, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x837, at838)?;
            }
            "backend" => {
                check_node_backend(x837, at838)?;
            }
            "cpu_template" => {
                refuse(!(x837.is_string()), at838, "not string")?;
                refuse(chars_below(x837, 1), at838, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x837, at838)?;
            }
            "tenancy" => {
                check_tenancy(x837, at838)?;
            }
            "owner" => {
                check_node_instance_key(x837, at838)?;
            }
            "seq" => {
                check_node_sequence(x837, at838)?;
            }
            "resources" => {
                check_resource_request(x837, at838)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
                refuse(below(x837, 1), at838, "below 1")?;
                refuse(above(x837, 32), at838, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x837, at838)?;
            }
            "class" => {
                check_sandbox_class(x837, at838)?;
            }
            "limits" => {
                check_sandbox_limits(x837, at838)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x837, at838)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x837, at838)?;
            }
            "labels" => {
                refuse(!(x837.is_object()), at838, "not object")?;
                for (k839, x840) in x837.as_object().into_iter().flatten() {
                    let at841 = &At::Key(at838, k839);
                    refuse(!(x840.is_string()), at841, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x837, at838)?;
            }
            "effective_network" => {
                check_node_effective_network(x837, at838)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x837, at838).is_ok())
                    + usize::from(x837.is_null());
                refuse(
                    matched != 1,
                    at838,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x837, at838).is_ok())
                    + usize::from(x837.is_null());
                refuse(
                    matched != 1,
                    at838,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x837, at838).is_ok())
                    + usize::from(x837.is_null());
                refuse(
                    matched != 1,
                    at838,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x837, at838)?;
            }
            "application_start" => {
                check_application_start(x837, at838)?;
            }
            "warm_key" => {
                check_warm_key(x837, at838)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x837, at838)?;
            }
            "ended_here" => {
                refuse(!(x837.is_boolean()), at838, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x837.is_boolean()), at838, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x837.is_array()), at838, "not array")?;
                refuse(items_above(x837, 64), at838, "more than 64 items")?;
                for (i, x842) in x837.as_array().into_iter().flatten().enumerate() {
                    let at843 = &At::Index(at838, i);
                    check_node_mount_declaration(x842, at843)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x837, at838)?;
            }
            "toolkit_mounts" => {
                refuse(!(x837.is_array()), at838, "not array")?;
                refuse(items_above(x837, 8), at838, "more than 8 items")?;
                for (i, x844) in x837.as_array().into_iter().flatten().enumerate() {
                    let at845 = &At::Index(at838, i);
                    check_node_toolkit_mount(x844, at845)?;
                }
            }
            "export_path" => {
                refuse(!(x837.is_string()), at838, "not string")?;
                refuse(chars_below(x837, 2), at838, "shorter than 2 characters")?;
                refuse(
                    chars_above(x837, 4096),
                    at838,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x837.is_array()), at838, "not array")?;
                refuse(items_above(x837, 16), at838, "more than 16 items")?;
                for (i, x846) in x837.as_array().into_iter().flatten().enumerate() {
                    let at847 = &At::Index(at838, i);
                    check_node_export(x846, at847)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x837, at838)?;
            }
            "created_at" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
            }
            _ => {
                return at838.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sequence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_15, v), at, "does not match ^[1-9][0-9]{0,18}$")?;
    Ok(())
}

fn check_node_start(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_node_boot_configured(v, at).is_ok())
        + usize::from(check_node_boot_registered(v, at).is_ok())
        + usize::from(check_node_restore_startup_local(v, at).is_ok())
        + usize::from(check_node_restore_startup_registered(v, at).is_ok())
        + usize::from(check_node_restore_snapshot_configured(v, at).is_ok())
        + usize::from(check_node_restore_snapshot_registered(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_node_tag(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 8), at, "shorter than 8 characters")?;
    refuse(chars_above(v, 8), at, "longer than 8 characters")?;
    refuse(!fits(&RE_16, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_node_take_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("taken" | "no_warm" | "rejected"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_take_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request_id"), at, "missing field request_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    for (k848, x849) in v.as_object().into_iter().flatten() {
        let at850 = &At::Key(at, k848);
        match k848.as_str() {
            "restart_application" => {
                refuse(!(x849.is_boolean()), at850, "not boolean")?;
            }
            "env" => {
                refuse(!(x849.is_object()), at850, "not object")?;
                refuse(fields_above(x849, 128), at850, "more than 128 fields")?;
                for (k851, x852) in x849.as_object().into_iter().flatten() {
                    let at853 = &At::Key(at850, k851);
                    refuse(!(x852.is_string()), at853, "not string")?;
                    refuse(
                        chars_above(x852, 32768),
                        at853,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x849)), at850, "not integer")?;
                refuse(below(x849, 1), at850, "below 1")?;
            }
            "request_id" => {
                refuse(!(x849.is_string()), at850, "not string")?;
                refuse(!fits(&RE_4, x849), at850, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x849, at850)?;
            }
            "operation_id" => {
                check_operation_id(x849, at850)?;
            }
            "tenant_id" => {
                check_tenant_id(x849, at850)?;
            }
            "key" => {
                check_warm_key(x849, at850)?;
            }
            "resources" => {
                check_resource_request(x849, at850)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x849, at850)?;
            }
            "network" => {
                check_node_network_input(x849, at850)?;
            }
            "labels" => {
                refuse(!(x849.is_object()), at850, "not object")?;
                for (k854, x855) in x849.as_object().into_iter().flatten() {
                    let at856 = &At::Key(at850, k854);
                    refuse(!(x855.is_string()), at856, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x849, at850)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x849, at850)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x849, at850)?;
            }
            "mounts" => {
                refuse(!(x849.is_array()), at850, "not array")?;
                refuse(items_above(x849, 16), at850, "more than 16 items")?;
                for (i, x857) in x849.as_array().into_iter().flatten().enumerate() {
                    let at858 = &At::Index(at850, i);
                    check_node_mount_declaration(x857, at858)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x849, at850)?;
            }
            "toolkit_mounts" => {
                refuse(!(x849.is_array()), at850, "not array")?;
                refuse(items_above(x849, 8), at850, "more than 8 items")?;
                for (i, x859) in x849.as_array().into_iter().flatten().enumerate() {
                    let at860 = &At::Index(at850, i);
                    check_node_toolkit_mount(x859, at860)?;
                }
            }
            "export_path" => {
                refuse(!(x849.is_string()), at850, "not string")?;
                refuse(chars_below(x849, 2), at850, "shorter than 2 characters")?;
                refuse(
                    chars_above(x849, 4096),
                    at850,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at850.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_take_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k861, x862) in v.as_object().into_iter().flatten() {
        let at863 = &At::Key(at, k861);
        match k861.as_str() {
            "outcome" => {
                check_node_take_outcome(x862, at863)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x862, at863).is_ok())
                    + usize::from(x862.is_null());
                refuse(
                    matched != 1,
                    at863,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x862, at863).is_ok())
                    + usize::from(x862.is_null());
                refuse(
                    matched != 1,
                    at863,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at863.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_template_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "workload"), at, "missing field workload")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    for (k864, x865) in v.as_object().into_iter().flatten() {
        let at866 = &At::Key(at, k864);
        match k864.as_str() {
            "mutation" => {
                check_node_mutation_request(x865, at866)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x865, at866)?;
            }
            "workload" => {
                check_node_workload(x865, at866)?;
            }
            "resources" => {
                check_resource_request(x865, at866)?;
            }
            "artifact_id" => {
                check_artifact_id(x865, at866)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x865, at866).is_ok())
                    + usize::from(x865.is_null());
                refuse(
                    matched != 1,
                    at866,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x865, at866)?;
            }
            "hydrate" => {
                refuse(!(x865.is_boolean()), at866, "not boolean")?;
            }
            _ => {
                return at866.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_template_publish_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "object_compression"),
        at,
        "missing field object_compression",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k867, x868) in v.as_object().into_iter().flatten() {
        let at869 = &At::Key(at, k867);
        match k867.as_str() {
            "mutation" => {
                check_node_mutation_request(x868, at869)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x868, at869)?;
            }
            "object_compression" => {
                check_object_compression(x868, at869)?;
            }
            "origin" => {
                refuse(!(x868.is_string()), at869, "not string")?;
                refuse(chars_below(x868, 1), at869, "shorter than 1 characters")?;
                refuse(chars_above(x868, 128), at869, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x868, at869)?;
            }
            "startup" => {
                check_node_publish_startup(x868, at869)?;
            }
            "drop_page_cache" => {
                refuse(!(x868.is_boolean()), at869, "not boolean")?;
            }
            _ => {
                return at869.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_template_published(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "manifest"), at, "missing field manifest")?;
    refuse(
        missing(v, "lower_manifests"),
        at,
        "missing field lower_manifests",
    )?;
    refuse(missing(v, "images"), at, "missing field images")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    refuse(
        missing(v, "durable_location"),
        at,
        "missing field durable_location",
    )?;
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    for (k870, x871) in v.as_object().into_iter().flatten() {
        let at872 = &At::Key(at, k870);
        match k870.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x871, at872)?;
            }
            "manifest" => {
                refuse(!(x871.is_object()), at872, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x871.is_array()), at872, "not array")?;
                refuse(items_above(x871, 5), at872, "more than 5 items")?;
                for (i, x873) in x871.as_array().into_iter().flatten().enumerate() {
                    let at874 = &At::Index(at872, i);
                    refuse(!(x873.is_object()), at874, "not object")?;
                }
            }
            "images" => {
                refuse(!(x871.is_array()), at872, "not array")?;
                refuse(items_below(x871, 1), at872, "fewer than 1 items")?;
                refuse(items_above(x871, 6), at872, "more than 6 items")?;
                for (i, x875) in x871.as_array().into_iter().flatten().enumerate() {
                    let at876 = &At::Index(at872, i);
                    check_published_image(x875, at876)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x871.is_string()), at872, "not string")?;
                refuse(
                    !fits(&RE_3, x871),
                    at872,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x871.is_array()), at872, "not array")?;
                refuse(items_above(x871, 4096), at872, "more than 4096 items")?;
                for (i, x877) in x871.as_array().into_iter().flatten().enumerate() {
                    let at878 = &At::Index(at872, i);
                    check_object_copy_ref(x877, at878)?;
                }
            }
            "durable_location" => {
                refuse(!(x871.is_string()), at872, "not string")?;
                refuse(chars_below(x871, 1), at872, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x871)), at872, "not integer")?;
                refuse(below(x871, 0), at872, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x871, at872)?;
            }
            _ => {
                return at872.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k879, x880) in v.as_object().into_iter().flatten() {
        let at881 = &At::Key(at, k879);
        match k879.as_str() {
            "operation_id" => {
                check_operation_id(x880, at881)?;
            }
            "state" => {
                check_node_toolkit_build_state(x880, at881)?;
            }
            "digest" => {
                check_node_image_digest(x880, at881)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x880)), at881, "not integer")?;
                refuse(below(x880, 1), at881, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x880, at881)?;
            }
            "origin" => {
                refuse(!(x880.is_string()), at881, "not string")?;
                refuse(chars_below(x880, 1), at881, "shorter than 1 characters")?;
                refuse(chars_above(x880, 256), at881, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x880.is_string()), at881, "not string")?;
                refuse(
                    chars_above(x880, 4096),
                    at881,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at881.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    refuse(missing(v, "extract"), at, "missing field extract")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(
        missing(v, "max_image_bytes"),
        at,
        "missing field max_image_bytes",
    )?;
    refuse(missing(v, "deadline_ms"), at, "missing field deadline_ms")?;
    refuse(
        missing(v, "allowed_hosts"),
        at,
        "missing field allowed_hosts",
    )?;
    for (k882, x883) in v.as_object().into_iter().flatten() {
        let at884 = &At::Key(at, k882);
        match k882.as_str() {
            "operation_id" => {
                check_operation_id(x883, at884)?;
            }
            "toolkit" => {
                check_artifact_id(x883, at884)?;
            }
            "tenant_id" => {
                check_tenant_id(x883, at884)?;
            }
            "source" => {
                check_node_toolkit_source(x883, at884)?;
            }
            "format" => {
                check_node_toolkit_format(x883, at884)?;
            }
            "extract" => {
                refuse(!(x883.is_boolean()), at884, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x883, at884)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x883)), at884, "not integer")?;
                refuse(below(x883, 4096), at884, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x883)), at884, "not integer")?;
                refuse(below(x883, 0), at884, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x883.is_array()), at884, "not array")?;
                refuse(items_above(x883, 256), at884, "more than 256 items")?;
                for (i, x885) in x883.as_array().into_iter().flatten().enumerate() {
                    let at886 = &At::Index(at884, i);
                    refuse(!(x885.is_string()), at886, "not string")?;
                    refuse(chars_below(x885, 1), at886, "shorter than 1 characters")?;
                    refuse(chars_above(x885, 253), at886, "longer than 253 characters")?;
                }
            }
            _ => {
                return at884.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("building" | "ready" | "failed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_toolkit_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("directory" | "file" | "tar" | "tar.gz" | "zip")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_toolkit_mount(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkit"), at, "missing field toolkit")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "index"), at, "missing field index")?;
    for (k887, x888) in v.as_object().into_iter().flatten() {
        let at889 = &At::Key(at, k887);
        match k887.as_str() {
            "toolkit" => {
                check_artifact_id(x888, at889)?;
            }
            "digest" => {
                check_node_image_digest(x888, at889)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x888)), at889, "not integer")?;
                refuse(below(x888, 1), at889, "below 1")?;
            }
            "path" => {
                refuse(!(x888.is_string()), at889, "not string")?;
                refuse(chars_below(x888, 2), at889, "shorter than 2 characters")?;
                refuse(
                    chars_above(x888, 4096),
                    at889,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x888, at889)?;
            }
            "index" => {
                refuse(!(is_integer(x888)), at889, "not integer")?;
                refuse(below(x888, 0), at889, "below 0")?;
                refuse(above(x888, 23), at889, "above 23")?;
            }
            "copy" => {
                refuse(!(x888.is_string()), at889, "not string")?;
                refuse(!fits(&RE_4, x888), at889, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at889.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_mount_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ro" | "rw"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_toolkit_owner(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uid"), at, "missing field uid")?;
    refuse(missing(v, "gid"), at, "missing field gid")?;
    for (k890, x891) in v.as_object().into_iter().flatten() {
        let at892 = &At::Key(at, k890);
        match k890.as_str() {
            "uid" => {
                refuse(!(is_integer(x891)), at892, "not integer")?;
                refuse(below(x891, 0), at892, "below 0")?;
                refuse(above(x891, 4294967294), at892, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x891)), at892, "not integer")?;
                refuse(below(x891, 0), at892, "below 0")?;
                refuse(above(x891, 4294967294), at892, "above 4294967294")?;
            }
            _ => {
                return at892.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k893, x894) in v.as_object().into_iter().flatten() {
        let at895 = &At::Key(at, k893);
        match k893.as_str() {
            "url" => {
                refuse(!(x894.is_string()), at895, "not string")?;
                refuse(chars_below(x894, 8), at895, "shorter than 8 characters")?;
                refuse(
                    chars_above(x894, 4096),
                    at895,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x894.is_string()), at895, "not string")?;
                refuse(chars_below(x894, 8), at895, "shorter than 8 characters")?;
                refuse(
                    chars_above(x894, 1024),
                    at895,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x894.is_string()), at895, "not string")?;
                refuse(chars_below(x894, 1), at895, "shorter than 1 characters")?;
                refuse(chars_above(x894, 64), at895, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x894.is_string()), at895, "not string")?;
                refuse(chars_below(x894, 1), at895, "shorter than 1 characters")?;
                refuse(chars_above(x894, 256), at895, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x894.is_string()), at895, "not string")?;
                refuse(chars_below(x894, 1), at895, "shorter than 1 characters")?;
                refuse(
                    chars_above(x894, 1024),
                    at895,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x894.is_string()), at895, "not string")?;
                refuse(chars_below(x894, 1), at895, "shorter than 1 characters")?;
                refuse(
                    chars_above(x894, 4096),
                    at895,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at895.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_update_environment_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "run"), at, "missing field run")?;
    refuse(missing(v, "update"), at, "missing field update")?;
    for (k896, x897) in v.as_object().into_iter().flatten() {
        let at898 = &At::Key(at, k896);
        match k896.as_str() {
            "mutation" => {
                check_node_mutation_request(x897, at898)?;
            }
            "expected_instance" => {
                check_node_instance_key(x897, at898)?;
            }
            "run" => {
                check_node_run_fence(x897, at898)?;
            }
            "update" => {
                check_update_environment_request(x897, at898)?;
            }
            _ => {
                return at898.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_update_network_policy_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(
        missing(v, "expected_instance"),
        at,
        "missing field expected_instance",
    )?;
    refuse(missing(v, "run"), at, "missing field run")?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    for (k899, x900) in v.as_object().into_iter().flatten() {
        let at901 = &At::Key(at, k899);
        match k899.as_str() {
            "mutation" => {
                check_node_mutation_request(x900, at901)?;
            }
            "expected_instance" => {
                check_node_instance_key(x900, at901)?;
            }
            "run" => {
                check_node_run_fence(x900, at901)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x900)), at901, "not integer")?;
                refuse(below(x900, 1), at901, "below 1")?;
            }
            "network" => {
                check_node_network_input(x900, at901)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x900)), at901, "not integer")?;
                refuse(below(x900, 1), at901, "below 1")?;
                refuse(above(x900, 30000), at901, "above 30000")?;
            }
            _ => {
                return at901.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("killed" | "taken" | "held_for_offer" | "busy" | "not_found")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_node_warm_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k902, x903) in v.as_object().into_iter().flatten() {
        let at904 = &At::Key(at, k902);
        match k902.as_str() {
            "tenant_id" => {
                check_tenant_id(x903, at904)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x903, at904)?;
            }
            _ => {
                return at904.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k905, x906) in v.as_object().into_iter().flatten() {
        let at907 = &At::Key(at, k905);
        match k905.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x906, at907)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x906, at907).is_ok())
                    + usize::from(x906.is_null());
                refuse(
                    matched != 1,
                    at907,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at907.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k908, x909) in v.as_object().into_iter().flatten() {
        let at910 = &At::Key(at, k908);
        match k908.as_str() {
            "tenant_id" => {
                check_tenant_id(x909, at910)?;
            }
            "key" => {
                check_warm_key(x909, at910)?;
            }
            _ => {
                return at910.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k911, x912) in v.as_object().into_iter().flatten() {
        let at913 = &At::Key(at, k911);
        match k911.as_str() {
            "sandboxes" => {
                refuse(!(x912.is_array()), at913, "not array")?;
                refuse(items_above(x912, 1024), at913, "more than 1024 items")?;
                for (i, x914) in x912.as_array().into_iter().flatten().enumerate() {
                    let at915 = &At::Index(at913, i);
                    check_node_warm_listed(x914, at915)?;
                }
            }
            "truncated" => {
                refuse(!(x912.is_boolean()), at913, "not boolean")?;
            }
            _ => {
                return at913.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_listed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(
        missing(v, "ready_age_secs"),
        at,
        "missing field ready_age_secs",
    )?;
    refuse(
        missing(v, "held_for_offer"),
        at,
        "missing field held_for_offer",
    )?;
    for (k916, x917) in v.as_object().into_iter().flatten() {
        let at918 = &At::Key(at, k916);
        match k916.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x917, at918)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x917)), at918, "not integer")?;
                refuse(below(x917, 0), at918, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x917.is_boolean()), at918, "not boolean")?;
            }
            _ => {
                return at918.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k919, x920) in v.as_object().into_iter().flatten() {
        let at921 = &At::Key(at, k919);
        match k919.as_str() {
            "key" => {
                check_warm_key(x920, at921)?;
            }
            "frozen" => {
                refuse(!(x920.is_boolean()), at921, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x920.is_boolean()), at921, "not boolean")?;
            }
            _ => {
                return at921.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "reset"), at, "missing field reset")?;
    refuse(
        missing(v, "requested_after"),
        at,
        "missing field requested_after",
    )?;
    refuse(
        missing(v, "current_revision"),
        at,
        "missing field current_revision",
    )?;
    refuse(missing(v, "more"), at, "missing field more")?;
    refuse(missing(v, "events"), at, "missing field events")?;
    for (k922, x923) in v.as_object().into_iter().flatten() {
        let at924 = &At::Key(at, k922);
        match k922.as_str() {
            "epoch" => {
                check_feed_epoch(x923, at924)?;
            }
            "reset" => {
                refuse(!(x923.is_boolean()), at924, "not boolean")?;
            }
            "more" => {
                refuse(!(x923.is_boolean()), at924, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x923)), at924, "not integer")?;
                refuse(below(x923, 0), at924, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x923)), at924, "not integer")?;
                refuse(below(x923, 0), at924, "below 0")?;
            }
            "events" => {
                refuse(!(x923.is_array()), at924, "not array")?;
                for (i, x925) in x923.as_array().into_iter().flatten().enumerate() {
                    let at926 = &At::Index(at924, i);
                    check_node_watch_event(x925, at926)?;
                }
            }
            _ => {
                return at924.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k927, x928) in v.as_object().into_iter().flatten() {
        let at929 = &At::Key(at, k927);
        match k927.as_str() {
            "revision" => {
                refuse(!(is_integer(x928)), at929, "not integer")?;
                refuse(below(x928, 1), at929, "below 1")?;
            }
            "node" => {
                check_node_record(x928, at929)?;
            }
            _ => {
                return at929.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_workload(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "start"), at, "missing field start")?;
    refuse(missing(v, "budget_ms"), at, "missing field budget_ms")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    for (k930, x931) in v.as_object().into_iter().flatten() {
        let at932 = &At::Key(at, k930);
        match k930.as_str() {
            "restart_application" => {
                refuse(!(x931.is_boolean()), at932, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x931, at932)?;
            }
            "start" => {
                check_node_start(x931, at932)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x931)), at932, "not integer")?;
                refuse(below(x931, 1), at932, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x931, at932)?;
            }
            "network" => {
                check_node_network_input(x931, at932)?;
            }
            "labels" => {
                refuse(!(x931.is_object()), at932, "not object")?;
                for (k933, x934) in x931.as_object().into_iter().flatten() {
                    let at935 = &At::Key(at932, k933);
                    refuse(!(x934.is_string()), at935, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x931, at932)?;
            }
            "limits" => {
                check_sandbox_limits(x931, at932)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x931, at932)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x931, at932)?;
            }
            "remote_memory" => {
                refuse(!(x931.is_array()), at932, "not array")?;
                refuse(items_above(x931, 1), at932, "more than 1 items")?;
                refuse(!unique(x931), at932, "items repeat")?;
                for (i, x936) in x931.as_array().into_iter().flatten().enumerate() {
                    let at937 = &At::Index(at932, i);
                    check_remote_memory_backend(x936, at937)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x931, at932)?;
            }
            "archive_target" => {
                check_archive_target(x931, at932)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x931)), at932, "not integer")?;
                refuse(below(x931, 0), at932, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x931, at932)?;
            }
            "env" => {
                refuse(!(x931.is_object()), at932, "not object")?;
                refuse(fields_above(x931, 128), at932, "more than 128 fields")?;
                for (k938, x939) in x931.as_object().into_iter().flatten() {
                    let at940 = &At::Key(at932, k938);
                    refuse(!(x939.is_string()), at940, "not string")?;
                    refuse(
                        chars_above(x939, 32768),
                        at940,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at932.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_compression(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "none"
                    | "lz4"
                    | "zstd:1"
                    | "zstd:2"
                    | "zstd:3"
                    | "zstd:4"
                    | "zstd:5"
                    | "zstd:6"
                    | "zstd:7"
                    | "zstd:8"
                    | "zstd:9"
                    | "zstd:10"
                    | "zstd:11"
                    | "zstd:12"
                    | "zstd:13"
                    | "zstd:14"
                    | "zstd:15"
                    | "zstd:16"
                    | "zstd:17"
                    | "zstd:18"
                    | "zstd:19"
                    | "zstd:20"
                    | "zstd:21"
                    | "zstd:22"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_object_copy_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k941, x942) in v.as_object().into_iter().flatten() {
        let at943 = &At::Key(at, k941);
        match k941.as_str() {
            "name" => {
                check_origin_object_name(x942, at943)?;
            }
            "copy" => {
                check_copy_id(x942, at943)?;
            }
            "new" => {
                refuse(!(x942.is_boolean()), at943, "not boolean")?;
            }
            _ => {
                return at943.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k944, x945) in v.as_object().into_iter().flatten() {
        let at946 = &At::Key(at, k944);
        match k944.as_str() {
            "reached" => {
                refuse(!(x945.is_array()), at946, "not array")?;
                for (i, x947) in x945.as_array().into_iter().flatten().enumerate() {
                    let at948 = &At::Index(at946, i);
                    check_origin_object_key(x947, at948)?;
                }
            }
            _ => {
                return at946.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k949, x950) in v.as_object().into_iter().flatten() {
        let at951 = &At::Key(at, k949);
        match k949.as_str() {
            "keys" => {
                refuse(!(x950.is_array()), at951, "not array")?;
                refuse(items_above(x950, 1000), at951, "more than 1000 items")?;
                for (i, x952) in x950.as_array().into_iter().flatten().enumerate() {
                    let at953 = &At::Index(at951, i);
                    check_origin_object_key(x952, at953)?;
                }
            }
            _ => {
                return at951.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k954, x955) in v.as_object().into_iter().flatten() {
        let at956 = &At::Key(at, k954);
        match k954.as_str() {
            "operations" => {
                refuse(!(x955.is_array()), at956, "not array")?;
                for (i, x957) in x955.as_array().into_iter().flatten().enumerate() {
                    let at958 = &At::Index(at956, i);
                    check_internal_operation_view(x957, at958)?;
                }
            }
            _ => {
                return at956.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_child_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("pending" | "ready" | "rejected" | "indeterminate")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "idempotency_key"),
        at,
        "missing field idempotency_key",
    )?;
    refuse(
        missing(v, "request_digest"),
        at,
        "missing field request_digest",
    )?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "requested_completion"),
        at,
        "missing field requested_completion",
    )?;
    refuse(
        missing(v, "coordinator_plan"),
        at,
        "missing field coordinator_plan",
    )?;
    refuse(
        missing(v, "artifact_stage"),
        at,
        "missing field artifact_stage",
    )?;
    refuse(missing(v, "children"), at, "missing field children")?;
    refuse(missing(v, "deadline"), at, "missing field deadline")?;
    for (k959, x960) in v.as_object().into_iter().flatten() {
        let at961 = &At::Key(at, k959);
        match k959.as_str() {
            "operation_id" => {
                check_operation_id(x960, at961)?;
            }
            "tenant_id" => {
                check_tenant_id(x960, at961)?;
            }
            "idempotency_key" => {
                refuse(!(x960.is_string()), at961, "not string")?;
                refuse(chars_below(x960, 1), at961, "shorter than 1 characters")?;
                refuse(chars_above(x960, 256), at961, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x960, at961)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x960, at961).is_ok())
                    + usize::from(x960.is_null());
                refuse(
                    matched != 1,
                    at961,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x960, at961)?;
            }
            "requested_completion" => {
                check_requested_completion(x960, at961)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x960, at961).is_ok())
                    + usize::from(x960.is_null());
                refuse(
                    matched != 1,
                    at961,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x960, at961).is_ok())
                    + usize::from(x960.is_null());
                refuse(
                    matched != 1,
                    at961,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x960.is_array()), at961, "not array")?;
                for (i, x962) in x960.as_array().into_iter().flatten().enumerate() {
                    let at963 = &At::Index(at961, i);
                    check_internal_operation_child(x962, at963)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x960)), at961, "not integer")?;
            }
            _ => {
                return at961.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "global_revision"),
        at,
        "missing field global_revision",
    )?;
    refuse(missing(v, "operation"), at, "missing field operation")?;
    for (k964, x965) in v.as_object().into_iter().flatten() {
        let at966 = &At::Key(at, k964);
        match k964.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x965)), at966, "not integer")?;
                refuse(below(x965, 1), at966, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x965, at966)?;
            }
            _ => {
                return at966.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_event_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "current_revision"),
        at,
        "missing field current_revision",
    )?;
    refuse(missing(v, "events"), at, "missing field events")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k967, x968) in v.as_object().into_iter().flatten() {
        let at969 = &At::Key(at, k967);
        match k967.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x968)), at969, "not integer")?;
                refuse(below(x968, 0), at969, "below 0")?;
            }
            "events" => {
                refuse(!(x968.is_array()), at969, "not array")?;
                for (i, x970) in x968.as_array().into_iter().flatten().enumerate() {
                    let at971 = &At::Index(at969, i);
                    check_operation_event(x970, at971)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x968) || x968.is_null()),
                    at969,
                    "not integer or null",
                )?;
            }
            _ => {
                return at969.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k972, x973) in v.as_object().into_iter().flatten() {
        let at974 = &At::Key(at, k972);
        match k972.as_str() {
            "error" => {
                check_internal_error(x973, at974)?;
            }
            "caller" => {
                check_node_instance_key(x973, at974)?;
            }
            _ => {
                return at974.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_4, v), at, "does not match ^[0-9a-f]{32}$")?;
    Ok(())
}

fn check_operation_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "pause"
                    | "fork"
                    | "template_prepare"
                    | "template_publish"
                    | "migrate"
                    | "toolkit_build"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_known(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k975, x976) in v.as_object().into_iter().flatten() {
        let at977 = &At::Key(at, k975);
        match k975.as_str() {
            "operation_id" => {
                check_operation_id(x976, at977)?;
            }
            "revision" => {
                refuse(!(is_integer(x976)), at977, "not integer")?;
                refuse(below(x976, 0), at977, "below 0")?;
            }
            _ => {
                return at977.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "granted"), at, "missing field granted")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k978, x979) in v.as_object().into_iter().flatten() {
        let at980 = &At::Key(at, k978);
        match k978.as_str() {
            "operation_id" => {
                check_operation_id(x979, at980)?;
            }
            "granted" => {
                refuse(!(x979.is_boolean()), at980, "not boolean")?;
            }
            "holder" => {
                refuse(!(x979.is_string()), at980, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x979)), at980, "not integer")?;
                refuse(below(x979, 1), at980, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x979)), at980, "not integer")?;
            }
            _ => {
                return at980.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k981, x982) in v.as_object().into_iter().flatten() {
        let at983 = &At::Key(at, k981);
        match k981.as_str() {
            "holder" => {
                refuse(!(x982.is_string()), at983, "not string")?;
                refuse(chars_below(x982, 1), at983, "shorter than 1 characters")?;
                refuse(chars_above(x982, 256), at983, "longer than 256 characters")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x982)), at983, "not integer")?;
                refuse(below(x982, 1), at983, "below 1")?;
                refuse(above(x982, 3600), at983, "above 3600")?;
            }
            _ => {
                return at983.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_phase(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("validating" | "checkpointing" | "distributing" | "finalizing")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k984, x985) in v.as_object().into_iter().flatten() {
        let at986 = &At::Key(at, k984);
        match k984.as_str() {
            "operations" => {
                refuse(!(x985.is_array()), at986, "not array")?;
                refuse(items_above(x985, 512), at986, "more than 512 items")?;
                for (i, x987) in x985.as_array().into_iter().flatten().enumerate() {
                    let at988 = &At::Index(at986, i);
                    check_operation_known(x987, at988)?;
                }
            }
            _ => {
                return at986.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_status(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("accepted" | "running" | "completed" | "failed" | "reconciling")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_operation_update_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "lease_fence"), at, "missing field lease_fence")?;
    refuse(missing(v, "status"), at, "missing field status")?;
    refuse(missing(v, "phase"), at, "missing field phase")?;
    refuse(
        missing(v, "artifact_progress"),
        at,
        "missing field artifact_progress",
    )?;
    refuse(
        missing(v, "sandbox_progress"),
        at,
        "missing field sandbox_progress",
    )?;
    refuse(missing(v, "children"), at, "missing field children")?;
    refuse(missing(v, "result"), at, "missing field result")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k989, x990) in v.as_object().into_iter().flatten() {
        let at991 = &At::Key(at, k989);
        match k989.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x990)), at991, "not integer")?;
                refuse(below(x990, 1), at991, "below 1")?;
            }
            "holder" => {
                refuse(!(x990.is_string()), at991, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x990)), at991, "not integer")?;
                refuse(below(x990, 1), at991, "below 1")?;
            }
            "status" => {
                check_operation_status(x990, at991)?;
            }
            "phase" => {
                check_operation_phase(x990, at991)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x990, at991).is_ok())
                    + usize::from(x990.is_null());
                refuse(
                    matched != 1,
                    at991,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x990, at991).is_ok())
                    + usize::from(x990.is_null());
                refuse(
                    matched != 1,
                    at991,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x990.is_array()), at991, "not array")?;
                for (i, x992) in x990.as_array().into_iter().flatten().enumerate() {
                    let at993 = &At::Index(at991, i);
                    check_internal_operation_child(x992, at993)?;
                }
            }
            "result" => {
                refuse(
                    !(x990.is_object() || x990.is_null()),
                    at991,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x990, at991).is_ok())
                    + usize::from(x990.is_null());
                refuse(
                    matched != 1,
                    at991,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at991.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k994, x995) in v.as_object().into_iter().flatten() {
        let at996 = &At::Key(at, k994);
        match k994.as_str() {
            "copies" => {
                refuse(!(x995.is_array()), at996, "not array")?;
                for (i, x997) in x995.as_array().into_iter().flatten().enumerate() {
                    let at998 = &At::Index(at996, i);
                    check_origin_copies_answer_copies_item(x997, at998)?;
                }
            }
            _ => {
                return at996.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k999, x1000) in v.as_object().into_iter().flatten() {
        let at1001 = &At::Key(at, k999);
        match k999.as_str() {
            "name" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1000.is_string() || x1000.is_null()),
                    at1001,
                    "not string or null",
                )?;
            }
            _ => {
                return at1001.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1002, x1003) in v.as_object().into_iter().flatten() {
        let at1004 = &At::Key(at, k1002);
        match k1002.as_str() {
            "names" => {
                refuse(!(x1003.is_array()), at1004, "not array")?;
                refuse(items_below(x1003, 1), at1004, "fewer than 1 items")?;
                refuse(items_above(x1003, 4096), at1004, "more than 4096 items")?;
                refuse(!unique(x1003), at1004, "items repeat")?;
                for (i, x1005) in x1003.as_array().into_iter().flatten().enumerate() {
                    let at1006 = &At::Index(at1004, i);
                    refuse(!(x1005.is_string()), at1006, "not string")?;
                    refuse(chars_below(x1005, 1), at1006, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1004.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_11, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_origin_object_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_17, v),
        at,
        "does not match ^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$",
    )?;
    Ok(())
}

fn check_origin_object_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_18, v),
        at,
        "does not match ^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$",
    )?;
    Ok(())
}

fn check_parent_continuation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("continued" | "replaced"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_pause_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("memory" | "filesystem_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_pause_retention(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("archived" | "node_local"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_peer_held(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    refuse(missing(v, "holders"), at, "missing field holders")?;
    for (k1007, x1008) in v.as_object().into_iter().flatten() {
        let at1009 = &At::Key(at, k1007);
        match k1007.as_str() {
            "root" => {
                check_blob_digest(x1008, at1009)?;
            }
            "holders" => {
                refuse(!(x1008.is_array()), at1009, "not array")?;
                refuse(items_below(x1008, 1), at1009, "fewer than 1 items")?;
                refuse(items_above(x1008, 16), at1009, "more than 16 items")?;
                refuse(!unique(x1008), at1009, "items repeat")?;
                for (i, x1010) in x1008.as_array().into_iter().flatten().enumerate() {
                    let at1011 = &At::Index(at1009, i);
                    check_node_instance_key(x1010, at1011)?;
                }
            }
            _ => {
                return at1009.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_peer_holder(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "endpoint_id"), at, "missing field endpoint_id")?;
    refuse(
        missing(v, "direct_addresses"),
        at,
        "missing field direct_addresses",
    )?;
    for (k1012, x1013) in v.as_object().into_iter().flatten() {
        let at1014 = &At::Key(at, k1012);
        match k1012.as_str() {
            "instance" => {
                check_node_instance_key(x1013, at1014)?;
            }
            "endpoint_id" => {
                refuse(!(x1013.is_string()), at1014, "not string")?;
                refuse(chars_below(x1013, 1), at1014, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1013, 256),
                    at1014,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1013.is_array()), at1014, "not array")?;
                refuse(items_above(x1013, 32), at1014, "more than 32 items")?;
                for (i, x1015) in x1013.as_array().into_iter().flatten().enumerate() {
                    let at1016 = &At::Index(at1014, i);
                    refuse(!(x1015.is_string()), at1016, "not string")?;
                }
            }
            _ => {
                return at1014.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pending_anchor_expectation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1017, x1018) in v.as_object().into_iter().flatten() {
        let at1019 = &At::Key(at, k1017);
        match k1017.as_str() {
            "kind" => {
                refuse(!(x1018.is_string()), at1019, "not string")?;
                refuse(
                    !(matches!(x1018.as_str(), Some("pending"))),
                    at1019,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1018, at1019)?;
            }
            "tenancy" => {
                check_tenancy(x1018, at1019)?;
            }
            "operation_id" => {
                check_operation_id(x1018, at1019)?;
            }
            _ => {
                return at1019.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pending_restore(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    refuse(missing(v, "assigned_at"), at, "missing field assigned_at")?;
    for (k1020, x1021) in v.as_object().into_iter().flatten() {
        let at1022 = &At::Key(at, k1020);
        match k1020.as_str() {
            "artifact_id" => {
                check_artifact_id(x1021, at1022)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1021, at1022)?;
            }
            "source" => {
                check_node_instance_key(x1021, at1022)?;
            }
            "resume_mode" => {
                check_resume_mode(x1021, at1022)?;
            }
            "operation_id" => {
                check_operation_id(x1021, at1022)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1021)), at1022, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1021)), at1022, "not integer")?;
            }
            _ => {
                return at1022.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_published_image(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "role"), at, "missing field role")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "filesystem"), at, "missing field filesystem")?;
    refuse(
        missing(v, "object_compression"),
        at,
        "missing field object_compression",
    )?;
    for (k1023, x1024) in v.as_object().into_iter().flatten() {
        let at1025 = &At::Key(at, k1023);
        match k1023.as_str() {
            "role" => {
                check_published_image_role(x1024, at1025)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1024, at1025)?;
            }
            "filesystem" => {
                check_template_filesystem(x1024, at1025)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1024, at1025).is_ok())
                    + usize::from(x1024.is_null());
                refuse(
                    matched != 1,
                    at1025,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1025.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_published_image_role(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("disk" | "upper" | "lower" | "metadata"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_published_startup_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "snapshot_artifact_id"),
        at,
        "missing field snapshot_artifact_id",
    )?;
    refuse(missing(v, "snapshot_of"), at, "missing field snapshot_of")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    for (k1026, x1027) in v.as_object().into_iter().flatten() {
        let at1028 = &At::Key(at, k1026);
        match k1026.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1027, at1028)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1027, at1028)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1027)), at1028, "not integer")?;
                refuse(below(x1027, 1), at1028, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1027)), at1028, "not integer")?;
                refuse(below(x1027, 128), at1028, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1027, at1028)?;
            }
            _ => {
                return at1028.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1029, x1030) in v.as_object().into_iter().flatten() {
        let at1031 = &At::Key(at, k1029);
        match k1029.as_str() {
            "digest" => {
                check_node_image_digest(x1030, at1031)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1030)), at1031, "not integer")?;
                refuse(below(x1030, 1), at1031, "below 1")?;
            }
            "copy" => {
                refuse(!(x1030.is_string()), at1031, "not string")?;
                refuse(!fits(&RE_4, x1030), at1031, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1031.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1032, x1033) in v.as_object().into_iter().flatten() {
        let at1034 = &At::Key(at, k1032);
        match k1032.as_str() {
            "toolkits" => {
                refuse(!(x1033.is_array()), at1034, "not array")?;
                for (i, x1035) in x1033.as_array().into_iter().flatten().enumerate() {
                    let at1036 = &At::Index(at1034, i);
                    check_pushed_toolkit(x1035, at1036)?;
                }
            }
            _ => {
                return at1034.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1037) in v.as_array().into_iter().flatten().enumerate() {
        let at1038 = &At::Index(at, i);
        check_remote_memory_backend(x1037, at1038)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1039) in v.as_array().into_iter().flatten().enumerate() {
        let at1040 = &At::Index(at, i);
        check_rootfs_realization(x1039, at1040)?;
    }
    Ok(())
}

fn check_quota_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("off" | "approx"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_range_discovery_coverage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "providers"), at, "missing field providers")?;
    refuse(missing(v, "partial"), at, "missing field partial")?;
    refuse(
        missing(v, "publication_root"),
        at,
        "missing field publication_root",
    )?;
    refuse(
        missing(v, "blob_document"),
        at,
        "missing field blob_document",
    )?;
    for (k1041, x1042) in v.as_object().into_iter().flatten() {
        let at1043 = &At::Key(at, k1041);
        match k1041.as_str() {
            "publication_root" => {
                refuse(!(x1042.is_boolean()), at1043, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1042.is_boolean()), at1043, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1042.is_string()), at1043, "not string")?;
                refuse(!fits(&RE_1, x1042), at1043, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1042.is_array()), at1043, "not array")?;
                refuse(items_above(x1042, 8), at1043, "more than 8 items")?;
                for (i, x1044) in x1042.as_array().into_iter().flatten().enumerate() {
                    let at1045 = &At::Index(at1043, i);
                    check_range_provider_hint(x1044, at1045)?;
                }
            }
            "partial" => {
                refuse(!(x1042.is_boolean()), at1043, "not boolean")?;
                refuse(!(x1042.as_bool() == Some(true)), at1043, "not true")?;
            }
            _ => {
                return at1043.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_discovery_interest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "blob"), at, "missing field blob")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "publication_root"),
        at,
        "missing field publication_root",
    )?;
    refuse(
        missing(v, "blob_document"),
        at,
        "missing field blob_document",
    )?;
    for (k1046, x1047) in v.as_object().into_iter().flatten() {
        let at1048 = &At::Key(at, k1046);
        match k1046.as_str() {
            "publication_root" => {
                refuse(!(x1047.is_boolean()), at1048, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1047.is_boolean()), at1048, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1047, at1048).is_ok())
                    + usize::from(x1047.is_null());
                refuse(
                    matched != 1,
                    at1048,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1047.is_string()), at1048, "not string")?;
                refuse(!fits(&RE_1, x1047), at1048, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1047, at1048).is_ok())
                    + usize::from(x1047.is_null());
                refuse(
                    matched != 1,
                    at1048,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1047.is_string()), at1048, "not string")?;
                refuse(chars_below(x1047, 1), at1048, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1047, 240),
                    at1048,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1047, at1048).is_ok())
                    + usize::from(x1047.is_null());
                refuse(
                    matched != 1,
                    at1048,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1048.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_discovery_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "consumer_endpoint"),
        at,
        "missing field consumer_endpoint",
    )?;
    refuse(missing(v, "interests"), at, "missing field interests")?;
    refuse(
        missing(v, "member_cursor"),
        at,
        "missing field member_cursor",
    )?;
    for (k1049, x1050) in v.as_object().into_iter().flatten() {
        let at1051 = &At::Key(at, k1049);
        match k1049.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1050.is_string()), at1051, "not string")?;
                refuse(chars_below(x1050, 1), at1051, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1050, 256),
                    at1051,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1050.is_string() || x1050.is_null()),
                    at1051,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1050, 256),
                    at1051,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1050.is_string() || x1050.is_null()),
                    at1051,
                    "not string or null",
                )?;
                refuse(chars_above(x1050, 64), at1051, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1050.is_array()), at1051, "not array")?;
                refuse(items_above(x1050, 64), at1051, "more than 64 items")?;
                for (i, x1052) in x1050.as_array().into_iter().flatten().enumerate() {
                    let at1053 = &At::Index(at1051, i);
                    check_range_discovery_interest(x1052, at1053)?;
                }
            }
            _ => {
                return at1051.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_discovery_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "interests"), at, "missing field interests")?;
    refuse(missing(v, "members"), at, "missing field members")?;
    refuse(
        missing(v, "members_generation"),
        at,
        "missing field members_generation",
    )?;
    refuse(
        missing(v, "members_expire_at_unix_seconds"),
        at,
        "missing field members_expire_at_unix_seconds",
    )?;
    refuse(
        missing(v, "next_member_cursor"),
        at,
        "missing field next_member_cursor",
    )?;
    for (k1054, x1055) in v.as_object().into_iter().flatten() {
        let at1056 = &At::Key(at, k1054);
        match k1054.as_str() {
            "members_generation" => {
                refuse(!(x1055.is_string()), at1056, "not string")?;
                refuse(chars_below(x1055, 1), at1056, "shorter than 1 characters")?;
                refuse(chars_above(x1055, 64), at1056, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1055)), at1056, "not integer")?;
                refuse(below(x1055, 0), at1056, "below 0")?;
            }
            "members" => {
                refuse(!(x1055.is_array()), at1056, "not array")?;
                refuse(items_above(x1055, 256), at1056, "more than 256 items")?;
                for (i, x1057) in x1055.as_array().into_iter().flatten().enumerate() {
                    let at1058 = &At::Index(at1056, i);
                    check_range_peer_member(x1057, at1058)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1055.is_string() || x1055.is_null()),
                    at1056,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1055, 256),
                    at1056,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1055.is_array()), at1056, "not array")?;
                refuse(items_above(x1055, 64), at1056, "more than 64 items")?;
                for (i, x1059) in x1055.as_array().into_iter().flatten().enumerate() {
                    let at1060 = &At::Index(at1056, i);
                    check_range_discovery_coverage(x1059, at1060)?;
                }
            }
            _ => {
                return at1056.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_peer_member(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "identity"), at, "missing field identity")?;
    refuse(
        missing(v, "expires_at_unix_seconds"),
        at,
        "missing field expires_at_unix_seconds",
    )?;
    for (k1061, x1062) in v.as_object().into_iter().flatten() {
        let at1063 = &At::Key(at, k1061);
        match k1061.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1062, at1063)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1062)), at1063, "not integer")?;
                refuse(below(x1062, 0), at1063, "below 0")?;
            }
            _ => {
                return at1063.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_range_provider_hint(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "identity"), at, "missing field identity")?;
    refuse(
        missing(v, "direct_addresses"),
        at,
        "missing field direct_addresses",
    )?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "sequence"), at, "missing field sequence")?;
    refuse(
        missing(v, "available_read_permits"),
        at,
        "missing field available_read_permits",
    )?;
    refuse(
        missing(v, "available_buffer_bytes"),
        at,
        "missing field available_buffer_bytes",
    )?;
    refuse(
        missing(v, "expires_at_unix_seconds"),
        at,
        "missing field expires_at_unix_seconds",
    )?;
    for (k1064, x1065) in v.as_object().into_iter().flatten() {
        let at1066 = &At::Key(at, k1064);
        match k1064.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1065, at1066)?;
            }
            "direct_addresses" => {
                refuse(!(x1065.is_array()), at1066, "not array")?;
                refuse(items_above(x1065, 32), at1066, "more than 32 items")?;
                for (i, x1067) in x1065.as_array().into_iter().flatten().enumerate() {
                    let at1068 = &At::Index(at1066, i);
                    refuse(!(x1067.is_string()), at1068, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1065.is_string()), at1066, "not string")?;
                refuse(
                    !fits(&RE_19, x1065),
                    at1066,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1065.is_string()), at1066, "not string")?;
                refuse(
                    !fits(&RE_19, x1065),
                    at1066,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 0), at1066, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 0), at1066, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1065)), at1066, "not integer")?;
                refuse(below(x1065, 0), at1066, "below 0")?;
            }
            _ => {
                return at1066.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_readiness_probe(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_exec_readiness(v, at).is_ok())
        + usize::from(check_tcp_readiness(v, at).is_ok())
        + usize::from(check_http_readiness(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_ready_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "object_url"), at, "missing field object_url")?;
    refuse(
        missing(v, "object_access_expires_at"),
        at,
        "missing field object_access_expires_at",
    )?;
    for (k1069, x1070) in v.as_object().into_iter().flatten() {
        let at1071 = &At::Key(at, k1069);
        match k1069.as_str() {
            "artifact_id" => {
                check_artifact_id(x1070, at1071)?;
            }
            "kind" => {
                check_artifact_kind(x1070, at1071)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1070, at1071)?;
            }
            "tenant_id" => {
                check_tenant_id(x1070, at1071)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1070.is_string()), at1071, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1070.is_string()), at1071, "not string")?;
                refuse(chars_below(x1070, 1), at1071, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1070, at1071)?;
            }
            "agent_wire" => {
                check_agent_wire(x1070, at1071)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1070, at1071).is_ok())
                    + usize::from(x1070.is_null());
                refuse(
                    matched != 1,
                    at1071,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1070, at1071)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1070) || x1070.is_null()),
                    at1071,
                    "not integer or null",
                )?;
                refuse(below(x1070, 1), at1071, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1070) || x1070.is_null()),
                    at1071,
                    "not integer or null",
                )?;
                refuse(below(x1070, 1), at1071, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1070) || x1070.is_null()),
                    at1071,
                    "not integer or null",
                )?;
                refuse(below(x1070, 1), at1071, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
                refuse(below(x1070, 1), at1071, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1070.is_string()), at1071, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1070, at1071).is_ok())
                    + usize::from(x1070.is_null());
                refuse(
                    matched != 1,
                    at1071,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1070, at1071).is_ok())
                    + usize::from(x1070.is_null());
                refuse(
                    matched != 1,
                    at1071,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1070.is_array()), at1071, "not array")?;
                refuse(items_above(x1070, 8), at1071, "more than 8 items")?;
                for (i, x1072) in x1070.as_array().into_iter().flatten().enumerate() {
                    let at1073 = &At::Index(at1071, i);
                    check_peer_holder(x1072, at1073)?;
                }
            }
            _ => {
                return at1071.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reap_lease(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "granted"), at, "missing field granted")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    refuse(
        missing(v, "observer_resumed_at"),
        at,
        "missing field observer_resumed_at",
    )?;
    for (k1074, x1075) in v.as_object().into_iter().flatten() {
        let at1076 = &At::Key(at, k1074);
        match k1074.as_str() {
            "cell_id" => {
                refuse(!(x1075.is_string()), at1076, "not string")?;
            }
            "granted" => {
                refuse(!(x1075.is_boolean()), at1076, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1075.is_string()), at1076, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1075)), at1076, "not integer")?;
                refuse(below(x1075, 1), at1076, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1075)), at1076, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1075)), at1076, "not integer")?;
            }
            _ => {
                return at1076.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_reap_lease_claim(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(
        missing(v, "lease_ttl_secs"),
        at,
        "missing field lease_ttl_secs",
    )?;
    for (k1077, x1078) in v.as_object().into_iter().flatten() {
        let at1079 = &At::Key(at, k1077);
        match k1077.as_str() {
            "holder" => {
                refuse(!(x1078.is_string()), at1079, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1078)), at1079, "not integer")?;
                refuse(below(x1078, 1), at1079, "below 1")?;
                refuse(above(x1078, 300), at1079, "above 300")?;
            }
            _ => {
                return at1079.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_recovery_binding(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1080, x1081) in v.as_object().into_iter().flatten() {
        let at1082 = &At::Key(at, k1080);
        match k1080.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1081, at1082)?;
            }
            "tenancy" => {
                check_tenancy(x1081, at1082)?;
            }
            "operation_id" => {
                check_operation_id(x1081, at1082)?;
            }
            _ => {
                return at1082.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_redis_degrade_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("local_rate_limit" | "fail_closed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_registered_startup_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(
        missing(v, "ready_revision"),
        at,
        "missing field ready_revision",
    )?;
    refuse(missing(v, "object_url"), at, "missing field object_url")?;
    for (k1083, x1084) in v.as_object().into_iter().flatten() {
        let at1085 = &At::Key(at, k1083);
        match k1083.as_str() {
            "artifact_id" => {
                check_artifact_id(x1084, at1085)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1084, at1085)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1084.is_string()), at1085, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1084.is_string()), at1085, "not string")?;
                refuse(chars_below(x1084, 1), at1085, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1084, at1085)?;
            }
            "agent_wire" => {
                check_agent_wire(x1084, at1085)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1084, at1085)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1084)), at1085, "not integer")?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1084)), at1085, "not integer")?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1084)), at1085, "not integer")?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1084)), at1085, "not integer")?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1084.is_string()), at1085, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1084, at1085).is_ok())
                    + usize::from(x1084.is_null());
                refuse(
                    matched != 1,
                    at1085,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1084, at1085).is_ok())
                    + usize::from(x1084.is_null());
                refuse(
                    matched != 1,
                    at1085,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1085.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_registered_template_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "startups"), at, "missing field startups")?;
    refuse(missing(v, "level"), at, "missing field level")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    for (k1086, x1087) in v.as_object().into_iter().flatten() {
        let at1088 = &At::Key(at, k1086);
        match k1086.as_str() {
            "runtime" => {
                check_template_runtime(x1087, at1088)?;
            }
            "artifact_id" => {
                check_artifact_id(x1087, at1088)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1087, at1088)?;
            }
            "origin" => {
                refuse(!(x1087.is_string()), at1088, "not string")?;
                refuse(chars_below(x1087, 1), at1088, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1087, 128),
                    at1088,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1087.is_string()), at1088, "not string")?;
                refuse(chars_below(x1087, 1), at1088, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1087.is_array()), at1088, "not array")?;
                refuse(items_above(x1087, 4096), at1088, "more than 4096 items")?;
                for (i, x1089) in x1087.as_array().into_iter().flatten().enumerate() {
                    let at1090 = &At::Index(at1088, i);
                    check_object_copy_ref(x1089, at1090)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1087.is_array()), at1088, "not array")?;
                refuse(items_above(x1087, 5), at1088, "more than 5 items")?;
                for (i, x1091) in x1087.as_array().into_iter().flatten().enumerate() {
                    let at1092 = &At::Index(at1088, i);
                    refuse(!(x1091.is_object()), at1092, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1087, at1088)?;
            }
            "startups" => {
                refuse(!(x1087.is_array()), at1088, "not array")?;
                refuse(items_above(x1087, 8), at1088, "more than 8 items")?;
                for (i, x1093) in x1087.as_array().into_iter().flatten().enumerate() {
                    let at1094 = &At::Index(at1088, i);
                    check_registered_startup_ref(x1093, at1094)?;
                }
            }
            "level" => {
                check_distribution_level(x1087, at1088)?;
            }
            "flat_disk" => {
                refuse(!(x1087.is_boolean()), at1088, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1087.is_boolean()), at1088, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1087, at1088)?;
            }
            "kernel" => {
                check_tools_kernel(x1087, at1088)?;
            }
            "mount_slots" => {
                refuse(!(x1087.is_array()), at1088, "not array")?;
                refuse(items_above(x1087, 16), at1088, "more than 16 items")?;
                for (i, x1095) in x1087.as_array().into_iter().flatten().enumerate() {
                    let at1096 = &At::Index(at1088, i);
                    check_template_mount_slot(x1095, at1096)?;
                }
            }
            _ => {
                return at1088.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_remote_memory_backend(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("device"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_below(v, 1), at, "fewer than 1 items")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1097) in v.as_array().into_iter().flatten().enumerate() {
        let at1098 = &At::Index(at, i);
        check_remote_memory_backend(x1097, at1098)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1099, x1100) in v.as_object().into_iter().flatten() {
        let at1101 = &At::Key(at, k1099);
        match k1099.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1100, at1101)?;
            }
            "stale" => {
                refuse(!(x1100.is_array()), at1101, "not array")?;
                refuse(items_above(x1100, 4096), at1101, "more than 4096 items")?;
                for (i, x1102) in x1100.as_array().into_iter().flatten().enumerate() {
                    let at1103 = &At::Index(at1101, i);
                    check_origin_object_name(x1102, at1103)?;
                }
            }
            _ => {
                return at1101.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_commit_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("committed" | "stale" | "pending" | "superseded" | "deleted" | "stale_copies")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_replica_commit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "round"), at, "missing field round")?;
    refuse(missing(v, "artifact"), at, "missing field artifact")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "restore_spec"), at, "missing field restore_spec")?;
    refuse(missing(v, "expires_at"), at, "missing field expires_at")?;
    for (k1104, x1105) in v.as_object().into_iter().flatten() {
        let at1106 = &At::Key(at, k1104);
        match k1104.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1105, at1106)?;
            }
            "tenancy" => {
                check_tenancy(x1105, at1106)?;
            }
            "round" => {
                refuse(!(is_integer(x1105)), at1106, "not integer")?;
                refuse(below(x1105, 1), at1106, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1105, at1106)?;
            }
            "artifact" => {
                check_archive_artifact(x1105, at1106)?;
            }
            "resume_mode" => {
                check_resume_mode(x1105, at1106)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1105, at1106)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1105)), at1106, "not integer")?;
            }
            _ => {
                return at1106.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_period_secs(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 30), at, "below 30")?;
    Ok(())
}

fn check_replica_release_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1107, x1108) in v.as_object().into_iter().flatten() {
        let at1109 = &At::Key(at, k1107);
        match k1107.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1108, at1109)?;
            }
            _ => {
                return at1109.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_replica_release_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("released" | "superseded"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_replica_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    for (k1110, x1111) in v.as_object().into_iter().flatten() {
        let at1112 = &At::Key(at, k1110);
        match k1110.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1111, at1112)?;
            }
            "tenancy" => {
                check_tenancy(x1111, at1112)?;
            }
            _ => {
                return at1112.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_requested_completion(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "archive_committed"
                    | "children_terminal"
                    | "children_terminal_and_artifact_ready"
                    | "artifact_ready"
                    | "template_registered"
                    | "migration_settled"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_resource_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    for (k1113, x1114) in v.as_object().into_iter().flatten() {
        let at1115 = &At::Key(at, k1113);
        match k1113.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 1), at1115, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 1), at1115, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 1), at1115, "below 1")?;
            }
            _ => {
                return at1115.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restart_application_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "expected_epoch"),
        at,
        "missing field expected_epoch",
    )?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(
        missing(v, "expected_generation"),
        at,
        "missing field expected_generation",
    )?;
    for (k1116, x1117) in v.as_object().into_iter().flatten() {
        let at1118 = &At::Key(at, k1116);
        match k1116.as_str() {
            "operation_id" => {
                refuse(!(x1117.is_string()), at1118, "not string")?;
                refuse(!fits(&RE_4, x1117), at1118, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1117.is_string()), at1118, "not string")?;
                refuse(!fits(&RE_4, x1117), at1118, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 0), at1118, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 100), at1118, "below 100")?;
                refuse(above(x1117, 1860000), at1118, "above 1860000")?;
            }
            _ => {
                return at1118.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_restore_activation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("run" | "pause"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_restore_expiry(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("fresh" | "inherited"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_restore_format(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "family"), at, "missing field family")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    for (k1119, x1120) in v.as_object().into_iter().flatten() {
        let at1121 = &At::Key(at, k1119);
        match k1119.as_str() {
            "family" => {
                refuse(!(x1120.is_string()), at1121, "not string")?;
                refuse(chars_below(x1120, 1), at1121, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1120, 512),
                    at1121,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1120)), at1121, "not integer")?;
                refuse(below(x1120, 0), at1121, "below 0")?;
            }
            "virt" => {
                check_virt(x1120, at1121)?;
            }
            _ => {
                return at1121.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resume_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(
        missing(v, "expect_artifact_id"),
        at,
        "missing field expect_artifact_id",
    )?;
    refuse(
        missing(v, "expect_tenancy"),
        at,
        "missing field expect_tenancy",
    )?;
    refuse(missing(v, "target"), at, "missing field target")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k1122, x1123) in v.as_object().into_iter().flatten() {
        let at1124 = &At::Key(at, k1122);
        match k1122.as_str() {
            "command" => {
                refuse(!(x1123.is_string()), at1124, "not string")?;
                refuse(
                    !(matches!(x1123.as_str(), Some("resume"))),
                    at1124,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1123, at1124)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1123, at1124)?;
            }
            "target" => {
                check_node_instance_key(x1123, at1124)?;
            }
            "operation_id" => {
                check_operation_id(x1123, at1124)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1123)), at1124, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1123, at1124)?;
            }
            _ => {
                return at1124.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_resume_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("memory_restore" | "cold_boot"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_revert_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1125, x1126) in v.as_object().into_iter().flatten() {
        let at1127 = &At::Key(at, k1125);
        match k1125.as_str() {
            "command" => {
                refuse(!(x1126.is_string()), at1127, "not string")?;
                refuse(
                    !(matches!(x1126.as_str(), Some("revert"))),
                    at1127,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1126, at1127)?;
            }
            "tenancy" => {
                check_tenancy(x1126, at1127)?;
            }
            "operation_id" => {
                check_operation_id(x1126, at1127)?;
            }
            _ => {
                return at1127.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_chain_base(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "layers"), at, "missing field layers")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    refuse(missing(v, "image_size"), at, "missing field image_size")?;
    for (k1128, x1129) in v.as_object().into_iter().flatten() {
        let at1130 = &At::Key(at, k1128);
        match k1128.as_str() {
            "layers" => {
                refuse(!(is_integer(x1129)), at1130, "not integer")?;
                refuse(below(x1129, 0), at1130, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1129, at1130)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1129)), at1130, "not integer")?;
                refuse(below(x1129, 1), at1130, "below 1")?;
            }
            _ => {
                return at1130.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_chain_ref(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "document_digest"),
        at,
        "missing field document_digest",
    )?;
    for (k1131, x1132) in v.as_object().into_iter().flatten() {
        let at1133 = &At::Key(at, k1131);
        match k1131.as_str() {
            "document_digest" => {
                check_manifest_digest(x1132, at1133)?;
            }
            _ => {
                return at1133.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_rootfs_realization(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("served" | "assembled"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_below(v, 1), at, "fewer than 1 items")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1134) in v.as_array().into_iter().flatten().enumerate() {
        let at1135 = &At::Index(at, i);
        check_rootfs_realization(x1134, at1135)?;
    }
    Ok(())
}

fn check_sandbox_anchor(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_active_anchor(v, at).is_ok())
        + usize::from(check_archived_anchor(v, at).is_ok())
        + usize::from(check_deleted_anchor(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_sandbox_anchor_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "anchors"), at, "missing field anchors")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1136, x1137) in v.as_object().into_iter().flatten() {
        let at1138 = &At::Key(at, k1136);
        match k1136.as_str() {
            "anchors" => {
                refuse(!(x1137.is_array()), at1138, "not array")?;
                for (i, x1139) in x1137.as_array().into_iter().flatten().enumerate() {
                    let at1140 = &At::Index(at1138, i);
                    check_sandbox_anchor(x1139, at1140)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1137, at1138).is_ok())
                    + usize::from(x1137.is_null());
                refuse(
                    matched != 1,
                    at1138,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1138.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_class(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("latency_sensitive" | "best_effort"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_diagnostics(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "samples"), at, "missing field samples")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1141, x1142) in v.as_object().into_iter().flatten() {
        let at1143 = &At::Key(at, k1141);
        match k1141.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1142, at1143)?;
            }
            "samples" => {
                refuse(!(x1142.is_array()), at1143, "not array")?;
                for (i, x1144) in x1142.as_array().into_iter().flatten().enumerate() {
                    let at1145 = &At::Index(at1143, i);
                    check_sandbox_diagnostics_sample(x1144, at1145)?;
                }
            }
            "truncated" => {
                refuse(!(x1142.is_boolean()), at1143, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1142.is_array()), at1143, "not array")?;
                for (i, x1146) in x1142.as_array().into_iter().flatten().enumerate() {
                    let at1147 = &At::Index(at1143, i);
                    check_sandbox_sentry_report(x1146, at1147)?;
                }
            }
            _ => {
                return at1143.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_instance(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "disk_mib"), at, "missing field disk_mib")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k1148, x1149) in v.as_object().into_iter().flatten() {
        let at1150 = &At::Key(at, k1148);
        match k1148.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1149)), at1150, "not integer")?;
                refuse(below(x1149, 1), at1150, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1149)), at1150, "not integer")?;
                refuse(below(x1149, 1), at1150, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1149)), at1150, "not integer")?;
                refuse(below(x1149, 1), at1150, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1149, at1150)?;
            }
            "template_ref" => {
                refuse(!(x1149.is_string()), at1150, "not string")?;
            }
            _ => {
                return at1150.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1151, x1152) in v.as_object().into_iter().flatten() {
        let at1153 = &At::Key(at, k1151);
        match k1151.as_str() {
            "enabled" => {
                refuse(!(x1152.is_boolean()), at1153, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 1), at1153, "below 1")?;
                refuse(above(x1152, 60), at1153, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 1), at1153, "below 1")?;
                refuse(above(x1152, 32), at1153, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 0), at1153, "below 0")?;
                refuse(above(x1152, 100), at1153, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1152.is_boolean()), at1153, "not boolean")?;
            }
            _ => {
                return at1153.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_sample(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "stored_at_ms"), at, "missing field stored_at_ms")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "sample"), at, "missing field sample")?;
    for (k1154, x1155) in v.as_object().into_iter().flatten() {
        let at1156 = &At::Key(at, k1154);
        match k1154.as_str() {
            "execution_id" => {
                refuse(!(x1155.is_string()), at1156, "not string")?;
                refuse(!fits(&RE_4, x1155), at1156, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
                refuse(below(x1155, 0), at1156, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1155, at1156)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1155, at1156)?;
            }
            _ => {
                return at1156.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_end_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "disk_pressure"
                    | "oom_killed"
                    | "vmm_exited"
                    | "hook_aborted"
                    | "backing_lost"
                    | "host_lost"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_envd_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_count"), at, "missing field cpu_count")?;
    refuse(missing(v, "cpu_used_pct"), at, "missing field cpu_used_pct")?;
    refuse(missing(v, "mem_total"), at, "missing field mem_total")?;
    refuse(missing(v, "mem_used"), at, "missing field mem_used")?;
    for (k1157, x1158) in v.as_object().into_iter().flatten() {
        let at1159 = &At::Key(at, k1157);
        match k1157.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1158)), at1159, "not integer")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1158.is_number()), at1159, "not number")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1158)), at1159, "not integer")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1158)), at1159, "not integer")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1158)), at1159, "not integer")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1158)), at1159, "not integer")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1158)), at1159, "not integer")?;
                refuse(below(x1158, 0), at1159, "below 0")?;
            }
            _ => {
                return at1159.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_guest_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "uptime_us"), at, "missing field uptime_us")?;
    refuse(
        missing(v, "process_count"),
        at,
        "missing field process_count",
    )?;
    refuse(missing(v, "load1_milli"), at, "missing field load1_milli")?;
    refuse(
        missing(v, "mem_total_bytes"),
        at,
        "missing field mem_total_bytes",
    )?;
    refuse(
        missing(v, "mem_available_bytes"),
        at,
        "missing field mem_available_bytes",
    )?;
    refuse(missing(v, "oom_kills"), at, "missing field oom_kills")?;
    refuse(
        missing(v, "recent_oom_kills"),
        at,
        "missing field recent_oom_kills",
    )?;
    refuse(missing(v, "supervised"), at, "missing field supervised")?;
    for (k1160, x1161) in v.as_object().into_iter().flatten() {
        let at1162 = &At::Key(at, k1160);
        match k1160.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 0), at1162, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1161.is_array()), at1162, "not array")?;
                refuse(items_above(x1161, 32), at1162, "more than 32 items")?;
                for (i, x1163) in x1161.as_array().into_iter().flatten().enumerate() {
                    let at1164 = &At::Index(at1162, i);
                    check_guest_oom_kill(x1163, at1164)?;
                }
            }
            "supervised" => {
                refuse(!(x1161.is_array()), at1162, "not array")?;
                refuse(items_above(x1161, 32), at1162, "more than 32 items")?;
                for (i, x1165) in x1161.as_array().into_iter().flatten().enumerate() {
                    let at1166 = &At::Index(at1162, i);
                    check_guest_supervised_command(x1165, at1166)?;
                }
            }
            "hooks" => {
                refuse(!(x1161.is_array()), at1162, "not array")?;
                refuse(items_above(x1161, 2), at1162, "more than 2 items")?;
                for (i, x1167) in x1161.as_array().into_iter().flatten().enumerate() {
                    let at1168 = &At::Index(at1162, i);
                    check_guest_hook_run(x1167, at1168)?;
                }
            }
            _ => {
                return at1162.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1169, x1170) in v.as_object().into_iter().flatten() {
        let at1171 = &At::Key(at, k1169);
        match k1169.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1170)), at1171, "not integer")?;
                refuse(below(x1170, 0), at1171, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1170)), at1171, "not integer")?;
                refuse(below(x1170, 0), at1171, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1170)), at1171, "not integer")?;
                refuse(below(x1170, 0), at1171, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1170)), at1171, "not integer")?;
                refuse(below(x1170, 0), at1171, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1170)), at1171, "not integer")?;
                refuse(below(x1170, 0), at1171, "below 0")?;
            }
            _ => {
                return at1171.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_20, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1172, x1173) in v.as_object().into_iter().flatten() {
        let at1174 = &At::Key(at, k1172);
        match k1172.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1173, at1174).is_ok())
                    + usize::from(x1173.is_null());
                refuse(
                    matched != 1,
                    at1174,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1173, at1174).is_ok())
                    + usize::from(x1173.is_null());
                refuse(
                    matched != 1,
                    at1174,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1174.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1175, x1176) in v.as_object().into_iter().flatten() {
        let at1177 = &At::Key(at, k1175);
        match k1175.as_str() {
            "early_kill" => {
                refuse(!(x1176.is_boolean()), at1177, "not boolean")?;
            }
            _ => {
                return at1177.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_mount_access(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("read_only" | "exclusive" | "shared_write"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_network_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "to_guest_bytes"),
        at,
        "missing field to_guest_bytes",
    )?;
    refuse(
        missing(v, "to_guest_packets"),
        at,
        "missing field to_guest_packets",
    )?;
    refuse(
        missing(v, "from_guest_bytes"),
        at,
        "missing field from_guest_bytes",
    )?;
    refuse(
        missing(v, "from_guest_packets"),
        at,
        "missing field from_guest_packets",
    )?;
    refuse(missing(v, "since_ms"), at, "missing field since_ms")?;
    for (k1178, x1179) in v.as_object().into_iter().flatten() {
        let at1180 = &At::Key(at, k1178);
        match k1178.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1179)), at1180, "not integer")?;
                refuse(below(x1179, 0), at1180, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1179)), at1180, "not integer")?;
                refuse(below(x1179, 0), at1180, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1179)), at1180, "not integer")?;
                refuse(below(x1179, 0), at1180, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1179)), at1180, "not integer")?;
                refuse(below(x1179, 0), at1180, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1179)), at1180, "not integer")?;
                refuse(below(x1179, 0), at1180, "below 0")?;
            }
            _ => {
                return at1180.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_progress(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("running_source" | "archive_committed"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_restore_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "limits"), at, "missing field limits")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(
        missing(v, "effective_lifecycle"),
        at,
        "missing field effective_lifecycle",
    )?;
    refuse(
        missing(v, "effective_network"),
        at,
        "missing field effective_network",
    )?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1181, x1182) in v.as_object().into_iter().flatten() {
        let at1183 = &At::Key(at, k1181);
        match k1181.as_str() {
            "template_ref" => {
                refuse(!(x1182.is_string()), at1183, "not string")?;
                refuse(chars_below(x1182, 1), at1183, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1182, 256),
                    at1183,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1182, at1183)?;
            }
            "backend" => {
                check_node_backend(x1182, at1183)?;
            }
            "cpu_template" => {
                refuse(!(x1182.is_string()), at1183, "not string")?;
                refuse(chars_below(x1182, 1), at1183, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1182, at1183)?;
            }
            "class" => {
                check_sandbox_class(x1182, at1183)?;
            }
            "limits" => {
                check_sandbox_limits(x1182, at1183)?;
            }
            "labels" => {
                refuse(!(x1182.is_object()), at1183, "not object")?;
                for (k1184, x1185) in x1182.as_object().into_iter().flatten() {
                    let at1186 = &At::Key(at1183, k1184);
                    refuse(!(x1185.is_string()), at1186, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1182, at1183)?;
            }
            "effective_network" => {
                check_node_effective_network(x1182, at1183)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
                refuse(below(x1182, 0), at1183, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
                refuse(below(x1182, 0), at1183, "below 0")?;
                refuse(above(x1182, 4294967294), at1183, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1182, at1183)?;
            }
            "env" => {
                refuse(!(x1182.is_object()), at1183, "not object")?;
                refuse(fields_above(x1182, 256), at1183, "more than 256 fields")?;
                for (k1187, x1188) in x1182.as_object().into_iter().flatten() {
                    let at1189 = &At::Key(at1183, k1187);
                    refuse(!(x1188.is_string()), at1189, "not string")?;
                    refuse(
                        chars_above(x1188, 32768),
                        at1189,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1182)), at1183, "not integer")?;
                refuse(below(x1182, 1), at1183, "below 1")?;
                refuse(above(x1182, 32), at1183, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1182, at1183)?;
            }
            "mounts" => {
                refuse(!(x1182.is_array()), at1183, "not array")?;
                refuse(items_above(x1182, 64), at1183, "more than 64 items")?;
                for (i, x1190) in x1182.as_array().into_iter().flatten().enumerate() {
                    let at1191 = &At::Index(at1183, i);
                    check_node_mount_declaration(x1190, at1191)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1182, at1183)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1182.is_array()), at1183, "not array")?;
                refuse(items_above(x1182, 8), at1183, "more than 8 items")?;
                for (i, x1192) in x1182.as_array().into_iter().flatten().enumerate() {
                    let at1193 = &At::Index(at1183, i);
                    check_node_toolkit_mount(x1192, at1193)?;
                }
            }
            "export_path" => {
                refuse(!(x1182.is_string()), at1183, "not string")?;
                refuse(chars_below(x1182, 2), at1183, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1182, 4096),
                    at1183,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1182.is_array()), at1183, "not array")?;
                refuse(items_above(x1182, 16), at1183, "more than 16 items")?;
                for (i, x1194) in x1182.as_array().into_iter().flatten().enumerate() {
                    let at1195 = &At::Index(at1183, i);
                    check_node_export(x1194, at1195)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1182, at1183)?;
            }
            _ => {
                return at1183.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dump(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "launcher"), at, "missing field launcher")?;
    refuse(missing(v, "log"), at, "missing field log")?;
    refuse(missing(v, "health"), at, "missing field health")?;
    for (k1196, x1197) in v.as_object().into_iter().flatten() {
        let at1198 = &At::Key(at, k1196);
        match k1196.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1197, at1198)?;
            }
            "container" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
                refuse(
                    chars_above(x1197, 1024),
                    at1198,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
                refuse(
                    chars_above(x1197, 1048576),
                    at1198,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
                refuse(
                    chars_above(x1197, 65536),
                    at1198,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1197, at1198)?;
            }
            "error" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
                refuse(
                    chars_above(x1197, 1024),
                    at1198,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1198.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1199, x1200) in v.as_object().into_iter().flatten() {
        let at1201 = &At::Key(at, k1199);
        match k1199.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1200, at1201)?;
            }
            "sentries" => {
                refuse(!(x1200.is_array()), at1201, "not array")?;
                refuse(items_above(x1200, 64), at1201, "more than 64 items")?;
                for (i, x1202) in x1200.as_array().into_iter().flatten().enumerate() {
                    let at1203 = &At::Index(at1201, i);
                    check_sandbox_sentry_dump(x1202, at1203)?;
                }
            }
            _ => {
                return at1201.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1204, x1205) in v.as_object().into_iter().flatten() {
        let at1206 = &At::Key(at, k1204);
        match k1204.as_str() {
            "containers" => {
                refuse(!(x1205.is_array()), at1206, "not array")?;
                refuse(items_above(x1205, 64), at1206, "more than 64 items")?;
                for (i, x1207) in x1205.as_array().into_iter().flatten().enumerate() {
                    let at1208 = &At::Index(at1206, i);
                    refuse(!(x1207.is_string()), at1208, "not string")?;
                    refuse(
                        chars_above(x1207, 1024),
                        at1208,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1206.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_health(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    refuse(missing(v, "table_busy"), at, "missing field table_busy")?;
    refuse(
        missing(v, "async_stuck_ms"),
        at,
        "missing field async_stuck_ms",
    )?;
    refuse(missing(v, "stuck"), at, "missing field stuck")?;
    for (k1209, x1210) in v.as_object().into_iter().flatten() {
        let at1211 = &At::Key(at, k1209);
        match k1209.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1210.is_boolean()), at1211, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1210.is_array()), at1211, "not array")?;
                refuse(items_above(x1210, 1024), at1211, "more than 1024 items")?;
                for (i, x1212) in x1210.as_array().into_iter().flatten().enumerate() {
                    let at1213 = &At::Index(at1211, i);
                    check_sandbox_sentry_stuck(x1212, at1213)?;
                }
            }
            _ => {
                return at1211.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_launcher(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("agent" | "oci"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_sandbox_sentry_metric(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(missing(v, "value"), at, "missing field value")?;
    for (k1214, x1215) in v.as_object().into_iter().flatten() {
        let at1216 = &At::Key(at, k1214);
        match k1214.as_str() {
            "name" => {
                refuse(!(x1215.is_string()), at1216, "not string")?;
                refuse(
                    chars_above(x1215, 128),
                    at1216,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1215.is_string()), at1216, "not string")?;
                refuse(
                    !(matches!(x1215.as_str(), Some("counter" | "gauge"))),
                    at1216,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1215.is_object()), at1216, "not object")?;
                for (k1217, x1218) in x1215.as_object().into_iter().flatten() {
                    let at1219 = &At::Key(at1216, k1217);
                    refuse(!(x1218.is_string()), at1219, "not string")?;
                    refuse(
                        chars_above(x1218, 256),
                        at1219,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1215)), at1216, "not integer")?;
                refuse(below(x1215, 0), at1216, "below 0")?;
            }
            _ => {
                return at1216.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_report(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "stored_at_ms"), at, "missing field stored_at_ms")?;
    refuse(missing(v, "launcher"), at, "missing field launcher")?;
    refuse(missing(v, "log"), at, "missing field log")?;
    refuse(
        missing(v, "log_dropped_bytes"),
        at,
        "missing field log_dropped_bytes",
    )?;
    refuse(missing(v, "metrics"), at, "missing field metrics")?;
    refuse(missing(v, "health"), at, "missing field health")?;
    for (k1220, x1221) in v.as_object().into_iter().flatten() {
        let at1222 = &At::Key(at, k1220);
        match k1220.as_str() {
            "execution_id" => {
                refuse(!(x1221.is_string()), at1222, "not string")?;
                refuse(!fits(&RE_4, x1221), at1222, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1221, at1222)?;
            }
            "container" => {
                refuse(!(x1221.is_string()), at1222, "not string")?;
                refuse(
                    chars_above(x1221, 1024),
                    at1222,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1221.is_string()), at1222, "not string")?;
                refuse(
                    chars_above(x1221, 65536),
                    at1222,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1221.is_array()), at1222, "not array")?;
                refuse(items_above(x1221, 4096), at1222, "more than 4096 items")?;
                for (i, x1223) in x1221.as_array().into_iter().flatten().enumerate() {
                    let at1224 = &At::Index(at1222, i);
                    check_sandbox_sentry_metric(x1223, at1224)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1221, at1222)?;
            }
            "error" => {
                refuse(!(x1221.is_string()), at1222, "not string")?;
                refuse(
                    chars_above(x1221, 1024),
                    at1222,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1222.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1225, x1226) in v.as_object().into_iter().flatten() {
        let at1227 = &At::Key(at, k1225);
        match k1225.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1226)), at1227, "not integer")?;
                refuse(below(x1226, 0), at1227, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1226)), at1227, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1226)), at1227, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1226)), at1227, "not integer")?;
            }
            "comm" => {
                refuse(!(x1226.is_string()), at1227, "not string")?;
                refuse(chars_above(x1226, 64), at1227, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1226)), at1227, "not integer")?;
                refuse(below(x1226, 0), at1227, "below 0")?;
            }
            "request" => {
                refuse(!(x1226.is_string()), at1227, "not string")?;
                refuse(chars_above(x1226, 64), at1227, "longer than 64 characters")?;
            }
            _ => {
                return at1227.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(
        missing(v, "sampled_at_ms"),
        at,
        "missing field sampled_at_ms",
    )?;
    refuse(missing(v, "host"), at, "missing field host")?;
    for (k1228, x1229) in v.as_object().into_iter().flatten() {
        let at1230 = &At::Key(at, k1228);
        match k1228.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1229, at1230)?;
            }
            "execution_id" => {
                check_execution_id(x1229, at1230)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1229)), at1230, "not integer")?;
                refuse(below(x1229, 0), at1230, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1229, at1230)?;
            }
            "network" => {
                check_sandbox_network_usage(x1229, at1230)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1229, at1230)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1229, at1230)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1229)), at1230, "not integer")?;
                refuse(below(x1229, 0), at1230, "below 0")?;
            }
            _ => {
                return at1230.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_artifact_descriptor(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(
        missing(v, "compatibility_fingerprint"),
        at,
        "missing field compatibility_fingerprint",
    )?;
    refuse(missing(v, "cpu_template"), at, "missing field cpu_template")?;
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
    )?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    refuse(
        missing(v, "boot_fingerprint"),
        at,
        "missing field boot_fingerprint",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1231, x1232) in v.as_object().into_iter().flatten() {
        let at1233 = &At::Key(at, k1231);
        match k1231.as_str() {
            "artifact_id" => {
                check_artifact_id(x1232, at1233)?;
            }
            "tenant_id" => {
                check_tenant_id(x1232, at1233)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1232.is_string()), at1233, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1232.is_string()), at1233, "not string")?;
                refuse(chars_below(x1232, 1), at1233, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1232, at1233)?;
            }
            "agent_wire" => {
                check_agent_wire(x1232, at1233)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1232, at1233).is_ok())
                    + usize::from(x1232.is_null());
                refuse(
                    matched != 1,
                    at1233,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1232, at1233)?;
            }
            "origin" => {
                check_node_instance_key(x1232, at1233)?;
            }
            "operation_id" => {
                check_operation_id(x1232, at1233)?;
            }
            _ => {
                return at1233.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1234, x1235) in v.as_object().into_iter().flatten() {
        let at1236 = &At::Key(at, k1234);
        match k1234.as_str() {
            "key_id" => {
                refuse(!(x1235.is_string()), at1236, "not string")?;
                refuse(
                    !fits(&RE_21, x1235),
                    at1236,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1235.is_string()), at1236, "not string")?;
                refuse(chars_below(x1235, 38), at1236, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1235, 131072),
                    at1236,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_22, x1235),
                    at1236,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1236.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_served_from(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("warm" | "snapshot" | "template"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_snapshot_reuse(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("once" | "many"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_startup_snapshot_of(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("source" | "version"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_store_archive_abandon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "abandon"), at, "missing field abandon")?;
    for (k1237, x1238) in v.as_object().into_iter().flatten() {
        let at1239 = &At::Key(at, k1237);
        match k1237.as_str() {
            "caller" => {
                check_node_instance_key(x1238, at1239)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1238, at1239)?;
            }
            _ => {
                return at1239.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1240, x1241) in v.as_object().into_iter().flatten() {
        let at1242 = &At::Key(at, k1240);
        match k1240.as_str() {
            "caller" => {
                check_node_instance_key(x1241, at1242)?;
            }
            "commit" => {
                check_archive_commit_request(x1241, at1242)?;
            }
            _ => {
                return at1242.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1243, x1244) in v.as_object().into_iter().flatten() {
        let at1245 = &At::Key(at, k1243);
        match k1243.as_str() {
            "templates" => {
                refuse(!(x1244.is_array()), at1245, "not array")?;
                refuse(items_above(x1244, 1024), at1245, "more than 1024 items")?;
                for (i, x1246) in x1244.as_array().into_iter().flatten().enumerate() {
                    let at1247 = &At::Index(at1245, i);
                    check_registered_template_ref(x1246, at1247)?;
                }
            }
            _ => {
                return at1245.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1248, x1249) in v.as_object().into_iter().flatten() {
        let at1250 = &At::Key(at, k1248);
        match k1248.as_str() {
            "caller" => {
                check_node_instance_key(x1249, at1250)?;
            }
            "request" => {
                check_handoff_commit_request(x1249, at1250)?;
            }
            _ => {
                return at1250.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1251, x1252) in v.as_object().into_iter().flatten() {
        let at1253 = &At::Key(at, k1251);
        match k1251.as_str() {
            "caller" => {
                check_node_instance_key(x1252, at1253)?;
            }
            "commit" => {
                check_replica_commit_request(x1252, at1253)?;
            }
            _ => {
                return at1253.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1254, x1255) in v.as_object().into_iter().flatten() {
        let at1256 = &At::Key(at, k1254);
        match k1254.as_str() {
            "caller" => {
                check_node_instance_key(x1255, at1256)?;
            }
            "release" => {
                check_replica_release_request(x1255, at1256)?;
            }
            _ => {
                return at1256.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_distribution(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reader"), at, "missing field reader")?;
    refuse(missing(v, "distribution"), at, "missing field distribution")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    for (k1257, x1258) in v.as_object().into_iter().flatten() {
        let at1259 = &At::Key(at, k1257);
        match k1257.as_str() {
            "reader" => {
                check_tenant_id(x1258, at1259)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1258, at1259).is_ok())
                    + usize::from(x1258.is_null());
                refuse(
                    matched != 1,
                    at1259,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1258.is_boolean()), at1259, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1258.is_boolean()), at1259, "not boolean")?;
            }
            _ => {
                return at1259.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_page_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_store_template_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1260, x1261) in v.as_object().into_iter().flatten() {
        let at1262 = &At::Key(at, k1260);
        match k1260.as_str() {
            "templates" => {
                refuse(!(x1261.is_array()), at1262, "not array")?;
                for (i, x1263) in x1261.as_array().into_iter().flatten().enumerate() {
                    let at1264 = &At::Index(at1262, i);
                    check_store_template_record(x1263, at1264)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1261, at1262).is_ok())
                    + usize::from(x1261.is_null());
                refuse(
                    matched != 1,
                    at1262,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1262.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1265, x1266) in v.as_object().into_iter().flatten() {
        let at1267 = &At::Key(at, k1265);
        match k1265.as_str() {
            "objects" => {
                refuse(!(x1266.is_array()), at1267, "not array")?;
                refuse(items_below(x1266, 1), at1267, "fewer than 1 items")?;
                refuse(items_above(x1266, 64), at1267, "more than 64 items")?;
                for (i, x1268) in x1266.as_array().into_iter().flatten().enumerate() {
                    let at1269 = &At::Index(at1267, i);
                    check_origin_object_name(x1268, at1269)?;
                }
            }
            _ => {
                return at1267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    refuse(missing(v, "distribution"), at, "missing field distribution")?;
    refuse(missing(v, "flat_disk"), at, "missing field flat_disk")?;
    refuse(missing(v, "flat_memory"), at, "missing field flat_memory")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "created"), at, "missing field created")?;
    refuse(missing(v, "start"), at, "missing field start")?;
    refuse(missing(v, "startups"), at, "missing field startups")?;
    refuse(
        missing(v, "startup_artifacts"),
        at,
        "missing field startup_artifacts",
    )?;
    for (k1270, x1271) in v.as_object().into_iter().flatten() {
        let at1272 = &At::Key(at, k1270);
        match k1270.as_str() {
            "runtime" => {
                check_template_runtime(x1271, at1272)?;
            }
            "artifact_id" => {
                check_artifact_id(x1271, at1272)?;
            }
            "owner" => {
                check_tenant_id(x1271, at1272)?;
            }
            "name" => {
                refuse(!(x1271.is_string()), at1272, "not string")?;
                refuse(
                    !fits(&RE_23, x1271),
                    at1272,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
                refuse(below(x1271, 1), at1272, "below 1")?;
                refuse(above(x1271, 4294967295), at1272, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1271, at1272)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1271, at1272)?;
            }
            "origin" => {
                refuse(!(x1271.is_string()), at1272, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1271.is_string()), at1272, "not string")?;
                refuse(chars_below(x1271, 1), at1272, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 4096), at1272, "more than 4096 items")?;
                for (i, x1273) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1274 = &At::Index(at1272, i);
                    check_object_copy_ref(x1273, at1274)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 5), at1272, "more than 5 items")?;
                for (i, x1275) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1276 = &At::Index(at1272, i);
                    refuse(!(x1275.is_object()), at1276, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
                refuse(below(x1271, 0), at1272, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1271, at1272).is_ok())
                    + usize::from(x1271.is_null());
                refuse(
                    matched != 1,
                    at1272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
            }
            "created" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1271, at1272).is_ok())
                    + usize::from(x1271.is_null());
                refuse(
                    matched != 1,
                    at1272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 8), at1272, "more than 8 items")?;
                for (i, x1277) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1278 = &At::Index(at1272, i);
                    check_template_startup(x1277, at1278)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 8), at1272, "more than 8 items")?;
                for (i, x1279) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1280 = &At::Index(at1272, i);
                    check_internal_artifact_record(x1279, at1280)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 16), at1272, "more than 16 items")?;
                for (i, x1281) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1282 = &At::Index(at1272, i);
                    check_template_mount_slot(x1281, at1282)?;
                }
            }
            "tools" => {
                check_template_tools(x1271, at1272)?;
            }
            _ => {
                return at1272.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "created_by"), at, "missing field created_by")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(
        missing(v, "manifest_digest"),
        at,
        "missing field manifest_digest",
    )?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    refuse(
        missing(v, "durable_location"),
        at,
        "missing field durable_location",
    )?;
    refuse(
        missing(v, "object_digests"),
        at,
        "missing field object_digests",
    )?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    refuse(missing(v, "virtual_size"), at, "missing field virtual_size")?;
    for (k1283, x1284) in v.as_object().into_iter().flatten() {
        let at1285 = &At::Key(at, k1283);
        match k1283.as_str() {
            "runtime" => {
                check_template_runtime(x1284, at1285)?;
            }
            "artifact_id" => {
                check_artifact_id(x1284, at1285)?;
            }
            "owner" => {
                check_tenant_id(x1284, at1285)?;
            }
            "name" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(
                    !fits(&RE_23, x1284),
                    at1285,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
            }
            "backend" => {
                check_node_backend(x1284, at1285)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1284, at1285)?;
            }
            "origin" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(chars_below(x1284, 1), at1285, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1284, 128),
                    at1285,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(chars_below(x1284, 1), at1285, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 4096), at1285, "more than 4096 items")?;
                refuse(!unique(x1284), at1285, "items repeat")?;
                for (i, x1286) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1287 = &At::Index(at1285, i);
                    check_manifest_digest(x1286, at1287)?;
                }
            }
            "copies" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 4096), at1285, "more than 4096 items")?;
                for (i, x1288) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1289 = &At::Index(at1285, i);
                    check_object_copy_ref(x1288, at1289)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 5), at1285, "more than 5 items")?;
                for (i, x1290) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1291 = &At::Index(at1285, i);
                    refuse(!(x1290.is_object()), at1291, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1284)), at1285, "not integer")?;
                refuse(below(x1284, 0), at1285, "below 0")?;
            }
            "grants" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 1024), at1285, "more than 1024 items")?;
                refuse(!unique(x1284), at1285, "items repeat")?;
                for (i, x1292) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1293 = &At::Index(at1285, i);
                    check_tenant_id(x1292, at1293)?;
                }
            }
            "start" => {
                check_template_start(x1284, at1285)?;
            }
            "startup" => {
                check_template_startup(x1284, at1285)?;
            }
            "mount_slots" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 16), at1285, "more than 16 items")?;
                for (i, x1294) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1295 = &At::Index(at1285, i);
                    check_template_mount_slot(x1294, at1295)?;
                }
            }
            "verified" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 64), at1285, "more than 64 items")?;
                refuse(!unique(x1284), at1285, "items repeat")?;
                for (i, x1296) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1297 = &At::Index(at1285, i);
                    check_origin_object_name(x1296, at1297)?;
                }
            }
            "tools_release" => {
                check_tools_release_name(x1284, at1285)?;
            }
            _ => {
                return at1285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_startup_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    refuse(missing(v, "startup"), at, "missing field startup")?;
    for (k1298, x1299) in v.as_object().into_iter().flatten() {
        let at1300 = &At::Key(at, k1298);
        match k1298.as_str() {
            "owner" => {
                check_tenant_id(x1299, at1300)?;
            }
            "template" => {
                check_artifact_id(x1299, at1300)?;
            }
            "startup" => {
                check_template_startup(x1299, at1300)?;
            }
            _ => {
                return at1300.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1301, x1302) in v.as_object().into_iter().flatten() {
        let at1303 = &At::Key(at, k1301);
        match k1301.as_str() {
            "id" => {
                check_artifact_id(x1302, at1303)?;
            }
            "tenant_id" => {
                check_tenant_id(x1302, at1303)?;
            }
            "state" => {
                check_store_toolkit_state(x1302, at1303)?;
            }
            "description" => {
                refuse(!(x1302.is_string()), at1303, "not string")?;
                refuse(
                    chars_above(x1302, 1024),
                    at1303,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1302, at1303)?;
            }
            "pushed" => {
                refuse(!(x1302.is_boolean()), at1303, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1302, at1303)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1302)), at1303, "not integer")?;
                refuse(below(x1302, 1), at1303, "below 1")?;
            }
            "error" => {
                refuse(!(x1302.is_string()), at1303, "not string")?;
                refuse(
                    chars_above(x1302, 4096),
                    at1303,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1302, at1303)?;
            }
            "copy" => {
                refuse(!(x1302.is_string()), at1303, "not string")?;
                refuse(!fits(&RE_4, x1302), at1303, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1302)), at1303, "not integer")?;
            }
            _ => {
                return at1303.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1304, x1305) in v.as_object().into_iter().flatten() {
        let at1306 = &At::Key(at, k1304);
        match k1304.as_str() {
            "description" => {
                refuse(!(x1305.is_string()), at1306, "not string")?;
                refuse(
                    chars_above(x1305, 1024),
                    at1306,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1305, at1306)?;
            }
            "pushed" => {
                refuse(!(x1305.is_boolean()), at1306, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1305, at1306)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 1), at1306, "below 1")?;
            }
            "origin" => {
                refuse(!(x1305.is_string()), at1306, "not string")?;
                refuse(chars_below(x1305, 1), at1306, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1305, 256),
                    at1306,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1305.is_string()), at1306, "not string")?;
                refuse(
                    chars_above(x1305, 4096),
                    at1306,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1306.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1307, x1308) in v.as_object().into_iter().flatten() {
        let at1309 = &At::Key(at, k1307);
        match k1307.as_str() {
            "epoch" => {
                check_feed_epoch(x1308, at1309)?;
            }
            "revision" => {
                refuse(!(is_integer(x1308)), at1309, "not integer")?;
                refuse(below(x1308, 0), at1309, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1308.is_array()), at1309, "not array")?;
                for (i, x1310) in x1308.as_array().into_iter().flatten().enumerate() {
                    let at1311 = &At::Index(at1309, i);
                    check_store_toolkit(x1310, at1311)?;
                }
            }
            "hosts" => {
                refuse(!(x1308.is_array()), at1309, "not array")?;
                refuse(items_above(x1308, 256), at1309, "more than 256 items")?;
                for (i, x1312) in x1308.as_array().into_iter().flatten().enumerate() {
                    let at1313 = &At::Index(at1309, i);
                    check_toolkit_host(x1312, at1313)?;
                }
            }
            _ => {
                return at1309.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("building" | "ready" | "failed" | "deleted")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_store_warm_failure_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "failure"), at, "missing field failure")?;
    for (k1314, x1315) in v.as_object().into_iter().flatten() {
        let at1316 = &At::Key(at, k1314);
        match k1314.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1315, at1316).is_ok())
                    + usize::from(x1315.is_null());
                refuse(
                    matched != 1,
                    at1316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1316.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_warm_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    refuse(missing(v, "last_failure"), at, "missing field last_failure")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k1317, x1318) in v.as_object().into_iter().flatten() {
        let at1319 = &At::Key(at, k1317);
        match k1317.as_str() {
            "tenant_id" => {
                check_tenant_id(x1318, at1319)?;
            }
            "id" => {
                check_warm_profile_id(x1318, at1319)?;
            }
            "source" => {
                check_warm_source(x1318, at1319)?;
            }
            "count" => {
                refuse(!(is_integer(x1318)), at1319, "not integer")?;
                refuse(below(x1318, 1), at1319, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1318)), at1319, "not integer")?;
                refuse(below(x1318, 0), at1319, "below 0")?;
            }
            "network" => {
                check_network_input(x1318, at1319)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1318, at1319).is_ok())
                    + usize::from(x1318.is_null());
                refuse(
                    matched != 1,
                    at1319,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1318)), at1319, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1318)), at1319, "not integer")?;
            }
            _ => {
                return at1319.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_warm_profile_set(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    refuse(missing(v, "budget"), at, "missing field budget")?;
    for (k1320, x1321) in v.as_object().into_iter().flatten() {
        let at1322 = &At::Key(at, k1320);
        match k1320.as_str() {
            "source" => {
                check_warm_source(x1321, at1322)?;
            }
            "count" => {
                refuse(!(is_integer(x1321)), at1322, "not integer")?;
                refuse(below(x1321, 1), at1322, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1321)), at1322, "not integer")?;
                refuse(below(x1321, 0), at1322, "below 0")?;
            }
            "network" => {
                check_network_input(x1321, at1322)?;
            }
            "budget" => {
                refuse(!(is_integer(x1321)), at1322, "not integer")?;
                refuse(below(x1321, 0), at1322, "below 0")?;
            }
            _ => {
                return at1322.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1323, x1324) in v.as_object().into_iter().flatten() {
        let at1325 = &At::Key(at, k1323);
        match k1323.as_str() {
            "kind" => {
                refuse(!(x1324.is_string()), at1325, "not string")?;
                refuse(
                    !(matches!(x1324.as_str(), Some("tcp"))),
                    at1325,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1324)), at1325, "not integer")?;
                refuse(below(x1324, 1), at1325, "below 1")?;
                refuse(above(x1324, 65535), at1325, "above 65535")?;
            }
            _ => {
                return at1325.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "reset"), at, "missing field reset")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "entries"), at, "missing field entries")?;
    refuse(missing(v, "complete"), at, "missing field complete")?;
    for (k1326, x1327) in v.as_object().into_iter().flatten() {
        let at1328 = &At::Key(at, k1326);
        match k1326.as_str() {
            "epoch" => {
                check_feed_epoch(x1327, at1328)?;
            }
            "reset" => {
                refuse(!(x1327.is_boolean()), at1328, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1327)), at1328, "not integer")?;
                refuse(below(x1327, 0), at1328, "below 0")?;
            }
            "entries" => {
                refuse(!(x1327.is_array()), at1328, "not array")?;
                for (i, x1329) in x1327.as_array().into_iter().flatten().enumerate() {
                    let at1330 = &At::Index(at1328, i);
                    check_template_catalog_entry(x1329, at1330)?;
                }
            }
            "complete" => {
                refuse(!(x1327.is_boolean()), at1328, "not boolean")?;
            }
            _ => {
                return at1328.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_entry(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "latest"), at, "missing field latest")?;
    refuse(
        missing(v, "ready_snapshot"),
        at,
        "missing field ready_snapshot",
    )?;
    for (k1331, x1332) in v.as_object().into_iter().flatten() {
        let at1333 = &At::Key(at, k1331);
        match k1331.as_str() {
            "owner" => {
                check_tenant_id(x1332, at1333)?;
            }
            "name" => {
                refuse(!(x1332.is_string()), at1333, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1332, at1333)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1332, at1333).is_ok())
                    + usize::from(x1332.is_null());
                refuse(
                    matched != 1,
                    at1333,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1333.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_page_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    Ok(())
}

fn check_template_catalog_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "generation"), at, "missing field generation")?;
    refuse(missing(v, "entries"), at, "missing field entries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1334, x1335) in v.as_object().into_iter().flatten() {
        let at1336 = &At::Key(at, k1334);
        match k1334.as_str() {
            "epoch" => {
                check_feed_epoch(x1335, at1336)?;
            }
            "generation" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
                refuse(below(x1335, 0), at1336, "below 0")?;
            }
            "entries" => {
                refuse(!(x1335.is_array()), at1336, "not array")?;
                for (i, x1337) in x1335.as_array().into_iter().flatten().enumerate() {
                    let at1338 = &At::Index(at1336, i);
                    check_template_catalog_entry(x1337, at1338)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1335, at1336).is_ok())
                    + usize::from(x1335.is_null());
                refuse(
                    matched != 1,
                    at1336,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1336.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_catalog_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    refuse(missing(v, "published"), at, "missing field published")?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k1339, x1340) in v.as_object().into_iter().flatten() {
        let at1341 = &At::Key(at, k1339);
        match k1339.as_str() {
            "record" => {
                check_store_template_record(x1340, at1341)?;
            }
            "published" => {
                refuse(!(x1340.is_boolean()), at1341, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1340.is_array()), at1341, "not array")?;
                refuse(items_above(x1340, 1024), at1341, "more than 1024 items")?;
                for (i, x1342) in x1340.as_array().into_iter().flatten().enumerate() {
                    let at1343 = &At::Index(at1341, i);
                    check_tenant_id(x1342, at1343)?;
                }
            }
            "ready" => {
                refuse(!(x1340.is_boolean()), at1341, "not boolean")?;
            }
            _ => {
                return at1341.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_disk_sectors(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "logical_sector_bytes"),
        at,
        "missing field logical_sector_bytes",
    )?;
    refuse(
        missing(v, "physical_sector_bytes"),
        at,
        "missing field physical_sector_bytes",
    )?;
    for (k1344, x1345) in v.as_object().into_iter().flatten() {
        let at1346 = &At::Key(at, k1344);
        match k1344.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1345)), at1346, "not integer")?;
                refuse(below(x1345, 1), at1346, "below 1")?;
            }
            _ => {
                return at1346.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_expiry_hook_abort(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("kill" | "filesystem_only"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_filesystem(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ext4" | "erofs" | "whole_disk"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_firmware(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sha256"), at, "missing field sha256")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "sha256" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
                refuse(!fits(&RE_1, x1348), at1349, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            _ => {
                return at1349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_firmware_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "firmware"), at, "missing field firmware")?;
    refuse(
        missing(v, "firmware_state"),
        at,
        "missing field firmware_state",
    )?;
    refuse(missing(v, "disk"), at, "missing field disk")?;
    for (k1350, x1351) in v.as_object().into_iter().flatten() {
        let at1352 = &At::Key(at, k1350);
        match k1350.as_str() {
            "kind" => {
                refuse(!(x1351.is_string()), at1352, "not string")?;
                refuse(
                    !(matches!(x1351.as_str(), Some("uefi"))),
                    at1352,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1351, at1352)?;
            }
            "firmware_state" => {
                refuse(!(x1351.is_string()), at1352, "not string")?;
                refuse(
                    !(matches!(x1351.as_str(), Some("volatile"))),
                    at1352,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1351, at1352)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1351, at1352)?;
            }
            _ => {
                return at1352.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_hook(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "action"), at, "missing field action")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "on_failure"), at, "missing field on_failure")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k1353, x1354) in v.as_object().into_iter().flatten() {
        let at1355 = &At::Key(at, k1353);
        match k1353.as_str() {
            "action" => {
                check_template_hook_action(x1354, at1355)?;
            }
            "mode" => {
                check_template_hook_mode(x1354, at1355)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1354, at1355)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1354)), at1355, "not integer")?;
                refuse(below(x1354, 100), at1355, "below 100")?;
                refuse(above(x1354, 600000), at1355, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1354, at1355)?;
            }
            _ => {
                return at1355.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_hook_action(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_exec_readiness(v, at).is_ok())
        + usize::from(check_http_readiness(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_template_hook_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("ignore" | "abort"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_hook_mode(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("sync" | "async"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_hooks(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1356, x1357) in v.as_object().into_iter().flatten() {
        let at1358 = &At::Key(at, k1356);
        match k1356.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1357, at1358)?;
            }
            "after_restore" => {
                check_template_hook(x1357, at1358)?;
            }
            _ => {
                return at1358.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1359, x1360) in v.as_object().into_iter().flatten() {
        let at1361 = &At::Key(at, k1359);
        match k1359.as_str() {
            "kind" => {
                refuse(!(x1360.is_string()), at1361, "not string")?;
                refuse(
                    !(matches!(x1360.as_str(), Some("linux_kernel"))),
                    at1361,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1361.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_liveness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    refuse(
        missing(v, "failure_threshold"),
        at,
        "missing field failure_threshold",
    )?;
    for (k1362, x1363) in v.as_object().into_iter().flatten() {
        let at1364 = &At::Key(at, k1362);
        match k1362.as_str() {
            "probe" => {
                check_template_liveness_probe(x1363, at1364)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1363)), at1364, "not integer")?;
                refuse(below(x1363, 1000), at1364, "below 1000")?;
                refuse(above(x1363, 600000), at1364, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1363)), at1364, "not integer")?;
                refuse(below(x1363, 100), at1364, "below 100")?;
                refuse(above(x1363, 60000), at1364, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1363)), at1364, "not integer")?;
                refuse(below(x1363, 1), at1364, "below 1")?;
                refuse(above(x1363, 100), at1364, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1363)), at1364, "not integer")?;
                refuse(below(x1363, 0), at1364, "below 0")?;
                refuse(above(x1363, 3600000), at1364, "above 3600000")?;
            }
            _ => {
                return at1364.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_liveness_probe(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_tcp_readiness(v, at).is_ok())
        + usize::from(check_http_readiness(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_template_mount_slot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "provider"), at, "missing field provider")?;
    refuse(missing(v, "access"), at, "missing field access")?;
    for (k1365, x1366) in v.as_object().into_iter().flatten() {
        let at1367 = &At::Key(at, k1365);
        match k1365.as_str() {
            "name" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(chars_above(x1366, 32), at1367, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x1366),
                    at1367,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(chars_below(x1366, 2), at1367, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1366, 4096),
                    at1367,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(chars_above(x1366, 64), at1367, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x1366),
                    at1367,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
                refuse(chars_below(x1366, 1), at1367, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1366, 256),
                    at1367,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1366, at1367)?;
            }
            "required" => {
                refuse(!(x1366.is_boolean()), at1367, "not boolean")?;
            }
            _ => {
                return at1367.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "os" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    !(matches!(
                        x1369.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1370,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    !(matches!(x1369.as_str(), Some("x86_64" | "aarch64"))),
                    at1370,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1370.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_publish_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "request" => {
                check_node_template_publish_request(x1372, at1373)?;
            }
            "backend" => {
                check_node_backend(x1372, at1373)?;
            }
            "name" => {
                refuse(!(x1372.is_string()), at1373, "not string")?;
                refuse(
                    !fits(&RE_23, x1372),
                    at1373,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1372, at1373)?;
            }
            "grants" => {
                refuse(!(x1372.is_array()), at1373, "not array")?;
                refuse(items_above(x1372, 1024), at1373, "more than 1024 items")?;
                refuse(!unique(x1372), at1373, "items repeat")?;
                for (i, x1374) in x1372.as_array().into_iter().flatten().enumerate() {
                    let at1375 = &At::Index(at1373, i);
                    check_tenant_id(x1374, at1375)?;
                }
            }
            "start" => {
                check_template_start(x1372, at1373)?;
            }
            "startup" => {
                check_published_startup_plan(x1372, at1373)?;
            }
            _ => {
                return at1373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probe"), at, "missing field probe")?;
    refuse(missing(v, "period_ms"), at, "missing field period_ms")?;
    refuse(missing(v, "timeout_secs"), at, "missing field timeout_secs")?;
    for (k1376, x1377) in v.as_object().into_iter().flatten() {
        let at1378 = &At::Key(at, k1376);
        match k1376.as_str() {
            "probe" => {
                check_readiness_probe(x1377, at1378)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1377)), at1378, "not integer")?;
                refuse(below(x1377, 100), at1378, "below 100")?;
                refuse(above(x1377, 60000), at1378, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1377)), at1378, "not integer")?;
                refuse(below(x1377, 1), at1378, "below 1")?;
                refuse(above(x1377, 1800), at1378, "above 1800")?;
            }
            _ => {
                return at1378.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_restart(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("never" | "on_failure" | "always"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_runtime(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "platform"), at, "missing field platform")?;
    refuse(missing(v, "boot"), at, "missing field boot")?;
    for (k1379, x1380) in v.as_object().into_iter().flatten() {
        let at1381 = &At::Key(at, k1379);
        match k1379.as_str() {
            "platform" => {
                check_template_platform(x1380, at1381)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1380, at1381).is_ok())
                    + usize::from(check_template_firmware_boot(x1380, at1381).is_ok());
                refuse(
                    matched != 1,
                    at1381,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1381.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1382, x1383) in v.as_object().into_iter().flatten() {
        let at1384 = &At::Key(at, k1382);
        match k1382.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            _ => {
                return at1384.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_start_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 4096), at, "longer than 4096 characters")?;
    Ok(())
}

fn check_template_start_m2(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 256), at, "longer than 256 characters")?;
    Ok(())
}

fn check_template_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    refuse(missing(v, "readiness"), at, "missing field readiness")?;
    for (k1385, x1386) in v.as_object().into_iter().flatten() {
        let at1387 = &At::Key(at, k1385);
        match k1385.as_str() {
            "stop" => {
                check_application_stop(x1386, at1387)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1386)), at1387, "not integer")?;
                refuse(below(x1386, 0), at1387, "below 0")?;
                refuse(above(x1386, 4294967294), at1387, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_below(x1386, 1), at1387, "fewer than 1 items")?;
                refuse(items_above(x1386, 256), at1387, "more than 256 items")?;
                for (i, x1388) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1389 = &At::Index(at1387, i);
                    refuse(!(x1388.is_string()), at1389, "not string")?;
                    refuse(chars_below(x1388, 1), at1389, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1388, 4096),
                        at1389,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1386.is_object()), at1387, "not object")?;
                refuse(fields_above(x1386, 128), at1387, "more than 128 fields")?;
                for (k1390, x1391) in x1386.as_object().into_iter().flatten() {
                    let at1392 = &At::Key(at1387, k1390);
                    refuse(!(x1391.is_string()), at1392, "not string")?;
                    refuse(
                        chars_above(x1391, 32768),
                        at1392,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1386, at1387).is_ok())
                    + usize::from(x1386.is_null());
                refuse(
                    matched != 1,
                    at1387,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1386, at1387).is_ok())
                    + usize::from(x1386.is_null());
                refuse(
                    matched != 1,
                    at1387,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1386, at1387)?;
            }
            "liveness" => {
                check_template_liveness(x1386, at1387)?;
            }
            "restart" => {
                check_template_restart(x1386, at1387)?;
            }
            "envd" => {
                refuse(!(x1386.is_boolean()), at1387, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1386.is_boolean()), at1387, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1386, at1387)?;
            }
            "disk_atime" => {
                check_disk_atime(x1386, at1387)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1386)), at1387, "not integer")?;
                refuse(below(x1386, 1), at1387, "below 1")?;
                refuse(above(x1386, 1048576), at1387, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1386, at1387)?;
            }
            _ => {
                return at1387.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "mem_mib"), at, "missing field mem_mib")?;
    refuse(missing(v, "network"), at, "missing field network")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "built_at"), at, "missing field built_at")?;
    refuse(missing(v, "producer"), at, "missing field producer")?;
    for (k1393, x1394) in v.as_object().into_iter().flatten() {
        let at1395 = &At::Key(at, k1393);
        match k1393.as_str() {
            "artifact_id" => {
                check_artifact_id(x1394, at1395)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1394)), at1395, "not integer")?;
                refuse(below(x1394, 1), at1395, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1394)), at1395, "not integer")?;
                refuse(below(x1394, 128), at1395, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1394, at1395)?;
            }
            "class" => {
                check_node_class(x1394, at1395)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1394.is_string()), at1395, "not string")?;
                refuse(
                    !fits(&RE_3, x1394),
                    at1395,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1394)), at1395, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1394, at1395)?;
            }
            _ => {
                return at1395.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_startup_producer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("source" | "start"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_template_target_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "accepted_fence"),
        at,
        "missing field accepted_fence",
    )?;
    refuse(
        missing(v, "accepted_revision"),
        at,
        "missing field accepted_revision",
    )?;
    refuse(missing(v, "refused"), at, "missing field refused")?;
    for (k1396, x1397) in v.as_object().into_iter().flatten() {
        let at1398 = &At::Key(at, k1396);
        match k1396.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1397)), at1398, "not integer")?;
                refuse(below(x1397, 1), at1398, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1397)), at1398, "not integer")?;
                refuse(below(x1397, 1), at1398, "below 1")?;
            }
            "refused" => {
                refuse(!(x1397.is_array()), at1398, "not array")?;
                refuse(items_above(x1397, 1024), at1398, "more than 1024 items")?;
                for (i, x1399) in x1397.as_array().into_iter().flatten().enumerate() {
                    let at1400 = &At::Index(at1398, i);
                    check_template_target_refusal(x1399, at1400)?;
                }
            }
            _ => {
                return at1398.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_push(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1401, x1402) in v.as_object().into_iter().flatten() {
        let at1403 = &At::Key(at, k1401);
        match k1401.as_str() {
            "fence" => {
                refuse(!(is_integer(x1402)), at1403, "not integer")?;
                refuse(below(x1402, 1), at1403, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1402)), at1403, "not integer")?;
                refuse(below(x1402, 1), at1403, "below 1")?;
            }
            "templates" => {
                refuse(!(x1402.is_array()), at1403, "not array")?;
                refuse(items_above(x1402, 1024), at1403, "more than 1024 items")?;
                for (i, x1404) in x1402.as_array().into_iter().flatten().enumerate() {
                    let at1405 = &At::Index(at1403, i);
                    check_registered_template_ref(x1404, at1405)?;
                }
            }
            "toolkits" => {
                refuse(!(x1402.is_array()), at1403, "not array")?;
                refuse(items_above(x1402, 8192), at1403, "more than 8192 items")?;
                for (i, x1406) in x1402.as_array().into_iter().flatten().enumerate() {
                    let at1407 = &At::Index(at1403, i);
                    check_pushed_toolkit(x1406, at1407)?;
                }
            }
            "tools" => {
                refuse(!(x1402.is_array()), at1403, "not array")?;
                refuse(items_above(x1402, 256), at1403, "more than 256 items")?;
                for (i, x1408) in x1402.as_array().into_iter().flatten().enumerate() {
                    let at1409 = &At::Index(at1403, i);
                    check_tools_image(x1408, at1409)?;
                }
            }
            "kernels" => {
                refuse(!(x1402.is_array()), at1403, "not array")?;
                refuse(items_above(x1402, 256), at1403, "more than 256 items")?;
                for (i, x1410) in x1402.as_array().into_iter().flatten().enumerate() {
                    let at1411 = &At::Index(at1403, i);
                    check_tools_kernel(x1410, at1411)?;
                }
            }
            _ => {
                return at1403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1412, x1413) in v.as_object().into_iter().flatten() {
        let at1414 = &At::Key(at, k1412);
        match k1412.as_str() {
            "artifact_id" => {
                check_artifact_id(x1413, at1414)?;
            }
            "reason" => {
                refuse(!(x1413.is_string()), at1414, "not string")?;
                refuse(
                    !(matches!(
                        x1413.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1414,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1414.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1415, x1416) in v.as_object().into_iter().flatten() {
        let at1417 = &At::Key(at, k1415);
        match k1415.as_str() {
            "release" => {
                check_tools_release_name(x1416, at1417)?;
            }
            "image" => {
                check_tools_image(x1416, at1417)?;
            }
            "kernel" => {
                check_tools_kernel(x1416, at1417)?;
            }
            _ => {
                return at1417.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1418, x1419) in v.as_object().into_iter().flatten() {
        let at1420 = &At::Key(at, k1418);
        match k1418.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1419)), at1420, "not integer")?;
                refuse(below(x1419, 1), at1420, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1419)), at1420, "not integer")?;
                refuse(below(x1419, 1), at1420, "below 1")?;
            }
            _ => {
                return at1420.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenancy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_24, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,19})$",
    )?;
    Ok(())
}

fn check_tenant_archived_count(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    for (k1421, x1422) in v.as_object().into_iter().flatten() {
        let at1423 = &At::Key(at, k1421);
        match k1421.as_str() {
            "tenant_id" => {
                check_tenant_id(x1422, at1423)?;
            }
            "archived" => {
                refuse(!(is_integer(x1422)), at1423, "not integer")?;
                refuse(below(x1422, 1), at1423, "below 1")?;
            }
            _ => {
                return at1423.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 8), at, "shorter than 8 characters")?;
    refuse(chars_above(v, 8), at, "longer than 8 characters")?;
    refuse(!fits(&RE_16, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_tenant_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 63), at, "longer than 63 characters")?;
    refuse(
        !fits(&RE_11, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_tenant_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "auth_epoch"), at, "missing field auth_epoch")?;
    refuse(missing(v, "revoked"), at, "missing field revoked")?;
    refuse(missing(v, "quota_mode"), at, "missing field quota_mode")?;
    refuse(missing(v, "quota_limit"), at, "missing field quota_limit")?;
    refuse(missing(v, "quota_margin"), at, "missing field quota_margin")?;
    refuse(
        missing(v, "redis_degrade"),
        at,
        "missing field redis_degrade",
    )?;
    refuse(
        missing(v, "local_bucket_capacity"),
        at,
        "missing field local_bucket_capacity",
    )?;
    refuse(
        missing(v, "local_refill_per_second"),
        at,
        "missing field local_refill_per_second",
    )?;
    refuse(
        missing(v, "archive_target"),
        at,
        "missing field archive_target",
    )?;
    refuse(
        missing(v, "archive_after_secs"),
        at,
        "missing field archive_after_secs",
    )?;
    refuse(
        missing(v, "artifact_sharing"),
        at,
        "missing field artifact_sharing",
    )?;
    refuse(missing(v, "fork_max"), at, "missing field fork_max")?;
    refuse(
        missing(v, "sandbox_vcpus_max"),
        at,
        "missing field sandbox_vcpus_max",
    )?;
    refuse(
        missing(v, "sandbox_mem_mib_max"),
        at,
        "missing field sandbox_mem_mib_max",
    )?;
    refuse(
        missing(v, "default_class"),
        at,
        "missing field default_class",
    )?;
    refuse(missing(v, "max_class"), at, "missing field max_class")?;
    refuse(
        missing(v, "remote_memory"),
        at,
        "missing field remote_memory",
    )?;
    refuse(missing(v, "rootfs"), at, "missing field rootfs")?;
    refuse(missing(v, "virt"), at, "missing field virt")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k1424, x1425) in v.as_object().into_iter().flatten() {
        let at1426 = &At::Key(at, k1424);
        match k1424.as_str() {
            "tenant_id" => {
                check_tenant_id(x1425, at1426)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 0), at1426, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1425, at1426)?;
            }
            "revoked" => {
                refuse(!(x1425.is_boolean()), at1426, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1425, at1426)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 0), at1426, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 0), at1426, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1425, at1426)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 0), at1426, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1425.is_number()), at1426, "not number")?;
                refuse(below(x1425, 0), at1426, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1425, at1426)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 0), at1426, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1425, at1426)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 1), at1426, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 1), at1426, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 1), at1426, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1425, at1426)?;
            }
            "max_class" => {
                check_sandbox_class(x1425, at1426)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1425, at1426)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1425, at1426)?;
            }
            "virt" => {
                check_tenant_virt(x1425, at1426)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1425, at1426)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
                refuse(below(x1425, 1), at1426, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1425)), at1426, "not integer")?;
            }
            _ => {
                return at1426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_policy_snapshot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "epoch"), at, "missing field epoch")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(
        missing(v, "template_generation"),
        at,
        "missing field template_generation",
    )?;
    refuse(missing(v, "policies"), at, "missing field policies")?;
    refuse(
        missing(v, "warm_profiles"),
        at,
        "missing field warm_profiles",
    )?;
    refuse(
        missing(v, "warm_templates"),
        at,
        "missing field warm_templates",
    )?;
    for (k1427, x1428) in v.as_object().into_iter().flatten() {
        let at1429 = &At::Key(at, k1427);
        match k1427.as_str() {
            "epoch" => {
                check_feed_epoch(x1428, at1429)?;
            }
            "revision" => {
                refuse(!(is_integer(x1428)), at1429, "not integer")?;
                refuse(below(x1428, 0), at1429, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1428)), at1429, "not integer")?;
                refuse(below(x1428, 0), at1429, "below 0")?;
            }
            "policies" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                for (i, x1430) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1431 = &At::Index(at1429, i);
                    check_tenant_policy(x1430, at1431)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                for (i, x1432) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1433 = &At::Index(at1429, i);
                    check_store_warm_profile(x1432, at1433)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                for (i, x1434) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1435 = &At::Index(at1429, i);
                    check_warm_template_view(x1434, at1435)?;
                }
            }
            _ => {
                return at1429.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1436, x1437) in v.as_object().into_iter().flatten() {
        let at1438 = &At::Key(at, k1436);
        match k1436.as_str() {
            "tenant_id" => {
                check_tenant_id(x1437, at1438)?;
            }
            "name" => {
                check_tenant_name(x1437, at1438)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1437)), at1438, "not integer")?;
            }
            _ => {
                return at1438.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1439, x1440) in v.as_object().into_iter().flatten() {
        let at1441 = &At::Key(at, k1439);
        match k1439.as_str() {
            "name" => {
                check_tenant_name(x1440, at1441)?;
            }
            _ => {
                return at1441.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_virt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("any" | "hardware" | "pvm"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_token_rate(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "burst_secs"), at, "missing field burst_secs")?;
    for (k1442, x1443) in v.as_object().into_iter().flatten() {
        let at1444 = &At::Key(at, k1442);
        match k1442.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1443) || x1443.is_null()),
                    at1444,
                    "not integer or null",
                )?;
                refuse(below(x1443, 1), at1444, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1443) || x1443.is_null()),
                    at1444,
                    "not integer or null",
                )?;
                refuse(below(x1443, 1), at1444, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1443)), at1444, "not integer")?;
                refuse(below(x1443, 1), at1444, "below 1")?;
                refuse(above(x1443, 3600), at1444, "above 3600")?;
            }
            _ => {
                return at1444.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1445, x1446) in v.as_object().into_iter().flatten() {
        let at1447 = &At::Key(at, k1445);
        match k1445.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1446, at1447)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1446, at1447)?;
            }
            _ => {
                return at1447.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_fail_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1448, x1449) in v.as_object().into_iter().flatten() {
        let at1450 = &At::Key(at, k1448);
        match k1448.as_str() {
            "operation_id" => {
                check_operation_id(x1449, at1450)?;
            }
            "error" => {
                refuse(!(x1449.is_string()), at1450, "not string")?;
                refuse(
                    chars_above(x1449, 4096),
                    at1450,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1450.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_host(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 253), at, "longer than 253 characters")?;
    refuse(
        !fits(&RE_25, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_toolkit_hosts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1451, x1452) in v.as_object().into_iter().flatten() {
        let at1453 = &At::Key(at, k1451);
        match k1451.as_str() {
            "hosts" => {
                refuse(!(x1452.is_array()), at1453, "not array")?;
                refuse(items_above(x1452, 256), at1453, "more than 256 items")?;
                refuse(!unique(x1452), at1453, "items repeat")?;
                for (i, x1454) in x1452.as_array().into_iter().flatten().enumerate() {
                    let at1455 = &At::Index(at1453, i);
                    check_toolkit_host(x1454, at1455)?;
                }
            }
            _ => {
                return at1453.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1456, x1457) in v.as_object().into_iter().flatten() {
        let at1458 = &At::Key(at, k1456);
        match k1456.as_str() {
            "tenant_id" => {
                check_tenant_id(x1457, at1458)?;
            }
            "pushed" => {
                refuse(!(x1457.is_boolean()), at1458, "not boolean")?;
            }
            _ => {
                return at1458.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_ready_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k1459, x1460) in v.as_object().into_iter().flatten() {
        let at1461 = &At::Key(at, k1459);
        match k1459.as_str() {
            "operation_id" => {
                check_operation_id(x1460, at1461)?;
            }
            "digest" => {
                check_node_image_digest(x1460, at1461)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1460)), at1461, "not integer")?;
                refuse(below(x1460, 1), at1461, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1460, at1461)?;
            }
            "origin" => {
                refuse(!(x1460.is_string()), at1461, "not string")?;
                refuse(chars_below(x1460, 1), at1461, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1460, 256),
                    at1461,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1461.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1462, x1463) in v.as_object().into_iter().flatten() {
        let at1464 = &At::Key(at, k1462);
        match k1462.as_str() {
            "description" => {
                refuse(!(x1463.is_string()), at1464, "not string")?;
                refuse(
                    chars_above(x1463, 1024),
                    at1464,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1463, at1464)?;
            }
            "pushed" => {
                refuse(!(x1463.is_boolean()), at1464, "not boolean")?;
            }
            _ => {
                return at1464.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_image(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "system"), at, "missing field system")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    refuse(missing(v, "flavor"), at, "missing field flavor")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "format"), at, "missing field format")?;
    refuse(missing(v, "agent_wire"), at, "missing field agent_wire")?;
    for (k1465, x1466) in v.as_object().into_iter().flatten() {
        let at1467 = &At::Key(at, k1465);
        match k1465.as_str() {
            "system" => {
                refuse(!(x1466.is_string()), at1467, "not string")?;
                refuse(
                    !(matches!(x1466.as_str(), Some("linux" | "windows" | "macos"))),
                    at1467,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1466.is_string()), at1467, "not string")?;
                refuse(
                    !(matches!(x1466.as_str(), Some("x86_64" | "aarch64"))),
                    at1467,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1466.is_string()), at1467, "not string")?;
                refuse(
                    !(matches!(x1466.as_str(), Some("plain" | "envd" | "agent"))),
                    at1467,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1466, at1467)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1466)), at1467, "not integer")?;
                refuse(below(x1466, 1), at1467, "below 1")?;
            }
            "format" => {
                refuse(!(x1466.is_string()), at1467, "not string")?;
                refuse(
                    !(matches!(x1466.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1467,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1466.is_string()), at1467, "not string")?;
                refuse(
                    !fits(&RE_5, x1466),
                    at1467,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1466, at1467)?;
            }
            "envd_version" => {
                check_envd_version(x1466, at1467)?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1466)), at1467, "not integer")?;
                refuse(below(x1466, 1), at1467, "below 1")?;
            }
            "copy" => {
                refuse(!(x1466.is_string()), at1467, "not string")?;
                refuse(!fits(&RE_4, x1466), at1467, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1467.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_kernel(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1468, x1469) in v.as_object().into_iter().flatten() {
        let at1470 = &At::Key(at, k1468);
        match k1468.as_str() {
            "architecture" => {
                refuse(!(x1469.is_string()), at1470, "not string")?;
                refuse(
                    !(matches!(x1469.as_str(), Some("x86_64" | "aarch64"))),
                    at1470,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1469.is_string()), at1470, "not string")?;
                refuse(
                    !(matches!(x1469.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1470,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1469, at1470)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1469)), at1470, "not integer")?;
                refuse(below(x1469, 1), at1470, "below 1")?;
            }
            "release" => {
                refuse(!(x1469.is_string()), at1470, "not string")?;
                refuse(chars_below(x1469, 1), at1470, "shorter than 1 characters")?;
                refuse(chars_above(x1469, 64), at1470, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_26, x1469),
                    at1470,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1469)), at1470, "not integer")?;
                refuse(below(x1469, 1), at1470, "below 1")?;
            }
            "copy" => {
                refuse(!(x1469.is_string()), at1470, "not string")?;
                refuse(!fits(&RE_4, x1469), at1470, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1470.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    for (k1471, x1472) in v.as_object().into_iter().flatten() {
        let at1473 = &At::Key(at, k1471);
        match k1471.as_str() {
            "name" => {
                check_tools_release_name(x1472, at1473)?;
            }
            "state" => {
                check_tools_release_state(x1472, at1473)?;
            }
            "images" => {
                refuse(!(x1472.is_array()), at1473, "not array")?;
                refuse(items_below(x1472, 1), at1473, "fewer than 1 items")?;
                refuse(items_above(x1472, 16), at1473, "more than 16 items")?;
                for (i, x1474) in x1472.as_array().into_iter().flatten().enumerate() {
                    let at1475 = &At::Index(at1473, i);
                    check_tools_image(x1474, at1475)?;
                }
            }
            "kernels" => {
                refuse(!(x1472.is_array()), at1473, "not array")?;
                refuse(items_above(x1472, 8), at1473, "more than 8 items")?;
                for (i, x1476) in x1472.as_array().into_iter().flatten().enumerate() {
                    let at1477 = &At::Index(at1473, i);
                    check_tools_kernel(x1476, at1477)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1472)), at1473, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1472)), at1473, "not integer")?;
                refuse(below(x1472, 1), at1473, "below 1")?;
            }
            _ => {
                return at1473.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_27, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_tools_release_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    for (k1478, x1479) in v.as_object().into_iter().flatten() {
        let at1480 = &At::Key(at, k1478);
        match k1478.as_str() {
            "origin_id" => {
                check_origin_id(x1479, at1480)?;
            }
            "images" => {
                refuse(!(x1479.is_array()), at1480, "not array")?;
                refuse(items_below(x1479, 1), at1480, "fewer than 1 items")?;
                refuse(items_above(x1479, 16), at1480, "more than 16 items")?;
                for (i, x1481) in x1479.as_array().into_iter().flatten().enumerate() {
                    let at1482 = &At::Index(at1480, i);
                    check_tools_image(x1481, at1482)?;
                }
            }
            "kernels" => {
                refuse(!(x1479.is_array()), at1480, "not array")?;
                refuse(items_above(x1479, 8), at1480, "more than 8 items")?;
                for (i, x1483) in x1479.as_array().into_iter().flatten().enumerate() {
                    let at1484 = &At::Index(at1480, i);
                    check_tools_kernel(x1483, at1484)?;
                }
            }
            _ => {
                return at1480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("staged" | "active" | "retired"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_tools_releases(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "releases"), at, "missing field releases")?;
    for (k1485, x1486) in v.as_object().into_iter().flatten() {
        let at1487 = &At::Key(at, k1485);
        match k1485.as_str() {
            "releases" => {
                refuse(!(x1486.is_array()), at1487, "not array")?;
                refuse(items_above(x1486, 4096), at1487, "more than 4096 items")?;
                for (i, x1488) in x1486.as_array().into_iter().flatten().enumerate() {
                    let at1489 = &At::Index(at1487, i);
                    check_tools_release(x1488, at1489)?;
                }
            }
            _ => {
                return at1487.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_update_environment_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "expected_epoch"),
        at,
        "missing field expected_epoch",
    )?;
    refuse(
        missing(v, "expected_revision"),
        at,
        "missing field expected_revision",
    )?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "env"), at, "missing field env")?;
    refuse(missing(v, "remove"), at, "missing field remove")?;
    for (k1490, x1491) in v.as_object().into_iter().flatten() {
        let at1492 = &At::Key(at, k1490);
        match k1490.as_str() {
            "operation_id" => {
                refuse(!(x1491.is_string()), at1492, "not string")?;
                refuse(!fits(&RE_4, x1491), at1492, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1491.is_string()), at1492, "not string")?;
                refuse(!fits(&RE_4, x1491), at1492, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1491)), at1492, "not integer")?;
                refuse(below(x1491, 0), at1492, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1491, at1492)?;
            }
            "env" => {
                refuse(!(x1491.is_object()), at1492, "not object")?;
                refuse(fields_above(x1491, 128), at1492, "more than 128 fields")?;
                for (k1493, x1494) in x1491.as_object().into_iter().flatten() {
                    let at1495 = &At::Key(at1492, k1493);
                    refuse(!(x1494.is_string()), at1495, "not string")?;
                    refuse(
                        chars_above(x1494, 32768),
                        at1495,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1491.is_array()), at1492, "not array")?;
                refuse(items_above(x1491, 128), at1492, "more than 128 items")?;
                refuse(!unique(x1491), at1492, "items repeat")?;
                for (i, x1496) in x1491.as_array().into_iter().flatten().enumerate() {
                    let at1497 = &At::Index(at1492, i);
                    refuse(!(x1496.is_string()), at1497, "not string")?;
                    refuse(
                        chars_above(x1496, 256),
                        at1497,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1491)), at1492, "not integer")?;
                refuse(below(x1491, 0), at1492, "below 0")?;
                refuse(above(x1491, 4294967294), at1492, "above 4294967294")?;
            }
            _ => {
                return at1492.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1498, x1499) in v.as_object().into_iter().flatten() {
        let at1500 = &At::Key(at, k1498);
        match k1498.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1499)), at1500, "not integer")?;
                refuse(below(x1499, 1), at1500, "below 1")?;
                refuse(above(x1499, 32), at1500, "above 32")?;
            }
            _ => {
                return at1500.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_virt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("hardware" | "pvm"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_create_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1501, x1502) in v.as_object().into_iter().flatten() {
        let at1503 = &At::Key(at, k1501);
        match k1501.as_str() {
            "tenant_id" => {
                check_tenant_id(x1502, at1503)?;
            }
            "operation_id" => {
                check_operation_id(x1502, at1503)?;
            }
            "source" => {
                check_warm_source(x1502, at1503)?;
            }
            "key" => {
                check_warm_key(x1502, at1503)?;
            }
            _ => {
                return at1503.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1504, x1505) in v.as_object().into_iter().flatten() {
        let at1506 = &At::Key(at, k1504);
        match k1504.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1505, at1506)?;
            }
            _ => {
                return at1506.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    refuse(missing(v, "at"), at, "missing field at")?;
    for (k1507, x1508) in v.as_object().into_iter().flatten() {
        let at1509 = &At::Key(at, k1507);
        match k1507.as_str() {
            "reason" => {
                refuse(!(x1508.is_string()), at1509, "not string")?;
                refuse(
                    !(matches!(
                        x1508.as_str(),
                        Some(
                            "snapshot_not_ready"
                                | "snapshot_not_restorable"
                                | "quota_exhausted"
                                | "capacity_unavailable"
                                | "template_unavailable"
                                | "not_ready"
                                | "create_failed"
                        )
                    )),
                    at1509,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1508.is_string()), at1509, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1508)), at1509, "not integer")?;
            }
            _ => {
                return at1509.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 240), at, "longer than 240 characters")?;
    Ok(())
}

fn check_warm_profile_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_28, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,62}$",
    )?;
    Ok(())
}

fn check_warm_resolution(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    refuse(missing(v, "message"), at, "missing field message")?;
    for (k1510, x1511) in v.as_object().into_iter().flatten() {
        let at1512 = &At::Key(at, k1510);
        match k1510.as_str() {
            "state" => {
                check_warm_resolution_state(x1511, at1512)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1511, at1512).is_ok())
                    + usize::from(x1511.is_null());
                refuse(
                    matched != 1,
                    at1512,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1511.is_string()), at1512, "not string")?;
            }
            _ => {
                return at1512.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_resolution_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "ready" | "snapshot_not_ready" | "snapshot_not_restorable" | "template_unavailable"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_resolve_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k1513, x1514) in v.as_object().into_iter().flatten() {
        let at1515 = &At::Key(at, k1513);
        match k1513.as_str() {
            "tenant_id" => {
                check_tenant_id(x1514, at1515)?;
            }
            "source" => {
                check_warm_source(x1514, at1515)?;
            }
            _ => {
                return at1515.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1516, x1517) in v.as_object().into_iter().flatten() {
        let at1518 = &At::Key(at, k1516);
        match k1516.as_str() {
            "kind" => {
                refuse(!(x1517.is_string()), at1518, "not string")?;
                refuse(
                    !(matches!(x1517.as_str(), Some("restore"))),
                    at1518,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1517.is_string()), at1518, "not string")?;
                refuse(chars_below(x1517, 1), at1518, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1517, 256),
                    at1518,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1518.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_source(v: &Value, at: &At<'_>) -> R {
    let matched = usize::from(check_boot_start(v, at).is_ok())
        + usize::from(check_warm_restore_start(v, at).is_ok());
    refuse(
        matched != 1,
        at,
        "does not match exactly one member of oneOf",
    )?;
    Ok(())
}

fn check_warm_stock_kill_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("killed" | "taken" | "held_for_offer" | "busy" | "not_found" | "unavailable")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_stock_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "sandbox_ids"), at, "missing field sandbox_ids")?;
    for (k1519, x1520) in v.as_object().into_iter().flatten() {
        let at1521 = &At::Key(at, k1519);
        match k1519.as_str() {
            "tenant_id" => {
                check_tenant_id(x1520, at1521)?;
            }
            "sandbox_ids" => {
                refuse(!(x1520.is_array()), at1521, "not array")?;
                refuse(items_below(x1520, 1), at1521, "fewer than 1 items")?;
                refuse(items_above(x1520, 64), at1521, "more than 64 items")?;
                refuse(!unique(x1520), at1521, "items repeat")?;
                for (i, x1522) in x1520.as_array().into_iter().flatten().enumerate() {
                    let at1523 = &At::Index(at1521, i);
                    check_sandbox_id(x1522, at1523)?;
                }
            }
            _ => {
                return at1521.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1524, x1525) in v.as_object().into_iter().flatten() {
        let at1526 = &At::Key(at, k1524);
        match k1524.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1525, at1526)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1525, at1526)?;
            }
            _ => {
                return at1526.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1527, x1528) in v.as_object().into_iter().flatten() {
        let at1529 = &At::Key(at, k1527);
        match k1527.as_str() {
            "results" => {
                refuse(!(x1528.is_array()), at1529, "not array")?;
                for (i, x1530) in x1528.as_array().into_iter().flatten().enumerate() {
                    let at1531 = &At::Index(at1529, i);
                    check_warm_stock_kill_result(x1530, at1531)?;
                }
            }
            _ => {
                return at1529.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1532, x1533) in v.as_object().into_iter().flatten() {
        let at1534 = &At::Key(at, k1532);
        match k1532.as_str() {
            "sandboxes" => {
                refuse(!(x1533.is_array()), at1534, "not array")?;
                refuse(items_above(x1533, 1024), at1534, "more than 1024 items")?;
                for (i, x1535) in x1533.as_array().into_iter().flatten().enumerate() {
                    let at1536 = &At::Index(at1534, i);
                    check_warm_stock_listed(x1535, at1536)?;
                }
            }
            "truncated" => {
                refuse(!(x1533.is_boolean()), at1534, "not boolean")?;
            }
            _ => {
                return at1534.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1537, x1538) in v.as_object().into_iter().flatten() {
        let at1539 = &At::Key(at, k1537);
        match k1537.as_str() {
            "tenant_id" => {
                check_tenant_id(x1538, at1539)?;
            }
            "key" => {
                check_warm_key(x1538, at1539)?;
            }
            _ => {
                return at1539.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_listed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    refuse(
        missing(v, "ready_age_secs"),
        at,
        "missing field ready_age_secs",
    )?;
    refuse(
        missing(v, "held_for_offer"),
        at,
        "missing field held_for_offer",
    )?;
    for (k1540, x1541) in v.as_object().into_iter().flatten() {
        let at1542 = &At::Key(at, k1540);
        match k1540.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1541, at1542)?;
            }
            "node" => {
                check_node_id(x1541, at1542)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1541)), at1542, "not integer")?;
                refuse(below(x1541, 0), at1542, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1541.is_boolean()), at1542, "not boolean")?;
            }
            _ => {
                return at1542.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_template_kind(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("latest" | "ready_snapshot"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_warm_template_view(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "record"), at, "missing field record")?;
    for (k1543, x1544) in v.as_object().into_iter().flatten() {
        let at1545 = &At::Key(at, k1543);
        match k1543.as_str() {
            "tenant_id" => {
                check_tenant_id(x1544, at1545)?;
            }
            "template" => {
                refuse(!(x1544.is_string()), at1545, "not string")?;
                refuse(chars_below(x1544, 1), at1545, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1544, 256),
                    at1545,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1544, at1545)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1544, at1545).is_ok())
                    + usize::from(x1544.is_null());
                refuse(
                    matched != 1,
                    at1545,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1545.fail("unknown field");
            }
        }
    }
    Ok(())
}

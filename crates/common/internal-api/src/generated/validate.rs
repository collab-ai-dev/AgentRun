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
        "KeptCopyAnswer" => check_kept_copy_answer,
        "KeptCopyQuery" => check_kept_copy_query,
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
        "NodeHeard" => check_node_heard,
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
        "NodesHeard" => check_nodes_heard,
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
        "StoreHandoffAnswer" => check_store_handoff_answer,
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
    "KeptCopyAnswer",
    "KeptCopyQuery",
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
    "NodeHeard",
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
    "NodesHeard",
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
    "StoreHandoffAnswer",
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

impl Validated for models::KeptCopyAnswer {
    const NAME: &'static str = "KeptCopyAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_kept_copy_answer(value, &At::Root)
    }
}

impl Validated for models::KeptCopyQuery {
    const NAME: &'static str = "KeptCopyQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_kept_copy_query(value, &At::Root)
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

impl Validated for models::NodeHeard {
    const NAME: &'static str = "NodeHeard";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_heard(value, &At::Root)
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

impl Validated for models::NodesHeard {
    const NAME: &'static str = "NodesHeard";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_nodes_heard(value, &At::Root)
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

impl Validated for models::StoreHandoffAnswer {
    const NAME: &'static str = "StoreHandoffAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_handoff_answer(value, &At::Root)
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
            "resume_wanted" => {
                refuse(!(x69.is_boolean()), at70, "not boolean")?;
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
            "archive_after_secs" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
                refuse(below(x337, 0), at338, "below 0")?;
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

fn check_kept_copy_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "needed"), at, "missing field needed")?;
    for (k349, x350) in v.as_object().into_iter().flatten() {
        let at351 = &At::Key(at, k349);
        match k349.as_str() {
            "needed" => {
                refuse(!(x350.is_boolean()), at351, "not boolean")?;
            }
            _ => {
                return at351.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x353, at354)?;
            }
            "artifact_id" => {
                check_artifact_id(x353, at354)?;
            }
            _ => {
                return at354.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x356) || x356.is_null()),
                    at357,
                    "not integer or null",
                )?;
                refuse(below(x356, 1), at357, "below 1")?;
                refuse(above(x356, 604800), at357, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x356, at357)?;
            }
            "auto_resume" => {
                refuse(!(x356.is_boolean()), at357, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x356, at357)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
                refuse(above(x356, 604800), at357, "above 604800")?;
            }
            _ => {
                return at357.fail("unknown field");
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
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "mode" => {
                check_mem_resize_mode(x359, at360)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 1), at360, "below 1")?;
            }
            _ => {
                return at360.fail("unknown field");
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
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "document_digest" => {
                check_manifest_digest(x362, at363)?;
            }
            _ => {
                return at363.fail("unknown field");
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
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "code" => {
                refuse(!(x365.is_string()), at366, "not string")?;
                refuse(
                    !(matches!(x365.as_str(), Some("migration_failed"))),
                    at366,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x365, at366)?;
            }
            "message" => {
                refuse(!(x365.is_string()), at366, "not string")?;
            }
            "retryable" => {
                refuse(!(x365.is_boolean()), at366, "not boolean")?;
            }
            _ => {
                return at366.fail("unknown field");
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
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "caller" => {
                check_node_instance_key(x368, at369)?;
            }
            "reason" => {
                check_migration_reason(x368, at369)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x368.is_string()), at369, "not string")?;
                refuse(
                    chars_above(x368, 4096),
                    at369,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at369.fail("unknown field");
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
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x371, at372)?;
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
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x371, at372).is_ok()) + usize::from(x371.is_null());
                refuse(
                    matched != 1,
                    at372,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x371, at372)?;
            }
            _ => {
                return at372.fail("unknown field");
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
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x374, at375).is_ok())
                    + usize::from(x374.is_null());
                refuse(
                    matched != 1,
                    at375,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x374, at375).is_ok())
                    + usize::from(x374.is_null());
                refuse(
                    matched != 1,
                    at375,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at375.fail("unknown field");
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
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "migration_id" => {
                check_operation_id(x377, at378)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x377, at378)?;
            }
            "status" => {
                check_operation_status(x377, at378)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x377, at378).is_ok())
                    + usize::from(x377.is_null());
                refuse(
                    matched != 1,
                    at378,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x377, at378).is_ok()) + usize::from(x377.is_null());
                refuse(
                    matched != 1,
                    at378,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x377, at378).is_ok()) + usize::from(x377.is_null());
                refuse(
                    matched != 1,
                    at378,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x377, at378).is_ok())
                    + usize::from(x377.is_null());
                refuse(
                    matched != 1,
                    at378,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x377, at378).is_ok())
                    + usize::from(x377.is_null());
                refuse(
                    matched != 1,
                    at378,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x377, at378).is_ok())
                    + usize::from(x377.is_null());
                refuse(
                    matched != 1,
                    at378,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
            }
            _ => {
                return at378.fail("unknown field");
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
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "run_id" => {
                refuse(!(x380.is_string()), at381, "not string")?;
                refuse(!fits(&RE_4, x380), at381, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x380.is_string()), at381, "not string")?;
                refuse(!fits(&RE_4, x380), at381, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x380, at381)?;
            }
            "active_digest" => {
                check_manifest_digest(x380, at381)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
            }
            "failure" => {
                refuse(!(x380.is_string()), at381, "not string")?;
                refuse(
                    chars_above(x380, 4096),
                    at381,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at381.fail("unknown field");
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
    for (k382, x383) in v.as_object().into_iter().flatten() {
        let at384 = &At::Key(at, k382);
        match k382.as_str() {
            "egress_connect_v4" => {
                refuse(!(x383.is_boolean()), at384, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x383.is_boolean()), at384, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x383.is_boolean()), at384, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x383.is_array()), at384, "not array")?;
                refuse(!unique(x383), at384, "items repeat")?;
                for (i, x385) in x383.as_array().into_iter().flatten().enumerate() {
                    let at386 = &At::Index(at384, i);
                    refuse(!(x385.is_string()), at386, "not string")?;
                    refuse(
                        !(matches!(x385.as_str(), Some("ipv4" | "ipv6"))),
                        at386,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x383.is_boolean()), at384, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
                refuse(below(x383, 576), at384, "below 576")?;
                refuse(above(x383, 65535), at384, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
                refuse(below(x383, 1), at384, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
            }
            _ => {
                return at384.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k387, x388) in v.as_object().into_iter().flatten() {
        let at389 = &At::Key(at, k387);
        match k387.as_str() {
            "servers" => {
                refuse(!(x388.is_array()), at389, "not array")?;
                refuse(items_below(x388, 1), at389, "fewer than 1 items")?;
                refuse(items_above(x388, 3), at389, "more than 3 items")?;
                refuse(!unique(x388), at389, "items repeat")?;
                for (i, x390) in x388.as_array().into_iter().flatten().enumerate() {
                    let at391 = &At::Index(at389, i);
                    check_network_dns_server(x390, at391)?;
                }
            }
            _ => {
                return at389.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k392, x393) in v.as_object().into_iter().flatten() {
        let at394 = &At::Key(at, k392);
        match k392.as_str() {
            "address" => {
                refuse(!(x393.is_string()), at394, "not string")?;
                refuse(chars_below(x393, 2), at394, "shorter than 2 characters")?;
                refuse(chars_above(x393, 45), at394, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x393)), at394, "not integer")?;
                refuse(below(x393, 1), at394, "below 1")?;
                refuse(above(x393, 65535), at394, "above 65535")?;
            }
            _ => {
                return at394.fail("unknown field");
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
    for (k395, x396) in v.as_object().into_iter().flatten() {
        let at397 = &At::Key(at, k395);
        match k395.as_str() {
            "egress_mode" => {
                check_egress_mode(x396, at397)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x396)), at397, "not integer")?;
                refuse(below(x396, 1), at397, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x396, at397)?;
            }
            "policy" => {
                check_network_policy_selection(x396, at397)?;
            }
            "dns" => {
                check_network_dns(x396, at397)?;
            }
            _ => {
                return at397.fail("unknown field");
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
    for (k398, x399) in v.as_object().into_iter().flatten() {
        let at400 = &At::Key(at, k398);
        match k398.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x399, at400)?;
            }
            "rules" => {
                refuse(!(x399.is_array()), at400, "not array")?;
                refuse(items_below(x399, 1), at400, "fewer than 1 items")?;
                refuse(items_above(x399, 1024), at400, "more than 1024 items")?;
                for (i, x401) in x399.as_array().into_iter().flatten().enumerate() {
                    let at402 = &At::Index(at400, i);
                    check_network_policy_rule(x401, at402)?;
                }
            }
            _ => {
                return at400.fail("unknown field");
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
    for (k403, x404) in v.as_object().into_iter().flatten() {
        let at405 = &At::Key(at, k403);
        match k403.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x404)), at405, "not integer")?;
                refuse(below(x404, 0), at405, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x404, at405)?;
            }
            "restrictions" => {
                refuse(!(x404.is_array()), at405, "not array")?;
                refuse(items_above(x404, 16), at405, "more than 16 items")?;
                refuse(!unique(x404), at405, "items repeat")?;
                for (i, x406) in x404.as_array().into_iter().flatten().enumerate() {
                    let at407 = &At::Index(at405, i);
                    check_network_policy_pin(x406, at407)?;
                }
            }
            "grants" => {
                refuse(!(x404.is_array()), at405, "not array")?;
                refuse(items_above(x404, 16), at405, "more than 16 items")?;
                refuse(!unique(x404), at405, "items repeat")?;
                for (i, x408) in x404.as_array().into_iter().flatten().enumerate() {
                    let at409 = &At::Index(at405, i);
                    check_network_policy_pin(x408, at409)?;
                }
            }
            "inline_digest" => {
                refuse(!(x404.is_string()), at405, "not string")?;
                refuse(
                    !fits(&RE_3, x404),
                    at405,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at405.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k410, x411) in v.as_object().into_iter().flatten() {
        let at412 = &At::Key(at, k410);
        match k410.as_str() {
            "tenant_id" => {
                check_tenant_id(x411, at412)?;
            }
            "digest" => {
                check_manifest_digest(x411, at412)?;
            }
            _ => {
                return at412.fail("unknown field");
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
    for (k413, x414) in v.as_object().into_iter().flatten() {
        let at415 = &At::Key(at, k413);
        match k413.as_str() {
            "tenant_id" => {
                check_tenant_id(x414, at415)?;
            }
            "epoch" => {
                refuse(!(x414.is_string()), at415, "not string")?;
                refuse(!fits(&RE_4, x414), at415, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x414, at415)?;
            }
            "after" => {
                refuse(!(is_integer(x414)), at415, "not integer")?;
                refuse(below(x414, 0), at415, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x414)), at415, "not integer")?;
                refuse(below(x414, 0), at415, "below 0")?;
            }
            _ => {
                return at415.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k416, x417) in v.as_object().into_iter().flatten() {
        let at418 = &At::Key(at, k416);
        match k416.as_str() {
            "allow" => {
                check_network_policy_allow(x417, at418)?;
            }
            "deny" => {
                refuse(!(x417.is_array()), at418, "not array")?;
                refuse(items_above(x417, 1024), at418, "more than 1024 items")?;
                for (i, x419) in x417.as_array().into_iter().flatten().enumerate() {
                    let at420 = &At::Index(at418, i);
                    check_network_policy_rule(x419, at420)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x417, at418)?;
            }
            _ => {
                return at418.fail("unknown field");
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
    for (k421, x422) in v.as_object().into_iter().flatten() {
        let at423 = &At::Key(at, k421);
        match k421.as_str() {
            "tenant_id" => {
                check_tenant_id(x422, at423)?;
            }
            "reference" => {
                check_network_policy_reference(x422, at423)?;
            }
            "content_digest" => {
                refuse(!(x422.is_string()), at423, "not string")?;
                refuse(
                    !fits(&RE_3, x422),
                    at423,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x422, at423)?;
            }
            "revision" => {
                refuse(!(is_integer(x422)), at423, "not integer")?;
                refuse(below(x422, 1), at423, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x422.is_string()), at423, "not string")?;
                refuse(!fits(&RE_4, x422), at423, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at423.fail("unknown field");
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
    for (k424, x425) in v.as_object().into_iter().flatten() {
        let at426 = &At::Key(at, k424);
        match k424.as_str() {
            "reference" => {
                check_network_policy_reference(x425, at426)?;
            }
            "content_digest" => {
                refuse(!(x425.is_string()), at426, "not string")?;
                refuse(
                    !fits(&RE_3, x425),
                    at426,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k427, x428) in v.as_object().into_iter().flatten() {
        let at429 = &At::Key(at, k427);
        match k427.as_str() {
            "first" => {
                refuse(!(is_integer(x428)), at429, "not integer")?;
                refuse(below(x428, 1), at429, "below 1")?;
                refuse(above(x428, 65535), at429, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x428)), at429, "not integer")?;
                refuse(below(x428, 1), at429, "below 1")?;
                refuse(above(x428, 65535), at429, "above 65535")?;
            }
            _ => {
                return at429.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k430, x431) in v.as_object().into_iter().flatten() {
        let at432 = &At::Key(at, k430);
        match k430.as_str() {
            "metadata" => {
                check_network_policy_metadata(x431, at432)?;
            }
            "document" => {
                check_network_policy_document(x431, at432)?;
            }
            _ => {
                return at432.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k433, x434) in v.as_object().into_iter().flatten() {
        let at435 = &At::Key(at, k433);
        match k433.as_str() {
            "policy_id" => {
                check_network_policy_id(x434, at435)?;
            }
            "version" => {
                check_network_policy_version(x434, at435)?;
            }
            _ => {
                return at435.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k436, x437) in v.as_object().into_iter().flatten() {
        let at438 = &At::Key(at, k436);
        match k436.as_str() {
            "domains" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                refuse(items_below(x437, 1), at438, "fewer than 1 items")?;
                refuse(items_above(x437, 16384), at438, "more than 16384 items")?;
                for (i, x439) in x437.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at438, i);
                    refuse(!(x439.is_string()), at440, "not string")?;
                    refuse(chars_below(x439, 1), at440, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x439, 1024),
                        at440,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                refuse(items_below(x437, 1), at438, "fewer than 1 items")?;
                refuse(items_above(x437, 16384), at438, "more than 16384 items")?;
                for (i, x441) in x437.as_array().into_iter().flatten().enumerate() {
                    let at442 = &At::Index(at438, i);
                    refuse(!(x441.is_string()), at442, "not string")?;
                    refuse(chars_below(x441, 1), at442, "shorter than 1 characters")?;
                    refuse(chars_above(x441, 64), at442, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x437, at438)?;
            }
            "ports" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                refuse(items_below(x437, 1), at438, "fewer than 1 items")?;
                refuse(items_above(x437, 1024), at438, "more than 1024 items")?;
                for (i, x443) in x437.as_array().into_iter().flatten().enumerate() {
                    let at444 = &At::Index(at438, i);
                    check_network_policy_port_range(x443, at444)?;
                }
            }
            _ => {
                return at438.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k445, x446) in v.as_object().into_iter().flatten() {
        let at447 = &At::Key(at, k445);
        match k445.as_str() {
            "restrictions" => {
                refuse(!(x446.is_array()), at447, "not array")?;
                refuse(items_above(x446, 16), at447, "more than 16 items")?;
                refuse(!unique(x446), at447, "items repeat")?;
                for (i, x448) in x446.as_array().into_iter().flatten().enumerate() {
                    let at449 = &At::Index(at447, i);
                    check_network_policy_reference(x448, at449)?;
                }
            }
            "grants" => {
                refuse(!(x446.is_array()), at447, "not array")?;
                refuse(items_above(x446, 16), at447, "more than 16 items")?;
                refuse(!unique(x446), at447, "items repeat")?;
                for (i, x450) in x446.as_array().into_iter().flatten().enumerate() {
                    let at451 = &At::Index(at447, i);
                    check_network_policy_reference(x450, at451)?;
                }
            }
            "inline" => {
                check_network_policy_document(x446, at447)?;
            }
            _ => {
                return at447.fail("unknown field");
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
    for (k452, x453) in v.as_object().into_iter().flatten() {
        let at454 = &At::Key(at, k452);
        match k452.as_str() {
            "tenant_id" => {
                check_tenant_id(x453, at454)?;
            }
            "cursor" => {
                check_network_policy_cursor(x453, at454)?;
            }
            "limit" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
                refuse(below(x453, 1), at454, "below 1")?;
                refuse(above(x453, 128), at454, "above 128")?;
            }
            "required" => {
                refuse(!(x453.is_array()), at454, "not array")?;
                refuse(items_above(x453, 16), at454, "more than 16 items")?;
                for (i, x455) in x453.as_array().into_iter().flatten().enumerate() {
                    let at456 = &At::Index(at454, i);
                    check_network_policy_reference(x455, at456)?;
                }
            }
            _ => {
                return at454.fail("unknown field");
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
    for (k457, x458) in v.as_object().into_iter().flatten() {
        let at459 = &At::Key(at, k457);
        match k457.as_str() {
            "cursor" => {
                check_network_policy_cursor(x458, at459)?;
            }
            "has_more" => {
                refuse(!(x458.is_boolean()), at459, "not boolean")?;
            }
            "reset" => {
                refuse(!(x458.is_boolean()), at459, "not boolean")?;
            }
            "changes" => {
                refuse(!(x458.is_array()), at459, "not array")?;
                refuse(items_above(x458, 128), at459, "more than 128 items")?;
                for (i, x460) in x458.as_array().into_iter().flatten().enumerate() {
                    let at461 = &At::Index(at459, i);
                    check_network_policy_metadata(x460, at461)?;
                }
            }
            "required" => {
                refuse(!(x458.is_array()), at459, "not array")?;
                refuse(items_above(x458, 16), at459, "more than 16 items")?;
                for (i, x462) in x458.as_array().into_iter().flatten().enumerate() {
                    let at463 = &At::Index(at459, i);
                    check_network_policy_record(x462, at463)?;
                }
            }
            _ => {
                return at459.fail("unknown field");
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
    for (k464, x465) in v.as_object().into_iter().flatten() {
        let at466 = &At::Key(at, k464);
        match k464.as_str() {
            "instance" => {
                check_node_instance_key(x465, at466)?;
            }
            "probe" => {
                check_node_probe(x465, at466)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x465)), at466, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x465.is_string()), at466, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x465)), at466, "not integer")?;
                refuse(below(x465, 1), at466, "below 1")?;
            }
            _ => {
                return at466.fail("unknown field");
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
    for (k467, x468) in v.as_object().into_iter().flatten() {
        let at469 = &At::Key(at, k467);
        match k467.as_str() {
            "migration_id" => {
                check_operation_id(x468, at469)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x468, at469)?;
            }
            "tenancy" => {
                check_tenancy(x468, at469)?;
            }
            "held" => {
                check_held_artifact_descriptor(x468, at469)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x468)), at469, "not integer")?;
                refuse(below(x468, 0), at469, "below 0")?;
            }
            _ => {
                return at469.fail("unknown field");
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
    for (k470, x471) in v.as_object().into_iter().flatten() {
        let at472 = &At::Key(at, k470);
        match k470.as_str() {
            "artifact_id" => {
                check_artifact_id(x471, at472)?;
            }
            "already_held" => {
                refuse(!(x471.is_boolean()), at472, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x471)), at472, "not integer")?;
                refuse(below(x471, 0), at472, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x471)), at472, "not integer")?;
                refuse(below(x471, 0), at472, "below 0")?;
            }
            _ => {
                return at472.fail("unknown field");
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
    for (k473, x474) in v.as_object().into_iter().flatten() {
        let at475 = &At::Key(at, k473);
        match k473.as_str() {
            "migration_id" => {
                check_operation_id(x474, at475)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x474, at475)?;
            }
            "memory_chain" => {
                check_blob_digest(x474, at475)?;
            }
            "holders" => {
                refuse(!(x474.is_array()), at475, "not array")?;
                refuse(items_below(x474, 1), at475, "fewer than 1 items")?;
                refuse(items_above(x474, 16), at475, "more than 16 items")?;
                for (i, x476) in x474.as_array().into_iter().flatten().enumerate() {
                    let at477 = &At::Index(at475, i);
                    check_peer_holder(x476, at477)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x474)), at475, "not integer")?;
                refuse(below(x474, 0), at475, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x474, at475)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x474, at475)?;
            }
            _ => {
                return at475.fail("unknown field");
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
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "objects" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 0), at480, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 0), at480, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x479)), at480, "not integer")?;
                refuse(below(x479, 0), at480, "below 0")?;
            }
            _ => {
                return at480.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k481, x482) in v.as_object().into_iter().flatten() {
        let at483 = &At::Key(at, k481);
        match k481.as_str() {
            "tenant_id" => {
                check_tenant_id(x482, at483)?;
            }
            _ => {
                return at483.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k484, x485) in v.as_object().into_iter().flatten() {
        let at486 = &At::Key(at, k484);
        match k484.as_str() {
            "artifact_id" => {
                check_artifact_id(x485, at486)?;
            }
            "dropped" => {
                refuse(!(x485.is_boolean()), at486, "not boolean")?;
            }
            _ => {
                return at486.fail("unknown field");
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
    for (k487, x488) in v.as_object().into_iter().flatten() {
        let at489 = &At::Key(at, k487);
        match k487.as_str() {
            "kind" => {
                refuse(!(x488.is_string()), at489, "not string")?;
                refuse(
                    !(matches!(x488.as_str(), Some("boot_configured"))),
                    at489,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x488.is_string()), at489, "not string")?;
                refuse(chars_below(x488, 1), at489, "shorter than 1 characters")?;
                refuse(chars_above(x488, 256), at489, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x488, at489)?;
            }
            "mounts" => {
                refuse(!(x488.is_array()), at489, "not array")?;
                refuse(items_above(x488, 64), at489, "more than 64 items")?;
                for (i, x490) in x488.as_array().into_iter().flatten().enumerate() {
                    let at491 = &At::Index(at489, i);
                    check_node_mount_declaration(x490, at491)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x488, at489)?;
            }
            "toolkit_mounts" => {
                refuse(!(x488.is_array()), at489, "not array")?;
                refuse(items_above(x488, 8), at489, "more than 8 items")?;
                for (i, x492) in x488.as_array().into_iter().flatten().enumerate() {
                    let at493 = &At::Index(at489, i);
                    check_node_toolkit_mount(x492, at493)?;
                }
            }
            "export_path" => {
                refuse(!(x488.is_string()), at489, "not string")?;
                refuse(chars_below(x488, 2), at489, "shorter than 2 characters")?;
                refuse(
                    chars_above(x488, 4096),
                    at489,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x488, at489)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x488)), at489, "not integer")?;
                refuse(below(x488, 1), at489, "below 1")?;
                refuse(above(x488, 32), at489, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x488, at489)?;
            }
            _ => {
                return at489.fail("unknown field");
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
    for (k494, x495) in v.as_object().into_iter().flatten() {
        let at496 = &At::Key(at, k494);
        match k494.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x495)), at496, "not integer")?;
                refuse(below(x495, 0), at496, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x495)), at496, "not integer")?;
                refuse(below(x495, 0), at496, "below 0")?;
            }
            _ => {
                return at496.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k497, x498) in v.as_object().into_iter().flatten() {
        let at499 = &At::Key(at, k497);
        match k497.as_str() {
            "kind" => {
                refuse(!(x498.is_string()), at499, "not string")?;
                refuse(
                    !(matches!(x498.as_str(), Some("boot_registered"))),
                    at499,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x498, at499)?;
            }
            "application" => {
                check_template_start(x498, at499)?;
            }
            "mounts" => {
                refuse(!(x498.is_array()), at499, "not array")?;
                refuse(items_above(x498, 64), at499, "more than 64 items")?;
                for (i, x500) in x498.as_array().into_iter().flatten().enumerate() {
                    let at501 = &At::Index(at499, i);
                    check_node_mount_declaration(x500, at501)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x498, at499)?;
            }
            "toolkit_mounts" => {
                refuse(!(x498.is_array()), at499, "not array")?;
                refuse(items_above(x498, 8), at499, "more than 8 items")?;
                for (i, x502) in x498.as_array().into_iter().flatten().enumerate() {
                    let at503 = &At::Index(at499, i);
                    check_node_toolkit_mount(x502, at503)?;
                }
            }
            "export_path" => {
                refuse(!(x498.is_string()), at499, "not string")?;
                refuse(chars_below(x498, 2), at499, "shorter than 2 characters")?;
                refuse(
                    chars_above(x498, 4096),
                    at499,
                    "longer than 4096 characters",
                )?;
            }
            "mount_placeholders" => {
                refuse(!(x498.is_array()), at499, "not array")?;
                refuse(items_above(x498, 16), at499, "more than 16 items")?;
                for (i, x504) in x498.as_array().into_iter().flatten().enumerate() {
                    let at505 = &At::Index(at499, i);
                    refuse(!(x504.is_string()), at505, "not string")?;
                    refuse(chars_below(x504, 2), at505, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x504, 4096),
                        at505,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "warm" => {
                check_node_warm_spec(x498, at499)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x498)), at499, "not integer")?;
                refuse(below(x498, 1), at499, "below 1")?;
                refuse(above(x498, 32), at499, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x498, at499)?;
            }
            _ => {
                return at499.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k506, x507) in v.as_object().into_iter().flatten() {
        let at508 = &At::Key(at, k506);
        match k506.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x507, at508)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x507, at508).is_ok())
                    + usize::from(x507.is_null());
                refuse(
                    matched != 1,
                    at508,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at508.fail("unknown field");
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
    for (k509, x510) in v.as_object().into_iter().flatten() {
        let at511 = &At::Key(at, k509);
        match k509.as_str() {
            "instance_uid" => {
                refuse(!(x510.is_string()), at511, "not string")?;
                refuse(!fits(&RE_4, x510), at511, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at511.fail("unknown field");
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
    for (k512, x513) in v.as_object().into_iter().flatten() {
        let at514 = &At::Key(at, k512);
        match k512.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x513, at514)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x513, at514).is_ok())
                    + usize::from(x513.is_null());
                refuse(
                    matched != 1,
                    at514,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x513, at514)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x513, at514).is_ok())
                    + usize::from(x513.is_null());
                refuse(
                    matched != 1,
                    at514,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x513, at514)?;
            }
            _ => {
                return at514.fail("unknown field");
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
    for (k515, x516) in v.as_object().into_iter().flatten() {
        let at517 = &At::Key(at, k515);
        match k515.as_str() {
            "restore_format" => {
                check_restore_format(x516, at517)?;
            }
            "cpu_template" => {
                refuse(!(x516.is_string()), at517, "not string")?;
                refuse(chars_below(x516, 1), at517, "shorter than 1 characters")?;
            }
            _ => {
                return at517.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k518, x519) in v.as_object().into_iter().flatten() {
        let at520 = &At::Key(at, k518);
        match k518.as_str() {
            "mode" => {
                check_condemnation_mode(x519, at520)?;
            }
            "candidates" => {
                refuse(!(x519.is_array()), at520, "not array")?;
                refuse(items_above(x519, 50000), at520, "more than 50000 items")?;
                for (i, x521) in x519.as_array().into_iter().flatten().enumerate() {
                    let at522 = &At::Index(at520, i);
                    check_condemned_object(x521, at522)?;
                }
            }
            _ => {
                return at520.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "instance" => {
                check_node_instance_key(x524, at525)?;
            }
            "claimed" => {
                refuse(!(x524.is_array()), at525, "not array")?;
                refuse(!unique(x524), at525, "items repeat")?;
                for (i, x526) in x524.as_array().into_iter().flatten().enumerate() {
                    let at527 = &At::Index(at525, i);
                    check_origin_object_key(x526, at527)?;
                }
            }
            _ => {
                return at525.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k528, x529) in v.as_object().into_iter().flatten() {
        let at530 = &At::Key(at, k528);
        match k528.as_str() {
            "instance" => {
                check_node_instance_key(x529, at530)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x529)), at530, "not integer")?;
            }
            _ => {
                return at530.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k531, x532) in v.as_object().into_iter().flatten() {
        let at533 = &At::Key(at, k531);
        match k531.as_str() {
            "instances" => {
                refuse(!(x532.is_array()), at533, "not array")?;
                refuse(items_above(x532, 1024), at533, "more than 1024 items")?;
                for (i, x534) in x532.as_array().into_iter().flatten().enumerate() {
                    let at535 = &At::Index(at533, i);
                    check_node_instance_key(x534, at535)?;
                }
            }
            _ => {
                return at533.fail("unknown field");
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
    for (k536, x537) in v.as_object().into_iter().flatten() {
        let at538 = &At::Key(at, k536);
        match k536.as_str() {
            "instance" => {
                check_node_instance_key(x537, at538)?;
            }
            "admitted" => {
                refuse(!(x537.is_boolean()), at538, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x537)), at538, "not integer")?;
            }
            _ => {
                return at538.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k539, x540) in v.as_object().into_iter().flatten() {
        let at541 = &At::Key(at, k539);
        match k539.as_str() {
            "contacts" => {
                refuse(!(x540.is_array()), at541, "not array")?;
                for (i, x542) in x540.as_array().into_iter().flatten().enumerate() {
                    let at543 = &At::Index(at541, i);
                    check_node_contact_state(x542, at543)?;
                }
            }
            _ => {
                return at541.fail("unknown field");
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
    for (k544, x545) in v.as_object().into_iter().flatten() {
        let at546 = &At::Key(at, k544);
        match k544.as_str() {
            "cell_id" => {
                refuse(!(x545.is_string()), at546, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x545)), at546, "not integer")?;
                refuse(below(x545, 1), at546, "below 1")?;
            }
            "contacts" => {
                refuse(!(x545.is_array()), at546, "not array")?;
                refuse(items_above(x545, 1024), at546, "more than 1024 items")?;
                for (i, x547) in x545.as_array().into_iter().flatten().enumerate() {
                    let at548 = &At::Index(at546, i);
                    check_node_contact(x547, at548)?;
                }
            }
            _ => {
                return at546.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k549, x550) in v.as_object().into_iter().flatten() {
        let at551 = &At::Key(at, k549);
        match k549.as_str() {
            "not_admitted" => {
                refuse(!(x550.is_array()), at551, "not array")?;
                for (i, x552) in x550.as_array().into_iter().flatten().enumerate() {
                    let at553 = &At::Index(at551, i);
                    check_node_instance_key(x552, at553)?;
                }
            }
            _ => {
                return at551.fail("unknown field");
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
    for (k554, x555) in v.as_object().into_iter().flatten() {
        let at556 = &At::Key(at, k554);
        match k554.as_str() {
            "vendor" => {
                refuse(!(x555.is_string()), at556, "not string")?;
            }
            "family" => {
                refuse(!(x555.is_string()), at556, "not string")?;
            }
            "model" => {
                refuse(!(x555.is_string()), at556, "not string")?;
            }
            "meltdown" => {
                refuse(!(x555.is_string()), at556, "not string")?;
                refuse(chars_below(x555, 1), at556, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x555.is_string()), at556, "not string")?;
                refuse(chars_below(x555, 1), at556, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x555.is_array()), at556, "not array")?;
                refuse(items_above(x555, 32), at556, "more than 32 items")?;
                refuse(!unique(x555), at556, "items repeat")?;
                for (i, x557) in x555.as_array().into_iter().flatten().enumerate() {
                    let at558 = &At::Index(at556, i);
                    refuse(!(x557.is_string()), at558, "not string")?;
                    refuse(chars_below(x557, 1), at558, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at556.fail("unknown field");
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
    for (k559, x560) in v.as_object().into_iter().flatten() {
        let at561 = &At::Key(at, k559);
        match k559.as_str() {
            "request_id" => {
                refuse(!(x560.is_string()), at561, "not string")?;
                refuse(!fits(&RE_4, x560), at561, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x560, at561)?;
            }
            "resources" => {
                check_resource_request(x560, at561)?;
            }
            "workload" => {
                check_node_workload(x560, at561)?;
            }
            "not_after" => {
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

fn check_node_create_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    refuse(missing(v, "boot"), at, "missing field boot")?;
    refuse(missing(v, "timing"), at, "missing field timing")?;
    refuse(missing(v, "served_from"), at, "missing field served_from")?;
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "outcome" => {
                check_node_create_outcome(x563, at564)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x563, at564).is_ok())
                    + usize::from(x563.is_null());
                refuse(
                    matched != 1,
                    at564,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x563, at564).is_ok())
                    + usize::from(x563.is_null());
                refuse(
                    matched != 1,
                    at564,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x563, at564).is_ok())
                    + usize::from(x563.is_null());
                refuse(
                    matched != 1,
                    at564,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x563, at564).is_ok())
                    + usize::from(x563.is_null());
                refuse(
                    matched != 1,
                    at564,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x563, at564).is_ok())
                    + usize::from(x563.is_null());
                refuse(
                    matched != 1,
                    at564,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at564.fail("unknown field");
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
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x566)), at567, "not integer")?;
                refuse(below(x566, 0), at567, "below 0")?;
            }
            _ => {
                return at567.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k568, x569) in v.as_object().into_iter().flatten() {
        let at570 = &At::Key(at, k568);
        match k568.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x569, at570)?;
            }
            _ => {
                return at570.fail("unknown field");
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
    for (k571, x572) in v.as_object().into_iter().flatten() {
        let at573 = &At::Key(at, k571);
        match k571.as_str() {
            "instance_uid" => {
                refuse(!(x572.is_string()), at573, "not string")?;
                refuse(!fits(&RE_4, x572), at573, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x572, at573)?;
            }
            "execution_id" => {
                check_execution_id(x572, at573)?;
            }
            _ => {
                return at573.fail("unknown field");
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
    for (k574, x575) in v.as_object().into_iter().flatten() {
        let at576 = &At::Key(at, k574);
        match k574.as_str() {
            "egress_mode" => {
                check_egress_mode(x575, at576)?;
            }
            "policy_digest" => {
                refuse(!(x575.is_string()), at576, "not string")?;
                refuse(
                    !fits(&RE_3, x575),
                    at576,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x575.is_array()), at576, "not array")?;
                refuse(!unique(x575), at576, "items repeat")?;
                for (i, x577) in x575.as_array().into_iter().flatten().enumerate() {
                    let at578 = &At::Index(at576, i);
                    check_node_network_requirement(x577, at578)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x575)), at576, "not integer")?;
                refuse(below(x575, 1), at576, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x575, at576)?;
            }
            "policy" => {
                check_network_policy_binding(x575, at576)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x575)), at576, "not integer")?;
                refuse(below(x575, 1), at576, "below 1")?;
            }
            "dns" => {
                check_network_dns(x575, at576)?;
            }
            _ => {
                return at576.fail("unknown field");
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
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "toolkit" => {
                check_artifact_id(x580, at581)?;
            }
            "name" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(
                    !fits(&RE_10, x580),
                    at581,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x580, at581)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 1), at581, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
                refuse(above(x580, 23), at581, "above 23")?;
            }
            "copy" => {
                refuse(!(x580.is_string()), at581, "not string")?;
                refuse(!fits(&RE_4, x580), at581, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at581.fail("unknown field");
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
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "tenant_id" => {
                check_tenant_id(x583, at584)?;
            }
            "toolkit" => {
                check_artifact_id(x583, at584)?;
            }
            "name" => {
                refuse(!(x583.is_string()), at584, "not string")?;
                refuse(
                    !fits(&RE_10, x583),
                    at584,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x583, at584)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x583)), at584, "not integer")?;
                refuse(below(x583, 1), at584, "below 1")?;
            }
            "copy" => {
                refuse(!(x583.is_string()), at584, "not string")?;
                refuse(!fits(&RE_4, x583), at584, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at584.fail("unknown field");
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
    for (k585, x586) in v.as_object().into_iter().flatten() {
        let at587 = &At::Key(at, k585);
        match k585.as_str() {
            "mutation" => {
                check_node_mutation_request(x586, at587)?;
            }
            "artifact_id" => {
                check_artifact_id(x586, at587)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x586)), at587, "not integer")?;
                refuse(below(x586, 0), at587, "below 0")?;
                refuse(above(x586, 16), at587, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x586, at587)?;
            }
            "memory_compression" => {
                check_memory_compression(x586, at587)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x586)), at587, "not integer")?;
                refuse(below(x586, 100), at587, "below 100")?;
                refuse(above(x586, 600000), at587, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x586.is_boolean()), at587, "not boolean")?;
            }
            _ => {
                return at587.fail("unknown field");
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
    for (k588, x589) in v.as_object().into_iter().flatten() {
        let at590 = &At::Key(at, k588);
        match k588.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x589, at590)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x589, at590)?;
            }
            "execution_id" => {
                check_execution_id(x589, at590)?;
            }
            "continuation" => {
                check_parent_continuation(x589, at590)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x589, at590)?;
            }
            _ => {
                return at590.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_heard_m1(v: &Value, at: &At<'_>) -> R {
    refuse(!(is_integer(v)), at, "not integer")?;
    refuse(below(v, 0), at, "below 0")?;
    Ok(())
}

fn check_node_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "silent_ms"), at, "missing field silent_ms")?;
    for (k591, x592) in v.as_object().into_iter().flatten() {
        let at593 = &At::Key(at, k591);
        match k591.as_str() {
            "instance" => {
                check_node_instance_key(x592, at593)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x592, at593).is_ok())
                    + usize::from(x592.is_null());
                refuse(
                    matched != 1,
                    at593,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at593.fail("unknown field");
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
    for (k594, x595) in v.as_object().into_iter().flatten() {
        let at596 = &At::Key(at, k594);
        match k594.as_str() {
            "migration_id" => {
                check_operation_id(x595, at596)?;
            }
            "template_ref" => {
                refuse(!(x595.is_string()), at596, "not string")?;
                refuse(chars_below(x595, 1), at596, "shorter than 1 characters")?;
                refuse(chars_above(x595, 256), at596, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x595, at596)?;
            }
            "egress_mode" => {
                check_egress_mode(x595, at596)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x595)), at596, "not integer")?;
                refuse(below(x595, 1), at596, "below 1")?;
                refuse(above(x595, 86400), at596, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x595.is_object()), at596, "not object")?;
                for (k597, x598) in x595.as_object().into_iter().flatten() {
                    let at599 = &At::Key(at596, k597);
                    refuse(!(is_integer(x598)), at599, "not integer")?;
                    refuse(below(x598, 1), at599, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x595.is_array()), at596, "not array")?;
                refuse(items_above(x595, 24), at596, "more than 24 items")?;
                for (i, x600) in x595.as_array().into_iter().flatten().enumerate() {
                    let at601 = &At::Index(at596, i);
                    check_pushed_toolkit(x600, at601)?;
                }
            }
            _ => {
                return at596.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k602, x603) in v.as_object().into_iter().flatten() {
        let at604 = &At::Key(at, k602);
        match k602.as_str() {
            "migration_id" => {
                check_operation_id(x603, at604)?;
            }
            "held_before" => {
                refuse(!(x603.is_boolean()), at604, "not boolean")?;
            }
            _ => {
                return at604.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k605, x606) in v.as_object().into_iter().flatten() {
        let at607 = &At::Key(at, k605);
        match k605.as_str() {
            "migration_id" => {
                check_operation_id(x606, at607)?;
            }
            _ => {
                return at607.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "released" => {
                refuse(!(x609.is_boolean()), at610, "not boolean")?;
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k611, x612) in v.as_object().into_iter().flatten() {
        let at613 = &At::Key(at, k611);
        match k611.as_str() {
            "node_id" => {
                check_node_id(x612, at613)?;
            }
            "instance_uid" => {
                check_instance_uid(x612, at613)?;
            }
            _ => {
                return at613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k614, x615) in v.as_object().into_iter().flatten() {
        let at616 = &At::Key(at, k614);
        match k614.as_str() {
            "mutation" => {
                check_node_mutation_request(x615, at616)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x615, at616).is_ok())
                    + usize::from(x615.is_null());
                refuse(
                    matched != 1,
                    at616,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at616.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x618, at619)?;
            }
            "capture" => {
                check_node_live_fs_capture(x618, at619)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
                refuse(below(x618, 1), at619, "below 1")?;
                refuse(above(x618, 600000), at619, "above 600000")?;
            }
            _ => {
                return at619.fail("unknown field");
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
    for (k620, x621) in v.as_object().into_iter().flatten() {
        let at622 = &At::Key(at, k620);
        match k620.as_str() {
            "request_id" => {
                refuse(!(x621.is_string()), at622, "not string")?;
                refuse(!fits(&RE_4, x621), at622, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x621, at622)?;
            }
            "operation_id" => {
                check_operation_id(x621, at622)?;
            }
            "operation_digest" => {
                check_manifest_digest(x621, at622)?;
            }
            "slot" => {
                refuse(!(is_integer(x621)), at622, "not integer")?;
                refuse(below(x621, 0), at622, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x621, at622)?;
            }
            "tenant_id" => {
                check_tenant_id(x621, at622)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x621, at622)?;
            }
            "virt" => {
                check_tenant_virt(x621, at622)?;
            }
            "resources" => {
                check_resource_request(x621, at622)?;
            }
            "class" => {
                check_sandbox_class(x621, at622)?;
            }
            "limits" => {
                check_sandbox_limits(x621, at622)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x621, at622)?;
            }
            "network" => {
                check_node_network_input(x621, at622)?;
            }
            "labels" => {
                refuse(!(x621.is_object()), at622, "not object")?;
                for (k623, x624) in x621.as_object().into_iter().flatten() {
                    let at625 = &At::Key(at622, k623);
                    refuse(!(x624.is_string()), at625, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x621, at622)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x621, at622)?;
            }
            "archive_target" => {
                check_archive_target(x621, at622)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x621)), at622, "not integer")?;
                refuse(below(x621, 0), at622, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x621, at622)?;
            }
            _ => {
                return at622.fail("unknown field");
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
    for (k626, x627) in v.as_object().into_iter().flatten() {
        let at628 = &At::Key(at, k626);
        match k626.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x627, at628)?;
            }
            "slot" => {
                refuse(!(is_integer(x627)), at628, "not integer")?;
                refuse(below(x627, 0), at628, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x627, at628).is_ok())
                    + usize::from(x627.is_null());
                refuse(
                    matched != 1,
                    at628,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x627, at628).is_ok())
                    + usize::from(x627.is_null());
                refuse(
                    matched != 1,
                    at628,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at628.fail("unknown field");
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
    for (k629, x630) in v.as_object().into_iter().flatten() {
        let at631 = &At::Key(at, k629);
        match k629.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x630, at631)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x630)), at631, "not integer")?;
                refuse(below(x630, 2), at631, "below 2")?;
                refuse(above(x630, 1048576), at631, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x630.is_boolean()), at631, "not boolean")?;
            }
            _ => {
                return at631.fail("unknown field");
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
    for (k632, x633) in v.as_object().into_iter().flatten() {
        let at634 = &At::Key(at, k632);
        match k632.as_str() {
            "name" => {
                refuse(!(x633.is_string()), at634, "not string")?;
                refuse(chars_above(x633, 32), at634, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x633),
                    at634,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x633.is_string()), at634, "not string")?;
                refuse(chars_below(x633, 2), at634, "shorter than 2 characters")?;
                refuse(
                    chars_above(x633, 4096),
                    at634,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x633, at634)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x633, at634)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x633, at634)?;
            }
            "cache" => {
                refuse(!(x633.is_boolean()), at634, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x633)), at634, "not integer")?;
                refuse(below(x633, 1), at634, "below 1")?;
                refuse(above(x633, 3600), at634, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x633, at634)?;
            }
            _ => {
                return at634.fail("unknown field");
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
    for (k635, x636) in v.as_object().into_iter().flatten() {
        let at637 = &At::Key(at, k635);
        match k635.as_str() {
            "dax" => {
                check_node_mount_dax(x636, at637)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x636, at637)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x636)), at637, "not integer")?;
                refuse(below(x636, 1), at637, "below 1")?;
                refuse(above(x636, 64), at637, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x636)), at637, "not integer")?;
                refuse(below(x636, 1), at637, "below 1")?;
                refuse(above(x636, 32768), at637, "above 32768")?;
            }
            _ => {
                return at637.fail("unknown field");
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
    for (k638, x639) in v.as_object().into_iter().flatten() {
        let at640 = &At::Key(at, k638);
        match k638.as_str() {
            "kind" => {
                check_node_mount_source_kind(x639, at640)?;
            }
            "path" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(chars_below(x639, 1), at640, "shorter than 1 characters")?;
                refuse(
                    chars_above(x639, 4096),
                    at640,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(chars_below(x639, 1), at640, "shorter than 1 characters")?;
                refuse(chars_above(x639, 107), at640, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(chars_below(x639, 1), at640, "shorter than 1 characters")?;
                refuse(chars_above(x639, 512), at640, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(chars_above(x639, 64), at640, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x639),
                    at640,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(chars_below(x639, 1), at640, "shorter than 1 characters")?;
                refuse(chars_above(x639, 256), at640, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x639.is_object()), at640, "not object")?;
                for (k641, x642) in x639.as_object().into_iter().flatten() {
                    let at643 = &At::Key(at640, k641);
                    refuse(!(x642.is_string()), at643, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 1), at640, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x639, at640)?;
            }
            "owner" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(
                    !fits(&RE_14, x639),
                    at640,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
                refuse(above(x639, 4095), at640, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x639, at640)?;
            }
            "subpath" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(chars_below(x639, 1), at640, "shorter than 1 characters")?;
                refuse(chars_above(x639, 512), at640, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x639.is_string()), at640, "not string")?;
                refuse(
                    !fits(&RE_9, x639),
                    at640,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at640.fail("unknown field");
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
    for (k644, x645) in v.as_object().into_iter().flatten() {
        let at646 = &At::Key(at, k644);
        match k644.as_str() {
            "request_id" => {
                refuse(!(x645.is_string()), at646, "not string")?;
                refuse(!fits(&RE_4, x645), at646, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x645, at646)?;
            }
            "operation_digest" => {
                check_manifest_digest(x645, at646)?;
            }
            "tenant_id" => {
                check_tenant_id(x645, at646)?;
            }
            _ => {
                return at646.fail("unknown field");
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
    for (k647, x648) in v.as_object().into_iter().flatten() {
        let at649 = &At::Key(at, k647);
        match k647.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x648)), at649, "not integer")?;
                refuse(below(x648, 0), at649, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x648, at649)?;
            }
            _ => {
                return at649.fail("unknown field");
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
    for (k650, x651) in v.as_object().into_iter().flatten() {
        let at652 = &At::Key(at, k650);
        match k650.as_str() {
            "egress_mode" => {
                check_egress_mode(x651, at652)?;
            }
            "required_capabilities" => {
                refuse(!(x651.is_array()), at652, "not array")?;
                refuse(!unique(x651), at652, "items repeat")?;
                for (i, x653) in x651.as_array().into_iter().flatten().enumerate() {
                    let at654 = &At::Index(at652, i);
                    check_node_network_requirement(x653, at654)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x651)), at652, "not integer")?;
                refuse(below(x651, 1), at652, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x651, at652)?;
            }
            "policy" => {
                check_network_policy_binding(x651, at652)?;
            }
            "inline" => {
                check_network_policy_document(x651, at652)?;
            }
            "dns" => {
                check_network_dns(x651, at652)?;
            }
            _ => {
                return at652.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k655, x656) in v.as_object().into_iter().flatten() {
        let at657 = &At::Key(at, k655);
        match k655.as_str() {
            "tenant_id" => {
                check_tenant_id(x656, at657)?;
            }
            "required" => {
                refuse(!(x656.is_array()), at657, "not array")?;
                refuse(items_above(x656, 16), at657, "more than 16 items")?;
                refuse(!unique(x656), at657, "items repeat")?;
                for (i, x658) in x656.as_array().into_iter().flatten().enumerate() {
                    let at659 = &At::Index(at657, i);
                    check_network_policy_reference(x658, at659)?;
                }
            }
            _ => {
                return at657.fail("unknown field");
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
    for (k660, x661) in v.as_object().into_iter().flatten() {
        let at662 = &At::Key(at, k660);
        match k660.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x661, at662)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x661)), at662, "not integer")?;
                refuse(below(x661, 0), at662, "below 0")?;
            }
            "revoked" => {
                refuse(!(x661.is_boolean()), at662, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x661, at662)?;
            }
            _ => {
                return at662.fail("unknown field");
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
    for (k663, x664) in v.as_object().into_iter().flatten() {
        let at665 = &At::Key(at, k663);
        match k663.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x664)), at665, "not integer")?;
                refuse(below(x664, 1), at665, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x664, at665)?;
            }
            "created_at" => {
                refuse(!(is_integer(x664)), at665, "not integer")?;
            }
            _ => {
                return at665.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k666, x667) in v.as_object().into_iter().flatten() {
        let at668 = &At::Key(at, k666);
        match k666.as_str() {
            "notices" => {
                refuse(!(x667.is_array()), at668, "not array")?;
                refuse(items_below(x667, 1), at668, "fewer than 1 items")?;
                refuse(items_above(x667, 1024), at668, "more than 1024 items")?;
                for (i, x669) in x667.as_array().into_iter().flatten().enumerate() {
                    let at670 = &At::Index(at668, i);
                    check_node_notice_request(x669, at670)?;
                }
            }
            _ => {
                return at668.fail("unknown field");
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
    for (k671, x672) in v.as_object().into_iter().flatten() {
        let at673 = &At::Key(at, k671);
        match k671.as_str() {
            "notices" => {
                refuse(!(x672.is_array()), at673, "not array")?;
                for (i, x674) in x672.as_array().into_iter().flatten().enumerate() {
                    let at675 = &At::Index(at673, i);
                    check_node_notice(x674, at675)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x672) || x672.is_null()),
                    at673,
                    "not integer or null",
                )?;
                refuse(below(x672, 0), at673, "below 0")?;
            }
            _ => {
                return at673.fail("unknown field");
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
    for (k676, x677) in v.as_object().into_iter().flatten() {
        let at678 = &At::Key(at, k676);
        match k676.as_str() {
            "kind" => {
                check_node_notice_kind(x677, at678)?;
            }
            "subject" => {
                refuse(!(x677.is_string()), at678, "not string")?;
                refuse(chars_below(x677, 1), at678, "shorter than 1 characters")?;
                refuse(chars_above(x677, 128), at678, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x677, at678)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x677, at678).is_ok())
                    + usize::from(x677.is_null());
                refuse(
                    matched != 1,
                    at678,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x677, at678)?;
            }
            _ => {
                return at678.fail("unknown field");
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
    for (k679, x680) in v.as_object().into_iter().flatten() {
        let at681 = &At::Key(at, k679);
        match k679.as_str() {
            "name" => {
                check_node_image_digest(x680, at681)?;
            }
            "copy" => {
                check_copy_id(x680, at681)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x680)), at681, "not integer")?;
                refuse(below(x680, 1), at681, "below 1")?;
            }
            _ => {
                return at681.fail("unknown field");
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
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "origin" => {
                check_origin_id(x683, at684)?;
            }
            "objects" => {
                refuse(!(x683.is_array()), at684, "not array")?;
                refuse(items_below(x683, 1), at684, "fewer than 1 items")?;
                refuse(items_above(x683, 64), at684, "more than 64 items")?;
                for (i, x685) in x683.as_array().into_iter().flatten().enumerate() {
                    let at686 = &At::Index(at684, i);
                    check_node_object_copy(x685, at686)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
            }
            _ => {
                return at684.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k687, x688) in v.as_object().into_iter().flatten() {
        let at689 = &At::Key(at, k687);
        match k687.as_str() {
            "verified" => {
                refuse(!(x688.is_array()), at689, "not array")?;
                refuse(items_above(x688, 64), at689, "more than 64 items")?;
                for (i, x690) in x688.as_array().into_iter().flatten().enumerate() {
                    let at691 = &At::Index(at689, i);
                    check_node_image_digest(x690, at691)?;
                }
            }
            _ => {
                return at689.fail("unknown field");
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
    for (k692, x693) in v.as_object().into_iter().flatten() {
        let at694 = &At::Key(at, k692);
        match k692.as_str() {
            "operation_id" => {
                check_operation_id(x693, at694)?;
            }
            "disposition_url" => {
                refuse(!(x693.is_string()), at694, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x693, at694)?;
            }
            _ => {
                return at694.fail("unknown field");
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
    for (k695, x696) in v.as_object().into_iter().flatten() {
        let at697 = &At::Key(at, k695);
        match k695.as_str() {
            "operation_id" => {
                check_operation_id(x696, at697)?;
            }
            "disposition" => {
                check_disposition(x696, at697)?;
            }
            "phase" => {
                check_node_operation_phase(x696, at697)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x696, at697).is_ok())
                    + usize::from(x696.is_null());
                refuse(
                    matched != 1,
                    at697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x696, at697).is_ok())
                    + usize::from(x696.is_null());
                refuse(
                    matched != 1,
                    at697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x696, at697).is_ok())
                    + usize::from(x696.is_null());
                refuse(
                    matched != 1,
                    at697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x696, at697).is_ok())
                    + usize::from(x696.is_null());
                refuse(
                    matched != 1,
                    at697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x696, at697).is_ok())
                    + usize::from(x696.is_null());
                refuse(
                    matched != 1,
                    at697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x696, at697).is_ok())
                    + usize::from(x696.is_null());
                refuse(
                    matched != 1,
                    at697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x696)), at697, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x696, at697).is_ok())
                    + usize::from(x696.is_null());
                refuse(
                    matched != 1,
                    at697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at697.fail("unknown field");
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
    for (k698, x699) in v.as_object().into_iter().flatten() {
        let at700 = &At::Key(at, k698);
        match k698.as_str() {
            "mutation" => {
                check_node_mutation_request(x699, at700)?;
            }
            "kind" => {
                check_pause_kind(x699, at700)?;
            }
            "retention" => {
                check_pause_retention(x699, at700)?;
            }
            "reuse" => {
                check_snapshot_reuse(x699, at700)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
                refuse(below(x699, 1), at700, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x699, at700)?;
            }
            "memory_compression" => {
                check_memory_compression(x699, at700)?;
            }
            "handoff" => {
                check_handoff_plan(x699, at700)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
                refuse(below(x699, 100), at700, "below 100")?;
                refuse(above(x699, 600000), at700, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x699.is_boolean()), at700, "not boolean")?;
            }
            _ => {
                return at700.fail("unknown field");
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
    for (k701, x702) in v.as_object().into_iter().flatten() {
        let at703 = &At::Key(at, k701);
        match k701.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x702, at703)?;
            }
            "source_execution_id" => {
                check_execution_id(x702, at703)?;
            }
            "tenancy" => {
                check_tenancy(x702, at703)?;
            }
            "state" => {
                refuse(!(x702.is_string()), at703, "not string")?;
                refuse(
                    !(matches!(x702.as_str(), Some("paused_local_ready"))),
                    at703,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x702, at703)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x702, at703)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x702)), at703, "not integer")?;
            }
            _ => {
                return at703.fail("unknown field");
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
    for (k704, x705) in v.as_object().into_iter().flatten() {
        let at706 = &At::Key(at, k704);
        match k704.as_str() {
            "endpoint_id" => {
                refuse(!(x705.is_string()), at706, "not string")?;
                refuse(!fits(&RE_1, x705), at706, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x705.is_array()), at706, "not array")?;
                refuse(items_above(x705, 32), at706, "more than 32 items")?;
                for (i, x707) in x705.as_array().into_iter().flatten().enumerate() {
                    let at708 = &At::Index(at706, i);
                    refuse(!(x707.is_string()), at708, "not string")?;
                    refuse(chars_below(x707, 1), at708, "shorter than 1 characters")?;
                    refuse(chars_above(x707, 256), at708, "longer than 256 characters")?;
                }
            }
            _ => {
                return at706.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k709, x710) in v.as_object().into_iter().flatten() {
        let at711 = &At::Key(at, k709);
        match k709.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x710)), at711, "not integer")?;
            }
            "outcome" => {
                refuse(!(x710.is_string()), at711, "not string")?;
                refuse(
                    !(matches!(x710.as_str(), Some("unreachable"))),
                    at711,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at711.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k712, x713) in v.as_object().into_iter().flatten() {
        let at714 = &At::Key(at, k712);
        match k712.as_str() {
            "class" => {
                check_node_publication_failure_class(x713, at714)?;
            }
            "reason" => {
                refuse(!(x713.is_string()), at714, "not string")?;
            }
            _ => {
                return at714.fail("unknown field");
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
    for (k715, x716) in v.as_object().into_iter().flatten() {
        let at717 = &At::Key(at, k715);
        match k715.as_str() {
            "operation_id" => {
                check_operation_id(x716, at717)?;
            }
            "fence" => {
                refuse(!(is_integer(x716)), at717, "not integer")?;
                refuse(below(x716, 0), at717, "below 0")?;
            }
            "stale" => {
                refuse(!(x716.is_array()), at717, "not array")?;
                refuse(items_above(x716, 4096), at717, "more than 4096 items")?;
                for (i, x718) in x716.as_array().into_iter().flatten().enumerate() {
                    let at719 = &At::Index(at717, i);
                    check_origin_object_name(x718, at719)?;
                }
            }
            _ => {
                return at717.fail("unknown field");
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
    for (k720, x721) in v.as_object().into_iter().flatten() {
        let at722 = &At::Key(at, k720);
        match k720.as_str() {
            "artifact_id" => {
                check_artifact_id(x721, at722)?;
            }
            "operation_id" => {
                check_operation_id(x721, at722)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x721, at722).is_ok())
                    + usize::from(x721.is_null());
                refuse(
                    matched != 1,
                    at722,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x721, at722).is_ok())
                    + usize::from(x721.is_null());
                refuse(
                    matched != 1,
                    at722,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x721)), at722, "not integer")?;
                refuse(below(x721, 0), at722, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x721, at722)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x721) || x721.is_null()),
                    at722,
                    "not integer or null",
                )?;
                refuse(below(x721, 1), at722, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x721) || x721.is_null()),
                    at722,
                    "not integer or null",
                )?;
                refuse(below(x721, 1), at722, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x721) || x721.is_null()),
                    at722,
                    "not integer or null",
                )?;
                refuse(below(x721, 1), at722, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x721.is_string() || x721.is_null()),
                    at722,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x721, at722).is_ok())
                    + usize::from(x721.is_null());
                refuse(
                    matched != 1,
                    at722,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x721, at722).is_ok())
                    + usize::from(x721.is_null());
                refuse(
                    matched != 1,
                    at722,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x721.is_array()), at722, "not array")?;
                refuse(items_above(x721, 4096), at722, "more than 4096 items")?;
                for (i, x723) in x721.as_array().into_iter().flatten().enumerate() {
                    let at724 = &At::Index(at722, i);
                    check_object_copy_ref(x723, at724)?;
                }
            }
            "object_digests" => {
                refuse(!(x721.is_array()), at722, "not array")?;
                refuse(!unique(x721), at722, "items repeat")?;
                for (i, x725) in x721.as_array().into_iter().flatten().enumerate() {
                    let at726 = &At::Index(at722, i);
                    check_origin_object_name(x725, at726)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x721) || x721.is_null()),
                    at722,
                    "not integer or null",
                )?;
                refuse(below(x721, 1), at722, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x721, at722).is_ok())
                    + usize::from(x721.is_null());
                refuse(
                    matched != 1,
                    at722,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x721, at722)?;
            }
            _ => {
                return at722.fail("unknown field");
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
    for (k727, x728) in v.as_object().into_iter().flatten() {
        let at729 = &At::Key(at, k727);
        match k727.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x728, at729)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x728, at729)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x728, at729)?;
            }
            "start" => {
                check_template_start(x728, at729)?;
            }
            "memory_compression" => {
                check_memory_compression(x728, at729)?;
            }
            "tools" => {
                check_template_tools(x728, at729)?;
            }
            _ => {
                return at729.fail("unknown field");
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
    for (k730, x731) in v.as_object().into_iter().flatten() {
        let at732 = &At::Key(at, k730);
        match k730.as_str() {
            "instance" => {
                check_node_instance_key(x731, at732)?;
            }
            "node_tag" => {
                check_node_tag(x731, at732)?;
            }
            "control_address" => {
                refuse(!(x731.is_string()), at732, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x731.is_string()), at732, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x731, at732).is_ok())
                    + usize::from(x731.is_null());
                refuse(
                    matched != 1,
                    at732,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x731.is_boolean()), at732, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x731)), at732, "not integer")?;
                refuse(below(x731, 1), at732, "below 1")?;
                refuse(above(x731, 300), at732, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x731)), at732, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x731, at732)?;
            }
            "capabilities" => {
                refuse(!(x731.is_array()), at732, "not array")?;
                refuse(!unique(x731), at732, "items repeat")?;
                for (i, x733) in x731.as_array().into_iter().flatten().enumerate() {
                    let at734 = &At::Index(at732, i);
                    refuse(!(x733.is_string()), at734, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x731, at732)?;
            }
            "network" => {
                check_network_capability(x731, at732)?;
            }
            "cpu" => {
                check_node_cpu_label(x731, at732)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x731, at732).is_ok())
                    + usize::from(x731.is_null());
                refuse(
                    matched != 1,
                    at732,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x731, at732)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x731, at732)?;
            }
            "peer" => {
                check_node_peer_endpoint(x731, at732)?;
            }
            _ => {
                return at732.fail("unknown field");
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
    for (k735, x736) in v.as_object().into_iter().flatten() {
        let at737 = &At::Key(at, k735);
        match k735.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x736)), at737, "not integer")?;
                refuse(below(x736, 0), at737, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x736.is_array()), at737, "not array")?;
                for (i, x738) in x736.as_array().into_iter().flatten().enumerate() {
                    let at739 = &At::Index(at737, i);
                    check_condemnation(x738, at739)?;
                }
            }
            _ => {
                return at737.fail("unknown field");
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
    for (k740, x741) in v.as_object().into_iter().flatten() {
        let at742 = &At::Key(at, k740);
        match k740.as_str() {
            "instance" => {
                check_node_instance_key(x741, at742)?;
            }
            "node_tag" => {
                check_node_tag(x741, at742)?;
            }
            "control_address" => {
                refuse(!(x741.is_string()), at742, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x741.is_string()), at742, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x741, at742).is_ok())
                    + usize::from(x741.is_null());
                refuse(
                    matched != 1,
                    at742,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x741)), at742, "not integer")?;
                refuse(below(x741, 1), at742, "below 1")?;
                refuse(above(x741, 300), at742, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x741)), at742, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x741, at742)?;
            }
            "capabilities" => {
                refuse(!(x741.is_array()), at742, "not array")?;
                refuse(!unique(x741), at742, "items repeat")?;
                for (i, x743) in x741.as_array().into_iter().flatten().enumerate() {
                    let at744 = &At::Index(at742, i);
                    refuse(!(x743.is_string()), at744, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x741, at742)?;
            }
            "network" => {
                check_network_capability(x741, at742)?;
            }
            "cpu" => {
                check_node_cpu_label(x741, at742)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x741, at742).is_ok())
                    + usize::from(x741.is_null());
                refuse(
                    matched != 1,
                    at742,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x741, at742)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x741, at742)?;
            }
            "peer" => {
                check_node_peer_endpoint(x741, at742)?;
            }
            _ => {
                return at742.fail("unknown field");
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
    for (k745, x746) in v.as_object().into_iter().flatten() {
        let at747 = &At::Key(at, k745);
        match k745.as_str() {
            "epoch" => {
                check_feed_epoch(x746, at747)?;
            }
            "revision" => {
                refuse(!(is_integer(x746)), at747, "not integer")?;
                refuse(below(x746, 0), at747, "below 0")?;
            }
            "nodes" => {
                refuse(!(x746.is_array()), at747, "not array")?;
                for (i, x748) in x746.as_array().into_iter().flatten().enumerate() {
                    let at749 = &At::Index(at747, i);
                    check_node_record(x748, at749)?;
                }
            }
            _ => {
                return at747.fail("unknown field");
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
    for (k750, x751) in v.as_object().into_iter().flatten() {
        let at752 = &At::Key(at, k750);
        match k750.as_str() {
            "mutation" => {
                check_node_mutation_request(x751, at752)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x751)), at752, "not integer")?;
                refuse(below(x751, 1), at752, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x751)), at752, "not integer")?;
                refuse(below(x751, 1), at752, "below 1")?;
                refuse(above(x751, 32), at752, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x751)), at752, "not integer")?;
                refuse(below(x751, 1), at752, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x751, at752)?;
            }
            _ => {
                return at752.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k753, x754) in v.as_object().into_iter().flatten() {
        let at755 = &At::Key(at, k753);
        refuse(!(is_integer(x754)), at755, "not integer")?;
        refuse(below(x754, 0), at755, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k756, x757) in v.as_object().into_iter().flatten() {
        let at758 = &At::Key(at, k756);
        match k756.as_str() {
            "revision" => {
                refuse(!(is_integer(x757)), at758, "not integer")?;
                refuse(below(x757, 1), at758, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x757.is_array()), at758, "not array")?;
                for (i, x759) in x757.as_array().into_iter().flatten().enumerate() {
                    let at760 = &At::Index(at758, i);
                    refuse(!(x759.is_string()), at760, "not string")?;
                }
            }
            _ => {
                return at758.fail("unknown field");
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
    for (k761, x762) in v.as_object().into_iter().flatten() {
        let at763 = &At::Key(at, k761);
        match k761.as_str() {
            "mutation" => {
                check_node_mutation_request(x762, at763)?;
            }
            "expected_instance" => {
                check_node_instance_key(x762, at763)?;
            }
            "run" => {
                check_node_run_fence(x762, at763)?;
            }
            "restart" => {
                check_restart_application_request(x762, at763)?;
            }
            _ => {
                return at763.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "tenancy" => {
                check_tenancy(x765, at766)?;
            }
            "operation_id" => {
                check_operation_id(x765, at766)?;
            }
            _ => {
                return at766.fail("unknown field");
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
    for (k767, x768) in v.as_object().into_iter().flatten() {
        let at769 = &At::Key(at, k767);
        match k767.as_str() {
            "tenancy" => {
                check_tenancy(x768, at769)?;
            }
            "operation_id" => {
                check_operation_id(x768, at769)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x768)), at769, "not integer")?;
            }
            _ => {
                return at769.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k770, x771) in v.as_object().into_iter().flatten() {
        let at772 = &At::Key(at, k770);
        match k770.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x771, at772)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x771, at772).is_ok())
                    + usize::from(x771.is_null());
                refuse(
                    matched != 1,
                    at772,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at772.fail("unknown field");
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
    for (k773, x774) in v.as_object().into_iter().flatten() {
        let at775 = &At::Key(at, k773);
        match k773.as_str() {
            "restart_application" => {
                refuse(!(x774.is_boolean()), at775, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x774.is_string()), at775, "not string")?;
                refuse(!fits(&RE_4, x774), at775, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x774, at775)?;
            }
            "operation_digest" => {
                check_manifest_digest(x774, at775)?;
            }
            "tenant_id" => {
                check_tenant_id(x774, at775)?;
            }
            "tenancy" => {
                check_tenancy(x774, at775)?;
            }
            "instance_uid" => {
                refuse(!(x774.is_string()), at775, "not string")?;
                refuse(!fits(&RE_4, x774), at775, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x774, at775)?;
            }
            "resume_mode" => {
                check_resume_mode(x774, at775)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x774, at775)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x774, at775)?;
            }
            "virt" => {
                check_tenant_virt(x774, at775)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x774, at775)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x774, at775)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x774)), at775, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x774)), at775, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x774)), at775, "not integer")?;
                refuse(below(x774, 0), at775, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x774, at775)?;
            }
            "archive_target" => {
                check_archive_target(x774, at775)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x774, at775)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x774, at775)?;
            }
            "expiry" => {
                check_restore_expiry(x774, at775)?;
            }
            "activation" => {
                check_restore_activation(x774, at775)?;
            }
            "inbound_hold" => {
                check_operation_id(x774, at775)?;
            }
            _ => {
                return at775.fail("unknown field");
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
    for (k776, x777) in v.as_object().into_iter().flatten() {
        let at778 = &At::Key(at, k776);
        match k776.as_str() {
            "kind" => {
                refuse(!(x777.is_string()), at778, "not string")?;
                refuse(
                    !(matches!(x777.as_str(), Some("restore_snapshot_configured"))),
                    at778,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x777.is_string()), at778, "not string")?;
                refuse(chars_below(x777, 1), at778, "shorter than 1 characters")?;
                refuse(chars_above(x777, 256), at778, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x777, at778)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x777, at778)?;
            }
            "mounts" => {
                refuse(!(x777.is_array()), at778, "not array")?;
                refuse(items_above(x777, 64), at778, "more than 64 items")?;
                for (i, x779) in x777.as_array().into_iter().flatten().enumerate() {
                    let at780 = &At::Index(at778, i);
                    check_node_mount_declaration(x779, at780)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x777, at778)?;
            }
            _ => {
                return at778.fail("unknown field");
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
    for (k781, x782) in v.as_object().into_iter().flatten() {
        let at783 = &At::Key(at, k781);
        match k781.as_str() {
            "kind" => {
                refuse(!(x782.is_string()), at783, "not string")?;
                refuse(
                    !(matches!(x782.as_str(), Some("restore_snapshot_registered"))),
                    at783,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x782, at783)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x782, at783)?;
            }
            "application" => {
                check_template_start(x782, at783)?;
            }
            "mounts" => {
                refuse(!(x782.is_array()), at783, "not array")?;
                refuse(items_above(x782, 64), at783, "more than 64 items")?;
                for (i, x784) in x782.as_array().into_iter().flatten().enumerate() {
                    let at785 = &At::Index(at783, i);
                    check_node_mount_declaration(x784, at785)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x782, at783)?;
            }
            _ => {
                return at783.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k786, x787) in v.as_object().into_iter().flatten() {
        let at788 = &At::Key(at, k786);
        match k786.as_str() {
            "kind" => {
                refuse(!(x787.is_string()), at788, "not string")?;
                refuse(
                    !(matches!(x787.as_str(), Some("restore_startup_local"))),
                    at788,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x787.is_string()), at788, "not string")?;
                refuse(chars_below(x787, 1), at788, "shorter than 1 characters")?;
                refuse(chars_above(x787, 256), at788, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x787, at788)?;
            }
            "warm" => {
                check_node_warm_spec(x787, at788)?;
            }
            "mounts" => {
                refuse(!(x787.is_array()), at788, "not array")?;
                refuse(items_above(x787, 64), at788, "more than 64 items")?;
                for (i, x789) in x787.as_array().into_iter().flatten().enumerate() {
                    let at790 = &At::Index(at788, i);
                    check_node_mount_declaration(x789, at790)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x787, at788)?;
            }
            "toolkit_mounts" => {
                refuse(!(x787.is_array()), at788, "not array")?;
                refuse(items_above(x787, 8), at788, "more than 8 items")?;
                for (i, x791) in x787.as_array().into_iter().flatten().enumerate() {
                    let at792 = &At::Index(at788, i);
                    check_node_toolkit_mount(x791, at792)?;
                }
            }
            "export_path" => {
                refuse(!(x787.is_string()), at788, "not string")?;
                refuse(chars_below(x787, 2), at788, "shorter than 2 characters")?;
                refuse(
                    chars_above(x787, 4096),
                    at788,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at788.fail("unknown field");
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
    for (k793, x794) in v.as_object().into_iter().flatten() {
        let at795 = &At::Key(at, k793);
        match k793.as_str() {
            "kind" => {
                refuse(!(x794.is_string()), at795, "not string")?;
                refuse(
                    !(matches!(x794.as_str(), Some("restore_startup_registered"))),
                    at795,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x794, at795)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x794, at795)?;
            }
            "warm" => {
                check_node_warm_spec(x794, at795)?;
            }
            "application" => {
                check_template_start(x794, at795)?;
            }
            "mounts" => {
                refuse(!(x794.is_array()), at795, "not array")?;
                refuse(items_above(x794, 64), at795, "more than 64 items")?;
                for (i, x796) in x794.as_array().into_iter().flatten().enumerate() {
                    let at797 = &At::Index(at795, i);
                    check_node_mount_declaration(x796, at797)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x794, at795)?;
            }
            "toolkit_mounts" => {
                refuse(!(x794.is_array()), at795, "not array")?;
                refuse(items_above(x794, 8), at795, "more than 8 items")?;
                for (i, x798) in x794.as_array().into_iter().flatten().enumerate() {
                    let at799 = &At::Index(at795, i);
                    check_node_toolkit_mount(x798, at799)?;
                }
            }
            "export_path" => {
                refuse(!(x794.is_string()), at795, "not string")?;
                refuse(chars_below(x794, 2), at795, "shorter than 2 characters")?;
                refuse(
                    chars_above(x794, 4096),
                    at795,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at795.fail("unknown field");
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
    for (k800, x801) in v.as_object().into_iter().flatten() {
        let at802 = &At::Key(at, k800);
        match k800.as_str() {
            "state" => {
                check_node_restore_state(x801, at802)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x801, at802).is_ok())
                    + usize::from(x801.is_null());
                refuse(
                    matched != 1,
                    at802,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at802.fail("unknown field");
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
    for (k803, x804) in v.as_object().into_iter().flatten() {
        let at805 = &At::Key(at, k803);
        match k803.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x804, at805)?;
            }
            "execution_id" => {
                check_execution_id(x804, at805)?;
            }
            "tenancy" => {
                check_tenancy(x804, at805)?;
            }
            "seq" => {
                check_node_sequence(x804, at805)?;
            }
            "resume_mode" => {
                check_resume_mode(x804, at805)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x804, at805)?;
            }
            "effective_network" => {
                check_node_effective_network(x804, at805)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x804, at805)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x804)), at805, "not integer")?;
            }
            "application_start" => {
                check_application_start(x804, at805)?;
            }
            "resources" => {
                check_resource_request(x804, at805)?;
            }
            _ => {
                return at805.fail("unknown field");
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
    for (k806, x807) in v.as_object().into_iter().flatten() {
        let at808 = &At::Key(at, k806);
        match k806.as_str() {
            "restart_application" => {
                refuse(!(x807.is_boolean()), at808, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x807.is_string()), at808, "not string")?;
                refuse(!fits(&RE_4, x807), at808, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x807, at808)?;
            }
            "operation_digest" => {
                check_manifest_digest(x807, at808)?;
            }
            "tenant_id" => {
                check_tenant_id(x807, at808)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x807, at808)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x807, at808)?;
            }
            "network_authority" => {
                check_node_network_authority(x807, at808)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x807)), at808, "not integer")?;
                refuse(below(x807, 1), at808, "below 1")?;
                refuse(above(x807, 32), at808, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x807)), at808, "not integer")?;
                refuse(below(x807, 1), at808, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x807, at808)?;
            }
            _ => {
                return at808.fail("unknown field");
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
    for (k809, x810) in v.as_object().into_iter().flatten() {
        let at811 = &At::Key(at, k809);
        match k809.as_str() {
            "mutation" => {
                check_node_mutation_request(x810, at811)?;
            }
            "execution_id" => {
                check_execution_id(x810, at811)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x810, at811)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x810, at811)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x810, at811)?;
            }
            _ => {
                return at811.fail("unknown field");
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
    for (k812, x813) in v.as_object().into_iter().flatten() {
        let at814 = &At::Key(at, k812);
        match k812.as_str() {
            "operation_id" => {
                check_operation_id(x813, at814)?;
            }
            "blocks" => {
                refuse(!(is_integer(x813)), at814, "not integer")?;
                refuse(below(x813, 0), at814, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x813)), at814, "not integer")?;
                refuse(below(x813, 1), at814, "below 1")?;
            }
            _ => {
                return at814.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k815, x816) in v.as_object().into_iter().flatten() {
        let at817 = &At::Key(at, k815);
        match k815.as_str() {
            "mutation" => {
                check_node_mutation_request(x816, at817)?;
            }
            _ => {
                return at817.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k818, x819) in v.as_object().into_iter().flatten() {
        let at820 = &At::Key(at, k818);
        match k818.as_str() {
            "tenancy" => {
                check_tenancy(x819, at820)?;
            }
            "execution_id" => {
                check_execution_id(x819, at820)?;
            }
            _ => {
                return at820.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k821, x822) in v.as_object().into_iter().flatten() {
        let at823 = &At::Key(at, k821);
        match k821.as_str() {
            "export_path" => {
                refuse(!(x822.is_string()), at823, "not string")?;
                refuse(chars_below(x822, 2), at823, "shorter than 2 characters")?;
                refuse(
                    chars_above(x822, 4096),
                    at823,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x822.is_array()), at823, "not array")?;
                refuse(items_above(x822, 16), at823, "more than 16 items")?;
                for (i, x824) in x822.as_array().into_iter().flatten().enumerate() {
                    let at825 = &At::Index(at823, i);
                    check_node_export(x824, at825)?;
                }
            }
            _ => {
                return at823.fail("unknown field");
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
    for (k826, x827) in v.as_object().into_iter().flatten() {
        let at828 = &At::Key(at, k826);
        match k826.as_str() {
            "mutation" => {
                check_node_mutation_request(x827, at828)?;
            }
            "labels" => {
                refuse(!(x827.is_object()), at828, "not object")?;
                for (k829, x830) in x827.as_object().into_iter().flatten() {
                    let at831 = &At::Key(at828, k829);
                    refuse(!(x830.is_string()), at831, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x827, at828)?;
            }
            _ => {
                return at828.fail("unknown field");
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
    for (k832, x833) in v.as_object().into_iter().flatten() {
        let at834 = &At::Key(at, k832);
        match k832.as_str() {
            "tenant_id" => {
                check_tenant_id(x833, at834)?;
            }
            "cursor" => {
                refuse(
                    !(x833.is_string() || x833.is_null()),
                    at834,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x833)), at834, "not integer")?;
                refuse(below(x833, 1), at834, "below 1")?;
                refuse(above(x833, 1000), at834, "above 1000")?;
            }
            "labels" => {
                refuse(!(x833.is_object()), at834, "not object")?;
                refuse(fields_above(x833, 16), at834, "more than 16 fields")?;
                for (k835, x836) in x833.as_object().into_iter().flatten() {
                    let at837 = &At::Key(at834, k835);
                    refuse(!(x836.is_string()), at837, "not string")?;
                }
            }
            "states" => {
                refuse(!(x833.is_array()), at834, "not array")?;
                refuse(items_above(x833, 32), at834, "more than 32 items")?;
                for (i, x838) in x833.as_array().into_iter().flatten().enumerate() {
                    let at839 = &At::Index(at834, i);
                    check_node_sandbox_lifecycle(x838, at839)?;
                }
            }
            _ => {
                return at834.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k840, x841) in v.as_object().into_iter().flatten() {
        let at842 = &At::Key(at, k840);
        match k840.as_str() {
            "sandboxes" => {
                refuse(!(x841.is_array()), at842, "not array")?;
                for (i, x843) in x841.as_array().into_iter().flatten().enumerate() {
                    let at844 = &At::Index(at842, i);
                    check_node_sandbox_record(x843, at844)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x841.is_string() || x841.is_null()),
                    at842,
                    "not string or null",
                )?;
            }
            _ => {
                return at842.fail("unknown field");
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
    for (k845, x846) in v.as_object().into_iter().flatten() {
        let at847 = &At::Key(at, k845);
        match k845.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x846, at847)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x846, at847).is_ok())
                    + usize::from(x846.is_null());
                refuse(
                    matched != 1,
                    at847,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x846, at847)?;
            }
            "template_ref" => {
                refuse(!(x846.is_string()), at847, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x846, at847)?;
            }
            "backend" => {
                check_node_backend(x846, at847)?;
            }
            "cpu_template" => {
                refuse(!(x846.is_string()), at847, "not string")?;
                refuse(chars_below(x846, 1), at847, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x846, at847)?;
            }
            "tenancy" => {
                check_tenancy(x846, at847)?;
            }
            "owner" => {
                check_node_instance_key(x846, at847)?;
            }
            "seq" => {
                check_node_sequence(x846, at847)?;
            }
            "resources" => {
                check_resource_request(x846, at847)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x846)), at847, "not integer")?;
                refuse(below(x846, 1), at847, "below 1")?;
                refuse(above(x846, 32), at847, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x846, at847)?;
            }
            "class" => {
                check_sandbox_class(x846, at847)?;
            }
            "limits" => {
                check_sandbox_limits(x846, at847)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x846, at847)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x846, at847)?;
            }
            "labels" => {
                refuse(!(x846.is_object()), at847, "not object")?;
                for (k848, x849) in x846.as_object().into_iter().flatten() {
                    let at850 = &At::Key(at847, k848);
                    refuse(!(x849.is_string()), at850, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x846, at847)?;
            }
            "effective_network" => {
                check_node_effective_network(x846, at847)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x846, at847).is_ok())
                    + usize::from(x846.is_null());
                refuse(
                    matched != 1,
                    at847,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x846, at847).is_ok())
                    + usize::from(x846.is_null());
                refuse(
                    matched != 1,
                    at847,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x846, at847).is_ok())
                    + usize::from(x846.is_null());
                refuse(
                    matched != 1,
                    at847,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x846, at847)?;
            }
            "application_start" => {
                check_application_start(x846, at847)?;
            }
            "warm_key" => {
                check_warm_key(x846, at847)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x846, at847)?;
            }
            "ended_here" => {
                refuse(!(x846.is_boolean()), at847, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x846.is_boolean()), at847, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x846.is_array()), at847, "not array")?;
                refuse(items_above(x846, 64), at847, "more than 64 items")?;
                for (i, x851) in x846.as_array().into_iter().flatten().enumerate() {
                    let at852 = &At::Index(at847, i);
                    check_node_mount_declaration(x851, at852)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x846, at847)?;
            }
            "toolkit_mounts" => {
                refuse(!(x846.is_array()), at847, "not array")?;
                refuse(items_above(x846, 8), at847, "more than 8 items")?;
                for (i, x853) in x846.as_array().into_iter().flatten().enumerate() {
                    let at854 = &At::Index(at847, i);
                    check_node_toolkit_mount(x853, at854)?;
                }
            }
            "export_path" => {
                refuse(!(x846.is_string()), at847, "not string")?;
                refuse(chars_below(x846, 2), at847, "shorter than 2 characters")?;
                refuse(
                    chars_above(x846, 4096),
                    at847,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x846.is_array()), at847, "not array")?;
                refuse(items_above(x846, 16), at847, "more than 16 items")?;
                for (i, x855) in x846.as_array().into_iter().flatten().enumerate() {
                    let at856 = &At::Index(at847, i);
                    check_node_export(x855, at856)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x846, at847)?;
            }
            "created_at" => {
                refuse(!(is_integer(x846)), at847, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x846)), at847, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x846)), at847, "not integer")?;
            }
            _ => {
                return at847.fail("unknown field");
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
    for (k857, x858) in v.as_object().into_iter().flatten() {
        let at859 = &At::Key(at, k857);
        match k857.as_str() {
            "restart_application" => {
                refuse(!(x858.is_boolean()), at859, "not boolean")?;
            }
            "env" => {
                refuse(!(x858.is_object()), at859, "not object")?;
                refuse(fields_above(x858, 128), at859, "more than 128 fields")?;
                for (k860, x861) in x858.as_object().into_iter().flatten() {
                    let at862 = &At::Key(at859, k860);
                    refuse(!(x861.is_string()), at862, "not string")?;
                    refuse(
                        chars_above(x861, 32768),
                        at862,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x858)), at859, "not integer")?;
                refuse(below(x858, 1), at859, "below 1")?;
            }
            "request_id" => {
                refuse(!(x858.is_string()), at859, "not string")?;
                refuse(!fits(&RE_4, x858), at859, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x858, at859)?;
            }
            "operation_id" => {
                check_operation_id(x858, at859)?;
            }
            "tenant_id" => {
                check_tenant_id(x858, at859)?;
            }
            "key" => {
                check_warm_key(x858, at859)?;
            }
            "resources" => {
                check_resource_request(x858, at859)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x858, at859)?;
            }
            "network" => {
                check_node_network_input(x858, at859)?;
            }
            "labels" => {
                refuse(!(x858.is_object()), at859, "not object")?;
                for (k863, x864) in x858.as_object().into_iter().flatten() {
                    let at865 = &At::Key(at859, k863);
                    refuse(!(x864.is_string()), at865, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x858, at859)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x858, at859)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x858, at859)?;
            }
            "mounts" => {
                refuse(!(x858.is_array()), at859, "not array")?;
                refuse(items_above(x858, 16), at859, "more than 16 items")?;
                for (i, x866) in x858.as_array().into_iter().flatten().enumerate() {
                    let at867 = &At::Index(at859, i);
                    check_node_mount_declaration(x866, at867)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x858, at859)?;
            }
            "toolkit_mounts" => {
                refuse(!(x858.is_array()), at859, "not array")?;
                refuse(items_above(x858, 8), at859, "more than 8 items")?;
                for (i, x868) in x858.as_array().into_iter().flatten().enumerate() {
                    let at869 = &At::Index(at859, i);
                    check_node_toolkit_mount(x868, at869)?;
                }
            }
            "export_path" => {
                refuse(!(x858.is_string()), at859, "not string")?;
                refuse(chars_below(x858, 2), at859, "shorter than 2 characters")?;
                refuse(
                    chars_above(x858, 4096),
                    at859,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at859.fail("unknown field");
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
    for (k870, x871) in v.as_object().into_iter().flatten() {
        let at872 = &At::Key(at, k870);
        match k870.as_str() {
            "outcome" => {
                check_node_take_outcome(x871, at872)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x871, at872).is_ok())
                    + usize::from(x871.is_null());
                refuse(
                    matched != 1,
                    at872,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x871, at872).is_ok())
                    + usize::from(x871.is_null());
                refuse(
                    matched != 1,
                    at872,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at872.fail("unknown field");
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
    for (k873, x874) in v.as_object().into_iter().flatten() {
        let at875 = &At::Key(at, k873);
        match k873.as_str() {
            "mutation" => {
                check_node_mutation_request(x874, at875)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x874, at875)?;
            }
            "workload" => {
                check_node_workload(x874, at875)?;
            }
            "resources" => {
                check_resource_request(x874, at875)?;
            }
            "artifact_id" => {
                check_artifact_id(x874, at875)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x874, at875).is_ok())
                    + usize::from(x874.is_null());
                refuse(
                    matched != 1,
                    at875,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x874, at875)?;
            }
            "hydrate" => {
                refuse(!(x874.is_boolean()), at875, "not boolean")?;
            }
            _ => {
                return at875.fail("unknown field");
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
    for (k876, x877) in v.as_object().into_iter().flatten() {
        let at878 = &At::Key(at, k876);
        match k876.as_str() {
            "mutation" => {
                check_node_mutation_request(x877, at878)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x877, at878)?;
            }
            "object_compression" => {
                check_object_compression(x877, at878)?;
            }
            "origin" => {
                refuse(!(x877.is_string()), at878, "not string")?;
                refuse(chars_below(x877, 1), at878, "shorter than 1 characters")?;
                refuse(chars_above(x877, 128), at878, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x877, at878)?;
            }
            "startup" => {
                check_node_publish_startup(x877, at878)?;
            }
            "drop_page_cache" => {
                refuse(!(x877.is_boolean()), at878, "not boolean")?;
            }
            _ => {
                return at878.fail("unknown field");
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
    for (k879, x880) in v.as_object().into_iter().flatten() {
        let at881 = &At::Key(at, k879);
        match k879.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x880, at881)?;
            }
            "manifest" => {
                refuse(!(x880.is_object()), at881, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x880.is_array()), at881, "not array")?;
                refuse(items_above(x880, 5), at881, "more than 5 items")?;
                for (i, x882) in x880.as_array().into_iter().flatten().enumerate() {
                    let at883 = &At::Index(at881, i);
                    refuse(!(x882.is_object()), at883, "not object")?;
                }
            }
            "images" => {
                refuse(!(x880.is_array()), at881, "not array")?;
                refuse(items_below(x880, 1), at881, "fewer than 1 items")?;
                refuse(items_above(x880, 6), at881, "more than 6 items")?;
                for (i, x884) in x880.as_array().into_iter().flatten().enumerate() {
                    let at885 = &At::Index(at881, i);
                    check_published_image(x884, at885)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x880.is_string()), at881, "not string")?;
                refuse(
                    !fits(&RE_3, x880),
                    at881,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x880.is_array()), at881, "not array")?;
                refuse(items_above(x880, 4096), at881, "more than 4096 items")?;
                for (i, x886) in x880.as_array().into_iter().flatten().enumerate() {
                    let at887 = &At::Index(at881, i);
                    check_object_copy_ref(x886, at887)?;
                }
            }
            "durable_location" => {
                refuse(!(x880.is_string()), at881, "not string")?;
                refuse(chars_below(x880, 1), at881, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x880)), at881, "not integer")?;
                refuse(below(x880, 0), at881, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x880, at881)?;
            }
            _ => {
                return at881.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k888, x889) in v.as_object().into_iter().flatten() {
        let at890 = &At::Key(at, k888);
        match k888.as_str() {
            "operation_id" => {
                check_operation_id(x889, at890)?;
            }
            "state" => {
                check_node_toolkit_build_state(x889, at890)?;
            }
            "digest" => {
                check_node_image_digest(x889, at890)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x889)), at890, "not integer")?;
                refuse(below(x889, 1), at890, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x889, at890)?;
            }
            "origin" => {
                refuse(!(x889.is_string()), at890, "not string")?;
                refuse(chars_below(x889, 1), at890, "shorter than 1 characters")?;
                refuse(chars_above(x889, 256), at890, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x889.is_string()), at890, "not string")?;
                refuse(
                    chars_above(x889, 4096),
                    at890,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at890.fail("unknown field");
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
    for (k891, x892) in v.as_object().into_iter().flatten() {
        let at893 = &At::Key(at, k891);
        match k891.as_str() {
            "operation_id" => {
                check_operation_id(x892, at893)?;
            }
            "toolkit" => {
                check_artifact_id(x892, at893)?;
            }
            "tenant_id" => {
                check_tenant_id(x892, at893)?;
            }
            "source" => {
                check_node_toolkit_source(x892, at893)?;
            }
            "format" => {
                check_node_toolkit_format(x892, at893)?;
            }
            "extract" => {
                refuse(!(x892.is_boolean()), at893, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x892, at893)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x892)), at893, "not integer")?;
                refuse(below(x892, 4096), at893, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x892)), at893, "not integer")?;
                refuse(below(x892, 0), at893, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x892.is_array()), at893, "not array")?;
                refuse(items_above(x892, 256), at893, "more than 256 items")?;
                for (i, x894) in x892.as_array().into_iter().flatten().enumerate() {
                    let at895 = &At::Index(at893, i);
                    refuse(!(x894.is_string()), at895, "not string")?;
                    refuse(chars_below(x894, 1), at895, "shorter than 1 characters")?;
                    refuse(chars_above(x894, 253), at895, "longer than 253 characters")?;
                }
            }
            _ => {
                return at893.fail("unknown field");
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
    for (k896, x897) in v.as_object().into_iter().flatten() {
        let at898 = &At::Key(at, k896);
        match k896.as_str() {
            "toolkit" => {
                check_artifact_id(x897, at898)?;
            }
            "digest" => {
                check_node_image_digest(x897, at898)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x897)), at898, "not integer")?;
                refuse(below(x897, 1), at898, "below 1")?;
            }
            "path" => {
                refuse(!(x897.is_string()), at898, "not string")?;
                refuse(chars_below(x897, 2), at898, "shorter than 2 characters")?;
                refuse(
                    chars_above(x897, 4096),
                    at898,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x897, at898)?;
            }
            "index" => {
                refuse(!(is_integer(x897)), at898, "not integer")?;
                refuse(below(x897, 0), at898, "below 0")?;
                refuse(above(x897, 23), at898, "above 23")?;
            }
            "copy" => {
                refuse(!(x897.is_string()), at898, "not string")?;
                refuse(!fits(&RE_4, x897), at898, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at898.fail("unknown field");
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
    for (k899, x900) in v.as_object().into_iter().flatten() {
        let at901 = &At::Key(at, k899);
        match k899.as_str() {
            "uid" => {
                refuse(!(is_integer(x900)), at901, "not integer")?;
                refuse(below(x900, 0), at901, "below 0")?;
                refuse(above(x900, 4294967294), at901, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x900)), at901, "not integer")?;
                refuse(below(x900, 0), at901, "below 0")?;
                refuse(above(x900, 4294967294), at901, "above 4294967294")?;
            }
            _ => {
                return at901.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k902, x903) in v.as_object().into_iter().flatten() {
        let at904 = &At::Key(at, k902);
        match k902.as_str() {
            "url" => {
                refuse(!(x903.is_string()), at904, "not string")?;
                refuse(chars_below(x903, 8), at904, "shorter than 8 characters")?;
                refuse(
                    chars_above(x903, 4096),
                    at904,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x903.is_string()), at904, "not string")?;
                refuse(chars_below(x903, 8), at904, "shorter than 8 characters")?;
                refuse(
                    chars_above(x903, 1024),
                    at904,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x903.is_string()), at904, "not string")?;
                refuse(chars_below(x903, 1), at904, "shorter than 1 characters")?;
                refuse(chars_above(x903, 64), at904, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x903.is_string()), at904, "not string")?;
                refuse(chars_below(x903, 1), at904, "shorter than 1 characters")?;
                refuse(chars_above(x903, 256), at904, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x903.is_string()), at904, "not string")?;
                refuse(chars_below(x903, 1), at904, "shorter than 1 characters")?;
                refuse(
                    chars_above(x903, 1024),
                    at904,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x903.is_string()), at904, "not string")?;
                refuse(chars_below(x903, 1), at904, "shorter than 1 characters")?;
                refuse(
                    chars_above(x903, 4096),
                    at904,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at904.fail("unknown field");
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
    for (k905, x906) in v.as_object().into_iter().flatten() {
        let at907 = &At::Key(at, k905);
        match k905.as_str() {
            "mutation" => {
                check_node_mutation_request(x906, at907)?;
            }
            "expected_instance" => {
                check_node_instance_key(x906, at907)?;
            }
            "run" => {
                check_node_run_fence(x906, at907)?;
            }
            "update" => {
                check_update_environment_request(x906, at907)?;
            }
            _ => {
                return at907.fail("unknown field");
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
    for (k908, x909) in v.as_object().into_iter().flatten() {
        let at910 = &At::Key(at, k908);
        match k908.as_str() {
            "mutation" => {
                check_node_mutation_request(x909, at910)?;
            }
            "expected_instance" => {
                check_node_instance_key(x909, at910)?;
            }
            "run" => {
                check_node_run_fence(x909, at910)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x909)), at910, "not integer")?;
                refuse(below(x909, 1), at910, "below 1")?;
            }
            "network" => {
                check_node_network_input(x909, at910)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x909)), at910, "not integer")?;
                refuse(below(x909, 1), at910, "below 1")?;
                refuse(above(x909, 30000), at910, "above 30000")?;
            }
            _ => {
                return at910.fail("unknown field");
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
    for (k911, x912) in v.as_object().into_iter().flatten() {
        let at913 = &At::Key(at, k911);
        match k911.as_str() {
            "tenant_id" => {
                check_tenant_id(x912, at913)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x912, at913)?;
            }
            _ => {
                return at913.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k914, x915) in v.as_object().into_iter().flatten() {
        let at916 = &At::Key(at, k914);
        match k914.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x915, at916)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x915, at916).is_ok())
                    + usize::from(x915.is_null());
                refuse(
                    matched != 1,
                    at916,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at916.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k917, x918) in v.as_object().into_iter().flatten() {
        let at919 = &At::Key(at, k917);
        match k917.as_str() {
            "tenant_id" => {
                check_tenant_id(x918, at919)?;
            }
            "key" => {
                check_warm_key(x918, at919)?;
            }
            _ => {
                return at919.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k920, x921) in v.as_object().into_iter().flatten() {
        let at922 = &At::Key(at, k920);
        match k920.as_str() {
            "sandboxes" => {
                refuse(!(x921.is_array()), at922, "not array")?;
                refuse(items_above(x921, 1024), at922, "more than 1024 items")?;
                for (i, x923) in x921.as_array().into_iter().flatten().enumerate() {
                    let at924 = &At::Index(at922, i);
                    check_node_warm_listed(x923, at924)?;
                }
            }
            "truncated" => {
                refuse(!(x921.is_boolean()), at922, "not boolean")?;
            }
            _ => {
                return at922.fail("unknown field");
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
    for (k925, x926) in v.as_object().into_iter().flatten() {
        let at927 = &At::Key(at, k925);
        match k925.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x926, at927)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x926)), at927, "not integer")?;
                refuse(below(x926, 0), at927, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x926.is_boolean()), at927, "not boolean")?;
            }
            _ => {
                return at927.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k928, x929) in v.as_object().into_iter().flatten() {
        let at930 = &At::Key(at, k928);
        match k928.as_str() {
            "key" => {
                check_warm_key(x929, at930)?;
            }
            "frozen" => {
                refuse(!(x929.is_boolean()), at930, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x929.is_boolean()), at930, "not boolean")?;
            }
            _ => {
                return at930.fail("unknown field");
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
    for (k931, x932) in v.as_object().into_iter().flatten() {
        let at933 = &At::Key(at, k931);
        match k931.as_str() {
            "epoch" => {
                check_feed_epoch(x932, at933)?;
            }
            "reset" => {
                refuse(!(x932.is_boolean()), at933, "not boolean")?;
            }
            "more" => {
                refuse(!(x932.is_boolean()), at933, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x932)), at933, "not integer")?;
                refuse(below(x932, 0), at933, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x932)), at933, "not integer")?;
                refuse(below(x932, 0), at933, "below 0")?;
            }
            "events" => {
                refuse(!(x932.is_array()), at933, "not array")?;
                for (i, x934) in x932.as_array().into_iter().flatten().enumerate() {
                    let at935 = &At::Index(at933, i);
                    check_node_watch_event(x934, at935)?;
                }
            }
            _ => {
                return at933.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k936, x937) in v.as_object().into_iter().flatten() {
        let at938 = &At::Key(at, k936);
        match k936.as_str() {
            "revision" => {
                refuse(!(is_integer(x937)), at938, "not integer")?;
                refuse(below(x937, 1), at938, "below 1")?;
            }
            "node" => {
                check_node_record(x937, at938)?;
            }
            _ => {
                return at938.fail("unknown field");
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
    for (k939, x940) in v.as_object().into_iter().flatten() {
        let at941 = &At::Key(at, k939);
        match k939.as_str() {
            "restart_application" => {
                refuse(!(x940.is_boolean()), at941, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x940, at941)?;
            }
            "start" => {
                check_node_start(x940, at941)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x940)), at941, "not integer")?;
                refuse(below(x940, 1), at941, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x940, at941)?;
            }
            "network" => {
                check_node_network_input(x940, at941)?;
            }
            "labels" => {
                refuse(!(x940.is_object()), at941, "not object")?;
                for (k942, x943) in x940.as_object().into_iter().flatten() {
                    let at944 = &At::Key(at941, k942);
                    refuse(!(x943.is_string()), at944, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x940, at941)?;
            }
            "limits" => {
                check_sandbox_limits(x940, at941)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x940, at941)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x940, at941)?;
            }
            "remote_memory" => {
                refuse(!(x940.is_array()), at941, "not array")?;
                refuse(items_above(x940, 1), at941, "more than 1 items")?;
                refuse(!unique(x940), at941, "items repeat")?;
                for (i, x945) in x940.as_array().into_iter().flatten().enumerate() {
                    let at946 = &At::Index(at941, i);
                    check_remote_memory_backend(x945, at946)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x940, at941)?;
            }
            "archive_target" => {
                check_archive_target(x940, at941)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x940)), at941, "not integer")?;
                refuse(below(x940, 0), at941, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x940, at941)?;
            }
            "env" => {
                refuse(!(x940.is_object()), at941, "not object")?;
                refuse(fields_above(x940, 128), at941, "more than 128 fields")?;
                for (k947, x948) in x940.as_object().into_iter().flatten() {
                    let at949 = &At::Key(at941, k947);
                    refuse(!(x948.is_string()), at949, "not string")?;
                    refuse(
                        chars_above(x948, 32768),
                        at949,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at941.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k950, x951) in v.as_object().into_iter().flatten() {
        let at952 = &At::Key(at, k950);
        match k950.as_str() {
            "nodes" => {
                refuse(!(x951.is_array()), at952, "not array")?;
                for (i, x953) in x951.as_array().into_iter().flatten().enumerate() {
                    let at954 = &At::Index(at952, i);
                    check_node_heard(x953, at954)?;
                }
            }
            _ => {
                return at952.fail("unknown field");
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
    for (k955, x956) in v.as_object().into_iter().flatten() {
        let at957 = &At::Key(at, k955);
        match k955.as_str() {
            "name" => {
                check_origin_object_name(x956, at957)?;
            }
            "copy" => {
                check_copy_id(x956, at957)?;
            }
            "new" => {
                refuse(!(x956.is_boolean()), at957, "not boolean")?;
            }
            _ => {
                return at957.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k958, x959) in v.as_object().into_iter().flatten() {
        let at960 = &At::Key(at, k958);
        match k958.as_str() {
            "reached" => {
                refuse(!(x959.is_array()), at960, "not array")?;
                for (i, x961) in x959.as_array().into_iter().flatten().enumerate() {
                    let at962 = &At::Index(at960, i);
                    check_origin_object_key(x961, at962)?;
                }
            }
            _ => {
                return at960.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k963, x964) in v.as_object().into_iter().flatten() {
        let at965 = &At::Key(at, k963);
        match k963.as_str() {
            "keys" => {
                refuse(!(x964.is_array()), at965, "not array")?;
                refuse(items_above(x964, 1000), at965, "more than 1000 items")?;
                for (i, x966) in x964.as_array().into_iter().flatten().enumerate() {
                    let at967 = &At::Index(at965, i);
                    check_origin_object_key(x966, at967)?;
                }
            }
            _ => {
                return at965.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k968, x969) in v.as_object().into_iter().flatten() {
        let at970 = &At::Key(at, k968);
        match k968.as_str() {
            "operations" => {
                refuse(!(x969.is_array()), at970, "not array")?;
                for (i, x971) in x969.as_array().into_iter().flatten().enumerate() {
                    let at972 = &At::Index(at970, i);
                    check_internal_operation_view(x971, at972)?;
                }
            }
            _ => {
                return at970.fail("unknown field");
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
    for (k973, x974) in v.as_object().into_iter().flatten() {
        let at975 = &At::Key(at, k973);
        match k973.as_str() {
            "operation_id" => {
                check_operation_id(x974, at975)?;
            }
            "tenant_id" => {
                check_tenant_id(x974, at975)?;
            }
            "idempotency_key" => {
                refuse(!(x974.is_string()), at975, "not string")?;
                refuse(chars_below(x974, 1), at975, "shorter than 1 characters")?;
                refuse(chars_above(x974, 256), at975, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x974, at975)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x974, at975).is_ok())
                    + usize::from(x974.is_null());
                refuse(
                    matched != 1,
                    at975,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x974, at975)?;
            }
            "requested_completion" => {
                check_requested_completion(x974, at975)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x974, at975).is_ok())
                    + usize::from(x974.is_null());
                refuse(
                    matched != 1,
                    at975,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x974, at975).is_ok())
                    + usize::from(x974.is_null());
                refuse(
                    matched != 1,
                    at975,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x974.is_array()), at975, "not array")?;
                for (i, x976) in x974.as_array().into_iter().flatten().enumerate() {
                    let at977 = &At::Index(at975, i);
                    check_internal_operation_child(x976, at977)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x974)), at975, "not integer")?;
            }
            _ => {
                return at975.fail("unknown field");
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
    for (k978, x979) in v.as_object().into_iter().flatten() {
        let at980 = &At::Key(at, k978);
        match k978.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x979)), at980, "not integer")?;
                refuse(below(x979, 1), at980, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x979, at980)?;
            }
            _ => {
                return at980.fail("unknown field");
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
    for (k981, x982) in v.as_object().into_iter().flatten() {
        let at983 = &At::Key(at, k981);
        match k981.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x982)), at983, "not integer")?;
                refuse(below(x982, 0), at983, "below 0")?;
            }
            "events" => {
                refuse(!(x982.is_array()), at983, "not array")?;
                for (i, x984) in x982.as_array().into_iter().flatten().enumerate() {
                    let at985 = &At::Index(at983, i);
                    check_operation_event(x984, at985)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x982) || x982.is_null()),
                    at983,
                    "not integer or null",
                )?;
            }
            _ => {
                return at983.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k986, x987) in v.as_object().into_iter().flatten() {
        let at988 = &At::Key(at, k986);
        match k986.as_str() {
            "error" => {
                check_internal_error(x987, at988)?;
            }
            "caller" => {
                check_node_instance_key(x987, at988)?;
            }
            _ => {
                return at988.fail("unknown field");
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
    for (k989, x990) in v.as_object().into_iter().flatten() {
        let at991 = &At::Key(at, k989);
        match k989.as_str() {
            "operation_id" => {
                check_operation_id(x990, at991)?;
            }
            "revision" => {
                refuse(!(is_integer(x990)), at991, "not integer")?;
                refuse(below(x990, 0), at991, "below 0")?;
            }
            _ => {
                return at991.fail("unknown field");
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
    for (k992, x993) in v.as_object().into_iter().flatten() {
        let at994 = &At::Key(at, k992);
        match k992.as_str() {
            "operation_id" => {
                check_operation_id(x993, at994)?;
            }
            "granted" => {
                refuse(!(x993.is_boolean()), at994, "not boolean")?;
            }
            "holder" => {
                refuse(!(x993.is_string()), at994, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x993)), at994, "not integer")?;
                refuse(below(x993, 1), at994, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x993)), at994, "not integer")?;
            }
            _ => {
                return at994.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k995, x996) in v.as_object().into_iter().flatten() {
        let at997 = &At::Key(at, k995);
        match k995.as_str() {
            "holder" => {
                refuse(!(x996.is_string()), at997, "not string")?;
                refuse(chars_below(x996, 1), at997, "shorter than 1 characters")?;
                refuse(chars_above(x996, 256), at997, "longer than 256 characters")?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x996)), at997, "not integer")?;
                refuse(below(x996, 1), at997, "below 1")?;
                refuse(above(x996, 3600), at997, "above 3600")?;
            }
            _ => {
                return at997.fail("unknown field");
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
    for (k998, x999) in v.as_object().into_iter().flatten() {
        let at1000 = &At::Key(at, k998);
        match k998.as_str() {
            "operations" => {
                refuse(!(x999.is_array()), at1000, "not array")?;
                refuse(items_above(x999, 512), at1000, "more than 512 items")?;
                for (i, x1001) in x999.as_array().into_iter().flatten().enumerate() {
                    let at1002 = &At::Index(at1000, i);
                    check_operation_known(x1001, at1002)?;
                }
            }
            _ => {
                return at1000.fail("unknown field");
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
    for (k1003, x1004) in v.as_object().into_iter().flatten() {
        let at1005 = &At::Key(at, k1003);
        match k1003.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1004)), at1005, "not integer")?;
                refuse(below(x1004, 1), at1005, "below 1")?;
            }
            "holder" => {
                refuse(!(x1004.is_string()), at1005, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1004)), at1005, "not integer")?;
                refuse(below(x1004, 1), at1005, "below 1")?;
            }
            "status" => {
                check_operation_status(x1004, at1005)?;
            }
            "phase" => {
                check_operation_phase(x1004, at1005)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1004, at1005).is_ok())
                    + usize::from(x1004.is_null());
                refuse(
                    matched != 1,
                    at1005,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1004, at1005).is_ok())
                    + usize::from(x1004.is_null());
                refuse(
                    matched != 1,
                    at1005,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1004.is_array()), at1005, "not array")?;
                for (i, x1006) in x1004.as_array().into_iter().flatten().enumerate() {
                    let at1007 = &At::Index(at1005, i);
                    check_internal_operation_child(x1006, at1007)?;
                }
            }
            "result" => {
                refuse(
                    !(x1004.is_object() || x1004.is_null()),
                    at1005,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1004, at1005).is_ok())
                    + usize::from(x1004.is_null());
                refuse(
                    matched != 1,
                    at1005,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1005.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1008, x1009) in v.as_object().into_iter().flatten() {
        let at1010 = &At::Key(at, k1008);
        match k1008.as_str() {
            "copies" => {
                refuse(!(x1009.is_array()), at1010, "not array")?;
                for (i, x1011) in x1009.as_array().into_iter().flatten().enumerate() {
                    let at1012 = &At::Index(at1010, i);
                    check_origin_copies_answer_copies_item(x1011, at1012)?;
                }
            }
            _ => {
                return at1010.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1013, x1014) in v.as_object().into_iter().flatten() {
        let at1015 = &At::Key(at, k1013);
        match k1013.as_str() {
            "name" => {
                refuse(!(x1014.is_string()), at1015, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1014.is_string() || x1014.is_null()),
                    at1015,
                    "not string or null",
                )?;
            }
            _ => {
                return at1015.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1016, x1017) in v.as_object().into_iter().flatten() {
        let at1018 = &At::Key(at, k1016);
        match k1016.as_str() {
            "names" => {
                refuse(!(x1017.is_array()), at1018, "not array")?;
                refuse(items_below(x1017, 1), at1018, "fewer than 1 items")?;
                refuse(items_above(x1017, 4096), at1018, "more than 4096 items")?;
                refuse(!unique(x1017), at1018, "items repeat")?;
                for (i, x1019) in x1017.as_array().into_iter().flatten().enumerate() {
                    let at1020 = &At::Index(at1018, i);
                    refuse(!(x1019.is_string()), at1020, "not string")?;
                    refuse(chars_below(x1019, 1), at1020, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1018.fail("unknown field");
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
    for (k1021, x1022) in v.as_object().into_iter().flatten() {
        let at1023 = &At::Key(at, k1021);
        match k1021.as_str() {
            "root" => {
                check_blob_digest(x1022, at1023)?;
            }
            "holders" => {
                refuse(!(x1022.is_array()), at1023, "not array")?;
                refuse(items_below(x1022, 1), at1023, "fewer than 1 items")?;
                refuse(items_above(x1022, 16), at1023, "more than 16 items")?;
                refuse(!unique(x1022), at1023, "items repeat")?;
                for (i, x1024) in x1022.as_array().into_iter().flatten().enumerate() {
                    let at1025 = &At::Index(at1023, i);
                    check_node_instance_key(x1024, at1025)?;
                }
            }
            _ => {
                return at1023.fail("unknown field");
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
    for (k1026, x1027) in v.as_object().into_iter().flatten() {
        let at1028 = &At::Key(at, k1026);
        match k1026.as_str() {
            "instance" => {
                check_node_instance_key(x1027, at1028)?;
            }
            "endpoint_id" => {
                refuse(!(x1027.is_string()), at1028, "not string")?;
                refuse(chars_below(x1027, 1), at1028, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1027, 256),
                    at1028,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1027.is_array()), at1028, "not array")?;
                refuse(items_above(x1027, 32), at1028, "more than 32 items")?;
                for (i, x1029) in x1027.as_array().into_iter().flatten().enumerate() {
                    let at1030 = &At::Index(at1028, i);
                    refuse(!(x1029.is_string()), at1030, "not string")?;
                }
            }
            _ => {
                return at1028.fail("unknown field");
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
    for (k1031, x1032) in v.as_object().into_iter().flatten() {
        let at1033 = &At::Key(at, k1031);
        match k1031.as_str() {
            "kind" => {
                refuse(!(x1032.is_string()), at1033, "not string")?;
                refuse(
                    !(matches!(x1032.as_str(), Some("pending"))),
                    at1033,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1032, at1033)?;
            }
            "tenancy" => {
                check_tenancy(x1032, at1033)?;
            }
            "operation_id" => {
                check_operation_id(x1032, at1033)?;
            }
            _ => {
                return at1033.fail("unknown field");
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
    for (k1034, x1035) in v.as_object().into_iter().flatten() {
        let at1036 = &At::Key(at, k1034);
        match k1034.as_str() {
            "artifact_id" => {
                check_artifact_id(x1035, at1036)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1035, at1036)?;
            }
            "source" => {
                check_node_instance_key(x1035, at1036)?;
            }
            "resume_mode" => {
                check_resume_mode(x1035, at1036)?;
            }
            "operation_id" => {
                check_operation_id(x1035, at1036)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1035)), at1036, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1035)), at1036, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1035.is_boolean()), at1036, "not boolean")?;
            }
            _ => {
                return at1036.fail("unknown field");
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
    for (k1037, x1038) in v.as_object().into_iter().flatten() {
        let at1039 = &At::Key(at, k1037);
        match k1037.as_str() {
            "role" => {
                check_published_image_role(x1038, at1039)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1038, at1039)?;
            }
            "filesystem" => {
                check_template_filesystem(x1038, at1039)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1038, at1039).is_ok())
                    + usize::from(x1038.is_null());
                refuse(
                    matched != 1,
                    at1039,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1039.fail("unknown field");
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
    for (k1040, x1041) in v.as_object().into_iter().flatten() {
        let at1042 = &At::Key(at, k1040);
        match k1040.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1041, at1042)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1041, at1042)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1041)), at1042, "not integer")?;
                refuse(below(x1041, 1), at1042, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1041)), at1042, "not integer")?;
                refuse(below(x1041, 128), at1042, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1041, at1042)?;
            }
            _ => {
                return at1042.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1043, x1044) in v.as_object().into_iter().flatten() {
        let at1045 = &At::Key(at, k1043);
        match k1043.as_str() {
            "digest" => {
                check_node_image_digest(x1044, at1045)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1044)), at1045, "not integer")?;
                refuse(below(x1044, 1), at1045, "below 1")?;
            }
            "copy" => {
                refuse(!(x1044.is_string()), at1045, "not string")?;
                refuse(!fits(&RE_4, x1044), at1045, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1045.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1046, x1047) in v.as_object().into_iter().flatten() {
        let at1048 = &At::Key(at, k1046);
        match k1046.as_str() {
            "toolkits" => {
                refuse(!(x1047.is_array()), at1048, "not array")?;
                for (i, x1049) in x1047.as_array().into_iter().flatten().enumerate() {
                    let at1050 = &At::Index(at1048, i);
                    check_pushed_toolkit(x1049, at1050)?;
                }
            }
            _ => {
                return at1048.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1051) in v.as_array().into_iter().flatten().enumerate() {
        let at1052 = &At::Index(at, i);
        check_remote_memory_backend(x1051, at1052)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1053) in v.as_array().into_iter().flatten().enumerate() {
        let at1054 = &At::Index(at, i);
        check_rootfs_realization(x1053, at1054)?;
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
    for (k1055, x1056) in v.as_object().into_iter().flatten() {
        let at1057 = &At::Key(at, k1055);
        match k1055.as_str() {
            "publication_root" => {
                refuse(!(x1056.is_boolean()), at1057, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1056.is_boolean()), at1057, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1056.is_string()), at1057, "not string")?;
                refuse(!fits(&RE_1, x1056), at1057, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1056.is_array()), at1057, "not array")?;
                refuse(items_above(x1056, 8), at1057, "more than 8 items")?;
                for (i, x1058) in x1056.as_array().into_iter().flatten().enumerate() {
                    let at1059 = &At::Index(at1057, i);
                    check_range_provider_hint(x1058, at1059)?;
                }
            }
            "partial" => {
                refuse(!(x1056.is_boolean()), at1057, "not boolean")?;
                refuse(!(x1056.as_bool() == Some(true)), at1057, "not true")?;
            }
            _ => {
                return at1057.fail("unknown field");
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
    for (k1060, x1061) in v.as_object().into_iter().flatten() {
        let at1062 = &At::Key(at, k1060);
        match k1060.as_str() {
            "publication_root" => {
                refuse(!(x1061.is_boolean()), at1062, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1061.is_boolean()), at1062, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1061, at1062).is_ok())
                    + usize::from(x1061.is_null());
                refuse(
                    matched != 1,
                    at1062,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1061.is_string()), at1062, "not string")?;
                refuse(!fits(&RE_1, x1061), at1062, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1061, at1062).is_ok())
                    + usize::from(x1061.is_null());
                refuse(
                    matched != 1,
                    at1062,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1061.is_string()), at1062, "not string")?;
                refuse(chars_below(x1061, 1), at1062, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1061, 240),
                    at1062,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1061, at1062).is_ok())
                    + usize::from(x1061.is_null());
                refuse(
                    matched != 1,
                    at1062,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1062.fail("unknown field");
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
    for (k1063, x1064) in v.as_object().into_iter().flatten() {
        let at1065 = &At::Key(at, k1063);
        match k1063.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1064.is_string()), at1065, "not string")?;
                refuse(chars_below(x1064, 1), at1065, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1064, 256),
                    at1065,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1064.is_string() || x1064.is_null()),
                    at1065,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1064, 256),
                    at1065,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1064.is_string() || x1064.is_null()),
                    at1065,
                    "not string or null",
                )?;
                refuse(chars_above(x1064, 64), at1065, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1064.is_array()), at1065, "not array")?;
                refuse(items_above(x1064, 64), at1065, "more than 64 items")?;
                for (i, x1066) in x1064.as_array().into_iter().flatten().enumerate() {
                    let at1067 = &At::Index(at1065, i);
                    check_range_discovery_interest(x1066, at1067)?;
                }
            }
            _ => {
                return at1065.fail("unknown field");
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
    for (k1068, x1069) in v.as_object().into_iter().flatten() {
        let at1070 = &At::Key(at, k1068);
        match k1068.as_str() {
            "members_generation" => {
                refuse(!(x1069.is_string()), at1070, "not string")?;
                refuse(chars_below(x1069, 1), at1070, "shorter than 1 characters")?;
                refuse(chars_above(x1069, 64), at1070, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1069)), at1070, "not integer")?;
                refuse(below(x1069, 0), at1070, "below 0")?;
            }
            "members" => {
                refuse(!(x1069.is_array()), at1070, "not array")?;
                refuse(items_above(x1069, 256), at1070, "more than 256 items")?;
                for (i, x1071) in x1069.as_array().into_iter().flatten().enumerate() {
                    let at1072 = &At::Index(at1070, i);
                    check_range_peer_member(x1071, at1072)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1069.is_string() || x1069.is_null()),
                    at1070,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1069, 256),
                    at1070,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1069.is_array()), at1070, "not array")?;
                refuse(items_above(x1069, 64), at1070, "more than 64 items")?;
                for (i, x1073) in x1069.as_array().into_iter().flatten().enumerate() {
                    let at1074 = &At::Index(at1070, i);
                    check_range_discovery_coverage(x1073, at1074)?;
                }
            }
            _ => {
                return at1070.fail("unknown field");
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
    for (k1075, x1076) in v.as_object().into_iter().flatten() {
        let at1077 = &At::Key(at, k1075);
        match k1075.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1076, at1077)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 0), at1077, "below 0")?;
            }
            _ => {
                return at1077.fail("unknown field");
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
    for (k1078, x1079) in v.as_object().into_iter().flatten() {
        let at1080 = &At::Key(at, k1078);
        match k1078.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1079, at1080)?;
            }
            "direct_addresses" => {
                refuse(!(x1079.is_array()), at1080, "not array")?;
                refuse(items_above(x1079, 32), at1080, "more than 32 items")?;
                for (i, x1081) in x1079.as_array().into_iter().flatten().enumerate() {
                    let at1082 = &At::Index(at1080, i);
                    refuse(!(x1081.is_string()), at1082, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1079.is_string()), at1080, "not string")?;
                refuse(
                    !fits(&RE_19, x1079),
                    at1080,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1079.is_string()), at1080, "not string")?;
                refuse(
                    !fits(&RE_19, x1079),
                    at1080,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            _ => {
                return at1080.fail("unknown field");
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
    for (k1083, x1084) in v.as_object().into_iter().flatten() {
        let at1085 = &At::Key(at, k1083);
        match k1083.as_str() {
            "artifact_id" => {
                check_artifact_id(x1084, at1085)?;
            }
            "kind" => {
                check_artifact_kind(x1084, at1085)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1084, at1085)?;
            }
            "tenant_id" => {
                check_tenant_id(x1084, at1085)?;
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
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1084, at1085).is_ok())
                    + usize::from(x1084.is_null());
                refuse(
                    matched != 1,
                    at1085,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1084, at1085)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1084) || x1084.is_null()),
                    at1085,
                    "not integer or null",
                )?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1084) || x1084.is_null()),
                    at1085,
                    "not integer or null",
                )?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1084) || x1084.is_null()),
                    at1085,
                    "not integer or null",
                )?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1084)), at1085, "not integer")?;
                refuse(below(x1084, 1), at1085, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1084.is_string()), at1085, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1084)), at1085, "not integer")?;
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
            "holders" => {
                refuse(!(x1084.is_array()), at1085, "not array")?;
                refuse(items_above(x1084, 8), at1085, "more than 8 items")?;
                for (i, x1086) in x1084.as_array().into_iter().flatten().enumerate() {
                    let at1087 = &At::Index(at1085, i);
                    check_peer_holder(x1086, at1087)?;
                }
            }
            _ => {
                return at1085.fail("unknown field");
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
    for (k1088, x1089) in v.as_object().into_iter().flatten() {
        let at1090 = &At::Key(at, k1088);
        match k1088.as_str() {
            "cell_id" => {
                refuse(!(x1089.is_string()), at1090, "not string")?;
            }
            "granted" => {
                refuse(!(x1089.is_boolean()), at1090, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1089.is_string()), at1090, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 1), at1090, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
            }
            _ => {
                return at1090.fail("unknown field");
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
    for (k1091, x1092) in v.as_object().into_iter().flatten() {
        let at1093 = &At::Key(at, k1091);
        match k1091.as_str() {
            "holder" => {
                refuse(!(x1092.is_string()), at1093, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 1), at1093, "below 1")?;
                refuse(above(x1092, 300), at1093, "above 300")?;
            }
            _ => {
                return at1093.fail("unknown field");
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
    for (k1094, x1095) in v.as_object().into_iter().flatten() {
        let at1096 = &At::Key(at, k1094);
        match k1094.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1095, at1096)?;
            }
            "tenancy" => {
                check_tenancy(x1095, at1096)?;
            }
            "operation_id" => {
                check_operation_id(x1095, at1096)?;
            }
            _ => {
                return at1096.fail("unknown field");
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
    for (k1097, x1098) in v.as_object().into_iter().flatten() {
        let at1099 = &At::Key(at, k1097);
        match k1097.as_str() {
            "artifact_id" => {
                check_artifact_id(x1098, at1099)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1098, at1099)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1098.is_string()), at1099, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1098.is_string()), at1099, "not string")?;
                refuse(chars_below(x1098, 1), at1099, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1098, at1099)?;
            }
            "agent_wire" => {
                check_agent_wire(x1098, at1099)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1098, at1099)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1098)), at1099, "not integer")?;
                refuse(below(x1098, 1), at1099, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1098)), at1099, "not integer")?;
                refuse(below(x1098, 1), at1099, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1098)), at1099, "not integer")?;
                refuse(below(x1098, 1), at1099, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1098)), at1099, "not integer")?;
                refuse(below(x1098, 1), at1099, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1098.is_string()), at1099, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1098, at1099).is_ok())
                    + usize::from(x1098.is_null());
                refuse(
                    matched != 1,
                    at1099,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1098, at1099).is_ok())
                    + usize::from(x1098.is_null());
                refuse(
                    matched != 1,
                    at1099,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1099.fail("unknown field");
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
    for (k1100, x1101) in v.as_object().into_iter().flatten() {
        let at1102 = &At::Key(at, k1100);
        match k1100.as_str() {
            "runtime" => {
                check_template_runtime(x1101, at1102)?;
            }
            "artifact_id" => {
                check_artifact_id(x1101, at1102)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1101, at1102)?;
            }
            "origin" => {
                refuse(!(x1101.is_string()), at1102, "not string")?;
                refuse(chars_below(x1101, 1), at1102, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1101, 128),
                    at1102,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1101.is_string()), at1102, "not string")?;
                refuse(chars_below(x1101, 1), at1102, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1101.is_array()), at1102, "not array")?;
                refuse(items_above(x1101, 4096), at1102, "more than 4096 items")?;
                for (i, x1103) in x1101.as_array().into_iter().flatten().enumerate() {
                    let at1104 = &At::Index(at1102, i);
                    check_object_copy_ref(x1103, at1104)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1101.is_array()), at1102, "not array")?;
                refuse(items_above(x1101, 5), at1102, "more than 5 items")?;
                for (i, x1105) in x1101.as_array().into_iter().flatten().enumerate() {
                    let at1106 = &At::Index(at1102, i);
                    refuse(!(x1105.is_object()), at1106, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1101, at1102)?;
            }
            "startups" => {
                refuse(!(x1101.is_array()), at1102, "not array")?;
                refuse(items_above(x1101, 8), at1102, "more than 8 items")?;
                for (i, x1107) in x1101.as_array().into_iter().flatten().enumerate() {
                    let at1108 = &At::Index(at1102, i);
                    check_registered_startup_ref(x1107, at1108)?;
                }
            }
            "level" => {
                check_distribution_level(x1101, at1102)?;
            }
            "flat_disk" => {
                refuse(!(x1101.is_boolean()), at1102, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1101.is_boolean()), at1102, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1101, at1102)?;
            }
            "kernel" => {
                check_tools_kernel(x1101, at1102)?;
            }
            "mount_slots" => {
                refuse(!(x1101.is_array()), at1102, "not array")?;
                refuse(items_above(x1101, 16), at1102, "more than 16 items")?;
                for (i, x1109) in x1101.as_array().into_iter().flatten().enumerate() {
                    let at1110 = &At::Index(at1102, i);
                    check_template_mount_slot(x1109, at1110)?;
                }
            }
            _ => {
                return at1102.fail("unknown field");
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
    for (i, x1111) in v.as_array().into_iter().flatten().enumerate() {
        let at1112 = &At::Index(at, i);
        check_remote_memory_backend(x1111, at1112)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1113, x1114) in v.as_object().into_iter().flatten() {
        let at1115 = &At::Key(at, k1113);
        match k1113.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1114, at1115)?;
            }
            "stale" => {
                refuse(!(x1114.is_array()), at1115, "not array")?;
                refuse(items_above(x1114, 4096), at1115, "more than 4096 items")?;
                for (i, x1116) in x1114.as_array().into_iter().flatten().enumerate() {
                    let at1117 = &At::Index(at1115, i);
                    check_origin_object_name(x1116, at1117)?;
                }
            }
            _ => {
                return at1115.fail("unknown field");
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
    for (k1118, x1119) in v.as_object().into_iter().flatten() {
        let at1120 = &At::Key(at, k1118);
        match k1118.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1119, at1120)?;
            }
            "tenancy" => {
                check_tenancy(x1119, at1120)?;
            }
            "round" => {
                refuse(!(is_integer(x1119)), at1120, "not integer")?;
                refuse(below(x1119, 1), at1120, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1119, at1120)?;
            }
            "artifact" => {
                check_archive_artifact(x1119, at1120)?;
            }
            "resume_mode" => {
                check_resume_mode(x1119, at1120)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1119, at1120)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1119)), at1120, "not integer")?;
            }
            _ => {
                return at1120.fail("unknown field");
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
    for (k1121, x1122) in v.as_object().into_iter().flatten() {
        let at1123 = &At::Key(at, k1121);
        match k1121.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1122, at1123)?;
            }
            _ => {
                return at1123.fail("unknown field");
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
    for (k1124, x1125) in v.as_object().into_iter().flatten() {
        let at1126 = &At::Key(at, k1124);
        match k1124.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1125, at1126)?;
            }
            "tenancy" => {
                check_tenancy(x1125, at1126)?;
            }
            _ => {
                return at1126.fail("unknown field");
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
    for (k1127, x1128) in v.as_object().into_iter().flatten() {
        let at1129 = &At::Key(at, k1127);
        match k1127.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1128)), at1129, "not integer")?;
                refuse(below(x1128, 1), at1129, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1128)), at1129, "not integer")?;
                refuse(below(x1128, 1), at1129, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1128)), at1129, "not integer")?;
                refuse(below(x1128, 1), at1129, "below 1")?;
            }
            _ => {
                return at1129.fail("unknown field");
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
    for (k1130, x1131) in v.as_object().into_iter().flatten() {
        let at1132 = &At::Key(at, k1130);
        match k1130.as_str() {
            "operation_id" => {
                refuse(!(x1131.is_string()), at1132, "not string")?;
                refuse(!fits(&RE_4, x1131), at1132, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1131.is_string()), at1132, "not string")?;
                refuse(!fits(&RE_4, x1131), at1132, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
                refuse(below(x1131, 0), at1132, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
                refuse(below(x1131, 0), at1132, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
                refuse(below(x1131, 100), at1132, "below 100")?;
                refuse(above(x1131, 1860000), at1132, "above 1860000")?;
            }
            _ => {
                return at1132.fail("unknown field");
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
    for (k1133, x1134) in v.as_object().into_iter().flatten() {
        let at1135 = &At::Key(at, k1133);
        match k1133.as_str() {
            "family" => {
                refuse(!(x1134.is_string()), at1135, "not string")?;
                refuse(chars_below(x1134, 1), at1135, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1134, 512),
                    at1135,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1134)), at1135, "not integer")?;
                refuse(below(x1134, 0), at1135, "below 0")?;
            }
            "virt" => {
                check_virt(x1134, at1135)?;
            }
            _ => {
                return at1135.fail("unknown field");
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
    for (k1136, x1137) in v.as_object().into_iter().flatten() {
        let at1138 = &At::Key(at, k1136);
        match k1136.as_str() {
            "command" => {
                refuse(!(x1137.is_string()), at1138, "not string")?;
                refuse(
                    !(matches!(x1137.as_str(), Some("resume"))),
                    at1138,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1137, at1138)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1137, at1138)?;
            }
            "target" => {
                check_node_instance_key(x1137, at1138)?;
            }
            "operation_id" => {
                check_operation_id(x1137, at1138)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1137)), at1138, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1137, at1138)?;
            }
            _ => {
                return at1138.fail("unknown field");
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
    for (k1139, x1140) in v.as_object().into_iter().flatten() {
        let at1141 = &At::Key(at, k1139);
        match k1139.as_str() {
            "command" => {
                refuse(!(x1140.is_string()), at1141, "not string")?;
                refuse(
                    !(matches!(x1140.as_str(), Some("revert"))),
                    at1141,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1140, at1141)?;
            }
            "tenancy" => {
                check_tenancy(x1140, at1141)?;
            }
            "operation_id" => {
                check_operation_id(x1140, at1141)?;
            }
            _ => {
                return at1141.fail("unknown field");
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
    for (k1142, x1143) in v.as_object().into_iter().flatten() {
        let at1144 = &At::Key(at, k1142);
        match k1142.as_str() {
            "layers" => {
                refuse(!(is_integer(x1143)), at1144, "not integer")?;
                refuse(below(x1143, 0), at1144, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1143, at1144)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1143)), at1144, "not integer")?;
                refuse(below(x1143, 1), at1144, "below 1")?;
            }
            _ => {
                return at1144.fail("unknown field");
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
    for (k1145, x1146) in v.as_object().into_iter().flatten() {
        let at1147 = &At::Key(at, k1145);
        match k1145.as_str() {
            "document_digest" => {
                check_manifest_digest(x1146, at1147)?;
            }
            _ => {
                return at1147.fail("unknown field");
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
    for (i, x1148) in v.as_array().into_iter().flatten().enumerate() {
        let at1149 = &At::Index(at, i);
        check_rootfs_realization(x1148, at1149)?;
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
    for (k1150, x1151) in v.as_object().into_iter().flatten() {
        let at1152 = &At::Key(at, k1150);
        match k1150.as_str() {
            "anchors" => {
                refuse(!(x1151.is_array()), at1152, "not array")?;
                for (i, x1153) in x1151.as_array().into_iter().flatten().enumerate() {
                    let at1154 = &At::Index(at1152, i);
                    check_sandbox_anchor(x1153, at1154)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1151, at1152).is_ok())
                    + usize::from(x1151.is_null());
                refuse(
                    matched != 1,
                    at1152,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1152.fail("unknown field");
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
    for (k1155, x1156) in v.as_object().into_iter().flatten() {
        let at1157 = &At::Key(at, k1155);
        match k1155.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1156, at1157)?;
            }
            "samples" => {
                refuse(!(x1156.is_array()), at1157, "not array")?;
                for (i, x1158) in x1156.as_array().into_iter().flatten().enumerate() {
                    let at1159 = &At::Index(at1157, i);
                    check_sandbox_diagnostics_sample(x1158, at1159)?;
                }
            }
            "truncated" => {
                refuse(!(x1156.is_boolean()), at1157, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1156.is_array()), at1157, "not array")?;
                for (i, x1160) in x1156.as_array().into_iter().flatten().enumerate() {
                    let at1161 = &At::Index(at1157, i);
                    check_sandbox_sentry_report(x1160, at1161)?;
                }
            }
            _ => {
                return at1157.fail("unknown field");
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
    for (k1162, x1163) in v.as_object().into_iter().flatten() {
        let at1164 = &At::Key(at, k1162);
        match k1162.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1163)), at1164, "not integer")?;
                refuse(below(x1163, 1), at1164, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1163)), at1164, "not integer")?;
                refuse(below(x1163, 1), at1164, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1163)), at1164, "not integer")?;
                refuse(below(x1163, 1), at1164, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1163, at1164)?;
            }
            "template_ref" => {
                refuse(!(x1163.is_string()), at1164, "not string")?;
            }
            _ => {
                return at1164.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "enabled" => {
                refuse(!(x1166.is_boolean()), at1167, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 1), at1167, "below 1")?;
                refuse(above(x1166, 60), at1167, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 1), at1167, "below 1")?;
                refuse(above(x1166, 32), at1167, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
                refuse(above(x1166, 100), at1167, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1166.is_boolean()), at1167, "not boolean")?;
            }
            _ => {
                return at1167.fail("unknown field");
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
    for (k1168, x1169) in v.as_object().into_iter().flatten() {
        let at1170 = &At::Key(at, k1168);
        match k1168.as_str() {
            "execution_id" => {
                refuse(!(x1169.is_string()), at1170, "not string")?;
                refuse(!fits(&RE_4, x1169), at1170, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1169)), at1170, "not integer")?;
                refuse(below(x1169, 0), at1170, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1169, at1170)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1169, at1170)?;
            }
            _ => {
                return at1170.fail("unknown field");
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
    for (k1171, x1172) in v.as_object().into_iter().flatten() {
        let at1173 = &At::Key(at, k1171);
        match k1171.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1172.is_number()), at1173, "not number")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
                refuse(below(x1172, 0), at1173, "below 0")?;
            }
            _ => {
                return at1173.fail("unknown field");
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
    for (k1174, x1175) in v.as_object().into_iter().flatten() {
        let at1176 = &At::Key(at, k1174);
        match k1174.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1175)), at1176, "not integer")?;
                refuse(below(x1175, 0), at1176, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1175)), at1176, "not integer")?;
                refuse(below(x1175, 0), at1176, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1175)), at1176, "not integer")?;
                refuse(below(x1175, 0), at1176, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1175)), at1176, "not integer")?;
                refuse(below(x1175, 0), at1176, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1175)), at1176, "not integer")?;
                refuse(below(x1175, 0), at1176, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1175)), at1176, "not integer")?;
                refuse(below(x1175, 0), at1176, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1175.is_array()), at1176, "not array")?;
                refuse(items_above(x1175, 32), at1176, "more than 32 items")?;
                for (i, x1177) in x1175.as_array().into_iter().flatten().enumerate() {
                    let at1178 = &At::Index(at1176, i);
                    check_guest_oom_kill(x1177, at1178)?;
                }
            }
            "supervised" => {
                refuse(!(x1175.is_array()), at1176, "not array")?;
                refuse(items_above(x1175, 32), at1176, "more than 32 items")?;
                for (i, x1179) in x1175.as_array().into_iter().flatten().enumerate() {
                    let at1180 = &At::Index(at1176, i);
                    check_guest_supervised_command(x1179, at1180)?;
                }
            }
            "hooks" => {
                refuse(!(x1175.is_array()), at1176, "not array")?;
                refuse(items_above(x1175, 2), at1176, "more than 2 items")?;
                for (i, x1181) in x1175.as_array().into_iter().flatten().enumerate() {
                    let at1182 = &At::Index(at1176, i);
                    check_guest_hook_run(x1181, at1182)?;
                }
            }
            _ => {
                return at1176.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1183, x1184) in v.as_object().into_iter().flatten() {
        let at1185 = &At::Key(at, k1183);
        match k1183.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 0), at1185, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 0), at1185, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 0), at1185, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 0), at1185, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 0), at1185, "below 0")?;
            }
            _ => {
                return at1185.fail("unknown field");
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
    for (k1186, x1187) in v.as_object().into_iter().flatten() {
        let at1188 = &At::Key(at, k1186);
        match k1186.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1187, at1188).is_ok())
                    + usize::from(x1187.is_null());
                refuse(
                    matched != 1,
                    at1188,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1187, at1188).is_ok())
                    + usize::from(x1187.is_null());
                refuse(
                    matched != 1,
                    at1188,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1188.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1189, x1190) in v.as_object().into_iter().flatten() {
        let at1191 = &At::Key(at, k1189);
        match k1189.as_str() {
            "early_kill" => {
                refuse(!(x1190.is_boolean()), at1191, "not boolean")?;
            }
            _ => {
                return at1191.fail("unknown field");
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
    for (k1192, x1193) in v.as_object().into_iter().flatten() {
        let at1194 = &At::Key(at, k1192);
        match k1192.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1193)), at1194, "not integer")?;
                refuse(below(x1193, 0), at1194, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1193)), at1194, "not integer")?;
                refuse(below(x1193, 0), at1194, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1193)), at1194, "not integer")?;
                refuse(below(x1193, 0), at1194, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1193)), at1194, "not integer")?;
                refuse(below(x1193, 0), at1194, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1193)), at1194, "not integer")?;
                refuse(below(x1193, 0), at1194, "below 0")?;
            }
            _ => {
                return at1194.fail("unknown field");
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
    for (k1195, x1196) in v.as_object().into_iter().flatten() {
        let at1197 = &At::Key(at, k1195);
        match k1195.as_str() {
            "template_ref" => {
                refuse(!(x1196.is_string()), at1197, "not string")?;
                refuse(chars_below(x1196, 1), at1197, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1196, 256),
                    at1197,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1196, at1197)?;
            }
            "backend" => {
                check_node_backend(x1196, at1197)?;
            }
            "cpu_template" => {
                refuse(!(x1196.is_string()), at1197, "not string")?;
                refuse(chars_below(x1196, 1), at1197, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1196, at1197)?;
            }
            "class" => {
                check_sandbox_class(x1196, at1197)?;
            }
            "limits" => {
                check_sandbox_limits(x1196, at1197)?;
            }
            "labels" => {
                refuse(!(x1196.is_object()), at1197, "not object")?;
                for (k1198, x1199) in x1196.as_object().into_iter().flatten() {
                    let at1200 = &At::Key(at1197, k1198);
                    refuse(!(x1199.is_string()), at1200, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1196, at1197)?;
            }
            "effective_network" => {
                check_node_effective_network(x1196, at1197)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1196)), at1197, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1196)), at1197, "not integer")?;
                refuse(below(x1196, 0), at1197, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1196)), at1197, "not integer")?;
                refuse(below(x1196, 0), at1197, "below 0")?;
                refuse(above(x1196, 4294967294), at1197, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1196, at1197)?;
            }
            "env" => {
                refuse(!(x1196.is_object()), at1197, "not object")?;
                refuse(fields_above(x1196, 256), at1197, "more than 256 fields")?;
                for (k1201, x1202) in x1196.as_object().into_iter().flatten() {
                    let at1203 = &At::Key(at1197, k1201);
                    refuse(!(x1202.is_string()), at1203, "not string")?;
                    refuse(
                        chars_above(x1202, 32768),
                        at1203,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1196)), at1197, "not integer")?;
                refuse(below(x1196, 1), at1197, "below 1")?;
                refuse(above(x1196, 32), at1197, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1196, at1197)?;
            }
            "mounts" => {
                refuse(!(x1196.is_array()), at1197, "not array")?;
                refuse(items_above(x1196, 64), at1197, "more than 64 items")?;
                for (i, x1204) in x1196.as_array().into_iter().flatten().enumerate() {
                    let at1205 = &At::Index(at1197, i);
                    check_node_mount_declaration(x1204, at1205)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1196, at1197)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1196.is_array()), at1197, "not array")?;
                refuse(items_above(x1196, 8), at1197, "more than 8 items")?;
                for (i, x1206) in x1196.as_array().into_iter().flatten().enumerate() {
                    let at1207 = &At::Index(at1197, i);
                    check_node_toolkit_mount(x1206, at1207)?;
                }
            }
            "export_path" => {
                refuse(!(x1196.is_string()), at1197, "not string")?;
                refuse(chars_below(x1196, 2), at1197, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1196, 4096),
                    at1197,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1196.is_array()), at1197, "not array")?;
                refuse(items_above(x1196, 16), at1197, "more than 16 items")?;
                for (i, x1208) in x1196.as_array().into_iter().flatten().enumerate() {
                    let at1209 = &At::Index(at1197, i);
                    check_node_export(x1208, at1209)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1196, at1197)?;
            }
            _ => {
                return at1197.fail("unknown field");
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
    for (k1210, x1211) in v.as_object().into_iter().flatten() {
        let at1212 = &At::Key(at, k1210);
        match k1210.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1211, at1212)?;
            }
            "container" => {
                refuse(!(x1211.is_string()), at1212, "not string")?;
                refuse(
                    chars_above(x1211, 1024),
                    at1212,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1211.is_string()), at1212, "not string")?;
                refuse(
                    chars_above(x1211, 1048576),
                    at1212,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1211.is_string()), at1212, "not string")?;
                refuse(
                    chars_above(x1211, 65536),
                    at1212,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1211, at1212)?;
            }
            "error" => {
                refuse(!(x1211.is_string()), at1212, "not string")?;
                refuse(
                    chars_above(x1211, 1024),
                    at1212,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1212.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1213, x1214) in v.as_object().into_iter().flatten() {
        let at1215 = &At::Key(at, k1213);
        match k1213.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1214, at1215)?;
            }
            "sentries" => {
                refuse(!(x1214.is_array()), at1215, "not array")?;
                refuse(items_above(x1214, 64), at1215, "more than 64 items")?;
                for (i, x1216) in x1214.as_array().into_iter().flatten().enumerate() {
                    let at1217 = &At::Index(at1215, i);
                    check_sandbox_sentry_dump(x1216, at1217)?;
                }
            }
            _ => {
                return at1215.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1218, x1219) in v.as_object().into_iter().flatten() {
        let at1220 = &At::Key(at, k1218);
        match k1218.as_str() {
            "containers" => {
                refuse(!(x1219.is_array()), at1220, "not array")?;
                refuse(items_above(x1219, 64), at1220, "more than 64 items")?;
                for (i, x1221) in x1219.as_array().into_iter().flatten().enumerate() {
                    let at1222 = &At::Index(at1220, i);
                    refuse(!(x1221.is_string()), at1222, "not string")?;
                    refuse(
                        chars_above(x1221, 1024),
                        at1222,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1220.fail("unknown field");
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
    for (k1223, x1224) in v.as_object().into_iter().flatten() {
        let at1225 = &At::Key(at, k1223);
        match k1223.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1224)), at1225, "not integer")?;
                refuse(below(x1224, 0), at1225, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1224.is_boolean()), at1225, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1224)), at1225, "not integer")?;
                refuse(below(x1224, 0), at1225, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1224.is_array()), at1225, "not array")?;
                refuse(items_above(x1224, 1024), at1225, "more than 1024 items")?;
                for (i, x1226) in x1224.as_array().into_iter().flatten().enumerate() {
                    let at1227 = &At::Index(at1225, i);
                    check_sandbox_sentry_stuck(x1226, at1227)?;
                }
            }
            _ => {
                return at1225.fail("unknown field");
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
    for (k1228, x1229) in v.as_object().into_iter().flatten() {
        let at1230 = &At::Key(at, k1228);
        match k1228.as_str() {
            "name" => {
                refuse(!(x1229.is_string()), at1230, "not string")?;
                refuse(
                    chars_above(x1229, 128),
                    at1230,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1229.is_string()), at1230, "not string")?;
                refuse(
                    !(matches!(x1229.as_str(), Some("counter" | "gauge"))),
                    at1230,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1229.is_object()), at1230, "not object")?;
                for (k1231, x1232) in x1229.as_object().into_iter().flatten() {
                    let at1233 = &At::Key(at1230, k1231);
                    refuse(!(x1232.is_string()), at1233, "not string")?;
                    refuse(
                        chars_above(x1232, 256),
                        at1233,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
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
    for (k1234, x1235) in v.as_object().into_iter().flatten() {
        let at1236 = &At::Key(at, k1234);
        match k1234.as_str() {
            "execution_id" => {
                refuse(!(x1235.is_string()), at1236, "not string")?;
                refuse(!fits(&RE_4, x1235), at1236, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1235)), at1236, "not integer")?;
                refuse(below(x1235, 0), at1236, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1235, at1236)?;
            }
            "container" => {
                refuse(!(x1235.is_string()), at1236, "not string")?;
                refuse(
                    chars_above(x1235, 1024),
                    at1236,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1235.is_string()), at1236, "not string")?;
                refuse(
                    chars_above(x1235, 65536),
                    at1236,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1235)), at1236, "not integer")?;
                refuse(below(x1235, 0), at1236, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1235.is_array()), at1236, "not array")?;
                refuse(items_above(x1235, 4096), at1236, "more than 4096 items")?;
                for (i, x1237) in x1235.as_array().into_iter().flatten().enumerate() {
                    let at1238 = &At::Index(at1236, i);
                    check_sandbox_sentry_metric(x1237, at1238)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1235, at1236)?;
            }
            "error" => {
                refuse(!(x1235.is_string()), at1236, "not string")?;
                refuse(
                    chars_above(x1235, 1024),
                    at1236,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1236.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1239, x1240) in v.as_object().into_iter().flatten() {
        let at1241 = &At::Key(at, k1239);
        match k1239.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
                refuse(below(x1240, 0), at1241, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
            }
            "comm" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(chars_above(x1240, 64), at1241, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
                refuse(below(x1240, 0), at1241, "below 0")?;
            }
            "request" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(chars_above(x1240, 64), at1241, "longer than 64 characters")?;
            }
            _ => {
                return at1241.fail("unknown field");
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
    for (k1242, x1243) in v.as_object().into_iter().flatten() {
        let at1244 = &At::Key(at, k1242);
        match k1242.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1243, at1244)?;
            }
            "execution_id" => {
                check_execution_id(x1243, at1244)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
                refuse(below(x1243, 0), at1244, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1243, at1244)?;
            }
            "network" => {
                check_sandbox_network_usage(x1243, at1244)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1243, at1244)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1243, at1244)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
                refuse(below(x1243, 0), at1244, "below 0")?;
            }
            _ => {
                return at1244.fail("unknown field");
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
    for (k1245, x1246) in v.as_object().into_iter().flatten() {
        let at1247 = &At::Key(at, k1245);
        match k1245.as_str() {
            "artifact_id" => {
                check_artifact_id(x1246, at1247)?;
            }
            "tenant_id" => {
                check_tenant_id(x1246, at1247)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(chars_below(x1246, 1), at1247, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1246, at1247)?;
            }
            "agent_wire" => {
                check_agent_wire(x1246, at1247)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1246, at1247).is_ok())
                    + usize::from(x1246.is_null());
                refuse(
                    matched != 1,
                    at1247,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1246, at1247)?;
            }
            "origin" => {
                check_node_instance_key(x1246, at1247)?;
            }
            "operation_id" => {
                check_operation_id(x1246, at1247)?;
            }
            _ => {
                return at1247.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1248, x1249) in v.as_object().into_iter().flatten() {
        let at1250 = &At::Key(at, k1248);
        match k1248.as_str() {
            "key_id" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(
                    !fits(&RE_21, x1249),
                    at1250,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(chars_below(x1249, 38), at1250, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1249, 131072),
                    at1250,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_22, x1249),
                    at1250,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1250.fail("unknown field");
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
    for (k1251, x1252) in v.as_object().into_iter().flatten() {
        let at1253 = &At::Key(at, k1251);
        match k1251.as_str() {
            "caller" => {
                check_node_instance_key(x1252, at1253)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1252, at1253)?;
            }
            _ => {
                return at1253.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1254, x1255) in v.as_object().into_iter().flatten() {
        let at1256 = &At::Key(at, k1254);
        match k1254.as_str() {
            "caller" => {
                check_node_instance_key(x1255, at1256)?;
            }
            "commit" => {
                check_archive_commit_request(x1255, at1256)?;
            }
            _ => {
                return at1256.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    for (k1257, x1258) in v.as_object().into_iter().flatten() {
        let at1259 = &At::Key(at, k1257);
        match k1257.as_str() {
            "templates" => {
                refuse(!(x1258.is_array()), at1259, "not array")?;
                refuse(items_above(x1258, 1024), at1259, "more than 1024 items")?;
                for (i, x1260) in x1258.as_array().into_iter().flatten().enumerate() {
                    let at1261 = &At::Index(at1259, i);
                    check_registered_template_ref(x1260, at1261)?;
                }
            }
            _ => {
                return at1259.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1262, x1263) in v.as_object().into_iter().flatten() {
        let at1264 = &At::Key(at, k1262);
        match k1262.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1263, at1264)?;
            }
            "recovery" => {
                check_handoff_recovery(x1263, at1264)?;
            }
            _ => {
                return at1264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1265, x1266) in v.as_object().into_iter().flatten() {
        let at1267 = &At::Key(at, k1265);
        match k1265.as_str() {
            "caller" => {
                check_node_instance_key(x1266, at1267)?;
            }
            "request" => {
                check_handoff_commit_request(x1266, at1267)?;
            }
            _ => {
                return at1267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1268, x1269) in v.as_object().into_iter().flatten() {
        let at1270 = &At::Key(at, k1268);
        match k1268.as_str() {
            "caller" => {
                check_node_instance_key(x1269, at1270)?;
            }
            "commit" => {
                check_replica_commit_request(x1269, at1270)?;
            }
            _ => {
                return at1270.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1271, x1272) in v.as_object().into_iter().flatten() {
        let at1273 = &At::Key(at, k1271);
        match k1271.as_str() {
            "caller" => {
                check_node_instance_key(x1272, at1273)?;
            }
            "release" => {
                check_replica_release_request(x1272, at1273)?;
            }
            _ => {
                return at1273.fail("unknown field");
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
    for (k1274, x1275) in v.as_object().into_iter().flatten() {
        let at1276 = &At::Key(at, k1274);
        match k1274.as_str() {
            "reader" => {
                check_tenant_id(x1275, at1276)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1275, at1276).is_ok())
                    + usize::from(x1275.is_null());
                refuse(
                    matched != 1,
                    at1276,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1275.is_boolean()), at1276, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1275.is_boolean()), at1276, "not boolean")?;
            }
            _ => {
                return at1276.fail("unknown field");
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
    for (k1277, x1278) in v.as_object().into_iter().flatten() {
        let at1279 = &At::Key(at, k1277);
        match k1277.as_str() {
            "templates" => {
                refuse(!(x1278.is_array()), at1279, "not array")?;
                for (i, x1280) in x1278.as_array().into_iter().flatten().enumerate() {
                    let at1281 = &At::Index(at1279, i);
                    check_store_template_record(x1280, at1281)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1278, at1279).is_ok())
                    + usize::from(x1278.is_null());
                refuse(
                    matched != 1,
                    at1279,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1279.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1282, x1283) in v.as_object().into_iter().flatten() {
        let at1284 = &At::Key(at, k1282);
        match k1282.as_str() {
            "objects" => {
                refuse(!(x1283.is_array()), at1284, "not array")?;
                refuse(items_below(x1283, 1), at1284, "fewer than 1 items")?;
                refuse(items_above(x1283, 64), at1284, "more than 64 items")?;
                for (i, x1285) in x1283.as_array().into_iter().flatten().enumerate() {
                    let at1286 = &At::Index(at1284, i);
                    check_origin_object_name(x1285, at1286)?;
                }
            }
            _ => {
                return at1284.fail("unknown field");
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
    for (k1287, x1288) in v.as_object().into_iter().flatten() {
        let at1289 = &At::Key(at, k1287);
        match k1287.as_str() {
            "runtime" => {
                check_template_runtime(x1288, at1289)?;
            }
            "artifact_id" => {
                check_artifact_id(x1288, at1289)?;
            }
            "owner" => {
                check_tenant_id(x1288, at1289)?;
            }
            "name" => {
                refuse(!(x1288.is_string()), at1289, "not string")?;
                refuse(
                    !fits(&RE_23, x1288),
                    at1289,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1288)), at1289, "not integer")?;
                refuse(below(x1288, 1), at1289, "below 1")?;
                refuse(above(x1288, 4294967295), at1289, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1288, at1289)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1288, at1289)?;
            }
            "origin" => {
                refuse(!(x1288.is_string()), at1289, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1288.is_string()), at1289, "not string")?;
                refuse(chars_below(x1288, 1), at1289, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1288.is_array()), at1289, "not array")?;
                refuse(items_above(x1288, 4096), at1289, "more than 4096 items")?;
                for (i, x1290) in x1288.as_array().into_iter().flatten().enumerate() {
                    let at1291 = &At::Index(at1289, i);
                    check_object_copy_ref(x1290, at1291)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1288.is_array()), at1289, "not array")?;
                refuse(items_above(x1288, 5), at1289, "more than 5 items")?;
                for (i, x1292) in x1288.as_array().into_iter().flatten().enumerate() {
                    let at1293 = &At::Index(at1289, i);
                    refuse(!(x1292.is_object()), at1293, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1288)), at1289, "not integer")?;
                refuse(below(x1288, 0), at1289, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1288, at1289).is_ok())
                    + usize::from(x1288.is_null());
                refuse(
                    matched != 1,
                    at1289,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1288.is_boolean()), at1289, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1288.is_boolean()), at1289, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1288)), at1289, "not integer")?;
            }
            "created" => {
                refuse(!(x1288.is_boolean()), at1289, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1288, at1289).is_ok())
                    + usize::from(x1288.is_null());
                refuse(
                    matched != 1,
                    at1289,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1288.is_array()), at1289, "not array")?;
                refuse(items_above(x1288, 8), at1289, "more than 8 items")?;
                for (i, x1294) in x1288.as_array().into_iter().flatten().enumerate() {
                    let at1295 = &At::Index(at1289, i);
                    check_template_startup(x1294, at1295)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1288.is_array()), at1289, "not array")?;
                refuse(items_above(x1288, 8), at1289, "more than 8 items")?;
                for (i, x1296) in x1288.as_array().into_iter().flatten().enumerate() {
                    let at1297 = &At::Index(at1289, i);
                    check_internal_artifact_record(x1296, at1297)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1288.is_array()), at1289, "not array")?;
                refuse(items_above(x1288, 16), at1289, "more than 16 items")?;
                for (i, x1298) in x1288.as_array().into_iter().flatten().enumerate() {
                    let at1299 = &At::Index(at1289, i);
                    check_template_mount_slot(x1298, at1299)?;
                }
            }
            "tools" => {
                check_template_tools(x1288, at1289)?;
            }
            _ => {
                return at1289.fail("unknown field");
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
    for (k1300, x1301) in v.as_object().into_iter().flatten() {
        let at1302 = &At::Key(at, k1300);
        match k1300.as_str() {
            "runtime" => {
                check_template_runtime(x1301, at1302)?;
            }
            "artifact_id" => {
                check_artifact_id(x1301, at1302)?;
            }
            "owner" => {
                check_tenant_id(x1301, at1302)?;
            }
            "name" => {
                refuse(!(x1301.is_string()), at1302, "not string")?;
                refuse(
                    !fits(&RE_23, x1301),
                    at1302,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1301.is_string()), at1302, "not string")?;
            }
            "backend" => {
                check_node_backend(x1301, at1302)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1301, at1302)?;
            }
            "origin" => {
                refuse(!(x1301.is_string()), at1302, "not string")?;
                refuse(chars_below(x1301, 1), at1302, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1301, 128),
                    at1302,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1301.is_string()), at1302, "not string")?;
                refuse(chars_below(x1301, 1), at1302, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 4096), at1302, "more than 4096 items")?;
                refuse(!unique(x1301), at1302, "items repeat")?;
                for (i, x1303) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1304 = &At::Index(at1302, i);
                    check_manifest_digest(x1303, at1304)?;
                }
            }
            "copies" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 4096), at1302, "more than 4096 items")?;
                for (i, x1305) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1306 = &At::Index(at1302, i);
                    check_object_copy_ref(x1305, at1306)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 5), at1302, "more than 5 items")?;
                for (i, x1307) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1308 = &At::Index(at1302, i);
                    refuse(!(x1307.is_object()), at1308, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 0), at1302, "below 0")?;
            }
            "grants" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 1024), at1302, "more than 1024 items")?;
                refuse(!unique(x1301), at1302, "items repeat")?;
                for (i, x1309) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1310 = &At::Index(at1302, i);
                    check_tenant_id(x1309, at1310)?;
                }
            }
            "start" => {
                check_template_start(x1301, at1302)?;
            }
            "startup" => {
                check_template_startup(x1301, at1302)?;
            }
            "mount_slots" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 16), at1302, "more than 16 items")?;
                for (i, x1311) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1312 = &At::Index(at1302, i);
                    check_template_mount_slot(x1311, at1312)?;
                }
            }
            "verified" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 64), at1302, "more than 64 items")?;
                refuse(!unique(x1301), at1302, "items repeat")?;
                for (i, x1313) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1314 = &At::Index(at1302, i);
                    check_origin_object_name(x1313, at1314)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1301, at1302)?;
            }
            "tools_release" => {
                check_tools_release_name(x1301, at1302)?;
            }
            _ => {
                return at1302.fail("unknown field");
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
    for (k1315, x1316) in v.as_object().into_iter().flatten() {
        let at1317 = &At::Key(at, k1315);
        match k1315.as_str() {
            "owner" => {
                check_tenant_id(x1316, at1317)?;
            }
            "template" => {
                check_artifact_id(x1316, at1317)?;
            }
            "startup" => {
                check_template_startup(x1316, at1317)?;
            }
            _ => {
                return at1317.fail("unknown field");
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
    for (k1318, x1319) in v.as_object().into_iter().flatten() {
        let at1320 = &At::Key(at, k1318);
        match k1318.as_str() {
            "id" => {
                check_artifact_id(x1319, at1320)?;
            }
            "tenant_id" => {
                check_tenant_id(x1319, at1320)?;
            }
            "state" => {
                check_store_toolkit_state(x1319, at1320)?;
            }
            "description" => {
                refuse(!(x1319.is_string()), at1320, "not string")?;
                refuse(
                    chars_above(x1319, 1024),
                    at1320,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1319, at1320)?;
            }
            "pushed" => {
                refuse(!(x1319.is_boolean()), at1320, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1319, at1320)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 1), at1320, "below 1")?;
            }
            "error" => {
                refuse(!(x1319.is_string()), at1320, "not string")?;
                refuse(
                    chars_above(x1319, 4096),
                    at1320,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1319, at1320)?;
            }
            "copy" => {
                refuse(!(x1319.is_string()), at1320, "not string")?;
                refuse(!fits(&RE_4, x1319), at1320, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
            }
            _ => {
                return at1320.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1321, x1322) in v.as_object().into_iter().flatten() {
        let at1323 = &At::Key(at, k1321);
        match k1321.as_str() {
            "description" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(
                    chars_above(x1322, 1024),
                    at1323,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1322, at1323)?;
            }
            "pushed" => {
                refuse(!(x1322.is_boolean()), at1323, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1322, at1323)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1322)), at1323, "not integer")?;
                refuse(below(x1322, 1), at1323, "below 1")?;
            }
            "origin" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_below(x1322, 1), at1323, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1322, 256),
                    at1323,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(
                    chars_above(x1322, 4096),
                    at1323,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1323.fail("unknown field");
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
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "epoch" => {
                check_feed_epoch(x1325, at1326)?;
            }
            "revision" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
                refuse(below(x1325, 0), at1326, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1325.is_array()), at1326, "not array")?;
                for (i, x1327) in x1325.as_array().into_iter().flatten().enumerate() {
                    let at1328 = &At::Index(at1326, i);
                    check_store_toolkit(x1327, at1328)?;
                }
            }
            "hosts" => {
                refuse(!(x1325.is_array()), at1326, "not array")?;
                refuse(items_above(x1325, 256), at1326, "more than 256 items")?;
                for (i, x1329) in x1325.as_array().into_iter().flatten().enumerate() {
                    let at1330 = &At::Index(at1326, i);
                    check_toolkit_host(x1329, at1330)?;
                }
            }
            _ => {
                return at1326.fail("unknown field");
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
    for (k1331, x1332) in v.as_object().into_iter().flatten() {
        let at1333 = &At::Key(at, k1331);
        match k1331.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1332, at1333).is_ok())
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

fn check_store_warm_profile(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    refuse(missing(v, "count"), at, "missing field count")?;
    refuse(missing(v, "last_failure"), at, "missing field last_failure")?;
    refuse(missing(v, "created_at"), at, "missing field created_at")?;
    refuse(missing(v, "updated_at"), at, "missing field updated_at")?;
    for (k1334, x1335) in v.as_object().into_iter().flatten() {
        let at1336 = &At::Key(at, k1334);
        match k1334.as_str() {
            "tenant_id" => {
                check_tenant_id(x1335, at1336)?;
            }
            "id" => {
                check_warm_profile_id(x1335, at1336)?;
            }
            "source" => {
                check_warm_source(x1335, at1336)?;
            }
            "count" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
                refuse(below(x1335, 1), at1336, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
                refuse(below(x1335, 0), at1336, "below 0")?;
            }
            "network" => {
                check_network_input(x1335, at1336)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1335, at1336).is_ok())
                    + usize::from(x1335.is_null());
                refuse(
                    matched != 1,
                    at1336,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
            }
            _ => {
                return at1336.fail("unknown field");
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
    for (k1337, x1338) in v.as_object().into_iter().flatten() {
        let at1339 = &At::Key(at, k1337);
        match k1337.as_str() {
            "source" => {
                check_warm_source(x1338, at1339)?;
            }
            "count" => {
                refuse(!(is_integer(x1338)), at1339, "not integer")?;
                refuse(below(x1338, 1), at1339, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1338)), at1339, "not integer")?;
                refuse(below(x1338, 0), at1339, "below 0")?;
            }
            "network" => {
                check_network_input(x1338, at1339)?;
            }
            "budget" => {
                refuse(!(is_integer(x1338)), at1339, "not integer")?;
                refuse(below(x1338, 0), at1339, "below 0")?;
            }
            _ => {
                return at1339.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1340, x1341) in v.as_object().into_iter().flatten() {
        let at1342 = &At::Key(at, k1340);
        match k1340.as_str() {
            "kind" => {
                refuse(!(x1341.is_string()), at1342, "not string")?;
                refuse(
                    !(matches!(x1341.as_str(), Some("tcp"))),
                    at1342,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1341)), at1342, "not integer")?;
                refuse(below(x1341, 1), at1342, "below 1")?;
                refuse(above(x1341, 65535), at1342, "above 65535")?;
            }
            _ => {
                return at1342.fail("unknown field");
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
    for (k1343, x1344) in v.as_object().into_iter().flatten() {
        let at1345 = &At::Key(at, k1343);
        match k1343.as_str() {
            "epoch" => {
                check_feed_epoch(x1344, at1345)?;
            }
            "reset" => {
                refuse(!(x1344.is_boolean()), at1345, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1344)), at1345, "not integer")?;
                refuse(below(x1344, 0), at1345, "below 0")?;
            }
            "entries" => {
                refuse(!(x1344.is_array()), at1345, "not array")?;
                for (i, x1346) in x1344.as_array().into_iter().flatten().enumerate() {
                    let at1347 = &At::Index(at1345, i);
                    check_template_catalog_entry(x1346, at1347)?;
                }
            }
            "complete" => {
                refuse(!(x1344.is_boolean()), at1345, "not boolean")?;
            }
            _ => {
                return at1345.fail("unknown field");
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
    for (k1348, x1349) in v.as_object().into_iter().flatten() {
        let at1350 = &At::Key(at, k1348);
        match k1348.as_str() {
            "owner" => {
                check_tenant_id(x1349, at1350)?;
            }
            "name" => {
                refuse(!(x1349.is_string()), at1350, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1349, at1350)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1349, at1350).is_ok())
                    + usize::from(x1349.is_null());
                refuse(
                    matched != 1,
                    at1350,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1350.fail("unknown field");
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
    for (k1351, x1352) in v.as_object().into_iter().flatten() {
        let at1353 = &At::Key(at, k1351);
        match k1351.as_str() {
            "epoch" => {
                check_feed_epoch(x1352, at1353)?;
            }
            "generation" => {
                refuse(!(is_integer(x1352)), at1353, "not integer")?;
                refuse(below(x1352, 0), at1353, "below 0")?;
            }
            "entries" => {
                refuse(!(x1352.is_array()), at1353, "not array")?;
                for (i, x1354) in x1352.as_array().into_iter().flatten().enumerate() {
                    let at1355 = &At::Index(at1353, i);
                    check_template_catalog_entry(x1354, at1355)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1352, at1353).is_ok())
                    + usize::from(x1352.is_null());
                refuse(
                    matched != 1,
                    at1353,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1353.fail("unknown field");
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
    for (k1356, x1357) in v.as_object().into_iter().flatten() {
        let at1358 = &At::Key(at, k1356);
        match k1356.as_str() {
            "record" => {
                check_store_template_record(x1357, at1358)?;
            }
            "published" => {
                refuse(!(x1357.is_boolean()), at1358, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1357.is_array()), at1358, "not array")?;
                refuse(items_above(x1357, 1024), at1358, "more than 1024 items")?;
                for (i, x1359) in x1357.as_array().into_iter().flatten().enumerate() {
                    let at1360 = &At::Index(at1358, i);
                    check_tenant_id(x1359, at1360)?;
                }
            }
            "ready" => {
                refuse(!(x1357.is_boolean()), at1358, "not boolean")?;
            }
            _ => {
                return at1358.fail("unknown field");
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
    for (k1361, x1362) in v.as_object().into_iter().flatten() {
        let at1363 = &At::Key(at, k1361);
        match k1361.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1362)), at1363, "not integer")?;
                refuse(below(x1362, 1), at1363, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1362)), at1363, "not integer")?;
                refuse(below(x1362, 1), at1363, "below 1")?;
            }
            _ => {
                return at1363.fail("unknown field");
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
    for (k1364, x1365) in v.as_object().into_iter().flatten() {
        let at1366 = &At::Key(at, k1364);
        match k1364.as_str() {
            "sha256" => {
                refuse(!(x1365.is_string()), at1366, "not string")?;
                refuse(!fits(&RE_1, x1365), at1366, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1365)), at1366, "not integer")?;
                refuse(below(x1365, 1), at1366, "below 1")?;
            }
            _ => {
                return at1366.fail("unknown field");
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
    for (k1367, x1368) in v.as_object().into_iter().flatten() {
        let at1369 = &At::Key(at, k1367);
        match k1367.as_str() {
            "kind" => {
                refuse(!(x1368.is_string()), at1369, "not string")?;
                refuse(
                    !(matches!(x1368.as_str(), Some("uefi"))),
                    at1369,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1368, at1369)?;
            }
            "firmware_state" => {
                refuse(!(x1368.is_string()), at1369, "not string")?;
                refuse(
                    !(matches!(x1368.as_str(), Some("volatile"))),
                    at1369,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1368, at1369)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1368, at1369)?;
            }
            _ => {
                return at1369.fail("unknown field");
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
    for (k1370, x1371) in v.as_object().into_iter().flatten() {
        let at1372 = &At::Key(at, k1370);
        match k1370.as_str() {
            "action" => {
                check_template_hook_action(x1371, at1372)?;
            }
            "mode" => {
                check_template_hook_mode(x1371, at1372)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1371, at1372)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1371)), at1372, "not integer")?;
                refuse(below(x1371, 100), at1372, "below 100")?;
                refuse(above(x1371, 600000), at1372, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1371, at1372)?;
            }
            _ => {
                return at1372.fail("unknown field");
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
    for (k1373, x1374) in v.as_object().into_iter().flatten() {
        let at1375 = &At::Key(at, k1373);
        match k1373.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1374, at1375)?;
            }
            "after_restore" => {
                check_template_hook(x1374, at1375)?;
            }
            _ => {
                return at1375.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1376, x1377) in v.as_object().into_iter().flatten() {
        let at1378 = &At::Key(at, k1376);
        match k1376.as_str() {
            "kind" => {
                refuse(!(x1377.is_string()), at1378, "not string")?;
                refuse(
                    !(matches!(x1377.as_str(), Some("linux_kernel"))),
                    at1378,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1378.fail("unknown field");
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
    for (k1379, x1380) in v.as_object().into_iter().flatten() {
        let at1381 = &At::Key(at, k1379);
        match k1379.as_str() {
            "probe" => {
                check_template_liveness_probe(x1380, at1381)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1380)), at1381, "not integer")?;
                refuse(below(x1380, 1000), at1381, "below 1000")?;
                refuse(above(x1380, 600000), at1381, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1380)), at1381, "not integer")?;
                refuse(below(x1380, 100), at1381, "below 100")?;
                refuse(above(x1380, 60000), at1381, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1380)), at1381, "not integer")?;
                refuse(below(x1380, 1), at1381, "below 1")?;
                refuse(above(x1380, 100), at1381, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1380)), at1381, "not integer")?;
                refuse(below(x1380, 0), at1381, "below 0")?;
                refuse(above(x1380, 3600000), at1381, "above 3600000")?;
            }
            _ => {
                return at1381.fail("unknown field");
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
    for (k1382, x1383) in v.as_object().into_iter().flatten() {
        let at1384 = &At::Key(at, k1382);
        match k1382.as_str() {
            "name" => {
                refuse(!(x1383.is_string()), at1384, "not string")?;
                refuse(chars_above(x1383, 32), at1384, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x1383),
                    at1384,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1383.is_string()), at1384, "not string")?;
                refuse(chars_below(x1383, 2), at1384, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1383, 4096),
                    at1384,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1383.is_string()), at1384, "not string")?;
                refuse(chars_above(x1383, 64), at1384, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x1383),
                    at1384,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1383.is_string()), at1384, "not string")?;
                refuse(chars_below(x1383, 1), at1384, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1383, 256),
                    at1384,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1383, at1384)?;
            }
            "required" => {
                refuse(!(x1383.is_boolean()), at1384, "not boolean")?;
            }
            _ => {
                return at1384.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1385, x1386) in v.as_object().into_iter().flatten() {
        let at1387 = &At::Key(at, k1385);
        match k1385.as_str() {
            "os" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !(matches!(
                        x1386.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1387,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !(matches!(x1386.as_str(), Some("x86_64" | "aarch64"))),
                    at1387,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1387.fail("unknown field");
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
    for (k1388, x1389) in v.as_object().into_iter().flatten() {
        let at1390 = &At::Key(at, k1388);
        match k1388.as_str() {
            "request" => {
                check_node_template_publish_request(x1389, at1390)?;
            }
            "backend" => {
                check_node_backend(x1389, at1390)?;
            }
            "name" => {
                refuse(!(x1389.is_string()), at1390, "not string")?;
                refuse(
                    !fits(&RE_23, x1389),
                    at1390,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1389, at1390)?;
            }
            "grants" => {
                refuse(!(x1389.is_array()), at1390, "not array")?;
                refuse(items_above(x1389, 1024), at1390, "more than 1024 items")?;
                refuse(!unique(x1389), at1390, "items repeat")?;
                for (i, x1391) in x1389.as_array().into_iter().flatten().enumerate() {
                    let at1392 = &At::Index(at1390, i);
                    check_tenant_id(x1391, at1392)?;
                }
            }
            "start" => {
                check_template_start(x1389, at1390)?;
            }
            "startup" => {
                check_published_startup_plan(x1389, at1390)?;
            }
            _ => {
                return at1390.fail("unknown field");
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
    for (k1393, x1394) in v.as_object().into_iter().flatten() {
        let at1395 = &At::Key(at, k1393);
        match k1393.as_str() {
            "probe" => {
                check_readiness_probe(x1394, at1395)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1394)), at1395, "not integer")?;
                refuse(below(x1394, 100), at1395, "below 100")?;
                refuse(above(x1394, 60000), at1395, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1394)), at1395, "not integer")?;
                refuse(below(x1394, 1), at1395, "below 1")?;
                refuse(above(x1394, 1800), at1395, "above 1800")?;
            }
            _ => {
                return at1395.fail("unknown field");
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
    for (k1396, x1397) in v.as_object().into_iter().flatten() {
        let at1398 = &At::Key(at, k1396);
        match k1396.as_str() {
            "platform" => {
                check_template_platform(x1397, at1398)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1397, at1398).is_ok())
                    + usize::from(check_template_firmware_boot(x1397, at1398).is_ok());
                refuse(
                    matched != 1,
                    at1398,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1398.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1399, x1400) in v.as_object().into_iter().flatten() {
        let at1401 = &At::Key(at, k1399);
        match k1399.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1400.is_boolean()), at1401, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1400.is_boolean()), at1401, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1400.is_boolean()), at1401, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1400.is_boolean()), at1401, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1400.is_boolean()), at1401, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1400.is_boolean()), at1401, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1400.is_boolean()), at1401, "not boolean")?;
            }
            _ => {
                return at1401.fail("unknown field");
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
    for (k1402, x1403) in v.as_object().into_iter().flatten() {
        let at1404 = &At::Key(at, k1402);
        match k1402.as_str() {
            "stop" => {
                check_application_stop(x1403, at1404)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1403)), at1404, "not integer")?;
                refuse(below(x1403, 0), at1404, "below 0")?;
                refuse(above(x1403, 4294967294), at1404, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1403.is_array()), at1404, "not array")?;
                refuse(items_below(x1403, 1), at1404, "fewer than 1 items")?;
                refuse(items_above(x1403, 256), at1404, "more than 256 items")?;
                for (i, x1405) in x1403.as_array().into_iter().flatten().enumerate() {
                    let at1406 = &At::Index(at1404, i);
                    refuse(!(x1405.is_string()), at1406, "not string")?;
                    refuse(chars_below(x1405, 1), at1406, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1405, 4096),
                        at1406,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1403.is_object()), at1404, "not object")?;
                refuse(fields_above(x1403, 128), at1404, "more than 128 fields")?;
                for (k1407, x1408) in x1403.as_object().into_iter().flatten() {
                    let at1409 = &At::Key(at1404, k1407);
                    refuse(!(x1408.is_string()), at1409, "not string")?;
                    refuse(
                        chars_above(x1408, 32768),
                        at1409,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1403, at1404).is_ok())
                    + usize::from(x1403.is_null());
                refuse(
                    matched != 1,
                    at1404,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1403, at1404).is_ok())
                    + usize::from(x1403.is_null());
                refuse(
                    matched != 1,
                    at1404,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1403, at1404)?;
            }
            "liveness" => {
                check_template_liveness(x1403, at1404)?;
            }
            "restart" => {
                check_template_restart(x1403, at1404)?;
            }
            "envd" => {
                refuse(!(x1403.is_boolean()), at1404, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1403.is_boolean()), at1404, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1403, at1404)?;
            }
            "disk_atime" => {
                check_disk_atime(x1403, at1404)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1403)), at1404, "not integer")?;
                refuse(below(x1403, 1), at1404, "below 1")?;
                refuse(above(x1403, 1048576), at1404, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1403, at1404)?;
            }
            _ => {
                return at1404.fail("unknown field");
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
    for (k1410, x1411) in v.as_object().into_iter().flatten() {
        let at1412 = &At::Key(at, k1410);
        match k1410.as_str() {
            "artifact_id" => {
                check_artifact_id(x1411, at1412)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1411)), at1412, "not integer")?;
                refuse(below(x1411, 1), at1412, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1411)), at1412, "not integer")?;
                refuse(below(x1411, 128), at1412, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1411, at1412)?;
            }
            "class" => {
                check_node_class(x1411, at1412)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1411.is_string()), at1412, "not string")?;
                refuse(
                    !fits(&RE_3, x1411),
                    at1412,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1411)), at1412, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1411, at1412)?;
            }
            _ => {
                return at1412.fail("unknown field");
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
    for (k1413, x1414) in v.as_object().into_iter().flatten() {
        let at1415 = &At::Key(at, k1413);
        match k1413.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1414)), at1415, "not integer")?;
                refuse(below(x1414, 1), at1415, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1414)), at1415, "not integer")?;
                refuse(below(x1414, 1), at1415, "below 1")?;
            }
            "refused" => {
                refuse(!(x1414.is_array()), at1415, "not array")?;
                refuse(items_above(x1414, 1024), at1415, "more than 1024 items")?;
                for (i, x1416) in x1414.as_array().into_iter().flatten().enumerate() {
                    let at1417 = &At::Index(at1415, i);
                    check_template_target_refusal(x1416, at1417)?;
                }
            }
            _ => {
                return at1415.fail("unknown field");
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
    for (k1418, x1419) in v.as_object().into_iter().flatten() {
        let at1420 = &At::Key(at, k1418);
        match k1418.as_str() {
            "fence" => {
                refuse(!(is_integer(x1419)), at1420, "not integer")?;
                refuse(below(x1419, 1), at1420, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1419)), at1420, "not integer")?;
                refuse(below(x1419, 1), at1420, "below 1")?;
            }
            "templates" => {
                refuse(!(x1419.is_array()), at1420, "not array")?;
                refuse(items_above(x1419, 1024), at1420, "more than 1024 items")?;
                for (i, x1421) in x1419.as_array().into_iter().flatten().enumerate() {
                    let at1422 = &At::Index(at1420, i);
                    check_registered_template_ref(x1421, at1422)?;
                }
            }
            "toolkits" => {
                refuse(!(x1419.is_array()), at1420, "not array")?;
                refuse(items_above(x1419, 8192), at1420, "more than 8192 items")?;
                for (i, x1423) in x1419.as_array().into_iter().flatten().enumerate() {
                    let at1424 = &At::Index(at1420, i);
                    check_pushed_toolkit(x1423, at1424)?;
                }
            }
            "tools" => {
                refuse(!(x1419.is_array()), at1420, "not array")?;
                refuse(items_above(x1419, 256), at1420, "more than 256 items")?;
                for (i, x1425) in x1419.as_array().into_iter().flatten().enumerate() {
                    let at1426 = &At::Index(at1420, i);
                    check_tools_image(x1425, at1426)?;
                }
            }
            "kernels" => {
                refuse(!(x1419.is_array()), at1420, "not array")?;
                refuse(items_above(x1419, 256), at1420, "more than 256 items")?;
                for (i, x1427) in x1419.as_array().into_iter().flatten().enumerate() {
                    let at1428 = &At::Index(at1420, i);
                    check_tools_kernel(x1427, at1428)?;
                }
            }
            _ => {
                return at1420.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1429, x1430) in v.as_object().into_iter().flatten() {
        let at1431 = &At::Key(at, k1429);
        match k1429.as_str() {
            "artifact_id" => {
                check_artifact_id(x1430, at1431)?;
            }
            "reason" => {
                refuse(!(x1430.is_string()), at1431, "not string")?;
                refuse(
                    !(matches!(
                        x1430.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1431,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1431.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1432, x1433) in v.as_object().into_iter().flatten() {
        let at1434 = &At::Key(at, k1432);
        match k1432.as_str() {
            "release" => {
                check_tools_release_name(x1433, at1434)?;
            }
            "image" => {
                check_tools_image(x1433, at1434)?;
            }
            "kernel" => {
                check_tools_kernel(x1433, at1434)?;
            }
            _ => {
                return at1434.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1435, x1436) in v.as_object().into_iter().flatten() {
        let at1437 = &At::Key(at, k1435);
        match k1435.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1436)), at1437, "not integer")?;
                refuse(below(x1436, 1), at1437, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1436)), at1437, "not integer")?;
                refuse(below(x1436, 1), at1437, "below 1")?;
            }
            _ => {
                return at1437.fail("unknown field");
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
    for (k1438, x1439) in v.as_object().into_iter().flatten() {
        let at1440 = &At::Key(at, k1438);
        match k1438.as_str() {
            "tenant_id" => {
                check_tenant_id(x1439, at1440)?;
            }
            "archived" => {
                refuse(!(is_integer(x1439)), at1440, "not integer")?;
                refuse(below(x1439, 1), at1440, "below 1")?;
            }
            _ => {
                return at1440.fail("unknown field");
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
    for (k1441, x1442) in v.as_object().into_iter().flatten() {
        let at1443 = &At::Key(at, k1441);
        match k1441.as_str() {
            "tenant_id" => {
                check_tenant_id(x1442, at1443)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 0), at1443, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1442, at1443)?;
            }
            "revoked" => {
                refuse(!(x1442.is_boolean()), at1443, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1442, at1443)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 0), at1443, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 0), at1443, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1442, at1443)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 0), at1443, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1442.is_number()), at1443, "not number")?;
                refuse(below(x1442, 0), at1443, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1442, at1443)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 0), at1443, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1442, at1443)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 1), at1443, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 1), at1443, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 1), at1443, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1442, at1443)?;
            }
            "max_class" => {
                check_sandbox_class(x1442, at1443)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1442, at1443)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1442, at1443)?;
            }
            "virt" => {
                check_tenant_virt(x1442, at1443)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1442, at1443)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
                refuse(below(x1442, 1), at1443, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1442)), at1443, "not integer")?;
            }
            _ => {
                return at1443.fail("unknown field");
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
    for (k1444, x1445) in v.as_object().into_iter().flatten() {
        let at1446 = &At::Key(at, k1444);
        match k1444.as_str() {
            "epoch" => {
                check_feed_epoch(x1445, at1446)?;
            }
            "revision" => {
                refuse(!(is_integer(x1445)), at1446, "not integer")?;
                refuse(below(x1445, 0), at1446, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1445)), at1446, "not integer")?;
                refuse(below(x1445, 0), at1446, "below 0")?;
            }
            "policies" => {
                refuse(!(x1445.is_array()), at1446, "not array")?;
                for (i, x1447) in x1445.as_array().into_iter().flatten().enumerate() {
                    let at1448 = &At::Index(at1446, i);
                    check_tenant_policy(x1447, at1448)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1445.is_array()), at1446, "not array")?;
                for (i, x1449) in x1445.as_array().into_iter().flatten().enumerate() {
                    let at1450 = &At::Index(at1446, i);
                    check_store_warm_profile(x1449, at1450)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1445.is_array()), at1446, "not array")?;
                for (i, x1451) in x1445.as_array().into_iter().flatten().enumerate() {
                    let at1452 = &At::Index(at1446, i);
                    check_warm_template_view(x1451, at1452)?;
                }
            }
            _ => {
                return at1446.fail("unknown field");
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
    for (k1453, x1454) in v.as_object().into_iter().flatten() {
        let at1455 = &At::Key(at, k1453);
        match k1453.as_str() {
            "tenant_id" => {
                check_tenant_id(x1454, at1455)?;
            }
            "name" => {
                check_tenant_name(x1454, at1455)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1454)), at1455, "not integer")?;
            }
            _ => {
                return at1455.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1456, x1457) in v.as_object().into_iter().flatten() {
        let at1458 = &At::Key(at, k1456);
        match k1456.as_str() {
            "name" => {
                check_tenant_name(x1457, at1458)?;
            }
            _ => {
                return at1458.fail("unknown field");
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
    for (k1459, x1460) in v.as_object().into_iter().flatten() {
        let at1461 = &At::Key(at, k1459);
        match k1459.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1460) || x1460.is_null()),
                    at1461,
                    "not integer or null",
                )?;
                refuse(below(x1460, 1), at1461, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1460) || x1460.is_null()),
                    at1461,
                    "not integer or null",
                )?;
                refuse(below(x1460, 1), at1461, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1460)), at1461, "not integer")?;
                refuse(below(x1460, 1), at1461, "below 1")?;
                refuse(above(x1460, 3600), at1461, "above 3600")?;
            }
            _ => {
                return at1461.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1462, x1463) in v.as_object().into_iter().flatten() {
        let at1464 = &At::Key(at, k1462);
        match k1462.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1463, at1464)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1463, at1464)?;
            }
            _ => {
                return at1464.fail("unknown field");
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
    for (k1465, x1466) in v.as_object().into_iter().flatten() {
        let at1467 = &At::Key(at, k1465);
        match k1465.as_str() {
            "hosts" => {
                refuse(!(x1466.is_array()), at1467, "not array")?;
                refuse(items_above(x1466, 256), at1467, "more than 256 items")?;
                refuse(!unique(x1466), at1467, "items repeat")?;
                for (i, x1468) in x1466.as_array().into_iter().flatten().enumerate() {
                    let at1469 = &At::Index(at1467, i);
                    check_toolkit_host(x1468, at1469)?;
                }
            }
            _ => {
                return at1467.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1470, x1471) in v.as_object().into_iter().flatten() {
        let at1472 = &At::Key(at, k1470);
        match k1470.as_str() {
            "tenant_id" => {
                check_tenant_id(x1471, at1472)?;
            }
            "pushed" => {
                refuse(!(x1471.is_boolean()), at1472, "not boolean")?;
            }
            _ => {
                return at1472.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_ready_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "lease_fence"), at, "missing field lease_fence")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "origin"), at, "missing field origin")?;
    for (k1473, x1474) in v.as_object().into_iter().flatten() {
        let at1475 = &At::Key(at, k1473);
        match k1473.as_str() {
            "operation_id" => {
                check_operation_id(x1474, at1475)?;
            }
            "holder" => {
                refuse(!(x1474.is_string()), at1475, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1474)), at1475, "not integer")?;
                refuse(below(x1474, 1), at1475, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1474, at1475)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1474)), at1475, "not integer")?;
                refuse(below(x1474, 1), at1475, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1474, at1475)?;
            }
            "origin" => {
                refuse(!(x1474.is_string()), at1475, "not string")?;
                refuse(chars_below(x1474, 1), at1475, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1474, 256),
                    at1475,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1475.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1476, x1477) in v.as_object().into_iter().flatten() {
        let at1478 = &At::Key(at, k1476);
        match k1476.as_str() {
            "description" => {
                refuse(!(x1477.is_string()), at1478, "not string")?;
                refuse(
                    chars_above(x1477, 1024),
                    at1478,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1477, at1478)?;
            }
            "pushed" => {
                refuse(!(x1477.is_boolean()), at1478, "not boolean")?;
            }
            _ => {
                return at1478.fail("unknown field");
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
    for (k1479, x1480) in v.as_object().into_iter().flatten() {
        let at1481 = &At::Key(at, k1479);
        match k1479.as_str() {
            "system" => {
                refuse(!(x1480.is_string()), at1481, "not string")?;
                refuse(
                    !(matches!(x1480.as_str(), Some("linux" | "windows" | "macos"))),
                    at1481,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1480.is_string()), at1481, "not string")?;
                refuse(
                    !(matches!(x1480.as_str(), Some("x86_64" | "aarch64"))),
                    at1481,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1480.is_string()), at1481, "not string")?;
                refuse(
                    !(matches!(x1480.as_str(), Some("plain" | "envd" | "agent"))),
                    at1481,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1480, at1481)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1480)), at1481, "not integer")?;
                refuse(below(x1480, 1), at1481, "below 1")?;
            }
            "format" => {
                refuse(!(x1480.is_string()), at1481, "not string")?;
                refuse(
                    !(matches!(x1480.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1481,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1480.is_string()), at1481, "not string")?;
                refuse(
                    !fits(&RE_5, x1480),
                    at1481,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1480, at1481)?;
            }
            "envd_version" => {
                check_envd_version(x1480, at1481)?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1480)), at1481, "not integer")?;
                refuse(below(x1480, 1), at1481, "below 1")?;
            }
            "copy" => {
                refuse(!(x1480.is_string()), at1481, "not string")?;
                refuse(!fits(&RE_4, x1480), at1481, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1481.fail("unknown field");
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
    for (k1482, x1483) in v.as_object().into_iter().flatten() {
        let at1484 = &At::Key(at, k1482);
        match k1482.as_str() {
            "architecture" => {
                refuse(!(x1483.is_string()), at1484, "not string")?;
                refuse(
                    !(matches!(x1483.as_str(), Some("x86_64" | "aarch64"))),
                    at1484,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1483.is_string()), at1484, "not string")?;
                refuse(
                    !(matches!(x1483.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1484,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1483, at1484)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1483)), at1484, "not integer")?;
                refuse(below(x1483, 1), at1484, "below 1")?;
            }
            "release" => {
                refuse(!(x1483.is_string()), at1484, "not string")?;
                refuse(chars_below(x1483, 1), at1484, "shorter than 1 characters")?;
                refuse(chars_above(x1483, 64), at1484, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_26, x1483),
                    at1484,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1483)), at1484, "not integer")?;
                refuse(below(x1483, 1), at1484, "below 1")?;
            }
            "copy" => {
                refuse(!(x1483.is_string()), at1484, "not string")?;
                refuse(!fits(&RE_4, x1483), at1484, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1484.fail("unknown field");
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
    for (k1485, x1486) in v.as_object().into_iter().flatten() {
        let at1487 = &At::Key(at, k1485);
        match k1485.as_str() {
            "name" => {
                check_tools_release_name(x1486, at1487)?;
            }
            "state" => {
                check_tools_release_state(x1486, at1487)?;
            }
            "images" => {
                refuse(!(x1486.is_array()), at1487, "not array")?;
                refuse(items_below(x1486, 1), at1487, "fewer than 1 items")?;
                refuse(items_above(x1486, 16), at1487, "more than 16 items")?;
                for (i, x1488) in x1486.as_array().into_iter().flatten().enumerate() {
                    let at1489 = &At::Index(at1487, i);
                    check_tools_image(x1488, at1489)?;
                }
            }
            "kernels" => {
                refuse(!(x1486.is_array()), at1487, "not array")?;
                refuse(items_above(x1486, 8), at1487, "more than 8 items")?;
                for (i, x1490) in x1486.as_array().into_iter().flatten().enumerate() {
                    let at1491 = &At::Index(at1487, i);
                    check_tools_kernel(x1490, at1491)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1486)), at1487, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1486)), at1487, "not integer")?;
                refuse(below(x1486, 1), at1487, "below 1")?;
            }
            _ => {
                return at1487.fail("unknown field");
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
    for (k1492, x1493) in v.as_object().into_iter().flatten() {
        let at1494 = &At::Key(at, k1492);
        match k1492.as_str() {
            "origin_id" => {
                check_origin_id(x1493, at1494)?;
            }
            "images" => {
                refuse(!(x1493.is_array()), at1494, "not array")?;
                refuse(items_below(x1493, 1), at1494, "fewer than 1 items")?;
                refuse(items_above(x1493, 16), at1494, "more than 16 items")?;
                for (i, x1495) in x1493.as_array().into_iter().flatten().enumerate() {
                    let at1496 = &At::Index(at1494, i);
                    check_tools_image(x1495, at1496)?;
                }
            }
            "kernels" => {
                refuse(!(x1493.is_array()), at1494, "not array")?;
                refuse(items_above(x1493, 8), at1494, "more than 8 items")?;
                for (i, x1497) in x1493.as_array().into_iter().flatten().enumerate() {
                    let at1498 = &At::Index(at1494, i);
                    check_tools_kernel(x1497, at1498)?;
                }
            }
            _ => {
                return at1494.fail("unknown field");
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
    for (k1499, x1500) in v.as_object().into_iter().flatten() {
        let at1501 = &At::Key(at, k1499);
        match k1499.as_str() {
            "releases" => {
                refuse(!(x1500.is_array()), at1501, "not array")?;
                refuse(items_above(x1500, 4096), at1501, "more than 4096 items")?;
                for (i, x1502) in x1500.as_array().into_iter().flatten().enumerate() {
                    let at1503 = &At::Index(at1501, i);
                    check_tools_release(x1502, at1503)?;
                }
            }
            _ => {
                return at1501.fail("unknown field");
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
    for (k1504, x1505) in v.as_object().into_iter().flatten() {
        let at1506 = &At::Key(at, k1504);
        match k1504.as_str() {
            "operation_id" => {
                refuse(!(x1505.is_string()), at1506, "not string")?;
                refuse(!fits(&RE_4, x1505), at1506, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1505.is_string()), at1506, "not string")?;
                refuse(!fits(&RE_4, x1505), at1506, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1505)), at1506, "not integer")?;
                refuse(below(x1505, 0), at1506, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1505, at1506)?;
            }
            "env" => {
                refuse(!(x1505.is_object()), at1506, "not object")?;
                refuse(fields_above(x1505, 128), at1506, "more than 128 fields")?;
                for (k1507, x1508) in x1505.as_object().into_iter().flatten() {
                    let at1509 = &At::Key(at1506, k1507);
                    refuse(!(x1508.is_string()), at1509, "not string")?;
                    refuse(
                        chars_above(x1508, 32768),
                        at1509,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1505.is_array()), at1506, "not array")?;
                refuse(items_above(x1505, 128), at1506, "more than 128 items")?;
                refuse(!unique(x1505), at1506, "items repeat")?;
                for (i, x1510) in x1505.as_array().into_iter().flatten().enumerate() {
                    let at1511 = &At::Index(at1506, i);
                    refuse(!(x1510.is_string()), at1511, "not string")?;
                    refuse(
                        chars_above(x1510, 256),
                        at1511,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1505)), at1506, "not integer")?;
                refuse(below(x1505, 0), at1506, "below 0")?;
                refuse(above(x1505, 4294967294), at1506, "above 4294967294")?;
            }
            _ => {
                return at1506.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1512, x1513) in v.as_object().into_iter().flatten() {
        let at1514 = &At::Key(at, k1512);
        match k1512.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1513)), at1514, "not integer")?;
                refuse(below(x1513, 1), at1514, "below 1")?;
                refuse(above(x1513, 32), at1514, "above 32")?;
            }
            _ => {
                return at1514.fail("unknown field");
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
    for (k1515, x1516) in v.as_object().into_iter().flatten() {
        let at1517 = &At::Key(at, k1515);
        match k1515.as_str() {
            "tenant_id" => {
                check_tenant_id(x1516, at1517)?;
            }
            "operation_id" => {
                check_operation_id(x1516, at1517)?;
            }
            "source" => {
                check_warm_source(x1516, at1517)?;
            }
            "key" => {
                check_warm_key(x1516, at1517)?;
            }
            _ => {
                return at1517.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1518, x1519) in v.as_object().into_iter().flatten() {
        let at1520 = &At::Key(at, k1518);
        match k1518.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1519, at1520)?;
            }
            _ => {
                return at1520.fail("unknown field");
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
    for (k1521, x1522) in v.as_object().into_iter().flatten() {
        let at1523 = &At::Key(at, k1521);
        match k1521.as_str() {
            "reason" => {
                refuse(!(x1522.is_string()), at1523, "not string")?;
                refuse(
                    !(matches!(
                        x1522.as_str(),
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
                    at1523,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1522.is_string()), at1523, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1522)), at1523, "not integer")?;
            }
            _ => {
                return at1523.fail("unknown field");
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
    for (k1524, x1525) in v.as_object().into_iter().flatten() {
        let at1526 = &At::Key(at, k1524);
        match k1524.as_str() {
            "state" => {
                check_warm_resolution_state(x1525, at1526)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1525, at1526).is_ok())
                    + usize::from(x1525.is_null());
                refuse(
                    matched != 1,
                    at1526,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1525.is_string()), at1526, "not string")?;
            }
            _ => {
                return at1526.fail("unknown field");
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
    for (k1527, x1528) in v.as_object().into_iter().flatten() {
        let at1529 = &At::Key(at, k1527);
        match k1527.as_str() {
            "tenant_id" => {
                check_tenant_id(x1528, at1529)?;
            }
            "source" => {
                check_warm_source(x1528, at1529)?;
            }
            _ => {
                return at1529.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1530, x1531) in v.as_object().into_iter().flatten() {
        let at1532 = &At::Key(at, k1530);
        match k1530.as_str() {
            "kind" => {
                refuse(!(x1531.is_string()), at1532, "not string")?;
                refuse(
                    !(matches!(x1531.as_str(), Some("restore"))),
                    at1532,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1531.is_string()), at1532, "not string")?;
                refuse(chars_below(x1531, 1), at1532, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1531, 256),
                    at1532,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1532.fail("unknown field");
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
    for (k1533, x1534) in v.as_object().into_iter().flatten() {
        let at1535 = &At::Key(at, k1533);
        match k1533.as_str() {
            "tenant_id" => {
                check_tenant_id(x1534, at1535)?;
            }
            "sandbox_ids" => {
                refuse(!(x1534.is_array()), at1535, "not array")?;
                refuse(items_below(x1534, 1), at1535, "fewer than 1 items")?;
                refuse(items_above(x1534, 64), at1535, "more than 64 items")?;
                refuse(!unique(x1534), at1535, "items repeat")?;
                for (i, x1536) in x1534.as_array().into_iter().flatten().enumerate() {
                    let at1537 = &At::Index(at1535, i);
                    check_sandbox_id(x1536, at1537)?;
                }
            }
            _ => {
                return at1535.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1538, x1539) in v.as_object().into_iter().flatten() {
        let at1540 = &At::Key(at, k1538);
        match k1538.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1539, at1540)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1539, at1540)?;
            }
            _ => {
                return at1540.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1541, x1542) in v.as_object().into_iter().flatten() {
        let at1543 = &At::Key(at, k1541);
        match k1541.as_str() {
            "results" => {
                refuse(!(x1542.is_array()), at1543, "not array")?;
                for (i, x1544) in x1542.as_array().into_iter().flatten().enumerate() {
                    let at1545 = &At::Index(at1543, i);
                    check_warm_stock_kill_result(x1544, at1545)?;
                }
            }
            _ => {
                return at1543.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1546, x1547) in v.as_object().into_iter().flatten() {
        let at1548 = &At::Key(at, k1546);
        match k1546.as_str() {
            "sandboxes" => {
                refuse(!(x1547.is_array()), at1548, "not array")?;
                refuse(items_above(x1547, 1024), at1548, "more than 1024 items")?;
                for (i, x1549) in x1547.as_array().into_iter().flatten().enumerate() {
                    let at1550 = &At::Index(at1548, i);
                    check_warm_stock_listed(x1549, at1550)?;
                }
            }
            "truncated" => {
                refuse(!(x1547.is_boolean()), at1548, "not boolean")?;
            }
            _ => {
                return at1548.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1551, x1552) in v.as_object().into_iter().flatten() {
        let at1553 = &At::Key(at, k1551);
        match k1551.as_str() {
            "tenant_id" => {
                check_tenant_id(x1552, at1553)?;
            }
            "key" => {
                check_warm_key(x1552, at1553)?;
            }
            _ => {
                return at1553.fail("unknown field");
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
    for (k1554, x1555) in v.as_object().into_iter().flatten() {
        let at1556 = &At::Key(at, k1554);
        match k1554.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1555, at1556)?;
            }
            "node" => {
                check_node_id(x1555, at1556)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1555)), at1556, "not integer")?;
                refuse(below(x1555, 0), at1556, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1555.is_boolean()), at1556, "not boolean")?;
            }
            _ => {
                return at1556.fail("unknown field");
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
    for (k1557, x1558) in v.as_object().into_iter().flatten() {
        let at1559 = &At::Key(at, k1557);
        match k1557.as_str() {
            "tenant_id" => {
                check_tenant_id(x1558, at1559)?;
            }
            "template" => {
                refuse(!(x1558.is_string()), at1559, "not string")?;
                refuse(chars_below(x1558, 1), at1559, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1558, 256),
                    at1559,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1558, at1559)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1558, at1559).is_ok())
                    + usize::from(x1558.is_null());
                refuse(
                    matched != 1,
                    at1559,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1559.fail("unknown field");
            }
        }
    }
    Ok(())
}

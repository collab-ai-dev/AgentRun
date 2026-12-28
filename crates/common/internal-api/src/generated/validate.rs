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
        "FlowLimits" => check_flow_limits,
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
        "LostArtifact" => check_lost_artifact,
        "LostArtifactPage" => check_lost_artifact_page,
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
        "NetworkPolicyMissing" => check_network_policy_missing,
        "NetworkPolicyMissingReason" => check_network_policy_missing_reason,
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
        "NodeRetirement" => check_node_retirement,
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
        "NodeTakeLostStock" => check_node_take_lost_stock,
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
        "OriginCopyKey" => check_origin_copy_key,
        "OriginCopyPage" => check_origin_copy_page,
        "OriginId" => check_origin_id,
        "OriginMissingAnswer" => check_origin_missing_answer,
        "OriginMissingCopies" => check_origin_missing_copies,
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
        "RetiredIncarnations" => check_retired_incarnations,
        "RetiredRunsRequest" => check_retired_runs_request,
        "RetiredRunsSettled" => check_retired_runs_settled,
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
        "SandboxSdkDaemon" => check_sandbox_sdk_daemon,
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
        "StoreTemplateWrite" => check_store_template_write,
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
        "TemplateStartVm" => check_template_start_vm,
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
    "FlowLimits",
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
    "LostArtifact",
    "LostArtifactPage",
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
    "NetworkPolicyMissing",
    "NetworkPolicyMissingReason",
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
    "NodeRetirement",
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
    "NodeTakeLostStock",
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
    "OriginCopyKey",
    "OriginCopyPage",
    "OriginId",
    "OriginMissingAnswer",
    "OriginMissingCopies",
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
    "RetiredIncarnations",
    "RetiredRunsRequest",
    "RetiredRunsSettled",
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
    "SandboxSdkDaemon",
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
    "StoreTemplateWrite",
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
    "TemplateStartVm",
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
    ("DeletedReason", &["killed", "expired", "host_lost"]),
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
        &[
            "pending",
            "preparing",
            "transferring",
            "applied",
            "closing",
            "closed",
        ],
    ),
    ("NetworkInspectionProfile", &["packet", "http_tls_sni"]),
    ("NetworkPolicyAllowMode", &["unrestricted", "none", "rules"]),
    ("NetworkPolicyAudit", &["none", "metadata", "full"]),
    ("NetworkPolicyMissingReason", &["unknown", "revoked"]),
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
    (
        "NodeTakeOutcome",
        &["taken", "no_warm", "rejected", "failed"],
    ),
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
            "expiry_pause_refused",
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
        &RE_23, &RE_24, &RE_25, &RE_26, &RE_27, &RE_28, &RE_29, &RE_30,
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

impl Validated for models::FlowLimits {
    const NAME: &'static str = "FlowLimits";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_flow_limits(value, &At::Root)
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

impl Validated for models::LostArtifact {
    const NAME: &'static str = "LostArtifact";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lost_artifact(value, &At::Root)
    }
}

impl Validated for models::LostArtifactPage {
    const NAME: &'static str = "LostArtifactPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_lost_artifact_page(value, &At::Root)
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

impl Validated for models::NetworkPolicyMissing {
    const NAME: &'static str = "NetworkPolicyMissing";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_missing(value, &At::Root)
    }
}

impl Validated for models::NetworkPolicyMissingReason {
    const NAME: &'static str = "NetworkPolicyMissingReason";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_network_policy_missing_reason(value, &At::Root)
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

impl Validated for models::NodeRetirement {
    const NAME: &'static str = "NodeRetirement";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_retirement(value, &At::Root)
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

impl Validated for models::NodeTakeLostStock {
    const NAME: &'static str = "NodeTakeLostStock";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_take_lost_stock(value, &At::Root)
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

impl Validated for models::OriginCopyPage {
    const NAME: &'static str = "OriginCopyPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_copy_page(value, &At::Root)
    }
}

impl Validated for models::OriginMissingAnswer {
    const NAME: &'static str = "OriginMissingAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_missing_answer(value, &At::Root)
    }
}

impl Validated for models::OriginMissingCopies {
    const NAME: &'static str = "OriginMissingCopies";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_origin_missing_copies(value, &At::Root)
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

impl Validated for models::RetiredIncarnations {
    const NAME: &'static str = "RetiredIncarnations";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_retired_incarnations(value, &At::Root)
    }
}

impl Validated for models::RetiredRunsRequest {
    const NAME: &'static str = "RetiredRunsRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_retired_runs_request(value, &At::Root)
    }
}

impl Validated for models::RetiredRunsSettled {
    const NAME: &'static str = "RetiredRunsSettled";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_retired_runs_settled(value, &At::Root)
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

impl Validated for models::SandboxSdkDaemon {
    const NAME: &'static str = "SandboxSdkDaemon";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_sdk_daemon(value, &At::Root)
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

impl Validated for models::StoreTemplateWrite {
    const NAME: &'static str = "StoreTemplateWrite";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_template_write(value, &At::Root)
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

impl Validated for models::TemplateStartVm {
    const NAME: &'static str = "TemplateStartVm";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_start_vm(value, &At::Root)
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
static RE_17: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^(objects|roots)/").ok());
static RE_18: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$").ok()
});
static RE_19: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$").ok()
});
static RE_20: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,19}$").ok());
static RE_21: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
static RE_22: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}$").ok());
static RE_23: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").ok());
static RE_24: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_25: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,19})$").ok());
static RE_26: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$").ok());
static RE_27: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{40}$").ok());
static RE_28: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9A-Za-z._+-]+$").ok());
static RE_29: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_30: LazyLock<Option<Regex>> =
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
        !(matches!(v.as_str(), Some("killed" | "expired" | "host_lost"))),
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
            "envd_pending" => {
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

fn check_flow_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k232, x233) in v.as_object().into_iter().flatten() {
        let at234 = &At::Key(at, k232);
        match k232.as_str() {
            "new_per_sec" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 1), at234, "below 1")?;
            }
            "open" => {
                refuse(!(is_integer(x233)), at234, "not integer")?;
                refuse(below(x233, 1), at234, "below 1")?;
            }
            _ => {
                return at234.fail("unknown field");
            }
        }
    }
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
    for (k235, x236) in v.as_object().into_iter().flatten() {
        let at237 = &At::Key(at, k235);
        match k235.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
                refuse(above(x236, 1000), at237, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
                refuse(above(x236, 1000), at237, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x236)), at237, "not integer")?;
                refuse(below(x236, 0), at237, "below 0")?;
                refuse(above(x236, 1000), at237, "above 1000")?;
            }
            _ => {
                return at237.fail("unknown field");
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
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 0), at240, "below 0")?;
            }
            "rescued" => {
                refuse(!(x239.is_boolean()), at240, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x239.is_boolean()), at240, "not boolean")?;
            }
            _ => {
                return at240.fail("unknown field");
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
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            _ => {
                return at243.fail("unknown field");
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
    for (k244, x245) in v.as_object().into_iter().flatten() {
        let at246 = &At::Key(at, k244);
        match k244.as_str() {
            "pid" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 1), at246, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "state" => {
                refuse(!(x245.is_string()), at246, "not string")?;
                refuse(chars_above(x245, 1), at246, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x245.is_string()), at246, "not string")?;
                refuse(chars_above(x245, 64), at246, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, 0), at246, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x245)), at246, "not integer")?;
                refuse(below(x245, -1000), at246, "below -1000")?;
                refuse(above(x245, 1000), at246, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x245.is_string()), at246, "not string")?;
                refuse(chars_above(x245, 256), at246, "longer than 256 characters")?;
            }
            _ => {
                return at246.fail("unknown field");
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
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "seq" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "trigger" => {
                refuse(!(x248.is_string()), at249, "not string")?;
                refuse(
                    !(matches!(x248.as_str(), Some("timer" | "event"))),
                    at249,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "truncated" => {
                refuse(!(x248.is_boolean()), at249, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x248, at249)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x248, at249)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x248, at249)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x248, at249)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x248)), at249, "not integer")?;
                refuse(below(x248, 0), at249, "below 0")?;
            }
            "top" => {
                refuse(!(x248.is_array()), at249, "not array")?;
                refuse(items_above(x248, 64), at249, "more than 64 items")?;
                for (i, x250) in x248.as_array().into_iter().flatten().enumerate() {
                    let at251 = &At::Index(at249, i);
                    check_guest_diagnostic_process(x250, at251)?;
                }
            }
            "kills" => {
                refuse(!(x248.is_array()), at249, "not array")?;
                refuse(items_above(x248, 32), at249, "more than 32 items")?;
                for (i, x252) in x248.as_array().into_iter().flatten().enumerate() {
                    let at253 = &At::Index(at249, i);
                    check_guest_oom_kill(x252, at253)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x248.is_array()), at249, "not array")?;
                refuse(items_above(x248, 32), at249, "more than 32 items")?;
                for (i, x254) in x248.as_array().into_iter().flatten().enumerate() {
                    let at255 = &At::Index(at249, i);
                    refuse(!(x254.is_string()), at255, "not string")?;
                    refuse(chars_above(x254, 256), at255, "longer than 256 characters")?;
                }
            }
            _ => {
                return at249.fail("unknown field");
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
    for (k256, x257) in v.as_object().into_iter().flatten() {
        let at258 = &At::Key(at, k256);
        match k256.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x257)), at258, "not integer")?;
                refuse(below(x257, 0), at258, "below 0")?;
            }
            "oom_kills" => {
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

fn check_guest_hook_run(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "point"), at, "missing field point")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "at_unix_ms"), at, "missing field at_unix_ms")?;
    refuse(missing(v, "duration_ms"), at, "missing field duration_ms")?;
    for (k259, x260) in v.as_object().into_iter().flatten() {
        let at261 = &At::Key(at, k259);
        match k259.as_str() {
            "point" => {
                refuse(!(x260.is_string()), at261, "not string")?;
                refuse(
                    !(matches!(x260.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at261,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x260.is_string()), at261, "not string")?;
                refuse(
                    !(matches!(
                        x260.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at261,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x260.is_string()), at261, "not string")?;
                refuse(
                    !(matches!(
                        x260.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at261,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x260)), at261, "not integer")?;
                refuse(below(x260, 0), at261, "below 0")?;
            }
            _ => {
                return at261.fail("unknown field");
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
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "egress_mode" => {
                check_egress_mode(x263, at264)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
                refuse(below(x263, 1), at264, "below 1")?;
            }
            _ => {
                return at264.fail("unknown field");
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
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "pid" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
                refuse(below(x266, 1), at267, "below 1")?;
            }
            "process" => {
                refuse(!(x266.is_string()), at267, "not string")?;
                refuse(chars_above(x266, 64), at267, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
                refuse(below(x266, 0), at267, "below 0")?;
            }
            "scope" => {
                refuse(!(x266.is_string()), at267, "not string")?;
                refuse(
                    !(matches!(x266.as_str(), Some("cgroup" | "guest" | "early"))),
                    at267,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x266)), at267, "not integer")?;
                refuse(below(x266, 0), at267, "below 0")?;
            }
            _ => {
                return at267.fail("unknown field");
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
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "name" => {
                refuse(!(x269.is_string()), at270, "not string")?;
                refuse(chars_below(x269, 1), at270, "shorter than 1 characters")?;
                refuse(chars_above(x269, 128), at270, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x269.is_boolean()), at270, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 0), at270, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x269)), at270, "not integer")?;
                refuse(below(x269, 0), at270, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x269, at270)?;
            }
            _ => {
                return at270.fail("unknown field");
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
    for (k271, x272) in v.as_object().into_iter().flatten() {
        let at273 = &At::Key(at, k271);
        match k271.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, -1), at273, "below -1")?;
                refuse(above(x272, 255), at273, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x272.is_boolean()), at273, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x272.is_boolean()), at273, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x272)), at273, "not integer")?;
                refuse(below(x272, 0), at273, "below 0")?;
            }
            _ => {
                return at273.fail("unknown field");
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
    for (k274, x275) in v.as_object().into_iter().flatten() {
        let at276 = &At::Key(at, k274);
        match k274.as_str() {
            "expect_tenancy" => {
                check_tenancy(x275, at276)?;
            }
            "target" => {
                check_node_instance_key(x275, at276)?;
            }
            "operation_id" => {
                check_operation_id(x275, at276)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x275)), at276, "not integer")?;
            }
            "source_closed" => {
                refuse(!(x275.is_boolean()), at276, "not boolean")?;
            }
            _ => {
                return at276.fail("unknown field");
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
    for (k277, x278) in v.as_object().into_iter().flatten() {
        let at279 = &At::Key(at, k277);
        match k277.as_str() {
            "owner" => {
                check_node_instance_key(x278, at279)?;
            }
            "tenancy" => {
                check_tenancy(x278, at279)?;
            }
            "operation_id" => {
                check_operation_id(x278, at279)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x278)), at279, "not integer")?;
            }
            _ => {
                return at279.fail("unknown field");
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
    for (k280, x281) in v.as_object().into_iter().flatten() {
        let at282 = &At::Key(at, k280);
        match k280.as_str() {
            "commit" => {
                check_archive_commit_request(x281, at282)?;
            }
            "handoff" => {
                check_handoff_plan(x281, at282)?;
            }
            "peers" => {
                check_peer_held(x281, at282)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x281)), at282, "not integer")?;
                refuse(below(x281, 0), at282, "below 0")?;
            }
            _ => {
                return at282.fail("unknown field");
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
    for (k283, x284) in v.as_object().into_iter().flatten() {
        let at285 = &At::Key(at, k283);
        match k283.as_str() {
            "owner" => {
                check_node_instance_key(x284, at285)?;
            }
            "tenancy" => {
                check_tenancy(x284, at285)?;
            }
            "operation_id" => {
                check_operation_id(x284, at285)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x284, at285)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x284, at285).is_ok())
                    + usize::from(x284.is_null());
                refuse(
                    matched != 1,
                    at285,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x284)), at285, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x284, at285).is_ok())
                    + usize::from(x284.is_null());
                refuse(
                    matched != 1,
                    at285,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at285.fail("unknown field");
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
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "kind" => {
                refuse(!(x287.is_string()), at288, "not string")?;
                refuse(
                    !(matches!(x287.as_str(), Some("paused"))),
                    at288,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (k289, x290) in v.as_object().into_iter().flatten() {
        let at291 = &At::Key(at, k289);
        match k289.as_str() {
            "migration_id" => {
                check_operation_id(x290, at291)?;
            }
            "target" => {
                check_node_instance_key(x290, at291)?;
            }
            "restore_operation_id" => {
                check_operation_id(x290, at291)?;
            }
            "mode" => {
                check_handoff_mode(x290, at291)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 60), at291, "below 60")?;
                refuse(above(x290, 3600), at291, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 2), at291, "below 2")?;
                refuse(above(x290, 16), at291, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x290)), at291, "not integer")?;
                refuse(below(x290, 1), at291, "below 1")?;
                refuse(above(x290, 86400), at291, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x290, at291)?;
            }
            _ => {
                return at291.fail("unknown field");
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
    for (k292, x293) in v.as_object().into_iter().flatten() {
        let at294 = &At::Key(at, k292);
        match k292.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x293, at294)?;
            }
            "migration_id" => {
                check_operation_id(x293, at294)?;
            }
            "source" => {
                check_node_instance_key(x293, at294)?;
            }
            "artifact_id" => {
                check_artifact_id(x293, at294)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x293, at294)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x293, at294)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x293) || x293.is_null()),
                    at294,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x293, at294).is_ok())
                    + usize::from(x293.is_null());
                refuse(
                    matched != 1,
                    at294,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x293)), at294, "not integer")?;
            }
            "attempts" => {
                refuse(!(x293.is_array()), at294, "not array")?;
                for (i, x295) in x293.as_array().into_iter().flatten().enumerate() {
                    let at296 = &At::Index(at294, i);
                    check_handoff_attempt(x295, at296)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x293, at294)?;
            }
            "anchor" => {
                check_sandbox_anchor(x293, at294)?;
            }
            "peers" => {
                check_peer_held(x293, at294)?;
            }
            _ => {
                return at294.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k297, x298) in v.as_object().into_iter().flatten() {
        let at299 = &At::Key(at, k297);
        match k297.as_str() {
            "recoveries" => {
                refuse(!(x298.is_array()), at299, "not array")?;
                for (i, x300) in x298.as_array().into_iter().flatten().enumerate() {
                    let at301 = &At::Index(at299, i);
                    check_handoff_recovery(x300, at301)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x298, at299).is_ok())
                    + usize::from(x298.is_null());
                refuse(
                    matched != 1,
                    at299,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at299.fail("unknown field");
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
    for (k302, x303) in v.as_object().into_iter().flatten() {
        let at304 = &At::Key(at, k302);
        match k302.as_str() {
            "operation_digest" => {
                check_manifest_digest(x303, at304)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x303, at304)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x303, at304)?;
            }
            "network_authority" => {
                check_node_network_authority(x303, at304)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x303)), at304, "not integer")?;
                refuse(below(x303, 0), at304, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x303, at304)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x303, at304)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x303, at304)?;
            }
            _ => {
                return at304.fail("unknown field");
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
    for (k305, x306) in v.as_object().into_iter().flatten() {
        let at307 = &At::Key(at, k305);
        match k305.as_str() {
            "migration_id" => {
                check_operation_id(x306, at307)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x306, at307)?;
            }
            "artifact_id" => {
                check_artifact_id(x306, at307)?;
            }
            "round" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 1), at307, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x306, at307)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x306)), at307, "not integer")?;
                refuse(below(x306, 0), at307, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x306, at307)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x306, at307)?;
            }
            _ => {
                return at307.fail("unknown field");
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
    for (k308, x309) in v.as_object().into_iter().flatten() {
        let at310 = &At::Key(at, k308);
        match k308.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
                refuse(above(x309, 32), at310, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
                refuse(above(x309, 65536), at310, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
                refuse(above(x309, 60000), at310, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x309)), at310, "not integer")?;
                refuse(below(x309, 1), at310, "below 1")?;
                refuse(above(x309, 600), at310, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x309, at310)?;
            }
            _ => {
                return at310.fail("unknown field");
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
    for (k311, x312) in v.as_object().into_iter().flatten() {
        let at313 = &At::Key(at, k311);
        match k311.as_str() {
            "kind" => {
                refuse(!(x312.is_string()), at313, "not string")?;
                refuse(
                    !(matches!(x312.as_str(), Some("running"))),
                    at313,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x312)), at313, "not integer")?;
                refuse(below(x312, 1), at313, "below 1")?;
                refuse(above(x312, 3600), at313, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x312, at313)?;
            }
            _ => {
                return at313.fail("unknown field");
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
    for (k314, x315) in v.as_object().into_iter().flatten() {
        let at316 = &At::Key(at, k314);
        match k314.as_str() {
            "artifact_id" => {
                check_artifact_id(x315, at316)?;
            }
            "kind" => {
                check_artifact_kind(x315, at316)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x315, at316)?;
            }
            "tenant_id" => {
                check_tenant_id(x315, at316)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x315.is_string()), at316, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x315.is_string()), at316, "not string")?;
                refuse(chars_below(x315, 1), at316, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x315, at316)?;
            }
            "agent_wire" => {
                check_agent_wire(x315, at316)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x315, at316)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x315)), at316, "not integer")?;
                refuse(below(x315, 1), at316, "below 1")?;
            }
            "root" => {
                check_blob_digest(x315, at316)?;
            }
            "holders" => {
                refuse(!(x315.is_array()), at316, "not array")?;
                refuse(items_below(x315, 1), at316, "fewer than 1 items")?;
                refuse(items_above(x315, 16), at316, "more than 16 items")?;
                for (i, x317) in x315.as_array().into_iter().flatten().enumerate() {
                    let at318 = &At::Index(at316, i);
                    check_peer_holder(x317, at318)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x315, at316).is_ok())
                    + usize::from(x315.is_null());
                refuse(
                    matched != 1,
                    at316,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at316.fail("unknown field");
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
    for (k319, x320) in v.as_object().into_iter().flatten() {
        let at321 = &At::Key(at, k319);
        match k319.as_str() {
            "kind" => {
                refuse(!(x320.is_string()), at321, "not string")?;
                refuse(
                    !(matches!(x320.as_str(), Some("http"))),
                    at321,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x320)), at321, "not integer")?;
                refuse(below(x320, 1), at321, "below 1")?;
                refuse(above(x320, 65535), at321, "above 65535")?;
            }
            "path" => {
                refuse(!(x320.is_string()), at321, "not string")?;
                refuse(
                    chars_above(x320, 2048),
                    at321,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_7, x320), at321, "does not match ^/")?;
            }
            _ => {
                return at321.fail("unknown field");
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
    for (k322, x323) in v.as_object().into_iter().flatten() {
        let at324 = &At::Key(at, k322);
        match k322.as_str() {
            "next" => {
                refuse(
                    !(x323.is_string() || x323.is_null()),
                    at324,
                    "not string or null",
                )?;
            }
            "artifacts" => {
                refuse(!(x323.is_array()), at324, "not array")?;
                for (i, x325) in x323.as_array().into_iter().flatten().enumerate() {
                    let at326 = &At::Index(at324, i);
                    check_internal_artifact_record(x325, at326)?;
                }
            }
            _ => {
                return at324.fail("unknown field");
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
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "artifact_id" => {
                check_artifact_id(x328, at329)?;
            }
            "tenant_id" => {
                check_tenant_id(x328, at329)?;
            }
            "created_by" => {
                refuse(!(x328.is_string()), at329, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x328, at329)?;
            }
            "state" => {
                check_artifact_state(x328, at329)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x328.is_string() || x328.is_null()),
                    at329,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x328.is_string() || x328.is_null()),
                    at329,
                    "not string or null",
                )?;
                refuse(chars_below(x328, 1), at329, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x328) || x328.is_null()),
                    at329,
                    "not integer or null",
                )?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x328) || x328.is_null()),
                    at329,
                    "not integer or null",
                )?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x328) || x328.is_null()),
                    at329,
                    "not integer or null",
                )?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x328.is_array()), at329, "not array")?;
                refuse(!unique(x328), at329, "items repeat")?;
                for (i, x330) in x328.as_array().into_iter().flatten().enumerate() {
                    let at331 = &At::Index(at329, i);
                    refuse(!(x330.is_string()), at331, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x328, at329)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x328, at329)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x328.is_array()), at329, "not array")?;
                refuse(!unique(x328), at329, "items repeat")?;
                for (i, x332) in x328.as_array().into_iter().flatten().enumerate() {
                    let at333 = &At::Index(at329, i);
                    check_origin_object_name(x332, at333)?;
                }
            }
            "grants" => {
                refuse(!(x328.is_array()), at329, "not array")?;
                refuse(items_above(x328, 1024), at329, "more than 1024 items")?;
                refuse(!unique(x328), at329, "items repeat")?;
                for (i, x334) in x328.as_array().into_iter().flatten().enumerate() {
                    let at335 = &At::Index(at329, i);
                    check_tenant_id(x334, at335)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x328, at329).is_ok())
                    + usize::from(x328.is_null());
                refuse(
                    matched != 1,
                    at329,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x328) || x328.is_null()),
                    at329,
                    "not integer or null",
                )?;
                refuse(below(x328, 1), at329, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x328) || x328.is_null()),
                    at329,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
            }
            _ => {
                return at329.fail("unknown field");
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
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "code" => {
                check_internal_error_code(x337, at338)?;
            }
            "message" => {
                refuse(!(x337.is_string()), at338, "not string")?;
            }
            "public_detail" => {
                refuse(!(x337.is_string()), at338, "not string")?;
                refuse(chars_above(x337, 512), at338, "longer than 512 characters")?;
            }
            "retryable" => {
                refuse(!(x337.is_boolean()), at338, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x337.is_string()), at338, "not string")?;
                refuse(!fits(&RE_4, x337), at338, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at338.fail("unknown field");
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
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "slot" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x340, at341)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x340, at341).is_ok())
                    + usize::from(x340.is_null());
                refuse(
                    matched != 1,
                    at341,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x340, at341).is_ok())
                    + usize::from(x340.is_null());
                refuse(
                    matched != 1,
                    at341,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x340.is_array()), at341, "not array")?;
                refuse(items_above(x340, 8), at341, "more than 8 items")?;
                for (i, x342) in x340.as_array().into_iter().flatten().enumerate() {
                    let at343 = &At::Index(at341, i);
                    check_node_instance_key(x342, at343)?;
                }
            }
            "labels" => {
                refuse(!(x340.is_object()), at341, "not object")?;
                for (k344, x345) in x340.as_object().into_iter().flatten() {
                    let at346 = &At::Key(at341, k344);
                    refuse(!(x345.is_string()), at346, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x340, at341)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x340, at341)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x340, at341).is_ok())
                    + usize::from(x340.is_null());
                refuse(
                    matched != 1,
                    at341,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x340, at341)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x340, at341)?;
            }
            _ => {
                return at341.fail("unknown field");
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
    for (k347, x348) in v.as_object().into_iter().flatten() {
        let at349 = &At::Key(at, k347);
        match k347.as_str() {
            "operation_id" => {
                check_operation_id(x348, at349)?;
            }
            "tenant_id" => {
                check_tenant_id(x348, at349)?;
            }
            "idempotency_key" => {
                refuse(!(x348.is_string()), at349, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x348, at349)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x348, at349)?;
            }
            "status" => {
                check_operation_status(x348, at349)?;
            }
            "phase" => {
                check_operation_phase(x348, at349)?;
            }
            "revision" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 1), at349, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x348, at349)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                for (i, x350) in x348.as_array().into_iter().flatten().enumerate() {
                    let at351 = &At::Index(at349, i);
                    check_internal_operation_child(x350, at351)?;
                }
            }
            "result" => {
                refuse(
                    !(x348.is_object() || x348.is_null()),
                    at349,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x348) || x348.is_null()),
                    at349,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
            }
            "template_write" => {
                check_store_template_write(x348, at349)?;
            }
            _ => {
                return at349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "needed"), at, "missing field needed")?;
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "needed" => {
                refuse(!(x353.is_boolean()), at354, "not boolean")?;
            }
            _ => {
                return at354.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x356, at357)?;
            }
            "artifact_id" => {
                check_artifact_id(x356, at357)?;
            }
            _ => {
                return at357.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x359) || x359.is_null()),
                    at360,
                    "not integer or null",
                )?;
                refuse(below(x359, 1), at360, "below 1")?;
                refuse(above(x359, 604800), at360, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x359, at360)?;
            }
            "auto_resume" => {
                refuse(!(x359.is_boolean()), at360, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x359, at360)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 0), at360, "below 0")?;
                refuse(above(x359, 604800), at360, "above 604800")?;
            }
            _ => {
                return at360.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lost_artifact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "artifact_id" => {
                check_artifact_id(x362, at363)?;
            }
            "tenant_id" => {
                check_tenant_id(x362, at363)?;
            }
            "objects" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 1), at363, "below 1")?;
            }
            _ => {
                return at363.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lost_artifact_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "artifacts" => {
                refuse(!(x365.is_array()), at366, "not array")?;
                for (i, x367) in x365.as_array().into_iter().flatten().enumerate() {
                    let at368 = &At::Index(at366, i);
                    check_lost_artifact(x367, at368)?;
                }
            }
            "next" => {
                let matched = usize::from(check_artifact_id(x365, at366).is_ok())
                    + usize::from(x365.is_null());
                refuse(
                    matched != 1,
                    at366,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at366.fail("unknown field");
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
    for (k369, x370) in v.as_object().into_iter().flatten() {
        let at371 = &At::Key(at, k369);
        match k369.as_str() {
            "mode" => {
                check_mem_resize_mode(x370, at371)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x370)), at371, "not integer")?;
                refuse(below(x370, 1), at371, "below 1")?;
            }
            _ => {
                return at371.fail("unknown field");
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
    for (k372, x373) in v.as_object().into_iter().flatten() {
        let at374 = &At::Key(at, k372);
        match k372.as_str() {
            "document_digest" => {
                check_manifest_digest(x373, at374)?;
            }
            _ => {
                return at374.fail("unknown field");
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
    for (k375, x376) in v.as_object().into_iter().flatten() {
        let at377 = &At::Key(at, k375);
        match k375.as_str() {
            "code" => {
                refuse(!(x376.is_string()), at377, "not string")?;
                refuse(
                    !(matches!(x376.as_str(), Some("migration_failed"))),
                    at377,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x376, at377)?;
            }
            "message" => {
                refuse(!(x376.is_string()), at377, "not string")?;
            }
            "retryable" => {
                refuse(!(x376.is_boolean()), at377, "not boolean")?;
            }
            _ => {
                return at377.fail("unknown field");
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
    for (k378, x379) in v.as_object().into_iter().flatten() {
        let at380 = &At::Key(at, k378);
        match k378.as_str() {
            "caller" => {
                check_node_instance_key(x379, at380)?;
            }
            "reason" => {
                check_migration_reason(x379, at380)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x379, at380).is_ok())
                    + usize::from(x379.is_null());
                refuse(
                    matched != 1,
                    at380,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x379.is_string()), at380, "not string")?;
                refuse(
                    chars_above(x379, 4096),
                    at380,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at380.fail("unknown field");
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
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x382, at383)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x382, at383).is_ok()) + usize::from(x382.is_null());
                refuse(
                    matched != 1,
                    at383,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x382, at383).is_ok()) + usize::from(x382.is_null());
                refuse(
                    matched != 1,
                    at383,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x382, at383)?;
            }
            _ => {
                return at383.fail("unknown field");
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
    for (k384, x385) in v.as_object().into_iter().flatten() {
        let at386 = &At::Key(at, k384);
        match k384.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x385, at386).is_ok())
                    + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x385, at386).is_ok())
                    + usize::from(x385.is_null());
                refuse(
                    matched != 1,
                    at386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at386.fail("unknown field");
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
    for (k387, x388) in v.as_object().into_iter().flatten() {
        let at389 = &At::Key(at, k387);
        match k387.as_str() {
            "migration_id" => {
                check_operation_id(x388, at389)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x388, at389)?;
            }
            "status" => {
                check_operation_status(x388, at389)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x388, at389).is_ok())
                    + usize::from(x388.is_null());
                refuse(
                    matched != 1,
                    at389,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x388, at389).is_ok()) + usize::from(x388.is_null());
                refuse(
                    matched != 1,
                    at389,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x388, at389).is_ok()) + usize::from(x388.is_null());
                refuse(
                    matched != 1,
                    at389,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x388, at389).is_ok())
                    + usize::from(x388.is_null());
                refuse(
                    matched != 1,
                    at389,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x388, at389).is_ok())
                    + usize::from(x388.is_null());
                refuse(
                    matched != 1,
                    at389,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x388, at389).is_ok())
                    + usize::from(x388.is_null());
                refuse(
                    matched != 1,
                    at389,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x388)), at389, "not integer")?;
            }
            _ => {
                return at389.fail("unknown field");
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
            Some("pending" | "preparing" | "transferring" | "applied" | "closing" | "closed")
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
    for (k390, x391) in v.as_object().into_iter().flatten() {
        let at392 = &At::Key(at, k390);
        match k390.as_str() {
            "run_id" => {
                refuse(!(x391.is_string()), at392, "not string")?;
                refuse(!fits(&RE_4, x391), at392, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x391.is_string()), at392, "not string")?;
                refuse(!fits(&RE_4, x391), at392, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
                refuse(below(x391, 1), at392, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
                refuse(below(x391, 1), at392, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
                refuse(below(x391, 1), at392, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
                refuse(below(x391, 1), at392, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
                refuse(below(x391, 1), at392, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x391, at392)?;
            }
            "active_digest" => {
                check_manifest_digest(x391, at392)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x391)), at392, "not integer")?;
            }
            "failure" => {
                refuse(!(x391.is_string()), at392, "not string")?;
                refuse(
                    chars_above(x391, 4096),
                    at392,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at392.fail("unknown field");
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
    for (k393, x394) in v.as_object().into_iter().flatten() {
        let at395 = &At::Key(at, k393);
        match k393.as_str() {
            "egress_connect_v4" => {
                refuse(!(x394.is_boolean()), at395, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x394.is_boolean()), at395, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x394.is_boolean()), at395, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x394.is_array()), at395, "not array")?;
                refuse(!unique(x394), at395, "items repeat")?;
                for (i, x396) in x394.as_array().into_iter().flatten().enumerate() {
                    let at397 = &At::Index(at395, i);
                    refuse(!(x396.is_string()), at397, "not string")?;
                    refuse(
                        !(matches!(x396.as_str(), Some("ipv4" | "ipv6"))),
                        at397,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x394.is_boolean()), at395, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x394)), at395, "not integer")?;
                refuse(below(x394, 576), at395, "below 576")?;
                refuse(above(x394, 65535), at395, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x394)), at395, "not integer")?;
                refuse(below(x394, 1), at395, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x394)), at395, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x394)), at395, "not integer")?;
            }
            _ => {
                return at395.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k398, x399) in v.as_object().into_iter().flatten() {
        let at400 = &At::Key(at, k398);
        match k398.as_str() {
            "servers" => {
                refuse(!(x399.is_array()), at400, "not array")?;
                refuse(items_below(x399, 1), at400, "fewer than 1 items")?;
                refuse(items_above(x399, 3), at400, "more than 3 items")?;
                refuse(!unique(x399), at400, "items repeat")?;
                for (i, x401) in x399.as_array().into_iter().flatten().enumerate() {
                    let at402 = &At::Index(at400, i);
                    check_network_dns_server(x401, at402)?;
                }
            }
            _ => {
                return at400.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k403, x404) in v.as_object().into_iter().flatten() {
        let at405 = &At::Key(at, k403);
        match k403.as_str() {
            "address" => {
                refuse(!(x404.is_string()), at405, "not string")?;
                refuse(chars_below(x404, 2), at405, "shorter than 2 characters")?;
                refuse(chars_above(x404, 45), at405, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x404)), at405, "not integer")?;
                refuse(below(x404, 1), at405, "below 1")?;
                refuse(above(x404, 65535), at405, "above 65535")?;
            }
            _ => {
                return at405.fail("unknown field");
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
    for (k406, x407) in v.as_object().into_iter().flatten() {
        let at408 = &At::Key(at, k406);
        match k406.as_str() {
            "egress_mode" => {
                check_egress_mode(x407, at408)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
                refuse(below(x407, 1), at408, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x407, at408)?;
            }
            "policy" => {
                check_network_policy_selection(x407, at408)?;
            }
            "dns" => {
                check_network_dns(x407, at408)?;
            }
            _ => {
                return at408.fail("unknown field");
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
    for (k409, x410) in v.as_object().into_iter().flatten() {
        let at411 = &At::Key(at, k409);
        match k409.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x410, at411)?;
            }
            "rules" => {
                refuse(!(x410.is_array()), at411, "not array")?;
                refuse(items_below(x410, 1), at411, "fewer than 1 items")?;
                refuse(items_above(x410, 1024), at411, "more than 1024 items")?;
                for (i, x412) in x410.as_array().into_iter().flatten().enumerate() {
                    let at413 = &At::Index(at411, i);
                    check_network_policy_rule(x412, at413)?;
                }
            }
            _ => {
                return at411.fail("unknown field");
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
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x415)), at416, "not integer")?;
                refuse(below(x415, 0), at416, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x415, at416)?;
            }
            "restrictions" => {
                refuse(!(x415.is_array()), at416, "not array")?;
                refuse(items_above(x415, 16), at416, "more than 16 items")?;
                refuse(!unique(x415), at416, "items repeat")?;
                for (i, x417) in x415.as_array().into_iter().flatten().enumerate() {
                    let at418 = &At::Index(at416, i);
                    check_network_policy_pin(x417, at418)?;
                }
            }
            "grants" => {
                refuse(!(x415.is_array()), at416, "not array")?;
                refuse(items_above(x415, 16), at416, "more than 16 items")?;
                refuse(!unique(x415), at416, "items repeat")?;
                for (i, x419) in x415.as_array().into_iter().flatten().enumerate() {
                    let at420 = &At::Index(at416, i);
                    check_network_policy_pin(x419, at420)?;
                }
            }
            "inline_digest" => {
                refuse(!(x415.is_string()), at416, "not string")?;
                refuse(
                    !fits(&RE_3, x415),
                    at416,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at416.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k421, x422) in v.as_object().into_iter().flatten() {
        let at423 = &At::Key(at, k421);
        match k421.as_str() {
            "tenant_id" => {
                check_tenant_id(x422, at423)?;
            }
            "digest" => {
                check_manifest_digest(x422, at423)?;
            }
            _ => {
                return at423.fail("unknown field");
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
    for (k424, x425) in v.as_object().into_iter().flatten() {
        let at426 = &At::Key(at, k424);
        match k424.as_str() {
            "tenant_id" => {
                check_tenant_id(x425, at426)?;
            }
            "epoch" => {
                refuse(!(x425.is_string()), at426, "not string")?;
                refuse(!fits(&RE_4, x425), at426, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x425, at426)?;
            }
            "after" => {
                refuse(!(is_integer(x425)), at426, "not integer")?;
                refuse(below(x425, 0), at426, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x425)), at426, "not integer")?;
                refuse(below(x425, 0), at426, "below 0")?;
            }
            _ => {
                return at426.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k427, x428) in v.as_object().into_iter().flatten() {
        let at429 = &At::Key(at, k427);
        match k427.as_str() {
            "allow" => {
                check_network_policy_allow(x428, at429)?;
            }
            "deny" => {
                refuse(!(x428.is_array()), at429, "not array")?;
                refuse(items_above(x428, 1024), at429, "more than 1024 items")?;
                for (i, x430) in x428.as_array().into_iter().flatten().enumerate() {
                    let at431 = &At::Index(at429, i);
                    check_network_policy_rule(x430, at431)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x428, at429)?;
            }
            _ => {
                return at429.fail("unknown field");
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
    for (k432, x433) in v.as_object().into_iter().flatten() {
        let at434 = &At::Key(at, k432);
        match k432.as_str() {
            "tenant_id" => {
                check_tenant_id(x433, at434)?;
            }
            "reference" => {
                check_network_policy_reference(x433, at434)?;
            }
            "content_digest" => {
                refuse(!(x433.is_string()), at434, "not string")?;
                refuse(
                    !fits(&RE_3, x433),
                    at434,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x433, at434)?;
            }
            "revision" => {
                refuse(!(is_integer(x433)), at434, "not integer")?;
                refuse(below(x433, 1), at434, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x433.is_string()), at434, "not string")?;
                refuse(!fits(&RE_4, x433), at434, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at434.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_missing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k435, x436) in v.as_object().into_iter().flatten() {
        let at437 = &At::Key(at, k435);
        match k435.as_str() {
            "reference" => {
                check_network_policy_reference(x436, at437)?;
            }
            "reason" => {
                check_network_policy_missing_reason(x436, at437)?;
            }
            _ => {
                return at437.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_missing_reason(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("unknown" | "revoked"))),
        at,
        "not a value of the enumeration",
    )?;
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
    for (k438, x439) in v.as_object().into_iter().flatten() {
        let at440 = &At::Key(at, k438);
        match k438.as_str() {
            "reference" => {
                check_network_policy_reference(x439, at440)?;
            }
            "content_digest" => {
                refuse(!(x439.is_string()), at440, "not string")?;
                refuse(
                    !fits(&RE_3, x439),
                    at440,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at440.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "first" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 1), at443, "below 1")?;
                refuse(above(x442, 65535), at443, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 1), at443, "below 1")?;
                refuse(above(x442, 65535), at443, "above 65535")?;
            }
            _ => {
                return at443.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "metadata" => {
                check_network_policy_metadata(x445, at446)?;
            }
            "document" => {
                check_network_policy_document(x445, at446)?;
            }
            _ => {
                return at446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "policy_id" => {
                check_network_policy_id(x448, at449)?;
            }
            "version" => {
                check_network_policy_version(x448, at449)?;
            }
            _ => {
                return at449.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "domains" => {
                refuse(!(x451.is_array()), at452, "not array")?;
                refuse(items_below(x451, 1), at452, "fewer than 1 items")?;
                refuse(items_above(x451, 16384), at452, "more than 16384 items")?;
                for (i, x453) in x451.as_array().into_iter().flatten().enumerate() {
                    let at454 = &At::Index(at452, i);
                    refuse(!(x453.is_string()), at454, "not string")?;
                    refuse(chars_below(x453, 1), at454, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x453, 1024),
                        at454,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x451.is_array()), at452, "not array")?;
                refuse(items_below(x451, 1), at452, "fewer than 1 items")?;
                refuse(items_above(x451, 16384), at452, "more than 16384 items")?;
                for (i, x455) in x451.as_array().into_iter().flatten().enumerate() {
                    let at456 = &At::Index(at452, i);
                    refuse(!(x455.is_string()), at456, "not string")?;
                    refuse(chars_below(x455, 1), at456, "shorter than 1 characters")?;
                    refuse(chars_above(x455, 64), at456, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x451, at452)?;
            }
            "ports" => {
                refuse(!(x451.is_array()), at452, "not array")?;
                refuse(items_below(x451, 1), at452, "fewer than 1 items")?;
                refuse(items_above(x451, 1024), at452, "more than 1024 items")?;
                for (i, x457) in x451.as_array().into_iter().flatten().enumerate() {
                    let at458 = &At::Index(at452, i);
                    check_network_policy_port_range(x457, at458)?;
                }
            }
            _ => {
                return at452.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k459, x460) in v.as_object().into_iter().flatten() {
        let at461 = &At::Key(at, k459);
        match k459.as_str() {
            "restrictions" => {
                refuse(!(x460.is_array()), at461, "not array")?;
                refuse(items_above(x460, 16), at461, "more than 16 items")?;
                refuse(!unique(x460), at461, "items repeat")?;
                for (i, x462) in x460.as_array().into_iter().flatten().enumerate() {
                    let at463 = &At::Index(at461, i);
                    check_network_policy_reference(x462, at463)?;
                }
            }
            "grants" => {
                refuse(!(x460.is_array()), at461, "not array")?;
                refuse(items_above(x460, 16), at461, "more than 16 items")?;
                refuse(!unique(x460), at461, "items repeat")?;
                for (i, x464) in x460.as_array().into_iter().flatten().enumerate() {
                    let at465 = &At::Index(at461, i);
                    check_network_policy_reference(x464, at465)?;
                }
            }
            "inline" => {
                check_network_policy_document(x460, at461)?;
            }
            _ => {
                return at461.fail("unknown field");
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
    for (k466, x467) in v.as_object().into_iter().flatten() {
        let at468 = &At::Key(at, k466);
        match k466.as_str() {
            "tenant_id" => {
                check_tenant_id(x467, at468)?;
            }
            "cursor" => {
                check_network_policy_cursor(x467, at468)?;
            }
            "limit" => {
                refuse(!(is_integer(x467)), at468, "not integer")?;
                refuse(below(x467, 1), at468, "below 1")?;
                refuse(above(x467, 128), at468, "above 128")?;
            }
            "required" => {
                refuse(!(x467.is_array()), at468, "not array")?;
                refuse(items_above(x467, 16), at468, "more than 16 items")?;
                for (i, x469) in x467.as_array().into_iter().flatten().enumerate() {
                    let at470 = &At::Index(at468, i);
                    check_network_policy_reference(x469, at470)?;
                }
            }
            _ => {
                return at468.fail("unknown field");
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
    refuse(missing(v, "missing"), at, "missing field missing")?;
    for (k471, x472) in v.as_object().into_iter().flatten() {
        let at473 = &At::Key(at, k471);
        match k471.as_str() {
            "cursor" => {
                check_network_policy_cursor(x472, at473)?;
            }
            "has_more" => {
                refuse(!(x472.is_boolean()), at473, "not boolean")?;
            }
            "reset" => {
                refuse(!(x472.is_boolean()), at473, "not boolean")?;
            }
            "changes" => {
                refuse(!(x472.is_array()), at473, "not array")?;
                refuse(items_above(x472, 128), at473, "more than 128 items")?;
                for (i, x474) in x472.as_array().into_iter().flatten().enumerate() {
                    let at475 = &At::Index(at473, i);
                    check_network_policy_metadata(x474, at475)?;
                }
            }
            "required" => {
                refuse(!(x472.is_array()), at473, "not array")?;
                refuse(items_above(x472, 16), at473, "more than 16 items")?;
                for (i, x476) in x472.as_array().into_iter().flatten().enumerate() {
                    let at477 = &At::Index(at473, i);
                    check_network_policy_record(x476, at477)?;
                }
            }
            "missing" => {
                refuse(!(x472.is_array()), at473, "not array")?;
                refuse(items_above(x472, 16), at473, "more than 16 items")?;
                for (i, x478) in x472.as_array().into_iter().flatten().enumerate() {
                    let at479 = &At::Index(at473, i);
                    check_network_policy_missing(x478, at479)?;
                }
            }
            _ => {
                return at473.fail("unknown field");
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
    for (k480, x481) in v.as_object().into_iter().flatten() {
        let at482 = &At::Key(at, k480);
        match k480.as_str() {
            "instance" => {
                check_node_instance_key(x481, at482)?;
            }
            "probe" => {
                check_node_probe(x481, at482)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x481)), at482, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x481.is_string()), at482, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x481)), at482, "not integer")?;
                refuse(below(x481, 1), at482, "below 1")?;
            }
            _ => {
                return at482.fail("unknown field");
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
    for (k483, x484) in v.as_object().into_iter().flatten() {
        let at485 = &At::Key(at, k483);
        match k483.as_str() {
            "migration_id" => {
                check_operation_id(x484, at485)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x484, at485)?;
            }
            "tenancy" => {
                check_tenancy(x484, at485)?;
            }
            "held" => {
                check_held_artifact_descriptor(x484, at485)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 0), at485, "below 0")?;
            }
            _ => {
                return at485.fail("unknown field");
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
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "artifact_id" => {
                check_artifact_id(x487, at488)?;
            }
            "already_held" => {
                refuse(!(x487.is_boolean()), at488, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 0), at488, "below 0")?;
            }
            _ => {
                return at488.fail("unknown field");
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
    for (k489, x490) in v.as_object().into_iter().flatten() {
        let at491 = &At::Key(at, k489);
        match k489.as_str() {
            "migration_id" => {
                check_operation_id(x490, at491)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x490, at491)?;
            }
            "memory_chain" => {
                check_blob_digest(x490, at491)?;
            }
            "holders" => {
                refuse(!(x490.is_array()), at491, "not array")?;
                refuse(items_below(x490, 1), at491, "fewer than 1 items")?;
                refuse(items_above(x490, 16), at491, "more than 16 items")?;
                for (i, x492) in x490.as_array().into_iter().flatten().enumerate() {
                    let at493 = &At::Index(at491, i);
                    check_peer_holder(x492, at493)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x490)), at491, "not integer")?;
                refuse(below(x490, 0), at491, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x490, at491)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x490, at491)?;
            }
            _ => {
                return at491.fail("unknown field");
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
    for (k494, x495) in v.as_object().into_iter().flatten() {
        let at496 = &At::Key(at, k494);
        match k494.as_str() {
            "objects" => {
                refuse(!(is_integer(x495)), at496, "not integer")?;
                refuse(below(x495, 0), at496, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x495)), at496, "not integer")?;
                refuse(below(x495, 0), at496, "below 0")?;
            }
            "fetched_bytes" => {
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

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k497, x498) in v.as_object().into_iter().flatten() {
        let at499 = &At::Key(at, k497);
        match k497.as_str() {
            "tenant_id" => {
                check_tenant_id(x498, at499)?;
            }
            _ => {
                return at499.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k500, x501) in v.as_object().into_iter().flatten() {
        let at502 = &At::Key(at, k500);
        match k500.as_str() {
            "artifact_id" => {
                check_artifact_id(x501, at502)?;
            }
            "dropped" => {
                refuse(!(x501.is_boolean()), at502, "not boolean")?;
            }
            _ => {
                return at502.fail("unknown field");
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
    for (k503, x504) in v.as_object().into_iter().flatten() {
        let at505 = &At::Key(at, k503);
        match k503.as_str() {
            "kind" => {
                refuse(!(x504.is_string()), at505, "not string")?;
                refuse(
                    !(matches!(x504.as_str(), Some("boot_configured"))),
                    at505,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x504.is_string()), at505, "not string")?;
                refuse(chars_below(x504, 1), at505, "shorter than 1 characters")?;
                refuse(chars_above(x504, 256), at505, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x504, at505)?;
            }
            "mounts" => {
                refuse(!(x504.is_array()), at505, "not array")?;
                refuse(items_above(x504, 64), at505, "more than 64 items")?;
                for (i, x506) in x504.as_array().into_iter().flatten().enumerate() {
                    let at507 = &At::Index(at505, i);
                    check_node_mount_declaration(x506, at507)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x504, at505)?;
            }
            "toolkit_mounts" => {
                refuse(!(x504.is_array()), at505, "not array")?;
                refuse(items_above(x504, 8), at505, "more than 8 items")?;
                for (i, x508) in x504.as_array().into_iter().flatten().enumerate() {
                    let at509 = &At::Index(at505, i);
                    check_node_toolkit_mount(x508, at509)?;
                }
            }
            "export_path" => {
                refuse(!(x504.is_string()), at505, "not string")?;
                refuse(chars_below(x504, 2), at505, "shorter than 2 characters")?;
                refuse(
                    chars_above(x504, 4096),
                    at505,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x504, at505)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x504)), at505, "not integer")?;
                refuse(below(x504, 1), at505, "below 1")?;
                refuse(above(x504, 32), at505, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x504, at505)?;
            }
            _ => {
                return at505.fail("unknown field");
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
    for (k510, x511) in v.as_object().into_iter().flatten() {
        let at512 = &At::Key(at, k510);
        match k510.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x511)), at512, "not integer")?;
                refuse(below(x511, 0), at512, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x511)), at512, "not integer")?;
                refuse(below(x511, 0), at512, "below 0")?;
            }
            _ => {
                return at512.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k513, x514) in v.as_object().into_iter().flatten() {
        let at515 = &At::Key(at, k513);
        match k513.as_str() {
            "kind" => {
                refuse(!(x514.is_string()), at515, "not string")?;
                refuse(
                    !(matches!(x514.as_str(), Some("boot_registered"))),
                    at515,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x514, at515)?;
            }
            "application" => {
                check_template_start(x514, at515)?;
            }
            "mounts" => {
                refuse(!(x514.is_array()), at515, "not array")?;
                refuse(items_above(x514, 64), at515, "more than 64 items")?;
                for (i, x516) in x514.as_array().into_iter().flatten().enumerate() {
                    let at517 = &At::Index(at515, i);
                    check_node_mount_declaration(x516, at517)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x514, at515)?;
            }
            "toolkit_mounts" => {
                refuse(!(x514.is_array()), at515, "not array")?;
                refuse(items_above(x514, 8), at515, "more than 8 items")?;
                for (i, x518) in x514.as_array().into_iter().flatten().enumerate() {
                    let at519 = &At::Index(at515, i);
                    check_node_toolkit_mount(x518, at519)?;
                }
            }
            "export_path" => {
                refuse(!(x514.is_string()), at515, "not string")?;
                refuse(chars_below(x514, 2), at515, "shorter than 2 characters")?;
                refuse(
                    chars_above(x514, 4096),
                    at515,
                    "longer than 4096 characters",
                )?;
            }
            "warm" => {
                check_node_warm_spec(x514, at515)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x514)), at515, "not integer")?;
                refuse(below(x514, 1), at515, "below 1")?;
                refuse(above(x514, 32), at515, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x514, at515)?;
            }
            _ => {
                return at515.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k520, x521) in v.as_object().into_iter().flatten() {
        let at522 = &At::Key(at, k520);
        match k520.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x521, at522)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x521, at522).is_ok())
                    + usize::from(x521.is_null());
                refuse(
                    matched != 1,
                    at522,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at522.fail("unknown field");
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
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "instance_uid" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(!fits(&RE_4, x524), at525, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at525.fail("unknown field");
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
    for (k526, x527) in v.as_object().into_iter().flatten() {
        let at528 = &At::Key(at, k526);
        match k526.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x527, at528)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x527, at528).is_ok())
                    + usize::from(x527.is_null());
                refuse(
                    matched != 1,
                    at528,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x527, at528)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x527, at528).is_ok())
                    + usize::from(x527.is_null());
                refuse(
                    matched != 1,
                    at528,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x527, at528)?;
            }
            _ => {
                return at528.fail("unknown field");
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
    for (k529, x530) in v.as_object().into_iter().flatten() {
        let at531 = &At::Key(at, k529);
        match k529.as_str() {
            "restore_format" => {
                check_restore_format(x530, at531)?;
            }
            "cpu_template" => {
                refuse(!(x530.is_string()), at531, "not string")?;
                refuse(chars_below(x530, 1), at531, "shorter than 1 characters")?;
            }
            _ => {
                return at531.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k532, x533) in v.as_object().into_iter().flatten() {
        let at534 = &At::Key(at, k532);
        match k532.as_str() {
            "mode" => {
                check_condemnation_mode(x533, at534)?;
            }
            "candidates" => {
                refuse(!(x533.is_array()), at534, "not array")?;
                refuse(items_above(x533, 50000), at534, "more than 50000 items")?;
                for (i, x535) in x533.as_array().into_iter().flatten().enumerate() {
                    let at536 = &At::Index(at534, i);
                    check_condemned_object(x535, at536)?;
                }
            }
            _ => {
                return at534.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k537, x538) in v.as_object().into_iter().flatten() {
        let at539 = &At::Key(at, k537);
        match k537.as_str() {
            "instance" => {
                check_node_instance_key(x538, at539)?;
            }
            "claimed" => {
                refuse(!(x538.is_array()), at539, "not array")?;
                refuse(!unique(x538), at539, "items repeat")?;
                for (i, x540) in x538.as_array().into_iter().flatten().enumerate() {
                    let at541 = &At::Index(at539, i);
                    check_origin_object_key(x540, at541)?;
                }
            }
            _ => {
                return at539.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k542, x543) in v.as_object().into_iter().flatten() {
        let at544 = &At::Key(at, k542);
        match k542.as_str() {
            "instance" => {
                check_node_instance_key(x543, at544)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x543)), at544, "not integer")?;
            }
            _ => {
                return at544.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k545, x546) in v.as_object().into_iter().flatten() {
        let at547 = &At::Key(at, k545);
        match k545.as_str() {
            "instances" => {
                refuse(!(x546.is_array()), at547, "not array")?;
                refuse(items_above(x546, 1024), at547, "more than 1024 items")?;
                for (i, x548) in x546.as_array().into_iter().flatten().enumerate() {
                    let at549 = &At::Index(at547, i);
                    check_node_instance_key(x548, at549)?;
                }
            }
            _ => {
                return at547.fail("unknown field");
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
    for (k550, x551) in v.as_object().into_iter().flatten() {
        let at552 = &At::Key(at, k550);
        match k550.as_str() {
            "instance" => {
                check_node_instance_key(x551, at552)?;
            }
            "admitted" => {
                refuse(!(x551.is_boolean()), at552, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x551)), at552, "not integer")?;
            }
            _ => {
                return at552.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k553, x554) in v.as_object().into_iter().flatten() {
        let at555 = &At::Key(at, k553);
        match k553.as_str() {
            "contacts" => {
                refuse(!(x554.is_array()), at555, "not array")?;
                for (i, x556) in x554.as_array().into_iter().flatten().enumerate() {
                    let at557 = &At::Index(at555, i);
                    check_node_contact_state(x556, at557)?;
                }
            }
            _ => {
                return at555.fail("unknown field");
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
    for (k558, x559) in v.as_object().into_iter().flatten() {
        let at560 = &At::Key(at, k558);
        match k558.as_str() {
            "cell_id" => {
                refuse(!(x559.is_string()), at560, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x559)), at560, "not integer")?;
                refuse(below(x559, 1), at560, "below 1")?;
            }
            "contacts" => {
                refuse(!(x559.is_array()), at560, "not array")?;
                refuse(items_above(x559, 1024), at560, "more than 1024 items")?;
                for (i, x561) in x559.as_array().into_iter().flatten().enumerate() {
                    let at562 = &At::Index(at560, i);
                    check_node_contact(x561, at562)?;
                }
            }
            _ => {
                return at560.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k563, x564) in v.as_object().into_iter().flatten() {
        let at565 = &At::Key(at, k563);
        match k563.as_str() {
            "not_admitted" => {
                refuse(!(x564.is_array()), at565, "not array")?;
                for (i, x566) in x564.as_array().into_iter().flatten().enumerate() {
                    let at567 = &At::Index(at565, i);
                    check_node_instance_key(x566, at567)?;
                }
            }
            _ => {
                return at565.fail("unknown field");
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
    for (k568, x569) in v.as_object().into_iter().flatten() {
        let at570 = &At::Key(at, k568);
        match k568.as_str() {
            "vendor" => {
                refuse(!(x569.is_string()), at570, "not string")?;
            }
            "family" => {
                refuse(!(x569.is_string()), at570, "not string")?;
            }
            "model" => {
                refuse(!(x569.is_string()), at570, "not string")?;
            }
            "meltdown" => {
                refuse(!(x569.is_string()), at570, "not string")?;
                refuse(chars_below(x569, 1), at570, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x569.is_string()), at570, "not string")?;
                refuse(chars_below(x569, 1), at570, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x569.is_array()), at570, "not array")?;
                refuse(items_above(x569, 32), at570, "more than 32 items")?;
                refuse(!unique(x569), at570, "items repeat")?;
                for (i, x571) in x569.as_array().into_iter().flatten().enumerate() {
                    let at572 = &At::Index(at570, i);
                    refuse(!(x571.is_string()), at572, "not string")?;
                    refuse(chars_below(x571, 1), at572, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at570.fail("unknown field");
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
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "request_id" => {
                refuse(!(x574.is_string()), at575, "not string")?;
                refuse(!fits(&RE_4, x574), at575, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x574, at575)?;
            }
            "resources" => {
                check_resource_request(x574, at575)?;
            }
            "workload" => {
                check_node_workload(x574, at575)?;
            }
            "not_after" => {
                refuse(!(is_integer(x574)), at575, "not integer")?;
                refuse(below(x574, 0), at575, "below 0")?;
            }
            _ => {
                return at575.fail("unknown field");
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
    for (k576, x577) in v.as_object().into_iter().flatten() {
        let at578 = &At::Key(at, k576);
        match k576.as_str() {
            "outcome" => {
                check_node_create_outcome(x577, at578)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x577, at578).is_ok())
                    + usize::from(x577.is_null());
                refuse(
                    matched != 1,
                    at578,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x577, at578).is_ok())
                    + usize::from(x577.is_null());
                refuse(
                    matched != 1,
                    at578,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x577, at578).is_ok())
                    + usize::from(x577.is_null());
                refuse(
                    matched != 1,
                    at578,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x577, at578).is_ok())
                    + usize::from(x577.is_null());
                refuse(
                    matched != 1,
                    at578,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x577, at578).is_ok())
                    + usize::from(x577.is_null());
                refuse(
                    matched != 1,
                    at578,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at578.fail("unknown field");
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
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x580)), at581, "not integer")?;
                refuse(below(x580, 0), at581, "below 0")?;
            }
            _ => {
                return at581.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x583, at584)?;
            }
            _ => {
                return at584.fail("unknown field");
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
    for (k585, x586) in v.as_object().into_iter().flatten() {
        let at587 = &At::Key(at, k585);
        match k585.as_str() {
            "instance_uid" => {
                refuse(!(x586.is_string()), at587, "not string")?;
                refuse(!fits(&RE_4, x586), at587, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x586, at587)?;
            }
            "execution_id" => {
                check_execution_id(x586, at587)?;
            }
            _ => {
                return at587.fail("unknown field");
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
    for (k588, x589) in v.as_object().into_iter().flatten() {
        let at590 = &At::Key(at, k588);
        match k588.as_str() {
            "egress_mode" => {
                check_egress_mode(x589, at590)?;
            }
            "policy_digest" => {
                refuse(!(x589.is_string()), at590, "not string")?;
                refuse(
                    !fits(&RE_3, x589),
                    at590,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x589.is_array()), at590, "not array")?;
                refuse(!unique(x589), at590, "items repeat")?;
                for (i, x591) in x589.as_array().into_iter().flatten().enumerate() {
                    let at592 = &At::Index(at590, i);
                    check_node_network_requirement(x591, at592)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x589)), at590, "not integer")?;
                refuse(below(x589, 1), at590, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x589, at590)?;
            }
            "policy" => {
                check_network_policy_binding(x589, at590)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x589)), at590, "not integer")?;
                refuse(below(x589, 1), at590, "below 1")?;
            }
            "dns" => {
                check_network_dns(x589, at590)?;
            }
            _ => {
                return at590.fail("unknown field");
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
    for (k593, x594) in v.as_object().into_iter().flatten() {
        let at595 = &At::Key(at, k593);
        match k593.as_str() {
            "toolkit" => {
                check_artifact_id(x594, at595)?;
            }
            "name" => {
                refuse(!(x594.is_string()), at595, "not string")?;
                refuse(
                    !fits(&RE_10, x594),
                    at595,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x594, at595)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
                refuse(below(x594, 1), at595, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
                refuse(below(x594, 0), at595, "below 0")?;
                refuse(above(x594, 23), at595, "above 23")?;
            }
            "copy" => {
                refuse(!(x594.is_string()), at595, "not string")?;
                refuse(!fits(&RE_4, x594), at595, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at595.fail("unknown field");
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
    for (k596, x597) in v.as_object().into_iter().flatten() {
        let at598 = &At::Key(at, k596);
        match k596.as_str() {
            "tenant_id" => {
                check_tenant_id(x597, at598)?;
            }
            "toolkit" => {
                check_artifact_id(x597, at598)?;
            }
            "name" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(
                    !fits(&RE_10, x597),
                    at598,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x597, at598)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x597)), at598, "not integer")?;
                refuse(below(x597, 1), at598, "below 1")?;
            }
            "copy" => {
                refuse(!(x597.is_string()), at598, "not string")?;
                refuse(!fits(&RE_4, x597), at598, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at598.fail("unknown field");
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
    for (k599, x600) in v.as_object().into_iter().flatten() {
        let at601 = &At::Key(at, k599);
        match k599.as_str() {
            "mutation" => {
                check_node_mutation_request(x600, at601)?;
            }
            "artifact_id" => {
                check_artifact_id(x600, at601)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
                refuse(above(x600, 16), at601, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x600, at601)?;
            }
            "memory_compression" => {
                check_memory_compression(x600, at601)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 100), at601, "below 100")?;
                refuse(above(x600, 600000), at601, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x600.is_boolean()), at601, "not boolean")?;
            }
            _ => {
                return at601.fail("unknown field");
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
    for (k602, x603) in v.as_object().into_iter().flatten() {
        let at604 = &At::Key(at, k602);
        match k602.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x603, at604)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x603, at604)?;
            }
            "execution_id" => {
                check_execution_id(x603, at604)?;
            }
            "continuation" => {
                check_parent_continuation(x603, at604)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x603, at604)?;
            }
            _ => {
                return at604.fail("unknown field");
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
    for (k605, x606) in v.as_object().into_iter().flatten() {
        let at607 = &At::Key(at, k605);
        match k605.as_str() {
            "instance" => {
                check_node_instance_key(x606, at607)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x606, at607).is_ok())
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
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "migration_id" => {
                check_operation_id(x609, at610)?;
            }
            "template_ref" => {
                refuse(!(x609.is_string()), at610, "not string")?;
                refuse(chars_below(x609, 1), at610, "shorter than 1 characters")?;
                refuse(chars_above(x609, 256), at610, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x609, at610)?;
            }
            "egress_mode" => {
                check_egress_mode(x609, at610)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 1), at610, "below 1")?;
                refuse(above(x609, 86400), at610, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x609.is_object()), at610, "not object")?;
                for (k611, x612) in x609.as_object().into_iter().flatten() {
                    let at613 = &At::Key(at610, k611);
                    refuse(!(is_integer(x612)), at613, "not integer")?;
                    refuse(below(x612, 1), at613, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x609.is_array()), at610, "not array")?;
                refuse(items_above(x609, 24), at610, "more than 24 items")?;
                for (i, x614) in x609.as_array().into_iter().flatten().enumerate() {
                    let at615 = &At::Index(at610, i);
                    check_pushed_toolkit(x614, at615)?;
                }
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k616, x617) in v.as_object().into_iter().flatten() {
        let at618 = &At::Key(at, k616);
        match k616.as_str() {
            "migration_id" => {
                check_operation_id(x617, at618)?;
            }
            "held_before" => {
                refuse(!(x617.is_boolean()), at618, "not boolean")?;
            }
            _ => {
                return at618.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k619, x620) in v.as_object().into_iter().flatten() {
        let at621 = &At::Key(at, k619);
        match k619.as_str() {
            "migration_id" => {
                check_operation_id(x620, at621)?;
            }
            _ => {
                return at621.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k622, x623) in v.as_object().into_iter().flatten() {
        let at624 = &At::Key(at, k622);
        match k622.as_str() {
            "released" => {
                refuse(!(x623.is_boolean()), at624, "not boolean")?;
            }
            _ => {
                return at624.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k625, x626) in v.as_object().into_iter().flatten() {
        let at627 = &At::Key(at, k625);
        match k625.as_str() {
            "node_id" => {
                check_node_id(x626, at627)?;
            }
            "instance_uid" => {
                check_instance_uid(x626, at627)?;
            }
            _ => {
                return at627.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k628, x629) in v.as_object().into_iter().flatten() {
        let at630 = &At::Key(at, k628);
        match k628.as_str() {
            "mutation" => {
                check_node_mutation_request(x629, at630)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x629, at630).is_ok())
                    + usize::from(x629.is_null());
                refuse(
                    matched != 1,
                    at630,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at630.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k631, x632) in v.as_object().into_iter().flatten() {
        let at633 = &At::Key(at, k631);
        match k631.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x632, at633)?;
            }
            "capture" => {
                check_node_live_fs_capture(x632, at633)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x632)), at633, "not integer")?;
                refuse(below(x632, 1), at633, "below 1")?;
                refuse(above(x632, 600000), at633, "above 600000")?;
            }
            _ => {
                return at633.fail("unknown field");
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
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "request_id" => {
                refuse(!(x635.is_string()), at636, "not string")?;
                refuse(!fits(&RE_4, x635), at636, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x635, at636)?;
            }
            "operation_id" => {
                check_operation_id(x635, at636)?;
            }
            "operation_digest" => {
                check_manifest_digest(x635, at636)?;
            }
            "slot" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 0), at636, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x635, at636)?;
            }
            "tenant_id" => {
                check_tenant_id(x635, at636)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x635, at636)?;
            }
            "virt" => {
                check_tenant_virt(x635, at636)?;
            }
            "resources" => {
                check_resource_request(x635, at636)?;
            }
            "class" => {
                check_sandbox_class(x635, at636)?;
            }
            "limits" => {
                check_sandbox_limits(x635, at636)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x635, at636)?;
            }
            "network" => {
                check_node_network_input(x635, at636)?;
            }
            "labels" => {
                refuse(!(x635.is_object()), at636, "not object")?;
                for (k637, x638) in x635.as_object().into_iter().flatten() {
                    let at639 = &At::Key(at636, k637);
                    refuse(!(x638.is_string()), at639, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x635, at636)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x635, at636)?;
            }
            "archive_target" => {
                check_archive_target(x635, at636)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 0), at636, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x635, at636)?;
            }
            _ => {
                return at636.fail("unknown field");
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
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x641, at642)?;
            }
            "slot" => {
                refuse(!(is_integer(x641)), at642, "not integer")?;
                refuse(below(x641, 0), at642, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at642.fail("unknown field");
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
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x644, at645)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 2), at645, "below 2")?;
                refuse(above(x644, 1048576), at645, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x644.is_boolean()), at645, "not boolean")?;
            }
            _ => {
                return at645.fail("unknown field");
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
    for (k646, x647) in v.as_object().into_iter().flatten() {
        let at648 = &At::Key(at, k646);
        match k646.as_str() {
            "name" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_above(x647, 32), at648, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x647),
                    at648,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x647.is_string()), at648, "not string")?;
                refuse(chars_below(x647, 2), at648, "shorter than 2 characters")?;
                refuse(
                    chars_above(x647, 4096),
                    at648,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x647, at648)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x647, at648)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x647, at648)?;
            }
            "cache" => {
                refuse(!(x647.is_boolean()), at648, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x647)), at648, "not integer")?;
                refuse(below(x647, 1), at648, "below 1")?;
                refuse(above(x647, 3600), at648, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x647, at648)?;
            }
            _ => {
                return at648.fail("unknown field");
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
    for (k649, x650) in v.as_object().into_iter().flatten() {
        let at651 = &At::Key(at, k649);
        match k649.as_str() {
            "dax" => {
                check_node_mount_dax(x650, at651)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x650, at651)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x650)), at651, "not integer")?;
                refuse(below(x650, 1), at651, "below 1")?;
                refuse(above(x650, 64), at651, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x650)), at651, "not integer")?;
                refuse(below(x650, 1), at651, "below 1")?;
                refuse(above(x650, 32768), at651, "above 32768")?;
            }
            _ => {
                return at651.fail("unknown field");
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
    for (k652, x653) in v.as_object().into_iter().flatten() {
        let at654 = &At::Key(at, k652);
        match k652.as_str() {
            "kind" => {
                check_node_mount_source_kind(x653, at654)?;
            }
            "path" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(chars_below(x653, 1), at654, "shorter than 1 characters")?;
                refuse(
                    chars_above(x653, 4096),
                    at654,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(chars_below(x653, 1), at654, "shorter than 1 characters")?;
                refuse(chars_above(x653, 107), at654, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(chars_below(x653, 1), at654, "shorter than 1 characters")?;
                refuse(chars_above(x653, 512), at654, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(chars_above(x653, 64), at654, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x653),
                    at654,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(chars_below(x653, 1), at654, "shorter than 1 characters")?;
                refuse(chars_above(x653, 256), at654, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x653.is_object()), at654, "not object")?;
                for (k655, x656) in x653.as_object().into_iter().flatten() {
                    let at657 = &At::Key(at654, k655);
                    refuse(!(x656.is_string()), at657, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x653)), at654, "not integer")?;
                refuse(below(x653, 1), at654, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x653, at654)?;
            }
            "owner" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(
                    !fits(&RE_14, x653),
                    at654,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x653)), at654, "not integer")?;
                refuse(below(x653, 0), at654, "below 0")?;
                refuse(above(x653, 4095), at654, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x653, at654)?;
            }
            "subpath" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(chars_below(x653, 1), at654, "shorter than 1 characters")?;
                refuse(chars_above(x653, 512), at654, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x653.is_string()), at654, "not string")?;
                refuse(
                    !fits(&RE_9, x653),
                    at654,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at654.fail("unknown field");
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
    for (k658, x659) in v.as_object().into_iter().flatten() {
        let at660 = &At::Key(at, k658);
        match k658.as_str() {
            "request_id" => {
                refuse(!(x659.is_string()), at660, "not string")?;
                refuse(!fits(&RE_4, x659), at660, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x659, at660)?;
            }
            "operation_digest" => {
                check_manifest_digest(x659, at660)?;
            }
            "tenant_id" => {
                check_tenant_id(x659, at660)?;
            }
            _ => {
                return at660.fail("unknown field");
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
    for (k661, x662) in v.as_object().into_iter().flatten() {
        let at663 = &At::Key(at, k661);
        match k661.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x662)), at663, "not integer")?;
                refuse(below(x662, 0), at663, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x662, at663)?;
            }
            _ => {
                return at663.fail("unknown field");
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
    for (k664, x665) in v.as_object().into_iter().flatten() {
        let at666 = &At::Key(at, k664);
        match k664.as_str() {
            "egress_mode" => {
                check_egress_mode(x665, at666)?;
            }
            "required_capabilities" => {
                refuse(!(x665.is_array()), at666, "not array")?;
                refuse(!unique(x665), at666, "items repeat")?;
                for (i, x667) in x665.as_array().into_iter().flatten().enumerate() {
                    let at668 = &At::Index(at666, i);
                    check_node_network_requirement(x667, at668)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x665)), at666, "not integer")?;
                refuse(below(x665, 1), at666, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x665, at666)?;
            }
            "policy" => {
                check_network_policy_binding(x665, at666)?;
            }
            "inline" => {
                check_network_policy_document(x665, at666)?;
            }
            "dns" => {
                check_network_dns(x665, at666)?;
            }
            _ => {
                return at666.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k669, x670) in v.as_object().into_iter().flatten() {
        let at671 = &At::Key(at, k669);
        match k669.as_str() {
            "tenant_id" => {
                check_tenant_id(x670, at671)?;
            }
            "required" => {
                refuse(!(x670.is_array()), at671, "not array")?;
                refuse(items_above(x670, 16), at671, "more than 16 items")?;
                refuse(!unique(x670), at671, "items repeat")?;
                for (i, x672) in x670.as_array().into_iter().flatten().enumerate() {
                    let at673 = &At::Index(at671, i);
                    check_network_policy_reference(x672, at673)?;
                }
            }
            _ => {
                return at671.fail("unknown field");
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
    for (k674, x675) in v.as_object().into_iter().flatten() {
        let at676 = &At::Key(at, k674);
        match k674.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x675, at676)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x675)), at676, "not integer")?;
                refuse(below(x675, 0), at676, "below 0")?;
            }
            "revoked" => {
                refuse(!(x675.is_boolean()), at676, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x675, at676)?;
            }
            _ => {
                return at676.fail("unknown field");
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
    for (k677, x678) in v.as_object().into_iter().flatten() {
        let at679 = &At::Key(at, k677);
        match k677.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x678)), at679, "not integer")?;
                refuse(below(x678, 1), at679, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x678, at679)?;
            }
            "created_at" => {
                refuse(!(is_integer(x678)), at679, "not integer")?;
            }
            _ => {
                return at679.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k680, x681) in v.as_object().into_iter().flatten() {
        let at682 = &At::Key(at, k680);
        match k680.as_str() {
            "notices" => {
                refuse(!(x681.is_array()), at682, "not array")?;
                refuse(items_below(x681, 1), at682, "fewer than 1 items")?;
                refuse(items_above(x681, 1024), at682, "more than 1024 items")?;
                for (i, x683) in x681.as_array().into_iter().flatten().enumerate() {
                    let at684 = &At::Index(at682, i);
                    check_node_notice_request(x683, at684)?;
                }
            }
            _ => {
                return at682.fail("unknown field");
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
    for (k685, x686) in v.as_object().into_iter().flatten() {
        let at687 = &At::Key(at, k685);
        match k685.as_str() {
            "notices" => {
                refuse(!(x686.is_array()), at687, "not array")?;
                for (i, x688) in x686.as_array().into_iter().flatten().enumerate() {
                    let at689 = &At::Index(at687, i);
                    check_node_notice(x688, at689)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x686) || x686.is_null()),
                    at687,
                    "not integer or null",
                )?;
                refuse(below(x686, 0), at687, "below 0")?;
            }
            _ => {
                return at687.fail("unknown field");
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
    for (k690, x691) in v.as_object().into_iter().flatten() {
        let at692 = &At::Key(at, k690);
        match k690.as_str() {
            "kind" => {
                check_node_notice_kind(x691, at692)?;
            }
            "subject" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(chars_below(x691, 1), at692, "shorter than 1 characters")?;
                refuse(chars_above(x691, 128), at692, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x691, at692)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x691, at692).is_ok())
                    + usize::from(x691.is_null());
                refuse(
                    matched != 1,
                    at692,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x691, at692)?;
            }
            _ => {
                return at692.fail("unknown field");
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
    for (k693, x694) in v.as_object().into_iter().flatten() {
        let at695 = &At::Key(at, k693);
        match k693.as_str() {
            "name" => {
                check_node_image_digest(x694, at695)?;
            }
            "copy" => {
                check_copy_id(x694, at695)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 1), at695, "below 1")?;
            }
            _ => {
                return at695.fail("unknown field");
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
    for (k696, x697) in v.as_object().into_iter().flatten() {
        let at698 = &At::Key(at, k696);
        match k696.as_str() {
            "origin" => {
                check_origin_id(x697, at698)?;
            }
            "objects" => {
                refuse(!(x697.is_array()), at698, "not array")?;
                refuse(items_below(x697, 1), at698, "fewer than 1 items")?;
                refuse(items_above(x697, 64), at698, "more than 64 items")?;
                for (i, x699) in x697.as_array().into_iter().flatten().enumerate() {
                    let at700 = &At::Index(at698, i);
                    check_node_object_copy(x699, at700)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x697)), at698, "not integer")?;
            }
            _ => {
                return at698.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k701, x702) in v.as_object().into_iter().flatten() {
        let at703 = &At::Key(at, k701);
        match k701.as_str() {
            "verified" => {
                refuse(!(x702.is_array()), at703, "not array")?;
                refuse(items_above(x702, 64), at703, "more than 64 items")?;
                for (i, x704) in x702.as_array().into_iter().flatten().enumerate() {
                    let at705 = &At::Index(at703, i);
                    check_node_image_digest(x704, at705)?;
                }
            }
            _ => {
                return at703.fail("unknown field");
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
    for (k706, x707) in v.as_object().into_iter().flatten() {
        let at708 = &At::Key(at, k706);
        match k706.as_str() {
            "operation_id" => {
                check_operation_id(x707, at708)?;
            }
            "disposition_url" => {
                refuse(!(x707.is_string()), at708, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x707, at708)?;
            }
            _ => {
                return at708.fail("unknown field");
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
    for (k709, x710) in v.as_object().into_iter().flatten() {
        let at711 = &At::Key(at, k709);
        match k709.as_str() {
            "operation_id" => {
                check_operation_id(x710, at711)?;
            }
            "disposition" => {
                check_disposition(x710, at711)?;
            }
            "phase" => {
                check_node_operation_phase(x710, at711)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x710, at711).is_ok())
                    + usize::from(x710.is_null());
                refuse(
                    matched != 1,
                    at711,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x710, at711).is_ok())
                    + usize::from(x710.is_null());
                refuse(
                    matched != 1,
                    at711,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x710, at711).is_ok())
                    + usize::from(x710.is_null());
                refuse(
                    matched != 1,
                    at711,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x710, at711).is_ok())
                    + usize::from(x710.is_null());
                refuse(
                    matched != 1,
                    at711,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x710, at711).is_ok())
                    + usize::from(x710.is_null());
                refuse(
                    matched != 1,
                    at711,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x710, at711).is_ok())
                    + usize::from(x710.is_null());
                refuse(
                    matched != 1,
                    at711,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x710)), at711, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x710, at711).is_ok())
                    + usize::from(x710.is_null());
                refuse(
                    matched != 1,
                    at711,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at711.fail("unknown field");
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
    for (k712, x713) in v.as_object().into_iter().flatten() {
        let at714 = &At::Key(at, k712);
        match k712.as_str() {
            "mutation" => {
                check_node_mutation_request(x713, at714)?;
            }
            "kind" => {
                check_pause_kind(x713, at714)?;
            }
            "retention" => {
                check_pause_retention(x713, at714)?;
            }
            "reuse" => {
                check_snapshot_reuse(x713, at714)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x713)), at714, "not integer")?;
                refuse(below(x713, 1), at714, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x713, at714)?;
            }
            "memory_compression" => {
                check_memory_compression(x713, at714)?;
            }
            "handoff" => {
                check_handoff_plan(x713, at714)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x713)), at714, "not integer")?;
                refuse(below(x713, 100), at714, "below 100")?;
                refuse(above(x713, 600000), at714, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x713.is_boolean()), at714, "not boolean")?;
            }
            _ => {
                return at714.fail("unknown field");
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
    for (k715, x716) in v.as_object().into_iter().flatten() {
        let at717 = &At::Key(at, k715);
        match k715.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x716, at717)?;
            }
            "source_execution_id" => {
                check_execution_id(x716, at717)?;
            }
            "tenancy" => {
                check_tenancy(x716, at717)?;
            }
            "state" => {
                refuse(!(x716.is_string()), at717, "not string")?;
                refuse(
                    !(matches!(x716.as_str(), Some("paused_local_ready"))),
                    at717,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x716, at717)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x716, at717)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x716)), at717, "not integer")?;
            }
            _ => {
                return at717.fail("unknown field");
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
    for (k718, x719) in v.as_object().into_iter().flatten() {
        let at720 = &At::Key(at, k718);
        match k718.as_str() {
            "endpoint_id" => {
                refuse(!(x719.is_string()), at720, "not string")?;
                refuse(!fits(&RE_1, x719), at720, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x719.is_array()), at720, "not array")?;
                refuse(items_above(x719, 32), at720, "more than 32 items")?;
                for (i, x721) in x719.as_array().into_iter().flatten().enumerate() {
                    let at722 = &At::Index(at720, i);
                    refuse(!(x721.is_string()), at722, "not string")?;
                    refuse(chars_below(x721, 1), at722, "shorter than 1 characters")?;
                    refuse(chars_above(x721, 256), at722, "longer than 256 characters")?;
                }
            }
            _ => {
                return at720.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k723, x724) in v.as_object().into_iter().flatten() {
        let at725 = &At::Key(at, k723);
        match k723.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x724)), at725, "not integer")?;
            }
            "outcome" => {
                refuse(!(x724.is_string()), at725, "not string")?;
                refuse(
                    !(matches!(x724.as_str(), Some("unreachable"))),
                    at725,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at725.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k726, x727) in v.as_object().into_iter().flatten() {
        let at728 = &At::Key(at, k726);
        match k726.as_str() {
            "class" => {
                check_node_publication_failure_class(x727, at728)?;
            }
            "reason" => {
                refuse(!(x727.is_string()), at728, "not string")?;
            }
            _ => {
                return at728.fail("unknown field");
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
    for (k729, x730) in v.as_object().into_iter().flatten() {
        let at731 = &At::Key(at, k729);
        match k729.as_str() {
            "operation_id" => {
                check_operation_id(x730, at731)?;
            }
            "fence" => {
                refuse(!(is_integer(x730)), at731, "not integer")?;
                refuse(below(x730, 0), at731, "below 0")?;
            }
            "stale" => {
                refuse(!(x730.is_array()), at731, "not array")?;
                refuse(items_above(x730, 4096), at731, "more than 4096 items")?;
                for (i, x732) in x730.as_array().into_iter().flatten().enumerate() {
                    let at733 = &At::Index(at731, i);
                    check_origin_object_name(x732, at733)?;
                }
            }
            "ready" => {
                refuse(!(x730.is_boolean()), at731, "not boolean")?;
            }
            _ => {
                return at731.fail("unknown field");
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
    for (k734, x735) in v.as_object().into_iter().flatten() {
        let at736 = &At::Key(at, k734);
        match k734.as_str() {
            "artifact_id" => {
                check_artifact_id(x735, at736)?;
            }
            "operation_id" => {
                check_operation_id(x735, at736)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x735, at736).is_ok())
                    + usize::from(x735.is_null());
                refuse(
                    matched != 1,
                    at736,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x735, at736).is_ok())
                    + usize::from(x735.is_null());
                refuse(
                    matched != 1,
                    at736,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x735)), at736, "not integer")?;
                refuse(below(x735, 0), at736, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x735, at736)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x735) || x735.is_null()),
                    at736,
                    "not integer or null",
                )?;
                refuse(below(x735, 1), at736, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x735) || x735.is_null()),
                    at736,
                    "not integer or null",
                )?;
                refuse(below(x735, 1), at736, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x735) || x735.is_null()),
                    at736,
                    "not integer or null",
                )?;
                refuse(below(x735, 1), at736, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x735.is_string() || x735.is_null()),
                    at736,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x735, at736).is_ok())
                    + usize::from(x735.is_null());
                refuse(
                    matched != 1,
                    at736,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x735, at736).is_ok())
                    + usize::from(x735.is_null());
                refuse(
                    matched != 1,
                    at736,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x735.is_array()), at736, "not array")?;
                refuse(items_above(x735, 4096), at736, "more than 4096 items")?;
                for (i, x737) in x735.as_array().into_iter().flatten().enumerate() {
                    let at738 = &At::Index(at736, i);
                    check_object_copy_ref(x737, at738)?;
                }
            }
            "object_digests" => {
                refuse(!(x735.is_array()), at736, "not array")?;
                refuse(!unique(x735), at736, "items repeat")?;
                for (i, x739) in x735.as_array().into_iter().flatten().enumerate() {
                    let at740 = &At::Index(at736, i);
                    check_origin_object_name(x739, at740)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x735) || x735.is_null()),
                    at736,
                    "not integer or null",
                )?;
                refuse(below(x735, 1), at736, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x735, at736).is_ok())
                    + usize::from(x735.is_null());
                refuse(
                    matched != 1,
                    at736,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x735, at736)?;
            }
            _ => {
                return at736.fail("unknown field");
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
    for (k741, x742) in v.as_object().into_iter().flatten() {
        let at743 = &At::Key(at, k741);
        match k741.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x742, at743)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x742, at743)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x742, at743)?;
            }
            "start" => {
                check_template_start(x742, at743)?;
            }
            "memory_compression" => {
                check_memory_compression(x742, at743)?;
            }
            "tools" => {
                check_template_tools(x742, at743)?;
            }
            _ => {
                return at743.fail("unknown field");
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
    for (k744, x745) in v.as_object().into_iter().flatten() {
        let at746 = &At::Key(at, k744);
        match k744.as_str() {
            "instance" => {
                check_node_instance_key(x745, at746)?;
            }
            "node_tag" => {
                check_node_tag(x745, at746)?;
            }
            "control_address" => {
                refuse(!(x745.is_string()), at746, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x745.is_string()), at746, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x745, at746).is_ok())
                    + usize::from(x745.is_null());
                refuse(
                    matched != 1,
                    at746,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x745.is_boolean()), at746, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x745)), at746, "not integer")?;
                refuse(below(x745, 1), at746, "below 1")?;
                refuse(above(x745, 300), at746, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x745)), at746, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x745, at746)?;
            }
            "capabilities" => {
                refuse(!(x745.is_array()), at746, "not array")?;
                refuse(!unique(x745), at746, "items repeat")?;
                for (i, x747) in x745.as_array().into_iter().flatten().enumerate() {
                    let at748 = &At::Index(at746, i);
                    refuse(!(x747.is_string()), at748, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x745, at746)?;
            }
            "network" => {
                check_network_capability(x745, at746)?;
            }
            "cpu" => {
                check_node_cpu_label(x745, at746)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x745, at746).is_ok())
                    + usize::from(x745.is_null());
                refuse(
                    matched != 1,
                    at746,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x745, at746)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x745, at746)?;
            }
            "peer" => {
                check_node_peer_endpoint(x745, at746)?;
            }
            _ => {
                return at746.fail("unknown field");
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
    for (k749, x750) in v.as_object().into_iter().flatten() {
        let at751 = &At::Key(at, k749);
        match k749.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x750)), at751, "not integer")?;
                refuse(below(x750, 0), at751, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x750.is_array()), at751, "not array")?;
                for (i, x752) in x750.as_array().into_iter().flatten().enumerate() {
                    let at753 = &At::Index(at751, i);
                    check_condemnation(x752, at753)?;
                }
            }
            _ => {
                return at751.fail("unknown field");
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
    for (k754, x755) in v.as_object().into_iter().flatten() {
        let at756 = &At::Key(at, k754);
        match k754.as_str() {
            "instance" => {
                check_node_instance_key(x755, at756)?;
            }
            "node_tag" => {
                check_node_tag(x755, at756)?;
            }
            "control_address" => {
                refuse(!(x755.is_string()), at756, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x755.is_string()), at756, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x755, at756).is_ok())
                    + usize::from(x755.is_null());
                refuse(
                    matched != 1,
                    at756,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x755)), at756, "not integer")?;
                refuse(below(x755, 1), at756, "below 1")?;
                refuse(above(x755, 300), at756, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x755)), at756, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x755, at756)?;
            }
            "capabilities" => {
                refuse(!(x755.is_array()), at756, "not array")?;
                refuse(!unique(x755), at756, "items repeat")?;
                for (i, x757) in x755.as_array().into_iter().flatten().enumerate() {
                    let at758 = &At::Index(at756, i);
                    refuse(!(x757.is_string()), at758, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x755, at756)?;
            }
            "network" => {
                check_network_capability(x755, at756)?;
            }
            "cpu" => {
                check_node_cpu_label(x755, at756)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x755, at756).is_ok())
                    + usize::from(x755.is_null());
                refuse(
                    matched != 1,
                    at756,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x755, at756)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x755, at756)?;
            }
            "peer" => {
                check_node_peer_endpoint(x755, at756)?;
            }
            _ => {
                return at756.fail("unknown field");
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
    for (k759, x760) in v.as_object().into_iter().flatten() {
        let at761 = &At::Key(at, k759);
        match k759.as_str() {
            "epoch" => {
                check_feed_epoch(x760, at761)?;
            }
            "revision" => {
                refuse(!(is_integer(x760)), at761, "not integer")?;
                refuse(below(x760, 0), at761, "below 0")?;
            }
            "nodes" => {
                refuse(!(x760.is_array()), at761, "not array")?;
                for (i, x762) in x760.as_array().into_iter().flatten().enumerate() {
                    let at763 = &At::Index(at761, i);
                    check_node_record(x762, at763)?;
                }
            }
            _ => {
                return at761.fail("unknown field");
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
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "mutation" => {
                check_node_mutation_request(x765, at766)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 1), at766, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 1), at766, "below 1")?;
                refuse(above(x765, 32), at766, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x765)), at766, "not integer")?;
                refuse(below(x765, 1), at766, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x765, at766)?;
            }
            _ => {
                return at766.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k767, x768) in v.as_object().into_iter().flatten() {
        let at769 = &At::Key(at, k767);
        refuse(!(is_integer(x768)), at769, "not integer")?;
        refuse(below(x768, 0), at769, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k770, x771) in v.as_object().into_iter().flatten() {
        let at772 = &At::Key(at, k770);
        match k770.as_str() {
            "revision" => {
                refuse(!(is_integer(x771)), at772, "not integer")?;
                refuse(below(x771, 1), at772, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x771.is_array()), at772, "not array")?;
                for (i, x773) in x771.as_array().into_iter().flatten().enumerate() {
                    let at774 = &At::Index(at772, i);
                    refuse(!(x773.is_string()), at774, "not string")?;
                }
            }
            _ => {
                return at772.fail("unknown field");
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
    for (k775, x776) in v.as_object().into_iter().flatten() {
        let at777 = &At::Key(at, k775);
        match k775.as_str() {
            "mutation" => {
                check_node_mutation_request(x776, at777)?;
            }
            "expected_instance" => {
                check_node_instance_key(x776, at777)?;
            }
            "run" => {
                check_node_run_fence(x776, at777)?;
            }
            "restart" => {
                check_restart_application_request(x776, at777)?;
            }
            _ => {
                return at777.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k778, x779) in v.as_object().into_iter().flatten() {
        let at780 = &At::Key(at, k778);
        match k778.as_str() {
            "tenancy" => {
                check_tenancy(x779, at780)?;
            }
            "operation_id" => {
                check_operation_id(x779, at780)?;
            }
            _ => {
                return at780.fail("unknown field");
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
    for (k781, x782) in v.as_object().into_iter().flatten() {
        let at783 = &At::Key(at, k781);
        match k781.as_str() {
            "tenancy" => {
                check_tenancy(x782, at783)?;
            }
            "operation_id" => {
                check_operation_id(x782, at783)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x782)), at783, "not integer")?;
            }
            _ => {
                return at783.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k784, x785) in v.as_object().into_iter().flatten() {
        let at786 = &At::Key(at, k784);
        match k784.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x785, at786)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x785, at786).is_ok())
                    + usize::from(x785.is_null());
                refuse(
                    matched != 1,
                    at786,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at786.fail("unknown field");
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
    for (k787, x788) in v.as_object().into_iter().flatten() {
        let at789 = &At::Key(at, k787);
        match k787.as_str() {
            "restart_application" => {
                refuse(!(x788.is_boolean()), at789, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x788.is_string()), at789, "not string")?;
                refuse(!fits(&RE_4, x788), at789, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x788, at789)?;
            }
            "operation_digest" => {
                check_manifest_digest(x788, at789)?;
            }
            "tenant_id" => {
                check_tenant_id(x788, at789)?;
            }
            "tenancy" => {
                check_tenancy(x788, at789)?;
            }
            "instance_uid" => {
                refuse(!(x788.is_string()), at789, "not string")?;
                refuse(!fits(&RE_4, x788), at789, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x788, at789)?;
            }
            "resume_mode" => {
                check_resume_mode(x788, at789)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x788, at789)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x788, at789)?;
            }
            "virt" => {
                check_tenant_virt(x788, at789)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x788, at789)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x788, at789)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x788)), at789, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x788)), at789, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x788)), at789, "not integer")?;
                refuse(below(x788, 0), at789, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x788, at789)?;
            }
            "archive_target" => {
                check_archive_target(x788, at789)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x788, at789)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x788, at789)?;
            }
            "expiry" => {
                check_restore_expiry(x788, at789)?;
            }
            "activation" => {
                check_restore_activation(x788, at789)?;
            }
            "inbound_hold" => {
                check_operation_id(x788, at789)?;
            }
            _ => {
                return at789.fail("unknown field");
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
    for (k790, x791) in v.as_object().into_iter().flatten() {
        let at792 = &At::Key(at, k790);
        match k790.as_str() {
            "kind" => {
                refuse(!(x791.is_string()), at792, "not string")?;
                refuse(
                    !(matches!(x791.as_str(), Some("restore_snapshot_configured"))),
                    at792,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x791.is_string()), at792, "not string")?;
                refuse(chars_below(x791, 1), at792, "shorter than 1 characters")?;
                refuse(chars_above(x791, 256), at792, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x791, at792)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x791, at792)?;
            }
            "mounts" => {
                refuse(!(x791.is_array()), at792, "not array")?;
                refuse(items_above(x791, 64), at792, "more than 64 items")?;
                for (i, x793) in x791.as_array().into_iter().flatten().enumerate() {
                    let at794 = &At::Index(at792, i);
                    check_node_mount_declaration(x793, at794)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x791, at792)?;
            }
            _ => {
                return at792.fail("unknown field");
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
    for (k795, x796) in v.as_object().into_iter().flatten() {
        let at797 = &At::Key(at, k795);
        match k795.as_str() {
            "kind" => {
                refuse(!(x796.is_string()), at797, "not string")?;
                refuse(
                    !(matches!(x796.as_str(), Some("restore_snapshot_registered"))),
                    at797,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x796, at797)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x796, at797)?;
            }
            "application" => {
                check_template_start(x796, at797)?;
            }
            "mounts" => {
                refuse(!(x796.is_array()), at797, "not array")?;
                refuse(items_above(x796, 64), at797, "more than 64 items")?;
                for (i, x798) in x796.as_array().into_iter().flatten().enumerate() {
                    let at799 = &At::Index(at797, i);
                    check_node_mount_declaration(x798, at799)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x796, at797)?;
            }
            _ => {
                return at797.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k800, x801) in v.as_object().into_iter().flatten() {
        let at802 = &At::Key(at, k800);
        match k800.as_str() {
            "kind" => {
                refuse(!(x801.is_string()), at802, "not string")?;
                refuse(
                    !(matches!(x801.as_str(), Some("restore_startup_local"))),
                    at802,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x801.is_string()), at802, "not string")?;
                refuse(chars_below(x801, 1), at802, "shorter than 1 characters")?;
                refuse(chars_above(x801, 256), at802, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x801, at802)?;
            }
            "warm" => {
                check_node_warm_spec(x801, at802)?;
            }
            "mounts" => {
                refuse(!(x801.is_array()), at802, "not array")?;
                refuse(items_above(x801, 64), at802, "more than 64 items")?;
                for (i, x803) in x801.as_array().into_iter().flatten().enumerate() {
                    let at804 = &At::Index(at802, i);
                    check_node_mount_declaration(x803, at804)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x801, at802)?;
            }
            "toolkit_mounts" => {
                refuse(!(x801.is_array()), at802, "not array")?;
                refuse(items_above(x801, 8), at802, "more than 8 items")?;
                for (i, x805) in x801.as_array().into_iter().flatten().enumerate() {
                    let at806 = &At::Index(at802, i);
                    check_node_toolkit_mount(x805, at806)?;
                }
            }
            "export_path" => {
                refuse(!(x801.is_string()), at802, "not string")?;
                refuse(chars_below(x801, 2), at802, "shorter than 2 characters")?;
                refuse(
                    chars_above(x801, 4096),
                    at802,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at802.fail("unknown field");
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
    for (k807, x808) in v.as_object().into_iter().flatten() {
        let at809 = &At::Key(at, k807);
        match k807.as_str() {
            "kind" => {
                refuse(!(x808.is_string()), at809, "not string")?;
                refuse(
                    !(matches!(x808.as_str(), Some("restore_startup_registered"))),
                    at809,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x808, at809)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x808, at809)?;
            }
            "warm" => {
                check_node_warm_spec(x808, at809)?;
            }
            "application" => {
                check_template_start(x808, at809)?;
            }
            "mounts" => {
                refuse(!(x808.is_array()), at809, "not array")?;
                refuse(items_above(x808, 64), at809, "more than 64 items")?;
                for (i, x810) in x808.as_array().into_iter().flatten().enumerate() {
                    let at811 = &At::Index(at809, i);
                    check_node_mount_declaration(x810, at811)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x808, at809)?;
            }
            "toolkit_mounts" => {
                refuse(!(x808.is_array()), at809, "not array")?;
                refuse(items_above(x808, 8), at809, "more than 8 items")?;
                for (i, x812) in x808.as_array().into_iter().flatten().enumerate() {
                    let at813 = &At::Index(at809, i);
                    check_node_toolkit_mount(x812, at813)?;
                }
            }
            "export_path" => {
                refuse(!(x808.is_string()), at809, "not string")?;
                refuse(chars_below(x808, 2), at809, "shorter than 2 characters")?;
                refuse(
                    chars_above(x808, 4096),
                    at809,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at809.fail("unknown field");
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
    for (k814, x815) in v.as_object().into_iter().flatten() {
        let at816 = &At::Key(at, k814);
        match k814.as_str() {
            "state" => {
                check_node_restore_state(x815, at816)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x815, at816).is_ok())
                    + usize::from(x815.is_null());
                refuse(
                    matched != 1,
                    at816,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at816.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resume_ready(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "resume_mode"), at, "missing field resume_mode")?;
    refuse(missing(v, "data_plane"), at, "missing field data_plane")?;
    for (k817, x818) in v.as_object().into_iter().flatten() {
        let at819 = &At::Key(at, k817);
        match k817.as_str() {
            "sandbox" => {
                check_node_sandbox_record(x818, at819)?;
            }
            "resume_mode" => {
                check_resume_mode(x818, at819)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x818, at819)?;
            }
            _ => {
                return at819.fail("unknown field");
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
    for (k820, x821) in v.as_object().into_iter().flatten() {
        let at822 = &At::Key(at, k820);
        match k820.as_str() {
            "restart_application" => {
                refuse(!(x821.is_boolean()), at822, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x821.is_string()), at822, "not string")?;
                refuse(!fits(&RE_4, x821), at822, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x821, at822)?;
            }
            "operation_digest" => {
                check_manifest_digest(x821, at822)?;
            }
            "tenant_id" => {
                check_tenant_id(x821, at822)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x821, at822)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x821, at822)?;
            }
            "network_authority" => {
                check_node_network_authority(x821, at822)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x821)), at822, "not integer")?;
                refuse(below(x821, 1), at822, "below 1")?;
                refuse(above(x821, 32), at822, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x821)), at822, "not integer")?;
                refuse(below(x821, 1), at822, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x821, at822)?;
            }
            _ => {
                return at822.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_retirement(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    refuse(missing(v, "ends"), at, "missing field ends")?;
    refuse(missing(v, "restores"), at, "missing field restores")?;
    refuse(missing(v, "pending"), at, "missing field pending")?;
    for (k823, x824) in v.as_object().into_iter().flatten() {
        let at825 = &At::Key(at, k823);
        match k823.as_str() {
            "node" => {
                check_node_record(x824, at825)?;
            }
            "ends" => {
                refuse(!(is_integer(x824)), at825, "not integer")?;
                refuse(below(x824, 0), at825, "below 0")?;
            }
            "restores" => {
                refuse(!(is_integer(x824)), at825, "not integer")?;
                refuse(below(x824, 0), at825, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x824)), at825, "not integer")?;
                refuse(below(x824, 0), at825, "below 0")?;
            }
            _ => {
                return at825.fail("unknown field");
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
    for (k826, x827) in v.as_object().into_iter().flatten() {
        let at828 = &At::Key(at, k826);
        match k826.as_str() {
            "mutation" => {
                check_node_mutation_request(x827, at828)?;
            }
            "execution_id" => {
                check_execution_id(x827, at828)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x827, at828)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x827, at828)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x827, at828)?;
            }
            _ => {
                return at828.fail("unknown field");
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
    for (k829, x830) in v.as_object().into_iter().flatten() {
        let at831 = &At::Key(at, k829);
        match k829.as_str() {
            "operation_id" => {
                check_operation_id(x830, at831)?;
            }
            "blocks" => {
                refuse(!(is_integer(x830)), at831, "not integer")?;
                refuse(below(x830, 0), at831, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x830)), at831, "not integer")?;
                refuse(below(x830, 1), at831, "below 1")?;
            }
            _ => {
                return at831.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k832, x833) in v.as_object().into_iter().flatten() {
        let at834 = &At::Key(at, k832);
        match k832.as_str() {
            "mutation" => {
                check_node_mutation_request(x833, at834)?;
            }
            _ => {
                return at834.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k835, x836) in v.as_object().into_iter().flatten() {
        let at837 = &At::Key(at, k835);
        match k835.as_str() {
            "tenancy" => {
                check_tenancy(x836, at837)?;
            }
            "execution_id" => {
                check_execution_id(x836, at837)?;
            }
            _ => {
                return at837.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k838, x839) in v.as_object().into_iter().flatten() {
        let at840 = &At::Key(at, k838);
        match k838.as_str() {
            "export_path" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 2), at840, "shorter than 2 characters")?;
                refuse(
                    chars_above(x839, 4096),
                    at840,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x839.is_array()), at840, "not array")?;
                refuse(items_above(x839, 16), at840, "more than 16 items")?;
                for (i, x841) in x839.as_array().into_iter().flatten().enumerate() {
                    let at842 = &At::Index(at840, i);
                    check_node_export(x841, at842)?;
                }
            }
            _ => {
                return at840.fail("unknown field");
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
    for (k843, x844) in v.as_object().into_iter().flatten() {
        let at845 = &At::Key(at, k843);
        match k843.as_str() {
            "mutation" => {
                check_node_mutation_request(x844, at845)?;
            }
            "labels" => {
                refuse(!(x844.is_object()), at845, "not object")?;
                for (k846, x847) in x844.as_object().into_iter().flatten() {
                    let at848 = &At::Key(at845, k846);
                    refuse(!(x847.is_string()), at848, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x844, at845)?;
            }
            _ => {
                return at845.fail("unknown field");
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
    for (k849, x850) in v.as_object().into_iter().flatten() {
        let at851 = &At::Key(at, k849);
        match k849.as_str() {
            "tenant_id" => {
                check_tenant_id(x850, at851)?;
            }
            "cursor" => {
                refuse(
                    !(x850.is_string() || x850.is_null()),
                    at851,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x850)), at851, "not integer")?;
                refuse(below(x850, 1), at851, "below 1")?;
                refuse(above(x850, 1000), at851, "above 1000")?;
            }
            "labels" => {
                refuse(!(x850.is_object()), at851, "not object")?;
                refuse(fields_above(x850, 16), at851, "more than 16 fields")?;
                for (k852, x853) in x850.as_object().into_iter().flatten() {
                    let at854 = &At::Key(at851, k852);
                    refuse(!(x853.is_string()), at854, "not string")?;
                }
            }
            "states" => {
                refuse(!(x850.is_array()), at851, "not array")?;
                refuse(items_above(x850, 32), at851, "more than 32 items")?;
                for (i, x855) in x850.as_array().into_iter().flatten().enumerate() {
                    let at856 = &At::Index(at851, i);
                    check_node_sandbox_lifecycle(x855, at856)?;
                }
            }
            _ => {
                return at851.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k857, x858) in v.as_object().into_iter().flatten() {
        let at859 = &At::Key(at, k857);
        match k857.as_str() {
            "sandboxes" => {
                refuse(!(x858.is_array()), at859, "not array")?;
                for (i, x860) in x858.as_array().into_iter().flatten().enumerate() {
                    let at861 = &At::Index(at859, i);
                    check_node_sandbox_record(x860, at861)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x858.is_string() || x858.is_null()),
                    at859,
                    "not string or null",
                )?;
            }
            _ => {
                return at859.fail("unknown field");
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
    for (k862, x863) in v.as_object().into_iter().flatten() {
        let at864 = &At::Key(at, k862);
        match k862.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x863, at864)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x863, at864).is_ok())
                    + usize::from(x863.is_null());
                refuse(
                    matched != 1,
                    at864,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x863, at864)?;
            }
            "template_ref" => {
                refuse(!(x863.is_string()), at864, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x863, at864)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x863, at864)?;
            }
            "backend" => {
                check_node_backend(x863, at864)?;
            }
            "cpu_template" => {
                refuse(!(x863.is_string()), at864, "not string")?;
                refuse(chars_below(x863, 1), at864, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x863, at864)?;
            }
            "tenancy" => {
                check_tenancy(x863, at864)?;
            }
            "owner" => {
                check_node_instance_key(x863, at864)?;
            }
            "seq" => {
                check_node_sequence(x863, at864)?;
            }
            "resources" => {
                check_resource_request(x863, at864)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x863)), at864, "not integer")?;
                refuse(below(x863, 1), at864, "below 1")?;
                refuse(above(x863, 32), at864, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x863, at864)?;
            }
            "class" => {
                check_sandbox_class(x863, at864)?;
            }
            "limits" => {
                check_sandbox_limits(x863, at864)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x863, at864)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x863, at864)?;
            }
            "labels" => {
                refuse(!(x863.is_object()), at864, "not object")?;
                for (k865, x866) in x863.as_object().into_iter().flatten() {
                    let at867 = &At::Key(at864, k865);
                    refuse(!(x866.is_string()), at867, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x863, at864)?;
            }
            "effective_network" => {
                check_node_effective_network(x863, at864)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x863, at864).is_ok())
                    + usize::from(x863.is_null());
                refuse(
                    matched != 1,
                    at864,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x863, at864).is_ok())
                    + usize::from(x863.is_null());
                refuse(
                    matched != 1,
                    at864,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x863, at864).is_ok())
                    + usize::from(x863.is_null());
                refuse(
                    matched != 1,
                    at864,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x863, at864)?;
            }
            "application_start" => {
                check_application_start(x863, at864)?;
            }
            "warm_key" => {
                check_warm_key(x863, at864)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x863, at864)?;
            }
            "ended_here" => {
                refuse(!(x863.is_boolean()), at864, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x863.is_boolean()), at864, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x863.is_array()), at864, "not array")?;
                refuse(items_above(x863, 64), at864, "more than 64 items")?;
                for (i, x868) in x863.as_array().into_iter().flatten().enumerate() {
                    let at869 = &At::Index(at864, i);
                    check_node_mount_declaration(x868, at869)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x863, at864)?;
            }
            "toolkit_mounts" => {
                refuse(!(x863.is_array()), at864, "not array")?;
                refuse(items_above(x863, 8), at864, "more than 8 items")?;
                for (i, x870) in x863.as_array().into_iter().flatten().enumerate() {
                    let at871 = &At::Index(at864, i);
                    check_node_toolkit_mount(x870, at871)?;
                }
            }
            "export_path" => {
                refuse(!(x863.is_string()), at864, "not string")?;
                refuse(chars_below(x863, 2), at864, "shorter than 2 characters")?;
                refuse(
                    chars_above(x863, 4096),
                    at864,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x863.is_array()), at864, "not array")?;
                refuse(items_above(x863, 16), at864, "more than 16 items")?;
                for (i, x872) in x863.as_array().into_iter().flatten().enumerate() {
                    let at873 = &At::Index(at864, i);
                    check_node_export(x872, at873)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x863, at864)?;
            }
            "replicated_at" => {
                refuse(!(is_integer(x863)), at864, "not integer")?;
            }
            "created_at" => {
                refuse(!(is_integer(x863)), at864, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x863)), at864, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x863)), at864, "not integer")?;
            }
            _ => {
                return at864.fail("unknown field");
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

fn check_node_take_lost_stock(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "ended"), at, "missing field ended")?;
    for (k874, x875) in v.as_object().into_iter().flatten() {
        let at876 = &At::Key(at, k874);
        match k874.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x875, at876)?;
            }
            "ended" => {
                refuse(!(x875.is_boolean()), at876, "not boolean")?;
            }
            _ => {
                return at876.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_take_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("taken" | "no_warm" | "rejected" | "failed")
        )),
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
    for (k877, x878) in v.as_object().into_iter().flatten() {
        let at879 = &At::Key(at, k877);
        match k877.as_str() {
            "restart_application" => {
                refuse(!(x878.is_boolean()), at879, "not boolean")?;
            }
            "env" => {
                refuse(!(x878.is_object()), at879, "not object")?;
                refuse(fields_above(x878, 128), at879, "more than 128 fields")?;
                for (k880, x881) in x878.as_object().into_iter().flatten() {
                    let at882 = &At::Key(at879, k880);
                    refuse(!(x881.is_string()), at882, "not string")?;
                    refuse(
                        chars_above(x881, 32768),
                        at882,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x878)), at879, "not integer")?;
                refuse(below(x878, 1), at879, "below 1")?;
            }
            "request_id" => {
                refuse(!(x878.is_string()), at879, "not string")?;
                refuse(!fits(&RE_4, x878), at879, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x878, at879)?;
            }
            "operation_id" => {
                check_operation_id(x878, at879)?;
            }
            "tenant_id" => {
                check_tenant_id(x878, at879)?;
            }
            "key" => {
                check_warm_key(x878, at879)?;
            }
            "resources" => {
                check_resource_request(x878, at879)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x878, at879)?;
            }
            "network" => {
                check_node_network_input(x878, at879)?;
            }
            "labels" => {
                refuse(!(x878.is_object()), at879, "not object")?;
                for (k883, x884) in x878.as_object().into_iter().flatten() {
                    let at885 = &At::Key(at879, k883);
                    refuse(!(x884.is_string()), at885, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x878, at879)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x878, at879)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x878, at879)?;
            }
            "mounts" => {
                refuse(!(x878.is_array()), at879, "not array")?;
                refuse(items_above(x878, 16), at879, "more than 16 items")?;
                for (i, x886) in x878.as_array().into_iter().flatten().enumerate() {
                    let at887 = &At::Index(at879, i);
                    check_node_mount_declaration(x886, at887)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x878, at879)?;
            }
            "toolkit_mounts" => {
                refuse(!(x878.is_array()), at879, "not array")?;
                refuse(items_above(x878, 8), at879, "more than 8 items")?;
                for (i, x888) in x878.as_array().into_iter().flatten().enumerate() {
                    let at889 = &At::Index(at879, i);
                    check_node_toolkit_mount(x888, at889)?;
                }
            }
            "export_path" => {
                refuse(!(x878.is_string()), at879, "not string")?;
                refuse(chars_below(x878, 2), at879, "shorter than 2 characters")?;
                refuse(
                    chars_above(x878, 4096),
                    at879,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at879.fail("unknown field");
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
    for (k890, x891) in v.as_object().into_iter().flatten() {
        let at892 = &At::Key(at, k890);
        match k890.as_str() {
            "outcome" => {
                check_node_take_outcome(x891, at892)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x891, at892).is_ok())
                    + usize::from(x891.is_null());
                refuse(
                    matched != 1,
                    at892,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stock" => {
                check_node_take_lost_stock(x891, at892)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x891, at892).is_ok())
                    + usize::from(x891.is_null());
                refuse(
                    matched != 1,
                    at892,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at892.fail("unknown field");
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
    for (k893, x894) in v.as_object().into_iter().flatten() {
        let at895 = &At::Key(at, k893);
        match k893.as_str() {
            "mutation" => {
                check_node_mutation_request(x894, at895)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x894, at895)?;
            }
            "workload" => {
                check_node_workload(x894, at895)?;
            }
            "resources" => {
                check_resource_request(x894, at895)?;
            }
            "artifact_id" => {
                check_artifact_id(x894, at895)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x894, at895).is_ok())
                    + usize::from(x894.is_null());
                refuse(
                    matched != 1,
                    at895,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x894, at895)?;
            }
            "hydrate" => {
                refuse(!(x894.is_boolean()), at895, "not boolean")?;
            }
            _ => {
                return at895.fail("unknown field");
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
    for (k896, x897) in v.as_object().into_iter().flatten() {
        let at898 = &At::Key(at, k896);
        match k896.as_str() {
            "mutation" => {
                check_node_mutation_request(x897, at898)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x897, at898)?;
            }
            "object_compression" => {
                check_object_compression(x897, at898)?;
            }
            "origin" => {
                refuse(!(x897.is_string()), at898, "not string")?;
                refuse(chars_below(x897, 1), at898, "shorter than 1 characters")?;
                refuse(chars_above(x897, 128), at898, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x897, at898)?;
            }
            "startup" => {
                check_node_publish_startup(x897, at898)?;
            }
            "drop_page_cache" => {
                refuse(!(x897.is_boolean()), at898, "not boolean")?;
            }
            _ => {
                return at898.fail("unknown field");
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
    for (k899, x900) in v.as_object().into_iter().flatten() {
        let at901 = &At::Key(at, k899);
        match k899.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x900, at901)?;
            }
            "manifest" => {
                refuse(!(x900.is_object()), at901, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x900.is_array()), at901, "not array")?;
                refuse(items_above(x900, 5), at901, "more than 5 items")?;
                for (i, x902) in x900.as_array().into_iter().flatten().enumerate() {
                    let at903 = &At::Index(at901, i);
                    refuse(!(x902.is_object()), at903, "not object")?;
                }
            }
            "images" => {
                refuse(!(x900.is_array()), at901, "not array")?;
                refuse(items_below(x900, 1), at901, "fewer than 1 items")?;
                refuse(items_above(x900, 6), at901, "more than 6 items")?;
                for (i, x904) in x900.as_array().into_iter().flatten().enumerate() {
                    let at905 = &At::Index(at901, i);
                    check_published_image(x904, at905)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x900.is_string()), at901, "not string")?;
                refuse(
                    !fits(&RE_3, x900),
                    at901,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x900.is_array()), at901, "not array")?;
                refuse(items_above(x900, 4096), at901, "more than 4096 items")?;
                for (i, x906) in x900.as_array().into_iter().flatten().enumerate() {
                    let at907 = &At::Index(at901, i);
                    check_object_copy_ref(x906, at907)?;
                }
            }
            "durable_location" => {
                refuse(!(x900.is_string()), at901, "not string")?;
                refuse(chars_below(x900, 1), at901, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x900)), at901, "not integer")?;
                refuse(below(x900, 0), at901, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x900, at901)?;
            }
            _ => {
                return at901.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k908, x909) in v.as_object().into_iter().flatten() {
        let at910 = &At::Key(at, k908);
        match k908.as_str() {
            "operation_id" => {
                check_operation_id(x909, at910)?;
            }
            "state" => {
                check_node_toolkit_build_state(x909, at910)?;
            }
            "digest" => {
                check_node_image_digest(x909, at910)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x909)), at910, "not integer")?;
                refuse(below(x909, 1), at910, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x909, at910)?;
            }
            "origin" => {
                refuse(!(x909.is_string()), at910, "not string")?;
                refuse(chars_below(x909, 1), at910, "shorter than 1 characters")?;
                refuse(chars_above(x909, 256), at910, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x909.is_string()), at910, "not string")?;
                refuse(
                    chars_above(x909, 4096),
                    at910,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at910.fail("unknown field");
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
    for (k911, x912) in v.as_object().into_iter().flatten() {
        let at913 = &At::Key(at, k911);
        match k911.as_str() {
            "operation_id" => {
                check_operation_id(x912, at913)?;
            }
            "toolkit" => {
                check_artifact_id(x912, at913)?;
            }
            "tenant_id" => {
                check_tenant_id(x912, at913)?;
            }
            "source" => {
                check_node_toolkit_source(x912, at913)?;
            }
            "format" => {
                check_node_toolkit_format(x912, at913)?;
            }
            "extract" => {
                refuse(!(x912.is_boolean()), at913, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x912, at913)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x912)), at913, "not integer")?;
                refuse(below(x912, 4096), at913, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x912)), at913, "not integer")?;
                refuse(below(x912, 0), at913, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x912.is_array()), at913, "not array")?;
                refuse(items_above(x912, 256), at913, "more than 256 items")?;
                for (i, x914) in x912.as_array().into_iter().flatten().enumerate() {
                    let at915 = &At::Index(at913, i);
                    refuse(!(x914.is_string()), at915, "not string")?;
                    refuse(chars_below(x914, 1), at915, "shorter than 1 characters")?;
                    refuse(chars_above(x914, 253), at915, "longer than 253 characters")?;
                }
            }
            _ => {
                return at913.fail("unknown field");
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
    for (k916, x917) in v.as_object().into_iter().flatten() {
        let at918 = &At::Key(at, k916);
        match k916.as_str() {
            "toolkit" => {
                check_artifact_id(x917, at918)?;
            }
            "digest" => {
                check_node_image_digest(x917, at918)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x917)), at918, "not integer")?;
                refuse(below(x917, 1), at918, "below 1")?;
            }
            "path" => {
                refuse(!(x917.is_string()), at918, "not string")?;
                refuse(chars_below(x917, 2), at918, "shorter than 2 characters")?;
                refuse(
                    chars_above(x917, 4096),
                    at918,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x917, at918)?;
            }
            "index" => {
                refuse(!(is_integer(x917)), at918, "not integer")?;
                refuse(below(x917, 0), at918, "below 0")?;
                refuse(above(x917, 23), at918, "above 23")?;
            }
            "copy" => {
                refuse(!(x917.is_string()), at918, "not string")?;
                refuse(!fits(&RE_4, x917), at918, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at918.fail("unknown field");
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
    for (k919, x920) in v.as_object().into_iter().flatten() {
        let at921 = &At::Key(at, k919);
        match k919.as_str() {
            "uid" => {
                refuse(!(is_integer(x920)), at921, "not integer")?;
                refuse(below(x920, 0), at921, "below 0")?;
                refuse(above(x920, 4294967294), at921, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x920)), at921, "not integer")?;
                refuse(below(x920, 0), at921, "below 0")?;
                refuse(above(x920, 4294967294), at921, "above 4294967294")?;
            }
            _ => {
                return at921.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k922, x923) in v.as_object().into_iter().flatten() {
        let at924 = &At::Key(at, k922);
        match k922.as_str() {
            "url" => {
                refuse(!(x923.is_string()), at924, "not string")?;
                refuse(chars_below(x923, 8), at924, "shorter than 8 characters")?;
                refuse(
                    chars_above(x923, 4096),
                    at924,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x923.is_string()), at924, "not string")?;
                refuse(chars_below(x923, 8), at924, "shorter than 8 characters")?;
                refuse(
                    chars_above(x923, 1024),
                    at924,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x923.is_string()), at924, "not string")?;
                refuse(chars_below(x923, 1), at924, "shorter than 1 characters")?;
                refuse(chars_above(x923, 64), at924, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x923.is_string()), at924, "not string")?;
                refuse(chars_below(x923, 1), at924, "shorter than 1 characters")?;
                refuse(chars_above(x923, 256), at924, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x923.is_string()), at924, "not string")?;
                refuse(chars_below(x923, 1), at924, "shorter than 1 characters")?;
                refuse(
                    chars_above(x923, 1024),
                    at924,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x923.is_string()), at924, "not string")?;
                refuse(chars_below(x923, 1), at924, "shorter than 1 characters")?;
                refuse(
                    chars_above(x923, 4096),
                    at924,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at924.fail("unknown field");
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
    for (k925, x926) in v.as_object().into_iter().flatten() {
        let at927 = &At::Key(at, k925);
        match k925.as_str() {
            "mutation" => {
                check_node_mutation_request(x926, at927)?;
            }
            "expected_instance" => {
                check_node_instance_key(x926, at927)?;
            }
            "run" => {
                check_node_run_fence(x926, at927)?;
            }
            "update" => {
                check_update_environment_request(x926, at927)?;
            }
            _ => {
                return at927.fail("unknown field");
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
    for (k928, x929) in v.as_object().into_iter().flatten() {
        let at930 = &At::Key(at, k928);
        match k928.as_str() {
            "mutation" => {
                check_node_mutation_request(x929, at930)?;
            }
            "expected_instance" => {
                check_node_instance_key(x929, at930)?;
            }
            "run" => {
                check_node_run_fence(x929, at930)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x929)), at930, "not integer")?;
                refuse(below(x929, 1), at930, "below 1")?;
            }
            "network" => {
                check_node_network_input(x929, at930)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x929)), at930, "not integer")?;
                refuse(below(x929, 1), at930, "below 1")?;
                refuse(above(x929, 30000), at930, "above 30000")?;
            }
            _ => {
                return at930.fail("unknown field");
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
    for (k931, x932) in v.as_object().into_iter().flatten() {
        let at933 = &At::Key(at, k931);
        match k931.as_str() {
            "tenant_id" => {
                check_tenant_id(x932, at933)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x932, at933)?;
            }
            _ => {
                return at933.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k934, x935) in v.as_object().into_iter().flatten() {
        let at936 = &At::Key(at, k934);
        match k934.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x935, at936)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x935, at936).is_ok())
                    + usize::from(x935.is_null());
                refuse(
                    matched != 1,
                    at936,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at936.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k937, x938) in v.as_object().into_iter().flatten() {
        let at939 = &At::Key(at, k937);
        match k937.as_str() {
            "tenant_id" => {
                check_tenant_id(x938, at939)?;
            }
            "key" => {
                check_warm_key(x938, at939)?;
            }
            _ => {
                return at939.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k940, x941) in v.as_object().into_iter().flatten() {
        let at942 = &At::Key(at, k940);
        match k940.as_str() {
            "sandboxes" => {
                refuse(!(x941.is_array()), at942, "not array")?;
                refuse(items_above(x941, 1024), at942, "more than 1024 items")?;
                for (i, x943) in x941.as_array().into_iter().flatten().enumerate() {
                    let at944 = &At::Index(at942, i);
                    check_node_warm_listed(x943, at944)?;
                }
            }
            "truncated" => {
                refuse(!(x941.is_boolean()), at942, "not boolean")?;
            }
            _ => {
                return at942.fail("unknown field");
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
    for (k945, x946) in v.as_object().into_iter().flatten() {
        let at947 = &At::Key(at, k945);
        match k945.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x946, at947)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x946)), at947, "not integer")?;
                refuse(below(x946, 0), at947, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x946.is_boolean()), at947, "not boolean")?;
            }
            _ => {
                return at947.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k948, x949) in v.as_object().into_iter().flatten() {
        let at950 = &At::Key(at, k948);
        match k948.as_str() {
            "key" => {
                check_warm_key(x949, at950)?;
            }
            "frozen" => {
                refuse(!(x949.is_boolean()), at950, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x949.is_boolean()), at950, "not boolean")?;
            }
            _ => {
                return at950.fail("unknown field");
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
    for (k951, x952) in v.as_object().into_iter().flatten() {
        let at953 = &At::Key(at, k951);
        match k951.as_str() {
            "epoch" => {
                check_feed_epoch(x952, at953)?;
            }
            "reset" => {
                refuse(!(x952.is_boolean()), at953, "not boolean")?;
            }
            "more" => {
                refuse(!(x952.is_boolean()), at953, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x952)), at953, "not integer")?;
                refuse(below(x952, 0), at953, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x952)), at953, "not integer")?;
                refuse(below(x952, 0), at953, "below 0")?;
            }
            "events" => {
                refuse(!(x952.is_array()), at953, "not array")?;
                for (i, x954) in x952.as_array().into_iter().flatten().enumerate() {
                    let at955 = &At::Index(at953, i);
                    check_node_watch_event(x954, at955)?;
                }
            }
            _ => {
                return at953.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k956, x957) in v.as_object().into_iter().flatten() {
        let at958 = &At::Key(at, k956);
        match k956.as_str() {
            "revision" => {
                refuse(!(is_integer(x957)), at958, "not integer")?;
                refuse(below(x957, 1), at958, "below 1")?;
            }
            "node" => {
                check_node_record(x957, at958)?;
            }
            _ => {
                return at958.fail("unknown field");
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
    for (k959, x960) in v.as_object().into_iter().flatten() {
        let at961 = &At::Key(at, k959);
        match k959.as_str() {
            "restart_application" => {
                refuse(!(x960.is_boolean()), at961, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x960, at961)?;
            }
            "start" => {
                check_node_start(x960, at961)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x960)), at961, "not integer")?;
                refuse(below(x960, 1), at961, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x960, at961)?;
            }
            "network" => {
                check_node_network_input(x960, at961)?;
            }
            "labels" => {
                refuse(!(x960.is_object()), at961, "not object")?;
                for (k962, x963) in x960.as_object().into_iter().flatten() {
                    let at964 = &At::Key(at961, k962);
                    refuse(!(x963.is_string()), at964, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x960, at961)?;
            }
            "limits" => {
                check_sandbox_limits(x960, at961)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x960, at961)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x960, at961)?;
            }
            "remote_memory" => {
                refuse(!(x960.is_array()), at961, "not array")?;
                refuse(items_above(x960, 1), at961, "more than 1 items")?;
                refuse(!unique(x960), at961, "items repeat")?;
                for (i, x965) in x960.as_array().into_iter().flatten().enumerate() {
                    let at966 = &At::Index(at961, i);
                    check_remote_memory_backend(x965, at966)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x960, at961)?;
            }
            "archive_target" => {
                check_archive_target(x960, at961)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x960)), at961, "not integer")?;
                refuse(below(x960, 0), at961, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x960, at961)?;
            }
            "env" => {
                refuse(!(x960.is_object()), at961, "not object")?;
                refuse(fields_above(x960, 128), at961, "more than 128 fields")?;
                for (k967, x968) in x960.as_object().into_iter().flatten() {
                    let at969 = &At::Key(at961, k967);
                    refuse(!(x968.is_string()), at969, "not string")?;
                    refuse(
                        chars_above(x968, 32768),
                        at969,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at961.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k970, x971) in v.as_object().into_iter().flatten() {
        let at972 = &At::Key(at, k970);
        match k970.as_str() {
            "nodes" => {
                refuse(!(x971.is_array()), at972, "not array")?;
                for (i, x973) in x971.as_array().into_iter().flatten().enumerate() {
                    let at974 = &At::Index(at972, i);
                    check_node_heard(x973, at974)?;
                }
            }
            _ => {
                return at972.fail("unknown field");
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
    for (k975, x976) in v.as_object().into_iter().flatten() {
        let at977 = &At::Key(at, k975);
        match k975.as_str() {
            "name" => {
                check_origin_object_name(x976, at977)?;
            }
            "copy" => {
                check_copy_id(x976, at977)?;
            }
            "new" => {
                refuse(!(x976.is_boolean()), at977, "not boolean")?;
            }
            _ => {
                return at977.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k978, x979) in v.as_object().into_iter().flatten() {
        let at980 = &At::Key(at, k978);
        match k978.as_str() {
            "reached" => {
                refuse(!(x979.is_array()), at980, "not array")?;
                for (i, x981) in x979.as_array().into_iter().flatten().enumerate() {
                    let at982 = &At::Index(at980, i);
                    check_origin_object_key(x981, at982)?;
                }
            }
            _ => {
                return at980.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k983, x984) in v.as_object().into_iter().flatten() {
        let at985 = &At::Key(at, k983);
        match k983.as_str() {
            "keys" => {
                refuse(!(x984.is_array()), at985, "not array")?;
                refuse(items_above(x984, 1000), at985, "more than 1000 items")?;
                for (i, x986) in x984.as_array().into_iter().flatten().enumerate() {
                    let at987 = &At::Index(at985, i);
                    check_origin_object_key(x986, at987)?;
                }
            }
            _ => {
                return at985.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k988, x989) in v.as_object().into_iter().flatten() {
        let at990 = &At::Key(at, k988);
        match k988.as_str() {
            "operations" => {
                refuse(!(x989.is_array()), at990, "not array")?;
                for (i, x991) in x989.as_array().into_iter().flatten().enumerate() {
                    let at992 = &At::Index(at990, i);
                    check_internal_operation_view(x991, at992)?;
                }
            }
            _ => {
                return at990.fail("unknown field");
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
    for (k993, x994) in v.as_object().into_iter().flatten() {
        let at995 = &At::Key(at, k993);
        match k993.as_str() {
            "operation_id" => {
                check_operation_id(x994, at995)?;
            }
            "tenant_id" => {
                check_tenant_id(x994, at995)?;
            }
            "idempotency_key" => {
                refuse(!(x994.is_string()), at995, "not string")?;
                refuse(chars_below(x994, 1), at995, "shorter than 1 characters")?;
                refuse(chars_above(x994, 256), at995, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x994, at995)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x994, at995).is_ok())
                    + usize::from(x994.is_null());
                refuse(
                    matched != 1,
                    at995,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x994, at995)?;
            }
            "requested_completion" => {
                check_requested_completion(x994, at995)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x994, at995).is_ok())
                    + usize::from(x994.is_null());
                refuse(
                    matched != 1,
                    at995,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x994, at995).is_ok())
                    + usize::from(x994.is_null());
                refuse(
                    matched != 1,
                    at995,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x994.is_array()), at995, "not array")?;
                for (i, x996) in x994.as_array().into_iter().flatten().enumerate() {
                    let at997 = &At::Index(at995, i);
                    check_internal_operation_child(x996, at997)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x994)), at995, "not integer")?;
            }
            _ => {
                return at995.fail("unknown field");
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
    for (k998, x999) in v.as_object().into_iter().flatten() {
        let at1000 = &At::Key(at, k998);
        match k998.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x999)), at1000, "not integer")?;
                refuse(below(x999, 1), at1000, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x999, at1000)?;
            }
            _ => {
                return at1000.fail("unknown field");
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
    for (k1001, x1002) in v.as_object().into_iter().flatten() {
        let at1003 = &At::Key(at, k1001);
        match k1001.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x1002)), at1003, "not integer")?;
                refuse(below(x1002, 0), at1003, "below 0")?;
            }
            "events" => {
                refuse(!(x1002.is_array()), at1003, "not array")?;
                for (i, x1004) in x1002.as_array().into_iter().flatten().enumerate() {
                    let at1005 = &At::Index(at1003, i);
                    check_operation_event(x1004, at1005)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x1002) || x1002.is_null()),
                    at1003,
                    "not integer or null",
                )?;
            }
            _ => {
                return at1003.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1006, x1007) in v.as_object().into_iter().flatten() {
        let at1008 = &At::Key(at, k1006);
        match k1006.as_str() {
            "error" => {
                check_internal_error(x1007, at1008)?;
            }
            "caller" => {
                check_node_instance_key(x1007, at1008)?;
            }
            _ => {
                return at1008.fail("unknown field");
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
    for (k1009, x1010) in v.as_object().into_iter().flatten() {
        let at1011 = &At::Key(at, k1009);
        match k1009.as_str() {
            "operation_id" => {
                check_operation_id(x1010, at1011)?;
            }
            "revision" => {
                refuse(!(is_integer(x1010)), at1011, "not integer")?;
                refuse(below(x1010, 0), at1011, "below 0")?;
            }
            _ => {
                return at1011.fail("unknown field");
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
    for (k1012, x1013) in v.as_object().into_iter().flatten() {
        let at1014 = &At::Key(at, k1012);
        match k1012.as_str() {
            "operation_id" => {
                check_operation_id(x1013, at1014)?;
            }
            "granted" => {
                refuse(!(x1013.is_boolean()), at1014, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1013.is_string()), at1014, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1013)), at1014, "not integer")?;
                refuse(below(x1013, 1), at1014, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1013)), at1014, "not integer")?;
            }
            _ => {
                return at1014.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k1015, x1016) in v.as_object().into_iter().flatten() {
        let at1017 = &At::Key(at, k1015);
        match k1015.as_str() {
            "holder" => {
                refuse(!(x1016.is_string()), at1017, "not string")?;
                refuse(chars_below(x1016, 1), at1017, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1016, 256),
                    at1017,
                    "longer than 256 characters",
                )?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x1016)), at1017, "not integer")?;
                refuse(below(x1016, 1), at1017, "below 1")?;
                refuse(above(x1016, 3600), at1017, "above 3600")?;
            }
            _ => {
                return at1017.fail("unknown field");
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
    for (k1018, x1019) in v.as_object().into_iter().flatten() {
        let at1020 = &At::Key(at, k1018);
        match k1018.as_str() {
            "operations" => {
                refuse(!(x1019.is_array()), at1020, "not array")?;
                refuse(items_above(x1019, 512), at1020, "more than 512 items")?;
                for (i, x1021) in x1019.as_array().into_iter().flatten().enumerate() {
                    let at1022 = &At::Index(at1020, i);
                    check_operation_known(x1021, at1022)?;
                }
            }
            _ => {
                return at1020.fail("unknown field");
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
    for (k1023, x1024) in v.as_object().into_iter().flatten() {
        let at1025 = &At::Key(at, k1023);
        match k1023.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1024)), at1025, "not integer")?;
                refuse(below(x1024, 1), at1025, "below 1")?;
            }
            "holder" => {
                refuse(!(x1024.is_string()), at1025, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1024)), at1025, "not integer")?;
                refuse(below(x1024, 1), at1025, "below 1")?;
            }
            "status" => {
                check_operation_status(x1024, at1025)?;
            }
            "phase" => {
                check_operation_phase(x1024, at1025)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1024, at1025).is_ok())
                    + usize::from(x1024.is_null());
                refuse(
                    matched != 1,
                    at1025,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1024, at1025).is_ok())
                    + usize::from(x1024.is_null());
                refuse(
                    matched != 1,
                    at1025,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1024.is_array()), at1025, "not array")?;
                for (i, x1026) in x1024.as_array().into_iter().flatten().enumerate() {
                    let at1027 = &At::Index(at1025, i);
                    check_internal_operation_child(x1026, at1027)?;
                }
            }
            "result" => {
                refuse(
                    !(x1024.is_object() || x1024.is_null()),
                    at1025,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1024, at1025).is_ok())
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

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1028, x1029) in v.as_object().into_iter().flatten() {
        let at1030 = &At::Key(at, k1028);
        match k1028.as_str() {
            "copies" => {
                refuse(!(x1029.is_array()), at1030, "not array")?;
                for (i, x1031) in x1029.as_array().into_iter().flatten().enumerate() {
                    let at1032 = &At::Index(at1030, i);
                    check_origin_copies_answer_copies_item(x1031, at1032)?;
                }
            }
            _ => {
                return at1030.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1033, x1034) in v.as_object().into_iter().flatten() {
        let at1035 = &At::Key(at, k1033);
        match k1033.as_str() {
            "name" => {
                refuse(!(x1034.is_string()), at1035, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1034.is_string() || x1034.is_null()),
                    at1035,
                    "not string or null",
                )?;
            }
            _ => {
                return at1035.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1036, x1037) in v.as_object().into_iter().flatten() {
        let at1038 = &At::Key(at, k1036);
        match k1036.as_str() {
            "names" => {
                refuse(!(x1037.is_array()), at1038, "not array")?;
                refuse(items_below(x1037, 1), at1038, "fewer than 1 items")?;
                refuse(items_above(x1037, 4096), at1038, "more than 4096 items")?;
                refuse(!unique(x1037), at1038, "items repeat")?;
                for (i, x1039) in x1037.as_array().into_iter().flatten().enumerate() {
                    let at1040 = &At::Index(at1038, i);
                    refuse(!(x1039.is_string()), at1040, "not string")?;
                    refuse(chars_below(x1039, 1), at1040, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1038.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copy_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 256), at, "longer than 256 characters")?;
    refuse(!fits(&RE_17, v), at, "does not match ^(objects|roots)/")?;
    Ok(())
}

fn check_origin_copy_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1041, x1042) in v.as_object().into_iter().flatten() {
        let at1043 = &At::Key(at, k1041);
        match k1041.as_str() {
            "keys" => {
                refuse(!(x1042.is_array()), at1043, "not array")?;
                for (i, x1044) in x1042.as_array().into_iter().flatten().enumerate() {
                    let at1045 = &At::Index(at1043, i);
                    check_origin_copy_key(x1044, at1045)?;
                }
            }
            "next" => {
                let matched = usize::from(check_origin_copy_key(x1042, at1043).is_ok())
                    + usize::from(x1042.is_null());
                refuse(
                    matched != 1,
                    at1043,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1043.fail("unknown field");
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

fn check_origin_missing_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "lost"), at, "missing field lost")?;
    for (k1046, x1047) in v.as_object().into_iter().flatten() {
        let at1048 = &At::Key(at, k1046);
        match k1046.as_str() {
            "lost" => {
                refuse(!(is_integer(x1047)), at1048, "not integer")?;
                refuse(below(x1047, 0), at1048, "below 0")?;
            }
            _ => {
                return at1048.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_missing_copies(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1049, x1050) in v.as_object().into_iter().flatten() {
        let at1051 = &At::Key(at, k1049);
        match k1049.as_str() {
            "keys" => {
                refuse(!(x1050.is_array()), at1051, "not array")?;
                refuse(items_below(x1050, 1), at1051, "fewer than 1 items")?;
                refuse(items_above(x1050, 256), at1051, "more than 256 items")?;
                refuse(!unique(x1050), at1051, "items repeat")?;
                for (i, x1052) in x1050.as_array().into_iter().flatten().enumerate() {
                    let at1053 = &At::Index(at1051, i);
                    check_origin_copy_key(x1052, at1053)?;
                }
            }
            _ => {
                return at1051.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_object_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_18, v),
        at,
        "does not match ^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$",
    )?;
    Ok(())
}

fn check_origin_object_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_19, v),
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
    for (k1054, x1055) in v.as_object().into_iter().flatten() {
        let at1056 = &At::Key(at, k1054);
        match k1054.as_str() {
            "root" => {
                check_blob_digest(x1055, at1056)?;
            }
            "holders" => {
                refuse(!(x1055.is_array()), at1056, "not array")?;
                refuse(items_below(x1055, 1), at1056, "fewer than 1 items")?;
                refuse(items_above(x1055, 16), at1056, "more than 16 items")?;
                refuse(!unique(x1055), at1056, "items repeat")?;
                for (i, x1057) in x1055.as_array().into_iter().flatten().enumerate() {
                    let at1058 = &At::Index(at1056, i);
                    check_node_instance_key(x1057, at1058)?;
                }
            }
            _ => {
                return at1056.fail("unknown field");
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
    for (k1059, x1060) in v.as_object().into_iter().flatten() {
        let at1061 = &At::Key(at, k1059);
        match k1059.as_str() {
            "instance" => {
                check_node_instance_key(x1060, at1061)?;
            }
            "endpoint_id" => {
                refuse(!(x1060.is_string()), at1061, "not string")?;
                refuse(chars_below(x1060, 1), at1061, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1060, 256),
                    at1061,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1060.is_array()), at1061, "not array")?;
                refuse(items_above(x1060, 32), at1061, "more than 32 items")?;
                for (i, x1062) in x1060.as_array().into_iter().flatten().enumerate() {
                    let at1063 = &At::Index(at1061, i);
                    refuse(!(x1062.is_string()), at1063, "not string")?;
                }
            }
            _ => {
                return at1061.fail("unknown field");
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
    for (k1064, x1065) in v.as_object().into_iter().flatten() {
        let at1066 = &At::Key(at, k1064);
        match k1064.as_str() {
            "kind" => {
                refuse(!(x1065.is_string()), at1066, "not string")?;
                refuse(
                    !(matches!(x1065.as_str(), Some("pending"))),
                    at1066,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1065, at1066)?;
            }
            "tenancy" => {
                check_tenancy(x1065, at1066)?;
            }
            "operation_id" => {
                check_operation_id(x1065, at1066)?;
            }
            _ => {
                return at1066.fail("unknown field");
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
    for (k1067, x1068) in v.as_object().into_iter().flatten() {
        let at1069 = &At::Key(at, k1067);
        match k1067.as_str() {
            "artifact_id" => {
                check_artifact_id(x1068, at1069)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1068, at1069)?;
            }
            "source" => {
                check_node_instance_key(x1068, at1069)?;
            }
            "resume_mode" => {
                check_resume_mode(x1068, at1069)?;
            }
            "operation_id" => {
                check_operation_id(x1068, at1069)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1068)), at1069, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1068)), at1069, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1068.is_boolean()), at1069, "not boolean")?;
            }
            _ => {
                return at1069.fail("unknown field");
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
    for (k1070, x1071) in v.as_object().into_iter().flatten() {
        let at1072 = &At::Key(at, k1070);
        match k1070.as_str() {
            "role" => {
                check_published_image_role(x1071, at1072)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1071, at1072)?;
            }
            "filesystem" => {
                check_template_filesystem(x1071, at1072)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1071, at1072).is_ok())
                    + usize::from(x1071.is_null());
                refuse(
                    matched != 1,
                    at1072,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1072.fail("unknown field");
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
    for (k1073, x1074) in v.as_object().into_iter().flatten() {
        let at1075 = &At::Key(at, k1073);
        match k1073.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1074, at1075)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1074, at1075)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1074)), at1075, "not integer")?;
                refuse(below(x1074, 1), at1075, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1074)), at1075, "not integer")?;
                refuse(below(x1074, 128), at1075, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1074, at1075)?;
            }
            _ => {
                return at1075.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1076, x1077) in v.as_object().into_iter().flatten() {
        let at1078 = &At::Key(at, k1076);
        match k1076.as_str() {
            "digest" => {
                check_node_image_digest(x1077, at1078)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1077)), at1078, "not integer")?;
                refuse(below(x1077, 1), at1078, "below 1")?;
            }
            "copy" => {
                refuse(!(x1077.is_string()), at1078, "not string")?;
                refuse(!fits(&RE_4, x1077), at1078, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1078.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1079, x1080) in v.as_object().into_iter().flatten() {
        let at1081 = &At::Key(at, k1079);
        match k1079.as_str() {
            "toolkits" => {
                refuse(!(x1080.is_array()), at1081, "not array")?;
                for (i, x1082) in x1080.as_array().into_iter().flatten().enumerate() {
                    let at1083 = &At::Index(at1081, i);
                    check_pushed_toolkit(x1082, at1083)?;
                }
            }
            _ => {
                return at1081.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1084) in v.as_array().into_iter().flatten().enumerate() {
        let at1085 = &At::Index(at, i);
        check_remote_memory_backend(x1084, at1085)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1086) in v.as_array().into_iter().flatten().enumerate() {
        let at1087 = &At::Index(at, i);
        check_rootfs_realization(x1086, at1087)?;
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
    for (k1088, x1089) in v.as_object().into_iter().flatten() {
        let at1090 = &At::Key(at, k1088);
        match k1088.as_str() {
            "publication_root" => {
                refuse(!(x1089.is_boolean()), at1090, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1089.is_boolean()), at1090, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1089.is_string()), at1090, "not string")?;
                refuse(!fits(&RE_1, x1089), at1090, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1089.is_array()), at1090, "not array")?;
                refuse(items_above(x1089, 8), at1090, "more than 8 items")?;
                for (i, x1091) in x1089.as_array().into_iter().flatten().enumerate() {
                    let at1092 = &At::Index(at1090, i);
                    check_range_provider_hint(x1091, at1092)?;
                }
            }
            "partial" => {
                refuse(!(x1089.is_boolean()), at1090, "not boolean")?;
                refuse(!(x1089.as_bool() == Some(true)), at1090, "not true")?;
            }
            _ => {
                return at1090.fail("unknown field");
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
    for (k1093, x1094) in v.as_object().into_iter().flatten() {
        let at1095 = &At::Key(at, k1093);
        match k1093.as_str() {
            "publication_root" => {
                refuse(!(x1094.is_boolean()), at1095, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1094.is_boolean()), at1095, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1094, at1095).is_ok())
                    + usize::from(x1094.is_null());
                refuse(
                    matched != 1,
                    at1095,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1094.is_string()), at1095, "not string")?;
                refuse(!fits(&RE_1, x1094), at1095, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1094, at1095).is_ok())
                    + usize::from(x1094.is_null());
                refuse(
                    matched != 1,
                    at1095,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1094.is_string()), at1095, "not string")?;
                refuse(chars_below(x1094, 1), at1095, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1094, 240),
                    at1095,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1094, at1095).is_ok())
                    + usize::from(x1094.is_null());
                refuse(
                    matched != 1,
                    at1095,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1095.fail("unknown field");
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
    for (k1096, x1097) in v.as_object().into_iter().flatten() {
        let at1098 = &At::Key(at, k1096);
        match k1096.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1097.is_string()), at1098, "not string")?;
                refuse(chars_below(x1097, 1), at1098, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1097, 256),
                    at1098,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1097.is_string() || x1097.is_null()),
                    at1098,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1097, 256),
                    at1098,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1097.is_string() || x1097.is_null()),
                    at1098,
                    "not string or null",
                )?;
                refuse(chars_above(x1097, 64), at1098, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1097.is_array()), at1098, "not array")?;
                refuse(items_above(x1097, 64), at1098, "more than 64 items")?;
                for (i, x1099) in x1097.as_array().into_iter().flatten().enumerate() {
                    let at1100 = &At::Index(at1098, i);
                    check_range_discovery_interest(x1099, at1100)?;
                }
            }
            _ => {
                return at1098.fail("unknown field");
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
    for (k1101, x1102) in v.as_object().into_iter().flatten() {
        let at1103 = &At::Key(at, k1101);
        match k1101.as_str() {
            "members_generation" => {
                refuse(!(x1102.is_string()), at1103, "not string")?;
                refuse(chars_below(x1102, 1), at1103, "shorter than 1 characters")?;
                refuse(chars_above(x1102, 64), at1103, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1102)), at1103, "not integer")?;
                refuse(below(x1102, 0), at1103, "below 0")?;
            }
            "members" => {
                refuse(!(x1102.is_array()), at1103, "not array")?;
                refuse(items_above(x1102, 256), at1103, "more than 256 items")?;
                for (i, x1104) in x1102.as_array().into_iter().flatten().enumerate() {
                    let at1105 = &At::Index(at1103, i);
                    check_range_peer_member(x1104, at1105)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1102.is_string() || x1102.is_null()),
                    at1103,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1102, 256),
                    at1103,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1102.is_array()), at1103, "not array")?;
                refuse(items_above(x1102, 64), at1103, "more than 64 items")?;
                for (i, x1106) in x1102.as_array().into_iter().flatten().enumerate() {
                    let at1107 = &At::Index(at1103, i);
                    check_range_discovery_coverage(x1106, at1107)?;
                }
            }
            _ => {
                return at1103.fail("unknown field");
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
    for (k1108, x1109) in v.as_object().into_iter().flatten() {
        let at1110 = &At::Key(at, k1108);
        match k1108.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1109, at1110)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1109)), at1110, "not integer")?;
                refuse(below(x1109, 0), at1110, "below 0")?;
            }
            _ => {
                return at1110.fail("unknown field");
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
    for (k1111, x1112) in v.as_object().into_iter().flatten() {
        let at1113 = &At::Key(at, k1111);
        match k1111.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1112, at1113)?;
            }
            "direct_addresses" => {
                refuse(!(x1112.is_array()), at1113, "not array")?;
                refuse(items_above(x1112, 32), at1113, "more than 32 items")?;
                for (i, x1114) in x1112.as_array().into_iter().flatten().enumerate() {
                    let at1115 = &At::Index(at1113, i);
                    refuse(!(x1114.is_string()), at1115, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1112.is_string()), at1113, "not string")?;
                refuse(
                    !fits(&RE_20, x1112),
                    at1113,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1112.is_string()), at1113, "not string")?;
                refuse(
                    !fits(&RE_20, x1112),
                    at1113,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 0), at1113, "below 0")?;
            }
            _ => {
                return at1113.fail("unknown field");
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
    for (k1116, x1117) in v.as_object().into_iter().flatten() {
        let at1118 = &At::Key(at, k1116);
        match k1116.as_str() {
            "artifact_id" => {
                check_artifact_id(x1117, at1118)?;
            }
            "kind" => {
                check_artifact_kind(x1117, at1118)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1117, at1118)?;
            }
            "tenant_id" => {
                check_tenant_id(x1117, at1118)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1117.is_string()), at1118, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1117.is_string()), at1118, "not string")?;
                refuse(chars_below(x1117, 1), at1118, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1117, at1118)?;
            }
            "agent_wire" => {
                check_agent_wire(x1117, at1118)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1117, at1118).is_ok())
                    + usize::from(x1117.is_null());
                refuse(
                    matched != 1,
                    at1118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1117, at1118)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1117) || x1117.is_null()),
                    at1118,
                    "not integer or null",
                )?;
                refuse(below(x1117, 1), at1118, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1117) || x1117.is_null()),
                    at1118,
                    "not integer or null",
                )?;
                refuse(below(x1117, 1), at1118, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1117) || x1117.is_null()),
                    at1118,
                    "not integer or null",
                )?;
                refuse(below(x1117, 1), at1118, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
                refuse(below(x1117, 1), at1118, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1117.is_string()), at1118, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1117)), at1118, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1117, at1118).is_ok())
                    + usize::from(x1117.is_null());
                refuse(
                    matched != 1,
                    at1118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1117, at1118).is_ok())
                    + usize::from(x1117.is_null());
                refuse(
                    matched != 1,
                    at1118,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1117.is_array()), at1118, "not array")?;
                refuse(items_above(x1117, 8), at1118, "more than 8 items")?;
                for (i, x1119) in x1117.as_array().into_iter().flatten().enumerate() {
                    let at1120 = &At::Index(at1118, i);
                    check_peer_holder(x1119, at1120)?;
                }
            }
            _ => {
                return at1118.fail("unknown field");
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
    for (k1121, x1122) in v.as_object().into_iter().flatten() {
        let at1123 = &At::Key(at, k1121);
        match k1121.as_str() {
            "cell_id" => {
                refuse(!(x1122.is_string()), at1123, "not string")?;
            }
            "granted" => {
                refuse(!(x1122.is_boolean()), at1123, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1122.is_string()), at1123, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1122)), at1123, "not integer")?;
                refuse(below(x1122, 1), at1123, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1122)), at1123, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1122)), at1123, "not integer")?;
            }
            _ => {
                return at1123.fail("unknown field");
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
    for (k1124, x1125) in v.as_object().into_iter().flatten() {
        let at1126 = &At::Key(at, k1124);
        match k1124.as_str() {
            "holder" => {
                refuse(!(x1125.is_string()), at1126, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1125)), at1126, "not integer")?;
                refuse(below(x1125, 1), at1126, "below 1")?;
                refuse(above(x1125, 300), at1126, "above 300")?;
            }
            "release" => {
                refuse(!(x1125.is_boolean()), at1126, "not boolean")?;
            }
            _ => {
                return at1126.fail("unknown field");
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
    for (k1127, x1128) in v.as_object().into_iter().flatten() {
        let at1129 = &At::Key(at, k1127);
        match k1127.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1128, at1129)?;
            }
            "tenancy" => {
                check_tenancy(x1128, at1129)?;
            }
            "operation_id" => {
                check_operation_id(x1128, at1129)?;
            }
            _ => {
                return at1129.fail("unknown field");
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
    for (k1130, x1131) in v.as_object().into_iter().flatten() {
        let at1132 = &At::Key(at, k1130);
        match k1130.as_str() {
            "artifact_id" => {
                check_artifact_id(x1131, at1132)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1131, at1132)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1131.is_string()), at1132, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1131.is_string()), at1132, "not string")?;
                refuse(chars_below(x1131, 1), at1132, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1131, at1132)?;
            }
            "agent_wire" => {
                check_agent_wire(x1131, at1132)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1131, at1132)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
                refuse(below(x1131, 1), at1132, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
                refuse(below(x1131, 1), at1132, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
                refuse(below(x1131, 1), at1132, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
                refuse(below(x1131, 1), at1132, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1131.is_string()), at1132, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1131, at1132).is_ok())
                    + usize::from(x1131.is_null());
                refuse(
                    matched != 1,
                    at1132,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1131, at1132).is_ok())
                    + usize::from(x1131.is_null());
                refuse(
                    matched != 1,
                    at1132,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1132.fail("unknown field");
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
    for (k1133, x1134) in v.as_object().into_iter().flatten() {
        let at1135 = &At::Key(at, k1133);
        match k1133.as_str() {
            "runtime" => {
                check_template_runtime(x1134, at1135)?;
            }
            "artifact_id" => {
                check_artifact_id(x1134, at1135)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1134, at1135)?;
            }
            "origin" => {
                refuse(!(x1134.is_string()), at1135, "not string")?;
                refuse(chars_below(x1134, 1), at1135, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1134, 128),
                    at1135,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1134.is_string()), at1135, "not string")?;
                refuse(chars_below(x1134, 1), at1135, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1134.is_array()), at1135, "not array")?;
                refuse(items_above(x1134, 4096), at1135, "more than 4096 items")?;
                for (i, x1136) in x1134.as_array().into_iter().flatten().enumerate() {
                    let at1137 = &At::Index(at1135, i);
                    check_object_copy_ref(x1136, at1137)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1134.is_array()), at1135, "not array")?;
                refuse(items_above(x1134, 5), at1135, "more than 5 items")?;
                for (i, x1138) in x1134.as_array().into_iter().flatten().enumerate() {
                    let at1139 = &At::Index(at1135, i);
                    refuse(!(x1138.is_object()), at1139, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1134, at1135)?;
            }
            "startups" => {
                refuse(!(x1134.is_array()), at1135, "not array")?;
                refuse(items_above(x1134, 8), at1135, "more than 8 items")?;
                for (i, x1140) in x1134.as_array().into_iter().flatten().enumerate() {
                    let at1141 = &At::Index(at1135, i);
                    check_registered_startup_ref(x1140, at1141)?;
                }
            }
            "level" => {
                check_distribution_level(x1134, at1135)?;
            }
            "flat_disk" => {
                refuse(!(x1134.is_boolean()), at1135, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1134.is_boolean()), at1135, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1134, at1135)?;
            }
            "kernel" => {
                check_tools_kernel(x1134, at1135)?;
            }
            "mount_slots" => {
                refuse(!(x1134.is_array()), at1135, "not array")?;
                refuse(items_above(x1134, 16), at1135, "more than 16 items")?;
                for (i, x1142) in x1134.as_array().into_iter().flatten().enumerate() {
                    let at1143 = &At::Index(at1135, i);
                    check_template_mount_slot(x1142, at1143)?;
                }
            }
            "start_vm" => {
                check_template_start_vm(x1134, at1135)?;
            }
            _ => {
                return at1135.fail("unknown field");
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
    for (i, x1144) in v.as_array().into_iter().flatten().enumerate() {
        let at1145 = &At::Index(at, i);
        check_remote_memory_backend(x1144, at1145)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1146, x1147) in v.as_object().into_iter().flatten() {
        let at1148 = &At::Key(at, k1146);
        match k1146.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1147, at1148)?;
            }
            "stale" => {
                refuse(!(x1147.is_array()), at1148, "not array")?;
                refuse(items_above(x1147, 4096), at1148, "more than 4096 items")?;
                for (i, x1149) in x1147.as_array().into_iter().flatten().enumerate() {
                    let at1150 = &At::Index(at1148, i);
                    check_origin_object_name(x1149, at1150)?;
                }
            }
            _ => {
                return at1148.fail("unknown field");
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
    for (k1151, x1152) in v.as_object().into_iter().flatten() {
        let at1153 = &At::Key(at, k1151);
        match k1151.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1152, at1153)?;
            }
            "tenancy" => {
                check_tenancy(x1152, at1153)?;
            }
            "round" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
                refuse(below(x1152, 1), at1153, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1152, at1153)?;
            }
            "artifact" => {
                check_archive_artifact(x1152, at1153)?;
            }
            "resume_mode" => {
                check_resume_mode(x1152, at1153)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1152, at1153)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1152)), at1153, "not integer")?;
            }
            _ => {
                return at1153.fail("unknown field");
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
    for (k1154, x1155) in v.as_object().into_iter().flatten() {
        let at1156 = &At::Key(at, k1154);
        match k1154.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1155, at1156)?;
            }
            _ => {
                return at1156.fail("unknown field");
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
    for (k1157, x1158) in v.as_object().into_iter().flatten() {
        let at1159 = &At::Key(at, k1157);
        match k1157.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1158, at1159)?;
            }
            "tenancy" => {
                check_tenancy(x1158, at1159)?;
            }
            _ => {
                return at1159.fail("unknown field");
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
    for (k1160, x1161) in v.as_object().into_iter().flatten() {
        let at1162 = &At::Key(at, k1160);
        match k1160.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 1), at1162, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 1), at1162, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 1), at1162, "below 1")?;
            }
            "scratch_mib" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 1), at1162, "below 1")?;
            }
            _ => {
                return at1162.fail("unknown field");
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
    for (k1163, x1164) in v.as_object().into_iter().flatten() {
        let at1165 = &At::Key(at, k1163);
        match k1163.as_str() {
            "operation_id" => {
                refuse(!(x1164.is_string()), at1165, "not string")?;
                refuse(!fits(&RE_4, x1164), at1165, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1164.is_string()), at1165, "not string")?;
                refuse(!fits(&RE_4, x1164), at1165, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1164)), at1165, "not integer")?;
                refuse(below(x1164, 0), at1165, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1164)), at1165, "not integer")?;
                refuse(below(x1164, 0), at1165, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1164)), at1165, "not integer")?;
                refuse(below(x1164, 100), at1165, "below 100")?;
                refuse(above(x1164, 1860000), at1165, "above 1860000")?;
            }
            _ => {
                return at1165.fail("unknown field");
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
    for (k1166, x1167) in v.as_object().into_iter().flatten() {
        let at1168 = &At::Key(at, k1166);
        match k1166.as_str() {
            "family" => {
                refuse(!(x1167.is_string()), at1168, "not string")?;
                refuse(chars_below(x1167, 1), at1168, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1167, 512),
                    at1168,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1167)), at1168, "not integer")?;
                refuse(below(x1167, 0), at1168, "below 0")?;
            }
            "virt" => {
                check_virt(x1167, at1168)?;
            }
            _ => {
                return at1168.fail("unknown field");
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
    for (k1169, x1170) in v.as_object().into_iter().flatten() {
        let at1171 = &At::Key(at, k1169);
        match k1169.as_str() {
            "command" => {
                refuse(!(x1170.is_string()), at1171, "not string")?;
                refuse(
                    !(matches!(x1170.as_str(), Some("resume"))),
                    at1171,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1170, at1171)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1170, at1171)?;
            }
            "target" => {
                check_node_instance_key(x1170, at1171)?;
            }
            "operation_id" => {
                check_operation_id(x1170, at1171)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1170)), at1171, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1170, at1171)?;
            }
            _ => {
                return at1171.fail("unknown field");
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

fn check_retired_incarnations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "incarnations"), at, "missing field incarnations")?;
    for (k1172, x1173) in v.as_object().into_iter().flatten() {
        let at1174 = &At::Key(at, k1172);
        match k1172.as_str() {
            "incarnations" => {
                refuse(!(x1173.is_array()), at1174, "not array")?;
                refuse(items_above(x1173, 256), at1174, "more than 256 items")?;
                for (i, x1175) in x1173.as_array().into_iter().flatten().enumerate() {
                    let at1176 = &At::Index(at1174, i);
                    check_node_instance_key(x1175, at1176)?;
                }
            }
            _ => {
                return at1174.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k1177, x1178) in v.as_object().into_iter().flatten() {
        let at1179 = &At::Key(at, k1177);
        match k1177.as_str() {
            "cell_id" => {
                refuse(!(x1178.is_string()), at1179, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1178)), at1179, "not integer")?;
                refuse(below(x1178, 1), at1179, "below 1")?;
            }
            "after" => {
                check_sandbox_id(x1178, at1179)?;
            }
            _ => {
                return at1179.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_settled(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "ended"), at, "missing field ended")?;
    refuse(missing(v, "waiting"), at, "missing field waiting")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    refuse(missing(v, "settled"), at, "missing field settled")?;
    for (k1180, x1181) in v.as_object().into_iter().flatten() {
        let at1182 = &At::Key(at, k1180);
        match k1180.as_str() {
            "ended" => {
                refuse(!(is_integer(x1181)), at1182, "not integer")?;
                refuse(below(x1181, 0), at1182, "below 0")?;
            }
            "waiting" => {
                refuse(!(is_integer(x1181)), at1182, "not integer")?;
                refuse(below(x1181, 0), at1182, "below 0")?;
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1181, at1182).is_ok())
                    + usize::from(x1181.is_null());
                refuse(
                    matched != 1,
                    at1182,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "settled" => {
                refuse(!(x1181.is_boolean()), at1182, "not boolean")?;
            }
            _ => {
                return at1182.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_revert_anchor_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "command"), at, "missing field command")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k1183, x1184) in v.as_object().into_iter().flatten() {
        let at1185 = &At::Key(at, k1183);
        match k1183.as_str() {
            "command" => {
                refuse(!(x1184.is_string()), at1185, "not string")?;
                refuse(
                    !(matches!(x1184.as_str(), Some("revert"))),
                    at1185,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1184, at1185)?;
            }
            "tenancy" => {
                check_tenancy(x1184, at1185)?;
            }
            "operation_id" => {
                check_operation_id(x1184, at1185)?;
            }
            _ => {
                return at1185.fail("unknown field");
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
    for (k1186, x1187) in v.as_object().into_iter().flatten() {
        let at1188 = &At::Key(at, k1186);
        match k1186.as_str() {
            "layers" => {
                refuse(!(is_integer(x1187)), at1188, "not integer")?;
                refuse(below(x1187, 0), at1188, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1187, at1188)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1187)), at1188, "not integer")?;
                refuse(below(x1187, 1), at1188, "below 1")?;
            }
            _ => {
                return at1188.fail("unknown field");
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
    for (k1189, x1190) in v.as_object().into_iter().flatten() {
        let at1191 = &At::Key(at, k1189);
        match k1189.as_str() {
            "document_digest" => {
                check_manifest_digest(x1190, at1191)?;
            }
            _ => {
                return at1191.fail("unknown field");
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
    for (i, x1192) in v.as_array().into_iter().flatten().enumerate() {
        let at1193 = &At::Index(at, i);
        check_rootfs_realization(x1192, at1193)?;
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
    for (k1194, x1195) in v.as_object().into_iter().flatten() {
        let at1196 = &At::Key(at, k1194);
        match k1194.as_str() {
            "anchors" => {
                refuse(!(x1195.is_array()), at1196, "not array")?;
                for (i, x1197) in x1195.as_array().into_iter().flatten().enumerate() {
                    let at1198 = &At::Index(at1196, i);
                    check_sandbox_anchor(x1197, at1198)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1195, at1196).is_ok())
                    + usize::from(x1195.is_null());
                refuse(
                    matched != 1,
                    at1196,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1196.fail("unknown field");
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
    for (k1199, x1200) in v.as_object().into_iter().flatten() {
        let at1201 = &At::Key(at, k1199);
        match k1199.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1200, at1201)?;
            }
            "samples" => {
                refuse(!(x1200.is_array()), at1201, "not array")?;
                for (i, x1202) in x1200.as_array().into_iter().flatten().enumerate() {
                    let at1203 = &At::Index(at1201, i);
                    check_sandbox_diagnostics_sample(x1202, at1203)?;
                }
            }
            "truncated" => {
                refuse(!(x1200.is_boolean()), at1201, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1200.is_array()), at1201, "not array")?;
                for (i, x1204) in x1200.as_array().into_iter().flatten().enumerate() {
                    let at1205 = &At::Index(at1201, i);
                    check_sandbox_sentry_report(x1204, at1205)?;
                }
            }
            _ => {
                return at1201.fail("unknown field");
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
    for (k1206, x1207) in v.as_object().into_iter().flatten() {
        let at1208 = &At::Key(at, k1206);
        match k1206.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 1), at1208, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 1), at1208, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 1), at1208, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1207, at1208)?;
            }
            "template_ref" => {
                refuse(!(x1207.is_string()), at1208, "not string")?;
            }
            _ => {
                return at1208.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1209, x1210) in v.as_object().into_iter().flatten() {
        let at1211 = &At::Key(at, k1209);
        match k1209.as_str() {
            "enabled" => {
                refuse(!(x1210.is_boolean()), at1211, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 1), at1211, "below 1")?;
                refuse(above(x1210, 60), at1211, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 1), at1211, "below 1")?;
                refuse(above(x1210, 32), at1211, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1210)), at1211, "not integer")?;
                refuse(below(x1210, 0), at1211, "below 0")?;
                refuse(above(x1210, 100), at1211, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1210.is_boolean()), at1211, "not boolean")?;
            }
            _ => {
                return at1211.fail("unknown field");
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
    for (k1212, x1213) in v.as_object().into_iter().flatten() {
        let at1214 = &At::Key(at, k1212);
        match k1212.as_str() {
            "execution_id" => {
                refuse(!(x1213.is_string()), at1214, "not string")?;
                refuse(!fits(&RE_4, x1213), at1214, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1213)), at1214, "not integer")?;
                refuse(below(x1213, 0), at1214, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1213, at1214)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1213, at1214)?;
            }
            _ => {
                return at1214.fail("unknown field");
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
                    | "expiry_pause_refused"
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
    for (k1215, x1216) in v.as_object().into_iter().flatten() {
        let at1217 = &At::Key(at, k1215);
        match k1215.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1216)), at1217, "not integer")?;
                refuse(below(x1216, 0), at1217, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1216.is_number()), at1217, "not number")?;
                refuse(below(x1216, 0), at1217, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1216)), at1217, "not integer")?;
                refuse(below(x1216, 0), at1217, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1216)), at1217, "not integer")?;
                refuse(below(x1216, 0), at1217, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1216)), at1217, "not integer")?;
                refuse(below(x1216, 0), at1217, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1216)), at1217, "not integer")?;
                refuse(below(x1216, 0), at1217, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1216)), at1217, "not integer")?;
                refuse(below(x1216, 0), at1217, "below 0")?;
            }
            _ => {
                return at1217.fail("unknown field");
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
    for (k1218, x1219) in v.as_object().into_iter().flatten() {
        let at1220 = &At::Key(at, k1218);
        match k1218.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1219.is_array()), at1220, "not array")?;
                refuse(items_above(x1219, 32), at1220, "more than 32 items")?;
                for (i, x1221) in x1219.as_array().into_iter().flatten().enumerate() {
                    let at1222 = &At::Index(at1220, i);
                    check_guest_oom_kill(x1221, at1222)?;
                }
            }
            "supervised" => {
                refuse(!(x1219.is_array()), at1220, "not array")?;
                refuse(items_above(x1219, 32), at1220, "more than 32 items")?;
                for (i, x1223) in x1219.as_array().into_iter().flatten().enumerate() {
                    let at1224 = &At::Index(at1220, i);
                    check_guest_supervised_command(x1223, at1224)?;
                }
            }
            "hooks" => {
                refuse(!(x1219.is_array()), at1220, "not array")?;
                refuse(items_above(x1219, 2), at1220, "more than 2 items")?;
                for (i, x1225) in x1219.as_array().into_iter().flatten().enumerate() {
                    let at1226 = &At::Index(at1220, i);
                    check_guest_hook_run(x1225, at1226)?;
                }
            }
            _ => {
                return at1220.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1227, x1228) in v.as_object().into_iter().flatten() {
        let at1229 = &At::Key(at, k1227);
        match k1227.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1228)), at1229, "not integer")?;
                refuse(below(x1228, 0), at1229, "below 0")?;
            }
            _ => {
                return at1229.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_21, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1230, x1231) in v.as_object().into_iter().flatten() {
        let at1232 = &At::Key(at, k1230);
        match k1230.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1231, at1232).is_ok())
                    + usize::from(x1231.is_null());
                refuse(
                    matched != 1,
                    at1232,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1231, at1232).is_ok())
                    + usize::from(x1231.is_null());
                refuse(
                    matched != 1,
                    at1232,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x1231, at1232).is_ok())
                    + usize::from(x1231.is_null());
                refuse(
                    matched != 1,
                    at1232,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1232.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1233, x1234) in v.as_object().into_iter().flatten() {
        let at1235 = &At::Key(at, k1233);
        match k1233.as_str() {
            "early_kill" => {
                refuse(!(x1234.is_boolean()), at1235, "not boolean")?;
            }
            _ => {
                return at1235.fail("unknown field");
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
    for (k1236, x1237) in v.as_object().into_iter().flatten() {
        let at1238 = &At::Key(at, k1236);
        match k1236.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1237)), at1238, "not integer")?;
                refuse(below(x1237, 0), at1238, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1237)), at1238, "not integer")?;
                refuse(below(x1237, 0), at1238, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1237)), at1238, "not integer")?;
                refuse(below(x1237, 0), at1238, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1237)), at1238, "not integer")?;
                refuse(below(x1237, 0), at1238, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1237)), at1238, "not integer")?;
                refuse(below(x1237, 0), at1238, "below 0")?;
            }
            _ => {
                return at1238.fail("unknown field");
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
    for (k1239, x1240) in v.as_object().into_iter().flatten() {
        let at1241 = &At::Key(at, k1239);
        match k1239.as_str() {
            "template_ref" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(chars_below(x1240, 1), at1241, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1240, 256),
                    at1241,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1240, at1241)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x1240, at1241)?;
            }
            "backend" => {
                check_node_backend(x1240, at1241)?;
            }
            "cpu_template" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(chars_below(x1240, 1), at1241, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1240, at1241)?;
            }
            "class" => {
                check_sandbox_class(x1240, at1241)?;
            }
            "limits" => {
                check_sandbox_limits(x1240, at1241)?;
            }
            "labels" => {
                refuse(!(x1240.is_object()), at1241, "not object")?;
                for (k1242, x1243) in x1240.as_object().into_iter().flatten() {
                    let at1244 = &At::Key(at1241, k1242);
                    refuse(!(x1243.is_string()), at1244, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1240, at1241)?;
            }
            "effective_network" => {
                check_node_effective_network(x1240, at1241)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
                refuse(below(x1240, 0), at1241, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
                refuse(below(x1240, 0), at1241, "below 0")?;
                refuse(above(x1240, 4294967294), at1241, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1240, at1241)?;
            }
            "env" => {
                refuse(!(x1240.is_object()), at1241, "not object")?;
                refuse(fields_above(x1240, 256), at1241, "more than 256 fields")?;
                for (k1245, x1246) in x1240.as_object().into_iter().flatten() {
                    let at1247 = &At::Key(at1241, k1245);
                    refuse(!(x1246.is_string()), at1247, "not string")?;
                    refuse(
                        chars_above(x1246, 32768),
                        at1247,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1240)), at1241, "not integer")?;
                refuse(below(x1240, 1), at1241, "below 1")?;
                refuse(above(x1240, 32), at1241, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1240, at1241)?;
            }
            "mounts" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 64), at1241, "more than 64 items")?;
                for (i, x1248) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1249 = &At::Index(at1241, i);
                    check_node_mount_declaration(x1248, at1249)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1240, at1241)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 8), at1241, "more than 8 items")?;
                for (i, x1250) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1251 = &At::Index(at1241, i);
                    check_node_toolkit_mount(x1250, at1251)?;
                }
            }
            "export_path" => {
                refuse(!(x1240.is_string()), at1241, "not string")?;
                refuse(chars_below(x1240, 2), at1241, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1240, 4096),
                    at1241,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1240.is_array()), at1241, "not array")?;
                refuse(items_above(x1240, 16), at1241, "more than 16 items")?;
                for (i, x1252) in x1240.as_array().into_iter().flatten().enumerate() {
                    let at1253 = &At::Index(at1241, i);
                    check_node_export(x1252, at1253)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1240, at1241)?;
            }
            _ => {
                return at1241.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sdk_daemon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1254, x1255) in v.as_object().into_iter().flatten() {
        let at1256 = &At::Key(at, k1254);
        match k1254.as_str() {
            "user" => {
                refuse(!(x1255.is_string()), at1256, "not string")?;
                refuse(chars_below(x1255, 1), at1256, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1255, 256),
                    at1256,
                    "longer than 256 characters",
                )?;
            }
            "cwd" => {
                refuse(!(x1255.is_string()), at1256, "not string")?;
                refuse(chars_below(x1255, 1), at1256, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1255, 4096),
                    at1256,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1256.fail("unknown field");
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
    for (k1257, x1258) in v.as_object().into_iter().flatten() {
        let at1259 = &At::Key(at, k1257);
        match k1257.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1258, at1259)?;
            }
            "container" => {
                refuse(!(x1258.is_string()), at1259, "not string")?;
                refuse(
                    chars_above(x1258, 1024),
                    at1259,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1258.is_string()), at1259, "not string")?;
                refuse(
                    chars_above(x1258, 1048576),
                    at1259,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1258.is_string()), at1259, "not string")?;
                refuse(
                    chars_above(x1258, 65536),
                    at1259,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1258, at1259)?;
            }
            "error" => {
                refuse(!(x1258.is_string()), at1259, "not string")?;
                refuse(
                    chars_above(x1258, 1024),
                    at1259,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1259.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1260, x1261) in v.as_object().into_iter().flatten() {
        let at1262 = &At::Key(at, k1260);
        match k1260.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1261, at1262)?;
            }
            "sentries" => {
                refuse(!(x1261.is_array()), at1262, "not array")?;
                refuse(items_above(x1261, 64), at1262, "more than 64 items")?;
                for (i, x1263) in x1261.as_array().into_iter().flatten().enumerate() {
                    let at1264 = &At::Index(at1262, i);
                    check_sandbox_sentry_dump(x1263, at1264)?;
                }
            }
            _ => {
                return at1262.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1265, x1266) in v.as_object().into_iter().flatten() {
        let at1267 = &At::Key(at, k1265);
        match k1265.as_str() {
            "containers" => {
                refuse(!(x1266.is_array()), at1267, "not array")?;
                refuse(items_above(x1266, 64), at1267, "more than 64 items")?;
                for (i, x1268) in x1266.as_array().into_iter().flatten().enumerate() {
                    let at1269 = &At::Index(at1267, i);
                    refuse(!(x1268.is_string()), at1269, "not string")?;
                    refuse(
                        chars_above(x1268, 1024),
                        at1269,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1267.fail("unknown field");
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
    for (k1270, x1271) in v.as_object().into_iter().flatten() {
        let at1272 = &At::Key(at, k1270);
        match k1270.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
                refuse(below(x1271, 0), at1272, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1271)), at1272, "not integer")?;
                refuse(below(x1271, 0), at1272, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 1024), at1272, "more than 1024 items")?;
                for (i, x1273) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1274 = &At::Index(at1272, i);
                    check_sandbox_sentry_stuck(x1273, at1274)?;
                }
            }
            _ => {
                return at1272.fail("unknown field");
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
    for (k1275, x1276) in v.as_object().into_iter().flatten() {
        let at1277 = &At::Key(at, k1275);
        match k1275.as_str() {
            "name" => {
                refuse(!(x1276.is_string()), at1277, "not string")?;
                refuse(
                    chars_above(x1276, 128),
                    at1277,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1276.is_string()), at1277, "not string")?;
                refuse(
                    !(matches!(x1276.as_str(), Some("counter" | "gauge"))),
                    at1277,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1276.is_object()), at1277, "not object")?;
                for (k1278, x1279) in x1276.as_object().into_iter().flatten() {
                    let at1280 = &At::Key(at1277, k1278);
                    refuse(!(x1279.is_string()), at1280, "not string")?;
                    refuse(
                        chars_above(x1279, 256),
                        at1280,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1276)), at1277, "not integer")?;
                refuse(below(x1276, 0), at1277, "below 0")?;
            }
            _ => {
                return at1277.fail("unknown field");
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
    for (k1281, x1282) in v.as_object().into_iter().flatten() {
        let at1283 = &At::Key(at, k1281);
        match k1281.as_str() {
            "execution_id" => {
                refuse(!(x1282.is_string()), at1283, "not string")?;
                refuse(!fits(&RE_4, x1282), at1283, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1282)), at1283, "not integer")?;
                refuse(below(x1282, 0), at1283, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1282, at1283)?;
            }
            "container" => {
                refuse(!(x1282.is_string()), at1283, "not string")?;
                refuse(
                    chars_above(x1282, 1024),
                    at1283,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1282.is_string()), at1283, "not string")?;
                refuse(
                    chars_above(x1282, 65536),
                    at1283,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1282)), at1283, "not integer")?;
                refuse(below(x1282, 0), at1283, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1282.is_array()), at1283, "not array")?;
                refuse(items_above(x1282, 4096), at1283, "more than 4096 items")?;
                for (i, x1284) in x1282.as_array().into_iter().flatten().enumerate() {
                    let at1285 = &At::Index(at1283, i);
                    check_sandbox_sentry_metric(x1284, at1285)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1282, at1283)?;
            }
            "error" => {
                refuse(!(x1282.is_string()), at1283, "not string")?;
                refuse(
                    chars_above(x1282, 1024),
                    at1283,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1283.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1286, x1287) in v.as_object().into_iter().flatten() {
        let at1288 = &At::Key(at, k1286);
        match k1286.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
                refuse(below(x1287, 0), at1288, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
            }
            "comm" => {
                refuse(!(x1287.is_string()), at1288, "not string")?;
                refuse(chars_above(x1287, 64), at1288, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
                refuse(below(x1287, 0), at1288, "below 0")?;
            }
            "request" => {
                refuse(!(x1287.is_string()), at1288, "not string")?;
                refuse(chars_above(x1287, 64), at1288, "longer than 64 characters")?;
            }
            _ => {
                return at1288.fail("unknown field");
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
    for (k1289, x1290) in v.as_object().into_iter().flatten() {
        let at1291 = &At::Key(at, k1289);
        match k1289.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1290, at1291)?;
            }
            "execution_id" => {
                check_execution_id(x1290, at1291)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1290)), at1291, "not integer")?;
                refuse(below(x1290, 0), at1291, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1290, at1291)?;
            }
            "network" => {
                check_sandbox_network_usage(x1290, at1291)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1290, at1291)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1290, at1291)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1290)), at1291, "not integer")?;
                refuse(below(x1290, 0), at1291, "below 0")?;
            }
            _ => {
                return at1291.fail("unknown field");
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
    for (k1292, x1293) in v.as_object().into_iter().flatten() {
        let at1294 = &At::Key(at, k1292);
        match k1292.as_str() {
            "artifact_id" => {
                check_artifact_id(x1293, at1294)?;
            }
            "tenant_id" => {
                check_tenant_id(x1293, at1294)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1293.is_string()), at1294, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1293.is_string()), at1294, "not string")?;
                refuse(chars_below(x1293, 1), at1294, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1293, at1294)?;
            }
            "agent_wire" => {
                check_agent_wire(x1293, at1294)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1293, at1294).is_ok())
                    + usize::from(x1293.is_null());
                refuse(
                    matched != 1,
                    at1294,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1293, at1294)?;
            }
            "origin" => {
                check_node_instance_key(x1293, at1294)?;
            }
            "operation_id" => {
                check_operation_id(x1293, at1294)?;
            }
            _ => {
                return at1294.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1295, x1296) in v.as_object().into_iter().flatten() {
        let at1297 = &At::Key(at, k1295);
        match k1295.as_str() {
            "key_id" => {
                refuse(!(x1296.is_string()), at1297, "not string")?;
                refuse(
                    !fits(&RE_22, x1296),
                    at1297,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1296.is_string()), at1297, "not string")?;
                refuse(chars_below(x1296, 38), at1297, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1296, 131072),
                    at1297,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_23, x1296),
                    at1297,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1297.fail("unknown field");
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
    for (k1298, x1299) in v.as_object().into_iter().flatten() {
        let at1300 = &At::Key(at, k1298);
        match k1298.as_str() {
            "caller" => {
                check_node_instance_key(x1299, at1300)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1299, at1300)?;
            }
            _ => {
                return at1300.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1301, x1302) in v.as_object().into_iter().flatten() {
        let at1303 = &At::Key(at, k1301);
        match k1301.as_str() {
            "caller" => {
                check_node_instance_key(x1302, at1303)?;
            }
            "commit" => {
                check_archive_commit_request(x1302, at1303)?;
            }
            _ => {
                return at1303.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "left_out"), at, "missing field left_out")?;
    for (k1304, x1305) in v.as_object().into_iter().flatten() {
        let at1306 = &At::Key(at, k1304);
        match k1304.as_str() {
            "templates" => {
                refuse(!(x1305.is_array()), at1306, "not array")?;
                refuse(items_above(x1305, 1024), at1306, "more than 1024 items")?;
                for (i, x1307) in x1305.as_array().into_iter().flatten().enumerate() {
                    let at1308 = &At::Index(at1306, i);
                    check_registered_template_ref(x1307, at1308)?;
                }
            }
            "left_out" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 0), at1306, "below 0")?;
            }
            _ => {
                return at1306.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1309, x1310) in v.as_object().into_iter().flatten() {
        let at1311 = &At::Key(at, k1309);
        match k1309.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1310, at1311)?;
            }
            "recovery" => {
                check_handoff_recovery(x1310, at1311)?;
            }
            _ => {
                return at1311.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1312, x1313) in v.as_object().into_iter().flatten() {
        let at1314 = &At::Key(at, k1312);
        match k1312.as_str() {
            "caller" => {
                check_node_instance_key(x1313, at1314)?;
            }
            "request" => {
                check_handoff_commit_request(x1313, at1314)?;
            }
            _ => {
                return at1314.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1315, x1316) in v.as_object().into_iter().flatten() {
        let at1317 = &At::Key(at, k1315);
        match k1315.as_str() {
            "caller" => {
                check_node_instance_key(x1316, at1317)?;
            }
            "commit" => {
                check_replica_commit_request(x1316, at1317)?;
            }
            _ => {
                return at1317.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1318, x1319) in v.as_object().into_iter().flatten() {
        let at1320 = &At::Key(at, k1318);
        match k1318.as_str() {
            "caller" => {
                check_node_instance_key(x1319, at1320)?;
            }
            "release" => {
                check_replica_release_request(x1319, at1320)?;
            }
            _ => {
                return at1320.fail("unknown field");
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
    for (k1321, x1322) in v.as_object().into_iter().flatten() {
        let at1323 = &At::Key(at, k1321);
        match k1321.as_str() {
            "reader" => {
                check_tenant_id(x1322, at1323)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1322, at1323).is_ok())
                    + usize::from(x1322.is_null());
                refuse(
                    matched != 1,
                    at1323,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1322.is_boolean()), at1323, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1322.is_boolean()), at1323, "not boolean")?;
            }
            _ => {
                return at1323.fail("unknown field");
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
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "templates" => {
                refuse(!(x1325.is_array()), at1326, "not array")?;
                for (i, x1327) in x1325.as_array().into_iter().flatten().enumerate() {
                    let at1328 = &At::Index(at1326, i);
                    check_store_template_record(x1327, at1328)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1325, at1326).is_ok())
                    + usize::from(x1325.is_null());
                refuse(
                    matched != 1,
                    at1326,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1326.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1329, x1330) in v.as_object().into_iter().flatten() {
        let at1331 = &At::Key(at, k1329);
        match k1329.as_str() {
            "objects" => {
                refuse(!(x1330.is_array()), at1331, "not array")?;
                refuse(items_below(x1330, 1), at1331, "fewer than 1 items")?;
                refuse(items_above(x1330, 64), at1331, "more than 64 items")?;
                for (i, x1332) in x1330.as_array().into_iter().flatten().enumerate() {
                    let at1333 = &At::Index(at1331, i);
                    check_origin_object_name(x1332, at1333)?;
                }
            }
            _ => {
                return at1331.fail("unknown field");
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
    for (k1334, x1335) in v.as_object().into_iter().flatten() {
        let at1336 = &At::Key(at, k1334);
        match k1334.as_str() {
            "runtime" => {
                check_template_runtime(x1335, at1336)?;
            }
            "artifact_id" => {
                check_artifact_id(x1335, at1336)?;
            }
            "owner" => {
                check_tenant_id(x1335, at1336)?;
            }
            "name" => {
                refuse(!(x1335.is_string()), at1336, "not string")?;
                refuse(
                    !fits(&RE_24, x1335),
                    at1336,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
                refuse(below(x1335, 1), at1336, "below 1")?;
                refuse(above(x1335, 4294967295), at1336, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1335, at1336)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1335, at1336)?;
            }
            "origin" => {
                refuse(!(x1335.is_string()), at1336, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1335.is_string()), at1336, "not string")?;
                refuse(chars_below(x1335, 1), at1336, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1335.is_array()), at1336, "not array")?;
                refuse(items_above(x1335, 4096), at1336, "more than 4096 items")?;
                for (i, x1337) in x1335.as_array().into_iter().flatten().enumerate() {
                    let at1338 = &At::Index(at1336, i);
                    check_object_copy_ref(x1337, at1338)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1335.is_array()), at1336, "not array")?;
                refuse(items_above(x1335, 5), at1336, "more than 5 items")?;
                for (i, x1339) in x1335.as_array().into_iter().flatten().enumerate() {
                    let at1340 = &At::Index(at1336, i);
                    refuse(!(x1339.is_object()), at1340, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
                refuse(below(x1335, 0), at1336, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1335, at1336).is_ok())
                    + usize::from(x1335.is_null());
                refuse(
                    matched != 1,
                    at1336,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1335.is_boolean()), at1336, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1335.is_boolean()), at1336, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1335)), at1336, "not integer")?;
            }
            "created" => {
                refuse(!(x1335.is_boolean()), at1336, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1335, at1336).is_ok())
                    + usize::from(x1335.is_null());
                refuse(
                    matched != 1,
                    at1336,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1335.is_array()), at1336, "not array")?;
                refuse(items_above(x1335, 8), at1336, "more than 8 items")?;
                for (i, x1341) in x1335.as_array().into_iter().flatten().enumerate() {
                    let at1342 = &At::Index(at1336, i);
                    check_template_startup(x1341, at1342)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1335.is_array()), at1336, "not array")?;
                refuse(items_above(x1335, 8), at1336, "more than 8 items")?;
                for (i, x1343) in x1335.as_array().into_iter().flatten().enumerate() {
                    let at1344 = &At::Index(at1336, i);
                    check_internal_artifact_record(x1343, at1344)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1335.is_array()), at1336, "not array")?;
                refuse(items_above(x1335, 16), at1336, "more than 16 items")?;
                for (i, x1345) in x1335.as_array().into_iter().flatten().enumerate() {
                    let at1346 = &At::Index(at1336, i);
                    check_template_mount_slot(x1345, at1346)?;
                }
            }
            "tools" => {
                check_template_tools(x1335, at1336)?;
            }
            _ => {
                return at1336.fail("unknown field");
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
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "runtime" => {
                check_template_runtime(x1348, at1349)?;
            }
            "artifact_id" => {
                check_artifact_id(x1348, at1349)?;
            }
            "owner" => {
                check_tenant_id(x1348, at1349)?;
            }
            "name" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
                refuse(
                    !fits(&RE_24, x1348),
                    at1349,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
            }
            "backend" => {
                check_node_backend(x1348, at1349)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1348, at1349)?;
            }
            "origin" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
                refuse(chars_below(x1348, 1), at1349, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1348, 128),
                    at1349,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
                refuse(chars_below(x1348, 1), at1349, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 4096), at1349, "more than 4096 items")?;
                refuse(!unique(x1348), at1349, "items repeat")?;
                for (i, x1350) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1351 = &At::Index(at1349, i);
                    check_manifest_digest(x1350, at1351)?;
                }
            }
            "copies" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 4096), at1349, "more than 4096 items")?;
                for (i, x1352) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1353 = &At::Index(at1349, i);
                    check_object_copy_ref(x1352, at1353)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 5), at1349, "more than 5 items")?;
                for (i, x1354) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1355 = &At::Index(at1349, i);
                    refuse(!(x1354.is_object()), at1355, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "grants" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 1024), at1349, "more than 1024 items")?;
                refuse(!unique(x1348), at1349, "items repeat")?;
                for (i, x1356) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1357 = &At::Index(at1349, i);
                    check_tenant_id(x1356, at1357)?;
                }
            }
            "start" => {
                check_template_start(x1348, at1349)?;
            }
            "startup" => {
                check_template_startup(x1348, at1349)?;
            }
            "mount_slots" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 16), at1349, "more than 16 items")?;
                for (i, x1358) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1359 = &At::Index(at1349, i);
                    check_template_mount_slot(x1358, at1359)?;
                }
            }
            "verified" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 64), at1349, "more than 64 items")?;
                refuse(!unique(x1348), at1349, "items repeat")?;
                for (i, x1360) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1361 = &At::Index(at1349, i);
                    check_origin_object_name(x1360, at1361)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1348, at1349)?;
            }
            "tools_release" => {
                check_tools_release_name(x1348, at1349)?;
            }
            _ => {
                return at1349.fail("unknown field");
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
    for (k1362, x1363) in v.as_object().into_iter().flatten() {
        let at1364 = &At::Key(at, k1362);
        match k1362.as_str() {
            "owner" => {
                check_tenant_id(x1363, at1364)?;
            }
            "template" => {
                check_artifact_id(x1363, at1364)?;
            }
            "startup" => {
                check_template_startup(x1363, at1364)?;
            }
            _ => {
                return at1364.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_write(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "mark"), at, "missing field mark")?;
    for (k1365, x1366) in v.as_object().into_iter().flatten() {
        let at1367 = &At::Key(at, k1365);
        match k1365.as_str() {
            "owner" => {
                check_tenant_id(x1366, at1367)?;
            }
            "name" => {
                refuse(!(x1366.is_string()), at1367, "not string")?;
            }
            "mark" => {
                refuse(!(is_integer(x1366)), at1367, "not integer")?;
                refuse(below(x1366, 1), at1367, "below 1")?;
            }
            _ => {
                return at1367.fail("unknown field");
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
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "id" => {
                check_artifact_id(x1369, at1370)?;
            }
            "tenant_id" => {
                check_tenant_id(x1369, at1370)?;
            }
            "state" => {
                check_store_toolkit_state(x1369, at1370)?;
            }
            "description" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    chars_above(x1369, 1024),
                    at1370,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1369, at1370)?;
            }
            "pushed" => {
                refuse(!(x1369.is_boolean()), at1370, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1369, at1370)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 1), at1370, "below 1")?;
            }
            "error" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(
                    chars_above(x1369, 4096),
                    at1370,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1369, at1370)?;
            }
            "copy" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(!fits(&RE_4, x1369), at1370, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
            }
            _ => {
                return at1370.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "description" => {
                refuse(!(x1372.is_string()), at1373, "not string")?;
                refuse(
                    chars_above(x1372, 1024),
                    at1373,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1372, at1373)?;
            }
            "pushed" => {
                refuse(!(x1372.is_boolean()), at1373, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1372, at1373)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
                refuse(below(x1372, 1), at1373, "below 1")?;
            }
            "origin" => {
                refuse(!(x1372.is_string()), at1373, "not string")?;
                refuse(chars_below(x1372, 1), at1373, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1372, 256),
                    at1373,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1372.is_string()), at1373, "not string")?;
                refuse(
                    chars_above(x1372, 4096),
                    at1373,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1373.fail("unknown field");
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
    for (k1374, x1375) in v.as_object().into_iter().flatten() {
        let at1376 = &At::Key(at, k1374);
        match k1374.as_str() {
            "epoch" => {
                check_feed_epoch(x1375, at1376)?;
            }
            "revision" => {
                refuse(!(is_integer(x1375)), at1376, "not integer")?;
                refuse(below(x1375, 0), at1376, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1375.is_array()), at1376, "not array")?;
                for (i, x1377) in x1375.as_array().into_iter().flatten().enumerate() {
                    let at1378 = &At::Index(at1376, i);
                    check_store_toolkit(x1377, at1378)?;
                }
            }
            "hosts" => {
                refuse(!(x1375.is_array()), at1376, "not array")?;
                refuse(items_above(x1375, 256), at1376, "more than 256 items")?;
                for (i, x1379) in x1375.as_array().into_iter().flatten().enumerate() {
                    let at1380 = &At::Index(at1376, i);
                    check_toolkit_host(x1379, at1380)?;
                }
            }
            _ => {
                return at1376.fail("unknown field");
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
    for (k1381, x1382) in v.as_object().into_iter().flatten() {
        let at1383 = &At::Key(at, k1381);
        match k1381.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1382, at1383).is_ok())
                    + usize::from(x1382.is_null());
                refuse(
                    matched != 1,
                    at1383,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1383.fail("unknown field");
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
    for (k1384, x1385) in v.as_object().into_iter().flatten() {
        let at1386 = &At::Key(at, k1384);
        match k1384.as_str() {
            "tenant_id" => {
                check_tenant_id(x1385, at1386)?;
            }
            "id" => {
                check_warm_profile_id(x1385, at1386)?;
            }
            "source" => {
                check_warm_source(x1385, at1386)?;
            }
            "count" => {
                refuse(!(is_integer(x1385)), at1386, "not integer")?;
                refuse(below(x1385, 1), at1386, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1385)), at1386, "not integer")?;
                refuse(below(x1385, 0), at1386, "below 0")?;
            }
            "network" => {
                check_network_input(x1385, at1386)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1385, at1386).is_ok())
                    + usize::from(x1385.is_null());
                refuse(
                    matched != 1,
                    at1386,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1385)), at1386, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1385)), at1386, "not integer")?;
            }
            _ => {
                return at1386.fail("unknown field");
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
    for (k1387, x1388) in v.as_object().into_iter().flatten() {
        let at1389 = &At::Key(at, k1387);
        match k1387.as_str() {
            "source" => {
                check_warm_source(x1388, at1389)?;
            }
            "count" => {
                refuse(!(is_integer(x1388)), at1389, "not integer")?;
                refuse(below(x1388, 1), at1389, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1388)), at1389, "not integer")?;
                refuse(below(x1388, 0), at1389, "below 0")?;
            }
            "network" => {
                check_network_input(x1388, at1389)?;
            }
            "budget" => {
                refuse(!(is_integer(x1388)), at1389, "not integer")?;
                refuse(below(x1388, 0), at1389, "below 0")?;
            }
            _ => {
                return at1389.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1390, x1391) in v.as_object().into_iter().flatten() {
        let at1392 = &At::Key(at, k1390);
        match k1390.as_str() {
            "kind" => {
                refuse(!(x1391.is_string()), at1392, "not string")?;
                refuse(
                    !(matches!(x1391.as_str(), Some("tcp"))),
                    at1392,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1391)), at1392, "not integer")?;
                refuse(below(x1391, 1), at1392, "below 1")?;
                refuse(above(x1391, 65535), at1392, "above 65535")?;
            }
            _ => {
                return at1392.fail("unknown field");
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
    for (k1393, x1394) in v.as_object().into_iter().flatten() {
        let at1395 = &At::Key(at, k1393);
        match k1393.as_str() {
            "epoch" => {
                check_feed_epoch(x1394, at1395)?;
            }
            "reset" => {
                refuse(!(x1394.is_boolean()), at1395, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1394)), at1395, "not integer")?;
                refuse(below(x1394, 0), at1395, "below 0")?;
            }
            "entries" => {
                refuse(!(x1394.is_array()), at1395, "not array")?;
                for (i, x1396) in x1394.as_array().into_iter().flatten().enumerate() {
                    let at1397 = &At::Index(at1395, i);
                    check_template_catalog_entry(x1396, at1397)?;
                }
            }
            "complete" => {
                refuse(!(x1394.is_boolean()), at1395, "not boolean")?;
            }
            _ => {
                return at1395.fail("unknown field");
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
    for (k1398, x1399) in v.as_object().into_iter().flatten() {
        let at1400 = &At::Key(at, k1398);
        match k1398.as_str() {
            "owner" => {
                check_tenant_id(x1399, at1400)?;
            }
            "name" => {
                refuse(!(x1399.is_string()), at1400, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1399, at1400)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1399, at1400).is_ok())
                    + usize::from(x1399.is_null());
                refuse(
                    matched != 1,
                    at1400,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1400.fail("unknown field");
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
    for (k1401, x1402) in v.as_object().into_iter().flatten() {
        let at1403 = &At::Key(at, k1401);
        match k1401.as_str() {
            "epoch" => {
                check_feed_epoch(x1402, at1403)?;
            }
            "generation" => {
                refuse(!(is_integer(x1402)), at1403, "not integer")?;
                refuse(below(x1402, 0), at1403, "below 0")?;
            }
            "entries" => {
                refuse(!(x1402.is_array()), at1403, "not array")?;
                for (i, x1404) in x1402.as_array().into_iter().flatten().enumerate() {
                    let at1405 = &At::Index(at1403, i);
                    check_template_catalog_entry(x1404, at1405)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1402, at1403).is_ok())
                    + usize::from(x1402.is_null());
                refuse(
                    matched != 1,
                    at1403,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1403.fail("unknown field");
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
    for (k1406, x1407) in v.as_object().into_iter().flatten() {
        let at1408 = &At::Key(at, k1406);
        match k1406.as_str() {
            "record" => {
                check_store_template_record(x1407, at1408)?;
            }
            "published" => {
                refuse(!(x1407.is_boolean()), at1408, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1407.is_array()), at1408, "not array")?;
                refuse(items_above(x1407, 1024), at1408, "more than 1024 items")?;
                for (i, x1409) in x1407.as_array().into_iter().flatten().enumerate() {
                    let at1410 = &At::Index(at1408, i);
                    check_tenant_id(x1409, at1410)?;
                }
            }
            "ready" => {
                refuse(!(x1407.is_boolean()), at1408, "not boolean")?;
            }
            _ => {
                return at1408.fail("unknown field");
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
    for (k1411, x1412) in v.as_object().into_iter().flatten() {
        let at1413 = &At::Key(at, k1411);
        match k1411.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1412)), at1413, "not integer")?;
                refuse(below(x1412, 1), at1413, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1412)), at1413, "not integer")?;
                refuse(below(x1412, 1), at1413, "below 1")?;
            }
            _ => {
                return at1413.fail("unknown field");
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
    for (k1414, x1415) in v.as_object().into_iter().flatten() {
        let at1416 = &At::Key(at, k1414);
        match k1414.as_str() {
            "sha256" => {
                refuse(!(x1415.is_string()), at1416, "not string")?;
                refuse(!fits(&RE_1, x1415), at1416, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 1), at1416, "below 1")?;
            }
            _ => {
                return at1416.fail("unknown field");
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
    for (k1417, x1418) in v.as_object().into_iter().flatten() {
        let at1419 = &At::Key(at, k1417);
        match k1417.as_str() {
            "kind" => {
                refuse(!(x1418.is_string()), at1419, "not string")?;
                refuse(
                    !(matches!(x1418.as_str(), Some("uefi"))),
                    at1419,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1418, at1419)?;
            }
            "firmware_state" => {
                refuse(!(x1418.is_string()), at1419, "not string")?;
                refuse(
                    !(matches!(x1418.as_str(), Some("volatile"))),
                    at1419,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1418, at1419)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1418, at1419)?;
            }
            _ => {
                return at1419.fail("unknown field");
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
    for (k1420, x1421) in v.as_object().into_iter().flatten() {
        let at1422 = &At::Key(at, k1420);
        match k1420.as_str() {
            "action" => {
                check_template_hook_action(x1421, at1422)?;
            }
            "mode" => {
                check_template_hook_mode(x1421, at1422)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1421, at1422)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1421)), at1422, "not integer")?;
                refuse(below(x1421, 100), at1422, "below 100")?;
                refuse(above(x1421, 600000), at1422, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1421, at1422)?;
            }
            _ => {
                return at1422.fail("unknown field");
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
    for (k1423, x1424) in v.as_object().into_iter().flatten() {
        let at1425 = &At::Key(at, k1423);
        match k1423.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1424, at1425)?;
            }
            "after_restore" => {
                check_template_hook(x1424, at1425)?;
            }
            _ => {
                return at1425.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1426, x1427) in v.as_object().into_iter().flatten() {
        let at1428 = &At::Key(at, k1426);
        match k1426.as_str() {
            "kind" => {
                refuse(!(x1427.is_string()), at1428, "not string")?;
                refuse(
                    !(matches!(x1427.as_str(), Some("linux_kernel"))),
                    at1428,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1428.fail("unknown field");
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
    for (k1429, x1430) in v.as_object().into_iter().flatten() {
        let at1431 = &At::Key(at, k1429);
        match k1429.as_str() {
            "probe" => {
                check_template_liveness_probe(x1430, at1431)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1430)), at1431, "not integer")?;
                refuse(below(x1430, 1000), at1431, "below 1000")?;
                refuse(above(x1430, 600000), at1431, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1430)), at1431, "not integer")?;
                refuse(below(x1430, 100), at1431, "below 100")?;
                refuse(above(x1430, 60000), at1431, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1430)), at1431, "not integer")?;
                refuse(below(x1430, 1), at1431, "below 1")?;
                refuse(above(x1430, 100), at1431, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1430)), at1431, "not integer")?;
                refuse(below(x1430, 0), at1431, "below 0")?;
                refuse(above(x1430, 3600000), at1431, "above 3600000")?;
            }
            _ => {
                return at1431.fail("unknown field");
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
    for (k1432, x1433) in v.as_object().into_iter().flatten() {
        let at1434 = &At::Key(at, k1432);
        match k1432.as_str() {
            "name" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
                refuse(chars_above(x1433, 32), at1434, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x1433),
                    at1434,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
                refuse(chars_below(x1433, 2), at1434, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1433, 4096),
                    at1434,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
                refuse(chars_above(x1433, 64), at1434, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x1433),
                    at1434,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
                refuse(chars_below(x1433, 1), at1434, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1433, 256),
                    at1434,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1433, at1434)?;
            }
            "required" => {
                refuse(!(x1433.is_boolean()), at1434, "not boolean")?;
            }
            _ => {
                return at1434.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1435, x1436) in v.as_object().into_iter().flatten() {
        let at1437 = &At::Key(at, k1435);
        match k1435.as_str() {
            "os" => {
                refuse(!(x1436.is_string()), at1437, "not string")?;
                refuse(
                    !(matches!(
                        x1436.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1437,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1436.is_string()), at1437, "not string")?;
                refuse(
                    !(matches!(x1436.as_str(), Some("x86_64" | "aarch64"))),
                    at1437,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1437.fail("unknown field");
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
    for (k1438, x1439) in v.as_object().into_iter().flatten() {
        let at1440 = &At::Key(at, k1438);
        match k1438.as_str() {
            "request" => {
                check_node_template_publish_request(x1439, at1440)?;
            }
            "backend" => {
                check_node_backend(x1439, at1440)?;
            }
            "name" => {
                refuse(!(x1439.is_string()), at1440, "not string")?;
                refuse(
                    !fits(&RE_24, x1439),
                    at1440,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1439, at1440)?;
            }
            "grants" => {
                refuse(!(x1439.is_array()), at1440, "not array")?;
                refuse(items_above(x1439, 1024), at1440, "more than 1024 items")?;
                refuse(!unique(x1439), at1440, "items repeat")?;
                for (i, x1441) in x1439.as_array().into_iter().flatten().enumerate() {
                    let at1442 = &At::Index(at1440, i);
                    check_tenant_id(x1441, at1442)?;
                }
            }
            "start" => {
                check_template_start(x1439, at1440)?;
            }
            "startup" => {
                check_published_startup_plan(x1439, at1440)?;
            }
            _ => {
                return at1440.fail("unknown field");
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
    for (k1443, x1444) in v.as_object().into_iter().flatten() {
        let at1445 = &At::Key(at, k1443);
        match k1443.as_str() {
            "probe" => {
                check_readiness_probe(x1444, at1445)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1444)), at1445, "not integer")?;
                refuse(below(x1444, 100), at1445, "below 100")?;
                refuse(above(x1444, 60000), at1445, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1444)), at1445, "not integer")?;
                refuse(below(x1444, 1), at1445, "below 1")?;
                refuse(above(x1444, 1800), at1445, "above 1800")?;
            }
            _ => {
                return at1445.fail("unknown field");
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
    for (k1446, x1447) in v.as_object().into_iter().flatten() {
        let at1448 = &At::Key(at, k1446);
        match k1446.as_str() {
            "platform" => {
                check_template_platform(x1447, at1448)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1447, at1448).is_ok())
                    + usize::from(check_template_firmware_boot(x1447, at1448).is_ok());
                refuse(
                    matched != 1,
                    at1448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1448.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1449, x1450) in v.as_object().into_iter().flatten() {
        let at1451 = &At::Key(at, k1449);
        match k1449.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1450.is_boolean()), at1451, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1450.is_boolean()), at1451, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1450.is_boolean()), at1451, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1450.is_boolean()), at1451, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1450.is_boolean()), at1451, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1450.is_boolean()), at1451, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1450.is_boolean()), at1451, "not boolean")?;
            }
            _ => {
                return at1451.fail("unknown field");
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
    for (k1452, x1453) in v.as_object().into_iter().flatten() {
        let at1454 = &At::Key(at, k1452);
        match k1452.as_str() {
            "stop" => {
                check_application_stop(x1453, at1454)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1453)), at1454, "not integer")?;
                refuse(below(x1453, 0), at1454, "below 0")?;
                refuse(above(x1453, 4294967294), at1454, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1453.is_array()), at1454, "not array")?;
                refuse(items_below(x1453, 1), at1454, "fewer than 1 items")?;
                refuse(items_above(x1453, 256), at1454, "more than 256 items")?;
                for (i, x1455) in x1453.as_array().into_iter().flatten().enumerate() {
                    let at1456 = &At::Index(at1454, i);
                    refuse(!(x1455.is_string()), at1456, "not string")?;
                    refuse(chars_below(x1455, 1), at1456, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1455, 4096),
                        at1456,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1453.is_object()), at1454, "not object")?;
                refuse(fields_above(x1453, 128), at1454, "more than 128 fields")?;
                for (k1457, x1458) in x1453.as_object().into_iter().flatten() {
                    let at1459 = &At::Key(at1454, k1457);
                    refuse(!(x1458.is_string()), at1459, "not string")?;
                    refuse(
                        chars_above(x1458, 32768),
                        at1459,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1453, at1454).is_ok())
                    + usize::from(x1453.is_null());
                refuse(
                    matched != 1,
                    at1454,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1453, at1454).is_ok())
                    + usize::from(x1453.is_null());
                refuse(
                    matched != 1,
                    at1454,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1453, at1454)?;
            }
            "liveness" => {
                check_template_liveness(x1453, at1454)?;
            }
            "restart" => {
                check_template_restart(x1453, at1454)?;
            }
            "envd" => {
                refuse(!(x1453.is_boolean()), at1454, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1453.is_boolean()), at1454, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1453, at1454)?;
            }
            "disk_atime" => {
                check_disk_atime(x1453, at1454)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1453)), at1454, "not integer")?;
                refuse(below(x1453, 1), at1454, "below 1")?;
                refuse(above(x1453, 1048576), at1454, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1453, at1454)?;
            }
            _ => {
                return at1454.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_start_vm(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "before_checkpoint"),
        at,
        "missing field before_checkpoint",
    )?;
    refuse(
        missing(v, "after_restore"),
        at,
        "missing field after_restore",
    )?;
    for (k1460, x1461) in v.as_object().into_iter().flatten() {
        let at1462 = &At::Key(at, k1460);
        match k1460.as_str() {
            "sentry" => {
                check_template_sentry_options(x1461, at1462)?;
            }
            "disk_atime" => {
                check_disk_atime(x1461, at1462)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1461)), at1462, "not integer")?;
                refuse(below(x1461, 1), at1462, "below 1")?;
                refuse(above(x1461, 1048576), at1462, "above 1048576")?;
            }
            "before_checkpoint" => {
                refuse(!(x1461.is_boolean()), at1462, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x1461.is_boolean()), at1462, "not boolean")?;
            }
            _ => {
                return at1462.fail("unknown field");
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
    for (k1463, x1464) in v.as_object().into_iter().flatten() {
        let at1465 = &At::Key(at, k1463);
        match k1463.as_str() {
            "artifact_id" => {
                check_artifact_id(x1464, at1465)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1464)), at1465, "not integer")?;
                refuse(below(x1464, 1), at1465, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1464)), at1465, "not integer")?;
                refuse(below(x1464, 128), at1465, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1464, at1465)?;
            }
            "class" => {
                check_node_class(x1464, at1465)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1464.is_string()), at1465, "not string")?;
                refuse(
                    !fits(&RE_3, x1464),
                    at1465,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1464)), at1465, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1464, at1465)?;
            }
            _ => {
                return at1465.fail("unknown field");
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
    for (k1466, x1467) in v.as_object().into_iter().flatten() {
        let at1468 = &At::Key(at, k1466);
        match k1466.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1467)), at1468, "not integer")?;
                refuse(below(x1467, 1), at1468, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1467)), at1468, "not integer")?;
                refuse(below(x1467, 1), at1468, "below 1")?;
            }
            "refused" => {
                refuse(!(x1467.is_array()), at1468, "not array")?;
                refuse(items_above(x1467, 1024), at1468, "more than 1024 items")?;
                for (i, x1469) in x1467.as_array().into_iter().flatten().enumerate() {
                    let at1470 = &At::Index(at1468, i);
                    check_template_target_refusal(x1469, at1470)?;
                }
            }
            _ => {
                return at1468.fail("unknown field");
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
    for (k1471, x1472) in v.as_object().into_iter().flatten() {
        let at1473 = &At::Key(at, k1471);
        match k1471.as_str() {
            "fence" => {
                refuse(!(is_integer(x1472)), at1473, "not integer")?;
                refuse(below(x1472, 1), at1473, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1472)), at1473, "not integer")?;
                refuse(below(x1472, 1), at1473, "below 1")?;
            }
            "templates" => {
                refuse(!(x1472.is_array()), at1473, "not array")?;
                refuse(items_above(x1472, 1024), at1473, "more than 1024 items")?;
                for (i, x1474) in x1472.as_array().into_iter().flatten().enumerate() {
                    let at1475 = &At::Index(at1473, i);
                    check_registered_template_ref(x1474, at1475)?;
                }
            }
            "toolkits" => {
                refuse(!(x1472.is_array()), at1473, "not array")?;
                refuse(items_above(x1472, 8192), at1473, "more than 8192 items")?;
                for (i, x1476) in x1472.as_array().into_iter().flatten().enumerate() {
                    let at1477 = &At::Index(at1473, i);
                    check_pushed_toolkit(x1476, at1477)?;
                }
            }
            "tools" => {
                refuse(!(x1472.is_array()), at1473, "not array")?;
                refuse(items_above(x1472, 256), at1473, "more than 256 items")?;
                for (i, x1478) in x1472.as_array().into_iter().flatten().enumerate() {
                    let at1479 = &At::Index(at1473, i);
                    check_tools_image(x1478, at1479)?;
                }
            }
            "kernels" => {
                refuse(!(x1472.is_array()), at1473, "not array")?;
                refuse(items_above(x1472, 256), at1473, "more than 256 items")?;
                for (i, x1480) in x1472.as_array().into_iter().flatten().enumerate() {
                    let at1481 = &At::Index(at1473, i);
                    check_tools_kernel(x1480, at1481)?;
                }
            }
            _ => {
                return at1473.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1482, x1483) in v.as_object().into_iter().flatten() {
        let at1484 = &At::Key(at, k1482);
        match k1482.as_str() {
            "artifact_id" => {
                check_artifact_id(x1483, at1484)?;
            }
            "reason" => {
                refuse(!(x1483.is_string()), at1484, "not string")?;
                refuse(
                    !(matches!(
                        x1483.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1484,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1484.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1485, x1486) in v.as_object().into_iter().flatten() {
        let at1487 = &At::Key(at, k1485);
        match k1485.as_str() {
            "release" => {
                check_tools_release_name(x1486, at1487)?;
            }
            "image" => {
                check_tools_image(x1486, at1487)?;
            }
            "kernel" => {
                check_tools_kernel(x1486, at1487)?;
            }
            _ => {
                return at1487.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1488, x1489) in v.as_object().into_iter().flatten() {
        let at1490 = &At::Key(at, k1488);
        match k1488.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1489)), at1490, "not integer")?;
                refuse(below(x1489, 1), at1490, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1489)), at1490, "not integer")?;
                refuse(below(x1489, 1), at1490, "below 1")?;
            }
            _ => {
                return at1490.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenancy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_25, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,19})$",
    )?;
    Ok(())
}

fn check_tenant_archived_count(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    for (k1491, x1492) in v.as_object().into_iter().flatten() {
        let at1493 = &At::Key(at, k1491);
        match k1491.as_str() {
            "tenant_id" => {
                check_tenant_id(x1492, at1493)?;
            }
            "archived" => {
                refuse(!(is_integer(x1492)), at1493, "not integer")?;
                refuse(below(x1492, 1), at1493, "below 1")?;
            }
            _ => {
                return at1493.fail("unknown field");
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
    for (k1494, x1495) in v.as_object().into_iter().flatten() {
        let at1496 = &At::Key(at, k1494);
        match k1494.as_str() {
            "tenant_id" => {
                check_tenant_id(x1495, at1496)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 0), at1496, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1495, at1496)?;
            }
            "revoked" => {
                refuse(!(x1495.is_boolean()), at1496, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1495, at1496)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 0), at1496, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 0), at1496, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1495, at1496)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 0), at1496, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1495.is_number()), at1496, "not number")?;
                refuse(below(x1495, 0), at1496, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1495, at1496)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 0), at1496, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1495, at1496)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 1), at1496, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 1), at1496, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 1), at1496, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1495, at1496)?;
            }
            "max_class" => {
                check_sandbox_class(x1495, at1496)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1495, at1496)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1495, at1496)?;
            }
            "virt" => {
                check_tenant_virt(x1495, at1496)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1495, at1496)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 1), at1496, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
            }
            _ => {
                return at1496.fail("unknown field");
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
    for (k1497, x1498) in v.as_object().into_iter().flatten() {
        let at1499 = &At::Key(at, k1497);
        match k1497.as_str() {
            "epoch" => {
                check_feed_epoch(x1498, at1499)?;
            }
            "revision" => {
                refuse(!(is_integer(x1498)), at1499, "not integer")?;
                refuse(below(x1498, 0), at1499, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1498)), at1499, "not integer")?;
                refuse(below(x1498, 0), at1499, "below 0")?;
            }
            "policies" => {
                refuse(!(x1498.is_array()), at1499, "not array")?;
                for (i, x1500) in x1498.as_array().into_iter().flatten().enumerate() {
                    let at1501 = &At::Index(at1499, i);
                    check_tenant_policy(x1500, at1501)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1498.is_array()), at1499, "not array")?;
                for (i, x1502) in x1498.as_array().into_iter().flatten().enumerate() {
                    let at1503 = &At::Index(at1499, i);
                    check_store_warm_profile(x1502, at1503)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1498.is_array()), at1499, "not array")?;
                for (i, x1504) in x1498.as_array().into_iter().flatten().enumerate() {
                    let at1505 = &At::Index(at1499, i);
                    check_warm_template_view(x1504, at1505)?;
                }
            }
            _ => {
                return at1499.fail("unknown field");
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
    for (k1506, x1507) in v.as_object().into_iter().flatten() {
        let at1508 = &At::Key(at, k1506);
        match k1506.as_str() {
            "tenant_id" => {
                check_tenant_id(x1507, at1508)?;
            }
            "name" => {
                check_tenant_name(x1507, at1508)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1507)), at1508, "not integer")?;
            }
            _ => {
                return at1508.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1509, x1510) in v.as_object().into_iter().flatten() {
        let at1511 = &At::Key(at, k1509);
        match k1509.as_str() {
            "name" => {
                check_tenant_name(x1510, at1511)?;
            }
            _ => {
                return at1511.fail("unknown field");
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
    for (k1512, x1513) in v.as_object().into_iter().flatten() {
        let at1514 = &At::Key(at, k1512);
        match k1512.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1513) || x1513.is_null()),
                    at1514,
                    "not integer or null",
                )?;
                refuse(below(x1513, 1), at1514, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1513) || x1513.is_null()),
                    at1514,
                    "not integer or null",
                )?;
                refuse(below(x1513, 1), at1514, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1513)), at1514, "not integer")?;
                refuse(below(x1513, 1), at1514, "below 1")?;
                refuse(above(x1513, 3600), at1514, "above 3600")?;
            }
            _ => {
                return at1514.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1515, x1516) in v.as_object().into_iter().flatten() {
        let at1517 = &At::Key(at, k1515);
        match k1515.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1516, at1517)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1516, at1517)?;
            }
            _ => {
                return at1517.fail("unknown field");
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
        !fits(&RE_26, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_toolkit_hosts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1518, x1519) in v.as_object().into_iter().flatten() {
        let at1520 = &At::Key(at, k1518);
        match k1518.as_str() {
            "hosts" => {
                refuse(!(x1519.is_array()), at1520, "not array")?;
                refuse(items_above(x1519, 256), at1520, "more than 256 items")?;
                refuse(!unique(x1519), at1520, "items repeat")?;
                for (i, x1521) in x1519.as_array().into_iter().flatten().enumerate() {
                    let at1522 = &At::Index(at1520, i);
                    check_toolkit_host(x1521, at1522)?;
                }
            }
            _ => {
                return at1520.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1523, x1524) in v.as_object().into_iter().flatten() {
        let at1525 = &At::Key(at, k1523);
        match k1523.as_str() {
            "tenant_id" => {
                check_tenant_id(x1524, at1525)?;
            }
            "pushed" => {
                refuse(!(x1524.is_boolean()), at1525, "not boolean")?;
            }
            _ => {
                return at1525.fail("unknown field");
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
    for (k1526, x1527) in v.as_object().into_iter().flatten() {
        let at1528 = &At::Key(at, k1526);
        match k1526.as_str() {
            "operation_id" => {
                check_operation_id(x1527, at1528)?;
            }
            "holder" => {
                refuse(!(x1527.is_string()), at1528, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1527)), at1528, "not integer")?;
                refuse(below(x1527, 1), at1528, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1527, at1528)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1527)), at1528, "not integer")?;
                refuse(below(x1527, 1), at1528, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1527, at1528)?;
            }
            "origin" => {
                refuse(!(x1527.is_string()), at1528, "not string")?;
                refuse(chars_below(x1527, 1), at1528, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1527, 256),
                    at1528,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1528.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1529, x1530) in v.as_object().into_iter().flatten() {
        let at1531 = &At::Key(at, k1529);
        match k1529.as_str() {
            "description" => {
                refuse(!(x1530.is_string()), at1531, "not string")?;
                refuse(
                    chars_above(x1530, 1024),
                    at1531,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1530, at1531)?;
            }
            "pushed" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            _ => {
                return at1531.fail("unknown field");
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
    for (k1532, x1533) in v.as_object().into_iter().flatten() {
        let at1534 = &At::Key(at, k1532);
        match k1532.as_str() {
            "system" => {
                refuse(!(x1533.is_string()), at1534, "not string")?;
                refuse(
                    !(matches!(x1533.as_str(), Some("linux" | "windows" | "macos"))),
                    at1534,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1533.is_string()), at1534, "not string")?;
                refuse(
                    !(matches!(x1533.as_str(), Some("x86_64" | "aarch64"))),
                    at1534,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1533.is_string()), at1534, "not string")?;
                refuse(
                    !(matches!(x1533.as_str(), Some("plain" | "envd" | "agent"))),
                    at1534,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1533, at1534)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 1), at1534, "below 1")?;
            }
            "format" => {
                refuse(!(x1533.is_string()), at1534, "not string")?;
                refuse(
                    !(matches!(x1533.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1534,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1533.is_string()), at1534, "not string")?;
                refuse(
                    !fits(&RE_5, x1533),
                    at1534,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1533, at1534)?;
            }
            "envd_version" => {
                check_envd_version(x1533, at1534)?;
            }
            "envd_commit" => {
                refuse(!(x1533.is_string()), at1534, "not string")?;
                refuse(
                    !fits(&RE_27, x1533),
                    at1534,
                    "does not match ^[0-9a-f]{40}$",
                )?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 1), at1534, "below 1")?;
            }
            "copy" => {
                refuse(!(x1533.is_string()), at1534, "not string")?;
                refuse(!fits(&RE_4, x1533), at1534, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1534.fail("unknown field");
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
    for (k1535, x1536) in v.as_object().into_iter().flatten() {
        let at1537 = &At::Key(at, k1535);
        match k1535.as_str() {
            "architecture" => {
                refuse(!(x1536.is_string()), at1537, "not string")?;
                refuse(
                    !(matches!(x1536.as_str(), Some("x86_64" | "aarch64"))),
                    at1537,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1536.is_string()), at1537, "not string")?;
                refuse(
                    !(matches!(x1536.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1537,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1536, at1537)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1536)), at1537, "not integer")?;
                refuse(below(x1536, 1), at1537, "below 1")?;
            }
            "release" => {
                refuse(!(x1536.is_string()), at1537, "not string")?;
                refuse(chars_below(x1536, 1), at1537, "shorter than 1 characters")?;
                refuse(chars_above(x1536, 64), at1537, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_28, x1536),
                    at1537,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1536)), at1537, "not integer")?;
                refuse(below(x1536, 1), at1537, "below 1")?;
            }
            "copy" => {
                refuse(!(x1536.is_string()), at1537, "not string")?;
                refuse(!fits(&RE_4, x1536), at1537, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1537.fail("unknown field");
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
    for (k1538, x1539) in v.as_object().into_iter().flatten() {
        let at1540 = &At::Key(at, k1538);
        match k1538.as_str() {
            "name" => {
                check_tools_release_name(x1539, at1540)?;
            }
            "state" => {
                check_tools_release_state(x1539, at1540)?;
            }
            "images" => {
                refuse(!(x1539.is_array()), at1540, "not array")?;
                refuse(items_below(x1539, 1), at1540, "fewer than 1 items")?;
                refuse(items_above(x1539, 16), at1540, "more than 16 items")?;
                for (i, x1541) in x1539.as_array().into_iter().flatten().enumerate() {
                    let at1542 = &At::Index(at1540, i);
                    check_tools_image(x1541, at1542)?;
                }
            }
            "kernels" => {
                refuse(!(x1539.is_array()), at1540, "not array")?;
                refuse(items_above(x1539, 8), at1540, "more than 8 items")?;
                for (i, x1543) in x1539.as_array().into_iter().flatten().enumerate() {
                    let at1544 = &At::Index(at1540, i);
                    check_tools_kernel(x1543, at1544)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1539)), at1540, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1539)), at1540, "not integer")?;
                refuse(below(x1539, 1), at1540, "below 1")?;
            }
            _ => {
                return at1540.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_29, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_tools_release_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    for (k1545, x1546) in v.as_object().into_iter().flatten() {
        let at1547 = &At::Key(at, k1545);
        match k1545.as_str() {
            "origin_id" => {
                check_origin_id(x1546, at1547)?;
            }
            "images" => {
                refuse(!(x1546.is_array()), at1547, "not array")?;
                refuse(items_below(x1546, 1), at1547, "fewer than 1 items")?;
                refuse(items_above(x1546, 16), at1547, "more than 16 items")?;
                for (i, x1548) in x1546.as_array().into_iter().flatten().enumerate() {
                    let at1549 = &At::Index(at1547, i);
                    check_tools_image(x1548, at1549)?;
                }
            }
            "kernels" => {
                refuse(!(x1546.is_array()), at1547, "not array")?;
                refuse(items_above(x1546, 8), at1547, "more than 8 items")?;
                for (i, x1550) in x1546.as_array().into_iter().flatten().enumerate() {
                    let at1551 = &At::Index(at1547, i);
                    check_tools_kernel(x1550, at1551)?;
                }
            }
            _ => {
                return at1547.fail("unknown field");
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
    for (k1552, x1553) in v.as_object().into_iter().flatten() {
        let at1554 = &At::Key(at, k1552);
        match k1552.as_str() {
            "releases" => {
                refuse(!(x1553.is_array()), at1554, "not array")?;
                refuse(items_above(x1553, 4096), at1554, "more than 4096 items")?;
                for (i, x1555) in x1553.as_array().into_iter().flatten().enumerate() {
                    let at1556 = &At::Index(at1554, i);
                    check_tools_release(x1555, at1556)?;
                }
            }
            _ => {
                return at1554.fail("unknown field");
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
    for (k1557, x1558) in v.as_object().into_iter().flatten() {
        let at1559 = &At::Key(at, k1557);
        match k1557.as_str() {
            "operation_id" => {
                refuse(!(x1558.is_string()), at1559, "not string")?;
                refuse(!fits(&RE_4, x1558), at1559, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1558.is_string()), at1559, "not string")?;
                refuse(!fits(&RE_4, x1558), at1559, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1558)), at1559, "not integer")?;
                refuse(below(x1558, 0), at1559, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1558, at1559)?;
            }
            "env" => {
                refuse(!(x1558.is_object()), at1559, "not object")?;
                refuse(fields_above(x1558, 128), at1559, "more than 128 fields")?;
                for (k1560, x1561) in x1558.as_object().into_iter().flatten() {
                    let at1562 = &At::Key(at1559, k1560);
                    refuse(!(x1561.is_string()), at1562, "not string")?;
                    refuse(
                        chars_above(x1561, 32768),
                        at1562,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1558.is_array()), at1559, "not array")?;
                refuse(items_above(x1558, 128), at1559, "more than 128 items")?;
                refuse(!unique(x1558), at1559, "items repeat")?;
                for (i, x1563) in x1558.as_array().into_iter().flatten().enumerate() {
                    let at1564 = &At::Index(at1559, i);
                    refuse(!(x1563.is_string()), at1564, "not string")?;
                    refuse(
                        chars_above(x1563, 256),
                        at1564,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1558)), at1559, "not integer")?;
                refuse(below(x1558, 0), at1559, "below 0")?;
                refuse(above(x1558, 4294967294), at1559, "above 4294967294")?;
            }
            _ => {
                return at1559.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1565, x1566) in v.as_object().into_iter().flatten() {
        let at1567 = &At::Key(at, k1565);
        match k1565.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1566)), at1567, "not integer")?;
                refuse(below(x1566, 1), at1567, "below 1")?;
                refuse(above(x1566, 32), at1567, "above 32")?;
            }
            _ => {
                return at1567.fail("unknown field");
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
    for (k1568, x1569) in v.as_object().into_iter().flatten() {
        let at1570 = &At::Key(at, k1568);
        match k1568.as_str() {
            "tenant_id" => {
                check_tenant_id(x1569, at1570)?;
            }
            "operation_id" => {
                check_operation_id(x1569, at1570)?;
            }
            "source" => {
                check_warm_source(x1569, at1570)?;
            }
            "key" => {
                check_warm_key(x1569, at1570)?;
            }
            _ => {
                return at1570.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1571, x1572) in v.as_object().into_iter().flatten() {
        let at1573 = &At::Key(at, k1571);
        match k1571.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1572, at1573)?;
            }
            _ => {
                return at1573.fail("unknown field");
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
    for (k1574, x1575) in v.as_object().into_iter().flatten() {
        let at1576 = &At::Key(at, k1574);
        match k1574.as_str() {
            "reason" => {
                refuse(!(x1575.is_string()), at1576, "not string")?;
                refuse(
                    !(matches!(
                        x1575.as_str(),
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
                    at1576,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1575.is_string()), at1576, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
            }
            _ => {
                return at1576.fail("unknown field");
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
        !fits(&RE_30, v),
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
    for (k1577, x1578) in v.as_object().into_iter().flatten() {
        let at1579 = &At::Key(at, k1577);
        match k1577.as_str() {
            "state" => {
                check_warm_resolution_state(x1578, at1579)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1578, at1579).is_ok())
                    + usize::from(x1578.is_null());
                refuse(
                    matched != 1,
                    at1579,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1578.is_string()), at1579, "not string")?;
            }
            _ => {
                return at1579.fail("unknown field");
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
    for (k1580, x1581) in v.as_object().into_iter().flatten() {
        let at1582 = &At::Key(at, k1580);
        match k1580.as_str() {
            "tenant_id" => {
                check_tenant_id(x1581, at1582)?;
            }
            "source" => {
                check_warm_source(x1581, at1582)?;
            }
            _ => {
                return at1582.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1583, x1584) in v.as_object().into_iter().flatten() {
        let at1585 = &At::Key(at, k1583);
        match k1583.as_str() {
            "kind" => {
                refuse(!(x1584.is_string()), at1585, "not string")?;
                refuse(
                    !(matches!(x1584.as_str(), Some("restore"))),
                    at1585,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1584.is_string()), at1585, "not string")?;
                refuse(chars_below(x1584, 1), at1585, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1584, 256),
                    at1585,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1585.fail("unknown field");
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
    for (k1586, x1587) in v.as_object().into_iter().flatten() {
        let at1588 = &At::Key(at, k1586);
        match k1586.as_str() {
            "tenant_id" => {
                check_tenant_id(x1587, at1588)?;
            }
            "sandbox_ids" => {
                refuse(!(x1587.is_array()), at1588, "not array")?;
                refuse(items_below(x1587, 1), at1588, "fewer than 1 items")?;
                refuse(items_above(x1587, 64), at1588, "more than 64 items")?;
                refuse(!unique(x1587), at1588, "items repeat")?;
                for (i, x1589) in x1587.as_array().into_iter().flatten().enumerate() {
                    let at1590 = &At::Index(at1588, i);
                    check_sandbox_id(x1589, at1590)?;
                }
            }
            _ => {
                return at1588.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1591, x1592) in v.as_object().into_iter().flatten() {
        let at1593 = &At::Key(at, k1591);
        match k1591.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1592, at1593)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1592, at1593)?;
            }
            _ => {
                return at1593.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1594, x1595) in v.as_object().into_iter().flatten() {
        let at1596 = &At::Key(at, k1594);
        match k1594.as_str() {
            "results" => {
                refuse(!(x1595.is_array()), at1596, "not array")?;
                for (i, x1597) in x1595.as_array().into_iter().flatten().enumerate() {
                    let at1598 = &At::Index(at1596, i);
                    check_warm_stock_kill_result(x1597, at1598)?;
                }
            }
            _ => {
                return at1596.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1599, x1600) in v.as_object().into_iter().flatten() {
        let at1601 = &At::Key(at, k1599);
        match k1599.as_str() {
            "sandboxes" => {
                refuse(!(x1600.is_array()), at1601, "not array")?;
                refuse(items_above(x1600, 1024), at1601, "more than 1024 items")?;
                for (i, x1602) in x1600.as_array().into_iter().flatten().enumerate() {
                    let at1603 = &At::Index(at1601, i);
                    check_warm_stock_listed(x1602, at1603)?;
                }
            }
            "truncated" => {
                refuse(!(x1600.is_boolean()), at1601, "not boolean")?;
            }
            _ => {
                return at1601.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1604, x1605) in v.as_object().into_iter().flatten() {
        let at1606 = &At::Key(at, k1604);
        match k1604.as_str() {
            "tenant_id" => {
                check_tenant_id(x1605, at1606)?;
            }
            "key" => {
                check_warm_key(x1605, at1606)?;
            }
            _ => {
                return at1606.fail("unknown field");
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
    for (k1607, x1608) in v.as_object().into_iter().flatten() {
        let at1609 = &At::Key(at, k1607);
        match k1607.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1608, at1609)?;
            }
            "node" => {
                check_node_id(x1608, at1609)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1608)), at1609, "not integer")?;
                refuse(below(x1608, 0), at1609, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1608.is_boolean()), at1609, "not boolean")?;
            }
            _ => {
                return at1609.fail("unknown field");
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
    for (k1610, x1611) in v.as_object().into_iter().flatten() {
        let at1612 = &At::Key(at, k1610);
        match k1610.as_str() {
            "tenant_id" => {
                check_tenant_id(x1611, at1612)?;
            }
            "template" => {
                refuse(!(x1611.is_string()), at1612, "not string")?;
                refuse(chars_below(x1611, 1), at1612, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1611, 256),
                    at1612,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1611, at1612)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1611, at1612).is_ok())
                    + usize::from(x1611.is_null());
                refuse(
                    matched != 1,
                    at1612,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1612.fail("unknown field");
            }
        }
    }
    Ok(())
}

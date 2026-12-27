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
            "mount_placeholders" => {
                refuse(!(x514.is_array()), at515, "not array")?;
                refuse(items_above(x514, 16), at515, "more than 16 items")?;
                for (i, x520) in x514.as_array().into_iter().flatten().enumerate() {
                    let at521 = &At::Index(at515, i);
                    refuse(!(x520.is_string()), at521, "not string")?;
                    refuse(chars_below(x520, 2), at521, "shorter than 2 characters")?;
                    refuse(
                        chars_above(x520, 4096),
                        at521,
                        "longer than 4096 characters",
                    )?;
                }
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
    for (k522, x523) in v.as_object().into_iter().flatten() {
        let at524 = &At::Key(at, k522);
        match k522.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x523, at524)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x523, at524).is_ok())
                    + usize::from(x523.is_null());
                refuse(
                    matched != 1,
                    at524,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at524.fail("unknown field");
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
    for (k525, x526) in v.as_object().into_iter().flatten() {
        let at527 = &At::Key(at, k525);
        match k525.as_str() {
            "instance_uid" => {
                refuse(!(x526.is_string()), at527, "not string")?;
                refuse(!fits(&RE_4, x526), at527, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at527.fail("unknown field");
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
    for (k528, x529) in v.as_object().into_iter().flatten() {
        let at530 = &At::Key(at, k528);
        match k528.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x529, at530)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x529, at530).is_ok())
                    + usize::from(x529.is_null());
                refuse(
                    matched != 1,
                    at530,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x529, at530)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x529, at530).is_ok())
                    + usize::from(x529.is_null());
                refuse(
                    matched != 1,
                    at530,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x529, at530)?;
            }
            _ => {
                return at530.fail("unknown field");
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
    for (k531, x532) in v.as_object().into_iter().flatten() {
        let at533 = &At::Key(at, k531);
        match k531.as_str() {
            "restore_format" => {
                check_restore_format(x532, at533)?;
            }
            "cpu_template" => {
                refuse(!(x532.is_string()), at533, "not string")?;
                refuse(chars_below(x532, 1), at533, "shorter than 1 characters")?;
            }
            _ => {
                return at533.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k534, x535) in v.as_object().into_iter().flatten() {
        let at536 = &At::Key(at, k534);
        match k534.as_str() {
            "mode" => {
                check_condemnation_mode(x535, at536)?;
            }
            "candidates" => {
                refuse(!(x535.is_array()), at536, "not array")?;
                refuse(items_above(x535, 50000), at536, "more than 50000 items")?;
                for (i, x537) in x535.as_array().into_iter().flatten().enumerate() {
                    let at538 = &At::Index(at536, i);
                    check_condemned_object(x537, at538)?;
                }
            }
            _ => {
                return at536.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k539, x540) in v.as_object().into_iter().flatten() {
        let at541 = &At::Key(at, k539);
        match k539.as_str() {
            "instance" => {
                check_node_instance_key(x540, at541)?;
            }
            "claimed" => {
                refuse(!(x540.is_array()), at541, "not array")?;
                refuse(!unique(x540), at541, "items repeat")?;
                for (i, x542) in x540.as_array().into_iter().flatten().enumerate() {
                    let at543 = &At::Index(at541, i);
                    check_origin_object_key(x542, at543)?;
                }
            }
            _ => {
                return at541.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k544, x545) in v.as_object().into_iter().flatten() {
        let at546 = &At::Key(at, k544);
        match k544.as_str() {
            "instance" => {
                check_node_instance_key(x545, at546)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x545)), at546, "not integer")?;
            }
            _ => {
                return at546.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k547, x548) in v.as_object().into_iter().flatten() {
        let at549 = &At::Key(at, k547);
        match k547.as_str() {
            "instances" => {
                refuse(!(x548.is_array()), at549, "not array")?;
                refuse(items_above(x548, 1024), at549, "more than 1024 items")?;
                for (i, x550) in x548.as_array().into_iter().flatten().enumerate() {
                    let at551 = &At::Index(at549, i);
                    check_node_instance_key(x550, at551)?;
                }
            }
            _ => {
                return at549.fail("unknown field");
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
    for (k552, x553) in v.as_object().into_iter().flatten() {
        let at554 = &At::Key(at, k552);
        match k552.as_str() {
            "instance" => {
                check_node_instance_key(x553, at554)?;
            }
            "admitted" => {
                refuse(!(x553.is_boolean()), at554, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x553)), at554, "not integer")?;
            }
            _ => {
                return at554.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k555, x556) in v.as_object().into_iter().flatten() {
        let at557 = &At::Key(at, k555);
        match k555.as_str() {
            "contacts" => {
                refuse(!(x556.is_array()), at557, "not array")?;
                for (i, x558) in x556.as_array().into_iter().flatten().enumerate() {
                    let at559 = &At::Index(at557, i);
                    check_node_contact_state(x558, at559)?;
                }
            }
            _ => {
                return at557.fail("unknown field");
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
    for (k560, x561) in v.as_object().into_iter().flatten() {
        let at562 = &At::Key(at, k560);
        match k560.as_str() {
            "cell_id" => {
                refuse(!(x561.is_string()), at562, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x561)), at562, "not integer")?;
                refuse(below(x561, 1), at562, "below 1")?;
            }
            "contacts" => {
                refuse(!(x561.is_array()), at562, "not array")?;
                refuse(items_above(x561, 1024), at562, "more than 1024 items")?;
                for (i, x563) in x561.as_array().into_iter().flatten().enumerate() {
                    let at564 = &At::Index(at562, i);
                    check_node_contact(x563, at564)?;
                }
            }
            _ => {
                return at562.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "not_admitted" => {
                refuse(!(x566.is_array()), at567, "not array")?;
                for (i, x568) in x566.as_array().into_iter().flatten().enumerate() {
                    let at569 = &At::Index(at567, i);
                    check_node_instance_key(x568, at569)?;
                }
            }
            _ => {
                return at567.fail("unknown field");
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
    for (k570, x571) in v.as_object().into_iter().flatten() {
        let at572 = &At::Key(at, k570);
        match k570.as_str() {
            "vendor" => {
                refuse(!(x571.is_string()), at572, "not string")?;
            }
            "family" => {
                refuse(!(x571.is_string()), at572, "not string")?;
            }
            "model" => {
                refuse(!(x571.is_string()), at572, "not string")?;
            }
            "meltdown" => {
                refuse(!(x571.is_string()), at572, "not string")?;
                refuse(chars_below(x571, 1), at572, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x571.is_string()), at572, "not string")?;
                refuse(chars_below(x571, 1), at572, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x571.is_array()), at572, "not array")?;
                refuse(items_above(x571, 32), at572, "more than 32 items")?;
                refuse(!unique(x571), at572, "items repeat")?;
                for (i, x573) in x571.as_array().into_iter().flatten().enumerate() {
                    let at574 = &At::Index(at572, i);
                    refuse(!(x573.is_string()), at574, "not string")?;
                    refuse(chars_below(x573, 1), at574, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at572.fail("unknown field");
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
    for (k575, x576) in v.as_object().into_iter().flatten() {
        let at577 = &At::Key(at, k575);
        match k575.as_str() {
            "request_id" => {
                refuse(!(x576.is_string()), at577, "not string")?;
                refuse(!fits(&RE_4, x576), at577, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x576, at577)?;
            }
            "resources" => {
                check_resource_request(x576, at577)?;
            }
            "workload" => {
                check_node_workload(x576, at577)?;
            }
            "not_after" => {
                refuse(!(is_integer(x576)), at577, "not integer")?;
                refuse(below(x576, 0), at577, "below 0")?;
            }
            _ => {
                return at577.fail("unknown field");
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
    for (k578, x579) in v.as_object().into_iter().flatten() {
        let at580 = &At::Key(at, k578);
        match k578.as_str() {
            "outcome" => {
                check_node_create_outcome(x579, at580)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x579, at580).is_ok())
                    + usize::from(x579.is_null());
                refuse(
                    matched != 1,
                    at580,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x579, at580).is_ok())
                    + usize::from(x579.is_null());
                refuse(
                    matched != 1,
                    at580,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x579, at580).is_ok())
                    + usize::from(x579.is_null());
                refuse(
                    matched != 1,
                    at580,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x579, at580).is_ok())
                    + usize::from(x579.is_null());
                refuse(
                    matched != 1,
                    at580,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x579, at580).is_ok())
                    + usize::from(x579.is_null());
                refuse(
                    matched != 1,
                    at580,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at580.fail("unknown field");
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
    for (k581, x582) in v.as_object().into_iter().flatten() {
        let at583 = &At::Key(at, k581);
        match k581.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x582)), at583, "not integer")?;
                refuse(below(x582, 0), at583, "below 0")?;
            }
            _ => {
                return at583.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k584, x585) in v.as_object().into_iter().flatten() {
        let at586 = &At::Key(at, k584);
        match k584.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x585, at586)?;
            }
            _ => {
                return at586.fail("unknown field");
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
    for (k587, x588) in v.as_object().into_iter().flatten() {
        let at589 = &At::Key(at, k587);
        match k587.as_str() {
            "instance_uid" => {
                refuse(!(x588.is_string()), at589, "not string")?;
                refuse(!fits(&RE_4, x588), at589, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x588, at589)?;
            }
            "execution_id" => {
                check_execution_id(x588, at589)?;
            }
            _ => {
                return at589.fail("unknown field");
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
    for (k590, x591) in v.as_object().into_iter().flatten() {
        let at592 = &At::Key(at, k590);
        match k590.as_str() {
            "egress_mode" => {
                check_egress_mode(x591, at592)?;
            }
            "policy_digest" => {
                refuse(!(x591.is_string()), at592, "not string")?;
                refuse(
                    !fits(&RE_3, x591),
                    at592,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x591.is_array()), at592, "not array")?;
                refuse(!unique(x591), at592, "items repeat")?;
                for (i, x593) in x591.as_array().into_iter().flatten().enumerate() {
                    let at594 = &At::Index(at592, i);
                    check_node_network_requirement(x593, at594)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x591)), at592, "not integer")?;
                refuse(below(x591, 1), at592, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x591, at592)?;
            }
            "policy" => {
                check_network_policy_binding(x591, at592)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x591)), at592, "not integer")?;
                refuse(below(x591, 1), at592, "below 1")?;
            }
            "dns" => {
                check_network_dns(x591, at592)?;
            }
            _ => {
                return at592.fail("unknown field");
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
    for (k595, x596) in v.as_object().into_iter().flatten() {
        let at597 = &At::Key(at, k595);
        match k595.as_str() {
            "toolkit" => {
                check_artifact_id(x596, at597)?;
            }
            "name" => {
                refuse(!(x596.is_string()), at597, "not string")?;
                refuse(
                    !fits(&RE_10, x596),
                    at597,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x596, at597)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x596)), at597, "not integer")?;
                refuse(below(x596, 1), at597, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x596)), at597, "not integer")?;
                refuse(below(x596, 0), at597, "below 0")?;
                refuse(above(x596, 23), at597, "above 23")?;
            }
            "copy" => {
                refuse(!(x596.is_string()), at597, "not string")?;
                refuse(!fits(&RE_4, x596), at597, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at597.fail("unknown field");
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
    for (k598, x599) in v.as_object().into_iter().flatten() {
        let at600 = &At::Key(at, k598);
        match k598.as_str() {
            "tenant_id" => {
                check_tenant_id(x599, at600)?;
            }
            "toolkit" => {
                check_artifact_id(x599, at600)?;
            }
            "name" => {
                refuse(!(x599.is_string()), at600, "not string")?;
                refuse(
                    !fits(&RE_10, x599),
                    at600,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x599, at600)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x599)), at600, "not integer")?;
                refuse(below(x599, 1), at600, "below 1")?;
            }
            "copy" => {
                refuse(!(x599.is_string()), at600, "not string")?;
                refuse(!fits(&RE_4, x599), at600, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at600.fail("unknown field");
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
    for (k601, x602) in v.as_object().into_iter().flatten() {
        let at603 = &At::Key(at, k601);
        match k601.as_str() {
            "mutation" => {
                check_node_mutation_request(x602, at603)?;
            }
            "artifact_id" => {
                check_artifact_id(x602, at603)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x602)), at603, "not integer")?;
                refuse(below(x602, 0), at603, "below 0")?;
                refuse(above(x602, 16), at603, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x602, at603)?;
            }
            "memory_compression" => {
                check_memory_compression(x602, at603)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x602)), at603, "not integer")?;
                refuse(below(x602, 100), at603, "below 100")?;
                refuse(above(x602, 600000), at603, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x602.is_boolean()), at603, "not boolean")?;
            }
            _ => {
                return at603.fail("unknown field");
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
    for (k604, x605) in v.as_object().into_iter().flatten() {
        let at606 = &At::Key(at, k604);
        match k604.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x605, at606)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x605, at606)?;
            }
            "execution_id" => {
                check_execution_id(x605, at606)?;
            }
            "continuation" => {
                check_parent_continuation(x605, at606)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x605, at606)?;
            }
            _ => {
                return at606.fail("unknown field");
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
    for (k607, x608) in v.as_object().into_iter().flatten() {
        let at609 = &At::Key(at, k607);
        match k607.as_str() {
            "instance" => {
                check_node_instance_key(x608, at609)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x608, at609).is_ok())
                    + usize::from(x608.is_null());
                refuse(
                    matched != 1,
                    at609,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at609.fail("unknown field");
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
    for (k610, x611) in v.as_object().into_iter().flatten() {
        let at612 = &At::Key(at, k610);
        match k610.as_str() {
            "migration_id" => {
                check_operation_id(x611, at612)?;
            }
            "template_ref" => {
                refuse(!(x611.is_string()), at612, "not string")?;
                refuse(chars_below(x611, 1), at612, "shorter than 1 characters")?;
                refuse(chars_above(x611, 256), at612, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x611, at612)?;
            }
            "egress_mode" => {
                check_egress_mode(x611, at612)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x611)), at612, "not integer")?;
                refuse(below(x611, 1), at612, "below 1")?;
                refuse(above(x611, 86400), at612, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x611.is_object()), at612, "not object")?;
                for (k613, x614) in x611.as_object().into_iter().flatten() {
                    let at615 = &At::Key(at612, k613);
                    refuse(!(is_integer(x614)), at615, "not integer")?;
                    refuse(below(x614, 1), at615, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x611.is_array()), at612, "not array")?;
                refuse(items_above(x611, 24), at612, "more than 24 items")?;
                for (i, x616) in x611.as_array().into_iter().flatten().enumerate() {
                    let at617 = &At::Index(at612, i);
                    check_pushed_toolkit(x616, at617)?;
                }
            }
            _ => {
                return at612.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k618, x619) in v.as_object().into_iter().flatten() {
        let at620 = &At::Key(at, k618);
        match k618.as_str() {
            "migration_id" => {
                check_operation_id(x619, at620)?;
            }
            "held_before" => {
                refuse(!(x619.is_boolean()), at620, "not boolean")?;
            }
            _ => {
                return at620.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k621, x622) in v.as_object().into_iter().flatten() {
        let at623 = &At::Key(at, k621);
        match k621.as_str() {
            "migration_id" => {
                check_operation_id(x622, at623)?;
            }
            _ => {
                return at623.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k624, x625) in v.as_object().into_iter().flatten() {
        let at626 = &At::Key(at, k624);
        match k624.as_str() {
            "released" => {
                refuse(!(x625.is_boolean()), at626, "not boolean")?;
            }
            _ => {
                return at626.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k627, x628) in v.as_object().into_iter().flatten() {
        let at629 = &At::Key(at, k627);
        match k627.as_str() {
            "node_id" => {
                check_node_id(x628, at629)?;
            }
            "instance_uid" => {
                check_instance_uid(x628, at629)?;
            }
            _ => {
                return at629.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k630, x631) in v.as_object().into_iter().flatten() {
        let at632 = &At::Key(at, k630);
        match k630.as_str() {
            "mutation" => {
                check_node_mutation_request(x631, at632)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x631, at632).is_ok())
                    + usize::from(x631.is_null());
                refuse(
                    matched != 1,
                    at632,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at632.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k633, x634) in v.as_object().into_iter().flatten() {
        let at635 = &At::Key(at, k633);
        match k633.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x634, at635)?;
            }
            "capture" => {
                check_node_live_fs_capture(x634, at635)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x634)), at635, "not integer")?;
                refuse(below(x634, 1), at635, "below 1")?;
                refuse(above(x634, 600000), at635, "above 600000")?;
            }
            _ => {
                return at635.fail("unknown field");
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
    for (k636, x637) in v.as_object().into_iter().flatten() {
        let at638 = &At::Key(at, k636);
        match k636.as_str() {
            "request_id" => {
                refuse(!(x637.is_string()), at638, "not string")?;
                refuse(!fits(&RE_4, x637), at638, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x637, at638)?;
            }
            "operation_id" => {
                check_operation_id(x637, at638)?;
            }
            "operation_digest" => {
                check_manifest_digest(x637, at638)?;
            }
            "slot" => {
                refuse(!(is_integer(x637)), at638, "not integer")?;
                refuse(below(x637, 0), at638, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x637, at638)?;
            }
            "tenant_id" => {
                check_tenant_id(x637, at638)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x637, at638)?;
            }
            "virt" => {
                check_tenant_virt(x637, at638)?;
            }
            "resources" => {
                check_resource_request(x637, at638)?;
            }
            "class" => {
                check_sandbox_class(x637, at638)?;
            }
            "limits" => {
                check_sandbox_limits(x637, at638)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x637, at638)?;
            }
            "network" => {
                check_node_network_input(x637, at638)?;
            }
            "labels" => {
                refuse(!(x637.is_object()), at638, "not object")?;
                for (k639, x640) in x637.as_object().into_iter().flatten() {
                    let at641 = &At::Key(at638, k639);
                    refuse(!(x640.is_string()), at641, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x637, at638)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x637, at638)?;
            }
            "archive_target" => {
                check_archive_target(x637, at638)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x637)), at638, "not integer")?;
                refuse(below(x637, 0), at638, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x637, at638)?;
            }
            _ => {
                return at638.fail("unknown field");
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
    for (k642, x643) in v.as_object().into_iter().flatten() {
        let at644 = &At::Key(at, k642);
        match k642.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x643, at644)?;
            }
            "slot" => {
                refuse(!(is_integer(x643)), at644, "not integer")?;
                refuse(below(x643, 0), at644, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x643, at644).is_ok())
                    + usize::from(x643.is_null());
                refuse(
                    matched != 1,
                    at644,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x643, at644).is_ok())
                    + usize::from(x643.is_null());
                refuse(
                    matched != 1,
                    at644,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at644.fail("unknown field");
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
    for (k645, x646) in v.as_object().into_iter().flatten() {
        let at647 = &At::Key(at, k645);
        match k645.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x646, at647)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x646)), at647, "not integer")?;
                refuse(below(x646, 2), at647, "below 2")?;
                refuse(above(x646, 1048576), at647, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x646.is_boolean()), at647, "not boolean")?;
            }
            _ => {
                return at647.fail("unknown field");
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
    for (k648, x649) in v.as_object().into_iter().flatten() {
        let at650 = &At::Key(at, k648);
        match k648.as_str() {
            "name" => {
                refuse(!(x649.is_string()), at650, "not string")?;
                refuse(chars_above(x649, 32), at650, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x649),
                    at650,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x649.is_string()), at650, "not string")?;
                refuse(chars_below(x649, 2), at650, "shorter than 2 characters")?;
                refuse(
                    chars_above(x649, 4096),
                    at650,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x649, at650)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x649, at650)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x649, at650)?;
            }
            "cache" => {
                refuse(!(x649.is_boolean()), at650, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x649)), at650, "not integer")?;
                refuse(below(x649, 1), at650, "below 1")?;
                refuse(above(x649, 3600), at650, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x649, at650)?;
            }
            _ => {
                return at650.fail("unknown field");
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
    for (k651, x652) in v.as_object().into_iter().flatten() {
        let at653 = &At::Key(at, k651);
        match k651.as_str() {
            "dax" => {
                check_node_mount_dax(x652, at653)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x652, at653)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x652)), at653, "not integer")?;
                refuse(below(x652, 1), at653, "below 1")?;
                refuse(above(x652, 64), at653, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x652)), at653, "not integer")?;
                refuse(below(x652, 1), at653, "below 1")?;
                refuse(above(x652, 32768), at653, "above 32768")?;
            }
            _ => {
                return at653.fail("unknown field");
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
    for (k654, x655) in v.as_object().into_iter().flatten() {
        let at656 = &At::Key(at, k654);
        match k654.as_str() {
            "kind" => {
                check_node_mount_source_kind(x655, at656)?;
            }
            "path" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(chars_below(x655, 1), at656, "shorter than 1 characters")?;
                refuse(
                    chars_above(x655, 4096),
                    at656,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(chars_below(x655, 1), at656, "shorter than 1 characters")?;
                refuse(chars_above(x655, 107), at656, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(chars_below(x655, 1), at656, "shorter than 1 characters")?;
                refuse(chars_above(x655, 512), at656, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(chars_above(x655, 64), at656, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x655),
                    at656,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(chars_below(x655, 1), at656, "shorter than 1 characters")?;
                refuse(chars_above(x655, 256), at656, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x655.is_object()), at656, "not object")?;
                for (k657, x658) in x655.as_object().into_iter().flatten() {
                    let at659 = &At::Key(at656, k657);
                    refuse(!(x658.is_string()), at659, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x655)), at656, "not integer")?;
                refuse(below(x655, 1), at656, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x655, at656)?;
            }
            "owner" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(
                    !fits(&RE_14, x655),
                    at656,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x655)), at656, "not integer")?;
                refuse(below(x655, 0), at656, "below 0")?;
                refuse(above(x655, 4095), at656, "above 4095")?;
            }
            "access" => {
                check_node_mount_access(x655, at656)?;
            }
            "subpath" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(chars_below(x655, 1), at656, "shorter than 1 characters")?;
                refuse(chars_above(x655, 512), at656, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x655.is_string()), at656, "not string")?;
                refuse(
                    !fits(&RE_9, x655),
                    at656,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at656.fail("unknown field");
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
    for (k660, x661) in v.as_object().into_iter().flatten() {
        let at662 = &At::Key(at, k660);
        match k660.as_str() {
            "request_id" => {
                refuse(!(x661.is_string()), at662, "not string")?;
                refuse(!fits(&RE_4, x661), at662, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x661, at662)?;
            }
            "operation_digest" => {
                check_manifest_digest(x661, at662)?;
            }
            "tenant_id" => {
                check_tenant_id(x661, at662)?;
            }
            _ => {
                return at662.fail("unknown field");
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
    for (k663, x664) in v.as_object().into_iter().flatten() {
        let at665 = &At::Key(at, k663);
        match k663.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x664)), at665, "not integer")?;
                refuse(below(x664, 0), at665, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x664, at665)?;
            }
            _ => {
                return at665.fail("unknown field");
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
    for (k666, x667) in v.as_object().into_iter().flatten() {
        let at668 = &At::Key(at, k666);
        match k666.as_str() {
            "egress_mode" => {
                check_egress_mode(x667, at668)?;
            }
            "required_capabilities" => {
                refuse(!(x667.is_array()), at668, "not array")?;
                refuse(!unique(x667), at668, "items repeat")?;
                for (i, x669) in x667.as_array().into_iter().flatten().enumerate() {
                    let at670 = &At::Index(at668, i);
                    check_node_network_requirement(x669, at670)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x667)), at668, "not integer")?;
                refuse(below(x667, 1), at668, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x667, at668)?;
            }
            "policy" => {
                check_network_policy_binding(x667, at668)?;
            }
            "inline" => {
                check_network_policy_document(x667, at668)?;
            }
            "dns" => {
                check_network_dns(x667, at668)?;
            }
            _ => {
                return at668.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k671, x672) in v.as_object().into_iter().flatten() {
        let at673 = &At::Key(at, k671);
        match k671.as_str() {
            "tenant_id" => {
                check_tenant_id(x672, at673)?;
            }
            "required" => {
                refuse(!(x672.is_array()), at673, "not array")?;
                refuse(items_above(x672, 16), at673, "more than 16 items")?;
                refuse(!unique(x672), at673, "items repeat")?;
                for (i, x674) in x672.as_array().into_iter().flatten().enumerate() {
                    let at675 = &At::Index(at673, i);
                    check_network_policy_reference(x674, at675)?;
                }
            }
            _ => {
                return at673.fail("unknown field");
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
    for (k676, x677) in v.as_object().into_iter().flatten() {
        let at678 = &At::Key(at, k676);
        match k676.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x677, at678)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x677)), at678, "not integer")?;
                refuse(below(x677, 0), at678, "below 0")?;
            }
            "revoked" => {
                refuse(!(x677.is_boolean()), at678, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x677, at678)?;
            }
            _ => {
                return at678.fail("unknown field");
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
    for (k679, x680) in v.as_object().into_iter().flatten() {
        let at681 = &At::Key(at, k679);
        match k679.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x680)), at681, "not integer")?;
                refuse(below(x680, 1), at681, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x680, at681)?;
            }
            "created_at" => {
                refuse(!(is_integer(x680)), at681, "not integer")?;
            }
            _ => {
                return at681.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "notices" => {
                refuse(!(x683.is_array()), at684, "not array")?;
                refuse(items_below(x683, 1), at684, "fewer than 1 items")?;
                refuse(items_above(x683, 1024), at684, "more than 1024 items")?;
                for (i, x685) in x683.as_array().into_iter().flatten().enumerate() {
                    let at686 = &At::Index(at684, i);
                    check_node_notice_request(x685, at686)?;
                }
            }
            _ => {
                return at684.fail("unknown field");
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
    for (k687, x688) in v.as_object().into_iter().flatten() {
        let at689 = &At::Key(at, k687);
        match k687.as_str() {
            "notices" => {
                refuse(!(x688.is_array()), at689, "not array")?;
                for (i, x690) in x688.as_array().into_iter().flatten().enumerate() {
                    let at691 = &At::Index(at689, i);
                    check_node_notice(x690, at691)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x688) || x688.is_null()),
                    at689,
                    "not integer or null",
                )?;
                refuse(below(x688, 0), at689, "below 0")?;
            }
            _ => {
                return at689.fail("unknown field");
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
    for (k692, x693) in v.as_object().into_iter().flatten() {
        let at694 = &At::Key(at, k692);
        match k692.as_str() {
            "kind" => {
                check_node_notice_kind(x693, at694)?;
            }
            "subject" => {
                refuse(!(x693.is_string()), at694, "not string")?;
                refuse(chars_below(x693, 1), at694, "shorter than 1 characters")?;
                refuse(chars_above(x693, 128), at694, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x693, at694)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x693, at694).is_ok())
                    + usize::from(x693.is_null());
                refuse(
                    matched != 1,
                    at694,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x693, at694)?;
            }
            _ => {
                return at694.fail("unknown field");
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
    for (k695, x696) in v.as_object().into_iter().flatten() {
        let at697 = &At::Key(at, k695);
        match k695.as_str() {
            "name" => {
                check_node_image_digest(x696, at697)?;
            }
            "copy" => {
                check_copy_id(x696, at697)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x696)), at697, "not integer")?;
                refuse(below(x696, 1), at697, "below 1")?;
            }
            _ => {
                return at697.fail("unknown field");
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
    for (k698, x699) in v.as_object().into_iter().flatten() {
        let at700 = &At::Key(at, k698);
        match k698.as_str() {
            "origin" => {
                check_origin_id(x699, at700)?;
            }
            "objects" => {
                refuse(!(x699.is_array()), at700, "not array")?;
                refuse(items_below(x699, 1), at700, "fewer than 1 items")?;
                refuse(items_above(x699, 64), at700, "more than 64 items")?;
                for (i, x701) in x699.as_array().into_iter().flatten().enumerate() {
                    let at702 = &At::Index(at700, i);
                    check_node_object_copy(x701, at702)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x699)), at700, "not integer")?;
            }
            _ => {
                return at700.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k703, x704) in v.as_object().into_iter().flatten() {
        let at705 = &At::Key(at, k703);
        match k703.as_str() {
            "verified" => {
                refuse(!(x704.is_array()), at705, "not array")?;
                refuse(items_above(x704, 64), at705, "more than 64 items")?;
                for (i, x706) in x704.as_array().into_iter().flatten().enumerate() {
                    let at707 = &At::Index(at705, i);
                    check_node_image_digest(x706, at707)?;
                }
            }
            _ => {
                return at705.fail("unknown field");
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
    for (k708, x709) in v.as_object().into_iter().flatten() {
        let at710 = &At::Key(at, k708);
        match k708.as_str() {
            "operation_id" => {
                check_operation_id(x709, at710)?;
            }
            "disposition_url" => {
                refuse(!(x709.is_string()), at710, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x709, at710)?;
            }
            _ => {
                return at710.fail("unknown field");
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
    for (k711, x712) in v.as_object().into_iter().flatten() {
        let at713 = &At::Key(at, k711);
        match k711.as_str() {
            "operation_id" => {
                check_operation_id(x712, at713)?;
            }
            "disposition" => {
                check_disposition(x712, at713)?;
            }
            "phase" => {
                check_node_operation_phase(x712, at713)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x712)), at713, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x712, at713).is_ok())
                    + usize::from(x712.is_null());
                refuse(
                    matched != 1,
                    at713,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at713.fail("unknown field");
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
    for (k714, x715) in v.as_object().into_iter().flatten() {
        let at716 = &At::Key(at, k714);
        match k714.as_str() {
            "mutation" => {
                check_node_mutation_request(x715, at716)?;
            }
            "kind" => {
                check_pause_kind(x715, at716)?;
            }
            "retention" => {
                check_pause_retention(x715, at716)?;
            }
            "reuse" => {
                check_snapshot_reuse(x715, at716)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x715)), at716, "not integer")?;
                refuse(below(x715, 1), at716, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x715, at716)?;
            }
            "memory_compression" => {
                check_memory_compression(x715, at716)?;
            }
            "handoff" => {
                check_handoff_plan(x715, at716)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x715)), at716, "not integer")?;
                refuse(below(x715, 100), at716, "below 100")?;
                refuse(above(x715, 600000), at716, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x715.is_boolean()), at716, "not boolean")?;
            }
            _ => {
                return at716.fail("unknown field");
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
    for (k717, x718) in v.as_object().into_iter().flatten() {
        let at719 = &At::Key(at, k717);
        match k717.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x718, at719)?;
            }
            "source_execution_id" => {
                check_execution_id(x718, at719)?;
            }
            "tenancy" => {
                check_tenancy(x718, at719)?;
            }
            "state" => {
                refuse(!(x718.is_string()), at719, "not string")?;
                refuse(
                    !(matches!(x718.as_str(), Some("paused_local_ready"))),
                    at719,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x718, at719)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x718, at719)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x718)), at719, "not integer")?;
            }
            _ => {
                return at719.fail("unknown field");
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
    for (k720, x721) in v.as_object().into_iter().flatten() {
        let at722 = &At::Key(at, k720);
        match k720.as_str() {
            "endpoint_id" => {
                refuse(!(x721.is_string()), at722, "not string")?;
                refuse(!fits(&RE_1, x721), at722, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x721.is_array()), at722, "not array")?;
                refuse(items_above(x721, 32), at722, "more than 32 items")?;
                for (i, x723) in x721.as_array().into_iter().flatten().enumerate() {
                    let at724 = &At::Index(at722, i);
                    refuse(!(x723.is_string()), at724, "not string")?;
                    refuse(chars_below(x723, 1), at724, "shorter than 1 characters")?;
                    refuse(chars_above(x723, 256), at724, "longer than 256 characters")?;
                }
            }
            _ => {
                return at722.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k725, x726) in v.as_object().into_iter().flatten() {
        let at727 = &At::Key(at, k725);
        match k725.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
            }
            "outcome" => {
                refuse(!(x726.is_string()), at727, "not string")?;
                refuse(
                    !(matches!(x726.as_str(), Some("unreachable"))),
                    at727,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at727.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k728, x729) in v.as_object().into_iter().flatten() {
        let at730 = &At::Key(at, k728);
        match k728.as_str() {
            "class" => {
                check_node_publication_failure_class(x729, at730)?;
            }
            "reason" => {
                refuse(!(x729.is_string()), at730, "not string")?;
            }
            _ => {
                return at730.fail("unknown field");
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
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "operation_id" => {
                check_operation_id(x732, at733)?;
            }
            "fence" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
                refuse(below(x732, 0), at733, "below 0")?;
            }
            "stale" => {
                refuse(!(x732.is_array()), at733, "not array")?;
                refuse(items_above(x732, 4096), at733, "more than 4096 items")?;
                for (i, x734) in x732.as_array().into_iter().flatten().enumerate() {
                    let at735 = &At::Index(at733, i);
                    check_origin_object_name(x734, at735)?;
                }
            }
            "ready" => {
                refuse(!(x732.is_boolean()), at733, "not boolean")?;
            }
            _ => {
                return at733.fail("unknown field");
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
    for (k736, x737) in v.as_object().into_iter().flatten() {
        let at738 = &At::Key(at, k736);
        match k736.as_str() {
            "artifact_id" => {
                check_artifact_id(x737, at738)?;
            }
            "operation_id" => {
                check_operation_id(x737, at738)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x737, at738).is_ok())
                    + usize::from(x737.is_null());
                refuse(
                    matched != 1,
                    at738,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x737, at738).is_ok())
                    + usize::from(x737.is_null());
                refuse(
                    matched != 1,
                    at738,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x737)), at738, "not integer")?;
                refuse(below(x737, 0), at738, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x737, at738)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x737) || x737.is_null()),
                    at738,
                    "not integer or null",
                )?;
                refuse(below(x737, 1), at738, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x737) || x737.is_null()),
                    at738,
                    "not integer or null",
                )?;
                refuse(below(x737, 1), at738, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x737) || x737.is_null()),
                    at738,
                    "not integer or null",
                )?;
                refuse(below(x737, 1), at738, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x737.is_string() || x737.is_null()),
                    at738,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x737, at738).is_ok())
                    + usize::from(x737.is_null());
                refuse(
                    matched != 1,
                    at738,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x737, at738).is_ok())
                    + usize::from(x737.is_null());
                refuse(
                    matched != 1,
                    at738,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x737.is_array()), at738, "not array")?;
                refuse(items_above(x737, 4096), at738, "more than 4096 items")?;
                for (i, x739) in x737.as_array().into_iter().flatten().enumerate() {
                    let at740 = &At::Index(at738, i);
                    check_object_copy_ref(x739, at740)?;
                }
            }
            "object_digests" => {
                refuse(!(x737.is_array()), at738, "not array")?;
                refuse(!unique(x737), at738, "items repeat")?;
                for (i, x741) in x737.as_array().into_iter().flatten().enumerate() {
                    let at742 = &At::Index(at738, i);
                    check_origin_object_name(x741, at742)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x737) || x737.is_null()),
                    at738,
                    "not integer or null",
                )?;
                refuse(below(x737, 1), at738, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x737, at738).is_ok())
                    + usize::from(x737.is_null());
                refuse(
                    matched != 1,
                    at738,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x737, at738)?;
            }
            _ => {
                return at738.fail("unknown field");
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
    for (k743, x744) in v.as_object().into_iter().flatten() {
        let at745 = &At::Key(at, k743);
        match k743.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x744, at745)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x744, at745)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x744, at745)?;
            }
            "start" => {
                check_template_start(x744, at745)?;
            }
            "memory_compression" => {
                check_memory_compression(x744, at745)?;
            }
            "tools" => {
                check_template_tools(x744, at745)?;
            }
            _ => {
                return at745.fail("unknown field");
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
    for (k746, x747) in v.as_object().into_iter().flatten() {
        let at748 = &At::Key(at, k746);
        match k746.as_str() {
            "instance" => {
                check_node_instance_key(x747, at748)?;
            }
            "node_tag" => {
                check_node_tag(x747, at748)?;
            }
            "control_address" => {
                refuse(!(x747.is_string()), at748, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x747.is_string()), at748, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x747, at748).is_ok())
                    + usize::from(x747.is_null());
                refuse(
                    matched != 1,
                    at748,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x747.is_boolean()), at748, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x747)), at748, "not integer")?;
                refuse(below(x747, 1), at748, "below 1")?;
                refuse(above(x747, 300), at748, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x747)), at748, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x747, at748)?;
            }
            "capabilities" => {
                refuse(!(x747.is_array()), at748, "not array")?;
                refuse(!unique(x747), at748, "items repeat")?;
                for (i, x749) in x747.as_array().into_iter().flatten().enumerate() {
                    let at750 = &At::Index(at748, i);
                    refuse(!(x749.is_string()), at750, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x747, at748)?;
            }
            "network" => {
                check_network_capability(x747, at748)?;
            }
            "cpu" => {
                check_node_cpu_label(x747, at748)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x747, at748).is_ok())
                    + usize::from(x747.is_null());
                refuse(
                    matched != 1,
                    at748,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x747, at748)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x747, at748)?;
            }
            "peer" => {
                check_node_peer_endpoint(x747, at748)?;
            }
            _ => {
                return at748.fail("unknown field");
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
    for (k751, x752) in v.as_object().into_iter().flatten() {
        let at753 = &At::Key(at, k751);
        match k751.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x752)), at753, "not integer")?;
                refuse(below(x752, 0), at753, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x752.is_array()), at753, "not array")?;
                for (i, x754) in x752.as_array().into_iter().flatten().enumerate() {
                    let at755 = &At::Index(at753, i);
                    check_condemnation(x754, at755)?;
                }
            }
            _ => {
                return at753.fail("unknown field");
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
    for (k756, x757) in v.as_object().into_iter().flatten() {
        let at758 = &At::Key(at, k756);
        match k756.as_str() {
            "instance" => {
                check_node_instance_key(x757, at758)?;
            }
            "node_tag" => {
                check_node_tag(x757, at758)?;
            }
            "control_address" => {
                refuse(!(x757.is_string()), at758, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x757.is_string()), at758, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x757, at758).is_ok())
                    + usize::from(x757.is_null());
                refuse(
                    matched != 1,
                    at758,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x757)), at758, "not integer")?;
                refuse(below(x757, 1), at758, "below 1")?;
                refuse(above(x757, 300), at758, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x757)), at758, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x757, at758)?;
            }
            "capabilities" => {
                refuse(!(x757.is_array()), at758, "not array")?;
                refuse(!unique(x757), at758, "items repeat")?;
                for (i, x759) in x757.as_array().into_iter().flatten().enumerate() {
                    let at760 = &At::Index(at758, i);
                    refuse(!(x759.is_string()), at760, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x757, at758)?;
            }
            "network" => {
                check_network_capability(x757, at758)?;
            }
            "cpu" => {
                check_node_cpu_label(x757, at758)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x757, at758).is_ok())
                    + usize::from(x757.is_null());
                refuse(
                    matched != 1,
                    at758,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x757, at758)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x757, at758)?;
            }
            "peer" => {
                check_node_peer_endpoint(x757, at758)?;
            }
            _ => {
                return at758.fail("unknown field");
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
    for (k761, x762) in v.as_object().into_iter().flatten() {
        let at763 = &At::Key(at, k761);
        match k761.as_str() {
            "epoch" => {
                check_feed_epoch(x762, at763)?;
            }
            "revision" => {
                refuse(!(is_integer(x762)), at763, "not integer")?;
                refuse(below(x762, 0), at763, "below 0")?;
            }
            "nodes" => {
                refuse(!(x762.is_array()), at763, "not array")?;
                for (i, x764) in x762.as_array().into_iter().flatten().enumerate() {
                    let at765 = &At::Index(at763, i);
                    check_node_record(x764, at765)?;
                }
            }
            _ => {
                return at763.fail("unknown field");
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
    for (k766, x767) in v.as_object().into_iter().flatten() {
        let at768 = &At::Key(at, k766);
        match k766.as_str() {
            "mutation" => {
                check_node_mutation_request(x767, at768)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x767)), at768, "not integer")?;
                refuse(below(x767, 1), at768, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x767)), at768, "not integer")?;
                refuse(below(x767, 1), at768, "below 1")?;
                refuse(above(x767, 32), at768, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x767)), at768, "not integer")?;
                refuse(below(x767, 1), at768, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x767, at768)?;
            }
            _ => {
                return at768.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k769, x770) in v.as_object().into_iter().flatten() {
        let at771 = &At::Key(at, k769);
        refuse(!(is_integer(x770)), at771, "not integer")?;
        refuse(below(x770, 0), at771, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k772, x773) in v.as_object().into_iter().flatten() {
        let at774 = &At::Key(at, k772);
        match k772.as_str() {
            "revision" => {
                refuse(!(is_integer(x773)), at774, "not integer")?;
                refuse(below(x773, 1), at774, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x773.is_array()), at774, "not array")?;
                for (i, x775) in x773.as_array().into_iter().flatten().enumerate() {
                    let at776 = &At::Index(at774, i);
                    refuse(!(x775.is_string()), at776, "not string")?;
                }
            }
            _ => {
                return at774.fail("unknown field");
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
    for (k777, x778) in v.as_object().into_iter().flatten() {
        let at779 = &At::Key(at, k777);
        match k777.as_str() {
            "mutation" => {
                check_node_mutation_request(x778, at779)?;
            }
            "expected_instance" => {
                check_node_instance_key(x778, at779)?;
            }
            "run" => {
                check_node_run_fence(x778, at779)?;
            }
            "restart" => {
                check_restart_application_request(x778, at779)?;
            }
            _ => {
                return at779.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k780, x781) in v.as_object().into_iter().flatten() {
        let at782 = &At::Key(at, k780);
        match k780.as_str() {
            "tenancy" => {
                check_tenancy(x781, at782)?;
            }
            "operation_id" => {
                check_operation_id(x781, at782)?;
            }
            _ => {
                return at782.fail("unknown field");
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
    for (k783, x784) in v.as_object().into_iter().flatten() {
        let at785 = &At::Key(at, k783);
        match k783.as_str() {
            "tenancy" => {
                check_tenancy(x784, at785)?;
            }
            "operation_id" => {
                check_operation_id(x784, at785)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x784)), at785, "not integer")?;
            }
            _ => {
                return at785.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k786, x787) in v.as_object().into_iter().flatten() {
        let at788 = &At::Key(at, k786);
        match k786.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x787, at788)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x787, at788).is_ok())
                    + usize::from(x787.is_null());
                refuse(
                    matched != 1,
                    at788,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at788.fail("unknown field");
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
    for (k789, x790) in v.as_object().into_iter().flatten() {
        let at791 = &At::Key(at, k789);
        match k789.as_str() {
            "restart_application" => {
                refuse(!(x790.is_boolean()), at791, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(!fits(&RE_4, x790), at791, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x790, at791)?;
            }
            "operation_digest" => {
                check_manifest_digest(x790, at791)?;
            }
            "tenant_id" => {
                check_tenant_id(x790, at791)?;
            }
            "tenancy" => {
                check_tenancy(x790, at791)?;
            }
            "instance_uid" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(!fits(&RE_4, x790), at791, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x790, at791)?;
            }
            "resume_mode" => {
                check_resume_mode(x790, at791)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x790, at791)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x790, at791)?;
            }
            "virt" => {
                check_tenant_virt(x790, at791)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x790, at791)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x790, at791)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
                refuse(below(x790, 0), at791, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x790, at791)?;
            }
            "archive_target" => {
                check_archive_target(x790, at791)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x790, at791)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x790, at791)?;
            }
            "expiry" => {
                check_restore_expiry(x790, at791)?;
            }
            "activation" => {
                check_restore_activation(x790, at791)?;
            }
            "inbound_hold" => {
                check_operation_id(x790, at791)?;
            }
            _ => {
                return at791.fail("unknown field");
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
    for (k792, x793) in v.as_object().into_iter().flatten() {
        let at794 = &At::Key(at, k792);
        match k792.as_str() {
            "kind" => {
                refuse(!(x793.is_string()), at794, "not string")?;
                refuse(
                    !(matches!(x793.as_str(), Some("restore_snapshot_configured"))),
                    at794,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x793.is_string()), at794, "not string")?;
                refuse(chars_below(x793, 1), at794, "shorter than 1 characters")?;
                refuse(chars_above(x793, 256), at794, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x793, at794)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x793, at794)?;
            }
            "mounts" => {
                refuse(!(x793.is_array()), at794, "not array")?;
                refuse(items_above(x793, 64), at794, "more than 64 items")?;
                for (i, x795) in x793.as_array().into_iter().flatten().enumerate() {
                    let at796 = &At::Index(at794, i);
                    check_node_mount_declaration(x795, at796)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x793, at794)?;
            }
            _ => {
                return at794.fail("unknown field");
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
    for (k797, x798) in v.as_object().into_iter().flatten() {
        let at799 = &At::Key(at, k797);
        match k797.as_str() {
            "kind" => {
                refuse(!(x798.is_string()), at799, "not string")?;
                refuse(
                    !(matches!(x798.as_str(), Some("restore_snapshot_registered"))),
                    at799,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x798, at799)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x798, at799)?;
            }
            "application" => {
                check_template_start(x798, at799)?;
            }
            "mounts" => {
                refuse(!(x798.is_array()), at799, "not array")?;
                refuse(items_above(x798, 64), at799, "more than 64 items")?;
                for (i, x800) in x798.as_array().into_iter().flatten().enumerate() {
                    let at801 = &At::Index(at799, i);
                    check_node_mount_declaration(x800, at801)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x798, at799)?;
            }
            _ => {
                return at799.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k802, x803) in v.as_object().into_iter().flatten() {
        let at804 = &At::Key(at, k802);
        match k802.as_str() {
            "kind" => {
                refuse(!(x803.is_string()), at804, "not string")?;
                refuse(
                    !(matches!(x803.as_str(), Some("restore_startup_local"))),
                    at804,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x803.is_string()), at804, "not string")?;
                refuse(chars_below(x803, 1), at804, "shorter than 1 characters")?;
                refuse(chars_above(x803, 256), at804, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x803, at804)?;
            }
            "warm" => {
                check_node_warm_spec(x803, at804)?;
            }
            "mounts" => {
                refuse(!(x803.is_array()), at804, "not array")?;
                refuse(items_above(x803, 64), at804, "more than 64 items")?;
                for (i, x805) in x803.as_array().into_iter().flatten().enumerate() {
                    let at806 = &At::Index(at804, i);
                    check_node_mount_declaration(x805, at806)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x803, at804)?;
            }
            "toolkit_mounts" => {
                refuse(!(x803.is_array()), at804, "not array")?;
                refuse(items_above(x803, 8), at804, "more than 8 items")?;
                for (i, x807) in x803.as_array().into_iter().flatten().enumerate() {
                    let at808 = &At::Index(at804, i);
                    check_node_toolkit_mount(x807, at808)?;
                }
            }
            "export_path" => {
                refuse(!(x803.is_string()), at804, "not string")?;
                refuse(chars_below(x803, 2), at804, "shorter than 2 characters")?;
                refuse(
                    chars_above(x803, 4096),
                    at804,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at804.fail("unknown field");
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
    for (k809, x810) in v.as_object().into_iter().flatten() {
        let at811 = &At::Key(at, k809);
        match k809.as_str() {
            "kind" => {
                refuse(!(x810.is_string()), at811, "not string")?;
                refuse(
                    !(matches!(x810.as_str(), Some("restore_startup_registered"))),
                    at811,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x810, at811)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x810, at811)?;
            }
            "warm" => {
                check_node_warm_spec(x810, at811)?;
            }
            "application" => {
                check_template_start(x810, at811)?;
            }
            "mounts" => {
                refuse(!(x810.is_array()), at811, "not array")?;
                refuse(items_above(x810, 64), at811, "more than 64 items")?;
                for (i, x812) in x810.as_array().into_iter().flatten().enumerate() {
                    let at813 = &At::Index(at811, i);
                    check_node_mount_declaration(x812, at813)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x810, at811)?;
            }
            "toolkit_mounts" => {
                refuse(!(x810.is_array()), at811, "not array")?;
                refuse(items_above(x810, 8), at811, "more than 8 items")?;
                for (i, x814) in x810.as_array().into_iter().flatten().enumerate() {
                    let at815 = &At::Index(at811, i);
                    check_node_toolkit_mount(x814, at815)?;
                }
            }
            "export_path" => {
                refuse(!(x810.is_string()), at811, "not string")?;
                refuse(chars_below(x810, 2), at811, "shorter than 2 characters")?;
                refuse(
                    chars_above(x810, 4096),
                    at811,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at811.fail("unknown field");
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
    for (k816, x817) in v.as_object().into_iter().flatten() {
        let at818 = &At::Key(at, k816);
        match k816.as_str() {
            "state" => {
                check_node_restore_state(x817, at818)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x817, at818).is_ok())
                    + usize::from(x817.is_null());
                refuse(
                    matched != 1,
                    at818,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at818.fail("unknown field");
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
    for (k819, x820) in v.as_object().into_iter().flatten() {
        let at821 = &At::Key(at, k819);
        match k819.as_str() {
            "sandbox" => {
                check_node_sandbox_record(x820, at821)?;
            }
            "resume_mode" => {
                check_resume_mode(x820, at821)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x820, at821)?;
            }
            _ => {
                return at821.fail("unknown field");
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
    for (k822, x823) in v.as_object().into_iter().flatten() {
        let at824 = &At::Key(at, k822);
        match k822.as_str() {
            "restart_application" => {
                refuse(!(x823.is_boolean()), at824, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x823.is_string()), at824, "not string")?;
                refuse(!fits(&RE_4, x823), at824, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x823, at824)?;
            }
            "operation_digest" => {
                check_manifest_digest(x823, at824)?;
            }
            "tenant_id" => {
                check_tenant_id(x823, at824)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x823, at824)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x823, at824)?;
            }
            "network_authority" => {
                check_node_network_authority(x823, at824)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x823)), at824, "not integer")?;
                refuse(below(x823, 1), at824, "below 1")?;
                refuse(above(x823, 32), at824, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x823)), at824, "not integer")?;
                refuse(below(x823, 1), at824, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x823, at824)?;
            }
            _ => {
                return at824.fail("unknown field");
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
    for (k825, x826) in v.as_object().into_iter().flatten() {
        let at827 = &At::Key(at, k825);
        match k825.as_str() {
            "node" => {
                check_node_record(x826, at827)?;
            }
            "ends" => {
                refuse(!(is_integer(x826)), at827, "not integer")?;
                refuse(below(x826, 0), at827, "below 0")?;
            }
            "restores" => {
                refuse(!(is_integer(x826)), at827, "not integer")?;
                refuse(below(x826, 0), at827, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x826)), at827, "not integer")?;
                refuse(below(x826, 0), at827, "below 0")?;
            }
            _ => {
                return at827.fail("unknown field");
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
    for (k828, x829) in v.as_object().into_iter().flatten() {
        let at830 = &At::Key(at, k828);
        match k828.as_str() {
            "mutation" => {
                check_node_mutation_request(x829, at830)?;
            }
            "execution_id" => {
                check_execution_id(x829, at830)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x829, at830)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x829, at830)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x829, at830)?;
            }
            _ => {
                return at830.fail("unknown field");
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
    for (k831, x832) in v.as_object().into_iter().flatten() {
        let at833 = &At::Key(at, k831);
        match k831.as_str() {
            "operation_id" => {
                check_operation_id(x832, at833)?;
            }
            "blocks" => {
                refuse(!(is_integer(x832)), at833, "not integer")?;
                refuse(below(x832, 0), at833, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x832)), at833, "not integer")?;
                refuse(below(x832, 1), at833, "below 1")?;
            }
            _ => {
                return at833.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k834, x835) in v.as_object().into_iter().flatten() {
        let at836 = &At::Key(at, k834);
        match k834.as_str() {
            "mutation" => {
                check_node_mutation_request(x835, at836)?;
            }
            _ => {
                return at836.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k837, x838) in v.as_object().into_iter().flatten() {
        let at839 = &At::Key(at, k837);
        match k837.as_str() {
            "tenancy" => {
                check_tenancy(x838, at839)?;
            }
            "execution_id" => {
                check_execution_id(x838, at839)?;
            }
            _ => {
                return at839.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k840, x841) in v.as_object().into_iter().flatten() {
        let at842 = &At::Key(at, k840);
        match k840.as_str() {
            "export_path" => {
                refuse(!(x841.is_string()), at842, "not string")?;
                refuse(chars_below(x841, 2), at842, "shorter than 2 characters")?;
                refuse(
                    chars_above(x841, 4096),
                    at842,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x841.is_array()), at842, "not array")?;
                refuse(items_above(x841, 16), at842, "more than 16 items")?;
                for (i, x843) in x841.as_array().into_iter().flatten().enumerate() {
                    let at844 = &At::Index(at842, i);
                    check_node_export(x843, at844)?;
                }
            }
            _ => {
                return at842.fail("unknown field");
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
    for (k845, x846) in v.as_object().into_iter().flatten() {
        let at847 = &At::Key(at, k845);
        match k845.as_str() {
            "mutation" => {
                check_node_mutation_request(x846, at847)?;
            }
            "labels" => {
                refuse(!(x846.is_object()), at847, "not object")?;
                for (k848, x849) in x846.as_object().into_iter().flatten() {
                    let at850 = &At::Key(at847, k848);
                    refuse(!(x849.is_string()), at850, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x846, at847)?;
            }
            _ => {
                return at847.fail("unknown field");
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
    for (k851, x852) in v.as_object().into_iter().flatten() {
        let at853 = &At::Key(at, k851);
        match k851.as_str() {
            "tenant_id" => {
                check_tenant_id(x852, at853)?;
            }
            "cursor" => {
                refuse(
                    !(x852.is_string() || x852.is_null()),
                    at853,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x852)), at853, "not integer")?;
                refuse(below(x852, 1), at853, "below 1")?;
                refuse(above(x852, 1000), at853, "above 1000")?;
            }
            "labels" => {
                refuse(!(x852.is_object()), at853, "not object")?;
                refuse(fields_above(x852, 16), at853, "more than 16 fields")?;
                for (k854, x855) in x852.as_object().into_iter().flatten() {
                    let at856 = &At::Key(at853, k854);
                    refuse(!(x855.is_string()), at856, "not string")?;
                }
            }
            "states" => {
                refuse(!(x852.is_array()), at853, "not array")?;
                refuse(items_above(x852, 32), at853, "more than 32 items")?;
                for (i, x857) in x852.as_array().into_iter().flatten().enumerate() {
                    let at858 = &At::Index(at853, i);
                    check_node_sandbox_lifecycle(x857, at858)?;
                }
            }
            _ => {
                return at853.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k859, x860) in v.as_object().into_iter().flatten() {
        let at861 = &At::Key(at, k859);
        match k859.as_str() {
            "sandboxes" => {
                refuse(!(x860.is_array()), at861, "not array")?;
                for (i, x862) in x860.as_array().into_iter().flatten().enumerate() {
                    let at863 = &At::Index(at861, i);
                    check_node_sandbox_record(x862, at863)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x860.is_string() || x860.is_null()),
                    at861,
                    "not string or null",
                )?;
            }
            _ => {
                return at861.fail("unknown field");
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
    for (k864, x865) in v.as_object().into_iter().flatten() {
        let at866 = &At::Key(at, k864);
        match k864.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x865, at866)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x865, at866).is_ok())
                    + usize::from(x865.is_null());
                refuse(
                    matched != 1,
                    at866,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x865, at866)?;
            }
            "template_ref" => {
                refuse(!(x865.is_string()), at866, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x865, at866)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x865, at866)?;
            }
            "backend" => {
                check_node_backend(x865, at866)?;
            }
            "cpu_template" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 1), at866, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x865, at866)?;
            }
            "tenancy" => {
                check_tenancy(x865, at866)?;
            }
            "owner" => {
                check_node_instance_key(x865, at866)?;
            }
            "seq" => {
                check_node_sequence(x865, at866)?;
            }
            "resources" => {
                check_resource_request(x865, at866)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
                refuse(below(x865, 1), at866, "below 1")?;
                refuse(above(x865, 32), at866, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x865, at866)?;
            }
            "class" => {
                check_sandbox_class(x865, at866)?;
            }
            "limits" => {
                check_sandbox_limits(x865, at866)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x865, at866)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x865, at866)?;
            }
            "labels" => {
                refuse(!(x865.is_object()), at866, "not object")?;
                for (k867, x868) in x865.as_object().into_iter().flatten() {
                    let at869 = &At::Key(at866, k867);
                    refuse(!(x868.is_string()), at869, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x865, at866)?;
            }
            "effective_network" => {
                check_node_effective_network(x865, at866)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x865, at866).is_ok())
                    + usize::from(x865.is_null());
                refuse(
                    matched != 1,
                    at866,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x865, at866).is_ok())
                    + usize::from(x865.is_null());
                refuse(
                    matched != 1,
                    at866,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x865, at866).is_ok())
                    + usize::from(x865.is_null());
                refuse(
                    matched != 1,
                    at866,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x865, at866)?;
            }
            "application_start" => {
                check_application_start(x865, at866)?;
            }
            "warm_key" => {
                check_warm_key(x865, at866)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x865, at866)?;
            }
            "ended_here" => {
                refuse(!(x865.is_boolean()), at866, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x865.is_boolean()), at866, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x865.is_array()), at866, "not array")?;
                refuse(items_above(x865, 64), at866, "more than 64 items")?;
                for (i, x870) in x865.as_array().into_iter().flatten().enumerate() {
                    let at871 = &At::Index(at866, i);
                    check_node_mount_declaration(x870, at871)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x865, at866)?;
            }
            "toolkit_mounts" => {
                refuse(!(x865.is_array()), at866, "not array")?;
                refuse(items_above(x865, 8), at866, "more than 8 items")?;
                for (i, x872) in x865.as_array().into_iter().flatten().enumerate() {
                    let at873 = &At::Index(at866, i);
                    check_node_toolkit_mount(x872, at873)?;
                }
            }
            "export_path" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(chars_below(x865, 2), at866, "shorter than 2 characters")?;
                refuse(
                    chars_above(x865, 4096),
                    at866,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x865.is_array()), at866, "not array")?;
                refuse(items_above(x865, 16), at866, "more than 16 items")?;
                for (i, x874) in x865.as_array().into_iter().flatten().enumerate() {
                    let at875 = &At::Index(at866, i);
                    check_node_export(x874, at875)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x865, at866)?;
            }
            "replicated_at" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
            }
            "created_at" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
            }
            _ => {
                return at866.fail("unknown field");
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
    for (k876, x877) in v.as_object().into_iter().flatten() {
        let at878 = &At::Key(at, k876);
        match k876.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x877, at878)?;
            }
            "ended" => {
                refuse(!(x877.is_boolean()), at878, "not boolean")?;
            }
            _ => {
                return at878.fail("unknown field");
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
    for (k879, x880) in v.as_object().into_iter().flatten() {
        let at881 = &At::Key(at, k879);
        match k879.as_str() {
            "restart_application" => {
                refuse(!(x880.is_boolean()), at881, "not boolean")?;
            }
            "env" => {
                refuse(!(x880.is_object()), at881, "not object")?;
                refuse(fields_above(x880, 128), at881, "more than 128 fields")?;
                for (k882, x883) in x880.as_object().into_iter().flatten() {
                    let at884 = &At::Key(at881, k882);
                    refuse(!(x883.is_string()), at884, "not string")?;
                    refuse(
                        chars_above(x883, 32768),
                        at884,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x880)), at881, "not integer")?;
                refuse(below(x880, 1), at881, "below 1")?;
            }
            "request_id" => {
                refuse(!(x880.is_string()), at881, "not string")?;
                refuse(!fits(&RE_4, x880), at881, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x880, at881)?;
            }
            "operation_id" => {
                check_operation_id(x880, at881)?;
            }
            "tenant_id" => {
                check_tenant_id(x880, at881)?;
            }
            "key" => {
                check_warm_key(x880, at881)?;
            }
            "resources" => {
                check_resource_request(x880, at881)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x880, at881)?;
            }
            "network" => {
                check_node_network_input(x880, at881)?;
            }
            "labels" => {
                refuse(!(x880.is_object()), at881, "not object")?;
                for (k885, x886) in x880.as_object().into_iter().flatten() {
                    let at887 = &At::Key(at881, k885);
                    refuse(!(x886.is_string()), at887, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x880, at881)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x880, at881)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x880, at881)?;
            }
            "mounts" => {
                refuse(!(x880.is_array()), at881, "not array")?;
                refuse(items_above(x880, 16), at881, "more than 16 items")?;
                for (i, x888) in x880.as_array().into_iter().flatten().enumerate() {
                    let at889 = &At::Index(at881, i);
                    check_node_mount_declaration(x888, at889)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x880, at881)?;
            }
            "toolkit_mounts" => {
                refuse(!(x880.is_array()), at881, "not array")?;
                refuse(items_above(x880, 8), at881, "more than 8 items")?;
                for (i, x890) in x880.as_array().into_iter().flatten().enumerate() {
                    let at891 = &At::Index(at881, i);
                    check_node_toolkit_mount(x890, at891)?;
                }
            }
            "export_path" => {
                refuse(!(x880.is_string()), at881, "not string")?;
                refuse(chars_below(x880, 2), at881, "shorter than 2 characters")?;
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

fn check_node_take_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k892, x893) in v.as_object().into_iter().flatten() {
        let at894 = &At::Key(at, k892);
        match k892.as_str() {
            "outcome" => {
                check_node_take_outcome(x893, at894)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x893, at894).is_ok())
                    + usize::from(x893.is_null());
                refuse(
                    matched != 1,
                    at894,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stock" => {
                check_node_take_lost_stock(x893, at894)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x893, at894).is_ok())
                    + usize::from(x893.is_null());
                refuse(
                    matched != 1,
                    at894,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at894.fail("unknown field");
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
    for (k895, x896) in v.as_object().into_iter().flatten() {
        let at897 = &At::Key(at, k895);
        match k895.as_str() {
            "mutation" => {
                check_node_mutation_request(x896, at897)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x896, at897)?;
            }
            "workload" => {
                check_node_workload(x896, at897)?;
            }
            "resources" => {
                check_resource_request(x896, at897)?;
            }
            "artifact_id" => {
                check_artifact_id(x896, at897)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x896, at897).is_ok())
                    + usize::from(x896.is_null());
                refuse(
                    matched != 1,
                    at897,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x896, at897)?;
            }
            "hydrate" => {
                refuse(!(x896.is_boolean()), at897, "not boolean")?;
            }
            _ => {
                return at897.fail("unknown field");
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
    for (k898, x899) in v.as_object().into_iter().flatten() {
        let at900 = &At::Key(at, k898);
        match k898.as_str() {
            "mutation" => {
                check_node_mutation_request(x899, at900)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x899, at900)?;
            }
            "object_compression" => {
                check_object_compression(x899, at900)?;
            }
            "origin" => {
                refuse(!(x899.is_string()), at900, "not string")?;
                refuse(chars_below(x899, 1), at900, "shorter than 1 characters")?;
                refuse(chars_above(x899, 128), at900, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x899, at900)?;
            }
            "startup" => {
                check_node_publish_startup(x899, at900)?;
            }
            "drop_page_cache" => {
                refuse(!(x899.is_boolean()), at900, "not boolean")?;
            }
            _ => {
                return at900.fail("unknown field");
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
    for (k901, x902) in v.as_object().into_iter().flatten() {
        let at903 = &At::Key(at, k901);
        match k901.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x902, at903)?;
            }
            "manifest" => {
                refuse(!(x902.is_object()), at903, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x902.is_array()), at903, "not array")?;
                refuse(items_above(x902, 5), at903, "more than 5 items")?;
                for (i, x904) in x902.as_array().into_iter().flatten().enumerate() {
                    let at905 = &At::Index(at903, i);
                    refuse(!(x904.is_object()), at905, "not object")?;
                }
            }
            "images" => {
                refuse(!(x902.is_array()), at903, "not array")?;
                refuse(items_below(x902, 1), at903, "fewer than 1 items")?;
                refuse(items_above(x902, 6), at903, "more than 6 items")?;
                for (i, x906) in x902.as_array().into_iter().flatten().enumerate() {
                    let at907 = &At::Index(at903, i);
                    check_published_image(x906, at907)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x902.is_string()), at903, "not string")?;
                refuse(
                    !fits(&RE_3, x902),
                    at903,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x902.is_array()), at903, "not array")?;
                refuse(items_above(x902, 4096), at903, "more than 4096 items")?;
                for (i, x908) in x902.as_array().into_iter().flatten().enumerate() {
                    let at909 = &At::Index(at903, i);
                    check_object_copy_ref(x908, at909)?;
                }
            }
            "durable_location" => {
                refuse(!(x902.is_string()), at903, "not string")?;
                refuse(chars_below(x902, 1), at903, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x902)), at903, "not integer")?;
                refuse(below(x902, 0), at903, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x902, at903)?;
            }
            _ => {
                return at903.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k910, x911) in v.as_object().into_iter().flatten() {
        let at912 = &At::Key(at, k910);
        match k910.as_str() {
            "operation_id" => {
                check_operation_id(x911, at912)?;
            }
            "state" => {
                check_node_toolkit_build_state(x911, at912)?;
            }
            "digest" => {
                check_node_image_digest(x911, at912)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x911)), at912, "not integer")?;
                refuse(below(x911, 1), at912, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x911, at912)?;
            }
            "origin" => {
                refuse(!(x911.is_string()), at912, "not string")?;
                refuse(chars_below(x911, 1), at912, "shorter than 1 characters")?;
                refuse(chars_above(x911, 256), at912, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x911.is_string()), at912, "not string")?;
                refuse(
                    chars_above(x911, 4096),
                    at912,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at912.fail("unknown field");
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
    for (k913, x914) in v.as_object().into_iter().flatten() {
        let at915 = &At::Key(at, k913);
        match k913.as_str() {
            "operation_id" => {
                check_operation_id(x914, at915)?;
            }
            "toolkit" => {
                check_artifact_id(x914, at915)?;
            }
            "tenant_id" => {
                check_tenant_id(x914, at915)?;
            }
            "source" => {
                check_node_toolkit_source(x914, at915)?;
            }
            "format" => {
                check_node_toolkit_format(x914, at915)?;
            }
            "extract" => {
                refuse(!(x914.is_boolean()), at915, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x914, at915)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x914)), at915, "not integer")?;
                refuse(below(x914, 4096), at915, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x914)), at915, "not integer")?;
                refuse(below(x914, 0), at915, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x914.is_array()), at915, "not array")?;
                refuse(items_above(x914, 256), at915, "more than 256 items")?;
                for (i, x916) in x914.as_array().into_iter().flatten().enumerate() {
                    let at917 = &At::Index(at915, i);
                    refuse(!(x916.is_string()), at917, "not string")?;
                    refuse(chars_below(x916, 1), at917, "shorter than 1 characters")?;
                    refuse(chars_above(x916, 253), at917, "longer than 253 characters")?;
                }
            }
            _ => {
                return at915.fail("unknown field");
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
    for (k918, x919) in v.as_object().into_iter().flatten() {
        let at920 = &At::Key(at, k918);
        match k918.as_str() {
            "toolkit" => {
                check_artifact_id(x919, at920)?;
            }
            "digest" => {
                check_node_image_digest(x919, at920)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x919)), at920, "not integer")?;
                refuse(below(x919, 1), at920, "below 1")?;
            }
            "path" => {
                refuse(!(x919.is_string()), at920, "not string")?;
                refuse(chars_below(x919, 2), at920, "shorter than 2 characters")?;
                refuse(
                    chars_above(x919, 4096),
                    at920,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x919, at920)?;
            }
            "index" => {
                refuse(!(is_integer(x919)), at920, "not integer")?;
                refuse(below(x919, 0), at920, "below 0")?;
                refuse(above(x919, 23), at920, "above 23")?;
            }
            "copy" => {
                refuse(!(x919.is_string()), at920, "not string")?;
                refuse(!fits(&RE_4, x919), at920, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at920.fail("unknown field");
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
    for (k921, x922) in v.as_object().into_iter().flatten() {
        let at923 = &At::Key(at, k921);
        match k921.as_str() {
            "uid" => {
                refuse(!(is_integer(x922)), at923, "not integer")?;
                refuse(below(x922, 0), at923, "below 0")?;
                refuse(above(x922, 4294967294), at923, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x922)), at923, "not integer")?;
                refuse(below(x922, 0), at923, "below 0")?;
                refuse(above(x922, 4294967294), at923, "above 4294967294")?;
            }
            _ => {
                return at923.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k924, x925) in v.as_object().into_iter().flatten() {
        let at926 = &At::Key(at, k924);
        match k924.as_str() {
            "url" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(chars_below(x925, 8), at926, "shorter than 8 characters")?;
                refuse(
                    chars_above(x925, 4096),
                    at926,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(chars_below(x925, 8), at926, "shorter than 8 characters")?;
                refuse(
                    chars_above(x925, 1024),
                    at926,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(chars_below(x925, 1), at926, "shorter than 1 characters")?;
                refuse(chars_above(x925, 64), at926, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(chars_below(x925, 1), at926, "shorter than 1 characters")?;
                refuse(chars_above(x925, 256), at926, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(chars_below(x925, 1), at926, "shorter than 1 characters")?;
                refuse(
                    chars_above(x925, 1024),
                    at926,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(chars_below(x925, 1), at926, "shorter than 1 characters")?;
                refuse(
                    chars_above(x925, 4096),
                    at926,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at926.fail("unknown field");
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
    for (k927, x928) in v.as_object().into_iter().flatten() {
        let at929 = &At::Key(at, k927);
        match k927.as_str() {
            "mutation" => {
                check_node_mutation_request(x928, at929)?;
            }
            "expected_instance" => {
                check_node_instance_key(x928, at929)?;
            }
            "run" => {
                check_node_run_fence(x928, at929)?;
            }
            "update" => {
                check_update_environment_request(x928, at929)?;
            }
            _ => {
                return at929.fail("unknown field");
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
    for (k930, x931) in v.as_object().into_iter().flatten() {
        let at932 = &At::Key(at, k930);
        match k930.as_str() {
            "mutation" => {
                check_node_mutation_request(x931, at932)?;
            }
            "expected_instance" => {
                check_node_instance_key(x931, at932)?;
            }
            "run" => {
                check_node_run_fence(x931, at932)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x931)), at932, "not integer")?;
                refuse(below(x931, 1), at932, "below 1")?;
            }
            "network" => {
                check_node_network_input(x931, at932)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x931)), at932, "not integer")?;
                refuse(below(x931, 1), at932, "below 1")?;
                refuse(above(x931, 30000), at932, "above 30000")?;
            }
            _ => {
                return at932.fail("unknown field");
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
    for (k933, x934) in v.as_object().into_iter().flatten() {
        let at935 = &At::Key(at, k933);
        match k933.as_str() {
            "tenant_id" => {
                check_tenant_id(x934, at935)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x934, at935)?;
            }
            _ => {
                return at935.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k936, x937) in v.as_object().into_iter().flatten() {
        let at938 = &At::Key(at, k936);
        match k936.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x937, at938)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x937, at938).is_ok())
                    + usize::from(x937.is_null());
                refuse(
                    matched != 1,
                    at938,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at938.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k939, x940) in v.as_object().into_iter().flatten() {
        let at941 = &At::Key(at, k939);
        match k939.as_str() {
            "tenant_id" => {
                check_tenant_id(x940, at941)?;
            }
            "key" => {
                check_warm_key(x940, at941)?;
            }
            _ => {
                return at941.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k942, x943) in v.as_object().into_iter().flatten() {
        let at944 = &At::Key(at, k942);
        match k942.as_str() {
            "sandboxes" => {
                refuse(!(x943.is_array()), at944, "not array")?;
                refuse(items_above(x943, 1024), at944, "more than 1024 items")?;
                for (i, x945) in x943.as_array().into_iter().flatten().enumerate() {
                    let at946 = &At::Index(at944, i);
                    check_node_warm_listed(x945, at946)?;
                }
            }
            "truncated" => {
                refuse(!(x943.is_boolean()), at944, "not boolean")?;
            }
            _ => {
                return at944.fail("unknown field");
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
    for (k947, x948) in v.as_object().into_iter().flatten() {
        let at949 = &At::Key(at, k947);
        match k947.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x948, at949)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x948)), at949, "not integer")?;
                refuse(below(x948, 0), at949, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x948.is_boolean()), at949, "not boolean")?;
            }
            _ => {
                return at949.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k950, x951) in v.as_object().into_iter().flatten() {
        let at952 = &At::Key(at, k950);
        match k950.as_str() {
            "key" => {
                check_warm_key(x951, at952)?;
            }
            "frozen" => {
                refuse(!(x951.is_boolean()), at952, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x951.is_boolean()), at952, "not boolean")?;
            }
            _ => {
                return at952.fail("unknown field");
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
    for (k953, x954) in v.as_object().into_iter().flatten() {
        let at955 = &At::Key(at, k953);
        match k953.as_str() {
            "epoch" => {
                check_feed_epoch(x954, at955)?;
            }
            "reset" => {
                refuse(!(x954.is_boolean()), at955, "not boolean")?;
            }
            "more" => {
                refuse(!(x954.is_boolean()), at955, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x954)), at955, "not integer")?;
                refuse(below(x954, 0), at955, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x954)), at955, "not integer")?;
                refuse(below(x954, 0), at955, "below 0")?;
            }
            "events" => {
                refuse(!(x954.is_array()), at955, "not array")?;
                for (i, x956) in x954.as_array().into_iter().flatten().enumerate() {
                    let at957 = &At::Index(at955, i);
                    check_node_watch_event(x956, at957)?;
                }
            }
            _ => {
                return at955.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k958, x959) in v.as_object().into_iter().flatten() {
        let at960 = &At::Key(at, k958);
        match k958.as_str() {
            "revision" => {
                refuse(!(is_integer(x959)), at960, "not integer")?;
                refuse(below(x959, 1), at960, "below 1")?;
            }
            "node" => {
                check_node_record(x959, at960)?;
            }
            _ => {
                return at960.fail("unknown field");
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
    for (k961, x962) in v.as_object().into_iter().flatten() {
        let at963 = &At::Key(at, k961);
        match k961.as_str() {
            "restart_application" => {
                refuse(!(x962.is_boolean()), at963, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x962, at963)?;
            }
            "start" => {
                check_node_start(x962, at963)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x962)), at963, "not integer")?;
                refuse(below(x962, 1), at963, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x962, at963)?;
            }
            "network" => {
                check_node_network_input(x962, at963)?;
            }
            "labels" => {
                refuse(!(x962.is_object()), at963, "not object")?;
                for (k964, x965) in x962.as_object().into_iter().flatten() {
                    let at966 = &At::Key(at963, k964);
                    refuse(!(x965.is_string()), at966, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x962, at963)?;
            }
            "limits" => {
                check_sandbox_limits(x962, at963)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x962, at963)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x962, at963)?;
            }
            "remote_memory" => {
                refuse(!(x962.is_array()), at963, "not array")?;
                refuse(items_above(x962, 1), at963, "more than 1 items")?;
                refuse(!unique(x962), at963, "items repeat")?;
                for (i, x967) in x962.as_array().into_iter().flatten().enumerate() {
                    let at968 = &At::Index(at963, i);
                    check_remote_memory_backend(x967, at968)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x962, at963)?;
            }
            "archive_target" => {
                check_archive_target(x962, at963)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x962)), at963, "not integer")?;
                refuse(below(x962, 0), at963, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x962, at963)?;
            }
            "env" => {
                refuse(!(x962.is_object()), at963, "not object")?;
                refuse(fields_above(x962, 128), at963, "more than 128 fields")?;
                for (k969, x970) in x962.as_object().into_iter().flatten() {
                    let at971 = &At::Key(at963, k969);
                    refuse(!(x970.is_string()), at971, "not string")?;
                    refuse(
                        chars_above(x970, 32768),
                        at971,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at963.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k972, x973) in v.as_object().into_iter().flatten() {
        let at974 = &At::Key(at, k972);
        match k972.as_str() {
            "nodes" => {
                refuse(!(x973.is_array()), at974, "not array")?;
                for (i, x975) in x973.as_array().into_iter().flatten().enumerate() {
                    let at976 = &At::Index(at974, i);
                    check_node_heard(x975, at976)?;
                }
            }
            _ => {
                return at974.fail("unknown field");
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
    for (k977, x978) in v.as_object().into_iter().flatten() {
        let at979 = &At::Key(at, k977);
        match k977.as_str() {
            "name" => {
                check_origin_object_name(x978, at979)?;
            }
            "copy" => {
                check_copy_id(x978, at979)?;
            }
            "new" => {
                refuse(!(x978.is_boolean()), at979, "not boolean")?;
            }
            _ => {
                return at979.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k980, x981) in v.as_object().into_iter().flatten() {
        let at982 = &At::Key(at, k980);
        match k980.as_str() {
            "reached" => {
                refuse(!(x981.is_array()), at982, "not array")?;
                for (i, x983) in x981.as_array().into_iter().flatten().enumerate() {
                    let at984 = &At::Index(at982, i);
                    check_origin_object_key(x983, at984)?;
                }
            }
            _ => {
                return at982.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k985, x986) in v.as_object().into_iter().flatten() {
        let at987 = &At::Key(at, k985);
        match k985.as_str() {
            "keys" => {
                refuse(!(x986.is_array()), at987, "not array")?;
                refuse(items_above(x986, 1000), at987, "more than 1000 items")?;
                for (i, x988) in x986.as_array().into_iter().flatten().enumerate() {
                    let at989 = &At::Index(at987, i);
                    check_origin_object_key(x988, at989)?;
                }
            }
            _ => {
                return at987.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k990, x991) in v.as_object().into_iter().flatten() {
        let at992 = &At::Key(at, k990);
        match k990.as_str() {
            "operations" => {
                refuse(!(x991.is_array()), at992, "not array")?;
                for (i, x993) in x991.as_array().into_iter().flatten().enumerate() {
                    let at994 = &At::Index(at992, i);
                    check_internal_operation_view(x993, at994)?;
                }
            }
            _ => {
                return at992.fail("unknown field");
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
    for (k995, x996) in v.as_object().into_iter().flatten() {
        let at997 = &At::Key(at, k995);
        match k995.as_str() {
            "operation_id" => {
                check_operation_id(x996, at997)?;
            }
            "tenant_id" => {
                check_tenant_id(x996, at997)?;
            }
            "idempotency_key" => {
                refuse(!(x996.is_string()), at997, "not string")?;
                refuse(chars_below(x996, 1), at997, "shorter than 1 characters")?;
                refuse(chars_above(x996, 256), at997, "longer than 256 characters")?;
            }
            "request_digest" => {
                check_manifest_digest(x996, at997)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x996, at997).is_ok())
                    + usize::from(x996.is_null());
                refuse(
                    matched != 1,
                    at997,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x996, at997)?;
            }
            "requested_completion" => {
                check_requested_completion(x996, at997)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x996, at997).is_ok())
                    + usize::from(x996.is_null());
                refuse(
                    matched != 1,
                    at997,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x996, at997).is_ok())
                    + usize::from(x996.is_null());
                refuse(
                    matched != 1,
                    at997,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x996.is_array()), at997, "not array")?;
                for (i, x998) in x996.as_array().into_iter().flatten().enumerate() {
                    let at999 = &At::Index(at997, i);
                    check_internal_operation_child(x998, at999)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x996)), at997, "not integer")?;
            }
            _ => {
                return at997.fail("unknown field");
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
    for (k1000, x1001) in v.as_object().into_iter().flatten() {
        let at1002 = &At::Key(at, k1000);
        match k1000.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x1001)), at1002, "not integer")?;
                refuse(below(x1001, 1), at1002, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x1001, at1002)?;
            }
            _ => {
                return at1002.fail("unknown field");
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
    for (k1003, x1004) in v.as_object().into_iter().flatten() {
        let at1005 = &At::Key(at, k1003);
        match k1003.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x1004)), at1005, "not integer")?;
                refuse(below(x1004, 0), at1005, "below 0")?;
            }
            "events" => {
                refuse(!(x1004.is_array()), at1005, "not array")?;
                for (i, x1006) in x1004.as_array().into_iter().flatten().enumerate() {
                    let at1007 = &At::Index(at1005, i);
                    check_operation_event(x1006, at1007)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x1004) || x1004.is_null()),
                    at1005,
                    "not integer or null",
                )?;
            }
            _ => {
                return at1005.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1008, x1009) in v.as_object().into_iter().flatten() {
        let at1010 = &At::Key(at, k1008);
        match k1008.as_str() {
            "error" => {
                check_internal_error(x1009, at1010)?;
            }
            "caller" => {
                check_node_instance_key(x1009, at1010)?;
            }
            _ => {
                return at1010.fail("unknown field");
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
    for (k1011, x1012) in v.as_object().into_iter().flatten() {
        let at1013 = &At::Key(at, k1011);
        match k1011.as_str() {
            "operation_id" => {
                check_operation_id(x1012, at1013)?;
            }
            "revision" => {
                refuse(!(is_integer(x1012)), at1013, "not integer")?;
                refuse(below(x1012, 0), at1013, "below 0")?;
            }
            _ => {
                return at1013.fail("unknown field");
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
    for (k1014, x1015) in v.as_object().into_iter().flatten() {
        let at1016 = &At::Key(at, k1014);
        match k1014.as_str() {
            "operation_id" => {
                check_operation_id(x1015, at1016)?;
            }
            "granted" => {
                refuse(!(x1015.is_boolean()), at1016, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1015.is_string()), at1016, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1015)), at1016, "not integer")?;
                refuse(below(x1015, 1), at1016, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1015)), at1016, "not integer")?;
            }
            _ => {
                return at1016.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k1017, x1018) in v.as_object().into_iter().flatten() {
        let at1019 = &At::Key(at, k1017);
        match k1017.as_str() {
            "holder" => {
                refuse(!(x1018.is_string()), at1019, "not string")?;
                refuse(chars_below(x1018, 1), at1019, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1018, 256),
                    at1019,
                    "longer than 256 characters",
                )?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x1018)), at1019, "not integer")?;
                refuse(below(x1018, 1), at1019, "below 1")?;
                refuse(above(x1018, 3600), at1019, "above 3600")?;
            }
            _ => {
                return at1019.fail("unknown field");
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
    for (k1020, x1021) in v.as_object().into_iter().flatten() {
        let at1022 = &At::Key(at, k1020);
        match k1020.as_str() {
            "operations" => {
                refuse(!(x1021.is_array()), at1022, "not array")?;
                refuse(items_above(x1021, 512), at1022, "more than 512 items")?;
                for (i, x1023) in x1021.as_array().into_iter().flatten().enumerate() {
                    let at1024 = &At::Index(at1022, i);
                    check_operation_known(x1023, at1024)?;
                }
            }
            _ => {
                return at1022.fail("unknown field");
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
    for (k1025, x1026) in v.as_object().into_iter().flatten() {
        let at1027 = &At::Key(at, k1025);
        match k1025.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1026)), at1027, "not integer")?;
                refuse(below(x1026, 1), at1027, "below 1")?;
            }
            "holder" => {
                refuse(!(x1026.is_string()), at1027, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1026)), at1027, "not integer")?;
                refuse(below(x1026, 1), at1027, "below 1")?;
            }
            "status" => {
                check_operation_status(x1026, at1027)?;
            }
            "phase" => {
                check_operation_phase(x1026, at1027)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1026, at1027).is_ok())
                    + usize::from(x1026.is_null());
                refuse(
                    matched != 1,
                    at1027,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1026, at1027).is_ok())
                    + usize::from(x1026.is_null());
                refuse(
                    matched != 1,
                    at1027,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1026.is_array()), at1027, "not array")?;
                for (i, x1028) in x1026.as_array().into_iter().flatten().enumerate() {
                    let at1029 = &At::Index(at1027, i);
                    check_internal_operation_child(x1028, at1029)?;
                }
            }
            "result" => {
                refuse(
                    !(x1026.is_object() || x1026.is_null()),
                    at1027,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1026, at1027).is_ok())
                    + usize::from(x1026.is_null());
                refuse(
                    matched != 1,
                    at1027,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1027.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1030, x1031) in v.as_object().into_iter().flatten() {
        let at1032 = &At::Key(at, k1030);
        match k1030.as_str() {
            "copies" => {
                refuse(!(x1031.is_array()), at1032, "not array")?;
                for (i, x1033) in x1031.as_array().into_iter().flatten().enumerate() {
                    let at1034 = &At::Index(at1032, i);
                    check_origin_copies_answer_copies_item(x1033, at1034)?;
                }
            }
            _ => {
                return at1032.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1035, x1036) in v.as_object().into_iter().flatten() {
        let at1037 = &At::Key(at, k1035);
        match k1035.as_str() {
            "name" => {
                refuse(!(x1036.is_string()), at1037, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1036.is_string() || x1036.is_null()),
                    at1037,
                    "not string or null",
                )?;
            }
            _ => {
                return at1037.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1038, x1039) in v.as_object().into_iter().flatten() {
        let at1040 = &At::Key(at, k1038);
        match k1038.as_str() {
            "names" => {
                refuse(!(x1039.is_array()), at1040, "not array")?;
                refuse(items_below(x1039, 1), at1040, "fewer than 1 items")?;
                refuse(items_above(x1039, 4096), at1040, "more than 4096 items")?;
                refuse(!unique(x1039), at1040, "items repeat")?;
                for (i, x1041) in x1039.as_array().into_iter().flatten().enumerate() {
                    let at1042 = &At::Index(at1040, i);
                    refuse(!(x1041.is_string()), at1042, "not string")?;
                    refuse(chars_below(x1041, 1), at1042, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1040.fail("unknown field");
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
    for (k1043, x1044) in v.as_object().into_iter().flatten() {
        let at1045 = &At::Key(at, k1043);
        match k1043.as_str() {
            "keys" => {
                refuse(!(x1044.is_array()), at1045, "not array")?;
                for (i, x1046) in x1044.as_array().into_iter().flatten().enumerate() {
                    let at1047 = &At::Index(at1045, i);
                    check_origin_copy_key(x1046, at1047)?;
                }
            }
            "next" => {
                let matched = usize::from(check_origin_copy_key(x1044, at1045).is_ok())
                    + usize::from(x1044.is_null());
                refuse(
                    matched != 1,
                    at1045,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1045.fail("unknown field");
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
    for (k1048, x1049) in v.as_object().into_iter().flatten() {
        let at1050 = &At::Key(at, k1048);
        match k1048.as_str() {
            "lost" => {
                refuse(!(is_integer(x1049)), at1050, "not integer")?;
                refuse(below(x1049, 0), at1050, "below 0")?;
            }
            _ => {
                return at1050.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_missing_copies(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1051, x1052) in v.as_object().into_iter().flatten() {
        let at1053 = &At::Key(at, k1051);
        match k1051.as_str() {
            "keys" => {
                refuse(!(x1052.is_array()), at1053, "not array")?;
                refuse(items_below(x1052, 1), at1053, "fewer than 1 items")?;
                refuse(items_above(x1052, 256), at1053, "more than 256 items")?;
                refuse(!unique(x1052), at1053, "items repeat")?;
                for (i, x1054) in x1052.as_array().into_iter().flatten().enumerate() {
                    let at1055 = &At::Index(at1053, i);
                    check_origin_copy_key(x1054, at1055)?;
                }
            }
            _ => {
                return at1053.fail("unknown field");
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
    for (k1056, x1057) in v.as_object().into_iter().flatten() {
        let at1058 = &At::Key(at, k1056);
        match k1056.as_str() {
            "root" => {
                check_blob_digest(x1057, at1058)?;
            }
            "holders" => {
                refuse(!(x1057.is_array()), at1058, "not array")?;
                refuse(items_below(x1057, 1), at1058, "fewer than 1 items")?;
                refuse(items_above(x1057, 16), at1058, "more than 16 items")?;
                refuse(!unique(x1057), at1058, "items repeat")?;
                for (i, x1059) in x1057.as_array().into_iter().flatten().enumerate() {
                    let at1060 = &At::Index(at1058, i);
                    check_node_instance_key(x1059, at1060)?;
                }
            }
            _ => {
                return at1058.fail("unknown field");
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
    for (k1061, x1062) in v.as_object().into_iter().flatten() {
        let at1063 = &At::Key(at, k1061);
        match k1061.as_str() {
            "instance" => {
                check_node_instance_key(x1062, at1063)?;
            }
            "endpoint_id" => {
                refuse(!(x1062.is_string()), at1063, "not string")?;
                refuse(chars_below(x1062, 1), at1063, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1062, 256),
                    at1063,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1062.is_array()), at1063, "not array")?;
                refuse(items_above(x1062, 32), at1063, "more than 32 items")?;
                for (i, x1064) in x1062.as_array().into_iter().flatten().enumerate() {
                    let at1065 = &At::Index(at1063, i);
                    refuse(!(x1064.is_string()), at1065, "not string")?;
                }
            }
            _ => {
                return at1063.fail("unknown field");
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
    for (k1066, x1067) in v.as_object().into_iter().flatten() {
        let at1068 = &At::Key(at, k1066);
        match k1066.as_str() {
            "kind" => {
                refuse(!(x1067.is_string()), at1068, "not string")?;
                refuse(
                    !(matches!(x1067.as_str(), Some("pending"))),
                    at1068,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1067, at1068)?;
            }
            "tenancy" => {
                check_tenancy(x1067, at1068)?;
            }
            "operation_id" => {
                check_operation_id(x1067, at1068)?;
            }
            _ => {
                return at1068.fail("unknown field");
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
    for (k1069, x1070) in v.as_object().into_iter().flatten() {
        let at1071 = &At::Key(at, k1069);
        match k1069.as_str() {
            "artifact_id" => {
                check_artifact_id(x1070, at1071)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1070, at1071)?;
            }
            "source" => {
                check_node_instance_key(x1070, at1071)?;
            }
            "resume_mode" => {
                check_resume_mode(x1070, at1071)?;
            }
            "operation_id" => {
                check_operation_id(x1070, at1071)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1070)), at1071, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1070.is_boolean()), at1071, "not boolean")?;
            }
            _ => {
                return at1071.fail("unknown field");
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
    for (k1072, x1073) in v.as_object().into_iter().flatten() {
        let at1074 = &At::Key(at, k1072);
        match k1072.as_str() {
            "role" => {
                check_published_image_role(x1073, at1074)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1073, at1074)?;
            }
            "filesystem" => {
                check_template_filesystem(x1073, at1074)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1073, at1074).is_ok())
                    + usize::from(x1073.is_null());
                refuse(
                    matched != 1,
                    at1074,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1074.fail("unknown field");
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
    for (k1075, x1076) in v.as_object().into_iter().flatten() {
        let at1077 = &At::Key(at, k1075);
        match k1075.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1076, at1077)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1076, at1077)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 1), at1077, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 128), at1077, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1076, at1077)?;
            }
            _ => {
                return at1077.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1078, x1079) in v.as_object().into_iter().flatten() {
        let at1080 = &At::Key(at, k1078);
        match k1078.as_str() {
            "digest" => {
                check_node_image_digest(x1079, at1080)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 1), at1080, "below 1")?;
            }
            "copy" => {
                refuse(!(x1079.is_string()), at1080, "not string")?;
                refuse(!fits(&RE_4, x1079), at1080, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1080.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1081, x1082) in v.as_object().into_iter().flatten() {
        let at1083 = &At::Key(at, k1081);
        match k1081.as_str() {
            "toolkits" => {
                refuse(!(x1082.is_array()), at1083, "not array")?;
                for (i, x1084) in x1082.as_array().into_iter().flatten().enumerate() {
                    let at1085 = &At::Index(at1083, i);
                    check_pushed_toolkit(x1084, at1085)?;
                }
            }
            _ => {
                return at1083.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1086) in v.as_array().into_iter().flatten().enumerate() {
        let at1087 = &At::Index(at, i);
        check_remote_memory_backend(x1086, at1087)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1088) in v.as_array().into_iter().flatten().enumerate() {
        let at1089 = &At::Index(at, i);
        check_rootfs_realization(x1088, at1089)?;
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
    for (k1090, x1091) in v.as_object().into_iter().flatten() {
        let at1092 = &At::Key(at, k1090);
        match k1090.as_str() {
            "publication_root" => {
                refuse(!(x1091.is_boolean()), at1092, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1091.is_boolean()), at1092, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1091.is_string()), at1092, "not string")?;
                refuse(!fits(&RE_1, x1091), at1092, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1091.is_array()), at1092, "not array")?;
                refuse(items_above(x1091, 8), at1092, "more than 8 items")?;
                for (i, x1093) in x1091.as_array().into_iter().flatten().enumerate() {
                    let at1094 = &At::Index(at1092, i);
                    check_range_provider_hint(x1093, at1094)?;
                }
            }
            "partial" => {
                refuse(!(x1091.is_boolean()), at1092, "not boolean")?;
                refuse(!(x1091.as_bool() == Some(true)), at1092, "not true")?;
            }
            _ => {
                return at1092.fail("unknown field");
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
    for (k1095, x1096) in v.as_object().into_iter().flatten() {
        let at1097 = &At::Key(at, k1095);
        match k1095.as_str() {
            "publication_root" => {
                refuse(!(x1096.is_boolean()), at1097, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1096.is_boolean()), at1097, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1096, at1097).is_ok())
                    + usize::from(x1096.is_null());
                refuse(
                    matched != 1,
                    at1097,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1096.is_string()), at1097, "not string")?;
                refuse(!fits(&RE_1, x1096), at1097, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1096, at1097).is_ok())
                    + usize::from(x1096.is_null());
                refuse(
                    matched != 1,
                    at1097,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1096.is_string()), at1097, "not string")?;
                refuse(chars_below(x1096, 1), at1097, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1096, 240),
                    at1097,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1096, at1097).is_ok())
                    + usize::from(x1096.is_null());
                refuse(
                    matched != 1,
                    at1097,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1097.fail("unknown field");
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
    for (k1098, x1099) in v.as_object().into_iter().flatten() {
        let at1100 = &At::Key(at, k1098);
        match k1098.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1099.is_string()), at1100, "not string")?;
                refuse(chars_below(x1099, 1), at1100, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1099, 256),
                    at1100,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1099.is_string() || x1099.is_null()),
                    at1100,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1099, 256),
                    at1100,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1099.is_string() || x1099.is_null()),
                    at1100,
                    "not string or null",
                )?;
                refuse(chars_above(x1099, 64), at1100, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1099.is_array()), at1100, "not array")?;
                refuse(items_above(x1099, 64), at1100, "more than 64 items")?;
                for (i, x1101) in x1099.as_array().into_iter().flatten().enumerate() {
                    let at1102 = &At::Index(at1100, i);
                    check_range_discovery_interest(x1101, at1102)?;
                }
            }
            _ => {
                return at1100.fail("unknown field");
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
    for (k1103, x1104) in v.as_object().into_iter().flatten() {
        let at1105 = &At::Key(at, k1103);
        match k1103.as_str() {
            "members_generation" => {
                refuse(!(x1104.is_string()), at1105, "not string")?;
                refuse(chars_below(x1104, 1), at1105, "shorter than 1 characters")?;
                refuse(chars_above(x1104, 64), at1105, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1104)), at1105, "not integer")?;
                refuse(below(x1104, 0), at1105, "below 0")?;
            }
            "members" => {
                refuse(!(x1104.is_array()), at1105, "not array")?;
                refuse(items_above(x1104, 256), at1105, "more than 256 items")?;
                for (i, x1106) in x1104.as_array().into_iter().flatten().enumerate() {
                    let at1107 = &At::Index(at1105, i);
                    check_range_peer_member(x1106, at1107)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1104.is_string() || x1104.is_null()),
                    at1105,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1104, 256),
                    at1105,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1104.is_array()), at1105, "not array")?;
                refuse(items_above(x1104, 64), at1105, "more than 64 items")?;
                for (i, x1108) in x1104.as_array().into_iter().flatten().enumerate() {
                    let at1109 = &At::Index(at1105, i);
                    check_range_discovery_coverage(x1108, at1109)?;
                }
            }
            _ => {
                return at1105.fail("unknown field");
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
    for (k1110, x1111) in v.as_object().into_iter().flatten() {
        let at1112 = &At::Key(at, k1110);
        match k1110.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1111, at1112)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1111)), at1112, "not integer")?;
                refuse(below(x1111, 0), at1112, "below 0")?;
            }
            _ => {
                return at1112.fail("unknown field");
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
    for (k1113, x1114) in v.as_object().into_iter().flatten() {
        let at1115 = &At::Key(at, k1113);
        match k1113.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1114, at1115)?;
            }
            "direct_addresses" => {
                refuse(!(x1114.is_array()), at1115, "not array")?;
                refuse(items_above(x1114, 32), at1115, "more than 32 items")?;
                for (i, x1116) in x1114.as_array().into_iter().flatten().enumerate() {
                    let at1117 = &At::Index(at1115, i);
                    refuse(!(x1116.is_string()), at1117, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1114.is_string()), at1115, "not string")?;
                refuse(
                    !fits(&RE_20, x1114),
                    at1115,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1114.is_string()), at1115, "not string")?;
                refuse(
                    !fits(&RE_20, x1114),
                    at1115,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1114)), at1115, "not integer")?;
                refuse(below(x1114, 0), at1115, "below 0")?;
            }
            _ => {
                return at1115.fail("unknown field");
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
    for (k1118, x1119) in v.as_object().into_iter().flatten() {
        let at1120 = &At::Key(at, k1118);
        match k1118.as_str() {
            "artifact_id" => {
                check_artifact_id(x1119, at1120)?;
            }
            "kind" => {
                check_artifact_kind(x1119, at1120)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1119, at1120)?;
            }
            "tenant_id" => {
                check_tenant_id(x1119, at1120)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1119.is_string()), at1120, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1119.is_string()), at1120, "not string")?;
                refuse(chars_below(x1119, 1), at1120, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1119, at1120)?;
            }
            "agent_wire" => {
                check_agent_wire(x1119, at1120)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1119, at1120).is_ok())
                    + usize::from(x1119.is_null());
                refuse(
                    matched != 1,
                    at1120,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1119, at1120)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1119) || x1119.is_null()),
                    at1120,
                    "not integer or null",
                )?;
                refuse(below(x1119, 1), at1120, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1119) || x1119.is_null()),
                    at1120,
                    "not integer or null",
                )?;
                refuse(below(x1119, 1), at1120, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1119) || x1119.is_null()),
                    at1120,
                    "not integer or null",
                )?;
                refuse(below(x1119, 1), at1120, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1119)), at1120, "not integer")?;
                refuse(below(x1119, 1), at1120, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1119.is_string()), at1120, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1119)), at1120, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1119, at1120).is_ok())
                    + usize::from(x1119.is_null());
                refuse(
                    matched != 1,
                    at1120,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1119, at1120).is_ok())
                    + usize::from(x1119.is_null());
                refuse(
                    matched != 1,
                    at1120,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1119.is_array()), at1120, "not array")?;
                refuse(items_above(x1119, 8), at1120, "more than 8 items")?;
                for (i, x1121) in x1119.as_array().into_iter().flatten().enumerate() {
                    let at1122 = &At::Index(at1120, i);
                    check_peer_holder(x1121, at1122)?;
                }
            }
            _ => {
                return at1120.fail("unknown field");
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
    for (k1123, x1124) in v.as_object().into_iter().flatten() {
        let at1125 = &At::Key(at, k1123);
        match k1123.as_str() {
            "cell_id" => {
                refuse(!(x1124.is_string()), at1125, "not string")?;
            }
            "granted" => {
                refuse(!(x1124.is_boolean()), at1125, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1124.is_string()), at1125, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
                refuse(below(x1124, 1), at1125, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
            }
            _ => {
                return at1125.fail("unknown field");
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
    for (k1126, x1127) in v.as_object().into_iter().flatten() {
        let at1128 = &At::Key(at, k1126);
        match k1126.as_str() {
            "holder" => {
                refuse(!(x1127.is_string()), at1128, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1127)), at1128, "not integer")?;
                refuse(below(x1127, 1), at1128, "below 1")?;
                refuse(above(x1127, 300), at1128, "above 300")?;
            }
            "release" => {
                refuse(!(x1127.is_boolean()), at1128, "not boolean")?;
            }
            _ => {
                return at1128.fail("unknown field");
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
    for (k1129, x1130) in v.as_object().into_iter().flatten() {
        let at1131 = &At::Key(at, k1129);
        match k1129.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1130, at1131)?;
            }
            "tenancy" => {
                check_tenancy(x1130, at1131)?;
            }
            "operation_id" => {
                check_operation_id(x1130, at1131)?;
            }
            _ => {
                return at1131.fail("unknown field");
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
    for (k1132, x1133) in v.as_object().into_iter().flatten() {
        let at1134 = &At::Key(at, k1132);
        match k1132.as_str() {
            "artifact_id" => {
                check_artifact_id(x1133, at1134)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1133, at1134)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
                refuse(chars_below(x1133, 1), at1134, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1133, at1134)?;
            }
            "agent_wire" => {
                check_agent_wire(x1133, at1134)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1133, at1134)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 1), at1134, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 1), at1134, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 1), at1134, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1133)), at1134, "not integer")?;
                refuse(below(x1133, 1), at1134, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1133.is_string()), at1134, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1133, at1134).is_ok())
                    + usize::from(x1133.is_null());
                refuse(
                    matched != 1,
                    at1134,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1133, at1134).is_ok())
                    + usize::from(x1133.is_null());
                refuse(
                    matched != 1,
                    at1134,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1134.fail("unknown field");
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
    for (k1135, x1136) in v.as_object().into_iter().flatten() {
        let at1137 = &At::Key(at, k1135);
        match k1135.as_str() {
            "runtime" => {
                check_template_runtime(x1136, at1137)?;
            }
            "artifact_id" => {
                check_artifact_id(x1136, at1137)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1136, at1137)?;
            }
            "origin" => {
                refuse(!(x1136.is_string()), at1137, "not string")?;
                refuse(chars_below(x1136, 1), at1137, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1136, 128),
                    at1137,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1136.is_string()), at1137, "not string")?;
                refuse(chars_below(x1136, 1), at1137, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1136.is_array()), at1137, "not array")?;
                refuse(items_above(x1136, 4096), at1137, "more than 4096 items")?;
                for (i, x1138) in x1136.as_array().into_iter().flatten().enumerate() {
                    let at1139 = &At::Index(at1137, i);
                    check_object_copy_ref(x1138, at1139)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1136.is_array()), at1137, "not array")?;
                refuse(items_above(x1136, 5), at1137, "more than 5 items")?;
                for (i, x1140) in x1136.as_array().into_iter().flatten().enumerate() {
                    let at1141 = &At::Index(at1137, i);
                    refuse(!(x1140.is_object()), at1141, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1136, at1137)?;
            }
            "startups" => {
                refuse(!(x1136.is_array()), at1137, "not array")?;
                refuse(items_above(x1136, 8), at1137, "more than 8 items")?;
                for (i, x1142) in x1136.as_array().into_iter().flatten().enumerate() {
                    let at1143 = &At::Index(at1137, i);
                    check_registered_startup_ref(x1142, at1143)?;
                }
            }
            "level" => {
                check_distribution_level(x1136, at1137)?;
            }
            "flat_disk" => {
                refuse(!(x1136.is_boolean()), at1137, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1136.is_boolean()), at1137, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1136, at1137)?;
            }
            "kernel" => {
                check_tools_kernel(x1136, at1137)?;
            }
            "mount_slots" => {
                refuse(!(x1136.is_array()), at1137, "not array")?;
                refuse(items_above(x1136, 16), at1137, "more than 16 items")?;
                for (i, x1144) in x1136.as_array().into_iter().flatten().enumerate() {
                    let at1145 = &At::Index(at1137, i);
                    check_template_mount_slot(x1144, at1145)?;
                }
            }
            "start_vm" => {
                check_template_start_vm(x1136, at1137)?;
            }
            _ => {
                return at1137.fail("unknown field");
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
    for (i, x1146) in v.as_array().into_iter().flatten().enumerate() {
        let at1147 = &At::Index(at, i);
        check_remote_memory_backend(x1146, at1147)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1148, x1149) in v.as_object().into_iter().flatten() {
        let at1150 = &At::Key(at, k1148);
        match k1148.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1149, at1150)?;
            }
            "stale" => {
                refuse(!(x1149.is_array()), at1150, "not array")?;
                refuse(items_above(x1149, 4096), at1150, "more than 4096 items")?;
                for (i, x1151) in x1149.as_array().into_iter().flatten().enumerate() {
                    let at1152 = &At::Index(at1150, i);
                    check_origin_object_name(x1151, at1152)?;
                }
            }
            _ => {
                return at1150.fail("unknown field");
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
    for (k1153, x1154) in v.as_object().into_iter().flatten() {
        let at1155 = &At::Key(at, k1153);
        match k1153.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1154, at1155)?;
            }
            "tenancy" => {
                check_tenancy(x1154, at1155)?;
            }
            "round" => {
                refuse(!(is_integer(x1154)), at1155, "not integer")?;
                refuse(below(x1154, 1), at1155, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1154, at1155)?;
            }
            "artifact" => {
                check_archive_artifact(x1154, at1155)?;
            }
            "resume_mode" => {
                check_resume_mode(x1154, at1155)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1154, at1155)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1154)), at1155, "not integer")?;
            }
            _ => {
                return at1155.fail("unknown field");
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
    for (k1156, x1157) in v.as_object().into_iter().flatten() {
        let at1158 = &At::Key(at, k1156);
        match k1156.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1157, at1158)?;
            }
            _ => {
                return at1158.fail("unknown field");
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
    for (k1159, x1160) in v.as_object().into_iter().flatten() {
        let at1161 = &At::Key(at, k1159);
        match k1159.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1160, at1161)?;
            }
            "tenancy" => {
                check_tenancy(x1160, at1161)?;
            }
            _ => {
                return at1161.fail("unknown field");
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
            _ => {
                return at1164.fail("unknown field");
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
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "operation_id" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(!fits(&RE_4, x1166), at1167, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(!fits(&RE_4, x1166), at1167, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 0), at1167, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1166)), at1167, "not integer")?;
                refuse(below(x1166, 100), at1167, "below 100")?;
                refuse(above(x1166, 1860000), at1167, "above 1860000")?;
            }
            _ => {
                return at1167.fail("unknown field");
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
    for (k1168, x1169) in v.as_object().into_iter().flatten() {
        let at1170 = &At::Key(at, k1168);
        match k1168.as_str() {
            "family" => {
                refuse(!(x1169.is_string()), at1170, "not string")?;
                refuse(chars_below(x1169, 1), at1170, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1169, 512),
                    at1170,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1169)), at1170, "not integer")?;
                refuse(below(x1169, 0), at1170, "below 0")?;
            }
            "virt" => {
                check_virt(x1169, at1170)?;
            }
            _ => {
                return at1170.fail("unknown field");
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
    for (k1171, x1172) in v.as_object().into_iter().flatten() {
        let at1173 = &At::Key(at, k1171);
        match k1171.as_str() {
            "command" => {
                refuse(!(x1172.is_string()), at1173, "not string")?;
                refuse(
                    !(matches!(x1172.as_str(), Some("resume"))),
                    at1173,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1172, at1173)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1172, at1173)?;
            }
            "target" => {
                check_node_instance_key(x1172, at1173)?;
            }
            "operation_id" => {
                check_operation_id(x1172, at1173)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1172)), at1173, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1172, at1173)?;
            }
            _ => {
                return at1173.fail("unknown field");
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
    for (k1174, x1175) in v.as_object().into_iter().flatten() {
        let at1176 = &At::Key(at, k1174);
        match k1174.as_str() {
            "incarnations" => {
                refuse(!(x1175.is_array()), at1176, "not array")?;
                refuse(items_above(x1175, 256), at1176, "more than 256 items")?;
                for (i, x1177) in x1175.as_array().into_iter().flatten().enumerate() {
                    let at1178 = &At::Index(at1176, i);
                    check_node_instance_key(x1177, at1178)?;
                }
            }
            _ => {
                return at1176.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k1179, x1180) in v.as_object().into_iter().flatten() {
        let at1181 = &At::Key(at, k1179);
        match k1179.as_str() {
            "cell_id" => {
                refuse(!(x1180.is_string()), at1181, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1180)), at1181, "not integer")?;
                refuse(below(x1180, 1), at1181, "below 1")?;
            }
            "after" => {
                check_sandbox_id(x1180, at1181)?;
            }
            _ => {
                return at1181.fail("unknown field");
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
    for (k1182, x1183) in v.as_object().into_iter().flatten() {
        let at1184 = &At::Key(at, k1182);
        match k1182.as_str() {
            "ended" => {
                refuse(!(is_integer(x1183)), at1184, "not integer")?;
                refuse(below(x1183, 0), at1184, "below 0")?;
            }
            "waiting" => {
                refuse(!(is_integer(x1183)), at1184, "not integer")?;
                refuse(below(x1183, 0), at1184, "below 0")?;
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1183, at1184).is_ok())
                    + usize::from(x1183.is_null());
                refuse(
                    matched != 1,
                    at1184,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "settled" => {
                refuse(!(x1183.is_boolean()), at1184, "not boolean")?;
            }
            _ => {
                return at1184.fail("unknown field");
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
    for (k1185, x1186) in v.as_object().into_iter().flatten() {
        let at1187 = &At::Key(at, k1185);
        match k1185.as_str() {
            "command" => {
                refuse(!(x1186.is_string()), at1187, "not string")?;
                refuse(
                    !(matches!(x1186.as_str(), Some("revert"))),
                    at1187,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1186, at1187)?;
            }
            "tenancy" => {
                check_tenancy(x1186, at1187)?;
            }
            "operation_id" => {
                check_operation_id(x1186, at1187)?;
            }
            _ => {
                return at1187.fail("unknown field");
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
    for (k1188, x1189) in v.as_object().into_iter().flatten() {
        let at1190 = &At::Key(at, k1188);
        match k1188.as_str() {
            "layers" => {
                refuse(!(is_integer(x1189)), at1190, "not integer")?;
                refuse(below(x1189, 0), at1190, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1189, at1190)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1189)), at1190, "not integer")?;
                refuse(below(x1189, 1), at1190, "below 1")?;
            }
            _ => {
                return at1190.fail("unknown field");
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
    for (k1191, x1192) in v.as_object().into_iter().flatten() {
        let at1193 = &At::Key(at, k1191);
        match k1191.as_str() {
            "document_digest" => {
                check_manifest_digest(x1192, at1193)?;
            }
            _ => {
                return at1193.fail("unknown field");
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
    for (i, x1194) in v.as_array().into_iter().flatten().enumerate() {
        let at1195 = &At::Index(at, i);
        check_rootfs_realization(x1194, at1195)?;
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
    for (k1196, x1197) in v.as_object().into_iter().flatten() {
        let at1198 = &At::Key(at, k1196);
        match k1196.as_str() {
            "anchors" => {
                refuse(!(x1197.is_array()), at1198, "not array")?;
                for (i, x1199) in x1197.as_array().into_iter().flatten().enumerate() {
                    let at1200 = &At::Index(at1198, i);
                    check_sandbox_anchor(x1199, at1200)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1197, at1198).is_ok())
                    + usize::from(x1197.is_null());
                refuse(
                    matched != 1,
                    at1198,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1198.fail("unknown field");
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
    for (k1201, x1202) in v.as_object().into_iter().flatten() {
        let at1203 = &At::Key(at, k1201);
        match k1201.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1202, at1203)?;
            }
            "samples" => {
                refuse(!(x1202.is_array()), at1203, "not array")?;
                for (i, x1204) in x1202.as_array().into_iter().flatten().enumerate() {
                    let at1205 = &At::Index(at1203, i);
                    check_sandbox_diagnostics_sample(x1204, at1205)?;
                }
            }
            "truncated" => {
                refuse(!(x1202.is_boolean()), at1203, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1202.is_array()), at1203, "not array")?;
                for (i, x1206) in x1202.as_array().into_iter().flatten().enumerate() {
                    let at1207 = &At::Index(at1203, i);
                    check_sandbox_sentry_report(x1206, at1207)?;
                }
            }
            _ => {
                return at1203.fail("unknown field");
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
    for (k1208, x1209) in v.as_object().into_iter().flatten() {
        let at1210 = &At::Key(at, k1208);
        match k1208.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1209)), at1210, "not integer")?;
                refuse(below(x1209, 1), at1210, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1209)), at1210, "not integer")?;
                refuse(below(x1209, 1), at1210, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1209)), at1210, "not integer")?;
                refuse(below(x1209, 1), at1210, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1209, at1210)?;
            }
            "template_ref" => {
                refuse(!(x1209.is_string()), at1210, "not string")?;
            }
            _ => {
                return at1210.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1211, x1212) in v.as_object().into_iter().flatten() {
        let at1213 = &At::Key(at, k1211);
        match k1211.as_str() {
            "enabled" => {
                refuse(!(x1212.is_boolean()), at1213, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1212)), at1213, "not integer")?;
                refuse(below(x1212, 1), at1213, "below 1")?;
                refuse(above(x1212, 60), at1213, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1212)), at1213, "not integer")?;
                refuse(below(x1212, 1), at1213, "below 1")?;
                refuse(above(x1212, 32), at1213, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1212)), at1213, "not integer")?;
                refuse(below(x1212, 0), at1213, "below 0")?;
                refuse(above(x1212, 100), at1213, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1212.is_boolean()), at1213, "not boolean")?;
            }
            _ => {
                return at1213.fail("unknown field");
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
    for (k1214, x1215) in v.as_object().into_iter().flatten() {
        let at1216 = &At::Key(at, k1214);
        match k1214.as_str() {
            "execution_id" => {
                refuse(!(x1215.is_string()), at1216, "not string")?;
                refuse(!fits(&RE_4, x1215), at1216, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1215)), at1216, "not integer")?;
                refuse(below(x1215, 0), at1216, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1215, at1216)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1215, at1216)?;
            }
            _ => {
                return at1216.fail("unknown field");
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
    for (k1217, x1218) in v.as_object().into_iter().flatten() {
        let at1219 = &At::Key(at, k1217);
        match k1217.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1218)), at1219, "not integer")?;
                refuse(below(x1218, 0), at1219, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1218.is_number()), at1219, "not number")?;
                refuse(below(x1218, 0), at1219, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1218)), at1219, "not integer")?;
                refuse(below(x1218, 0), at1219, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1218)), at1219, "not integer")?;
                refuse(below(x1218, 0), at1219, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1218)), at1219, "not integer")?;
                refuse(below(x1218, 0), at1219, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1218)), at1219, "not integer")?;
                refuse(below(x1218, 0), at1219, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1218)), at1219, "not integer")?;
                refuse(below(x1218, 0), at1219, "below 0")?;
            }
            _ => {
                return at1219.fail("unknown field");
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
    for (k1220, x1221) in v.as_object().into_iter().flatten() {
        let at1222 = &At::Key(at, k1220);
        match k1220.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1221)), at1222, "not integer")?;
                refuse(below(x1221, 0), at1222, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1221.is_array()), at1222, "not array")?;
                refuse(items_above(x1221, 32), at1222, "more than 32 items")?;
                for (i, x1223) in x1221.as_array().into_iter().flatten().enumerate() {
                    let at1224 = &At::Index(at1222, i);
                    check_guest_oom_kill(x1223, at1224)?;
                }
            }
            "supervised" => {
                refuse(!(x1221.is_array()), at1222, "not array")?;
                refuse(items_above(x1221, 32), at1222, "more than 32 items")?;
                for (i, x1225) in x1221.as_array().into_iter().flatten().enumerate() {
                    let at1226 = &At::Index(at1222, i);
                    check_guest_supervised_command(x1225, at1226)?;
                }
            }
            "hooks" => {
                refuse(!(x1221.is_array()), at1222, "not array")?;
                refuse(items_above(x1221, 2), at1222, "more than 2 items")?;
                for (i, x1227) in x1221.as_array().into_iter().flatten().enumerate() {
                    let at1228 = &At::Index(at1222, i);
                    check_guest_hook_run(x1227, at1228)?;
                }
            }
            _ => {
                return at1222.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1229, x1230) in v.as_object().into_iter().flatten() {
        let at1231 = &At::Key(at, k1229);
        match k1229.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1230)), at1231, "not integer")?;
                refuse(below(x1230, 0), at1231, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1230)), at1231, "not integer")?;
                refuse(below(x1230, 0), at1231, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1230)), at1231, "not integer")?;
                refuse(below(x1230, 0), at1231, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1230)), at1231, "not integer")?;
                refuse(below(x1230, 0), at1231, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1230)), at1231, "not integer")?;
                refuse(below(x1230, 0), at1231, "below 0")?;
            }
            _ => {
                return at1231.fail("unknown field");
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
    for (k1232, x1233) in v.as_object().into_iter().flatten() {
        let at1234 = &At::Key(at, k1232);
        match k1232.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1233, at1234).is_ok())
                    + usize::from(x1233.is_null());
                refuse(
                    matched != 1,
                    at1234,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1233, at1234).is_ok())
                    + usize::from(x1233.is_null());
                refuse(
                    matched != 1,
                    at1234,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x1233, at1234).is_ok())
                    + usize::from(x1233.is_null());
                refuse(
                    matched != 1,
                    at1234,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1234.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1235, x1236) in v.as_object().into_iter().flatten() {
        let at1237 = &At::Key(at, k1235);
        match k1235.as_str() {
            "early_kill" => {
                refuse(!(x1236.is_boolean()), at1237, "not boolean")?;
            }
            _ => {
                return at1237.fail("unknown field");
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
    for (k1238, x1239) in v.as_object().into_iter().flatten() {
        let at1240 = &At::Key(at, k1238);
        match k1238.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1239)), at1240, "not integer")?;
                refuse(below(x1239, 0), at1240, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1239)), at1240, "not integer")?;
                refuse(below(x1239, 0), at1240, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1239)), at1240, "not integer")?;
                refuse(below(x1239, 0), at1240, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1239)), at1240, "not integer")?;
                refuse(below(x1239, 0), at1240, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1239)), at1240, "not integer")?;
                refuse(below(x1239, 0), at1240, "below 0")?;
            }
            _ => {
                return at1240.fail("unknown field");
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
    for (k1241, x1242) in v.as_object().into_iter().flatten() {
        let at1243 = &At::Key(at, k1241);
        match k1241.as_str() {
            "template_ref" => {
                refuse(!(x1242.is_string()), at1243, "not string")?;
                refuse(chars_below(x1242, 1), at1243, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1242, 256),
                    at1243,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1242, at1243)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x1242, at1243)?;
            }
            "backend" => {
                check_node_backend(x1242, at1243)?;
            }
            "cpu_template" => {
                refuse(!(x1242.is_string()), at1243, "not string")?;
                refuse(chars_below(x1242, 1), at1243, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1242, at1243)?;
            }
            "class" => {
                check_sandbox_class(x1242, at1243)?;
            }
            "limits" => {
                check_sandbox_limits(x1242, at1243)?;
            }
            "labels" => {
                refuse(!(x1242.is_object()), at1243, "not object")?;
                for (k1244, x1245) in x1242.as_object().into_iter().flatten() {
                    let at1246 = &At::Key(at1243, k1244);
                    refuse(!(x1245.is_string()), at1246, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1242, at1243)?;
            }
            "effective_network" => {
                check_node_effective_network(x1242, at1243)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
                refuse(below(x1242, 0), at1243, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
                refuse(below(x1242, 0), at1243, "below 0")?;
                refuse(above(x1242, 4294967294), at1243, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1242, at1243)?;
            }
            "env" => {
                refuse(!(x1242.is_object()), at1243, "not object")?;
                refuse(fields_above(x1242, 256), at1243, "more than 256 fields")?;
                for (k1247, x1248) in x1242.as_object().into_iter().flatten() {
                    let at1249 = &At::Key(at1243, k1247);
                    refuse(!(x1248.is_string()), at1249, "not string")?;
                    refuse(
                        chars_above(x1248, 32768),
                        at1249,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1242)), at1243, "not integer")?;
                refuse(below(x1242, 1), at1243, "below 1")?;
                refuse(above(x1242, 32), at1243, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1242, at1243)?;
            }
            "mounts" => {
                refuse(!(x1242.is_array()), at1243, "not array")?;
                refuse(items_above(x1242, 64), at1243, "more than 64 items")?;
                for (i, x1250) in x1242.as_array().into_iter().flatten().enumerate() {
                    let at1251 = &At::Index(at1243, i);
                    check_node_mount_declaration(x1250, at1251)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1242, at1243)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1242.is_array()), at1243, "not array")?;
                refuse(items_above(x1242, 8), at1243, "more than 8 items")?;
                for (i, x1252) in x1242.as_array().into_iter().flatten().enumerate() {
                    let at1253 = &At::Index(at1243, i);
                    check_node_toolkit_mount(x1252, at1253)?;
                }
            }
            "export_path" => {
                refuse(!(x1242.is_string()), at1243, "not string")?;
                refuse(chars_below(x1242, 2), at1243, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1242, 4096),
                    at1243,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1242.is_array()), at1243, "not array")?;
                refuse(items_above(x1242, 16), at1243, "more than 16 items")?;
                for (i, x1254) in x1242.as_array().into_iter().flatten().enumerate() {
                    let at1255 = &At::Index(at1243, i);
                    check_node_export(x1254, at1255)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1242, at1243)?;
            }
            _ => {
                return at1243.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sdk_daemon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1256, x1257) in v.as_object().into_iter().flatten() {
        let at1258 = &At::Key(at, k1256);
        match k1256.as_str() {
            "user" => {
                refuse(!(x1257.is_string()), at1258, "not string")?;
                refuse(chars_below(x1257, 1), at1258, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1257, 256),
                    at1258,
                    "longer than 256 characters",
                )?;
            }
            "cwd" => {
                refuse(!(x1257.is_string()), at1258, "not string")?;
                refuse(chars_below(x1257, 1), at1258, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1257, 4096),
                    at1258,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1258.fail("unknown field");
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
    for (k1259, x1260) in v.as_object().into_iter().flatten() {
        let at1261 = &At::Key(at, k1259);
        match k1259.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1260, at1261)?;
            }
            "container" => {
                refuse(!(x1260.is_string()), at1261, "not string")?;
                refuse(
                    chars_above(x1260, 1024),
                    at1261,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1260.is_string()), at1261, "not string")?;
                refuse(
                    chars_above(x1260, 1048576),
                    at1261,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1260.is_string()), at1261, "not string")?;
                refuse(
                    chars_above(x1260, 65536),
                    at1261,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1260, at1261)?;
            }
            "error" => {
                refuse(!(x1260.is_string()), at1261, "not string")?;
                refuse(
                    chars_above(x1260, 1024),
                    at1261,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1261.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1262, x1263) in v.as_object().into_iter().flatten() {
        let at1264 = &At::Key(at, k1262);
        match k1262.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1263, at1264)?;
            }
            "sentries" => {
                refuse(!(x1263.is_array()), at1264, "not array")?;
                refuse(items_above(x1263, 64), at1264, "more than 64 items")?;
                for (i, x1265) in x1263.as_array().into_iter().flatten().enumerate() {
                    let at1266 = &At::Index(at1264, i);
                    check_sandbox_sentry_dump(x1265, at1266)?;
                }
            }
            _ => {
                return at1264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1267, x1268) in v.as_object().into_iter().flatten() {
        let at1269 = &At::Key(at, k1267);
        match k1267.as_str() {
            "containers" => {
                refuse(!(x1268.is_array()), at1269, "not array")?;
                refuse(items_above(x1268, 64), at1269, "more than 64 items")?;
                for (i, x1270) in x1268.as_array().into_iter().flatten().enumerate() {
                    let at1271 = &At::Index(at1269, i);
                    refuse(!(x1270.is_string()), at1271, "not string")?;
                    refuse(
                        chars_above(x1270, 1024),
                        at1271,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1269.fail("unknown field");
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
    for (k1272, x1273) in v.as_object().into_iter().flatten() {
        let at1274 = &At::Key(at, k1272);
        match k1272.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1273)), at1274, "not integer")?;
                refuse(below(x1273, 0), at1274, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1273.is_boolean()), at1274, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1273)), at1274, "not integer")?;
                refuse(below(x1273, 0), at1274, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1273.is_array()), at1274, "not array")?;
                refuse(items_above(x1273, 1024), at1274, "more than 1024 items")?;
                for (i, x1275) in x1273.as_array().into_iter().flatten().enumerate() {
                    let at1276 = &At::Index(at1274, i);
                    check_sandbox_sentry_stuck(x1275, at1276)?;
                }
            }
            _ => {
                return at1274.fail("unknown field");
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
    for (k1277, x1278) in v.as_object().into_iter().flatten() {
        let at1279 = &At::Key(at, k1277);
        match k1277.as_str() {
            "name" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(
                    chars_above(x1278, 128),
                    at1279,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(
                    !(matches!(x1278.as_str(), Some("counter" | "gauge"))),
                    at1279,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1278.is_object()), at1279, "not object")?;
                for (k1280, x1281) in x1278.as_object().into_iter().flatten() {
                    let at1282 = &At::Key(at1279, k1280);
                    refuse(!(x1281.is_string()), at1282, "not string")?;
                    refuse(
                        chars_above(x1281, 256),
                        at1282,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1278)), at1279, "not integer")?;
                refuse(below(x1278, 0), at1279, "below 0")?;
            }
            _ => {
                return at1279.fail("unknown field");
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
    for (k1283, x1284) in v.as_object().into_iter().flatten() {
        let at1285 = &At::Key(at, k1283);
        match k1283.as_str() {
            "execution_id" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(!fits(&RE_4, x1284), at1285, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1284)), at1285, "not integer")?;
                refuse(below(x1284, 0), at1285, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1284, at1285)?;
            }
            "container" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(
                    chars_above(x1284, 1024),
                    at1285,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(
                    chars_above(x1284, 65536),
                    at1285,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1284)), at1285, "not integer")?;
                refuse(below(x1284, 0), at1285, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1284.is_array()), at1285, "not array")?;
                refuse(items_above(x1284, 4096), at1285, "more than 4096 items")?;
                for (i, x1286) in x1284.as_array().into_iter().flatten().enumerate() {
                    let at1287 = &At::Index(at1285, i);
                    check_sandbox_sentry_metric(x1286, at1287)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1284, at1285)?;
            }
            "error" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
                refuse(
                    chars_above(x1284, 1024),
                    at1285,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1288, x1289) in v.as_object().into_iter().flatten() {
        let at1290 = &At::Key(at, k1288);
        match k1288.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
                refuse(below(x1289, 0), at1290, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
            }
            "comm" => {
                refuse(!(x1289.is_string()), at1290, "not string")?;
                refuse(chars_above(x1289, 64), at1290, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
                refuse(below(x1289, 0), at1290, "below 0")?;
            }
            "request" => {
                refuse(!(x1289.is_string()), at1290, "not string")?;
                refuse(chars_above(x1289, 64), at1290, "longer than 64 characters")?;
            }
            _ => {
                return at1290.fail("unknown field");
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
    for (k1291, x1292) in v.as_object().into_iter().flatten() {
        let at1293 = &At::Key(at, k1291);
        match k1291.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1292, at1293)?;
            }
            "execution_id" => {
                check_execution_id(x1292, at1293)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 0), at1293, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1292, at1293)?;
            }
            "network" => {
                check_sandbox_network_usage(x1292, at1293)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1292, at1293)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1292, at1293)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 0), at1293, "below 0")?;
            }
            _ => {
                return at1293.fail("unknown field");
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
    for (k1294, x1295) in v.as_object().into_iter().flatten() {
        let at1296 = &At::Key(at, k1294);
        match k1294.as_str() {
            "artifact_id" => {
                check_artifact_id(x1295, at1296)?;
            }
            "tenant_id" => {
                check_tenant_id(x1295, at1296)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1295.is_string()), at1296, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1295.is_string()), at1296, "not string")?;
                refuse(chars_below(x1295, 1), at1296, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1295, at1296)?;
            }
            "agent_wire" => {
                check_agent_wire(x1295, at1296)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1295, at1296).is_ok())
                    + usize::from(x1295.is_null());
                refuse(
                    matched != 1,
                    at1296,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1295, at1296)?;
            }
            "origin" => {
                check_node_instance_key(x1295, at1296)?;
            }
            "operation_id" => {
                check_operation_id(x1295, at1296)?;
            }
            _ => {
                return at1296.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1297, x1298) in v.as_object().into_iter().flatten() {
        let at1299 = &At::Key(at, k1297);
        match k1297.as_str() {
            "key_id" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(
                    !fits(&RE_22, x1298),
                    at1299,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1298.is_string()), at1299, "not string")?;
                refuse(chars_below(x1298, 38), at1299, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1298, 131072),
                    at1299,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_23, x1298),
                    at1299,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1299.fail("unknown field");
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
    for (k1300, x1301) in v.as_object().into_iter().flatten() {
        let at1302 = &At::Key(at, k1300);
        match k1300.as_str() {
            "caller" => {
                check_node_instance_key(x1301, at1302)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1301, at1302)?;
            }
            _ => {
                return at1302.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1303, x1304) in v.as_object().into_iter().flatten() {
        let at1305 = &At::Key(at, k1303);
        match k1303.as_str() {
            "caller" => {
                check_node_instance_key(x1304, at1305)?;
            }
            "commit" => {
                check_archive_commit_request(x1304, at1305)?;
            }
            _ => {
                return at1305.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "left_out"), at, "missing field left_out")?;
    for (k1306, x1307) in v.as_object().into_iter().flatten() {
        let at1308 = &At::Key(at, k1306);
        match k1306.as_str() {
            "templates" => {
                refuse(!(x1307.is_array()), at1308, "not array")?;
                refuse(items_above(x1307, 1024), at1308, "more than 1024 items")?;
                for (i, x1309) in x1307.as_array().into_iter().flatten().enumerate() {
                    let at1310 = &At::Index(at1308, i);
                    check_registered_template_ref(x1309, at1310)?;
                }
            }
            "left_out" => {
                refuse(!(is_integer(x1307)), at1308, "not integer")?;
                refuse(below(x1307, 0), at1308, "below 0")?;
            }
            _ => {
                return at1308.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1311, x1312) in v.as_object().into_iter().flatten() {
        let at1313 = &At::Key(at, k1311);
        match k1311.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1312, at1313)?;
            }
            "recovery" => {
                check_handoff_recovery(x1312, at1313)?;
            }
            _ => {
                return at1313.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1314, x1315) in v.as_object().into_iter().flatten() {
        let at1316 = &At::Key(at, k1314);
        match k1314.as_str() {
            "caller" => {
                check_node_instance_key(x1315, at1316)?;
            }
            "request" => {
                check_handoff_commit_request(x1315, at1316)?;
            }
            _ => {
                return at1316.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1317, x1318) in v.as_object().into_iter().flatten() {
        let at1319 = &At::Key(at, k1317);
        match k1317.as_str() {
            "caller" => {
                check_node_instance_key(x1318, at1319)?;
            }
            "commit" => {
                check_replica_commit_request(x1318, at1319)?;
            }
            _ => {
                return at1319.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1320, x1321) in v.as_object().into_iter().flatten() {
        let at1322 = &At::Key(at, k1320);
        match k1320.as_str() {
            "caller" => {
                check_node_instance_key(x1321, at1322)?;
            }
            "release" => {
                check_replica_release_request(x1321, at1322)?;
            }
            _ => {
                return at1322.fail("unknown field");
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
    for (k1323, x1324) in v.as_object().into_iter().flatten() {
        let at1325 = &At::Key(at, k1323);
        match k1323.as_str() {
            "reader" => {
                check_tenant_id(x1324, at1325)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1324, at1325).is_ok())
                    + usize::from(x1324.is_null());
                refuse(
                    matched != 1,
                    at1325,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1324.is_boolean()), at1325, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1324.is_boolean()), at1325, "not boolean")?;
            }
            _ => {
                return at1325.fail("unknown field");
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
    for (k1326, x1327) in v.as_object().into_iter().flatten() {
        let at1328 = &At::Key(at, k1326);
        match k1326.as_str() {
            "templates" => {
                refuse(!(x1327.is_array()), at1328, "not array")?;
                for (i, x1329) in x1327.as_array().into_iter().flatten().enumerate() {
                    let at1330 = &At::Index(at1328, i);
                    check_store_template_record(x1329, at1330)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1327, at1328).is_ok())
                    + usize::from(x1327.is_null());
                refuse(
                    matched != 1,
                    at1328,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1328.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1331, x1332) in v.as_object().into_iter().flatten() {
        let at1333 = &At::Key(at, k1331);
        match k1331.as_str() {
            "objects" => {
                refuse(!(x1332.is_array()), at1333, "not array")?;
                refuse(items_below(x1332, 1), at1333, "fewer than 1 items")?;
                refuse(items_above(x1332, 64), at1333, "more than 64 items")?;
                for (i, x1334) in x1332.as_array().into_iter().flatten().enumerate() {
                    let at1335 = &At::Index(at1333, i);
                    check_origin_object_name(x1334, at1335)?;
                }
            }
            _ => {
                return at1333.fail("unknown field");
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
    for (k1336, x1337) in v.as_object().into_iter().flatten() {
        let at1338 = &At::Key(at, k1336);
        match k1336.as_str() {
            "runtime" => {
                check_template_runtime(x1337, at1338)?;
            }
            "artifact_id" => {
                check_artifact_id(x1337, at1338)?;
            }
            "owner" => {
                check_tenant_id(x1337, at1338)?;
            }
            "name" => {
                refuse(!(x1337.is_string()), at1338, "not string")?;
                refuse(
                    !fits(&RE_24, x1337),
                    at1338,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1337)), at1338, "not integer")?;
                refuse(below(x1337, 1), at1338, "below 1")?;
                refuse(above(x1337, 4294967295), at1338, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1337, at1338)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1337, at1338)?;
            }
            "origin" => {
                refuse(!(x1337.is_string()), at1338, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1337.is_string()), at1338, "not string")?;
                refuse(chars_below(x1337, 1), at1338, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1337.is_array()), at1338, "not array")?;
                refuse(items_above(x1337, 4096), at1338, "more than 4096 items")?;
                for (i, x1339) in x1337.as_array().into_iter().flatten().enumerate() {
                    let at1340 = &At::Index(at1338, i);
                    check_object_copy_ref(x1339, at1340)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1337.is_array()), at1338, "not array")?;
                refuse(items_above(x1337, 5), at1338, "more than 5 items")?;
                for (i, x1341) in x1337.as_array().into_iter().flatten().enumerate() {
                    let at1342 = &At::Index(at1338, i);
                    refuse(!(x1341.is_object()), at1342, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1337)), at1338, "not integer")?;
                refuse(below(x1337, 0), at1338, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1337, at1338).is_ok())
                    + usize::from(x1337.is_null());
                refuse(
                    matched != 1,
                    at1338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1337.is_boolean()), at1338, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1337.is_boolean()), at1338, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1337)), at1338, "not integer")?;
            }
            "created" => {
                refuse(!(x1337.is_boolean()), at1338, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1337, at1338).is_ok())
                    + usize::from(x1337.is_null());
                refuse(
                    matched != 1,
                    at1338,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1337.is_array()), at1338, "not array")?;
                refuse(items_above(x1337, 8), at1338, "more than 8 items")?;
                for (i, x1343) in x1337.as_array().into_iter().flatten().enumerate() {
                    let at1344 = &At::Index(at1338, i);
                    check_template_startup(x1343, at1344)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1337.is_array()), at1338, "not array")?;
                refuse(items_above(x1337, 8), at1338, "more than 8 items")?;
                for (i, x1345) in x1337.as_array().into_iter().flatten().enumerate() {
                    let at1346 = &At::Index(at1338, i);
                    check_internal_artifact_record(x1345, at1346)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1337.is_array()), at1338, "not array")?;
                refuse(items_above(x1337, 16), at1338, "more than 16 items")?;
                for (i, x1347) in x1337.as_array().into_iter().flatten().enumerate() {
                    let at1348 = &At::Index(at1338, i);
                    check_template_mount_slot(x1347, at1348)?;
                }
            }
            "tools" => {
                check_template_tools(x1337, at1338)?;
            }
            _ => {
                return at1338.fail("unknown field");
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
    for (k1349, x1350) in v.as_object().into_iter().flatten() {
        let at1351 = &At::Key(at, k1349);
        match k1349.as_str() {
            "runtime" => {
                check_template_runtime(x1350, at1351)?;
            }
            "artifact_id" => {
                check_artifact_id(x1350, at1351)?;
            }
            "owner" => {
                check_tenant_id(x1350, at1351)?;
            }
            "name" => {
                refuse(!(x1350.is_string()), at1351, "not string")?;
                refuse(
                    !fits(&RE_24, x1350),
                    at1351,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1350.is_string()), at1351, "not string")?;
            }
            "backend" => {
                check_node_backend(x1350, at1351)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1350, at1351)?;
            }
            "origin" => {
                refuse(!(x1350.is_string()), at1351, "not string")?;
                refuse(chars_below(x1350, 1), at1351, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1350, 128),
                    at1351,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1350.is_string()), at1351, "not string")?;
                refuse(chars_below(x1350, 1), at1351, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1350.is_array()), at1351, "not array")?;
                refuse(items_above(x1350, 4096), at1351, "more than 4096 items")?;
                refuse(!unique(x1350), at1351, "items repeat")?;
                for (i, x1352) in x1350.as_array().into_iter().flatten().enumerate() {
                    let at1353 = &At::Index(at1351, i);
                    check_manifest_digest(x1352, at1353)?;
                }
            }
            "copies" => {
                refuse(!(x1350.is_array()), at1351, "not array")?;
                refuse(items_above(x1350, 4096), at1351, "more than 4096 items")?;
                for (i, x1354) in x1350.as_array().into_iter().flatten().enumerate() {
                    let at1355 = &At::Index(at1351, i);
                    check_object_copy_ref(x1354, at1355)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1350.is_array()), at1351, "not array")?;
                refuse(items_above(x1350, 5), at1351, "more than 5 items")?;
                for (i, x1356) in x1350.as_array().into_iter().flatten().enumerate() {
                    let at1357 = &At::Index(at1351, i);
                    refuse(!(x1356.is_object()), at1357, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1350)), at1351, "not integer")?;
                refuse(below(x1350, 0), at1351, "below 0")?;
            }
            "grants" => {
                refuse(!(x1350.is_array()), at1351, "not array")?;
                refuse(items_above(x1350, 1024), at1351, "more than 1024 items")?;
                refuse(!unique(x1350), at1351, "items repeat")?;
                for (i, x1358) in x1350.as_array().into_iter().flatten().enumerate() {
                    let at1359 = &At::Index(at1351, i);
                    check_tenant_id(x1358, at1359)?;
                }
            }
            "start" => {
                check_template_start(x1350, at1351)?;
            }
            "startup" => {
                check_template_startup(x1350, at1351)?;
            }
            "mount_slots" => {
                refuse(!(x1350.is_array()), at1351, "not array")?;
                refuse(items_above(x1350, 16), at1351, "more than 16 items")?;
                for (i, x1360) in x1350.as_array().into_iter().flatten().enumerate() {
                    let at1361 = &At::Index(at1351, i);
                    check_template_mount_slot(x1360, at1361)?;
                }
            }
            "verified" => {
                refuse(!(x1350.is_array()), at1351, "not array")?;
                refuse(items_above(x1350, 64), at1351, "more than 64 items")?;
                refuse(!unique(x1350), at1351, "items repeat")?;
                for (i, x1362) in x1350.as_array().into_iter().flatten().enumerate() {
                    let at1363 = &At::Index(at1351, i);
                    check_origin_object_name(x1362, at1363)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1350, at1351)?;
            }
            "tools_release" => {
                check_tools_release_name(x1350, at1351)?;
            }
            _ => {
                return at1351.fail("unknown field");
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
    for (k1364, x1365) in v.as_object().into_iter().flatten() {
        let at1366 = &At::Key(at, k1364);
        match k1364.as_str() {
            "owner" => {
                check_tenant_id(x1365, at1366)?;
            }
            "template" => {
                check_artifact_id(x1365, at1366)?;
            }
            "startup" => {
                check_template_startup(x1365, at1366)?;
            }
            _ => {
                return at1366.fail("unknown field");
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
    for (k1367, x1368) in v.as_object().into_iter().flatten() {
        let at1369 = &At::Key(at, k1367);
        match k1367.as_str() {
            "owner" => {
                check_tenant_id(x1368, at1369)?;
            }
            "name" => {
                refuse(!(x1368.is_string()), at1369, "not string")?;
            }
            "mark" => {
                refuse(!(is_integer(x1368)), at1369, "not integer")?;
                refuse(below(x1368, 1), at1369, "below 1")?;
            }
            _ => {
                return at1369.fail("unknown field");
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
    for (k1370, x1371) in v.as_object().into_iter().flatten() {
        let at1372 = &At::Key(at, k1370);
        match k1370.as_str() {
            "id" => {
                check_artifact_id(x1371, at1372)?;
            }
            "tenant_id" => {
                check_tenant_id(x1371, at1372)?;
            }
            "state" => {
                check_store_toolkit_state(x1371, at1372)?;
            }
            "description" => {
                refuse(!(x1371.is_string()), at1372, "not string")?;
                refuse(
                    chars_above(x1371, 1024),
                    at1372,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1371, at1372)?;
            }
            "pushed" => {
                refuse(!(x1371.is_boolean()), at1372, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1371, at1372)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1371)), at1372, "not integer")?;
                refuse(below(x1371, 1), at1372, "below 1")?;
            }
            "error" => {
                refuse(!(x1371.is_string()), at1372, "not string")?;
                refuse(
                    chars_above(x1371, 4096),
                    at1372,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1371, at1372)?;
            }
            "copy" => {
                refuse(!(x1371.is_string()), at1372, "not string")?;
                refuse(!fits(&RE_4, x1371), at1372, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1371)), at1372, "not integer")?;
            }
            _ => {
                return at1372.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1373, x1374) in v.as_object().into_iter().flatten() {
        let at1375 = &At::Key(at, k1373);
        match k1373.as_str() {
            "description" => {
                refuse(!(x1374.is_string()), at1375, "not string")?;
                refuse(
                    chars_above(x1374, 1024),
                    at1375,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1374, at1375)?;
            }
            "pushed" => {
                refuse(!(x1374.is_boolean()), at1375, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1374, at1375)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1374)), at1375, "not integer")?;
                refuse(below(x1374, 1), at1375, "below 1")?;
            }
            "origin" => {
                refuse(!(x1374.is_string()), at1375, "not string")?;
                refuse(chars_below(x1374, 1), at1375, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1374, 256),
                    at1375,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1374.is_string()), at1375, "not string")?;
                refuse(
                    chars_above(x1374, 4096),
                    at1375,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1375.fail("unknown field");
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
    for (k1376, x1377) in v.as_object().into_iter().flatten() {
        let at1378 = &At::Key(at, k1376);
        match k1376.as_str() {
            "epoch" => {
                check_feed_epoch(x1377, at1378)?;
            }
            "revision" => {
                refuse(!(is_integer(x1377)), at1378, "not integer")?;
                refuse(below(x1377, 0), at1378, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1377.is_array()), at1378, "not array")?;
                for (i, x1379) in x1377.as_array().into_iter().flatten().enumerate() {
                    let at1380 = &At::Index(at1378, i);
                    check_store_toolkit(x1379, at1380)?;
                }
            }
            "hosts" => {
                refuse(!(x1377.is_array()), at1378, "not array")?;
                refuse(items_above(x1377, 256), at1378, "more than 256 items")?;
                for (i, x1381) in x1377.as_array().into_iter().flatten().enumerate() {
                    let at1382 = &At::Index(at1378, i);
                    check_toolkit_host(x1381, at1382)?;
                }
            }
            _ => {
                return at1378.fail("unknown field");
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
    for (k1383, x1384) in v.as_object().into_iter().flatten() {
        let at1385 = &At::Key(at, k1383);
        match k1383.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1384, at1385).is_ok())
                    + usize::from(x1384.is_null());
                refuse(
                    matched != 1,
                    at1385,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1385.fail("unknown field");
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
    for (k1386, x1387) in v.as_object().into_iter().flatten() {
        let at1388 = &At::Key(at, k1386);
        match k1386.as_str() {
            "tenant_id" => {
                check_tenant_id(x1387, at1388)?;
            }
            "id" => {
                check_warm_profile_id(x1387, at1388)?;
            }
            "source" => {
                check_warm_source(x1387, at1388)?;
            }
            "count" => {
                refuse(!(is_integer(x1387)), at1388, "not integer")?;
                refuse(below(x1387, 1), at1388, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1387)), at1388, "not integer")?;
                refuse(below(x1387, 0), at1388, "below 0")?;
            }
            "network" => {
                check_network_input(x1387, at1388)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1387, at1388).is_ok())
                    + usize::from(x1387.is_null());
                refuse(
                    matched != 1,
                    at1388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1387)), at1388, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1387)), at1388, "not integer")?;
            }
            _ => {
                return at1388.fail("unknown field");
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
    for (k1389, x1390) in v.as_object().into_iter().flatten() {
        let at1391 = &At::Key(at, k1389);
        match k1389.as_str() {
            "source" => {
                check_warm_source(x1390, at1391)?;
            }
            "count" => {
                refuse(!(is_integer(x1390)), at1391, "not integer")?;
                refuse(below(x1390, 1), at1391, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1390)), at1391, "not integer")?;
                refuse(below(x1390, 0), at1391, "below 0")?;
            }
            "network" => {
                check_network_input(x1390, at1391)?;
            }
            "budget" => {
                refuse(!(is_integer(x1390)), at1391, "not integer")?;
                refuse(below(x1390, 0), at1391, "below 0")?;
            }
            _ => {
                return at1391.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1392, x1393) in v.as_object().into_iter().flatten() {
        let at1394 = &At::Key(at, k1392);
        match k1392.as_str() {
            "kind" => {
                refuse(!(x1393.is_string()), at1394, "not string")?;
                refuse(
                    !(matches!(x1393.as_str(), Some("tcp"))),
                    at1394,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1393)), at1394, "not integer")?;
                refuse(below(x1393, 1), at1394, "below 1")?;
                refuse(above(x1393, 65535), at1394, "above 65535")?;
            }
            _ => {
                return at1394.fail("unknown field");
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
    for (k1395, x1396) in v.as_object().into_iter().flatten() {
        let at1397 = &At::Key(at, k1395);
        match k1395.as_str() {
            "epoch" => {
                check_feed_epoch(x1396, at1397)?;
            }
            "reset" => {
                refuse(!(x1396.is_boolean()), at1397, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1396)), at1397, "not integer")?;
                refuse(below(x1396, 0), at1397, "below 0")?;
            }
            "entries" => {
                refuse(!(x1396.is_array()), at1397, "not array")?;
                for (i, x1398) in x1396.as_array().into_iter().flatten().enumerate() {
                    let at1399 = &At::Index(at1397, i);
                    check_template_catalog_entry(x1398, at1399)?;
                }
            }
            "complete" => {
                refuse(!(x1396.is_boolean()), at1397, "not boolean")?;
            }
            _ => {
                return at1397.fail("unknown field");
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
    for (k1400, x1401) in v.as_object().into_iter().flatten() {
        let at1402 = &At::Key(at, k1400);
        match k1400.as_str() {
            "owner" => {
                check_tenant_id(x1401, at1402)?;
            }
            "name" => {
                refuse(!(x1401.is_string()), at1402, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1401, at1402)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1401, at1402).is_ok())
                    + usize::from(x1401.is_null());
                refuse(
                    matched != 1,
                    at1402,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1402.fail("unknown field");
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
    for (k1403, x1404) in v.as_object().into_iter().flatten() {
        let at1405 = &At::Key(at, k1403);
        match k1403.as_str() {
            "epoch" => {
                check_feed_epoch(x1404, at1405)?;
            }
            "generation" => {
                refuse(!(is_integer(x1404)), at1405, "not integer")?;
                refuse(below(x1404, 0), at1405, "below 0")?;
            }
            "entries" => {
                refuse(!(x1404.is_array()), at1405, "not array")?;
                for (i, x1406) in x1404.as_array().into_iter().flatten().enumerate() {
                    let at1407 = &At::Index(at1405, i);
                    check_template_catalog_entry(x1406, at1407)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1404, at1405).is_ok())
                    + usize::from(x1404.is_null());
                refuse(
                    matched != 1,
                    at1405,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1405.fail("unknown field");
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
    for (k1408, x1409) in v.as_object().into_iter().flatten() {
        let at1410 = &At::Key(at, k1408);
        match k1408.as_str() {
            "record" => {
                check_store_template_record(x1409, at1410)?;
            }
            "published" => {
                refuse(!(x1409.is_boolean()), at1410, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1409.is_array()), at1410, "not array")?;
                refuse(items_above(x1409, 1024), at1410, "more than 1024 items")?;
                for (i, x1411) in x1409.as_array().into_iter().flatten().enumerate() {
                    let at1412 = &At::Index(at1410, i);
                    check_tenant_id(x1411, at1412)?;
                }
            }
            "ready" => {
                refuse(!(x1409.is_boolean()), at1410, "not boolean")?;
            }
            _ => {
                return at1410.fail("unknown field");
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
    for (k1413, x1414) in v.as_object().into_iter().flatten() {
        let at1415 = &At::Key(at, k1413);
        match k1413.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1414)), at1415, "not integer")?;
                refuse(below(x1414, 1), at1415, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1414)), at1415, "not integer")?;
                refuse(below(x1414, 1), at1415, "below 1")?;
            }
            _ => {
                return at1415.fail("unknown field");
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
    for (k1416, x1417) in v.as_object().into_iter().flatten() {
        let at1418 = &At::Key(at, k1416);
        match k1416.as_str() {
            "sha256" => {
                refuse(!(x1417.is_string()), at1418, "not string")?;
                refuse(!fits(&RE_1, x1417), at1418, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1417)), at1418, "not integer")?;
                refuse(below(x1417, 1), at1418, "below 1")?;
            }
            _ => {
                return at1418.fail("unknown field");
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
    for (k1419, x1420) in v.as_object().into_iter().flatten() {
        let at1421 = &At::Key(at, k1419);
        match k1419.as_str() {
            "kind" => {
                refuse(!(x1420.is_string()), at1421, "not string")?;
                refuse(
                    !(matches!(x1420.as_str(), Some("uefi"))),
                    at1421,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1420, at1421)?;
            }
            "firmware_state" => {
                refuse(!(x1420.is_string()), at1421, "not string")?;
                refuse(
                    !(matches!(x1420.as_str(), Some("volatile"))),
                    at1421,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1420, at1421)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1420, at1421)?;
            }
            _ => {
                return at1421.fail("unknown field");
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
    for (k1422, x1423) in v.as_object().into_iter().flatten() {
        let at1424 = &At::Key(at, k1422);
        match k1422.as_str() {
            "action" => {
                check_template_hook_action(x1423, at1424)?;
            }
            "mode" => {
                check_template_hook_mode(x1423, at1424)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1423, at1424)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1423)), at1424, "not integer")?;
                refuse(below(x1423, 100), at1424, "below 100")?;
                refuse(above(x1423, 600000), at1424, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1423, at1424)?;
            }
            _ => {
                return at1424.fail("unknown field");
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
    for (k1425, x1426) in v.as_object().into_iter().flatten() {
        let at1427 = &At::Key(at, k1425);
        match k1425.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1426, at1427)?;
            }
            "after_restore" => {
                check_template_hook(x1426, at1427)?;
            }
            _ => {
                return at1427.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1428, x1429) in v.as_object().into_iter().flatten() {
        let at1430 = &At::Key(at, k1428);
        match k1428.as_str() {
            "kind" => {
                refuse(!(x1429.is_string()), at1430, "not string")?;
                refuse(
                    !(matches!(x1429.as_str(), Some("linux_kernel"))),
                    at1430,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1430.fail("unknown field");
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
    for (k1431, x1432) in v.as_object().into_iter().flatten() {
        let at1433 = &At::Key(at, k1431);
        match k1431.as_str() {
            "probe" => {
                check_template_liveness_probe(x1432, at1433)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1432)), at1433, "not integer")?;
                refuse(below(x1432, 1000), at1433, "below 1000")?;
                refuse(above(x1432, 600000), at1433, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1432)), at1433, "not integer")?;
                refuse(below(x1432, 100), at1433, "below 100")?;
                refuse(above(x1432, 60000), at1433, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1432)), at1433, "not integer")?;
                refuse(below(x1432, 1), at1433, "below 1")?;
                refuse(above(x1432, 100), at1433, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1432)), at1433, "not integer")?;
                refuse(below(x1432, 0), at1433, "below 0")?;
                refuse(above(x1432, 3600000), at1433, "above 3600000")?;
            }
            _ => {
                return at1433.fail("unknown field");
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
    for (k1434, x1435) in v.as_object().into_iter().flatten() {
        let at1436 = &At::Key(at, k1434);
        match k1434.as_str() {
            "name" => {
                refuse(!(x1435.is_string()), at1436, "not string")?;
                refuse(chars_above(x1435, 32), at1436, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_12, x1435),
                    at1436,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1435.is_string()), at1436, "not string")?;
                refuse(chars_below(x1435, 2), at1436, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1435, 4096),
                    at1436,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1435.is_string()), at1436, "not string")?;
                refuse(chars_above(x1435, 64), at1436, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_13, x1435),
                    at1436,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1435.is_string()), at1436, "not string")?;
                refuse(chars_below(x1435, 1), at1436, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1435, 256),
                    at1436,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1435, at1436)?;
            }
            "required" => {
                refuse(!(x1435.is_boolean()), at1436, "not boolean")?;
            }
            _ => {
                return at1436.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1437, x1438) in v.as_object().into_iter().flatten() {
        let at1439 = &At::Key(at, k1437);
        match k1437.as_str() {
            "os" => {
                refuse(!(x1438.is_string()), at1439, "not string")?;
                refuse(
                    !(matches!(
                        x1438.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1439,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1438.is_string()), at1439, "not string")?;
                refuse(
                    !(matches!(x1438.as_str(), Some("x86_64" | "aarch64"))),
                    at1439,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1439.fail("unknown field");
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
    for (k1440, x1441) in v.as_object().into_iter().flatten() {
        let at1442 = &At::Key(at, k1440);
        match k1440.as_str() {
            "request" => {
                check_node_template_publish_request(x1441, at1442)?;
            }
            "backend" => {
                check_node_backend(x1441, at1442)?;
            }
            "name" => {
                refuse(!(x1441.is_string()), at1442, "not string")?;
                refuse(
                    !fits(&RE_24, x1441),
                    at1442,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1441, at1442)?;
            }
            "grants" => {
                refuse(!(x1441.is_array()), at1442, "not array")?;
                refuse(items_above(x1441, 1024), at1442, "more than 1024 items")?;
                refuse(!unique(x1441), at1442, "items repeat")?;
                for (i, x1443) in x1441.as_array().into_iter().flatten().enumerate() {
                    let at1444 = &At::Index(at1442, i);
                    check_tenant_id(x1443, at1444)?;
                }
            }
            "start" => {
                check_template_start(x1441, at1442)?;
            }
            "startup" => {
                check_published_startup_plan(x1441, at1442)?;
            }
            _ => {
                return at1442.fail("unknown field");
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
    for (k1445, x1446) in v.as_object().into_iter().flatten() {
        let at1447 = &At::Key(at, k1445);
        match k1445.as_str() {
            "probe" => {
                check_readiness_probe(x1446, at1447)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1446)), at1447, "not integer")?;
                refuse(below(x1446, 100), at1447, "below 100")?;
                refuse(above(x1446, 60000), at1447, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1446)), at1447, "not integer")?;
                refuse(below(x1446, 1), at1447, "below 1")?;
                refuse(above(x1446, 1800), at1447, "above 1800")?;
            }
            _ => {
                return at1447.fail("unknown field");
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
    for (k1448, x1449) in v.as_object().into_iter().flatten() {
        let at1450 = &At::Key(at, k1448);
        match k1448.as_str() {
            "platform" => {
                check_template_platform(x1449, at1450)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1449, at1450).is_ok())
                    + usize::from(check_template_firmware_boot(x1449, at1450).is_ok());
                refuse(
                    matched != 1,
                    at1450,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1450.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1451, x1452) in v.as_object().into_iter().flatten() {
        let at1453 = &At::Key(at, k1451);
        match k1451.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            _ => {
                return at1453.fail("unknown field");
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
    for (k1454, x1455) in v.as_object().into_iter().flatten() {
        let at1456 = &At::Key(at, k1454);
        match k1454.as_str() {
            "stop" => {
                check_application_stop(x1455, at1456)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1455)), at1456, "not integer")?;
                refuse(below(x1455, 0), at1456, "below 0")?;
                refuse(above(x1455, 4294967294), at1456, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1455.is_array()), at1456, "not array")?;
                refuse(items_below(x1455, 1), at1456, "fewer than 1 items")?;
                refuse(items_above(x1455, 256), at1456, "more than 256 items")?;
                for (i, x1457) in x1455.as_array().into_iter().flatten().enumerate() {
                    let at1458 = &At::Index(at1456, i);
                    refuse(!(x1457.is_string()), at1458, "not string")?;
                    refuse(chars_below(x1457, 1), at1458, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1457, 4096),
                        at1458,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1455.is_object()), at1456, "not object")?;
                refuse(fields_above(x1455, 128), at1456, "more than 128 fields")?;
                for (k1459, x1460) in x1455.as_object().into_iter().flatten() {
                    let at1461 = &At::Key(at1456, k1459);
                    refuse(!(x1460.is_string()), at1461, "not string")?;
                    refuse(
                        chars_above(x1460, 32768),
                        at1461,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1455, at1456).is_ok())
                    + usize::from(x1455.is_null());
                refuse(
                    matched != 1,
                    at1456,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1455, at1456).is_ok())
                    + usize::from(x1455.is_null());
                refuse(
                    matched != 1,
                    at1456,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1455, at1456)?;
            }
            "liveness" => {
                check_template_liveness(x1455, at1456)?;
            }
            "restart" => {
                check_template_restart(x1455, at1456)?;
            }
            "envd" => {
                refuse(!(x1455.is_boolean()), at1456, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1455.is_boolean()), at1456, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1455, at1456)?;
            }
            "disk_atime" => {
                check_disk_atime(x1455, at1456)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1455)), at1456, "not integer")?;
                refuse(below(x1455, 1), at1456, "below 1")?;
                refuse(above(x1455, 1048576), at1456, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1455, at1456)?;
            }
            _ => {
                return at1456.fail("unknown field");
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
    for (k1462, x1463) in v.as_object().into_iter().flatten() {
        let at1464 = &At::Key(at, k1462);
        match k1462.as_str() {
            "sentry" => {
                check_template_sentry_options(x1463, at1464)?;
            }
            "disk_atime" => {
                check_disk_atime(x1463, at1464)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1463)), at1464, "not integer")?;
                refuse(below(x1463, 1), at1464, "below 1")?;
                refuse(above(x1463, 1048576), at1464, "above 1048576")?;
            }
            "before_checkpoint" => {
                refuse(!(x1463.is_boolean()), at1464, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x1463.is_boolean()), at1464, "not boolean")?;
            }
            _ => {
                return at1464.fail("unknown field");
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
    for (k1465, x1466) in v.as_object().into_iter().flatten() {
        let at1467 = &At::Key(at, k1465);
        match k1465.as_str() {
            "artifact_id" => {
                check_artifact_id(x1466, at1467)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1466)), at1467, "not integer")?;
                refuse(below(x1466, 1), at1467, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1466)), at1467, "not integer")?;
                refuse(below(x1466, 128), at1467, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1466, at1467)?;
            }
            "class" => {
                check_node_class(x1466, at1467)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1466.is_string()), at1467, "not string")?;
                refuse(
                    !fits(&RE_3, x1466),
                    at1467,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1466)), at1467, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1466, at1467)?;
            }
            _ => {
                return at1467.fail("unknown field");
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
    for (k1468, x1469) in v.as_object().into_iter().flatten() {
        let at1470 = &At::Key(at, k1468);
        match k1468.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1469)), at1470, "not integer")?;
                refuse(below(x1469, 1), at1470, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1469)), at1470, "not integer")?;
                refuse(below(x1469, 1), at1470, "below 1")?;
            }
            "refused" => {
                refuse(!(x1469.is_array()), at1470, "not array")?;
                refuse(items_above(x1469, 1024), at1470, "more than 1024 items")?;
                for (i, x1471) in x1469.as_array().into_iter().flatten().enumerate() {
                    let at1472 = &At::Index(at1470, i);
                    check_template_target_refusal(x1471, at1472)?;
                }
            }
            _ => {
                return at1470.fail("unknown field");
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
    for (k1473, x1474) in v.as_object().into_iter().flatten() {
        let at1475 = &At::Key(at, k1473);
        match k1473.as_str() {
            "fence" => {
                refuse(!(is_integer(x1474)), at1475, "not integer")?;
                refuse(below(x1474, 1), at1475, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1474)), at1475, "not integer")?;
                refuse(below(x1474, 1), at1475, "below 1")?;
            }
            "templates" => {
                refuse(!(x1474.is_array()), at1475, "not array")?;
                refuse(items_above(x1474, 1024), at1475, "more than 1024 items")?;
                for (i, x1476) in x1474.as_array().into_iter().flatten().enumerate() {
                    let at1477 = &At::Index(at1475, i);
                    check_registered_template_ref(x1476, at1477)?;
                }
            }
            "toolkits" => {
                refuse(!(x1474.is_array()), at1475, "not array")?;
                refuse(items_above(x1474, 8192), at1475, "more than 8192 items")?;
                for (i, x1478) in x1474.as_array().into_iter().flatten().enumerate() {
                    let at1479 = &At::Index(at1475, i);
                    check_pushed_toolkit(x1478, at1479)?;
                }
            }
            "tools" => {
                refuse(!(x1474.is_array()), at1475, "not array")?;
                refuse(items_above(x1474, 256), at1475, "more than 256 items")?;
                for (i, x1480) in x1474.as_array().into_iter().flatten().enumerate() {
                    let at1481 = &At::Index(at1475, i);
                    check_tools_image(x1480, at1481)?;
                }
            }
            "kernels" => {
                refuse(!(x1474.is_array()), at1475, "not array")?;
                refuse(items_above(x1474, 256), at1475, "more than 256 items")?;
                for (i, x1482) in x1474.as_array().into_iter().flatten().enumerate() {
                    let at1483 = &At::Index(at1475, i);
                    check_tools_kernel(x1482, at1483)?;
                }
            }
            _ => {
                return at1475.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1484, x1485) in v.as_object().into_iter().flatten() {
        let at1486 = &At::Key(at, k1484);
        match k1484.as_str() {
            "artifact_id" => {
                check_artifact_id(x1485, at1486)?;
            }
            "reason" => {
                refuse(!(x1485.is_string()), at1486, "not string")?;
                refuse(
                    !(matches!(
                        x1485.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1486,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1486.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1487, x1488) in v.as_object().into_iter().flatten() {
        let at1489 = &At::Key(at, k1487);
        match k1487.as_str() {
            "release" => {
                check_tools_release_name(x1488, at1489)?;
            }
            "image" => {
                check_tools_image(x1488, at1489)?;
            }
            "kernel" => {
                check_tools_kernel(x1488, at1489)?;
            }
            _ => {
                return at1489.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1490, x1491) in v.as_object().into_iter().flatten() {
        let at1492 = &At::Key(at, k1490);
        match k1490.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1491)), at1492, "not integer")?;
                refuse(below(x1491, 1), at1492, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1491)), at1492, "not integer")?;
                refuse(below(x1491, 1), at1492, "below 1")?;
            }
            _ => {
                return at1492.fail("unknown field");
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
    for (k1493, x1494) in v.as_object().into_iter().flatten() {
        let at1495 = &At::Key(at, k1493);
        match k1493.as_str() {
            "tenant_id" => {
                check_tenant_id(x1494, at1495)?;
            }
            "archived" => {
                refuse(!(is_integer(x1494)), at1495, "not integer")?;
                refuse(below(x1494, 1), at1495, "below 1")?;
            }
            _ => {
                return at1495.fail("unknown field");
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
    for (k1496, x1497) in v.as_object().into_iter().flatten() {
        let at1498 = &At::Key(at, k1496);
        match k1496.as_str() {
            "tenant_id" => {
                check_tenant_id(x1497, at1498)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 0), at1498, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1497, at1498)?;
            }
            "revoked" => {
                refuse(!(x1497.is_boolean()), at1498, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1497, at1498)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 0), at1498, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 0), at1498, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1497, at1498)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 0), at1498, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1497.is_number()), at1498, "not number")?;
                refuse(below(x1497, 0), at1498, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1497, at1498)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 0), at1498, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1497, at1498)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 1), at1498, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 1), at1498, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 1), at1498, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1497, at1498)?;
            }
            "max_class" => {
                check_sandbox_class(x1497, at1498)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1497, at1498)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1497, at1498)?;
            }
            "virt" => {
                check_tenant_virt(x1497, at1498)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1497, at1498)?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 1), at1498, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
            }
            _ => {
                return at1498.fail("unknown field");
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
    for (k1499, x1500) in v.as_object().into_iter().flatten() {
        let at1501 = &At::Key(at, k1499);
        match k1499.as_str() {
            "epoch" => {
                check_feed_epoch(x1500, at1501)?;
            }
            "revision" => {
                refuse(!(is_integer(x1500)), at1501, "not integer")?;
                refuse(below(x1500, 0), at1501, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1500)), at1501, "not integer")?;
                refuse(below(x1500, 0), at1501, "below 0")?;
            }
            "policies" => {
                refuse(!(x1500.is_array()), at1501, "not array")?;
                for (i, x1502) in x1500.as_array().into_iter().flatten().enumerate() {
                    let at1503 = &At::Index(at1501, i);
                    check_tenant_policy(x1502, at1503)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1500.is_array()), at1501, "not array")?;
                for (i, x1504) in x1500.as_array().into_iter().flatten().enumerate() {
                    let at1505 = &At::Index(at1501, i);
                    check_store_warm_profile(x1504, at1505)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1500.is_array()), at1501, "not array")?;
                for (i, x1506) in x1500.as_array().into_iter().flatten().enumerate() {
                    let at1507 = &At::Index(at1501, i);
                    check_warm_template_view(x1506, at1507)?;
                }
            }
            _ => {
                return at1501.fail("unknown field");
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
    for (k1508, x1509) in v.as_object().into_iter().flatten() {
        let at1510 = &At::Key(at, k1508);
        match k1508.as_str() {
            "tenant_id" => {
                check_tenant_id(x1509, at1510)?;
            }
            "name" => {
                check_tenant_name(x1509, at1510)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1509)), at1510, "not integer")?;
            }
            _ => {
                return at1510.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1511, x1512) in v.as_object().into_iter().flatten() {
        let at1513 = &At::Key(at, k1511);
        match k1511.as_str() {
            "name" => {
                check_tenant_name(x1512, at1513)?;
            }
            _ => {
                return at1513.fail("unknown field");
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
    for (k1514, x1515) in v.as_object().into_iter().flatten() {
        let at1516 = &At::Key(at, k1514);
        match k1514.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1515) || x1515.is_null()),
                    at1516,
                    "not integer or null",
                )?;
                refuse(below(x1515, 1), at1516, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1515) || x1515.is_null()),
                    at1516,
                    "not integer or null",
                )?;
                refuse(below(x1515, 1), at1516, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1515)), at1516, "not integer")?;
                refuse(below(x1515, 1), at1516, "below 1")?;
                refuse(above(x1515, 3600), at1516, "above 3600")?;
            }
            _ => {
                return at1516.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1517, x1518) in v.as_object().into_iter().flatten() {
        let at1519 = &At::Key(at, k1517);
        match k1517.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1518, at1519)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1518, at1519)?;
            }
            _ => {
                return at1519.fail("unknown field");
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
    for (k1520, x1521) in v.as_object().into_iter().flatten() {
        let at1522 = &At::Key(at, k1520);
        match k1520.as_str() {
            "hosts" => {
                refuse(!(x1521.is_array()), at1522, "not array")?;
                refuse(items_above(x1521, 256), at1522, "more than 256 items")?;
                refuse(!unique(x1521), at1522, "items repeat")?;
                for (i, x1523) in x1521.as_array().into_iter().flatten().enumerate() {
                    let at1524 = &At::Index(at1522, i);
                    check_toolkit_host(x1523, at1524)?;
                }
            }
            _ => {
                return at1522.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1525, x1526) in v.as_object().into_iter().flatten() {
        let at1527 = &At::Key(at, k1525);
        match k1525.as_str() {
            "tenant_id" => {
                check_tenant_id(x1526, at1527)?;
            }
            "pushed" => {
                refuse(!(x1526.is_boolean()), at1527, "not boolean")?;
            }
            _ => {
                return at1527.fail("unknown field");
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
    for (k1528, x1529) in v.as_object().into_iter().flatten() {
        let at1530 = &At::Key(at, k1528);
        match k1528.as_str() {
            "operation_id" => {
                check_operation_id(x1529, at1530)?;
            }
            "holder" => {
                refuse(!(x1529.is_string()), at1530, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1529)), at1530, "not integer")?;
                refuse(below(x1529, 1), at1530, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1529, at1530)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1529)), at1530, "not integer")?;
                refuse(below(x1529, 1), at1530, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1529, at1530)?;
            }
            "origin" => {
                refuse(!(x1529.is_string()), at1530, "not string")?;
                refuse(chars_below(x1529, 1), at1530, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1529, 256),
                    at1530,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1530.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1531, x1532) in v.as_object().into_iter().flatten() {
        let at1533 = &At::Key(at, k1531);
        match k1531.as_str() {
            "description" => {
                refuse(!(x1532.is_string()), at1533, "not string")?;
                refuse(
                    chars_above(x1532, 1024),
                    at1533,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1532, at1533)?;
            }
            "pushed" => {
                refuse(!(x1532.is_boolean()), at1533, "not boolean")?;
            }
            _ => {
                return at1533.fail("unknown field");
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
    for (k1534, x1535) in v.as_object().into_iter().flatten() {
        let at1536 = &At::Key(at, k1534);
        match k1534.as_str() {
            "system" => {
                refuse(!(x1535.is_string()), at1536, "not string")?;
                refuse(
                    !(matches!(x1535.as_str(), Some("linux" | "windows" | "macos"))),
                    at1536,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1535.is_string()), at1536, "not string")?;
                refuse(
                    !(matches!(x1535.as_str(), Some("x86_64" | "aarch64"))),
                    at1536,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1535.is_string()), at1536, "not string")?;
                refuse(
                    !(matches!(x1535.as_str(), Some("plain" | "envd" | "agent"))),
                    at1536,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1535, at1536)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1535)), at1536, "not integer")?;
                refuse(below(x1535, 1), at1536, "below 1")?;
            }
            "format" => {
                refuse(!(x1535.is_string()), at1536, "not string")?;
                refuse(
                    !(matches!(x1535.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1536,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1535.is_string()), at1536, "not string")?;
                refuse(
                    !fits(&RE_5, x1535),
                    at1536,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1535, at1536)?;
            }
            "envd_version" => {
                check_envd_version(x1535, at1536)?;
            }
            "envd_commit" => {
                refuse(!(x1535.is_string()), at1536, "not string")?;
                refuse(
                    !fits(&RE_27, x1535),
                    at1536,
                    "does not match ^[0-9a-f]{40}$",
                )?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1535)), at1536, "not integer")?;
                refuse(below(x1535, 1), at1536, "below 1")?;
            }
            "copy" => {
                refuse(!(x1535.is_string()), at1536, "not string")?;
                refuse(!fits(&RE_4, x1535), at1536, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1536.fail("unknown field");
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
    for (k1537, x1538) in v.as_object().into_iter().flatten() {
        let at1539 = &At::Key(at, k1537);
        match k1537.as_str() {
            "architecture" => {
                refuse(!(x1538.is_string()), at1539, "not string")?;
                refuse(
                    !(matches!(x1538.as_str(), Some("x86_64" | "aarch64"))),
                    at1539,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1538.is_string()), at1539, "not string")?;
                refuse(
                    !(matches!(x1538.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1539,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1538, at1539)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1538)), at1539, "not integer")?;
                refuse(below(x1538, 1), at1539, "below 1")?;
            }
            "release" => {
                refuse(!(x1538.is_string()), at1539, "not string")?;
                refuse(chars_below(x1538, 1), at1539, "shorter than 1 characters")?;
                refuse(chars_above(x1538, 64), at1539, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_28, x1538),
                    at1539,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1538)), at1539, "not integer")?;
                refuse(below(x1538, 1), at1539, "below 1")?;
            }
            "copy" => {
                refuse(!(x1538.is_string()), at1539, "not string")?;
                refuse(!fits(&RE_4, x1538), at1539, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1539.fail("unknown field");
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
    for (k1540, x1541) in v.as_object().into_iter().flatten() {
        let at1542 = &At::Key(at, k1540);
        match k1540.as_str() {
            "name" => {
                check_tools_release_name(x1541, at1542)?;
            }
            "state" => {
                check_tools_release_state(x1541, at1542)?;
            }
            "images" => {
                refuse(!(x1541.is_array()), at1542, "not array")?;
                refuse(items_below(x1541, 1), at1542, "fewer than 1 items")?;
                refuse(items_above(x1541, 16), at1542, "more than 16 items")?;
                for (i, x1543) in x1541.as_array().into_iter().flatten().enumerate() {
                    let at1544 = &At::Index(at1542, i);
                    check_tools_image(x1543, at1544)?;
                }
            }
            "kernels" => {
                refuse(!(x1541.is_array()), at1542, "not array")?;
                refuse(items_above(x1541, 8), at1542, "more than 8 items")?;
                for (i, x1545) in x1541.as_array().into_iter().flatten().enumerate() {
                    let at1546 = &At::Index(at1542, i);
                    check_tools_kernel(x1545, at1546)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1541)), at1542, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1541)), at1542, "not integer")?;
                refuse(below(x1541, 1), at1542, "below 1")?;
            }
            _ => {
                return at1542.fail("unknown field");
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
    for (k1547, x1548) in v.as_object().into_iter().flatten() {
        let at1549 = &At::Key(at, k1547);
        match k1547.as_str() {
            "origin_id" => {
                check_origin_id(x1548, at1549)?;
            }
            "images" => {
                refuse(!(x1548.is_array()), at1549, "not array")?;
                refuse(items_below(x1548, 1), at1549, "fewer than 1 items")?;
                refuse(items_above(x1548, 16), at1549, "more than 16 items")?;
                for (i, x1550) in x1548.as_array().into_iter().flatten().enumerate() {
                    let at1551 = &At::Index(at1549, i);
                    check_tools_image(x1550, at1551)?;
                }
            }
            "kernels" => {
                refuse(!(x1548.is_array()), at1549, "not array")?;
                refuse(items_above(x1548, 8), at1549, "more than 8 items")?;
                for (i, x1552) in x1548.as_array().into_iter().flatten().enumerate() {
                    let at1553 = &At::Index(at1549, i);
                    check_tools_kernel(x1552, at1553)?;
                }
            }
            _ => {
                return at1549.fail("unknown field");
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
    for (k1554, x1555) in v.as_object().into_iter().flatten() {
        let at1556 = &At::Key(at, k1554);
        match k1554.as_str() {
            "releases" => {
                refuse(!(x1555.is_array()), at1556, "not array")?;
                refuse(items_above(x1555, 4096), at1556, "more than 4096 items")?;
                for (i, x1557) in x1555.as_array().into_iter().flatten().enumerate() {
                    let at1558 = &At::Index(at1556, i);
                    check_tools_release(x1557, at1558)?;
                }
            }
            _ => {
                return at1556.fail("unknown field");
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
    for (k1559, x1560) in v.as_object().into_iter().flatten() {
        let at1561 = &At::Key(at, k1559);
        match k1559.as_str() {
            "operation_id" => {
                refuse(!(x1560.is_string()), at1561, "not string")?;
                refuse(!fits(&RE_4, x1560), at1561, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1560.is_string()), at1561, "not string")?;
                refuse(!fits(&RE_4, x1560), at1561, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1560)), at1561, "not integer")?;
                refuse(below(x1560, 0), at1561, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1560, at1561)?;
            }
            "env" => {
                refuse(!(x1560.is_object()), at1561, "not object")?;
                refuse(fields_above(x1560, 128), at1561, "more than 128 fields")?;
                for (k1562, x1563) in x1560.as_object().into_iter().flatten() {
                    let at1564 = &At::Key(at1561, k1562);
                    refuse(!(x1563.is_string()), at1564, "not string")?;
                    refuse(
                        chars_above(x1563, 32768),
                        at1564,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1560.is_array()), at1561, "not array")?;
                refuse(items_above(x1560, 128), at1561, "more than 128 items")?;
                refuse(!unique(x1560), at1561, "items repeat")?;
                for (i, x1565) in x1560.as_array().into_iter().flatten().enumerate() {
                    let at1566 = &At::Index(at1561, i);
                    refuse(!(x1565.is_string()), at1566, "not string")?;
                    refuse(
                        chars_above(x1565, 256),
                        at1566,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1560)), at1561, "not integer")?;
                refuse(below(x1560, 0), at1561, "below 0")?;
                refuse(above(x1560, 4294967294), at1561, "above 4294967294")?;
            }
            _ => {
                return at1561.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1567, x1568) in v.as_object().into_iter().flatten() {
        let at1569 = &At::Key(at, k1567);
        match k1567.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1568)), at1569, "not integer")?;
                refuse(below(x1568, 1), at1569, "below 1")?;
                refuse(above(x1568, 32), at1569, "above 32")?;
            }
            _ => {
                return at1569.fail("unknown field");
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
    for (k1570, x1571) in v.as_object().into_iter().flatten() {
        let at1572 = &At::Key(at, k1570);
        match k1570.as_str() {
            "tenant_id" => {
                check_tenant_id(x1571, at1572)?;
            }
            "operation_id" => {
                check_operation_id(x1571, at1572)?;
            }
            "source" => {
                check_warm_source(x1571, at1572)?;
            }
            "key" => {
                check_warm_key(x1571, at1572)?;
            }
            _ => {
                return at1572.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1573, x1574) in v.as_object().into_iter().flatten() {
        let at1575 = &At::Key(at, k1573);
        match k1573.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1574, at1575)?;
            }
            _ => {
                return at1575.fail("unknown field");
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
    for (k1576, x1577) in v.as_object().into_iter().flatten() {
        let at1578 = &At::Key(at, k1576);
        match k1576.as_str() {
            "reason" => {
                refuse(!(x1577.is_string()), at1578, "not string")?;
                refuse(
                    !(matches!(
                        x1577.as_str(),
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
                    at1578,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1577.is_string()), at1578, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1577)), at1578, "not integer")?;
            }
            _ => {
                return at1578.fail("unknown field");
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
    for (k1579, x1580) in v.as_object().into_iter().flatten() {
        let at1581 = &At::Key(at, k1579);
        match k1579.as_str() {
            "state" => {
                check_warm_resolution_state(x1580, at1581)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1580, at1581).is_ok())
                    + usize::from(x1580.is_null());
                refuse(
                    matched != 1,
                    at1581,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1580.is_string()), at1581, "not string")?;
            }
            _ => {
                return at1581.fail("unknown field");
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
    for (k1582, x1583) in v.as_object().into_iter().flatten() {
        let at1584 = &At::Key(at, k1582);
        match k1582.as_str() {
            "tenant_id" => {
                check_tenant_id(x1583, at1584)?;
            }
            "source" => {
                check_warm_source(x1583, at1584)?;
            }
            _ => {
                return at1584.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1585, x1586) in v.as_object().into_iter().flatten() {
        let at1587 = &At::Key(at, k1585);
        match k1585.as_str() {
            "kind" => {
                refuse(!(x1586.is_string()), at1587, "not string")?;
                refuse(
                    !(matches!(x1586.as_str(), Some("restore"))),
                    at1587,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1586.is_string()), at1587, "not string")?;
                refuse(chars_below(x1586, 1), at1587, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1586, 256),
                    at1587,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1587.fail("unknown field");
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
    for (k1588, x1589) in v.as_object().into_iter().flatten() {
        let at1590 = &At::Key(at, k1588);
        match k1588.as_str() {
            "tenant_id" => {
                check_tenant_id(x1589, at1590)?;
            }
            "sandbox_ids" => {
                refuse(!(x1589.is_array()), at1590, "not array")?;
                refuse(items_below(x1589, 1), at1590, "fewer than 1 items")?;
                refuse(items_above(x1589, 64), at1590, "more than 64 items")?;
                refuse(!unique(x1589), at1590, "items repeat")?;
                for (i, x1591) in x1589.as_array().into_iter().flatten().enumerate() {
                    let at1592 = &At::Index(at1590, i);
                    check_sandbox_id(x1591, at1592)?;
                }
            }
            _ => {
                return at1590.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1593, x1594) in v.as_object().into_iter().flatten() {
        let at1595 = &At::Key(at, k1593);
        match k1593.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1594, at1595)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1594, at1595)?;
            }
            _ => {
                return at1595.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1596, x1597) in v.as_object().into_iter().flatten() {
        let at1598 = &At::Key(at, k1596);
        match k1596.as_str() {
            "results" => {
                refuse(!(x1597.is_array()), at1598, "not array")?;
                for (i, x1599) in x1597.as_array().into_iter().flatten().enumerate() {
                    let at1600 = &At::Index(at1598, i);
                    check_warm_stock_kill_result(x1599, at1600)?;
                }
            }
            _ => {
                return at1598.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1601, x1602) in v.as_object().into_iter().flatten() {
        let at1603 = &At::Key(at, k1601);
        match k1601.as_str() {
            "sandboxes" => {
                refuse(!(x1602.is_array()), at1603, "not array")?;
                refuse(items_above(x1602, 1024), at1603, "more than 1024 items")?;
                for (i, x1604) in x1602.as_array().into_iter().flatten().enumerate() {
                    let at1605 = &At::Index(at1603, i);
                    check_warm_stock_listed(x1604, at1605)?;
                }
            }
            "truncated" => {
                refuse(!(x1602.is_boolean()), at1603, "not boolean")?;
            }
            _ => {
                return at1603.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1606, x1607) in v.as_object().into_iter().flatten() {
        let at1608 = &At::Key(at, k1606);
        match k1606.as_str() {
            "tenant_id" => {
                check_tenant_id(x1607, at1608)?;
            }
            "key" => {
                check_warm_key(x1607, at1608)?;
            }
            _ => {
                return at1608.fail("unknown field");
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
    for (k1609, x1610) in v.as_object().into_iter().flatten() {
        let at1611 = &At::Key(at, k1609);
        match k1609.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1610, at1611)?;
            }
            "node" => {
                check_node_id(x1610, at1611)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1610)), at1611, "not integer")?;
                refuse(below(x1610, 0), at1611, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1610.is_boolean()), at1611, "not boolean")?;
            }
            _ => {
                return at1611.fail("unknown field");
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
    for (k1612, x1613) in v.as_object().into_iter().flatten() {
        let at1614 = &At::Key(at, k1612);
        match k1612.as_str() {
            "tenant_id" => {
                check_tenant_id(x1613, at1614)?;
            }
            "template" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(chars_below(x1613, 1), at1614, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1613, 256),
                    at1614,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1613, at1614)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1613, at1614).is_ok())
                    + usize::from(x1613.is_null());
                refuse(
                    matched != 1,
                    at1614,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1614.fail("unknown field");
            }
        }
    }
    Ok(())
}

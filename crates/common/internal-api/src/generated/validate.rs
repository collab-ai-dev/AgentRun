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
        "DiskVersion" => check_disk_version,
        "DiskVersionAmend" => check_disk_version_amend,
        "DiskVersionDurability" => check_disk_version_durability,
        "DiskVersionId" => check_disk_version_id,
        "DiskVersionLabels" => check_disk_version_labels,
        "DiskVersionPage" => check_disk_version_page,
        "DiskVersionRules" => check_disk_version_rules,
        "DiskVersionTake" => check_disk_version_take,
        "DiskVersionUploadRefused" => check_disk_version_upload_refused,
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
        "NodeDiskVersionAmendRequest" => check_node_disk_version_amend_request,
        "NodeDiskVersionDeleteRequest" => check_node_disk_version_delete_request,
        "NodeDiskVersionRulesRequest" => check_node_disk_version_rules_request,
        "NodeDiskVersionTakeRequest" => check_node_disk_version_take_request,
        "NodeDiskVersions" => check_node_disk_versions,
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
        "NodeKeptVersions" => check_node_kept_versions,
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
    "DiskVersion",
    "DiskVersionAmend",
    "DiskVersionDurability",
    "DiskVersionId",
    "DiskVersionLabels",
    "DiskVersionPage",
    "DiskVersionRules",
    "DiskVersionTake",
    "DiskVersionUploadRefused",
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
    "NodeDiskVersionAmendRequest",
    "NodeDiskVersionDeleteRequest",
    "NodeDiskVersionRulesRequest",
    "NodeDiskVersionTakeRequest",
    "NodeDiskVersions",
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
    "NodeKeptVersions",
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
    ("DiskVersionDurability", &["local", "uploading", "durable"]),
    ("DiskVersionUploadRefused", &["over_quota", "failed"]),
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
        &RE_23, &RE_24, &RE_25, &RE_26, &RE_27, &RE_28, &RE_29, &RE_30, &RE_31,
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

impl Validated for models::DiskVersion {
    const NAME: &'static str = "DiskVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version(value, &At::Root)
    }
}

impl Validated for models::DiskVersionAmend {
    const NAME: &'static str = "DiskVersionAmend";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_amend(value, &At::Root)
    }
}

impl Validated for models::DiskVersionDurability {
    const NAME: &'static str = "DiskVersionDurability";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_durability(value, &At::Root)
    }
}

impl Validated for models::DiskVersionPage {
    const NAME: &'static str = "DiskVersionPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_page(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRules {
    const NAME: &'static str = "DiskVersionRules";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_rules(value, &At::Root)
    }
}

impl Validated for models::DiskVersionTake {
    const NAME: &'static str = "DiskVersionTake";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_take(value, &At::Root)
    }
}

impl Validated for models::DiskVersionUploadRefused {
    const NAME: &'static str = "DiskVersionUploadRefused";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_upload_refused(value, &At::Root)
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

impl Validated for models::NodeDiskVersionAmendRequest {
    const NAME: &'static str = "NodeDiskVersionAmendRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_disk_version_amend_request(value, &At::Root)
    }
}

impl Validated for models::NodeDiskVersionDeleteRequest {
    const NAME: &'static str = "NodeDiskVersionDeleteRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_disk_version_delete_request(value, &At::Root)
    }
}

impl Validated for models::NodeDiskVersionRulesRequest {
    const NAME: &'static str = "NodeDiskVersionRulesRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_disk_version_rules_request(value, &At::Root)
    }
}

impl Validated for models::NodeDiskVersionTakeRequest {
    const NAME: &'static str = "NodeDiskVersionTakeRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_disk_version_take_request(value, &At::Root)
    }
}

impl Validated for models::NodeDiskVersions {
    const NAME: &'static str = "NodeDiskVersions";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_disk_versions(value, &At::Root)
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

impl Validated for models::NodeKeptVersions {
    const NAME: &'static str = "NodeKeptVersions";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_kept_versions(value, &At::Root)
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
    Regex::new(r"^dv1-ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}-[0-9a-f]{32}$").ok()
});
static RE_6: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$").ok()
});
static RE_7: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f-]+$").ok());
static RE_8: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^/").ok());
static RE_9: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_-]{0,63}$").ok());
static RE_10: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").ok());
static RE_11: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9._-]{1,64}$").ok());
static RE_12: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$").ok());
static RE_13: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$").ok());
static RE_14: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9.-]*$").ok());
static RE_15: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$").ok());
static RE_16: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,18}$").ok());
static RE_17: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z0-9]{8}$").ok());
static RE_18: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^(objects|roots)/").ok());
static RE_19: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$").ok()
});
static RE_20: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})$").ok()
});
static RE_21: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[1-9][0-9]{0,19}$").ok());
static RE_22: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
static RE_23: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}$").ok());
static RE_24: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").ok());
static RE_25: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,127}$").ok());
static RE_26: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(0|[1-9][0-9]{0,19})$").ok());
static RE_27: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$").ok());
static RE_28: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{40}$").ok());
static RE_29: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9A-Za-z._+-]+$").ok());
static RE_30: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]{0,63}$").ok());
static RE_31: LazyLock<Option<Regex>> =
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

fn check_disk_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "id"), at, "missing field id")?;
    refuse(missing(v, "sequence"), at, "missing field sequence")?;
    refuse(missing(v, "taken_at_ms"), at, "missing field taken_at_ms")?;
    refuse(missing(v, "labels"), at, "missing field labels")?;
    refuse(missing(v, "keep"), at, "missing field keep")?;
    refuse(missing(v, "durability"), at, "missing field durability")?;
    for (k187, x188) in v.as_object().into_iter().flatten() {
        let at189 = &At::Key(at, k187);
        match k187.as_str() {
            "id" => {
                check_disk_version_id(x188, at189)?;
            }
            "sequence" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 0), at189, "below 0")?;
            }
            "taken_at_ms" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 0), at189, "below 0")?;
            }
            "data_disk_bytes" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
            }
            "root_disk_bytes" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 1), at189, "below 1")?;
            }
            "labels" => {
                check_disk_version_labels(x188, at189)?;
            }
            "keep" => {
                refuse(!(x188.is_boolean()), at189, "not boolean")?;
            }
            "durability" => {
                check_disk_version_durability(x188, at189)?;
            }
            "expires_at_ms" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 0), at189, "below 0")?;
            }
            "upload_refused" => {
                check_disk_version_upload_refused(x188, at189)?;
            }
            _ => {
                return at189.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_amend(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k190, x191) in v.as_object().into_iter().flatten() {
        let at192 = &At::Key(at, k190);
        match k190.as_str() {
            "labels" => {
                check_disk_version_labels(x191, at192)?;
            }
            "keep" => {
                refuse(!(x191.is_boolean()), at192, "not boolean")?;
            }
            "durable" => {
                refuse(!(x191.is_boolean()), at192, "not boolean")?;
            }
            "expires_after_secs" => {
                refuse(!(is_integer(x191)), at192, "not integer")?;
                refuse(below(x191, 0), at192, "below 0")?;
                refuse(above(x191, 3153600000), at192, "above 3153600000")?;
            }
            _ => {
                return at192.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_durability(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("local" | "uploading" | "durable"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_version_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_5, v),
        at,
        "does not match ^dv1-ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}-[0-9a-f]{32}$",
    )?;
    Ok(())
}

fn check_disk_version_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 16), at, "more than 16 fields")?;
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        refuse(!(x194.is_string()), at195, "not string")?;
        refuse(chars_above(x194, 128), at195, "longer than 128 characters")?;
    }
    Ok(())
}

fn check_disk_version_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    refuse(missing(v, "rules"), at, "missing field rules")?;
    refuse(
        missing(v, "versions_bytes"),
        at,
        "missing field versions_bytes",
    )?;
    refuse(missing(v, "layers"), at, "missing field layers")?;
    for (k196, x197) in v.as_object().into_iter().flatten() {
        let at198 = &At::Key(at, k196);
        match k196.as_str() {
            "versions" => {
                refuse(!(x197.is_array()), at198, "not array")?;
                for (i, x199) in x197.as_array().into_iter().flatten().enumerate() {
                    let at200 = &At::Index(at198, i);
                    check_disk_version(x199, at200)?;
                }
            }
            "next_cursor" => {
                refuse(!(x197.is_string()), at198, "not string")?;
                refuse(chars_below(x197, 1), at198, "shorter than 1 characters")?;
                refuse(chars_above(x197, 20), at198, "longer than 20 characters")?;
            }
            "rules" => {
                check_disk_version_rules(x197, at198)?;
            }
            "versions_bytes" => {
                refuse(!(is_integer(x197)), at198, "not integer")?;
                refuse(below(x197, 0), at198, "below 0")?;
            }
            "layers" => {
                refuse(!(is_integer(x197)), at198, "not integer")?;
                refuse(below(x197, 0), at198, "below 0")?;
            }
            _ => {
                return at198.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_rules(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k201, x202) in v.as_object().into_iter().flatten() {
        let at203 = &At::Key(at, k201);
        match k201.as_str() {
            "keep_last_count" => {
                refuse(!(is_integer(x202)), at203, "not integer")?;
                refuse(below(x202, 1), at203, "below 1")?;
                refuse(above(x202, 4294967295), at203, "above 4294967295")?;
            }
            "keep_last_secs" => {
                refuse(!(is_integer(x202)), at203, "not integer")?;
                refuse(below(x202, 1), at203, "below 1")?;
            }
            "max_bytes" => {
                refuse(!(is_integer(x202)), at203, "not integer")?;
                refuse(below(x202, 1), at203, "below 1")?;
            }
            _ => {
                return at203.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_take(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k204, x205) in v.as_object().into_iter().flatten() {
        let at206 = &At::Key(at, k204);
        match k204.as_str() {
            "labels" => {
                check_disk_version_labels(x205, at206)?;
            }
            "keep" => {
                refuse(!(x205.is_boolean()), at206, "not boolean")?;
            }
            "durable" => {
                refuse(!(x205.is_boolean()), at206, "not boolean")?;
            }
            "expires_after_secs" => {
                refuse(!(is_integer(x205)), at206, "not integer")?;
                refuse(below(x205, 1), at206, "below 1")?;
                refuse(above(x205, 3153600000), at206, "above 3153600000")?;
            }
            "root" => {
                refuse(!(x205.is_boolean()), at206, "not boolean")?;
            }
            _ => {
                return at206.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_upload_refused(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("over_quota" | "failed"))),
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
    for (k207, x208) in v.as_object().into_iter().flatten() {
        let at209 = &At::Key(at, k207);
        match k207.as_str() {
            "outcome" => {
                check_ended_run_outcome(x208, at209)?;
            }
            _ => {
                return at209.fail("unknown field");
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
    for (k210, x211) in v.as_object().into_iter().flatten() {
        let at212 = &At::Key(at, k210);
        match k210.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x211, at212)?;
            }
            "tenancy" => {
                check_tenancy(x211, at212)?;
            }
            "kill_operation_id" => {
                let matched = usize::from(check_operation_id(x211, at212).is_ok())
                    + usize::from(x211.is_null());
                refuse(
                    matched != 1,
                    at212,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "commit_may_land" => {
                refuse(!(x211.is_boolean()), at212, "not boolean")?;
            }
            _ => {
                return at212.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_envd_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_6, v),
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
    for (k213, x214) in v.as_object().into_iter().flatten() {
        let at215 = &At::Key(at, k213);
        match k213.as_str() {
            "epoch" => {
                refuse(!(x214.is_string()), at215, "not string")?;
                refuse(!fits(&RE_4, x214), at215, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x214)), at215, "not integer")?;
                refuse(below(x214, 0), at215, "below 0")?;
            }
            "names" => {
                refuse(!(x214.is_array()), at215, "not array")?;
                refuse(items_above(x214, 128), at215, "more than 128 items")?;
                for (i, x216) in x214.as_array().into_iter().flatten().enumerate() {
                    let at217 = &At::Index(at215, i);
                    refuse(!(x216.is_string()), at217, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x214.is_boolean()), at215, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x214.is_boolean()), at215, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x214.is_boolean()), at215, "not boolean")?;
            }
            "envd_pending" => {
                refuse(!(x214.is_boolean()), at215, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x214.is_string()), at215, "not string")?;
                refuse(!fits(&RE_4, x214), at215, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x214.is_string()), at215, "not string")?;
                refuse(
                    chars_above(x214, 4096),
                    at215,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x214)), at215, "not integer")?;
                refuse(below(x214, 0), at215, "below 0")?;
                refuse(above(x214, 4294967294), at215, "above 4294967294")?;
            }
            _ => {
                return at215.fail("unknown field");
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
    for (k218, x219) in v.as_object().into_iter().flatten() {
        let at220 = &At::Key(at, k218);
        match k218.as_str() {
            "node_id" => {
                check_node_id(x219, at220)?;
            }
            "instance_uid" => {
                check_instance_uid(x219, at220)?;
            }
            "state" => {
                check_evacuation_state(x219, at220)?;
            }
            "started_at" => {
                refuse(!(is_integer(x219)), at220, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x219)), at220, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x219, at220)?;
            }
            "updated_at" => {
                refuse(!(is_integer(x219)), at220, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x219)), at220, "not integer")?;
                refuse(below(x219, 0), at220, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x219, at220).is_ok())
                    + usize::from(x219.is_null());
                refuse(
                    matched != 1,
                    at220,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x219, at220).is_ok())
                    + usize::from(x219.is_null());
                refuse(
                    matched != 1,
                    at220,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x219.is_array()), at220, "not array")?;
                refuse(items_above(x219, 1024), at220, "more than 1024 items")?;
                for (i, x221) in x219.as_array().into_iter().flatten().enumerate() {
                    let at222 = &At::Index(at220, i);
                    check_evacuation_failure(x221, at222)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x219)), at220, "not integer")?;
                refuse(below(x219, 0), at220, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x219, at220).is_ok())
                    + usize::from(x219.is_null());
                refuse(
                    matched != 1,
                    at220,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at220.fail("unknown field");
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
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x224, at225)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x224, at225)?;
            }
            "reason" => {
                check_migration_reason(x224, at225)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x224, at225).is_ok())
                    + usize::from(x224.is_null());
                refuse(
                    matched != 1,
                    at225,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x224, at225).is_ok())
                    + usize::from(x224.is_null());
                refuse(
                    matched != 1,
                    at225,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
            }
            _ => {
                return at225.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        match k226.as_str() {
            "evacuations" => {
                refuse(!(x227.is_array()), at228, "not array")?;
                for (i, x229) in x227.as_array().into_iter().flatten().enumerate() {
                    let at230 = &At::Index(at228, i);
                    check_evacuation(x229, at230)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x227, at228).is_ok()) + usize::from(x227.is_null());
                refuse(
                    matched != 1,
                    at228,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at228.fail("unknown field");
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
    for (k231, x232) in v.as_object().into_iter().flatten() {
        let at233 = &At::Key(at, k231);
        match k231.as_str() {
            "instance_uid" => {
                check_instance_uid(x232, at233)?;
            }
            "state" => {
                check_evacuation_state(x232, at233)?;
            }
            "started" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, 0), at233, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x232, at233).is_ok())
                    + usize::from(x232.is_null());
                refuse(
                    matched != 1,
                    at233,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x232, at233).is_ok())
                    + usize::from(x232.is_null());
                refuse(
                    matched != 1,
                    at233,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x232.is_array()), at233, "not array")?;
                refuse(items_above(x232, 1024), at233, "more than 1024 items")?;
                for (i, x234) in x232.as_array().into_iter().flatten().enumerate() {
                    let at235 = &At::Index(at233, i);
                    check_evacuation_failure(x234, at235)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x232)), at233, "not integer")?;
                refuse(below(x232, 0), at233, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x232, at233).is_ok())
                    + usize::from(x232.is_null());
                refuse(
                    matched != 1,
                    at233,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at233.fail("unknown field");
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
    for (k236, x237) in v.as_object().into_iter().flatten() {
        let at238 = &At::Key(at, k236);
        match k236.as_str() {
            "node_id" => {
                check_node_id(x237, at238)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x237)), at238, "not integer")?;
                refuse(below(x237, 1), at238, "below 1")?;
                refuse(above(x237, 604800), at238, "above 604800")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x237, at238)?;
            }
            _ => {
                return at238.fail("unknown field");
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
    for (k239, x240) in v.as_object().into_iter().flatten() {
        let at241 = &At::Key(at, k239);
        match k239.as_str() {
            "node_id" => {
                check_node_id(x240, at241)?;
            }
            "instance_uid" => {
                check_instance_uid(x240, at241)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x240)), at241, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x240, at241)?;
            }
            _ => {
                return at241.fail("unknown field");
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
    for (k242, x243) in v.as_object().into_iter().flatten() {
        let at244 = &At::Key(at, k242);
        match k242.as_str() {
            "kind" => {
                refuse(!(x243.is_string()), at244, "not string")?;
                refuse(
                    !(matches!(x243.as_str(), Some("exec"))),
                    at244,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x243.is_array()), at244, "not array")?;
                refuse(items_below(x243, 1), at244, "fewer than 1 items")?;
                refuse(items_above(x243, 256), at244, "more than 256 items")?;
                for (i, x245) in x243.as_array().into_iter().flatten().enumerate() {
                    let at246 = &At::Index(at244, i);
                    refuse(!(x245.is_string()), at246, "not string")?;
                    refuse(chars_below(x245, 1), at246, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x245, 4096),
                        at246,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at244.fail("unknown field");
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
    for (k247, x248) in v.as_object().into_iter().flatten() {
        let at249 = &At::Key(at, k247);
        match k247.as_str() {
            "operations" => {
                refuse(!(x248.is_array()), at249, "not array")?;
                for (i, x250) in x248.as_array().into_iter().flatten().enumerate() {
                    let at251 = &At::Index(at249, i);
                    check_internal_operation_view(x250, at251)?;
                }
            }
            "next" => {
                refuse(
                    !(x248.is_string() || x248.is_null()),
                    at249,
                    "not string or null",
                )?;
            }
            _ => {
                return at249.fail("unknown field");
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
    refuse(!fits(&RE_7, v), at, "does not match ^[0-9a-f-]+$")?;
    Ok(())
}

fn check_flow_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k252, x253) in v.as_object().into_iter().flatten() {
        let at254 = &At::Key(at, k252);
        match k252.as_str() {
            "new_per_sec" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
                refuse(below(x253, 1), at254, "below 1")?;
            }
            "open" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
                refuse(below(x253, 1), at254, "below 1")?;
            }
            _ => {
                return at254.fail("unknown field");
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
    for (k255, x256) in v.as_object().into_iter().flatten() {
        let at257 = &At::Key(at, k255);
        match k255.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x256)), at257, "not integer")?;
                refuse(below(x256, 0), at257, "below 0")?;
                refuse(above(x256, 1000), at257, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x256)), at257, "not integer")?;
                refuse(below(x256, 0), at257, "below 0")?;
                refuse(above(x256, 1000), at257, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x256)), at257, "not integer")?;
                refuse(below(x256, 0), at257, "below 0")?;
                refuse(above(x256, 1000), at257, "above 1000")?;
            }
            _ => {
                return at257.fail("unknown field");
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
    for (k258, x259) in v.as_object().into_iter().flatten() {
        let at260 = &At::Key(at, k258);
        match k258.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x259)), at260, "not integer")?;
                refuse(below(x259, 0), at260, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x259)), at260, "not integer")?;
                refuse(below(x259, 0), at260, "below 0")?;
            }
            "rescued" => {
                refuse(!(x259.is_boolean()), at260, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x259.is_boolean()), at260, "not boolean")?;
            }
            _ => {
                return at260.fail("unknown field");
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
    for (k261, x262) in v.as_object().into_iter().flatten() {
        let at263 = &At::Key(at, k261);
        match k261.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x262)), at263, "not integer")?;
                refuse(below(x262, 0), at263, "below 0")?;
            }
            _ => {
                return at263.fail("unknown field");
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
    for (k264, x265) in v.as_object().into_iter().flatten() {
        let at266 = &At::Key(at, k264);
        match k264.as_str() {
            "pid" => {
                refuse(!(is_integer(x265)), at266, "not integer")?;
                refuse(below(x265, 1), at266, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x265)), at266, "not integer")?;
                refuse(below(x265, 0), at266, "below 0")?;
            }
            "state" => {
                refuse(!(x265.is_string()), at266, "not string")?;
                refuse(chars_above(x265, 1), at266, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x265.is_string()), at266, "not string")?;
                refuse(chars_above(x265, 64), at266, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x265)), at266, "not integer")?;
                refuse(below(x265, 0), at266, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x265)), at266, "not integer")?;
                refuse(below(x265, 0), at266, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x265)), at266, "not integer")?;
                refuse(below(x265, 0), at266, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x265)), at266, "not integer")?;
                refuse(below(x265, -1000), at266, "below -1000")?;
                refuse(above(x265, 1000), at266, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x265.is_string()), at266, "not string")?;
                refuse(chars_above(x265, 256), at266, "longer than 256 characters")?;
            }
            _ => {
                return at266.fail("unknown field");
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
    for (k267, x268) in v.as_object().into_iter().flatten() {
        let at269 = &At::Key(at, k267);
        match k267.as_str() {
            "seq" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "trigger" => {
                refuse(!(x268.is_string()), at269, "not string")?;
                refuse(
                    !(matches!(x268.as_str(), Some("timer" | "event"))),
                    at269,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "truncated" => {
                refuse(!(x268.is_boolean()), at269, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x268, at269)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x268, at269)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x268, at269)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x268, at269)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x268)), at269, "not integer")?;
                refuse(below(x268, 0), at269, "below 0")?;
            }
            "top" => {
                refuse(!(x268.is_array()), at269, "not array")?;
                refuse(items_above(x268, 64), at269, "more than 64 items")?;
                for (i, x270) in x268.as_array().into_iter().flatten().enumerate() {
                    let at271 = &At::Index(at269, i);
                    check_guest_diagnostic_process(x270, at271)?;
                }
            }
            "kills" => {
                refuse(!(x268.is_array()), at269, "not array")?;
                refuse(items_above(x268, 32), at269, "more than 32 items")?;
                for (i, x272) in x268.as_array().into_iter().flatten().enumerate() {
                    let at273 = &At::Index(at269, i);
                    check_guest_oom_kill(x272, at273)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x268.is_array()), at269, "not array")?;
                refuse(items_above(x268, 32), at269, "more than 32 items")?;
                for (i, x274) in x268.as_array().into_iter().flatten().enumerate() {
                    let at275 = &At::Index(at269, i);
                    refuse(!(x274.is_string()), at275, "not string")?;
                    refuse(chars_above(x274, 256), at275, "longer than 256 characters")?;
                }
            }
            _ => {
                return at269.fail("unknown field");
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
    for (k276, x277) in v.as_object().into_iter().flatten() {
        let at278 = &At::Key(at, k276);
        match k276.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x277)), at278, "not integer")?;
                refuse(below(x277, 0), at278, "below 0")?;
            }
            _ => {
                return at278.fail("unknown field");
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
    for (k279, x280) in v.as_object().into_iter().flatten() {
        let at281 = &At::Key(at, k279);
        match k279.as_str() {
            "point" => {
                refuse(!(x280.is_string()), at281, "not string")?;
                refuse(
                    !(matches!(x280.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at281,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x280.is_string()), at281, "not string")?;
                refuse(
                    !(matches!(
                        x280.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at281,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x280.is_string()), at281, "not string")?;
                refuse(
                    !(matches!(
                        x280.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at281,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x280)), at281, "not integer")?;
                refuse(below(x280, 0), at281, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x280)), at281, "not integer")?;
                refuse(below(x280, 0), at281, "below 0")?;
            }
            _ => {
                return at281.fail("unknown field");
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
    for (k282, x283) in v.as_object().into_iter().flatten() {
        let at284 = &At::Key(at, k282);
        match k282.as_str() {
            "egress_mode" => {
                check_egress_mode(x283, at284)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x283)), at284, "not integer")?;
                refuse(below(x283, 1), at284, "below 1")?;
            }
            _ => {
                return at284.fail("unknown field");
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
    for (k285, x286) in v.as_object().into_iter().flatten() {
        let at287 = &At::Key(at, k285);
        match k285.as_str() {
            "pid" => {
                refuse(!(is_integer(x286)), at287, "not integer")?;
                refuse(below(x286, 1), at287, "below 1")?;
            }
            "process" => {
                refuse(!(x286.is_string()), at287, "not string")?;
                refuse(chars_above(x286, 64), at287, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x286)), at287, "not integer")?;
                refuse(below(x286, 0), at287, "below 0")?;
            }
            "scope" => {
                refuse(!(x286.is_string()), at287, "not string")?;
                refuse(
                    !(matches!(x286.as_str(), Some("cgroup" | "guest" | "early"))),
                    at287,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x286)), at287, "not integer")?;
                refuse(below(x286, 0), at287, "below 0")?;
            }
            _ => {
                return at287.fail("unknown field");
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
    for (k288, x289) in v.as_object().into_iter().flatten() {
        let at290 = &At::Key(at, k288);
        match k288.as_str() {
            "name" => {
                refuse(!(x289.is_string()), at290, "not string")?;
                refuse(chars_below(x289, 1), at290, "shorter than 1 characters")?;
                refuse(chars_above(x289, 128), at290, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x289.is_boolean()), at290, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x289)), at290, "not integer")?;
                refuse(below(x289, 0), at290, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x289)), at290, "not integer")?;
                refuse(below(x289, 0), at290, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x289, at290)?;
            }
            _ => {
                return at290.fail("unknown field");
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
    for (k291, x292) in v.as_object().into_iter().flatten() {
        let at293 = &At::Key(at, k291);
        match k291.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x292)), at293, "not integer")?;
                refuse(below(x292, -1), at293, "below -1")?;
                refuse(above(x292, 255), at293, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x292.is_boolean()), at293, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x292.is_boolean()), at293, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x292)), at293, "not integer")?;
                refuse(below(x292, 0), at293, "below 0")?;
            }
            _ => {
                return at293.fail("unknown field");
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
    for (k294, x295) in v.as_object().into_iter().flatten() {
        let at296 = &At::Key(at, k294);
        match k294.as_str() {
            "expect_tenancy" => {
                check_tenancy(x295, at296)?;
            }
            "target" => {
                check_node_instance_key(x295, at296)?;
            }
            "operation_id" => {
                check_operation_id(x295, at296)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x295)), at296, "not integer")?;
            }
            "source_closed" => {
                refuse(!(x295.is_boolean()), at296, "not boolean")?;
            }
            _ => {
                return at296.fail("unknown field");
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
    for (k297, x298) in v.as_object().into_iter().flatten() {
        let at299 = &At::Key(at, k297);
        match k297.as_str() {
            "owner" => {
                check_node_instance_key(x298, at299)?;
            }
            "tenancy" => {
                check_tenancy(x298, at299)?;
            }
            "operation_id" => {
                check_operation_id(x298, at299)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
            }
            _ => {
                return at299.fail("unknown field");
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
    for (k300, x301) in v.as_object().into_iter().flatten() {
        let at302 = &At::Key(at, k300);
        match k300.as_str() {
            "commit" => {
                check_archive_commit_request(x301, at302)?;
            }
            "handoff" => {
                check_handoff_plan(x301, at302)?;
            }
            "peers" => {
                check_peer_held(x301, at302)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            _ => {
                return at302.fail("unknown field");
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
    for (k303, x304) in v.as_object().into_iter().flatten() {
        let at305 = &At::Key(at, k303);
        match k303.as_str() {
            "owner" => {
                check_node_instance_key(x304, at305)?;
            }
            "tenancy" => {
                check_tenancy(x304, at305)?;
            }
            "operation_id" => {
                check_operation_id(x304, at305)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x304, at305)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x304, at305).is_ok())
                    + usize::from(x304.is_null());
                refuse(
                    matched != 1,
                    at305,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x304, at305).is_ok())
                    + usize::from(x304.is_null());
                refuse(
                    matched != 1,
                    at305,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at305.fail("unknown field");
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
    for (k306, x307) in v.as_object().into_iter().flatten() {
        let at308 = &At::Key(at, k306);
        match k306.as_str() {
            "kind" => {
                refuse(!(x307.is_string()), at308, "not string")?;
                refuse(
                    !(matches!(x307.as_str(), Some("paused"))),
                    at308,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at308.fail("unknown field");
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
    for (k309, x310) in v.as_object().into_iter().flatten() {
        let at311 = &At::Key(at, k309);
        match k309.as_str() {
            "migration_id" => {
                check_operation_id(x310, at311)?;
            }
            "target" => {
                check_node_instance_key(x310, at311)?;
            }
            "restore_operation_id" => {
                check_operation_id(x310, at311)?;
            }
            "mode" => {
                check_handoff_mode(x310, at311)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 60), at311, "below 60")?;
                refuse(above(x310, 3600), at311, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 2), at311, "below 2")?;
                refuse(above(x310, 16), at311, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x310)), at311, "not integer")?;
                refuse(below(x310, 1), at311, "below 1")?;
                refuse(above(x310, 86400), at311, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x310, at311)?;
            }
            _ => {
                return at311.fail("unknown field");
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
    for (k312, x313) in v.as_object().into_iter().flatten() {
        let at314 = &At::Key(at, k312);
        match k312.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x313, at314)?;
            }
            "migration_id" => {
                check_operation_id(x313, at314)?;
            }
            "source" => {
                check_node_instance_key(x313, at314)?;
            }
            "artifact_id" => {
                check_artifact_id(x313, at314)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x313, at314)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x313, at314)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x313) || x313.is_null()),
                    at314,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x313, at314).is_ok())
                    + usize::from(x313.is_null());
                refuse(
                    matched != 1,
                    at314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
            }
            "attempts" => {
                refuse(!(x313.is_array()), at314, "not array")?;
                for (i, x315) in x313.as_array().into_iter().flatten().enumerate() {
                    let at316 = &At::Index(at314, i);
                    check_handoff_attempt(x315, at316)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x313, at314)?;
            }
            "anchor" => {
                check_sandbox_anchor(x313, at314)?;
            }
            "peers" => {
                check_peer_held(x313, at314)?;
            }
            _ => {
                return at314.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k317, x318) in v.as_object().into_iter().flatten() {
        let at319 = &At::Key(at, k317);
        match k317.as_str() {
            "recoveries" => {
                refuse(!(x318.is_array()), at319, "not array")?;
                for (i, x320) in x318.as_array().into_iter().flatten().enumerate() {
                    let at321 = &At::Index(at319, i);
                    check_handoff_recovery(x320, at321)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x318, at319).is_ok())
                    + usize::from(x318.is_null());
                refuse(
                    matched != 1,
                    at319,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at319.fail("unknown field");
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
    for (k322, x323) in v.as_object().into_iter().flatten() {
        let at324 = &At::Key(at, k322);
        match k322.as_str() {
            "operation_digest" => {
                check_manifest_digest(x323, at324)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x323, at324)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x323, at324)?;
            }
            "network_authority" => {
                check_node_network_authority(x323, at324)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x323)), at324, "not integer")?;
                refuse(below(x323, 0), at324, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x323, at324)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x323, at324)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x323, at324)?;
            }
            _ => {
                return at324.fail("unknown field");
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
    for (k325, x326) in v.as_object().into_iter().flatten() {
        let at327 = &At::Key(at, k325);
        match k325.as_str() {
            "migration_id" => {
                check_operation_id(x326, at327)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x326, at327)?;
            }
            "artifact_id" => {
                check_artifact_id(x326, at327)?;
            }
            "round" => {
                refuse(!(is_integer(x326)), at327, "not integer")?;
                refuse(below(x326, 1), at327, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x326, at327)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x326)), at327, "not integer")?;
                refuse(below(x326, 0), at327, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x326, at327)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x326, at327)?;
            }
            _ => {
                return at327.fail("unknown field");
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
    for (k328, x329) in v.as_object().into_iter().flatten() {
        let at330 = &At::Key(at, k328);
        match k328.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x329)), at330, "not integer")?;
                refuse(below(x329, 1), at330, "below 1")?;
                refuse(above(x329, 32), at330, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x329)), at330, "not integer")?;
                refuse(below(x329, 1), at330, "below 1")?;
                refuse(above(x329, 65536), at330, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x329)), at330, "not integer")?;
                refuse(below(x329, 1), at330, "below 1")?;
                refuse(above(x329, 60000), at330, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x329)), at330, "not integer")?;
                refuse(below(x329, 1), at330, "below 1")?;
                refuse(above(x329, 600), at330, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x329, at330)?;
            }
            _ => {
                return at330.fail("unknown field");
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
    for (k331, x332) in v.as_object().into_iter().flatten() {
        let at333 = &At::Key(at, k331);
        match k331.as_str() {
            "kind" => {
                refuse(!(x332.is_string()), at333, "not string")?;
                refuse(
                    !(matches!(x332.as_str(), Some("running"))),
                    at333,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x332)), at333, "not integer")?;
                refuse(below(x332, 1), at333, "below 1")?;
                refuse(above(x332, 3600), at333, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x332, at333)?;
            }
            _ => {
                return at333.fail("unknown field");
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
    for (k334, x335) in v.as_object().into_iter().flatten() {
        let at336 = &At::Key(at, k334);
        match k334.as_str() {
            "artifact_id" => {
                check_artifact_id(x335, at336)?;
            }
            "kind" => {
                check_artifact_kind(x335, at336)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x335, at336)?;
            }
            "tenant_id" => {
                check_tenant_id(x335, at336)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x335.is_string()), at336, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x335.is_string()), at336, "not string")?;
                refuse(chars_below(x335, 1), at336, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x335, at336)?;
            }
            "agent_wire" => {
                check_agent_wire(x335, at336)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x335, at336).is_ok())
                    + usize::from(x335.is_null());
                refuse(
                    matched != 1,
                    at336,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x335, at336)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x335)), at336, "not integer")?;
                refuse(below(x335, 1), at336, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x335)), at336, "not integer")?;
                refuse(below(x335, 1), at336, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x335)), at336, "not integer")?;
                refuse(below(x335, 1), at336, "below 1")?;
            }
            "root" => {
                check_blob_digest(x335, at336)?;
            }
            "holders" => {
                refuse(!(x335.is_array()), at336, "not array")?;
                refuse(items_below(x335, 1), at336, "fewer than 1 items")?;
                refuse(items_above(x335, 16), at336, "more than 16 items")?;
                for (i, x337) in x335.as_array().into_iter().flatten().enumerate() {
                    let at338 = &At::Index(at336, i);
                    check_peer_holder(x337, at338)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x335, at336).is_ok())
                    + usize::from(x335.is_null());
                refuse(
                    matched != 1,
                    at336,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x335, at336).is_ok())
                    + usize::from(x335.is_null());
                refuse(
                    matched != 1,
                    at336,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at336.fail("unknown field");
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
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "kind" => {
                refuse(!(x340.is_string()), at341, "not string")?;
                refuse(
                    !(matches!(x340.as_str(), Some("http"))),
                    at341,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 1), at341, "below 1")?;
                refuse(above(x340, 65535), at341, "above 65535")?;
            }
            "path" => {
                refuse(!(x340.is_string()), at341, "not string")?;
                refuse(
                    chars_above(x340, 2048),
                    at341,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_8, x340), at341, "does not match ^/")?;
            }
            _ => {
                return at341.fail("unknown field");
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
    for (k342, x343) in v.as_object().into_iter().flatten() {
        let at344 = &At::Key(at, k342);
        match k342.as_str() {
            "next" => {
                refuse(
                    !(x343.is_string() || x343.is_null()),
                    at344,
                    "not string or null",
                )?;
            }
            "artifacts" => {
                refuse(!(x343.is_array()), at344, "not array")?;
                for (i, x345) in x343.as_array().into_iter().flatten().enumerate() {
                    let at346 = &At::Index(at344, i);
                    check_internal_artifact_record(x345, at346)?;
                }
            }
            _ => {
                return at344.fail("unknown field");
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
    for (k347, x348) in v.as_object().into_iter().flatten() {
        let at349 = &At::Key(at, k347);
        match k347.as_str() {
            "artifact_id" => {
                check_artifact_id(x348, at349)?;
            }
            "tenant_id" => {
                check_tenant_id(x348, at349)?;
            }
            "created_by" => {
                refuse(!(x348.is_string()), at349, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x348, at349)?;
            }
            "state" => {
                check_artifact_state(x348, at349)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x348.is_string() || x348.is_null()),
                    at349,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x348.is_string() || x348.is_null()),
                    at349,
                    "not string or null",
                )?;
                refuse(chars_below(x348, 1), at349, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x348) || x348.is_null()),
                    at349,
                    "not integer or null",
                )?;
                refuse(below(x348, 1), at349, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x348) || x348.is_null()),
                    at349,
                    "not integer or null",
                )?;
                refuse(below(x348, 1), at349, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x348) || x348.is_null()),
                    at349,
                    "not integer or null",
                )?;
                refuse(below(x348, 1), at349, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x348)), at349, "not integer")?;
                refuse(below(x348, 0), at349, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(!unique(x348), at349, "items repeat")?;
                for (i, x350) in x348.as_array().into_iter().flatten().enumerate() {
                    let at351 = &At::Index(at349, i);
                    refuse(!(x350.is_string()), at351, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x348, at349)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x348, at349)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(!unique(x348), at349, "items repeat")?;
                for (i, x352) in x348.as_array().into_iter().flatten().enumerate() {
                    let at353 = &At::Index(at349, i);
                    check_origin_object_name(x352, at353)?;
                }
            }
            "grants" => {
                refuse(!(x348.is_array()), at349, "not array")?;
                refuse(items_above(x348, 1024), at349, "more than 1024 items")?;
                refuse(!unique(x348), at349, "items repeat")?;
                for (i, x354) in x348.as_array().into_iter().flatten().enumerate() {
                    let at355 = &At::Index(at349, i);
                    check_tenant_id(x354, at355)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x348, at349).is_ok())
                    + usize::from(x348.is_null());
                refuse(
                    matched != 1,
                    at349,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x348) || x348.is_null()),
                    at349,
                    "not integer or null",
                )?;
                refuse(below(x348, 1), at349, "below 1")?;
            }
            "deleted_at" => {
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
            _ => {
                return at349.fail("unknown field");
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
    for (k356, x357) in v.as_object().into_iter().flatten() {
        let at358 = &At::Key(at, k356);
        match k356.as_str() {
            "code" => {
                check_internal_error_code(x357, at358)?;
            }
            "message" => {
                refuse(!(x357.is_string()), at358, "not string")?;
            }
            "public_detail" => {
                refuse(!(x357.is_string()), at358, "not string")?;
                refuse(chars_above(x357, 512), at358, "longer than 512 characters")?;
            }
            "retryable" => {
                refuse(!(x357.is_boolean()), at358, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x357.is_string()), at358, "not string")?;
                refuse(!fits(&RE_4, x357), at358, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at358.fail("unknown field");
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
    for (k359, x360) in v.as_object().into_iter().flatten() {
        let at361 = &At::Key(at, k359);
        match k359.as_str() {
            "slot" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 0), at361, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x360, at361)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x360, at361).is_ok())
                    + usize::from(x360.is_null());
                refuse(
                    matched != 1,
                    at361,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x360, at361).is_ok())
                    + usize::from(x360.is_null());
                refuse(
                    matched != 1,
                    at361,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x360.is_array()), at361, "not array")?;
                refuse(items_above(x360, 8), at361, "more than 8 items")?;
                for (i, x362) in x360.as_array().into_iter().flatten().enumerate() {
                    let at363 = &At::Index(at361, i);
                    check_node_instance_key(x362, at363)?;
                }
            }
            "labels" => {
                refuse(!(x360.is_object()), at361, "not object")?;
                for (k364, x365) in x360.as_object().into_iter().flatten() {
                    let at366 = &At::Key(at361, k364);
                    refuse(!(x365.is_string()), at366, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x360, at361)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x360, at361)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x360, at361).is_ok())
                    + usize::from(x360.is_null());
                refuse(
                    matched != 1,
                    at361,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x360, at361)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x360)), at361, "not integer")?;
                refuse(below(x360, 0), at361, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x360, at361)?;
            }
            _ => {
                return at361.fail("unknown field");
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
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "operation_id" => {
                check_operation_id(x368, at369)?;
            }
            "tenant_id" => {
                check_tenant_id(x368, at369)?;
            }
            "idempotency_key" => {
                refuse(!(x368.is_string()), at369, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x368, at369)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x368, at369)?;
            }
            "status" => {
                check_operation_status(x368, at369)?;
            }
            "phase" => {
                check_operation_phase(x368, at369)?;
            }
            "revision" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x368, at369)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x368.is_array()), at369, "not array")?;
                for (i, x370) in x368.as_array().into_iter().flatten().enumerate() {
                    let at371 = &At::Index(at369, i);
                    check_internal_operation_child(x370, at371)?;
                }
            }
            "result" => {
                refuse(
                    !(x368.is_object() || x368.is_null()),
                    at369,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x368, at369).is_ok())
                    + usize::from(x368.is_null());
                refuse(
                    matched != 1,
                    at369,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x368) || x368.is_null()),
                    at369,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
            }
            "template_write" => {
                check_store_template_write(x368, at369)?;
            }
            _ => {
                return at369.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "needed"), at, "missing field needed")?;
    for (k372, x373) in v.as_object().into_iter().flatten() {
        let at374 = &At::Key(at, k372);
        match k372.as_str() {
            "needed" => {
                refuse(!(x373.is_boolean()), at374, "not boolean")?;
            }
            _ => {
                return at374.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    for (k375, x376) in v.as_object().into_iter().flatten() {
        let at377 = &At::Key(at, k375);
        match k375.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x376, at377)?;
            }
            "artifact_id" => {
                check_artifact_id(x376, at377)?;
            }
            _ => {
                return at377.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k378, x379) in v.as_object().into_iter().flatten() {
        let at380 = &At::Key(at, k378);
        match k378.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x379) || x379.is_null()),
                    at380,
                    "not integer or null",
                )?;
                refuse(below(x379, 1), at380, "below 1")?;
                refuse(above(x379, 604800), at380, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x379, at380)?;
            }
            "auto_resume" => {
                refuse(!(x379.is_boolean()), at380, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x379, at380)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x379)), at380, "not integer")?;
                refuse(below(x379, 0), at380, "below 0")?;
                refuse(above(x379, 604800), at380, "above 604800")?;
            }
            _ => {
                return at380.fail("unknown field");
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
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "artifact_id" => {
                check_artifact_id(x382, at383)?;
            }
            "tenant_id" => {
                check_tenant_id(x382, at383)?;
            }
            "objects" => {
                refuse(!(is_integer(x382)), at383, "not integer")?;
                refuse(below(x382, 1), at383, "below 1")?;
            }
            _ => {
                return at383.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lost_artifact_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k384, x385) in v.as_object().into_iter().flatten() {
        let at386 = &At::Key(at, k384);
        match k384.as_str() {
            "artifacts" => {
                refuse(!(x385.is_array()), at386, "not array")?;
                for (i, x387) in x385.as_array().into_iter().flatten().enumerate() {
                    let at388 = &At::Index(at386, i);
                    check_lost_artifact(x387, at388)?;
                }
            }
            "next" => {
                let matched = usize::from(check_artifact_id(x385, at386).is_ok())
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

fn check_manifest_digest(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_3, v), at, "does not match ^sha256:[0-9a-f]{64}$")?;
    Ok(())
}

fn check_mem_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "max_mib"), at, "missing field max_mib")?;
    for (k389, x390) in v.as_object().into_iter().flatten() {
        let at391 = &At::Key(at, k389);
        match k389.as_str() {
            "mode" => {
                check_mem_resize_mode(x390, at391)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x390)), at391, "not integer")?;
                refuse(below(x390, 1), at391, "below 1")?;
            }
            _ => {
                return at391.fail("unknown field");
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
    for (k392, x393) in v.as_object().into_iter().flatten() {
        let at394 = &At::Key(at, k392);
        match k392.as_str() {
            "document_digest" => {
                check_manifest_digest(x393, at394)?;
            }
            _ => {
                return at394.fail("unknown field");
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
    for (k395, x396) in v.as_object().into_iter().flatten() {
        let at397 = &At::Key(at, k395);
        match k395.as_str() {
            "code" => {
                refuse(!(x396.is_string()), at397, "not string")?;
                refuse(
                    !(matches!(x396.as_str(), Some("migration_failed"))),
                    at397,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x396, at397)?;
            }
            "message" => {
                refuse(!(x396.is_string()), at397, "not string")?;
            }
            "retryable" => {
                refuse(!(x396.is_boolean()), at397, "not boolean")?;
            }
            _ => {
                return at397.fail("unknown field");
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
    for (k398, x399) in v.as_object().into_iter().flatten() {
        let at400 = &At::Key(at, k398);
        match k398.as_str() {
            "caller" => {
                check_node_instance_key(x399, at400)?;
            }
            "reason" => {
                check_migration_reason(x399, at400)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x399, at400).is_ok())
                    + usize::from(x399.is_null());
                refuse(
                    matched != 1,
                    at400,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x399.is_string()), at400, "not string")?;
                refuse(
                    chars_above(x399, 4096),
                    at400,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at400.fail("unknown field");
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
    for (k401, x402) in v.as_object().into_iter().flatten() {
        let at403 = &At::Key(at, k401);
        match k401.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x402, at403)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x402, at403).is_ok()) + usize::from(x402.is_null());
                refuse(
                    matched != 1,
                    at403,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x402, at403).is_ok()) + usize::from(x402.is_null());
                refuse(
                    matched != 1,
                    at403,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x402, at403)?;
            }
            _ => {
                return at403.fail("unknown field");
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
    for (k404, x405) in v.as_object().into_iter().flatten() {
        let at406 = &At::Key(at, k404);
        match k404.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x405, at406).is_ok())
                    + usize::from(x405.is_null());
                refuse(
                    matched != 1,
                    at406,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x405, at406).is_ok())
                    + usize::from(x405.is_null());
                refuse(
                    matched != 1,
                    at406,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at406.fail("unknown field");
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
    for (k407, x408) in v.as_object().into_iter().flatten() {
        let at409 = &At::Key(at, k407);
        match k407.as_str() {
            "migration_id" => {
                check_operation_id(x408, at409)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x408, at409)?;
            }
            "status" => {
                check_operation_status(x408, at409)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x408, at409).is_ok())
                    + usize::from(x408.is_null());
                refuse(
                    matched != 1,
                    at409,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x408, at409).is_ok()) + usize::from(x408.is_null());
                refuse(
                    matched != 1,
                    at409,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x408, at409).is_ok()) + usize::from(x408.is_null());
                refuse(
                    matched != 1,
                    at409,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x408, at409).is_ok())
                    + usize::from(x408.is_null());
                refuse(
                    matched != 1,
                    at409,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x408, at409).is_ok())
                    + usize::from(x408.is_null());
                refuse(
                    matched != 1,
                    at409,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x408, at409).is_ok())
                    + usize::from(x408.is_null());
                refuse(
                    matched != 1,
                    at409,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x408)), at409, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x408)), at409, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x408)), at409, "not integer")?;
            }
            _ => {
                return at409.fail("unknown field");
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
    for (k410, x411) in v.as_object().into_iter().flatten() {
        let at412 = &At::Key(at, k410);
        match k410.as_str() {
            "run_id" => {
                refuse(!(x411.is_string()), at412, "not string")?;
                refuse(!fits(&RE_4, x411), at412, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x411.is_string()), at412, "not string")?;
                refuse(!fits(&RE_4, x411), at412, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x411)), at412, "not integer")?;
                refuse(below(x411, 1), at412, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x411)), at412, "not integer")?;
                refuse(below(x411, 1), at412, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x411)), at412, "not integer")?;
                refuse(below(x411, 1), at412, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x411)), at412, "not integer")?;
                refuse(below(x411, 1), at412, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x411)), at412, "not integer")?;
                refuse(below(x411, 1), at412, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x411, at412)?;
            }
            "active_digest" => {
                check_manifest_digest(x411, at412)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x411)), at412, "not integer")?;
            }
            "failure" => {
                refuse(!(x411.is_string()), at412, "not string")?;
                refuse(
                    chars_above(x411, 4096),
                    at412,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at412.fail("unknown field");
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
    for (k413, x414) in v.as_object().into_iter().flatten() {
        let at415 = &At::Key(at, k413);
        match k413.as_str() {
            "egress_connect_v4" => {
                refuse(!(x414.is_boolean()), at415, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x414.is_boolean()), at415, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x414.is_boolean()), at415, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x414.is_array()), at415, "not array")?;
                refuse(!unique(x414), at415, "items repeat")?;
                for (i, x416) in x414.as_array().into_iter().flatten().enumerate() {
                    let at417 = &At::Index(at415, i);
                    refuse(!(x416.is_string()), at417, "not string")?;
                    refuse(
                        !(matches!(x416.as_str(), Some("ipv4" | "ipv6"))),
                        at417,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x414.is_boolean()), at415, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x414)), at415, "not integer")?;
                refuse(below(x414, 576), at415, "below 576")?;
                refuse(above(x414, 65535), at415, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x414)), at415, "not integer")?;
                refuse(below(x414, 1), at415, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x414)), at415, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x414)), at415, "not integer")?;
            }
            _ => {
                return at415.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k418, x419) in v.as_object().into_iter().flatten() {
        let at420 = &At::Key(at, k418);
        match k418.as_str() {
            "servers" => {
                refuse(!(x419.is_array()), at420, "not array")?;
                refuse(items_below(x419, 1), at420, "fewer than 1 items")?;
                refuse(items_above(x419, 3), at420, "more than 3 items")?;
                refuse(!unique(x419), at420, "items repeat")?;
                for (i, x421) in x419.as_array().into_iter().flatten().enumerate() {
                    let at422 = &At::Index(at420, i);
                    check_network_dns_server(x421, at422)?;
                }
            }
            _ => {
                return at420.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k423, x424) in v.as_object().into_iter().flatten() {
        let at425 = &At::Key(at, k423);
        match k423.as_str() {
            "address" => {
                refuse(!(x424.is_string()), at425, "not string")?;
                refuse(chars_below(x424, 2), at425, "shorter than 2 characters")?;
                refuse(chars_above(x424, 45), at425, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x424)), at425, "not integer")?;
                refuse(below(x424, 1), at425, "below 1")?;
                refuse(above(x424, 65535), at425, "above 65535")?;
            }
            _ => {
                return at425.fail("unknown field");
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
    for (k426, x427) in v.as_object().into_iter().flatten() {
        let at428 = &At::Key(at, k426);
        match k426.as_str() {
            "egress_mode" => {
                check_egress_mode(x427, at428)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x427)), at428, "not integer")?;
                refuse(below(x427, 1), at428, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x427, at428)?;
            }
            "policy" => {
                check_network_policy_selection(x427, at428)?;
            }
            "dns" => {
                check_network_dns(x427, at428)?;
            }
            _ => {
                return at428.fail("unknown field");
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
    for (k429, x430) in v.as_object().into_iter().flatten() {
        let at431 = &At::Key(at, k429);
        match k429.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x430, at431)?;
            }
            "rules" => {
                refuse(!(x430.is_array()), at431, "not array")?;
                refuse(items_below(x430, 1), at431, "fewer than 1 items")?;
                refuse(items_above(x430, 1024), at431, "more than 1024 items")?;
                for (i, x432) in x430.as_array().into_iter().flatten().enumerate() {
                    let at433 = &At::Index(at431, i);
                    check_network_policy_rule(x432, at433)?;
                }
            }
            _ => {
                return at431.fail("unknown field");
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
    for (k434, x435) in v.as_object().into_iter().flatten() {
        let at436 = &At::Key(at, k434);
        match k434.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x435)), at436, "not integer")?;
                refuse(below(x435, 0), at436, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x435, at436)?;
            }
            "restrictions" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 16), at436, "more than 16 items")?;
                refuse(!unique(x435), at436, "items repeat")?;
                for (i, x437) in x435.as_array().into_iter().flatten().enumerate() {
                    let at438 = &At::Index(at436, i);
                    check_network_policy_pin(x437, at438)?;
                }
            }
            "grants" => {
                refuse(!(x435.is_array()), at436, "not array")?;
                refuse(items_above(x435, 16), at436, "more than 16 items")?;
                refuse(!unique(x435), at436, "items repeat")?;
                for (i, x439) in x435.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at436, i);
                    check_network_policy_pin(x439, at440)?;
                }
            }
            "inline_digest" => {
                refuse(!(x435.is_string()), at436, "not string")?;
                refuse(
                    !fits(&RE_3, x435),
                    at436,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at436.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "tenant_id" => {
                check_tenant_id(x442, at443)?;
            }
            "digest" => {
                check_manifest_digest(x442, at443)?;
            }
            _ => {
                return at443.fail("unknown field");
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
    for (k444, x445) in v.as_object().into_iter().flatten() {
        let at446 = &At::Key(at, k444);
        match k444.as_str() {
            "tenant_id" => {
                check_tenant_id(x445, at446)?;
            }
            "epoch" => {
                refuse(!(x445.is_string()), at446, "not string")?;
                refuse(!fits(&RE_4, x445), at446, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x445, at446)?;
            }
            "after" => {
                refuse(!(is_integer(x445)), at446, "not integer")?;
                refuse(below(x445, 0), at446, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x445)), at446, "not integer")?;
                refuse(below(x445, 0), at446, "below 0")?;
            }
            _ => {
                return at446.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k447, x448) in v.as_object().into_iter().flatten() {
        let at449 = &At::Key(at, k447);
        match k447.as_str() {
            "allow" => {
                check_network_policy_allow(x448, at449)?;
            }
            "deny" => {
                refuse(!(x448.is_array()), at449, "not array")?;
                refuse(items_above(x448, 1024), at449, "more than 1024 items")?;
                for (i, x450) in x448.as_array().into_iter().flatten().enumerate() {
                    let at451 = &At::Index(at449, i);
                    check_network_policy_rule(x450, at451)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x448, at449)?;
            }
            _ => {
                return at449.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_9, v),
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
    for (k452, x453) in v.as_object().into_iter().flatten() {
        let at454 = &At::Key(at, k452);
        match k452.as_str() {
            "tenant_id" => {
                check_tenant_id(x453, at454)?;
            }
            "reference" => {
                check_network_policy_reference(x453, at454)?;
            }
            "content_digest" => {
                refuse(!(x453.is_string()), at454, "not string")?;
                refuse(
                    !fits(&RE_3, x453),
                    at454,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x453, at454)?;
            }
            "revision" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
                refuse(below(x453, 1), at454, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x453.is_string()), at454, "not string")?;
                refuse(!fits(&RE_4, x453), at454, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at454.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_missing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k455, x456) in v.as_object().into_iter().flatten() {
        let at457 = &At::Key(at, k455);
        match k455.as_str() {
            "reference" => {
                check_network_policy_reference(x456, at457)?;
            }
            "reason" => {
                check_network_policy_missing_reason(x456, at457)?;
            }
            _ => {
                return at457.fail("unknown field");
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
    for (k458, x459) in v.as_object().into_iter().flatten() {
        let at460 = &At::Key(at, k458);
        match k458.as_str() {
            "reference" => {
                check_network_policy_reference(x459, at460)?;
            }
            "content_digest" => {
                refuse(!(x459.is_string()), at460, "not string")?;
                refuse(
                    !fits(&RE_3, x459),
                    at460,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at460.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "first" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 1), at463, "below 1")?;
                refuse(above(x462, 65535), at463, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 1), at463, "below 1")?;
                refuse(above(x462, 65535), at463, "above 65535")?;
            }
            _ => {
                return at463.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k464, x465) in v.as_object().into_iter().flatten() {
        let at466 = &At::Key(at, k464);
        match k464.as_str() {
            "metadata" => {
                check_network_policy_metadata(x465, at466)?;
            }
            "document" => {
                check_network_policy_document(x465, at466)?;
            }
            _ => {
                return at466.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k467, x468) in v.as_object().into_iter().flatten() {
        let at469 = &At::Key(at, k467);
        match k467.as_str() {
            "policy_id" => {
                check_network_policy_id(x468, at469)?;
            }
            "version" => {
                check_network_policy_version(x468, at469)?;
            }
            _ => {
                return at469.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k470, x471) in v.as_object().into_iter().flatten() {
        let at472 = &At::Key(at, k470);
        match k470.as_str() {
            "domains" => {
                refuse(!(x471.is_array()), at472, "not array")?;
                refuse(items_below(x471, 1), at472, "fewer than 1 items")?;
                refuse(items_above(x471, 16384), at472, "more than 16384 items")?;
                for (i, x473) in x471.as_array().into_iter().flatten().enumerate() {
                    let at474 = &At::Index(at472, i);
                    refuse(!(x473.is_string()), at474, "not string")?;
                    refuse(chars_below(x473, 1), at474, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x473, 1024),
                        at474,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x471.is_array()), at472, "not array")?;
                refuse(items_below(x471, 1), at472, "fewer than 1 items")?;
                refuse(items_above(x471, 16384), at472, "more than 16384 items")?;
                for (i, x475) in x471.as_array().into_iter().flatten().enumerate() {
                    let at476 = &At::Index(at472, i);
                    refuse(!(x475.is_string()), at476, "not string")?;
                    refuse(chars_below(x475, 1), at476, "shorter than 1 characters")?;
                    refuse(chars_above(x475, 64), at476, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x471, at472)?;
            }
            "ports" => {
                refuse(!(x471.is_array()), at472, "not array")?;
                refuse(items_below(x471, 1), at472, "fewer than 1 items")?;
                refuse(items_above(x471, 1024), at472, "more than 1024 items")?;
                for (i, x477) in x471.as_array().into_iter().flatten().enumerate() {
                    let at478 = &At::Index(at472, i);
                    check_network_policy_port_range(x477, at478)?;
                }
            }
            _ => {
                return at472.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k479, x480) in v.as_object().into_iter().flatten() {
        let at481 = &At::Key(at, k479);
        match k479.as_str() {
            "restrictions" => {
                refuse(!(x480.is_array()), at481, "not array")?;
                refuse(items_above(x480, 16), at481, "more than 16 items")?;
                refuse(!unique(x480), at481, "items repeat")?;
                for (i, x482) in x480.as_array().into_iter().flatten().enumerate() {
                    let at483 = &At::Index(at481, i);
                    check_network_policy_reference(x482, at483)?;
                }
            }
            "grants" => {
                refuse(!(x480.is_array()), at481, "not array")?;
                refuse(items_above(x480, 16), at481, "more than 16 items")?;
                refuse(!unique(x480), at481, "items repeat")?;
                for (i, x484) in x480.as_array().into_iter().flatten().enumerate() {
                    let at485 = &At::Index(at481, i);
                    check_network_policy_reference(x484, at485)?;
                }
            }
            "inline" => {
                check_network_policy_document(x480, at481)?;
            }
            _ => {
                return at481.fail("unknown field");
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
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "tenant_id" => {
                check_tenant_id(x487, at488)?;
            }
            "cursor" => {
                check_network_policy_cursor(x487, at488)?;
            }
            "limit" => {
                refuse(!(is_integer(x487)), at488, "not integer")?;
                refuse(below(x487, 1), at488, "below 1")?;
                refuse(above(x487, 128), at488, "above 128")?;
            }
            "required" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 16), at488, "more than 16 items")?;
                for (i, x489) in x487.as_array().into_iter().flatten().enumerate() {
                    let at490 = &At::Index(at488, i);
                    check_network_policy_reference(x489, at490)?;
                }
            }
            _ => {
                return at488.fail("unknown field");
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
    for (k491, x492) in v.as_object().into_iter().flatten() {
        let at493 = &At::Key(at, k491);
        match k491.as_str() {
            "cursor" => {
                check_network_policy_cursor(x492, at493)?;
            }
            "has_more" => {
                refuse(!(x492.is_boolean()), at493, "not boolean")?;
            }
            "reset" => {
                refuse(!(x492.is_boolean()), at493, "not boolean")?;
            }
            "changes" => {
                refuse(!(x492.is_array()), at493, "not array")?;
                refuse(items_above(x492, 128), at493, "more than 128 items")?;
                for (i, x494) in x492.as_array().into_iter().flatten().enumerate() {
                    let at495 = &At::Index(at493, i);
                    check_network_policy_metadata(x494, at495)?;
                }
            }
            "required" => {
                refuse(!(x492.is_array()), at493, "not array")?;
                refuse(items_above(x492, 16), at493, "more than 16 items")?;
                for (i, x496) in x492.as_array().into_iter().flatten().enumerate() {
                    let at497 = &At::Index(at493, i);
                    check_network_policy_record(x496, at497)?;
                }
            }
            "missing" => {
                refuse(!(x492.is_array()), at493, "not array")?;
                refuse(items_above(x492, 16), at493, "more than 16 items")?;
                for (i, x498) in x492.as_array().into_iter().flatten().enumerate() {
                    let at499 = &At::Index(at493, i);
                    check_network_policy_missing(x498, at499)?;
                }
            }
            _ => {
                return at493.fail("unknown field");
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
        !fits(&RE_10, v),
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
    for (k500, x501) in v.as_object().into_iter().flatten() {
        let at502 = &At::Key(at, k500);
        match k500.as_str() {
            "instance" => {
                check_node_instance_key(x501, at502)?;
            }
            "probe" => {
                check_node_probe(x501, at502)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x501)), at502, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x501.is_string()), at502, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x501)), at502, "not integer")?;
                refuse(below(x501, 1), at502, "below 1")?;
            }
            _ => {
                return at502.fail("unknown field");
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
    for (k503, x504) in v.as_object().into_iter().flatten() {
        let at505 = &At::Key(at, k503);
        match k503.as_str() {
            "migration_id" => {
                check_operation_id(x504, at505)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x504, at505)?;
            }
            "tenancy" => {
                check_tenancy(x504, at505)?;
            }
            "held" => {
                check_held_artifact_descriptor(x504, at505)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x504)), at505, "not integer")?;
                refuse(below(x504, 0), at505, "below 0")?;
            }
            _ => {
                return at505.fail("unknown field");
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
    for (k506, x507) in v.as_object().into_iter().flatten() {
        let at508 = &At::Key(at, k506);
        match k506.as_str() {
            "artifact_id" => {
                check_artifact_id(x507, at508)?;
            }
            "already_held" => {
                refuse(!(x507.is_boolean()), at508, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x507)), at508, "not integer")?;
                refuse(below(x507, 0), at508, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x507)), at508, "not integer")?;
                refuse(below(x507, 0), at508, "below 0")?;
            }
            _ => {
                return at508.fail("unknown field");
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
    for (k509, x510) in v.as_object().into_iter().flatten() {
        let at511 = &At::Key(at, k509);
        match k509.as_str() {
            "migration_id" => {
                check_operation_id(x510, at511)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x510, at511)?;
            }
            "memory_chain" => {
                check_blob_digest(x510, at511)?;
            }
            "holders" => {
                refuse(!(x510.is_array()), at511, "not array")?;
                refuse(items_below(x510, 1), at511, "fewer than 1 items")?;
                refuse(items_above(x510, 16), at511, "more than 16 items")?;
                for (i, x512) in x510.as_array().into_iter().flatten().enumerate() {
                    let at513 = &At::Index(at511, i);
                    check_peer_holder(x512, at513)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x510)), at511, "not integer")?;
                refuse(below(x510, 0), at511, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x510, at511)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x510, at511)?;
            }
            _ => {
                return at511.fail("unknown field");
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
    for (k514, x515) in v.as_object().into_iter().flatten() {
        let at516 = &At::Key(at, k514);
        match k514.as_str() {
            "objects" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x515)), at516, "not integer")?;
                refuse(below(x515, 0), at516, "below 0")?;
            }
            _ => {
                return at516.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k517, x518) in v.as_object().into_iter().flatten() {
        let at519 = &At::Key(at, k517);
        match k517.as_str() {
            "tenant_id" => {
                check_tenant_id(x518, at519)?;
            }
            _ => {
                return at519.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k520, x521) in v.as_object().into_iter().flatten() {
        let at522 = &At::Key(at, k520);
        match k520.as_str() {
            "artifact_id" => {
                check_artifact_id(x521, at522)?;
            }
            "dropped" => {
                refuse(!(x521.is_boolean()), at522, "not boolean")?;
            }
            _ => {
                return at522.fail("unknown field");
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
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "kind" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(
                    !(matches!(x524.as_str(), Some("boot_configured"))),
                    at525,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(chars_below(x524, 1), at525, "shorter than 1 characters")?;
                refuse(chars_above(x524, 256), at525, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x524, at525)?;
            }
            "mounts" => {
                refuse(!(x524.is_array()), at525, "not array")?;
                refuse(items_above(x524, 64), at525, "more than 64 items")?;
                for (i, x526) in x524.as_array().into_iter().flatten().enumerate() {
                    let at527 = &At::Index(at525, i);
                    check_node_mount_declaration(x526, at527)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x524, at525)?;
            }
            "toolkit_mounts" => {
                refuse(!(x524.is_array()), at525, "not array")?;
                refuse(items_above(x524, 8), at525, "more than 8 items")?;
                for (i, x528) in x524.as_array().into_iter().flatten().enumerate() {
                    let at529 = &At::Index(at525, i);
                    check_node_toolkit_mount(x528, at529)?;
                }
            }
            "export_path" => {
                refuse(!(x524.is_string()), at525, "not string")?;
                refuse(chars_below(x524, 2), at525, "shorter than 2 characters")?;
                refuse(
                    chars_above(x524, 4096),
                    at525,
                    "longer than 4096 characters",
                )?;
            }
            "disk_versions" => {
                check_node_disk_versions(x524, at525)?;
            }
            "warm" => {
                check_node_warm_spec(x524, at525)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x524)), at525, "not integer")?;
                refuse(below(x524, 1), at525, "below 1")?;
                refuse(above(x524, 32), at525, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x524, at525)?;
            }
            _ => {
                return at525.fail("unknown field");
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
    for (k530, x531) in v.as_object().into_iter().flatten() {
        let at532 = &At::Key(at, k530);
        match k530.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x531)), at532, "not integer")?;
                refuse(below(x531, 0), at532, "below 0")?;
            }
            _ => {
                return at532.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k533, x534) in v.as_object().into_iter().flatten() {
        let at535 = &At::Key(at, k533);
        match k533.as_str() {
            "kind" => {
                refuse(!(x534.is_string()), at535, "not string")?;
                refuse(
                    !(matches!(x534.as_str(), Some("boot_registered"))),
                    at535,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x534, at535)?;
            }
            "application" => {
                check_template_start(x534, at535)?;
            }
            "mounts" => {
                refuse(!(x534.is_array()), at535, "not array")?;
                refuse(items_above(x534, 64), at535, "more than 64 items")?;
                for (i, x536) in x534.as_array().into_iter().flatten().enumerate() {
                    let at537 = &At::Index(at535, i);
                    check_node_mount_declaration(x536, at537)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x534, at535)?;
            }
            "toolkit_mounts" => {
                refuse(!(x534.is_array()), at535, "not array")?;
                refuse(items_above(x534, 8), at535, "more than 8 items")?;
                for (i, x538) in x534.as_array().into_iter().flatten().enumerate() {
                    let at539 = &At::Index(at535, i);
                    check_node_toolkit_mount(x538, at539)?;
                }
            }
            "export_path" => {
                refuse(!(x534.is_string()), at535, "not string")?;
                refuse(chars_below(x534, 2), at535, "shorter than 2 characters")?;
                refuse(
                    chars_above(x534, 4096),
                    at535,
                    "longer than 4096 characters",
                )?;
            }
            "disk_versions" => {
                check_node_disk_versions(x534, at535)?;
            }
            "warm" => {
                check_node_warm_spec(x534, at535)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x534)), at535, "not integer")?;
                refuse(below(x534, 1), at535, "below 1")?;
                refuse(above(x534, 32), at535, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x534, at535)?;
            }
            _ => {
                return at535.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k540, x541) in v.as_object().into_iter().flatten() {
        let at542 = &At::Key(at, k540);
        match k540.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x541, at542)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x541, at542).is_ok())
                    + usize::from(x541.is_null());
                refuse(
                    matched != 1,
                    at542,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at542.fail("unknown field");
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
    for (k543, x544) in v.as_object().into_iter().flatten() {
        let at545 = &At::Key(at, k543);
        match k543.as_str() {
            "instance_uid" => {
                refuse(!(x544.is_string()), at545, "not string")?;
                refuse(!fits(&RE_4, x544), at545, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at545.fail("unknown field");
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
    for (k546, x547) in v.as_object().into_iter().flatten() {
        let at548 = &At::Key(at, k546);
        match k546.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x547, at548)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x547, at548).is_ok())
                    + usize::from(x547.is_null());
                refuse(
                    matched != 1,
                    at548,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x547, at548)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x547, at548).is_ok())
                    + usize::from(x547.is_null());
                refuse(
                    matched != 1,
                    at548,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x547, at548)?;
            }
            _ => {
                return at548.fail("unknown field");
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
    for (k549, x550) in v.as_object().into_iter().flatten() {
        let at551 = &At::Key(at, k549);
        match k549.as_str() {
            "restore_format" => {
                check_restore_format(x550, at551)?;
            }
            "cpu_template" => {
                refuse(!(x550.is_string()), at551, "not string")?;
                refuse(chars_below(x550, 1), at551, "shorter than 1 characters")?;
            }
            _ => {
                return at551.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k552, x553) in v.as_object().into_iter().flatten() {
        let at554 = &At::Key(at, k552);
        match k552.as_str() {
            "mode" => {
                check_condemnation_mode(x553, at554)?;
            }
            "candidates" => {
                refuse(!(x553.is_array()), at554, "not array")?;
                refuse(items_above(x553, 50000), at554, "more than 50000 items")?;
                for (i, x555) in x553.as_array().into_iter().flatten().enumerate() {
                    let at556 = &At::Index(at554, i);
                    check_condemned_object(x555, at556)?;
                }
            }
            _ => {
                return at554.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k557, x558) in v.as_object().into_iter().flatten() {
        let at559 = &At::Key(at, k557);
        match k557.as_str() {
            "instance" => {
                check_node_instance_key(x558, at559)?;
            }
            "claimed" => {
                refuse(!(x558.is_array()), at559, "not array")?;
                refuse(!unique(x558), at559, "items repeat")?;
                for (i, x560) in x558.as_array().into_iter().flatten().enumerate() {
                    let at561 = &At::Index(at559, i);
                    check_origin_object_key(x560, at561)?;
                }
            }
            _ => {
                return at559.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "instance" => {
                check_node_instance_key(x563, at564)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x563)), at564, "not integer")?;
            }
            _ => {
                return at564.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k565, x566) in v.as_object().into_iter().flatten() {
        let at567 = &At::Key(at, k565);
        match k565.as_str() {
            "instances" => {
                refuse(!(x566.is_array()), at567, "not array")?;
                refuse(items_above(x566, 1024), at567, "more than 1024 items")?;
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

fn check_node_contact_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "admitted"), at, "missing field admitted")?;
    refuse(
        missing(v, "last_contact_at"),
        at,
        "missing field last_contact_at",
    )?;
    for (k570, x571) in v.as_object().into_iter().flatten() {
        let at572 = &At::Key(at, k570);
        match k570.as_str() {
            "instance" => {
                check_node_instance_key(x571, at572)?;
            }
            "admitted" => {
                refuse(!(x571.is_boolean()), at572, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x571)), at572, "not integer")?;
            }
            _ => {
                return at572.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "contacts" => {
                refuse(!(x574.is_array()), at575, "not array")?;
                for (i, x576) in x574.as_array().into_iter().flatten().enumerate() {
                    let at577 = &At::Index(at575, i);
                    check_node_contact_state(x576, at577)?;
                }
            }
            _ => {
                return at575.fail("unknown field");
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
    for (k578, x579) in v.as_object().into_iter().flatten() {
        let at580 = &At::Key(at, k578);
        match k578.as_str() {
            "cell_id" => {
                refuse(!(x579.is_string()), at580, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x579)), at580, "not integer")?;
                refuse(below(x579, 1), at580, "below 1")?;
            }
            "contacts" => {
                refuse(!(x579.is_array()), at580, "not array")?;
                refuse(items_above(x579, 1024), at580, "more than 1024 items")?;
                for (i, x581) in x579.as_array().into_iter().flatten().enumerate() {
                    let at582 = &At::Index(at580, i);
                    check_node_contact(x581, at582)?;
                }
            }
            _ => {
                return at580.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k583, x584) in v.as_object().into_iter().flatten() {
        let at585 = &At::Key(at, k583);
        match k583.as_str() {
            "not_admitted" => {
                refuse(!(x584.is_array()), at585, "not array")?;
                for (i, x586) in x584.as_array().into_iter().flatten().enumerate() {
                    let at587 = &At::Index(at585, i);
                    check_node_instance_key(x586, at587)?;
                }
            }
            _ => {
                return at585.fail("unknown field");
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
    for (k588, x589) in v.as_object().into_iter().flatten() {
        let at590 = &At::Key(at, k588);
        match k588.as_str() {
            "vendor" => {
                refuse(!(x589.is_string()), at590, "not string")?;
            }
            "family" => {
                refuse(!(x589.is_string()), at590, "not string")?;
            }
            "model" => {
                refuse(!(x589.is_string()), at590, "not string")?;
            }
            "meltdown" => {
                refuse(!(x589.is_string()), at590, "not string")?;
                refuse(chars_below(x589, 1), at590, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x589.is_string()), at590, "not string")?;
                refuse(chars_below(x589, 1), at590, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x589.is_array()), at590, "not array")?;
                refuse(items_above(x589, 32), at590, "more than 32 items")?;
                refuse(!unique(x589), at590, "items repeat")?;
                for (i, x591) in x589.as_array().into_iter().flatten().enumerate() {
                    let at592 = &At::Index(at590, i);
                    refuse(!(x591.is_string()), at592, "not string")?;
                    refuse(chars_below(x591, 1), at592, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at590.fail("unknown field");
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
    for (k593, x594) in v.as_object().into_iter().flatten() {
        let at595 = &At::Key(at, k593);
        match k593.as_str() {
            "request_id" => {
                refuse(!(x594.is_string()), at595, "not string")?;
                refuse(!fits(&RE_4, x594), at595, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x594, at595)?;
            }
            "resources" => {
                check_resource_request(x594, at595)?;
            }
            "workload" => {
                check_node_workload(x594, at595)?;
            }
            "not_after" => {
                refuse(!(is_integer(x594)), at595, "not integer")?;
                refuse(below(x594, 0), at595, "below 0")?;
            }
            _ => {
                return at595.fail("unknown field");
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
    for (k596, x597) in v.as_object().into_iter().flatten() {
        let at598 = &At::Key(at, k596);
        match k596.as_str() {
            "outcome" => {
                check_node_create_outcome(x597, at598)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x597, at598).is_ok())
                    + usize::from(x597.is_null());
                refuse(
                    matched != 1,
                    at598,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x597, at598).is_ok())
                    + usize::from(x597.is_null());
                refuse(
                    matched != 1,
                    at598,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x597, at598).is_ok())
                    + usize::from(x597.is_null());
                refuse(
                    matched != 1,
                    at598,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x597, at598).is_ok())
                    + usize::from(x597.is_null());
                refuse(
                    matched != 1,
                    at598,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x597, at598).is_ok())
                    + usize::from(x597.is_null());
                refuse(
                    matched != 1,
                    at598,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at598.fail("unknown field");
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
    for (k599, x600) in v.as_object().into_iter().flatten() {
        let at601 = &At::Key(at, k599);
        match k599.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x600)), at601, "not integer")?;
                refuse(below(x600, 0), at601, "below 0")?;
            }
            _ => {
                return at601.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k602, x603) in v.as_object().into_iter().flatten() {
        let at604 = &At::Key(at, k602);
        match k602.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x603, at604)?;
            }
            _ => {
                return at604.fail("unknown field");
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
    for (k605, x606) in v.as_object().into_iter().flatten() {
        let at607 = &At::Key(at, k605);
        match k605.as_str() {
            "instance_uid" => {
                refuse(!(x606.is_string()), at607, "not string")?;
                refuse(!fits(&RE_4, x606), at607, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x606, at607)?;
            }
            "execution_id" => {
                check_execution_id(x606, at607)?;
            }
            _ => {
                return at607.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_amend_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "amend"), at, "missing field amend")?;
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "mutation" => {
                check_node_mutation_request(x609, at610)?;
            }
            "amend" => {
                check_disk_version_amend(x609, at610)?;
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_delete_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k611, x612) in v.as_object().into_iter().flatten() {
        let at613 = &At::Key(at, k611);
        match k611.as_str() {
            "mutation" => {
                check_node_mutation_request(x612, at613)?;
            }
            _ => {
                return at613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_rules_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "rules"), at, "missing field rules")?;
    for (k614, x615) in v.as_object().into_iter().flatten() {
        let at616 = &At::Key(at, k614);
        match k614.as_str() {
            "mutation" => {
                check_node_mutation_request(x615, at616)?;
            }
            "rules" => {
                check_disk_version_rules(x615, at616)?;
            }
            "bound_bytes" => {
                refuse(!(is_integer(x615)), at616, "not integer")?;
                refuse(below(x615, 0), at616, "below 0")?;
            }
            _ => {
                return at616.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_take_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "take"), at, "missing field take")?;
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "mutation" => {
                check_node_mutation_request(x618, at619)?;
            }
            "take" => {
                check_disk_version_take(x618, at619)?;
            }
            _ => {
                return at619.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_versions(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k620, x621) in v.as_object().into_iter().flatten() {
        let at622 = &At::Key(at, k620);
        match k620.as_str() {
            "root" => {
                refuse(!(x621.is_boolean()), at622, "not boolean")?;
            }
            "root_from_version" => {
                check_disk_version_id(x621, at622)?;
            }
            "rules" => {
                check_disk_version_rules(x621, at622)?;
            }
            _ => {
                return at622.fail("unknown field");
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
    for (k623, x624) in v.as_object().into_iter().flatten() {
        let at625 = &At::Key(at, k623);
        match k623.as_str() {
            "egress_mode" => {
                check_egress_mode(x624, at625)?;
            }
            "policy_digest" => {
                refuse(!(x624.is_string()), at625, "not string")?;
                refuse(
                    !fits(&RE_3, x624),
                    at625,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x624.is_array()), at625, "not array")?;
                refuse(!unique(x624), at625, "items repeat")?;
                for (i, x626) in x624.as_array().into_iter().flatten().enumerate() {
                    let at627 = &At::Index(at625, i);
                    check_node_network_requirement(x626, at627)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 1), at625, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x624, at625)?;
            }
            "policy" => {
                check_network_policy_binding(x624, at625)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x624)), at625, "not integer")?;
                refuse(below(x624, 1), at625, "below 1")?;
            }
            "dns" => {
                check_network_dns(x624, at625)?;
            }
            _ => {
                return at625.fail("unknown field");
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
    for (k628, x629) in v.as_object().into_iter().flatten() {
        let at630 = &At::Key(at, k628);
        match k628.as_str() {
            "toolkit" => {
                check_artifact_id(x629, at630)?;
            }
            "name" => {
                refuse(!(x629.is_string()), at630, "not string")?;
                refuse(
                    !fits(&RE_11, x629),
                    at630,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x629, at630)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x629)), at630, "not integer")?;
                refuse(below(x629, 1), at630, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x629)), at630, "not integer")?;
                refuse(below(x629, 0), at630, "below 0")?;
                refuse(above(x629, 23), at630, "above 23")?;
            }
            "copy" => {
                refuse(!(x629.is_string()), at630, "not string")?;
                refuse(!fits(&RE_4, x629), at630, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at630.fail("unknown field");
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
    for (k631, x632) in v.as_object().into_iter().flatten() {
        let at633 = &At::Key(at, k631);
        match k631.as_str() {
            "tenant_id" => {
                check_tenant_id(x632, at633)?;
            }
            "toolkit" => {
                check_artifact_id(x632, at633)?;
            }
            "name" => {
                refuse(!(x632.is_string()), at633, "not string")?;
                refuse(
                    !fits(&RE_11, x632),
                    at633,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x632, at633)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x632)), at633, "not integer")?;
                refuse(below(x632, 1), at633, "below 1")?;
            }
            "copy" => {
                refuse(!(x632.is_string()), at633, "not string")?;
                refuse(!fits(&RE_4, x632), at633, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at633.fail("unknown field");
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
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "mutation" => {
                check_node_mutation_request(x635, at636)?;
            }
            "artifact_id" => {
                check_artifact_id(x635, at636)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 0), at636, "below 0")?;
                refuse(above(x635, 16), at636, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x635, at636)?;
            }
            "memory_compression" => {
                check_memory_compression(x635, at636)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x635)), at636, "not integer")?;
                refuse(below(x635, 100), at636, "below 100")?;
                refuse(above(x635, 600000), at636, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x635.is_boolean()), at636, "not boolean")?;
            }
            _ => {
                return at636.fail("unknown field");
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
    for (k637, x638) in v.as_object().into_iter().flatten() {
        let at639 = &At::Key(at, k637);
        match k637.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x638, at639)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x638, at639)?;
            }
            "execution_id" => {
                check_execution_id(x638, at639)?;
            }
            "continuation" => {
                check_parent_continuation(x638, at639)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x638, at639)?;
            }
            _ => {
                return at639.fail("unknown field");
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
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "instance" => {
                check_node_instance_key(x641, at642)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x641, at642).is_ok())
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

fn check_node_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 63), at, "longer than 63 characters")?;
    refuse(
        !fits(&RE_12, v),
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
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "migration_id" => {
                check_operation_id(x644, at645)?;
            }
            "template_ref" => {
                refuse(!(x644.is_string()), at645, "not string")?;
                refuse(chars_below(x644, 1), at645, "shorter than 1 characters")?;
                refuse(chars_above(x644, 256), at645, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x644, at645)?;
            }
            "egress_mode" => {
                check_egress_mode(x644, at645)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x644)), at645, "not integer")?;
                refuse(below(x644, 1), at645, "below 1")?;
                refuse(above(x644, 86400), at645, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x644.is_object()), at645, "not object")?;
                for (k646, x647) in x644.as_object().into_iter().flatten() {
                    let at648 = &At::Key(at645, k646);
                    refuse(!(is_integer(x647)), at648, "not integer")?;
                    refuse(below(x647, 1), at648, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x644.is_array()), at645, "not array")?;
                refuse(items_above(x644, 24), at645, "more than 24 items")?;
                for (i, x649) in x644.as_array().into_iter().flatten().enumerate() {
                    let at650 = &At::Index(at645, i);
                    check_pushed_toolkit(x649, at650)?;
                }
            }
            _ => {
                return at645.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k651, x652) in v.as_object().into_iter().flatten() {
        let at653 = &At::Key(at, k651);
        match k651.as_str() {
            "migration_id" => {
                check_operation_id(x652, at653)?;
            }
            "held_before" => {
                refuse(!(x652.is_boolean()), at653, "not boolean")?;
            }
            _ => {
                return at653.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k654, x655) in v.as_object().into_iter().flatten() {
        let at656 = &At::Key(at, k654);
        match k654.as_str() {
            "migration_id" => {
                check_operation_id(x655, at656)?;
            }
            _ => {
                return at656.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k657, x658) in v.as_object().into_iter().flatten() {
        let at659 = &At::Key(at, k657);
        match k657.as_str() {
            "released" => {
                refuse(!(x658.is_boolean()), at659, "not boolean")?;
            }
            _ => {
                return at659.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k660, x661) in v.as_object().into_iter().flatten() {
        let at662 = &At::Key(at, k660);
        match k660.as_str() {
            "node_id" => {
                check_node_id(x661, at662)?;
            }
            "instance_uid" => {
                check_instance_uid(x661, at662)?;
            }
            _ => {
                return at662.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kept_versions(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "data_disk"), at, "missing field data_disk")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    for (k663, x664) in v.as_object().into_iter().flatten() {
        let at665 = &At::Key(at, k663);
        match k663.as_str() {
            "data_disk" => {
                refuse(!(x664.is_boolean()), at665, "not boolean")?;
            }
            "root" => {
                refuse(!(x664.is_boolean()), at665, "not boolean")?;
            }
            _ => {
                return at665.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k666, x667) in v.as_object().into_iter().flatten() {
        let at668 = &At::Key(at, k666);
        match k666.as_str() {
            "mutation" => {
                check_node_mutation_request(x667, at668)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x667, at668).is_ok())
                    + usize::from(x667.is_null());
                refuse(
                    matched != 1,
                    at668,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at668.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k669, x670) in v.as_object().into_iter().flatten() {
        let at671 = &At::Key(at, k669);
        match k669.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x670, at671)?;
            }
            "capture" => {
                check_node_live_fs_capture(x670, at671)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x670)), at671, "not integer")?;
                refuse(below(x670, 1), at671, "below 1")?;
                refuse(above(x670, 600000), at671, "above 600000")?;
            }
            _ => {
                return at671.fail("unknown field");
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
    for (k672, x673) in v.as_object().into_iter().flatten() {
        let at674 = &At::Key(at, k672);
        match k672.as_str() {
            "request_id" => {
                refuse(!(x673.is_string()), at674, "not string")?;
                refuse(!fits(&RE_4, x673), at674, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x673, at674)?;
            }
            "operation_id" => {
                check_operation_id(x673, at674)?;
            }
            "operation_digest" => {
                check_manifest_digest(x673, at674)?;
            }
            "slot" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
                refuse(below(x673, 0), at674, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x673, at674)?;
            }
            "tenant_id" => {
                check_tenant_id(x673, at674)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x673, at674)?;
            }
            "virt" => {
                check_tenant_virt(x673, at674)?;
            }
            "resources" => {
                check_resource_request(x673, at674)?;
            }
            "class" => {
                check_sandbox_class(x673, at674)?;
            }
            "limits" => {
                check_sandbox_limits(x673, at674)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x673, at674)?;
            }
            "network" => {
                check_node_network_input(x673, at674)?;
            }
            "labels" => {
                refuse(!(x673.is_object()), at674, "not object")?;
                for (k675, x676) in x673.as_object().into_iter().flatten() {
                    let at677 = &At::Key(at674, k675);
                    refuse(!(x676.is_string()), at677, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x673, at674)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x673, at674)?;
            }
            "archive_target" => {
                check_archive_target(x673, at674)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
                refuse(below(x673, 0), at674, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x673, at674)?;
            }
            _ => {
                return at674.fail("unknown field");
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
    for (k678, x679) in v.as_object().into_iter().flatten() {
        let at680 = &At::Key(at, k678);
        match k678.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x679, at680)?;
            }
            "slot" => {
                refuse(!(is_integer(x679)), at680, "not integer")?;
                refuse(below(x679, 0), at680, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x679, at680).is_ok())
                    + usize::from(x679.is_null());
                refuse(
                    matched != 1,
                    at680,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x679, at680).is_ok())
                    + usize::from(x679.is_null());
                refuse(
                    matched != 1,
                    at680,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at680.fail("unknown field");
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
    for (k681, x682) in v.as_object().into_iter().flatten() {
        let at683 = &At::Key(at, k681);
        match k681.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x682, at683)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x682)), at683, "not integer")?;
                refuse(below(x682, 2), at683, "below 2")?;
                refuse(above(x682, 1048576), at683, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x682.is_boolean()), at683, "not boolean")?;
            }
            _ => {
                return at683.fail("unknown field");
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
    for (k684, x685) in v.as_object().into_iter().flatten() {
        let at686 = &At::Key(at, k684);
        match k684.as_str() {
            "name" => {
                refuse(!(x685.is_string()), at686, "not string")?;
                refuse(chars_above(x685, 32), at686, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x685),
                    at686,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x685.is_string()), at686, "not string")?;
                refuse(chars_below(x685, 2), at686, "shorter than 2 characters")?;
                refuse(
                    chars_above(x685, 4096),
                    at686,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x685, at686)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x685, at686)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x685, at686)?;
            }
            "cache" => {
                refuse(!(x685.is_boolean()), at686, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x685)), at686, "not integer")?;
                refuse(below(x685, 1), at686, "below 1")?;
                refuse(above(x685, 3600), at686, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x685, at686)?;
            }
            _ => {
                return at686.fail("unknown field");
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
    for (k687, x688) in v.as_object().into_iter().flatten() {
        let at689 = &At::Key(at, k687);
        match k687.as_str() {
            "dax" => {
                check_node_mount_dax(x688, at689)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x688, at689)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x688)), at689, "not integer")?;
                refuse(below(x688, 1), at689, "below 1")?;
                refuse(above(x688, 64), at689, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x688)), at689, "not integer")?;
                refuse(below(x688, 1), at689, "below 1")?;
                refuse(above(x688, 32768), at689, "above 32768")?;
            }
            _ => {
                return at689.fail("unknown field");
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
    for (k690, x691) in v.as_object().into_iter().flatten() {
        let at692 = &At::Key(at, k690);
        match k690.as_str() {
            "kind" => {
                check_node_mount_source_kind(x691, at692)?;
            }
            "path" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(chars_below(x691, 1), at692, "shorter than 1 characters")?;
                refuse(
                    chars_above(x691, 4096),
                    at692,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(chars_below(x691, 1), at692, "shorter than 1 characters")?;
                refuse(chars_above(x691, 107), at692, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(chars_below(x691, 1), at692, "shorter than 1 characters")?;
                refuse(chars_above(x691, 512), at692, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(chars_above(x691, 64), at692, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x691),
                    at692,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(chars_below(x691, 1), at692, "shorter than 1 characters")?;
                refuse(chars_above(x691, 256), at692, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x691.is_object()), at692, "not object")?;
                for (k693, x694) in x691.as_object().into_iter().flatten() {
                    let at695 = &At::Key(at692, k693);
                    refuse(!(x694.is_string()), at695, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x691)), at692, "not integer")?;
                refuse(below(x691, 1), at692, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x691, at692)?;
            }
            "owner" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(
                    !fits(&RE_15, x691),
                    at692,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x691)), at692, "not integer")?;
                refuse(below(x691, 0), at692, "below 0")?;
                refuse(above(x691, 4095), at692, "above 4095")?;
            }
            "keeps_versions" => {
                refuse(!(x691.is_boolean()), at692, "not boolean")?;
            }
            "from_version" => {
                check_disk_version_id(x691, at692)?;
            }
            "access" => {
                check_node_mount_access(x691, at692)?;
            }
            "subpath" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(chars_below(x691, 1), at692, "shorter than 1 characters")?;
                refuse(chars_above(x691, 512), at692, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x691.is_string()), at692, "not string")?;
                refuse(
                    !fits(&RE_10, x691),
                    at692,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at692.fail("unknown field");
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
    for (k696, x697) in v.as_object().into_iter().flatten() {
        let at698 = &At::Key(at, k696);
        match k696.as_str() {
            "request_id" => {
                refuse(!(x697.is_string()), at698, "not string")?;
                refuse(!fits(&RE_4, x697), at698, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x697, at698)?;
            }
            "operation_digest" => {
                check_manifest_digest(x697, at698)?;
            }
            "tenant_id" => {
                check_tenant_id(x697, at698)?;
            }
            _ => {
                return at698.fail("unknown field");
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
    for (k699, x700) in v.as_object().into_iter().flatten() {
        let at701 = &At::Key(at, k699);
        match k699.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x700)), at701, "not integer")?;
                refuse(below(x700, 0), at701, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x700, at701)?;
            }
            _ => {
                return at701.fail("unknown field");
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
    for (k702, x703) in v.as_object().into_iter().flatten() {
        let at704 = &At::Key(at, k702);
        match k702.as_str() {
            "egress_mode" => {
                check_egress_mode(x703, at704)?;
            }
            "required_capabilities" => {
                refuse(!(x703.is_array()), at704, "not array")?;
                refuse(!unique(x703), at704, "items repeat")?;
                for (i, x705) in x703.as_array().into_iter().flatten().enumerate() {
                    let at706 = &At::Index(at704, i);
                    check_node_network_requirement(x705, at706)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x703)), at704, "not integer")?;
                refuse(below(x703, 1), at704, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x703, at704)?;
            }
            "policy" => {
                check_network_policy_binding(x703, at704)?;
            }
            "inline" => {
                check_network_policy_document(x703, at704)?;
            }
            "dns" => {
                check_network_dns(x703, at704)?;
            }
            _ => {
                return at704.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k707, x708) in v.as_object().into_iter().flatten() {
        let at709 = &At::Key(at, k707);
        match k707.as_str() {
            "tenant_id" => {
                check_tenant_id(x708, at709)?;
            }
            "required" => {
                refuse(!(x708.is_array()), at709, "not array")?;
                refuse(items_above(x708, 16), at709, "more than 16 items")?;
                refuse(!unique(x708), at709, "items repeat")?;
                for (i, x710) in x708.as_array().into_iter().flatten().enumerate() {
                    let at711 = &At::Index(at709, i);
                    check_network_policy_reference(x710, at711)?;
                }
            }
            _ => {
                return at709.fail("unknown field");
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
    for (k712, x713) in v.as_object().into_iter().flatten() {
        let at714 = &At::Key(at, k712);
        match k712.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x713, at714)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x713)), at714, "not integer")?;
                refuse(below(x713, 0), at714, "below 0")?;
            }
            "revoked" => {
                refuse(!(x713.is_boolean()), at714, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x713, at714)?;
            }
            _ => {
                return at714.fail("unknown field");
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
    for (k715, x716) in v.as_object().into_iter().flatten() {
        let at717 = &At::Key(at, k715);
        match k715.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x716)), at717, "not integer")?;
                refuse(below(x716, 1), at717, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x716, at717)?;
            }
            "created_at" => {
                refuse(!(is_integer(x716)), at717, "not integer")?;
            }
            _ => {
                return at717.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k718, x719) in v.as_object().into_iter().flatten() {
        let at720 = &At::Key(at, k718);
        match k718.as_str() {
            "notices" => {
                refuse(!(x719.is_array()), at720, "not array")?;
                refuse(items_below(x719, 1), at720, "fewer than 1 items")?;
                refuse(items_above(x719, 1024), at720, "more than 1024 items")?;
                for (i, x721) in x719.as_array().into_iter().flatten().enumerate() {
                    let at722 = &At::Index(at720, i);
                    check_node_notice_request(x721, at722)?;
                }
            }
            _ => {
                return at720.fail("unknown field");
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
    for (k723, x724) in v.as_object().into_iter().flatten() {
        let at725 = &At::Key(at, k723);
        match k723.as_str() {
            "notices" => {
                refuse(!(x724.is_array()), at725, "not array")?;
                for (i, x726) in x724.as_array().into_iter().flatten().enumerate() {
                    let at727 = &At::Index(at725, i);
                    check_node_notice(x726, at727)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x724) || x724.is_null()),
                    at725,
                    "not integer or null",
                )?;
                refuse(below(x724, 0), at725, "below 0")?;
            }
            _ => {
                return at725.fail("unknown field");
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
    for (k728, x729) in v.as_object().into_iter().flatten() {
        let at730 = &At::Key(at, k728);
        match k728.as_str() {
            "kind" => {
                check_node_notice_kind(x729, at730)?;
            }
            "subject" => {
                refuse(!(x729.is_string()), at730, "not string")?;
                refuse(chars_below(x729, 1), at730, "shorter than 1 characters")?;
                refuse(chars_above(x729, 128), at730, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x729, at730)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x729, at730).is_ok())
                    + usize::from(x729.is_null());
                refuse(
                    matched != 1,
                    at730,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x729, at730)?;
            }
            _ => {
                return at730.fail("unknown field");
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
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "name" => {
                check_node_image_digest(x732, at733)?;
            }
            "copy" => {
                check_copy_id(x732, at733)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
                refuse(below(x732, 1), at733, "below 1")?;
            }
            _ => {
                return at733.fail("unknown field");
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
    for (k734, x735) in v.as_object().into_iter().flatten() {
        let at736 = &At::Key(at, k734);
        match k734.as_str() {
            "origin" => {
                check_origin_id(x735, at736)?;
            }
            "objects" => {
                refuse(!(x735.is_array()), at736, "not array")?;
                refuse(items_below(x735, 1), at736, "fewer than 1 items")?;
                refuse(items_above(x735, 64), at736, "more than 64 items")?;
                for (i, x737) in x735.as_array().into_iter().flatten().enumerate() {
                    let at738 = &At::Index(at736, i);
                    check_node_object_copy(x737, at738)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x735)), at736, "not integer")?;
            }
            _ => {
                return at736.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k739, x740) in v.as_object().into_iter().flatten() {
        let at741 = &At::Key(at, k739);
        match k739.as_str() {
            "verified" => {
                refuse(!(x740.is_array()), at741, "not array")?;
                refuse(items_above(x740, 64), at741, "more than 64 items")?;
                for (i, x742) in x740.as_array().into_iter().flatten().enumerate() {
                    let at743 = &At::Index(at741, i);
                    check_node_image_digest(x742, at743)?;
                }
            }
            _ => {
                return at741.fail("unknown field");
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
    for (k744, x745) in v.as_object().into_iter().flatten() {
        let at746 = &At::Key(at, k744);
        match k744.as_str() {
            "operation_id" => {
                check_operation_id(x745, at746)?;
            }
            "disposition_url" => {
                refuse(!(x745.is_string()), at746, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x745, at746)?;
            }
            _ => {
                return at746.fail("unknown field");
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
    for (k747, x748) in v.as_object().into_iter().flatten() {
        let at749 = &At::Key(at, k747);
        match k747.as_str() {
            "operation_id" => {
                check_operation_id(x748, at749)?;
            }
            "disposition" => {
                check_disposition(x748, at749)?;
            }
            "phase" => {
                check_node_operation_phase(x748, at749)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x748, at749).is_ok())
                    + usize::from(x748.is_null());
                refuse(
                    matched != 1,
                    at749,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x748, at749).is_ok())
                    + usize::from(x748.is_null());
                refuse(
                    matched != 1,
                    at749,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x748, at749).is_ok())
                    + usize::from(x748.is_null());
                refuse(
                    matched != 1,
                    at749,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x748, at749).is_ok())
                    + usize::from(x748.is_null());
                refuse(
                    matched != 1,
                    at749,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x748, at749).is_ok())
                    + usize::from(x748.is_null());
                refuse(
                    matched != 1,
                    at749,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x748, at749).is_ok())
                    + usize::from(x748.is_null());
                refuse(
                    matched != 1,
                    at749,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x748)), at749, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x748, at749).is_ok())
                    + usize::from(x748.is_null());
                refuse(
                    matched != 1,
                    at749,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at749.fail("unknown field");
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
    for (k750, x751) in v.as_object().into_iter().flatten() {
        let at752 = &At::Key(at, k750);
        match k750.as_str() {
            "mutation" => {
                check_node_mutation_request(x751, at752)?;
            }
            "kind" => {
                check_pause_kind(x751, at752)?;
            }
            "retention" => {
                check_pause_retention(x751, at752)?;
            }
            "reuse" => {
                check_snapshot_reuse(x751, at752)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x751)), at752, "not integer")?;
                refuse(below(x751, 1), at752, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x751, at752)?;
            }
            "memory_compression" => {
                check_memory_compression(x751, at752)?;
            }
            "handoff" => {
                check_handoff_plan(x751, at752)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x751)), at752, "not integer")?;
                refuse(below(x751, 100), at752, "below 100")?;
                refuse(above(x751, 600000), at752, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x751.is_boolean()), at752, "not boolean")?;
            }
            _ => {
                return at752.fail("unknown field");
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
    for (k753, x754) in v.as_object().into_iter().flatten() {
        let at755 = &At::Key(at, k753);
        match k753.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x754, at755)?;
            }
            "source_execution_id" => {
                check_execution_id(x754, at755)?;
            }
            "tenancy" => {
                check_tenancy(x754, at755)?;
            }
            "state" => {
                refuse(!(x754.is_string()), at755, "not string")?;
                refuse(
                    !(matches!(x754.as_str(), Some("paused_local_ready"))),
                    at755,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x754, at755)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x754, at755)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x754)), at755, "not integer")?;
            }
            _ => {
                return at755.fail("unknown field");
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
    for (k756, x757) in v.as_object().into_iter().flatten() {
        let at758 = &At::Key(at, k756);
        match k756.as_str() {
            "endpoint_id" => {
                refuse(!(x757.is_string()), at758, "not string")?;
                refuse(!fits(&RE_1, x757), at758, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x757.is_array()), at758, "not array")?;
                refuse(items_above(x757, 32), at758, "more than 32 items")?;
                for (i, x759) in x757.as_array().into_iter().flatten().enumerate() {
                    let at760 = &At::Index(at758, i);
                    refuse(!(x759.is_string()), at760, "not string")?;
                    refuse(chars_below(x759, 1), at760, "shorter than 1 characters")?;
                    refuse(chars_above(x759, 256), at760, "longer than 256 characters")?;
                }
            }
            _ => {
                return at758.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k761, x762) in v.as_object().into_iter().flatten() {
        let at763 = &At::Key(at, k761);
        match k761.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x762)), at763, "not integer")?;
            }
            "outcome" => {
                refuse(!(x762.is_string()), at763, "not string")?;
                refuse(
                    !(matches!(x762.as_str(), Some("unreachable"))),
                    at763,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at763.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k764, x765) in v.as_object().into_iter().flatten() {
        let at766 = &At::Key(at, k764);
        match k764.as_str() {
            "class" => {
                check_node_publication_failure_class(x765, at766)?;
            }
            "reason" => {
                refuse(!(x765.is_string()), at766, "not string")?;
            }
            _ => {
                return at766.fail("unknown field");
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
    for (k767, x768) in v.as_object().into_iter().flatten() {
        let at769 = &At::Key(at, k767);
        match k767.as_str() {
            "operation_id" => {
                check_operation_id(x768, at769)?;
            }
            "fence" => {
                refuse(!(is_integer(x768)), at769, "not integer")?;
                refuse(below(x768, 0), at769, "below 0")?;
            }
            "stale" => {
                refuse(!(x768.is_array()), at769, "not array")?;
                refuse(items_above(x768, 4096), at769, "more than 4096 items")?;
                for (i, x770) in x768.as_array().into_iter().flatten().enumerate() {
                    let at771 = &At::Index(at769, i);
                    check_origin_object_name(x770, at771)?;
                }
            }
            "ready" => {
                refuse(!(x768.is_boolean()), at769, "not boolean")?;
            }
            _ => {
                return at769.fail("unknown field");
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
    for (k772, x773) in v.as_object().into_iter().flatten() {
        let at774 = &At::Key(at, k772);
        match k772.as_str() {
            "artifact_id" => {
                check_artifact_id(x773, at774)?;
            }
            "operation_id" => {
                check_operation_id(x773, at774)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x773, at774).is_ok())
                    + usize::from(x773.is_null());
                refuse(
                    matched != 1,
                    at774,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x773, at774).is_ok())
                    + usize::from(x773.is_null());
                refuse(
                    matched != 1,
                    at774,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x773)), at774, "not integer")?;
                refuse(below(x773, 0), at774, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x773, at774)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x773) || x773.is_null()),
                    at774,
                    "not integer or null",
                )?;
                refuse(below(x773, 1), at774, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x773) || x773.is_null()),
                    at774,
                    "not integer or null",
                )?;
                refuse(below(x773, 1), at774, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x773) || x773.is_null()),
                    at774,
                    "not integer or null",
                )?;
                refuse(below(x773, 1), at774, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x773.is_string() || x773.is_null()),
                    at774,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x773, at774).is_ok())
                    + usize::from(x773.is_null());
                refuse(
                    matched != 1,
                    at774,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x773, at774).is_ok())
                    + usize::from(x773.is_null());
                refuse(
                    matched != 1,
                    at774,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x773.is_array()), at774, "not array")?;
                refuse(items_above(x773, 4096), at774, "more than 4096 items")?;
                for (i, x775) in x773.as_array().into_iter().flatten().enumerate() {
                    let at776 = &At::Index(at774, i);
                    check_object_copy_ref(x775, at776)?;
                }
            }
            "object_digests" => {
                refuse(!(x773.is_array()), at774, "not array")?;
                refuse(!unique(x773), at774, "items repeat")?;
                for (i, x777) in x773.as_array().into_iter().flatten().enumerate() {
                    let at778 = &At::Index(at774, i);
                    check_origin_object_name(x777, at778)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x773) || x773.is_null()),
                    at774,
                    "not integer or null",
                )?;
                refuse(below(x773, 1), at774, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x773, at774).is_ok())
                    + usize::from(x773.is_null());
                refuse(
                    matched != 1,
                    at774,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x773, at774)?;
            }
            _ => {
                return at774.fail("unknown field");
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
    for (k779, x780) in v.as_object().into_iter().flatten() {
        let at781 = &At::Key(at, k779);
        match k779.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x780, at781)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x780, at781)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x780, at781)?;
            }
            "start" => {
                check_template_start(x780, at781)?;
            }
            "memory_compression" => {
                check_memory_compression(x780, at781)?;
            }
            "tools" => {
                check_template_tools(x780, at781)?;
            }
            _ => {
                return at781.fail("unknown field");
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
    for (k782, x783) in v.as_object().into_iter().flatten() {
        let at784 = &At::Key(at, k782);
        match k782.as_str() {
            "instance" => {
                check_node_instance_key(x783, at784)?;
            }
            "node_tag" => {
                check_node_tag(x783, at784)?;
            }
            "control_address" => {
                refuse(!(x783.is_string()), at784, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x783.is_string()), at784, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x783, at784).is_ok())
                    + usize::from(x783.is_null());
                refuse(
                    matched != 1,
                    at784,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x783.is_boolean()), at784, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x783)), at784, "not integer")?;
                refuse(below(x783, 1), at784, "below 1")?;
                refuse(above(x783, 300), at784, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x783)), at784, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x783, at784)?;
            }
            "capabilities" => {
                refuse(!(x783.is_array()), at784, "not array")?;
                refuse(!unique(x783), at784, "items repeat")?;
                for (i, x785) in x783.as_array().into_iter().flatten().enumerate() {
                    let at786 = &At::Index(at784, i);
                    refuse(!(x785.is_string()), at786, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x783, at784)?;
            }
            "network" => {
                check_network_capability(x783, at784)?;
            }
            "cpu" => {
                check_node_cpu_label(x783, at784)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x783, at784).is_ok())
                    + usize::from(x783.is_null());
                refuse(
                    matched != 1,
                    at784,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x783, at784)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x783, at784)?;
            }
            "peer" => {
                check_node_peer_endpoint(x783, at784)?;
            }
            _ => {
                return at784.fail("unknown field");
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
    for (k787, x788) in v.as_object().into_iter().flatten() {
        let at789 = &At::Key(at, k787);
        match k787.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x788)), at789, "not integer")?;
                refuse(below(x788, 0), at789, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x788.is_array()), at789, "not array")?;
                for (i, x790) in x788.as_array().into_iter().flatten().enumerate() {
                    let at791 = &At::Index(at789, i);
                    check_condemnation(x790, at791)?;
                }
            }
            _ => {
                return at789.fail("unknown field");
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
    for (k792, x793) in v.as_object().into_iter().flatten() {
        let at794 = &At::Key(at, k792);
        match k792.as_str() {
            "instance" => {
                check_node_instance_key(x793, at794)?;
            }
            "node_tag" => {
                check_node_tag(x793, at794)?;
            }
            "control_address" => {
                refuse(!(x793.is_string()), at794, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x793.is_string()), at794, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x793, at794).is_ok())
                    + usize::from(x793.is_null());
                refuse(
                    matched != 1,
                    at794,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x793)), at794, "not integer")?;
                refuse(below(x793, 1), at794, "below 1")?;
                refuse(above(x793, 300), at794, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x793)), at794, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x793, at794)?;
            }
            "capabilities" => {
                refuse(!(x793.is_array()), at794, "not array")?;
                refuse(!unique(x793), at794, "items repeat")?;
                for (i, x795) in x793.as_array().into_iter().flatten().enumerate() {
                    let at796 = &At::Index(at794, i);
                    refuse(!(x795.is_string()), at796, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x793, at794)?;
            }
            "network" => {
                check_network_capability(x793, at794)?;
            }
            "cpu" => {
                check_node_cpu_label(x793, at794)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x793, at794).is_ok())
                    + usize::from(x793.is_null());
                refuse(
                    matched != 1,
                    at794,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x793, at794)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x793, at794)?;
            }
            "peer" => {
                check_node_peer_endpoint(x793, at794)?;
            }
            _ => {
                return at794.fail("unknown field");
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
    for (k797, x798) in v.as_object().into_iter().flatten() {
        let at799 = &At::Key(at, k797);
        match k797.as_str() {
            "epoch" => {
                check_feed_epoch(x798, at799)?;
            }
            "revision" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
                refuse(below(x798, 0), at799, "below 0")?;
            }
            "nodes" => {
                refuse(!(x798.is_array()), at799, "not array")?;
                for (i, x800) in x798.as_array().into_iter().flatten().enumerate() {
                    let at801 = &At::Index(at799, i);
                    check_node_record(x800, at801)?;
                }
            }
            _ => {
                return at799.fail("unknown field");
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
    for (k802, x803) in v.as_object().into_iter().flatten() {
        let at804 = &At::Key(at, k802);
        match k802.as_str() {
            "mutation" => {
                check_node_mutation_request(x803, at804)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x803)), at804, "not integer")?;
                refuse(below(x803, 1), at804, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x803)), at804, "not integer")?;
                refuse(below(x803, 1), at804, "below 1")?;
                refuse(above(x803, 32), at804, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x803)), at804, "not integer")?;
                refuse(below(x803, 1), at804, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x803, at804)?;
            }
            _ => {
                return at804.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k805, x806) in v.as_object().into_iter().flatten() {
        let at807 = &At::Key(at, k805);
        refuse(!(is_integer(x806)), at807, "not integer")?;
        refuse(below(x806, 0), at807, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k808, x809) in v.as_object().into_iter().flatten() {
        let at810 = &At::Key(at, k808);
        match k808.as_str() {
            "revision" => {
                refuse(!(is_integer(x809)), at810, "not integer")?;
                refuse(below(x809, 1), at810, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x809.is_array()), at810, "not array")?;
                for (i, x811) in x809.as_array().into_iter().flatten().enumerate() {
                    let at812 = &At::Index(at810, i);
                    refuse(!(x811.is_string()), at812, "not string")?;
                }
            }
            _ => {
                return at810.fail("unknown field");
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
    for (k813, x814) in v.as_object().into_iter().flatten() {
        let at815 = &At::Key(at, k813);
        match k813.as_str() {
            "mutation" => {
                check_node_mutation_request(x814, at815)?;
            }
            "expected_instance" => {
                check_node_instance_key(x814, at815)?;
            }
            "run" => {
                check_node_run_fence(x814, at815)?;
            }
            "restart" => {
                check_restart_application_request(x814, at815)?;
            }
            _ => {
                return at815.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k816, x817) in v.as_object().into_iter().flatten() {
        let at818 = &At::Key(at, k816);
        match k816.as_str() {
            "tenancy" => {
                check_tenancy(x817, at818)?;
            }
            "operation_id" => {
                check_operation_id(x817, at818)?;
            }
            _ => {
                return at818.fail("unknown field");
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
    for (k819, x820) in v.as_object().into_iter().flatten() {
        let at821 = &At::Key(at, k819);
        match k819.as_str() {
            "tenancy" => {
                check_tenancy(x820, at821)?;
            }
            "operation_id" => {
                check_operation_id(x820, at821)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x820)), at821, "not integer")?;
            }
            _ => {
                return at821.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k822, x823) in v.as_object().into_iter().flatten() {
        let at824 = &At::Key(at, k822);
        match k822.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x823, at824)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x823, at824).is_ok())
                    + usize::from(x823.is_null());
                refuse(
                    matched != 1,
                    at824,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at824.fail("unknown field");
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
    for (k825, x826) in v.as_object().into_iter().flatten() {
        let at827 = &At::Key(at, k825);
        match k825.as_str() {
            "restart_application" => {
                refuse(!(x826.is_boolean()), at827, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x826.is_string()), at827, "not string")?;
                refuse(!fits(&RE_4, x826), at827, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x826, at827)?;
            }
            "operation_digest" => {
                check_manifest_digest(x826, at827)?;
            }
            "tenant_id" => {
                check_tenant_id(x826, at827)?;
            }
            "tenancy" => {
                check_tenancy(x826, at827)?;
            }
            "instance_uid" => {
                refuse(!(x826.is_string()), at827, "not string")?;
                refuse(!fits(&RE_4, x826), at827, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x826, at827)?;
            }
            "resume_mode" => {
                check_resume_mode(x826, at827)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x826, at827)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x826, at827)?;
            }
            "virt" => {
                check_tenant_virt(x826, at827)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x826, at827)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x826, at827)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x826)), at827, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x826)), at827, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x826)), at827, "not integer")?;
                refuse(below(x826, 0), at827, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x826, at827)?;
            }
            "archive_target" => {
                check_archive_target(x826, at827)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x826, at827)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x826, at827)?;
            }
            "expiry" => {
                check_restore_expiry(x826, at827)?;
            }
            "activation" => {
                check_restore_activation(x826, at827)?;
            }
            "inbound_hold" => {
                check_operation_id(x826, at827)?;
            }
            _ => {
                return at827.fail("unknown field");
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
    for (k828, x829) in v.as_object().into_iter().flatten() {
        let at830 = &At::Key(at, k828);
        match k828.as_str() {
            "kind" => {
                refuse(!(x829.is_string()), at830, "not string")?;
                refuse(
                    !(matches!(x829.as_str(), Some("restore_snapshot_configured"))),
                    at830,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x829.is_string()), at830, "not string")?;
                refuse(chars_below(x829, 1), at830, "shorter than 1 characters")?;
                refuse(chars_above(x829, 256), at830, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x829, at830)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x829, at830)?;
            }
            "mounts" => {
                refuse(!(x829.is_array()), at830, "not array")?;
                refuse(items_above(x829, 64), at830, "more than 64 items")?;
                for (i, x831) in x829.as_array().into_iter().flatten().enumerate() {
                    let at832 = &At::Index(at830, i);
                    check_node_mount_declaration(x831, at832)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x829, at830)?;
            }
            _ => {
                return at830.fail("unknown field");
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
    for (k833, x834) in v.as_object().into_iter().flatten() {
        let at835 = &At::Key(at, k833);
        match k833.as_str() {
            "kind" => {
                refuse(!(x834.is_string()), at835, "not string")?;
                refuse(
                    !(matches!(x834.as_str(), Some("restore_snapshot_registered"))),
                    at835,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x834, at835)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x834, at835)?;
            }
            "application" => {
                check_template_start(x834, at835)?;
            }
            "mounts" => {
                refuse(!(x834.is_array()), at835, "not array")?;
                refuse(items_above(x834, 64), at835, "more than 64 items")?;
                for (i, x836) in x834.as_array().into_iter().flatten().enumerate() {
                    let at837 = &At::Index(at835, i);
                    check_node_mount_declaration(x836, at837)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x834, at835)?;
            }
            _ => {
                return at835.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k838, x839) in v.as_object().into_iter().flatten() {
        let at840 = &At::Key(at, k838);
        match k838.as_str() {
            "kind" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(
                    !(matches!(x839.as_str(), Some("restore_startup_local"))),
                    at840,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 1), at840, "shorter than 1 characters")?;
                refuse(chars_above(x839, 256), at840, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x839, at840)?;
            }
            "warm" => {
                check_node_warm_spec(x839, at840)?;
            }
            "mounts" => {
                refuse(!(x839.is_array()), at840, "not array")?;
                refuse(items_above(x839, 64), at840, "more than 64 items")?;
                for (i, x841) in x839.as_array().into_iter().flatten().enumerate() {
                    let at842 = &At::Index(at840, i);
                    check_node_mount_declaration(x841, at842)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x839, at840)?;
            }
            "toolkit_mounts" => {
                refuse(!(x839.is_array()), at840, "not array")?;
                refuse(items_above(x839, 8), at840, "more than 8 items")?;
                for (i, x843) in x839.as_array().into_iter().flatten().enumerate() {
                    let at844 = &At::Index(at840, i);
                    check_node_toolkit_mount(x843, at844)?;
                }
            }
            "export_path" => {
                refuse(!(x839.is_string()), at840, "not string")?;
                refuse(chars_below(x839, 2), at840, "shorter than 2 characters")?;
                refuse(
                    chars_above(x839, 4096),
                    at840,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at840.fail("unknown field");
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
    for (k845, x846) in v.as_object().into_iter().flatten() {
        let at847 = &At::Key(at, k845);
        match k845.as_str() {
            "kind" => {
                refuse(!(x846.is_string()), at847, "not string")?;
                refuse(
                    !(matches!(x846.as_str(), Some("restore_startup_registered"))),
                    at847,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x846, at847)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x846, at847)?;
            }
            "warm" => {
                check_node_warm_spec(x846, at847)?;
            }
            "application" => {
                check_template_start(x846, at847)?;
            }
            "mounts" => {
                refuse(!(x846.is_array()), at847, "not array")?;
                refuse(items_above(x846, 64), at847, "more than 64 items")?;
                for (i, x848) in x846.as_array().into_iter().flatten().enumerate() {
                    let at849 = &At::Index(at847, i);
                    check_node_mount_declaration(x848, at849)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x846, at847)?;
            }
            "toolkit_mounts" => {
                refuse(!(x846.is_array()), at847, "not array")?;
                refuse(items_above(x846, 8), at847, "more than 8 items")?;
                for (i, x850) in x846.as_array().into_iter().flatten().enumerate() {
                    let at851 = &At::Index(at847, i);
                    check_node_toolkit_mount(x850, at851)?;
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
            _ => {
                return at847.fail("unknown field");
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
    for (k852, x853) in v.as_object().into_iter().flatten() {
        let at854 = &At::Key(at, k852);
        match k852.as_str() {
            "state" => {
                check_node_restore_state(x853, at854)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x853, at854).is_ok())
                    + usize::from(x853.is_null());
                refuse(
                    matched != 1,
                    at854,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at854.fail("unknown field");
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
    for (k855, x856) in v.as_object().into_iter().flatten() {
        let at857 = &At::Key(at, k855);
        match k855.as_str() {
            "sandbox" => {
                check_node_sandbox_record(x856, at857)?;
            }
            "resume_mode" => {
                check_resume_mode(x856, at857)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x856, at857)?;
            }
            _ => {
                return at857.fail("unknown field");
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
    for (k858, x859) in v.as_object().into_iter().flatten() {
        let at860 = &At::Key(at, k858);
        match k858.as_str() {
            "restart_application" => {
                refuse(!(x859.is_boolean()), at860, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x859.is_string()), at860, "not string")?;
                refuse(!fits(&RE_4, x859), at860, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x859, at860)?;
            }
            "operation_digest" => {
                check_manifest_digest(x859, at860)?;
            }
            "tenant_id" => {
                check_tenant_id(x859, at860)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x859, at860)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x859, at860)?;
            }
            "network_authority" => {
                check_node_network_authority(x859, at860)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x859)), at860, "not integer")?;
                refuse(below(x859, 1), at860, "below 1")?;
                refuse(above(x859, 32), at860, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x859)), at860, "not integer")?;
                refuse(below(x859, 1), at860, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x859, at860)?;
            }
            _ => {
                return at860.fail("unknown field");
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
    for (k861, x862) in v.as_object().into_iter().flatten() {
        let at863 = &At::Key(at, k861);
        match k861.as_str() {
            "node" => {
                check_node_record(x862, at863)?;
            }
            "ends" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
            }
            "restores" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x862)), at863, "not integer")?;
                refuse(below(x862, 0), at863, "below 0")?;
            }
            _ => {
                return at863.fail("unknown field");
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
    for (k864, x865) in v.as_object().into_iter().flatten() {
        let at866 = &At::Key(at, k864);
        match k864.as_str() {
            "mutation" => {
                check_node_mutation_request(x865, at866)?;
            }
            "execution_id" => {
                check_execution_id(x865, at866)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x865, at866)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x865, at866)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x865, at866)?;
            }
            _ => {
                return at866.fail("unknown field");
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
    for (k867, x868) in v.as_object().into_iter().flatten() {
        let at869 = &At::Key(at, k867);
        match k867.as_str() {
            "operation_id" => {
                check_operation_id(x868, at869)?;
            }
            "blocks" => {
                refuse(!(is_integer(x868)), at869, "not integer")?;
                refuse(below(x868, 0), at869, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x868)), at869, "not integer")?;
                refuse(below(x868, 1), at869, "below 1")?;
            }
            _ => {
                return at869.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k870, x871) in v.as_object().into_iter().flatten() {
        let at872 = &At::Key(at, k870);
        match k870.as_str() {
            "mutation" => {
                check_node_mutation_request(x871, at872)?;
            }
            _ => {
                return at872.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k873, x874) in v.as_object().into_iter().flatten() {
        let at875 = &At::Key(at, k873);
        match k873.as_str() {
            "tenancy" => {
                check_tenancy(x874, at875)?;
            }
            "execution_id" => {
                check_execution_id(x874, at875)?;
            }
            _ => {
                return at875.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k876, x877) in v.as_object().into_iter().flatten() {
        let at878 = &At::Key(at, k876);
        match k876.as_str() {
            "export_path" => {
                refuse(!(x877.is_string()), at878, "not string")?;
                refuse(chars_below(x877, 2), at878, "shorter than 2 characters")?;
                refuse(
                    chars_above(x877, 4096),
                    at878,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x877.is_array()), at878, "not array")?;
                refuse(items_above(x877, 16), at878, "more than 16 items")?;
                for (i, x879) in x877.as_array().into_iter().flatten().enumerate() {
                    let at880 = &At::Index(at878, i);
                    check_node_export(x879, at880)?;
                }
            }
            _ => {
                return at878.fail("unknown field");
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
    for (k881, x882) in v.as_object().into_iter().flatten() {
        let at883 = &At::Key(at, k881);
        match k881.as_str() {
            "mutation" => {
                check_node_mutation_request(x882, at883)?;
            }
            "labels" => {
                refuse(!(x882.is_object()), at883, "not object")?;
                for (k884, x885) in x882.as_object().into_iter().flatten() {
                    let at886 = &At::Key(at883, k884);
                    refuse(!(x885.is_string()), at886, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x882, at883)?;
            }
            _ => {
                return at883.fail("unknown field");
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
    for (k887, x888) in v.as_object().into_iter().flatten() {
        let at889 = &At::Key(at, k887);
        match k887.as_str() {
            "tenant_id" => {
                check_tenant_id(x888, at889)?;
            }
            "cursor" => {
                refuse(
                    !(x888.is_string() || x888.is_null()),
                    at889,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x888)), at889, "not integer")?;
                refuse(below(x888, 1), at889, "below 1")?;
                refuse(above(x888, 1000), at889, "above 1000")?;
            }
            "labels" => {
                refuse(!(x888.is_object()), at889, "not object")?;
                refuse(fields_above(x888, 16), at889, "more than 16 fields")?;
                for (k890, x891) in x888.as_object().into_iter().flatten() {
                    let at892 = &At::Key(at889, k890);
                    refuse(!(x891.is_string()), at892, "not string")?;
                }
            }
            "states" => {
                refuse(!(x888.is_array()), at889, "not array")?;
                refuse(items_above(x888, 32), at889, "more than 32 items")?;
                for (i, x893) in x888.as_array().into_iter().flatten().enumerate() {
                    let at894 = &At::Index(at889, i);
                    check_node_sandbox_lifecycle(x893, at894)?;
                }
            }
            _ => {
                return at889.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k895, x896) in v.as_object().into_iter().flatten() {
        let at897 = &At::Key(at, k895);
        match k895.as_str() {
            "sandboxes" => {
                refuse(!(x896.is_array()), at897, "not array")?;
                for (i, x898) in x896.as_array().into_iter().flatten().enumerate() {
                    let at899 = &At::Index(at897, i);
                    check_node_sandbox_record(x898, at899)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x896.is_string() || x896.is_null()),
                    at897,
                    "not string or null",
                )?;
            }
            _ => {
                return at897.fail("unknown field");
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
    for (k900, x901) in v.as_object().into_iter().flatten() {
        let at902 = &At::Key(at, k900);
        match k900.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x901, at902)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x901, at902).is_ok())
                    + usize::from(x901.is_null());
                refuse(
                    matched != 1,
                    at902,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x901, at902)?;
            }
            "template_ref" => {
                refuse(!(x901.is_string()), at902, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x901, at902)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x901, at902)?;
            }
            "backend" => {
                check_node_backend(x901, at902)?;
            }
            "cpu_template" => {
                refuse(!(x901.is_string()), at902, "not string")?;
                refuse(chars_below(x901, 1), at902, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x901, at902)?;
            }
            "tenancy" => {
                check_tenancy(x901, at902)?;
            }
            "owner" => {
                check_node_instance_key(x901, at902)?;
            }
            "seq" => {
                check_node_sequence(x901, at902)?;
            }
            "resources" => {
                check_resource_request(x901, at902)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
                refuse(below(x901, 1), at902, "below 1")?;
                refuse(above(x901, 32), at902, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x901, at902)?;
            }
            "class" => {
                check_sandbox_class(x901, at902)?;
            }
            "limits" => {
                check_sandbox_limits(x901, at902)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x901, at902)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x901, at902)?;
            }
            "labels" => {
                refuse(!(x901.is_object()), at902, "not object")?;
                for (k903, x904) in x901.as_object().into_iter().flatten() {
                    let at905 = &At::Key(at902, k903);
                    refuse(!(x904.is_string()), at905, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x901, at902)?;
            }
            "effective_network" => {
                check_node_effective_network(x901, at902)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x901, at902).is_ok())
                    + usize::from(x901.is_null());
                refuse(
                    matched != 1,
                    at902,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x901, at902).is_ok())
                    + usize::from(x901.is_null());
                refuse(
                    matched != 1,
                    at902,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x901, at902).is_ok())
                    + usize::from(x901.is_null());
                refuse(
                    matched != 1,
                    at902,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x901, at902)?;
            }
            "application_start" => {
                check_application_start(x901, at902)?;
            }
            "warm_key" => {
                check_warm_key(x901, at902)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x901, at902)?;
            }
            "ended_here" => {
                refuse(!(x901.is_boolean()), at902, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x901.is_boolean()), at902, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x901.is_array()), at902, "not array")?;
                refuse(items_above(x901, 64), at902, "more than 64 items")?;
                for (i, x906) in x901.as_array().into_iter().flatten().enumerate() {
                    let at907 = &At::Index(at902, i);
                    check_node_mount_declaration(x906, at907)?;
                }
            }
            "kept_versions" => {
                check_node_kept_versions(x901, at902)?;
            }
            "live_fs" => {
                check_node_live_fs(x901, at902)?;
            }
            "toolkit_mounts" => {
                refuse(!(x901.is_array()), at902, "not array")?;
                refuse(items_above(x901, 8), at902, "more than 8 items")?;
                for (i, x908) in x901.as_array().into_iter().flatten().enumerate() {
                    let at909 = &At::Index(at902, i);
                    check_node_toolkit_mount(x908, at909)?;
                }
            }
            "export_path" => {
                refuse(!(x901.is_string()), at902, "not string")?;
                refuse(chars_below(x901, 2), at902, "shorter than 2 characters")?;
                refuse(
                    chars_above(x901, 4096),
                    at902,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x901.is_array()), at902, "not array")?;
                refuse(items_above(x901, 16), at902, "more than 16 items")?;
                for (i, x910) in x901.as_array().into_iter().flatten().enumerate() {
                    let at911 = &At::Index(at902, i);
                    check_node_export(x910, at911)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x901, at902)?;
            }
            "replicated_at" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
            }
            "created_at" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
            }
            _ => {
                return at902.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sequence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(!fits(&RE_16, v), at, "does not match ^[1-9][0-9]{0,18}$")?;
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
    refuse(!fits(&RE_17, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_node_take_lost_stock(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "ended"), at, "missing field ended")?;
    for (k912, x913) in v.as_object().into_iter().flatten() {
        let at914 = &At::Key(at, k912);
        match k912.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x913, at914)?;
            }
            "ended" => {
                refuse(!(x913.is_boolean()), at914, "not boolean")?;
            }
            _ => {
                return at914.fail("unknown field");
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
    for (k915, x916) in v.as_object().into_iter().flatten() {
        let at917 = &At::Key(at, k915);
        match k915.as_str() {
            "restart_application" => {
                refuse(!(x916.is_boolean()), at917, "not boolean")?;
            }
            "env" => {
                refuse(!(x916.is_object()), at917, "not object")?;
                refuse(fields_above(x916, 128), at917, "more than 128 fields")?;
                for (k918, x919) in x916.as_object().into_iter().flatten() {
                    let at920 = &At::Key(at917, k918);
                    refuse(!(x919.is_string()), at920, "not string")?;
                    refuse(
                        chars_above(x919, 32768),
                        at920,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x916)), at917, "not integer")?;
                refuse(below(x916, 1), at917, "below 1")?;
            }
            "request_id" => {
                refuse(!(x916.is_string()), at917, "not string")?;
                refuse(!fits(&RE_4, x916), at917, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x916, at917)?;
            }
            "operation_id" => {
                check_operation_id(x916, at917)?;
            }
            "tenant_id" => {
                check_tenant_id(x916, at917)?;
            }
            "key" => {
                check_warm_key(x916, at917)?;
            }
            "resources" => {
                check_resource_request(x916, at917)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x916, at917)?;
            }
            "network" => {
                check_node_network_input(x916, at917)?;
            }
            "labels" => {
                refuse(!(x916.is_object()), at917, "not object")?;
                for (k921, x922) in x916.as_object().into_iter().flatten() {
                    let at923 = &At::Key(at917, k921);
                    refuse(!(x922.is_string()), at923, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x916, at917)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x916, at917)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x916, at917)?;
            }
            "mounts" => {
                refuse(!(x916.is_array()), at917, "not array")?;
                refuse(items_above(x916, 16), at917, "more than 16 items")?;
                for (i, x924) in x916.as_array().into_iter().flatten().enumerate() {
                    let at925 = &At::Index(at917, i);
                    check_node_mount_declaration(x924, at925)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x916, at917)?;
            }
            "toolkit_mounts" => {
                refuse(!(x916.is_array()), at917, "not array")?;
                refuse(items_above(x916, 8), at917, "more than 8 items")?;
                for (i, x926) in x916.as_array().into_iter().flatten().enumerate() {
                    let at927 = &At::Index(at917, i);
                    check_node_toolkit_mount(x926, at927)?;
                }
            }
            "export_path" => {
                refuse(!(x916.is_string()), at917, "not string")?;
                refuse(chars_below(x916, 2), at917, "shorter than 2 characters")?;
                refuse(
                    chars_above(x916, 4096),
                    at917,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at917.fail("unknown field");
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
    for (k928, x929) in v.as_object().into_iter().flatten() {
        let at930 = &At::Key(at, k928);
        match k928.as_str() {
            "outcome" => {
                check_node_take_outcome(x929, at930)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x929, at930).is_ok())
                    + usize::from(x929.is_null());
                refuse(
                    matched != 1,
                    at930,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stock" => {
                check_node_take_lost_stock(x929, at930)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x929, at930).is_ok())
                    + usize::from(x929.is_null());
                refuse(
                    matched != 1,
                    at930,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at930.fail("unknown field");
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
    for (k931, x932) in v.as_object().into_iter().flatten() {
        let at933 = &At::Key(at, k931);
        match k931.as_str() {
            "mutation" => {
                check_node_mutation_request(x932, at933)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x932, at933)?;
            }
            "workload" => {
                check_node_workload(x932, at933)?;
            }
            "resources" => {
                check_resource_request(x932, at933)?;
            }
            "artifact_id" => {
                check_artifact_id(x932, at933)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x932, at933).is_ok())
                    + usize::from(x932.is_null());
                refuse(
                    matched != 1,
                    at933,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x932, at933)?;
            }
            "hydrate" => {
                refuse(!(x932.is_boolean()), at933, "not boolean")?;
            }
            _ => {
                return at933.fail("unknown field");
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
    for (k934, x935) in v.as_object().into_iter().flatten() {
        let at936 = &At::Key(at, k934);
        match k934.as_str() {
            "mutation" => {
                check_node_mutation_request(x935, at936)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x935, at936)?;
            }
            "object_compression" => {
                check_object_compression(x935, at936)?;
            }
            "origin" => {
                refuse(!(x935.is_string()), at936, "not string")?;
                refuse(chars_below(x935, 1), at936, "shorter than 1 characters")?;
                refuse(chars_above(x935, 128), at936, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x935, at936)?;
            }
            "startup" => {
                check_node_publish_startup(x935, at936)?;
            }
            "drop_page_cache" => {
                refuse(!(x935.is_boolean()), at936, "not boolean")?;
            }
            _ => {
                return at936.fail("unknown field");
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
    for (k937, x938) in v.as_object().into_iter().flatten() {
        let at939 = &At::Key(at, k937);
        match k937.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x938, at939)?;
            }
            "manifest" => {
                refuse(!(x938.is_object()), at939, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x938.is_array()), at939, "not array")?;
                refuse(items_above(x938, 5), at939, "more than 5 items")?;
                for (i, x940) in x938.as_array().into_iter().flatten().enumerate() {
                    let at941 = &At::Index(at939, i);
                    refuse(!(x940.is_object()), at941, "not object")?;
                }
            }
            "images" => {
                refuse(!(x938.is_array()), at939, "not array")?;
                refuse(items_below(x938, 1), at939, "fewer than 1 items")?;
                refuse(items_above(x938, 6), at939, "more than 6 items")?;
                for (i, x942) in x938.as_array().into_iter().flatten().enumerate() {
                    let at943 = &At::Index(at939, i);
                    check_published_image(x942, at943)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x938.is_string()), at939, "not string")?;
                refuse(
                    !fits(&RE_3, x938),
                    at939,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x938.is_array()), at939, "not array")?;
                refuse(items_above(x938, 4096), at939, "more than 4096 items")?;
                for (i, x944) in x938.as_array().into_iter().flatten().enumerate() {
                    let at945 = &At::Index(at939, i);
                    check_object_copy_ref(x944, at945)?;
                }
            }
            "durable_location" => {
                refuse(!(x938.is_string()), at939, "not string")?;
                refuse(chars_below(x938, 1), at939, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x938)), at939, "not integer")?;
                refuse(below(x938, 0), at939, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x938, at939)?;
            }
            _ => {
                return at939.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k946, x947) in v.as_object().into_iter().flatten() {
        let at948 = &At::Key(at, k946);
        match k946.as_str() {
            "operation_id" => {
                check_operation_id(x947, at948)?;
            }
            "state" => {
                check_node_toolkit_build_state(x947, at948)?;
            }
            "digest" => {
                check_node_image_digest(x947, at948)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x947)), at948, "not integer")?;
                refuse(below(x947, 1), at948, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x947, at948)?;
            }
            "origin" => {
                refuse(!(x947.is_string()), at948, "not string")?;
                refuse(chars_below(x947, 1), at948, "shorter than 1 characters")?;
                refuse(chars_above(x947, 256), at948, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x947.is_string()), at948, "not string")?;
                refuse(
                    chars_above(x947, 4096),
                    at948,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at948.fail("unknown field");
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
    for (k949, x950) in v.as_object().into_iter().flatten() {
        let at951 = &At::Key(at, k949);
        match k949.as_str() {
            "operation_id" => {
                check_operation_id(x950, at951)?;
            }
            "toolkit" => {
                check_artifact_id(x950, at951)?;
            }
            "tenant_id" => {
                check_tenant_id(x950, at951)?;
            }
            "source" => {
                check_node_toolkit_source(x950, at951)?;
            }
            "format" => {
                check_node_toolkit_format(x950, at951)?;
            }
            "extract" => {
                refuse(!(x950.is_boolean()), at951, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x950, at951)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x950)), at951, "not integer")?;
                refuse(below(x950, 4096), at951, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x950)), at951, "not integer")?;
                refuse(below(x950, 0), at951, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x950.is_array()), at951, "not array")?;
                refuse(items_above(x950, 256), at951, "more than 256 items")?;
                for (i, x952) in x950.as_array().into_iter().flatten().enumerate() {
                    let at953 = &At::Index(at951, i);
                    refuse(!(x952.is_string()), at953, "not string")?;
                    refuse(chars_below(x952, 1), at953, "shorter than 1 characters")?;
                    refuse(chars_above(x952, 253), at953, "longer than 253 characters")?;
                }
            }
            _ => {
                return at951.fail("unknown field");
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
    for (k954, x955) in v.as_object().into_iter().flatten() {
        let at956 = &At::Key(at, k954);
        match k954.as_str() {
            "toolkit" => {
                check_artifact_id(x955, at956)?;
            }
            "digest" => {
                check_node_image_digest(x955, at956)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x955)), at956, "not integer")?;
                refuse(below(x955, 1), at956, "below 1")?;
            }
            "path" => {
                refuse(!(x955.is_string()), at956, "not string")?;
                refuse(chars_below(x955, 2), at956, "shorter than 2 characters")?;
                refuse(
                    chars_above(x955, 4096),
                    at956,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x955, at956)?;
            }
            "index" => {
                refuse(!(is_integer(x955)), at956, "not integer")?;
                refuse(below(x955, 0), at956, "below 0")?;
                refuse(above(x955, 23), at956, "above 23")?;
            }
            "copy" => {
                refuse(!(x955.is_string()), at956, "not string")?;
                refuse(!fits(&RE_4, x955), at956, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at956.fail("unknown field");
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
    for (k957, x958) in v.as_object().into_iter().flatten() {
        let at959 = &At::Key(at, k957);
        match k957.as_str() {
            "uid" => {
                refuse(!(is_integer(x958)), at959, "not integer")?;
                refuse(below(x958, 0), at959, "below 0")?;
                refuse(above(x958, 4294967294), at959, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x958)), at959, "not integer")?;
                refuse(below(x958, 0), at959, "below 0")?;
                refuse(above(x958, 4294967294), at959, "above 4294967294")?;
            }
            _ => {
                return at959.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k960, x961) in v.as_object().into_iter().flatten() {
        let at962 = &At::Key(at, k960);
        match k960.as_str() {
            "url" => {
                refuse(!(x961.is_string()), at962, "not string")?;
                refuse(chars_below(x961, 8), at962, "shorter than 8 characters")?;
                refuse(
                    chars_above(x961, 4096),
                    at962,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x961.is_string()), at962, "not string")?;
                refuse(chars_below(x961, 8), at962, "shorter than 8 characters")?;
                refuse(
                    chars_above(x961, 1024),
                    at962,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x961.is_string()), at962, "not string")?;
                refuse(chars_below(x961, 1), at962, "shorter than 1 characters")?;
                refuse(chars_above(x961, 64), at962, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x961.is_string()), at962, "not string")?;
                refuse(chars_below(x961, 1), at962, "shorter than 1 characters")?;
                refuse(chars_above(x961, 256), at962, "longer than 256 characters")?;
            }
            "secret_access_key" => {
                refuse(!(x961.is_string()), at962, "not string")?;
                refuse(chars_below(x961, 1), at962, "shorter than 1 characters")?;
                refuse(
                    chars_above(x961, 1024),
                    at962,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x961.is_string()), at962, "not string")?;
                refuse(chars_below(x961, 1), at962, "shorter than 1 characters")?;
                refuse(
                    chars_above(x961, 4096),
                    at962,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at962.fail("unknown field");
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
    for (k963, x964) in v.as_object().into_iter().flatten() {
        let at965 = &At::Key(at, k963);
        match k963.as_str() {
            "mutation" => {
                check_node_mutation_request(x964, at965)?;
            }
            "expected_instance" => {
                check_node_instance_key(x964, at965)?;
            }
            "run" => {
                check_node_run_fence(x964, at965)?;
            }
            "update" => {
                check_update_environment_request(x964, at965)?;
            }
            _ => {
                return at965.fail("unknown field");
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
    for (k966, x967) in v.as_object().into_iter().flatten() {
        let at968 = &At::Key(at, k966);
        match k966.as_str() {
            "mutation" => {
                check_node_mutation_request(x967, at968)?;
            }
            "expected_instance" => {
                check_node_instance_key(x967, at968)?;
            }
            "run" => {
                check_node_run_fence(x967, at968)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x967)), at968, "not integer")?;
                refuse(below(x967, 1), at968, "below 1")?;
            }
            "network" => {
                check_node_network_input(x967, at968)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x967)), at968, "not integer")?;
                refuse(below(x967, 1), at968, "below 1")?;
                refuse(above(x967, 30000), at968, "above 30000")?;
            }
            _ => {
                return at968.fail("unknown field");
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
    for (k969, x970) in v.as_object().into_iter().flatten() {
        let at971 = &At::Key(at, k969);
        match k969.as_str() {
            "tenant_id" => {
                check_tenant_id(x970, at971)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x970, at971)?;
            }
            _ => {
                return at971.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k972, x973) in v.as_object().into_iter().flatten() {
        let at974 = &At::Key(at, k972);
        match k972.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x973, at974)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x973, at974).is_ok())
                    + usize::from(x973.is_null());
                refuse(
                    matched != 1,
                    at974,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at974.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k975, x976) in v.as_object().into_iter().flatten() {
        let at977 = &At::Key(at, k975);
        match k975.as_str() {
            "tenant_id" => {
                check_tenant_id(x976, at977)?;
            }
            "key" => {
                check_warm_key(x976, at977)?;
            }
            _ => {
                return at977.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k978, x979) in v.as_object().into_iter().flatten() {
        let at980 = &At::Key(at, k978);
        match k978.as_str() {
            "sandboxes" => {
                refuse(!(x979.is_array()), at980, "not array")?;
                refuse(items_above(x979, 1024), at980, "more than 1024 items")?;
                for (i, x981) in x979.as_array().into_iter().flatten().enumerate() {
                    let at982 = &At::Index(at980, i);
                    check_node_warm_listed(x981, at982)?;
                }
            }
            "truncated" => {
                refuse(!(x979.is_boolean()), at980, "not boolean")?;
            }
            _ => {
                return at980.fail("unknown field");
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
    for (k983, x984) in v.as_object().into_iter().flatten() {
        let at985 = &At::Key(at, k983);
        match k983.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x984, at985)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x984)), at985, "not integer")?;
                refuse(below(x984, 0), at985, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x984.is_boolean()), at985, "not boolean")?;
            }
            _ => {
                return at985.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k986, x987) in v.as_object().into_iter().flatten() {
        let at988 = &At::Key(at, k986);
        match k986.as_str() {
            "key" => {
                check_warm_key(x987, at988)?;
            }
            "frozen" => {
                refuse(!(x987.is_boolean()), at988, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x987.is_boolean()), at988, "not boolean")?;
            }
            _ => {
                return at988.fail("unknown field");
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
    for (k989, x990) in v.as_object().into_iter().flatten() {
        let at991 = &At::Key(at, k989);
        match k989.as_str() {
            "epoch" => {
                check_feed_epoch(x990, at991)?;
            }
            "reset" => {
                refuse(!(x990.is_boolean()), at991, "not boolean")?;
            }
            "more" => {
                refuse(!(x990.is_boolean()), at991, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x990)), at991, "not integer")?;
                refuse(below(x990, 0), at991, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x990)), at991, "not integer")?;
                refuse(below(x990, 0), at991, "below 0")?;
            }
            "events" => {
                refuse(!(x990.is_array()), at991, "not array")?;
                for (i, x992) in x990.as_array().into_iter().flatten().enumerate() {
                    let at993 = &At::Index(at991, i);
                    check_node_watch_event(x992, at993)?;
                }
            }
            _ => {
                return at991.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k994, x995) in v.as_object().into_iter().flatten() {
        let at996 = &At::Key(at, k994);
        match k994.as_str() {
            "revision" => {
                refuse(!(is_integer(x995)), at996, "not integer")?;
                refuse(below(x995, 1), at996, "below 1")?;
            }
            "node" => {
                check_node_record(x995, at996)?;
            }
            _ => {
                return at996.fail("unknown field");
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
    for (k997, x998) in v.as_object().into_iter().flatten() {
        let at999 = &At::Key(at, k997);
        match k997.as_str() {
            "restart_application" => {
                refuse(!(x998.is_boolean()), at999, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x998, at999)?;
            }
            "start" => {
                check_node_start(x998, at999)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x998)), at999, "not integer")?;
                refuse(below(x998, 1), at999, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x998, at999)?;
            }
            "network" => {
                check_node_network_input(x998, at999)?;
            }
            "labels" => {
                refuse(!(x998.is_object()), at999, "not object")?;
                for (k1000, x1001) in x998.as_object().into_iter().flatten() {
                    let at1002 = &At::Key(at999, k1000);
                    refuse(!(x1001.is_string()), at1002, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x998, at999)?;
            }
            "limits" => {
                check_sandbox_limits(x998, at999)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x998, at999)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x998, at999)?;
            }
            "remote_memory" => {
                refuse(!(x998.is_array()), at999, "not array")?;
                refuse(items_above(x998, 1), at999, "more than 1 items")?;
                refuse(!unique(x998), at999, "items repeat")?;
                for (i, x1003) in x998.as_array().into_iter().flatten().enumerate() {
                    let at1004 = &At::Index(at999, i);
                    check_remote_memory_backend(x1003, at1004)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x998, at999)?;
            }
            "archive_target" => {
                check_archive_target(x998, at999)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x998)), at999, "not integer")?;
                refuse(below(x998, 0), at999, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x998, at999)?;
            }
            "env" => {
                refuse(!(x998.is_object()), at999, "not object")?;
                refuse(fields_above(x998, 128), at999, "more than 128 fields")?;
                for (k1005, x1006) in x998.as_object().into_iter().flatten() {
                    let at1007 = &At::Key(at999, k1005);
                    refuse(!(x1006.is_string()), at1007, "not string")?;
                    refuse(
                        chars_above(x1006, 32768),
                        at1007,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at999.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k1008, x1009) in v.as_object().into_iter().flatten() {
        let at1010 = &At::Key(at, k1008);
        match k1008.as_str() {
            "nodes" => {
                refuse(!(x1009.is_array()), at1010, "not array")?;
                for (i, x1011) in x1009.as_array().into_iter().flatten().enumerate() {
                    let at1012 = &At::Index(at1010, i);
                    check_node_heard(x1011, at1012)?;
                }
            }
            _ => {
                return at1010.fail("unknown field");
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
    for (k1013, x1014) in v.as_object().into_iter().flatten() {
        let at1015 = &At::Key(at, k1013);
        match k1013.as_str() {
            "name" => {
                check_origin_object_name(x1014, at1015)?;
            }
            "copy" => {
                check_copy_id(x1014, at1015)?;
            }
            "new" => {
                refuse(!(x1014.is_boolean()), at1015, "not boolean")?;
            }
            _ => {
                return at1015.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k1016, x1017) in v.as_object().into_iter().flatten() {
        let at1018 = &At::Key(at, k1016);
        match k1016.as_str() {
            "reached" => {
                refuse(!(x1017.is_array()), at1018, "not array")?;
                for (i, x1019) in x1017.as_array().into_iter().flatten().enumerate() {
                    let at1020 = &At::Index(at1018, i);
                    check_origin_object_key(x1019, at1020)?;
                }
            }
            _ => {
                return at1018.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1021, x1022) in v.as_object().into_iter().flatten() {
        let at1023 = &At::Key(at, k1021);
        match k1021.as_str() {
            "keys" => {
                refuse(!(x1022.is_array()), at1023, "not array")?;
                refuse(items_above(x1022, 1000), at1023, "more than 1000 items")?;
                for (i, x1024) in x1022.as_array().into_iter().flatten().enumerate() {
                    let at1025 = &At::Index(at1023, i);
                    check_origin_object_key(x1024, at1025)?;
                }
            }
            _ => {
                return at1023.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k1026, x1027) in v.as_object().into_iter().flatten() {
        let at1028 = &At::Key(at, k1026);
        match k1026.as_str() {
            "operations" => {
                refuse(!(x1027.is_array()), at1028, "not array")?;
                for (i, x1029) in x1027.as_array().into_iter().flatten().enumerate() {
                    let at1030 = &At::Index(at1028, i);
                    check_internal_operation_view(x1029, at1030)?;
                }
            }
            _ => {
                return at1028.fail("unknown field");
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
    for (k1031, x1032) in v.as_object().into_iter().flatten() {
        let at1033 = &At::Key(at, k1031);
        match k1031.as_str() {
            "operation_id" => {
                check_operation_id(x1032, at1033)?;
            }
            "tenant_id" => {
                check_tenant_id(x1032, at1033)?;
            }
            "idempotency_key" => {
                refuse(!(x1032.is_string()), at1033, "not string")?;
                refuse(chars_below(x1032, 1), at1033, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1032, 256),
                    at1033,
                    "longer than 256 characters",
                )?;
            }
            "request_digest" => {
                check_manifest_digest(x1032, at1033)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x1032, at1033).is_ok())
                    + usize::from(x1032.is_null());
                refuse(
                    matched != 1,
                    at1033,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x1032, at1033)?;
            }
            "requested_completion" => {
                check_requested_completion(x1032, at1033)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x1032, at1033).is_ok())
                    + usize::from(x1032.is_null());
                refuse(
                    matched != 1,
                    at1033,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x1032, at1033).is_ok())
                    + usize::from(x1032.is_null());
                refuse(
                    matched != 1,
                    at1033,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1032.is_array()), at1033, "not array")?;
                for (i, x1034) in x1032.as_array().into_iter().flatten().enumerate() {
                    let at1035 = &At::Index(at1033, i);
                    check_internal_operation_child(x1034, at1035)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x1032)), at1033, "not integer")?;
            }
            _ => {
                return at1033.fail("unknown field");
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
    for (k1036, x1037) in v.as_object().into_iter().flatten() {
        let at1038 = &At::Key(at, k1036);
        match k1036.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x1037)), at1038, "not integer")?;
                refuse(below(x1037, 1), at1038, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x1037, at1038)?;
            }
            _ => {
                return at1038.fail("unknown field");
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
    for (k1039, x1040) in v.as_object().into_iter().flatten() {
        let at1041 = &At::Key(at, k1039);
        match k1039.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x1040)), at1041, "not integer")?;
                refuse(below(x1040, 0), at1041, "below 0")?;
            }
            "events" => {
                refuse(!(x1040.is_array()), at1041, "not array")?;
                for (i, x1042) in x1040.as_array().into_iter().flatten().enumerate() {
                    let at1043 = &At::Index(at1041, i);
                    check_operation_event(x1042, at1043)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x1040) || x1040.is_null()),
                    at1041,
                    "not integer or null",
                )?;
            }
            _ => {
                return at1041.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1044, x1045) in v.as_object().into_iter().flatten() {
        let at1046 = &At::Key(at, k1044);
        match k1044.as_str() {
            "error" => {
                check_internal_error(x1045, at1046)?;
            }
            "caller" => {
                check_node_instance_key(x1045, at1046)?;
            }
            _ => {
                return at1046.fail("unknown field");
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
    for (k1047, x1048) in v.as_object().into_iter().flatten() {
        let at1049 = &At::Key(at, k1047);
        match k1047.as_str() {
            "operation_id" => {
                check_operation_id(x1048, at1049)?;
            }
            "revision" => {
                refuse(!(is_integer(x1048)), at1049, "not integer")?;
                refuse(below(x1048, 0), at1049, "below 0")?;
            }
            _ => {
                return at1049.fail("unknown field");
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
    for (k1050, x1051) in v.as_object().into_iter().flatten() {
        let at1052 = &At::Key(at, k1050);
        match k1050.as_str() {
            "operation_id" => {
                check_operation_id(x1051, at1052)?;
            }
            "granted" => {
                refuse(!(x1051.is_boolean()), at1052, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1051.is_string()), at1052, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1051)), at1052, "not integer")?;
                refuse(below(x1051, 1), at1052, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1051)), at1052, "not integer")?;
            }
            _ => {
                return at1052.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k1053, x1054) in v.as_object().into_iter().flatten() {
        let at1055 = &At::Key(at, k1053);
        match k1053.as_str() {
            "holder" => {
                refuse(!(x1054.is_string()), at1055, "not string")?;
                refuse(chars_below(x1054, 1), at1055, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1054, 256),
                    at1055,
                    "longer than 256 characters",
                )?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x1054)), at1055, "not integer")?;
                refuse(below(x1054, 1), at1055, "below 1")?;
                refuse(above(x1054, 3600), at1055, "above 3600")?;
            }
            _ => {
                return at1055.fail("unknown field");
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
    for (k1056, x1057) in v.as_object().into_iter().flatten() {
        let at1058 = &At::Key(at, k1056);
        match k1056.as_str() {
            "operations" => {
                refuse(!(x1057.is_array()), at1058, "not array")?;
                refuse(items_above(x1057, 512), at1058, "more than 512 items")?;
                for (i, x1059) in x1057.as_array().into_iter().flatten().enumerate() {
                    let at1060 = &At::Index(at1058, i);
                    check_operation_known(x1059, at1060)?;
                }
            }
            _ => {
                return at1058.fail("unknown field");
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
    for (k1061, x1062) in v.as_object().into_iter().flatten() {
        let at1063 = &At::Key(at, k1061);
        match k1061.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1062)), at1063, "not integer")?;
                refuse(below(x1062, 1), at1063, "below 1")?;
            }
            "holder" => {
                refuse(!(x1062.is_string()), at1063, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1062)), at1063, "not integer")?;
                refuse(below(x1062, 1), at1063, "below 1")?;
            }
            "status" => {
                check_operation_status(x1062, at1063)?;
            }
            "phase" => {
                check_operation_phase(x1062, at1063)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1062, at1063).is_ok())
                    + usize::from(x1062.is_null());
                refuse(
                    matched != 1,
                    at1063,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1062, at1063).is_ok())
                    + usize::from(x1062.is_null());
                refuse(
                    matched != 1,
                    at1063,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1062.is_array()), at1063, "not array")?;
                for (i, x1064) in x1062.as_array().into_iter().flatten().enumerate() {
                    let at1065 = &At::Index(at1063, i);
                    check_internal_operation_child(x1064, at1065)?;
                }
            }
            "result" => {
                refuse(
                    !(x1062.is_object() || x1062.is_null()),
                    at1063,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1062, at1063).is_ok())
                    + usize::from(x1062.is_null());
                refuse(
                    matched != 1,
                    at1063,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1063.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1066, x1067) in v.as_object().into_iter().flatten() {
        let at1068 = &At::Key(at, k1066);
        match k1066.as_str() {
            "copies" => {
                refuse(!(x1067.is_array()), at1068, "not array")?;
                for (i, x1069) in x1067.as_array().into_iter().flatten().enumerate() {
                    let at1070 = &At::Index(at1068, i);
                    check_origin_copies_answer_copies_item(x1069, at1070)?;
                }
            }
            _ => {
                return at1068.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1071, x1072) in v.as_object().into_iter().flatten() {
        let at1073 = &At::Key(at, k1071);
        match k1071.as_str() {
            "name" => {
                refuse(!(x1072.is_string()), at1073, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1072.is_string() || x1072.is_null()),
                    at1073,
                    "not string or null",
                )?;
            }
            _ => {
                return at1073.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1074, x1075) in v.as_object().into_iter().flatten() {
        let at1076 = &At::Key(at, k1074);
        match k1074.as_str() {
            "names" => {
                refuse(!(x1075.is_array()), at1076, "not array")?;
                refuse(items_below(x1075, 1), at1076, "fewer than 1 items")?;
                refuse(items_above(x1075, 4096), at1076, "more than 4096 items")?;
                refuse(!unique(x1075), at1076, "items repeat")?;
                for (i, x1077) in x1075.as_array().into_iter().flatten().enumerate() {
                    let at1078 = &At::Index(at1076, i);
                    refuse(!(x1077.is_string()), at1078, "not string")?;
                    refuse(chars_below(x1077, 1), at1078, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1076.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copy_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 256), at, "longer than 256 characters")?;
    refuse(!fits(&RE_18, v), at, "does not match ^(objects|roots)/")?;
    Ok(())
}

fn check_origin_copy_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k1079, x1080) in v.as_object().into_iter().flatten() {
        let at1081 = &At::Key(at, k1079);
        match k1079.as_str() {
            "keys" => {
                refuse(!(x1080.is_array()), at1081, "not array")?;
                for (i, x1082) in x1080.as_array().into_iter().flatten().enumerate() {
                    let at1083 = &At::Index(at1081, i);
                    check_origin_copy_key(x1082, at1083)?;
                }
            }
            "next" => {
                let matched = usize::from(check_origin_copy_key(x1080, at1081).is_ok())
                    + usize::from(x1080.is_null());
                refuse(
                    matched != 1,
                    at1081,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1081.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_12, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_origin_missing_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "lost"), at, "missing field lost")?;
    for (k1084, x1085) in v.as_object().into_iter().flatten() {
        let at1086 = &At::Key(at, k1084);
        match k1084.as_str() {
            "lost" => {
                refuse(!(is_integer(x1085)), at1086, "not integer")?;
                refuse(below(x1085, 0), at1086, "below 0")?;
            }
            _ => {
                return at1086.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_missing_copies(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1087, x1088) in v.as_object().into_iter().flatten() {
        let at1089 = &At::Key(at, k1087);
        match k1087.as_str() {
            "keys" => {
                refuse(!(x1088.is_array()), at1089, "not array")?;
                refuse(items_below(x1088, 1), at1089, "fewer than 1 items")?;
                refuse(items_above(x1088, 256), at1089, "more than 256 items")?;
                refuse(!unique(x1088), at1089, "items repeat")?;
                for (i, x1090) in x1088.as_array().into_iter().flatten().enumerate() {
                    let at1091 = &At::Index(at1089, i);
                    check_origin_copy_key(x1090, at1091)?;
                }
            }
            _ => {
                return at1089.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_object_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_19, v),
        at,
        "does not match ^(blobs/(sha256:[0-9a-f]{64}|uuid7:[0-9a-z]{8}-[0-9a-f]{12}7[0-9a-f]{19})|roots/sha256:[0-9a-f]{64})$",
    )?;
    Ok(())
}

fn check_origin_object_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_20, v),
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
    for (k1092, x1093) in v.as_object().into_iter().flatten() {
        let at1094 = &At::Key(at, k1092);
        match k1092.as_str() {
            "root" => {
                check_blob_digest(x1093, at1094)?;
            }
            "holders" => {
                refuse(!(x1093.is_array()), at1094, "not array")?;
                refuse(items_below(x1093, 1), at1094, "fewer than 1 items")?;
                refuse(items_above(x1093, 16), at1094, "more than 16 items")?;
                refuse(!unique(x1093), at1094, "items repeat")?;
                for (i, x1095) in x1093.as_array().into_iter().flatten().enumerate() {
                    let at1096 = &At::Index(at1094, i);
                    check_node_instance_key(x1095, at1096)?;
                }
            }
            _ => {
                return at1094.fail("unknown field");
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
    for (k1097, x1098) in v.as_object().into_iter().flatten() {
        let at1099 = &At::Key(at, k1097);
        match k1097.as_str() {
            "instance" => {
                check_node_instance_key(x1098, at1099)?;
            }
            "endpoint_id" => {
                refuse(!(x1098.is_string()), at1099, "not string")?;
                refuse(chars_below(x1098, 1), at1099, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1098, 256),
                    at1099,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1098.is_array()), at1099, "not array")?;
                refuse(items_above(x1098, 32), at1099, "more than 32 items")?;
                for (i, x1100) in x1098.as_array().into_iter().flatten().enumerate() {
                    let at1101 = &At::Index(at1099, i);
                    refuse(!(x1100.is_string()), at1101, "not string")?;
                }
            }
            _ => {
                return at1099.fail("unknown field");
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
    for (k1102, x1103) in v.as_object().into_iter().flatten() {
        let at1104 = &At::Key(at, k1102);
        match k1102.as_str() {
            "kind" => {
                refuse(!(x1103.is_string()), at1104, "not string")?;
                refuse(
                    !(matches!(x1103.as_str(), Some("pending"))),
                    at1104,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1103, at1104)?;
            }
            "tenancy" => {
                check_tenancy(x1103, at1104)?;
            }
            "operation_id" => {
                check_operation_id(x1103, at1104)?;
            }
            _ => {
                return at1104.fail("unknown field");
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
    for (k1105, x1106) in v.as_object().into_iter().flatten() {
        let at1107 = &At::Key(at, k1105);
        match k1105.as_str() {
            "artifact_id" => {
                check_artifact_id(x1106, at1107)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1106, at1107)?;
            }
            "source" => {
                check_node_instance_key(x1106, at1107)?;
            }
            "resume_mode" => {
                check_resume_mode(x1106, at1107)?;
            }
            "operation_id" => {
                check_operation_id(x1106, at1107)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1106.is_boolean()), at1107, "not boolean")?;
            }
            _ => {
                return at1107.fail("unknown field");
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
    for (k1108, x1109) in v.as_object().into_iter().flatten() {
        let at1110 = &At::Key(at, k1108);
        match k1108.as_str() {
            "role" => {
                check_published_image_role(x1109, at1110)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1109, at1110)?;
            }
            "filesystem" => {
                check_template_filesystem(x1109, at1110)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1109, at1110).is_ok())
                    + usize::from(x1109.is_null());
                refuse(
                    matched != 1,
                    at1110,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1110.fail("unknown field");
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
    for (k1111, x1112) in v.as_object().into_iter().flatten() {
        let at1113 = &At::Key(at, k1111);
        match k1111.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1112, at1113)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1112, at1113)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 1), at1113, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1112)), at1113, "not integer")?;
                refuse(below(x1112, 128), at1113, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1112, at1113)?;
            }
            _ => {
                return at1113.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1114, x1115) in v.as_object().into_iter().flatten() {
        let at1116 = &At::Key(at, k1114);
        match k1114.as_str() {
            "digest" => {
                check_node_image_digest(x1115, at1116)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1115)), at1116, "not integer")?;
                refuse(below(x1115, 1), at1116, "below 1")?;
            }
            "copy" => {
                refuse(!(x1115.is_string()), at1116, "not string")?;
                refuse(!fits(&RE_4, x1115), at1116, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1116.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1117, x1118) in v.as_object().into_iter().flatten() {
        let at1119 = &At::Key(at, k1117);
        match k1117.as_str() {
            "toolkits" => {
                refuse(!(x1118.is_array()), at1119, "not array")?;
                for (i, x1120) in x1118.as_array().into_iter().flatten().enumerate() {
                    let at1121 = &At::Index(at1119, i);
                    check_pushed_toolkit(x1120, at1121)?;
                }
            }
            _ => {
                return at1119.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1122) in v.as_array().into_iter().flatten().enumerate() {
        let at1123 = &At::Index(at, i);
        check_remote_memory_backend(x1122, at1123)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1124) in v.as_array().into_iter().flatten().enumerate() {
        let at1125 = &At::Index(at, i);
        check_rootfs_realization(x1124, at1125)?;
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
    for (k1126, x1127) in v.as_object().into_iter().flatten() {
        let at1128 = &At::Key(at, k1126);
        match k1126.as_str() {
            "publication_root" => {
                refuse(!(x1127.is_boolean()), at1128, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1127.is_boolean()), at1128, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1127.is_string()), at1128, "not string")?;
                refuse(!fits(&RE_1, x1127), at1128, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1127.is_array()), at1128, "not array")?;
                refuse(items_above(x1127, 8), at1128, "more than 8 items")?;
                for (i, x1129) in x1127.as_array().into_iter().flatten().enumerate() {
                    let at1130 = &At::Index(at1128, i);
                    check_range_provider_hint(x1129, at1130)?;
                }
            }
            "partial" => {
                refuse(!(x1127.is_boolean()), at1128, "not boolean")?;
                refuse(!(x1127.as_bool() == Some(true)), at1128, "not true")?;
            }
            _ => {
                return at1128.fail("unknown field");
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
    for (k1131, x1132) in v.as_object().into_iter().flatten() {
        let at1133 = &At::Key(at, k1131);
        match k1131.as_str() {
            "publication_root" => {
                refuse(!(x1132.is_boolean()), at1133, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1132.is_boolean()), at1133, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1132, at1133).is_ok())
                    + usize::from(x1132.is_null());
                refuse(
                    matched != 1,
                    at1133,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1132.is_string()), at1133, "not string")?;
                refuse(!fits(&RE_1, x1132), at1133, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1132, at1133).is_ok())
                    + usize::from(x1132.is_null());
                refuse(
                    matched != 1,
                    at1133,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1132.is_string()), at1133, "not string")?;
                refuse(chars_below(x1132, 1), at1133, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1132, 240),
                    at1133,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1132, at1133).is_ok())
                    + usize::from(x1132.is_null());
                refuse(
                    matched != 1,
                    at1133,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1133.fail("unknown field");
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
    for (k1134, x1135) in v.as_object().into_iter().flatten() {
        let at1136 = &At::Key(at, k1134);
        match k1134.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1135.is_string()), at1136, "not string")?;
                refuse(chars_below(x1135, 1), at1136, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1135, 256),
                    at1136,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1135.is_string() || x1135.is_null()),
                    at1136,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1135, 256),
                    at1136,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1135.is_string() || x1135.is_null()),
                    at1136,
                    "not string or null",
                )?;
                refuse(chars_above(x1135, 64), at1136, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1135.is_array()), at1136, "not array")?;
                refuse(items_above(x1135, 64), at1136, "more than 64 items")?;
                for (i, x1137) in x1135.as_array().into_iter().flatten().enumerate() {
                    let at1138 = &At::Index(at1136, i);
                    check_range_discovery_interest(x1137, at1138)?;
                }
            }
            _ => {
                return at1136.fail("unknown field");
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
    for (k1139, x1140) in v.as_object().into_iter().flatten() {
        let at1141 = &At::Key(at, k1139);
        match k1139.as_str() {
            "members_generation" => {
                refuse(!(x1140.is_string()), at1141, "not string")?;
                refuse(chars_below(x1140, 1), at1141, "shorter than 1 characters")?;
                refuse(chars_above(x1140, 64), at1141, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1140)), at1141, "not integer")?;
                refuse(below(x1140, 0), at1141, "below 0")?;
            }
            "members" => {
                refuse(!(x1140.is_array()), at1141, "not array")?;
                refuse(items_above(x1140, 256), at1141, "more than 256 items")?;
                for (i, x1142) in x1140.as_array().into_iter().flatten().enumerate() {
                    let at1143 = &At::Index(at1141, i);
                    check_range_peer_member(x1142, at1143)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1140.is_string() || x1140.is_null()),
                    at1141,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1140, 256),
                    at1141,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1140.is_array()), at1141, "not array")?;
                refuse(items_above(x1140, 64), at1141, "more than 64 items")?;
                for (i, x1144) in x1140.as_array().into_iter().flatten().enumerate() {
                    let at1145 = &At::Index(at1141, i);
                    check_range_discovery_coverage(x1144, at1145)?;
                }
            }
            _ => {
                return at1141.fail("unknown field");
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
    for (k1146, x1147) in v.as_object().into_iter().flatten() {
        let at1148 = &At::Key(at, k1146);
        match k1146.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1147, at1148)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1147)), at1148, "not integer")?;
                refuse(below(x1147, 0), at1148, "below 0")?;
            }
            _ => {
                return at1148.fail("unknown field");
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
    for (k1149, x1150) in v.as_object().into_iter().flatten() {
        let at1151 = &At::Key(at, k1149);
        match k1149.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1150, at1151)?;
            }
            "direct_addresses" => {
                refuse(!(x1150.is_array()), at1151, "not array")?;
                refuse(items_above(x1150, 32), at1151, "more than 32 items")?;
                for (i, x1152) in x1150.as_array().into_iter().flatten().enumerate() {
                    let at1153 = &At::Index(at1151, i);
                    refuse(!(x1152.is_string()), at1153, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1150.is_string()), at1151, "not string")?;
                refuse(
                    !fits(&RE_21, x1150),
                    at1151,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1150.is_string()), at1151, "not string")?;
                refuse(
                    !fits(&RE_21, x1150),
                    at1151,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1150)), at1151, "not integer")?;
                refuse(below(x1150, 0), at1151, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1150)), at1151, "not integer")?;
                refuse(below(x1150, 0), at1151, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1150)), at1151, "not integer")?;
                refuse(below(x1150, 0), at1151, "below 0")?;
            }
            _ => {
                return at1151.fail("unknown field");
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
    for (k1154, x1155) in v.as_object().into_iter().flatten() {
        let at1156 = &At::Key(at, k1154);
        match k1154.as_str() {
            "artifact_id" => {
                check_artifact_id(x1155, at1156)?;
            }
            "kind" => {
                check_artifact_kind(x1155, at1156)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1155, at1156)?;
            }
            "tenant_id" => {
                check_tenant_id(x1155, at1156)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1155.is_string()), at1156, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1155.is_string()), at1156, "not string")?;
                refuse(chars_below(x1155, 1), at1156, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1155, at1156)?;
            }
            "agent_wire" => {
                check_agent_wire(x1155, at1156)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1155, at1156).is_ok())
                    + usize::from(x1155.is_null());
                refuse(
                    matched != 1,
                    at1156,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1155, at1156)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1155) || x1155.is_null()),
                    at1156,
                    "not integer or null",
                )?;
                refuse(below(x1155, 1), at1156, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1155) || x1155.is_null()),
                    at1156,
                    "not integer or null",
                )?;
                refuse(below(x1155, 1), at1156, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1155) || x1155.is_null()),
                    at1156,
                    "not integer or null",
                )?;
                refuse(below(x1155, 1), at1156, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
                refuse(below(x1155, 1), at1156, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1155.is_string()), at1156, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1155)), at1156, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1155, at1156).is_ok())
                    + usize::from(x1155.is_null());
                refuse(
                    matched != 1,
                    at1156,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1155, at1156).is_ok())
                    + usize::from(x1155.is_null());
                refuse(
                    matched != 1,
                    at1156,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1155.is_array()), at1156, "not array")?;
                refuse(items_above(x1155, 8), at1156, "more than 8 items")?;
                for (i, x1157) in x1155.as_array().into_iter().flatten().enumerate() {
                    let at1158 = &At::Index(at1156, i);
                    check_peer_holder(x1157, at1158)?;
                }
            }
            _ => {
                return at1156.fail("unknown field");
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
    for (k1159, x1160) in v.as_object().into_iter().flatten() {
        let at1161 = &At::Key(at, k1159);
        match k1159.as_str() {
            "cell_id" => {
                refuse(!(x1160.is_string()), at1161, "not string")?;
            }
            "granted" => {
                refuse(!(x1160.is_boolean()), at1161, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1160.is_string()), at1161, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1160)), at1161, "not integer")?;
                refuse(below(x1160, 1), at1161, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1160)), at1161, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1160)), at1161, "not integer")?;
            }
            _ => {
                return at1161.fail("unknown field");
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
    for (k1162, x1163) in v.as_object().into_iter().flatten() {
        let at1164 = &At::Key(at, k1162);
        match k1162.as_str() {
            "holder" => {
                refuse(!(x1163.is_string()), at1164, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1163)), at1164, "not integer")?;
                refuse(below(x1163, 1), at1164, "below 1")?;
                refuse(above(x1163, 300), at1164, "above 300")?;
            }
            "release" => {
                refuse(!(x1163.is_boolean()), at1164, "not boolean")?;
            }
            _ => {
                return at1164.fail("unknown field");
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
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1166, at1167)?;
            }
            "tenancy" => {
                check_tenancy(x1166, at1167)?;
            }
            "operation_id" => {
                check_operation_id(x1166, at1167)?;
            }
            _ => {
                return at1167.fail("unknown field");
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
    for (k1168, x1169) in v.as_object().into_iter().flatten() {
        let at1170 = &At::Key(at, k1168);
        match k1168.as_str() {
            "artifact_id" => {
                check_artifact_id(x1169, at1170)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1169, at1170)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1169.is_string()), at1170, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1169.is_string()), at1170, "not string")?;
                refuse(chars_below(x1169, 1), at1170, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1169, at1170)?;
            }
            "agent_wire" => {
                check_agent_wire(x1169, at1170)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1169, at1170)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1169)), at1170, "not integer")?;
                refuse(below(x1169, 1), at1170, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1169)), at1170, "not integer")?;
                refuse(below(x1169, 1), at1170, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1169)), at1170, "not integer")?;
                refuse(below(x1169, 1), at1170, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1169)), at1170, "not integer")?;
                refuse(below(x1169, 1), at1170, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1169.is_string()), at1170, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1169, at1170).is_ok())
                    + usize::from(x1169.is_null());
                refuse(
                    matched != 1,
                    at1170,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1169, at1170).is_ok())
                    + usize::from(x1169.is_null());
                refuse(
                    matched != 1,
                    at1170,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1170.fail("unknown field");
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
    for (k1171, x1172) in v.as_object().into_iter().flatten() {
        let at1173 = &At::Key(at, k1171);
        match k1171.as_str() {
            "runtime" => {
                check_template_runtime(x1172, at1173)?;
            }
            "artifact_id" => {
                check_artifact_id(x1172, at1173)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1172, at1173)?;
            }
            "origin" => {
                refuse(!(x1172.is_string()), at1173, "not string")?;
                refuse(chars_below(x1172, 1), at1173, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1172, 128),
                    at1173,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1172.is_string()), at1173, "not string")?;
                refuse(chars_below(x1172, 1), at1173, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1172.is_array()), at1173, "not array")?;
                refuse(items_above(x1172, 4096), at1173, "more than 4096 items")?;
                for (i, x1174) in x1172.as_array().into_iter().flatten().enumerate() {
                    let at1175 = &At::Index(at1173, i);
                    check_object_copy_ref(x1174, at1175)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1172.is_array()), at1173, "not array")?;
                refuse(items_above(x1172, 5), at1173, "more than 5 items")?;
                for (i, x1176) in x1172.as_array().into_iter().flatten().enumerate() {
                    let at1177 = &At::Index(at1173, i);
                    refuse(!(x1176.is_object()), at1177, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1172, at1173)?;
            }
            "startups" => {
                refuse(!(x1172.is_array()), at1173, "not array")?;
                refuse(items_above(x1172, 8), at1173, "more than 8 items")?;
                for (i, x1178) in x1172.as_array().into_iter().flatten().enumerate() {
                    let at1179 = &At::Index(at1173, i);
                    check_registered_startup_ref(x1178, at1179)?;
                }
            }
            "level" => {
                check_distribution_level(x1172, at1173)?;
            }
            "flat_disk" => {
                refuse(!(x1172.is_boolean()), at1173, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1172.is_boolean()), at1173, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1172, at1173)?;
            }
            "kernel" => {
                check_tools_kernel(x1172, at1173)?;
            }
            "mount_slots" => {
                refuse(!(x1172.is_array()), at1173, "not array")?;
                refuse(items_above(x1172, 16), at1173, "more than 16 items")?;
                for (i, x1180) in x1172.as_array().into_iter().flatten().enumerate() {
                    let at1181 = &At::Index(at1173, i);
                    check_template_mount_slot(x1180, at1181)?;
                }
            }
            "start_vm" => {
                check_template_start_vm(x1172, at1173)?;
            }
            _ => {
                return at1173.fail("unknown field");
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
    for (i, x1182) in v.as_array().into_iter().flatten().enumerate() {
        let at1183 = &At::Index(at, i);
        check_remote_memory_backend(x1182, at1183)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1184, x1185) in v.as_object().into_iter().flatten() {
        let at1186 = &At::Key(at, k1184);
        match k1184.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1185, at1186)?;
            }
            "stale" => {
                refuse(!(x1185.is_array()), at1186, "not array")?;
                refuse(items_above(x1185, 4096), at1186, "more than 4096 items")?;
                for (i, x1187) in x1185.as_array().into_iter().flatten().enumerate() {
                    let at1188 = &At::Index(at1186, i);
                    check_origin_object_name(x1187, at1188)?;
                }
            }
            _ => {
                return at1186.fail("unknown field");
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
    for (k1189, x1190) in v.as_object().into_iter().flatten() {
        let at1191 = &At::Key(at, k1189);
        match k1189.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1190, at1191)?;
            }
            "tenancy" => {
                check_tenancy(x1190, at1191)?;
            }
            "round" => {
                refuse(!(is_integer(x1190)), at1191, "not integer")?;
                refuse(below(x1190, 1), at1191, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1190, at1191)?;
            }
            "artifact" => {
                check_archive_artifact(x1190, at1191)?;
            }
            "resume_mode" => {
                check_resume_mode(x1190, at1191)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1190, at1191)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1190)), at1191, "not integer")?;
            }
            _ => {
                return at1191.fail("unknown field");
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
    for (k1192, x1193) in v.as_object().into_iter().flatten() {
        let at1194 = &At::Key(at, k1192);
        match k1192.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1193, at1194)?;
            }
            _ => {
                return at1194.fail("unknown field");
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
    for (k1195, x1196) in v.as_object().into_iter().flatten() {
        let at1197 = &At::Key(at, k1195);
        match k1195.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1196, at1197)?;
            }
            "tenancy" => {
                check_tenancy(x1196, at1197)?;
            }
            _ => {
                return at1197.fail("unknown field");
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
    for (k1198, x1199) in v.as_object().into_iter().flatten() {
        let at1200 = &At::Key(at, k1198);
        match k1198.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "scratch_mib" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            _ => {
                return at1200.fail("unknown field");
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
    for (k1201, x1202) in v.as_object().into_iter().flatten() {
        let at1203 = &At::Key(at, k1201);
        match k1201.as_str() {
            "operation_id" => {
                refuse(!(x1202.is_string()), at1203, "not string")?;
                refuse(!fits(&RE_4, x1202), at1203, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1202.is_string()), at1203, "not string")?;
                refuse(!fits(&RE_4, x1202), at1203, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1202)), at1203, "not integer")?;
                refuse(below(x1202, 0), at1203, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1202)), at1203, "not integer")?;
                refuse(below(x1202, 0), at1203, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1202)), at1203, "not integer")?;
                refuse(below(x1202, 100), at1203, "below 100")?;
                refuse(above(x1202, 1860000), at1203, "above 1860000")?;
            }
            _ => {
                return at1203.fail("unknown field");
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
    for (k1204, x1205) in v.as_object().into_iter().flatten() {
        let at1206 = &At::Key(at, k1204);
        match k1204.as_str() {
            "family" => {
                refuse(!(x1205.is_string()), at1206, "not string")?;
                refuse(chars_below(x1205, 1), at1206, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1205, 512),
                    at1206,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1205)), at1206, "not integer")?;
                refuse(below(x1205, 0), at1206, "below 0")?;
            }
            "virt" => {
                check_virt(x1205, at1206)?;
            }
            _ => {
                return at1206.fail("unknown field");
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
    for (k1207, x1208) in v.as_object().into_iter().flatten() {
        let at1209 = &At::Key(at, k1207);
        match k1207.as_str() {
            "command" => {
                refuse(!(x1208.is_string()), at1209, "not string")?;
                refuse(
                    !(matches!(x1208.as_str(), Some("resume"))),
                    at1209,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1208, at1209)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1208, at1209)?;
            }
            "target" => {
                check_node_instance_key(x1208, at1209)?;
            }
            "operation_id" => {
                check_operation_id(x1208, at1209)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1208)), at1209, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1208, at1209)?;
            }
            _ => {
                return at1209.fail("unknown field");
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
    for (k1210, x1211) in v.as_object().into_iter().flatten() {
        let at1212 = &At::Key(at, k1210);
        match k1210.as_str() {
            "incarnations" => {
                refuse(!(x1211.is_array()), at1212, "not array")?;
                refuse(items_above(x1211, 256), at1212, "more than 256 items")?;
                for (i, x1213) in x1211.as_array().into_iter().flatten().enumerate() {
                    let at1214 = &At::Index(at1212, i);
                    check_node_instance_key(x1213, at1214)?;
                }
            }
            _ => {
                return at1212.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k1215, x1216) in v.as_object().into_iter().flatten() {
        let at1217 = &At::Key(at, k1215);
        match k1215.as_str() {
            "cell_id" => {
                refuse(!(x1216.is_string()), at1217, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1216)), at1217, "not integer")?;
                refuse(below(x1216, 1), at1217, "below 1")?;
            }
            "after" => {
                check_sandbox_id(x1216, at1217)?;
            }
            _ => {
                return at1217.fail("unknown field");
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
    for (k1218, x1219) in v.as_object().into_iter().flatten() {
        let at1220 = &At::Key(at, k1218);
        match k1218.as_str() {
            "ended" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "waiting" => {
                refuse(!(is_integer(x1219)), at1220, "not integer")?;
                refuse(below(x1219, 0), at1220, "below 0")?;
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1219, at1220).is_ok())
                    + usize::from(x1219.is_null());
                refuse(
                    matched != 1,
                    at1220,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "settled" => {
                refuse(!(x1219.is_boolean()), at1220, "not boolean")?;
            }
            _ => {
                return at1220.fail("unknown field");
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
    for (k1221, x1222) in v.as_object().into_iter().flatten() {
        let at1223 = &At::Key(at, k1221);
        match k1221.as_str() {
            "command" => {
                refuse(!(x1222.is_string()), at1223, "not string")?;
                refuse(
                    !(matches!(x1222.as_str(), Some("revert"))),
                    at1223,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1222, at1223)?;
            }
            "tenancy" => {
                check_tenancy(x1222, at1223)?;
            }
            "operation_id" => {
                check_operation_id(x1222, at1223)?;
            }
            _ => {
                return at1223.fail("unknown field");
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
    for (k1224, x1225) in v.as_object().into_iter().flatten() {
        let at1226 = &At::Key(at, k1224);
        match k1224.as_str() {
            "layers" => {
                refuse(!(is_integer(x1225)), at1226, "not integer")?;
                refuse(below(x1225, 0), at1226, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1225, at1226)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1225)), at1226, "not integer")?;
                refuse(below(x1225, 1), at1226, "below 1")?;
            }
            _ => {
                return at1226.fail("unknown field");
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
    for (k1227, x1228) in v.as_object().into_iter().flatten() {
        let at1229 = &At::Key(at, k1227);
        match k1227.as_str() {
            "document_digest" => {
                check_manifest_digest(x1228, at1229)?;
            }
            _ => {
                return at1229.fail("unknown field");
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
    for (i, x1230) in v.as_array().into_iter().flatten().enumerate() {
        let at1231 = &At::Index(at, i);
        check_rootfs_realization(x1230, at1231)?;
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
    for (k1232, x1233) in v.as_object().into_iter().flatten() {
        let at1234 = &At::Key(at, k1232);
        match k1232.as_str() {
            "anchors" => {
                refuse(!(x1233.is_array()), at1234, "not array")?;
                for (i, x1235) in x1233.as_array().into_iter().flatten().enumerate() {
                    let at1236 = &At::Index(at1234, i);
                    check_sandbox_anchor(x1235, at1236)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1233, at1234).is_ok())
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
    for (k1237, x1238) in v.as_object().into_iter().flatten() {
        let at1239 = &At::Key(at, k1237);
        match k1237.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1238, at1239)?;
            }
            "samples" => {
                refuse(!(x1238.is_array()), at1239, "not array")?;
                for (i, x1240) in x1238.as_array().into_iter().flatten().enumerate() {
                    let at1241 = &At::Index(at1239, i);
                    check_sandbox_diagnostics_sample(x1240, at1241)?;
                }
            }
            "truncated" => {
                refuse(!(x1238.is_boolean()), at1239, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1238.is_array()), at1239, "not array")?;
                for (i, x1242) in x1238.as_array().into_iter().flatten().enumerate() {
                    let at1243 = &At::Index(at1239, i);
                    check_sandbox_sentry_report(x1242, at1243)?;
                }
            }
            _ => {
                return at1239.fail("unknown field");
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
    for (k1244, x1245) in v.as_object().into_iter().flatten() {
        let at1246 = &At::Key(at, k1244);
        match k1244.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1245)), at1246, "not integer")?;
                refuse(below(x1245, 1), at1246, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1245)), at1246, "not integer")?;
                refuse(below(x1245, 1), at1246, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1245)), at1246, "not integer")?;
                refuse(below(x1245, 1), at1246, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1245, at1246)?;
            }
            "template_ref" => {
                refuse(!(x1245.is_string()), at1246, "not string")?;
            }
            _ => {
                return at1246.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1247, x1248) in v.as_object().into_iter().flatten() {
        let at1249 = &At::Key(at, k1247);
        match k1247.as_str() {
            "enabled" => {
                refuse(!(x1248.is_boolean()), at1249, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1248)), at1249, "not integer")?;
                refuse(below(x1248, 1), at1249, "below 1")?;
                refuse(above(x1248, 60), at1249, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1248)), at1249, "not integer")?;
                refuse(below(x1248, 1), at1249, "below 1")?;
                refuse(above(x1248, 32), at1249, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1248)), at1249, "not integer")?;
                refuse(below(x1248, 0), at1249, "below 0")?;
                refuse(above(x1248, 100), at1249, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1248.is_boolean()), at1249, "not boolean")?;
            }
            _ => {
                return at1249.fail("unknown field");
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
    for (k1250, x1251) in v.as_object().into_iter().flatten() {
        let at1252 = &At::Key(at, k1250);
        match k1250.as_str() {
            "execution_id" => {
                refuse(!(x1251.is_string()), at1252, "not string")?;
                refuse(!fits(&RE_4, x1251), at1252, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1251)), at1252, "not integer")?;
                refuse(below(x1251, 0), at1252, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1251, at1252)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1251, at1252)?;
            }
            _ => {
                return at1252.fail("unknown field");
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
    for (k1253, x1254) in v.as_object().into_iter().flatten() {
        let at1255 = &At::Key(at, k1253);
        match k1253.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1254.is_number()), at1255, "not number")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 0), at1255, "below 0")?;
            }
            _ => {
                return at1255.fail("unknown field");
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
    for (k1256, x1257) in v.as_object().into_iter().flatten() {
        let at1258 = &At::Key(at, k1256);
        match k1256.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1257)), at1258, "not integer")?;
                refuse(below(x1257, 0), at1258, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1257)), at1258, "not integer")?;
                refuse(below(x1257, 0), at1258, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1257)), at1258, "not integer")?;
                refuse(below(x1257, 0), at1258, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1257)), at1258, "not integer")?;
                refuse(below(x1257, 0), at1258, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1257)), at1258, "not integer")?;
                refuse(below(x1257, 0), at1258, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1257)), at1258, "not integer")?;
                refuse(below(x1257, 0), at1258, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1257.is_array()), at1258, "not array")?;
                refuse(items_above(x1257, 32), at1258, "more than 32 items")?;
                for (i, x1259) in x1257.as_array().into_iter().flatten().enumerate() {
                    let at1260 = &At::Index(at1258, i);
                    check_guest_oom_kill(x1259, at1260)?;
                }
            }
            "supervised" => {
                refuse(!(x1257.is_array()), at1258, "not array")?;
                refuse(items_above(x1257, 32), at1258, "more than 32 items")?;
                for (i, x1261) in x1257.as_array().into_iter().flatten().enumerate() {
                    let at1262 = &At::Index(at1258, i);
                    check_guest_supervised_command(x1261, at1262)?;
                }
            }
            "hooks" => {
                refuse(!(x1257.is_array()), at1258, "not array")?;
                refuse(items_above(x1257, 2), at1258, "more than 2 items")?;
                for (i, x1263) in x1257.as_array().into_iter().flatten().enumerate() {
                    let at1264 = &At::Index(at1258, i);
                    check_guest_hook_run(x1263, at1264)?;
                }
            }
            _ => {
                return at1258.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1265, x1266) in v.as_object().into_iter().flatten() {
        let at1267 = &At::Key(at, k1265);
        match k1265.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1266)), at1267, "not integer")?;
                refuse(below(x1266, 0), at1267, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1266)), at1267, "not integer")?;
                refuse(below(x1266, 0), at1267, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1266)), at1267, "not integer")?;
                refuse(below(x1266, 0), at1267, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1266)), at1267, "not integer")?;
                refuse(below(x1266, 0), at1267, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1266)), at1267, "not integer")?;
                refuse(below(x1266, 0), at1267, "below 0")?;
            }
            _ => {
                return at1267.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_22, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1268, x1269) in v.as_object().into_iter().flatten() {
        let at1270 = &At::Key(at, k1268);
        match k1268.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1269, at1270).is_ok())
                    + usize::from(x1269.is_null());
                refuse(
                    matched != 1,
                    at1270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1269, at1270).is_ok())
                    + usize::from(x1269.is_null());
                refuse(
                    matched != 1,
                    at1270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x1269, at1270).is_ok())
                    + usize::from(x1269.is_null());
                refuse(
                    matched != 1,
                    at1270,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1270.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1271, x1272) in v.as_object().into_iter().flatten() {
        let at1273 = &At::Key(at, k1271);
        match k1271.as_str() {
            "early_kill" => {
                refuse(!(x1272.is_boolean()), at1273, "not boolean")?;
            }
            _ => {
                return at1273.fail("unknown field");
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
    for (k1274, x1275) in v.as_object().into_iter().flatten() {
        let at1276 = &At::Key(at, k1274);
        match k1274.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1275)), at1276, "not integer")?;
                refuse(below(x1275, 0), at1276, "below 0")?;
            }
            _ => {
                return at1276.fail("unknown field");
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
    for (k1277, x1278) in v.as_object().into_iter().flatten() {
        let at1279 = &At::Key(at, k1277);
        match k1277.as_str() {
            "template_ref" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(chars_below(x1278, 1), at1279, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1278, 256),
                    at1279,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1278, at1279)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x1278, at1279)?;
            }
            "backend" => {
                check_node_backend(x1278, at1279)?;
            }
            "cpu_template" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(chars_below(x1278, 1), at1279, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1278, at1279)?;
            }
            "class" => {
                check_sandbox_class(x1278, at1279)?;
            }
            "limits" => {
                check_sandbox_limits(x1278, at1279)?;
            }
            "labels" => {
                refuse(!(x1278.is_object()), at1279, "not object")?;
                for (k1280, x1281) in x1278.as_object().into_iter().flatten() {
                    let at1282 = &At::Key(at1279, k1280);
                    refuse(!(x1281.is_string()), at1282, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1278, at1279)?;
            }
            "effective_network" => {
                check_node_effective_network(x1278, at1279)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1278)), at1279, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1278)), at1279, "not integer")?;
                refuse(below(x1278, 0), at1279, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1278)), at1279, "not integer")?;
                refuse(below(x1278, 0), at1279, "below 0")?;
                refuse(above(x1278, 4294967294), at1279, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1278, at1279)?;
            }
            "env" => {
                refuse(!(x1278.is_object()), at1279, "not object")?;
                refuse(fields_above(x1278, 256), at1279, "more than 256 fields")?;
                for (k1283, x1284) in x1278.as_object().into_iter().flatten() {
                    let at1285 = &At::Key(at1279, k1283);
                    refuse(!(x1284.is_string()), at1285, "not string")?;
                    refuse(
                        chars_above(x1284, 32768),
                        at1285,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1278)), at1279, "not integer")?;
                refuse(below(x1278, 1), at1279, "below 1")?;
                refuse(above(x1278, 32), at1279, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1278, at1279)?;
            }
            "mounts" => {
                refuse(!(x1278.is_array()), at1279, "not array")?;
                refuse(items_above(x1278, 64), at1279, "more than 64 items")?;
                for (i, x1286) in x1278.as_array().into_iter().flatten().enumerate() {
                    let at1287 = &At::Index(at1279, i);
                    check_node_mount_declaration(x1286, at1287)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1278, at1279)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1278.is_array()), at1279, "not array")?;
                refuse(items_above(x1278, 8), at1279, "more than 8 items")?;
                for (i, x1288) in x1278.as_array().into_iter().flatten().enumerate() {
                    let at1289 = &At::Index(at1279, i);
                    check_node_toolkit_mount(x1288, at1289)?;
                }
            }
            "export_path" => {
                refuse(!(x1278.is_string()), at1279, "not string")?;
                refuse(chars_below(x1278, 2), at1279, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1278, 4096),
                    at1279,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1278.is_array()), at1279, "not array")?;
                refuse(items_above(x1278, 16), at1279, "more than 16 items")?;
                for (i, x1290) in x1278.as_array().into_iter().flatten().enumerate() {
                    let at1291 = &At::Index(at1279, i);
                    check_node_export(x1290, at1291)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1278, at1279)?;
            }
            _ => {
                return at1279.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sdk_daemon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1292, x1293) in v.as_object().into_iter().flatten() {
        let at1294 = &At::Key(at, k1292);
        match k1292.as_str() {
            "user" => {
                refuse(!(x1293.is_string()), at1294, "not string")?;
                refuse(chars_below(x1293, 1), at1294, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1293, 256),
                    at1294,
                    "longer than 256 characters",
                )?;
            }
            "cwd" => {
                refuse(!(x1293.is_string()), at1294, "not string")?;
                refuse(chars_below(x1293, 1), at1294, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1293, 4096),
                    at1294,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1294.fail("unknown field");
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
    for (k1295, x1296) in v.as_object().into_iter().flatten() {
        let at1297 = &At::Key(at, k1295);
        match k1295.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1296, at1297)?;
            }
            "container" => {
                refuse(!(x1296.is_string()), at1297, "not string")?;
                refuse(
                    chars_above(x1296, 1024),
                    at1297,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1296.is_string()), at1297, "not string")?;
                refuse(
                    chars_above(x1296, 1048576),
                    at1297,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1296.is_string()), at1297, "not string")?;
                refuse(
                    chars_above(x1296, 65536),
                    at1297,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1296, at1297)?;
            }
            "error" => {
                refuse(!(x1296.is_string()), at1297, "not string")?;
                refuse(
                    chars_above(x1296, 1024),
                    at1297,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1297.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1298, x1299) in v.as_object().into_iter().flatten() {
        let at1300 = &At::Key(at, k1298);
        match k1298.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1299, at1300)?;
            }
            "sentries" => {
                refuse(!(x1299.is_array()), at1300, "not array")?;
                refuse(items_above(x1299, 64), at1300, "more than 64 items")?;
                for (i, x1301) in x1299.as_array().into_iter().flatten().enumerate() {
                    let at1302 = &At::Index(at1300, i);
                    check_sandbox_sentry_dump(x1301, at1302)?;
                }
            }
            _ => {
                return at1300.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1303, x1304) in v.as_object().into_iter().flatten() {
        let at1305 = &At::Key(at, k1303);
        match k1303.as_str() {
            "containers" => {
                refuse(!(x1304.is_array()), at1305, "not array")?;
                refuse(items_above(x1304, 64), at1305, "more than 64 items")?;
                for (i, x1306) in x1304.as_array().into_iter().flatten().enumerate() {
                    let at1307 = &At::Index(at1305, i);
                    refuse(!(x1306.is_string()), at1307, "not string")?;
                    refuse(
                        chars_above(x1306, 1024),
                        at1307,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1305.fail("unknown field");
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
    for (k1308, x1309) in v.as_object().into_iter().flatten() {
        let at1310 = &At::Key(at, k1308);
        match k1308.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1309)), at1310, "not integer")?;
                refuse(below(x1309, 0), at1310, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1309.is_boolean()), at1310, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1309)), at1310, "not integer")?;
                refuse(below(x1309, 0), at1310, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1309.is_array()), at1310, "not array")?;
                refuse(items_above(x1309, 1024), at1310, "more than 1024 items")?;
                for (i, x1311) in x1309.as_array().into_iter().flatten().enumerate() {
                    let at1312 = &At::Index(at1310, i);
                    check_sandbox_sentry_stuck(x1311, at1312)?;
                }
            }
            _ => {
                return at1310.fail("unknown field");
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
    for (k1313, x1314) in v.as_object().into_iter().flatten() {
        let at1315 = &At::Key(at, k1313);
        match k1313.as_str() {
            "name" => {
                refuse(!(x1314.is_string()), at1315, "not string")?;
                refuse(
                    chars_above(x1314, 128),
                    at1315,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1314.is_string()), at1315, "not string")?;
                refuse(
                    !(matches!(x1314.as_str(), Some("counter" | "gauge"))),
                    at1315,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1314.is_object()), at1315, "not object")?;
                for (k1316, x1317) in x1314.as_object().into_iter().flatten() {
                    let at1318 = &At::Key(at1315, k1316);
                    refuse(!(x1317.is_string()), at1318, "not string")?;
                    refuse(
                        chars_above(x1317, 256),
                        at1318,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1314)), at1315, "not integer")?;
                refuse(below(x1314, 0), at1315, "below 0")?;
            }
            _ => {
                return at1315.fail("unknown field");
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
    for (k1319, x1320) in v.as_object().into_iter().flatten() {
        let at1321 = &At::Key(at, k1319);
        match k1319.as_str() {
            "execution_id" => {
                refuse(!(x1320.is_string()), at1321, "not string")?;
                refuse(!fits(&RE_4, x1320), at1321, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1320)), at1321, "not integer")?;
                refuse(below(x1320, 0), at1321, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1320, at1321)?;
            }
            "container" => {
                refuse(!(x1320.is_string()), at1321, "not string")?;
                refuse(
                    chars_above(x1320, 1024),
                    at1321,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1320.is_string()), at1321, "not string")?;
                refuse(
                    chars_above(x1320, 65536),
                    at1321,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1320)), at1321, "not integer")?;
                refuse(below(x1320, 0), at1321, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1320.is_array()), at1321, "not array")?;
                refuse(items_above(x1320, 4096), at1321, "more than 4096 items")?;
                for (i, x1322) in x1320.as_array().into_iter().flatten().enumerate() {
                    let at1323 = &At::Index(at1321, i);
                    check_sandbox_sentry_metric(x1322, at1323)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1320, at1321)?;
            }
            "error" => {
                refuse(!(x1320.is_string()), at1321, "not string")?;
                refuse(
                    chars_above(x1320, 1024),
                    at1321,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1321.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
                refuse(below(x1325, 0), at1326, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
            }
            "comm" => {
                refuse(!(x1325.is_string()), at1326, "not string")?;
                refuse(chars_above(x1325, 64), at1326, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1325)), at1326, "not integer")?;
                refuse(below(x1325, 0), at1326, "below 0")?;
            }
            "request" => {
                refuse(!(x1325.is_string()), at1326, "not string")?;
                refuse(chars_above(x1325, 64), at1326, "longer than 64 characters")?;
            }
            _ => {
                return at1326.fail("unknown field");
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
    for (k1327, x1328) in v.as_object().into_iter().flatten() {
        let at1329 = &At::Key(at, k1327);
        match k1327.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1328, at1329)?;
            }
            "execution_id" => {
                check_execution_id(x1328, at1329)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1328, at1329)?;
            }
            "network" => {
                check_sandbox_network_usage(x1328, at1329)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1328, at1329)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1328, at1329)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            _ => {
                return at1329.fail("unknown field");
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
    for (k1330, x1331) in v.as_object().into_iter().flatten() {
        let at1332 = &At::Key(at, k1330);
        match k1330.as_str() {
            "artifact_id" => {
                check_artifact_id(x1331, at1332)?;
            }
            "tenant_id" => {
                check_tenant_id(x1331, at1332)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1331.is_string()), at1332, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1331.is_string()), at1332, "not string")?;
                refuse(chars_below(x1331, 1), at1332, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1331, at1332)?;
            }
            "agent_wire" => {
                check_agent_wire(x1331, at1332)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1331, at1332).is_ok())
                    + usize::from(x1331.is_null());
                refuse(
                    matched != 1,
                    at1332,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1331, at1332)?;
            }
            "origin" => {
                check_node_instance_key(x1331, at1332)?;
            }
            "operation_id" => {
                check_operation_id(x1331, at1332)?;
            }
            _ => {
                return at1332.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1333, x1334) in v.as_object().into_iter().flatten() {
        let at1335 = &At::Key(at, k1333);
        match k1333.as_str() {
            "key_id" => {
                refuse(!(x1334.is_string()), at1335, "not string")?;
                refuse(
                    !fits(&RE_23, x1334),
                    at1335,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1334.is_string()), at1335, "not string")?;
                refuse(chars_below(x1334, 38), at1335, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1334, 131072),
                    at1335,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_24, x1334),
                    at1335,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1335.fail("unknown field");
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
    for (k1336, x1337) in v.as_object().into_iter().flatten() {
        let at1338 = &At::Key(at, k1336);
        match k1336.as_str() {
            "caller" => {
                check_node_instance_key(x1337, at1338)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1337, at1338)?;
            }
            _ => {
                return at1338.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1339, x1340) in v.as_object().into_iter().flatten() {
        let at1341 = &At::Key(at, k1339);
        match k1339.as_str() {
            "caller" => {
                check_node_instance_key(x1340, at1341)?;
            }
            "commit" => {
                check_archive_commit_request(x1340, at1341)?;
            }
            _ => {
                return at1341.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "left_out"), at, "missing field left_out")?;
    for (k1342, x1343) in v.as_object().into_iter().flatten() {
        let at1344 = &At::Key(at, k1342);
        match k1342.as_str() {
            "templates" => {
                refuse(!(x1343.is_array()), at1344, "not array")?;
                refuse(items_above(x1343, 1024), at1344, "more than 1024 items")?;
                for (i, x1345) in x1343.as_array().into_iter().flatten().enumerate() {
                    let at1346 = &At::Index(at1344, i);
                    check_registered_template_ref(x1345, at1346)?;
                }
            }
            "left_out" => {
                refuse(!(is_integer(x1343)), at1344, "not integer")?;
                refuse(below(x1343, 0), at1344, "below 0")?;
            }
            _ => {
                return at1344.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1348, at1349)?;
            }
            "recovery" => {
                check_handoff_recovery(x1348, at1349)?;
            }
            _ => {
                return at1349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1350, x1351) in v.as_object().into_iter().flatten() {
        let at1352 = &At::Key(at, k1350);
        match k1350.as_str() {
            "caller" => {
                check_node_instance_key(x1351, at1352)?;
            }
            "request" => {
                check_handoff_commit_request(x1351, at1352)?;
            }
            _ => {
                return at1352.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1353, x1354) in v.as_object().into_iter().flatten() {
        let at1355 = &At::Key(at, k1353);
        match k1353.as_str() {
            "caller" => {
                check_node_instance_key(x1354, at1355)?;
            }
            "commit" => {
                check_replica_commit_request(x1354, at1355)?;
            }
            _ => {
                return at1355.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1356, x1357) in v.as_object().into_iter().flatten() {
        let at1358 = &At::Key(at, k1356);
        match k1356.as_str() {
            "caller" => {
                check_node_instance_key(x1357, at1358)?;
            }
            "release" => {
                check_replica_release_request(x1357, at1358)?;
            }
            _ => {
                return at1358.fail("unknown field");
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
    for (k1359, x1360) in v.as_object().into_iter().flatten() {
        let at1361 = &At::Key(at, k1359);
        match k1359.as_str() {
            "reader" => {
                check_tenant_id(x1360, at1361)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1360, at1361).is_ok())
                    + usize::from(x1360.is_null());
                refuse(
                    matched != 1,
                    at1361,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1360.is_boolean()), at1361, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1360.is_boolean()), at1361, "not boolean")?;
            }
            _ => {
                return at1361.fail("unknown field");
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
    for (k1362, x1363) in v.as_object().into_iter().flatten() {
        let at1364 = &At::Key(at, k1362);
        match k1362.as_str() {
            "templates" => {
                refuse(!(x1363.is_array()), at1364, "not array")?;
                for (i, x1365) in x1363.as_array().into_iter().flatten().enumerate() {
                    let at1366 = &At::Index(at1364, i);
                    check_store_template_record(x1365, at1366)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1363, at1364).is_ok())
                    + usize::from(x1363.is_null());
                refuse(
                    matched != 1,
                    at1364,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1364.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1367, x1368) in v.as_object().into_iter().flatten() {
        let at1369 = &At::Key(at, k1367);
        match k1367.as_str() {
            "objects" => {
                refuse(!(x1368.is_array()), at1369, "not array")?;
                refuse(items_below(x1368, 1), at1369, "fewer than 1 items")?;
                refuse(items_above(x1368, 64), at1369, "more than 64 items")?;
                for (i, x1370) in x1368.as_array().into_iter().flatten().enumerate() {
                    let at1371 = &At::Index(at1369, i);
                    check_origin_object_name(x1370, at1371)?;
                }
            }
            _ => {
                return at1369.fail("unknown field");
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
    for (k1372, x1373) in v.as_object().into_iter().flatten() {
        let at1374 = &At::Key(at, k1372);
        match k1372.as_str() {
            "runtime" => {
                check_template_runtime(x1373, at1374)?;
            }
            "artifact_id" => {
                check_artifact_id(x1373, at1374)?;
            }
            "owner" => {
                check_tenant_id(x1373, at1374)?;
            }
            "name" => {
                refuse(!(x1373.is_string()), at1374, "not string")?;
                refuse(
                    !fits(&RE_25, x1373),
                    at1374,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1373)), at1374, "not integer")?;
                refuse(below(x1373, 1), at1374, "below 1")?;
                refuse(above(x1373, 4294967295), at1374, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1373, at1374)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1373, at1374)?;
            }
            "origin" => {
                refuse(!(x1373.is_string()), at1374, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1373.is_string()), at1374, "not string")?;
                refuse(chars_below(x1373, 1), at1374, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1373.is_array()), at1374, "not array")?;
                refuse(items_above(x1373, 4096), at1374, "more than 4096 items")?;
                for (i, x1375) in x1373.as_array().into_iter().flatten().enumerate() {
                    let at1376 = &At::Index(at1374, i);
                    check_object_copy_ref(x1375, at1376)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1373.is_array()), at1374, "not array")?;
                refuse(items_above(x1373, 5), at1374, "more than 5 items")?;
                for (i, x1377) in x1373.as_array().into_iter().flatten().enumerate() {
                    let at1378 = &At::Index(at1374, i);
                    refuse(!(x1377.is_object()), at1378, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1373)), at1374, "not integer")?;
                refuse(below(x1373, 0), at1374, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1373, at1374).is_ok())
                    + usize::from(x1373.is_null());
                refuse(
                    matched != 1,
                    at1374,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1373.is_boolean()), at1374, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1373.is_boolean()), at1374, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1373)), at1374, "not integer")?;
            }
            "created" => {
                refuse(!(x1373.is_boolean()), at1374, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1373, at1374).is_ok())
                    + usize::from(x1373.is_null());
                refuse(
                    matched != 1,
                    at1374,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1373.is_array()), at1374, "not array")?;
                refuse(items_above(x1373, 8), at1374, "more than 8 items")?;
                for (i, x1379) in x1373.as_array().into_iter().flatten().enumerate() {
                    let at1380 = &At::Index(at1374, i);
                    check_template_startup(x1379, at1380)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1373.is_array()), at1374, "not array")?;
                refuse(items_above(x1373, 8), at1374, "more than 8 items")?;
                for (i, x1381) in x1373.as_array().into_iter().flatten().enumerate() {
                    let at1382 = &At::Index(at1374, i);
                    check_internal_artifact_record(x1381, at1382)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1373.is_array()), at1374, "not array")?;
                refuse(items_above(x1373, 16), at1374, "more than 16 items")?;
                for (i, x1383) in x1373.as_array().into_iter().flatten().enumerate() {
                    let at1384 = &At::Index(at1374, i);
                    check_template_mount_slot(x1383, at1384)?;
                }
            }
            "tools" => {
                check_template_tools(x1373, at1374)?;
            }
            _ => {
                return at1374.fail("unknown field");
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
    for (k1385, x1386) in v.as_object().into_iter().flatten() {
        let at1387 = &At::Key(at, k1385);
        match k1385.as_str() {
            "runtime" => {
                check_template_runtime(x1386, at1387)?;
            }
            "artifact_id" => {
                check_artifact_id(x1386, at1387)?;
            }
            "owner" => {
                check_tenant_id(x1386, at1387)?;
            }
            "name" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(
                    !fits(&RE_25, x1386),
                    at1387,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
            }
            "backend" => {
                check_node_backend(x1386, at1387)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1386, at1387)?;
            }
            "origin" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(chars_below(x1386, 1), at1387, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1386, 128),
                    at1387,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1386.is_string()), at1387, "not string")?;
                refuse(chars_below(x1386, 1), at1387, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_above(x1386, 4096), at1387, "more than 4096 items")?;
                refuse(!unique(x1386), at1387, "items repeat")?;
                for (i, x1388) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1389 = &At::Index(at1387, i);
                    check_manifest_digest(x1388, at1389)?;
                }
            }
            "copies" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_above(x1386, 4096), at1387, "more than 4096 items")?;
                for (i, x1390) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1391 = &At::Index(at1387, i);
                    check_object_copy_ref(x1390, at1391)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_above(x1386, 5), at1387, "more than 5 items")?;
                for (i, x1392) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1393 = &At::Index(at1387, i);
                    refuse(!(x1392.is_object()), at1393, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1386)), at1387, "not integer")?;
                refuse(below(x1386, 0), at1387, "below 0")?;
            }
            "grants" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_above(x1386, 1024), at1387, "more than 1024 items")?;
                refuse(!unique(x1386), at1387, "items repeat")?;
                for (i, x1394) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1395 = &At::Index(at1387, i);
                    check_tenant_id(x1394, at1395)?;
                }
            }
            "start" => {
                check_template_start(x1386, at1387)?;
            }
            "startup" => {
                check_template_startup(x1386, at1387)?;
            }
            "mount_slots" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_above(x1386, 16), at1387, "more than 16 items")?;
                for (i, x1396) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1397 = &At::Index(at1387, i);
                    check_template_mount_slot(x1396, at1397)?;
                }
            }
            "verified" => {
                refuse(!(x1386.is_array()), at1387, "not array")?;
                refuse(items_above(x1386, 64), at1387, "more than 64 items")?;
                refuse(!unique(x1386), at1387, "items repeat")?;
                for (i, x1398) in x1386.as_array().into_iter().flatten().enumerate() {
                    let at1399 = &At::Index(at1387, i);
                    check_origin_object_name(x1398, at1399)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1386, at1387)?;
            }
            "tools_release" => {
                check_tools_release_name(x1386, at1387)?;
            }
            _ => {
                return at1387.fail("unknown field");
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
    for (k1400, x1401) in v.as_object().into_iter().flatten() {
        let at1402 = &At::Key(at, k1400);
        match k1400.as_str() {
            "owner" => {
                check_tenant_id(x1401, at1402)?;
            }
            "template" => {
                check_artifact_id(x1401, at1402)?;
            }
            "startup" => {
                check_template_startup(x1401, at1402)?;
            }
            _ => {
                return at1402.fail("unknown field");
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
    for (k1403, x1404) in v.as_object().into_iter().flatten() {
        let at1405 = &At::Key(at, k1403);
        match k1403.as_str() {
            "owner" => {
                check_tenant_id(x1404, at1405)?;
            }
            "name" => {
                refuse(!(x1404.is_string()), at1405, "not string")?;
            }
            "mark" => {
                refuse(!(is_integer(x1404)), at1405, "not integer")?;
                refuse(below(x1404, 1), at1405, "below 1")?;
            }
            _ => {
                return at1405.fail("unknown field");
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
    for (k1406, x1407) in v.as_object().into_iter().flatten() {
        let at1408 = &At::Key(at, k1406);
        match k1406.as_str() {
            "id" => {
                check_artifact_id(x1407, at1408)?;
            }
            "tenant_id" => {
                check_tenant_id(x1407, at1408)?;
            }
            "state" => {
                check_store_toolkit_state(x1407, at1408)?;
            }
            "description" => {
                refuse(!(x1407.is_string()), at1408, "not string")?;
                refuse(
                    chars_above(x1407, 1024),
                    at1408,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1407, at1408)?;
            }
            "pushed" => {
                refuse(!(x1407.is_boolean()), at1408, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1407, at1408)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1407)), at1408, "not integer")?;
                refuse(below(x1407, 1), at1408, "below 1")?;
            }
            "error" => {
                refuse(!(x1407.is_string()), at1408, "not string")?;
                refuse(
                    chars_above(x1407, 4096),
                    at1408,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1407, at1408)?;
            }
            "copy" => {
                refuse(!(x1407.is_string()), at1408, "not string")?;
                refuse(!fits(&RE_4, x1407), at1408, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1407)), at1408, "not integer")?;
            }
            _ => {
                return at1408.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1409, x1410) in v.as_object().into_iter().flatten() {
        let at1411 = &At::Key(at, k1409);
        match k1409.as_str() {
            "description" => {
                refuse(!(x1410.is_string()), at1411, "not string")?;
                refuse(
                    chars_above(x1410, 1024),
                    at1411,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1410, at1411)?;
            }
            "pushed" => {
                refuse(!(x1410.is_boolean()), at1411, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1410, at1411)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1410)), at1411, "not integer")?;
                refuse(below(x1410, 1), at1411, "below 1")?;
            }
            "origin" => {
                refuse(!(x1410.is_string()), at1411, "not string")?;
                refuse(chars_below(x1410, 1), at1411, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1410, 256),
                    at1411,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1410.is_string()), at1411, "not string")?;
                refuse(
                    chars_above(x1410, 4096),
                    at1411,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1411.fail("unknown field");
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
    for (k1412, x1413) in v.as_object().into_iter().flatten() {
        let at1414 = &At::Key(at, k1412);
        match k1412.as_str() {
            "epoch" => {
                check_feed_epoch(x1413, at1414)?;
            }
            "revision" => {
                refuse(!(is_integer(x1413)), at1414, "not integer")?;
                refuse(below(x1413, 0), at1414, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1413.is_array()), at1414, "not array")?;
                for (i, x1415) in x1413.as_array().into_iter().flatten().enumerate() {
                    let at1416 = &At::Index(at1414, i);
                    check_store_toolkit(x1415, at1416)?;
                }
            }
            "hosts" => {
                refuse(!(x1413.is_array()), at1414, "not array")?;
                refuse(items_above(x1413, 256), at1414, "more than 256 items")?;
                for (i, x1417) in x1413.as_array().into_iter().flatten().enumerate() {
                    let at1418 = &At::Index(at1414, i);
                    check_toolkit_host(x1417, at1418)?;
                }
            }
            _ => {
                return at1414.fail("unknown field");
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
    for (k1419, x1420) in v.as_object().into_iter().flatten() {
        let at1421 = &At::Key(at, k1419);
        match k1419.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1420, at1421).is_ok())
                    + usize::from(x1420.is_null());
                refuse(
                    matched != 1,
                    at1421,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1421.fail("unknown field");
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
    for (k1422, x1423) in v.as_object().into_iter().flatten() {
        let at1424 = &At::Key(at, k1422);
        match k1422.as_str() {
            "tenant_id" => {
                check_tenant_id(x1423, at1424)?;
            }
            "id" => {
                check_warm_profile_id(x1423, at1424)?;
            }
            "source" => {
                check_warm_source(x1423, at1424)?;
            }
            "count" => {
                refuse(!(is_integer(x1423)), at1424, "not integer")?;
                refuse(below(x1423, 1), at1424, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1423)), at1424, "not integer")?;
                refuse(below(x1423, 0), at1424, "below 0")?;
            }
            "network" => {
                check_network_input(x1423, at1424)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1423, at1424).is_ok())
                    + usize::from(x1423.is_null());
                refuse(
                    matched != 1,
                    at1424,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1423)), at1424, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1423)), at1424, "not integer")?;
            }
            _ => {
                return at1424.fail("unknown field");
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
    for (k1425, x1426) in v.as_object().into_iter().flatten() {
        let at1427 = &At::Key(at, k1425);
        match k1425.as_str() {
            "source" => {
                check_warm_source(x1426, at1427)?;
            }
            "count" => {
                refuse(!(is_integer(x1426)), at1427, "not integer")?;
                refuse(below(x1426, 1), at1427, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1426)), at1427, "not integer")?;
                refuse(below(x1426, 0), at1427, "below 0")?;
            }
            "network" => {
                check_network_input(x1426, at1427)?;
            }
            "budget" => {
                refuse(!(is_integer(x1426)), at1427, "not integer")?;
                refuse(below(x1426, 0), at1427, "below 0")?;
            }
            _ => {
                return at1427.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1428, x1429) in v.as_object().into_iter().flatten() {
        let at1430 = &At::Key(at, k1428);
        match k1428.as_str() {
            "kind" => {
                refuse(!(x1429.is_string()), at1430, "not string")?;
                refuse(
                    !(matches!(x1429.as_str(), Some("tcp"))),
                    at1430,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1429)), at1430, "not integer")?;
                refuse(below(x1429, 1), at1430, "below 1")?;
                refuse(above(x1429, 65535), at1430, "above 65535")?;
            }
            _ => {
                return at1430.fail("unknown field");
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
    for (k1431, x1432) in v.as_object().into_iter().flatten() {
        let at1433 = &At::Key(at, k1431);
        match k1431.as_str() {
            "epoch" => {
                check_feed_epoch(x1432, at1433)?;
            }
            "reset" => {
                refuse(!(x1432.is_boolean()), at1433, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1432)), at1433, "not integer")?;
                refuse(below(x1432, 0), at1433, "below 0")?;
            }
            "entries" => {
                refuse(!(x1432.is_array()), at1433, "not array")?;
                for (i, x1434) in x1432.as_array().into_iter().flatten().enumerate() {
                    let at1435 = &At::Index(at1433, i);
                    check_template_catalog_entry(x1434, at1435)?;
                }
            }
            "complete" => {
                refuse(!(x1432.is_boolean()), at1433, "not boolean")?;
            }
            _ => {
                return at1433.fail("unknown field");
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
    for (k1436, x1437) in v.as_object().into_iter().flatten() {
        let at1438 = &At::Key(at, k1436);
        match k1436.as_str() {
            "owner" => {
                check_tenant_id(x1437, at1438)?;
            }
            "name" => {
                refuse(!(x1437.is_string()), at1438, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1437, at1438)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1437, at1438).is_ok())
                    + usize::from(x1437.is_null());
                refuse(
                    matched != 1,
                    at1438,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1438.fail("unknown field");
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
    for (k1439, x1440) in v.as_object().into_iter().flatten() {
        let at1441 = &At::Key(at, k1439);
        match k1439.as_str() {
            "epoch" => {
                check_feed_epoch(x1440, at1441)?;
            }
            "generation" => {
                refuse(!(is_integer(x1440)), at1441, "not integer")?;
                refuse(below(x1440, 0), at1441, "below 0")?;
            }
            "entries" => {
                refuse(!(x1440.is_array()), at1441, "not array")?;
                for (i, x1442) in x1440.as_array().into_iter().flatten().enumerate() {
                    let at1443 = &At::Index(at1441, i);
                    check_template_catalog_entry(x1442, at1443)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1440, at1441).is_ok())
                    + usize::from(x1440.is_null());
                refuse(
                    matched != 1,
                    at1441,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1441.fail("unknown field");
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
    for (k1444, x1445) in v.as_object().into_iter().flatten() {
        let at1446 = &At::Key(at, k1444);
        match k1444.as_str() {
            "record" => {
                check_store_template_record(x1445, at1446)?;
            }
            "published" => {
                refuse(!(x1445.is_boolean()), at1446, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1445.is_array()), at1446, "not array")?;
                refuse(items_above(x1445, 1024), at1446, "more than 1024 items")?;
                for (i, x1447) in x1445.as_array().into_iter().flatten().enumerate() {
                    let at1448 = &At::Index(at1446, i);
                    check_tenant_id(x1447, at1448)?;
                }
            }
            "ready" => {
                refuse(!(x1445.is_boolean()), at1446, "not boolean")?;
            }
            _ => {
                return at1446.fail("unknown field");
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
    for (k1449, x1450) in v.as_object().into_iter().flatten() {
        let at1451 = &At::Key(at, k1449);
        match k1449.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1450)), at1451, "not integer")?;
                refuse(below(x1450, 1), at1451, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1450)), at1451, "not integer")?;
                refuse(below(x1450, 1), at1451, "below 1")?;
            }
            _ => {
                return at1451.fail("unknown field");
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
    for (k1452, x1453) in v.as_object().into_iter().flatten() {
        let at1454 = &At::Key(at, k1452);
        match k1452.as_str() {
            "sha256" => {
                refuse(!(x1453.is_string()), at1454, "not string")?;
                refuse(!fits(&RE_1, x1453), at1454, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1453)), at1454, "not integer")?;
                refuse(below(x1453, 1), at1454, "below 1")?;
            }
            _ => {
                return at1454.fail("unknown field");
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
    for (k1455, x1456) in v.as_object().into_iter().flatten() {
        let at1457 = &At::Key(at, k1455);
        match k1455.as_str() {
            "kind" => {
                refuse(!(x1456.is_string()), at1457, "not string")?;
                refuse(
                    !(matches!(x1456.as_str(), Some("uefi"))),
                    at1457,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1456, at1457)?;
            }
            "firmware_state" => {
                refuse(!(x1456.is_string()), at1457, "not string")?;
                refuse(
                    !(matches!(x1456.as_str(), Some("volatile"))),
                    at1457,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1456, at1457)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1456, at1457)?;
            }
            _ => {
                return at1457.fail("unknown field");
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
    for (k1458, x1459) in v.as_object().into_iter().flatten() {
        let at1460 = &At::Key(at, k1458);
        match k1458.as_str() {
            "action" => {
                check_template_hook_action(x1459, at1460)?;
            }
            "mode" => {
                check_template_hook_mode(x1459, at1460)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1459, at1460)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1459)), at1460, "not integer")?;
                refuse(below(x1459, 100), at1460, "below 100")?;
                refuse(above(x1459, 600000), at1460, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1459, at1460)?;
            }
            _ => {
                return at1460.fail("unknown field");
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
    for (k1461, x1462) in v.as_object().into_iter().flatten() {
        let at1463 = &At::Key(at, k1461);
        match k1461.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1462, at1463)?;
            }
            "after_restore" => {
                check_template_hook(x1462, at1463)?;
            }
            _ => {
                return at1463.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1464, x1465) in v.as_object().into_iter().flatten() {
        let at1466 = &At::Key(at, k1464);
        match k1464.as_str() {
            "kind" => {
                refuse(!(x1465.is_string()), at1466, "not string")?;
                refuse(
                    !(matches!(x1465.as_str(), Some("linux_kernel"))),
                    at1466,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1466.fail("unknown field");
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
    for (k1467, x1468) in v.as_object().into_iter().flatten() {
        let at1469 = &At::Key(at, k1467);
        match k1467.as_str() {
            "probe" => {
                check_template_liveness_probe(x1468, at1469)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1468)), at1469, "not integer")?;
                refuse(below(x1468, 1000), at1469, "below 1000")?;
                refuse(above(x1468, 600000), at1469, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1468)), at1469, "not integer")?;
                refuse(below(x1468, 100), at1469, "below 100")?;
                refuse(above(x1468, 60000), at1469, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1468)), at1469, "not integer")?;
                refuse(below(x1468, 1), at1469, "below 1")?;
                refuse(above(x1468, 100), at1469, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1468)), at1469, "not integer")?;
                refuse(below(x1468, 0), at1469, "below 0")?;
                refuse(above(x1468, 3600000), at1469, "above 3600000")?;
            }
            _ => {
                return at1469.fail("unknown field");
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
    for (k1470, x1471) in v.as_object().into_iter().flatten() {
        let at1472 = &At::Key(at, k1470);
        match k1470.as_str() {
            "name" => {
                refuse(!(x1471.is_string()), at1472, "not string")?;
                refuse(chars_above(x1471, 32), at1472, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x1471),
                    at1472,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1471.is_string()), at1472, "not string")?;
                refuse(chars_below(x1471, 2), at1472, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1471, 4096),
                    at1472,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1471.is_string()), at1472, "not string")?;
                refuse(chars_above(x1471, 64), at1472, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x1471),
                    at1472,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1471.is_string()), at1472, "not string")?;
                refuse(chars_below(x1471, 1), at1472, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1471, 256),
                    at1472,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1471, at1472)?;
            }
            "required" => {
                refuse(!(x1471.is_boolean()), at1472, "not boolean")?;
            }
            _ => {
                return at1472.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1473, x1474) in v.as_object().into_iter().flatten() {
        let at1475 = &At::Key(at, k1473);
        match k1473.as_str() {
            "os" => {
                refuse(!(x1474.is_string()), at1475, "not string")?;
                refuse(
                    !(matches!(
                        x1474.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1475,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1474.is_string()), at1475, "not string")?;
                refuse(
                    !(matches!(x1474.as_str(), Some("x86_64" | "aarch64"))),
                    at1475,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1475.fail("unknown field");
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
    for (k1476, x1477) in v.as_object().into_iter().flatten() {
        let at1478 = &At::Key(at, k1476);
        match k1476.as_str() {
            "request" => {
                check_node_template_publish_request(x1477, at1478)?;
            }
            "backend" => {
                check_node_backend(x1477, at1478)?;
            }
            "name" => {
                refuse(!(x1477.is_string()), at1478, "not string")?;
                refuse(
                    !fits(&RE_25, x1477),
                    at1478,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1477, at1478)?;
            }
            "grants" => {
                refuse(!(x1477.is_array()), at1478, "not array")?;
                refuse(items_above(x1477, 1024), at1478, "more than 1024 items")?;
                refuse(!unique(x1477), at1478, "items repeat")?;
                for (i, x1479) in x1477.as_array().into_iter().flatten().enumerate() {
                    let at1480 = &At::Index(at1478, i);
                    check_tenant_id(x1479, at1480)?;
                }
            }
            "start" => {
                check_template_start(x1477, at1478)?;
            }
            "startup" => {
                check_published_startup_plan(x1477, at1478)?;
            }
            _ => {
                return at1478.fail("unknown field");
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
    for (k1481, x1482) in v.as_object().into_iter().flatten() {
        let at1483 = &At::Key(at, k1481);
        match k1481.as_str() {
            "probe" => {
                check_readiness_probe(x1482, at1483)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1482)), at1483, "not integer")?;
                refuse(below(x1482, 100), at1483, "below 100")?;
                refuse(above(x1482, 60000), at1483, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1482)), at1483, "not integer")?;
                refuse(below(x1482, 1), at1483, "below 1")?;
                refuse(above(x1482, 1800), at1483, "above 1800")?;
            }
            _ => {
                return at1483.fail("unknown field");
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
    for (k1484, x1485) in v.as_object().into_iter().flatten() {
        let at1486 = &At::Key(at, k1484);
        match k1484.as_str() {
            "platform" => {
                check_template_platform(x1485, at1486)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1485, at1486).is_ok())
                    + usize::from(check_template_firmware_boot(x1485, at1486).is_ok());
                refuse(
                    matched != 1,
                    at1486,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1486.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1487, x1488) in v.as_object().into_iter().flatten() {
        let at1489 = &At::Key(at, k1487);
        match k1487.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            _ => {
                return at1489.fail("unknown field");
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
    for (k1490, x1491) in v.as_object().into_iter().flatten() {
        let at1492 = &At::Key(at, k1490);
        match k1490.as_str() {
            "stop" => {
                check_application_stop(x1491, at1492)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1491)), at1492, "not integer")?;
                refuse(below(x1491, 0), at1492, "below 0")?;
                refuse(above(x1491, 4294967294), at1492, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1491.is_array()), at1492, "not array")?;
                refuse(items_below(x1491, 1), at1492, "fewer than 1 items")?;
                refuse(items_above(x1491, 256), at1492, "more than 256 items")?;
                for (i, x1493) in x1491.as_array().into_iter().flatten().enumerate() {
                    let at1494 = &At::Index(at1492, i);
                    refuse(!(x1493.is_string()), at1494, "not string")?;
                    refuse(chars_below(x1493, 1), at1494, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1493, 4096),
                        at1494,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1491.is_object()), at1492, "not object")?;
                refuse(fields_above(x1491, 128), at1492, "more than 128 fields")?;
                for (k1495, x1496) in x1491.as_object().into_iter().flatten() {
                    let at1497 = &At::Key(at1492, k1495);
                    refuse(!(x1496.is_string()), at1497, "not string")?;
                    refuse(
                        chars_above(x1496, 32768),
                        at1497,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1491, at1492).is_ok())
                    + usize::from(x1491.is_null());
                refuse(
                    matched != 1,
                    at1492,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1491, at1492).is_ok())
                    + usize::from(x1491.is_null());
                refuse(
                    matched != 1,
                    at1492,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1491, at1492)?;
            }
            "liveness" => {
                check_template_liveness(x1491, at1492)?;
            }
            "restart" => {
                check_template_restart(x1491, at1492)?;
            }
            "envd" => {
                refuse(!(x1491.is_boolean()), at1492, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1491.is_boolean()), at1492, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1491, at1492)?;
            }
            "disk_atime" => {
                check_disk_atime(x1491, at1492)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1491)), at1492, "not integer")?;
                refuse(below(x1491, 1), at1492, "below 1")?;
                refuse(above(x1491, 1048576), at1492, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1491, at1492)?;
            }
            _ => {
                return at1492.fail("unknown field");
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
    for (k1498, x1499) in v.as_object().into_iter().flatten() {
        let at1500 = &At::Key(at, k1498);
        match k1498.as_str() {
            "sentry" => {
                check_template_sentry_options(x1499, at1500)?;
            }
            "disk_atime" => {
                check_disk_atime(x1499, at1500)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1499)), at1500, "not integer")?;
                refuse(below(x1499, 1), at1500, "below 1")?;
                refuse(above(x1499, 1048576), at1500, "above 1048576")?;
            }
            "before_checkpoint" => {
                refuse(!(x1499.is_boolean()), at1500, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x1499.is_boolean()), at1500, "not boolean")?;
            }
            _ => {
                return at1500.fail("unknown field");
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
    for (k1501, x1502) in v.as_object().into_iter().flatten() {
        let at1503 = &At::Key(at, k1501);
        match k1501.as_str() {
            "artifact_id" => {
                check_artifact_id(x1502, at1503)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1502)), at1503, "not integer")?;
                refuse(below(x1502, 1), at1503, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1502)), at1503, "not integer")?;
                refuse(below(x1502, 128), at1503, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1502, at1503)?;
            }
            "class" => {
                check_node_class(x1502, at1503)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1502.is_string()), at1503, "not string")?;
                refuse(
                    !fits(&RE_3, x1502),
                    at1503,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1502)), at1503, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1502, at1503)?;
            }
            _ => {
                return at1503.fail("unknown field");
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
    for (k1504, x1505) in v.as_object().into_iter().flatten() {
        let at1506 = &At::Key(at, k1504);
        match k1504.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1505)), at1506, "not integer")?;
                refuse(below(x1505, 1), at1506, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1505)), at1506, "not integer")?;
                refuse(below(x1505, 1), at1506, "below 1")?;
            }
            "refused" => {
                refuse(!(x1505.is_array()), at1506, "not array")?;
                refuse(items_above(x1505, 1024), at1506, "more than 1024 items")?;
                for (i, x1507) in x1505.as_array().into_iter().flatten().enumerate() {
                    let at1508 = &At::Index(at1506, i);
                    check_template_target_refusal(x1507, at1508)?;
                }
            }
            _ => {
                return at1506.fail("unknown field");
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
    for (k1509, x1510) in v.as_object().into_iter().flatten() {
        let at1511 = &At::Key(at, k1509);
        match k1509.as_str() {
            "fence" => {
                refuse(!(is_integer(x1510)), at1511, "not integer")?;
                refuse(below(x1510, 1), at1511, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1510)), at1511, "not integer")?;
                refuse(below(x1510, 1), at1511, "below 1")?;
            }
            "templates" => {
                refuse(!(x1510.is_array()), at1511, "not array")?;
                refuse(items_above(x1510, 1024), at1511, "more than 1024 items")?;
                for (i, x1512) in x1510.as_array().into_iter().flatten().enumerate() {
                    let at1513 = &At::Index(at1511, i);
                    check_registered_template_ref(x1512, at1513)?;
                }
            }
            "toolkits" => {
                refuse(!(x1510.is_array()), at1511, "not array")?;
                refuse(items_above(x1510, 8192), at1511, "more than 8192 items")?;
                for (i, x1514) in x1510.as_array().into_iter().flatten().enumerate() {
                    let at1515 = &At::Index(at1511, i);
                    check_pushed_toolkit(x1514, at1515)?;
                }
            }
            "tools" => {
                refuse(!(x1510.is_array()), at1511, "not array")?;
                refuse(items_above(x1510, 256), at1511, "more than 256 items")?;
                for (i, x1516) in x1510.as_array().into_iter().flatten().enumerate() {
                    let at1517 = &At::Index(at1511, i);
                    check_tools_image(x1516, at1517)?;
                }
            }
            "kernels" => {
                refuse(!(x1510.is_array()), at1511, "not array")?;
                refuse(items_above(x1510, 256), at1511, "more than 256 items")?;
                for (i, x1518) in x1510.as_array().into_iter().flatten().enumerate() {
                    let at1519 = &At::Index(at1511, i);
                    check_tools_kernel(x1518, at1519)?;
                }
            }
            _ => {
                return at1511.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1520, x1521) in v.as_object().into_iter().flatten() {
        let at1522 = &At::Key(at, k1520);
        match k1520.as_str() {
            "artifact_id" => {
                check_artifact_id(x1521, at1522)?;
            }
            "reason" => {
                refuse(!(x1521.is_string()), at1522, "not string")?;
                refuse(
                    !(matches!(
                        x1521.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1522,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1522.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1523, x1524) in v.as_object().into_iter().flatten() {
        let at1525 = &At::Key(at, k1523);
        match k1523.as_str() {
            "release" => {
                check_tools_release_name(x1524, at1525)?;
            }
            "image" => {
                check_tools_image(x1524, at1525)?;
            }
            "kernel" => {
                check_tools_kernel(x1524, at1525)?;
            }
            _ => {
                return at1525.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1526, x1527) in v.as_object().into_iter().flatten() {
        let at1528 = &At::Key(at, k1526);
        match k1526.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1527)), at1528, "not integer")?;
                refuse(below(x1527, 1), at1528, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1527)), at1528, "not integer")?;
                refuse(below(x1527, 1), at1528, "below 1")?;
            }
            _ => {
                return at1528.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenancy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_26, v),
        at,
        "does not match ^(0|[1-9][0-9]{0,19})$",
    )?;
    Ok(())
}

fn check_tenant_archived_count(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "archived"), at, "missing field archived")?;
    for (k1529, x1530) in v.as_object().into_iter().flatten() {
        let at1531 = &At::Key(at, k1529);
        match k1529.as_str() {
            "tenant_id" => {
                check_tenant_id(x1530, at1531)?;
            }
            "archived" => {
                refuse(!(is_integer(x1530)), at1531, "not integer")?;
                refuse(below(x1530, 1), at1531, "below 1")?;
            }
            _ => {
                return at1531.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 8), at, "shorter than 8 characters")?;
    refuse(chars_above(v, 8), at, "longer than 8 characters")?;
    refuse(!fits(&RE_17, v), at, "does not match ^[a-z0-9]{8}$")?;
    Ok(())
}

fn check_tenant_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(chars_below(v, 1), at, "shorter than 1 characters")?;
    refuse(chars_above(v, 63), at, "longer than 63 characters")?;
    refuse(
        !fits(&RE_12, v),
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
    for (k1532, x1533) in v.as_object().into_iter().flatten() {
        let at1534 = &At::Key(at, k1532);
        match k1532.as_str() {
            "tenant_id" => {
                check_tenant_id(x1533, at1534)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1533, at1534)?;
            }
            "revoked" => {
                refuse(!(x1533.is_boolean()), at1534, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1533, at1534)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1533, at1534)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1533.is_number()), at1534, "not number")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1533, at1534)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1533, at1534)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 1), at1534, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 1), at1534, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 1), at1534, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1533, at1534)?;
            }
            "max_class" => {
                check_sandbox_class(x1533, at1534)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1533, at1534)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1533, at1534)?;
            }
            "virt" => {
                check_tenant_virt(x1533, at1534)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1533, at1534)?;
            }
            "data_disk_gib_max" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
            }
            "disk_version_keep_last_count" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
                refuse(above(x1533, 4294967295), at1534, "above 4294967295")?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 1), at1534, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
            }
            _ => {
                return at1534.fail("unknown field");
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
    for (k1535, x1536) in v.as_object().into_iter().flatten() {
        let at1537 = &At::Key(at, k1535);
        match k1535.as_str() {
            "epoch" => {
                check_feed_epoch(x1536, at1537)?;
            }
            "revision" => {
                refuse(!(is_integer(x1536)), at1537, "not integer")?;
                refuse(below(x1536, 0), at1537, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1536)), at1537, "not integer")?;
                refuse(below(x1536, 0), at1537, "below 0")?;
            }
            "policies" => {
                refuse(!(x1536.is_array()), at1537, "not array")?;
                for (i, x1538) in x1536.as_array().into_iter().flatten().enumerate() {
                    let at1539 = &At::Index(at1537, i);
                    check_tenant_policy(x1538, at1539)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1536.is_array()), at1537, "not array")?;
                for (i, x1540) in x1536.as_array().into_iter().flatten().enumerate() {
                    let at1541 = &At::Index(at1537, i);
                    check_store_warm_profile(x1540, at1541)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1536.is_array()), at1537, "not array")?;
                for (i, x1542) in x1536.as_array().into_iter().flatten().enumerate() {
                    let at1543 = &At::Index(at1537, i);
                    check_warm_template_view(x1542, at1543)?;
                }
            }
            _ => {
                return at1537.fail("unknown field");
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
    for (k1544, x1545) in v.as_object().into_iter().flatten() {
        let at1546 = &At::Key(at, k1544);
        match k1544.as_str() {
            "tenant_id" => {
                check_tenant_id(x1545, at1546)?;
            }
            "name" => {
                check_tenant_name(x1545, at1546)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1545)), at1546, "not integer")?;
            }
            _ => {
                return at1546.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1547, x1548) in v.as_object().into_iter().flatten() {
        let at1549 = &At::Key(at, k1547);
        match k1547.as_str() {
            "name" => {
                check_tenant_name(x1548, at1549)?;
            }
            _ => {
                return at1549.fail("unknown field");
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
    for (k1550, x1551) in v.as_object().into_iter().flatten() {
        let at1552 = &At::Key(at, k1550);
        match k1550.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1551) || x1551.is_null()),
                    at1552,
                    "not integer or null",
                )?;
                refuse(below(x1551, 1), at1552, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1551) || x1551.is_null()),
                    at1552,
                    "not integer or null",
                )?;
                refuse(below(x1551, 1), at1552, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1551)), at1552, "not integer")?;
                refuse(below(x1551, 1), at1552, "below 1")?;
                refuse(above(x1551, 3600), at1552, "above 3600")?;
            }
            _ => {
                return at1552.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1553, x1554) in v.as_object().into_iter().flatten() {
        let at1555 = &At::Key(at, k1553);
        match k1553.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1554, at1555)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1554, at1555)?;
            }
            _ => {
                return at1555.fail("unknown field");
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
        !fits(&RE_27, v),
        at,
        "does not match ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$",
    )?;
    Ok(())
}

fn check_toolkit_hosts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "hosts"), at, "missing field hosts")?;
    for (k1556, x1557) in v.as_object().into_iter().flatten() {
        let at1558 = &At::Key(at, k1556);
        match k1556.as_str() {
            "hosts" => {
                refuse(!(x1557.is_array()), at1558, "not array")?;
                refuse(items_above(x1557, 256), at1558, "more than 256 items")?;
                refuse(!unique(x1557), at1558, "items repeat")?;
                for (i, x1559) in x1557.as_array().into_iter().flatten().enumerate() {
                    let at1560 = &At::Index(at1558, i);
                    check_toolkit_host(x1559, at1560)?;
                }
            }
            _ => {
                return at1558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1561, x1562) in v.as_object().into_iter().flatten() {
        let at1563 = &At::Key(at, k1561);
        match k1561.as_str() {
            "tenant_id" => {
                check_tenant_id(x1562, at1563)?;
            }
            "pushed" => {
                refuse(!(x1562.is_boolean()), at1563, "not boolean")?;
            }
            _ => {
                return at1563.fail("unknown field");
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
    for (k1564, x1565) in v.as_object().into_iter().flatten() {
        let at1566 = &At::Key(at, k1564);
        match k1564.as_str() {
            "operation_id" => {
                check_operation_id(x1565, at1566)?;
            }
            "holder" => {
                refuse(!(x1565.is_string()), at1566, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1565)), at1566, "not integer")?;
                refuse(below(x1565, 1), at1566, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1565, at1566)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1565)), at1566, "not integer")?;
                refuse(below(x1565, 1), at1566, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1565, at1566)?;
            }
            "origin" => {
                refuse(!(x1565.is_string()), at1566, "not string")?;
                refuse(chars_below(x1565, 1), at1566, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1565, 256),
                    at1566,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1566.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1567, x1568) in v.as_object().into_iter().flatten() {
        let at1569 = &At::Key(at, k1567);
        match k1567.as_str() {
            "description" => {
                refuse(!(x1568.is_string()), at1569, "not string")?;
                refuse(
                    chars_above(x1568, 1024),
                    at1569,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1568, at1569)?;
            }
            "pushed" => {
                refuse(!(x1568.is_boolean()), at1569, "not boolean")?;
            }
            _ => {
                return at1569.fail("unknown field");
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
    for (k1570, x1571) in v.as_object().into_iter().flatten() {
        let at1572 = &At::Key(at, k1570);
        match k1570.as_str() {
            "system" => {
                refuse(!(x1571.is_string()), at1572, "not string")?;
                refuse(
                    !(matches!(x1571.as_str(), Some("linux" | "windows" | "macos"))),
                    at1572,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1571.is_string()), at1572, "not string")?;
                refuse(
                    !(matches!(x1571.as_str(), Some("x86_64" | "aarch64"))),
                    at1572,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1571.is_string()), at1572, "not string")?;
                refuse(
                    !(matches!(x1571.as_str(), Some("plain" | "envd" | "agent"))),
                    at1572,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1571, at1572)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1571)), at1572, "not integer")?;
                refuse(below(x1571, 1), at1572, "below 1")?;
            }
            "format" => {
                refuse(!(x1571.is_string()), at1572, "not string")?;
                refuse(
                    !(matches!(x1571.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1572,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1571.is_string()), at1572, "not string")?;
                refuse(
                    !fits(&RE_6, x1571),
                    at1572,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1571, at1572)?;
            }
            "envd_version" => {
                check_envd_version(x1571, at1572)?;
            }
            "envd_commit" => {
                refuse(!(x1571.is_string()), at1572, "not string")?;
                refuse(
                    !fits(&RE_28, x1571),
                    at1572,
                    "does not match ^[0-9a-f]{40}$",
                )?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1571)), at1572, "not integer")?;
                refuse(below(x1571, 1), at1572, "below 1")?;
            }
            "copy" => {
                refuse(!(x1571.is_string()), at1572, "not string")?;
                refuse(!fits(&RE_4, x1571), at1572, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1572.fail("unknown field");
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
    for (k1573, x1574) in v.as_object().into_iter().flatten() {
        let at1575 = &At::Key(at, k1573);
        match k1573.as_str() {
            "architecture" => {
                refuse(!(x1574.is_string()), at1575, "not string")?;
                refuse(
                    !(matches!(x1574.as_str(), Some("x86_64" | "aarch64"))),
                    at1575,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1574.is_string()), at1575, "not string")?;
                refuse(
                    !(matches!(x1574.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1575,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1574, at1575)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1574)), at1575, "not integer")?;
                refuse(below(x1574, 1), at1575, "below 1")?;
            }
            "release" => {
                refuse(!(x1574.is_string()), at1575, "not string")?;
                refuse(chars_below(x1574, 1), at1575, "shorter than 1 characters")?;
                refuse(chars_above(x1574, 64), at1575, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_29, x1574),
                    at1575,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1574)), at1575, "not integer")?;
                refuse(below(x1574, 1), at1575, "below 1")?;
            }
            "copy" => {
                refuse(!(x1574.is_string()), at1575, "not string")?;
                refuse(!fits(&RE_4, x1574), at1575, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1575.fail("unknown field");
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
    for (k1576, x1577) in v.as_object().into_iter().flatten() {
        let at1578 = &At::Key(at, k1576);
        match k1576.as_str() {
            "name" => {
                check_tools_release_name(x1577, at1578)?;
            }
            "state" => {
                check_tools_release_state(x1577, at1578)?;
            }
            "images" => {
                refuse(!(x1577.is_array()), at1578, "not array")?;
                refuse(items_below(x1577, 1), at1578, "fewer than 1 items")?;
                refuse(items_above(x1577, 16), at1578, "more than 16 items")?;
                for (i, x1579) in x1577.as_array().into_iter().flatten().enumerate() {
                    let at1580 = &At::Index(at1578, i);
                    check_tools_image(x1579, at1580)?;
                }
            }
            "kernels" => {
                refuse(!(x1577.is_array()), at1578, "not array")?;
                refuse(items_above(x1577, 8), at1578, "more than 8 items")?;
                for (i, x1581) in x1577.as_array().into_iter().flatten().enumerate() {
                    let at1582 = &At::Index(at1578, i);
                    check_tools_kernel(x1581, at1582)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1577)), at1578, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1577)), at1578, "not integer")?;
                refuse(below(x1577, 1), at1578, "below 1")?;
            }
            _ => {
                return at1578.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_release_name(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_30, v),
        at,
        "does not match ^[a-z0-9][a-z0-9._-]{0,63}$",
    )?;
    Ok(())
}

fn check_tools_release_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "images"), at, "missing field images")?;
    for (k1583, x1584) in v.as_object().into_iter().flatten() {
        let at1585 = &At::Key(at, k1583);
        match k1583.as_str() {
            "origin_id" => {
                check_origin_id(x1584, at1585)?;
            }
            "images" => {
                refuse(!(x1584.is_array()), at1585, "not array")?;
                refuse(items_below(x1584, 1), at1585, "fewer than 1 items")?;
                refuse(items_above(x1584, 16), at1585, "more than 16 items")?;
                for (i, x1586) in x1584.as_array().into_iter().flatten().enumerate() {
                    let at1587 = &At::Index(at1585, i);
                    check_tools_image(x1586, at1587)?;
                }
            }
            "kernels" => {
                refuse(!(x1584.is_array()), at1585, "not array")?;
                refuse(items_above(x1584, 8), at1585, "more than 8 items")?;
                for (i, x1588) in x1584.as_array().into_iter().flatten().enumerate() {
                    let at1589 = &At::Index(at1585, i);
                    check_tools_kernel(x1588, at1589)?;
                }
            }
            _ => {
                return at1585.fail("unknown field");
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
    for (k1590, x1591) in v.as_object().into_iter().flatten() {
        let at1592 = &At::Key(at, k1590);
        match k1590.as_str() {
            "releases" => {
                refuse(!(x1591.is_array()), at1592, "not array")?;
                refuse(items_above(x1591, 4096), at1592, "more than 4096 items")?;
                for (i, x1593) in x1591.as_array().into_iter().flatten().enumerate() {
                    let at1594 = &At::Index(at1592, i);
                    check_tools_release(x1593, at1594)?;
                }
            }
            _ => {
                return at1592.fail("unknown field");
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
    for (k1595, x1596) in v.as_object().into_iter().flatten() {
        let at1597 = &At::Key(at, k1595);
        match k1595.as_str() {
            "operation_id" => {
                refuse(!(x1596.is_string()), at1597, "not string")?;
                refuse(!fits(&RE_4, x1596), at1597, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1596.is_string()), at1597, "not string")?;
                refuse(!fits(&RE_4, x1596), at1597, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1596)), at1597, "not integer")?;
                refuse(below(x1596, 0), at1597, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1596, at1597)?;
            }
            "env" => {
                refuse(!(x1596.is_object()), at1597, "not object")?;
                refuse(fields_above(x1596, 128), at1597, "more than 128 fields")?;
                for (k1598, x1599) in x1596.as_object().into_iter().flatten() {
                    let at1600 = &At::Key(at1597, k1598);
                    refuse(!(x1599.is_string()), at1600, "not string")?;
                    refuse(
                        chars_above(x1599, 32768),
                        at1600,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1596.is_array()), at1597, "not array")?;
                refuse(items_above(x1596, 128), at1597, "more than 128 items")?;
                refuse(!unique(x1596), at1597, "items repeat")?;
                for (i, x1601) in x1596.as_array().into_iter().flatten().enumerate() {
                    let at1602 = &At::Index(at1597, i);
                    refuse(!(x1601.is_string()), at1602, "not string")?;
                    refuse(
                        chars_above(x1601, 256),
                        at1602,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1596)), at1597, "not integer")?;
                refuse(below(x1596, 0), at1597, "below 0")?;
                refuse(above(x1596, 4294967294), at1597, "above 4294967294")?;
            }
            _ => {
                return at1597.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1603, x1604) in v.as_object().into_iter().flatten() {
        let at1605 = &At::Key(at, k1603);
        match k1603.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1604)), at1605, "not integer")?;
                refuse(below(x1604, 1), at1605, "below 1")?;
                refuse(above(x1604, 32), at1605, "above 32")?;
            }
            _ => {
                return at1605.fail("unknown field");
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
    for (k1606, x1607) in v.as_object().into_iter().flatten() {
        let at1608 = &At::Key(at, k1606);
        match k1606.as_str() {
            "tenant_id" => {
                check_tenant_id(x1607, at1608)?;
            }
            "operation_id" => {
                check_operation_id(x1607, at1608)?;
            }
            "source" => {
                check_warm_source(x1607, at1608)?;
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

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1609, x1610) in v.as_object().into_iter().flatten() {
        let at1611 = &At::Key(at, k1609);
        match k1609.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1610, at1611)?;
            }
            _ => {
                return at1611.fail("unknown field");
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
    for (k1612, x1613) in v.as_object().into_iter().flatten() {
        let at1614 = &At::Key(at, k1612);
        match k1612.as_str() {
            "reason" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(
                    !(matches!(
                        x1613.as_str(),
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
                    at1614,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1613)), at1614, "not integer")?;
            }
            _ => {
                return at1614.fail("unknown field");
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
        !fits(&RE_31, v),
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
    for (k1615, x1616) in v.as_object().into_iter().flatten() {
        let at1617 = &At::Key(at, k1615);
        match k1615.as_str() {
            "state" => {
                check_warm_resolution_state(x1616, at1617)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1616, at1617).is_ok())
                    + usize::from(x1616.is_null());
                refuse(
                    matched != 1,
                    at1617,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1616.is_string()), at1617, "not string")?;
            }
            _ => {
                return at1617.fail("unknown field");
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
    for (k1618, x1619) in v.as_object().into_iter().flatten() {
        let at1620 = &At::Key(at, k1618);
        match k1618.as_str() {
            "tenant_id" => {
                check_tenant_id(x1619, at1620)?;
            }
            "source" => {
                check_warm_source(x1619, at1620)?;
            }
            _ => {
                return at1620.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1621, x1622) in v.as_object().into_iter().flatten() {
        let at1623 = &At::Key(at, k1621);
        match k1621.as_str() {
            "kind" => {
                refuse(!(x1622.is_string()), at1623, "not string")?;
                refuse(
                    !(matches!(x1622.as_str(), Some("restore"))),
                    at1623,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1622.is_string()), at1623, "not string")?;
                refuse(chars_below(x1622, 1), at1623, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1622, 256),
                    at1623,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1623.fail("unknown field");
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
    for (k1624, x1625) in v.as_object().into_iter().flatten() {
        let at1626 = &At::Key(at, k1624);
        match k1624.as_str() {
            "tenant_id" => {
                check_tenant_id(x1625, at1626)?;
            }
            "sandbox_ids" => {
                refuse(!(x1625.is_array()), at1626, "not array")?;
                refuse(items_below(x1625, 1), at1626, "fewer than 1 items")?;
                refuse(items_above(x1625, 64), at1626, "more than 64 items")?;
                refuse(!unique(x1625), at1626, "items repeat")?;
                for (i, x1627) in x1625.as_array().into_iter().flatten().enumerate() {
                    let at1628 = &At::Index(at1626, i);
                    check_sandbox_id(x1627, at1628)?;
                }
            }
            _ => {
                return at1626.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1629, x1630) in v.as_object().into_iter().flatten() {
        let at1631 = &At::Key(at, k1629);
        match k1629.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1630, at1631)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1630, at1631)?;
            }
            _ => {
                return at1631.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1632, x1633) in v.as_object().into_iter().flatten() {
        let at1634 = &At::Key(at, k1632);
        match k1632.as_str() {
            "results" => {
                refuse(!(x1633.is_array()), at1634, "not array")?;
                for (i, x1635) in x1633.as_array().into_iter().flatten().enumerate() {
                    let at1636 = &At::Index(at1634, i);
                    check_warm_stock_kill_result(x1635, at1636)?;
                }
            }
            _ => {
                return at1634.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1637, x1638) in v.as_object().into_iter().flatten() {
        let at1639 = &At::Key(at, k1637);
        match k1637.as_str() {
            "sandboxes" => {
                refuse(!(x1638.is_array()), at1639, "not array")?;
                refuse(items_above(x1638, 1024), at1639, "more than 1024 items")?;
                for (i, x1640) in x1638.as_array().into_iter().flatten().enumerate() {
                    let at1641 = &At::Index(at1639, i);
                    check_warm_stock_listed(x1640, at1641)?;
                }
            }
            "truncated" => {
                refuse(!(x1638.is_boolean()), at1639, "not boolean")?;
            }
            _ => {
                return at1639.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1642, x1643) in v.as_object().into_iter().flatten() {
        let at1644 = &At::Key(at, k1642);
        match k1642.as_str() {
            "tenant_id" => {
                check_tenant_id(x1643, at1644)?;
            }
            "key" => {
                check_warm_key(x1643, at1644)?;
            }
            _ => {
                return at1644.fail("unknown field");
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
    for (k1645, x1646) in v.as_object().into_iter().flatten() {
        let at1647 = &At::Key(at, k1645);
        match k1645.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1646, at1647)?;
            }
            "node" => {
                check_node_id(x1646, at1647)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1646)), at1647, "not integer")?;
                refuse(below(x1646, 0), at1647, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1646.is_boolean()), at1647, "not boolean")?;
            }
            _ => {
                return at1647.fail("unknown field");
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
    for (k1648, x1649) in v.as_object().into_iter().flatten() {
        let at1650 = &At::Key(at, k1648);
        match k1648.as_str() {
            "tenant_id" => {
                check_tenant_id(x1649, at1650)?;
            }
            "template" => {
                refuse(!(x1649.is_string()), at1650, "not string")?;
                refuse(chars_below(x1649, 1), at1650, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1649, 256),
                    at1650,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1649, at1650)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1649, at1650).is_ok())
                    + usize::from(x1649.is_null());
                refuse(
                    matched != 1,
                    at1650,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1650.fail("unknown field");
            }
        }
    }
    Ok(())
}

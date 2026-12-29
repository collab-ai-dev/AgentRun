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
        "DiskVersionCommitAnswer" => check_disk_version_commit_answer,
        "DiskVersionCommitOutcome" => check_disk_version_commit_outcome,
        "DiskVersionCommitRequest" => check_disk_version_commit_request,
        "DiskVersionDurability" => check_disk_version_durability,
        "DiskVersionExpiryAnswer" => check_disk_version_expiry_answer,
        "DiskVersionExpiryPlace" => check_disk_version_expiry_place,
        "DiskVersionExpiryRequest" => check_disk_version_expiry_request,
        "DiskVersionId" => check_disk_version_id,
        "DiskVersionLabels" => check_disk_version_labels,
        "DiskVersionObject" => check_disk_version_object,
        "DiskVersionPage" => check_disk_version_page,
        "DiskVersionRecord" => check_disk_version_record,
        "DiskVersionRecordAlone" => check_disk_version_record_alone,
        "DiskVersionRecordAmend" => check_disk_version_record_amend,
        "DiskVersionRecordAnswer" => check_disk_version_record_answer,
        "DiskVersionRecordOutcome" => check_disk_version_record_outcome,
        "DiskVersionRecordRelease" => check_disk_version_record_release,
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
        "StoreDiskVersionCommit" => check_store_disk_version_commit,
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
    "DiskVersionCommitAnswer",
    "DiskVersionCommitOutcome",
    "DiskVersionCommitRequest",
    "DiskVersionDurability",
    "DiskVersionExpiryAnswer",
    "DiskVersionExpiryPlace",
    "DiskVersionExpiryRequest",
    "DiskVersionId",
    "DiskVersionLabels",
    "DiskVersionObject",
    "DiskVersionPage",
    "DiskVersionRecord",
    "DiskVersionRecordAlone",
    "DiskVersionRecordAmend",
    "DiskVersionRecordAnswer",
    "DiskVersionRecordOutcome",
    "DiskVersionRecordRelease",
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
    "StoreDiskVersionCommit",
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
    (
        "ArtifactKind",
        &["rootfs", "snapshot", "toolkit", "disk_version"],
    ),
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
        "DiskVersionCommitOutcome",
        &[
            "committed",
            "fits",
            "over_quota",
            "deleted",
            "expired",
            "late",
            "superseded",
            "stale_copies",
            "foreign",
        ],
    ),
    ("DiskVersionDurability", &["local", "uploading", "durable"]),
    (
        "DiskVersionRecordOutcome",
        &["done", "not_found", "ended", "earlier"],
    ),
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

impl Validated for models::DiskVersionCommitAnswer {
    const NAME: &'static str = "DiskVersionCommitAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_commit_answer(value, &At::Root)
    }
}

impl Validated for models::DiskVersionCommitOutcome {
    const NAME: &'static str = "DiskVersionCommitOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_commit_outcome(value, &At::Root)
    }
}

impl Validated for models::DiskVersionCommitRequest {
    const NAME: &'static str = "DiskVersionCommitRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_commit_request(value, &At::Root)
    }
}

impl Validated for models::DiskVersionDurability {
    const NAME: &'static str = "DiskVersionDurability";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_durability(value, &At::Root)
    }
}

impl Validated for models::DiskVersionExpiryAnswer {
    const NAME: &'static str = "DiskVersionExpiryAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_expiry_answer(value, &At::Root)
    }
}

impl Validated for models::DiskVersionExpiryPlace {
    const NAME: &'static str = "DiskVersionExpiryPlace";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_expiry_place(value, &At::Root)
    }
}

impl Validated for models::DiskVersionExpiryRequest {
    const NAME: &'static str = "DiskVersionExpiryRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_expiry_request(value, &At::Root)
    }
}

impl Validated for models::DiskVersionObject {
    const NAME: &'static str = "DiskVersionObject";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_object(value, &At::Root)
    }
}

impl Validated for models::DiskVersionPage {
    const NAME: &'static str = "DiskVersionPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_page(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRecord {
    const NAME: &'static str = "DiskVersionRecord";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_record(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRecordAlone {
    const NAME: &'static str = "DiskVersionRecordAlone";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_record_alone(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRecordAmend {
    const NAME: &'static str = "DiskVersionRecordAmend";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_record_amend(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRecordAnswer {
    const NAME: &'static str = "DiskVersionRecordAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_record_answer(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRecordOutcome {
    const NAME: &'static str = "DiskVersionRecordOutcome";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_record_outcome(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRecordRelease {
    const NAME: &'static str = "DiskVersionRecordRelease";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_record_release(value, &At::Root)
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

impl Validated for models::StoreDiskVersionCommit {
    const NAME: &'static str = "StoreDiskVersionCommit";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_disk_version_commit(value, &At::Root)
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
        !(matches!(
            v.as_str(),
            Some("rootfs" | "snapshot" | "toolkit" | "disk_version")
        )),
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
            "amendments" => {
                refuse(!(is_integer(x188)), at189, "not integer")?;
                refuse(below(x188, 0), at189, "below 0")?;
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

fn check_disk_version_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k193, x194) in v.as_object().into_iter().flatten() {
        let at195 = &At::Key(at, k193);
        match k193.as_str() {
            "outcome" => {
                check_disk_version_commit_outcome(x194, at195)?;
            }
            "document" => {
                check_manifest_digest(x194, at195)?;
            }
            "store_time_ms" => {
                refuse(!(is_integer(x194)), at195, "not integer")?;
                refuse(below(x194, 0), at195, "below 0")?;
            }
            "stale" => {
                refuse(!(x194.is_array()), at195, "not array")?;
                refuse(items_above(x194, 65), at195, "more than 65 items")?;
                for (i, x196) in x194.as_array().into_iter().flatten().enumerate() {
                    let at197 = &At::Index(at195, i);
                    check_origin_object_name(x196, at197)?;
                }
            }
            _ => {
                return at195.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_commit_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some(
                "committed"
                    | "fits"
                    | "over_quota"
                    | "deleted"
                    | "expired"
                    | "late"
                    | "superseded"
                    | "stale_copies"
                    | "foreign"
            )
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_version_commit_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    refuse(
        missing(v, "commit_not_after"),
        at,
        "missing field commit_not_after",
    )?;
    refuse(missing(v, "sent"), at, "missing field sent")?;
    for (k198, x199) in v.as_object().into_iter().flatten() {
        let at200 = &At::Key(at, k198);
        match k198.as_str() {
            "version" => {
                check_disk_version(x199, at200)?;
            }
            "origin_id" => {
                check_origin_id(x199, at200)?;
            }
            "document" => {
                check_manifest_digest(x199, at200)?;
            }
            "objects" => {
                refuse(!(x199.is_array()), at200, "not array")?;
                refuse(items_below(x199, 1), at200, "fewer than 1 items")?;
                refuse(items_above(x199, 65), at200, "more than 65 items")?;
                for (i, x201) in x199.as_array().into_iter().flatten().enumerate() {
                    let at202 = &At::Index(at200, i);
                    check_disk_version_object(x201, at202)?;
                }
            }
            "commit_not_after" => {
                refuse(!(is_integer(x199)), at200, "not integer")?;
                refuse(below(x199, 0), at200, "below 0")?;
            }
            "sent" => {
                refuse(!(x199.is_boolean()), at200, "not boolean")?;
            }
            _ => {
                return at200.fail("unknown field");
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

fn check_disk_version_expiry_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "ended"), at, "missing field ended")?;
    refuse(missing(v, "failed"), at, "missing field failed")?;
    for (k203, x204) in v.as_object().into_iter().flatten() {
        let at205 = &At::Key(at, k203);
        match k203.as_str() {
            "ended" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
                refuse(below(x204, 0), at205, "below 0")?;
            }
            "failed" => {
                refuse(!(is_integer(x204)), at205, "not integer")?;
                refuse(below(x204, 0), at205, "below 0")?;
            }
            "next" => {
                check_disk_version_expiry_place(x204, at205)?;
            }
            _ => {
                return at205.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_expiry_place(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(
        missing(v, "expires_at_ms"),
        at,
        "missing field expires_at_ms",
    )?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k206, x207) in v.as_object().into_iter().flatten() {
        let at208 = &At::Key(at, k206);
        match k206.as_str() {
            "expires_at_ms" => {
                refuse(!(is_integer(x207)), at208, "not integer")?;
                refuse(below(x207, 0), at208, "below 0")?;
            }
            "version" => {
                check_disk_version_id(x207, at208)?;
            }
            _ => {
                return at208.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_expiry_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "grace_secs"), at, "missing field grace_secs")?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    for (k209, x210) in v.as_object().into_iter().flatten() {
        let at211 = &At::Key(at, k209);
        match k209.as_str() {
            "grace_secs" => {
                refuse(!(is_integer(x210)), at211, "not integer")?;
                refuse(below(x210, 0), at211, "below 0")?;
                refuse(above(x210, 86400), at211, "above 86400")?;
            }
            "limit" => {
                refuse(!(is_integer(x210)), at211, "not integer")?;
                refuse(below(x210, 1), at211, "below 1")?;
                refuse(above(x210, 256), at211, "above 256")?;
            }
            "after" => {
                check_disk_version_expiry_place(x210, at211)?;
            }
            _ => {
                return at211.fail("unknown field");
            }
        }
    }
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
    for (k212, x213) in v.as_object().into_iter().flatten() {
        let at214 = &At::Key(at, k212);
        refuse(!(x213.is_string()), at214, "not string")?;
        refuse(chars_above(x213, 128), at214, "longer than 128 characters")?;
    }
    Ok(())
}

fn check_disk_version_object(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k215, x216) in v.as_object().into_iter().flatten() {
        let at217 = &At::Key(at, k215);
        match k215.as_str() {
            "name" => {
                check_origin_object_name(x216, at217)?;
            }
            "bytes" => {
                refuse(!(is_integer(x216)), at217, "not integer")?;
                refuse(below(x216, 1), at217, "below 1")?;
            }
            "copy" => {
                check_copy_id(x216, at217)?;
            }
            "new" => {
                refuse(!(x216.is_boolean()), at217, "not boolean")?;
            }
            _ => {
                return at217.fail("unknown field");
            }
        }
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
    for (k218, x219) in v.as_object().into_iter().flatten() {
        let at220 = &At::Key(at, k218);
        match k218.as_str() {
            "versions" => {
                refuse(!(x219.is_array()), at220, "not array")?;
                for (i, x221) in x219.as_array().into_iter().flatten().enumerate() {
                    let at222 = &At::Index(at220, i);
                    check_disk_version(x221, at222)?;
                }
            }
            "next_cursor" => {
                refuse(!(x219.is_string()), at220, "not string")?;
                refuse(chars_below(x219, 1), at220, "shorter than 1 characters")?;
                refuse(chars_above(x219, 20), at220, "longer than 20 characters")?;
            }
            "rules" => {
                check_disk_version_rules(x219, at220)?;
            }
            "versions_bytes" => {
                refuse(!(is_integer(x219)), at220, "not integer")?;
                refuse(below(x219, 0), at220, "below 0")?;
            }
            "layers" => {
                refuse(!(is_integer(x219)), at220, "not integer")?;
                refuse(below(x219, 0), at220, "below 0")?;
            }
            _ => {
                return at220.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "version" => {
                check_disk_version(x224, at225)?;
            }
            "origin_id" => {
                check_origin_id(x224, at225)?;
            }
            "document" => {
                check_manifest_digest(x224, at225)?;
            }
            "objects" => {
                refuse(!(x224.is_array()), at225, "not array")?;
                refuse(items_below(x224, 1), at225, "fewer than 1 items")?;
                refuse(items_above(x224, 65), at225, "more than 65 items")?;
                for (i, x226) in x224.as_array().into_iter().flatten().enumerate() {
                    let at227 = &At::Index(at225, i);
                    check_disk_version_object(x226, at227)?;
                }
            }
            _ => {
                return at225.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_record_alone(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "only_later"), at, "missing field only_later")?;
    for (k228, x229) in v.as_object().into_iter().flatten() {
        let at230 = &At::Key(at, k228);
        match k228.as_str() {
            "expires_after_secs" => {
                refuse(!(is_integer(x229)), at230, "not integer")?;
                refuse(below(x229, 0), at230, "below 0")?;
                refuse(above(x229, 3153600000), at230, "above 3153600000")?;
            }
            "labels" => {
                check_disk_version_labels(x229, at230)?;
            }
            "keep" => {
                refuse(!(x229.is_boolean()), at230, "not boolean")?;
            }
            "only_later" => {
                refuse(!(x229.is_boolean()), at230, "not boolean")?;
            }
            _ => {
                return at230.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_record_amend(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "request_digest"),
        at,
        "missing field request_digest",
    )?;
    for (k231, x232) in v.as_object().into_iter().flatten() {
        let at233 = &At::Key(at, k231);
        match k231.as_str() {
            "tenant_id" => {
                check_tenant_id(x232, at233)?;
            }
            "operation_id" => {
                check_operation_id(x232, at233)?;
            }
            "request_digest" => {
                check_manifest_digest(x232, at233)?;
            }
            "version" => {
                check_disk_version(x232, at233)?;
            }
            "alone" => {
                check_disk_version_record_alone(x232, at233)?;
            }
            _ => {
                return at233.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_record_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k234, x235) in v.as_object().into_iter().flatten() {
        let at236 = &At::Key(at, k234);
        match k234.as_str() {
            "outcome" => {
                check_disk_version_record_outcome(x235, at236)?;
            }
            "version" => {
                check_disk_version(x235, at236)?;
            }
            "replayed" => {
                refuse(!(x235.is_boolean()), at236, "not boolean")?;
            }
            _ => {
                return at236.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_record_outcome(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(v.as_str(), Some("done" | "not_found" | "ended" | "earlier"))),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_version_record_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(
        missing(v, "request_digest"),
        at,
        "missing field request_digest",
    )?;
    for (k237, x238) in v.as_object().into_iter().flatten() {
        let at239 = &At::Key(at, k237);
        match k237.as_str() {
            "tenant_id" => {
                check_tenant_id(x238, at239)?;
            }
            "operation_id" => {
                check_operation_id(x238, at239)?;
            }
            "request_digest" => {
                check_manifest_digest(x238, at239)?;
            }
            "version" => {
                check_disk_version(x238, at239)?;
            }
            _ => {
                return at239.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_rules(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k240, x241) in v.as_object().into_iter().flatten() {
        let at242 = &At::Key(at, k240);
        match k240.as_str() {
            "keep_last_count" => {
                refuse(!(is_integer(x241)), at242, "not integer")?;
                refuse(below(x241, 1), at242, "below 1")?;
                refuse(above(x241, 4294967295), at242, "above 4294967295")?;
            }
            "keep_last_secs" => {
                refuse(!(is_integer(x241)), at242, "not integer")?;
                refuse(below(x241, 1), at242, "below 1")?;
            }
            "max_bytes" => {
                refuse(!(is_integer(x241)), at242, "not integer")?;
                refuse(below(x241, 1), at242, "below 1")?;
            }
            _ => {
                return at242.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_take(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k243, x244) in v.as_object().into_iter().flatten() {
        let at245 = &At::Key(at, k243);
        match k243.as_str() {
            "labels" => {
                check_disk_version_labels(x244, at245)?;
            }
            "keep" => {
                refuse(!(x244.is_boolean()), at245, "not boolean")?;
            }
            "durable" => {
                refuse(!(x244.is_boolean()), at245, "not boolean")?;
            }
            "expires_after_secs" => {
                refuse(!(is_integer(x244)), at245, "not integer")?;
                refuse(below(x244, 1), at245, "below 1")?;
                refuse(above(x244, 3153600000), at245, "above 3153600000")?;
            }
            "root" => {
                refuse(!(x244.is_boolean()), at245, "not boolean")?;
            }
            _ => {
                return at245.fail("unknown field");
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
    for (k246, x247) in v.as_object().into_iter().flatten() {
        let at248 = &At::Key(at, k246);
        match k246.as_str() {
            "outcome" => {
                check_ended_run_outcome(x247, at248)?;
            }
            _ => {
                return at248.fail("unknown field");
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
    for (k249, x250) in v.as_object().into_iter().flatten() {
        let at251 = &At::Key(at, k249);
        match k249.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x250, at251)?;
            }
            "tenancy" => {
                check_tenancy(x250, at251)?;
            }
            "kill_operation_id" => {
                let matched = usize::from(check_operation_id(x250, at251).is_ok())
                    + usize::from(x250.is_null());
                refuse(
                    matched != 1,
                    at251,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "commit_may_land" => {
                refuse(!(x250.is_boolean()), at251, "not boolean")?;
            }
            _ => {
                return at251.fail("unknown field");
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
    for (k252, x253) in v.as_object().into_iter().flatten() {
        let at254 = &At::Key(at, k252);
        match k252.as_str() {
            "epoch" => {
                refuse(!(x253.is_string()), at254, "not string")?;
                refuse(!fits(&RE_4, x253), at254, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
                refuse(below(x253, 0), at254, "below 0")?;
            }
            "names" => {
                refuse(!(x253.is_array()), at254, "not array")?;
                refuse(items_above(x253, 128), at254, "more than 128 items")?;
                for (i, x255) in x253.as_array().into_iter().flatten().enumerate() {
                    let at256 = &At::Index(at254, i);
                    refuse(!(x255.is_string()), at256, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x253.is_boolean()), at254, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x253.is_boolean()), at254, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x253.is_boolean()), at254, "not boolean")?;
            }
            "envd_pending" => {
                refuse(!(x253.is_boolean()), at254, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x253.is_string()), at254, "not string")?;
                refuse(!fits(&RE_4, x253), at254, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x253.is_string()), at254, "not string")?;
                refuse(
                    chars_above(x253, 4096),
                    at254,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x253)), at254, "not integer")?;
                refuse(below(x253, 0), at254, "below 0")?;
                refuse(above(x253, 4294967294), at254, "above 4294967294")?;
            }
            _ => {
                return at254.fail("unknown field");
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
    for (k257, x258) in v.as_object().into_iter().flatten() {
        let at259 = &At::Key(at, k257);
        match k257.as_str() {
            "node_id" => {
                check_node_id(x258, at259)?;
            }
            "instance_uid" => {
                check_instance_uid(x258, at259)?;
            }
            "state" => {
                check_evacuation_state(x258, at259)?;
            }
            "started_at" => {
                refuse(!(is_integer(x258)), at259, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x258)), at259, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x258, at259)?;
            }
            "updated_at" => {
                refuse(!(is_integer(x258)), at259, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x258)), at259, "not integer")?;
                refuse(below(x258, 0), at259, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x258, at259).is_ok())
                    + usize::from(x258.is_null());
                refuse(
                    matched != 1,
                    at259,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x258, at259).is_ok())
                    + usize::from(x258.is_null());
                refuse(
                    matched != 1,
                    at259,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x258.is_array()), at259, "not array")?;
                refuse(items_above(x258, 1024), at259, "more than 1024 items")?;
                for (i, x260) in x258.as_array().into_iter().flatten().enumerate() {
                    let at261 = &At::Index(at259, i);
                    check_evacuation_failure(x260, at261)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x258)), at259, "not integer")?;
                refuse(below(x258, 0), at259, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x258, at259).is_ok())
                    + usize::from(x258.is_null());
                refuse(
                    matched != 1,
                    at259,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at259.fail("unknown field");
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
    for (k262, x263) in v.as_object().into_iter().flatten() {
        let at264 = &At::Key(at, k262);
        match k262.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x263, at264)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x263, at264)?;
            }
            "reason" => {
                check_migration_reason(x263, at264)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x263, at264).is_ok())
                    + usize::from(x263.is_null());
                refuse(
                    matched != 1,
                    at264,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x263, at264).is_ok())
                    + usize::from(x263.is_null());
                refuse(
                    matched != 1,
                    at264,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x263)), at264, "not integer")?;
            }
            _ => {
                return at264.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k265, x266) in v.as_object().into_iter().flatten() {
        let at267 = &At::Key(at, k265);
        match k265.as_str() {
            "evacuations" => {
                refuse(!(x266.is_array()), at267, "not array")?;
                for (i, x268) in x266.as_array().into_iter().flatten().enumerate() {
                    let at269 = &At::Index(at267, i);
                    check_evacuation(x268, at269)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x266, at267).is_ok()) + usize::from(x266.is_null());
                refuse(
                    matched != 1,
                    at267,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at267.fail("unknown field");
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
    for (k270, x271) in v.as_object().into_iter().flatten() {
        let at272 = &At::Key(at, k270);
        match k270.as_str() {
            "instance_uid" => {
                check_instance_uid(x271, at272)?;
            }
            "state" => {
                check_evacuation_state(x271, at272)?;
            }
            "started" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 0), at272, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x271.is_array()), at272, "not array")?;
                refuse(items_above(x271, 1024), at272, "more than 1024 items")?;
                for (i, x273) in x271.as_array().into_iter().flatten().enumerate() {
                    let at274 = &At::Index(at272, i);
                    check_evacuation_failure(x273, at274)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x271)), at272, "not integer")?;
                refuse(below(x271, 0), at272, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x271, at272).is_ok())
                    + usize::from(x271.is_null());
                refuse(
                    matched != 1,
                    at272,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at272.fail("unknown field");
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
    for (k275, x276) in v.as_object().into_iter().flatten() {
        let at277 = &At::Key(at, k275);
        match k275.as_str() {
            "node_id" => {
                check_node_id(x276, at277)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x276)), at277, "not integer")?;
                refuse(below(x276, 1), at277, "below 1")?;
                refuse(above(x276, 604800), at277, "above 604800")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x276, at277)?;
            }
            _ => {
                return at277.fail("unknown field");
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
    for (k278, x279) in v.as_object().into_iter().flatten() {
        let at280 = &At::Key(at, k278);
        match k278.as_str() {
            "node_id" => {
                check_node_id(x279, at280)?;
            }
            "instance_uid" => {
                check_instance_uid(x279, at280)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x279)), at280, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x279, at280)?;
            }
            _ => {
                return at280.fail("unknown field");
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
    for (k281, x282) in v.as_object().into_iter().flatten() {
        let at283 = &At::Key(at, k281);
        match k281.as_str() {
            "kind" => {
                refuse(!(x282.is_string()), at283, "not string")?;
                refuse(
                    !(matches!(x282.as_str(), Some("exec"))),
                    at283,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x282.is_array()), at283, "not array")?;
                refuse(items_below(x282, 1), at283, "fewer than 1 items")?;
                refuse(items_above(x282, 256), at283, "more than 256 items")?;
                for (i, x284) in x282.as_array().into_iter().flatten().enumerate() {
                    let at285 = &At::Index(at283, i);
                    refuse(!(x284.is_string()), at285, "not string")?;
                    refuse(chars_below(x284, 1), at285, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x284, 4096),
                        at285,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at283.fail("unknown field");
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
    for (k286, x287) in v.as_object().into_iter().flatten() {
        let at288 = &At::Key(at, k286);
        match k286.as_str() {
            "operations" => {
                refuse(!(x287.is_array()), at288, "not array")?;
                for (i, x289) in x287.as_array().into_iter().flatten().enumerate() {
                    let at290 = &At::Index(at288, i);
                    check_internal_operation_view(x289, at290)?;
                }
            }
            "next" => {
                refuse(
                    !(x287.is_string() || x287.is_null()),
                    at288,
                    "not string or null",
                )?;
            }
            _ => {
                return at288.fail("unknown field");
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
    for (k291, x292) in v.as_object().into_iter().flatten() {
        let at293 = &At::Key(at, k291);
        match k291.as_str() {
            "new_per_sec" => {
                refuse(!(is_integer(x292)), at293, "not integer")?;
                refuse(below(x292, 1), at293, "below 1")?;
            }
            "open" => {
                refuse(!(is_integer(x292)), at293, "not integer")?;
                refuse(below(x292, 1), at293, "below 1")?;
            }
            _ => {
                return at293.fail("unknown field");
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
    for (k294, x295) in v.as_object().into_iter().flatten() {
        let at296 = &At::Key(at, k294);
        match k294.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x295)), at296, "not integer")?;
                refuse(below(x295, 0), at296, "below 0")?;
                refuse(above(x295, 1000), at296, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x295)), at296, "not integer")?;
                refuse(below(x295, 0), at296, "below 0")?;
                refuse(above(x295, 1000), at296, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x295)), at296, "not integer")?;
                refuse(below(x295, 0), at296, "below 0")?;
                refuse(above(x295, 1000), at296, "above 1000")?;
            }
            _ => {
                return at296.fail("unknown field");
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
    for (k297, x298) in v.as_object().into_iter().flatten() {
        let at299 = &At::Key(at, k297);
        match k297.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x298)), at299, "not integer")?;
                refuse(below(x298, 0), at299, "below 0")?;
            }
            "rescued" => {
                refuse(!(x298.is_boolean()), at299, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x298.is_boolean()), at299, "not boolean")?;
            }
            _ => {
                return at299.fail("unknown field");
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
    for (k300, x301) in v.as_object().into_iter().flatten() {
        let at302 = &At::Key(at, k300);
        match k300.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x301)), at302, "not integer")?;
                refuse(below(x301, 0), at302, "below 0")?;
            }
            "page_tables_bytes" => {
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
    for (k303, x304) in v.as_object().into_iter().flatten() {
        let at305 = &At::Key(at, k303);
        match k303.as_str() {
            "pid" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, 1), at305, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, 0), at305, "below 0")?;
            }
            "state" => {
                refuse(!(x304.is_string()), at305, "not string")?;
                refuse(chars_above(x304, 1), at305, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x304.is_string()), at305, "not string")?;
                refuse(chars_above(x304, 64), at305, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, 0), at305, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, 0), at305, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, 0), at305, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x304)), at305, "not integer")?;
                refuse(below(x304, -1000), at305, "below -1000")?;
                refuse(above(x304, 1000), at305, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x304.is_string()), at305, "not string")?;
                refuse(chars_above(x304, 256), at305, "longer than 256 characters")?;
            }
            _ => {
                return at305.fail("unknown field");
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
    for (k306, x307) in v.as_object().into_iter().flatten() {
        let at308 = &At::Key(at, k306);
        match k306.as_str() {
            "seq" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "trigger" => {
                refuse(!(x307.is_string()), at308, "not string")?;
                refuse(
                    !(matches!(x307.as_str(), Some("timer" | "event"))),
                    at308,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "truncated" => {
                refuse(!(x307.is_boolean()), at308, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x307, at308)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x307, at308)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x307, at308)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x307, at308)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x307)), at308, "not integer")?;
                refuse(below(x307, 0), at308, "below 0")?;
            }
            "top" => {
                refuse(!(x307.is_array()), at308, "not array")?;
                refuse(items_above(x307, 64), at308, "more than 64 items")?;
                for (i, x309) in x307.as_array().into_iter().flatten().enumerate() {
                    let at310 = &At::Index(at308, i);
                    check_guest_diagnostic_process(x309, at310)?;
                }
            }
            "kills" => {
                refuse(!(x307.is_array()), at308, "not array")?;
                refuse(items_above(x307, 32), at308, "more than 32 items")?;
                for (i, x311) in x307.as_array().into_iter().flatten().enumerate() {
                    let at312 = &At::Index(at308, i);
                    check_guest_oom_kill(x311, at312)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x307.is_array()), at308, "not array")?;
                refuse(items_above(x307, 32), at308, "more than 32 items")?;
                for (i, x313) in x307.as_array().into_iter().flatten().enumerate() {
                    let at314 = &At::Index(at308, i);
                    refuse(!(x313.is_string()), at314, "not string")?;
                    refuse(chars_above(x313, 256), at314, "longer than 256 characters")?;
                }
            }
            _ => {
                return at308.fail("unknown field");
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
    for (k315, x316) in v.as_object().into_iter().flatten() {
        let at317 = &At::Key(at, k315);
        match k315.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x316)), at317, "not integer")?;
                refuse(below(x316, 0), at317, "below 0")?;
            }
            _ => {
                return at317.fail("unknown field");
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
    for (k318, x319) in v.as_object().into_iter().flatten() {
        let at320 = &At::Key(at, k318);
        match k318.as_str() {
            "point" => {
                refuse(!(x319.is_string()), at320, "not string")?;
                refuse(
                    !(matches!(x319.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at320,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x319.is_string()), at320, "not string")?;
                refuse(
                    !(matches!(
                        x319.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at320,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x319.is_string()), at320, "not string")?;
                refuse(
                    !(matches!(
                        x319.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at320,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x319)), at320, "not integer")?;
                refuse(below(x319, 0), at320, "below 0")?;
            }
            _ => {
                return at320.fail("unknown field");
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
    for (k321, x322) in v.as_object().into_iter().flatten() {
        let at323 = &At::Key(at, k321);
        match k321.as_str() {
            "egress_mode" => {
                check_egress_mode(x322, at323)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x322)), at323, "not integer")?;
                refuse(below(x322, 1), at323, "below 1")?;
            }
            _ => {
                return at323.fail("unknown field");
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
    for (k324, x325) in v.as_object().into_iter().flatten() {
        let at326 = &At::Key(at, k324);
        match k324.as_str() {
            "pid" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 1), at326, "below 1")?;
            }
            "process" => {
                refuse(!(x325.is_string()), at326, "not string")?;
                refuse(chars_above(x325, 64), at326, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            "scope" => {
                refuse(!(x325.is_string()), at326, "not string")?;
                refuse(
                    !(matches!(x325.as_str(), Some("cgroup" | "guest" | "early"))),
                    at326,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x325)), at326, "not integer")?;
                refuse(below(x325, 0), at326, "below 0")?;
            }
            _ => {
                return at326.fail("unknown field");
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
    for (k327, x328) in v.as_object().into_iter().flatten() {
        let at329 = &At::Key(at, k327);
        match k327.as_str() {
            "name" => {
                refuse(!(x328.is_string()), at329, "not string")?;
                refuse(chars_below(x328, 1), at329, "shorter than 1 characters")?;
                refuse(chars_above(x328, 128), at329, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x328.is_boolean()), at329, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x328)), at329, "not integer")?;
                refuse(below(x328, 0), at329, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x328, at329)?;
            }
            _ => {
                return at329.fail("unknown field");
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
    for (k330, x331) in v.as_object().into_iter().flatten() {
        let at332 = &At::Key(at, k330);
        match k330.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, -1), at332, "below -1")?;
                refuse(above(x331, 255), at332, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x331.is_boolean()), at332, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x331.is_boolean()), at332, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 0), at332, "below 0")?;
            }
            _ => {
                return at332.fail("unknown field");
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
    for (k333, x334) in v.as_object().into_iter().flatten() {
        let at335 = &At::Key(at, k333);
        match k333.as_str() {
            "expect_tenancy" => {
                check_tenancy(x334, at335)?;
            }
            "target" => {
                check_node_instance_key(x334, at335)?;
            }
            "operation_id" => {
                check_operation_id(x334, at335)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x334)), at335, "not integer")?;
            }
            "source_closed" => {
                refuse(!(x334.is_boolean()), at335, "not boolean")?;
            }
            _ => {
                return at335.fail("unknown field");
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
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "owner" => {
                check_node_instance_key(x337, at338)?;
            }
            "tenancy" => {
                check_tenancy(x337, at338)?;
            }
            "operation_id" => {
                check_operation_id(x337, at338)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x337)), at338, "not integer")?;
            }
            _ => {
                return at338.fail("unknown field");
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
    for (k339, x340) in v.as_object().into_iter().flatten() {
        let at341 = &At::Key(at, k339);
        match k339.as_str() {
            "commit" => {
                check_archive_commit_request(x340, at341)?;
            }
            "handoff" => {
                check_handoff_plan(x340, at341)?;
            }
            "peers" => {
                check_peer_held(x340, at341)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x340)), at341, "not integer")?;
                refuse(below(x340, 0), at341, "below 0")?;
            }
            _ => {
                return at341.fail("unknown field");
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
    for (k342, x343) in v.as_object().into_iter().flatten() {
        let at344 = &At::Key(at, k342);
        match k342.as_str() {
            "owner" => {
                check_node_instance_key(x343, at344)?;
            }
            "tenancy" => {
                check_tenancy(x343, at344)?;
            }
            "operation_id" => {
                check_operation_id(x343, at344)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x343, at344)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x343, at344).is_ok())
                    + usize::from(x343.is_null());
                refuse(
                    matched != 1,
                    at344,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x343)), at344, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x343, at344).is_ok())
                    + usize::from(x343.is_null());
                refuse(
                    matched != 1,
                    at344,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at344.fail("unknown field");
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
    for (k345, x346) in v.as_object().into_iter().flatten() {
        let at347 = &At::Key(at, k345);
        match k345.as_str() {
            "kind" => {
                refuse(!(x346.is_string()), at347, "not string")?;
                refuse(
                    !(matches!(x346.as_str(), Some("paused"))),
                    at347,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at347.fail("unknown field");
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
    for (k348, x349) in v.as_object().into_iter().flatten() {
        let at350 = &At::Key(at, k348);
        match k348.as_str() {
            "migration_id" => {
                check_operation_id(x349, at350)?;
            }
            "target" => {
                check_node_instance_key(x349, at350)?;
            }
            "restore_operation_id" => {
                check_operation_id(x349, at350)?;
            }
            "mode" => {
                check_handoff_mode(x349, at350)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x349)), at350, "not integer")?;
                refuse(below(x349, 60), at350, "below 60")?;
                refuse(above(x349, 3600), at350, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x349)), at350, "not integer")?;
                refuse(below(x349, 2), at350, "below 2")?;
                refuse(above(x349, 16), at350, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x349)), at350, "not integer")?;
                refuse(below(x349, 1), at350, "below 1")?;
                refuse(above(x349, 86400), at350, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x349, at350)?;
            }
            _ => {
                return at350.fail("unknown field");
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
    for (k351, x352) in v.as_object().into_iter().flatten() {
        let at353 = &At::Key(at, k351);
        match k351.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x352, at353)?;
            }
            "migration_id" => {
                check_operation_id(x352, at353)?;
            }
            "source" => {
                check_node_instance_key(x352, at353)?;
            }
            "artifact_id" => {
                check_artifact_id(x352, at353)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x352, at353)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x352, at353)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x352) || x352.is_null()),
                    at353,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x352, at353).is_ok())
                    + usize::from(x352.is_null());
                refuse(
                    matched != 1,
                    at353,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x352)), at353, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x352)), at353, "not integer")?;
            }
            "attempts" => {
                refuse(!(x352.is_array()), at353, "not array")?;
                for (i, x354) in x352.as_array().into_iter().flatten().enumerate() {
                    let at355 = &At::Index(at353, i);
                    check_handoff_attempt(x354, at355)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x352, at353)?;
            }
            "anchor" => {
                check_sandbox_anchor(x352, at353)?;
            }
            "peers" => {
                check_peer_held(x352, at353)?;
            }
            _ => {
                return at353.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k356, x357) in v.as_object().into_iter().flatten() {
        let at358 = &At::Key(at, k356);
        match k356.as_str() {
            "recoveries" => {
                refuse(!(x357.is_array()), at358, "not array")?;
                for (i, x359) in x357.as_array().into_iter().flatten().enumerate() {
                    let at360 = &At::Index(at358, i);
                    check_handoff_recovery(x359, at360)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x357, at358).is_ok())
                    + usize::from(x357.is_null());
                refuse(
                    matched != 1,
                    at358,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at358.fail("unknown field");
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
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "operation_digest" => {
                check_manifest_digest(x362, at363)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x362, at363)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x362, at363)?;
            }
            "network_authority" => {
                check_node_network_authority(x362, at363)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x362, at363)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x362, at363)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x362, at363)?;
            }
            _ => {
                return at363.fail("unknown field");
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
    for (k364, x365) in v.as_object().into_iter().flatten() {
        let at366 = &At::Key(at, k364);
        match k364.as_str() {
            "migration_id" => {
                check_operation_id(x365, at366)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x365, at366)?;
            }
            "artifact_id" => {
                check_artifact_id(x365, at366)?;
            }
            "round" => {
                refuse(!(is_integer(x365)), at366, "not integer")?;
                refuse(below(x365, 1), at366, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x365, at366)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x365)), at366, "not integer")?;
                refuse(below(x365, 0), at366, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x365, at366)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x365, at366)?;
            }
            _ => {
                return at366.fail("unknown field");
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
    for (k367, x368) in v.as_object().into_iter().flatten() {
        let at369 = &At::Key(at, k367);
        match k367.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
                refuse(above(x368, 32), at369, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
                refuse(above(x368, 65536), at369, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
                refuse(above(x368, 60000), at369, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x368)), at369, "not integer")?;
                refuse(below(x368, 1), at369, "below 1")?;
                refuse(above(x368, 600), at369, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x368, at369)?;
            }
            _ => {
                return at369.fail("unknown field");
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
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "kind" => {
                refuse(!(x371.is_string()), at372, "not string")?;
                refuse(
                    !(matches!(x371.as_str(), Some("running"))),
                    at372,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 1), at372, "below 1")?;
                refuse(above(x371, 3600), at372, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x371, at372)?;
            }
            _ => {
                return at372.fail("unknown field");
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
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "artifact_id" => {
                check_artifact_id(x374, at375)?;
            }
            "kind" => {
                check_artifact_kind(x374, at375)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x374, at375)?;
            }
            "tenant_id" => {
                check_tenant_id(x374, at375)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x374.is_string()), at375, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(chars_below(x374, 1), at375, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x374, at375)?;
            }
            "agent_wire" => {
                check_agent_wire(x374, at375)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x374, at375).is_ok())
                    + usize::from(x374.is_null());
                refuse(
                    matched != 1,
                    at375,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x374, at375)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 1), at375, "below 1")?;
            }
            "root" => {
                check_blob_digest(x374, at375)?;
            }
            "holders" => {
                refuse(!(x374.is_array()), at375, "not array")?;
                refuse(items_below(x374, 1), at375, "fewer than 1 items")?;
                refuse(items_above(x374, 16), at375, "more than 16 items")?;
                for (i, x376) in x374.as_array().into_iter().flatten().enumerate() {
                    let at377 = &At::Index(at375, i);
                    check_peer_holder(x376, at377)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x374, at375).is_ok())
                    + usize::from(x374.is_null());
                refuse(
                    matched != 1,
                    at375,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x374, at375).is_ok())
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

fn check_http_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    refuse(missing(v, "path"), at, "missing field path")?;
    for (k378, x379) in v.as_object().into_iter().flatten() {
        let at380 = &At::Key(at, k378);
        match k378.as_str() {
            "kind" => {
                refuse(!(x379.is_string()), at380, "not string")?;
                refuse(
                    !(matches!(x379.as_str(), Some("http"))),
                    at380,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x379)), at380, "not integer")?;
                refuse(below(x379, 1), at380, "below 1")?;
                refuse(above(x379, 65535), at380, "above 65535")?;
            }
            "path" => {
                refuse(!(x379.is_string()), at380, "not string")?;
                refuse(
                    chars_above(x379, 2048),
                    at380,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_8, x379), at380, "does not match ^/")?;
            }
            _ => {
                return at380.fail("unknown field");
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
    for (k381, x382) in v.as_object().into_iter().flatten() {
        let at383 = &At::Key(at, k381);
        match k381.as_str() {
            "next" => {
                refuse(
                    !(x382.is_string() || x382.is_null()),
                    at383,
                    "not string or null",
                )?;
            }
            "artifacts" => {
                refuse(!(x382.is_array()), at383, "not array")?;
                for (i, x384) in x382.as_array().into_iter().flatten().enumerate() {
                    let at385 = &At::Index(at383, i);
                    check_internal_artifact_record(x384, at385)?;
                }
            }
            _ => {
                return at383.fail("unknown field");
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
    for (k386, x387) in v.as_object().into_iter().flatten() {
        let at388 = &At::Key(at, k386);
        match k386.as_str() {
            "artifact_id" => {
                check_artifact_id(x387, at388)?;
            }
            "tenant_id" => {
                check_tenant_id(x387, at388)?;
            }
            "created_by" => {
                refuse(!(x387.is_string()), at388, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x387, at388)?;
            }
            "state" => {
                check_artifact_state(x387, at388)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x387.is_string() || x387.is_null()),
                    at388,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x387.is_string() || x387.is_null()),
                    at388,
                    "not string or null",
                )?;
                refuse(chars_below(x387, 1), at388, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x387) || x387.is_null()),
                    at388,
                    "not integer or null",
                )?;
                refuse(below(x387, 1), at388, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x387) || x387.is_null()),
                    at388,
                    "not integer or null",
                )?;
                refuse(below(x387, 1), at388, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x387) || x387.is_null()),
                    at388,
                    "not integer or null",
                )?;
                refuse(below(x387, 1), at388, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
                refuse(below(x387, 0), at388, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x387.is_array()), at388, "not array")?;
                refuse(!unique(x387), at388, "items repeat")?;
                for (i, x389) in x387.as_array().into_iter().flatten().enumerate() {
                    let at390 = &At::Index(at388, i);
                    refuse(!(x389.is_string()), at390, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x387, at388)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x387, at388)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x387.is_array()), at388, "not array")?;
                refuse(!unique(x387), at388, "items repeat")?;
                for (i, x391) in x387.as_array().into_iter().flatten().enumerate() {
                    let at392 = &At::Index(at388, i);
                    check_origin_object_name(x391, at392)?;
                }
            }
            "grants" => {
                refuse(!(x387.is_array()), at388, "not array")?;
                refuse(items_above(x387, 1024), at388, "more than 1024 items")?;
                refuse(!unique(x387), at388, "items repeat")?;
                for (i, x393) in x387.as_array().into_iter().flatten().enumerate() {
                    let at394 = &At::Index(at388, i);
                    check_tenant_id(x393, at394)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x387, at388).is_ok())
                    + usize::from(x387.is_null());
                refuse(
                    matched != 1,
                    at388,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x387) || x387.is_null()),
                    at388,
                    "not integer or null",
                )?;
                refuse(below(x387, 1), at388, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x387) || x387.is_null()),
                    at388,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x387)), at388, "not integer")?;
            }
            _ => {
                return at388.fail("unknown field");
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
    for (k395, x396) in v.as_object().into_iter().flatten() {
        let at397 = &At::Key(at, k395);
        match k395.as_str() {
            "code" => {
                check_internal_error_code(x396, at397)?;
            }
            "message" => {
                refuse(!(x396.is_string()), at397, "not string")?;
            }
            "public_detail" => {
                refuse(!(x396.is_string()), at397, "not string")?;
                refuse(chars_above(x396, 512), at397, "longer than 512 characters")?;
            }
            "retryable" => {
                refuse(!(x396.is_boolean()), at397, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x396.is_string()), at397, "not string")?;
                refuse(!fits(&RE_4, x396), at397, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at397.fail("unknown field");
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
    for (k398, x399) in v.as_object().into_iter().flatten() {
        let at400 = &At::Key(at, k398);
        match k398.as_str() {
            "slot" => {
                refuse(!(is_integer(x399)), at400, "not integer")?;
                refuse(below(x399, 0), at400, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x399, at400)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x399, at400).is_ok())
                    + usize::from(x399.is_null());
                refuse(
                    matched != 1,
                    at400,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x399, at400).is_ok())
                    + usize::from(x399.is_null());
                refuse(
                    matched != 1,
                    at400,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x399.is_array()), at400, "not array")?;
                refuse(items_above(x399, 8), at400, "more than 8 items")?;
                for (i, x401) in x399.as_array().into_iter().flatten().enumerate() {
                    let at402 = &At::Index(at400, i);
                    check_node_instance_key(x401, at402)?;
                }
            }
            "labels" => {
                refuse(!(x399.is_object()), at400, "not object")?;
                for (k403, x404) in x399.as_object().into_iter().flatten() {
                    let at405 = &At::Key(at400, k403);
                    refuse(!(x404.is_string()), at405, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x399, at400)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x399, at400)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x399, at400).is_ok())
                    + usize::from(x399.is_null());
                refuse(
                    matched != 1,
                    at400,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x399, at400)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x399)), at400, "not integer")?;
                refuse(below(x399, 0), at400, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x399, at400)?;
            }
            _ => {
                return at400.fail("unknown field");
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
    for (k406, x407) in v.as_object().into_iter().flatten() {
        let at408 = &At::Key(at, k406);
        match k406.as_str() {
            "operation_id" => {
                check_operation_id(x407, at408)?;
            }
            "tenant_id" => {
                check_tenant_id(x407, at408)?;
            }
            "idempotency_key" => {
                refuse(!(x407.is_string()), at408, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x407, at408)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x407, at408).is_ok())
                    + usize::from(x407.is_null());
                refuse(
                    matched != 1,
                    at408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x407, at408)?;
            }
            "status" => {
                check_operation_status(x407, at408)?;
            }
            "phase" => {
                check_operation_phase(x407, at408)?;
            }
            "revision" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
                refuse(below(x407, 1), at408, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x407, at408)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x407, at408).is_ok())
                    + usize::from(x407.is_null());
                refuse(
                    matched != 1,
                    at408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x407, at408).is_ok())
                    + usize::from(x407.is_null());
                refuse(
                    matched != 1,
                    at408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x407, at408).is_ok())
                    + usize::from(x407.is_null());
                refuse(
                    matched != 1,
                    at408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x407, at408).is_ok())
                    + usize::from(x407.is_null());
                refuse(
                    matched != 1,
                    at408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x407.is_array()), at408, "not array")?;
                for (i, x409) in x407.as_array().into_iter().flatten().enumerate() {
                    let at410 = &At::Index(at408, i);
                    check_internal_operation_child(x409, at410)?;
                }
            }
            "result" => {
                refuse(
                    !(x407.is_object() || x407.is_null()),
                    at408,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x407, at408).is_ok())
                    + usize::from(x407.is_null());
                refuse(
                    matched != 1,
                    at408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x407) || x407.is_null()),
                    at408,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
            }
            "template_write" => {
                check_store_template_write(x407, at408)?;
            }
            _ => {
                return at408.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "needed"), at, "missing field needed")?;
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "needed" => {
                refuse(!(x412.is_boolean()), at413, "not boolean")?;
            }
            _ => {
                return at413.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    for (k414, x415) in v.as_object().into_iter().flatten() {
        let at416 = &At::Key(at, k414);
        match k414.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x415, at416)?;
            }
            "artifact_id" => {
                check_artifact_id(x415, at416)?;
            }
            _ => {
                return at416.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k417, x418) in v.as_object().into_iter().flatten() {
        let at419 = &At::Key(at, k417);
        match k417.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x418) || x418.is_null()),
                    at419,
                    "not integer or null",
                )?;
                refuse(below(x418, 1), at419, "below 1")?;
                refuse(above(x418, 604800), at419, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x418, at419)?;
            }
            "auto_resume" => {
                refuse(!(x418.is_boolean()), at419, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x418, at419)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x418)), at419, "not integer")?;
                refuse(below(x418, 0), at419, "below 0")?;
                refuse(above(x418, 604800), at419, "above 604800")?;
            }
            _ => {
                return at419.fail("unknown field");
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
    for (k420, x421) in v.as_object().into_iter().flatten() {
        let at422 = &At::Key(at, k420);
        match k420.as_str() {
            "artifact_id" => {
                check_artifact_id(x421, at422)?;
            }
            "tenant_id" => {
                check_tenant_id(x421, at422)?;
            }
            "objects" => {
                refuse(!(is_integer(x421)), at422, "not integer")?;
                refuse(below(x421, 1), at422, "below 1")?;
            }
            _ => {
                return at422.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lost_artifact_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k423, x424) in v.as_object().into_iter().flatten() {
        let at425 = &At::Key(at, k423);
        match k423.as_str() {
            "artifacts" => {
                refuse(!(x424.is_array()), at425, "not array")?;
                for (i, x426) in x424.as_array().into_iter().flatten().enumerate() {
                    let at427 = &At::Index(at425, i);
                    check_lost_artifact(x426, at427)?;
                }
            }
            "next" => {
                let matched = usize::from(check_artifact_id(x424, at425).is_ok())
                    + usize::from(x424.is_null());
                refuse(
                    matched != 1,
                    at425,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at425.fail("unknown field");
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
    for (k428, x429) in v.as_object().into_iter().flatten() {
        let at430 = &At::Key(at, k428);
        match k428.as_str() {
            "mode" => {
                check_mem_resize_mode(x429, at430)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x429)), at430, "not integer")?;
                refuse(below(x429, 1), at430, "below 1")?;
            }
            _ => {
                return at430.fail("unknown field");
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
    for (k431, x432) in v.as_object().into_iter().flatten() {
        let at433 = &At::Key(at, k431);
        match k431.as_str() {
            "document_digest" => {
                check_manifest_digest(x432, at433)?;
            }
            _ => {
                return at433.fail("unknown field");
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
    for (k434, x435) in v.as_object().into_iter().flatten() {
        let at436 = &At::Key(at, k434);
        match k434.as_str() {
            "code" => {
                refuse(!(x435.is_string()), at436, "not string")?;
                refuse(
                    !(matches!(x435.as_str(), Some("migration_failed"))),
                    at436,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x435, at436)?;
            }
            "message" => {
                refuse(!(x435.is_string()), at436, "not string")?;
            }
            "retryable" => {
                refuse(!(x435.is_boolean()), at436, "not boolean")?;
            }
            _ => {
                return at436.fail("unknown field");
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
    for (k437, x438) in v.as_object().into_iter().flatten() {
        let at439 = &At::Key(at, k437);
        match k437.as_str() {
            "caller" => {
                check_node_instance_key(x438, at439)?;
            }
            "reason" => {
                check_migration_reason(x438, at439)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x438, at439).is_ok())
                    + usize::from(x438.is_null());
                refuse(
                    matched != 1,
                    at439,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x438.is_string()), at439, "not string")?;
                refuse(
                    chars_above(x438, 4096),
                    at439,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at439.fail("unknown field");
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
    for (k440, x441) in v.as_object().into_iter().flatten() {
        let at442 = &At::Key(at, k440);
        match k440.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x441, at442)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x441, at442).is_ok()) + usize::from(x441.is_null());
                refuse(
                    matched != 1,
                    at442,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x441, at442).is_ok()) + usize::from(x441.is_null());
                refuse(
                    matched != 1,
                    at442,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x441, at442)?;
            }
            _ => {
                return at442.fail("unknown field");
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
    for (k443, x444) in v.as_object().into_iter().flatten() {
        let at445 = &At::Key(at, k443);
        match k443.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x444, at445).is_ok())
                    + usize::from(x444.is_null());
                refuse(
                    matched != 1,
                    at445,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x444, at445).is_ok())
                    + usize::from(x444.is_null());
                refuse(
                    matched != 1,
                    at445,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at445.fail("unknown field");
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
    for (k446, x447) in v.as_object().into_iter().flatten() {
        let at448 = &At::Key(at, k446);
        match k446.as_str() {
            "migration_id" => {
                check_operation_id(x447, at448)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x447, at448)?;
            }
            "status" => {
                check_operation_status(x447, at448)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x447, at448).is_ok())
                    + usize::from(x447.is_null());
                refuse(
                    matched != 1,
                    at448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x447, at448).is_ok()) + usize::from(x447.is_null());
                refuse(
                    matched != 1,
                    at448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x447, at448).is_ok()) + usize::from(x447.is_null());
                refuse(
                    matched != 1,
                    at448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x447, at448).is_ok())
                    + usize::from(x447.is_null());
                refuse(
                    matched != 1,
                    at448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x447, at448).is_ok())
                    + usize::from(x447.is_null());
                refuse(
                    matched != 1,
                    at448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x447, at448).is_ok())
                    + usize::from(x447.is_null());
                refuse(
                    matched != 1,
                    at448,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x447)), at448, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x447)), at448, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x447)), at448, "not integer")?;
            }
            _ => {
                return at448.fail("unknown field");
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
    for (k449, x450) in v.as_object().into_iter().flatten() {
        let at451 = &At::Key(at, k449);
        match k449.as_str() {
            "run_id" => {
                refuse(!(x450.is_string()), at451, "not string")?;
                refuse(!fits(&RE_4, x450), at451, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x450.is_string()), at451, "not string")?;
                refuse(!fits(&RE_4, x450), at451, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x450)), at451, "not integer")?;
                refuse(below(x450, 1), at451, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x450)), at451, "not integer")?;
                refuse(below(x450, 1), at451, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x450)), at451, "not integer")?;
                refuse(below(x450, 1), at451, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x450)), at451, "not integer")?;
                refuse(below(x450, 1), at451, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x450)), at451, "not integer")?;
                refuse(below(x450, 1), at451, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x450, at451)?;
            }
            "active_digest" => {
                check_manifest_digest(x450, at451)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x450)), at451, "not integer")?;
            }
            "failure" => {
                refuse(!(x450.is_string()), at451, "not string")?;
                refuse(
                    chars_above(x450, 4096),
                    at451,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at451.fail("unknown field");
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
    for (k452, x453) in v.as_object().into_iter().flatten() {
        let at454 = &At::Key(at, k452);
        match k452.as_str() {
            "egress_connect_v4" => {
                refuse(!(x453.is_boolean()), at454, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x453.is_boolean()), at454, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x453.is_boolean()), at454, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x453.is_array()), at454, "not array")?;
                refuse(!unique(x453), at454, "items repeat")?;
                for (i, x455) in x453.as_array().into_iter().flatten().enumerate() {
                    let at456 = &At::Index(at454, i);
                    refuse(!(x455.is_string()), at456, "not string")?;
                    refuse(
                        !(matches!(x455.as_str(), Some("ipv4" | "ipv6"))),
                        at456,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x453.is_boolean()), at454, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
                refuse(below(x453, 576), at454, "below 576")?;
                refuse(above(x453, 65535), at454, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
                refuse(below(x453, 1), at454, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x453)), at454, "not integer")?;
            }
            _ => {
                return at454.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k457, x458) in v.as_object().into_iter().flatten() {
        let at459 = &At::Key(at, k457);
        match k457.as_str() {
            "servers" => {
                refuse(!(x458.is_array()), at459, "not array")?;
                refuse(items_below(x458, 1), at459, "fewer than 1 items")?;
                refuse(items_above(x458, 3), at459, "more than 3 items")?;
                refuse(!unique(x458), at459, "items repeat")?;
                for (i, x460) in x458.as_array().into_iter().flatten().enumerate() {
                    let at461 = &At::Index(at459, i);
                    check_network_dns_server(x460, at461)?;
                }
            }
            _ => {
                return at459.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k462, x463) in v.as_object().into_iter().flatten() {
        let at464 = &At::Key(at, k462);
        match k462.as_str() {
            "address" => {
                refuse(!(x463.is_string()), at464, "not string")?;
                refuse(chars_below(x463, 2), at464, "shorter than 2 characters")?;
                refuse(chars_above(x463, 45), at464, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x463)), at464, "not integer")?;
                refuse(below(x463, 1), at464, "below 1")?;
                refuse(above(x463, 65535), at464, "above 65535")?;
            }
            _ => {
                return at464.fail("unknown field");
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
    for (k465, x466) in v.as_object().into_iter().flatten() {
        let at467 = &At::Key(at, k465);
        match k465.as_str() {
            "egress_mode" => {
                check_egress_mode(x466, at467)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x466)), at467, "not integer")?;
                refuse(below(x466, 1), at467, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x466, at467)?;
            }
            "policy" => {
                check_network_policy_selection(x466, at467)?;
            }
            "dns" => {
                check_network_dns(x466, at467)?;
            }
            _ => {
                return at467.fail("unknown field");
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
    for (k468, x469) in v.as_object().into_iter().flatten() {
        let at470 = &At::Key(at, k468);
        match k468.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x469, at470)?;
            }
            "rules" => {
                refuse(!(x469.is_array()), at470, "not array")?;
                refuse(items_below(x469, 1), at470, "fewer than 1 items")?;
                refuse(items_above(x469, 1024), at470, "more than 1024 items")?;
                for (i, x471) in x469.as_array().into_iter().flatten().enumerate() {
                    let at472 = &At::Index(at470, i);
                    check_network_policy_rule(x471, at472)?;
                }
            }
            _ => {
                return at470.fail("unknown field");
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
    for (k473, x474) in v.as_object().into_iter().flatten() {
        let at475 = &At::Key(at, k473);
        match k473.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x474)), at475, "not integer")?;
                refuse(below(x474, 0), at475, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x474, at475)?;
            }
            "restrictions" => {
                refuse(!(x474.is_array()), at475, "not array")?;
                refuse(items_above(x474, 16), at475, "more than 16 items")?;
                refuse(!unique(x474), at475, "items repeat")?;
                for (i, x476) in x474.as_array().into_iter().flatten().enumerate() {
                    let at477 = &At::Index(at475, i);
                    check_network_policy_pin(x476, at477)?;
                }
            }
            "grants" => {
                refuse(!(x474.is_array()), at475, "not array")?;
                refuse(items_above(x474, 16), at475, "more than 16 items")?;
                refuse(!unique(x474), at475, "items repeat")?;
                for (i, x478) in x474.as_array().into_iter().flatten().enumerate() {
                    let at479 = &At::Index(at475, i);
                    check_network_policy_pin(x478, at479)?;
                }
            }
            "inline_digest" => {
                refuse(!(x474.is_string()), at475, "not string")?;
                refuse(
                    !fits(&RE_3, x474),
                    at475,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at475.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k480, x481) in v.as_object().into_iter().flatten() {
        let at482 = &At::Key(at, k480);
        match k480.as_str() {
            "tenant_id" => {
                check_tenant_id(x481, at482)?;
            }
            "digest" => {
                check_manifest_digest(x481, at482)?;
            }
            _ => {
                return at482.fail("unknown field");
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
    for (k483, x484) in v.as_object().into_iter().flatten() {
        let at485 = &At::Key(at, k483);
        match k483.as_str() {
            "tenant_id" => {
                check_tenant_id(x484, at485)?;
            }
            "epoch" => {
                refuse(!(x484.is_string()), at485, "not string")?;
                refuse(!fits(&RE_4, x484), at485, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x484, at485)?;
            }
            "after" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 0), at485, "below 0")?;
            }
            "watermark" => {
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

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "allow" => {
                check_network_policy_allow(x487, at488)?;
            }
            "deny" => {
                refuse(!(x487.is_array()), at488, "not array")?;
                refuse(items_above(x487, 1024), at488, "more than 1024 items")?;
                for (i, x489) in x487.as_array().into_iter().flatten().enumerate() {
                    let at490 = &At::Index(at488, i);
                    check_network_policy_rule(x489, at490)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x487, at488)?;
            }
            _ => {
                return at488.fail("unknown field");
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
    for (k491, x492) in v.as_object().into_iter().flatten() {
        let at493 = &At::Key(at, k491);
        match k491.as_str() {
            "tenant_id" => {
                check_tenant_id(x492, at493)?;
            }
            "reference" => {
                check_network_policy_reference(x492, at493)?;
            }
            "content_digest" => {
                refuse(!(x492.is_string()), at493, "not string")?;
                refuse(
                    !fits(&RE_3, x492),
                    at493,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x492, at493)?;
            }
            "revision" => {
                refuse(!(is_integer(x492)), at493, "not integer")?;
                refuse(below(x492, 1), at493, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x492.is_string()), at493, "not string")?;
                refuse(!fits(&RE_4, x492), at493, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at493.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_missing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k494, x495) in v.as_object().into_iter().flatten() {
        let at496 = &At::Key(at, k494);
        match k494.as_str() {
            "reference" => {
                check_network_policy_reference(x495, at496)?;
            }
            "reason" => {
                check_network_policy_missing_reason(x495, at496)?;
            }
            _ => {
                return at496.fail("unknown field");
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
    for (k497, x498) in v.as_object().into_iter().flatten() {
        let at499 = &At::Key(at, k497);
        match k497.as_str() {
            "reference" => {
                check_network_policy_reference(x498, at499)?;
            }
            "content_digest" => {
                refuse(!(x498.is_string()), at499, "not string")?;
                refuse(
                    !fits(&RE_3, x498),
                    at499,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at499.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k500, x501) in v.as_object().into_iter().flatten() {
        let at502 = &At::Key(at, k500);
        match k500.as_str() {
            "first" => {
                refuse(!(is_integer(x501)), at502, "not integer")?;
                refuse(below(x501, 1), at502, "below 1")?;
                refuse(above(x501, 65535), at502, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x501)), at502, "not integer")?;
                refuse(below(x501, 1), at502, "below 1")?;
                refuse(above(x501, 65535), at502, "above 65535")?;
            }
            _ => {
                return at502.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k503, x504) in v.as_object().into_iter().flatten() {
        let at505 = &At::Key(at, k503);
        match k503.as_str() {
            "metadata" => {
                check_network_policy_metadata(x504, at505)?;
            }
            "document" => {
                check_network_policy_document(x504, at505)?;
            }
            _ => {
                return at505.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k506, x507) in v.as_object().into_iter().flatten() {
        let at508 = &At::Key(at, k506);
        match k506.as_str() {
            "policy_id" => {
                check_network_policy_id(x507, at508)?;
            }
            "version" => {
                check_network_policy_version(x507, at508)?;
            }
            _ => {
                return at508.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k509, x510) in v.as_object().into_iter().flatten() {
        let at511 = &At::Key(at, k509);
        match k509.as_str() {
            "domains" => {
                refuse(!(x510.is_array()), at511, "not array")?;
                refuse(items_below(x510, 1), at511, "fewer than 1 items")?;
                refuse(items_above(x510, 16384), at511, "more than 16384 items")?;
                for (i, x512) in x510.as_array().into_iter().flatten().enumerate() {
                    let at513 = &At::Index(at511, i);
                    refuse(!(x512.is_string()), at513, "not string")?;
                    refuse(chars_below(x512, 1), at513, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x512, 1024),
                        at513,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x510.is_array()), at511, "not array")?;
                refuse(items_below(x510, 1), at511, "fewer than 1 items")?;
                refuse(items_above(x510, 16384), at511, "more than 16384 items")?;
                for (i, x514) in x510.as_array().into_iter().flatten().enumerate() {
                    let at515 = &At::Index(at511, i);
                    refuse(!(x514.is_string()), at515, "not string")?;
                    refuse(chars_below(x514, 1), at515, "shorter than 1 characters")?;
                    refuse(chars_above(x514, 64), at515, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x510, at511)?;
            }
            "ports" => {
                refuse(!(x510.is_array()), at511, "not array")?;
                refuse(items_below(x510, 1), at511, "fewer than 1 items")?;
                refuse(items_above(x510, 1024), at511, "more than 1024 items")?;
                for (i, x516) in x510.as_array().into_iter().flatten().enumerate() {
                    let at517 = &At::Index(at511, i);
                    check_network_policy_port_range(x516, at517)?;
                }
            }
            _ => {
                return at511.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k518, x519) in v.as_object().into_iter().flatten() {
        let at520 = &At::Key(at, k518);
        match k518.as_str() {
            "restrictions" => {
                refuse(!(x519.is_array()), at520, "not array")?;
                refuse(items_above(x519, 16), at520, "more than 16 items")?;
                refuse(!unique(x519), at520, "items repeat")?;
                for (i, x521) in x519.as_array().into_iter().flatten().enumerate() {
                    let at522 = &At::Index(at520, i);
                    check_network_policy_reference(x521, at522)?;
                }
            }
            "grants" => {
                refuse(!(x519.is_array()), at520, "not array")?;
                refuse(items_above(x519, 16), at520, "more than 16 items")?;
                refuse(!unique(x519), at520, "items repeat")?;
                for (i, x523) in x519.as_array().into_iter().flatten().enumerate() {
                    let at524 = &At::Index(at520, i);
                    check_network_policy_reference(x523, at524)?;
                }
            }
            "inline" => {
                check_network_policy_document(x519, at520)?;
            }
            _ => {
                return at520.fail("unknown field");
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
    for (k525, x526) in v.as_object().into_iter().flatten() {
        let at527 = &At::Key(at, k525);
        match k525.as_str() {
            "tenant_id" => {
                check_tenant_id(x526, at527)?;
            }
            "cursor" => {
                check_network_policy_cursor(x526, at527)?;
            }
            "limit" => {
                refuse(!(is_integer(x526)), at527, "not integer")?;
                refuse(below(x526, 1), at527, "below 1")?;
                refuse(above(x526, 128), at527, "above 128")?;
            }
            "required" => {
                refuse(!(x526.is_array()), at527, "not array")?;
                refuse(items_above(x526, 16), at527, "more than 16 items")?;
                for (i, x528) in x526.as_array().into_iter().flatten().enumerate() {
                    let at529 = &At::Index(at527, i);
                    check_network_policy_reference(x528, at529)?;
                }
            }
            _ => {
                return at527.fail("unknown field");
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
    for (k530, x531) in v.as_object().into_iter().flatten() {
        let at532 = &At::Key(at, k530);
        match k530.as_str() {
            "cursor" => {
                check_network_policy_cursor(x531, at532)?;
            }
            "has_more" => {
                refuse(!(x531.is_boolean()), at532, "not boolean")?;
            }
            "reset" => {
                refuse(!(x531.is_boolean()), at532, "not boolean")?;
            }
            "changes" => {
                refuse(!(x531.is_array()), at532, "not array")?;
                refuse(items_above(x531, 128), at532, "more than 128 items")?;
                for (i, x533) in x531.as_array().into_iter().flatten().enumerate() {
                    let at534 = &At::Index(at532, i);
                    check_network_policy_metadata(x533, at534)?;
                }
            }
            "required" => {
                refuse(!(x531.is_array()), at532, "not array")?;
                refuse(items_above(x531, 16), at532, "more than 16 items")?;
                for (i, x535) in x531.as_array().into_iter().flatten().enumerate() {
                    let at536 = &At::Index(at532, i);
                    check_network_policy_record(x535, at536)?;
                }
            }
            "missing" => {
                refuse(!(x531.is_array()), at532, "not array")?;
                refuse(items_above(x531, 16), at532, "more than 16 items")?;
                for (i, x537) in x531.as_array().into_iter().flatten().enumerate() {
                    let at538 = &At::Index(at532, i);
                    check_network_policy_missing(x537, at538)?;
                }
            }
            _ => {
                return at532.fail("unknown field");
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
    for (k539, x540) in v.as_object().into_iter().flatten() {
        let at541 = &At::Key(at, k539);
        match k539.as_str() {
            "instance" => {
                check_node_instance_key(x540, at541)?;
            }
            "probe" => {
                check_node_probe(x540, at541)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x540)), at541, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x540.is_string()), at541, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x540)), at541, "not integer")?;
                refuse(below(x540, 1), at541, "below 1")?;
            }
            _ => {
                return at541.fail("unknown field");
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
    for (k542, x543) in v.as_object().into_iter().flatten() {
        let at544 = &At::Key(at, k542);
        match k542.as_str() {
            "migration_id" => {
                check_operation_id(x543, at544)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x543, at544)?;
            }
            "tenancy" => {
                check_tenancy(x543, at544)?;
            }
            "held" => {
                check_held_artifact_descriptor(x543, at544)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x543)), at544, "not integer")?;
                refuse(below(x543, 0), at544, "below 0")?;
            }
            _ => {
                return at544.fail("unknown field");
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
    for (k545, x546) in v.as_object().into_iter().flatten() {
        let at547 = &At::Key(at, k545);
        match k545.as_str() {
            "artifact_id" => {
                check_artifact_id(x546, at547)?;
            }
            "already_held" => {
                refuse(!(x546.is_boolean()), at547, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x546)), at547, "not integer")?;
                refuse(below(x546, 0), at547, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x546)), at547, "not integer")?;
                refuse(below(x546, 0), at547, "below 0")?;
            }
            _ => {
                return at547.fail("unknown field");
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
    for (k548, x549) in v.as_object().into_iter().flatten() {
        let at550 = &At::Key(at, k548);
        match k548.as_str() {
            "migration_id" => {
                check_operation_id(x549, at550)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x549, at550)?;
            }
            "memory_chain" => {
                check_blob_digest(x549, at550)?;
            }
            "holders" => {
                refuse(!(x549.is_array()), at550, "not array")?;
                refuse(items_below(x549, 1), at550, "fewer than 1 items")?;
                refuse(items_above(x549, 16), at550, "more than 16 items")?;
                for (i, x551) in x549.as_array().into_iter().flatten().enumerate() {
                    let at552 = &At::Index(at550, i);
                    check_peer_holder(x551, at552)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x549)), at550, "not integer")?;
                refuse(below(x549, 0), at550, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x549, at550)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x549, at550)?;
            }
            _ => {
                return at550.fail("unknown field");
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
    for (k553, x554) in v.as_object().into_iter().flatten() {
        let at555 = &At::Key(at, k553);
        match k553.as_str() {
            "objects" => {
                refuse(!(is_integer(x554)), at555, "not integer")?;
                refuse(below(x554, 0), at555, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x554)), at555, "not integer")?;
                refuse(below(x554, 0), at555, "below 0")?;
            }
            "fetched_bytes" => {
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

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k556, x557) in v.as_object().into_iter().flatten() {
        let at558 = &At::Key(at, k556);
        match k556.as_str() {
            "tenant_id" => {
                check_tenant_id(x557, at558)?;
            }
            _ => {
                return at558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k559, x560) in v.as_object().into_iter().flatten() {
        let at561 = &At::Key(at, k559);
        match k559.as_str() {
            "artifact_id" => {
                check_artifact_id(x560, at561)?;
            }
            "dropped" => {
                refuse(!(x560.is_boolean()), at561, "not boolean")?;
            }
            _ => {
                return at561.fail("unknown field");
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
    for (k562, x563) in v.as_object().into_iter().flatten() {
        let at564 = &At::Key(at, k562);
        match k562.as_str() {
            "kind" => {
                refuse(!(x563.is_string()), at564, "not string")?;
                refuse(
                    !(matches!(x563.as_str(), Some("boot_configured"))),
                    at564,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x563.is_string()), at564, "not string")?;
                refuse(chars_below(x563, 1), at564, "shorter than 1 characters")?;
                refuse(chars_above(x563, 256), at564, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x563, at564)?;
            }
            "mounts" => {
                refuse(!(x563.is_array()), at564, "not array")?;
                refuse(items_above(x563, 64), at564, "more than 64 items")?;
                for (i, x565) in x563.as_array().into_iter().flatten().enumerate() {
                    let at566 = &At::Index(at564, i);
                    check_node_mount_declaration(x565, at566)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x563, at564)?;
            }
            "toolkit_mounts" => {
                refuse(!(x563.is_array()), at564, "not array")?;
                refuse(items_above(x563, 8), at564, "more than 8 items")?;
                for (i, x567) in x563.as_array().into_iter().flatten().enumerate() {
                    let at568 = &At::Index(at564, i);
                    check_node_toolkit_mount(x567, at568)?;
                }
            }
            "export_path" => {
                refuse(!(x563.is_string()), at564, "not string")?;
                refuse(chars_below(x563, 2), at564, "shorter than 2 characters")?;
                refuse(
                    chars_above(x563, 4096),
                    at564,
                    "longer than 4096 characters",
                )?;
            }
            "disk_versions" => {
                check_node_disk_versions(x563, at564)?;
            }
            "warm" => {
                check_node_warm_spec(x563, at564)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x563)), at564, "not integer")?;
                refuse(below(x563, 1), at564, "below 1")?;
                refuse(above(x563, 32), at564, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x563, at564)?;
            }
            _ => {
                return at564.fail("unknown field");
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
    for (k569, x570) in v.as_object().into_iter().flatten() {
        let at571 = &At::Key(at, k569);
        match k569.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x570)), at571, "not integer")?;
                refuse(below(x570, 0), at571, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x570)), at571, "not integer")?;
                refuse(below(x570, 0), at571, "below 0")?;
            }
            _ => {
                return at571.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k572, x573) in v.as_object().into_iter().flatten() {
        let at574 = &At::Key(at, k572);
        match k572.as_str() {
            "kind" => {
                refuse(!(x573.is_string()), at574, "not string")?;
                refuse(
                    !(matches!(x573.as_str(), Some("boot_registered"))),
                    at574,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x573, at574)?;
            }
            "application" => {
                check_template_start(x573, at574)?;
            }
            "mounts" => {
                refuse(!(x573.is_array()), at574, "not array")?;
                refuse(items_above(x573, 64), at574, "more than 64 items")?;
                for (i, x575) in x573.as_array().into_iter().flatten().enumerate() {
                    let at576 = &At::Index(at574, i);
                    check_node_mount_declaration(x575, at576)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x573, at574)?;
            }
            "toolkit_mounts" => {
                refuse(!(x573.is_array()), at574, "not array")?;
                refuse(items_above(x573, 8), at574, "more than 8 items")?;
                for (i, x577) in x573.as_array().into_iter().flatten().enumerate() {
                    let at578 = &At::Index(at574, i);
                    check_node_toolkit_mount(x577, at578)?;
                }
            }
            "export_path" => {
                refuse(!(x573.is_string()), at574, "not string")?;
                refuse(chars_below(x573, 2), at574, "shorter than 2 characters")?;
                refuse(
                    chars_above(x573, 4096),
                    at574,
                    "longer than 4096 characters",
                )?;
            }
            "disk_versions" => {
                check_node_disk_versions(x573, at574)?;
            }
            "warm" => {
                check_node_warm_spec(x573, at574)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x573)), at574, "not integer")?;
                refuse(below(x573, 1), at574, "below 1")?;
                refuse(above(x573, 32), at574, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x573, at574)?;
            }
            _ => {
                return at574.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k579, x580) in v.as_object().into_iter().flatten() {
        let at581 = &At::Key(at, k579);
        match k579.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x580, at581)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x580, at581).is_ok())
                    + usize::from(x580.is_null());
                refuse(
                    matched != 1,
                    at581,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at581.fail("unknown field");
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
    for (k582, x583) in v.as_object().into_iter().flatten() {
        let at584 = &At::Key(at, k582);
        match k582.as_str() {
            "instance_uid" => {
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

fn check_node_checkpoint_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "snapshot"), at, "missing field snapshot")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "parent"), at, "missing field parent")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k585, x586) in v.as_object().into_iter().flatten() {
        let at587 = &At::Key(at, k585);
        match k585.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x586, at587)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x586, at587).is_ok())
                    + usize::from(x586.is_null());
                refuse(
                    matched != 1,
                    at587,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x586, at587)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x586, at587).is_ok())
                    + usize::from(x586.is_null());
                refuse(
                    matched != 1,
                    at587,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x586, at587)?;
            }
            _ => {
                return at587.fail("unknown field");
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
    for (k588, x589) in v.as_object().into_iter().flatten() {
        let at590 = &At::Key(at, k588);
        match k588.as_str() {
            "restore_format" => {
                check_restore_format(x589, at590)?;
            }
            "cpu_template" => {
                refuse(!(x589.is_string()), at590, "not string")?;
                refuse(chars_below(x589, 1), at590, "shorter than 1 characters")?;
            }
            _ => {
                return at590.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k591, x592) in v.as_object().into_iter().flatten() {
        let at593 = &At::Key(at, k591);
        match k591.as_str() {
            "mode" => {
                check_condemnation_mode(x592, at593)?;
            }
            "candidates" => {
                refuse(!(x592.is_array()), at593, "not array")?;
                refuse(items_above(x592, 50000), at593, "more than 50000 items")?;
                for (i, x594) in x592.as_array().into_iter().flatten().enumerate() {
                    let at595 = &At::Index(at593, i);
                    check_condemned_object(x594, at595)?;
                }
            }
            _ => {
                return at593.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k596, x597) in v.as_object().into_iter().flatten() {
        let at598 = &At::Key(at, k596);
        match k596.as_str() {
            "instance" => {
                check_node_instance_key(x597, at598)?;
            }
            "claimed" => {
                refuse(!(x597.is_array()), at598, "not array")?;
                refuse(!unique(x597), at598, "items repeat")?;
                for (i, x599) in x597.as_array().into_iter().flatten().enumerate() {
                    let at600 = &At::Index(at598, i);
                    check_origin_object_key(x599, at600)?;
                }
            }
            _ => {
                return at598.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k601, x602) in v.as_object().into_iter().flatten() {
        let at603 = &At::Key(at, k601);
        match k601.as_str() {
            "instance" => {
                check_node_instance_key(x602, at603)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x602)), at603, "not integer")?;
            }
            _ => {
                return at603.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k604, x605) in v.as_object().into_iter().flatten() {
        let at606 = &At::Key(at, k604);
        match k604.as_str() {
            "instances" => {
                refuse(!(x605.is_array()), at606, "not array")?;
                refuse(items_above(x605, 1024), at606, "more than 1024 items")?;
                for (i, x607) in x605.as_array().into_iter().flatten().enumerate() {
                    let at608 = &At::Index(at606, i);
                    check_node_instance_key(x607, at608)?;
                }
            }
            _ => {
                return at606.fail("unknown field");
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
    for (k609, x610) in v.as_object().into_iter().flatten() {
        let at611 = &At::Key(at, k609);
        match k609.as_str() {
            "instance" => {
                check_node_instance_key(x610, at611)?;
            }
            "admitted" => {
                refuse(!(x610.is_boolean()), at611, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x610)), at611, "not integer")?;
            }
            _ => {
                return at611.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k612, x613) in v.as_object().into_iter().flatten() {
        let at614 = &At::Key(at, k612);
        match k612.as_str() {
            "contacts" => {
                refuse(!(x613.is_array()), at614, "not array")?;
                for (i, x615) in x613.as_array().into_iter().flatten().enumerate() {
                    let at616 = &At::Index(at614, i);
                    check_node_contact_state(x615, at616)?;
                }
            }
            _ => {
                return at614.fail("unknown field");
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
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "cell_id" => {
                refuse(!(x618.is_string()), at619, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
                refuse(below(x618, 1), at619, "below 1")?;
            }
            "contacts" => {
                refuse(!(x618.is_array()), at619, "not array")?;
                refuse(items_above(x618, 1024), at619, "more than 1024 items")?;
                for (i, x620) in x618.as_array().into_iter().flatten().enumerate() {
                    let at621 = &At::Index(at619, i);
                    check_node_contact(x620, at621)?;
                }
            }
            _ => {
                return at619.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k622, x623) in v.as_object().into_iter().flatten() {
        let at624 = &At::Key(at, k622);
        match k622.as_str() {
            "not_admitted" => {
                refuse(!(x623.is_array()), at624, "not array")?;
                for (i, x625) in x623.as_array().into_iter().flatten().enumerate() {
                    let at626 = &At::Index(at624, i);
                    check_node_instance_key(x625, at626)?;
                }
            }
            _ => {
                return at624.fail("unknown field");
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
    for (k627, x628) in v.as_object().into_iter().flatten() {
        let at629 = &At::Key(at, k627);
        match k627.as_str() {
            "vendor" => {
                refuse(!(x628.is_string()), at629, "not string")?;
            }
            "family" => {
                refuse(!(x628.is_string()), at629, "not string")?;
            }
            "model" => {
                refuse(!(x628.is_string()), at629, "not string")?;
            }
            "meltdown" => {
                refuse(!(x628.is_string()), at629, "not string")?;
                refuse(chars_below(x628, 1), at629, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x628.is_string()), at629, "not string")?;
                refuse(chars_below(x628, 1), at629, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x628.is_array()), at629, "not array")?;
                refuse(items_above(x628, 32), at629, "more than 32 items")?;
                refuse(!unique(x628), at629, "items repeat")?;
                for (i, x630) in x628.as_array().into_iter().flatten().enumerate() {
                    let at631 = &At::Index(at629, i);
                    refuse(!(x630.is_string()), at631, "not string")?;
                    refuse(chars_below(x630, 1), at631, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at629.fail("unknown field");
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
    for (k632, x633) in v.as_object().into_iter().flatten() {
        let at634 = &At::Key(at, k632);
        match k632.as_str() {
            "request_id" => {
                refuse(!(x633.is_string()), at634, "not string")?;
                refuse(!fits(&RE_4, x633), at634, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x633, at634)?;
            }
            "resources" => {
                check_resource_request(x633, at634)?;
            }
            "workload" => {
                check_node_workload(x633, at634)?;
            }
            "not_after" => {
                refuse(!(is_integer(x633)), at634, "not integer")?;
                refuse(below(x633, 0), at634, "below 0")?;
            }
            _ => {
                return at634.fail("unknown field");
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
    for (k635, x636) in v.as_object().into_iter().flatten() {
        let at637 = &At::Key(at, k635);
        match k635.as_str() {
            "outcome" => {
                check_node_create_outcome(x636, at637)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x636, at637).is_ok())
                    + usize::from(x636.is_null());
                refuse(
                    matched != 1,
                    at637,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x636, at637).is_ok())
                    + usize::from(x636.is_null());
                refuse(
                    matched != 1,
                    at637,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x636, at637).is_ok())
                    + usize::from(x636.is_null());
                refuse(
                    matched != 1,
                    at637,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x636, at637).is_ok())
                    + usize::from(x636.is_null());
                refuse(
                    matched != 1,
                    at637,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x636, at637).is_ok())
                    + usize::from(x636.is_null());
                refuse(
                    matched != 1,
                    at637,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at637.fail("unknown field");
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
    for (k638, x639) in v.as_object().into_iter().flatten() {
        let at640 = &At::Key(at, k638);
        match k638.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x639)), at640, "not integer")?;
                refuse(below(x639, 0), at640, "below 0")?;
            }
            _ => {
                return at640.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k641, x642) in v.as_object().into_iter().flatten() {
        let at643 = &At::Key(at, k641);
        match k641.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x642, at643)?;
            }
            _ => {
                return at643.fail("unknown field");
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
    for (k644, x645) in v.as_object().into_iter().flatten() {
        let at646 = &At::Key(at, k644);
        match k644.as_str() {
            "instance_uid" => {
                refuse(!(x645.is_string()), at646, "not string")?;
                refuse(!fits(&RE_4, x645), at646, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x645, at646)?;
            }
            "execution_id" => {
                check_execution_id(x645, at646)?;
            }
            _ => {
                return at646.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_amend_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "amend"), at, "missing field amend")?;
    for (k647, x648) in v.as_object().into_iter().flatten() {
        let at649 = &At::Key(at, k647);
        match k647.as_str() {
            "mutation" => {
                check_node_mutation_request(x648, at649)?;
            }
            "amend" => {
                check_disk_version_amend(x648, at649)?;
            }
            _ => {
                return at649.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_delete_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k650, x651) in v.as_object().into_iter().flatten() {
        let at652 = &At::Key(at, k650);
        match k650.as_str() {
            "mutation" => {
                check_node_mutation_request(x651, at652)?;
            }
            _ => {
                return at652.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_rules_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "rules"), at, "missing field rules")?;
    for (k653, x654) in v.as_object().into_iter().flatten() {
        let at655 = &At::Key(at, k653);
        match k653.as_str() {
            "mutation" => {
                check_node_mutation_request(x654, at655)?;
            }
            "rules" => {
                check_disk_version_rules(x654, at655)?;
            }
            "bound_bytes" => {
                refuse(!(is_integer(x654)), at655, "not integer")?;
                refuse(below(x654, 0), at655, "below 0")?;
            }
            _ => {
                return at655.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_take_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "take"), at, "missing field take")?;
    for (k656, x657) in v.as_object().into_iter().flatten() {
        let at658 = &At::Key(at, k656);
        match k656.as_str() {
            "mutation" => {
                check_node_mutation_request(x657, at658)?;
            }
            "take" => {
                check_disk_version_take(x657, at658)?;
            }
            _ => {
                return at658.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_versions(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k659, x660) in v.as_object().into_iter().flatten() {
        let at661 = &At::Key(at, k659);
        match k659.as_str() {
            "root" => {
                refuse(!(x660.is_boolean()), at661, "not boolean")?;
            }
            "root_from_version" => {
                check_disk_version_id(x660, at661)?;
            }
            "rules" => {
                check_disk_version_rules(x660, at661)?;
            }
            _ => {
                return at661.fail("unknown field");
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
    for (k662, x663) in v.as_object().into_iter().flatten() {
        let at664 = &At::Key(at, k662);
        match k662.as_str() {
            "egress_mode" => {
                check_egress_mode(x663, at664)?;
            }
            "policy_digest" => {
                refuse(!(x663.is_string()), at664, "not string")?;
                refuse(
                    !fits(&RE_3, x663),
                    at664,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x663.is_array()), at664, "not array")?;
                refuse(!unique(x663), at664, "items repeat")?;
                for (i, x665) in x663.as_array().into_iter().flatten().enumerate() {
                    let at666 = &At::Index(at664, i);
                    check_node_network_requirement(x665, at666)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
                refuse(below(x663, 1), at664, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x663, at664)?;
            }
            "policy" => {
                check_network_policy_binding(x663, at664)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
                refuse(below(x663, 1), at664, "below 1")?;
            }
            "dns" => {
                check_network_dns(x663, at664)?;
            }
            _ => {
                return at664.fail("unknown field");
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
    for (k667, x668) in v.as_object().into_iter().flatten() {
        let at669 = &At::Key(at, k667);
        match k667.as_str() {
            "toolkit" => {
                check_artifact_id(x668, at669)?;
            }
            "name" => {
                refuse(!(x668.is_string()), at669, "not string")?;
                refuse(
                    !fits(&RE_11, x668),
                    at669,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x668, at669)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x668)), at669, "not integer")?;
                refuse(below(x668, 1), at669, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x668)), at669, "not integer")?;
                refuse(below(x668, 0), at669, "below 0")?;
                refuse(above(x668, 23), at669, "above 23")?;
            }
            "copy" => {
                refuse(!(x668.is_string()), at669, "not string")?;
                refuse(!fits(&RE_4, x668), at669, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at669.fail("unknown field");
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
    for (k670, x671) in v.as_object().into_iter().flatten() {
        let at672 = &At::Key(at, k670);
        match k670.as_str() {
            "tenant_id" => {
                check_tenant_id(x671, at672)?;
            }
            "toolkit" => {
                check_artifact_id(x671, at672)?;
            }
            "name" => {
                refuse(!(x671.is_string()), at672, "not string")?;
                refuse(
                    !fits(&RE_11, x671),
                    at672,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x671, at672)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x671)), at672, "not integer")?;
                refuse(below(x671, 1), at672, "below 1")?;
            }
            "copy" => {
                refuse(!(x671.is_string()), at672, "not string")?;
                refuse(!fits(&RE_4, x671), at672, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at672.fail("unknown field");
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
    for (k673, x674) in v.as_object().into_iter().flatten() {
        let at675 = &At::Key(at, k673);
        match k673.as_str() {
            "mutation" => {
                check_node_mutation_request(x674, at675)?;
            }
            "artifact_id" => {
                check_artifact_id(x674, at675)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x674)), at675, "not integer")?;
                refuse(below(x674, 0), at675, "below 0")?;
                refuse(above(x674, 16), at675, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x674, at675)?;
            }
            "memory_compression" => {
                check_memory_compression(x674, at675)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x674)), at675, "not integer")?;
                refuse(below(x674, 100), at675, "below 100")?;
                refuse(above(x674, 600000), at675, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x674.is_boolean()), at675, "not boolean")?;
            }
            _ => {
                return at675.fail("unknown field");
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
    for (k676, x677) in v.as_object().into_iter().flatten() {
        let at678 = &At::Key(at, k676);
        match k676.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x677, at678)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x677, at678)?;
            }
            "execution_id" => {
                check_execution_id(x677, at678)?;
            }
            "continuation" => {
                check_parent_continuation(x677, at678)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x677, at678)?;
            }
            _ => {
                return at678.fail("unknown field");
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
    for (k679, x680) in v.as_object().into_iter().flatten() {
        let at681 = &At::Key(at, k679);
        match k679.as_str() {
            "instance" => {
                check_node_instance_key(x680, at681)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x680, at681).is_ok())
                    + usize::from(x680.is_null());
                refuse(
                    matched != 1,
                    at681,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at681.fail("unknown field");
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
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "migration_id" => {
                check_operation_id(x683, at684)?;
            }
            "template_ref" => {
                refuse(!(x683.is_string()), at684, "not string")?;
                refuse(chars_below(x683, 1), at684, "shorter than 1 characters")?;
                refuse(chars_above(x683, 256), at684, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x683, at684)?;
            }
            "egress_mode" => {
                check_egress_mode(x683, at684)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x683)), at684, "not integer")?;
                refuse(below(x683, 1), at684, "below 1")?;
                refuse(above(x683, 86400), at684, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x683.is_object()), at684, "not object")?;
                for (k685, x686) in x683.as_object().into_iter().flatten() {
                    let at687 = &At::Key(at684, k685);
                    refuse(!(is_integer(x686)), at687, "not integer")?;
                    refuse(below(x686, 1), at687, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x683.is_array()), at684, "not array")?;
                refuse(items_above(x683, 24), at684, "more than 24 items")?;
                for (i, x688) in x683.as_array().into_iter().flatten().enumerate() {
                    let at689 = &At::Index(at684, i);
                    check_pushed_toolkit(x688, at689)?;
                }
            }
            _ => {
                return at684.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k690, x691) in v.as_object().into_iter().flatten() {
        let at692 = &At::Key(at, k690);
        match k690.as_str() {
            "migration_id" => {
                check_operation_id(x691, at692)?;
            }
            "held_before" => {
                refuse(!(x691.is_boolean()), at692, "not boolean")?;
            }
            _ => {
                return at692.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k693, x694) in v.as_object().into_iter().flatten() {
        let at695 = &At::Key(at, k693);
        match k693.as_str() {
            "migration_id" => {
                check_operation_id(x694, at695)?;
            }
            _ => {
                return at695.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k696, x697) in v.as_object().into_iter().flatten() {
        let at698 = &At::Key(at, k696);
        match k696.as_str() {
            "released" => {
                refuse(!(x697.is_boolean()), at698, "not boolean")?;
            }
            _ => {
                return at698.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k699, x700) in v.as_object().into_iter().flatten() {
        let at701 = &At::Key(at, k699);
        match k699.as_str() {
            "node_id" => {
                check_node_id(x700, at701)?;
            }
            "instance_uid" => {
                check_instance_uid(x700, at701)?;
            }
            _ => {
                return at701.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kept_versions(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "data_disk"), at, "missing field data_disk")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    for (k702, x703) in v.as_object().into_iter().flatten() {
        let at704 = &At::Key(at, k702);
        match k702.as_str() {
            "data_disk" => {
                refuse(!(x703.is_boolean()), at704, "not boolean")?;
            }
            "root" => {
                refuse(!(x703.is_boolean()), at704, "not boolean")?;
            }
            _ => {
                return at704.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k705, x706) in v.as_object().into_iter().flatten() {
        let at707 = &At::Key(at, k705);
        match k705.as_str() {
            "mutation" => {
                check_node_mutation_request(x706, at707)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x706, at707).is_ok())
                    + usize::from(x706.is_null());
                refuse(
                    matched != 1,
                    at707,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at707.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k708, x709) in v.as_object().into_iter().flatten() {
        let at710 = &At::Key(at, k708);
        match k708.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x709, at710)?;
            }
            "capture" => {
                check_node_live_fs_capture(x709, at710)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x709)), at710, "not integer")?;
                refuse(below(x709, 1), at710, "below 1")?;
                refuse(above(x709, 600000), at710, "above 600000")?;
            }
            _ => {
                return at710.fail("unknown field");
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
    for (k711, x712) in v.as_object().into_iter().flatten() {
        let at713 = &At::Key(at, k711);
        match k711.as_str() {
            "request_id" => {
                refuse(!(x712.is_string()), at713, "not string")?;
                refuse(!fits(&RE_4, x712), at713, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x712, at713)?;
            }
            "operation_id" => {
                check_operation_id(x712, at713)?;
            }
            "operation_digest" => {
                check_manifest_digest(x712, at713)?;
            }
            "slot" => {
                refuse(!(is_integer(x712)), at713, "not integer")?;
                refuse(below(x712, 0), at713, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x712, at713)?;
            }
            "tenant_id" => {
                check_tenant_id(x712, at713)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x712, at713)?;
            }
            "virt" => {
                check_tenant_virt(x712, at713)?;
            }
            "resources" => {
                check_resource_request(x712, at713)?;
            }
            "class" => {
                check_sandbox_class(x712, at713)?;
            }
            "limits" => {
                check_sandbox_limits(x712, at713)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x712, at713)?;
            }
            "network" => {
                check_node_network_input(x712, at713)?;
            }
            "labels" => {
                refuse(!(x712.is_object()), at713, "not object")?;
                for (k714, x715) in x712.as_object().into_iter().flatten() {
                    let at716 = &At::Key(at713, k714);
                    refuse(!(x715.is_string()), at716, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x712, at713)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x712, at713)?;
            }
            "archive_target" => {
                check_archive_target(x712, at713)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x712)), at713, "not integer")?;
                refuse(below(x712, 0), at713, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x712, at713)?;
            }
            _ => {
                return at713.fail("unknown field");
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
    for (k717, x718) in v.as_object().into_iter().flatten() {
        let at719 = &At::Key(at, k717);
        match k717.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x718, at719)?;
            }
            "slot" => {
                refuse(!(is_integer(x718)), at719, "not integer")?;
                refuse(below(x718, 0), at719, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x718, at719).is_ok())
                    + usize::from(x718.is_null());
                refuse(
                    matched != 1,
                    at719,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x718, at719).is_ok())
                    + usize::from(x718.is_null());
                refuse(
                    matched != 1,
                    at719,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at719.fail("unknown field");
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
    for (k720, x721) in v.as_object().into_iter().flatten() {
        let at722 = &At::Key(at, k720);
        match k720.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x721, at722)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x721)), at722, "not integer")?;
                refuse(below(x721, 2), at722, "below 2")?;
                refuse(above(x721, 1048576), at722, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x721.is_boolean()), at722, "not boolean")?;
            }
            _ => {
                return at722.fail("unknown field");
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
    for (k723, x724) in v.as_object().into_iter().flatten() {
        let at725 = &At::Key(at, k723);
        match k723.as_str() {
            "name" => {
                refuse(!(x724.is_string()), at725, "not string")?;
                refuse(chars_above(x724, 32), at725, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x724),
                    at725,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x724.is_string()), at725, "not string")?;
                refuse(chars_below(x724, 2), at725, "shorter than 2 characters")?;
                refuse(
                    chars_above(x724, 4096),
                    at725,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x724, at725)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x724, at725)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x724, at725)?;
            }
            "cache" => {
                refuse(!(x724.is_boolean()), at725, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x724)), at725, "not integer")?;
                refuse(below(x724, 1), at725, "below 1")?;
                refuse(above(x724, 3600), at725, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x724, at725)?;
            }
            _ => {
                return at725.fail("unknown field");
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
    for (k726, x727) in v.as_object().into_iter().flatten() {
        let at728 = &At::Key(at, k726);
        match k726.as_str() {
            "dax" => {
                check_node_mount_dax(x727, at728)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x727, at728)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x727)), at728, "not integer")?;
                refuse(below(x727, 1), at728, "below 1")?;
                refuse(above(x727, 64), at728, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x727)), at728, "not integer")?;
                refuse(below(x727, 1), at728, "below 1")?;
                refuse(above(x727, 32768), at728, "above 32768")?;
            }
            _ => {
                return at728.fail("unknown field");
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
    for (k729, x730) in v.as_object().into_iter().flatten() {
        let at731 = &At::Key(at, k729);
        match k729.as_str() {
            "kind" => {
                check_node_mount_source_kind(x730, at731)?;
            }
            "path" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(chars_below(x730, 1), at731, "shorter than 1 characters")?;
                refuse(
                    chars_above(x730, 4096),
                    at731,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(chars_below(x730, 1), at731, "shorter than 1 characters")?;
                refuse(chars_above(x730, 107), at731, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(chars_below(x730, 1), at731, "shorter than 1 characters")?;
                refuse(chars_above(x730, 512), at731, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(chars_above(x730, 64), at731, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x730),
                    at731,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(chars_below(x730, 1), at731, "shorter than 1 characters")?;
                refuse(chars_above(x730, 256), at731, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x730.is_object()), at731, "not object")?;
                for (k732, x733) in x730.as_object().into_iter().flatten() {
                    let at734 = &At::Key(at731, k732);
                    refuse(!(x733.is_string()), at734, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x730)), at731, "not integer")?;
                refuse(below(x730, 1), at731, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x730, at731)?;
            }
            "owner" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(
                    !fits(&RE_15, x730),
                    at731,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x730)), at731, "not integer")?;
                refuse(below(x730, 0), at731, "below 0")?;
                refuse(above(x730, 4095), at731, "above 4095")?;
            }
            "keeps_versions" => {
                refuse(!(x730.is_boolean()), at731, "not boolean")?;
            }
            "from_version" => {
                check_disk_version_id(x730, at731)?;
            }
            "access" => {
                check_node_mount_access(x730, at731)?;
            }
            "subpath" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(chars_below(x730, 1), at731, "shorter than 1 characters")?;
                refuse(chars_above(x730, 512), at731, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x730.is_string()), at731, "not string")?;
                refuse(
                    !fits(&RE_10, x730),
                    at731,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at731.fail("unknown field");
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
    for (k735, x736) in v.as_object().into_iter().flatten() {
        let at737 = &At::Key(at, k735);
        match k735.as_str() {
            "request_id" => {
                refuse(!(x736.is_string()), at737, "not string")?;
                refuse(!fits(&RE_4, x736), at737, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x736, at737)?;
            }
            "operation_digest" => {
                check_manifest_digest(x736, at737)?;
            }
            "tenant_id" => {
                check_tenant_id(x736, at737)?;
            }
            _ => {
                return at737.fail("unknown field");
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
    for (k738, x739) in v.as_object().into_iter().flatten() {
        let at740 = &At::Key(at, k738);
        match k738.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x739)), at740, "not integer")?;
                refuse(below(x739, 0), at740, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x739, at740)?;
            }
            _ => {
                return at740.fail("unknown field");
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
    for (k741, x742) in v.as_object().into_iter().flatten() {
        let at743 = &At::Key(at, k741);
        match k741.as_str() {
            "egress_mode" => {
                check_egress_mode(x742, at743)?;
            }
            "required_capabilities" => {
                refuse(!(x742.is_array()), at743, "not array")?;
                refuse(!unique(x742), at743, "items repeat")?;
                for (i, x744) in x742.as_array().into_iter().flatten().enumerate() {
                    let at745 = &At::Index(at743, i);
                    check_node_network_requirement(x744, at745)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x742)), at743, "not integer")?;
                refuse(below(x742, 1), at743, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x742, at743)?;
            }
            "policy" => {
                check_network_policy_binding(x742, at743)?;
            }
            "inline" => {
                check_network_policy_document(x742, at743)?;
            }
            "dns" => {
                check_network_dns(x742, at743)?;
            }
            _ => {
                return at743.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k746, x747) in v.as_object().into_iter().flatten() {
        let at748 = &At::Key(at, k746);
        match k746.as_str() {
            "tenant_id" => {
                check_tenant_id(x747, at748)?;
            }
            "required" => {
                refuse(!(x747.is_array()), at748, "not array")?;
                refuse(items_above(x747, 16), at748, "more than 16 items")?;
                refuse(!unique(x747), at748, "items repeat")?;
                for (i, x749) in x747.as_array().into_iter().flatten().enumerate() {
                    let at750 = &At::Index(at748, i);
                    check_network_policy_reference(x749, at750)?;
                }
            }
            _ => {
                return at748.fail("unknown field");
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
    for (k751, x752) in v.as_object().into_iter().flatten() {
        let at753 = &At::Key(at, k751);
        match k751.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x752, at753)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x752)), at753, "not integer")?;
                refuse(below(x752, 0), at753, "below 0")?;
            }
            "revoked" => {
                refuse(!(x752.is_boolean()), at753, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x752, at753)?;
            }
            _ => {
                return at753.fail("unknown field");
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
    for (k754, x755) in v.as_object().into_iter().flatten() {
        let at756 = &At::Key(at, k754);
        match k754.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x755)), at756, "not integer")?;
                refuse(below(x755, 1), at756, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x755, at756)?;
            }
            "created_at" => {
                refuse(!(is_integer(x755)), at756, "not integer")?;
            }
            _ => {
                return at756.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k757, x758) in v.as_object().into_iter().flatten() {
        let at759 = &At::Key(at, k757);
        match k757.as_str() {
            "notices" => {
                refuse(!(x758.is_array()), at759, "not array")?;
                refuse(items_below(x758, 1), at759, "fewer than 1 items")?;
                refuse(items_above(x758, 1024), at759, "more than 1024 items")?;
                for (i, x760) in x758.as_array().into_iter().flatten().enumerate() {
                    let at761 = &At::Index(at759, i);
                    check_node_notice_request(x760, at761)?;
                }
            }
            _ => {
                return at759.fail("unknown field");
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
    for (k762, x763) in v.as_object().into_iter().flatten() {
        let at764 = &At::Key(at, k762);
        match k762.as_str() {
            "notices" => {
                refuse(!(x763.is_array()), at764, "not array")?;
                for (i, x765) in x763.as_array().into_iter().flatten().enumerate() {
                    let at766 = &At::Index(at764, i);
                    check_node_notice(x765, at766)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x763) || x763.is_null()),
                    at764,
                    "not integer or null",
                )?;
                refuse(below(x763, 0), at764, "below 0")?;
            }
            _ => {
                return at764.fail("unknown field");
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
    for (k767, x768) in v.as_object().into_iter().flatten() {
        let at769 = &At::Key(at, k767);
        match k767.as_str() {
            "kind" => {
                check_node_notice_kind(x768, at769)?;
            }
            "subject" => {
                refuse(!(x768.is_string()), at769, "not string")?;
                refuse(chars_below(x768, 1), at769, "shorter than 1 characters")?;
                refuse(chars_above(x768, 128), at769, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x768, at769)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x768, at769).is_ok())
                    + usize::from(x768.is_null());
                refuse(
                    matched != 1,
                    at769,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x768, at769)?;
            }
            _ => {
                return at769.fail("unknown field");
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
    for (k770, x771) in v.as_object().into_iter().flatten() {
        let at772 = &At::Key(at, k770);
        match k770.as_str() {
            "name" => {
                check_node_image_digest(x771, at772)?;
            }
            "copy" => {
                check_copy_id(x771, at772)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x771)), at772, "not integer")?;
                refuse(below(x771, 1), at772, "below 1")?;
            }
            _ => {
                return at772.fail("unknown field");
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
    for (k773, x774) in v.as_object().into_iter().flatten() {
        let at775 = &At::Key(at, k773);
        match k773.as_str() {
            "origin" => {
                check_origin_id(x774, at775)?;
            }
            "objects" => {
                refuse(!(x774.is_array()), at775, "not array")?;
                refuse(items_below(x774, 1), at775, "fewer than 1 items")?;
                refuse(items_above(x774, 64), at775, "more than 64 items")?;
                for (i, x776) in x774.as_array().into_iter().flatten().enumerate() {
                    let at777 = &At::Index(at775, i);
                    check_node_object_copy(x776, at777)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x774)), at775, "not integer")?;
            }
            _ => {
                return at775.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k778, x779) in v.as_object().into_iter().flatten() {
        let at780 = &At::Key(at, k778);
        match k778.as_str() {
            "verified" => {
                refuse(!(x779.is_array()), at780, "not array")?;
                refuse(items_above(x779, 64), at780, "more than 64 items")?;
                for (i, x781) in x779.as_array().into_iter().flatten().enumerate() {
                    let at782 = &At::Index(at780, i);
                    check_node_image_digest(x781, at782)?;
                }
            }
            _ => {
                return at780.fail("unknown field");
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
    for (k783, x784) in v.as_object().into_iter().flatten() {
        let at785 = &At::Key(at, k783);
        match k783.as_str() {
            "operation_id" => {
                check_operation_id(x784, at785)?;
            }
            "disposition_url" => {
                refuse(!(x784.is_string()), at785, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x784, at785)?;
            }
            _ => {
                return at785.fail("unknown field");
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
    for (k786, x787) in v.as_object().into_iter().flatten() {
        let at788 = &At::Key(at, k786);
        match k786.as_str() {
            "operation_id" => {
                check_operation_id(x787, at788)?;
            }
            "disposition" => {
                check_disposition(x787, at788)?;
            }
            "phase" => {
                check_node_operation_phase(x787, at788)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x787, at788).is_ok())
                    + usize::from(x787.is_null());
                refuse(
                    matched != 1,
                    at788,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x787, at788).is_ok())
                    + usize::from(x787.is_null());
                refuse(
                    matched != 1,
                    at788,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x787, at788).is_ok())
                    + usize::from(x787.is_null());
                refuse(
                    matched != 1,
                    at788,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x787, at788).is_ok())
                    + usize::from(x787.is_null());
                refuse(
                    matched != 1,
                    at788,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x787, at788).is_ok())
                    + usize::from(x787.is_null());
                refuse(
                    matched != 1,
                    at788,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x787, at788).is_ok())
                    + usize::from(x787.is_null());
                refuse(
                    matched != 1,
                    at788,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x787)), at788, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x787, at788).is_ok())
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
    for (k789, x790) in v.as_object().into_iter().flatten() {
        let at791 = &At::Key(at, k789);
        match k789.as_str() {
            "mutation" => {
                check_node_mutation_request(x790, at791)?;
            }
            "kind" => {
                check_pause_kind(x790, at791)?;
            }
            "retention" => {
                check_pause_retention(x790, at791)?;
            }
            "reuse" => {
                check_snapshot_reuse(x790, at791)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
                refuse(below(x790, 1), at791, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x790, at791)?;
            }
            "memory_compression" => {
                check_memory_compression(x790, at791)?;
            }
            "handoff" => {
                check_handoff_plan(x790, at791)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
                refuse(below(x790, 100), at791, "below 100")?;
                refuse(above(x790, 600000), at791, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x790.is_boolean()), at791, "not boolean")?;
            }
            _ => {
                return at791.fail("unknown field");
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
    for (k792, x793) in v.as_object().into_iter().flatten() {
        let at794 = &At::Key(at, k792);
        match k792.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x793, at794)?;
            }
            "source_execution_id" => {
                check_execution_id(x793, at794)?;
            }
            "tenancy" => {
                check_tenancy(x793, at794)?;
            }
            "state" => {
                refuse(!(x793.is_string()), at794, "not string")?;
                refuse(
                    !(matches!(x793.as_str(), Some("paused_local_ready"))),
                    at794,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x793, at794)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x793, at794)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x793)), at794, "not integer")?;
            }
            _ => {
                return at794.fail("unknown field");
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
    for (k795, x796) in v.as_object().into_iter().flatten() {
        let at797 = &At::Key(at, k795);
        match k795.as_str() {
            "endpoint_id" => {
                refuse(!(x796.is_string()), at797, "not string")?;
                refuse(!fits(&RE_1, x796), at797, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x796.is_array()), at797, "not array")?;
                refuse(items_above(x796, 32), at797, "more than 32 items")?;
                for (i, x798) in x796.as_array().into_iter().flatten().enumerate() {
                    let at799 = &At::Index(at797, i);
                    refuse(!(x798.is_string()), at799, "not string")?;
                    refuse(chars_below(x798, 1), at799, "shorter than 1 characters")?;
                    refuse(chars_above(x798, 256), at799, "longer than 256 characters")?;
                }
            }
            _ => {
                return at797.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k800, x801) in v.as_object().into_iter().flatten() {
        let at802 = &At::Key(at, k800);
        match k800.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x801)), at802, "not integer")?;
            }
            "outcome" => {
                refuse(!(x801.is_string()), at802, "not string")?;
                refuse(
                    !(matches!(x801.as_str(), Some("unreachable"))),
                    at802,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at802.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k803, x804) in v.as_object().into_iter().flatten() {
        let at805 = &At::Key(at, k803);
        match k803.as_str() {
            "class" => {
                check_node_publication_failure_class(x804, at805)?;
            }
            "reason" => {
                refuse(!(x804.is_string()), at805, "not string")?;
            }
            _ => {
                return at805.fail("unknown field");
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
    for (k806, x807) in v.as_object().into_iter().flatten() {
        let at808 = &At::Key(at, k806);
        match k806.as_str() {
            "operation_id" => {
                check_operation_id(x807, at808)?;
            }
            "fence" => {
                refuse(!(is_integer(x807)), at808, "not integer")?;
                refuse(below(x807, 0), at808, "below 0")?;
            }
            "stale" => {
                refuse(!(x807.is_array()), at808, "not array")?;
                refuse(items_above(x807, 4096), at808, "more than 4096 items")?;
                for (i, x809) in x807.as_array().into_iter().flatten().enumerate() {
                    let at810 = &At::Index(at808, i);
                    check_origin_object_name(x809, at810)?;
                }
            }
            "ready" => {
                refuse(!(x807.is_boolean()), at808, "not boolean")?;
            }
            _ => {
                return at808.fail("unknown field");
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
    for (k811, x812) in v.as_object().into_iter().flatten() {
        let at813 = &At::Key(at, k811);
        match k811.as_str() {
            "artifact_id" => {
                check_artifact_id(x812, at813)?;
            }
            "operation_id" => {
                check_operation_id(x812, at813)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x812, at813).is_ok())
                    + usize::from(x812.is_null());
                refuse(
                    matched != 1,
                    at813,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x812, at813).is_ok())
                    + usize::from(x812.is_null());
                refuse(
                    matched != 1,
                    at813,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x812)), at813, "not integer")?;
                refuse(below(x812, 0), at813, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x812, at813)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x812) || x812.is_null()),
                    at813,
                    "not integer or null",
                )?;
                refuse(below(x812, 1), at813, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x812) || x812.is_null()),
                    at813,
                    "not integer or null",
                )?;
                refuse(below(x812, 1), at813, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x812) || x812.is_null()),
                    at813,
                    "not integer or null",
                )?;
                refuse(below(x812, 1), at813, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x812.is_string() || x812.is_null()),
                    at813,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x812, at813).is_ok())
                    + usize::from(x812.is_null());
                refuse(
                    matched != 1,
                    at813,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x812, at813).is_ok())
                    + usize::from(x812.is_null());
                refuse(
                    matched != 1,
                    at813,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x812.is_array()), at813, "not array")?;
                refuse(items_above(x812, 4096), at813, "more than 4096 items")?;
                for (i, x814) in x812.as_array().into_iter().flatten().enumerate() {
                    let at815 = &At::Index(at813, i);
                    check_object_copy_ref(x814, at815)?;
                }
            }
            "object_digests" => {
                refuse(!(x812.is_array()), at813, "not array")?;
                refuse(!unique(x812), at813, "items repeat")?;
                for (i, x816) in x812.as_array().into_iter().flatten().enumerate() {
                    let at817 = &At::Index(at813, i);
                    check_origin_object_name(x816, at817)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x812) || x812.is_null()),
                    at813,
                    "not integer or null",
                )?;
                refuse(below(x812, 1), at813, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x812, at813).is_ok())
                    + usize::from(x812.is_null());
                refuse(
                    matched != 1,
                    at813,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x812, at813)?;
            }
            _ => {
                return at813.fail("unknown field");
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
    for (k818, x819) in v.as_object().into_iter().flatten() {
        let at820 = &At::Key(at, k818);
        match k818.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x819, at820)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x819, at820)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x819, at820)?;
            }
            "start" => {
                check_template_start(x819, at820)?;
            }
            "memory_compression" => {
                check_memory_compression(x819, at820)?;
            }
            "tools" => {
                check_template_tools(x819, at820)?;
            }
            _ => {
                return at820.fail("unknown field");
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
    for (k821, x822) in v.as_object().into_iter().flatten() {
        let at823 = &At::Key(at, k821);
        match k821.as_str() {
            "instance" => {
                check_node_instance_key(x822, at823)?;
            }
            "node_tag" => {
                check_node_tag(x822, at823)?;
            }
            "control_address" => {
                refuse(!(x822.is_string()), at823, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x822.is_string()), at823, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x822, at823).is_ok())
                    + usize::from(x822.is_null());
                refuse(
                    matched != 1,
                    at823,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x822.is_boolean()), at823, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x822)), at823, "not integer")?;
                refuse(below(x822, 1), at823, "below 1")?;
                refuse(above(x822, 300), at823, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x822)), at823, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x822, at823)?;
            }
            "capabilities" => {
                refuse(!(x822.is_array()), at823, "not array")?;
                refuse(!unique(x822), at823, "items repeat")?;
                for (i, x824) in x822.as_array().into_iter().flatten().enumerate() {
                    let at825 = &At::Index(at823, i);
                    refuse(!(x824.is_string()), at825, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x822, at823)?;
            }
            "network" => {
                check_network_capability(x822, at823)?;
            }
            "cpu" => {
                check_node_cpu_label(x822, at823)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x822, at823).is_ok())
                    + usize::from(x822.is_null());
                refuse(
                    matched != 1,
                    at823,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x822, at823)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x822, at823)?;
            }
            "peer" => {
                check_node_peer_endpoint(x822, at823)?;
            }
            _ => {
                return at823.fail("unknown field");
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
    for (k826, x827) in v.as_object().into_iter().flatten() {
        let at828 = &At::Key(at, k826);
        match k826.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x827)), at828, "not integer")?;
                refuse(below(x827, 0), at828, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x827.is_array()), at828, "not array")?;
                for (i, x829) in x827.as_array().into_iter().flatten().enumerate() {
                    let at830 = &At::Index(at828, i);
                    check_condemnation(x829, at830)?;
                }
            }
            _ => {
                return at828.fail("unknown field");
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
    for (k831, x832) in v.as_object().into_iter().flatten() {
        let at833 = &At::Key(at, k831);
        match k831.as_str() {
            "instance" => {
                check_node_instance_key(x832, at833)?;
            }
            "node_tag" => {
                check_node_tag(x832, at833)?;
            }
            "control_address" => {
                refuse(!(x832.is_string()), at833, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x832.is_string()), at833, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x832, at833).is_ok())
                    + usize::from(x832.is_null());
                refuse(
                    matched != 1,
                    at833,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x832)), at833, "not integer")?;
                refuse(below(x832, 1), at833, "below 1")?;
                refuse(above(x832, 300), at833, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x832)), at833, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x832, at833)?;
            }
            "capabilities" => {
                refuse(!(x832.is_array()), at833, "not array")?;
                refuse(!unique(x832), at833, "items repeat")?;
                for (i, x834) in x832.as_array().into_iter().flatten().enumerate() {
                    let at835 = &At::Index(at833, i);
                    refuse(!(x834.is_string()), at835, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x832, at833)?;
            }
            "network" => {
                check_network_capability(x832, at833)?;
            }
            "cpu" => {
                check_node_cpu_label(x832, at833)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x832, at833).is_ok())
                    + usize::from(x832.is_null());
                refuse(
                    matched != 1,
                    at833,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x832, at833)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x832, at833)?;
            }
            "peer" => {
                check_node_peer_endpoint(x832, at833)?;
            }
            _ => {
                return at833.fail("unknown field");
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
    for (k836, x837) in v.as_object().into_iter().flatten() {
        let at838 = &At::Key(at, k836);
        match k836.as_str() {
            "epoch" => {
                check_feed_epoch(x837, at838)?;
            }
            "revision" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
                refuse(below(x837, 0), at838, "below 0")?;
            }
            "nodes" => {
                refuse(!(x837.is_array()), at838, "not array")?;
                for (i, x839) in x837.as_array().into_iter().flatten().enumerate() {
                    let at840 = &At::Index(at838, i);
                    check_node_record(x839, at840)?;
                }
            }
            _ => {
                return at838.fail("unknown field");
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
    for (k841, x842) in v.as_object().into_iter().flatten() {
        let at843 = &At::Key(at, k841);
        match k841.as_str() {
            "mutation" => {
                check_node_mutation_request(x842, at843)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x842)), at843, "not integer")?;
                refuse(below(x842, 1), at843, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x842)), at843, "not integer")?;
                refuse(below(x842, 1), at843, "below 1")?;
                refuse(above(x842, 32), at843, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x842)), at843, "not integer")?;
                refuse(below(x842, 1), at843, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x842, at843)?;
            }
            _ => {
                return at843.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k844, x845) in v.as_object().into_iter().flatten() {
        let at846 = &At::Key(at, k844);
        refuse(!(is_integer(x845)), at846, "not integer")?;
        refuse(below(x845, 0), at846, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k847, x848) in v.as_object().into_iter().flatten() {
        let at849 = &At::Key(at, k847);
        match k847.as_str() {
            "revision" => {
                refuse(!(is_integer(x848)), at849, "not integer")?;
                refuse(below(x848, 1), at849, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x848.is_array()), at849, "not array")?;
                for (i, x850) in x848.as_array().into_iter().flatten().enumerate() {
                    let at851 = &At::Index(at849, i);
                    refuse(!(x850.is_string()), at851, "not string")?;
                }
            }
            _ => {
                return at849.fail("unknown field");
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
    for (k852, x853) in v.as_object().into_iter().flatten() {
        let at854 = &At::Key(at, k852);
        match k852.as_str() {
            "mutation" => {
                check_node_mutation_request(x853, at854)?;
            }
            "expected_instance" => {
                check_node_instance_key(x853, at854)?;
            }
            "run" => {
                check_node_run_fence(x853, at854)?;
            }
            "restart" => {
                check_restart_application_request(x853, at854)?;
            }
            _ => {
                return at854.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k855, x856) in v.as_object().into_iter().flatten() {
        let at857 = &At::Key(at, k855);
        match k855.as_str() {
            "tenancy" => {
                check_tenancy(x856, at857)?;
            }
            "operation_id" => {
                check_operation_id(x856, at857)?;
            }
            _ => {
                return at857.fail("unknown field");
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
    for (k858, x859) in v.as_object().into_iter().flatten() {
        let at860 = &At::Key(at, k858);
        match k858.as_str() {
            "tenancy" => {
                check_tenancy(x859, at860)?;
            }
            "operation_id" => {
                check_operation_id(x859, at860)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x859)), at860, "not integer")?;
            }
            _ => {
                return at860.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k861, x862) in v.as_object().into_iter().flatten() {
        let at863 = &At::Key(at, k861);
        match k861.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x862, at863)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x862, at863).is_ok())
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
    for (k864, x865) in v.as_object().into_iter().flatten() {
        let at866 = &At::Key(at, k864);
        match k864.as_str() {
            "restart_application" => {
                refuse(!(x865.is_boolean()), at866, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(!fits(&RE_4, x865), at866, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x865, at866)?;
            }
            "operation_digest" => {
                check_manifest_digest(x865, at866)?;
            }
            "tenant_id" => {
                check_tenant_id(x865, at866)?;
            }
            "tenancy" => {
                check_tenancy(x865, at866)?;
            }
            "instance_uid" => {
                refuse(!(x865.is_string()), at866, "not string")?;
                refuse(!fits(&RE_4, x865), at866, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x865, at866)?;
            }
            "resume_mode" => {
                check_resume_mode(x865, at866)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x865, at866)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x865, at866)?;
            }
            "virt" => {
                check_tenant_virt(x865, at866)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x865, at866)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x865, at866)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x865)), at866, "not integer")?;
                refuse(below(x865, 0), at866, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x865, at866)?;
            }
            "archive_target" => {
                check_archive_target(x865, at866)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x865, at866)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x865, at866)?;
            }
            "expiry" => {
                check_restore_expiry(x865, at866)?;
            }
            "activation" => {
                check_restore_activation(x865, at866)?;
            }
            "inbound_hold" => {
                check_operation_id(x865, at866)?;
            }
            _ => {
                return at866.fail("unknown field");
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
    for (k867, x868) in v.as_object().into_iter().flatten() {
        let at869 = &At::Key(at, k867);
        match k867.as_str() {
            "kind" => {
                refuse(!(x868.is_string()), at869, "not string")?;
                refuse(
                    !(matches!(x868.as_str(), Some("restore_snapshot_configured"))),
                    at869,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x868.is_string()), at869, "not string")?;
                refuse(chars_below(x868, 1), at869, "shorter than 1 characters")?;
                refuse(chars_above(x868, 256), at869, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x868, at869)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x868, at869)?;
            }
            "mounts" => {
                refuse(!(x868.is_array()), at869, "not array")?;
                refuse(items_above(x868, 64), at869, "more than 64 items")?;
                for (i, x870) in x868.as_array().into_iter().flatten().enumerate() {
                    let at871 = &At::Index(at869, i);
                    check_node_mount_declaration(x870, at871)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x868, at869)?;
            }
            _ => {
                return at869.fail("unknown field");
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
    for (k872, x873) in v.as_object().into_iter().flatten() {
        let at874 = &At::Key(at, k872);
        match k872.as_str() {
            "kind" => {
                refuse(!(x873.is_string()), at874, "not string")?;
                refuse(
                    !(matches!(x873.as_str(), Some("restore_snapshot_registered"))),
                    at874,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x873, at874)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x873, at874)?;
            }
            "application" => {
                check_template_start(x873, at874)?;
            }
            "mounts" => {
                refuse(!(x873.is_array()), at874, "not array")?;
                refuse(items_above(x873, 64), at874, "more than 64 items")?;
                for (i, x875) in x873.as_array().into_iter().flatten().enumerate() {
                    let at876 = &At::Index(at874, i);
                    check_node_mount_declaration(x875, at876)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x873, at874)?;
            }
            _ => {
                return at874.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k877, x878) in v.as_object().into_iter().flatten() {
        let at879 = &At::Key(at, k877);
        match k877.as_str() {
            "kind" => {
                refuse(!(x878.is_string()), at879, "not string")?;
                refuse(
                    !(matches!(x878.as_str(), Some("restore_startup_local"))),
                    at879,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x878.is_string()), at879, "not string")?;
                refuse(chars_below(x878, 1), at879, "shorter than 1 characters")?;
                refuse(chars_above(x878, 256), at879, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x878, at879)?;
            }
            "warm" => {
                check_node_warm_spec(x878, at879)?;
            }
            "mounts" => {
                refuse(!(x878.is_array()), at879, "not array")?;
                refuse(items_above(x878, 64), at879, "more than 64 items")?;
                for (i, x880) in x878.as_array().into_iter().flatten().enumerate() {
                    let at881 = &At::Index(at879, i);
                    check_node_mount_declaration(x880, at881)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x878, at879)?;
            }
            "toolkit_mounts" => {
                refuse(!(x878.is_array()), at879, "not array")?;
                refuse(items_above(x878, 8), at879, "more than 8 items")?;
                for (i, x882) in x878.as_array().into_iter().flatten().enumerate() {
                    let at883 = &At::Index(at879, i);
                    check_node_toolkit_mount(x882, at883)?;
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

fn check_node_restore_startup_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k884, x885) in v.as_object().into_iter().flatten() {
        let at886 = &At::Key(at, k884);
        match k884.as_str() {
            "kind" => {
                refuse(!(x885.is_string()), at886, "not string")?;
                refuse(
                    !(matches!(x885.as_str(), Some("restore_startup_registered"))),
                    at886,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x885, at886)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x885, at886)?;
            }
            "warm" => {
                check_node_warm_spec(x885, at886)?;
            }
            "application" => {
                check_template_start(x885, at886)?;
            }
            "mounts" => {
                refuse(!(x885.is_array()), at886, "not array")?;
                refuse(items_above(x885, 64), at886, "more than 64 items")?;
                for (i, x887) in x885.as_array().into_iter().flatten().enumerate() {
                    let at888 = &At::Index(at886, i);
                    check_node_mount_declaration(x887, at888)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x885, at886)?;
            }
            "toolkit_mounts" => {
                refuse(!(x885.is_array()), at886, "not array")?;
                refuse(items_above(x885, 8), at886, "more than 8 items")?;
                for (i, x889) in x885.as_array().into_iter().flatten().enumerate() {
                    let at890 = &At::Index(at886, i);
                    check_node_toolkit_mount(x889, at890)?;
                }
            }
            "export_path" => {
                refuse(!(x885.is_string()), at886, "not string")?;
                refuse(chars_below(x885, 2), at886, "shorter than 2 characters")?;
                refuse(
                    chars_above(x885, 4096),
                    at886,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at886.fail("unknown field");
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
    for (k891, x892) in v.as_object().into_iter().flatten() {
        let at893 = &At::Key(at, k891);
        match k891.as_str() {
            "state" => {
                check_node_restore_state(x892, at893)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x892, at893).is_ok())
                    + usize::from(x892.is_null());
                refuse(
                    matched != 1,
                    at893,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at893.fail("unknown field");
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
    for (k894, x895) in v.as_object().into_iter().flatten() {
        let at896 = &At::Key(at, k894);
        match k894.as_str() {
            "sandbox" => {
                check_node_sandbox_record(x895, at896)?;
            }
            "resume_mode" => {
                check_resume_mode(x895, at896)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x895, at896)?;
            }
            _ => {
                return at896.fail("unknown field");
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
    for (k897, x898) in v.as_object().into_iter().flatten() {
        let at899 = &At::Key(at, k897);
        match k897.as_str() {
            "restart_application" => {
                refuse(!(x898.is_boolean()), at899, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x898.is_string()), at899, "not string")?;
                refuse(!fits(&RE_4, x898), at899, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x898, at899)?;
            }
            "operation_digest" => {
                check_manifest_digest(x898, at899)?;
            }
            "tenant_id" => {
                check_tenant_id(x898, at899)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x898, at899)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x898, at899)?;
            }
            "network_authority" => {
                check_node_network_authority(x898, at899)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x898)), at899, "not integer")?;
                refuse(below(x898, 1), at899, "below 1")?;
                refuse(above(x898, 32), at899, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x898)), at899, "not integer")?;
                refuse(below(x898, 1), at899, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x898, at899)?;
            }
            _ => {
                return at899.fail("unknown field");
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
    for (k900, x901) in v.as_object().into_iter().flatten() {
        let at902 = &At::Key(at, k900);
        match k900.as_str() {
            "node" => {
                check_node_record(x901, at902)?;
            }
            "ends" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
                refuse(below(x901, 0), at902, "below 0")?;
            }
            "restores" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
                refuse(below(x901, 0), at902, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x901)), at902, "not integer")?;
                refuse(below(x901, 0), at902, "below 0")?;
            }
            _ => {
                return at902.fail("unknown field");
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
    for (k903, x904) in v.as_object().into_iter().flatten() {
        let at905 = &At::Key(at, k903);
        match k903.as_str() {
            "mutation" => {
                check_node_mutation_request(x904, at905)?;
            }
            "execution_id" => {
                check_execution_id(x904, at905)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x904, at905)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x904, at905)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x904, at905)?;
            }
            _ => {
                return at905.fail("unknown field");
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
    for (k906, x907) in v.as_object().into_iter().flatten() {
        let at908 = &At::Key(at, k906);
        match k906.as_str() {
            "operation_id" => {
                check_operation_id(x907, at908)?;
            }
            "blocks" => {
                refuse(!(is_integer(x907)), at908, "not integer")?;
                refuse(below(x907, 0), at908, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x907)), at908, "not integer")?;
                refuse(below(x907, 1), at908, "below 1")?;
            }
            _ => {
                return at908.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k909, x910) in v.as_object().into_iter().flatten() {
        let at911 = &At::Key(at, k909);
        match k909.as_str() {
            "mutation" => {
                check_node_mutation_request(x910, at911)?;
            }
            _ => {
                return at911.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k912, x913) in v.as_object().into_iter().flatten() {
        let at914 = &At::Key(at, k912);
        match k912.as_str() {
            "tenancy" => {
                check_tenancy(x913, at914)?;
            }
            "execution_id" => {
                check_execution_id(x913, at914)?;
            }
            _ => {
                return at914.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k915, x916) in v.as_object().into_iter().flatten() {
        let at917 = &At::Key(at, k915);
        match k915.as_str() {
            "export_path" => {
                refuse(!(x916.is_string()), at917, "not string")?;
                refuse(chars_below(x916, 2), at917, "shorter than 2 characters")?;
                refuse(
                    chars_above(x916, 4096),
                    at917,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x916.is_array()), at917, "not array")?;
                refuse(items_above(x916, 16), at917, "more than 16 items")?;
                for (i, x918) in x916.as_array().into_iter().flatten().enumerate() {
                    let at919 = &At::Index(at917, i);
                    check_node_export(x918, at919)?;
                }
            }
            _ => {
                return at917.fail("unknown field");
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
    for (k920, x921) in v.as_object().into_iter().flatten() {
        let at922 = &At::Key(at, k920);
        match k920.as_str() {
            "mutation" => {
                check_node_mutation_request(x921, at922)?;
            }
            "labels" => {
                refuse(!(x921.is_object()), at922, "not object")?;
                for (k923, x924) in x921.as_object().into_iter().flatten() {
                    let at925 = &At::Key(at922, k923);
                    refuse(!(x924.is_string()), at925, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x921, at922)?;
            }
            _ => {
                return at922.fail("unknown field");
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
    for (k926, x927) in v.as_object().into_iter().flatten() {
        let at928 = &At::Key(at, k926);
        match k926.as_str() {
            "tenant_id" => {
                check_tenant_id(x927, at928)?;
            }
            "cursor" => {
                refuse(
                    !(x927.is_string() || x927.is_null()),
                    at928,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x927)), at928, "not integer")?;
                refuse(below(x927, 1), at928, "below 1")?;
                refuse(above(x927, 1000), at928, "above 1000")?;
            }
            "labels" => {
                refuse(!(x927.is_object()), at928, "not object")?;
                refuse(fields_above(x927, 16), at928, "more than 16 fields")?;
                for (k929, x930) in x927.as_object().into_iter().flatten() {
                    let at931 = &At::Key(at928, k929);
                    refuse(!(x930.is_string()), at931, "not string")?;
                }
            }
            "states" => {
                refuse(!(x927.is_array()), at928, "not array")?;
                refuse(items_above(x927, 32), at928, "more than 32 items")?;
                for (i, x932) in x927.as_array().into_iter().flatten().enumerate() {
                    let at933 = &At::Index(at928, i);
                    check_node_sandbox_lifecycle(x932, at933)?;
                }
            }
            _ => {
                return at928.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k934, x935) in v.as_object().into_iter().flatten() {
        let at936 = &At::Key(at, k934);
        match k934.as_str() {
            "sandboxes" => {
                refuse(!(x935.is_array()), at936, "not array")?;
                for (i, x937) in x935.as_array().into_iter().flatten().enumerate() {
                    let at938 = &At::Index(at936, i);
                    check_node_sandbox_record(x937, at938)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x935.is_string() || x935.is_null()),
                    at936,
                    "not string or null",
                )?;
            }
            _ => {
                return at936.fail("unknown field");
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
    for (k939, x940) in v.as_object().into_iter().flatten() {
        let at941 = &At::Key(at, k939);
        match k939.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x940, at941)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x940, at941).is_ok())
                    + usize::from(x940.is_null());
                refuse(
                    matched != 1,
                    at941,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x940, at941)?;
            }
            "template_ref" => {
                refuse(!(x940.is_string()), at941, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x940, at941)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x940, at941)?;
            }
            "backend" => {
                check_node_backend(x940, at941)?;
            }
            "cpu_template" => {
                refuse(!(x940.is_string()), at941, "not string")?;
                refuse(chars_below(x940, 1), at941, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x940, at941)?;
            }
            "tenancy" => {
                check_tenancy(x940, at941)?;
            }
            "owner" => {
                check_node_instance_key(x940, at941)?;
            }
            "seq" => {
                check_node_sequence(x940, at941)?;
            }
            "resources" => {
                check_resource_request(x940, at941)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x940)), at941, "not integer")?;
                refuse(below(x940, 1), at941, "below 1")?;
                refuse(above(x940, 32), at941, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x940, at941)?;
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
            "labels" => {
                refuse(!(x940.is_object()), at941, "not object")?;
                for (k942, x943) in x940.as_object().into_iter().flatten() {
                    let at944 = &At::Key(at941, k942);
                    refuse(!(x943.is_string()), at944, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x940, at941)?;
            }
            "effective_network" => {
                check_node_effective_network(x940, at941)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x940, at941).is_ok())
                    + usize::from(x940.is_null());
                refuse(
                    matched != 1,
                    at941,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x940, at941).is_ok())
                    + usize::from(x940.is_null());
                refuse(
                    matched != 1,
                    at941,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x940, at941).is_ok())
                    + usize::from(x940.is_null());
                refuse(
                    matched != 1,
                    at941,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x940, at941)?;
            }
            "application_start" => {
                check_application_start(x940, at941)?;
            }
            "warm_key" => {
                check_warm_key(x940, at941)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x940, at941)?;
            }
            "ended_here" => {
                refuse(!(x940.is_boolean()), at941, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x940.is_boolean()), at941, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x940.is_array()), at941, "not array")?;
                refuse(items_above(x940, 64), at941, "more than 64 items")?;
                for (i, x945) in x940.as_array().into_iter().flatten().enumerate() {
                    let at946 = &At::Index(at941, i);
                    check_node_mount_declaration(x945, at946)?;
                }
            }
            "kept_versions" => {
                check_node_kept_versions(x940, at941)?;
            }
            "live_fs" => {
                check_node_live_fs(x940, at941)?;
            }
            "toolkit_mounts" => {
                refuse(!(x940.is_array()), at941, "not array")?;
                refuse(items_above(x940, 8), at941, "more than 8 items")?;
                for (i, x947) in x940.as_array().into_iter().flatten().enumerate() {
                    let at948 = &At::Index(at941, i);
                    check_node_toolkit_mount(x947, at948)?;
                }
            }
            "export_path" => {
                refuse(!(x940.is_string()), at941, "not string")?;
                refuse(chars_below(x940, 2), at941, "shorter than 2 characters")?;
                refuse(
                    chars_above(x940, 4096),
                    at941,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x940.is_array()), at941, "not array")?;
                refuse(items_above(x940, 16), at941, "more than 16 items")?;
                for (i, x949) in x940.as_array().into_iter().flatten().enumerate() {
                    let at950 = &At::Index(at941, i);
                    check_node_export(x949, at950)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x940, at941)?;
            }
            "replicated_at" => {
                refuse(!(is_integer(x940)), at941, "not integer")?;
            }
            "created_at" => {
                refuse(!(is_integer(x940)), at941, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x940)), at941, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x940)), at941, "not integer")?;
            }
            _ => {
                return at941.fail("unknown field");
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
    for (k951, x952) in v.as_object().into_iter().flatten() {
        let at953 = &At::Key(at, k951);
        match k951.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x952, at953)?;
            }
            "ended" => {
                refuse(!(x952.is_boolean()), at953, "not boolean")?;
            }
            _ => {
                return at953.fail("unknown field");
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
    for (k954, x955) in v.as_object().into_iter().flatten() {
        let at956 = &At::Key(at, k954);
        match k954.as_str() {
            "restart_application" => {
                refuse(!(x955.is_boolean()), at956, "not boolean")?;
            }
            "env" => {
                refuse(!(x955.is_object()), at956, "not object")?;
                refuse(fields_above(x955, 128), at956, "more than 128 fields")?;
                for (k957, x958) in x955.as_object().into_iter().flatten() {
                    let at959 = &At::Key(at956, k957);
                    refuse(!(x958.is_string()), at959, "not string")?;
                    refuse(
                        chars_above(x958, 32768),
                        at959,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x955)), at956, "not integer")?;
                refuse(below(x955, 1), at956, "below 1")?;
            }
            "request_id" => {
                refuse(!(x955.is_string()), at956, "not string")?;
                refuse(!fits(&RE_4, x955), at956, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x955, at956)?;
            }
            "operation_id" => {
                check_operation_id(x955, at956)?;
            }
            "tenant_id" => {
                check_tenant_id(x955, at956)?;
            }
            "key" => {
                check_warm_key(x955, at956)?;
            }
            "resources" => {
                check_resource_request(x955, at956)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x955, at956)?;
            }
            "network" => {
                check_node_network_input(x955, at956)?;
            }
            "labels" => {
                refuse(!(x955.is_object()), at956, "not object")?;
                for (k960, x961) in x955.as_object().into_iter().flatten() {
                    let at962 = &At::Key(at956, k960);
                    refuse(!(x961.is_string()), at962, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x955, at956)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x955, at956)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x955, at956)?;
            }
            "mounts" => {
                refuse(!(x955.is_array()), at956, "not array")?;
                refuse(items_above(x955, 16), at956, "more than 16 items")?;
                for (i, x963) in x955.as_array().into_iter().flatten().enumerate() {
                    let at964 = &At::Index(at956, i);
                    check_node_mount_declaration(x963, at964)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x955, at956)?;
            }
            "toolkit_mounts" => {
                refuse(!(x955.is_array()), at956, "not array")?;
                refuse(items_above(x955, 8), at956, "more than 8 items")?;
                for (i, x965) in x955.as_array().into_iter().flatten().enumerate() {
                    let at966 = &At::Index(at956, i);
                    check_node_toolkit_mount(x965, at966)?;
                }
            }
            "export_path" => {
                refuse(!(x955.is_string()), at956, "not string")?;
                refuse(chars_below(x955, 2), at956, "shorter than 2 characters")?;
                refuse(
                    chars_above(x955, 4096),
                    at956,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at956.fail("unknown field");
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
    for (k967, x968) in v.as_object().into_iter().flatten() {
        let at969 = &At::Key(at, k967);
        match k967.as_str() {
            "outcome" => {
                check_node_take_outcome(x968, at969)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x968, at969).is_ok())
                    + usize::from(x968.is_null());
                refuse(
                    matched != 1,
                    at969,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stock" => {
                check_node_take_lost_stock(x968, at969)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x968, at969).is_ok())
                    + usize::from(x968.is_null());
                refuse(
                    matched != 1,
                    at969,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at969.fail("unknown field");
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
    for (k970, x971) in v.as_object().into_iter().flatten() {
        let at972 = &At::Key(at, k970);
        match k970.as_str() {
            "mutation" => {
                check_node_mutation_request(x971, at972)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x971, at972)?;
            }
            "workload" => {
                check_node_workload(x971, at972)?;
            }
            "resources" => {
                check_resource_request(x971, at972)?;
            }
            "artifact_id" => {
                check_artifact_id(x971, at972)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x971, at972).is_ok())
                    + usize::from(x971.is_null());
                refuse(
                    matched != 1,
                    at972,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x971, at972)?;
            }
            "hydrate" => {
                refuse(!(x971.is_boolean()), at972, "not boolean")?;
            }
            _ => {
                return at972.fail("unknown field");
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
    for (k973, x974) in v.as_object().into_iter().flatten() {
        let at975 = &At::Key(at, k973);
        match k973.as_str() {
            "mutation" => {
                check_node_mutation_request(x974, at975)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x974, at975)?;
            }
            "object_compression" => {
                check_object_compression(x974, at975)?;
            }
            "origin" => {
                refuse(!(x974.is_string()), at975, "not string")?;
                refuse(chars_below(x974, 1), at975, "shorter than 1 characters")?;
                refuse(chars_above(x974, 128), at975, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x974, at975)?;
            }
            "startup" => {
                check_node_publish_startup(x974, at975)?;
            }
            "drop_page_cache" => {
                refuse(!(x974.is_boolean()), at975, "not boolean")?;
            }
            _ => {
                return at975.fail("unknown field");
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
    for (k976, x977) in v.as_object().into_iter().flatten() {
        let at978 = &At::Key(at, k976);
        match k976.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x977, at978)?;
            }
            "manifest" => {
                refuse(!(x977.is_object()), at978, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x977.is_array()), at978, "not array")?;
                refuse(items_above(x977, 5), at978, "more than 5 items")?;
                for (i, x979) in x977.as_array().into_iter().flatten().enumerate() {
                    let at980 = &At::Index(at978, i);
                    refuse(!(x979.is_object()), at980, "not object")?;
                }
            }
            "images" => {
                refuse(!(x977.is_array()), at978, "not array")?;
                refuse(items_below(x977, 1), at978, "fewer than 1 items")?;
                refuse(items_above(x977, 6), at978, "more than 6 items")?;
                for (i, x981) in x977.as_array().into_iter().flatten().enumerate() {
                    let at982 = &At::Index(at978, i);
                    check_published_image(x981, at982)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x977.is_string()), at978, "not string")?;
                refuse(
                    !fits(&RE_3, x977),
                    at978,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x977.is_array()), at978, "not array")?;
                refuse(items_above(x977, 4096), at978, "more than 4096 items")?;
                for (i, x983) in x977.as_array().into_iter().flatten().enumerate() {
                    let at984 = &At::Index(at978, i);
                    check_object_copy_ref(x983, at984)?;
                }
            }
            "durable_location" => {
                refuse(!(x977.is_string()), at978, "not string")?;
                refuse(chars_below(x977, 1), at978, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x977)), at978, "not integer")?;
                refuse(below(x977, 0), at978, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x977, at978)?;
            }
            _ => {
                return at978.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k985, x986) in v.as_object().into_iter().flatten() {
        let at987 = &At::Key(at, k985);
        match k985.as_str() {
            "operation_id" => {
                check_operation_id(x986, at987)?;
            }
            "state" => {
                check_node_toolkit_build_state(x986, at987)?;
            }
            "digest" => {
                check_node_image_digest(x986, at987)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x986)), at987, "not integer")?;
                refuse(below(x986, 1), at987, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x986, at987)?;
            }
            "origin" => {
                refuse(!(x986.is_string()), at987, "not string")?;
                refuse(chars_below(x986, 1), at987, "shorter than 1 characters")?;
                refuse(chars_above(x986, 256), at987, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x986.is_string()), at987, "not string")?;
                refuse(
                    chars_above(x986, 4096),
                    at987,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at987.fail("unknown field");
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
    for (k988, x989) in v.as_object().into_iter().flatten() {
        let at990 = &At::Key(at, k988);
        match k988.as_str() {
            "operation_id" => {
                check_operation_id(x989, at990)?;
            }
            "toolkit" => {
                check_artifact_id(x989, at990)?;
            }
            "tenant_id" => {
                check_tenant_id(x989, at990)?;
            }
            "source" => {
                check_node_toolkit_source(x989, at990)?;
            }
            "format" => {
                check_node_toolkit_format(x989, at990)?;
            }
            "extract" => {
                refuse(!(x989.is_boolean()), at990, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x989, at990)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x989)), at990, "not integer")?;
                refuse(below(x989, 4096), at990, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x989)), at990, "not integer")?;
                refuse(below(x989, 0), at990, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x989.is_array()), at990, "not array")?;
                refuse(items_above(x989, 256), at990, "more than 256 items")?;
                for (i, x991) in x989.as_array().into_iter().flatten().enumerate() {
                    let at992 = &At::Index(at990, i);
                    refuse(!(x991.is_string()), at992, "not string")?;
                    refuse(chars_below(x991, 1), at992, "shorter than 1 characters")?;
                    refuse(chars_above(x991, 253), at992, "longer than 253 characters")?;
                }
            }
            _ => {
                return at990.fail("unknown field");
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
    for (k993, x994) in v.as_object().into_iter().flatten() {
        let at995 = &At::Key(at, k993);
        match k993.as_str() {
            "toolkit" => {
                check_artifact_id(x994, at995)?;
            }
            "digest" => {
                check_node_image_digest(x994, at995)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x994)), at995, "not integer")?;
                refuse(below(x994, 1), at995, "below 1")?;
            }
            "path" => {
                refuse(!(x994.is_string()), at995, "not string")?;
                refuse(chars_below(x994, 2), at995, "shorter than 2 characters")?;
                refuse(
                    chars_above(x994, 4096),
                    at995,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x994, at995)?;
            }
            "index" => {
                refuse(!(is_integer(x994)), at995, "not integer")?;
                refuse(below(x994, 0), at995, "below 0")?;
                refuse(above(x994, 23), at995, "above 23")?;
            }
            "copy" => {
                refuse(!(x994.is_string()), at995, "not string")?;
                refuse(!fits(&RE_4, x994), at995, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at995.fail("unknown field");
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
    for (k996, x997) in v.as_object().into_iter().flatten() {
        let at998 = &At::Key(at, k996);
        match k996.as_str() {
            "uid" => {
                refuse(!(is_integer(x997)), at998, "not integer")?;
                refuse(below(x997, 0), at998, "below 0")?;
                refuse(above(x997, 4294967294), at998, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x997)), at998, "not integer")?;
                refuse(below(x997, 0), at998, "below 0")?;
                refuse(above(x997, 4294967294), at998, "above 4294967294")?;
            }
            _ => {
                return at998.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k999, x1000) in v.as_object().into_iter().flatten() {
        let at1001 = &At::Key(at, k999);
        match k999.as_str() {
            "url" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 8), at1001, "shorter than 8 characters")?;
                refuse(
                    chars_above(x1000, 4096),
                    at1001,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 8), at1001, "shorter than 8 characters")?;
                refuse(
                    chars_above(x1000, 1024),
                    at1001,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 1), at1001, "shorter than 1 characters")?;
                refuse(chars_above(x1000, 64), at1001, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 1), at1001, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1000, 256),
                    at1001,
                    "longer than 256 characters",
                )?;
            }
            "secret_access_key" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 1), at1001, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1000, 1024),
                    at1001,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 1), at1001, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1000, 4096),
                    at1001,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1001.fail("unknown field");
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
    for (k1002, x1003) in v.as_object().into_iter().flatten() {
        let at1004 = &At::Key(at, k1002);
        match k1002.as_str() {
            "mutation" => {
                check_node_mutation_request(x1003, at1004)?;
            }
            "expected_instance" => {
                check_node_instance_key(x1003, at1004)?;
            }
            "run" => {
                check_node_run_fence(x1003, at1004)?;
            }
            "update" => {
                check_update_environment_request(x1003, at1004)?;
            }
            _ => {
                return at1004.fail("unknown field");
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
    for (k1005, x1006) in v.as_object().into_iter().flatten() {
        let at1007 = &At::Key(at, k1005);
        match k1005.as_str() {
            "mutation" => {
                check_node_mutation_request(x1006, at1007)?;
            }
            "expected_instance" => {
                check_node_instance_key(x1006, at1007)?;
            }
            "run" => {
                check_node_run_fence(x1006, at1007)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1006)), at1007, "not integer")?;
                refuse(below(x1006, 1), at1007, "below 1")?;
            }
            "network" => {
                check_node_network_input(x1006, at1007)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x1006)), at1007, "not integer")?;
                refuse(below(x1006, 1), at1007, "below 1")?;
                refuse(above(x1006, 30000), at1007, "above 30000")?;
            }
            _ => {
                return at1007.fail("unknown field");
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
    for (k1008, x1009) in v.as_object().into_iter().flatten() {
        let at1010 = &At::Key(at, k1008);
        match k1008.as_str() {
            "tenant_id" => {
                check_tenant_id(x1009, at1010)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x1009, at1010)?;
            }
            _ => {
                return at1010.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k1011, x1012) in v.as_object().into_iter().flatten() {
        let at1013 = &At::Key(at, k1011);
        match k1011.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x1012, at1013)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x1012, at1013).is_ok())
                    + usize::from(x1012.is_null());
                refuse(
                    matched != 1,
                    at1013,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1013.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1014, x1015) in v.as_object().into_iter().flatten() {
        let at1016 = &At::Key(at, k1014);
        match k1014.as_str() {
            "tenant_id" => {
                check_tenant_id(x1015, at1016)?;
            }
            "key" => {
                check_warm_key(x1015, at1016)?;
            }
            _ => {
                return at1016.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1017, x1018) in v.as_object().into_iter().flatten() {
        let at1019 = &At::Key(at, k1017);
        match k1017.as_str() {
            "sandboxes" => {
                refuse(!(x1018.is_array()), at1019, "not array")?;
                refuse(items_above(x1018, 1024), at1019, "more than 1024 items")?;
                for (i, x1020) in x1018.as_array().into_iter().flatten().enumerate() {
                    let at1021 = &At::Index(at1019, i);
                    check_node_warm_listed(x1020, at1021)?;
                }
            }
            "truncated" => {
                refuse(!(x1018.is_boolean()), at1019, "not boolean")?;
            }
            _ => {
                return at1019.fail("unknown field");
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
    for (k1022, x1023) in v.as_object().into_iter().flatten() {
        let at1024 = &At::Key(at, k1022);
        match k1022.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1023, at1024)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1023)), at1024, "not integer")?;
                refuse(below(x1023, 0), at1024, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1023.is_boolean()), at1024, "not boolean")?;
            }
            _ => {
                return at1024.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1025, x1026) in v.as_object().into_iter().flatten() {
        let at1027 = &At::Key(at, k1025);
        match k1025.as_str() {
            "key" => {
                check_warm_key(x1026, at1027)?;
            }
            "frozen" => {
                refuse(!(x1026.is_boolean()), at1027, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x1026.is_boolean()), at1027, "not boolean")?;
            }
            _ => {
                return at1027.fail("unknown field");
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
    for (k1028, x1029) in v.as_object().into_iter().flatten() {
        let at1030 = &At::Key(at, k1028);
        match k1028.as_str() {
            "epoch" => {
                check_feed_epoch(x1029, at1030)?;
            }
            "reset" => {
                refuse(!(x1029.is_boolean()), at1030, "not boolean")?;
            }
            "more" => {
                refuse(!(x1029.is_boolean()), at1030, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x1029)), at1030, "not integer")?;
                refuse(below(x1029, 0), at1030, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x1029)), at1030, "not integer")?;
                refuse(below(x1029, 0), at1030, "below 0")?;
            }
            "events" => {
                refuse(!(x1029.is_array()), at1030, "not array")?;
                for (i, x1031) in x1029.as_array().into_iter().flatten().enumerate() {
                    let at1032 = &At::Index(at1030, i);
                    check_node_watch_event(x1031, at1032)?;
                }
            }
            _ => {
                return at1030.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k1033, x1034) in v.as_object().into_iter().flatten() {
        let at1035 = &At::Key(at, k1033);
        match k1033.as_str() {
            "revision" => {
                refuse(!(is_integer(x1034)), at1035, "not integer")?;
                refuse(below(x1034, 1), at1035, "below 1")?;
            }
            "node" => {
                check_node_record(x1034, at1035)?;
            }
            _ => {
                return at1035.fail("unknown field");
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
    for (k1036, x1037) in v.as_object().into_iter().flatten() {
        let at1038 = &At::Key(at, k1036);
        match k1036.as_str() {
            "restart_application" => {
                refuse(!(x1037.is_boolean()), at1038, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x1037, at1038)?;
            }
            "start" => {
                check_node_start(x1037, at1038)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x1037)), at1038, "not integer")?;
                refuse(below(x1037, 1), at1038, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1037, at1038)?;
            }
            "network" => {
                check_node_network_input(x1037, at1038)?;
            }
            "labels" => {
                refuse(!(x1037.is_object()), at1038, "not object")?;
                for (k1039, x1040) in x1037.as_object().into_iter().flatten() {
                    let at1041 = &At::Key(at1038, k1039);
                    refuse(!(x1040.is_string()), at1041, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x1037, at1038)?;
            }
            "limits" => {
                check_sandbox_limits(x1037, at1038)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1037, at1038)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x1037, at1038)?;
            }
            "remote_memory" => {
                refuse(!(x1037.is_array()), at1038, "not array")?;
                refuse(items_above(x1037, 1), at1038, "more than 1 items")?;
                refuse(!unique(x1037), at1038, "items repeat")?;
                for (i, x1042) in x1037.as_array().into_iter().flatten().enumerate() {
                    let at1043 = &At::Index(at1038, i);
                    check_remote_memory_backend(x1042, at1043)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x1037, at1038)?;
            }
            "archive_target" => {
                check_archive_target(x1037, at1038)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1037)), at1038, "not integer")?;
                refuse(below(x1037, 0), at1038, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1037, at1038)?;
            }
            "env" => {
                refuse(!(x1037.is_object()), at1038, "not object")?;
                refuse(fields_above(x1037, 128), at1038, "more than 128 fields")?;
                for (k1044, x1045) in x1037.as_object().into_iter().flatten() {
                    let at1046 = &At::Key(at1038, k1044);
                    refuse(!(x1045.is_string()), at1046, "not string")?;
                    refuse(
                        chars_above(x1045, 32768),
                        at1046,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at1038.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k1047, x1048) in v.as_object().into_iter().flatten() {
        let at1049 = &At::Key(at, k1047);
        match k1047.as_str() {
            "nodes" => {
                refuse(!(x1048.is_array()), at1049, "not array")?;
                for (i, x1050) in x1048.as_array().into_iter().flatten().enumerate() {
                    let at1051 = &At::Index(at1049, i);
                    check_node_heard(x1050, at1051)?;
                }
            }
            _ => {
                return at1049.fail("unknown field");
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
    for (k1052, x1053) in v.as_object().into_iter().flatten() {
        let at1054 = &At::Key(at, k1052);
        match k1052.as_str() {
            "name" => {
                check_origin_object_name(x1053, at1054)?;
            }
            "copy" => {
                check_copy_id(x1053, at1054)?;
            }
            "new" => {
                refuse(!(x1053.is_boolean()), at1054, "not boolean")?;
            }
            _ => {
                return at1054.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k1055, x1056) in v.as_object().into_iter().flatten() {
        let at1057 = &At::Key(at, k1055);
        match k1055.as_str() {
            "reached" => {
                refuse(!(x1056.is_array()), at1057, "not array")?;
                for (i, x1058) in x1056.as_array().into_iter().flatten().enumerate() {
                    let at1059 = &At::Index(at1057, i);
                    check_origin_object_key(x1058, at1059)?;
                }
            }
            _ => {
                return at1057.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1060, x1061) in v.as_object().into_iter().flatten() {
        let at1062 = &At::Key(at, k1060);
        match k1060.as_str() {
            "keys" => {
                refuse(!(x1061.is_array()), at1062, "not array")?;
                refuse(items_above(x1061, 1000), at1062, "more than 1000 items")?;
                for (i, x1063) in x1061.as_array().into_iter().flatten().enumerate() {
                    let at1064 = &At::Index(at1062, i);
                    check_origin_object_key(x1063, at1064)?;
                }
            }
            _ => {
                return at1062.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k1065, x1066) in v.as_object().into_iter().flatten() {
        let at1067 = &At::Key(at, k1065);
        match k1065.as_str() {
            "operations" => {
                refuse(!(x1066.is_array()), at1067, "not array")?;
                for (i, x1068) in x1066.as_array().into_iter().flatten().enumerate() {
                    let at1069 = &At::Index(at1067, i);
                    check_internal_operation_view(x1068, at1069)?;
                }
            }
            _ => {
                return at1067.fail("unknown field");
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
    for (k1070, x1071) in v.as_object().into_iter().flatten() {
        let at1072 = &At::Key(at, k1070);
        match k1070.as_str() {
            "operation_id" => {
                check_operation_id(x1071, at1072)?;
            }
            "tenant_id" => {
                check_tenant_id(x1071, at1072)?;
            }
            "idempotency_key" => {
                refuse(!(x1071.is_string()), at1072, "not string")?;
                refuse(chars_below(x1071, 1), at1072, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1071, 256),
                    at1072,
                    "longer than 256 characters",
                )?;
            }
            "request_digest" => {
                check_manifest_digest(x1071, at1072)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x1071, at1072).is_ok())
                    + usize::from(x1071.is_null());
                refuse(
                    matched != 1,
                    at1072,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x1071, at1072)?;
            }
            "requested_completion" => {
                check_requested_completion(x1071, at1072)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x1071, at1072).is_ok())
                    + usize::from(x1071.is_null());
                refuse(
                    matched != 1,
                    at1072,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x1071, at1072).is_ok())
                    + usize::from(x1071.is_null());
                refuse(
                    matched != 1,
                    at1072,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1071.is_array()), at1072, "not array")?;
                for (i, x1073) in x1071.as_array().into_iter().flatten().enumerate() {
                    let at1074 = &At::Index(at1072, i);
                    check_internal_operation_child(x1073, at1074)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x1071)), at1072, "not integer")?;
            }
            _ => {
                return at1072.fail("unknown field");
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
    for (k1075, x1076) in v.as_object().into_iter().flatten() {
        let at1077 = &At::Key(at, k1075);
        match k1075.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
                refuse(below(x1076, 1), at1077, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x1076, at1077)?;
            }
            _ => {
                return at1077.fail("unknown field");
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
    for (k1078, x1079) in v.as_object().into_iter().flatten() {
        let at1080 = &At::Key(at, k1078);
        match k1078.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x1079)), at1080, "not integer")?;
                refuse(below(x1079, 0), at1080, "below 0")?;
            }
            "events" => {
                refuse(!(x1079.is_array()), at1080, "not array")?;
                for (i, x1081) in x1079.as_array().into_iter().flatten().enumerate() {
                    let at1082 = &At::Index(at1080, i);
                    check_operation_event(x1081, at1082)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x1079) || x1079.is_null()),
                    at1080,
                    "not integer or null",
                )?;
            }
            _ => {
                return at1080.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1083, x1084) in v.as_object().into_iter().flatten() {
        let at1085 = &At::Key(at, k1083);
        match k1083.as_str() {
            "error" => {
                check_internal_error(x1084, at1085)?;
            }
            "caller" => {
                check_node_instance_key(x1084, at1085)?;
            }
            _ => {
                return at1085.fail("unknown field");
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
    for (k1086, x1087) in v.as_object().into_iter().flatten() {
        let at1088 = &At::Key(at, k1086);
        match k1086.as_str() {
            "operation_id" => {
                check_operation_id(x1087, at1088)?;
            }
            "revision" => {
                refuse(!(is_integer(x1087)), at1088, "not integer")?;
                refuse(below(x1087, 0), at1088, "below 0")?;
            }
            _ => {
                return at1088.fail("unknown field");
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
    for (k1089, x1090) in v.as_object().into_iter().flatten() {
        let at1091 = &At::Key(at, k1089);
        match k1089.as_str() {
            "operation_id" => {
                check_operation_id(x1090, at1091)?;
            }
            "granted" => {
                refuse(!(x1090.is_boolean()), at1091, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1090.is_string()), at1091, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1090)), at1091, "not integer")?;
                refuse(below(x1090, 1), at1091, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1090)), at1091, "not integer")?;
            }
            _ => {
                return at1091.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k1092, x1093) in v.as_object().into_iter().flatten() {
        let at1094 = &At::Key(at, k1092);
        match k1092.as_str() {
            "holder" => {
                refuse(!(x1093.is_string()), at1094, "not string")?;
                refuse(chars_below(x1093, 1), at1094, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1093, 256),
                    at1094,
                    "longer than 256 characters",
                )?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x1093)), at1094, "not integer")?;
                refuse(below(x1093, 1), at1094, "below 1")?;
                refuse(above(x1093, 3600), at1094, "above 3600")?;
            }
            _ => {
                return at1094.fail("unknown field");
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
    for (k1095, x1096) in v.as_object().into_iter().flatten() {
        let at1097 = &At::Key(at, k1095);
        match k1095.as_str() {
            "operations" => {
                refuse(!(x1096.is_array()), at1097, "not array")?;
                refuse(items_above(x1096, 512), at1097, "more than 512 items")?;
                for (i, x1098) in x1096.as_array().into_iter().flatten().enumerate() {
                    let at1099 = &At::Index(at1097, i);
                    check_operation_known(x1098, at1099)?;
                }
            }
            _ => {
                return at1097.fail("unknown field");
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
    for (k1100, x1101) in v.as_object().into_iter().flatten() {
        let at1102 = &At::Key(at, k1100);
        match k1100.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1101)), at1102, "not integer")?;
                refuse(below(x1101, 1), at1102, "below 1")?;
            }
            "holder" => {
                refuse(!(x1101.is_string()), at1102, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1101)), at1102, "not integer")?;
                refuse(below(x1101, 1), at1102, "below 1")?;
            }
            "status" => {
                check_operation_status(x1101, at1102)?;
            }
            "phase" => {
                check_operation_phase(x1101, at1102)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1101, at1102).is_ok())
                    + usize::from(x1101.is_null());
                refuse(
                    matched != 1,
                    at1102,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1101, at1102).is_ok())
                    + usize::from(x1101.is_null());
                refuse(
                    matched != 1,
                    at1102,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1101.is_array()), at1102, "not array")?;
                for (i, x1103) in x1101.as_array().into_iter().flatten().enumerate() {
                    let at1104 = &At::Index(at1102, i);
                    check_internal_operation_child(x1103, at1104)?;
                }
            }
            "result" => {
                refuse(
                    !(x1101.is_object() || x1101.is_null()),
                    at1102,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1101, at1102).is_ok())
                    + usize::from(x1101.is_null());
                refuse(
                    matched != 1,
                    at1102,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1102.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1105, x1106) in v.as_object().into_iter().flatten() {
        let at1107 = &At::Key(at, k1105);
        match k1105.as_str() {
            "copies" => {
                refuse(!(x1106.is_array()), at1107, "not array")?;
                for (i, x1108) in x1106.as_array().into_iter().flatten().enumerate() {
                    let at1109 = &At::Index(at1107, i);
                    check_origin_copies_answer_copies_item(x1108, at1109)?;
                }
            }
            _ => {
                return at1107.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1110, x1111) in v.as_object().into_iter().flatten() {
        let at1112 = &At::Key(at, k1110);
        match k1110.as_str() {
            "name" => {
                refuse(!(x1111.is_string()), at1112, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1111.is_string() || x1111.is_null()),
                    at1112,
                    "not string or null",
                )?;
            }
            _ => {
                return at1112.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1113, x1114) in v.as_object().into_iter().flatten() {
        let at1115 = &At::Key(at, k1113);
        match k1113.as_str() {
            "names" => {
                refuse(!(x1114.is_array()), at1115, "not array")?;
                refuse(items_below(x1114, 1), at1115, "fewer than 1 items")?;
                refuse(items_above(x1114, 4096), at1115, "more than 4096 items")?;
                refuse(!unique(x1114), at1115, "items repeat")?;
                for (i, x1116) in x1114.as_array().into_iter().flatten().enumerate() {
                    let at1117 = &At::Index(at1115, i);
                    refuse(!(x1116.is_string()), at1117, "not string")?;
                    refuse(chars_below(x1116, 1), at1117, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1115.fail("unknown field");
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
    for (k1118, x1119) in v.as_object().into_iter().flatten() {
        let at1120 = &At::Key(at, k1118);
        match k1118.as_str() {
            "keys" => {
                refuse(!(x1119.is_array()), at1120, "not array")?;
                for (i, x1121) in x1119.as_array().into_iter().flatten().enumerate() {
                    let at1122 = &At::Index(at1120, i);
                    check_origin_copy_key(x1121, at1122)?;
                }
            }
            "next" => {
                let matched = usize::from(check_origin_copy_key(x1119, at1120).is_ok())
                    + usize::from(x1119.is_null());
                refuse(
                    matched != 1,
                    at1120,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1120.fail("unknown field");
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
    for (k1123, x1124) in v.as_object().into_iter().flatten() {
        let at1125 = &At::Key(at, k1123);
        match k1123.as_str() {
            "lost" => {
                refuse(!(is_integer(x1124)), at1125, "not integer")?;
                refuse(below(x1124, 0), at1125, "below 0")?;
            }
            _ => {
                return at1125.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_missing_copies(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1126, x1127) in v.as_object().into_iter().flatten() {
        let at1128 = &At::Key(at, k1126);
        match k1126.as_str() {
            "keys" => {
                refuse(!(x1127.is_array()), at1128, "not array")?;
                refuse(items_below(x1127, 1), at1128, "fewer than 1 items")?;
                refuse(items_above(x1127, 256), at1128, "more than 256 items")?;
                refuse(!unique(x1127), at1128, "items repeat")?;
                for (i, x1129) in x1127.as_array().into_iter().flatten().enumerate() {
                    let at1130 = &At::Index(at1128, i);
                    check_origin_copy_key(x1129, at1130)?;
                }
            }
            _ => {
                return at1128.fail("unknown field");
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
    for (k1131, x1132) in v.as_object().into_iter().flatten() {
        let at1133 = &At::Key(at, k1131);
        match k1131.as_str() {
            "root" => {
                check_blob_digest(x1132, at1133)?;
            }
            "holders" => {
                refuse(!(x1132.is_array()), at1133, "not array")?;
                refuse(items_below(x1132, 1), at1133, "fewer than 1 items")?;
                refuse(items_above(x1132, 16), at1133, "more than 16 items")?;
                refuse(!unique(x1132), at1133, "items repeat")?;
                for (i, x1134) in x1132.as_array().into_iter().flatten().enumerate() {
                    let at1135 = &At::Index(at1133, i);
                    check_node_instance_key(x1134, at1135)?;
                }
            }
            _ => {
                return at1133.fail("unknown field");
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
    for (k1136, x1137) in v.as_object().into_iter().flatten() {
        let at1138 = &At::Key(at, k1136);
        match k1136.as_str() {
            "instance" => {
                check_node_instance_key(x1137, at1138)?;
            }
            "endpoint_id" => {
                refuse(!(x1137.is_string()), at1138, "not string")?;
                refuse(chars_below(x1137, 1), at1138, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1137, 256),
                    at1138,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1137.is_array()), at1138, "not array")?;
                refuse(items_above(x1137, 32), at1138, "more than 32 items")?;
                for (i, x1139) in x1137.as_array().into_iter().flatten().enumerate() {
                    let at1140 = &At::Index(at1138, i);
                    refuse(!(x1139.is_string()), at1140, "not string")?;
                }
            }
            _ => {
                return at1138.fail("unknown field");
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
    for (k1141, x1142) in v.as_object().into_iter().flatten() {
        let at1143 = &At::Key(at, k1141);
        match k1141.as_str() {
            "kind" => {
                refuse(!(x1142.is_string()), at1143, "not string")?;
                refuse(
                    !(matches!(x1142.as_str(), Some("pending"))),
                    at1143,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1142, at1143)?;
            }
            "tenancy" => {
                check_tenancy(x1142, at1143)?;
            }
            "operation_id" => {
                check_operation_id(x1142, at1143)?;
            }
            _ => {
                return at1143.fail("unknown field");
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
    for (k1144, x1145) in v.as_object().into_iter().flatten() {
        let at1146 = &At::Key(at, k1144);
        match k1144.as_str() {
            "artifact_id" => {
                check_artifact_id(x1145, at1146)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1145, at1146)?;
            }
            "source" => {
                check_node_instance_key(x1145, at1146)?;
            }
            "resume_mode" => {
                check_resume_mode(x1145, at1146)?;
            }
            "operation_id" => {
                check_operation_id(x1145, at1146)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1145)), at1146, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1145)), at1146, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1145.is_boolean()), at1146, "not boolean")?;
            }
            _ => {
                return at1146.fail("unknown field");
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
    for (k1147, x1148) in v.as_object().into_iter().flatten() {
        let at1149 = &At::Key(at, k1147);
        match k1147.as_str() {
            "role" => {
                check_published_image_role(x1148, at1149)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1148, at1149)?;
            }
            "filesystem" => {
                check_template_filesystem(x1148, at1149)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1148, at1149).is_ok())
                    + usize::from(x1148.is_null());
                refuse(
                    matched != 1,
                    at1149,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1149.fail("unknown field");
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
    for (k1150, x1151) in v.as_object().into_iter().flatten() {
        let at1152 = &At::Key(at, k1150);
        match k1150.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1151, at1152)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1151, at1152)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1151)), at1152, "not integer")?;
                refuse(below(x1151, 1), at1152, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1151)), at1152, "not integer")?;
                refuse(below(x1151, 128), at1152, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1151, at1152)?;
            }
            _ => {
                return at1152.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1153, x1154) in v.as_object().into_iter().flatten() {
        let at1155 = &At::Key(at, k1153);
        match k1153.as_str() {
            "digest" => {
                check_node_image_digest(x1154, at1155)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1154)), at1155, "not integer")?;
                refuse(below(x1154, 1), at1155, "below 1")?;
            }
            "copy" => {
                refuse(!(x1154.is_string()), at1155, "not string")?;
                refuse(!fits(&RE_4, x1154), at1155, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1155.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1156, x1157) in v.as_object().into_iter().flatten() {
        let at1158 = &At::Key(at, k1156);
        match k1156.as_str() {
            "toolkits" => {
                refuse(!(x1157.is_array()), at1158, "not array")?;
                for (i, x1159) in x1157.as_array().into_iter().flatten().enumerate() {
                    let at1160 = &At::Index(at1158, i);
                    check_pushed_toolkit(x1159, at1160)?;
                }
            }
            _ => {
                return at1158.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1161) in v.as_array().into_iter().flatten().enumerate() {
        let at1162 = &At::Index(at, i);
        check_remote_memory_backend(x1161, at1162)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1163) in v.as_array().into_iter().flatten().enumerate() {
        let at1164 = &At::Index(at, i);
        check_rootfs_realization(x1163, at1164)?;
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
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "publication_root" => {
                refuse(!(x1166.is_boolean()), at1167, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1166.is_boolean()), at1167, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1166.is_string()), at1167, "not string")?;
                refuse(!fits(&RE_1, x1166), at1167, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1166.is_array()), at1167, "not array")?;
                refuse(items_above(x1166, 8), at1167, "more than 8 items")?;
                for (i, x1168) in x1166.as_array().into_iter().flatten().enumerate() {
                    let at1169 = &At::Index(at1167, i);
                    check_range_provider_hint(x1168, at1169)?;
                }
            }
            "partial" => {
                refuse(!(x1166.is_boolean()), at1167, "not boolean")?;
                refuse(!(x1166.as_bool() == Some(true)), at1167, "not true")?;
            }
            _ => {
                return at1167.fail("unknown field");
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
    for (k1170, x1171) in v.as_object().into_iter().flatten() {
        let at1172 = &At::Key(at, k1170);
        match k1170.as_str() {
            "publication_root" => {
                refuse(!(x1171.is_boolean()), at1172, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1171.is_boolean()), at1172, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1171, at1172).is_ok())
                    + usize::from(x1171.is_null());
                refuse(
                    matched != 1,
                    at1172,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
                refuse(!fits(&RE_1, x1171), at1172, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1171, at1172).is_ok())
                    + usize::from(x1171.is_null());
                refuse(
                    matched != 1,
                    at1172,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
                refuse(chars_below(x1171, 1), at1172, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1171, 240),
                    at1172,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1171, at1172).is_ok())
                    + usize::from(x1171.is_null());
                refuse(
                    matched != 1,
                    at1172,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1172.fail("unknown field");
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
    for (k1173, x1174) in v.as_object().into_iter().flatten() {
        let at1175 = &At::Key(at, k1173);
        match k1173.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1174.is_string()), at1175, "not string")?;
                refuse(chars_below(x1174, 1), at1175, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1174, 256),
                    at1175,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1174.is_string() || x1174.is_null()),
                    at1175,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1174, 256),
                    at1175,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1174.is_string() || x1174.is_null()),
                    at1175,
                    "not string or null",
                )?;
                refuse(chars_above(x1174, 64), at1175, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1174.is_array()), at1175, "not array")?;
                refuse(items_above(x1174, 64), at1175, "more than 64 items")?;
                for (i, x1176) in x1174.as_array().into_iter().flatten().enumerate() {
                    let at1177 = &At::Index(at1175, i);
                    check_range_discovery_interest(x1176, at1177)?;
                }
            }
            _ => {
                return at1175.fail("unknown field");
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
    for (k1178, x1179) in v.as_object().into_iter().flatten() {
        let at1180 = &At::Key(at, k1178);
        match k1178.as_str() {
            "members_generation" => {
                refuse(!(x1179.is_string()), at1180, "not string")?;
                refuse(chars_below(x1179, 1), at1180, "shorter than 1 characters")?;
                refuse(chars_above(x1179, 64), at1180, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1179)), at1180, "not integer")?;
                refuse(below(x1179, 0), at1180, "below 0")?;
            }
            "members" => {
                refuse(!(x1179.is_array()), at1180, "not array")?;
                refuse(items_above(x1179, 256), at1180, "more than 256 items")?;
                for (i, x1181) in x1179.as_array().into_iter().flatten().enumerate() {
                    let at1182 = &At::Index(at1180, i);
                    check_range_peer_member(x1181, at1182)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1179.is_string() || x1179.is_null()),
                    at1180,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1179, 256),
                    at1180,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1179.is_array()), at1180, "not array")?;
                refuse(items_above(x1179, 64), at1180, "more than 64 items")?;
                for (i, x1183) in x1179.as_array().into_iter().flatten().enumerate() {
                    let at1184 = &At::Index(at1180, i);
                    check_range_discovery_coverage(x1183, at1184)?;
                }
            }
            _ => {
                return at1180.fail("unknown field");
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
    for (k1185, x1186) in v.as_object().into_iter().flatten() {
        let at1187 = &At::Key(at, k1185);
        match k1185.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1186, at1187)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1186)), at1187, "not integer")?;
                refuse(below(x1186, 0), at1187, "below 0")?;
            }
            _ => {
                return at1187.fail("unknown field");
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
    for (k1188, x1189) in v.as_object().into_iter().flatten() {
        let at1190 = &At::Key(at, k1188);
        match k1188.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1189, at1190)?;
            }
            "direct_addresses" => {
                refuse(!(x1189.is_array()), at1190, "not array")?;
                refuse(items_above(x1189, 32), at1190, "more than 32 items")?;
                for (i, x1191) in x1189.as_array().into_iter().flatten().enumerate() {
                    let at1192 = &At::Index(at1190, i);
                    refuse(!(x1191.is_string()), at1192, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1189.is_string()), at1190, "not string")?;
                refuse(
                    !fits(&RE_21, x1189),
                    at1190,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1189.is_string()), at1190, "not string")?;
                refuse(
                    !fits(&RE_21, x1189),
                    at1190,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1189)), at1190, "not integer")?;
                refuse(below(x1189, 0), at1190, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1189)), at1190, "not integer")?;
                refuse(below(x1189, 0), at1190, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1189)), at1190, "not integer")?;
                refuse(below(x1189, 0), at1190, "below 0")?;
            }
            _ => {
                return at1190.fail("unknown field");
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
    for (k1193, x1194) in v.as_object().into_iter().flatten() {
        let at1195 = &At::Key(at, k1193);
        match k1193.as_str() {
            "artifact_id" => {
                check_artifact_id(x1194, at1195)?;
            }
            "kind" => {
                check_artifact_kind(x1194, at1195)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1194, at1195)?;
            }
            "tenant_id" => {
                check_tenant_id(x1194, at1195)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1194.is_string()), at1195, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1194.is_string()), at1195, "not string")?;
                refuse(chars_below(x1194, 1), at1195, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1194, at1195)?;
            }
            "agent_wire" => {
                check_agent_wire(x1194, at1195)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1194, at1195).is_ok())
                    + usize::from(x1194.is_null());
                refuse(
                    matched != 1,
                    at1195,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1194, at1195)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1194) || x1194.is_null()),
                    at1195,
                    "not integer or null",
                )?;
                refuse(below(x1194, 1), at1195, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1194) || x1194.is_null()),
                    at1195,
                    "not integer or null",
                )?;
                refuse(below(x1194, 1), at1195, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1194) || x1194.is_null()),
                    at1195,
                    "not integer or null",
                )?;
                refuse(below(x1194, 1), at1195, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1194)), at1195, "not integer")?;
                refuse(below(x1194, 1), at1195, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1194.is_string()), at1195, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1194)), at1195, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1194, at1195).is_ok())
                    + usize::from(x1194.is_null());
                refuse(
                    matched != 1,
                    at1195,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1194, at1195).is_ok())
                    + usize::from(x1194.is_null());
                refuse(
                    matched != 1,
                    at1195,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1194.is_array()), at1195, "not array")?;
                refuse(items_above(x1194, 8), at1195, "more than 8 items")?;
                for (i, x1196) in x1194.as_array().into_iter().flatten().enumerate() {
                    let at1197 = &At::Index(at1195, i);
                    check_peer_holder(x1196, at1197)?;
                }
            }
            _ => {
                return at1195.fail("unknown field");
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
    for (k1198, x1199) in v.as_object().into_iter().flatten() {
        let at1200 = &At::Key(at, k1198);
        match k1198.as_str() {
            "cell_id" => {
                refuse(!(x1199.is_string()), at1200, "not string")?;
            }
            "granted" => {
                refuse(!(x1199.is_boolean()), at1200, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1199.is_string()), at1200, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
            }
            _ => {
                return at1200.fail("unknown field");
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
    for (k1201, x1202) in v.as_object().into_iter().flatten() {
        let at1203 = &At::Key(at, k1201);
        match k1201.as_str() {
            "holder" => {
                refuse(!(x1202.is_string()), at1203, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1202)), at1203, "not integer")?;
                refuse(below(x1202, 1), at1203, "below 1")?;
                refuse(above(x1202, 300), at1203, "above 300")?;
            }
            "release" => {
                refuse(!(x1202.is_boolean()), at1203, "not boolean")?;
            }
            _ => {
                return at1203.fail("unknown field");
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
    for (k1204, x1205) in v.as_object().into_iter().flatten() {
        let at1206 = &At::Key(at, k1204);
        match k1204.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1205, at1206)?;
            }
            "tenancy" => {
                check_tenancy(x1205, at1206)?;
            }
            "operation_id" => {
                check_operation_id(x1205, at1206)?;
            }
            _ => {
                return at1206.fail("unknown field");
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
    for (k1207, x1208) in v.as_object().into_iter().flatten() {
        let at1209 = &At::Key(at, k1207);
        match k1207.as_str() {
            "artifact_id" => {
                check_artifact_id(x1208, at1209)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1208, at1209)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1208.is_string()), at1209, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1208.is_string()), at1209, "not string")?;
                refuse(chars_below(x1208, 1), at1209, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1208, at1209)?;
            }
            "agent_wire" => {
                check_agent_wire(x1208, at1209)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1208, at1209)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1208)), at1209, "not integer")?;
                refuse(below(x1208, 1), at1209, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1208)), at1209, "not integer")?;
                refuse(below(x1208, 1), at1209, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1208)), at1209, "not integer")?;
                refuse(below(x1208, 1), at1209, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1208)), at1209, "not integer")?;
                refuse(below(x1208, 1), at1209, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1208.is_string()), at1209, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1208, at1209).is_ok())
                    + usize::from(x1208.is_null());
                refuse(
                    matched != 1,
                    at1209,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1208, at1209).is_ok())
                    + usize::from(x1208.is_null());
                refuse(
                    matched != 1,
                    at1209,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1209.fail("unknown field");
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
    for (k1210, x1211) in v.as_object().into_iter().flatten() {
        let at1212 = &At::Key(at, k1210);
        match k1210.as_str() {
            "runtime" => {
                check_template_runtime(x1211, at1212)?;
            }
            "artifact_id" => {
                check_artifact_id(x1211, at1212)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1211, at1212)?;
            }
            "origin" => {
                refuse(!(x1211.is_string()), at1212, "not string")?;
                refuse(chars_below(x1211, 1), at1212, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1211, 128),
                    at1212,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1211.is_string()), at1212, "not string")?;
                refuse(chars_below(x1211, 1), at1212, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1211.is_array()), at1212, "not array")?;
                refuse(items_above(x1211, 4096), at1212, "more than 4096 items")?;
                for (i, x1213) in x1211.as_array().into_iter().flatten().enumerate() {
                    let at1214 = &At::Index(at1212, i);
                    check_object_copy_ref(x1213, at1214)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1211.is_array()), at1212, "not array")?;
                refuse(items_above(x1211, 5), at1212, "more than 5 items")?;
                for (i, x1215) in x1211.as_array().into_iter().flatten().enumerate() {
                    let at1216 = &At::Index(at1212, i);
                    refuse(!(x1215.is_object()), at1216, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1211, at1212)?;
            }
            "startups" => {
                refuse(!(x1211.is_array()), at1212, "not array")?;
                refuse(items_above(x1211, 8), at1212, "more than 8 items")?;
                for (i, x1217) in x1211.as_array().into_iter().flatten().enumerate() {
                    let at1218 = &At::Index(at1212, i);
                    check_registered_startup_ref(x1217, at1218)?;
                }
            }
            "level" => {
                check_distribution_level(x1211, at1212)?;
            }
            "flat_disk" => {
                refuse(!(x1211.is_boolean()), at1212, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1211.is_boolean()), at1212, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1211, at1212)?;
            }
            "kernel" => {
                check_tools_kernel(x1211, at1212)?;
            }
            "mount_slots" => {
                refuse(!(x1211.is_array()), at1212, "not array")?;
                refuse(items_above(x1211, 16), at1212, "more than 16 items")?;
                for (i, x1219) in x1211.as_array().into_iter().flatten().enumerate() {
                    let at1220 = &At::Index(at1212, i);
                    check_template_mount_slot(x1219, at1220)?;
                }
            }
            "start_vm" => {
                check_template_start_vm(x1211, at1212)?;
            }
            _ => {
                return at1212.fail("unknown field");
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
    for (i, x1221) in v.as_array().into_iter().flatten().enumerate() {
        let at1222 = &At::Index(at, i);
        check_remote_memory_backend(x1221, at1222)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1223, x1224) in v.as_object().into_iter().flatten() {
        let at1225 = &At::Key(at, k1223);
        match k1223.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1224, at1225)?;
            }
            "stale" => {
                refuse(!(x1224.is_array()), at1225, "not array")?;
                refuse(items_above(x1224, 4096), at1225, "more than 4096 items")?;
                for (i, x1226) in x1224.as_array().into_iter().flatten().enumerate() {
                    let at1227 = &At::Index(at1225, i);
                    check_origin_object_name(x1226, at1227)?;
                }
            }
            _ => {
                return at1225.fail("unknown field");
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
    for (k1228, x1229) in v.as_object().into_iter().flatten() {
        let at1230 = &At::Key(at, k1228);
        match k1228.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1229, at1230)?;
            }
            "tenancy" => {
                check_tenancy(x1229, at1230)?;
            }
            "round" => {
                refuse(!(is_integer(x1229)), at1230, "not integer")?;
                refuse(below(x1229, 1), at1230, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1229, at1230)?;
            }
            "artifact" => {
                check_archive_artifact(x1229, at1230)?;
            }
            "resume_mode" => {
                check_resume_mode(x1229, at1230)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1229, at1230)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1229)), at1230, "not integer")?;
            }
            _ => {
                return at1230.fail("unknown field");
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
    for (k1231, x1232) in v.as_object().into_iter().flatten() {
        let at1233 = &At::Key(at, k1231);
        match k1231.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1232, at1233)?;
            }
            _ => {
                return at1233.fail("unknown field");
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
    for (k1234, x1235) in v.as_object().into_iter().flatten() {
        let at1236 = &At::Key(at, k1234);
        match k1234.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1235, at1236)?;
            }
            "tenancy" => {
                check_tenancy(x1235, at1236)?;
            }
            _ => {
                return at1236.fail("unknown field");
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
    for (k1237, x1238) in v.as_object().into_iter().flatten() {
        let at1239 = &At::Key(at, k1237);
        match k1237.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1238)), at1239, "not integer")?;
                refuse(below(x1238, 1), at1239, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1238)), at1239, "not integer")?;
                refuse(below(x1238, 1), at1239, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1238)), at1239, "not integer")?;
                refuse(below(x1238, 1), at1239, "below 1")?;
            }
            "scratch_mib" => {
                refuse(!(is_integer(x1238)), at1239, "not integer")?;
                refuse(below(x1238, 1), at1239, "below 1")?;
            }
            _ => {
                return at1239.fail("unknown field");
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
    for (k1240, x1241) in v.as_object().into_iter().flatten() {
        let at1242 = &At::Key(at, k1240);
        match k1240.as_str() {
            "operation_id" => {
                refuse(!(x1241.is_string()), at1242, "not string")?;
                refuse(!fits(&RE_4, x1241), at1242, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1241.is_string()), at1242, "not string")?;
                refuse(!fits(&RE_4, x1241), at1242, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1241)), at1242, "not integer")?;
                refuse(below(x1241, 0), at1242, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1241)), at1242, "not integer")?;
                refuse(below(x1241, 0), at1242, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1241)), at1242, "not integer")?;
                refuse(below(x1241, 100), at1242, "below 100")?;
                refuse(above(x1241, 1860000), at1242, "above 1860000")?;
            }
            _ => {
                return at1242.fail("unknown field");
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
    for (k1243, x1244) in v.as_object().into_iter().flatten() {
        let at1245 = &At::Key(at, k1243);
        match k1243.as_str() {
            "family" => {
                refuse(!(x1244.is_string()), at1245, "not string")?;
                refuse(chars_below(x1244, 1), at1245, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1244, 512),
                    at1245,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1244)), at1245, "not integer")?;
                refuse(below(x1244, 0), at1245, "below 0")?;
            }
            "virt" => {
                check_virt(x1244, at1245)?;
            }
            _ => {
                return at1245.fail("unknown field");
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
    for (k1246, x1247) in v.as_object().into_iter().flatten() {
        let at1248 = &At::Key(at, k1246);
        match k1246.as_str() {
            "command" => {
                refuse(!(x1247.is_string()), at1248, "not string")?;
                refuse(
                    !(matches!(x1247.as_str(), Some("resume"))),
                    at1248,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1247, at1248)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1247, at1248)?;
            }
            "target" => {
                check_node_instance_key(x1247, at1248)?;
            }
            "operation_id" => {
                check_operation_id(x1247, at1248)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1247)), at1248, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1247, at1248)?;
            }
            _ => {
                return at1248.fail("unknown field");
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
    for (k1249, x1250) in v.as_object().into_iter().flatten() {
        let at1251 = &At::Key(at, k1249);
        match k1249.as_str() {
            "incarnations" => {
                refuse(!(x1250.is_array()), at1251, "not array")?;
                refuse(items_above(x1250, 256), at1251, "more than 256 items")?;
                for (i, x1252) in x1250.as_array().into_iter().flatten().enumerate() {
                    let at1253 = &At::Index(at1251, i);
                    check_node_instance_key(x1252, at1253)?;
                }
            }
            _ => {
                return at1251.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k1254, x1255) in v.as_object().into_iter().flatten() {
        let at1256 = &At::Key(at, k1254);
        match k1254.as_str() {
            "cell_id" => {
                refuse(!(x1255.is_string()), at1256, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1255)), at1256, "not integer")?;
                refuse(below(x1255, 1), at1256, "below 1")?;
            }
            "after" => {
                check_sandbox_id(x1255, at1256)?;
            }
            _ => {
                return at1256.fail("unknown field");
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
    for (k1257, x1258) in v.as_object().into_iter().flatten() {
        let at1259 = &At::Key(at, k1257);
        match k1257.as_str() {
            "ended" => {
                refuse(!(is_integer(x1258)), at1259, "not integer")?;
                refuse(below(x1258, 0), at1259, "below 0")?;
            }
            "waiting" => {
                refuse(!(is_integer(x1258)), at1259, "not integer")?;
                refuse(below(x1258, 0), at1259, "below 0")?;
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1258, at1259).is_ok())
                    + usize::from(x1258.is_null());
                refuse(
                    matched != 1,
                    at1259,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "settled" => {
                refuse(!(x1258.is_boolean()), at1259, "not boolean")?;
            }
            _ => {
                return at1259.fail("unknown field");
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
    for (k1260, x1261) in v.as_object().into_iter().flatten() {
        let at1262 = &At::Key(at, k1260);
        match k1260.as_str() {
            "command" => {
                refuse(!(x1261.is_string()), at1262, "not string")?;
                refuse(
                    !(matches!(x1261.as_str(), Some("revert"))),
                    at1262,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1261, at1262)?;
            }
            "tenancy" => {
                check_tenancy(x1261, at1262)?;
            }
            "operation_id" => {
                check_operation_id(x1261, at1262)?;
            }
            _ => {
                return at1262.fail("unknown field");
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
    for (k1263, x1264) in v.as_object().into_iter().flatten() {
        let at1265 = &At::Key(at, k1263);
        match k1263.as_str() {
            "layers" => {
                refuse(!(is_integer(x1264)), at1265, "not integer")?;
                refuse(below(x1264, 0), at1265, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1264, at1265)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1264)), at1265, "not integer")?;
                refuse(below(x1264, 1), at1265, "below 1")?;
            }
            _ => {
                return at1265.fail("unknown field");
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
    for (k1266, x1267) in v.as_object().into_iter().flatten() {
        let at1268 = &At::Key(at, k1266);
        match k1266.as_str() {
            "document_digest" => {
                check_manifest_digest(x1267, at1268)?;
            }
            _ => {
                return at1268.fail("unknown field");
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
    for (i, x1269) in v.as_array().into_iter().flatten().enumerate() {
        let at1270 = &At::Index(at, i);
        check_rootfs_realization(x1269, at1270)?;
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
    for (k1271, x1272) in v.as_object().into_iter().flatten() {
        let at1273 = &At::Key(at, k1271);
        match k1271.as_str() {
            "anchors" => {
                refuse(!(x1272.is_array()), at1273, "not array")?;
                for (i, x1274) in x1272.as_array().into_iter().flatten().enumerate() {
                    let at1275 = &At::Index(at1273, i);
                    check_sandbox_anchor(x1274, at1275)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1272, at1273).is_ok())
                    + usize::from(x1272.is_null());
                refuse(
                    matched != 1,
                    at1273,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1273.fail("unknown field");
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
    for (k1276, x1277) in v.as_object().into_iter().flatten() {
        let at1278 = &At::Key(at, k1276);
        match k1276.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1277, at1278)?;
            }
            "samples" => {
                refuse(!(x1277.is_array()), at1278, "not array")?;
                for (i, x1279) in x1277.as_array().into_iter().flatten().enumerate() {
                    let at1280 = &At::Index(at1278, i);
                    check_sandbox_diagnostics_sample(x1279, at1280)?;
                }
            }
            "truncated" => {
                refuse(!(x1277.is_boolean()), at1278, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1277.is_array()), at1278, "not array")?;
                for (i, x1281) in x1277.as_array().into_iter().flatten().enumerate() {
                    let at1282 = &At::Index(at1278, i);
                    check_sandbox_sentry_report(x1281, at1282)?;
                }
            }
            _ => {
                return at1278.fail("unknown field");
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
    for (k1283, x1284) in v.as_object().into_iter().flatten() {
        let at1285 = &At::Key(at, k1283);
        match k1283.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1284)), at1285, "not integer")?;
                refuse(below(x1284, 1), at1285, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1284)), at1285, "not integer")?;
                refuse(below(x1284, 1), at1285, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1284)), at1285, "not integer")?;
                refuse(below(x1284, 1), at1285, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1284, at1285)?;
            }
            "template_ref" => {
                refuse(!(x1284.is_string()), at1285, "not string")?;
            }
            _ => {
                return at1285.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1286, x1287) in v.as_object().into_iter().flatten() {
        let at1288 = &At::Key(at, k1286);
        match k1286.as_str() {
            "enabled" => {
                refuse(!(x1287.is_boolean()), at1288, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
                refuse(below(x1287, 1), at1288, "below 1")?;
                refuse(above(x1287, 60), at1288, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
                refuse(below(x1287, 1), at1288, "below 1")?;
                refuse(above(x1287, 32), at1288, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1287)), at1288, "not integer")?;
                refuse(below(x1287, 0), at1288, "below 0")?;
                refuse(above(x1287, 100), at1288, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1287.is_boolean()), at1288, "not boolean")?;
            }
            _ => {
                return at1288.fail("unknown field");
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
    for (k1289, x1290) in v.as_object().into_iter().flatten() {
        let at1291 = &At::Key(at, k1289);
        match k1289.as_str() {
            "execution_id" => {
                refuse(!(x1290.is_string()), at1291, "not string")?;
                refuse(!fits(&RE_4, x1290), at1291, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1290)), at1291, "not integer")?;
                refuse(below(x1290, 0), at1291, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1290, at1291)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1290, at1291)?;
            }
            _ => {
                return at1291.fail("unknown field");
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
    for (k1292, x1293) in v.as_object().into_iter().flatten() {
        let at1294 = &At::Key(at, k1292);
        match k1292.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1293.is_number()), at1294, "not number")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 0), at1294, "below 0")?;
            }
            _ => {
                return at1294.fail("unknown field");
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
    for (k1295, x1296) in v.as_object().into_iter().flatten() {
        let at1297 = &At::Key(at, k1295);
        match k1295.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1296)), at1297, "not integer")?;
                refuse(below(x1296, 0), at1297, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1296)), at1297, "not integer")?;
                refuse(below(x1296, 0), at1297, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1296)), at1297, "not integer")?;
                refuse(below(x1296, 0), at1297, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1296)), at1297, "not integer")?;
                refuse(below(x1296, 0), at1297, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1296)), at1297, "not integer")?;
                refuse(below(x1296, 0), at1297, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1296)), at1297, "not integer")?;
                refuse(below(x1296, 0), at1297, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1296.is_array()), at1297, "not array")?;
                refuse(items_above(x1296, 32), at1297, "more than 32 items")?;
                for (i, x1298) in x1296.as_array().into_iter().flatten().enumerate() {
                    let at1299 = &At::Index(at1297, i);
                    check_guest_oom_kill(x1298, at1299)?;
                }
            }
            "supervised" => {
                refuse(!(x1296.is_array()), at1297, "not array")?;
                refuse(items_above(x1296, 32), at1297, "more than 32 items")?;
                for (i, x1300) in x1296.as_array().into_iter().flatten().enumerate() {
                    let at1301 = &At::Index(at1297, i);
                    check_guest_supervised_command(x1300, at1301)?;
                }
            }
            "hooks" => {
                refuse(!(x1296.is_array()), at1297, "not array")?;
                refuse(items_above(x1296, 2), at1297, "more than 2 items")?;
                for (i, x1302) in x1296.as_array().into_iter().flatten().enumerate() {
                    let at1303 = &At::Index(at1297, i);
                    check_guest_hook_run(x1302, at1303)?;
                }
            }
            _ => {
                return at1297.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1304, x1305) in v.as_object().into_iter().flatten() {
        let at1306 = &At::Key(at, k1304);
        match k1304.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 0), at1306, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 0), at1306, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 0), at1306, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 0), at1306, "below 0")?;
            }
            "io_write_bytes" => {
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
    for (k1307, x1308) in v.as_object().into_iter().flatten() {
        let at1309 = &At::Key(at, k1307);
        match k1307.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1308, at1309).is_ok())
                    + usize::from(x1308.is_null());
                refuse(
                    matched != 1,
                    at1309,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1308, at1309).is_ok())
                    + usize::from(x1308.is_null());
                refuse(
                    matched != 1,
                    at1309,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x1308, at1309).is_ok())
                    + usize::from(x1308.is_null());
                refuse(
                    matched != 1,
                    at1309,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1309.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1310, x1311) in v.as_object().into_iter().flatten() {
        let at1312 = &At::Key(at, k1310);
        match k1310.as_str() {
            "early_kill" => {
                refuse(!(x1311.is_boolean()), at1312, "not boolean")?;
            }
            _ => {
                return at1312.fail("unknown field");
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
    for (k1313, x1314) in v.as_object().into_iter().flatten() {
        let at1315 = &At::Key(at, k1313);
        match k1313.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1314)), at1315, "not integer")?;
                refuse(below(x1314, 0), at1315, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1314)), at1315, "not integer")?;
                refuse(below(x1314, 0), at1315, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1314)), at1315, "not integer")?;
                refuse(below(x1314, 0), at1315, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1314)), at1315, "not integer")?;
                refuse(below(x1314, 0), at1315, "below 0")?;
            }
            "since_ms" => {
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
    for (k1316, x1317) in v.as_object().into_iter().flatten() {
        let at1318 = &At::Key(at, k1316);
        match k1316.as_str() {
            "template_ref" => {
                refuse(!(x1317.is_string()), at1318, "not string")?;
                refuse(chars_below(x1317, 1), at1318, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1317, 256),
                    at1318,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1317, at1318)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x1317, at1318)?;
            }
            "backend" => {
                check_node_backend(x1317, at1318)?;
            }
            "cpu_template" => {
                refuse(!(x1317.is_string()), at1318, "not string")?;
                refuse(chars_below(x1317, 1), at1318, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1317, at1318)?;
            }
            "class" => {
                check_sandbox_class(x1317, at1318)?;
            }
            "limits" => {
                check_sandbox_limits(x1317, at1318)?;
            }
            "labels" => {
                refuse(!(x1317.is_object()), at1318, "not object")?;
                for (k1319, x1320) in x1317.as_object().into_iter().flatten() {
                    let at1321 = &At::Key(at1318, k1319);
                    refuse(!(x1320.is_string()), at1321, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1317, at1318)?;
            }
            "effective_network" => {
                check_node_effective_network(x1317, at1318)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1317)), at1318, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1317)), at1318, "not integer")?;
                refuse(below(x1317, 0), at1318, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1317)), at1318, "not integer")?;
                refuse(below(x1317, 0), at1318, "below 0")?;
                refuse(above(x1317, 4294967294), at1318, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1317, at1318)?;
            }
            "env" => {
                refuse(!(x1317.is_object()), at1318, "not object")?;
                refuse(fields_above(x1317, 256), at1318, "more than 256 fields")?;
                for (k1322, x1323) in x1317.as_object().into_iter().flatten() {
                    let at1324 = &At::Key(at1318, k1322);
                    refuse(!(x1323.is_string()), at1324, "not string")?;
                    refuse(
                        chars_above(x1323, 32768),
                        at1324,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1317)), at1318, "not integer")?;
                refuse(below(x1317, 1), at1318, "below 1")?;
                refuse(above(x1317, 32), at1318, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1317, at1318)?;
            }
            "mounts" => {
                refuse(!(x1317.is_array()), at1318, "not array")?;
                refuse(items_above(x1317, 64), at1318, "more than 64 items")?;
                for (i, x1325) in x1317.as_array().into_iter().flatten().enumerate() {
                    let at1326 = &At::Index(at1318, i);
                    check_node_mount_declaration(x1325, at1326)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1317, at1318)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1317.is_array()), at1318, "not array")?;
                refuse(items_above(x1317, 8), at1318, "more than 8 items")?;
                for (i, x1327) in x1317.as_array().into_iter().flatten().enumerate() {
                    let at1328 = &At::Index(at1318, i);
                    check_node_toolkit_mount(x1327, at1328)?;
                }
            }
            "export_path" => {
                refuse(!(x1317.is_string()), at1318, "not string")?;
                refuse(chars_below(x1317, 2), at1318, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1317, 4096),
                    at1318,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1317.is_array()), at1318, "not array")?;
                refuse(items_above(x1317, 16), at1318, "more than 16 items")?;
                for (i, x1329) in x1317.as_array().into_iter().flatten().enumerate() {
                    let at1330 = &At::Index(at1318, i);
                    check_node_export(x1329, at1330)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1317, at1318)?;
            }
            _ => {
                return at1318.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sdk_daemon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1331, x1332) in v.as_object().into_iter().flatten() {
        let at1333 = &At::Key(at, k1331);
        match k1331.as_str() {
            "user" => {
                refuse(!(x1332.is_string()), at1333, "not string")?;
                refuse(chars_below(x1332, 1), at1333, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1332, 256),
                    at1333,
                    "longer than 256 characters",
                )?;
            }
            "cwd" => {
                refuse(!(x1332.is_string()), at1333, "not string")?;
                refuse(chars_below(x1332, 1), at1333, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1332, 4096),
                    at1333,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1333.fail("unknown field");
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
    for (k1334, x1335) in v.as_object().into_iter().flatten() {
        let at1336 = &At::Key(at, k1334);
        match k1334.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1335, at1336)?;
            }
            "container" => {
                refuse(!(x1335.is_string()), at1336, "not string")?;
                refuse(
                    chars_above(x1335, 1024),
                    at1336,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1335.is_string()), at1336, "not string")?;
                refuse(
                    chars_above(x1335, 1048576),
                    at1336,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1335.is_string()), at1336, "not string")?;
                refuse(
                    chars_above(x1335, 65536),
                    at1336,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1335, at1336)?;
            }
            "error" => {
                refuse(!(x1335.is_string()), at1336, "not string")?;
                refuse(
                    chars_above(x1335, 1024),
                    at1336,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1336.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1337, x1338) in v.as_object().into_iter().flatten() {
        let at1339 = &At::Key(at, k1337);
        match k1337.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1338, at1339)?;
            }
            "sentries" => {
                refuse(!(x1338.is_array()), at1339, "not array")?;
                refuse(items_above(x1338, 64), at1339, "more than 64 items")?;
                for (i, x1340) in x1338.as_array().into_iter().flatten().enumerate() {
                    let at1341 = &At::Index(at1339, i);
                    check_sandbox_sentry_dump(x1340, at1341)?;
                }
            }
            _ => {
                return at1339.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1342, x1343) in v.as_object().into_iter().flatten() {
        let at1344 = &At::Key(at, k1342);
        match k1342.as_str() {
            "containers" => {
                refuse(!(x1343.is_array()), at1344, "not array")?;
                refuse(items_above(x1343, 64), at1344, "more than 64 items")?;
                for (i, x1345) in x1343.as_array().into_iter().flatten().enumerate() {
                    let at1346 = &At::Index(at1344, i);
                    refuse(!(x1345.is_string()), at1346, "not string")?;
                    refuse(
                        chars_above(x1345, 1024),
                        at1346,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1344.fail("unknown field");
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
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1348.is_boolean()), at1349, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 0), at1349, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 1024), at1349, "more than 1024 items")?;
                for (i, x1350) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1351 = &At::Index(at1349, i);
                    check_sandbox_sentry_stuck(x1350, at1351)?;
                }
            }
            _ => {
                return at1349.fail("unknown field");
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
    for (k1352, x1353) in v.as_object().into_iter().flatten() {
        let at1354 = &At::Key(at, k1352);
        match k1352.as_str() {
            "name" => {
                refuse(!(x1353.is_string()), at1354, "not string")?;
                refuse(
                    chars_above(x1353, 128),
                    at1354,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1353.is_string()), at1354, "not string")?;
                refuse(
                    !(matches!(x1353.as_str(), Some("counter" | "gauge"))),
                    at1354,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1353.is_object()), at1354, "not object")?;
                for (k1355, x1356) in x1353.as_object().into_iter().flatten() {
                    let at1357 = &At::Key(at1354, k1355);
                    refuse(!(x1356.is_string()), at1357, "not string")?;
                    refuse(
                        chars_above(x1356, 256),
                        at1357,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1353)), at1354, "not integer")?;
                refuse(below(x1353, 0), at1354, "below 0")?;
            }
            _ => {
                return at1354.fail("unknown field");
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
    for (k1358, x1359) in v.as_object().into_iter().flatten() {
        let at1360 = &At::Key(at, k1358);
        match k1358.as_str() {
            "execution_id" => {
                refuse(!(x1359.is_string()), at1360, "not string")?;
                refuse(!fits(&RE_4, x1359), at1360, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1359)), at1360, "not integer")?;
                refuse(below(x1359, 0), at1360, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1359, at1360)?;
            }
            "container" => {
                refuse(!(x1359.is_string()), at1360, "not string")?;
                refuse(
                    chars_above(x1359, 1024),
                    at1360,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1359.is_string()), at1360, "not string")?;
                refuse(
                    chars_above(x1359, 65536),
                    at1360,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1359)), at1360, "not integer")?;
                refuse(below(x1359, 0), at1360, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1359.is_array()), at1360, "not array")?;
                refuse(items_above(x1359, 4096), at1360, "more than 4096 items")?;
                for (i, x1361) in x1359.as_array().into_iter().flatten().enumerate() {
                    let at1362 = &At::Index(at1360, i);
                    check_sandbox_sentry_metric(x1361, at1362)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1359, at1360)?;
            }
            "error" => {
                refuse(!(x1359.is_string()), at1360, "not string")?;
                refuse(
                    chars_above(x1359, 1024),
                    at1360,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1360.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1363, x1364) in v.as_object().into_iter().flatten() {
        let at1365 = &At::Key(at, k1363);
        match k1363.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1364)), at1365, "not integer")?;
                refuse(below(x1364, 0), at1365, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1364)), at1365, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1364)), at1365, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1364)), at1365, "not integer")?;
            }
            "comm" => {
                refuse(!(x1364.is_string()), at1365, "not string")?;
                refuse(chars_above(x1364, 64), at1365, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1364)), at1365, "not integer")?;
                refuse(below(x1364, 0), at1365, "below 0")?;
            }
            "request" => {
                refuse(!(x1364.is_string()), at1365, "not string")?;
                refuse(chars_above(x1364, 64), at1365, "longer than 64 characters")?;
            }
            _ => {
                return at1365.fail("unknown field");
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
    for (k1366, x1367) in v.as_object().into_iter().flatten() {
        let at1368 = &At::Key(at, k1366);
        match k1366.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1367, at1368)?;
            }
            "execution_id" => {
                check_execution_id(x1367, at1368)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1367)), at1368, "not integer")?;
                refuse(below(x1367, 0), at1368, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1367, at1368)?;
            }
            "network" => {
                check_sandbox_network_usage(x1367, at1368)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1367, at1368)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1367, at1368)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1367)), at1368, "not integer")?;
                refuse(below(x1367, 0), at1368, "below 0")?;
            }
            _ => {
                return at1368.fail("unknown field");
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
    for (k1369, x1370) in v.as_object().into_iter().flatten() {
        let at1371 = &At::Key(at, k1369);
        match k1369.as_str() {
            "artifact_id" => {
                check_artifact_id(x1370, at1371)?;
            }
            "tenant_id" => {
                check_tenant_id(x1370, at1371)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1370.is_string()), at1371, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1370.is_string()), at1371, "not string")?;
                refuse(chars_below(x1370, 1), at1371, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1370, at1371)?;
            }
            "agent_wire" => {
                check_agent_wire(x1370, at1371)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1370, at1371).is_ok())
                    + usize::from(x1370.is_null());
                refuse(
                    matched != 1,
                    at1371,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1370, at1371)?;
            }
            "origin" => {
                check_node_instance_key(x1370, at1371)?;
            }
            "operation_id" => {
                check_operation_id(x1370, at1371)?;
            }
            _ => {
                return at1371.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1372, x1373) in v.as_object().into_iter().flatten() {
        let at1374 = &At::Key(at, k1372);
        match k1372.as_str() {
            "key_id" => {
                refuse(!(x1373.is_string()), at1374, "not string")?;
                refuse(
                    !fits(&RE_23, x1373),
                    at1374,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1373.is_string()), at1374, "not string")?;
                refuse(chars_below(x1373, 38), at1374, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1373, 131072),
                    at1374,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_24, x1373),
                    at1374,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1374.fail("unknown field");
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
    for (k1375, x1376) in v.as_object().into_iter().flatten() {
        let at1377 = &At::Key(at, k1375);
        match k1375.as_str() {
            "caller" => {
                check_node_instance_key(x1376, at1377)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1376, at1377)?;
            }
            _ => {
                return at1377.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1378, x1379) in v.as_object().into_iter().flatten() {
        let at1380 = &At::Key(at, k1378);
        match k1378.as_str() {
            "caller" => {
                check_node_instance_key(x1379, at1380)?;
            }
            "commit" => {
                check_archive_commit_request(x1379, at1380)?;
            }
            _ => {
                return at1380.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_disk_version_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1381, x1382) in v.as_object().into_iter().flatten() {
        let at1383 = &At::Key(at, k1381);
        match k1381.as_str() {
            "caller" => {
                check_node_instance_key(x1382, at1383)?;
            }
            "commit" => {
                check_disk_version_commit_request(x1382, at1383)?;
            }
            _ => {
                return at1383.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "left_out"), at, "missing field left_out")?;
    for (k1384, x1385) in v.as_object().into_iter().flatten() {
        let at1386 = &At::Key(at, k1384);
        match k1384.as_str() {
            "templates" => {
                refuse(!(x1385.is_array()), at1386, "not array")?;
                refuse(items_above(x1385, 1024), at1386, "more than 1024 items")?;
                for (i, x1387) in x1385.as_array().into_iter().flatten().enumerate() {
                    let at1388 = &At::Index(at1386, i);
                    check_registered_template_ref(x1387, at1388)?;
                }
            }
            "left_out" => {
                refuse(!(is_integer(x1385)), at1386, "not integer")?;
                refuse(below(x1385, 0), at1386, "below 0")?;
            }
            _ => {
                return at1386.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1389, x1390) in v.as_object().into_iter().flatten() {
        let at1391 = &At::Key(at, k1389);
        match k1389.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1390, at1391)?;
            }
            "recovery" => {
                check_handoff_recovery(x1390, at1391)?;
            }
            _ => {
                return at1391.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1392, x1393) in v.as_object().into_iter().flatten() {
        let at1394 = &At::Key(at, k1392);
        match k1392.as_str() {
            "caller" => {
                check_node_instance_key(x1393, at1394)?;
            }
            "request" => {
                check_handoff_commit_request(x1393, at1394)?;
            }
            _ => {
                return at1394.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1395, x1396) in v.as_object().into_iter().flatten() {
        let at1397 = &At::Key(at, k1395);
        match k1395.as_str() {
            "caller" => {
                check_node_instance_key(x1396, at1397)?;
            }
            "commit" => {
                check_replica_commit_request(x1396, at1397)?;
            }
            _ => {
                return at1397.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1398, x1399) in v.as_object().into_iter().flatten() {
        let at1400 = &At::Key(at, k1398);
        match k1398.as_str() {
            "caller" => {
                check_node_instance_key(x1399, at1400)?;
            }
            "release" => {
                check_replica_release_request(x1399, at1400)?;
            }
            _ => {
                return at1400.fail("unknown field");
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
    for (k1401, x1402) in v.as_object().into_iter().flatten() {
        let at1403 = &At::Key(at, k1401);
        match k1401.as_str() {
            "reader" => {
                check_tenant_id(x1402, at1403)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1402, at1403).is_ok())
                    + usize::from(x1402.is_null());
                refuse(
                    matched != 1,
                    at1403,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1402.is_boolean()), at1403, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1402.is_boolean()), at1403, "not boolean")?;
            }
            _ => {
                return at1403.fail("unknown field");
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
    for (k1404, x1405) in v.as_object().into_iter().flatten() {
        let at1406 = &At::Key(at, k1404);
        match k1404.as_str() {
            "templates" => {
                refuse(!(x1405.is_array()), at1406, "not array")?;
                for (i, x1407) in x1405.as_array().into_iter().flatten().enumerate() {
                    let at1408 = &At::Index(at1406, i);
                    check_store_template_record(x1407, at1408)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1405, at1406).is_ok())
                    + usize::from(x1405.is_null());
                refuse(
                    matched != 1,
                    at1406,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1406.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1409, x1410) in v.as_object().into_iter().flatten() {
        let at1411 = &At::Key(at, k1409);
        match k1409.as_str() {
            "objects" => {
                refuse(!(x1410.is_array()), at1411, "not array")?;
                refuse(items_below(x1410, 1), at1411, "fewer than 1 items")?;
                refuse(items_above(x1410, 64), at1411, "more than 64 items")?;
                for (i, x1412) in x1410.as_array().into_iter().flatten().enumerate() {
                    let at1413 = &At::Index(at1411, i);
                    check_origin_object_name(x1412, at1413)?;
                }
            }
            _ => {
                return at1411.fail("unknown field");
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
    for (k1414, x1415) in v.as_object().into_iter().flatten() {
        let at1416 = &At::Key(at, k1414);
        match k1414.as_str() {
            "runtime" => {
                check_template_runtime(x1415, at1416)?;
            }
            "artifact_id" => {
                check_artifact_id(x1415, at1416)?;
            }
            "owner" => {
                check_tenant_id(x1415, at1416)?;
            }
            "name" => {
                refuse(!(x1415.is_string()), at1416, "not string")?;
                refuse(
                    !fits(&RE_25, x1415),
                    at1416,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 1), at1416, "below 1")?;
                refuse(above(x1415, 4294967295), at1416, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1415, at1416)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1415, at1416)?;
            }
            "origin" => {
                refuse(!(x1415.is_string()), at1416, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1415.is_string()), at1416, "not string")?;
                refuse(chars_below(x1415, 1), at1416, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1415.is_array()), at1416, "not array")?;
                refuse(items_above(x1415, 4096), at1416, "more than 4096 items")?;
                for (i, x1417) in x1415.as_array().into_iter().flatten().enumerate() {
                    let at1418 = &At::Index(at1416, i);
                    check_object_copy_ref(x1417, at1418)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1415.is_array()), at1416, "not array")?;
                refuse(items_above(x1415, 5), at1416, "more than 5 items")?;
                for (i, x1419) in x1415.as_array().into_iter().flatten().enumerate() {
                    let at1420 = &At::Index(at1416, i);
                    refuse(!(x1419.is_object()), at1420, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 0), at1416, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1415, at1416).is_ok())
                    + usize::from(x1415.is_null());
                refuse(
                    matched != 1,
                    at1416,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1415.is_boolean()), at1416, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1415.is_boolean()), at1416, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
            }
            "created" => {
                refuse(!(x1415.is_boolean()), at1416, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1415, at1416).is_ok())
                    + usize::from(x1415.is_null());
                refuse(
                    matched != 1,
                    at1416,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1415.is_array()), at1416, "not array")?;
                refuse(items_above(x1415, 8), at1416, "more than 8 items")?;
                for (i, x1421) in x1415.as_array().into_iter().flatten().enumerate() {
                    let at1422 = &At::Index(at1416, i);
                    check_template_startup(x1421, at1422)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1415.is_array()), at1416, "not array")?;
                refuse(items_above(x1415, 8), at1416, "more than 8 items")?;
                for (i, x1423) in x1415.as_array().into_iter().flatten().enumerate() {
                    let at1424 = &At::Index(at1416, i);
                    check_internal_artifact_record(x1423, at1424)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1415.is_array()), at1416, "not array")?;
                refuse(items_above(x1415, 16), at1416, "more than 16 items")?;
                for (i, x1425) in x1415.as_array().into_iter().flatten().enumerate() {
                    let at1426 = &At::Index(at1416, i);
                    check_template_mount_slot(x1425, at1426)?;
                }
            }
            "tools" => {
                check_template_tools(x1415, at1416)?;
            }
            _ => {
                return at1416.fail("unknown field");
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
    for (k1427, x1428) in v.as_object().into_iter().flatten() {
        let at1429 = &At::Key(at, k1427);
        match k1427.as_str() {
            "runtime" => {
                check_template_runtime(x1428, at1429)?;
            }
            "artifact_id" => {
                check_artifact_id(x1428, at1429)?;
            }
            "owner" => {
                check_tenant_id(x1428, at1429)?;
            }
            "name" => {
                refuse(!(x1428.is_string()), at1429, "not string")?;
                refuse(
                    !fits(&RE_25, x1428),
                    at1429,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1428.is_string()), at1429, "not string")?;
            }
            "backend" => {
                check_node_backend(x1428, at1429)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1428, at1429)?;
            }
            "origin" => {
                refuse(!(x1428.is_string()), at1429, "not string")?;
                refuse(chars_below(x1428, 1), at1429, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1428, 128),
                    at1429,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1428.is_string()), at1429, "not string")?;
                refuse(chars_below(x1428, 1), at1429, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_above(x1428, 4096), at1429, "more than 4096 items")?;
                refuse(!unique(x1428), at1429, "items repeat")?;
                for (i, x1430) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1431 = &At::Index(at1429, i);
                    check_manifest_digest(x1430, at1431)?;
                }
            }
            "copies" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_above(x1428, 4096), at1429, "more than 4096 items")?;
                for (i, x1432) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1433 = &At::Index(at1429, i);
                    check_object_copy_ref(x1432, at1433)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_above(x1428, 5), at1429, "more than 5 items")?;
                for (i, x1434) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1435 = &At::Index(at1429, i);
                    refuse(!(x1434.is_object()), at1435, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1428)), at1429, "not integer")?;
                refuse(below(x1428, 0), at1429, "below 0")?;
            }
            "grants" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_above(x1428, 1024), at1429, "more than 1024 items")?;
                refuse(!unique(x1428), at1429, "items repeat")?;
                for (i, x1436) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1437 = &At::Index(at1429, i);
                    check_tenant_id(x1436, at1437)?;
                }
            }
            "start" => {
                check_template_start(x1428, at1429)?;
            }
            "startup" => {
                check_template_startup(x1428, at1429)?;
            }
            "mount_slots" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_above(x1428, 16), at1429, "more than 16 items")?;
                for (i, x1438) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1439 = &At::Index(at1429, i);
                    check_template_mount_slot(x1438, at1439)?;
                }
            }
            "verified" => {
                refuse(!(x1428.is_array()), at1429, "not array")?;
                refuse(items_above(x1428, 64), at1429, "more than 64 items")?;
                refuse(!unique(x1428), at1429, "items repeat")?;
                for (i, x1440) in x1428.as_array().into_iter().flatten().enumerate() {
                    let at1441 = &At::Index(at1429, i);
                    check_origin_object_name(x1440, at1441)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1428, at1429)?;
            }
            "tools_release" => {
                check_tools_release_name(x1428, at1429)?;
            }
            _ => {
                return at1429.fail("unknown field");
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
    for (k1442, x1443) in v.as_object().into_iter().flatten() {
        let at1444 = &At::Key(at, k1442);
        match k1442.as_str() {
            "owner" => {
                check_tenant_id(x1443, at1444)?;
            }
            "template" => {
                check_artifact_id(x1443, at1444)?;
            }
            "startup" => {
                check_template_startup(x1443, at1444)?;
            }
            _ => {
                return at1444.fail("unknown field");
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
    for (k1445, x1446) in v.as_object().into_iter().flatten() {
        let at1447 = &At::Key(at, k1445);
        match k1445.as_str() {
            "owner" => {
                check_tenant_id(x1446, at1447)?;
            }
            "name" => {
                refuse(!(x1446.is_string()), at1447, "not string")?;
            }
            "mark" => {
                refuse(!(is_integer(x1446)), at1447, "not integer")?;
                refuse(below(x1446, 1), at1447, "below 1")?;
            }
            _ => {
                return at1447.fail("unknown field");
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
    for (k1448, x1449) in v.as_object().into_iter().flatten() {
        let at1450 = &At::Key(at, k1448);
        match k1448.as_str() {
            "id" => {
                check_artifact_id(x1449, at1450)?;
            }
            "tenant_id" => {
                check_tenant_id(x1449, at1450)?;
            }
            "state" => {
                check_store_toolkit_state(x1449, at1450)?;
            }
            "description" => {
                refuse(!(x1449.is_string()), at1450, "not string")?;
                refuse(
                    chars_above(x1449, 1024),
                    at1450,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1449, at1450)?;
            }
            "pushed" => {
                refuse(!(x1449.is_boolean()), at1450, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1449, at1450)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1449)), at1450, "not integer")?;
                refuse(below(x1449, 1), at1450, "below 1")?;
            }
            "error" => {
                refuse(!(x1449.is_string()), at1450, "not string")?;
                refuse(
                    chars_above(x1449, 4096),
                    at1450,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1449, at1450)?;
            }
            "copy" => {
                refuse(!(x1449.is_string()), at1450, "not string")?;
                refuse(!fits(&RE_4, x1449), at1450, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1449)), at1450, "not integer")?;
            }
            _ => {
                return at1450.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1451, x1452) in v.as_object().into_iter().flatten() {
        let at1453 = &At::Key(at, k1451);
        match k1451.as_str() {
            "description" => {
                refuse(!(x1452.is_string()), at1453, "not string")?;
                refuse(
                    chars_above(x1452, 1024),
                    at1453,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1452, at1453)?;
            }
            "pushed" => {
                refuse(!(x1452.is_boolean()), at1453, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1452, at1453)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1452)), at1453, "not integer")?;
                refuse(below(x1452, 1), at1453, "below 1")?;
            }
            "origin" => {
                refuse(!(x1452.is_string()), at1453, "not string")?;
                refuse(chars_below(x1452, 1), at1453, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1452, 256),
                    at1453,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1452.is_string()), at1453, "not string")?;
                refuse(
                    chars_above(x1452, 4096),
                    at1453,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1453.fail("unknown field");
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
    for (k1454, x1455) in v.as_object().into_iter().flatten() {
        let at1456 = &At::Key(at, k1454);
        match k1454.as_str() {
            "epoch" => {
                check_feed_epoch(x1455, at1456)?;
            }
            "revision" => {
                refuse(!(is_integer(x1455)), at1456, "not integer")?;
                refuse(below(x1455, 0), at1456, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1455.is_array()), at1456, "not array")?;
                for (i, x1457) in x1455.as_array().into_iter().flatten().enumerate() {
                    let at1458 = &At::Index(at1456, i);
                    check_store_toolkit(x1457, at1458)?;
                }
            }
            "hosts" => {
                refuse(!(x1455.is_array()), at1456, "not array")?;
                refuse(items_above(x1455, 256), at1456, "more than 256 items")?;
                for (i, x1459) in x1455.as_array().into_iter().flatten().enumerate() {
                    let at1460 = &At::Index(at1456, i);
                    check_toolkit_host(x1459, at1460)?;
                }
            }
            _ => {
                return at1456.fail("unknown field");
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
    for (k1461, x1462) in v.as_object().into_iter().flatten() {
        let at1463 = &At::Key(at, k1461);
        match k1461.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1462, at1463).is_ok())
                    + usize::from(x1462.is_null());
                refuse(
                    matched != 1,
                    at1463,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1463.fail("unknown field");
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
    for (k1464, x1465) in v.as_object().into_iter().flatten() {
        let at1466 = &At::Key(at, k1464);
        match k1464.as_str() {
            "tenant_id" => {
                check_tenant_id(x1465, at1466)?;
            }
            "id" => {
                check_warm_profile_id(x1465, at1466)?;
            }
            "source" => {
                check_warm_source(x1465, at1466)?;
            }
            "count" => {
                refuse(!(is_integer(x1465)), at1466, "not integer")?;
                refuse(below(x1465, 1), at1466, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1465)), at1466, "not integer")?;
                refuse(below(x1465, 0), at1466, "below 0")?;
            }
            "network" => {
                check_network_input(x1465, at1466)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1465, at1466).is_ok())
                    + usize::from(x1465.is_null());
                refuse(
                    matched != 1,
                    at1466,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1465)), at1466, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1465)), at1466, "not integer")?;
            }
            _ => {
                return at1466.fail("unknown field");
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
    for (k1467, x1468) in v.as_object().into_iter().flatten() {
        let at1469 = &At::Key(at, k1467);
        match k1467.as_str() {
            "source" => {
                check_warm_source(x1468, at1469)?;
            }
            "count" => {
                refuse(!(is_integer(x1468)), at1469, "not integer")?;
                refuse(below(x1468, 1), at1469, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1468)), at1469, "not integer")?;
                refuse(below(x1468, 0), at1469, "below 0")?;
            }
            "network" => {
                check_network_input(x1468, at1469)?;
            }
            "budget" => {
                refuse(!(is_integer(x1468)), at1469, "not integer")?;
                refuse(below(x1468, 0), at1469, "below 0")?;
            }
            _ => {
                return at1469.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1470, x1471) in v.as_object().into_iter().flatten() {
        let at1472 = &At::Key(at, k1470);
        match k1470.as_str() {
            "kind" => {
                refuse(!(x1471.is_string()), at1472, "not string")?;
                refuse(
                    !(matches!(x1471.as_str(), Some("tcp"))),
                    at1472,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1471)), at1472, "not integer")?;
                refuse(below(x1471, 1), at1472, "below 1")?;
                refuse(above(x1471, 65535), at1472, "above 65535")?;
            }
            _ => {
                return at1472.fail("unknown field");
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
    for (k1473, x1474) in v.as_object().into_iter().flatten() {
        let at1475 = &At::Key(at, k1473);
        match k1473.as_str() {
            "epoch" => {
                check_feed_epoch(x1474, at1475)?;
            }
            "reset" => {
                refuse(!(x1474.is_boolean()), at1475, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1474)), at1475, "not integer")?;
                refuse(below(x1474, 0), at1475, "below 0")?;
            }
            "entries" => {
                refuse(!(x1474.is_array()), at1475, "not array")?;
                for (i, x1476) in x1474.as_array().into_iter().flatten().enumerate() {
                    let at1477 = &At::Index(at1475, i);
                    check_template_catalog_entry(x1476, at1477)?;
                }
            }
            "complete" => {
                refuse(!(x1474.is_boolean()), at1475, "not boolean")?;
            }
            _ => {
                return at1475.fail("unknown field");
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
    for (k1478, x1479) in v.as_object().into_iter().flatten() {
        let at1480 = &At::Key(at, k1478);
        match k1478.as_str() {
            "owner" => {
                check_tenant_id(x1479, at1480)?;
            }
            "name" => {
                refuse(!(x1479.is_string()), at1480, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1479, at1480)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1479, at1480).is_ok())
                    + usize::from(x1479.is_null());
                refuse(
                    matched != 1,
                    at1480,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1480.fail("unknown field");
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
    for (k1481, x1482) in v.as_object().into_iter().flatten() {
        let at1483 = &At::Key(at, k1481);
        match k1481.as_str() {
            "epoch" => {
                check_feed_epoch(x1482, at1483)?;
            }
            "generation" => {
                refuse(!(is_integer(x1482)), at1483, "not integer")?;
                refuse(below(x1482, 0), at1483, "below 0")?;
            }
            "entries" => {
                refuse(!(x1482.is_array()), at1483, "not array")?;
                for (i, x1484) in x1482.as_array().into_iter().flatten().enumerate() {
                    let at1485 = &At::Index(at1483, i);
                    check_template_catalog_entry(x1484, at1485)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1482, at1483).is_ok())
                    + usize::from(x1482.is_null());
                refuse(
                    matched != 1,
                    at1483,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1483.fail("unknown field");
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
    for (k1486, x1487) in v.as_object().into_iter().flatten() {
        let at1488 = &At::Key(at, k1486);
        match k1486.as_str() {
            "record" => {
                check_store_template_record(x1487, at1488)?;
            }
            "published" => {
                refuse(!(x1487.is_boolean()), at1488, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1487.is_array()), at1488, "not array")?;
                refuse(items_above(x1487, 1024), at1488, "more than 1024 items")?;
                for (i, x1489) in x1487.as_array().into_iter().flatten().enumerate() {
                    let at1490 = &At::Index(at1488, i);
                    check_tenant_id(x1489, at1490)?;
                }
            }
            "ready" => {
                refuse(!(x1487.is_boolean()), at1488, "not boolean")?;
            }
            _ => {
                return at1488.fail("unknown field");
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
    for (k1491, x1492) in v.as_object().into_iter().flatten() {
        let at1493 = &At::Key(at, k1491);
        match k1491.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1492)), at1493, "not integer")?;
                refuse(below(x1492, 1), at1493, "below 1")?;
            }
            "physical_sector_bytes" => {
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
    for (k1494, x1495) in v.as_object().into_iter().flatten() {
        let at1496 = &At::Key(at, k1494);
        match k1494.as_str() {
            "sha256" => {
                refuse(!(x1495.is_string()), at1496, "not string")?;
                refuse(!fits(&RE_1, x1495), at1496, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1495)), at1496, "not integer")?;
                refuse(below(x1495, 1), at1496, "below 1")?;
            }
            _ => {
                return at1496.fail("unknown field");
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
    for (k1497, x1498) in v.as_object().into_iter().flatten() {
        let at1499 = &At::Key(at, k1497);
        match k1497.as_str() {
            "kind" => {
                refuse(!(x1498.is_string()), at1499, "not string")?;
                refuse(
                    !(matches!(x1498.as_str(), Some("uefi"))),
                    at1499,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1498, at1499)?;
            }
            "firmware_state" => {
                refuse(!(x1498.is_string()), at1499, "not string")?;
                refuse(
                    !(matches!(x1498.as_str(), Some("volatile"))),
                    at1499,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1498, at1499)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1498, at1499)?;
            }
            _ => {
                return at1499.fail("unknown field");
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
    for (k1500, x1501) in v.as_object().into_iter().flatten() {
        let at1502 = &At::Key(at, k1500);
        match k1500.as_str() {
            "action" => {
                check_template_hook_action(x1501, at1502)?;
            }
            "mode" => {
                check_template_hook_mode(x1501, at1502)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1501, at1502)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1501)), at1502, "not integer")?;
                refuse(below(x1501, 100), at1502, "below 100")?;
                refuse(above(x1501, 600000), at1502, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1501, at1502)?;
            }
            _ => {
                return at1502.fail("unknown field");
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
    for (k1503, x1504) in v.as_object().into_iter().flatten() {
        let at1505 = &At::Key(at, k1503);
        match k1503.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1504, at1505)?;
            }
            "after_restore" => {
                check_template_hook(x1504, at1505)?;
            }
            _ => {
                return at1505.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1506, x1507) in v.as_object().into_iter().flatten() {
        let at1508 = &At::Key(at, k1506);
        match k1506.as_str() {
            "kind" => {
                refuse(!(x1507.is_string()), at1508, "not string")?;
                refuse(
                    !(matches!(x1507.as_str(), Some("linux_kernel"))),
                    at1508,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1508.fail("unknown field");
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
    for (k1509, x1510) in v.as_object().into_iter().flatten() {
        let at1511 = &At::Key(at, k1509);
        match k1509.as_str() {
            "probe" => {
                check_template_liveness_probe(x1510, at1511)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1510)), at1511, "not integer")?;
                refuse(below(x1510, 1000), at1511, "below 1000")?;
                refuse(above(x1510, 600000), at1511, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1510)), at1511, "not integer")?;
                refuse(below(x1510, 100), at1511, "below 100")?;
                refuse(above(x1510, 60000), at1511, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1510)), at1511, "not integer")?;
                refuse(below(x1510, 1), at1511, "below 1")?;
                refuse(above(x1510, 100), at1511, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1510)), at1511, "not integer")?;
                refuse(below(x1510, 0), at1511, "below 0")?;
                refuse(above(x1510, 3600000), at1511, "above 3600000")?;
            }
            _ => {
                return at1511.fail("unknown field");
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
    for (k1512, x1513) in v.as_object().into_iter().flatten() {
        let at1514 = &At::Key(at, k1512);
        match k1512.as_str() {
            "name" => {
                refuse(!(x1513.is_string()), at1514, "not string")?;
                refuse(chars_above(x1513, 32), at1514, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x1513),
                    at1514,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1513.is_string()), at1514, "not string")?;
                refuse(chars_below(x1513, 2), at1514, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1513, 4096),
                    at1514,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1513.is_string()), at1514, "not string")?;
                refuse(chars_above(x1513, 64), at1514, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x1513),
                    at1514,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1513.is_string()), at1514, "not string")?;
                refuse(chars_below(x1513, 1), at1514, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1513, 256),
                    at1514,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1513, at1514)?;
            }
            "required" => {
                refuse(!(x1513.is_boolean()), at1514, "not boolean")?;
            }
            _ => {
                return at1514.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1515, x1516) in v.as_object().into_iter().flatten() {
        let at1517 = &At::Key(at, k1515);
        match k1515.as_str() {
            "os" => {
                refuse(!(x1516.is_string()), at1517, "not string")?;
                refuse(
                    !(matches!(
                        x1516.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1517,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1516.is_string()), at1517, "not string")?;
                refuse(
                    !(matches!(x1516.as_str(), Some("x86_64" | "aarch64"))),
                    at1517,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1517.fail("unknown field");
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
    for (k1518, x1519) in v.as_object().into_iter().flatten() {
        let at1520 = &At::Key(at, k1518);
        match k1518.as_str() {
            "request" => {
                check_node_template_publish_request(x1519, at1520)?;
            }
            "backend" => {
                check_node_backend(x1519, at1520)?;
            }
            "name" => {
                refuse(!(x1519.is_string()), at1520, "not string")?;
                refuse(
                    !fits(&RE_25, x1519),
                    at1520,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1519, at1520)?;
            }
            "grants" => {
                refuse(!(x1519.is_array()), at1520, "not array")?;
                refuse(items_above(x1519, 1024), at1520, "more than 1024 items")?;
                refuse(!unique(x1519), at1520, "items repeat")?;
                for (i, x1521) in x1519.as_array().into_iter().flatten().enumerate() {
                    let at1522 = &At::Index(at1520, i);
                    check_tenant_id(x1521, at1522)?;
                }
            }
            "start" => {
                check_template_start(x1519, at1520)?;
            }
            "startup" => {
                check_published_startup_plan(x1519, at1520)?;
            }
            _ => {
                return at1520.fail("unknown field");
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
    for (k1523, x1524) in v.as_object().into_iter().flatten() {
        let at1525 = &At::Key(at, k1523);
        match k1523.as_str() {
            "probe" => {
                check_readiness_probe(x1524, at1525)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1524)), at1525, "not integer")?;
                refuse(below(x1524, 100), at1525, "below 100")?;
                refuse(above(x1524, 60000), at1525, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1524)), at1525, "not integer")?;
                refuse(below(x1524, 1), at1525, "below 1")?;
                refuse(above(x1524, 1800), at1525, "above 1800")?;
            }
            _ => {
                return at1525.fail("unknown field");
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
    for (k1526, x1527) in v.as_object().into_iter().flatten() {
        let at1528 = &At::Key(at, k1526);
        match k1526.as_str() {
            "platform" => {
                check_template_platform(x1527, at1528)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1527, at1528).is_ok())
                    + usize::from(check_template_firmware_boot(x1527, at1528).is_ok());
                refuse(
                    matched != 1,
                    at1528,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1528.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1529, x1530) in v.as_object().into_iter().flatten() {
        let at1531 = &At::Key(at, k1529);
        match k1529.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1530.is_boolean()), at1531, "not boolean")?;
            }
            _ => {
                return at1531.fail("unknown field");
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
    for (k1532, x1533) in v.as_object().into_iter().flatten() {
        let at1534 = &At::Key(at, k1532);
        match k1532.as_str() {
            "stop" => {
                check_application_stop(x1533, at1534)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 0), at1534, "below 0")?;
                refuse(above(x1533, 4294967294), at1534, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1533.is_array()), at1534, "not array")?;
                refuse(items_below(x1533, 1), at1534, "fewer than 1 items")?;
                refuse(items_above(x1533, 256), at1534, "more than 256 items")?;
                for (i, x1535) in x1533.as_array().into_iter().flatten().enumerate() {
                    let at1536 = &At::Index(at1534, i);
                    refuse(!(x1535.is_string()), at1536, "not string")?;
                    refuse(chars_below(x1535, 1), at1536, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1535, 4096),
                        at1536,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1533.is_object()), at1534, "not object")?;
                refuse(fields_above(x1533, 128), at1534, "more than 128 fields")?;
                for (k1537, x1538) in x1533.as_object().into_iter().flatten() {
                    let at1539 = &At::Key(at1534, k1537);
                    refuse(!(x1538.is_string()), at1539, "not string")?;
                    refuse(
                        chars_above(x1538, 32768),
                        at1539,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1533, at1534).is_ok())
                    + usize::from(x1533.is_null());
                refuse(
                    matched != 1,
                    at1534,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1533, at1534).is_ok())
                    + usize::from(x1533.is_null());
                refuse(
                    matched != 1,
                    at1534,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1533, at1534)?;
            }
            "liveness" => {
                check_template_liveness(x1533, at1534)?;
            }
            "restart" => {
                check_template_restart(x1533, at1534)?;
            }
            "envd" => {
                refuse(!(x1533.is_boolean()), at1534, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1533.is_boolean()), at1534, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1533, at1534)?;
            }
            "disk_atime" => {
                check_disk_atime(x1533, at1534)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1533)), at1534, "not integer")?;
                refuse(below(x1533, 1), at1534, "below 1")?;
                refuse(above(x1533, 1048576), at1534, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1533, at1534)?;
            }
            _ => {
                return at1534.fail("unknown field");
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
    for (k1540, x1541) in v.as_object().into_iter().flatten() {
        let at1542 = &At::Key(at, k1540);
        match k1540.as_str() {
            "sentry" => {
                check_template_sentry_options(x1541, at1542)?;
            }
            "disk_atime" => {
                check_disk_atime(x1541, at1542)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1541)), at1542, "not integer")?;
                refuse(below(x1541, 1), at1542, "below 1")?;
                refuse(above(x1541, 1048576), at1542, "above 1048576")?;
            }
            "before_checkpoint" => {
                refuse(!(x1541.is_boolean()), at1542, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x1541.is_boolean()), at1542, "not boolean")?;
            }
            _ => {
                return at1542.fail("unknown field");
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
    for (k1543, x1544) in v.as_object().into_iter().flatten() {
        let at1545 = &At::Key(at, k1543);
        match k1543.as_str() {
            "artifact_id" => {
                check_artifact_id(x1544, at1545)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1544)), at1545, "not integer")?;
                refuse(below(x1544, 1), at1545, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1544)), at1545, "not integer")?;
                refuse(below(x1544, 128), at1545, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1544, at1545)?;
            }
            "class" => {
                check_node_class(x1544, at1545)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1544.is_string()), at1545, "not string")?;
                refuse(
                    !fits(&RE_3, x1544),
                    at1545,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1544)), at1545, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1544, at1545)?;
            }
            _ => {
                return at1545.fail("unknown field");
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
    for (k1546, x1547) in v.as_object().into_iter().flatten() {
        let at1548 = &At::Key(at, k1546);
        match k1546.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1547)), at1548, "not integer")?;
                refuse(below(x1547, 1), at1548, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1547)), at1548, "not integer")?;
                refuse(below(x1547, 1), at1548, "below 1")?;
            }
            "refused" => {
                refuse(!(x1547.is_array()), at1548, "not array")?;
                refuse(items_above(x1547, 1024), at1548, "more than 1024 items")?;
                for (i, x1549) in x1547.as_array().into_iter().flatten().enumerate() {
                    let at1550 = &At::Index(at1548, i);
                    check_template_target_refusal(x1549, at1550)?;
                }
            }
            _ => {
                return at1548.fail("unknown field");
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
    for (k1551, x1552) in v.as_object().into_iter().flatten() {
        let at1553 = &At::Key(at, k1551);
        match k1551.as_str() {
            "fence" => {
                refuse(!(is_integer(x1552)), at1553, "not integer")?;
                refuse(below(x1552, 1), at1553, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1552)), at1553, "not integer")?;
                refuse(below(x1552, 1), at1553, "below 1")?;
            }
            "templates" => {
                refuse(!(x1552.is_array()), at1553, "not array")?;
                refuse(items_above(x1552, 1024), at1553, "more than 1024 items")?;
                for (i, x1554) in x1552.as_array().into_iter().flatten().enumerate() {
                    let at1555 = &At::Index(at1553, i);
                    check_registered_template_ref(x1554, at1555)?;
                }
            }
            "toolkits" => {
                refuse(!(x1552.is_array()), at1553, "not array")?;
                refuse(items_above(x1552, 8192), at1553, "more than 8192 items")?;
                for (i, x1556) in x1552.as_array().into_iter().flatten().enumerate() {
                    let at1557 = &At::Index(at1553, i);
                    check_pushed_toolkit(x1556, at1557)?;
                }
            }
            "tools" => {
                refuse(!(x1552.is_array()), at1553, "not array")?;
                refuse(items_above(x1552, 256), at1553, "more than 256 items")?;
                for (i, x1558) in x1552.as_array().into_iter().flatten().enumerate() {
                    let at1559 = &At::Index(at1553, i);
                    check_tools_image(x1558, at1559)?;
                }
            }
            "kernels" => {
                refuse(!(x1552.is_array()), at1553, "not array")?;
                refuse(items_above(x1552, 256), at1553, "more than 256 items")?;
                for (i, x1560) in x1552.as_array().into_iter().flatten().enumerate() {
                    let at1561 = &At::Index(at1553, i);
                    check_tools_kernel(x1560, at1561)?;
                }
            }
            _ => {
                return at1553.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1562, x1563) in v.as_object().into_iter().flatten() {
        let at1564 = &At::Key(at, k1562);
        match k1562.as_str() {
            "artifact_id" => {
                check_artifact_id(x1563, at1564)?;
            }
            "reason" => {
                refuse(!(x1563.is_string()), at1564, "not string")?;
                refuse(
                    !(matches!(
                        x1563.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1564,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1564.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1565, x1566) in v.as_object().into_iter().flatten() {
        let at1567 = &At::Key(at, k1565);
        match k1565.as_str() {
            "release" => {
                check_tools_release_name(x1566, at1567)?;
            }
            "image" => {
                check_tools_image(x1566, at1567)?;
            }
            "kernel" => {
                check_tools_kernel(x1566, at1567)?;
            }
            _ => {
                return at1567.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1568, x1569) in v.as_object().into_iter().flatten() {
        let at1570 = &At::Key(at, k1568);
        match k1568.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1569)), at1570, "not integer")?;
                refuse(below(x1569, 1), at1570, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1569)), at1570, "not integer")?;
                refuse(below(x1569, 1), at1570, "below 1")?;
            }
            _ => {
                return at1570.fail("unknown field");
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
    for (k1571, x1572) in v.as_object().into_iter().flatten() {
        let at1573 = &At::Key(at, k1571);
        match k1571.as_str() {
            "tenant_id" => {
                check_tenant_id(x1572, at1573)?;
            }
            "archived" => {
                refuse(!(is_integer(x1572)), at1573, "not integer")?;
                refuse(below(x1572, 1), at1573, "below 1")?;
            }
            _ => {
                return at1573.fail("unknown field");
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
    for (k1574, x1575) in v.as_object().into_iter().flatten() {
        let at1576 = &At::Key(at, k1574);
        match k1574.as_str() {
            "tenant_id" => {
                check_tenant_id(x1575, at1576)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1575, at1576)?;
            }
            "revoked" => {
                refuse(!(x1575.is_boolean()), at1576, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1575, at1576)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1575, at1576)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1575.is_number()), at1576, "not number")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1575, at1576)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1575, at1576)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 1), at1576, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 1), at1576, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 1), at1576, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1575, at1576)?;
            }
            "max_class" => {
                check_sandbox_class(x1575, at1576)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1575, at1576)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1575, at1576)?;
            }
            "virt" => {
                check_tenant_virt(x1575, at1576)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1575, at1576)?;
            }
            "data_disk_gib_max" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "disk_version_keep_last_count" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
                refuse(above(x1575, 4294967295), at1576, "above 4294967295")?;
            }
            "durable_disk_version_gib_max" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "durable_disk_version_max" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 0), at1576, "below 0")?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
                refuse(below(x1575, 1), at1576, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1575)), at1576, "not integer")?;
            }
            _ => {
                return at1576.fail("unknown field");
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
    for (k1577, x1578) in v.as_object().into_iter().flatten() {
        let at1579 = &At::Key(at, k1577);
        match k1577.as_str() {
            "epoch" => {
                check_feed_epoch(x1578, at1579)?;
            }
            "revision" => {
                refuse(!(is_integer(x1578)), at1579, "not integer")?;
                refuse(below(x1578, 0), at1579, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1578)), at1579, "not integer")?;
                refuse(below(x1578, 0), at1579, "below 0")?;
            }
            "policies" => {
                refuse(!(x1578.is_array()), at1579, "not array")?;
                for (i, x1580) in x1578.as_array().into_iter().flatten().enumerate() {
                    let at1581 = &At::Index(at1579, i);
                    check_tenant_policy(x1580, at1581)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1578.is_array()), at1579, "not array")?;
                for (i, x1582) in x1578.as_array().into_iter().flatten().enumerate() {
                    let at1583 = &At::Index(at1579, i);
                    check_store_warm_profile(x1582, at1583)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1578.is_array()), at1579, "not array")?;
                for (i, x1584) in x1578.as_array().into_iter().flatten().enumerate() {
                    let at1585 = &At::Index(at1579, i);
                    check_warm_template_view(x1584, at1585)?;
                }
            }
            _ => {
                return at1579.fail("unknown field");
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
    for (k1586, x1587) in v.as_object().into_iter().flatten() {
        let at1588 = &At::Key(at, k1586);
        match k1586.as_str() {
            "tenant_id" => {
                check_tenant_id(x1587, at1588)?;
            }
            "name" => {
                check_tenant_name(x1587, at1588)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1587)), at1588, "not integer")?;
            }
            _ => {
                return at1588.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1589, x1590) in v.as_object().into_iter().flatten() {
        let at1591 = &At::Key(at, k1589);
        match k1589.as_str() {
            "name" => {
                check_tenant_name(x1590, at1591)?;
            }
            _ => {
                return at1591.fail("unknown field");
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
    for (k1592, x1593) in v.as_object().into_iter().flatten() {
        let at1594 = &At::Key(at, k1592);
        match k1592.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1593) || x1593.is_null()),
                    at1594,
                    "not integer or null",
                )?;
                refuse(below(x1593, 1), at1594, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1593) || x1593.is_null()),
                    at1594,
                    "not integer or null",
                )?;
                refuse(below(x1593, 1), at1594, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1593)), at1594, "not integer")?;
                refuse(below(x1593, 1), at1594, "below 1")?;
                refuse(above(x1593, 3600), at1594, "above 3600")?;
            }
            _ => {
                return at1594.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1595, x1596) in v.as_object().into_iter().flatten() {
        let at1597 = &At::Key(at, k1595);
        match k1595.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1596, at1597)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1596, at1597)?;
            }
            _ => {
                return at1597.fail("unknown field");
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
    for (k1598, x1599) in v.as_object().into_iter().flatten() {
        let at1600 = &At::Key(at, k1598);
        match k1598.as_str() {
            "hosts" => {
                refuse(!(x1599.is_array()), at1600, "not array")?;
                refuse(items_above(x1599, 256), at1600, "more than 256 items")?;
                refuse(!unique(x1599), at1600, "items repeat")?;
                for (i, x1601) in x1599.as_array().into_iter().flatten().enumerate() {
                    let at1602 = &At::Index(at1600, i);
                    check_toolkit_host(x1601, at1602)?;
                }
            }
            _ => {
                return at1600.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1603, x1604) in v.as_object().into_iter().flatten() {
        let at1605 = &At::Key(at, k1603);
        match k1603.as_str() {
            "tenant_id" => {
                check_tenant_id(x1604, at1605)?;
            }
            "pushed" => {
                refuse(!(x1604.is_boolean()), at1605, "not boolean")?;
            }
            _ => {
                return at1605.fail("unknown field");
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
    for (k1606, x1607) in v.as_object().into_iter().flatten() {
        let at1608 = &At::Key(at, k1606);
        match k1606.as_str() {
            "operation_id" => {
                check_operation_id(x1607, at1608)?;
            }
            "holder" => {
                refuse(!(x1607.is_string()), at1608, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1607)), at1608, "not integer")?;
                refuse(below(x1607, 1), at1608, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1607, at1608)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1607)), at1608, "not integer")?;
                refuse(below(x1607, 1), at1608, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1607, at1608)?;
            }
            "origin" => {
                refuse(!(x1607.is_string()), at1608, "not string")?;
                refuse(chars_below(x1607, 1), at1608, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1607, 256),
                    at1608,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1608.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1609, x1610) in v.as_object().into_iter().flatten() {
        let at1611 = &At::Key(at, k1609);
        match k1609.as_str() {
            "description" => {
                refuse(!(x1610.is_string()), at1611, "not string")?;
                refuse(
                    chars_above(x1610, 1024),
                    at1611,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1610, at1611)?;
            }
            "pushed" => {
                refuse(!(x1610.is_boolean()), at1611, "not boolean")?;
            }
            _ => {
                return at1611.fail("unknown field");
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
    for (k1612, x1613) in v.as_object().into_iter().flatten() {
        let at1614 = &At::Key(at, k1612);
        match k1612.as_str() {
            "system" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(
                    !(matches!(x1613.as_str(), Some("linux" | "windows" | "macos"))),
                    at1614,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(
                    !(matches!(x1613.as_str(), Some("x86_64" | "aarch64"))),
                    at1614,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(
                    !(matches!(x1613.as_str(), Some("plain" | "envd" | "agent"))),
                    at1614,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1613, at1614)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1613)), at1614, "not integer")?;
                refuse(below(x1613, 1), at1614, "below 1")?;
            }
            "format" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(
                    !(matches!(x1613.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1614,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(
                    !fits(&RE_6, x1613),
                    at1614,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1613, at1614)?;
            }
            "envd_version" => {
                check_envd_version(x1613, at1614)?;
            }
            "envd_commit" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(
                    !fits(&RE_28, x1613),
                    at1614,
                    "does not match ^[0-9a-f]{40}$",
                )?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1613)), at1614, "not integer")?;
                refuse(below(x1613, 1), at1614, "below 1")?;
            }
            "copy" => {
                refuse(!(x1613.is_string()), at1614, "not string")?;
                refuse(!fits(&RE_4, x1613), at1614, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1614.fail("unknown field");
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
    for (k1615, x1616) in v.as_object().into_iter().flatten() {
        let at1617 = &At::Key(at, k1615);
        match k1615.as_str() {
            "architecture" => {
                refuse(!(x1616.is_string()), at1617, "not string")?;
                refuse(
                    !(matches!(x1616.as_str(), Some("x86_64" | "aarch64"))),
                    at1617,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1616.is_string()), at1617, "not string")?;
                refuse(
                    !(matches!(x1616.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1617,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1616, at1617)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1616)), at1617, "not integer")?;
                refuse(below(x1616, 1), at1617, "below 1")?;
            }
            "release" => {
                refuse(!(x1616.is_string()), at1617, "not string")?;
                refuse(chars_below(x1616, 1), at1617, "shorter than 1 characters")?;
                refuse(chars_above(x1616, 64), at1617, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_29, x1616),
                    at1617,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1616)), at1617, "not integer")?;
                refuse(below(x1616, 1), at1617, "below 1")?;
            }
            "copy" => {
                refuse(!(x1616.is_string()), at1617, "not string")?;
                refuse(!fits(&RE_4, x1616), at1617, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1617.fail("unknown field");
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
    for (k1618, x1619) in v.as_object().into_iter().flatten() {
        let at1620 = &At::Key(at, k1618);
        match k1618.as_str() {
            "name" => {
                check_tools_release_name(x1619, at1620)?;
            }
            "state" => {
                check_tools_release_state(x1619, at1620)?;
            }
            "images" => {
                refuse(!(x1619.is_array()), at1620, "not array")?;
                refuse(items_below(x1619, 1), at1620, "fewer than 1 items")?;
                refuse(items_above(x1619, 16), at1620, "more than 16 items")?;
                for (i, x1621) in x1619.as_array().into_iter().flatten().enumerate() {
                    let at1622 = &At::Index(at1620, i);
                    check_tools_image(x1621, at1622)?;
                }
            }
            "kernels" => {
                refuse(!(x1619.is_array()), at1620, "not array")?;
                refuse(items_above(x1619, 8), at1620, "more than 8 items")?;
                for (i, x1623) in x1619.as_array().into_iter().flatten().enumerate() {
                    let at1624 = &At::Index(at1620, i);
                    check_tools_kernel(x1623, at1624)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1619)), at1620, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1619)), at1620, "not integer")?;
                refuse(below(x1619, 1), at1620, "below 1")?;
            }
            _ => {
                return at1620.fail("unknown field");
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
    for (k1625, x1626) in v.as_object().into_iter().flatten() {
        let at1627 = &At::Key(at, k1625);
        match k1625.as_str() {
            "origin_id" => {
                check_origin_id(x1626, at1627)?;
            }
            "images" => {
                refuse(!(x1626.is_array()), at1627, "not array")?;
                refuse(items_below(x1626, 1), at1627, "fewer than 1 items")?;
                refuse(items_above(x1626, 16), at1627, "more than 16 items")?;
                for (i, x1628) in x1626.as_array().into_iter().flatten().enumerate() {
                    let at1629 = &At::Index(at1627, i);
                    check_tools_image(x1628, at1629)?;
                }
            }
            "kernels" => {
                refuse(!(x1626.is_array()), at1627, "not array")?;
                refuse(items_above(x1626, 8), at1627, "more than 8 items")?;
                for (i, x1630) in x1626.as_array().into_iter().flatten().enumerate() {
                    let at1631 = &At::Index(at1627, i);
                    check_tools_kernel(x1630, at1631)?;
                }
            }
            _ => {
                return at1627.fail("unknown field");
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
    for (k1632, x1633) in v.as_object().into_iter().flatten() {
        let at1634 = &At::Key(at, k1632);
        match k1632.as_str() {
            "releases" => {
                refuse(!(x1633.is_array()), at1634, "not array")?;
                refuse(items_above(x1633, 4096), at1634, "more than 4096 items")?;
                for (i, x1635) in x1633.as_array().into_iter().flatten().enumerate() {
                    let at1636 = &At::Index(at1634, i);
                    check_tools_release(x1635, at1636)?;
                }
            }
            _ => {
                return at1634.fail("unknown field");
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
    for (k1637, x1638) in v.as_object().into_iter().flatten() {
        let at1639 = &At::Key(at, k1637);
        match k1637.as_str() {
            "operation_id" => {
                refuse(!(x1638.is_string()), at1639, "not string")?;
                refuse(!fits(&RE_4, x1638), at1639, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1638.is_string()), at1639, "not string")?;
                refuse(!fits(&RE_4, x1638), at1639, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1638)), at1639, "not integer")?;
                refuse(below(x1638, 0), at1639, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1638, at1639)?;
            }
            "env" => {
                refuse(!(x1638.is_object()), at1639, "not object")?;
                refuse(fields_above(x1638, 128), at1639, "more than 128 fields")?;
                for (k1640, x1641) in x1638.as_object().into_iter().flatten() {
                    let at1642 = &At::Key(at1639, k1640);
                    refuse(!(x1641.is_string()), at1642, "not string")?;
                    refuse(
                        chars_above(x1641, 32768),
                        at1642,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1638.is_array()), at1639, "not array")?;
                refuse(items_above(x1638, 128), at1639, "more than 128 items")?;
                refuse(!unique(x1638), at1639, "items repeat")?;
                for (i, x1643) in x1638.as_array().into_iter().flatten().enumerate() {
                    let at1644 = &At::Index(at1639, i);
                    refuse(!(x1643.is_string()), at1644, "not string")?;
                    refuse(
                        chars_above(x1643, 256),
                        at1644,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1638)), at1639, "not integer")?;
                refuse(below(x1638, 0), at1639, "below 0")?;
                refuse(above(x1638, 4294967294), at1639, "above 4294967294")?;
            }
            _ => {
                return at1639.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1645, x1646) in v.as_object().into_iter().flatten() {
        let at1647 = &At::Key(at, k1645);
        match k1645.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1646)), at1647, "not integer")?;
                refuse(below(x1646, 1), at1647, "below 1")?;
                refuse(above(x1646, 32), at1647, "above 32")?;
            }
            _ => {
                return at1647.fail("unknown field");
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
    for (k1648, x1649) in v.as_object().into_iter().flatten() {
        let at1650 = &At::Key(at, k1648);
        match k1648.as_str() {
            "tenant_id" => {
                check_tenant_id(x1649, at1650)?;
            }
            "operation_id" => {
                check_operation_id(x1649, at1650)?;
            }
            "source" => {
                check_warm_source(x1649, at1650)?;
            }
            "key" => {
                check_warm_key(x1649, at1650)?;
            }
            _ => {
                return at1650.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1651, x1652) in v.as_object().into_iter().flatten() {
        let at1653 = &At::Key(at, k1651);
        match k1651.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1652, at1653)?;
            }
            _ => {
                return at1653.fail("unknown field");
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
    for (k1654, x1655) in v.as_object().into_iter().flatten() {
        let at1656 = &At::Key(at, k1654);
        match k1654.as_str() {
            "reason" => {
                refuse(!(x1655.is_string()), at1656, "not string")?;
                refuse(
                    !(matches!(
                        x1655.as_str(),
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
                    at1656,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1655.is_string()), at1656, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1655)), at1656, "not integer")?;
            }
            _ => {
                return at1656.fail("unknown field");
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
    for (k1657, x1658) in v.as_object().into_iter().flatten() {
        let at1659 = &At::Key(at, k1657);
        match k1657.as_str() {
            "state" => {
                check_warm_resolution_state(x1658, at1659)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1658, at1659).is_ok())
                    + usize::from(x1658.is_null());
                refuse(
                    matched != 1,
                    at1659,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1658.is_string()), at1659, "not string")?;
            }
            _ => {
                return at1659.fail("unknown field");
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
    for (k1660, x1661) in v.as_object().into_iter().flatten() {
        let at1662 = &At::Key(at, k1660);
        match k1660.as_str() {
            "tenant_id" => {
                check_tenant_id(x1661, at1662)?;
            }
            "source" => {
                check_warm_source(x1661, at1662)?;
            }
            _ => {
                return at1662.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1663, x1664) in v.as_object().into_iter().flatten() {
        let at1665 = &At::Key(at, k1663);
        match k1663.as_str() {
            "kind" => {
                refuse(!(x1664.is_string()), at1665, "not string")?;
                refuse(
                    !(matches!(x1664.as_str(), Some("restore"))),
                    at1665,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1664.is_string()), at1665, "not string")?;
                refuse(chars_below(x1664, 1), at1665, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1664, 256),
                    at1665,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1665.fail("unknown field");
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
    for (k1666, x1667) in v.as_object().into_iter().flatten() {
        let at1668 = &At::Key(at, k1666);
        match k1666.as_str() {
            "tenant_id" => {
                check_tenant_id(x1667, at1668)?;
            }
            "sandbox_ids" => {
                refuse(!(x1667.is_array()), at1668, "not array")?;
                refuse(items_below(x1667, 1), at1668, "fewer than 1 items")?;
                refuse(items_above(x1667, 64), at1668, "more than 64 items")?;
                refuse(!unique(x1667), at1668, "items repeat")?;
                for (i, x1669) in x1667.as_array().into_iter().flatten().enumerate() {
                    let at1670 = &At::Index(at1668, i);
                    check_sandbox_id(x1669, at1670)?;
                }
            }
            _ => {
                return at1668.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1671, x1672) in v.as_object().into_iter().flatten() {
        let at1673 = &At::Key(at, k1671);
        match k1671.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1672, at1673)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1672, at1673)?;
            }
            _ => {
                return at1673.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1674, x1675) in v.as_object().into_iter().flatten() {
        let at1676 = &At::Key(at, k1674);
        match k1674.as_str() {
            "results" => {
                refuse(!(x1675.is_array()), at1676, "not array")?;
                for (i, x1677) in x1675.as_array().into_iter().flatten().enumerate() {
                    let at1678 = &At::Index(at1676, i);
                    check_warm_stock_kill_result(x1677, at1678)?;
                }
            }
            _ => {
                return at1676.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1679, x1680) in v.as_object().into_iter().flatten() {
        let at1681 = &At::Key(at, k1679);
        match k1679.as_str() {
            "sandboxes" => {
                refuse(!(x1680.is_array()), at1681, "not array")?;
                refuse(items_above(x1680, 1024), at1681, "more than 1024 items")?;
                for (i, x1682) in x1680.as_array().into_iter().flatten().enumerate() {
                    let at1683 = &At::Index(at1681, i);
                    check_warm_stock_listed(x1682, at1683)?;
                }
            }
            "truncated" => {
                refuse(!(x1680.is_boolean()), at1681, "not boolean")?;
            }
            _ => {
                return at1681.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1684, x1685) in v.as_object().into_iter().flatten() {
        let at1686 = &At::Key(at, k1684);
        match k1684.as_str() {
            "tenant_id" => {
                check_tenant_id(x1685, at1686)?;
            }
            "key" => {
                check_warm_key(x1685, at1686)?;
            }
            _ => {
                return at1686.fail("unknown field");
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
    for (k1687, x1688) in v.as_object().into_iter().flatten() {
        let at1689 = &At::Key(at, k1687);
        match k1687.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1688, at1689)?;
            }
            "node" => {
                check_node_id(x1688, at1689)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1688)), at1689, "not integer")?;
                refuse(below(x1688, 0), at1689, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1688.is_boolean()), at1689, "not boolean")?;
            }
            _ => {
                return at1689.fail("unknown field");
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
    for (k1690, x1691) in v.as_object().into_iter().flatten() {
        let at1692 = &At::Key(at, k1690);
        match k1690.as_str() {
            "tenant_id" => {
                check_tenant_id(x1691, at1692)?;
            }
            "template" => {
                refuse(!(x1691.is_string()), at1692, "not string")?;
                refuse(chars_below(x1691, 1), at1692, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1691, 256),
                    at1692,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1691, at1692)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1691, at1692).is_ok())
                    + usize::from(x1691.is_null());
                refuse(
                    matched != 1,
                    at1692,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1692.fail("unknown field");
            }
        }
    }
    Ok(())
}

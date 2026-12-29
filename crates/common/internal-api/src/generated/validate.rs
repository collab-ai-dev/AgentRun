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
        "NodeDurableVersion" => check_node_durable_version,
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
    "NodeDurableVersion",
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

impl Validated for models::NodeDurableVersion {
    const NAME: &'static str = "NodeDurableVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_node_durable_version(value, &At::Root)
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
            "durable" => {
                check_node_durable_version(x660, at661)?;
            }
            _ => {
                return at661.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_durable_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version_id"), at, "missing field version_id")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k662, x663) in v.as_object().into_iter().flatten() {
        let at664 = &At::Key(at, k662);
        match k662.as_str() {
            "version_id" => {
                check_disk_version_id(x663, at664)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x663)), at664, "not integer")?;
                refuse(below(x663, 1), at664, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x663, at664)?;
            }
            "document" => {
                check_manifest_digest(x663, at664)?;
            }
            "objects" => {
                refuse(!(x663.is_array()), at664, "not array")?;
                refuse(items_below(x663, 1), at664, "fewer than 1 items")?;
                refuse(items_above(x663, 65), at664, "more than 65 items")?;
                for (i, x665) in x663.as_array().into_iter().flatten().enumerate() {
                    let at666 = &At::Index(at664, i);
                    check_disk_version_object(x665, at666)?;
                }
            }
            _ => {
                return at664.fail("unknown field");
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
    for (k667, x668) in v.as_object().into_iter().flatten() {
        let at669 = &At::Key(at, k667);
        match k667.as_str() {
            "egress_mode" => {
                check_egress_mode(x668, at669)?;
            }
            "policy_digest" => {
                refuse(!(x668.is_string()), at669, "not string")?;
                refuse(
                    !fits(&RE_3, x668),
                    at669,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x668.is_array()), at669, "not array")?;
                refuse(!unique(x668), at669, "items repeat")?;
                for (i, x670) in x668.as_array().into_iter().flatten().enumerate() {
                    let at671 = &At::Index(at669, i);
                    check_node_network_requirement(x670, at671)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x668)), at669, "not integer")?;
                refuse(below(x668, 1), at669, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x668, at669)?;
            }
            "policy" => {
                check_network_policy_binding(x668, at669)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x668)), at669, "not integer")?;
                refuse(below(x668, 1), at669, "below 1")?;
            }
            "dns" => {
                check_network_dns(x668, at669)?;
            }
            _ => {
                return at669.fail("unknown field");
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
    for (k672, x673) in v.as_object().into_iter().flatten() {
        let at674 = &At::Key(at, k672);
        match k672.as_str() {
            "toolkit" => {
                check_artifact_id(x673, at674)?;
            }
            "name" => {
                refuse(!(x673.is_string()), at674, "not string")?;
                refuse(
                    !fits(&RE_11, x673),
                    at674,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x673, at674)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
                refuse(below(x673, 1), at674, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
                refuse(below(x673, 0), at674, "below 0")?;
                refuse(above(x673, 23), at674, "above 23")?;
            }
            "copy" => {
                refuse(!(x673.is_string()), at674, "not string")?;
                refuse(!fits(&RE_4, x673), at674, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at674.fail("unknown field");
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
    for (k675, x676) in v.as_object().into_iter().flatten() {
        let at677 = &At::Key(at, k675);
        match k675.as_str() {
            "tenant_id" => {
                check_tenant_id(x676, at677)?;
            }
            "toolkit" => {
                check_artifact_id(x676, at677)?;
            }
            "name" => {
                refuse(!(x676.is_string()), at677, "not string")?;
                refuse(
                    !fits(&RE_11, x676),
                    at677,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x676, at677)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x676)), at677, "not integer")?;
                refuse(below(x676, 1), at677, "below 1")?;
            }
            "copy" => {
                refuse(!(x676.is_string()), at677, "not string")?;
                refuse(!fits(&RE_4, x676), at677, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at677.fail("unknown field");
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
    for (k678, x679) in v.as_object().into_iter().flatten() {
        let at680 = &At::Key(at, k678);
        match k678.as_str() {
            "mutation" => {
                check_node_mutation_request(x679, at680)?;
            }
            "artifact_id" => {
                check_artifact_id(x679, at680)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x679)), at680, "not integer")?;
                refuse(below(x679, 0), at680, "below 0")?;
                refuse(above(x679, 16), at680, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x679, at680)?;
            }
            "memory_compression" => {
                check_memory_compression(x679, at680)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x679)), at680, "not integer")?;
                refuse(below(x679, 100), at680, "below 100")?;
                refuse(above(x679, 600000), at680, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x679.is_boolean()), at680, "not boolean")?;
            }
            _ => {
                return at680.fail("unknown field");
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
    for (k681, x682) in v.as_object().into_iter().flatten() {
        let at683 = &At::Key(at, k681);
        match k681.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x682, at683)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x682, at683)?;
            }
            "execution_id" => {
                check_execution_id(x682, at683)?;
            }
            "continuation" => {
                check_parent_continuation(x682, at683)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x682, at683)?;
            }
            _ => {
                return at683.fail("unknown field");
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
    for (k684, x685) in v.as_object().into_iter().flatten() {
        let at686 = &At::Key(at, k684);
        match k684.as_str() {
            "instance" => {
                check_node_instance_key(x685, at686)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x685, at686).is_ok())
                    + usize::from(x685.is_null());
                refuse(
                    matched != 1,
                    at686,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at686.fail("unknown field");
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
    for (k687, x688) in v.as_object().into_iter().flatten() {
        let at689 = &At::Key(at, k687);
        match k687.as_str() {
            "migration_id" => {
                check_operation_id(x688, at689)?;
            }
            "template_ref" => {
                refuse(!(x688.is_string()), at689, "not string")?;
                refuse(chars_below(x688, 1), at689, "shorter than 1 characters")?;
                refuse(chars_above(x688, 256), at689, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x688, at689)?;
            }
            "egress_mode" => {
                check_egress_mode(x688, at689)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x688)), at689, "not integer")?;
                refuse(below(x688, 1), at689, "below 1")?;
                refuse(above(x688, 86400), at689, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x688.is_object()), at689, "not object")?;
                for (k690, x691) in x688.as_object().into_iter().flatten() {
                    let at692 = &At::Key(at689, k690);
                    refuse(!(is_integer(x691)), at692, "not integer")?;
                    refuse(below(x691, 1), at692, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x688.is_array()), at689, "not array")?;
                refuse(items_above(x688, 24), at689, "more than 24 items")?;
                for (i, x693) in x688.as_array().into_iter().flatten().enumerate() {
                    let at694 = &At::Index(at689, i);
                    check_pushed_toolkit(x693, at694)?;
                }
            }
            _ => {
                return at689.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k695, x696) in v.as_object().into_iter().flatten() {
        let at697 = &At::Key(at, k695);
        match k695.as_str() {
            "migration_id" => {
                check_operation_id(x696, at697)?;
            }
            "held_before" => {
                refuse(!(x696.is_boolean()), at697, "not boolean")?;
            }
            _ => {
                return at697.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k698, x699) in v.as_object().into_iter().flatten() {
        let at700 = &At::Key(at, k698);
        match k698.as_str() {
            "migration_id" => {
                check_operation_id(x699, at700)?;
            }
            _ => {
                return at700.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k701, x702) in v.as_object().into_iter().flatten() {
        let at703 = &At::Key(at, k701);
        match k701.as_str() {
            "released" => {
                refuse(!(x702.is_boolean()), at703, "not boolean")?;
            }
            _ => {
                return at703.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k704, x705) in v.as_object().into_iter().flatten() {
        let at706 = &At::Key(at, k704);
        match k704.as_str() {
            "node_id" => {
                check_node_id(x705, at706)?;
            }
            "instance_uid" => {
                check_instance_uid(x705, at706)?;
            }
            _ => {
                return at706.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kept_versions(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "data_disk"), at, "missing field data_disk")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    for (k707, x708) in v.as_object().into_iter().flatten() {
        let at709 = &At::Key(at, k707);
        match k707.as_str() {
            "data_disk" => {
                refuse(!(x708.is_boolean()), at709, "not boolean")?;
            }
            "root" => {
                refuse(!(x708.is_boolean()), at709, "not boolean")?;
            }
            _ => {
                return at709.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k710, x711) in v.as_object().into_iter().flatten() {
        let at712 = &At::Key(at, k710);
        match k710.as_str() {
            "mutation" => {
                check_node_mutation_request(x711, at712)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x711, at712).is_ok())
                    + usize::from(x711.is_null());
                refuse(
                    matched != 1,
                    at712,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at712.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k713, x714) in v.as_object().into_iter().flatten() {
        let at715 = &At::Key(at, k713);
        match k713.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x714, at715)?;
            }
            "capture" => {
                check_node_live_fs_capture(x714, at715)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x714)), at715, "not integer")?;
                refuse(below(x714, 1), at715, "below 1")?;
                refuse(above(x714, 600000), at715, "above 600000")?;
            }
            _ => {
                return at715.fail("unknown field");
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
    for (k716, x717) in v.as_object().into_iter().flatten() {
        let at718 = &At::Key(at, k716);
        match k716.as_str() {
            "request_id" => {
                refuse(!(x717.is_string()), at718, "not string")?;
                refuse(!fits(&RE_4, x717), at718, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x717, at718)?;
            }
            "operation_id" => {
                check_operation_id(x717, at718)?;
            }
            "operation_digest" => {
                check_manifest_digest(x717, at718)?;
            }
            "slot" => {
                refuse(!(is_integer(x717)), at718, "not integer")?;
                refuse(below(x717, 0), at718, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x717, at718)?;
            }
            "tenant_id" => {
                check_tenant_id(x717, at718)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x717, at718)?;
            }
            "virt" => {
                check_tenant_virt(x717, at718)?;
            }
            "resources" => {
                check_resource_request(x717, at718)?;
            }
            "class" => {
                check_sandbox_class(x717, at718)?;
            }
            "limits" => {
                check_sandbox_limits(x717, at718)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x717, at718)?;
            }
            "network" => {
                check_node_network_input(x717, at718)?;
            }
            "labels" => {
                refuse(!(x717.is_object()), at718, "not object")?;
                for (k719, x720) in x717.as_object().into_iter().flatten() {
                    let at721 = &At::Key(at718, k719);
                    refuse(!(x720.is_string()), at721, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x717, at718)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x717, at718)?;
            }
            "archive_target" => {
                check_archive_target(x717, at718)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x717)), at718, "not integer")?;
                refuse(below(x717, 0), at718, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x717, at718)?;
            }
            _ => {
                return at718.fail("unknown field");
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
    for (k722, x723) in v.as_object().into_iter().flatten() {
        let at724 = &At::Key(at, k722);
        match k722.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x723, at724)?;
            }
            "slot" => {
                refuse(!(is_integer(x723)), at724, "not integer")?;
                refuse(below(x723, 0), at724, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x723, at724).is_ok())
                    + usize::from(x723.is_null());
                refuse(
                    matched != 1,
                    at724,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x723, at724).is_ok())
                    + usize::from(x723.is_null());
                refuse(
                    matched != 1,
                    at724,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at724.fail("unknown field");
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
    for (k725, x726) in v.as_object().into_iter().flatten() {
        let at727 = &At::Key(at, k725);
        match k725.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x726, at727)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x726)), at727, "not integer")?;
                refuse(below(x726, 2), at727, "below 2")?;
                refuse(above(x726, 1048576), at727, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x726.is_boolean()), at727, "not boolean")?;
            }
            _ => {
                return at727.fail("unknown field");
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
    for (k728, x729) in v.as_object().into_iter().flatten() {
        let at730 = &At::Key(at, k728);
        match k728.as_str() {
            "name" => {
                refuse(!(x729.is_string()), at730, "not string")?;
                refuse(chars_above(x729, 32), at730, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x729),
                    at730,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x729.is_string()), at730, "not string")?;
                refuse(chars_below(x729, 2), at730, "shorter than 2 characters")?;
                refuse(
                    chars_above(x729, 4096),
                    at730,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x729, at730)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x729, at730)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x729, at730)?;
            }
            "cache" => {
                refuse(!(x729.is_boolean()), at730, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x729)), at730, "not integer")?;
                refuse(below(x729, 1), at730, "below 1")?;
                refuse(above(x729, 3600), at730, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x729, at730)?;
            }
            _ => {
                return at730.fail("unknown field");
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
    for (k731, x732) in v.as_object().into_iter().flatten() {
        let at733 = &At::Key(at, k731);
        match k731.as_str() {
            "dax" => {
                check_node_mount_dax(x732, at733)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x732, at733)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
                refuse(below(x732, 1), at733, "below 1")?;
                refuse(above(x732, 64), at733, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x732)), at733, "not integer")?;
                refuse(below(x732, 1), at733, "below 1")?;
                refuse(above(x732, 32768), at733, "above 32768")?;
            }
            _ => {
                return at733.fail("unknown field");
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
    for (k734, x735) in v.as_object().into_iter().flatten() {
        let at736 = &At::Key(at, k734);
        match k734.as_str() {
            "kind" => {
                check_node_mount_source_kind(x735, at736)?;
            }
            "path" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_below(x735, 1), at736, "shorter than 1 characters")?;
                refuse(
                    chars_above(x735, 4096),
                    at736,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_below(x735, 1), at736, "shorter than 1 characters")?;
                refuse(chars_above(x735, 107), at736, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_below(x735, 1), at736, "shorter than 1 characters")?;
                refuse(chars_above(x735, 512), at736, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_above(x735, 64), at736, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x735),
                    at736,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_below(x735, 1), at736, "shorter than 1 characters")?;
                refuse(chars_above(x735, 256), at736, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x735.is_object()), at736, "not object")?;
                for (k737, x738) in x735.as_object().into_iter().flatten() {
                    let at739 = &At::Key(at736, k737);
                    refuse(!(x738.is_string()), at739, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x735)), at736, "not integer")?;
                refuse(below(x735, 1), at736, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x735, at736)?;
            }
            "owner" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(
                    !fits(&RE_15, x735),
                    at736,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x735)), at736, "not integer")?;
                refuse(below(x735, 0), at736, "below 0")?;
                refuse(above(x735, 4095), at736, "above 4095")?;
            }
            "keeps_versions" => {
                refuse(!(x735.is_boolean()), at736, "not boolean")?;
            }
            "from_version" => {
                check_disk_version_id(x735, at736)?;
            }
            "access" => {
                check_node_mount_access(x735, at736)?;
            }
            "subpath" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(chars_below(x735, 1), at736, "shorter than 1 characters")?;
                refuse(chars_above(x735, 512), at736, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x735.is_string()), at736, "not string")?;
                refuse(
                    !fits(&RE_10, x735),
                    at736,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at736.fail("unknown field");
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
    for (k740, x741) in v.as_object().into_iter().flatten() {
        let at742 = &At::Key(at, k740);
        match k740.as_str() {
            "request_id" => {
                refuse(!(x741.is_string()), at742, "not string")?;
                refuse(!fits(&RE_4, x741), at742, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x741, at742)?;
            }
            "operation_digest" => {
                check_manifest_digest(x741, at742)?;
            }
            "tenant_id" => {
                check_tenant_id(x741, at742)?;
            }
            _ => {
                return at742.fail("unknown field");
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
    for (k743, x744) in v.as_object().into_iter().flatten() {
        let at745 = &At::Key(at, k743);
        match k743.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x744)), at745, "not integer")?;
                refuse(below(x744, 0), at745, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x744, at745)?;
            }
            _ => {
                return at745.fail("unknown field");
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
    for (k746, x747) in v.as_object().into_iter().flatten() {
        let at748 = &At::Key(at, k746);
        match k746.as_str() {
            "egress_mode" => {
                check_egress_mode(x747, at748)?;
            }
            "required_capabilities" => {
                refuse(!(x747.is_array()), at748, "not array")?;
                refuse(!unique(x747), at748, "items repeat")?;
                for (i, x749) in x747.as_array().into_iter().flatten().enumerate() {
                    let at750 = &At::Index(at748, i);
                    check_node_network_requirement(x749, at750)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x747)), at748, "not integer")?;
                refuse(below(x747, 1), at748, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x747, at748)?;
            }
            "policy" => {
                check_network_policy_binding(x747, at748)?;
            }
            "inline" => {
                check_network_policy_document(x747, at748)?;
            }
            "dns" => {
                check_network_dns(x747, at748)?;
            }
            _ => {
                return at748.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k751, x752) in v.as_object().into_iter().flatten() {
        let at753 = &At::Key(at, k751);
        match k751.as_str() {
            "tenant_id" => {
                check_tenant_id(x752, at753)?;
            }
            "required" => {
                refuse(!(x752.is_array()), at753, "not array")?;
                refuse(items_above(x752, 16), at753, "more than 16 items")?;
                refuse(!unique(x752), at753, "items repeat")?;
                for (i, x754) in x752.as_array().into_iter().flatten().enumerate() {
                    let at755 = &At::Index(at753, i);
                    check_network_policy_reference(x754, at755)?;
                }
            }
            _ => {
                return at753.fail("unknown field");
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
    for (k756, x757) in v.as_object().into_iter().flatten() {
        let at758 = &At::Key(at, k756);
        match k756.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x757, at758)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x757)), at758, "not integer")?;
                refuse(below(x757, 0), at758, "below 0")?;
            }
            "revoked" => {
                refuse(!(x757.is_boolean()), at758, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x757, at758)?;
            }
            _ => {
                return at758.fail("unknown field");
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
    for (k759, x760) in v.as_object().into_iter().flatten() {
        let at761 = &At::Key(at, k759);
        match k759.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x760)), at761, "not integer")?;
                refuse(below(x760, 1), at761, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x760, at761)?;
            }
            "created_at" => {
                refuse(!(is_integer(x760)), at761, "not integer")?;
            }
            _ => {
                return at761.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k762, x763) in v.as_object().into_iter().flatten() {
        let at764 = &At::Key(at, k762);
        match k762.as_str() {
            "notices" => {
                refuse(!(x763.is_array()), at764, "not array")?;
                refuse(items_below(x763, 1), at764, "fewer than 1 items")?;
                refuse(items_above(x763, 1024), at764, "more than 1024 items")?;
                for (i, x765) in x763.as_array().into_iter().flatten().enumerate() {
                    let at766 = &At::Index(at764, i);
                    check_node_notice_request(x765, at766)?;
                }
            }
            _ => {
                return at764.fail("unknown field");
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
    for (k767, x768) in v.as_object().into_iter().flatten() {
        let at769 = &At::Key(at, k767);
        match k767.as_str() {
            "notices" => {
                refuse(!(x768.is_array()), at769, "not array")?;
                for (i, x770) in x768.as_array().into_iter().flatten().enumerate() {
                    let at771 = &At::Index(at769, i);
                    check_node_notice(x770, at771)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x768) || x768.is_null()),
                    at769,
                    "not integer or null",
                )?;
                refuse(below(x768, 0), at769, "below 0")?;
            }
            _ => {
                return at769.fail("unknown field");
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
    for (k772, x773) in v.as_object().into_iter().flatten() {
        let at774 = &At::Key(at, k772);
        match k772.as_str() {
            "kind" => {
                check_node_notice_kind(x773, at774)?;
            }
            "subject" => {
                refuse(!(x773.is_string()), at774, "not string")?;
                refuse(chars_below(x773, 1), at774, "shorter than 1 characters")?;
                refuse(chars_above(x773, 128), at774, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x773, at774)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x773, at774).is_ok())
                    + usize::from(x773.is_null());
                refuse(
                    matched != 1,
                    at774,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x773, at774)?;
            }
            _ => {
                return at774.fail("unknown field");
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
    for (k775, x776) in v.as_object().into_iter().flatten() {
        let at777 = &At::Key(at, k775);
        match k775.as_str() {
            "name" => {
                check_node_image_digest(x776, at777)?;
            }
            "copy" => {
                check_copy_id(x776, at777)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x776)), at777, "not integer")?;
                refuse(below(x776, 1), at777, "below 1")?;
            }
            _ => {
                return at777.fail("unknown field");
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
    for (k778, x779) in v.as_object().into_iter().flatten() {
        let at780 = &At::Key(at, k778);
        match k778.as_str() {
            "origin" => {
                check_origin_id(x779, at780)?;
            }
            "objects" => {
                refuse(!(x779.is_array()), at780, "not array")?;
                refuse(items_below(x779, 1), at780, "fewer than 1 items")?;
                refuse(items_above(x779, 64), at780, "more than 64 items")?;
                for (i, x781) in x779.as_array().into_iter().flatten().enumerate() {
                    let at782 = &At::Index(at780, i);
                    check_node_object_copy(x781, at782)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x779)), at780, "not integer")?;
            }
            _ => {
                return at780.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k783, x784) in v.as_object().into_iter().flatten() {
        let at785 = &At::Key(at, k783);
        match k783.as_str() {
            "verified" => {
                refuse(!(x784.is_array()), at785, "not array")?;
                refuse(items_above(x784, 64), at785, "more than 64 items")?;
                for (i, x786) in x784.as_array().into_iter().flatten().enumerate() {
                    let at787 = &At::Index(at785, i);
                    check_node_image_digest(x786, at787)?;
                }
            }
            _ => {
                return at785.fail("unknown field");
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
    for (k788, x789) in v.as_object().into_iter().flatten() {
        let at790 = &At::Key(at, k788);
        match k788.as_str() {
            "operation_id" => {
                check_operation_id(x789, at790)?;
            }
            "disposition_url" => {
                refuse(!(x789.is_string()), at790, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x789, at790)?;
            }
            _ => {
                return at790.fail("unknown field");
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
    for (k791, x792) in v.as_object().into_iter().flatten() {
        let at793 = &At::Key(at, k791);
        match k791.as_str() {
            "operation_id" => {
                check_operation_id(x792, at793)?;
            }
            "disposition" => {
                check_disposition(x792, at793)?;
            }
            "phase" => {
                check_node_operation_phase(x792, at793)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x792, at793).is_ok())
                    + usize::from(x792.is_null());
                refuse(
                    matched != 1,
                    at793,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x792, at793).is_ok())
                    + usize::from(x792.is_null());
                refuse(
                    matched != 1,
                    at793,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x792, at793).is_ok())
                    + usize::from(x792.is_null());
                refuse(
                    matched != 1,
                    at793,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x792, at793).is_ok())
                    + usize::from(x792.is_null());
                refuse(
                    matched != 1,
                    at793,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x792, at793).is_ok())
                    + usize::from(x792.is_null());
                refuse(
                    matched != 1,
                    at793,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x792, at793).is_ok())
                    + usize::from(x792.is_null());
                refuse(
                    matched != 1,
                    at793,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x792)), at793, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x792, at793).is_ok())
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
    for (k794, x795) in v.as_object().into_iter().flatten() {
        let at796 = &At::Key(at, k794);
        match k794.as_str() {
            "mutation" => {
                check_node_mutation_request(x795, at796)?;
            }
            "kind" => {
                check_pause_kind(x795, at796)?;
            }
            "retention" => {
                check_pause_retention(x795, at796)?;
            }
            "reuse" => {
                check_snapshot_reuse(x795, at796)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x795)), at796, "not integer")?;
                refuse(below(x795, 1), at796, "below 1")?;
            }
            "archive_target" => {
                check_archive_target(x795, at796)?;
            }
            "memory_compression" => {
                check_memory_compression(x795, at796)?;
            }
            "handoff" => {
                check_handoff_plan(x795, at796)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x795)), at796, "not integer")?;
                refuse(below(x795, 100), at796, "below 100")?;
                refuse(above(x795, 600000), at796, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x795.is_boolean()), at796, "not boolean")?;
            }
            _ => {
                return at796.fail("unknown field");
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
    for (k797, x798) in v.as_object().into_iter().flatten() {
        let at799 = &At::Key(at, k797);
        match k797.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x798, at799)?;
            }
            "source_execution_id" => {
                check_execution_id(x798, at799)?;
            }
            "tenancy" => {
                check_tenancy(x798, at799)?;
            }
            "state" => {
                refuse(!(x798.is_string()), at799, "not string")?;
                refuse(
                    !(matches!(x798.as_str(), Some("paused_local_ready"))),
                    at799,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x798, at799)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x798, at799)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x798)), at799, "not integer")?;
            }
            _ => {
                return at799.fail("unknown field");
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
    for (k800, x801) in v.as_object().into_iter().flatten() {
        let at802 = &At::Key(at, k800);
        match k800.as_str() {
            "endpoint_id" => {
                refuse(!(x801.is_string()), at802, "not string")?;
                refuse(!fits(&RE_1, x801), at802, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x801.is_array()), at802, "not array")?;
                refuse(items_above(x801, 32), at802, "more than 32 items")?;
                for (i, x803) in x801.as_array().into_iter().flatten().enumerate() {
                    let at804 = &At::Index(at802, i);
                    refuse(!(x803.is_string()), at804, "not string")?;
                    refuse(chars_below(x803, 1), at804, "shorter than 1 characters")?;
                    refuse(chars_above(x803, 256), at804, "longer than 256 characters")?;
                }
            }
            _ => {
                return at802.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k805, x806) in v.as_object().into_iter().flatten() {
        let at807 = &At::Key(at, k805);
        match k805.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x806)), at807, "not integer")?;
            }
            "outcome" => {
                refuse(!(x806.is_string()), at807, "not string")?;
                refuse(
                    !(matches!(x806.as_str(), Some("unreachable"))),
                    at807,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at807.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k808, x809) in v.as_object().into_iter().flatten() {
        let at810 = &At::Key(at, k808);
        match k808.as_str() {
            "class" => {
                check_node_publication_failure_class(x809, at810)?;
            }
            "reason" => {
                refuse(!(x809.is_string()), at810, "not string")?;
            }
            _ => {
                return at810.fail("unknown field");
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
    for (k811, x812) in v.as_object().into_iter().flatten() {
        let at813 = &At::Key(at, k811);
        match k811.as_str() {
            "operation_id" => {
                check_operation_id(x812, at813)?;
            }
            "fence" => {
                refuse(!(is_integer(x812)), at813, "not integer")?;
                refuse(below(x812, 0), at813, "below 0")?;
            }
            "stale" => {
                refuse(!(x812.is_array()), at813, "not array")?;
                refuse(items_above(x812, 4096), at813, "more than 4096 items")?;
                for (i, x814) in x812.as_array().into_iter().flatten().enumerate() {
                    let at815 = &At::Index(at813, i);
                    check_origin_object_name(x814, at815)?;
                }
            }
            "ready" => {
                refuse(!(x812.is_boolean()), at813, "not boolean")?;
            }
            _ => {
                return at813.fail("unknown field");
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
    for (k816, x817) in v.as_object().into_iter().flatten() {
        let at818 = &At::Key(at, k816);
        match k816.as_str() {
            "artifact_id" => {
                check_artifact_id(x817, at818)?;
            }
            "operation_id" => {
                check_operation_id(x817, at818)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x817, at818).is_ok())
                    + usize::from(x817.is_null());
                refuse(
                    matched != 1,
                    at818,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x817, at818).is_ok())
                    + usize::from(x817.is_null());
                refuse(
                    matched != 1,
                    at818,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x817)), at818, "not integer")?;
                refuse(below(x817, 0), at818, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x817, at818)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x817) || x817.is_null()),
                    at818,
                    "not integer or null",
                )?;
                refuse(below(x817, 1), at818, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x817) || x817.is_null()),
                    at818,
                    "not integer or null",
                )?;
                refuse(below(x817, 1), at818, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x817) || x817.is_null()),
                    at818,
                    "not integer or null",
                )?;
                refuse(below(x817, 1), at818, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x817.is_string() || x817.is_null()),
                    at818,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x817, at818).is_ok())
                    + usize::from(x817.is_null());
                refuse(
                    matched != 1,
                    at818,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x817, at818).is_ok())
                    + usize::from(x817.is_null());
                refuse(
                    matched != 1,
                    at818,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x817.is_array()), at818, "not array")?;
                refuse(items_above(x817, 4096), at818, "more than 4096 items")?;
                for (i, x819) in x817.as_array().into_iter().flatten().enumerate() {
                    let at820 = &At::Index(at818, i);
                    check_object_copy_ref(x819, at820)?;
                }
            }
            "object_digests" => {
                refuse(!(x817.is_array()), at818, "not array")?;
                refuse(!unique(x817), at818, "items repeat")?;
                for (i, x821) in x817.as_array().into_iter().flatten().enumerate() {
                    let at822 = &At::Index(at818, i);
                    check_origin_object_name(x821, at822)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x817) || x817.is_null()),
                    at818,
                    "not integer or null",
                )?;
                refuse(below(x817, 1), at818, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x817, at818).is_ok())
                    + usize::from(x817.is_null());
                refuse(
                    matched != 1,
                    at818,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x817, at818)?;
            }
            _ => {
                return at818.fail("unknown field");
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
    for (k823, x824) in v.as_object().into_iter().flatten() {
        let at825 = &At::Key(at, k823);
        match k823.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x824, at825)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x824, at825)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x824, at825)?;
            }
            "start" => {
                check_template_start(x824, at825)?;
            }
            "memory_compression" => {
                check_memory_compression(x824, at825)?;
            }
            "tools" => {
                check_template_tools(x824, at825)?;
            }
            _ => {
                return at825.fail("unknown field");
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
    for (k826, x827) in v.as_object().into_iter().flatten() {
        let at828 = &At::Key(at, k826);
        match k826.as_str() {
            "instance" => {
                check_node_instance_key(x827, at828)?;
            }
            "node_tag" => {
                check_node_tag(x827, at828)?;
            }
            "control_address" => {
                refuse(!(x827.is_string()), at828, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x827.is_string()), at828, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x827, at828).is_ok())
                    + usize::from(x827.is_null());
                refuse(
                    matched != 1,
                    at828,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x827.is_boolean()), at828, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x827)), at828, "not integer")?;
                refuse(below(x827, 1), at828, "below 1")?;
                refuse(above(x827, 300), at828, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x827)), at828, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x827, at828)?;
            }
            "capabilities" => {
                refuse(!(x827.is_array()), at828, "not array")?;
                refuse(!unique(x827), at828, "items repeat")?;
                for (i, x829) in x827.as_array().into_iter().flatten().enumerate() {
                    let at830 = &At::Index(at828, i);
                    refuse(!(x829.is_string()), at830, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x827, at828)?;
            }
            "network" => {
                check_network_capability(x827, at828)?;
            }
            "cpu" => {
                check_node_cpu_label(x827, at828)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x827, at828).is_ok())
                    + usize::from(x827.is_null());
                refuse(
                    matched != 1,
                    at828,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x827, at828)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x827, at828)?;
            }
            "peer" => {
                check_node_peer_endpoint(x827, at828)?;
            }
            _ => {
                return at828.fail("unknown field");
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
    for (k831, x832) in v.as_object().into_iter().flatten() {
        let at833 = &At::Key(at, k831);
        match k831.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x832)), at833, "not integer")?;
                refuse(below(x832, 0), at833, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x832.is_array()), at833, "not array")?;
                for (i, x834) in x832.as_array().into_iter().flatten().enumerate() {
                    let at835 = &At::Index(at833, i);
                    check_condemnation(x834, at835)?;
                }
            }
            _ => {
                return at833.fail("unknown field");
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
    for (k836, x837) in v.as_object().into_iter().flatten() {
        let at838 = &At::Key(at, k836);
        match k836.as_str() {
            "instance" => {
                check_node_instance_key(x837, at838)?;
            }
            "node_tag" => {
                check_node_tag(x837, at838)?;
            }
            "control_address" => {
                refuse(!(x837.is_string()), at838, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x837.is_string()), at838, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x837, at838).is_ok())
                    + usize::from(x837.is_null());
                refuse(
                    matched != 1,
                    at838,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
                refuse(below(x837, 1), at838, "below 1")?;
                refuse(above(x837, 300), at838, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x837)), at838, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x837, at838)?;
            }
            "capabilities" => {
                refuse(!(x837.is_array()), at838, "not array")?;
                refuse(!unique(x837), at838, "items repeat")?;
                for (i, x839) in x837.as_array().into_iter().flatten().enumerate() {
                    let at840 = &At::Index(at838, i);
                    refuse(!(x839.is_string()), at840, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x837, at838)?;
            }
            "network" => {
                check_network_capability(x837, at838)?;
            }
            "cpu" => {
                check_node_cpu_label(x837, at838)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x837, at838).is_ok())
                    + usize::from(x837.is_null());
                refuse(
                    matched != 1,
                    at838,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x837, at838)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x837, at838)?;
            }
            "peer" => {
                check_node_peer_endpoint(x837, at838)?;
            }
            _ => {
                return at838.fail("unknown field");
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
    for (k841, x842) in v.as_object().into_iter().flatten() {
        let at843 = &At::Key(at, k841);
        match k841.as_str() {
            "epoch" => {
                check_feed_epoch(x842, at843)?;
            }
            "revision" => {
                refuse(!(is_integer(x842)), at843, "not integer")?;
                refuse(below(x842, 0), at843, "below 0")?;
            }
            "nodes" => {
                refuse(!(x842.is_array()), at843, "not array")?;
                for (i, x844) in x842.as_array().into_iter().flatten().enumerate() {
                    let at845 = &At::Index(at843, i);
                    check_node_record(x844, at845)?;
                }
            }
            _ => {
                return at843.fail("unknown field");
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
    for (k846, x847) in v.as_object().into_iter().flatten() {
        let at848 = &At::Key(at, k846);
        match k846.as_str() {
            "mutation" => {
                check_node_mutation_request(x847, at848)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x847)), at848, "not integer")?;
                refuse(below(x847, 1), at848, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x847)), at848, "not integer")?;
                refuse(below(x847, 1), at848, "below 1")?;
                refuse(above(x847, 32), at848, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x847)), at848, "not integer")?;
                refuse(below(x847, 1), at848, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x847, at848)?;
            }
            _ => {
                return at848.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k849, x850) in v.as_object().into_iter().flatten() {
        let at851 = &At::Key(at, k849);
        refuse(!(is_integer(x850)), at851, "not integer")?;
        refuse(below(x850, 0), at851, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k852, x853) in v.as_object().into_iter().flatten() {
        let at854 = &At::Key(at, k852);
        match k852.as_str() {
            "revision" => {
                refuse(!(is_integer(x853)), at854, "not integer")?;
                refuse(below(x853, 1), at854, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x853.is_array()), at854, "not array")?;
                for (i, x855) in x853.as_array().into_iter().flatten().enumerate() {
                    let at856 = &At::Index(at854, i);
                    refuse(!(x855.is_string()), at856, "not string")?;
                }
            }
            _ => {
                return at854.fail("unknown field");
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
    for (k857, x858) in v.as_object().into_iter().flatten() {
        let at859 = &At::Key(at, k857);
        match k857.as_str() {
            "mutation" => {
                check_node_mutation_request(x858, at859)?;
            }
            "expected_instance" => {
                check_node_instance_key(x858, at859)?;
            }
            "run" => {
                check_node_run_fence(x858, at859)?;
            }
            "restart" => {
                check_restart_application_request(x858, at859)?;
            }
            _ => {
                return at859.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k860, x861) in v.as_object().into_iter().flatten() {
        let at862 = &At::Key(at, k860);
        match k860.as_str() {
            "tenancy" => {
                check_tenancy(x861, at862)?;
            }
            "operation_id" => {
                check_operation_id(x861, at862)?;
            }
            _ => {
                return at862.fail("unknown field");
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
    for (k863, x864) in v.as_object().into_iter().flatten() {
        let at865 = &At::Key(at, k863);
        match k863.as_str() {
            "tenancy" => {
                check_tenancy(x864, at865)?;
            }
            "operation_id" => {
                check_operation_id(x864, at865)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x864)), at865, "not integer")?;
            }
            _ => {
                return at865.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k866, x867) in v.as_object().into_iter().flatten() {
        let at868 = &At::Key(at, k866);
        match k866.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x867, at868)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x867, at868).is_ok())
                    + usize::from(x867.is_null());
                refuse(
                    matched != 1,
                    at868,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at868.fail("unknown field");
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
    for (k869, x870) in v.as_object().into_iter().flatten() {
        let at871 = &At::Key(at, k869);
        match k869.as_str() {
            "restart_application" => {
                refuse(!(x870.is_boolean()), at871, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x870.is_string()), at871, "not string")?;
                refuse(!fits(&RE_4, x870), at871, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x870, at871)?;
            }
            "operation_digest" => {
                check_manifest_digest(x870, at871)?;
            }
            "tenant_id" => {
                check_tenant_id(x870, at871)?;
            }
            "tenancy" => {
                check_tenancy(x870, at871)?;
            }
            "instance_uid" => {
                refuse(!(x870.is_string()), at871, "not string")?;
                refuse(!fits(&RE_4, x870), at871, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x870, at871)?;
            }
            "resume_mode" => {
                check_resume_mode(x870, at871)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x870, at871)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x870, at871)?;
            }
            "virt" => {
                check_tenant_virt(x870, at871)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x870, at871)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x870, at871)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x870)), at871, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x870)), at871, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x870)), at871, "not integer")?;
                refuse(below(x870, 0), at871, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x870, at871)?;
            }
            "archive_target" => {
                check_archive_target(x870, at871)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x870, at871)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x870, at871)?;
            }
            "expiry" => {
                check_restore_expiry(x870, at871)?;
            }
            "activation" => {
                check_restore_activation(x870, at871)?;
            }
            "inbound_hold" => {
                check_operation_id(x870, at871)?;
            }
            _ => {
                return at871.fail("unknown field");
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
    for (k872, x873) in v.as_object().into_iter().flatten() {
        let at874 = &At::Key(at, k872);
        match k872.as_str() {
            "kind" => {
                refuse(!(x873.is_string()), at874, "not string")?;
                refuse(
                    !(matches!(x873.as_str(), Some("restore_snapshot_configured"))),
                    at874,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x873.is_string()), at874, "not string")?;
                refuse(chars_below(x873, 1), at874, "shorter than 1 characters")?;
                refuse(chars_above(x873, 256), at874, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x873, at874)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x873, at874)?;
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

fn check_node_restore_snapshot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    refuse(missing(v, "source"), at, "missing field source")?;
    for (k877, x878) in v.as_object().into_iter().flatten() {
        let at879 = &At::Key(at, k877);
        match k877.as_str() {
            "kind" => {
                refuse(!(x878.is_string()), at879, "not string")?;
                refuse(
                    !(matches!(x878.as_str(), Some("restore_snapshot_registered"))),
                    at879,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x878, at879)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x878, at879)?;
            }
            "application" => {
                check_template_start(x878, at879)?;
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
            _ => {
                return at879.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k882, x883) in v.as_object().into_iter().flatten() {
        let at884 = &At::Key(at, k882);
        match k882.as_str() {
            "kind" => {
                refuse(!(x883.is_string()), at884, "not string")?;
                refuse(
                    !(matches!(x883.as_str(), Some("restore_startup_local"))),
                    at884,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x883.is_string()), at884, "not string")?;
                refuse(chars_below(x883, 1), at884, "shorter than 1 characters")?;
                refuse(chars_above(x883, 256), at884, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x883, at884)?;
            }
            "warm" => {
                check_node_warm_spec(x883, at884)?;
            }
            "mounts" => {
                refuse(!(x883.is_array()), at884, "not array")?;
                refuse(items_above(x883, 64), at884, "more than 64 items")?;
                for (i, x885) in x883.as_array().into_iter().flatten().enumerate() {
                    let at886 = &At::Index(at884, i);
                    check_node_mount_declaration(x885, at886)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x883, at884)?;
            }
            "toolkit_mounts" => {
                refuse(!(x883.is_array()), at884, "not array")?;
                refuse(items_above(x883, 8), at884, "more than 8 items")?;
                for (i, x887) in x883.as_array().into_iter().flatten().enumerate() {
                    let at888 = &At::Index(at884, i);
                    check_node_toolkit_mount(x887, at888)?;
                }
            }
            "export_path" => {
                refuse(!(x883.is_string()), at884, "not string")?;
                refuse(chars_below(x883, 2), at884, "shorter than 2 characters")?;
                refuse(
                    chars_above(x883, 4096),
                    at884,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at884.fail("unknown field");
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
    for (k889, x890) in v.as_object().into_iter().flatten() {
        let at891 = &At::Key(at, k889);
        match k889.as_str() {
            "kind" => {
                refuse(!(x890.is_string()), at891, "not string")?;
                refuse(
                    !(matches!(x890.as_str(), Some("restore_startup_registered"))),
                    at891,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x890, at891)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x890, at891)?;
            }
            "warm" => {
                check_node_warm_spec(x890, at891)?;
            }
            "application" => {
                check_template_start(x890, at891)?;
            }
            "mounts" => {
                refuse(!(x890.is_array()), at891, "not array")?;
                refuse(items_above(x890, 64), at891, "more than 64 items")?;
                for (i, x892) in x890.as_array().into_iter().flatten().enumerate() {
                    let at893 = &At::Index(at891, i);
                    check_node_mount_declaration(x892, at893)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x890, at891)?;
            }
            "toolkit_mounts" => {
                refuse(!(x890.is_array()), at891, "not array")?;
                refuse(items_above(x890, 8), at891, "more than 8 items")?;
                for (i, x894) in x890.as_array().into_iter().flatten().enumerate() {
                    let at895 = &At::Index(at891, i);
                    check_node_toolkit_mount(x894, at895)?;
                }
            }
            "export_path" => {
                refuse(!(x890.is_string()), at891, "not string")?;
                refuse(chars_below(x890, 2), at891, "shorter than 2 characters")?;
                refuse(
                    chars_above(x890, 4096),
                    at891,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at891.fail("unknown field");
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
    for (k896, x897) in v.as_object().into_iter().flatten() {
        let at898 = &At::Key(at, k896);
        match k896.as_str() {
            "state" => {
                check_node_restore_state(x897, at898)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x897, at898).is_ok())
                    + usize::from(x897.is_null());
                refuse(
                    matched != 1,
                    at898,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at898.fail("unknown field");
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
    for (k899, x900) in v.as_object().into_iter().flatten() {
        let at901 = &At::Key(at, k899);
        match k899.as_str() {
            "sandbox" => {
                check_node_sandbox_record(x900, at901)?;
            }
            "resume_mode" => {
                check_resume_mode(x900, at901)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x900, at901)?;
            }
            _ => {
                return at901.fail("unknown field");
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
    for (k902, x903) in v.as_object().into_iter().flatten() {
        let at904 = &At::Key(at, k902);
        match k902.as_str() {
            "restart_application" => {
                refuse(!(x903.is_boolean()), at904, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x903.is_string()), at904, "not string")?;
                refuse(!fits(&RE_4, x903), at904, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x903, at904)?;
            }
            "operation_digest" => {
                check_manifest_digest(x903, at904)?;
            }
            "tenant_id" => {
                check_tenant_id(x903, at904)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x903, at904)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x903, at904)?;
            }
            "network_authority" => {
                check_node_network_authority(x903, at904)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x903)), at904, "not integer")?;
                refuse(below(x903, 1), at904, "below 1")?;
                refuse(above(x903, 32), at904, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x903)), at904, "not integer")?;
                refuse(below(x903, 1), at904, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x903, at904)?;
            }
            _ => {
                return at904.fail("unknown field");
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
    for (k905, x906) in v.as_object().into_iter().flatten() {
        let at907 = &At::Key(at, k905);
        match k905.as_str() {
            "node" => {
                check_node_record(x906, at907)?;
            }
            "ends" => {
                refuse(!(is_integer(x906)), at907, "not integer")?;
                refuse(below(x906, 0), at907, "below 0")?;
            }
            "restores" => {
                refuse(!(is_integer(x906)), at907, "not integer")?;
                refuse(below(x906, 0), at907, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x906)), at907, "not integer")?;
                refuse(below(x906, 0), at907, "below 0")?;
            }
            _ => {
                return at907.fail("unknown field");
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
    for (k908, x909) in v.as_object().into_iter().flatten() {
        let at910 = &At::Key(at, k908);
        match k908.as_str() {
            "mutation" => {
                check_node_mutation_request(x909, at910)?;
            }
            "execution_id" => {
                check_execution_id(x909, at910)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x909, at910)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x909, at910)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x909, at910)?;
            }
            _ => {
                return at910.fail("unknown field");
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
    for (k911, x912) in v.as_object().into_iter().flatten() {
        let at913 = &At::Key(at, k911);
        match k911.as_str() {
            "operation_id" => {
                check_operation_id(x912, at913)?;
            }
            "blocks" => {
                refuse(!(is_integer(x912)), at913, "not integer")?;
                refuse(below(x912, 0), at913, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x912)), at913, "not integer")?;
                refuse(below(x912, 1), at913, "below 1")?;
            }
            _ => {
                return at913.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k914, x915) in v.as_object().into_iter().flatten() {
        let at916 = &At::Key(at, k914);
        match k914.as_str() {
            "mutation" => {
                check_node_mutation_request(x915, at916)?;
            }
            _ => {
                return at916.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k917, x918) in v.as_object().into_iter().flatten() {
        let at919 = &At::Key(at, k917);
        match k917.as_str() {
            "tenancy" => {
                check_tenancy(x918, at919)?;
            }
            "execution_id" => {
                check_execution_id(x918, at919)?;
            }
            _ => {
                return at919.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k920, x921) in v.as_object().into_iter().flatten() {
        let at922 = &At::Key(at, k920);
        match k920.as_str() {
            "export_path" => {
                refuse(!(x921.is_string()), at922, "not string")?;
                refuse(chars_below(x921, 2), at922, "shorter than 2 characters")?;
                refuse(
                    chars_above(x921, 4096),
                    at922,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x921.is_array()), at922, "not array")?;
                refuse(items_above(x921, 16), at922, "more than 16 items")?;
                for (i, x923) in x921.as_array().into_iter().flatten().enumerate() {
                    let at924 = &At::Index(at922, i);
                    check_node_export(x923, at924)?;
                }
            }
            _ => {
                return at922.fail("unknown field");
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
    for (k925, x926) in v.as_object().into_iter().flatten() {
        let at927 = &At::Key(at, k925);
        match k925.as_str() {
            "mutation" => {
                check_node_mutation_request(x926, at927)?;
            }
            "labels" => {
                refuse(!(x926.is_object()), at927, "not object")?;
                for (k928, x929) in x926.as_object().into_iter().flatten() {
                    let at930 = &At::Key(at927, k928);
                    refuse(!(x929.is_string()), at930, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x926, at927)?;
            }
            _ => {
                return at927.fail("unknown field");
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
    for (k931, x932) in v.as_object().into_iter().flatten() {
        let at933 = &At::Key(at, k931);
        match k931.as_str() {
            "tenant_id" => {
                check_tenant_id(x932, at933)?;
            }
            "cursor" => {
                refuse(
                    !(x932.is_string() || x932.is_null()),
                    at933,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x932)), at933, "not integer")?;
                refuse(below(x932, 1), at933, "below 1")?;
                refuse(above(x932, 1000), at933, "above 1000")?;
            }
            "labels" => {
                refuse(!(x932.is_object()), at933, "not object")?;
                refuse(fields_above(x932, 16), at933, "more than 16 fields")?;
                for (k934, x935) in x932.as_object().into_iter().flatten() {
                    let at936 = &At::Key(at933, k934);
                    refuse(!(x935.is_string()), at936, "not string")?;
                }
            }
            "states" => {
                refuse(!(x932.is_array()), at933, "not array")?;
                refuse(items_above(x932, 32), at933, "more than 32 items")?;
                for (i, x937) in x932.as_array().into_iter().flatten().enumerate() {
                    let at938 = &At::Index(at933, i);
                    check_node_sandbox_lifecycle(x937, at938)?;
                }
            }
            _ => {
                return at933.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k939, x940) in v.as_object().into_iter().flatten() {
        let at941 = &At::Key(at, k939);
        match k939.as_str() {
            "sandboxes" => {
                refuse(!(x940.is_array()), at941, "not array")?;
                for (i, x942) in x940.as_array().into_iter().flatten().enumerate() {
                    let at943 = &At::Index(at941, i);
                    check_node_sandbox_record(x942, at943)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x940.is_string() || x940.is_null()),
                    at941,
                    "not string or null",
                )?;
            }
            _ => {
                return at941.fail("unknown field");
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
    for (k944, x945) in v.as_object().into_iter().flatten() {
        let at946 = &At::Key(at, k944);
        match k944.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x945, at946)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x945, at946).is_ok())
                    + usize::from(x945.is_null());
                refuse(
                    matched != 1,
                    at946,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x945, at946)?;
            }
            "template_ref" => {
                refuse(!(x945.is_string()), at946, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x945, at946)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x945, at946)?;
            }
            "backend" => {
                check_node_backend(x945, at946)?;
            }
            "cpu_template" => {
                refuse(!(x945.is_string()), at946, "not string")?;
                refuse(chars_below(x945, 1), at946, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x945, at946)?;
            }
            "tenancy" => {
                check_tenancy(x945, at946)?;
            }
            "owner" => {
                check_node_instance_key(x945, at946)?;
            }
            "seq" => {
                check_node_sequence(x945, at946)?;
            }
            "resources" => {
                check_resource_request(x945, at946)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x945)), at946, "not integer")?;
                refuse(below(x945, 1), at946, "below 1")?;
                refuse(above(x945, 32), at946, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x945, at946)?;
            }
            "class" => {
                check_sandbox_class(x945, at946)?;
            }
            "limits" => {
                check_sandbox_limits(x945, at946)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x945, at946)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x945, at946)?;
            }
            "labels" => {
                refuse(!(x945.is_object()), at946, "not object")?;
                for (k947, x948) in x945.as_object().into_iter().flatten() {
                    let at949 = &At::Key(at946, k947);
                    refuse(!(x948.is_string()), at949, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x945, at946)?;
            }
            "effective_network" => {
                check_node_effective_network(x945, at946)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x945, at946).is_ok())
                    + usize::from(x945.is_null());
                refuse(
                    matched != 1,
                    at946,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x945, at946).is_ok())
                    + usize::from(x945.is_null());
                refuse(
                    matched != 1,
                    at946,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x945, at946).is_ok())
                    + usize::from(x945.is_null());
                refuse(
                    matched != 1,
                    at946,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x945, at946)?;
            }
            "application_start" => {
                check_application_start(x945, at946)?;
            }
            "warm_key" => {
                check_warm_key(x945, at946)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x945, at946)?;
            }
            "ended_here" => {
                refuse(!(x945.is_boolean()), at946, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x945.is_boolean()), at946, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x945.is_array()), at946, "not array")?;
                refuse(items_above(x945, 64), at946, "more than 64 items")?;
                for (i, x950) in x945.as_array().into_iter().flatten().enumerate() {
                    let at951 = &At::Index(at946, i);
                    check_node_mount_declaration(x950, at951)?;
                }
            }
            "kept_versions" => {
                check_node_kept_versions(x945, at946)?;
            }
            "live_fs" => {
                check_node_live_fs(x945, at946)?;
            }
            "toolkit_mounts" => {
                refuse(!(x945.is_array()), at946, "not array")?;
                refuse(items_above(x945, 8), at946, "more than 8 items")?;
                for (i, x952) in x945.as_array().into_iter().flatten().enumerate() {
                    let at953 = &At::Index(at946, i);
                    check_node_toolkit_mount(x952, at953)?;
                }
            }
            "export_path" => {
                refuse(!(x945.is_string()), at946, "not string")?;
                refuse(chars_below(x945, 2), at946, "shorter than 2 characters")?;
                refuse(
                    chars_above(x945, 4096),
                    at946,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x945.is_array()), at946, "not array")?;
                refuse(items_above(x945, 16), at946, "more than 16 items")?;
                for (i, x954) in x945.as_array().into_iter().flatten().enumerate() {
                    let at955 = &At::Index(at946, i);
                    check_node_export(x954, at955)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x945, at946)?;
            }
            "replicated_at" => {
                refuse(!(is_integer(x945)), at946, "not integer")?;
            }
            "created_at" => {
                refuse(!(is_integer(x945)), at946, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x945)), at946, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x945)), at946, "not integer")?;
            }
            _ => {
                return at946.fail("unknown field");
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
    for (k956, x957) in v.as_object().into_iter().flatten() {
        let at958 = &At::Key(at, k956);
        match k956.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x957, at958)?;
            }
            "ended" => {
                refuse(!(x957.is_boolean()), at958, "not boolean")?;
            }
            _ => {
                return at958.fail("unknown field");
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
    for (k959, x960) in v.as_object().into_iter().flatten() {
        let at961 = &At::Key(at, k959);
        match k959.as_str() {
            "restart_application" => {
                refuse(!(x960.is_boolean()), at961, "not boolean")?;
            }
            "env" => {
                refuse(!(x960.is_object()), at961, "not object")?;
                refuse(fields_above(x960, 128), at961, "more than 128 fields")?;
                for (k962, x963) in x960.as_object().into_iter().flatten() {
                    let at964 = &At::Key(at961, k962);
                    refuse(!(x963.is_string()), at964, "not string")?;
                    refuse(
                        chars_above(x963, 32768),
                        at964,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x960)), at961, "not integer")?;
                refuse(below(x960, 1), at961, "below 1")?;
            }
            "request_id" => {
                refuse(!(x960.is_string()), at961, "not string")?;
                refuse(!fits(&RE_4, x960), at961, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x960, at961)?;
            }
            "operation_id" => {
                check_operation_id(x960, at961)?;
            }
            "tenant_id" => {
                check_tenant_id(x960, at961)?;
            }
            "key" => {
                check_warm_key(x960, at961)?;
            }
            "resources" => {
                check_resource_request(x960, at961)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x960, at961)?;
            }
            "network" => {
                check_node_network_input(x960, at961)?;
            }
            "labels" => {
                refuse(!(x960.is_object()), at961, "not object")?;
                for (k965, x966) in x960.as_object().into_iter().flatten() {
                    let at967 = &At::Key(at961, k965);
                    refuse(!(x966.is_string()), at967, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x960, at961)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x960, at961)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x960, at961)?;
            }
            "mounts" => {
                refuse(!(x960.is_array()), at961, "not array")?;
                refuse(items_above(x960, 16), at961, "more than 16 items")?;
                for (i, x968) in x960.as_array().into_iter().flatten().enumerate() {
                    let at969 = &At::Index(at961, i);
                    check_node_mount_declaration(x968, at969)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x960, at961)?;
            }
            "toolkit_mounts" => {
                refuse(!(x960.is_array()), at961, "not array")?;
                refuse(items_above(x960, 8), at961, "more than 8 items")?;
                for (i, x970) in x960.as_array().into_iter().flatten().enumerate() {
                    let at971 = &At::Index(at961, i);
                    check_node_toolkit_mount(x970, at971)?;
                }
            }
            "export_path" => {
                refuse(!(x960.is_string()), at961, "not string")?;
                refuse(chars_below(x960, 2), at961, "shorter than 2 characters")?;
                refuse(
                    chars_above(x960, 4096),
                    at961,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at961.fail("unknown field");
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
    for (k972, x973) in v.as_object().into_iter().flatten() {
        let at974 = &At::Key(at, k972);
        match k972.as_str() {
            "outcome" => {
                check_node_take_outcome(x973, at974)?;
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
            "stock" => {
                check_node_take_lost_stock(x973, at974)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x973, at974).is_ok())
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

fn check_node_template_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "workload"), at, "missing field workload")?;
    refuse(missing(v, "resources"), at, "missing field resources")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    for (k975, x976) in v.as_object().into_iter().flatten() {
        let at977 = &At::Key(at, k975);
        match k975.as_str() {
            "mutation" => {
                check_node_mutation_request(x976, at977)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x976, at977)?;
            }
            "workload" => {
                check_node_workload(x976, at977)?;
            }
            "resources" => {
                check_resource_request(x976, at977)?;
            }
            "artifact_id" => {
                check_artifact_id(x976, at977)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x976, at977).is_ok())
                    + usize::from(x976.is_null());
                refuse(
                    matched != 1,
                    at977,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x976, at977)?;
            }
            "hydrate" => {
                refuse(!(x976.is_boolean()), at977, "not boolean")?;
            }
            _ => {
                return at977.fail("unknown field");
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
    for (k978, x979) in v.as_object().into_iter().flatten() {
        let at980 = &At::Key(at, k978);
        match k978.as_str() {
            "mutation" => {
                check_node_mutation_request(x979, at980)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x979, at980)?;
            }
            "object_compression" => {
                check_object_compression(x979, at980)?;
            }
            "origin" => {
                refuse(!(x979.is_string()), at980, "not string")?;
                refuse(chars_below(x979, 1), at980, "shorter than 1 characters")?;
                refuse(chars_above(x979, 128), at980, "longer than 128 characters")?;
            }
            "source" => {
                check_registered_template_ref(x979, at980)?;
            }
            "startup" => {
                check_node_publish_startup(x979, at980)?;
            }
            "drop_page_cache" => {
                refuse(!(x979.is_boolean()), at980, "not boolean")?;
            }
            _ => {
                return at980.fail("unknown field");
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
    for (k981, x982) in v.as_object().into_iter().flatten() {
        let at983 = &At::Key(at, k981);
        match k981.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x982, at983)?;
            }
            "manifest" => {
                refuse(!(x982.is_object()), at983, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x982.is_array()), at983, "not array")?;
                refuse(items_above(x982, 5), at983, "more than 5 items")?;
                for (i, x984) in x982.as_array().into_iter().flatten().enumerate() {
                    let at985 = &At::Index(at983, i);
                    refuse(!(x984.is_object()), at985, "not object")?;
                }
            }
            "images" => {
                refuse(!(x982.is_array()), at983, "not array")?;
                refuse(items_below(x982, 1), at983, "fewer than 1 items")?;
                refuse(items_above(x982, 6), at983, "more than 6 items")?;
                for (i, x986) in x982.as_array().into_iter().flatten().enumerate() {
                    let at987 = &At::Index(at983, i);
                    check_published_image(x986, at987)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x982.is_string()), at983, "not string")?;
                refuse(
                    !fits(&RE_3, x982),
                    at983,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x982.is_array()), at983, "not array")?;
                refuse(items_above(x982, 4096), at983, "more than 4096 items")?;
                for (i, x988) in x982.as_array().into_iter().flatten().enumerate() {
                    let at989 = &At::Index(at983, i);
                    check_object_copy_ref(x988, at989)?;
                }
            }
            "durable_location" => {
                refuse(!(x982.is_string()), at983, "not string")?;
                refuse(chars_below(x982, 1), at983, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x982)), at983, "not integer")?;
                refuse(below(x982, 0), at983, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x982, at983)?;
            }
            _ => {
                return at983.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k990, x991) in v.as_object().into_iter().flatten() {
        let at992 = &At::Key(at, k990);
        match k990.as_str() {
            "operation_id" => {
                check_operation_id(x991, at992)?;
            }
            "state" => {
                check_node_toolkit_build_state(x991, at992)?;
            }
            "digest" => {
                check_node_image_digest(x991, at992)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x991)), at992, "not integer")?;
                refuse(below(x991, 1), at992, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x991, at992)?;
            }
            "origin" => {
                refuse(!(x991.is_string()), at992, "not string")?;
                refuse(chars_below(x991, 1), at992, "shorter than 1 characters")?;
                refuse(chars_above(x991, 256), at992, "longer than 256 characters")?;
            }
            "error" => {
                refuse(!(x991.is_string()), at992, "not string")?;
                refuse(
                    chars_above(x991, 4096),
                    at992,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at992.fail("unknown field");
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
    for (k993, x994) in v.as_object().into_iter().flatten() {
        let at995 = &At::Key(at, k993);
        match k993.as_str() {
            "operation_id" => {
                check_operation_id(x994, at995)?;
            }
            "toolkit" => {
                check_artifact_id(x994, at995)?;
            }
            "tenant_id" => {
                check_tenant_id(x994, at995)?;
            }
            "source" => {
                check_node_toolkit_source(x994, at995)?;
            }
            "format" => {
                check_node_toolkit_format(x994, at995)?;
            }
            "extract" => {
                refuse(!(x994.is_boolean()), at995, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x994, at995)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x994)), at995, "not integer")?;
                refuse(below(x994, 4096), at995, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x994)), at995, "not integer")?;
                refuse(below(x994, 0), at995, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x994.is_array()), at995, "not array")?;
                refuse(items_above(x994, 256), at995, "more than 256 items")?;
                for (i, x996) in x994.as_array().into_iter().flatten().enumerate() {
                    let at997 = &At::Index(at995, i);
                    refuse(!(x996.is_string()), at997, "not string")?;
                    refuse(chars_below(x996, 1), at997, "shorter than 1 characters")?;
                    refuse(chars_above(x996, 253), at997, "longer than 253 characters")?;
                }
            }
            _ => {
                return at995.fail("unknown field");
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
    for (k998, x999) in v.as_object().into_iter().flatten() {
        let at1000 = &At::Key(at, k998);
        match k998.as_str() {
            "toolkit" => {
                check_artifact_id(x999, at1000)?;
            }
            "digest" => {
                check_node_image_digest(x999, at1000)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x999)), at1000, "not integer")?;
                refuse(below(x999, 1), at1000, "below 1")?;
            }
            "path" => {
                refuse(!(x999.is_string()), at1000, "not string")?;
                refuse(chars_below(x999, 2), at1000, "shorter than 2 characters")?;
                refuse(
                    chars_above(x999, 4096),
                    at1000,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x999, at1000)?;
            }
            "index" => {
                refuse(!(is_integer(x999)), at1000, "not integer")?;
                refuse(below(x999, 0), at1000, "below 0")?;
                refuse(above(x999, 23), at1000, "above 23")?;
            }
            "copy" => {
                refuse(!(x999.is_string()), at1000, "not string")?;
                refuse(!fits(&RE_4, x999), at1000, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1000.fail("unknown field");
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
    for (k1001, x1002) in v.as_object().into_iter().flatten() {
        let at1003 = &At::Key(at, k1001);
        match k1001.as_str() {
            "uid" => {
                refuse(!(is_integer(x1002)), at1003, "not integer")?;
                refuse(below(x1002, 0), at1003, "below 0")?;
                refuse(above(x1002, 4294967294), at1003, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x1002)), at1003, "not integer")?;
                refuse(below(x1002, 0), at1003, "below 0")?;
                refuse(above(x1002, 4294967294), at1003, "above 4294967294")?;
            }
            _ => {
                return at1003.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k1004, x1005) in v.as_object().into_iter().flatten() {
        let at1006 = &At::Key(at, k1004);
        match k1004.as_str() {
            "url" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 8), at1006, "shorter than 8 characters")?;
                refuse(
                    chars_above(x1005, 4096),
                    at1006,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 8), at1006, "shorter than 8 characters")?;
                refuse(
                    chars_above(x1005, 1024),
                    at1006,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 1), at1006, "shorter than 1 characters")?;
                refuse(chars_above(x1005, 64), at1006, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 1), at1006, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1005, 256),
                    at1006,
                    "longer than 256 characters",
                )?;
            }
            "secret_access_key" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 1), at1006, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1005, 1024),
                    at1006,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x1005.is_string()), at1006, "not string")?;
                refuse(chars_below(x1005, 1), at1006, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1005, 4096),
                    at1006,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1006.fail("unknown field");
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
    for (k1007, x1008) in v.as_object().into_iter().flatten() {
        let at1009 = &At::Key(at, k1007);
        match k1007.as_str() {
            "mutation" => {
                check_node_mutation_request(x1008, at1009)?;
            }
            "expected_instance" => {
                check_node_instance_key(x1008, at1009)?;
            }
            "run" => {
                check_node_run_fence(x1008, at1009)?;
            }
            "update" => {
                check_update_environment_request(x1008, at1009)?;
            }
            _ => {
                return at1009.fail("unknown field");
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
    for (k1010, x1011) in v.as_object().into_iter().flatten() {
        let at1012 = &At::Key(at, k1010);
        match k1010.as_str() {
            "mutation" => {
                check_node_mutation_request(x1011, at1012)?;
            }
            "expected_instance" => {
                check_node_instance_key(x1011, at1012)?;
            }
            "run" => {
                check_node_run_fence(x1011, at1012)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1011)), at1012, "not integer")?;
                refuse(below(x1011, 1), at1012, "below 1")?;
            }
            "network" => {
                check_node_network_input(x1011, at1012)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x1011)), at1012, "not integer")?;
                refuse(below(x1011, 1), at1012, "below 1")?;
                refuse(above(x1011, 30000), at1012, "above 30000")?;
            }
            _ => {
                return at1012.fail("unknown field");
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
    for (k1013, x1014) in v.as_object().into_iter().flatten() {
        let at1015 = &At::Key(at, k1013);
        match k1013.as_str() {
            "tenant_id" => {
                check_tenant_id(x1014, at1015)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x1014, at1015)?;
            }
            _ => {
                return at1015.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k1016, x1017) in v.as_object().into_iter().flatten() {
        let at1018 = &At::Key(at, k1016);
        match k1016.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x1017, at1018)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x1017, at1018).is_ok())
                    + usize::from(x1017.is_null());
                refuse(
                    matched != 1,
                    at1018,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1018.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1019, x1020) in v.as_object().into_iter().flatten() {
        let at1021 = &At::Key(at, k1019);
        match k1019.as_str() {
            "tenant_id" => {
                check_tenant_id(x1020, at1021)?;
            }
            "key" => {
                check_warm_key(x1020, at1021)?;
            }
            _ => {
                return at1021.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1022, x1023) in v.as_object().into_iter().flatten() {
        let at1024 = &At::Key(at, k1022);
        match k1022.as_str() {
            "sandboxes" => {
                refuse(!(x1023.is_array()), at1024, "not array")?;
                refuse(items_above(x1023, 1024), at1024, "more than 1024 items")?;
                for (i, x1025) in x1023.as_array().into_iter().flatten().enumerate() {
                    let at1026 = &At::Index(at1024, i);
                    check_node_warm_listed(x1025, at1026)?;
                }
            }
            "truncated" => {
                refuse(!(x1023.is_boolean()), at1024, "not boolean")?;
            }
            _ => {
                return at1024.fail("unknown field");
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
    for (k1027, x1028) in v.as_object().into_iter().flatten() {
        let at1029 = &At::Key(at, k1027);
        match k1027.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1028, at1029)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1028)), at1029, "not integer")?;
                refuse(below(x1028, 0), at1029, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1028.is_boolean()), at1029, "not boolean")?;
            }
            _ => {
                return at1029.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1030, x1031) in v.as_object().into_iter().flatten() {
        let at1032 = &At::Key(at, k1030);
        match k1030.as_str() {
            "key" => {
                check_warm_key(x1031, at1032)?;
            }
            "frozen" => {
                refuse(!(x1031.is_boolean()), at1032, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x1031.is_boolean()), at1032, "not boolean")?;
            }
            _ => {
                return at1032.fail("unknown field");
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
    for (k1033, x1034) in v.as_object().into_iter().flatten() {
        let at1035 = &At::Key(at, k1033);
        match k1033.as_str() {
            "epoch" => {
                check_feed_epoch(x1034, at1035)?;
            }
            "reset" => {
                refuse(!(x1034.is_boolean()), at1035, "not boolean")?;
            }
            "more" => {
                refuse(!(x1034.is_boolean()), at1035, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x1034)), at1035, "not integer")?;
                refuse(below(x1034, 0), at1035, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x1034)), at1035, "not integer")?;
                refuse(below(x1034, 0), at1035, "below 0")?;
            }
            "events" => {
                refuse(!(x1034.is_array()), at1035, "not array")?;
                for (i, x1036) in x1034.as_array().into_iter().flatten().enumerate() {
                    let at1037 = &At::Index(at1035, i);
                    check_node_watch_event(x1036, at1037)?;
                }
            }
            _ => {
                return at1035.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k1038, x1039) in v.as_object().into_iter().flatten() {
        let at1040 = &At::Key(at, k1038);
        match k1038.as_str() {
            "revision" => {
                refuse(!(is_integer(x1039)), at1040, "not integer")?;
                refuse(below(x1039, 1), at1040, "below 1")?;
            }
            "node" => {
                check_node_record(x1039, at1040)?;
            }
            _ => {
                return at1040.fail("unknown field");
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
    for (k1041, x1042) in v.as_object().into_iter().flatten() {
        let at1043 = &At::Key(at, k1041);
        match k1041.as_str() {
            "restart_application" => {
                refuse(!(x1042.is_boolean()), at1043, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x1042, at1043)?;
            }
            "start" => {
                check_node_start(x1042, at1043)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x1042)), at1043, "not integer")?;
                refuse(below(x1042, 1), at1043, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1042, at1043)?;
            }
            "network" => {
                check_node_network_input(x1042, at1043)?;
            }
            "labels" => {
                refuse(!(x1042.is_object()), at1043, "not object")?;
                for (k1044, x1045) in x1042.as_object().into_iter().flatten() {
                    let at1046 = &At::Key(at1043, k1044);
                    refuse(!(x1045.is_string()), at1046, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x1042, at1043)?;
            }
            "limits" => {
                check_sandbox_limits(x1042, at1043)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1042, at1043)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x1042, at1043)?;
            }
            "remote_memory" => {
                refuse(!(x1042.is_array()), at1043, "not array")?;
                refuse(items_above(x1042, 1), at1043, "more than 1 items")?;
                refuse(!unique(x1042), at1043, "items repeat")?;
                for (i, x1047) in x1042.as_array().into_iter().flatten().enumerate() {
                    let at1048 = &At::Index(at1043, i);
                    check_remote_memory_backend(x1047, at1048)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x1042, at1043)?;
            }
            "archive_target" => {
                check_archive_target(x1042, at1043)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1042)), at1043, "not integer")?;
                refuse(below(x1042, 0), at1043, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1042, at1043)?;
            }
            "env" => {
                refuse(!(x1042.is_object()), at1043, "not object")?;
                refuse(fields_above(x1042, 128), at1043, "more than 128 fields")?;
                for (k1049, x1050) in x1042.as_object().into_iter().flatten() {
                    let at1051 = &At::Key(at1043, k1049);
                    refuse(!(x1050.is_string()), at1051, "not string")?;
                    refuse(
                        chars_above(x1050, 32768),
                        at1051,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at1043.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k1052, x1053) in v.as_object().into_iter().flatten() {
        let at1054 = &At::Key(at, k1052);
        match k1052.as_str() {
            "nodes" => {
                refuse(!(x1053.is_array()), at1054, "not array")?;
                for (i, x1055) in x1053.as_array().into_iter().flatten().enumerate() {
                    let at1056 = &At::Index(at1054, i);
                    check_node_heard(x1055, at1056)?;
                }
            }
            _ => {
                return at1054.fail("unknown field");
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
    for (k1057, x1058) in v.as_object().into_iter().flatten() {
        let at1059 = &At::Key(at, k1057);
        match k1057.as_str() {
            "name" => {
                check_origin_object_name(x1058, at1059)?;
            }
            "copy" => {
                check_copy_id(x1058, at1059)?;
            }
            "new" => {
                refuse(!(x1058.is_boolean()), at1059, "not boolean")?;
            }
            _ => {
                return at1059.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k1060, x1061) in v.as_object().into_iter().flatten() {
        let at1062 = &At::Key(at, k1060);
        match k1060.as_str() {
            "reached" => {
                refuse(!(x1061.is_array()), at1062, "not array")?;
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

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1065, x1066) in v.as_object().into_iter().flatten() {
        let at1067 = &At::Key(at, k1065);
        match k1065.as_str() {
            "keys" => {
                refuse(!(x1066.is_array()), at1067, "not array")?;
                refuse(items_above(x1066, 1000), at1067, "more than 1000 items")?;
                for (i, x1068) in x1066.as_array().into_iter().flatten().enumerate() {
                    let at1069 = &At::Index(at1067, i);
                    check_origin_object_key(x1068, at1069)?;
                }
            }
            _ => {
                return at1067.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k1070, x1071) in v.as_object().into_iter().flatten() {
        let at1072 = &At::Key(at, k1070);
        match k1070.as_str() {
            "operations" => {
                refuse(!(x1071.is_array()), at1072, "not array")?;
                for (i, x1073) in x1071.as_array().into_iter().flatten().enumerate() {
                    let at1074 = &At::Index(at1072, i);
                    check_internal_operation_view(x1073, at1074)?;
                }
            }
            _ => {
                return at1072.fail("unknown field");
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
    for (k1075, x1076) in v.as_object().into_iter().flatten() {
        let at1077 = &At::Key(at, k1075);
        match k1075.as_str() {
            "operation_id" => {
                check_operation_id(x1076, at1077)?;
            }
            "tenant_id" => {
                check_tenant_id(x1076, at1077)?;
            }
            "idempotency_key" => {
                refuse(!(x1076.is_string()), at1077, "not string")?;
                refuse(chars_below(x1076, 1), at1077, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1076, 256),
                    at1077,
                    "longer than 256 characters",
                )?;
            }
            "request_digest" => {
                check_manifest_digest(x1076, at1077)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x1076, at1077).is_ok())
                    + usize::from(x1076.is_null());
                refuse(
                    matched != 1,
                    at1077,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x1076, at1077)?;
            }
            "requested_completion" => {
                check_requested_completion(x1076, at1077)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x1076, at1077).is_ok())
                    + usize::from(x1076.is_null());
                refuse(
                    matched != 1,
                    at1077,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x1076, at1077).is_ok())
                    + usize::from(x1076.is_null());
                refuse(
                    matched != 1,
                    at1077,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1076.is_array()), at1077, "not array")?;
                for (i, x1078) in x1076.as_array().into_iter().flatten().enumerate() {
                    let at1079 = &At::Index(at1077, i);
                    check_internal_operation_child(x1078, at1079)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x1076)), at1077, "not integer")?;
            }
            _ => {
                return at1077.fail("unknown field");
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
    for (k1080, x1081) in v.as_object().into_iter().flatten() {
        let at1082 = &At::Key(at, k1080);
        match k1080.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x1081)), at1082, "not integer")?;
                refuse(below(x1081, 1), at1082, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x1081, at1082)?;
            }
            _ => {
                return at1082.fail("unknown field");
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
    for (k1083, x1084) in v.as_object().into_iter().flatten() {
        let at1085 = &At::Key(at, k1083);
        match k1083.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x1084)), at1085, "not integer")?;
                refuse(below(x1084, 0), at1085, "below 0")?;
            }
            "events" => {
                refuse(!(x1084.is_array()), at1085, "not array")?;
                for (i, x1086) in x1084.as_array().into_iter().flatten().enumerate() {
                    let at1087 = &At::Index(at1085, i);
                    check_operation_event(x1086, at1087)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x1084) || x1084.is_null()),
                    at1085,
                    "not integer or null",
                )?;
            }
            _ => {
                return at1085.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1088, x1089) in v.as_object().into_iter().flatten() {
        let at1090 = &At::Key(at, k1088);
        match k1088.as_str() {
            "error" => {
                check_internal_error(x1089, at1090)?;
            }
            "caller" => {
                check_node_instance_key(x1089, at1090)?;
            }
            _ => {
                return at1090.fail("unknown field");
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
    for (k1091, x1092) in v.as_object().into_iter().flatten() {
        let at1093 = &At::Key(at, k1091);
        match k1091.as_str() {
            "operation_id" => {
                check_operation_id(x1092, at1093)?;
            }
            "revision" => {
                refuse(!(is_integer(x1092)), at1093, "not integer")?;
                refuse(below(x1092, 0), at1093, "below 0")?;
            }
            _ => {
                return at1093.fail("unknown field");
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
    for (k1094, x1095) in v.as_object().into_iter().flatten() {
        let at1096 = &At::Key(at, k1094);
        match k1094.as_str() {
            "operation_id" => {
                check_operation_id(x1095, at1096)?;
            }
            "granted" => {
                refuse(!(x1095.is_boolean()), at1096, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1095.is_string()), at1096, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1095)), at1096, "not integer")?;
                refuse(below(x1095, 1), at1096, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1095)), at1096, "not integer")?;
            }
            _ => {
                return at1096.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k1097, x1098) in v.as_object().into_iter().flatten() {
        let at1099 = &At::Key(at, k1097);
        match k1097.as_str() {
            "holder" => {
                refuse(!(x1098.is_string()), at1099, "not string")?;
                refuse(chars_below(x1098, 1), at1099, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1098, 256),
                    at1099,
                    "longer than 256 characters",
                )?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x1098)), at1099, "not integer")?;
                refuse(below(x1098, 1), at1099, "below 1")?;
                refuse(above(x1098, 3600), at1099, "above 3600")?;
            }
            _ => {
                return at1099.fail("unknown field");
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
    for (k1100, x1101) in v.as_object().into_iter().flatten() {
        let at1102 = &At::Key(at, k1100);
        match k1100.as_str() {
            "operations" => {
                refuse(!(x1101.is_array()), at1102, "not array")?;
                refuse(items_above(x1101, 512), at1102, "more than 512 items")?;
                for (i, x1103) in x1101.as_array().into_iter().flatten().enumerate() {
                    let at1104 = &At::Index(at1102, i);
                    check_operation_known(x1103, at1104)?;
                }
            }
            _ => {
                return at1102.fail("unknown field");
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
    for (k1105, x1106) in v.as_object().into_iter().flatten() {
        let at1107 = &At::Key(at, k1105);
        match k1105.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 1), at1107, "below 1")?;
            }
            "holder" => {
                refuse(!(x1106.is_string()), at1107, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1106)), at1107, "not integer")?;
                refuse(below(x1106, 1), at1107, "below 1")?;
            }
            "status" => {
                check_operation_status(x1106, at1107)?;
            }
            "phase" => {
                check_operation_phase(x1106, at1107)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1106, at1107).is_ok())
                    + usize::from(x1106.is_null());
                refuse(
                    matched != 1,
                    at1107,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1106, at1107).is_ok())
                    + usize::from(x1106.is_null());
                refuse(
                    matched != 1,
                    at1107,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1106.is_array()), at1107, "not array")?;
                for (i, x1108) in x1106.as_array().into_iter().flatten().enumerate() {
                    let at1109 = &At::Index(at1107, i);
                    check_internal_operation_child(x1108, at1109)?;
                }
            }
            "result" => {
                refuse(
                    !(x1106.is_object() || x1106.is_null()),
                    at1107,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1106, at1107).is_ok())
                    + usize::from(x1106.is_null());
                refuse(
                    matched != 1,
                    at1107,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1107.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1110, x1111) in v.as_object().into_iter().flatten() {
        let at1112 = &At::Key(at, k1110);
        match k1110.as_str() {
            "copies" => {
                refuse(!(x1111.is_array()), at1112, "not array")?;
                for (i, x1113) in x1111.as_array().into_iter().flatten().enumerate() {
                    let at1114 = &At::Index(at1112, i);
                    check_origin_copies_answer_copies_item(x1113, at1114)?;
                }
            }
            _ => {
                return at1112.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1115, x1116) in v.as_object().into_iter().flatten() {
        let at1117 = &At::Key(at, k1115);
        match k1115.as_str() {
            "name" => {
                refuse(!(x1116.is_string()), at1117, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1116.is_string() || x1116.is_null()),
                    at1117,
                    "not string or null",
                )?;
            }
            _ => {
                return at1117.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1118, x1119) in v.as_object().into_iter().flatten() {
        let at1120 = &At::Key(at, k1118);
        match k1118.as_str() {
            "names" => {
                refuse(!(x1119.is_array()), at1120, "not array")?;
                refuse(items_below(x1119, 1), at1120, "fewer than 1 items")?;
                refuse(items_above(x1119, 4096), at1120, "more than 4096 items")?;
                refuse(!unique(x1119), at1120, "items repeat")?;
                for (i, x1121) in x1119.as_array().into_iter().flatten().enumerate() {
                    let at1122 = &At::Index(at1120, i);
                    refuse(!(x1121.is_string()), at1122, "not string")?;
                    refuse(chars_below(x1121, 1), at1122, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1120.fail("unknown field");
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
    for (k1123, x1124) in v.as_object().into_iter().flatten() {
        let at1125 = &At::Key(at, k1123);
        match k1123.as_str() {
            "keys" => {
                refuse(!(x1124.is_array()), at1125, "not array")?;
                for (i, x1126) in x1124.as_array().into_iter().flatten().enumerate() {
                    let at1127 = &At::Index(at1125, i);
                    check_origin_copy_key(x1126, at1127)?;
                }
            }
            "next" => {
                let matched = usize::from(check_origin_copy_key(x1124, at1125).is_ok())
                    + usize::from(x1124.is_null());
                refuse(
                    matched != 1,
                    at1125,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1125.fail("unknown field");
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
    for (k1128, x1129) in v.as_object().into_iter().flatten() {
        let at1130 = &At::Key(at, k1128);
        match k1128.as_str() {
            "lost" => {
                refuse(!(is_integer(x1129)), at1130, "not integer")?;
                refuse(below(x1129, 0), at1130, "below 0")?;
            }
            _ => {
                return at1130.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_missing_copies(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1131, x1132) in v.as_object().into_iter().flatten() {
        let at1133 = &At::Key(at, k1131);
        match k1131.as_str() {
            "keys" => {
                refuse(!(x1132.is_array()), at1133, "not array")?;
                refuse(items_below(x1132, 1), at1133, "fewer than 1 items")?;
                refuse(items_above(x1132, 256), at1133, "more than 256 items")?;
                refuse(!unique(x1132), at1133, "items repeat")?;
                for (i, x1134) in x1132.as_array().into_iter().flatten().enumerate() {
                    let at1135 = &At::Index(at1133, i);
                    check_origin_copy_key(x1134, at1135)?;
                }
            }
            _ => {
                return at1133.fail("unknown field");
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
    for (k1136, x1137) in v.as_object().into_iter().flatten() {
        let at1138 = &At::Key(at, k1136);
        match k1136.as_str() {
            "root" => {
                check_blob_digest(x1137, at1138)?;
            }
            "holders" => {
                refuse(!(x1137.is_array()), at1138, "not array")?;
                refuse(items_below(x1137, 1), at1138, "fewer than 1 items")?;
                refuse(items_above(x1137, 16), at1138, "more than 16 items")?;
                refuse(!unique(x1137), at1138, "items repeat")?;
                for (i, x1139) in x1137.as_array().into_iter().flatten().enumerate() {
                    let at1140 = &At::Index(at1138, i);
                    check_node_instance_key(x1139, at1140)?;
                }
            }
            _ => {
                return at1138.fail("unknown field");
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
    for (k1141, x1142) in v.as_object().into_iter().flatten() {
        let at1143 = &At::Key(at, k1141);
        match k1141.as_str() {
            "instance" => {
                check_node_instance_key(x1142, at1143)?;
            }
            "endpoint_id" => {
                refuse(!(x1142.is_string()), at1143, "not string")?;
                refuse(chars_below(x1142, 1), at1143, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1142, 256),
                    at1143,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1142.is_array()), at1143, "not array")?;
                refuse(items_above(x1142, 32), at1143, "more than 32 items")?;
                for (i, x1144) in x1142.as_array().into_iter().flatten().enumerate() {
                    let at1145 = &At::Index(at1143, i);
                    refuse(!(x1144.is_string()), at1145, "not string")?;
                }
            }
            _ => {
                return at1143.fail("unknown field");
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
    for (k1146, x1147) in v.as_object().into_iter().flatten() {
        let at1148 = &At::Key(at, k1146);
        match k1146.as_str() {
            "kind" => {
                refuse(!(x1147.is_string()), at1148, "not string")?;
                refuse(
                    !(matches!(x1147.as_str(), Some("pending"))),
                    at1148,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1147, at1148)?;
            }
            "tenancy" => {
                check_tenancy(x1147, at1148)?;
            }
            "operation_id" => {
                check_operation_id(x1147, at1148)?;
            }
            _ => {
                return at1148.fail("unknown field");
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
    for (k1149, x1150) in v.as_object().into_iter().flatten() {
        let at1151 = &At::Key(at, k1149);
        match k1149.as_str() {
            "artifact_id" => {
                check_artifact_id(x1150, at1151)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1150, at1151)?;
            }
            "source" => {
                check_node_instance_key(x1150, at1151)?;
            }
            "resume_mode" => {
                check_resume_mode(x1150, at1151)?;
            }
            "operation_id" => {
                check_operation_id(x1150, at1151)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1150)), at1151, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1150)), at1151, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1150.is_boolean()), at1151, "not boolean")?;
            }
            _ => {
                return at1151.fail("unknown field");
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
    for (k1152, x1153) in v.as_object().into_iter().flatten() {
        let at1154 = &At::Key(at, k1152);
        match k1152.as_str() {
            "role" => {
                check_published_image_role(x1153, at1154)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1153, at1154)?;
            }
            "filesystem" => {
                check_template_filesystem(x1153, at1154)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1153, at1154).is_ok())
                    + usize::from(x1153.is_null());
                refuse(
                    matched != 1,
                    at1154,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1154.fail("unknown field");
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
    for (k1155, x1156) in v.as_object().into_iter().flatten() {
        let at1157 = &At::Key(at, k1155);
        match k1155.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1156, at1157)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1156, at1157)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1156)), at1157, "not integer")?;
                refuse(below(x1156, 1), at1157, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1156)), at1157, "not integer")?;
                refuse(below(x1156, 128), at1157, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1156, at1157)?;
            }
            _ => {
                return at1157.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1158, x1159) in v.as_object().into_iter().flatten() {
        let at1160 = &At::Key(at, k1158);
        match k1158.as_str() {
            "digest" => {
                check_node_image_digest(x1159, at1160)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1159)), at1160, "not integer")?;
                refuse(below(x1159, 1), at1160, "below 1")?;
            }
            "copy" => {
                refuse(!(x1159.is_string()), at1160, "not string")?;
                refuse(!fits(&RE_4, x1159), at1160, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1160.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1161, x1162) in v.as_object().into_iter().flatten() {
        let at1163 = &At::Key(at, k1161);
        match k1161.as_str() {
            "toolkits" => {
                refuse(!(x1162.is_array()), at1163, "not array")?;
                for (i, x1164) in x1162.as_array().into_iter().flatten().enumerate() {
                    let at1165 = &At::Index(at1163, i);
                    check_pushed_toolkit(x1164, at1165)?;
                }
            }
            _ => {
                return at1163.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1166) in v.as_array().into_iter().flatten().enumerate() {
        let at1167 = &At::Index(at, i);
        check_remote_memory_backend(x1166, at1167)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1168) in v.as_array().into_iter().flatten().enumerate() {
        let at1169 = &At::Index(at, i);
        check_rootfs_realization(x1168, at1169)?;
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
    for (k1170, x1171) in v.as_object().into_iter().flatten() {
        let at1172 = &At::Key(at, k1170);
        match k1170.as_str() {
            "publication_root" => {
                refuse(!(x1171.is_boolean()), at1172, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1171.is_boolean()), at1172, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
                refuse(!fits(&RE_1, x1171), at1172, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1171.is_array()), at1172, "not array")?;
                refuse(items_above(x1171, 8), at1172, "more than 8 items")?;
                for (i, x1173) in x1171.as_array().into_iter().flatten().enumerate() {
                    let at1174 = &At::Index(at1172, i);
                    check_range_provider_hint(x1173, at1174)?;
                }
            }
            "partial" => {
                refuse(!(x1171.is_boolean()), at1172, "not boolean")?;
                refuse(!(x1171.as_bool() == Some(true)), at1172, "not true")?;
            }
            _ => {
                return at1172.fail("unknown field");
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
    for (k1175, x1176) in v.as_object().into_iter().flatten() {
        let at1177 = &At::Key(at, k1175);
        match k1175.as_str() {
            "publication_root" => {
                refuse(!(x1176.is_boolean()), at1177, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1176.is_boolean()), at1177, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1176, at1177).is_ok())
                    + usize::from(x1176.is_null());
                refuse(
                    matched != 1,
                    at1177,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1176.is_string()), at1177, "not string")?;
                refuse(!fits(&RE_1, x1176), at1177, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1176, at1177).is_ok())
                    + usize::from(x1176.is_null());
                refuse(
                    matched != 1,
                    at1177,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1176.is_string()), at1177, "not string")?;
                refuse(chars_below(x1176, 1), at1177, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1176, 240),
                    at1177,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1176, at1177).is_ok())
                    + usize::from(x1176.is_null());
                refuse(
                    matched != 1,
                    at1177,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1177.fail("unknown field");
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
    for (k1178, x1179) in v.as_object().into_iter().flatten() {
        let at1180 = &At::Key(at, k1178);
        match k1178.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1179.is_string()), at1180, "not string")?;
                refuse(chars_below(x1179, 1), at1180, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1179, 256),
                    at1180,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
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
            "members_generation" => {
                refuse(
                    !(x1179.is_string() || x1179.is_null()),
                    at1180,
                    "not string or null",
                )?;
                refuse(chars_above(x1179, 64), at1180, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1179.is_array()), at1180, "not array")?;
                refuse(items_above(x1179, 64), at1180, "more than 64 items")?;
                for (i, x1181) in x1179.as_array().into_iter().flatten().enumerate() {
                    let at1182 = &At::Index(at1180, i);
                    check_range_discovery_interest(x1181, at1182)?;
                }
            }
            _ => {
                return at1180.fail("unknown field");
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
    for (k1183, x1184) in v.as_object().into_iter().flatten() {
        let at1185 = &At::Key(at, k1183);
        match k1183.as_str() {
            "members_generation" => {
                refuse(!(x1184.is_string()), at1185, "not string")?;
                refuse(chars_below(x1184, 1), at1185, "shorter than 1 characters")?;
                refuse(chars_above(x1184, 64), at1185, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1184)), at1185, "not integer")?;
                refuse(below(x1184, 0), at1185, "below 0")?;
            }
            "members" => {
                refuse(!(x1184.is_array()), at1185, "not array")?;
                refuse(items_above(x1184, 256), at1185, "more than 256 items")?;
                for (i, x1186) in x1184.as_array().into_iter().flatten().enumerate() {
                    let at1187 = &At::Index(at1185, i);
                    check_range_peer_member(x1186, at1187)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1184.is_string() || x1184.is_null()),
                    at1185,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1184, 256),
                    at1185,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1184.is_array()), at1185, "not array")?;
                refuse(items_above(x1184, 64), at1185, "more than 64 items")?;
                for (i, x1188) in x1184.as_array().into_iter().flatten().enumerate() {
                    let at1189 = &At::Index(at1185, i);
                    check_range_discovery_coverage(x1188, at1189)?;
                }
            }
            _ => {
                return at1185.fail("unknown field");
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
    for (k1190, x1191) in v.as_object().into_iter().flatten() {
        let at1192 = &At::Key(at, k1190);
        match k1190.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1191, at1192)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1191)), at1192, "not integer")?;
                refuse(below(x1191, 0), at1192, "below 0")?;
            }
            _ => {
                return at1192.fail("unknown field");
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
    for (k1193, x1194) in v.as_object().into_iter().flatten() {
        let at1195 = &At::Key(at, k1193);
        match k1193.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1194, at1195)?;
            }
            "direct_addresses" => {
                refuse(!(x1194.is_array()), at1195, "not array")?;
                refuse(items_above(x1194, 32), at1195, "more than 32 items")?;
                for (i, x1196) in x1194.as_array().into_iter().flatten().enumerate() {
                    let at1197 = &At::Index(at1195, i);
                    refuse(!(x1196.is_string()), at1197, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1194.is_string()), at1195, "not string")?;
                refuse(
                    !fits(&RE_21, x1194),
                    at1195,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1194.is_string()), at1195, "not string")?;
                refuse(
                    !fits(&RE_21, x1194),
                    at1195,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1194)), at1195, "not integer")?;
                refuse(below(x1194, 0), at1195, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1194)), at1195, "not integer")?;
                refuse(below(x1194, 0), at1195, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1194)), at1195, "not integer")?;
                refuse(below(x1194, 0), at1195, "below 0")?;
            }
            _ => {
                return at1195.fail("unknown field");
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
    for (k1198, x1199) in v.as_object().into_iter().flatten() {
        let at1200 = &At::Key(at, k1198);
        match k1198.as_str() {
            "artifact_id" => {
                check_artifact_id(x1199, at1200)?;
            }
            "kind" => {
                check_artifact_kind(x1199, at1200)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1199, at1200)?;
            }
            "tenant_id" => {
                check_tenant_id(x1199, at1200)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1199.is_string()), at1200, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1199.is_string()), at1200, "not string")?;
                refuse(chars_below(x1199, 1), at1200, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1199, at1200)?;
            }
            "agent_wire" => {
                check_agent_wire(x1199, at1200)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1199, at1200).is_ok())
                    + usize::from(x1199.is_null());
                refuse(
                    matched != 1,
                    at1200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1199, at1200)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1199) || x1199.is_null()),
                    at1200,
                    "not integer or null",
                )?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1199) || x1199.is_null()),
                    at1200,
                    "not integer or null",
                )?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1199) || x1199.is_null()),
                    at1200,
                    "not integer or null",
                )?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
                refuse(below(x1199, 1), at1200, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1199.is_string()), at1200, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1199)), at1200, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1199, at1200).is_ok())
                    + usize::from(x1199.is_null());
                refuse(
                    matched != 1,
                    at1200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1199, at1200).is_ok())
                    + usize::from(x1199.is_null());
                refuse(
                    matched != 1,
                    at1200,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1199.is_array()), at1200, "not array")?;
                refuse(items_above(x1199, 8), at1200, "more than 8 items")?;
                for (i, x1201) in x1199.as_array().into_iter().flatten().enumerate() {
                    let at1202 = &At::Index(at1200, i);
                    check_peer_holder(x1201, at1202)?;
                }
            }
            _ => {
                return at1200.fail("unknown field");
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
    for (k1203, x1204) in v.as_object().into_iter().flatten() {
        let at1205 = &At::Key(at, k1203);
        match k1203.as_str() {
            "cell_id" => {
                refuse(!(x1204.is_string()), at1205, "not string")?;
            }
            "granted" => {
                refuse(!(x1204.is_boolean()), at1205, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1204.is_string()), at1205, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1204)), at1205, "not integer")?;
                refuse(below(x1204, 1), at1205, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1204)), at1205, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1204)), at1205, "not integer")?;
            }
            _ => {
                return at1205.fail("unknown field");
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
    for (k1206, x1207) in v.as_object().into_iter().flatten() {
        let at1208 = &At::Key(at, k1206);
        match k1206.as_str() {
            "holder" => {
                refuse(!(x1207.is_string()), at1208, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1207)), at1208, "not integer")?;
                refuse(below(x1207, 1), at1208, "below 1")?;
                refuse(above(x1207, 300), at1208, "above 300")?;
            }
            "release" => {
                refuse(!(x1207.is_boolean()), at1208, "not boolean")?;
            }
            _ => {
                return at1208.fail("unknown field");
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
    for (k1209, x1210) in v.as_object().into_iter().flatten() {
        let at1211 = &At::Key(at, k1209);
        match k1209.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1210, at1211)?;
            }
            "tenancy" => {
                check_tenancy(x1210, at1211)?;
            }
            "operation_id" => {
                check_operation_id(x1210, at1211)?;
            }
            _ => {
                return at1211.fail("unknown field");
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
    for (k1212, x1213) in v.as_object().into_iter().flatten() {
        let at1214 = &At::Key(at, k1212);
        match k1212.as_str() {
            "artifact_id" => {
                check_artifact_id(x1213, at1214)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1213, at1214)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1213.is_string()), at1214, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1213.is_string()), at1214, "not string")?;
                refuse(chars_below(x1213, 1), at1214, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1213, at1214)?;
            }
            "agent_wire" => {
                check_agent_wire(x1213, at1214)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1213, at1214)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1213)), at1214, "not integer")?;
                refuse(below(x1213, 1), at1214, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1213)), at1214, "not integer")?;
                refuse(below(x1213, 1), at1214, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1213)), at1214, "not integer")?;
                refuse(below(x1213, 1), at1214, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1213)), at1214, "not integer")?;
                refuse(below(x1213, 1), at1214, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1213.is_string()), at1214, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1213, at1214).is_ok())
                    + usize::from(x1213.is_null());
                refuse(
                    matched != 1,
                    at1214,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1213, at1214).is_ok())
                    + usize::from(x1213.is_null());
                refuse(
                    matched != 1,
                    at1214,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1214.fail("unknown field");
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
    for (k1215, x1216) in v.as_object().into_iter().flatten() {
        let at1217 = &At::Key(at, k1215);
        match k1215.as_str() {
            "runtime" => {
                check_template_runtime(x1216, at1217)?;
            }
            "artifact_id" => {
                check_artifact_id(x1216, at1217)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1216, at1217)?;
            }
            "origin" => {
                refuse(!(x1216.is_string()), at1217, "not string")?;
                refuse(chars_below(x1216, 1), at1217, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1216, 128),
                    at1217,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1216.is_string()), at1217, "not string")?;
                refuse(chars_below(x1216, 1), at1217, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1216.is_array()), at1217, "not array")?;
                refuse(items_above(x1216, 4096), at1217, "more than 4096 items")?;
                for (i, x1218) in x1216.as_array().into_iter().flatten().enumerate() {
                    let at1219 = &At::Index(at1217, i);
                    check_object_copy_ref(x1218, at1219)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1216.is_array()), at1217, "not array")?;
                refuse(items_above(x1216, 5), at1217, "more than 5 items")?;
                for (i, x1220) in x1216.as_array().into_iter().flatten().enumerate() {
                    let at1221 = &At::Index(at1217, i);
                    refuse(!(x1220.is_object()), at1221, "not object")?;
                }
            }
            "backend" => {
                check_node_backend(x1216, at1217)?;
            }
            "startups" => {
                refuse(!(x1216.is_array()), at1217, "not array")?;
                refuse(items_above(x1216, 8), at1217, "more than 8 items")?;
                for (i, x1222) in x1216.as_array().into_iter().flatten().enumerate() {
                    let at1223 = &At::Index(at1217, i);
                    check_registered_startup_ref(x1222, at1223)?;
                }
            }
            "level" => {
                check_distribution_level(x1216, at1217)?;
            }
            "flat_disk" => {
                refuse(!(x1216.is_boolean()), at1217, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1216.is_boolean()), at1217, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1216, at1217)?;
            }
            "kernel" => {
                check_tools_kernel(x1216, at1217)?;
            }
            "mount_slots" => {
                refuse(!(x1216.is_array()), at1217, "not array")?;
                refuse(items_above(x1216, 16), at1217, "more than 16 items")?;
                for (i, x1224) in x1216.as_array().into_iter().flatten().enumerate() {
                    let at1225 = &At::Index(at1217, i);
                    check_template_mount_slot(x1224, at1225)?;
                }
            }
            "start_vm" => {
                check_template_start_vm(x1216, at1217)?;
            }
            _ => {
                return at1217.fail("unknown field");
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
    for (i, x1226) in v.as_array().into_iter().flatten().enumerate() {
        let at1227 = &At::Index(at, i);
        check_remote_memory_backend(x1226, at1227)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1228, x1229) in v.as_object().into_iter().flatten() {
        let at1230 = &At::Key(at, k1228);
        match k1228.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1229, at1230)?;
            }
            "stale" => {
                refuse(!(x1229.is_array()), at1230, "not array")?;
                refuse(items_above(x1229, 4096), at1230, "more than 4096 items")?;
                for (i, x1231) in x1229.as_array().into_iter().flatten().enumerate() {
                    let at1232 = &At::Index(at1230, i);
                    check_origin_object_name(x1231, at1232)?;
                }
            }
            _ => {
                return at1230.fail("unknown field");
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
    for (k1233, x1234) in v.as_object().into_iter().flatten() {
        let at1235 = &At::Key(at, k1233);
        match k1233.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1234, at1235)?;
            }
            "tenancy" => {
                check_tenancy(x1234, at1235)?;
            }
            "round" => {
                refuse(!(is_integer(x1234)), at1235, "not integer")?;
                refuse(below(x1234, 1), at1235, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1234, at1235)?;
            }
            "artifact" => {
                check_archive_artifact(x1234, at1235)?;
            }
            "resume_mode" => {
                check_resume_mode(x1234, at1235)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1234, at1235)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1234)), at1235, "not integer")?;
            }
            _ => {
                return at1235.fail("unknown field");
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
    for (k1236, x1237) in v.as_object().into_iter().flatten() {
        let at1238 = &At::Key(at, k1236);
        match k1236.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1237, at1238)?;
            }
            _ => {
                return at1238.fail("unknown field");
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
    for (k1239, x1240) in v.as_object().into_iter().flatten() {
        let at1241 = &At::Key(at, k1239);
        match k1239.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1240, at1241)?;
            }
            "tenancy" => {
                check_tenancy(x1240, at1241)?;
            }
            _ => {
                return at1241.fail("unknown field");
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
    for (k1242, x1243) in v.as_object().into_iter().flatten() {
        let at1244 = &At::Key(at, k1242);
        match k1242.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
                refuse(below(x1243, 1), at1244, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
                refuse(below(x1243, 1), at1244, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
                refuse(below(x1243, 1), at1244, "below 1")?;
            }
            "scratch_mib" => {
                refuse(!(is_integer(x1243)), at1244, "not integer")?;
                refuse(below(x1243, 1), at1244, "below 1")?;
            }
            _ => {
                return at1244.fail("unknown field");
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
    for (k1245, x1246) in v.as_object().into_iter().flatten() {
        let at1247 = &At::Key(at, k1245);
        match k1245.as_str() {
            "operation_id" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(!fits(&RE_4, x1246), at1247, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1246.is_string()), at1247, "not string")?;
                refuse(!fits(&RE_4, x1246), at1247, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1246)), at1247, "not integer")?;
                refuse(below(x1246, 0), at1247, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1246)), at1247, "not integer")?;
                refuse(below(x1246, 0), at1247, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1246)), at1247, "not integer")?;
                refuse(below(x1246, 100), at1247, "below 100")?;
                refuse(above(x1246, 1860000), at1247, "above 1860000")?;
            }
            _ => {
                return at1247.fail("unknown field");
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
    for (k1248, x1249) in v.as_object().into_iter().flatten() {
        let at1250 = &At::Key(at, k1248);
        match k1248.as_str() {
            "family" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(chars_below(x1249, 1), at1250, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1249, 512),
                    at1250,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1249)), at1250, "not integer")?;
                refuse(below(x1249, 0), at1250, "below 0")?;
            }
            "virt" => {
                check_virt(x1249, at1250)?;
            }
            _ => {
                return at1250.fail("unknown field");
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
    for (k1251, x1252) in v.as_object().into_iter().flatten() {
        let at1253 = &At::Key(at, k1251);
        match k1251.as_str() {
            "command" => {
                refuse(!(x1252.is_string()), at1253, "not string")?;
                refuse(
                    !(matches!(x1252.as_str(), Some("resume"))),
                    at1253,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1252, at1253)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1252, at1253)?;
            }
            "target" => {
                check_node_instance_key(x1252, at1253)?;
            }
            "operation_id" => {
                check_operation_id(x1252, at1253)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1252)), at1253, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1252, at1253)?;
            }
            _ => {
                return at1253.fail("unknown field");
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
    for (k1254, x1255) in v.as_object().into_iter().flatten() {
        let at1256 = &At::Key(at, k1254);
        match k1254.as_str() {
            "incarnations" => {
                refuse(!(x1255.is_array()), at1256, "not array")?;
                refuse(items_above(x1255, 256), at1256, "more than 256 items")?;
                for (i, x1257) in x1255.as_array().into_iter().flatten().enumerate() {
                    let at1258 = &At::Index(at1256, i);
                    check_node_instance_key(x1257, at1258)?;
                }
            }
            _ => {
                return at1256.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k1259, x1260) in v.as_object().into_iter().flatten() {
        let at1261 = &At::Key(at, k1259);
        match k1259.as_str() {
            "cell_id" => {
                refuse(!(x1260.is_string()), at1261, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1260)), at1261, "not integer")?;
                refuse(below(x1260, 1), at1261, "below 1")?;
            }
            "after" => {
                check_sandbox_id(x1260, at1261)?;
            }
            _ => {
                return at1261.fail("unknown field");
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
    for (k1262, x1263) in v.as_object().into_iter().flatten() {
        let at1264 = &At::Key(at, k1262);
        match k1262.as_str() {
            "ended" => {
                refuse(!(is_integer(x1263)), at1264, "not integer")?;
                refuse(below(x1263, 0), at1264, "below 0")?;
            }
            "waiting" => {
                refuse(!(is_integer(x1263)), at1264, "not integer")?;
                refuse(below(x1263, 0), at1264, "below 0")?;
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1263, at1264).is_ok())
                    + usize::from(x1263.is_null());
                refuse(
                    matched != 1,
                    at1264,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "settled" => {
                refuse(!(x1263.is_boolean()), at1264, "not boolean")?;
            }
            _ => {
                return at1264.fail("unknown field");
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
    for (k1265, x1266) in v.as_object().into_iter().flatten() {
        let at1267 = &At::Key(at, k1265);
        match k1265.as_str() {
            "command" => {
                refuse(!(x1266.is_string()), at1267, "not string")?;
                refuse(
                    !(matches!(x1266.as_str(), Some("revert"))),
                    at1267,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1266, at1267)?;
            }
            "tenancy" => {
                check_tenancy(x1266, at1267)?;
            }
            "operation_id" => {
                check_operation_id(x1266, at1267)?;
            }
            _ => {
                return at1267.fail("unknown field");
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
    for (k1268, x1269) in v.as_object().into_iter().flatten() {
        let at1270 = &At::Key(at, k1268);
        match k1268.as_str() {
            "layers" => {
                refuse(!(is_integer(x1269)), at1270, "not integer")?;
                refuse(below(x1269, 0), at1270, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1269, at1270)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1269)), at1270, "not integer")?;
                refuse(below(x1269, 1), at1270, "below 1")?;
            }
            _ => {
                return at1270.fail("unknown field");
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
    for (k1271, x1272) in v.as_object().into_iter().flatten() {
        let at1273 = &At::Key(at, k1271);
        match k1271.as_str() {
            "document_digest" => {
                check_manifest_digest(x1272, at1273)?;
            }
            _ => {
                return at1273.fail("unknown field");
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
    for (i, x1274) in v.as_array().into_iter().flatten().enumerate() {
        let at1275 = &At::Index(at, i);
        check_rootfs_realization(x1274, at1275)?;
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
    for (k1276, x1277) in v.as_object().into_iter().flatten() {
        let at1278 = &At::Key(at, k1276);
        match k1276.as_str() {
            "anchors" => {
                refuse(!(x1277.is_array()), at1278, "not array")?;
                for (i, x1279) in x1277.as_array().into_iter().flatten().enumerate() {
                    let at1280 = &At::Index(at1278, i);
                    check_sandbox_anchor(x1279, at1280)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1277, at1278).is_ok())
                    + usize::from(x1277.is_null());
                refuse(
                    matched != 1,
                    at1278,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1278.fail("unknown field");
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
    for (k1281, x1282) in v.as_object().into_iter().flatten() {
        let at1283 = &At::Key(at, k1281);
        match k1281.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1282, at1283)?;
            }
            "samples" => {
                refuse(!(x1282.is_array()), at1283, "not array")?;
                for (i, x1284) in x1282.as_array().into_iter().flatten().enumerate() {
                    let at1285 = &At::Index(at1283, i);
                    check_sandbox_diagnostics_sample(x1284, at1285)?;
                }
            }
            "truncated" => {
                refuse(!(x1282.is_boolean()), at1283, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1282.is_array()), at1283, "not array")?;
                for (i, x1286) in x1282.as_array().into_iter().flatten().enumerate() {
                    let at1287 = &At::Index(at1283, i);
                    check_sandbox_sentry_report(x1286, at1287)?;
                }
            }
            _ => {
                return at1283.fail("unknown field");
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
    for (k1288, x1289) in v.as_object().into_iter().flatten() {
        let at1290 = &At::Key(at, k1288);
        match k1288.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
                refuse(below(x1289, 1), at1290, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
                refuse(below(x1289, 1), at1290, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1289)), at1290, "not integer")?;
                refuse(below(x1289, 1), at1290, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1289, at1290)?;
            }
            "template_ref" => {
                refuse(!(x1289.is_string()), at1290, "not string")?;
            }
            _ => {
                return at1290.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1291, x1292) in v.as_object().into_iter().flatten() {
        let at1293 = &At::Key(at, k1291);
        match k1291.as_str() {
            "enabled" => {
                refuse(!(x1292.is_boolean()), at1293, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 1), at1293, "below 1")?;
                refuse(above(x1292, 60), at1293, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 1), at1293, "below 1")?;
                refuse(above(x1292, 32), at1293, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1292)), at1293, "not integer")?;
                refuse(below(x1292, 0), at1293, "below 0")?;
                refuse(above(x1292, 100), at1293, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1292.is_boolean()), at1293, "not boolean")?;
            }
            _ => {
                return at1293.fail("unknown field");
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
    for (k1294, x1295) in v.as_object().into_iter().flatten() {
        let at1296 = &At::Key(at, k1294);
        match k1294.as_str() {
            "execution_id" => {
                refuse(!(x1295.is_string()), at1296, "not string")?;
                refuse(!fits(&RE_4, x1295), at1296, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1295)), at1296, "not integer")?;
                refuse(below(x1295, 0), at1296, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1295, at1296)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1295, at1296)?;
            }
            _ => {
                return at1296.fail("unknown field");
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
    for (k1297, x1298) in v.as_object().into_iter().flatten() {
        let at1299 = &At::Key(at, k1297);
        match k1297.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1298)), at1299, "not integer")?;
                refuse(below(x1298, 0), at1299, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1298.is_number()), at1299, "not number")?;
                refuse(below(x1298, 0), at1299, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1298)), at1299, "not integer")?;
                refuse(below(x1298, 0), at1299, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1298)), at1299, "not integer")?;
                refuse(below(x1298, 0), at1299, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1298)), at1299, "not integer")?;
                refuse(below(x1298, 0), at1299, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1298)), at1299, "not integer")?;
                refuse(below(x1298, 0), at1299, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1298)), at1299, "not integer")?;
                refuse(below(x1298, 0), at1299, "below 0")?;
            }
            _ => {
                return at1299.fail("unknown field");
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
    for (k1300, x1301) in v.as_object().into_iter().flatten() {
        let at1302 = &At::Key(at, k1300);
        match k1300.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 0), at1302, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 0), at1302, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 0), at1302, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 0), at1302, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 0), at1302, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1301)), at1302, "not integer")?;
                refuse(below(x1301, 0), at1302, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 32), at1302, "more than 32 items")?;
                for (i, x1303) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1304 = &At::Index(at1302, i);
                    check_guest_oom_kill(x1303, at1304)?;
                }
            }
            "supervised" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 32), at1302, "more than 32 items")?;
                for (i, x1305) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1306 = &At::Index(at1302, i);
                    check_guest_supervised_command(x1305, at1306)?;
                }
            }
            "hooks" => {
                refuse(!(x1301.is_array()), at1302, "not array")?;
                refuse(items_above(x1301, 2), at1302, "more than 2 items")?;
                for (i, x1307) in x1301.as_array().into_iter().flatten().enumerate() {
                    let at1308 = &At::Index(at1302, i);
                    check_guest_hook_run(x1307, at1308)?;
                }
            }
            _ => {
                return at1302.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1309, x1310) in v.as_object().into_iter().flatten() {
        let at1311 = &At::Key(at, k1309);
        match k1309.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 0), at1311, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 0), at1311, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 0), at1311, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 0), at1311, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1310)), at1311, "not integer")?;
                refuse(below(x1310, 0), at1311, "below 0")?;
            }
            _ => {
                return at1311.fail("unknown field");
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
    for (k1312, x1313) in v.as_object().into_iter().flatten() {
        let at1314 = &At::Key(at, k1312);
        match k1312.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1313, at1314).is_ok())
                    + usize::from(x1313.is_null());
                refuse(
                    matched != 1,
                    at1314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1313, at1314).is_ok())
                    + usize::from(x1313.is_null());
                refuse(
                    matched != 1,
                    at1314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x1313, at1314).is_ok())
                    + usize::from(x1313.is_null());
                refuse(
                    matched != 1,
                    at1314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1314.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1315, x1316) in v.as_object().into_iter().flatten() {
        let at1317 = &At::Key(at, k1315);
        match k1315.as_str() {
            "early_kill" => {
                refuse(!(x1316.is_boolean()), at1317, "not boolean")?;
            }
            _ => {
                return at1317.fail("unknown field");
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
    for (k1318, x1319) in v.as_object().into_iter().flatten() {
        let at1320 = &At::Key(at, k1318);
        match k1318.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 0), at1320, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 0), at1320, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 0), at1320, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 0), at1320, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 0), at1320, "below 0")?;
            }
            _ => {
                return at1320.fail("unknown field");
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
    for (k1321, x1322) in v.as_object().into_iter().flatten() {
        let at1323 = &At::Key(at, k1321);
        match k1321.as_str() {
            "template_ref" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_below(x1322, 1), at1323, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1322, 256),
                    at1323,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1322, at1323)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x1322, at1323)?;
            }
            "backend" => {
                check_node_backend(x1322, at1323)?;
            }
            "cpu_template" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_below(x1322, 1), at1323, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1322, at1323)?;
            }
            "class" => {
                check_sandbox_class(x1322, at1323)?;
            }
            "limits" => {
                check_sandbox_limits(x1322, at1323)?;
            }
            "labels" => {
                refuse(!(x1322.is_object()), at1323, "not object")?;
                for (k1324, x1325) in x1322.as_object().into_iter().flatten() {
                    let at1326 = &At::Key(at1323, k1324);
                    refuse(!(x1325.is_string()), at1326, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1322, at1323)?;
            }
            "effective_network" => {
                check_node_effective_network(x1322, at1323)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1322)), at1323, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1322)), at1323, "not integer")?;
                refuse(below(x1322, 0), at1323, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1322)), at1323, "not integer")?;
                refuse(below(x1322, 0), at1323, "below 0")?;
                refuse(above(x1322, 4294967294), at1323, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1322, at1323)?;
            }
            "env" => {
                refuse(!(x1322.is_object()), at1323, "not object")?;
                refuse(fields_above(x1322, 256), at1323, "more than 256 fields")?;
                for (k1327, x1328) in x1322.as_object().into_iter().flatten() {
                    let at1329 = &At::Key(at1323, k1327);
                    refuse(!(x1328.is_string()), at1329, "not string")?;
                    refuse(
                        chars_above(x1328, 32768),
                        at1329,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1322)), at1323, "not integer")?;
                refuse(below(x1322, 1), at1323, "below 1")?;
                refuse(above(x1322, 32), at1323, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1322, at1323)?;
            }
            "mounts" => {
                refuse(!(x1322.is_array()), at1323, "not array")?;
                refuse(items_above(x1322, 64), at1323, "more than 64 items")?;
                for (i, x1330) in x1322.as_array().into_iter().flatten().enumerate() {
                    let at1331 = &At::Index(at1323, i);
                    check_node_mount_declaration(x1330, at1331)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1322, at1323)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1322.is_array()), at1323, "not array")?;
                refuse(items_above(x1322, 8), at1323, "more than 8 items")?;
                for (i, x1332) in x1322.as_array().into_iter().flatten().enumerate() {
                    let at1333 = &At::Index(at1323, i);
                    check_node_toolkit_mount(x1332, at1333)?;
                }
            }
            "export_path" => {
                refuse(!(x1322.is_string()), at1323, "not string")?;
                refuse(chars_below(x1322, 2), at1323, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1322, 4096),
                    at1323,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1322.is_array()), at1323, "not array")?;
                refuse(items_above(x1322, 16), at1323, "more than 16 items")?;
                for (i, x1334) in x1322.as_array().into_iter().flatten().enumerate() {
                    let at1335 = &At::Index(at1323, i);
                    check_node_export(x1334, at1335)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1322, at1323)?;
            }
            _ => {
                return at1323.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sdk_daemon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1336, x1337) in v.as_object().into_iter().flatten() {
        let at1338 = &At::Key(at, k1336);
        match k1336.as_str() {
            "user" => {
                refuse(!(x1337.is_string()), at1338, "not string")?;
                refuse(chars_below(x1337, 1), at1338, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1337, 256),
                    at1338,
                    "longer than 256 characters",
                )?;
            }
            "cwd" => {
                refuse(!(x1337.is_string()), at1338, "not string")?;
                refuse(chars_below(x1337, 1), at1338, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1337, 4096),
                    at1338,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1338.fail("unknown field");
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
    for (k1339, x1340) in v.as_object().into_iter().flatten() {
        let at1341 = &At::Key(at, k1339);
        match k1339.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1340, at1341)?;
            }
            "container" => {
                refuse(!(x1340.is_string()), at1341, "not string")?;
                refuse(
                    chars_above(x1340, 1024),
                    at1341,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1340.is_string()), at1341, "not string")?;
                refuse(
                    chars_above(x1340, 1048576),
                    at1341,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1340.is_string()), at1341, "not string")?;
                refuse(
                    chars_above(x1340, 65536),
                    at1341,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1340, at1341)?;
            }
            "error" => {
                refuse(!(x1340.is_string()), at1341, "not string")?;
                refuse(
                    chars_above(x1340, 1024),
                    at1341,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1341.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1342, x1343) in v.as_object().into_iter().flatten() {
        let at1344 = &At::Key(at, k1342);
        match k1342.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1343, at1344)?;
            }
            "sentries" => {
                refuse(!(x1343.is_array()), at1344, "not array")?;
                refuse(items_above(x1343, 64), at1344, "more than 64 items")?;
                for (i, x1345) in x1343.as_array().into_iter().flatten().enumerate() {
                    let at1346 = &At::Index(at1344, i);
                    check_sandbox_sentry_dump(x1345, at1346)?;
                }
            }
            _ => {
                return at1344.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "containers" => {
                refuse(!(x1348.is_array()), at1349, "not array")?;
                refuse(items_above(x1348, 64), at1349, "more than 64 items")?;
                for (i, x1350) in x1348.as_array().into_iter().flatten().enumerate() {
                    let at1351 = &At::Index(at1349, i);
                    refuse(!(x1350.is_string()), at1351, "not string")?;
                    refuse(
                        chars_above(x1350, 1024),
                        at1351,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1349.fail("unknown field");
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
    for (k1352, x1353) in v.as_object().into_iter().flatten() {
        let at1354 = &At::Key(at, k1352);
        match k1352.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1353)), at1354, "not integer")?;
                refuse(below(x1353, 0), at1354, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1353.is_boolean()), at1354, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1353)), at1354, "not integer")?;
                refuse(below(x1353, 0), at1354, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1353.is_array()), at1354, "not array")?;
                refuse(items_above(x1353, 1024), at1354, "more than 1024 items")?;
                for (i, x1355) in x1353.as_array().into_iter().flatten().enumerate() {
                    let at1356 = &At::Index(at1354, i);
                    check_sandbox_sentry_stuck(x1355, at1356)?;
                }
            }
            _ => {
                return at1354.fail("unknown field");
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
    for (k1357, x1358) in v.as_object().into_iter().flatten() {
        let at1359 = &At::Key(at, k1357);
        match k1357.as_str() {
            "name" => {
                refuse(!(x1358.is_string()), at1359, "not string")?;
                refuse(
                    chars_above(x1358, 128),
                    at1359,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1358.is_string()), at1359, "not string")?;
                refuse(
                    !(matches!(x1358.as_str(), Some("counter" | "gauge"))),
                    at1359,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1358.is_object()), at1359, "not object")?;
                for (k1360, x1361) in x1358.as_object().into_iter().flatten() {
                    let at1362 = &At::Key(at1359, k1360);
                    refuse(!(x1361.is_string()), at1362, "not string")?;
                    refuse(
                        chars_above(x1361, 256),
                        at1362,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1358)), at1359, "not integer")?;
                refuse(below(x1358, 0), at1359, "below 0")?;
            }
            _ => {
                return at1359.fail("unknown field");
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
    for (k1363, x1364) in v.as_object().into_iter().flatten() {
        let at1365 = &At::Key(at, k1363);
        match k1363.as_str() {
            "execution_id" => {
                refuse(!(x1364.is_string()), at1365, "not string")?;
                refuse(!fits(&RE_4, x1364), at1365, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1364)), at1365, "not integer")?;
                refuse(below(x1364, 0), at1365, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1364, at1365)?;
            }
            "container" => {
                refuse(!(x1364.is_string()), at1365, "not string")?;
                refuse(
                    chars_above(x1364, 1024),
                    at1365,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1364.is_string()), at1365, "not string")?;
                refuse(
                    chars_above(x1364, 65536),
                    at1365,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1364)), at1365, "not integer")?;
                refuse(below(x1364, 0), at1365, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1364.is_array()), at1365, "not array")?;
                refuse(items_above(x1364, 4096), at1365, "more than 4096 items")?;
                for (i, x1366) in x1364.as_array().into_iter().flatten().enumerate() {
                    let at1367 = &At::Index(at1365, i);
                    check_sandbox_sentry_metric(x1366, at1367)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1364, at1365)?;
            }
            "error" => {
                refuse(!(x1364.is_string()), at1365, "not string")?;
                refuse(
                    chars_above(x1364, 1024),
                    at1365,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1365.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 0), at1370, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
            }
            "comm" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(chars_above(x1369, 64), at1370, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 0), at1370, "below 0")?;
            }
            "request" => {
                refuse(!(x1369.is_string()), at1370, "not string")?;
                refuse(chars_above(x1369, 64), at1370, "longer than 64 characters")?;
            }
            _ => {
                return at1370.fail("unknown field");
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
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1372, at1373)?;
            }
            "execution_id" => {
                check_execution_id(x1372, at1373)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
                refuse(below(x1372, 0), at1373, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1372, at1373)?;
            }
            "network" => {
                check_sandbox_network_usage(x1372, at1373)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1372, at1373)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1372, at1373)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
                refuse(below(x1372, 0), at1373, "below 0")?;
            }
            _ => {
                return at1373.fail("unknown field");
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
    for (k1374, x1375) in v.as_object().into_iter().flatten() {
        let at1376 = &At::Key(at, k1374);
        match k1374.as_str() {
            "artifact_id" => {
                check_artifact_id(x1375, at1376)?;
            }
            "tenant_id" => {
                check_tenant_id(x1375, at1376)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1375.is_string()), at1376, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1375.is_string()), at1376, "not string")?;
                refuse(chars_below(x1375, 1), at1376, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1375, at1376)?;
            }
            "agent_wire" => {
                check_agent_wire(x1375, at1376)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1375, at1376).is_ok())
                    + usize::from(x1375.is_null());
                refuse(
                    matched != 1,
                    at1376,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1375, at1376)?;
            }
            "origin" => {
                check_node_instance_key(x1375, at1376)?;
            }
            "operation_id" => {
                check_operation_id(x1375, at1376)?;
            }
            _ => {
                return at1376.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1377, x1378) in v.as_object().into_iter().flatten() {
        let at1379 = &At::Key(at, k1377);
        match k1377.as_str() {
            "key_id" => {
                refuse(!(x1378.is_string()), at1379, "not string")?;
                refuse(
                    !fits(&RE_23, x1378),
                    at1379,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1378.is_string()), at1379, "not string")?;
                refuse(chars_below(x1378, 38), at1379, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1378, 131072),
                    at1379,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_24, x1378),
                    at1379,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1379.fail("unknown field");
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
    for (k1380, x1381) in v.as_object().into_iter().flatten() {
        let at1382 = &At::Key(at, k1380);
        match k1380.as_str() {
            "caller" => {
                check_node_instance_key(x1381, at1382)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1381, at1382)?;
            }
            _ => {
                return at1382.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1383, x1384) in v.as_object().into_iter().flatten() {
        let at1385 = &At::Key(at, k1383);
        match k1383.as_str() {
            "caller" => {
                check_node_instance_key(x1384, at1385)?;
            }
            "commit" => {
                check_archive_commit_request(x1384, at1385)?;
            }
            _ => {
                return at1385.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_disk_version_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1386, x1387) in v.as_object().into_iter().flatten() {
        let at1388 = &At::Key(at, k1386);
        match k1386.as_str() {
            "caller" => {
                check_node_instance_key(x1387, at1388)?;
            }
            "commit" => {
                check_disk_version_commit_request(x1387, at1388)?;
            }
            _ => {
                return at1388.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "left_out"), at, "missing field left_out")?;
    for (k1389, x1390) in v.as_object().into_iter().flatten() {
        let at1391 = &At::Key(at, k1389);
        match k1389.as_str() {
            "templates" => {
                refuse(!(x1390.is_array()), at1391, "not array")?;
                refuse(items_above(x1390, 1024), at1391, "more than 1024 items")?;
                for (i, x1392) in x1390.as_array().into_iter().flatten().enumerate() {
                    let at1393 = &At::Index(at1391, i);
                    check_registered_template_ref(x1392, at1393)?;
                }
            }
            "left_out" => {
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

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1394, x1395) in v.as_object().into_iter().flatten() {
        let at1396 = &At::Key(at, k1394);
        match k1394.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1395, at1396)?;
            }
            "recovery" => {
                check_handoff_recovery(x1395, at1396)?;
            }
            _ => {
                return at1396.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1397, x1398) in v.as_object().into_iter().flatten() {
        let at1399 = &At::Key(at, k1397);
        match k1397.as_str() {
            "caller" => {
                check_node_instance_key(x1398, at1399)?;
            }
            "request" => {
                check_handoff_commit_request(x1398, at1399)?;
            }
            _ => {
                return at1399.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1400, x1401) in v.as_object().into_iter().flatten() {
        let at1402 = &At::Key(at, k1400);
        match k1400.as_str() {
            "caller" => {
                check_node_instance_key(x1401, at1402)?;
            }
            "commit" => {
                check_replica_commit_request(x1401, at1402)?;
            }
            _ => {
                return at1402.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1403, x1404) in v.as_object().into_iter().flatten() {
        let at1405 = &At::Key(at, k1403);
        match k1403.as_str() {
            "caller" => {
                check_node_instance_key(x1404, at1405)?;
            }
            "release" => {
                check_replica_release_request(x1404, at1405)?;
            }
            _ => {
                return at1405.fail("unknown field");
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
    for (k1406, x1407) in v.as_object().into_iter().flatten() {
        let at1408 = &At::Key(at, k1406);
        match k1406.as_str() {
            "reader" => {
                check_tenant_id(x1407, at1408)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1407, at1408).is_ok())
                    + usize::from(x1407.is_null());
                refuse(
                    matched != 1,
                    at1408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1407.is_boolean()), at1408, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1407.is_boolean()), at1408, "not boolean")?;
            }
            _ => {
                return at1408.fail("unknown field");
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
    for (k1409, x1410) in v.as_object().into_iter().flatten() {
        let at1411 = &At::Key(at, k1409);
        match k1409.as_str() {
            "templates" => {
                refuse(!(x1410.is_array()), at1411, "not array")?;
                for (i, x1412) in x1410.as_array().into_iter().flatten().enumerate() {
                    let at1413 = &At::Index(at1411, i);
                    check_store_template_record(x1412, at1413)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1410, at1411).is_ok())
                    + usize::from(x1410.is_null());
                refuse(
                    matched != 1,
                    at1411,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1411.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1414, x1415) in v.as_object().into_iter().flatten() {
        let at1416 = &At::Key(at, k1414);
        match k1414.as_str() {
            "objects" => {
                refuse(!(x1415.is_array()), at1416, "not array")?;
                refuse(items_below(x1415, 1), at1416, "fewer than 1 items")?;
                refuse(items_above(x1415, 64), at1416, "more than 64 items")?;
                for (i, x1417) in x1415.as_array().into_iter().flatten().enumerate() {
                    let at1418 = &At::Index(at1416, i);
                    check_origin_object_name(x1417, at1418)?;
                }
            }
            _ => {
                return at1416.fail("unknown field");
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
    for (k1419, x1420) in v.as_object().into_iter().flatten() {
        let at1421 = &At::Key(at, k1419);
        match k1419.as_str() {
            "runtime" => {
                check_template_runtime(x1420, at1421)?;
            }
            "artifact_id" => {
                check_artifact_id(x1420, at1421)?;
            }
            "owner" => {
                check_tenant_id(x1420, at1421)?;
            }
            "name" => {
                refuse(!(x1420.is_string()), at1421, "not string")?;
                refuse(
                    !fits(&RE_25, x1420),
                    at1421,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1420)), at1421, "not integer")?;
                refuse(below(x1420, 1), at1421, "below 1")?;
                refuse(above(x1420, 4294967295), at1421, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1420, at1421)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1420, at1421)?;
            }
            "origin" => {
                refuse(!(x1420.is_string()), at1421, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1420.is_string()), at1421, "not string")?;
                refuse(chars_below(x1420, 1), at1421, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1420.is_array()), at1421, "not array")?;
                refuse(items_above(x1420, 4096), at1421, "more than 4096 items")?;
                for (i, x1422) in x1420.as_array().into_iter().flatten().enumerate() {
                    let at1423 = &At::Index(at1421, i);
                    check_object_copy_ref(x1422, at1423)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1420.is_array()), at1421, "not array")?;
                refuse(items_above(x1420, 5), at1421, "more than 5 items")?;
                for (i, x1424) in x1420.as_array().into_iter().flatten().enumerate() {
                    let at1425 = &At::Index(at1421, i);
                    refuse(!(x1424.is_object()), at1425, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1420)), at1421, "not integer")?;
                refuse(below(x1420, 0), at1421, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1420, at1421).is_ok())
                    + usize::from(x1420.is_null());
                refuse(
                    matched != 1,
                    at1421,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1420.is_boolean()), at1421, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1420.is_boolean()), at1421, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1420)), at1421, "not integer")?;
            }
            "created" => {
                refuse(!(x1420.is_boolean()), at1421, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1420, at1421).is_ok())
                    + usize::from(x1420.is_null());
                refuse(
                    matched != 1,
                    at1421,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1420.is_array()), at1421, "not array")?;
                refuse(items_above(x1420, 8), at1421, "more than 8 items")?;
                for (i, x1426) in x1420.as_array().into_iter().flatten().enumerate() {
                    let at1427 = &At::Index(at1421, i);
                    check_template_startup(x1426, at1427)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1420.is_array()), at1421, "not array")?;
                refuse(items_above(x1420, 8), at1421, "more than 8 items")?;
                for (i, x1428) in x1420.as_array().into_iter().flatten().enumerate() {
                    let at1429 = &At::Index(at1421, i);
                    check_internal_artifact_record(x1428, at1429)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1420.is_array()), at1421, "not array")?;
                refuse(items_above(x1420, 16), at1421, "more than 16 items")?;
                for (i, x1430) in x1420.as_array().into_iter().flatten().enumerate() {
                    let at1431 = &At::Index(at1421, i);
                    check_template_mount_slot(x1430, at1431)?;
                }
            }
            "tools" => {
                check_template_tools(x1420, at1421)?;
            }
            _ => {
                return at1421.fail("unknown field");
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
    for (k1432, x1433) in v.as_object().into_iter().flatten() {
        let at1434 = &At::Key(at, k1432);
        match k1432.as_str() {
            "runtime" => {
                check_template_runtime(x1433, at1434)?;
            }
            "artifact_id" => {
                check_artifact_id(x1433, at1434)?;
            }
            "owner" => {
                check_tenant_id(x1433, at1434)?;
            }
            "name" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
                refuse(
                    !fits(&RE_25, x1433),
                    at1434,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
            }
            "backend" => {
                check_node_backend(x1433, at1434)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1433, at1434)?;
            }
            "origin" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
                refuse(chars_below(x1433, 1), at1434, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1433, 128),
                    at1434,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1433.is_string()), at1434, "not string")?;
                refuse(chars_below(x1433, 1), at1434, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1433.is_array()), at1434, "not array")?;
                refuse(items_above(x1433, 4096), at1434, "more than 4096 items")?;
                refuse(!unique(x1433), at1434, "items repeat")?;
                for (i, x1435) in x1433.as_array().into_iter().flatten().enumerate() {
                    let at1436 = &At::Index(at1434, i);
                    check_manifest_digest(x1435, at1436)?;
                }
            }
            "copies" => {
                refuse(!(x1433.is_array()), at1434, "not array")?;
                refuse(items_above(x1433, 4096), at1434, "more than 4096 items")?;
                for (i, x1437) in x1433.as_array().into_iter().flatten().enumerate() {
                    let at1438 = &At::Index(at1434, i);
                    check_object_copy_ref(x1437, at1438)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1433.is_array()), at1434, "not array")?;
                refuse(items_above(x1433, 5), at1434, "more than 5 items")?;
                for (i, x1439) in x1433.as_array().into_iter().flatten().enumerate() {
                    let at1440 = &At::Index(at1434, i);
                    refuse(!(x1439.is_object()), at1440, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1433)), at1434, "not integer")?;
                refuse(below(x1433, 0), at1434, "below 0")?;
            }
            "grants" => {
                refuse(!(x1433.is_array()), at1434, "not array")?;
                refuse(items_above(x1433, 1024), at1434, "more than 1024 items")?;
                refuse(!unique(x1433), at1434, "items repeat")?;
                for (i, x1441) in x1433.as_array().into_iter().flatten().enumerate() {
                    let at1442 = &At::Index(at1434, i);
                    check_tenant_id(x1441, at1442)?;
                }
            }
            "start" => {
                check_template_start(x1433, at1434)?;
            }
            "startup" => {
                check_template_startup(x1433, at1434)?;
            }
            "mount_slots" => {
                refuse(!(x1433.is_array()), at1434, "not array")?;
                refuse(items_above(x1433, 16), at1434, "more than 16 items")?;
                for (i, x1443) in x1433.as_array().into_iter().flatten().enumerate() {
                    let at1444 = &At::Index(at1434, i);
                    check_template_mount_slot(x1443, at1444)?;
                }
            }
            "verified" => {
                refuse(!(x1433.is_array()), at1434, "not array")?;
                refuse(items_above(x1433, 64), at1434, "more than 64 items")?;
                refuse(!unique(x1433), at1434, "items repeat")?;
                for (i, x1445) in x1433.as_array().into_iter().flatten().enumerate() {
                    let at1446 = &At::Index(at1434, i);
                    check_origin_object_name(x1445, at1446)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1433, at1434)?;
            }
            "tools_release" => {
                check_tools_release_name(x1433, at1434)?;
            }
            _ => {
                return at1434.fail("unknown field");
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
    for (k1447, x1448) in v.as_object().into_iter().flatten() {
        let at1449 = &At::Key(at, k1447);
        match k1447.as_str() {
            "owner" => {
                check_tenant_id(x1448, at1449)?;
            }
            "template" => {
                check_artifact_id(x1448, at1449)?;
            }
            "startup" => {
                check_template_startup(x1448, at1449)?;
            }
            _ => {
                return at1449.fail("unknown field");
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
    for (k1450, x1451) in v.as_object().into_iter().flatten() {
        let at1452 = &At::Key(at, k1450);
        match k1450.as_str() {
            "owner" => {
                check_tenant_id(x1451, at1452)?;
            }
            "name" => {
                refuse(!(x1451.is_string()), at1452, "not string")?;
            }
            "mark" => {
                refuse(!(is_integer(x1451)), at1452, "not integer")?;
                refuse(below(x1451, 1), at1452, "below 1")?;
            }
            _ => {
                return at1452.fail("unknown field");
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
    for (k1453, x1454) in v.as_object().into_iter().flatten() {
        let at1455 = &At::Key(at, k1453);
        match k1453.as_str() {
            "id" => {
                check_artifact_id(x1454, at1455)?;
            }
            "tenant_id" => {
                check_tenant_id(x1454, at1455)?;
            }
            "state" => {
                check_store_toolkit_state(x1454, at1455)?;
            }
            "description" => {
                refuse(!(x1454.is_string()), at1455, "not string")?;
                refuse(
                    chars_above(x1454, 1024),
                    at1455,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1454, at1455)?;
            }
            "pushed" => {
                refuse(!(x1454.is_boolean()), at1455, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1454, at1455)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1454)), at1455, "not integer")?;
                refuse(below(x1454, 1), at1455, "below 1")?;
            }
            "error" => {
                refuse(!(x1454.is_string()), at1455, "not string")?;
                refuse(
                    chars_above(x1454, 4096),
                    at1455,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1454, at1455)?;
            }
            "copy" => {
                refuse(!(x1454.is_string()), at1455, "not string")?;
                refuse(!fits(&RE_4, x1454), at1455, "does not match ^[0-9a-f]{32}$")?;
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

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1456, x1457) in v.as_object().into_iter().flatten() {
        let at1458 = &At::Key(at, k1456);
        match k1456.as_str() {
            "description" => {
                refuse(!(x1457.is_string()), at1458, "not string")?;
                refuse(
                    chars_above(x1457, 1024),
                    at1458,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1457, at1458)?;
            }
            "pushed" => {
                refuse(!(x1457.is_boolean()), at1458, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1457, at1458)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1457)), at1458, "not integer")?;
                refuse(below(x1457, 1), at1458, "below 1")?;
            }
            "origin" => {
                refuse(!(x1457.is_string()), at1458, "not string")?;
                refuse(chars_below(x1457, 1), at1458, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1457, 256),
                    at1458,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1457.is_string()), at1458, "not string")?;
                refuse(
                    chars_above(x1457, 4096),
                    at1458,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1458.fail("unknown field");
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
    for (k1459, x1460) in v.as_object().into_iter().flatten() {
        let at1461 = &At::Key(at, k1459);
        match k1459.as_str() {
            "epoch" => {
                check_feed_epoch(x1460, at1461)?;
            }
            "revision" => {
                refuse(!(is_integer(x1460)), at1461, "not integer")?;
                refuse(below(x1460, 0), at1461, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1460.is_array()), at1461, "not array")?;
                for (i, x1462) in x1460.as_array().into_iter().flatten().enumerate() {
                    let at1463 = &At::Index(at1461, i);
                    check_store_toolkit(x1462, at1463)?;
                }
            }
            "hosts" => {
                refuse(!(x1460.is_array()), at1461, "not array")?;
                refuse(items_above(x1460, 256), at1461, "more than 256 items")?;
                for (i, x1464) in x1460.as_array().into_iter().flatten().enumerate() {
                    let at1465 = &At::Index(at1461, i);
                    check_toolkit_host(x1464, at1465)?;
                }
            }
            _ => {
                return at1461.fail("unknown field");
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
    for (k1466, x1467) in v.as_object().into_iter().flatten() {
        let at1468 = &At::Key(at, k1466);
        match k1466.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1467, at1468).is_ok())
                    + usize::from(x1467.is_null());
                refuse(
                    matched != 1,
                    at1468,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1468.fail("unknown field");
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
    for (k1469, x1470) in v.as_object().into_iter().flatten() {
        let at1471 = &At::Key(at, k1469);
        match k1469.as_str() {
            "tenant_id" => {
                check_tenant_id(x1470, at1471)?;
            }
            "id" => {
                check_warm_profile_id(x1470, at1471)?;
            }
            "source" => {
                check_warm_source(x1470, at1471)?;
            }
            "count" => {
                refuse(!(is_integer(x1470)), at1471, "not integer")?;
                refuse(below(x1470, 1), at1471, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1470)), at1471, "not integer")?;
                refuse(below(x1470, 0), at1471, "below 0")?;
            }
            "network" => {
                check_network_input(x1470, at1471)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1470, at1471).is_ok())
                    + usize::from(x1470.is_null());
                refuse(
                    matched != 1,
                    at1471,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1470)), at1471, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1470)), at1471, "not integer")?;
            }
            _ => {
                return at1471.fail("unknown field");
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
    for (k1472, x1473) in v.as_object().into_iter().flatten() {
        let at1474 = &At::Key(at, k1472);
        match k1472.as_str() {
            "source" => {
                check_warm_source(x1473, at1474)?;
            }
            "count" => {
                refuse(!(is_integer(x1473)), at1474, "not integer")?;
                refuse(below(x1473, 1), at1474, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1473)), at1474, "not integer")?;
                refuse(below(x1473, 0), at1474, "below 0")?;
            }
            "network" => {
                check_network_input(x1473, at1474)?;
            }
            "budget" => {
                refuse(!(is_integer(x1473)), at1474, "not integer")?;
                refuse(below(x1473, 0), at1474, "below 0")?;
            }
            _ => {
                return at1474.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1475, x1476) in v.as_object().into_iter().flatten() {
        let at1477 = &At::Key(at, k1475);
        match k1475.as_str() {
            "kind" => {
                refuse(!(x1476.is_string()), at1477, "not string")?;
                refuse(
                    !(matches!(x1476.as_str(), Some("tcp"))),
                    at1477,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1476)), at1477, "not integer")?;
                refuse(below(x1476, 1), at1477, "below 1")?;
                refuse(above(x1476, 65535), at1477, "above 65535")?;
            }
            _ => {
                return at1477.fail("unknown field");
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
    for (k1478, x1479) in v.as_object().into_iter().flatten() {
        let at1480 = &At::Key(at, k1478);
        match k1478.as_str() {
            "epoch" => {
                check_feed_epoch(x1479, at1480)?;
            }
            "reset" => {
                refuse(!(x1479.is_boolean()), at1480, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1479)), at1480, "not integer")?;
                refuse(below(x1479, 0), at1480, "below 0")?;
            }
            "entries" => {
                refuse(!(x1479.is_array()), at1480, "not array")?;
                for (i, x1481) in x1479.as_array().into_iter().flatten().enumerate() {
                    let at1482 = &At::Index(at1480, i);
                    check_template_catalog_entry(x1481, at1482)?;
                }
            }
            "complete" => {
                refuse(!(x1479.is_boolean()), at1480, "not boolean")?;
            }
            _ => {
                return at1480.fail("unknown field");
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
    for (k1483, x1484) in v.as_object().into_iter().flatten() {
        let at1485 = &At::Key(at, k1483);
        match k1483.as_str() {
            "owner" => {
                check_tenant_id(x1484, at1485)?;
            }
            "name" => {
                refuse(!(x1484.is_string()), at1485, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1484, at1485)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1484, at1485).is_ok())
                    + usize::from(x1484.is_null());
                refuse(
                    matched != 1,
                    at1485,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1485.fail("unknown field");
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
    for (k1486, x1487) in v.as_object().into_iter().flatten() {
        let at1488 = &At::Key(at, k1486);
        match k1486.as_str() {
            "epoch" => {
                check_feed_epoch(x1487, at1488)?;
            }
            "generation" => {
                refuse(!(is_integer(x1487)), at1488, "not integer")?;
                refuse(below(x1487, 0), at1488, "below 0")?;
            }
            "entries" => {
                refuse(!(x1487.is_array()), at1488, "not array")?;
                for (i, x1489) in x1487.as_array().into_iter().flatten().enumerate() {
                    let at1490 = &At::Index(at1488, i);
                    check_template_catalog_entry(x1489, at1490)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1487, at1488).is_ok())
                    + usize::from(x1487.is_null());
                refuse(
                    matched != 1,
                    at1488,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1488.fail("unknown field");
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
    for (k1491, x1492) in v.as_object().into_iter().flatten() {
        let at1493 = &At::Key(at, k1491);
        match k1491.as_str() {
            "record" => {
                check_store_template_record(x1492, at1493)?;
            }
            "published" => {
                refuse(!(x1492.is_boolean()), at1493, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1492.is_array()), at1493, "not array")?;
                refuse(items_above(x1492, 1024), at1493, "more than 1024 items")?;
                for (i, x1494) in x1492.as_array().into_iter().flatten().enumerate() {
                    let at1495 = &At::Index(at1493, i);
                    check_tenant_id(x1494, at1495)?;
                }
            }
            "ready" => {
                refuse(!(x1492.is_boolean()), at1493, "not boolean")?;
            }
            _ => {
                return at1493.fail("unknown field");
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
    for (k1496, x1497) in v.as_object().into_iter().flatten() {
        let at1498 = &At::Key(at, k1496);
        match k1496.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 1), at1498, "below 1")?;
            }
            "physical_sector_bytes" => {
                refuse(!(is_integer(x1497)), at1498, "not integer")?;
                refuse(below(x1497, 1), at1498, "below 1")?;
            }
            _ => {
                return at1498.fail("unknown field");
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
    for (k1499, x1500) in v.as_object().into_iter().flatten() {
        let at1501 = &At::Key(at, k1499);
        match k1499.as_str() {
            "sha256" => {
                refuse(!(x1500.is_string()), at1501, "not string")?;
                refuse(!fits(&RE_1, x1500), at1501, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1500)), at1501, "not integer")?;
                refuse(below(x1500, 1), at1501, "below 1")?;
            }
            _ => {
                return at1501.fail("unknown field");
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
    for (k1502, x1503) in v.as_object().into_iter().flatten() {
        let at1504 = &At::Key(at, k1502);
        match k1502.as_str() {
            "kind" => {
                refuse(!(x1503.is_string()), at1504, "not string")?;
                refuse(
                    !(matches!(x1503.as_str(), Some("uefi"))),
                    at1504,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1503, at1504)?;
            }
            "firmware_state" => {
                refuse(!(x1503.is_string()), at1504, "not string")?;
                refuse(
                    !(matches!(x1503.as_str(), Some("volatile"))),
                    at1504,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1503, at1504)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1503, at1504)?;
            }
            _ => {
                return at1504.fail("unknown field");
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
    for (k1505, x1506) in v.as_object().into_iter().flatten() {
        let at1507 = &At::Key(at, k1505);
        match k1505.as_str() {
            "action" => {
                check_template_hook_action(x1506, at1507)?;
            }
            "mode" => {
                check_template_hook_mode(x1506, at1507)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1506, at1507)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1506)), at1507, "not integer")?;
                refuse(below(x1506, 100), at1507, "below 100")?;
                refuse(above(x1506, 600000), at1507, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1506, at1507)?;
            }
            _ => {
                return at1507.fail("unknown field");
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
    for (k1508, x1509) in v.as_object().into_iter().flatten() {
        let at1510 = &At::Key(at, k1508);
        match k1508.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1509, at1510)?;
            }
            "after_restore" => {
                check_template_hook(x1509, at1510)?;
            }
            _ => {
                return at1510.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1511, x1512) in v.as_object().into_iter().flatten() {
        let at1513 = &At::Key(at, k1511);
        match k1511.as_str() {
            "kind" => {
                refuse(!(x1512.is_string()), at1513, "not string")?;
                refuse(
                    !(matches!(x1512.as_str(), Some("linux_kernel"))),
                    at1513,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1513.fail("unknown field");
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
    for (k1514, x1515) in v.as_object().into_iter().flatten() {
        let at1516 = &At::Key(at, k1514);
        match k1514.as_str() {
            "probe" => {
                check_template_liveness_probe(x1515, at1516)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1515)), at1516, "not integer")?;
                refuse(below(x1515, 1000), at1516, "below 1000")?;
                refuse(above(x1515, 600000), at1516, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1515)), at1516, "not integer")?;
                refuse(below(x1515, 100), at1516, "below 100")?;
                refuse(above(x1515, 60000), at1516, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1515)), at1516, "not integer")?;
                refuse(below(x1515, 1), at1516, "below 1")?;
                refuse(above(x1515, 100), at1516, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1515)), at1516, "not integer")?;
                refuse(below(x1515, 0), at1516, "below 0")?;
                refuse(above(x1515, 3600000), at1516, "above 3600000")?;
            }
            _ => {
                return at1516.fail("unknown field");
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
    for (k1517, x1518) in v.as_object().into_iter().flatten() {
        let at1519 = &At::Key(at, k1517);
        match k1517.as_str() {
            "name" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(chars_above(x1518, 32), at1519, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x1518),
                    at1519,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(chars_below(x1518, 2), at1519, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1518, 4096),
                    at1519,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(chars_above(x1518, 64), at1519, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x1518),
                    at1519,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1518.is_string()), at1519, "not string")?;
                refuse(chars_below(x1518, 1), at1519, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1518, 256),
                    at1519,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1518, at1519)?;
            }
            "required" => {
                refuse(!(x1518.is_boolean()), at1519, "not boolean")?;
            }
            _ => {
                return at1519.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1520, x1521) in v.as_object().into_iter().flatten() {
        let at1522 = &At::Key(at, k1520);
        match k1520.as_str() {
            "os" => {
                refuse(!(x1521.is_string()), at1522, "not string")?;
                refuse(
                    !(matches!(
                        x1521.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1522,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1521.is_string()), at1522, "not string")?;
                refuse(
                    !(matches!(x1521.as_str(), Some("x86_64" | "aarch64"))),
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

fn check_template_publish_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "grants"), at, "missing field grants")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    for (k1523, x1524) in v.as_object().into_iter().flatten() {
        let at1525 = &At::Key(at, k1523);
        match k1523.as_str() {
            "request" => {
                check_node_template_publish_request(x1524, at1525)?;
            }
            "backend" => {
                check_node_backend(x1524, at1525)?;
            }
            "name" => {
                refuse(!(x1524.is_string()), at1525, "not string")?;
                refuse(
                    !fits(&RE_25, x1524),
                    at1525,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1524, at1525)?;
            }
            "grants" => {
                refuse(!(x1524.is_array()), at1525, "not array")?;
                refuse(items_above(x1524, 1024), at1525, "more than 1024 items")?;
                refuse(!unique(x1524), at1525, "items repeat")?;
                for (i, x1526) in x1524.as_array().into_iter().flatten().enumerate() {
                    let at1527 = &At::Index(at1525, i);
                    check_tenant_id(x1526, at1527)?;
                }
            }
            "start" => {
                check_template_start(x1524, at1525)?;
            }
            "startup" => {
                check_published_startup_plan(x1524, at1525)?;
            }
            _ => {
                return at1525.fail("unknown field");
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
    for (k1528, x1529) in v.as_object().into_iter().flatten() {
        let at1530 = &At::Key(at, k1528);
        match k1528.as_str() {
            "probe" => {
                check_readiness_probe(x1529, at1530)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1529)), at1530, "not integer")?;
                refuse(below(x1529, 100), at1530, "below 100")?;
                refuse(above(x1529, 60000), at1530, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1529)), at1530, "not integer")?;
                refuse(below(x1529, 1), at1530, "below 1")?;
                refuse(above(x1529, 1800), at1530, "above 1800")?;
            }
            _ => {
                return at1530.fail("unknown field");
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
    for (k1531, x1532) in v.as_object().into_iter().flatten() {
        let at1533 = &At::Key(at, k1531);
        match k1531.as_str() {
            "platform" => {
                check_template_platform(x1532, at1533)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1532, at1533).is_ok())
                    + usize::from(check_template_firmware_boot(x1532, at1533).is_ok());
                refuse(
                    matched != 1,
                    at1533,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1533.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1534, x1535) in v.as_object().into_iter().flatten() {
        let at1536 = &At::Key(at, k1534);
        match k1534.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1535.is_boolean()), at1536, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1535.is_boolean()), at1536, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1535.is_boolean()), at1536, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1535.is_boolean()), at1536, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1535.is_boolean()), at1536, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1535.is_boolean()), at1536, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1535.is_boolean()), at1536, "not boolean")?;
            }
            _ => {
                return at1536.fail("unknown field");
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
    for (k1537, x1538) in v.as_object().into_iter().flatten() {
        let at1539 = &At::Key(at, k1537);
        match k1537.as_str() {
            "stop" => {
                check_application_stop(x1538, at1539)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1538)), at1539, "not integer")?;
                refuse(below(x1538, 0), at1539, "below 0")?;
                refuse(above(x1538, 4294967294), at1539, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1538.is_array()), at1539, "not array")?;
                refuse(items_below(x1538, 1), at1539, "fewer than 1 items")?;
                refuse(items_above(x1538, 256), at1539, "more than 256 items")?;
                for (i, x1540) in x1538.as_array().into_iter().flatten().enumerate() {
                    let at1541 = &At::Index(at1539, i);
                    refuse(!(x1540.is_string()), at1541, "not string")?;
                    refuse(chars_below(x1540, 1), at1541, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1540, 4096),
                        at1541,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1538.is_object()), at1539, "not object")?;
                refuse(fields_above(x1538, 128), at1539, "more than 128 fields")?;
                for (k1542, x1543) in x1538.as_object().into_iter().flatten() {
                    let at1544 = &At::Key(at1539, k1542);
                    refuse(!(x1543.is_string()), at1544, "not string")?;
                    refuse(
                        chars_above(x1543, 32768),
                        at1544,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1538, at1539).is_ok())
                    + usize::from(x1538.is_null());
                refuse(
                    matched != 1,
                    at1539,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1538, at1539).is_ok())
                    + usize::from(x1538.is_null());
                refuse(
                    matched != 1,
                    at1539,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1538, at1539)?;
            }
            "liveness" => {
                check_template_liveness(x1538, at1539)?;
            }
            "restart" => {
                check_template_restart(x1538, at1539)?;
            }
            "envd" => {
                refuse(!(x1538.is_boolean()), at1539, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1538.is_boolean()), at1539, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1538, at1539)?;
            }
            "disk_atime" => {
                check_disk_atime(x1538, at1539)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1538)), at1539, "not integer")?;
                refuse(below(x1538, 1), at1539, "below 1")?;
                refuse(above(x1538, 1048576), at1539, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1538, at1539)?;
            }
            _ => {
                return at1539.fail("unknown field");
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
    for (k1545, x1546) in v.as_object().into_iter().flatten() {
        let at1547 = &At::Key(at, k1545);
        match k1545.as_str() {
            "sentry" => {
                check_template_sentry_options(x1546, at1547)?;
            }
            "disk_atime" => {
                check_disk_atime(x1546, at1547)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1546)), at1547, "not integer")?;
                refuse(below(x1546, 1), at1547, "below 1")?;
                refuse(above(x1546, 1048576), at1547, "above 1048576")?;
            }
            "before_checkpoint" => {
                refuse(!(x1546.is_boolean()), at1547, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x1546.is_boolean()), at1547, "not boolean")?;
            }
            _ => {
                return at1547.fail("unknown field");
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
    for (k1548, x1549) in v.as_object().into_iter().flatten() {
        let at1550 = &At::Key(at, k1548);
        match k1548.as_str() {
            "artifact_id" => {
                check_artifact_id(x1549, at1550)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1549)), at1550, "not integer")?;
                refuse(below(x1549, 1), at1550, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1549)), at1550, "not integer")?;
                refuse(below(x1549, 128), at1550, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1549, at1550)?;
            }
            "class" => {
                check_node_class(x1549, at1550)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1549.is_string()), at1550, "not string")?;
                refuse(
                    !fits(&RE_3, x1549),
                    at1550,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1549)), at1550, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1549, at1550)?;
            }
            _ => {
                return at1550.fail("unknown field");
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
    for (k1551, x1552) in v.as_object().into_iter().flatten() {
        let at1553 = &At::Key(at, k1551);
        match k1551.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1552)), at1553, "not integer")?;
                refuse(below(x1552, 1), at1553, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1552)), at1553, "not integer")?;
                refuse(below(x1552, 1), at1553, "below 1")?;
            }
            "refused" => {
                refuse(!(x1552.is_array()), at1553, "not array")?;
                refuse(items_above(x1552, 1024), at1553, "more than 1024 items")?;
                for (i, x1554) in x1552.as_array().into_iter().flatten().enumerate() {
                    let at1555 = &At::Index(at1553, i);
                    check_template_target_refusal(x1554, at1555)?;
                }
            }
            _ => {
                return at1553.fail("unknown field");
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
    for (k1556, x1557) in v.as_object().into_iter().flatten() {
        let at1558 = &At::Key(at, k1556);
        match k1556.as_str() {
            "fence" => {
                refuse(!(is_integer(x1557)), at1558, "not integer")?;
                refuse(below(x1557, 1), at1558, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1557)), at1558, "not integer")?;
                refuse(below(x1557, 1), at1558, "below 1")?;
            }
            "templates" => {
                refuse(!(x1557.is_array()), at1558, "not array")?;
                refuse(items_above(x1557, 1024), at1558, "more than 1024 items")?;
                for (i, x1559) in x1557.as_array().into_iter().flatten().enumerate() {
                    let at1560 = &At::Index(at1558, i);
                    check_registered_template_ref(x1559, at1560)?;
                }
            }
            "toolkits" => {
                refuse(!(x1557.is_array()), at1558, "not array")?;
                refuse(items_above(x1557, 8192), at1558, "more than 8192 items")?;
                for (i, x1561) in x1557.as_array().into_iter().flatten().enumerate() {
                    let at1562 = &At::Index(at1558, i);
                    check_pushed_toolkit(x1561, at1562)?;
                }
            }
            "tools" => {
                refuse(!(x1557.is_array()), at1558, "not array")?;
                refuse(items_above(x1557, 256), at1558, "more than 256 items")?;
                for (i, x1563) in x1557.as_array().into_iter().flatten().enumerate() {
                    let at1564 = &At::Index(at1558, i);
                    check_tools_image(x1563, at1564)?;
                }
            }
            "kernels" => {
                refuse(!(x1557.is_array()), at1558, "not array")?;
                refuse(items_above(x1557, 256), at1558, "more than 256 items")?;
                for (i, x1565) in x1557.as_array().into_iter().flatten().enumerate() {
                    let at1566 = &At::Index(at1558, i);
                    check_tools_kernel(x1565, at1566)?;
                }
            }
            _ => {
                return at1558.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1567, x1568) in v.as_object().into_iter().flatten() {
        let at1569 = &At::Key(at, k1567);
        match k1567.as_str() {
            "artifact_id" => {
                check_artifact_id(x1568, at1569)?;
            }
            "reason" => {
                refuse(!(x1568.is_string()), at1569, "not string")?;
                refuse(
                    !(matches!(
                        x1568.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1569,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1569.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1570, x1571) in v.as_object().into_iter().flatten() {
        let at1572 = &At::Key(at, k1570);
        match k1570.as_str() {
            "release" => {
                check_tools_release_name(x1571, at1572)?;
            }
            "image" => {
                check_tools_image(x1571, at1572)?;
            }
            "kernel" => {
                check_tools_kernel(x1571, at1572)?;
            }
            _ => {
                return at1572.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1573, x1574) in v.as_object().into_iter().flatten() {
        let at1575 = &At::Key(at, k1573);
        match k1573.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1574)), at1575, "not integer")?;
                refuse(below(x1574, 1), at1575, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1574)), at1575, "not integer")?;
                refuse(below(x1574, 1), at1575, "below 1")?;
            }
            _ => {
                return at1575.fail("unknown field");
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
    for (k1576, x1577) in v.as_object().into_iter().flatten() {
        let at1578 = &At::Key(at, k1576);
        match k1576.as_str() {
            "tenant_id" => {
                check_tenant_id(x1577, at1578)?;
            }
            "archived" => {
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
    for (k1579, x1580) in v.as_object().into_iter().flatten() {
        let at1581 = &At::Key(at, k1579);
        match k1579.as_str() {
            "tenant_id" => {
                check_tenant_id(x1580, at1581)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1580, at1581)?;
            }
            "revoked" => {
                refuse(!(x1580.is_boolean()), at1581, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1580, at1581)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1580, at1581)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1580.is_number()), at1581, "not number")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1580, at1581)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1580, at1581)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 1), at1581, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 1), at1581, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 1), at1581, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1580, at1581)?;
            }
            "max_class" => {
                check_sandbox_class(x1580, at1581)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1580, at1581)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1580, at1581)?;
            }
            "virt" => {
                check_tenant_virt(x1580, at1581)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1580, at1581)?;
            }
            "data_disk_gib_max" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "disk_version_keep_last_count" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
                refuse(above(x1580, 4294967295), at1581, "above 4294967295")?;
            }
            "durable_disk_version_gib_max" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "durable_disk_version_max" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 0), at1581, "below 0")?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
                refuse(below(x1580, 1), at1581, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1580)), at1581, "not integer")?;
            }
            _ => {
                return at1581.fail("unknown field");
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
    for (k1582, x1583) in v.as_object().into_iter().flatten() {
        let at1584 = &At::Key(at, k1582);
        match k1582.as_str() {
            "epoch" => {
                check_feed_epoch(x1583, at1584)?;
            }
            "revision" => {
                refuse(!(is_integer(x1583)), at1584, "not integer")?;
                refuse(below(x1583, 0), at1584, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1583)), at1584, "not integer")?;
                refuse(below(x1583, 0), at1584, "below 0")?;
            }
            "policies" => {
                refuse(!(x1583.is_array()), at1584, "not array")?;
                for (i, x1585) in x1583.as_array().into_iter().flatten().enumerate() {
                    let at1586 = &At::Index(at1584, i);
                    check_tenant_policy(x1585, at1586)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1583.is_array()), at1584, "not array")?;
                for (i, x1587) in x1583.as_array().into_iter().flatten().enumerate() {
                    let at1588 = &At::Index(at1584, i);
                    check_store_warm_profile(x1587, at1588)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1583.is_array()), at1584, "not array")?;
                for (i, x1589) in x1583.as_array().into_iter().flatten().enumerate() {
                    let at1590 = &At::Index(at1584, i);
                    check_warm_template_view(x1589, at1590)?;
                }
            }
            _ => {
                return at1584.fail("unknown field");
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
    for (k1591, x1592) in v.as_object().into_iter().flatten() {
        let at1593 = &At::Key(at, k1591);
        match k1591.as_str() {
            "tenant_id" => {
                check_tenant_id(x1592, at1593)?;
            }
            "name" => {
                check_tenant_name(x1592, at1593)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1592)), at1593, "not integer")?;
            }
            _ => {
                return at1593.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1594, x1595) in v.as_object().into_iter().flatten() {
        let at1596 = &At::Key(at, k1594);
        match k1594.as_str() {
            "name" => {
                check_tenant_name(x1595, at1596)?;
            }
            _ => {
                return at1596.fail("unknown field");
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
    for (k1597, x1598) in v.as_object().into_iter().flatten() {
        let at1599 = &At::Key(at, k1597);
        match k1597.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1598) || x1598.is_null()),
                    at1599,
                    "not integer or null",
                )?;
                refuse(below(x1598, 1), at1599, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1598) || x1598.is_null()),
                    at1599,
                    "not integer or null",
                )?;
                refuse(below(x1598, 1), at1599, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1598)), at1599, "not integer")?;
                refuse(below(x1598, 1), at1599, "below 1")?;
                refuse(above(x1598, 3600), at1599, "above 3600")?;
            }
            _ => {
                return at1599.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1600, x1601) in v.as_object().into_iter().flatten() {
        let at1602 = &At::Key(at, k1600);
        match k1600.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1601, at1602)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1601, at1602)?;
            }
            _ => {
                return at1602.fail("unknown field");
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
    for (k1603, x1604) in v.as_object().into_iter().flatten() {
        let at1605 = &At::Key(at, k1603);
        match k1603.as_str() {
            "hosts" => {
                refuse(!(x1604.is_array()), at1605, "not array")?;
                refuse(items_above(x1604, 256), at1605, "more than 256 items")?;
                refuse(!unique(x1604), at1605, "items repeat")?;
                for (i, x1606) in x1604.as_array().into_iter().flatten().enumerate() {
                    let at1607 = &At::Index(at1605, i);
                    check_toolkit_host(x1606, at1607)?;
                }
            }
            _ => {
                return at1605.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1608, x1609) in v.as_object().into_iter().flatten() {
        let at1610 = &At::Key(at, k1608);
        match k1608.as_str() {
            "tenant_id" => {
                check_tenant_id(x1609, at1610)?;
            }
            "pushed" => {
                refuse(!(x1609.is_boolean()), at1610, "not boolean")?;
            }
            _ => {
                return at1610.fail("unknown field");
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
    for (k1611, x1612) in v.as_object().into_iter().flatten() {
        let at1613 = &At::Key(at, k1611);
        match k1611.as_str() {
            "operation_id" => {
                check_operation_id(x1612, at1613)?;
            }
            "holder" => {
                refuse(!(x1612.is_string()), at1613, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1612)), at1613, "not integer")?;
                refuse(below(x1612, 1), at1613, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1612, at1613)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1612)), at1613, "not integer")?;
                refuse(below(x1612, 1), at1613, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1612, at1613)?;
            }
            "origin" => {
                refuse(!(x1612.is_string()), at1613, "not string")?;
                refuse(chars_below(x1612, 1), at1613, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1612, 256),
                    at1613,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1614, x1615) in v.as_object().into_iter().flatten() {
        let at1616 = &At::Key(at, k1614);
        match k1614.as_str() {
            "description" => {
                refuse(!(x1615.is_string()), at1616, "not string")?;
                refuse(
                    chars_above(x1615, 1024),
                    at1616,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1615, at1616)?;
            }
            "pushed" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            _ => {
                return at1616.fail("unknown field");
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
    for (k1617, x1618) in v.as_object().into_iter().flatten() {
        let at1619 = &At::Key(at, k1617);
        match k1617.as_str() {
            "system" => {
                refuse(!(x1618.is_string()), at1619, "not string")?;
                refuse(
                    !(matches!(x1618.as_str(), Some("linux" | "windows" | "macos"))),
                    at1619,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1618.is_string()), at1619, "not string")?;
                refuse(
                    !(matches!(x1618.as_str(), Some("x86_64" | "aarch64"))),
                    at1619,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1618.is_string()), at1619, "not string")?;
                refuse(
                    !(matches!(x1618.as_str(), Some("plain" | "envd" | "agent"))),
                    at1619,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1618, at1619)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1618)), at1619, "not integer")?;
                refuse(below(x1618, 1), at1619, "below 1")?;
            }
            "format" => {
                refuse(!(x1618.is_string()), at1619, "not string")?;
                refuse(
                    !(matches!(x1618.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1619,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1618.is_string()), at1619, "not string")?;
                refuse(
                    !fits(&RE_6, x1618),
                    at1619,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1618, at1619)?;
            }
            "envd_version" => {
                check_envd_version(x1618, at1619)?;
            }
            "envd_commit" => {
                refuse(!(x1618.is_string()), at1619, "not string")?;
                refuse(
                    !fits(&RE_28, x1618),
                    at1619,
                    "does not match ^[0-9a-f]{40}$",
                )?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1618)), at1619, "not integer")?;
                refuse(below(x1618, 1), at1619, "below 1")?;
            }
            "copy" => {
                refuse(!(x1618.is_string()), at1619, "not string")?;
                refuse(!fits(&RE_4, x1618), at1619, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1619.fail("unknown field");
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
    for (k1620, x1621) in v.as_object().into_iter().flatten() {
        let at1622 = &At::Key(at, k1620);
        match k1620.as_str() {
            "architecture" => {
                refuse(!(x1621.is_string()), at1622, "not string")?;
                refuse(
                    !(matches!(x1621.as_str(), Some("x86_64" | "aarch64"))),
                    at1622,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1621.is_string()), at1622, "not string")?;
                refuse(
                    !(matches!(x1621.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1622,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1621, at1622)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1621)), at1622, "not integer")?;
                refuse(below(x1621, 1), at1622, "below 1")?;
            }
            "release" => {
                refuse(!(x1621.is_string()), at1622, "not string")?;
                refuse(chars_below(x1621, 1), at1622, "shorter than 1 characters")?;
                refuse(chars_above(x1621, 64), at1622, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_29, x1621),
                    at1622,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1621)), at1622, "not integer")?;
                refuse(below(x1621, 1), at1622, "below 1")?;
            }
            "copy" => {
                refuse(!(x1621.is_string()), at1622, "not string")?;
                refuse(!fits(&RE_4, x1621), at1622, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1622.fail("unknown field");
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
    for (k1623, x1624) in v.as_object().into_iter().flatten() {
        let at1625 = &At::Key(at, k1623);
        match k1623.as_str() {
            "name" => {
                check_tools_release_name(x1624, at1625)?;
            }
            "state" => {
                check_tools_release_state(x1624, at1625)?;
            }
            "images" => {
                refuse(!(x1624.is_array()), at1625, "not array")?;
                refuse(items_below(x1624, 1), at1625, "fewer than 1 items")?;
                refuse(items_above(x1624, 16), at1625, "more than 16 items")?;
                for (i, x1626) in x1624.as_array().into_iter().flatten().enumerate() {
                    let at1627 = &At::Index(at1625, i);
                    check_tools_image(x1626, at1627)?;
                }
            }
            "kernels" => {
                refuse(!(x1624.is_array()), at1625, "not array")?;
                refuse(items_above(x1624, 8), at1625, "more than 8 items")?;
                for (i, x1628) in x1624.as_array().into_iter().flatten().enumerate() {
                    let at1629 = &At::Index(at1625, i);
                    check_tools_kernel(x1628, at1629)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1624)), at1625, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1624)), at1625, "not integer")?;
                refuse(below(x1624, 1), at1625, "below 1")?;
            }
            _ => {
                return at1625.fail("unknown field");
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
    for (k1630, x1631) in v.as_object().into_iter().flatten() {
        let at1632 = &At::Key(at, k1630);
        match k1630.as_str() {
            "origin_id" => {
                check_origin_id(x1631, at1632)?;
            }
            "images" => {
                refuse(!(x1631.is_array()), at1632, "not array")?;
                refuse(items_below(x1631, 1), at1632, "fewer than 1 items")?;
                refuse(items_above(x1631, 16), at1632, "more than 16 items")?;
                for (i, x1633) in x1631.as_array().into_iter().flatten().enumerate() {
                    let at1634 = &At::Index(at1632, i);
                    check_tools_image(x1633, at1634)?;
                }
            }
            "kernels" => {
                refuse(!(x1631.is_array()), at1632, "not array")?;
                refuse(items_above(x1631, 8), at1632, "more than 8 items")?;
                for (i, x1635) in x1631.as_array().into_iter().flatten().enumerate() {
                    let at1636 = &At::Index(at1632, i);
                    check_tools_kernel(x1635, at1636)?;
                }
            }
            _ => {
                return at1632.fail("unknown field");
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
    for (k1637, x1638) in v.as_object().into_iter().flatten() {
        let at1639 = &At::Key(at, k1637);
        match k1637.as_str() {
            "releases" => {
                refuse(!(x1638.is_array()), at1639, "not array")?;
                refuse(items_above(x1638, 4096), at1639, "more than 4096 items")?;
                for (i, x1640) in x1638.as_array().into_iter().flatten().enumerate() {
                    let at1641 = &At::Index(at1639, i);
                    check_tools_release(x1640, at1641)?;
                }
            }
            _ => {
                return at1639.fail("unknown field");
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
    for (k1642, x1643) in v.as_object().into_iter().flatten() {
        let at1644 = &At::Key(at, k1642);
        match k1642.as_str() {
            "operation_id" => {
                refuse(!(x1643.is_string()), at1644, "not string")?;
                refuse(!fits(&RE_4, x1643), at1644, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1643.is_string()), at1644, "not string")?;
                refuse(!fits(&RE_4, x1643), at1644, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1643)), at1644, "not integer")?;
                refuse(below(x1643, 0), at1644, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1643, at1644)?;
            }
            "env" => {
                refuse(!(x1643.is_object()), at1644, "not object")?;
                refuse(fields_above(x1643, 128), at1644, "more than 128 fields")?;
                for (k1645, x1646) in x1643.as_object().into_iter().flatten() {
                    let at1647 = &At::Key(at1644, k1645);
                    refuse(!(x1646.is_string()), at1647, "not string")?;
                    refuse(
                        chars_above(x1646, 32768),
                        at1647,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1643.is_array()), at1644, "not array")?;
                refuse(items_above(x1643, 128), at1644, "more than 128 items")?;
                refuse(!unique(x1643), at1644, "items repeat")?;
                for (i, x1648) in x1643.as_array().into_iter().flatten().enumerate() {
                    let at1649 = &At::Index(at1644, i);
                    refuse(!(x1648.is_string()), at1649, "not string")?;
                    refuse(
                        chars_above(x1648, 256),
                        at1649,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1643)), at1644, "not integer")?;
                refuse(below(x1643, 0), at1644, "below 0")?;
                refuse(above(x1643, 4294967294), at1644, "above 4294967294")?;
            }
            _ => {
                return at1644.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1650, x1651) in v.as_object().into_iter().flatten() {
        let at1652 = &At::Key(at, k1650);
        match k1650.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1651)), at1652, "not integer")?;
                refuse(below(x1651, 1), at1652, "below 1")?;
                refuse(above(x1651, 32), at1652, "above 32")?;
            }
            _ => {
                return at1652.fail("unknown field");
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
    for (k1653, x1654) in v.as_object().into_iter().flatten() {
        let at1655 = &At::Key(at, k1653);
        match k1653.as_str() {
            "tenant_id" => {
                check_tenant_id(x1654, at1655)?;
            }
            "operation_id" => {
                check_operation_id(x1654, at1655)?;
            }
            "source" => {
                check_warm_source(x1654, at1655)?;
            }
            "key" => {
                check_warm_key(x1654, at1655)?;
            }
            _ => {
                return at1655.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1656, x1657) in v.as_object().into_iter().flatten() {
        let at1658 = &At::Key(at, k1656);
        match k1656.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1657, at1658)?;
            }
            _ => {
                return at1658.fail("unknown field");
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
    for (k1659, x1660) in v.as_object().into_iter().flatten() {
        let at1661 = &At::Key(at, k1659);
        match k1659.as_str() {
            "reason" => {
                refuse(!(x1660.is_string()), at1661, "not string")?;
                refuse(
                    !(matches!(
                        x1660.as_str(),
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
                    at1661,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1660.is_string()), at1661, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1660)), at1661, "not integer")?;
            }
            _ => {
                return at1661.fail("unknown field");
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
    for (k1662, x1663) in v.as_object().into_iter().flatten() {
        let at1664 = &At::Key(at, k1662);
        match k1662.as_str() {
            "state" => {
                check_warm_resolution_state(x1663, at1664)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1663, at1664).is_ok())
                    + usize::from(x1663.is_null());
                refuse(
                    matched != 1,
                    at1664,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1663.is_string()), at1664, "not string")?;
            }
            _ => {
                return at1664.fail("unknown field");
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
    for (k1665, x1666) in v.as_object().into_iter().flatten() {
        let at1667 = &At::Key(at, k1665);
        match k1665.as_str() {
            "tenant_id" => {
                check_tenant_id(x1666, at1667)?;
            }
            "source" => {
                check_warm_source(x1666, at1667)?;
            }
            _ => {
                return at1667.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1668, x1669) in v.as_object().into_iter().flatten() {
        let at1670 = &At::Key(at, k1668);
        match k1668.as_str() {
            "kind" => {
                refuse(!(x1669.is_string()), at1670, "not string")?;
                refuse(
                    !(matches!(x1669.as_str(), Some("restore"))),
                    at1670,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1669.is_string()), at1670, "not string")?;
                refuse(chars_below(x1669, 1), at1670, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1669, 256),
                    at1670,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1670.fail("unknown field");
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
    for (k1671, x1672) in v.as_object().into_iter().flatten() {
        let at1673 = &At::Key(at, k1671);
        match k1671.as_str() {
            "tenant_id" => {
                check_tenant_id(x1672, at1673)?;
            }
            "sandbox_ids" => {
                refuse(!(x1672.is_array()), at1673, "not array")?;
                refuse(items_below(x1672, 1), at1673, "fewer than 1 items")?;
                refuse(items_above(x1672, 64), at1673, "more than 64 items")?;
                refuse(!unique(x1672), at1673, "items repeat")?;
                for (i, x1674) in x1672.as_array().into_iter().flatten().enumerate() {
                    let at1675 = &At::Index(at1673, i);
                    check_sandbox_id(x1674, at1675)?;
                }
            }
            _ => {
                return at1673.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1676, x1677) in v.as_object().into_iter().flatten() {
        let at1678 = &At::Key(at, k1676);
        match k1676.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1677, at1678)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1677, at1678)?;
            }
            _ => {
                return at1678.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1679, x1680) in v.as_object().into_iter().flatten() {
        let at1681 = &At::Key(at, k1679);
        match k1679.as_str() {
            "results" => {
                refuse(!(x1680.is_array()), at1681, "not array")?;
                for (i, x1682) in x1680.as_array().into_iter().flatten().enumerate() {
                    let at1683 = &At::Index(at1681, i);
                    check_warm_stock_kill_result(x1682, at1683)?;
                }
            }
            _ => {
                return at1681.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1684, x1685) in v.as_object().into_iter().flatten() {
        let at1686 = &At::Key(at, k1684);
        match k1684.as_str() {
            "sandboxes" => {
                refuse(!(x1685.is_array()), at1686, "not array")?;
                refuse(items_above(x1685, 1024), at1686, "more than 1024 items")?;
                for (i, x1687) in x1685.as_array().into_iter().flatten().enumerate() {
                    let at1688 = &At::Index(at1686, i);
                    check_warm_stock_listed(x1687, at1688)?;
                }
            }
            "truncated" => {
                refuse(!(x1685.is_boolean()), at1686, "not boolean")?;
            }
            _ => {
                return at1686.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1689, x1690) in v.as_object().into_iter().flatten() {
        let at1691 = &At::Key(at, k1689);
        match k1689.as_str() {
            "tenant_id" => {
                check_tenant_id(x1690, at1691)?;
            }
            "key" => {
                check_warm_key(x1690, at1691)?;
            }
            _ => {
                return at1691.fail("unknown field");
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
    for (k1692, x1693) in v.as_object().into_iter().flatten() {
        let at1694 = &At::Key(at, k1692);
        match k1692.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1693, at1694)?;
            }
            "node" => {
                check_node_id(x1693, at1694)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1693)), at1694, "not integer")?;
                refuse(below(x1693, 0), at1694, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1693.is_boolean()), at1694, "not boolean")?;
            }
            _ => {
                return at1694.fail("unknown field");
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
    for (k1695, x1696) in v.as_object().into_iter().flatten() {
        let at1697 = &At::Key(at, k1695);
        match k1695.as_str() {
            "tenant_id" => {
                check_tenant_id(x1696, at1697)?;
            }
            "template" => {
                refuse(!(x1696.is_string()), at1697, "not string")?;
                refuse(chars_below(x1696, 1), at1697, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1696, 256),
                    at1697,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1696, at1697)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1696, at1697).is_ok())
                    + usize::from(x1696.is_null());
                refuse(
                    matched != 1,
                    at1697,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1697.fail("unknown field");
            }
        }
    }
    Ok(())
}

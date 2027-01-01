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
        "DiskVersionIndexEntry" => check_disk_version_index_entry,
        "DiskVersionIndexPage" => check_disk_version_index_page,
        "DiskVersionIndexPlace" => check_disk_version_index_place,
        "DiskVersionIndexQuery" => check_disk_version_index_query,
        "DiskVersionLabels" => check_disk_version_labels,
        "DiskVersionListChange" => check_disk_version_list_change,
        "DiskVersionObject" => check_disk_version_object,
        "DiskVersionPage" => check_disk_version_page,
        "DiskVersionRecord" => check_disk_version_record,
        "DiskVersionRecordAlone" => check_disk_version_record_alone,
        "DiskVersionRecordAmend" => check_disk_version_record_amend,
        "DiskVersionRecordAnswer" => check_disk_version_record_answer,
        "DiskVersionRecordOutcome" => check_disk_version_record_outcome,
        "DiskVersionRecordRelease" => check_disk_version_record_release,
        "DiskVersionReport" => check_disk_version_report,
        "DiskVersionReportAnswer" => check_disk_version_report_answer,
        "DiskVersionRoster" => check_disk_version_roster,
        "DiskVersionRosterEntry" => check_disk_version_roster_entry,
        "DiskVersionRules" => check_disk_version_rules,
        "DiskVersionState" => check_disk_version_state,
        "DiskVersionTake" => check_disk_version_take,
        "DiskVersionUploadRefused" => check_disk_version_upload_refused,
        "DiskVersionUsage" => check_disk_version_usage,
        "DiskVersionUsagePage" => check_disk_version_usage_page,
        "Disposition" => check_disposition,
        "DistributionLevel" => check_distribution_level,
        "DurableDiskVersionUsage" => check_durable_disk_version_usage,
        "EgressMode" => check_egress_mode,
        "EndedDiskVersion" => check_ended_disk_version,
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
        "SandboxIdleReclaimRequest" => check_sandbox_idle_reclaim_request,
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
        "StoreDiskVersionReport" => check_store_disk_version_report,
        "StoreDiskVersionRoster" => check_store_disk_version_roster,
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
        "TemplatePrimeCommand" => check_template_prime_command,
        "TemplatePublishPlan" => check_template_publish_plan,
        "TemplateReadiness" => check_template_readiness,
        "TemplateRestart" => check_template_restart,
        "TemplateRuntime" => check_template_runtime,
        "TemplateScratchDisk" => check_template_scratch_disk,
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
    "DiskVersionIndexEntry",
    "DiskVersionIndexPage",
    "DiskVersionIndexPlace",
    "DiskVersionIndexQuery",
    "DiskVersionLabels",
    "DiskVersionListChange",
    "DiskVersionObject",
    "DiskVersionPage",
    "DiskVersionRecord",
    "DiskVersionRecordAlone",
    "DiskVersionRecordAmend",
    "DiskVersionRecordAnswer",
    "DiskVersionRecordOutcome",
    "DiskVersionRecordRelease",
    "DiskVersionReport",
    "DiskVersionReportAnswer",
    "DiskVersionRoster",
    "DiskVersionRosterEntry",
    "DiskVersionRules",
    "DiskVersionState",
    "DiskVersionTake",
    "DiskVersionUploadRefused",
    "DiskVersionUsage",
    "DiskVersionUsagePage",
    "Disposition",
    "DistributionLevel",
    "DurableDiskVersionUsage",
    "EgressMode",
    "EndedDiskVersion",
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
    "SandboxIdleReclaimRequest",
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
    "StoreDiskVersionReport",
    "StoreDiskVersionRoster",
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
    "TemplatePrimeCommand",
    "TemplatePublishPlan",
    "TemplateReadiness",
    "TemplateRestart",
    "TemplateRuntime",
    "TemplateScratchDisk",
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
    (
        "DiskVersionState",
        &["local", "uploading", "durable", "ended", "lost"],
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
            "sandbox_not_ready",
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

impl Validated for models::DiskVersionIndexEntry {
    const NAME: &'static str = "DiskVersionIndexEntry";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_index_entry(value, &At::Root)
    }
}

impl Validated for models::DiskVersionIndexPage {
    const NAME: &'static str = "DiskVersionIndexPage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_index_page(value, &At::Root)
    }
}

impl Validated for models::DiskVersionIndexPlace {
    const NAME: &'static str = "DiskVersionIndexPlace";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_index_place(value, &At::Root)
    }
}

impl Validated for models::DiskVersionIndexQuery {
    const NAME: &'static str = "DiskVersionIndexQuery";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_index_query(value, &At::Root)
    }
}

impl Validated for models::DiskVersionListChange {
    const NAME: &'static str = "DiskVersionListChange";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_list_change(value, &At::Root)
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

impl Validated for models::DiskVersionReport {
    const NAME: &'static str = "DiskVersionReport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_report(value, &At::Root)
    }
}

impl Validated for models::DiskVersionReportAnswer {
    const NAME: &'static str = "DiskVersionReportAnswer";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_report_answer(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRoster {
    const NAME: &'static str = "DiskVersionRoster";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_roster(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRosterEntry {
    const NAME: &'static str = "DiskVersionRosterEntry";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_roster_entry(value, &At::Root)
    }
}

impl Validated for models::DiskVersionRules {
    const NAME: &'static str = "DiskVersionRules";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_rules(value, &At::Root)
    }
}

impl Validated for models::DiskVersionState {
    const NAME: &'static str = "DiskVersionState";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_state(value, &At::Root)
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

impl Validated for models::DiskVersionUsage {
    const NAME: &'static str = "DiskVersionUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_usage(value, &At::Root)
    }
}

impl Validated for models::DiskVersionUsagePage {
    const NAME: &'static str = "DiskVersionUsagePage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_disk_version_usage_page(value, &At::Root)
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

impl Validated for models::DurableDiskVersionUsage {
    const NAME: &'static str = "DurableDiskVersionUsage";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_durable_disk_version_usage(value, &At::Root)
    }
}

impl Validated for models::EgressMode {
    const NAME: &'static str = "EgressMode";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_egress_mode(value, &At::Root)
    }
}

impl Validated for models::EndedDiskVersion {
    const NAME: &'static str = "EndedDiskVersion";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_ended_disk_version(value, &At::Root)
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

impl Validated for models::SandboxIdleReclaimRequest {
    const NAME: &'static str = "SandboxIdleReclaimRequest";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_sandbox_idle_reclaim_request(value, &At::Root)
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

impl Validated for models::StoreDiskVersionReport {
    const NAME: &'static str = "StoreDiskVersionReport";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_disk_version_report(value, &At::Root)
    }
}

impl Validated for models::StoreDiskVersionRoster {
    const NAME: &'static str = "StoreDiskVersionRoster";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_store_disk_version_roster(value, &At::Root)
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

impl Validated for models::TemplatePrimeCommand {
    const NAME: &'static str = "TemplatePrimeCommand";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_prime_command(value, &At::Root)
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

impl Validated for models::TemplateScratchDisk {
    const NAME: &'static str = "TemplateScratchDisk";

    fn validate(value: &Value) -> Result<(), Violation> {
        check_template_scratch_disk(value, &At::Root)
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
static RE_22: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}$").ok());
static RE_23: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$").ok());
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
            "sealed_at" => {
                refuse(!(is_integer(x88)), at89, "not integer")?;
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

fn check_disk_version_index_entry(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k212, x213) in v.as_object().into_iter().flatten() {
        let at214 = &At::Key(at, k212);
        match k212.as_str() {
            "version" => {
                check_disk_version(x213, at214)?;
            }
            "state" => {
                check_disk_version_state(x213, at214)?;
            }
            "ended_at_ms" => {
                refuse(!(is_integer(x213)), at214, "not integer")?;
                refuse(below(x213, 0), at214, "below 0")?;
            }
            _ => {
                return at214.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_index_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    for (k215, x216) in v.as_object().into_iter().flatten() {
        let at217 = &At::Key(at, k215);
        match k215.as_str() {
            "versions" => {
                refuse(!(x216.is_array()), at217, "not array")?;
                refuse(items_above(x216, 1000), at217, "more than 1000 items")?;
                for (i, x218) in x216.as_array().into_iter().flatten().enumerate() {
                    let at219 = &At::Index(at217, i);
                    check_disk_version_index_entry(x218, at219)?;
                }
            }
            "next" => {
                check_disk_version_index_place(x216, at217)?;
            }
            _ => {
                return at217.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_index_place(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "taken_at_ms"), at, "missing field taken_at_ms")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k220, x221) in v.as_object().into_iter().flatten() {
        let at222 = &At::Key(at, k220);
        match k220.as_str() {
            "taken_at_ms" => {
                refuse(!(is_integer(x221)), at222, "not integer")?;
                refuse(below(x221, 0), at222, "below 0")?;
            }
            "version" => {
                check_disk_version_id(x221, at222)?;
            }
            _ => {
                return at222.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_index_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "limit"), at, "missing field limit")?;
    for (k223, x224) in v.as_object().into_iter().flatten() {
        let at225 = &At::Key(at, k223);
        match k223.as_str() {
            "tenant_id" => {
                check_tenant_id(x224, at225)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x224, at225)?;
            }
            "labels" => {
                check_disk_version_labels(x224, at225)?;
            }
            "state" => {
                check_disk_version_state(x224, at225)?;
            }
            "taken_from_ms" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "taken_before_ms" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 0), at225, "below 0")?;
            }
            "after" => {
                check_disk_version_index_place(x224, at225)?;
            }
            "limit" => {
                refuse(!(is_integer(x224)), at225, "not integer")?;
                refuse(below(x224, 1), at225, "below 1")?;
                refuse(above(x224, 1000), at225, "above 1000")?;
            }
            _ => {
                return at225.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_labels(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(fields_above(v, 16), at, "more than 16 fields")?;
    for (k226, x227) in v.as_object().into_iter().flatten() {
        let at228 = &At::Key(at, k226);
        refuse(!(x227.is_string()), at228, "not string")?;
        refuse(chars_above(x227, 128), at228, "longer than 128 characters")?;
    }
    Ok(())
}

fn check_disk_version_list_change(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "held_bytes"), at, "missing field held_bytes")?;
    for (k229, x230) in v.as_object().into_iter().flatten() {
        let at231 = &At::Key(at, k229);
        match k229.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x230, at231)?;
            }
            "base" => {
                refuse(!(x230.is_string()), at231, "not string")?;
                refuse(
                    !fits(&RE_3, x230),
                    at231,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "digest" => {
                refuse(!(x230.is_string()), at231, "not string")?;
                refuse(
                    !fits(&RE_3, x230),
                    at231,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 1), at231, "below 1")?;
            }
            "held_bytes" => {
                refuse(!(is_integer(x230)), at231, "not integer")?;
                refuse(below(x230, 0), at231, "below 0")?;
            }
            "gone" => {
                refuse(!(x230.is_boolean()), at231, "not boolean")?;
            }
            "versions" => {
                refuse(!(x230.is_array()), at231, "not array")?;
                refuse(items_above(x230, 80), at231, "more than 80 items")?;
                for (i, x232) in x230.as_array().into_iter().flatten().enumerate() {
                    let at233 = &At::Index(at231, i);
                    check_disk_version(x232, at233)?;
                }
            }
            "ended" => {
                refuse(!(x230.is_array()), at231, "not array")?;
                refuse(items_above(x230, 80), at231, "more than 80 items")?;
                for (i, x234) in x230.as_array().into_iter().flatten().enumerate() {
                    let at235 = &At::Index(at231, i);
                    check_ended_disk_version(x234, at235)?;
                }
            }
            "dropped" => {
                refuse(!(x230.is_array()), at231, "not array")?;
                refuse(items_above(x230, 80), at231, "more than 80 items")?;
                for (i, x236) in x230.as_array().into_iter().flatten().enumerate() {
                    let at237 = &At::Index(at231, i);
                    check_disk_version_id(x236, at237)?;
                }
            }
            _ => {
                return at231.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_object(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "bytes"), at, "missing field bytes")?;
    for (k238, x239) in v.as_object().into_iter().flatten() {
        let at240 = &At::Key(at, k238);
        match k238.as_str() {
            "name" => {
                check_origin_object_name(x239, at240)?;
            }
            "bytes" => {
                refuse(!(is_integer(x239)), at240, "not integer")?;
                refuse(below(x239, 1), at240, "below 1")?;
            }
            "copy" => {
                check_copy_id(x239, at240)?;
            }
            "new" => {
                refuse(!(x239.is_boolean()), at240, "not boolean")?;
            }
            _ => {
                return at240.fail("unknown field");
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
    for (k241, x242) in v.as_object().into_iter().flatten() {
        let at243 = &At::Key(at, k241);
        match k241.as_str() {
            "versions" => {
                refuse(!(x242.is_array()), at243, "not array")?;
                for (i, x244) in x242.as_array().into_iter().flatten().enumerate() {
                    let at245 = &At::Index(at243, i);
                    check_disk_version(x244, at245)?;
                }
            }
            "next_cursor" => {
                refuse(!(x242.is_string()), at243, "not string")?;
                refuse(chars_below(x242, 1), at243, "shorter than 1 characters")?;
                refuse(chars_above(x242, 20), at243, "longer than 20 characters")?;
            }
            "rules" => {
                check_disk_version_rules(x242, at243)?;
            }
            "versions_bytes" => {
                refuse(!(is_integer(x242)), at243, "not integer")?;
                refuse(below(x242, 0), at243, "below 0")?;
            }
            "layers" => {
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

fn check_disk_version_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "origin_id"), at, "missing field origin_id")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k246, x247) in v.as_object().into_iter().flatten() {
        let at248 = &At::Key(at, k246);
        match k246.as_str() {
            "version" => {
                check_disk_version(x247, at248)?;
            }
            "origin_id" => {
                check_origin_id(x247, at248)?;
            }
            "document" => {
                check_manifest_digest(x247, at248)?;
            }
            "objects" => {
                refuse(!(x247.is_array()), at248, "not array")?;
                refuse(items_below(x247, 1), at248, "fewer than 1 items")?;
                refuse(items_above(x247, 65), at248, "more than 65 items")?;
                for (i, x249) in x247.as_array().into_iter().flatten().enumerate() {
                    let at250 = &At::Index(at248, i);
                    check_disk_version_object(x249, at250)?;
                }
            }
            _ => {
                return at248.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_record_alone(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "only_later"), at, "missing field only_later")?;
    for (k251, x252) in v.as_object().into_iter().flatten() {
        let at253 = &At::Key(at, k251);
        match k251.as_str() {
            "expires_after_secs" => {
                refuse(!(is_integer(x252)), at253, "not integer")?;
                refuse(below(x252, 0), at253, "below 0")?;
                refuse(above(x252, 3153600000), at253, "above 3153600000")?;
            }
            "labels" => {
                check_disk_version_labels(x252, at253)?;
            }
            "keep" => {
                refuse(!(x252.is_boolean()), at253, "not boolean")?;
            }
            "only_later" => {
                refuse(!(x252.is_boolean()), at253, "not boolean")?;
            }
            _ => {
                return at253.fail("unknown field");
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
    for (k254, x255) in v.as_object().into_iter().flatten() {
        let at256 = &At::Key(at, k254);
        match k254.as_str() {
            "tenant_id" => {
                check_tenant_id(x255, at256)?;
            }
            "operation_id" => {
                check_operation_id(x255, at256)?;
            }
            "request_digest" => {
                check_manifest_digest(x255, at256)?;
            }
            "version" => {
                check_disk_version(x255, at256)?;
            }
            "alone" => {
                check_disk_version_record_alone(x255, at256)?;
            }
            _ => {
                return at256.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_record_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k257, x258) in v.as_object().into_iter().flatten() {
        let at259 = &At::Key(at, k257);
        match k257.as_str() {
            "outcome" => {
                check_disk_version_record_outcome(x258, at259)?;
            }
            "version" => {
                check_disk_version(x258, at259)?;
            }
            "replayed" => {
                refuse(!(x258.is_boolean()), at259, "not boolean")?;
            }
            _ => {
                return at259.fail("unknown field");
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
    for (k260, x261) in v.as_object().into_iter().flatten() {
        let at262 = &At::Key(at, k260);
        match k260.as_str() {
            "tenant_id" => {
                check_tenant_id(x261, at262)?;
            }
            "operation_id" => {
                check_operation_id(x261, at262)?;
            }
            "request_digest" => {
                check_manifest_digest(x261, at262)?;
            }
            "version" => {
                check_disk_version(x261, at262)?;
            }
            _ => {
                return at262.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_report(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "disks"), at, "missing field disks")?;
    for (k263, x264) in v.as_object().into_iter().flatten() {
        let at265 = &At::Key(at, k263);
        match k263.as_str() {
            "disks" => {
                refuse(!(x264.is_array()), at265, "not array")?;
                refuse(items_below(x264, 1), at265, "fewer than 1 items")?;
                refuse(items_above(x264, 80), at265, "more than 80 items")?;
                for (i, x266) in x264.as_array().into_iter().flatten().enumerate() {
                    let at267 = &At::Index(at265, i);
                    check_disk_version_list_change(x266, at267)?;
                }
            }
            _ => {
                return at265.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_report_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "whole"), at, "missing field whole")?;
    for (k268, x269) in v.as_object().into_iter().flatten() {
        let at270 = &At::Key(at, k268);
        match k268.as_str() {
            "whole" => {
                refuse(!(x269.is_array()), at270, "not array")?;
                refuse(items_above(x269, 1000), at270, "more than 1000 items")?;
                for (i, x271) in x269.as_array().into_iter().flatten().enumerate() {
                    let at272 = &At::Index(at270, i);
                    check_sandbox_id(x271, at272)?;
                }
            }
            _ => {
                return at270.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_roster(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "disks"), at, "missing field disks")?;
    for (k273, x274) in v.as_object().into_iter().flatten() {
        let at275 = &At::Key(at, k273);
        match k273.as_str() {
            "after" => {
                check_sandbox_id(x274, at275)?;
            }
            "upto" => {
                check_sandbox_id(x274, at275)?;
            }
            "disks" => {
                refuse(!(x274.is_array()), at275, "not array")?;
                refuse(items_above(x274, 1000), at275, "more than 1000 items")?;
                for (i, x276) in x274.as_array().into_iter().flatten().enumerate() {
                    let at277 = &At::Index(at275, i);
                    check_disk_version_roster_entry(x276, at277)?;
                }
            }
            _ => {
                return at275.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_roster_entry(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k278, x279) in v.as_object().into_iter().flatten() {
        let at280 = &At::Key(at, k278);
        match k278.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x279, at280)?;
            }
            "digest" => {
                refuse(!(x279.is_string()), at280, "not string")?;
                refuse(
                    !fits(&RE_3, x279),
                    at280,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at280.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_rules(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k281, x282) in v.as_object().into_iter().flatten() {
        let at283 = &At::Key(at, k281);
        match k281.as_str() {
            "keep_last_count" => {
                refuse(!(is_integer(x282)), at283, "not integer")?;
                refuse(below(x282, 1), at283, "below 1")?;
                refuse(above(x282, 4294967295), at283, "above 4294967295")?;
            }
            "keep_last_secs" => {
                refuse(!(is_integer(x282)), at283, "not integer")?;
                refuse(below(x282, 1), at283, "below 1")?;
            }
            "max_bytes" => {
                refuse(!(is_integer(x282)), at283, "not integer")?;
                refuse(below(x282, 1), at283, "below 1")?;
            }
            _ => {
                return at283.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_state(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !(matches!(
            v.as_str(),
            Some("local" | "uploading" | "durable" | "ended" | "lost")
        )),
        at,
        "not a value of the enumeration",
    )?;
    Ok(())
}

fn check_disk_version_take(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k284, x285) in v.as_object().into_iter().flatten() {
        let at286 = &At::Key(at, k284);
        match k284.as_str() {
            "labels" => {
                check_disk_version_labels(x285, at286)?;
            }
            "keep" => {
                refuse(!(x285.is_boolean()), at286, "not boolean")?;
            }
            "durable" => {
                refuse(!(x285.is_boolean()), at286, "not boolean")?;
            }
            "expires_after_secs" => {
                refuse(!(is_integer(x285)), at286, "not integer")?;
                refuse(below(x285, 1), at286, "below 1")?;
                refuse(above(x285, 3153600000), at286, "above 3153600000")?;
            }
            "root" => {
                refuse(!(x285.is_boolean()), at286, "not boolean")?;
            }
            _ => {
                return at286.fail("unknown field");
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

fn check_disk_version_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "held_bytes"), at, "missing field held_bytes")?;
    refuse(
        missing(v, "held_mib_seconds"),
        at,
        "missing field held_mib_seconds",
    )?;
    refuse(
        missing(v, "dropped_versions"),
        at,
        "missing field dropped_versions",
    )?;
    for (k287, x288) in v.as_object().into_iter().flatten() {
        let at289 = &At::Key(at, k287);
        match k287.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x288, at289)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 1), at289, "below 1")?;
            }
            "held_bytes" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "held_mib_seconds" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "dropped_versions" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            "ended_at_ms" => {
                refuse(!(is_integer(x288)), at289, "not integer")?;
                refuse(below(x288, 0), at289, "below 0")?;
            }
            _ => {
                return at289.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_disk_version_usage_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "disks"), at, "missing field disks")?;
    refuse(missing(v, "durable"), at, "missing field durable")?;
    for (k290, x291) in v.as_object().into_iter().flatten() {
        let at292 = &At::Key(at, k290);
        match k290.as_str() {
            "disks" => {
                refuse(!(x291.is_array()), at292, "not array")?;
                refuse(items_above(x291, 1000), at292, "more than 1000 items")?;
                for (i, x293) in x291.as_array().into_iter().flatten().enumerate() {
                    let at294 = &At::Index(at292, i);
                    check_disk_version_usage(x293, at294)?;
                }
            }
            "durable" => {
                check_durable_disk_version_usage(x291, at292)?;
            }
            "next" => {
                check_sandbox_id(x291, at292)?;
            }
            _ => {
                return at292.fail("unknown field");
            }
        }
    }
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

fn check_durable_disk_version_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "versions"), at, "missing field versions")?;
    refuse(missing(v, "stored_bytes"), at, "missing field stored_bytes")?;
    refuse(missing(v, "versions_max"), at, "missing field versions_max")?;
    refuse(missing(v, "bytes_max"), at, "missing field bytes_max")?;
    for (k295, x296) in v.as_object().into_iter().flatten() {
        let at297 = &At::Key(at, k295);
        match k295.as_str() {
            "versions" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "stored_bytes" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "versions_max" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            "bytes_max" => {
                refuse(!(is_integer(x296)), at297, "not integer")?;
                refuse(below(x296, 0), at297, "below 0")?;
            }
            _ => {
                return at297.fail("unknown field");
            }
        }
    }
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

fn check_ended_disk_version(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    refuse(missing(v, "ended_at_ms"), at, "missing field ended_at_ms")?;
    for (k298, x299) in v.as_object().into_iter().flatten() {
        let at300 = &At::Key(at, k298);
        match k298.as_str() {
            "version" => {
                check_disk_version(x299, at300)?;
            }
            "ended_at_ms" => {
                refuse(!(is_integer(x299)), at300, "not integer")?;
                refuse(below(x299, 0), at300, "below 0")?;
            }
            _ => {
                return at300.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_ended_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k301, x302) in v.as_object().into_iter().flatten() {
        let at303 = &At::Key(at, k301);
        match k301.as_str() {
            "outcome" => {
                check_ended_run_outcome(x302, at303)?;
            }
            _ => {
                return at303.fail("unknown field");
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
    for (k304, x305) in v.as_object().into_iter().flatten() {
        let at306 = &At::Key(at, k304);
        match k304.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x305, at306)?;
            }
            "tenancy" => {
                check_tenancy(x305, at306)?;
            }
            "kill_operation_id" => {
                let matched = usize::from(check_operation_id(x305, at306).is_ok())
                    + usize::from(x305.is_null());
                refuse(
                    matched != 1,
                    at306,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "commit_may_land" => {
                refuse(!(x305.is_boolean()), at306, "not boolean")?;
            }
            _ => {
                return at306.fail("unknown field");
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
    for (k307, x308) in v.as_object().into_iter().flatten() {
        let at309 = &At::Key(at, k307);
        match k307.as_str() {
            "epoch" => {
                refuse(!(x308.is_string()), at309, "not string")?;
                refuse(!fits(&RE_4, x308), at309, "does not match ^[0-9a-f]{32}$")?;
            }
            "revision" => {
                refuse(!(is_integer(x308)), at309, "not integer")?;
                refuse(below(x308, 0), at309, "below 0")?;
            }
            "names" => {
                refuse(!(x308.is_array()), at309, "not array")?;
                refuse(items_above(x308, 128), at309, "more than 128 items")?;
                for (i, x310) in x308.as_array().into_iter().flatten().enumerate() {
                    let at311 = &At::Index(at309, i);
                    refuse(!(x310.is_string()), at311, "not string")?;
                }
            }
            "agent_applied" => {
                refuse(!(x308.is_boolean()), at309, "not boolean")?;
            }
            "file_applied" => {
                refuse(!(x308.is_boolean()), at309, "not boolean")?;
            }
            "envd_applied" => {
                refuse(!(x308.is_boolean()), at309, "not boolean")?;
            }
            "envd_pending" => {
                refuse(!(x308.is_boolean()), at309, "not boolean")?;
            }
            "operation_id" => {
                refuse(!(x308.is_string()), at309, "not string")?;
                refuse(!fits(&RE_4, x308), at309, "does not match ^[0-9a-f]{32}$")?;
            }
            "failure" => {
                refuse(!(x308.is_string()), at309, "not string")?;
                refuse(
                    chars_above(x308, 4096),
                    at309,
                    "longer than 4096 characters",
                )?;
            }
            "reader_gid" => {
                refuse(!(is_integer(x308)), at309, "not integer")?;
                refuse(below(x308, 0), at309, "below 0")?;
                refuse(above(x308, 4294967294), at309, "above 4294967294")?;
            }
            _ => {
                return at309.fail("unknown field");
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
    for (k312, x313) in v.as_object().into_iter().flatten() {
        let at314 = &At::Key(at, k312);
        match k312.as_str() {
            "node_id" => {
                check_node_id(x313, at314)?;
            }
            "instance_uid" => {
                check_instance_uid(x313, at314)?;
            }
            "state" => {
                check_evacuation_state(x313, at314)?;
            }
            "started_at" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x313, at314)?;
            }
            "updated_at" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
            }
            "started" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_m1(x313, at314).is_ok())
                    + usize::from(x313.is_null());
                refuse(
                    matched != 1,
                    at314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_m2(x313, at314).is_ok())
                    + usize::from(x313.is_null());
                refuse(
                    matched != 1,
                    at314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x313.is_array()), at314, "not array")?;
                refuse(items_above(x313, 1024), at314, "more than 1024 items")?;
                for (i, x315) in x313.as_array().into_iter().flatten().enumerate() {
                    let at316 = &At::Index(at314, i);
                    check_evacuation_failure(x315, at316)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x313)), at314, "not integer")?;
                refuse(below(x313, 0), at314, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_m3(x313, at314).is_ok())
                    + usize::from(x313.is_null());
                refuse(
                    matched != 1,
                    at314,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at314.fail("unknown field");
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
    for (k317, x318) in v.as_object().into_iter().flatten() {
        let at319 = &At::Key(at, k317);
        match k317.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x318, at319)?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x318, at319)?;
            }
            "reason" => {
                check_migration_reason(x318, at319)?;
            }
            "migration_id" => {
                let matched = usize::from(check_operation_id(x318, at319).is_ok())
                    + usize::from(x318.is_null());
                refuse(
                    matched != 1,
                    at319,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x318, at319).is_ok())
                    + usize::from(x318.is_null());
                refuse(
                    matched != 1,
                    at319,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "at" => {
                refuse(!(is_integer(x318)), at319, "not integer")?;
            }
            _ => {
                return at319.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_evacuation_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "evacuations"), at, "missing field evacuations")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k320, x321) in v.as_object().into_iter().flatten() {
        let at322 = &At::Key(at, k320);
        match k320.as_str() {
            "evacuations" => {
                refuse(!(x321.is_array()), at322, "not array")?;
                for (i, x323) in x321.as_array().into_iter().flatten().enumerate() {
                    let at324 = &At::Index(at322, i);
                    check_evacuation(x323, at324)?;
                }
            }
            "next" => {
                let matched =
                    usize::from(check_node_id(x321, at322).is_ok()) + usize::from(x321.is_null());
                refuse(
                    matched != 1,
                    at322,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at322.fail("unknown field");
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
    for (k325, x326) in v.as_object().into_iter().flatten() {
        let at327 = &At::Key(at, k325);
        match k325.as_str() {
            "instance_uid" => {
                check_instance_uid(x326, at327)?;
            }
            "state" => {
                check_evacuation_state(x326, at327)?;
            }
            "started" => {
                refuse(!(is_integer(x326)), at327, "not integer")?;
                refuse(below(x326, 0), at327, "below 0")?;
            }
            "remaining" => {
                let matched = usize::from(check_evacuation_progress_m1(x326, at327).is_ok())
                    + usize::from(x326.is_null());
                refuse(
                    matched != 1,
                    at327,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "observed_at" => {
                let matched = usize::from(check_evacuation_progress_m2(x326, at327).is_ok())
                    + usize::from(x326.is_null());
                refuse(
                    matched != 1,
                    at327,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "failures" => {
                refuse(!(x326.is_array()), at327, "not array")?;
                refuse(items_above(x326, 1024), at327, "more than 1024 items")?;
                for (i, x328) in x326.as_array().into_iter().flatten().enumerate() {
                    let at329 = &At::Index(at327, i);
                    check_evacuation_failure(x328, at329)?;
                }
            }
            "failures_dropped" => {
                refuse(!(is_integer(x326)), at327, "not integer")?;
                refuse(below(x326, 0), at327, "below 0")?;
            }
            "admission_open_since" => {
                let matched = usize::from(check_evacuation_progress_m3(x326, at327).is_ok())
                    + usize::from(x326.is_null());
                refuse(
                    matched != 1,
                    at327,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at327.fail("unknown field");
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
    for (k330, x331) in v.as_object().into_iter().flatten() {
        let at332 = &At::Key(at, k330);
        match k330.as_str() {
            "node_id" => {
                check_node_id(x331, at332)?;
            }
            "deadline_secs" => {
                refuse(!(is_integer(x331)), at332, "not integer")?;
                refuse(below(x331, 1), at332, "below 1")?;
                refuse(above(x331, 604800), at332, "above 604800")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x331, at332)?;
            }
            _ => {
                return at332.fail("unknown field");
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
    for (k333, x334) in v.as_object().into_iter().flatten() {
        let at335 = &At::Key(at, k333);
        match k333.as_str() {
            "node_id" => {
                check_node_id(x334, at335)?;
            }
            "instance_uid" => {
                check_instance_uid(x334, at335)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x334)), at335, "not integer")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x334, at335)?;
            }
            _ => {
                return at335.fail("unknown field");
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
    for (k336, x337) in v.as_object().into_iter().flatten() {
        let at338 = &At::Key(at, k336);
        match k336.as_str() {
            "kind" => {
                refuse(!(x337.is_string()), at338, "not string")?;
                refuse(
                    !(matches!(x337.as_str(), Some("exec"))),
                    at338,
                    "not a value of the enumeration",
                )?;
            }
            "argv" => {
                refuse(!(x337.is_array()), at338, "not array")?;
                refuse(items_below(x337, 1), at338, "fewer than 1 items")?;
                refuse(items_above(x337, 256), at338, "more than 256 items")?;
                for (i, x339) in x337.as_array().into_iter().flatten().enumerate() {
                    let at340 = &At::Index(at338, i);
                    refuse(!(x339.is_string()), at340, "not string")?;
                    refuse(chars_below(x339, 1), at340, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x339, 4096),
                        at340,
                        "longer than 4096 characters",
                    )?;
                }
            }
            _ => {
                return at338.fail("unknown field");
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
    for (k341, x342) in v.as_object().into_iter().flatten() {
        let at343 = &At::Key(at, k341);
        match k341.as_str() {
            "operations" => {
                refuse(!(x342.is_array()), at343, "not array")?;
                for (i, x344) in x342.as_array().into_iter().flatten().enumerate() {
                    let at345 = &At::Index(at343, i);
                    check_internal_operation_view(x344, at345)?;
                }
            }
            "next" => {
                refuse(
                    !(x342.is_string() || x342.is_null()),
                    at343,
                    "not string or null",
                )?;
            }
            _ => {
                return at343.fail("unknown field");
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
    for (k346, x347) in v.as_object().into_iter().flatten() {
        let at348 = &At::Key(at, k346);
        match k346.as_str() {
            "new_per_sec" => {
                refuse(!(is_integer(x347)), at348, "not integer")?;
                refuse(below(x347, 1), at348, "below 1")?;
            }
            "open" => {
                refuse(!(is_integer(x347)), at348, "not integer")?;
                refuse(below(x347, 1), at348, "below 1")?;
            }
            _ => {
                return at348.fail("unknown field");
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
    for (k349, x350) in v.as_object().into_iter().flatten() {
        let at351 = &At::Key(at, k349);
        match k349.as_str() {
            "busy_permille" => {
                refuse(!(is_integer(x350)), at351, "not integer")?;
                refuse(below(x350, 0), at351, "below 0")?;
                refuse(above(x350, 1000), at351, "above 1000")?;
            }
            "iowait_permille" => {
                refuse(!(is_integer(x350)), at351, "not integer")?;
                refuse(below(x350, 0), at351, "below 0")?;
                refuse(above(x350, 1000), at351, "above 1000")?;
            }
            "steal_permille" => {
                refuse(!(is_integer(x350)), at351, "not integer")?;
                refuse(below(x350, 0), at351, "below 0")?;
                refuse(above(x350, 1000), at351, "above 1000")?;
            }
            _ => {
                return at351.fail("unknown field");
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
    for (k352, x353) in v.as_object().into_iter().flatten() {
        let at354 = &At::Key(at, k352);
        match k352.as_str() {
            "early_kills" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
                refuse(below(x353, 0), at354, "below 0")?;
            }
            "rescues" => {
                refuse(!(is_integer(x353)), at354, "not integer")?;
                refuse(below(x353, 0), at354, "below 0")?;
            }
            "rescued" => {
                refuse(!(x353.is_boolean()), at354, "not boolean")?;
            }
            "early_kill" => {
                refuse(!(x353.is_boolean()), at354, "not boolean")?;
            }
            _ => {
                return at354.fail("unknown field");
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
    for (k355, x356) in v.as_object().into_iter().flatten() {
        let at357 = &At::Key(at, k355);
        match k355.as_str() {
            "total_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "free_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "available_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "buffers_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "cached_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "dirty_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "writeback_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "mapped_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "slab_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "slab_reclaimable_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            "page_tables_bytes" => {
                refuse(!(is_integer(x356)), at357, "not integer")?;
                refuse(below(x356, 0), at357, "below 0")?;
            }
            _ => {
                return at357.fail("unknown field");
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
    for (k358, x359) in v.as_object().into_iter().flatten() {
        let at360 = &At::Key(at, k358);
        match k358.as_str() {
            "pid" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 1), at360, "below 1")?;
            }
            "ppid" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 0), at360, "below 0")?;
            }
            "state" => {
                refuse(!(x359.is_string()), at360, "not string")?;
                refuse(chars_above(x359, 1), at360, "longer than 1 characters")?;
            }
            "comm" => {
                refuse(!(x359.is_string()), at360, "not string")?;
                refuse(chars_above(x359, 64), at360, "longer than 64 characters")?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 0), at360, "below 0")?;
            }
            "cpu_ms" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 0), at360, "below 0")?;
            }
            "threads" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, 0), at360, "below 0")?;
            }
            "oom_score_adj" => {
                refuse(!(is_integer(x359)), at360, "not integer")?;
                refuse(below(x359, -1000), at360, "below -1000")?;
                refuse(above(x359, 1000), at360, "above 1000")?;
            }
            "cmdline" => {
                refuse(!(x359.is_string()), at360, "not string")?;
                refuse(chars_above(x359, 256), at360, "longer than 256 characters")?;
            }
            _ => {
                return at360.fail("unknown field");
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
    for (k361, x362) in v.as_object().into_iter().flatten() {
        let at363 = &At::Key(at, k361);
        match k361.as_str() {
            "seq" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "uptime_ms" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "trigger" => {
                refuse(!(x362.is_string()), at363, "not string")?;
                refuse(
                    !(matches!(x362.as_str(), Some("timer" | "event"))),
                    at363,
                    "not a value of the enumeration",
                )?;
            }
            "period_ms" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "top_n" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "online_cpus" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "load5_milli" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "load15_milli" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "procs_running" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "procs_blocked" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "thread_count" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "truncated" => {
                refuse(!(x362.is_boolean()), at363, "not boolean")?;
            }
            "cpu" => {
                check_guest_diagnostic_cpu(x362, at363)?;
            }
            "memory" => {
                check_guest_diagnostic_memory(x362, at363)?;
            }
            "workload" => {
                check_guest_diagnostic_workload(x362, at363)?;
            }
            "guard" => {
                check_guest_diagnostic_guard(x362, at363)?;
            }
            "root_used_bytes" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "root_total_bytes" => {
                refuse(!(is_integer(x362)), at363, "not integer")?;
                refuse(below(x362, 0), at363, "below 0")?;
            }
            "top" => {
                refuse(!(x362.is_array()), at363, "not array")?;
                refuse(items_above(x362, 64), at363, "more than 64 items")?;
                for (i, x364) in x362.as_array().into_iter().flatten().enumerate() {
                    let at365 = &At::Index(at363, i);
                    check_guest_diagnostic_process(x364, at365)?;
                }
            }
            "kills" => {
                refuse(!(x362.is_array()), at363, "not array")?;
                refuse(items_above(x362, 32), at363, "more than 32 items")?;
                for (i, x366) in x362.as_array().into_iter().flatten().enumerate() {
                    let at367 = &At::Index(at363, i);
                    check_guest_oom_kill(x366, at367)?;
                }
            }
            "kernel_tasks" => {
                refuse(!(x362.is_array()), at363, "not array")?;
                refuse(items_above(x362, 32), at363, "more than 32 items")?;
                for (i, x368) in x362.as_array().into_iter().flatten().enumerate() {
                    let at369 = &At::Index(at363, i);
                    refuse(!(x368.is_string()), at369, "not string")?;
                    refuse(chars_above(x368, 256), at369, "longer than 256 characters")?;
                }
            }
            _ => {
                return at363.fail("unknown field");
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
    for (k370, x371) in v.as_object().into_iter().flatten() {
        let at372 = &At::Key(at, k370);
        match k370.as_str() {
            "current_bytes" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "limit_bytes" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "anon_bytes" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "file_bytes" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "shmem_bytes" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "kernel_bytes" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "file_refaults" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "major_faults" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "max_events" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "oom_events" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x371)), at372, "not integer")?;
                refuse(below(x371, 0), at372, "below 0")?;
            }
            _ => {
                return at372.fail("unknown field");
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
    for (k373, x374) in v.as_object().into_iter().flatten() {
        let at375 = &At::Key(at, k373);
        match k373.as_str() {
            "point" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(
                    !(matches!(x374.as_str(), Some("before_checkpoint" | "after_restore"))),
                    at375,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(
                    !(matches!(
                        x374.as_str(),
                        Some("checkpoint" | "restored" | "source_resumed")
                    )),
                    at375,
                    "not a value of the enumeration",
                )?;
            }
            "outcome" => {
                refuse(!(x374.is_string()), at375, "not string")?;
                refuse(
                    !(matches!(
                        x374.as_str(),
                        Some("passed" | "failed" | "timed_out" | "started")
                    )),
                    at375,
                    "not a value of the enumeration",
                )?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            "duration_ms" => {
                refuse(!(is_integer(x374)), at375, "not integer")?;
                refuse(below(x374, 0), at375, "below 0")?;
            }
            _ => {
                return at375.fail("unknown field");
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
    for (k376, x377) in v.as_object().into_iter().flatten() {
        let at378 = &At::Key(at, k376);
        match k376.as_str() {
            "egress_mode" => {
                check_egress_mode(x377, at378)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x377)), at378, "not integer")?;
                refuse(below(x377, 1), at378, "below 1")?;
            }
            _ => {
                return at378.fail("unknown field");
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
    for (k379, x380) in v.as_object().into_iter().flatten() {
        let at381 = &At::Key(at, k379);
        match k379.as_str() {
            "pid" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 1), at381, "below 1")?;
            }
            "process" => {
                refuse(!(x380.is_string()), at381, "not string")?;
                refuse(chars_above(x380, 64), at381, "longer than 64 characters")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 0), at381, "below 0")?;
            }
            "scope" => {
                refuse(!(x380.is_string()), at381, "not string")?;
                refuse(
                    !(matches!(x380.as_str(), Some("cgroup" | "guest" | "early"))),
                    at381,
                    "not a value of the enumeration",
                )?;
            }
            "rss_bytes" => {
                refuse(!(is_integer(x380)), at381, "not integer")?;
                refuse(below(x380, 0), at381, "below 0")?;
            }
            _ => {
                return at381.fail("unknown field");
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
    for (k382, x383) in v.as_object().into_iter().flatten() {
        let at384 = &At::Key(at, k382);
        match k382.as_str() {
            "name" => {
                refuse(!(x383.is_string()), at384, "not string")?;
                refuse(chars_below(x383, 1), at384, "shorter than 1 characters")?;
                refuse(chars_above(x383, 128), at384, "longer than 128 characters")?;
            }
            "running" => {
                refuse(!(x383.is_boolean()), at384, "not boolean")?;
            }
            "restarts" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
                refuse(below(x383, 0), at384, "below 0")?;
            }
            "liveness_kills" => {
                refuse(!(is_integer(x383)), at384, "not integer")?;
                refuse(below(x383, 0), at384, "below 0")?;
            }
            "last_end" => {
                check_guest_supervised_end(x383, at384)?;
            }
            _ => {
                return at384.fail("unknown field");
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
    for (k385, x386) in v.as_object().into_iter().flatten() {
        let at387 = &At::Key(at, k385);
        match k385.as_str() {
            "exit_code" => {
                refuse(!(is_integer(x386)), at387, "not integer")?;
                refuse(below(x386, -1), at387, "below -1")?;
                refuse(above(x386, 255), at387, "above 255")?;
            }
            "oom_killed" => {
                refuse(!(x386.is_boolean()), at387, "not boolean")?;
            }
            "liveness" => {
                refuse(!(x386.is_boolean()), at387, "not boolean")?;
            }
            "at_unix_ms" => {
                refuse(!(is_integer(x386)), at387, "not integer")?;
                refuse(below(x386, 0), at387, "below 0")?;
            }
            _ => {
                return at387.fail("unknown field");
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
    for (k388, x389) in v.as_object().into_iter().flatten() {
        let at390 = &At::Key(at, k388);
        match k388.as_str() {
            "expect_tenancy" => {
                check_tenancy(x389, at390)?;
            }
            "target" => {
                check_node_instance_key(x389, at390)?;
            }
            "operation_id" => {
                check_operation_id(x389, at390)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x389)), at390, "not integer")?;
            }
            "source_closed" => {
                refuse(!(x389.is_boolean()), at390, "not boolean")?;
            }
            _ => {
                return at390.fail("unknown field");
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
    for (k391, x392) in v.as_object().into_iter().flatten() {
        let at393 = &At::Key(at, k391);
        match k391.as_str() {
            "owner" => {
                check_node_instance_key(x392, at393)?;
            }
            "tenancy" => {
                check_tenancy(x392, at393)?;
            }
            "operation_id" => {
                check_operation_id(x392, at393)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x392)), at393, "not integer")?;
            }
            _ => {
                return at393.fail("unknown field");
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
    for (k394, x395) in v.as_object().into_iter().flatten() {
        let at396 = &At::Key(at, k394);
        match k394.as_str() {
            "commit" => {
                check_archive_commit_request(x395, at396)?;
            }
            "handoff" => {
                check_handoff_plan(x395, at396)?;
            }
            "peers" => {
                check_peer_held(x395, at396)?;
            }
            "source_ms" => {
                refuse(!(is_integer(x395)), at396, "not integer")?;
                refuse(below(x395, 0), at396, "below 0")?;
            }
            _ => {
                return at396.fail("unknown field");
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
    for (k397, x398) in v.as_object().into_iter().flatten() {
        let at399 = &At::Key(at, k397);
        match k397.as_str() {
            "owner" => {
                check_node_instance_key(x398, at399)?;
            }
            "tenancy" => {
                check_tenancy(x398, at399)?;
            }
            "operation_id" => {
                check_operation_id(x398, at399)?;
            }
            "mode" => {
                check_handoff_adopted_mode(x398, at399)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x398, at399).is_ok())
                    + usize::from(x398.is_null());
                refuse(
                    matched != 1,
                    at399,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "activated_at_ms" => {
                refuse(!(is_integer(x398)), at399, "not integer")?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_handoff_confirm_request_m1(x398, at399).is_ok())
                    + usize::from(x398.is_null());
                refuse(
                    matched != 1,
                    at399,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at399.fail("unknown field");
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
    for (k400, x401) in v.as_object().into_iter().flatten() {
        let at402 = &At::Key(at, k400);
        match k400.as_str() {
            "kind" => {
                refuse(!(x401.is_string()), at402, "not string")?;
                refuse(
                    !(matches!(x401.as_str(), Some("paused"))),
                    at402,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at402.fail("unknown field");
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
    for (k403, x404) in v.as_object().into_iter().flatten() {
        let at405 = &At::Key(at, k403);
        match k403.as_str() {
            "migration_id" => {
                check_operation_id(x404, at405)?;
            }
            "target" => {
                check_node_instance_key(x404, at405)?;
            }
            "restore_operation_id" => {
                check_operation_id(x404, at405)?;
            }
            "mode" => {
                check_handoff_mode(x404, at405)?;
            }
            "restore_lease_secs" => {
                refuse(!(is_integer(x404)), at405, "not integer")?;
                refuse(below(x404, 60), at405, "below 60")?;
                refuse(above(x404, 3600), at405, "above 3600")?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x404)), at405, "not integer")?;
                refuse(below(x404, 2), at405, "below 2")?;
                refuse(above(x404, 16), at405, "above 16")?;
            }
            "retry_window_secs" => {
                refuse(!(is_integer(x404)), at405, "not integer")?;
                refuse(below(x404, 1), at405, "below 1")?;
                refuse(above(x404, 86400), at405, "above 86400")?;
            }
            "restore_plan" => {
                check_handoff_restore_plan(x404, at405)?;
            }
            _ => {
                return at405.fail("unknown field");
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
    refuse(
        missing(v, "restore_format"),
        at,
        "missing field restore_format",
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
    for (k406, x407) in v.as_object().into_iter().flatten() {
        let at408 = &At::Key(at, k406);
        match k406.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x407, at408)?;
            }
            "migration_id" => {
                check_operation_id(x407, at408)?;
            }
            "source" => {
                check_node_instance_key(x407, at408)?;
            }
            "artifact_id" => {
                check_artifact_id(x407, at408)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x407, at408)?;
            }
            "restore_format" => {
                check_restore_format(x407, at408)?;
            }
            "mode" => {
                check_handoff_expiry_mode(x407, at408)?;
            }
            "expires_at_ms" => {
                refuse(
                    !(is_integer(x407) || x407.is_null()),
                    at408,
                    "not integer or null",
                )?;
            }
            "expiry_action" => {
                let matched = usize::from(check_expiry_action(x407, at408).is_ok())
                    + usize::from(x407.is_null());
                refuse(
                    matched != 1,
                    at408,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "retry_attempts" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
            }
            "retry_until_ms" => {
                refuse(!(is_integer(x407)), at408, "not integer")?;
            }
            "attempts" => {
                refuse(!(x407.is_array()), at408, "not array")?;
                for (i, x409) in x407.as_array().into_iter().flatten().enumerate() {
                    let at410 = &At::Index(at408, i);
                    check_handoff_attempt(x409, at410)?;
                }
            }
            "restore_plan" => {
                check_handoff_restore_plan(x407, at408)?;
            }
            "anchor" => {
                check_sandbox_anchor(x407, at408)?;
            }
            "peers" => {
                check_peer_held(x407, at408)?;
            }
            _ => {
                return at408.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_handoff_recovery_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "recoveries"), at, "missing field recoveries")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k411, x412) in v.as_object().into_iter().flatten() {
        let at413 = &At::Key(at, k411);
        match k411.as_str() {
            "recoveries" => {
                refuse(!(x412.is_array()), at413, "not array")?;
                for (i, x414) in x412.as_array().into_iter().flatten().enumerate() {
                    let at415 = &At::Index(at413, i);
                    check_handoff_recovery(x414, at415)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x412, at413).is_ok())
                    + usize::from(x412.is_null());
                refuse(
                    matched != 1,
                    at413,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at413.fail("unknown field");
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
    for (k416, x417) in v.as_object().into_iter().flatten() {
        let at418 = &At::Key(at, k416);
        match k416.as_str() {
            "operation_digest" => {
                check_manifest_digest(x417, at418)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x417, at418)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x417, at418)?;
            }
            "network_authority" => {
                check_node_network_authority(x417, at418)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x417)), at418, "not integer")?;
                refuse(below(x417, 0), at418, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x417, at418)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x417, at418)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x417, at418)?;
            }
            _ => {
                return at418.fail("unknown field");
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
    for (k419, x420) in v.as_object().into_iter().flatten() {
        let at421 = &At::Key(at, k419);
        match k419.as_str() {
            "migration_id" => {
                check_operation_id(x420, at421)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x420, at421)?;
            }
            "artifact_id" => {
                check_artifact_id(x420, at421)?;
            }
            "round" => {
                refuse(!(is_integer(x420)), at421, "not integer")?;
                refuse(below(x420, 1), at421, "below 1")?;
            }
            "memory_chain" => {
                check_blob_digest(x420, at421)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x420)), at421, "not integer")?;
                refuse(below(x420, 0), at421, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x420, at421)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x420, at421)?;
            }
            "rootfs_drive" => {
                refuse(!(is_integer(x420)), at421, "not integer")?;
                refuse(below(x420, 0), at421, "below 0")?;
            }
            _ => {
                return at421.fail("unknown field");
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
    for (k422, x423) in v.as_object().into_iter().flatten() {
        let at424 = &At::Key(at, k422);
        match k422.as_str() {
            "max_rounds" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 1), at424, "below 1")?;
                refuse(above(x423, 32), at424, "above 32")?;
            }
            "residual_mib" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 1), at424, "below 1")?;
                refuse(above(x423, 65536), at424, "above 65536")?;
            }
            "residual_ms" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 1), at424, "below 1")?;
                refuse(above(x423, 60000), at424, "above 60000")?;
            }
            "budget_secs" => {
                refuse(!(is_integer(x423)), at424, "not integer")?;
                refuse(below(x423, 1), at424, "below 1")?;
                refuse(above(x423, 600), at424, "above 600")?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x423, at424)?;
            }
            _ => {
                return at424.fail("unknown field");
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
    for (k425, x426) in v.as_object().into_iter().flatten() {
        let at427 = &At::Key(at, k425);
        match k425.as_str() {
            "kind" => {
                refuse(!(x426.is_string()), at427, "not string")?;
                refuse(
                    !(matches!(x426.as_str(), Some("running"))),
                    at427,
                    "not a value of the enumeration",
                )?;
            }
            "stop_timeout_secs" => {
                refuse(!(is_integer(x426)), at427, "not integer")?;
                refuse(below(x426, 1), at427, "below 1")?;
                refuse(above(x426, 3600), at427, "above 3600")?;
            }
            "rounds" => {
                check_handoff_rounds(x426, at427)?;
            }
            _ => {
                return at427.fail("unknown field");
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
    for (k428, x429) in v.as_object().into_iter().flatten() {
        let at430 = &At::Key(at, k428);
        match k428.as_str() {
            "artifact_id" => {
                check_artifact_id(x429, at430)?;
            }
            "kind" => {
                check_artifact_kind(x429, at430)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x429, at430)?;
            }
            "tenant_id" => {
                check_tenant_id(x429, at430)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x429.is_string()), at430, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x429.is_string()), at430, "not string")?;
                refuse(chars_below(x429, 1), at430, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x429, at430)?;
            }
            "agent_wire" => {
                check_agent_wire(x429, at430)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x429, at430).is_ok())
                    + usize::from(x429.is_null());
                refuse(
                    matched != 1,
                    at430,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x429, at430)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x429)), at430, "not integer")?;
                refuse(below(x429, 1), at430, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x429)), at430, "not integer")?;
                refuse(below(x429, 1), at430, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x429)), at430, "not integer")?;
                refuse(below(x429, 1), at430, "below 1")?;
            }
            "root" => {
                check_blob_digest(x429, at430)?;
            }
            "holders" => {
                refuse(!(x429.is_array()), at430, "not array")?;
                refuse(items_below(x429, 1), at430, "fewer than 1 items")?;
                refuse(items_above(x429, 16), at430, "more than 16 items")?;
                for (i, x431) in x429.as_array().into_iter().flatten().enumerate() {
                    let at432 = &At::Index(at430, i);
                    check_peer_holder(x431, at432)?;
                }
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x429, at430).is_ok())
                    + usize::from(x429.is_null());
                refuse(
                    matched != 1,
                    at430,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x429, at430).is_ok())
                    + usize::from(x429.is_null());
                refuse(
                    matched != 1,
                    at430,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at430.fail("unknown field");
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
    for (k433, x434) in v.as_object().into_iter().flatten() {
        let at435 = &At::Key(at, k433);
        match k433.as_str() {
            "kind" => {
                refuse(!(x434.is_string()), at435, "not string")?;
                refuse(
                    !(matches!(x434.as_str(), Some("http"))),
                    at435,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x434)), at435, "not integer")?;
                refuse(below(x434, 1), at435, "below 1")?;
                refuse(above(x434, 65535), at435, "above 65535")?;
            }
            "path" => {
                refuse(!(x434.is_string()), at435, "not string")?;
                refuse(
                    chars_above(x434, 2048),
                    at435,
                    "longer than 2048 characters",
                )?;
                refuse(!fits(&RE_8, x434), at435, "does not match ^/")?;
            }
            _ => {
                return at435.fail("unknown field");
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
    for (k436, x437) in v.as_object().into_iter().flatten() {
        let at438 = &At::Key(at, k436);
        match k436.as_str() {
            "next" => {
                refuse(
                    !(x437.is_string() || x437.is_null()),
                    at438,
                    "not string or null",
                )?;
            }
            "artifacts" => {
                refuse(!(x437.is_array()), at438, "not array")?;
                for (i, x439) in x437.as_array().into_iter().flatten().enumerate() {
                    let at440 = &At::Index(at438, i);
                    check_internal_artifact_record(x439, at440)?;
                }
            }
            _ => {
                return at438.fail("unknown field");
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
    for (k441, x442) in v.as_object().into_iter().flatten() {
        let at443 = &At::Key(at, k441);
        match k441.as_str() {
            "artifact_id" => {
                check_artifact_id(x442, at443)?;
            }
            "tenant_id" => {
                check_tenant_id(x442, at443)?;
            }
            "created_by" => {
                refuse(!(x442.is_string()), at443, "not string")?;
            }
            "kind" => {
                check_artifact_kind(x442, at443)?;
            }
            "state" => {
                check_artifact_state(x442, at443)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "compatibility_fingerprint" => {
                refuse(
                    !(x442.is_string() || x442.is_null()),
                    at443,
                    "not string or null",
                )?;
            }
            "cpu_template" => {
                refuse(
                    !(x442.is_string() || x442.is_null()),
                    at443,
                    "not string or null",
                )?;
                refuse(chars_below(x442, 1), at443, "shorter than 1 characters")?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "agent_wire" => {
                let matched = usize::from(check_agent_wire(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                let matched = usize::from(check_boot_fingerprint(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x442) || x442.is_null()),
                    at443,
                    "not integer or null",
                )?;
                refuse(below(x442, 1), at443, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x442) || x442.is_null()),
                    at443,
                    "not integer or null",
                )?;
                refuse(below(x442, 1), at443, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x442) || x442.is_null()),
                    at443,
                    "not integer or null",
                )?;
                refuse(below(x442, 1), at443, "below 1")?;
            }
            "parent_id" => {
                let matched = usize::from(check_artifact_id(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "refcount" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
                refuse(below(x442, 0), at443, "below 0")?;
            }
            "durable_locations" => {
                refuse(!(x442.is_array()), at443, "not array")?;
                refuse(!unique(x442), at443, "items repeat")?;
                for (i, x444) in x442.as_array().into_iter().flatten().enumerate() {
                    let at445 = &At::Index(at443, i);
                    refuse(!(x444.is_string()), at445, "not string")?;
                }
            }
            "held" => {
                check_peer_held(x442, at443)?;
            }
            "toolkit" => {
                check_store_toolkit_body(x442, at443)?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "object_digests" => {
                refuse(!(x442.is_array()), at443, "not array")?;
                refuse(!unique(x442), at443, "items repeat")?;
                for (i, x446) in x442.as_array().into_iter().flatten().enumerate() {
                    let at447 = &At::Index(at443, i);
                    check_origin_object_name(x446, at447)?;
                }
            }
            "grants" => {
                refuse(!(x442.is_array()), at443, "not array")?;
                refuse(items_above(x442, 1024), at443, "more than 1024 items")?;
                refuse(!unique(x442), at443, "items repeat")?;
                for (i, x448) in x442.as_array().into_iter().flatten().enumerate() {
                    let at449 = &At::Index(at443, i);
                    check_tenant_id(x448, at449)?;
                }
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "origin" => {
                let matched = usize::from(check_node_instance_key(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "recovery" => {
                let matched = usize::from(check_recovery_binding(x442, at443).is_ok())
                    + usize::from(x442.is_null());
                refuse(
                    matched != 1,
                    at443,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "ready_revision" => {
                refuse(
                    !(is_integer(x442) || x442.is_null()),
                    at443,
                    "not integer or null",
                )?;
                refuse(below(x442, 1), at443, "below 1")?;
            }
            "deleted_at" => {
                refuse(
                    !(is_integer(x442) || x442.is_null()),
                    at443,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x442)), at443, "not integer")?;
            }
            _ => {
                return at443.fail("unknown field");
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
    for (k450, x451) in v.as_object().into_iter().flatten() {
        let at452 = &At::Key(at, k450);
        match k450.as_str() {
            "code" => {
                check_internal_error_code(x451, at452)?;
            }
            "message" => {
                refuse(!(x451.is_string()), at452, "not string")?;
            }
            "public_detail" => {
                refuse(!(x451.is_string()), at452, "not string")?;
                refuse(chars_above(x451, 512), at452, "longer than 512 characters")?;
            }
            "retryable" => {
                refuse(!(x451.is_boolean()), at452, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x451.is_string()), at452, "not string")?;
                refuse(!fits(&RE_4, x451), at452, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at452.fail("unknown field");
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
                    | "sandbox_not_ready"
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
    for (k453, x454) in v.as_object().into_iter().flatten() {
        let at455 = &At::Key(at, k453);
        match k453.as_str() {
            "slot" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 0), at455, "below 0")?;
            }
            "state" => {
                check_operation_child_state(x454, at455)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x454, at455).is_ok())
                    + usize::from(x454.is_null());
                refuse(
                    matched != 1,
                    at455,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "node_operation_id" => {
                let matched = usize::from(check_operation_id(x454, at455).is_ok())
                    + usize::from(x454.is_null());
                refuse(
                    matched != 1,
                    at455,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "nodes" => {
                refuse(!(x454.is_array()), at455, "not array")?;
                refuse(items_above(x454, 8), at455, "more than 8 items")?;
                for (i, x456) in x454.as_array().into_iter().flatten().enumerate() {
                    let at457 = &At::Index(at455, i);
                    check_node_instance_key(x456, at457)?;
                }
            }
            "labels" => {
                refuse(!(x454.is_object()), at455, "not object")?;
                for (k458, x459) in x454.as_object().into_iter().flatten() {
                    let at460 = &At::Key(at455, k458);
                    refuse(!(x459.is_string()), at460, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x454, at455)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x454, at455)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x454, at455).is_ok())
                    + usize::from(x454.is_null());
                refuse(
                    matched != 1,
                    at455,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "archive_target" => {
                check_archive_target(x454, at455)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x454)), at455, "not integer")?;
                refuse(below(x454, 0), at455, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x454, at455)?;
            }
            _ => {
                return at455.fail("unknown field");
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
    for (k461, x462) in v.as_object().into_iter().flatten() {
        let at463 = &At::Key(at, k461);
        match k461.as_str() {
            "operation_id" => {
                check_operation_id(x462, at463)?;
            }
            "tenant_id" => {
                check_tenant_id(x462, at463)?;
            }
            "idempotency_key" => {
                refuse(!(x462.is_string()), at463, "not string")?;
            }
            "request_digest" => {
                check_manifest_digest(x462, at463)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x462, at463).is_ok())
                    + usize::from(x462.is_null());
                refuse(
                    matched != 1,
                    at463,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x462, at463)?;
            }
            "status" => {
                check_operation_status(x462, at463)?;
            }
            "phase" => {
                check_operation_phase(x462, at463)?;
            }
            "revision" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
                refuse(below(x462, 1), at463, "below 1")?;
            }
            "requested_completion" => {
                check_requested_completion(x462, at463)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x462, at463).is_ok())
                    + usize::from(x462.is_null());
                refuse(
                    matched != 1,
                    at463,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x462, at463).is_ok())
                    + usize::from(x462.is_null());
                refuse(
                    matched != 1,
                    at463,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x462, at463).is_ok())
                    + usize::from(x462.is_null());
                refuse(
                    matched != 1,
                    at463,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x462, at463).is_ok())
                    + usize::from(x462.is_null());
                refuse(
                    matched != 1,
                    at463,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x462.is_array()), at463, "not array")?;
                for (i, x464) in x462.as_array().into_iter().flatten().enumerate() {
                    let at465 = &At::Index(at463, i);
                    check_internal_operation_child(x464, at465)?;
                }
            }
            "result" => {
                refuse(
                    !(x462.is_object() || x462.is_null()),
                    at463,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x462, at463).is_ok())
                    + usize::from(x462.is_null());
                refuse(
                    matched != 1,
                    at463,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "deadline" => {
                refuse(
                    !(is_integer(x462) || x462.is_null()),
                    at463,
                    "not integer or null",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x462)), at463, "not integer")?;
            }
            "template_write" => {
                check_store_template_write(x462, at463)?;
            }
            _ => {
                return at463.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "needed"), at, "missing field needed")?;
    for (k466, x467) in v.as_object().into_iter().flatten() {
        let at468 = &At::Key(at, k466);
        match k466.as_str() {
            "needed" => {
                refuse(!(x467.is_boolean()), at468, "not boolean")?;
            }
            _ => {
                return at468.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_kept_copy_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    for (k469, x470) in v.as_object().into_iter().flatten() {
        let at471 = &At::Key(at, k469);
        match k469.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x470, at471)?;
            }
            "artifact_id" => {
                check_artifact_id(x470, at471)?;
            }
            _ => {
                return at471.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lifecycle_policy(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k472, x473) in v.as_object().into_iter().flatten() {
        let at474 = &At::Key(at, k472);
        match k472.as_str() {
            "ttl_secs" => {
                refuse(
                    !(is_integer(x473) || x473.is_null()),
                    at474,
                    "not integer or null",
                )?;
                refuse(below(x473, 1), at474, "below 1")?;
                refuse(above(x473, 604800), at474, "above 604800")?;
            }
            "on_expiry" => {
                check_expiry_action(x473, at474)?;
            }
            "auto_resume" => {
                refuse(!(x473.is_boolean()), at474, "not boolean")?;
            }
            "expiry_pause_kind" => {
                check_pause_kind(x473, at474)?;
            }
            "idle_timeout_secs" => {
                refuse(!(is_integer(x473)), at474, "not integer")?;
                refuse(below(x473, 0), at474, "below 0")?;
                refuse(above(x473, 604800), at474, "above 604800")?;
            }
            _ => {
                return at474.fail("unknown field");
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
    for (k475, x476) in v.as_object().into_iter().flatten() {
        let at477 = &At::Key(at, k475);
        match k475.as_str() {
            "artifact_id" => {
                check_artifact_id(x476, at477)?;
            }
            "tenant_id" => {
                check_tenant_id(x476, at477)?;
            }
            "objects" => {
                refuse(!(is_integer(x476)), at477, "not integer")?;
                refuse(below(x476, 1), at477, "below 1")?;
            }
            _ => {
                return at477.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_lost_artifact_page(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifacts"), at, "missing field artifacts")?;
    refuse(missing(v, "next"), at, "missing field next")?;
    for (k478, x479) in v.as_object().into_iter().flatten() {
        let at480 = &At::Key(at, k478);
        match k478.as_str() {
            "artifacts" => {
                refuse(!(x479.is_array()), at480, "not array")?;
                for (i, x481) in x479.as_array().into_iter().flatten().enumerate() {
                    let at482 = &At::Index(at480, i);
                    check_lost_artifact(x481, at482)?;
                }
            }
            "next" => {
                let matched = usize::from(check_artifact_id(x479, at480).is_ok())
                    + usize::from(x479.is_null());
                refuse(
                    matched != 1,
                    at480,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at480.fail("unknown field");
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
    for (k483, x484) in v.as_object().into_iter().flatten() {
        let at485 = &At::Key(at, k483);
        match k483.as_str() {
            "mode" => {
                check_mem_resize_mode(x484, at485)?;
            }
            "max_mib" => {
                refuse(!(is_integer(x484)), at485, "not integer")?;
                refuse(below(x484, 1), at485, "below 1")?;
            }
            _ => {
                return at485.fail("unknown field");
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
    for (k486, x487) in v.as_object().into_iter().flatten() {
        let at488 = &At::Key(at, k486);
        match k486.as_str() {
            "document_digest" => {
                check_manifest_digest(x487, at488)?;
            }
            _ => {
                return at488.fail("unknown field");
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
    for (k489, x490) in v.as_object().into_iter().flatten() {
        let at491 = &At::Key(at, k489);
        match k489.as_str() {
            "code" => {
                refuse(!(x490.is_string()), at491, "not string")?;
                refuse(
                    !(matches!(x490.as_str(), Some("migration_failed"))),
                    at491,
                    "not a value of the enumeration",
                )?;
            }
            "reason" => {
                check_migration_reason(x490, at491)?;
            }
            "message" => {
                refuse(!(x490.is_string()), at491, "not string")?;
            }
            "retryable" => {
                refuse(!(x490.is_boolean()), at491, "not boolean")?;
            }
            _ => {
                return at491.fail("unknown field");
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
    for (k492, x493) in v.as_object().into_iter().flatten() {
        let at494 = &At::Key(at, k492);
        match k492.as_str() {
            "caller" => {
                check_node_instance_key(x493, at494)?;
            }
            "reason" => {
                check_migration_reason(x493, at494)?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x493, at494).is_ok())
                    + usize::from(x493.is_null());
                refuse(
                    matched != 1,
                    at494,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x493.is_string()), at494, "not string")?;
                refuse(
                    chars_above(x493, 4096),
                    at494,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at494.fail("unknown field");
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
    for (k495, x496) in v.as_object().into_iter().flatten() {
        let at497 = &At::Key(at, k495);
        match k495.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x496, at497)?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x496, at497).is_ok()) + usize::from(x496.is_null());
                refuse(
                    matched != 1,
                    at497,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x496, at497).is_ok()) + usize::from(x496.is_null());
                refuse(
                    matched != 1,
                    at497,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "on_timeout" => {
                check_handoff_on_timeout(x496, at497)?;
            }
            _ => {
                return at497.fail("unknown field");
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
    for (k498, x499) in v.as_object().into_iter().flatten() {
        let at500 = &At::Key(at, k498);
        match k498.as_str() {
            "source_ms" => {
                let matched = usize::from(check_migration_stop_m1(x499, at500).is_ok())
                    + usize::from(x499.is_null());
                refuse(
                    matched != 1,
                    at500,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "after_commit_ms" => {
                let matched = usize::from(check_migration_stop_m2(x499, at500).is_ok())
                    + usize::from(x499.is_null());
                refuse(
                    matched != 1,
                    at500,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at500.fail("unknown field");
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
    for (k501, x502) in v.as_object().into_iter().flatten() {
        let at503 = &At::Key(at, k501);
        match k501.as_str() {
            "migration_id" => {
                check_operation_id(x502, at503)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x502, at503)?;
            }
            "status" => {
                check_operation_status(x502, at503)?;
            }
            "step" => {
                let matched = usize::from(check_migration_step(x502, at503).is_ok())
                    + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "source_node_id" => {
                let matched =
                    usize::from(check_node_id(x502, at503).is_ok()) + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "target_node_id" => {
                let matched =
                    usize::from(check_node_id(x502, at503).is_ok()) + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "outcome" => {
                let matched = usize::from(check_handoff_outcome(x502, at503).is_ok())
                    + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_migration_error(x502, at503).is_ok())
                    + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stop" => {
                let matched = usize::from(check_migration_stop(x502, at503).is_ok())
                    + usize::from(x502.is_null());
                refuse(
                    matched != 1,
                    at503,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "started_at" => {
                refuse(!(is_integer(x502)), at503, "not integer")?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x502)), at503, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x502)), at503, "not integer")?;
            }
            _ => {
                return at503.fail("unknown field");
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
    for (k504, x505) in v.as_object().into_iter().flatten() {
        let at506 = &At::Key(at, k504);
        match k504.as_str() {
            "run_id" => {
                refuse(!(x505.is_string()), at506, "not string")?;
                refuse(!fits(&RE_4, x505), at506, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                refuse(!(x505.is_string()), at506, "not string")?;
                refuse(!fits(&RE_4, x505), at506, "does not match ^[0-9a-f]{32}$")?;
            }
            "desired_revision" => {
                refuse(!(is_integer(x505)), at506, "not integer")?;
                refuse(below(x505, 1), at506, "below 1")?;
            }
            "prepared_revision" => {
                refuse(!(is_integer(x505)), at506, "not integer")?;
                refuse(below(x505, 1), at506, "below 1")?;
            }
            "active_revision" => {
                refuse(!(is_integer(x505)), at506, "not integer")?;
                refuse(below(x505, 1), at506, "below 1")?;
            }
            "last_applied_revision" => {
                refuse(!(is_integer(x505)), at506, "not integer")?;
                refuse(below(x505, 1), at506, "below 1")?;
            }
            "recorded_revision" => {
                refuse(!(is_integer(x505)), at506, "not integer")?;
                refuse(below(x505, 1), at506, "below 1")?;
            }
            "phase" => {
                check_network_binding_phase(x505, at506)?;
            }
            "active_digest" => {
                check_manifest_digest(x505, at506)?;
            }
            "observed_at_ms" => {
                refuse(!(is_integer(x505)), at506, "not integer")?;
            }
            "failure" => {
                refuse(!(x505.is_string()), at506, "not string")?;
                refuse(
                    chars_above(x505, 4096),
                    at506,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at506.fail("unknown field");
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
    for (k507, x508) in v.as_object().into_iter().flatten() {
        let at509 = &At::Key(at, k507);
        match k507.as_str() {
            "egress_connect_v4" => {
                refuse(!(x508.is_boolean()), at509, "not boolean")?;
            }
            "egress_connect_v6" => {
                refuse(!(x508.is_boolean()), at509, "not boolean")?;
            }
            "nat64" => {
                refuse(!(x508.is_boolean()), at509, "not boolean")?;
            }
            "native_guest_families" => {
                refuse(!(x508.is_array()), at509, "not array")?;
                refuse(!unique(x508), at509, "items repeat")?;
                for (i, x510) in x508.as_array().into_iter().flatten().enumerate() {
                    let at511 = &At::Index(at509, i);
                    refuse(!(x510.is_string()), at511, "not string")?;
                    refuse(
                        !(matches!(x510.as_str(), Some("ipv4" | "ipv6"))),
                        at511,
                        "not a value of the enumeration",
                    )?;
                }
            }
            "dns" => {
                refuse(!(x508.is_boolean()), at509, "not boolean")?;
            }
            "mtu" => {
                refuse(!(is_integer(x508)), at509, "not integer")?;
                refuse(below(x508, 576), at509, "below 576")?;
                refuse(above(x508, 65535), at509, "above 65535")?;
            }
            "probe_generation" => {
                refuse(!(is_integer(x508)), at509, "not integer")?;
                refuse(below(x508, 1), at509, "below 1")?;
            }
            "observed_at" => {
                refuse(!(is_integer(x508)), at509, "not integer")?;
            }
            "valid_until" => {
                refuse(!(is_integer(x508)), at509, "not integer")?;
            }
            _ => {
                return at509.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "servers"), at, "missing field servers")?;
    for (k512, x513) in v.as_object().into_iter().flatten() {
        let at514 = &At::Key(at, k512);
        match k512.as_str() {
            "servers" => {
                refuse(!(x513.is_array()), at514, "not array")?;
                refuse(items_below(x513, 1), at514, "fewer than 1 items")?;
                refuse(items_above(x513, 3), at514, "more than 3 items")?;
                refuse(!unique(x513), at514, "items repeat")?;
                for (i, x515) in x513.as_array().into_iter().flatten().enumerate() {
                    let at516 = &At::Index(at514, i);
                    check_network_dns_server(x515, at516)?;
                }
            }
            _ => {
                return at514.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_dns_server(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "address"), at, "missing field address")?;
    for (k517, x518) in v.as_object().into_iter().flatten() {
        let at519 = &At::Key(at, k517);
        match k517.as_str() {
            "address" => {
                refuse(!(x518.is_string()), at519, "not string")?;
                refuse(chars_below(x518, 2), at519, "shorter than 2 characters")?;
                refuse(chars_above(x518, 45), at519, "longer than 45 characters")?;
            }
            "port" => {
                refuse(!(is_integer(x518)), at519, "not integer")?;
                refuse(below(x518, 1), at519, "below 1")?;
                refuse(above(x518, 65535), at519, "above 65535")?;
            }
            _ => {
                return at519.fail("unknown field");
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
    for (k520, x521) in v.as_object().into_iter().flatten() {
        let at522 = &At::Key(at, k520);
        match k520.as_str() {
            "egress_mode" => {
                check_egress_mode(x521, at522)?;
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x521)), at522, "not integer")?;
                refuse(below(x521, 1), at522, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x521, at522)?;
            }
            "policy" => {
                check_network_policy_selection(x521, at522)?;
            }
            "dns" => {
                check_network_dns(x521, at522)?;
            }
            _ => {
                return at522.fail("unknown field");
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
    for (k523, x524) in v.as_object().into_iter().flatten() {
        let at525 = &At::Key(at, k523);
        match k523.as_str() {
            "mode" => {
                check_network_policy_allow_mode(x524, at525)?;
            }
            "rules" => {
                refuse(!(x524.is_array()), at525, "not array")?;
                refuse(items_below(x524, 1), at525, "fewer than 1 items")?;
                refuse(items_above(x524, 1024), at525, "more than 1024 items")?;
                for (i, x526) in x524.as_array().into_iter().flatten().enumerate() {
                    let at527 = &At::Index(at525, i);
                    check_network_policy_rule(x526, at527)?;
                }
            }
            _ => {
                return at525.fail("unknown field");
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
    for (k528, x529) in v.as_object().into_iter().flatten() {
        let at530 = &At::Key(at, k528);
        match k528.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x529)), at530, "not integer")?;
                refuse(below(x529, 0), at530, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x529, at530)?;
            }
            "restrictions" => {
                refuse(!(x529.is_array()), at530, "not array")?;
                refuse(items_above(x529, 16), at530, "more than 16 items")?;
                refuse(!unique(x529), at530, "items repeat")?;
                for (i, x531) in x529.as_array().into_iter().flatten().enumerate() {
                    let at532 = &At::Index(at530, i);
                    check_network_policy_pin(x531, at532)?;
                }
            }
            "grants" => {
                refuse(!(x529.is_array()), at530, "not array")?;
                refuse(items_above(x529, 16), at530, "more than 16 items")?;
                refuse(!unique(x529), at530, "items repeat")?;
                for (i, x533) in x529.as_array().into_iter().flatten().enumerate() {
                    let at534 = &At::Index(at530, i);
                    check_network_policy_pin(x533, at534)?;
                }
            }
            "inline_digest" => {
                refuse(!(x529.is_string()), at530, "not string")?;
                refuse(
                    !fits(&RE_3, x529),
                    at530,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at530.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_content_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    for (k535, x536) in v.as_object().into_iter().flatten() {
        let at537 = &At::Key(at, k535);
        match k535.as_str() {
            "tenant_id" => {
                check_tenant_id(x536, at537)?;
            }
            "digest" => {
                check_manifest_digest(x536, at537)?;
            }
            _ => {
                return at537.fail("unknown field");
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
    for (k538, x539) in v.as_object().into_iter().flatten() {
        let at540 = &At::Key(at, k538);
        match k538.as_str() {
            "tenant_id" => {
                check_tenant_id(x539, at540)?;
            }
            "epoch" => {
                refuse(!(x539.is_string()), at540, "not string")?;
                refuse(!fits(&RE_4, x539), at540, "does not match ^[0-9a-f]{32}$")?;
            }
            "mode" => {
                check_network_policy_sync_mode(x539, at540)?;
            }
            "after" => {
                refuse(!(is_integer(x539)), at540, "not integer")?;
                refuse(below(x539, 0), at540, "below 0")?;
            }
            "watermark" => {
                refuse(!(is_integer(x539)), at540, "not integer")?;
                refuse(below(x539, 0), at540, "below 0")?;
            }
            _ => {
                return at540.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_document(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "allow"), at, "missing field allow")?;
    refuse(missing(v, "deny"), at, "missing field deny")?;
    for (k541, x542) in v.as_object().into_iter().flatten() {
        let at543 = &At::Key(at, k541);
        match k541.as_str() {
            "allow" => {
                check_network_policy_allow(x542, at543)?;
            }
            "deny" => {
                refuse(!(x542.is_array()), at543, "not array")?;
                refuse(items_above(x542, 1024), at543, "more than 1024 items")?;
                for (i, x544) in x542.as_array().into_iter().flatten().enumerate() {
                    let at545 = &At::Index(at543, i);
                    check_network_policy_rule(x544, at545)?;
                }
            }
            "audit" => {
                check_network_policy_audit(x542, at543)?;
            }
            _ => {
                return at543.fail("unknown field");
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
    for (k546, x547) in v.as_object().into_iter().flatten() {
        let at548 = &At::Key(at, k546);
        match k546.as_str() {
            "tenant_id" => {
                check_tenant_id(x547, at548)?;
            }
            "reference" => {
                check_network_policy_reference(x547, at548)?;
            }
            "content_digest" => {
                refuse(!(x547.is_string()), at548, "not string")?;
                refuse(
                    !fits(&RE_3, x547),
                    at548,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "state" => {
                check_network_policy_version_state(x547, at548)?;
            }
            "revision" => {
                refuse(!(is_integer(x547)), at548, "not integer")?;
                refuse(below(x547, 1), at548, "below 1")?;
            }
            "catalog_epoch" => {
                refuse(!(x547.is_string()), at548, "not string")?;
                refuse(!fits(&RE_4, x547), at548, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at548.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_missing(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reference"), at, "missing field reference")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k549, x550) in v.as_object().into_iter().flatten() {
        let at551 = &At::Key(at, k549);
        match k549.as_str() {
            "reference" => {
                check_network_policy_reference(x550, at551)?;
            }
            "reason" => {
                check_network_policy_missing_reason(x550, at551)?;
            }
            _ => {
                return at551.fail("unknown field");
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
    for (k552, x553) in v.as_object().into_iter().flatten() {
        let at554 = &At::Key(at, k552);
        match k552.as_str() {
            "reference" => {
                check_network_policy_reference(x553, at554)?;
            }
            "content_digest" => {
                refuse(!(x553.is_string()), at554, "not string")?;
                refuse(
                    !fits(&RE_3, x553),
                    at554,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            _ => {
                return at554.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_port_range(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "first"), at, "missing field first")?;
    refuse(missing(v, "last"), at, "missing field last")?;
    for (k555, x556) in v.as_object().into_iter().flatten() {
        let at557 = &At::Key(at, k555);
        match k555.as_str() {
            "first" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 1), at557, "below 1")?;
                refuse(above(x556, 65535), at557, "above 65535")?;
            }
            "last" => {
                refuse(!(is_integer(x556)), at557, "not integer")?;
                refuse(below(x556, 1), at557, "below 1")?;
                refuse(above(x556, 65535), at557, "above 65535")?;
            }
            _ => {
                return at557.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_record(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "metadata"), at, "missing field metadata")?;
    refuse(missing(v, "document"), at, "missing field document")?;
    for (k558, x559) in v.as_object().into_iter().flatten() {
        let at560 = &At::Key(at, k558);
        match k558.as_str() {
            "metadata" => {
                check_network_policy_metadata(x559, at560)?;
            }
            "document" => {
                check_network_policy_document(x559, at560)?;
            }
            _ => {
                return at560.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_reference(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "policy_id"), at, "missing field policy_id")?;
    refuse(missing(v, "version"), at, "missing field version")?;
    for (k561, x562) in v.as_object().into_iter().flatten() {
        let at563 = &At::Key(at, k561);
        match k561.as_str() {
            "policy_id" => {
                check_network_policy_id(x562, at563)?;
            }
            "version" => {
                check_network_policy_version(x562, at563)?;
            }
            _ => {
                return at563.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_rule(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "transport"), at, "missing field transport")?;
    for (k564, x565) in v.as_object().into_iter().flatten() {
        let at566 = &At::Key(at, k564);
        match k564.as_str() {
            "domains" => {
                refuse(!(x565.is_array()), at566, "not array")?;
                refuse(items_below(x565, 1), at566, "fewer than 1 items")?;
                refuse(items_above(x565, 16384), at566, "more than 16384 items")?;
                for (i, x567) in x565.as_array().into_iter().flatten().enumerate() {
                    let at568 = &At::Index(at566, i);
                    refuse(!(x567.is_string()), at568, "not string")?;
                    refuse(chars_below(x567, 1), at568, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x567, 1024),
                        at568,
                        "longer than 1024 characters",
                    )?;
                }
            }
            "cidrs" => {
                refuse(!(x565.is_array()), at566, "not array")?;
                refuse(items_below(x565, 1), at566, "fewer than 1 items")?;
                refuse(items_above(x565, 16384), at566, "more than 16384 items")?;
                for (i, x569) in x565.as_array().into_iter().flatten().enumerate() {
                    let at570 = &At::Index(at566, i);
                    refuse(!(x569.is_string()), at570, "not string")?;
                    refuse(chars_below(x569, 1), at570, "shorter than 1 characters")?;
                    refuse(chars_above(x569, 64), at570, "longer than 64 characters")?;
                }
            }
            "transport" => {
                check_network_policy_transport(x565, at566)?;
            }
            "ports" => {
                refuse(!(x565.is_array()), at566, "not array")?;
                refuse(items_below(x565, 1), at566, "fewer than 1 items")?;
                refuse(items_above(x565, 1024), at566, "more than 1024 items")?;
                for (i, x571) in x565.as_array().into_iter().flatten().enumerate() {
                    let at572 = &At::Index(at566, i);
                    check_network_policy_port_range(x571, at572)?;
                }
            }
            _ => {
                return at566.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_network_policy_selection(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "restrictions"), at, "missing field restrictions")?;
    for (k573, x574) in v.as_object().into_iter().flatten() {
        let at575 = &At::Key(at, k573);
        match k573.as_str() {
            "restrictions" => {
                refuse(!(x574.is_array()), at575, "not array")?;
                refuse(items_above(x574, 16), at575, "more than 16 items")?;
                refuse(!unique(x574), at575, "items repeat")?;
                for (i, x576) in x574.as_array().into_iter().flatten().enumerate() {
                    let at577 = &At::Index(at575, i);
                    check_network_policy_reference(x576, at577)?;
                }
            }
            "grants" => {
                refuse(!(x574.is_array()), at575, "not array")?;
                refuse(items_above(x574, 16), at575, "more than 16 items")?;
                refuse(!unique(x574), at575, "items repeat")?;
                for (i, x578) in x574.as_array().into_iter().flatten().enumerate() {
                    let at579 = &At::Index(at575, i);
                    check_network_policy_reference(x578, at579)?;
                }
            }
            "inline" => {
                check_network_policy_document(x574, at575)?;
            }
            _ => {
                return at575.fail("unknown field");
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
    for (k580, x581) in v.as_object().into_iter().flatten() {
        let at582 = &At::Key(at, k580);
        match k580.as_str() {
            "tenant_id" => {
                check_tenant_id(x581, at582)?;
            }
            "cursor" => {
                check_network_policy_cursor(x581, at582)?;
            }
            "limit" => {
                refuse(!(is_integer(x581)), at582, "not integer")?;
                refuse(below(x581, 1), at582, "below 1")?;
                refuse(above(x581, 128), at582, "above 128")?;
            }
            "required" => {
                refuse(!(x581.is_array()), at582, "not array")?;
                refuse(items_above(x581, 16), at582, "more than 16 items")?;
                for (i, x583) in x581.as_array().into_iter().flatten().enumerate() {
                    let at584 = &At::Index(at582, i);
                    check_network_policy_reference(x583, at584)?;
                }
            }
            _ => {
                return at582.fail("unknown field");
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
    for (k585, x586) in v.as_object().into_iter().flatten() {
        let at587 = &At::Key(at, k585);
        match k585.as_str() {
            "cursor" => {
                check_network_policy_cursor(x586, at587)?;
            }
            "has_more" => {
                refuse(!(x586.is_boolean()), at587, "not boolean")?;
            }
            "reset" => {
                refuse(!(x586.is_boolean()), at587, "not boolean")?;
            }
            "changes" => {
                refuse(!(x586.is_array()), at587, "not array")?;
                refuse(items_above(x586, 128), at587, "more than 128 items")?;
                for (i, x588) in x586.as_array().into_iter().flatten().enumerate() {
                    let at589 = &At::Index(at587, i);
                    check_network_policy_metadata(x588, at589)?;
                }
            }
            "required" => {
                refuse(!(x586.is_array()), at587, "not array")?;
                refuse(items_above(x586, 16), at587, "more than 16 items")?;
                for (i, x590) in x586.as_array().into_iter().flatten().enumerate() {
                    let at591 = &At::Index(at587, i);
                    check_network_policy_record(x590, at591)?;
                }
            }
            "missing" => {
                refuse(!(x586.is_array()), at587, "not array")?;
                refuse(items_above(x586, 16), at587, "more than 16 items")?;
                for (i, x592) in x586.as_array().into_iter().flatten().enumerate() {
                    let at593 = &At::Index(at587, i);
                    check_network_policy_missing(x592, at593)?;
                }
            }
            _ => {
                return at587.fail("unknown field");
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
    for (k594, x595) in v.as_object().into_iter().flatten() {
        let at596 = &At::Key(at, k594);
        match k594.as_str() {
            "instance" => {
                check_node_instance_key(x595, at596)?;
            }
            "probe" => {
                check_node_probe(x595, at596)?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x595)), at596, "not integer")?;
            }
            "cell_id" => {
                refuse(!(x595.is_string()), at596, "not string")?;
            }
            "reap_fence" => {
                refuse(!(is_integer(x595)), at596, "not integer")?;
                refuse(below(x595, 1), at596, "below 1")?;
            }
            _ => {
                return at596.fail("unknown field");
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
    for (k597, x598) in v.as_object().into_iter().flatten() {
        let at599 = &At::Key(at, k597);
        match k597.as_str() {
            "migration_id" => {
                check_operation_id(x598, at599)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x598, at599)?;
            }
            "tenancy" => {
                check_tenancy(x598, at599)?;
            }
            "held" => {
                check_held_artifact_descriptor(x598, at599)?;
            }
            "deadline_at" => {
                refuse(!(is_integer(x598)), at599, "not integer")?;
                refuse(below(x598, 0), at599, "below 0")?;
            }
            _ => {
                return at599.fail("unknown field");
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
    for (k600, x601) in v.as_object().into_iter().flatten() {
        let at602 = &At::Key(at, k600);
        match k600.as_str() {
            "artifact_id" => {
                check_artifact_id(x601, at602)?;
            }
            "already_held" => {
                refuse(!(x601.is_boolean()), at602, "not boolean")?;
            }
            "objects" => {
                refuse(!(is_integer(x601)), at602, "not integer")?;
                refuse(below(x601, 0), at602, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x601)), at602, "not integer")?;
                refuse(below(x601, 0), at602, "below 0")?;
            }
            _ => {
                return at602.fail("unknown field");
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
    for (k603, x604) in v.as_object().into_iter().flatten() {
        let at605 = &At::Key(at, k603);
        match k603.as_str() {
            "migration_id" => {
                check_operation_id(x604, at605)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x604, at605)?;
            }
            "memory_chain" => {
                check_blob_digest(x604, at605)?;
            }
            "holders" => {
                refuse(!(x604.is_array()), at605, "not array")?;
                refuse(items_below(x604, 1), at605, "fewer than 1 items")?;
                refuse(items_above(x604, 16), at605, "more than 16 items")?;
                for (i, x606) in x604.as_array().into_iter().flatten().enumerate() {
                    let at607 = &At::Index(at605, i);
                    check_peer_holder(x606, at607)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x604)), at605, "not integer")?;
                refuse(below(x604, 0), at605, "below 0")?;
            }
            "rootfs_chain" => {
                check_blob_digest(x604, at605)?;
            }
            "rootfs_base" => {
                check_rootfs_chain_base(x604, at605)?;
            }
            "rootfs_drive" => {
                refuse(!(is_integer(x604)), at605, "not integer")?;
                refuse(below(x604, 0), at605, "below 0")?;
            }
            _ => {
                return at605.fail("unknown field");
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
    for (k608, x609) in v.as_object().into_iter().flatten() {
        let at610 = &At::Key(at, k608);
        match k608.as_str() {
            "objects" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 0), at610, "below 0")?;
            }
            "bytes" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 0), at610, "below 0")?;
            }
            "fetched_bytes" => {
                refuse(!(is_integer(x609)), at610, "not integer")?;
                refuse(below(x609, 0), at610, "below 0")?;
            }
            _ => {
                return at610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    for (k611, x612) in v.as_object().into_iter().flatten() {
        let at613 = &At::Key(at, k611);
        match k611.as_str() {
            "tenant_id" => {
                check_tenant_id(x612, at613)?;
            }
            _ => {
                return at613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_artifact_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "dropped"), at, "missing field dropped")?;
    for (k614, x615) in v.as_object().into_iter().flatten() {
        let at616 = &At::Key(at, k614);
        match k614.as_str() {
            "artifact_id" => {
                check_artifact_id(x615, at616)?;
            }
            "dropped" => {
                refuse(!(x615.is_boolean()), at616, "not boolean")?;
            }
            _ => {
                return at616.fail("unknown field");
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
    for (k617, x618) in v.as_object().into_iter().flatten() {
        let at619 = &At::Key(at, k617);
        match k617.as_str() {
            "kind" => {
                refuse(!(x618.is_string()), at619, "not string")?;
                refuse(
                    !(matches!(x618.as_str(), Some("boot_configured"))),
                    at619,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x618.is_string()), at619, "not string")?;
                refuse(chars_below(x618, 1), at619, "shorter than 1 characters")?;
                refuse(chars_above(x618, 256), at619, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x618, at619)?;
            }
            "mounts" => {
                refuse(!(x618.is_array()), at619, "not array")?;
                refuse(items_above(x618, 64), at619, "more than 64 items")?;
                for (i, x620) in x618.as_array().into_iter().flatten().enumerate() {
                    let at621 = &At::Index(at619, i);
                    check_node_mount_declaration(x620, at621)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x618, at619)?;
            }
            "toolkit_mounts" => {
                refuse(!(x618.is_array()), at619, "not array")?;
                refuse(items_above(x618, 8), at619, "more than 8 items")?;
                for (i, x622) in x618.as_array().into_iter().flatten().enumerate() {
                    let at623 = &At::Index(at619, i);
                    check_node_toolkit_mount(x622, at623)?;
                }
            }
            "export_path" => {
                refuse(!(x618.is_string()), at619, "not string")?;
                refuse(chars_below(x618, 2), at619, "shorter than 2 characters")?;
                refuse(
                    chars_above(x618, 4096),
                    at619,
                    "longer than 4096 characters",
                )?;
            }
            "disk_versions" => {
                check_node_disk_versions(x618, at619)?;
            }
            "warm" => {
                check_node_warm_spec(x618, at619)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x618)), at619, "not integer")?;
                refuse(below(x618, 1), at619, "below 1")?;
                refuse(above(x618, 32), at619, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x618, at619)?;
            }
            _ => {
                return at619.fail("unknown field");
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
    for (k624, x625) in v.as_object().into_iter().flatten() {
        let at626 = &At::Key(at, k624);
        match k624.as_str() {
            "agent_start_uptime_us" => {
                refuse(!(is_integer(x625)), at626, "not integer")?;
                refuse(below(x625, 0), at626, "below 0")?;
            }
            "ready_uptime_us" => {
                refuse(!(is_integer(x625)), at626, "not integer")?;
                refuse(below(x625, 0), at626, "below 0")?;
            }
            _ => {
                return at626.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_boot_registered(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "registered"), at, "missing field registered")?;
    for (k627, x628) in v.as_object().into_iter().flatten() {
        let at629 = &At::Key(at, k627);
        match k627.as_str() {
            "kind" => {
                refuse(!(x628.is_string()), at629, "not string")?;
                refuse(
                    !(matches!(x628.as_str(), Some("boot_registered"))),
                    at629,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x628, at629)?;
            }
            "application" => {
                check_template_start(x628, at629)?;
            }
            "mounts" => {
                refuse(!(x628.is_array()), at629, "not array")?;
                refuse(items_above(x628, 64), at629, "more than 64 items")?;
                for (i, x630) in x628.as_array().into_iter().flatten().enumerate() {
                    let at631 = &At::Index(at629, i);
                    check_node_mount_declaration(x630, at631)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x628, at629)?;
            }
            "toolkit_mounts" => {
                refuse(!(x628.is_array()), at629, "not array")?;
                refuse(items_above(x628, 8), at629, "more than 8 items")?;
                for (i, x632) in x628.as_array().into_iter().flatten().enumerate() {
                    let at633 = &At::Index(at629, i);
                    check_node_toolkit_mount(x632, at633)?;
                }
            }
            "export_path" => {
                refuse(!(x628.is_string()), at629, "not string")?;
                refuse(chars_below(x628, 2), at629, "shorter than 2 characters")?;
                refuse(
                    chars_above(x628, 4096),
                    at629,
                    "longer than 4096 characters",
                )?;
            }
            "disk_versions" => {
                check_node_disk_versions(x628, at629)?;
            }
            "warm" => {
                check_node_warm_spec(x628, at629)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x628)), at629, "not integer")?;
                refuse(below(x628, 1), at629, "below 1")?;
                refuse(above(x628, 32), at629, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x628, at629)?;
            }
            _ => {
                return at629.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_cancel_create_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k634, x635) in v.as_object().into_iter().flatten() {
        let at636 = &At::Key(at, k634);
        match k634.as_str() {
            "outcome" => {
                check_node_cancel_create_outcome(x635, at636)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x635, at636).is_ok())
                    + usize::from(x635.is_null());
                refuse(
                    matched != 1,
                    at636,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at636.fail("unknown field");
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
    for (k637, x638) in v.as_object().into_iter().flatten() {
        let at639 = &At::Key(at, k637);
        match k637.as_str() {
            "instance_uid" => {
                refuse(!(x638.is_string()), at639, "not string")?;
                refuse(!fits(&RE_4, x638), at639, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at639.fail("unknown field");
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
    for (k640, x641) in v.as_object().into_iter().flatten() {
        let at642 = &At::Key(at, k640);
        match k640.as_str() {
            "snapshot" => {
                check_node_checkpoint_snapshot_state(x641, at642)?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "parent" => {
                check_node_checkpoint_parent_state(x641, at642)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x641, at642).is_ok())
                    + usize::from(x641.is_null());
                refuse(
                    matched != 1,
                    at642,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                check_internal_error(x641, at642)?;
            }
            _ => {
                return at642.fail("unknown field");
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
    for (k643, x644) in v.as_object().into_iter().flatten() {
        let at645 = &At::Key(at, k643);
        match k643.as_str() {
            "restore_format" => {
                check_restore_format(x644, at645)?;
            }
            "cpu_template" => {
                refuse(!(x644.is_string()), at645, "not string")?;
                refuse(chars_below(x644, 1), at645, "shorter than 1 characters")?;
            }
            _ => {
                return at645.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mode"), at, "missing field mode")?;
    refuse(missing(v, "candidates"), at, "missing field candidates")?;
    for (k646, x647) in v.as_object().into_iter().flatten() {
        let at648 = &At::Key(at, k646);
        match k646.as_str() {
            "mode" => {
                check_condemnation_mode(x647, at648)?;
            }
            "candidates" => {
                refuse(!(x647.is_array()), at648, "not array")?;
                refuse(items_above(x647, 50000), at648, "more than 50000 items")?;
                for (i, x649) in x647.as_array().into_iter().flatten().enumerate() {
                    let at650 = &At::Index(at648, i);
                    check_condemned_object(x649, at650)?;
                }
            }
            _ => {
                return at648.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_condemnation_ack(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "claimed"), at, "missing field claimed")?;
    for (k651, x652) in v.as_object().into_iter().flatten() {
        let at653 = &At::Key(at, k651);
        match k651.as_str() {
            "instance" => {
                check_node_instance_key(x652, at653)?;
            }
            "claimed" => {
                refuse(!(x652.is_array()), at653, "not array")?;
                refuse(!unique(x652), at653, "items repeat")?;
                for (i, x654) in x652.as_array().into_iter().flatten().enumerate() {
                    let at655 = &At::Index(at653, i);
                    check_origin_object_key(x654, at655)?;
                }
            }
            _ => {
                return at653.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instance"), at, "missing field instance")?;
    refuse(missing(v, "observed_at"), at, "missing field observed_at")?;
    for (k656, x657) in v.as_object().into_iter().flatten() {
        let at658 = &At::Key(at, k656);
        match k656.as_str() {
            "instance" => {
                check_node_instance_key(x657, at658)?;
            }
            "observed_at" => {
                refuse(!(is_integer(x657)), at658, "not integer")?;
            }
            _ => {
                return at658.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "instances"), at, "missing field instances")?;
    for (k659, x660) in v.as_object().into_iter().flatten() {
        let at661 = &At::Key(at, k659);
        match k659.as_str() {
            "instances" => {
                refuse(!(x660.is_array()), at661, "not array")?;
                refuse(items_above(x660, 1024), at661, "more than 1024 items")?;
                for (i, x662) in x660.as_array().into_iter().flatten().enumerate() {
                    let at663 = &At::Index(at661, i);
                    check_node_instance_key(x662, at663)?;
                }
            }
            _ => {
                return at661.fail("unknown field");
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
    for (k664, x665) in v.as_object().into_iter().flatten() {
        let at666 = &At::Key(at, k664);
        match k664.as_str() {
            "instance" => {
                check_node_instance_key(x665, at666)?;
            }
            "admitted" => {
                refuse(!(x665.is_boolean()), at666, "not boolean")?;
            }
            "last_contact_at" => {
                refuse(!(is_integer(x665)), at666, "not integer")?;
            }
            _ => {
                return at666.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contact_states(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "contacts"), at, "missing field contacts")?;
    for (k667, x668) in v.as_object().into_iter().flatten() {
        let at669 = &At::Key(at, k667);
        match k667.as_str() {
            "contacts" => {
                refuse(!(x668.is_array()), at669, "not array")?;
                for (i, x670) in x668.as_array().into_iter().flatten().enumerate() {
                    let at671 = &At::Index(at669, i);
                    check_node_contact_state(x670, at671)?;
                }
            }
            _ => {
                return at669.fail("unknown field");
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
    for (k672, x673) in v.as_object().into_iter().flatten() {
        let at674 = &At::Key(at, k672);
        match k672.as_str() {
            "cell_id" => {
                refuse(!(x673.is_string()), at674, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x673)), at674, "not integer")?;
                refuse(below(x673, 1), at674, "below 1")?;
            }
            "contacts" => {
                refuse(!(x673.is_array()), at674, "not array")?;
                refuse(items_above(x673, 1024), at674, "more than 1024 items")?;
                for (i, x675) in x673.as_array().into_iter().flatten().enumerate() {
                    let at676 = &At::Index(at674, i);
                    check_node_contact(x675, at676)?;
                }
            }
            _ => {
                return at674.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_contacts_recorded(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "not_admitted"), at, "missing field not_admitted")?;
    for (k677, x678) in v.as_object().into_iter().flatten() {
        let at679 = &At::Key(at, k677);
        match k677.as_str() {
            "not_admitted" => {
                refuse(!(x678.is_array()), at679, "not array")?;
                for (i, x680) in x678.as_array().into_iter().flatten().enumerate() {
                    let at681 = &At::Index(at679, i);
                    check_node_instance_key(x680, at681)?;
                }
            }
            _ => {
                return at679.fail("unknown field");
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
    for (k682, x683) in v.as_object().into_iter().flatten() {
        let at684 = &At::Key(at, k682);
        match k682.as_str() {
            "vendor" => {
                refuse(!(x683.is_string()), at684, "not string")?;
            }
            "family" => {
                refuse(!(x683.is_string()), at684, "not string")?;
            }
            "model" => {
                refuse(!(x683.is_string()), at684, "not string")?;
            }
            "meltdown" => {
                refuse(!(x683.is_string()), at684, "not string")?;
                refuse(chars_below(x683, 1), at684, "shorter than 1 characters")?;
            }
            "current_template" => {
                refuse(!(x683.is_string()), at684, "not string")?;
                refuse(chars_below(x683, 1), at684, "shorter than 1 characters")?;
            }
            "qualified_templates" => {
                refuse(!(x683.is_array()), at684, "not array")?;
                refuse(items_above(x683, 32), at684, "more than 32 items")?;
                refuse(!unique(x683), at684, "items repeat")?;
                for (i, x685) in x683.as_array().into_iter().flatten().enumerate() {
                    let at686 = &At::Index(at684, i);
                    refuse(!(x685.is_string()), at686, "not string")?;
                    refuse(chars_below(x685, 1), at686, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at684.fail("unknown field");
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
    for (k687, x688) in v.as_object().into_iter().flatten() {
        let at689 = &At::Key(at, k687);
        match k687.as_str() {
            "request_id" => {
                refuse(!(x688.is_string()), at689, "not string")?;
                refuse(!fits(&RE_4, x688), at689, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x688, at689)?;
            }
            "resources" => {
                check_resource_request(x688, at689)?;
            }
            "workload" => {
                check_node_workload(x688, at689)?;
            }
            "not_after" => {
                refuse(!(is_integer(x688)), at689, "not integer")?;
                refuse(below(x688, 0), at689, "below 0")?;
            }
            _ => {
                return at689.fail("unknown field");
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
    for (k690, x691) in v.as_object().into_iter().flatten() {
        let at692 = &At::Key(at, k690);
        match k690.as_str() {
            "outcome" => {
                check_node_create_outcome(x691, at692)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x691, at692).is_ok())
                    + usize::from(x691.is_null());
                refuse(
                    matched != 1,
                    at692,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x691, at692).is_ok())
                    + usize::from(x691.is_null());
                refuse(
                    matched != 1,
                    at692,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot" => {
                let matched = usize::from(check_node_boot_marks(x691, at692).is_ok())
                    + usize::from(x691.is_null());
                refuse(
                    matched != 1,
                    at692,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "timing" => {
                let matched = usize::from(check_node_create_timing(x691, at692).is_ok())
                    + usize::from(x691.is_null());
                refuse(
                    matched != 1,
                    at692,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "served_from" => {
                let matched = usize::from(check_served_from(x691, at692).is_ok())
                    + usize::from(x691.is_null());
                refuse(
                    matched != 1,
                    at692,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at692.fail("unknown field");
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
    for (k693, x694) in v.as_object().into_iter().flatten() {
        let at695 = &At::Key(at, k693);
        match k693.as_str() {
            "preflight_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "creating_commit_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "validate_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "vm_start_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "agent_connect_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "agent_handshake_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "fs_device_wait_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "fs_mount_probe_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "agent_ready_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "running_commit_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            "total_us" => {
                refuse(!(is_integer(x694)), at695, "not integer")?;
                refuse(below(x694, 0), at695, "below 0")?;
            }
            _ => {
                return at695.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_discard_run_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k696, x697) in v.as_object().into_iter().flatten() {
        let at698 = &At::Key(at, k696);
        match k696.as_str() {
            "outcome" => {
                check_node_discard_run_outcome(x697, at698)?;
            }
            _ => {
                return at698.fail("unknown field");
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
    for (k699, x700) in v.as_object().into_iter().flatten() {
        let at701 = &At::Key(at, k699);
        match k699.as_str() {
            "instance_uid" => {
                refuse(!(x700.is_string()), at701, "not string")?;
                refuse(!fits(&RE_4, x700), at701, "does not match ^[0-9a-f]{32}$")?;
            }
            "tenancy" => {
                check_tenancy(x700, at701)?;
            }
            "execution_id" => {
                check_execution_id(x700, at701)?;
            }
            _ => {
                return at701.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_amend_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "amend"), at, "missing field amend")?;
    for (k702, x703) in v.as_object().into_iter().flatten() {
        let at704 = &At::Key(at, k702);
        match k702.as_str() {
            "mutation" => {
                check_node_mutation_request(x703, at704)?;
            }
            "amend" => {
                check_disk_version_amend(x703, at704)?;
            }
            _ => {
                return at704.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_delete_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k705, x706) in v.as_object().into_iter().flatten() {
        let at707 = &At::Key(at, k705);
        match k705.as_str() {
            "mutation" => {
                check_node_mutation_request(x706, at707)?;
            }
            _ => {
                return at707.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_rules_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "rules"), at, "missing field rules")?;
    for (k708, x709) in v.as_object().into_iter().flatten() {
        let at710 = &At::Key(at, k708);
        match k708.as_str() {
            "mutation" => {
                check_node_mutation_request(x709, at710)?;
            }
            "rules" => {
                check_disk_version_rules(x709, at710)?;
            }
            "bound_bytes" => {
                refuse(!(is_integer(x709)), at710, "not integer")?;
                refuse(below(x709, 0), at710, "below 0")?;
            }
            _ => {
                return at710.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_version_take_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "take"), at, "missing field take")?;
    for (k711, x712) in v.as_object().into_iter().flatten() {
        let at713 = &At::Key(at, k711);
        match k711.as_str() {
            "mutation" => {
                check_node_mutation_request(x712, at713)?;
            }
            "take" => {
                check_disk_version_take(x712, at713)?;
            }
            _ => {
                return at713.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_disk_versions(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k714, x715) in v.as_object().into_iter().flatten() {
        let at716 = &At::Key(at, k714);
        match k714.as_str() {
            "root" => {
                refuse(!(x715.is_boolean()), at716, "not boolean")?;
            }
            "root_from_version" => {
                check_disk_version_id(x715, at716)?;
            }
            "rules" => {
                check_disk_version_rules(x715, at716)?;
            }
            "durable" => {
                check_node_durable_version(x715, at716)?;
            }
            _ => {
                return at716.fail("unknown field");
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
    for (k717, x718) in v.as_object().into_iter().flatten() {
        let at719 = &At::Key(at, k717);
        match k717.as_str() {
            "version_id" => {
                check_disk_version_id(x718, at719)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x718)), at719, "not integer")?;
                refuse(below(x718, 1), at719, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x718, at719)?;
            }
            "document" => {
                check_manifest_digest(x718, at719)?;
            }
            "objects" => {
                refuse(!(x718.is_array()), at719, "not array")?;
                refuse(items_below(x718, 1), at719, "fewer than 1 items")?;
                refuse(items_above(x718, 65), at719, "more than 65 items")?;
                for (i, x720) in x718.as_array().into_iter().flatten().enumerate() {
                    let at721 = &At::Index(at719, i);
                    check_disk_version_object(x720, at721)?;
                }
            }
            _ => {
                return at719.fail("unknown field");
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
    for (k722, x723) in v.as_object().into_iter().flatten() {
        let at724 = &At::Key(at, k722);
        match k722.as_str() {
            "egress_mode" => {
                check_egress_mode(x723, at724)?;
            }
            "policy_digest" => {
                refuse(!(x723.is_string()), at724, "not string")?;
                refuse(
                    !fits(&RE_3, x723),
                    at724,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "required_capabilities" => {
                refuse(!(x723.is_array()), at724, "not array")?;
                refuse(!unique(x723), at724, "items repeat")?;
                for (i, x725) in x723.as_array().into_iter().flatten().enumerate() {
                    let at726 = &At::Index(at724, i);
                    check_node_network_requirement(x725, at726)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x723)), at724, "not integer")?;
                refuse(below(x723, 1), at724, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x723, at724)?;
            }
            "policy" => {
                check_network_policy_binding(x723, at724)?;
            }
            "binding_revision" => {
                refuse(!(is_integer(x723)), at724, "not integer")?;
                refuse(below(x723, 1), at724, "below 1")?;
            }
            "dns" => {
                check_network_dns(x723, at724)?;
            }
            _ => {
                return at724.fail("unknown field");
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
    for (k727, x728) in v.as_object().into_iter().flatten() {
        let at729 = &At::Key(at, k727);
        match k727.as_str() {
            "toolkit" => {
                check_artifact_id(x728, at729)?;
            }
            "name" => {
                refuse(!(x728.is_string()), at729, "not string")?;
                refuse(
                    !fits(&RE_11, x728),
                    at729,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x728, at729)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x728)), at729, "not integer")?;
                refuse(below(x728, 1), at729, "below 1")?;
            }
            "index" => {
                refuse(!(is_integer(x728)), at729, "not integer")?;
                refuse(below(x728, 0), at729, "below 0")?;
                refuse(above(x728, 23), at729, "above 23")?;
            }
            "copy" => {
                refuse(!(x728.is_string()), at729, "not string")?;
                refuse(!fits(&RE_4, x728), at729, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at729.fail("unknown field");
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
    for (k730, x731) in v.as_object().into_iter().flatten() {
        let at732 = &At::Key(at, k730);
        match k730.as_str() {
            "tenant_id" => {
                check_tenant_id(x731, at732)?;
            }
            "toolkit" => {
                check_artifact_id(x731, at732)?;
            }
            "name" => {
                refuse(!(x731.is_string()), at732, "not string")?;
                refuse(
                    !fits(&RE_11, x731),
                    at732,
                    "does not match ^[A-Za-z0-9._-]{1,64}$",
                )?;
            }
            "digest" => {
                check_node_image_digest(x731, at732)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x731)), at732, "not integer")?;
                refuse(below(x731, 1), at732, "below 1")?;
            }
            "copy" => {
                refuse(!(x731.is_string()), at732, "not string")?;
                refuse(!fits(&RE_4, x731), at732, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at732.fail("unknown field");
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
    for (k733, x734) in v.as_object().into_iter().flatten() {
        let at735 = &At::Key(at, k733);
        match k733.as_str() {
            "mutation" => {
                check_node_mutation_request(x734, at735)?;
            }
            "artifact_id" => {
                check_artifact_id(x734, at735)?;
            }
            "fan_out" => {
                refuse(!(is_integer(x734)), at735, "not integer")?;
                refuse(below(x734, 0), at735, "below 0")?;
                refuse(above(x734, 16), at735, "above 16")?;
            }
            "child_plan_digest" => {
                check_manifest_digest(x734, at735)?;
            }
            "memory_compression" => {
                check_memory_compression(x734, at735)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x734)), at735, "not integer")?;
                refuse(below(x734, 100), at735, "below 100")?;
                refuse(above(x734, 600000), at735, "above 600000")?;
            }
            "not_after_ms" => {
                refuse(!(is_integer(x734)), at735, "not integer")?;
            }
            "drop_page_cache" => {
                refuse(!(x734.is_boolean()), at735, "not boolean")?;
            }
            _ => {
                return at735.fail("unknown field");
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
    for (k736, x737) in v.as_object().into_iter().flatten() {
        let at738 = &At::Key(at, k736);
        match k736.as_str() {
            "network_policy_content" => {
                check_network_policy_document(x737, at738)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x737, at738)?;
            }
            "execution_id" => {
                check_execution_id(x737, at738)?;
            }
            "continuation" => {
                check_parent_continuation(x737, at738)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x737, at738)?;
            }
            _ => {
                return at738.fail("unknown field");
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
    for (k739, x740) in v.as_object().into_iter().flatten() {
        let at741 = &At::Key(at, k739);
        match k739.as_str() {
            "instance" => {
                check_node_instance_key(x740, at741)?;
            }
            "silent_ms" => {
                let matched = usize::from(check_node_heard_m1(x740, at741).is_ok())
                    + usize::from(x740.is_null());
                refuse(
                    matched != 1,
                    at741,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at741.fail("unknown field");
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
    for (k742, x743) in v.as_object().into_iter().flatten() {
        let at744 = &At::Key(at, k742);
        match k742.as_str() {
            "migration_id" => {
                check_operation_id(x743, at744)?;
            }
            "template_ref" => {
                refuse(!(x743.is_string()), at744, "not string")?;
                refuse(chars_below(x743, 1), at744, "shorter than 1 characters")?;
                refuse(chars_above(x743, 256), at744, "longer than 256 characters")?;
            }
            "resources" => {
                check_resource_request(x743, at744)?;
            }
            "egress_mode" => {
                check_egress_mode(x743, at744)?;
            }
            "ceiling_secs" => {
                refuse(!(is_integer(x743)), at744, "not integer")?;
                refuse(below(x743, 1), at744, "below 1")?;
                refuse(above(x743, 86400), at744, "above 86400")?;
            }
            "mounts" => {
                refuse(!(x743.is_object()), at744, "not object")?;
                for (k745, x746) in x743.as_object().into_iter().flatten() {
                    let at747 = &At::Key(at744, k745);
                    refuse(!(is_integer(x746)), at747, "not integer")?;
                    refuse(below(x746, 1), at747, "below 1")?;
                }
            }
            "toolkit_images" => {
                refuse(!(x743.is_array()), at744, "not array")?;
                refuse(items_above(x743, 24), at744, "more than 24 items")?;
                for (i, x748) in x743.as_array().into_iter().flatten().enumerate() {
                    let at749 = &At::Index(at744, i);
                    check_pushed_toolkit(x748, at749)?;
                }
            }
            _ => {
                return at744.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_hold_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    refuse(missing(v, "held_before"), at, "missing field held_before")?;
    for (k750, x751) in v.as_object().into_iter().flatten() {
        let at752 = &At::Key(at, k750);
        match k750.as_str() {
            "migration_id" => {
                check_operation_id(x751, at752)?;
            }
            "held_before" => {
                refuse(!(x751.is_boolean()), at752, "not boolean")?;
            }
            _ => {
                return at752.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "migration_id"), at, "missing field migration_id")?;
    for (k753, x754) in v.as_object().into_iter().flatten() {
        let at755 = &At::Key(at, k753);
        match k753.as_str() {
            "migration_id" => {
                check_operation_id(x754, at755)?;
            }
            _ => {
                return at755.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_inbound_release_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "released"), at, "missing field released")?;
    for (k756, x757) in v.as_object().into_iter().flatten() {
        let at758 = &At::Key(at, k756);
        match k756.as_str() {
            "released" => {
                refuse(!(x757.is_boolean()), at758, "not boolean")?;
            }
            _ => {
                return at758.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_instance_key(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "node_id"), at, "missing field node_id")?;
    refuse(missing(v, "instance_uid"), at, "missing field instance_uid")?;
    for (k759, x760) in v.as_object().into_iter().flatten() {
        let at761 = &At::Key(at, k759);
        match k759.as_str() {
            "node_id" => {
                check_node_id(x760, at761)?;
            }
            "instance_uid" => {
                check_instance_uid(x760, at761)?;
            }
            _ => {
                return at761.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kept_versions(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "data_disk"), at, "missing field data_disk")?;
    refuse(missing(v, "root"), at, "missing field root")?;
    for (k762, x763) in v.as_object().into_iter().flatten() {
        let at764 = &At::Key(at, k762);
        match k762.as_str() {
            "data_disk" => {
                refuse(!(x763.is_boolean()), at764, "not boolean")?;
            }
            "root" => {
                refuse(!(x763.is_boolean()), at764, "not boolean")?;
            }
            _ => {
                return at764.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_kill_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    refuse(missing(v, "run"), at, "missing field run")?;
    for (k765, x766) in v.as_object().into_iter().flatten() {
        let at767 = &At::Key(at, k765);
        match k765.as_str() {
            "mutation" => {
                check_node_mutation_request(x766, at767)?;
            }
            "run" => {
                let matched = usize::from(check_node_run_fence(x766, at767).is_ok())
                    + usize::from(x766.is_null());
                refuse(
                    matched != 1,
                    at767,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at767.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_live_fs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "delivery"), at, "missing field delivery")?;
    refuse(missing(v, "capture"), at, "missing field capture")?;
    for (k768, x769) in v.as_object().into_iter().flatten() {
        let at770 = &At::Key(at, k768);
        match k768.as_str() {
            "delivery" => {
                check_node_live_fs_delivery(x769, at770)?;
            }
            "capture" => {
                check_node_live_fs_capture(x769, at770)?;
            }
            "hold_budget_ms" => {
                refuse(!(is_integer(x769)), at770, "not integer")?;
                refuse(below(x769, 1), at770, "below 1")?;
                refuse(above(x769, 600000), at770, "above 600000")?;
            }
            _ => {
                return at770.fail("unknown field");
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
    for (k771, x772) in v.as_object().into_iter().flatten() {
        let at773 = &At::Key(at, k771);
        match k771.as_str() {
            "request_id" => {
                refuse(!(x772.is_string()), at773, "not string")?;
                refuse(!fits(&RE_4, x772), at773, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x772, at773)?;
            }
            "operation_id" => {
                check_operation_id(x772, at773)?;
            }
            "operation_digest" => {
                check_manifest_digest(x772, at773)?;
            }
            "slot" => {
                refuse(!(is_integer(x772)), at773, "not integer")?;
                refuse(below(x772, 0), at773, "below 0")?;
            }
            "sandbox_id" => {
                check_sandbox_id(x772, at773)?;
            }
            "tenant_id" => {
                check_tenant_id(x772, at773)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x772, at773)?;
            }
            "virt" => {
                check_tenant_virt(x772, at773)?;
            }
            "resources" => {
                check_resource_request(x772, at773)?;
            }
            "class" => {
                check_sandbox_class(x772, at773)?;
            }
            "limits" => {
                check_sandbox_limits(x772, at773)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x772, at773)?;
            }
            "idle_reclaim" => {
                check_sandbox_idle_reclaim_request(x772, at773)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x772, at773)?;
            }
            "network" => {
                check_node_network_input(x772, at773)?;
            }
            "labels" => {
                refuse(!(x772.is_object()), at773, "not object")?;
                for (k774, x775) in x772.as_object().into_iter().flatten() {
                    let at776 = &At::Key(at773, k774);
                    refuse(!(x775.is_string()), at776, "not string")?;
                }
            }
            "remote_memory" => {
                check_remote_memory_backends(x772, at773)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x772, at773)?;
            }
            "archive_target" => {
                check_archive_target(x772, at773)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x772)), at773, "not integer")?;
                refuse(below(x772, 0), at773, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x772, at773)?;
            }
            _ => {
                return at773.fail("unknown field");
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
    for (k777, x778) in v.as_object().into_iter().flatten() {
        let at779 = &At::Key(at, k777);
        match k777.as_str() {
            "outcome" => {
                check_node_materialize_outcome(x778, at779)?;
            }
            "slot" => {
                refuse(!(is_integer(x778)), at779, "not integer")?;
                refuse(below(x778, 0), at779, "below 0")?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x778, at779).is_ok())
                    + usize::from(x778.is_null());
                refuse(
                    matched != 1,
                    at779,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x778, at779).is_ok())
                    + usize::from(x778.is_null());
                refuse(
                    matched != 1,
                    at779,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at779.fail("unknown field");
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
    for (k780, x781) in v.as_object().into_iter().flatten() {
        let at782 = &At::Key(at, k780);
        match k780.as_str() {
            "mode" => {
                check_node_mount_dax_mode(x781, at782)?;
            }
            "size_mib" => {
                refuse(!(is_integer(x781)), at782, "not integer")?;
                refuse(below(x781, 2), at782, "below 2")?;
                refuse(above(x781, 1048576), at782, "above 1048576")?;
            }
            "read_only" => {
                refuse(!(x781.is_boolean()), at782, "not boolean")?;
            }
            _ => {
                return at782.fail("unknown field");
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
    for (k783, x784) in v.as_object().into_iter().flatten() {
        let at785 = &At::Key(at, k783);
        match k783.as_str() {
            "name" => {
                refuse(!(x784.is_string()), at785, "not string")?;
                refuse(chars_above(x784, 32), at785, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x784),
                    at785,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x784.is_string()), at785, "not string")?;
                refuse(chars_below(x784, 2), at785, "shorter than 2 characters")?;
                refuse(
                    chars_above(x784, 4096),
                    at785,
                    "longer than 4096 characters",
                )?;
            }
            "source" => {
                check_node_mount_source(x784, at785)?;
            }
            "snapshot_policy" => {
                check_node_mount_snapshot_policy(x784, at785)?;
            }
            "device_profile" => {
                check_node_mount_device_profile(x784, at785)?;
            }
            "cache" => {
                refuse(!(x784.is_boolean()), at785, "not boolean")?;
            }
            "cache_secs" => {
                refuse(!(is_integer(x784)), at785, "not integer")?;
                refuse(below(x784, 1), at785, "below 1")?;
                refuse(above(x784, 3600), at785, "above 3600")?;
            }
            "cache_lookups" => {
                check_node_mount_cache_lookups(x784, at785)?;
            }
            _ => {
                return at785.fail("unknown field");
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
    for (k786, x787) in v.as_object().into_iter().flatten() {
        let at788 = &At::Key(at, k786);
        match k786.as_str() {
            "dax" => {
                check_node_mount_dax(x787, at788)?;
            }
            "cache" => {
                check_node_mount_cache_preset(x787, at788)?;
            }
            "request_queues" => {
                refuse(!(is_integer(x787)), at788, "not integer")?;
                refuse(below(x787, 1), at788, "below 1")?;
                refuse(above(x787, 64), at788, "above 64")?;
            }
            "queue_size" => {
                refuse(!(is_integer(x787)), at788, "not integer")?;
                refuse(below(x787, 1), at788, "below 1")?;
                refuse(above(x787, 32768), at788, "above 32768")?;
            }
            _ => {
                return at788.fail("unknown field");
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
    for (k789, x790) in v.as_object().into_iter().flatten() {
        let at791 = &At::Key(at, k789);
        match k789.as_str() {
            "kind" => {
                check_node_mount_source_kind(x790, at791)?;
            }
            "path" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(chars_below(x790, 1), at791, "shorter than 1 characters")?;
                refuse(
                    chars_above(x790, 4096),
                    at791,
                    "longer than 4096 characters",
                )?;
            }
            "socket_path" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(chars_below(x790, 1), at791, "shorter than 1 characters")?;
                refuse(chars_above(x790, 107), at791, "longer than 107 characters")?;
            }
            "export_id" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(chars_below(x790, 1), at791, "shorter than 1 characters")?;
                refuse(chars_above(x790, 512), at791, "longer than 512 characters")?;
            }
            "provider" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(chars_above(x790, 64), at791, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x790),
                    at791,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(chars_below(x790, 1), at791, "shorter than 1 characters")?;
                refuse(chars_above(x790, 256), at791, "longer than 256 characters")?;
            }
            "options" => {
                refuse(!(x790.is_object()), at791, "not object")?;
                for (k792, x793) in x790.as_object().into_iter().flatten() {
                    let at794 = &At::Key(at791, k792);
                    refuse(!(x793.is_string()), at794, "not string")?;
                }
            }
            "size_bytes" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
                refuse(below(x790, 1), at791, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x790, at791)?;
            }
            "owner" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(
                    !fits(&RE_15, x790),
                    at791,
                    "does not match ^[A-Za-z0-9_.][A-Za-z0-9_.-]{0,31}$",
                )?;
            }
            "mode" => {
                refuse(!(is_integer(x790)), at791, "not integer")?;
                refuse(below(x790, 0), at791, "below 0")?;
                refuse(above(x790, 4095), at791, "above 4095")?;
            }
            "keeps_versions" => {
                refuse(!(x790.is_boolean()), at791, "not boolean")?;
            }
            "from_version" => {
                check_disk_version_id(x790, at791)?;
            }
            "access" => {
                check_node_mount_access(x790, at791)?;
            }
            "subpath" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(chars_below(x790, 1), at791, "shorter than 1 characters")?;
                refuse(chars_above(x790, 512), at791, "longer than 512 characters")?;
            }
            "secret_ref" => {
                refuse(!(x790.is_string()), at791, "not string")?;
                refuse(
                    !fits(&RE_10, x790),
                    at791,
                    "does not match ^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$",
                )?;
            }
            _ => {
                return at791.fail("unknown field");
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
    for (k795, x796) in v.as_object().into_iter().flatten() {
        let at797 = &At::Key(at, k795);
        match k795.as_str() {
            "request_id" => {
                refuse(!(x796.is_string()), at797, "not string")?;
                refuse(!fits(&RE_4, x796), at797, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x796, at797)?;
            }
            "operation_digest" => {
                check_manifest_digest(x796, at797)?;
            }
            "tenant_id" => {
                check_tenant_id(x796, at797)?;
            }
            _ => {
                return at797.fail("unknown field");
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
    for (k798, x799) in v.as_object().into_iter().flatten() {
        let at800 = &At::Key(at, k798);
        match k798.as_str() {
            "mandatory_epoch" => {
                refuse(!(is_integer(x799)), at800, "not integer")?;
                refuse(below(x799, 0), at800, "below 0")?;
            }
            "ceiling" => {
                check_network_policy_pin(x799, at800)?;
            }
            _ => {
                return at800.fail("unknown field");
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
    for (k801, x802) in v.as_object().into_iter().flatten() {
        let at803 = &At::Key(at, k801);
        match k801.as_str() {
            "egress_mode" => {
                check_egress_mode(x802, at803)?;
            }
            "required_capabilities" => {
                refuse(!(x802.is_array()), at803, "not array")?;
                refuse(!unique(x802), at803, "items repeat")?;
                for (i, x804) in x802.as_array().into_iter().flatten().enumerate() {
                    let at805 = &At::Index(at803, i);
                    check_node_network_requirement(x804, at805)?;
                }
            }
            "adapter_profile_version" => {
                refuse(!(is_integer(x802)), at803, "not integer")?;
                refuse(below(x802, 1), at803, "below 1")?;
            }
            "inspection" => {
                check_network_inspection_profile(x802, at803)?;
            }
            "policy" => {
                check_network_policy_binding(x802, at803)?;
            }
            "inline" => {
                check_network_policy_document(x802, at803)?;
            }
            "dns" => {
                check_network_dns(x802, at803)?;
            }
            _ => {
                return at803.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_network_policy_prepare_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "required"), at, "missing field required")?;
    for (k806, x807) in v.as_object().into_iter().flatten() {
        let at808 = &At::Key(at, k806);
        match k806.as_str() {
            "tenant_id" => {
                check_tenant_id(x807, at808)?;
            }
            "required" => {
                refuse(!(x807.is_array()), at808, "not array")?;
                refuse(items_above(x807, 16), at808, "more than 16 items")?;
                refuse(!unique(x807), at808, "items repeat")?;
                for (i, x809) in x807.as_array().into_iter().flatten().enumerate() {
                    let at810 = &At::Index(at808, i);
                    check_network_policy_reference(x809, at810)?;
                }
            }
            _ => {
                return at808.fail("unknown field");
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
    for (k811, x812) in v.as_object().into_iter().flatten() {
        let at813 = &At::Key(at, k811);
        match k811.as_str() {
            "catalog" => {
                check_network_policy_sync_response(x812, at813)?;
            }
            "mandatory_epoch" => {
                refuse(!(is_integer(x812)), at813, "not integer")?;
                refuse(below(x812, 0), at813, "below 0")?;
            }
            "revoked" => {
                refuse(!(x812.is_boolean()), at813, "not boolean")?;
            }
            "ceiling" => {
                check_network_policy_pin(x812, at813)?;
            }
            _ => {
                return at813.fail("unknown field");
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
    for (k814, x815) in v.as_object().into_iter().flatten() {
        let at816 = &At::Key(at, k814);
        match k814.as_str() {
            "notice_id" => {
                refuse(!(is_integer(x815)), at816, "not integer")?;
                refuse(below(x815, 1), at816, "below 1")?;
            }
            "notice" => {
                check_node_notice_request(x815, at816)?;
            }
            "created_at" => {
                refuse(!(is_integer(x815)), at816, "not integer")?;
            }
            _ => {
                return at816.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_notice_batch(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "notices"), at, "missing field notices")?;
    for (k817, x818) in v.as_object().into_iter().flatten() {
        let at819 = &At::Key(at, k817);
        match k817.as_str() {
            "notices" => {
                refuse(!(x818.is_array()), at819, "not array")?;
                refuse(items_below(x818, 1), at819, "fewer than 1 items")?;
                refuse(items_above(x818, 1024), at819, "more than 1024 items")?;
                for (i, x820) in x818.as_array().into_iter().flatten().enumerate() {
                    let at821 = &At::Index(at819, i);
                    check_node_notice_request(x820, at821)?;
                }
            }
            _ => {
                return at819.fail("unknown field");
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
    for (k822, x823) in v.as_object().into_iter().flatten() {
        let at824 = &At::Key(at, k822);
        match k822.as_str() {
            "notices" => {
                refuse(!(x823.is_array()), at824, "not array")?;
                for (i, x825) in x823.as_array().into_iter().flatten().enumerate() {
                    let at826 = &At::Index(at824, i);
                    check_node_notice(x825, at826)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x823) || x823.is_null()),
                    at824,
                    "not integer or null",
                )?;
                refuse(below(x823, 0), at824, "below 0")?;
            }
            _ => {
                return at824.fail("unknown field");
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
    for (k827, x828) in v.as_object().into_iter().flatten() {
        let at829 = &At::Key(at, k827);
        match k827.as_str() {
            "kind" => {
                check_node_notice_kind(x828, at829)?;
            }
            "subject" => {
                refuse(!(x828.is_string()), at829, "not string")?;
                refuse(chars_below(x828, 1), at829, "shorter than 1 characters")?;
                refuse(chars_above(x828, 128), at829, "longer than 128 characters")?;
            }
            "node_id" => {
                check_node_id(x828, at829)?;
            }
            "instance_uid" => {
                let matched = usize::from(check_node_notice_request_m1(x828, at829).is_ok())
                    + usize::from(x828.is_null());
                refuse(
                    matched != 1,
                    at829,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x828, at829)?;
            }
            _ => {
                return at829.fail("unknown field");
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
    for (k830, x831) in v.as_object().into_iter().flatten() {
        let at832 = &At::Key(at, k830);
        match k830.as_str() {
            "name" => {
                check_node_image_digest(x831, at832)?;
            }
            "copy" => {
                check_copy_id(x831, at832)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x831)), at832, "not integer")?;
                refuse(below(x831, 1), at832, "below 1")?;
            }
            _ => {
                return at832.fail("unknown field");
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
    for (k833, x834) in v.as_object().into_iter().flatten() {
        let at835 = &At::Key(at, k833);
        match k833.as_str() {
            "origin" => {
                check_origin_id(x834, at835)?;
            }
            "objects" => {
                refuse(!(x834.is_array()), at835, "not array")?;
                refuse(items_below(x834, 1), at835, "fewer than 1 items")?;
                refuse(items_above(x834, 64), at835, "more than 64 items")?;
                for (i, x836) in x834.as_array().into_iter().flatten().enumerate() {
                    let at837 = &At::Index(at835, i);
                    check_node_object_copy(x836, at837)?;
                }
            }
            "deadline_at" => {
                refuse(!(is_integer(x834)), at835, "not integer")?;
            }
            _ => {
                return at835.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_objects_verified(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "verified"), at, "missing field verified")?;
    for (k838, x839) in v.as_object().into_iter().flatten() {
        let at840 = &At::Key(at, k838);
        match k838.as_str() {
            "verified" => {
                refuse(!(x839.is_array()), at840, "not array")?;
                refuse(items_above(x839, 64), at840, "more than 64 items")?;
                for (i, x841) in x839.as_array().into_iter().flatten().enumerate() {
                    let at842 = &At::Index(at840, i);
                    check_node_image_digest(x841, at842)?;
                }
            }
            _ => {
                return at840.fail("unknown field");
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
    for (k843, x844) in v.as_object().into_iter().flatten() {
        let at845 = &At::Key(at, k843);
        match k843.as_str() {
            "operation_id" => {
                check_operation_id(x844, at845)?;
            }
            "disposition_url" => {
                refuse(!(x844.is_string()), at845, "not string")?;
            }
            "current_phase" => {
                check_node_operation_phase(x844, at845)?;
            }
            _ => {
                return at845.fail("unknown field");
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
    for (k846, x847) in v.as_object().into_iter().flatten() {
        let at848 = &At::Key(at, k846);
        match k846.as_str() {
            "operation_id" => {
                check_operation_id(x847, at848)?;
            }
            "disposition" => {
                check_disposition(x847, at848)?;
            }
            "phase" => {
                check_node_operation_phase(x847, at848)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x847, at848).is_ok())
                    + usize::from(x847.is_null());
                refuse(
                    matched != 1,
                    at848,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x847, at848).is_ok())
                    + usize::from(x847.is_null());
                refuse(
                    matched != 1,
                    at848,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "pause_sealed" => {
                let matched = usize::from(check_node_pause_sealed(x847, at848).is_ok())
                    + usize::from(x847.is_null());
                refuse(
                    matched != 1,
                    at848,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fork_source_sealed" => {
                let matched = usize::from(check_node_fork_source_sealed(x847, at848).is_ok())
                    + usize::from(x847.is_null());
                refuse(
                    matched != 1,
                    at848,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_failure" => {
                let matched = usize::from(check_node_checkpoint_failure(x847, at848).is_ok())
                    + usize::from(x847.is_null());
                refuse(
                    matched != 1,
                    at848,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x847, at848).is_ok())
                    + usize::from(x847.is_null());
                refuse(
                    matched != 1,
                    at848,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "updated_at" => {
                refuse(!(is_integer(x847)), at848, "not integer")?;
            }
            "template_published" => {
                let matched = usize::from(check_node_template_published(x847, at848).is_ok())
                    + usize::from(x847.is_null());
                refuse(
                    matched != 1,
                    at848,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at848.fail("unknown field");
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
    for (k849, x850) in v.as_object().into_iter().flatten() {
        let at851 = &At::Key(at, k849);
        match k849.as_str() {
            "mutation" => {
                check_node_mutation_request(x850, at851)?;
            }
            "kind" => {
                check_pause_kind(x850, at851)?;
            }
            "retention" => {
                check_pause_retention(x850, at851)?;
            }
            "reuse" => {
                check_snapshot_reuse(x850, at851)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x850)), at851, "not integer")?;
                refuse(below(x850, 1), at851, "below 1")?;
            }
            "tenant_delay" => {
                refuse(!(x850.is_boolean()), at851, "not boolean")?;
            }
            "archive_target" => {
                check_archive_target(x850, at851)?;
            }
            "memory_compression" => {
                check_memory_compression(x850, at851)?;
            }
            "handoff" => {
                check_handoff_plan(x850, at851)?;
            }
            "hook_timeout_ms" => {
                refuse(!(is_integer(x850)), at851, "not integer")?;
                refuse(below(x850, 100), at851, "below 100")?;
                refuse(above(x850, 600000), at851, "above 600000")?;
            }
            "drop_page_cache" => {
                refuse(!(x850.is_boolean()), at851, "not boolean")?;
            }
            _ => {
                return at851.fail("unknown field");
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
    for (k852, x853) in v.as_object().into_iter().flatten() {
        let at854 = &At::Key(at, k852);
        match k852.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x853, at854)?;
            }
            "source_execution_id" => {
                check_execution_id(x853, at854)?;
            }
            "tenancy" => {
                check_tenancy(x853, at854)?;
            }
            "state" => {
                refuse(!(x853.is_string()), at854, "not string")?;
                refuse(
                    !(matches!(x853.as_str(), Some("paused_local_ready"))),
                    at854,
                    "not a value of the enumeration",
                )?;
            }
            "resume_mode" => {
                check_resume_mode(x853, at854)?;
            }
            "artifact" => {
                check_sealed_artifact_descriptor(x853, at854)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x853)), at854, "not integer")?;
            }
            _ => {
                return at854.fail("unknown field");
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
    for (k855, x856) in v.as_object().into_iter().flatten() {
        let at857 = &At::Key(at, k855);
        match k855.as_str() {
            "endpoint_id" => {
                refuse(!(x856.is_string()), at857, "not string")?;
                refuse(!fits(&RE_1, x856), at857, "does not match ^[0-9a-f]{64}$")?;
            }
            "direct_addresses" => {
                refuse(!(x856.is_array()), at857, "not array")?;
                refuse(items_above(x856, 32), at857, "more than 32 items")?;
                for (i, x858) in x856.as_array().into_iter().flatten().enumerate() {
                    let at859 = &At::Index(at857, i);
                    refuse(!(x858.is_string()), at859, "not string")?;
                    refuse(chars_below(x858, 1), at859, "shorter than 1 characters")?;
                    refuse(chars_above(x858, 256), at859, "longer than 256 characters")?;
                }
            }
            _ => {
                return at857.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_probe(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "probed_at"), at, "missing field probed_at")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k860, x861) in v.as_object().into_iter().flatten() {
        let at862 = &At::Key(at, k860);
        match k860.as_str() {
            "probed_at" => {
                refuse(!(is_integer(x861)), at862, "not integer")?;
            }
            "outcome" => {
                refuse(!(x861.is_string()), at862, "not string")?;
                refuse(
                    !(matches!(x861.as_str(), Some("unreachable"))),
                    at862,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at862.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_publication_failure(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "class"), at, "missing field class")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k863, x864) in v.as_object().into_iter().flatten() {
        let at865 = &At::Key(at, k863);
        match k863.as_str() {
            "class" => {
                check_node_publication_failure_class(x864, at865)?;
            }
            "reason" => {
                refuse(!(x864.is_string()), at865, "not string")?;
            }
            _ => {
                return at865.fail("unknown field");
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
    for (k866, x867) in v.as_object().into_iter().flatten() {
        let at868 = &At::Key(at, k866);
        match k866.as_str() {
            "operation_id" => {
                check_operation_id(x867, at868)?;
            }
            "fence" => {
                refuse(!(is_integer(x867)), at868, "not integer")?;
                refuse(below(x867, 0), at868, "below 0")?;
            }
            "stale" => {
                refuse(!(x867.is_array()), at868, "not array")?;
                refuse(items_above(x867, 4096), at868, "more than 4096 items")?;
                for (i, x869) in x867.as_array().into_iter().flatten().enumerate() {
                    let at870 = &At::Index(at868, i);
                    check_origin_object_name(x869, at870)?;
                }
            }
            "ready" => {
                refuse(!(x867.is_boolean()), at868, "not boolean")?;
            }
            _ => {
                return at868.fail("unknown field");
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
    for (k871, x872) in v.as_object().into_iter().flatten() {
        let at873 = &At::Key(at, k871);
        match k871.as_str() {
            "artifact_id" => {
                check_artifact_id(x872, at873)?;
            }
            "operation_id" => {
                check_operation_id(x872, at873)?;
            }
            "manifest" => {
                let matched = usize::from(check_artifact_manifest(x872, at873).is_ok())
                    + usize::from(x872.is_null());
                refuse(
                    matched != 1,
                    at873,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                let matched = usize::from(check_manifest_digest(x872, at873).is_ok())
                    + usize::from(x872.is_null());
                refuse(
                    matched != 1,
                    at873,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "fence" => {
                refuse(!(is_integer(x872)), at873, "not integer")?;
                refuse(below(x872, 0), at873, "below 0")?;
            }
            "phase" => {
                check_node_publication_phase(x872, at873)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x872) || x872.is_null()),
                    at873,
                    "not integer or null",
                )?;
                refuse(below(x872, 1), at873, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x872) || x872.is_null()),
                    at873,
                    "not integer or null",
                )?;
                refuse(below(x872, 1), at873, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x872) || x872.is_null()),
                    at873,
                    "not integer or null",
                )?;
                refuse(below(x872, 1), at873, "below 1")?;
            }
            "durable_location" => {
                refuse(
                    !(x872.is_string() || x872.is_null()),
                    at873,
                    "not string or null",
                )?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x872, at873).is_ok())
                    + usize::from(x872.is_null());
                refuse(
                    matched != 1,
                    at873,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x872, at873).is_ok())
                    + usize::from(x872.is_null());
                refuse(
                    matched != 1,
                    at873,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "copies" => {
                refuse(!(x872.is_array()), at873, "not array")?;
                refuse(items_above(x872, 4096), at873, "more than 4096 items")?;
                for (i, x874) in x872.as_array().into_iter().flatten().enumerate() {
                    let at875 = &At::Index(at873, i);
                    check_object_copy_ref(x874, at875)?;
                }
            }
            "object_digests" => {
                refuse(!(x872.is_array()), at873, "not array")?;
                refuse(!unique(x872), at873, "items repeat")?;
                for (i, x876) in x872.as_array().into_iter().flatten().enumerate() {
                    let at877 = &At::Index(at873, i);
                    check_origin_object_name(x876, at877)?;
                }
            }
            "object_count" => {
                refuse(
                    !(is_integer(x872) || x872.is_null()),
                    at873,
                    "not integer or null",
                )?;
                refuse(below(x872, 1), at873, "below 1")?;
            }
            "failure" => {
                let matched = usize::from(check_node_publication_failure(x872, at873).is_ok())
                    + usize::from(x872.is_null());
                refuse(
                    matched != 1,
                    at873,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holder" => {
                check_peer_holder(x872, at873)?;
            }
            _ => {
                return at873.fail("unknown field");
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
    for (k878, x879) in v.as_object().into_iter().flatten() {
        let at880 = &At::Key(at, k878);
        match k878.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x879, at880)?;
            }
            "version_artifact_id" => {
                check_artifact_id(x879, at880)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x879, at880)?;
            }
            "start" => {
                check_template_start(x879, at880)?;
            }
            "memory_compression" => {
                check_memory_compression(x879, at880)?;
            }
            "tools" => {
                check_template_tools(x879, at880)?;
            }
            "network" => {
                check_node_network_input(x879, at880)?;
            }
            _ => {
                return at880.fail("unknown field");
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
    for (k881, x882) in v.as_object().into_iter().flatten() {
        let at883 = &At::Key(at, k881);
        match k881.as_str() {
            "instance" => {
                check_node_instance_key(x882, at883)?;
            }
            "node_tag" => {
                check_node_tag(x882, at883)?;
            }
            "control_address" => {
                refuse(!(x882.is_string()), at883, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x882.is_string()), at883, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_record_m1(x882, at883).is_ok())
                    + usize::from(x882.is_null());
                refuse(
                    matched != 1,
                    at883,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "admitted" => {
                refuse(!(x882.is_boolean()), at883, "not boolean")?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x882)), at883, "not integer")?;
                refuse(below(x882, 1), at883, "below 1")?;
                refuse(above(x882, 300), at883, "above 300")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x882)), at883, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x882, at883)?;
            }
            "capabilities" => {
                refuse(!(x882.is_array()), at883, "not array")?;
                refuse(!unique(x882), at883, "items repeat")?;
                for (i, x884) in x882.as_array().into_iter().flatten().enumerate() {
                    let at885 = &At::Index(at883, i);
                    refuse(!(x884.is_string()), at885, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x882, at883)?;
            }
            "network" => {
                check_network_capability(x882, at883)?;
            }
            "cpu" => {
                check_node_cpu_label(x882, at883)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x882, at883).is_ok())
                    + usize::from(x882.is_null());
                refuse(
                    matched != 1,
                    at883,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x882, at883)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x882, at883)?;
            }
            "peer" => {
                check_node_peer_endpoint(x882, at883)?;
            }
            _ => {
                return at883.fail("unknown field");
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
    for (k886, x887) in v.as_object().into_iter().flatten() {
        let at888 = &At::Key(at, k886);
        match k886.as_str() {
            "view_epoch" => {
                refuse(!(is_integer(x887)), at888, "not integer")?;
                refuse(below(x887, 0), at888, "below 0")?;
            }
            "condemnations" => {
                refuse(!(x887.is_array()), at888, "not array")?;
                for (i, x889) in x887.as_array().into_iter().flatten().enumerate() {
                    let at890 = &At::Index(at888, i);
                    check_condemnation(x889, at890)?;
                }
            }
            _ => {
                return at888.fail("unknown field");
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
    for (k891, x892) in v.as_object().into_iter().flatten() {
        let at893 = &At::Key(at, k891);
        match k891.as_str() {
            "instance" => {
                check_node_instance_key(x892, at893)?;
            }
            "node_tag" => {
                check_node_tag(x892, at893)?;
            }
            "control_address" => {
                refuse(!(x892.is_string()), at893, "not string")?;
            }
            "data_plane_address" => {
                refuse(!(x892.is_string()), at893, "not string")?;
            }
            "fact_address" => {
                let matched = usize::from(check_node_registration_request_m1(x892, at893).is_ok())
                    + usize::from(x892.is_null());
                refuse(
                    matched != 1,
                    at893,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "beat_interval_secs" => {
                refuse(!(is_integer(x892)), at893, "not integer")?;
                refuse(below(x892, 1), at893, "below 1")?;
                refuse(above(x892, 300), at893, "above 300")?;
            }
            "sent_at" => {
                refuse(!(is_integer(x892)), at893, "not integer")?;
            }
            "catalog" => {
                check_node_resource_catalog(x892, at893)?;
            }
            "capabilities" => {
                refuse(!(x892.is_array()), at893, "not array")?;
                refuse(!unique(x892), at893, "items repeat")?;
                for (i, x894) in x892.as_array().into_iter().flatten().enumerate() {
                    let at895 = &At::Index(at893, i);
                    refuse(!(x894.is_string()), at895, "not string")?;
                }
            }
            "allocatable" => {
                check_node_resource_amounts(x892, at893)?;
            }
            "network" => {
                check_network_capability(x892, at893)?;
            }
            "cpu" => {
                check_node_cpu_label(x892, at893)?;
            }
            "restore_format" => {
                let matched = usize::from(check_restore_format(x892, at893).is_ok())
                    + usize::from(x892.is_null());
                refuse(
                    matched != 1,
                    at893,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "remote_memory" => {
                check_qualified_remote_memory_backends(x892, at893)?;
            }
            "rootfs" => {
                check_qualified_rootfs_realizations(x892, at893)?;
            }
            "peer" => {
                check_node_peer_endpoint(x892, at893)?;
            }
            _ => {
                return at893.fail("unknown field");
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
    for (k896, x897) in v.as_object().into_iter().flatten() {
        let at898 = &At::Key(at, k896);
        match k896.as_str() {
            "epoch" => {
                check_feed_epoch(x897, at898)?;
            }
            "revision" => {
                refuse(!(is_integer(x897)), at898, "not integer")?;
                refuse(below(x897, 0), at898, "below 0")?;
            }
            "nodes" => {
                refuse(!(x897.is_array()), at898, "not array")?;
                for (i, x899) in x897.as_array().into_iter().flatten().enumerate() {
                    let at900 = &At::Index(at898, i);
                    check_node_record(x899, at900)?;
                }
            }
            _ => {
                return at898.fail("unknown field");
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
    for (k901, x902) in v.as_object().into_iter().flatten() {
        let at903 = &At::Key(at, k901);
        match k901.as_str() {
            "mutation" => {
                check_node_mutation_request(x902, at903)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x902)), at903, "not integer")?;
                refuse(below(x902, 1), at903, "below 1")?;
            }
            "vcpus" => {
                refuse(!(is_integer(x902)), at903, "not integer")?;
                refuse(below(x902, 1), at903, "below 1")?;
                refuse(above(x902, 32), at903, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x902)), at903, "not integer")?;
                refuse(below(x902, 1), at903, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x902, at903)?;
            }
            _ => {
                return at903.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_resource_amounts(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k904, x905) in v.as_object().into_iter().flatten() {
        let at906 = &At::Key(at, k904);
        refuse(!(is_integer(x905)), at906, "not integer")?;
        refuse(below(x905, 0), at906, "below 0")?;
    }
    Ok(())
}

fn check_node_resource_catalog(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "descriptors"), at, "missing field descriptors")?;
    for (k907, x908) in v.as_object().into_iter().flatten() {
        let at909 = &At::Key(at, k907);
        match k907.as_str() {
            "revision" => {
                refuse(!(is_integer(x908)), at909, "not integer")?;
                refuse(below(x908, 1), at909, "below 1")?;
            }
            "descriptors" => {
                refuse(!(x908.is_array()), at909, "not array")?;
                for (i, x910) in x908.as_array().into_iter().flatten().enumerate() {
                    let at911 = &At::Index(at909, i);
                    refuse(!(x910.is_string()), at911, "not string")?;
                }
            }
            _ => {
                return at909.fail("unknown field");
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
    for (k912, x913) in v.as_object().into_iter().flatten() {
        let at914 = &At::Key(at, k912);
        match k912.as_str() {
            "mutation" => {
                check_node_mutation_request(x913, at914)?;
            }
            "expected_instance" => {
                check_node_instance_key(x913, at914)?;
            }
            "run" => {
                check_node_run_fence(x913, at914)?;
            }
            "restart" => {
                check_restart_application_request(x913, at914)?;
            }
            _ => {
                return at914.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_attempt(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    for (k915, x916) in v.as_object().into_iter().flatten() {
        let at917 = &At::Key(at, k915);
        match k915.as_str() {
            "tenancy" => {
                check_tenancy(x916, at917)?;
            }
            "operation_id" => {
                check_operation_id(x916, at917)?;
            }
            _ => {
                return at917.fail("unknown field");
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
    for (k918, x919) in v.as_object().into_iter().flatten() {
        let at920 = &At::Key(at, k918);
        match k918.as_str() {
            "tenancy" => {
                check_tenancy(x919, at920)?;
            }
            "operation_id" => {
                check_operation_id(x919, at920)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x919)), at920, "not integer")?;
            }
            _ => {
                return at920.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_fence_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "ready"), at, "missing field ready")?;
    for (k921, x922) in v.as_object().into_iter().flatten() {
        let at923 = &At::Key(at, k921);
        match k921.as_str() {
            "outcome" => {
                check_node_restore_fence_outcome(x922, at923)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x922, at923).is_ok())
                    + usize::from(x922.is_null());
                refuse(
                    matched != 1,
                    at923,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at923.fail("unknown field");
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
    for (k924, x925) in v.as_object().into_iter().flatten() {
        let at926 = &At::Key(at, k924);
        match k924.as_str() {
            "restart_application" => {
                refuse(!(x925.is_boolean()), at926, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(!fits(&RE_4, x925), at926, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x925, at926)?;
            }
            "operation_digest" => {
                check_manifest_digest(x925, at926)?;
            }
            "tenant_id" => {
                check_tenant_id(x925, at926)?;
            }
            "tenancy" => {
                check_tenancy(x925, at926)?;
            }
            "instance_uid" => {
                refuse(!(x925.is_string()), at926, "not string")?;
                refuse(!fits(&RE_4, x925), at926, "does not match ^[0-9a-f]{32}$")?;
            }
            "execution_id" => {
                check_execution_id(x925, at926)?;
            }
            "resume_mode" => {
                check_resume_mode(x925, at926)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x925, at926)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x925, at926)?;
            }
            "virt" => {
                check_tenant_virt(x925, at926)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x925, at926)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x925, at926)?;
            }
            "lease_expires_at" => {
                refuse(!(is_integer(x925)), at926, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x925)), at926, "not integer")?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x925)), at926, "not integer")?;
                refuse(below(x925, 0), at926, "below 0")?;
            }
            "network_authority" => {
                check_node_network_authority(x925, at926)?;
            }
            "archive_target" => {
                check_archive_target(x925, at926)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x925, at926)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x925, at926)?;
            }
            "expiry" => {
                check_restore_expiry(x925, at926)?;
            }
            "activation" => {
                check_restore_activation(x925, at926)?;
            }
            "inbound_hold" => {
                check_operation_id(x925, at926)?;
            }
            _ => {
                return at926.fail("unknown field");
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
    for (k927, x928) in v.as_object().into_iter().flatten() {
        let at929 = &At::Key(at, k927);
        match k927.as_str() {
            "kind" => {
                refuse(!(x928.is_string()), at929, "not string")?;
                refuse(
                    !(matches!(x928.as_str(), Some("restore_snapshot_configured"))),
                    at929,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x928.is_string()), at929, "not string")?;
                refuse(chars_below(x928, 1), at929, "shorter than 1 characters")?;
                refuse(chars_above(x928, 256), at929, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x928, at929)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x928, at929)?;
            }
            "mounts" => {
                refuse(!(x928.is_array()), at929, "not array")?;
                refuse(items_above(x928, 64), at929, "more than 64 items")?;
                for (i, x930) in x928.as_array().into_iter().flatten().enumerate() {
                    let at931 = &At::Index(at929, i);
                    check_node_mount_declaration(x930, at931)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x928, at929)?;
            }
            _ => {
                return at929.fail("unknown field");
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
    for (k932, x933) in v.as_object().into_iter().flatten() {
        let at934 = &At::Key(at, k932);
        match k932.as_str() {
            "kind" => {
                refuse(!(x933.is_string()), at934, "not string")?;
                refuse(
                    !(matches!(x933.as_str(), Some("restore_snapshot_registered"))),
                    at934,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x933, at934)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x933, at934)?;
            }
            "application" => {
                check_template_start(x933, at934)?;
            }
            "mounts" => {
                refuse(!(x933.is_array()), at934, "not array")?;
                refuse(items_above(x933, 64), at934, "more than 64 items")?;
                for (i, x935) in x933.as_array().into_iter().flatten().enumerate() {
                    let at936 = &At::Index(at934, i);
                    check_node_mount_declaration(x935, at936)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x933, at934)?;
            }
            _ => {
                return at934.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_restore_startup_local(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template_ref"), at, "missing field template_ref")?;
    for (k937, x938) in v.as_object().into_iter().flatten() {
        let at939 = &At::Key(at, k937);
        match k937.as_str() {
            "kind" => {
                refuse(!(x938.is_string()), at939, "not string")?;
                refuse(
                    !(matches!(x938.as_str(), Some("restore_startup_local"))),
                    at939,
                    "not a value of the enumeration",
                )?;
            }
            "template_ref" => {
                refuse(!(x938.is_string()), at939, "not string")?;
                refuse(chars_below(x938, 1), at939, "shorter than 1 characters")?;
                refuse(chars_above(x938, 256), at939, "longer than 256 characters")?;
            }
            "application" => {
                check_template_start(x938, at939)?;
            }
            "warm" => {
                check_node_warm_spec(x938, at939)?;
            }
            "mounts" => {
                refuse(!(x938.is_array()), at939, "not array")?;
                refuse(items_above(x938, 64), at939, "more than 64 items")?;
                for (i, x940) in x938.as_array().into_iter().flatten().enumerate() {
                    let at941 = &At::Index(at939, i);
                    check_node_mount_declaration(x940, at941)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x938, at939)?;
            }
            "toolkit_mounts" => {
                refuse(!(x938.is_array()), at939, "not array")?;
                refuse(items_above(x938, 8), at939, "more than 8 items")?;
                for (i, x942) in x938.as_array().into_iter().flatten().enumerate() {
                    let at943 = &At::Index(at939, i);
                    check_node_toolkit_mount(x942, at943)?;
                }
            }
            "export_path" => {
                refuse(!(x938.is_string()), at939, "not string")?;
                refuse(chars_below(x938, 2), at939, "shorter than 2 characters")?;
                refuse(
                    chars_above(x938, 4096),
                    at939,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at939.fail("unknown field");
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
    for (k944, x945) in v.as_object().into_iter().flatten() {
        let at946 = &At::Key(at, k944);
        match k944.as_str() {
            "kind" => {
                refuse(!(x945.is_string()), at946, "not string")?;
                refuse(
                    !(matches!(x945.as_str(), Some("restore_startup_registered"))),
                    at946,
                    "not a value of the enumeration",
                )?;
            }
            "registered" => {
                check_registered_template_ref(x945, at946)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x945, at946)?;
            }
            "warm" => {
                check_node_warm_spec(x945, at946)?;
            }
            "application" => {
                check_template_start(x945, at946)?;
            }
            "mounts" => {
                refuse(!(x945.is_array()), at946, "not array")?;
                refuse(items_above(x945, 64), at946, "more than 64 items")?;
                for (i, x947) in x945.as_array().into_iter().flatten().enumerate() {
                    let at948 = &At::Index(at946, i);
                    check_node_mount_declaration(x947, at948)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x945, at946)?;
            }
            "toolkit_mounts" => {
                refuse(!(x945.is_array()), at946, "not array")?;
                refuse(items_above(x945, 8), at946, "more than 8 items")?;
                for (i, x949) in x945.as_array().into_iter().flatten().enumerate() {
                    let at950 = &At::Index(at946, i);
                    check_node_toolkit_mount(x949, at950)?;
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
            _ => {
                return at946.fail("unknown field");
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
    for (k951, x952) in v.as_object().into_iter().flatten() {
        let at953 = &At::Key(at, k951);
        match k951.as_str() {
            "state" => {
                check_node_restore_state(x952, at953)?;
            }
            "ready" => {
                let matched = usize::from(check_node_resume_ready(x952, at953).is_ok())
                    + usize::from(x952.is_null());
                refuse(
                    matched != 1,
                    at953,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at953.fail("unknown field");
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
    for (k954, x955) in v.as_object().into_iter().flatten() {
        let at956 = &At::Key(at, k954);
        match k954.as_str() {
            "sandbox" => {
                check_node_sandbox_record(x955, at956)?;
            }
            "resume_mode" => {
                check_resume_mode(x955, at956)?;
            }
            "data_plane" => {
                check_data_plane_endpoint(x955, at956)?;
            }
            _ => {
                return at956.fail("unknown field");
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
    for (k957, x958) in v.as_object().into_iter().flatten() {
        let at959 = &At::Key(at, k957);
        match k957.as_str() {
            "restart_application" => {
                refuse(!(x958.is_boolean()), at959, "not boolean")?;
            }
            "request_id" => {
                refuse(!(x958.is_string()), at959, "not string")?;
                refuse(!fits(&RE_4, x958), at959, "does not match ^[0-9a-f]{32}$")?;
            }
            "operation_id" => {
                check_operation_id(x958, at959)?;
            }
            "operation_digest" => {
                check_manifest_digest(x958, at959)?;
            }
            "tenant_id" => {
                check_tenant_id(x958, at959)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x958, at959)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x958, at959)?;
            }
            "network_authority" => {
                check_node_network_authority(x958, at959)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x958)), at959, "not integer")?;
                refuse(below(x958, 1), at959, "below 1")?;
                refuse(above(x958, 32), at959, "above 32")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x958)), at959, "not integer")?;
                refuse(below(x958, 1), at959, "below 1")?;
            }
            "limits" => {
                check_sandbox_limits(x958, at959)?;
            }
            _ => {
                return at959.fail("unknown field");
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
    for (k960, x961) in v.as_object().into_iter().flatten() {
        let at962 = &At::Key(at, k960);
        match k960.as_str() {
            "node" => {
                check_node_record(x961, at962)?;
            }
            "ends" => {
                refuse(!(is_integer(x961)), at962, "not integer")?;
                refuse(below(x961, 0), at962, "below 0")?;
            }
            "restores" => {
                refuse(!(is_integer(x961)), at962, "not integer")?;
                refuse(below(x961, 0), at962, "below 0")?;
            }
            "pending" => {
                refuse(!(is_integer(x961)), at962, "not integer")?;
                refuse(below(x961, 0), at962, "below 0")?;
            }
            _ => {
                return at962.fail("unknown field");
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
    for (k963, x964) in v.as_object().into_iter().flatten() {
        let at965 = &At::Key(at, k963);
        match k963.as_str() {
            "mutation" => {
                check_node_mutation_request(x964, at965)?;
            }
            "execution_id" => {
                check_execution_id(x964, at965)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x964, at965)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x964, at965)?;
            }
            "source" => {
                check_authorized_artifact_descriptor(x964, at965)?;
            }
            _ => {
                return at965.fail("unknown field");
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
    for (k966, x967) in v.as_object().into_iter().flatten() {
        let at968 = &At::Key(at, k966);
        match k966.as_str() {
            "operation_id" => {
                check_operation_id(x967, at968)?;
            }
            "blocks" => {
                refuse(!(is_integer(x967)), at968, "not integer")?;
                refuse(below(x967, 0), at968, "below 0")?;
            }
            "installs_revision" => {
                refuse(!(is_integer(x967)), at968, "not integer")?;
                refuse(below(x967, 1), at968, "below 1")?;
            }
            _ => {
                return at968.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_rootfs_checkpoint_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "mutation"), at, "missing field mutation")?;
    for (k969, x970) in v.as_object().into_iter().flatten() {
        let at971 = &At::Key(at, k969);
        match k969.as_str() {
            "mutation" => {
                check_node_mutation_request(x970, at971)?;
            }
            _ => {
                return at971.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_run_fence(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenancy"), at, "missing field tenancy")?;
    refuse(missing(v, "execution_id"), at, "missing field execution_id")?;
    for (k972, x973) in v.as_object().into_iter().flatten() {
        let at974 = &At::Key(at, k972);
        match k972.as_str() {
            "tenancy" => {
                check_tenancy(x973, at974)?;
            }
            "execution_id" => {
                check_execution_id(x973, at974)?;
            }
            _ => {
                return at974.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_exports(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "exports"), at, "missing field exports")?;
    for (k975, x976) in v.as_object().into_iter().flatten() {
        let at977 = &At::Key(at, k975);
        match k975.as_str() {
            "export_path" => {
                refuse(!(x976.is_string()), at977, "not string")?;
                refuse(chars_below(x976, 2), at977, "shorter than 2 characters")?;
                refuse(
                    chars_above(x976, 4096),
                    at977,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x976.is_array()), at977, "not array")?;
                refuse(items_above(x976, 16), at977, "more than 16 items")?;
                for (i, x978) in x976.as_array().into_iter().flatten().enumerate() {
                    let at979 = &At::Index(at977, i);
                    check_node_export(x978, at979)?;
                }
            }
            _ => {
                return at977.fail("unknown field");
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
    for (k980, x981) in v.as_object().into_iter().flatten() {
        let at982 = &At::Key(at, k980);
        match k980.as_str() {
            "mutation" => {
                check_node_mutation_request(x981, at982)?;
            }
            "labels" => {
                refuse(!(x981.is_object()), at982, "not object")?;
                for (k983, x984) in x981.as_object().into_iter().flatten() {
                    let at985 = &At::Key(at982, k983);
                    refuse(!(x984.is_string()), at985, "not string")?;
                }
            }
            "lifecycle" => {
                check_lifecycle_policy(x981, at982)?;
            }
            _ => {
                return at982.fail("unknown field");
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
    for (k986, x987) in v.as_object().into_iter().flatten() {
        let at988 = &At::Key(at, k986);
        match k986.as_str() {
            "tenant_id" => {
                check_tenant_id(x987, at988)?;
            }
            "cursor" => {
                refuse(
                    !(x987.is_string() || x987.is_null()),
                    at988,
                    "not string or null",
                )?;
            }
            "limit" => {
                refuse(!(is_integer(x987)), at988, "not integer")?;
                refuse(below(x987, 1), at988, "below 1")?;
                refuse(above(x987, 1000), at988, "above 1000")?;
            }
            "labels" => {
                refuse(!(x987.is_object()), at988, "not object")?;
                refuse(fields_above(x987, 16), at988, "more than 16 fields")?;
                for (k989, x990) in x987.as_object().into_iter().flatten() {
                    let at991 = &At::Key(at988, k989);
                    refuse(!(x990.is_string()), at991, "not string")?;
                }
            }
            "states" => {
                refuse(!(x987.is_array()), at988, "not array")?;
                refuse(items_above(x987, 32), at988, "more than 32 items")?;
                for (i, x992) in x987.as_array().into_iter().flatten().enumerate() {
                    let at993 = &At::Index(at988, i);
                    check_node_sandbox_lifecycle(x992, at993)?;
                }
            }
            _ => {
                return at988.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_sandbox_query_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "next_cursor"), at, "missing field next_cursor")?;
    for (k994, x995) in v.as_object().into_iter().flatten() {
        let at996 = &At::Key(at, k994);
        match k994.as_str() {
            "sandboxes" => {
                refuse(!(x995.is_array()), at996, "not array")?;
                for (i, x997) in x995.as_array().into_iter().flatten().enumerate() {
                    let at998 = &At::Index(at996, i);
                    check_node_sandbox_record(x997, at998)?;
                }
            }
            "next_cursor" => {
                refuse(
                    !(x995.is_string() || x995.is_null()),
                    at996,
                    "not string or null",
                )?;
            }
            _ => {
                return at996.fail("unknown field");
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
    for (k999, x1000) in v.as_object().into_iter().flatten() {
        let at1001 = &At::Key(at, k999);
        match k999.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1000, at1001)?;
            }
            "execution_id" => {
                let matched = usize::from(check_execution_id(x1000, at1001).is_ok())
                    + usize::from(x1000.is_null());
                refuse(
                    matched != 1,
                    at1001,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "tenant_id" => {
                check_tenant_id(x1000, at1001)?;
            }
            "template_ref" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
            }
            "tools_image" => {
                check_node_image_digest(x1000, at1001)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x1000, at1001)?;
            }
            "backend" => {
                check_node_backend(x1000, at1001)?;
            }
            "cpu_template" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 1), at1001, "shorter than 1 characters")?;
            }
            "state" => {
                check_node_sandbox_lifecycle(x1000, at1001)?;
            }
            "tenancy" => {
                check_tenancy(x1000, at1001)?;
            }
            "owner" => {
                check_node_instance_key(x1000, at1001)?;
            }
            "seq" => {
                check_node_sequence(x1000, at1001)?;
            }
            "resources" => {
                check_resource_request(x1000, at1001)?;
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1000)), at1001, "not integer")?;
                refuse(below(x1000, 1), at1001, "below 1")?;
                refuse(above(x1000, 32), at1001, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1000, at1001)?;
            }
            "class" => {
                check_sandbox_class(x1000, at1001)?;
            }
            "limits" => {
                check_sandbox_limits(x1000, at1001)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1000, at1001)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x1000, at1001)?;
            }
            "idle_reclaim" => {
                check_sandbox_idle_reclaim_request(x1000, at1001)?;
            }
            "labels" => {
                refuse(!(x1000.is_object()), at1001, "not object")?;
                for (k1002, x1003) in x1000.as_object().into_iter().flatten() {
                    let at1004 = &At::Key(at1001, k1002);
                    refuse(!(x1003.is_string()), at1004, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1000, at1001)?;
            }
            "effective_network" => {
                check_node_effective_network(x1000, at1001)?;
            }
            "pause_kind" => {
                let matched = usize::from(check_pause_kind(x1000, at1001).is_ok())
                    + usize::from(x1000.is_null());
                refuse(
                    matched != 1,
                    at1001,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "resume_mode" => {
                let matched = usize::from(check_resume_mode(x1000, at1001).is_ok())
                    + usize::from(x1000.is_null());
                refuse(
                    matched != 1,
                    at1001,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "checkpoint_artifact_id" => {
                let matched = usize::from(check_artifact_id(x1000, at1001).is_ok())
                    + usize::from(x1000.is_null());
                refuse(
                    matched != 1,
                    at1001,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_base" => {
                check_artifact_id(x1000, at1001)?;
            }
            "application_start" => {
                check_application_start(x1000, at1001)?;
            }
            "warm_key" => {
                check_warm_key(x1000, at1001)?;
            }
            "end_reason" => {
                check_sandbox_end_reason(x1000, at1001)?;
            }
            "ended_here" => {
                refuse(!(x1000.is_boolean()), at1001, "not boolean")?;
            }
            "archive_in_flight" => {
                refuse(!(x1000.is_boolean()), at1001, "not boolean")?;
            }
            "mounts" => {
                refuse(!(x1000.is_array()), at1001, "not array")?;
                refuse(items_above(x1000, 64), at1001, "more than 64 items")?;
                for (i, x1005) in x1000.as_array().into_iter().flatten().enumerate() {
                    let at1006 = &At::Index(at1001, i);
                    check_node_mount_declaration(x1005, at1006)?;
                }
            }
            "kept_versions" => {
                check_node_kept_versions(x1000, at1001)?;
            }
            "live_fs" => {
                check_node_live_fs(x1000, at1001)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1000.is_array()), at1001, "not array")?;
                refuse(items_above(x1000, 8), at1001, "more than 8 items")?;
                for (i, x1007) in x1000.as_array().into_iter().flatten().enumerate() {
                    let at1008 = &At::Index(at1001, i);
                    check_node_toolkit_mount(x1007, at1008)?;
                }
            }
            "export_path" => {
                refuse(!(x1000.is_string()), at1001, "not string")?;
                refuse(chars_below(x1000, 2), at1001, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1000, 4096),
                    at1001,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1000.is_array()), at1001, "not array")?;
                refuse(items_above(x1000, 16), at1001, "more than 16 items")?;
                for (i, x1009) in x1000.as_array().into_iter().flatten().enumerate() {
                    let at1010 = &At::Index(at1001, i);
                    check_node_export(x1009, at1010)?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1000, at1001)?;
            }
            "replicated_at" => {
                refuse(!(is_integer(x1000)), at1001, "not integer")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1000)), at1001, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1000)), at1001, "not integer")?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1000)), at1001, "not integer")?;
            }
            _ => {
                return at1001.fail("unknown field");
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
    for (k1011, x1012) in v.as_object().into_iter().flatten() {
        let at1013 = &At::Key(at, k1011);
        match k1011.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1012, at1013)?;
            }
            "ended" => {
                refuse(!(x1012.is_boolean()), at1013, "not boolean")?;
            }
            _ => {
                return at1013.fail("unknown field");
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
    for (k1014, x1015) in v.as_object().into_iter().flatten() {
        let at1016 = &At::Key(at, k1014);
        match k1014.as_str() {
            "restart_application" => {
                refuse(!(x1015.is_boolean()), at1016, "not boolean")?;
            }
            "env" => {
                refuse(!(x1015.is_object()), at1016, "not object")?;
                refuse(fields_above(x1015, 128), at1016, "more than 128 fields")?;
                for (k1017, x1018) in x1015.as_object().into_iter().flatten() {
                    let at1019 = &At::Key(at1016, k1017);
                    refuse(!(x1018.is_string()), at1019, "not string")?;
                    refuse(
                        chars_above(x1018, 32768),
                        at1019,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "budget_ms" => {
                refuse(!(is_integer(x1015)), at1016, "not integer")?;
                refuse(below(x1015, 1), at1016, "below 1")?;
            }
            "request_id" => {
                refuse(!(x1015.is_string()), at1016, "not string")?;
                refuse(!fits(&RE_4, x1015), at1016, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_instance" => {
                check_node_instance_key(x1015, at1016)?;
            }
            "operation_id" => {
                check_operation_id(x1015, at1016)?;
            }
            "tenant_id" => {
                check_tenant_id(x1015, at1016)?;
            }
            "key" => {
                check_warm_key(x1015, at1016)?;
            }
            "resources" => {
                check_resource_request(x1015, at1016)?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1015, at1016)?;
            }
            "network" => {
                check_node_network_input(x1015, at1016)?;
            }
            "labels" => {
                refuse(!(x1015.is_object()), at1016, "not object")?;
                for (k1020, x1021) in x1015.as_object().into_iter().flatten() {
                    let at1022 = &At::Key(at1016, k1020);
                    refuse(!(x1021.is_string()), at1022, "not string")?;
                }
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1015, at1016)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1015, at1016)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x1015, at1016)?;
            }
            "idle_reclaim" => {
                check_sandbox_idle_reclaim_request(x1015, at1016)?;
            }
            "mounts" => {
                refuse(!(x1015.is_array()), at1016, "not array")?;
                refuse(items_above(x1015, 16), at1016, "more than 16 items")?;
                for (i, x1023) in x1015.as_array().into_iter().flatten().enumerate() {
                    let at1024 = &At::Index(at1016, i);
                    check_node_mount_declaration(x1023, at1024)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1015, at1016)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1015.is_array()), at1016, "not array")?;
                refuse(items_above(x1015, 8), at1016, "more than 8 items")?;
                for (i, x1025) in x1015.as_array().into_iter().flatten().enumerate() {
                    let at1026 = &At::Index(at1016, i);
                    check_node_toolkit_mount(x1025, at1026)?;
                }
            }
            "export_path" => {
                refuse(!(x1015.is_string()), at1016, "not string")?;
                refuse(chars_below(x1015, 2), at1016, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1015, 4096),
                    at1016,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1016.fail("unknown field");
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
    for (k1027, x1028) in v.as_object().into_iter().flatten() {
        let at1029 = &At::Key(at, k1027);
        match k1027.as_str() {
            "outcome" => {
                check_node_take_outcome(x1028, at1029)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x1028, at1029).is_ok())
                    + usize::from(x1028.is_null());
                refuse(
                    matched != 1,
                    at1029,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "stock" => {
                check_node_take_lost_stock(x1028, at1029)?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1028, at1029).is_ok())
                    + usize::from(x1028.is_null());
                refuse(
                    matched != 1,
                    at1029,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1029.fail("unknown field");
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
    for (k1030, x1031) in v.as_object().into_iter().flatten() {
        let at1032 = &At::Key(at, k1030);
        match k1030.as_str() {
            "mutation" => {
                check_node_mutation_request(x1031, at1032)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x1031, at1032)?;
            }
            "workload" => {
                check_node_workload(x1031, at1032)?;
            }
            "resources" => {
                check_resource_request(x1031, at1032)?;
            }
            "artifact_id" => {
                check_artifact_id(x1031, at1032)?;
            }
            "class" => {
                let matched = usize::from(check_node_class(x1031, at1032).is_ok())
                    + usize::from(x1031.is_null());
                refuse(
                    matched != 1,
                    at1032,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "memory_compression" => {
                check_memory_compression(x1031, at1032)?;
            }
            "hydrate" => {
                refuse(!(x1031.is_boolean()), at1032, "not boolean")?;
            }
            _ => {
                return at1032.fail("unknown field");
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
    for (k1033, x1034) in v.as_object().into_iter().flatten() {
        let at1035 = &At::Key(at, k1033);
        match k1033.as_str() {
            "mutation" => {
                check_node_mutation_request(x1034, at1035)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x1034, at1035)?;
            }
            "object_compression" => {
                check_object_compression(x1034, at1035)?;
            }
            "origin" => {
                refuse(!(x1034.is_string()), at1035, "not string")?;
                refuse(chars_below(x1034, 1), at1035, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1034, 128),
                    at1035,
                    "longer than 128 characters",
                )?;
            }
            "source" => {
                check_registered_template_ref(x1034, at1035)?;
            }
            "startup" => {
                check_node_publish_startup(x1034, at1035)?;
            }
            "drop_page_cache" => {
                refuse(!(x1034.is_boolean()), at1035, "not boolean")?;
            }
            _ => {
                return at1035.fail("unknown field");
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
    for (k1036, x1037) in v.as_object().into_iter().flatten() {
        let at1038 = &At::Key(at, k1036);
        match k1036.as_str() {
            "manifest_digest" => {
                check_manifest_digest(x1037, at1038)?;
            }
            "manifest" => {
                refuse(!(x1037.is_object()), at1038, "not object")?;
            }
            "lower_manifests" => {
                refuse(!(x1037.is_array()), at1038, "not array")?;
                refuse(items_above(x1037, 5), at1038, "more than 5 items")?;
                for (i, x1039) in x1037.as_array().into_iter().flatten().enumerate() {
                    let at1040 = &At::Index(at1038, i);
                    refuse(!(x1039.is_object()), at1040, "not object")?;
                }
            }
            "images" => {
                refuse(!(x1037.is_array()), at1038, "not array")?;
                refuse(items_below(x1037, 1), at1038, "fewer than 1 items")?;
                refuse(items_above(x1037, 6), at1038, "more than 6 items")?;
                for (i, x1041) in x1037.as_array().into_iter().flatten().enumerate() {
                    let at1042 = &At::Index(at1038, i);
                    check_published_image(x1041, at1042)?;
                }
            }
            "tools_drive_digest" => {
                refuse(!(x1037.is_string()), at1038, "not string")?;
                refuse(
                    !fits(&RE_3, x1037),
                    at1038,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "copies" => {
                refuse(!(x1037.is_array()), at1038, "not array")?;
                refuse(items_above(x1037, 4096), at1038, "more than 4096 items")?;
                for (i, x1043) in x1037.as_array().into_iter().flatten().enumerate() {
                    let at1044 = &At::Index(at1038, i);
                    check_object_copy_ref(x1043, at1044)?;
                }
            }
            "durable_location" => {
                refuse(!(x1037.is_string()), at1038, "not string")?;
                refuse(chars_below(x1037, 1), at1038, "shorter than 1 characters")?;
            }
            "virtual_size" => {
                refuse(!(is_integer(x1037)), at1038, "not integer")?;
                refuse(below(x1037, 0), at1038, "below 0")?;
            }
            "startup" => {
                check_sealed_artifact_descriptor(x1037, at1038)?;
            }
            "source_disk_swept" => {
                refuse(!(x1037.is_boolean()), at1038, "not boolean")?;
            }
            _ => {
                return at1038.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_build(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "state"), at, "missing field state")?;
    for (k1045, x1046) in v.as_object().into_iter().flatten() {
        let at1047 = &At::Key(at, k1045);
        match k1045.as_str() {
            "operation_id" => {
                check_operation_id(x1046, at1047)?;
            }
            "state" => {
                check_node_toolkit_build_state(x1046, at1047)?;
            }
            "digest" => {
                check_node_image_digest(x1046, at1047)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1046)), at1047, "not integer")?;
                refuse(below(x1046, 1), at1047, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1046, at1047)?;
            }
            "origin" => {
                refuse(!(x1046.is_string()), at1047, "not string")?;
                refuse(chars_below(x1046, 1), at1047, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1046, 256),
                    at1047,
                    "longer than 256 characters",
                )?;
            }
            "error" => {
                refuse(!(x1046.is_string()), at1047, "not string")?;
                refuse(
                    chars_above(x1046, 4096),
                    at1047,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1047.fail("unknown field");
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
    for (k1048, x1049) in v.as_object().into_iter().flatten() {
        let at1050 = &At::Key(at, k1048);
        match k1048.as_str() {
            "operation_id" => {
                check_operation_id(x1049, at1050)?;
            }
            "toolkit" => {
                check_artifact_id(x1049, at1050)?;
            }
            "tenant_id" => {
                check_tenant_id(x1049, at1050)?;
            }
            "source" => {
                check_node_toolkit_source(x1049, at1050)?;
            }
            "format" => {
                check_node_toolkit_format(x1049, at1050)?;
            }
            "extract" => {
                refuse(!(x1049.is_boolean()), at1050, "not boolean")?;
            }
            "owner" => {
                check_node_toolkit_owner(x1049, at1050)?;
            }
            "max_image_bytes" => {
                refuse(!(is_integer(x1049)), at1050, "not integer")?;
                refuse(below(x1049, 4096), at1050, "below 4096")?;
            }
            "deadline_ms" => {
                refuse(!(is_integer(x1049)), at1050, "not integer")?;
                refuse(below(x1049, 0), at1050, "below 0")?;
            }
            "allowed_hosts" => {
                refuse(!(x1049.is_array()), at1050, "not array")?;
                refuse(items_above(x1049, 256), at1050, "more than 256 items")?;
                for (i, x1051) in x1049.as_array().into_iter().flatten().enumerate() {
                    let at1052 = &At::Index(at1050, i);
                    refuse(!(x1051.is_string()), at1052, "not string")?;
                    refuse(chars_below(x1051, 1), at1052, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1051, 253),
                        at1052,
                        "longer than 253 characters",
                    )?;
                }
            }
            _ => {
                return at1050.fail("unknown field");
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
    for (k1053, x1054) in v.as_object().into_iter().flatten() {
        let at1055 = &At::Key(at, k1053);
        match k1053.as_str() {
            "toolkit" => {
                check_artifact_id(x1054, at1055)?;
            }
            "digest" => {
                check_node_image_digest(x1054, at1055)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1054)), at1055, "not integer")?;
                refuse(below(x1054, 1), at1055, "below 1")?;
            }
            "path" => {
                refuse(!(x1054.is_string()), at1055, "not string")?;
                refuse(chars_below(x1054, 2), at1055, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1054, 4096),
                    at1055,
                    "longer than 4096 characters",
                )?;
            }
            "mode" => {
                check_node_toolkit_mount_mode(x1054, at1055)?;
            }
            "index" => {
                refuse(!(is_integer(x1054)), at1055, "not integer")?;
                refuse(below(x1054, 0), at1055, "below 0")?;
                refuse(above(x1054, 23), at1055, "above 23")?;
            }
            "copy" => {
                refuse(!(x1054.is_string()), at1055, "not string")?;
                refuse(!fits(&RE_4, x1054), at1055, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1055.fail("unknown field");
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
    for (k1056, x1057) in v.as_object().into_iter().flatten() {
        let at1058 = &At::Key(at, k1056);
        match k1056.as_str() {
            "uid" => {
                refuse(!(is_integer(x1057)), at1058, "not integer")?;
                refuse(below(x1057, 0), at1058, "below 0")?;
                refuse(above(x1057, 4294967294), at1058, "above 4294967294")?;
            }
            "gid" => {
                refuse(!(is_integer(x1057)), at1058, "not integer")?;
                refuse(below(x1057, 0), at1058, "below 0")?;
                refuse(above(x1057, 4294967294), at1058, "above 4294967294")?;
            }
            _ => {
                return at1058.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "url"), at, "missing field url")?;
    for (k1059, x1060) in v.as_object().into_iter().flatten() {
        let at1061 = &At::Key(at, k1059);
        match k1059.as_str() {
            "url" => {
                refuse(!(x1060.is_string()), at1061, "not string")?;
                refuse(chars_below(x1060, 8), at1061, "shorter than 8 characters")?;
                refuse(
                    chars_above(x1060, 4096),
                    at1061,
                    "longer than 4096 characters",
                )?;
            }
            "endpoint" => {
                refuse(!(x1060.is_string()), at1061, "not string")?;
                refuse(chars_below(x1060, 8), at1061, "shorter than 8 characters")?;
                refuse(
                    chars_above(x1060, 1024),
                    at1061,
                    "longer than 1024 characters",
                )?;
            }
            "region" => {
                refuse(!(x1060.is_string()), at1061, "not string")?;
                refuse(chars_below(x1060, 1), at1061, "shorter than 1 characters")?;
                refuse(chars_above(x1060, 64), at1061, "longer than 64 characters")?;
            }
            "access_key_id" => {
                refuse(!(x1060.is_string()), at1061, "not string")?;
                refuse(chars_below(x1060, 1), at1061, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1060, 256),
                    at1061,
                    "longer than 256 characters",
                )?;
            }
            "secret_access_key" => {
                refuse(!(x1060.is_string()), at1061, "not string")?;
                refuse(chars_below(x1060, 1), at1061, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1060, 1024),
                    at1061,
                    "longer than 1024 characters",
                )?;
            }
            "session_token" => {
                refuse(!(x1060.is_string()), at1061, "not string")?;
                refuse(chars_below(x1060, 1), at1061, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1060, 4096),
                    at1061,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1061.fail("unknown field");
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
    for (k1062, x1063) in v.as_object().into_iter().flatten() {
        let at1064 = &At::Key(at, k1062);
        match k1062.as_str() {
            "mutation" => {
                check_node_mutation_request(x1063, at1064)?;
            }
            "expected_instance" => {
                check_node_instance_key(x1063, at1064)?;
            }
            "run" => {
                check_node_run_fence(x1063, at1064)?;
            }
            "update" => {
                check_update_environment_request(x1063, at1064)?;
            }
            _ => {
                return at1064.fail("unknown field");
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
    for (k1065, x1066) in v.as_object().into_iter().flatten() {
        let at1067 = &At::Key(at, k1065);
        match k1065.as_str() {
            "mutation" => {
                check_node_mutation_request(x1066, at1067)?;
            }
            "expected_instance" => {
                check_node_instance_key(x1066, at1067)?;
            }
            "run" => {
                check_node_run_fence(x1066, at1067)?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1066)), at1067, "not integer")?;
                refuse(below(x1066, 1), at1067, "below 1")?;
            }
            "network" => {
                check_node_network_input(x1066, at1067)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x1066)), at1067, "not integer")?;
                refuse(below(x1066, 1), at1067, "below 1")?;
                refuse(above(x1066, 30000), at1067, "above 30000")?;
            }
            _ => {
                return at1067.fail("unknown field");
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
    for (k1068, x1069) in v.as_object().into_iter().flatten() {
        let at1070 = &At::Key(at, k1068);
        match k1068.as_str() {
            "tenant_id" => {
                check_tenant_id(x1069, at1070)?;
            }
            "sandbox_id" => {
                check_sandbox_id(x1069, at1070)?;
            }
            _ => {
                return at1070.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_kill_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    refuse(missing(v, "sandbox"), at, "missing field sandbox")?;
    for (k1071, x1072) in v.as_object().into_iter().flatten() {
        let at1073 = &At::Key(at, k1071);
        match k1071.as_str() {
            "outcome" => {
                check_node_warm_kill_outcome(x1072, at1073)?;
            }
            "sandbox" => {
                let matched = usize::from(check_node_sandbox_record(x1072, at1073).is_ok())
                    + usize::from(x1072.is_null());
                refuse(
                    matched != 1,
                    at1073,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1073.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1074, x1075) in v.as_object().into_iter().flatten() {
        let at1076 = &At::Key(at, k1074);
        match k1074.as_str() {
            "tenant_id" => {
                check_tenant_id(x1075, at1076)?;
            }
            "key" => {
                check_warm_key(x1075, at1076)?;
            }
            _ => {
                return at1076.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_list_response(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1077, x1078) in v.as_object().into_iter().flatten() {
        let at1079 = &At::Key(at, k1077);
        match k1077.as_str() {
            "sandboxes" => {
                refuse(!(x1078.is_array()), at1079, "not array")?;
                refuse(items_above(x1078, 1024), at1079, "more than 1024 items")?;
                for (i, x1080) in x1078.as_array().into_iter().flatten().enumerate() {
                    let at1081 = &At::Index(at1079, i);
                    check_node_warm_listed(x1080, at1081)?;
                }
            }
            "truncated" => {
                refuse(!(x1078.is_boolean()), at1079, "not boolean")?;
            }
            _ => {
                return at1079.fail("unknown field");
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
    for (k1082, x1083) in v.as_object().into_iter().flatten() {
        let at1084 = &At::Key(at, k1082);
        match k1082.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1083, at1084)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1083)), at1084, "not integer")?;
                refuse(below(x1083, 0), at1084, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1083.is_boolean()), at1084, "not boolean")?;
            }
            _ => {
                return at1084.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_warm_spec(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1085, x1086) in v.as_object().into_iter().flatten() {
        let at1087 = &At::Key(at, k1085);
        match k1085.as_str() {
            "key" => {
                check_warm_key(x1086, at1087)?;
            }
            "frozen" => {
                refuse(!(x1086.is_boolean()), at1087, "not boolean")?;
            }
            "network_open" => {
                refuse(!(x1086.is_boolean()), at1087, "not boolean")?;
            }
            _ => {
                return at1087.fail("unknown field");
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
    for (k1088, x1089) in v.as_object().into_iter().flatten() {
        let at1090 = &At::Key(at, k1088);
        match k1088.as_str() {
            "epoch" => {
                check_feed_epoch(x1089, at1090)?;
            }
            "reset" => {
                refuse(!(x1089.is_boolean()), at1090, "not boolean")?;
            }
            "more" => {
                refuse(!(x1089.is_boolean()), at1090, "not boolean")?;
            }
            "requested_after" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "current_revision" => {
                refuse(!(is_integer(x1089)), at1090, "not integer")?;
                refuse(below(x1089, 0), at1090, "below 0")?;
            }
            "events" => {
                refuse(!(x1089.is_array()), at1090, "not array")?;
                for (i, x1091) in x1089.as_array().into_iter().flatten().enumerate() {
                    let at1092 = &At::Index(at1090, i);
                    check_node_watch_event(x1091, at1092)?;
                }
            }
            _ => {
                return at1090.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_node_watch_event(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "revision"), at, "missing field revision")?;
    refuse(missing(v, "node"), at, "missing field node")?;
    for (k1093, x1094) in v.as_object().into_iter().flatten() {
        let at1095 = &At::Key(at, k1093);
        match k1093.as_str() {
            "revision" => {
                refuse(!(is_integer(x1094)), at1095, "not integer")?;
                refuse(below(x1094, 1), at1095, "below 1")?;
            }
            "node" => {
                check_node_record(x1094, at1095)?;
            }
            _ => {
                return at1095.fail("unknown field");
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
    for (k1096, x1097) in v.as_object().into_iter().flatten() {
        let at1098 = &At::Key(at, k1096);
        match k1096.as_str() {
            "restart_application" => {
                refuse(!(x1097.is_boolean()), at1098, "not boolean")?;
            }
            "tenant_id" => {
                check_tenant_id(x1097, at1098)?;
            }
            "start" => {
                check_node_start(x1097, at1098)?;
            }
            "budget_ms" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 1), at1098, "below 1")?;
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1097, at1098)?;
            }
            "network" => {
                check_node_network_input(x1097, at1098)?;
            }
            "labels" => {
                refuse(!(x1097.is_object()), at1098, "not object")?;
                for (k1099, x1100) in x1097.as_object().into_iter().flatten() {
                    let at1101 = &At::Key(at1098, k1099);
                    refuse(!(x1100.is_string()), at1101, "not string")?;
                }
            }
            "class" => {
                check_sandbox_class(x1097, at1098)?;
            }
            "limits" => {
                check_sandbox_limits(x1097, at1098)?;
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1097, at1098)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x1097, at1098)?;
            }
            "idle_reclaim" => {
                check_sandbox_idle_reclaim_request(x1097, at1098)?;
            }
            "remote_memory" => {
                refuse(!(x1097.is_array()), at1098, "not array")?;
                refuse(items_above(x1097, 1), at1098, "more than 1 items")?;
                refuse(!unique(x1097), at1098, "items repeat")?;
                for (i, x1102) in x1097.as_array().into_iter().flatten().enumerate() {
                    let at1103 = &At::Index(at1098, i);
                    check_remote_memory_backend(x1102, at1103)?;
                }
            }
            "rootfs" => {
                check_rootfs_realizations(x1097, at1098)?;
            }
            "archive_target" => {
                check_archive_target(x1097, at1098)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1097)), at1098, "not integer")?;
                refuse(below(x1097, 0), at1098, "below 0")?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1097, at1098)?;
            }
            "env" => {
                refuse(!(x1097.is_object()), at1098, "not object")?;
                refuse(fields_above(x1097, 128), at1098, "more than 128 fields")?;
                for (k1104, x1105) in x1097.as_object().into_iter().flatten() {
                    let at1106 = &At::Key(at1098, k1104);
                    refuse(!(x1105.is_string()), at1106, "not string")?;
                    refuse(
                        chars_above(x1105, 32768),
                        at1106,
                        "longer than 32768 characters",
                    )?;
                }
            }
            _ => {
                return at1098.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_nodes_heard(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "nodes"), at, "missing field nodes")?;
    for (k1107, x1108) in v.as_object().into_iter().flatten() {
        let at1109 = &At::Key(at, k1107);
        match k1107.as_str() {
            "nodes" => {
                refuse(!(x1108.is_array()), at1109, "not array")?;
                for (i, x1110) in x1108.as_array().into_iter().flatten().enumerate() {
                    let at1111 = &At::Index(at1109, i);
                    check_node_heard(x1110, at1111)?;
                }
            }
            _ => {
                return at1109.fail("unknown field");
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
    for (k1112, x1113) in v.as_object().into_iter().flatten() {
        let at1114 = &At::Key(at, k1112);
        match k1112.as_str() {
            "name" => {
                check_origin_object_name(x1113, at1114)?;
            }
            "copy" => {
                check_copy_id(x1113, at1114)?;
            }
            "new" => {
                refuse(!(x1113.is_boolean()), at1114, "not boolean")?;
            }
            _ => {
                return at1114.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "reached"), at, "missing field reached")?;
    for (k1115, x1116) in v.as_object().into_iter().flatten() {
        let at1117 = &At::Key(at, k1115);
        match k1115.as_str() {
            "reached" => {
                refuse(!(x1116.is_array()), at1117, "not array")?;
                for (i, x1118) in x1116.as_array().into_iter().flatten().enumerate() {
                    let at1119 = &At::Index(at1117, i);
                    check_origin_object_key(x1118, at1119)?;
                }
            }
            _ => {
                return at1117.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_object_reach_query(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1120, x1121) in v.as_object().into_iter().flatten() {
        let at1122 = &At::Key(at, k1120);
        match k1120.as_str() {
            "keys" => {
                refuse(!(x1121.is_array()), at1122, "not array")?;
                refuse(items_above(x1121, 1000), at1122, "more than 1000 items")?;
                for (i, x1123) in x1121.as_array().into_iter().flatten().enumerate() {
                    let at1124 = &At::Index(at1122, i);
                    check_origin_object_key(x1123, at1124)?;
                }
            }
            _ => {
                return at1122.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_changes(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operations"), at, "missing field operations")?;
    for (k1125, x1126) in v.as_object().into_iter().flatten() {
        let at1127 = &At::Key(at, k1125);
        match k1125.as_str() {
            "operations" => {
                refuse(!(x1126.is_array()), at1127, "not array")?;
                for (i, x1128) in x1126.as_array().into_iter().flatten().enumerate() {
                    let at1129 = &At::Index(at1127, i);
                    check_internal_operation_view(x1128, at1129)?;
                }
            }
            _ => {
                return at1127.fail("unknown field");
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
    for (k1130, x1131) in v.as_object().into_iter().flatten() {
        let at1132 = &At::Key(at, k1130);
        match k1130.as_str() {
            "operation_id" => {
                check_operation_id(x1131, at1132)?;
            }
            "tenant_id" => {
                check_tenant_id(x1131, at1132)?;
            }
            "idempotency_key" => {
                refuse(!(x1131.is_string()), at1132, "not string")?;
                refuse(chars_below(x1131, 1), at1132, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1131, 256),
                    at1132,
                    "longer than 256 characters",
                )?;
            }
            "request_digest" => {
                check_manifest_digest(x1131, at1132)?;
            }
            "sandbox_id" => {
                let matched = usize::from(check_sandbox_id(x1131, at1132).is_ok())
                    + usize::from(x1131.is_null());
                refuse(
                    matched != 1,
                    at1132,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "kind" => {
                check_operation_kind(x1131, at1132)?;
            }
            "requested_completion" => {
                check_requested_completion(x1131, at1132)?;
            }
            "coordinator_plan" => {
                let matched = usize::from(check_coordinator_plan(x1131, at1132).is_ok())
                    + usize::from(x1131.is_null());
                refuse(
                    matched != 1,
                    at1132,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "artifact_stage" => {
                let matched = usize::from(check_artifact_stage_request(x1131, at1132).is_ok())
                    + usize::from(x1131.is_null());
                refuse(
                    matched != 1,
                    at1132,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1131.is_array()), at1132, "not array")?;
                for (i, x1133) in x1131.as_array().into_iter().flatten().enumerate() {
                    let at1134 = &At::Index(at1132, i);
                    check_internal_operation_child(x1133, at1134)?;
                }
            }
            "deadline" => {
                refuse(!(is_integer(x1131)), at1132, "not integer")?;
            }
            _ => {
                return at1132.fail("unknown field");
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
    for (k1135, x1136) in v.as_object().into_iter().flatten() {
        let at1137 = &At::Key(at, k1135);
        match k1135.as_str() {
            "global_revision" => {
                refuse(!(is_integer(x1136)), at1137, "not integer")?;
                refuse(below(x1136, 1), at1137, "below 1")?;
            }
            "operation" => {
                check_internal_operation_view(x1136, at1137)?;
            }
            _ => {
                return at1137.fail("unknown field");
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
    for (k1138, x1139) in v.as_object().into_iter().flatten() {
        let at1140 = &At::Key(at, k1138);
        match k1138.as_str() {
            "current_revision" => {
                refuse(!(is_integer(x1139)), at1140, "not integer")?;
                refuse(below(x1139, 0), at1140, "below 0")?;
            }
            "events" => {
                refuse(!(x1139.is_array()), at1140, "not array")?;
                for (i, x1141) in x1139.as_array().into_iter().flatten().enumerate() {
                    let at1142 = &At::Index(at1140, i);
                    check_operation_event(x1141, at1142)?;
                }
            }
            "next" => {
                refuse(
                    !(is_integer(x1139) || x1139.is_null()),
                    at1140,
                    "not integer or null",
                )?;
            }
            _ => {
                return at1140.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_failure_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "error"), at, "missing field error")?;
    for (k1143, x1144) in v.as_object().into_iter().flatten() {
        let at1145 = &At::Key(at, k1143);
        match k1143.as_str() {
            "error" => {
                check_internal_error(x1144, at1145)?;
            }
            "caller" => {
                check_node_instance_key(x1144, at1145)?;
            }
            _ => {
                return at1145.fail("unknown field");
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
    for (k1146, x1147) in v.as_object().into_iter().flatten() {
        let at1148 = &At::Key(at, k1146);
        match k1146.as_str() {
            "operation_id" => {
                check_operation_id(x1147, at1148)?;
            }
            "revision" => {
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

fn check_operation_lease(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "operation_id"), at, "missing field operation_id")?;
    refuse(missing(v, "granted"), at, "missing field granted")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    refuse(missing(v, "lease_until"), at, "missing field lease_until")?;
    for (k1149, x1150) in v.as_object().into_iter().flatten() {
        let at1151 = &At::Key(at, k1149);
        match k1149.as_str() {
            "operation_id" => {
                check_operation_id(x1150, at1151)?;
            }
            "granted" => {
                refuse(!(x1150.is_boolean()), at1151, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1150.is_string()), at1151, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1150)), at1151, "not integer")?;
                refuse(below(x1150, 1), at1151, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1150)), at1151, "not integer")?;
            }
            _ => {
                return at1151.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_operation_lease_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "holder"), at, "missing field holder")?;
    refuse(missing(v, "ttl_secs"), at, "missing field ttl_secs")?;
    for (k1152, x1153) in v.as_object().into_iter().flatten() {
        let at1154 = &At::Key(at, k1152);
        match k1152.as_str() {
            "holder" => {
                refuse(!(x1153.is_string()), at1154, "not string")?;
                refuse(chars_below(x1153, 1), at1154, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1153, 256),
                    at1154,
                    "longer than 256 characters",
                )?;
            }
            "ttl_secs" => {
                refuse(!(is_integer(x1153)), at1154, "not integer")?;
                refuse(below(x1153, 1), at1154, "below 1")?;
                refuse(above(x1153, 3600), at1154, "above 3600")?;
            }
            _ => {
                return at1154.fail("unknown field");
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
    for (k1155, x1156) in v.as_object().into_iter().flatten() {
        let at1157 = &At::Key(at, k1155);
        match k1155.as_str() {
            "operations" => {
                refuse(!(x1156.is_array()), at1157, "not array")?;
                refuse(items_above(x1156, 512), at1157, "more than 512 items")?;
                for (i, x1158) in x1156.as_array().into_iter().flatten().enumerate() {
                    let at1159 = &At::Index(at1157, i);
                    check_operation_known(x1158, at1159)?;
                }
            }
            _ => {
                return at1157.fail("unknown field");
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
    for (k1160, x1161) in v.as_object().into_iter().flatten() {
        let at1162 = &At::Key(at, k1160);
        match k1160.as_str() {
            "expected_revision" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 1), at1162, "below 1")?;
            }
            "holder" => {
                refuse(!(x1161.is_string()), at1162, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1161)), at1162, "not integer")?;
                refuse(below(x1161, 1), at1162, "below 1")?;
            }
            "status" => {
                check_operation_status(x1161, at1162)?;
            }
            "phase" => {
                check_operation_phase(x1161, at1162)?;
            }
            "artifact_progress" => {
                let matched = usize::from(check_artifact_progress(x1161, at1162).is_ok())
                    + usize::from(x1161.is_null());
                refuse(
                    matched != 1,
                    at1162,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "sandbox_progress" => {
                let matched = usize::from(check_sandbox_progress(x1161, at1162).is_ok())
                    + usize::from(x1161.is_null());
                refuse(
                    matched != 1,
                    at1162,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "children" => {
                refuse(!(x1161.is_array()), at1162, "not array")?;
                for (i, x1163) in x1161.as_array().into_iter().flatten().enumerate() {
                    let at1164 = &At::Index(at1162, i);
                    check_internal_operation_child(x1163, at1164)?;
                }
            }
            "result" => {
                refuse(
                    !(x1161.is_object() || x1161.is_null()),
                    at1162,
                    "not object or null",
                )?;
            }
            "error" => {
                let matched = usize::from(check_internal_error(x1161, at1162).is_ok())
                    + usize::from(x1161.is_null());
                refuse(
                    matched != 1,
                    at1162,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1162.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "copies"), at, "missing field copies")?;
    for (k1165, x1166) in v.as_object().into_iter().flatten() {
        let at1167 = &At::Key(at, k1165);
        match k1165.as_str() {
            "copies" => {
                refuse(!(x1166.is_array()), at1167, "not array")?;
                for (i, x1168) in x1166.as_array().into_iter().flatten().enumerate() {
                    let at1169 = &At::Index(at1167, i);
                    check_origin_copies_answer_copies_item(x1168, at1169)?;
                }
            }
            _ => {
                return at1167.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_answer_copies_item(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    refuse(missing(v, "copy"), at, "missing field copy")?;
    for (k1170, x1171) in v.as_object().into_iter().flatten() {
        let at1172 = &At::Key(at, k1170);
        match k1170.as_str() {
            "name" => {
                refuse(!(x1171.is_string()), at1172, "not string")?;
            }
            "copy" => {
                refuse(
                    !(x1171.is_string() || x1171.is_null()),
                    at1172,
                    "not string or null",
                )?;
            }
            _ => {
                return at1172.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_origin_copies_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "names"), at, "missing field names")?;
    for (k1173, x1174) in v.as_object().into_iter().flatten() {
        let at1175 = &At::Key(at, k1173);
        match k1173.as_str() {
            "names" => {
                refuse(!(x1174.is_array()), at1175, "not array")?;
                refuse(items_below(x1174, 1), at1175, "fewer than 1 items")?;
                refuse(items_above(x1174, 4096), at1175, "more than 4096 items")?;
                refuse(!unique(x1174), at1175, "items repeat")?;
                for (i, x1176) in x1174.as_array().into_iter().flatten().enumerate() {
                    let at1177 = &At::Index(at1175, i);
                    refuse(!(x1176.is_string()), at1177, "not string")?;
                    refuse(chars_below(x1176, 1), at1177, "shorter than 1 characters")?;
                }
            }
            _ => {
                return at1175.fail("unknown field");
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
    for (k1178, x1179) in v.as_object().into_iter().flatten() {
        let at1180 = &At::Key(at, k1178);
        match k1178.as_str() {
            "keys" => {
                refuse(!(x1179.is_array()), at1180, "not array")?;
                for (i, x1181) in x1179.as_array().into_iter().flatten().enumerate() {
                    let at1182 = &At::Index(at1180, i);
                    check_origin_copy_key(x1181, at1182)?;
                }
            }
            "next" => {
                let matched = usize::from(check_origin_copy_key(x1179, at1180).is_ok())
                    + usize::from(x1179.is_null());
                refuse(
                    matched != 1,
                    at1180,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1180.fail("unknown field");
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
    for (k1183, x1184) in v.as_object().into_iter().flatten() {
        let at1185 = &At::Key(at, k1183);
        match k1183.as_str() {
            "lost" => {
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

fn check_origin_missing_copies(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "keys"), at, "missing field keys")?;
    for (k1186, x1187) in v.as_object().into_iter().flatten() {
        let at1188 = &At::Key(at, k1186);
        match k1186.as_str() {
            "keys" => {
                refuse(!(x1187.is_array()), at1188, "not array")?;
                refuse(items_below(x1187, 1), at1188, "fewer than 1 items")?;
                refuse(items_above(x1187, 256), at1188, "more than 256 items")?;
                refuse(!unique(x1187), at1188, "items repeat")?;
                for (i, x1189) in x1187.as_array().into_iter().flatten().enumerate() {
                    let at1190 = &At::Index(at1188, i);
                    check_origin_copy_key(x1189, at1190)?;
                }
            }
            _ => {
                return at1188.fail("unknown field");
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
    for (k1191, x1192) in v.as_object().into_iter().flatten() {
        let at1193 = &At::Key(at, k1191);
        match k1191.as_str() {
            "root" => {
                check_blob_digest(x1192, at1193)?;
            }
            "holders" => {
                refuse(!(x1192.is_array()), at1193, "not array")?;
                refuse(items_below(x1192, 1), at1193, "fewer than 1 items")?;
                refuse(items_above(x1192, 16), at1193, "more than 16 items")?;
                refuse(!unique(x1192), at1193, "items repeat")?;
                for (i, x1194) in x1192.as_array().into_iter().flatten().enumerate() {
                    let at1195 = &At::Index(at1193, i);
                    check_node_instance_key(x1194, at1195)?;
                }
            }
            _ => {
                return at1193.fail("unknown field");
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
    for (k1196, x1197) in v.as_object().into_iter().flatten() {
        let at1198 = &At::Key(at, k1196);
        match k1196.as_str() {
            "instance" => {
                check_node_instance_key(x1197, at1198)?;
            }
            "endpoint_id" => {
                refuse(!(x1197.is_string()), at1198, "not string")?;
                refuse(chars_below(x1197, 1), at1198, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1197, 256),
                    at1198,
                    "longer than 256 characters",
                )?;
            }
            "direct_addresses" => {
                refuse(!(x1197.is_array()), at1198, "not array")?;
                refuse(items_above(x1197, 32), at1198, "more than 32 items")?;
                for (i, x1199) in x1197.as_array().into_iter().flatten().enumerate() {
                    let at1200 = &At::Index(at1198, i);
                    refuse(!(x1199.is_string()), at1200, "not string")?;
                }
            }
            _ => {
                return at1198.fail("unknown field");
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
    for (k1201, x1202) in v.as_object().into_iter().flatten() {
        let at1203 = &At::Key(at, k1201);
        match k1201.as_str() {
            "kind" => {
                refuse(!(x1202.is_string()), at1203, "not string")?;
                refuse(
                    !(matches!(x1202.as_str(), Some("pending"))),
                    at1203,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1202, at1203)?;
            }
            "tenancy" => {
                check_tenancy(x1202, at1203)?;
            }
            "operation_id" => {
                check_operation_id(x1202, at1203)?;
            }
            _ => {
                return at1203.fail("unknown field");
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
    for (k1204, x1205) in v.as_object().into_iter().flatten() {
        let at1206 = &At::Key(at, k1204);
        match k1204.as_str() {
            "artifact_id" => {
                check_artifact_id(x1205, at1206)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1205, at1206)?;
            }
            "source" => {
                check_node_instance_key(x1205, at1206)?;
            }
            "resume_mode" => {
                check_resume_mode(x1205, at1206)?;
            }
            "operation_id" => {
                check_operation_id(x1205, at1206)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1205)), at1206, "not integer")?;
            }
            "assigned_at" => {
                refuse(!(is_integer(x1205)), at1206, "not integer")?;
            }
            "resume_wanted" => {
                refuse(!(x1205.is_boolean()), at1206, "not boolean")?;
            }
            _ => {
                return at1206.fail("unknown field");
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
    for (k1207, x1208) in v.as_object().into_iter().flatten() {
        let at1209 = &At::Key(at, k1207);
        match k1207.as_str() {
            "role" => {
                check_published_image_role(x1208, at1209)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1208, at1209)?;
            }
            "filesystem" => {
                check_template_filesystem(x1208, at1209)?;
            }
            "object_compression" => {
                let matched = usize::from(check_object_compression(x1208, at1209).is_ok())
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
    for (k1210, x1211) in v.as_object().into_iter().flatten() {
        let at1212 = &At::Key(at, k1210);
        match k1210.as_str() {
            "snapshot_artifact_id" => {
                check_artifact_id(x1211, at1212)?;
            }
            "snapshot_of" => {
                check_startup_snapshot_of(x1211, at1212)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1211)), at1212, "not integer")?;
                refuse(below(x1211, 1), at1212, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1211)), at1212, "not integer")?;
                refuse(below(x1211, 128), at1212, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1211, at1212)?;
            }
            _ => {
                return at1212.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    for (k1213, x1214) in v.as_object().into_iter().flatten() {
        let at1215 = &At::Key(at, k1213);
        match k1213.as_str() {
            "digest" => {
                check_node_image_digest(x1214, at1215)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1214)), at1215, "not integer")?;
                refuse(below(x1214, 1), at1215, "below 1")?;
            }
            "copy" => {
                refuse(!(x1214.is_string()), at1215, "not string")?;
                refuse(!fits(&RE_4, x1214), at1215, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1215.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_pushed_toolkits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "toolkits"), at, "missing field toolkits")?;
    for (k1216, x1217) in v.as_object().into_iter().flatten() {
        let at1218 = &At::Key(at, k1216);
        match k1216.as_str() {
            "toolkits" => {
                refuse(!(x1217.is_array()), at1218, "not array")?;
                for (i, x1219) in x1217.as_array().into_iter().flatten().enumerate() {
                    let at1220 = &At::Index(at1218, i);
                    check_pushed_toolkit(x1219, at1220)?;
                }
            }
            _ => {
                return at1218.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_qualified_remote_memory_backends(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 1), at, "more than 1 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1221) in v.as_array().into_iter().flatten().enumerate() {
        let at1222 = &At::Index(at, i);
        check_remote_memory_backend(x1221, at1222)?;
    }
    Ok(())
}

fn check_qualified_rootfs_realizations(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_array()), at, "not array")?;
    refuse(items_above(v, 2), at, "more than 2 items")?;
    refuse(!unique(v), at, "items repeat")?;
    for (i, x1223) in v.as_array().into_iter().flatten().enumerate() {
        let at1224 = &At::Index(at, i);
        check_rootfs_realization(x1223, at1224)?;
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
    for (k1225, x1226) in v.as_object().into_iter().flatten() {
        let at1227 = &At::Key(at, k1225);
        match k1225.as_str() {
            "publication_root" => {
                refuse(!(x1226.is_boolean()), at1227, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1226.is_boolean()), at1227, "not boolean")?;
            }
            "manifest_digest" => {
                refuse(!(x1226.is_string()), at1227, "not string")?;
                refuse(!fits(&RE_1, x1226), at1227, "does not match ^[0-9a-f]{64}$")?;
            }
            "providers" => {
                refuse(!(x1226.is_array()), at1227, "not array")?;
                refuse(items_above(x1226, 8), at1227, "more than 8 items")?;
                for (i, x1228) in x1226.as_array().into_iter().flatten().enumerate() {
                    let at1229 = &At::Index(at1227, i);
                    check_range_provider_hint(x1228, at1229)?;
                }
            }
            "partial" => {
                refuse(!(x1226.is_boolean()), at1227, "not boolean")?;
                refuse(!(x1226.as_bool() == Some(true)), at1227, "not true")?;
            }
            _ => {
                return at1227.fail("unknown field");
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
    for (k1230, x1231) in v.as_object().into_iter().flatten() {
        let at1232 = &At::Key(at, k1230);
        match k1230.as_str() {
            "publication_root" => {
                refuse(!(x1231.is_boolean()), at1232, "not boolean")?;
            }
            "blob_document" => {
                refuse(!(x1231.is_boolean()), at1232, "not boolean")?;
            }
            "artifact_id" => {
                let matched = usize::from(check_artifact_id(x1231, at1232).is_ok())
                    + usize::from(x1231.is_null());
                refuse(
                    matched != 1,
                    at1232,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "manifest_digest" => {
                refuse(!(x1231.is_string()), at1232, "not string")?;
                refuse(!fits(&RE_1, x1231), at1232, "does not match ^[0-9a-f]{64}$")?;
            }
            "tenant_id" => {
                let matched = usize::from(check_tenant_id(x1231, at1232).is_ok())
                    + usize::from(x1231.is_null());
                refuse(
                    matched != 1,
                    at1232,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "blob" => {
                refuse(!(x1231.is_string()), at1232, "not string")?;
                refuse(chars_below(x1231, 1), at1232, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1231, 240),
                    at1232,
                    "longer than 240 characters",
                )?;
            }
            "operation_id" => {
                let matched = usize::from(check_operation_id(x1231, at1232).is_ok())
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
    for (k1233, x1234) in v.as_object().into_iter().flatten() {
        let at1235 = &At::Key(at, k1233);
        match k1233.as_str() {
            "consumer_endpoint" => {
                refuse(!(x1234.is_string()), at1235, "not string")?;
                refuse(chars_below(x1234, 1), at1235, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1234, 256),
                    at1235,
                    "longer than 256 characters",
                )?;
            }
            "member_cursor" => {
                refuse(
                    !(x1234.is_string() || x1234.is_null()),
                    at1235,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1234, 256),
                    at1235,
                    "longer than 256 characters",
                )?;
            }
            "members_generation" => {
                refuse(
                    !(x1234.is_string() || x1234.is_null()),
                    at1235,
                    "not string or null",
                )?;
                refuse(chars_above(x1234, 64), at1235, "longer than 64 characters")?;
            }
            "interests" => {
                refuse(!(x1234.is_array()), at1235, "not array")?;
                refuse(items_above(x1234, 64), at1235, "more than 64 items")?;
                for (i, x1236) in x1234.as_array().into_iter().flatten().enumerate() {
                    let at1237 = &At::Index(at1235, i);
                    check_range_discovery_interest(x1236, at1237)?;
                }
            }
            _ => {
                return at1235.fail("unknown field");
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
    for (k1238, x1239) in v.as_object().into_iter().flatten() {
        let at1240 = &At::Key(at, k1238);
        match k1238.as_str() {
            "members_generation" => {
                refuse(!(x1239.is_string()), at1240, "not string")?;
                refuse(chars_below(x1239, 1), at1240, "shorter than 1 characters")?;
                refuse(chars_above(x1239, 64), at1240, "longer than 64 characters")?;
            }
            "members_expire_at_unix_seconds" => {
                refuse(!(is_integer(x1239)), at1240, "not integer")?;
                refuse(below(x1239, 0), at1240, "below 0")?;
            }
            "members" => {
                refuse(!(x1239.is_array()), at1240, "not array")?;
                refuse(items_above(x1239, 256), at1240, "more than 256 items")?;
                for (i, x1241) in x1239.as_array().into_iter().flatten().enumerate() {
                    let at1242 = &At::Index(at1240, i);
                    check_range_peer_member(x1241, at1242)?;
                }
            }
            "next_member_cursor" => {
                refuse(
                    !(x1239.is_string() || x1239.is_null()),
                    at1240,
                    "not string or null",
                )?;
                refuse(
                    chars_above(x1239, 256),
                    at1240,
                    "longer than 256 characters",
                )?;
            }
            "interests" => {
                refuse(!(x1239.is_array()), at1240, "not array")?;
                refuse(items_above(x1239, 64), at1240, "more than 64 items")?;
                for (i, x1243) in x1239.as_array().into_iter().flatten().enumerate() {
                    let at1244 = &At::Index(at1240, i);
                    check_range_discovery_coverage(x1243, at1244)?;
                }
            }
            _ => {
                return at1240.fail("unknown field");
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
    for (k1245, x1246) in v.as_object().into_iter().flatten() {
        let at1247 = &At::Key(at, k1245);
        match k1245.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1246, at1247)?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1246)), at1247, "not integer")?;
                refuse(below(x1246, 0), at1247, "below 0")?;
            }
            _ => {
                return at1247.fail("unknown field");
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
    for (k1248, x1249) in v.as_object().into_iter().flatten() {
        let at1250 = &At::Key(at, k1248);
        match k1248.as_str() {
            "identity" => {
                check_artifact_provider_identity(x1249, at1250)?;
            }
            "direct_addresses" => {
                refuse(!(x1249.is_array()), at1250, "not array")?;
                refuse(items_above(x1249, 32), at1250, "more than 32 items")?;
                for (i, x1251) in x1249.as_array().into_iter().flatten().enumerate() {
                    let at1252 = &At::Index(at1250, i);
                    refuse(!(x1251.is_string()), at1252, "not string")?;
                }
            }
            "generation" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(
                    !fits(&RE_21, x1249),
                    at1250,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "sequence" => {
                refuse(!(x1249.is_string()), at1250, "not string")?;
                refuse(
                    !fits(&RE_21, x1249),
                    at1250,
                    "does not match ^[1-9][0-9]{0,19}$",
                )?;
            }
            "available_read_permits" => {
                refuse(!(is_integer(x1249)), at1250, "not integer")?;
                refuse(below(x1249, 0), at1250, "below 0")?;
            }
            "available_buffer_bytes" => {
                refuse(!(is_integer(x1249)), at1250, "not integer")?;
                refuse(below(x1249, 0), at1250, "below 0")?;
            }
            "expires_at_unix_seconds" => {
                refuse(!(is_integer(x1249)), at1250, "not integer")?;
                refuse(below(x1249, 0), at1250, "below 0")?;
            }
            _ => {
                return at1250.fail("unknown field");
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
    for (k1253, x1254) in v.as_object().into_iter().flatten() {
        let at1255 = &At::Key(at, k1253);
        match k1253.as_str() {
            "artifact_id" => {
                check_artifact_id(x1254, at1255)?;
            }
            "kind" => {
                check_artifact_kind(x1254, at1255)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1254, at1255)?;
            }
            "tenant_id" => {
                check_tenant_id(x1254, at1255)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1254.is_string()), at1255, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1254.is_string()), at1255, "not string")?;
                refuse(chars_below(x1254, 1), at1255, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1254, at1255)?;
            }
            "agent_wire" => {
                check_agent_wire(x1254, at1255)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1254, at1255).is_ok())
                    + usize::from(x1254.is_null());
                refuse(
                    matched != 1,
                    at1255,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1254, at1255)?;
            }
            "vcpus" => {
                refuse(
                    !(is_integer(x1254) || x1254.is_null()),
                    at1255,
                    "not integer or null",
                )?;
                refuse(below(x1254, 1), at1255, "below 1")?;
            }
            "mem_mib" => {
                refuse(
                    !(is_integer(x1254) || x1254.is_null()),
                    at1255,
                    "not integer or null",
                )?;
                refuse(below(x1254, 1), at1255, "below 1")?;
            }
            "disk_mib" => {
                refuse(
                    !(is_integer(x1254) || x1254.is_null()),
                    at1255,
                    "not integer or null",
                )?;
                refuse(below(x1254, 1), at1255, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
                refuse(below(x1254, 1), at1255, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1254.is_string()), at1255, "not string")?;
            }
            "object_access_expires_at" => {
                refuse(!(is_integer(x1254)), at1255, "not integer")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1254, at1255).is_ok())
                    + usize::from(x1254.is_null());
                refuse(
                    matched != 1,
                    at1255,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1254, at1255).is_ok())
                    + usize::from(x1254.is_null());
                refuse(
                    matched != 1,
                    at1255,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "holders" => {
                refuse(!(x1254.is_array()), at1255, "not array")?;
                refuse(items_above(x1254, 8), at1255, "more than 8 items")?;
                for (i, x1256) in x1254.as_array().into_iter().flatten().enumerate() {
                    let at1257 = &At::Index(at1255, i);
                    check_peer_holder(x1256, at1257)?;
                }
            }
            _ => {
                return at1255.fail("unknown field");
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
    for (k1258, x1259) in v.as_object().into_iter().flatten() {
        let at1260 = &At::Key(at, k1258);
        match k1258.as_str() {
            "cell_id" => {
                refuse(!(x1259.is_string()), at1260, "not string")?;
            }
            "granted" => {
                refuse(!(x1259.is_boolean()), at1260, "not boolean")?;
            }
            "holder" => {
                refuse(!(x1259.is_string()), at1260, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
                refuse(below(x1259, 1), at1260, "below 1")?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
            }
            "observer_resumed_at" => {
                refuse(!(is_integer(x1259)), at1260, "not integer")?;
            }
            _ => {
                return at1260.fail("unknown field");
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
    for (k1261, x1262) in v.as_object().into_iter().flatten() {
        let at1263 = &At::Key(at, k1261);
        match k1261.as_str() {
            "holder" => {
                refuse(!(x1262.is_string()), at1263, "not string")?;
            }
            "lease_ttl_secs" => {
                refuse(!(is_integer(x1262)), at1263, "not integer")?;
                refuse(below(x1262, 1), at1263, "below 1")?;
                refuse(above(x1262, 300), at1263, "above 300")?;
            }
            "release" => {
                refuse(!(x1262.is_boolean()), at1263, "not boolean")?;
            }
            _ => {
                return at1263.fail("unknown field");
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
    for (k1264, x1265) in v.as_object().into_iter().flatten() {
        let at1266 = &At::Key(at, k1264);
        match k1264.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1265, at1266)?;
            }
            "tenancy" => {
                check_tenancy(x1265, at1266)?;
            }
            "operation_id" => {
                check_operation_id(x1265, at1266)?;
            }
            _ => {
                return at1266.fail("unknown field");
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
    for (k1267, x1268) in v.as_object().into_iter().flatten() {
        let at1269 = &At::Key(at, k1267);
        match k1267.as_str() {
            "artifact_id" => {
                check_artifact_id(x1268, at1269)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1268, at1269)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1268.is_string()), at1269, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1268.is_string()), at1269, "not string")?;
                refuse(chars_below(x1268, 1), at1269, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1268, at1269)?;
            }
            "agent_wire" => {
                check_agent_wire(x1268, at1269)?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1268, at1269)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1268)), at1269, "not integer")?;
                refuse(below(x1268, 1), at1269, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1268)), at1269, "not integer")?;
                refuse(below(x1268, 1), at1269, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1268)), at1269, "not integer")?;
                refuse(below(x1268, 1), at1269, "below 1")?;
            }
            "ready_revision" => {
                refuse(!(is_integer(x1268)), at1269, "not integer")?;
                refuse(below(x1268, 1), at1269, "below 1")?;
            }
            "object_url" => {
                refuse(!(x1268.is_string()), at1269, "not string")?;
            }
            "memory_chain" => {
                let matched = usize::from(check_memory_chain_ref(x1268, at1269).is_ok())
                    + usize::from(x1268.is_null());
                refuse(
                    matched != 1,
                    at1269,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "rootfs_chain" => {
                let matched = usize::from(check_rootfs_chain_ref(x1268, at1269).is_ok())
                    + usize::from(x1268.is_null());
                refuse(
                    matched != 1,
                    at1269,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1269.fail("unknown field");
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
    for (k1270, x1271) in v.as_object().into_iter().flatten() {
        let at1272 = &At::Key(at, k1270);
        match k1270.as_str() {
            "runtime" => {
                check_template_runtime(x1271, at1272)?;
            }
            "artifact_id" => {
                check_artifact_id(x1271, at1272)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1271, at1272)?;
            }
            "origin" => {
                refuse(!(x1271.is_string()), at1272, "not string")?;
                refuse(chars_below(x1271, 1), at1272, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1271, 128),
                    at1272,
                    "longer than 128 characters",
                )?;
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
            "backend" => {
                check_node_backend(x1271, at1272)?;
            }
            "startups" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 8), at1272, "more than 8 items")?;
                for (i, x1277) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1278 = &At::Index(at1272, i);
                    check_registered_startup_ref(x1277, at1278)?;
                }
            }
            "level" => {
                check_distribution_level(x1271, at1272)?;
            }
            "flat_disk" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1271.is_boolean()), at1272, "not boolean")?;
            }
            "tools" => {
                check_tools_image(x1271, at1272)?;
            }
            "kernels" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_below(x1271, 1), at1272, "fewer than 1 items")?;
                refuse(items_above(x1271, 2), at1272, "more than 2 items")?;
                for (i, x1279) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1280 = &At::Index(at1272, i);
                    check_tools_kernel(x1279, at1280)?;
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
            "scratch_disks" => {
                refuse(!(x1271.is_array()), at1272, "not array")?;
                refuse(items_above(x1271, 4), at1272, "more than 4 items")?;
                for (i, x1283) in x1271.as_array().into_iter().flatten().enumerate() {
                    let at1284 = &At::Index(at1272, i);
                    check_template_scratch_disk(x1283, at1284)?;
                }
            }
            "start_vm" => {
                check_template_start_vm(x1271, at1272)?;
            }
            _ => {
                return at1272.fail("unknown field");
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
    for (i, x1285) in v.as_array().into_iter().flatten().enumerate() {
        let at1286 = &At::Index(at, i);
        check_remote_memory_backend(x1285, at1286)?;
    }
    Ok(())
}

fn check_replica_commit_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1287, x1288) in v.as_object().into_iter().flatten() {
        let at1289 = &At::Key(at, k1287);
        match k1287.as_str() {
            "outcome" => {
                check_replica_commit_outcome(x1288, at1289)?;
            }
            "stale" => {
                refuse(!(x1288.is_array()), at1289, "not array")?;
                refuse(items_above(x1288, 4096), at1289, "more than 4096 items")?;
                for (i, x1290) in x1288.as_array().into_iter().flatten().enumerate() {
                    let at1291 = &At::Index(at1289, i);
                    check_origin_object_name(x1290, at1291)?;
                }
            }
            _ => {
                return at1289.fail("unknown field");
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
    for (k1292, x1293) in v.as_object().into_iter().flatten() {
        let at1294 = &At::Key(at, k1292);
        match k1292.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1293, at1294)?;
            }
            "tenancy" => {
                check_tenancy(x1293, at1294)?;
            }
            "round" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
                refuse(below(x1293, 1), at1294, "below 1")?;
            }
            "network_policy_content" => {
                check_network_policy_document(x1293, at1294)?;
            }
            "artifact" => {
                check_archive_artifact(x1293, at1294)?;
            }
            "resume_mode" => {
                check_resume_mode(x1293, at1294)?;
            }
            "restore_spec" => {
                check_sandbox_restore_spec(x1293, at1294)?;
            }
            "expires_at" => {
                refuse(!(is_integer(x1293)), at1294, "not integer")?;
            }
            _ => {
                return at1294.fail("unknown field");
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
    for (k1295, x1296) in v.as_object().into_iter().flatten() {
        let at1297 = &At::Key(at, k1295);
        match k1295.as_str() {
            "outcome" => {
                check_replica_release_outcome(x1296, at1297)?;
            }
            _ => {
                return at1297.fail("unknown field");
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
    for (k1298, x1299) in v.as_object().into_iter().flatten() {
        let at1300 = &At::Key(at, k1298);
        match k1298.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1299, at1300)?;
            }
            "tenancy" => {
                check_tenancy(x1299, at1300)?;
            }
            _ => {
                return at1300.fail("unknown field");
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
    for (k1301, x1302) in v.as_object().into_iter().flatten() {
        let at1303 = &At::Key(at, k1301);
        match k1301.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1302)), at1303, "not integer")?;
                refuse(below(x1302, 1), at1303, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1302)), at1303, "not integer")?;
                refuse(below(x1302, 1), at1303, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1302)), at1303, "not integer")?;
                refuse(below(x1302, 1), at1303, "below 1")?;
            }
            "scratch_mib" => {
                refuse(!(is_integer(x1302)), at1303, "not integer")?;
                refuse(below(x1302, 1), at1303, "below 1")?;
            }
            _ => {
                return at1303.fail("unknown field");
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
    for (k1304, x1305) in v.as_object().into_iter().flatten() {
        let at1306 = &At::Key(at, k1304);
        match k1304.as_str() {
            "operation_id" => {
                refuse(!(x1305.is_string()), at1306, "not string")?;
                refuse(!fits(&RE_4, x1305), at1306, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1305.is_string()), at1306, "not string")?;
                refuse(!fits(&RE_4, x1305), at1306, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 0), at1306, "below 0")?;
            }
            "expected_generation" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 0), at1306, "below 0")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1305)), at1306, "not integer")?;
                refuse(below(x1305, 100), at1306, "below 100")?;
                refuse(above(x1305, 1860000), at1306, "above 1860000")?;
            }
            _ => {
                return at1306.fail("unknown field");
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
    for (k1307, x1308) in v.as_object().into_iter().flatten() {
        let at1309 = &At::Key(at, k1307);
        match k1307.as_str() {
            "family" => {
                refuse(!(x1308.is_string()), at1309, "not string")?;
                refuse(chars_below(x1308, 1), at1309, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1308, 512),
                    at1309,
                    "longer than 512 characters",
                )?;
            }
            "revision" => {
                refuse(!(is_integer(x1308)), at1309, "not integer")?;
                refuse(below(x1308, 0), at1309, "below 0")?;
            }
            "virt" => {
                check_virt(x1308, at1309)?;
            }
            "guest_link" => {
                refuse(!(x1308.is_string()), at1309, "not string")?;
                refuse(
                    !fits(&RE_22, x1308),
                    at1309,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            _ => {
                return at1309.fail("unknown field");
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
    for (k1310, x1311) in v.as_object().into_iter().flatten() {
        let at1312 = &At::Key(at, k1310);
        match k1310.as_str() {
            "command" => {
                refuse(!(x1311.is_string()), at1312, "not string")?;
                refuse(
                    !(matches!(x1311.as_str(), Some("resume"))),
                    at1312,
                    "not a value of the enumeration",
                )?;
            }
            "expect_artifact_id" => {
                check_artifact_id(x1311, at1312)?;
            }
            "expect_tenancy" => {
                check_tenancy(x1311, at1312)?;
            }
            "target" => {
                check_node_instance_key(x1311, at1312)?;
            }
            "operation_id" => {
                check_operation_id(x1311, at1312)?;
            }
            "lease_until" => {
                refuse(!(is_integer(x1311)), at1312, "not integer")?;
            }
            "replica_of" => {
                check_node_instance_key(x1311, at1312)?;
            }
            _ => {
                return at1312.fail("unknown field");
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
    for (k1313, x1314) in v.as_object().into_iter().flatten() {
        let at1315 = &At::Key(at, k1313);
        match k1313.as_str() {
            "incarnations" => {
                refuse(!(x1314.is_array()), at1315, "not array")?;
                refuse(items_above(x1314, 256), at1315, "more than 256 items")?;
                for (i, x1316) in x1314.as_array().into_iter().flatten().enumerate() {
                    let at1317 = &At::Index(at1315, i);
                    check_node_instance_key(x1316, at1317)?;
                }
            }
            _ => {
                return at1315.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_retired_runs_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cell_id"), at, "missing field cell_id")?;
    refuse(missing(v, "fence"), at, "missing field fence")?;
    for (k1318, x1319) in v.as_object().into_iter().flatten() {
        let at1320 = &At::Key(at, k1318);
        match k1318.as_str() {
            "cell_id" => {
                refuse(!(x1319.is_string()), at1320, "not string")?;
            }
            "fence" => {
                refuse(!(is_integer(x1319)), at1320, "not integer")?;
                refuse(below(x1319, 1), at1320, "below 1")?;
            }
            "after" => {
                check_sandbox_id(x1319, at1320)?;
            }
            _ => {
                return at1320.fail("unknown field");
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
    for (k1321, x1322) in v.as_object().into_iter().flatten() {
        let at1323 = &At::Key(at, k1321);
        match k1321.as_str() {
            "ended" => {
                refuse(!(is_integer(x1322)), at1323, "not integer")?;
                refuse(below(x1322, 0), at1323, "below 0")?;
            }
            "waiting" => {
                refuse(!(is_integer(x1322)), at1323, "not integer")?;
                refuse(below(x1322, 0), at1323, "below 0")?;
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1322, at1323).is_ok())
                    + usize::from(x1322.is_null());
                refuse(
                    matched != 1,
                    at1323,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "settled" => {
                refuse(!(x1322.is_boolean()), at1323, "not boolean")?;
            }
            _ => {
                return at1323.fail("unknown field");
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
    for (k1324, x1325) in v.as_object().into_iter().flatten() {
        let at1326 = &At::Key(at, k1324);
        match k1324.as_str() {
            "command" => {
                refuse(!(x1325.is_string()), at1326, "not string")?;
                refuse(
                    !(matches!(x1325.as_str(), Some("revert"))),
                    at1326,
                    "not a value of the enumeration",
                )?;
            }
            "owner" => {
                check_node_instance_key(x1325, at1326)?;
            }
            "tenancy" => {
                check_tenancy(x1325, at1326)?;
            }
            "operation_id" => {
                check_operation_id(x1325, at1326)?;
            }
            _ => {
                return at1326.fail("unknown field");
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
    for (k1327, x1328) in v.as_object().into_iter().flatten() {
        let at1329 = &At::Key(at, k1327);
        match k1327.as_str() {
            "layers" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 0), at1329, "below 0")?;
            }
            "image" => {
                check_blob_digest(x1328, at1329)?;
            }
            "image_size" => {
                refuse(!(is_integer(x1328)), at1329, "not integer")?;
                refuse(below(x1328, 1), at1329, "below 1")?;
            }
            _ => {
                return at1329.fail("unknown field");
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
    for (k1330, x1331) in v.as_object().into_iter().flatten() {
        let at1332 = &At::Key(at, k1330);
        match k1330.as_str() {
            "document_digest" => {
                check_manifest_digest(x1331, at1332)?;
            }
            _ => {
                return at1332.fail("unknown field");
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
    for (i, x1333) in v.as_array().into_iter().flatten().enumerate() {
        let at1334 = &At::Index(at, i);
        check_rootfs_realization(x1333, at1334)?;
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
    for (k1335, x1336) in v.as_object().into_iter().flatten() {
        let at1337 = &At::Key(at, k1335);
        match k1335.as_str() {
            "anchors" => {
                refuse(!(x1336.is_array()), at1337, "not array")?;
                for (i, x1338) in x1336.as_array().into_iter().flatten().enumerate() {
                    let at1339 = &At::Index(at1337, i);
                    check_sandbox_anchor(x1338, at1339)?;
                }
            }
            "next" => {
                let matched = usize::from(check_sandbox_id(x1336, at1337).is_ok())
                    + usize::from(x1336.is_null());
                refuse(
                    matched != 1,
                    at1337,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1337.fail("unknown field");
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
    for (k1340, x1341) in v.as_object().into_iter().flatten() {
        let at1342 = &At::Key(at, k1340);
        match k1340.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1341, at1342)?;
            }
            "samples" => {
                refuse(!(x1341.is_array()), at1342, "not array")?;
                for (i, x1343) in x1341.as_array().into_iter().flatten().enumerate() {
                    let at1344 = &At::Index(at1342, i);
                    check_sandbox_diagnostics_sample(x1343, at1344)?;
                }
            }
            "truncated" => {
                refuse(!(x1341.is_boolean()), at1342, "not boolean")?;
            }
            "sentries" => {
                refuse(!(x1341.is_array()), at1342, "not array")?;
                for (i, x1345) in x1341.as_array().into_iter().flatten().enumerate() {
                    let at1346 = &At::Index(at1342, i);
                    check_sandbox_sentry_report(x1345, at1346)?;
                }
            }
            _ => {
                return at1342.fail("unknown field");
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
    for (k1347, x1348) in v.as_object().into_iter().flatten() {
        let at1349 = &At::Key(at, k1347);
        match k1347.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "disk_mib" => {
                refuse(!(is_integer(x1348)), at1349, "not integer")?;
                refuse(below(x1348, 1), at1349, "below 1")?;
            }
            "class" => {
                check_sandbox_class(x1348, at1349)?;
            }
            "template_ref" => {
                refuse(!(x1348.is_string()), at1349, "not string")?;
            }
            _ => {
                return at1349.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_diagnostics_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "enabled"), at, "missing field enabled")?;
    for (k1350, x1351) in v.as_object().into_iter().flatten() {
        let at1352 = &At::Key(at, k1350);
        match k1350.as_str() {
            "enabled" => {
                refuse(!(x1351.is_boolean()), at1352, "not boolean")?;
            }
            "period_secs" => {
                refuse(!(is_integer(x1351)), at1352, "not integer")?;
                refuse(below(x1351, 1), at1352, "below 1")?;
                refuse(above(x1351, 60), at1352, "above 60")?;
            }
            "top_n" => {
                refuse(!(is_integer(x1351)), at1352, "not integer")?;
                refuse(below(x1351, 1), at1352, "below 1")?;
                refuse(above(x1351, 32), at1352, "above 32")?;
            }
            "watermark_percent" => {
                refuse(!(is_integer(x1351)), at1352, "not integer")?;
                refuse(below(x1351, 0), at1352, "below 0")?;
                refuse(above(x1351, 100), at1352, "above 100")?;
            }
            "include_cmdline" => {
                refuse(!(x1351.is_boolean()), at1352, "not boolean")?;
            }
            _ => {
                return at1352.fail("unknown field");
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
    for (k1353, x1354) in v.as_object().into_iter().flatten() {
        let at1355 = &At::Key(at, k1353);
        match k1353.as_str() {
            "execution_id" => {
                refuse(!(x1354.is_string()), at1355, "not string")?;
                refuse(!fits(&RE_4, x1354), at1355, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1354)), at1355, "not integer")?;
                refuse(below(x1354, 0), at1355, "below 0")?;
            }
            "instance" => {
                check_sandbox_diagnostics_instance(x1354, at1355)?;
            }
            "sample" => {
                check_guest_diagnostic_sample(x1354, at1355)?;
            }
            _ => {
                return at1355.fail("unknown field");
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
    for (k1356, x1357) in v.as_object().into_iter().flatten() {
        let at1358 = &At::Key(at, k1356);
        match k1356.as_str() {
            "cpu_count" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
                refuse(below(x1357, 0), at1358, "below 0")?;
            }
            "cpu_used_pct" => {
                refuse(!(x1357.is_number()), at1358, "not number")?;
                refuse(below(x1357, 0), at1358, "below 0")?;
            }
            "mem_total" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
                refuse(below(x1357, 0), at1358, "below 0")?;
            }
            "mem_used" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
                refuse(below(x1357, 0), at1358, "below 0")?;
            }
            "mem_cache" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
                refuse(below(x1357, 0), at1358, "below 0")?;
            }
            "disk_used" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
                refuse(below(x1357, 0), at1358, "below 0")?;
            }
            "disk_total" => {
                refuse(!(is_integer(x1357)), at1358, "not integer")?;
                refuse(below(x1357, 0), at1358, "below 0")?;
            }
            _ => {
                return at1358.fail("unknown field");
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
    for (k1359, x1360) in v.as_object().into_iter().flatten() {
        let at1361 = &At::Key(at, k1359);
        match k1359.as_str() {
            "uptime_us" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 0), at1361, "below 0")?;
            }
            "process_count" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 0), at1361, "below 0")?;
            }
            "load1_milli" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 0), at1361, "below 0")?;
            }
            "mem_total_bytes" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 0), at1361, "below 0")?;
            }
            "mem_available_bytes" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 0), at1361, "below 0")?;
            }
            "oom_kills" => {
                refuse(!(is_integer(x1360)), at1361, "not integer")?;
                refuse(below(x1360, 0), at1361, "below 0")?;
            }
            "recent_oom_kills" => {
                refuse(!(x1360.is_array()), at1361, "not array")?;
                refuse(items_above(x1360, 32), at1361, "more than 32 items")?;
                for (i, x1362) in x1360.as_array().into_iter().flatten().enumerate() {
                    let at1363 = &At::Index(at1361, i);
                    check_guest_oom_kill(x1362, at1363)?;
                }
            }
            "supervised" => {
                refuse(!(x1360.is_array()), at1361, "not array")?;
                refuse(items_above(x1360, 32), at1361, "more than 32 items")?;
                for (i, x1364) in x1360.as_array().into_iter().flatten().enumerate() {
                    let at1365 = &At::Index(at1361, i);
                    check_guest_supervised_command(x1364, at1365)?;
                }
            }
            "hooks" => {
                refuse(!(x1360.is_array()), at1361, "not array")?;
                refuse(items_above(x1360, 2), at1361, "more than 2 items")?;
                for (i, x1366) in x1360.as_array().into_iter().flatten().enumerate() {
                    let at1367 = &At::Index(at1361, i);
                    check_guest_hook_run(x1366, at1367)?;
                }
            }
            _ => {
                return at1361.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_host_usage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "cpu_usec"), at, "missing field cpu_usec")?;
    refuse(missing(v, "memory_bytes"), at, "missing field memory_bytes")?;
    for (k1368, x1369) in v.as_object().into_iter().flatten() {
        let at1370 = &At::Key(at, k1368);
        match k1368.as_str() {
            "cpu_usec" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 0), at1370, "below 0")?;
            }
            "memory_bytes" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 0), at1370, "below 0")?;
            }
            "memory_peak_bytes" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 0), at1370, "below 0")?;
            }
            "io_read_bytes" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 0), at1370, "below 0")?;
            }
            "io_write_bytes" => {
                refuse(!(is_integer(x1369)), at1370, "not integer")?;
                refuse(below(x1369, 0), at1370, "below 0")?;
            }
            _ => {
                return at1370.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_id(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_string()), at, "not string")?;
    refuse(
        !fits(&RE_23, v),
        at,
        "does not match ^ar1-[a-z0-9]{8}-[a-z0-9]{25}-[a-z0-9]{8}$",
    )?;
    Ok(())
}

fn check_sandbox_idle_reclaim_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "after_secs"), at, "missing field after_secs")?;
    for (k1371, x1372) in v.as_object().into_iter().flatten() {
        let at1373 = &At::Key(at, k1371);
        match k1371.as_str() {
            "after_secs" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
                refuse(below(x1372, 0), at1373, "below 0")?;
                refuse(above(x1372, 86400), at1373, "above 86400")?;
            }
            "min_growth_mib" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
                refuse(below(x1372, 1), at1373, "below 1")?;
                refuse(above(x1372, 1048576), at1373, "above 1048576")?;
            }
            "max_cpu_millicores" => {
                refuse(!(is_integer(x1372)), at1373, "not integer")?;
                refuse(below(x1372, 1), at1373, "below 1")?;
                refuse(above(x1372, 1000000), at1373, "above 1000000")?;
            }
            _ => {
                return at1373.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_limits(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1374, x1375) in v.as_object().into_iter().flatten() {
        let at1376 = &At::Key(at, k1374);
        match k1374.as_str() {
            "disk" => {
                let matched = usize::from(check_token_rate(x1375, at1376).is_ok())
                    + usize::from(x1375.is_null());
                refuse(
                    matched != 1,
                    at1376,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "egress" => {
                let matched = usize::from(check_token_rate(x1375, at1376).is_ok())
                    + usize::from(x1375.is_null());
                refuse(
                    matched != 1,
                    at1376,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flows" => {
                let matched = usize::from(check_flow_limits(x1375, at1376).is_ok())
                    + usize::from(x1375.is_null());
                refuse(
                    matched != 1,
                    at1376,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1376.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_memory_guard_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "early_kill"), at, "missing field early_kill")?;
    for (k1377, x1378) in v.as_object().into_iter().flatten() {
        let at1379 = &At::Key(at, k1377);
        match k1377.as_str() {
            "early_kill" => {
                refuse(!(x1378.is_boolean()), at1379, "not boolean")?;
            }
            _ => {
                return at1379.fail("unknown field");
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
    for (k1380, x1381) in v.as_object().into_iter().flatten() {
        let at1382 = &At::Key(at, k1380);
        match k1380.as_str() {
            "to_guest_bytes" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "to_guest_packets" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "from_guest_bytes" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "from_guest_packets" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            "since_ms" => {
                refuse(!(is_integer(x1381)), at1382, "not integer")?;
                refuse(below(x1381, 0), at1382, "below 0")?;
            }
            _ => {
                return at1382.fail("unknown field");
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
    for (k1383, x1384) in v.as_object().into_iter().flatten() {
        let at1385 = &At::Key(at, k1383);
        match k1383.as_str() {
            "template_ref" => {
                refuse(!(x1384.is_string()), at1385, "not string")?;
                refuse(chars_below(x1384, 1), at1385, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1384, 256),
                    at1385,
                    "longer than 256 characters",
                )?;
            }
            "tools_image" => {
                check_node_image_digest(x1384, at1385)?;
            }
            "envd" => {
                check_sandbox_sdk_daemon(x1384, at1385)?;
            }
            "backend" => {
                check_node_backend(x1384, at1385)?;
            }
            "cpu_template" => {
                refuse(!(x1384.is_string()), at1385, "not string")?;
                refuse(chars_below(x1384, 1), at1385, "shorter than 1 characters")?;
            }
            "resources" => {
                check_resource_request(x1384, at1385)?;
            }
            "class" => {
                check_sandbox_class(x1384, at1385)?;
            }
            "limits" => {
                check_sandbox_limits(x1384, at1385)?;
            }
            "labels" => {
                refuse(!(x1384.is_object()), at1385, "not object")?;
                for (k1386, x1387) in x1384.as_object().into_iter().flatten() {
                    let at1388 = &At::Key(at1385, k1386);
                    refuse(!(x1387.is_string()), at1388, "not string")?;
                }
            }
            "effective_lifecycle" => {
                check_lifecycle_policy(x1384, at1385)?;
            }
            "effective_network" => {
                check_node_effective_network(x1384, at1385)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1384)), at1385, "not integer")?;
            }
            "environment_revision" => {
                refuse(!(is_integer(x1384)), at1385, "not integer")?;
                refuse(below(x1384, 0), at1385, "below 0")?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1384)), at1385, "not integer")?;
                refuse(below(x1384, 0), at1385, "below 0")?;
                refuse(above(x1384, 4294967294), at1385, "above 4294967294")?;
            }
            "application" => {
                check_template_start(x1384, at1385)?;
            }
            "env" => {
                refuse(!(x1384.is_object()), at1385, "not object")?;
                refuse(fields_above(x1384, 256), at1385, "more than 256 fields")?;
                for (k1389, x1390) in x1384.as_object().into_iter().flatten() {
                    let at1391 = &At::Key(at1385, k1389);
                    refuse(!(x1390.is_string()), at1391, "not string")?;
                    refuse(
                        chars_above(x1390, 32768),
                        at1391,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "vcpus_max" => {
                refuse(!(is_integer(x1384)), at1385, "not integer")?;
                refuse(below(x1384, 1), at1385, "below 1")?;
                refuse(above(x1384, 32), at1385, "above 32")?;
            }
            "mem_resize" => {
                check_mem_resize(x1384, at1385)?;
            }
            "mounts" => {
                refuse(!(x1384.is_array()), at1385, "not array")?;
                refuse(items_above(x1384, 64), at1385, "more than 64 items")?;
                for (i, x1392) in x1384.as_array().into_iter().flatten().enumerate() {
                    let at1393 = &At::Index(at1385, i);
                    check_node_mount_declaration(x1392, at1393)?;
                }
            }
            "live_fs" => {
                check_node_live_fs(x1384, at1385)?;
            }
            "toolkit_mounts" => {
                refuse(!(x1384.is_array()), at1385, "not array")?;
                refuse(items_above(x1384, 8), at1385, "more than 8 items")?;
                for (i, x1394) in x1384.as_array().into_iter().flatten().enumerate() {
                    let at1395 = &At::Index(at1385, i);
                    check_node_toolkit_mount(x1394, at1395)?;
                }
            }
            "export_path" => {
                refuse(!(x1384.is_string()), at1385, "not string")?;
                refuse(chars_below(x1384, 2), at1385, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1384, 4096),
                    at1385,
                    "longer than 4096 characters",
                )?;
            }
            "exports" => {
                refuse(!(x1384.is_array()), at1385, "not array")?;
                refuse(items_above(x1384, 16), at1385, "more than 16 items")?;
                for (i, x1396) in x1384.as_array().into_iter().flatten().enumerate() {
                    let at1397 = &At::Index(at1385, i);
                    check_node_export(x1396, at1397)?;
                }
            }
            "diagnostics" => {
                check_sandbox_diagnostics_request(x1384, at1385)?;
            }
            "memory_guard" => {
                check_sandbox_memory_guard_request(x1384, at1385)?;
            }
            "idle_reclaim" => {
                check_sandbox_idle_reclaim_request(x1384, at1385)?;
            }
            _ => {
                return at1385.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sdk_daemon(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1398, x1399) in v.as_object().into_iter().flatten() {
        let at1400 = &At::Key(at, k1398);
        match k1398.as_str() {
            "user" => {
                refuse(!(x1399.is_string()), at1400, "not string")?;
                refuse(chars_below(x1399, 1), at1400, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1399, 256),
                    at1400,
                    "longer than 256 characters",
                )?;
            }
            "cwd" => {
                refuse(!(x1399.is_string()), at1400, "not string")?;
                refuse(chars_below(x1399, 1), at1400, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1399, 4096),
                    at1400,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1400.fail("unknown field");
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
    for (k1401, x1402) in v.as_object().into_iter().flatten() {
        let at1403 = &At::Key(at, k1401);
        match k1401.as_str() {
            "launcher" => {
                check_sandbox_sentry_launcher(x1402, at1403)?;
            }
            "container" => {
                refuse(!(x1402.is_string()), at1403, "not string")?;
                refuse(
                    chars_above(x1402, 1024),
                    at1403,
                    "longer than 1024 characters",
                )?;
            }
            "dump" => {
                refuse(!(x1402.is_string()), at1403, "not string")?;
                refuse(
                    chars_above(x1402, 1048576),
                    at1403,
                    "longer than 1048576 characters",
                )?;
            }
            "log" => {
                refuse(!(x1402.is_string()), at1403, "not string")?;
                refuse(
                    chars_above(x1402, 65536),
                    at1403,
                    "longer than 65536 characters",
                )?;
            }
            "health" => {
                check_sandbox_sentry_health(x1402, at1403)?;
            }
            "error" => {
                refuse(!(x1402.is_string()), at1403, "not string")?;
                refuse(
                    chars_above(x1402, 1024),
                    at1403,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1403.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "sentries"), at, "missing field sentries")?;
    for (k1404, x1405) in v.as_object().into_iter().flatten() {
        let at1406 = &At::Key(at, k1404);
        match k1404.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1405, at1406)?;
            }
            "sentries" => {
                refuse(!(x1405.is_array()), at1406, "not array")?;
                refuse(items_above(x1405, 64), at1406, "more than 64 items")?;
                for (i, x1407) in x1405.as_array().into_iter().flatten().enumerate() {
                    let at1408 = &At::Index(at1406, i);
                    check_sandbox_sentry_dump(x1407, at1408)?;
                }
            }
            _ => {
                return at1406.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_dumps_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1409, x1410) in v.as_object().into_iter().flatten() {
        let at1411 = &At::Key(at, k1409);
        match k1409.as_str() {
            "containers" => {
                refuse(!(x1410.is_array()), at1411, "not array")?;
                refuse(items_above(x1410, 64), at1411, "more than 64 items")?;
                for (i, x1412) in x1410.as_array().into_iter().flatten().enumerate() {
                    let at1413 = &At::Index(at1411, i);
                    refuse(!(x1412.is_string()), at1413, "not string")?;
                    refuse(
                        chars_above(x1412, 1024),
                        at1413,
                        "longer than 1024 characters",
                    )?;
                }
            }
            _ => {
                return at1411.fail("unknown field");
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
    for (k1414, x1415) in v.as_object().into_iter().flatten() {
        let at1416 = &At::Key(at, k1414);
        match k1414.as_str() {
            "timeout_ms" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 0), at1416, "below 0")?;
            }
            "table_busy" => {
                refuse(!(x1415.is_boolean()), at1416, "not boolean")?;
            }
            "async_stuck_ms" => {
                refuse(!(is_integer(x1415)), at1416, "not integer")?;
                refuse(below(x1415, 0), at1416, "below 0")?;
            }
            "stuck" => {
                refuse(!(x1415.is_array()), at1416, "not array")?;
                refuse(items_above(x1415, 1024), at1416, "more than 1024 items")?;
                for (i, x1417) in x1415.as_array().into_iter().flatten().enumerate() {
                    let at1418 = &At::Index(at1416, i);
                    check_sandbox_sentry_stuck(x1417, at1418)?;
                }
            }
            _ => {
                return at1416.fail("unknown field");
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
    for (k1419, x1420) in v.as_object().into_iter().flatten() {
        let at1421 = &At::Key(at, k1419);
        match k1419.as_str() {
            "name" => {
                refuse(!(x1420.is_string()), at1421, "not string")?;
                refuse(
                    chars_above(x1420, 128),
                    at1421,
                    "longer than 128 characters",
                )?;
            }
            "kind" => {
                refuse(!(x1420.is_string()), at1421, "not string")?;
                refuse(
                    !(matches!(x1420.as_str(), Some("counter" | "gauge"))),
                    at1421,
                    "not a value of the enumeration",
                )?;
            }
            "labels" => {
                refuse(!(x1420.is_object()), at1421, "not object")?;
                for (k1422, x1423) in x1420.as_object().into_iter().flatten() {
                    let at1424 = &At::Key(at1421, k1422);
                    refuse(!(x1423.is_string()), at1424, "not string")?;
                    refuse(
                        chars_above(x1423, 256),
                        at1424,
                        "longer than 256 characters",
                    )?;
                }
            }
            "value" => {
                refuse(!(is_integer(x1420)), at1421, "not integer")?;
                refuse(below(x1420, 0), at1421, "below 0")?;
            }
            _ => {
                return at1421.fail("unknown field");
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
    for (k1425, x1426) in v.as_object().into_iter().flatten() {
        let at1427 = &At::Key(at, k1425);
        match k1425.as_str() {
            "execution_id" => {
                refuse(!(x1426.is_string()), at1427, "not string")?;
                refuse(!fits(&RE_4, x1426), at1427, "does not match ^[0-9a-f]{32}$")?;
            }
            "stored_at_ms" => {
                refuse(!(is_integer(x1426)), at1427, "not integer")?;
                refuse(below(x1426, 0), at1427, "below 0")?;
            }
            "launcher" => {
                check_sandbox_sentry_launcher(x1426, at1427)?;
            }
            "container" => {
                refuse(!(x1426.is_string()), at1427, "not string")?;
                refuse(
                    chars_above(x1426, 1024),
                    at1427,
                    "longer than 1024 characters",
                )?;
            }
            "log" => {
                refuse(!(x1426.is_string()), at1427, "not string")?;
                refuse(
                    chars_above(x1426, 65536),
                    at1427,
                    "longer than 65536 characters",
                )?;
            }
            "log_dropped_bytes" => {
                refuse(!(is_integer(x1426)), at1427, "not integer")?;
                refuse(below(x1426, 0), at1427, "below 0")?;
            }
            "metrics" => {
                refuse(!(x1426.is_array()), at1427, "not array")?;
                refuse(items_above(x1426, 4096), at1427, "more than 4096 items")?;
                for (i, x1428) in x1426.as_array().into_iter().flatten().enumerate() {
                    let at1429 = &At::Index(at1427, i);
                    check_sandbox_sentry_metric(x1428, at1429)?;
                }
            }
            "health" => {
                check_sandbox_sentry_health(x1426, at1427)?;
            }
            "error" => {
                refuse(!(x1426.is_string()), at1427, "not string")?;
                refuse(
                    chars_above(x1426, 1024),
                    at1427,
                    "longer than 1024 characters",
                )?;
            }
            _ => {
                return at1427.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sandbox_sentry_stuck(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "stuck_ms"), at, "missing field stuck_ms")?;
    for (k1430, x1431) in v.as_object().into_iter().flatten() {
        let at1432 = &At::Key(at, k1430);
        match k1430.as_str() {
            "stuck_ms" => {
                refuse(!(is_integer(x1431)), at1432, "not integer")?;
                refuse(below(x1431, 0), at1432, "below 0")?;
            }
            "pid" => {
                refuse(!(is_integer(x1431)), at1432, "not integer")?;
            }
            "tid" => {
                refuse(!(is_integer(x1431)), at1432, "not integer")?;
            }
            "host_tid" => {
                refuse(!(is_integer(x1431)), at1432, "not integer")?;
            }
            "comm" => {
                refuse(!(x1431.is_string()), at1432, "not string")?;
                refuse(chars_above(x1431, 64), at1432, "longer than 64 characters")?;
            }
            "call" => {
                refuse(!(is_integer(x1431)), at1432, "not integer")?;
                refuse(below(x1431, 0), at1432, "below 0")?;
            }
            "request" => {
                refuse(!(x1431.is_string()), at1432, "not string")?;
                refuse(chars_above(x1431, 64), at1432, "longer than 64 characters")?;
            }
            _ => {
                return at1432.fail("unknown field");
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
    for (k1433, x1434) in v.as_object().into_iter().flatten() {
        let at1435 = &At::Key(at, k1433);
        match k1433.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1434, at1435)?;
            }
            "execution_id" => {
                check_execution_id(x1434, at1435)?;
            }
            "sampled_at_ms" => {
                refuse(!(is_integer(x1434)), at1435, "not integer")?;
                refuse(below(x1434, 0), at1435, "below 0")?;
            }
            "host" => {
                check_sandbox_host_usage(x1434, at1435)?;
            }
            "network" => {
                check_sandbox_network_usage(x1434, at1435)?;
            }
            "guest" => {
                check_sandbox_guest_usage(x1434, at1435)?;
            }
            "envd" => {
                check_sandbox_envd_usage(x1434, at1435)?;
            }
            "agent_unresponsive_since_ms" => {
                refuse(!(is_integer(x1434)), at1435, "not integer")?;
                refuse(below(x1434, 0), at1435, "below 0")?;
            }
            _ => {
                return at1435.fail("unknown field");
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
    for (k1436, x1437) in v.as_object().into_iter().flatten() {
        let at1438 = &At::Key(at, k1436);
        match k1436.as_str() {
            "artifact_id" => {
                check_artifact_id(x1437, at1438)?;
            }
            "tenant_id" => {
                check_tenant_id(x1437, at1438)?;
            }
            "compatibility_fingerprint" => {
                refuse(!(x1437.is_string()), at1438, "not string")?;
            }
            "cpu_template" => {
                refuse(!(x1437.is_string()), at1438, "not string")?;
                refuse(chars_below(x1437, 1), at1438, "shorter than 1 characters")?;
            }
            "restore_format" => {
                check_restore_format(x1437, at1438)?;
            }
            "agent_wire" => {
                check_agent_wire(x1437, at1438)?;
            }
            "memory_base" => {
                let matched = usize::from(check_artifact_id(x1437, at1438).is_ok())
                    + usize::from(x1437.is_null());
                refuse(
                    matched != 1,
                    at1438,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "boot_fingerprint" => {
                check_boot_fingerprint(x1437, at1438)?;
            }
            "origin" => {
                check_node_instance_key(x1437, at1438)?;
            }
            "operation_id" => {
                check_operation_id(x1437, at1438)?;
            }
            _ => {
                return at1438.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_sealed_toolkit_source(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "key_id"), at, "missing field key_id")?;
    refuse(missing(v, "sealed"), at, "missing field sealed")?;
    for (k1439, x1440) in v.as_object().into_iter().flatten() {
        let at1441 = &At::Key(at, k1439);
        match k1439.as_str() {
            "key_id" => {
                refuse(!(x1440.is_string()), at1441, "not string")?;
                refuse(
                    !fits(&RE_22, x1440),
                    at1441,
                    "does not match ^[0-9a-f]{16}$",
                )?;
            }
            "sealed" => {
                refuse(!(x1440.is_string()), at1441, "not string")?;
                refuse(chars_below(x1440, 38), at1441, "shorter than 38 characters")?;
                refuse(
                    chars_above(x1440, 131072),
                    at1441,
                    "longer than 131072 characters",
                )?;
                refuse(
                    !fits(&RE_24, x1440),
                    at1441,
                    "does not match ^[A-Za-z0-9_-]+$",
                )?;
            }
            _ => {
                return at1441.fail("unknown field");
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
    for (k1442, x1443) in v.as_object().into_iter().flatten() {
        let at1444 = &At::Key(at, k1442);
        match k1442.as_str() {
            "caller" => {
                check_node_instance_key(x1443, at1444)?;
            }
            "abandon" => {
                check_archive_abandon_request(x1443, at1444)?;
            }
            _ => {
                return at1444.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_archive_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1445, x1446) in v.as_object().into_iter().flatten() {
        let at1447 = &At::Key(at, k1445);
        match k1445.as_str() {
            "caller" => {
                check_node_instance_key(x1446, at1447)?;
            }
            "commit" => {
                check_archive_commit_request(x1446, at1447)?;
            }
            _ => {
                return at1447.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_disk_version_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1448, x1449) in v.as_object().into_iter().flatten() {
        let at1450 = &At::Key(at, k1448);
        match k1448.as_str() {
            "caller" => {
                check_node_instance_key(x1449, at1450)?;
            }
            "commit" => {
                check_disk_version_commit_request(x1449, at1450)?;
            }
            _ => {
                return at1450.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_disk_version_report(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "report"), at, "missing field report")?;
    for (k1451, x1452) in v.as_object().into_iter().flatten() {
        let at1453 = &At::Key(at, k1451);
        match k1451.as_str() {
            "caller" => {
                check_node_instance_key(x1452, at1453)?;
            }
            "report" => {
                check_disk_version_report(x1452, at1453)?;
            }
            _ => {
                return at1453.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_disk_version_roster(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "roster"), at, "missing field roster")?;
    for (k1454, x1455) in v.as_object().into_iter().flatten() {
        let at1456 = &At::Key(at, k1454);
        match k1454.as_str() {
            "caller" => {
                check_node_instance_key(x1455, at1456)?;
            }
            "roster" => {
                check_disk_version_roster(x1455, at1456)?;
            }
            _ => {
                return at1456.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_distributed_templates(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "templates"), at, "missing field templates")?;
    refuse(missing(v, "left_out"), at, "missing field left_out")?;
    for (k1457, x1458) in v.as_object().into_iter().flatten() {
        let at1459 = &At::Key(at, k1457);
        match k1457.as_str() {
            "templates" => {
                refuse(!(x1458.is_array()), at1459, "not array")?;
                refuse(items_above(x1458, 1024), at1459, "more than 1024 items")?;
                for (i, x1460) in x1458.as_array().into_iter().flatten().enumerate() {
                    let at1461 = &At::Index(at1459, i);
                    check_registered_template_ref(x1460, at1461)?;
                }
            }
            "left_out" => {
                refuse(!(is_integer(x1458)), at1459, "not integer")?;
                refuse(below(x1458, 0), at1459, "below 0")?;
            }
            _ => {
                return at1459.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_answer(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1462, x1463) in v.as_object().into_iter().flatten() {
        let at1464 = &At::Key(at, k1462);
        match k1462.as_str() {
            "outcome" => {
                check_archive_commit_outcome(x1463, at1464)?;
            }
            "recovery" => {
                check_handoff_recovery(x1463, at1464)?;
            }
            _ => {
                return at1464.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_handoff_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1465, x1466) in v.as_object().into_iter().flatten() {
        let at1467 = &At::Key(at, k1465);
        match k1465.as_str() {
            "caller" => {
                check_node_instance_key(x1466, at1467)?;
            }
            "request" => {
                check_handoff_commit_request(x1466, at1467)?;
            }
            _ => {
                return at1467.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_commit(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "commit"), at, "missing field commit")?;
    for (k1468, x1469) in v.as_object().into_iter().flatten() {
        let at1470 = &At::Key(at, k1468);
        match k1468.as_str() {
            "caller" => {
                check_node_instance_key(x1469, at1470)?;
            }
            "commit" => {
                check_replica_commit_request(x1469, at1470)?;
            }
            _ => {
                return at1470.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_replica_release(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "caller"), at, "missing field caller")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1471, x1472) in v.as_object().into_iter().flatten() {
        let at1473 = &At::Key(at, k1471);
        match k1471.as_str() {
            "caller" => {
                check_node_instance_key(x1472, at1473)?;
            }
            "release" => {
                check_replica_release_request(x1472, at1473)?;
            }
            _ => {
                return at1473.fail("unknown field");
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
    for (k1474, x1475) in v.as_object().into_iter().flatten() {
        let at1476 = &At::Key(at, k1474);
        match k1474.as_str() {
            "reader" => {
                check_tenant_id(x1475, at1476)?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1475, at1476).is_ok())
                    + usize::from(x1475.is_null());
                refuse(
                    matched != 1,
                    at1476,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1475.is_boolean()), at1476, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1475.is_boolean()), at1476, "not boolean")?;
            }
            _ => {
                return at1476.fail("unknown field");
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
    for (k1477, x1478) in v.as_object().into_iter().flatten() {
        let at1479 = &At::Key(at, k1477);
        match k1477.as_str() {
            "templates" => {
                refuse(!(x1478.is_array()), at1479, "not array")?;
                for (i, x1480) in x1478.as_array().into_iter().flatten().enumerate() {
                    let at1481 = &At::Index(at1479, i);
                    check_store_template_record(x1480, at1481)?;
                }
            }
            "next" => {
                let matched = usize::from(check_store_template_page_m1(x1478, at1479).is_ok())
                    + usize::from(x1478.is_null());
                refuse(
                    matched != 1,
                    at1479,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1479.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_template_proofs(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "objects"), at, "missing field objects")?;
    for (k1482, x1483) in v.as_object().into_iter().flatten() {
        let at1484 = &At::Key(at, k1482);
        match k1482.as_str() {
            "objects" => {
                refuse(!(x1483.is_array()), at1484, "not array")?;
                refuse(items_below(x1483, 1), at1484, "fewer than 1 items")?;
                refuse(items_above(x1483, 64), at1484, "more than 64 items")?;
                for (i, x1485) in x1483.as_array().into_iter().flatten().enumerate() {
                    let at1486 = &At::Index(at1484, i);
                    check_origin_object_name(x1485, at1486)?;
                }
            }
            _ => {
                return at1484.fail("unknown field");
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
    for (k1487, x1488) in v.as_object().into_iter().flatten() {
        let at1489 = &At::Key(at, k1487);
        match k1487.as_str() {
            "runtime" => {
                check_template_runtime(x1488, at1489)?;
            }
            "artifact_id" => {
                check_artifact_id(x1488, at1489)?;
            }
            "owner" => {
                check_tenant_id(x1488, at1489)?;
            }
            "name" => {
                refuse(!(x1488.is_string()), at1489, "not string")?;
                refuse(
                    !fits(&RE_25, x1488),
                    at1489,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "version" => {
                refuse(!(is_integer(x1488)), at1489, "not integer")?;
                refuse(below(x1488, 1), at1489, "below 1")?;
                refuse(above(x1488, 4294967295), at1489, "above 4294967295")?;
            }
            "backend" => {
                check_node_backend(x1488, at1489)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1488, at1489)?;
            }
            "origin" => {
                refuse(!(x1488.is_string()), at1489, "not string")?;
            }
            "durable_location" => {
                refuse(!(x1488.is_string()), at1489, "not string")?;
                refuse(chars_below(x1488, 1), at1489, "shorter than 1 characters")?;
            }
            "copies" => {
                refuse(!(x1488.is_array()), at1489, "not array")?;
                refuse(items_above(x1488, 4096), at1489, "more than 4096 items")?;
                for (i, x1490) in x1488.as_array().into_iter().flatten().enumerate() {
                    let at1491 = &At::Index(at1489, i);
                    check_object_copy_ref(x1490, at1491)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1488.is_array()), at1489, "not array")?;
                refuse(items_above(x1488, 5), at1489, "more than 5 items")?;
                for (i, x1492) in x1488.as_array().into_iter().flatten().enumerate() {
                    let at1493 = &At::Index(at1489, i);
                    refuse(!(x1492.is_object()), at1493, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1488)), at1489, "not integer")?;
                refuse(below(x1488, 0), at1489, "below 0")?;
            }
            "distribution" => {
                let matched = usize::from(check_distribution_level(x1488, at1489).is_ok())
                    + usize::from(x1488.is_null());
                refuse(
                    matched != 1,
                    at1489,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "flat_disk" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "flat_memory" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1488)), at1489, "not integer")?;
            }
            "created" => {
                refuse(!(x1488.is_boolean()), at1489, "not boolean")?;
            }
            "start" => {
                let matched = usize::from(check_template_start(x1488, at1489).is_ok())
                    + usize::from(x1488.is_null());
                refuse(
                    matched != 1,
                    at1489,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "startups" => {
                refuse(!(x1488.is_array()), at1489, "not array")?;
                refuse(items_above(x1488, 8), at1489, "more than 8 items")?;
                for (i, x1494) in x1488.as_array().into_iter().flatten().enumerate() {
                    let at1495 = &At::Index(at1489, i);
                    check_template_startup(x1494, at1495)?;
                }
            }
            "startup_artifacts" => {
                refuse(!(x1488.is_array()), at1489, "not array")?;
                refuse(items_above(x1488, 8), at1489, "more than 8 items")?;
                for (i, x1496) in x1488.as_array().into_iter().flatten().enumerate() {
                    let at1497 = &At::Index(at1489, i);
                    check_internal_artifact_record(x1496, at1497)?;
                }
            }
            "mount_slots" => {
                refuse(!(x1488.is_array()), at1489, "not array")?;
                refuse(items_above(x1488, 16), at1489, "more than 16 items")?;
                for (i, x1498) in x1488.as_array().into_iter().flatten().enumerate() {
                    let at1499 = &At::Index(at1489, i);
                    check_template_mount_slot(x1498, at1499)?;
                }
            }
            "scratch_disks" => {
                refuse(!(x1488.is_array()), at1489, "not array")?;
                refuse(items_above(x1488, 4), at1489, "more than 4 items")?;
                for (i, x1500) in x1488.as_array().into_iter().flatten().enumerate() {
                    let at1501 = &At::Index(at1489, i);
                    check_template_scratch_disk(x1500, at1501)?;
                }
            }
            "tools" => {
                check_template_tools(x1488, at1489)?;
            }
            _ => {
                return at1489.fail("unknown field");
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
    for (k1502, x1503) in v.as_object().into_iter().flatten() {
        let at1504 = &At::Key(at, k1502);
        match k1502.as_str() {
            "runtime" => {
                check_template_runtime(x1503, at1504)?;
            }
            "artifact_id" => {
                check_artifact_id(x1503, at1504)?;
            }
            "owner" => {
                check_tenant_id(x1503, at1504)?;
            }
            "name" => {
                refuse(!(x1503.is_string()), at1504, "not string")?;
                refuse(
                    !fits(&RE_25, x1503),
                    at1504,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "created_by" => {
                refuse(!(x1503.is_string()), at1504, "not string")?;
            }
            "backend" => {
                check_node_backend(x1503, at1504)?;
            }
            "manifest_digest" => {
                check_manifest_digest(x1503, at1504)?;
            }
            "origin" => {
                refuse(!(x1503.is_string()), at1504, "not string")?;
                refuse(chars_below(x1503, 1), at1504, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1503, 128),
                    at1504,
                    "longer than 128 characters",
                )?;
            }
            "durable_location" => {
                refuse(!(x1503.is_string()), at1504, "not string")?;
                refuse(chars_below(x1503, 1), at1504, "shorter than 1 characters")?;
            }
            "object_digests" => {
                refuse(!(x1503.is_array()), at1504, "not array")?;
                refuse(items_above(x1503, 4096), at1504, "more than 4096 items")?;
                refuse(!unique(x1503), at1504, "items repeat")?;
                for (i, x1505) in x1503.as_array().into_iter().flatten().enumerate() {
                    let at1506 = &At::Index(at1504, i);
                    check_manifest_digest(x1505, at1506)?;
                }
            }
            "copies" => {
                refuse(!(x1503.is_array()), at1504, "not array")?;
                refuse(items_above(x1503, 4096), at1504, "more than 4096 items")?;
                for (i, x1507) in x1503.as_array().into_iter().flatten().enumerate() {
                    let at1508 = &At::Index(at1504, i);
                    check_object_copy_ref(x1507, at1508)?;
                }
            }
            "lower_manifests" => {
                refuse(!(x1503.is_array()), at1504, "not array")?;
                refuse(items_above(x1503, 5), at1504, "more than 5 items")?;
                for (i, x1509) in x1503.as_array().into_iter().flatten().enumerate() {
                    let at1510 = &At::Index(at1504, i);
                    refuse(!(x1509.is_object()), at1510, "not object")?;
                }
            }
            "virtual_size" => {
                refuse(!(is_integer(x1503)), at1504, "not integer")?;
                refuse(below(x1503, 0), at1504, "below 0")?;
            }
            "grants" => {
                refuse(!(x1503.is_array()), at1504, "not array")?;
                refuse(items_above(x1503, 1024), at1504, "more than 1024 items")?;
                refuse(!unique(x1503), at1504, "items repeat")?;
                for (i, x1511) in x1503.as_array().into_iter().flatten().enumerate() {
                    let at1512 = &At::Index(at1504, i);
                    check_tenant_id(x1511, at1512)?;
                }
            }
            "start" => {
                check_template_start(x1503, at1504)?;
            }
            "startup" => {
                check_template_startup(x1503, at1504)?;
            }
            "mount_slots" => {
                refuse(!(x1503.is_array()), at1504, "not array")?;
                refuse(items_above(x1503, 16), at1504, "more than 16 items")?;
                for (i, x1513) in x1503.as_array().into_iter().flatten().enumerate() {
                    let at1514 = &At::Index(at1504, i);
                    check_template_mount_slot(x1513, at1514)?;
                }
            }
            "scratch_disks" => {
                refuse(!(x1503.is_array()), at1504, "not array")?;
                refuse(items_above(x1503, 4), at1504, "more than 4 items")?;
                for (i, x1515) in x1503.as_array().into_iter().flatten().enumerate() {
                    let at1516 = &At::Index(at1504, i);
                    check_template_scratch_disk(x1515, at1516)?;
                }
            }
            "verified" => {
                refuse(!(x1503.is_array()), at1504, "not array")?;
                refuse(items_above(x1503, 64), at1504, "more than 64 items")?;
                refuse(!unique(x1503), at1504, "items repeat")?;
                for (i, x1517) in x1503.as_array().into_iter().flatten().enumerate() {
                    let at1518 = &At::Index(at1504, i);
                    check_origin_object_name(x1517, at1518)?;
                }
            }
            "source_artifact_id" => {
                check_artifact_id(x1503, at1504)?;
            }
            "tools_release" => {
                check_tools_release_name(x1503, at1504)?;
            }
            _ => {
                return at1504.fail("unknown field");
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
    for (k1519, x1520) in v.as_object().into_iter().flatten() {
        let at1521 = &At::Key(at, k1519);
        match k1519.as_str() {
            "owner" => {
                check_tenant_id(x1520, at1521)?;
            }
            "template" => {
                check_artifact_id(x1520, at1521)?;
            }
            "startup" => {
                check_template_startup(x1520, at1521)?;
            }
            _ => {
                return at1521.fail("unknown field");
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
    for (k1522, x1523) in v.as_object().into_iter().flatten() {
        let at1524 = &At::Key(at, k1522);
        match k1522.as_str() {
            "owner" => {
                check_tenant_id(x1523, at1524)?;
            }
            "name" => {
                refuse(!(x1523.is_string()), at1524, "not string")?;
            }
            "mark" => {
                refuse(!(is_integer(x1523)), at1524, "not integer")?;
                refuse(below(x1523, 1), at1524, "below 1")?;
            }
            _ => {
                return at1524.fail("unknown field");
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
    for (k1525, x1526) in v.as_object().into_iter().flatten() {
        let at1527 = &At::Key(at, k1525);
        match k1525.as_str() {
            "id" => {
                check_artifact_id(x1526, at1527)?;
            }
            "tenant_id" => {
                check_tenant_id(x1526, at1527)?;
            }
            "state" => {
                check_store_toolkit_state(x1526, at1527)?;
            }
            "description" => {
                refuse(!(x1526.is_string()), at1527, "not string")?;
                refuse(
                    chars_above(x1526, 1024),
                    at1527,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1526, at1527)?;
            }
            "pushed" => {
                refuse(!(x1526.is_boolean()), at1527, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1526, at1527)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1526)), at1527, "not integer")?;
                refuse(below(x1526, 1), at1527, "below 1")?;
            }
            "error" => {
                refuse(!(x1526.is_string()), at1527, "not string")?;
                refuse(
                    chars_above(x1526, 4096),
                    at1527,
                    "longer than 4096 characters",
                )?;
            }
            "operation_id" => {
                check_operation_id(x1526, at1527)?;
            }
            "copy" => {
                refuse(!(x1526.is_string()), at1527, "not string")?;
                refuse(!fits(&RE_4, x1526), at1527, "does not match ^[0-9a-f]{32}$")?;
            }
            "created_at" => {
                refuse(!(is_integer(x1526)), at1527, "not integer")?;
            }
            _ => {
                return at1527.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_store_toolkit_body(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1528, x1529) in v.as_object().into_iter().flatten() {
        let at1530 = &At::Key(at, k1528);
        match k1528.as_str() {
            "description" => {
                refuse(!(x1529.is_string()), at1530, "not string")?;
                refuse(
                    chars_above(x1529, 1024),
                    at1530,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1529, at1530)?;
            }
            "pushed" => {
                refuse(!(x1529.is_boolean()), at1530, "not boolean")?;
            }
            "digest" => {
                check_node_image_digest(x1529, at1530)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1529)), at1530, "not integer")?;
                refuse(below(x1529, 1), at1530, "below 1")?;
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
            "error" => {
                refuse(!(x1529.is_string()), at1530, "not string")?;
                refuse(
                    chars_above(x1529, 4096),
                    at1530,
                    "longer than 4096 characters",
                )?;
            }
            _ => {
                return at1530.fail("unknown field");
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
    for (k1531, x1532) in v.as_object().into_iter().flatten() {
        let at1533 = &At::Key(at, k1531);
        match k1531.as_str() {
            "epoch" => {
                check_feed_epoch(x1532, at1533)?;
            }
            "revision" => {
                refuse(!(is_integer(x1532)), at1533, "not integer")?;
                refuse(below(x1532, 0), at1533, "below 0")?;
            }
            "toolkits" => {
                refuse(!(x1532.is_array()), at1533, "not array")?;
                for (i, x1534) in x1532.as_array().into_iter().flatten().enumerate() {
                    let at1535 = &At::Index(at1533, i);
                    check_store_toolkit(x1534, at1535)?;
                }
            }
            "hosts" => {
                refuse(!(x1532.is_array()), at1533, "not array")?;
                refuse(items_above(x1532, 256), at1533, "more than 256 items")?;
                for (i, x1536) in x1532.as_array().into_iter().flatten().enumerate() {
                    let at1537 = &At::Index(at1533, i);
                    check_toolkit_host(x1536, at1537)?;
                }
            }
            _ => {
                return at1533.fail("unknown field");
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
    for (k1538, x1539) in v.as_object().into_iter().flatten() {
        let at1540 = &At::Key(at, k1538);
        match k1538.as_str() {
            "failure" => {
                let matched = usize::from(check_warm_failure(x1539, at1540).is_ok())
                    + usize::from(x1539.is_null());
                refuse(
                    matched != 1,
                    at1540,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1540.fail("unknown field");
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
    for (k1541, x1542) in v.as_object().into_iter().flatten() {
        let at1543 = &At::Key(at, k1541);
        match k1541.as_str() {
            "tenant_id" => {
                check_tenant_id(x1542, at1543)?;
            }
            "id" => {
                check_warm_profile_id(x1542, at1543)?;
            }
            "source" => {
                check_warm_source(x1542, at1543)?;
            }
            "count" => {
                refuse(!(is_integer(x1542)), at1543, "not integer")?;
                refuse(below(x1542, 1), at1543, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1542)), at1543, "not integer")?;
                refuse(below(x1542, 0), at1543, "below 0")?;
            }
            "network" => {
                check_network_input(x1542, at1543)?;
            }
            "last_failure" => {
                let matched = usize::from(check_warm_failure(x1542, at1543).is_ok())
                    + usize::from(x1542.is_null());
                refuse(
                    matched != 1,
                    at1543,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "created_at" => {
                refuse(!(is_integer(x1542)), at1543, "not integer")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1542)), at1543, "not integer")?;
            }
            _ => {
                return at1543.fail("unknown field");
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
    for (k1544, x1545) in v.as_object().into_iter().flatten() {
        let at1546 = &At::Key(at, k1544);
        match k1544.as_str() {
            "source" => {
                check_warm_source(x1545, at1546)?;
            }
            "count" => {
                refuse(!(is_integer(x1545)), at1546, "not integer")?;
                refuse(below(x1545, 1), at1546, "below 1")?;
            }
            "frozen_count" => {
                refuse(!(is_integer(x1545)), at1546, "not integer")?;
                refuse(below(x1545, 0), at1546, "below 0")?;
            }
            "network" => {
                check_network_input(x1545, at1546)?;
            }
            "budget" => {
                refuse(!(is_integer(x1545)), at1546, "not integer")?;
                refuse(below(x1545, 0), at1546, "below 0")?;
            }
            _ => {
                return at1546.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tcp_readiness(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "port"), at, "missing field port")?;
    for (k1547, x1548) in v.as_object().into_iter().flatten() {
        let at1549 = &At::Key(at, k1547);
        match k1547.as_str() {
            "kind" => {
                refuse(!(x1548.is_string()), at1549, "not string")?;
                refuse(
                    !(matches!(x1548.as_str(), Some("tcp"))),
                    at1549,
                    "not a value of the enumeration",
                )?;
            }
            "port" => {
                refuse(!(is_integer(x1548)), at1549, "not integer")?;
                refuse(below(x1548, 1), at1549, "below 1")?;
                refuse(above(x1548, 65535), at1549, "above 65535")?;
            }
            _ => {
                return at1549.fail("unknown field");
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
    for (k1550, x1551) in v.as_object().into_iter().flatten() {
        let at1552 = &At::Key(at, k1550);
        match k1550.as_str() {
            "epoch" => {
                check_feed_epoch(x1551, at1552)?;
            }
            "reset" => {
                refuse(!(x1551.is_boolean()), at1552, "not boolean")?;
            }
            "generation" => {
                refuse(!(is_integer(x1551)), at1552, "not integer")?;
                refuse(below(x1551, 0), at1552, "below 0")?;
            }
            "entries" => {
                refuse(!(x1551.is_array()), at1552, "not array")?;
                for (i, x1553) in x1551.as_array().into_iter().flatten().enumerate() {
                    let at1554 = &At::Index(at1552, i);
                    check_template_catalog_entry(x1553, at1554)?;
                }
            }
            "complete" => {
                refuse(!(x1551.is_boolean()), at1552, "not boolean")?;
            }
            _ => {
                return at1552.fail("unknown field");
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
    for (k1555, x1556) in v.as_object().into_iter().flatten() {
        let at1557 = &At::Key(at, k1555);
        match k1555.as_str() {
            "owner" => {
                check_tenant_id(x1556, at1557)?;
            }
            "name" => {
                refuse(!(x1556.is_string()), at1557, "not string")?;
            }
            "latest" => {
                check_template_catalog_version(x1556, at1557)?;
            }
            "ready_snapshot" => {
                let matched = usize::from(check_template_catalog_version(x1556, at1557).is_ok())
                    + usize::from(x1556.is_null());
                refuse(
                    matched != 1,
                    at1557,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1557.fail("unknown field");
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
    for (k1558, x1559) in v.as_object().into_iter().flatten() {
        let at1560 = &At::Key(at, k1558);
        match k1558.as_str() {
            "epoch" => {
                check_feed_epoch(x1559, at1560)?;
            }
            "generation" => {
                refuse(!(is_integer(x1559)), at1560, "not integer")?;
                refuse(below(x1559, 0), at1560, "below 0")?;
            }
            "entries" => {
                refuse(!(x1559.is_array()), at1560, "not array")?;
                for (i, x1561) in x1559.as_array().into_iter().flatten().enumerate() {
                    let at1562 = &At::Index(at1560, i);
                    check_template_catalog_entry(x1561, at1562)?;
                }
            }
            "next" => {
                let matched = usize::from(check_template_catalog_page_m1(x1559, at1560).is_ok())
                    + usize::from(x1559.is_null());
                refuse(
                    matched != 1,
                    at1560,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1560.fail("unknown field");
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
    for (k1563, x1564) in v.as_object().into_iter().flatten() {
        let at1565 = &At::Key(at, k1563);
        match k1563.as_str() {
            "record" => {
                check_store_template_record(x1564, at1565)?;
            }
            "published" => {
                refuse(!(x1564.is_boolean()), at1565, "not boolean")?;
            }
            "grants" => {
                refuse(!(x1564.is_array()), at1565, "not array")?;
                refuse(items_above(x1564, 1024), at1565, "more than 1024 items")?;
                for (i, x1566) in x1564.as_array().into_iter().flatten().enumerate() {
                    let at1567 = &At::Index(at1565, i);
                    check_tenant_id(x1566, at1567)?;
                }
            }
            "ready" => {
                refuse(!(x1564.is_boolean()), at1565, "not boolean")?;
            }
            _ => {
                return at1565.fail("unknown field");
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
    for (k1568, x1569) in v.as_object().into_iter().flatten() {
        let at1570 = &At::Key(at, k1568);
        match k1568.as_str() {
            "logical_sector_bytes" => {
                refuse(!(is_integer(x1569)), at1570, "not integer")?;
                refuse(below(x1569, 1), at1570, "below 1")?;
            }
            "physical_sector_bytes" => {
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
    for (k1571, x1572) in v.as_object().into_iter().flatten() {
        let at1573 = &At::Key(at, k1571);
        match k1571.as_str() {
            "sha256" => {
                refuse(!(x1572.is_string()), at1573, "not string")?;
                refuse(!fits(&RE_1, x1572), at1573, "does not match ^[0-9a-f]{64}$")?;
            }
            "size_bytes" => {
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
    for (k1574, x1575) in v.as_object().into_iter().flatten() {
        let at1576 = &At::Key(at, k1574);
        match k1574.as_str() {
            "kind" => {
                refuse(!(x1575.is_string()), at1576, "not string")?;
                refuse(
                    !(matches!(x1575.as_str(), Some("uefi"))),
                    at1576,
                    "not a value of the enumeration",
                )?;
            }
            "firmware" => {
                check_template_firmware(x1575, at1576)?;
            }
            "firmware_state" => {
                refuse(!(x1575.is_string()), at1576, "not string")?;
                refuse(
                    !(matches!(x1575.as_str(), Some("volatile"))),
                    at1576,
                    "not a value of the enumeration",
                )?;
            }
            "disk" => {
                check_template_disk_sectors(x1575, at1576)?;
            }
            "vm_shape" => {
                check_template_vm_shape(x1575, at1576)?;
            }
            _ => {
                return at1576.fail("unknown field");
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
    for (k1577, x1578) in v.as_object().into_iter().flatten() {
        let at1579 = &At::Key(at, k1577);
        match k1577.as_str() {
            "action" => {
                check_template_hook_action(x1578, at1579)?;
            }
            "mode" => {
                check_template_hook_mode(x1578, at1579)?;
            }
            "on_failure" => {
                check_template_hook_failure(x1578, at1579)?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1578)), at1579, "not integer")?;
                refuse(below(x1578, 100), at1579, "below 100")?;
                refuse(above(x1578, 600000), at1579, "above 600000")?;
            }
            "on_expiry_abort" => {
                check_template_expiry_hook_abort(x1578, at1579)?;
            }
            _ => {
                return at1579.fail("unknown field");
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
    for (k1580, x1581) in v.as_object().into_iter().flatten() {
        let at1582 = &At::Key(at, k1580);
        match k1580.as_str() {
            "before_checkpoint" => {
                check_template_hook(x1581, at1582)?;
            }
            "after_restore" => {
                check_template_hook(x1581, at1582)?;
            }
            _ => {
                return at1582.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_kernel_boot(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    for (k1583, x1584) in v.as_object().into_iter().flatten() {
        let at1585 = &At::Key(at, k1583);
        match k1583.as_str() {
            "kind" => {
                refuse(!(x1584.is_string()), at1585, "not string")?;
                refuse(
                    !(matches!(x1584.as_str(), Some("linux_kernel"))),
                    at1585,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1585.fail("unknown field");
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
    for (k1586, x1587) in v.as_object().into_iter().flatten() {
        let at1588 = &At::Key(at, k1586);
        match k1586.as_str() {
            "probe" => {
                check_template_liveness_probe(x1587, at1588)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1587)), at1588, "not integer")?;
                refuse(below(x1587, 1000), at1588, "below 1000")?;
                refuse(above(x1587, 600000), at1588, "above 600000")?;
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1587)), at1588, "not integer")?;
                refuse(below(x1587, 100), at1588, "below 100")?;
                refuse(above(x1587, 60000), at1588, "above 60000")?;
            }
            "failure_threshold" => {
                refuse(!(is_integer(x1587)), at1588, "not integer")?;
                refuse(below(x1587, 1), at1588, "below 1")?;
                refuse(above(x1587, 100), at1588, "above 100")?;
            }
            "initial_delay_ms" => {
                refuse(!(is_integer(x1587)), at1588, "not integer")?;
                refuse(below(x1587, 0), at1588, "below 0")?;
                refuse(above(x1587, 3600000), at1588, "above 3600000")?;
            }
            _ => {
                return at1588.fail("unknown field");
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
    for (k1589, x1590) in v.as_object().into_iter().flatten() {
        let at1591 = &At::Key(at, k1589);
        match k1589.as_str() {
            "name" => {
                refuse(!(x1590.is_string()), at1591, "not string")?;
                refuse(chars_above(x1590, 32), at1591, "longer than 32 characters")?;
                refuse(
                    !fits(&RE_13, x1590),
                    at1591,
                    "does not match ^[a-z0-9]([a-z0-9._-]*[a-z0-9])?$",
                )?;
            }
            "guest_path" => {
                refuse(!(x1590.is_string()), at1591, "not string")?;
                refuse(chars_below(x1590, 2), at1591, "shorter than 2 characters")?;
                refuse(
                    chars_above(x1590, 4096),
                    at1591,
                    "longer than 4096 characters",
                )?;
            }
            "provider" => {
                refuse(!(x1590.is_string()), at1591, "not string")?;
                refuse(chars_above(x1590, 64), at1591, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_14, x1590),
                    at1591,
                    "does not match ^[a-z0-9][a-z0-9.-]*$",
                )?;
            }
            "volume" => {
                refuse(!(x1590.is_string()), at1591, "not string")?;
                refuse(chars_below(x1590, 1), at1591, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1590, 256),
                    at1591,
                    "longer than 256 characters",
                )?;
            }
            "access" => {
                check_sandbox_mount_access(x1590, at1591)?;
            }
            "required" => {
                refuse(!(x1590.is_boolean()), at1591, "not boolean")?;
            }
            _ => {
                return at1591.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_platform(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "os"), at, "missing field os")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    for (k1592, x1593) in v.as_object().into_iter().flatten() {
        let at1594 = &At::Key(at, k1592);
        match k1592.as_str() {
            "os" => {
                refuse(!(x1593.is_string()), at1594, "not string")?;
                refuse(
                    !(matches!(
                        x1593.as_str(),
                        Some("linux" | "android" | "windows" | "macos")
                    )),
                    at1594,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1593.is_string()), at1594, "not string")?;
                refuse(
                    !(matches!(x1593.as_str(), Some("x86_64" | "aarch64"))),
                    at1594,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1594.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_prime_command(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "argv"), at, "missing field argv")?;
    refuse(missing(v, "timeout_ms"), at, "missing field timeout_ms")?;
    for (k1595, x1596) in v.as_object().into_iter().flatten() {
        let at1597 = &At::Key(at, k1595);
        match k1595.as_str() {
            "argv" => {
                refuse(!(x1596.is_array()), at1597, "not array")?;
                refuse(items_below(x1596, 1), at1597, "fewer than 1 items")?;
                refuse(items_above(x1596, 256), at1597, "more than 256 items")?;
                for (i, x1598) in x1596.as_array().into_iter().flatten().enumerate() {
                    let at1599 = &At::Index(at1597, i);
                    refuse(!(x1598.is_string()), at1599, "not string")?;
                    refuse(chars_below(x1598, 1), at1599, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1598, 4096),
                        at1599,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "timeout_ms" => {
                refuse(!(is_integer(x1596)), at1597, "not integer")?;
                refuse(below(x1596, 100), at1597, "below 100")?;
                refuse(above(x1596, 600000), at1597, "above 600000")?;
            }
            _ => {
                return at1597.fail("unknown field");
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
    for (k1600, x1601) in v.as_object().into_iter().flatten() {
        let at1602 = &At::Key(at, k1600);
        match k1600.as_str() {
            "request" => {
                check_node_template_publish_request(x1601, at1602)?;
            }
            "backend" => {
                check_node_backend(x1601, at1602)?;
            }
            "name" => {
                refuse(!(x1601.is_string()), at1602, "not string")?;
                refuse(
                    !fits(&RE_25, x1601),
                    at1602,
                    "does not match ^[a-z0-9][a-z0-9._-]{0,127}$",
                )?;
            }
            "artifact_id" => {
                check_artifact_id(x1601, at1602)?;
            }
            "grants" => {
                refuse(!(x1601.is_array()), at1602, "not array")?;
                refuse(items_above(x1601, 1024), at1602, "more than 1024 items")?;
                refuse(!unique(x1601), at1602, "items repeat")?;
                for (i, x1603) in x1601.as_array().into_iter().flatten().enumerate() {
                    let at1604 = &At::Index(at1602, i);
                    check_tenant_id(x1603, at1604)?;
                }
            }
            "start" => {
                check_template_start(x1601, at1602)?;
            }
            "startup" => {
                check_published_startup_plan(x1601, at1602)?;
            }
            _ => {
                return at1602.fail("unknown field");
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
    for (k1605, x1606) in v.as_object().into_iter().flatten() {
        let at1607 = &At::Key(at, k1605);
        match k1605.as_str() {
            "probe" => {
                check_readiness_probe(x1606, at1607)?;
            }
            "period_ms" => {
                refuse(!(is_integer(x1606)), at1607, "not integer")?;
                refuse(below(x1606, 100), at1607, "below 100")?;
                refuse(above(x1606, 60000), at1607, "above 60000")?;
            }
            "timeout_secs" => {
                refuse(!(is_integer(x1606)), at1607, "not integer")?;
                refuse(below(x1606, 1), at1607, "below 1")?;
                refuse(above(x1606, 1800), at1607, "above 1800")?;
            }
            _ => {
                return at1607.fail("unknown field");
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
    for (k1608, x1609) in v.as_object().into_iter().flatten() {
        let at1610 = &At::Key(at, k1608);
        match k1608.as_str() {
            "platform" => {
                check_template_platform(x1609, at1610)?;
            }
            "boot" => {
                let matched = usize::from(check_template_kernel_boot(x1609, at1610).is_ok())
                    + usize::from(check_template_firmware_boot(x1609, at1610).is_ok());
                refuse(
                    matched != 1,
                    at1610,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1610.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_scratch_disk(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "fs"), at, "missing field fs")?;
    for (k1611, x1612) in v.as_object().into_iter().flatten() {
        let at1613 = &At::Key(at, k1611);
        match k1611.as_str() {
            "size_bytes" => {
                refuse(!(is_integer(x1612)), at1613, "not integer")?;
                refuse(below(x1612, 1), at1613, "below 1")?;
            }
            "fs" => {
                check_node_mount_ephemeral_fs(x1612, at1613)?;
            }
            _ => {
                return at1613.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_sentry_options(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    for (k1614, x1615) in v.as_object().into_iter().flatten() {
        let at1616 = &At::Key(at, k1614);
        match k1614.as_str() {
            "cpu_mitigations" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "indirect_branch_barrier" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "user_namespace" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "landlock_file_rules" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "tenant_root" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "randomize_kstack_offset" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "init_on_alloc" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "multicast" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "urgent_data" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "congestion_control" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "socket_timestamps" => {
                refuse(!(x1615.is_boolean()), at1616, "not boolean")?;
            }
            "network_namespaces_max" => {
                refuse(!(is_integer(x1615)), at1616, "not integer")?;
                refuse(below(x1615, 0), at1616, "below 0")?;
                refuse(above(x1615, 64), at1616, "above 64")?;
            }
            _ => {
                return at1616.fail("unknown field");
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
    for (k1617, x1618) in v.as_object().into_iter().flatten() {
        let at1619 = &At::Key(at, k1617);
        match k1617.as_str() {
            "stop" => {
                check_application_stop(x1618, at1619)?;
            }
            "environment_reader_gid" => {
                refuse(!(is_integer(x1618)), at1619, "not integer")?;
                refuse(below(x1618, 0), at1619, "below 0")?;
                refuse(above(x1618, 4294967294), at1619, "above 4294967294")?;
            }
            "argv" => {
                refuse(!(x1618.is_array()), at1619, "not array")?;
                refuse(items_below(x1618, 1), at1619, "fewer than 1 items")?;
                refuse(items_above(x1618, 256), at1619, "more than 256 items")?;
                for (i, x1620) in x1618.as_array().into_iter().flatten().enumerate() {
                    let at1621 = &At::Index(at1619, i);
                    refuse(!(x1620.is_string()), at1621, "not string")?;
                    refuse(chars_below(x1620, 1), at1621, "shorter than 1 characters")?;
                    refuse(
                        chars_above(x1620, 4096),
                        at1621,
                        "longer than 4096 characters",
                    )?;
                }
            }
            "env" => {
                refuse(!(x1618.is_object()), at1619, "not object")?;
                refuse(fields_above(x1618, 128), at1619, "more than 128 fields")?;
                for (k1622, x1623) in x1618.as_object().into_iter().flatten() {
                    let at1624 = &At::Key(at1619, k1622);
                    refuse(!(x1623.is_string()), at1624, "not string")?;
                    refuse(
                        chars_above(x1623, 32768),
                        at1624,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "cwd" => {
                let matched = usize::from(check_template_start_m1(x1618, at1619).is_ok())
                    + usize::from(x1618.is_null());
                refuse(
                    matched != 1,
                    at1619,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "user" => {
                let matched = usize::from(check_template_start_m2(x1618, at1619).is_ok())
                    + usize::from(x1618.is_null());
                refuse(
                    matched != 1,
                    at1619,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "readiness" => {
                check_template_readiness(x1618, at1619)?;
            }
            "liveness" => {
                check_template_liveness(x1618, at1619)?;
            }
            "restart" => {
                check_template_restart(x1618, at1619)?;
            }
            "envd" => {
                refuse(!(x1618.is_boolean()), at1619, "not boolean")?;
            }
            "sentry" => {
                refuse(!(x1618.is_boolean()), at1619, "not boolean")?;
            }
            "sentry_options" => {
                check_template_sentry_options(x1618, at1619)?;
            }
            "disk_atime" => {
                check_disk_atime(x1618, at1619)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1618)), at1619, "not integer")?;
                refuse(below(x1618, 1), at1619, "below 1")?;
                refuse(above(x1618, 1048576), at1619, "above 1048576")?;
            }
            "hooks" => {
                check_template_hooks(x1618, at1619)?;
            }
            "prime" => {
                refuse(!(x1618.is_array()), at1619, "not array")?;
                refuse(items_below(x1618, 1), at1619, "fewer than 1 items")?;
                refuse(items_above(x1618, 32), at1619, "more than 32 items")?;
                for (i, x1625) in x1618.as_array().into_iter().flatten().enumerate() {
                    let at1626 = &At::Index(at1619, i);
                    check_template_prime_command(x1625, at1626)?;
                }
            }
            _ => {
                return at1619.fail("unknown field");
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
    for (k1627, x1628) in v.as_object().into_iter().flatten() {
        let at1629 = &At::Key(at, k1627);
        match k1627.as_str() {
            "sentry" => {
                check_template_sentry_options(x1628, at1629)?;
            }
            "disk_atime" => {
                check_disk_atime(x1628, at1629)?;
            }
            "dev_shm_mib" => {
                refuse(!(is_integer(x1628)), at1629, "not integer")?;
                refuse(below(x1628, 1), at1629, "below 1")?;
                refuse(above(x1628, 1048576), at1629, "above 1048576")?;
            }
            "before_checkpoint" => {
                refuse(!(x1628.is_boolean()), at1629, "not boolean")?;
            }
            "after_restore" => {
                refuse(!(x1628.is_boolean()), at1629, "not boolean")?;
            }
            _ => {
                return at1629.fail("unknown field");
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
    for (k1630, x1631) in v.as_object().into_iter().flatten() {
        let at1632 = &At::Key(at, k1630);
        match k1630.as_str() {
            "artifact_id" => {
                check_artifact_id(x1631, at1632)?;
            }
            "vcpus" => {
                refuse(!(is_integer(x1631)), at1632, "not integer")?;
                refuse(below(x1631, 1), at1632, "below 1")?;
            }
            "mem_mib" => {
                refuse(!(is_integer(x1631)), at1632, "not integer")?;
                refuse(below(x1631, 128), at1632, "below 128")?;
            }
            "network" => {
                check_guest_network_shape(x1631, at1632)?;
            }
            "class" => {
                check_node_class(x1631, at1632)?;
            }
            "tools_drive_digest" => {
                refuse(!(x1631.is_string()), at1632, "not string")?;
                refuse(
                    !fits(&RE_3, x1631),
                    at1632,
                    "does not match ^sha256:[0-9a-f]{64}$",
                )?;
            }
            "built_at" => {
                refuse(!(is_integer(x1631)), at1632, "not integer")?;
            }
            "producer" => {
                check_template_startup_producer(x1631, at1632)?;
            }
            _ => {
                return at1632.fail("unknown field");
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
    for (k1633, x1634) in v.as_object().into_iter().flatten() {
        let at1635 = &At::Key(at, k1633);
        match k1633.as_str() {
            "accepted_fence" => {
                refuse(!(is_integer(x1634)), at1635, "not integer")?;
                refuse(below(x1634, 1), at1635, "below 1")?;
            }
            "accepted_revision" => {
                refuse(!(is_integer(x1634)), at1635, "not integer")?;
                refuse(below(x1634, 1), at1635, "below 1")?;
            }
            "refused" => {
                refuse(!(x1634.is_array()), at1635, "not array")?;
                refuse(items_above(x1634, 1024), at1635, "more than 1024 items")?;
                for (i, x1636) in x1634.as_array().into_iter().flatten().enumerate() {
                    let at1637 = &At::Index(at1635, i);
                    check_template_target_refusal(x1636, at1637)?;
                }
            }
            _ => {
                return at1635.fail("unknown field");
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
    for (k1638, x1639) in v.as_object().into_iter().flatten() {
        let at1640 = &At::Key(at, k1638);
        match k1638.as_str() {
            "fence" => {
                refuse(!(is_integer(x1639)), at1640, "not integer")?;
                refuse(below(x1639, 1), at1640, "below 1")?;
            }
            "revision" => {
                refuse(!(is_integer(x1639)), at1640, "not integer")?;
                refuse(below(x1639, 1), at1640, "below 1")?;
            }
            "templates" => {
                refuse(!(x1639.is_array()), at1640, "not array")?;
                refuse(items_above(x1639, 1024), at1640, "more than 1024 items")?;
                for (i, x1641) in x1639.as_array().into_iter().flatten().enumerate() {
                    let at1642 = &At::Index(at1640, i);
                    check_registered_template_ref(x1641, at1642)?;
                }
            }
            "toolkits" => {
                refuse(!(x1639.is_array()), at1640, "not array")?;
                refuse(items_above(x1639, 8192), at1640, "more than 8192 items")?;
                for (i, x1643) in x1639.as_array().into_iter().flatten().enumerate() {
                    let at1644 = &At::Index(at1640, i);
                    check_pushed_toolkit(x1643, at1644)?;
                }
            }
            "tools" => {
                refuse(!(x1639.is_array()), at1640, "not array")?;
                refuse(items_above(x1639, 256), at1640, "more than 256 items")?;
                for (i, x1645) in x1639.as_array().into_iter().flatten().enumerate() {
                    let at1646 = &At::Index(at1640, i);
                    check_tools_image(x1645, at1646)?;
                }
            }
            "kernels" => {
                refuse(!(x1639.is_array()), at1640, "not array")?;
                refuse(items_above(x1639, 256), at1640, "more than 256 items")?;
                for (i, x1647) in x1639.as_array().into_iter().flatten().enumerate() {
                    let at1648 = &At::Index(at1640, i);
                    check_tools_kernel(x1647, at1648)?;
                }
            }
            _ => {
                return at1640.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_target_refusal(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "artifact_id"), at, "missing field artifact_id")?;
    refuse(missing(v, "reason"), at, "missing field reason")?;
    for (k1649, x1650) in v.as_object().into_iter().flatten() {
        let at1651 = &At::Key(at, k1649);
        match k1649.as_str() {
            "artifact_id" => {
                check_artifact_id(x1650, at1651)?;
            }
            "reason" => {
                refuse(!(x1650.is_string()), at1651, "not string")?;
                refuse(
                    !(matches!(
                        x1650.as_str(),
                        Some(
                            "origin_not_read"
                                | "backend_not_linked"
                                | "kernel_not_pinned"
                                | "duplicate"
                                | "disks_not_served"
                        )
                    )),
                    at1651,
                    "not a value of the enumeration",
                )?;
            }
            _ => {
                return at1651.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_tools(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    refuse(missing(v, "image"), at, "missing field image")?;
    for (k1652, x1653) in v.as_object().into_iter().flatten() {
        let at1654 = &At::Key(at, k1652);
        match k1652.as_str() {
            "release" => {
                check_tools_release_name(x1653, at1654)?;
            }
            "image" => {
                check_tools_image(x1653, at1654)?;
            }
            "kernels" => {
                refuse(!(x1653.is_array()), at1654, "not array")?;
                refuse(items_below(x1653, 1), at1654, "fewer than 1 items")?;
                refuse(items_above(x1653, 2), at1654, "more than 2 items")?;
                for (i, x1655) in x1653.as_array().into_iter().flatten().enumerate() {
                    let at1656 = &At::Index(at1654, i);
                    check_tools_kernel(x1655, at1656)?;
                }
            }
            _ => {
                return at1654.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_template_vm_shape(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "vcpus"), at, "missing field vcpus")?;
    refuse(missing(v, "memory_mib"), at, "missing field memory_mib")?;
    for (k1657, x1658) in v.as_object().into_iter().flatten() {
        let at1659 = &At::Key(at, k1657);
        match k1657.as_str() {
            "vcpus" => {
                refuse(!(is_integer(x1658)), at1659, "not integer")?;
                refuse(below(x1658, 1), at1659, "below 1")?;
            }
            "memory_mib" => {
                refuse(!(is_integer(x1658)), at1659, "not integer")?;
                refuse(below(x1658, 1), at1659, "below 1")?;
            }
            _ => {
                return at1659.fail("unknown field");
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
    for (k1660, x1661) in v.as_object().into_iter().flatten() {
        let at1662 = &At::Key(at, k1660);
        match k1660.as_str() {
            "tenant_id" => {
                check_tenant_id(x1661, at1662)?;
            }
            "archived" => {
                refuse(!(is_integer(x1661)), at1662, "not integer")?;
                refuse(below(x1661, 1), at1662, "below 1")?;
            }
            _ => {
                return at1662.fail("unknown field");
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
    for (k1663, x1664) in v.as_object().into_iter().flatten() {
        let at1665 = &At::Key(at, k1663);
        match k1663.as_str() {
            "tenant_id" => {
                check_tenant_id(x1664, at1665)?;
            }
            "auth_epoch" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "network_ceiling" => {
                check_network_policy_reference(x1664, at1665)?;
            }
            "revoked" => {
                refuse(!(x1664.is_boolean()), at1665, "not boolean")?;
            }
            "quota_mode" => {
                check_quota_mode(x1664, at1665)?;
            }
            "quota_limit" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "quota_margin" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "redis_degrade" => {
                check_redis_degrade_mode(x1664, at1665)?;
            }
            "local_bucket_capacity" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "local_refill_per_second" => {
                refuse(!(x1664.is_number()), at1665, "not number")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "archive_target" => {
                check_archive_target(x1664, at1665)?;
            }
            "archive_after_secs" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "artifact_sharing" => {
                check_artifact_sharing(x1664, at1665)?;
            }
            "fork_max" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 1), at1665, "below 1")?;
            }
            "sandbox_vcpus_max" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 1), at1665, "below 1")?;
            }
            "sandbox_mem_mib_max" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 1), at1665, "below 1")?;
            }
            "default_class" => {
                check_sandbox_class(x1664, at1665)?;
            }
            "max_class" => {
                check_sandbox_class(x1664, at1665)?;
            }
            "remote_memory" => {
                check_remote_memory_backends(x1664, at1665)?;
            }
            "rootfs" => {
                check_rootfs_realizations(x1664, at1665)?;
            }
            "virt" => {
                check_tenant_virt(x1664, at1665)?;
            }
            "replica_period_secs" => {
                check_replica_period_secs(x1664, at1665)?;
            }
            "data_disk_gib_max" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "disk_version_keep_last_count" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
                refuse(above(x1664, 4294967295), at1665, "above 4294967295")?;
            }
            "durable_disk_version_gib_max" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "durable_disk_version_max" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 0), at1665, "below 0")?;
            }
            "config_revision" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
                refuse(below(x1664, 1), at1665, "below 1")?;
            }
            "updated_at" => {
                refuse(!(is_integer(x1664)), at1665, "not integer")?;
            }
            _ => {
                return at1665.fail("unknown field");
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
    for (k1666, x1667) in v.as_object().into_iter().flatten() {
        let at1668 = &At::Key(at, k1666);
        match k1666.as_str() {
            "epoch" => {
                check_feed_epoch(x1667, at1668)?;
            }
            "revision" => {
                refuse(!(is_integer(x1667)), at1668, "not integer")?;
                refuse(below(x1667, 0), at1668, "below 0")?;
            }
            "template_generation" => {
                refuse(!(is_integer(x1667)), at1668, "not integer")?;
                refuse(below(x1667, 0), at1668, "below 0")?;
            }
            "policies" => {
                refuse(!(x1667.is_array()), at1668, "not array")?;
                for (i, x1669) in x1667.as_array().into_iter().flatten().enumerate() {
                    let at1670 = &At::Index(at1668, i);
                    check_tenant_policy(x1669, at1670)?;
                }
            }
            "warm_profiles" => {
                refuse(!(x1667.is_array()), at1668, "not array")?;
                for (i, x1671) in x1667.as_array().into_iter().flatten().enumerate() {
                    let at1672 = &At::Index(at1668, i);
                    check_store_warm_profile(x1671, at1672)?;
                }
            }
            "warm_templates" => {
                refuse(!(x1667.is_array()), at1668, "not array")?;
                for (i, x1673) in x1667.as_array().into_iter().flatten().enumerate() {
                    let at1674 = &At::Index(at1668, i);
                    check_warm_template_view(x1673, at1674)?;
                }
            }
            _ => {
                return at1668.fail("unknown field");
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
    for (k1675, x1676) in v.as_object().into_iter().flatten() {
        let at1677 = &At::Key(at, k1675);
        match k1675.as_str() {
            "tenant_id" => {
                check_tenant_id(x1676, at1677)?;
            }
            "name" => {
                check_tenant_name(x1676, at1677)?;
            }
            "created_at" => {
                refuse(!(is_integer(x1676)), at1677, "not integer")?;
            }
            _ => {
                return at1677.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tenant_registration(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "name"), at, "missing field name")?;
    for (k1678, x1679) in v.as_object().into_iter().flatten() {
        let at1680 = &At::Key(at, k1678);
        match k1678.as_str() {
            "name" => {
                check_tenant_name(x1679, at1680)?;
            }
            _ => {
                return at1680.fail("unknown field");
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
    for (k1681, x1682) in v.as_object().into_iter().flatten() {
        let at1683 = &At::Key(at, k1681);
        match k1681.as_str() {
            "bytes_per_sec" => {
                refuse(
                    !(is_integer(x1682) || x1682.is_null()),
                    at1683,
                    "not integer or null",
                )?;
                refuse(below(x1682, 1), at1683, "below 1")?;
            }
            "operations_per_sec" => {
                refuse(
                    !(is_integer(x1682) || x1682.is_null()),
                    at1683,
                    "not integer or null",
                )?;
                refuse(below(x1682, 1), at1683, "below 1")?;
            }
            "burst_secs" => {
                refuse(!(is_integer(x1682)), at1683, "not integer")?;
                refuse(below(x1682, 1), at1683, "below 1")?;
                refuse(above(x1682, 3600), at1683, "above 3600")?;
            }
            _ => {
                return at1683.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_build_plan(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "request"), at, "missing field request")?;
    for (k1684, x1685) in v.as_object().into_iter().flatten() {
        let at1686 = &At::Key(at, k1684);
        match k1684.as_str() {
            "request" => {
                check_node_toolkit_build_request(x1685, at1686)?;
            }
            "sealed_source" => {
                check_sealed_toolkit_source(x1685, at1686)?;
            }
            _ => {
                return at1686.fail("unknown field");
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
    for (k1687, x1688) in v.as_object().into_iter().flatten() {
        let at1689 = &At::Key(at, k1687);
        match k1687.as_str() {
            "hosts" => {
                refuse(!(x1688.is_array()), at1689, "not array")?;
                refuse(items_above(x1688, 256), at1689, "more than 256 items")?;
                refuse(!unique(x1688), at1689, "items repeat")?;
                for (i, x1690) in x1688.as_array().into_iter().flatten().enumerate() {
                    let at1691 = &At::Index(at1689, i);
                    check_toolkit_host(x1690, at1691)?;
                }
            }
            _ => {
                return at1689.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_push_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1692, x1693) in v.as_object().into_iter().flatten() {
        let at1694 = &At::Key(at, k1692);
        match k1692.as_str() {
            "tenant_id" => {
                check_tenant_id(x1693, at1694)?;
            }
            "pushed" => {
                refuse(!(x1693.is_boolean()), at1694, "not boolean")?;
            }
            _ => {
                return at1694.fail("unknown field");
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
    for (k1695, x1696) in v.as_object().into_iter().flatten() {
        let at1697 = &At::Key(at, k1695);
        match k1695.as_str() {
            "operation_id" => {
                check_operation_id(x1696, at1697)?;
            }
            "holder" => {
                refuse(!(x1696.is_string()), at1697, "not string")?;
            }
            "lease_fence" => {
                refuse(!(is_integer(x1696)), at1697, "not integer")?;
                refuse(below(x1696, 1), at1697, "below 1")?;
            }
            "digest" => {
                check_node_image_digest(x1696, at1697)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1696)), at1697, "not integer")?;
                refuse(below(x1696, 1), at1697, "below 1")?;
            }
            "origin_id" => {
                check_origin_id(x1696, at1697)?;
            }
            "origin" => {
                refuse(!(x1696.is_string()), at1697, "not string")?;
                refuse(chars_below(x1696, 1), at1697, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1696, 256),
                    at1697,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1697.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_toolkit_stage(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "owner"), at, "missing field owner")?;
    refuse(missing(v, "pushed"), at, "missing field pushed")?;
    for (k1698, x1699) in v.as_object().into_iter().flatten() {
        let at1700 = &At::Key(at, k1698);
        match k1698.as_str() {
            "description" => {
                refuse(!(x1699.is_string()), at1700, "not string")?;
                refuse(
                    chars_above(x1699, 1024),
                    at1700,
                    "longer than 1024 characters",
                )?;
            }
            "owner" => {
                check_node_toolkit_owner(x1699, at1700)?;
            }
            "pushed" => {
                refuse(!(x1699.is_boolean()), at1700, "not boolean")?;
            }
            _ => {
                return at1700.fail("unknown field");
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
    for (k1701, x1702) in v.as_object().into_iter().flatten() {
        let at1703 = &At::Key(at, k1701);
        match k1701.as_str() {
            "system" => {
                refuse(!(x1702.is_string()), at1703, "not string")?;
                refuse(
                    !(matches!(x1702.as_str(), Some("linux" | "windows" | "macos"))),
                    at1703,
                    "not a value of the enumeration",
                )?;
            }
            "architecture" => {
                refuse(!(x1702.is_string()), at1703, "not string")?;
                refuse(
                    !(matches!(x1702.as_str(), Some("x86_64" | "aarch64"))),
                    at1703,
                    "not a value of the enumeration",
                )?;
            }
            "flavor" => {
                refuse(!(x1702.is_string()), at1703, "not string")?;
                refuse(
                    !(matches!(x1702.as_str(), Some("plain" | "envd" | "agent"))),
                    at1703,
                    "not a value of the enumeration",
                )?;
            }
            "digest" => {
                check_node_image_digest(x1702, at1703)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1702)), at1703, "not integer")?;
                refuse(below(x1702, 1), at1703, "below 1")?;
            }
            "format" => {
                refuse(!(x1702.is_string()), at1703, "not string")?;
                refuse(
                    !(matches!(x1702.as_str(), Some("tools-erofs" | "agent-disk-fat32"))),
                    at1703,
                    "not a value of the enumeration",
                )?;
            }
            "tools_version" => {
                refuse(!(x1702.is_string()), at1703, "not string")?;
                refuse(
                    !fits(&RE_6, x1702),
                    at1703,
                    "does not match ^(0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})[.](0|[1-9][0-9]{0,4})$",
                )?;
            }
            "agent_wire" => {
                check_agent_wire(x1702, at1703)?;
            }
            "envd_version" => {
                check_envd_version(x1702, at1703)?;
            }
            "envd_commit" => {
                refuse(!(x1702.is_string()), at1703, "not string")?;
                refuse(
                    !fits(&RE_28, x1702),
                    at1703,
                    "does not match ^[0-9a-f]{40}$",
                )?;
            }
            "sentry_revision" => {
                refuse(!(is_integer(x1702)), at1703, "not integer")?;
                refuse(below(x1702, 1), at1703, "below 1")?;
            }
            "copy" => {
                refuse(!(x1702.is_string()), at1703, "not string")?;
                refuse(!fits(&RE_4, x1702), at1703, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1703.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_tools_kernel(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "architecture"), at, "missing field architecture")?;
    refuse(missing(v, "backend"), at, "missing field backend")?;
    refuse(missing(v, "virt"), at, "missing field virt")?;
    refuse(missing(v, "digest"), at, "missing field digest")?;
    refuse(missing(v, "size_bytes"), at, "missing field size_bytes")?;
    refuse(missing(v, "release"), at, "missing field release")?;
    for (k1704, x1705) in v.as_object().into_iter().flatten() {
        let at1706 = &At::Key(at, k1704);
        match k1704.as_str() {
            "architecture" => {
                refuse(!(x1705.is_string()), at1706, "not string")?;
                refuse(
                    !(matches!(x1705.as_str(), Some("x86_64" | "aarch64"))),
                    at1706,
                    "not a value of the enumeration",
                )?;
            }
            "backend" => {
                refuse(!(x1705.is_string()), at1706, "not string")?;
                refuse(
                    !(matches!(x1705.as_str(), Some("firecracker" | "cloud-hv"))),
                    at1706,
                    "not a value of the enumeration",
                )?;
            }
            "virt" => {
                check_virt(x1705, at1706)?;
            }
            "digest" => {
                check_node_image_digest(x1705, at1706)?;
            }
            "size_bytes" => {
                refuse(!(is_integer(x1705)), at1706, "not integer")?;
                refuse(below(x1705, 1), at1706, "below 1")?;
            }
            "release" => {
                refuse(!(x1705.is_string()), at1706, "not string")?;
                refuse(chars_below(x1705, 1), at1706, "shorter than 1 characters")?;
                refuse(chars_above(x1705, 64), at1706, "longer than 64 characters")?;
                refuse(
                    !fits(&RE_29, x1705),
                    at1706,
                    "does not match ^[0-9A-Za-z._+-]+$",
                )?;
            }
            "switcher_revision" => {
                refuse(!(is_integer(x1705)), at1706, "not integer")?;
                refuse(below(x1705, 1), at1706, "below 1")?;
            }
            "copy" => {
                refuse(!(x1705.is_string()), at1706, "not string")?;
                refuse(!fits(&RE_4, x1705), at1706, "does not match ^[0-9a-f]{32}$")?;
            }
            _ => {
                return at1706.fail("unknown field");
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
    for (k1707, x1708) in v.as_object().into_iter().flatten() {
        let at1709 = &At::Key(at, k1707);
        match k1707.as_str() {
            "name" => {
                check_tools_release_name(x1708, at1709)?;
            }
            "state" => {
                check_tools_release_state(x1708, at1709)?;
            }
            "images" => {
                refuse(!(x1708.is_array()), at1709, "not array")?;
                refuse(items_below(x1708, 1), at1709, "fewer than 1 items")?;
                refuse(items_above(x1708, 16), at1709, "more than 16 items")?;
                for (i, x1710) in x1708.as_array().into_iter().flatten().enumerate() {
                    let at1711 = &At::Index(at1709, i);
                    check_tools_image(x1710, at1711)?;
                }
            }
            "kernels" => {
                refuse(!(x1708.is_array()), at1709, "not array")?;
                refuse(items_above(x1708, 8), at1709, "more than 8 items")?;
                for (i, x1712) in x1708.as_array().into_iter().flatten().enumerate() {
                    let at1713 = &At::Index(at1709, i);
                    check_tools_kernel(x1712, at1713)?;
                }
            }
            "created_at" => {
                refuse(!(is_integer(x1708)), at1709, "not integer")?;
            }
            "activated" => {
                refuse(!(is_integer(x1708)), at1709, "not integer")?;
                refuse(below(x1708, 1), at1709, "below 1")?;
            }
            _ => {
                return at1709.fail("unknown field");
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
    for (k1714, x1715) in v.as_object().into_iter().flatten() {
        let at1716 = &At::Key(at, k1714);
        match k1714.as_str() {
            "origin_id" => {
                check_origin_id(x1715, at1716)?;
            }
            "images" => {
                refuse(!(x1715.is_array()), at1716, "not array")?;
                refuse(items_below(x1715, 1), at1716, "fewer than 1 items")?;
                refuse(items_above(x1715, 16), at1716, "more than 16 items")?;
                for (i, x1717) in x1715.as_array().into_iter().flatten().enumerate() {
                    let at1718 = &At::Index(at1716, i);
                    check_tools_image(x1717, at1718)?;
                }
            }
            "kernels" => {
                refuse(!(x1715.is_array()), at1716, "not array")?;
                refuse(items_above(x1715, 8), at1716, "more than 8 items")?;
                for (i, x1719) in x1715.as_array().into_iter().flatten().enumerate() {
                    let at1720 = &At::Index(at1716, i);
                    check_tools_kernel(x1719, at1720)?;
                }
            }
            _ => {
                return at1716.fail("unknown field");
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
    for (k1721, x1722) in v.as_object().into_iter().flatten() {
        let at1723 = &At::Key(at, k1721);
        match k1721.as_str() {
            "releases" => {
                refuse(!(x1722.is_array()), at1723, "not array")?;
                refuse(items_above(x1722, 4096), at1723, "more than 4096 items")?;
                for (i, x1724) in x1722.as_array().into_iter().flatten().enumerate() {
                    let at1725 = &At::Index(at1723, i);
                    check_tools_release(x1724, at1725)?;
                }
            }
            _ => {
                return at1723.fail("unknown field");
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
    for (k1726, x1727) in v.as_object().into_iter().flatten() {
        let at1728 = &At::Key(at, k1726);
        match k1726.as_str() {
            "operation_id" => {
                refuse(!(x1727.is_string()), at1728, "not string")?;
                refuse(!fits(&RE_4, x1727), at1728, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_epoch" => {
                refuse(!(x1727.is_string()), at1728, "not string")?;
                refuse(!fits(&RE_4, x1727), at1728, "does not match ^[0-9a-f]{32}$")?;
            }
            "expected_revision" => {
                refuse(!(is_integer(x1727)), at1728, "not integer")?;
                refuse(below(x1727, 0), at1728, "below 0")?;
            }
            "mode" => {
                check_environment_update_mode(x1727, at1728)?;
            }
            "env" => {
                refuse(!(x1727.is_object()), at1728, "not object")?;
                refuse(fields_above(x1727, 128), at1728, "more than 128 fields")?;
                for (k1729, x1730) in x1727.as_object().into_iter().flatten() {
                    let at1731 = &At::Key(at1728, k1729);
                    refuse(!(x1730.is_string()), at1731, "not string")?;
                    refuse(
                        chars_above(x1730, 32768),
                        at1731,
                        "longer than 32768 characters",
                    )?;
                }
            }
            "remove" => {
                refuse(!(x1727.is_array()), at1728, "not array")?;
                refuse(items_above(x1727, 128), at1728, "more than 128 items")?;
                refuse(!unique(x1727), at1728, "items repeat")?;
                for (i, x1732) in x1727.as_array().into_iter().flatten().enumerate() {
                    let at1733 = &At::Index(at1728, i);
                    refuse(!(x1732.is_string()), at1733, "not string")?;
                    refuse(
                        chars_above(x1732, 256),
                        at1733,
                        "longer than 256 characters",
                    )?;
                }
            }
            "reader_gid" => {
                refuse(!(is_integer(x1727)), at1728, "not integer")?;
                refuse(below(x1727, 0), at1728, "below 0")?;
                refuse(above(x1727, 4294967294), at1728, "above 4294967294")?;
            }
            _ => {
                return at1728.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_vcpus_resize(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "max_vcpus"), at, "missing field max_vcpus")?;
    for (k1734, x1735) in v.as_object().into_iter().flatten() {
        let at1736 = &At::Key(at, k1734);
        match k1734.as_str() {
            "max_vcpus" => {
                refuse(!(is_integer(x1735)), at1736, "not integer")?;
                refuse(below(x1735, 1), at1736, "below 1")?;
                refuse(above(x1735, 32), at1736, "above 32")?;
            }
            _ => {
                return at1736.fail("unknown field");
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
    for (k1737, x1738) in v.as_object().into_iter().flatten() {
        let at1739 = &At::Key(at, k1737);
        match k1737.as_str() {
            "tenant_id" => {
                check_tenant_id(x1738, at1739)?;
            }
            "operation_id" => {
                check_operation_id(x1738, at1739)?;
            }
            "source" => {
                check_warm_source(x1738, at1739)?;
            }
            "key" => {
                check_warm_key(x1738, at1739)?;
            }
            _ => {
                return at1739.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_created(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    for (k1740, x1741) in v.as_object().into_iter().flatten() {
        let at1742 = &At::Key(at, k1740);
        match k1740.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1741, at1742)?;
            }
            _ => {
                return at1742.fail("unknown field");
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
    for (k1743, x1744) in v.as_object().into_iter().flatten() {
        let at1745 = &At::Key(at, k1743);
        match k1743.as_str() {
            "reason" => {
                refuse(!(x1744.is_string()), at1745, "not string")?;
                refuse(
                    !(matches!(
                        x1744.as_str(),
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
                    at1745,
                    "not a value of the enumeration",
                )?;
            }
            "message" => {
                refuse(!(x1744.is_string()), at1745, "not string")?;
            }
            "at" => {
                refuse(!(is_integer(x1744)), at1745, "not integer")?;
            }
            _ => {
                return at1745.fail("unknown field");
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
    for (k1746, x1747) in v.as_object().into_iter().flatten() {
        let at1748 = &At::Key(at, k1746);
        match k1746.as_str() {
            "state" => {
                check_warm_resolution_state(x1747, at1748)?;
            }
            "key" => {
                let matched = usize::from(check_warm_key(x1747, at1748).is_ok())
                    + usize::from(x1747.is_null());
                refuse(
                    matched != 1,
                    at1748,
                    "does not match exactly one member of oneOf",
                )?;
            }
            "message" => {
                refuse(!(x1747.is_string()), at1748, "not string")?;
            }
            _ => {
                return at1748.fail("unknown field");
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
    for (k1749, x1750) in v.as_object().into_iter().flatten() {
        let at1751 = &At::Key(at, k1749);
        match k1749.as_str() {
            "tenant_id" => {
                check_tenant_id(x1750, at1751)?;
            }
            "source" => {
                check_warm_source(x1750, at1751)?;
            }
            _ => {
                return at1751.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_restore_start(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "kind"), at, "missing field kind")?;
    refuse(missing(v, "template"), at, "missing field template")?;
    for (k1752, x1753) in v.as_object().into_iter().flatten() {
        let at1754 = &At::Key(at, k1752);
        match k1752.as_str() {
            "kind" => {
                refuse(!(x1753.is_string()), at1754, "not string")?;
                refuse(
                    !(matches!(x1753.as_str(), Some("restore"))),
                    at1754,
                    "not a value of the enumeration",
                )?;
            }
            "template" => {
                refuse(!(x1753.is_string()), at1754, "not string")?;
                refuse(chars_below(x1753, 1), at1754, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1753, 256),
                    at1754,
                    "longer than 256 characters",
                )?;
            }
            _ => {
                return at1754.fail("unknown field");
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
    for (k1755, x1756) in v.as_object().into_iter().flatten() {
        let at1757 = &At::Key(at, k1755);
        match k1755.as_str() {
            "tenant_id" => {
                check_tenant_id(x1756, at1757)?;
            }
            "sandbox_ids" => {
                refuse(!(x1756.is_array()), at1757, "not array")?;
                refuse(items_below(x1756, 1), at1757, "fewer than 1 items")?;
                refuse(items_above(x1756, 64), at1757, "more than 64 items")?;
                refuse(!unique(x1756), at1757, "items repeat")?;
                for (i, x1758) in x1756.as_array().into_iter().flatten().enumerate() {
                    let at1759 = &At::Index(at1757, i);
                    check_sandbox_id(x1758, at1759)?;
                }
            }
            _ => {
                return at1757.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_kill_result(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandbox_id"), at, "missing field sandbox_id")?;
    refuse(missing(v, "outcome"), at, "missing field outcome")?;
    for (k1760, x1761) in v.as_object().into_iter().flatten() {
        let at1762 = &At::Key(at, k1760);
        match k1760.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1761, at1762)?;
            }
            "outcome" => {
                check_warm_stock_kill_outcome(x1761, at1762)?;
            }
            _ => {
                return at1762.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_killed(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "results"), at, "missing field results")?;
    for (k1763, x1764) in v.as_object().into_iter().flatten() {
        let at1765 = &At::Key(at, k1763);
        match k1763.as_str() {
            "results" => {
                refuse(!(x1764.is_array()), at1765, "not array")?;
                for (i, x1766) in x1764.as_array().into_iter().flatten().enumerate() {
                    let at1767 = &At::Index(at1765, i);
                    check_warm_stock_kill_result(x1766, at1767)?;
                }
            }
            _ => {
                return at1765.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "sandboxes"), at, "missing field sandboxes")?;
    refuse(missing(v, "truncated"), at, "missing field truncated")?;
    for (k1768, x1769) in v.as_object().into_iter().flatten() {
        let at1770 = &At::Key(at, k1768);
        match k1768.as_str() {
            "sandboxes" => {
                refuse(!(x1769.is_array()), at1770, "not array")?;
                refuse(items_above(x1769, 1024), at1770, "more than 1024 items")?;
                for (i, x1771) in x1769.as_array().into_iter().flatten().enumerate() {
                    let at1772 = &At::Index(at1770, i);
                    check_warm_stock_listed(x1771, at1772)?;
                }
            }
            "truncated" => {
                refuse(!(x1769.is_boolean()), at1770, "not boolean")?;
            }
            _ => {
                return at1770.fail("unknown field");
            }
        }
    }
    Ok(())
}

fn check_warm_stock_list_request(v: &Value, at: &At<'_>) -> R {
    refuse(!(v.is_object()), at, "not object")?;
    refuse(missing(v, "tenant_id"), at, "missing field tenant_id")?;
    refuse(missing(v, "key"), at, "missing field key")?;
    for (k1773, x1774) in v.as_object().into_iter().flatten() {
        let at1775 = &At::Key(at, k1773);
        match k1773.as_str() {
            "tenant_id" => {
                check_tenant_id(x1774, at1775)?;
            }
            "key" => {
                check_warm_key(x1774, at1775)?;
            }
            _ => {
                return at1775.fail("unknown field");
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
    for (k1776, x1777) in v.as_object().into_iter().flatten() {
        let at1778 = &At::Key(at, k1776);
        match k1776.as_str() {
            "sandbox_id" => {
                check_sandbox_id(x1777, at1778)?;
            }
            "node" => {
                check_node_id(x1777, at1778)?;
            }
            "ready_age_secs" => {
                refuse(!(is_integer(x1777)), at1778, "not integer")?;
                refuse(below(x1777, 0), at1778, "below 0")?;
            }
            "held_for_offer" => {
                refuse(!(x1777.is_boolean()), at1778, "not boolean")?;
            }
            _ => {
                return at1778.fail("unknown field");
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
    for (k1779, x1780) in v.as_object().into_iter().flatten() {
        let at1781 = &At::Key(at, k1779);
        match k1779.as_str() {
            "tenant_id" => {
                check_tenant_id(x1780, at1781)?;
            }
            "template" => {
                refuse(!(x1780.is_string()), at1781, "not string")?;
                refuse(chars_below(x1780, 1), at1781, "shorter than 1 characters")?;
                refuse(
                    chars_above(x1780, 256),
                    at1781,
                    "longer than 256 characters",
                )?;
            }
            "kind" => {
                check_warm_template_kind(x1780, at1781)?;
            }
            "record" => {
                let matched = usize::from(check_store_template_record(x1780, at1781).is_ok())
                    + usize::from(x1780.is_null());
                refuse(
                    matched != 1,
                    at1781,
                    "does not match exactly one member of oneOf",
                )?;
            }
            _ => {
                return at1781.fail("unknown field");
            }
        }
    }
    Ok(())
}

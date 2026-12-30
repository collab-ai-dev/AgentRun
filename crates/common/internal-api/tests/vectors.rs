#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node control body vectors: every valid body decodes into its generated model through the boundary
//! and encodes back unchanged; every invalid body is refused.

use std::path::PathBuf;

use agentrun_internal_api::boundary::{self, DecodeError};
use agentrun_internal_api::models;
use agentrun_internal_api::validate::{self, Validated};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

struct Body {
    name: String,
    model: String,
    body: Value,
}

fn read(file: &str) -> Vec<Body> {
    let path = vectors().join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let items: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert!(!items.is_empty(), "{file} holds no vector");
    items
        .into_iter()
        .map(|item| Body {
            name: item["name"].as_str().unwrap().to_owned(),
            model: item["type"].as_str().unwrap().to_owned(),
            body: item["body"].clone(),
        })
        .collect()
}

/// The bodies that are written out, and those that hold every field of a type.
fn valid() -> Vec<Body> {
    let mut all = read("node-control/bodies.valid.json");
    all.extend(read("node-control/whole-bodies.valid.json"));
    all
}

fn through<T: Validated + DeserializeOwned + Serialize>(body: Value) -> Result<Value, DecodeError> {
    let model: T = boundary::from_value(body)?;
    Ok(serde_json::to_value(model).unwrap())
}

/// One decoder for each model that has a vector. A new model is added here.
macro_rules! models {
    ($($name:ident)+) => {
        /// Decodes `body` as the model `name` through the boundary and encodes the model back.
        fn decode(name: &str, body: Value) -> Result<Value, DecodeError> {
            match name {
                $(stringify!($name) => through::<models::$name>(body),)+
                other => panic!("no generated model is wired for the vector type {other}"),
            }
        }
    };
}

models! {
    AnchorCommand
    AnchorPruneAnswer
    AnchorPruneRequest
    AnchorStateQuery
    AnchorStates
    AnchorWrite
    ApplicationStatus
    ArchiveAbandonAnswer
    ArchiveCommitAnswer
    ArchiveFailRequest
    ArchivedAnchorCounts
    ArtifactQueryRequest
    ArtifactReadyAnswer
    ArtifactReadyRequest
    ArtifactSealRequest
    CondemnationDecisionRequest
    CondemnationList
    CondemnationPurgeRequest
    CondemnationRecordRequest
    DataPlaneNodeTable
    DataPlaneOwner
    DiskVersionCommitAnswer
    DiskVersionExpiryAnswer
    DiskVersionExpiryRequest
    DiskVersionIndexPage
    DiskVersionIndexQuery
    DiskVersionPage
    DiskVersionRecord
    DiskVersionRecordAmend
    DiskVersionRecordAnswer
    DiskVersionRecordRelease
    DiskVersionReportAnswer
    DiskVersionUsagePage
    EndedRunAnswer
    EndedRunReport
    EnvironmentStatus
    EvacuationPage
    EvacuationProgress
    EvacuationRequest
    EvacuationStart
    ExpiredOperationPage
    HandoffAssignRequest
    HandoffConfirmRequest
    HandoffRecoveryPage
    HandoffRoundRequest
    InternalArtifactListResponse
    KeptCopyAnswer
    KeptCopyQuery
    LostArtifactPage
    MigrationFailureRequest
    MigrationRequest
    MigrationView
    NetworkBindingStatus
    NetworkPolicyContentRequest
    NetworkPolicySyncRequest
    NodeArtifactHoldRequest
    NodeArtifactHoldResult
    NodeArtifactPrefetchRequest
    NodeArtifactPrefetchResult
    NodeArtifactReleaseRequest
    NodeArtifactReleaseResult
    NodeCancelCreateAnswer
    NodeCancelCreateRequest
    NodeCondemnation
    NodeCondemnationAck
    NodeContactQuery
    NodeContactStates
    NodeContacts
    NodeContactsRecorded
    NodeCreateRequest
    NodeCreateResponse
    NodeDiscardRunAnswer
    NodeDiscardRunRequest
    NodeDiskVersionAmendRequest
    NodeDiskVersionDeleteRequest
    NodeDiskVersionRulesRequest
    NodeDiskVersionTakeRequest
    NodeExportRequest
    NodeInboundHoldRequest
    NodeInboundHoldResult
    NodeInboundReleaseRequest
    NodeInboundReleaseResult
    NodeKillRequest
    NodeMaterializeRequest
    NodeMaterializeResult
    NodeNetworkPolicyPrepareRequest
    NodeNetworkPolicySyncResponse
    NodeNoticeBatch
    NodeNoticePage
    NodeObjectVerification
    NodeObjectsVerified
    NodeOperationAccepted
    NodeOperationDisposition
    NodePauseRequest
    NodePublicationRequest
    NodePublicationStatus
    NodeRegistrationAccepted
    NodeRegistrationRequest
    NodeRegistrySnapshot
    NodeResizeRequest
    NodeRestartApplicationRequest
    NodeRestoreAttempt
    NodeRestoreFence
    NodeRestoreFenceAnswer
    NodeRestoreRequest
    NodeRestoreStatus
    NodeResumeRequest
    NodeRetirement
    NodeRollbackRequest
    NodeRootfsCheckpointAccepted
    NodeRootfsCheckpointRequest
    NodeSandboxExports
    NodeSandboxPatchRequest
    NodeSandboxQueryRequest
    NodeSandboxQueryResponse
    NodeTakeRequest
    NodeTakeResponse
    NodeToolkitBuild
    NodeUpdateEnvironmentRequest
    NodeUpdateNetworkPolicyRequest
    NodeWarmKillRequest
    NodeWarmKillResponse
    NodeWarmListRequest
    NodeWarmListResponse
    NodeWatchBatch
    NodesHeard
    ObjectReachAnswer
    ObjectReachQuery
    OperationChanges
    OperationCreateRequest
    OperationEventBatch
    OperationFailureRequest
    OperationLease
    OperationLeaseRequest
    OperationQuery
    OperationUpdateRequest
    OriginCopiesAnswer
    OriginCopiesRequest
    OriginCopyPage
    OriginMissingAnswer
    OriginMissingCopies
    PushedToolkits
    RangeDiscoveryRequest
    RangeDiscoveryResponse
    ReapLease
    ReapLeaseClaim
    ReplicaCommitAnswer
    ReplicaReleaseAnswer
    RetiredIncarnations
    RetiredRunsRequest
    RetiredRunsSettled
    SandboxAnchorSnapshot
    SandboxDiagnostics
    SandboxSentryDumps
    SandboxSentryDumpsRequest
    SandboxUsage
    StoreArchiveAbandon
    StoreArchiveCommit
    StoreDiskVersionCommit
    StoreDiskVersionReport
    StoreDiskVersionRoster
    StoreDistributedTemplates
    StoreHandoffAnswer
    StoreHandoffCommit
    StoreReplicaCommit
    StoreReplicaRelease
    StoreTemplateDistribution
    StoreTemplatePage
    StoreTemplateProofs
    StoreTemplateRegistration
    StoreTemplateStartupRecord
    StoreToolkitCatalog
    StoreWarmFailureRecord
    StoreWarmProfileSet
    TemplateCatalogChanges
    TemplateCatalogPage
    TemplateTargetAck
    TemplateTargetPush
    TenantPolicySnapshot
    TenantRecord
    TenantRegistration
    ToolkitHosts
    ToolkitPushRequest
    ToolkitReadyRequest
    ToolsReleaseStage
    ToolsReleases
    WarmCreateRequest
    WarmCreated
    WarmResolution
    WarmResolveRequest
    WarmStockKillRequest
    WarmStockKilled
    WarmStockList
    WarmStockListRequest
}

/// Decodes `body` as the model `name` with serde alone, without the schema check.
fn decode_model_only(name: &str, body: Value) -> Result<(), serde_json::Error> {
    match name {
        "NodeWarmKillRequest" => {
            serde_json::from_value::<models::NodeWarmKillRequest>(body).map(drop)
        }
        "NodeWarmListRequest" => {
            serde_json::from_value::<models::NodeWarmListRequest>(body).map(drop)
        }
        "ArchiveCommitAnswer" => {
            serde_json::from_value::<models::ArchiveCommitAnswer>(body).map(drop)
        }
        "OriginCopiesRequest" => {
            serde_json::from_value::<models::OriginCopiesRequest>(body).map(drop)
        }
        other => panic!("no generated model is wired for the vector type {other}"),
    }
}

#[test]
fn every_valid_body_decodes_and_encodes_back_unchanged() {
    for item in valid() {
        let checked = validate::validate(&item.model, &item.body)
            .unwrap_or_else(|| panic!("{}: the document has no schema {}", item.name, item.model));
        assert_eq!(checked, Ok(()), "{}", item.name);
        let back = decode(&item.model, item.body.clone())
            .unwrap_or_else(|e| panic!("{}: refused: {e:?}", item.name));
        assert_eq!(
            back, item.body,
            "{}: the model does not encode back",
            item.name
        );
    }
}

#[test]
fn every_invalid_body_is_refused() {
    for item in read("node-control/bodies.invalid.json") {
        let checked = validate::validate(&item.model, &item.body)
            .unwrap_or_else(|| panic!("{}: the document has no schema {}", item.name, item.model));
        assert!(checked.is_err(), "{}: the schema accepted it", item.name);
        let refused = decode(&item.model, item.body.clone());
        assert!(
            matches!(refused, Err(DecodeError::Schema { .. })),
            "{}: the boundary accepted it",
            item.name
        );
    }
}

#[test]
fn the_models_alone_refuse_an_unknown_field_and_an_unknown_value() {
    let invalid = read("node-control/bodies.invalid.json");
    for name in ["an unknown field", "an unknown outcome"] {
        let item = invalid.iter().find(|i| i.name == name).unwrap();
        assert!(
            decode_model_only(&item.model, item.body.clone()).is_err(),
            "{name}: the model accepted it"
        );
    }
    // Patterns, lengths and counts are the schema check's: the model alone takes these.
    for name in [
        "a sandbox ID of another format",
        "a tenant of 9 characters",
        "no names",
    ] {
        let item = invalid.iter().find(|i| i.name == name).unwrap();
        assert!(
            decode_model_only(&item.model, item.body.clone()).is_ok(),
            "{name}"
        );
    }
}

#[test]
fn every_pattern_of_the_document_compiles() {
    assert!(validate::patterns_compile());
}

#[test]
fn every_vector_type_is_a_schema_of_the_document() {
    for file in [
        "node-control/bodies.valid.json",
        "node-control/bodies.invalid.json",
        "node-control/whole-bodies.valid.json",
    ] {
        for item in read(file) {
            assert!(
                validate::NAMES.contains(&item.model.as_str()),
                "{}",
                item.model
            );
        }
    }
}

/// The tests that read the vectors, by directory: each names its files, or their first words.
const READERS: [(&str, &[&str]); 18] = [
    (
        "artifacts",
        &[
            "common/artifact-format/tests/vectors.rs",
            "runtime/layer-codec/tests/vectors.rs",
        ],
    ),
    ("disk", &["runtime/cow/tests/vectors.rs"]),
    (
        "disk-versions",
        &[
            "runtime/node/src/versions/record.test.rs",
            "runtime/publication/src/block_set.test.rs",
        ],
    ),
    ("errors", &["common/error/tests/vectors.rs"]),
    ("fact-plane", &["common/fact-wire/tests/vectors.rs"]),
    ("forwarded-metadata", &["common/ticket/tests/vectors.rs"]),
    ("guest-wire", &["common/guest-wire/tests/vectors.rs"]),
    ("identity", &["common/identity/tests/vectors.rs"]),
    ("lifecycle", &["control-plane/rules/src/pause.test.rs"]),
    ("memory", &["runtime/cow/tests/vectors.rs"]),
    (
        "network-policy",
        &["common/network-policy/tests/vectors.rs"],
    ),
    ("node", &["vmm/ir/tests/vectors.rs"]),
    ("node-channels", &["runtime/node-channel/tests/vectors.rs"]),
    ("node-control", &["common/internal-api/tests/vectors.rs"]),
    ("peer-transport", &["tools/codegen/src/protobuf_vectors.rs"]),
    ("placement", &["common/placement-wire/tests/vectors.rs"]),
    ("tickets", &["common/ticket/tests/vectors.rs"]),
    ("vmm", &["runtime/cow/tests/vectors.rs"]),
];

/// A recorded message that no test reads pins nothing.
#[test]
fn every_vector_file_is_read_by_a_test() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut directories = Vec::new();
    for entry in std::fs::read_dir(vectors()).unwrap() {
        let path = entry.unwrap().path();
        if !path.is_dir() {
            continue;
        }
        let directory = path.file_name().unwrap().to_str().unwrap().to_owned();
        let (_, readers) = READERS
            .iter()
            .find(|(name, _)| *name == directory)
            .unwrap_or_else(|| panic!("no test reads the vectors of {directory}"));
        let sources: Vec<String> = readers
            .iter()
            .map(|reader| std::fs::read_to_string(crates.join(reader)).unwrap())
            .collect();
        for file in std::fs::read_dir(&path).unwrap() {
            let file = file.unwrap().file_name().into_string().unwrap();
            // A reader names a file whole, or the thing it holds and adds how it is wrong.
            let thing = file.split('.').next().unwrap();
            assert!(
                sources.iter().any(|source| source.contains(thing)),
                "no test reads {directory}/{file}"
            );
        }
        directories.push(directory);
    }
    assert_eq!(directories.len(), READERS.len(), "{directories:?}");
}

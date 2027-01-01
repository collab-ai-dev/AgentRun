//! The tenant resources the control store holds: snapshots, network policy versions, warm profiles,
//! toolkits and templates. Each route authorizes the tenant, asks the store as the API server role
//! (the store checks the reader), and answers the public model.
//!
//! Content-idempotent writes (a policy version, a template) answer the version that holds the
//! content; every other mutation takes an idempotency key and is a replay of its state.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agentrun_api::models as public;
use agentrun_artifact_format::{Boot, Manifest, VersionImages};
use agentrun_cp_placement::nodes::NodeList;
use agentrun_domain::{IdempotencyKey, PageLimit, WarmProfileId};
use agentrun_error::PublicCode;
use agentrun_identity::{ArtifactId, DigestRoute, ObjectDigest, TemplateName, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use agentrun_scheduling::{Holding, SharedMap};
use base64::Engine as _;
use http::{Method, StatusCode};

use crate::answer::{Answer, same_shape};
use crate::catalog::Catalog;
use crate::census::{Census, Class};
use crate::create::{CreateBoundary, ready_startup};
use crate::error::{ApiError, Peer, Result};
use crate::policy::{PolicyHolder, TenantCaller};
use crate::profiles::ResolvedProfile;
use crate::proofs::ObjectProofs;
use crate::releases::SnapshotReleases;
use crate::store::{
    StoreClient, TEMPLATE_MARK, TOOLKIT_REVISION, decode_reply, encode, number_in, refusal_of,
};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

fn not_found(what: &str) -> ApiError {
    ApiError::refused(PublicCode::NotFound, format!("no such {what}"))
}

fn invalid(message: String) -> ApiError {
    ApiError::refused(PublicCode::InvalidRequest, message)
}

fn millis(at: i64) -> u64 {
    u64::try_from(at).unwrap_or(0)
}

fn page_limit(limit: Option<u64>) -> Result<usize> {
    let limit = limit.map(|l| u32::try_from(l).unwrap_or(u32::MAX));
    PageLimit::or_default(limit)
        .map(|l| l.get() as usize)
        .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))
}

/// Checks a key's digest: a mutation of a store resource whose record is its replay still names
/// a well-formed key and a digestible body.
fn check_key<T: serde::Serialize>(
    route: DigestRoute,
    body: &T,
    _key: &IdempotencyKey,
) -> Result<()> {
    let value = serde_json::to_value(body).map_err(|error| ApiError::Encode {
        what: "request",
        error,
        location: snafu::location!(),
    })?;
    agentrun_identity::request_digest(route, &value)
        .map(|_| ())
        .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))
}

/// The images of a registration, checked together: a version never changes, so one whose root no
/// node boots would stay a version whose every create fails.
fn version_images(request: &public::TemplateRegistration) -> Result<VersionImages> {
    let manifest = |value: &serde_json::Value, which: &str| {
        Manifest::from_json(value)
            .map_err(|error| invalid(format!("{which} is no image manifest: {error}")))
    };
    let root = manifest(&request.manifest, "manifest")?;
    let digest = root.digest().to_string();
    if digest != request.manifest_digest {
        return Err(invalid(format!(
            "the manifest's digest is {digest}, not {}",
            request.manifest_digest
        )));
    }
    let lowers = request.lower_manifests.as_deref().unwrap_or_default();
    let lowers = (lowers.iter().zip(0..))
        .map(|(lower, n)| manifest(lower, &format!("lower_manifests[{n}]")))
        .collect::<Result<Vec<_>>>()?;
    let images = VersionImages::check(root, request.chain.as_bytes(), lowers)
        .map_err(|error| invalid(error.to_string()))?;
    let firmware =
        (images.runtime()).is_some_and(|runtime| matches!(runtime.boot, Boot::Uefi { .. }));
    if firmware && request.backend == public::Backend::Firecracker {
        return Err(invalid(
            "a guest that boots by its firmware runs on no node of the backend firecracker"
                .to_owned(),
        ));
    }
    Ok(images)
}

/// The copies of exactly the objects that `images` read, the first of them the root's own document.
/// A copy that is missing could never be read, and one that no image names would be kept for
/// nobody.
fn check_copies(images: &VersionImages, copies: &[internal::ObjectCopyRef]) -> Result<()> {
    let chain = images.chain().to_string();
    if copies.first().is_none_or(|root| root.name != chain) {
        return Err(invalid(format!(
            "root is no copy of the disk chain document {chain}"
        )));
    }
    let named: BTreeSet<String> = (images.objects().iter()).map(ToString::to_string).collect();
    let given: BTreeSet<&str> = copies.iter().map(|copy| copy.name.as_str()).collect();
    if let Some(missing) = named.iter().find(|name| !given.contains(name.as_str())) {
        return Err(invalid(format!("copies names no copy of {missing}")));
    }
    match given.iter().find(|name| !named.contains(**name)) {
        Some(stray) => Err(invalid(format!(
            "copies names {stray}, which no manifest of the version names"
        ))),
        None => Ok(()),
    }
}

/// The store's answer to a registration.
enum Registered {
    /// The version, and the number of the change that wrote it.
    Version(StatusCode, Box<internal::StoreTemplateRecord>, Option<u64>),
    /// Nothing was written: these objects are to be shown first.
    Unproven(Vec<String>),
}

fn document_json<T: serde::de::DeserializeOwned>(document: &[u8]) -> Result<T> {
    serde_json::from_slice(document).map_err(|error| invalid(format!("a document: {error}")))
}

/// The runtime a disk chain document names, in the document's own form; none for a Linux guest that
/// boots its node's kernel.
fn runtime_of(chain: &str) -> Result<Option<internal::TemplateRuntime>> {
    let document: serde_json::Value = document_json(chain.as_bytes())?;
    document
        .pointer("/root/runtime")
        .filter(|runtime| !runtime.is_null())
        .map(|runtime| same_shape("runtime", runtime))
        .transpose()
}

/// The size of each object the images of a registration name.
fn object_sizes(images: &VersionImages) -> BTreeMap<String, u64> {
    images
        .blobs()
        .map(|blob| (blob.digest.to_string(), blob.size))
        .collect()
}

/// A registration's copies as the store binds them: one copy of each object name, each copy a
/// UUIDv7 the uploader minted, every one new to the binding unless the store holds it present.
fn registration_copies(
    request: &public::TemplateRegistration,
) -> Result<Vec<internal::ObjectCopyRef>> {
    if request.copies.is_empty() {
        return Err(invalid("copies names no object".to_owned()));
    }
    let mut seen = BTreeSet::new();
    let mut copies = Vec::with_capacity(request.copies.len() + 1);
    for copy in std::iter::once(&request.root).chain(request.copies.iter()) {
        if !matches!(
            agentrun_internal_api::validate::validate(
                "OriginObjectName",
                &serde_json::Value::String(copy.name.clone())
            ),
            Some(Ok(()))
        ) {
            return Err(invalid(format!("{:?} is not an object name", copy.name)));
        }
        agentrun_identity::CopyId::parse(&copy.copy)
            .map_err(|e| invalid(format!("{:?} is not a copy: {e}", copy.copy)))?;
        if !seen.insert(copy.name.clone()) {
            if copies
                .iter()
                .any(|c: &internal::ObjectCopyRef| c.name == copy.name && c.copy != copy.copy)
            {
                return Err(invalid(format!("{} is named with two copies", copy.name)));
            }
            continue;
        }
        copies.push(internal::ObjectCopyRef {
            name: copy.name.clone(),
            copy: copy.copy.clone(),
            new: Some(true),
        });
    }
    Ok(copies)
}

/// The public snapshot of an artifact record.
pub fn snapshot(record: &internal::InternalArtifactRecord) -> Result<public::Snapshot> {
    Ok(public::Snapshot {
        artifact_id: record.artifact_id.clone(),
        tenant_id: record.tenant_id.clone(),
        state: same_shape("artifact state", &record.state)?,
        sandbox_id: record
            .recovery
            .as_ref()
            .and_then(|r| serde_json::to_value(r).ok())
            .and_then(|v| {
                v.get("sandbox_id")
                    .and_then(|s| s.as_str())
                    .map(str::to_owned)
            }),
        vcpus: record.vcpus,
        mem_mib: record.mem_mib,
        disk_mib: record.disk_mib,
        created_at_ms: millis(record.created_at),
        updated_at_ms: millis(record.updated_at),
    })
}

/// The public policy version of a record. The store keeps no time of a version: its times read 0
/// and `null`.
pub fn policy_version(
    record: &internal::NetworkPolicyRecord,
) -> Result<public::NetworkPolicyVersion> {
    Ok(public::NetworkPolicyVersion {
        policy_id: record.metadata.reference.policy_id.clone(),
        version: record.metadata.reference.version.clone(),
        digest: record.metadata.content_digest.clone(),
        state: same_shape("policy state", &record.metadata.state)?,
        document: same_shape("policy document", &record.document)?,
        created_at_ms: 0,
        revoked_at_ms: None,
    })
}

/// The public warm profile of a stored one, with what the replica last heard of its stock.
pub fn warm_profile(profile: &internal::StoreWarmProfile) -> Result<public::WarmProfile> {
    Ok(public::WarmProfile {
        profile_id: profile.id.clone(),
        source: same_shape("warm source", &profile.source)?,
        count: profile.count,
        frozen_count: profile.frozen_count.unwrap_or(0),
        network: profile
            .network
            .as_ref()
            .map(|n| same_shape("network", n))
            .transpose()?,
        ready: 0,
        creating: 0,
        frozen_ready: 0,
        frozen_creating: 0,
        last_failure: profile
            .last_failure
            .as_ref()
            .map(|f| same_shape("warm failure", f))
            .transpose()?,
        created_at_ms: millis(profile.created_at),
        updated_at_ms: millis(profile.updated_at),
    })
}

/// The public toolkit of a stored one; a deleted toolkit is not one.
pub fn toolkit(stored: &internal::StoreToolkit) -> Option<public::Toolkit> {
    let state = match stored.state {
        internal::StoreToolkitState::Building => public::ToolkitState::Building,
        internal::StoreToolkitState::Ready => public::ToolkitState::Ready,
        internal::StoreToolkitState::Failed => public::ToolkitState::Failed,
        internal::StoreToolkitState::Deleted => return None,
    };
    Some(public::Toolkit {
        toolkit_id: stored.id.clone(),
        state,
        digest: stored.digest.clone(),
        size_bytes: stored.size_bytes,
        pushed: stored.pushed,
        error: stored.error.clone(),
        description: stored.description.clone(),
        created_at_ms: millis(stored.created_at),
    })
}

/// The layers under the root of `record`, the base first. Its registration kept the manifests in
/// the order in which a node attaches the images: where the root has two layers or more, the image
/// of their metadata comes before them.
fn layers_of(record: &internal::StoreTemplateRecord) -> Result<Vec<public::TemplateLayer>> {
    let images = record.lower_manifests.as_deref().unwrap_or_default();
    let layers = match images {
        [_, layers @ ..] if !layers.is_empty() => layers,
        one => one,
    };
    (layers.iter())
        .map(|layer| {
            let value = serde_json::Value::Object(layer.clone().into_iter().collect());
            let manifest = Manifest::from_json(&value).map_err(|error| {
                ApiError::refused(
                    PublicCode::Internal,
                    format!(
                        "version {} holds no manifest of a layer: {error}",
                        record.artifact_id
                    ),
                )
            })?;
            let blobs = &manifest.document().blobs;
            Ok(public::TemplateLayer {
                digest: manifest.digest().to_string(),
                size_bytes: blobs.iter().map(|blob| blob.size).sum(),
            })
        })
        .collect()
}

/// The digest of the document of the root's own disk, which the durable location
/// (`origin://<origin>/objects/<digest>.<copy>`) of `record` is a copy of.
fn disk_digest_of(record: &internal::StoreTemplateRecord) -> Option<String> {
    let (_, key) = record.durable_location.as_deref()?.rsplit_once('/')?;
    let (name, _) = key.rsplit_once('.')?;
    ObjectDigest::parse(name).is_ok().then(|| name.to_owned())
}

/// The public template version of a stored one, with what `nodes` restore of it.
pub fn template_version(
    record: &internal::StoreTemplateRecord,
    nodes: Option<&Census>,
) -> Result<public::TemplateVersion> {
    let ready: Vec<_> = record
        .startups
        .iter()
        .map(|startup| ready_startup(record, startup))
        .collect();
    let (restoring, coverage) = nodes.map(|nodes| nodes.count(record, &ready)).unzip();
    let restoring = |at: usize| restoring.as_ref().and_then(|nodes| nodes.get(at).copied());
    Ok(public::TemplateVersion {
        owner: record.owner.clone(),
        name: record.name.clone(),
        version: record.version,
        backend: same_shape("backend", &record.backend)?,
        manifest_digest: record.manifest_digest.clone(),
        origin: record.origin.clone(),
        start: record
            .start
            .as_ref()
            .map(|s| same_shape("start", s))
            .transpose()?,
        mount_slots: record
            .mount_slots
            .as_ref()
            .map(|s| same_shape("mount slots", s))
            .transpose()?
            .unwrap_or_default(),
        scratch_disks: record
            .scratch_disks
            .as_ref()
            .map(|disks| same_shape("scratch disks", disks))
            .transpose()?
            .unwrap_or_default(),
        tools_release: record.tools.as_ref().map(|t| t.release.clone()),
        // A published version's artifact is published, and says so in its ID.
        published: ArtifactId::parse(&record.artifact_id).is_ok_and(|id| id.is_published()),
        startups: record
            .startups
            .iter()
            .zip(&ready)
            .enumerate()
            .map(|(at, (startup, ready))| public::StartupCheckpoint {
                artifact_id: startup.artifact_id.clone(),
                vcpus: startup.vcpus,
                mem_mib: startup.mem_mib,
                built_at_ms: millis(startup.built_at),
                class: Class::built_for(&startup.class).public(),
                ready: ready.is_some(),
                nodes: restoring(at),
            })
            .collect(),
        coverage,
        layers: layers_of(record)?,
        disk_digest: disk_digest_of(record),
        virtual_size: record.virtual_size,
        runtime: record
            .runtime
            .as_ref()
            .map(|runtime| same_shape("runtime", runtime))
            .transpose()?,
        created_at_ms: millis(record.created_at),
    })
}

/// The distribution of the template `record` names, with how many of `nodes` hold each level and
/// settled form of its latest version, from the holdings they last reported. A tenant reads no
/// node's name.
fn distribution(
    record: &internal::StoreTemplateRecord,
    nodes: &NodeList,
) -> Result<public::TemplateDistribution> {
    let level: Option<public::DistributionLevel> = record
        .distribution
        .map(|l| same_shape("distribution level", &l))
        .transpose()?;
    let node_ids: BTreeSet<&str> = nodes.iter().map(|node| node.key.node_id.as_str()).collect();
    let held = Held::of(
        &record.artifact_id,
        level,
        nodes
            .iter()
            .map(|node| (node.key.node_id.as_str(), node.holdings.as_ref())),
    );
    let holders = |level, nodes| public::DistributionHolders { level, nodes };
    Ok(public::TemplateDistribution {
        level,
        flat_disk: record.flat_disk,
        flat_memory: record.flat_memory,
        wanted_nodes: level.map_or(0, |_| count(&node_ids)),
        holders: vec![
            holders(public::DistributionLevel::Head, held.head),
            holders(public::DistributionLevel::Hot, held.hot),
            holders(public::DistributionLevel::Disk, held.disk),
            holders(public::DistributionLevel::Full, held.full),
        ],
        flat_disk_nodes: held.flat_disk,
        flat_memory_nodes: held.flat_memory,
    })
}

fn count(nodes: &BTreeSet<&str>) -> u32 {
    u32::try_from(nodes.len()).unwrap_or(u32::MAX)
}

/// How many nodes hold each level and settled form of one template, each node counted once.
#[derive(Debug, Default, PartialEq, Eq)]
struct Held {
    /// Its head.
    head: u32,
    /// Its hot data.
    hot: u32,
    /// Its root whole: encoded in the remote plane or realized flat.
    disk: u32,
    /// Its root whole and, asked at `full`, its startup checkpoints' chains whole.
    full: u32,
    /// Its startup checkpoints' disks laid out flat.
    flat_disk: u32,
    /// Its startup checkpoints' memory decoded flat.
    flat_memory: u32,
}

impl Held {
    /// The nodes of `nodes` (each named with its holdings) that hold the template `artifact`,
    /// asked at `level`. A node states its startup checkpoints warmed by what the level asks of
    /// them, so only a `full` ask makes a warmed node hold `full`.
    fn of<'a>(
        artifact: &str,
        level: Option<public::DistributionLevel>,
        nodes: impl IntoIterator<Item = (&'a str, Option<&'a SharedMap<Arc<str>, Holding>>)>,
    ) -> Self {
        let mut sets: [BTreeSet<&str>; 6] = Default::default();
        let full = level == Some(public::DistributionLevel::Full);
        for (node, holdings) in nodes {
            let Some(held) = holdings.and_then(|holdings| holdings.get(artifact)) else {
                continue;
            };
            let flags = held.flags;
            let whole = flags.encoded || flags.realized;
            let holds = [
                flags.head,
                flags.hot,
                whole,
                whole && flags.hot && full,
                flags.flat_disk,
                flags.flat_memory,
            ];
            for (set, _) in sets.iter_mut().zip(holds).filter(|(_, holds)| *holds) {
                set.insert(node);
            }
        }
        let [head, hot, disk, full, flat_disk, flat_memory] = sets.each_ref().map(count);
        Held {
            head,
            hot,
            disk,
            full,
            flat_disk,
            flat_memory,
        }
    }
}

/// The store-backed resources of the public API.
#[derive(Debug)]
pub struct Resources {
    store: Arc<StoreClient>,
    policies: Arc<PolicyHolder>,
    /// The reads a create keeps of templates, which a template write here forgets.
    catalog: Arc<Catalog>,
    /// What shows that a registration's own copies hold their bytes; none shows nothing.
    proofs: Option<ObjectProofs>,
    /// What tells a node that a snapshot it sealed is deleted; none tells no node.
    releases: Option<SnapshotReleases>,
}

impl Resources {
    /// The resources over the store, the policy snapshot and what the creates read.
    pub fn new(
        store: Arc<StoreClient>,
        policies: Arc<PolicyHolder>,
        catalog: Arc<Catalog>,
    ) -> Self {
        Resources {
            store,
            policies,
            catalog,
            proofs: None,
            releases: None,
        }
    }

    /// The resources, whose snapshot deletes have `releases` tell the node.
    pub fn with_releases(mut self, releases: SnapshotReleases) -> Self {
        self.releases = Some(releases);
        self
    }

    /// The resources, whose template registrations have `proofs` read a copy of an object that
    /// other tenants' artifacts hold.
    pub fn with_proofs(mut self, proofs: ObjectProofs) -> Self {
        self.proofs = Some(proofs);
        self
    }

    // ---- snapshots

    /// `GET /v1/snapshots/{artifact_id}`.
    pub async fn get_snapshot(
        &self,
        caller: &TenantCaller,
        artifact: ArtifactId,
    ) -> Result<Answer> {
        let record: internal::InternalArtifactRecord = self
            .store
            .find(
                &InternalPath::new("/internal/v1/artifacts")
                    .segment(artifact)
                    .query("reader", caller.tenant),
            )
            .await?
            .ok_or_else(|| not_found("snapshot"))?;
        if record.kind != internal::ArtifactKind::Snapshot || record.recovery.is_some() {
            return Err(not_found("snapshot"));
        }
        Answer::ok(&snapshot(&record)?)
    }

    /// `DELETE /v1/snapshots/{artifact_id}`: its replay is its state.
    pub async fn delete_snapshot(
        &self,
        caller: &TenantCaller,
        artifact: ArtifactId,
        key: &IdempotencyKey,
    ) -> Result<Answer> {
        check_key(DigestRoute::SnapshotsDelete, &serde_json::Map::new(), key)?;
        // The ID states its owner, and only the owner deletes.
        if artifact.tenant() != caller.tenant {
            return Err(not_found("snapshot"));
        }
        let (_, record, mark): (_, internal::InternalArtifactRecord, _) = self
            .store
            .write(
                Method::DELETE,
                &InternalPath::new("/internal/v1/artifacts")
                    .segment(artifact)
                    .query("tenant_id", caller.tenant),
                None,
                TEMPLATE_MARK,
            )
            .await?;
        let id = artifact.to_string();
        self.catalog.forget_snapshot(&id);
        if let Some(mark) = mark {
            self.catalog.names().wrote_artifact(&id, mark);
        }
        if let Some(releases) = &self.releases {
            releases.deleted(&record);
        }
        Answer::ok(&snapshot(&record)?)
    }

    /// `GET /v1/snapshots`: the ready checkpoints the tenant may read, by artifact ID.
    pub async fn list_snapshots(
        &self,
        caller: &TenantCaller,
        cursor: Option<&str>,
        limit: Option<u64>,
    ) -> Result<Answer> {
        let limit = page_limit(limit)?;
        let body = encode(
            "artifact query",
            &internal::ArtifactQueryRequest {
                tenant_id: caller.tenant.to_string(),
                kind: Some(internal::ArtifactKind::Snapshot),
                after: cursor.map(str::to_owned),
                limit: u32::try_from(limit).unwrap_or(u32::MAX),
            },
        )?;
        let (_, list): (_, internal::InternalArtifactListResponse) = self
            .store
            .call(
                Method::POST,
                &InternalPath::new("/internal/v1/artifacts/query"),
                Some(body),
            )
            .await?;
        Answer::ok(&public::SnapshotList {
            snapshots: list.artifacts.iter().map(snapshot).collect::<Result<_>>()?,
            next_cursor: list.next,
        })
    }

    // ---- network policies

    fn policy_path(tenant: TenantId, policy: &str, version: &str) -> Result<InternalPath> {
        agentrun_network_policy::PolicyId::parse(policy)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
        agentrun_network_policy::PolicyVersion::parse(version)
            .map_err(|e| ApiError::refused(PublicCode::InvalidRequest, e.to_string()))?;
        Ok(InternalPath::new("/internal/v1/tenants")
            .segment(tenant)
            .fixed("network-policies")
            .segment(policy)
            .fixed("versions")
            .segment(version))
    }

    /// `PUT /v1/network-policies/{policy_id}/versions/{version}`: `201` with a new version, `200`
    /// when the version already holds the same content, `409` when it holds other content.
    pub async fn publish_policy(
        &self,
        caller: &TenantCaller,
        policy: &str,
        version: &str,
        document: public::NetworkPolicyDocument,
    ) -> Result<Answer> {
        let path = Self::policy_path(caller.tenant, policy, version)?;
        let held: Option<internal::NetworkPolicyRecord> = self.store.find(&path).await?;
        let document: internal::NetworkPolicyDocument = same_shape("policy document", &document)?;
        let (_, record): (_, internal::NetworkPolicyRecord) = self
            .store
            .call(
                Method::PUT,
                &path,
                Some(encode("policy document", &document)?),
            )
            .await?;
        let status = if held.is_some() {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        };
        Ok(Answer::json(status, &policy_version(&record)?)?
            .located(format!("/v1/network-policies/{policy}/versions/{version}")))
    }

    /// `GET /v1/network-policies/{policy_id}/versions/{version}`.
    pub async fn get_policy(
        &self,
        caller: &TenantCaller,
        policy: &str,
        version: &str,
    ) -> Result<Answer> {
        let path = Self::policy_path(caller.tenant, policy, version)?;
        let record: internal::NetworkPolicyRecord = self
            .store
            .find(&path)
            .await?
            .ok_or_else(|| not_found("network policy version"))?;
        Answer::ok(&policy_version(&record)?)
    }

    /// `DELETE` (retire) or `POST .../revoke` of a policy version.
    pub async fn end_policy(
        &self,
        caller: &TenantCaller,
        policy: &str,
        version: &str,
        revoke: bool,
        key: &IdempotencyKey,
    ) -> Result<Answer> {
        let route = if revoke {
            DigestRoute::NetworkPoliciesRevoke
        } else {
            DigestRoute::NetworkPoliciesRetire
        };
        check_key(route, &serde_json::Map::new(), key)?;
        let path = Self::policy_path(caller.tenant, policy, version)?;
        let (method, path) = if revoke {
            (Method::POST, path.fixed("revoke"))
        } else {
            (Method::DELETE, path)
        };
        let (_, record): (_, internal::NetworkPolicyRecord) =
            self.store.call(method, &path, None).await?;
        self.catalog.policies().wrote(&record.metadata);
        Answer::ok(&policy_version(&record)?)
    }

    /// `GET /v1/network-policies`: the tenant's versions, through the store's catalog sync.
    pub async fn list_policies(
        &self,
        caller: &TenantCaller,
        cursor: Option<&str>,
        limit: Option<u64>,
        policy_id: Option<&str>,
    ) -> Result<Answer> {
        let limit = page_limit(limit)?;
        let cursor: Option<internal::NetworkPolicyCursor> = match cursor {
            Some(text) => Some(
                B64.decode(text)
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .ok_or_else(|| {
                        ApiError::refused(
                            PublicCode::InvalidRequest,
                            "the cursor is not one this API answered",
                        )
                    })?,
            ),
            None => None,
        };
        let request = internal::NetworkPolicySyncRequest {
            tenant_id: caller.tenant.to_string(),
            cursor,
            limit: limit as u64,
            required: Vec::new(),
        };
        let (_, sync): (_, internal::NetworkPolicySyncResponse) = self
            .store
            .call(
                Method::POST,
                &InternalPath::new("/internal/v1/network-policy-catalog:sync"),
                Some(encode("policy sync", &request)?),
            )
            .await?;
        let mut versions = Vec::new();
        for change in &sync.changes {
            if policy_id.is_some_and(|p| p != change.reference.policy_id) {
                continue;
            }
            let path = Self::policy_path(
                caller.tenant,
                &change.reference.policy_id,
                &change.reference.version,
            )?;
            if let Some(record) = self
                .store
                .find::<internal::NetworkPolicyRecord>(&path)
                .await?
            {
                versions.push(policy_version(&record)?);
            }
        }
        let next_cursor = sync
            .has_more
            .then(|| serde_json::to_vec(&sync.cursor).ok().map(|b| B64.encode(b)))
            .flatten();
        Answer::ok(&public::NetworkPolicyVersionList {
            versions,
            next_cursor,
        })
    }

    // ---- warm profiles

    /// `GET /v1/warm-profiles` and `GET .../{profile_id}`, with the stock each counts as the
    /// replica last heard the nodes.
    pub async fn warm_profiles(
        &self,
        caller: &TenantCaller,
        profile: Option<&WarmProfileId>,
        creator: &CreateBoundary,
    ) -> Result<Answer> {
        let view = self.policies.view();
        let stored: Vec<internal::StoreWarmProfile> = view
            .iter()
            .flat_map(|v| v.snapshot().warm_profiles.iter())
            .filter(|p| p.tenant_id == caller.tenant.as_str())
            .filter(|p| profile.is_none_or(|id| p.id == id.as_str()))
            .cloned()
            .collect();
        let mut profiles = Vec::with_capacity(stored.len());
        for stored in &stored {
            let mut answered = warm_profile(stored)?;
            let resolved = ResolvedProfile::of(stored, None);
            let counts = creator.profile_counts(caller, &resolved).await;
            // A profile's count includes its frozen subset; so do its ready and creating stock.
            answered.ready = counts.ready.saturating_add(counts.frozen_ready);
            answered.creating = counts.creating.saturating_add(counts.frozen_creating);
            answered.frozen_ready = counts.frozen_ready;
            answered.frozen_creating = counts.frozen_creating;
            profiles.push(answered);
        }
        match profile {
            Some(_) => match profiles.into_iter().next() {
                Some(found) => Answer::ok(&found),
                None => Err(not_found("warm profile")),
            },
            None => Answer::ok(&public::WarmProfileList {
                profiles,
                next_cursor: None,
            }),
        }
    }

    /// `PUT /v1/warm-profiles/{profile_id}`.
    pub async fn put_warm_profile(
        &self,
        caller: &TenantCaller,
        profile: &WarmProfileId,
        request: public::WarmProfileRequest,
        key: &IdempotencyKey,
        creator: &CreateBoundary,
    ) -> Result<Answer> {
        check_key(DigestRoute::WarmProfilesPut, &request, key)?;
        creator.check_profile(caller, &request).await?;
        let body = internal::StoreWarmProfileSet {
            source: same_shape("warm source", &request.source)?,
            count: request.count,
            frozen_count: request.frozen_count,
            network: request
                .network
                .as_ref()
                .map(|n| same_shape("network", n))
                .transpose()?,
            budget: creator.stock_budget(caller),
        };
        let (_, stored): (_, internal::StoreWarmProfile) = self
            .store
            .call(
                Method::PUT,
                &InternalPath::new("/internal/v1/tenants")
                    .segment(caller.tenant)
                    .fixed("warm-profiles")
                    .segment(profile),
                Some(encode("warm profile", &body)?),
            )
            .await?;
        self.read_back().await;
        Answer::ok(&warm_profile(&stored)?)
    }

    /// `DELETE /v1/warm-profiles/{profile_id}`.
    pub async fn delete_warm_profile(
        &self,
        caller: &TenantCaller,
        profile: &WarmProfileId,
        key: &IdempotencyKey,
    ) -> Result<Answer> {
        check_key(
            DigestRoute::WarmProfilesDelete,
            &serde_json::Map::new(),
            key,
        )?;
        let (_, stored): (_, internal::StoreWarmProfile) = self
            .store
            .call(
                Method::DELETE,
                &InternalPath::new("/internal/v1/tenants")
                    .segment(caller.tenant)
                    .fixed("warm-profiles")
                    .segment(profile),
                None,
            )
            .await?;
        self.read_back().await;
        Answer::ok(&warm_profile(&stored)?)
    }

    // ---- toolkits

    /// `GET /v1/toolkits` and `GET .../{toolkit_id}`.
    pub async fn toolkits(&self, caller: &TenantCaller, id: Option<ArtifactId>) -> Result<Answer> {
        // A toolkit is its tenant's alone, and its ID states the tenant.
        if id.is_some_and(|id| id.tenant() != caller.tenant) {
            return Err(not_found("toolkit"));
        }
        let toolkits = self.catalog.toolkits();
        let Some(id) = id.map(|id| id.to_string()) else {
            let held = toolkits.now().await?;
            return Answer::ok(&public::ToolkitList {
                toolkits: held
                    .of(caller.tenant)
                    .into_iter()
                    .filter_map(toolkit)
                    .collect(),
                next_cursor: None,
            });
        };
        let held = toolkits.now().await?;
        match held
            .get(caller.tenant, &id)
            .and_then(|found| toolkit(found))
        {
            Some(found) => Answer::ok(&found),
            None => Err(not_found("toolkit")),
        }
    }

    /// `DELETE /v1/toolkits/{toolkit_id}`.
    pub async fn delete_toolkit(
        &self,
        caller: &TenantCaller,
        id: ArtifactId,
        key: &IdempotencyKey,
    ) -> Result<Answer> {
        check_key(DigestRoute::ToolkitsDelete, &serde_json::Map::new(), key)?;
        if id.tenant() != caller.tenant {
            return Err(not_found("toolkit"));
        }
        let (_, stored, revision): (_, internal::StoreToolkit, _) = self
            .store
            .write(
                Method::DELETE,
                &InternalPath::new("/internal/v1/toolkits")
                    .segment(id)
                    .query("tenant_id", caller.tenant),
                None,
                TOOLKIT_REVISION,
            )
            .await?;
        self.catalog.toolkits().wrote(&stored, revision);
        let mut answer = toolkit(&stored);
        if answer.is_none() {
            let mut kept = stored.clone();
            kept.state = internal::StoreToolkitState::Ready;
            answer = toolkit(&kept);
        }
        Answer::ok(&answer)
    }

    /// `PUT /v1/toolkits/{toolkit_id}/distribution`.
    pub async fn distribute_toolkit(
        &self,
        caller: &TenantCaller,
        id: ArtifactId,
        request: public::ToolkitDistributionRequest,
        key: &IdempotencyKey,
    ) -> Result<Answer> {
        check_key(DigestRoute::ToolkitsDistribution, &request, key)?;
        if id.tenant() != caller.tenant {
            return Err(not_found("toolkit"));
        }
        let body = internal::ToolkitPushRequest {
            tenant_id: caller.tenant.to_string(),
            pushed: request.pushed,
        };
        let (_, stored, revision): (_, internal::StoreToolkit, _) = self
            .store
            .write(
                Method::PUT,
                &InternalPath::new("/internal/v1/toolkits")
                    .segment(id)
                    .fixed("distribution"),
                Some(encode("toolkit push", &body)?),
                TOOLKIT_REVISION,
            )
            .await?;
        self.catalog.toolkits().wrote(&stored, revision);
        toolkit(&stored)
            .ok_or_else(|| not_found("toolkit"))
            .and_then(|t| Answer::ok(&t))
    }

    // ---- templates

    fn template_name(owner: &str, name: &str) -> Result<TemplateName> {
        TemplateName::parse(&format!("{owner}/{name}")).map_err(|_| not_found("template"))
    }

    /// `GET /v1/templates/{owner}/{name}`: one version the caller may read, else the latest.
    pub async fn get_template(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        version: Option<u64>,
        nodes: Option<&Census>,
    ) -> Result<Answer> {
        let record = self.template(caller, owner, name, version).await?;
        Answer::ok(&template_version(&record, nodes)?)
    }

    async fn template(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        version: Option<u64>,
    ) -> Result<internal::StoreTemplateRecord> {
        let name = Self::template_name(owner, name)?;
        let mut path = InternalPath::new("/internal/v1/templates")
            .segment(name.tenant())
            .segment(name.name())
            .query("reader", caller.tenant);
        if let Some(version) = version {
            path = path.query("version", version);
        }
        self.store
            .find(&path)
            .await?
            .ok_or_else(|| not_found("template"))
    }

    /// `GET /v1/templates/{owner}/{name}/versions`, oldest first.
    pub async fn template_versions(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        cursor: Option<&str>,
        limit: Option<u64>,
        nodes: Option<&Census>,
    ) -> Result<Answer> {
        let limit = page_limit(limit)?;
        let template = Self::template_name(owner, name)?;
        let mut path = InternalPath::new("/internal/v1/templates")
            .segment(template.tenant())
            .segment(template.name())
            .fixed("versions")
            .query("reader", caller.tenant)
            .query("limit", limit);
        if let Some(after) = cursor {
            let after: u64 = after.parse().map_err(|_| {
                ApiError::refused(
                    PublicCode::InvalidRequest,
                    "the cursor is not one this API answered",
                )
            })?;
            path = path.query("after", after);
        }
        let (_, page): (_, internal::StoreTemplatePage) =
            self.store.call(Method::GET, &path, None).await?;
        Answer::ok(&public::TemplateVersionList {
            versions: page
                .templates
                .iter()
                .map(|record| template_version(record, nodes))
                .collect::<Result<_>>()?,
            next_cursor: page.next,
        })
    }

    /// `GET /v1/templates`: the caller's own names at their latest versions.
    pub async fn list_templates(
        &self,
        caller: &TenantCaller,
        cursor: Option<&str>,
        limit: Option<u64>,
        nodes: Option<&Census>,
    ) -> Result<Answer> {
        let limit = page_limit(limit)?;
        let mut path = InternalPath::new("/internal/v1/templates")
            .query("owner", caller.tenant)
            .query("limit", limit);
        if let Some(after) = cursor {
            path = path.query("after", after);
        }
        let (_, page): (_, internal::StoreTemplatePage) =
            self.store.call(Method::GET, &path, None).await?;
        let templates = page
            .templates
            .iter()
            .map(|record| {
                Ok(public::Template {
                    owner: record.owner.clone(),
                    name: record.name.clone(),
                    latest: template_version(record, nodes)?,
                })
            })
            .collect::<Result<_>>()?;
        Answer::ok(&public::TemplateList {
            templates,
            next_cursor: page.next,
        })
    }

    /// Reads the policy snapshot after a write of this replica, so its next read and create see
    /// the write. A store that does not answer leaves the write answered and the snapshot to its
    /// own poll.
    async fn read_back(&self) {
        let held = self.policies.mark();
        match self.store.policy_snapshot(held.as_ref()).await {
            Ok(Some(snapshot)) => {
                self.policies.install(snapshot);
            }
            Ok(None) => self.policies.vouched_ago(std::time::Duration::ZERO),
            Err(error) => {
                tracing::debug!(error = %error, "the policy snapshot was not read back after a write");
            }
        }
    }

    /// This replica wrote the template `name`: its next create reads the write, or asks the store.
    fn wrote_template(&self, name: &TemplateName, mark: Option<u64>) {
        if let Some(mark) = mark {
            self.catalog.names().wrote(name, mark);
        }
    }

    /// `PUT /v1/templates/{owner}/{name}`: registers the next version of a template whose bytes
    /// an operator's tool already uploaded, or answers the version that holds the same content.
    /// The store binds the copy of every object the manifests name and records the template's
    /// durable location, the copy of its root.
    pub async fn register_template(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        request: public::TemplateRegistration,
        nodes: Option<&Census>,
    ) -> Result<Answer> {
        let template = TemplateName::parse(&format!("{owner}/{name}"))
            .map_err(|e| invalid(format!("the template name: {e}")))?;
        if template.tenant() != caller.tenant {
            return Err(ApiError::refused(
                PublicCode::Forbidden,
                "a template is registered by its owner only",
            ));
        }
        let published = request.published.unwrap_or(false);
        if published && request.grants.as_ref().is_some_and(|g| !g.is_empty()) {
            return Err(invalid("a published template takes no grants".to_owned()));
        }
        if let Some(start) = &request.start {
            agentrun_domain::check_template_start(start).map_err(|e| invalid(e.to_string()))?;
        }
        let images = version_images(&request)?;
        crate::slots::checked(request.mount_slots.as_deref())?;
        let copies = registration_copies(&request)?;
        check_copies(&images, &copies)?;
        let location = format!(
            "origin://{}/objects/{}.{}",
            request.origin, request.root.name, request.root.copy
        );
        let sizes = object_sizes(&images);
        // In the order in which a node attaches them.
        let lower_manifests = (images.lowers().iter())
            .map(|lower| document_json(lower.bytes()))
            .collect::<Result<Vec<_>>>()?;
        let runtime = runtime_of(&request.chain)?;
        crate::guests::check_version(
            crate::guests::profile_of(runtime.as_ref()),
            request.start.as_ref(),
            (request.mount_slots.as_ref()).is_some_and(|slots| !slots.is_empty())
                || (request.scratch_disks.as_ref()).is_some_and(|disks| !disks.is_empty()),
        )?;
        let mut body = internal::StoreTemplateRegistration {
            runtime,
            artifact_id: agentrun_identity::ArtifactId::new_v7(published, caller.tenant)
                .to_string(),
            owner: caller.tenant.to_string(),
            name: template.name().to_owned(),
            created_by: caller.tenant.to_string(),
            backend: same_shape("backend", &request.backend)?,
            manifest_digest: request.manifest_digest.clone(),
            origin: request.origin.clone(),
            durable_location: location,
            object_digests: sizes.keys().cloned().collect(),
            copies,
            lower_manifests: (!lower_manifests.is_empty()).then_some(lower_manifests),
            virtual_size: images.virtual_size(),
            grants: request.grants.clone(),
            start: request
                .start
                .as_ref()
                .map(|s| same_shape("start", s))
                .transpose()?,
            startup: None,
            mount_slots: request
                .mount_slots
                .as_ref()
                .map(|s| same_shape("mount slots", s))
                .transpose()?,
            scratch_disks: request
                .scratch_disks
                .as_ref()
                .map(|disks| same_shape("scratch disks", disks))
                .transpose()?,
            tools_release: request.tools_release.clone(),
            verified: None,
            source_artifact_id: None,
        };
        let (status, record, mark) = match self.send_registration(&body).await? {
            Registered::Version(status, record, mark) => (status, record, mark),
            Registered::Unproven(names) => {
                body.verified = Some(self.prove(&body, &names, &sizes).await?);
                match self.send_registration(&body).await? {
                    Registered::Version(status, record, mark) => (status, record, mark),
                    // An artifact of another tenant took one more of its objects meanwhile.
                    Registered::Unproven(_) => {
                        return Err(ApiError::refused(
                            PublicCode::ArtifactUnavailable,
                            "the registration's objects changed hands: send it again",
                        ));
                    }
                }
            }
        };
        self.wrote_template(&template, mark);
        self.read_back().await;
        let status = if record.created {
            StatusCode::CREATED
        } else {
            status
        };
        Answer::json(status, &template_version(&record, nodes)?)
    }

    async fn send_registration(
        &self,
        body: &internal::StoreTemplateRegistration,
    ) -> Result<Registered> {
        let reply = self
            .store
            .send(
                Method::POST,
                &InternalPath::new("/internal/v1/templates"),
                Some(encode("template registration", body)?),
            )
            .await?;
        if !reply.status.is_success() {
            return Err(refusal_of(Peer::Store, &reply));
        }
        if reply.status == StatusCode::ACCEPTED {
            let asked: internal::StoreTemplateProofs = decode_reply(Peer::Store, &reply)?;
            return Ok(Registered::Unproven(asked.objects));
        }
        let record = Box::new(decode_reply(Peer::Store, &reply)?);
        let mark = number_in(&reply, TEMPLATE_MARK);
        Ok(Registered::Version(reply.status, record, mark))
    }

    /// Has a node read the registration's copies of `names`: each must hold its bytes.
    async fn prove(
        &self,
        body: &internal::StoreTemplateRegistration,
        names: &[String],
        sizes: &BTreeMap<String, u64>,
    ) -> Result<Vec<String>> {
        let unshown = |name: &String| {
            ApiError::refused(
                PublicCode::Forbidden,
                format!("the registration brings no copy of object {name} that shows its bytes"),
            )
        };
        let mut objects = Vec::with_capacity(names.len());
        for name in names {
            let copy = body.copies.iter().find(|c| c.name == *name);
            let (Some(copy), Some(size)) = (copy, sizes.get(name)) else {
                return Err(unshown(name));
            };
            objects.push(internal::NodeObjectCopy {
                name: name.clone(),
                copy: copy.copy.clone(),
                size_bytes: *size,
            });
        }
        let Some(proofs) = &self.proofs else {
            return Err(ApiError::refused(
                PublicCode::ArtifactUnavailable,
                "this replica asks no node",
            ));
        };
        let verified = proofs.verify(&body.origin, objects).await?;
        match names.iter().find(|name| !verified.contains(name)) {
            Some(name) => Err(unshown(name)),
            None => Ok(names.to_vec()),
        }
    }

    /// `DELETE /v1/templates/{owner}/{name}?version=N`.
    pub async fn delete_template(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        version: Option<u64>,
        key: &IdempotencyKey,
        nodes: Option<&Census>,
    ) -> Result<Answer> {
        let version = version
            .ok_or_else(|| ApiError::refused(PublicCode::InvalidRequest, "version is required"))?;
        check_key(
            DigestRoute::TemplatesDelete,
            &serde_json::json!({"version": version}),
            key,
        )?;
        let template = Self::template_name(owner, name)?;
        if template.tenant() != caller.tenant {
            return Err(not_found("template"));
        }
        let (_, record, mark): (_, internal::StoreTemplateRecord, _) = self
            .store
            .write(
                Method::DELETE,
                &InternalPath::new("/internal/v1/templates")
                    .segment(template.tenant())
                    .segment(template.name())
                    .query("version", version),
                None,
                TEMPLATE_MARK,
            )
            .await?;
        self.wrote_template(&template, mark);
        self.read_back().await;
        Answer::ok(&template_version(&record, nodes)?)
    }

    /// `GET /v1/templates/{owner}/{name}/distribution`.
    pub async fn template_distribution(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        nodes: &NodeList,
    ) -> Result<Answer> {
        let record = self.template(caller, owner, name, None).await?;
        // Where a template is distributed is its owner's to know.
        if caller.tenant.as_str() != owner {
            return Err(ApiError::refused(PublicCode::NotFound, "no such template"));
        }
        Answer::ok(&distribution(&record, nodes)?)
    }

    /// `PUT` (a level) or `DELETE` (a withdrawal) of `/v1/templates/{owner}/{name}/distribution`.
    pub async fn set_template_distribution(
        &self,
        caller: &TenantCaller,
        owner: &str,
        name: &str,
        request: Option<public::TemplateDistributionRequest>,
        key: &IdempotencyKey,
        nodes: &NodeList,
    ) -> Result<Answer> {
        check_key(DigestRoute::TemplatesDistribution, &request, key)?;
        let template = Self::template_name(owner, name)?;
        if template.tenant() != caller.tenant {
            return Err(not_found("template"));
        }
        let level: Option<internal::DistributionLevel> = request
            .as_ref()
            .map(|r| same_shape("distribution level", &r.level))
            .transpose()?;
        let flat_disk = asked_flat_disk(level.as_ref(), request.as_ref().and_then(|r| r.flat_disk));
        let body = internal::StoreTemplateDistribution {
            reader: caller.tenant.to_string(),
            distribution: level,
            flat_disk,
            flat_memory: request
                .as_ref()
                .and_then(|r| r.flat_memory)
                .unwrap_or(false),
        };
        let (_, record, mark): (_, internal::StoreTemplateRecord, _) = self
            .store
            .write(
                Method::PUT,
                &InternalPath::new("/internal/v1/templates")
                    .segment(template.tenant())
                    .segment(template.name())
                    .fixed("distribution"),
                Some(encode("distribution", &body)?),
                TEMPLATE_MARK,
            )
            .await?;
        self.wrote_template(&template, mark);
        self.read_back().await;
        Answer::ok(&distribution(&record, nodes)?)
    }
}

/// Whether a distribution at `level` asks a flat disk: as `asked` says where it says, else at
/// the levels that hold the disk whole (`disk` and `full`). A form asked at a level that cannot
/// hold it is passed on as asked, for the store to refuse.
fn asked_flat_disk(level: Option<&internal::DistributionLevel>, asked: Option<bool>) -> bool {
    asked.unwrap_or(matches!(
        level,
        Some(internal::DistributionLevel::Disk | internal::DistributionLevel::Full)
    ))
}

#[cfg(test)]
#[path = "resources.test.rs"]
mod tests;

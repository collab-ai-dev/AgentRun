//! Artifacts: staging, seal, ready, release, reads under the access rule, references, and the
//! release of a recovery checkpoint an anchor lets go.
//!
//! State moves forward: `staging` → `sealed` → `ready` (or `held`), then `deleting` → `purging` →
//! `purged`; the one step back is `purging` → `deleting`. `refcount` moves in place, never from a
//! read record.

use agentrun_artifact_format::{ArtifactKind as FormatKind, Blob, Manifest};
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};
use agentrun_internal_api::models::{
    ArtifactKind, ArtifactManifest, ArtifactQueryRequest, ArtifactReadyRequest,
    ArtifactSealRequest, ArtifactStageRequest, ArtifactState, InternalArtifactListResponse,
    InternalArtifactRecord, NodeInstanceKey, StoreToolkitBody, StoreToolkitState,
};
use serde::{Deserialize, Serialize};

use super::{from_json, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// The stored state of an artifact only peers hold (a handoff's checkpoint). The wire has no such
/// state: a held record answers `sealed` with its `held` peers named.
pub const HELD: &str = "held";

/// Toolkits a tenant holds at most (building or ready).
pub const TOOLKITS_PER_TENANT: i64 = 5;

/// The kinds of reference an artifact carries.
pub mod refs {
    /// The staging operation, which a delete ignores.
    pub const OPERATION: &str = "operation";
    /// An anchor's archive, pending restore or replica.
    pub const ANCHOR: &str = "anchor";
    /// A ready artifact's parent.
    pub const PARENT: &str = "parent";
    /// A template version.
    pub const TEMPLATE: &str = "template";
    /// A template version's startup checkpoint.
    pub const TEMPLATE_STARTUP: &str = "template-startup";
}

/// The holder text of an anchor's reference.
pub fn anchor_holder(sandbox_id: &str) -> String {
    format!("anchor:{sandbox_id}")
}

/// The holder text of an operation's reference.
pub fn operation_holder(operation_id: &agentrun_identity::Uuid) -> String {
    format!("operation:{operation_id}")
}

#[derive(Serialize, Deserialize)]
struct Body {
    record: InternalArtifactRecord,
    #[serde(default)]
    toolkit_state: Option<StoreToolkitState>,
}

/// One artifact as the store holds it.
#[derive(Clone, Debug)]
pub struct Artifact {
    /// The record; `manifest` and `object_digests` are filled only where the read asked for them.
    pub record: InternalArtifactRecord,
    /// The stored state, `held` included.
    pub state: String,
    /// A toolkit's state.
    pub toolkit_state: Option<StoreToolkitState>,
}

/// The wire text of a state.
pub fn state_text(state: ArtifactState) -> &'static str {
    match state {
        ArtifactState::Staging => "staging",
        ArtifactState::Sealed => "sealed",
        ArtifactState::Ready => "ready",
        ArtifactState::Deleting => "deleting",
        ArtifactState::Purging => "purging",
        ArtifactState::Purged => "purged",
    }
}

fn wire_state(stored: &str) -> Result<ArtifactState> {
    Ok(match stored {
        "staging" => ArtifactState::Staging,
        "sealed" | HELD => ArtifactState::Sealed,
        "ready" => ArtifactState::Ready,
        "deleting" => ArtifactState::Deleting,
        "purging" => ArtifactState::Purging,
        "purged" => ArtifactState::Purged,
        other => return crate::error::invariant("artifact", format!("state {other}")),
    })
}

fn kind_text(kind: ArtifactKind) -> &'static str {
    match kind {
        ArtifactKind::Rootfs => "rootfs",
        ArtifactKind::Snapshot => "snapshot",
        ArtifactKind::Toolkit => "toolkit",
    }
}

fn of_row(row: &Row) -> Result<Artifact> {
    let body: Body = from_json("artifact", row.text("body")?)?;
    let mut record = body.record;
    let state = row.text("state")?.to_owned();
    record.state = wire_state(&state)?;
    record.refcount = u64::try_from(row.int("refcount")?).unwrap_or(0);
    record.ready_revision = row
        .opt_int("ready_revision")?
        .and_then(|r| u64::try_from(r).ok());
    record.deleted_at = row.opt_int("deleted_at")?;
    record.updated_at = row.int("updated_at")?;
    record.manifest_digest = row.opt_text("manifest_digest")?.map(str::to_owned);
    Ok(Artifact {
        record,
        state,
        toolkit_state: body.toolkit_state,
    })
}

fn row_of(artifact: &Artifact) -> Result<Row> {
    let r = &artifact.record;
    let mut stripped = r.clone();
    stripped.manifest = None;
    stripped.object_digests = Vec::new();
    stripped.grants = Vec::new();
    let body = Body {
        record: stripped,
        toolkit_state: artifact.toolkit_state,
    };
    Row::new(
        Table::Artifacts,
        vec![
            Value::text(&r.artifact_id),
            Value::text(&r.tenant_id),
            Value::text(kind_text(r.kind)),
            Value::text(&artifact.state),
            Value::opt_text(r.manifest_digest.clone()),
            Value::opt_text(r.parent_id.clone()),
            Value::Int(i64::try_from(r.refcount).unwrap_or(i64::MAX)),
            Value::opt_text(r.operation_id.map(|o| o.to_string())),
            Value::opt_int(r.ready_revision.and_then(|v| i64::try_from(v).ok())),
            Value::opt_int(r.deleted_at),
            Value::Int(r.updated_at),
            Value::text(to_json("artifact", &body)?),
        ],
    )
}

/// One artifact, without its manifest and objects unless `contents`.
pub fn load(
    tx: &mut dyn Tx,
    artifact_id: &str,
    lock: Lock,
    contents: bool,
) -> Result<Option<Artifact>> {
    let Some(row) = tx.get(Table::Artifacts, &[Value::text(artifact_id)], lock)? else {
        return Ok(None);
    };
    let mut artifact = of_row(&row)?;
    if contents {
        fill_contents(tx, &mut artifact)?;
    }
    Ok(Some(artifact))
}

/// Reads an artifact's manifest, objects and grants into its record.
pub fn fill_contents(tx: &mut dyn Tx, artifact: &mut Artifact) -> Result<()> {
    let id = Value::text(&artifact.record.artifact_id);
    if let Some(row) = tx.get(
        Table::ArtifactContents,
        std::slice::from_ref(&id),
        Lock::None,
    )? {
        artifact.record.manifest = row
            .opt_text("manifest")?
            .map(|m| from_json("artifact manifest", m))
            .transpose()?;
        artifact.record.object_digests = from_json("artifact objects", row.text("objects")?)?;
    }
    artifact.record.grants = grants_of(tx, &artifact.record.artifact_id)?;
    Ok(())
}

/// The objects an artifact names, without its manifest.
pub fn objects_of(tx: &mut dyn Tx, artifact_id: &str) -> Result<Vec<String>> {
    match tx.get(
        Table::ArtifactContents,
        &[Value::text(artifact_id)],
        Lock::None,
    )? {
        Some(row) => from_json("artifact objects", row.text("objects")?),
        None => Ok(Vec::new()),
    }
}

fn grants_of(tx: &mut dyn Tx, artifact_id: &str) -> Result<Vec<String>> {
    tx.select(
        &Select::from(Table::ArtifactGrants)
            .when(Cond::Eq("artifact_id", Value::text(artifact_id)))
            .asc("grantee"),
    )?
    .iter()
    .map(|r| r.text("grantee").map(str::to_owned))
    .collect()
}

/// Inserts a new artifact row with its contents.
pub fn insert(tx: &mut dyn Tx, artifact: &Artifact) -> Result<()> {
    tx.insert(&row_of(artifact)?)?;
    write_contents(tx, artifact, true)?;
    for grantee in &artifact.record.grants {
        tx.insert(&Row::new(
            Table::ArtifactGrants,
            vec![
                Value::text(&artifact.record.artifact_id),
                Value::text(grantee),
            ],
        )?)?;
    }
    Ok(())
}

fn write_contents(tx: &mut dyn Tx, artifact: &Artifact, insert: bool) -> Result<()> {
    let r = &artifact.record;
    let row = Row::new(
        Table::ArtifactContents,
        vec![
            Value::text(&r.artifact_id),
            Value::opt_text(
                r.manifest
                    .as_ref()
                    .map(|m| to_json("artifact manifest", m))
                    .transpose()?,
            ),
            Value::text(to_json("artifact objects", &r.object_digests)?),
        ],
    )?;
    if insert {
        tx.insert(&row)
    } else {
        tx.update(&row).map(drop)
    }
}

/// Writes an artifact's row (not its refcount's in-place moves, which [`add_ref`] makes).
pub fn save(tx: &mut dyn Tx, artifact: &mut Artifact, contents: bool) -> Result<()> {
    artifact.record.updated_at = tx.now_ms()?;
    artifact.record.state = wire_state(&artifact.state)?;
    // The refcount column moves only in place: keep what the row holds now.
    let id = [Value::text(&artifact.record.artifact_id)];
    if let Some(row) = tx.get(Table::Artifacts, &id, Lock::None)? {
        artifact.record.refcount = u64::try_from(row.int("refcount")?).unwrap_or(0);
    }
    tx.update(&row_of(artifact)?)?;
    if contents {
        write_contents(tx, artifact, false)?;
    }
    Ok(())
}

/// Adds a reference; answers whether it was new.
pub fn add_ref(tx: &mut dyn Tx, artifact_id: &str, holder: &str, kind: &str) -> Result<bool> {
    let key = [Value::text(artifact_id), Value::text(holder)];
    if tx.get(Table::ArtifactRefs, &key, Lock::Update)?.is_some() {
        return Ok(false);
    }
    tx.insert(&Row::new(
        Table::ArtifactRefs,
        vec![
            Value::text(artifact_id),
            Value::text(holder),
            Value::text(kind),
        ],
    )?)?;
    tx.add(Table::Artifacts, &[Value::text(artifact_id)], "refcount", 1)?;
    Ok(true)
}

/// Drops a reference; answers the artifact's refcount after, or `None` with no such reference.
pub fn drop_ref(tx: &mut dyn Tx, artifact_id: &str, holder: &str) -> Result<Option<i64>> {
    let key = [Value::text(artifact_id), Value::text(holder)];
    if !tx.delete(Table::ArtifactRefs, &key)? {
        return Ok(None);
    }
    tx.add(
        Table::Artifacts,
        &[Value::text(artifact_id)],
        "refcount",
        -1,
    )
}

/// Releases an artifact nothing references any more: it goes `deleting` and reaches no durable
/// object from then on. The record stays, so a late copy of a commit finds it.
pub fn release_if_unreferenced(tx: &mut dyn Tx, artifact_id: &str) -> Result<bool> {
    let Some(mut artifact) = load(tx, artifact_id, Lock::Update, false)? else {
        return Ok(false);
    };
    if artifact.record.refcount > 0 {
        return Ok(false);
    }
    if !matches!(
        artifact.state.as_str(),
        "ready" | "sealed" | "staging" | HELD
    ) {
        return Ok(false);
    }
    let now = tx.now_ms()?;
    artifact.state = "deleting".to_owned();
    artifact.record.deleted_at = Some(now);
    save(tx, &mut artifact, false)?;
    if let Some(parent) = artifact.record.parent_id.clone() {
        let holder = format!("artifact:{artifact_id}");
        drop_ref(tx, &parent, &holder)?;
    }
    Ok(true)
}

/// Whether `reader` may read an artifact: a published one is readable by every tenant of the
/// cell, the owner always, and otherwise only a grantee.
pub fn readable_by(record: &InternalArtifactRecord, grants: &[String], reader: &str) -> bool {
    record.artifact_id.starts_with("art1-pub-")
        || record.tenant_id == reader
        || grants.iter().any(|g| g == reader)
}

fn check_id(artifact_id: &str, tenant_id: &str) -> Result<ArtifactId> {
    let id = match ArtifactId::parse(artifact_id) {
        Ok(id) => id,
        Err(e) => {
            return refuse(
                Refusal::InvalidRequest,
                format!("artifact ID {artifact_id:?} does not parse: {e}"),
            );
        }
    };
    if id.tenant().to_string() != tenant_id {
        return refuse(
            Refusal::InvalidRequest,
            format!("artifact {artifact_id} is not owned by tenant {tenant_id}"),
        );
    }
    Ok(id)
}

/// A new staging record.
fn staging_record(request: &ArtifactStageRequest, now: i64) -> InternalArtifactRecord {
    InternalArtifactRecord {
        artifact_id: request.artifact_id.clone(),
        tenant_id: request.tenant_id.clone(),
        created_by: request.created_by.clone(),
        kind: request.kind,
        state: ArtifactState::Staging,
        manifest: None,
        manifest_digest: None,
        compatibility_fingerprint: None,
        cpu_template: None,
        restore_format: None,
        agent_wire: None,
        memory_base: None,
        boot_fingerprint: None,
        vcpus: None,
        mem_mib: None,
        disk_mib: None,
        parent_id: request.parent_id.clone(),
        refcount: 0,
        durable_locations: Vec::new(),
        held: None,
        toolkit: request.toolkit.as_ref().map(|t| StoreToolkitBody {
            description: t.description.clone(),
            owner: t.owner.clone(),
            pushed: t.pushed,
            digest: None,
            size_bytes: None,
            origin: None,
            error: None,
        }),
        memory_chain: None,
        rootfs_chain: None,
        object_digests: Vec::new(),
        grants: Vec::new(),
        operation_id: Some(request.operation_id),
        origin: None,
        recovery: None,
        ready_revision: None,
        deleted_at: None,
        purges: Vec::new(),
        created_at: now,
        updated_at: now,
    }
}

/// Stages one operation-scoped artifact, or answers the one this operation already staged.
pub fn stage(tx: &mut dyn Tx, request: &ArtifactStageRequest) -> Result<InternalArtifactRecord> {
    check_id(&request.artifact_id, &request.tenant_id)?;
    if (request.kind == ArtifactKind::Toolkit) != request.toolkit.is_some() {
        return refuse(
            Refusal::InvalidRequest,
            "a toolkit artifact, and only one, names its toolkit",
        );
    }
    if let Some(existing) = load(tx, &request.artifact_id, Lock::Update, false)? {
        let r = &existing.record;
        if r.tenant_id == request.tenant_id
            && r.kind == request.kind
            && r.operation_id == Some(request.operation_id)
            && r.parent_id == request.parent_id
        {
            return Ok(existing.record);
        }
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "artifact {} is staged by another request",
                request.artifact_id
            ),
        );
    }
    if let Some(parent) = &request.parent_id {
        let Some(p) = load(tx, parent, Lock::Share, false)? else {
            return refuse(Refusal::NotFound, format!("no parent artifact {parent}"));
        };
        let grants = grants_of(tx, parent)?;
        if !readable_by(&p.record, &grants, &request.tenant_id) || p.state != "ready" {
            return refuse(Refusal::NotFound, format!("no parent artifact {parent}"));
        }
    }
    let toolkit_state = if request.kind == ArtifactKind::Toolkit {
        let live = tx
            .select(
                &Select::from(Table::Artifacts)
                    .when(Cond::Eq("tenant_id", Value::text(&request.tenant_id)))
                    .when(Cond::Eq("kind", Value::text("toolkit")))
                    .lock(Lock::Share),
            )?
            .iter()
            .map(of_row)
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|a| {
                matches!(
                    a.toolkit_state,
                    Some(StoreToolkitState::Building | StoreToolkitState::Ready)
                )
            })
            .count() as i64;
        if live >= TOOLKITS_PER_TENANT {
            return refuse(
                Refusal::QuotaExceeded,
                format!("a tenant holds at most {TOOLKITS_PER_TENANT} toolkits"),
            );
        }
        Some(StoreToolkitState::Building)
    } else {
        None
    };
    let now = tx.now_ms()?;
    let artifact = Artifact {
        record: staging_record(request, now),
        state: "staging".to_owned(),
        toolkit_state,
    };
    insert(tx, &artifact)?;
    add_ref(
        tx,
        &request.artifact_id,
        &operation_holder(&request.operation_id),
        refs::OPERATION,
    )?;
    Ok(load(tx, &request.artifact_id, Lock::None, true)?
        .map(|a| a.record)
        .unwrap_or(artifact.record))
}

/// Moves a staging artifact to sealed under its operation.
pub fn seal(
    tx: &mut dyn Tx,
    artifact_id: &str,
    request: &ArtifactSealRequest,
) -> Result<InternalArtifactRecord> {
    let Some(mut artifact) = load(tx, artifact_id, Lock::Update, false)? else {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    };
    if artifact.record.operation_id != Some(request.operation_id) {
        return refuse(
            Refusal::LifecycleConflict,
            "the seal names another operation than the artifact's",
        );
    }
    let r = &artifact.record;
    let same = r.compatibility_fingerprint.as_deref()
        == Some(request.compatibility_fingerprint.as_str())
        && r.cpu_template.as_deref() == Some(request.cpu_template.as_str())
        && r.restore_format.as_ref() == Some(&request.restore_format)
        && r.agent_wire.as_deref() == Some(request.agent_wire.as_str())
        && r.memory_base == request.memory_base
        && r.boot_fingerprint.as_deref() == Some(request.boot_fingerprint.as_str())
        && r.origin.as_ref() == Some(&request.origin);
    match artifact.state.as_str() {
        "sealed" if same => {
            fill_contents(tx, &mut artifact)?;
            return Ok(artifact.record);
        }
        "staging" => {}
        other => {
            return refuse(
                Refusal::LifecycleConflict,
                format!("artifact {artifact_id} is {other}, not staging"),
            );
        }
    }
    let r = &mut artifact.record;
    r.compatibility_fingerprint = Some(request.compatibility_fingerprint.clone());
    r.cpu_template = Some(request.cpu_template.clone());
    r.restore_format = Some(request.restore_format.clone());
    r.agent_wire = Some(request.agent_wire.clone());
    r.memory_base = request.memory_base.clone();
    r.boot_fingerprint = Some(request.boot_fingerprint.clone());
    r.origin = Some(request.origin.clone());
    artifact.state = "sealed".to_owned();
    save(tx, &mut artifact, false)?;
    fill_contents(tx, &mut artifact)?;
    Ok(artifact.record)
}

/// The content digest of a wire manifest: the SHA-256 of its one canonical encoding.
pub fn manifest_digest(manifest: &ArtifactManifest) -> Result<String> {
    let bad = |e: String| {
        refuse::<String>(
            Refusal::InvalidRequest,
            format!("the manifest is invalid: {e}"),
        )
    };
    if manifest.version != 1 {
        return refuse(Refusal::InvalidRequest, "the manifest's version is not 1");
    }
    let id = match ArtifactId::parse(&manifest.artifact_id) {
        Ok(id) => id,
        Err(e) => return bad(e.to_string()),
    };
    if id.tenant().to_string() != manifest.tenant_id {
        return bad("the tenant is not the artifact's".to_owned());
    }
    let parent = match &manifest.parent {
        Some(p) => match ContentDigest::parse(&format!("sha256:{p}")) {
            Ok(d) => Some(d),
            Err(e) => return bad(e.to_string()),
        },
        None => None,
    };
    let mut blobs = Vec::with_capacity(manifest.blobs.len());
    for blob in &manifest.blobs {
        let digest = match ObjectDigest::parse(&format!("sha256:{}", blob.digest)) {
            Ok(d) => d,
            Err(e) => return bad(e.to_string()),
        };
        blobs.push(Blob {
            name: blob.name.clone(),
            digest,
            size: blob.size,
            media_type: blob.media_type.clone(),
        });
    }
    let kind = match manifest.kind {
        ArtifactKind::Rootfs => FormatKind::Rootfs,
        ArtifactKind::Snapshot => FormatKind::Snapshot,
        ArtifactKind::Toolkit => FormatKind::Toolkit,
    };
    match (Manifest {
        artifact_id: id,
        kind,
        parent,
        blobs,
    })
    .freeze()
    {
        Ok(frozen) => Ok(frozen.digest().to_string()),
        Err(e) => bad(e.to_string()),
    }
}

/// Checks a manifest against its digest and its record: it must re-encode to the digest, name the
/// record's artifact, tenant and kind.
pub fn check_manifest(
    manifest: &ArtifactManifest,
    digest: &str,
    artifact_id: &str,
    tenant_id: &str,
    kind: ArtifactKind,
) -> Result<()> {
    if manifest.artifact_id != artifact_id
        || manifest.tenant_id != tenant_id
        || manifest.kind != kind
    {
        return refuse(
            Refusal::InvalidRequest,
            "the manifest names another artifact, tenant or kind",
        );
    }
    let actual = manifest_digest(manifest)?;
    if actual != digest {
        return refuse(
            Refusal::InvalidRequest,
            format!("the manifest's digest is {actual}, not {digest}"),
        );
    }
    Ok(())
}

/// Refuses a closure that names a blob belonging only to artifacts `tenant` may not read, so a
/// tenant cannot claim another tenant's object by naming its digest.
pub fn check_blobs(tx: &mut dyn Tx, manifest: &ArtifactManifest, tenant: &str) -> Result<()> {
    let digests: Vec<Value> = manifest
        .blobs
        .iter()
        .map(|b| Value::text(&b.digest))
        .collect();
    if digests.is_empty() {
        return Ok(());
    }
    let rows = tx.select(&Select::from(Table::ArtifactBlobs).when(Cond::In("digest", digests)))?;
    let mut owners: ahash::AHashMap<String, Vec<String>> = ahash::AHashMap::new();
    for row in &rows {
        owners
            .entry(row.text("digest")?.to_owned())
            .or_default()
            .push(row.text("artifact_id")?.to_owned());
    }
    for (digest, artifact_ids) in owners {
        let mut any_readable = false;
        for id in &artifact_ids {
            if id.starts_with("art1-pub-") {
                any_readable = true;
                break;
            }
            if let Some(a) = load(tx, id, Lock::None, false)? {
                let grants = grants_of(tx, id)?;
                if readable_by(&a.record, &grants, tenant) {
                    any_readable = true;
                    break;
                }
            }
        }
        if !any_readable {
            return refuse(
                Refusal::Forbidden,
                format!("blob {digest} belongs only to artifacts the tenant may not read"),
            );
        }
    }
    Ok(())
}

/// Records the blobs a ready closure names, and indexes the origin objects and roots it reaches
/// (object names and `roots/...` keys never collide with a blob's bare digest).
pub fn record_blobs(tx: &mut dyn Tx, artifact_id: &str, manifest: &ArtifactManifest) -> Result<()> {
    for blob in &manifest.blobs {
        index_reach(tx, artifact_id, &blob.digest)?;
    }
    Ok(())
}

/// Indexes one name an artifact reaches.
pub fn index_reach(tx: &mut dyn Tx, artifact_id: &str, name: &str) -> Result<()> {
    let key = [Value::text(name), Value::text(artifact_id)];
    if tx.get(Table::ArtifactBlobs, &key, Lock::None)?.is_none() {
        tx.insert(&Row::new(Table::ArtifactBlobs, key.to_vec())?)?;
    }
    Ok(())
}

/// Indexes the origin objects and the publication roots a ready record reaches.
pub fn index_objects(
    tx: &mut dyn Tx,
    artifact_id: &str,
    objects: &[String],
    locations: &[String],
    held_root: Option<&str>,
) -> Result<()> {
    for object in objects {
        index_reach(tx, artifact_id, object)?;
    }
    for location in locations {
        if let Some(i) = location.find("roots/sha256:") {
            let root = &location[i..];
            let end = root
                .char_indices()
                .skip("roots/sha256:".len())
                .find(|(_, c)| !c.is_ascii_hexdigit())
                .map_or(root.len(), |(i, _)| i);
            index_reach(tx, artifact_id, &root[..end])?;
        }
    }
    if let Some(root) = held_root {
        index_reach(tx, artifact_id, &format!("roots/{root}"))?;
    }
    Ok(())
}

/// Moves a sealed artifact to ready, once the durable origin holds every object.
pub fn ready(
    tx: &mut dyn Tx,
    artifact_id: &str,
    request: &ArtifactReadyRequest,
) -> Result<InternalArtifactRecord> {
    // The parent first, then the artifact.
    let peek = load(tx, artifact_id, Lock::None, false)?;
    let Some(peek) = peek else {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    };
    if let Some(parent) = &peek.record.parent_id {
        tx.get(Table::Artifacts, &[Value::text(parent)], Lock::Update)?;
    }
    let Some(mut artifact) = load(tx, artifact_id, Lock::Update, false)? else {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    };
    if artifact.record.operation_id != Some(request.operation_id) {
        return refuse(
            Refusal::LifecycleConflict,
            "the ready transition names another operation than the artifact's",
        );
    }
    match artifact.state.as_str() {
        "ready"
            if artifact.record.manifest_digest.as_deref()
                == Some(request.manifest_digest.as_str()) =>
        {
            fill_contents(tx, &mut artifact)?;
            return Ok(artifact.record);
        }
        "sealed" => {}
        other => {
            return refuse(
                Refusal::LifecycleConflict,
                format!("artifact {artifact_id} is {other}, not sealed"),
            );
        }
    }
    let tenant = artifact.record.tenant_id.clone();
    check_manifest(
        &request.manifest,
        &request.manifest_digest,
        artifact_id,
        &tenant,
        artifact.record.kind,
    )?;
    check_blobs(tx, &request.manifest, &tenant)?;
    let stamp = tx.stamp()?;
    let r = &mut artifact.record;
    r.manifest = Some(request.manifest.clone());
    r.manifest_digest = Some(request.manifest_digest.clone());
    r.durable_locations = request.durable_locations.clone();
    r.memory_chain = request.memory_chain.clone();
    r.rootfs_chain = request.rootfs_chain.clone();
    r.object_digests = request.object_digests.clone();
    r.vcpus = request.vcpus;
    r.mem_mib = request.mem_mib;
    r.disk_mib = request.disk_mib;
    r.ready_revision = u64::try_from(stamp).ok();
    artifact.state = "ready".to_owned();
    save(tx, &mut artifact, true)?;
    record_blobs(tx, artifact_id, &request.manifest)?;
    index_objects(
        tx,
        artifact_id,
        &request.object_digests,
        &request.durable_locations,
        None,
    )?;
    bind_copies(
        tx,
        artifact_id,
        &request.durable_locations,
        request.copies.as_deref(),
    )?;
    if let Some(parent) = artifact.record.parent_id.clone() {
        add_ref(
            tx,
            &parent,
            &format!("artifact:{artifact_id}"),
            refs::PARENT,
        )?;
    }
    let mut out = load(tx, artifact_id, Lock::None, true)?.map_or(artifact.record, |a| a.record);
    out.ready_revision = u64::try_from(stamp).ok();
    Ok(out)
}

/// Reads one artifact. A reader's read applies the access rule, and a denial answers as absence;
/// a read with no reader is the service's own.
pub fn read(
    tx: &mut dyn Tx,
    artifact_id: &str,
    reader: Option<&str>,
) -> Result<InternalArtifactRecord> {
    let Some(artifact) = load(tx, artifact_id, Lock::None, true)? else {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    };
    // A handoff's checkpoint its peers hold is the tenant's to restore, as a ready one is.
    if let Some(reader) = reader
        && ((artifact.state != "ready" && artifact.state != HELD)
            || !readable_by(&artifact.record, &artifact.record.grants, reader))
    {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    }
    Ok(artifact.record)
}

/// Marks an unreferenced snapshot of `tenant` `deleting`. Any reference but its staging
/// operation's refuses; another tenant's snapshot and an artifact of another kind are absent.
pub fn delete(tx: &mut dyn Tx, artifact_id: &str, tenant: &str) -> Result<InternalArtifactRecord> {
    let Some(mut artifact) = load(tx, artifact_id, Lock::Update, false)? else {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    };
    if artifact.record.tenant_id != tenant
        || artifact.record.kind != agentrun_internal_api::models::ArtifactKind::Snapshot
    {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    }
    if matches!(artifact.state.as_str(), "deleting" | "purging" | "purged") {
        fill_contents(tx, &mut artifact)?;
        return Ok(artifact.record);
    }
    let holders = tx.select(
        &Select::from(Table::ArtifactRefs)
            .when(Cond::Eq("artifact_id", Value::text(artifact_id)))
            .lock(Lock::Share),
    )?;
    for row in &holders {
        if row.text("kind")? != refs::OPERATION {
            return refuse(
                Refusal::LifecycleConflict,
                format!("artifact {artifact_id} is held by {}", row.text("holder")?),
            );
        }
    }
    let now = tx.now_ms()?;
    artifact.state = "deleting".to_owned();
    artifact.record.deleted_at = Some(now);
    save(tx, &mut artifact, false)?;
    if let Some(parent) = artifact.record.parent_id.clone() {
        drop_ref(tx, &parent, &format!("artifact:{artifact_id}"))?;
    }
    fill_contents(tx, &mut artifact)?;
    Ok(artifact.record)
}

/// The ready artifacts a tenant may read: its own and those granted to it.
pub fn query(
    tx: &mut dyn Tx,
    request: &ArtifactQueryRequest,
) -> Result<InternalArtifactListResponse> {
    let mut filter = vec![
        Cond::Eq("tenant_id", Value::text(&request.tenant_id)),
        Cond::Eq("state", Value::text("ready")),
    ];
    if let Some(kind) = request.kind {
        filter.push(Cond::Eq("kind", Value::text(kind_text(kind))));
    }
    let mut select = Select::from(Table::Artifacts).asc("artifact_id");
    select.filter = filter;
    let mut out = Vec::new();
    for row in tx.select(&select)? {
        let mut a = of_row(&row)?;
        a.record.grants = grants_of(tx, &a.record.artifact_id)?;
        out.push(a.record);
    }
    let granted = tx.select(
        &Select::from(Table::ArtifactGrants)
            .when(Cond::Eq("grantee", Value::text(&request.tenant_id)))
            .asc("artifact_id"),
    )?;
    for row in granted {
        let id = row.text("artifact_id")?.to_owned();
        if let Some(mut a) = load(tx, &id, Lock::None, false)? {
            if a.state != "ready" || request.kind.is_some_and(|k| k != a.record.kind) {
                continue;
            }
            a.record.grants = grants_of(tx, &id)?;
            out.push(a.record);
        }
    }
    out.sort_by(|a, b| a.artifact_id.cmp(&b.artifact_id));
    Ok(InternalArtifactListResponse { artifacts: out })
}

/// The recovery checkpoint a node-driven commit records: ready (or held by peers) with its
/// binding, written in the commit's transaction.
#[allow(clippy::too_many_arguments)]
pub fn commit_checkpoint(
    tx: &mut dyn Tx,
    artifact: &agentrun_internal_api::models::ArchiveArtifact,
    tenant_id: &str,
    binding: agentrun_internal_api::models::RecoveryBinding,
    origin: &NodeInstanceKey,
    held: Option<agentrun_internal_api::models::PeerHeld>,
    extra_objects: Vec<String>,
) -> Result<()> {
    check_manifest(
        &artifact.manifest,
        &artifact.manifest_digest,
        &artifact.artifact_id,
        tenant_id,
        ArtifactKind::Snapshot,
    )?;
    check_blobs(tx, &artifact.manifest, tenant_id)?;
    let now = tx.now_ms()?;
    let stamp = tx.stamp()?;
    let mut objects = artifact.object_digests.clone();
    for o in extra_objects {
        if !objects.contains(&o) {
            objects.push(o);
        }
    }
    let state = if held.is_some() { HELD } else { "ready" };
    let held_root = held.as_ref().map(|h| h.root.clone());
    let record = InternalArtifactRecord {
        artifact_id: artifact.artifact_id.clone(),
        tenant_id: tenant_id.to_owned(),
        created_by: format!("node:{}", origin.node_id),
        kind: ArtifactKind::Snapshot,
        state: ArtifactState::Ready,
        manifest: Some(artifact.manifest.clone()),
        manifest_digest: Some(artifact.manifest_digest.clone()),
        compatibility_fingerprint: Some(artifact.compatibility_fingerprint.clone()),
        cpu_template: Some(artifact.cpu_template.clone()),
        restore_format: Some(artifact.restore_format.clone()),
        agent_wire: Some(artifact.agent_wire.clone()),
        memory_base: artifact.memory_base.clone(),
        boot_fingerprint: Some(artifact.boot_fingerprint.clone()),
        vcpus: Some(artifact.vcpus),
        mem_mib: Some(artifact.mem_mib),
        disk_mib: Some(artifact.disk_mib),
        parent_id: None,
        refcount: 0,
        durable_locations: artifact.durable_locations.clone(),
        held,
        toolkit: None,
        memory_chain: artifact.memory_chain.clone(),
        rootfs_chain: artifact.rootfs_chain.clone(),
        object_digests: objects,
        grants: Vec::new(),
        operation_id: Some(artifact.pause_operation_id),
        origin: Some(origin.clone()),
        recovery: Some(binding),
        ready_revision: u64::try_from(stamp).ok(),
        deleted_at: None,
        purges: Vec::new(),
        created_at: now,
        updated_at: now,
    };
    insert(
        tx,
        &Artifact {
            record,
            state: state.to_owned(),
            toolkit_state: None,
        },
    )?;
    record_blobs(tx, &artifact.artifact_id, &artifact.manifest)?;
    let objects = objects_of(tx, &artifact.artifact_id)?;
    index_objects(
        tx,
        &artifact.artifact_id,
        &objects,
        &artifact.durable_locations,
        held_root.as_deref(),
    )?;
    bind_copies(
        tx,
        &artifact.artifact_id,
        &artifact.durable_locations,
        artifact.copies.as_deref(),
    )
}

/// The origin a durable location `origin://<origin>/<key>` names.
fn origin_of(location: &str) -> Option<&str> {
    location
        .strip_prefix("origin://")?
        .split_once('/')
        .map(|(origin, _)| origin)
}

/// Binds a transition's copies on the origin its first durable location names; a transition
/// that names copies but no location is refused.
fn bind_copies(
    tx: &mut dyn Tx,
    artifact_id: &str,
    locations: &[String],
    copies: Option<&[agentrun_internal_api::models::ObjectCopyRef]>,
) -> Result<()> {
    let Some(copies) = copies.filter(|c| !c.is_empty()) else {
        return Ok(());
    };
    let Some(origin) = locations.first().and_then(|l| origin_of(l)) else {
        return refuse(
            Refusal::InvalidRequest,
            "a transition that binds copies names no durable location",
        );
    };
    super::copies::bind(tx, origin, copies, artifact_id)
}

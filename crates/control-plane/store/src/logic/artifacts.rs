//! Artifacts: staging, seal, ready, release, reads under the access rule, references, and the
//! release of a recovery checkpoint an anchor lets go.
//!
//! State moves forward: `staging` → `sealed` → `ready` (or `held`), then `deleting` → `purging` →
//! `purged`; the one step back is `purging` → `deleting`. A record no origin holds anything of
//! goes `purged` at its release. `refcount` moves in place, never from a read record.
//!
//! A ready record names every object its restore reads, or it does not become ready: the
//! collector takes for garbage what no record names.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use agentrun_artifact_format::{ArtifactKind as FormatKind, Blob, Manifest};
use agentrun_domain::TOOLKIT_IMAGE_MAX_BYTES;
use agentrun_identity::{ArtifactId, ContentDigest, CopyId, ObjectDigest};
use agentrun_internal_api::models::{
    ArtifactKind, ArtifactManifest, ArtifactQueryRequest, ArtifactReadyRequest,
    ArtifactSealRequest, ArtifactStageRequest, ArtifactState, InternalArtifactListResponse,
    InternalArtifactRecord, MemoryChainRef, NodeInstanceKey, ObjectCopyRef, RootfsChainRef,
    StoreToolkitBody, StoreToolkitState,
};
use serde::{Deserialize, Serialize};

use super::{Pushed, copies, from_json, operations, templates, to_json, toolkits};
use crate::backend::{Cond, Lock, Of, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, StaleCopiesSnafu, refuse, tell};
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
    /// The origin whose collection purges a released record.
    pub releasing_origin: Option<String>,
    /// When the record was purged.
    pub purged_at: Option<i64>,
}

impl Artifact {
    /// A record as a transition writes it first.
    pub fn new(
        record: InternalArtifactRecord,
        state: &str,
        toolkit_state: Option<StoreToolkitState>,
    ) -> Self {
        Artifact {
            record,
            state: state.to_owned(),
            toolkit_state,
            releasing_origin: None,
            purged_at: None,
        }
    }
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
        ArtifactKind::DiskVersion => "disk_version",
    }
}

/// The artifact a row holds, without its manifest, objects and grants.
pub fn of_row(row: &Row) -> Result<Artifact> {
    let body: Body = from_json("artifact", row.text("body")?)?;
    let mut record = body.record;
    let state = row.text("state")?.to_owned();
    record.state = wire_state(&state)?;
    record.refcount = row.count("refcount")?;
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
        releasing_origin: row.opt_text("releasing_origin")?.map(str::to_owned),
        purged_at: row.opt_int("purged_at")?,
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
            Value::opt_text(artifact.releasing_origin.clone()),
            Value::opt_int(artifact.purged_at),
            Value::from(r.recovery.is_some()),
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

/// The records of these artifacts, by ID, without their manifests and objects.
pub fn records(
    tx: &mut dyn Tx,
    ids: Vec<Value>,
) -> Result<HashMap<String, InternalArtifactRecord>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    tx.select(&Select::from(Table::Artifacts).when(Cond::In("artifact_id", ids)))?
        .iter()
        .map(|row| {
            let record = of_row(row)?.record;
            Ok((record.artifact_id.clone(), record))
        })
        .collect()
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
    if artifact.record.kind == ArtifactKind::Toolkit {
        toolkits::changed(tx)?;
    }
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
    if artifact.record.kind == ArtifactKind::Toolkit {
        toolkits::changed(tx)?;
    }
    artifact.record.updated_at = tx.now_ms()?;
    artifact.record.state = wire_state(&artifact.state)?;
    // The refcount column moves only in place: keep what the row holds now.
    let id = [Value::text(&artifact.record.artifact_id)];
    if let Some(row) = tx.get(Table::Artifacts, &id, Lock::None)? {
        artifact.record.refcount = row.count("refcount")?;
    }
    tx.update(&row_of(artifact)?)?;
    if contents {
        write_contents(tx, artifact, false)?;
    }
    Ok(())
}

/// Adds a reference; answers whether it was new.
///
/// The operation that made it is written like a holder and counts for none: it holds nothing back
/// from a release.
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
    if kind != refs::OPERATION {
        tx.add(Table::Artifacts, &[Value::text(artifact_id)], "refcount", 1)?;
    }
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

/// Releases a record: it goes `deleting`, and still reaches its objects for the release grace; a
/// condemnation of its origin purges it. One no origin holds anything of is `purged` at once. The
/// record stays, so a late copy of a commit finds it.
pub fn release(tx: &mut dyn Tx, artifact: &mut Artifact) -> Result<()> {
    let now = tx.now_ms()?;
    let id = artifact.record.artifact_id.clone();
    if artifact.record.kind == ArtifactKind::Snapshot && artifact.state == "ready" {
        templates::forget_startup(tx, &id)?;
    }
    artifact.record.deleted_at = Some(now);
    artifact.releasing_origin = artifact
        .record
        .durable_locations
        .first()
        .and_then(|l| origin_and_key(l))
        .map(|(origin, _)| origin.to_owned());
    if artifact.releasing_origin.is_some() {
        artifact.state = "deleting".to_owned();
    } else {
        artifact.state = "purged".to_owned();
        artifact.purged_at = Some(now);
        tx.delete_where(
            Table::ArtifactBlobs,
            &[Cond::Eq("artifact_id", Value::text(&id))],
        )?;
    }
    save(tx, artifact, false)?;
    if let Some(parent) = artifact.record.parent_id.clone() {
        drop_ref(tx, &parent, &format!("artifact:{id}"))?;
    }
    Ok(())
}

/// Purges the records `ids` a condemnation of `origin` held: they reach nothing from now on.
pub fn purge(tx: &mut dyn Tx, origin: &str, ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let now = tx.now_ms()?;
    let ids: Vec<Value> = ids.iter().map(Value::text).collect();
    let held = [
        Cond::In("artifact_id", ids),
        Cond::Eq("state", Value::text("purging")),
        Cond::Eq("releasing_origin", Value::text(origin)),
    ];
    let mut select = Select::from(Table::Artifacts)
        .asc("artifact_id")
        .lock(Lock::Update);
    select.filter = held.to_vec();
    let purged = tx.pluck(&select, "artifact_id")?;
    tx.delete_where(Table::ArtifactBlobs, &[Cond::In("artifact_id", purged)])?;
    tx.update_where(
        Table::Artifacts,
        &held,
        &[
            ("state", Value::text("purged")),
            ("purged_at", Value::Int(now)),
            ("updated_at", Value::Int(now)),
        ],
    )
    .map(drop)
}

/// Settles what `operation` staged, when it fails: a toolkit's build fails with it, and any other
/// record it did not finish is released, for nobody goes on with it. So is a checkpoint `for_starts`
/// that is ready and that no version starts from: it is no snapshot that its owner asked for.
pub fn abandon(
    tx: &mut dyn Tx,
    artifact_id: &str,
    operation: &agentrun_identity::Uuid,
    for_starts: bool,
    why: &str,
) -> Result<()> {
    let Some(mut artifact) = load(tx, artifact_id, Lock::Update, false)? else {
        return Ok(());
    };
    let unfinished = match artifact.state.as_str() {
        "staging" | "sealed" => true,
        // Whoever has a version start from it holds the record until that is written.
        "ready" if for_starts && artifact.record.refcount == 0 => {
            !templates::starts_one(tx, artifact_id)?
        }
        _ => false,
    };
    if artifact.record.operation_id != Some(*operation) || !unfinished {
        return Ok(());
    }
    if artifact.toolkit_state == Some(StoreToolkitState::Building) {
        return toolkits::settle_failed(tx, &mut artifact, why);
    }
    if artifact.record.kind == ArtifactKind::Toolkit {
        return Ok(());
    }
    release(tx, &mut artifact)
}

/// Lets go of a startup checkpoint that a newer one of its version and class replaced. One that a
/// preparation or a publication made has no other use; one its owner made as a snapshot, or whose
/// operation nobody remembers, stays the owner's.
pub fn release_replaced(tx: &mut dyn Tx, artifact_id: &str) -> Result<()> {
    let Some(artifact) = load(tx, artifact_id, Lock::None, false)? else {
        return Ok(());
    };
    let Some(operation) = artifact.record.operation_id else {
        return Ok(());
    };
    let made_for_it = operations::load(tx, &operation, Lock::None)?
        .is_some_and(|made| operations::makes_startup(made.view.kind));
    if made_for_it {
        release_if_unreferenced(tx, artifact_id)?;
    }
    Ok(())
}

/// Releases an artifact nothing references any more.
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
    release(tx, &mut artifact)?;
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
        created_at: now,
        updated_at: now,
    }
}

/// Stages one operation-scoped artifact, or answers the one this operation already staged. A
/// toolkit that every node is to hold has room in the budgets `pushed`, or is refused.
pub fn stage(
    tx: &mut dyn Tx,
    request: &ArtifactStageRequest,
    pushed: Pushed,
) -> Result<InternalArtifactRecord> {
    check_id(&request.artifact_id, &request.tenant_id)?;
    if request.kind == ArtifactKind::DiskVersion {
        return refuse(
            Refusal::InvalidRequest,
            "a disk version is recorded by its commit and staged by nothing",
        );
    }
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
    let published = request.artifact_id.starts_with("art1-pub-");
    templates::sharing_allows(tx, &request.tenant_id, published, &[])?;
    if let Some(parent) = &request.parent_id {
        let Some(p) = load(tx, parent, Lock::Share, false)? else {
            return tell(Refusal::NotFound, format!("no parent artifact {parent}"));
        };
        let grants = grants_of(tx, parent)?;
        if !readable_by(&p.record, &grants, &request.tenant_id) || p.state != "ready" {
            return tell(Refusal::NotFound, format!("no parent artifact {parent}"));
        }
    }
    let toolkit_state = if request.kind == ArtifactKind::Toolkit {
        // Behind the row every write of a toolkit takes: of two stages at once, the second counts
        // the first.
        toolkits::changed(tx)?;
        let live = tx
            .select(
                &Select::from(Table::Artifacts)
                    .when(Cond::Eq("tenant_id", Value::text(&request.tenant_id)))
                    .when(Cond::Eq("kind", Value::text("toolkit")))
                    .when(Cond::In("state", toolkits::listed_states())),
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
        if request.toolkit.as_ref().is_some_and(|t| t.pushed) {
            let largest = TOOLKIT_IMAGE_MAX_BYTES;
            toolkits::check_room_to_push(tx, &request.tenant_id, None, largest, pushed)?;
        }
        Some(StoreToolkitState::Building)
    } else {
        None
    };
    let now = tx.now_ms()?;
    let artifact = Artifact::new(staging_record(request, now), "staging", toolkit_state);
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
        ArtifactKind::DiskVersion => {
            return bad("a disk version has a document and no manifest".to_owned());
        }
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

/// Refuses a manifest that names a parent other than its record's: no reference would hold it.
fn check_parent(
    manifest: &ArtifactManifest,
    parent: Option<&InternalArtifactRecord>,
) -> Result<()> {
    let Some(named) = &manifest.parent else {
        return Ok(());
    };
    let held = parent.and_then(|parent| parent.manifest_digest.as_deref());
    if held == Some(blob_name(named).as_str()) {
        return Ok(());
    }
    refuse(
        Refusal::InvalidRequest,
        "the manifest names a parent that its artifact does not hold",
    )
}

/// The name a manifest's blob has at an origin.
fn blob_name(digest: &str) -> String {
    format!("sha256:{digest}")
}

/// The origin and the key a durable location `origin://<origin>/<key>` names.
pub fn origin_and_key(location: &str) -> Option<(&str, &str)> {
    location
        .strip_prefix("origin://")?
        .split_once('/')
        .filter(|(origin, key)| !origin.is_empty() && !key.is_empty())
}

/// The rows whose `column` names a published artifact: the IDs between the prefix and the text
/// after it.
pub fn published(column: &'static str) -> Vec<Cond> {
    vec![
        Cond::Ge(column, Value::text("art1-pub-")),
        Cond::Lt(column, Value::text("art1-pub.")),
    ]
}

/// The rows whose `column` names an artifact granted to `reader`.
pub fn granted(column: &'static str, reader: &str) -> Cond {
    Cond::Within(
        column,
        Of {
            table: Table::ArtifactGrants,
            column: "artifact_id",
            filter: vec![Cond::Eq("grantee", Value::text(reader))],
        },
    )
}

/// The rows whose `column` names a private artifact of `tenant`: an artifact ID says its owner.
fn owned(column: &'static str, tenant: &str) -> Vec<Cond> {
    vec![
        Cond::Ge(column, Value::text(format!("art1-{tenant}-"))),
        Cond::Lt(column, Value::text(format!("art1-{tenant}."))),
    ]
}

/// Those of these names that belong only to artifacts `tenant` may not read, so that a
/// tenant cannot claim another tenant's object by naming it. A name nobody holds is anyone's.
/// One statement, which costs the same however many artifacts hold the names.
pub fn unreadable(
    tx: &mut dyn Tx,
    names: &BTreeSet<String>,
    tenant: &str,
) -> Result<BTreeSet<String>> {
    let names: Vec<Value> = names.iter().map(Value::text).collect();
    let readable = [
        published("artifact_id"),
        owned("artifact_id", tenant),
        vec![granted("artifact_id", tenant)],
    ];
    let found = tx.held_without(Table::ArtifactBlobs, "digest", &names, &readable)?;
    Ok(found
        .into_iter()
        .filter_map(|name| match name {
            Value::Text(name) => Some(name),
            _ => None,
        })
        .collect())
}

/// What the store knows of a closure's names before the commit that lays it down takes a lock.
#[derive(Debug)]
pub struct NamesAsked {
    unreadable: BTreeSet<String>,
    /// Whether they are names of copies, which the caller may store again.
    copies: bool,
}

/// Asks which of a closure's objects belong only to artifacts `tenant` may not read. A copy that
/// the commit's own publication stored proves that its node held the bytes; every other name is
/// one the commit only refers to. A commit asks before its first lock, and refuses by the answer
/// only once it knows that it is no repeat of one that is done. A checkpoint that only peers hold
/// names no copy, and is asked by its manifest.
pub fn ask_names(
    tx: &mut dyn Tx,
    manifest: &ArtifactManifest,
    copies: Option<&[ObjectCopyRef]>,
    tenant: &str,
) -> Result<NamesAsked> {
    if let Some(copies) = copies.filter(|copies| !copies.is_empty()) {
        return ask_copies(tx, copies, tenant);
    }
    let blobs = manifest.blobs.iter();
    let names = blobs.map(|b| blob_name(&b.digest)).collect();
    Ok(NamesAsked {
        unreadable: unreadable(tx, &names, tenant)?,
        copies: false,
    })
}

/// [`ask_names`] of a closure that names a copy of each of its objects.
pub fn ask_copies(tx: &mut dyn Tx, copies: &[ObjectCopyRef], tenant: &str) -> Result<NamesAsked> {
    let reused = copies.iter().filter(|c| c.new != Some(true));
    let names = reused.map(|c| c.name.clone()).collect();
    Ok(NamesAsked {
        unreadable: unreadable(tx, &names, tenant)?,
        copies: true,
    })
}

impl NamesAsked {
    /// Refuses a closure that names an object of another tenant alone. A copy that it reuses is
    /// told as one that is taken: its node stores one of its own, which proves that it holds the
    /// bytes, and nobody learns who else does.
    pub(super) fn check(self) -> Result<()> {
        let Some(name) = self.unreadable.first() else {
            return Ok(());
        };
        if self.copies {
            let objects: Vec<String> = self.unreadable.into_iter().collect();
            return StaleCopiesSnafu { objects }.fail();
        }
        tell(
            Refusal::Forbidden,
            format!("the tenant may not name the object {name}"),
        )
    }
}

/// Indexes the names an artifact reaches: its objects', and `roots/sha256:<hex>` for a root.
pub fn index_reach(
    tx: &mut dyn Tx,
    artifact_id: &str,
    names: impl IntoIterator<Item = String>,
) -> Result<()> {
    let names: BTreeSet<String> = names.into_iter().collect();
    let rows = names
        .into_iter()
        .map(|name| {
            Row::new(
                Table::ArtifactBlobs,
                vec![Value::text(name), Value::text(artifact_id)],
            )
        })
        .collect::<Result<Vec<_>>>()?;
    tx.insert_all(Table::ArtifactBlobs, &rows).map(drop)
}

/// What a commit says its publication stored at an origin.
struct Stored<'a> {
    manifest: &'a ArtifactManifest,
    memory_chain: Option<&'a MemoryChainRef>,
    rootfs_chain: Option<&'a RootfsChainRef>,
    locations: &'a [String],
    objects: &'a [String],
    object_count: u64,
    copies: Option<&'a [ObjectCopyRef]>,
}

/// The one copy of a root a durable location names.
struct RootAt<'a> {
    origin: &'a str,
    root: &'a str,
    copy: &'a str,
}

impl<'a> Stored<'a> {
    fn root(&self) -> Option<RootAt<'a>> {
        let [location] = self.locations else {
            return None;
        };
        let (origin, key) = origin_and_key(location)?;
        let (root, copy) = key.rsplit_once('.')?;
        ObjectDigest::parse(root.strip_prefix("roots/")?).ok()?;
        CopyId::parse(copy).ok()?;
        Some(RootAt { origin, root, copy })
    }

    /// Checks that the list is complete, as far as the store can tell: it holds as many objects
    /// as the publication encoded, every blob of the manifest and the document of every chain,
    /// each with its copy.
    fn check(&self) -> Result<RootAt<'a>> {
        let names: BTreeSet<&str> = self.objects.iter().map(String::as_str).collect();
        let bad = |what: String| refuse::<()>(Refusal::InvalidRequest, what);
        if names.is_empty() {
            bad("the commit names no object".to_owned())?;
        }
        if names.len() as u64 != self.object_count {
            bad(format!(
                "the commit names {} objects, and its publication encoded {}",
                names.len(),
                self.object_count
            ))?;
        }
        for blob in &self.manifest.blobs {
            if !names.contains(blob_name(&blob.digest).as_str()) {
                bad(format!(
                    "the commit's objects leave out the manifest's blob {:?}",
                    blob.name
                ))?;
            }
        }
        for (what, document) in [
            ("memory", self.memory_chain.map(|c| &c.document_digest)),
            ("rootfs", self.rootfs_chain.map(|c| &c.document_digest)),
        ] {
            if let Some(document) = document
                && !names.contains(document.as_str())
            {
                bad(format!(
                    "the commit's objects leave out the document of its {what} chain"
                ))?;
            }
        }
        check_copies(&names, self.copies)?;
        match self.root() {
            Some(root) => Ok(root),
            None => refuse(
                Refusal::InvalidRequest,
                "the commit names no single copy of a root as its durable location",
            ),
        }
    }

    /// Checks what the commit names, binds each copy with the root's, and indexes what the
    /// record reaches.
    fn bind(&self, tx: &mut dyn Tx, artifact_id: &str) -> Result<()> {
        let at = self.check()?;
        copies::bind(
            tx,
            at.origin,
            self.copies.unwrap_or_default(),
            Some((at.root, at.copy)),
            artifact_id,
        )?;
        let names = self.objects.iter().cloned();
        index_reach(tx, artifact_id, names.chain([at.root.to_owned()]))
    }
}

/// Refuses copies that are not exactly those of `names`.
pub fn check_copies(names: &BTreeSet<&str>, copies: Option<&[ObjectCopyRef]>) -> Result<()> {
    let copied: BTreeSet<&str> = copies
        .unwrap_or_default()
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    if &copied == names {
        return Ok(());
    }
    let first = copied.symmetric_difference(names).next();
    refuse(
        Refusal::InvalidRequest,
        format!(
            "the copies are not those of the objects named: {}",
            first.copied().unwrap_or_default()
        ),
    )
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
    let names = ask_names(
        tx,
        &request.manifest,
        Some(&request.copies),
        &peek.record.tenant_id,
    )?;
    let parent = match &peek.record.parent_id {
        Some(parent) => load(tx, parent, Lock::Update, false)?,
        None => None,
    };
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
            if let Some(other) = unlike(&artifact.record, request) {
                return refuse(
                    Refusal::LifecycleConflict,
                    format!("artifact {artifact_id} is ready with another {other}"),
                );
            }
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
    check_parent(&request.manifest, parent.as_ref().map(|p| &p.record))?;
    names.check()?;
    if artifact.record.parent_id.is_some() && parent.is_none_or(|p| p.state != "ready") {
        return tell(
            Refusal::LifecycleConflict,
            "the artifact this one was made of is deleted",
        );
    }
    if artifact.record.kind == ArtifactKind::Snapshot
        && [
            request.vcpus.is_some(),
            request.mem_mib.is_some(),
            request.disk_mib.is_some(),
        ] != [true; 3]
    {
        return refuse(
            Refusal::InvalidRequest,
            "a snapshot states the vCPUs, the memory and the disk of its guest",
        );
    }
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
    Stored {
        manifest: &request.manifest,
        memory_chain: request.memory_chain.as_ref(),
        rootfs_chain: request.rootfs_chain.as_ref(),
        locations: &request.durable_locations,
        objects: &request.object_digests,
        object_count: request.object_count,
        copies: Some(&request.copies),
    }
    .bind(tx, artifact_id)?;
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

/// What a repeated ready transition says otherwise than the one that was stored: its answer would
/// tell the caller that its own was.
fn unlike(stored: &InternalArtifactRecord, said: &ArtifactReadyRequest) -> Option<&'static str> {
    let sorted = |names: &[String]| {
        let mut names = names.to_vec();
        names.sort_unstable();
        names
    };
    [
        (stored.memory_chain == said.memory_chain, "memory chain"),
        (stored.rootfs_chain == said.rootfs_chain, "disk chain"),
        (stored.vcpus == said.vcpus, "number of vCPUs"),
        (stored.mem_mib == said.mem_mib, "memory size"),
        (stored.disk_mib == said.disk_mib, "disk size"),
        (
            stored.durable_locations == said.durable_locations,
            "location",
        ),
        (
            sorted(&stored.object_digests) == sorted(&said.object_digests),
            "list of objects",
        ),
    ]
    .into_iter()
    .find_map(|(same, what)| (!same).then_some(what))
}

/// Reads one artifact. A reader's read applies the access rule, and a denial answers as absence;
/// a read with no reader is the service's own. Without `contents` the record leaves out the
/// manifest and the objects, which are most of it.
pub fn read(
    tx: &mut dyn Tx,
    artifact_id: &str,
    reader: Option<&str>,
    contents: bool,
) -> Result<InternalArtifactRecord> {
    let Some(mut artifact) = load(tx, artifact_id, Lock::None, contents)? else {
        return refuse(Refusal::NotFound, format!("no artifact {artifact_id}"));
    };
    if !contents {
        artifact.record.grants = grants_of(tx, artifact_id)?;
    }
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
    templates::lock_names_started_from(tx, artifact_id)?;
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
    if matches!(artifact.state.as_str(), "staging" | "sealed") {
        return tell(
            Refusal::LifecycleConflict,
            "the snapshot is still being made; its operation's end releases it",
        );
    }
    let holders = tx.select(
        &Select::from(Table::ArtifactRefs)
            .when(Cond::Eq("artifact_id", Value::text(artifact_id)))
            .lock(Lock::Share),
    )?;
    for row in &holders {
        if row.text("kind")? != refs::OPERATION {
            let holder = row.text("holder")?;
            tracing::info!(%artifact_id, %holder, "an artifact in use is not deleted");
            return tell(
                Refusal::LifecycleConflict,
                format!("artifact {artifact_id} is in use: what was made of it still needs it"),
            );
        }
    }
    release(tx, &mut artifact)?;
    fill_contents(tx, &mut artifact)?;
    Ok(artifact.record)
}

/// A page of the ready artifacts a tenant may read, its own and those granted to it, in the order
/// of their IDs. The recovery checkpoints of its sandboxes are none of them.
pub fn query(
    tx: &mut dyn Tx,
    request: &ArtifactQueryRequest,
) -> Result<InternalArtifactListResponse> {
    let limit = i64::from(request.limit);
    let mut page = Select::from(Table::Artifacts)
        .when(Cond::Eq("state", Value::text("ready")))
        .when(Cond::Eq("recovery", Value::Int(0)))
        .asc("artifact_id")
        .limit(limit + 1);
    // Disk versions have a list of their own, which knows when one ends.
    page = page.when(match request.kind {
        Some(kind) => Cond::Eq("kind", Value::text(kind_text(kind))),
        None => Cond::Ne("kind", Value::text(kind_text(ArtifactKind::DiskVersion))),
    });
    if let Some(after) = &request.after {
        page = page.when(Cond::Gt("artifact_id", Value::text(after)));
    }
    let own = Cond::Eq("tenant_id", Value::text(&request.tenant_id));
    let mut found: BTreeMap<String, InternalArtifactRecord> = BTreeMap::new();
    for readable in [own, granted("artifact_id", &request.tenant_id)] {
        for row in tx.select(&page.clone().when(readable))? {
            let record = of_row(&row)?.record;
            found.insert(record.artifact_id.clone(), record);
        }
    }
    let full = found.len() as i64 > limit;
    let mut artifacts: Vec<_> = found
        .into_values()
        .take(usize::try_from(limit).unwrap_or(0))
        .collect();
    let ids = artifacts.iter().map(|a| Value::text(&a.artifact_id));
    let grants = tx.select(
        &Select::from(Table::ArtifactGrants)
            .when(Cond::In("artifact_id", ids.collect()))
            .asc("artifact_id")
            .asc("grantee"),
    )?;
    let mut granted_to: HashMap<String, Vec<String>> = HashMap::new();
    for row in &grants {
        let to = granted_to.entry(row.text("artifact_id")?.to_owned());
        to.or_default().push(row.text("grantee")?.to_owned());
    }
    for artifact in &mut artifacts {
        artifact.grants = granted_to.remove(&artifact.artifact_id).unwrap_or_default();
    }
    let next = artifacts.last().filter(|_| full);
    Ok(InternalArtifactListResponse {
        next: next.map(|a| a.artifact_id.clone()),
        artifacts,
    })
}

/// The recovery checkpoint a node-driven commit records: ready (or held by peers) with its
/// binding, written in the commit's transaction.
#[allow(clippy::too_many_arguments)]
pub fn commit_checkpoint(
    tx: &mut dyn Tx,
    artifact: &agentrun_internal_api::models::ArchiveArtifact,
    names: NamesAsked,
    tenant_id: &str,
    binding: agentrun_internal_api::models::RecoveryBinding,
    origin: &NodeInstanceKey,
    held: Option<agentrun_internal_api::models::PeerHeld>,
) -> Result<()> {
    check_manifest(
        &artifact.manifest,
        &artifact.manifest_digest,
        &artifact.artifact_id,
        tenant_id,
        ArtifactKind::Snapshot,
    )?;
    check_parent(&artifact.manifest, None)?;
    names.check()?;
    let now = tx.now_ms()?;
    let stamp = tx.stamp()?;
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
        object_digests: artifact.object_digests.clone(),
        grants: Vec::new(),
        operation_id: Some(artifact.pause_operation_id),
        origin: Some(origin.clone()),
        recovery: Some(binding),
        ready_revision: u64::try_from(stamp).ok(),
        deleted_at: None,
        created_at: now,
        updated_at: now,
    };
    insert(tx, &Artifact::new(record, state, None))?;
    let id = &artifact.artifact_id;
    let Some(root) = held_root else {
        return Stored {
            manifest: &artifact.manifest,
            memory_chain: artifact.memory_chain.as_ref(),
            rootfs_chain: artifact.rootfs_chain.as_ref(),
            locations: &artifact.durable_locations,
            objects: &artifact.object_digests,
            object_count: artifact.object_count,
            copies: artifact.copies.as_deref(),
        }
        .bind(tx, id);
    };
    // Peers hold it, and no origin does: it names the root they serve and no copy.
    if !artifact.object_digests.is_empty()
        || !artifact.durable_locations.is_empty()
        || artifact.copies.as_ref().is_some_and(|c| !c.is_empty())
    {
        return refuse(
            Refusal::InvalidRequest,
            "a checkpoint its peers hold names no object, copy or location of an origin",
        );
    }
    let blobs = artifact.manifest.blobs.iter();
    let names = blobs.map(|b| blob_name(&b.digest));
    index_reach(tx, id, names.chain([format!("roots/{root}")]))
}

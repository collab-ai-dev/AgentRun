//! The records of durable disk versions. A version is durable from the transaction that writes its
//! record and not before; the record then holds its objects at the origin, says when the version
//! ends, and is what a start on another node is given.
//!
//! A record is two rows: an artifact of its own kind, which reaches the version's objects, and the
//! version's row in [`Table::DiskVersions`], which holds its one end time. What the durable
//! versions of a tenant take together is counted by its distinct objects, under one lock.
//!
//! Every write takes its locks in this order: the node, the artifact, the version's row, the
//! tenant's count, the copies. A row that is not there cannot be locked: a release that found no
//! artifact looks for it once more after it holds the version's row, and runs again where a commit
//! came between.
//!
//! The row of a version that ended stays for [`ENDED_RETENTION_MS`]: a commit that was on its way
//! while the version was deleted finds it, and records nothing.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_artifact_format::ObjectName;
use agentrun_domain::VERSION_LABELS_MAX;
use agentrun_identity::{ArtifactId, CopyId, DiskVersionId, Uuid};
use agentrun_internal_api::models::{
    ArtifactKind, ArtifactState, DiskVersion, DiskVersionCommitAnswer, DiskVersionCommitOutcome,
    DiskVersionDurability, DiskVersionExpiryPlace, DiskVersionObject, DiskVersionRecord,
    DiskVersionRecordAlone, DiskVersionRecordAmend, DiskVersionRecordAnswer,
    DiskVersionRecordOutcome, DiskVersionRecordRelease, InternalArtifactRecord, NodeInstanceKey,
    ObjectCopyRef, RootfsChainRef, StoreDiskVersionCommit, TenantPolicy,
};
use serde::{Deserialize, Serialize};

use super::{admitted, artifacts, bears_tag, copies, from_json, sandbox_parts, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{ContendedSnafu, Refusal, Result, invariant, refuse, tell};
use crate::schema::Table;

/// The most GiB of a tenant whose policy names no number.
pub const GIB_MAX: u64 = 1_024;

/// The most durable versions of a tenant whose policy names no number.
pub const VERSIONS_MAX: u64 = 10_000;

/// How long the row of a version that ended is kept.
pub const ENDED_RETENTION_MS: i64 = 30 * 86_400_000;

/// How long a call that changed a record is known, so that a repeat of it changes nothing.
pub const CALLS_RETENTION_MS: i64 = 7 * 86_400_000;

/// The most calls that the row of one version remembers.
const CALLS_MAX: usize = 64;

/// How far ahead of the store's clock a commit may set its own end. A node whose clock is further
/// ahead is told the store's time, as one whose clock is behind.
const COMMIT_HORIZON_MS: i64 = 86_400_000;

const GIB: u64 = 1 << 30;
pub(super) const MIB: u64 = 1 << 20;

pub(super) const DURABLE: &str = "durable";

/// A call that changed the record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    operation_id: Uuid,
    request_digest: String,
    at_ms: i64,
}

/// The row of one version.
#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub(super) version: DiskVersion,
    pub(super) durable: bool,
    pub(super) expires_at: Option<i64>,
    pub(super) ended_at: Option<i64>,
    calls: Vec<Known>,
}

impl Entry {
    /// The row that a report makes of a version. It is never durable: only a commit writes that,
    /// and a version whose record is gone is on its node alone, whatever that node still says.
    pub(super) fn reported(mut version: DiskVersion) -> Self {
        if version.durability == DiskVersionDurability::Durable {
            version.durability = DiskVersionDurability::Local;
        }
        Entry {
            expires_at: version.expires_at_ms.and_then(|at| i64::try_from(at).ok()),
            version,
            durable: false,
            ended_at: None,
            calls: Vec::new(),
        }
    }

    pub(super) fn of_row(row: &Row) -> Result<Self> {
        Ok(Entry {
            version: from_json("disk version", row.text("body")?)?,
            durable: row.text("durability")? == DURABLE,
            expires_at: row.opt_int("expires_at")?,
            ended_at: row.opt_int("ended_at")?,
            calls: from_json("calls of a disk version", row.text("calls")?)?,
        })
    }

    pub(super) fn row(&self) -> Result<Row> {
        let version = &self.version;
        let due = self
            .expires_at
            .filter(|_| self.durable && self.ended_at.is_none());
        let durability = if self.durable {
            DURABLE
        } else {
            match version.durability {
                DiskVersionDurability::Uploading => "uploading",
                DiskVersionDurability::Local | DiskVersionDurability::Durable => "local",
            }
        };
        Row::new(
            Table::DiskVersions,
            vec![
                Value::text(&version.id),
                Value::text(parsed(&version.id)?.tenant().to_string()),
                Value::Int(i64::try_from(version.taken_at_ms).unwrap_or(i64::MAX)),
                Value::text(durability),
                Value::opt_int(self.expires_at),
                Value::opt_int(due),
                Value::opt_int(self.ended_at),
                Value::text(to_json("calls of a disk version", &self.calls)?),
                Value::text(to_json("disk version", version)?),
            ],
        )
    }

    /// The version as a caller is told it.
    pub(super) fn told(&self) -> DiskVersion {
        let mut version = self.version.clone();
        if self.durable {
            version.durability = DiskVersionDurability::Durable;
            version.upload_refused = None;
        }
        version.expires_at_ms = self.expires_at.and_then(|at| u64::try_from(at).ok());
        version
    }

    /// Whether it has ended by `now`. Its end time ends it, whoever releases it later.
    pub(super) fn over(&self, now: i64) -> bool {
        self.ended_at.is_some() || self.expires_at.is_some_and(|at| at <= now)
    }

    /// Whether `operation` changed the record already; the same operation with another request is
    /// refused.
    fn knows(&self, operation: &Uuid, digest: &str) -> Result<bool> {
        match self
            .calls
            .iter()
            .find(|call| call.operation_id == *operation)
        {
            None => Ok(false),
            Some(call) if call.request_digest == digest => Ok(true),
            Some(_) => tell(
                Refusal::IdempotencyConflict,
                "the key was used with another request",
            ),
        }
    }

    fn remember(&mut self, operation: Uuid, digest: &str, now: i64) {
        self.calls
            .retain(|call| call.at_ms > now - CALLS_RETENTION_MS);
        let past = (self.calls.len() + 1).saturating_sub(CALLS_MAX);
        self.calls.drain(..past);
        self.calls.push(Known {
            operation_id: operation,
            request_digest: digest.to_owned(),
            at_ms: now,
        });
    }
}

pub(super) fn parsed(version: &str) -> Result<DiskVersionId> {
    match DiskVersionId::parse(version) {
        Ok(id) => Ok(id),
        Err(e) => refuse(
            Refusal::InvalidRequest,
            format!("disk version ID {version:?} does not parse: {e}"),
        ),
    }
}

/// An end time as a record holds it: in whole seconds, rounded up.
fn whole_seconds(at_ms: u64) -> i64 {
    let at = at_ms.div_ceil(1_000).saturating_mul(1_000);
    i64::try_from(at).unwrap_or(i64::MAX)
}

fn load(tx: &mut dyn Tx, version: &DiskVersionId, lock: Lock) -> Result<Option<Entry>> {
    tx.get(
        Table::DiskVersions,
        &[Value::text(version.to_string())],
        lock,
    )?
    .as_ref()
    .map(Entry::of_row)
    .transpose()
}

// ---- what a tenant's versions take

/// What the durable versions of a tenant take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub versions: i64,
    pub stored_bytes: i64,
}

impl Usage {
    fn of_row(row: &Row) -> Result<Self> {
        Ok(Usage {
            versions: row.int("versions")?,
            stored_bytes: row.int("stored_bytes")?,
        })
    }

    fn row(self, tenant: &str) -> Result<Row> {
        Row::new(
            Table::DiskVersionTenants,
            vec![
                Value::text(tenant),
                Value::Int(self.versions),
                Value::Int(self.stored_bytes),
            ],
        )
    }
}

/// What the durable versions of `tenant` take, as it is now.
pub fn usage(tx: &mut dyn Tx, tenant: &str) -> Result<Usage> {
    let row = tx.get(
        Table::DiskVersionTenants,
        &[Value::text(tenant)],
        Lock::None,
    )?;
    row.as_ref().map_or(Ok(Usage::default()), Usage::of_row)
}

/// The same with the tenant's row locked, made where there is none. The lock is what makes the
/// commits and the releases of one tenant count one after the other.
fn locked_usage(tx: &mut dyn Tx, tenant: &str) -> Result<Usage> {
    let key = [Value::text(tenant)];
    if let Some(row) = tx.get(Table::DiskVersionTenants, &key, Lock::Update)? {
        return Usage::of_row(&row);
    }
    tx.insert_new(&Usage::default().row(tenant)?)?;
    match tx.get(Table::DiskVersionTenants, &key, Lock::Update)? {
        Some(row) => Usage::of_row(&row),
        None => ContendedSnafu {
            reason: "the tenant's count of disk versions",
        }
        .fail(),
    }
}

/// The bounds of a tenant: versions, and bytes. A tenant without a policy may have none.
pub(super) fn bounds(tx: &mut dyn Tx, tenant: &str) -> Result<Usage> {
    let row = tx.get(Table::TenantPolicies, &[Value::text(tenant)], Lock::None)?;
    let Some(row) = row else {
        return Ok(Usage::default());
    };
    let policy: TenantPolicy = from_json("tenant policy", row.text("body")?)?;
    let gib = policy.durable_disk_version_gib_max.unwrap_or(GIB_MAX);
    let versions = policy.durable_disk_version_max.unwrap_or(VERSIONS_MAX);
    Ok(Usage {
        versions: i64::try_from(versions).unwrap_or(i64::MAX),
        stored_bytes: i64::try_from(gib.saturating_mul(GIB)).unwrap_or(i64::MAX),
    })
}

fn objects_of(tenant: &str, origin: &str, names: &[Value]) -> Vec<Cond> {
    vec![
        Cond::Eq("tenant_id", Value::text(tenant)),
        Cond::Eq("origin", Value::text(origin)),
        Cond::In("object_name", names.to_vec()),
    ]
}

/// The bytes of those of these objects that no durable version of the tenant reaches yet, with
/// their rows, and the names of the others.
struct Counted {
    new: Vec<Row>,
    new_bytes: i64,
    known: Vec<Value>,
}

fn counted(
    tx: &mut dyn Tx,
    tenant: &str,
    origin: &str,
    objects: &BTreeMap<&str, u64>,
) -> Result<Counted> {
    let names: Vec<Value> = objects.keys().map(|name| Value::text(*name)).collect();
    let mut select = Select::from(Table::DiskVersionObjects);
    select.filter = objects_of(tenant, origin, &names);
    let known = tx.pluck(&select, "object_name")?;
    let held: BTreeSet<&str> = known
        .iter()
        .filter_map(|name| match name {
            Value::Text(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    let mut new = Vec::new();
    let mut new_bytes = 0_i64;
    for (name, bytes) in objects.iter().filter(|(name, _)| !held.contains(**name)) {
        let bytes = i64::try_from(*bytes).unwrap_or(i64::MAX);
        new_bytes = new_bytes.saturating_add(bytes);
        new.push(Row::new(
            Table::DiskVersionObjects,
            vec![
                Value::text(tenant),
                Value::text(origin),
                Value::text(*name),
                Value::Int(bytes),
                Value::Int(1),
            ],
        )?);
    }
    Ok(Counted {
        new,
        new_bytes,
        known,
    })
}

/// Whether one more version with `new_bytes` of new objects fits the bounds.
fn fits(used: Usage, new_bytes: i64, most: Usage) -> bool {
    used.versions < most.versions
        && used.stored_bytes.saturating_add(new_bytes) <= most.stored_bytes
}

/// Takes one version and its objects off the tenant's count. The tenant's row first: a commit
/// holds it while it waits for the objects.
fn uncount(tx: &mut dyn Tx, tenant: &str, origin: &str, names: &[String]) -> Result<()> {
    let used = locked_usage(tx, tenant)?;
    let names: Vec<Value> = names.iter().map(Value::text).collect();
    let mut last = objects_of(tenant, origin, &names);
    last.push(Cond::Eq("versions", Value::Int(1)));
    let mut select = Select::from(Table::DiskVersionObjects);
    select.filter = last.clone();
    let mut freed = 0_i64;
    for bytes in tx.pluck(&select, "bytes")? {
        if let Value::Int(bytes) = bytes {
            freed = freed.saturating_add(bytes);
        }
    }
    tx.delete_where(Table::DiskVersionObjects, &last)?;
    let shared = objects_of(tenant, origin, &names);
    tx.add_where(Table::DiskVersionObjects, &shared, "versions", -1)?;
    let left = Usage {
        versions: used.versions - 1,
        stored_bytes: used.stored_bytes - freed,
    };
    if left.versions < 0 || left.stored_bytes < 0 {
        // A count that is off keeps no version alive: the check of the store names it.
        tracing::error!(%tenant, ?used, freed, "the count of durable disk versions is off");
    }
    let left = Usage {
        versions: left.versions.max(0),
        stored_bytes: left.stored_bytes.max(0),
    };
    tx.update(&left.row(tenant)?).map(drop)
}

// ---- the commit

/// What a commit names, checked.
struct Asked<'a> {
    id: DiskVersionId,
    tenant: String,
    tag: String,
    objects: BTreeMap<&'a str, u64>,
    copies: Vec<ObjectCopyRef>,
    expires_at: Option<i64>,
}

impl<'a> Asked<'a> {
    fn of(request: &'a StoreDiskVersionCommit) -> Result<Self> {
        let commit = &request.commit;
        let bad = |what: String| refuse::<Self>(Refusal::InvalidRequest, what);
        let id = parsed(&commit.version.id)?;
        let (tenant, tag) = sandbox_parts(&id.sandbox().to_string())?;
        if commit.version.data_disk_bytes.is_none() || commit.version.root_disk_bytes.is_some() {
            return bad("a durable version holds the data disk, and that alone".to_owned());
        }
        let mut objects = BTreeMap::new();
        let mut copies = Vec::with_capacity(commit.objects.len());
        for object in &commit.objects {
            let name = object.name.as_str();
            match ObjectName::parse(name) {
                Ok(ObjectName::Content(_)) => {}
                Ok(ObjectName::Assigned(given)) if given.tenant() == id.tenant() => {}
                Ok(ObjectName::Assigned(_)) => {
                    return bad(format!("{name} is assigned by another tenant"));
                }
                Err(_) => return bad(format!("{name:?} is not an object name")),
            }
            if objects.insert(name, object.bytes).is_some() {
                return bad(format!("the commit names {name} twice"));
            }
            match &object.copy {
                Some(copy) => copies.push(ObjectCopyRef {
                    name: name.to_owned(),
                    copy: copy.clone(),
                    new: object.new,
                }),
                None if commit.sent => {
                    return bad(format!("the commit names no copy of {name}"));
                }
                None => {}
            }
        }
        if !objects.contains_key(commit.document.as_str()) {
            return bad("the commit's objects leave out the version's document".to_owned());
        }
        Ok(Asked {
            id,
            tenant,
            tag,
            objects,
            copies,
            expires_at: commit.version.expires_at_ms.map(whole_seconds),
        })
    }
}

fn answer(outcome: DiskVersionCommitOutcome) -> DiskVersionCommitAnswer {
    DiskVersionCommitAnswer::new(outcome)
}

/// Records one version whose objects are at the origin, or says without a write whether it would
/// be recorded. The same commit again answers what is recorded.
pub fn commit(
    tx: &mut dyn Tx,
    request: &StoreDiskVersionCommit,
) -> Result<DiskVersionCommitAnswer> {
    use DiskVersionCommitOutcome as Outcome;
    let commit = &request.commit;
    let caller = &request.caller;
    let asked = Asked::of(request)?;
    let names = artifacts::ask_copies(tx, &asked.copies, &asked.tenant)?;
    if !admitted(tx, caller)? {
        return Ok(answer(Outcome::Superseded));
    }
    if !bears_tag(tx, &caller.node_id, &asked.tag)? {
        return Ok(answer(Outcome::Foreign));
    }
    let artifact_id = ArtifactId::disk_version(asked.id).to_string();
    if let Some(artifact) = artifacts::load(tx, &artifact_id, Lock::Update, false)? {
        return Ok(match &artifact.record.rootfs_chain {
            Some(chain) if artifact.state == "ready" => DiskVersionCommitAnswer {
                document: Some(chain.document_digest.clone()),
                ..answer(Outcome::Committed)
            },
            _ => answer(Outcome::Deleted),
        });
    }
    let held = load(tx, &asked.id, Lock::Update)?;
    let now = tx.now_ms()?;
    if held.as_ref().is_some_and(|held| held.ended_at.is_some()) {
        return Ok(answer(Outcome::Deleted));
    }
    if asked.expires_at.is_some_and(|at| at <= now) {
        return Ok(answer(Outcome::Expired));
    }
    let not_after = i64::try_from(commit.commit_not_after).unwrap_or(i64::MAX);
    if not_after < now || not_after > now.saturating_add(COMMIT_HORIZON_MS) {
        return Ok(DiskVersionCommitAnswer {
            store_time_ms: u64::try_from(now).ok(),
            ..answer(Outcome::Late)
        });
    }
    let used = if commit.sent {
        locked_usage(tx, &asked.tenant)?
    } else {
        usage(tx, &asked.tenant)?
    };
    let most = bounds(tx, &asked.tenant)?;
    let counted = counted(tx, &asked.tenant, &commit.origin_id, &asked.objects)?;
    if !fits(used, counted.new_bytes, most) {
        return Ok(answer(Outcome::OverQuota));
    }
    if !commit.sent {
        return Ok(answer(Outcome::Fits));
    }
    names.check()?;

    let mut version = commit.version.clone();
    version.durability = DiskVersionDurability::Durable;
    version.upload_refused = None;
    version.expires_at_ms = asked.expires_at.and_then(|at| u64::try_from(at).ok());
    let entry = Entry {
        version,
        durable: true,
        expires_at: asked.expires_at,
        ended_at: None,
        calls: Vec::new(),
    };
    // A row that this transaction has not seen is another's: the insert then runs it again.
    match held {
        Some(_) => drop(tx.update(&entry.row()?)?),
        None => tx.insert(&entry.row()?)?,
    }
    tx.update(
        &Usage {
            versions: used.versions + 1,
            stored_bytes: used.stored_bytes.saturating_add(counted.new_bytes),
        }
        .row(&asked.tenant)?,
    )?;
    if !counted.known.is_empty() {
        let known = objects_of(&asked.tenant, &commit.origin_id, &counted.known);
        tx.add_where(Table::DiskVersionObjects, &known, "versions", 1)?;
    }
    tx.insert_all(Table::DiskVersionObjects, &counted.new)?;
    let record = artifact_of(tx, &asked, request, &artifact_id, now)?;
    artifacts::insert(tx, &artifacts::Artifact::new(record, "ready", None))?;
    copies::bind(tx, &commit.origin_id, &asked.copies, None, &artifact_id)?;
    let reached = asked.objects.keys().map(|name| (*name).to_owned());
    artifacts::index_reach(tx, &artifact_id, reached)?;
    Ok(DiskVersionCommitAnswer {
        document: Some(commit.document.clone()),
        ..answer(Outcome::Committed)
    })
}

/// The artifact of a version: its document is the chain of a disk, and its one location the
/// document's copy.
fn artifact_of(
    tx: &mut dyn Tx,
    asked: &Asked<'_>,
    request: &StoreDiskVersionCommit,
    artifact_id: &str,
    now: i64,
) -> Result<InternalArtifactRecord> {
    let commit = &request.commit;
    let NodeInstanceKey { node_id, .. } = &request.caller;
    let document = asked.copies.iter().find(|c| c.name == commit.document);
    let Some(document) = document else {
        return invariant("disk version", "its document has no copy");
    };
    let stamp = tx.stamp()?;
    Ok(InternalArtifactRecord {
        artifact_id: artifact_id.to_owned(),
        tenant_id: asked.tenant.clone(),
        created_by: format!("node:{node_id}"),
        kind: ArtifactKind::DiskVersion,
        state: ArtifactState::Ready,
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
        disk_mib: commit.version.data_disk_bytes.map(|b| b.div_ceil(MIB)),
        parent_id: None,
        refcount: 0,
        durable_locations: vec![format!(
            "origin://{}/objects/{}.{}",
            commit.origin_id, document.name, document.copy
        )],
        held: None,
        toolkit: None,
        memory_chain: None,
        rootfs_chain: Some(RootfsChainRef {
            document_digest: commit.document.clone(),
        }),
        object_digests: asked.objects.keys().map(|n| (*n).to_owned()).collect(),
        grants: Vec::new(),
        operation_id: None,
        origin: Some(request.caller.clone()),
        recovery: None,
        ready_revision: u64::try_from(stamp).ok(),
        deleted_at: None,
        created_at: now,
        updated_at: now,
    })
}

// ---- the record

fn no_record<T>(version: &DiskVersionId) -> Result<T> {
    refuse(
        Refusal::NotFound,
        format!("no durable disk version {version}"),
    )
}

/// What a start on another node needs of a durable version, as long as its end time has not come.
pub fn record(tx: &mut dyn Tx, version: &str, tenant: &str) -> Result<DiskVersionRecord> {
    let id = parsed(version)?;
    if id.tenant().to_string() != tenant {
        return no_record(&id);
    }
    let Some(entry) = load(tx, &id, Lock::None)? else {
        return no_record(&id);
    };
    let now = tx.now_ms()?;
    if !entry.durable || entry.over(now) {
        return no_record(&id);
    }
    let artifact_id = ArtifactId::disk_version(id).to_string();
    let artifact = artifacts::load(tx, &artifact_id, Lock::None, true)?;
    let Some(artifact) = artifact.filter(|a| a.state == "ready") else {
        return no_record(&id);
    };
    let (origin, document) = placed(&artifact.record)?;
    let names: Vec<Value> = artifact
        .record
        .object_digests
        .iter()
        .map(Value::text)
        .collect();
    let mut select = Select::from(Table::DiskVersionObjects);
    select.filter = objects_of(tenant, &origin, &names);
    let sizes = tx.select(&select)?;
    let wanted: Vec<&str> = artifact
        .record
        .object_digests
        .iter()
        .map(String::as_str)
        .collect();
    let copies = copies::newest(tx, &origin, &wanted)?;
    let mut objects = Vec::with_capacity(sizes.len());
    for row in &sizes {
        let name = row.text("object_name")?;
        objects.push(DiskVersionObject {
            name: name.to_owned(),
            bytes: row.count("bytes")?,
            copy: copies.get(name).map(CopyId::to_string),
            new: None,
        });
    }
    if objects.len() != names.len() {
        return invariant(
            "disk version",
            format!(
                "{id} reaches {} objects and {} are counted",
                names.len(),
                objects.len()
            ),
        );
    }
    Ok(DiskVersionRecord {
        version: entry.told(),
        origin_id: origin,
        document,
        objects,
    })
}

/// The origin and the document of a version's artifact.
fn placed(record: &InternalArtifactRecord) -> Result<(String, String)> {
    let origin = record
        .durable_locations
        .first()
        .and_then(|location| artifacts::origin_and_key(location))
        .map(|(origin, _)| origin.to_owned());
    let document = record.rootfs_chain.as_ref();
    match (origin, document) {
        (Some(origin), Some(chain)) => Ok((origin, chain.document_digest.clone())),
        _ => invariant(
            "disk version",
            format!(
                "artifact {} names no origin or no document",
                record.artifact_id
            ),
        ),
    }
}

fn found(outcome: DiskVersionRecordOutcome) -> DiskVersionRecordAnswer {
    DiskVersionRecordAnswer::new(outcome)
}

fn done(entry: &Entry) -> DiskVersionRecordAnswer {
    DiskVersionRecordAnswer {
        version: Some(entry.told()),
        ..found(DiskVersionRecordOutcome::Done)
    }
}

/// [`done`] of a call that was applied before.
fn repeated(entry: &Entry) -> DiskVersionRecordAnswer {
    DiskVersionRecordAnswer {
        replayed: Some(true),
        ..done(entry)
    }
}

/// Gives a record a new end time, labels or keep: those of the version as its node has them now,
/// or what the tenant asked for where no node is there to say. A version whose end time has come
/// is over for every list and every create, and nothing gives it more time.
pub fn amend(
    tx: &mut dyn Tx,
    version: &str,
    request: &DiskVersionRecordAmend,
) -> Result<DiskVersionRecordAnswer> {
    use DiskVersionRecordOutcome as Outcome;
    let id = parsed(version)?;
    if id.tenant().to_string() != request.tenant_id {
        return Ok(found(Outcome::NotFound));
    }
    let artifact_id = ArtifactId::disk_version(id).to_string();
    let artifact = artifacts::load(tx, &artifact_id, Lock::Update, false)?;
    let recorded = artifact.is_some_and(|artifact| artifact.state == "ready");
    let held = load(tx, &id, Lock::Update)?;
    let now = tx.now_ms()?;
    if !recorded {
        let ended = held.is_some_and(|entry| entry.ended_at.is_some());
        return Ok(found(if ended {
            Outcome::Ended
        } else {
            Outcome::NotFound
        }));
    }
    let Some(mut entry) = held else {
        return invariant("disk version", format!("{id} has an artifact and no row"));
    };
    if entry.over(now) {
        return Ok(found(Outcome::Ended));
    }
    if entry.knows(&request.operation_id, &request.request_digest)? {
        return Ok(repeated(&entry));
    }
    match (&request.version, &request.alone) {
        (Some(version), None) => {
            if version.id != entry.version.id {
                return refuse(Refusal::InvalidRequest, "the version is another one");
            }
            // Two answers of its node may arrive in either order, and an old one may be repeated.
            if version.amendments < entry.version.amendments {
                return Ok(done(&entry));
            }
            entry.expires_at = version.expires_at_ms.map(whole_seconds);
            entry.version.labels = version.labels.clone();
            entry.version.keep = version.keep;
            entry.version.amendments = version.amendments;
        }
        (None, Some(alone)) => {
            if !entry.change(alone, now)? {
                return Ok(found(Outcome::Earlier));
            }
        }
        _ => {
            return refuse(
                Refusal::InvalidRequest,
                "an amendment names the version as its node has it, or what was asked, not both",
            );
        }
    }
    entry.version.expires_at_ms = entry.expires_at.and_then(|at| u64::try_from(at).ok());
    entry.remember(request.operation_id, &request.request_digest, now);
    tx.update(&entry.row()?)?;
    Ok(done(&entry))
}

impl Entry {
    /// Makes the change that a tenant asked for; whether it may, where only a later end is.
    fn change(&mut self, asked: &DiskVersionRecordAlone, now: i64) -> Result<bool> {
        if asked.only_later && (asked.labels.is_some() || asked.keep.is_some()) {
            return refuse(
                Refusal::InvalidRequest,
                "labels and keep of a version that its node may hold are changed there",
            );
        }
        let expires_at = match asked.expires_after_secs {
            None => self.expires_at,
            Some(0) => None,
            Some(secs) => {
                let from = u64::try_from(now).unwrap_or(0);
                Some(whole_seconds(
                    from.saturating_add(secs.saturating_mul(1_000)),
                ))
            }
        };
        let end = |at: Option<i64>| at.unwrap_or(i64::MAX);
        if asked.only_later && end(expires_at) < end(self.expires_at) {
            return Ok(false);
        }
        self.expires_at = expires_at;
        if let Some(labels) = &asked.labels {
            let held = &mut self.version.labels;
            held.extend(labels.iter().map(|(k, v)| (k.clone(), v.clone())));
            if held.len() > VERSION_LABELS_MAX {
                return tell(
                    Refusal::InvalidRequest,
                    format!("a disk version has at most {VERSION_LABELS_MAX} labels"),
                );
            }
        }
        if let Some(keep) = asked.keep {
            self.version.keep = keep;
        }
        Ok(true)
    }
}

/// Ends a recorded version: its row, its place in the tenant's count, and its artifact, whose
/// objects the collector takes once nothing else reaches them.
fn end(
    tx: &mut dyn Tx,
    mut artifact: artifacts::Artifact,
    mut entry: Entry,
    now: i64,
) -> Result<Entry> {
    entry.ended_at = Some(now);
    tx.update(&entry.row()?)?;
    let (origin, _) = placed(&artifact.record)?;
    let names = artifacts::objects_of(tx, &artifact.record.artifact_id)?;
    uncount(tx, &artifact.record.tenant_id, &origin, &names)?;
    artifacts::release(tx, &mut artifact)?;
    Ok(entry)
}

/// Releases the record of a deleted version. Where the version is given, as the node that dropped
/// it answered it, its row says that it ended even if no record was ever made of it, so a commit
/// that is still on its way makes none. A version that neither the node nor the store knows leaves
/// no row: its ID may be made up.
pub fn release(
    tx: &mut dyn Tx,
    version: &str,
    request: &DiskVersionRecordRelease,
) -> Result<DiskVersionRecordAnswer> {
    use DiskVersionRecordOutcome as Outcome;
    let id = parsed(version)?;
    if id.tenant().to_string() != request.tenant_id {
        return Ok(found(Outcome::NotFound));
    }
    if let Some(given) = &request.version
        && given.id != version
    {
        return refuse(Refusal::InvalidRequest, "the version is another one");
    }
    let artifact_id = ArtifactId::disk_version(id).to_string();
    let artifact = artifacts::load(tx, &artifact_id, Lock::Update, false)?;
    let held = load(tx, &id, Lock::Update)?;
    let now = tx.now_ms()?;
    let digest = &request.request_digest;
    if let Some(entry) = held.as_ref().filter(|held| held.ended_at.is_some()) {
        return Ok(if entry.knows(&request.operation_id, digest)? {
            repeated(entry)
        } else if request.version.is_some() {
            done(entry)
        } else {
            found(Outcome::Ended)
        });
    }
    if let Some(artifact) = artifact.filter(|artifact| artifact.state == "ready") {
        let Some(mut entry) = held else {
            return invariant("disk version", format!("{id} has an artifact and no row"));
        };
        entry.remember(request.operation_id, digest, now);
        return Ok(done(&end(tx, artifact, entry, now)?));
    }
    // No record. The row says so from now on, and is there for a commit to find.
    let known = request.version.is_some();
    let was_there = held.is_some();
    let entry = match (held, &request.version) {
        (Some(held), None) => Some(held),
        (_, Some(version)) => Some(Entry {
            version: version.clone(),
            durable: false,
            expires_at: version.expires_at_ms.map(whole_seconds),
            ended_at: None,
            calls: Vec::new(),
        }),
        (None, None) => None,
    };
    let Some(mut entry) = entry else {
        return Ok(found(Outcome::NotFound));
    };
    entry.ended_at = Some(now);
    entry.remember(request.operation_id, digest, now);
    if was_there {
        tx.update(&entry.row()?)?;
    } else {
        tx.insert(&entry.row()?)?;
    }
    let made = artifacts::load(tx, &artifact_id, Lock::None, false)?;
    if made.is_some_and(|artifact| artifact.state == "ready") {
        return ContendedSnafu {
            reason: "the version was recorded while it was deleted",
        }
        .fail();
    }
    Ok(if known {
        done(&entry)
    } else {
        found(Outcome::NotFound)
    })
}

// ---- the end time

/// The durable versions whose end time was at or before `before`, the earliest first, from the
/// one after `after` on.
pub fn due(
    tx: &mut dyn Tx,
    grace_ms: i64,
    after: Option<&DiskVersionExpiryPlace>,
    limit: i64,
) -> Result<Vec<DiskVersionExpiryPlace>> {
    let before = tx.now_ms()?.saturating_sub(grace_ms);
    let mut select = Select::from(Table::DiskVersions)
        .when(Cond::Le("due_at", Value::Int(before)))
        .asc("due_at")
        .asc("version_id")
        .limit(limit);
    if let Some(after) = after {
        let at = i64::try_from(after.expires_at_ms).unwrap_or(i64::MAX);
        select = select.when(Cond::After(
            &["due_at", "version_id"],
            vec![Value::Int(at), Value::text(&after.version)],
        ));
    }
    tx.select(&select)?
        .iter()
        .map(|row| {
            Ok(DiskVersionExpiryPlace {
                expires_at_ms: row.count("due_at")?,
                version: row.text("version_id")?.to_owned(),
            })
        })
        .collect()
}

/// Ends one durable version if its end time is still `grace_ms` past, read again under its lock:
/// a call may have given it more time since it was found due.
pub fn expire(tx: &mut dyn Tx, version: &str, grace_ms: i64) -> Result<bool> {
    let id = parsed(version)?;
    let artifact_id = ArtifactId::disk_version(id).to_string();
    let artifact = artifacts::load(tx, &artifact_id, Lock::Update, false)?;
    let Some(entry) = load(tx, &id, Lock::Update)? else {
        return Ok(false);
    };
    let before = tx.now_ms()?.saturating_sub(grace_ms);
    let due = entry.durable
        && entry.ended_at.is_none()
        && entry.expires_at.is_some_and(|at| at <= before);
    if !due {
        return Ok(false);
    }
    let Some(artifact) = artifact.filter(|artifact| artifact.state == "ready") else {
        return invariant(
            "disk version",
            format!("{id} is durable and has no artifact"),
        );
    };
    let now = tx.now_ms()?;
    end(tx, artifact, entry, now)?;
    Ok(true)
}

/// Drops the rows of the versions that ended longest ago; how many.
pub fn prune(tx: &mut dyn Tx, limit: i64) -> Result<u64> {
    let before = tx.now_ms()? - ENDED_RETENTION_MS;
    let old = tx.pluck(
        &Select::from(Table::DiskVersions)
            .when(Cond::Lt("ended_at", Value::Int(before)))
            .asc("ended_at")
            .limit(limit)
            .lock(Lock::UpdateSkipLocked),
        "version_id",
    )?;
    if old.is_empty() {
        return Ok(0);
    }
    tx.delete_where(Table::DiskVersions, &[Cond::In("version_id", old)])
}

/// What the counts of the tenants say otherwise than the rows they count: a count that is a
/// little off never comes back by itself.
pub fn miscounted(tx: &mut dyn Tx) -> Result<Vec<String>> {
    let mut counted: BTreeMap<String, Usage> = BTreeMap::new();
    tx.each(Table::DiskVersions, &mut |row| {
        if row.text("durability")? == DURABLE && row.opt_int("ended_at")?.is_none() {
            let of = counted.entry(row.text("tenant_id")?.to_owned());
            of.or_default().versions += 1;
        }
        Ok(())
    })?;
    tx.each(Table::DiskVersionObjects, &mut |row| {
        let of = counted.entry(row.text("tenant_id")?.to_owned());
        let of = &mut of.or_default().stored_bytes;
        *of = of.saturating_add(row.int("bytes")?);
        Ok(())
    })?;
    let mut said: BTreeMap<String, Usage> = BTreeMap::new();
    tx.each(Table::DiskVersionTenants, &mut |row| {
        said.insert(row.text("tenant_id")?.to_owned(), Usage::of_row(row)?);
        Ok(())
    })?;
    let tenants: BTreeSet<&String> = counted.keys().chain(said.keys()).collect();
    let of = |held: &BTreeMap<String, Usage>, tenant: &str| {
        held.get(tenant).copied().unwrap_or_default()
    };
    Ok(tenants
        .into_iter()
        .filter(|tenant| of(&counted, tenant) != of(&said, tenant))
        .map(|tenant| {
            let (rows, count) = (of(&counted, tenant), of(&said, tenant));
            format!("disk_version_tenants {tenant:?}: it says {count:?}, the rows say {rows:?}")
        })
        .collect())
}

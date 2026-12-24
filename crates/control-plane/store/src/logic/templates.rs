//! Templates: registration of versions and their tools pins, reads under the access rule, startup
//! checkpoints per node class, distribution, deletes, and the template catalog with its marks.
//!
//! A name's row carries what its reads turn on: the artifact of its latest version, that of the
//! highest version with a startup checkpoint, its distribution, and the stamp of the last write
//! that changed any of it. So a read opens one version, however many the name has, and a page of
//! names costs the statements of one name. Every write of a name takes its row first.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use agentrun_internal_api::models::{
    ArtifactKind, ArtifactState, DistributionLevel, InternalArtifactRecord, NodeBackend, NodeClass,
    RegisteredStartupRef, RegisteredTemplateRef, StoreDistributedTemplates,
    StoreTemplateDistribution, StoreTemplatePage, StoreTemplateRecord, StoreTemplateRegistration,
    StoreTemplateStartupRecord, TemplateCatalogChanges, TemplateCatalogEntry, TemplateCatalogPage,
    TemplateCatalogVersion, TemplateStartup, TemplateTools, ToolsRelease, ToolsReleaseState,
    WarmTemplateKind,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{artifacts, copies, from_json, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// Startup checkpoints one version holds at most.
pub const STARTUPS_MAX: usize = 8;
/// Names the cell distributes at most.
pub const DISTRIBUTED_MAX: i64 = 1024;
/// Below this many distributed names, a first registration gives its name `hot`.
pub const DISTRIBUTED_DEFAULT_BELOW: i64 = 512;
/// The catalog's page.
pub const CATALOG_PAGE: i64 = 256;
/// Changes one catch-up answers at most.
pub const CHANGES_MAX: i64 = 1024;

/// A stable key of a version's content: the SHA-256 of its canonical JSON text.
fn content_key(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// What a version row holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct VersionBody {
    record: StoreTemplateRecord,
    grants: Vec<String>,
    published: bool,
}

fn level_text(level: DistributionLevel) -> &'static str {
    match level {
        DistributionLevel::Head => "head",
        DistributionLevel::Hot => "hot",
        DistributionLevel::Disk => "disk",
        DistributionLevel::Full => "full",
    }
}

fn level_of(text: &str) -> Result<DistributionLevel> {
    Ok(match text {
        "head" => DistributionLevel::Head,
        "hot" => DistributionLevel::Hot,
        "disk" => DistributionLevel::Disk,
        "full" => DistributionLevel::Full,
        other => return crate::error::invariant("template name", format!("level {other}")),
    })
}

fn class_key(class: &NodeClass) -> Result<String> {
    to_json("node class", class)
}

/// The holder text of a version's reference on its artifact.
fn version_holder(owner: &str, name: &str, version: i64) -> String {
    format!("template:{owner}/{name}@{version}")
}

fn startup_holder(owner: &str, name: &str, version: i64, class: &str) -> String {
    format!("template-startup:{owner}/{name}@{version}:{class}")
}

/// A name's row.
#[derive(Clone, Debug)]
struct Name {
    row: Row,
    owner: String,
    name: String,
}

impl Name {
    fn of(row: Row) -> Result<Name> {
        Ok(Name {
            owner: row.text("owner")?.to_owned(),
            name: row.text("name")?.to_owned(),
            row,
        })
    }

    fn load(tx: &mut dyn Tx, owner: &str, name: &str, lock: Lock) -> Result<Option<Name>> {
        tx.get(
            Table::TemplateNames,
            &[Value::text(owner), Value::text(name)],
            lock,
        )?
        .map(Name::of)
        .transpose()
    }

    /// The artifact of the version a read of `kind` resolves to, for a reader of every version.
    fn resolved(&self, kind: WarmTemplateKind) -> Result<Option<&str>> {
        match kind {
            WarmTemplateKind::Latest => self.row.text("latest").map(Some),
            WarmTemplateKind::ReadySnapshot => self.row.opt_text("ready"),
        }
    }

    fn level(&self) -> Result<Option<DistributionLevel>> {
        self.row
            .opt_text("distribution_level")?
            .map(level_of)
            .transpose()
    }

    /// The filter of the rows of a table that are this name's.
    fn rows(&self) -> Vec<Cond> {
        vec![
            Cond::Eq("owner", Value::text(&self.owner)),
            Cond::Eq("name", Value::text(&self.name)),
        ]
    }

    /// Writes the row under this transaction's stamp: what the name's reads answer has changed.
    fn save(&mut self, tx: &mut dyn Tx) -> Result<()> {
        self.row.set("stamp", tx.stamp()?)?;
        tx.update(&self.row).map(drop)
    }
}

/// The names of whose versions `checkpoint` is a startup checkpoint.
fn started_from(tx: &mut dyn Tx, checkpoint: &str) -> Result<BTreeSet<(String, String)>> {
    tx.select(
        &Select::from(Table::TemplateStartups)
            .when(Cond::Eq("artifact_id", Value::text(checkpoint))),
    )?
    .iter()
    .map(|row| Ok((row.text("owner")?.to_owned(), row.text("name")?.to_owned())))
    .collect()
}

/// Takes the names that start from `checkpoint`, for a write that may let it go: a name's row
/// comes before the artifact's in every transaction.
pub fn lock_names_started_from(tx: &mut dyn Tx, checkpoint: &str) -> Result<()> {
    for (owner, name) in started_from(tx, checkpoint)? {
        Name::load(tx, &owner, &name, Lock::Update)?;
    }
    Ok(())
}

/// Forgets a checkpoint that is being let go: no version starts from it any more, and each name
/// that had such a version is marked, so whoever keeps a read of it reads again. A version whose
/// checkpoint a restore of the name resolves to holds it, so `ready` never names such a version.
pub fn forget_startup(tx: &mut dyn Tx, checkpoint: &str) -> Result<()> {
    let names = started_from(tx, checkpoint)?;
    if names.is_empty() {
        return Ok(());
    }
    tx.delete_where(
        Table::TemplateStartups,
        &[Cond::Eq("artifact_id", Value::text(checkpoint))],
    )?;
    for (owner, name) in names {
        if let Some(mut name) = Name::load(tx, &owner, &name, Lock::Update)? {
            name.save(tx)?;
        }
    }
    Ok(())
}

/// The template generation: the highest stamp of a name at or below the horizon.
pub fn generation(tx: &mut dyn Tx, horizon: i64) -> Result<i64> {
    Ok(tx
        .max(
            Table::TemplateNames,
            "stamp",
            &[Cond::Le("stamp", Value::Int(horizon))],
        )?
        .unwrap_or(0))
}

/// The stamp of a name's last write: a feed whose generation is at least this carries it.
pub fn mark(tx: &mut dyn Tx, owner: &str, name: &str) -> Result<Option<i64>> {
    Name::load(tx, owner, name, Lock::None)?
        .map(|name| name.row.int("stamp"))
        .transpose()
}

/// This transaction's stamp, where it changed a name.
pub fn marked(tx: &mut dyn Tx) -> Result<Option<i64>> {
    let stamp = tx.stamp()?;
    let names = tx.count(
        Table::TemplateNames,
        &[Cond::Eq("stamp", Value::Int(stamp))],
    )?;
    Ok((names > 0).then_some(stamp))
}

/// Splits `owner/name[@N]`.
fn parse_reference(reference: &str) -> Option<(&str, &str, Option<i64>)> {
    let (owner, rest) = reference.split_once('/')?;
    match rest.split_once('@') {
        Some((name, version)) => Some((owner, name, Some(version.parse().ok()?))),
        None => Some((owner, rest, None)),
    }
}

/// The stamp of the name a template reference names, at or below the horizon.
pub fn mark_of_reference(tx: &mut dyn Tx, reference: &str, horizon: i64) -> Result<Option<i64>> {
    let Some((owner, name, _)) = parse_reference(reference) else {
        return Ok(None);
    };
    Ok(mark(tx, owner, name)?.filter(|stamp| *stamp <= horizon))
}

/// One version, as its row holds it.
#[derive(Clone, Debug)]
struct Version {
    version: i64,
    body: VersionBody,
}

impl Version {
    fn of(row: &Row) -> Result<Version> {
        Ok(Version {
            version: row.int("version")?,
            body: from_json("template", row.text("body")?)?,
        })
    }

    fn artifact(&self) -> &str {
        &self.body.record.artifact_id
    }
}

/// One version by its number; `None` for one its owner deleted.
fn version_of(tx: &mut dyn Tx, owner: &str, name: &str, version: i64) -> Result<Option<Version>> {
    let key = [Value::text(owner), Value::text(name), Value::Int(version)];
    match tx.get(Table::Templates, &key, Lock::None)? {
        Some(row) if row.opt_int("deleted_at")?.is_none() => Version::of(&row).map(Some),
        _ => Ok(None),
    }
}

/// The versions of these artifacts, by artifact.
fn versions_of(tx: &mut dyn Tx, artifacts: Vec<Value>) -> Result<HashMap<String, Version>> {
    if artifacts.is_empty() {
        return Ok(HashMap::new());
    }
    tx.select(&Select::from(Table::Templates).when(Cond::In("artifact_id", artifacts)))?
        .iter()
        .map(|row| Ok((row.text("artifact_id")?.to_owned(), Version::of(row)?)))
        .collect()
}

fn readable(body: &VersionBody, reader: &str) -> bool {
    body.record.owner == reader || body.published || body.grants.iter().any(|g| g == reader)
}

/// The records of versions as a read answers them, each with its name's distribution and its
/// startups, in the order given. Three statements, however many versions.
fn records(tx: &mut dyn Tx, versions: &[(&Name, &Version)]) -> Result<Vec<StoreTemplateRecord>> {
    let templates: BTreeSet<Value> = versions
        .iter()
        .map(|(_, v)| Value::text(v.artifact()))
        .collect();
    let mut startups: HashMap<String, Vec<TemplateStartup>> = HashMap::new();
    if !templates.is_empty() {
        let rows = tx.select(
            &Select::from(Table::TemplateStartups)
                .when(Cond::In("template", templates.into_iter().collect()))
                .asc("template")
                .asc("node_class"),
        )?;
        for row in &rows {
            startups
                .entry(row.text("template")?.to_owned())
                .or_default()
                .push(from_json("template startup", row.text("body")?)?);
        }
    }
    let checkpoints: BTreeSet<Value> = startups
        .values()
        .flatten()
        .map(|s| Value::text(&s.artifact_id))
        .collect();
    let checkpoints = artifacts::records(tx, checkpoints.into_iter().collect())?;
    versions
        .iter()
        .map(|(name, v)| {
            let mut record = v.body.record.clone();
            record.distribution = name.level()?;
            record.flat_disk = name.row.int("flat_disk")? != 0;
            record.flat_memory = name.row.int("flat_memory")? != 0;
            record.startups = startups.get(v.artifact()).cloned().unwrap_or_default();
            record.startup_artifacts = record
                .startups
                .iter()
                .filter_map(|s| checkpoints.get(&s.artifact_id).cloned())
                .collect();
            Ok(record)
        })
        .collect()
}

fn record_of(tx: &mut dyn Tx, name: &Name, version: &Version) -> Result<StoreTemplateRecord> {
    match records(tx, &[(name, version)])?.pop() {
        Some(record) => Ok(record),
        None => crate::error::invariant("template", "a version answers no record"),
    }
}

fn has_startup(tx: &mut dyn Tx, version: &Version) -> Result<bool> {
    let of = [Cond::Eq("template", Value::text(version.artifact()))];
    Ok(tx.count(Table::TemplateStartups, &of)? > 0)
}

/// The latest version `reader` may read, or the highest one it may read that has a startup
/// checkpoint. The name's row names the version for its owner and for a reader of every version;
/// only another tenant that may not read that one costs a look for an older.
fn newest(
    tx: &mut dyn Tx,
    name: &Name,
    reader: Option<&str>,
    kind: WarmTemplateKind,
) -> Result<Option<Version>> {
    let Some(artifact) = name.resolved(kind)? else {
        return Ok(None);
    };
    let Some(newest) = versions_of(tx, vec![Value::text(artifact)])?.remove(artifact) else {
        return crate::error::invariant("template name", "it names a version that is not there");
    };
    let Some(reader) = reader.filter(|r| !readable(&newest.body, r)) else {
        return Ok(Some(newest));
    };
    let (table, artifact, live) = match kind {
        WarmTemplateKind::Latest => (
            Table::Templates,
            "artifact_id",
            Some(Cond::IsNull("deleted_at")),
        ),
        WarmTemplateKind::ReadySnapshot => (Table::TemplateStartups, "template", None),
    };
    let mut highest = None;
    for audience in audiences(artifact, reader) {
        let filter: Vec<Cond> = name
            .rows()
            .into_iter()
            .chain(live.clone())
            .chain(audience)
            .collect();
        highest = highest.max(tx.max(table, "version", &filter)?);
    }
    match highest {
        Some(version) => version_of(tx, &name.owner, &name.name, version),
        None => Ok(None),
    }
}

/// What makes a version readable to a tenant that does not own it: it is published, or its
/// artifact is granted to the tenant.
fn audiences(artifact: &'static str, reader: &str) -> [Vec<Cond>; 2] {
    [
        artifacts::published(artifact),
        vec![artifacts::granted(artifact, reader)],
    ]
}

/// One tenant's read of a template a warm profile names; `None` where the read answers none.
pub fn warm_read(
    tx: &mut dyn Tx,
    tenant: &str,
    reference: &str,
    kind: WarmTemplateKind,
) -> Result<Option<StoreTemplateRecord>> {
    let Some((owner, name, version)) = parse_reference(reference) else {
        return Ok(None);
    };
    find(tx, Some(tenant), owner, name, version, kind)
}

fn sharing_allows(tx: &mut dyn Tx, owner: &str, published: bool, grants: &[String]) -> Result<()> {
    if !published && grants.is_empty() {
        return Ok(());
    }
    let sharing = match tx.get(Table::TenantPolicies, &[Value::text(owner)], Lock::Share)? {
        Some(row) => {
            let policy: agentrun_internal_api::models::TenantPolicy =
                from_json("tenant policy", row.text("body")?)?;
            policy.artifact_sharing
        }
        None => agentrun_internal_api::models::ArtifactSharing::None,
    };
    use agentrun_internal_api::models::ArtifactSharing as S;
    let allowed = match sharing {
        S::None => false,
        S::Grants => !published,
        S::Publish => !(published && !grants.is_empty()),
    };
    if allowed {
        Ok(())
    } else {
        refuse(
            Refusal::Forbidden,
            "the owner's sharing policy does not allow this audience",
        )
    }
}

fn text_of<T: Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|j| j.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn string_of(runtime: &HashMap<String, serde_json::Value>, key: &str) -> Option<String> {
    runtime.get(key).and_then(|v| v.as_str()).map(str::to_owned)
}

/// The version's tools pin: the release the registration names, else the latest active release,
/// with its image for the runtime and, for a Linux guest of a VMM that boots a kernel, its kernel.
fn tools_pin(
    tx: &mut dyn Tx,
    named: Option<&str>,
    backend: NodeBackend,
    runtime: &HashMap<String, serde_json::Value>,
) -> Result<Option<TemplateTools>> {
    let release: Option<ToolsRelease> = match named {
        Some(name) => match tx.get(Table::ToolsReleases, &[Value::text(name)], Lock::Share)? {
            Some(row) => Some(from_json("tools release", row.text("body")?)?),
            None => return refuse(Refusal::NotFound, format!("no tools release {name}")),
        },
        None => {
            let rows = tx.select(
                &Select::from(Table::ToolsReleases)
                    .when(Cond::Eq("state", Value::text("active")))
                    .desc("active_since")
                    .limit(1)
                    .lock(Lock::Share),
            )?;
            rows.first()
                .map(|r| r.text("body").and_then(|b| from_json("tools release", b)))
                .transpose()?
        }
    };
    let Some(release) = release else {
        return Ok(None);
    };
    if release.state == ToolsReleaseState::Staged && named.is_none() {
        return Ok(None);
    }
    let system = string_of(runtime, "system").unwrap_or_else(|| "linux".to_owned());
    let arch = string_of(runtime, "architecture");
    let flavor = string_of(runtime, "flavor");
    let image = release.images.iter().find(|i| {
        text_of(&i.system) == system
            && arch.as_ref().is_none_or(|a| text_of(&i.architecture) == *a)
            && flavor.as_ref().is_none_or(|f| text_of(&i.flavor) == *f)
    });
    let Some(image) = image.cloned() else {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "tools release {} has no image for the runtime",
                release.name
            ),
        );
    };
    let boots_kernel =
        system == "linux" && matches!(backend, NodeBackend::Firecracker | NodeBackend::CloudHv);
    let kernel = if boots_kernel {
        let backend_text = text_of(&backend);
        let found = release.kernels.as_ref().and_then(|ks| {
            ks.iter()
                .find(|k| {
                    text_of(&k.backend) == backend_text
                        && text_of(&k.architecture) == text_of(&image.architecture)
                })
                .cloned()
        });
        if found.is_none() {
            return refuse(
                Refusal::LifecycleConflict,
                format!(
                    "tools release {} has no kernel for the backend",
                    release.name
                ),
            );
        }
        found
    } else {
        None
    };
    Ok(Some(TemplateTools {
        release: release.name.clone(),
        image,
        kernel,
    }))
}

/// A registration's answer: whether it made a new version.
#[derive(Clone, Debug, PartialEq)]
pub struct Registered {
    pub record: StoreTemplateRecord,
    pub created: bool,
}

/// Refuses a registration whose copies are not those of its objects, or whose root is not one of
/// them: the version would be ready without something its starts read.
fn check_objects(request: &StoreTemplateRegistration) -> Result<()> {
    let names = request.object_digests.iter().map(String::as_str).collect();
    artifacts::check_copies(&names, Some(&request.copies))?;
    let root = artifacts::origin_and_key(&request.durable_location)
        .filter(|(origin, _)| *origin == request.origin)
        .map(|(_, key)| key);
    if !request
        .copies
        .iter()
        .any(|c| root == Some(format!("objects/{}.{}", c.name, c.copy).as_str()))
    {
        return refuse(
            Refusal::InvalidRequest,
            "the durable location is not one of the registration's copies",
        );
    }
    Ok(())
}

/// Registers a template's next version, or answers the version that already holds the same
/// content (manifest, backend, origin, start, slots, audience and tools pin).
pub fn register(tx: &mut dyn Tx, request: &StoreTemplateRegistration) -> Result<Registered> {
    let owner = &request.owner;
    let name = &request.name;
    if !request.artifact_id.starts_with(&format!("art1-{owner}-"))
        && !request
            .artifact_id
            .starts_with(&format!("art1-pub-{owner}-"))
    {
        return refuse(Refusal::InvalidRequest, "the artifact is not the owner's");
    }
    let published = request.artifact_id.starts_with("art1-pub-");
    let mut grants = request.grants.clone().unwrap_or_default();
    grants.sort();
    grants.dedup();
    if published && !grants.is_empty() {
        return refuse(
            Refusal::InvalidRequest,
            "a published template takes no grants",
        );
    }
    if grants.iter().any(|g| g == owner) {
        return refuse(
            Refusal::InvalidRequest,
            "the owner is never in its own grants",
        );
    }
    // The template name, then the tools release (shared).
    let held = Name::load(tx, owner, name, Lock::Update)?;
    if tx
        .get(Table::Tenants, &[Value::text(owner)], Lock::Share)?
        .is_none()
    {
        return refuse(Refusal::NotFound, format!("no tenant {owner}"));
    }
    sharing_allows(tx, owner, published, &grants)?;
    let tools = tools_pin(
        tx,
        request.tools_release.as_deref(),
        request.backend,
        &request.runtime,
    )?;
    let identity = serde_json::json!({
        "manifest_digest": request.manifest_digest,
        "backend": request.backend,
        "origin": request.origin,
        "durable_location": request.durable_location,
        "start": request.start,
        "mount_slots": request.mount_slots,
        "grants": grants,
        "published": published,
        "tools": tools.as_ref().map(|t| (&t.release, &t.image.digest)),
        "runtime": request.runtime.iter().collect::<std::collections::BTreeMap<_, _>>(),
    });
    let key = content_key(&identity.to_string());
    let same = tx.select(
        &Select::from(Table::Templates)
            .when(Cond::Eq("owner", Value::text(owner)))
            .when(Cond::Eq("name", Value::text(name)))
            .when(Cond::Eq("content_key", Value::text(&key)))
            .when(Cond::IsNull("deleted_at"))
            .limit(1),
    )?;
    if let (Some(row), Some(held)) = (same.first(), &held) {
        let mut record = record_of(tx, held, &Version::of(row)?)?;
        record.created = false;
        return Ok(Registered {
            record,
            created: false,
        });
    }
    let names: BTreeSet<String> = request.object_digests.iter().cloned().collect();
    check_objects(request)?;
    if let Some(name) = artifacts::first_unreadable(tx, &names, owner)? {
        return refuse(
            Refusal::Forbidden,
            format!("object {name} belongs only to artifacts the owner may not read"),
        );
    }
    let version = match &held {
        Some(held) => held.row.int("last_version")? + 1,
        None => 1,
    };
    if version > i64::from(u32::MAX) {
        return refuse(Refusal::LifecycleConflict, "the name's versions are spent");
    }
    if tx
        .get(
            Table::Artifacts,
            &[Value::text(&request.artifact_id)],
            Lock::Share,
        )?
        .is_some()
    {
        return refuse(
            Refusal::LifecycleConflict,
            format!("artifact {} exists", request.artifact_id),
        );
    }
    let now = tx.now_ms()?;
    let stamp = tx.stamp()?;
    let artifact = InternalArtifactRecord {
        artifact_id: request.artifact_id.clone(),
        tenant_id: owner.clone(),
        created_by: request.created_by.clone(),
        kind: ArtifactKind::Rootfs,
        state: ArtifactState::Ready,
        manifest: None,
        manifest_digest: Some(request.manifest_digest.clone()),
        compatibility_fingerprint: None,
        cpu_template: None,
        restore_format: None,
        agent_wire: None,
        memory_base: None,
        boot_fingerprint: None,
        vcpus: None,
        mem_mib: None,
        disk_mib: None,
        parent_id: None,
        refcount: 0,
        durable_locations: vec![request.durable_location.clone()],
        held: None,
        toolkit: None,
        memory_chain: None,
        rootfs_chain: None,
        object_digests: request.object_digests.clone(),
        grants: grants.clone(),
        operation_id: None,
        origin: None,
        recovery: None,
        ready_revision: u64::try_from(stamp).ok(),
        deleted_at: None,
        created_at: now,
        updated_at: now,
    };
    artifacts::insert(tx, &artifacts::Artifact::new(artifact, "ready", None))?;
    copies::bind(
        tx,
        &request.origin,
        &request.copies,
        None,
        &request.artifact_id,
    )?;
    artifacts::index_reach(tx, &request.artifact_id, names)?;
    artifacts::add_ref(
        tx,
        &request.artifact_id,
        &version_holder(owner, name, version),
        artifacts::refs::TEMPLATE,
    )?;
    let record = StoreTemplateRecord {
        runtime: request.runtime.clone(),
        artifact_id: request.artifact_id.clone(),
        owner: owner.clone(),
        name: name.clone(),
        version: u64::try_from(version).unwrap_or(0),
        backend: request.backend,
        manifest_digest: request.manifest_digest.clone(),
        origin: request.origin.clone(),
        durable_location: Some(request.durable_location.clone()),
        copies: Some(request.copies.clone()),
        lower_manifests: request.lower_manifests.clone(),
        virtual_size: request.virtual_size,
        distribution: None,
        flat_disk: false,
        flat_memory: false,
        created_at: now,
        created: true,
        start: request.start.clone(),
        startups: Vec::new(),
        startup_artifacts: Vec::new(),
        mount_slots: request.mount_slots.clone(),
        tools,
    };
    let body = VersionBody {
        record,
        grants,
        published,
    };
    tx.insert(&Row::new(
        Table::Templates,
        vec![
            Value::text(owner),
            Value::text(name),
            Value::Int(version),
            Value::text(&request.artifact_id),
            Value::opt_text(body.record.tools.as_ref().map(|t| t.release.clone())),
            Value::text(&key),
            Value::Null,
            Value::text(to_json("template", &body)?),
        ],
    )?)?;
    let mut named = match held {
        Some(mut held) => {
            held.row.set("last_version", version)?;
            held.row.set("latest", request.artifact_id.as_str())?;
            held
        }
        None => {
            let distributed =
                tx.count(Table::TemplateNames, &[Cond::NotNull("distribution_level")])?;
            let level = (distributed < DISTRIBUTED_DEFAULT_BELOW).then_some("hot");
            let row = Row::new(
                Table::TemplateNames,
                vec![
                    Value::text(owner),
                    Value::text(name),
                    Value::opt_text(level),
                    Value::Int(0),
                    Value::Int(0),
                    Value::Int(version),
                    Value::text(&request.artifact_id),
                    Value::Null,
                    Value::Int(stamp),
                ],
            )?;
            tx.insert(&row)?;
            Name::of(row)?
        }
    };
    let version = Version { version, body };
    if let Some(startup) = &request.startup {
        put_startup(tx, &mut named, &version, startup)?;
    }
    named.save(tx)?;
    let mut record = record_of(tx, &named, &version)?;
    record.created = true;
    Ok(Registered {
        record,
        created: true,
    })
}

/// Records `startup` as the checkpoint its node class starts `version` from, in place of the one
/// the class had, and settles which of the name's checkpoints its versions hold. The caller has
/// taken the name's row, and saves it.
fn put_startup(
    tx: &mut dyn Tx,
    name: &mut Name,
    version: &Version,
    startup: &TemplateStartup,
) -> Result<()> {
    let Some(artifact) = artifacts::load(tx, &startup.artifact_id, Lock::Share, false)? else {
        return refuse(
            Refusal::NotFound,
            format!("no startup checkpoint {}", startup.artifact_id),
        );
    };
    if artifact.record.tenant_id != name.owner || artifact.record.kind != ArtifactKind::Snapshot {
        return refuse(
            Refusal::InvalidRequest,
            "a startup checkpoint is a snapshot of the template's owner",
        );
    }
    if artifact.state != "ready" {
        return refuse(
            Refusal::LifecycleConflict,
            "the startup checkpoint is not ready",
        );
    }
    let class = class_key(&startup.class)?;
    let of_version = [Cond::Eq("template", Value::text(version.artifact()))];
    let rows = tx.select(&Select::from(Table::TemplateStartups).when(of_version[0].clone()))?;
    let mut existing = None;
    for row in &rows {
        if row.text("node_class")? == class {
            existing = Some(row.text("artifact_id")?.to_owned());
        }
    }
    if existing.is_none() && rows.len() >= STARTUPS_MAX {
        return refuse(
            Refusal::LifecycleConflict,
            format!("a version holds at most {STARTUPS_MAX} startup checkpoints"),
        );
    }
    let made_by = match startup.producer {
        agentrun_internal_api::models::TemplateStartupProducer::Source => "source_capture",
        agentrun_internal_api::models::TemplateStartupProducer::Start => "boot",
    };
    let row = Row::new(
        Table::TemplateStartups,
        vec![
            Value::text(&name.owner),
            Value::text(&name.name),
            Value::Int(version.version),
            Value::text(&class),
            Value::text(version.artifact()),
            Value::text(&startup.artifact_id),
            Value::text(made_by),
            Value::text(to_json("template startup", startup)?),
        ],
    )?;
    if existing.is_some() {
        tx.update(&row)?;
    } else {
        tx.insert(&row)?;
    }
    settle_ready(tx, name)?;
    // The row names the new checkpoint before the old one goes, or the release of the old one
    // would take the row with it.
    if let Some(old) = existing.filter(|old| *old != startup.artifact_id) {
        let holder = startup_holder(&name.owner, &name.name, version.version, &class);
        artifacts::drop_ref(tx, &old, &holder)?;
        artifacts::release_if_unreferenced(tx, &old)?;
    }
    Ok(())
}

/// Names the highest version with a startup checkpoint, which a restore of the name resolves to:
/// it holds its checkpoints, and the version that was named before lets go of its own. A checkpoint
/// let go stays ready: a restore that pins its version still takes it, and it is its owner's to
/// delete.
fn settle_ready(tx: &mut dyn Tx, name: &mut Name) -> Result<()> {
    let mut select = Select::from(Table::TemplateStartups)
        .desc("version")
        .limit(1);
    select.filter = name.rows();
    let Some(highest) = tx.select(&select)?.first().cloned() else {
        return Ok(());
    };
    let highest = highest.text("template")?.to_owned();
    let before = name.resolved(WarmTemplateKind::ReadySnapshot)?;
    let let_go = before.filter(|b| *b != highest).map(str::to_owned);
    for (template, hold) in
        std::iter::once((&highest, true)).chain(let_go.iter().map(|t| (t, false)))
    {
        let rows = tx.select(
            &Select::from(Table::TemplateStartups)
                .when(Cond::Eq("template", Value::text(template))),
        )?;
        for row in &rows {
            let checkpoint = row.text("artifact_id")?;
            let holder = startup_holder(
                &name.owner,
                &name.name,
                row.int("version")?,
                row.text("node_class")?,
            );
            if hold {
                artifacts::add_ref(tx, checkpoint, &holder, artifacts::refs::TEMPLATE_STARTUP)?;
            } else {
                artifacts::drop_ref(tx, checkpoint, &holder)?;
            }
        }
    }
    name.row.set("ready", highest.as_str())
}

/// Records a template version's startup checkpoint for one node class; a later checkpoint of the
/// class replaces it.
pub fn record_startup(
    tx: &mut dyn Tx,
    request: &StoreTemplateStartupRecord,
) -> Result<StoreTemplateRecord> {
    let missing = || {
        refuse(
            Refusal::NotFound,
            format!("no template version of {}", request.template),
        )
    };
    let found = |tx: &mut dyn Tx| {
        versions_of(tx, vec![Value::text(&request.template)])
            .map(|mut found| found.remove(&request.template))
    };
    let Some(version) = found(tx)? else {
        return missing();
    };
    let of = &version.body.record;
    if of.owner != request.owner {
        return missing();
    }
    let Some(mut name) = Name::load(tx, &of.owner, &of.name, Lock::Update)? else {
        return missing();
    };
    // The name's row is what a delete of a version takes: the version is read again behind it.
    let Some(version) = version_of(tx, &name.owner, &name.name, version.version)? else {
        return missing();
    };
    put_startup(tx, &mut name, &version, &request.startup)?;
    name.save(tx)?;
    record_of(tx, &name, &version)
}

/// The version of a template a reader's read answers, or none: the version named, else the latest
/// or the highest one with a startup checkpoint, as `kind` says.
fn find(
    tx: &mut dyn Tx,
    reader: Option<&str>,
    owner: &str,
    name: &str,
    version: Option<i64>,
    kind: WarmTemplateKind,
) -> Result<Option<StoreTemplateRecord>> {
    let Some(name) = Name::load(tx, owner, name, Lock::None)? else {
        return Ok(None);
    };
    let found = match version {
        None => newest(tx, &name, reader, kind)?,
        Some(version) => version_of(tx, &name.owner, &name.name, version)?
            .filter(|v| reader.is_none_or(|r| readable(&v.body, r))),
    };
    let Some(found) = found else {
        return Ok(None);
    };
    if version.is_some() && kind == WarmTemplateKind::ReadySnapshot && !has_startup(tx, &found)? {
        return Ok(None);
    }
    record_of(tx, &name, &found).map(Some)
}

/// One version of a template as a reader may see it: the version named, else the latest, or the
/// highest with a startup checkpoint.
pub fn read(
    tx: &mut dyn Tx,
    reader: Option<&str>,
    owner: &str,
    name: &str,
    version: Option<i64>,
    kind: WarmTemplateKind,
) -> Result<StoreTemplateRecord> {
    match find(tx, reader, owner, name, version, kind)? {
        Some(record) => Ok(record),
        None => refuse(Refusal::NotFound, format!("no template {owner}/{name}")),
    }
}

/// The versions of a template a reader may read, oldest first.
pub fn versions(
    tx: &mut dyn Tx,
    reader: Option<&str>,
    owner: &str,
    name: &str,
    after: Option<i64>,
    limit: i64,
) -> Result<StoreTemplatePage> {
    let Some(name) = Name::load(tx, owner, name, Lock::None)? else {
        return Ok(StoreTemplatePage {
            templates: Vec::new(),
            next: None,
        });
    };
    let audiences = match reader.filter(|r| *r != name.owner) {
        Some(reader) => audiences("artifact_id", reader).to_vec(),
        None => vec![Vec::new()],
    };
    // A version may be published and granted at once: the pages of the two merge by number.
    let mut page = BTreeMap::new();
    for audience in audiences {
        let mut select = Select::from(Table::Templates)
            .asc("version")
            .limit(limit + 1);
        select.filter = name.rows();
        select
            .filter
            .push(Cond::Gt("version", Value::Int(after.unwrap_or(0))));
        select.filter.push(Cond::IsNull("deleted_at"));
        select.filter.extend(audience);
        for row in tx.select(&select)? {
            page.insert(row.int("version")?, Version::of(&row)?);
        }
    }
    let more = page.len() as i64 > limit;
    let page: Vec<(&Name, &Version)> = page
        .values()
        .take(usize::try_from(limit).unwrap_or(0))
        .map(|v| (&name, v))
        .collect();
    let next = page
        .last()
        .filter(|_| more)
        .map(|(_, v)| v.version.to_string());
    Ok(StoreTemplatePage {
        templates: records(tx, &page)?,
        next,
    })
}

/// One page of an owner's names, by name, each at its latest version.
pub fn list(
    tx: &mut dyn Tx,
    owner: &str,
    after: Option<&str>,
    limit: i64,
) -> Result<StoreTemplatePage> {
    let mut select = Select::from(Table::TemplateNames)
        .when(Cond::Eq("owner", Value::text(owner)))
        .asc("name")
        .limit(limit + 1);
    if let Some(after) = after {
        select = select.when(Cond::Gt("name", Value::text(after)));
    }
    let (names, more) = names(tx, &select, limit)?;
    let versions = resolved(tx, &names, &[WarmTemplateKind::Latest])?;
    let page = latest_of(&names, &versions)?;
    Ok(StoreTemplatePage {
        templates: records(tx, &page)?,
        next: names.last().filter(|_| more).map(|n| n.name.clone()),
    })
}

/// The names a select of at most `limit` and one more finds, and whether there was one more.
fn names(tx: &mut dyn Tx, select: &Select, limit: i64) -> Result<(Vec<Name>, bool)> {
    let limit = usize::try_from(limit).unwrap_or(0);
    let rows = tx.select(select)?;
    let more = rows.len() > limit;
    let names = rows
        .into_iter()
        .take(limit)
        .map(Name::of)
        .collect::<Result<_>>()?;
    Ok((names, more))
}

/// The versions the reads of these kinds resolve to, of each of these names, by artifact.
fn resolved(
    tx: &mut dyn Tx,
    names: &[Name],
    kinds: &[WarmTemplateKind],
) -> Result<HashMap<String, Version>> {
    let mut wanted = BTreeSet::new();
    for name in names {
        for kind in kinds {
            wanted.extend(name.resolved(*kind)?.map(Value::text));
        }
    }
    versions_of(tx, wanted.into_iter().collect())
}

/// The version a read of `kind` resolves to, among those [`resolved`] found; `None` for a name
/// that has none of the kind.
fn version_in<'a>(
    versions: &'a HashMap<String, Version>,
    name: &Name,
    kind: WarmTemplateKind,
) -> Result<Option<&'a Version>> {
    let Some(artifact) = name.resolved(kind)? else {
        return Ok(None);
    };
    match versions.get(artifact) {
        Some(version) => Ok(Some(version)),
        None => crate::error::invariant("template name", "it names a version that is not there"),
    }
}

/// Each of these names with its latest version, among those [`resolved`] found.
fn latest_of<'a>(
    names: &'a [Name],
    versions: &'a HashMap<String, Version>,
) -> Result<Vec<(&'a Name, &'a Version)>> {
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        out.extend(version_in(versions, name, WarmTemplateKind::Latest)?.map(|v| (name, v)));
    }
    Ok(out)
}

/// The catalog's entries of these names: the latest version of each, and the highest with a
/// startup checkpoint.
fn entries(tx: &mut dyn Tx, names: &[Name]) -> Result<Vec<TemplateCatalogEntry>> {
    let kinds = [WarmTemplateKind::Latest, WarmTemplateKind::ReadySnapshot];
    let versions = resolved(tx, names, &kinds)?;
    let mut wanted = Vec::with_capacity(names.len() * 2);
    for name in names {
        for kind in kinds {
            wanted.extend(version_in(&versions, name, kind)?.map(|v| (name, v)));
        }
    }
    let records = records(tx, &wanted)?;
    let mut views =
        wanted
            .iter()
            .zip(records)
            .map(|((_, version), record)| TemplateCatalogVersion {
                published: version.body.published,
                grants: version.body.grants.clone(),
                ready: !record.startups.is_empty(),
                record,
            });
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let ready = name.resolved(WarmTemplateKind::ReadySnapshot)?.is_some();
        let Some(latest) = views.next() else { break };
        out.push(TemplateCatalogEntry {
            owner: name.owner.clone(),
            name: name.name.clone(),
            latest,
            ready_snapshot: if ready { views.next() } else { None },
        });
    }
    Ok(out)
}

/// One page of the template catalog, under the generation at the read.
pub fn catalog(tx: &mut dyn Tx, after: Option<&str>, limit: i64) -> Result<TemplateCatalogPage> {
    let horizon = tx.horizon()?;
    let generation = generation(tx, horizon)?;
    let limit = limit.min(CATALOG_PAGE);
    let mut select = Select::from(Table::TemplateNames)
        .asc("owner")
        .asc("name")
        .limit(limit + 1);
    if let Some((owner, name)) = after.and_then(|a| a.split_once('/')) {
        select = select.when(Cond::After(
            &["owner", "name"],
            vec![Value::text(owner), Value::text(name)],
        ));
    }
    let (names, more) = names(tx, &select, limit)?;
    Ok(TemplateCatalogPage {
        generation: u64::try_from(generation).unwrap_or(0),
        entries: entries(tx, &names)?,
        next: names
            .last()
            .filter(|_| more)
            .map(|n| format!("{}/{}", n.owner, n.name)),
    })
}

/// The entries of the names written after `since`, at or below the horizon.
pub fn changes(tx: &mut dyn Tx, since: i64) -> Result<TemplateCatalogChanges> {
    let horizon = tx.horizon()?;
    let generation = generation(tx, horizon)?;
    let select = Select::from(Table::TemplateNames)
        .when(Cond::Gt("stamp", Value::Int(since)))
        .when(Cond::Le("stamp", Value::Int(horizon)))
        .asc("stamp")
        .limit(CHANGES_MAX + 1);
    let (names, more) = names(tx, &select, CHANGES_MAX)?;
    Ok(TemplateCatalogChanges {
        generation: u64::try_from(generation).unwrap_or(0),
        entries: entries(tx, &names)?,
        complete: !more,
    })
}

/// Every template nodes are asked to hold, at its name's level.
pub fn distributed(tx: &mut dyn Tx) -> Result<StoreDistributedTemplates> {
    let select = Select::from(Table::TemplateNames)
        .when(Cond::NotNull("distribution_level"))
        .asc("owner")
        .asc("name")
        .limit(DISTRIBUTED_MAX);
    let (names, _) = names(tx, &select, DISTRIBUTED_MAX)?;
    let versions = resolved(tx, &names, &[WarmTemplateKind::Latest])?;
    let mut out = Vec::new();
    for record in records(tx, &latest_of(&names, &versions)?)? {
        let Some(level) = record.distribution else {
            continue;
        };
        let mut startups = Vec::new();
        for a in &record.startup_artifacts {
            if a.state != ArtifactState::Ready {
                continue;
            }
            startups.push(RegisteredStartupRef {
                artifact_id: a.artifact_id.clone(),
                manifest_digest: a.manifest_digest.clone().unwrap_or_default(),
                compatibility_fingerprint: a.compatibility_fingerprint.clone().unwrap_or_default(),
                cpu_template: a.cpu_template.clone().unwrap_or_default(),
                restore_format: a.restore_format.clone().unwrap_or_default(),
                agent_wire: a.agent_wire.clone().unwrap_or_default(),
                boot_fingerprint: a.boot_fingerprint.clone().unwrap_or_default(),
                vcpus: a.vcpus.unwrap_or(1),
                mem_mib: a.mem_mib.unwrap_or(1),
                disk_mib: a.disk_mib.unwrap_or(1),
                ready_revision: a.ready_revision.unwrap_or(1),
                object_url: a.durable_locations.first().cloned().unwrap_or_default(),
                memory_chain: a.memory_chain.clone(),
                rootfs_chain: a.rootfs_chain.clone(),
            });
        }
        out.push(RegisteredTemplateRef {
            runtime: record.runtime.clone(),
            artifact_id: record.artifact_id.clone(),
            manifest_digest: record.manifest_digest.clone(),
            origin: record.origin.clone(),
            backend: record.backend,
            startups,
            level,
            flat_disk: record.flat_disk,
            flat_memory: record.flat_memory,
            tools: record.tools.as_ref().map(|t| t.image.clone()),
            kernel: record.tools.as_ref().and_then(|t| t.kernel.clone()),
            durable_location: record.durable_location.clone(),
            copies: record.copies.clone(),
            lower_manifests: record.lower_manifests.clone(),
        });
    }
    Ok(StoreDistributedTemplates { templates: out })
}

/// Asks nodes to hold a name's latest version at a level, or stops asking. A settled form is
/// refused at a level that does not hold what it is made from: a laid-out disk below `disk`,
/// flat memory below `full`.
pub fn distribute(
    tx: &mut dyn Tx,
    owner: &str,
    name: &str,
    request: &StoreTemplateDistribution,
) -> Result<StoreTemplateRecord> {
    if request.flat_disk
        && !matches!(
            request.distribution,
            Some(DistributionLevel::Disk | DistributionLevel::Full)
        )
    {
        return refuse(
            Refusal::InvalidRequest,
            "a laid-out disk is asked only at the disk and full levels, which hold every layer it \
             is laid out from",
        );
    }
    if request.flat_memory && !matches!(request.distribution, Some(DistributionLevel::Full)) {
        return refuse(
            Refusal::InvalidRequest,
            "flat memory is asked only at the full level, which holds every generation of the \
             memory a flat image is decoded from",
        );
    }
    if request.reader != owner {
        return refuse(Refusal::NotFound, format!("no template {owner}/{name}"));
    }
    let Some(mut held) = Name::load(tx, owner, name, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no template {owner}/{name}"));
    };
    if let Some(level) = request.distribution {
        if held.level()?.is_none() {
            let distributed =
                tx.count(Table::TemplateNames, &[Cond::NotNull("distribution_level")])?;
            if distributed >= DISTRIBUTED_MAX {
                return refuse(
                    Refusal::QuotaExceeded,
                    format!("the cell distributes at most {DISTRIBUTED_MAX} templates"),
                );
            }
        }
        held.row.set("distribution_level", level_text(level))?;
    } else {
        held.row.set("distribution_level", Value::Null)?;
    }
    held.row.set("flat_disk", request.flat_disk)?;
    held.row.set("flat_memory", request.flat_memory)?;
    held.save(tx)?;
    read(tx, Some(owner), owner, name, None, WarmTemplateKind::Latest)
}

/// Deletes one superseded version. The latest version and the version a startup restore resolves
/// to are refused. The row stays, so a repeated delete answers as the first; its number is never
/// used again in any case.
pub fn delete(
    tx: &mut dyn Tx,
    owner: &str,
    name: &str,
    version: i64,
) -> Result<StoreTemplateRecord> {
    let Some(mut held) = Name::load(tx, owner, name, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no template {owner}/{name}"));
    };
    let key = [Value::text(owner), Value::text(name), Value::Int(version)];
    let Some(mut row) = tx.get(Table::Templates, &key, Lock::Update)? else {
        return refuse(
            Refusal::NotFound,
            format!("no version {version} of {owner}/{name}"),
        );
    };
    let deleted = Version::of(&row)?;
    let answer = record_of(tx, &held, &deleted)?;
    if row.opt_int("deleted_at")?.is_some() {
        return Ok(answer);
    }
    for kind in [WarmTemplateKind::Latest, WarmTemplateKind::ReadySnapshot] {
        if held.resolved(kind)? == Some(deleted.artifact()) {
            return refuse(
                Refusal::LifecycleConflict,
                "the latest version and the version a startup restore resolves to are held",
            );
        }
    }
    row.set("deleted_at", tx.now_ms()?)?;
    tx.update(&row)?;
    tx.delete_where(
        Table::TemplateStartups,
        &[Cond::Eq("template", Value::text(deleted.artifact()))],
    )?;
    let holder = version_holder(owner, name, version);
    artifacts::drop_ref(tx, deleted.artifact(), &holder)?;
    artifacts::release_if_unreferenced(tx, deleted.artifact())?;
    held.save(tx)?;
    Ok(answer)
}

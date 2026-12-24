//! Templates: registration of versions and their tools pins, reads under the access rule, startup
//! checkpoints per node class, distribution, deletes, and the template catalog with its marks.
//!
//! Every write that can change a name's catalog entry marks the name with its transaction's stamp,
//! in the same transaction.

use std::collections::{BTreeSet, HashMap};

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

/// Marks a name with this transaction's stamp.
pub fn mark(tx: &mut dyn Tx, owner: &str, name: &str) -> Result<()> {
    let stamp = tx.stamp()?;
    let key = [Value::text(owner), Value::text(name)];
    let row = Row::new(
        Table::TemplateCatalogMarks,
        vec![key[0].clone(), key[1].clone(), Value::Int(stamp)],
    )?;
    if tx
        .get(Table::TemplateCatalogMarks, &key, Lock::Update)?
        .is_some()
    {
        tx.update(&row)?;
    } else {
        tx.insert(&row)?;
    }
    Ok(())
}

/// The template generation: the highest catalog mark at or below the horizon.
pub fn generation(tx: &mut dyn Tx, horizon: i64) -> Result<i64> {
    Ok(tx
        .max(
            Table::TemplateCatalogMarks,
            "stamp",
            &[Cond::Le("stamp", Value::Int(horizon))],
        )?
        .unwrap_or(0))
}

/// Splits `owner/name[@N]`.
fn parse_reference(reference: &str) -> Option<(&str, &str, Option<i64>)> {
    let (owner, rest) = reference.split_once('/')?;
    match rest.split_once('@') {
        Some((name, version)) => Some((owner, name, Some(version.parse().ok()?))),
        None => Some((owner, rest, None)),
    }
}

/// The catalog mark of the name a template reference names, at or below the horizon.
pub fn mark_of_reference(tx: &mut dyn Tx, reference: &str, horizon: i64) -> Result<Option<i64>> {
    let Some((owner, name, _)) = parse_reference(reference) else {
        return Ok(None);
    };
    let row = tx.get(
        Table::TemplateCatalogMarks,
        &[Value::text(owner), Value::text(name)],
        Lock::None,
    )?;
    Ok(row
        .map(|r| r.int("stamp"))
        .transpose()?
        .filter(|s| *s <= horizon))
}

struct Version {
    version: i64,
    body: VersionBody,
}

fn versions_of(tx: &mut dyn Tx, owner: &str, name: &str, lock: Lock) -> Result<Vec<Version>> {
    tx.select(
        &Select::from(Table::Templates)
            .when(Cond::Eq("owner", Value::text(owner)))
            .when(Cond::Eq("name", Value::text(name)))
            .asc("version")
            .lock(lock),
    )?
    .iter()
    .map(|row| {
        Ok(Version {
            version: row.int("version")?,
            body: from_json("template", row.text("body")?)?,
        })
    })
    .collect()
}

fn readable(body: &VersionBody, reader: &str) -> bool {
    body.record.owner == reader || body.published || body.grants.iter().any(|g| g == reader)
}

fn artifact_ready(tx: &mut dyn Tx, artifact_id: &str) -> Result<bool> {
    Ok(tx
        .get(Table::Artifacts, &[Value::text(artifact_id)], Lock::None)?
        .map(|r| r.text("state").map(|s| s == "ready"))
        .transpose()?
        .unwrap_or(false))
}

/// The version's record as a read answers it: its name's distribution and its startups.
fn complete(tx: &mut dyn Tx, v: &Version) -> Result<StoreTemplateRecord> {
    let mut record = v.body.record.clone();
    let owner = record.owner.clone();
    let name = record.name.clone();
    if let Some(row) = tx.get(
        Table::TemplateNames,
        &[Value::text(&owner), Value::text(&name)],
        Lock::None,
    )? {
        record.distribution = row
            .opt_text("distribution_level")?
            .map(level_of)
            .transpose()?;
        record.flat_disk = row.int("flat_disk")? != 0;
        record.flat_memory = row.int("flat_memory")? != 0;
    }
    let startups = tx.select(
        &Select::from(Table::TemplateStartups)
            .when(Cond::Eq("owner", Value::text(&owner)))
            .when(Cond::Eq("name", Value::text(&name)))
            .when(Cond::Eq("version", Value::Int(v.version)))
            .asc("node_class"),
    )?;
    record.startups = Vec::new();
    record.startup_artifacts = Vec::new();
    for row in startups {
        let startup: TemplateStartup = from_json("template startup", row.text("body")?)?;
        if let Some(a) = artifacts::load(tx, &startup.artifact_id, Lock::None, false)? {
            record.startup_artifacts.push(a.record);
        }
        record.startups.push(startup);
    }
    Ok(record)
}

fn has_ready_startup(tx: &mut dyn Tx, owner: &str, name: &str, version: i64) -> Result<bool> {
    let rows = tx.select(
        &Select::from(Table::TemplateStartups)
            .when(Cond::Eq("owner", Value::text(owner)))
            .when(Cond::Eq("name", Value::text(name)))
            .when(Cond::Eq("version", Value::Int(version))),
    )?;
    for row in rows {
        if artifact_ready(tx, row.text("artifact_id")?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The latest version a reader may read, and the highest version with a ready startup
/// checkpoint the reader may read.
fn resolve(
    tx: &mut dyn Tx,
    reader: Option<&str>,
    owner: &str,
    name: &str,
) -> Result<(Option<Version>, Option<Version>)> {
    let versions = versions_of(tx, owner, name, Lock::None)?;
    let mut latest = None;
    let mut snapshot = None;
    for v in versions.into_iter().rev() {
        if reader.is_some_and(|r| !readable(&v.body, r)) {
            continue;
        }
        if !artifact_ready(tx, &v.body.record.artifact_id)? {
            continue;
        }
        let ready = snapshot.is_none() && has_ready_startup(tx, owner, name, v.version)?;
        if latest.is_none() {
            latest = Some(Version {
                version: v.version,
                body: v.body.clone(),
            });
        }
        if ready {
            snapshot = Some(v);
        }
        if latest.is_some() && snapshot.is_some() {
            break;
        }
    }
    Ok((latest, snapshot))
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
    if let Some(n) = version {
        let found = versions_of(tx, owner, name, Lock::None)?
            .into_iter()
            .find(|v| v.version == n);
        let Some(v) = found else { return Ok(None) };
        if !readable(&v.body, tenant) || !artifact_ready(tx, &v.body.record.artifact_id)? {
            return Ok(None);
        }
        if kind == WarmTemplateKind::ReadySnapshot && !has_ready_startup(tx, owner, name, n)? {
            return Ok(None);
        }
        return complete(tx, &v).map(Some);
    }
    let (latest, snapshot) = resolve(tx, Some(tenant), owner, name)?;
    let chosen = match kind {
        WarmTemplateKind::Latest => latest,
        WarmTemplateKind::ReadySnapshot => snapshot,
    };
    chosen.map(|v| complete(tx, &v)).transpose()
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
    let name_key = [Value::text(owner), Value::text(name)];
    let name_row = tx.get(Table::TemplateNames, &name_key, Lock::Update)?;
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
    let versions = versions_of(tx, owner, name, Lock::Update)?;
    let rows = tx.select(
        &Select::from(Table::Templates)
            .when(Cond::Eq("owner", Value::text(owner)))
            .when(Cond::Eq("name", Value::text(name)))
            .when(Cond::Eq("content_key", Value::text(&key))),
    )?;
    if let Some(row) = rows.first() {
        let version = row.int("version")?;
        if let Some(v) = versions.iter().find(|v| v.version == version) {
            let mut record = complete(tx, v)?;
            record.created = false;
            return Ok(Registered {
                record,
                created: false,
            });
        }
    }
    let names: BTreeSet<String> = request.object_digests.iter().cloned().collect();
    check_objects(request)?;
    if let Some(name) = artifacts::first_unreadable(tx, &names, owner)? {
        return refuse(
            Refusal::Forbidden,
            format!("object {name} belongs only to artifacts the owner may not read"),
        );
    }
    let version = versions.last().map_or(1, |v| v.version + 1);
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
            Value::text(to_json("template", &body)?),
        ],
    )?)?;
    if name_row.is_none() {
        let distributed = tx.count(Table::TemplateNames, &[Cond::NotNull("distribution_level")])?;
        let level = (distributed < DISTRIBUTED_DEFAULT_BELOW).then_some("hot");
        tx.insert(&Row::new(
            Table::TemplateNames,
            vec![
                name_key[0].clone(),
                name_key[1].clone(),
                Value::opt_text(level),
                Value::Int(0),
                Value::Int(0),
            ],
        )?)?;
    }
    if let Some(startup) = &request.startup {
        put_startup(tx, owner, name, version, startup)?;
        hold_startups(tx, owner, name)?;
    }
    mark(tx, owner, name)?;
    let v = Version { version, body };
    let mut record = complete(tx, &v)?;
    record.created = true;
    Ok(Registered {
        record,
        created: true,
    })
}

fn put_startup(
    tx: &mut dyn Tx,
    owner: &str,
    name: &str,
    version: i64,
    startup: &TemplateStartup,
) -> Result<()> {
    let Some(artifact) = artifacts::load(tx, &startup.artifact_id, Lock::Share, false)? else {
        return refuse(
            Refusal::NotFound,
            format!("no startup checkpoint {}", startup.artifact_id),
        );
    };
    if artifact.record.tenant_id != owner || artifact.record.kind != ArtifactKind::Snapshot {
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
    let key = [
        Value::text(owner),
        Value::text(name),
        Value::Int(version),
        Value::text(&class),
    ];
    let existing = tx.get(Table::TemplateStartups, &key, Lock::Update)?;
    if existing.is_none() {
        let held = tx.count(
            Table::TemplateStartups,
            &[
                Cond::Eq("owner", Value::text(owner)),
                Cond::Eq("name", Value::text(name)),
                Cond::Eq("version", Value::Int(version)),
            ],
        )?;
        if held >= STARTUPS_MAX as i64 {
            return refuse(
                Refusal::LifecycleConflict,
                format!("a version holds at most {STARTUPS_MAX} startup checkpoints"),
            );
        }
    }
    let holder = startup_holder(owner, name, version, &class);
    if let Some(old) = &existing {
        let old_artifact = old.text("artifact_id")?.to_owned();
        if old_artifact != startup.artifact_id {
            artifacts::drop_ref(tx, &old_artifact, &holder)?;
            artifacts::release_if_unreferenced(tx, &old_artifact)?;
        }
    }
    artifacts::add_ref(
        tx,
        &startup.artifact_id,
        &holder,
        artifacts::refs::TEMPLATE_STARTUP,
    )?;
    let made_by = match startup.producer {
        agentrun_internal_api::models::TemplateStartupProducer::Source => "source_capture",
        agentrun_internal_api::models::TemplateStartupProducer::Start => "boot",
    };
    let row = Row::new(
        Table::TemplateStartups,
        vec![
            key[0].clone(),
            key[1].clone(),
            key[2].clone(),
            key[3].clone(),
            Value::text(&startup.artifact_id),
            Value::text("ready"),
            Value::text(made_by),
            Value::text(to_json("template startup", startup)?),
        ],
    )?;
    if existing.is_some() {
        tx.update(&row)?;
    } else {
        tx.insert(&row)?;
    }
    Ok(())
}

/// Holds the startup checkpoints a restore of the name resolves to, those of its highest version
/// with a ready one, and lets go of every other version's. A checkpoint let go stays ready: a
/// restore that pins its version still takes it, and it is its owner's to delete.
fn hold_startups(tx: &mut dyn Tx, owner: &str, name: &str) -> Result<()> {
    let resolved = resolve(tx, None, owner, name)?.1.map(|v| v.version);
    let rows = tx.select(
        &Select::from(Table::TemplateStartups)
            .when(Cond::Eq("owner", Value::text(owner)))
            .when(Cond::Eq("name", Value::text(name))),
    )?;
    for row in &rows {
        let version = row.int("version")?;
        let artifact = row.text("artifact_id")?;
        let holder = startup_holder(owner, name, version, row.text("node_class")?);
        if resolved != Some(version) {
            artifacts::drop_ref(tx, artifact, &holder)?;
        } else if artifact_ready(tx, artifact)? {
            artifacts::add_ref(tx, artifact, &holder, artifacts::refs::TEMPLATE_STARTUP)?;
        }
    }
    Ok(())
}

/// Records a template version's startup checkpoint for one node class; a later checkpoint of the
/// class replaces it.
pub fn record_startup(
    tx: &mut dyn Tx,
    request: &StoreTemplateStartupRecord,
) -> Result<StoreTemplateRecord> {
    let rows = tx.select(
        &Select::from(Table::Templates)
            .when(Cond::Eq("artifact_id", Value::text(&request.template)))
            .lock(Lock::Share),
    )?;
    let Some(row) = rows.first() else {
        return refuse(
            Refusal::NotFound,
            format!("no template version of {}", request.template),
        );
    };
    let owner = row.text("owner")?.to_owned();
    let name = row.text("name")?.to_owned();
    let version = row.int("version")?;
    if owner != request.owner {
        return refuse(
            Refusal::NotFound,
            format!("no template version of {}", request.template),
        );
    }
    tx.get(
        Table::TemplateNames,
        &[Value::text(&owner), Value::text(&name)],
        Lock::Update,
    )?;
    put_startup(tx, &owner, &name, version, &request.startup)?;
    hold_startups(tx, &owner, &name)?;
    mark(tx, &owner, &name)?;
    let body: VersionBody = from_json("template", row.text("body")?)?;
    complete(tx, &Version { version, body })
}

/// One version of a template as a reader may see it: the version named, else the latest.
pub fn read(
    tx: &mut dyn Tx,
    reader: Option<&str>,
    owner: &str,
    name: &str,
    version: Option<i64>,
) -> Result<StoreTemplateRecord> {
    let missing = || refuse(Refusal::NotFound, format!("no template {owner}/{name}"));
    match version {
        Some(n) => {
            let found = versions_of(tx, owner, name, Lock::None)?
                .into_iter()
                .find(|v| v.version == n);
            let Some(v) = found else { return missing() };
            if reader.is_some_and(|r| !readable(&v.body, r)) {
                return missing();
            }
            // A deleted version keeps its row for its number alone.
            if !artifact_ready(tx, &v.body.record.artifact_id)? {
                return missing();
            }
            complete(tx, &v)
        }
        None => match resolve(tx, reader, owner, name)?.0 {
            Some(v) => complete(tx, &v),
            None => missing(),
        },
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
    let mut out = Vec::new();
    let mut next = None;
    for v in versions_of(tx, owner, name, Lock::None)? {
        if after.is_some_and(|a| v.version <= a) {
            continue;
        }
        if reader.is_some_and(|r| !readable(&v.body, r)) {
            continue;
        }
        // A deleted version keeps its row for its number alone.
        if !artifact_ready(tx, &v.body.record.artifact_id)? {
            continue;
        }
        if out.len() as i64 >= limit {
            next = out
                .last()
                .map(|r: &StoreTemplateRecord| r.version.to_string());
            break;
        }
        out.push(complete(tx, &v)?);
    }
    Ok(StoreTemplatePage {
        templates: out,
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
    let rows = tx.select(&select)?;
    let mut out = Vec::new();
    let mut next = None;
    for row in &rows {
        if out.len() as i64 >= limit {
            next = out.last().map(|r: &StoreTemplateRecord| r.name.clone());
            break;
        }
        let name = row.text("name")?.to_owned();
        if let Some(v) = versions_of(tx, owner, &name, Lock::None)?.pop() {
            out.push(complete(tx, &v)?);
        }
    }
    Ok(StoreTemplatePage {
        templates: out,
        next,
    })
}

fn catalog_version(tx: &mut dyn Tx, v: &Version, ready: bool) -> Result<TemplateCatalogVersion> {
    Ok(TemplateCatalogVersion {
        record: complete(tx, v)?,
        published: v.body.published,
        grants: v.body.grants.clone(),
        ready,
    })
}

fn entry(tx: &mut dyn Tx, owner: &str, name: &str) -> Result<Option<TemplateCatalogEntry>> {
    let (latest, snapshot) = resolve(tx, None, owner, name)?;
    let Some(latest) = latest else {
        return Ok(None);
    };
    let latest_ready = has_ready_startup(tx, owner, name, latest.version)?;
    let latest_view = catalog_version(tx, &latest, latest_ready)?;
    let ready_snapshot = snapshot
        .map(|s| catalog_version(tx, &s, true))
        .transpose()?;
    Ok(Some(TemplateCatalogEntry {
        owner: owner.to_owned(),
        name: name.to_owned(),
        latest: latest_view,
        ready_snapshot,
    }))
}

/// One page of the template catalog, under the generation at the read.
pub fn catalog(tx: &mut dyn Tx, after: Option<&str>, limit: i64) -> Result<TemplateCatalogPage> {
    let horizon = tx.horizon()?;
    let generation = generation(tx, horizon)?;
    let limit = limit.min(CATALOG_PAGE);
    let mut select = Select::from(Table::TemplateNames).asc("owner").asc("name");
    let after_pair = after
        .and_then(|a| a.split_once('/'))
        .map(|(o, n)| (o.to_owned(), n.to_owned()));
    if let Some((owner, _)) = &after_pair {
        select = select.when(Cond::Ge("owner", Value::text(owner)));
    }
    let rows = tx.select(&select)?;
    let mut entries = Vec::new();
    let mut next = None;
    for row in &rows {
        let owner = row.text("owner")?.to_owned();
        let name = row.text("name")?.to_owned();
        if let Some((ao, an)) = &after_pair
            && (&owner, &name) <= (ao, an)
        {
            continue;
        }
        if entries.len() as i64 >= limit {
            next = entries
                .last()
                .map(|e: &TemplateCatalogEntry| format!("{}/{}", e.owner, e.name));
            break;
        }
        if let Some(e) = entry(tx, &owner, &name)? {
            entries.push(e);
        }
    }
    Ok(TemplateCatalogPage {
        generation: u64::try_from(generation).unwrap_or(0),
        entries,
        next,
    })
}

/// The entries whose mark is after `since` and at or below the horizon.
pub fn changes(tx: &mut dyn Tx, since: i64) -> Result<TemplateCatalogChanges> {
    let horizon = tx.horizon()?;
    let generation = generation(tx, horizon)?;
    let rows = tx.select(
        &Select::from(Table::TemplateCatalogMarks)
            .when(Cond::Gt("stamp", Value::Int(since)))
            .when(Cond::Le("stamp", Value::Int(horizon)))
            .asc("stamp")
            .limit(CHANGES_MAX + 1),
    )?;
    let complete_answer = rows.len() as i64 <= CHANGES_MAX;
    let mut entries = Vec::new();
    for row in rows
        .iter()
        .take(usize::try_from(CHANGES_MAX).unwrap_or(1024))
    {
        let owner = row.text("owner")?.to_owned();
        let name = row.text("name")?.to_owned();
        if let Some(e) = entry(tx, &owner, &name)? {
            entries.push(e);
        }
    }
    Ok(TemplateCatalogChanges {
        generation: u64::try_from(generation).unwrap_or(0),
        entries,
        complete: complete_answer,
    })
}

/// Every template nodes are asked to hold, at its name's level.
pub fn distributed(tx: &mut dyn Tx) -> Result<StoreDistributedTemplates> {
    let rows = tx.select(
        &Select::from(Table::TemplateNames)
            .when(Cond::NotNull("distribution_level"))
            .asc("owner")
            .asc("name")
            .limit(DISTRIBUTED_MAX),
    )?;
    let mut out = Vec::new();
    for row in &rows {
        let owner = row.text("owner")?.to_owned();
        let name = row.text("name")?.to_owned();
        let flat_disk = row.int("flat_disk")? != 0;
        let flat_memory = row.int("flat_memory")? != 0;
        let Some(level) = row
            .opt_text("distribution_level")?
            .map(level_of)
            .transpose()?
        else {
            continue;
        };
        let Some(latest) = resolve(tx, None, &owner, &name)?.0 else {
            continue;
        };
        let record = complete(tx, &latest)?;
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
            flat_disk,
            flat_memory,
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
    let key = [Value::text(owner), Value::text(name)];
    let Some(mut row) = tx.get(Table::TemplateNames, &key, Lock::Update)? else {
        return refuse(Refusal::NotFound, format!("no template {owner}/{name}"));
    };
    if let Some(level) = request.distribution {
        if row.opt_text("distribution_level")?.is_none() {
            let distributed =
                tx.count(Table::TemplateNames, &[Cond::NotNull("distribution_level")])?;
            if distributed >= DISTRIBUTED_MAX {
                return refuse(
                    Refusal::QuotaExceeded,
                    format!("the cell distributes at most {DISTRIBUTED_MAX} templates"),
                );
            }
        }
        row.set("distribution_level", level_text(level))?;
    } else {
        row.set("distribution_level", Value::Null)?;
    }
    row.set("flat_disk", Value::Int(i64::from(request.flat_disk)))?;
    row.set("flat_memory", Value::Int(i64::from(request.flat_memory)))?;
    tx.update(&row)?;
    mark(tx, owner, name)?;
    read(tx, Some(owner), owner, name, None)
}

/// Deletes one superseded version's artifact. The latest version and the version a startup
/// restore resolves to are refused; the row stays, so its number is never reused.
pub fn delete(
    tx: &mut dyn Tx,
    owner: &str,
    name: &str,
    version: i64,
) -> Result<StoreTemplateRecord> {
    let key = [Value::text(owner), Value::text(name)];
    if tx.get(Table::TemplateNames, &key, Lock::Update)?.is_none() {
        return refuse(Refusal::NotFound, format!("no template {owner}/{name}"));
    }
    let versions = versions_of(tx, owner, name, Lock::Update)?;
    let Some(v) = versions.iter().find(|v| v.version == version) else {
        return refuse(
            Refusal::NotFound,
            format!("no version {version} of {owner}/{name}"),
        );
    };
    let (latest, snapshot) = resolve(tx, None, owner, name)?;
    if latest.as_ref().is_some_and(|l| l.version == version)
        || snapshot.as_ref().is_some_and(|s| s.version == version)
    {
        return refuse(
            Refusal::LifecycleConflict,
            "the latest version and the version a startup restore resolves to are held",
        );
    }
    let artifact_id = v.body.record.artifact_id.clone();
    let record = complete(tx, v)?;
    if artifact_ready(tx, &artifact_id)? {
        artifacts::drop_ref(tx, &artifact_id, &version_holder(owner, name, version))?;
        artifacts::release_if_unreferenced(tx, &artifact_id)?;
    }
    mark(tx, owner, name)?;
    Ok(record)
}

//! Templates: registration of versions and their tools pins, reads under the access rule, startup
//! checkpoints per node class, distribution, deletes, and the template catalog with its marks.
//!
//! A name's row carries what its reads turn on: the artifact of its latest version, that of the
//! highest version with a startup checkpoint, its distribution, and the stamp of the last write
//! that changed any of it. So a read opens one version, however many the name has, and a page of
//! names costs the statements of one name. Every write of a name takes its row first.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    ArtifactKind, ArtifactState, DistributionLevel, InternalArtifactRecord, NodeClass,
    RegisteredStartupRef, RegisteredTemplateRef, StoreDistributedTemplates,
    StoreTemplateDistribution, StoreTemplatePage, StoreTemplateRecord, StoreTemplateRegistration,
    StoreTemplateStartupRecord, TemplateCatalogChanges, TemplateCatalogEntry, TemplateCatalogPage,
    TemplateCatalogVersion, TemplatePublishPlan, TemplateStart, TemplateStartup,
    TemplateStartupProducer, WarmTemplateKind,
};
use agentrun_internal_api::start_vm::start_vm;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{artifacts, copies, from_json, to_json, tools};
use crate::backend::{Cond, Horizon, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, UnprovenSnafu, refuse, tell};
use crate::schema::Table;

/// How a checkpoint's row says that it is the memory of the sandbox its version was made from.
const SOURCE_CAPTURE: &str = "source_capture";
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
    /// The version of another tenant whose bytes this one holds, where not everybody may read
    /// them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shared_from: Option<String>,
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

/// Whether a version starts from `checkpoint`.
pub fn starts_one(tx: &mut dyn Tx, checkpoint: &str) -> Result<bool> {
    Ok(!started_from(tx, checkpoint)?.is_empty())
}

/// The version `artifact`, where it starts from `checkpoint`.
pub fn starting_from(
    tx: &mut dyn Tx,
    artifact: &str,
    checkpoint: &str,
) -> Result<Option<StoreTemplateRecord>> {
    let starts = [
        Cond::Eq("artifact_id", Value::text(checkpoint)),
        Cond::Eq("template", Value::text(artifact)),
    ];
    if tx.count(Table::TemplateStartups, &starts)? == 0 {
        return Ok(None);
    }
    let Some(version) = live(tx, artifact)? else {
        return Ok(None);
    };
    let of = &version.body.record;
    match Name::load(tx, &of.owner, &of.name, Lock::None)? {
        Some(name) => record_of(tx, &name, &version).map(Some),
        None => Ok(None),
    }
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

/// The owner and the name a reference of a registered template holds.
pub fn name_of(reference: &str) -> Option<(&str, &str)> {
    parse_reference(reference).map(|(owner, name, _)| (owner, name))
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

/// The version that `artifact` is; `None` for one its owner deleted.
fn live(tx: &mut dyn Tx, artifact: &str) -> Result<Option<Version>> {
    let of = Select::from(Table::Templates)
        .when(Cond::Eq("artifact_id", Value::text(artifact)))
        .when(Cond::IsNull("deleted_at"));
    tx.select(&of)?.first().map(Version::of).transpose()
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
    agentrun_domain::template_readable(reader, &body.record.owner, body.published, &body.grants)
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
            record.flat_disk = name.row.flag("flat_disk")?;
            record.flat_memory = name.row.flag("flat_memory")?;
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

/// Refuses an audience that the owner's sharing policy does not allow. A tenant without a policy
/// shares nothing.
pub fn sharing_allows(
    tx: &mut dyn Tx,
    owner: &str,
    published: bool,
    grants: &[String],
) -> Result<()> {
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
        tell(
            Refusal::Forbidden,
            "the owner's sharing policy does not allow this audience",
        )
    }
}

/// Whose bytes a version holds that `publisher` makes from `source`: the version of another
/// tenant, unless everybody may read that one. A tenant that was given a version gives it to
/// nobody else, so the readers of the new one must be among the readers of the other.
fn shared_from(
    tx: &mut dyn Tx,
    source: &str,
    publisher: &str,
    published: bool,
    grants: &[String],
) -> Result<Option<String>> {
    let Some(source) = live(tx, source)?.filter(|v| readable(&v.body, publisher)) else {
        return tell(
            Refusal::Forbidden,
            "the publisher may not read the version that the sandbox booted any more",
        );
    };
    // What the publisher made of another tenant's version is that tenant's all the same.
    let from = if source.body.record.owner != publisher {
        Some(source)
    } else if let Some(from) = &source.body.shared_from {
        let live = live(tx, from)?;
        if live.is_none() && !published && grants.is_empty() {
            // Its owner took it back: the publisher keeps what it made, for itself.
            return Ok(Some(from.clone()));
        }
        live
    } else {
        return Ok(None);
    };
    match from {
        Some(from) if from.body.published => Ok(None),
        Some(from) if !published && grants.iter().all(|g| readable(&from.body, g)) => {
            Ok(Some(from.artifact().to_owned()))
        }
        _ => tell(
            Refusal::Forbidden,
            "the version holds the bytes of another tenant's, which not all its readers may read",
        ),
    }
}

/// Refuses a publication that its registration would refuse, before anything is made for it.
pub fn check_publication(
    tx: &mut dyn Tx,
    publisher: &str,
    plan: &TemplatePublishPlan,
) -> Result<()> {
    let published = plan.artifact_id.starts_with("art1-pub-");
    sharing_allows(tx, publisher, published, &plan.grants)?;
    let source = &plan.request.source.artifact_id;
    shared_from(tx, source, publisher, published, &plan.grants).map(drop)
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

/// A start that no node runs would stay a version whose every create fails.
fn check_start(start: &TemplateStart) -> Result<()> {
    let checked = serde_json::to_value(start)
        .and_then(serde_json::from_value)
        .map_err(|e| e.to_string())
        .and_then(|start| agentrun_domain::check_template_start(&start).map_err(|e| e.to_string()));
    match checked {
        Ok(()) => Ok(()),
        Err(message) => refuse(Refusal::InvalidRequest, message),
    }
}

/// The most objects one registration is asked to show.
const PROOFS_MAX: usize = 64;

/// Refuses a registration that names an object the owner may not read and does not bring: who
/// names an object reads its bytes. A copy of its own, which a node read and found to hold the
/// bytes, is as good as a grant. No refusal says that somebody else holds the object.
fn check_held(
    tx: &mut dyn Tx,
    request: &StoreTemplateRegistration,
    names: &BTreeSet<String>,
) -> Result<()> {
    let unreadable = artifacts::unreadable(tx, names, &request.owner)?;
    if unreadable.is_empty() {
        return Ok(());
    }
    let brought = request
        .copies
        .iter()
        .filter(|c| unreadable.contains(&c.name));
    let own = copies::unbound(tx, &request.origin, brought)?;
    // An assigned name states no bytes: no copy shows that the owner holds it.
    let shown = |name: &&String| own.contains(name.as_str()) && name.starts_with("sha256:");
    if let Some(name) = unreadable.iter().find(|name| !shown(name)) {
        return tell(
            Refusal::Forbidden,
            format!("the registration brings no copy of object {name} that shows its bytes"),
        );
    }
    let verified: BTreeSet<&String> = request.verified.iter().flatten().collect();
    let objects: Vec<String> = unreadable
        .iter()
        .filter(|name| !verified.contains(name))
        .take(PROOFS_MAX)
        .cloned()
        .collect();
    if objects.is_empty() {
        return Ok(());
    }
    UnprovenSnafu { objects }.fail()
}

/// The version an earlier try of `request` made, if it made one: the artifact is the same, and so
/// is what it registers. The tools it was pinned to stand, whichever release is active by now.
fn registered(
    tx: &mut dyn Tx,
    name: &Name,
    request: &StoreTemplateRegistration,
    grants: &[String],
) -> Result<Option<StoreTemplateRecord>> {
    let made =
        versions_of(tx, vec![Value::text(&request.artifact_id)])?.remove(&request.artifact_id);
    let Some(version) = made else {
        return Ok(None);
    };
    let of = &version.body.record;
    let same = of.owner == name.owner
        && of.name == name.name
        && of.manifest_digest == request.manifest_digest
        && of.backend == request.backend
        && of.origin == request.origin
        && of.start == request.start
        && of.mount_slots == request.mount_slots
        && of.scratch_disks == request.scratch_disks
        && of.runtime == request.runtime
        && version.body.grants == grants;
    if !same {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "artifact {} is registered as another version",
                request.artifact_id
            ),
        );
    }
    let mut record = record_of(tx, name, &version)?;
    if let Some(startup) = &request.startup
        && !record
            .startups
            .iter()
            .any(|held| held.artifact_id == startup.artifact_id)
    {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "artifact {} is registered with another checkpoint",
                request.artifact_id
            ),
        );
    }
    record.created = false;
    Ok(Some(record))
}

/// Registers a template's next version, or answers the version that already holds the same
/// content (manifest, backend, origin, start, slots, scratch disks, audience and tools pin),
/// wherever its copies are. One that brings a startup checkpoint makes a version that holds it.
pub fn register(tx: &mut dyn Tx, request: &StoreTemplateRegistration) -> Result<Registered> {
    // No mount slot or scratch disk, said or left out, is one content.
    let mut request = request.clone();
    request.mount_slots = request.mount_slots.filter(|slots| !slots.is_empty());
    request.scratch_disks = request.scratch_disks.filter(|disks| !disks.is_empty());
    let request = &request;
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
        return tell(
            Refusal::InvalidRequest,
            "the owner is never in its own grants",
        );
    }
    if let Some(slots) = &request.mount_slots
        && let Err(error) = serde_json::to_value(slots)
            .and_then(serde_json::from_value::<agentrun_domain::MountSlots>)
    {
        return refuse(Refusal::InvalidRequest, format!("mount_slots: {error}"));
    }
    if let Some(start) = &request.start {
        check_start(start)?;
    }
    let drive = match &request.startup {
        Some(startup) if startup.tools_drive_digest.is_none() => {
            return tell(
                Refusal::InvalidRequest,
                "the startup checkpoint names no tools drive",
            );
        }
        startup => startup
            .as_ref()
            .and_then(|s| s.tools_drive_digest.as_deref()),
    };
    // The template name, then the tools release (shared).
    let held = Name::load(tx, owner, name, Lock::Update)?;
    if let Some(held) = &held
        && let Some(record) = registered(tx, held, request, &grants)?
    {
        return Ok(Registered {
            record,
            created: false,
        });
    }
    if tx
        .get(Table::Tenants, &[Value::text(owner)], Lock::Share)?
        .is_none()
    {
        return refuse(Refusal::NotFound, format!("no tenant {owner}"));
    }
    sharing_allows(tx, owner, published, &grants)?;
    let shared_from = match &request.source_artifact_id {
        Some(source) => shared_from(tx, source, owner, published, &grants)?,
        None => None,
    };
    let start = request.start.as_ref();
    let tools = tools::pin(
        tx,
        &tools::Pinned {
            release: request.tools_release.as_deref(),
            backend: request.backend,
            runtime: request.runtime.as_ref(),
            envd: start.is_some_and(|s| s.envd == Some(true)),
            sentry: start.is_some_and(|s| s.sentry == Some(true)),
            drive,
        },
    )?;
    let identity = serde_json::json!({
        "manifest_digest": request.manifest_digest,
        "backend": request.backend,
        "origin": request.origin,
        "start": request.start,
        "mount_slots": request.mount_slots,
        "scratch_disks": request.scratch_disks,
        "grants": grants,
        "published": published,
        "tools": (&tools.release, &tools.image.digest),
        "runtime": request.runtime,
        // A version made with a guest's memory is no answer to a registration of its disk alone.
        "with_memory": request.startup.is_some(),
    });
    let key = content_key(&identity.to_string());
    let same = Select::from(Table::Templates)
        .when(Cond::Eq("content_key", Value::text(&key)))
        .when(Cond::Eq("owner", Value::text(owner)))
        .when(Cond::Eq("name", Value::text(name)))
        .when(Cond::IsNull("deleted_at"))
        .limit(1);
    // A registration with a startup checkpoint is of a version that has none yet.
    let same = match &request.startup {
        Some(_) => None,
        None => tx.select(&same)?.pop(),
    };
    if let (Some(row), Some(held)) = (&same, &held) {
        let mut record = record_of(tx, held, &Version::of(row)?)?;
        record.created = false;
        return Ok(Registered {
            record,
            created: false,
        });
    }
    let names: BTreeSet<String> = request.object_digests.iter().cloned().collect();
    check_objects(request)?;
    check_held(tx, request, &names)?;
    let version = match &held {
        Some(held) => held.row.int("last_version")? + 1,
        None => 1,
    };
    if version > i64::from(u32::MAX) {
        return tell(Refusal::LifecycleConflict, "the name's versions are spent");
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
        scratch_disks: request.scratch_disks.clone(),
        tools: Some(tools),
    };
    let body = VersionBody {
        record,
        grants,
        published,
        shared_from,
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
    if artifact.record.recovery.is_some() {
        return refuse(
            Refusal::InvalidRequest,
            "a sandbox's own checkpoint is its tenant's alone, and starts no other",
        );
    }
    if artifact.state != "ready" {
        return tell(
            Refusal::LifecycleConflict,
            "the startup checkpoint is not ready",
        );
    }
    let pinned = version.body.record.tools.as_ref().map(|t| &t.image.digest);
    if let (Some(booted), Some(pinned)) = (&startup.tools_drive_digest, pinned)
        && booted != pinned
    {
        return tell(
            Refusal::LifecycleConflict,
            format!(
                "the checkpoint's guest booted {booted}, and the version is pinned to {pinned}"
            ),
        );
    }
    let class = class_key(&startup.class)?;
    let of_version = [Cond::Eq("template", Value::text(version.artifact()))];
    let rows = tx.select(&Select::from(Table::TemplateStartups).when(of_version[0].clone()))?;
    let mut existing = None;
    for row in &rows {
        if row.text("node_class")? == class {
            existing = Some(row.text("artifact_id")?.to_owned());
        } else if row.text("artifact_id")? == startup.artifact_id {
            return tell(
                Refusal::LifecycleConflict,
                "a checkpoint restores on the nodes of one class, and the version has it for another",
            );
        }
    }
    if existing.is_none() && rows.len() >= STARTUPS_MAX {
        return tell(
            Refusal::LifecycleConflict,
            format!("a version holds at most {STARTUPS_MAX} startup checkpoints"),
        );
    }
    let made_by = match startup.producer {
        TemplateStartupProducer::Source => SOURCE_CAPTURE,
        TemplateStartupProducer::Start => "boot",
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
        artifacts::release_replaced(tx, &old)?;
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

/// Whether a version was published with the memory of the sandbox that it was made from.
fn carries_memory(tx: &mut dyn Tx, version: &Version) -> Result<bool> {
    let of = [
        Cond::Eq("template", Value::text(version.artifact())),
        Cond::Eq("made_by", Value::text(SOURCE_CAPTURE)),
    ];
    Ok(tx.count(Table::TemplateStartups, &of)? > 0)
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
    if request.startup.producer == TemplateStartupProducer::Source {
        return tell(
            Refusal::InvalidRequest,
            "the memory of a source comes with the registration of its version, and with no other",
        );
    }
    if carries_memory(tx, &version)? {
        return tell(
            Refusal::LifecycleConflict,
            "the version carries the memory of its source, and no guest booted from its disk is it",
        );
    }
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

/// The version that `artifact` is, as `reader` may see it.
pub fn by_artifact(tx: &mut dyn Tx, reader: &str, artifact: &str) -> Result<StoreTemplateRecord> {
    let found = live(tx, artifact)?.filter(|v| readable(&v.body, reader));
    if let Some(version) = found {
        let of = &version.body.record;
        if let Some(name) = Name::load(tx, &of.owner, &of.name, Lock::None)? {
            return record_of(tx, &name, &version);
        }
    }
    refuse(Refusal::NotFound, "no template version is that artifact")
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
    let generation = generation(tx, horizon.stamp)?;
    let limit = limit.min(CATALOG_PAGE);
    let mut select = Select::from(Table::TemplateNames)
        .asc("owner")
        .asc("name")
        .limit(limit + 1);
    if let Some(after) = after {
        let Some((owner, name)) = after.split_once('/') else {
            return refuse(
                Refusal::InvalidRequest,
                "a catalog page starts after an owner and a name",
            );
        };
        select = select.when(Cond::After(
            &["owner", "name"],
            vec![Value::text(owner), Value::text(name)],
        ));
    }
    let (names, more) = names(tx, &select, limit)?;
    Ok(TemplateCatalogPage {
        epoch: horizon.epoch,
        generation: u64::try_from(generation).unwrap_or(0),
        entries: entries(tx, &names)?,
        next: names
            .last()
            .filter(|_| more)
            .map(|n| format!("{}/{}", n.owner, n.name)),
    })
}

/// The entries of the names written after `since`, at or below the horizon. A generation of
/// another history is answered with a reset and no entry.
pub fn changes(tx: &mut dyn Tx, since: &FeedMark) -> Result<TemplateCatalogChanges> {
    let Horizon {
        epoch,
        stamp: horizon,
    } = tx.horizon()?;
    let generation = generation(tx, horizon)?;
    let Some(since) = super::followed(since, &epoch, horizon) else {
        return Ok(TemplateCatalogChanges {
            epoch,
            reset: true,
            generation: u64::try_from(generation).unwrap_or(0),
            entries: Vec::new(),
            complete: false,
        });
    };
    let select = Select::from(Table::TemplateNames)
        .when(Cond::Gt("stamp", Value::Int(since)))
        .when(Cond::Le("stamp", Value::Int(horizon)))
        .asc("stamp")
        .limit(CHANGES_MAX + 1);
    let (names, more) = names(tx, &select, CHANGES_MAX)?;
    Ok(TemplateCatalogChanges {
        epoch,
        reset: false,
        generation: u64::try_from(generation).unwrap_or(0),
        entries: entries(tx, &names)?,
        complete: !more,
    })
}

/// Every template nodes are asked to hold, at its name's level: the latest version of each name,
/// and beside it the version that a start from the bare name restores while the latest has no
/// checkpoint yet. Where not all fit, every name has its latest, and the answer says how many of the
/// others are left out.
pub fn distributed(tx: &mut dyn Tx) -> Result<StoreDistributedTemplates> {
    let select = Select::from(Table::TemplateNames)
        .when(Cond::NotNull("distribution_level"))
        .asc("owner")
        .asc("name")
        .limit(DISTRIBUTED_MAX);
    let (names, _) = names(tx, &select, DISTRIBUTED_MAX)?;
    let kinds = [WarmTemplateKind::Latest, WarmTemplateKind::ReadySnapshot];
    let versions = resolved(tx, &names, &kinds)?;
    let mut wanted = latest_of(&names, &versions)?;
    for name in &names {
        if name.resolved(WarmTemplateKind::ReadySnapshot)?
            != name.resolved(WarmTemplateKind::Latest)?
        {
            let ready = version_in(&versions, name, WarmTemplateKind::ReadySnapshot)?;
            wanted.extend(ready.map(|v| (name, v)));
        }
    }
    let most = usize::try_from(DISTRIBUTED_MAX).unwrap_or(usize::MAX);
    let left_out = u32::try_from(wanted.len().saturating_sub(most)).unwrap_or(u32::MAX);
    wanted.truncate(most);
    let mut out = Vec::new();
    for record in records(tx, &wanted)? {
        let Some(level) = record.distribution else {
            continue;
        };
        let ready = record.startup_artifacts.iter();
        let ready = ready.filter(|a| a.state == ArtifactState::Ready);
        let mut startups = Vec::new();
        for artifact in ready {
            let startup = startup_ref(artifact);
            if startup.is_none() {
                tracing::error!(artifact = %artifact.artifact_id, "a startup checkpoint lacks what a restore needs; no node is told of it");
            }
            startups.extend(startup);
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
            kernels: record.tools.as_ref().and_then(|t| t.kernels.clone()),
            durable_location: record.durable_location.clone(),
            copies: record.copies.clone(),
            lower_manifests: record.lower_manifests.clone(),
            mount_slots: record.mount_slots.clone(),
            scratch_disks: record.scratch_disks.clone(),
            start_vm: start_vm(record.start.as_ref()),
        });
    }
    Ok(StoreDistributedTemplates {
        templates: out,
        left_out,
    })
}

/// What a node reads a startup checkpoint by, or none where the record does not say all of it: a
/// value nobody stated would be believed.
fn startup_ref(a: &InternalArtifactRecord) -> Option<RegisteredStartupRef> {
    Some(RegisteredStartupRef {
        artifact_id: a.artifact_id.clone(),
        manifest_digest: a.manifest_digest.clone()?,
        compatibility_fingerprint: a.compatibility_fingerprint.clone()?,
        cpu_template: a.cpu_template.clone()?,
        restore_format: a.restore_format.clone()?,
        agent_wire: a.agent_wire.clone()?,
        boot_fingerprint: a.boot_fingerprint.clone()?,
        vcpus: a.vcpus?,
        mem_mib: a.mem_mib?,
        disk_mib: a.disk_mib?,
        ready_revision: a.ready_revision?,
        object_url: a.durable_locations.first()?.clone(),
        memory_chain: a.memory_chain.clone(),
        rootfs_chain: a.rootfs_chain.clone(),
    })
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
                return tell(
                    Refusal::CapacityUnavailable,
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

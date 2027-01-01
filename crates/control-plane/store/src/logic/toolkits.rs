//! Toolkits (a tenant's EROFS images, staged as artifacts with their build operation), the hosts a
//! toolkit build may fetch from, the images pushed to every node, and tools releases.

use agentrun_domain::TOOLKIT_IMAGE_MAX_BYTES;
use agentrun_error::bounded;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    ObjectCopyRef, PushedToolkit, PushedToolkits, StoreToolkit, StoreToolkitCatalog,
    StoreToolkitState, ToolkitHosts, ToolkitPushRequest, ToolkitReadyRequest, ToolsImage,
    ToolsKernel, ToolsRelease, ToolsReleaseStage, ToolsReleaseState, ToolsReleases, Virt,
    tools_kernel,
};

use super::{Pushed, artifacts, copies, from_json, operations, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse, tell};
use crate::schema::Table;

/// The copy the key `origin` names of the image `digest`, where the key is that of a physical
/// copy of it (`objects/<digest>.<copy>`, the copy 32 hex digits).
fn copy_of(origin: Option<&str>, digest: Option<&str>) -> Option<String> {
    let copy = origin?
        .strip_prefix("objects/")?
        .strip_prefix(digest?)?
        .strip_prefix('.')?;
    (copy.len() == 32 && copy.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .then(|| copy.to_owned())
}

/// A copy its build or its upload stored, as a transition binds it.
fn stored(digest: &str, copy: String) -> ObjectCopyRef {
    ObjectCopyRef {
        name: digest.to_owned(),
        copy,
        new: Some(true),
    }
}

fn toolkit_of(a: &artifacts::Artifact) -> Result<StoreToolkit> {
    let Some(body) = &a.record.toolkit else {
        return crate::error::invariant("toolkit", "a toolkit artifact names no toolkit");
    };
    Ok(StoreToolkit {
        id: a.record.artifact_id.clone(),
        tenant_id: a.record.tenant_id.clone(),
        state: a.toolkit_state.unwrap_or(StoreToolkitState::Building),
        description: body.description.clone(),
        owner: body.owner.clone(),
        pushed: body.pushed,
        digest: body.digest.clone(),
        size_bytes: body.size_bytes,
        copy: copy_of(body.origin.as_deref(), body.digest.as_deref()),
        error: body.error.clone(),
        operation_id: a.record.operation_id,
        created_at: a.record.created_at,
    })
}

/// The states of an artifact whose toolkit is not deleted: a delete releases the artifact.
pub fn listed_states() -> Vec<Value> {
    ["staging", "sealed", "ready"].map(Value::text).to_vec()
}

/// Every toolkit that is not deleted.
fn listed(tx: &mut dyn Tx) -> Result<Vec<artifacts::Artifact>> {
    tx.select(
        &Select::from(Table::Artifacts)
            .when(Cond::Eq("kind", Value::text("toolkit")))
            .when(Cond::In("state", listed_states()))
            .asc("artifact_id"),
    )?
    .iter()
    .map(artifacts::of_row)
    .collect()
}

/// The feed of the toolkits and the hosts, among the feeds a revision counts.
const FEED: &str = "toolkits";

/// Counts a write of what the toolkit list answers, which holds the feed's row to its end: writes
/// of toolkits commit one by one, in the order of their revisions.
pub fn changed(tx: &mut dyn Tx) -> Result<i64> {
    let key = [Value::text(FEED)];
    if let Some(revision) = tx.add(Table::FeedRevisions, &key, "revision", 1)? {
        return Ok(revision);
    }
    tx.insert_new(&Row::new(
        Table::FeedRevisions,
        vec![key[0].clone(), Value::Int(0)],
    )?)?;
    match tx.add(Table::FeedRevisions, &key, "revision", 1)? {
        Some(revision) => Ok(revision),
        None => crate::error::invariant("feed revision", "the row is not there"),
    }
}

/// How often the toolkits or the hosts have changed. A list of at least this revision carries
/// every write this transaction sees.
pub fn revision(tx: &mut dyn Tx) -> Result<i64> {
    match tx.get(Table::FeedRevisions, &[Value::text(FEED)], Lock::None)? {
        Some(row) => row.int("revision"),
        None => Ok(0),
    }
}

/// The place of the list, which its entity tag names.
pub fn mark(tx: &mut dyn Tx) -> Result<FeedMark> {
    let revision = u64::try_from(revision(tx)?).unwrap_or(0);
    Ok(FeedMark::new(tx.horizon()?.epoch, revision))
}

fn hosts(tx: &mut dyn Tx) -> Result<Vec<String>> {
    tx.select(&Select::from(Table::ToolkitHosts).asc("host"))?
        .iter()
        .map(|r| r.text("host").map(str::to_owned))
        .collect()
}

/// Every toolkit that is not deleted, and the hosts a build may fetch from.
pub fn catalog(tx: &mut dyn Tx) -> Result<StoreToolkitCatalog> {
    let FeedMark { epoch, revision } = mark(tx)?;
    let toolkits = listed(tx)?.iter().map(toolkit_of).collect::<Result<_>>()?;
    Ok(StoreToolkitCatalog {
        epoch,
        revision,
        toolkits,
        hosts: hosts(tx)?,
    })
}

/// Replaces the hosts a toolkit build may fetch from.
pub fn put_hosts(tx: &mut dyn Tx, request: &ToolkitHosts) -> Result<ToolkitHosts> {
    changed(tx)?;
    tx.delete_where(Table::ToolkitHosts, &[])?;
    let mut hosts = request.hosts.clone();
    hosts.sort();
    hosts.dedup();
    for host in &hosts {
        tx.insert(&Row::new(Table::ToolkitHosts, vec![Value::text(host)])?)?;
    }
    Ok(ToolkitHosts { hosts })
}

/// The images every node of the cell holds, each once, with the copy its build stored: a node
/// that did not build an image reads the origin at that copy.
pub fn pushed(tx: &mut dyn Tx) -> Result<PushedToolkits> {
    let mut out: Vec<PushedToolkit> = Vec::new();
    for a in listed(tx)? {
        let t = toolkit_of(&a)?;
        if t.state == StoreToolkitState::Ready
            && t.pushed
            && let (Some(digest), Some(size_bytes)) = (t.digest, t.size_bytes)
        {
            match out.iter_mut().find(|p| p.digest == digest) {
                Some(named) if named.copy.is_none() => named.copy = t.copy,
                Some(_) => {}
                None => out.push(PushedToolkit {
                    digest,
                    size_bytes,
                    copy: t.copy,
                }),
            }
        }
    }
    Ok(PushedToolkits { toolkits: out })
}

fn load(tx: &mut dyn Tx, id: &str) -> Result<artifacts::Artifact> {
    match artifacts::load(tx, id, Lock::Update, false)? {
        Some(a) if a.record.kind == agentrun_internal_api::models::ArtifactKind::Toolkit => Ok(a),
        _ => refuse(Refusal::NotFound, format!("no toolkit {id}")),
    }
}

/// Settles a toolkit's build with its image and completes its operation: neither is ever there
/// without the other. A repeat of the same answers as the first did.
pub fn ready(tx: &mut dyn Tx, id: &str, request: &ToolkitReadyRequest) -> Result<StoreToolkit> {
    // The operation before its artifact, as every end of an operation locks them.
    let build = operations::lock(tx, &request.operation_id)?;
    let mut a = load(tx, id)?;
    if a.record.operation_id != Some(request.operation_id) {
        return refuse(
            Refusal::LifecycleConflict,
            "the build names another operation",
        );
    }
    match a.toolkit_state {
        Some(StoreToolkitState::Ready)
            if a.record
                .toolkit
                .as_ref()
                .is_some_and(|t| t.digest.as_deref() == Some(request.digest.as_str())) =>
        {
            return toolkit_of(&a);
        }
        Some(StoreToolkitState::Building) => {}
        _ => {
            return tell(
                Refusal::LifecycleConflict,
                "the toolkit's build has settled",
            );
        }
    }
    let Some(copy) = copy_of(Some(&request.origin), Some(&request.digest)) else {
        return refuse(
            Refusal::InvalidRequest,
            format!(
                "{:?} is not the key of a copy of {}",
                request.origin, request.digest
            ),
        );
    };
    if let Some(body) = a.record.toolkit.as_mut() {
        body.digest = Some(request.digest.clone());
        body.size_bytes = Some(request.size_bytes);
        body.origin = Some(request.origin.clone());
        body.error = None;
    }
    let stamp = tx.stamp()?;
    a.toolkit_state = Some(StoreToolkitState::Ready);
    a.state = "ready".to_owned();
    a.record.durable_locations = vec![format!("origin://{}/{}", request.origin_id, request.origin)];
    a.record.object_digests = vec![request.digest.clone()];
    a.record.ready_revision = u64::try_from(stamp).ok();
    artifacts::save(tx, &mut a, true)?;
    copies::bind(
        tx,
        &request.origin_id,
        &[stored(&request.digest, copy)],
        None,
        id,
    )?;
    artifacts::index_reach(tx, id, [request.digest.clone()])?;
    operations::complete_build(tx, build, request)?;
    toolkit_of(&a)
}

/// The failed builds a tenant keeps, the newest: what went wrong can be read for a while, and the
/// list every replica reads does not grow with every failure.
pub const FAILED_KEPT: usize = 5;

/// What is kept of a failed build's error.
pub const ERROR_MAX_BYTES: usize = 1_024;

/// Marks a toolkit whose build failed: it leaves its tenant's count, and so does the oldest failed
/// one past [`FAILED_KEPT`]. The end of its operation asks for it, in one transaction.
pub fn settle_failed(tx: &mut dyn Tx, a: &mut artifacts::Artifact, error: &str) -> Result<()> {
    if let Some(body) = a.record.toolkit.as_mut() {
        body.error = Some(bounded(error, ERROR_MAX_BYTES).to_owned());
        body.pushed = false;
    }
    a.toolkit_state = Some(StoreToolkitState::Failed);
    artifacts::save(tx, a, false)?;
    let mut failed: Vec<_> = listed(tx)?
        .into_iter()
        .filter(|t| t.toolkit_state == Some(StoreToolkitState::Failed))
        .filter(|t| t.record.tenant_id == a.record.tenant_id)
        .map(|t| (t.record.created_at, t.record.artifact_id))
        .collect();
    failed.sort_unstable();
    for (_, id) in failed.iter().rev().skip(FAILED_KEPT) {
        delete(tx, id, &a.record.tenant_id)?;
    }
    Ok(())
}

/// Deletes a tenant's ready or failed toolkit.
pub fn delete(tx: &mut dyn Tx, id: &str, tenant: &str) -> Result<StoreToolkit> {
    let mut a = load(tx, id)?;
    if a.record.tenant_id != tenant {
        return refuse(Refusal::NotFound, format!("no toolkit {id}"));
    }
    match a.toolkit_state {
        Some(StoreToolkitState::Deleted) => return toolkit_of(&a),
        Some(StoreToolkitState::Ready | StoreToolkitState::Failed) => {}
        _ => return tell(Refusal::LifecycleConflict, "the toolkit is still building"),
    }
    if let Some(body) = a.record.toolkit.as_mut() {
        body.pushed = false;
    }
    a.toolkit_state = Some(StoreToolkitState::Deleted);
    if matches!(a.state.as_str(), "staging" | "sealed" | "ready") {
        artifacts::release(tx, &mut a)?;
    } else {
        artifacts::save(tx, &mut a, false)?;
    }
    toolkit_of(&a)
}

/// What a toolkit's image takes of a node's disk: one that is still built counts as the largest.
fn image_bytes(a: &artifacts::Artifact) -> u64 {
    let built = a.record.toolkit.as_ref().and_then(|t| t.size_bytes);
    built.unwrap_or(TOOLKIT_IMAGE_MAX_BYTES)
}

/// Refuses one more image that every node is to hold, past the budgets of its tenant or of the
/// cell. An image counts once, however many toolkits name its digest, and one that is still built
/// counts as the largest, so an accepted build fits when it settles: `digest` is none and `bytes`
/// the largest for such a one. The caller holds the row every write of a toolkit takes.
pub fn check_room_to_push(
    tx: &mut dyn Tx,
    tenant: &str,
    digest: Option<&str>,
    bytes: u64,
    limits: Pushed,
) -> Result<()> {
    // Each image that counts, and whether a toolkit of the tenant is one that names it.
    let mut images: Vec<(Option<String>, u64, bool)> = Vec::new();
    for t in listed(tx)? {
        let Some(body) = t.record.toolkit.as_ref().filter(|body| body.pushed) else {
            continue;
        };
        if t.toolkit_state == Some(StoreToolkitState::Failed) {
            continue;
        }
        let own = t.record.tenant_id == tenant;
        let same =
            |(held, ..): &&mut (Option<String>, u64, bool)| held.is_some() && *held == body.digest;
        match images.iter_mut().find(same) {
            Some((.., of_tenant)) => *of_tenant |= own,
            None => images.push((body.digest.clone(), image_bytes(&t), own)),
        }
    }
    let there = digest.and_then(|digest| {
        let named = |(held, ..): &&(Option<String>, u64, bool)| held.as_deref() == Some(digest);
        images.iter().find(named)
    });
    let of_tenant = images.iter().filter(|(.., own)| *own).count();
    if !there.is_some_and(|(.., own)| *own) && of_tenant >= limits.per_tenant as usize {
        return tell(
            Refusal::QuotaExceeded,
            format!(
                "the cell pushes at most {} toolkits of a tenant",
                limits.per_tenant
            ),
        );
    }
    let held = (images.iter()).fold(bytes, |sum, (_, bytes, _)| sum.saturating_add(*bytes));
    if there.is_none() && (images.len() >= limits.total as usize || held > limits.total_bytes) {
        return tell(
            Refusal::QuotaExceeded,
            "the cell pushes as many toolkits as it may",
        );
    }
    Ok(())
}

/// Sets whether every node holds a toolkit's image, within the budgets of its tenant and the cell.
pub fn distribute(
    tx: &mut dyn Tx,
    id: &str,
    request: &ToolkitPushRequest,
    limits: Pushed,
) -> Result<StoreToolkit> {
    let mut a = load(tx, id)?;
    if a.record.tenant_id != request.tenant_id {
        return refuse(Refusal::NotFound, format!("no toolkit {id}"));
    }
    if matches!(
        a.toolkit_state,
        Some(StoreToolkitState::Deleted | StoreToolkitState::Failed)
    ) {
        return tell(
            Refusal::LifecycleConflict,
            "the toolkit is failed or deleted",
        );
    }
    let current = a.record.toolkit.as_ref().is_some_and(|t| t.pushed);
    if current == request.pushed {
        return toolkit_of(&a);
    }
    if request.pushed {
        // Behind the row every write of a toolkit takes, so no two pushes count the same number.
        changed(tx)?;
        let digest = a.record.toolkit.as_ref().and_then(|t| t.digest.as_deref());
        check_room_to_push(tx, &a.record.tenant_id, digest, image_bytes(&a), limits)?;
    }
    if let Some(body) = a.record.toolkit.as_mut() {
        body.pushed = request.pushed;
    }
    artifacts::save(tx, &mut a, false)?;
    toolkit_of(&a)
}

fn release_state_text(state: ToolsReleaseState) -> &'static str {
    match state {
        ToolsReleaseState::Staged => "staged",
        ToolsReleaseState::Active => "active",
        ToolsReleaseState::Retired => "retired",
    }
}

fn release_row(release: &ToolsRelease, active_since: Option<i64>) -> Result<Row> {
    Row::new(
        Table::ToolsReleases,
        vec![
            Value::text(&release.name),
            Value::text(release_state_text(release.state)),
            Value::opt_int(active_since),
            Value::Int(release.created_at),
            Value::text(to_json("tools release", release)?),
        ],
    )
}

fn load_release(tx: &mut dyn Tx, name: &str) -> Result<Option<(ToolsRelease, Option<i64>)>> {
    match tx.get(Table::ToolsReleases, &[Value::text(name)], Lock::Update)? {
        Some(row) => Ok(Some((
            from_json("tools release", row.text("body")?)?,
            row.opt_int("active_since")?,
        ))),
        None => Ok(None),
    }
}

/// Every tools release.
pub fn releases(tx: &mut dyn Tx) -> Result<ToolsReleases> {
    Ok(ToolsReleases {
        releases: tx
            .select(
                &Select::from(Table::ToolsReleases)
                    .asc("release")
                    .limit(4096),
            )?
            .iter()
            .map(|r| r.text("body").and_then(|b| from_json("tools release", b)))
            .collect::<Result<_>>()?,
    })
}

/// The text a value of an enumeration has in the contract.
pub(super) fn text_of<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Refuses an image that no guest of its system can use: a start would pin it, and find out only
/// when its guest does not come up.
fn check_image(image: &ToolsImage) -> Result<()> {
    use agentrun_internal_api::models::tools_image::{Flavor, Format, System};
    let linux = image.system == System::Linux;
    let what = if linux != (image.flavor != Flavor::Agent) {
        "an agent disk is for a guest that is not Linux, and a drive for one that is"
    } else if linux != (image.format == Format::ToolsErofs) {
        "a drive is a tools-erofs image, and an agent disk an agent-disk-fat32 one"
    } else if (image.flavor == Flavor::Envd) != image.envd_version.is_some()
        || image.envd_version.is_some() != image.envd_commit.is_some()
    {
        "an image names the version and the commit of its SDK daemon where it holds one, and only \
         there"
    } else if !linux && image.sentry_revision.is_some() {
        "an agent disk has no sentry"
    } else {
        return Ok(());
    };
    refuse(Refusal::InvalidRequest, what)
}

/// Stages a release. Staging is idempotent only when both images and kernels are equal; it
/// refuses two kernels of one backend, architecture and kind of node, a kernel of a PVM node that
/// no such node boots, and a kernel of a hardware node whose switcher revision is not the sentry
/// revision of each sentry drive of its architecture. No PVM guest runs a sentry.
pub fn stage(tx: &mut dyn Tx, name: &str, request: &ToolsReleaseStage) -> Result<ToolsRelease> {
    // In one order, whichever the caller listed them in: the same set is the same release.
    let mut request = request.clone();
    request.images.sort_by_key(|i| {
        (
            text_of(&i.system),
            text_of(&i.architecture),
            text_of(&i.flavor),
        )
    });
    if let Some(kernels) = &mut request.kernels {
        kernels.sort_by_key(|k| (text_of(&k.backend), text_of(&k.architecture), k.virt));
    }
    let request = &request;
    for (i, image) in request.images.iter().enumerate() {
        check_image(image)?;
        let key = |o: &ToolsImage| (o.system, o.architecture, o.flavor);
        if request.images[..i].iter().any(|o| key(o) == key(image)) {
            return refuse(
                Refusal::InvalidRequest,
                "two images of one system, architecture and flavor",
            );
        }
    }
    let kernels = request.kernels.clone().unwrap_or_default();
    for (i, k) in kernels.iter().enumerate() {
        let key = |o: &ToolsKernel| (o.backend, o.architecture, o.virt);
        if kernels[..i].iter().any(|o| key(o) == key(k)) {
            return refuse(
                Refusal::InvalidRequest,
                "two kernels of one backend, architecture and kind of node",
            );
        }
        if k.virt == Virt::Pvm {
            if (k.backend, k.architecture)
                != (
                    tools_kernel::Backend::Firecracker,
                    tools_kernel::Architecture::X8664,
                )
            {
                return refuse(
                    Refusal::InvalidRequest,
                    "a kernel for pvm nodes is of firecracker and of x86_64",
                );
            }
            continue;
        }
        for image in &request.images {
            if let Some(sentry) = image.sentry_revision
                && text_of(&image.architecture) == text_of(&k.architecture)
                && k.switcher_revision != Some(sentry)
            {
                let switcher = (k.switcher_revision)
                    .map_or_else(|| "none".to_owned(), |revision| revision.to_string());
                return refuse(
                    Refusal::InvalidRequest,
                    format!(
                        "a kernel's switcher revision ({switcher}) is not its architecture's sentry revision ({sentry})"
                    ),
                );
            }
        }
    }
    if let Some((existing, _)) = load_release(tx, name)? {
        let same = existing.images == request.images
            && existing.kernels.clone().unwrap_or_default() == kernels;
        if same {
            return Ok(existing);
        }
        return refuse(
            Refusal::LifecycleConflict,
            format!("tools release {name} is staged with other images or kernels"),
        );
    }
    // The release reaches its images and kernels by their digests; the copies it names are bound
    // like any record's.
    let images = request.images.iter().map(|i| (&i.digest, &i.copy));
    let named: std::collections::BTreeMap<&String, ObjectCopyRef> = images
        .chain(kernels.iter().map(|k| (&k.digest, &k.copy)))
        .filter_map(|(digest, copy)| Some((digest, stored(digest, copy.clone()?))))
        .collect();
    if !named.is_empty() {
        let Some(origin) = &request.origin_id else {
            return refuse(
                Refusal::InvalidRequest,
                "a release that names a copy names the origin that holds it",
            );
        };
        let copies: Vec<_> = named.into_values().collect();
        copies::bind(tx, origin, &copies, None, &format!("tools:{name}"))?;
    }
    let release = ToolsRelease {
        name: name.to_owned(),
        state: ToolsReleaseState::Staged,
        images: request.images.clone(),
        kernels: request.kernels.clone(),
        created_at: tx.now_ms()?,
        activated: None,
    };
    super::conforms("tools release", &release)?;
    tx.insert(&release_row(&release, None)?)?;
    Ok(release)
}

/// Makes a release the latest active one, also one that was active before: a rollback.
pub fn activate(tx: &mut dyn Tx, name: &str) -> Result<ToolsRelease> {
    let Some((mut release, _)) = load_release(tx, name)? else {
        return refuse(Refusal::NotFound, format!("no tools release {name}"));
    };
    if release.state == ToolsReleaseState::Retired {
        return refuse(
            Refusal::LifecycleConflict,
            "a retired release stays retired",
        );
    }
    // Above every other's, whatever the clock says: which release is the latest is a decision. Of
    // two at once the second waits for the first here.
    let active = Cond::Eq("state", Value::text("active"));
    tx.select(
        &Select::from(Table::ToolsReleases)
            .when(active)
            .asc("release")
            .lock(Lock::Update),
    )?;
    let latest = tx.max(Table::ToolsReleases, "active_since", &[])?;
    let since = tx.now_ms()?.max(latest.map_or(1, |latest| latest + 1));
    release.state = ToolsReleaseState::Active;
    release.activated = u64::try_from(since).ok();
    tx.update(&release_row(&release, Some(since))?)?;
    Ok(release)
}

/// Retires a release; its images stay among the collector's roots.
pub fn retire(tx: &mut dyn Tx, name: &str) -> Result<ToolsRelease> {
    let Some((mut release, active_since)) = load_release(tx, name)? else {
        return refuse(Refusal::NotFound, format!("no tools release {name}"));
    };
    if release.state == ToolsReleaseState::Retired {
        return Ok(release);
    }
    release.state = ToolsReleaseState::Retired;
    tx.update(&release_row(&release, active_since)?)?;
    Ok(release)
}

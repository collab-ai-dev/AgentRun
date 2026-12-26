//! The collector's side of the store: which origin objects a record still reaches, and the
//! condemnation protocol (record, decide, purge) under each origin's fenced tenure.
//!
//! A condemnation names objects and the copies of each that a listing took. Reach is asked by the
//! object's name; what is condemned and deleted is a copy. The rows of the copies come first and
//! the question last: [`copies::bind`] writes and locks the same rows, so a record that commits a
//! moment before is seen by the question, and one that commits a moment after is refused.
//!
//! Only an `enforce` condemnation moves copies and records; the other modes write their own row
//! and nothing else. Released records follow: `deleting`, then `purging` while a condemnation
//! holds them, then `purged`; a condemnation given up moves them back to `deleting`.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::{
    Condemnation, CondemnationDecisionRequest, CondemnationList, CondemnationMode,
    CondemnationPurgeRequest, CondemnationRecordRequest, CondemnationState, CondemnedObject,
    NodeInstanceKey, ObjectReachAnswer, ObjectReachQuery,
};
use sha2::{Digest, Sha256};

use super::copies::{CONDEMNED, DELETED, PRESENT, reach_name, taken_key};
use super::{artifacts, copies, from_json, instance_text, tenures, to_json};
use crate::backend::{Cond, Lock, Of, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// The states of a record that reaches its objects.
const LIVE: [&str; 4] = ["staging", "sealed", "ready", artifacts::HELD];

/// How long a released record still reaches its objects: longer than an API server answers a start
/// from a record it kept.
pub const RELEASE_GRACE_MS: i64 = 3_600_000;

/// The released records one condemnation takes at most.
pub const RELEASED_MAX: i64 = 2_000;

/// Before the digest of a row that left its lists to the row with that digest.
const SAME: char = '=';

fn tenure_name(origin: &str) -> String {
    format!("{}{origin}", tenures::COLLECTOR_PREFIX)
}

fn state_text(state: CondemnationState) -> &'static str {
    match state {
        CondemnationState::Recorded => "recorded",
        CondemnationState::Decided => "decided",
        CondemnationState::Purged => "purged",
    }
}

fn mode_rank(mode: CondemnationMode) -> u8 {
    match mode {
        CondemnationMode::DryRun => 0,
        CondemnationMode::Observe => 1,
        CondemnationMode::Enforce => 2,
    }
}

fn row_of(c: &Condemnation, digest: Option<String>) -> Result<Row> {
    Row::new(
        Table::Condemnations,
        vec![
            Value::text(&c.origin_id),
            Value::Int(i64::try_from(c.condemnation_id).unwrap_or(i64::MAX)),
            Value::text(state_text(c.state)),
            Value::opt_text(digest),
            Value::opt_int(c.purged_at),
            Value::text(to_json("condemnation", c)?),
        ],
    )
}

fn of_row(row: &Row) -> Result<Condemnation> {
    from_json("condemnation", row.text("body")?)
}

fn texts(names: impl IntoIterator<Item = impl Into<String>>) -> Vec<Value> {
    names.into_iter().map(Value::text).collect()
}

/// Which of these names a record still reaches: a live artifact record's (templates, toolkits,
/// archives and replicas reach theirs through their artifacts), a record's released at
/// `released_since` or later, or an image or kernel of any tools release, a retired one's too.
fn reached(
    tx: &mut dyn Tx,
    names: &BTreeSet<String>,
    released_since: i64,
) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    if names.is_empty() {
        return Ok(out);
    }
    for row in tx.select(&Select::from(Table::ToolsReleases))? {
        let release: agentrun_internal_api::models::ToolsRelease =
            from_json("tools release", row.text("body")?)?;
        let images = release.images.into_iter().map(|i| i.digest);
        let kernels = release.kernels.unwrap_or_default();
        out.extend(images.chain(kernels.into_iter().map(|k| k.digest)));
    }
    out.retain(|digest| names.contains(digest));
    let reaching = [
        vec![Cond::In("state", texts(LIVE))],
        vec![
            Cond::Eq("state", Value::text("deleting")),
            Cond::Ge("deleted_at", Value::Int(released_since)),
        ],
    ];
    for filter in reaching {
        let found = tx.distinct(
            Table::ArtifactBlobs,
            "digest",
            &[
                Cond::In("digest", texts(names)),
                Cond::Within(
                    "artifact_id",
                    Of {
                        table: Table::Artifacts,
                        column: "artifact_id",
                        filter,
                    },
                ),
            ],
        )?;
        out.extend(found.into_iter().filter_map(|digest| match digest {
            Value::Text(digest) => Some(digest),
            _ => None,
        }));
    }
    Ok(out)
}

/// Which of these origin objects a record still reaches.
pub fn reach(
    tx: &mut dyn Tx,
    _origin: &str,
    query: &ObjectReachQuery,
) -> Result<ObjectReachAnswer> {
    let names = query
        .keys
        .iter()
        .map(|k| reach_name(k).to_owned())
        .collect();
    let since = tx.now_ms()? - RELEASE_GRACE_MS;
    let reached = reached(tx, &names, since)?;
    Ok(ObjectReachAnswer {
        reached: query
            .keys
            .iter()
            .filter(|key| reached.contains(reach_name(key)))
            .cloned()
            .collect(),
    })
}

/// The records of `origin` released before `deleted_before`, the longest released first.
fn released(origin: &str, deleted_before: i64) -> Select {
    Select::from(Table::Artifacts)
        .when(Cond::Eq("state", Value::text("deleting")))
        .when(Cond::Eq("releasing_origin", Value::text(origin)))
        .when(Cond::Lt("deleted_at", Value::Int(deleted_before)))
        .asc("deleted_at")
        .asc("artifact_id")
        .limit(RELEASED_MAX)
}

fn unfinished(origin: &str) -> Select {
    Select::from(Table::Condemnations)
        .when(Cond::Eq("origin", Value::text(origin)))
        .when(Cond::Ne("state", Value::text("purged")))
        .asc("condemnation_id")
}

/// An origin's latest purged condemnation, without what it took, and its unfinished ones.
pub fn list(tx: &mut dyn Tx, origin: &str) -> Result<CondemnationList> {
    let mut rows = tx.select(
        &Select::from(Table::Condemnations)
            .when(Cond::Eq("origin", Value::text(origin)))
            .when(Cond::Eq("state", Value::text("purged")))
            .desc("condemnation_id")
            .limit(1),
    )?;
    rows.extend(tx.select(&unfinished(origin))?);
    let mut condemnations = rows.iter().map(of_row).collect::<Result<Vec<_>>>()?;
    for c in &mut condemnations {
        if c.state == CondemnationState::Purged {
            c.candidates.clear();
            c.doomed.clear();
        }
    }
    let before = tx.now_ms()? - RELEASE_GRACE_MS;
    let waiting = tx.pluck(&released(origin, before), "artifact_id")?;
    Ok(CondemnationList {
        condemnations,
        released: waiting.len() as u64,
    })
}

/// The condemnation `id` of `origin` with all it took: one that ended with the list of an earlier
/// round reads it there, while the store keeps that row.
pub fn read(tx: &mut dyn Tx, origin: &str, id: i64) -> Result<Condemnation> {
    let key = [Value::text(origin), Value::Int(id)];
    let Some(row) = tx.get(Table::Condemnations, &key, Lock::None)? else {
        return missing(origin, id);
    };
    let mut c = of_row(&row)?;
    let Some(same) = row.opt_text("digest")?.and_then(|d| d.strip_prefix(SAME)) else {
        return Ok(c);
    };
    let first = Select::from(Table::Condemnations)
        .when(Cond::Eq("origin", Value::text(origin)))
        .when(Cond::Eq("digest", Value::text(same)))
        .limit(1);
    if let Some(row) = tx.select(&first)?.first() {
        let first = of_row(row)?;
        c.candidates = first.candidates;
        c.doomed = first.doomed;
    }
    Ok(c)
}

fn missing<T>(origin: &str, id: i64) -> Result<T> {
    refuse(
        Refusal::NotFound,
        format!("no condemnation {id} of {origin}"),
    )
}

/// Every decided, unpurged condemnation a node must hold.
pub fn decided(tx: &mut dyn Tx) -> Result<CondemnationList> {
    let rows = tx.select(
        &Select::from(Table::Condemnations)
            .when(Cond::Ne("state", Value::text("purged")))
            .when(Cond::Eq("state", Value::text("decided")))
            .asc("origin")
            .asc("condemnation_id"),
    )?;
    Ok(CondemnationList {
        condemnations: rows.iter().map(of_row).collect::<Result<_>>()?,
        released: 0,
    })
}

/// The keys of the copies the condemnation took of the objects `of` picks, in key order.
fn taken(candidates: &[CondemnedObject], of: impl Fn(&str) -> bool) -> BTreeMap<String, &str> {
    candidates
        .iter()
        .filter(|c| of(&c.key))
        .flat_map(|c| {
            c.copies
                .iter()
                .map(|copy| (taken_key(&c.key, copy), c.key.as_str()))
        })
        .collect()
}

fn among<'a>(origin: &str, keys: impl IntoIterator<Item = &'a String>) -> [Cond; 2] {
    [
        Cond::Eq("origin", Value::text(origin)),
        Cond::In("copy_key", texts(keys)),
    ]
}

/// Locks the rows of these copies in key order, as every writer of them does.
fn lock_copies(tx: &mut dyn Tx, origin: &str, keys: &BTreeMap<String, &str>) -> Result<()> {
    let mut select = Select::from(Table::ArtifactCopies)
        .asc("copy_key")
        .lock(Lock::Update);
    select.filter = among(origin, keys.keys()).to_vec();
    tx.pluck(&select, "copy_key").map(drop)
}

/// Puts the condemned ones of these copies back: `present` where a record named the copy, and no
/// row where the condemnation wrote it. A `deleted` copy stays as it is.
fn put_back(tx: &mut dyn Tx, origin: &str, keys: &BTreeMap<String, &str>) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    let mut filter = among(origin, keys.keys()).to_vec();
    filter.push(Cond::Eq("state", Value::text(CONDEMNED)));
    let mut named = filter.clone();
    named.push(Cond::NotNull("artifact_id"));
    tx.update_where(
        Table::ArtifactCopies,
        &named,
        &[("state", Value::text(PRESENT))],
    )?;
    tx.delete_where(Table::ArtifactCopies, &filter).map(drop)
}

/// Moves the records of a condemnation from one state to another.
fn move_records(tx: &mut dyn Tx, ids: &[String], from: &str, to: &str) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let now = tx.now_ms()?;
    tx.update_where(
        Table::Artifacts,
        &[
            Cond::In("artifact_id", texts(ids)),
            Cond::Eq("state", Value::text(from)),
        ],
        &[("state", Value::text(to)), ("updated_at", Value::Int(now))],
    )
    .map(drop)
}

/// A digest of the lists of a condemnation: what it took, and what of that it doomed.
fn digest_of(of: &Condemnation) -> String {
    let mut hash = Sha256::new();
    for c in &of.candidates {
        hash.update(c.key.as_bytes());
        for copy in &c.copies {
            hash.update(b" ");
            hash.update(copy.as_bytes());
        }
        hash.update(b"\n");
    }
    for key in &of.doomed {
        hash.update(b"-");
        hash.update(key.as_bytes());
        hash.update(b"\n");
    }
    hex::encode(hash.finalize())
}

/// Ends a condemnation. What an `enforce` one took stays on its row until the row is pruned; one
/// of another mode keeps its lists only where no earlier one of the origin holds the same, so
/// rounds that find the same again cost a number, not a list.
fn end(tx: &mut dyn Tx, mut c: Condemnation, deleted: bool) -> Result<Condemnation> {
    c.state = CondemnationState::Purged;
    c.deleted = deleted;
    c.purged_at = Some(tx.now_ms()?);
    let mut digest = None;
    if c.mode != CondemnationMode::Enforce {
        let of = digest_of(&c);
        let same = [
            Cond::Eq("origin", Value::text(&c.origin_id)),
            Cond::Eq("digest", Value::text(&of)),
        ];
        if tx.count(Table::Condemnations, &same)? > 0 {
            c.candidates.clear();
            c.doomed.clear();
            digest = Some(format!("{SAME}{of}"));
        } else {
            digest = Some(of);
        }
    }
    tx.update(&row_of(&c, digest)?)?;
    Ok(c)
}

/// Gives up an unfinished condemnation without deleting. The copies of a decision stay
/// `deleted`: how many of their deletes were sent, nothing says.
fn give_up(tx: &mut dyn Tx, c: Condemnation) -> Result<Condemnation> {
    if c.mode == CondemnationMode::Enforce {
        let keys = taken(&c.candidates, |_| true);
        lock_copies(tx, &c.origin_id, &keys)?;
        put_back(tx, &c.origin_id, &keys)?;
        move_records(tx, &c.artifacts, "purging", "deleting")?;
    }
    end(tx, c, false)
}

/// Records a condemnation under the origin's tenure, of those candidates no record reaches. In
/// `enforce` their copies go `condemned`, and the origin's released records go `purging`.
pub fn record(
    tx: &mut dyn Tx,
    origin: &str,
    request: &CondemnationRecordRequest,
) -> Result<Condemnation> {
    tenures::check_fence(
        tx,
        &tenure_name(origin),
        request.fence,
        Some(&request.holder),
    )?;
    for row in tx.select(&unfinished(origin).lock(Lock::Update))? {
        let c = of_row(&row)?;
        if c.holder == request.holder
            && c.fence == request.fence
            && c.listed_at == request.listed_at
            && c.mode == request.mode
        {
            return Ok(c);
        }
        if mode_rank(request.mode) < mode_rank(c.mode) {
            give_up(tx, c)?;
            continue;
        }
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "condemnation {} of {origin} is unfinished",
                c.condemnation_id
            ),
        );
    }
    let now = tx.now_ms()?;
    let deleted_before = now - RELEASE_GRACE_MS;
    let names: BTreeSet<String> = request
        .candidates
        .iter()
        .map(|c| reach_name(&c.key).to_owned())
        .collect();
    if names.len() != request.candidates.len() {
        return refuse(
            Refusal::InvalidRequest,
            "a condemnation names an object twice",
        );
    }
    // What a record reaches already is dropped first: it saves work, and proves nothing.
    let unreached = |candidates: Vec<CondemnedObject>, reached: &BTreeSet<String>| {
        candidates
            .into_iter()
            .filter(|c| !reached.contains(reach_name(&c.key)))
            .collect::<Vec<_>>()
    };
    let already = reached(tx, &names, deleted_before)?;
    let mut candidates = unreached(request.candidates.clone(), &already);
    candidates.sort_by(|a, b| a.key.cmp(&b.key));
    let mut records = Vec::new();
    if request.mode == CondemnationMode::Enforce {
        let keys = taken(&candidates, |_| true);
        let rows = keys
            .iter()
            .map(|(key, object)| copies::row(origin, key, reach_name(object), None, CONDEMNED, now))
            .collect::<Result<Vec<_>>>()?;
        tx.insert_all(Table::ArtifactCopies, &rows)?;
        lock_copies(tx, origin, &keys)?;
        let mut present = among(origin, keys.keys()).to_vec();
        present.push(Cond::Eq("state", Value::text(PRESENT)));
        tx.update_where(
            Table::ArtifactCopies,
            &present,
            &[("state", Value::text(CONDEMNED))],
        )?;
        // Every transition that bound one of these copies has committed by now, and a new
        // statement sees it.
        let names = candidates
            .iter()
            .map(|c| reach_name(&c.key).to_owned())
            .collect();
        let bound = reached(tx, &names, deleted_before)?;
        let back = taken(&candidates, |key| bound.contains(reach_name(key)));
        put_back(tx, origin, &back)?;
        candidates = unreached(candidates, &bound);
        let ids = tx.pluck(
            &released(origin, deleted_before).lock(Lock::Update),
            "artifact_id",
        )?;
        records = ids
            .into_iter()
            .filter_map(|id| match id {
                Value::Text(id) => Some(id),
                _ => None,
            })
            .collect();
        move_records(tx, &records, "deleting", "purging")?;
    }
    let id = tx
        .max(
            Table::Condemnations,
            "condemnation_id",
            &[Cond::Eq("origin", Value::text(origin))],
        )?
        .unwrap_or(0)
        + 1;
    let c = Condemnation {
        origin_id: origin.to_owned(),
        condemnation_id: u64::try_from(id).unwrap_or(0),
        fence: request.fence,
        holder: request.holder.clone(),
        mode: request.mode,
        state: CondemnationState::Recorded,
        listed_at: request.listed_at,
        deleted_before,
        candidate_count: candidates.len() as u64,
        candidates,
        doomed: Vec::new(),
        doomed_count: 0,
        acknowledged: Vec::new(),
        artifacts: records,
        deleted: false,
        created_at: now,
        decided_at: None,
        purged_at: None,
    };
    tx.insert(&row_of(&c, None)?)?;
    Ok(c)
}

fn load(tx: &mut dyn Tx, origin: &str, id: i64) -> Result<Condemnation> {
    match tx.get(
        Table::Condemnations,
        &[Value::text(origin), Value::Int(id)],
        Lock::Update,
    )? {
        Some(row) => of_row(&row),
        None => missing(origin, id),
    }
}

fn key_of(node: &NodeInstanceKey) -> (String, String) {
    (node.node_id.clone(), instance_text(&node.instance_uid))
}

/// Refuses a decision whose acknowledgements are not from exactly the admitted incarnations.
fn check_acknowledged(tx: &mut dyn Tx, acknowledged: &[NodeInstanceKey]) -> Result<()> {
    let mut admitted = BTreeSet::new();
    for row in tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::Eq("admitted", Value::Int(1)))
            .lock(Lock::Share),
    )? {
        admitted.insert((
            row.text("node_id")?.to_owned(),
            row.text("instance_uid")?.to_owned(),
        ));
    }
    if acknowledged.iter().map(key_of).collect::<BTreeSet<_>>() != admitted {
        return refuse(
            Refusal::LifecycleConflict,
            "the acknowledgements are not from exactly the admitted incarnations",
        );
    }
    Ok(())
}

/// Decides what a condemnation deletes, from the acknowledgements of exactly the admitted
/// incarnations: the doomed objects are the candidates no node may still read and no record
/// reaches. In `enforce` the taken copies of the doomed ones are `deleted` from this commit on,
/// before the first delete is sent, and the others are put back.
pub fn decide(
    tx: &mut dyn Tx,
    origin: &str,
    id: i64,
    request: &CondemnationDecisionRequest,
) -> Result<Condemnation> {
    tenures::check_fence(
        tx,
        &tenure_name(origin),
        request.fence,
        Some(&request.holder),
    )?;
    let mut c = load(tx, origin, id)?;
    match c.state {
        CondemnationState::Decided => return Ok(c),
        CondemnationState::Purged => {
            return refuse(Refusal::LifecycleConflict, "the condemnation is purged");
        }
        CondemnationState::Recorded => {}
    }
    if c.mode == CondemnationMode::DryRun {
        return refuse(
            Refusal::LifecycleConflict,
            "a dry run decides nothing: no node holds its list",
        );
    }
    let keys = taken(&c.candidates, |_| true);
    if c.mode == CondemnationMode::Enforce {
        lock_copies(tx, origin, &keys)?;
    }
    let names: BTreeSet<String> = c
        .candidates
        .iter()
        .map(|c| reach_name(&c.key).to_owned())
        .collect();
    let reached = reached(tx, &names, c.deleted_before)?;
    let claimed: BTreeSet<&str> = request.claimed.iter().map(String::as_str).collect();
    let doomed: BTreeSet<&str> = names_of(&c.candidates)
        .filter(|key| !claimed.contains(key) && !reached.contains(reach_name(key)))
        .collect();
    let now = tx.now_ms()?;
    if c.mode == CondemnationMode::Enforce {
        let gone = taken(&c.candidates, |key| doomed.contains(key));
        let mut condemned = among(origin, gone.keys()).to_vec();
        condemned.push(Cond::Eq("state", Value::text(CONDEMNED)));
        tx.update_where(
            Table::ArtifactCopies,
            &condemned,
            &[
                ("state", Value::text(DELETED)),
                ("decided_at", Value::Int(now)),
            ],
        )?;
        let kept = taken(&c.candidates, |key| !doomed.contains(key));
        put_back(tx, origin, &kept)?;
    }
    // Last, so that an incarnation admitted while this ran is one that did not answer. One that
    // takes no object, only released records, is no node's concern.
    if !c.candidates.is_empty() {
        check_acknowledged(tx, &request.acknowledged)?;
    }
    c.doomed = doomed.into_iter().map(str::to_owned).collect();
    c.doomed_count = c.doomed.len() as u64;
    c.acknowledged = request.acknowledged.clone();
    c.state = CondemnationState::Decided;
    c.decided_at = Some(now);
    tx.update(&row_of(&c, None)?)?;
    Ok(c)
}

fn names_of(candidates: &[CondemnedObject]) -> impl Iterator<Item = &str> {
    candidates.iter().map(|c| c.key.as_str())
}

/// Finishes a condemnation: with the deletes of its doomed copies sent, or given up without them.
pub fn purge(
    tx: &mut dyn Tx,
    origin: &str,
    id: i64,
    request: &CondemnationPurgeRequest,
) -> Result<Condemnation> {
    tenures::check_fence(
        tx,
        &tenure_name(origin),
        request.fence,
        Some(&request.holder),
    )?;
    let c = load(tx, origin, id)?;
    if c.state == CondemnationState::Purged {
        if c.deleted == request.deleted {
            return Ok(c);
        }
        return refuse(Refusal::LifecycleConflict, "the condemnation is purged");
    }
    if !request.deleted {
        return give_up(tx, c);
    }
    if c.state != CondemnationState::Decided || c.mode != CondemnationMode::Enforce {
        return refuse(
            Refusal::LifecycleConflict,
            "only a decided enforce condemnation deletes",
        );
    }
    artifacts::purge(tx, origin, &c.artifacts)?;
    end(tx, c, true)
}

//! The collector's side of the store: which origin objects a record still reaches, and the
//! condemnation protocol (record, decide, purge) under each origin's fenced tenure.
//!
//! Records follow their copies: a released record goes `deleting`; a condemnation that takes its
//! objects moves it `purging`; a purge that deleted them moves it `purged`; a condemnation given up
//! moves `purging` back to `deleting`.

use agentrun_internal_api::models::{
    ArtifactPurge, Condemnation, CondemnationDecisionRequest, CondemnationList, CondemnationMode,
    CondemnationPurgeRequest, CondemnationRecordRequest, CondemnationState, NodeInstanceKey,
    ObjectReachAnswer, ObjectReachQuery,
};

use super::{artifacts, from_json, instance_text, tenures, to_json};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse};
use crate::schema::Table;

/// The states of a record that reaches its objects.
const LIVE: [&str; 4] = ["staging", "sealed", "ready", artifacts::HELD];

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

fn row_of(c: &Condemnation) -> Result<Row> {
    Row::new(
        Table::Condemnations,
        vec![
            Value::text(&c.origin_id),
            Value::Int(i64::try_from(c.condemnation_id).unwrap_or(i64::MAX)),
            Value::Int(i64::try_from(c.fence).unwrap_or(i64::MAX)),
            Value::text(state_text(c.state)),
            Value::text(to_json("condemnation", c)?),
        ],
    )
}

fn of_row(row: &Row) -> Result<Condemnation> {
    from_json("condemnation", row.text("body")?)
}

/// The name a key reaches through: `blobs/<name>` indexes `<name>`, a root its whole key.
fn reach_name(key: &str) -> &str {
    key.strip_prefix("blobs/").unwrap_or(key)
}

/// Whether any record still reaches `key`: a live artifact record (templates, toolkits, archives
/// and replicas reach theirs through their artifacts), or an image or kernel of any tools release.
fn reached(tx: &mut dyn Tx, key: &str, release_digests: &[String]) -> Result<bool> {
    let name = reach_name(key);
    if release_digests.iter().any(|d| d == name) {
        return Ok(true);
    }
    let rows =
        tx.select(&Select::from(Table::ArtifactBlobs).when(Cond::Eq("digest", Value::text(name))))?;
    for row in rows {
        let id = row.text("artifact_id")?;
        if let Some(a) = tx.get(Table::Artifacts, &[Value::text(id)], Lock::Share)?
            && LIVE.contains(&a.text("state")?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Every image and kernel digest of every tools release, a retired release's too.
fn release_digests(tx: &mut dyn Tx) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for row in tx.select(&Select::from(Table::ToolsReleases))? {
        let release: agentrun_internal_api::models::ToolsRelease =
            from_json("tools release", row.text("body")?)?;
        out.extend(release.images.iter().map(|i| i.digest.clone()));
        if let Some(kernels) = &release.kernels {
            out.extend(kernels.iter().map(|k| k.digest.clone()));
        }
    }
    for row in tx.select(
        &Select::from(Table::Artifacts)
            .when(Cond::Eq("kind", Value::text("toolkit")))
            .when(Cond::Eq("state", Value::text("ready"))),
    )? {
        let body: serde_json::Value = from_json("artifact", row.text("body")?)?;
        if let Some(d) = body
            .pointer("/record/toolkit/digest")
            .and_then(|v| v.as_str())
        {
            out.push(d.to_owned());
        }
    }
    Ok(out)
}

/// Which of these origin objects a record still reaches.
pub fn reach(
    tx: &mut dyn Tx,
    _origin: &str,
    query: &ObjectReachQuery,
) -> Result<ObjectReachAnswer> {
    let digests = release_digests(tx)?;
    let mut out = Vec::new();
    for key in &query.keys {
        if reached(tx, key, &digests)? {
            out.push(key.clone());
        }
    }
    Ok(ObjectReachAnswer { reached: out })
}

/// An origin's unfinished condemnations and its latest purged one.
pub fn list(tx: &mut dyn Tx, origin: &str) -> Result<CondemnationList> {
    let rows = tx.select(
        &Select::from(Table::Condemnations)
            .when(Cond::Eq("origin", Value::text(origin)))
            .asc("condemnation_id"),
    )?;
    let mut out = Vec::new();
    let mut latest_purged: Option<Condemnation> = None;
    for row in &rows {
        let c = of_row(row)?;
        if c.state == CondemnationState::Purged {
            latest_purged = Some(c);
        } else {
            out.push(c);
        }
    }
    if let Some(p) = latest_purged {
        out.insert(0, p);
    }
    Ok(CondemnationList { condemnations: out })
}

/// Every decided, unpurged condemnation a node must hold.
pub fn decided(tx: &mut dyn Tx) -> Result<CondemnationList> {
    let rows = tx.select(
        &Select::from(Table::Condemnations)
            .when(Cond::Eq("state", Value::text("decided")))
            .asc("origin")
            .asc("condemnation_id"),
    )?;
    Ok(CondemnationList {
        condemnations: rows.iter().map(of_row).collect::<Result<_>>()?,
    })
}

fn set_copies(tx: &mut dyn Tx, origin: &str, keys: &[String], state: &str) -> Result<()> {
    for key in keys {
        let k = [Value::text(origin), Value::text(key)];
        match tx.get(Table::ArtifactCopies, &k, Lock::Update)? {
            Some(mut row) => {
                if row.text("state")? != "deleted" {
                    row.set("state", state)?;
                    tx.update(&row)?;
                }
            }
            None => {
                tx.insert(&Row::new(
                    Table::ArtifactCopies,
                    vec![
                        k[0].clone(),
                        k[1].clone(),
                        Value::text(reach_name(key)),
                        Value::Null,
                        Value::text(state),
                    ],
                )?)?;
            }
        }
    }
    Ok(())
}

/// Moves the condemnation's records from one state to another.
fn move_records(
    tx: &mut dyn Tx,
    c: &Condemnation,
    from: &str,
    to: &str,
    purged: Option<bool>,
) -> Result<()> {
    for id in &c.artifacts {
        let Some(mut a) = artifacts::load(tx, id, Lock::Update, false)? else {
            continue;
        };
        if a.state != from {
            continue;
        }
        a.state = to.to_owned();
        if let Some(purged) = purged {
            a.record.purges.push(ArtifactPurge {
                origin_id: c.origin_id.clone(),
                condemnation_id: c.condemnation_id,
                purged,
            });
        }
        artifacts::save(tx, &mut a, false)?;
    }
    Ok(())
}

/// Gives up an unfinished condemnation without deleting.
fn give_up(tx: &mut dyn Tx, mut c: Condemnation) -> Result<()> {
    move_records(tx, &c, "purging", "deleting", Some(false))?;
    set_copies(tx, &c.origin_id.clone(), &c.candidates, "present")?;
    c.state = CondemnationState::Purged;
    c.deleted = false;
    c.purged_at = Some(tx.now_ms()?);
    tx.update(&row_of(&c)?)?;
    Ok(())
}

/// Records a condemnation under the origin's tenure: of the candidates, those no record reaches
/// go `condemned`, and the released records whose objects they are go `purging`.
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
    let rows = tx.select(
        &Select::from(Table::Condemnations)
            .when(Cond::Eq("origin", Value::text(origin)))
            .when(Cond::Ne("state", Value::text("purged")))
            .lock(Lock::Update),
    )?;
    for row in &rows {
        let c = of_row(row)?;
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
    let digests = release_digests(tx)?;
    let mut candidates = Vec::with_capacity(request.candidates.len());
    for key in &request.candidates {
        if !reached(tx, key, &digests)? {
            candidates.push(key.clone());
        }
    }
    let id = tx
        .max(
            Table::Condemnations,
            "condemnation_id",
            &[Cond::Eq("origin", Value::text(origin))],
        )?
        .unwrap_or(0)
        + 1;
    // The released records whose objects the candidates are.
    let mut taken: Vec<String> = Vec::new();
    for key in &candidates {
        let owners = tx.select(
            &Select::from(Table::ArtifactBlobs)
                .when(Cond::Eq("digest", Value::text(reach_name(key)))),
        )?;
        for row in owners {
            let artifact_id = row.text("artifact_id")?.to_owned();
            if taken.contains(&artifact_id) {
                continue;
            }
            if let Some(a) = tx.get(Table::Artifacts, &[Value::text(&artifact_id)], Lock::Share)? {
                let released_before = a
                    .opt_int("deleted_at")?
                    .is_some_and(|at| at < request.deleted_before);
                if a.text("state")? == "deleting" && released_before {
                    taken.push(artifact_id);
                }
            }
        }
    }
    taken.sort();
    let now = tx.now_ms()?;
    let c = Condemnation {
        origin_id: origin.to_owned(),
        condemnation_id: u64::try_from(id).unwrap_or(0),
        fence: request.fence,
        holder: request.holder.clone(),
        mode: request.mode,
        state: CondemnationState::Recorded,
        listed_at: request.listed_at,
        candidates,
        doomed: Vec::new(),
        acknowledged: Vec::new(),
        artifacts: taken,
        deleted: false,
        created_at: now,
        decided_at: None,
        purged_at: None,
    };
    if c.mode != CondemnationMode::DryRun {
        set_copies(tx, origin, &c.candidates, "condemned")?;
        move_records(tx, &c, "deleting", "purging", None)?;
    }
    tx.insert(&row_of(&c)?)?;
    Ok(c)
}

fn load(tx: &mut dyn Tx, origin: &str, id: i64) -> Result<Condemnation> {
    match tx.get(
        Table::Condemnations,
        &[Value::text(origin), Value::Int(id)],
        Lock::Update,
    )? {
        Some(row) => of_row(&row),
        None => refuse(
            Refusal::NotFound,
            format!("no condemnation {id} of {origin}"),
        ),
    }
}

fn key_of(node: &NodeInstanceKey) -> (String, String) {
    (node.node_id.clone(), instance_text(&node.instance_uid))
}

/// Decides what a condemnation deletes, from the acknowledgements of exactly the admitted
/// incarnations: the doomed copies are the candidates no node may still read; a claimed copy goes
/// back to `present`.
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
    let mut admitted: Vec<(String, String)> = Vec::new();
    for row in tx.select(
        &Select::from(Table::Nodes)
            .when(Cond::Eq("admitted", Value::Int(1)))
            .lock(Lock::Share),
    )? {
        admitted.push((
            row.text("node_id")?.to_owned(),
            row.text("instance_uid")?.to_owned(),
        ));
    }
    admitted.sort();
    let mut acknowledged: Vec<(String, String)> = request.acknowledged.iter().map(key_of).collect();
    acknowledged.sort();
    acknowledged.dedup();
    if acknowledged != admitted {
        return refuse(
            Refusal::LifecycleConflict,
            "the acknowledgements are not from exactly the admitted incarnations",
        );
    }
    let digests = release_digests(tx)?;
    let mut doomed = Vec::new();
    let mut kept = Vec::new();
    for key in &c.candidates {
        if request.claimed.contains(key) || reached(tx, key, &digests)? {
            kept.push(key.clone());
        } else {
            doomed.push(key.clone());
        }
    }
    if c.mode != CondemnationMode::DryRun {
        set_copies(tx, origin, &kept, "present")?;
    }
    c.doomed = doomed;
    c.acknowledged = request.acknowledged.clone();
    c.state = CondemnationState::Decided;
    c.decided_at = Some(tx.now_ms()?);
    tx.update(&row_of(&c)?)?;
    Ok(c)
}

/// Finishes a condemnation: with its doomed copies deleted, or given up without deleting.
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
    let mut c = load(tx, origin, id)?;
    if c.state == CondemnationState::Purged {
        if c.deleted == request.deleted {
            return Ok(c);
        }
        return refuse(Refusal::LifecycleConflict, "the condemnation is purged");
    }
    if !request.deleted {
        give_up(tx, c.clone())?;
        return load(tx, origin, id);
    }
    if c.state != CondemnationState::Decided || c.mode != CondemnationMode::Enforce {
        return refuse(
            Refusal::LifecycleConflict,
            "only a decided enforce condemnation deletes",
        );
    }
    set_copies(tx, origin, &c.doomed, "deleted")?;
    move_records(tx, &c, "purging", "purged", Some(true))?;
    c.state = CondemnationState::Purged;
    c.deleted = true;
    c.purged_at = Some(tx.now_ms()?);
    tx.update(&row_of(&c)?)?;
    Ok(c)
}

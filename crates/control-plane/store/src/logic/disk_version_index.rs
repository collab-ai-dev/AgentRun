//! The disk versions of a tenant in all its sandboxes, as the nodes tell of them.
//!
//! A node tells what changed of the versions of a sandbox, and names two digests of its list: of
//! what this store was told before, and of the list as it is now. A report is applied only over
//! the list that it stands on; otherwise the node is asked for that sandbox whole. So one that is
//! lost, late, doubled or old does no harm, and neither side counts anything across a restart.
//! Once an hour a node names every sandbox that it has versions of, with the digest of each: what
//! the reports lost is found then.
//!
//! Nothing depends on these rows but the lists that a tenant reads: no create, no authorization
//! and no bound. The row of a durable version is the exception: it is part of the version's
//! record ([`super::disk_versions`]), and no report changes when it ends, whether it is durable,
//! or that it is there.
//!
//! A write takes its locks in this order: the node, the sandboxes by their IDs, the versions by
//! theirs.

use std::collections::{BTreeMap, BTreeSet};

use agentrun_internal_api::models::{
    DiskVersionDurability, DiskVersionIndexEntry, DiskVersionIndexPage, DiskVersionIndexPlace,
    DiskVersionIndexQuery, DiskVersionListChange, DiskVersionReportAnswer, DiskVersionState,
    DiskVersionUsage, DiskVersionUsagePage, DurableDiskVersionUsage, NodeInstanceKey,
    StoreDiskVersionReport, StoreDiskVersionRoster,
};

use super::disk_versions::{DURABLE, ENDED_RETENTION_MS, Entry, MIB, bounds, parsed, usage};
use super::{admitted, bears_tag, readable, sandbox_parts};
use crate::backend::{Cond, Lock, Row, Select, Tx, Value};
use crate::error::{ContendedSnafu, Refusal, Result, refuse, tell};
use crate::schema::Table;

/// The rows of a report: a sandbox is one, and each version that it names is one.
pub const REPORT_ROWS: usize = 80;

/// The sandboxes that one transaction of a roster ends.
pub const ENDS_MAX: i64 = 500;

/// The rows that a list reads at once.
const BATCH: i64 = 500;

/// The rows that a list reads for one page. A label and a state are in no index: they are looked
/// for in the rows, and a page that finds none ends here and has a next one.
const LOOKED_AT_MAX: usize = 5_000;

/// The sandboxes whose rows one pass drops, or ends since their node is gone.
const PRUNED_DISKS_MAX: i64 = 100;

/// The disks of one sandbox that keeps versions.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Disks {
    sandbox: String,
    tenant: String,
    node: String,
    digest: String,
    size_bytes: i64,
    held_bytes: i64,
    held_mib_secs: i64,
    dropped: i64,
    measured_at: i64,
    ended_at: Option<i64>,
}

impl Disks {
    fn of_row(row: &Row) -> Result<Self> {
        Ok(Disks {
            sandbox: row.text("sandbox_id")?.to_owned(),
            tenant: row.text("tenant_id")?.to_owned(),
            node: row.text("node_id")?.to_owned(),
            digest: row.text("digest")?.to_owned(),
            size_bytes: row.int("size_bytes")?,
            held_bytes: row.int("held_bytes")?,
            held_mib_secs: row.int("held_mib_secs")?,
            dropped: row.int("dropped")?,
            measured_at: row.int("measured_at")?,
            ended_at: row.opt_int("ended_at")?,
        })
    }

    fn row(&self) -> Result<Row> {
        Row::new(
            Table::DiskVersionDisks,
            vec![
                Value::text(&self.sandbox),
                Value::text(&self.tenant),
                Value::text(&self.node),
                Value::text(&self.digest),
                Value::Int(self.size_bytes),
                Value::Int(self.held_bytes),
                Value::Int(self.held_mib_secs),
                Value::Int(self.dropped),
                Value::Int(self.measured_at),
                Value::Int(i64::from(self.ended_at.is_none())),
                Value::opt_int(self.ended_at),
            ],
        )
    }

    /// The MiB seconds up to `at`, and the time that they stand for: whole seconds alone are
    /// counted, and what is left of one is counted the next time.
    fn measured(&self, at: i64) -> (i64, i64) {
        let secs = at.saturating_sub(self.measured_at).max(0) / 1_000;
        if self.ended_at.is_some() {
            return (self.held_mib_secs, self.measured_at);
        }
        let held = self.held_bytes.max(0).unsigned_abs().div_ceil(MIB);
        let held = i64::try_from(held).unwrap_or(i64::MAX);
        (
            self.held_mib_secs.saturating_add(held.saturating_mul(secs)),
            self.measured_at.saturating_add(secs.saturating_mul(1_000)),
        )
    }

    fn measure(&mut self, at: i64) {
        (self.held_mib_secs, self.measured_at) = self.measured(at);
    }

    fn end(&mut self, at: i64) {
        self.measure(at);
        self.ended_at = Some(at);
    }
}

fn int(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// The versions of `sandbox`, as one range of the key: every version's ID begins with it.
fn versions_of(sandbox: &str) -> [Cond; 2] {
    [
        Cond::Gt("version_id", Value::text(format!("dv1-{sandbox}-"))),
        // The next byte after the hyphen.
        Cond::Lt("version_id", Value::text(format!("dv1-{sandbox}."))),
    ]
}

/// The rows that reports alone make and take away.
fn only_told() -> [Cond; 2] {
    [
        Cond::Ne("durability", Value::text(DURABLE)),
        Cond::IsNull("ended_at"),
    ]
}

fn texts<'a>(ids: impl IntoIterator<Item = &'a str>) -> Vec<Value> {
    ids.into_iter().map(Value::text).collect()
}

fn names(row: &Row) -> Result<String> {
    row.text("version_id").map(str::to_owned)
}

/// Refuses a caller that is not admitted, or that names a sandbox of another node.
fn fenced<'a>(
    tx: &mut dyn Tx,
    caller: &NodeInstanceKey,
    sandboxes: impl Iterator<Item = &'a str>,
) -> Result<()> {
    if !admitted(tx, caller)? {
        return tell(
            Refusal::OperationSuperseded,
            "this run of the node is not admitted",
        );
    }
    let mut tags = BTreeSet::new();
    for sandbox in sandboxes {
        tags.insert(sandbox_parts(sandbox)?.1);
    }
    for tag in tags {
        if !bears_tag(tx, &caller.node_id, &tag)? {
            return refuse(
                Refusal::Forbidden,
                format!("the sandboxes of tag {tag:?} are of another node"),
            );
        }
    }
    Ok(())
}

/// The changes of a report by their sandboxes, each checked.
fn checked(changes: &[DiskVersionListChange]) -> Result<BTreeMap<&str, &DiskVersionListChange>> {
    let mut of = BTreeMap::new();
    let mut rows = changes.len();
    for change in changes {
        let sandbox = change.sandbox_id.as_str();
        let mut seen = BTreeSet::new();
        for id in named(change) {
            rows += 1;
            if parsed(id)?.sandbox().to_string() != sandbox || !seen.insert(id) {
                return refuse(
                    Refusal::InvalidRequest,
                    format!(
                        "disk version {id} is of another sandbox than {sandbox}, or named twice"
                    ),
                );
            }
        }
        if of.insert(sandbox, change).is_some() {
            return refuse(
                Refusal::InvalidRequest,
                format!("sandbox {sandbox} is named twice"),
            );
        }
    }
    if rows > REPORT_ROWS {
        return refuse(
            Refusal::InvalidRequest,
            format!("a report of {rows} rows: the most is {REPORT_ROWS}"),
        );
    }
    Ok(of)
}

/// The IDs of the versions that a change names.
fn named(change: &DiskVersionListChange) -> impl Iterator<Item = &str> {
    let taken = change.versions.iter().flatten().map(|v| v.id.as_str());
    let ended = change.ended.iter().flatten().map(|e| e.version.id.as_str());
    let dropped = change.dropped.iter().flatten().map(String::as_str);
    taken.chain(ended).chain(dropped)
}

/// What a change does to what the store has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// The store has it already.
    Nothing,
    /// The store has the list already, but maybe not what ended before anybody told of it: that
    /// is in no digest.
    Ends,
    /// It stands on another list: the node sends the sandbox whole.
    Ask,
    /// Nothing is left on the node.
    End,
    /// The difference is applied.
    Apply,
    /// The rows that it does not name go first.
    Replace,
}

fn step(held: Option<&Disks>, change: &DiskVersionListChange) -> Step {
    let open = held.filter(|held| held.ended_at.is_none());
    if change.gone == Some(true) {
        return open.map_or(Step::Nothing, |_| Step::End);
    }
    if open.is_some_and(|open| open.digest == change.digest) {
        let ended = change.ended.as_ref().is_some_and(|ended| !ended.is_empty());
        return if ended { Step::Ends } else { Step::Nothing };
    }
    match &change.base {
        None => Step::Replace,
        Some(base) if open.is_some_and(|open| open.digest == *base) => Step::Apply,
        Some(_) => Step::Ask,
    }
}

/// The sandboxes `ids` that the store knows, locked in the order of their IDs.
fn locked(tx: &mut dyn Tx, ids: Vec<Value>) -> Result<BTreeMap<String, Disks>> {
    let rows = tx.select(
        &Select::from(Table::DiskVersionDisks)
            .when(Cond::In("sandbox_id", ids))
            .asc("sandbox_id")
            .lock(Lock::Update),
    )?;
    rows.iter()
        .map(|row| Disks::of_row(row).map(|disks| (disks.sandbox.clone(), disks)))
        .collect()
}

/// Applies one report.
pub fn report(
    tx: &mut dyn Tx,
    request: &StoreDiskVersionReport,
) -> Result<DiskVersionReportAnswer> {
    let changes = checked(&request.report.disks)?;
    fenced(tx, &request.caller, changes.keys().copied())?;
    let held = locked(tx, texts(changes.keys().copied()))?;
    let now = tx.now_ms()?;

    let mut whole = Vec::new();
    let mut applied = Vec::new();
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for (sandbox, change) in &changes {
        let known = held.get(*sandbox);
        match step(known, change) {
            Step::Nothing => {}
            Step::Ends => applied.push((Step::Ends, *change)),
            Step::Ask => whole.push((*sandbox).to_owned()),
            Step::End => {
                if let Some(mut disks) = known.cloned() {
                    disks.end(now);
                    old.push(disks);
                }
            }
            step @ (Step::Apply | Step::Replace) => {
                applied.push((step, *change));
                let mut disks = known.cloned().unwrap_or(Disks {
                    sandbox: (*sandbox).to_owned(),
                    tenant: sandbox_parts(sandbox)?.0,
                    node: String::new(),
                    digest: String::new(),
                    size_bytes: 0,
                    held_bytes: 0,
                    held_mib_secs: 0,
                    dropped: 0,
                    measured_at: now,
                    ended_at: None,
                });
                disks.measure(now);
                if disks.ended_at.take().is_some() {
                    // It was not there in between.
                    disks.measured_at = now;
                }
                disks.node.clone_from(&request.caller.node_id);
                disks.digest.clone_from(&change.digest);
                disks.size_bytes = int(change.size_bytes);
                disks.held_bytes = int(change.held_bytes);
                match known {
                    Some(_) => old.push(disks),
                    None => new.push(disks),
                }
            }
        }
    }
    let dropped = write_versions(tx, &applied, now)?;
    for disks in &mut old {
        let more = dropped.get(&disks.sandbox).copied().unwrap_or(0);
        disks.dropped = disks.dropped.saturating_add(more);
    }
    let rows = |disks: &[Disks]| disks.iter().map(Disks::row).collect::<Result<Vec<_>>>();
    tx.replace_all(Table::DiskVersionDisks, &rows(&old)?)?;
    // One that another report made meanwhile stands on what this one did not see.
    if tx.insert_all(Table::DiskVersionDisks, &rows(&new)?)? < new.len() as u64 {
        return ContendedSnafu {
            reason: "another report of the node made the row of a sandbox",
        }
        .fail();
    }
    Ok(DiskVersionReportAnswer { whole })
}

/// Writes the versions of `changes`; how many of each sandbox a rule dropped.
fn write_versions(
    tx: &mut dyn Tx,
    changes: &[(Step, &DiskVersionListChange)],
    now: i64,
) -> Result<BTreeMap<String, i64>> {
    let mut gone = Vec::new();
    for (step, change) in changes {
        if *step != Step::Replace {
            continue;
        }
        let kept: BTreeSet<&str> = named(change).collect();
        let mut told = Select::from(Table::DiskVersions).asc("version_id");
        told.filter = [versions_of(&change.sandbox_id), only_told()].concat();
        let told = tx.pluck(&told, "version_id")?;
        gone.extend(told.into_iter().filter(|id| match id {
            Value::Text(id) => !kept.contains(id.as_str()),
            _ => false,
        }));
    }
    let ids: BTreeSet<&str> = changes.iter().flat_map(|(_, of)| named(of)).collect();
    let mut held = BTreeMap::new();
    if !ids.is_empty() {
        let select = Select::from(Table::DiskVersions)
            .when(Cond::In("version_id", texts(ids)))
            .asc("version_id")
            .lock(Lock::Update);
        for row in tx.select(&select)? {
            held.insert(names(&row)?, Entry::of_row(&row)?);
        }
    }
    let mut dropped: BTreeMap<String, i64> = BTreeMap::new();
    let (mut old, mut new) = (BTreeMap::new(), BTreeMap::new());
    let mut write = |entry: Entry, known: bool| -> Result<()> {
        let rows = if known { &mut old } else { &mut new };
        rows.insert(entry.version.id.clone(), entry.row()?);
        Ok(())
    };
    for (step, change) in changes {
        // Of a list that is there already the rest is there too.
        let all = *step != Step::Ends;
        for version in change.versions.iter().flatten().filter(|_| all) {
            match held.get(&version.id) {
                // What ended is never touched again by a report.
                Some(entry) if entry.ended_at.is_some() => {}
                // Of a durable one the labels and the mark are the node's, and an older answer of
                // the node changes nothing after a later one.
                Some(entry) if entry.durable => {
                    let amended = |v: Option<u64>| v.unwrap_or(0);
                    if amended(version.amendments) > amended(entry.version.amendments) {
                        let mut entry = entry.clone();
                        entry.version.labels.clone_from(&version.labels);
                        entry.version.keep = version.keep;
                        entry.version.amendments = version.amendments;
                        write(entry, true)?;
                    }
                }
                known => write(Entry::reported(version.clone()), known.is_some())?,
            }
        }
        for ended in change.ended.iter().flatten() {
            let known = held.get(&ended.version.id);
            if known.is_none_or(|entry| !entry.durable && entry.ended_at.is_none()) {
                let mut entry = Entry::reported(ended.version.clone());
                entry.ended_at = Some(int(ended.ended_at_ms).min(now));
                write(entry, known.is_some())?;
            }
        }
        for id in change.dropped.iter().flatten().filter(|_| all) {
            let known = held.get(id);
            if known.is_some_and(|entry| !entry.durable && entry.ended_at.is_none()) {
                gone.push(Value::text(id));
                *dropped.entry(change.sandbox_id.clone()).or_default() += 1;
            }
        }
    }
    if !gone.is_empty() {
        let mut filter = vec![Cond::In("version_id", gone)];
        filter.extend(only_told());
        tx.delete_where(Table::DiskVersions, &filter)?;
    }
    let rows = |of: BTreeMap<String, Row>| of.into_values().collect::<Vec<_>>();
    tx.replace_all(Table::DiskVersions, &rows(old))?;
    // One that is there now is the record of a commit that came between: it is the better one.
    tx.insert_all(Table::DiskVersions, &rows(new))?;
    Ok(dropped)
}

/// Compares one page of a roster with what the store has of the node. The sandboxes of the range
/// that the page does not name end, [`ENDS_MAX`] in one transaction; the second value says that
/// more of them may be left, and the caller runs it again.
pub fn roster(
    tx: &mut dyn Tx,
    request: &StoreDiskVersionRoster,
) -> Result<(DiskVersionReportAnswer, bool)> {
    let roster = &request.roster;
    let mut listed = BTreeMap::new();
    for entry in &roster.disks {
        let id = entry.sandbox_id.as_str();
        let within = roster.after.as_deref().is_none_or(|after| id > after)
            && roster.upto.as_deref().is_none_or(|upto| id <= upto);
        if !within || listed.insert(id, entry.digest.as_str()).is_some() {
            return refuse(
                Refusal::InvalidRequest,
                format!("sandbox {id} is outside of its page, or named twice"),
            );
        }
    }
    fenced(tx, &request.caller, listed.keys().copied())?;
    let mut open = Select::from(Table::DiskVersionDisks)
        .when(Cond::Eq("node_id", Value::text(&request.caller.node_id)))
        .when(Cond::Eq("open", Value::Int(1)))
        .asc("sandbox_id");
    if let Some(after) = &roster.after {
        open = open.when(Cond::Gt("sandbox_id", Value::text(after)));
    }
    if let Some(upto) = &roster.upto {
        open = open.when(Cond::Le("sandbox_id", Value::text(upto)));
    }
    let mut missing = Vec::new();
    let mut same = BTreeSet::new();
    for row in tx.select(&open)? {
        let sandbox = row.text("sandbox_id")?;
        match listed.get(sandbox) {
            Some(digest) if *digest == row.text("digest")? => {
                same.insert(sandbox.to_owned());
            }
            Some(_) => {}
            None => missing.push(Value::text(sandbox)),
        }
    }
    let ends = usize::try_from(ENDS_MAX).unwrap_or(usize::MAX);
    let more = missing.len() > ends;
    missing.truncate(ends);
    if !missing.is_empty() {
        let mut gone: Vec<Disks> = locked(tx, missing)?
            .into_values()
            .filter(|disks| disks.ended_at.is_none() && disks.node == request.caller.node_id)
            .collect();
        let now = tx.now_ms()?;
        gone.iter_mut().for_each(|disks| disks.end(now));
        let rows = gone.iter().map(Disks::row).collect::<Result<Vec<_>>>()?;
        tx.replace_all(Table::DiskVersionDisks, &rows)?;
    }
    let whole = listed
        .into_keys()
        .filter(|sandbox| !same.contains(*sandbox))
        .map(str::to_owned)
        .collect();
    Ok((DiskVersionReportAnswer { whole }, more))
}

// ---- what a tenant reads

/// The sandboxes of a page of versions, and which of their nodes are admitted.
#[derive(Debug, Default)]
struct Around {
    disks: BTreeMap<String, Disks>,
    admitted: BTreeSet<String>,
}

impl Around {
    /// Reads what is not known yet of `sandboxes`.
    fn learn(&mut self, tx: &mut dyn Tx, sandboxes: BTreeSet<String>) -> Result<()> {
        let news: Vec<&str> = sandboxes
            .iter()
            .map(String::as_str)
            .filter(|sandbox| !self.disks.contains_key(*sandbox))
            .collect();
        if news.is_empty() {
            return Ok(());
        }
        let select =
            Select::from(Table::DiskVersionDisks).when(Cond::In("sandbox_id", texts(news)));
        let mut nodes = BTreeSet::new();
        for row in tx.select(&select)? {
            let disks = Disks::of_row(&row)?;
            nodes.insert(disks.node.clone());
            self.disks.insert(disks.sandbox.clone(), disks);
        }
        self.admitted.extend(admitted_nodes(tx, &nodes)?);
        Ok(())
    }

    /// The first line that holds decides.
    fn entry(&self, entry: &Entry, sandbox: &str, now: i64) -> DiskVersionIndexEntry {
        let disks = self.disks.get(sandbox);
        let with_disks = match disks {
            Some(disks) => disks.ended_at,
            // Its sandbox's row went before it: nothing that is not durable outlives that.
            None => Some(now),
        };
        let past = entry.expires_at.filter(|at| *at <= now);
        let ended = entry.ended_at.or(past);
        let (state, ended_at) = if ended.is_some() {
            (DiskVersionState::Ended, ended)
        } else if entry.durable {
            (DiskVersionState::Durable, None)
        } else if with_disks.is_some() {
            (DiskVersionState::Ended, with_disks)
        } else if disks.is_some_and(|disks| !self.admitted.contains(&disks.node)) {
            (DiskVersionState::Lost, None)
        } else if entry.version.durability == DiskVersionDurability::Uploading {
            (DiskVersionState::Uploading, None)
        } else {
            (DiskVersionState::Local, None)
        };
        let mut version = entry.told();
        version.amendments = None;
        DiskVersionIndexEntry {
            ended_at_ms: ended_at.map(count),
            ..DiskVersionIndexEntry::new(version, state)
        }
    }
}

/// Those of `nodes` that have an admitted run.
fn admitted_nodes(tx: &mut dyn Tx, nodes: &BTreeSet<String>) -> Result<BTreeSet<String>> {
    if nodes.is_empty() {
        return Ok(BTreeSet::new());
    }
    let runs = Select::from(Table::Nodes)
        .when(Cond::In("node_id", nodes.iter().map(Value::text).collect()))
        .when(Cond::Eq("admitted", Value::Int(1)));
    let ids = tx.pluck(&runs, "node_id")?;
    Ok(ids
        .into_iter()
        .filter_map(|id| match id {
            Value::Text(id) => Some(id),
            _ => None,
        })
        .collect())
}

/// Whether an entry is one that the query asks for.
fn wanted(query: &DiskVersionIndexQuery, found: &DiskVersionIndexEntry) -> bool {
    let labels = query.labels.iter().flatten();
    query.state.is_none_or(|state| found.state == state)
        && labels
            .into_iter()
            .all(|(name, value)| found.version.labels.get(name) == Some(value))
}

/// A page of the versions of a tenant, the newest first.
pub fn query(tx: &mut dyn Tx, query: &DiskVersionIndexQuery) -> Result<DiskVersionIndexPage> {
    let limit = usize::try_from(query.limit).unwrap_or(usize::MAX);
    let mut place = query.after.clone();
    let mut around = Around::default();
    let mut page = DiskVersionIndexPage::new(Vec::new());
    if let Some(sandbox) = &query.sandbox_id
        && sandbox_parts(sandbox)?.0 != query.tenant_id
    {
        return Ok(page);
    }
    let now = tx.now_ms()?;
    let mut looked_at = 0;
    while looked_at < LOOKED_AT_MAX {
        let mut select = Select::from(Table::DiskVersions)
            .desc("taken_at_ms")
            .desc("version_id")
            .limit(BATCH);
        // The versions of one sandbox are a range of the key: by the time of the tenant's
        // versions its whole history would be read for them.
        select.filter = match &query.sandbox_id {
            Some(sandbox) => versions_of(sandbox).to_vec(),
            None => vec![Cond::Eq("tenant_id", Value::text(&query.tenant_id))],
        };
        if let Some(from) = query.taken_from_ms {
            select = select.when(Cond::Ge("taken_at_ms", Value::Int(int(from))));
        }
        if let Some(before) = query.taken_before_ms {
            select = select.when(Cond::Lt("taken_at_ms", Value::Int(int(before))));
        }
        if let Some(place) = &place {
            let place = vec![
                Value::Int(int(place.taken_at_ms)),
                Value::text(&place.version),
            ];
            select = select.when(Cond::Before(&["taken_at_ms", "version_id"], place));
        }
        let rows = tx.select(&select)?;
        let full = rows.len() as i64 == BATCH;
        let mut found = Vec::with_capacity(rows.len());
        let mut sandboxes = BTreeSet::new();
        for row in &rows {
            let id = names(row)?;
            let sandbox = parsed(&id)?.sandbox().to_string();
            sandboxes.insert(sandbox.clone());
            let entry = readable("disk version", &id, Entry::of_row(row))?;
            let taken_at_ms = count(row.int("taken_at_ms")?);
            found.push((DiskVersionIndexPlace::new(taken_at_ms, id), sandbox, entry));
        }
        around.learn(tx, sandboxes)?;
        for (at, sandbox, entry) in found {
            if page.versions.len() == limit {
                page.next = place;
                return Ok(page);
            }
            looked_at += 1;
            place = Some(at);
            let Some(entry) = entry else { continue };
            let entry = around.entry(&entry, &sandbox, now);
            if wanted(query, &entry) {
                page.versions.push(entry);
            }
        }
        if !full {
            return Ok(page);
        }
    }
    page.next = place;
    Ok(page)
}

/// What the store has of one version of `tenant`.
pub fn get(tx: &mut dyn Tx, version: &str, tenant: &str) -> Result<DiskVersionIndexEntry> {
    let id = parsed(version)?;
    let row = tx.get(Table::DiskVersions, &[Value::text(version)], Lock::None)?;
    let Some(row) = row.filter(|_| id.tenant().to_string() == tenant) else {
        return tell(Refusal::NotFound, "no disk version of this ID is known");
    };
    let sandbox = id.sandbox().to_string();
    let mut around = Around::default();
    around.learn(tx, BTreeSet::from([sandbox.clone()]))?;
    let now = tx.now_ms()?;
    Ok(around.entry(&Entry::of_row(&row)?, &sandbox, now))
}

/// What the versions of a tenant take, a page of its sandboxes by their IDs.
pub fn usage_page(
    tx: &mut dyn Tx,
    tenant: &str,
    after: Option<&str>,
    limit: i64,
) -> Result<DiskVersionUsagePage> {
    let mut select = Select::from(Table::DiskVersionDisks)
        .when(Cond::Eq("tenant_id", Value::text(tenant)))
        .asc("sandbox_id")
        // One more says whether there is a next page.
        .limit(limit + 1);
    if let Some(after) = after {
        select = select.when(Cond::Gt("sandbox_id", Value::text(after)));
    }
    let mut rows = tx.select(&select)?;
    let full = rows.len() as i64 > limit;
    rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let page: Vec<Disks> = rows.iter().map(Disks::of_row).collect::<Result<_>>()?;
    let open = page.iter().filter(|disks| disks.ended_at.is_none());
    let left = withdrawals(tx, &open.map(|disks| disks.node.clone()).collect())?;
    let (used, most) = (usage(tx, tenant)?, bounds(tx, tenant)?);
    let now = tx.now_ms()?;
    let disks = page
        .iter()
        .map(|disks| DiskVersionUsage {
            ended_at_ms: disks.ended_at.map(count),
            ..DiskVersionUsage::new(
                disks.sandbox.clone(),
                count(disks.size_bytes),
                count(disks.held_bytes),
                // A node that left holds nothing from then on.
                count(
                    disks
                        .measured(left.get(&disks.node).copied().unwrap_or(now))
                        .0,
                ),
                count(disks.dropped),
            )
        })
        .collect();
    Ok(DiskVersionUsagePage {
        next: page
            .last()
            .filter(|_| full)
            .map(|last| last.sandbox.clone()),
        ..DiskVersionUsagePage::new(
            disks,
            DurableDiskVersionUsage::new(
                count(used.versions),
                count(used.stored_bytes),
                count(most.versions),
                count(most.stored_bytes),
            ),
        )
    })
}

/// Of those of `nodes` that have no admitted run, when the last one was withdrawn; 0 where the
/// store knows no run of it any more.
fn withdrawals(tx: &mut dyn Tx, nodes: &BTreeSet<String>) -> Result<BTreeMap<String, i64>> {
    let mut left: BTreeMap<String, i64> = nodes.iter().map(|node| (node.clone(), 0)).collect();
    if nodes.is_empty() {
        return Ok(left);
    }
    let runs = Select::from(Table::Nodes)
        .when(Cond::In("node_id", nodes.iter().map(Value::text).collect()));
    let mut here = BTreeSet::new();
    for run in tx.select(&runs)? {
        let node = run.text("node_id")?;
        if run.flag("admitted")? {
            here.insert(node.to_owned());
        } else if let Some(at) = left.get_mut(node) {
            *at = (*at).max(run.int("updated_at")?);
        }
    }
    left.retain(|node, _| !here.contains(node));
    Ok(left)
}

// ---- what is forgotten

/// Ends the sandboxes of the nodes that left long ago, and drops the rows of those that ended
/// longest ago with every version that ended with them; whether more may be left.
pub fn prune(tx: &mut dyn Tx, limit: i64) -> Result<bool> {
    let limit = limit.min(PRUNED_DISKS_MAX);
    let before = tx.now_ms()? - ENDED_RETENTION_MS;
    let mut more = end_left(tx, before, limit)?;
    let ended = tx.select(
        &Select::from(Table::DiskVersionDisks)
            .when(Cond::Lt("ended_at", Value::Int(before)))
            .asc("ended_at")
            .limit(limit)
            .lock(Lock::UpdateSkipLocked),
    )?;
    more |= ended.len() as i64 == limit;
    for row in ended {
        let sandbox = row.text("sandbox_id")?;
        let filter = [versions_of(sandbox), only_told()].concat();
        tx.delete_where(Table::DiskVersions, &filter)?;
        tx.delete(Table::DiskVersionDisks, &row.key())?;
    }
    Ok(more)
}

/// Ends the sandboxes of nodes that have no admitted run and left before `before`: at the time
/// that the node left, or that it told of the sandbox last where nobody knows the other.
fn end_left(tx: &mut dyn Tx, before: i64, limit: i64) -> Result<bool> {
    let open = Cond::Eq("open", Value::Int(1));
    // Each node costs one step in the index, however many sandboxes it has.
    let nodes = tx.distinct_by_steps(
        Table::DiskVersionDisks,
        "node_id",
        std::slice::from_ref(&open),
    )?;
    let nodes = nodes.into_iter().filter_map(|node| match node {
        Value::Text(node) => Some(node),
        _ => None,
    });
    let left = withdrawals(tx, &nodes.collect())?;
    for (node, left_at) in left.into_iter().filter(|(_, at)| *at < before) {
        let of_node = Select::from(Table::DiskVersionDisks)
            .when(Cond::Eq("node_id", Value::text(node)))
            .when(open.clone())
            .asc("sandbox_id");
        // One row says whether the node was silent for so long: until then its others are not
        // read in every pass.
        let first = tx.pluck(&of_node.clone().limit(1), "measured_at")?;
        if !matches!(first.first(), Some(Value::Int(at)) if *at < before) {
            continue;
        }
        let rows = tx.select(
            &of_node
                .when(Cond::Lt("measured_at", Value::Int(before)))
                .limit(limit)
                .lock(Lock::UpdateSkipLocked),
        )?;
        if rows.is_empty() {
            continue;
        }
        let mut ended = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut disks = Disks::of_row(row)?;
            disks.end(left_at.max(disks.measured_at));
            ended.push(disks.row()?);
        }
        tx.replace_all(Table::DiskVersionDisks, &ended)?;
        // One node a pass: the next pass is asked for at once.
        return Ok(true);
    }
    Ok(false)
}

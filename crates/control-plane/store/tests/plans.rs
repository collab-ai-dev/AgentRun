#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What the reads of the loops and the writes of a sandbox cost where the tables are large: none
//! reads one of them from end to end. PostgreSQL counts the scans of each table. Every plan is made
//! without the values of its parameters, as for a statement that a session keeps: such a plan
//! can use a partial index only where the statement itself names its condition.

mod support;

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use agentrun_cp_store::CallBounds;
use agentrun_cp_store::backend::{Cond, Row, Select, Tx, Value as Cell};
use agentrun_cp_store::error::Result;
use agentrun_cp_store::logic::{
    anchors, archives, artifacts, condemnations, copies as held, disk_version_index, disk_versions,
    handoffs, network, notices, operations, retention, templates, toolkits,
};
use agentrun_cp_store::schema::Table;
use agentrun_identity::{DiskVersionId, SandboxId};
use agentrun_internal_api::models::{InternalOperationView, OperationKind};
use postgres::{Client, NoTls};
use serde_json::json;
use support::*;

/// The rows of each large table.
const ROWS: usize = 10_000;
/// The most rows of a large table that one call fetches, with a page of [`PAGE`] rows.
const FETCHED: i64 = 1_500;
const PAGE: i64 = 256;

const LARGE: [&str; 14] = [
    "anchors",
    "archive_attempts",
    "artifacts",
    "artifact_contents",
    "artifact_refs",
    "artifact_blobs",
    "artifact_copies",
    "operations",
    "templates",
    "network_policy_contents",
    "network_policy_versions",
    "disk_versions",
    "disk_version_objects",
    "disk_version_disks",
];

/// A database of its own, whose sessions keep no plan for one value, and which goes with the test.
struct OwnDatabase {
    server: String,
    name: String,
    url: String,
}

impl OwnDatabase {
    fn new() -> Option<Self> {
        let Ok(server) = std::env::var(POSTGRES_URL_VARIABLE) else {
            eprintln!("not run: {POSTGRES_URL_VARIABLE} names no PostgreSQL database");
            return None;
        };
        let name = format!("agentrun_plans_{}", uuid::Uuid::new_v4().simple());
        let (path, query) = server.split_once('?').unwrap_or((&server, ""));
        let url = format!("{}/{name}?{query}", path.rsplit_once('/').unwrap().0);
        let mut client = Client::connect(&server, NoTls).unwrap();
        for sql in [
            format!("CREATE DATABASE {name}"),
            format!("ALTER DATABASE {name} SET plan_cache_mode = force_generic_plan"),
        ] {
            client.batch_execute(&sql).unwrap();
        }
        Some(OwnDatabase { server, name, url })
    }
}

impl Drop for OwnDatabase {
    fn drop(&mut self) {
        let sql = format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name);
        let server = self.server.clone();
        // The client waits on a runtime of its own, which a thread of the test's may not.
        let done = std::thread::spawn(move || {
            Client::connect(&server, NoTls).and_then(|mut client| client.batch_execute(&sql))
        });
        if !matches!(done.join(), Ok(Ok(()))) {
            eprintln!("{} was not dropped", self.name);
        }
    }
}

/// Scans from end to end and rows fetched, by table.
type Counts = BTreeMap<String, (i64, i64)>;

/// How old the counts may be that a server before 15 answers with: a process of its own collects
/// them, and writes them down for its readers no more often than this.
const COLLECTED: Duration = Duration::from_millis(500);

/// What the server counted so far. A session tells its counts when it ends, so the store's end
/// first.
fn counts(h: &Harness, client: &mut Client) -> Counts {
    h.store.database().drop_idle();
    let others = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
                  AND backend_type = 'client backend' AND pid <> pg_backend_pid()";
    let until = Instant::now() + Duration::from_secs(20);
    while client.query_one(others, &[]).unwrap().get::<_, i64>(0) > 0 {
        assert!(Instant::now() < until, "a session of the store stays open");
        std::thread::sleep(Duration::from_millis(5));
    }
    let version = "SELECT current_setting('server_version_num')::int";
    if client.query_one(version, &[]).unwrap().get::<_, i32>(0) < 150_000 {
        std::thread::sleep(COLLECTED + Duration::from_millis(100));
    }
    let sql = "SELECT relname::text, seq_scan, seq_tup_read + coalesce(idx_tup_fetch, 0) \
               FROM pg_stat_user_tables";
    let rows = client.query(sql, &[]).unwrap();
    let of = |r: &postgres::Row| (r.get(0), (r.get(1), r.get(2)));
    rows.iter().map(of).collect()
}

/// The large tables that `now` counts a whole scan of since `before`, or too many rows.
fn excess(before: &Counts, now: &Counts) -> Vec<String> {
    let more = |table: &&str| {
        let ((scans, rows), (scans_now, rows_now)) = (before[*table], now[*table]);
        (scans_now - scans, rows_now - rows)
    };
    LARGE
        .iter()
        .map(|table| (table, more(table)))
        .filter(|(_, (scans, rows))| *scans > 0 || *rows > FETCHED)
        .map(|(table, (scans, rows))| format!("{table}: {scans} whole scans, {rows} rows"))
        .collect()
}

/// Loads [`ROWS`] rows of `table`, each like its first one but for what `change` makes of it.
fn load(
    tx: &mut dyn Tx,
    table: Table,
    change: impl Fn(&mut Row, usize) -> Result<()>,
) -> Result<()> {
    let first = tx.select(&Select::from(table).limit(1))?.remove(0);
    let mut rows = Vec::with_capacity(ROWS);
    for i in 0..ROWS {
        let mut row = first.clone();
        change(&mut row, i)?;
        rows.push(row);
    }
    for rows in rows.chunks(1_000) {
        tx.load(table, rows)?;
    }
    Ok(())
}

/// The tables as a large cell has them after some weeks.
fn fill(tx: &mut dyn Tx) -> Result<()> {
    let of = |i: usize| i as u128 + 0x10_0000;
    let artifact = |i: usize| template_artifact(TENANT, of(i));
    let object = |i: usize| digest(&format!("filled-{i}"));
    load(tx, Table::Artifacts, |row, i| {
        row.set("artifact_id", artifact(i))?;
        row.set("parent_id", Cell::Null)?;
        // One in a hundred is released, and one in a hundred was purged long ago.
        let state = match i % 100 {
            0 => "deleting",
            1 => "purged",
            _ => "ready",
        };
        row.set("state", state)?;
        row.set(
            "releasing_origin",
            Cell::opt_text((state == "deleting").then_some("o1")),
        )?;
        row.set(
            "deleted_at",
            Cell::opt_int((state != "ready").then_some(START_MS)),
        )?;
        row.set(
            "purged_at",
            Cell::opt_int((state == "purged").then_some(START_MS)),
        )
    })?;
    for table in [
        Table::ArtifactContents,
        Table::ArtifactRefs,
        Table::ArtifactBlobs,
    ] {
        load(tx, table, |row, i| {
            row.set("artifact_id", artifact(i))?;
            match table {
                Table::ArtifactRefs => row.set("holder", format!("anchor:filled-{i}")),
                Table::ArtifactBlobs => row.set("digest", object(i)),
                _ => Ok(()),
            }
        })?;
    }
    load(tx, Table::ArtifactCopies, |row, i| {
        let object = object(i);
        row.set("copy_key", format!("{object}.{}", copy(&object)))?;
        row.set("object", object)?;
        row.set("artifact_id", artifact(i))
    })?;
    load(tx, Table::Anchors, |row, i| {
        row.set("sandbox_id", sandbox("tagaaaaa", of(i)))
    })?;
    load(tx, Table::ArchiveAttempts, |row, i| {
        row.set("attempt_id", format!("filled-{i}"))?;
        row.set("commit_not_after", START_MS + 1_000_000 + i as i64)
    })?;
    load(tx, Table::Operations, |row, i| {
        row.set("operation_id", op(of(i)).to_string())?;
        row.set("idempotency_key", format!("filled-{i}"))?;
        // One in a hundred is open.
        let open = i % 100 == 0;
        row.set("open", open)?;
        row.set("ended_at", Cell::opt_int((!open).then_some(START_MS)))
    })?;
    load(tx, Table::Templates, |row, i| {
        row.set("name", format!("filled-{i}"))?;
        row.set("artifact_id", artifact(i))
    })?;
    // One in ten policies is of the tenant that asks, the others are of many.
    let owner = |row: &mut Row, i: usize| match i % 10 {
        0 => Ok(()),
        _ => row.set("tenant_id", format!("other{:03}", i % 97)),
    };
    load(tx, Table::NetworkPolicyContents, |row, i| {
        owner(row, i)?;
        row.set("digest", object(i))
    })?;
    load(tx, Table::NetworkPolicyVersions, |row, i| {
        owner(row, i)?;
        row.set("policy_id", format!("filled-{i}"))
    })?;
    load(tx, Table::DiskVersions, |row, i| {
        row.set("version_id", version_id(of(i)))?;
        row.set("taken_at_ms", START_MS + i as i64)?;
        // One in ten has an end time ahead of it, and one in ten ended.
        let at = START_MS + 1_000_000 + i as i64;
        row.set("due_at", Cell::opt_int((i % 10 == 0).then_some(at)))?;
        row.set("ended_at", Cell::opt_int((i % 10 == 1).then_some(at)))
    })?;
    load(tx, Table::DiskVersionObjects, |row, i| {
        row.set("object_name", format!("uuid7:{TENANT}-{}", instance(of(i))))
    })?;
    load(tx, Table::DiskVersionDisks, |row, i| {
        row.set("sandbox_id", sandbox("tagaaaaa", of(i)))?;
        // Most are of a node that is not there, and one in ten ended.
        row.set("node_id", format!("node-{}", i % 300))?;
        let ended = i % 10 == 1;
        row.set("open", !ended)?;
        row.set("ended_at", Cell::opt_int(ended.then_some(START_MS)))
    })
}

/// What a node tells of one version of sandbox `n`.
fn version_report(n: u128) -> serde_json::Value {
    let mut version = version_commit(n)["commit"]["version"].clone();
    version["durability"] = json!("local");
    json!({
        "caller": node_json(&node("node-a", 1)),
        "report": {"disks": [{
            "sandbox_id": sandbox("tagaaaaa", n), "digest": digest("list"), "size_bytes": 1 << 30,
            "held_bytes": 4096, "versions": [version]
        }]}
    })
}

/// A disk version of sandbox `n`, as its node commits it.
fn version_commit(n: u128) -> serde_json::Value {
    let version = version_id(n);
    let (document, layer) = (digest(&version), format!("uuid7:{TENANT}-{}", instance(n)));
    let object = |name: &str| json!({"name": name, "bytes": 4096, "copy": copy(name), "new": true});
    json!({
        "caller": node_json(&node("node-a", 1)),
        "commit": {
            "version": {
                "id": version, "sequence": 0, "taken_at_ms": START_MS, "data_disk_bytes": 1 << 30,
                "labels": {}, "keep": false, "durability": "uploading", "expires_at_ms": START_MS + 1_000
            },
            "origin_id": "o1",
            "document": document,
            "objects": [object(&document), object(&layer)],
            "commit_not_after": START_MS + 300_000,
            "sent": true
        }
    })
}

fn version_id(n: u128) -> String {
    let sandbox = SandboxId::parse(&sandbox("tagaaaaa", n)).unwrap();
    DiskVersionId::new(sandbox, instance(n)).to_string()
}

/// One row at least of each large table, by the writes that make them. Answers the tenant of the
/// templates and the policies.
async fn first_rows(h: &Harness) -> String {
    let a = node("node-a", 1);
    register(h, &a, "tagaaaaa").await;
    let commit = Commit::new(&sandbox("tagaaaaa", 1), 0, 1);
    h.post("/internal/v1/archives/commits", API, commit.body(&a))
        .await
        .expect(200);
    allow_versions(h, 1_000, 1_000_000);
    let commits = "/internal/v1/disk-versions/commits";
    let answer = h.post(commits, API, version_commit(1)).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    let reports = "/internal/v1/disk-version-index/reports";
    h.post(reports, API, version_report(3)).await.expect(200);
    let create = create_operation(op(1), TENANT, "k1", "a");
    h.post("/internal/v1/operations", API, create)
        .await
        .expect(201);
    let t = tenant(h, "acme").await;
    let template = registration(&t, "base", &template_artifact(&t, 1), "o1");
    h.post("/internal/v1/templates", API, template)
        .await
        .expect(201);
    let policy = format!("/internal/v1/tenants/{t}/network-policies/p/versions/v1");
    h.put(&policy, API, policy_document("203.0.113.0/24"))
        .await
        .expect(200);
    t
}

#[tokio::test(flavor = "multi_thread")]
async fn no_call_of_a_loop_reads_a_large_table_from_end_to_end() {
    let Some(own) = tokio::task::spawn_blocking(OwnDatabase::new).await.unwrap() else {
        return;
    };
    let h = Harness::on(Some(own.url.clone()), CallBounds::default());
    let t = first_rows(&h).await;
    tokio::task::block_in_place(|| judge(&h, &own, &t));
}

fn judge(h: &Harness, own: &OwnDatabase, t: &str) {
    h.write(fill).unwrap();
    let mut client = Client::connect(&own.url, NoTls).unwrap();
    client.batch_execute("ANALYZE").unwrap();

    let (a, b) = (node("node-a", 1), sandbox("tagaaaaa", 1));
    let artifact = template_artifact(TENANT, 0x10_0000 + 7);
    let names: Vec<String> = (0..1_000).map(|i| digest(&format!("filled-{i}"))).collect();
    let keys: Vec<String> = names
        .iter()
        .map(|name| format!("blobs/{name}.{}", copy(name)))
        .collect();
    let states = serde_json::from_value(json!({"sandbox_ids": [b]})).unwrap();
    let query = serde_json::from_value(json!({
        "tenant_id": TENANT, "kind": "snapshot", "after": artifact, "limit": PAGE
    }))
    .unwrap();
    let known = serde_json::from_value(json!({
        "operations": [{"operation_id": op(1).to_string(), "revision": 1}]
    }))
    .unwrap();
    let reach = serde_json::from_value(json!({"keys": keys})).unwrap();
    let present = serde_json::from_value(json!({"names": names})).unwrap();
    let sync = serde_json::from_value(json!({
        "tenant_id": t, "limit": 128,
        "required": [{"policy_id": "p", "version": "v1"}]
    }))
    .unwrap();
    let prune = serde_json::from_value(json!({"retention_secs": 86_400, "limit": PAGE})).unwrap();
    let next = Commit::new(&sandbox("tagaaaaa", 2), 0, 2);
    let commit = serde_json::from_value(next.body(&a)).unwrap();
    let document = serde_json::from_value(policy_document("198.51.100.0/24")).unwrap();
    let version = version_id(1);
    let version_commit = serde_json::from_value(version_commit(2)).unwrap();
    let report = serde_json::from_value(version_report(4)).unwrap();
    let all = json!({"tenant_id": TENANT, "limit": 100});
    let mut one = all.clone();
    one["sandbox_id"] = json!(sandbox("tagaaaaa", 0x10_0000 + 7));
    let [all, one] = [all, one].map(|query| serde_json::from_value(query).unwrap());
    // A page of the roster: its range is empty here, and the rows of others are not read.
    let page = json!({"after": sandbox("tagaaaaa", 5), "disks": []});
    let roster = json!({"caller": node_json(&a), "roster": page});
    let roster = serde_json::from_value(roster).unwrap();
    let ends = |view: InternalOperationView| assert_eq!(view.operation_id, op(1));

    type Body<'a> = Box<dyn Fn(&mut dyn Tx) -> Result<()> + Sync + 'a>;
    macro_rules! cases {
        ($($name:literal => |$tx:ident| $call:expr;)*) => {
            [$(($name, Box::new(|$tx: &mut dyn Tx| $call.map(drop)) as Body<'_>),)*]
        };
    }
    let every = [OperationKind::Fork, OperationKind::TemplatePrepare];
    let reads = cases! {
        "an anchor" => |tx| anchors::get(tx, &b);
        "pending anchors" => |tx| anchors::pending(tx, Some(&b), PAGE);
        "replicated anchors" => |tx| anchors::replicated(tx, "node-a", &a.instance_uid.to_string(), Some(&b), PAGE);
        "archived anchors" => |tx| anchors::archived(tx, TENANT, Some(&b), PAGE);
        "states of anchors" => |tx| anchors::states(tx, &states);
        "an operation" => |tx| operations::get(tx, &op(1)).map(ends);
        "changed operations" => |tx| operations::changed(tx, &known);
        "open operations" => |tx| operations::pending(tx, &[], 0, PAGE);
        "open operations of a kind" => |tx| operations::pending(tx, &every, 0, PAGE);
        "expired operations" => |tx| operations::expired(tx, &[], START_MS + 1, None, PAGE);
        "a page of artifacts" => |tx| artifacts::query(tx, &query);
        "an artifact" => |tx| artifacts::read(tx, &artifact, Some(TENANT), true);
        "reach of objects" => |tx| condemnations::reach(tx, "o1", &reach);
        "present copies" => |tx| held::present(tx, "o1", &present);
        "condemnations" => |tx| condemnations::list(tx, "o1");
        "the template catalog" => |tx| templates::catalog(tx, None, PAGE);
        "distributed templates" => |tx| templates::distributed(tx);
        "a tenant's templates" => |tx| templates::list(tx, t, None, PAGE);
        "toolkits" => |tx| toolkits::catalog(tx);
        "pushed toolkits" => |tx| toolkits::pushed(tx);
        "handoffs" => |tx| handoffs::list(tx, None, PAGE);
        "notices" => |tx| notices::page(tx, 0, PAGE);
        "a sync of policies" => |tx| network::sync(tx, &sync);
        "the record of a disk version" => |tx| disk_versions::record(tx, &version, TENANT);
        "the disk versions of a tenant" => |tx| disk_version_index::query(tx, &all);
        "the disk versions of a sandbox" => |tx| disk_version_index::query(tx, &one);
        "what disk versions take" => |tx| disk_version_index::usage_page(tx, TENANT, None, 100);
        "disk versions past their end" => |tx| disk_versions::due(tx, -10_000_000, None, PAGE);
    };
    let writes = cases! {
        "an archive commit" => |tx| archives::commit(tx, &commit);
        "a policy version" => |tx| network::publish(tx, t, "p", "v2", &document);
        "a prune" => |tx| retention::prune(tx, &prune);
        "a prune of contents" => |tx| network::prune_contents(tx, PAGE);
        "a commit of a disk version" => |tx| disk_versions::commit(tx, &version_commit);
        "the end of a disk version" => |tx| disk_versions::expire(tx, &version, -10_000);
        "a prune of disk versions" => |tx| disk_versions::prune(tx, PAGE);
        "a report of disk versions" => |tx| disk_version_index::report(tx, &report);
        "a roster of disk versions" => |tx| disk_version_index::roster(tx, &roster);
        "a prune of the disks" => |tx| disk_version_index::prune(tx, PAGE);
    };

    let mut before = counts(h, &mut client);
    let mut failures = Vec::new();
    for (is_write, (name, body)) in
        (reads.iter().map(|case| (false, case))).chain(writes.iter().map(|case| (true, case)))
    {
        if is_write {
            h.write(body)
        } else {
            h.read(body)
        }
        .unwrap_or_else(|error| panic!("{name}: {error}"));
        let now = counts(h, &mut client);
        let bad = excess(&before, &now);
        if !bad.is_empty() {
            failures.push(format!("{name}: {}", bad.join(", ")));
        }
        before = now;
    }

    // A statement that no index helps is caught.
    h.read(|tx| {
        let none = [Cond::Eq("updated_at", Cell::Int(1))];
        tx.count(Table::Anchors, &none)
    })
    .unwrap();
    let planted = excess(&before, &counts(h, &mut client));
    assert_eq!(planted.len(), 1, "{planted:?}");
    drop(client);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

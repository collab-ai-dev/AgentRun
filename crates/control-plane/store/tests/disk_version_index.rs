#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The disk versions of a tenant in all its sandboxes: what a report changes and what it leaves,
//! in whatever order reports and commits come, and what a tenant reads of them.

mod support;

use std::collections::BTreeSet;

use agentrun_cp_store::backend::{Cond, Row, Select, Value as Cell};
use agentrun_cp_store::logic::disk_version_index::{self as index, ENDS_MAX, REPORT_ROWS};
use agentrun_cp_store::logic::disk_versions::{self, ENDED_RETENTION_MS};
use agentrun_cp_store::logic::nodes;
use agentrun_cp_store::schema::Table;
use agentrun_identity::{DiskVersionId, NodeTag, SandboxId, TenantId};
use agentrun_internal_api::models::{
    DiskVersionIndexQuery, NodeInstanceKey, StoreDiskVersionCommit, StoreDiskVersionReport,
};
use serde_json::{Value, json};
use support::*;

const REPORTS: &str = "/internal/v1/disk-version-index/reports";
const ROSTERS: &str = "/internal/v1/disk-version-index/rosters";
const QUERY: &str = "/internal/v1/disk-version-index:query";
const TAG: &str = "tagaaaaa";
const MIB: i64 = 1 << 20;
const DAY_MS: i64 = 86_400_000;

/// Version `n` of the sandbox `sandbox_id`.
fn version_id(sandbox_id: &str, n: u128) -> String {
    let sandbox = SandboxId::parse(sandbox_id).unwrap();
    DiskVersionId::new(sandbox, instance(n)).to_string()
}

/// Version `n` of `sb` as its node tells of it, taken `n` seconds after the start.
fn version(sb: &str, n: u128) -> Value {
    json!({
        "id": version_id(sb, n),
        "sequence": n as u64,
        "taken_at_ms": START_MS + 1_000 * n as i64,
        "data_disk_bytes": 64 * MIB,
        "labels": {"step": format!("s{n}")},
        "keep": false,
        "durability": "local"
    })
}

fn with(mut version: Value, name: &str, value: Value) -> Value {
    version[name] = value;
    version
}

/// What changed of `sb`: the digests are names, since the store compares them and no more.
fn change(sb: &str, base: Option<&str>, now: &str) -> Value {
    let mut change = json!({
        "sandbox_id": sb,
        "digest": digest(now),
        "size_bytes": 64 * MIB,
        "held_bytes": 8 * MIB
    });
    if let Some(base) = base {
        change["base"] = json!(digest(base));
    }
    change
}

fn gone(sb: &str) -> Value {
    with(change(sb, None, ""), "gone", json!(true))
}

/// A cell with one node, and [`TENANT`] with bounds of its own.
async fn cell() -> (Harness, NodeInstanceKey) {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, TAG).await;
    allow_versions(&h, 100, 100);
    (h, a)
}

/// Reports `changes`; the sandboxes that the store wants whole.
async fn report(h: &Harness, a: &NodeInstanceKey, changes: &[Value]) -> Vec<String> {
    let body = json!({"caller": node_json(a), "report": {"disks": changes}});
    whole(h.post(REPORTS, API, body).await)
}

fn whole(reply: Reply) -> Vec<String> {
    serde_json::from_value(reply.expect(200)["whole"].clone()).unwrap()
}

async fn roster(h: &Harness, a: &NodeInstanceKey, roster: Value) -> Vec<String> {
    let body = json!({"caller": node_json(a), "roster": roster});
    whole(h.post(ROSTERS, API, body).await)
}

async fn page(h: &Harness, ask: Value) -> Value {
    let mut query = json!({"tenant_id": TENANT, "limit": 100});
    for (name, value) in ask.as_object().unwrap() {
        query[name] = value.clone();
    }
    h.post(QUERY, API, query).await.expect(200).clone()
}

/// The versions of a page with their states, by their sequence numbers.
fn states(page: &Value) -> Vec<(u64, String)> {
    let of = |entry: &Value| {
        let state = entry["state"].as_str().unwrap().to_owned();
        (entry["version"]["sequence"].as_u64().unwrap(), state)
    };
    page["versions"]
        .as_array()
        .unwrap()
        .iter()
        .map(of)
        .collect()
}

fn told(expected: &[(u64, &str)]) -> Vec<(u64, String)> {
    let one = |(n, state): &(u64, &str)| (*n, (*state).to_owned());
    expected.iter().map(one).collect()
}

async fn usage(h: &Harness) -> Vec<Value> {
    let path = format!("/internal/v1/disk-version-usage?tenant_id={TENANT}");
    let page = h.get(&path, API).await.expect(200).clone();
    page["disks"].as_array().unwrap().clone()
}

/// The commit that makes version `n` of `sb` durable.
fn commit(a: &NodeInstanceKey, sb: &str, n: u128) -> StoreDiskVersionCommit {
    let document = digest(&format!("document {n}"));
    serde_json::from_value(json!({
        "caller": node_json(a),
        "commit": {
            "version": with(version(sb, n), "durability", json!("uploading")),
            "origin_id": "o1",
            "document": document,
            "objects": [{"name": document, "bytes": 100, "copy": copy(&document), "new": true}],
            "commit_not_after": START_MS + 300_000,
            "sent": true
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn a_report_is_applied_over_the_list_that_it_stands_on_and_over_no_other() {
    let (h, a) = cell().await;
    let sb = sandbox(TAG, 1);
    // A difference over a list that the store has not.
    let mut second = change(&sb, Some("1"), "2");
    second["versions"] = json!([version(&sb, 3)]);
    second["dropped"] = json!([version_id(&sb, 1)]);
    assert_eq!(
        report(&h, &a, std::slice::from_ref(&second)).await,
        std::slice::from_ref(&sb)
    );
    assert_eq!(page(&h, json!({})).await["versions"], json!([]));

    let mut first = change(&sb, None, "1");
    first["versions"] = json!([version(&sb, 1), version(&sb, 2)]);
    assert!(
        report(&h, &a, std::slice::from_ref(&first))
            .await
            .is_empty()
    );
    let both = told(&[(2, "local"), (1, "local")]);
    assert_eq!(states(&page(&h, json!({})).await), both);

    assert!(
        report(&h, &a, std::slice::from_ref(&second))
            .await
            .is_empty()
    );
    let after = told(&[(3, "local"), (2, "local")]);
    assert_eq!(states(&page(&h, json!({})).await), after);
    // The same one again is no change, and an older one is asked for whole.
    assert!(
        report(&h, &a, std::slice::from_ref(&second))
            .await
            .is_empty()
    );
    assert_eq!(usage(&h).await[0]["dropped_versions"], 1);
    let mut late = change(&sb, Some("0"), "1");
    late["versions"] = json!([version(&sb, 1)]);
    assert_eq!(report(&h, &a, &[late]).await, std::slice::from_ref(&sb));
    assert_eq!(states(&page(&h, json!({})).await), after);

    // The whole list says what is there: what it does not name goes, but not what ended.
    let mut third = change(&sb, Some("2"), "3");
    third["ended"] = json!([{"version": version(&sb, 2), "ended_at_ms": START_MS + 7_000}]);
    assert!(report(&h, &a, &[third]).await.is_empty());
    let mut whole = change(&sb, None, "4");
    whole["versions"] = json!([version(&sb, 4)]);
    assert!(report(&h, &a, &[whole]).await.is_empty());
    let left = told(&[(4, "local"), (2, "ended")]);
    let listed = page(&h, json!({})).await;
    assert_eq!(states(&listed), left);
    // No end is later than the store's own clock.
    assert_eq!(listed["versions"][1]["ended_at_ms"], json!(START_MS));

    // A version that ended stays as it was.
    let mut again = change(&sb, Some("4"), "5");
    again["versions"] = json!([with(version(&sb, 2), "keep", json!(true))]);
    again["dropped"] = json!([version_id(&sb, 1)]);
    assert!(report(&h, &a, &[again]).await.is_empty());
    let listed = page(&h, json!({})).await;
    assert_eq!(states(&listed), left);
    assert_eq!(listed["versions"][1]["version"]["keep"], json!(false));
    assert_eq!(usage(&h).await[0]["dropped_versions"], 1);
}

#[tokio::test]
async fn a_node_tells_only_of_its_own_and_only_what_is_whole() {
    let (h, a) = cell().await;
    let b = node("node-b", 2);
    register(&h, &b, "tagbbbbb").await;
    let sb = sandbox(TAG, 1);
    let mut one = change(&sb, None, "1");
    one["versions"] = json!([version(&sb, 1)]);
    let send = async |caller: &NodeInstanceKey, changes: Value| {
        let body = json!({"caller": node_json(caller), "report": {"disks": changes}});
        h.post(REPORTS, API, body).await
    };
    send(&b, json!([one])).await.refused(403, "forbidden");
    let other = node("node-a", 9);
    send(&other, json!([one]))
        .await
        .refused(409, "operation_superseded");
    let twice = json!([one, one]);
    send(&a, twice).await.refused(400, "invalid_request");
    let mut foreign = one.clone();
    foreign["versions"] = json!([version(&sandbox(TAG, 2), 1)]);
    send(&a, json!([foreign]))
        .await
        .refused(400, "invalid_request");
    let mut both = one.clone();
    both["dropped"] = json!([version_id(&sb, 1)]);
    send(&a, json!([both]))
        .await
        .refused(400, "invalid_request");
    let many: Vec<Value> = (1..=80).map(|n| version(&sb, n)).collect();
    let many = with(one.clone(), "versions", json!(many));
    send(&a, json!([many]))
        .await
        .refused(400, "invalid_request");
    let body = json!({"caller": node_json(&b), "roster": {"disks": [{"sandbox_id": sb, "digest": digest("1")}]}});
    h.post(ROSTERS, API, body).await.refused(403, "forbidden");
    let outside = json!({"after": sb, "disks": [{"sandbox_id": sb, "digest": digest("1")}]});
    let body = json!({"caller": node_json(&a), "roster": outside});
    h.post(ROSTERS, API, body)
        .await
        .refused(400, "invalid_request");
    assert_eq!(page(&h, json!({})).await["versions"], json!([]));
    assert!(usage(&h).await.is_empty());
}

/// The digest is over what the list holds: a version that was taken and deleted between two
/// reports is in neither of them, and its end is told over a list that the store has already.
#[tokio::test]
async fn a_version_that_came_and_ended_between_two_reports_is_listed_as_ended() {
    let (h, a) = cell().await;
    let sb = sandbox(TAG, 1);
    let mut first = change(&sb, None, "1");
    first["versions"] = json!([version(&sb, 1)]);
    assert!(report(&h, &a, &[first]).await.is_empty());
    let ended = json!([{"version": version(&sb, 2), "ended_at_ms": START_MS}]);
    let mut same = with(change(&sb, Some("1"), "1"), "ended", ended);
    // What it names beside the ends is there already, whatever it says.
    same["dropped"] = json!([version_id(&sb, 1)]);
    for _ in 0..2 {
        assert!(report(&h, &a, std::slice::from_ref(&same)).await.is_empty());
        assert_eq!(
            states(&page(&h, json!({})).await),
            told(&[(2, "ended"), (1, "local")])
        );
    }
    assert_eq!(usage(&h).await[0]["dropped_versions"], 0);
}

fn orders(of: &[usize]) -> Vec<Vec<usize>> {
    if of.is_empty() {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for (place, first) in of.iter().enumerate() {
        let mut rest = of.to_vec();
        rest.remove(place);
        for mut order in orders(&rest) {
            order.insert(0, *first);
            all.push(order);
        }
    }
    all
}

#[tokio::test]
async fn every_order_of_three_reports_and_a_commit_ends_at_the_same_list() {
    let (h, a) = cell().await;
    for (round, order) in orders(&[0, 1, 2, 3]).into_iter().enumerate() {
        let sb = sandbox(TAG, 100 + round as u128);
        // One version is on its way to the origin, one is dropped, and one is amended.
        let sent = with(version(&sb, 1), "durability", json!("uploading"));
        let mut first = change(&sb, None, "1");
        first["versions"] = json!([sent, version(&sb, 2)]);
        let mut second = change(&sb, Some("1"), "2");
        second["versions"] = json!([version(&sb, 3)]);
        second["dropped"] = json!([version_id(&sb, 2)]);
        let durable = with(version(&sb, 1), "durability", json!("durable"));
        let amended = with(version(&sb, 3), "keep", json!(true));
        let mut third = change(&sb, Some("2"), "3");
        third["versions"] = json!([durable, amended]);
        let steps = [first, second, third];
        let mut asked = false;
        let mut recorded = false;
        for step in &order {
            if *step == 3 {
                let commit = commit(&a, &sb, 1);
                h.write(|tx| disk_versions::commit(tx, &commit)).unwrap();
                recorded = true;
            } else {
                asked |= !report(&h, &a, &steps[*step..=*step]).await.is_empty();
            }
            // Whatever came before: a version that is recorded is durable, and never else.
            let now = page(&h, json!({"sandbox_id": sb})).await;
            for (n, state) in states(&now) {
                assert_eq!(state == "durable", recorded && n == 1, "{order:?}: {now}");
            }
            assert!(!recorded || states(&now).iter().any(|(n, _)| *n == 1));
        }
        // The node sends the whole list where it is asked to.
        if asked {
            let mut whole = change(&sb, None, "3");
            whole["versions"] = steps[2]["versions"].clone();
            assert!(report(&h, &a, &[whole]).await.is_empty());
        }
        let now = page(&h, json!({"sandbox_id": sb})).await;
        let last = told(&[(3, "local"), (1, "durable")]);
        assert_eq!(states(&now), last, "{order:?}");
        assert_eq!(now["versions"][0]["version"]["keep"], true, "{order:?}");
        // What it stands on is the last list: the next difference is applied.
        let next = change(&sb, Some("3"), "4");
        assert!(report(&h, &a, &[next]).await.is_empty(), "{order:?}");
    }
}

#[tokio::test]
async fn the_end_of_a_sandbox_is_one_row_and_ends_what_is_not_durable() {
    let (h, a) = cell().await;
    let sb = sandbox(TAG, 1);
    // Nothing is known of it: its end is no news.
    assert!(report(&h, &a, &[gone(&sb)]).await.is_empty());
    let mut all = change(&sb, None, "1");
    all["versions"] = json!([version(&sb, 1), version(&sb, 2)]);
    assert!(report(&h, &a, std::slice::from_ref(&all)).await.is_empty());
    let commit = commit(&a, &sb, 1);
    h.write(|tx| disk_versions::commit(tx, &commit)).unwrap();
    // Another count of the same version from its node changes the labels of a durable one.
    let mut amended = with(version(&sb, 1), "durability", json!("durable"));
    amended["labels"] = json!({"step": "new"});
    amended["amendments"] = json!(1);
    let mut second = change(&sb, Some("1"), "2");
    second["versions"] = json!([amended]);
    assert!(report(&h, &a, &[second]).await.is_empty());
    let read = page(&h, json!({"labels": {"step": "new"}})).await;
    assert_eq!(states(&read), told(&[(1, "durable")]));

    h.clock.advance(10_000);
    assert!(report(&h, &a, &[gone(&sb)]).await.is_empty());
    let after = told(&[(2, "ended"), (1, "durable")]);
    let listed = page(&h, json!({})).await;
    assert_eq!(states(&listed), after);
    let ended_at = h.clock_ms();
    assert_eq!(listed["versions"][0]["ended_at_ms"], json!(ended_at));
    let used = usage(&h).await;
    assert_eq!(used[0]["ended_at_ms"], json!(ended_at));
    assert_eq!(used[0]["held_mib_seconds"], 80);
    // A second end is no other, and nothing is held after it.
    h.clock.advance(10_000);
    assert!(report(&h, &a, &[gone(&sb)]).await.is_empty());
    assert_eq!(usage(&h).await, used);
    // The store of a sandbox that the roster ended by mistake lives again with its whole list,
    // and only with that.
    let base = change(&sb, Some("2"), "3");
    assert_eq!(report(&h, &a, &[base]).await, std::slice::from_ref(&sb));
    assert!(report(&h, &a, &[all]).await.is_empty());
    let living = told(&[(2, "local"), (1, "durable")]);
    assert_eq!(states(&page(&h, json!({})).await), living);
    h.clock.advance(1_000);
    assert_eq!(usage(&h).await[0]["held_mib_seconds"], 88);
}

#[tokio::test]
async fn the_roster_ends_what_it_does_not_name_and_asks_for_what_differs() {
    let (h, a) = cell().await;
    let mut ids: Vec<String> = (1..=5).map(|n| sandbox(TAG, n)).collect();
    ids.sort();
    for sb in &ids[..4] {
        let mut all = change(sb, None, "1");
        all["versions"] = json!([version(sb, 1)]);
        assert!(report(&h, &a, &[all]).await.is_empty());
    }
    let named = |sb: &str, list: &str| json!({"sandbox_id": sb, "digest": digest(list)});
    // The first page speaks for the first two alone, and says nothing of the others.
    let first = json!({"upto": ids[1], "disks": [named(&ids[0], "1")]});
    assert!(roster(&h, &a, first).await.is_empty());
    let open = |page: &[Value]| -> Vec<String> {
        let open = page.iter().filter(|disk| disk.get("ended_at_ms").is_none());
        open.map(|disk| disk["sandbox_id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(
        open(&usage(&h).await),
        [&ids[0], &ids[2], &ids[3]].map(Clone::clone)
    );
    // One is another list now, and one the store never heard of.
    let disks = [
        named(&ids[2], "1"),
        named(&ids[3], "2"),
        named(&ids[4], "1"),
    ];
    let last = json!({"after": ids[1], "disks": disks});
    assert_eq!(roster(&h, &a, last).await, ids[3..].to_vec());

    // A node that has none says so; of another node nothing ends.
    let b = node("node-b", 2);
    register(&h, &b, "tagbbbbb").await;
    assert!(roster(&h, &b, json!({"disks": []})).await.is_empty());
    assert_eq!(open(&usage(&h).await).len(), 3);
    assert!(roster(&h, &a, json!({"disks": []})).await.is_empty());
    assert!(open(&usage(&h).await).is_empty());
}

/// Writes `count` sandboxes of `a` with a list each, without their versions.
fn many_disks(h: &Harness, count: i64) {
    let rows: Vec<Row> = (0..count)
        .map(|n| {
            let id = sandbox(TAG, 10_000 + n as u128);
            let values = vec![
                Cell::text(id),
                Cell::text(TENANT),
                Cell::text("node-a"),
                Cell::text(digest("1")),
                Cell::Int(MIB),
                Cell::Int(MIB),
                Cell::Int(0),
                Cell::Int(0),
                Cell::Int(START_MS),
                Cell::Int(1),
                Cell::opt_int(None),
            ];
            Row::new(Table::DiskVersionDisks, values).unwrap()
        })
        .collect();
    h.write(|tx| tx.insert_all(Table::DiskVersionDisks, &rows))
        .unwrap();
}

#[tokio::test]
async fn a_node_that_lost_its_disk_ends_everything_a_few_at_a_time() {
    let (h, a) = cell().await;
    many_disks(&h, ENDS_MAX + 10);
    let request = serde_json::from_value(json!({
        "caller": node_json(&a), "roster": {"disks": []}
    }))
    .unwrap();
    let (_, more) = h.write(|tx| index::roster(tx, &request)).unwrap();
    assert!(more);
    let open = |h: &Harness| {
        let open = [Cond::Eq("open", Cell::Int(1))];
        h.read(|tx| tx.count(Table::DiskVersionDisks, &open))
            .unwrap()
    };
    assert_eq!(open(&h), 10);
    assert!(roster(&h, &a, json!({"disks": []})).await.is_empty());
    assert_eq!(open(&h), 0);
}

#[tokio::test]
async fn a_state_is_what_holds_when_it_is_read() {
    let (h, a) = cell().await;
    let sb = sandbox(TAG, 1);
    let ends = with(version(&sb, 2), "expires_at_ms", json!(START_MS + 60_000));
    let sent = with(version(&sb, 3), "durability", json!("uploading"));
    // What a node calls durable and the store has no record of is on that node alone.
    let unknown = with(version(&sb, 4), "durability", json!("durable"));
    let mut all = change(&sb, None, "1");
    all["versions"] = json!([version(&sb, 1), ends, sent, unknown, version(&sb, 5)]);
    assert!(report(&h, &a, &[all]).await.is_empty());
    let commit = commit(&a, &sb, 5);
    h.write(|tx| disk_versions::commit(tx, &commit)).unwrap();
    let states_of = async || states(&page(&h, json!({})).await);
    let mut expected = [
        (5, "durable"),
        (4, "local"),
        (3, "uploading"),
        (2, "local"),
        (1, "local"),
    ];
    assert_eq!(states_of().await, told(&expected));
    h.clock.advance(60_000);
    expected[3].1 = "ended";
    assert_eq!(states_of().await, told(&expected));

    // The node leaves: what it alone had is lost, unless it comes back.
    let run = a.instance_uid.to_string();
    h.write(|tx| nodes::retire(tx, "node-a", &run)).unwrap();
    for place in [1, 2, 4] {
        expected[place].1 = "lost";
    }
    assert_eq!(states_of().await, told(&expected));
    let one = format!(
        "/internal/v1/disk-version-index/{}?tenant_id=",
        version_id(&sb, 1)
    );
    let read = h.get(&format!("{one}{TENANT}"), API).await;
    assert_eq!(read.expect(200)["state"], "lost");
    h.get(&format!("{one}bbbbbbbb"), API)
        .await
        .refused(404, "not_found");
    let used = usage(&h).await[0]["held_mib_seconds"].clone();
    assert_eq!(used, 480);
    h.clock.advance(60_000);
    assert_eq!(usage(&h).await[0]["held_mib_seconds"], used);

    register(&h, &node("node-a", 2), TAG).await;
    let back = states_of().await;
    assert_eq!(back[1..3], told(&[(4, "local"), (3, "uploading")]));
    let lost = page(&h, json!({"state": "lost"})).await;
    assert_eq!(lost["versions"], json!([]));
    let durable = page(&h, json!({"state": "durable"})).await;
    assert_eq!(states(&durable), told(&[(5, "durable")]));
}

/// Writes `count` versions of one sandbox, all of the tenant, `each` of one millisecond.
fn many_versions(h: &Harness, sb: &str, from: u128, count: u128, each: u128) {
    let rows: Vec<Row> = (from..from + count)
        .map(|n| {
            let at = START_MS + (n / each) as i64;
            let body = with(version(sb, n), "taken_at_ms", json!(at));
            let values = vec![
                Cell::text(version_id(sb, n)),
                Cell::text(TENANT),
                Cell::Int(at),
                Cell::text("local"),
                Cell::opt_int(None),
                Cell::opt_int(None),
                Cell::opt_int(None),
                Cell::text("[]"),
                Cell::text(body.to_string()),
            ];
            Row::new(Table::DiskVersions, values).unwrap()
        })
        .collect();
    for rows in rows.chunks(1_000) {
        h.write(|tx| tx.insert_all(Table::DiskVersions, rows))
            .unwrap();
    }
}

#[tokio::test]
async fn a_page_goes_on_after_the_last_row_that_was_looked_at() {
    let (h, a) = cell().await;
    let (sb, few) = (sandbox(TAG, 1), sandbox(TAG, 2));
    assert!(report(&h, &a, &[change(&sb, None, "1")]).await.is_empty());
    let mut ten = change(&few, None, "1");
    let versions: Vec<Value> = (1..=10).map(|n| version(&few, n)).collect();
    ten["versions"] = json!(versions);
    assert!(report(&h, &a, &[ten]).await.is_empty());
    // Seven of each millisecond: every page ends among some of the same time.
    many_versions(&h, &sb, 100, 12_000, 7);
    let mut seen = BTreeSet::new();
    let mut after = Value::Null;
    let mut last = None;
    loop {
        let mut ask = json!({"limit": 1_000});
        if !after.is_null() {
            ask["after"] = after.clone();
        }
        let page = page(&h, ask).await;
        for entry in page["versions"].as_array().unwrap() {
            let version = &entry["version"];
            let id = version["id"].as_str().unwrap().to_owned();
            let place = (version["taken_at_ms"].as_i64().unwrap(), id.clone());
            assert!(last.is_none_or(|last| place < last), "the order goes down");
            last = Some(place);
            assert!(seen.insert(id), "a version is listed once");
        }
        after = page["next"].clone();
        if after.is_null() {
            break;
        }
    }
    assert_eq!(seen.len(), 12_010);

    // A label that none has: 5,000 rows are looked at for a page, and it says where it ended.
    let mut pages = Vec::new();
    let mut ask = json!({"labels": {"step": "none"}});
    loop {
        let page = page(&h, ask.clone()).await;
        assert_eq!(page["versions"], json!([]));
        pages.push(!page["next"].is_null());
        if page["next"].is_null() {
            break;
        }
        ask["after"] = page["next"].clone();
    }
    assert_eq!(pages, [true, true, false]);

    // One sandbox of many: its own range is read, and in the order of time.
    let own = page(&h, json!({"sandbox_id": few, "limit": 4})).await;
    assert_eq!(states(&own).len(), 4);
    assert_eq!(own["versions"][0]["version"]["id"], version_id(&few, 10));
    let times = json!({
        "sandbox_id": few,
        "taken_from_ms": START_MS + 3_000,
        "taken_before_ms": START_MS + 6_000
    });
    let some = states(&page(&h, times).await);
    assert_eq!(some, told(&[(5, "local"), (4, "local"), (3, "local")]));

    // Another tenant finds none of them, whatever it names.
    let mut foreign = json!({"tenant_id": "bbbbbbbb", "sandbox_id": few});
    assert_eq!(page(&h, foreign.clone()).await["versions"], json!([]));
    foreign = json!({"tenant_id": "bbbbbbbb", "after": own["next"]});
    assert_eq!(page(&h, foreign).await["versions"], json!([]));
}

#[tokio::test]
async fn usage_never_goes_down() {
    let (h, a) = cell().await;
    let sb = sandbox(TAG, 1);
    let mut before = 0;
    let mut grows = async |h: &Harness| {
        let now = usage(h).await[0]["held_mib_seconds"].as_u64().unwrap();
        assert!(now >= before, "{now} after {before}");
        before = now;
        now
    };
    // One byte is a whole MiB, and parts of a second are counted with the next.
    let first = with(change(&sb, None, "1"), "held_bytes", json!(1));
    assert!(report(&h, &a, &[first]).await.is_empty());
    h.clock.advance(1_500);
    assert_eq!(grows(&h).await, 1);
    let grown = with(change(&sb, Some("1"), "2"), "held_bytes", json!(3 * MIB));
    assert!(report(&h, &a, &[grown]).await.is_empty());
    h.clock.advance(1_500);
    assert_eq!(grows(&h).await, 1 + 3 * 2);
    let less = with(change(&sb, Some("2"), "3"), "held_bytes", json!(0));
    assert!(report(&h, &a, &[less]).await.is_empty());
    h.clock.advance(5_000);
    assert_eq!(grows(&h).await, 7);
    // The roster ends it, and a clock that went back takes nothing.
    assert!(roster(&h, &a, json!({"disks": []})).await.is_empty());
    h.clock.set(START_MS);
    assert_eq!(grows(&h).await, 7);

    let page = h
        .get(
            &format!("/internal/v1/disk-version-usage?tenant_id={TENANT}&limit=1"),
            API,
        )
        .await;
    let page = page.expect(200);
    assert_eq!(page["next"], json!(null), "a full page may be the last");
    assert_eq!(page["durable"]["versions_max"], 100);
    let after = format!("/internal/v1/disk-version-usage?tenant_id={TENANT}&after={sb}");
    assert_eq!(h.get(&after, API).await.expect(200)["disks"], json!([]));
}

#[tokio::test]
async fn what_ended_is_forgotten_after_its_time_and_so_is_a_node_that_never_came_back() {
    let (h, a) = cell().await;
    let (ended, left) = (sandbox(TAG, 1), sandbox(TAG, 2));
    for sb in [&ended, &left] {
        let mut all = change(sb, None, "1");
        all["versions"] = json!([version(sb, 1), version(sb, 2)]);
        assert!(report(&h, &a, &[all]).await.is_empty());
    }
    let commit = commit(&a, &ended, 1);
    h.write(|tx| disk_versions::commit(tx, &commit)).unwrap();
    assert!(report(&h, &a, &[gone(&ended)]).await.is_empty());
    h.clock.advance(1_000);
    let run = a.instance_uid.to_string();
    h.write(|tx| nodes::retire(tx, "node-a", &run)).unwrap();
    let prune = |h: &Harness| while h.write(|tx| index::prune(tx, 256)).unwrap() {};
    prune(&h);
    assert_eq!(usage(&h).await.len(), 2);

    // A durable version stays after everything else of its sandbox.
    h.clock.advance(ENDED_RETENTION_MS);
    prune(&h);
    let used = usage(&h).await;
    assert_eq!(used.len(), 1);
    assert_eq!(used[0]["sandbox_id"], json!(left));
    assert_eq!(used[0].get("ended_at_ms"), None);
    assert_eq!(
        states(&page(&h, json!({"sandbox_id": ended})).await),
        told(&[(1, "durable")])
    );

    // The node has been away for the same time: what it had ended when it left, and goes with
    // the next pass, since that is as long ago.
    h.clock.advance(DAY_MS);
    prune(&h);
    assert!(usage(&h).await.is_empty());
    assert_eq!(states(&page(&h, json!({})).await), told(&[(1, "durable")]));
}

#[tokio::test]
async fn a_report_costs_the_same_however_many_rows_it_has() {
    let (h, a) = cell().await;
    let mut cost = BTreeSet::new();
    for (round, count) in [1_u128, 10, 39].into_iter().enumerate() {
        let mut disks = Vec::new();
        for n in 1..=count {
            let sb = sandbox(TAG, 1_000 * (round as u128 + 1) + n);
            let mut all = change(&sb, None, "1");
            all["versions"] = json!([version(&sb, 1)]);
            assert!(report(&h, &a, &[all]).await.is_empty());
            let mut next = change(&sb, Some("1"), "2");
            next["versions"] = json!([with(version(&sb, 1), "keep", json!(true))]);
            disks.push(next);
        }
        assert!(2 * disks.len() <= REPORT_ROWS);
        let body = json!({"caller": node_json(&a), "report": {"disks": disks}});
        let request: StoreDiskVersionReport = serde_json::from_value(body).unwrap();
        let statements = h.write(|tx| {
            assert!(index::report(tx, &request)?.whole.is_empty());
            Ok(tx.statements())
        });
        cost.insert(statements.unwrap());
    }
    assert_eq!(cost.len(), 1, "{cost:?}");
    assert!(cost.iter().all(|cost| *cost <= 12), "{cost:?}");
}

#[test]
fn two_reports_of_new_sandboxes_at_once_leave_one_list() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let record = serde_json::from_value(node_record(&a, TAG)).unwrap();
    h.write(|tx| nodes::register(tx, &record)).unwrap();
    for round in 0..20_u128 {
        let sb = sandbox(TAG, 1 + round);
        let requests = ["1", "2"].map(|list| {
            let mut all = change(&sb, None, list);
            let n = if list == "1" { 1 } else { 2 };
            all["versions"] = json!([version(&sb, n)]);
            let body = json!({"caller": node_json(&a), "report": {"disks": [all]}});
            serde_json::from_value::<StoreDiskVersionReport>(body).unwrap()
        });
        let answers = h.race(2, |i, tx| index::report(tx, &requests[i]));
        assert!(answers.iter().all(Result::is_ok), "{answers:?}");
        // The list is that of the digest which stands: never one of both.
        let query: DiskVersionIndexQuery =
            serde_json::from_value(json!({"tenant_id": TENANT, "sandbox_id": sb, "limit": 10}))
                .unwrap();
        let page = h.read(|tx| index::query(tx, &query)).unwrap();
        let listed: Vec<u64> = page.versions.iter().map(|v| v.version.sequence).collect();
        let row = h.read(|tx| {
            let of = Select::from(Table::DiskVersionDisks);
            tx.pluck(&of.when(Cond::Eq("sandbox_id", Cell::text(&sb))), "digest")
        });
        let standing = if row.unwrap() == [Cell::text(digest("1"))] {
            1
        } else {
            2
        };
        assert_eq!(listed, [standing]);
    }
    let _ = (TenantId::parse(TENANT), NodeTag::parse(TAG));
}

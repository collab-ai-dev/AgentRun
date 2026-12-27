//! The open operations as their coordinators read them: a sweep that reaches every one whatever
//! stands before it, the expired ones by their deadline, and a tenant's bound.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeSet;

use agentrun_cp_store::logic::{Limits, operations};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{NodeInstanceKey, OperationCreateRequest, OperationKind};
use serde_json::{Value, json};
use support::*;

const OPERATIONS: &str = "/internal/v1/operations";
const PENDING: &str = "/internal/v1/operations/pending";
const EXPIRED: &str = "/internal/v1/operations/expired";

fn of_kind(n: u128, tenant: &str, kind: &str) -> Value {
    operation_of(kind, op(n), tenant, &format!("key-{n}"), "a")
}

fn request(body: Value) -> OperationCreateRequest {
    boundary::from_value(body).unwrap()
}

/// Creates the operations of `bodies`, `per_call` in each transaction.
fn seed(h: &Harness, bodies: Vec<Value>, per_call: usize) {
    let requests: Vec<_> = bodies.into_iter().map(request).collect();
    for call in requests.chunks(per_call) {
        h.write(|tx| {
            for request in call {
                operations::create(
                    tx,
                    request,
                    &Limits {
                        max_open_operations: i64::MAX,
                        ..Limits::default()
                    },
                )?;
            }
            Ok(())
        })
        .unwrap();
    }
}

fn ids(page: &Value) -> Vec<String> {
    page["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["operation"]["operation_id"].as_str().unwrap().to_owned())
        .collect()
}

/// Reads every page of a sweep; answers the operations and how many pages it took.
async fn sweep(h: &Harness, limit: usize, more: &str) -> (Vec<String>, usize) {
    let (mut all, mut after, mut pages) = (Vec::new(), 0, 0);
    loop {
        let page = h
            .get(
                &format!("{PENDING}?after={after}&limit={limit}{more}"),
                ADMIN,
            )
            .await
            .expect(200)
            .clone();
        pages += 1;
        all.extend(ids(&page));
        match page["next"].as_i64() {
            Some(next) => {
                assert!(next > after, "a cursor that does not move");
                after = next;
            }
            None => return (all, pages),
        }
    }
}

#[tokio::test]
async fn operations_nobody_can_finish_hide_no_later_one() {
    let h = Harness::new();
    let pauses = (1..=2_000).map(|n| of_kind(n, TENANT, "pause")).collect();
    seed(&h, pauses, 100);
    seed(&h, vec![of_kind(9_000, TENANT, "fork")], 1);
    // The coordinators ask for their own kinds, and find the fork in the first page.
    let first = h
        .get(
            &format!("{PENDING}?limit=64&kind=fork,template_prepare"),
            ADMIN,
        )
        .await;
    assert_eq!(ids(first.expect(200)), [op(9_000).to_string()]);
    assert_eq!(first.expect(200)["next"], Value::Null);
    // A sweep of every kind reaches it too, and names each operation once.
    let (all, pages) = sweep(&h, 256, "").await;
    assert_eq!(all.last(), Some(&op(9_000).to_string()));
    assert_eq!(all.len(), 2_001);
    assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), 2_001);
    assert!(pages > 1);
    h.get(&format!("{PENDING}?kind=fork,nothing"), ADMIN)
        .await
        .refused(400, "invalid_request");
    h.get(&format!("{PENDING}?kinds=fork"), ADMIN)
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn a_page_never_ends_inside_one_transaction_s_writes() {
    let h = Harness::new();
    seed(&h, vec![of_kind(1, TENANT, "fork")], 1);
    // Five operations of one transaction carry one stamp.
    let kinds = ["fork", "pause", "fork", "toolkit_build", "fork"];
    let together = (2..).zip(kinds).map(|(n, k)| of_kind(n, TENANT, k));
    seed(&h, together.collect(), 5);
    seed(&h, vec![of_kind(7, TENANT, "fork")], 1);
    for limit in 1..=7 {
        let (all, _) = sweep(&h, limit, "").await;
        let expected: Vec<_> = (1..=7).map(|n| op(n).to_string()).collect();
        assert_eq!(all, expected, "limit {limit}");
        let (forks, _) = sweep(&h, limit, "&kind=fork,toolkit_build").await;
        let expected: Vec<_> = [1, 2, 4, 5, 6, 7].map(|n| op(n).to_string()).into();
        assert_eq!(forks, expected, "limit {limit}");
    }
}

#[tokio::test]
async fn a_sweep_beside_creates_misses_nothing_over_two_rounds() {
    let h = Harness::new();
    seed(
        &h,
        (1..=40).map(|n| of_kind(n, TENANT, "fork")).collect(),
        1,
    );
    let mut seen = BTreeSet::new();
    let mut after = 0;
    for round in 0..2u128 {
        for step in 0..6u128 {
            let page = h
                .get(&format!("{PENDING}?after={after}&limit=10"), ADMIN)
                .await
                .expect(200)
                .clone();
            seen.extend(ids(&page));
            after = page["next"].as_i64().unwrap_or(0);
            if after == 0 {
                break;
            }
            if round == 0 {
                seed(&h, vec![of_kind(100 + step, TENANT, "fork")], 1);
            }
        }
    }
    let expected = 40
        + h.read(|tx| {
            Ok(operations::pending(tx, &[OperationKind::Fork], 0, 1_000)?
                .events
                .len())
        })
        .unwrap()
        - 40;
    assert_eq!(seen.len(), expected);
}

#[tokio::test]
async fn expired_operations_are_read_by_their_deadline() {
    let h = Harness::new();
    let at = |n: u128, kind: &str, deadline: i64| {
        let mut create = of_kind(n, TENANT, kind);
        create["deadline"] = json!(START_MS + deadline);
        create
    };
    seed(
        &h,
        vec![
            at(1, "fork", 50),
            at(2, "pause", 10),
            at(3, "pause", 10),
            at(4, "migrate", 10),
            at(5, "pause", 99),
            at(6, "pause", 100),
        ],
        6,
    );
    let read = |query: String| {
        let h = &h;
        async move {
            let page = h
                .get(
                    &format!("{EXPIRED}?before={}{query}", START_MS + 100),
                    ADMIN,
                )
                .await
                .expect(200)
                .clone();
            let ids: Vec<String> = page["operations"]
                .as_array()
                .unwrap()
                .iter()
                .map(|o| o["operation_id"].as_str().unwrap().to_owned())
                .collect();
            (ids, page["next"].as_str().map(str::to_owned))
        }
    };
    let expected: Vec<_> = [2, 3, 4, 1, 5].map(|n| op(n).to_string()).into();
    assert_eq!(read(String::new()).await, (expected.clone(), None));
    for limit in 1..=4 {
        let (mut all, mut cursor) = (Vec::new(), String::new());
        loop {
            let (page, next) = read(format!("&limit={limit}{cursor}")).await;
            assert!(page.len() <= limit);
            all.extend(page);
            match next {
                Some(next) => cursor = format!("&after={next}"),
                None => break,
            }
        }
        assert_eq!(all, expected, "limit {limit}");
    }
    let (pauses, _) = read("&kind=pause,migrate".to_owned()).await;
    assert_eq!(pauses, [2, 3, 4, 5].map(|n| op(n).to_string()));
    h.get(&format!("{EXPIRED}?before=1&after=soon"), ADMIN)
        .await
        .refused(400, "invalid_request");
    h.get(EXPIRED, ADMIN).await.refused(400, "invalid_request");
}

#[tokio::test]
async fn a_tenant_holds_a_bounded_number_of_open_operations() {
    let h = Harness::new();
    let max = u128::try_from(h.store.limits().max_open_operations).unwrap();
    seed(
        &h,
        (1..=max).map(|n| of_kind(n, TENANT, "pause")).collect(),
        64,
    );
    h.post(OPERATIONS, API, of_kind(max + 1, TENANT, "fork"))
        .await
        .refused(429, "quota_exceeded");
    // A key that made its operation already answers it, and a move of the cell is not counted.
    h.post(OPERATIONS, API, of_kind(1, TENANT, "pause"))
        .await
        .expect(200);
    h.post(OPERATIONS, API, of_kind(max + 2, TENANT, "migrate"))
        .await
        .expect(201);
    // Another tenant has its own bound.
    h.post(OPERATIONS, API, of_kind(max + 3, "tenant02", "fork"))
        .await
        .expect(201);
    let failure = json!({"error": {"code": "not_found", "message": "gone", "retryable": false, "request_id": op(77).to_string()}});
    h.post(&format!("{OPERATIONS}/{}/failure", op(1)), API, failure)
        .await
        .expect(200);
    h.post(OPERATIONS, API, of_kind(max + 1, TENANT, "fork"))
        .await
        .expect(201);
}

/// The failure of an operation, as `caller` reports it.
fn failure(caller: &NodeInstanceKey) -> Value {
    let error = json!({
        "code": "publication_failed", "message": "m", "retryable": false,
        "request_id": op(0xe0).to_string()
    });
    json!({"error": error, "caller": node_json(caller)})
}

#[tokio::test]
async fn only_a_node_that_holds_the_sandbox_ends_its_pause() {
    let h = Harness::new();
    let (a, b) = (node("node-a", 1), node("node-b", 2));
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    // A sandbox that never moved is on the node its ID bears; one that a Resume moved is not.
    let (born, moved) = (sandbox("tagaaaaa", 1), sandbox("tagaaaaa", 2));
    let archive = Commit::new(&moved, 0, 1);
    h.post("/internal/v1/archives/commits", API, archive.body(&a))
        .await
        .expect(200);
    let resume = json!({
        "command": "resume", "expect_artifact_id": archive.artifact_id(), "expect_tenancy": "0",
        "target": node_json(&b), "operation_id": op(9).to_string(),
        "lease_until": START_MS + 60_000
    });
    let resumed = h
        .put(&format!("/internal/v1/anchors/{moved}"), API, resume)
        .await;
    resumed.expect(200);
    for (n, sandbox_id, holder, other) in [(1, &born, &a, &b), (2, &moved, &b, &a)] {
        let mut create = of_kind(n, TENANT, "pause");
        create["sandbox_id"] = json!(sandbox_id);
        h.post(OPERATIONS, API, create).await.expect(201);
        let fail = format!("{OPERATIONS}/{}/failure", op(n));
        let before = h.get(&format!("{OPERATIONS}/{}", op(n)), API).await;
        let earlier = NodeInstanceKey {
            instance_uid: instance(99),
            ..holder.clone()
        };
        for stranger in [other, &earlier] {
            h.post(&fail, API, failure(stranger))
                .await
                .refused(403, "forbidden");
        }
        let after = h.get(&format!("{OPERATIONS}/{}", op(n)), API).await;
        assert_eq!(after.expect(200), before.expect(200));
        let ended = h.post(&fail, API, failure(holder)).await;
        assert_eq!(ended.expect(200)["status"], "failed");
        // What has ended is told to whoever asks again.
        let again = h.post(&fail, API, failure(other)).await;
        assert_eq!(again.expect(200), ended.expect(200));
    }
}

#[tokio::test]
async fn the_two_sides_of_a_migration_may_end_it_and_no_third_node() {
    let h = Harness::new();
    let (a, b, c) = (node("node-a", 1), node("node-b", 2), node("node-c", 3));
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    register(&h, &c, "tagccccc").await;
    for (n, side) in [(1, &a), (2, &b)] {
        let create = create_migration(op(n), &sandbox("tagaaaaa", n), &b);
        h.post(OPERATIONS, API, create).await.expect(201);
        let fail = format!("{OPERATIONS}/{}/migration-failure", op(n));
        let by = |node: &NodeInstanceKey| {
            json!({
                "caller": node_json(node), "reason": "target_failed", "outcome": null,
                "message": "m"
            })
        };
        h.post(&fail, API, by(&c)).await.refused(403, "forbidden");
        let ended = h.post(&fail, API, by(side)).await;
        assert_eq!(ended.expect(200)["status"], "failed");
    }
}

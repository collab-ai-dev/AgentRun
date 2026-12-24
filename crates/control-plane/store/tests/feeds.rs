#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Stamps, the horizon and the feeds: no row commits behind a cursor a reader passed, a page never
//! ends inside a stamp, and the policy revision and the template generation move with the writes
//! that change what they cover.

mod support;

use agentrun_cp_store::logic::policy_feed::Poll;
use agentrun_cp_store::logic::{nodes, templates, tenants};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{NodeRecord, WarmTemplateKind};
use serde_json::json;
use support::*;

fn register_sync(
    h: &Harness,
    n: &agentrun_internal_api::models::NodeInstanceKey,
    tag: &str,
) -> NodeRecord {
    let record: NodeRecord = boundary::from_value(node_record(n, tag)).unwrap();
    h.write(move |tx| nodes::register(tx, &record)).unwrap()
}

#[test]
fn a_watch_page_never_ends_inside_a_stamp() {
    let h = Harness::new();
    let start = h.read(nodes::snapshot).unwrap().revision as i64;
    register_sync(&h, &node("node-a", 1), "tagaaaaa");
    // The second incarnation withdraws the first in the same transaction: two rows, one stamp.
    register_sync(&h, &node("node-a", 2), "tagaaaaa");
    let page = h.read(move |tx| nodes::watch(tx, start, 1)).unwrap();
    assert_eq!(
        page.events.len(),
        2,
        "the page finishes the stamp it reached"
    );
    assert_eq!(page.events[0].revision, page.events[1].revision);
    assert_eq!(page.current_revision, page.events[0].revision);
    let cursor = page.current_revision as i64;
    let rest = h.read(move |tx| nodes::watch(tx, cursor, 10)).unwrap();
    assert!(rest.events.is_empty());
    let horizon = h.read(nodes::snapshot).unwrap().revision;
    assert_eq!(
        rest.current_revision, horizon,
        "a short page answers the horizon"
    );
}

#[test]
fn a_snapshot_answers_the_cursor_a_watch_starts_from() {
    let h = Harness::new();
    register_sync(&h, &node("node-a", 1), "tagaaaaa");
    let snapshot = h.read(nodes::snapshot).unwrap();
    assert_eq!(snapshot.nodes.len(), 1);
    let cursor = snapshot.revision as i64;
    let idle = h.read(move |tx| nodes::watch(tx, cursor, 10)).unwrap();
    assert!(idle.events.is_empty());
    register_sync(&h, &node("node-b", 2), "tagbbbbb");
    let next = h.read(move |tx| nodes::watch(tx, cursor, 10)).unwrap();
    assert_eq!(next.events.len(), 1);
    assert_eq!(next.events[0].node.instance.node_id, "node-b");
    assert!(next.current_revision > snapshot.revision);
    // Rows are answered in stamp order, every stamp at most the horizon.
    let all = h.read(|tx| nodes::watch(tx, 0, 100)).unwrap();
    let stamps: Vec<u64> = all.events.iter().map(|e| e.revision).collect();
    let mut sorted = stamps.clone();
    sorted.sort_unstable();
    assert_eq!(stamps, sorted);
    assert!(stamps.iter().all(|s| *s <= all.current_revision));
}

fn registration_of(owner: &str, name: &str, n: u128) -> serde_json::Value {
    registration(owner, name, &template_artifact(owner, n), "o1")
}

#[tokio::test]
async fn the_policy_revision_follows_the_templates_its_profiles_name() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let idle = h.read(tenants::revision).unwrap();
    let profile = json!({"source": {"kind": "boot", "template": format!("{t}/base")}, "count": 1, "budget": 1_000});
    h.put(
        &format!("/internal/v1/tenants/{t}/warm-profiles/p"),
        API,
        profile,
    )
    .await
    .expect(200);
    let (with_profile, generation) = h.read(tenants::revision).unwrap();
    assert!(with_profile > idle.0);
    assert_eq!(generation, 0);
    let registration = registration_of(&t, "base", 1);
    h.post("/internal/v1/templates", API, registration)
        .await
        .expect(201);
    let (after, generation) = h.read(tenants::revision).unwrap();
    assert!(
        after > with_profile,
        "a template a profile names moves the policy revision"
    );
    assert_eq!(after, generation);
    let snapshot = h.read(tenants::snapshot).unwrap();
    assert_eq!(snapshot.revision as i64, after);
    assert_eq!(snapshot.warm_templates[0].kind, WarmTemplateKind::Latest);
    assert_eq!(
        snapshot.warm_templates[0].record.as_ref().unwrap().version,
        1
    );
    // A template no profile names moves the generation, not the revision.
    let other = registration_of(&t, "other", 2);
    h.post("/internal/v1/templates", API, other)
        .await
        .expect(201);
    let (revision, generation) = h.read(tenants::revision).unwrap();
    assert_eq!(revision, after);
    assert!(generation > after);
}

#[tokio::test]
async fn catalog_changes_answer_the_names_marked_after_a_generation() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let mut generations = Vec::new();
    for i in 0..3u128 {
        let body = registration_of(&t, &format!("n{i}"), 16 + i);
        h.post("/internal/v1/templates", API, body)
            .await
            .expect(201);
        let catalog = h.read(|tx| templates::catalog(tx, None, 256)).unwrap();
        generations.push(catalog.generation as i64);
    }
    assert!(generations.windows(2).all(|w| w[0] < w[1]));
    let since = generations[0];
    let changes = h.read(move |tx| templates::changes(tx, since)).unwrap();
    let names: Vec<_> = changes.entries.iter().map(|e| e.name.clone()).collect();
    assert_eq!(names, ["n1", "n2"]);
    assert!(changes.complete);
    assert_eq!(changes.generation as i64, generations[2]);
    let page = h.read(|tx| templates::catalog(tx, None, 2)).unwrap();
    assert_eq!(page.entries.len(), 2);
    let next = page.next.clone().unwrap();
    let rest = h
        .read(move |tx| templates::catalog(tx, Some(&next), 2))
        .unwrap();
    assert_eq!(rest.entries.len(), 1);
    assert_eq!(rest.entries[0].name, "n2");
    assert!(rest.next.is_none());
}

/// Puts `count` profiles of `t`'s template `name`, each with a source of its own.
async fn put_profiles(h: &Harness, t: &str, names: std::ops::Range<usize>) {
    for n in names {
        let source = json!({"kind": "boot", "template": format!("{t}/base{n}")});
        let profile = json!({"source": source, "count": 1, "budget": 1_000});
        let path = format!("/internal/v1/tenants/{t}/warm-profiles/p{n}");
        h.put(&path, API, profile).await.expect(200);
    }
}

fn poll(h: &Harness, held: Option<i64>) -> (Poll, Reads) {
    let store = h.store.clone();
    let held: Vec<i64> = held.into_iter().collect();
    counted(h, move |tx| store.policy_feed().poll(tx, &held))
}

#[tokio::test]
async fn an_idle_policy_poll_reads_the_same_whatever_the_cell_holds() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    put_profiles(&h, &t, 0..1).await;
    let revision = |poll: &Poll| match poll {
        Poll::Snapshot { revision, .. } | Poll::NotModified { revision, .. } => *revision,
    };
    let (first, _) = poll(&h, None);
    let held = revision(&first);
    let (idle, few) = poll(&h, Some(held));
    assert!(matches!(idle, Poll::NotModified { .. }), "{idle:?}");
    put_profiles(&h, &t, 1..8).await;
    let (changed, _) = poll(&h, Some(held));
    assert!(matches!(changed, Poll::Snapshot { .. }));
    let held = revision(&changed);
    let (idle, many) = poll(&h, Some(held));
    assert!(matches!(idle, Poll::NotModified { .. }));
    assert_eq!(few.statements, many.statements);
    assert_eq!(many.rows, few.rows, "no profile and no template is read");
    // A template that no profile names changes nothing for a poller; one that a profile names
    // makes one new snapshot, and every poller is sent the same one.
    let other = registration_of(&t, "other", 1);
    let made = h.post("/internal/v1/templates", API, other).await;
    made.expect(201);
    let (idle, _) = poll(&h, Some(held));
    assert!(matches!(idle, Poll::NotModified { .. }), "{idle:?}");
    let used = registration_of(&t, "base7", 2);
    h.post("/internal/v1/templates", API, used)
        .await
        .expect(201);
    let bodies: Vec<_> = (0..10)
        .map(|_| match poll(&h, Some(held)).0 {
            Poll::Snapshot { body, revision, .. } => (body.as_ptr() as usize, revision),
            unchanged => panic!("{unchanged:?}"),
        })
        .collect();
    assert!(bodies.iter().all(|one| *one == bodies[0]), "{bodies:?}");
    // What is polled is what a reader without the memory finds.
    let whole = h.read(tenants::snapshot).unwrap();
    assert_eq!(whole.revision as i64, bodies[0].1);
    let sent = h.get("/internal/v1/tenants/policies/snapshot", API).await;
    assert_eq!(sent.expect(200), &serde_json::to_value(&whole).unwrap());
}

#[tokio::test]
async fn a_conditional_read_takes_a_list_of_tags_and_always_answers_its_own() {
    use tower::ServiceExt;
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    put_profiles(&h, &t, 0..1).await;
    let ask = async |path: &str, tags: Option<&str>| {
        let mut request = axum::http::Request::builder()
            .uri(path)
            .header("authorization", format!("Bearer {API}"));
        if let Some(tags) = tags {
            request = request.header("if-none-match", tags);
        }
        let request = request.body(axum::body::Body::empty()).unwrap();
        let answer = h.app.clone().oneshot(request).await.unwrap();
        let tag = answer.headers()["etag"].to_str().unwrap().to_owned();
        (answer.status().as_u16(), tag)
    };
    for path in [
        "/internal/v1/tenants/policies/snapshot",
        "/internal/v1/toolkits",
    ] {
        let (status, tag) = ask(path, None).await;
        assert_eq!(status, 200);
        let lists = [
            tag.clone(),
            format!("\"999\", W/{tag}"),
            format!("\"x\",{tag}"),
        ];
        for list in lists {
            assert_eq!(ask(path, Some(&list)).await, (304, tag.clone()), "{list}");
        }
        assert_eq!(ask(path, Some("\"999\"")).await, (200, tag));
    }
}

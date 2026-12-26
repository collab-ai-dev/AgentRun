use std::sync::Arc;

use agentrun_error::OperationKind;
use serde_json::{Value, json};

use super::*;
use crate::testkit::Scripted;

const STORE: &str = "http://store";
const LIST: &str = "/internal/v1/toolkits";

fn rig() -> (Arc<ToolkitCatalog>, Arc<Scripted>) {
    let scripted = Arc::new(Scripted::default());
    let store = StoreClient::new(scripted.clone(), STORE, Arc::from("store-token-0123456789"));
    (Arc::new(ToolkitCatalog::new(Arc::new(store))), scripted)
}

fn tenant(text: &str) -> TenantId {
    TenantId::parse(text).unwrap()
}

fn id(n: u8) -> String {
    format!("art1-tenant01-0190f000aaaa7bbb8ccc0000000000{n:02x}")
}

fn row(n: u8, state: &str) -> StoreToolkit {
    serde_json::from_value(json!({
        "id": id(n), "tenant_id": "tenant01", "state": state, "owner": {"uid": 0, "gid": 0},
        "pushed": false, "digest": format!("sha256:{}", "c".repeat(64)), "size_bytes": 8192,
        "created_at": 100 - i64::from(n),
    }))
    .unwrap()
}

fn list(revision: u64, rows: &[StoreToolkit]) -> Value {
    json!({"epoch": "e", "revision": revision, "toolkits": rows, "hosts": ["cdn.example.net"]})
}

fn reads(scripted: &Scripted) -> usize {
    scripted.count(STORE, "GET", LIST)
}

fn code(held: &Toolkits, n: u8) -> (PublicCode, bool) {
    let answer = held
        .usable(tenant("tenant01"), &id(n))
        .unwrap_err()
        .public_answer(OperationKind::Create);
    (answer.code, answer.retryable)
}

#[tokio::test]
async fn a_known_toolkit_costs_no_call() {
    let (catalog, scripted) = rig();
    scripted.answer(
        STORE,
        "GET",
        LIST,
        200,
        list(3, &[row(1, "ready"), row(2, "failed")]),
    );
    catalog.refresh().await.unwrap();
    for _ in 0..1_000 {
        let held = catalog
            .with(tenant("tenant01"), &[&id(1), &id(2)])
            .await
            .unwrap();
        assert!(held.usable(tenant("tenant01"), &id(1)).is_ok());
        assert_eq!(code(&held, 2), (PublicCode::LifecycleConflict, false));
    }
    assert_eq!(reads(&scripted), 1);
}

#[tokio::test(start_paused = true)]
async fn a_toolkit_made_elsewhere_is_found_and_another_tenant_s_is_none() {
    let (catalog, scripted) = rig();
    scripted.answer(STORE, "GET", LIST, 200, list(3, &[row(1, "building")]));
    catalog.refresh().await.unwrap();
    let held = catalog.with(tenant("tenant01"), &[&id(1)]).await.unwrap();
    assert_eq!(
        code(&held, 1),
        (PublicCode::LifecycleConflict, true),
        "it still builds"
    );
    scripted.answer(
        STORE,
        "GET",
        LIST,
        200,
        list(5, &[row(1, "ready"), row(3, "ready")]),
    );
    let held = catalog
        .with(tenant("tenant01"), &[&id(1), &id(3)])
        .await
        .unwrap();
    assert!(held.usable(tenant("tenant01"), &id(1)).is_ok());
    assert!(held.usable(tenant("tenant01"), &id(3)).is_ok());
    assert_eq!(reads(&scripted), 3);

    let held = catalog.with(tenant("tenant02"), &[&id(1)]).await.unwrap();
    let theirs = held.usable(tenant("tenant02"), &id(1)).unwrap_err();
    let none = held.usable(tenant("tenant02"), &id(9)).unwrap_err();
    assert_eq!(
        theirs.public_code(OperationKind::Create),
        PublicCode::NotFound
    );
    assert_eq!(
        theirs.public_message(OperationKind::Create),
        none.public_message(OperationKind::Create)
    );
}

#[tokio::test(start_paused = true)]
async fn invented_ids_cost_the_store_four_questions_a_second() {
    let (catalog, scripted) = rig();
    scripted.answer(STORE, "GET", LIST, 200, list(3, &[]));
    let mut asking = tokio::task::JoinSet::new();
    for n in 0..1_000_u64 {
        let catalog = Arc::clone(&catalog);
        asking.spawn(async move {
            tokio::time::sleep(Duration::from_millis(n)).await;
            let id = format!("art1-tenant01-0190f000aaaa7bbb8ccc{n:012x}");
            let held = catalog.with(tenant("tenant01"), &[&id]).await.unwrap();
            assert!(held.usable(tenant("tenant01"), &id).is_err());
        });
    }
    while let Some(ended) = asking.join_next().await {
        ended.unwrap();
    }
    assert!(reads(&scripted) <= 6, "{} reads", reads(&scripted));
}

#[tokio::test(start_paused = true)]
async fn a_store_that_is_away_costs_only_what_is_not_known() {
    let (catalog, scripted) = rig();
    let nothing = catalog
        .with(tenant("tenant01"), &[&id(1)])
        .await
        .unwrap_err();
    assert!(nothing.public_answer(OperationKind::Create).retryable);
    assert!(catalog.now().await.is_err());
    scripted.answer(STORE, "GET", LIST, 200, list(3, &[row(1, "ready")]));
    catalog.refresh().await.unwrap();
    scripted.lose(STORE, "GET", LIST);
    let held = catalog.with(tenant("tenant01"), &[&id(1)]).await.unwrap();
    assert!(held.usable(tenant("tenant01"), &id(1)).is_ok());
    assert!(catalog.with(tenant("tenant01"), &[&id(2)]).await.is_err());
    assert_eq!(catalog.now().await.unwrap().of(tenant("tenant01")).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_read_that_began_before_a_write_does_not_undo_it() {
    let (catalog, scripted) = rig();
    scripted.answer(STORE, "GET", LIST, 200, list(3, &[row(1, "ready")]));
    catalog.refresh().await.unwrap();
    // The list leaves the store with the toolkit ready, and arrives after its delete.
    scripted.answer(
        STORE,
        "GET",
        LIST,
        200,
        list(4, &[row(1, "ready"), row(2, "ready")]),
    );
    scripted.delay(Duration::from_secs(1));
    let reading = tokio::spawn({
        let catalog = Arc::clone(&catalog);
        async move { catalog.refresh().await }
    });
    tokio::task::yield_now().await;
    catalog.wrote(&row(1, "deleted"), Some(5));
    let deleted = (PublicCode::LifecycleConflict, false);
    assert_eq!(code(&catalog.held(), 1), deleted);
    reading.await.unwrap().unwrap();
    let held = catalog.held();
    assert_eq!(code(&held, 1), deleted);
    assert!(held.usable(tenant("tenant01"), &id(2)).is_ok());
    // A list that carries the write is right by itself.
    scripted.answer(STORE, "GET", LIST, 200, list(5, &[]));
    catalog.refresh().await.unwrap();
    assert_eq!(code(&catalog.held(), 1).0, PublicCode::NotFound);
    // And the answer of a write it carries changes nothing.
    catalog.wrote(&row(1, "ready"), Some(4));
    assert_eq!(code(&catalog.held(), 1).0, PublicCode::NotFound);
}

#[tokio::test]
async fn a_tenant_s_toolkits_are_listed_oldest_first_and_hosts_match_without_case() {
    let (catalog, scripted) = rig();
    scripted.answer(
        STORE,
        "GET",
        LIST,
        200,
        list(3, &[row(1, "ready"), row(2, "building")]),
    );
    let held = catalog.now().await.unwrap();
    let ids: Vec<_> = held
        .of(tenant("tenant01"))
        .iter()
        .map(|t| t.id.clone())
        .collect();
    assert_eq!(ids, [id(2), id(1)]);
    assert!(held.of(tenant("tenant02")).is_empty());
    assert!(held.allows("CDN.example.net") && !held.allows("example.net"));
}

#[tokio::test(start_paused = true)]
async fn a_host_that_was_allowed_a_moment_ago_is_read_for_and_a_listed_one_is_not() {
    let (catalog, scripted) = rig();
    let hosts = |host: &str| vec![host.to_owned()];
    scripted.answer(STORE, "GET", LIST, 200, list(3, &[]));
    let listed = hosts("cdn.example.net");
    let allowed = async |hosts: &[String]| {
        let held = catalog.allowing(hosts).await.unwrap();
        hosts.iter().all(|host| held.allows(host))
    };
    assert!(allowed(&listed).await);
    assert!(allowed(&listed).await);
    assert_eq!(reads(&scripted), 1);

    let mut more = list(4, &[]);
    more["hosts"] = json!(["cdn.example.net", "tools.example.com"]);
    scripted.answer(STORE, "GET", LIST, 200, more);
    assert!(allowed(&hosts("tools.example.com")).await);
    assert_eq!(reads(&scripted), 2);
    // The store is away: the list that is held decides.
    scripted.lose(STORE, "GET", LIST);
    assert!(!allowed(&hosts("elsewhere.example.com")).await);
}

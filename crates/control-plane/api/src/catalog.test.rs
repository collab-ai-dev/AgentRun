use std::sync::Arc;

use agentrun_domain::RegisteredPin;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::TenantId;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models as internal;
use serde_json::Value;

use super::*;
use crate::clock::ManualClock;
use crate::store::StoreClient;
use crate::testkit::Scripted;

const STORE: &str = "http://store";
const LATEST: &str = "/internal/v1/templates/tenant01/base?reader=tenant01";
const SNAP: &str = "art1-tenant01-0190f1e2d3c47a5b8c6d7e8f90a1b2c3";
const SNAPSHOT: &str = "/internal/v1/artifacts/art1-tenant01-0190f1e2d3c47a5b8c6d7e8f90a1b2c3?reader=tenant01&contents=false";

struct Rig {
    catalog: Arc<Catalog>,
    scripted: Arc<Scripted>,
    clock: ManualClock,
}

fn rig() -> Rig {
    let scripted = Arc::new(Scripted::default());
    let clock = ManualClock::new(0);
    let store = StoreClient::new(scripted.clone(), STORE, Arc::from("store-token-0123456789"));
    Rig {
        catalog: Arc::new(Catalog::new(Arc::new(store), Arc::new(clock.clone()))),
        scripted,
        clock,
    }
}

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

fn pin(text: &str) -> RegisteredPin {
    RegisteredPin::parse(text).unwrap()
}

fn base() -> TemplateName {
    TemplateName::parse("tenant01/base").unwrap()
}

/// A stored version of `tenant01/base`.
fn stored(version: u64) -> Value {
    serde_json::to_value(StoreTemplateRecord {
        owner: "tenant01".to_owned(),
        name: "base".to_owned(),
        version,
        artifact_id: format!("art1-tenant01-0190f000aaaa7bbb8ccc{version:012x}"),
        manifest_digest: format!("sha256:{}", "b".repeat(64)),
        origin: "s3-main".to_owned(),
        virtual_size: 1 << 30,
        ..StoreTemplateRecord::default()
    })
    .unwrap()
}

impl Rig {
    fn answers(&self, path: &str, body: Value) {
        self.scripted.answer(STORE, "GET", path, 200, body);
    }

    fn reads(&self, path: &str) -> usize {
        self.scripted.count(STORE, "GET", path)
    }

    async fn version(&self, name: &str) -> u64 {
        self.catalog
            .template(tenant(), &pin(name))
            .await
            .unwrap()
            .version
    }
}

#[tokio::test]
async fn a_read_is_right_until_a_higher_generation_is_heard_of() {
    let rig = rig();
    rig.catalog.names().hear(FeedMark::new("e", 4));
    rig.answers(LATEST, stored(1));
    for hours in 0..5 {
        assert_eq!(rig.version("tenant01/base").await, 1);
        rig.clock.advance_ms(hours * 3_600_000);
    }
    assert_eq!(rig.reads(LATEST), 1, "no time ends it");
    rig.answers(LATEST, stored(2));
    rig.catalog.names().hear(FeedMark::new("e", 5));
    assert_eq!(rig.version("tenant01/base").await, 2);
    assert_eq!(rig.reads(LATEST), 2);
}

#[tokio::test]
async fn an_older_version_a_reader_pinned_is_asked_for_again_after_a_while() {
    let rig = rig();
    let path = format!("{LATEST}&version=3");
    rig.answers(&path, stored(3));
    rig.version("tenant01/base@3").await;
    rig.clock.advance_ms(PINNED_MAX.as_millis() as u64 - 1);
    rig.version("tenant01/base@3").await;
    assert_eq!(rig.reads(&path), 1);
    // It may have been deleted since, by a store that this replica alone does not reach.
    rig.clock.advance_ms(1);
    rig.scripted
        .refuse(STORE, "GET", &path, 404, "not_found", false);
    let gone = rig
        .catalog
        .template(tenant(), &pin("tenant01/base@3"))
        .await
        .unwrap_err();
    assert_eq!(
        gone.public_code(OperationKind::Create),
        PublicCode::NotFound
    );
}

#[tokio::test]
async fn a_version_that_is_asked_of_the_store_again_is_what_a_pin_reads_next() {
    let rig = rig();
    let path = format!("{LATEST}&version=3");
    rig.answers(&path, stored(3));
    let pinned = pin("tenant01/base@3");
    let held = rig.catalog.template(tenant(), &pinned).await.unwrap();
    let mut prepared = stored(3);
    prepared["virtual_size"] = (2u64 << 30).into();
    rig.answers(&path, prepared);
    // What is held says nothing of a write that this replica has not heard of.
    let again = rig.catalog.template(tenant(), &pinned).await.unwrap();
    assert_eq!((again.virtual_size, rig.reads(&path)), (1 << 30, 1));
    let now = rig.catalog.stored(tenant(), &base(), &held).await.unwrap();
    assert_eq!((now.virtual_size, rig.reads(&path)), (2 << 30, 2));
    let next = rig.catalog.template(tenant(), &pinned).await.unwrap();
    assert_eq!((next.virtual_size, rig.reads(&path)), (2 << 30, 2));
}

#[tokio::test(start_paused = true)]
async fn a_read_that_left_the_store_before_a_write_is_not_kept() {
    let rig = rig();
    rig.answers(LATEST, stored(1));
    rig.scripted.delay(Duration::from_secs(1));
    let early = tokio::spawn({
        let catalog = Arc::clone(&rig.catalog);
        async move { catalog.template(tenant(), &pin("tenant01/base")).await }
    });
    tokio::task::yield_now().await;
    // The owner registers version 2 through this replica, and creates at once.
    rig.answers(LATEST, stored(2));
    rig.catalog.names().wrote(&base(), 9);
    assert_eq!(
        rig.version("tenant01/base").await,
        2,
        "it joins no read from before"
    );
    assert_eq!(early.await.unwrap().unwrap().version, 1);
    assert_eq!(rig.version("tenant01/base").await, 2);
    assert_eq!(rig.reads(LATEST), 2);
}

#[tokio::test(start_paused = true)]
async fn creates_that_ask_the_same_at_once_are_one_call_and_share_a_failure() {
    let rig = rig();
    rig.answers(LATEST, stored(1));
    rig.scripted.delay(Duration::from_secs(1));
    let mut asking = tokio::task::JoinSet::new();
    for _ in 0..1_000 {
        let catalog = Arc::clone(&rig.catalog);
        asking.spawn(async move { catalog.template(tenant(), &pin("tenant01/base")).await });
    }
    while let Some(answer) = asking.join_next().await {
        assert_eq!(answer.unwrap().unwrap().version, 1);
    }
    assert_eq!(rig.reads(LATEST), 1);

    rig.scripted.delay(Duration::from_secs(20));
    rig.catalog.names().hear(FeedMark::new("e", 1));
    for _ in 0..10 {
        let catalog = Arc::clone(&rig.catalog);
        asking.spawn(async move { catalog.template(tenant(), &pin("tenant01/base")).await });
    }
    while let Some(answer) = asking.join_next().await {
        let failed = answer.unwrap().unwrap_err();
        assert!(failed.is_unreachable() && failed.public_answer(OperationKind::Create).retryable);
    }
    assert_eq!(rig.reads(LATEST), 2);
}

#[tokio::test]
async fn that_there_is_no_such_template_is_never_kept() {
    let rig = rig();
    rig.scripted
        .refuse(STORE, "GET", LATEST, 404, "not_found", false);
    assert!(
        rig.catalog
            .template(tenant(), &pin("tenant01/base"))
            .await
            .is_err()
    );
    rig.answers(LATEST, stored(1));
    assert_eq!(rig.version("tenant01/base").await, 1);
}

#[tokio::test]
async fn a_restore_asks_for_the_highest_prepared_version_in_one_call() {
    let rig = rig();
    let path = format!("{LATEST}&kind=ready_snapshot");
    rig.scripted
        .refuse(STORE, "GET", &path, 404, "not_found", false);
    let none = rig.catalog.prepared(tenant(), &base()).await.unwrap();
    assert!(none.is_none(), "none is prepared, or there is no such name");
    rig.answers(&path, stored(3));
    for _ in 0..100 {
        assert_eq!(
            rig.catalog
                .prepared(tenant(), &base())
                .await
                .unwrap()
                .unwrap()
                .version,
            3
        );
    }
    assert_eq!(rig.reads(&path), 2);
}

fn snapshot(ready: bool) -> Value {
    let mut record = internal::InternalArtifactRecord {
        artifact_id: SNAP.to_owned(),
        tenant_id: "tenant01".to_owned(),
        kind: internal::ArtifactKind::Snapshot,
        ..internal::InternalArtifactRecord::default()
    };
    if ready {
        record.state = internal::ArtifactState::Ready;
        record.manifest_digest = Some(format!("sha256:{}", "a".repeat(64)));
        record.durable_locations = vec!["origin://s3/objects/x".to_owned()];
        record.ready_revision = Some(1);
        record.compatibility_fingerprint = Some("fp".to_owned());
        record.cpu_template = Some("t2".to_owned());
        record.restore_format = Some(internal::RestoreFormat {
            family: "fc".to_owned(),
            revision: 1,
            virt: None,
            guest_link: None,
        });
        record.agent_wire = Some("1.0".to_owned());
        record.boot_fingerprint = Some(format!("sha256:{}", "b".repeat(64)));
    }
    serde_json::to_value(record).unwrap()
}

#[tokio::test]
async fn a_ready_snapshot_is_kept_for_seconds_and_for_a_minute_of_an_outage() {
    let rig = rig();
    rig.answers(SNAPSHOT, snapshot(false));
    let ask = async || rig.catalog.snapshot(tenant(), SNAP).await;
    ask().await.unwrap();
    rig.answers(SNAPSHOT, snapshot(true));
    for _ in 0..500 {
        let record = ask().await.unwrap();
        assert!(
            crate::convert::ready_descriptor(&record).is_some(),
            "one that was not ready is not kept"
        );
    }
    assert_eq!(rig.reads(SNAPSHOT), 2);

    rig.clock.advance_ms(SNAPSHOT_FOR.as_millis() as u64);
    rig.scripted.lose(STORE, "GET", SNAPSHOT);
    ask().await.unwrap();
    rig.clock.advance_ms(SNAPSHOT_STALE.as_millis() as u64);
    assert!(ask().await.unwrap_err().is_unreachable());
}

#[tokio::test]
async fn a_released_snapshot_is_gone_and_an_answer_of_the_store_is_never_passed_over() {
    let rig = rig();
    rig.answers(SNAPSHOT, snapshot(true));
    rig.catalog.snapshot(tenant(), SNAP).await.unwrap();
    rig.scripted
        .refuse(STORE, "GET", SNAPSHOT, 404, "not_found", false);
    // Released elsewhere: gone once the kept answer is 5 s old, although the store said it before.
    rig.clock.advance_ms(SNAPSHOT_FOR.as_millis() as u64);
    let gone = rig.catalog.snapshot(tenant(), SNAP).await.unwrap_err();
    assert_eq!(
        gone.public_code(OperationKind::Create),
        PublicCode::NotFound
    );
    // Released here: at once.
    rig.answers(SNAPSHOT, snapshot(true));
    rig.catalog.snapshot(tenant(), SNAP).await.unwrap();
    rig.scripted
        .refuse(STORE, "GET", SNAPSHOT, 404, "not_found", false);
    rig.catalog.forget_snapshot(SNAP);
    assert!(rig.catalog.snapshot(tenant(), SNAP).await.is_err());
}

#[test]
fn the_reads_in_use_survive_a_full_half() {
    let mut kept: Halves<usize, usize> = Halves::default();
    kept.put(0, 1, Arc::new(0));
    for n in 1..3 * KEPT_PER_HALF {
        kept.put(n, 1, Arc::new(n));
        assert!(kept.get(&0).is_some(), "at {n}");
    }
    assert!(kept.get(&1).is_none());
    assert!(kept.young.len() + kept.old.len() <= 2 * KEPT_PER_HALF);
}

use std::sync::Arc;
use std::time::Duration;

use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::TenantId;
use axum::http::{HeaderMap, HeaderValue};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::{
    Asked, CreateKey, Entry, Fate, IDEMPOTENCY_KEY_HEADER, KEPT_FOR, NAMED_PER_TENANT_MAX, Named,
    NamedCreates,
};
use crate::error::{FacadeError, NativeError};
use crate::wire::models::Sandbox;

fn tenant(text: &str) -> TenantId {
    TenantId::parse(text).unwrap()
}

fn key(text: &str) -> CreateKey {
    let mut headers = HeaderMap::new();
    headers.insert(IDEMPOTENCY_KEY_HEADER, HeaderValue::from_str(text).unwrap());
    CreateKey::of(&headers).unwrap().unwrap()
}

fn asked(body: Value) -> Asked {
    Asked::of(&body).unwrap()
}

fn made(id: &str) -> Sandbox {
    Sandbox {
        sandbox_id: id.to_owned(),
        envd_access_token: "a-ticket".to_owned(),
        ..Sandbox::default()
    }
}

fn new(creates: &Arc<NamedCreates>, owner: &str, name: &str) -> Entry {
    match creates.name(tenant(owner), &key(name), asked(json!({}))) {
        Named::New(entry) => entry,
        other => panic!("{other:?}"),
    }
}

fn same(creates: &Arc<NamedCreates>, owner: &str, name: &str) -> watch::Receiver<Fate> {
    match creates.name(tenant(owner), &key(name), asked(json!({}))) {
        Named::Same(fate) => fate,
        other => panic!("{other:?}"),
    }
}

fn refused(code: PublicCode) -> FacadeError {
    FacadeError::native(
        "create",
        OperationKind::Create,
        NativeError::code(code, "no"),
    )
}

#[test]
fn a_key_is_one_header_of_its_letters() {
    assert_eq!(CreateKey::of(&HeaderMap::new()).unwrap(), None);
    let longest = "a".repeat(255);
    for good in ["a", "order-7", longest.as_str()] {
        assert_eq!(key(good).as_str(), good);
    }
    let long = "a".repeat(256);
    for bad in ["", "Order", "a b", "a_b", "\u{e9}", long.as_str()] {
        let mut headers = HeaderMap::new();
        headers.insert(
            IDEMPOTENCY_KEY_HEADER,
            HeaderValue::from_bytes(bad.as_bytes()).unwrap(),
        );
        assert_eq!(
            CreateKey::of(&headers).unwrap_err().answer().status,
            400,
            "{bad:?}"
        );
    }
    let mut twice = HeaderMap::new();
    twice.append(IDEMPOTENCY_KEY_HEADER, HeaderValue::from_static("a"));
    twice.append(IDEMPOTENCY_KEY_HEADER, HeaderValue::from_static("b"));
    assert_eq!(CreateKey::of(&twice).unwrap_err().answer().status, 400);
}

#[test]
fn a_create_asks_the_same_in_whatever_order_its_maps_are() {
    let one: Value =
        serde_json::from_str(r#"{"metadata":{"a":"1","b":"2"},"list":[1,2],"t":null}"#).unwrap();
    let other: Value =
        serde_json::from_str(r#"{"t":null,"list":[1,2],"metadata":{"b":"2","a":"1"}}"#).unwrap();
    assert_eq!(asked(one.clone()), asked(other));
    for different in [
        json!({"metadata": {"a": "1", "b": "3"}, "list": [1, 2], "t": null}),
        json!({"metadata": {"a": "1", "b": "2"}, "list": [2, 1], "t": null}),
        json!({"metadata": {"a": "1", "b": "2"}, "list": [[1], 2], "t": null}),
        json!({"metadata": {"a": "1\",\"b\":\"2"}, "list": [1, 2], "t": null}),
    ] {
        assert_ne!(asked(one.clone()), asked(different));
    }
}

#[tokio::test(start_paused = true)]
async fn the_second_call_reads_what_the_first_one_made() {
    let creates = Arc::<NamedCreates>::default();
    let entry = new(&creates, "tenant01", "k");
    let mut fate = same(&creates, "tenant01", "k");
    assert!(matches!(*fate.borrow(), Fate::Running));
    assert!(matches!(
        creates.name(tenant("tenant01"), &key("k"), asked(json!({"cpuCount": 2}))),
        Named::Other
    ));
    // A key is its tenant's.
    let _entry = new(&creates, "tenant02", "k");
    entry.settle(&Ok(made("sb")));
    match &*fate
        .wait_for(|f| !matches!(f, Fate::Running))
        .await
        .unwrap()
    {
        Fate::Made(sandbox) => {
            assert_eq!(sandbox.sandbox_id, "sb");
            assert_eq!(sandbox.envd_access_token, "", "no ticket is kept");
        }
        other => panic!("{other:?}"),
    }
    tokio::time::advance(KEPT_FOR - Duration::from_secs(1)).await;
    assert!(matches!(
        *same(&creates, "tenant01", "k").borrow(),
        Fate::Made(_)
    ));
    tokio::time::advance(Duration::from_secs(1)).await;
    let _entry = new(&creates, "tenant01", "k");
}

#[tokio::test(start_paused = true)]
async fn a_create_that_was_refused_leaves_its_key_free() {
    let creates = Arc::<NamedCreates>::default();
    let entry = new(&creates, "tenant01", "k");
    let mut fate = same(&creates, "tenant01", "k");
    entry.settle(&Err(refused(PublicCode::QuotaExceeded)));
    assert!(
        fate.wait_for(|f| !matches!(f, Fate::Running))
            .await
            .is_err()
    );
    let _entry = new(&creates, "tenant01", "k");
}

/// A client that lost the answer of a slow create sends it again after that answer, whenever that was.
#[tokio::test(start_paused = true)]
async fn a_key_is_kept_from_the_end_of_its_create() {
    let creates = Arc::<NamedCreates>::default();
    let slow = new(&creates, "tenant01", "slow");
    tokio::time::advance(KEPT_FOR - Duration::from_secs(1)).await;
    slow.settle(&Ok(made("sb")));
    tokio::time::advance(KEPT_FOR - Duration::from_secs(1)).await;
    assert!(matches!(
        *same(&creates, "tenant01", "slow").borrow(),
        Fate::Made(_)
    ));
    tokio::time::advance(Duration::from_secs(1)).await;
    let _entry = new(&creates, "tenant01", "slow");
}

/// Nothing may run a second create where the first may have left a sandbox.
#[tokio::test(start_paused = true)]
async fn a_create_whose_outcome_is_not_known_keeps_its_key() {
    let creates = Arc::<NamedCreates>::default();
    new(&creates, "tenant01", "ambiguous")
        .settle(&Err(refused(PublicCode::CreateOutcomeAmbiguous)));
    drop(new(&creates, "tenant01", "dropped"));
    for name in ["ambiguous", "dropped"] {
        assert!(
            matches!(*same(&creates, "tenant01", name).borrow(), Fate::InDoubt(_)),
            "{name}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_tenant_with_many_keys_costs_no_other_and_no_create_that_runs() {
    let creates = Arc::<NamedCreates>::default();
    new(&creates, "tenant02", "theirs").settle(&Ok(made("theirs")));
    let running = new(&creates, "tenant01", "running");
    for n in 0..NAMED_PER_TENANT_MAX * 2 {
        new(&creates, "tenant01", &format!("k-{n}")).settle(&Ok(made("sb")));
    }
    assert!(matches!(
        *same(&creates, "tenant02", "theirs").borrow(),
        Fate::Made(_)
    ));
    assert!(matches!(
        *same(&creates, "tenant01", "running").borrow(),
        Fate::Running
    ));
    assert!(matches!(
        *same(
            &creates,
            "tenant01",
            &format!("k-{}", NAMED_PER_TENANT_MAX * 2 - 1)
        )
        .borrow(),
        Fate::Made(_)
    ));
    let _oldest_went = new(&creates, "tenant01", "k-0");
    // With every place taken by a create that runs there is none for another.
    let mut entries = vec![running];
    let mut n = 0;
    loop {
        n += 1;
        match creates.name(
            tenant("tenant01"),
            &key(&format!("r-{n}")),
            asked(json!({})),
        ) {
            Named::New(entry) => entries.push(entry),
            Named::Full => break,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(entries.len() + 1, NAMED_PER_TENANT_MAX);
    // However long they run, they keep their places.
    tokio::time::advance(KEPT_FOR * 2).await;
    assert!(matches!(
        *same(&creates, "tenant01", "running").borrow(),
        Fate::Running
    ));
}

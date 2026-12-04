use std::collections::BTreeMap;

use agentrun_identity::ObjectDigest;
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::*;

/// How the fake cell answers.
#[derive(Debug, Clone)]
enum Behavior {
    /// Each name's present copy from the map.
    Record(BTreeMap<String, String>),
    /// No answer at all.
    Unreachable,
    /// A status and a body.
    Answer(u16, &'static str),
}

/// A cell that records each call.
#[derive(Debug)]
struct FakeCell {
    behavior: Behavior,
    calls: Mutex<Vec<(String, Vec<String>)>>,
}

impl FakeCell {
    fn new(behavior: Behavior) -> Arc<Self> {
        Arc::new(FakeCell {
            behavior,
            calls: Mutex::new(Vec::new()),
        })
    }
}

impl CellCalls for FakeCell {
    fn post<'a>(
        &'a self,
        path: &'a str,
        request: &'a Value,
    ) -> BoxFuture<'a, std::result::Result<(u16, Bytes), BoxError>> {
        Box::pin(async move {
            let names: Vec<String> = request["names"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_str().unwrap().to_owned())
                .collect();
            self.calls.lock().push((path.to_owned(), names.clone()));
            match &self.behavior {
                Behavior::Unreachable => Err(BoxError::new(RemoteError::refused(
                    "connection refused",
                    true,
                ))),
                Behavior::Answer(status, body) => {
                    Ok((*status, Bytes::from_static(body.as_bytes())))
                }
                Behavior::Record(record) => {
                    let copies: Vec<Value> = names
                        .iter()
                        .map(|name| json!({"name": name, "copy": record.get(name)}))
                        .collect();
                    Ok((
                        200,
                        Bytes::from(serde_json::to_vec(&json!({ "copies": copies })).unwrap()),
                    ))
                }
            }
        })
    }
}

fn name(i: u32) -> ObjectName {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&i.to_be_bytes());
    ObjectName::Content(ObjectDigest::from_bytes(bytes))
}

#[tokio::test]
async fn a_node_with_no_cell_has_no_present_copy() {
    let copies = CellCopies::none();
    assert!(!copies.asks_a_cell());
    let present = copies.present("drill", &[name(1), name(2)]).await.unwrap();
    assert_eq!(present, vec![None, None]);
}

#[tokio::test]
async fn the_cell_is_asked_each_distinct_name_once_4096_a_call_and_answered_in_order() {
    let held = CopyId::new_v7();
    let names: Vec<ObjectName> = (0..9_000u32).map(|i| name(i % 8_200)).collect();
    let record: BTreeMap<String, String> = (0..8_200u32)
        .filter(|i| i % 7 == 0)
        .map(|i| (name(i).to_string(), held.to_string()))
        .collect();
    let cell = FakeCell::new(Behavior::Record(record));
    let copies = CellCopies::over(Arc::clone(&cell) as Arc<dyn CellCalls>);
    let present = copies.present("origin-1", &names).await.unwrap();
    assert_eq!(present.len(), names.len());
    for (i, answer) in present.iter().enumerate() {
        let seed = u32::try_from(i).unwrap() % 8_200;
        assert_eq!(*answer, (seed % 7 == 0).then_some(held), "name {i}");
    }
    let calls = cell.calls.lock();
    assert_eq!(calls.len(), 3, "8,200 distinct names take three calls");
    let mut asked = std::collections::BTreeSet::new();
    for (path, batch) in calls.iter() {
        assert_eq!(path, "/internal/v1/origins/origin-1/copies:present");
        assert!(!batch.is_empty() && batch.len() <= PRESENT_BATCH);
        for name in batch {
            assert!(asked.insert(name.clone()), "{name} asked twice");
        }
    }
    assert_eq!(asked.len(), 8_200);
}

#[tokio::test]
async fn a_cell_that_does_not_answer_fails_the_lookup() {
    for behavior in [
        Behavior::Unreachable,
        Behavior::Answer(503, r#"{"code":"store_unavailable"}"#),
        Behavior::Answer(200, "not json"),
        Behavior::Answer(200, r#"{"copies": [{"name": "x"}]}"#),
    ] {
        let cell = FakeCell::new(behavior.clone());
        let copies = CellCopies::over(Arc::clone(&cell) as Arc<dyn CellCalls>);
        let failed = copies.present("o1", &[name(1)]).await;
        assert!(failed.is_err(), "{behavior:?}");
        assert_eq!(cell.calls.lock().len(), 1);
    }
}

#[tokio::test]
async fn a_copy_the_node_cannot_name_or_did_not_ask_is_no_copy() {
    let mut record = BTreeMap::new();
    record.insert(name(1).to_string(), "not-a-copy".to_owned());
    record.insert(
        name(2).to_string(),
        "0190f0e87c1a40008000000000000001".to_owned(),
    );
    let cell = FakeCell::new(Behavior::Record(record));
    let copies = CellCopies::over(cell as Arc<dyn CellCalls>);
    let present = copies.present("o1", &[name(1), name(2)]).await.unwrap();
    assert_eq!(present, vec![None, None], "a v4 UUID is not a copy");

    let held = CopyId::new_v7();
    let stray = format!(
        r#"{{"copies": [{{"name": "{}", "copy": "{held}"}}]}}"#,
        name(9)
    );
    let cell = FakeCell::new(Behavior::Answer(200, Box::leak(stray.into_boxed_str())));
    let copies = CellCopies::over(cell as Arc<dyn CellCalls>);
    let present = copies.present("o1", &[name(1)]).await.unwrap();
    assert_eq!(
        present,
        vec![None],
        "a name the node did not ask is ignored"
    );
}

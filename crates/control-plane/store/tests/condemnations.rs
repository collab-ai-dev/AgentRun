//! What a condemnation may take from an origin: nothing that a record or a release names, only
//! what was let go of long enough ago, and in the order record, decide, delete.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use serde_json::{Value, json};
use support::cell::*;
use support::*;

const ARTIFACTS: &str = "/internal/v1/artifacts";
const ORIGIN: &str = "/internal/v1/origins/o1";
const RELEASES: &str = "/internal/v1/tools-releases";
const HOUR_MS: i64 = 3_600_000;

struct Collector {
    cell: Cell,
}

impl Collector {
    async fn new() -> Self {
        Collector {
            cell: Cell::new().await,
        }
    }

    async fn fence(&self) -> u64 {
        let lease = json!({"holder": "c1", "lease_ttl_secs": 60});
        let path = "/internal/v1/reap-leases/collector:o1";
        let lease = self.cell.put(path, COLLECTOR, lease).await;
        lease.expect(200)["fence"].as_u64().unwrap()
    }

    /// Records the condemnation of the first copy of each of `names`.
    async fn record(&self, mode: &str, listed_at: i64, names: &[&String]) -> Reply {
        let candidates: Vec<Value> = names
            .iter()
            .map(|name| json!({"key": format!("blobs/{name}"), "copies": [copy(name)]}))
            .collect();
        self.record_all(mode, listed_at, candidates).await
    }

    async fn record_all(&self, mode: &str, listed_at: i64, candidates: Vec<Value>) -> Reply {
        let body = json!({
            "holder": "c1", "fence": self.fence().await, "mode": mode, "listed_at": listed_at,
            "candidates": candidates
        });
        let path = format!("{ORIGIN}/condemnations");
        self.cell.post(&path, COLLECTOR, body).await
    }

    /// Decides `condemnation` with the answer of every node of the cell.
    async fn decide(&self, condemnation: &Value) -> Reply {
        let nodes = [&self.cell.a, &self.cell.b, &self.cell.c].map(node_json);
        let body = json!({
            "holder": "c1", "fence": self.fence().await, "acknowledged": nodes, "claimed": []
        });
        self.cell
            .put(&step(condemnation, "decision"), COLLECTOR, body)
            .await
    }

    async fn purge(&self, condemnation: &Value, deleted: bool) -> Reply {
        let body = json!({"holder": "c1", "fence": self.fence().await, "deleted": deleted});
        self.cell
            .put(&step(condemnation, "purge"), COLLECTOR, body)
            .await
    }

    /// Makes the checkpoint `n` ready and lets go of it; answers its ID and one of its objects.
    async fn released(&self, n: u128) -> (String, String) {
        let id = ready_startup(&self.cell, TENANT, n).await;
        let object = self.cell.record(&id).await["object_digests"][0].clone();
        self.delete(&id).await;
        (id, object.as_str().unwrap().to_owned())
    }

    async fn delete(&self, id: &str) -> Value {
        let path = format!("{ARTIFACTS}/{id}?tenant_id={TENANT}");
        self.cell.delete(&path, API).await.expect(200).clone()
    }

    async fn state(&self, id: &str) -> Value {
        self.cell.record(id).await["state"].clone()
    }
}

fn step(condemnation: &Value, step: &str) -> String {
    let id = &condemnation["condemnation_id"];
    format!("{ORIGIN}/condemnations/{id}/{step}")
}

/// The keys a condemnation took.
fn candidates(condemnation: &Value) -> Vec<Value> {
    let taken = condemnation["candidates"].as_array().unwrap().iter();
    taken.map(|c| c["key"].clone()).collect()
}

/// A template version boots the image and the kernel it was pinned to for as long as it stands,
/// and the release that brought them is retired long before.
#[tokio::test]
async fn a_release_s_images_and_kernels_are_reached_also_once_it_is_retired() {
    let cell = Cell::new().await;
    let kernel = json!({
        "architecture": "x86_64", "backend": "firecracker", "virt": "hardware", "digest": digest("kernel"),
        "size_bytes": 10, "release": "6.1"
    });
    let images = [
        tools_image("x86_64", "plain", "drive"),
        tools_image("x86_64", "envd", "sdk-drive"),
    ];
    let path = format!("{RELEASES}/tools-2");
    let stage = json!({"images": images, "kernels": [kernel]});
    cell.put(&path, ADMIN, stage).await.expect(200);
    let named = ["drive", "sdk-drive", "kernel", "stray"].map(digest);
    let mut expected = named[..3].to_vec();
    expected.sort();
    for verb in ["activate", "retire"] {
        for origin in ["o1", "o2"] {
            let mut reached = cell.reached(origin, &named).await;
            reached.sort();
            assert_eq!(reached, expected, "before {verb} on {origin}");
        }
        let path = format!("{path}:{verb}");
        cell.post(&path, ADMIN, json!(null)).await.expect(200);
    }
    assert_eq!(cell.reached("o1", &named).await.len(), 3);
}

#[tokio::test]
async fn a_ready_record_reaches_its_objects_until_an_hour_after_its_one_release() {
    let c = Collector::new().await;
    let id = ready_startup(&c.cell, TENANT, 1).await;
    let record = c.cell.record(&id).await;
    let mut objects: Vec<String> =
        serde_json::from_value(record["object_digests"].clone()).unwrap();
    objects.sort();
    let mut asked = objects.clone();
    asked.push(digest("stray"));
    let mut reached = c.cell.reached("o1", &asked).await;
    reached.sort();
    assert_eq!(reached, objects);
    let first = c.delete(&id).await;
    assert_eq!(first["state"], "deleting");
    assert_eq!(first["deleted_at"], c.cell.clock_ms());
    c.cell.clock.advance(10_000);
    assert_eq!(c.delete(&id).await["deleted_at"], first["deleted_at"]);
    // A start that read the record a moment before its delete may still fetch.
    assert_eq!(c.cell.reached("o1", &asked).await.len(), objects.len());
    c.cell.clock.advance(HOUR_MS - 9_999);
    assert!(c.cell.reached("o1", &asked).await.is_empty());
}

#[tokio::test]
async fn a_condemnation_is_alone_and_takes_names_of_objects_only() {
    let c = Collector::new().await;
    let [one, two] = ["one", "two"].map(digest);
    let nonsense = json!({"key": "blobs/nonsense", "copies": [copy(&one)]});
    let malformed = c.record_all("enforce", 1, vec![nonsense]).await;
    malformed.refused(400, "invalid_request");
    let first = c
        .record("enforce", 1, &[&one, &two])
        .await
        .expect(200)
        .clone();
    assert_eq!(first["condemnation_id"], 1);
    assert_eq!(first["state"], "recorded");
    let again = c.record("enforce", 1, &[&one, &two]).await;
    assert_eq!(again.expect(200), &first);
    let other = c.record("enforce", 2, &[&one]).await;
    other.refused(409, "lifecycle_conflict");
}

/// Objects go only after every node said that it holds none of them, and only those of records
/// that were let go of before the listing's bound.
#[tokio::test]
async fn a_condemnation_takes_the_records_released_before_its_bound_and_no_later_one() {
    let c = Collector::new().await;
    let (early, of_early) = c.released(1).await;
    c.cell.clock.advance(HOUR_MS / 2);
    let (late, of_late) = c.released(2).await;
    c.cell.clock.advance(HOUR_MS / 2 + 1);
    let taken = c.record("enforce", 1, &[&of_early, &of_late]).await;
    let taken = taken.expect(200).clone();
    assert_eq!(taken["artifacts"], json!([early]));
    assert_eq!(candidates(&taken), [json!(format!("blobs/{of_early}"))]);
    assert_eq!(c.state(&early).await, "purging");
    assert_eq!(c.state(&late).await, "deleting");

    c.purge(&taken, true)
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(c.state(&early).await, "purging");
    let decided = c.decide(&taken).await.expect(200).clone();
    assert_eq!(decided["state"], "decided");
    let listed = async |state: &str| {
        let path = format!("{ORIGIN}/condemnations");
        let list = c.cell.get(&path, COLLECTOR).await;
        let list = list.expect(200)["condemnations"].clone();
        let states = list.as_array().unwrap().iter().map(|c| &c["state"]);
        states.filter(|s| *s == state).count()
    };
    assert_eq!(listed("decided").await, 1);
    let purged = c.purge(&taken, true).await.expect(200).clone();
    assert_eq!(purged["state"], "purged");
    assert_eq!(purged["deleted"], true);
    assert_eq!((listed("decided").await, listed("purged").await), (0, 1));
    assert_eq!(c.state(&early).await, "purged");
    assert_eq!(c.state(&late).await, "deleting");
}

#[tokio::test]
async fn a_record_of_a_condemnation_that_was_given_up_is_taken_by_the_next() {
    let c = Collector::new().await;
    let (released, object) = c.released(1).await;
    c.cell.clock.advance(HOUR_MS + 1);
    let first = c.record("enforce", 1, &[&object]).await.expect(200).clone();
    assert_eq!(first["artifacts"], json!([released]));
    let given_up = c.purge(&first, false).await.expect(200).clone();
    assert_eq!(given_up["state"], "purged");
    assert_eq!(given_up["deleted"], false);
    assert_eq!(c.state(&released).await, "deleting");
    let second = c.record("enforce", 2, &[&object]).await.expect(200).clone();
    assert_eq!(second["condemnation_id"], 2);
    assert_eq!(second["artifacts"], json!([released]));
    c.decide(&second).await.expect(200);
    c.purge(&second, true).await.expect(200);
    assert_eq!(c.state(&released).await, "purged");
}

/// A decided list is one that every node must hold; a dry run asks nothing of anybody.
#[tokio::test]
async fn a_dry_run_is_never_decided() {
    let c = Collector::new().await;
    let (released, object) = c.released(1).await;
    c.cell.clock.advance(HOUR_MS + 1);
    let dry = c.record("dry_run", 1, &[&object]).await.expect(200).clone();
    assert_eq!(dry["artifacts"], json!([]));
    c.decide(&dry).await.refused(409, "lifecycle_conflict");
    c.purge(&dry, true).await.refused(409, "lifecycle_conflict");
    assert_eq!(c.state(&released).await, "deleting");
    let over = c.purge(&dry, false).await.expect(200).clone();
    assert_eq!(over["state"], "purged");
    assert_eq!(c.state(&released).await, "deleting");
}

//! The versions of a template name: which registration makes one, which checkpoint one takes, what
//! may be deleted, and what the nodes are told to hold of them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::backend::Tx;
use agentrun_cp_store::error::Result;
use agentrun_cp_store::logic::templates;
use agentrun_internal_api::boundary;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{DistributionLevel, StoreTemplateDistribution};
use serde_json::{Value, json};
use support::cell::*;
use support::*;

const TEMPLATES: &str = "/internal/v1/templates";
const STARTUP: &str = "/internal/v1/templates:startup";

struct Owner {
    cell: Cell,
    id: String,
}

impl Owner {
    async fn new() -> Self {
        let cell = Cell::new().await;
        let id = tenant(&cell, "acme").await;
        Owner { cell, id }
    }

    /// The registration of content `n` of `name`.
    fn content(&self, name: &str, n: u128) -> Value {
        registration(&self.id, name, &template_artifact(&self.id, n), "o1")
    }

    async fn post(&self, body: Value) -> Reply {
        self.cell.post(TEMPLATES, API, body).await
    }

    /// Registers content `n` of `name`; answers the version's artifact.
    async fn version(&self, name: &str, n: u128) -> String {
        let made = self.post(self.content(name, n)).await;
        made.expect(201)["artifact_id"].as_str().unwrap().to_owned()
    }

    fn checkpoint(&self, template: &str, startup: &str, class: &str) -> Value {
        let mut body = startup_record(&self.id, template, startup);
        body["startup"]["class"]["cpu_template"] = json!(class);
        body
    }

    async fn record(&self, template: &str, startup: &str, class: &str) -> Reply {
        let body = self.checkpoint(template, startup, class);
        self.cell.post(STARTUP, ADMIN, body).await
    }

    /// Records checkpoint `n` on a version, for the class `t1`.
    async fn prepare(&self, template: &str, n: u128) -> String {
        let startup = ready_startup(&self.cell, &self.id, n).await;
        self.record(template, &startup, "t1").await.expect(200);
        startup
    }

    async fn read(&self, name: &str, query: &str) -> Reply {
        let path = format!("{TEMPLATES}/{}/{name}?reader={}{query}", self.id, self.id);
        self.cell.get(&path, API).await
    }

    async fn delete_version(&self, name: &str, version: u64) -> Reply {
        let path = format!("{TEMPLATES}/{}/{name}?version={version}", self.id);
        self.cell.delete(&path, API).await
    }

    async fn delete_artifact(&self, artifact: &str) -> Reply {
        let path = format!("/internal/v1/artifacts/{artifact}?tenant_id={}", self.id);
        self.cell.delete(&path, API).await
    }

    async fn distribute(&self, name: &str, level: Value, disk: bool, memory: bool) -> Reply {
        let path = format!("{TEMPLATES}/{}/{name}/distribution", self.id);
        let body = json!({
            "reader": self.id, "distribution": level, "flat_disk": disk, "flat_memory": memory
        });
        self.cell.put(&path, API, body).await
    }

    /// What the nodes are asked to hold.
    async fn distributed(&self) -> Vec<Value> {
        let path = format!("{TEMPLATES}/distributed");
        let set = self.cell.get(&path, ADMIN).await;
        set.expect(200)["templates"].as_array().unwrap().clone()
    }

    /// Registers the names `n0001` to `n<count>`, and does `then` to each. A write takes a few of
    /// them: the store ends a transaction at its bound, which all of them reach on a busy host.
    fn names(&self, count: u128, then: impl Fn(&mut dyn Tx, &str) -> Result<()> + Sync) {
        for first in (1..=count).step_by(64) {
            self.cell
                .write(|tx| {
                    for n in first..=count.min(first + 63) {
                        let name = format!("n{n:04}");
                        let body = boundary::from_value(self.content(&name, n)).unwrap();
                        templates::register(tx, &body)?;
                        then(tx, &name)?;
                    }
                    Ok(())
                })
                .unwrap();
        }
    }
}

/// The IDs of a version's checkpoints, in order.
fn checkpoints(of: &Value) -> Vec<&str> {
    let of = of.as_array().unwrap().iter();
    let mut ids: Vec<&str> = of.map(|s| s["artifact_id"].as_str().unwrap()).collect();
    ids.sort_unstable();
    ids
}

fn full(owner: &str) -> StoreTemplateDistribution {
    StoreTemplateDistribution {
        reader: owner.to_owned(),
        distribution: Some(DistributionLevel::Full),
        flat_disk: false,
        flat_memory: false,
    }
}

// ---- what makes a version

#[tokio::test]
async fn a_version_s_artifact_is_its_owner_s() {
    let owner = Owner::new().await;
    let other = tenant(&owner.cell, "globex").await;
    let mut body = owner.content("base", 1);
    body["artifact_id"] = json!(template_artifact(&other, 1));
    owner.post(body).await.refused(400, "invalid_request");
    let public = template_artifact(&other, 1).replacen("art1-", "art1-pub-", 1);
    let mut body = owner.content("base", 1);
    body["artifact_id"] = json!(public);
    owner.post(body).await.refused(400, "invalid_request");
    owner.read("base", "").await.refused(404, "not_found");
}

/// A tool that pushes the same image again draws a new artifact ID and stores its own copies.
#[tokio::test]
async fn content_that_a_name_holds_is_answered_by_the_version_that_holds_it() {
    let owner = Owner::new().await;
    let first = owner.version("base", 1).await;
    let pushed_again = |n: u128| {
        let mut body = owner.content("base", 1);
        body["artifact_id"] = json!(template_artifact(&owner.id, n));
        let copies = body["copies"].as_array().unwrap().clone();
        for (i, was) in copies.iter().enumerate() {
            let was = was["copy"].as_str().unwrap();
            let own = format!("0190{n:04x}{}", &was[8..]);
            let at = body["durable_location"].as_str().unwrap().to_owned();
            body["durable_location"] = json!(at.replace(was, &own));
            body["copies"][i]["copy"] = json!(own);
        }
        body
    };
    let answers_the_first = async |n: u128| {
        let answer = owner.post(pushed_again(n)).await;
        let answer = answer.expect(200);
        assert_eq!(answer["version"], 1);
        assert_eq!(answer["created"], false);
        assert_eq!(answer["artifact_id"], first);
        // Nothing was made of the artifact that the tool drew.
        let drawn = template_artifact(&owner.id, n);
        assert_eq!(owner.cell.record(&drawn).await, Value::Null);
    };
    answers_the_first(11).await;
    let second = owner.version("base", 2).await;
    assert_eq!(owner.read("base", "").await.expect(200)["version"], 2);
    let one = owner.read("base", "&version=1").await;
    assert_eq!(one.expect(200)["artifact_id"], first);
    answers_the_first(12).await;
    let latest = owner.read("base", "").await;
    assert_eq!(latest.expect(200)["artifact_id"], second);
    let artifact = owner.cell.record(&first).await;
    assert_eq!(artifact["kind"], "rootfs");
    assert_eq!(artifact["state"], "ready");
    assert_eq!(artifact["object_digests"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_disk_with_other_mount_slots_is_another_version() {
    let owner = Owner::new().await;
    let slot = json!({
        "name": "work", "provider": "s3", "access": "shared_write", "guest_path": "/mnt/work"
    });
    let of = |n: u128, slots: Value| {
        let mut body = owner.content("base", 1);
        body["artifact_id"] = json!(template_artifact(&owner.id, n));
        if !slots.is_null() {
            body["mount_slots"] = slots;
        }
        body
    };
    let sent = async |body: Value| {
        let answer = owner.post(body).await;
        assert!(answer.status.is_success(), "{:#}", answer.body);
        (
            answer.body["version"].as_u64().unwrap(),
            answer.body["created"].as_bool().unwrap(),
        )
    };
    assert_eq!(sent(of(1, Value::Null)).await, (1, true));
    assert_eq!(sent(of(2, json!([slot]))).await, (2, true));
    let kept = owner.read("base", "&version=2").await;
    assert_eq!(kept.expect(200)["mount_slots"], json!([slot]));
    assert_eq!(sent(of(3, json!([slot]))).await, (2, false));
    // A tool says "no slot" by leaving the list out or by an empty one, also when it asks again.
    assert_eq!(sent(of(4, json!([]))).await, (1, false));
    assert_eq!(sent(of(1, json!([]))).await, (1, false));
}

#[tokio::test]
async fn an_artifact_is_registered_as_one_version_only() {
    let owner = Owner::new().await;
    let first = owner.post(owner.content("base", 1)).await;
    let first = first.expect(201).clone();
    let mut other_disk = owner.content("base", 1);
    other_disk["manifest_digest"] = json!(digest("another disk"));
    owner
        .post(other_disk)
        .await
        .refused(409, "lifecycle_conflict");
    owner
        .post(owner.content("other", 1))
        .await
        .refused(409, "lifecycle_conflict");
    owner.read("other", "").await.refused(404, "not_found");
    let again = owner.post(owner.content("base", 1)).await;
    let again = again.expect(200);
    assert_eq!(again["created"], false);
    for field in [
        "version",
        "artifact_id",
        "manifest_digest",
        "tools",
        "created_at",
    ] {
        assert_eq!(again[field], first[field], "{field}");
    }
}

/// An object under another spelling would be asked for by nobody, and collected.
#[tokio::test]
async fn an_object_is_named_by_its_digest_s_one_spelling() {
    let owner = Owner::new().await;
    for spelling in ["", "SHA256:", "sha512:"] {
        let mut body = owner.content("base", 1);
        let name = body["object_digests"][1].as_str().unwrap().to_owned();
        body["object_digests"][1] = json!(name.replacen("sha256:", spelling, 1));
        owner.post(body).await.refused(400, "invalid_request");
    }
    owner.read("base", "").await.refused(404, "not_found");
}

#[tokio::test]
async fn an_owner_s_names_are_read_a_page_at_a_time_in_their_order() {
    let owner = Owner::new().await;
    for (n, name) in ["c", "a", "b"].into_iter().enumerate() {
        owner.version(name, n as u128 + 1).await;
    }
    let page = async |of: &str, query: &str| {
        let path = format!("{TEMPLATES}?owner={of}&limit=2{query}");
        let page = owner.cell.get(&path, API).await.expect(200).clone();
        let names = page["templates"].as_array().unwrap().iter();
        let names: Vec<String> = names
            .map(|t| t["name"].as_str().unwrap().to_owned())
            .collect();
        (names, page["next"].clone())
    };
    let first = (vec!["a".to_owned(), "b".to_owned()], json!("b"));
    assert_eq!(page(&owner.id, "").await, first);
    let last = (vec!["c".to_owned()], Value::Null);
    assert_eq!(page(&owner.id, "&after=b").await, last);
    let other = tenant(&owner.cell, "globex").await;
    assert_eq!(page(&other, "").await, (vec![], Value::Null));
}

// ---- what may be deleted

#[tokio::test]
async fn a_version_that_a_start_of_the_name_takes_is_not_deleted() {
    let owner = Owner::new().await;
    let held = |reply: Reply| reply.refused(409, "lifecycle_conflict");
    let one = owner.version("base", 1).await;
    let old = owner.prepare(&one, 11).await;
    held(owner.delete_version("base", 1).await);
    held(owner.delete_artifact(&old).await);
    // The image is a version's: it goes with the version and in no other way.
    let image = owner.delete_artifact(&one).await;
    image.refused(404, "not_found");
    let built_again = owner.prepare(&one, 12).await;
    held(owner.delete_artifact(&built_again).await);
    owner.delete_artifact(&old).await.expect(200);

    let two = owner.version("base", 2).await;
    held(owner.delete_version("base", 1).await);
    held(owner.delete_artifact(&built_again).await);
    owner.prepare(&two, 13).await;
    owner.delete_artifact(&built_again).await.expect(200);
    owner.delete_version("base", 1).await.expect(200);
    owner
        .read("base", "&version=1")
        .await
        .refused(404, "not_found");
    held(owner.delete_version("base", 2).await);
    let three = owner.post(owner.content("base", 3)).await;
    assert_eq!(three.expect(201)["version"], 3);
    let path = format!("{TEMPLATES}/{}/base/versions?reader={}", owner.id, owner.id);
    let left = owner.cell.get(&path, API).await;
    let left = left.expect(200)["templates"].as_array().unwrap().iter();
    let left: Vec<u64> = left.map(|v| v["version"].as_u64().unwrap()).collect();
    assert_eq!(left, [2, 3]);
}

// ---- checkpoints

#[tokio::test]
async fn a_checkpoint_is_recorded_on_a_version_that_exists() {
    let owner = Owner::new().await;
    let startup = ready_startup(&owner.cell, &owner.id, 11).await;
    let none = template_artifact(&owner.id, 9);
    owner
        .record(&none, &startup, "t1")
        .await
        .refused(404, "not_found");
    assert_eq!(owner.cell.record(&startup).await["state"], "ready");
}

/// The memory of one sandbox is never what a template hands to everyone who starts from it.
#[tokio::test]
async fn an_archived_sandbox_s_checkpoint_starts_no_template() {
    let owner = Owner::new().await;
    let template = owner.version("base", 1).await;
    let sb = sandbox(TAG_A, 1).replace(TENANT, &owner.id);
    let archive = owner.cell.archived(&sb, 0, &owner.cell.a).await;
    let answer = owner.record(&template, &archive.artifact_id(), "t1").await;
    answer.refused(400, "invalid_request");
    let version = owner.read("base", "").await;
    assert_eq!(version.expect(200)["startups"], json!([]));
}

#[tokio::test]
async fn a_checkpoint_serves_one_class_of_a_version() {
    let owner = Owner::new().await;
    let template = owner.version("base", 1).await;
    let (a, b) = (owner.prepare(&template, 11).await, {
        let b = ready_startup(&owner.cell, &owner.id, 12).await;
        owner.record(&template, &b, "t2").await.expect(200);
        b
    });
    let answer = owner.record(&template, &b, "t3").await;
    answer.refused(409, "lifecycle_conflict");
    let mut both = [a.as_str(), b.as_str()];
    both.sort_unstable();
    let version = owner.read("base", "").await;
    assert_eq!(checkpoints(&version.expect(200)["startups"]), both);
    let set = owner.distributed().await;
    assert_eq!(set.len(), 1);
    assert_eq!(checkpoints(&set[0]["startups"]), both);
    // Recorded again for the class that it has, it is the same checkpoint.
    let again = owner.record(&template, &b, "t2").await;
    assert_eq!(checkpoints(&again.expect(200)["startups"]), both);
}

/// The cell's CPUs change over the years, and a version outlives them.
#[tokio::test]
async fn a_deleted_checkpoint_gives_its_place_to_another_class() {
    let owner = Owner::new().await;
    let one = owner.version("base", 1).await;
    let mut fourth = String::new();
    for class in 1..=8u128 {
        let startup = ready_startup(&owner.cell, &owner.id, class).await;
        let answer = owner.record(&one, &startup, &format!("t{class}")).await;
        answer.expect(200);
        if class == 4 {
            fourth = startup;
        }
    }
    let ninth = ready_startup(&owner.cell, &owner.id, 9).await;
    let refused = owner.record(&one, &ninth, "t9").await;
    refused.refused(409, "lifecycle_conflict");
    let two = owner.version("base", 2).await;
    owner.prepare(&two, 10).await;
    owner.delete_artifact(&fourth).await.expect(200);
    let recorded = owner.record(&one, &ninth, "t9").await;
    let startups = checkpoints(&recorded.expect(200)["startups"]);
    assert_eq!(startups.len(), 8);
    assert!(startups.contains(&ninth.as_str()));
    assert!(!startups.contains(&fourth.as_str()));
}

/// A version published with its source's memory is that one running guest: nothing booted from the
/// disk alone stands in for it, and no other version is given a guest's memory afterwards.
#[tokio::test]
async fn a_version_with_its_source_s_memory_takes_no_other_checkpoint() {
    let owner = Owner::new().await;
    let source = ready_startup(&owner.cell, &owner.id, 11).await;
    let mut body = owner.content("base", 1);
    let carried = {
        let mut startup = startup_record(&owner.id, "", &source)["startup"].clone();
        startup["producer"] = json!("source");
        startup["tools_drive_digest"] = json!(digest(TOOLS));
        startup
    };
    body["startup"] = carried.clone();
    let made = owner.post(body.clone()).await;
    let made = made.expect(201).clone();
    assert_eq!(checkpoints(&made["startups"]), [source.as_str()]);
    let booted = ready_startup(&owner.cell, &owner.id, 12).await;
    let template = template_artifact(&owner.id, 1);
    for class in ["t1", "t2"] {
        let answer = owner.record(&template, &booted, class).await;
        answer.refused(409, "lifecycle_conflict");
    }
    let plain = owner.version("plain", 2).await;
    let mut late = owner.checkpoint(&plain, &booted, "t1");
    late["startup"]["producer"] = json!("source");
    let answer = owner.cell.post(STARTUP, ADMIN, late).await;
    answer.refused(400, "invalid_request");
    let version = owner.read("plain", "").await;
    assert_eq!(version.expect(200)["startups"], json!([]));
    // The publication that asks again after a lost answer is told what it made.
    let again = owner.post(body).await;
    let again = again.expect(200);
    assert_eq!(again["version"], made["version"]);
    assert_eq!(again["startups"], made["startups"]);
}

#[tokio::test]
async fn a_version_and_its_checkpoint_are_written_together_or_not_at_all() {
    let owner = Owner::new().await;
    let other = tenant(&owner.cell, "globex").await;
    let staged = template_artifact(&owner.id, 50);
    let mut stage = stage(&staged, op(50), "snapshot");
    stage["tenant_id"] = json!(owner.id);
    let answer = owner.cell.post("/internal/v1/artifacts", ADMIN, stage);
    answer.await.expect(201);
    let foreign = ready_startup(&owner.cell, &other, 51).await;
    let with = |startup: &str| {
        let mut body = owner.content("base", 1);
        body["startup"] = startup_record(&owner.id, "", startup)["startup"].clone();
        body["startup"]["tools_drive_digest"] = json!(digest(TOOLS));
        body
    };
    for (startup, status, code) in [
        (&staged, 409, "lifecycle_conflict"),
        (&foreign, 400, "invalid_request"),
    ] {
        owner.post(with(startup)).await.refused(status, code);
        owner.read("base", "").await.refused(404, "not_found");
        let made = template_artifact(&owner.id, 1);
        assert_eq!(owner.cell.record(&made).await, Value::Null);
        assert!(owner.distributed().await.is_empty());
    }
    let good = ready_startup(&owner.cell, &owner.id, 52).await;
    let made = owner.post(with(&good)).await;
    let read = owner.read("base", "&kind=ready_snapshot").await;
    for version in [made.expect(201), read.expect(200)] {
        assert_eq!(version["version"], 1);
        assert_eq!(checkpoints(&version["startups"]), [good.as_str()]);
        assert_eq!(version["startup_artifacts"][0]["artifact_id"], good);
    }
}

#[tokio::test]
async fn a_restore_of_a_name_takes_the_highest_version_that_has_a_checkpoint() {
    let owner = Owner::new().await;
    let stranger = tenant(&owner.cell, "globex").await;
    let restored = async |name: &str| owner.read(name, "&kind=ready_snapshot").await;
    let one = owner.version("base", 1).await;
    owner.version("other", 9).await;
    let nothing = restored("base").await;
    nothing.refused(404, "not_found");
    let first = owner.prepare(&one, 11).await;
    let two = owner.version("base", 2).await;
    assert_eq!(owner.read("base", "").await.expect(200)["version"], 2);
    let taken = restored("base").await;
    assert_eq!(taken.expect(200)["version"], 1);
    assert_eq!(taken.body["startup_artifacts"][0]["artifact_id"], first);
    let second = owner.prepare(&two, 12).await;
    let taken = restored("base").await;
    assert_eq!(taken.expect(200)["version"], 2);
    assert_eq!(taken.body["startup_artifacts"][0]["artifact_id"], second);
    // Who may not read the name is told what it was told before there was anything.
    let path = format!("{TEMPLATES}/{}/base?reader={stranger}", owner.id);
    let path = format!("{path}&kind=ready_snapshot");
    let theirs = owner.cell.get(&path, API).await;
    theirs.refused(404, "not_found");
    assert_eq!(theirs.body["message"], nothing.body["message"]);
    restored("other").await.refused(404, "not_found");
}

// ---- what the nodes are told to hold

#[tokio::test]
async fn a_new_version_is_distributed_as_its_name_is() {
    let owner = Owner::new().await;
    owner.version("base", 1).await;
    let asked = |entry: &Value| {
        let of = |field: &str| entry[field].clone();
        (of("level"), of("flat_disk"), of("flat_memory"))
    };
    let set = owner.distribute("base", json!("full"), true, true).await;
    assert_eq!(set.expect(200)["flat_memory"], true);
    let read = owner.read("base", "").await;
    assert_eq!(read.expect(200)["distribution"], "full");
    assert_eq!(read.body["flat_disk"], true);
    assert_eq!(read.body["flat_memory"], true);
    let whole = owner.distributed().await;
    assert_eq!(whole.len(), 1);
    assert_eq!(asked(&whole[0]), (json!("full"), json!(true), json!(true)));

    owner
        .distribute("base", json!("full"), true, false)
        .await
        .expect(200);
    let without = (json!("full"), json!(true), json!(false));
    assert_eq!(asked(&owner.distributed().await[0]), without);
    let made = owner.post(owner.content("base", 2)).await;
    assert_eq!(made.expect(201)["distribution"], "full");
    let followed = owner.distributed().await;
    assert_eq!(followed.len(), 1);
    assert_eq!(followed[0]["artifact_id"], template_artifact(&owner.id, 2));
    assert_eq!(asked(&followed[0]), without);

    let withdrawn = owner.distribute("base", Value::Null, false, false).await;
    for field in ["flat_disk", "flat_memory"] {
        assert_eq!(withdrawn.expect(200)[field], false, "{field}");
    }
    assert!(owner.distributed().await.is_empty());
    let later = owner.post(owner.content("base", 3)).await;
    assert_eq!(later.expect(201).get("distribution"), Some(&Value::Null));
    assert!(owner.distributed().await.is_empty());
    owner.version("another", 4).await;
    let hot = (json!("hot"), json!(false), json!(false));
    assert_eq!(asked(&owner.distributed().await[0]), hot);
}

/// Half of the set is kept for the names whose owners ask.
#[tokio::test]
async fn a_new_name_is_distributed_while_half_of_the_set_is_free() {
    let owner = Owner::new().await;
    owner.names(513, |_, _| Ok(()));
    let level = async |name: &str| {
        let read = owner.read(name, "").await;
        read.expect(200)["distribution"].clone()
    };
    assert_eq!(level("n0512").await, "hot");
    assert_eq!(level("n0513").await, Value::Null);
    assert_eq!(owner.distributed().await.len(), 512);
    let asked = owner.distribute("n0513", json!("full"), false, false).await;
    assert_eq!(asked.expect(200)["distribution"], "full");
    assert_eq!(owner.distributed().await.len(), 513);
}

#[tokio::test]
async fn the_cell_distributes_1024_names_at_most() {
    let owner = Owner::new().await;
    let ask = full(&owner.id);
    owner.names(1_024, |tx, name| {
        templates::distribute(tx, &owner.id, name, &ask).map(drop)
    });
    owner.version("late", 2_000).await;
    let late = owner.distribute("late", json!("full"), false, false).await;
    late.refused(503, "capacity_unavailable");
    let kept = owner.read("late", "").await;
    assert_eq!(kept.expect(200)["distribution"], Value::Null);
    // A name of the set changes its level, and one that leaves makes room.
    let level = json!("head");
    let changed = owner.distribute("n0001", level, false, false).await;
    assert_eq!(changed.expect(200)["distribution"], "head");
    let left = owner.distribute("n0002", Value::Null, false, false).await;
    left.expect(200);
    let late = owner.distribute("late", json!("full"), false, false).await;
    late.expect(200);

    // Older versions that a restore still takes fill what room there is, and push no name out.
    for n in [3u128, 4, 5] {
        let name = format!("n{n:04}");
        let prepared = template_artifact(&owner.id, n);
        owner.prepare(&prepared, n).await;
        owner.version(&name, 3_000 + n).await;
    }
    let set = owner.distributed().await;
    assert_eq!(set.len(), 1_024);
    let path = format!("{TEMPLATES}/distributed");
    let told = owner.cell.get(&path, ADMIN).await;
    assert_eq!(told.expect(200)["left_out"], 3, "and it says so");
    for n in [3u128, 4, 5] {
        let holds = |artifact: &str| set.iter().any(|t| t["artifact_id"] == artifact);
        assert!(holds(&template_artifact(&owner.id, 3_000 + n)));
        assert!(!holds(&template_artifact(&owner.id, n)));
    }
}

#[tokio::test]
async fn the_nodes_are_told_everything_that_a_restore_reads_of_a_checkpoint() {
    let owner = Owner::new().await;
    let template = owner.version("base", 1).await;
    let asked = owner.distribute("base", json!("full"), true, true).await;
    asked.expect(200);
    assert_eq!(owner.distributed().await[0]["startups"], json!([]));
    let startup = owner.prepare(&template, 11).await;
    let memory = json!({"document_digest": digest("memory")});
    let disk = json!({"document_digest": digest("disk")});
    owner.cell.damage(&startup, |record| {
        record.memory_chain = serde_json::from_value(memory.clone()).unwrap();
        record.rootfs_chain = serde_json::from_value(disk.clone()).unwrap();
    });
    let record = owner.cell.record(&startup).await;
    let set = owner.distributed().await;
    let told = set[0]["startups"].as_array().unwrap();
    assert_eq!(told.len(), 1);
    let expected = json!({
        "artifact_id": startup,
        "manifest_digest": record["manifest_digest"],
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "boot_fingerprint": digest("boot"),
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024,
        "ready_revision": record["ready_revision"],
        "object_url": location("o1", "root-startup-11"),
        "memory_chain": memory,
        "rootfs_chain": disk,
    });
    assert_eq!(told[0], expected);
}

/// One damaged row stops neither the push of its own template nor that of the others.
#[tokio::test]
async fn a_checkpoint_that_lacks_what_a_restore_reads_is_told_to_no_node() {
    type Gap = fn(&mut agentrun_internal_api::models::InternalArtifactRecord);
    let gaps: [(&str, Gap); 6] = [
        ("fingerprint", |r| r.compatibility_fingerprint = None),
        ("CPU template", |r| r.cpu_template = None),
        ("restore format", |r| r.restore_format = None),
        ("ready revision", |r| r.ready_revision = None),
        ("location", |r| r.durable_locations.clear()),
        ("memory size", |r| r.mem_mib = None),
    ];
    let owner = Owner::new().await;
    let whole = owner.version("whole", 100).await;
    owner.prepare(&whole, 100).await;
    for (n, (what, gap)) in gaps.into_iter().enumerate() {
        let n = n as u128 + 1;
        let template = owner.version(&format!("gap{n}"), n).await;
        let startup = owner.prepare(&template, n).await;
        owner.cell.damage(&startup, gap);
        let set = owner.distributed().await;
        assert_eq!(set.len() as u128, n + 1, "{what}");
        for entry in &set {
            let told = entry["startups"].as_array().unwrap().len();
            let expected = usize::from(entry["artifact_id"] == whole);
            assert_eq!(told, expected, "{what}: {entry:#}");
        }
    }
}

/// A create of a name takes the latest version, a restore the newest one that is prepared: both
/// are in the one entry, and nothing that only a node reads.
#[tokio::test]
async fn a_catalog_entry_is_the_latest_version_and_the_newest_prepared_one() {
    let owner = Owner::new().await;
    let one = owner.version("base", 1).await;
    let startup = owner.prepare(&one, 11).await;
    owner.version("base", 2).await;
    let catalog = owner.cell.get("/internal/v1/template-catalog", API).await;
    let catalog = catalog.expect(200).clone();
    assert_eq!(catalog.get("next").unwrap_or(&Value::Null), &Value::Null);
    let entries = catalog["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    let (latest, ready) = (&entries[0]["latest"], &entries[0]["ready_snapshot"]);
    assert_eq!(latest["record"]["version"], 2);
    assert_eq!(latest["published"], false);
    assert_eq!(
        (&latest["ready"], &ready["ready"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(latest["record"]["startups"], json!([]));
    assert_eq!(ready["record"]["version"], 1);
    let checkpoints = ready["record"]["startup_artifacts"].as_array().unwrap();
    assert_eq!(checkpoints.len(), 1);
    let stored = owner.cell.record(&startup).await;
    assert_ne!(stored["object_digests"], json!([]), "the record has them");
    for field in ["artifact_id", "manifest_digest", "durable_locations"] {
        assert_eq!(checkpoints[0][field], stored[field], "{field}");
    }
    for bulk in ["manifest", "object_digests"] {
        let kept = checkpoints[0].get(bulk).unwrap_or(&Value::Null);
        assert!(kept.is_null() || *kept == json!([]), "{bulk}: {kept:#}");
    }
    let polled = owner
        .cell
        .get("/internal/v1/tenants/policies/snapshot", API);
    let polled = polled.await.expect(200)["template_generation"].clone();
    assert_eq!(catalog["generation"], polled);
}

/// A reader that is behind by more than one answer holds reads the whole catalog again: which
/// names are missing is not known to it.
#[tokio::test]
async fn an_answer_that_does_not_hold_every_change_says_so() {
    let owner = Owner::new().await;
    let read = |since: &FeedMark| {
        let since = since.clone();
        owner
            .cell
            .read(move |tx| templates::changes(tx, &since))
            .unwrap()
    };
    let now = || {
        let catalog = owner.cell.read(|tx| templates::catalog(tx, None, 1));
        let catalog = catalog.unwrap();
        FeedMark::new(catalog.epoch, catalog.generation)
    };
    owner.version("first", 9_001).await;
    let before = now();
    // Every name is a write of its own, and so has a generation of its own.
    for n in 1..=1_024 {
        let name = format!("n{n:04}");
        let body = boundary::from_value(owner.content(&name, n)).unwrap();
        let made = owner.cell.write(|tx| templates::register(tx, &body));
        made.unwrap();
    }
    let whole = read(&before);
    assert_eq!((whole.entries.len(), whole.complete), (1_024, true));
    owner.version("last", 9_002).await;
    let cut = read(&before);
    assert_eq!((cut.entries.len(), cut.complete), (1_024, false));
    assert!(cut.entries.iter().all(|e| e.name != "last"));
    let none = read(&now());
    assert_eq!((none.entries.len(), none.complete), (0, true));
}

/// A reader that names no generation holds nothing, and is told of every name there is.
#[tokio::test]
async fn a_changes_read_that_names_no_generation_answers_every_name() {
    let owner = Owner::new().await;
    let read = async |query: &str| {
        let path = format!("/internal/v1/template-catalog{query}");
        owner.cell.get(&path, API).await
    };
    let empty = read("").await.expect(200).clone();
    assert_eq!(empty["entries"], json!([]));
    assert_eq!(empty.get("next").unwrap_or(&Value::Null), &Value::Null);
    let (epoch, generation) = (&empty["epoch"], &empty["generation"]);
    let since = format!(
        "/changes?epoch={}&generation={generation}",
        epoch.as_str().unwrap()
    );
    let none = read(&since).await.expect(200).clone();
    assert_eq!(none["entries"], json!([]));
    assert_eq!(none["complete"], true);
    assert_eq!(&none["generation"], generation);
    owner.version("base", 1).await;
    for bare in ["/changes", "/changes?generation=0"] {
        let all = read(bare).await.expect(200).clone();
        assert_eq!(all["entries"].as_array().unwrap().len(), 1, "{bare}");
        assert_eq!(all["complete"], true);
    }
}

/// A push says what each version's start makes of its VM, and nothing of the application: its
/// environment is a secret, and most nodes that hold the version never run it.
#[tokio::test]
async fn a_push_names_what_a_start_makes_of_the_vm_and_not_the_start() {
    let owner = Owner::new().await;
    let mut content = owner.content("base", 1);
    content["start"] = json!({
        "argv": ["srv"],
        "env": {"TOKEN": "a-secret"},
        "readiness": {"probe": {"kind": "tcp", "port": 80}, "period_ms": 1_000, "timeout_secs": 5},
        "dev_shm_mib": 200,
        "hooks": {"after_restore": {
            "action": {"kind": "exec", "argv": ["srv", "--warm"]},
            "mode": "sync",
            "on_failure": "ignore",
            "timeout_ms": 1_000,
        }},
    });
    owner.post(content).await.expect(201);
    owner.version("plain", 2).await;
    let set = owner.distributed().await;
    assert_eq!(
        set[0]["start_vm"],
        json!({"dev_shm_mib": 200, "before_checkpoint": false, "after_restore": true})
    );
    assert!(set[1].get("start_vm").is_none());
    assert!(!json!(set).to_string().contains("a-secret"));
}

#[tokio::test]
async fn a_disk_with_other_scratch_disks_is_another_version() {
    let owner = Owner::new().await;
    let disk = json!({"size_bytes": 1 << 30, "fs": "ext4"});
    let of = |n: u128, disks: Value| {
        let mut body = owner.content("base", 1);
        body["artifact_id"] = json!(template_artifact(&owner.id, n));
        if !disks.is_null() {
            body["scratch_disks"] = disks;
        }
        body
    };
    let sent = async |body: Value| {
        let answer = owner.post(body).await;
        assert!(answer.status.is_success(), "{:#}", answer.body);
        (
            answer.body["version"].as_u64().unwrap(),
            answer.body["created"].as_bool().unwrap(),
        )
    };
    assert_eq!(sent(of(1, Value::Null)).await, (1, true));
    assert_eq!(sent(of(2, json!([disk]))).await, (2, true));
    let kept = owner.read("base", "&version=2").await;
    assert_eq!(kept.expect(200)["scratch_disks"], json!([disk]));
    assert_eq!(sent(of(3, json!([disk]))).await, (2, false));
    assert_eq!(sent(of(4, json!([]))).await, (1, false));
}

//! A cell of three nodes, and the life of a sandbox in it: each step one call, each thing it
//! leaves one question.

use agentrun_cp_store::logic::artifacts;
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::NodeInstanceKey;
use serde_json::{Value, json};

use super::*;

pub const TAG_A: &str = "tagaaaaa";
pub const TAG_B: &str = "tagbbbbb";
pub const TAG_C: &str = "tagccccc";

pub struct Cell {
    pub h: Harness,
    pub a: NodeInstanceKey,
    pub b: NodeInstanceKey,
    pub c: NodeInstanceKey,
}

impl std::ops::Deref for Cell {
    type Target = Harness;

    fn deref(&self) -> &Harness {
        &self.h
    }
}

impl Cell {
    /// The nodes `node-a`, `node-b` and `node-c`, each registered under its own tag.
    pub async fn new() -> Self {
        let cell = Cell {
            h: Harness::new(),
            a: node("node-a", 1),
            b: node("node-b", 2),
            c: node("node-c", 3),
        };
        for (node, tag) in [(&cell.a, TAG_A), (&cell.b, TAG_B), (&cell.c, TAG_C)] {
            register(&cell.h, node, tag).await;
        }
        cell
    }

    /// Sends a commit and answers its outcome.
    pub async fn commit(&self, body: Value) -> String {
        let answer = self.post("/internal/v1/archives/commits", API, body).await;
        outcome(&answer)
    }

    pub async fn abandon(&self, commit: &Commit, caller: &NodeInstanceKey) -> String {
        let body = commit.abandon(caller);
        let path = "/internal/v1/archives/abandonments";
        outcome(&self.post(path, API, body).await)
    }

    /// The archive of a sandbox its owner sent to the origin, under an attempt of its own.
    pub async fn archived(&self, sandbox_id: &str, tenancy: u64, by: &NodeInstanceKey) -> Commit {
        let mut commit = Commit::new(sandbox_id, tenancy, 0x100 + u128::from(tenancy));
        commit.attempt = agentrun_identity::Uuid::from_bytes(uuid::Uuid::new_v4().into_bytes());
        assert_eq!(self.commit(commit.body(by)).await, "committed");
        commit
    }

    pub async fn replicate(&self, body: Value) -> String {
        outcome(&self.post("/internal/v1/replicas/commits", API, body).await)
    }

    pub async fn command(&self, sandbox_id: &str, command: Value) -> Reply {
        let path = format!("/internal/v1/anchors/{sandbox_id}");
        self.put(&path, API, command).await
    }

    /// The anchor of a sandbox, or null where there is none.
    pub async fn anchor(&self, sandbox_id: &str) -> Value {
        let answer = self
            .get(&format!("/internal/v1/anchors/{sandbox_id}"), API)
            .await;
        found(answer)
    }

    /// The record of an artifact, or null where there is none.
    pub async fn record(&self, artifact_id: &str) -> Value {
        let path = format!("/internal/v1/artifacts/{artifact_id}");
        found(self.get(&path, ADMIN).await)
    }

    /// The state of an artifact and how many hold it.
    pub async fn held(&self, artifact_id: &str) -> (String, u64) {
        let record = self.record(artifact_id).await;
        let state = record["state"].as_str().unwrap().to_owned();
        (state, record["refcount"].as_u64().unwrap())
    }

    /// Every notice owed, as what is to be let go and the node that is told.
    pub async fn owed(&self) -> Vec<(String, String)> {
        let page = self
            .get("/internal/v1/node-notices?limit=1000", ADMIN)
            .await;
        let text = |notice: &Value, field: &str| notice[field].as_str().unwrap().to_owned();
        page.expect(200)["notices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| (text(&n["notice"], "subject"), text(&n["notice"], "node_id")))
            .collect()
    }

    /// The sandboxes whose replicas an incarnation left.
    pub async fn replicated(&self, node: &NodeInstanceKey) -> Vec<String> {
        let path = format!(
            "/internal/v1/anchors/replicated?node_id={}&instance_uid={}",
            node.node_id, node.instance_uid
        );
        sandboxes(self.get(&path, ADMIN).await.expect(200))
    }

    pub async fn pending(&self) -> Vec<String> {
        let page = self.get("/internal/v1/anchors/pending", ADMIN).await;
        sandboxes(page.expect(200))
    }

    /// An accepted operation of `kind` on a sandbox.
    pub async fn operation(&self, kind: &str, id: agentrun_identity::Uuid, sandbox_id: &str) {
        let mut create = operation_of(kind, id, TENANT, &id.to_string(), "asked");
        create["sandbox_id"] = json!(sandbox_id);
        let path = "/internal/v1/operations";
        self.post(path, API, create).await.expect(201);
    }

    pub async fn operation_now(&self, id: agentrun_identity::Uuid) -> Value {
        let path = format!("/internal/v1/operations/{id}");
        self.get(&path, API).await.expect(200).clone()
    }

    /// The names of `origin` a collector may not take, of those asked.
    pub async fn reached(&self, origin: &str, names: &[String]) -> Vec<String> {
        let keys: Vec<String> = names.iter().map(|name| format!("blobs/{name}")).collect();
        let path = format!("/internal/v1/origins/{origin}/reached");
        let answer = self.post(&path, COLLECTOR, json!({"keys": keys})).await;
        let reached = answer.expect(200)["reached"].as_array().unwrap().clone();
        let name = |key: &Value| key.as_str().unwrap().replace("blobs/", "");
        reached.iter().map(name).collect()
    }

    /// Changes the stored record of an artifact behind the API's back.
    pub fn damage(
        &self,
        artifact_id: &str,
        change: impl Fn(&mut agentrun_internal_api::models::InternalArtifactRecord) + Sync,
    ) {
        self.write(|tx| {
            let mut artifact = artifacts::load(tx, artifact_id, Lock::Update, true)?.unwrap();
            change(&mut artifact.record);
            artifacts::save(tx, &mut artifact, true)
        })
        .unwrap();
    }
}

pub fn outcome(answer: &Reply) -> String {
    answer.expect(200)["outcome"].as_str().unwrap().to_owned()
}

fn found(answer: Reply) -> Value {
    if answer.status == StatusCode::NOT_FOUND {
        return Value::Null;
    }
    answer.expect(200).clone()
}

pub fn sandboxes(page: &Value) -> Vec<String> {
    let anchors = page["anchors"].as_array().unwrap().iter();
    anchors
        .map(|a| a["sandbox_id"].as_str().unwrap().to_owned())
        .collect()
}

pub fn resume(artifact_id: &str, tenancy: u64, target: &NodeInstanceKey, n: u128) -> Value {
    json!({
        "command": "resume", "expect_artifact_id": artifact_id,
        "expect_tenancy": tenancy.to_string(), "target": node_json(target),
        "operation_id": op(n).to_string(), "lease_until": START_MS + 900_000
    })
}

/// A resume from the replica that a lost owner left.
pub fn resume_replica(
    artifact_id: &str,
    owner: &NodeInstanceKey,
    target: &NodeInstanceKey,
    n: u128,
) -> Value {
    let mut resume = resume(artifact_id, 0, target, n);
    resume["replica_of"] = node_json(owner);
    resume
}

/// A `confirm` or a `revert` of the restore that gave `tenancy`.
pub fn settle(command: &str, owner: &NodeInstanceKey, tenancy: u64, n: u128) -> Value {
    json!({
        "command": command, "owner": node_json(owner), "tenancy": tenancy.to_string(),
        "operation_id": op(n).to_string()
    })
}

pub fn killed(expect: Value, n: u128) -> Value {
    json!({
        "command": "delete", "expect": expect, "reason": "killed",
        "operation_id": op(n).to_string(), "source": null, "restore_spec": null, "expires_at": 0
    })
}

pub fn absent() -> Value {
    json!({"kind": "absent"})
}

pub fn active(owner: &NodeInstanceKey, tenancy: u64) -> Value {
    json!({"kind": "active", "owner": node_json(owner), "tenancy": tenancy.to_string()})
}

pub fn archived(commit: &Commit) -> Value {
    json!({
        "kind": "archived", "artifact_id": commit.artifact_id(),
        "tenancy": commit.tenancy.to_string()
    })
}

/// A replica round of a sandbox, sent by `caller`, and the checkpoint it names.
pub fn round(
    sandbox_id: &str,
    tenancy: u64,
    caller: &NodeInstanceKey,
    round: u64,
) -> (String, Value) {
    let operation = round_operation(sandbox_id, tenancy, round);
    let artifact = checkpoint_id(sandbox_id, tenancy, operation);
    let seed = format!("{sandbox_id}-{tenancy}-round-{round}");
    let commit = json!({
        "sandbox_id": sandbox_id, "tenancy": tenancy.to_string(), "round": round,
        "artifact": archive_artifact(&artifact, operation, &seed),
        "resume_mode": "memory_restore", "restore_spec": restore_spec(),
        "expires_at": START_MS + 3_600_000
    });
    (
        artifact,
        json!({"caller": node_json(caller), "commit": commit}),
    )
}

/// Puts another manifest into an archive artifact, with its true digest.
pub fn with_manifest(artifact: &mut Value, change: impl FnOnce(&mut Value)) {
    change(&mut artifact["manifest"]);
    let manifest = boundary::from_value(artifact["manifest"].clone()).unwrap();
    artifact["manifest_digest"] = json!(artifacts::manifest_digest(&manifest).unwrap());
}

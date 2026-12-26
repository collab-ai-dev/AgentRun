#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Random calls over every state machine of the store at once: sandboxes that are archived, moved,
//! replicated, paused and deleted, templates that come and go, a collection of their objects, nodes
//! that start again, and calls that are sent twice. After each one the whole of what is stored is
//! judged by what must hold whatever the order was.

mod support;

use std::collections::{BTreeMap, BTreeSet};

use agentrun_cp_store::anchor::{held_artifacts, owner_of, tenancy_of};
use agentrun_cp_store::backend::{Row, Select, Tx, Value as Cell};
use agentrun_cp_store::error::Result;
use agentrun_cp_store::logic::{anchors, copies};
use agentrun_cp_store::schema::Table;
use agentrun_identity::TenantId;
use agentrun_internal_api::models::{NodeInstanceKey, SandboxAnchor};
use axum::http::Method;
use serde_json::{Value, json};
use support::*;

/// A deterministic generator: a failure is repeated from its seed.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }

    fn one<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
        let n = u64::try_from(of.len()).unwrap();
        (n > 0).then(|| &of[usize::try_from(self.below(n)).unwrap()])
    }
}

/// What is stored, read in one snapshot.
#[derive(Default)]
struct Stored {
    anchors: BTreeMap<String, SandboxAnchor>,
    /// State, reference count and the objects it names, by artifact.
    artifacts: BTreeMap<String, (String, i64, Vec<String>)>,
    refs: BTreeSet<(String, String)>,
    /// The objects that have a present copy, and every present copy.
    present: BTreeMap<String, Vec<String>>,
    /// The body of each operation, and whether it is open.
    operations: BTreeMap<String, (bool, String)>,
    /// The admitted incarnations of each node.
    admitted: Vec<(String, String)>,
}

fn stored(tx: &mut dyn Tx) -> Result<Stored> {
    let mut out = Stored::default();
    let text = |row: &Row, column: &str| row.text(column).map(str::to_owned);
    for row in tx.select(&Select::from(Table::Anchors))? {
        out.anchors
            .insert(text(&row, "sandbox_id")?, anchors::of_row(&row)?);
    }
    for row in tx.select(&Select::from(Table::Artifacts))? {
        let of = (text(&row, "state")?, row.int("refcount")?, Vec::new());
        out.artifacts.insert(text(&row, "artifact_id")?, of);
    }
    for row in tx.select(&Select::from(Table::ArtifactContents))? {
        let names = serde_json::from_str(row.text("objects")?).unwrap();
        if let Some(artifact) = out.artifacts.get_mut(row.text("artifact_id")?) {
            artifact.2 = names;
        }
    }
    for row in tx.select(&Select::from(Table::ArtifactRefs))? {
        out.refs
            .insert((text(&row, "artifact_id")?, text(&row, "holder")?));
    }
    for row in tx.select(&Select::from(Table::ArtifactCopies))? {
        if row.text("state")? == copies::PRESENT {
            let of = out.present.entry(text(&row, "object")?).or_default();
            of.push(text(&row, "copy_key")?);
        }
    }
    for row in tx.select(&Select::from(Table::Operations))? {
        let of = (row.int("open")? == 1, text(&row, "body")?);
        out.operations.insert(text(&row, "operation_id")?, of);
    }
    for row in tx.select(&Select::from(Table::Nodes))? {
        if row.int("admitted")? == 1 {
            out.admitted
                .push((text(&row, "node_id")?, text(&row, "node_tag")?));
        }
    }
    Ok(out)
}

/// What was seen of the store so far.
#[derive(Default)]
struct Seen {
    tenancies: BTreeMap<String, i64>,
    owners: BTreeMap<(String, i64), NodeInstanceKey>,
    deleted: BTreeSet<String>,
    ended: BTreeMap<String, String>,
}

impl Seen {
    fn judge(&mut self, now: &Stored, after: &str) {
        for (sandbox_id, anchor) in &now.anchors {
            let tenancy = tenancy_of(anchor);
            let highest = self.tenancies.entry(sandbox_id.clone()).or_default();
            assert!(tenancy >= *highest, "{after}: {sandbox_id} went back");
            *highest = tenancy;
            if let Some(owner) = owner_of(Some(anchor)) {
                let key = (sandbox_id.clone(), tenancy);
                let first = self.owners.entry(key).or_insert_with(|| owner.clone());
                assert_eq!(first, owner, "{after}: tenancy {tenancy} has two owners");
            }
            let is_deleted = matches!(anchor, SandboxAnchor::DeletedAnchor(_));
            if self.deleted.contains(sandbox_id) {
                assert!(is_deleted, "{after}: {sandbox_id} came back");
            } else if is_deleted {
                self.deleted.insert(sandbox_id.clone());
            }
            for artifact in held_artifacts(Some(anchor)) {
                let held = &now.artifacts[&artifact];
                assert_eq!(held.0, "ready", "{after}: {sandbox_id} holds {artifact}");
                let holder = format!("anchor:{sandbox_id}");
                assert!(now.refs.contains(&(artifact, holder)), "{after}");
            }
        }
        self.deleted.retain(|id| now.anchors.contains_key(id));
        for (id, (state, count, objects)) in &now.artifacts {
            let holders = now.refs.iter().filter(|(of, _)| of == id).count();
            assert_eq!(*count, i64::try_from(holders).unwrap(), "{after}: {id}");
            if state == "ready" {
                for object in objects {
                    let has = now.present.contains_key(object);
                    assert!(has, "{after}: {id} names {object}, which is gone");
                }
            }
        }
        for (id, (open, body)) in &now.operations {
            match self.ended.get(id) {
                Some(end) => assert_eq!((false, end), (*open, body), "{after}: {id}"),
                None if !open => {
                    self.ended.insert(id.clone(), body.clone());
                }
                None => {}
            }
        }
        self.ended.retain(|id, _| now.operations.contains_key(id));
        let nodes: BTreeSet<_> = now.admitted.iter().map(|(node, _)| node).collect();
        let tags: BTreeSet<_> = now.admitted.iter().map(|(_, tag)| tag).collect();
        assert_eq!(nodes.len(), now.admitted.len(), "{after}");
        assert_eq!(tags.len(), now.admitted.len(), "{after}");
    }
}

type Sent = (Method, String, &'static str, Option<Value>);

struct World {
    h: Harness,
    /// The owner of the templates.
    tenant: String,
    rng: Lcg,
    /// The present incarnation of each node, and its tag.
    nodes: Vec<(NodeInstanceKey, &'static str)>,
    /// A sandbox of each node, and the incarnation it was born on.
    sandboxes: Vec<(String, NodeInstanceKey)>,
    /// Counts what must have a name of its own.
    n: u128,
    /// The operation of each sandbox's last resume.
    resumes: BTreeMap<String, agentrun_identity::Uuid>,
    /// The checkpoints that were sent, which a caller may send again.
    sent: Vec<Sent>,
}

const OPERATIONS: &str = "/internal/v1/operations";
const CONDEMNATIONS: &str = "/internal/v1/origins/o1/condemnations";

impl World {
    async fn new(seed: u64) -> Self {
        let h = Harness::new();
        let nodes = vec![
            (node("node-a", 1), "tagaaaaa"),
            (node("node-b", 2), "tagbbbbb"),
            (node("node-c", 3), "tagccccc"),
        ];
        for (node, tag) in &nodes {
            register(&h, node, tag).await;
        }
        let sandboxes = nodes
            .iter()
            .zip(1..)
            .map(|((node, tag), n)| (sandbox(tag, n), node.clone()));
        // A registration draws the ID, and what is picked at random stands in the order of names
        // that hold it: a walk repeats only with an ID that is given.
        let tenant = TenantId::from_value(77).unwrap().to_string();
        let row = vec![
            Cell::text(&tenant),
            Cell::text("acme"),
            Cell::Int(START_MS),
            Cell::Int(0),
        ];
        h.write(|tx| tx.insert(&Row::new(Table::Tenants, row.clone())?))
            .unwrap();
        World {
            tenant,
            h,
            rng: Lcg(seed),
            sandboxes: sandboxes.collect(),
            nodes,
            n: 100,
            resumes: BTreeMap::new(),
            sent: Vec::new(),
        }
    }

    fn next(&mut self) -> u128 {
        self.n += 1;
        self.n
    }

    /// Sends a call and keeps it. A refusal is an answer like another one here; a failure of the
    /// store is not.
    async fn send(&mut self, sent: Sent) -> Reply {
        let (method, path, token, body) = sent.clone();
        let reply = self.h.call(method, &path, Some(token), body).await;
        let status = reply.status.as_u16();
        assert!(status < 500, "{} answered {status}: {}", sent.1, reply.body);
        assert_ne!(status, 400, "{}: {}", sent.1, reply.body);
        self.sent.push(sent);
        reply
    }

    /// The node that holds a sandbox, else the one it was born on.
    fn holder(&self, now: &Stored, sandbox: usize) -> (NodeInstanceKey, u64) {
        let (id, born_on) = &self.sandboxes[sandbox];
        let anchor = now.anchors.get(id);
        let tenancy = anchor.map_or(0, tenancy_of).max(0);
        let owner = owner_of(anchor).unwrap_or(born_on);
        (owner.clone(), u64::try_from(tenancy).unwrap())
    }

    /// Another sandbox of the same node takes the place of one that is gone.
    fn replace(&mut self, sandbox: usize) {
        let (node, tag) = self.nodes[sandbox].clone();
        self.sandboxes[sandbox] = (support::sandbox(tag, self.next()), node);
    }

    async fn step(&mut self, now: &Stored) -> &'static str {
        let sandbox = usize::try_from(self.rng.below(3)).unwrap();
        // What ran on a host is gone once the host boots again, and only an anchor may have it
        // elsewhere. The node's next incarnation never speaks for it; the calls that the last one
        // sent may still arrive.
        let (id, born_on) = &self.sandboxes[sandbox];
        if !now.anchors.contains_key(id) && *born_on != self.nodes[sandbox].0 {
            self.replace(sandbox);
        }
        let id = self.sandboxes[sandbox].0.clone();
        let anchor = now.anchors.get(&id).cloned();
        let (owner, tenancy) = self.holder(now, sandbox);
        let at = format!("/internal/v1/anchors/{id}");
        match self.rng.below(17) {
            0..=2 => {
                let mut commit = Commit::new(&id, tenancy, self.next());
                commit.commit_not_after = self.h.clock_ms() + 60_000;
                // Under the pause that asked for it, where one is open.
                let pause = now.operations.iter().find(|(_, (open, body))| {
                    *open && body.contains(&id) && body.contains("\"pause\"")
                });
                commit.operation = pause.map(|(id, _)| id.parse().unwrap());
                if let Some(pause) = commit.operation {
                    commit.pause = pause;
                }
                let path = "/internal/v1/archives/commits".to_owned();
                self.send((Method::POST, path, API, Some(commit.body(&owner))))
                    .await;
                "an archive"
            }
            3 | 4 => {
                let Some(SandboxAnchor::ArchivedAnchor(held)) = &anchor else {
                    return "nothing";
                };
                let target = self.rng.one(&self.nodes).unwrap().0.clone();
                let operation = op(self.next());
                self.resumes.insert(id, operation);
                let resume = json!({
                    "command": "resume", "expect_artifact_id": held.artifact_id,
                    "expect_tenancy": held.tenancy, "target": node_json(&target),
                    "operation_id": operation.to_string(),
                    "lease_until": self.h.clock_ms() + 60_000
                });
                self.send((Method::PUT, at, API, Some(resume))).await;
                "a resume"
            }
            5 | 6 => {
                let Some(operation) = self.resumes.get(&id).copied() else {
                    return "nothing";
                };
                let verb = ["confirm", "revert"][usize::from(self.rng.below(3) == 0)];
                let settle = json!({
                    "command": verb, "owner": node_json(&owner),
                    "tenancy": tenancy.to_string(), "operation_id": operation.to_string()
                });
                self.send((Method::PUT, at, API, Some(settle))).await;
                "a resume's end"
            }
            7 => {
                let expect = match &anchor {
                    Some(SandboxAnchor::ArchivedAnchor(a)) => json!({
                        "kind": "archived", "artifact_id": a.artifact_id, "tenancy": a.tenancy
                    }),
                    Some(SandboxAnchor::ActiveAnchor(a)) => json!({
                        "kind": "active", "owner": node_json(&a.owner), "tenancy": a.tenancy
                    }),
                    _ => return "nothing",
                };
                let delete = json!({
                    "command": "delete", "expect": expect, "reason": "killed",
                    "operation_id": op(self.next()).to_string(), "source": null,
                    "restore_spec": null, "expires_at": 0
                });
                self.send((Method::PUT, at, API, Some(delete))).await;
                self.replace(sandbox);
                "a delete"
            }
            8 => {
                let round = u64::try_from(self.next()).unwrap();
                let operation = round_operation(&id, tenancy, round);
                let artifact = checkpoint_id(&id, tenancy, operation);
                let seed = format!("round-{round}");
                let replica = json!({"caller": node_json(&owner), "commit": {
                    "sandbox_id": id, "tenancy": tenancy.to_string(), "round": round,
                    "artifact": archive_artifact(&artifact, operation, &seed),
                    "resume_mode": "cold_boot", "restore_spec": restore_spec(), "expires_at": 1
                }});
                let path = "/internal/v1/replicas/commits".to_owned();
                self.send((Method::POST, path, API, Some(replica))).await;
                "a replica"
            }
            9 => {
                let release = json!({"sandbox_id": id, "tenancy": tenancy.to_string()});
                let release = json!({"caller": node_json(&owner), "release": release});
                let path = "/internal/v1/replicas/releases".to_owned();
                self.send((Method::POST, path, API, Some(release))).await;
                "a replica's release"
            }
            10 => {
                let n = self.next();
                let mut pause = operation_of("pause", op(n), TENANT, &format!("k{n}"), "p");
                pause["sandbox_id"] = json!(id);
                pause["deadline"] = json!(self.h.clock_ms() + 60_000);
                self.send((Method::POST, OPERATIONS.to_owned(), API, Some(pause)))
                    .await;
                "a pause"
            }
            11 => {
                let ids: Vec<&String> = now.operations.keys().collect();
                let Some(operation) = self.rng.one(&ids).map(|id| (*id).clone()) else {
                    return "nothing";
                };
                let failure = json!({"error": {
                    "code": "attempt_expired", "message": "late", "retryable": false,
                    "request_id": operation
                }});
                let path = format!("{OPERATIONS}/{operation}/failure");
                self.send((Method::POST, path, ADMIN, Some(failure))).await;
                "an operation's failure"
            }
            12 => {
                let n = self.next();
                let mut body = registration(
                    &self.tenant,
                    "base",
                    &template_artifact(&self.tenant, n),
                    "o1",
                );
                // Some of them reuse a copy that is there.
                let held = now
                    .present
                    .iter()
                    .filter(|(name, _)| name.starts_with("sha256:"));
                let held: Vec<(&String, &Vec<String>)> = held.collect();
                if let Some((object, keys)) = self.rng.one(&held) {
                    let copy = keys[0].rsplit_once('.').unwrap().1;
                    let reused = json!({"name": object, "copy": copy, "new": false});
                    body["object_digests"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!(object));
                    body["copies"].as_array_mut().unwrap().push(reused);
                }
                let path = "/internal/v1/templates".to_owned();
                self.send((Method::POST, path, API, Some(body))).await;
                "a template"
            }
            13 => {
                let version = self.rng.below(12) + 1;
                let path = format!(
                    "/internal/v1/templates/{}/base?version={version}",
                    self.tenant
                );
                self.send((Method::DELETE, path, API, None)).await;
                "a template's end"
            }
            14 => self.collect(now).await,
            15 => {
                self.h
                    .clock
                    .advance(i64::try_from(self.rng.below(8)).unwrap() * 900_000);
                let prune = json!({"retention_secs": 86_400, "limit": 64});
                let path = "/internal/v1/anchors/prune".to_owned();
                self.send((Method::POST, path, ADMIN, Some(prune))).await;
                "a prune"
            }
            _ if self.rng.below(4) == 0 => {
                let which = usize::try_from(self.rng.below(3)).unwrap();
                let n = self.next();
                let (name, tag) = (self.nodes[which].0.node_id.clone(), self.nodes[which].1);
                self.nodes[which].0 = node(&name, n);
                let record = node_record(&self.nodes[which].0, tag);
                let path = "/internal/v1/registry/nodes".to_owned();
                self.send((Method::POST, path, API, Some(record))).await;
                "a node's start"
            }
            _ => {
                let Some(again) = self.rng.one(&self.sent).cloned() else {
                    return "nothing";
                };
                // An old incarnation that registers again would take the node back.
                if again.1.ends_with("registry/nodes") {
                    return "nothing";
                }
                self.send(again).await;
                "a call sent again"
            }
        }
    }

    /// The next step of the origin's collector.
    async fn collect(&mut self, now: &Stored) -> &'static str {
        let lease = json!({"holder": "c1", "lease_ttl_secs": 60});
        let path = "/internal/v1/reap-leases/collector:o1".to_owned();
        let lease = self.send((Method::PUT, path, COLLECTOR, Some(lease))).await;
        let fence = lease.expect(200)["fence"].clone();
        let path = CONDEMNATIONS.to_owned();
        let list = self
            .send((Method::GET, path.clone(), COLLECTOR, None))
            .await;
        let open = list.expect(200)["condemnations"]
            .as_array()
            .unwrap()
            .clone();
        let open = open.into_iter().find(|c| c["purged_at"].is_null());
        let Some(open) = open else {
            let mut candidates = Vec::new();
            for (object, keys) in &now.present {
                if self.rng.below(3) == 0 {
                    let copy = keys[0].rsplit_once('.').unwrap().1;
                    let key = match object.strip_prefix("roots/") {
                        Some(_) => object.clone(),
                        None => format!("blobs/{object}"),
                    };
                    candidates.push(json!({"key": key, "copies": [copy]}));
                }
            }
            let body = json!({
                "holder": "c1", "fence": fence, "mode": "enforce",
                "listed_at": self.h.clock_ms(), "candidates": candidates
            });
            self.send((Method::POST, path, COLLECTOR, Some(body))).await;
            return "a condemnation";
        };
        let at = format!("{CONDEMNATIONS}/{}", open["condemnation_id"]);
        if open["decided_at"].is_null() {
            let nodes: Vec<Value> = self.nodes.iter().map(|(n, _)| node_json(n)).collect();
            let claimed: Vec<Value> = open["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|_| self.rng.below(4) == 0)
                .map(|c| c["key"].clone())
                .collect();
            let body = json!({
                "holder": "c1", "fence": fence, "acknowledged": nodes, "claimed": claimed
            });
            self.send((Method::PUT, format!("{at}/decision"), COLLECTOR, Some(body)))
                .await;
            return "a decision";
        }
        let deleted = self.rng.below(4) > 0;
        let body = json!({"holder": "c1", "fence": fence, "deleted": deleted});
        self.send((Method::PUT, format!("{at}/purge"), COLLECTOR, Some(body)))
            .await;
        "a purge"
    }
}

/// Walks 500 steps from `seed` and judges what is stored after each; `taken` counts the kinds.
async fn walk(seed: u64, taken: &mut BTreeMap<&'static str, u32>) -> World {
    let mut world = World::new(seed).await;
    let mut seen = Seen::default();
    let mut now = world.h.read(stored).unwrap();
    for step in 0..500 {
        let what = world.step(&now).await;
        *taken.entry(what).or_default() += 1;
        now = world.h.read(stored).unwrap();
        seen.judge(&now, &format!("seed {seed}, step {step}, after {what}"));
    }
    world
}

#[tokio::test(flavor = "multi_thread")]
async fn whatever_the_order_of_the_calls_what_is_stored_holds_together() {
    let mut taken: BTreeMap<&str, u32> = BTreeMap::new();
    let mut deleted_copies = 0;
    let mut first = None;
    for seed in 1..=6u64 {
        let world = walk(seed, &mut taken).await;
        let gone = |tx: &mut dyn Tx| {
            let deleted =
                agentrun_cp_store::backend::Cond::Eq("state", Cell::text(copies::DELETED));
            tx.count(Table::ArtifactCopies, &[deleted])
        };
        deleted_copies += world.h.read(gone).unwrap();
        let report = tokio::task::block_in_place(|| {
            agentrun_cp_store::maintenance::integrity(world.h.store.database())
        });
        assert!(report.unwrap().problems.is_empty());
        first.get_or_insert(world.sent);
    }
    // The walk came by every kind of step, and the collection took something.
    assert!(taken.values().all(|n| *n > 5), "{taken:?}");
    assert!(taken.len() == 17 && deleted_copies > 0, "{taken:?}");
    // A failure names its seed, so the seed gives the same calls again.
    let again = walk(1, &mut taken).await.sent;
    assert!(first.unwrap() == again, "seed 1 walked another way");
}

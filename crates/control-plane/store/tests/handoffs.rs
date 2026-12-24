//! A handoff from its commit to its end: what the one transaction writes, which commits it takes,
//! and who drives it on.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::schema::Table;
use agentrun_internal_api::models::NodeInstanceKey;
use serde_json::{Value, json};
use support::cell::*;
use support::*;

const HANDOFFS: &str = "/internal/v1/archives/handoffs";
const RECOVERIES: &str = "/internal/v1/handoffs";
const COMMITTED_AT: i64 = START_MS + 5_000;

/// A sandbox of `node-a` that a migration moves to `node-b`.
struct Move {
    cell: Cell,
    sb: String,
    commit: Commit,
    migration: agentrun_identity::Uuid,
}

impl std::ops::Deref for Move {
    type Target = Cell;

    fn deref(&self) -> &Cell {
        &self.cell
    }
}

impl Move {
    /// The migration is accepted, and nothing moved yet.
    async fn accepted() -> Self {
        let cell = Cell::new().await;
        let sb = sandbox(TAG_A, 1);
        let commit = Commit::new(&sb, 0, 1);
        let asked = Move {
            migration: op(40),
            cell,
            sb,
            commit,
        };
        asked.ask(op(40), &asked.sb).await;
        asked.clock.set(COMMITTED_AT);
        asked
    }

    async fn ask(&self, id: agentrun_identity::Uuid, sandbox_id: &str) {
        let create = create_migration(id, sandbox_id, &self.b);
        self.post("/internal/v1/operations", API, create)
            .await
            .expect(201);
    }

    /// The handoff `mode` names is committed, and its first target restores.
    async fn committed(mode: Value) -> Self {
        let moved = Move::accepted().await;
        let answer = moved.send(moved.body(mode)).await;
        assert_eq!(outcome(&answer), "committed");
        moved
    }

    /// The handoff of a sandbox that runs until its source stops it.
    async fn of_a_running_one() -> Self {
        Move::committed(json!({"kind": "running", "stop_timeout_secs": 30})).await
    }

    /// The store is closed, and opened again on what it wrote.
    fn restarted(self) -> Self {
        let Cell { h, a, b, c } = self.cell;
        let h = h.restarted();
        Move {
            cell: Cell { h, a, b, c },
            ..self
        }
    }

    fn body(&self, mode: Value) -> Value {
        let mut body = handoff_body(&self.commit, &self.a, &self.b, self.migration);
        body["request"]["handoff"]["mode"] = mode;
        body
    }

    async fn send(&self, body: Value) -> Reply {
        self.post(HANDOFFS, API, body).await
    }

    async fn step(&self, verb: &str, body: Value) -> Reply {
        let path = format!("{RECOVERIES}/{}:{verb}", self.sb);
        self.post(&path, API, body).await
    }

    async fn assign(&self, to: &NodeInstanceKey, tenancy: u64, n: u128) -> Reply {
        let body = json!({
            "expect_tenancy": tenancy.to_string(), "target": node_json(to),
            "operation_id": op(n).to_string(), "lease_until": self.clock_ms() + 120_000
        });
        self.step("assign", body).await
    }

    async fn revert(&self, owner: &NodeInstanceKey, tenancy: u64, n: u128) -> Value {
        let revert = settle("revert", owner, tenancy, n);
        let answer = self.command(&self.sb, revert).await;
        answer.expect(200)["anchor"].clone()
    }

    async fn recovery(&self) -> Reply {
        self.get(&format!("{RECOVERIES}/{}", self.sb), API).await
    }

    /// The sandboxes whose handoff the page of unfinished ones lists.
    async fn listed(&self) -> Vec<String> {
        let page = self.get(RECOVERIES, ADMIN).await;
        let recoveries = page.expect(200)["recoveries"].as_array().unwrap().clone();
        let id = |r: &Value| r["sandbox_id"].as_str().unwrap().to_owned();
        recoveries.iter().map(id).collect()
    }

    async fn migration_now(&self) -> Value {
        self.operation_now(self.migration).await
    }

    /// Everything a step of the handoff may change.
    async fn everything(&self) -> [Value; 4] {
        [
            self.anchor(&self.sb).await,
            self.recovery().await.body["attempts"].clone(),
            self.record(&self.commit.artifact_id()).await,
            self.migration_now().await,
        ]
    }

    /// Nothing of the handoff is stored, and its migration stands where it stood.
    async fn nothing_moved(&self, migration: &Value, what: &str) {
        assert_eq!(self.anchor(&self.sb).await, Value::Null, "{what}");
        let record = self.record(&self.commit.artifact_id()).await;
        assert_eq!(record, Value::Null, "{what}");
        let rows = self.read(|tx| tx.count(Table::Handoffs, &[])).unwrap();
        assert_eq!(rows, 0, "{what}");
        assert_eq!(&self.migration_now().await, migration, "{what}");
    }
}

fn confirm(owner: &NodeInstanceKey, tenancy: u64, n: u128, mode: &str) -> Value {
    json!({
        "owner": node_json(owner), "tenancy": tenancy.to_string(),
        "operation_id": op(n).to_string(), "mode": mode, "execution_id": op(900).to_string(),
        "activated_at_ms": COMMITTED_AT + 300, "after_commit_ms": 7
    })
}

#[tokio::test]
async fn a_handoff_archives_and_assigns_in_one_write_and_leaves_its_migration_open() {
    let moved = Move::of_a_running_one().await;
    let id = moved.commit.artifact_id();
    let anchor = moved.anchor(&moved.sb).await;
    assert_eq!(anchor["state"], "active");
    assert_eq!(anchor["owner"], node_json(&moved.b));
    assert_eq!(anchor["tenancy"], "1");
    let pending = &anchor["pending"];
    assert_eq!(pending["artifact_id"], json!(id));
    assert_eq!(pending["source"], node_json(&moved.a));
    assert_eq!(pending["operation_id"], json!(op(50).to_string()));
    assert_eq!(pending["assigned_at"], COMMITTED_AT);
    assert_eq!(pending["lease_until"], COMMITTED_AT + 120_000);
    // Its peers hold it and no origin does: whoever restores it later asks them.
    let record = moved.record(&id).await;
    let peers = json!({
        "root": digest("root"), "holders": [node_json(&moved.a), node_json(&moved.b)]
    });
    assert_eq!(record["refcount"], 1);
    assert_eq!(record["held"], peers);
    assert_eq!(record["durable_locations"], json!([]));

    let recovery = moved.recovery().await;
    let recovery = recovery.expect(200);
    let first = json!([{
        "owner": node_json(&moved.b), "tenancy": "1", "operation_id": op(50).to_string(),
        "lease_until": COMMITTED_AT + 120_000
    }]);
    assert_eq!(recovery["attempts"], first);
    assert_eq!(recovery["retry_attempts"], 3);
    assert_eq!(recovery["retry_until_ms"], COMMITTED_AT + 600_000);
    assert_eq!(recovery["mode"], "running");
    assert_eq!(recovery["expires_at_ms"], START_MS + 86_400_000);
    assert_eq!(recovery["peers"], peers);
    assert_eq!(recovery["anchor"], anchor);
    let sent = moved.body(Value::Null);
    assert_eq!(
        recovery["restore_plan"],
        sent["request"]["handoff"]["restore_plan"]
    );
    let migration = moved.migration_now().await;
    assert_eq!(migration["status"], "running");
    assert_eq!(migration["sandbox_progress"], "archive_committed");

    // The source did not see the answer. Its repeat changes no byte.
    let before = moved.everything().await;
    let running = json!({"kind": "running", "stop_timeout_secs": 30});
    let again = moved.send(moved.body(running)).await;
    assert_eq!(outcome(&again), "committed");
    assert_eq!(moved.everything().await, before);
}

#[tokio::test]
async fn a_handoff_that_its_source_alone_holds_says_so() {
    let moved = Move::accepted().await;
    let mut body = moved.body(json!({"kind": "paused"}));
    let peers = json!({"root": digest("root"), "holders": [node_json(&moved.a)]});
    body["request"]["peers"] = peers.clone();
    for _ in 0..2 {
        assert_eq!(outcome(&moved.send(body.clone()).await), "committed");
        let record = moved.record(&moved.commit.artifact_id()).await;
        assert_eq!(record["held"], peers);
        assert_eq!(moved.recovery().await.expect(200)["peers"], peers);
    }
}

#[tokio::test]
async fn a_handoff_commit_that_is_refused_writes_nothing() {
    let moved = Move::accepted().await;
    // A migration of another sandbox, and one of another tenant's.
    let other = sandbox(TAG_A, 2);
    moved.ask(op(41), &other).await;
    let mut foreign = create_migration(op(42), &moved.sb.replace(TENANT, "tenant02"), &moved.b);
    foreign["tenant_id"] = json!("tenant02");
    moved
        .post("/internal/v1/operations", API, foreign)
        .await
        .expect(201);
    // A pause of the very sandbox.
    moved.operation("pause", op(43), &moved.sb).await;

    let good = moved.body(json!({"kind": "running", "stop_timeout_secs": 30}));
    let with = |path: &str, value: Value| {
        let mut body = good.clone();
        *body["request"].pointer_mut(path).unwrap() = value;
        body
    };
    let migration = |n: u128| with("/handoff/migration_id", json!(op(n).to_string()));
    let holders = |n: u128| {
        let mut holders = vec![node_json(&moved.a)];
        holders.extend((1..n).map(|n| node_json(&node("node-b", 100 + n))));
        with("/peers/holders", json!(holders))
    };
    let mut located = good.clone();
    let origin = archive_artifact(&moved.commit.artifact_id(), moved.commit.pause, "x");
    located["request"]["commit"]["artifact"]["durable_locations"] =
        origin["durable_locations"].clone();
    let before = moved.migration_now().await;
    for (what, body) in [
        ("another sandbox's migration", migration(41)),
        ("another tenant's migration", migration(42)),
        ("a pause", migration(43)),
        (
            "another node than the migration's target",
            with("/handoff/target", node_json(&moved.c)),
        ),
        (
            "the source as its own target",
            with("/handoff/target", node_json(&moved.a)),
        ),
        ("one attempt", with("/handoff/retry_attempts", json!(1))),
        (
            "seventeen attempts",
            with("/handoff/retry_attempts", json!(17)),
        ),
        (
            "no time to stop",
            with("/handoff/mode/stop_timeout_secs", json!(0)),
        ),
        (
            "a lease below a minute",
            with("/handoff/restore_lease_secs", json!(59)),
        ),
        (
            "a window over a day",
            with("/handoff/retry_window_secs", json!(86_401)),
        ),
        (
            "a window within the lease",
            with("/handoff/retry_window_secs", json!(120)),
        ),
        ("seventeen holders", holders(17)),
        ("a location at an origin", located),
    ] {
        let answer = moved.send(body).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        assert_eq!(answer.body["code"], "invalid_request", "{what}");
        moved.nothing_moved(&before, what).await;
    }
    // A migration that nobody knows any more cannot say where its sandbox goes.
    let answer = moved.send(migration(44)).await;
    assert_eq!(outcome(&answer), "superseded");
    moved.nothing_moved(&before, "no migration").await;
    for n in [41, 42, 43] {
        assert_eq!(moved.operation_now(op(n)).await["status"], "accepted");
    }
}

/// Its own row would hold the sandbox at one tenancy and the anchor name it at the next.
#[tokio::test]
async fn a_sandbox_is_not_handed_off_to_the_node_that_runs_it() {
    let moved = Move::accepted().await;
    let sb = sandbox(TAG_A, 3);
    let own = create_migration(op(44), &sb, &moved.a);
    moved
        .post("/internal/v1/operations", API, own)
        .await
        .expect(201);
    let commit = Commit::new(&sb, 0, 3);
    let mut body = handoff_body(&commit, &moved.a, &moved.a, op(44));
    body["request"]["peers"]["holders"] = json!([node_json(&moved.a)]);
    moved.send(body).await.refused(400, "invalid_request");
    assert_eq!(moved.anchor(&sb).await, Value::Null);
    assert_eq!(moved.record(&commit.artifact_id()).await, Value::Null);
}

#[tokio::test]
async fn only_the_node_that_runs_a_sandbox_hands_it_off() {
    let moved = Move::accepted().await;
    let before = moved.migration_now().await;
    let mut body = handoff_body(&moved.commit, &moved.c, &moved.b, moved.migration);
    body["request"]["peers"]["holders"] = json!([node_json(&moved.c)]);
    assert_eq!(outcome(&moved.send(body).await), "superseded");
    moved.nothing_moved(&before, "a stranger's handoff").await;
}

#[tokio::test]
async fn a_handoff_of_a_migration_that_ended_writes_nothing() {
    let moved = Move::accepted().await;
    let failure = |reason: &str, place: &str| {
        let path = format!(
            "/internal/v1/operations/{}/migration-failure",
            moved.migration
        );
        let body = json!({"reason": reason, "outcome": place, "message": reason});
        (path, body)
    };
    let (path, body) = failure("stop_timeout", "running_on_source");
    moved.post(&path, API, body).await.expect(200);
    let ended = moved.migration_now().await;
    assert_eq!(ended["status"], "failed");
    assert_eq!(ended["result"]["reason"], "stop_timeout");
    assert_eq!(ended["result"]["outcome"], "running_on_source");
    // What is said of a migration that has ended changes nothing of it, its revision included.
    let (path, body) = failure("aborted", "archived");
    moved.clock.advance(1_000);
    moved.post(&path, API, body).await.expect(200);
    assert_eq!(moved.migration_now().await, ended);
    let answer = moved.send(moved.body(json!({"kind": "paused"}))).await;
    assert_eq!(outcome(&answer), "superseded");
    moved.nothing_moved(&ended, "an ended migration").await;
}

#[tokio::test]
async fn a_migration_failure_ends_a_migration_and_nothing_else() {
    let moved = Move::accepted().await;
    moved.operation("pause", op(43), &moved.sb).await;
    let pause = moved.operation_now(op(43)).await;
    let body = json!({"reason": "aborted", "outcome": null, "message": "x"});
    let path = |n: u128| format!("/internal/v1/operations/{}/migration-failure", op(n));
    let unknown = moved.post(&path(99), API, body.clone()).await;
    unknown.refused(404, "not_found");
    let of_pause = moved.post(&path(43), API, body).await;
    of_pause.refused(400, "invalid_request");
    assert_eq!(moved.operation_now(op(43)).await, pause);
}

#[tokio::test]
async fn a_confirmed_handoff_completes_its_migration_and_drops_its_recovery() {
    let moved = Move::of_a_running_one().await;
    let settled = confirm(&moved.b, 1, 50, "running");
    let answer = moved.step("confirm", settled.clone()).await;
    let anchor = answer.expect(200)["anchor"].clone();
    assert_eq!(anchor["owner"], node_json(&moved.b));
    assert_eq!(anchor["pending"], Value::Null);
    let migration = moved.migration_now().await;
    assert_eq!(migration["status"], "completed");
    let result = &migration["result"];
    assert_eq!(result["outcome"], "running_on_target");
    assert_eq!(result["target_node_id"], "node-b");
    assert_eq!(
        result["stop"],
        json!({"source_ms": 40, "after_commit_ms": 7})
    );
    assert_eq!(result["execution_id"], json!(op(900).to_string()));
    assert_eq!(result["activated_at_ms"], COMMITTED_AT + 300);
    moved.recovery().await.refused(404, "not_found");
    assert!(moved.listed().await.is_empty());
    // The source drops what it kept; the target runs from its own.
    let told = [(moved.commit.artifact_id(), "node-a".to_owned())];
    assert_eq!(moved.owed().await, told);
    let again = moved.step("confirm", settled).await;
    assert_eq!(again.expect(200)["anchor"], anchor);
    assert_eq!(moved.migration_now().await, migration);
    assert_eq!(moved.owed().await, told);
}

#[tokio::test]
async fn a_paused_sandbox_moves_paused_and_nobody_waited_for_its_stop() {
    let moved = Move::accepted().await;
    let mut body = moved.body(json!({"kind": "paused"}));
    body["request"]
        .as_object_mut()
        .unwrap()
        .remove("source_ms")
        .unwrap();
    assert_eq!(outcome(&moved.send(body).await), "committed");
    let recovery = moved.recovery().await;
    assert_eq!(recovery.expect(200)["mode"], "paused");
    let mut paused = confirm(&moved.b, 1, 50, "paused");
    paused["after_commit_ms"] = Value::Null;
    moved.step("confirm", paused).await.expect(200);
    let result = moved.migration_now().await["result"].clone();
    assert_eq!(result["outcome"], "paused_on_target");
    assert_eq!(
        result["stop"],
        json!({"source_ms": null, "after_commit_ms": null})
    );
}

#[tokio::test]
async fn a_handoff_goes_on_after_a_restart_of_the_store() {
    // Its target took the sandbox: the confirm finds what it names.
    let moved = Move::of_a_running_one().await;
    let before = moved.everything().await;
    let recovery = moved.recovery().await.expect(200).clone();
    assert_eq!(recovery["anchor"], before[0]);
    let moved = moved.restarted();
    assert_eq!(moved.everything().await, before);
    assert_eq!(moved.recovery().await.expect(200), &recovery);
    assert_eq!(moved.listed().await, std::slice::from_ref(&moved.sb));
    let settled = confirm(&moved.b, 1, 50, "running");
    let confirmed = moved.step("confirm", settled).await;
    assert_eq!(confirmed.expect(200)["anchor"]["pending"], Value::Null);
    assert_eq!(moved.migration_now().await["status"], "completed");
    moved.recovery().await.refused(404, "not_found");

    // Its target failed: the next one is assigned.
    let moved = Move::of_a_running_one().await;
    moved.revert(&moved.b, 1, 50).await;
    let before = moved.everything().await;
    let moved = moved.restarted();
    assert_eq!(moved.everything().await, before);
    let assigned = moved.assign(&moved.c, 1, 51).await;
    let assigned = &assigned.expect(200)["anchor"];
    assert_eq!(assigned["tenancy"], "2");
    assert_eq!(assigned["owner"], node_json(&moved.c));
    let attempts = moved.recovery().await.expect(200)["attempts"].clone();
    assert_eq!(attempts.as_array().unwrap().len(), 2, "{attempts}");
}

#[tokio::test]
async fn a_target_that_failed_leaves_the_handoff_to_the_next_one() {
    let moved = Move::of_a_running_one().await;
    let reverted = moved.revert(&moved.b, 1, 50).await;
    assert_eq!(reverted["state"], "archived");
    // This is what a driver that starts now goes on from.
    assert_eq!(moved.listed().await, std::slice::from_ref(&moved.sb));
    assert_eq!(moved.recovery().await.expect(200)["anchor"], reverted);
    assert_eq!(moved.migration_now().await["status"], "running");
    assert_eq!(moved.revert(&moved.b, 1, 50).await, reverted);

    let assigned = moved.assign(&moved.c, 1, 51).await;
    let assigned = assigned.expect(200)["anchor"].clone();
    assert_eq!(assigned["tenancy"], "2");
    assert_eq!(assigned["owner"], node_json(&moved.c));
    // Its answer was lost: the repeat gives nothing, and costs no attempt.
    let again = moved.assign(&moved.c, 1, 51).await;
    assert_eq!(again.expect(200)["anchor"], assigned);
    let recovery = moved.recovery().await;
    let attempts = recovery.expect(200)["attempts"].as_array().unwrap().clone();
    let given: Vec<_> = attempts
        .iter()
        .map(|a| (a["owner"]["node_id"].as_str(), a["tenancy"].as_str()))
        .collect();
    assert_eq!(
        given,
        [(Some("node-b"), Some("1")), (Some("node-c"), Some("2"))]
    );
}

#[tokio::test]
async fn the_last_attempt_is_the_source_s_and_a_refusal_costs_none() {
    let moved = Move::of_a_running_one().await;
    moved.revert(&moved.b, 1, 50).await;
    moved.assign(&moved.c, 1, 51).await.expect(200);
    moved.revert(&moved.c, 2, 51).await;
    let before = moved.everything().await;
    let fourth = node("node-d", 4);
    register(&moved, &fourth, "tagddddd").await;
    for target in [&moved.b, &fourth] {
        let refused = moved.assign(target, 2, 52).await;
        refused.refused(409, "lifecycle_conflict");
        assert_eq!(moved.everything().await, before);
    }
    let answer = moved.assign(&moved.a, 2, 52).await;
    let anchor = &answer.expect(200)["anchor"];
    assert_eq!(anchor["tenancy"], "3");
    assert_eq!(anchor["owner"], node_json(&moved.a));
}

#[tokio::test]
async fn a_handoff_is_given_up_once_its_window_is_over_and_its_checkpoint_stays() {
    let moved = Move::of_a_running_one().await;
    moved.clock.set(COMMITTED_AT + 2_000);
    let archive = moved.revert(&moved.b, 1, 50).await;
    let before = moved.everything().await;
    let early = moved.step("exhaust", json!(null)).await;
    early.refused(409, "lifecycle_conflict");
    assert_eq!(moved.everything().await, before);
    moved.clock.set(COMMITTED_AT + 601_000);
    for _ in 0..2 {
        let answer = moved.step("exhaust", json!(null)).await;
        assert_eq!(answer.expect(200)["anchor"], archive);
        moved.recovery().await.refused(404, "not_found");
        let migration = moved.migration_now().await;
        assert_eq!(migration["status"], "failed");
        assert_eq!(migration["result"]["outcome"], "archived");
    }
    let held = moved.held(&moved.commit.artifact_id()).await;
    assert_eq!(held.1, 1, "{held:?}");
}

/// Who resumes a sandbox does not know that it moves: it waits until the handoff gave up.
#[tokio::test]
async fn a_plain_resume_takes_no_sandbox_from_its_handoff() {
    let moved = Move::of_a_running_one().await;
    let id = moved.commit.artifact_id();
    let plain = settle("confirm", &moved.b, 1, 50);
    let answer = moved.command(&moved.sb, plain).await;
    answer.refused(409, "anchor_superseded");
    moved.revert(&moved.b, 1, 50).await;
    let before = moved.everything().await;
    let plain = resume(&id, 1, &moved.c, 60);
    let answer = moved.command(&moved.sb, plain.clone()).await;
    answer.refused(409, "anchor_superseded");
    assert_eq!(moved.everything().await, before);
    moved.clock.set(COMMITTED_AT + 601_000);
    moved.step("exhaust", json!(null)).await.expect(200);
    moved.command(&moved.sb, plain).await.expect(200);
}

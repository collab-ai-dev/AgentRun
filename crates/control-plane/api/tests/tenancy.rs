//! What one tenant has is absent for every other, on each route that names an object: in its path,
//! in its body, and in the lists. The routes are read from the contract, so a new one is asked too.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeSet;

use agentrun_identity::{ObjectDigest, TenantId};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::contract::{Operation, filled, operations, sample, sample_body};
use support::life::Calls;
use support::*;

const HOST: &str = "tools.example.com";

/// One of each kind of object that a tenant can have, and for each a name of the same form that
/// nobody has.
struct Things {
    owner: TenantId,
    sandbox: [String; 2],
    disk_version: [String; 2],
    operation: [String; 2],
    snapshot: [String; 2],
    toolkit: [String; 2],
    template: [String; 2],
    profile: [String; 2],
    policy: [String; 2],
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

/// `id` with another last character of its number.
fn near(id: &str) -> String {
    let (head, last) = id.split_at(id.len() - 1);
    format!("{head}{}", if last == "0" { "1" } else { "0" })
}

/// A disk version of `sandbox`, of which its node, the first one, has told the cell. It holds
/// nothing yet, so its usage is the same at every look.
async fn disk_version(cell: &Cell, sandbox: &str) -> String {
    let id = format!("dv1-{sandbox}-0190f1e2d3c47a5b8c6d7e8f90a1b2c4");
    let version = json!({
        "id": id, "sequence": 0, "taken_at_ms": 1_000, "data_disk_bytes": 1 << 30,
        "labels": {}, "keep": false, "durability": "local",
    });
    let digest = ObjectDigest::of_bytes(id.as_bytes());
    let report = json!({"disks": [{
        "sandbox_id": sandbox, "digest": digest, "size_bytes": 1 << 30, "held_bytes": 0,
        "versions": [version],
    }]});
    let token = Some(cell.nodes[0].identity_token.as_str());
    let path = "/internal/v1/disk-versions:report";
    let reply = cell.call(Method::POST, path, token, Some(report)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    id
}

/// Tenant acme with one of everything.
async fn things(cell: &Cell) -> Things {
    let owner = cell.tenant();
    let hosts = json!({"hosts": [HOST]});
    let path = "/internal/v1/toolkits/hosts";
    store_admin(&cell.store, Method::PUT, path, hosts).await;
    register_template(&cell.store, owner, "kept-image", 1).await;
    let of = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    let snapshot = ready_checkpoint(&cell.store, owner, of).await;
    cell.placer.push(Script::Ready { on: 0 });
    let sandbox = cell.create().await.to_string();
    let disk_version = disk_version(cell, &sandbox).await;
    let own = async |method: Method, path: &str, body: Value| {
        let named = [("idempotency-key", "own")];
        let reply = cell
            .call_with(method, path, Some(TENANT_TOKEN), Some(body), &named)
            .await;
        assert!(reply.status.is_success(), "{path}: {}", reply.body);
        reply.body
    };
    let policy = json!({"allow": {"mode": "none"}, "deny": []});
    let path = "/v1/network-policies/kept-rules/versions/v1";
    own(Method::PUT, path, policy).await;
    let profile = json!({
        "source": {"kind": "boot", "template": format!("{owner}/kept-image")}, "count": 1
    });
    own(Method::PUT, "/v1/warm-profiles/kept-stock", profile).await;
    let kit = json!({"format": "tar", "source": {
        "url": "s3://kits/a.tar", "endpoint": format!("https://{HOST}"),
        "access_key_id": "AKID", "secret_access_key": "s3cr3t",
    }});
    let kit = own(Method::POST, "/v1/toolkits", kit).await;
    let toolkit = text(&kit["toolkit"]["toolkit_id"]);
    let operation = text(&kit["operation"]["operation_id"]);
    let absent = sample("SandboxId", owner.as_str());
    let named = |name: &str| [name.to_owned(), "nobodys".to_owned()];
    Things {
        owner,
        sandbox: [sandbox, absent],
        disk_version: [disk_version, sample("DiskVersionId", owner.as_str())],
        operation: [operation.clone(), near(&operation)],
        snapshot: [snapshot.clone(), near(&snapshot)],
        toolkit: [toolkit.clone(), near(&toolkit)],
        template: named("kept-image"),
        profile: named("kept-stock"),
        policy: named("kept-rules"),
    }
}

impl Things {
    /// The object that the parameter `name` of `operation`, an `of`, names, and one that nobody has; none
    /// for a parameter that is no object's name.
    fn named(&self, operation: &Operation, name: &str, of: &str) -> Option<&[String; 2]> {
        Some(match name {
            _ if of == "DiskVersionId" => &self.disk_version,
            "id" if operation.path.starts_with("/v1/operations/") => &self.operation,
            "id" | "sandbox_id" => &self.sandbox,
            "operation_id" => &self.operation,
            "artifact_id" => &self.snapshot,
            "toolkit_id" => &self.toolkit,
            "name" => &self.template,
            "profile_id" => &self.profile,
            "policy_id" => &self.policy,
            "owner" | "port" | "version" => return None,
            other => panic!("{}: what does the parameter {other} name?", operation.id),
        })
    }

    /// The path of `operation` to acme's object, or to one that nobody has; none where it names
    /// none.
    fn path(&self, operation: &Operation, absent: usize) -> Option<String> {
        let mut path = operation.path.clone();
        let mut names = false;
        for (name, of) in &operation.parameters {
            if let Some(object) = self.named(operation, name, of) {
                path = path.replace(&format!("{{{name}}}"), &object[absent]);
                names = true;
            }
        }
        let rest = Operation {
            path,
            ..operation.clone()
        };
        let mut path = filled(&rest, self.owner.as_str(), None);
        if operation.id == "deleteTemplateVersion" {
            path.push_str("?version=1");
        }
        names.then_some(path)
    }

    /// A request of `operation` whose body names each of acme's objects that it can name, or ones
    /// that nobody has.
    fn bodies(&self, operation: &str, absent: usize) -> Vec<Value> {
        let template = format!("{}/{}", self.owner, self.template[absent]);
        let boot = |template: &str| json!({"kind": "boot", "template": template});
        let restore = |from: Value, template: &str| json!({"source": {"kind": "restore", "from": from, "template": template}});
        let snapshot = json!({"kind": "snapshot", "snapshot": self.snapshot[absent]});
        let kit = json!({"toolkit": self.toolkit[absent], "as": "kit"});
        let mount = json!({"toolkit": self.toolkit[absent], "path": "/opt/kit"});
        let policy = json!({"policy_id": self.policy[absent], "version": "v1"});
        match operation {
            "createSandbox" => vec![
                json!({"source": boot(&template)}),
                restore(json!({"kind": "startup"}), &template),
                restore(snapshot, "base"),
                json!({"source": boot("base"), "toolkits": [mount]}),
                json!({"source": boot("base"), "network": {"policy": {"restrictions": [policy]}}}),
            ],
            "setWarmProfile" => vec![json!({"source": boot(&template), "count": 1})],
            "rollbackSandbox" => vec![json!({"snapshot_id": self.snapshot[absent]})],
            "createSandboxExport" => vec![kit],
            "updateSandboxNetworkPolicy" => vec![json!({
                "expected_revision": 1, "policy": {"restrictions": [policy]}
            })],
            _ => Vec::new(),
        }
    }

    /// `body` with each name of acme's in place of the absent one, and without the request's ID.
    fn same_words(&self, body: &Value) -> Value {
        let mut words = body.to_string();
        for named in [
            // Its ID has the sandbox's in it.
            &self.disk_version,
            &self.sandbox,
            &self.operation,
            &self.snapshot,
            &self.toolkit,
            &self.template,
            &self.profile,
            &self.policy,
        ] {
            for name in named {
                words = words.replace(name.as_str(), "NAME");
            }
        }
        let mut body: Value = serde_json::from_str(&words).unwrap();
        if let Some(body) = body.as_object_mut() {
            body.remove("request_id");
        }
        body
    }
}

/// Every object of the owner, as the owner reads it.
async fn view(cell: &Cell, things: &Things) -> Vec<(String, Value)> {
    let mut seen = Vec::new();
    for operation in operations("public") {
        let reads = operation.method == Method::GET && !operation.id.starts_with("stream");
        if !reads {
            continue;
        }
        let path = things.path(&operation, 0).unwrap_or(operation.path);
        let path = match path.as_str() {
            "/v1/network-policies" => format!("{path}?policy_id=kept-rules"),
            _ => path,
        };
        let reply = cell.call(Method::GET, &path, Some(TENANT_TOKEN), None);
        let mut body = reply.await.body;
        if let Some(body) = body.as_object_mut() {
            body.remove("request_id");
        }
        seen.push((path, body));
    }
    seen
}

/// Watches what the store and the nodes are asked.
fn watched(cell: &Cell) -> Calls {
    let calls = Calls::default();
    calls.watch(cell, STORE, cell.store.clone(), |_| None);
    for node in &cell.nodes {
        calls.watch(cell, &node.origin, node.router(), |_| None);
    }
    calls
}

/// The calls that are more than a read.
fn writes(calls: &Calls) -> Vec<String> {
    let mut calls = calls.take();
    calls.retain(|call| !call.contains(" GET ") && !call.ends_with(" query"));
    calls
}

#[tokio::test]
async fn another_tenant_s_object_answers_as_one_that_nobody_has_on_every_route() {
    let cell = Cell::with(store_router(), TOOLKIT_SEAL).await;
    let things = things(&cell).await;
    let before = view(&cell, &things).await;
    let calls = watched(&cell);
    let mut asked = BTreeSet::new();
    for operation in operations("public") {
        let Some(own) = things.path(&operation, 0) else {
            continue;
        };
        let absent = things.path(&operation, 1).unwrap();
        if matches!(
            &*operation.id,
            "setWarmProfile" | "publishNetworkPolicyVersion"
        ) {
            // It makes the caller's own, which has the same name.
            continue;
        }
        asked.insert(operation.id.clone());
        let body = sample_body(&operation.id, things.owner.as_str());
        let mut answers = Vec::new();
        for path in [own, absent] {
            let method = operation.method.clone();
            let named = [("idempotency-key", "k-foreign")];
            let reply = cell
                .call_with(method, &path, Some(OTHER_TOKEN), body.clone(), &named)
                .await;
            let what = format!("{} {path}: {}", operation.id, reply.body);
            // The path itself names the owner, who alone writes there.
            let status = match &*operation.id {
                "registerTemplate" => StatusCode::FORBIDDEN,
                // The versions that the caller may read: none.
                "listTemplateVersions" => StatusCode::OK,
                _ => StatusCode::NOT_FOUND,
            };
            assert_eq!(reply.status, status, "{what}");
            answers.push(things.same_words(&reply.body));
        }
        assert_eq!(answers[0], answers[1], "{}", operation.id);
        let asked_to_write = writes(&calls);
        // The names of profiles and policies are the caller's own: the store looks among those.
        let of_the_caller = (operation.parameters.iter())
            .any(|(name, _)| matches!(&**name, "profile_id" | "policy_id"));
        if !of_the_caller {
            assert_eq!(asked_to_write, Vec::<String>::new(), "{}", operation.id);
        }
    }
    assert!(asked.len() > 40, "{asked:?}");
    for name in [
        "getDiskVersion",
        "amendDiskVersion",
        "deleteDiskVersion",
        "amendTenantDiskVersion",
        "deleteTenantDiskVersion",
    ] {
        assert!(asked.contains(name), "{name}: {asked:?}");
    }
    assert_eq!(view(&cell, &things).await, before);
}

#[tokio::test]
async fn a_body_that_names_another_tenant_s_object_answers_as_one_that_names_nobody_s() {
    let cell = Cell::with(store_router(), TOOLKIT_SEAL).await;
    let things = things(&cell).await;
    let globex = cell.server.tenants()["globex"];
    register_template(&cell.store, globex, "base", 2).await;
    let base = json!({"source": {"kind": "boot", "template": "base"}});
    let path = "/v1/sandboxes";
    let made = cell
        .call(Method::POST, path, Some(OTHER_TOKEN), Some(base))
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let mine = text(&made.body["sandbox_id"]);
    let before = view(&cell, &things).await;
    let mut asked = 0;
    for operation in operations("public") {
        let bodies = things.bodies(&operation.id, 0);
        for (own, absent) in bodies.into_iter().zip(things.bodies(&operation.id, 1)) {
            asked += 1;
            // The caller's own sandbox, and its own profile.
            let path = operation.path.replace("{id}", &mine);
            let path = path.replace("{profile_id}", "mine");
            let mut answers = Vec::new();
            for body in [own, absent] {
                let method = operation.method.clone();
                let named = format!("k-{asked}-{}", answers.len());
                let reply = cell
                    .call_with(
                        method,
                        &path,
                        Some(OTHER_TOKEN),
                        Some(body.clone()),
                        &[("idempotency-key", named.as_str())],
                    )
                    .await;
                let what = format!("{} {body}: {}", operation.id, reply.body);
                assert!(reply.status.is_client_error(), "{what}");
                answers.push((reply.status, things.same_words(&reply.body)));
            }
            assert_eq!(answers[0], answers[1], "{}", operation.id);
        }
    }
    assert_eq!(asked, 9);
    assert_eq!(view(&cell, &things).await, before);
}

#[tokio::test]
async fn a_list_names_nothing_of_another_tenant() {
    let cell = Cell::with(store_router(), TOOLKIT_SEAL).await;
    let _ = things(&cell).await;
    let mut asked = 0;
    for operation in operations("public") {
        if !operation.id.starts_with("list") || !operation.parameters.is_empty() {
            continue;
        }
        asked += 1;
        let queries = match &*operation.id {
            "listNetworkPolicyVersions" => vec!["?policy_id=kept-rules".to_owned()],
            _ => vec![String::new()],
        };
        for query in queries {
            let path = format!("{}{query}", operation.path);
            let own = cell.call(Method::GET, &path, Some(TENANT_TOKEN), None);
            let own = own.await;
            let holds = |body: &Value| {
                let mut lists = body
                    .as_object()
                    .unwrap()
                    .values()
                    .filter_map(Value::as_array);
                lists.any(|list| !list.is_empty())
            };
            assert!(holds(&own.body), "{path}: {}", own.body);
            let reply = cell.call(Method::GET, &path, Some(OTHER_TOKEN), None);
            let reply = reply.await;
            assert_eq!(reply.status, StatusCode::OK, "{path}: {}", reply.body);
            assert!(!holds(&reply.body), "{path}: {}", reply.body);
        }
    }
    assert_eq!(asked, 8);
}

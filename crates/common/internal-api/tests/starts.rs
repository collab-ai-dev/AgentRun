#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A node's start is one of six, and what one of them has the others do not take: a start whose
//! parts contradict each other is refused where it arrives.

use std::collections::BTreeMap;
use std::path::PathBuf;

use agentrun_identity::{ContentDigest, canon};
use agentrun_internal_api::models::NodeWorkload;
use serde_json::{Value, json};

const KINDS: [&str; 6] = [
    "boot_configured",
    "boot_registered",
    "restore_startup_local",
    "restore_startup_registered",
    "restore_snapshot_configured",
    "restore_snapshot_registered",
];

/// The parts of the recorded bodies called `name`, wherever they stand.
fn parts(value: &Value, name: &str, found: &mut Vec<Value>) {
    match value {
        Value::Object(members) => {
            for (key, member) in members {
                if key == name && member.is_object() {
                    found.push(member.clone());
                }
                parts(member, name, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|item| parts(item, name, found)),
        _ => {}
    }
}

fn recorded(name: &str) -> Vec<Value> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/node-control/whole-bodies.valid.json");
    let bodies: Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    let mut found = Vec::new();
    parts(&bodies, name, &mut found);
    found
}

fn taken(start: &Value) -> bool {
    agentrun_internal_api::validate::validate("NodeStart", start)
        .unwrap()
        .is_ok()
}

#[test]
fn a_start_whose_parts_contradict_each_other_is_refused() {
    let registered = recorded("registered").remove(0);
    let warm = recorded("warm").remove(0);
    let source = recorded("source")
        .into_iter()
        .find(|part| {
            let schema = "AuthorizedArtifactDescriptor";
            let checked = agentrun_internal_api::validate::validate(schema, part);
            checked.unwrap().is_ok()
        })
        .unwrap();
    let starts: BTreeMap<&str, Value> = KINDS
        .into_iter()
        .map(|kind| {
            let mut start = json!({ "kind": kind });
            if kind.ends_with("registered") {
                start["registered"] = registered.clone();
            } else {
                start["template_ref"] = json!("base");
            }
            if kind.contains("snapshot") || kind == "restore_startup_registered" {
                start["source"] = source.clone();
            }
            (kind, start)
        })
        .collect();
    let with = |kind: &str, name: &str, part: &Value| {
        let mut start = starts[kind].clone();
        start[name] = part.clone();
        start
    };
    let without = |kind: &str, name: &str| {
        let mut start = starts[kind].clone();
        start.as_object_mut().unwrap().remove(name).unwrap();
        start
    };
    for (kind, start) in &starts {
        assert!(taken(start), "{kind}");
        let snapshot = kind.contains("snapshot");
        assert_eq!(taken(&with(kind, "warm", &warm)), !snapshot, "{kind}, warm");
        assert!(taken(&with(kind, "mounts", &json!([]))), "{kind}, mounts");
        // Only a restore that names its checkpoint takes one, and it takes no less.
        let names_one = start.get("source").is_some();
        assert_eq!(taken(&with(kind, "source", &source)), names_one, "{kind}");
        if names_one {
            assert!(!taken(&without(kind, "source")), "{kind}");
        }
        // A template is named once, and as its kind names it.
        let (own, other, part) = if kind.ends_with("registered") {
            ("registered", "template_ref", json!("base"))
        } else {
            ("template_ref", "registered", registered.clone())
        };
        assert!(!taken(&without(kind, own)), "{kind}, no {own}");
        assert!(!taken(&with(kind, other, &part)), "{kind}, {other}");
        assert!(!taken(&without(kind, "kind")), "{kind}, no kind");
        assert!(!taken(&with(kind, "kind", &json!("resume"))), "{kind}");
    }
}

/// Two replicas of two versions that send one create must send the same bytes: the node knows the
/// operation again by their digest. A digest that changes here is a create that a rolling update
/// runs into a conflict.
#[test]
fn the_bytes_of_a_workload_are_one_whatever_order_its_maps_have() {
    let labels = [("team", "a"), ("app", "web"), ("zone", "z1")];
    let env = [("PATH", "/bin"), ("HOME", "/root")];
    let of = |reversed: bool| {
        let mut body = recorded("workload").remove(0);
        body["effective_lifecycle"] = json!({"ttl_secs": 3_600});
        body["budget_ms"] = json!(30_000);
        let mut workload: NodeWorkload = serde_json::from_value(body).unwrap();
        let map = |pairs: &[(&str, &str)]| {
            let mut pairs = pairs.to_vec();
            if reversed {
                pairs.reverse();
            }
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect()
        };
        workload.labels = map(&labels);
        workload.env = Some(map(&env));
        workload
    };
    let bytes = |workload: &NodeWorkload| canon(&serde_json::to_value(workload).unwrap()).unwrap();
    let one = of(false);
    // Each map of the process has an order of its own.
    for again in 0..16 {
        assert_eq!(bytes(&of(again % 2 == 0)), bytes(&one));
    }
    let read: NodeWorkload = serde_json::from_slice(&bytes(&one)).unwrap();
    assert_eq!(read, one);
    let digest = |workload: &NodeWorkload| ContentDigest::of_bytes(&bytes(workload)).to_string();
    assert_eq!(
        digest(&one),
        "sha256:a22bb17b695ffcd0a526efc7ec0a0896abaa9d3770c44312a4f2dcd4d4ff9f5a"
    );
    // One that has none of a later member has the digest that it had before there was one.
    let mut body = serde_json::to_value(&one).unwrap();
    let members = body.as_object_mut().unwrap();
    assert!(members.remove("idle_reclaim").is_some());
    assert_eq!(
        digest(&serde_json::from_value(body.clone()).unwrap()),
        "sha256:fd5ee018644bacab4b368e91cf60b37680b1e6f6d05f4378085b074f3757714a"
    );
    let start = body["start"].as_object_mut().unwrap();
    assert!(start.remove("disk_versions").is_some());
    assert_eq!(
        digest(&serde_json::from_value(body).unwrap()),
        "sha256:0563feca620b54c82a7f68efe8901661460f817f9cda015cd357970f9b3e458f"
    );
}

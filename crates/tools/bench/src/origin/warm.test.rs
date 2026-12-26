use agentrun_identity::SemanticDigest;

use super::*;
use crate::origin::report::CheckpointReport;
use crate::origin::steps::{Level, push_templates};

fn checkpoint(n: u32) -> Checkpoint {
    let tenant = "accept01";
    let sealed = serde_json::from_value(json!({
        "artifact_id": format!("art1-{n:08}"),
        "tenant_id": tenant,
        "compatibility_fingerprint": "fp",
        "cpu_template": "t2",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "boot_fingerprint": SemanticDigest::of_bytes(b"boot").to_string(),
        "origin": {"node_id": "producer", "instance_uid": Uuid::now_v7()},
        "operation_id": Uuid::now_v7(),
    }))
    .unwrap();
    let published = serde_json::from_value(json!({
        "artifact_id": format!("art1-{n:08}"),
        "operation_id": Uuid::now_v7(),
        "manifest_digest": SemanticDigest::of_bytes(&n.to_be_bytes()).to_string(),
        "fence": 1,
        "phase": "published",
        "vcpus": 2,
        "mem_mib": 2048,
        "disk_mib": 4096,
        "durable_location": format!("s3://bucket/{n}"),
        "manifest": null,
        "memory_chain": null,
        "rootfs_chain": null,
        "failure": null,
        "object_digests": [],
        "object_count": 0,
    }))
    .unwrap();
    Checkpoint {
        source: format!("source-{n}"),
        tenant: tenant.to_owned(),
        sealed,
        published,
        report: CheckpointReport::default(),
        fill_digest: Some(format!("{n:064x}")),
    }
}

fn args(extra: &[&str]) -> OriginArgs {
    use clap::Parser as _;
    let mut argv = vec![
        "agentrun-bench-origin-restore",
        "--producer",
        "http://127.0.0.1:2666",
        "--consumer",
        "http://127.0.0.1:3666",
        "--consumer-node-id",
        "node-b",
    ];
    argv.extend_from_slice(extra);
    OriginArgs::try_parse_from(argv).unwrap()
}

#[test]
fn a_checkpoint_s_stock_is_keyed_by_the_checkpoint() {
    assert_eq!(key_of(&checkpoint(7)), "restore:art1-00000007");
    assert_ne!(key_of(&checkpoint(7)), key_of(&checkpoint(8)));
    assert!(
        key_of(&checkpoint(7)).len() <= 240,
        "a warm key is at most 240 bytes"
    );
}

#[test]
fn a_stock_as_wide_as_the_burst_holds_a_guest_for_every_take_of_each_checkpoint() {
    for (checkpoints, width, stock) in [(1, 16, 16), (3, 16, 16), (16, 16, 16), (5, 16, 40)] {
        let mut held = vec![0usize; checkpoints];
        for n in 0..stock {
            held[index_of(n, checkpoints)] += 1;
        }
        let mut asked = vec![0usize; checkpoints];
        for n in 0..width {
            asked[index_of(n, checkpoints)] += 1;
        }
        for (key, (held, asked)) in held.iter().zip(&asked).enumerate() {
            assert!(
                held >= asked,
                "checkpoint {key}: {held} stocked for {asked} takes"
            );
        }
    }
}

#[test]
fn a_take_names_the_consumer_s_incarnation_and_the_checkpoint_s_key() {
    let args = args(&["--vcpus", "2", "--mem-mib", "4096"]);
    let instance = Uuid::now_v7();
    let one = checkpoint(3);
    let body: Value =
        serde_json::from_slice(&take_body(&args, "node-b", instance, &one).unwrap()).unwrap();
    assert_eq!(body["key"], key_of(&one));
    assert_eq!(body["tenant_id"], "accept01");
    assert_eq!(body["expected_instance"]["node_id"], "node-b");
    assert_eq!(body["expected_instance"]["instance_uid"], json!(instance));
    assert_eq!(
        body["resources"],
        json!({"vcpus": 2, "mem_mib": 4096, "disk_mib": 4096})
    );
    assert_eq!(body["budget_ms"], 300_000);
    assert_ne!(body["request_id"], body["operation_id"]);
    serde_json::from_value::<internal::NodeTakeRequest>(body).unwrap();
}

#[test]
fn a_stocked_guest_is_a_create_of_its_pushed_checkpoint_under_its_key() {
    let args = args(&["--predistribute", "full", "--flat-memory"]);
    let checkpoints: Vec<Checkpoint> = (0..9).map(checkpoint).collect();
    let templates = push_templates(&args, &checkpoints, &Level::burst(&args)).unwrap();
    let instance = Uuid::now_v7();
    let body = build_body(&args, "node-b", instance, &templates[1], &checkpoints[8]).unwrap();
    let start = &body["workload"]["start"];
    assert_eq!(start["kind"], "restore_startup_registered");
    assert_eq!(start["warm"], json!({"key": key_of(&checkpoints[8])}));
    assert_eq!(start["registered"], templates[1]);
    assert_eq!(start["source"]["ready"]["artifact_id"], "art1-00000008");
    assert_eq!(body["expected_instance"]["node_id"], "node-b");
    assert_eq!(body["resources"]["disk_mib"], 4096);
    serde_json::from_value::<internal::NodeCreateRequest>(body).unwrap();
}

#[test]
fn a_warm_burst_s_takes_go_to_the_take_route_and_name_no_sandbox() {
    let args = args(&[]);
    let checkpoints: Vec<Checkpoint> = (0..2).map(checkpoint).collect();
    let sends = takes(&args, Uuid::now_v7(), &checkpoints, 5).unwrap();
    assert_eq!(sends.len(), 5);
    assert!(
        sends
            .iter()
            .all(|send| send.path == TAKE && send.sandbox.is_none())
    );
    assert_eq!(
        sends.iter().map(|send| send.checkpoint).collect::<Vec<_>>(),
        [0, 1, 0, 1, 0]
    );
    let first: Value = serde_json::from_slice(&sends[0].body).unwrap();
    let second: Value = serde_json::from_slice(&sends[2].body).unwrap();
    assert_eq!(first["key"], second["key"]);
    assert_ne!(
        first["operation_id"], second["operation_id"],
        "each take is its own operation"
    );
    assert!(takes(&args, Uuid::now_v7(), &[], 5).is_err());
}

#[test]
fn the_stock_is_counted_by_key_and_listed_where_no_offer_holds_it() {
    let built = [
        Stocked {
            sandbox: "a".to_owned(),
            tenant: "accept01".to_owned(),
            key: "restore:1".to_owned(),
        },
        Stocked {
            sandbox: "b".to_owned(),
            tenant: "accept01".to_owned(),
            key: "restore:1".to_owned(),
        },
        Stocked {
            sandbox: "c".to_owned(),
            tenant: "accept01".to_owned(),
            key: "restore:2".to_owned(),
        },
    ];
    let counts = built_by_key(&built);
    assert_eq!(counts.len(), 2);
    assert_eq!(counts[&("accept01".to_owned(), "restore:1".to_owned())], 2);
    let listing = json!({"sandboxes": [
        {"sandbox_id": "a", "ready_age_secs": 3, "held_for_offer": false},
        {"sandbox_id": "b", "ready_age_secs": 3, "held_for_offer": true},
        {"sandbox_id": "c", "ready_age_secs": 0, "held_for_offer": false},
    ], "truncated": false});
    assert_eq!(listed_ready(&listing), 2);
    assert_eq!(listed_ready(&json!({})), 0);
}

#[test]
fn a_stocked_guest_left_ends_unless_an_offer_or_a_step_holds_it() {
    for outcome in ["killed", "taken", "not_found"] {
        assert!(
            stock_ended(&json!({"outcome": outcome, "sandbox": null})),
            "{outcome}"
        );
    }
    for outcome in ["held_for_offer", "busy"] {
        assert!(
            !stock_ended(&json!({"outcome": outcome, "sandbox": null})),
            "{outcome}"
        );
    }
}

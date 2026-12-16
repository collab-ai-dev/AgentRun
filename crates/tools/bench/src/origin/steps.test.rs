use super::*;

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
    }))
    .unwrap();
    Checkpoint {
        source: format!("source-{n}"),
        tenant: tenant.to_owned(),
        sealed,
        published,
        report: CheckpointReport::default(),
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
    ];
    argv.extend_from_slice(extra);
    OriginArgs::try_parse_from(argv).unwrap()
}

#[test]
fn a_fill_is_written_in_bytes_and_read_back_whole() {
    let commands = fill_commands(128, 2);
    assert_eq!(
        commands[0][2],
        format!("head -c 134217728 /dev/urandom > {MEMORY_FILL}")
    );
    assert_eq!(
        commands[1][2],
        format!("head -c 2097152 /dev/urandom > {DISK_FILL} && sync")
    );
    assert!(fill_commands(0, 0).is_empty());
    assert_eq!(
        read_back_command(false)[2],
        format!("cat {MEMORY_FILL} > /dev/null")
    );
    assert!(read_back_command(true)[2].contains(DISK_FILL));
}

#[test]
fn a_push_holds_at_most_eight_startups_a_template_each_a_fresh_artifact() {
    let checkpoints: Vec<Checkpoint> = (0..17).map(checkpoint).collect();
    let body = push_body(
        &args(&["--predistribute", "full", "--flat-memory"]),
        &checkpoints,
    )
    .unwrap();
    let templates = body["templates"].as_array().unwrap();
    assert_eq!(templates.len(), 3);
    assert_eq!(templates[0]["startups"].as_array().unwrap().len(), 8);
    assert_eq!(templates[2]["startups"].as_array().unwrap().len(), 1);
    assert_ne!(templates[0]["artifact_id"], templates[1]["artifact_id"]);
    assert_eq!(templates[0]["level"], "full");
    assert_eq!(templates[0]["flat_memory"], true);
    assert_eq!(body["fence"], 1);
}

#[test]
fn a_burst_restores_its_checkpoints_in_turn_with_a_valid_body() {
    let checkpoints: Vec<Checkpoint> = (0..3).map(checkpoint).collect();
    let instance = Uuid::now_v7();
    let planned = plan(&args(&["--remote-memory"]), &checkpoints, instance, 7).unwrap();
    assert_eq!(planned.len(), 7);
    let sources: Vec<String> = planned
        .iter()
        .map(|one| {
            let body: Value = serde_json::from_slice(&one.body).unwrap();
            assert_eq!(body["instance_uid"], json!(instance));
            assert_eq!(body["remote_memory"], json!(["device"]));
            assert_eq!(body["source"]["kind"], "ready");
            body["source"]["ready"]["artifact_id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(sources[0], sources[3]);
    assert_ne!(sources[0], sources[1]);
    let sandboxes: std::collections::BTreeSet<&str> =
        planned.iter().map(|one| one.sandbox.as_str()).collect();
    assert_eq!(sandboxes.len(), 7, "each restore is a sandbox of its own");
    assert!(burst_tag(instance).is_ok());
}

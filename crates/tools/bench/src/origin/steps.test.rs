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
    ];
    argv.extend_from_slice(extra);
    OriginArgs::try_parse_from(argv).unwrap()
}

#[test]
fn a_fill_is_written_in_bytes_and_read_back_whole() {
    let commands = fill_commands(128, 2);
    assert!(
        commands[0][2].ends_with(&format!("head -c 134217728 /dev/urandom > {MEMORY_FILL}")),
        "{}",
        commands[0][2]
    );
    assert!(
        commands[0][2].contains("mount -o remount,size=192m /dev/shm"),
        "a fill grows a /dev/shm too small for it: {}",
        commands[0][2]
    );
    assert_eq!(
        commands[1][2],
        format!("head -c 2097152 /dev/urandom > {DISK_FILL} && sync")
    );
    assert!(fill_commands(0, 0).is_empty());
    assert_eq!(fill_commands(0, 2).len(), 1);
    assert_eq!(
        read_back_command(false)[2],
        format!("dd if={MEMORY_FILL} of=/dev/null bs=1M")
    );
    assert_eq!(
        read_back_command(true)[2],
        format!(
            "dd if={MEMORY_FILL} of=/dev/null bs=1M && dd if={DISK_FILL} of=/dev/null bs=1M iflag=direct"
        )
    );
}

#[test]
fn a_fill_s_digest_is_read_from_sha256sum() {
    assert_eq!(digest_command(false)[2], format!("sha256sum {MEMORY_FILL}"));
    let digest = "AB".repeat(32);
    let text = format!("{digest}  {MEMORY_FILL}\nnot a digest  {DISK_FILL}\n");
    assert_eq!(parse_digests(&text), vec!["ab".repeat(32)]);
    assert!(parse_digests("sha256sum: no such file\n").is_empty());
}

#[test]
fn a_restored_guest_must_hold_its_checkpoint_s_digest() {
    let restored = vec![
        ("a".to_owned(), Some("1".repeat(64))),
        ("b".to_owned(), Some("2".repeat(64))),
        ("c".to_owned(), None),
        ("d".to_owned(), Some("4".repeat(64))),
    ];
    let answers = vec![
        Ok("1".repeat(64)),
        Ok("3".repeat(64)),
        Ok("anything".to_owned()),
        Err("the exec failed".to_owned()),
    ];
    let mismatches = digest_mismatches(&restored, &answers);
    assert_eq!(mismatches.len(), 2, "{mismatches:?}");
    assert!(mismatches[0].starts_with("b holds 333"));
    assert_eq!(mismatches[1], "d: the exec failed");
}

#[test]
fn a_push_holds_at_most_eight_startups_a_template_each_a_fresh_artifact() {
    let checkpoints: Vec<Checkpoint> = (0..17).map(checkpoint).collect();
    let args = args(&["--predistribute", "full", "--flat-memory"]);
    let templates = push_templates(&args, &checkpoints, &Level::burst(&args)).unwrap();
    let body = push_body(&args, &templates, push_revision(args.push_fence, 3)).unwrap();
    let templates = body["templates"].as_array().unwrap();
    assert_eq!(templates.len(), 3);
    assert_eq!(templates[0]["startups"].as_array().unwrap().len(), 8);
    assert_eq!(templates[2]["startups"].as_array().unwrap().len(), 1);
    assert_ne!(templates[0]["artifact_id"], templates[1]["artifact_id"]);
    assert_eq!(templates[0]["level"], "full");
    assert_eq!(templates[0]["flat_memory"], true);
    assert_eq!(templates[0]["backend"], "firecracker");
    assert_eq!(body["fence"], 1);
    assert_eq!(body["revision"], 1_000_003);
}

#[test]
fn each_push_of_a_run_has_a_higher_revision_than_the_last_and_than_an_earlier_fence_s() {
    assert!(push_revision(1, 2) > push_revision(1, 1));
    assert!(push_revision(2, 1) > push_revision(1, 999_999));
}

#[test]
fn the_placed_level_flat_is_full_with_both_flat_forms() {
    let flat = Level::placed(&args(&[]));
    assert_eq!(
        flat,
        Level {
            level: "full".to_owned(),
            flat_disk: true,
            flat_memory: true,
        }
    );
    let hot = Level::placed(&args(&["--placed-base", "hot"]));
    assert_eq!((hot.level.as_str(), hot.flat_disk), ("hot", false));
    let burst = Level::burst(&args(&["--predistribute", "hot"]));
    assert_eq!((burst.level.as_str(), burst.flat_memory), ("hot", false));
}

#[test]
fn a_cloud_hypervisor_run_names_its_backend_in_its_push_and_its_restores() {
    let checkpoints: Vec<Checkpoint> = (0..2).map(checkpoint).collect();
    let args = args(&["--vmm-backend", "cloud-hypervisor", "--rootfs", "any"]);
    let templates = push_templates(&args, &checkpoints, &Level::burst(&args)).unwrap();
    assert_eq!(templates[0]["backend"], "cloud-hv");
    let planned = plan(&args, &checkpoints, Uuid::now_v7(), 2).unwrap();
    let body: Value = serde_json::from_slice(&planned[0].body).unwrap();
    assert_eq!(body["restore_spec"]["backend"], "cloud-hv");
    assert_eq!(body["rootfs"], json!(["served", "assembled"]));
    let served = plan(&args_served(), &checkpoints, Uuid::now_v7(), 1).unwrap();
    let body: Value = serde_json::from_slice(&served[0].body).unwrap();
    assert_eq!(body["rootfs"], json!(["served"]));
}

fn args_served() -> OriginArgs {
    args(&["--rootfs", "served"])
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
    let indexes: Vec<usize> = planned.iter().map(|one| one.checkpoint).collect();
    assert_eq!(indexes, [0, 1, 2, 0, 1, 2, 0]);
    let sandboxes: std::collections::BTreeSet<&str> =
        planned.iter().map(|one| one.sandbox.as_str()).collect();
    assert_eq!(sandboxes.len(), 7, "each restore is a sandbox of its own");
    assert!(burst_tag(instance).is_ok());
    assert!(
        plan(&args(&[]), &[], instance, 1).is_err(),
        "a burst of no checkpoint is refused"
    );
}

#[test]
fn a_restore_is_followed_into_its_guest_by_the_first_command_it_answers() {
    assert_eq!(usable_command(), ["true"]);
}

#[test]
fn a_take_counts_only_where_it_took_a_guest() {
    let taken = json!({
        "outcome": "taken",
        "sandbox": {"sandbox_id": "ar1-accept01-0000000000000000000000001-abcdefgh"},
        "error": null,
    });
    assert_eq!(
        judge_take(&taken).unwrap(),
        "ar1-accept01-0000000000000000000000001-abcdefgh"
    );
    assert_eq!(
        judge_take(&json!({"outcome": "no_warm", "sandbox": null, "error": null})).unwrap_err(),
        "no_warm"
    );
    let held = judge_take(&json!({
        "outcome": "no_warm",
        "sandbox": null,
        "error": {"code": "stock_held", "message": "a probe holds it", "retryable": true},
    }))
    .unwrap_err();
    assert!(held.starts_with("no_warm (stock_held): "), "{held}");
    assert!(stock_held(&held), "a probe's hold is asked again at once");
    assert!(!stock_held("no_warm"));
    assert!(
        judge_take(&json!({"outcome": "taken", "sandbox": null, "error": null}))
            .unwrap_err()
            .contains("names no sandbox")
    );
    assert!(judge_take(&Value::Null).is_err());
}

#[test]
fn a_restore_is_sent_to_its_sandbox_s_route_and_names_it() {
    let checkpoints: Vec<Checkpoint> = (0..2).map(checkpoint).collect();
    let planned = plan(&args(&[]), &checkpoints, Uuid::now_v7(), 3).unwrap();
    let send = Request::restore(&planned[2]);
    assert_eq!(
        send.path,
        format!("/internal/v1/sandboxes/{}:restore", planned[2].sandbox)
    );
    assert_eq!(send.sandbox.as_deref(), Some(planned[2].sandbox.as_str()));
    assert_eq!((send.checkpoint, send.tenant.as_str()), (0, "accept01"));
    assert_eq!(send.body, planned[2].body);
}

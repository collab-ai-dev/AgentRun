use agentrun_identity::{SchedulerInstanceId, SemanticDigest};

use super::*;
use crate::origin::report::CheckpointReport;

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
        fill_digest: None,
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

fn target() -> Target {
    Target {
        node_id: "node-b".to_owned(),
        instance: Uuid::now_v7(),
        domain: "origin-cell".to_owned(),
        scheduler: SchedulerInstanceId::new_v7().to_string(),
    }
}

#[test]
fn a_placed_create_asks_whole_resources_sorted_by_name() {
    let entries = resource_entries(2, 2048, 4096);
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["disk", "memory", "sandbox", "vcpu"]);
    let quantities: Vec<u64> = entries.iter().map(|entry| entry.quantity).collect();
    assert_eq!(quantities, [4096 << 20, 2048 << 20, 1, 2_000]);
}

#[test]
fn a_placed_create_restores_its_pushed_checkpoint_by_its_registration() {
    let args = args(&[
        "--remote-memory",
        "--rootfs",
        "any",
        "--template-start",
        r#"{"argv": ["/bin/app"], "env": {}, "readiness": {"probe": {"kind": "tcp", "port": 9900}, "period_ms": 100, "timeout_secs": 60}}"#,
    ]);
    let checkpoints: Vec<Checkpoint> = (0..9).map(checkpoint).collect();
    let templates =
        crate::origin::steps::push_templates(&args, &checkpoints, &Level::placed(&args)).unwrap();
    let target = target();
    let operation = OperationId::new_create();
    let create = try_create(&args, &target, &templates[1], &checkpoints[8], operation).unwrap();
    assert_eq!(create.operation_id, operation.to_string());
    assert_eq!(
        (create.node_id.as_str(), create.domain_id.as_str()),
        ("node-b", "origin-cell")
    );
    assert_eq!(create.instance_uid, target.instance.to_string());
    assert_eq!(create.scheduler_instance_id, target.scheduler);
    assert_eq!(create.version, Some(agentrun_placement_wire::PLACEMENT));
    let workload: Value = serde_json::from_slice(&create.workload).unwrap();
    assert_eq!(workload["start"]["kind"], "restore_startup_registered");
    assert_eq!(workload["start"]["registered"], templates[1]);
    assert_eq!(workload["start"]["registered"]["level"], "full");
    assert_eq!(workload["start"]["registered"]["flat_disk"], true);
    assert_eq!(
        workload["start"]["source"]["ready"]["artifact_id"],
        "art1-00000008"
    );
    assert_eq!(workload["start"]["application"]["argv"][0], "/bin/app");
    assert_eq!(workload["rootfs"], json!(["served", "assembled"]));
    assert_eq!(workload["remote_memory"], json!(["device"]));
    assert_eq!(workload["tenant_id"], "accept01");
    // Canonical: the bytes are the sorted map, written without insignificant whitespace.
    assert_eq!(create.workload, serde_json::to_vec(&workload).unwrap());
    assert!(
        !String::from_utf8(create.workload.clone())
            .unwrap()
            .contains(": ")
    );
}

#[test]
fn a_business_service_answers_its_own_template_s_id_or_the_create_failed() {
    assert_eq!(judge("3\n", "3"), Answered::Usable);
    assert_eq!(judge("4\n", "3"), Answered::WrongTemplate("4".to_owned()));
    let probe = usable_probe(8080, 9900);
    assert!(probe[2].contains("http://127.0.0.1:8080/v1/ping"));
    assert!(probe[2].ends_with("wget -q -O - -T 2 http://127.0.0.1:9900/"));
}

#[test]
fn a_reply_is_classed_by_its_outcome_and_code() {
    let reply = |outcome| wire::CreateReply {
        operation_id: "op".to_owned(),
        outcome: Some(outcome),
    };
    assert_eq!(
        class_of(&reply(wire::create_reply::Outcome::Ready(
            wire::CreateAccepted::default()
        ))),
        "ready"
    );
    let failed = wire::CreateFailed {
        code: wire::NodeErrorCode::CapacityUnavailable as i32,
        ..wire::CreateFailed::default()
    };
    assert_eq!(
        class_of(&reply(wire::create_reply::Outcome::Failed(failed))),
        "failed NODE_ERROR_CODE_CAPACITY_UNAVAILABLE"
    );
    assert_eq!(class_of(&wire::CreateReply::default()), "no outcome");
}

#[test]
fn the_placed_report_counts_each_failure_by_its_class() {
    let ones = [
        One {
            answered: Some(Duration::from_millis(5)),
            settled: Some(Duration::from_millis(50)),
            usable: Some(Duration::from_millis(500)),
            ..One::default()
        },
        One {
            answered: Some(Duration::from_millis(6)),
            failure: Some((
                "failed NODE_ERROR_CODE_CAPACITY_UNAVAILABLE".to_owned(),
                "x".to_owned(),
            )),
            ..One::default()
        },
        One {
            answered: Some(Duration::from_millis(7)),
            settled: Some(Duration::from_millis(70)),
            wrong_template: true,
            failure: Some(("wrong_template".to_owned(), "y".to_owned())),
            ..One::default()
        },
    ];
    let report = summarize(3, &ones);
    assert_eq!(report.sent, 3);
    assert_eq!(report.answered.as_ref().unwrap().count, 3);
    assert_eq!(report.settled.as_ref().unwrap().count, 2);
    assert_eq!(report.usable.as_ref().unwrap().max_us, 500_000);
    assert_eq!((report.failed, report.wrong_template), (2, 1));
    assert_eq!(report.failed_by_class["wrong_template"], 1);
    assert_eq!(report.failures.len(), 2);
}

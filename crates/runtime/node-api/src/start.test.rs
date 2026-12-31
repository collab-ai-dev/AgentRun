#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{InstanceId, NodeTag, TenantId, Uuid};
use serde_json::{Value, json};

use super::*;

fn tenant() -> TenantId {
    TenantId::from_value(77).unwrap()
}

fn workload(edit: impl FnOnce(&mut Value)) -> internal::NodeWorkload {
    let mut value = json!({
        "tenant_id": tenant().as_str(),
        "start": {"kind": "boot_configured", "template_ref": "t0a1b2c3/base:1", "vcpus_max": 4},
        "budget_ms": 5_000,
        "effective_lifecycle": {"ttl_secs": 60, "on_expiry": "pause", "expiry_pause_kind": "memory", "idle_timeout_secs": 30},
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}
        },
        "labels": {"a": "b"},
        "class": "best_effort",
        "limits": {"disk": null, "egress": null},
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "archive_target": "none"
    });
    edit(&mut value);
    serde_json::from_value(value).unwrap()
}

fn attempt() -> Attempt {
    Attempt {
        sandbox: SandboxId::standalone_create(tenant(), NodeTag::from_value(1).unwrap()),
        placement_operation_id: None,
        target_instance: Some(InstanceId::from_uuid(Uuid::now_v7())),
        not_after_ms: None,
        digest: SemanticDigest::of_bytes(b"x"),
    }
}

fn resources() -> internal::ResourceRequest {
    internal::ResourceRequest {
        vcpus: 2,
        mem_mib: 1_024,
        disk_mib: 2_048,
        scratch_mib: None,
    }
}

const MAX: Duration = Duration::from_secs(60);

/// The engine's create of a workload on a node with no native network.
fn workload_create(
    workload: &internal::NodeWorkload,
    resources: Option<&internal::ResourceRequest>,
    attempt: Attempt,
    max_budget: Duration,
) -> Result<CreateRequest> {
    workload_start(workload, resources, attempt, max_budget, false).map(|start| start.create)
}

#[test]
fn a_start_binds_its_network_and_names_its_registered_snapshot() {
    let native =
        workload_start(&workload(|_| {}), Some(&resources()), attempt(), MAX, true).unwrap();
    assert!(native.options.network.is_some());
    assert!(native.registered.is_none());
    let descriptor = json!({
        "kind": "ready",
        "ready": {
            "artifact_id": "art1-t0a1b2c3-0123456789abcdef0123456789abcdef",
            "kind": "snapshot",
            "manifest_digest": format!("sha256:{}", "a".repeat(64)),
            "tenant_id": tenant().as_str(),
            "compatibility_fingerprint": "f",
            "cpu_template": "t2",
            "restore_format": {"family": "firecracker", "revision": 1},
            "agent_wire": "1.0",
            "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
            "ready_revision": 1,
            "object_url": "origin://o/roots/sha256:00.01",
            "object_access_expires_at": 0,
        },
    });
    let restore = workload(|w| {
        w["start"] = json!({
            "kind": "restore_snapshot_registered",
            "registered": {
                "artifact_id": "art1-t0a1b2c3-fedcba9876543210fedcba9876543210",
                "manifest_digest": format!("sha256:{}", "c".repeat(64)),
                "origin": "o",
                "backend": "firecracker",
                "startups": [],
                "level": "head",
                "flat_disk": false,
                "flat_memory": false,
            },
            "source": descriptor,
        });
    });
    let start = workload_start(&restore, Some(&resources()), attempt(), MAX, true).unwrap();
    // The start names the template the snapshot was captured from: a node that lacks the
    // snapshot pulls it first.
    let Some(Registered::Snapshot(_, Some(template))) = &start.registered else {
        panic!("a registered snapshot restore names its template");
    };
    assert_eq!(
        template.artifact_id,
        "art1-t0a1b2c3-fedcba9876543210fedcba9876543210"
    );
    assert!(matches!(
        start.create.source,
        StartSource::Checkpoint { .. }
    ));
    assert!(start.options.network.is_some());
    assert!(start.options.start.is_none());

    let registered = serde_json::to_value(&restore).unwrap()["start"]["registered"].clone();
    // A registered template's startup checkpoint restores as a published checkpoint, with the
    // version's start beside it.
    let application = json!({
        "argv": ["/app"],
        "env": {"A": "1"},
        "readiness": {"probe": {"kind": "tcp", "port": 8080}, "period_ms": 100, "timeout_secs": 30},
        "hooks": {"after_restore": {
            "action": {"kind": "exec", "argv": ["/hook"]},
            "mode": "sync",
            "on_failure": "ignore",
            "timeout_ms": 1_000
        }}
    });
    let startup = workload(|w| {
        w["start"] = json!({
            "kind": "restore_startup_registered",
            "registered": registered.clone(),
            "source": descriptor.clone(),
            "application": application.clone(),
        });
    });
    let startup = serde_json::to_value(&startup).unwrap();
    let startup: internal::NodeWorkload = serde_json::from_value(startup).unwrap();
    let start = workload_start(&startup, Some(&resources()), attempt(), MAX, true).unwrap();
    assert!(matches!(
        start.registered,
        Some(Registered::Snapshot(_, Some(_)))
    ));
    assert!(matches!(
        start.create.source,
        StartSource::Checkpoint { .. }
    ));
    assert_eq!(
        start.options.start.as_ref().unwrap()["argv"],
        json!(["/app"])
    );
    // The same restore with a warm specification builds stock, restored from the checkpoint.
    let mut warm = serde_json::to_value(&startup).unwrap();
    warm["start"]["warm"] = json!({"key": "k"});
    let warm: internal::NodeWorkload = serde_json::from_value(warm).unwrap();
    let built = workload_start(&warm, Some(&resources()), attempt(), MAX, true).unwrap();
    assert_eq!(built.warm.unwrap().key, "k");

    // A boot of a registered version carries its start to the engine.
    let boot = workload(|w| {
        w["start"] = json!({
            "kind": "boot_registered",
            "registered": registered.clone(),
            "application": application.clone(),
        });
    });
    let boot = serde_json::to_value(&boot).unwrap();
    let boot: internal::NodeWorkload = serde_json::from_value(boot).unwrap();
    let start = workload_start(&boot, Some(&resources()), attempt(), MAX, true).unwrap();
    assert!(matches!(start.registered, Some(Registered::Template(_))));
    assert_eq!(
        start.options.start.as_ref().unwrap()["hooks"]["after_restore"]["action"]["argv"],
        json!(["/hook"])
    );
}

#[test]
fn a_configured_boot_becomes_the_engine_s_create() {
    let create = workload_create(&workload(|_| {}), Some(&resources()), attempt(), MAX).unwrap();
    assert_eq!(
        create.source,
        StartSource::Template {
            reference: "t0a1b2c3/base:1".to_owned()
        }
    );
    assert_eq!(create.size, Some(Size::new(2, 1_024).unwrap()));
    assert_eq!(create.disk_mib, Some(2_048));
    assert_eq!(create.vcpus_resize, Some(VcpusResize::new(4).unwrap()));
    assert_eq!(create.class, SandboxClass::BestEffort);
    assert_eq!(create.budget, Duration::from_millis(5_000));
    assert_eq!(create.lifecycle.on_expiry, ExpiryAction::Pause);
    assert_eq!(
        create.lifecycle.expiry_pause_kind.as_deref(),
        Some("memory")
    );
    assert_eq!(create.lifecycle.idle_timeout_secs, Some(30));
    assert_eq!(create.labels.get("a").map(String::as_str), Some("b"));
}

#[test]
fn what_the_engine_does_not_run_is_unsupported_and_a_bad_field_invalid() {
    let unsupported = |edit: fn(&mut Value)| {
        let error =
            workload_create(&workload(edit), Some(&resources()), attempt(), MAX).unwrap_err();
        assert!(matches!(error, NodeApiError::Unsupported { .. }), "{error}");
    };
    unsupported(|w| w["network"]["required_capabilities"] = json!(["dns"]));
    let invalid = |edit: fn(&mut Value)| {
        let error =
            workload_create(&workload(edit), Some(&resources()), attempt(), MAX).unwrap_err();
        assert!(
            matches!(
                error,
                NodeApiError::Invalid { .. } | NodeApiError::Domain { .. }
            ),
            "{error}"
        );
    };
    invalid(|w| w["tenant_id"] = json!("zzzzzzzz"));
    invalid(|w| w["budget_ms"] = json!(120_000));
    // A delay needs an archive target.
    invalid(|w| w["archive_after_secs"] = json!(60));
    invalid(|w| w["env"] = json!({"1BAD": "x"}));
}

#[test]
fn a_start_carries_the_root_realizations_it_allows() {
    let roots = |rootfs: Value| {
        workload_start(
            &workload(|w| w["rootfs"] = rootfs.clone()),
            Some(&resources()),
            attempt(),
            MAX,
            true,
        )
        .unwrap()
        .options
        .roots
    };
    let both = agentrun_node::RootSet::default();
    assert_eq!(roots(json!([])), both);
    assert_eq!(roots(json!(["served", "assembled"])), both);
    let served = roots(json!(["served"]));
    assert!(served.served && !served.assembled);
    assert_eq!(served.subject(), "served");
    let assembled = roots(json!(["assembled"]));
    assert!(!assembled.served && assembled.assembled);
}

#[test]
fn a_start_that_turns_diagnostics_on_carries_its_recording() {
    let start = workload_start(
        &workload(|w| {
            w["diagnostics"] =
                json!({"enabled": true, "period_secs": 2, "top_n": 4, "include_cmdline": true});
        }),
        Some(&resources()),
        attempt(),
        MAX,
        false,
    )
    .unwrap();
    assert_eq!(
        start.options.diagnostics,
        Some(agentrun_node::DiagnosticsAsk {
            period_secs: Some(2),
            top_n: Some(4),
            watermark_percent: None,
            include_cmdline: true,
        })
    );
}

#[test]
fn a_start_carries_its_environment_guard_and_archive_timer_beside_the_create() {
    let start = workload_start(
        &workload(|w| {
            w["env"] = json!({"A": "1", "B": ""});
            w["memory_guard"] = json!({"early_kill": false});
            w["idle_reclaim"] = json!({"after_secs": 60, "max_cpu_millicores": 20});
            w["diagnostics"] = json!({"enabled": false});
            w["archive_target"] = json!("object_storage");
            w["archive_after_secs"] = json!(300);
        }),
        Some(&resources()),
        attempt(),
        MAX,
        false,
    )
    .unwrap();
    let options = start.options;
    assert_eq!(options.environment.len(), 2);
    assert_eq!(options.early_kill, Some(false));
    let idle = agentrun_domain::IdleReclaimAsk::checked(60, None, Some(20)).unwrap();
    assert_eq!(options.idle_reclaim, idle);
    assert_eq!(options.archive_target.as_deref(), Some("object_storage"));
    assert_eq!(options.archive_after_secs, Some(300));
    assert!(!options.restart_application);
}

#[test]
fn a_restore_names_the_descriptor_s_artifact_and_keeps_its_saved_size() {
    let artifact = "art1-t0a1b2c3-0123456789abcdef0123456789abcdef";
    let descriptor: internal::AuthorizedArtifactDescriptor = serde_json::from_value(json!({
        "kind": "sealed",
        "sealed": {
            "artifact_id": artifact,
            "tenant_id": tenant().as_str(),
            "compatibility_fingerprint": "f",
            "cpu_template": "t2",
            "restore_format": {"family": "firecracker", "revision": 1},
            "agent_wire": "1.0",
            "memory_base": null,
            "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
            "origin": {"node_id": "n", "instance_uid": agentrun_identity::Uuid::now_v7()},
            "operation_id": agentrun_identity::Uuid::now_v7(),
        },
        "committed": null,
        "ready": null,
    }))
    .unwrap();
    assert_eq!(
        descriptor_artifact(&descriptor).unwrap().to_string(),
        artifact
    );
    let empty: internal::AuthorizedArtifactDescriptor = serde_json::from_value(json!({
        "kind": "sealed", "sealed": null, "committed": null, "ready": null,
    }))
    .unwrap();
    assert!(descriptor_artifact(&empty).is_err());
    let restore = workload(|w| {
        w["start"] = json!({
            "kind": "restore_snapshot_configured",
            "template_ref": "t0a1b2c3/base:1",
            "source": serde_json::to_value(&descriptor).unwrap(),
        });
    });
    let create = workload_create(&restore, Some(&resources()), attempt(), MAX).unwrap();
    assert!(matches!(create.source, StartSource::Checkpoint { .. }));
    assert_eq!(create.size, None);
    assert_eq!(create.disk_mib, None);
}

/// The engine's create of a public create on a node with no native network.
fn public_create(
    request: &public::CreateSandboxRequest,
    sandbox: SandboxId,
    digest: SemanticDigest,
    budget: Duration,
) -> Result<CreateRequest> {
    public_start(request, sandbox, digest, budget, false).map(|start| start.create)
}

#[test]
fn a_size_ask_takes_each_dimension_it_leaves_out_from_the_template() {
    let template = Some(Size::new(1, 512).unwrap());
    let ask = SizeAsk::new;
    assert_eq!(ask(None, None).over(template).unwrap(), None);
    assert_eq!(
        ask(Some(2), Some(1_024)).over(None).unwrap(),
        Some(Size::new(2, 1_024).unwrap()),
        "a size named whole needs no template"
    );
    assert_eq!(
        ask(Some(2), None).over(template).unwrap(),
        Some(Size::new(2, 512).unwrap())
    );
    assert_eq!(
        ask(None, Some(1_024)).over(template).unwrap(),
        Some(Size::new(1, 1_024).unwrap())
    );
    // One dimension of a template the node does not hold: the start refuses the template.
    assert_eq!(ask(Some(2), None).over(None).unwrap(), None);
    assert!(ask(Some(0), None).over(template).is_err());
    assert!(ask(Some(0), Some(512)).alone().is_err());
}

#[test]
fn a_public_create_names_its_size_whole_in_part_or_not_at_all() {
    let request =
        |value: Value| -> public::CreateSandboxRequest { serde_json::from_value(value).unwrap() };
    let sandbox = attempt().sandbox;
    let digest = SemanticDigest::of_bytes(b"d");
    let boot =
        request(json!({"source": {"kind": "boot", "template": "t", "vcpus": 2, "mem_mib": 512}}));
    let create = public_create(&boot, sandbox, digest, MAX).unwrap();
    assert_eq!(create.size, Some(Size::new(2, 512).unwrap()));
    assert_eq!(create.lifecycle, LifecyclePolicy::default());
    // One dimension: the other is the template's, known where the create is dispatched.
    let template = |reference: &str| (reference == "t").then(|| Size::new(1, 256).unwrap());
    let vcpus = request(json!({"source": {"kind": "boot", "template": "t", "vcpus": 2}}));
    let mut start = public_start(&vcpus, sandbox, digest, MAX, false).unwrap();
    assert_eq!(start.create.size, None, "not before the template is known");
    start.sized(template).unwrap();
    assert_eq!(start.create.size, Some(Size::new(2, 256).unwrap()));
    let memory = request(json!({"source": {"kind": "boot", "template": "t", "mem_mib": 1024}}));
    let mut start = public_start(&memory, sandbox, digest, MAX, false).unwrap();
    start.sized(template).unwrap();
    assert_eq!(start.create.size, Some(Size::new(1, 1_024).unwrap()));
    let mut whole = public_start(&boot, sandbox, digest, MAX, false).unwrap();
    whole.sized(|_| None).unwrap();
    assert_eq!(whole.create.size, Some(Size::new(2, 512).unwrap()));
    let bare = request(json!({"source": {"kind": "boot", "template": "t"}}));
    let mut bare = public_start(&bare, sandbox, digest, MAX, false).unwrap();
    bare.sized(template).unwrap();
    assert_eq!(
        bare.create.size, None,
        "the engine takes the template's whole"
    );
    let zero = request(json!({"source": {"kind": "boot", "template": "t", "vcpus": 0}}));
    let mut zero = public_start(&zero, sandbox, digest, MAX, false).unwrap();
    assert!(matches!(
        zero.sized(template),
        Err(NodeApiError::Domain { .. })
    ));
    let startup = request(
        json!({"source": {"kind": "restore", "template": "t", "from": {"kind": "startup"}}}),
    );
    // A start from the template's startup checkpoint is the engine's to resolve.
    assert_eq!(
        public_create(&startup, sandbox, digest, MAX)
            .unwrap()
            .source,
        StartSource::Startup {
            template: "t".to_owned()
        }
    );
    let limited = request(
        json!({"source": {"kind": "boot", "template": "t"}, "limits": {"egress": {"bytes_per_sec": 1}, "disk": {}}}),
    );
    let limits = public_create(&limited, sandbox, digest, MAX)
        .unwrap()
        .limits;
    let egress = limits.egress().unwrap();
    assert_eq!(egress.bytes_per_sec(), Some(1));
    assert_eq!(egress.burst_secs(), RATE_BURST_SECS);
    assert!(
        limits.disk().is_none(),
        "a rate that limits nothing is none"
    );
    let digest_one = digest_of("x", &json!({"b": 1, "a": null})).unwrap();
    let digest_two = digest_of("x", &json!({"b": 1})).unwrap();
    assert_eq!(
        digest_one, digest_two,
        "an absent member and a null one are the same request"
    );
}

#[test]
fn a_public_create_binds_its_network_and_mounts_and_tries_warm_stock_first() {
    let request =
        |value: Value| -> public::CreateSandboxRequest { serde_json::from_value(value).unwrap() };
    let sandbox = attempt().sandbox;
    let digest = SemanticDigest::of_bytes(b"d");
    let network = json!({
        "egress_mode": "native",
        "adapter_profile_version": 1,
        "inspection": "http_tls_sni",
        "policy": {"restrictions": []}
    });
    let networked =
        request(json!({"source": {"kind": "boot", "template": "t"}, "network": network}));
    let start = public_start(&networked, sandbox, digest, MAX, true).unwrap();
    assert!(start.options.network.is_some());
    assert!(start.network.is_some());
    assert!(start.take_first, "prefer is the default delivery");
    assert!(matches!(
        public_start(&networked, sandbox, digest, MAX, false),
        Err(NodeApiError::Unsupported { .. })
    ));
    let mut referenced = network.clone();
    referenced["policy"]["restrictions"] = json!([{"policy_id": "p", "version": "1"}]);
    let referenced =
        request(json!({"source": {"kind": "boot", "template": "t"}, "network": referenced}));
    assert!(public_start(&referenced, sandbox, digest, MAX, true).is_err());
    let never = request(
        json!({"source": {"kind": "boot", "template": "t"}, "delivery": {"warm": "never"}}),
    );
    assert!(
        !public_start(&never, sandbox, digest, MAX, false)
            .unwrap()
            .take_first
    );
    let resizable = request(
        json!({"source": {"kind": "boot", "template": "t", "vcpus_resize": {"max_vcpus": 4}}}),
    );
    assert!(
        !public_start(&resizable, sandbox, digest, MAX, false)
            .unwrap()
            .take_first
    );
    let mount = json!({
        "name": "data",
        "guest_path": "/data",
        "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
        "snapshot_policy": "excluded"
    });
    // A scratch disk alone names no capture policy.
    let scratch =
        request(json!({"source": {"kind": "boot", "template": "t"}, "mounts": [mount.clone()]}));
    let live =
        super::public_live_mounts(scratch.mounts.as_ref(), scratch.live_fs.as_ref()).unwrap();
    assert_eq!(live.mounts.len(), 1);
    assert!(live.live_fs.is_none());
    let policy = json!({"delivery": "nfs", "capture": "detach_on_pause"});
    let scratch_with_policy = request(json!({
        "source": {"kind": "boot", "template": "t"},
        "mounts": [mount.clone()],
        "live_fs": policy.clone(),
    }));
    assert!(matches!(
        public_start(&scratch_with_policy, sandbox, digest, MAX, false),
        Err(NodeApiError::Invalid { .. })
    ));
    // A provider's volume names one.
    let volume = json!({
        "name": "vol",
        "guest_path": "/vol",
        "source": {
            "kind": "provider", "provider": "fs", "volume": "v1", "access": "exclusive"
        },
        "snapshot_policy": "excluded"
    });
    let unpaired =
        request(json!({"source": {"kind": "boot", "template": "t"}, "mounts": [volume.clone()]}));
    assert!(matches!(
        public_start(&unpaired, sandbox, digest, MAX, false),
        Err(NodeApiError::Invalid { .. })
    ));
    let paired = request(json!({
        "source": {"kind": "boot", "template": "t"},
        "mounts": [volume],
        "live_fs": policy,
    }));
    let live = super::public_live_mounts(paired.mounts.as_ref(), paired.live_fs.as_ref()).unwrap();
    assert_eq!(live.live_fs, Some(LiveFsCapture::DetachOnPause));
}

#[test]
fn a_boot_that_names_warm_stock_builds_it() {
    let warm = workload(|w| {
        w["start"]["vcpus_max"] = Value::Null;
        w["start"]["warm"] = json!({"key": "local:t:2x1024:best_effort:l0", "frozen": true});
    });
    let start = workload_start(&warm, Some(&resources()), attempt(), MAX, false).unwrap();
    let build = start.warm.unwrap();
    assert!(build.frozen);
    assert!(!build.network_open);
    let resizable = workload(|w| w["start"]["warm"] = json!({"key": "k"}));
    assert!(matches!(
        workload_start(&resizable, Some(&resources()), attempt(), MAX, false),
        Err(NodeApiError::Invalid { .. })
    ));
    let empty = workload(|w| {
        w["start"]["vcpus_max"] = Value::Null;
        w["start"]["warm"] = json!({"key": ""});
    });
    assert!(workload_start(&empty, Some(&resources()), attempt(), MAX, false).is_err());
}

/// The workload the API places to build stock of a restore profile: a startup restore of a
/// registered template's ready checkpoint, under the profile's frozen key, open under its network.
fn stock_build_workload(edit: impl FnOnce(&mut Value)) -> internal::NodeWorkload {
    workload(|w| {
        w["start"] = json!({
            "kind": "restore_startup_registered",
            "registered": {
                "artifact_id": "art1-t0a1b2c3-fedcba9876543210fedcba9876543210",
                "manifest_digest": format!("sha256:{}", "c".repeat(64)),
                "origin": "o",
                "backend": "firecracker",
                "startups": [],
                "level": "head",
                "flat_disk": false,
                "flat_memory": false,
            },
            "source": {
                "kind": "ready",
                "ready": {
                    "artifact_id": "art1-t0a1b2c3-0123456789abcdef0123456789abcdef",
                    "kind": "snapshot",
                    "manifest_digest": format!("sha256:{}", "a".repeat(64)),
                    "tenant_id": tenant().as_str(),
                    "compatibility_fingerprint": "f",
                    "cpu_template": "t2",
                    "restore_format": {"family": "firecracker", "revision": 1},
                    "agent_wire": "1.0",
                    "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
                    "ready_revision": 1,
                    "object_url": "origin://o/roots/sha256:00.01",
                    "object_access_expires_at": 0,
                },
            },
            "warm": {
                "key": "frozen:sha256:0123",
                "frozen": true,
                "network_open": true,
            },
        });
        edit(w);
    })
}

#[test]
fn a_registered_startup_restore_with_warm_parses_as_a_stock_build() {
    let start = workload_start(
        &stock_build_workload(|_| {}),
        Some(&resources()),
        attempt(),
        MAX,
        true,
    )
    .unwrap();
    let build = start.warm.unwrap();
    assert_eq!(build.key, "frozen:sha256:0123");
    assert!(build.frozen);
    assert!(build.network_open);
    assert!(matches!(
        start.registered,
        Some(Registered::Snapshot(_, Some(_)))
    ));
    let StartSource::Checkpoint { artifact_id } = &start.create.source else {
        panic!("a startup restore of a registered template names its checkpoint");
    };
    assert_eq!(
        artifact_id.to_string(),
        "art1-t0a1b2c3-0123456789abcdef0123456789abcdef"
    );
    assert!(start.create.vcpus_resize.is_none() && start.create.mem_resize.is_none());
    // Stock is built with no request mount, and under a key of 1 to 240 bytes.
    let mounted = stock_build_workload(|w| {
        w["start"]["mounts"] = json!([{
            "name": "data",
            "guest_path": "/data",
            "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
            "snapshot_policy": "excluded"
        }]);
    });
    assert!(matches!(
        workload_start(&mounted, Some(&resources()), attempt(), MAX, true),
        Err(NodeApiError::Invalid { .. })
    ));
    let empty = stock_build_workload(|w| w["start"]["warm"]["key"] = json!(""));
    assert!(matches!(
        workload_start(&empty, Some(&resources()), attempt(), MAX, true),
        Err(NodeApiError::Invalid { .. })
    ));
}

#[test]
fn a_node_local_startup_restore_with_warm_builds_stock() {
    let local = workload(|w| {
        w["start"] = json!({
            "kind": "restore_startup_local",
            "template_ref": "t0a1b2c3/base:1",
            "warm": {"key": "restore:k"},
        });
    });
    let start = workload_start(&local, Some(&resources()), attempt(), MAX, false).unwrap();
    assert_eq!(start.warm.unwrap().key, "restore:k");
    assert!(matches!(start.create.source, StartSource::Startup { .. }));
}

#[test]
fn a_native_start_binds_its_network_in_the_catalog_under_its_effective_digest() {
    let catalog = PolicyCatalog::in_memory();
    let native = Native {
        enabled: true,
        catalog: Some(catalog.clone()),
        default: None,
    };
    let start = workload_start(
        &workload(|_| {}),
        Some(&resources()),
        attempt(),
        MAX,
        native.clone(),
    )
    .unwrap();
    let digest = start.options.network.unwrap().policy_digest;
    let bound = catalog.binding(&digest).unwrap();
    assert_eq!(bound.effective.to_string(), digest);
    assert!(!bound.inspected, "the workload names the packet profile");
    // A pin the node's catalog does not know refuses the start before anything is admitted.
    let pinned = workload(|w| {
        w["network"]["policy"]["restrictions"] = json!([{
            "reference": {"policy_id": "egress", "version": "v1"},
            "content_digest": format!("sha256:{}", "a".repeat(64)),
        }]);
    });
    let refused = workload_start(&pinned, Some(&resources()), attempt(), MAX, native.clone());
    assert!(
        matches!(
            refused,
            Err(NodeApiError::Refused {
                code: InternalCode::NetworkUnavailable,
                ..
            })
        ),
        "{refused:?}"
    );
    // A public create binds its inline document.
    let request: public::CreateSandboxRequest = serde_json::from_value(json!({
        "source": {"kind": "boot", "template": "t"},
        "network": {
            "egress_mode": "native",
            "adapter_profile_version": 1,
            "inspection": "http_tls_sni",
            "policy": {"restrictions": [], "inline": {
                "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["10.0.0.0/8"]}]},
                "deny": []
            }},
            "dns": {"servers": [{"address": "192.0.2.53"}]}
        }
    }))
    .unwrap();
    let public = public_start(&request, attempt().sandbox, attempt().digest, MAX, native).unwrap();
    let bound = catalog
        .binding(&public.options.network.unwrap().policy_digest)
        .unwrap();
    assert_eq!(bound.restrictions.len(), 1);
    assert_eq!(bound.dns.len(), 1);
}

#[test]
fn a_restore_s_network_keeps_its_policy_under_the_tenant_s_authority_of_now() {
    let pin = |id: &str| {
        json!({
            "reference": {"policy_id": id, "version": "v1"},
            "content_digest": format!("sha256:{}", "a".repeat(64)),
        })
    };
    let kept: internal::NodeEffectiveNetwork = serde_json::from_value(json!({
        "egress_mode": "native",
        "policy_digest": format!("sha256:{}", "b".repeat(64)),
        "required_capabilities": [],
        "adapter_profile_version": 1,
        "inspection": "http_tls_sni",
        "policy": {
            "mandatory_epoch": 1,
            "ceiling": pin("old"),
            "restrictions": [pin("egress")],
            "inline_digest": format!("sha256:{}", "c".repeat(64)),
        },
        "binding_revision": 7,
        "dns": {"servers": [{"address": "192.0.2.53"}]},
    }))
    .unwrap();
    let authority: internal::NodeNetworkAuthority =
        serde_json::from_value(json!({"mandatory_epoch": 3, "ceiling": pin("new")})).unwrap();
    let network = restored_network(&kept, &authority);
    assert_eq!(network.inspection, kept.inspection);
    assert_eq!(network.dns, kept.dns);
    assert_eq!(network.policy.restrictions, kept.policy.restrictions);
    assert_eq!(network.policy.inline_digest, kept.policy.inline_digest);
    assert_eq!(network.policy.mandatory_epoch, 3);
    assert_eq!(network.policy.ceiling, authority.ceiling);
    assert!(network.inline.is_none());
}

#[test]
fn a_commit_carries_the_inline_policy_its_run_was_bound_to() {
    let catalog = PolicyCatalog::in_memory();
    let document: internal::NetworkPolicyDocument = serde_json::from_value(json!({
        "allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "cidrs": ["10.0.0.0/8"], "ports": [{"first": 443, "last": 443}]},
            {"transport": "any", "domains": ["*.example.com"]}
        ]},
        "deny": [{"transport": "udp", "cidrs": ["192.0.2.0/24"]}],
        "audit": "metadata"
    }))
    .unwrap();
    let digest = agentrun_node::policies::canonical(&document)
        .unwrap()
        .digest()
        .to_string();
    let mut network = internal::NodeEffectiveNetwork::default();
    assert!(inline_content(Some(&catalog), &network).unwrap().is_none());
    network.policy.inline_digest = Some(digest.clone());
    // Not held here: the commit goes on without it.
    assert!(inline_content(Some(&catalog), &network).unwrap().is_none());
    assert!(inline_content(None, &network).unwrap().is_none());
    catalog.insert_document(&digest, &document).unwrap();
    let carried = inline_content(Some(&catalog), &network).unwrap().unwrap();
    // Another node checks it against the digest the binding names.
    PolicyCatalog::in_memory()
        .insert_document(&digest, &carried)
        .unwrap();
}

#[test]
fn a_replica_period_protects_the_run() {
    let start = workload_start(
        &workload(|w| w["replica_period_secs"] = json!(60)),
        Some(&resources()),
        attempt(),
        MAX,
        false,
    )
    .unwrap();
    assert_eq!(start.options.replica_period_secs, Some(60));
    let unprotected =
        workload_start(&workload(|_| {}), Some(&resources()), attempt(), MAX, false).unwrap();
    assert_eq!(unprotected.options.replica_period_secs, None);
}

#[test]
fn toolkit_mounts_and_an_export_path_go_to_the_engine() {
    let edited = workload(|w| {
        w["start"]["export_path"] = json!("/out");
        w["start"]["toolkit_mounts"] = json!([{
            "toolkit": "art1-t0a1b2c3-0123456789abcdef0123456789abcdef",
            "digest": format!("sha256:{}", "a".repeat(64)),
            "size_bytes": 4096,
            "path": "/opt/tools",
            "mode": "rw",
            "index": 0,
        }]);
    });
    let start = workload_start(&edited, Some(&resources()), attempt(), MAX, true).unwrap();
    let toolkits = &start.options.toolkits;
    assert_eq!(toolkits.export_path.as_deref(), Some("/out"));
    assert_eq!(toolkits.mounts.len(), 1);
    assert_eq!(toolkits.mounts[0].mode, agentrun_node::ToolkitMode::Rw);
    assert_eq!(toolkits.mounts[0].path, "/opt/tools");
}

#[test]
fn a_restore_s_specification_carries_its_toolkit_mounts_and_exports() {
    let digest = format!("sha256:{}", "ab".repeat(32));
    let mounts = vec![internal::NodeToolkitMount {
        toolkit: "tk-tools".to_owned(),
        digest: digest.clone(),
        size_bytes: 10,
        path: "/opt/tools".to_owned(),
        mode: internal::NodeToolkitMountMode::Ro,
        index: 0,
        copy: Some("0190d0b1000070008000000000000002".to_owned()),
    }];
    let exports = vec![internal::NodeExport {
        toolkit: "tk-data".to_owned(),
        name: "data".to_owned(),
        digest: digest.clone(),
        size_bytes: 11,
        index: 1,
        copy: Some("0190d0b1000070008000000000000003".to_owned()),
    }];
    let path = "/exports".to_owned();
    let start = restored_toolkits(Some(&mounts), Some(&path), Some(&exports));
    assert_eq!(start.mounts.len(), 1);
    // The mount keeps the copy the cell named: the image is fetched there where not held.
    assert_eq!(
        start.images()[0].copy.as_deref(),
        Some("0190d0b1000070008000000000000002")
    );
    assert_eq!(start.export_path.as_deref(), Some("/exports"));
    assert_eq!(start.exports.len(), 1);
    assert_eq!(
        (start.exports[0].index, start.exports[0].name.as_str()),
        (1, "data")
    );
    assert!(start.check(std::iter::empty()).is_ok());
    assert!(restored_toolkits(None, None, None).is_empty());
    // The record of the sandbox so started states the same.
    let kept = kept_toolkits(&start);
    assert_eq!(kept.mounts, Some(mounts));
    assert_eq!(kept.export_path, Some(path));
    assert_eq!(kept.exports, Some(exports));
    let none = kept_toolkits(&agentrun_node::ToolkitStart::default());
    assert!(none.mounts.is_none() && none.export_path.is_none() && none.exports.is_none());
}

/// What a record states of its live mounts is what a restore of it binds again.
#[test]
fn a_record_s_live_mounts_are_read_back_as_they_were_bound() {
    let declared: Vec<internal::NodeMountDeclaration> = serde_json::from_value(json!([
        {
            "name": "data",
            "guest_path": "/data",
            "source": {
                "kind": "provider",
                "provider": "objects",
                "volume": "vol-a",
                "subpath": "in",
                "access": "read_only",
                "secret_ref": "s3",
            },
            "snapshot_policy": "excluded",
            "cache_secs": 60,
            "cache_lookups": "positive",
        },
        {
            "name": "work",
            "guest_path": "/work",
            "source": {
                "kind": "provider",
                "provider": "objects",
                "volume": "vol-b",
                "access": "exclusive",
            },
            "snapshot_policy": "excluded",
        },
    ]))
    .unwrap();
    for capture in ["no_capture", "detach_on_pause", "remount_on_resume"] {
        let mut live_fs: internal::NodeLiveFs =
            serde_json::from_value(json!({"delivery": "nfs", "capture": capture})).unwrap();
        if live_fs.capture == internal::NodeLiveFsCapture::RemountOnResume {
            live_fs.hold_budget_ms = Some(5_000);
        }
        let bound = live_mounts(Some(&declared), Some(&live_fs)).unwrap();
        let (mounts, policy) = kept_mounts(&bound).unwrap();
        assert_eq!(live_mounts(Some(&mounts), Some(&policy)).unwrap(), bound);
        assert_eq!(policy, live_fs);
    }
    // A start that names no policy took the default one, which the record states.
    let bound = live_mounts(Some(&declared), None).unwrap();
    let (_, policy) = kept_mounts(&bound).unwrap();
    assert_eq!(policy.capture, internal::NodeLiveFsCapture::DetachOnPause);
    assert_eq!(policy.hold_budget_ms, None);
}

#[test]
fn a_public_create_that_names_no_network_takes_the_node_default() {
    let catalog = PolicyCatalog::in_memory();
    let policy = json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["203.0.113.0/24"]}]},
        "deny": []
    });
    let native = Native {
        enabled: true,
        catalog: Some(catalog.clone()),
        default: Some(std::sync::Arc::new(default_network(Some(&policy)).unwrap())),
    };
    let unnamed: public::CreateSandboxRequest =
        serde_json::from_value(json!({"source": {"kind": "boot", "template": "t"}})).unwrap();
    let mut start = public_start(
        &unnamed,
        attempt().sandbox,
        attempt().digest,
        MAX,
        native.clone(),
    )
    .unwrap();
    // Bound only once no covering profile gave one.
    assert!(start.options.network.is_none());
    start.default_unbound();
    let digest = start.options.network.clone().unwrap().policy_digest;
    let bound = catalog.binding(&digest).unwrap();
    assert!(bound.inspected, "the default inspects HTTP and TLS names");
    assert_eq!(bound.restrictions.len(), 1);
    // A create that names a network keeps its own.
    let named: public::CreateSandboxRequest = serde_json::from_value(json!({
        "source": {"kind": "boot", "template": "t"},
        "network": {
            "egress_mode": "native",
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"restrictions": []}
        }
    }))
    .unwrap();
    let mut own = public_start(&named, attempt().sandbox, attempt().digest, MAX, native).unwrap();
    let kept = own.options.network.clone();
    own.default_unbound();
    assert_eq!(own.options.network, kept);
    assert_ne!(kept.unwrap().policy_digest, digest);
    // No policy is an empty selection; a table that is no policy document is refused.
    let empty = default_network(None).unwrap();
    assert!(empty.policy.inline.is_none() && empty.policy.restrictions.is_empty());
    assert_eq!(
        empty.inspection,
        public::NetworkInspectionProfile::HttpTlsSni
    );
    assert!(default_network(Some(&json!({"rules": []}))).is_err());
    // A node with no native network has no default.
    let mut bare = crate::settings::NodeApiSettings::default();
    bare.set_default_network(Some(&policy)).unwrap();
    assert!(bare.default_network.is_none());
    let mut native_node = crate::settings::NodeApiSettings {
        native_network: true,
        ..crate::settings::NodeApiSettings::default()
    };
    native_node.set_default_network(None).unwrap();
    assert!(native_node.default_network.is_some());
}

#[test]
fn a_live_filesystem_s_hold_budget_is_kept_within_its_bound() {
    let live_fs = |budget: Option<u32>| {
        let mut live_fs = internal::NodeLiveFs::new(
            internal::NodeLiveFsDelivery::Nfs,
            internal::NodeLiveFsCapture::RemountOnResume,
        );
        live_fs.hold_budget_ms = budget;
        live_fs
    };
    let kept = super::live_mounts(None, Some(&live_fs(Some(30_000)))).unwrap();
    assert_eq!(kept.hold_budget_ms, Some(30_000));
    assert_eq!(
        super::live_mounts(None, Some(&live_fs(None)))
            .unwrap()
            .hold_budget_ms,
        None,
        "an absent budget is the node's"
    );
    let mut detached = live_fs(Some(5_000));
    detached.capture = internal::NodeLiveFsCapture::DetachOnPause;
    for refused in [live_fs(Some(0)), live_fs(Some(600_001)), detached] {
        let error = super::live_mounts(None, Some(&refused)).unwrap_err();
        assert!(error.to_string().contains("hold_budget_ms"), "{error}");
    }
}

#[test]
fn a_binding_keeps_the_network_as_its_caller_stated_it() {
    let catalog = PolicyCatalog::in_memory();
    let native = Native {
        enabled: true,
        catalog: Some(catalog),
        default: None,
    };
    // A placed start: the cell's input without its inline document, under the bound digest.
    let named = workload(|w| {
        w["network"]["dns"] = json!({"servers": [
            {"address": "192.0.2.53", "port": 53},
            {"address": "2001:db8::53", "port": 53},
        ]});
    });
    let start = workload_start(&named, Some(&resources()), attempt(), MAX, native.clone()).unwrap();
    let binding = start.options.network.unwrap();
    let stated = binding.stated.clone().unwrap().0;
    assert!(stated.get("inline").is_none(), "{stated}");
    let network: internal::NodeEffectiveNetwork = serde_json::from_value(stated).unwrap();
    assert_eq!(network.policy_digest, binding.policy_digest);
    assert_eq!(network.binding_revision, 1);
    assert_eq!(
        network.adapter_profile_version,
        named.network.adapter_profile_version
    );
    assert_eq!(network.inspection, named.network.inspection);
    assert_eq!(network.policy, named.network.policy);
    assert_eq!(network.dns, named.network.dns);
    assert_eq!(network.dns.unwrap().servers.len(), 2);

    // A standalone create: no reference, its inline document by its content's digest.
    let request: public::CreateSandboxRequest = serde_json::from_value(json!({
        "source": {"kind": "boot", "template": "t"},
        "network": {
            "egress_mode": "native",
            "adapter_profile_version": 1,
            "inspection": "http_tls_sni",
            "policy": {"restrictions": [], "inline": {
                "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["10.0.0.0/8"]}]},
                "deny": []
            }},
            "dns": {"servers": [{"address": "192.0.2.53"}]}
        }
    }))
    .unwrap();
    let public = public_start(
        &request,
        attempt().sandbox,
        attempt().digest,
        MAX,
        native.clone(),
    )
    .unwrap();
    let binding = public.options.network.unwrap();
    let network: internal::NodeEffectiveNetwork =
        serde_json::from_value(binding.stated.clone().unwrap().0).unwrap();
    assert_eq!(network.policy_digest, binding.policy_digest);
    assert_eq!(
        network.inspection,
        internal::NetworkInspectionProfile::HttpTlsSni
    );
    assert_eq!(network.dns.as_ref().unwrap().servers.len(), 1);
    let inline = network.policy.inline_digest.clone().unwrap();
    assert!(inline.starts_with("sha256:"), "{inline}");
    assert!(network.policy.restrictions.is_empty());

    // Its live update restates the network with the document it selects, and with none.
    let none: public::NetworkPolicySelection =
        serde_json::from_value(json!({"restrictions": []})).unwrap();
    let digest = format!("sha256:{}", "b".repeat(64));
    let restated: internal::NodeEffectiveNetwork = serde_json::from_value(
        super::restated(binding.stated.clone(), &none, &digest)
            .unwrap()
            .unwrap()
            .0,
    )
    .unwrap();
    assert_eq!(restated.policy_digest, digest);
    assert_eq!(restated.policy.inline_digest, None);
    assert_eq!(restated.dns, network.dns, "a live update keeps the servers");
    assert_eq!(super::restated(None, &none, &digest).unwrap(), None);
}

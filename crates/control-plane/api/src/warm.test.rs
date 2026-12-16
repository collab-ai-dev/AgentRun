use agentrun_domain::{SandboxClass, SandboxLimits, Size, WarmScope};
use agentrun_internal_api::models as internal;

use super::{frozen_of, local_key, set_warm, stock_carries, stock_held};

fn spec(key: &str) -> internal::NodeWarmSpec {
    internal::NodeWarmSpec {
        key: key.to_owned(),
        frozen: Some(false),
        network_open: Some(false),
    }
}

#[test]
fn a_bare_template_is_keyed_as_a_standalone_node_keys_its_own_stock() {
    let scope = WarmScope::of_limits(&SandboxLimits::default());
    let key = local_key(
        "base",
        Size::new(2, 1024).unwrap(),
        SandboxClass::LatencySensitive,
        scope,
    );
    assert_eq!(key, format!("local:base:2x1024:latency_sensitive:{scope}"));
    assert_eq!(frozen_of(&key), format!("{key}:frozen"));
}

#[test]
fn a_domain_key_freezes_in_its_own_form() {
    let key = agentrun_domain::WarmKey::boot(
        agentrun_identity::ArtifactId::parse("art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000001")
            .unwrap(),
        None,
        Size::new(1, 512).unwrap(),
        agentrun_domain::GuestNetworkShape::parse("native.1").unwrap(),
        SandboxClass::BestEffort,
        WarmScope::of_limits(&SandboxLimits::default()),
    );
    let frozen = frozen_of(key.as_str());
    assert!(frozen.starts_with("frozen:"), "{frozen}");
    assert_eq!(frozen, key.frozen().unwrap().as_str());
}

#[test]
fn only_a_boot_builds_stock() {
    let mut boot = internal::NodeStart::NodeBootConfigured(internal::NodeBootConfigured {
        kind: internal::node_boot_configured::Kind::BootConfigured,
        template_ref: "base".to_owned(),
        application: None,
        mounts: None,
        live_fs: None,
        toolkit_mounts: None,
        export_path: None,
        warm: None,
        vcpus_max: None,
        mem_resize: None,
    });
    set_warm(&mut boot, spec("local:base")).unwrap();
    let internal::NodeStart::NodeBootConfigured(boot) = boot else {
        panic!("not a boot");
    };
    assert_eq!(boot.warm.unwrap().key, "local:base");
    let mut restore =
        internal::NodeStart::NodeRestoreStartupLocal(internal::NodeRestoreStartupLocal {
            kind: internal::node_restore_startup_local::Kind::RestoreStartupLocal,
            template_ref: "base".to_owned(),
            application: None,
            warm: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
        });
    assert!(set_warm(&mut restore, spec("local:base")).is_err());
}

#[test]
fn only_a_no_warm_naming_stock_held_is_asked_again() {
    let answer = |outcome, code: Option<internal::InternalErrorCode>| internal::NodeTakeResponse {
        outcome,
        sandbox: None,
        error: code.map(|code| internal::InternalError {
            code,
            message: "held".to_owned(),
            retryable: true,
            request_id: agentrun_identity::Uuid::now_v7(),
        }),
    };
    assert!(stock_held(&answer(
        internal::NodeTakeOutcome::NoWarm,
        Some(internal::InternalErrorCode::StockHeld)
    )));
    assert!(!stock_held(&answer(
        internal::NodeTakeOutcome::NoWarm,
        None
    )));
    assert!(!stock_held(&answer(
        internal::NodeTakeOutcome::NoWarm,
        Some(internal::InternalErrorCode::NoWarm)
    )));
    assert!(!stock_held(&answer(
        internal::NodeTakeOutcome::Rejected,
        Some(internal::InternalErrorCode::StockHeld)
    )));
}

#[test]
fn a_create_of_providers_volumes_alone_takes_stock() {
    let mount = |kind: &str| -> agentrun_api::models::MountDeclaration {
        let source = match kind {
            "provider" => serde_json::json!({"kind": "provider", "provider": "fs", "volume": "v1",
                "access": "exclusive"}),
            _ => serde_json::json!({"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"}),
        };
        serde_json::from_value(serde_json::json!({
            "name": kind, "guest_path": format!("/{kind}"), "source": source,
            "snapshot_policy": "excluded"
        }))
        .unwrap()
    };
    assert!(stock_carries(None));
    assert!(stock_carries(Some(&[])));
    assert!(stock_carries(Some(&[mount("provider")])));
    // Stock is built with no mount, and a device mount joins a boot alone.
    assert!(!stock_carries(Some(&[mount("ephemeral")])));
    assert!(!stock_carries(Some(&[
        mount("provider"),
        mount("ephemeral")
    ])));
}

#[test]
fn a_take_s_node_answers_before_its_caller_stops_listening() {
    use std::time::Duration;

    use super::budget;
    // A quarter of the wait is kept back for the answer's way back, at most 1 s.
    assert_eq!(
        budget(Duration::from_millis(400)),
        Duration::from_millis(300)
    );
    assert_eq!(budget(Duration::from_secs(3)), Duration::from_millis(2_250));
    assert_eq!(budget(Duration::from_secs(8)), Duration::from_secs(7));
    assert_eq!(budget(Duration::ZERO), Duration::from_millis(1));
    for left in [1u64, 10, 750, 2_999] {
        let left = Duration::from_millis(left);
        assert!(budget(left) <= left.max(Duration::from_millis(1)));
    }
}

mod lost {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_identity::{InstanceId, NodeId, NodeTag, OperationId, SandboxId, TenantId, Uuid};

    use super::super::{LostTake, handed_over, lost_looks, settle_lost_take};
    use crate::nodes::{NodeAdmissions, NodeClient, NodeEntry, NodeTable};
    use crate::testkit::Scripted;

    const ORIGIN: &str = "https://node-a.test:8443";
    const LOOKS: [Duration; 3] = [
        Duration::from_millis(1),
        Duration::from_millis(2),
        Duration::from_millis(3),
    ];

    fn instance() -> Uuid {
        Uuid::from_bytes(u128::to_be_bytes(1))
    }

    fn node(transport: &Arc<Scripted>) -> (Arc<NodeTable>, Arc<NodeClient>, Arc<NodeEntry>) {
        let mut admissions = NodeAdmissions::new();
        admissions.admit(
            NodeId::parse("nodea").unwrap(),
            instance(),
            Arc::from("control-token-a-0123456789"),
        );
        let table = Arc::new(NodeTable::new());
        table.install(
            &agentrun_internal_api::models::NodeRegistrySnapshot {
                revision: 1,
                nodes: vec![crate::testkit::node_record(
                    "nodea",
                    instance(),
                    "node0001",
                    "node-a.test:8443",
                )],
            },
            &admissions,
        );
        let client = Arc::new(NodeClient::new(
            Arc::clone(transport) as Arc<dyn crate::transport::PeerTransport>,
            admissions,
        ));
        let entry = table
            .view()
            .get(&NodeId::parse("nodea").unwrap())
            .unwrap()
            .clone();
        (table, client, entry)
    }

    fn taken(operation: OperationId) -> SandboxId {
        SandboxId::create_attempt(
            TenantId::parse(crate::testkit::TENANT).unwrap(),
            operation,
            InstanceId::from_uuid(instance()),
            NodeTag::parse("node0001").unwrap(),
        )
    }

    fn disposition_path(operation: OperationId) -> String {
        format!("/internal/v1/operations/{}/disposition", operation.uuid())
    }

    fn disposition(
        operation: OperationId,
        disposition: &str,
        sandbox: Option<SandboxId>,
    ) -> serde_json::Value {
        serde_json::json!({
            "operation_id": operation.uuid(),
            "disposition": disposition,
            "phase": if disposition == "applied" { "applied" } else { "failed" },
            "sandbox": sandbox.map(|sandbox| crate::testkit::record(&sandbox.to_string(), "nodea", instance())),
            "execution_id": null,
            "pause_sealed": null,
            "fork_source_sealed": null,
            "checkpoint_failure": null,
            "error": null,
            "template_published": null,
            "updated_at": 5,
        })
    }

    #[test]
    fn the_last_look_waits_past_the_take_s_budget() {
        assert_eq!(
            lost_looks(Duration::from_millis(500)),
            [
                Duration::from_millis(250),
                Duration::from_secs(1),
                Duration::from_secs(3)
            ]
        );
        assert_eq!(
            lost_looks(Duration::from_secs(5))[2],
            Duration::from_secs(6)
        );
    }

    #[tokio::test]
    async fn a_take_whose_answer_never_came_is_looked_for_and_its_sandbox_killed() {
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        let operation = OperationId::new_create();
        let sandbox = taken(operation);
        let path = disposition_path(operation);
        transport.answer(
            ORIGIN,
            "GET",
            &path,
            200,
            disposition(operation, "applied", Some(sandbox)),
        );
        let kill = format!("/internal/v1/sandboxes/{sandbox}:kill");
        transport.answer(ORIGIN, "POST", &kill, 200, serde_json::json!({}));

        let found = settle_lost_take(&table, &client, &entry, operation, LOOKS).await;
        assert_eq!(found, LostTake::Killed(sandbox));
        assert_eq!(transport.count(ORIGIN, "GET", &path), 1);
        assert_eq!(
            transport.count(ORIGIN, "POST", &kill),
            1,
            "killed as a stray"
        );
    }

    #[tokio::test]
    async fn a_lost_take_is_settled_by_what_its_node_holds() {
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        let operation = OperationId::new_create();
        let path = disposition_path(operation);
        transport.answer(
            ORIGIN,
            "GET",
            &path,
            200,
            disposition(operation, "not_applied", None),
        );
        let found = settle_lost_take(&table, &client, &entry, operation, LOOKS).await;
        assert_eq!(found, LostTake::NotTaken);
        assert_eq!(
            transport.count(ORIGIN, "GET", &path),
            1,
            "settled at the first look"
        );
    }

    #[tokio::test]
    async fn a_lost_take_not_found_yet_is_asked_again_and_a_refused_one_not_at_all() {
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        // Not found at any look: asked at each, then left.
        let operation = OperationId::new_create();
        let path = disposition_path(operation);
        transport.refuse(ORIGIN, "GET", &path, 404, "not_found", false);
        let found = settle_lost_take(&table, &client, &entry, operation, LOOKS).await;
        assert_eq!(found, LostTake::Unsettled);
        assert_eq!(transport.count(ORIGIN, "GET", &path), 3);

        // A refused take took nothing: no look is made.
        let refused = OperationId::new_create();
        transport.refuse(
            ORIGIN,
            "POST",
            "/internal/v1/warm:take",
            409,
            "no_warm",
            false,
        );
        let answer = handed_over(
            Arc::clone(&table),
            Arc::clone(&client),
            Arc::clone(&entry),
            refused,
            b"{}".to_vec(),
            Duration::from_millis(200),
            Duration::from_millis(150),
        )
        .await;
        assert!(answer.is_none());
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(
            transport.count(ORIGIN, "GET", &disposition_path(refused)),
            0
        );
    }
}

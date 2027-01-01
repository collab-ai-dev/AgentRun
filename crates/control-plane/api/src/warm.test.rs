use agentrun_internal_api::models as internal;

use super::{set_warm, stock_carries, stock_held};

fn spec(key: &str) -> internal::NodeWarmSpec {
    internal::NodeWarmSpec {
        key: key.to_owned(),
        frozen: Some(false),
        network_open: Some(false),
    }
}

#[test]
fn a_boot_builds_stock_and_a_node_local_startup_restore_does_not() {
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
        disk_versions: None,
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
fn a_registered_startup_restore_builds_stock() {
    let mut restore = internal::NodeStart::NodeRestoreStartupRegistered(
        internal::NodeRestoreStartupRegistered::default(),
    );
    set_warm(&mut restore, spec("restore:k")).unwrap();
    let internal::NodeStart::NodeRestoreStartupRegistered(restore) = restore else {
        panic!("not a startup restore");
    };
    assert_eq!(restore.warm.unwrap().key, "restore:k");
    // A restore of a named checkpoint builds none.
    let mut snapshot = internal::NodeStart::NodeRestoreSnapshotRegistered(
        internal::NodeRestoreSnapshotRegistered::default(),
    );
    assert!(set_warm(&mut snapshot, spec("restore:k")).is_err());
}

#[test]
fn only_a_no_warm_naming_stock_held_is_asked_again() {
    let answer = |outcome, code: Option<internal::InternalErrorCode>| internal::NodeTakeResponse {
        outcome,
        sandbox: None,
        stock: None,
        error: code.map(|code| internal::InternalError {
            code,
            message: "held".to_owned(),
            public_detail: None,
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

    use agentrun_cp_derived::{DerivedConfig, MemoryBackend, QuotaCounter};
    use agentrun_cp_placement::board::FaultBoard;
    use agentrun_cp_placement::takes::{Reservation, TakeBoard};
    use agentrun_cp_placement::view::Pulse;
    use agentrun_identity::{InstanceId, NodeId, NodeTag, OperationId, SandboxId, TenantId, Uuid};
    use agentrun_scheduling::{NodeKey, UnixMs, WarmKeyText};

    use agentrun_internal_api::models as internal;

    use super::super::{Ask, Handed, LostTake, handed_over, lost_looks, settle_lost_take};
    use crate::clock::ManualClock;
    use crate::derived::AnyBackend;
    use crate::nodes::{NodeAdmissions, NodeClient, NodeEntry, NodeTable};
    use crate::quota::{Charge, QuotaGate};
    use crate::testkit::{Killed, Scripted};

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
        let admissions = std::sync::Arc::new(admissions);
        table.set_admissions(std::sync::Arc::clone(&admissions));
        table.install(
            agentrun_internal_api::models::NodeRegistrySnapshot {
                epoch: "e".to_owned(),
                revision: 1,
                nodes: vec![crate::testkit::node_record(
                    "nodea",
                    instance(),
                    "node0001",
                    "node-a.test:8443",
                )],
            },
            crate::testkit::read_at(1),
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

    fn quota() -> Arc<QuotaGate> {
        Arc::new(QuotaGate::new(
            QuotaCounter::new(
                Arc::new(AnyBackend::Memory(MemoryBackend::new(0))),
                DerivedConfig::api_server("test"),
            )
            .unwrap(),
            Arc::new(ManualClock::new(1_000)),
        ))
    }

    fn tenant() -> TenantId {
        TenantId::parse(crate::testkit::TENANT).unwrap()
    }

    fn taken(operation: OperationId) -> SandboxId {
        SandboxId::create_attempt(
            tenant(),
            operation,
            InstanceId::from_uuid(instance()),
            NodeTag::parse("node0001").unwrap(),
        )
    }

    /// A sandbox of stock reserved for the take of `operation`.
    fn reserved(operation: OperationId) -> Reservation {
        let node = NodeKey::new(
            NodeId::parse("nodea").unwrap(),
            InstanceId::from_uuid(instance()),
        );
        let key = (
            TenantId::parse(crate::testkit::TENANT).unwrap(),
            WarmKeyText::parse("k1").unwrap(),
        );
        let board = TakeBoard::new();
        let pulse = Pulse::new(UnixMs(0));
        board.open(node.clone(), pulse.clone());
        board.publish(
            &node,
            crate::testkit::stock_of(&pulse, [(key.clone(), 1, 0)]),
        );
        board
            .reserve(&FaultBoard::new(), &key, &operation, &[], UnixMs(0))
            .unwrap()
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
        let mut ended = crate::testkit::record(&sandbox.to_string(), "nodea", instance());
        ended.state = internal::NodeSandboxLifecycle::TerminalLocal;
        let ended = serde_json::to_value(ended).unwrap();
        transport.answer(ORIGIN, "POST", &kill, 200, ended);

        let found = settle_lost_take(&table, &client, &entry, tenant(), operation, LOOKS).await;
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
        let found = settle_lost_take(&table, &client, &entry, tenant(), operation, LOOKS).await;
        assert_eq!(found, LostTake::NotTaken);
        assert_eq!(
            transport.count(ORIGIN, "GET", &path),
            1,
            "settled at the first look"
        );
    }

    /// A take that failed at its node names the stock that ended with it.
    #[tokio::test]
    async fn a_lost_take_that_failed_names_the_stock_it_ended() {
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        for (state, found) in [("terminal_local", true), ("quarantined", false)] {
            let operation = OperationId::new_create();
            let stock = taken(OperationId::new_create());
            let mut body = disposition(operation, "not_applied", Some(stock));
            body["sandbox"]["state"] = serde_json::json!(state);
            transport.answer(ORIGIN, "GET", &disposition_path(operation), 200, body);
            let expected = match found {
                true => LostTake::Ended(stock),
                false => LostTake::NotTaken,
            };
            assert_eq!(
                settle_lost_take(&table, &client, &entry, tenant(), operation, LOOKS).await,
                expected
            );
        }
    }

    /// The charge of a sandbox that a failed take ended goes back once, however many answers
    /// name it, and that of one whose end is not proven stays.
    #[tokio::test]
    async fn a_failed_take_gives_the_charge_of_its_stock_back_once() {
        const TAKE: &str = "/internal/v1/warm:take";
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        let policy = Arc::new(internal::TenantPolicy {
            quota_mode: internal::QuotaMode::Approx,
            quota_limit: 3,
            quota_margin: 0,
            ..internal::TenantPolicy::default()
        });
        let foreign = SandboxId::new(
            TenantId::parse("tenant02").unwrap(),
            1,
            NodeTag::parse("node0001").unwrap(),
        );
        let own = taken(OperationId::new_create());
        for (stock, ended, back) in [(own, true, 1), (own, false, 0), (foreign, true, 0)] {
            let quota = quota();
            for _ in 0..3 {
                let charge = quota.acquire(tenant(), &policy, 1).await.unwrap();
                assert_ne!(charge, Charge::Nothing);
            }
            transport.answer(
                ORIGIN,
                "POST",
                TAKE,
                200,
                serde_json::json!({
                    "outcome": "failed",
                    "sandbox": null,
                    "stock": {"sandbox_id": stock.to_string(), "ended": ended},
                    "error": {"code": "internal", "message": "no guest", "retryable": false,
                        "request_id": instance()},
                }),
            );
            for _ in 0..2 {
                let operation = OperationId::new_create();
                let handed = handed_over(Ask {
                    nodes: Arc::clone(&table),
                    client: Arc::clone(&client),
                    placer: Arc::new(crate::placement::NoPlacement),
                    strays: Arc::new(Killed::default()),
                    quota: Arc::clone(&quota),
                    policy: Arc::clone(&policy),
                    node: Arc::clone(&entry),
                    tenant: tenant(),
                    operation,
                    reserved: reserved(operation),
                    take: internal::NodeTakeRequest::default(),
                    deadline: tokio::time::Instant::now() + Duration::from_secs(5),
                })
                .await;
                assert!(matches!(handed, Handed::Lost));
            }
            let mut admitted = 0;
            for _ in 0..3 {
                admitted += usize::from(quota.acquire(tenant(), &policy, 1).await.is_ok());
            }
            assert_eq!(admitted, back, "{stock}, ended: {ended}");
        }
    }

    #[tokio::test]
    async fn a_take_whose_time_is_over_before_it_is_sent_is_not_sent() {
        const TAKE: &str = "/internal/v1/warm:take";
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        transport.refuse(ORIGIN, "POST", TAKE, 409, "no_warm", false);
        let ask = |deadline| {
            let operation = OperationId::new_create();
            handed_over(Ask {
                nodes: Arc::clone(&table),
                client: Arc::clone(&client),
                placer: Arc::new(crate::placement::NoPlacement),
                strays: Arc::new(Killed::default()),
                quota: quota(),
                policy: Arc::default(),
                node: Arc::clone(&entry),
                tenant: tenant(),
                operation,
                reserved: reserved(operation),
                take: internal::NodeTakeRequest::default(),
                deadline,
            })
        };
        let now = tokio::time::Instant::now();
        assert!(matches!(ask(now).await, Handed::Late));
        assert_eq!(transport.count(ORIGIN, "POST", TAKE), 0);
        assert!(matches!(
            ask(now + Duration::from_secs(5)).await,
            Handed::Refused
        ));
        assert_eq!(transport.count(ORIGIN, "POST", TAKE), 1);
    }

    #[tokio::test]
    async fn a_lost_take_of_a_sandbox_that_is_not_the_node_s_kills_nothing() {
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        let operation = OperationId::new_create();
        let other = SandboxId::new(
            TenantId::parse("tenant02").unwrap(),
            1,
            NodeTag::parse("node0001").unwrap(),
        );
        let path = disposition_path(operation);
        transport.answer(
            ORIGIN,
            "GET",
            &path,
            200,
            disposition(operation, "applied", Some(other)),
        );
        let kill = format!("/internal/v1/sandboxes/{other}:kill");
        let found = settle_lost_take(&table, &client, &entry, tenant(), operation, LOOKS).await;
        assert_eq!(found, LostTake::NotTaken);
        assert_eq!(transport.count(ORIGIN, "POST", &kill), 0);
    }

    #[tokio::test]
    async fn a_sandbox_a_take_was_given_is_killed_unless_its_caller_accepts_it() {
        const TAKE: &str = "/internal/v1/warm:take";
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        let sandbox = taken(OperationId::new_create());
        let record = crate::testkit::record(&sandbox.to_string(), "nodea", instance());
        let body = serde_json::json!({"outcome": "taken", "sandbox": record, "error": null});
        transport.answer(ORIGIN, "POST", TAKE, 200, body);
        let killed = Arc::new(Killed::default());
        let ask = || {
            let operation = OperationId::new_create();
            handed_over(Ask {
                nodes: Arc::clone(&table),
                client: Arc::clone(&client),
                placer: Arc::new(crate::placement::NoPlacement),
                strays: killed.clone(),
                quota: quota(),
                policy: Arc::default(),
                node: Arc::clone(&entry),
                tenant: tenant(),
                operation,
                reserved: reserved(operation),
                take: internal::NodeTakeRequest::default(),
                deadline: tokio::time::Instant::now() + Duration::from_secs(5),
            })
        };
        // Accepted, it is the caller's.
        let Handed::Taken(delivered, _) = ask().await else {
            panic!("taken");
        };
        delivered.accept();
        assert!(killed.sandboxes().is_empty());
        // Read and not accepted.
        drop(ask().await);
        assert_eq!(killed.sandboxes(), [sandbox]);
        // Its caller left at any point, before the answer or after it and before it was read.
        transport.delay(Duration::from_millis(3));
        for wait in 0..8 {
            let caller = tokio::spawn(ask());
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let read = caller.is_finished();
            caller.abort();
            if let Ok(handed) = caller.await {
                assert!(read || matches!(handed, Handed::Taken(..)));
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        let asked = transport.count(ORIGIN, "POST", TAKE);
        assert_eq!(killed.sandboxes().len(), asked - 1, "all but the accepted");
    }

    #[tokio::test(start_paused = true)]
    async fn a_sandbox_of_another_is_left_alone_though_the_caller_of_the_take_is_gone() {
        const TAKE: &str = "/internal/v1/warm:take";
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        let foreign = SandboxId::new(
            TenantId::parse("tenant02").unwrap(),
            1,
            NodeTag::parse("node0001").unwrap(),
        );
        // Its record says it is the caller's.
        let record = crate::testkit::record(&foreign.to_string(), "nodea", instance());
        let body = serde_json::json!({"outcome": "taken", "sandbox": record, "error": null});
        transport.answer(ORIGIN, "POST", TAKE, 200, body);
        transport.delay(Duration::from_secs(1));
        let killed = Arc::new(Killed::default());
        let operation = OperationId::new_create();
        let caller = tokio::spawn(handed_over(Ask {
            nodes: Arc::clone(&table),
            client: Arc::clone(&client),
            placer: Arc::new(crate::placement::NoPlacement),
            strays: killed.clone(),
            quota: quota(),
            policy: Arc::default(),
            node: Arc::clone(&entry),
            tenant: tenant(),
            operation,
            reserved: reserved(operation),
            take: internal::NodeTakeRequest::default(),
            deadline: tokio::time::Instant::now() + Duration::from_secs(5),
        }));
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(transport.count(ORIGIN, "POST", TAKE), 1);
        caller.abort();
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(killed.sandboxes().is_empty());
        assert_eq!(transport.calls_to(ORIGIN), 1, "no kill of its own either");
    }

    #[tokio::test]
    async fn a_lost_take_not_found_yet_is_asked_again_and_a_refused_one_not_at_all() {
        let transport = Arc::new(Scripted::default());
        let (table, client, entry) = node(&transport);
        // Not found at any look: asked at each, then left.
        let operation = OperationId::new_create();
        let path = disposition_path(operation);
        transport.refuse(ORIGIN, "GET", &path, 404, "not_found", false);
        let found = settle_lost_take(&table, &client, &entry, tenant(), operation, LOOKS).await;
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
        let answer = handed_over(Ask {
            nodes: Arc::clone(&table),
            client: Arc::clone(&client),
            placer: Arc::new(crate::placement::NoPlacement),
            strays: Arc::new(Killed::default()),
            quota: quota(),
            policy: Arc::default(),
            node: Arc::clone(&entry),
            tenant: tenant(),
            operation: refused,
            reserved: reserved(refused),
            take: internal::NodeTakeRequest::default(),
            deadline: tokio::time::Instant::now() + Duration::from_millis(200),
        })
        .await;
        assert!(matches!(answer, Handed::Refused));
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(
            transport.count(ORIGIN, "GET", &disposition_path(refused)),
            0
        );
    }
}

mod restore {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_api::models as public;
    use agentrun_cp_derived::{DerivedConfig, MemoryBackend, QuotaCounter};
    use agentrun_cp_placement::board::FaultBoard;
    use agentrun_cp_placement::delivered::{Delivered, Delivery};
    use agentrun_cp_placement::engine::{Born, PlaceRequest, Placed, Reason};
    use agentrun_cp_placement::nodes::NodeList;
    use agentrun_cp_placement::takes::{Reservation, StockCount, TakeAnswer, TakeBoard};
    use agentrun_cp_placement::view::Pulse;
    use agentrun_domain::{
        GuestNetworkShape, SandboxClass, SandboxLimits, TokenRate, WarmKey, WarmScope,
    };
    use agentrun_error::{OperationKind, PublicCode};
    use agentrun_identity::{
        ArtifactId, InstanceId, NodeId, NodeTag, OperationId, SandboxId, TenantId, Uuid,
    };
    use agentrun_internal_api::models as internal;
    use agentrun_scheduling::{
        AdmissionGeneration, NodeKey, NodeKind, StockKey, TenantTerms, UnixMs, VirtRequirement,
        WarmKeyText,
    };
    use parking_lot::Mutex;
    use serde_json::json;

    use super::super::{Refills, StockCounts, WarmParts, wanted_stock};
    use crate::ApiError;
    use crate::auth::{Auth, Tables};
    use crate::catalog::Catalog;
    use crate::clock::ManualClock;
    use crate::create::warm::environment_fits_stock;
    use crate::create::{CreateBoundary, default_network};
    use crate::derived::{AnyBackend, Derived};
    use crate::nodes::{NodeAdmissions, NodeClient, NodeTable};
    use crate::owner::OwnerResolution;
    use crate::placement::Placer;
    use crate::policy::{PolicyHolder, TenantCaller};
    use crate::profiles::ResolvedProfile;
    use crate::quota::QuotaGate;
    use crate::rate::TenantRate;
    use crate::store::StoreClient;
    use crate::testkit::{Killed, Scripted, TENANT, node_record, policy, record, snapshot};
    use crate::tickets::TicketIssue;
    use crate::transport::BoxFuture;

    const STORE: &str = "http://store";
    const NODE: &str = "https://node-a.test:8443";
    const TEMPLATE: &str = "tenant01/python";
    const PREPARED: &str =
        "/internal/v1/templates/tenant01/python?reader=tenant01&kind=ready_snapshot";
    const TAKE: &str = "/internal/v1/warm:take";
    const MIB: u64 = 1 << 20;
    /// A 32-byte seed as unpadded base64url.
    const SEED: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

    fn instance() -> Uuid {
        instance_of(0)
    }

    fn instance_of(n: usize) -> Uuid {
        Uuid::from_bytes(u128::to_be_bytes(n as u128 + 1))
    }

    fn letter(n: usize) -> char {
        char::from(b'a' + u8::try_from(n).unwrap())
    }

    fn node_key() -> NodeKey {
        node_key_of(0)
    }

    fn node_key_of(n: usize) -> NodeKey {
        NodeKey::new(
            NodeId::parse(&format!("node{}", letter(n))).unwrap(),
            InstanceId::from_uuid(instance_of(n)),
        )
    }

    /// Where the node `n` is asked.
    fn origin_of(n: usize) -> String {
        format!("https://node-{}.test:8443", letter(n))
    }

    /// A placement step that records what it places, places it on `nodea`, and has takes reserve
    /// the stock it is told the nodes hold.
    #[derive(Debug, Default)]
    struct Recorder {
        takes: TakeBoard,
        faults: FaultBoard,
        placed: Mutex<Vec<PlaceRequest>>,
        /// Until when each placement was waited for.
        waited_until: Mutex<Vec<tokio::time::Instant>>,
        /// The idle sandbox an offer of stock answers the next caller's create with.
        offered: Mutex<Option<SandboxId>>,
        /// What the nodes answered the takes, each with how many placements came before it.
        answers: Mutex<Vec<(NodeKey, TakeAnswer, usize)>>,
        /// The sandboxes nobody accepted.
        killed: Arc<Killed>,
        /// The nodes it sees; none in most tests, where nothing is decided by them.
        facts: Mutex<NodeList>,
        /// Why it would let no create in.
        full: Mutex<Option<Reason>>,
    }

    impl Recorder {
        /// `node` reports this stock of the tenant: key, ready, being built.
        fn holds(&self, node: NodeKey, stock: &[(&str, u64, u64)]) {
            let pulse = Pulse::new(UnixMs(0));
            self.takes.open(node.clone(), pulse.clone());
            let stock = stock
                .iter()
                .map(|(key, ready, creating)| (stock_key(key), *ready, *creating));
            self.takes
                .publish(&node, crate::testkit::stock_of(&pulse, stock));
        }

        fn answers(&self) -> Vec<(NodeKey, TakeAnswer)> {
            let answers = self.answers.lock();
            answers
                .iter()
                .map(|(node, answer, _)| (node.clone(), *answer))
                .collect()
        }
    }

    fn stock_key(text: &str) -> StockKey {
        (
            TenantId::parse(TENANT).unwrap(),
            WarmKeyText::parse(text).unwrap(),
        )
    }

    impl Placer for Recorder {
        fn node_facts(&self) -> NodeList {
            self.facts.lock().clone()
        }

        fn admits(&self, _tenant: TenantId) -> Result<(), Reason> {
            self.full.lock().clone().map_or(Ok(()), Err)
        }

        fn place(
            &self,
            request: PlaceRequest,
            wait: std::time::Duration,
        ) -> BoxFuture<'_, Delivery> {
            let until = tokio::time::Instant::now() + wait;
            self.waited_until.lock().push(until);
            Box::pin(async move {
                self.placed.lock().push(request.clone());
                let node = node_key();
                if request.stock().is_some()
                    && let Some(sandbox) = self.offered.lock().take()
                {
                    let record = record(&sandbox.to_string(), "nodea", instance());
                    let placed = Placed {
                        operation: request.operation,
                        node,
                        sandbox,
                        record: serde_json::to_vec(&record).unwrap(),
                        generation: AdmissionGeneration::FIRST,
                        born: Born::Stock,
                    };
                    return Ok(Delivered::new(placed, Some(self.killed.clone())));
                }
                let sandbox = SandboxId::create_attempt(
                    request.tenant,
                    request.operation,
                    node.incarnation,
                    NodeTag::parse("node0001").unwrap(),
                );
                let record = record(&sandbox.to_string(), "nodea", instance());
                let placed = Placed {
                    operation: request.operation,
                    sandbox,
                    node,
                    record: serde_json::to_vec(&record).unwrap(),
                    generation: AdmissionGeneration::FIRST,
                    born: match request.build_key() {
                        Some(_) => Born::Build,
                        None => Born::Attempt,
                    },
                };
                Ok(Delivered::new(placed, Some(self.killed.clone())))
            })
        }

        fn is_ready(&self) -> bool {
            true
        }

        fn turns(&self) -> bool {
            true
        }

        fn set_terms(&self, _terms: &[(TenantId, TenantTerms)]) -> crate::error::Result<()> {
            Ok(())
        }

        fn reserve_stock(
            &self,
            key: &StockKey,
            operation: OperationId,
            asked: &[NodeKey],
        ) -> Option<Reservation> {
            self.takes
                .reserve(&self.faults, key, &operation, asked, UnixMs(1))
        }

        fn take_answered(&self, reservation: Reservation, answer: TakeAnswer) {
            let placed = self.placed.lock().len();
            self.answers
                .lock()
                .push((reservation.node().clone(), answer, placed));
            self.takes
                .answered(&self.faults, reservation, answer, UnixMs(1));
        }

        fn stock_count(&self, key: &StockKey) -> StockCount {
            self.takes.count(key, UnixMs(1))
        }

        fn stock_nodes(&self, key: &StockKey) -> Vec<NodeKey> {
            self.takes.nodes(key, UnixMs(1))
        }
    }

    struct Fixture {
        boundary: Arc<CreateBoundary>,
        transport: Arc<Scripted>,
        placer: Arc<Recorder>,
        auth: Arc<Auth>,
        caller: TenantCaller,
        clock: ManualClock,
    }

    /// A boundary over one node of class `fc` 1 on CPU template `t2`, a store and the node
    /// answering from one script, the tenant's `profiles`, and a class whose disk limit is
    /// 10 MiB/s a vCPU.
    fn fixture(profiles: Vec<internal::StoreWarmProfile>) -> Fixture {
        fixture_of(profiles, 1)
    }

    /// The same over `count` nodes, `nodea` on.
    fn fixture_of(profiles: Vec<internal::StoreWarmProfile>, count: usize) -> Fixture {
        let transport = Arc::new(Scripted::default());
        let clock = ManualClock::new(1_000);
        let store = Arc::new(StoreClient::new(
            transport.clone(),
            STORE,
            Arc::from("store-token-0123456789"),
        ));
        let mut admissions = NodeAdmissions::new();
        let records = (0..count)
            .map(|n| {
                let key = node_key_of(n);
                let token = format!("control-token-{}-0123456789", letter(n));
                admissions.admit(key.node_id.clone(), instance_of(n), Arc::from(token));
                let mut node = node_record(
                    key.node_id.as_str(),
                    instance_of(n),
                    &format!("node{:04}", n + 1),
                    &format!("node-{}.test:8443", letter(n)),
                );
                node.restore_format = Some(internal::RestoreFormat {
                    family: "fc".to_owned(),
                    revision: 1,
                    virt: None,
                    guest_link: None,
                });
                node
            })
            .collect();
        let nodes = Arc::new(NodeTable::new());
        let admissions = std::sync::Arc::new(admissions);
        nodes.set_admissions(std::sync::Arc::clone(&admissions));
        nodes.install(
            internal::NodeRegistrySnapshot {
                epoch: "e".to_owned(),
                revision: 1,
                nodes: records,
            },
            crate::testkit::read_at(1),
        );
        let client = Arc::new(NodeClient::new(
            transport.clone() as Arc<dyn crate::transport::PeerTransport>,
            admissions,
        ));
        let backend = Arc::new(AnyBackend::Memory(MemoryBackend::new(0)));
        let derived =
            Arc::new(Derived::new(backend.clone(), DerivedConfig::api_server("test")).unwrap());
        let owner = Arc::new(OwnerResolution::new(
            Arc::new(crate::registry::NodeRegistry::new(
                Arc::clone(&nodes),
                Arc::clone(&store),
                Arc::new(clock.clone()),
                Duration::from_millis(500),
            )),
            Arc::clone(&client),
            Arc::clone(&store),
            derived,
            Arc::new(clock.clone()),
            Duration::from_millis(200),
        ));
        let quota = Arc::new(QuotaGate::new(
            QuotaCounter::new(backend, DerivedConfig::api_server("test")).unwrap(),
            Arc::new(clock.clone()),
        ));
        let tickets = Arc::new(
            TicketIssue::new(
                "k1",
                SEED,
                300,
                "https://ingress.example.test/",
                Arc::new(clock.clone()),
            )
            .unwrap(),
        );
        let catalog = Arc::new(Catalog::new(store, Arc::new(clock.clone())));
        let placer = Arc::new(Recorder::default());
        let settings = crate::testkit::create_settings();
        let policies = Arc::new(PolicyHolder::new());
        let mut held = snapshot(1, vec![policy(TENANT, 1, false)]);
        held.warm_profiles = profiles;
        policies.install(held);
        let auth = Arc::new(Auth::new(
            Tables::default(),
            Arc::clone(&policies),
            Arc::new(TenantRate::new(Arc::new(clock.clone()))),
        ));
        let boundary = CreateBoundary::new(
            settings,
            placer.clone() as Arc<dyn Placer>,
            quota,
            catalog,
            nodes,
            owner,
            tickets,
            Arc::new(clock.clone()),
        )
        .unwrap()
        .with_auth(Arc::clone(&auth))
        .with_warm(WarmParts {
            policies,
            client,
            refills: Arc::default(),
            builds: Arc::default(),
            strays: placer.killed.clone(),
        });
        Fixture {
            boundary: Arc::new(boundary),
            transport,
            placer,
            auth,
            caller: TenantCaller {
                tenant: TenantId::parse(TENANT).unwrap(),
                epoch: 1,
                policy: Arc::new(policy(TENANT, 1, false)),
            },
            clock,
        }
    }

    fn checkpoint(n: u8) -> String {
        format!("art1-tenant01-0190f000aaaa7bbb8ccc0000000000{n:02x}")
    }

    fn class(cpu_template: &str) -> internal::NodeClass {
        internal::NodeClass {
            restore_format: internal::RestoreFormat {
                family: "fc".to_owned(),
                revision: 1,
                virt: None,
                guest_link: None,
            },
            cpu_template: cpu_template.to_owned(),
        }
    }

    /// Version 3 of the template, with one startup checkpoint of 2 vCPUs per `(checkpoint,
    /// adapter profile, class, ready)`.
    fn version(startups: &[(u8, u32, internal::NodeClass, bool)]) -> serde_json::Value {
        let mut record = internal::StoreTemplateRecord {
            owner: "tenant01".to_owned(),
            name: "python".to_owned(),
            version: 3,
            artifact_id: checkpoint(0xaa),
            manifest_digest: format!("sha256:{}", "b".repeat(64)),
            origin: "s3-main".to_owned(),
            virtual_size: 1 << 30,
            ..internal::StoreTemplateRecord::default()
        };
        for (n, adapter, class, ready) in startups {
            let artifact_id = checkpoint(*n);
            record.startups.push(internal::TemplateStartup {
                artifact_id: artifact_id.clone(),
                vcpus: 2,
                mem_mib: 1_024,
                network: internal::GuestNetworkShape {
                    egress_mode: internal::EgressMode::Native,
                    adapter_profile_version: *adapter,
                },
                class: class.clone(),
                built_at: 10,
                producer: internal::TemplateStartupProducer::Start,
                ..internal::TemplateStartup::default()
            });
            record
                .startup_artifacts
                .push(internal::InternalArtifactRecord {
                    artifact_id,
                    tenant_id: "tenant01".to_owned(),
                    kind: internal::ArtifactKind::Snapshot,
                    state: if *ready {
                        internal::ArtifactState::Ready
                    } else {
                        internal::ArtifactState::Staging
                    },
                    manifest_digest: Some(format!("sha256:{}", "a".repeat(64))),
                    compatibility_fingerprint: Some("fp".to_owned()),
                    cpu_template: Some(class.cpu_template.clone()),
                    restore_format: Some(class.restore_format.clone()),
                    agent_wire: Some("1.0".to_owned()),
                    boot_fingerprint: Some(format!("sha256:{}", "c".repeat(64))),
                    ready_revision: Some(1),
                    durable_locations: vec!["s3://bucket/x".to_owned()],
                    ..internal::InternalArtifactRecord::default()
                });
        }
        serde_json::to_value(&record).unwrap()
    }

    /// `version`, with an application ready within `ready` seconds and, where `hook_ms` is given,
    /// a synchronous `after_restore` hook of that long.
    fn with_start(
        mut version: serde_json::Value,
        ready: u32,
        hook_ms: Option<u32>,
    ) -> serde_json::Value {
        version["start"] = json!({
            "argv": ["/bin/app"],
            "env": {},
            "readiness": {"probe": {"kind": "exec", "argv": ["/bin/ready"]}, "period_ms": 1_000,
                "timeout_secs": ready},
        });
        if let Some(timeout_ms) = hook_ms {
            version["start"]["hooks"] = json!({"after_restore": {
                "action": {"kind": "exec", "argv": ["/bin/hook"]}, "mode": "sync",
                "on_failure": "abort", "timeout_ms": timeout_ms}});
        }
        version
    }

    fn network(adapter: u32) -> public::NetworkInput {
        let mut network = default_network();
        network.adapter_profile_version = adapter;
        network
    }

    fn profile(
        source: serde_json::Value,
        network: Option<&public::NetworkInput>,
    ) -> internal::StoreWarmProfile {
        internal::StoreWarmProfile {
            tenant_id: TENANT.to_owned(),
            id: "p1".to_owned(),
            source: serde_json::from_value(source).unwrap(),
            count: 2,
            frozen_count: None,
            network: network
                .map(|n| serde_json::from_value(serde_json::to_value(n).unwrap()).unwrap()),
            last_failure: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn restore_profile(network: Option<&public::NetworkInput>) -> internal::StoreWarmProfile {
        profile(json!({"kind": "restore", "template": TEMPLATE}), network)
    }

    /// The restore key of `checkpoint` under adapter profile `adapter`, at the class's limits
    /// for the checkpoint's 2 vCPUs, scoped by the profile's network where it names one.
    fn restore_key(
        checkpoint: &str,
        adapter: u32,
        network: Option<&public::NetworkInput>,
    ) -> String {
        let limits = SandboxLimits::new(
            Some(TokenRate::new(Some(2 * 10 * MIB), None, 30).unwrap()),
            None,
        );
        let scope = match network {
            Some(network) => {
                WarmScope::of_network(&limits, &serde_json::to_value(network).unwrap()).unwrap()
            }
            None => WarmScope::of_limits(&limits),
        };
        WarmKey::restore(
            ArtifactId::parse(checkpoint).unwrap(),
            GuestNetworkShape::parse(&format!("native.{adapter}")).unwrap(),
            SandboxClass::LatencySensitive,
            scope,
        )
        .as_str()
        .to_owned()
    }

    /// The frozen key beside a running one.
    fn frozen_of(running: &str) -> String {
        let running = WarmKey::parse(running).unwrap();
        running.frozen().unwrap().as_str().to_owned()
    }

    fn unread(profile: &internal::StoreWarmProfile) -> ResolvedProfile {
        ResolvedProfile::of(profile, None)
    }

    /// The start of a create of version 3 of the template, or of another, at 1 vCPU and 512 MiB.
    fn started(template: &str) -> crate::create::Start {
        let mut record: internal::StoreTemplateRecord =
            serde_json::from_value(version(&[])).unwrap();
        if template != TEMPLATE {
            record.artifact_id = checkpoint(0xbb);
        }
        crate::create::Start {
            start: internal::NodeStart::NodeBootRegistered(internal::NodeBootRegistered::default()),
            vcpus: 1,
            mem_mib: 512,
            disk_mib: 1_024,
            scratch_mib: 0,
            served_from: public::ServedFrom::Template,
            needs: crate::targets::Needs::default(),
            template: Some(Arc::new(record)),
        }
    }

    fn create(request: serde_json::Value) -> public::CreateSandboxRequest {
        serde_json::from_value(request).unwrap()
    }

    fn startup_restore() -> serde_json::Value {
        json!({"source": {"kind": "restore", "from": {"kind": "startup"}, "template": TEMPLATE}})
    }

    #[test]
    fn a_take_seeds_one_refill_while_the_stock_is_short() {
        const SECOND: u64 = 1_000_000_000;
        let tenant = TenantId::parse(TENANT).unwrap();
        let refills = Refills::default();
        // Three takes of a whole stock of three, before any report shows one: three refills.
        let places: Vec<_> = (0..3)
            .map(|n| refills.taken(tenant, "k", 3, 3, n).expect("a refill"))
            .collect();
        // A report that shows two of the refills already leaves the fourth take one short.
        assert!(refills.taken(tenant, "k", 2, 3, SECOND).is_ok());
        // Stock above the count by a duplicate is not replaced; another key counts alone.
        assert!(refills.taken(tenant, "k", 9, 3, SECOND).is_err());
        assert!(refills.taken(tenant, "other", 1, 1, SECOND).is_ok());
        // Past the window the reports alone say what the stock is.
        assert!(refills.taken(tenant, "k", 4, 3, 7 * SECOND).is_err());
        assert!(refills.taken(tenant, "k", 3, 3, 13 * SECOND).is_ok());
        drop(places);
    }

    #[test]
    fn a_replica_builds_a_bounded_number_of_refills_at_once() {
        let tenant = TenantId::parse(TENANT).unwrap();
        let refills = Refills::default();
        let places: Vec<_> = (0..80)
            .filter_map(|_| refills.taken(tenant, "k", 0, 100, 0).ok())
            .collect();
        assert_eq!(places.len(), super::super::REFILLS_AT_ONCE);
        drop(places);
        assert!(refills.taken(tenant, "k", 0, 100, 0).is_ok());
    }

    #[test]
    fn a_profile_wants_its_frozen_count_under_the_frozen_key() {
        let mut profile = restore_profile(None);
        profile.count = 3;
        assert_eq!(
            (wanted_stock(&profile, false), wanted_stock(&profile, true)),
            (3, 0)
        );
        profile.frozen_count = Some(1);
        assert_eq!(
            (wanted_stock(&profile, false), wanted_stock(&profile, true)),
            (2, 1)
        );
        profile.frozen_count = Some(9);
        assert_eq!(
            (wanted_stock(&profile, false), wanted_stock(&profile, true)),
            (0, 3)
        );
    }

    #[tokio::test]
    async fn a_restore_profile_is_keyed_by_the_startup_checkpoint_it_restores_under_its_network() {
        let wide = network(2);
        let plain = restore_profile(None);
        let fixture = fixture(vec![plain.clone()]);
        fixture.transport.answer(
            STORE,
            "GET",
            PREPARED,
            200,
            version(&[(1, 1, class("t2"), true), (2, 2, class("t2"), true)]),
        );

        // The checkpoint under the default network, at its own size's limits.
        let keys = fixture
            .boundary
            .profile_keys(&fixture.caller, &unread(&plain))
            .await
            .unwrap();
        assert_eq!(keys.running, restore_key(&checkpoint(1), 1, None));
        assert_eq!(keys.frozen, frozen_of(&keys.running));
        // Under the profile's network: its shape's checkpoint, scoped by the network.
        let keys = fixture
            .boundary
            .profile_keys(&fixture.caller, &unread(&restore_profile(Some(&wide))))
            .await
            .unwrap();
        assert_eq!(keys.running, restore_key(&checkpoint(2), 2, Some(&wide)));

        let resolved = fixture
            .boundary
            .resolve_stock(&fixture.caller, &plain.source)
            .await
            .unwrap();
        assert_eq!(resolved.state, internal::WarmResolutionState::Ready);
        assert_eq!(
            resolved.key.as_deref(),
            Some(restore_key(&checkpoint(1), 1, None).as_str())
        );

        // The profile counts the stock of its keys.
        let running = restore_key(&checkpoint(1), 1, None);
        fixture.placer.holds(
            node_key(),
            &[
                (&running, 2, 1),
                (&frozen_of(&running), 1, 0),
                (&restore_key(&checkpoint(2), 2, Some(&wide)), 5, 5),
            ],
        );
        let counts = fixture
            .boundary
            .profile_counts(&fixture.caller, &unread(&plain))
            .await;
        assert_eq!(
            counts,
            StockCounts {
                ready: 2,
                creating: 1,
                frozen_ready: 1,
                frozen_creating: 0,
            }
        );
        // One catalog read served every resolution.
        assert_eq!(fixture.transport.count(STORE, "GET", PREPARED), 1);
    }

    /// How a restore profile of `template` resolves over the latest version `latest`.
    ///
    /// The cell's one node reads `fc` under `t2`.
    async fn resolved(
        template: &str,
        latest: Option<serde_json::Value>,
    ) -> (internal::WarmResolution, StockCounts) {
        let source = profile(json!({"kind": "restore", "template": template}), None);
        let fixture = fixture(vec![source.clone()]);
        *fixture.placer.facts.lock() =
            crate::testkit::cell(&[(NodeKind::Hardware, ("fc", 1), &["t2"], true)]);
        if let Some(latest) = latest {
            fixture
                .transport
                .answer(STORE, "GET", PREPARED, 200, latest);
        }
        let resolution = fixture
            .boundary
            .resolve_stock(&fixture.caller, &source.source)
            .await
            .unwrap();
        let counts = fixture
            .boundary
            .profile_counts(&fixture.caller, &unread(&source))
            .await;
        (resolution, counts)
    }

    #[tokio::test]
    async fn a_restore_profile_without_a_ready_startup_checkpoint_resolves_snapshot_not_ready() {
        // None ready.
        let (resolution, counts) =
            resolved(TEMPLATE, Some(version(&[(1, 1, class("t2"), false)]))).await;
        assert_eq!(
            resolution.state,
            internal::WarmResolutionState::SnapshotNotReady
        );
        assert!(resolution.key.is_none());
        assert!(!resolution.message.is_empty());
        assert_eq!(counts, StockCounts::default());
        // Ready only under another network than the profile's, which no preparation changes.
        let (resolution, _) = resolved(TEMPLATE, Some(version(&[(1, 2, class("t2"), true)]))).await;
        assert_eq!(
            resolution.state,
            internal::WarmResolutionState::TemplateUnavailable
        );
        assert!(resolution.message.contains("guest network"));
        // Ready, but no node of the cell restores its class.
        let (resolution, _) = resolved(TEMPLATE, Some(version(&[(1, 1, class("t9"), true)]))).await;
        assert_eq!(
            resolution.state,
            internal::WarmResolutionState::SnapshotNotRestorable
        );
        // Its owner is told which version, and nothing of the cell's machines.
        assert!(resolution.message.contains("tenant01/python@3"));
        for detail in ["fc", "revision", "t9", "t2", "node-0"] {
            assert!(
                !resolution.message.contains(detail),
                "{}",
                resolution.message
            );
        }
        // A version whose checkpoint carries its source's memory keeps no stock.
        let mut source = version(&[(1, 1, class("t2"), true)]);
        source["startups"][0]["producer"] = json!("source");
        let (resolution, counts) = resolved(TEMPLATE, Some(source)).await;
        assert_eq!(
            resolution.state,
            internal::WarmResolutionState::TemplateUnavailable
        );
        assert_eq!(counts, StockCounts::default());
        // A bare name keeps no restored stock.
        let (resolution, _) = resolved("python", None).await;
        assert_eq!(
            resolution.state,
            internal::WarmResolutionState::TemplateUnavailable
        );
    }

    #[test]
    fn a_startup_restore_is_covered_by_the_restore_profile_of_its_template() {
        let restore = restore_profile(None);
        let mut boot = profile(json!({"kind": "boot", "template": "tenant01/other"}), None);
        boot.id = "p2".to_owned();
        let fixture = fixture(vec![restore.clone(), boot.clone()]);
        let tenant = fixture.caller.tenant;
        let covered = |request: serde_json::Value| {
            let start = started(request["source"]["template"].as_str().unwrap());
            fixture
                .boundary
                .covering_profile(tenant, &create(request), &start)
                .map(|profile| profile.profile.id.clone())
        };

        assert_eq!(covered(startup_restore()), Some(restore.id.clone()));
        // A restore of a named checkpoint takes no stock.
        assert_eq!(
            covered(json!({"source": {"kind": "restore",
                "from": {"kind": "snapshot", "snapshot": checkpoint(1)}, "template": TEMPLATE}})),
            None
        );
        // Nor a create that refuses warm delivery.
        let mut never = startup_restore();
        never["delivery"] = json!({"warm": "never"});
        assert_eq!(covered(never), None);
        // The source kind is the profile's: a boot of the template is not a restore of it, and
        // a restore of a template with a boot profile alone is covered by none.
        assert_eq!(
            covered(json!({"source": {"kind": "boot", "template": TEMPLATE}})),
            None
        );
        assert_eq!(
            covered(
                json!({"source": {"kind": "restore", "from": {"kind": "startup"},
                "template": "tenant01/other"}})
            ),
            None
        );
        assert_eq!(
            covered(json!({"source": {"kind": "boot", "template": "tenant01/other"}})),
            Some(boot.id.clone())
        );
        // The mount rules are a boot's.
        let mut scratch = startup_restore();
        scratch["mounts"] = json!([{"name": "data", "guest_path": "/data",
            "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
            "snapshot_policy": "excluded"}]);
        assert_eq!(covered(scratch), None);
    }

    #[test]
    fn stock_serves_an_environment_where_a_create_without_it_would_show_the_same() {
        use internal::NodeStart::{NodeBootRegistered, NodeRestoreStartupRegistered};
        let application = |argv: serde_json::Value| -> Option<internal::TemplateStart> {
            serde_json::from_value(json!({"argv": argv, "env": {},
                "readiness": {"probe": {"kind": "exec", "argv": ["/bin/true"]},
                    "period_ms": 100, "timeout_secs": 5}}))
            .unwrap()
        };
        let boot = |argv| {
            NodeBootRegistered(internal::NodeBootRegistered {
                application: application(argv),
                ..Default::default()
            })
        };
        let restore = NodeRestoreStartupRegistered(internal::NodeRestoreStartupRegistered {
            application: application(json!(["/serve"])),
            ..Default::default()
        });
        let fits = |start: &internal::NodeStart, extra: serde_json::Value| {
            let mut request = json!({"source": {"kind": "boot", "template": TEMPLATE}});
            (request.as_object_mut().unwrap()).extend(extra.as_object().unwrap().clone());
            environment_fits_stock(&create(request), start)
        };
        let env = json!({"env": {"A": "1"}});
        // A boot launches the command under the environment; stock launched it before.
        let serves = boot(json!(["/serve"]));
        assert!(!fits(&serves, env.clone()));
        assert!(fits(
            &serves,
            json!({"env": {"A": "1"}, "restart_application": true})
        ));
        assert!(fits(&serves, json!({})) && fits(&serves, json!({"env": {}})));
        // Nothing is launched, or it runs on from a checkpoint with or without stock.
        assert!(fits(&boot(json!([])), env.clone()));
        assert!(fits(
            &NodeBootRegistered(internal::NodeBootRegistered::default()),
            env.clone()
        ));
        assert!(fits(&restore, env));
    }

    #[tokio::test]
    async fn a_create_of_a_version_binds_its_mount_slots_before_anything_is_placed() {
        let fixture = fixture(Vec::new());
        let mut slotted = version(&[]);
        slotted["mount_slots"] = json!([
            {"name": "data", "provider": "nas", "access": "shared_write", "guest_path": "/data"},
            {"name": "models", "provider": "s3", "access": "read_only", "guest_path": "/models",
                "required": false},
        ]);
        fixture.has_latest(BOOT_LATEST, slotted);
        let boot = |mounts: serde_json::Value| {
            let mut request = json!({"source": {"kind": "boot", "template": BOOT_TEMPLATE},
                "live_fs": {"delivery": "nfs", "capture": "detach_on_pause"}});
            if mounts == json!([]) {
                request.as_object_mut().unwrap().remove("live_fs");
            } else {
                request["mounts"] = mounts;
            }
            fixture.boundary.create(&fixture.caller, create(request))
        };
        let error = boot(json!([])).await.unwrap_err();
        assert!(matches!(&error, ApiError::Refused { answer, message, .. }
            if answer.code == PublicCode::InvalidRequest && message.contains("data")));
        assert!(fixture.placer.placed.lock().is_empty(), "nothing is placed");

        let _ = boot(
            json!([{"name": "data", "source": {"kind": "provider", "volume": "v1"},
            "snapshot_policy": "excluded"}]),
        )
        .await;
        let placed = fixture.placer.placed.lock().clone();
        assert_eq!(placed.len(), 1);
        // The node is one that serves the slot's provider, which the create never named.
        let demand: Vec<_> = placed[0]
            .constraints
            .mounts
            .iter()
            .map(|asked| (asked.provider.as_str(), asked.count))
            .collect();
        assert_eq!(demand, [("nas", 1)]);
        let workload: internal::NodeWorkload = serde_json::from_slice(&placed[0].workload).unwrap();
        let internal::NodeStart::NodeBootRegistered(start) = workload.start else {
            panic!("not a boot of the version");
        };
        let mounts = start.mounts.unwrap();
        assert_eq!(mounts[0].guest_path, "/data");
        assert_eq!(mounts[0].source.provider.as_deref(), Some("nas"));
        assert_eq!(
            mounts[0].source.access,
            Some(internal::NodeMountAccess::SharedWrite)
        );
        // The node is told of both slots: it holds a directory at the one left open.
        assert_eq!(start.registered.mount_slots.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_create_asks_for_a_node_that_reaches_the_family_of_each_dns_server() {
        let fixture = fixture(Vec::new());
        fixture.has_latest(BOOT_LATEST, version(&[]));
        for (servers, needs) in [
            (json!(null), vec![]),
            (
                json!(["8.8.8.8", "::ffff:9.9.9.9"]),
                vec!["egress_connect_v4"],
            ),
            (
                json!(["2001:4860:4860::8888", "8.8.8.8"]),
                vec!["egress_connect_v4", "egress_connect_v6"],
            ),
        ] {
            let mut request = json!({"source": {"kind": "boot", "template": BOOT_TEMPLATE},
                "network": {"egress_mode": "native", "adapter_profile_version": 1,
                    "inspection": "packet", "policy": {"restrictions": []}}});
            if let Some(servers) = servers.as_array() {
                let servers: Vec<_> = servers.iter().map(|of| json!({"address": of})).collect();
                request["network"]["dns"] = json!({"servers": servers});
            }
            let _ = fixture
                .boundary
                .create(&fixture.caller, create(request))
                .await;
            let placed = fixture.placer.placed.lock().pop().unwrap();
            let asked = placed.constraints.required_capabilities.iter();
            let (reached, own): (Vec<&String>, Vec<&String>) =
                asked.partition(|name| name.starts_with("egress_connect"));
            assert_eq!(own, ["backend.firecracker", "guest.linux"], "the version's");
            assert_eq!(reached, needs);
            // The node keeps them with the sandbox: its restores ask the same.
            let workload: internal::NodeWorkload =
                serde_json::from_slice(&placed.workload).unwrap();
            let kept = workload.network.required_capabilities.iter();
            assert_eq!(kept.map(ToString::to_string).collect::<Vec<_>>(), needs);
        }
    }

    #[tokio::test]
    async fn a_restore_profile_s_stock_is_built_by_a_startup_restore_under_its_key() {
        let wide = network(2);
        let source = restore_profile(Some(&wide));
        let fixture = fixture(vec![source.clone()]);
        fixture.transport.answer(
            STORE,
            "GET",
            PREPARED,
            200,
            version(&[(1, 1, class("t2"), true), (2, 2, class("t2"), true)]),
        );
        let keys = fixture
            .boundary
            .profile_keys(&fixture.caller, &unread(&source))
            .await
            .unwrap();
        let operation = OperationId::new_create();
        let built = fixture
            .boundary
            .create_stock(&fixture.caller, operation, &source.source, &keys.frozen)
            .await
            .unwrap();
        assert_eq!(built.tenant(), fixture.caller.tenant);

        let placed = fixture.placer.placed.lock().clone();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].operation, operation);
        assert_eq!(
            placed[0].build_key().map(|key| key.as_str()),
            Some(keys.frozen.as_str())
        );
        let workload: internal::NodeWorkload = serde_json::from_slice(&placed[0].workload).unwrap();
        assert_eq!(workload.network.adapter_profile_version, 2);
        let internal::NodeStart::NodeRestoreStartupRegistered(start) = workload.start else {
            panic!("not a startup restore");
        };
        assert_eq!(start.source.ready.unwrap().artifact_id, checkpoint(2));
        let warm = start.warm.unwrap();
        assert_eq!(warm.key, keys.frozen);
        assert_eq!(warm.frozen, Some(true));
        assert_eq!(warm.network_open, Some(true));

        // A key the source does not resolve to now builds nothing.
        let stale = fixture
            .boundary
            .create_stock(
                &fixture.caller,
                OperationId::new_create(),
                &source.source,
                &restore_key(&checkpoint(1), 1, Some(&wide)),
            )
            .await
            .unwrap_err();
        assert_eq!(
            stale.public_code(OperationKind::Other),
            PublicCode::LifecycleConflict
        );
        assert_eq!(fixture.placer.placed.lock().len(), 1);
    }

    #[tokio::test]
    async fn a_build_whose_start_restores_another_checkpoint_than_its_key_is_refused() {
        let source = restore_profile(None);
        let fixture = fixture(vec![source.clone()]);
        let class: public::SandboxClass =
            serde_json::from_value(json!("latency_sensitive")).unwrap();
        let limits = fixture.boundary.limits(&class, 2, None).unwrap();
        let start = internal::NodeStart::NodeRestoreStartupRegistered(
            internal::NodeRestoreStartupRegistered {
                source: internal::AuthorizedArtifactDescriptor {
                    ready: Some(internal::ReadyArtifactDescriptor {
                        artifact_id: checkpoint(1),
                        ..internal::ReadyArtifactDescriptor::default()
                    }),
                    ..internal::AuthorizedArtifactDescriptor::default()
                },
                ..internal::NodeRestoreStartupRegistered::default()
            },
        );
        let spec = |key: String| internal::NodeWarmSpec {
            key,
            frozen: Some(false),
            network_open: Some(false),
        };
        let check = |key: String| {
            fixture.boundary.check_restored_stock(
                &start,
                &spec(key),
                &class,
                &limits,
                Some(&unread(&source)),
                &default_network(),
            )
        };
        let own = restore_key(&checkpoint(1), 1, None);
        check(own.clone()).unwrap();
        check(frozen_of(&own)).unwrap();
        let other = check(restore_key(&checkpoint(2), 1, None)).unwrap_err();
        assert_eq!(
            other.public_code(OperationKind::Other),
            PublicCode::LifecycleConflict
        );
    }

    #[tokio::test]
    async fn a_startup_restore_takes_stock_of_the_checkpoint_it_restores() {
        let source = restore_profile(None);
        let fixture = fixture(vec![source.clone()]);
        fixture.transport.answer(
            STORE,
            "GET",
            PREPARED,
            200,
            version(&[(1, 1, class("t2"), true)]),
        );
        let running = restore_key(&checkpoint(1), 1, None);
        fixture.placer.holds(node_key(), &[(&running, 1, 0)]);
        let taken = SandboxId::create_attempt(
            fixture.caller.tenant,
            OperationId::new_create(),
            InstanceId::from_uuid(instance()),
            NodeTag::parse("node0001").unwrap(),
        );
        fixture.transport.answer(
            NODE,
            "POST",
            TAKE,
            200,
            json!({"outcome": "taken",
                "sandbox": record(&taken.to_string(), "nodea", instance()), "error": null}),
        );
        let mut request = startup_restore();
        request["mounts"] = json!([{"name": "vol", "guest_path": "/vol",
            "source": {"kind": "provider", "provider": "fs", "volume": "v1",
                "access": "exclusive"},
            "snapshot_policy": "excluded"}]);
        request["live_fs"] = json!({"delivery": "nfs", "capture": "detach_on_pause"});

        let sandbox = fixture
            .boundary
            .create(&fixture.caller, create(request))
            .await
            .unwrap();
        assert_eq!(sandbox.served_from, Some(public::ServedFrom::Warm));
        assert_eq!(sandbox.sandbox_id, taken.to_string());
        let take = fixture.transport.last_body(NODE, "POST", TAKE).unwrap();
        assert_eq!(take["key"], json!(running));
        assert_eq!(
            take["resources"]["vcpus"],
            json!(2),
            "the checkpoint's size"
        );
        assert_eq!(
            take["mounts"].as_array().map(Vec::len),
            Some(1),
            "the take carries the create's volume"
        );
        assert!(take["live_fs"].is_object());
        assert!(
            fixture.placer.placed.lock().is_empty(),
            "a take places nothing before it answers"
        );
        // The profile keeps two and held one: the take's replacement is built at once, under the
        // operation that follows the take's.
        for _ in 0..200 {
            if !fixture.placer.placed.lock().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let placed = fixture.placer.placed.lock().clone();
        assert_eq!(placed.len(), 1, "one replacement");
        assert_eq!(
            *fixture.placer.answers.lock(),
            [(node_key(), TakeAnswer::Taken, 0)],
            "the take is counted before its replacement is placed"
        );
        let operation =
            OperationId::from_uuid(Uuid::parse(take["operation_id"].as_str().unwrap()).unwrap());
        assert_eq!(placed[0].operation, OperationId::warm_refill(operation, 0));
        assert_eq!(
            placed[0].build_key().map(|key| key.as_str()),
            Some(running.as_str())
        );
    }

    #[tokio::test]
    async fn a_take_of_a_profile_whose_stock_is_whole_without_it_builds_nothing() {
        let mut source = restore_profile(None);
        source.count = 1;
        let fixture = fixture(vec![source]);
        fixture.transport.answer(
            STORE,
            "GET",
            PREPARED,
            200,
            version(&[(1, 1, class("t2"), true)]),
        );
        let running = restore_key(&checkpoint(1), 1, None);
        fixture.placer.holds(node_key(), &[(&running, 1, 1)]);
        let taken = SandboxId::create_attempt(
            fixture.caller.tenant,
            OperationId::new_create(),
            InstanceId::from_uuid(instance()),
            NodeTag::parse("node0001").unwrap(),
        );
        fixture.transport.answer(
            NODE,
            "POST",
            TAKE,
            200,
            json!({"outcome": "taken",
                "sandbox": record(&taken.to_string(), "nodea", instance()), "error": null}),
        );
        fixture
            .boundary
            .create(&fixture.caller, create(startup_restore()))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(fixture.placer.placed.lock().is_empty());
    }

    /// A cell whose node reports one running and one frozen sandbox of the stock a startup
    /// restore takes.
    fn stocked() -> Fixture {
        let fixture = fixture(vec![restore_profile(None)]);
        fixture.transport.answer(
            STORE,
            "GET",
            PREPARED,
            200,
            version(&[(1, 1, class("t2"), true)]),
        );
        let running = restore_key(&checkpoint(1), 1, None);
        fixture.placer.holds(
            node_key(),
            &[(&running, 1, 0), (&frozen_of(&running), 1, 0)],
        );
        fixture
    }

    /// `count` nodes that report `ready` running sandboxes each of the stock a startup restore
    /// takes.
    fn stocked_cell(count: usize, ready: u64) -> Fixture {
        let mut source = restore_profile(None);
        // Its takes leave it short of nothing: no replacement is built beside them.
        source.count = 1;
        let fixture = fixture_of(vec![source], count);
        fixture.transport.answer(
            STORE,
            "GET",
            PREPARED,
            200,
            version(&[(1, 1, class("t2"), true)]),
        );
        let running = restore_key(&checkpoint(1), 1, None);
        for n in 0..count {
            fixture
                .placer
                .holds(node_key_of(n), &[(&running, ready, 9)]);
        }
        fixture
    }

    impl Fixture {
        async fn create(&self) -> crate::error::Result<public::Sandbox> {
            self.boundary
                .create(&self.caller, create(startup_restore()))
                .await
        }

        /// How many takes each of `count` nodes was asked for.
        fn asked(&self, count: usize) -> Vec<usize> {
            (0..count)
                .map(|n| self.transport.count(&origin_of(n), "POST", TAKE))
                .collect()
        }

        /// The node `n` hands over a sandbox to every take.
        fn hands_over(&self, n: usize) -> SandboxId {
            let taken = SandboxId::create_attempt(
                self.caller.tenant,
                OperationId::new_create(),
                InstanceId::from_uuid(instance_of(n)),
                NodeTag::parse(&format!("node{:04}", n + 1)).unwrap(),
            );
            self.hands_over_a(n, taken, |_| {});
            taken
        }

        /// The node `n` hands over `taken` to every take, in a record that `change` changed.
        fn hands_over_a(
            &self,
            n: usize,
            taken: SandboxId,
            change: impl FnOnce(&mut internal::NodeSandboxRecord),
        ) {
            let node = node_key_of(n);
            let mut record = record(&taken.to_string(), node.node_id.as_str(), instance_of(n));
            change(&mut record);
            self.transport.answer(
                &origin_of(n),
                "POST",
                TAKE,
                200,
                json!({"outcome": "taken", "sandbox": record, "error": null}),
            );
        }

        fn has_none(&self, n: usize) {
            self.transport.answer(
                &origin_of(n),
                "POST",
                TAKE,
                200,
                json!({"outcome": "no_warm", "sandbox": null, "error": null}),
            );
        }
    }

    /// The create went on as one of its own after a take whose answer it did not use: one node
    /// was asked for stock, once, and no replacement is built.
    async fn goes_on_alone(fixture: &Fixture) -> SandboxId {
        let served = fixture.create().await.unwrap();
        assert_eq!(served.served_from, Some(public::ServedFrom::Snapshot));
        let take = fixture.transport.last_body(NODE, "POST", TAKE).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let placed = fixture.placer.placed.lock().clone();
        assert_eq!(placed.len(), 1, "the create alone");
        assert_ne!(
            take["operation_id"],
            json!(placed[0].operation.uuid()),
            "an operation of its own"
        );
        assert_eq!(fixture.transport.count(NODE, "POST", TAKE), 1);
        SandboxId::parse(&served.sandbox_id).unwrap()
    }

    #[tokio::test]
    async fn a_take_answered_with_a_sandbox_of_another_leaves_it_alone() {
        let tag = |tag: &str| NodeTag::parse(tag).unwrap();
        let other = TenantId::parse("tenant02").unwrap();
        for foreign in [
            SandboxId::new(other, 1, tag("node0001")),
            SandboxId::new(TenantId::parse(TENANT).unwrap(), 1, tag("node0002")),
        ] {
            let fixture = stocked();
            // Its record claims to be the caller's.
            fixture.hands_over_a(0, foreign, |_| {});
            let created = goes_on_alone(&fixture).await;
            assert_ne!(created, foreign);
            assert_eq!(fixture.placer.killed.sandboxes(), []);
        }
        // Nor does a text that names no sandbox.
        let fixture = stocked();
        let taken = idle_sandbox(&fixture);
        fixture.hands_over_a(0, taken, |r| r.sandbox_id = "a-sandbox".to_owned());
        assert_ne!(goes_on_alone(&fixture).await, taken);
        assert_eq!(fixture.placer.killed.sandboxes(), []);
    }

    #[tokio::test]
    async fn a_taken_sandbox_whose_record_is_of_no_use_is_killed_and_the_create_goes_on() {
        type Change = fn(&mut internal::NodeSandboxRecord);
        let changes: [Change; 4] = [
            |r| r.state = internal::NodeSandboxLifecycle::PausedLocalReady,
            |r| r.warm_key = Some("k1".to_owned()),
            |r| r.tenant_id = "tenant02".to_owned(),
            |r| r.execution_id = None,
        ];
        for change in changes {
            let fixture = stocked();
            let taken = idle_sandbox(&fixture);
            fixture.hands_over_a(0, taken, change);
            let created = goes_on_alone(&fixture).await;
            assert_ne!(created, taken);
            assert_eq!(fixture.placer.killed.sandboxes(), [taken], "killed once");
        }
    }

    #[tokio::test]
    async fn a_tenant_revoked_while_its_create_ran_gets_no_ticket() {
        // Of a take, and of a placed create.
        for stock in [true, false] {
            let fixture = stocked();
            let taken = stock.then(|| fixture.hands_over(0));
            if !stock {
                fixture
                    .transport
                    .refuse(NODE, "POST", TAKE, 409, "no_warm", false);
            }
            let mut tables = Tables::default();
            tables.revoked.insert(fixture.caller.tenant);
            fixture.auth.install(tables);
            let error = fixture.create().await.unwrap_err();
            assert_eq!(
                error.public_code(OperationKind::Create),
                PublicCode::Forbidden
            );
            let killed = fixture.placer.killed.sandboxes();
            assert_eq!(killed.len(), 1);
            assert!(taken.is_none_or(|taken| killed == [taken]));
        }
    }

    #[tokio::test]
    async fn takes_of_one_instant_ask_a_node_each() {
        let fixture = stocked_cell(4, 1);
        let held: std::collections::BTreeSet<String> =
            (0..4).map(|n| fixture.hands_over(n).to_string()).collect();
        let created = tokio::join!(
            fixture.create(),
            fixture.create(),
            fixture.create(),
            fixture.create(),
            fixture.create()
        );
        let served: Vec<_> = <[_; 5]>::from(created)
            .into_iter()
            .flatten()
            .filter(|sandbox| sandbox.served_from == Some(public::ServedFrom::Warm))
            .map(|sandbox| sandbox.sandbox_id)
            .collect();
        assert_eq!(served.len(), 4);
        assert_eq!(
            served
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>(),
            held
        );
        assert_eq!(fixture.asked(4), [1, 1, 1, 1]);
        assert_eq!(fixture.placer.placed.lock().len(), 1, "the fifth is placed");
    }

    #[tokio::test]
    async fn a_take_asks_three_nodes_and_none_twice_until_they_report() {
        let fixture = stocked_cell(5, 9);
        (0..5).for_each(|n| fixture.has_none(n));
        let _ = fixture.create().await;
        let asked = fixture.asked(5);
        assert_eq!(asked.iter().sum::<usize>(), 3, "{asked:?}");
        assert!(asked.iter().all(|asks| *asks <= 1), "{asked:?}");
        // What it learned holds for the next takes: two nodes are left to ask, then none.
        let _ = fixture.create().await;
        assert_eq!(fixture.asked(5), [1; 5]);
        let _ = fixture.create().await;
        assert_eq!(fixture.asked(5), [1; 5]);
        assert_eq!(fixture.placer.placed.lock().len(), 3);
        // One that reports is asked again.
        let running = restore_key(&checkpoint(1), 1, None);
        fixture.placer.holds(node_key_of(2), &[(&running, 9, 9)]);
        fixture.hands_over(2);
        let served = fixture.create().await.unwrap();
        assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
        assert_eq!(fixture.asked(5), [1, 1, 2, 1, 1]);
    }

    #[tokio::test]
    async fn holders_that_left_the_node_table_do_not_end_a_take() {
        let fixture = stocked_cell(1, 1);
        fixture.hands_over(0);
        let running = restore_key(&checkpoint(1), 1, None);
        // More of them than a take asks, all better than the one that is left.
        for n in 1..6 {
            fixture.placer.holds(node_key_of(n), &[(&running, 1, 0)]);
        }
        fixture.placer.faults.weigh(
            &node_key(),
            agentrun_scheduling::Answer::TakeFault,
            &[],
            0,
            UnixMs(1),
        );
        let served = fixture.create().await.unwrap();
        assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
        let answers = fixture.placer.answers();
        assert_eq!(answers.len(), 6);
        assert_eq!(answers[5], (node_key(), TakeAnswer::Taken));
        assert!(
            answers[..5]
                .iter()
                .all(|(_, said)| *said == TakeAnswer::NotSent)
        );
    }

    #[tokio::test]
    async fn what_a_node_answers_is_told_of_the_stock_and_of_the_node() {
        let said = |answers: &str, status| {
            let body = json!({"code": answers, "message": "", "retryable": false,
                "request_id": instance()});
            async move {
                let fixture = stocked_cell(1, 9);
                fixture.transport.answer(NODE, "POST", TAKE, status, body);
                let _ = fixture.create().await;
                fixture.placer.answers()
            }
        };
        for (code, status, told) in [
            ("no_warm", 409, TakeAnswer::NoneLeft),
            ("capacity_unavailable", 503, TakeAnswer::Busy),
            ("internal", 500, TakeAnswer::Fault),
            ("snapshot_not_ready", 409, TakeAnswer::Refused),
        ] {
            assert_eq!(said(code, status).await, [(node_key(), told)], "{code}");
        }
        // A take that was lost makes the next ones pass the node over.
        let fixture = stocked_cell(1, 9);
        fixture.transport.lose(NODE, "POST", TAKE);
        let _ = fixture.create().await;
        let _ = fixture.create().await;
        assert_eq!(fixture.asked(1), [1]);
        assert_eq!(
            fixture.placer.answers(),
            [(node_key(), TakeAnswer::Unanswered)]
        );
    }

    fn idle_sandbox(fixture: &Fixture) -> SandboxId {
        SandboxId::create_attempt(
            fixture.caller.tenant,
            OperationId::new_create(),
            InstanceId::from_uuid(instance()),
            NodeTag::parse("node0001").unwrap(),
        )
    }

    #[tokio::test]
    async fn a_create_of_a_full_tenant_is_refused_before_it_is_charged() {
        let mut fixture = fixture(Vec::new());
        fixture.has_latest(BOOT_LATEST, version(&[]));
        // The counter would refuse this tenant too, so the text tells who was asked first.
        let counted = Arc::make_mut(&mut fixture.caller.policy);
        counted.quota_mode = internal::QuotaMode::Approx;
        (counted.quota_limit, counted.quota_margin) = (0, 0);
        let boot = || json!({"source": {"kind": "boot", "template": BOOT_TEMPLATE}});

        *fixture.placer.full.lock() = Some(Reason::QuotaExceeded);
        let refused = fixture.create_of(boot()).await.unwrap_err();
        assert!(refused.to_string().contains("running limit"), "{refused}");
        *fixture.placer.full.lock() = None;
        let refused = fixture.create_of(boot()).await.unwrap_err();
        assert!(refused.to_string().contains("its quota"), "{refused}");
        assert!(fixture.placer.placed.lock().is_empty());
    }

    const LIST: &str = "/internal/v1/warm:list";
    const KILL: &str = "/internal/v1/warm:kill";

    /// A sandbox of `tenant` on the node `n`.
    fn sandbox_on(n: usize, tenant: &str) -> SandboxId {
        SandboxId::create_attempt(
            TenantId::parse(tenant).unwrap(),
            OperationId::new_create(),
            InstanceId::from_uuid(instance_of(n)),
            NodeTag::parse(&format!("node{:04}", n + 1)).unwrap(),
        )
    }

    /// The node `n` lists `count` idle sandboxes.
    fn lists(fixture: &Fixture, n: usize, count: usize) {
        let sandboxes: Vec<_> = (0..count)
            .map(|_| {
                json!({"sandbox_id": sandbox_on(n, TENANT), "ready_age_secs": 9,
                       "held_for_offer": false})
            })
            .collect();
        fixture.transport.answer(
            &origin_of(n),
            "POST",
            LIST,
            200,
            json!({"sandboxes": sandboxes, "truncated": false}),
        );
    }

    async fn listed(fixture: &Fixture) -> internal::WarmStockList {
        fixture
            .boundary
            .list_stock(&fixture.caller, &restore_key(&checkpoint(1), 1, None))
            .await
            .unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_of_stock_waits_two_seconds_for_a_silent_node_and_says_it_misses_some() {
        let fixture = stocked_cell(10, 1);
        for n in 0..10 {
            lists(&fixture, n, 1);
        }
        assert!(!listed(&fixture).await.truncated);

        fixture
            .transport
            .slow(&origin_of(3), Duration::from_secs(60));
        let began = tokio::time::Instant::now();
        let list = listed(&fixture).await;
        assert_eq!(began.elapsed(), Duration::from_secs(2));
        assert!(list.truncated);
        let mut nodes: Vec<&str> = list.sandboxes.iter().map(|s| s.node.as_str()).collect();
        nodes.sort_unstable();
        let answered: Vec<String> = (0..10)
            .filter(|n| *n != 3)
            .map(|n| node_key_of(n).node_id.to_string())
            .collect();
        assert_eq!(nodes, answered);
    }

    #[tokio::test]
    async fn a_list_of_more_stock_than_it_names_says_so() {
        let fixture = stocked_cell(2, 700);
        lists(&fixture, 0, 512);
        lists(&fixture, 1, 512);
        let list = listed(&fixture).await;
        assert_eq!((list.sandboxes.len(), list.truncated), (1_024, false));
        lists(&fixture, 1, 513);
        let list = listed(&fixture).await;
        assert_eq!((list.sandboxes.len(), list.truncated), (1_024, true));
    }

    #[tokio::test(start_paused = true)]
    async fn kills_run_side_by_side_and_answer_in_the_order_asked() {
        let fixture = stocked_cell(16, 1);
        let outcome = |n| match n {
            1 => "taken",
            _ => "killed",
        };
        for n in 0..16 {
            fixture.transport.answer(
                &origin_of(n),
                "POST",
                KILL,
                200,
                json!({"outcome": outcome(n), "sandbox": null}),
            );
        }
        fixture.transport.lose(&origin_of(2), "POST", KILL);
        fixture.transport.delay(Duration::from_millis(20));
        let mut ids: Vec<String> = (0..16).map(|n| sandbox_on(n, TENANT).to_string()).collect();
        // Another tenant's: no node is asked.
        ids.push(sandbox_on(0, "tenant02").to_string());

        let began = tokio::time::Instant::now();
        let killed = fixture
            .boundary
            .kill_stock(&fixture.caller, &ids)
            .await
            .unwrap();
        assert_eq!(began.elapsed(), Duration::from_millis(40));
        let named: Vec<&String> = killed.results.iter().map(|r| &r.sandbox_id).collect();
        assert_eq!(named, ids.iter().collect::<Vec<_>>());
        for (n, result) in killed.results.iter().enumerate() {
            let expected = match n {
                1 => internal::WarmStockKillOutcome::Taken,
                2 => internal::WarmStockKillOutcome::Unavailable,
                16 => internal::WarmStockKillOutcome::NotFound,
                _ => internal::WarmStockKillOutcome::Killed,
            };
            assert_eq!(result.outcome, expected, "{n}");
        }
        assert_eq!(fixture.transport.count(&origin_of(0), "POST", KILL), 1);
    }

    #[tokio::test]
    async fn a_create_with_no_stock_in_view_is_served_by_an_offer_of_it() {
        let fixture = fixture(vec![restore_profile(None)]);
        fixture.transport.answer(
            STORE,
            "GET",
            PREPARED,
            200,
            with_start(version(&[(1, 1, class("t2"), true)]), 30, None),
        );
        let running = restore_key(&checkpoint(1), 1, None);
        let idle = idle_sandbox(&fixture);
        *fixture.placer.offered.lock() = Some(idle);
        let mut request = startup_restore();
        request["env"] = json!({"A": "1"});
        request["restart_application"] = json!(true);
        request["memory_guard"] = json!({"early_kill": false});
        request["idle_reclaim"] = json!({"after_secs": 60});
        let sandbox = fixture
            .boundary
            .create(&fixture.caller, create(request))
            .await
            .unwrap();
        assert_eq!(sandbox.served_from, Some(public::ServedFrom::Warm));
        assert_eq!(sandbox.sandbox_id, idle.to_string());
        assert_eq!(fixture.transport.count(NODE, "POST", TAKE), 0);

        // The step held all a take of the running key says, but its node and its time.
        let placed = fixture.placer.placed.lock()[0].clone();
        let stock = placed.stock().unwrap();
        assert_eq!(stock.key.as_str(), running);
        let take: internal::NodeTakeRequest = serde_json::from_slice(&stock.take).unwrap();
        assert_eq!(take.key, running);
        assert_eq!(take.operation_id, placed.operation.uuid());
        assert_eq!(take.tenant_id, TENANT);
        assert!(take.env.is_some());
        // What the guest does is no part of the key that names the stock.
        assert_eq!(take.memory_guard.map(|guard| guard.early_kill), Some(false));
        assert_eq!(take.idle_reclaim.map(|idle| idle.after_secs), Some(60));
        assert_eq!(take.expected_instance, None);
        assert_eq!(take.budget_ms, None);

        // The profile keeps two and one went: a replacement is built.
        for _ in 0..200 {
            if fixture.placer.placed.lock().len() > 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let built = fixture.placer.placed.lock()[1].clone();
        assert_eq!(
            built.build_key().map(|key| key.as_str()),
            Some(running.as_str())
        );
    }

    #[tokio::test]
    async fn a_forbidden_take_ends_the_create_with_its_error() {
        let fixture = stocked();
        fixture.transport.answer(
            NODE,
            "POST",
            TAKE,
            403,
            json!({"code": "forbidden", "message": "not this tenant's", "retryable": false,
                "request_id": instance()}),
        );
        let error = fixture
            .boundary
            .create(&fixture.caller, create(startup_restore()))
            .await
            .unwrap_err();
        assert_eq!(
            error.public_code(agentrun_error::OperationKind::Create),
            PublicCode::Forbidden
        );
        assert_eq!(fixture.transport.count(NODE, "POST", TAKE), 1);
        assert!(fixture.placer.placed.lock().is_empty());
    }

    #[tokio::test]
    async fn a_create_after_an_unanswered_take_keeps_its_sandbox_and_the_taken_one_is_killed() {
        let fixture = stocked();
        fixture.transport.lose(NODE, "POST", TAKE);
        // The create lands on the node that may hold the taken sandbox.
        let sandbox = fixture
            .boundary
            .create(&fixture.caller, create(startup_restore()))
            .await;
        assert_eq!(
            fixture.transport.count(NODE, "POST", TAKE),
            1,
            "an unanswered take is not sent again, for the other tier neither"
        );
        let take = fixture.transport.last_body(NODE, "POST", TAKE).unwrap();
        let take =
            OperationId::from_uuid(Uuid::parse(take["operation_id"].as_str().unwrap()).unwrap());
        let placed = fixture.placer.placed.lock().clone();
        assert_eq!(placed.len(), 1);
        assert_ne!(placed[0].operation, take, "an operation of its own");

        // The node says what the take's operation took: that sandbox alone is killed.
        let taken = SandboxId::create_attempt(
            fixture.caller.tenant,
            take,
            InstanceId::from_uuid(instance()),
            NodeTag::parse("node0001").unwrap(),
        );
        let disposition = format!("/internal/v1/operations/{}/disposition", take.uuid());
        fixture.transport.answer(
            NODE,
            "GET",
            &disposition,
            200,
            json!({"operation_id": take.uuid(), "disposition": "applied", "phase": "applied",
                "sandbox": record(&taken.to_string(), "nodea", instance()),
                "execution_id": null, "pause_sealed": null, "fork_source_sealed": null,
                "checkpoint_failure": null, "error": null, "template_published": null,
                "updated_at": 5}),
        );
        let kill = |sandbox: &str| format!("/internal/v1/sandboxes/{sandbox}:kill");
        let killed = kill(&taken.to_string());
        let mut ended = record(&taken.to_string(), "nodea", instance());
        ended.state = internal::NodeSandboxLifecycle::TerminalLocal;
        fixture
            .transport
            .answer(NODE, "POST", &killed, 200, json!(ended));
        for _ in 0..400 {
            if fixture.transport.count(NODE, "POST", &killed) > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(fixture.transport.count(NODE, "POST", &killed), 1);
        let own = kill(&sandbox.unwrap().sandbox_id);
        assert_eq!(fixture.transport.count(NODE, "POST", &own), 0);
    }

    #[tokio::test]
    async fn a_take_that_never_left_goes_on_to_the_next_stock_and_keeps_its_operation() {
        // No script answers the take: no connection stood for it.
        let fixture = stocked();
        let _ = fixture
            .boundary
            .create(&fixture.caller, create(startup_restore()))
            .await;
        assert_eq!(fixture.transport.count(NODE, "POST", TAKE), 2, "both tiers");
        let take = fixture.transport.last_body(NODE, "POST", TAKE).unwrap();
        let placed = fixture.placer.placed.lock().clone();
        assert_eq!(placed.len(), 1);
        assert_eq!(
            take["operation_id"].as_str(),
            Some(placed[0].operation.uuid().to_string().as_str())
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        let disposition = format!(
            "/internal/v1/operations/{}/disposition",
            placed[0].operation.uuid()
        );
        assert_eq!(
            fixture.transport.count(NODE, "GET", &disposition),
            0,
            "nothing to look for"
        );
    }

    const BOOT_TEMPLATE: &str = "tenant01/other";
    const BOOT_LATEST: &str = "/internal/v1/templates/tenant01/other?reader=tenant01";

    fn boot_of(template: &str) -> serde_json::Value {
        json!({"source": {"kind": "boot", "template": template}})
    }

    impl Fixture {
        /// The workload of the `n`th create given to the placement step.
        fn workload(&self, n: usize) -> internal::NodeWorkload {
            let placed = self.placer.placed.lock()[n].clone();
            serde_json::from_slice(&placed.workload).unwrap()
        }

        fn has_latest(&self, path: &str, version: serde_json::Value) {
            self.transport.answer(STORE, "GET", path, 200, version);
        }

        async fn create_of(
            &self,
            request: serde_json::Value,
        ) -> crate::error::Result<public::Sandbox> {
            self.boundary.create(&self.caller, create(request)).await
        }
    }

    #[tokio::test]
    async fn a_create_that_names_no_network_runs_under_its_profile_s_however_it_is_delivered() {
        let mut packet = default_network();
        packet.inspection = public::NetworkInspectionProfile::Packet;
        let profile = profile(
            json!({"kind": "boot", "template": BOOT_TEMPLATE}),
            Some(&packet),
        );
        let fixture = fixture(vec![profile]);
        fixture.has_latest(BOOT_LATEST, version(&[]));
        let mut never = boot_of(BOOT_TEMPLATE);
        never["delivery"] = json!({"warm": "never"});
        let mut env = boot_of(BOOT_TEMPLATE);
        env["env"] = json!({"A": "1"});
        let mut scratch = boot_of(BOOT_TEMPLATE);
        scratch["mounts"] = json!([{"name": "data", "guest_path": "/data",
            "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
            "snapshot_policy": "excluded"}]);
        let mut limits = boot_of(BOOT_TEMPLATE);
        limits["limits"] = json!({"disk": {"bytes_per_sec": 1_048_576}});
        let mut resizable = boot_of(BOOT_TEMPLATE);
        resizable["source"]["vcpus_resize"] = json!({"max_vcpus": 2});
        let same = [
            boot_of(BOOT_TEMPLATE),
            never,
            env,
            scratch,
            limits,
            resizable,
        ];
        for (n, request) in same.into_iter().enumerate() {
            fixture.create_of(request.clone()).await.unwrap();
            assert_eq!(
                fixture.workload(n).network.inspection,
                internal::NetworkInspectionProfile::Packet,
                "{request}"
            );
        }
        // Its own network is the create's, and a source written another way is another source.
        let mut own = boot_of(BOOT_TEMPLATE);
        own["network"] = serde_json::to_value(default_network()).unwrap();
        let mut sized = boot_of(BOOT_TEMPLATE);
        sized["source"]["vcpus"] = json!(1);
        for (n, request) in [own, sized].into_iter().enumerate() {
            fixture.create_of(request.clone()).await.unwrap();
            assert_eq!(
                fixture.workload(6 + n).network.inspection,
                internal::NetworkInspectionProfile::HttpTlsSni,
                "{request}"
            );
        }
    }

    #[test]
    fn a_create_is_covered_by_the_profile_that_starts_the_same() {
        let boot = |id: &str, source: serde_json::Value| {
            let mut kept = profile(source, None);
            kept.id = id.to_owned();
            kept
        };
        let tenant = TenantId::parse(TENANT).unwrap();
        let pinned = boot(
            "pinned",
            json!({"kind": "boot", "template": "tenant01/python@3"}),
        );
        let sized = boot(
            "sized",
            json!({"kind": "boot", "template": TEMPLATE, "vcpus": 1, "mem_mib": 512}),
        );
        let covered = |profiles: Vec<internal::StoreWarmProfile>, request: &serde_json::Value| {
            let mut held = snapshot(2, vec![policy(TENANT, 1, false)]);
            held.warm_templates = profiles
                .iter()
                .map(|profile| internal::WarmTemplateView {
                    tenant_id: TENANT.to_owned(),
                    template: match &profile.source {
                        internal::WarmSource::BootStart(boot) => boot.template.clone(),
                        internal::WarmSource::WarmRestoreStart(restore) => restore.template.clone(),
                    },
                    kind: internal::WarmTemplateKind::Latest,
                    record: serde_json::from_value(version(&[])).unwrap(),
                })
                .collect();
            held.warm_profiles = profiles;
            let fixture = fixture(Vec::new());
            fixture
                .boundary
                .warm
                .as_ref()
                .unwrap()
                .policies
                .install(held);
            let start = started(TEMPLATE);
            fixture
                .boundary
                .covering_profile(tenant, &create(request.clone()), &start)
                .map(|profile| profile.profile.id.clone())
        };
        let latest = boot_of(TEMPLATE);
        // One written another way that starts the same version at the same size.
        assert_eq!(
            covered(vec![pinned.clone()], &latest).as_deref(),
            Some("pinned")
        );
        assert_eq!(
            covered(vec![sized.clone()], &latest).as_deref(),
            Some("sized")
        );
        // The one written the same before it.
        let same = boot("same", json!({"kind": "boot", "template": TEMPLATE}));
        assert_eq!(
            covered(vec![pinned, sized, same], &latest).as_deref(),
            Some("same")
        );
        // Another size is another start.
        let larger = boot(
            "large",
            json!({"kind": "boot", "template": TEMPLATE, "vcpus": 2}),
        );
        assert_eq!(covered(vec![larger], &latest), None);
    }

    #[tokio::test]
    async fn a_take_that_restarts_its_application_has_all_the_time_left_and_a_plain_one_a_share() {
        let budget = |fixture: &Fixture| {
            let take = fixture.transport.last_body(NODE, "POST", TAKE).unwrap();
            take["budget_ms"].as_u64().unwrap()
        };
        let fixture = stocked();
        fixture.has_latest(
            PREPARED,
            with_start(version(&[(1, 1, class("t2"), true)]), 120, None),
        );
        fixture.hands_over(0);
        fixture.create().await.unwrap();
        assert!(budget(&fixture) <= 2_250, "{}", budget(&fixture));

        // The cell's 30 s, the readiness and the grace of a restart.
        let fixture = stocked();
        fixture.has_latest(
            PREPARED,
            with_start(version(&[(1, 1, class("t2"), true)]), 120, None),
        );
        fixture.hands_over(0);
        let mut request = startup_restore();
        request["env"] = json!({"A": "1"});
        request["restart_application"] = json!(true);
        fixture.create_of(request).await.unwrap();
        let asked = budget(&fixture);
        assert!((160_000..=169_000).contains(&asked), "{asked}");
    }

    #[tokio::test]
    async fn the_kind_of_node_of_a_tenant_with_no_policy_here_is_not_guessed() {
        let boundary = stocked().boundary;
        let known = TenantId::parse(TENANT).unwrap();
        assert_eq!(boundary.tenant_virt(known).unwrap(), VirtRequirement::Any);
        let unknown = TenantId::parse("t0b1c2d3").unwrap();
        let refused = boundary.tenant_virt(unknown).unwrap_err();
        assert!(
            agentrun_error::ErrorExt::is_retryable(&refused),
            "{refused}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_create_whose_take_took_time_waits_no_longer_than_its_caller() {
        let fixture = stocked();
        fixture.has_none(0);
        fixture
            .transport
            .delay(std::time::Duration::from_millis(1_500));
        let mut request = startup_restore();
        request["timeout_secs"] = json!(12);
        let began = tokio::time::Instant::now();
        fixture.create_of(request).await.unwrap();
        assert!(fixture.transport.count(NODE, "POST", TAKE) > 0);
        let until = fixture.placer.waited_until.lock().clone();
        assert_eq!(until, [began + std::time::Duration::from_secs(12)]);
        // The node starts nothing that only the caller's lost time would have paid for.
        let place = fixture.placer.placed.lock()[0].clone();
        let left = place.not_after.0 - place.arrival.0;
        assert!(left <= 12_000, "{left} ms from its arrival");
    }

    #[tokio::test]
    async fn frozen_stock_has_the_time_of_the_hook_its_restore_runs() {
        // Stock a boot built, frozen: the take restores it, and so runs the hook.
        let mut kept = profile(json!({"kind": "boot", "template": BOOT_TEMPLATE}), None);
        kept.count = 1;
        kept.frozen_count = Some(1);
        let fixture = fixture(vec![kept.clone()]);
        fixture.has_latest(BOOT_LATEST, with_start(version(&[]), 1, Some(5_000)));
        let keys = fixture
            .boundary
            .profile_keys(&fixture.caller, &unread(&kept))
            .await
            .unwrap();
        fixture
            .placer
            .holds(node_key(), &[(&keys.running, 1, 0), (&keys.frozen, 1, 0)]);
        fixture.has_none(0);
        let _ = fixture.create_of(boot_of(BOOT_TEMPLATE)).await;
        let takes = fixture.transport.bodies(NODE, "POST", TAKE);
        let asked: Vec<(bool, u64)> = takes
            .iter()
            .map(|take| {
                (
                    take["key"] == json!(keys.frozen),
                    take["budget_ms"].as_u64().unwrap(),
                )
            })
            .collect();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(!asked[0].0 && asked[0].1 <= 2_250, "{asked:?}");
        assert!(asked[1].0 && asked[1].1 > 10_000, "{asked:?}");
    }

    /// A take that lost its node's stock costs one sandbox: no other node is asked, and the
    /// create it goes on as finds the room of the charge that came back.
    #[tokio::test]
    async fn a_take_that_lost_its_stock_asks_no_other_node_and_leaves_room_for_the_create() {
        let mut fixture = stocked_cell(3, 1);
        held_to(&mut fixture, 3);
        assert_eq!(fixture.admits(3).await, 3, "the stock of three nodes");
        for n in 0..3 {
            fixture.transport.answer(
                &origin_of(n),
                "POST",
                TAKE,
                200,
                json!({
                    "outcome": "failed",
                    "sandbox": null,
                    "stock": {"sandbox_id": sandbox_on(n, TENANT).to_string(), "ended": true},
                    "error": {"code": "internal", "message": "no mount",
                        "retryable": false, "request_id": instance()},
                }),
            );
        }
        let served = fixture.create().await.unwrap();
        assert_eq!(served.served_from, Some(public::ServedFrom::Snapshot));
        assert_eq!(fixture.asked(3).iter().sum::<usize>(), 1);
        assert_eq!(fixture.admits(1).await, 0, "the create took it");
    }

    #[tokio::test]
    async fn a_restart_that_fails_at_a_node_is_not_tried_at_another() {
        let fixture = stocked_cell(3, 1);
        fixture.has_latest(
            PREPARED,
            with_start(version(&[(1, 1, class("t2"), true)]), 30, None),
        );
        for n in 0..3 {
            fixture.transport.answer(
                &origin_of(n),
                "POST",
                TAKE,
                200,
                json!({"outcome": "rejected", "sandbox": null, "error": null}),
            );
        }
        let mut request = startup_restore();
        request["restart_application"] = json!(true);
        fixture.create_of(request).await.unwrap();
        assert_eq!(fixture.asked(3).iter().sum::<usize>(), 1);
        // A plain take goes on to the next.
        fixture.create().await.unwrap();
        assert!(fixture.asked(3).iter().sum::<usize>() > 2);
    }

    #[tokio::test]
    async fn a_restart_of_a_template_without_an_application_is_refused_before_any_node() {
        let fixture = fixture(Vec::new());
        fixture.has_latest(BOOT_LATEST, version(&[]));
        let mut request = boot_of(BOOT_TEMPLATE);
        request["restart_application"] = json!(true);
        let error = fixture.create_of(request.clone()).await.unwrap_err();
        assert_eq!(
            error.public_code(OperationKind::Create),
            PublicCode::InvalidRequest
        );
        assert!(fixture.placer.placed.lock().is_empty());
        // With one it is a boot like any other.
        let fixture = self::fixture(Vec::new());
        fixture.has_latest(BOOT_LATEST, with_start(version(&[]), 30, None));
        fixture.create_of(request).await.unwrap();
    }

    #[tokio::test]
    async fn a_create_waits_the_cell_s_time_and_what_its_start_needs() {
        let fixture = fixture(Vec::new());
        fixture.has_latest(BOOT_LATEST, with_start(version(&[]), 120, None));
        for (asked, budget) in [
            // The cell's 30 s and the readiness, less the return margin.
            (None, 149_000),
            // Cut to the same.
            (Some(600), 149_000),
            (Some(40), 39_000),
        ] {
            let mut request = boot_of(BOOT_TEMPLATE);
            request["timeout_secs"] = json!(asked);
            if asked.is_none() {
                request.as_object_mut().unwrap().remove("timeout_secs");
            }
            fixture.create_of(request).await.unwrap();
            let n = fixture.placer.placed.lock().len() - 1;
            let given = fixture.workload(n).budget_ms;
            assert!(
                (budget - 1_000..=budget).contains(&given),
                "{asked:?}: {given}"
            );
            let placed = fixture.placer.placed.lock()[n].clone();
            // The cell looks for a node no longer than its own time.
            assert_eq!(placed.queue_until.since(placed.arrival), 30_000);
        }
        let mut none = boot_of(BOOT_TEMPLATE);
        none["timeout_secs"] = json!(0);
        assert!(serde_json::from_value::<public::CreateSandboxRequest>(none.clone()).is_ok());
        let error = fixture.create_of(none).await.unwrap_err();
        assert_eq!(
            error.public_code(OperationKind::Create),
            PublicCode::InvalidRequest
        );
    }

    #[tokio::test]
    async fn stock_is_built_for_a_profile_of_this_replica_alone() {
        let source = restore_profile(None);
        let fixture = fixture(vec![source.clone()]);
        fixture.has_latest(PREPARED, version(&[(1, 1, class("t2"), true)]));
        let running = restore_key(&checkpoint(1), 1, None);
        let other: internal::WarmSource =
            serde_json::from_value(json!({"kind": "boot", "template": BOOT_TEMPLATE})).unwrap();
        let operation = OperationId::new_create();
        let refused = [
            fixture
                .boundary
                .create_stock(&fixture.caller, operation, &other, &running)
                .await
                .map(drop),
            fixture
                .boundary
                .resolve_stock(&fixture.caller, &other)
                .await
                .map(drop),
        ];
        for refused in refused {
            assert_eq!(
                refused.unwrap_err().public_code(OperationKind::Other),
                PublicCode::LifecycleConflict
            );
        }
        assert!(fixture.placer.placed.lock().is_empty());

        // A repeat of a build places nothing more and names the same sandbox.
        let operation = OperationId::new_create();
        let build = || {
            fixture
                .boundary
                .create_stock(&fixture.caller, operation, &source.source, &running)
        };
        let (first, second) = tokio::join!(build(), build());
        let first = first.unwrap();
        assert_eq!(second.unwrap(), first);
        assert_eq!(build().await.unwrap(), first);
        assert_eq!(fixture.placer.placed.lock().len(), 1);
    }

    #[tokio::test]
    async fn a_profile_no_build_could_serve_is_refused() {
        let mut fixture = fixture(Vec::new());
        let mut plan = policy(TENANT, 1, false);
        plan.sandbox_vcpus_max = 8;
        fixture.caller.policy = Arc::new(plan);
        fixture.has_latest(BOOT_LATEST, version(&[]));
        let check = |request: serde_json::Value| {
            let request: public::WarmProfileRequest = serde_json::from_value(request).unwrap();
            let fixture = &fixture;
            async move {
                fixture
                    .boundary
                    .check_profile(&fixture.caller, &request)
                    .await
            }
        };
        let boot = |more: serde_json::Value| {
            let mut source = json!({"kind": "boot", "template": BOOT_TEMPLATE});
            for (name, value) in more.as_object().unwrap() {
                source[name] = value.clone();
            }
            json!({"source": source, "count": 1})
        };
        let with_network = |change: fn(&mut public::NetworkInput)| {
            let mut network = default_network();
            change(&mut network);
            let mut request = boot(json!({}));
            request["network"] = serde_json::to_value(network).unwrap();
            request
        };
        check(boot(json!({}))).await.unwrap();
        check(boot(json!({"vcpus": 8}))).await.unwrap();
        check(with_network(|n| {
            n.inspection = public::NetworkInspectionProfile::Packet
        }))
        .await
        .unwrap();
        let mut frozen = boot(json!({}));
        frozen["frozen_count"] = json!(2);
        for (request, names) in [
            (boot(json!({"template": "base"})), "registered"),
            (boot(json!({"vcpus": 9})), "at most 8 vCPUs"),
            (boot(json!({"mem_mib": 1_u64 << 40})), "MiB"),
            (boot(json!({"vcpus_resize": {"max_vcpus": 4}})), "resizable"),
            (
                boot(json!({"mem_resize": {"mode": "grow", "max_mib": 4_096}})),
                "resizable",
            ),
            (frozen, "frozen_count"),
            (with_network(|n| n.adapter_profile_version = 9), "network"),
            (with_network(|n| n.adapter_profile_version = 2), "network"),
            (
                with_network(|n| {
                    n.dns = serde_json::from_value(json!({"servers": [{"address": "127.0.0.53"}]}))
                        .unwrap();
                }),
                "dns",
            ),
        ] {
            let error = check(request.clone()).await.unwrap_err();
            assert_eq!(
                error.public_code(OperationKind::Other),
                PublicCode::InvalidRequest,
                "{request}"
            );
            let message = error.public_message(OperationKind::Other);
            assert!(message.contains(names), "{request}: {message}");
        }
        // A template the tenant cannot read is none.
        fixture.transport.refuse(
            STORE,
            "GET",
            "/internal/v1/templates/tenant02/private?reader=tenant01",
            404,
            "not_found",
            false,
        );
        let error = check(boot(json!({"template": "tenant02/private"})))
            .await
            .unwrap_err();
        assert_eq!(
            error.public_code(OperationKind::Other),
            PublicCode::NotFound
        );
        // With no quota the tenant's running sandboxes bound its stock.
        assert_eq!(
            fixture.boundary.stock_budget(&fixture.caller),
            u64::from(TenantTerms::default().max_running_sandboxes)
        );
    }

    /// The caller's tenant may run `limit` sandboxes.
    fn held_to(fixture: &mut Fixture, limit: u64) {
        let policy = Arc::make_mut(&mut fixture.caller.policy);
        policy.quota_mode = internal::QuotaMode::Approx;
        (policy.quota_limit, policy.quota_margin) = (limit, 0);
    }

    impl Fixture {
        /// How many of `most` more sandboxes the tenant's quota admits; those stay charged.
        async fn admits(&self, most: usize) -> usize {
            let mut admitted = 0;
            for _ in 0..most {
                let (tenant, policy) = (self.caller.tenant, &self.caller.policy);
                let charge = self.boundary.quota.acquire(tenant, policy, 1).await;
                admitted += usize::from(charge.is_ok());
            }
            admitted
        }

        fn policies(&self) -> &PolicyHolder {
            &self.boundary.warm.as_ref().unwrap().policies
        }

        /// The keys of the takes the node `n` was asked for.
        fn keys_asked(&self, n: usize) -> Vec<String> {
            (self.transport.bodies(&origin_of(n), "POST", TAKE).iter())
                .map(|take| take["key"].as_str().unwrap().to_owned())
                .collect()
        }
    }

    #[tokio::test]
    async fn a_covered_create_has_the_idle_sandbox_and_is_charged_nothing() {
        let mut fixture = stocked_cell(1, 1);
        held_to(&mut fixture, 1);
        let idle = sandbox_on(0, TENANT);
        fixture.hands_over_a(0, idle, |record| {
            record.application_start = Some(internal::ApplicationStart::Restored);
        });
        let served = fixture.create().await.unwrap();
        assert_eq!(served.sandbox_id, idle.to_string());
        assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
        let started = served.application_start;
        assert_eq!(started, Some(public::ApplicationStart::Restored));
        assert!(
            served
                .connect_ticket
                .is_some_and(|ticket| !ticket.is_empty())
        );

        assert_eq!(fixture.asked(1), [1]);
        let take = fixture.transport.last_body(NODE, "POST", TAKE).unwrap();
        assert_eq!(take["tenant_id"], TENANT);
        assert_eq!(take["key"], json!(restore_key(&checkpoint(1), 1, None)));
        let size = json!({"vcpus": 2, "mem_mib": 1_024, "disk_mib": 1_024});
        assert_eq!(take["resources"], size, "the version's own size");
        assert!(fixture.placer.placed.lock().is_empty());
        // The next request about it turns to its node.
        let owner = &fixture.boundary.owner;
        let hinted = owner.hinted(fixture.caller.tenant, &idle).await.unwrap();
        assert_eq!(hinted.unwrap().node.node_id, node_key().node_id);
        // The sandbox holds the charge of its build.
        assert_eq!(fixture.admits(2).await, 1);
    }

    #[tokio::test]
    async fn a_take_that_finds_nothing_costs_the_create_nothing_but_its_time() {
        for answered in [true, false] {
            let mut fixture = stocked_cell(1, 1);
            held_to(&mut fixture, 2);
            match answered {
                true => fixture.has_none(0),
                false => fixture.transport.lose(NODE, "POST", TAKE),
            }
            let served = fixture.create().await.unwrap();
            assert_eq!(served.served_from, Some(public::ServedFrom::Snapshot));
            let placed = fixture.placer.placed.lock().clone();
            assert_eq!(placed.len(), 1);
            let take = fixture.transport.last_body(NODE, "POST", TAKE).unwrap();
            // Where the take may have a sandbox, the create is another operation.
            let same = take["operation_id"] == json!(placed[0].operation.uuid());
            assert_eq!(same, answered);
            assert_eq!(fixture.transport.count(STORE, "GET", PREPARED), 1);
            assert_eq!(fixture.admits(2).await, 1);
        }
    }

    /// Policy, names and inspection are bound to the sandbox as it is taken, so one stock serves
    /// them all; what the guest sees of its network is in its memory.
    #[tokio::test]
    async fn a_take_is_sent_for_any_policy_and_for_the_source_of_the_stock_alone() {
        let fixture = fixture(vec![restore_profile(None)]);
        let both = version(&[(1, 1, class("t2"), true), (2, 2, class("t2"), true)]);
        fixture.has_latest(PREPARED, both);
        fixture.has_latest(BOOT_LATEST, version(&[]));
        // No node reports any.
        fixture.create().await.unwrap();
        assert_eq!(fixture.asked(1), [0]);

        let running = restore_key(&checkpoint(1), 1, None);
        fixture.placer.holds(node_key(), &[(&running, 9, 9)]);
        fixture.hands_over(0);
        let under = |change: fn(&mut public::NetworkInput)| {
            let mut network = default_network();
            change(&mut network);
            let mut request = startup_restore();
            request["network"] = serde_json::to_value(network).unwrap();
            request
        };
        let closed = under(|network| {
            network.inspection = public::NetworkInspectionProfile::Packet;
            network.dns =
                serde_json::from_value(json!({"servers": [{"address": "192.0.2.53"}]})).unwrap();
            network.policy = serde_json::from_value(json!({
                "restrictions": [], "inline": {"allow": {"mode": "none"}, "deny": []}
            }))
            .unwrap();
        });
        let served = fixture.create_of(closed).await.unwrap();
        assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
        assert_eq!(fixture.keys_asked(0), [running]);

        let mut never = startup_restore();
        never["delivery"] = json!({"warm": "never"});
        for (request, from) in [
            (boot_of(BOOT_TEMPLATE), public::ServedFrom::Template),
            (boot_of("base"), public::ServedFrom::Template),
            (never, public::ServedFrom::Snapshot),
        ] {
            let served = fixture.create_of(request.clone()).await.unwrap();
            assert_eq!(served.served_from, Some(from), "{request}");
        }
        assert_eq!(fixture.asked(1), [1]);
    }

    /// A guest keeps the network it was made with, so its shape is a part of what stock serves.
    #[tokio::test]
    async fn stock_of_another_guest_network_serves_no_create() {
        for (adapter, from, takes) in [
            (2, public::ServedFrom::Snapshot, 0),
            (1, public::ServedFrom::Warm, 1),
        ] {
            let fixture = fixture(vec![restore_profile(None)]);
            fixture.has_latest(PREPARED, version(&[(1, 1, class("t2"), true)]));
            let held = restore_key(&checkpoint(1), adapter, None);
            fixture.placer.holds(node_key(), &[(&held, 9, 9)]);
            fixture.hands_over(0);
            let served = fixture.create().await.unwrap();
            assert_eq!(served.served_from, Some(from), "{adapter}");
            assert_eq!(fixture.asked(1), [takes], "{adapter}");
        }
    }

    #[tokio::test]
    async fn a_miss_of_running_stock_asks_for_the_frozen_under_the_same_operation() {
        let fixture = stocked();
        let none = json!({"outcome": "no_warm", "sandbox": null, "error": null});
        fixture.transport.answer_once(NODE, "POST", TAKE, 200, none);
        let idle = fixture.hands_over(0);
        let served = fixture.create().await.unwrap();
        assert_eq!(served.sandbox_id, idle.to_string());
        let running = restore_key(&checkpoint(1), 1, None);
        let frozen = frozen_of(&running);
        assert_eq!(fixture.keys_asked(0), [running, frozen]);
        let takes = fixture.transport.bodies(NODE, "POST", TAKE);
        assert_eq!(takes[0]["operation_id"], takes[1]["operation_id"]);
        let budget = |at: usize| takes[at]["budget_ms"].as_u64().unwrap();
        assert!(budget(1) <= budget(0), "no more than was left");
    }

    /// A node of the cell that restores the checkpoint and holds `held` of 4 mounts of each of
    /// `providers`.
    fn serving(n: usize, providers: &[&str], held: u32) -> Arc<agentrun_scheduling::NodeSnapshot> {
        use agentrun_scheduling::{MountProvider, NodeSnapshot, NodeTraits, ResourceVector};
        let traits = NodeTraits {
            cpu_templates: vec!["t2".to_owned()],
            restore_formats: vec![agentrun_scheduling::RestoreFormat {
                family: "fc".to_owned(),
                revision: 1,
            }],
            agent_wire_majors: vec![1],
            mounts: (providers.iter())
                .map(|name| MountProvider {
                    name: (*name).to_owned(),
                    max_mounts: 4,
                    withdrawn: false,
                })
                .collect(),
            ..NodeTraits::default()
        };
        let tag = NodeTag::parse(&format!("node{:04}", n + 1)).unwrap();
        let room = ResourceVector::default();
        Arc::new(NodeSnapshot {
            mounts_held: vec![held; providers.len()],
            ..NodeSnapshot::open(node_key_of(n), tag, Arc::new(traits), room)
        })
    }

    #[tokio::test]
    async fn a_take_with_volumes_passes_the_nodes_that_cannot_mount_them() {
        let fixture = stocked_cell(4, 9);
        let facts = [
            serving(0, &[], 0),
            serving(1, &["fs"], 4),
            serving(2, &["fs", "nas"], 0),
            serving(3, &["nas"], 0),
        ];
        *fixture.placer.facts.lock() = facts.into_iter().collect();
        for n in 0..4 {
            fixture.hands_over(n);
        }
        let mut request = startup_restore();
        request["mounts"] = json!([{"name": "vol", "guest_path": "/vol",
            "source": {"kind": "provider", "provider": "fs", "volume": "v1", "subpath": "a/b",
                "access": "read_only"},
            "snapshot_policy": "excluded"}]);
        request["live_fs"] = json!({"delivery": "nfs", "capture": "detach_on_pause"});
        for _ in 0..4 {
            let served = fixture.create_of(request.clone()).await.unwrap();
            assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
        }
        assert_eq!(fixture.asked(4), [0, 0, 4, 0]);
        let take = fixture.transport.last_body(&origin_of(2), "POST", TAKE);
        let take = take.unwrap();
        let mount = &take["mounts"][0];
        assert_eq!(mount["guest_path"], "/vol");
        assert_eq!(mount["source"]["subpath"], "a/b");
        assert_eq!(mount["source"]["access"], "read_only");
        assert_eq!(take["live_fs"]["capture"], "detach_on_pause");
    }

    /// Stock that was built before the tenant's policy named a kind stands on nodes of both.
    #[tokio::test]
    async fn a_take_passes_the_nodes_of_another_kind_than_the_policy_names() {
        use agentrun_scheduling::NodeKind;
        for (virt, asked) in [
            (internal::TenantVirt::Hardware, [3, 0, 0]),
            (internal::TenantVirt::Pvm, [0, 3, 0]),
            (internal::TenantVirt::Any, [1, 1, 1]),
        ] {
            let mut fixture = stocked_cell(3, 9);
            Arc::make_mut(&mut fixture.caller.policy).virt = virt;
            let kinds = [Some(NodeKind::Hardware), Some(NodeKind::Pvm), None];
            let facts = kinds.into_iter().enumerate().map(|(n, kind)| {
                let mut node = Arc::unwrap_or_clone(serving(n, &[], 0));
                Arc::make_mut(&mut node.traits).kind = kind;
                Arc::new(node)
            });
            *fixture.placer.facts.lock() = facts.collect();
            for n in 0..3 {
                fixture.hands_over(n);
            }
            for _ in 0..3 {
                let served = fixture.create().await.unwrap();
                assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
            }
            let mut found = fixture.asked(3);
            if virt == internal::TenantVirt::Any {
                // Which of them a take asks first is the placer's to say.
                found = vec![found.iter().sum::<usize>() / 3; 3];
            }
            assert_eq!(found, asked, "{virt:?}");
        }
    }

    /// The key of stock names the shape of its network and no DNS server, so stock that fits stands
    /// on nodes that do not reach the server a create names.
    #[tokio::test]
    async fn a_take_passes_the_nodes_that_do_not_reach_the_create_s_dns_servers() {
        for (server, asked) in [("2001:4860:4860::8888", [0, 3, 0]), ("8.8.8.8", [3, 0, 0])] {
            let fixture = stocked_cell(3, 9);
            let reaches: [&[&str]; 3] = [&["egress_connect_v4"], &["egress_connect_v6"], &[]];
            let facts = reaches.into_iter().enumerate().map(|(n, names)| {
                let mut node = Arc::unwrap_or_clone(serving(n, &[], 0));
                Arc::make_mut(&mut node.traits).capabilities =
                    names.iter().map(|name| (*name).to_owned()).collect();
                Arc::new(node)
            });
            *fixture.placer.facts.lock() = facts.collect();
            for n in 0..3 {
                fixture.hands_over(n);
            }
            let mut request = startup_restore();
            request["network"] = serde_json::to_value(default_network()).unwrap();
            request["network"]["dns"] = json!({"servers": [{"address": server}]});
            for _ in 0..3 {
                let served = fixture.create_of(request.clone()).await.unwrap();
                assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
            }
            assert_eq!(fixture.asked(3), asked, "{server}");
        }
    }

    /// The checkpoint a create restores, the one its take asks for and the one stock is built of
    /// are one decision: when the cell's nodes change, all three move.
    #[tokio::test]
    async fn a_take_a_create_and_a_build_name_the_checkpoint_the_most_nodes_restore() {
        let profile = restore_profile(None);
        let fixture = fixture(vec![profile.clone()]);
        let two = version(&[(1, 1, class("t2"), true), (2, 1, class("t9"), true)]);
        fixture.has_latest(PREPARED, two);
        let seen = |templates: &[&'static [&'static str]]| {
            let nodes: Vec<_> = (templates.iter())
                .map(|templates| (NodeKind::Hardware, ("fc", 1), *templates, true))
                .collect();
            crate::testkit::cell(&nodes)
        };
        let cells: [&[&'static [&'static str]]; 2] = [&[&["t2"], &["t2"], &["t9"]], &[&["t9"]]];
        for (round, (n, template)) in [(1_u8, "t2"), (2, "t9")].into_iter().enumerate() {
            *fixture.placer.facts.lock() = seen(cells[round]);
            fixture.has_none(0);
            let key = restore_key(&checkpoint(n), 1, None);
            fixture.placer.holds(node_key(), &[(&key, 1, 9)]);
            let resolved = fixture
                .boundary
                .resolve_stock(&fixture.caller, &profile.source)
                .await
                .unwrap();
            assert_eq!(resolved.key.as_deref(), Some(key.as_str()));
            fixture.create().await.unwrap();
            assert_eq!(fixture.keys_asked(0).last(), Some(&key));
            let placed = fixture.placer.placed.lock().last().unwrap().clone();
            let asked = placed.constraints.cpu_template.as_deref();
            assert_eq!(asked, Some(template));
            assert_eq!(placed.request.get(agentrun_scheduling::VCPU), 2_000);
            let workload: internal::NodeWorkload =
                serde_json::from_slice(&placed.workload).unwrap();
            let internal::NodeStart::NodeRestoreStartupRegistered(start) = workload.start else {
                panic!("not a startup restore");
            };
            assert_eq!(start.source.ready.unwrap().artifact_id, checkpoint(n));
        }
    }

    /// The stock a tenant has is worth more than one node: a create, its take and a build stay
    /// with the checkpoint it was restored from while nearly as many nodes restore it.
    #[tokio::test]
    async fn a_profile_keeps_the_checkpoint_of_its_stock_when_a_node_joins() {
        let profile = restore_profile(None);
        let fixture = fixture(vec![profile.clone()]);
        let two = version(&[(1, 1, class("t2"), true), (2, 1, class("t9"), true)]);
        fixture.has_latest(PREPARED, two);
        let cell = |t2: usize, t9: usize| {
            let node = |templates: &'static [&'static str]| {
                (NodeKind::Hardware, ("fc", 1), templates, true)
            };
            let nodes = [vec![node(&["t2"]); t2], vec![node(&["t9"]); t9]].concat();
            *fixture.placer.facts.lock() = crate::testkit::cell(&nodes);
        };
        let key = |n: u8| restore_key(&checkpoint(n), 1, None);
        let resolved = async || {
            let boundary = &fixture.boundary;
            let answer = boundary.resolve_stock(&fixture.caller, &profile.source);
            answer.await.unwrap().key.unwrap()
        };
        fixture.has_none(0);
        fixture.placer.holds(node_key(), &[(&key(1), 1, 9)]);
        cell(3, 4);
        assert_eq!(resolved().await, key(1));
        fixture.create().await.unwrap();
        assert_eq!(fixture.keys_asked(0).last(), Some(&key(1)));
        cell(3, 5);
        assert_eq!(resolved().await, key(2));
    }

    #[tokio::test]
    async fn stock_of_a_checkpoint_no_node_restores_is_still_taken_and_no_create_restores_it() {
        let fixture = stocked_cell(1, 1);
        *fixture.placer.facts.lock() =
            crate::testkit::cell(&[(NodeKind::Hardware, ("fc", 1), &["t9"], true)]);
        fixture.hands_over(0);
        let served = fixture.create().await.unwrap();
        assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
        let refused = fixture.create().await.unwrap_err();
        let code = refused.public_code(OperationKind::Create);
        assert_eq!(code, PublicCode::SnapshotNotRestorable);
        assert!(fixture.placer.placed.lock().is_empty());
    }

    #[tokio::test]
    async fn the_replacement_of_a_taken_sandbox_is_charged_and_one_refused_costs_the_take_nothing()
    {
        let failed = || {
            let refills = &crate::times::CREATE_METRICS.warm_refills_total;
            refills.get(crate::times::Refill::Failed)
        };
        for (limit, built) in [(1, 1), (0, 0)] {
            let mut fixture = stocked();
            held_to(&mut fixture, limit);
            fixture.hands_over(0);
            let before = failed();
            let served = fixture.create().await.unwrap();
            assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
            for _ in 0..400 {
                if failed() > before || !fixture.placer.placed.lock().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            assert_eq!(fixture.placer.placed.lock().len(), built, "of {limit}");
            assert!(built == 1 || failed() > before);
            assert_eq!(fixture.admits(1).await, 0, "of {limit}");
        }
    }

    #[tokio::test]
    async fn a_profile_that_is_gone_has_nothing_taken_and_nothing_replaced() {
        let mut fixture = stocked();
        held_to(&mut fixture, 1);
        fixture.hands_over(0);
        let source = restore_profile(None).source;
        let key = restore_key(&checkpoint(1), 1, None);
        let warm = fixture.boundary.warm.as_ref().unwrap();
        let place = warm.refills.taken(fixture.caller.tenant, &key, 1, 2, 0);
        // It goes between a take and its replacement.
        let policies = vec![policy(TENANT, 1, false)];
        assert!(fixture.policies().install(snapshot(2, policies)));
        Arc::clone(&fixture.boundary)
            .refill(
                fixture.caller.clone(),
                OperationId::new_create(),
                source,
                key,
                place.unwrap(),
            )
            .await;
        assert!(fixture.placer.placed.lock().is_empty());
        let served = fixture.create().await.unwrap();
        assert_eq!(served.served_from, Some(public::ServedFrom::Snapshot));
        assert_eq!(fixture.asked(1), [0]);
        // The one the quota admits is the create, so the refill took none of it.
        assert_eq!(fixture.admits(1).await, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_store_that_is_away_costs_a_covered_create_nothing_however_long() {
        let fixture = stocked_cell(1, 9);
        fixture.hands_over(0);
        fixture.create().await.unwrap();
        let origin_reads = fixture.transport.calls_to(STORE);
        fixture.transport.slow(STORE, Duration::from_secs(3_600));
        for hours in [1, 47] {
            fixture.clock.advance_ms(hours * 3_600_000);
            let began = tokio::time::Instant::now();
            let served = fixture.create().await.unwrap();
            assert_eq!(served.served_from, Some(public::ServedFrom::Warm));
            assert_eq!(began.elapsed(), Duration::ZERO);
        }
        assert_eq!(fixture.transport.calls_to(STORE), origin_reads);

        // What must be read has half of the caller's time, and says that a retry may do better.
        fixture.has_latest(BOOT_LATEST, version(&[]));
        let mut request = boot_of(BOOT_TEMPLATE);
        request["timeout_secs"] = json!(4);
        let began = tokio::time::Instant::now();
        let refused = fixture.create_of(request).await.unwrap_err();
        assert_eq!(began.elapsed(), Duration::from_secs(2));
        assert!(
            agentrun_error::ErrorExt::is_retryable(&refused),
            "{refused}"
        );
        let status = refused.public_code(OperationKind::Create);
        assert_eq!(status, PublicCode::CapacityUnavailable);
    }

    #[tokio::test]
    async fn a_list_asks_the_holders_alone_and_names_the_stock_of_its_tenant() {
        let fixture = fixture_of(vec![restore_profile(None)], 3);
        let running = restore_key(&checkpoint(1), 1, None);
        for n in 0..2 {
            fixture.placer.holds(node_key_of(n), &[(&running, 2, 0)]);
        }
        let lists = |n: usize, listed: &[(SandboxId, bool)], truncated: bool| {
            let sandboxes: Vec<_> = (listed.iter())
                .map(|(sandbox, held)| {
                    json!({"sandbox_id": sandbox, "ready_age_secs": 7, "held_for_offer": held})
                })
                .collect();
            let body = json!({"sandboxes": sandboxes, "truncated": truncated});
            (fixture.transport).answer(&origin_of(n), "POST", LIST, 200, body);
        };
        let (idle, offered) = (sandbox_on(0, TENANT), sandbox_on(1, TENANT));
        lists(
            0,
            &[(idle, false), (sandbox_on(0, "tenant02"), false)],
            false,
        );
        lists(1, &[(offered, true)], false);
        let list = listed(&fixture).await;
        assert!(!list.truncated);
        let mut named: Vec<_> = (list.sandboxes.iter())
            .map(|s| {
                (
                    s.node.as_str(),
                    s.sandbox_id.clone(),
                    s.held_for_offer,
                    s.ready_age_secs,
                )
            })
            .collect();
        named.sort_unstable();
        assert_eq!(
            named,
            [
                ("nodea", idle.to_string(), false, 7),
                ("nodeb", offered.to_string(), true, 7)
            ]
        );
        assert_eq!(fixture.transport.count(&origin_of(2), "POST", LIST), 0);
        // One node says it holds more than it named.
        lists(1, &[(offered, true)], true);
        assert!(listed(&fixture).await.truncated);
    }

    #[tokio::test]
    async fn a_kill_of_stock_says_what_became_of_each_and_frees_the_quota_of_what_it_ended() {
        let mut fixture = stocked_cell(4, 1);
        held_to(&mut fixture, 3);
        assert_eq!(fixture.admits(3).await, 3);
        let words = ["killed", "held_for_offer", "busy", "taken"];
        for (n, word) in words.into_iter().enumerate() {
            let body = json!({"outcome": word, "sandbox": null});
            (fixture.transport).answer(&origin_of(n), "POST", KILL, 200, body);
        }
        let mut ids: Vec<String> = (0..4).map(|n| sandbox_on(n, TENANT).to_string()).collect();
        // No node of the table made it.
        ids.push(sandbox_on(8, TENANT).to_string());
        let kill = async || {
            let killed = fixture.boundary.kill_stock(&fixture.caller, &ids).await;
            let outcomes = killed.unwrap().results.into_iter().map(|r| r.outcome);
            outcomes.collect::<Vec<_>>()
        };
        use internal::WarmStockKillOutcome as Outcome;
        let expected = [
            Outcome::Killed,
            Outcome::HeldForOffer,
            Outcome::Busy,
            Outcome::Taken,
            Outcome::Unavailable,
        ];
        assert_eq!(kill().await, expected);
        assert_eq!(fixture.admits(3).await, 1);
        let gone = json!({"outcome": "not_found", "sandbox": null});
        fixture.transport.answer(NODE, "POST", KILL, 200, gone);
        assert_eq!(kill().await[0], Outcome::NotFound);
        assert_eq!(fixture.admits(1).await, 0);
    }
}

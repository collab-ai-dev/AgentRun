//! The placement worker over the production transport: a fake node served by the generated
//! server on a local socket behind a mutual-TLS listener, dialled through the pooled connector.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::client::{CallOutcome, NodeClient, NodeDialer, NodeTarget, TlsDialer};
use agentrun_cp_placement::engine::PlaceRequest;
use agentrun_cp_placement::worker::{Membership, PlacementWorker, WorkerConfig, WorkerParts};
use agentrun_identity::{OperationId, SchedulerInstanceId, Uuid};
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_server::NodePlacementServer;
use agentrun_scheduling::{DomainId, PlacementConstraints, PlacementSettings, ResourceVector};
use agentrun_tls::{
    ConnectorSettings, HopIdentity, HopListener, ListenerMode, ListenerSettings, PeerCertificates,
    PooledConnector,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::service::TowerToHyperService;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use support::{
    FakeMembership, FakeNode, NodeTokens, OnCreate, clock, eventually, now, tenant, token_of,
};

struct Pki {
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Pki {
    fn new() -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, "cell");
        params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.self_signed(&key).unwrap();
        Pki {
            ca_pem: certificate.pem(),
            issuer: Issuer::new(params, key),
        }
    }

    fn identity(&self, name: &str) -> HopIdentity {
        let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        params
            .subject_alt_names
            .push(SanType::IpAddress("127.0.0.1".parse().unwrap()));
        params.distinguished_name.push(DnType::CommonName, name);
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.signed_by(&key, &self.issuer).unwrap();
        HopIdentity::from_pem(
            certificate.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            self.ca_pem.as_bytes(),
        )
        .unwrap()
    }
}

/// Serves `node` on a mutual-TLS listener of a local port; answers the port.
async fn serve(node: FakeNode, identity: HopIdentity) -> u16 {
    let mut listener = HopListener::bind(
        "127.0.0.1:0".parse().unwrap(),
        ListenerSettings::new(ListenerMode::Tls, PeerCertificates::Required),
        Some(identity),
    )
    .await
    .unwrap();
    let port = listener.local_addr().port();
    let service = NodePlacementServer::new(node);
    tokio::spawn(async move {
        while let Some(connection) = listener.accept().await {
            let service = service.clone();
            tokio::spawn(async move {
                let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .serve_connection(
                        TokioIo::new(connection.stream),
                        TowerToHyperService::new(service),
                    )
                    .await;
            });
        }
    });
    port
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_create_is_placed_over_mutual_tls_on_a_local_socket() {
    let pki = Pki::new();
    let node = FakeNode::new("node-a", 0);
    let port = serve(node.clone(), pki.identity("node-a")).await;
    let dialer = TlsDialer::new(PooledConnector::new(
        pki.identity("scheduler"),
        ConnectorSettings::default(),
    ));
    let membership = Arc::new(FakeMembership::default());
    membership.set_addressed(&[(node.key(), format!("localhost:{port}"))]);
    let mut config = WorkerConfig::new(
        SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap(),
        DomainId::default_domain(),
    );
    config.settings = PlacementSettings {
        round_interval_ms: 5,
        ..PlacementSettings::default()
    };
    config.supervise_every = Duration::from_millis(50);
    let worker = PlacementWorker::start(
        config,
        WorkerParts {
            dialer,
            keyring: Arc::new(NodeTokens),
            membership: Arc::clone(&membership) as Arc<dyn Membership>,
            clock: clock(),
            strays: None,
            stock_ends: None,
        },
    )
    .unwrap();
    worker.supervise_now();
    eventually(|| worker.is_ready()).await;
    let arrival = now();
    let placed = worker
        .place(PlaceRequest {
            operation: OperationId::from_uuid(Uuid::from_bytes([9; 16])),
            tenant: tenant(),
            arrival,
            not_after: arrival.plus(10_000),
            queue_until: agentrun_scheduling::UnixMs(u64::MAX),
            request: ResourceVector::of(&[("memory", 64), ("sandbox", 1)]).unwrap(),
            meanings: Vec::new(),
            constraints: PlacementConstraints::default(),
            workload: b"{}".to_vec(),
            kind: agentrun_cp_placement::engine::CreateKind::Create { stock: None },
        })
        .await
        .unwrap();
    assert_eq!(placed.node, node.key());
    assert_eq!(
        node.seen(|seen| seen.tokens.last().cloned().flatten()),
        Some(format!("Bearer {}", token_of(&node.key())))
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn creates_a_node_does_not_answer_hold_up_neither_questions_nor_cancels() {
    let pki = Pki::new();
    let node = FakeNode::new("node-a", 0);
    node.on_create(OnCreate::Slow(Duration::from_secs(60)));
    let port = serve(node.clone(), pki.identity("node-a")).await;
    let dialer = TlsDialer::new(PooledConnector::new(
        pki.identity("scheduler"),
        ConnectorSettings::default(),
    ));
    let target = NodeTarget {
        key: node.key(),
        address: format!("localhost:{port}"),
    };
    let service = dialer.dial(&target).await.unwrap();
    let client = NodeClient::new(node.key(), service, None, Duration::from_secs(5)).unwrap();
    // More than one connection carries.
    let creates: Vec<_> = (0..300)
        .map(|_| {
            let client = client.clone();
            tokio::spawn(async move {
                client
                    .try_create(wire::TryCreateRequest {
                        operation_id: OperationId::new_create().to_string(),
                        budget_ms: 2_000,
                        ..wire::TryCreateRequest::default()
                    })
                    .await
            })
        })
        .collect();
    eventually(|| node.seen(|seen| seen.bounds.len() >= 160)).await;
    let operation = OperationId::new_create();
    tokio::time::timeout(Duration::from_millis(1_000), async {
        client.query_operation(operation).await.unwrap();
        client.cancel_create(operation, tenant()).await.unwrap();
    })
    .await
    .expect("behind the creates");
    // The creates past the bound were never sent, and say so.
    let mut unsent = 0;
    for create in creates {
        match create.await.unwrap() {
            CallOutcome::NotSent => unsent += 1,
            CallOutcome::Unknown(_) => {}
            CallOutcome::Answered(reply) => panic!("{reply:?}"),
        }
    }
    // A place freed as the first ones time out may still go to one of them.
    assert!((1..=140).contains(&unsent), "{unsent}");
}

#[tokio::test]
async fn a_bad_address_is_refused_at_dial() {
    let pki = Pki::new();
    let dialer = TlsDialer::new(PooledConnector::new(
        pki.identity("scheduler"),
        ConnectorSettings::default(),
    ));
    let target = NodeTarget {
        key: support::key("node-a"),
        address: "not an address".to_owned(),
    };
    assert!(dialer.dial(&target).await.is_err());
}

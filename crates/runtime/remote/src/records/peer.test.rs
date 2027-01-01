use super::{ImportLimits, NamedPeer, PeerDocumentFetch, PeerImport, PeerSeed, SeedPeer};
use crate::testkit::{artifact, content};
use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ContentDigest, ObjectDigest, OperationId};

fn digest() -> ObjectDigest {
    let ObjectName::Content(digest) = content(b"root") else {
        unreachable!()
    };
    digest
}

fn peer(addresses: usize) -> NamedPeer {
    NamedPeer {
        endpoint: "ab".repeat(32),
        instance: "node/instance".into(),
        addresses: (0..addresses)
            .map(|n| format!("127.0.0.1:{}", 1000 + n).parse().unwrap())
            .collect(),
    }
}

fn import(now: u64) -> PeerImport {
    PeerImport {
        attempt: OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
        holder: "node/instance".into(),
        artifact: artifact(),
        manifest: ContentDigest::of_bytes(b"manifest"),
        root: digest(),
        source: peer(1),
        sole_source: false,
        limits: ImportLimits {
            objects: 65_536,
            bytes: 1 << 38,
            document_bytes: 16 << 20,
            depth: 64,
        },
        deadline_unix_millis: now + 60_000,
    }
}

#[test]
fn an_import_in_bounds_is_admitted() {
    assert_eq!(import(1_000).refusal(1_000), None);
}

#[test]
fn an_import_out_of_bounds_is_refused_before_a_worker() {
    let now = 1_000_000;
    type Case = Box<dyn Fn(&mut PeerImport)>;
    let cases: Vec<Case> = vec![
        Box::new(|i| i.deadline_unix_millis = 1_000_000),
        Box::new(|i| i.deadline_unix_millis = 1_000_000 + 30 * 60_000 + 1),
        Box::new(|i| i.limits.objects = 0),
        Box::new(|i| i.limits.objects = 65_537),
        Box::new(|i| i.limits.bytes = 0),
        Box::new(|i| i.limits.depth = 0),
        Box::new(|i| i.limits.depth = 1_025),
        Box::new(|i| i.limits.document_bytes = 0),
        Box::new(|i| i.limits.document_bytes = (16 << 20) + 1),
        Box::new(|i| i.source = peer(0)),
        Box::new(|i| i.source = peer(33)),
    ];
    for (n, case) in cases.iter().enumerate() {
        let mut request = import(now);
        case(&mut request);
        assert!(request.refusal(now).is_some(), "case {n} was admitted");
    }
    let mut request = import(now);
    request.deadline_unix_millis = now + 30 * 60_000;
    assert_eq!(request.refusal(now), None);
}

#[test]
fn a_seed_is_checked() {
    let seed = |digests: usize, peers: usize, expires_at: u64| PeerSeed {
        digests: vec![digest(); digests],
        peers: vec![
            SeedPeer {
                endpoint: "ab".repeat(32),
                node_instance: "n/i".into(),
                direct_addresses: vec!["10.0.0.1:7443".parse().unwrap()],
            };
            peers
        ],
        expires_at,
    };
    let with = |endpoint: &str, addresses: usize| {
        let mut seed = seed(1, 2, 1_100);
        seed.peers[1].endpoint = endpoint.to_owned();
        let address = seed.peers[1].direct_addresses[0];
        seed.peers[1].direct_addresses = vec![address; addresses];
        seed.refusal(1_000)
    };
    let id = "ab".repeat(32);
    assert_eq!(with(&id, 32), None);
    for refused in [
        with(&id, 0),
        with(&id, 33),
        with(&id.to_uppercase(), 1),
        with("ab", 1),
    ] {
        assert!(refused.is_some());
    }
    assert_eq!(seed(1, 1, 1_100).refusal(1_000), None);
    assert!(seed(0, 1, 1_100).refusal(1_000).is_some());
    assert!(seed(9, 1, 1_100).refusal(1_000).is_some());
    assert!(seed(1, 0, 1_100).refusal(1_000).is_some());
    assert!(seed(1, 9, 1_100).refusal(1_000).is_some());
    assert!(seed(1, 1, 1_000).refusal(1_000).is_some());
    assert!(seed(1, 1, 1_126).refusal(1_000).is_some());
}

#[test]
fn a_document_fetch_is_bounded() {
    let fetch = |maximum_bytes: u64| PeerDocumentFetch {
        holder: "n/i".into(),
        source: peer(1),
        digest: digest(),
        maximum_bytes,
        deadline_unix_millis: 0,
    };
    assert_eq!(fetch(1).refusal(), None);
    assert!(fetch(0).refusal().is_some());
    assert!(fetch((16 << 20) + 1).refusal().is_some());
}

#[test]
fn an_import_record_uses_the_contract_names() {
    let json = serde_json::to_value(import(0)).unwrap();
    for field in [
        "attempt",
        "holder",
        "artifact",
        "manifest",
        "root",
        "source",
        "limits",
        "deadline_unix_millis",
    ] {
        assert!(json.get(field).is_some(), "{field}");
    }
    assert!(json["source"]["addresses"].is_array());
}

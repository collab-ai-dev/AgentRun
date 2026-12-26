use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_secret_file::NodeTokens;
use agentrun_tls::{HopIdentity, PeerGuard};
use clap::Parser;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use tokio::net::TcpListener;

use super::*;
use crate::clock::SystemClock;
use crate::facts::dial::Dialled;
use crate::facts::stream::StreamFacts;
use crate::facts::{FactView, NodeIdentity};
use crate::http::HttpClient;
use crate::nodes::{HttpNodes, NodeApi, NodeTarget};

fn of(flags: &[&str]) -> Result<NodeAddresses> {
    let base = ["agentrun-admin", "--worker-id", "w"];
    NodeAddresses::of(&Flags::parse_from(base.iter().chain(flags)))
}

fn admits(addresses: &NodeAddresses, origin: &str) -> bool {
    let origin = origin.parse().unwrap();
    addresses.rule.check(&origin).is_ok()
}

const NODE: &str = "10.1.2.3:7001";
const HERE: &str = "127.0.0.1:7001";

/// The rule follows how the worker reaches the control plane, and a flag says otherwise.
#[test]
fn without_a_flag_a_node_is_reached_as_the_control_plane_is() {
    let near = of(&[]).unwrap();
    assert!(admits(&near, &format!("http://{NODE}")));
    assert!(admits(&near, &format!("http://{HERE}")));

    let store = ["--store-url", "https://store:2671"];
    let far = of(&store).unwrap();
    assert!(admits(&far, &format!("https://{NODE}")));
    assert!(!admits(&far, &format!("http://{NODE}")));
    assert!(!admits(&far, &format!("https://{HERE}")));

    // One hop of the control plane in cleartext, and those to the nodes may be too.
    let mixed = of(&[
        "--store-url",
        "https://store:2671",
        "--api-server-url",
        "http://api:8080",
    ]);
    assert!(admits(&mixed.unwrap(), &format!("http://{NODE}")));

    let stated = [store.as_slice(), &["--node-require-tls", "false"]].concat();
    assert!(admits(&of(&stated).unwrap(), &format!("http://{NODE}")));
}

#[test]
fn the_networks_of_the_nodes_take_the_place_of_the_ranges() {
    let store = ["--store-url", "https://store:2671"];
    let networks = [
        "--node-allowed-cidr=10.1.0.0/16",
        "--node-allowed-cidr=fd00::/8",
    ];
    let named = of(&[store.as_slice(), &networks].concat()).unwrap();
    assert!(admits(&named, &format!("https://{NODE}")));
    assert!(admits(&named, "https://[fd00::7]:7001"));
    assert!(!admits(&named, "https://10.2.0.1:7001"));

    let refused = of(&["--node-allowed-cidr=10.1.0.0/33"]).unwrap_err();
    assert!(refused.to_string().contains("10.1.0.0/33"), "{refused}");
}

/// Control and facts of a node are two addresses: neither guard takes the other's place.
#[test]
fn a_certificate_is_asked_for_the_name_of_its_node() {
    let addresses = of(&["--node-require-name"]).unwrap();
    let (control, facts) = (addresses.guard(), addresses.guard());
    control.expect("https://10.1.2.3:7001/internal/v1/x", "node-a");
    facts.expect("https://10.1.2.3:7003", "node-a");
    let name = |guard: &StatedNodes, at: &str| guard.demand(&at.parse().unwrap()).unwrap().name;
    let wanted = Some("agentrun-node:node-a".to_owned());
    assert_eq!(name(&control, "https://10.1.2.3:7001"), wanted);
    assert_eq!(name(&facts, "https://10.1.2.3:7003"), wanted);
    assert_ne!(name(&control, "https://10.1.2.4:7001"), wanted);
    let unnamed = of(&[]).unwrap().guard();
    assert_eq!(name(&unnamed, "https://10.1.2.3:7001"), None);
}

fn identity() -> HopIdentity {
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let key = KeyPair::generate().unwrap();
    let root = ca.self_signed(&key).unwrap().pem();
    let issuer = Issuer::new(ca, key);
    let key = KeyPair::generate().unwrap();
    let own = CertificateParams::new(vec!["admin".to_owned()]).unwrap();
    let own = own.signed_by(&key, &issuer).unwrap().pem();
    HopIdentity::from_pem(
        own.as_bytes(),
        key.serialize_pem().as_bytes(),
        root.as_bytes(),
    )
    .unwrap()
}

/// A node states the worker's own host, where something else listens: no call, no stream and no
/// question opens a connection there, unless the cell is all on this host.
#[tokio::test]
async fn no_dial_goes_where_no_node_may_be() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let taken = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&taken);
    tokio::spawn(async move {
        while listener.accept().await.is_ok() {
            count.fetch_add(1, Ordering::SeqCst);
        }
    });
    let mut record = crate::testkit::node_record("node-a", 1, true);
    record.fact_address = Some(address.clone());
    record.control_address = format!("https://{address}");
    let target = |scheme: &str| NodeTarget {
        node_id: "node-a".to_owned(),
        instance_uid: NodeIdentity::of(&record).instance_uid,
        control_address: format!("{scheme}://{address}"),
    };
    let tokens = || NodeTokens::parse("node-a=node-a-control-token").unwrap();
    let within = Duration::from_secs(5);

    let far = "https://store:2671";
    let here = "http://127.0.0.1:2671";
    for (store, is_admitted) in [(far, false), (here, true)] {
        let addresses = of(&["--store-url", store]).unwrap();
        let client = HttpClient::to_nodes(Some(identity()), addresses.guard());
        let nodes = HttpNodes::new(client, tokens(), within, within);
        for (scheme, reason) in [
            ("http", "this cell's hops are TLS"),
            ("https", "no address that this process may dial"),
        ] {
            taken.store(0, Ordering::SeqCst);
            let operation = agentrun_identity::Uuid::from_bytes([7; 16]);
            let error = nodes.toolkit_build(&target(scheme), operation).await;
            let error = error.unwrap_err().to_string();
            let opened = taken.load(Ordering::SeqCst) > 0;
            assert_eq!(opened, is_admitted, "{scheme} beside {store}: {error}");
            if !is_admitted {
                assert!(error.contains(reason), "{error}");
            }
        }
        let clock = Arc::new(SystemClock::new());
        let consumer = "admin".to_owned();
        let facts = StreamFacts::new(Some(identity()), addresses, tokens(), consumer, clock);
        taken.store(0, Ordering::SeqCst);
        let found = facts.dial(&record, within).await;
        assert_eq!(found == Dialled::Answered, is_admitted, "{found:?}");
        assert_eq!(found == Dialled::Unknown, !is_admitted, "{found:?}");
        assert_eq!(taken.load(Ordering::SeqCst) > 0, is_admitted);
        taken.store(0, Ordering::SeqCst);
        facts.watch(std::slice::from_ref(&record));
        let opened = async {
            while taken.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let wait = if is_admitted { within } else { within / 20 };
        let opened = tokio::time::timeout(wait, opened).await.is_ok();
        assert_eq!(opened, is_admitted, "the stream beside {store}");
    }
}

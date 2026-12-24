//! A node over the production transport: a scripted node behind a mutual-TLS listener, and between
//! it and the worker a relay that a test stops, as a host that lost its power stops: no packet
//! goes on, and no connection is closed.

use agentrun_fact_wire::node::v1::node_fact::Payload;
use agentrun_fact_wire::test_support::{Roster, ScriptedNode, full_report, inventory, key};
use agentrun_identity::NodeTag;
use agentrun_tls::{HopListener, ListenerMode, ListenerSettings, PeerCertificates};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::service::TowerToHyperService;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    SanType,
};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::*;
use crate::clock::SystemClock;

const SOON: Duration = Duration::from_secs(20);

struct Pki {
    ca_pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Pki {
    fn new() -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params.distinguished_name.push(DnType::CommonName, "cell");
        let key = KeyPair::generate().unwrap();
        let certificate = params.self_signed(&key).unwrap();
        Pki {
            ca_pem: certificate.pem(),
            issuer: Issuer::new(params, key),
        }
    }

    fn identity(&self, name: &str) -> HopIdentity {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        let localhost = SanType::IpAddress("127.0.0.1".parse().unwrap());
        params.subject_alt_names.push(localhost);
        params.distinguished_name.push(DnType::CommonName, name);
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.signed_by(&key, &self.issuer).unwrap();
        let (certificate, key) = (certificate.pem(), key.serialize_pem());
        HopIdentity::from_pem(
            certificate.as_bytes(),
            key.as_bytes(),
            self.ca_pem.as_bytes(),
        )
        .unwrap()
    }
}

/// Serves `node` behind mutual TLS; answers its address.
async fn serve(node: &ScriptedNode, identity: HopIdentity) -> String {
    let settings = ListenerSettings::new(ListenerMode::Tls, PeerCertificates::Required);
    let local = "127.0.0.1:0".parse().unwrap();
    let mut listener = HopListener::bind(local, settings, Some(identity))
        .await
        .unwrap();
    let address = listener.local_addr().to_string();
    let service = node.channel();
    tokio::spawn(async move {
        while let Some(connection) = listener.accept().await {
            let service = TowerToHyperService::new(service.clone());
            tokio::spawn(async move {
                let server = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
                let stream = TokioIo::new(connection.stream);
                let _ = server.serve_connection(stream, service).await;
            });
        }
    });
    address
}

/// Carries `from` to `to` while `power` is on.
async fn carry(
    mut from: impl tokio::io::AsyncRead + Unpin,
    mut to: impl tokio::io::AsyncWrite + Unpin,
    mut power: watch::Receiver<bool>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buffer = [0; 16_384];
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        if power.wait_for(|on| *on).await.is_err() || to.write_all(&buffer[..n]).await.is_err() {
            return;
        }
    }
}

/// A relay to `address` with a switch; answers its own address.
async fn relay(address: String) -> (String, watch::Sender<bool>) {
    let (switch, power) = watch::channel(true);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let own = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let far = TcpStream::connect(&address).await.unwrap();
            let (near_read, near_write) = near.into_split();
            let (far_read, far_write) = far.into_split();
            tokio::spawn(carry(near_read, far_write, power.clone()));
            tokio::spawn(carry(far_read, near_write, power.clone()));
        }
    });
    (own, switch)
}

fn record(address: &str) -> NodeRecord {
    let node = key("node-a", 1);
    let mut record = crate::testkit::node_record("node-a", 1, true);
    record.instance.instance_uid = node.incarnation.uuid();
    record.fact_address = Some(address.to_owned());
    record.control_address = "http://127.0.0.1:1".to_owned();
    record
}

fn facts_of(identity: Option<HopIdentity>, ping: Duration) -> StreamFacts {
    let settings = ConnectorSettings {
        ping_interval: ping,
        ping_timeout: ping,
        ..ConnectorSettings::default()
    };
    let tokens = NodeTokens::parse("node-a=node-a-control-token").unwrap();
    let clock = Arc::new(SystemClock::new());
    StreamFacts::pooled(identity, tokens, "admin".to_owned(), clock, settings)
}

async fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + SOON;
    while !holds() {
        assert!(tokio::time::Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// What a worker learns of a host as it goes: first its stream stays open and gives no answer, then
/// the pool closes it, and from then on only a dial says anything.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_that_goes_answers_neither_its_stream_nor_a_dial() {
    let pki = Pki::new();
    let node = ScriptedNode::default();
    let (address, power) = relay(serve(&node, pki.identity("node-a")).await).await;
    let facts = facts_of(Some(pki.identity("admin")), Duration::from_secs(1));
    let record = record(&address);
    let identity = NodeIdentity::of(&record);
    assert_eq!(facts.heard_at(&identity), None);
    facts.watch(std::slice::from_ref(&record));
    until("a stream", || node.streams() == 1).await;
    let within = Duration::from_millis(400);
    let mut roster = Roster::new(NodeTag::parse(&record.node_tag).unwrap());
    // A stream whose node has not said who it is gives no evidence.
    assert_eq!(facts.probe(&identity, within).await, Probe::NoStream);
    assert!(node.put(Payload::Inventory(inventory("node-a", 1))).await);
    assert!(node.put(Payload::State(full_report(1, 1, &[], &[]))).await);
    assert!(node.put(roster.reset()).await);
    until("the opening frames", || facts.views()[0].open).await;

    let (probe, _) = tokio::join!(facts.probe(&identity, SOON), async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        node.put(Payload::State(full_report(2, 1, &[], &[]))).await
    });
    let Probe::Answered { at_ms } = probe else {
        panic!("{probe:?}");
    };
    assert_eq!(facts.heard_at(&identity), Some(at_ms));
    assert_eq!(facts.dial(&record, SOON).await, Dialled::Answered);

    power.send(false).unwrap();
    assert_eq!(facts.probe(&identity, within).await, Probe::Unreachable);
    until("the end of the stream", || !facts.views()[0].open).await;
    assert_eq!(facts.probe(&identity, within).await, Probe::NoStream);
    assert_eq!(facts.dial(&record, within).await, Dialled::Silent);
    assert_eq!(facts.heard_at(&identity), Some(at_ms), "it stays known");

    power.send(true).unwrap();
    assert_eq!(facts.dial(&record, SOON).await, Dialled::Answered);
    facts.release();
}

#[tokio::test]
async fn whatever_takes_a_handshake_answers_for_the_node() {
    let pki = Pki::new();
    let facts = facts_of(Some(pki.identity("admin")), SOON);
    let within = Duration::from_millis(400);
    // Another cell's process: its certificate is refused, and it is there.
    let address = serve(&ScriptedNode::default(), Pki::new().identity("node-a")).await;
    assert_eq!(facts.dial(&record(&address), SOON).await, Dialled::Answered);
    // A host with no process at the port, and a process that hangs: its listen backlog takes the
    // connection.
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut silent = record(&closed.local_addr().unwrap().to_string());
    assert_eq!(facts.dial(&silent, within).await, Dialled::Silent);
    drop(closed);
    assert_eq!(facts.dial(&silent, within).await, Dialled::Silent);
    // One of its addresses is enough.
    silent.control_address = format!("https://{address}");
    assert_eq!(facts.dial(&silent, SOON).await, Dialled::Answered);
    // A name that does not resolve, a node with no address, a worker with no identity: nothing was dialled.
    let nameless = record(&format!("{}:1", "a".repeat(64)));
    assert_eq!(facts.dial(&nameless, SOON).await, Dialled::Unknown);
    silent.control_address = "http://127.0.0.1:1".to_owned();
    silent.fact_address = None;
    assert_eq!(facts.dial(&silent, within).await, Dialled::Unknown);
    let plain = facts_of(None, SOON);
    assert_eq!(
        plain.dial(&record(&address), within).await,
        Dialled::Unknown
    );
}

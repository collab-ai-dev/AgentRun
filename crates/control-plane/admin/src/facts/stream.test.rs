//! A node over the production transport: a scripted node behind a mutual-TLS listener, and between
//! it and the worker a relay that a test stops, as a host that lost its power stops: no packet
//! goes on, and no connection is closed.

use agentrun_fact_wire::node::v1 as wire;
use agentrun_fact_wire::node::v1::node_fact::Payload;
use agentrun_fact_wire::test_support::{
    Roster, Row, ScriptedNode, full_report, host, inventory, key, tenant, warm_digest,
};
use agentrun_identity::{NodeTag, SandboxId};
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
use crate::facts::script::{self, OWN_BEAT_SECS, Stage, TENANT, WARM_KEY, Word};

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

/// What the relay does with the bytes that come.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wire {
    On,
    /// Nothing goes on, and nothing is closed.
    Off,
    /// The next bytes go on as far as their half, and the connection ends there.
    Cut,
    /// A few bytes at a time go on.
    Slow,
}

/// Carries `from` to `to` as `wire` says.
async fn carry(
    mut from: impl tokio::io::AsyncRead + Unpin,
    mut to: impl tokio::io::AsyncWrite + Unpin,
    mut wire: watch::Receiver<Wire>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buffer = [0; 16_384];
    while let Ok(n @ 1..) = from.read(&mut buffer).await {
        let Ok(now) = wire.wait_for(|wire| *wire != Wire::Off).await.map(|w| *w) else {
            return;
        };
        let (bytes, most) = match now {
            Wire::Cut => (&buffer[..n / 2], n),
            Wire::Slow => (&buffer[..n], 16),
            Wire::On | Wire::Off => (&buffer[..n], n),
        };
        for part in bytes.chunks(most.max(1)) {
            if to.write_all(part).await.is_err() {
                return;
            }
            if now == Wire::Slow {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        if now == Wire::Cut {
            return;
        }
    }
}

/// A relay to `address` with a switch; answers its own address.
async fn relay(address: String) -> (String, watch::Sender<Wire>) {
    let (switch, power) = watch::channel(Wire::On);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let own = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((near, _)) = listener.accept().await {
            let far = TcpStream::connect(&address).await.unwrap();
            let (near_read, near_write) = near.into_split();
            let (far_read, far_write) = far.into_split();
            let to_node = carry(near_read, far_write, power.clone());
            let from_node = carry(far_read, near_write, power.clone());
            // Where one direction ends, the connection does.
            tokio::spawn(async move {
                tokio::select! {
                    () = to_node => {}
                    () = from_node => {}
                }
            });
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

    power.send(Wire::Off).unwrap();
    assert_eq!(facts.probe(&identity, within).await, Probe::Unreachable);
    until("the end of the stream", || !facts.views()[0].open).await;
    assert_eq!(facts.probe(&identity, within).await, Probe::NoStream);
    assert_eq!(facts.dial(&record, within).await, Dialled::Silent);
    assert_eq!(facts.heard_at(&identity), Some(at_ms), "it stays known");

    power.send(Wire::On).unwrap();
    assert_eq!(facts.dial(&record, SOON).await, Dialled::Answered);
    facts.release();
}

/// A node that a worker follows, and the relay between them.
struct Followed {
    node: ScriptedNode,
    wire: watch::Sender<Wire>,
    facts: StreamFacts,
    record: NodeRecord,
    identity: NodeIdentity,
}

impl Followed {
    /// A stream that is open, once the node said all of its opening frames.
    async fn open() -> Self {
        let this = Self::dialled().await;
        this.says_all().await;
        this
    }

    async fn dialled() -> Self {
        let pki = Pki::new();
        let node = ScriptedNode::default();
        let (address, wire) = relay(serve(&node, pki.identity("node-a")).await).await;
        let facts = facts_of(Some(pki.identity("admin")), SOON);
        let record = record(&address);
        facts.watch(std::slice::from_ref(&record));
        until("a stream", || node.streams() == 1).await;
        Followed {
            node,
            wire,
            facts,
            identity: NodeIdentity::of(&record),
            record,
        }
    }

    async fn says_all(&self) {
        let mut roster = Roster::new(NodeTag::parse(&self.record.node_tag).unwrap());
        let node = &self.node;
        assert!(node.put(Payload::Inventory(inventory("node-a", 1))).await);
        assert!(node.put(Payload::State(full_report(1, 1, &[], &[]))).await);
        assert!(node.put(roster.reset()).await);
        until("the opening frames", || self.view().open).await;
    }

    fn view(&self) -> NodeView {
        self.facts.views().remove(0)
    }
}

/// A connection that breaks within a frame leaves nothing behind: what the node said before is
/// dropped at once, and the next stream begins with the node's whole word.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_connection_that_breaks_within_a_frame_is_dialled_again_and_leaves_no_fact() {
    let f = Followed::open().await;
    let heard = f.facts.heard_at(&f.identity);
    let first = f.view().stream;
    f.wire.send(Wire::Cut).unwrap();
    f.node
        .put(Payload::State(full_report(2, 1, &[], &[])))
        .await;
    until("the end of the stream", || !f.view().verified).await;
    let view = f.view();
    assert!(!view.open && view.roster.is_none() && view.warm.is_empty());
    assert_eq!(
        f.facts.heard_at(&f.identity),
        heard,
        "half a frame says nothing"
    );
    assert_eq!(f.facts.probe(&f.identity, SOON).await, Probe::NoStream);

    f.wire.send(Wire::On).unwrap();
    until("another stream", || f.node.streams() == 2).await;
    assert!(!f.view().open, "what the last stream said is no part of it");
    f.says_all().await;
    assert!(f.view().stream > first);
}

/// The node behind the address is another incarnation, as after a restart whose new row the worker
/// has not read: nothing it says is taken for the one that the worker asked for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_of_another_incarnation_is_no_word_of_the_node() {
    let f = Followed::dialled().await;
    let refused = METRICS.fact_stream_ended_total.get(FactStreamEnd::Refused);
    assert!(f.node.put(Payload::Inventory(inventory("node-a", 2))).await);
    until("the refusal", || {
        METRICS.fact_stream_ended_total.get(FactStreamEnd::Refused) > refused
    })
    .await;
    let view = f.view();
    assert!(!view.verified && !view.open && view.roster.is_none());
    assert_eq!(f.facts.heard_at(&f.identity), None);
    assert_eq!(f.facts.probe(&f.identity, SOON).await, Probe::NoStream);
    // The one that was asked for is taken as before.
    until("another stream", || f.node.streams() == 2).await;
    f.says_all().await;
}

/// Bytes that trickle are no answer until they make a frame: a probe ends in its time, and the
/// frame counts when it is whole.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_frame_that_trickles_is_no_answer_until_it_is_whole() {
    let f = Followed::open().await;
    let heard = f.facts.heard_at(&f.identity);
    f.wire.send(Wire::Slow).unwrap();
    assert!(
        f.node
            .put(Payload::State(full_report(2, 1, &[], &[])))
            .await
    );
    let within = Duration::from_millis(200);
    assert_eq!(f.facts.probe(&f.identity, within).await, Probe::Unreachable);
    assert_eq!(f.facts.heard_at(&f.identity), heard);
    until("the whole frame", || f.facts.heard_at(&f.identity) != heard).await;
    assert!(f.view().open, "a slow stream is a stream");
    assert_eq!(f.node.streams(), 1);
}

/// A lost tenure closes every stream, whatever each of them is about to do, and none is dialled
/// again until the tenure is back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_release_ends_a_stream_that_was_about_to_be_dialled_again() {
    let f = Followed::open().await;
    f.node.cut();
    until("the end of the stream", || !f.view().verified).await;
    // It waits before it dials.
    f.facts.release();
    assert!(f.facts.views().is_empty());
    assert_eq!(f.facts.heard_at(&f.identity), None);
    tokio::time::sleep(REDIAL_DELAY + Duration::from_millis(300)).await;
    assert_eq!(f.node.streams(), 1);

    f.facts.watch(std::slice::from_ref(&f.record));
    until("a stream of the next tenure", || f.node.streams() == 2).await;
    f.says_all().await;
    // The stream of a node that leaves the cell is closed at the node.
    let mut gone = f.record.clone();
    gone.admitted = false;
    f.facts.watch(&[gone]);
    assert!(f.facts.views().is_empty());
    let asks = || f.node.put(Payload::State(full_report(2, 1, &[], &[])));
    let deadline = tokio::time::Instant::now() + SOON;
    while asks().await {
        assert!(tokio::time::Instant::now() < deadline, "the stream stays");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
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

/// The view of a node is all it said last: a report that changes one section leaves the others,
/// and only an operator's drain closes the node.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_view_keeps_what_a_report_does_not_change_and_nothing_of_a_stream_that_ended() {
    let f = Followed::open().await;
    let tenant = tenant(0).to_string();
    let stock = |key_ordinal, ready| wire::WarmStockEntry {
        tenant_ordinal: 0,
        key_ordinal,
        ready,
        creating: 0,
        oldest_ready_age_secs: Some(7),
    };
    let digest = |keys: &[(&str, u64)]| {
        let entries = keys.iter();
        let entries = entries.map(|(key, ready)| (tenant.as_str(), *key, *ready, 0, Some(7)));
        warm_digest(&entries.collect::<Vec<_>>())
    };
    let next = |state_seq| wire::StateReport {
        state_seq,
        base_seq: state_seq - 1,
        beat_seq: state_seq,
        ..wire::StateReport::default()
    };
    let named = |ordinal, key: &str| wire::WarmKeyDictEntry {
        ordinal,
        key: key.to_owned(),
    };
    let progress = |progress: wire::DrainProgress| wire::HostState {
        drain_progress: progress as i32,
        ..host(true)
    };
    let reports = [
        (
            wire::StateReport {
                warm: Some(wire::WarmSection {
                    upserts: vec![stock(0, 2), stock(1, 1)],
                    removed: Vec::new(),
                    digest: digest(&[("k1", 2), ("k2", 1)]),
                }),
                host: Some(host(true)),
                tenant_dict: vec![wire::TenantDictEntry {
                    ordinal: 0,
                    tenant_id: tenant.clone(),
                }],
                warm_keys: vec![named(0, "k1"), named(1, "k2")],
                ..next(2)
            },
            &["k1", "k2"][..],
            Drain::Draining,
        ),
        // It is full, and nobody drained it.
        (
            wire::StateReport {
                host: Some(wire::HostState {
                    pressure: wire::Pressure::Critical as i32,
                    ..host(false)
                }),
                ..next(3)
            },
            &["k1", "k2"],
            Drain::Open,
        ),
        (
            wire::StateReport {
                warm: Some(wire::WarmSection {
                    upserts: Vec::new(),
                    removed: vec![wire::WarmStockRef {
                        tenant_ordinal: 0,
                        key_ordinal: 0,
                    }],
                    digest: digest(&[("k2", 1)]),
                }),
                ..next(4)
            },
            &["k2"],
            Drain::Open,
        ),
        (
            wire::StateReport {
                host: Some(progress(wire::DrainProgress::Empty)),
                ..next(5)
            },
            &["k2"],
            Drain::Empty,
        ),
    ];
    let mut heard = f.view().report_ms;
    for (report, keys, drain) in reports {
        tokio::time::sleep(Duration::from_millis(2)).await;
        assert!(f.node.put(Payload::State(report)).await);
        until("the report", || f.view().report_ms > heard).await;
        let view = f.view();
        heard = view.report_ms;
        let held: Vec<_> = view.warm.iter().map(|held| held.key.as_str()).collect();
        assert_eq!((held.as_slice(), view.drain), (keys, drain));
    }
    f.node.cut();
    until("the end of the stream", || !f.view().verified).await;
    assert!(f.view().warm.is_empty());
}

/// A scripted node at two addresses, each behind a relay of its own.
struct Theatre {
    node: ScriptedNode,
    facts: StreamFacts,
    roster: Roster,
    /// The first address, whose relay stops and breaks, and the other one.
    addresses: [(String, watch::Sender<Wire>); 2],
    row: Row,
    /// The streams on which the node has said who it is.
    spoken_on: usize,
    reports: u64,
}

impl Stage for Theatre {
    type Facts = StreamFacts;

    fn facts(&self) -> &StreamFacts {
        &self.facts
    }

    fn record(&self) -> NodeRecord {
        record(&self.addresses[0].0)
    }

    fn other_address(&self) -> String {
        self.addresses[1].0.clone()
    }

    fn sandbox(&self) -> String {
        self.row.sandbox.to_string()
    }

    async fn says(&mut self, instance: agentrun_identity::Uuid, word: Word, is_first: bool) {
        self.addresses[0].1.send(Wire::On).unwrap();
        if is_first {
            let spoken_on = self.spoken_on;
            until("another stream", || self.node.streams() > spoken_on).await;
            self.spoken_on = self.node.streams();
            self.reports = 0;
            let mut says = inventory("node-a", instance.as_bytes()[15]);
            assert_eq!(says.instance_uid, instance.to_string());
            assert_eq!(u64::from(says.beat_interval_secs), OWN_BEAT_SECS);
            says.inventory_revision = 1;
            assert!(self.node.put(Payload::Inventory(says)).await);
        }
        let held = (word.stock > 0).then_some((TENANT, WARM_KEY, word.stock, 0, None));
        self.reports += 1;
        let report = wire::StateReport {
            warm: Some(wire::WarmSection {
                upserts: (held.iter())
                    .map(|_| wire::WarmStockEntry {
                        tenant_ordinal: 0,
                        key_ordinal: 0,
                        ready: word.stock,
                        creating: 0,
                        oldest_ready_age_secs: None,
                    })
                    .collect(),
                removed: Vec::new(),
                digest: warm_digest(held.as_slice()),
            }),
            host: Some(match word.drain {
                Drain::Open => host(false),
                Drain::Draining => host(true),
                Drain::Empty => wire::HostState {
                    drain_progress: wire::DrainProgress::Empty as i32,
                    ..host(true)
                },
            }),
            tenant_dict: vec![wire::TenantDictEntry {
                ordinal: 0,
                tenant_id: TENANT.to_owned(),
            }],
            warm_keys: vec![wire::WarmKeyDictEntry {
                ordinal: 0,
                key: WARM_KEY.to_owned(),
            }],
            ..full_report(self.reports, 1, &[], &[])
        };
        assert!(self.node.put(Payload::State(report)).await);
        let gone = [self.row.sandbox];
        let _ = match word.is_running {
            true => self.roster.change(&[self.row], &[]),
            false => self.roster.change(&[], &gone),
        };
        assert!(self.node.put(self.roster.reset()).await);
    }

    async fn falls_silent(&mut self) {
        self.addresses[0].1.send(Wire::Off).unwrap();
    }

    async fn breaks(&mut self) {
        self.addresses[0].1.send(Wire::Cut).unwrap();
        self.node
            .put(Payload::State(full_report(self.reports + 1, 1, &[], &[])))
            .await;
    }

    async fn probe(&self, node: &NodeIdentity, within: Duration) -> Probe {
        let answer = async {
            // Whatever the node says next is its answer, on a stream that it opened.
            tokio::time::sleep(Duration::from_millis(50)).await;
            let is_open = self.spoken_on > 0 && self.spoken_on == self.node.streams();
            if is_open && *self.addresses[0].1.borrow() == Wire::On {
                self.node.put(self.roster.clone().reset()).await;
            }
        };
        tokio::join!(self.facts.probe(node, within), answer).0
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn production_streams_say_of_a_node_what_the_script_says() {
    let pki = Pki::new();
    let node = ScriptedNode::default();
    let served = serve(&node, pki.identity("node-a")).await;
    let tag = NodeTag::parse(&record("").node_tag).unwrap();
    let mut theatre = Theatre {
        facts: facts_of(Some(pki.identity("admin")), SOON),
        roster: Roster::new(tag),
        addresses: [relay(served.clone()).await, relay(served).await],
        row: Row {
            sandbox: SandboxId::parse("ar1-aaaaaaaa-0000000000000000000000001-node0001").unwrap(),
            state: 3,
            tenancy: 1,
            seq: 1,
        },
        node,
        spoken_on: 0,
        reports: 0,
    };
    script::play(&mut theatre).await;
}

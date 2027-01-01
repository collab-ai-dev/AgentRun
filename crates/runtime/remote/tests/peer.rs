//! The peer transport over a local mutual-TLS socket with raw Ed25519 keys: range, document
//! and root reads, membership, fair-share grants and busy answers, a key that is not the
//! provider's, a provider as a broker's source, and the named-peer fetches.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_remote::fill::StoreDirs;
use agentrun_remote::held_dirs::HeldDirs;
use agentrun_remote::peer::wire::{DocumentRead, RangePriority, RangeRead, RootRead, version};
use agentrun_remote::peer::{
    AdmissionLimits, Authorization, ClientSettings, HeldBytes, LocalHeld, Member, MemberView,
    PeerClient, PeerFailure, PeerImports, PeerServer, PeerSource, ProviderAdmission,
    ProviderSettings, RangeIdentity, ReadContext,
};
use agentrun_remote::records::peer::{NamedPeer, PeerDocumentFetch, PeerObjectsFetch, SizedDigest};
use agentrun_remote_reads::{
    BrokerConfig, BrokerKind, BrokerSettings, Engine, EngineSettings, ObjectRef, PeerEndpoint,
    RangeBroker, ReadKind, RemoteSource, SourceFault,
};
use tokio::net::TcpListener;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// How long these providers wait for a reader that takes nothing.
const STALLED: Duration = Duration::from_secs(2);

struct Provider {
    server: Arc<PeerServer>,
    address: SocketAddr,
    view: Arc<MemberView>,
    stop: CancellationToken,
    _dir: tempfile::TempDir,
    objects: std::path::PathBuf,
    documents: std::path::PathBuf,
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

fn identity(seed: u8) -> RangeIdentity {
    RangeIdentity::from_secret(&[seed; 32]).unwrap()
}

async fn provider(limits: AdmissionLimits) -> Provider {
    provider_over(limits, |held| Arc::new(held)).await
}

/// A provider of what `over` makes of the bytes its directories hold.
async fn provider_over(
    limits: AdmissionLimits,
    over: impl FnOnce(LocalHeld) -> Arc<dyn HeldBytes>,
) -> Provider {
    let dir = tempfile::tempdir().unwrap();
    let (objects, documents, roots) = (
        dir.path().join("hydrated"),
        dir.path().join("documents"),
        dir.path().join("roots"),
    );
    for d in [&objects, &documents, &roots] {
        std::fs::create_dir_all(d).unwrap();
    }
    let view = MemberView::new();
    let server = PeerServer::new(
        identity(1),
        "node-a/1".into(),
        Authorization::Membership(Arc::clone(&view)),
        ProviderAdmission::new(limits),
        over(LocalHeld::new(HeldDirs {
            objects: vec![objects.clone()],
            documents: vec![documents.clone()],
            roots: vec![roots],
        })),
        ProviderSettings {
            stalled_after: STALLED,
            ..ProviderSettings::default()
        },
    )
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    tokio::spawn(Arc::clone(&server).serve(listener, stop.clone()));
    Provider {
        server,
        address,
        view,
        stop,
        _dir: dir,
        objects,
        documents,
    }
}

fn admit(view: &MemberView, consumer: &RangeIdentity, instance: &str) {
    view.replace(
        [(
            consumer.endpoint_id(),
            Member {
                node_instance: instance.into(),
                expires_at: agentrun_remote::clock::unix_secs() + 100,
            },
        )],
        agentrun_remote::clock::unix_secs(),
    );
}

fn endpoint_of(provider: &Provider) -> PeerEndpoint {
    PeerEndpoint::parse(
        provider.server.endpoint(),
        "node-a/1",
        vec![provider.address],
    )
    .unwrap()
}

fn digest_of(bytes: &[u8]) -> ObjectDigest {
    ObjectDigest::of_bytes(bytes)
}

fn hold(provider: &Provider, bytes: &[u8]) -> ObjectDigest {
    let digest = digest_of(bytes);
    std::fs::write(
        provider
            .objects
            .join(ObjectName::Content(digest).to_string()),
        bytes,
    )
    .unwrap();
    digest
}

fn range(
    client: &PeerClient,
    peer: &PeerEndpoint,
    digest: ObjectDigest,
    size: u64,
    offset: u64,
    length: u64,
) -> RangeRead {
    RangeRead {
        version: version(),
        request_id: PeerClient::request_id(),
        artifact_id: String::new(),
        manifest_digest: vec![0; 32],
        blob: "memory".into(),
        object: digest.to_string(),
        object_size: size,
        first_chunk: offset / 16_384,
        chunk_count: (offset + length).div_ceil(16_384) - offset / 16_384,
        offset,
        length,
        tenant_id: "t0a1b2c3".into(),
        ends: Some(client.ends(peer)),
        max_returned_bytes: length,
        deadline_ms: 2_000,
        priority: RangePriority::Foreground as i32,
    }
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 253) as u8).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_reads_ranges_and_documents_over_mutual_tls() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(2);
    admit(&provider.view, &consumer, "node-b/1");
    let client = PeerClient::new(consumer, "node-b/1".into(), ClientSettings::default());
    let peer = endpoint_of(&provider);
    let bytes = payload(1 << 20);
    let digest = hold(&provider, &bytes);
    let read = range(&client, &peer, digest, bytes.len() as u64, 65_536, 131_072);
    let served = client.range(&peer, read, soon()).await.unwrap();
    assert_eq!(served.as_ref(), &bytes[65_536..65_536 + 131_072]);
    // A second read reuses the kept connection.
    let read = range(&client, &peer, digest, bytes.len() as u64, 0, 4096);
    client.range(&peer, read, soon()).await.unwrap();
    assert_eq!(client.kept(peer.endpoint_id()), 1);

    let absent = digest_of(b"absent");
    let read = range(&client, &peer, absent, 4096, 0, 4096);
    assert!(matches!(
        client.range(&peer, read, soon()).await,
        Err(PeerFailure::NotHeld)
    ));

    let document = br#"{"chain":"document"}"#;
    let document_digest = digest_of(document);
    std::fs::write(
        provider.documents.join(document_digest.to_string()),
        document,
    )
    .unwrap();
    let read = DocumentRead {
        version: version(),
        request_id: PeerClient::request_id(),
        digest: document_digest.as_bytes().to_vec(),
        ends: Some(client.ends(&peer)),
        maximum_bytes: 1 << 20,
    };
    assert_eq!(
        client.document(&peer, read, soon()).await.unwrap().as_ref(),
        document
    );
    let forged = digest_of(b"forged");
    std::fs::write(provider.documents.join(forged.to_string()), b"not it").unwrap();
    let read = DocumentRead {
        version: version(),
        request_id: PeerClient::request_id(),
        digest: forged.as_bytes().to_vec(),
        ends: Some(client.ends(&peer)),
        maximum_bytes: 1 << 20,
    };
    assert!(
        matches!(
            client.document(&peer, read, soon()).await,
            Err(PeerFailure::NotHeld)
        ),
        "a document that is not its digest is not held"
    );

    let read = RootRead {
        version: version(),
        request_id: PeerClient::request_id(),
        artifact_id: "art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3".into(),
        manifest_digest: vec![1; 32],
        root_digest: vec![2; 32],
        tenant_id: "t0a1b2c3".into(),
        ends: Some(client.ends(&peer)),
        operation_id: Vec::new(),
        maximum_bytes: 4 << 20,
    };
    assert!(matches!(
        client.root(&peer, read, soon()).await,
        Err(PeerFailure::NotHeld)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caller_is_admitted_by_the_key_it_proved_and_its_incarnation() {
    let provider = provider(AdmissionLimits::default()).await;
    let peer = endpoint_of(&provider);
    let digest = hold(&provider, &payload(8192));

    let stranger = PeerClient::new(identity(3), "node-c/1".into(), ClientSettings::default());
    let read = range(&stranger, &peer, digest, 8192, 0, 4096);
    assert!(
        matches!(
            stranger.range(&peer, read, soon()).await,
            Err(PeerFailure::Busy { .. })
        ),
        "a key the view does not name is answered busy"
    );

    let member = identity(4);
    admit(&provider.view, &member, "node-d/1");
    let started_again =
        PeerClient::new(member.clone(), "node-d/2".into(), ClientSettings::default());
    let read = range(&started_again, &peer, digest, 8192, 0, 4096);
    assert!(
        matches!(
            started_again.range(&peer, read, soon()).await,
            Err(PeerFailure::Busy { .. })
        ),
        "a member's next incarnation waits for the view"
    );
    let impostor = PeerClient::new(member, "node-x/1".into(), ClientSettings::default());
    let read = range(&impostor, &peer, digest, 8192, 0, 4096);
    assert!(
        matches!(
            impostor.range(&peer, read, soon()).await,
            Err(PeerFailure::Refused { .. })
        ),
        "a key named as another node is refused"
    );

    let mut claimed = range(&impostor, &peer, digest, 8192, 0, 4096);
    if let Some(ends) = claimed.ends.as_mut() {
        ends.consumer_endpoint = "ab".repeat(32);
        ends.consumer_node_instance = "node-d/1".into();
    }
    assert!(
        matches!(
            impostor.range(&peer, claimed, soon()).await,
            Err(PeerFailure::Refused { .. })
        ),
        "the request's own claim about its caller is not trusted"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_handshake_that_proves_another_key_carries_nothing() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(5);
    admit(&provider.view, &consumer, "node-e/1");
    let client = PeerClient::new(consumer, "node-e/1".into(), ClientSettings::default());
    let digest = hold(&provider, &payload(4096));
    let wrong = PeerEndpoint::parse(
        &identity(9).endpoint_id(),
        "node-a/1",
        vec![provider.address],
    )
    .unwrap();
    let read = range(&client, &wrong, digest, 4096, 0, 4096);
    assert!(matches!(
        client.range(&wrong, read, soon()).await,
        Err(PeerFailure::Transport(_))
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draining_provider_is_busy_and_grants_nothing() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(6);
    admit(&provider.view, &consumer, "node-f/1");
    let client = PeerClient::new(
        consumer.clone(),
        "node-f/1".into(),
        ClientSettings::default(),
    );
    let peer = endpoint_of(&provider);
    let digest = hold(&provider, &payload(4096));
    provider.server.admission().set_draining(true);
    let read = range(&client, &peer, digest, 4096, 0, 4096);
    assert!(matches!(
        client.range(&peer, read, soon()).await,
        Err(PeerFailure::Busy { .. })
    ));
    let read = range(&client, &peer, digest, 4096, 0, 4096);
    assert!(
        matches!(
            client.range(&peer, read, soon()).await,
            Err(PeerFailure::Busy { .. })
        ),
        "a grant of 0 makes the consumer busy itself"
    );
    assert_eq!(
        provider.server.admission().granted(&consumer.endpoint_id()),
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_serves_a_broker_as_its_source() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(7);
    admit(&provider.view, &consumer, "node-g/1");
    let client = PeerClient::new(consumer, "node-g/1".into(), ClientSettings::default());
    let bytes = payload(300_000);
    let digest = hold(&provider, &bytes);
    let source = Arc::new(PeerSource::new(
        Arc::clone(&client),
        endpoint_of(&provider),
        Arc::new(ReadContext::default()),
    ));
    let broker = RangeBroker::new(
        Engine::new(EngineSettings::default()),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Fill,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: None,
            sources: vec![source as Arc<dyn RemoteSource>],
            peers: None,
        },
        tokio::runtime::Handle::current(),
    )
    .unwrap();
    let object = ObjectRef::new(ObjectName::Content(digest), bytes.len() as u64);
    let mut buf = vec![0u8; 100_000];
    broker
        .read(&object, 150_000, &mut buf, ReadKind::Fill)
        .await
        .unwrap();
    assert_eq!(buf, &bytes[150_000..250_000]);
}

/// Held bytes whose reads past `from` wait until the gate says how they go: `true` reads, `false`
/// fails.
#[derive(Debug)]
struct Gated {
    held: LocalHeld,
    from: u64,
    gate: parking_lot::Mutex<std::sync::mpsc::Receiver<bool>>,
}

impl HeldBytes for Gated {
    fn read_object(
        &self,
        name: &ObjectName,
        size: u64,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<bool> {
        if offset >= self.from && !self.gate.lock().recv().unwrap() {
            return Err(std::io::Error::other("the disk failed"));
        }
        self.held.read_object(name, size, offset, buf)
    }

    fn document(&self, digest: &ObjectDigest) -> std::io::Result<Option<Vec<u8>>> {
        self.held.document(digest)
    }

    fn root(&self, digest: &ObjectDigest) -> std::io::Result<Option<Vec<u8>>> {
        self.held.root(digest)
    }
}

/// The bytes of a 4 MiB range arrive before its last ones are read, and those before a failure
/// stay.
#[tokio::test(flavor = "multi_thread")]
async fn a_range_streams_while_the_provider_reads_it() {
    let first = 256u64 << 10;
    let (open, gate) = std::sync::mpsc::channel();
    let provider = provider_over(AdmissionLimits::default(), |held| {
        Arc::new(Gated {
            held,
            from: first,
            gate: gate.into(),
        })
    })
    .await;
    let consumer = identity(10);
    admit(&provider.view, &consumer, "node-j/1");
    let client = PeerClient::new(
        consumer.clone(),
        "node-j/1".into(),
        ClientSettings::default(),
    );
    let peer = endpoint_of(&provider);
    let bytes = payload(4 << 20);
    let digest = hold(&provider, &bytes);
    let ask = || range(&client, &peer, digest, 4 << 20, 0, 4 << 20);
    let mut body = client.range_body(&peer, ask(), soon()).await.unwrap();
    assert_eq!(body.granted(), 32);
    let mut got = Vec::new();
    while (got.len() as u64) < first {
        got.extend_from_slice(&body.next_frame().await.unwrap().unwrap());
    }
    assert_eq!(got, &bytes[..first as usize]);
    assert_eq!(provider.server.admission().in_flight(), 1);
    // 3.75 MiB are left, in reads of 1 MiB.
    for _ in 0..4 {
        open.send(true).unwrap();
    }
    while let Some(frame) = body.next_frame().await.unwrap() {
        got.extend_from_slice(&frame);
    }
    assert!(got == bytes);
    drop(body);

    // The second of the later reads fails: what came before it is there.
    let mut body = client.range_body(&peer, ask(), soon()).await.unwrap();
    let mut got = Vec::new();
    // A reset drops what the provider had not sent yet, so the failure comes after these.
    while (got.len() as u64) < first {
        got.extend_from_slice(&body.next_frame().await.unwrap().unwrap());
    }
    open.send(true).unwrap();
    open.send(false).unwrap();
    let failure = loop {
        match body.next_frame().await {
            Ok(frame) => got.extend_from_slice(&frame.unwrap()),
            Err(failure) => break failure,
        }
    };
    assert!(matches!(failure, PeerFailure::Transport(_)), "{failure:?}");
    assert!(got.len() as u64 >= first && got[..] == bytes[..got.len()]);
    drop(body);
    // Neither serve holds its place.
    let ended = async {
        while provider.server.admission().in_flight() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), ended)
        .await
        .unwrap();
}

/// A provider's place and buffer are those of the transfer: a reader that stops reading keeps its
/// place, for so long, and then loses its connection.
#[tokio::test(flavor = "multi_thread")]
async fn a_reader_that_stops_keeps_its_place_and_then_loses_its_connection() {
    let provider = provider(AdmissionLimits {
        max_requests: 1,
        concurrency_limit: 1,
        ..AdmissionLimits::default()
    })
    .await;
    let client = |seed: u8, instance: &str| {
        PeerClient::new(
            identity(seed),
            instance.to_owned(),
            ClientSettings::default(),
        )
    };
    let member = |seed: u8, instance: &str| {
        let member = Member {
            node_instance: instance.to_owned(),
            expires_at: agentrun_remote::clock::unix_secs() + 100,
        };
        (identity(seed).endpoint_id(), member)
    };
    provider.view.replace(
        [member(12, "node-l/1"), member(13, "node-m/1")],
        agentrun_remote::clock::unix_secs(),
    );
    let (stopped, reads) = (client(12, "node-l/1"), client(13, "node-m/1"));
    let peer = endpoint_of(&provider);
    let bytes = payload(4 << 20);
    let digest = hold(&provider, &bytes);
    let ask = |client: &PeerClient| range(client, &peer, digest, 4 << 20, 0, 4 << 20);
    let body = stopped
        .range_body(&peer, ask(&stopped), soon())
        .await
        .unwrap();
    // Long enough for the provider to read the range and to hand on what the window takes.
    tokio::time::sleep(STALLED / 4).await;
    let admission = provider.server.admission();
    assert_eq!(admission.in_flight(), 1, "the range is not sent yet");
    let (_, room, _) = admission.room();
    assert!(room < admission.limits().max_buffered_bytes);
    let busy = reads.range_body(&peer, ask(&reads), soon()).await;
    assert!(matches!(busy, Err(PeerFailure::Busy { .. })), "{busy:?}");
    let ended = async {
        while admission.in_flight() > 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(STALLED * 5, ended).await.unwrap();
    let (_, room, _) = admission.room();
    assert_eq!(room, admission.limits().max_buffered_bytes);
    let mut served = reads.range_body(&peer, ask(&reads), soon()).await.unwrap();
    let mut got = Vec::new();
    while let Some(frame) = served.next_frame().await.unwrap() {
        got.extend_from_slice(&frame);
    }
    assert!(got == bytes);
    drop(body);
}

/// A consumer alone at an idle provider has the 32 reads in flight it was granted, not the 8 it
/// starts with.
#[tokio::test(flavor = "multi_thread")]
async fn a_grant_reaches_the_record_the_broker_asks_by() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(11);
    admit(&provider.view, &consumer, "node-k/1");
    let client = PeerClient::new(
        consumer.clone(),
        "node-k/1".into(),
        ClientSettings::default(),
    );
    let peer = endpoint_of(&provider);
    let bytes = payload(1 << 20);
    let digest = hold(&provider, &bytes);
    let source = PeerSource::new(client, peer, Arc::new(ReadContext::default()));
    let request = |offset| agentrun_remote_reads::FetchRequest {
        object: ObjectRef::new(ObjectName::Content(digest), bytes.len() as u64),
        offset,
        length: 16_384,
        deadline: soon(),
        priority: agentrun_remote_reads::Priority::Foreground,
    };
    let body = source.fetch(request(0)).await.unwrap();
    assert_eq!(body.granted(), Some(32));
    provider.server.admission().set_draining(true);
    let Err(busy) = source.fetch(request(16_384)).await else {
        panic!("a draining provider serves nothing");
    };
    assert_eq!((busy.fault, busy.granted), (SourceFault::Busy, Some(0)));
}

#[tokio::test(flavor = "multi_thread")]
async fn named_peer_fetches_bring_documents_and_objects_in() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(8);
    admit(&provider.view, &consumer, "node-h/1");
    let client = PeerClient::new(consumer, "node-h/1".into(), ClientSettings::default());
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(EngineSettings::default());
    let imports = PeerImports::new(
        Arc::clone(&client),
        dir.path().join("imports"),
        Vec::new(),
        None,
        engine.scheduler().clone(),
    );
    let source = NamedPeer {
        endpoint: provider.server.endpoint().to_string(),
        instance: "node-a/1".into(),
        addresses: vec![provider.address],
    };
    let document = br#"{"a":"document"}"#;
    let document_digest = digest_of(document);
    std::fs::write(
        provider.documents.join(document_digest.to_string()),
        document,
    )
    .unwrap();
    let deadline = agentrun_remote::clock::unix_millis() + 10_000;
    let fetched = imports
        .fetch_document(PeerDocumentFetch {
            holder: "node-h/1".into(),
            source: source.clone(),
            digest: document_digest,
            maximum_bytes: 1 << 20,
            deadline_unix_millis: deadline,
        })
        .await
        .unwrap();
    assert_eq!(fetched.as_ref(), document);

    let big = payload((9 << 20) + 17);
    let small = payload(1000);
    let (a, b) = (hold(&provider, &big), hold(&provider, &small));
    let store = StoreDirs::new(vec![dir.path().join("hydrated")], 95);
    let fetched = imports
        .fetch_objects(
            PeerObjectsFetch {
                holder: "node-h/1".into(),
                source,
                tenant: agentrun_identity::TenantId::parse("t0a1b2c3").unwrap(),
                manifest: agentrun_identity::ContentDigest::of_bytes(b"manifest"),
                objects: vec![
                    SizedDigest {
                        digest: a,
                        size: big.len() as u64,
                    },
                    SizedDigest {
                        digest: b,
                        size: small.len() as u64,
                    },
                ],
                deadline_unix_millis: deadline,
            },
            &store,
        )
        .await
        .unwrap();
    assert_eq!(fetched.objects.len(), 2);
    assert_eq!(fetched.fetched_bytes, (big.len() + small.len()) as u64);
    let stored = dir
        .path()
        .join("hydrated")
        .join(ObjectName::Content(a).to_string());
    assert_eq!(std::fs::read(stored).unwrap(), big);
}

/// What a provider's disk does to the next read at or past an offset.
#[derive(Clone, Copy, Debug)]
enum Fault {
    Fails,
    /// Answers after so long.
    Hangs(Duration),
}

/// Held bytes whose reads at or past `from` meet each of `faults` once.
#[derive(Debug)]
struct Faulty {
    held: LocalHeld,
    from: u64,
    faults: parking_lot::Mutex<Vec<Fault>>,
}

impl HeldBytes for Faulty {
    fn read_object(
        &self,
        name: &ObjectName,
        size: u64,
        offset: u64,
        buf: &mut [u8],
    ) -> std::io::Result<bool> {
        let fault = if offset >= self.from {
            self.faults.lock().pop()
        } else {
            None
        };
        match fault {
            Some(Fault::Fails) => return Err(std::io::Error::other("the disk failed")),
            Some(Fault::Hangs(time)) => std::thread::sleep(time),
            None => {}
        }
        self.held.read_object(name, size, offset, buf)
    }

    fn document(&self, digest: &ObjectDigest) -> std::io::Result<Option<Vec<u8>>> {
        self.held.document(digest)
    }

    fn root(&self, digest: &ObjectDigest) -> std::io::Result<Option<Vec<u8>>> {
        self.held.root(digest)
    }
}

/// A node that fetches from `provider` into a store of its own.
struct Fetcher {
    client: Arc<PeerClient>,
    imports: Arc<PeerImports>,
    store: StoreDirs,
    source: NamedPeer,
    dir: tempfile::TempDir,
}

impl Fetcher {
    fn of(provider: &Provider, seed: u8, settings: ClientSettings) -> Fetcher {
        let consumer = identity(seed);
        admit(&provider.view, &consumer, "node-f/1");
        let client = PeerClient::new(consumer, "node-f/1".into(), settings);
        let dir = tempfile::tempdir().unwrap();
        Fetcher {
            imports: PeerImports::new(
                Arc::clone(&client),
                dir.path().join("imports"),
                Vec::new(),
                None,
                Engine::new(EngineSettings::default()).scheduler().clone(),
            ),
            client,
            store: StoreDirs::new(vec![dir.path().join("hydrated")], 95),
            source: NamedPeer {
                endpoint: provider.server.endpoint().to_string(),
                instance: "node-a/1".into(),
                addresses: vec![provider.address],
            },
            dir,
        }
    }

    fn stored(&self, digest: ObjectDigest) -> std::path::PathBuf {
        let name = ObjectName::Content(digest).to_string();
        self.dir.path().join("hydrated").join(name)
    }

    fn staged(&self, digest: ObjectDigest) -> std::path::PathBuf {
        let name = ObjectName::Content(digest).to_string();
        self.dir.path().join("hydrated/.staging").join(name)
    }

    /// Fetches `digest` of `size` bytes: how many the peer sent, or `None` where the object did
    /// not come.
    async fn fetch(&self, digest: ObjectDigest, size: usize) -> Option<u64> {
        let fetched = self
            .imports
            .fetch_objects(
                PeerObjectsFetch {
                    holder: "node-f/1".into(),
                    source: self.source.clone(),
                    tenant: agentrun_identity::TenantId::parse("t0a1b2c3").unwrap(),
                    manifest: agentrun_identity::ContentDigest::of_bytes(b"manifest"),
                    objects: vec![SizedDigest {
                        digest,
                        size: size as u64,
                    }],
                    deadline_unix_millis: agentrun_remote::clock::unix_millis() + 20_000,
                },
                &self.store,
            )
            .await
            .unwrap();
        (fetched.objects == [digest]).then_some(fetched.fetched_bytes)
    }
}

/// Two rounds that lack the same object: one fetches it, the other finds it.
#[tokio::test(flavor = "multi_thread")]
async fn two_fetches_of_one_object_never_write_one_file_together() {
    let provider = provider(AdmissionLimits::default()).await;
    let fetcher = Fetcher::of(&provider, 21, ClientSettings::default());
    let bytes = payload((17 << 20) + 5);
    let digest = hold(&provider, &bytes);
    let (one, two) = tokio::join!(
        fetcher.fetch(digest, bytes.len()),
        fetcher.fetch(digest, bytes.len())
    );
    assert_eq!(one.unwrap() + two.unwrap(), bytes.len() as u64);
    assert!(std::fs::read(fetcher.stored(digest)).unwrap() == bytes);
    assert!(!fetcher.staged(digest).exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_takes_up_what_an_ended_writer_left_and_starts_over_where_that_was_bad() {
    let provider = provider(AdmissionLimits::default()).await;
    let fetcher = Fetcher::of(&provider, 22, ClientSettings::default());
    let bytes = payload((9 << 20) + 5);
    let digest = hold(&provider, &bytes);
    let half = 5usize << 20;
    std::fs::create_dir_all(fetcher.staged(digest).parent().unwrap()).unwrap();
    std::fs::write(fetcher.staged(digest), &bytes[..half]).unwrap();
    let fetched = fetcher.fetch(digest, bytes.len()).await;
    assert_eq!(fetched, Some((bytes.len() - half) as u64));
    assert!(std::fs::read(fetcher.stored(digest)).unwrap() == bytes);

    std::fs::remove_file(fetcher.stored(digest)).unwrap();
    std::fs::write(fetcher.staged(digest), vec![9u8; half]).unwrap();
    let fetched = fetcher.fetch(digest, bytes.len()).await;
    assert_eq!(fetched, Some((2 * bytes.len() - half) as u64));
    assert!(std::fs::read(fetcher.stored(digest)).unwrap() == bytes);
}

/// A stream that breaks, and a peer that goes silent, cost the extent they were in. The silent
/// connection carries no later read.
#[tokio::test(flavor = "multi_thread")]
async fn a_fault_in_the_middle_of_an_object_costs_one_extent() {
    let bytes = payload((9 << 20) + 5);
    let silence = Duration::from_millis(300);
    for (seed, fault) in [(23, Fault::Fails), (24, Fault::Hangs(silence * 5))] {
        let provider = provider_over(AdmissionLimits::default(), |held| {
            Arc::new(Faulty {
                held,
                from: 5 << 20,
                faults: vec![fault].into(),
            })
        })
        .await;
        let settings = ClientSettings {
            silence,
            ..ClientSettings::default()
        };
        let fetcher = Fetcher::of(&provider, seed, settings);
        let digest = hold(&provider, &bytes);
        let started = Instant::now();
        let fetched = fetcher.fetch(digest, bytes.len()).await;
        assert_eq!(fetched, Some(bytes.len() as u64), "{fault:?}");
        assert!(std::fs::read(fetcher.stored(digest)).unwrap() == bytes);
        if let Fault::Hangs(time) = fault {
            assert!(
                started.elapsed() < time,
                "the silent read is not waited out"
            );
            assert!(fetcher.client.kept(provider.server.endpoint()) <= 1);
        }
    }
}

/// A node that has just started again asks its one source before the source's view names it.
#[tokio::test(flavor = "multi_thread")]
async fn a_round_waits_for_its_source_to_know_the_node_and_no_longer_than_its_deadline() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(11);
    let client = PeerClient::new(
        consumer.clone(),
        "node-k/2".into(),
        ClientSettings::default(),
    );
    let dir = tempfile::tempdir().unwrap();
    let imports = PeerImports::new(
        client,
        dir.path().join("imports"),
        Vec::new(),
        None,
        Engine::new(EngineSettings::default()).scheduler().clone(),
    );
    let document = br#"{"a":"round"}"#;
    let digest = digest_of(document);
    std::fs::write(provider.documents.join(digest.to_string()), document).unwrap();
    let fetch = |digest: ObjectDigest, bound: u64| {
        imports.fetch_document(PeerDocumentFetch {
            holder: "node-k/2".into(),
            source: NamedPeer {
                endpoint: provider.server.endpoint().to_string(),
                instance: "node-a/1".into(),
                addresses: vec![provider.address],
            },
            digest,
            maximum_bytes: 1 << 20,
            deadline_unix_millis: agentrun_remote::clock::unix_millis() + bound,
        })
    };

    // The view names the node's incarnation from before its restart, and does so past the
    // deadline.
    admit(&provider.view, &consumer, "node-k/1");
    let started = Instant::now();
    let error = fetch(digest, 700).await.unwrap_err();
    assert!(error.to_string().contains("busy"), "{error}");
    assert!(started.elapsed() > Duration::from_millis(300));
    assert!(started.elapsed() < Duration::from_millis(1_500));

    // It is refreshed while the round asks.
    let (view, member) = (Arc::clone(&provider.view), consumer.clone());
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(400)).await;
        admit(&view, &member, "node-k/2");
    });
    let fetched = fetch(digest, 10_000).await.unwrap();
    assert_eq!(fetched.as_ref(), document);

    // A refusal is not waited out.
    let started = Instant::now();
    fetch(digest_of(b"absent"), 10_000).await.unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chain_document_is_asked_of_the_origin_and_of_a_hinted_holder_at_once() {
    use agentrun_origin::{DirectoryOrigin, Origin, PhysicalCopy};
    use agentrun_remote::documents::DocumentFetches;
    use agentrun_remote::durable::{DocumentPeers, DurableOrigin};
    use agentrun_remote::fill::{FillSettings, FillSources, Fills};
    use agentrun_remote_reads::Holder;

    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(8);
    admit(&provider.view, &consumer, "node-h/1");
    let bytes = b"{\"chain\":\"held by a peer\"}";
    let digest = digest_of(bytes);
    std::fs::write(
        provider
            .documents
            .join(ObjectName::Content(digest).to_string()),
        bytes,
    )
    .unwrap();

    // An origin that holds no copy of it.
    let dir = tempfile::tempdir().unwrap();
    let origin =
        Origin::Directory(DirectoryOrigin::new("drill", &dir.path().join("origin")).unwrap());
    let engine = Engine::new(EngineSettings::default());
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        FillSources {
            indexes: Default::default(),
            engine: Arc::clone(&engine),
            cache: None,
            sources: Vec::new(),
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: true,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        tokio::runtime::Handle::current(),
    );
    let durable = DurableOrigin::new(
        origin,
        engine.scheduler().clone(),
        DocumentFetches::default(),
        fills,
    );
    let client = PeerClient::new(consumer, "node-h/1".into(), ClientSettings::default());
    durable.set_peers(DocumentPeers::new(Arc::clone(&engine), client));
    let copy = agentrun_identity::CopyId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    let key = PhysicalCopy::new(ObjectName::Content(digest), copy).key();

    // No hint: the origin alone, which holds none.
    assert!(durable.fetch_document(&key, soon()).await.is_err());

    // Hinted: the holder serves it, checked against its digest.
    engine.discovery().lock().apply_hints(
        digest,
        vec![Holder {
            endpoint: endpoint_of(&provider),
            weight: 1,
            expires: Instant::now() + Duration::from_secs(60),
        }],
        Instant::now(),
    );
    let document = durable.fetch_document(&key, soon()).await.unwrap();
    assert_eq!(document.bytes().as_ref(), bytes);

    // Holders that take the connection and never answer cost a read nothing: the origin does.
    let bytes = b"{\"chain\":\"held by the origin\"}";
    let digest = digest_of(bytes);
    let key = PhysicalCopy::new(ObjectName::Content(digest), copy).key();
    let stored = agentrun_remote::durable::StoreSource::Bytes {
        data: bytes::Bytes::from_static(bytes),
        digest: digest.to_string(),
    };
    durable.store(vec![(key.clone(), stored)]).await.unwrap();
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = silent.local_addr().unwrap();
    engine.discovery().lock().apply_hints(
        digest,
        vec![Holder {
            endpoint: PeerEndpoint::parse(provider.server.endpoint(), "node-a/1", vec![address])
                .unwrap(),
            weight: 1,
            expires: Instant::now() + Duration::from_secs(60),
        }],
        Instant::now(),
    );
    let started = Instant::now();
    let document = durable.fetch_document(&key, soon()).await.unwrap();
    assert_eq!(document.bytes().as_ref(), bytes);
    assert!(started.elapsed() < Duration::from_secs(2));

    // A holder that answers it has none, as one whose file is not the document does, is not asked
    // for it again for a while, and is asked for everything else.
    let digest = digest_of(b"{\"chain\":\"held wrong\"}");
    let name = ObjectName::Content(digest).to_string();
    std::fs::write(provider.documents.join(name), b"other bytes").unwrap();
    engine.discovery().lock().apply_hints(
        digest,
        vec![Holder {
            endpoint: endpoint_of(&provider),
            weight: 1,
            expires: Instant::now() + Duration::from_secs(60),
        }],
        Instant::now(),
    );
    let key = PhysicalCopy::new(ObjectName::Content(digest), copy).key();
    assert!(durable.fetch_document(&key, soon()).await.is_err());
    let record = (engine.providers()).record(&endpoint_of(&provider).provider(), 1);
    assert!(record.lacks(&ObjectName::Content(digest), Instant::now()));
    assert!(record.available(false, Instant::now()));
}

/// A read of the disk that hangs past its reader's deadline still holds a thread and a buffer: its
/// place is free once the disk answered, and not when the reader is told that it waited too long.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_hangs_keeps_its_place_until_the_disk_answers() {
    let (open, gate) = std::sync::mpsc::channel();
    let provider = provider_over(AdmissionLimits::default(), |held| {
        Arc::new(Gated {
            held,
            from: 0,
            gate: gate.into(),
        })
    })
    .await;
    let consumer = identity(11);
    admit(&provider.view, &consumer, "node-k/1");
    let client = PeerClient::new(consumer, "node-k/1".into(), ClientSettings::default());
    let peer = endpoint_of(&provider);
    let bytes = payload(64 << 10);
    let digest = hold(&provider, &bytes);
    let mut ask = range(&client, &peer, digest, 64 << 10, 0, 64 << 10);
    ask.deadline_ms = 200;
    let answer = client.range_body(&peer, ask, soon()).await;
    let held = provider.server.admission().in_flight();
    // Before anything may fail: the runtime ends with the thread that waits at the gate.
    open.send(true).unwrap();
    assert!(answer.is_err());
    assert_eq!(held, 1);
    let ended = async {
        while provider.server.admission().in_flight() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(5), ended)
        .await
        .unwrap();
}

/// Reads that find no connection wait for the one dial that runs: a start's first reads, all at
/// once, cost its provider one handshake or two.
#[tokio::test(flavor = "multi_thread")]
async fn reads_that_begin_together_share_a_dial() {
    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(12);
    admit(&provider.view, &consumer, "node-l/1");
    let client = PeerClient::new(consumer, "node-l/1".into(), ClientSettings::default());
    let (address, dials) = counted(provider.address).await;
    let peer = PeerEndpoint::parse(provider.server.endpoint(), "node-a/1", vec![address]).unwrap();
    let bytes = payload(64 << 10);
    let digest = hold(&provider, &bytes);
    let mut reads = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let ask = range(&client, &peer, digest, 64 << 10, 0, 64 << 10);
        let (client, peer) = (Arc::clone(&client), peer.clone());
        reads.spawn(async move {
            let mut body = client.range_body(&peer, ask, soon()).await.unwrap();
            let mut got = Vec::new();
            while let Some(frame) = body.next_frame().await.unwrap() {
                got.extend_from_slice(&frame);
            }
            got
        });
    }
    while let Some(got) = reads.join_next().await {
        assert_eq!(got.unwrap(), bytes);
    }
    let dials = dials.load(std::sync::atomic::Ordering::SeqCst);
    assert!((1..=2).contains(&dials), "{dials}");
}

/// An address that leads to `target`, and how many connections it took.
async fn counted(target: SocketAddr) -> (SocketAddr, Arc<std::sync::atomic::AtomicU32>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let dials = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let count = Arc::clone(&dials);
    tokio::spawn(async move {
        while let Ok((mut from, _)) = listener.accept().await {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            tokio::spawn(async move {
                if let Ok(mut to) = tokio::net::TcpStream::connect(target).await {
                    let _ = tokio::io::copy_bidirectional(&mut from, &mut to).await;
                }
            });
        }
    });
    (address, dials)
}

/// One key has so many connections and no more, so that a peer that dials without end takes nobody
/// else's.
#[tokio::test(flavor = "multi_thread")]
async fn the_connections_of_one_key_are_bounded() {
    let provider = provider(AdmissionLimits::default()).await;
    let peer = endpoint_of(&provider);
    let bytes = payload(1000);
    let digest = hold(&provider, &bytes);
    let one_of = |seed: u8, instance: &str| {
        PeerClient::new(identity(seed), instance.into(), ClientSettings::default())
    };
    admit(&provider.view, &identity(13), "node-m/1");
    let mut clients = Vec::new();
    for _ in 0..8 {
        let client = one_of(13, "node-m/1");
        let ask = range(&client, &peer, digest, 1000, 0, 1000);
        client.range_body(&peer, ask, soon()).await.unwrap();
        clients.push(client);
    }
    let ninth = one_of(13, "node-m/1");
    let ask = range(&ninth, &peer, digest, 1000, 0, 1000);
    let refused = ninth.range_body(&peer, ask, soon()).await;
    assert!(
        matches!(refused, Err(PeerFailure::Transport(_))),
        "{refused:?}"
    );
    // Another key is served meanwhile.
    admit(&provider.view, &identity(14), "node-n/1");
    let other = one_of(14, "node-n/1");
    let ask = range(&other, &peer, digest, 1000, 0, 1000);
    other.range_body(&peer, ask, soon()).await.unwrap();
}

/// A file of a restore whose object the origin lost is read from a holder of the checkpoint, found
/// by the source that the file names; a fetch that names no reader asks the origin alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_s_file_is_read_from_a_holder_that_its_source_finds() {
    use agentrun_origin::{DirectoryOrigin, Origin};
    use agentrun_remote::documents::DocumentFetches;
    use agentrun_remote::durable::{DurableOrigin, FetchInto, FetchPurpose};
    use agentrun_remote::fill::{FillSettings, FillSources, Fills};
    use agentrun_remote_reads::{Holder, OriginSource, RemoteSource};

    let provider = provider(AdmissionLimits::default()).await;
    let consumer = identity(15);
    admit(&provider.view, &consumer, "node-o/1");
    let bytes = payload(300_000);
    let digest = hold(&provider, &bytes);

    let dir = tempfile::tempdir().unwrap();
    let origin =
        Origin::Directory(DirectoryOrigin::new("drill", &dir.path().join("origin")).unwrap());
    let engine = Engine::new(EngineSettings::default());
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        FillSources {
            indexes: Default::default(),
            engine: Arc::clone(&engine),
            cache: None,
            sources: vec![Arc::new(OriginSource::new(origin.clone())) as Arc<dyn RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: true,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        tokio::runtime::Handle::current(),
    );
    fills.set_peers(PeerClient::new(
        consumer,
        "node-o/1".into(),
        ClientSettings::default(),
    ));
    let durable = DurableOrigin::new(
        origin,
        engine.scheduler().clone(),
        DocumentFetches::default(),
        fills,
    );
    let manifest = digest_of(b"the checkpoint's manifest");
    engine.discovery().lock().apply_hints(
        manifest,
        vec![Holder {
            endpoint: endpoint_of(&provider),
            weight: 1,
            expires: Instant::now() + Duration::from_secs(60),
        }],
        Instant::now(),
    );
    let path = dir.path().join("restore").join("vmstate");
    let file = || {
        vec![FetchInto {
            object: ObjectName::Content(digest).to_string(),
            size: bytes.len() as u64,
            path: path.clone(),
            source: Some(manifest),
        }]
    };
    let waits = || tokio::sync::watch::channel(FetchPurpose::StartWaits).1;
    let until = Instant::now() + Duration::from_secs(1);
    assert!(
        durable
            .fetch_files(file(), None, until, waits())
            .await
            .is_err()
    );
    assert!(!path.exists());
    let reader = agentrun_identity::TenantId::parse("t0a1b2c3").unwrap();
    durable
        .fetch_files(file(), Some(reader), soon(), waits())
        .await
        .unwrap();
    assert!(std::fs::read(&path).unwrap() == bytes);
}

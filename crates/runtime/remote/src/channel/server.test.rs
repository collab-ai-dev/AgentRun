use std::sync::Arc;
use std::time::Duration;

use agentrun_node_channel::remote::v1 as wire;
use prost::Message;
use tokio::net::UnixStream;

use super::{ChannelServer, ChannelSettings};
use agentrun_origin::{DirectoryOrigin, Origin, PhysicalCopy};
use agentrun_remote_reads::{
    BoxFuture, Engine, EngineSettings, FetchRequest, RemoteSource, RequestClass, SourceBody,
    SourceFailure, SourceKind,
};
use tokio::runtime::Handle;

use crate::backing::{BackingDriver, Backings, BackingsSettings};
use crate::channel::PeerCheck;
use crate::channel::frames::{FrameReader, write_frame};
use crate::channel::protocol::request_envelope;
use crate::documents::DocumentFetches;
use crate::durable::DurableOrigin;
use crate::fill::{FillSettings, FillSources, FillTarget, Fills, StoreDirs};
use crate::service::{RemoteService, ServiceParts};
use crate::testkit::{FakeDriver, content, copy};

fn server(system: &std::path::Path, check: PeerCheck) -> Arc<ChannelServer> {
    server_with(system, check, None, None)
}

fn server_with(
    system: &std::path::Path,
    check: PeerCheck,
    origin: Option<Arc<DurableOrigin>>,
    fills: Option<Arc<Fills>>,
) -> Arc<ChannelServer> {
    let driver = FakeDriver::new(&system.join("dev"));
    let backings = Backings::new(
        driver as Arc<dyn BackingDriver>,
        BackingsSettings {
            system_dir: system.to_path_buf(),
            pid: 4,
            start_time: 5,
            read_admission: None,
            liveness_interval: Duration::from_secs(1),
        },
    );
    let service = RemoteService::new(ServiceParts {
        pid: 4,
        start_time: 5,
        backings,
        engine: None,
        fills,
        publications: None,
        origin,
        imports: None,
        stock: None,
        chunks: None,
    });
    service.set_serving();
    ChannelServer::new(service, ChannelSettings::new(check))
}

#[tokio::test]
async fn a_peer_of_another_uid_loses_only_its_connection() {
    let dir = tempfile::tempdir().unwrap();
    let uid = rustix::process::getuid().as_raw();
    let server = server(dir.path(), PeerCheck::only(uid.wrapping_add(1)));
    let (client, end) = UnixStream::pair().unwrap();
    let serving = tokio::spawn({
        let server = Arc::clone(&server);
        async move { server.connection(end).await }
    });
    let request = request_envelope(wire::request::Request::Hello(wire::Hello {}));
    let _ = write_frame(&client, &request, None).await;
    assert!(serving.await.unwrap().is_err());
    let mut reader = FrameReader::new();
    // Nothing is answered: the connection ends, as an end of stream, or on Linux as a reset,
    // since the refused request was never read.
    match reader.read_frame(&client).await {
        Ok(frame) => assert!(frame.is_none(), "nothing is answered"),
        Err(error) => assert!(
            error.to_string().contains("receive"),
            "the connection ends, not {error}"
        ),
    }

    let allowed = server_for_uid(dir.path(), uid);
    let (client, end) = UnixStream::pair().unwrap();
    let serving = tokio::spawn(async move { allowed.connection(end).await });
    write_frame(&client, &request, None).await.unwrap();
    let mut reader = FrameReader::new();
    let frame = reader.read_frame(&client).await.unwrap().unwrap();
    let answer = wire::Answer::decode(frame.as_slice()).unwrap();
    assert!(matches!(
        answer.answer,
        Some(wire::answer::Answer::Hello(_))
    ));
    serving.await.unwrap().unwrap();
}

fn server_for_uid(system: &std::path::Path, uid: u32) -> Arc<ChannelServer> {
    server(system, PeerCheck::only(uid))
}

/// An origin that takes a read and never answers it.
#[derive(Debug, Default)]
struct Stalled {
    asked: tokio::sync::Notify,
}

impl RemoteSource for Stalled {
    fn kind(&self) -> SourceKind {
        SourceKind::ObjectStorage
    }

    fn fetch(
        &self,
        _request: FetchRequest,
    ) -> BoxFuture<'_, Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            self.asked.notify_one();
            std::future::pending().await
        })
    }
}

/// A server whose origin is `stalled`, its engine and its fills.
fn stalling(
    dir: &std::path::Path,
    stalled: &Arc<Stalled>,
) -> (Arc<ChannelServer>, Arc<Engine>, Arc<Fills>) {
    let engine = Engine::new(EngineSettings::default());
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.join("hydrated")], 95)),
        Some(Arc::new(StoreDirs::new(vec![dir.join("publication")], 95))),
        FillSources {
            indexes: Default::default(),
            engine: Arc::clone(&engine),
            cache: None,
            sources: vec![Arc::clone(stalled) as Arc<dyn RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: false,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    );
    let origin = Origin::Directory(DirectoryOrigin::new("drill", dir).unwrap());
    let origin = Arc::new(DurableOrigin::new(
        origin,
        engine.scheduler().clone(),
        DocumentFetches::default(),
        Arc::clone(&fills),
    ));
    let uid = rustix::process::getuid().as_raw();
    let served = Some(Arc::clone(&fills));
    let server = server_with(dir, PeerCheck::only(uid), Some(origin), served);
    (server, engine, fills)
}

/// The fetch of one object of 6 bytes into `dir`, for `purpose`.
fn fetch_for(dir: &std::path::Path, purpose: wire::FetchPurpose) -> wire::Request {
    request_envelope(wire::request::Request::FetchFiles(wire::FetchFiles {
        files: vec![wire::FetchInto {
            digest: PhysicalCopy::new(content(b"memory"), copy()).key(),
            size: 6,
            path: dir.join("memory").into_os_string().into_encoded_bytes(),
            source: None,
        }],
        deadline_unix_millis: u64::MAX / 2,
        reader: None,
        purpose: purpose.into(),
    }))
}

/// The next answer on `client`.
async fn answer_on(client: &UnixStream) -> wire::answer::Answer {
    let mut reader = FrameReader::new();
    let frame = reader.read_frame(client).await.unwrap().unwrap();
    let answer = wire::Answer::decode(frame.as_slice()).unwrap();
    answer.answer.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_ends_with_the_connection_of_its_caller() {
    let dir = tempfile::tempdir().unwrap();
    let stalled = Arc::new(Stalled::default());
    let (server, _engine, _fills) = stalling(dir.path(), &stalled);
    let (client, end) = UnixStream::pair().unwrap();
    let serving = tokio::spawn(async move { server.connection(end).await });
    let request = fetch_for(dir.path(), wire::FetchPurpose::StartWaits);
    write_frame(&client, &request, None).await.unwrap();
    assert!(matches!(
        answer_on(&client).await,
        wire::answer::Answer::Accepted(_)
    ));
    stalled.asked.notified().await;
    drop(client);
    tokio::time::timeout(Duration::from_secs(10), serving)
        .await
        .expect("the fetch ends once nobody waits for it")
        .unwrap()
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_for_later_starts_leaves_the_fills_queue_once_a_start_waits() {
    let dir = tempfile::tempdir().unwrap();
    let stalled = Arc::new(Stalled::default());
    let (server, engine, _fills) = stalling(dir.path(), &stalled);
    let scheduler = engine.scheduler().clone();
    // The fills of disks have what they may have while a guest waits.
    let _held = scheduler
        .acquire(RequestClass::DiskFill, u64::MAX, false, false)
        .await;
    let _blocked = scheduler.guest_blocked();
    let (client, end) = UnixStream::pair().unwrap();
    let serving = tokio::spawn(async move { server.connection(end).await });
    let request = fetch_for(dir.path(), wire::FetchPurpose::LaterStarts);
    write_frame(&client, &request, None).await.unwrap();
    assert!(matches!(
        answer_on(&client).await,
        wire::answer::Answer::Accepted(_)
    ));
    let asked = tokio::time::timeout(Duration::from_millis(300), stalled.asked.notified());
    assert!(asked.await.is_err(), "it waits with the fills");
    let waited = request_envelope(wire::request::Request::FetchWaited(wire::FetchWaited {}));
    write_frame(&client, &waited, None).await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), stalled.asked.notified())
        .await
        .expect("a start's fetch waits behind no fill");
    drop(client);
    serving.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_names_its_purpose_and_only_a_fetch_that_runs_is_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let (server, _engine, _fills) = stalling(dir.path(), &Arc::default());
    for request in [
        fetch_for(dir.path(), wire::FetchPurpose::Unspecified),
        request_envelope(wire::request::Request::FetchWaited(wire::FetchWaited {})),
    ] {
        let (client, end) = UnixStream::pair().unwrap();
        let server = Arc::clone(&server);
        let serving = tokio::spawn(async move { server.connection(end).await });
        write_frame(&client, &request, None).await.unwrap();
        let answer = answer_on(&client).await;
        assert!(
            matches!(&answer, wire::answer::Answer::Refused(refused) if !refused.retryable),
            "{answer:?}"
        );
        serving.await.unwrap().unwrap();
    }
}

/// The bytes of a fill into the publication store are for its callers alone: once the last one's
/// connection ends, so does the fill. A fill of the node's own store goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_fill_nobody_waits_for_ends_where_it_was_for_its_callers_alone() {
    let dir = tempfile::tempdir().unwrap();
    let stalled = Arc::new(Stalled::default());
    let (server, _engine, fills) = stalling(dir.path(), &stalled);
    let fill = |store: wire::FillStore| {
        let object = content(format!("{store:?}").as_bytes());
        let job = serde_json::json!({
            "version": {"major": 1, "minor": 0},
            "key": format!("fill-{}", store as i32),
            "kind": "rootfs",
            "tenant_id": "t0a1b2c3",
            "objects": [{
                "source": "manifest",
                "name": object.to_string(),
                "copy": copy(),
                "size": 6,
            }],
        });
        request_envelope(wire::request::Request::Fill(wire::Fill {
            job: serde_json::to_vec(&job).unwrap(),
            store: store as i32,
        }))
    };
    let callers = async |store: wire::FillStore, count: usize| {
        let mut callers = Vec::new();
        for _ in 0..count {
            let (client, end) = UnixStream::pair().unwrap();
            let server = Arc::clone(&server);
            let serving = tokio::spawn(async move { server.connection(end).await });
            write_frame(&client, &fill(store), None).await.unwrap();
            let accepted = answer_on(&client).await;
            assert!(
                matches!(accepted, wire::answer::Answer::Accepted(_)),
                "{accepted:?}"
            );
            callers.push((client, serving));
        }
        stalled.asked.notified().await;
        callers
    };
    drop(callers(wire::FillStore::Hydration, 1).await);
    let mut two = callers(wire::FillStore::Publication, 2).await;
    let (client, serving) = two.remove(0);
    drop(client);
    serving.await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(fills.running(), 2, "another caller waits for it");
    let (client, serving) = two.remove(0);
    drop(client);
    serving.await.unwrap().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while fills.running() == 2 {
        assert!(std::time::Instant::now() < deadline, "the fill goes on");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // Its caller left first of all.
    assert!(fills.cancel(FillTarget::Hydration, "fill-1"));
}

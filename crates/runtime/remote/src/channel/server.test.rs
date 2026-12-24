use std::sync::Arc;
use std::time::Duration;

use agentrun_node_channel::remote::v1 as wire;
use prost::Message;
use tokio::net::UnixStream;

use super::{ChannelServer, ChannelSettings};
use agentrun_origin::{DirectoryOrigin, Origin, PhysicalCopy};
use agentrun_remote_reads::{
    BoxFuture, Engine, EngineSettings, FetchRequest, RemoteSource, SourceBody, SourceFailure,
    SourceKind,
};
use tokio::runtime::Handle;

use crate::backing::{BackingDriver, Backings, BackingsSettings};
use crate::channel::PeerCheck;
use crate::channel::frames::{FrameReader, write_frame};
use crate::channel::protocol::request_envelope;
use crate::documents::DocumentFetches;
use crate::durable::DurableOrigin;
use crate::fill::{FillSettings, FillSources, Fills, StoreDirs};
use crate::service::{RemoteService, ServiceParts};
use crate::testkit::{FakeDriver, content, copy};

fn server(system: &std::path::Path, check: PeerCheck) -> Arc<ChannelServer> {
    server_with(system, check, None)
}

fn server_with(
    system: &std::path::Path,
    check: PeerCheck,
    origin: Option<Arc<DurableOrigin>>,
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
        fills: None,
        publications: None,
        origin,
        imports: None,
        stock: None,
    });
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

#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_ends_with_the_connection_of_its_caller() {
    let dir = tempfile::tempdir().unwrap();
    let stalled = Arc::new(Stalled::default());
    let engine = Engine::new(EngineSettings::default());
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        FillSources {
            engine: Arc::clone(&engine),
            cache: None,
            sources: vec![Arc::clone(&stalled) as Arc<dyn RemoteSource>],
            peers: None,
        },
        FillSettings {
            verify_digest: false,
            background_peer_first: false,
        },
        Handle::current(),
    );
    let origin = Origin::Directory(DirectoryOrigin::new("drill", dir.path()).unwrap());
    let origin = Arc::new(DurableOrigin::new(
        origin,
        engine.scheduler().clone(),
        DocumentFetches::default(),
        fills,
    ));
    let uid = rustix::process::getuid().as_raw();
    let server = server_with(dir.path(), PeerCheck::only(uid), Some(origin));
    let (client, end) = UnixStream::pair().unwrap();
    let serving = tokio::spawn(async move { server.connection(end).await });
    let request = request_envelope(wire::request::Request::FetchFiles(wire::FetchFiles {
        files: vec![wire::FetchInto {
            digest: PhysicalCopy::new(content(b"memory"), copy()).key(),
            size: 6,
            path: dir
                .path()
                .join("memory")
                .into_os_string()
                .into_encoded_bytes(),
            source: None,
        }],
        deadline_unix_millis: u64::MAX / 2,
        reader: None,
    }));
    write_frame(&client, &request, None).await.unwrap();
    let mut reader = FrameReader::new();
    let frame = reader.read_frame(&client).await.unwrap().unwrap();
    let answer = wire::Answer::decode(frame.as_slice()).unwrap();
    assert!(matches!(
        answer.answer,
        Some(wire::answer::Answer::Accepted(_))
    ));
    stalled.asked.notified().await;
    drop(client);
    tokio::time::timeout(Duration::from_secs(10), serving)
        .await
        .expect("the fetch ends once nobody waits for it")
        .unwrap()
        .unwrap();
}

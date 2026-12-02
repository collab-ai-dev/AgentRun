use std::sync::Arc;
use std::time::Duration;

use agentrun_node_channel::remote::v1 as wire;
use prost::Message;
use tokio::net::UnixStream;

use super::{ChannelServer, ChannelSettings};
use crate::backing::{BackingDriver, Backings, BackingsSettings};
use crate::channel::PeerCheck;
use crate::channel::frames::{FrameReader, write_frame};
use crate::channel::protocol::request_envelope;
use crate::service::{RemoteService, ServiceParts};
use crate::testkit::FakeDriver;

fn server(system: &std::path::Path, check: PeerCheck) -> Arc<ChannelServer> {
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
        origin: None,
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

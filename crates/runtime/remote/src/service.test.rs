use std::sync::Arc;
use std::time::Duration;

use agentrun_node_channel::remote::v1::{self as wire, answer, request};

use super::{Phase, RemoteService, Reply, ServiceParts};
use crate::backing::{BackingDriver, Backings, BackingsSettings};
use crate::testkit::{FakeDriver, sandbox};

fn service(system: &std::path::Path) -> Arc<RemoteService> {
    let backings = Backings::new(
        FakeDriver::new(&system.join("dev")) as Arc<dyn BackingDriver>,
        BackingsSettings {
            system_dir: system.to_path_buf(),
            pid: 9,
            start_time: 99,
            read_admission: None,
            liveness_interval: Duration::from_secs(1),
        },
    );
    RemoteService::new(ServiceParts {
        pid: 9,
        start_time: 99,
        backings,
        engine: None,
        fills: None,
        publications: None,
        origin: None,
        imports: None,
        stock: None,
    })
}

async fn answer_of(service: &Arc<RemoteService>, request: request::Request) -> answer::Answer {
    match service.handle(request).await {
        Reply::Answer(answer) => answer,
        Reply::Background(outcome) => outcome.await,
        Reply::Fetch { outcome, .. } => outcome.await,
    }
}

fn refused(answer: &answer::Answer) -> Option<bool> {
    match answer {
        answer::Answer::Refused(refused) => Some(refused.retryable),
        _ => None,
    }
}

#[tokio::test]
async fn hello_answers_the_process_and_its_phase() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    let answer::Answer::Hello(status) =
        answer_of(&service, request::Request::Hello(wire::Hello {})).await
    else {
        panic!("hello answers a status");
    };
    assert_eq!(status.pid, 9);
    assert_eq!(status.start_time, 99);
    assert_eq!(status.phase, wire::Phase::Recovering as i32);
    service.set_serving();
    assert_eq!(service.phase(), Phase::Serving);
    assert_eq!(service.status().phase, wire::Phase::Serving as i32);
}

#[tokio::test]
async fn a_close_or_a_flush_while_recovering_is_refused_retryably() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    let close = request::Request::Close(wire::Close {
        kind: wire::BackingKind::Rootfs as i32,
        sandbox: sandbox().to_string(),
        execution: 1,
        backing: None,
    });
    assert_eq!(
        refused(&answer_of(&service, close.clone()).await),
        Some(true)
    );
    // An unspecified kind is the memory backing.
    let flush = request::Request::FlushMemory(wire::FlushMemory {
        sandbox: sandbox().to_string(),
        execution: 1,
        kind: wire::BackingKind::Unspecified as i32,
    });
    let flush_root = request::Request::FlushMemory(wire::FlushMemory {
        sandbox: sandbox().to_string(),
        execution: 1,
        kind: wire::BackingKind::Rootfs as i32,
    });
    assert_eq!(
        refused(&answer_of(&service, flush.clone()).await),
        Some(true)
    );
    service.set_serving();
    assert!(matches!(
        answer_of(&service, close).await,
        answer::Answer::Closed(_)
    ));
    assert_eq!(refused(&answer_of(&service, flush).await), Some(false));
    assert_eq!(refused(&answer_of(&service, flush_root).await), Some(false));
}

#[tokio::test]
async fn parts_this_process_lacks_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    service.set_serving();
    let requests = [
        request::Request::Fill(wire::Fill {
            job: b"{}".to_vec(),
            store: wire::FillStore::Hydration as i32,
        }),
        request::Request::Publish(wire::Publish {
            fence: 1,
            step: b"{}".to_vec(),
        }),
        request::Request::Store(wire::Store {
            objects: Vec::new(),
        }),
        request::Request::SeedPeers(wire::Record {
            json: b"{}".to_vec(),
        }),
        request::Request::ImportPeer(wire::Record {
            json: b"{}".to_vec(),
        }),
    ];
    for request in requests {
        assert_eq!(refused(&answer_of(&service, request).await), Some(false));
    }
    let fetch = request::Request::FetchDocument(wire::FetchDocument {
        key: "roots/x".into(),
        deadline_unix_millis: u64::MAX,
    });
    assert_eq!(
        refused(&answer_of(&service, fetch).await),
        Some(true),
        "a transfer with no origin may go to another node"
    );
    assert!(matches!(
        answer_of(
            &service,
            request::Request::ReleaseStock(wire::ReleaseStock {})
        )
        .await,
        answer::Answer::StockReleased(wire::StockReleased { devices: 0 })
    ));
}

#[tokio::test]
async fn held_manifests_answer_their_position() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    let update = wire::HeldManifests {
        at: Some(wire::HeldPosition { epoch: 2, seq: 5 }),
        replace: true,
        learned: vec![wire::HeldManifest {
            manifest: vec![1; 32],
            objects: vec![vec![2; 32]],
            canonical_manifest: None,
        }],
        forgotten: Vec::new(),
        deleted: Vec::new(),
    };
    let answer::Answer::HeldAt(position) =
        answer_of(&service, request::Request::HeldManifests(update)).await
    else {
        panic!("a held position");
    };
    assert_eq!((position.epoch, position.seq), (2, 5));
    assert_eq!(service.held_manifests().len(), 1);
}

#[tokio::test]
async fn a_flatten_of_an_undecodable_job_is_refused_and_a_bad_key_too() {
    let dir = tempfile::tempdir().unwrap();
    let service = service(dir.path());
    let answer = answer_of(
        &service,
        request::Request::Flatten(wire::Flatten {
            job: b"{broken".to_vec(),
        }),
    )
    .await;
    assert_eq!(refused(&answer), Some(false));
    assert!(matches!(
        answer_of(
            &service,
            request::Request::CancelFlatten(wire::CancelFlatten { key: None })
        )
        .await,
        answer::Answer::Closed(_)
    ));
}

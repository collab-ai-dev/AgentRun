use std::fs;
use std::path::Path;

use agentrun_artifact_format::Compression;
use agentrun_origin::{DirectoryOrigin, Origin};

use super::*;
use crate::FailureClass;
use crate::record::SendOrder;
use crate::target::{NoOrigin, OriginTarget};
use crate::testkit::{Checkpoint, Registry};

fn publisher(root: &Path) -> Publisher<OriginTarget, Registry> {
    let origin = Origin::Directory(DirectoryOrigin::new("o1", &root.join("origin")).unwrap());
    Publisher::new(
        PublicationStore::open(&root.join("published")).unwrap(),
        StepJournal::open(&root.join("state")).unwrap(),
        Arc::new(OriginTarget::new(origin)),
        Registry::default(),
        "agentrun-test 1",
        StepLanes::default(),
    )
}

#[test]
fn a_step_that_no_stopped_guest_waits_for_runs_aside() {
    let runtime = |name: &str| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name(name)
            .enable_all()
            .build()
            .unwrap()
    };
    let (serving, aside) = (runtime("serving"), runtime("aside"));
    let root = tempfile::tempdir().unwrap();
    let origin = DirectoryOrigin::new("o1", &root.path().join("origin")).unwrap();
    let registry = Arc::new(Registry::default());
    let publisher = Publisher::new(
        PublicationStore::open(&root.path().join("published")).unwrap(),
        StepJournal::open(&root.path().join("state")).unwrap(),
        Arc::new(OriginTarget::new(Origin::Directory(origin))),
        Arc::clone(&registry),
        "agentrun-test 1",
        StepLanes {
            background: Some(aside.handle().clone()),
            frames: Some(FramePool::new(2).unwrap()),
        },
    );
    let checkpoint = Checkpoint::new(root.path());
    let content = |record: StepRecord| match record.outcome {
        PublicationOutcome::Encoded { content } => content,
        other => panic!("not encoded: {other:?}"),
    };
    serving.block_on(async {
        let publish = |fence, step| {
            let publisher = publisher.clone();
            tokio::spawn(async move { publisher.publish(fence, step).await.unwrap() })
        };
        let encoded = publish(1, encode_step(&checkpoint)).await.unwrap();
        publish(2, send_step(&checkpoint, &encoded)).await.unwrap();
        assert_eq!(*registry.asked_on.lock(), "aside");
        // The pool's threads wrote the generation that one thread wrote, byte for byte: it has
        // the same name.
        let mut handoff = checkpoint.encode_order(Compression::Lz4);
        handoff.class = StepClass::Handoff;
        let step = PublicationStep::Encode(Box::new(handoff));
        let pooled = content(publish(3, step).await.unwrap());
        let alone = content(encoded);
        assert!(alone.memory_chain.is_some());
        assert_eq!(pooled.memory_chain, alone.memory_chain);
    });
}

#[tokio::test(flavor = "multi_thread")]
async fn a_handoff_s_steps_take_places_that_no_other_step_takes() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let root = tempfile::tempdir().unwrap();
    let publisher = publisher(root.path());
    let (running, leave) = (
        Arc::new(AtomicUsize::new(0)),
        Arc::new(AtomicBool::new(false)),
    );
    let steps: Vec<_> = (0..=HANDOFF_STEPS)
        .map(|_| {
            let (publisher, running, leave) =
                (publisher.clone(), Arc::clone(&running), Arc::clone(&leave));
            tokio::spawn(async move {
                let work = move |_: &_, _: &_| {
                    running.fetch_add(1, Ordering::SeqCst);
                    while !leave.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Ok(())
                };
                publisher.blocking(StepClass::Handoff, work).await.unwrap();
            })
        })
        .collect();
    while running.load(Ordering::SeqCst) < HANDOFF_STEPS {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    // Another step does not wait for them, and the handoff past the places does.
    publisher
        .blocking(StepClass::Background, |_, _| Ok(()))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(running.load(Ordering::SeqCst), HANDOFF_STEPS);
    leave.store(true, Ordering::SeqCst);
    for step in steps {
        step.await.unwrap();
    }
    assert_eq!(running.load(Ordering::SeqCst), HANDOFF_STEPS + 1);
}

fn encode_step(checkpoint: &Checkpoint) -> PublicationStep {
    PublicationStep::Encode(Box::new(checkpoint.encode_order(Compression::Lz4)))
}

fn send_step(checkpoint: &Checkpoint, record: &StepRecord) -> PublicationStep {
    let PublicationOutcome::Encoded { content } = &record.outcome else {
        panic!("not encoded: {record:?}");
    };
    PublicationStep::Send(SendOrder {
        artifact_id: checkpoint.artifact,
        manifest_digest: content.manifest_digest,
        uploads: BTreeMap::new(),
        peers_only: false,
        granted: Vec::new(),
        repair: None,
    })
}

fn files_under(dir: &Path) -> usize {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|e| e.unwrap().path())
                .map(|p| if p.is_dir() { files_under(&p) } else { 1 })
                .sum()
        })
        .unwrap_or(0)
}

#[tokio::test]
async fn a_repeated_request_is_answered_its_recorded_outcome() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let publisher = publisher(root.path());
    let encoded = publisher
        .publish(1, encode_step(&checkpoint))
        .await
        .unwrap();
    assert_eq!(encoded.fence, 1);
    assert_eq!(encoded.kind, StepKind::Encode);
    let again = publisher
        .publish(1, encode_step(&checkpoint))
        .await
        .unwrap();
    assert_eq!(again, encoded);
    assert_eq!(
        publisher.journal().read(&checkpoint.artifact).unwrap(),
        Some(encoded.clone())
    );

    let sent = publisher
        .publish(2, send_step(&checkpoint, &encoded))
        .await
        .unwrap();
    assert!(
        matches!(sent.outcome, PublicationOutcome::Sent { .. }),
        "{sent:?}"
    );
    // Below the fence: refused, whether the step ran or not.
    let error = publisher
        .publish(1, encode_step(&checkpoint))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        PublicationError::Fenced {
            fence: 1,
            current: 2,
            ..
        }
    ));

    // A restarted process answers the recorded outcome and stores nothing again.
    let stored = files_under(&root.path().join("origin"));
    let restarted = super::tests::publisher(root.path());
    let replay = restarted
        .publish(2, send_step(&checkpoint, &encoded))
        .await
        .unwrap();
    assert_eq!(replay, sent);
    assert_eq!(files_under(&root.path().join("origin")), stored);
}

#[tokio::test]
async fn an_acknowledged_outcome_is_forgotten_and_a_release_takes_the_closure() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let publisher = publisher(root.path());
    publisher
        .publish(3, encode_step(&checkpoint))
        .await
        .unwrap();
    assert!(publisher.acknowledge(checkpoint.artifact, 2).is_err());
    publisher.acknowledge(checkpoint.artifact, 3).unwrap();
    assert_eq!(
        publisher.journal().read(&checkpoint.artifact).unwrap(),
        None
    );
    assert!(publisher.store().closure_dir(&checkpoint.artifact).exists());
    publisher.release(checkpoint.artifact).unwrap();
    assert!(!publisher.store().closure_dir(&checkpoint.artifact).exists());
}

#[tokio::test]
async fn failures_are_recorded_with_their_class() {
    let root = tempfile::tempdir().unwrap();
    let publisher = publisher(root.path());

    let grown = Checkpoint::new(&root.path().join("grown"));
    let file = fs::OpenOptions::new()
        .write(true)
        .open(grown.dir.join("vmstate.bin"))
        .unwrap();
    file.set_len(1).unwrap();
    let record = publisher.publish(1, encode_step(&grown)).await.unwrap();
    let PublicationOutcome::Failed { class, .. } = &record.outcome else {
        panic!("{record:?}");
    };
    assert_eq!(*class, FailureClass::Terminal);

    let reclaimed = Checkpoint::new(&root.path().join("reclaimed"));
    fs::remove_dir_all(&reclaimed.dir).unwrap();
    let record = publisher.publish(1, encode_step(&reclaimed)).await.unwrap();
    assert_eq!(record.outcome, PublicationOutcome::Gone);
    assert_eq!(
        publisher.journal().read(&reclaimed.artifact).unwrap(),
        Some(record)
    );
}

#[tokio::test]
async fn a_node_with_no_origin_encodes_what_it_hands_over_and_refuses_a_send() {
    let root = tempfile::tempdir().unwrap();
    let publisher = Publisher::new(
        PublicationStore::open(&root.path().join("published")).unwrap(),
        StepJournal::open(&root.path().join("state")).unwrap(),
        Arc::new(NoOrigin),
        Registry::default(),
        "agentrun-test 1",
        StepLanes::default(),
    );
    let checkpoint = Checkpoint::new(root.path());
    let mut encode = checkpoint.encode_order(Compression::Lz4);
    // What a peer is to serve is named by its content.
    if let Some(crate::DiskPlan::Local(local)) = &mut encode.disk {
        local.content_names = true;
    }
    let encoded = publisher
        .publish(1, PublicationStep::Encode(Box::new(encode)))
        .await
        .unwrap();
    let send = send_step(&checkpoint, &encoded);
    let refused = publisher.publish(2, send.clone()).await.unwrap();
    let PublicationOutcome::Failed { class, reason, .. } = &refused.outcome else {
        panic!("{refused:?}");
    };
    // It waits for a configuration that names an origin.
    assert_eq!(*class, FailureClass::Blocked);
    assert!(reason.contains("no durable origin"), "{reason}");
    let PublicationStep::Send(mut order) = send else {
        panic!("{send:?}");
    };
    order.peers_only = true;
    let held = publisher
        .publish(3, PublicationStep::Send(order))
        .await
        .unwrap();
    assert!(
        matches!(held.outcome, PublicationOutcome::Held { .. }),
        "{held:?}"
    );
}

#[tokio::test]
async fn a_cancel_with_nothing_running_answers_at_once() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let publisher = publisher(root.path());
    publisher.cancel(checkpoint.artifact, 9).await.unwrap();
    let left = publisher
        .abort_uploads(&BTreeMap::from([(
            "objects/sha256:00.c".to_owned(),
            "16777216/no-such-upload".to_owned(),
        )]))
        .await;
    assert!(left.is_empty(), "{left:?}");
}

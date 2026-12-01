use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::CopyId;
use parking_lot::Mutex;

use super::*;
use crate::encode::encode;
use crate::error::{RefusedSnafu, StoppedSnafu};
use crate::record::Compression;
use crate::stop::Stop;
use crate::store::PublicationStore;
use crate::testkit::Checkpoint;

fn location() -> String {
    DurableLocation::new(
        "o1",
        agentrun_origin::RootCopy {
            root: ObjectDigest::of_bytes(b"root"),
            copy: CopyId::new_v7(),
        },
    )
    .unwrap()
    .to_string()
}

fn published() -> (EncodedContent, Vec<SentCopy>, ArtifactId) {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let encoded = encode(
        &store,
        &checkpoint.encode_order(Compression::Lz4),
        "agentrun-test 1",
        &Stop::new(),
    )
    .unwrap();
    let copies = encoded
        .objects()
        .into_iter()
        .map(|o| SentCopy {
            name: o.name,
            copy: CopyId::new_v7(),
            size: o.size,
            new: true,
        })
        .collect();
    (encoded.content(), copies, checkpoint.artifact)
}

#[test]
fn a_complete_list_makes_a_request() {
    let (content, copies, artifact) = published();
    let request = ReadyRequest::new(artifact, &content, &location(), copies.clone()).unwrap();
    assert_eq!(request.manifest_digest(), content.manifest_digest);
    assert_eq!(request.chains.len(), 2);
    assert!(request.copies.windows(2).all(|p| p[0].name < p[1].name));
    assert!(!request.indexed());
    assert_eq!(request.location.origin(), "o1");
}

#[test]
fn a_short_list_a_repeated_name_or_another_artifact_is_refused() {
    let (content, copies, artifact) = published();
    // Every blob and chain document is needed; a chain's other objects are not checked here.
    let manifest = Manifest::decode(content.manifest.as_bytes()).unwrap();
    let mut needed: BTreeSet<ObjectName> = manifest
        .blobs
        .iter()
        .map(|b| ObjectName::Content(b.digest))
        .collect();
    for chain in [content.memory_chain, content.rootfs_chain]
        .into_iter()
        .flatten()
    {
        needed.insert(ObjectName::Content(ObjectDigest::from_bytes(
            *chain.as_bytes(),
        )));
    }
    for missing in 0..copies.len() {
        let mut short = copies.clone();
        short.remove(missing);
        let outcome = ReadyRequest::new(artifact, &content, &location(), short);
        assert_eq!(
            outcome.is_err(),
            needed.contains(&copies[missing].name),
            "without {}",
            copies[missing].name
        );
    }
    let mut twice = copies.clone();
    twice.push(copies[0]);
    assert!(ReadyRequest::new(artifact, &content, &location(), twice).is_err());
    assert!(
        ReadyRequest::new(
            crate::testkit::artifact(),
            &content,
            &location(),
            copies.clone()
        )
        .is_err()
    );
    assert!(ReadyRequest::new(artifact, &content, "s3://elsewhere", copies.clone()).is_err());
    let mut forged = content.clone();
    forged.manifest_digest = agentrun_identity::ContentDigest::of_bytes(b"another");
    assert!(ReadyRequest::new(artifact, &forged, &location(), copies).is_err());
}

#[derive(Default)]
struct Store {
    lose: AtomicUsize,
    refuse: bool,
    ready_calls: AtomicUsize,
    indexed: Mutex<Vec<usize>>,
    answer_indexed: Mutex<Option<bool>>,
}

impl Readiness for Store {
    async fn index(&self, _artifact: ArtifactId, batch: &[SentCopy]) -> Result<(), BoxError> {
        self.indexed.lock().push(batch.len());
        Ok(())
    }

    async fn ready(&self, _request: &ReadyRequest, indexed: bool) -> Result<ReadyAnswer, BoxError> {
        self.ready_calls.fetch_add(1, Ordering::SeqCst);
        *self.answer_indexed.lock() = Some(indexed);
        if self.refuse {
            return Err(BoxError::new(RefusedSnafu { reason: "no" }.build()));
        }
        if self.lose.load(Ordering::SeqCst) > 0 {
            self.lose.fetch_sub(1, Ordering::SeqCst);
            // The transition committed; its answer was lost.
            return Err(BoxError::new(StoppedSnafu.build()));
        }
        Ok(ReadyAnswer::Ready)
    }
}

#[tokio::test]
async fn a_lost_answer_is_asked_again_and_answered_by_the_artifact() {
    let (content, copies, artifact) = published();
    let request = ReadyRequest::new(artifact, &content, &location(), copies).unwrap();
    let store = Store {
        lose: AtomicUsize::new(2),
        ..Store::default()
    };
    let answer = commit_ready(&store, &request, 4, Duration::from_millis(1))
        .await
        .unwrap();
    assert_eq!(answer, ReadyAnswer::Ready);
    assert_eq!(store.ready_calls.load(Ordering::SeqCst), 3);
    assert_eq!(*store.answer_indexed.lock(), Some(false));
}

#[tokio::test]
async fn a_refusal_is_not_asked_again() {
    let (content, copies, artifact) = published();
    let request = ReadyRequest::new(artifact, &content, &location(), copies).unwrap();
    let store = Store {
        refuse: true,
        ..Store::default()
    };
    let error = commit_ready(&store, &request, 4, Duration::from_millis(1))
        .await
        .unwrap_err();
    assert!(matches!(error, crate::PublicationError::Readiness { .. }));
    assert_eq!(store.ready_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_long_list_is_indexed_in_batches_first() {
    let (content, mut copies, artifact) = published();
    for i in 0..(READY_BATCH * 2) as u64 {
        copies.push(SentCopy {
            name: ObjectName::Content(ObjectDigest::of_bytes(&i.to_le_bytes())),
            copy: CopyId::new_v7(),
            size: 1,
            new: true,
        });
    }
    let total = copies.len();
    let request = ReadyRequest::new(artifact, &content, &location(), copies).unwrap();
    assert!(request.indexed());
    let store = Store::default();
    commit_ready(&store, &request, 1, Duration::ZERO)
        .await
        .unwrap();
    let batches = store.indexed.lock().clone();
    assert_eq!(batches.len(), total.div_ceil(READY_BATCH));
    assert!(batches.iter().all(|b| *b <= READY_BATCH));
    assert_eq!(batches.iter().sum::<usize>(), total);
    assert_eq!(*store.answer_indexed.lock(), Some(true));
}

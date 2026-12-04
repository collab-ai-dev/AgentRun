use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use agentrun_artifact_format::Region;
use agentrun_artifact_format::VmmIdentity;
use parking_lot::Mutex;

use super::*;
use crate::error::StoppedSnafu;
use crate::memory::{SeedInput, encode_seed};
use crate::record::Compression;
use crate::stop::Stop;
use crate::store::PublicationStore;
use crate::testkit::{Checkpoint, PAGE, PAGES};

/// Two distinct chains of one checkpoint: A and B.
fn chains() -> (ArtifactId, SelectedResult, SelectedResult) {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let regions = [Region {
        guest_base: 0,
        len: PAGES * PAGE,
    }];
    let mut results = [Compression::Lz4, Compression::None].map(|compression| {
        let memory = encode_seed(
            &store,
            &SeedInput {
                image: &checkpoint.dir.join("memory.bin"),
                state: &checkpoint.dir.join("vmstate.bin"),
                regions: &regions,
                vmm: VmmIdentity {
                    backend: "firecracker".to_owned(),
                    snapshot_format: "firecracker-14".to_owned(),
                    cpu_template: "T2S".to_owned(),
                },
                compression,
                subject: checkpoint.artifact,
                producer: "agentrun-test 1",
            },
            &Stop::new(),
        )
        .unwrap();
        Some(SelectedResult {
            document: memory.document,
            objects: memory.objects,
        })
    });
    let a = results[0].take().unwrap();
    let b = results[1].take().unwrap();
    assert_ne!(a.identity(), b.identity());
    (checkpoint.artifact, a, b)
}

/// The node database and the sandbox's shard, in memory.
struct Stores {
    row: Mutex<Option<PendingEncode>>,
    artifact_chain: Mutex<Option<ChainIdentity>>,
    sandbox_chain: Mutex<Option<ChainIdentity>>,
    sandbox_moved: AtomicBool,
    fail_artifact_install: AtomicUsize,
    writes: AtomicUsize,
}

impl Stores {
    fn pending(artifact: ArtifactId) -> Self {
        Stores {
            row: Mutex::new(Some(PendingEncode {
                artifact_id: artifact,
                owner: EncodeOwner::Pause,
                state: EncodeState::Pending,
                selected: None,
            })),
            artifact_chain: Mutex::new(None),
            sandbox_chain: Mutex::new(None),
            sandbox_moved: AtomicBool::new(false),
            fail_artifact_install: AtomicUsize::new(0),
            writes: AtomicUsize::new(0),
        }
    }
}

fn project(slot: &Mutex<Option<ChainIdentity>>, result: &SelectedResult) -> Projection {
    let mut slot = slot.lock();
    let projection = match *slot {
        None => Projection::Installed,
        Some(chain) if chain == result.identity() => Projection::Equal,
        Some(previous) => Projection::Repaired { previous },
    };
    *slot = Some(result.identity());
    projection
}

impl EncodeStores for Stores {
    async fn pending(&self, _artifact: ArtifactId) -> Result<Option<PendingEncode>, BoxError> {
        Ok(self.row.lock().clone())
    }

    async fn select(
        &self,
        _artifact: ArtifactId,
        result: &SelectedResult,
    ) -> Result<Selection, BoxError> {
        let mut row = self.row.lock();
        let Some(row) = row.as_mut() else {
            return Ok(Selection::Gone);
        };
        if let Some(selected) = &row.selected {
            return Ok(Selection::Adopted(Box::new(selected.clone())));
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        row.state = EncodeState::Selected;
        row.selected = Some(result.clone());
        Ok(Selection::Selected)
    }

    async fn install_artifact(
        &self,
        _artifact: ArtifactId,
        result: &SelectedResult,
    ) -> Result<Projection, BoxError> {
        if self.fail_artifact_install.load(Ordering::SeqCst) > 0 {
            self.fail_artifact_install.fetch_sub(1, Ordering::SeqCst);
            return Err(BoxError::new(StoppedSnafu.build()));
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        Ok(project(&self.artifact_chain, result))
    }

    async fn install_sandbox(
        &self,
        _artifact: ArtifactId,
        result: &SelectedResult,
    ) -> Result<Projection, BoxError> {
        if self.sandbox_moved.load(Ordering::SeqCst) {
            return Ok(Projection::Moved);
        }
        self.writes.fetch_add(1, Ordering::SeqCst);
        Ok(project(&self.sandbox_chain, result))
    }

    async fn finish(&self, _artifact: ArtifactId) -> Result<(), BoxError> {
        *self.row.lock() = None;
        Ok(())
    }
}

#[tokio::test]
async fn a_failed_install_is_retried_from_the_selected_result_without_encoding() {
    let (artifact, a, _) = chains();
    let stores = Stores::pending(artifact);
    stores.fail_artifact_install.store(1, Ordering::SeqCst);
    let error = settle(&stores, artifact, || async { Ok(a.clone()) })
        .await
        .unwrap_err();
    assert_eq!(error.class(), crate::FailureClass::Retryable);
    // The row stays selected with A; nothing names A yet.
    let row = stores.row.lock().clone().unwrap();
    assert_eq!(row.state, EncodeState::Selected);
    assert_eq!(
        row.selected.as_ref().map(SelectedResult::identity),
        Some(a.identity())
    );
    assert_eq!(*stores.artifact_chain.lock(), None);
    // The retry installs A and never encodes.
    let settled = settle(&stores, artifact, || async {
        panic!("a selected row is never encoded again")
    })
    .await
    .unwrap();
    let Settled::Installed {
        result,
        encoded,
        repairs,
    } = settled
    else {
        panic!("not installed");
    };
    assert_eq!(result.identity(), a.identity());
    assert!(!encoded);
    assert_eq!(repairs, 0);
    assert_eq!(*stores.artifact_chain.lock(), Some(a.identity()));
    assert_eq!(*stores.sandbox_chain.lock(), Some(a.identity()));
    assert!(stores.row.lock().is_none());
}

#[tokio::test]
async fn a_crash_before_select_encodes_again_and_installs_only_the_second_chain() {
    let (artifact, _, b) = chains();
    let stores = Stores::pending(artifact);
    let error = settle(&stores, artifact, || async { StoppedSnafu.fail() })
        .await
        .unwrap_err();
    assert!(matches!(error, crate::PublicationError::Stopped { .. }));
    assert_eq!(stores.writes.load(Ordering::SeqCst), 0);
    let settled = settle(&stores, artifact, || async { Ok(b.clone()) })
        .await
        .unwrap();
    assert!(matches!(settled, Settled::Installed { encoded: true, .. }));
    assert_eq!(*stores.artifact_chain.lock(), Some(b.identity()));
    assert_eq!(*stores.sandbox_chain.lock(), Some(b.identity()));
}

#[tokio::test]
async fn a_planted_chain_is_repaired_and_counted() {
    let (artifact, a, b) = chains();
    let stores = Stores::pending(artifact);
    *stores.artifact_chain.lock() = Some(b.identity());
    let before = crate::ENCODE_METRICS.repairs_total.value();
    let settled = settle(&stores, artifact, || async { Ok(a.clone()) })
        .await
        .unwrap();
    assert!(matches!(settled, Settled::Installed { repairs: 1, .. }));
    assert_eq!(*stores.artifact_chain.lock(), Some(a.identity()));
    assert!(crate::ENCODE_METRICS.repairs_total.value() > before);
}

#[tokio::test]
async fn an_encode_that_lost_its_select_adopts_the_selected_result() {
    let (artifact, a, b) = chains();
    let stores = Stores::pending(artifact);
    // Another caller selected A while this one encoded B.
    let theirs = a.clone();
    let settled = settle(&stores, artifact, || async {
        stores.select(artifact, &theirs).await.unwrap();
        Ok(b.clone())
    })
    .await
    .unwrap();
    let Settled::Installed {
        result, encoded, ..
    } = settled
    else {
        panic!("not installed");
    };
    assert_eq!(result.identity(), a.identity());
    assert!(!encoded);
    assert_eq!(*stores.artifact_chain.lock(), Some(a.identity()));
}

#[tokio::test]
async fn a_gone_row_writes_nothing_and_a_moved_sandbox_is_left() {
    let (artifact, a, _) = chains();
    let stores = Stores::pending(artifact);
    *stores.row.lock() = None;
    let settled = settle(&stores, artifact, || async { Ok(a.clone()) })
        .await
        .unwrap();
    assert_eq!(settled, Settled::Gone);
    assert_eq!(stores.writes.load(Ordering::SeqCst), 0);

    let stores = Stores::pending(artifact);
    stores.sandbox_moved.store(true, Ordering::SeqCst);
    settle(&stores, artifact, || async { Ok(a.clone()) })
        .await
        .unwrap();
    assert_eq!(*stores.artifact_chain.lock(), Some(a.identity()));
    assert_eq!(*stores.sandbox_chain.lock(), None);
}

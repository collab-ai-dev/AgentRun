use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ContentDigest, OperationId};
use agentrun_remote_reads::{Engine, EngineSettings};

use super::{CANCELLED, ORDER, PeerImports, link_held};
use crate::clock::unix_millis;
use crate::peer::client::PeerFailure;
use crate::peer::{ClientSettings, PeerClient, RangeIdentity};
use crate::records::peer::{CancelPeerImport, ImportLimits, NamedPeer, PeerImport, SizedDigest};
use crate::testkit::{artifact, content};

fn imports(root: &std::path::Path, held: Vec<std::path::PathBuf>) -> Arc<PeerImports> {
    PeerImports::new(
        PeerClient::new(
            RangeIdentity::from_secret(&[1; 32]).unwrap(),
            "node/1".into(),
            ClientSettings::default(),
        ),
        root.to_path_buf(),
        held,
        Engine::new(EngineSettings::default()).scheduler().clone(),
    )
}

fn request(deadline: u64) -> PeerImport {
    let ObjectName::Content(root) = content(b"root") else {
        unreachable!()
    };
    PeerImport {
        attempt: OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
        holder: "node/1".into(),
        artifact: artifact(),
        manifest: ContentDigest::of_bytes(b"manifest"),
        root,
        source: NamedPeer {
            endpoint: "ab".repeat(32),
            instance: "peer/1".into(),
            // Nothing listens here: the import fails at the peer, after it binds.
            addresses: vec!["127.0.0.1:9".parse().unwrap()],
        },
        limits: ImportLimits {
            objects: 10,
            bytes: 1 << 20,
            document_bytes: 1 << 20,
            depth: 4,
        },
        deadline_unix_millis: deadline,
    }
}

#[tokio::test]
async fn an_import_out_of_bounds_is_refused_before_a_worker() {
    let dir = tempfile::tempdir().unwrap();
    let imports = imports(dir.path(), Vec::new());
    let error = imports.import(request(unix_millis())).await.unwrap_err();
    assert!(!error.refusal().1);
    assert!(!dir.path().join("attempts").exists(), "nothing is bound");
}

#[tokio::test]
async fn an_attempt_binds_one_request_and_a_cancel_fences_it_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let imports = imports(dir.path(), Vec::new());
    let first = request(unix_millis() + 5_000);
    assert!(
        imports.import(first.clone()).await.is_err(),
        "the peer cannot be dialed"
    );
    let attempt = dir.path().join("attempts").join(first.attempt.to_string());
    assert!(
        attempt.join(ORDER).exists(),
        "the worker bound the attempt first"
    );
    let mut other = first.clone();
    other.limits.objects = 11;
    let error = imports.import(other).await.unwrap_err();
    assert!(
        !error.refusal().1,
        "a different request for the attempt is invalid"
    );
    imports
        .cancel(CancelPeerImport {
            attempt: first.attempt,
            holder: "node/1".into(),
        })
        .await
        .unwrap();
    assert!(attempt.join(CANCELLED).exists());
    let error = imports.import(first).await.unwrap_err();
    assert!(!error.refusal().1, "a cancelled attempt is fenced");
}

#[test]
fn a_held_object_is_linked_at_its_size_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    std::fs::create_dir_all(&store).unwrap();
    let name = content(b"object");
    std::fs::write(store.join(name.to_string()), b"object").unwrap();
    let ObjectName::Content(digest) = name else {
        unreachable!()
    };
    let target = dir.path().join("linked");
    assert!(link_held(
        std::slice::from_ref(&store),
        &SizedDigest { digest, size: 6 },
        &target
    ));
    assert_eq!(std::fs::read(&target).unwrap(), b"object");
    assert!(!link_held(
        &[store],
        &SizedDigest { digest, size: 7 },
        &dir.path().join("x")
    ));
}

#[tokio::test]
async fn imports_of_one_closure_take_turns_and_wait_no_longer_than_their_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let imports = imports(dir.path(), Vec::new());
    let first = imports.turn_of(artifact());
    let held = first.lock().await;
    // A second import of the same closure waits for the first: it links what the first
    // installed instead of fetching it again.
    let mut again = request(unix_millis() + 300);
    again.attempt = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c4").unwrap();
    let started = std::time::Instant::now();
    let error = imports.import(again).await.unwrap_err();
    assert!(error.to_string().contains("deadline"), "{error}");
    assert!(started.elapsed() >= std::time::Duration::from_millis(200));
    assert!(
        !dir.path().join("attempts").exists(),
        "nothing is bound while it waits"
    );
    drop(held);
    drop(first);
    // Every turn ended: the next asks forget them.
    let _ = imports.turn_of(artifact());
    assert_eq!(imports.turns(), 1);
}

#[tokio::test]
async fn a_read_answered_busy_is_asked_again_until_its_deadline() {
    use std::sync::atomic::{AtomicU32, Ordering};

    // Busy twice (the provider's view of the members trails the cell), then served.
    let asked = AtomicU32::new(0);
    let until = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    let answer = super::while_busy(until, || async {
        if asked.fetch_add(1, Ordering::SeqCst) < 2 {
            Err(PeerFailure::Busy)
        } else {
            Ok(7u32)
        }
    })
    .await;
    assert!(matches!(answer, Ok(7)));
    assert_eq!(asked.load(Ordering::SeqCst), 3);

    // Busy until the deadline: asked at 0, 100 and 300 ms (the pause doubles); the next ask
    // would start past the deadline, so the busy answer is the read's.
    let asked = AtomicU32::new(0);
    let started = tokio::time::Instant::now();
    let until = started + std::time::Duration::from_millis(500);
    let answer: std::result::Result<u32, PeerFailure> = super::while_busy(until, || async {
        asked.fetch_add(1, Ordering::SeqCst);
        Err(PeerFailure::Busy)
    })
    .await;
    assert!(matches!(answer, Err(PeerFailure::Busy)));
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
    assert_eq!(asked.load(Ordering::SeqCst), 3);

    // An instant already past asks once.
    let asked = AtomicU32::new(0);
    let answer: std::result::Result<u32, PeerFailure> =
        super::while_busy(tokio::time::Instant::now(), || async {
            asked.fetch_add(1, Ordering::SeqCst);
            Err(PeerFailure::Busy)
        })
        .await;
    assert!(matches!(answer, Err(PeerFailure::Busy)));
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    // Any other answer is not asked again.
    let asked = AtomicU32::new(0);
    let answer: std::result::Result<u32, PeerFailure> = super::while_busy(until, || async {
        asked.fetch_add(1, Ordering::SeqCst);
        Err(PeerFailure::Refused {
            reason: "no".into(),
            retryable: false,
        })
    })
    .await;
    assert!(matches!(answer, Err(PeerFailure::Refused { .. })));
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

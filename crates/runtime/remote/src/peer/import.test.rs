use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ContentDigest, OperationId};
use agentrun_remote_reads::{Engine, EngineSettings, RequestClass};

use super::{CANCELLED, Gather, ORDER, PeerImports, link_held};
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
        sole_source: false,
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

#[tokio::test(start_paused = true)]
async fn a_busy_source_is_waited_out_until_the_deadline_and_a_refusal_is_not() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use tokio::time::Instant;

    let asked = AtomicU32::new(0);
    // Busy `times` times, then `last`.
    let ask = |times: u32, last: fn() -> std::result::Result<u32, PeerFailure>| {
        let asked = &asked;
        asked.store(0, Ordering::SeqCst);
        move || async move {
            if asked.fetch_add(1, Ordering::SeqCst) < times {
                Err(PeerFailure::Busy { granted: None })
            } else {
                last()
            }
        }
    };
    let served = || Ok(7);

    // The provider's view of the members trails the cell: 50, 100, 200 and 400 ms of pauses.
    let started = Instant::now();
    let until = started + Duration::from_secs(20);
    let answer = super::while_busy(until, "a document", ask(4, served)).await;
    assert!(matches!(answer, Ok(7)));
    assert_eq!(asked.load(Ordering::SeqCst), 5);
    assert_eq!(started.elapsed(), Duration::from_millis(750));

    // Busy past the deadline: the pauses go no higher than 500 ms, and no ask starts after it.
    let started = Instant::now();
    let until = started + Duration::from_secs(2);
    let answer = super::while_busy(until, "a document", ask(u32::MAX, served)).await;
    assert!(matches!(answer, Err(PeerFailure::Busy { .. })));
    assert_eq!(asked.load(Ordering::SeqCst), 7);
    assert_eq!(started.elapsed(), Duration::from_millis(1_750));

    // An instant already past asks once.
    let answer = super::while_busy(Instant::now(), "a document", ask(u32::MAX, served)).await;
    assert!(matches!(answer, Err(PeerFailure::Busy { .. })));
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    // Any other answer is the read's.
    let refused = || {
        Err(PeerFailure::Refused {
            reason: "no".into(),
            retryable: false,
        })
    };
    let until = Instant::now() + Duration::from_secs(20);
    let answer = super::while_busy(until, "a document", ask(1, refused)).await;
    assert!(matches!(answer, Err(PeerFailure::Refused { .. })));
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

#[test]
fn an_import_waits_with_the_starts_and_a_round_with_the_fills() {
    assert_eq!(Gather::Import.class(), RequestClass::Startup);
    assert_eq!(Gather::Ahead.class(), RequestClass::MemoryFill);
}

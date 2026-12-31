use std::sync::Arc;

use agentrun_artifact_format::{ChainRef, ObjectName, SizedObject};
use agentrun_identity::{ChainIdentity, ContentDigest, ObjectDigest, OperationId};
use agentrun_remote_reads::{Engine, EngineSettings, RequestClass};

use super::{
    CANCELLED, Gather, ORDER, PeerImports, Placed, agrees, copy_whole, link_held, objects_of,
};
use crate::clock::unix_millis;
use crate::fill::StoreDirs;
use crate::peer::{ClientSettings, PeerClient, RangeIdentity};
use crate::records::peer::{CancelPeerImport, ImportLimits, NamedPeer, PeerImport, SizedDigest};
use crate::testkit::{artifact, content, memory_chain};

fn imports(root: &std::path::Path, held: Vec<std::path::PathBuf>) -> Arc<PeerImports> {
    PeerImports::new(
        PeerClient::new(
            RangeIdentity::from_secret(&[1; 32]).unwrap(),
            "node/1".into(),
            ClientSettings::default(),
        ),
        root.to_path_buf(),
        held,
        None,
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

#[test]
fn an_import_waits_with_the_starts_and_a_round_with_the_fills() {
    assert_eq!(Gather::Import.class(), RequestClass::Startup);
    assert_eq!(Gather::Ahead.class(), RequestClass::MemoryFill);
}

/// An import that fails later loses nothing it fetched: the store has it, and the next attempt
/// links it.
#[tokio::test(flavor = "multi_thread")]
async fn an_import_s_objects_are_in_the_store_too_and_the_next_attempt_links_them() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = b"an object of a closure".repeat(1_000);
    let ObjectName::Content(digest) = content(&bytes) else {
        unreachable!()
    };
    let object = SizedDigest {
        digest,
        size: bytes.len() as u64,
    };
    let store_dir = dir.path().join("hydrated");
    std::fs::create_dir_all(&store_dir).unwrap();
    let store = Arc::new(StoreDirs::new(vec![store_dir.clone()], 95));
    let imports = PeerImports::new(
        PeerClient::new(
            RangeIdentity::from_secret(&[1; 32]).unwrap(),
            "node/1".into(),
            ClientSettings::default(),
        ),
        dir.path().join("imports"),
        vec![store_dir.clone()],
        Some(store),
        Engine::new(EngineSettings::default()).scheduler().clone(),
    );
    let into = |attempt: &str| {
        let attempt = dir.path().join("imports/attempts").join(attempt);
        let objects = attempt.join("objects");
        let placed = imports
            .link_or_place(&[object], &attempt, &objects)
            .unwrap();
        (placed, objects.join(content(&bytes).to_string()))
    };
    let (placed, target) = into("first");
    let [
        (
            _,
            Placed::Import {
                store: Some(at),
                own,
            },
        ),
    ] = placed.as_slice()
    else {
        panic!("{placed:?}");
    };
    assert_eq!(own.target, target);
    assert!(at.target.starts_with(&store_dir) && !target.exists());

    // As a fetch leaves it.
    std::fs::write(&at.target, &bytes).unwrap();
    let (placed, target) = into("second");
    assert!(placed.is_empty(), "{placed:?}");
    assert_eq!(std::fs::read(target).unwrap(), bytes);
}

/// A root whose list of a chain lacks an object that the chain's document names, or gives it another
/// size, describes no closure that a guest could start from.
#[test]
fn a_root_s_list_names_what_its_chain_needs() {
    let chain = memory_chain(4);
    let document = chain.text.as_bytes();
    let named = objects_of(document).unwrap();
    assert!(named.len() > 3);
    let listed = |objects: &[(ObjectName, u64)]| ChainRef {
        document: ChainIdentity::from_bytes(*ObjectDigest::of_bytes(document).as_bytes()),
        objects: (objects.iter())
            .map(|&(name, size)| SizedObject { name, size })
            .collect(),
    };
    agrees(&listed(&named), document).unwrap();
    // More than the chain needs is no harm.
    let mut more = named.clone();
    more.push((content(b"of another chain"), 16));
    agrees(&listed(&more), document).unwrap();

    let error = agrees(&listed(&named[1..]), document).unwrap_err();
    assert!(!error.refusal().1, "{error}");
    let mut other = named.clone();
    other[0].1 += 1;
    assert!(agrees(&listed(&other), document).is_err());
    assert!(agrees(&listed(&named), b"{}").is_err());
}

/// A copy across filesystems is one only where its bytes are the object's.
#[test]
fn a_copy_that_is_not_the_object_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (source, target) = (dir.path().join("held"), dir.path().join("copy"));
    let bytes = vec![7u8; (2 << 20) + 5];
    let object = SizedDigest {
        digest: ObjectDigest::of_bytes(&bytes),
        size: bytes.len() as u64,
    };
    std::fs::write(&source, &bytes).unwrap();
    assert!(copy_whole(&source, &object, &target).unwrap());
    assert_eq!(std::fs::read(&target).unwrap(), bytes);

    let mut bad = bytes;
    bad[1 << 20] ^= 1;
    std::fs::write(&source, &bad).unwrap();
    assert!(!copy_whole(&source, &object, &target).unwrap());
    assert!(!target.exists());
}

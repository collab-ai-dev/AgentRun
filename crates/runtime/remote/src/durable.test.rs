use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use agentrun_origin::{DirectoryOrigin, Origin, PhysicalCopy};
use agentrun_remote_reads::{Engine, EngineSettings, OriginSource, ReadKind, RemoteSource};
use bytes::Bytes;
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{
    DurableOrigin, FILES_AT_ONCE, FetchInto, FetchPurpose, FilePlaces, StoreSource,
    URGENT_FILE_BYTES, check_root, parse_object,
};
use crate::documents::DocumentFetches;
use crate::fill::{FillSettings, FillSources, Fills, StoreDirs};
use crate::testkit::{MemorySource, artifact, content, copy};

fn durable(root: &std::path::Path) -> DurableOrigin {
    durable_over(root, Engine::new(EngineSettings::default()))
}

fn durable_over(root: &std::path::Path, engine: Arc<Engine>) -> DurableOrigin {
    let origin = DirectoryOrigin::new("drill", &root.join("origin")).unwrap();
    let source = Arc::new(OriginSource::new(Origin::Directory(origin)));
    durable_from(root, engine, source)
}

/// One whose files are read from `source`.
fn durable_from(
    root: &std::path::Path,
    engine: Arc<Engine>,
    source: Arc<dyn RemoteSource>,
) -> DurableOrigin {
    let origin = Origin::Directory(DirectoryOrigin::new("drill", &root.join("origin")).unwrap());
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![root.join("hydrated")], 95)),
        None,
        FillSources {
            indexes: Default::default(),
            engine: Arc::clone(&engine),
            cache: None,
            sources: vec![source],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: false,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    );
    DurableOrigin::new(
        origin,
        engine.scheduler().clone(),
        DocumentFetches::default(),
        fills,
    )
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(30)
}

#[tokio::test(flavor = "multi_thread")]
async fn objects_are_stored_once_and_found_present_after() {
    let dir = tempfile::tempdir().unwrap();
    let durable = durable(dir.path());
    let body = vec![7u8; 70_000];
    let name = content(&body);
    let file = dir.path().join("object");
    std::fs::write(&file, &body).unwrap();
    let key = PhysicalCopy::new(name, copy()).key();
    let objects = || {
        vec![
            (
                key.clone(),
                StoreSource::File {
                    path: file.clone(),
                    size: body.len() as u64,
                    digest: name.to_string(),
                },
            ),
            (
                "documents/a".to_string(),
                StoreSource::Bytes {
                    data: Bytes::from_static(b"document"),
                    digest: String::new(),
                },
            ),
        ]
    };
    let first = durable.store(objects()).await.unwrap();
    assert_eq!(first.objects, 2);
    assert_eq!(first.sent_bytes, body.len() as u64 + 8);
    let again = durable.store(objects()).await.unwrap();
    assert_eq!(again.present_bytes, body.len() as u64 + 8);
    let forged = vec![(
        "documents/b".to_string(),
        StoreSource::Bytes {
            data: Bytes::from_static(b"forged"),
            digest: content(b"other").to_string(),
        },
    )];
    assert!(
        durable.store(forged).await.is_err(),
        "bytes that are not their digest"
    );
    let missing = vec![(
        "documents/c".to_string(),
        StoreSource::File {
            path: dir.path().join("absent"),
            size: 1,
            digest: String::new(),
        },
    )];
    assert!(durable.store(missing).await.is_err());
}

/// A start waits for the files, from the beginning on.
fn waited() -> watch::Receiver<FetchPurpose> {
    watch::channel(FetchPurpose::StartWaits).1
}

#[test]
fn a_start_s_small_files_are_urgent_and_what_later_starts_need_is_a_fill() {
    let kinds = |purpose: FetchPurpose| [4_096, URGENT_FILE_BYTES + 1].map(|n| purpose.kind(n));
    assert_eq!(
        kinds(FetchPurpose::StartWaits),
        [
            ReadKind::Startup { urgent: true },
            ReadKind::Startup { urgent: false }
        ]
    );
    assert_eq!(kinds(FetchPurpose::LaterStarts), [ReadKind::Fill; 2]);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_fetched_whole_and_a_failed_fetch_leaves_no_part() {
    let dir = tempfile::tempdir().unwrap();
    let durable = durable(dir.path());
    let body: Vec<u8> = (0..(5 << 20)).map(|i| (i % 251) as u8).collect();
    let name = content(&body);
    let key = PhysicalCopy::new(name, copy()).key();
    durable
        .store(vec![(
            key.clone(),
            StoreSource::Bytes {
                data: Bytes::from(body.clone()),
                digest: String::new(),
            },
        )])
        .await
        .unwrap();
    let target = dir.path().join("restore").join("memory");
    let bytes = durable
        .fetch_files(
            vec![FetchInto {
                object: key.clone(),
                size: body.len() as u64,
                path: target.clone(),
                source: None,
            }],
            None,
            soon(),
            waited(),
        )
        .await
        .unwrap();
    assert_eq!(bytes, body.len() as u64);
    assert_eq!(std::fs::read(&target).unwrap(), body);
    let absent = dir.path().join("restore").join("absent");
    let error = durable
        .fetch_files(
            vec![FetchInto {
                object: PhysicalCopy::new(content(b"nothing"), copy()).key(),
                size: 7,
                path: absent.clone(),
                source: None,
            }],
            None,
            soon(),
            waited(),
        )
        .await;
    assert!(error.is_err());
    assert!(!absent.exists());
    let leftovers: Vec<_> = std::fs::read_dir(dir.path().join("restore"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(
        leftovers.len(),
        1,
        "every file a failed fetch did not finish is gone: {leftovers:?}"
    );
    // What it finished stays whole, for its caller to keep.
    let first = dir.path().join("restore").join("first");
    let file = |object, path: &std::path::Path| FetchInto {
        object,
        size: body.len() as u64,
        path: path.to_owned(),
        source: None,
    };
    let missing = PhysicalCopy::new(content(b"nothing"), copy()).key();
    let mut files = vec![file(key.clone(), &first)];
    // More objects than are fetched at once, so that the first ends before the missing one is
    // asked for.
    for n in 0..FILES_AT_ONCE {
        let mut other = body.to_vec();
        other[0] = !(n as u8);
        let key = PhysicalCopy::new(content(&other), copy()).key();
        let stored = StoreSource::Bytes {
            data: Bytes::from(other),
            digest: String::new(),
        };
        durable.store(vec![(key.clone(), stored)]).await.unwrap();
        let path = dir.path().join("restore").join(format!("more-{n}"));
        files.push(file(key, &path));
    }
    files.push(file(missing, &absent));
    assert!(
        durable
            .fetch_files(files, None, soon(), waited())
            .await
            .is_err()
    );
    let whole = std::fs::read_dir(dir.path().join("restore")).unwrap();
    let sizes: Vec<u64> = (whole.flatten())
        .map(|entry| entry.metadata().unwrap().len())
        .collect();
    assert!(sizes.len() > 1, "{sizes:?}");
    assert!(
        sizes.iter().all(|size| *size == body.len() as u64),
        "{sizes:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_document_is_fetched_whole_and_bounded_by_its_kind() {
    let dir = tempfile::tempdir().unwrap();
    let durable = durable(dir.path());
    durable
        .store(vec![(
            "chains/doc".to_string(),
            StoreSource::Bytes {
                data: Bytes::from_static(b"{\"chain\":1}"),
                digest: String::new(),
            },
        )])
        .await
        .unwrap();
    let document = durable.fetch_document("chains/doc", soon()).await.unwrap();
    assert_eq!(document.bytes().as_ref(), b"{\"chain\":1}");
    assert!(
        durable
            .fetch_document("chains/absent", soon())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn an_object_is_read_whole_before_it_counts_as_held() {
    let dir = tempfile::tempdir().unwrap();
    let durable = durable(dir.path());
    let bytes = Bytes::from(vec![7u8; 300_000]);
    let digest = ObjectDigest::of_bytes(&bytes);
    let mut other = bytes.to_vec();
    other[299_999] = 8;
    for (key, data) in [("objects/a.1", bytes), ("objects/a.2", Bytes::from(other))] {
        let source = StoreSource::Bytes {
            data,
            digest: String::new(),
        };
        durable.store(vec![(key.to_owned(), source)]).await.unwrap();
    }
    let holds = async |key: &str, size: u64| durable.holds(key, &digest, size, soon()).await;
    assert!(holds("objects/a.1", 300_000).await.unwrap());
    assert!(!holds("objects/a.1", 299_999).await.unwrap());
    assert!(!holds("objects/a.2", 300_000).await.unwrap());
    assert!(!holds("objects/a.3", 300_000).await.unwrap());
}

#[test]
fn a_root_is_checked_against_its_name_before_it_is_read() {
    let agentrun_artifact_format::ObjectName::Content(name) = content(b"not a root") else {
        unreachable!()
    };
    let manifest = agentrun_identity::ContentDigest::of_bytes(b"m");
    assert!(check_root(b"other bytes", &name, &artifact(), &manifest).is_err());
    let error = check_root(b"not a root", &name, &artifact(), &manifest).unwrap_err();
    assert!(!error.refusal().1);
}

#[test]
fn an_object_is_named_by_its_copy_key_or_its_name() {
    let name = content(b"x");
    let key = PhysicalCopy::new(name, copy()).key();
    let object = parse_object(&key, 1).unwrap();
    assert_eq!(object.copy, Some(copy()));
    let object = parse_object(&name.to_string(), 1).unwrap();
    assert_eq!(object.copy, None);
    assert!(parse_object("junk", 1).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_root_or_a_document_no_holder_is_hinted_for_notes_an_interest_of_its_kind_and_reads_the_origin()
 {
    use agentrun_remote_reads::InterestKind;

    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(EngineSettings::default());
    let durable = durable_over(dir.path(), Arc::clone(&engine));
    let client = crate::peer::PeerClient::new(
        crate::peer::RangeIdentity::from_secret(&[3; 32]).unwrap(),
        "node-a/1".into(),
        crate::peer::ClientSettings::default(),
    );
    durable.set_peers(super::DocumentPeers::new(Arc::clone(&engine), client));

    // A chain document, by its content name.
    let bytes = b"{\"chain\":2}";
    let name = content(bytes);
    let key = PhysicalCopy::new(name, copy()).key();
    durable
        .store(vec![(
            key.clone(),
            StoreSource::Bytes {
                data: Bytes::from_static(bytes),
                digest: String::new(),
            },
        )])
        .await
        .unwrap();
    let document = durable.fetch_document(&key, soon()).await.unwrap();
    assert_eq!(document.bytes().as_ref(), bytes);
    let agentrun_artifact_format::ObjectName::Content(digest) = name else {
        unreachable!()
    };
    let noted = engine
        .discovery()
        .lock()
        .interests(tokio::time::Instant::now());
    assert_eq!(noted.len(), 1);
    assert_eq!(noted[0].digest, digest);
    assert_eq!(noted[0].kind, InterestKind::Document);
    assert_eq!((noted[0].tenant, noted[0].artifact), (None, None));

    // A root: its interest names the artifact and the tenant it reads for, though the origin
    // holds no such root.
    let root = content(b"a root");
    let agentrun_artifact_format::ObjectName::Content(root) = root else {
        unreachable!()
    };
    let tenant = artifact().tenant();
    let refused = durable
        .read_root(
            &agentrun_origin::RootCopy { root, copy: copy() }.key(),
            &artifact(),
            &agentrun_identity::ContentDigest::of_bytes(b"m"),
            Some(tenant),
            soon(),
        )
        .await;
    assert!(refused.is_err());
    // The next post names it: the one before stood its time.
    let next = tokio::time::Instant::now() + agentrun_remote_reads::POST_EVERY;
    let noted = engine.discovery().lock().interests(next);
    assert_eq!(noted.len(), 2);
    let of_root = noted
        .iter()
        .find(|interest| interest.digest == root)
        .unwrap();
    assert_eq!(of_root.kind, InterestKind::Root);
    assert_eq!(of_root.artifact, Some(artifact()));
    assert_eq!(of_root.tenant, Some(tenant));
}

/// Keeps what it is told.
#[derive(Debug, Default)]
struct Missed(parking_lot::Mutex<Vec<String>>);

impl agentrun_remote_reads::MissingReport for Missed {
    fn missing(&self, key: &str) {
        self.0.lock().push(key.to_owned());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_the_origin_does_not_hold_is_told_and_one_that_cannot_be_asked_for_is_not() {
    use agentrun_remote_reads::{FetchRequest, ObjectRef, Priority};

    let dir = tempfile::tempdir().unwrap();
    let missed = Arc::new(Missed::default());
    let report: Arc<dyn agentrun_remote_reads::MissingReport> = missed.clone();
    let durable = durable(dir.path()).reporting(Some(report.clone()));
    let gone = PhysicalCopy::new(content(b"gone"), copy());
    let read = durable.fetch_document(&gone.key(), soon()).await;
    assert!(read.is_err());
    assert_eq!(*missed.0.lock(), [gone.key()]);

    let source = OriginSource::new(durable.origin().clone()).reporting(Some(report));
    let ask = |object: ObjectRef| FetchRequest {
        object,
        offset: 0,
        length: 4,
        deadline: soon(),
        priority: Priority::Foreground,
    };
    let name = ObjectRef::new(gone.name, 4);
    assert!(source.fetch(ask(name)).await.is_err(), "it names no copy");
    assert_eq!(missed.0.lock().len(), 1);
    assert!(source.fetch(ask(name.with_copy(gone.copy))).await.is_err());
    assert_eq!(*missed.0.lock(), [gone.key(), gone.key()]);
}

#[tokio::test(start_paused = true)]
async fn the_first_whole_answer_is_the_read_and_a_failure_waits_for_the_other() {
    use crate::error::{RemoteError, Result};

    async fn held(after_ms: u64, bytes: Option<&'static [u8]>) -> Option<Bytes> {
        tokio::time::sleep(Duration::from_millis(after_ms)).await;
        bytes.map(Bytes::from_static)
    }
    async fn origin(after_ms: u64, bytes: Option<&'static [u8]>) -> Result<Bytes> {
        tokio::time::sleep(Duration::from_millis(after_ms)).await;
        (bytes.map(Bytes::from_static))
            .ok_or_else(|| RemoteError::refused("the origin holds none", false))
    }
    let (peer, store): (Option<&[u8]>, Option<&[u8]>) = (Some(b"held"), Some(b"stored"));
    for (holder, stored, answer, took_ms) in [
        // Whoever is first, however long the other would take.
        ((1, peer), (30, store), Some("held"), 1),
        ((5000, peer), (30, store), Some("stored"), 30),
        // One that has nothing leaves it to the other.
        ((1, None), (30, store), Some("stored"), 30),
        ((40, peer), (30, None), Some("held"), 40),
        // Neither: the read fails as the origin did.
        ((40, None), (30, None), None, 40),
        ((1, None), (30, None), None, 30),
    ] {
        let began = Instant::now();
        let holders = |_| held(holder.0, holder.1);
        let read = super::first_whole(holders, origin(stored.0, stored.1)).await;
        assert_eq!(began.elapsed(), Duration::from_millis(took_ms));
        match (read, answer) {
            (Ok(bytes), Some(answer)) => assert_eq!(bytes, answer),
            (Err(error), None) => assert!(error.refusal().0.ends_with("the origin holds none")),
            (read, answer) => panic!("{read:?} where {answer:?} was due"),
        }
    }
}

/// An origin that answers at once still finds the holders asked: the ask is what tells the control
/// plane that this node looks for the document.
#[tokio::test]
async fn holders_are_asked_however_fast_the_origin_answers() {
    let polled = std::cell::Cell::new(0);
    for _ in 0..64 {
        let holders = |_| {
            std::future::poll_fn(|_| {
                polled.set(polled.get() + 1);
                std::task::Poll::<Option<Bytes>>::Pending
            })
        };
        let origin = async { Ok(Bytes::from_static(b"stored")) };
        super::first_whole(holders, origin).await.unwrap();
    }
    assert_eq!(polled.get(), 64);
}

/// Three files of one object are one read, and three files: whoever writes to one of them writes to
/// no other. What the object has of zeros takes no room.
#[tokio::test(flavor = "multi_thread")]
async fn an_object_that_several_files_name_is_read_once() {
    use std::os::unix::fs::MetadataExt as _;

    let dir = tempfile::tempdir().unwrap();
    let mut bytes = vec![0u8; 4 << 20];
    for at in [0, 1 << 20, (3 << 20) + 5] {
        bytes[at] = 1;
    }
    let name = content(&bytes);
    let source = MemorySource::with([(name, bytes.clone())]);
    let engine = Engine::new(EngineSettings::default());
    let durable = durable_from(dir.path(), engine, Arc::clone(&source) as _);
    let paths = ["memory", "disk-0", "disk-1"].map(|n| dir.path().join("restore").join(n));
    let files = (paths.iter())
        .map(|path| FetchInto {
            object: name.to_string(),
            size: bytes.len() as u64,
            path: path.clone(),
            source: None,
        })
        .collect();
    let read = durable
        .fetch_files(files, None, soon(), waited())
        .await
        .unwrap();
    assert_eq!(read, bytes.len() as u64);
    let mut inodes = std::collections::HashSet::new();
    for path in &paths {
        assert!(std::fs::read(path).unwrap() == bytes);
        inodes.insert(std::fs::metadata(path).unwrap().ino());
    }
    assert_eq!(inodes.len(), 3);
    let asked: usize = source.copies.lock().len();
    assert!(asked <= 4, "{asked} requests of at most 4 MiB");
    // APFS gives a file its blocks in another way.
    #[cfg(target_os = "linux")]
    {
        let blocks = std::fs::metadata(&paths[0]).unwrap().blocks() * 512;
        assert!(blocks < bytes.len() as u64 / 2, "{blocks}");
    }
}

/// An origin that never answers costs a fetch its deadline and no more, and leaves no file.
#[tokio::test(flavor = "multi_thread")]
async fn a_fetch_that_its_deadline_ends_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = vec![7u8; 300_000];
    let name = content(&bytes);
    let source = MemorySource::with([(name, bytes)]);
    source
        .stalled
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let engine = Engine::new(EngineSettings::default());
    let durable = durable_from(dir.path(), engine, Arc::clone(&source) as _);
    let into = dir.path().join("restore");
    let files = vec![FetchInto {
        object: name.to_string(),
        size: 300_000,
        path: into.join("memory"),
        source: None,
    }];
    let started = Instant::now();
    let deadline = started + Duration::from_millis(300);
    let failed = durable.fetch_files(files, None, deadline, waited()).await;
    assert!(failed.unwrap_err().refusal().1);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(std::fs::read_dir(&into).unwrap().count(), 0);
}

/// Files that only later starts need hold half of the places, so a start finds one; and one that a
/// start comes to wait for is of the later ones no more.
#[tokio::test(start_paused = true)]
async fn a_start_s_files_never_wait_behind_later_ones_alone() {
    let places = Arc::new(FilePlaces::new(4));
    let (tell, later) = watch::channel(FetchPurpose::LaterStarts);
    let waits = |places: &Arc<FilePlaces>, purpose: &watch::Receiver<FetchPurpose>| {
        let (places, mut purpose) = (Arc::clone(places), purpose.clone());
        tokio::spawn(async move { places.take(&mut purpose).await })
    };
    let _held = [
        waits(&places, &later).await.unwrap(),
        waits(&places, &later).await.unwrap(),
    ];
    let third = waits(&places, &later);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(!third.is_finished());
    let _start = waits(&places, &waited()).await.unwrap();
    // A start waits for the third now.
    tell.send(FetchPurpose::StartWaits).unwrap();
    let third = third.await.unwrap();
    assert!(third[0].is_none() && third[1].is_some());
}

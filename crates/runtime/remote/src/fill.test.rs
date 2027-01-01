use std::sync::Arc;

use agentrun_error::ErrorExt;
use agentrun_remote_reads::{ChunkStore, Engine, EngineSettings, RemoteSource, SparseCache};
use tokio::runtime::Handle;

use super::{
    CHUNK, CancellationToken, Copied, Ending, FillSettings, FillSources, FillTarget, Fills,
    ObjectName, ObjectRef, RequestClass, Running, STAGING_DIR, StoreDirs, copy_whole, watch,
};
use crate::METRICS;
use crate::records::RecordVersion;
use crate::records::backing::LogicalExtent;
use crate::records::jobs::{Fate, HydrationJob, JobKind, JobObject};
use crate::testkit::{MemorySource, content, copy, tenant};

fn object_of(bytes: &[u8], extents: Vec<LogicalExtent>) -> JobObject {
    JobObject {
        source: "manifest".into(),
        name: content(bytes),
        copy: copy(),
        size: bytes.len() as u64,
        extents,
    }
}

fn job(key: &str, kind: JobKind, objects: Vec<JobObject>) -> HydrationJob {
    HydrationJob {
        version: RecordVersion::CURRENT,
        key: key.into(),
        kind,
        tenant_id: tenant(),
        artifact: None,
        objects,
        hot: None,
    }
}

fn fills(root: &std::path::Path, source: Arc<MemorySource>, verify_digest: bool) -> Arc<Fills> {
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&root.join("sparse")));
    Fills::new(
        Arc::new(StoreDirs::new(vec![root.join("hydrated")], 95)),
        Some(Arc::new(StoreDirs::new(vec![root.join("publication")], 95))),
        FillSources {
            indexes: Default::default(),
            engine: Engine::new(EngineSettings::default()),
            cache: Some(cache),
            sources: vec![source as Arc<dyn RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    )
}

fn payload(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(7).wrapping_add(seed))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_object_fills_whole_then_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((9 << 20) + 123, 1);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), true);
    let object = object_of(&bytes, Vec::new());
    let outcome = fills
        .fill(
            job("rootfs-a", JobKind::Rootfs, vec![object.clone()]),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Filled);
    let stored = dir
        .path()
        .join("hydrated")
        .join(content(&bytes).to_string());
    assert_eq!(std::fs::read(&stored).unwrap(), bytes);
    assert!(
        std::fs::read_dir(dir.path().join("hydrated").join(STAGING_DIR))
            .unwrap()
            .next()
            .is_none(),
        "nothing is left staged"
    );
    let outcome = fills
        .fill(
            job("rootfs-a", JobKind::Rootfs, vec![object]),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Held);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fill_takes_up_the_whole_chunks_a_stopped_one_left_and_counts_them() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((9 << 20) + 123, 5);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), true);
    let staging = dir.path().join("hydrated").join(STAGING_DIR);
    std::fs::create_dir_all(&staging).unwrap();
    // Two whole chunks and a part of a third: the part is written again.
    let whole = 2 * super::CHUNK;
    std::fs::write(
        staging.join(content(&bytes).to_string()),
        &bytes[..whole as usize + 77],
    )
    .unwrap();
    let before = METRICS.fill_resumed_bytes_total.value();
    let outcome = fills
        .fill(
            job(
                "rootfs-r",
                JobKind::Rootfs,
                vec![object_of(&bytes, Vec::new())],
            ),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Filled);
    let stored = dir
        .path()
        .join("hydrated")
        .join(content(&bytes).to_string());
    assert_eq!(std::fs::read(&stored).unwrap(), bytes);
    assert_eq!(METRICS.fill_resumed_bytes_total.value() - before, whole);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_staging_name_another_pass_holds_is_busy() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(100_000, 2);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), false);
    let staging = dir.path().join("hydrated").join(STAGING_DIR);
    std::fs::create_dir_all(&staging).unwrap();
    let held = std::fs::File::create(staging.join(content(&bytes).to_string())).unwrap();
    rustix::fs::flock(&held, rustix::fs::FlockOperation::LockExclusive).unwrap();
    let outcome = fills
        .fill(
            job(
                "rootfs-b",
                JobKind::Rootfs,
                vec![object_of(&bytes, Vec::new())],
            ),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Busy);
    assert_eq!(
        source.fetches.load(std::sync::atomic::Ordering::Relaxed),
        0,
        "a busy pass fetches nothing"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn bytes_that_are_not_the_digest_are_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(70_000, 3);
    let forged = payload(70_000, 4);
    let source = MemorySource::with([(content(&bytes), forged)]);
    let fills = fills(dir.path(), source, true);
    let outcome = fills
        .fill(
            job(
                "rootfs-c",
                JobKind::Rootfs,
                vec![object_of(&bytes, Vec::new())],
            ),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    assert!(
        matches!(outcome.objects[0].fate, Fate::Failed { .. }),
        "{outcome:?}"
    );
    assert!(
        !dir.path()
            .join("hydrated")
            .join(content(&bytes).to_string())
            .exists()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn extents_are_warmed_into_the_sparse_cache() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(1 << 20, 5);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), false);
    let object = object_of(
        &bytes,
        vec![LogicalExtent {
            offset: 32 << 10,
            length: 64 << 10,
        }],
    );
    let outcome = fills
        .fill(
            job("hot-a", JobKind::Rootfs, vec![object]),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    let Fate::Warmed { fetched_bytes } = outcome.objects[0].fate else {
        panic!("{outcome:?}");
    };
    assert!(fetched_bytes >= 64 << 10);
    assert!(
        !dir.path()
            .join("hydrated")
            .join(content(&bytes).to_string())
            .exists()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_publication_store_takes_complete_disk_objects_only() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(5_000, 6);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), source, false);
    let whole = object_of(&bytes, Vec::new());
    let partial = object_of(
        &bytes,
        vec![LogicalExtent {
            offset: 0,
            length: 10,
        }],
    );
    for refused in [
        job("p-1", JobKind::Memory, vec![whole.clone()]),
        job("p-2", JobKind::Rootfs, vec![partial]),
        job("p/3", JobKind::Rootfs, vec![whole.clone()]),
    ] {
        assert!(fills.fill(refused, FillTarget::Publication).await.is_err());
    }
    let outcome = fills
        .fill(
            job("p-4", JobKind::Rootfs, vec![whole]),
            FillTarget::Publication,
        )
        .await
        .unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Filled);
    assert!(
        dir.path()
            .join("publication")
            .join(content(&bytes).to_string())
            .exists()
    );
    assert!(!fills.cancel(FillTarget::Publication, "p-4"));
}

#[test]
fn an_object_goes_where_it_is_held_or_where_its_name_ranks_first_with_room() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    let store = StoreDirs::new(vec![b.clone(), a.clone()], 90).preferring_below(80);
    assert_eq!(store.dirs(), &[a.clone(), b.clone()]);
    let name = content(b"held");
    let first = store.place(&name, 10).unwrap();
    let other = if first == a { b.clone() } else { a.clone() };
    // The order the directories are given in changes nothing.
    let again = StoreDirs::new(vec![a.clone(), b.clone()], 90);
    assert_eq!(again.place(&name, 10), Some(first.clone()));
    store.note(&first, 75, 100);
    store.note(&other, 10, 100);
    assert_eq!(store.place(&name, 5), Some(first.clone()));
    // One that gives objects up again is taken only where none is better.
    assert_eq!(store.place(&name, 6), Some(other.clone()));
    store.note(&other, 85, 100);
    assert_eq!(store.place(&name, 6), Some(first.clone()));
    store.note(&first, 90, 100);
    assert_eq!(store.place(&name, 1), Some(other.clone()));
    assert_eq!(
        store.place(&name, 90),
        Some(first.clone()),
        "none has room: the first it ranks anyway"
    );
    let one = StoreDirs::new(vec![a.clone()], 90);
    one.note(&a, 100, 100);
    assert_eq!(
        one.place(&name, 10),
        Some(a.clone()),
        "a store of one directory measures nothing"
    );
    assert_eq!(StoreDirs::new(Vec::new(), 90).place(&name, 1), None);
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(b.join(name.to_string()), b"held").unwrap();
    assert_eq!(store.holder(&name, 4), Some(b.clone()));
    assert_eq!(store.holder(&name, 5), None);
}

#[test]
fn the_objects_of_a_store_spread_over_its_directories() {
    let dirs = |count: u8| -> Vec<std::path::PathBuf> {
        (0..count)
            .map(|n| format!("/data{n}/hydrated").into())
            .collect()
    };
    let measured = |count| {
        let store = StoreDirs::new(dirs(count), 95);
        for dir in dirs(count) {
            store.note(&dir, 0, 1 << 40);
        }
        store
    };
    let (four, five) = (measured(4), measured(5));
    let (mut each, mut moved) = (std::collections::BTreeMap::new(), 0);
    for n in 0..1000u32 {
        let name = content(&n.to_le_bytes());
        let place = four.place(&name, 1).unwrap();
        moved += usize::from(five.place(&name, 1).unwrap() != place);
        *each.entry(place).or_insert(0) += 1;
    }
    assert_eq!(each.len(), 4);
    assert!(
        each.values().all(|held| (200..=300).contains(held)),
        "{each:?}"
    );
    assert!((120..=280).contains(&moved), "{moved} moved to a fifth");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_node_holds_whole_is_fetched_from_nowhere() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((5 << 20) + 9, 6);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let published = dir.path().join("published");
    std::fs::create_dir(&published).unwrap();
    std::fs::write(published.join(content(&bytes).to_string()), &bytes).unwrap();
    let mut sources = fills(dir.path(), Arc::clone(&source), true).sources.clone();
    sources.complete = vec![Arc::new(agentrun_remote_reads::CompleteDirectory::new(
        &published,
        agentrun_remote_reads::Naming::Name,
    ))];
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        sources,
        FillSettings {
            verify_digest: true,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    );
    let head = vec![LogicalExtent {
        offset: 0,
        length: 100_000,
    }];
    let asked = job("head", JobKind::Rootfs, vec![object_of(&bytes, head)]);
    let warmed = fills.fill(asked, FillTarget::Hydration).await.unwrap();
    assert_eq!(warmed.objects[0].fate, Fate::Warmed { fetched_bytes: 0 });
    let asked = job(
        "whole",
        JobKind::Rootfs,
        vec![object_of(&bytes, Vec::new())],
    );
    let filled = fills.fill(asked, FillTarget::Hydration).await.unwrap();
    assert_eq!(filled.objects[0].fate, Fate::Filled);
    let stored = (dir.path().join("hydrated")).join(content(&bytes).to_string());
    assert_eq!(std::fs::read(stored).unwrap(), bytes);
    assert_eq!(source.fetches.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fill_s_first_read_of_a_manifest_no_peer_holds_is_an_interest() {
    use crate::peer::{ClientSettings, PeerClient, RangeIdentity};
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(1 << 20, 3);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let engine = Engine::new(EngineSettings::default());
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        FillSources {
            indexes: Default::default(),
            engine: Arc::clone(&engine),
            cache: None,
            sources: vec![source as Arc<dyn RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: true,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    );
    fills.set_peers(PeerClient::new(
        RangeIdentity::from_secret(&[5; 32]).unwrap(),
        "node1/1".into(),
        ClientSettings::default(),
    ));
    let manifest = agentrun_identity::ObjectDigest::of_bytes(b"the manifest");
    let mut object = object_of(&bytes, Vec::new());
    object.source = manifest.to_string();
    let outcome = fills
        .fill(
            job("memory-a", JobKind::Memory, vec![object]),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    // No peer holds it: the origin is read, and the manifest is an interest of the job's tenant.
    assert_eq!(outcome.objects[0].fate, Fate::Filled);
    let interests = engine
        .discovery()
        .lock()
        .interests(tokio::time::Instant::now());
    assert_eq!(interests.len(), 1);
    assert_eq!(interests[0].digest, manifest);
    assert_eq!(interests[0].tenant, Some(tenant()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fill_waits_for_the_restores_settling_its_object_before_it_fetches() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(1 << 20, 9);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let engine = Engine::new(EngineSettings::default());
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&dir.path().join("sparse")));
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        FillSources {
            indexes: Default::default(),
            engine: Arc::clone(&engine),
            cache: Some(cache),
            sources: vec![Arc::clone(&source) as Arc<dyn RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: true,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    );
    // A restore still settles the object.
    let hold = engine.settling().hold([content(&bytes)]);
    let object = object_of(&bytes, Vec::new());
    let filling = tokio::spawn(async move {
        fills
            .fill(
                job("rootfs-settling", JobKind::Rootfs, vec![object]),
                FillTarget::Hydration,
            )
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert!(!filling.is_finished());
    assert_eq!(
        source.fetches.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the fill fetched before its object settled"
    );
    drop(hold);
    let outcome = filling.await.unwrap().unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Filled);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_entry_is_copied_whole_and_a_chunk_that_fails_is_fetched_again() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((3 << 20) + 4321, 5);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), true);
    let object = object_of(&bytes, Vec::new());
    let stored = dir
        .path()
        .join("hydrated")
        .join(content(&bytes).to_string());
    let fill = |key: &'static str| {
        let (fills, object) = (Arc::clone(&fills), object.clone());
        async move {
            fills
                .fill(
                    job(key, JobKind::Rootfs, vec![object]),
                    FillTarget::Hydration,
                )
                .await
                .unwrap()
                .objects[0]
                .fate
                .clone()
        }
    };
    // The first fill gathers the object into the sparse cache, then copies the entry whole.
    assert_eq!(fill("rootfs-whole-1").await, Fate::Filled);
    assert_eq!(std::fs::read(&stored).unwrap(), bytes);
    let fetched = source.fetches.load(std::sync::atomic::Ordering::SeqCst);
    assert!(fetched > 0);
    // The node holds the whole entry: a second fill fetches nothing.
    std::fs::remove_file(&stored).unwrap();
    assert_eq!(fill("rootfs-whole-2").await, Fate::Filled);
    assert_eq!(std::fs::read(&stored).unwrap(), bytes);
    assert_eq!(
        source.fetches.load(std::sync::atomic::Ordering::SeqCst),
        fetched,
        "a held entry is copied, not fetched"
    );
    // A byte turned in the entry fails its chunk: it is cleared and fetched again.
    let entry = SparseCache::new(&dir.path().join("sparse")).entry_dir(&content(&bytes));
    let data = std::fs::OpenOptions::new()
        .write(true)
        .open(entry.join("data"))
        .unwrap();
    std::os::unix::fs::FileExt::write_all_at(&data, &[bytes[100_000] ^ 0xff], 100_000).unwrap();
    std::fs::remove_file(&stored).unwrap();
    assert_eq!(fill("rootfs-whole-3").await, Fate::Filled);
    assert_eq!(std::fs::read(&stored).unwrap(), bytes);
    assert!(source.fetches.load(std::sync::atomic::Ordering::SeqCst) > fetched);
}

/// A copy that found a damaged chunk leaves no byte a later pass takes as whole: with the
/// origin away the staged file is cut, a second pass with the origin still away publishes
/// nothing, and a pass with it back fills the object's own bytes.
#[tokio::test]
async fn a_spoiled_copy_leaves_no_staged_bytes_a_later_pass_trusts() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((3 << 20) + 4321, 7);
    let name = content(&bytes);
    let source = MemorySource::with([(name, bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), false);
    let object = object_of(&bytes, Vec::new());
    let hydrated = dir.path().join("hydrated");
    let (stored, staged) = (
        hydrated.join(name.to_string()),
        hydrated.join(STAGING_DIR).join(name.to_string()),
    );
    let fill = |key: &'static str| {
        let (fills, object) = (Arc::clone(&fills), object.clone());
        async move {
            fills
                .fill(
                    job(key, JobKind::Rootfs, vec![object]),
                    FillTarget::Hydration,
                )
                .await
                .unwrap()
                .objects[0]
                .fate
                .clone()
        }
    };
    assert_eq!(fill("spoiled-1").await, Fate::Filled);
    std::fs::remove_file(&stored).unwrap();
    corrupt_chunks(dir.path(), &bytes, &[1]);
    let held = source.take_away(&name).unwrap();
    assert!(matches!(fill("spoiled-2").await, Fate::Failed { .. }));
    let left = std::fs::metadata(&staged).map_or(0, |m| m.len());
    assert!(left <= CHUNK, "the copy was cut: {left} bytes are left");
    assert!(!staged.with_file_name(format!("{name}.copying")).exists());
    assert!(
        matches!(fill("spoiled-3").await, Fate::Failed { .. }),
        "nothing unchecked is published while the origin is away"
    );
    assert!(!stored.exists());
    source.give_back(name, held);
    assert_eq!(fill("spoiled-4").await, Fate::Filled);
    assert_eq!(std::fs::read(&stored).unwrap(), bytes);
}

/// A whole copy that a pass began and never checked (it was killed) is not resumed: the next
/// pass starts from nothing and publishes nothing it did not check or fetch.
#[tokio::test]
async fn a_whole_copy_that_was_never_checked_is_not_resumed() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((1 << 20) + 99, 8);
    let name = content(&bytes);
    let source = MemorySource::with([(name, bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), false);
    let staging = dir.path().join("hydrated").join(STAGING_DIR);
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join(name.to_string()), vec![0xee; bytes.len()]).unwrap();
    std::fs::write(staging.join(format!("{name}.copying")), b"").unwrap();
    let held = source.take_away(&name).unwrap();
    let fate = fills
        .fill(
            job(
                "unchecked-1",
                JobKind::Rootfs,
                vec![object_of(&bytes, Vec::new())],
            ),
            FillTarget::Hydration,
        )
        .await
        .unwrap()
        .objects[0]
        .fate
        .clone();
    assert!(matches!(fate, Fate::Failed { .. }), "{fate:?}");
    assert!(!staging.join(format!("{name}.copying")).exists());
    source.give_back(name, held);
    let fate = fills
        .fill(
            job(
                "unchecked-2",
                JobKind::Rootfs,
                vec![object_of(&bytes, Vec::new())],
            ),
            FillTarget::Hydration,
        )
        .await
        .unwrap()
        .objects[0]
        .fate
        .clone();
    assert_eq!(fate, Fate::Filled);
    let stored = dir.path().join("hydrated").join(name.to_string());
    assert_eq!(std::fs::read(stored).unwrap(), bytes);
}

/// A filled object is kept once, also while a guest holds what the cache had of it.
#[tokio::test(start_paused = true)]
async fn a_filled_object_leaves_the_sparse_cache() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((3 << 20) + 4321, 13);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), source, true);
    let (_, guest) = cache_and_broker(&fills);
    let object = ObjectRef::new(content(&bytes), bytes.len() as u64);
    let mut buf = vec![0u8; 4096];
    let kind = agentrun_remote_reads::ReadKind::Fill;
    guest.read(&object, 0, &mut buf, kind).await.unwrap();
    let outcome = fills
        .fill(
            job(
                "rootfs-s",
                JobKind::Rootfs,
                vec![object_of(&bytes, Vec::new())],
            ),
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Filled);
    let name = content(&bytes).to_string();
    let entry = dir.path().join("sparse").join(&name);
    // Not at once: a guest may remember for a moment that the store does not hold it.
    assert!(entry.exists());
    let gone = async {
        while entry.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    };
    let bound = std::time::Duration::from_secs(5);
    tokio::time::timeout(bound, gone).await.unwrap();
    assert!(dir.path().join("hydrated").join(&name).exists());
}

/// The fill's sparse cache and a broker of the Fill class over it.
fn cache_and_broker(fills: &Fills) -> (Arc<dyn ChunkStore>, agentrun_remote_reads::RangeBroker) {
    let cache = fills.sources.cache.clone().unwrap();
    (cache, fills.broker(RequestClass::DiskFill).unwrap())
}

/// Turns the first byte of each of `chunks` in `name`'s cache entry under `root`.
fn corrupt_chunks(root: &std::path::Path, bytes: &[u8], chunks: &[u64]) {
    let entry = SparseCache::new(&root.join("sparse")).entry_dir(&content(bytes));
    let data = std::fs::OpenOptions::new()
        .write(true)
        .open(entry.join("data"))
        .unwrap();
    for &chunk in chunks {
        let at = chunk * CHUNK;
        std::os::unix::fs::FileExt::write_all_at(&data, &[bytes[at as usize] ^ 0xff], at).unwrap();
    }
}

fn read_all(file: &std::fs::File, len: usize) -> Vec<u8> {
    let mut back = vec![0u8; len];
    std::os::unix::fs::FileExt::read_exact_at(file, &mut back, 0).unwrap();
    back
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_copy_with_corrupt_chunks_counts_and_withdraws_them_all() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((3 << 20) + 4321, 9);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), false);
    let (cache, broker) = cache_and_broker(&fills);
    let object = ObjectRef::new(content(&bytes), bytes.len() as u64);
    let chunks = object.chunks();
    let stop = tokio_util::sync::CancellationToken::new();
    let file = tempfile::tempfile().unwrap();

    // Gathered into the cache, the entry is copied whole: each of its chunks a hit.
    let copied = copy_whole(&broker, Some(&cache), &object, &file, false, &stop).await;
    assert!(matches!(copied, Copied::Whole(None)));
    assert_eq!(broker.stats().cache_hit_chunks, chunks);

    // Chunks 1 and 3 turn bad on the disk: one copy finds, counts and withdraws both.
    corrupt_chunks(dir.path(), &bytes, &[1, 3]);
    let copied = copy_whole(&broker, Some(&cache), &object, &file, false, &stop).await;
    assert!(matches!(copied, Copied::Spoiled));
    let stats = broker.stats();
    assert_eq!(stats.cache_corrupt_chunks, 2);
    assert_eq!(stats.withdrawals, 2, "one withdrawal a run of bad chunks");
    assert_eq!(stats.cache_hit_chunks, chunks, "a spoiled copy is no hit");
    let fetched = source.fetches.load(std::sync::atomic::Ordering::SeqCst);

    // The next copy fetches both again and copies the entry whole.
    let copied = copy_whole(&broker, Some(&cache), &object, &file, false, &stop).await;
    assert!(matches!(copied, Copied::Whole(None)));
    assert_eq!(read_all(&file, bytes.len()), bytes);
    assert!(source.fetches.load(std::sync::atomic::Ordering::SeqCst) > fetched);
    let stats = broker.stats();
    assert_eq!(stats.cache_corrupt_chunks, 2);
    assert_eq!(stats.cache_hit_chunks, 2 * chunks);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fill_takes_the_extents_the_sparse_cache_holds_and_fetches_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((3 << 20) + 4321, 11);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), true);
    let (cache, broker) = cache_and_broker(&fills);
    let object = ObjectRef::new(content(&bytes), bytes.len() as u64);
    let stop = tokio_util::sync::CancellationToken::new();

    // A restore read two extents of the object into the cache.
    for offset in [0, 1 << 20] {
        broker
            .warm_as(
                &object,
                offset,
                256 << 10,
                agentrun_remote_reads::ReadKind::Fill,
            )
            .await
            .unwrap();
    }
    let held = broker.stats().fetched_bytes;
    assert!(held >= 512 << 10);

    // The fill fetches only what the cache lacks, then copies the entry whole, its digest
    // taken over the copy.
    let file = tempfile::tempfile().unwrap();
    let copied = copy_whole(&broker, Some(&cache), &object, &file, true, &stop).await;
    assert!(matches!(copied, Copied::Whole(Some(_))));
    assert_eq!(read_all(&file, bytes.len()), bytes);
    assert_eq!(
        broker.stats().fetched_bytes,
        bytes.len() as u64,
        "no byte the cache held is fetched again"
    );
    assert_eq!(broker.stats().cache_hit_chunks, object.chunks());
}

/// A compressed layer whose every byte carries a checksum of its format.
fn compressed_layer() -> Vec<u8> {
    use agentrun_layer_codec::{LayerEncoder, ZFileEncoder};
    let mut layer = LayerEncoder::new(Vec::new(), 8 << 20).unwrap();
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let noise: Vec<u8> = (0..3 << 20)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    layer.data(0, &noise).unwrap();
    let mut packed = ZFileEncoder::new(Vec::new(), 16_384).unwrap();
    packed.push(&layer.finish().unwrap().0).unwrap();
    packed.finish().unwrap().0
}

/// Writes zeros over each of `chunks` in `bytes`' cache entry, as a power loss leaves a chunk
/// whose record was written and whose bytes were not.
fn lose_chunks(root: &std::path::Path, bytes: &[u8], chunks: &[u64]) {
    let entry = SparseCache::new(&root.join("sparse")).entry_dir(&content(bytes));
    let data = std::fs::OpenOptions::new()
        .write(true)
        .open(entry.join("data"))
        .unwrap();
    for &chunk in chunks {
        let length = (bytes.len() as u64 - chunk * CHUNK).min(CHUNK) as usize;
        std::os::unix::fs::FileExt::write_all_at(&data, &vec![0u8; length], chunk * CHUNK).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fill_finds_the_lost_chunks_that_only_the_object_s_format_can_tell() {
    use agentrun_artifact_format::ChunkRecord;
    use agentrun_remote_reads::ReadKind;
    let dir = tempfile::tempdir().unwrap();
    let bytes = compressed_layer();
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let filling = fills(dir.path(), Arc::clone(&source), false);
    let (cache, broker) = cache_and_broker(&filling);
    let object = ObjectRef::new(content(&bytes), bytes.len() as u64);
    // Its opener finds that it checks itself: what is fetched of it has no checksum of its own.
    let opened = broker.byte_source(object, ReadKind::Guest);
    let layer =
        tokio::task::spawn_blocking(move || agentrun_layer_codec::OpenLayer::open(opened)).await;
    assert!(layer.unwrap().unwrap().zfile().unwrap().checks_itself());
    let (chunks, size) = (object.chunks(), bytes.len() as u64);
    // The first read of a chunk came before its opener could tell.
    broker.withdraw(&object, 0, size).await.unwrap();
    broker
        .warm_as(&object, 0, size, ReadKind::Fill)
        .await
        .unwrap();
    let records = cache.records(&object, 0..chunks).unwrap();
    assert!(
        records
            .iter()
            .all(|record| *record == ChunkRecord::FormatChecked)
    );

    // The records' chunk, some of the blocks and the end with the jump table and the trailer,
    // in the process that opened it and in one that starts after it.
    let lost = [0, 5, 6, 90, chunks - 1];
    for restarted in [false, true] {
        lose_chunks(dir.path(), &bytes, &lost);
        let filling = if restarted {
            fills(dir.path(), Arc::clone(&source), false)
        } else {
            Arc::clone(&filling)
        };
        let key = format!("rootfs-lost-{restarted}");
        let job = job(&key, JobKind::Rootfs, vec![object_of(&bytes, Vec::new())]);
        let outcome = filling.fill(job, FillTarget::Hydration).await.unwrap();
        assert_eq!(outcome.objects[0].fate, Fate::Filled);
        let stored = (dir.path().join("hydrated")).join(content(&bytes).to_string());
        assert!(std::fs::read(&stored).unwrap() == bytes, "{restarted}");
        std::fs::remove_file(&stored).unwrap();
        // The entry has them again too.
        broker
            .warm_as(&object, 0, size, ReadKind::Fill)
            .await
            .unwrap();
    }

    // Where the source is away nothing is published, and nothing stays staged as whole.
    lose_chunks(dir.path(), &bytes, &lost);
    let away = fills(dir.path(), MemorySource::with([]), false);
    let job = job(
        "rootfs-lost-away",
        JobKind::Rootfs,
        vec![object_of(&bytes, Vec::new())],
    );
    let outcome = away.fill(job, FillTarget::Hydration).await.unwrap();
    assert!(matches!(outcome.objects[0].fate, Fate::Failed { .. }));
    let staged = (dir.path().join("hydrated").join(STAGING_DIR)).join(content(&bytes).to_string());
    assert_eq!(std::fs::metadata(staged).unwrap().len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_object_its_writer_named_is_filled_by_its_size() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((2 << 20) + 5, 3);
    let name = ObjectName::Assigned(
        agentrun_identity::AssignedName::new(tenant(), agentrun_identity::Uuid::now_v7()).unwrap(),
    );
    let source = MemorySource::with([(name, bytes.clone())]);
    // Digest mode has nothing to compare it with.
    let fills = fills(dir.path(), Arc::clone(&source), true);
    let object = JobObject {
        name,
        ..object_of(&bytes, Vec::new())
    };
    let stored = dir.path().join("hydrated").join(name.to_string());
    std::fs::create_dir_all(stored.parent().unwrap()).unwrap();
    std::fs::write(&stored, &bytes[..1 << 20]).unwrap();
    for fate in [Fate::Filled, Fate::Held] {
        let asked = job("rootfs-named", JobKind::Rootfs, vec![object.clone()]);
        let outcome = fills.fill(asked, FillTarget::Hydration).await.unwrap();
        assert_eq!(
            (outcome.objects[0].name, &outcome.objects[0].fate),
            (name, &fate)
        );
        assert_eq!(std::fs::read(&stored).unwrap(), bytes);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_panics_leaves_its_key_free_and_its_callers_with_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(100_000, 4);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let fills = fills(dir.path(), Arc::clone(&source), true);
    let asked = job(
        "rootfs-p",
        JobKind::Rootfs,
        vec![object_of(&bytes, Vec::new())],
    );
    let key = (FillTarget::Hydration, asked.key.clone());
    let (sender, done) = watch::channel(None);
    let run = Running {
        cancel: CancellationToken::new(),
        done,
        callers: Arc::new(std::sync::atomic::AtomicUsize::new(1)),
    };
    fills.running.lock().insert(key.clone(), run);
    let ending = Ending {
        fills: Arc::clone(&fills),
        key,
        sender,
        outcome: None,
    };
    let joined = {
        let (fills, asked) = (Arc::clone(&fills), asked.clone());
        tokio::spawn(async move { fills.fill(asked, FillTarget::Hydration).await })
    };
    while fills
        .running
        .lock()
        .values()
        .all(|run| run.callers.load(std::sync::atomic::Ordering::SeqCst) < 2)
    {
        tokio::task::yield_now().await;
    }
    let run = tokio::spawn(async move {
        let _ending = ending;
        panic!("a run that a test ends");
    });
    assert!(run.await.is_err());
    let error = joined.await.unwrap().unwrap_err();
    assert!(error.is_retryable(), "{error}");
    assert_eq!(fills.running(), 0);
    let outcome = fills.fill(asked, FillTarget::Hydration).await.unwrap();
    assert_eq!(outcome.objects[0].fate, Fate::Filled);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pass_asks_again_for_the_extents_that_failed_before_it_copies_the_entry() {
    let bytes = payload((9 << 20) + 5, 3);
    let object = ObjectRef::new(content(&bytes), bytes.len() as u64);
    for (refusals, whole) in [(2, true), (3, false)] {
        let dir = tempfile::tempdir().unwrap();
        let source = MemorySource::with([(content(&bytes), bytes.clone())]);
        *source.refuses.lock() = (5 << 20, refusals);
        let fills = fills(dir.path(), Arc::clone(&source), false);
        let (cache, broker) = cache_and_broker(&fills);
        let file = std::fs::File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .open(dir.path().join("copy"))
            .unwrap();
        let stop = CancellationToken::new();
        let copied = copy_whole(&broker, Some(&cache), &object, &file, false, &stop).await;
        assert_eq!(matches!(copied, Copied::Whole(_)), whole, "{refusals}");
        assert_eq!(source.refuses.lock().1, 0);
        if whole {
            assert_eq!(read_all(&file, bytes.len()), bytes);
        }
        // What came is asked for once, whatever failed beside it.
        let asked = source.asked.lock();
        let first = asked.iter().filter(|(_, asked)| asked.contains(&0));
        assert_eq!(first.count(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pass_that_fails_keeps_the_extents_that_came_before_the_one_that_did_not() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload((9 << 20) + 5, 8);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    let mut sources = fills(dir.path(), Arc::clone(&source), true).sources.clone();
    // With no sparse cache what a pass fetched is in its staged file or nowhere.
    sources.cache = None;
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        sources,
        FillSettings {
            verify_digest: true,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    );
    // The third extent is refused at once, while the first two are on their way.
    *source.refuses.lock() = (8 << 20, 1);
    source
        .delay_ms
        .store(100, std::sync::atomic::Ordering::SeqCst);
    let asked = || {
        job(
            "rootfs-k",
            JobKind::Rootfs,
            vec![object_of(&bytes, Vec::new())],
        )
    };
    let failed = fills.fill(asked(), FillTarget::Hydration).await.unwrap();
    assert!(matches!(failed.objects[0].fate, Fate::Failed { .. }));
    source.asked.lock().clear();
    let filled = fills.fill(asked(), FillTarget::Hydration).await.unwrap();
    assert_eq!(filled.objects[0].fate, Fate::Filled);
    let again = source.asked.lock().clone();
    assert!(!again.is_empty());
    assert!(
        again.iter().all(|(_, asked)| asked.start >= 8 << 20),
        "{again:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_asked_for_after_a_cancel_runs_anew() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = payload(100_000, 5);
    let source = MemorySource::with([(content(&bytes), bytes.clone())]);
    source
        .stalled
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let fills = fills(dir.path(), Arc::clone(&source), true);
    let asked = job(
        "rootfs-c",
        JobKind::Rootfs,
        vec![object_of(&bytes, Vec::new())],
    );
    let ask = || {
        let (fills, asked) = (Arc::clone(&fills), asked.clone());
        tokio::spawn(async move { fills.fill(asked, FillTarget::Hydration).await })
    };
    let first = ask();
    while source.asked.lock().is_empty() {
        tokio::task::yield_now().await;
    }
    source
        .stalled
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(fills.cancel(FillTarget::Hydration, "rootfs-c"));
    let second = ask();
    let first = first.await.unwrap().unwrap();
    assert!(matches!(first.objects[0].fate, Fate::Failed { .. }));
    let second = second.await.unwrap().unwrap();
    assert_eq!(second.objects[0].fate, Fate::Filled);
}

#[test]
fn an_object_s_time_grows_with_its_size() {
    use std::time::Duration;
    assert_eq!(super::object_time(1 << 20), Duration::from_secs(1800));
    // 64 GiB at the slowest pace waited for.
    assert_eq!(
        super::object_time(64 << 30),
        Duration::from_secs(1800 + 8192)
    );
}

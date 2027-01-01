use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_artifact_format::{MemoryChainDocument, ObjectName, PAGE_SIZE, PageRun};
use agentrun_remote_reads::{
    CHUNK, ChunkStore, Engine, EngineSettings, ObjectRef, RemoteSource, RequestClass, SparseCache,
};
use tokio::runtime::Handle;

use super::*;
use crate::fill::{FillSettings, FillSources, FillTarget, Fills, StoreDirs};
use crate::records::RecordVersion;
use crate::records::backing::Grant;
use crate::records::jobs::{HotJob, HotOutcome, HydrationJob};
use crate::testkit::{MemorySource, content, copy, disk_chain, memory_chain, tenant};

fn object(seed: u8, size: u64) -> ObjectRef {
    content(&[seed]).pipe(|name| ObjectRef::new(name, size))
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}

impl<T> Pipe for T {}

#[test]
fn pieces_are_widened_to_chunks_and_joined_only_where_they_touch() {
    let a = object(1, 64 << 20);
    let b = object(2, 3 * CHUNK + 100);
    let pieces = vec![
        // Plan order: b's tail, then a's pieces out of offset order.
        (b, 3 * CHUNK + 10..3 * CHUNK + 20),
        (a, 5 * CHUNK + 1..5 * CHUNK + 2),
        (a, 4 * CHUNK..5 * CHUNK),
        (a, 9 * CHUNK..10 * CHUNK),
        (a, 100..200),
    ];
    assert_eq!(
        requests(&pieces),
        vec![
            // b's last chunk is short: clipped to the object.
            (b, 3 * CHUNK..3 * CHUNK + 100),
            // The two pieces of chunks 4 and 5 touch: one request, placed at the earlier.
            (a, 4 * CHUNK..6 * CHUNK),
            // A gap is never joined.
            (a, 9 * CHUNK..10 * CHUNK),
            (a, 0..CHUNK),
        ]
    );
}

#[test]
fn a_request_is_at_most_four_mib() {
    let a = object(1, 64 << 20);
    let pieces = vec![
        (a, 0..(3 << 20)),
        (a, (3 << 20)..(6 << 20)),
        (a, 0..(9 << 20)),
    ];
    let out = requests(&pieces);
    assert!(
        out.iter()
            .all(|(_, r)| r.end - r.start <= MAX_REQUEST_BYTES),
        "{out:?}"
    );
    let mut covered: Vec<_> = out.iter().map(|(_, r)| r.clone()).collect();
    covered.sort_by_key(|r| r.start);
    assert_eq!(covered.first().map(|r| r.start), Some(0));
    assert_eq!(covered.last().map(|r| r.end), Some(9 << 20));
    assert!(
        covered.windows(2).all(|w| w[0].end == w[1].start),
        "{covered:?}"
    );
}

fn fills(root: &std::path::Path, source: Arc<MemorySource>) -> Arc<Fills> {
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&root.join("sparse")));
    Fills::new(
        Arc::new(StoreDirs::new(vec![root.join("hydrated")], 95)),
        None,
        FillSources {
            indexes: Default::default(),
            engine: Engine::new(EngineSettings::default()),
            cache: Some(cache),
            sources: vec![source as Arc<dyn RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: false,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        Handle::current(),
    )
}

fn grants(objects: &[(ObjectName, Vec<u8>)]) -> Vec<Grant> {
    objects
        .iter()
        .map(|(name, _)| Grant {
            blob: name.to_string(),
            copy: copy(),
        })
        .collect()
}

async fn fill_hot(fills: &Arc<Fills>, kind: JobKind, hot: HotJob) -> HotOutcome {
    let outcome = fills
        .fill(
            HydrationJob {
                version: RecordVersion::CURRENT,
                key: "hot-a".into(),
                kind,
                tenant_id: tenant(),
                artifact: None,
                objects: Vec::new(),
                hot: Some(hot),
            },
            FillTarget::Hydration,
        )
        .await
        .unwrap();
    assert!(outcome.objects.is_empty());
    outcome.hot.unwrap()
}

fn bytes_of(outcome: &HotOutcome) -> u64 {
    outcome
        .ranges
        .iter()
        .flat_map(|range| &range.extents)
        .map(|extent| extent.length)
        .sum()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_memory_chain_s_playback_plan_is_warmed_within_its_cap() {
    let built = memory_chain(64);
    // Record pages 1 and 2 (the top's data) and 3 (the base's) as the first reads.
    let mut document = MemoryChainDocument::decode(built.text.as_bytes())
        .unwrap()
        .document()
        .clone();
    document.prefetch = vec![PageRun {
        first_page: 1,
        pages: 3,
    }];
    let text = String::from_utf8(document.freeze().unwrap().bytes().to_vec()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let source = MemorySource::with(built.objects.clone());
    let fills = fills(dir.path(), source);
    let hot = |cap_bytes| HotJob::Memory {
        source: "manifest".into(),
        manifest: text.clone(),
        grants: grants(&built.objects),
        cap_bytes,
    };
    let first = fill_hot(&fills, JobKind::Memory, hot(1 << 20)).await;
    assert_eq!(first.failure, None);
    let (base, top) = (built.data[0], built.data[1]);
    let named: Vec<_> = first
        .ranges
        .iter()
        .map(|range| range.name.to_string())
        .collect();
    assert_eq!(named, vec![top.to_string(), base.to_string()], "plan order");
    assert!(
        first
            .ranges
            .iter()
            .all(|range| range.kind == JobKind::Memory)
    );
    // The top's two data pages and the base's third data page, each widened to its chunk.
    assert_eq!(first.ranges[0].extents[0].offset, 0);
    assert_eq!(first.ranges[1].extents[0].offset, 0);
    assert!(first.fetched_bytes > 0);
    assert_eq!(first.held_bytes + first.fetched_bytes, bytes_of(&first));
    // Warmed: a second fill finds every byte held and fetches none.
    let second = fill_hot(&fills, JobKind::Memory, hot(1 << 20)).await;
    assert_eq!(second.fetched_bytes, 0);
    assert_eq!(second.held_bytes, bytes_of(&second));
    assert_eq!((first.cut_bytes, second.cut_bytes), (0, 0));
    // Cut at one page, only the top's page 1 is warmed, and the outcome says what was left out.
    let cut = fill_hot(&fills, JobKind::Memory, hot(PAGE_SIZE)).await;
    assert_eq!(cut.cut_bytes, 2 * PAGE_SIZE);
    let named: Vec<_> = cut
        .ranges
        .iter()
        .map(|range| range.name.to_string())
        .collect();
    assert_eq!(named, vec![top.to_string()]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disk_chain_s_record_or_hint_is_warmed_within_its_cap() {
    let (text, objects) = disk_chain(4 << 20, &[(1 << 20, 64 << 10), (8 << 10, 4 << 10)]);
    let (lower, upper) = (objects[0].0, objects[1].0);
    let dir = tempfile::tempdir().unwrap();
    let source = MemorySource::with(objects.clone());
    let fills = fills(dir.path(), source);
    let hot = |hint: Vec<LogicalExtent>, cap_bytes| HotJob::Disk {
        source: "manifest".into(),
        manifest: text.clone(),
        grants: grants(&objects),
        hint,
        cap_bytes,
    };
    // The chain's own prefetch list: the base's block at 1 MiB, then the top's at 8 KiB.
    let first = fill_hot(&fills, JobKind::Rootfs, hot(Vec::new(), 1 << 20)).await;
    assert_eq!(first.failure, None);
    let named: Vec<_> = first
        .ranges
        .iter()
        .map(|range| range.name.to_string())
        .collect();
    assert_eq!(named, vec![lower.to_string(), upper.to_string()]);
    assert!(first.fetched_bytes > 0);
    let second = fill_hot(&fills, JobKind::Rootfs, hot(Vec::new(), 1 << 20)).await;
    assert_eq!(
        (second.fetched_bytes, second.held_bytes),
        (0, bytes_of(&second))
    );
    // A hint replaces the record; a range that reads as zero lies nowhere; the cap cuts it.
    let hinted = fill_hot(
        &fills,
        JobKind::Rootfs,
        hot(
            vec![
                LogicalExtent {
                    offset: 32 << 10,
                    length: 4 << 10,
                },
                LogicalExtent {
                    offset: 0,
                    length: 64 << 10,
                },
            ],
            8 << 10,
        ),
    )
    .await;
    let named: Vec<_> = hinted
        .ranges
        .iter()
        .map(|range| range.name.to_string())
        .collect();
    assert_eq!(named, vec![lower.to_string()]);
    assert_eq!(hinted.cut_bytes, 60 << 10);
    // A chain that does not decode fails the hot fill alone.
    let broken = fill_hot(
        &fills,
        JobKind::Rootfs,
        HotJob::Disk {
            source: "manifest".into(),
            manifest: "{}".into(),
            grants: Vec::new(),
            hint: Vec::new(),
            cap_bytes: 1 << 20,
        },
    )
    .await;
    assert!(broken.failure.is_some() && broken.ranges.is_empty());
}

/// `count` requests of one chunk each, of one object of the source, none touching another.
fn scattered(count: u64) -> (Arc<MemorySource>, Vec<Piece>) {
    let bytes: Vec<u8> = (0..2 * count * CHUNK).map(|i| (i % 249) as u8).collect();
    let name = content(&bytes);
    let object = ObjectRef::new(name, bytes.len() as u64);
    let pieces: Vec<Piece> = (0..count)
        .map(|i| (object, 2 * i * CHUNK..(2 * i + 1) * CHUNK))
        .collect();
    (MemorySource::with([(name, bytes)]), pieces)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_ranges_of_a_plan_are_warmed_all_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (source, pieces) = scattered(200);
    source.delay_ms.store(30, Ordering::SeqCst);
    let fills = fills(dir.path(), Arc::clone(&source));
    let broker = fills.broker(RequestClass::DiskFill).unwrap();
    let stop = CancellationToken::new();
    let began = std::time::Instant::now();
    let (warmed, failure) = warm_all(&broker, requests(&pieces), &stop).await;
    let took = began.elapsed();
    assert_eq!(failure, None);
    assert_eq!(warmed, pieces, "each named, in plan order");
    assert_eq!(source.fetches.load(Ordering::Relaxed), 200);
    assert_eq!(source.waiting.lock().1, WARMS_AT_ONCE);
    // One after another they take 6 s at the least; at once, four rounds of 30 ms.
    assert!(took < Duration::from_secs(3), "{took:?}");
    // The cache holds them: no request, and no byte fetched.
    let before = broker.stats().fetched_bytes;
    let (again, failure) = warm_all(&broker, requests(&pieces), &stop).await;
    assert_eq!((again.len(), failure), (200, None));
    assert_eq!(source.fetches.load(Ordering::Relaxed), 200);
    assert_eq!(broker.stats().fetched_bytes, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_warm_cut_short_names_what_the_cache_holds() {
    let dir = tempfile::tempdir().unwrap();
    let (source, pieces) = scattered(8);
    let fills = fills(dir.path(), Arc::clone(&source));
    let broker = fills.broker(RequestClass::DiskFill).unwrap();
    let stop = CancellationToken::new();
    let held = [pieces[1].clone(), pieces[6].clone()];
    let (warmed, failure) = warm_all(&broker, held.to_vec(), &stop).await;
    assert_eq!((warmed.as_slice(), failure), (&held[..], None));
    // The origin lost the object: the requests it has the chunks of are named, the others not.
    let bytes = source.take_away(&pieces[0].0.name).unwrap();
    let mut ordered = held.to_vec();
    ordered.extend([pieces[0].clone(), pieces[2].clone()]);
    let (warmed, failure) = warm_all(&broker, ordered, &stop).await;
    assert_eq!(warmed, held);
    assert!(failure.is_some());
    source.give_back(pieces[0].0.name, bytes);
    // Cancelled while the origin hangs: it ends at once and names the same two.
    source.stalled.store(true, Ordering::SeqCst);
    let stopping = stop.clone();
    let cancel = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(200)).await;
        stopping.cancel();
    });
    let (warmed, failure) = tokio::time::timeout(
        Duration::from_secs(5),
        warm_all(&broker, requests(&pieces), &stop),
    )
    .await
    .unwrap();
    assert_eq!(warmed, held);
    assert_eq!(failure.as_deref(), Some("the fill was cancelled"));
    cancel.await.unwrap();
}

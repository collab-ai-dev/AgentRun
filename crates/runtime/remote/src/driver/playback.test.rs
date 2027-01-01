use std::io::Write;
use std::sync::Arc;

use agentrun_artifact_format::{MemoryChainDocument, PageRun};
use agentrun_pager::{PrefaultDevice, PrefaultLimit, PrefaultPool, PrefaultStop};
use agentrun_remote_reads::{CompleteDirectory, Naming};

use super::{order, plan, prefault, reads};
use crate::chains::open_memory;
use crate::flatten::LocalObject;
use crate::records::backing::Playback as SpecPlayback;
use crate::testkit::{memory_chain, memory_spec};

/// A chain of 32 pages whose document names `prefetch`, opened from `dir`: its document and its
/// generations.
fn opened(
    dir: &std::path::Path,
    prefetch: Vec<PageRun>,
) -> (MemoryChainDocument, agentrun_pager::GenerationChain) {
    let chain = memory_chain(32);
    chain.write_to(dir);
    let mut document = MemoryChainDocument::decode(chain.text.as_bytes())
        .unwrap()
        .document()
        .clone();
    document.prefetch = prefetch;
    let text = String::from_utf8(document.freeze().unwrap().bytes().to_vec()).unwrap();
    let dirs = Arc::new(vec![CompleteDirectory::new(dir, Naming::Name)]);
    let opened = open_memory(&text, |object| LocalObject::over(Arc::clone(&dirs), object)).unwrap();
    (opened.document, opened.chain)
}

fn run(first_page: u64, pages: u64) -> PageRun {
    PageRun { first_page, pages }
}

#[test]
fn a_recorded_order_is_played_back_in_its_order() {
    let dir = tempfile::tempdir().unwrap();
    let (document, chain) = opened(dir.path(), vec![run(9, 2), run(1, 3)]);
    let mut spec = memory_spec(dir.path(), 1, "i");
    for playback in [SpecPlayback::Recorded, SpecPlayback::RecordedOrNewest] {
        spec.playback = playback;
        assert_eq!(
            plan(&spec, &document, &chain, None, true),
            vec![9..11, 1..4]
        );
        assert_eq!(order(&spec, &document), "recorded");
    }
}

/// A checkpoint that its own node resumes: the chain is its template's, the reads are its run's.
#[test]
fn the_first_reads_that_the_spec_names_stand_in_for_the_chain_s() {
    let dir = tempfile::tempdir().unwrap();
    for prefetch in [vec![run(9, 2), run(1, 3)], Vec::new()] {
        let (document, chain) = opened(dir.path(), prefetch);
        let mut spec = memory_spec(dir.path(), 1, "i");
        // The last run lies beyond the image, as one of a larger guest's would.
        spec.first_reads = vec![[20, 2], [4, 1], [40, 3]];
        for playback in [SpecPlayback::Recorded, SpecPlayback::RecordedOrNewest] {
            spec.playback = playback;
            let planned = plan(&spec, &document, &chain, None, true);
            assert_eq!(planned, vec![20..22, 4..5]);
            assert_eq!(order(&spec, &document), "recorded");
        }
        spec.playback = SpecPlayback::Off;
        assert!(plan(&spec, &document, &chain, None, true).is_empty());
    }
}

#[test]
fn without_a_recorded_order_the_newest_generation_s_data_is_played_back() {
    let dir = tempfile::tempdir().unwrap();
    let (document, chain) = opened(dir.path(), Vec::new());
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.playback = SpecPlayback::RecordedOrNewest;
    let newest = plan(&spec, &document, &chain, None, true);
    assert!(!newest.is_empty());
    assert_eq!(order(&spec, &document), "newest_generation");
    spec.playback = SpecPlayback::NewestGeneration;
    assert_eq!(plan(&spec, &document, &chain, None, true), newest);
    spec.playback = SpecPlayback::Recorded;
    assert!(plan(&spec, &document, &chain, None, true).is_empty());
}

#[test]
fn a_recorder_a_take_back_and_an_unknown_choice_play_nothing_back() {
    let dir = tempfile::tempdir().unwrap();
    let (document, chain) = opened(dir.path(), vec![run(9, 2)]);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.playback = SpecPlayback::RecordedOrNewest;
    assert!(plan(&spec, &document, &chain, None, false).is_empty());
    for playback in [SpecPlayback::Off, SpecPlayback::Unknown] {
        spec.playback = playback;
        assert!(plan(&spec, &document, &chain, None, true).is_empty());
    }
}

#[test]
fn the_plan_is_cut_at_the_spec_s_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (document, chain) = opened(dir.path(), vec![run(0, 32)]);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.playback = SpecPlayback::Recorded;
    // One page of budget rounds up to a MiB: 256 pages, more than the chain holds.
    spec.playback_budget_pages = 1;
    let planned: u64 = plan(&spec, &document, &chain, None, true)
        .iter()
        .map(|r| r.end - r.start)
        .sum();
    assert!(planned <= 32);
    assert_eq!(reads(&[0..2, 5..6], None), vec![0..8192, 20480..24576]);
}

fn limit(per_device: u32) -> PrefaultLimit {
    PrefaultLimit {
        per_device,
        per_node: 4,
    }
}

#[test]
fn a_prefault_reads_every_range_of_its_plan() {
    let mut device = tempfile::NamedTempFile::new().unwrap();
    device.write_all(&vec![7u8; 4 << 20]).unwrap();
    let ranges: Vec<_> = (0..4u64).map(|i| i << 20..(i + 1) << 20).collect();
    let pool = PrefaultPool::new(2, std::time::Duration::from_secs(2));
    let device: Arc<dyn PrefaultDevice> = Arc::new(device.reopen().unwrap());
    let prefaulted = prefault(
        &device,
        &ranges,
        limit(3),
        &pool,
        None,
        &PrefaultStop::default(),
    );
    assert!(prefaulted.failed.is_none());
    assert_eq!(prefaulted.reads, 4);
    assert_eq!(prefaulted.bytes, 4 << 20);
    assert!(pool.threads() <= 2, "the node's pool bounds the threads");
}

#[test]
fn a_prefault_stops_at_a_read_that_fails() {
    let mut device = tempfile::NamedTempFile::new().unwrap();
    device.write_all(&[1u8; 8192]).unwrap();
    // The second range lies past the device's end.
    let ranges = vec![0..4096, 1 << 20..(1 << 20) + 4096];
    let pool = PrefaultPool::new(1, std::time::Duration::from_secs(2));
    let device: Arc<dyn PrefaultDevice> = Arc::new(device.reopen().unwrap());
    let prefaulted = prefault(
        &device,
        &ranges,
        limit(1),
        &pool,
        None,
        &PrefaultStop::default(),
    );
    assert!(prefaulted.failed.is_some());
    assert_eq!(prefaulted.reads, 1);
}

#[test]
fn a_prefault_reads_a_read_once_it_has_landed() {
    let mut device = tempfile::NamedTempFile::new().unwrap();
    device.write_all(&vec![7u8; 2 << 20]).unwrap();
    let ranges: Vec<_> = (0..2u64).map(|i| i << 20..(i + 1) << 20).collect();
    let warms = vec![
        agentrun_pager::Warm {
            generation: 0,
            range: 0..1 << 20,
            reads: vec![0],
        },
        agentrun_pager::Warm {
            generation: 0,
            range: 1 << 20..2 << 20,
            reads: vec![1],
        },
    ];
    let landed = agentrun_pager::Landed::new(2, &warms);
    let pool = PrefaultPool::new(2, std::time::Duration::from_secs(2));
    let device: Arc<dyn PrefaultDevice> = Arc::new(device.reopen().unwrap());
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let prefaulting = scope.spawn(|| {
            let prefaulted = prefault(
                &device,
                &ranges,
                limit(2),
                &pool,
                Some(&landed),
                &PrefaultStop::default(),
            );
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            prefaulted
        });
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(
            !done.load(std::sync::atomic::Ordering::SeqCst),
            "no read had landed"
        );
        landed.warm_ended(&warms[0].reads);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(
            !done.load(std::sync::atomic::Ordering::SeqCst),
            "read 1 had not landed"
        );
        // The fetch ends: every read has landed.
        landed.end();
        let prefaulted = prefaulting.join().unwrap();
        assert!(prefaulted.failed.is_none());
        assert_eq!(prefaulted.reads, 2);
    });
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_playback_warm_fetches_under_the_granted_copy() {
    use agentrun_remote_reads::{
        BrokerConfig, BrokerKind, BrokerSettings, ChunkStore, Engine, EngineSettings, RangeBroker,
        ReadKind, RemoteSource, SparseCache,
    };

    let dir = tempfile::tempdir().unwrap();
    let chain = memory_chain(32);
    // Only the durable origin holds the chain, under its grants' copy.
    let origin =
        crate::testkit::MemorySource::origin(chain.objects.clone(), crate::testkit::copy());
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&dir.path().join("sparse")));
    let broker = RangeBroker::new(
        Engine::new(EngineSettings::default()),
        BrokerConfig {
            settings: BrokerSettings {
                kind: BrokerKind::Memory,
                ..BrokerSettings::default()
            },
            complete: Vec::new(),
            cache: Some(cache),
            sources: vec![Arc::clone(&origin) as Arc<dyn RemoteSource>],
            peers: None,
        },
        tokio::runtime::Handle::current(),
    )
    .unwrap();
    let copies: Vec<_> = chain
        .objects
        .iter()
        .map(|(name, _)| (*name, crate::testkit::copy()))
        .collect();
    let opened = {
        let (broker, text, copies) = (broker.clone(), chain.text.clone(), copies.clone());
        std::thread::spawn(move || {
            crate::chains::open_memory_with(
                &text,
                None,
                |objects| {
                    let wanted: Vec<_> = objects
                        .iter()
                        .map(|object| (*object, 0, object.size as usize))
                        .collect();
                    crate::driver::read_granted_at_once(&broker, &copies, &wanted)
                },
                |object| crate::driver::granted(object, &copies),
                |object| broker.byte_source(object, ReadKind::Guest),
            )
        })
        .join()
        .unwrap()
        .unwrap()
    };
    let source = Arc::new(
        agentrun_pager::DeviceSource::new(
            agentrun_pager::DeviceKind::Whole,
            opened.chain,
            opened.readers,
        )
        .unwrap(),
    );
    let opening = origin.copies.lock().len();
    let reads: Vec<_> = std::iter::once(0..chain.image.len() as u64).collect();
    let fetched = super::fetch(
        &source,
        Arc::new(broker.clone()),
        &reads,
        4,
        &tokio::runtime::Handle::current(),
    )
    .unwrap()
    .finish()
    .await;
    assert_eq!(fetched.failed, 0, "{:?}", fetched.first_failure);
    assert!(fetched.warms > 0 && fetched.bytes > 0);
    let copies = origin.copies.lock();
    assert!(copies.len() > opening, "the warms fetched from the origin");
    assert!(
        copies
            .iter()
            .all(|copy| *copy == Some(crate::testkit::copy())),
        "every origin request names the grant's copy: {copies:?}"
    );
}

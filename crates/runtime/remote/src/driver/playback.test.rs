use std::io::Write;
use std::sync::Arc;

use agentrun_artifact_format::{MemoryChainDocument, PageRun};
use agentrun_pager::{FairPermits, PrefaultLimit};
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
        assert_eq!(plan(&spec, &document, &chain, true), vec![9..11, 1..4]);
        assert_eq!(order(&spec, &document), "recorded");
    }
}

#[test]
fn without_a_recorded_order_the_newest_generation_s_data_is_played_back() {
    let dir = tempfile::tempdir().unwrap();
    let (document, chain) = opened(dir.path(), Vec::new());
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.playback = SpecPlayback::RecordedOrNewest;
    let newest = plan(&spec, &document, &chain, true);
    assert!(!newest.is_empty());
    assert_eq!(order(&spec, &document), "newest_generation");
    spec.playback = SpecPlayback::NewestGeneration;
    assert_eq!(plan(&spec, &document, &chain, true), newest);
    spec.playback = SpecPlayback::Recorded;
    assert!(plan(&spec, &document, &chain, true).is_empty());
}

#[test]
fn a_recorder_a_take_back_and_an_unknown_choice_play_nothing_back() {
    let dir = tempfile::tempdir().unwrap();
    let (document, chain) = opened(dir.path(), vec![run(9, 2)]);
    let mut spec = memory_spec(dir.path(), 1, "i");
    spec.playback = SpecPlayback::RecordedOrNewest;
    assert!(plan(&spec, &document, &chain, false).is_empty());
    for playback in [SpecPlayback::Off, SpecPlayback::Unknown] {
        spec.playback = playback;
        assert!(plan(&spec, &document, &chain, true).is_empty());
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
    let planned: u64 = plan(&spec, &document, &chain, true)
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
    let node = FairPermits::new(2);
    let prefaulted = prefault(device.as_file(), &ranges, limit(3), &node);
    assert!(prefaulted.failed.is_none());
    assert_eq!(prefaulted.reads, 4);
    assert_eq!(prefaulted.bytes, 4 << 20);
    assert_eq!(node.in_use(), 0, "every permit is given back");
}

#[test]
fn a_prefault_stops_at_a_read_that_fails() {
    let mut device = tempfile::NamedTempFile::new().unwrap();
    device.write_all(&[1u8; 8192]).unwrap();
    // The second range lies past the device's end.
    let ranges = vec![0..4096, 1 << 20..(1 << 20) + 4096];
    let prefaulted = prefault(device.as_file(), &ranges, limit(1), &FairPermits::new(1));
    assert!(prefaulted.failed.is_some());
    assert_eq!(prefaulted.reads, 1);
}

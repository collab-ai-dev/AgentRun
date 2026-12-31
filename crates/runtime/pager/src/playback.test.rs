use std::sync::Arc;

use agentrun_artifact_format::PageRun;

use super::*;
use crate::chain::tests::{chain, layered};
use crate::fetch::tests::{data, zfile};
use agentrun_layer_codec::ZFile;
use agentrun_remote_reads::ObjectRef;

fn runs(list: &[(u64, u64)]) -> Vec<PageRun> {
    list.iter()
        .map(|&(first_page, pages)| PageRun { first_page, pages })
        .collect()
}

#[test]
fn each_mode_chooses_its_plan() {
    let c = layered();
    let prefetch = runs(&[(6, 2), (0, 1)]);
    assert!(playback_plan(Playback::Off, &c, &prefetch, 0, true).is_empty());
    assert!(playback_plan(Playback::Recorded, &c, &prefetch, 0, false).is_empty());
    assert_eq!(
        playback_plan(Playback::NewestGeneration, &c, &prefetch, 0, true),
        vec![2..3, 5..6]
    );
    assert_eq!(
        playback_plan(Playback::Recorded, &c, &prefetch, 0, true),
        vec![6..8, 0..1]
    );
    assert_eq!(
        playback_plan(Playback::RecordedOrNewest, &c, &prefetch, 0, true),
        vec![6..8, 0..1]
    );
    assert_eq!(
        playback_plan(Playback::RecordedOrNewest, &c, &[], 0, true),
        vec![2..3, 5..6]
    );
    // A first checkpoint plays back its whole base.
    let base = c.window(0, 0).unwrap();
    assert_eq!(
        playback_plan(Playback::RecordedOrNewest, &base, &[], 0, true),
        vec![0..8]
    );
}

#[test]
fn a_part_clips_the_plan() {
    let part = layered().window(1, 1).unwrap();
    let prefetch = runs(&[(0, 8)]);
    assert_eq!(
        playback_plan(Playback::Recorded, &part, &prefetch, 0, true),
        vec![2..4, 5..6]
    );
}

#[test]
fn the_device_below_a_part_plays_back_what_the_part_does_not_replace() {
    let c = layered();
    let (below, part) = (c.window(0, 0).unwrap(), c.window(1, 1).unwrap());
    let prefetch = runs(&[(0, 8)]);
    let plan = |mode, prefetch: &[PageRun]| playback_plan_below(mode, &below, &part, prefetch, 0);
    // The part owns pages 2, 3 and 5.
    assert_eq!(plan(Playback::Recorded, &prefetch), vec![0..2, 4..5, 6..8]);
    assert_eq!(
        plan(Playback::RecordedOrNewest, &[]),
        vec![0..2, 4..5, 6..8]
    );
    assert!(plan(Playback::Off, &prefetch).is_empty());
}

#[test]
fn a_part_and_the_device_below_it_share_one_budget() {
    let pages = 1024u64;
    let base: Vec<(u64, bool)> = (0..pages).map(|p| (p, false)).collect();
    let layer: Vec<(u64, bool)> = (100..200).map(|p| (p, false)).collect();
    let c = chain(pages, &[&base, &layer]);
    let (below, part) = (c.window(0, 0).unwrap(), c.window(1, 1).unwrap());
    let prefetch = runs(&[(0, 1000)]);
    // 1 MiB: 256 pages, of which the part plays back 100.
    let above = playback_plan(Playback::Recorded, &part, &prefetch, 1, true);
    assert_eq!(above, vec![100..200]);
    assert_eq!(
        playback_plan_below(Playback::Recorded, &below, &part, &prefetch, 1),
        vec![0..100, 200..256]
    );
}

#[test]
fn the_budget_cuts_the_last_run() {
    let pages = 1024u64;
    let base: Vec<(u64, bool)> = (0..pages).map(|p| (p, false)).collect();
    let c = chain(pages, &[&base]);
    let prefetch = runs(&[(0, 200), (500, 400)]);
    // 1 MiB: 256 pages.
    assert_eq!(
        playback_plan(Playback::Recorded, &c, &prefetch, 1, true),
        vec![0..200, 500..556]
    );
    let plan = playback_plan(Playback::Recorded, &c, &prefetch, 0, true);
    assert_eq!(plan, vec![0..200, 500..900]);
    assert_eq!(windows(&plan), vec![0..200, 500..756, 756..900]);
}

#[test]
fn a_plan_lies_in_its_generations_data_objects() {
    // The base's 8 data pages are raw; the layer's 2 data pages are a ZFile of one frame.
    let c = layered();
    let base = PageFetch::Raw {
        object: ObjectRef::new(crate::fetch::tests::name(1), 8 * PAGE_SIZE),
    };
    let (file, _) = zfile(&data(2));
    let layer = PageFetch::Zfile {
        object: ObjectRef::new(crate::fetch::tests::name(2), file.len() as u64),
        zfile: Arc::new(ZFile::open(file.as_slice()).unwrap()),
        frames: Default::default(),
    };
    let fetches = [base, layer];
    let fetch_of = |generation: usize| fetches.get(generation);
    let frame = fetches[1].object_range(0, 1).unwrap();
    assert_eq!(
        fetches[1].object_range(1, 1),
        Some(frame.clone()),
        "both pages lie in one frame"
    );
    // Page 2 is the layer's, 3 reads as zero, 0..2 and 4 are the base's: plan order is kept,
    // and touching pieces of one object are one range.
    assert_eq!(
        plan_extents(&c, fetch_of, &[4..5, 0..4]),
        vec![
            (0, 4 * PAGE_SIZE..5 * PAGE_SIZE),
            (0, 0..2 * PAGE_SIZE),
            (1, frame),
        ]
    );
    assert_eq!(fetches[0].object_range(7, 2), None, "past the data");
    assert_eq!(PageFetch::Empty.object_range(0, 1), None);
    assert!(plan_extents(&c, |_| None, &[0..4, 4..8]).is_empty());
}

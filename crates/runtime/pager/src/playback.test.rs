use agentrun_artifact_format::PageRun;

use super::*;
use crate::chain::tests::{chain, layered};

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

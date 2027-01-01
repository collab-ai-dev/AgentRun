//! The walks over pages by words, each beside a model that looks at one page at a time. The images
//! are a few words long, so runs begin and end on both sides of a word's border.

use std::ops::Range;

use agentrun_artifact_format::{GenerationBitmap, PAGE_SIZE, PageRun};
use proptest::prelude::*;

use crate::chain::{GenerationChain, GenerationPages, PageSource};
use crate::playback::{Playback, playback_plan};
use crate::prefault::prefault_reads;
use crate::reads::ReadRecord;
use crate::sets::PageSet;
use crate::source::PackedRanges;

/// Runs of pages of an image of `pages`, the longest a little over a word.
fn runs(pages: u64, most: usize) -> impl Strategy<Value = Vec<Range<u64>>> {
    let run = (0..pages, 1..70u64).prop_map(move |(at, n)| at..(at + n).min(pages));
    prop::collection::vec(run, 0..most)
}

/// One generation as the runs it owns, and those of its pages that read as zero.
fn generation(pages: u64) -> impl Strategy<Value = GenerationPages> {
    (runs(pages, 6), runs(pages, 4)).prop_map(move |(owned, zero)| {
        let mut bitmaps = GenerationPages {
            owned: GenerationBitmap::new(pages),
            zero: GenerationBitmap::new(pages),
        };
        owned
            .into_iter()
            .flatten()
            .for_each(|page| bitmaps.owned.set(page));
        let zero = zero
            .into_iter()
            .flatten()
            .filter(|&page| bitmaps.owned.get(page));
        for page in zero.collect::<Vec<_>>() {
            bitmaps.zero.set(page);
        }
        bitmaps
    })
}

/// A chain of 1 to 8 generations, seen whole or through some of them.
fn chain() -> impl Strategy<Value = GenerationChain> {
    let pages = prop_oneof![
        Just(1u64),
        Just(63),
        Just(64),
        Just(65),
        Just(200),
        Just(1_100)
    ];
    let bitmaps = pages.prop_flat_map(|pages| {
        prop::collection::vec(generation(pages), 1..=8).prop_map(move |all| (pages, all))
    });
    let window = (any::<prop::sample::Index>(), any::<prop::sample::Index>());
    (bitmaps, window).prop_map(|((pages, bitmaps), (a, b))| {
        let (a, b) = (a.index(bitmaps.len()), b.index(bitmaps.len()));
        let chain = GenerationChain::from_bitmaps(pages, bitmaps).unwrap();
        chain.window(a.min(b), a.max(b)).unwrap()
    })
}

/// How far the pages from `first` read alike, one page at a time.
fn run_of(chain: &GenerationChain, first: u64, limit: u64) -> (PageSource, u64) {
    let source = chain.resolve(first);
    let mut pages = 1;
    while pages < limit && first + pages < chain.pages() {
        let goes_on = match (source, chain.resolve(first + pages)) {
            (
                PageSource::Data {
                    generation: a,
                    data_page: from,
                },
                PageSource::Data {
                    generation: b,
                    data_page: at,
                },
            ) => a == b && at == from + pages,
            (before, after) => before == after,
        };
        if !goes_on {
            break;
        }
        pages += 1;
    }
    (source, pages)
}

/// Whether page `page` of `set` is in it.
fn is_in(set: &[bool], page: u64) -> bool {
    set.get(page as usize).copied().unwrap_or(false)
}

proptest! {
    #[test]
    fn a_run_goes_as_far_as_its_pages_read_alike(chain in chain(), limit in 1..300u64) {
        for first in 0..chain.pages() {
            prop_assert_eq!(chain.run_from(first, limit), run_of(&chain, first, limit));
            prop_assert_eq!(chain.run_from(first, u64::MAX), run_of(&chain, first, u64::MAX));
        }
    }

    /// A device page names one page of the image, that page names the device page, and no page that
    /// holds data lies outside.
    #[test]
    fn a_part_is_packed_without_a_loss(chain in chain()) {
        let packed = PackedRanges::of(&chain);
        let mut presented = 0;
        for page in 0..chain.pages() {
            let source = chain.resolve(page);
            match packed.device_page(page) {
                Some(at) => {
                    prop_assert_ne!(source, PageSource::Unowned);
                    prop_assert_eq!(packed.image_page(at).map(|(page, _)| page), Some(page));
                    prop_assert_eq!(at, presented, "in page order, with no hole");
                    presented += 1;
                }
                None => prop_assert!(!matches!(source, PageSource::Data { .. }), "page {}", page),
            }
        }
        prop_assert_eq!(packed.pages(), presented);
        prop_assert_eq!(packed.image_page(presented), None);
        let newest = chain.generations().end - 1;
        let data: Vec<u64> = chain.newest_data_runs().into_iter().flatten().collect();
        let own = (0..chain.pages()).filter(|&page| {
            let source = chain.resolve(page);
            matches!(source, PageSource::Data { generation, .. } if generation == newest)
        });
        prop_assert_eq!(data, own.collect::<Vec<_>>());
    }

    /// A part's device is read ahead for the planned pages that it holds, each once, and no other.
    #[test]
    fn a_plan_reads_the_pages_that_the_part_holds((chain, planned) in chain().prop_flat_map(|chain| {
        let pages = chain.pages();
        (Just(chain), runs(pages, 8))
    })) {
        let packed = PackedRanges::of(&chain);
        // A recorded order names each page once.
        let mut seen = vec![false; chain.pages() as usize];
        let mut recorded = Vec::new();
        for page in planned.into_iter().flatten() {
            if !std::mem::replace(&mut seen[page as usize], true) {
                recorded.push(PageRun { first_page: page, pages: 1 });
            }
        }
        let plan = playback_plan(Playback::Recorded, &chain, &recorded, 0, true);
        let owned: Vec<u64> = (recorded.iter().map(|run| run.first_page))
            .filter(|&page| chain.resolve(page) != PageSource::Unowned)
            .collect();
        prop_assert_eq!(plan.iter().cloned().flatten().collect::<Vec<_>>(), owned.clone());
        let reads = prefault_reads(&plan, Some(&packed));
        let mut read: Vec<u64> = reads
            .into_iter()
            .flat_map(|read| read.start / PAGE_SIZE..read.end.div_ceil(PAGE_SIZE))
            .collect();
        let mut held: Vec<u64> = owned.iter().filter_map(|&page| packed.device_page(page)).collect();
        read.sort_unstable();
        held.sort_unstable();
        prop_assert_eq!(read, held);
    }

    #[test]
    fn a_set_of_pages_is_what_was_put_in_and_not_taken_out(
        steps in prop::collection::vec((any::<bool>(), 0..210u64, 1..140u64), 0..40),
        asked in prop::collection::vec((0..210u64, 1..140u64), 1..20),
    ) {
        const PAGES: u64 = 193;
        let set = PageSet::new(PAGES);
        let mut model = vec![false; PAGES as usize];
        for (puts_in, at, pages) in steps {
            for page in (at..at + pages).filter(|&page| page < PAGES) {
                model[page as usize] = puts_in;
            }
            if puts_in {
                set.insert(at..at + pages);
            } else {
                set.remove(at..at + pages);
            }
        }
        prop_assert_eq!(set.count(), model.iter().filter(|&&is_in| is_in).count() as u64);
        for (at, pages) in asked {
            let range = at..at + pages;
            prop_assert_eq!(set.contains(at), is_in(&model, at));
            prop_assert_eq!(set.any_in(range.clone()), range.clone().any(|page| is_in(&model, page)));
            prop_assert_eq!(set.first_in(range.clone()), range.clone().find(|&page| is_in(&model, page)));
            let run = range.take_while(|&page| is_in(&model, page)).count() as u64;
            prop_assert_eq!(set.run_from(at, pages), run);
        }
        let bitmap = set.to_bitmap();
        let ones = (0..PAGES).filter(|&page| is_in(&model, page));
        prop_assert_eq!(bitmap.iter_ones().collect::<Vec<_>>(), ones.collect::<Vec<_>>());
        let again = PageSet::new(PAGES);
        again.insert(0..3);
        again.insert_bitmap(&bitmap).unwrap();
        let added = (0..3).filter(|&page| !is_in(&model, page)).count() as u64;
        prop_assert_eq!(again.count(), set.count() + added);
    }

    /// A record is the plan and then every page read, in the order of its first sight; pages that
    /// follow one another are one run.
    #[test]
    fn a_record_has_each_page_once_in_the_order_it_was_first_seen(
        plan in runs(200, 5),
        reads in prop::collection::vec((0..220u64, 1..70u64), 0..30),
    ) {
        const PAGES: u64 = 200;
        let record = ReadRecord::behind(PAGES, &plan);
        for &(first, pages) in &reads {
            record.record(first, pages);
        }
        let read = reads.iter().flat_map(|&(first, pages)| first..first + pages);
        let mut order: Vec<u64> = Vec::new();
        for page in plan.iter().cloned().flatten().chain(read).filter(|&page| page < PAGES) {
            if !order.contains(&page) {
                order.push(page);
            }
        }
        let runs = record.runs();
        let pages = runs.iter().flat_map(|run| run.first_page..run.first_page + run.pages);
        prop_assert_eq!(pages.collect::<Vec<_>>(), order);
        for pair in runs.windows(2) {
            prop_assert_ne!(pair[0].first_page + pair[0].pages, pair[1].first_page);
        }
    }
}

use agentrun_artifact_format::GenerationBitmap;

use super::*;

/// Generations over `pages` pages: each a list of (page, zero).
pub(crate) fn chain(pages: u64, generations: &[&[(u64, bool)]]) -> GenerationChain {
    let bitmaps = generations
        .iter()
        .map(|owned| {
            let mut o = GenerationBitmap::new(pages);
            let mut z = GenerationBitmap::new(pages);
            for &(page, zero) in owned.iter() {
                o.set(page);
                if zero {
                    z.set(page);
                }
            }
            GenerationPages { owned: o, zero: z }
        })
        .collect();
    GenerationChain::from_bitmaps(pages, bitmaps).unwrap()
}

/// A base of 8 data pages, then a layer that owns page 2 as data, 3 as zero and 5 as data.
pub(crate) fn layered() -> GenerationChain {
    let base: Vec<(u64, bool)> = (0..8).map(|p| (p, false)).collect();
    chain(8, &[&base, &[(2, false), (3, true), (5, false)]])
}

#[test]
fn the_newest_owner_decides() {
    let c = layered();
    assert_eq!(c.owner(0), Some(0));
    assert_eq!(c.owner(2), Some(1));
    assert_eq!(
        c.resolve(1),
        PageSource::Data {
            generation: 0,
            data_page: 1
        }
    );
    assert_eq!(
        c.resolve(2),
        PageSource::Data {
            generation: 1,
            data_page: 0
        }
    );
    assert_eq!(c.resolve(3), PageSource::Zero { generation: 1 });
    assert_eq!(
        c.resolve(5),
        PageSource::Data {
            generation: 1,
            data_page: 1
        }
    );
    assert_eq!(c.pages(), 8);
    assert_eq!(c.bytes(), 8 * 4096);
}

#[test]
fn a_run_stops_where_the_source_changes() {
    let c = layered();
    assert_eq!(
        c.run_from(0, 64),
        (
            PageSource::Data {
                generation: 0,
                data_page: 0
            },
            2
        )
    );
    assert_eq!(c.run_from(3, 64), (PageSource::Zero { generation: 1 }, 1));
    assert_eq!(
        c.run_from(6, 64),
        (
            PageSource::Data {
                generation: 0,
                data_page: 6
            },
            2
        )
    );
    assert_eq!(c.run_from(0, 1).1, 1);
    assert_eq!(c.run_from(0, 0).1, 1);
}

#[test]
fn a_window_sees_only_its_generations() {
    let c = layered();
    let part = c.window(1, 1).unwrap();
    assert_eq!(part.generations(), 1..2);
    assert_eq!(part.resolve(0), PageSource::Unowned);
    assert_eq!(part.run_from(0, 64), (PageSource::Unowned, 2));
    assert_eq!(part.resolve(3), PageSource::Zero { generation: 1 });
    assert!(c.window(1, 2).is_err());
    assert!(c.window(1, 0).is_err());
}

#[test]
fn the_newest_generation_names_its_data_runs() {
    let c = layered();
    assert_eq!(c.newest_data_runs(), vec![2..3, 5..6]);
    let base = c.window(0, 0).unwrap();
    assert_eq!(base.newest_data_runs(), vec![0..8]);
}

#[test]
fn bitmaps_of_another_image_are_refused() {
    let good = GenerationPages {
        owned: GenerationBitmap::new(8),
        zero: GenerationBitmap::new(8),
    };
    let bad = GenerationPages {
        owned: GenerationBitmap::new(9),
        zero: GenerationBitmap::new(9),
    };
    assert!(GenerationChain::from_bitmaps(8, vec![good, bad]).is_err());
    assert!(GenerationChain::from_bitmaps(8, Vec::<GenerationPages>::new()).is_err());
}

#[test]
fn a_zero_page_outside_the_owned_is_refused_though_the_counts_agree() {
    let of = |pages: &[u64]| {
        let mut bitmap = GenerationBitmap::new(128);
        pages.iter().for_each(|&page| bitmap.set(page));
        bitmap
    };
    // Page 5 would read where page 0 lies, and the first of the others before the data's start.
    for (owned, zero) in [(of(&[0, 5, 6]), of(&[3])), (of(&[5, 6, 7]), of(&[0]))] {
        let base = GenerationPages {
            owned: GenerationBitmap::every_page(128),
            zero: GenerationBitmap::new(128),
        };
        let refused =
            GenerationChain::from_bitmaps(128, vec![base, GenerationPages { owned, zero }]);
        let refused = refused.unwrap_err().to_string();
        assert!(
            refused.contains("generation 1 has a zero page"),
            "{refused}"
        );
    }
}

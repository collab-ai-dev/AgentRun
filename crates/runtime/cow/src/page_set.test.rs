#![allow(clippy::unwrap_used, clippy::expect_used)]

use proptest::prelude::*;

use super::*;

#[test]
fn a_set_answers_its_pages_in_order_and_takes_none_past_its_table() {
    let mut set = PageSet::new(130);
    assert_eq!(set.iter().count(), 0);
    set.insert(3..5);
    set.insert(60..67);
    set.insert(129..400);
    set.insert(7..7);
    let pages: Vec<u64> = set.iter().take(10).collect();
    assert_eq!(pages, [3, 4, 60, 61, 62, 63, 64, 65, 66, 129]);
    assert!(set.contains(66) && !set.contains(67) && !set.contains(100_000));
}

proptest! {
    #[test]
    fn a_set_is_the_pages_that_were_put_in_it(
        runs in proptest::collection::vec((0u64..256, 0u64..140), 0..6)
    ) {
        let mut set = PageSet::new(256);
        let mut model = std::collections::BTreeSet::new();
        for (first, count) in runs {
            let run = first..(first + count).min(256);
            set.insert(run.clone());
            model.extend(run);
        }
        prop_assert_eq!(set.iter().collect::<Vec<_>>(), model.into_iter().collect::<Vec<_>>());
    }
}

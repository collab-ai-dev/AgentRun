use agentrun_artifact_format::GenerationBitmap;

use super::*;

#[test]
fn ranges_cross_words() {
    let set = PageSet::new(200);
    set.insert(60..130);
    assert!(!set.contains(59));
    assert!(set.contains(60));
    assert!(set.contains(129));
    assert!(!set.contains(130));
    assert_eq!(set.count(), 70);
    assert!(set.any_in(0..61));
    assert!(!set.any_in(0..60));
    assert!(!set.any_in(130..200));
    set.remove(64..128);
    assert_eq!(set.count(), 6);
    assert_eq!(set.first_in(0..200), Some(60));
    assert_eq!(set.first_in(64..200), Some(128));
    assert_eq!(set.first_in(130..200), None);
    assert_eq!(set.run_from(60, 100), 4);
    assert_eq!(set.run_from(61, 2), 2);
    // Past the image nothing is set or touched.
    set.insert(190..400);
    assert_eq!(set.count(), 16);
    assert!(!set.contains(300));
}

#[test]
fn a_set_round_trips_through_a_bitmap() {
    let set = PageSet::new(130);
    set.insert(3..5);
    set.insert(128..130);
    let bitmap = set.to_bitmap();
    assert_eq!(bitmap.iter_ones().collect::<Vec<_>>(), vec![3, 4, 128, 129]);
    let other = PageSet::new(130);
    other.insert_bitmap(&bitmap).unwrap();
    assert_eq!(other.count(), 4);
    assert!(other.insert_bitmap(&GenerationBitmap::new(64)).is_err());
}

#[test]
fn a_page_of_the_other_set_is_not_added() {
    let (set, removed) = (PageSet::new(200), PageSet::new(200));
    removed.insert(60..70);
    removed.insert(127..128);
    set.insert_unless(50..150, &removed);
    assert_eq!(set.count(), 100 - 11);
    assert!(set.contains(59) && set.contains(70) && set.contains(149));
    assert!(!set.any_in(60..70) && !set.contains(127) && !set.contains(150));
}

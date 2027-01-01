use super::*;

#[test]
fn the_smallest_free_number_is_given_and_none_twice() {
    let numbers = Numbers::from(5);
    let mut n = numbers.lock();
    assert_eq!([n.take(), n.take(), n.take()], [5, 6, 7]);
    n.free.insert(6);
    n.free.insert(5);
    assert_eq!([n.take(), n.take(), n.take()], [5, 6, 8]);
}

#[test]
fn a_number_stays_its_holders_and_comes_back_with_it() {
    let (a, b) = (NsNumber::default(), NsNumber::default());
    let (first, second) = (a.get(), b.get());
    assert_ne!(first, second);
    assert!(first >= FIRST_MADE && second >= FIRST_MADE);
    assert_eq!(a.get(), first);
    assert!(!SHOWN.lock().free.contains(&first));
    let tag = TagNumber::default();
    assert!(tag.get() >= 1 && tag.get() < FIRST_MADE);
    // One nobody asked for took nothing.
    assert_eq!(format!("{:?}", NsNumber::default()), "NsNumber(None)");
}

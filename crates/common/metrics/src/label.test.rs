use super::{LabelSet, check_label_names};

#[derive(Clone, Copy, crate::LabelSet)]
enum StatusClass {
    #[label(value = "2xx")]
    Success,
    #[label(value = "4xx")]
    ClientError,
    #[label(value = "5xx")]
    ServerError,
}

#[derive(Clone, Copy, crate::LabelSet)]
#[label(name = "result")]
enum Outcome {
    Hit,
    Miss,
}

#[derive(Clone, Copy, crate::LabelSet)]
enum RingThenPool {
    RingFirst,
    Pool,
}

#[derive(Clone, Copy, crate::LabelSet)]
struct Take {
    status: StatusClass,
    #[label(name = "outcome")]
    result: Outcome,
}

#[test]
fn an_enum_is_one_label_named_after_the_enum() {
    assert_eq!(StatusClass::CARDINALITY, 3);
    assert_eq!(StatusClass::NAMES, &["status_class"]);
    assert_eq!(StatusClass::ClientError.index(), 1);
    assert_eq!(StatusClass::value(2, 0), "5xx");
    assert_eq!(StatusClass::value(3, 0), "");
    assert_eq!(StatusClass::value(0, 1), "");
    assert_eq!(RingThenPool::NAMES, &["ring_then_pool"]);
    assert_eq!(RingThenPool::value(0, 0), "ring_first");
    assert_eq!(RingThenPool::RingFirst.index(), 0);
    assert_eq!(RingThenPool::Pool.index(), 1);
}

#[test]
fn an_attribute_renames_the_label() {
    assert_eq!(Outcome::NAMES, &["result"]);
    assert_eq!(Outcome::value(1, 0), "miss");
}

#[test]
fn a_struct_numbers_every_combination_first_field_first() {
    assert_eq!(Take::CARDINALITY, 6);
    assert_eq!(Take::NAMES, &["status", "outcome"]);
    let mut seen = [false; 6];
    for status in [
        StatusClass::Success,
        StatusClass::ClientError,
        StatusClass::ServerError,
    ] {
        for result in [Outcome::Hit, Outcome::Miss] {
            let index = Take { status, result }.index();
            assert!(!seen[index]);
            seen[index] = true;
            assert_eq!(Take::value(index, 0), StatusClass::value(status.index(), 0));
            assert_eq!(Take::value(index, 1), Outcome::value(result.index(), 0));
        }
    }
    assert!(seen.iter().all(|s| *s));
    let take = Take {
        status: StatusClass::ServerError,
        result: Outcome::Miss,
    };
    assert_eq!(take.index(), 5);
    assert_eq!(Take::value(0, 2), "");
}

#[test]
fn the_empty_set_has_one_series() {
    assert_eq!(<() as LabelSet>::CARDINALITY, 1);
    assert!(<() as LabelSet>::NAMES.is_empty());
    assert_eq!(().index(), 0);
}

#[test]
fn valid_label_names_pass() {
    check_label_names(&["state", "le_bound", "_x"], false);
    check_label_names(&["le"], false);
}

#[test]
#[should_panic(expected = "a histogram's labels do not include le")]
fn le_is_refused_in_a_histogram() {
    check_label_names(&["lane", "le"], true);
}

#[test]
#[should_panic(expected = "a label name appears twice")]
fn a_repeated_name_is_refused() {
    check_label_names(&["lane", "lane"], false);
}

#[test]
#[should_panic(expected = "a label name does not start with __")]
fn a_reserved_name_is_refused() {
    check_label_names(&["__name__"], false);
}

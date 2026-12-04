use super::*;

#[test]
fn the_platform_marks_the_fixed_answers_and_the_yield() {
    assert_eq!(mark_of(39, Answer::Value(7)), Some((7, Some((0, 7)))));
    assert_eq!(mark_of(186, Answer::Value(9)), Some((7 | 8, Some((1, 9)))));
    assert_eq!(mark_of(24, Answer::Yield), Some((7 | (8 << 3), None)));
    assert_eq!(mark_of(202, Answer::Futex), Some((7 | (9 << 3), None)));
    for nr in [0, 1, 5, 8, 17] {
        assert_eq!(
            mark_of(nr, Answer::File),
            Some((7 | (10 << 3), None)),
            "{nr}"
        );
    }
    assert_eq!(mark_of(2, Answer::File), None);
    assert_eq!(mark_of(39, Answer::File), None);
    assert_eq!(mark_of(110, Answer::Value(1)), None);
}

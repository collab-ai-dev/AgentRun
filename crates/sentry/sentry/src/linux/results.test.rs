use super::*;

#[test]
fn results_take_four_slots_and_2048_bytes_of_one_space() {
    let mut p = Pending::default();
    assert_eq!(place(&p, 7, 0), None);
    assert_eq!(place(&p, 7, 13), Some(2048));
    p = Pending {
        count: 1,
        used: 16,
        serial: 7,
    };
    assert_eq!(place(&p, 7, 8), Some(2064));
    // Another space's results wait: nothing of this one joins them.
    assert_eq!(place(&p, 8, 8), None);
    assert_eq!(place(&p, 7, 2032), Some(2064));
    assert_eq!(place(&p, 7, 2033), None);
    p.count = 4;
    assert_eq!(place(&p, 7, 8), None);
}

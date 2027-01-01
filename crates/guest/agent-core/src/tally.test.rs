use super::*;

#[test]
fn a_flood_has_few_lines() {
    let tally = Tally::default();
    let told: Vec<u64> = (0..5).filter_map(|_| tally.count()).collect();
    assert_eq!(told, [1, 2, 4]);
    assert_eq!((5..1000).filter_map(|_| tally.count()).count(), 7);
}

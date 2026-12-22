use super::*;

#[test]
fn a_span_draws_every_value_of_its_range_and_none_outside() {
    let span: Span = "3:7".parse().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for key in 0..1_000 {
        seen.insert(span.draw(key));
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), [3, 4, 5, 6, 7]);
    assert_eq!("4".parse::<Span>().unwrap(), Span { min: 4, max: 4 });
    assert!("7:3".parse::<Span>().is_err());
    assert!("0:86400001".parse::<Span>().is_err());
    assert!("x".parse::<Span>().is_err());
}

#[test]
fn the_first_of_a_thousand_skewed_tenants_sends_an_eighth() {
    let skewed = Skewed::new(1_000, 1.0);
    let of = (0..100_000u64)
        .filter(|i| skewed.draw(key(&[7, *i])) == 0)
        .count();
    // 1 over the 1,000th harmonic number, 13.4 %, within three standard deviations.
    assert!((13_000..=13_800).contains(&of), "{of}");
    let even = Skewed::new(8, 0.0);
    let mut by = [0u32; 8];
    for i in 0..80_000u64 {
        by[even.draw(key(&[9, i]))] += 1;
    }
    assert!(by.iter().all(|n| (9_600..=10_400).contains(n)), "{by:?}");
}

#[test]
fn a_key_is_a_function_of_its_parts_and_their_order() {
    assert_eq!(key(&[1, 2, 3]), key(&[1, 2, 3]));
    assert_ne!(key(&[1, 2, 3]), key(&[3, 2, 1]));
    assert_ne!(key(&[1, 2]), key(&[1, 2, 0]));
}

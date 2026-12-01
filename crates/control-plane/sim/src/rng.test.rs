use super::*;

#[test]
fn one_seed_draws_one_sequence() {
    let mut a = SimRng::new(42);
    let mut b = SimRng::new(42);
    let first: Vec<u64> = (0..64).map(|_| a.next_u64()).collect();
    let second: Vec<u64> = (0..64).map(|_| b.next_u64()).collect();
    assert_eq!(first, second);
    let mut c = SimRng::new(43);
    let third: Vec<u64> = (0..64).map(|_| c.next_u64()).collect();
    assert_ne!(first, third);
}

#[test]
fn a_fork_is_its_own_stream_and_replays() {
    let mut a = SimRng::new(7);
    let mut b = SimRng::new(7);
    let mut fa = a.fork(3);
    let mut fb = b.fork(3);
    assert_eq!(fa.next_u64(), fb.next_u64());
    // The parents moved alike.
    assert_eq!(a.next_u64(), b.next_u64());
    let mut other = SimRng::new(7).fork(4);
    assert_ne!(SimRng::new(7).fork(3).next_u64(), other.next_u64());
}

#[test]
fn below_and_between_stay_in_bounds() {
    let mut rng = SimRng::new(1);
    for bound in [1u64, 2, 3, 7, 100, 1 << 40] {
        for _ in 0..1_000 {
            assert!(rng.below(bound) < bound);
        }
    }
    assert_eq!(rng.below(0), 0);
    for _ in 0..1_000 {
        let v = rng.between(10, 20);
        assert!((10..=20).contains(&v));
    }
    assert_eq!(rng.between(5, 5), 5);
    assert_eq!(rng.between(9, 3), 9);
}

#[test]
fn below_is_near_uniform() {
    let mut rng = SimRng::new(99);
    let mut counts = [0u32; 6];
    for _ in 0..60_000 {
        counts[usize::try_from(rng.below(6)).unwrap()] += 1;
    }
    for c in counts {
        assert!((9_000..11_000).contains(&c), "{counts:?}");
    }
}

#[test]
fn chance_follows_its_parts_per_million() {
    let mut rng = SimRng::new(5);
    assert!(!rng.chance(0));
    assert!((0..1_000).all(|_| rng.chance(1_000_000)));
    let hits = (0..100_000).filter(|_| rng.chance(250_000)).count();
    assert!((23_500..26_500).contains(&hits), "{hits}");
}

#[test]
fn pick_answers_an_index_or_none() {
    let mut rng = SimRng::new(2);
    assert_eq!(rng.pick(0), None);
    for _ in 0..100 {
        assert!(rng.pick(3).unwrap() < 3);
    }
}

#[test]
fn exponential_waits_have_their_mean_and_bounds() {
    let mut rng = SimRng::new(11);
    let n = 50_000u64;
    let mut sum = 0u64;
    for _ in 0..n {
        let w = rng.exponential_ms(100);
        assert!((1..=2_000).contains(&w));
        sum += w;
    }
    let mean = sum / n;
    assert!((90..=110).contains(&mean), "{mean}");
    assert_eq!(rng.exponential_ms(0), 0);
}

#[test]
fn the_logarithm_is_built_from_exact_operations() {
    // -ln(1/2) and -ln(1/4), and a value near 1.
    let half = ln_ratio(1 << 31);
    assert!((half - std::f64::consts::LN_2).abs() < 1e-12, "{half}");
    let quarter = ln_ratio(1 << 30);
    assert!((quarter - 2.0 * std::f64::consts::LN_2).abs() < 1e-12);
    let near_one = ln_ratio((1u64 << 32) - 1);
    assert!((0.0..1e-6).contains(&near_one));
    let x = 3_000_000_000u64;
    let expected = -((x as f64) / 4_294_967_296.0).ln();
    assert!((ln_ratio(x) - expected).abs() < 1e-12);
}

#[test]
fn bytes16_fills_both_halves() {
    let mut rng = SimRng::new(3);
    let b = rng.bytes16();
    assert_ne!(&b[..8], &[0u8; 8]);
    assert_ne!(&b[8..], &[0u8; 8]);
}

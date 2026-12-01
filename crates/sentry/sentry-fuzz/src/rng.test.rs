use super::*;

#[test]
fn the_shifts_are_13_7_17() {
    let mut r = Rng::new(1);
    let mut x: u64 = 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    assert_eq!(r.word(), x);
}

#[test]
fn a_seed_is_or_ed_with_one() {
    assert_eq!(Rng::new(0), Rng::new(1));
    assert_eq!(Rng::new(2), Rng::new(3));
    let mut z = Rng::new(0);
    assert_ne!(z.word(), 0);
}

#[test]
fn below_is_next_modulo() {
    let mut a = Rng::new(0x9e37_79b9_7f4a_7c15);
    let mut b = a;
    for n in [1u64, 2, 12, 470, 131_072] {
        assert_eq!(a.below(n), b.word() % n);
    }
    assert_eq!(a.below(0), 0);
}

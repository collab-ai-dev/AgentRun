use crate::resource::ResourceVector;

use super::*;

fn ratio(num: u128, den: u128) -> Ratio {
    Ratio::new(num, den).unwrap()
}

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

fn tenant(text: &str) -> TenantId {
    TenantId::parse(text).unwrap()
}

#[test]
fn wide_products_are_exact() {
    assert_eq!(mul_wide(3, 5), (0, 15));
    assert_eq!(mul_wide(1 << 127, 2), (1, 0));
    assert_eq!(mul_wide(u128::MAX, u128::MAX), (u128::MAX - 1, 1));
    assert_eq!(mul_wide(u128::MAX, 1), (0, u128::MAX));
    let a = (1u128 << 100) + 12_345;
    let b = (1u128 << 90) + 678;
    // (2^100 + x)(2^90 + y) = 2^190 + y 2^100 + x 2^90 + xy, with y 2^100 + x 2^90 + xy
    // below 2^128.
    let (high, low) = mul_wide(a, b);
    assert_eq!(high, 1u128 << 62);
    assert_eq!(low, (678u128 << 100) + (12_345u128 << 90) + 12_345 * 678);
}

#[test]
fn ratios_compare_exactly() {
    assert_eq!(ratio(1, 2), ratio(2, 4));
    assert!(ratio(1, 3) < ratio(1, 2));
    assert!(Ratio::ZERO < ratio(1, u128::MAX));
    assert!(ratio(u128::MAX - 1, u128::MAX) < Ratio::ONE);
    // Two ratios that differ far below what a float would tell apart.
    let big = u128::MAX / 3;
    assert!(ratio(big, big + 1) < ratio(big + 1, big + 2));
    assert!(Ratio::new(1, 0).is_err());
    assert_eq!(Ratio::from_ppm(500_000), ratio(1, 2));
}

#[test]
fn weights_and_shares_are_bounded() {
    assert!(Weight::new(0).is_err());
    assert!(Weight::new(Weight::MAX).is_ok());
    assert!(Weight::new(Weight::MAX + 1).is_err());
    assert_eq!(Weight::default().get(), 1);
    assert!(Share::from_ppm(PPM + 1).is_err());
    assert_eq!(Share::WHOLE.ratio(), Ratio::ONE);
}

#[test]
fn the_dominant_share_is_the_largest_and_the_weight_divides_it() {
    let capacity = vector(&[("vcpu", 100_000), ("memory", 1_000), ("gpu", 0)]);
    let usage = vector(&[("vcpu", 10_000), ("memory", 300), ("gpu", 5)]);
    let share = FairShare::of(&usage, &capacity, Weight::DEFAULT);
    assert_eq!(share.dominant(), ratio(3, 10));
    assert_eq!(share.weighted(), ratio(3, 10));
    let heavy = FairShare::of(&usage, &capacity, Weight::new(3).unwrap());
    assert_eq!(heavy.dominant(), ratio(3, 10));
    assert_eq!(heavy.weighted(), ratio(1, 10));
    assert!(heavy < share);
    let idle = FairShare::of(&ResourceVector::new(), &capacity, Weight::DEFAULT);
    assert_eq!(idle.weighted(), Ratio::ZERO);
}

#[test]
fn a_deficit_is_the_distance_below_the_guarantee() {
    let capacity = vector(&[("vcpu", 1_000)]);
    let share = FairShare::of(&vector(&[("vcpu", 100)]), &capacity, Weight::DEFAULT);
    let guarantee = Share::from_ppm(250_000).unwrap();
    assert_eq!(share.deficit(guarantee), Some(ratio(15, 100)));
    let at = FairShare::of(&vector(&[("vcpu", 250)]), &capacity, Weight::DEFAULT);
    assert_eq!(at.deficit(guarantee), None);
    let above = FairShare::of(&vector(&[("vcpu", 900)]), &capacity, Weight::DEFAULT);
    assert_eq!(above.deficit(guarantee), None);
}

#[test]
fn terms_default_and_validate() {
    let terms = TenantTerms::default().validate().unwrap();
    assert_eq!(terms.max_queued_operations, 1_000);
    assert_eq!(terms.max_admitted_operations, 1_024);
    assert_eq!(terms.max_running_sandboxes, 10_000);
    assert_eq!(terms.max_share, Share::WHOLE);
    assert!(
        TenantTerms {
            max_admitted_operations: 0,
            ..terms
        }
        .validate()
        .is_err()
    );
    assert!(
        TenantTerms {
            guaranteed_share: Some(Share::from_ppm(600_000).unwrap()),
            max_share: Share::from_ppm(500_000).unwrap(),
            ..terms
        }
        .validate()
        .is_err()
    );
    assert!(
        TenantTerms {
            max_share: Share::from_ppm(0).unwrap(),
            ..terms
        }
        .validate()
        .is_err()
    );
}

#[test]
fn standing_follows_the_limits() {
    let terms = TenantTerms {
        max_admitted_operations: 2,
        max_running_sandboxes: 3,
        max_queued_operations: 4,
        ..TenantTerms::default()
    };
    let load = |under_way, running| TenantLoad {
        queued: 0,
        running,
        under_way,
    };
    assert_eq!(terms.standing(load(1, 1)), TenantStanding::Open);
    assert_eq!(terms.standing(load(2, 0)), TenantStanding::AtAdmittedLimit);
    // What is under way counts as running too.
    assert_eq!(terms.standing(load(1, 2)), TenantStanding::AtRunningLimit);
    assert_eq!(terms.standing(load(2, 1)), TenantStanding::AtRunningLimit);
    assert_eq!(terms.standing(load(0, 3)), TenantStanding::AtRunningLimit);
    assert!(terms.accepts_queued(3));
    assert!(!terms.accepts_queued(4));
}

#[test]
fn the_maximum_share_holds_every_resource() {
    let terms = TenantTerms {
        max_share: Share::from_ppm(500_000).unwrap(),
        ..TenantTerms::default()
    };
    let capacity = vector(&[("vcpu", 1_000), ("memory", 2_000)]);
    assert!(terms.within_max_share(&vector(&[("vcpu", 500), ("memory", 1_000)]), &capacity));
    assert!(!terms.within_max_share(&vector(&[("vcpu", 501)]), &capacity));
    // A resource no live node has is not judged.
    assert!(terms.within_max_share(&vector(&[("gpu", 9)]), &capacity));
}

#[test]
fn tenants_file_by_deficit_then_share_then_arrival_then_id() {
    let capacity = vector(&[("vcpu", 1_000)]);
    let share = |used| FairShare::of(&vector(&[("vcpu", used)]), &capacity, Weight::DEFAULT);
    let guarantee = Some(Share::from_ppm(500_000).unwrap());
    let deep = FairKey::new(&share(100), guarantee, UnixMs(9), tenant("aaaaaaa5"));
    let shallow = FairKey::new(&share(400), guarantee, UnixMs(1), tenant("aaaaaaa4"));
    let low = FairKey::new(&share(200), None, UnixMs(5), tenant("aaaaaaa3"));
    let early = FairKey::new(&share(300), None, UnixMs(1), tenant("aaaaaaa2"));
    let late = FairKey::new(&share(300), None, UnixMs(2), tenant("aaaaaaa0"));
    let tie = FairKey::new(&share(300), None, UnixMs(2), tenant("aaaaaaa1"));
    // At its guarantee, a tenant has no deficit.
    let met = FairKey::new(&share(500), guarantee, UnixMs(0), tenant("aaaaaaa6"));
    assert_eq!(met.deficit, None);

    let mut keys = vec![met, tie, late, early, low, shallow, deep];
    keys.sort();
    assert_eq!(keys, [deep, shallow, low, early, late, tie, met]);
}

/// A cell that sells none of a resource, or nothing yet, gives nobody a share of it.
#[test]
fn a_cell_that_sells_nothing_gives_no_share() {
    let usage = vector(&[("vcpu", 10)]);
    let share = FairShare::of(&usage, &ResourceVector::new(), Weight::DEFAULT);
    assert_eq!(share.dominant(), Ratio::ZERO);
}

proptest::proptest! {
    /// The dominant share of what fits in the cell is at most all of it, and none only for
    /// nothing.
    #[test]
    fn the_share_of_what_fits_is_at_most_the_whole(
        sold in proptest::array::uniform2(1u64..1_000_000),
        ppm in proptest::array::uniform2(0u64..=1_000_000),
    ) {
        let part = |sold: u64, ppm: u64| sold * ppm / 1_000_000;
        let capacity = vector(&[("memory", sold[0]), ("vcpu", sold[1])]);
        let usage = vector(&[("memory", part(sold[0], ppm[0])), ("vcpu", part(sold[1], ppm[1]))]);
        let share = FairShare::of(&usage, &capacity, Weight::DEFAULT);
        proptest::prop_assert!(share.dominant() <= Ratio::ONE);
        proptest::prop_assert_eq!(share.dominant() == Ratio::ZERO, usage.is_zero());
    }
}

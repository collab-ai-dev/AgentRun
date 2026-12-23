use super::*;

fn name(text: &str) -> ResourceName {
    ResourceName::parse(text).unwrap()
}

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

#[test]
fn resource_names_are_lowercase_names() {
    for text in [SANDBOX, VCPU, MEMORY, DISK, NATIVE_NETWORK_SLOTS, "gpu0"] {
        assert_eq!(name(text).as_str(), text);
    }
    let too_long = "a".repeat(MAX_RESOURCE_NAME_LEN + 1);
    for text in [
        "",
        "0cpu",
        "_cpu",
        "Cpu",
        "cpu-x",
        "cpu.x",
        too_long.as_str(),
    ] {
        assert!(ResourceName::parse(text).is_err(), "{text:?}");
    }
}

#[test]
fn a_wire_vector_is_sorted_with_each_name_once() {
    let sorted = vec![(name("disk"), 1), (name("memory"), 2), (name("vcpu"), 3)];
    assert!(ResourceVector::from_sorted(sorted).is_ok());
    let unsorted = vec![(name("vcpu"), 3), (name("disk"), 1)];
    assert!(ResourceVector::from_sorted(unsorted.clone()).is_err());
    assert_eq!(
        ResourceVector::from_entries(unsorted).unwrap(),
        vector(&[("disk", 1), ("vcpu", 3)])
    );
    let twice = vec![(name("disk"), 1), (name("disk"), 2)];
    assert!(ResourceVector::from_sorted(twice.clone()).is_err());
    assert!(ResourceVector::from_entries(twice).is_err());
}

#[test]
fn an_unnamed_resource_is_zero() {
    let request = vector(&[("vcpu", 2_000), ("memory", 1 << 30)]);
    assert_eq!(request.get("vcpu"), 2_000);
    assert_eq!(request.get("disk"), 0);
    assert_eq!(request.len(), 2);
    assert!(!request.is_zero());
    assert!(vector(&[("vcpu", 0)]).is_zero());
    assert!(ResourceVector::new().is_zero());
}

#[test]
fn a_request_fits_room_that_holds_each_quantity() {
    let request = vector(&[("vcpu", 2_000), ("memory", 1_024)]);
    assert!(request.fits_in(&vector(&[("vcpu", 2_000), ("memory", 1_024), ("disk", 9)])));
    assert!(!request.fits_in(&vector(&[("vcpu", 1_999), ("memory", 4_096)])));
    assert!(!request.fits_in(&vector(&[("vcpu", 4_000)])));
    assert!(ResourceVector::new().fits_in(&ResourceVector::new()));
}

#[test]
fn whole_copies_follow_the_scarcest_resource() {
    let request = vector(&[("vcpu", 2_000), ("memory", 1_024), ("disk", 0)]);
    let room = vector(&[("vcpu", 9_000), ("memory", 3_000)]);
    assert_eq!(request.copies_in(&room), Some(2));
    assert_eq!(request.copies_in(&vector(&[("vcpu", 9_000)])), Some(0));
    assert_eq!(vector(&[("disk", 0)]).copies_in(&room), None);
}

#[test]
fn vectors_add_and_subtract() {
    let left = vector(&[("vcpu", 1), ("memory", 2)]);
    let right = vector(&[("memory", 3), ("disk", 4)]);
    assert_eq!(
        left.checked_add(&right).unwrap(),
        vector(&[("vcpu", 1), ("memory", 5), ("disk", 4)])
    );
    assert!(
        vector(&[("vcpu", u64::MAX)])
            .checked_add(&vector(&[("vcpu", 1)]))
            .is_err()
    );
    assert_eq!(
        vector(&[("vcpu", 5), ("memory", 1)])
            .saturating_sub(&vector(&[("vcpu", 2), ("memory", 9)])),
        vector(&[("vcpu", 3)])
    );
}

#[test]
fn a_quantity_of_zero_leaves_no_entry() {
    assert_eq!(vector(&[("vcpu", 0), ("disk", 1)]), vector(&[("disk", 1)]));
    assert!(vector(&[("vcpu", 0)]).is_empty());
    // An entry of 0 out of order is still malformed.
    assert!(ResourceVector::from_sorted(vec![(name("vcpu"), 0), (name("disk"), 1)]).is_err());
    let mut sum = vector(&[("vcpu", 2), ("memory", 1)]);
    sum.checked_sub_assign(&vector(&[("vcpu", 2)])).unwrap();
    assert_eq!(sum, vector(&[("memory", 1)]));
}

#[test]
fn a_sum_that_cannot_be_moved_is_left_as_it_was() {
    let before = vector(&[("disk", 1), ("vcpu", u64::MAX)]);
    let mut sum = before.clone();
    assert!(
        sum.checked_add_assign(&vector(&[("disk", 4), ("vcpu", 1)]))
            .is_err()
    );
    assert_eq!(sum, before);
    assert!(
        sum.checked_sub_assign(&vector(&[("disk", 1), ("memory", 1)]))
            .is_err()
    );
    assert_eq!(sum, before);
}

#[test]
fn room_less_what_is_held_reads_as_the_difference() {
    let room = vector(&[("vcpu", 5), ("memory", 4)]);
    let held = vector(&[("vcpu", 3), ("memory", 9)]);
    for request in [
        vector(&[("vcpu", 2)]),
        vector(&[("vcpu", 3)]),
        vector(&[("memory", 1)]),
        ResourceVector::new(),
    ] {
        assert_eq!(
            request.fits_in_less(&room, &held),
            request.fits_in(&room.saturating_sub(&held)),
            "{request:?}"
        );
    }
}

#[test]
fn a_bound_rises_to_the_most_of_each_resource() {
    let mut bound = vector(&[("vcpu", 5), ("memory", 1)]);
    bound.raise_to(&vector(&[("memory", 3), ("disk", 7), ("vcpu", 2)]));
    assert_eq!(bound, vector(&[("vcpu", 5), ("memory", 3), ("disk", 7)]));
}

#[test]
fn a_request_fits_what_is_left_beside_what_is_held() {
    let free = vector(&[("memory", 16), ("vcpu", 8)]);
    let request = vector(&[("memory", 8), ("vcpu", 2)]);
    for (request, held, fits) in [
        (&request, ("vcpu", 6), true),
        (&request, ("vcpu", 7), false),
        (&request, ("memory", 16), false),
        (&request, ("disk", 99), true),
        (&ResourceVector::new(), ("vcpu", 99), true),
    ] {
        let held_vector = vector(&[held]);
        assert_eq!(request.fits_in_less(&free, &held_vector), fits, "{held:?}");
    }
}

#[test]
fn a_subtraction_leaves_nothing_of_what_was_less() {
    let left = vector(&[("memory", 4), ("vcpu", 10)]);
    let taken = vector(&[("disk", 1), ("memory", 9), ("vcpu", 3)]);
    assert_eq!(left.saturating_sub(&taken), vector(&[("vcpu", 7)]));
}

proptest::proptest! {
    /// What is added and taken away again leaves what there was.
    #[test]
    fn adding_and_taking_away_changes_nothing(
        left in proptest::array::uniform4(0u64..1_000_000),
        more in proptest::array::uniform4(0u64..1_000_000),
    ) {
        let of = |quantities: [u64; 4]| {
            vector(&[
                ("disk", quantities[0]),
                ("memory", quantities[1]),
                ("sandbox", quantities[2]),
                ("vcpu", quantities[3]),
            ])
        };
        let (left, more) = (of(left), of(more));
        let mut sum = left.checked_add(&more).unwrap();
        proptest::prop_assert!(more.fits_in(&sum));
        sum.checked_sub_assign(&more).unwrap();
        proptest::prop_assert_eq!(sum, left);
    }
}

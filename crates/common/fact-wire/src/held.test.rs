use proptest::prelude::*;

use super::*;

const MIB: u64 = 1 << 20;

fn names(count: usize) -> Vec<ResourceName> {
    (0..count)
        .map(|at| ResourceName::parse(&format!("r{at:02}")).unwrap())
        .collect()
}

#[test]
fn a_row_takes_24_bytes_and_what_nodes_sell_fits_in_place() {
    assert_eq!(size_of::<Row>(), 24);
    for held in [
        [1, 100, 37 * 1_024 * MIB, 5_000 * MIB, 1],
        [1_000, 128_000, 8 << 40, 64 << 40, 1_000],
        [0; 5],
    ] {
        let row = Row::of(&held);
        assert!(matches!(row, Row::Packed(_)), "{held:?}");
        assert_eq!(std::array::from_fn(|column| row.get(column)), held);
    }
    // One odd byte past 26 bits is kept whole, not rounded.
    let odd = (1 << 26) + 1;
    assert_eq!(Row::of(&[odd]).get(0), odd);
    assert!(matches!(Row::of(&[odd]), Row::Whole(_)));
    assert!(matches!(Row::of(&[1; 6]), Row::Whole(_)));
}

proptest! {
    /// A row gives back what it was made of, and equal quantities make equal rows.
    #[test]
    fn a_row_is_its_quantities(
        quantities in prop::collection::vec(
            prop_oneof![
                Just(0u64),
                0..1_000u64,
                (0..1u64 << 26, 0..38u32).prop_map(|(kept, shift)| kept << shift),
                any::<u64>(),
            ],
            0..8,
        ),
        other in 0..8usize,
    ) {
        let row = Row::of(&quantities);
        let read: Vec<u64> = (0..quantities.len()).map(|column| row.get(column)).collect();
        prop_assert_eq!(&read, &quantities);
        prop_assert_eq!(row.get(quantities.len()), 0);
        prop_assert_eq!(&row, &Row::of(&read));
        if let Some(quantity) = quantities.get(other) {
            let mut moved = quantities.clone();
            moved[other] = quantity.wrapping_add(1);
            prop_assert_ne!(&row, &Row::of(&moved));
        }

        let columns = names(quantities.len());
        let held = Held::new(&columns, &row);
        let vector = ResourceVector::from_entries(
            columns.iter().cloned().zip(quantities.iter().copied()).collect(),
        )
        .unwrap();
        prop_assert!(held == vector);
        prop_assert_eq!(held.is_zero(), vector.is_zero());
        for (name, quantity) in columns.iter().zip(&quantities) {
            prop_assert_eq!(held.get(name.as_str()), *quantity);
        }
    }
}

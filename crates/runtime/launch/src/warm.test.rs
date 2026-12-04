use super::*;

fn sellable() -> Charge {
    Charge::new(4_096, 4_780_000, 4_096_003, 1_000_000, 4_096)
}

#[test]
fn the_ceiling_is_the_share_rounded_down() {
    let ceiling = WarmCeiling::new(&sellable(), 0.25).unwrap();
    assert_eq!(ceiling.vcpu_millicores(), 1_195_000);
    // 4,096,003 / 4 = 1,024,000.75: rounded down.
    assert_eq!(ceiling.memory_mib(), 1_024_000);
    let whole = WarmCeiling::new(&sellable(), 1.0).unwrap();
    assert_eq!(whole.memory_mib(), 4_096_003);
}

#[test]
fn a_fraction_outside_zero_to_one_is_refused() {
    for fraction in [0.0, -0.1, 1.000_001, f64::NAN, f64::INFINITY] {
        assert!(
            WarmCeiling::new(&sellable(), fraction).is_err(),
            "{fraction}"
        );
    }
    assert!(WarmCeiling::new(&sellable(), 1e-9).is_ok());
}

#[test]
fn a_warm_create_fits_up_to_the_ceiling_and_not_past_it() {
    let ceiling = WarmCeiling::new(&Charge::new(10, 8_000, 8_000, 100, 10), 0.5).unwrap();
    let guest = Charge::new(1, 2_000, 2_000, 10, 1);
    let stock = Charge::new(1, 2_000, 2_000, 10, 1);
    ceiling.admit(&stock, &guest).unwrap();
    let full = Charge::new(2, 4_000, 2_000, 20, 2);
    let refusal = ceiling.admit(&full, &guest).unwrap_err();
    assert_eq!(refusal.code(), RefusalCode::WarmCeiling);
    assert!(refusal.detail().contains("vCPU"), "{refusal}");
    let memory_full = Charge::new(2, 2_000, 3_000, 20, 2);
    let refusal = ceiling.admit(&memory_full, &guest).unwrap_err();
    assert!(refusal.detail().contains("memory"), "{refusal}");
    // Disk and slots are not bounded by the warm ceiling.
    ceiling
        .admit(&Charge::ZERO, &Charge::new(100, 0, 0, 10_000, 100))
        .unwrap();
    assert!(
        ceiling
            .admit(&Charge::new(0, u64::MAX, 0, 0, 0), &guest)
            .is_err()
    );
}

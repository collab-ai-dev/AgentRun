use rcgen::{CertificateParams, KeyPair, date_time_ymd};

use super::*;

fn certificate(from: (i32, u8, u8), to: (i32, u8, u8)) -> CertificateDer<'static> {
    let mut params = CertificateParams::new(vec!["node.cell".to_owned()]).unwrap();
    params.not_before = date_time_ymd(from.0, from.1, from.2);
    params.not_after = date_time_ymd(to.0, to.1, to.2);
    let key = KeyPair::generate().unwrap();
    params.self_signed(&key).unwrap().der().clone()
}

#[test]
fn the_times_are_those_the_certificate_was_made_with() {
    // Across the leap day, the turn of a year, and 2050, from where the year has four digits.
    for (from, to, seconds) in [
        (
            (2026, 12, 24),
            (2026, 12, 25),
            (1_798_070_400, 1_798_156_800),
        ),
        ((1999, 12, 31), (2000, 3, 1), (946_598_400, 951_868_800)),
        ((2024, 2, 29), (2050, 1, 1), (1_709_164_800, 2_524_608_000)),
    ] {
        let validity = Validity::of(&certificate(from, to)).unwrap();
        assert_eq!((validity.not_before, validity.not_after), seconds);
    }
}

#[test]
fn what_is_left_of_a_life() {
    let validity = Validity {
        not_before: 100,
        not_after: 200,
    };
    assert!(validity.includes(100) && validity.includes(200));
    assert!(!validity.includes(99) && !validity.includes(201));
    for (now, left) in [(100, 1.0), (180, 0.2), (200, 0.0), (900, 0.0), (0, 1.0)] {
        assert!((validity.left(now) - left).abs() < 1e-9, "{now}");
    }
}

/// Every cut of a certificate, and any one byte of its first part changed: an answer or none, and
/// never a panic.
#[test]
fn bytes_that_are_no_certificate_have_no_times() {
    let whole = certificate((2026, 1, 1), (2027, 1, 1));
    for end in 0..whole.len() {
        assert!(Validity::of(&whole[..end].into()).is_none(), "{end}");
    }
    let mut bytes = whole.to_vec();
    for at in 0..bytes.len().min(200) {
        for value in [0x00, 0x30, 0x7f, 0x80, 0x84, 0xff] {
            let kept = std::mem::replace(&mut bytes[at], value);
            let _ = Validity::of(&bytes.as_slice().into());
            bytes[at] = kept;
        }
    }
}

use std::ffi::OsString;

use super::*;

fn words(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn no_word_takes_the_defaults() {
    let a = parse(&[]).unwrap();
    assert_eq!(a.seconds, 60);
    assert_eq!(a.seed, 0x9e37_79b9_7f4a_7c15);
    assert_eq!(a.hold_seconds, 0);
}

#[test]
fn each_option_takes_an_unsigned_decimal() {
    let a = parse(&words(&[
        "--seconds",
        "600",
        "--seed",
        "18446744073709551615",
        "--hold-seconds",
        "30",
    ]))
    .unwrap();
    assert_eq!(
        a,
        Args {
            seconds: 600,
            seed: u64::MAX,
            hold_seconds: 30
        }
    );
}

#[test]
fn another_word_or_a_bad_value_is_refused() {
    for bad in [
        &["--seconds"][..],
        &["--seconds", "-1"],
        &["--seconds", "+1"],
        &["--seed", "0x10"],
        &["--seed", "18446744073709551616"],
        &["--seconds", ""],
        &["--minutes", "1"],
        &["600"],
    ] {
        assert_eq!(parse(&words(bad)), Err(Refused), "{bad:?}");
    }
}

use agentrun_network_policy::EgressMode;
use serde_json::json;

use super::*;
use crate::class::TokenRate;
use crate::test_support::is_invalid;

const TEMPLATE: &str = "art1-pub-t0a1b2c3-018f2b3c4d5e7f60a1b2c3d4e5f60718";
const CHECKPOINT: &str = "art1-t0a1b2c3-018f2b3c4d5e7f60a1b2c3d4e5f60719";

fn shape() -> GuestNetworkShape {
    GuestNetworkShape::new(EgressMode::Native, 1).unwrap()
}

fn limits() -> SandboxLimits {
    SandboxLimits::new(
        Some(TokenRate::new(Some(1_048_576), None, 30).unwrap()),
        None,
    )
}

fn boot_key() -> WarmKey {
    WarmKey::boot(
        ArtifactId::parse(TEMPLATE).unwrap(),
        Some(StartDigest::from_bytes([0xab; 32])),
        Size::new(2, 2048).unwrap(),
        shape(),
        SandboxClass::BestEffort,
        WarmScope::from_parts(false, [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef]),
    )
}

#[test]
fn a_boot_key_spells_every_part() {
    let key = boot_key();
    assert_eq!(
        key.as_str(),
        format!(
            "boot:{TEMPLATE}:{}:2x2048:native.1:best_effort:l0123456789abcdef",
            "ab".repeat(32)
        )
    );
    let running = key.running_key().unwrap();
    assert_eq!(running.class(), SandboxClass::BestEffort);
    assert_eq!(running.network(), shape());
    assert!(!running.scope().names_network());
    assert!(matches!(
        running.source(),
        WarmSource::Boot { start: Some(_), .. }
    ));
    assert!(!key.is_frozen());
}

#[test]
fn a_boot_with_no_start_spells_none() {
    let key = WarmKey::boot(
        ArtifactId::parse(TEMPLATE).unwrap(),
        None,
        Size::new(1, 512).unwrap(),
        shape(),
        SandboxClass::LatencySensitive,
        WarmScope::of_limits(&SandboxLimits::UNLIMITED),
    );
    assert!(
        key.as_str()
            .contains(":none:1x512:native.1:latency_sensitive:l")
    );
    assert_eq!(WarmKey::parse(key.as_str()).unwrap(), key);
}

#[test]
fn a_restore_key_spells_every_part() {
    let scope = WarmScope::of_network(&limits(), &json!({"egress_mode": "native"})).unwrap();
    let key = WarmKey::restore(
        ArtifactId::parse(CHECKPOINT).unwrap(),
        shape(),
        SandboxClass::LatencySensitive,
        scope,
    );
    assert_eq!(
        key.as_str(),
        format!("restore:{CHECKPOINT}:native.1:latency_sensitive:{scope}")
    );
    assert!(scope.to_string().starts_with('n'));
    assert_eq!(scope.to_string().len(), 17);
    let parsed = WarmKey::parse(key.as_str()).unwrap();
    assert_eq!(parsed.running_key(), key.running_key());
}

#[test]
fn every_key_round_trips_through_its_text() {
    let boot = boot_key();
    for key in [boot.clone(), boot.frozen().unwrap()] {
        let parsed = WarmKey::parse(key.as_str()).unwrap();
        assert_eq!(parsed, key);
        assert_eq!(parsed.form(), key.form());
        assert_eq!(parsed.to_string(), key.to_string());
    }
}

#[test]
fn a_frozen_key_is_the_digest_of_its_running_key() {
    let running = boot_key();
    let frozen = running.frozen().unwrap();
    assert!(frozen.is_frozen());
    assert!(frozen.running_key().is_none());
    assert_eq!(frozen.as_str().len(), "frozen:".len() + 64);
    assert_eq!(running.frozen().unwrap(), frozen);
    assert!(is_invalid(frozen.frozen()));
    let other = WarmKey::boot(
        ArtifactId::parse(TEMPLATE).unwrap(),
        None,
        Size::new(2, 2048).unwrap(),
        shape(),
        SandboxClass::BestEffort,
        WarmScope::from_parts(false, [0; 8]),
    );
    assert_ne!(other.frozen().unwrap(), frozen);
}

#[test]
fn the_longest_key_fits_240_bytes() {
    let key = WarmKey::boot(
        ArtifactId::parse(TEMPLATE).unwrap(),
        Some(StartDigest::from_bytes([0xff; 32])),
        Size::new(u32::MAX, u64::MAX).unwrap(),
        GuestNetworkShape::new(EgressMode::Native, u32::MAX).unwrap(),
        SandboxClass::LatencySensitive,
        WarmScope::from_parts(true, [0xff; 8]),
    );
    assert!(key.as_str().len() <= WARM_KEY_MAX_BYTES);
    assert_eq!(WarmKey::parse(key.as_str()).unwrap(), key);
}

#[test]
fn a_key_is_one_to_240_bytes() {
    assert!(is_invalid(WarmKey::parse("")));
    let long = format!("frozen:{}", "a".repeat(WARM_KEY_MAX_BYTES - 6));
    assert_eq!(long.len(), WARM_KEY_MAX_BYTES + 1);
    assert!(is_invalid(WarmKey::parse(&long)));
}

#[test]
fn every_other_spelling_is_refused() {
    let good = boot_key();
    let text = good.as_str().to_owned();
    let bad = [
        text.replace("boot:", "Boot:"),
        text.replace("boot:", "warm:"),
        text.replace(":2x2048:", ":2X2048:"),
        text.replace(":2x2048:", ":02x2048:"),
        text.replace(":2x2048:", ":0x2048:"),
        text.replace(":2x2048:", ":2x0:"),
        text.replace(":2x2048:", ":2x:"),
        text.replace(":2x2048:", ":2048:"),
        text.replace("native.1", "native.0"),
        text.replace("native.1", "native"),
        text.replace("best_effort", "gold"),
        text.replace(":l0123", ":x0123"),
        text.replace(":l0123", ":L0123"),
        text.replace("456789abcdef", "456789ABCDEF"),
        text.replace("456789abcdef", "456789abcde"),
        text.replace(&"ab".repeat(32), &"AB".repeat(32)),
        text.replace(&"ab".repeat(32), &format!("sha256:{}", "ab".repeat(32))),
        text.replace(&"ab".repeat(32), "None"),
        text.replace(TEMPLATE, "art1-t0a1b2c3"),
        format!("{text}:"),
        text.replace(":best_effort:", ":best_effort::"),
        format!("frozen:{}", "ab".repeat(31)),
        format!("frozen:{}", "AB".repeat(32)),
        format!("frozen:{}:", "ab".repeat(32)),
        format!("restore:{CHECKPOINT}:native.1:best_effort"),
    ];
    for text in bad {
        assert!(is_invalid(WarmKey::parse(&text)), "{text}");
    }
}

#[test]
fn a_scope_depends_on_the_limits_and_the_network() {
    let none = WarmScope::of_limits(&SandboxLimits::UNLIMITED);
    let some = WarmScope::of_limits(&limits());
    assert_ne!(none, some);
    assert_eq!(some, WarmScope::of_limits(&limits()));
    let network_a = WarmScope::of_network(&limits(), &json!({"egress_mode": "native"})).unwrap();
    let network_b = WarmScope::of_network(
        &limits(),
        &json!({"egress_mode": "native", "dns": {"servers": ["1.1.1.1"]}}),
    )
    .unwrap();
    let network_c =
        WarmScope::of_network(&SandboxLimits::UNLIMITED, &json!({"egress_mode": "native"}))
            .unwrap();
    assert_ne!(network_a, network_b);
    assert_ne!(network_a, network_c);
    assert!(network_a.names_network());
    assert!(!some.names_network());
    assert_ne!(some.digest(), network_a.digest());
    // The network's key order does not matter, and a null member is an absent one.
    let reordered = WarmScope::of_network(
        &limits(),
        &json!({"inspection": "packet", "egress_mode": "native", "dns": null}),
    )
    .unwrap();
    let ordered = WarmScope::of_network(
        &limits(),
        &json!({"egress_mode": "native", "inspection": "packet"}),
    )
    .unwrap();
    assert_eq!(reordered, ordered);
    assert!(is_invalid(WarmScope::of_network(&limits(), &Value::Null)));
    assert!(WarmScope::of_network(&limits(), &json!({"x": 1.5})).is_err());
    assert_eq!(WarmScope::parse(&some.to_string()).unwrap(), some);
}

#[test]
fn a_start_digest_is_of_the_canonical_start() {
    let a = StartDigest::of_start(&json!({"argv": ["/bin/app"], "cwd": "/srv"})).unwrap();
    let b = StartDigest::of_start(&json!({"cwd": "/srv", "argv": ["/bin/app"]})).unwrap();
    let c = StartDigest::of_start(&json!({"argv": ["/bin/app2"], "cwd": "/srv"})).unwrap();
    assert_eq!(a, b);
    assert_ne!(a, c);
    assert_eq!(StartDigest::parse(&a.to_string()).unwrap(), a);
    assert_eq!(a.to_string().len(), 64);
    assert!(StartDigest::of_start(&json!({"x": 0.5})).is_err());
    assert!(is_invalid(StartDigest::parse("none")));
}

#[test]
fn serde_goes_through_the_parser() {
    let key = boot_key();
    let text = serde_json::to_string(&key).unwrap();
    assert_eq!(text, format!("\"{key}\""));
    assert_eq!(serde_json::from_str::<WarmKey>(&text).unwrap(), key);
    assert!(serde_json::from_str::<WarmKey>("\"boot:\"").is_err());
}

#[test]
fn keys_hash_and_order_by_text() {
    use std::collections::{BTreeSet, HashSet};
    let a = boot_key();
    let b = a.frozen().unwrap();
    let hashed: HashSet<WarmKey> = [a.clone(), b.clone(), a.clone()].into_iter().collect();
    assert_eq!(hashed.len(), 2);
    let ordered: Vec<WarmKey> = [b.clone(), a.clone()]
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    assert_eq!(ordered, vec![a, b]);
}

#[test]
fn a_profile_id_is_one_short_lowercase_name() {
    for good in ["a", "0", "web-1", "python3.12", "a_b-c.d", &"a".repeat(63)] {
        assert_eq!(WarmProfileId::parse(good).unwrap().as_str(), good);
    }
    for bad in [
        "",
        "-a",
        ".a",
        "_a",
        "A",
        "\u{e9}a",
        "a\u{e9}",
        "a/failure",
        "a?x=1",
        "a%2Fb",
        "a b",
        &"a".repeat(64),
        &"a".repeat(300),
    ] {
        assert!(is_invalid(WarmProfileId::parse(bad)), "{bad:?}");
    }
}

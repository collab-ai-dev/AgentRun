#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_domain::TokenRate;
use serde_json::json;

use super::*;

fn request(value: serde_json::Value) -> public::WarmProfileRequest {
    serde_json::from_value(value).unwrap()
}

fn network(inspection: &str) -> public::NetworkInput {
    serde_json::from_value(json!({
        "egress_mode": "native",
        "adapter_profile_version": 1,
        "inspection": inspection,
        "policy": {"restrictions": []}
    }))
    .unwrap()
}

#[test]
fn a_stock_key_names_its_template_size_class_and_scope() {
    let size = Size::new(2, 1_024).unwrap();
    let class = SandboxClass::LatencySensitive;
    let plain = stock_key("py", size, class, &SandboxLimits::UNLIMITED, None).unwrap();
    assert!(
        plain.starts_with("local:py:2x1024:latency_sensitive:l"),
        "{plain}"
    );
    assert!(plain.len() <= 240);
    let limited = SandboxLimits::new(None, Some(TokenRate::new(Some(1_000), None, 30).unwrap()));
    assert_ne!(
        plain,
        stock_key("py", size, class, &limited, None).unwrap(),
        "the limits are in the key"
    );
    let flows = agentrun_domain::FlowLimits::new(None, Some(64)).unwrap();
    let own = SandboxLimits::UNLIMITED.with_flows(Some(flows));
    assert_ne!(
        plain,
        stock_key("py", size, class, &own, None).unwrap(),
        "and so are those of flows: a stock was built without them"
    );
    let open = stock_key(
        "py",
        size,
        class,
        &SandboxLimits::UNLIMITED,
        Some(&network("packet")),
    )
    .unwrap();
    assert!(
        open.contains(":n"),
        "a profile's network is in the scope: {open}"
    );
    assert_ne!(
        open,
        stock_key(
            "py",
            size,
            class,
            &SandboxLimits::UNLIMITED,
            Some(&network("http_tls_sni"))
        )
        .unwrap()
    );
    assert_eq!(frozen_key(&plain), format!("{plain}:frozen"));
    let longest = stock_key(
        &"x".repeat(128),
        Size::new(u32::MAX, u64::MAX).unwrap(),
        SandboxClass::LatencySensitive,
        &limited,
        Some(&network("packet")),
    )
    .unwrap();
    assert!(frozen_key(&longest).len() <= 240, "{}", longest.len());
}

#[test]
fn a_profile_names_a_bare_template_it_may_boot() {
    assert!(check_profile_id("py-pool.1").is_ok());
    assert!(check_profile_id("").is_err());
    assert!(check_profile_id("a/b").is_err());
    assert!(check_profile_id(&"p".repeat(129)).is_err());
    let boot = source_of(&request(
        json!({"source": {"kind": "boot", "template": "py", "vcpus": 2, "mem_mib": 1024}, "count": 1}),
    ))
    .unwrap();
    assert_eq!(boot.template, "py");
    assert_eq!(boot.size, SizeAsk::new(Some(2), Some(1_024)));
    // One dimension is kept as asked: the stock is sized over the template's.
    let half = source_of(&request(
        json!({"source": {"kind": "boot", "template": "py", "vcpus": 2}, "count": 1}),
    ))
    .unwrap();
    assert_eq!(half.size, SizeAsk::new(Some(2), None));
    for refused in [
        json!({"source": {"kind": "boot", "template": "acme/py"}, "count": 1}),
        json!({"source": {"kind": "boot", "template": "py", "vcpus": 0, "mem_mib": 512}, "count": 1}),
        json!({"source": {"kind": "boot", "template": "py", "vcpus_resize": {"max_vcpus": 4}}, "count": 1}),
        json!({"source": {"kind": "restore", "template": "py"}, "count": 1}),
    ] {
        assert!(source_of(&request(refused.clone())).is_err(), "{refused}");
    }
    let one = request(json!({"source": {"kind": "boot", "template": "py"}, "count": 1}));
    let two = request(json!({"source": {"kind": "boot", "template": "py"}, "count": 5}));
    assert_eq!(
        source_text(&one).unwrap(),
        source_text(&two).unwrap(),
        "the count is not the source"
    );
}

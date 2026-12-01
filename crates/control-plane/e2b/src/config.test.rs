use std::time::Duration;

use super::{FacadeConfig, PathPrefix, SdkDomain, WaitPolicy};

#[test]
fn a_prefix_is_lower_case_segments_outside_the_native_paths() {
    for good in ["/e2b", "/compat/e2b", "/e2b-v1", "/a.b/c_d", "/v2"] {
        assert_eq!(PathPrefix::parse(good).unwrap().as_str(), good);
    }
    for bad in [
        "",
        "/",
        "e2b",
        "/E2B",
        "/e2b/",
        "//e2b",
        "/e2b//x",
        "/v1",
        "/v1/e2b",
        "/internal",
        "/healthz",
        "/readyz/x",
        "/./x",
        "/..",
        "/e2b space",
    ] {
        let error = PathPrefix::parse(bad).unwrap_err();
        assert_eq!(error.answer().status, 400, "{bad}");
    }
    assert_eq!(PathPrefix::parse("/e2b").unwrap().to_string(), "/e2b");
}

#[test]
fn an_sdk_domain_is_a_lower_case_dns_name() {
    for good in ["sdk.example.com", "localhost", "e2b-1.cell.internal"] {
        assert_eq!(SdkDomain::parse(good).unwrap().as_str(), good);
    }
    let long_label = format!("{}.com", "a".repeat(64));
    let long_name = vec!["a".repeat(60); 5].join(".");
    for bad in [
        "",
        "Sdk.example.com",
        "-a.com",
        "a-.com",
        "a..com",
        ".a.com",
        "a.com.",
        "a_b.com",
        long_label.as_str(),
        long_name.as_str(),
    ] {
        assert!(SdkDomain::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_default_wait_is_fifty_seconds_from_fifty_milliseconds_to_one_second() {
    let config = FacadeConfig::new(SdkDomain::parse("sdk.example.com").unwrap());
    assert_eq!(
        config.wait,
        WaitPolicy {
            deadline: Duration::from_secs(50),
            first: Duration::from_millis(50),
            max: Duration::from_secs(1),
        }
    );
}

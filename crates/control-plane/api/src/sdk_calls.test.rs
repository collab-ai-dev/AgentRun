use axum::http::HeaderValue;

use super::*;

fn sdk(agent: &str) -> (SdkLang, SdkRelease) {
    let mut headers = HeaderMap::new();
    headers.insert(header::USER_AGENT, HeaderValue::from_str(agent).unwrap());
    let sdk = Sdk::of(&headers);
    (sdk.lang, sdk.release)
}

#[test]
fn a_user_agent_names_the_sdk_and_the_routes_it_calls() {
    use SdkLang::{Js, Python};
    use SdkRelease::{Before251, From251};
    for (agent, expected) in [
        ("e2b-python-sdk/2.26.0", (Python, Before251)),
        ("e2b-python-sdk/2.50.9", (Python, Before251)),
        ("e2b-python-sdk/2.51.0", (Python, From251)),
        ("e2b-python-sdk/3.0.0 a-framework/1.2", (Python, From251)),
        ("e2b-js-sdk/2.28.0", (Js, Before251)),
        ("e2b-js-sdk/2.60.0-beta.1", (Js, From251)),
        ("e2b-js-sdk/", (Js, SdkRelease::Other)),
        ("e2b-js-sdk/next", (Js, SdkRelease::Other)),
        ("e2b-python-sdk/99999999999.1", (Python, SdkRelease::Other)),
    ] {
        assert_eq!(sdk(agent), expected, "{agent}");
    }
    let other = (SdkLang::Other, SdkRelease::Other);
    for agent in ["", "curl/8.5.0", "e2b-ruby-sdk/2.0.0", "e2b-python-sdk"] {
        assert_eq!(sdk(agent), other, "{agent}");
    }
    let long = format!("e2b-python-sdk/2.26.0 {}", "a".repeat(10 << 10));
    assert_eq!(sdk(&long), other);
    assert_eq!(Sdk::of(&HeaderMap::new()).lang, SdkLang::Other);
}

#[test]
fn a_path_is_shown_without_what_names_a_resource() {
    for (path, shown) in [
        (
            "/sandboxes/ar1-tenant01-00000000000000000000000zz-node0001/snapshots",
            "/sandboxes/{}/snapshots",
        ),
        ("/v2/templates/base%2Fone/tags", "/v2/templates/{}/tags"),
        ("/api-keys", "/api-keys"),
        ("/v2x/v10", "/{}/{}"),
        ("//a//b/", "/a/b"),
        ("/a/b/c/d/e/f/g/h/i", "/a/b/c/d/e/f/g/h/..."),
        ("/", ""),
    ] {
        assert_eq!(pattern(path), shown, "{path}");
    }
    assert_eq!(pattern(&format!("/{}", "a".repeat(25))), "/{}");
}

#[test]
fn the_lines_of_a_minute_are_bounded_and_the_next_one_tells_of_the_rest() {
    let mut lines = Lines {
        began: None,
        written: 0,
        held_back: 0,
    };
    let now = Instant::now();
    for _ in 0..LINES_PER_MINUTE {
        assert_eq!(lines.take(now), Some(0));
    }
    assert_eq!(lines.take(now + MINUTE / 2), None);
    assert_eq!(lines.take(now + MINUTE), Some(1));
}

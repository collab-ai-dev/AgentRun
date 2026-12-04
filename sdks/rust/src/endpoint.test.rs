use super::*;

#[test]
fn an_endpoint_is_a_scheme_a_host_and_a_prefix() {
    let endpoint = Endpoint::parse("http://127.0.0.1:8080").unwrap();
    assert!(!endpoint.is_https());
    assert_eq!(endpoint.authority(), "127.0.0.1:8080");
    assert_eq!(endpoint.to_string(), "http://127.0.0.1:8080");
    let endpoint: Endpoint = "https://api.example.com/agentrun/".parse().unwrap();
    assert!(endpoint.is_https());
    assert_eq!(endpoint.to_string(), "https://api.example.com/agentrun");
    assert_eq!(
        format!("{endpoint:?}"),
        "Endpoint(https://api.example.com/agentrun)"
    );
    let endpoint = Endpoint::parse("  http://[::1]:9000/  ").unwrap();
    assert_eq!(endpoint.authority(), "[::1]:9000");
}

#[test]
fn an_endpoint_refuses_what_is_not_a_base_url() {
    for text in [
        "",
        "127.0.0.1:8080",
        "ftp://host",
        "http://user:secret@host",
        "http://host/?x=1",
        "/v1/sandboxes",
        "http://",
    ] {
        let error = Endpoint::parse(text).unwrap_err();
        assert!(
            matches!(error, Error::InvalidEndpoint { .. }),
            "{text:?}: {error:?}"
        );
    }
}

#[test]
fn a_uri_joins_the_prefix_the_path_and_the_query() {
    let endpoint = Endpoint::parse("https://api.example.com/base").unwrap();
    let uri = endpoint.uri("/v1/sandboxes", "limit=5").unwrap();
    assert_eq!(
        uri.to_string(),
        "https://api.example.com/base/v1/sandboxes?limit=5"
    );
    let uri = endpoint.uri("/v1/templates", "").unwrap();
    assert_eq!(uri.to_string(), "https://api.example.com/base/v1/templates");
}

#[test]
fn encode_leaves_only_unreserved_bytes() {
    assert_eq!(encode("abc-._~XYZ019"), "abc-._~XYZ019");
    assert_eq!(encode("a b/c?d#e%f"), "a%20b%2Fc%3Fd%23e%25f");
    assert_eq!(encode("k=v&x"), "k%3Dv%26x");
    assert_eq!(encode("é"), "%C3%A9");
    assert_eq!(encode(".."), "..");
}

#[test]
fn a_segment_is_nonempty_and_cannot_escape_its_place() {
    assert_eq!(segment("ID", "a/../b").unwrap(), "a%2F..%2Fb");
    let error = segment("toolkit ID", "").unwrap_err();
    assert_eq!(error.to_string(), "invalid toolkit ID: it is empty");
}

#[test]
fn a_query_encodes_each_value_and_skips_absent_ones() {
    let mut query = Query::default();
    assert_eq!(query.as_str(), "");
    query.push("label", "team=a b");
    query.push_opt("cursor", None::<&str>);
    query.push_opt("limit", Some(10));
    query.push("state", "running");
    assert_eq!(query.as_str(), "label=team%3Da%20b&limit=10&state=running");
}

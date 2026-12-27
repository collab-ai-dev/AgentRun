use super::*;

#[test]
fn a_plain_answer_is_its_body() {
    let (status, body) =
        decode_answer(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello").unwrap();
    assert_eq!(status, 200);
    assert_eq!(body, b"hello");
}

#[test]
fn a_chunked_answer_is_decoded() {
    let answer = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nwiki\r\n5;x=y\r\npedia\r\n0\r\n\r\n";
    let (status, body) = decode_answer(answer).unwrap();
    assert_eq!(status, 200);
    assert_eq!(body, b"wikipedia");
}

#[test]
fn a_cut_answer_is_refused() {
    assert!(decode_answer(b"HTTP/1.1 200 OK\r\n").is_err());
    assert!(
        decode_answer(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nshort").is_err()
    );
}

#[test]
fn the_metrics_route_is_read_over_http_only() {
    assert_eq!(
        http_address("http://127.0.0.1:2670").unwrap(),
        "127.0.0.1:2670".parse().unwrap()
    );
    assert!(http_address("https://127.0.0.1:2670").is_err());
}

#[test]
fn every_create_names_the_native_network_unless_turned_off() {
    let source =
        serde_json::json!({"kind": "boot", "template": "acceptance", "vcpus": 2, "mem_mib": 2048});
    let request = create_request(source.clone(), "never", true, Default::default()).unwrap();
    assert_eq!(request_json(&request)["network"]["egress_mode"], "native");
    let request = create_request(source, "never", false, Default::default()).unwrap();
    assert!(
        request_json(&request)
            .get("network")
            .is_none_or(Value::is_null)
    );
}

#[test]
fn a_refusal_is_an_answer_that_says_the_create_is_not_served() {
    for refused in [400, 403, 404, 409, 422, 429, 503] {
        assert!(refuses(Some(refused)), "{refused}");
    }
    for broken in [Some(500), Some(502), Some(504), None] {
        assert!(!refuses(broken), "{broken:?}");
    }
}

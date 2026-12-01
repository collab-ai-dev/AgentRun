use super::*;

#[test]
fn a_request_is_written_as_ch_remote_writes_it() {
    let bytes = encode_request(Method::Put, "vm.pause", None);
    assert_eq!(
        bytes,
        b"PUT /api/v1/vm.pause HTTP/1.1\r\nHost: localhost\r\nAccept: */*\r\n\r\n"
    );
    let bytes = encode_request(Method::Put, "vm.create", Some(b"{}"));
    assert_eq!(
        String::from_utf8(bytes).unwrap(),
        "PUT /api/v1/vm.create HTTP/1.1\r\nHost: localhost\r\nAccept: */*\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}"
    );
    assert!(encode_request(Method::Get, "vm.info", None).starts_with(b"GET /api/v1/vm.info "));
}

#[test]
fn endpoint_names_are_checked() {
    assert!(valid_endpoint("vm.local-cow-update"));
    assert!(valid_endpoint("vmm.threads-ahead"));
    assert!(!valid_endpoint(""));
    assert!(!valid_endpoint("../vm.info"));
    assert!(!valid_endpoint("vm/info"));
    assert!(!valid_endpoint("VM.INFO"));
    assert!(!valid_endpoint(".vm"));
}

#[test]
fn an_answer_is_parsed_as_its_bytes_arrive() {
    let whole = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}";
    for cut in 0..whole.len() {
        assert_eq!(
            parse_response(&whole[..cut], false),
            Parse::Incomplete,
            "{cut}"
        );
    }
    let Parse::Complete { response, consumed } = parse_response(whole, false) else {
        panic!("complete");
    };
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"{}");
    assert_eq!(consumed, whole.len());
    assert!(response.success());
}

#[test]
fn a_204_has_no_body_and_a_missing_length_reads_to_the_close() {
    let Parse::Complete { response, .. } =
        parse_response(b"HTTP/1.1 204 No Content\r\nServer: x\r\n\r\n", false)
    else {
        panic!("complete");
    };
    assert_eq!(response.status, 204);
    assert!(response.body.is_empty());
    let open = b"HTTP/1.1 500 Internal Server Error\r\n\r\nboom";
    assert_eq!(parse_response(open, false), Parse::Incomplete);
    let Parse::Complete { response, .. } = parse_response(open, true) else {
        panic!("complete");
    };
    assert_eq!(response.body_text(), "boom");
    assert!(!response.success());
}

#[test]
fn malformed_answers_are_refused() {
    let cases: [&[u8]; 6] = [
        b"SSH-2.0 x\r\n\r\n",
        b"HTTP/1.1 2000 OK\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: x\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nbroken header\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n",
    ];
    for case in cases {
        assert!(
            matches!(parse_response(case, false), Parse::Malformed(_)),
            "{case:?}"
        );
    }
    assert!(matches!(
        parse_response(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nab", true),
        Parse::Malformed(_)
    ));
    assert!(matches!(parse_response(b"", true), Parse::Malformed(_)));
    assert!(matches!(
        parse_response(
            b"HTTP/1.1 200 OK\r\nContent-Length: 999999999\r\n\r\n",
            false
        ),
        Parse::Malformed(_)
    ));
}

use super::*;

#[test]
fn tls_is_a_handshake_record_of_major_3_and_minor_at_most_4() {
    assert_eq!(recognize(&[22, 3, 1, 0, 200], false), Recognition::Tls);
    assert_eq!(recognize(&[22, 3, 4], false), Recognition::Tls);
    assert_eq!(recognize(&[22, 3, 5], false), Recognition::Opaque);
    assert_eq!(recognize(&[22, 2, 0], false), Recognition::Opaque);
    assert_eq!(recognize(&[22, 3], false), Recognition::NeedMore);
    assert_eq!(recognize(&[22, 3], true), Recognition::Opaque);
}

#[test]
fn http_is_a_method_token_a_space_and_a_target() {
    for prefix in [
        &b"GET / HTTP/1.1\r\n"[..],
        b"OPTIONS * HTTP/1.1",
        b"POST http://example.com/ HTTP/1.1",
        b"PUT https://x/ HTTP/1.1",
        b"CONNECT example.com:443 HTTP/1.1",
        b"M-SEARCH / HTTP/1.1",
    ] {
        assert_eq!(recognize(prefix, false), Recognition::Http, "{prefix:?}");
    }
    assert_eq!(recognize(b"GET", false), Recognition::NeedMore);
    assert_eq!(recognize(b"GET ", false), Recognition::NeedMore);
    assert_eq!(recognize(b"GET htt", false), Recognition::NeedMore);
    assert_eq!(recognize(b"GET ftp://x", false), Recognition::Opaque);
    assert_eq!(recognize(b"GET", true), Recognition::Opaque);
}

#[test]
fn ssh_and_anything_else_are_opaque() {
    assert_eq!(recognize(b"SSH-2.0-OpenSSH", false), Recognition::Opaque);
    assert_eq!(recognize(b"SSH", false), Recognition::NeedMore);
    assert_eq!(recognize(&[0, 1, 2], false), Recognition::Opaque);
    assert_eq!(recognize(b"", false), Recognition::NeedMore);
    assert_eq!(recognize(b"", true), Recognition::Opaque);
    assert_eq!(
        recognize(&[b'A'; 64], false),
        Recognition::Opaque,
        "the bound decides"
    );
}

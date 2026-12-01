use http::{HeaderMap, HeaderValue};

use super::*;

#[test]
fn hop_by_hop_headers_and_the_ones_connection_names_are_removed() {
    let mut headers = HeaderMap::new();
    headers.insert(
        "connection",
        HeaderValue::from_static("keep-alive, X-Private"),
    );
    headers.insert("keep-alive", HeaderValue::from_static("timeout=5"));
    headers.insert("x-private", HeaderValue::from_static("1"));
    headers.insert("transfer-encoding", HeaderValue::from_static("chunked"));
    headers.insert("te", HeaderValue::from_static("trailers"));
    headers.insert("upgrade", HeaderValue::from_static("websocket"));
    headers.insert("content-type", HeaderValue::from_static("text/plain"));
    strip_hop_by_hop(&mut headers);
    assert_eq!(headers.len(), 1);
    assert!(headers.contains_key("content-type"));
}

#[test]
fn the_clock_reads_unix_seconds() {
    assert!(unix_now() > 1_700_000_000);
}

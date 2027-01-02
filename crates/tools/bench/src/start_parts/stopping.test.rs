use super::*;

#[test]
fn a_request_names_the_bytes_it_asks_for() {
    let head = |range: &str| format!("GET /a HTTP/1.1\r\nhost: b\r\n{range}\r\n\r\n");
    let asked = |range: &str| range_of(head(range).as_bytes());
    assert_eq!(asked("Range: bytes=4096-8191"), Some((4096, 8191)));
    assert_eq!(asked("range:bytes=0-0"), Some((0, 0)));
    for refused in [
        "x: y",
        "range: bytes=8-4",
        "range: bytes=-4",
        "range: lines=1-2",
    ] {
        assert_eq!(asked(refused), None, "{refused}");
    }
}

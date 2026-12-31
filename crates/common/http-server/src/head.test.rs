use http::HeaderValue;

use super::*;

fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in pairs {
        headers.append(*name, HeaderValue::from_str(value).unwrap());
    }
    headers
}

#[test]
fn a_body_has_one_end_that_every_server_finds() {
    let good: [&[(&str, &str)]; 4] = [
        &[],
        &[("content-length", "0")],
        &[("content-length", "18446744073709551615")],
        &[("transfer-encoding", " Chunked ")],
    ];
    for pairs in good {
        let checked = check_framing(Version::HTTP_11, &headers(pairs));
        assert_eq!(checked, Ok(()), "{pairs:?}");
    }
    let bad: [&[(&str, &str)]; 7] = [
        &[("content-length", "5"), ("content-length", "5")],
        &[("content-length", "")],
        &[("content-length", "+5")],
        &[("content-length", "5, 5")],
        &[("content-length", "5"), ("transfer-encoding", "chunked")],
        &[("transfer-encoding", "gzip, chunked")],
        &[
            ("transfer-encoding", "chunked"),
            ("transfer-encoding", "chunked"),
        ],
    ];
    for pairs in bad {
        let checked = check_framing(Version::HTTP_11, &headers(pairs));
        assert!(checked.is_err(), "{pairs:?}");
    }
    let chunked = headers(&[("transfer-encoding", "chunked")]);
    assert!(check_framing(Version::HTTP_10, &chunked).is_err());
}

#[test]
fn a_path_names_no_dot_segment_however_it_is_spelled() {
    for path in ["/", "/a/b", "/a..b/.c/d.", "/...", "/a%2Fb", "//"] {
        assert_eq!(check_segments(path), Ok(()), "{path}");
    }
    for path in ["/.", "/a/..", "/a/../b", "/%2e/b", "/a/%2E%2e", "/.%2e/b"] {
        assert!(check_segments(path).is_err(), "{path}");
    }
}

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::*;
use crate::credentials::{Credentials, CredentialsProvider};
use crate::origin::{CredentialsConfig, S3Config};

fn config(endpoint: &str, addressing: Addressing, prefix: &str) -> S3Config {
    S3Config {
        id: "cell".to_owned(),
        endpoint: endpoint.to_owned(),
        region: "us-east-1".to_owned(),
        bucket: "bkt".to_owned(),
        prefix: prefix.to_owned(),
        addressing,
        credentials: CredentialsConfig::Environment {},
        conditional_create: None,
        part_bytes: 0,
        max_concurrent_parts: 0,
        request_timeout_secs: 0,
    }
}

fn origin(endpoint: &str, addressing: Addressing, prefix: &str) -> S3Origin {
    let client = OriginClient::plain(Default::default()).unwrap();
    let provider = CredentialsProvider::fixed(Credentials::new("AK", "SK", None, None));
    S3Origin::with_credentials(&config(endpoint, addressing, prefix), client, provider).unwrap()
}

#[tokio::test]
async fn path_addressing_puts_the_bucket_in_the_path_and_encodes_the_colon() {
    let o = origin("https://s3.example.com/base/", Addressing::Path, "p/");
    let uri = o.object_uri("objects/sha256:ab.cd", "").unwrap();
    assert_eq!(
        uri.to_string(),
        "https://s3.example.com/base/bkt/p/objects/sha256%3Aab.cd"
    );
    let listing = o.bucket_uri("list-type=2").unwrap();
    assert_eq!(
        listing.to_string(),
        "https://s3.example.com/base/bkt?list-type=2"
    );
}

#[tokio::test]
async fn virtual_host_addressing_puts_the_bucket_in_the_host() {
    let o = origin("http://store:9000", Addressing::VirtualHost, "");
    let uri = o.object_uri("roots/sha256:00.11", "uploadId=x").unwrap();
    assert_eq!(
        uri.to_string(),
        "http://bkt.store:9000/roots/sha256%3A00.11?uploadId=x"
    );
    assert_eq!(
        o.bucket_uri("").unwrap().to_string(),
        "http://bkt.store:9000/"
    );
}

#[tokio::test]
async fn an_endpoint_must_be_http_or_https_without_a_query() {
    let client = OriginClient::plain(Default::default()).unwrap();
    for bad in [
        "ftp://x",
        "s3.example.com",
        "https://x/?a=b",
        "not a uri",
        "https://user@x",
        "https://user:word@x/base",
    ] {
        let provider = CredentialsProvider::fixed(Credentials::new("AK", "SK", None, None));
        let refused = S3Origin::with_credentials(
            &config(bad, Addressing::Path, ""),
            client.clone(),
            provider,
        );
        let said = refused.map(|_| ()).unwrap_err().to_string();
        assert!(!said.contains("word"), "{bad}: {said}");
    }
}

#[test]
fn the_authorizer_signs_the_origin_headers_and_never_the_range() {
    let credentials = Arc::new(Credentials::new("AK", "SK", Some("TOKEN".to_owned()), None));
    let auth = SigV4Authorizer::new(credentials, "eu-west-1", true);
    let request = http::Request::builder()
        .method("GET")
        .uri("https://s3.example.com/bkt/objects/sha256%3Aab.cd")
        .header("host", "s3.example.com")
        .header("range", "bytes=0-9")
        .body(())
        .unwrap();
    let (mut parts, ()) = request.into_parts();
    auth.authorize(&mut parts, &Bytes::new()).unwrap();
    let authorization = parts.headers["authorization"].to_str().unwrap();
    assert!(
        authorization.starts_with("AWS4-HMAC-SHA256 Credential=AK/"),
        "{authorization}"
    );
    assert!(authorization.contains("/eu-west-1/s3/aws4_request"));
    assert!(
        authorization
            .contains("SignedHeaders=host;x-amz-content-sha256;x-amz-date;x-amz-security-token,")
    );
    assert_eq!(parts.headers["x-amz-content-sha256"], "UNSIGNED-PAYLOAD");
    assert_eq!(parts.headers["x-amz-security-token"], "TOKEN");
    assert!(parts.headers["authorization"].is_sensitive());
}

#[test]
fn over_plain_http_the_payload_is_hashed() {
    let auth = SigV4Authorizer::new(
        Arc::new(Credentials::new("AK", "SK", None, None)),
        "us-east-1",
        false,
    );
    let (mut parts, ()) = http::Request::builder()
        .method("PUT")
        .uri("http://store/bkt/k")
        .header("host", "store")
        .body(())
        .unwrap()
        .into_parts();
    auth.authorize(&mut parts, &Bytes::from_static(b"Welcome to Amazon S3."))
        .unwrap();
    assert_eq!(
        parts.headers["x-amz-content-sha256"],
        "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072"
    );
    assert!(!parts.headers.contains_key("x-amz-security-token"));
    let (mut empty, ()) = http::Request::new(()).into_parts();
    auth.authorize(&mut empty, &Bytes::new()).unwrap();
    assert_eq!(empty.headers["x-amz-content-sha256"], EMPTY_PAYLOAD_SHA256);
}

#[test]
fn http_dates_parse() {
    let at = parse_http_date("Wed, 21 Oct 2015 07:28:00 GMT").unwrap();
    assert_eq!(
        at.duration_since(SystemTime::UNIX_EPOCH).unwrap(),
        Duration::from_secs(1_445_412_480)
    );
    assert!(parse_http_date("yesterday").is_none());
}

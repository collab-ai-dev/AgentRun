//! The examples AWS publishes for Signature Version 4: the S3 header-signing examples (bucket
//! `examplebucket`, 2013-05-24) and the general signing-key and test-suite examples.

use std::time::{Duration, SystemTime};

use super::*;

const S3_ACCESS_KEY: &str = "AKIAIOSFODNN7EXAMPLE";
const S3_SECRET: &str = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
const S3_HOST: &str = "examplebucket.s3.amazonaws.com";
const S3_DATE: &str = "20130524T000000Z";

fn s3_credentials() -> Credentials {
    Credentials::new(S3_ACCESS_KEY, S3_SECRET, None, None)
}

fn s3_scope() -> Scope<'static> {
    Scope {
        region: "us-east-1",
        service: "s3",
    }
}

#[test]
fn s3_get_object_with_a_range() {
    let headers = [
        ("Host", S3_HOST),
        ("Range", "bytes=0-9"),
        ("x-amz-content-sha256", EMPTY_PAYLOAD_SHA256),
        ("x-amz-date", S3_DATE),
    ];
    let input = SigningInput {
        method: "GET",
        path: "/test.txt",
        query: "",
        headers: &headers,
        payload_hash: EMPTY_PAYLOAD_SHA256,
    };
    let canonical = canonical_request(&input);
    assert_eq!(
        canonical,
        "GET\n/test.txt\n\nhost:examplebucket.s3.amazonaws.com\nrange:bytes=0-9\n\
         x-amz-content-sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\n\
         x-amz-date:20130524T000000Z\n\nhost;range;x-amz-content-sha256;x-amz-date\n\
         e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    let date = AmzDate::parse(S3_DATE).unwrap();
    assert_eq!(
        string_to_sign(&date, s3_scope(), &canonical),
        "AWS4-HMAC-SHA256\n20130524T000000Z\n20130524/us-east-1/s3/aws4_request\n\
         7344ae5b7ee6c3e7e6b0fe0640412a37625d1fbfff95c48bbb2dc43964946972"
    );
    let signature = sign(&input, &s3_credentials(), &date, s3_scope());
    assert_eq!(
        signature.signature,
        "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
    );
    assert_eq!(
        signature.authorization,
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
         SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
         Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
    );
}

#[test]
fn s3_put_object_encodes_the_path_once() {
    let payload = "44ce7dd67c959e0d3524ffac1771dfbba87d2b6b4b4e99e42034a8b803f8b072";
    assert_eq!(
        hex::encode(Sha256::digest(b"Welcome to Amazon S3.")),
        payload
    );
    let headers = [
        ("Date", "Fri, 24 May 2013 00:00:00 GMT"),
        ("Host", S3_HOST),
        ("x-amz-date", S3_DATE),
        ("x-amz-storage-class", "REDUCED_REDUNDANCY"),
        ("x-amz-content-sha256", payload),
    ];
    let input = SigningInput {
        method: "PUT",
        path: "/test$file.text",
        query: "",
        headers: &headers,
        payload_hash: payload,
    };
    assert!(canonical_request(&input).starts_with("PUT\n/test%24file.text\n\n"));
    let date = AmzDate::parse(S3_DATE).unwrap();
    let signature = sign(&input, &s3_credentials(), &date, s3_scope());
    assert_eq!(
        signature.signature,
        "98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd"
    );
    assert_eq!(
        signature.signed_headers,
        "date;host;x-amz-content-sha256;x-amz-date;x-amz-storage-class"
    );
    // A path already encoded signs the same: it is decoded, then encoded once.
    let encoded = SigningInput {
        path: "/test%24file.text",
        ..input
    };
    assert_eq!(
        sign(&encoded, &s3_credentials(), &date, s3_scope()).signature,
        signature.signature
    );
}

#[test]
fn s3_get_bucket_lifecycle_signs_a_valueless_query() {
    let headers = [
        ("Host", S3_HOST),
        ("x-amz-date", S3_DATE),
        ("x-amz-content-sha256", EMPTY_PAYLOAD_SHA256),
    ];
    let input = SigningInput {
        method: "GET",
        path: "/",
        query: "lifecycle",
        headers: &headers,
        payload_hash: EMPTY_PAYLOAD_SHA256,
    };
    assert!(canonical_request(&input).starts_with("GET\n/\nlifecycle=\n"));
    let date = AmzDate::parse(S3_DATE).unwrap();
    assert_eq!(
        sign(&input, &s3_credentials(), &date, s3_scope()).signature,
        "fea454ca298b7da1c68078a5d1bdbfbbe0d65c699e0f91ac7a200a0136783543"
    );
}

#[test]
fn s3_list_objects_sorts_the_query() {
    let headers = [
        ("Host", S3_HOST),
        ("x-amz-date", S3_DATE),
        ("x-amz-content-sha256", EMPTY_PAYLOAD_SHA256),
    ];
    let input = SigningInput {
        method: "GET",
        path: "/",
        query: "prefix=J&max-keys=2",
        headers: &headers,
        payload_hash: EMPTY_PAYLOAD_SHA256,
    };
    assert!(canonical_request(&input).starts_with("GET\n/\nmax-keys=2&prefix=J\n"));
    let date = AmzDate::parse(S3_DATE).unwrap();
    assert_eq!(
        sign(&input, &s3_credentials(), &date, s3_scope()).signature,
        "34b48302e7b5fa45bde8084f4b7868a86f0a534bc59db6670ed5711ef69dc6f7"
    );
}

#[test]
fn the_general_signing_key_example() {
    let key = signing_key(
        "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
        "20120215",
        Scope {
            region: "us-east-1",
            service: "iam",
        },
    );
    assert_eq!(
        hex::encode(key),
        "f4780e2d9f65fa895f9c67b32ce1baf0b0d8a43505a000a1a9e090d414db404d"
    );
}

#[test]
fn the_test_suite_get_vanilla_examples() {
    let credentials = Credentials::new(
        "AKIDEXAMPLE",
        "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
        None,
        None,
    );
    let scope = Scope {
        region: "us-east-1",
        service: "service",
    };
    let date = AmzDate::parse("20150830T123600Z").unwrap();
    let headers = [
        ("Host", "example.amazonaws.com"),
        ("X-Amz-Date", "20150830T123600Z"),
    ];
    let vanilla = SigningInput {
        method: "GET",
        path: "/",
        query: "",
        headers: &headers,
        payload_hash: EMPTY_PAYLOAD_SHA256,
    };
    assert_eq!(
        sign(&vanilla, &credentials, &date, scope).signature,
        "5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
    );
    let query_order = SigningInput {
        query: "Param2=value2&Param1=value1",
        ..vanilla
    };
    assert_eq!(
        sign(&query_order, &credentials, &date, scope).signature,
        "b97d918cfa904a5beff61c982a1b6f458b799221646efd99d3219ec94cdf2500"
    );
}

#[test]
fn canonical_headers_trim_collapse_and_merge() {
    let headers = [
        ("My-Header1", "  a   b   c  "),
        ("my-header2", "\"a   b   c\""),
        ("My-Header1", "d"),
    ];
    let (block, signed) = canonical_headers(&headers);
    assert_eq!(block, "my-header1:a b c,d\nmy-header2:\"a b c\"\n");
    assert_eq!(signed, "my-header1;my-header2");
}

#[test]
fn paths_and_queries_encode_once() {
    assert_eq!(canonical_path(""), "/");
    assert_eq!(
        canonical_path("/b/objects/sha256:ab.cd"),
        "/b/objects/sha256%3Aab.cd"
    );
    assert_eq!(
        canonical_path("/b/objects/sha256%3Aab.cd"),
        "/b/objects/sha256%3Aab.cd"
    );
    assert_eq!(canonical_path("/a b/~x"), "/a%20b/~x");
    assert_eq!(
        canonical_query("uploadId=a%2Fb&partNumber=2"),
        "partNumber=2&uploadId=a%2Fb"
    );
    assert_eq!(
        canonical_query("prefix=objects/&a=1&a=0"),
        "a=0&a=1&prefix=objects%2F"
    );
    assert_eq!(canonical_query(""), "");
    assert_eq!(uri_encode("sha256:x/y", false), "sha256%3Ax/y");
    assert_eq!(uri_encode("sha256:x/y", true), "sha256%3Ax%2Fy");
}

#[test]
fn signing_times_are_utc_stamps() {
    let date = AmzDate::of(SystemTime::UNIX_EPOCH + Duration::from_secs(1_369_353_600));
    assert_eq!(date.stamp(), "20130524T000000Z");
    assert_eq!(date.date(), "20130524");
    let leap = AmzDate::of(SystemTime::UNIX_EPOCH + Duration::from_secs(951_782_400 + 3_723));
    assert_eq!(leap.stamp(), "20000229T010203Z");
    assert_eq!(
        AmzDate::of(SystemTime::UNIX_EPOCH).stamp(),
        "19700101T000000Z"
    );
    for bad in ["20130524T000000", "2013-05-24T000000Z", "20130524X000000Z"] {
        assert!(AmzDate::parse(bad).is_none(), "{bad}");
    }
}

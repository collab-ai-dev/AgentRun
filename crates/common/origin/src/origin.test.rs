use super::*;

fn s3(json: &str) -> serde_json::Result<OriginConfig> {
    serde_json::from_str(json)
}

const S3: &str = r#"{"kind":"s3","id":"cell-a","endpoint":"https://s3.example.com","region":"us-east-1","bucket":"b","credentials":{"kind":"environment"}}"#;

#[test]
fn an_s3_configuration_takes_its_defaults() {
    let config = s3(S3).unwrap();
    config.validate().unwrap();
    let OriginConfig::S3(s3) = &config else {
        panic!("not s3");
    };
    assert_eq!(s3.addressing, Addressing::Path);
    assert_eq!(s3.prefix, "");
    assert_eq!(s3.effective_part_bytes().unwrap(), 16 << 20);
    assert_eq!(s3.effective_concurrent_parts(), 4);
    assert_eq!(s3.effective_request_timeout(), Duration::from_secs(60));
    assert_eq!(s3.credentials.source(), CredentialSource::Environment);
    assert_eq!(config.id(), "cell-a");
}

#[test]
fn an_unknown_field_refuses_the_configuration() {
    let with_extra = S3.replace(r#""bucket":"b""#, r#""bucket":"b","colour":"red""#);
    assert!(s3(&with_extra).is_err());
    let bad_credentials = S3.replace(
        r#"{"kind":"environment"}"#,
        r#"{"kind":"environment","path":"/x"}"#,
    );
    assert!(s3(&bad_credentials).is_err());
    assert!(s3(r#"{"kind":"gcs","id":"x"}"#).is_err());
    assert!(s3(r#"{"kind":"filesystem","id":"x","root":"/r","extra":1}"#).is_err());
}

#[test]
fn every_rule_of_the_configuration_is_checked() {
    for (from, to) in [
        (r#""bucket":"b""#, r#""bucket":"b","prefix":"p""#),
        (r#""bucket":"b""#, r#""bucket":"b","prefix":"/p/""#),
        (r#""bucket":"b""#, r#""bucket":"b","part_bytes":1048576"#),
        (r#""bucket":"b""#, r#""bucket":"a/b""#),
        (r#""bucket":"b""#, r#""bucket":"..""#),
        (r#""bucket":"b""#, r#""bucket":"b?x""#),
        (r#""region":"us-east-1""#, r#""region":"""#),
        (r#""id":"cell-a""#, r#""id":"Cell_A""#),
    ] {
        let config = s3(&S3.replace(from, to)).unwrap();
        assert!(config.validate().is_err(), "{to}");
    }
    let config = s3(&S3.replace(
        r#""bucket":"b""#,
        r#""bucket":"bkt","prefix":"p/","addressing":"virtual_host","part_bytes":5242880,"conditional_create":{"header":"if-none-match","value":"*","on_multipart":true}"#,
    ))
    .unwrap();
    config.validate().unwrap();
    let OriginConfig::S3(s3) = config else {
        panic!("not s3");
    };
    assert_eq!(s3.addressing, Addressing::VirtualHost);
    assert_eq!(s3.effective_part_bytes().unwrap(), 5 << 20);
    assert!(s3.conditional_create.unwrap().on_multipart);
}

/// A bucket in the host is a part of the address: a name that ends the host would send the
/// request, and its signature, elsewhere.
#[test]
fn a_bucket_never_changes_where_a_request_goes() {
    let of = |bucket: &str, addressing: &str| {
        let fields = format!(r#""bucket":{bucket:?},"addressing":"{addressing}""#);
        s3(&S3.replace(r#""bucket":"b""#, &fields))
            .unwrap()
            .validate()
    };
    for good in ["bkt", "team-data-01", "0ab"] {
        of(good, "virtual_host").unwrap();
        of(good, "path").unwrap();
    }
    // Names of older stores, in the path alone.
    for old in ["Team_Data", "a", "my.dotted.bucket", "10.0.0.5"] {
        assert!(of(old, "virtual_host").is_err(), "{old}");
        of(old, "path").unwrap();
    }
    let long = "a".repeat(256);
    for bad in [
        "",
        "a?",
        "a#",
        "a@b",
        "10.0.0.5:80?",
        "169.254.169.254/",
        "..",
        ".",
        "a b",
        "a%2f",
        &long,
    ] {
        assert!(of(bad, "virtual_host").is_err(), "{bad}");
        assert!(of(bad, "path").is_err(), "{bad}");
    }
    assert!(is_bucket_name("my.dotted.bucket"));
    for bad in ["ab", "-ab", "ab-", "a..b", "10.0.0.5", "Abc", "a_b"] {
        assert!(!is_bucket_name(bad), "{bad}");
    }
    assert!(!is_bucket_name(&"a".repeat(64)));
}

#[test]
fn credentials_of_every_kind_parse() {
    let cases = [
        (
            r#"{"kind":"static","access_key_id":"a","secret_access_key":"b"}"#,
            CredentialSource::Static {
                access_key_id: "a".to_owned(),
                secret_access_key: "b".to_owned(),
            },
        ),
        (
            r#"{"kind":"file","path":"/etc/c.json"}"#,
            CredentialSource::File {
                path: "/etc/c.json".into(),
            },
        ),
        (
            r#"{"kind":"process","command":["/bin/creds","--json"]}"#,
            CredentialSource::Process {
                command: vec!["/bin/creds".to_owned(), "--json".to_owned()],
            },
        ),
    ];
    for (json, source) in cases {
        let parsed: CredentialsConfig = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.source(), source);
    }
}

#[test]
fn a_filesystem_configuration_names_its_root() {
    let config = s3(r#"{"kind":"filesystem","id":"drill","root":"/var/origin"}"#).unwrap();
    config.validate().unwrap();
    let empty = s3(r#"{"kind":"filesystem","id":"drill","root":""}"#).unwrap();
    assert!(empty.validate().is_err());
}

use super::*;

#[test]
fn a_credential_names_its_key_in_either_spelling() {
    let key = parse_credential(&Secret::new(
        "# the drill's key\naws_access_key_id = AKID\nsecret_access_key: s3cr3t/+x\n",
    ))
    .unwrap();
    assert_eq!(key.access_key_id(), "AKID");
    assert_eq!(key.secret_access_key(), "s3cr3t/+x");
    let shown = format!("{key:?}");
    assert!(!shown.contains("s3cr3t"), "{shown}");
}

#[test]
fn a_credential_without_both_halves_is_refused_without_echoing_it() {
    for text in [
        "access_key_id=AKID\n",
        "secret_access_key=xyz\n",
        "just-a-token-value\n",
    ] {
        let error = parse_credential(&Secret::new(text))
            .unwrap_err()
            .to_string();
        assert!(!error.contains("AKID") && !error.contains("xyz") && !error.contains("token"));
    }
}

#[test]
fn a_credential_that_ends_carries_its_token_and_a_misspelled_name_is_refused_by_its_line() {
    let text = "access_key_id=a\nsecret_access_key=b\nsession_token=TOKEN\n\
                expiration=2027-01-01T00:00:00Z\n";
    let key = parse_credential(&Secret::new(text)).unwrap();
    assert_eq!(key.session_token(), Some("TOKEN"));
    let at = Duration::from_secs(1_798_761_600);
    assert_eq!(key.expiration(), Some(std::time::UNIX_EPOCH + at));
    for (bad, said) in [
        ("access_key_id=a\nsecret=b\n", "line 2"),
        ("# a comment\n\nplain-value\n", "line 3"),
        (
            "access_key_id=a\nsecret_access_key=b\nexpiration=soon\n",
            "expiration",
        ),
    ] {
        let error = parse_credential(&Secret::new(bad)).unwrap_err().to_string();
        assert!(error.contains(said), "{error}");
        assert!(!error.contains("plain-value") && !error.contains("soon"));
    }
}

#[test]
fn a_volume_is_a_buckets_name() {
    let credential = Secret::new("access_key_id=a\nsecret_access_key=b\n");
    let open = |bucket: &str, product: Option<&str>| {
        let spec = StoreSpec {
            endpoint: "https://s3.example.com".into(),
            region: None,
            product: product.map(str::to_owned),
            bucket: bucket.into(),
            prefix: String::new(),
        };
        Store::open(&spec, Some(&credential))
    };
    for good in ["team-data", "my.dotted.bucket"] {
        for product in [None, Some("aws")] {
            open(good, product).unwrap();
        }
    }
    for bad in [
        "a?",
        "169.254.169.254:80?",
        "10.0.0.5",
        "Upper",
        "a..b",
        "",
        "ab",
    ] {
        for product in [None, Some("aws")] {
            let error = open(bad, product).unwrap_err();
            assert_eq!(error.fault(), crate::protocol::Fault::Request, "{bad}");
        }
    }
}

#[test]
fn a_store_needs_a_credential_and_a_good_prefix() {
    let spec = |prefix: &str| StoreSpec {
        endpoint: "http://127.0.0.1:1".into(),
        region: None,
        product: None,
        bucket: "bkt".into(),
        prefix: prefix.into(),
    };
    let credential = Secret::new("access_key_id=a\nsecret_access_key=b\n");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        assert!(Store::open(&spec(""), None).is_err());
        assert!(Store::open(&spec("x"), Some(&credential)).is_err());
        assert!(Store::open(&spec("/x/"), Some(&credential)).is_err());
        assert!(Store::open(&spec("x/"), Some(&credential)).is_ok());
        assert!(Store::open(&spec(""), Some(&credential)).is_ok());
    });
}

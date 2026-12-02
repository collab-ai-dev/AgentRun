use super::*;

#[test]
fn a_credential_names_its_key_in_either_spelling() {
    let key = parse_credential(&Secret::new(
        "# the drill's key\naws_access_key_id = AKID\nsecret_access_key: s3cr3t/+x\n",
    ))
    .unwrap();
    assert_eq!(key.access_key_id, "AKID");
    assert_eq!(key.secret_access_key, "s3cr3t/+x");
    assert_eq!(format!("{key:?}"), "AccessKey(..)");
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
fn a_store_needs_a_credential_and_a_good_prefix() {
    let spec = |prefix: &str| StoreSpec {
        endpoint: "http://127.0.0.1:1".into(),
        region: None,
        product: None,
        bucket: "b".into(),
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

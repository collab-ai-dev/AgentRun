use super::{
    Document, ImageConfig, MEDIA_DOCKER_LIST, MEDIA_OCI_MANIFEST, PlatformSpec, parse_digest,
    parse_document,
};

#[test]
fn platforms_parse_and_normalize() {
    let p = PlatformSpec::parse("linux/x86_64").unwrap();
    assert_eq!(p.architecture, "amd64");
    assert_eq!(p.to_string(), "linux/amd64");
    let p = PlatformSpec::parse("linux/arm64/v8").unwrap();
    assert_eq!(p.variant.as_deref(), Some("v8"));
    assert_eq!(p.to_string(), "linux/arm64/v8");
    for bad in ["linux", "linux/", "/amd64", "a/b/c/d", "linux/am d64"] {
        assert!(PlatformSpec::parse(bad).is_err(), "{bad}");
    }
    let host = PlatformSpec::host();
    assert_eq!(host.os, "linux");
    assert!(host.architecture == "amd64" || host.architecture == "arm64");
}

#[test]
fn platforms_match_with_variants_where_named() {
    let amd64 = PlatformSpec::parse("linux/amd64").unwrap();
    assert!(amd64.matches("linux", "amd64", None));
    assert!(amd64.matches("linux", "x86_64", None));
    assert!(!amd64.matches("linux", "arm64", None));
    assert!(!amd64.matches("windows", "amd64", None));
    let v8 = PlatformSpec::parse("linux/arm64/v8").unwrap();
    assert!(
        v8.matches("linux", "arm64", None),
        "arm64 without a variant is v8"
    );
    assert!(v8.matches("linux", "arm64", Some("v8")));
    let v7 = PlatformSpec::parse("linux/arm/v7").unwrap();
    assert!(!v7.matches("linux", "arm", Some("v6")));
    assert!(!v7.matches("linux", "arm", None));
    let arm = PlatformSpec::parse("linux/arm").unwrap();
    assert!(arm.matches("linux", "arm", Some("v6")));
}

#[test]
fn documents_parse_by_media_type_or_shape() {
    let index = br#"{"schemaVersion":2,"manifests":[{"mediaType":"application/vnd.oci.image.manifest.v1+json","digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","size":7,"platform":{"architecture":"amd64","os":"linux"}}]}"#;
    let Document::Index(parsed) = parse_document(index, Some(MEDIA_DOCKER_LIST)).unwrap() else {
        panic!("not an index");
    };
    assert_eq!(parsed.manifests.len(), 1);
    assert!(matches!(
        parse_document(index, None).unwrap(),
        Document::Index(_)
    ));
    let manifest = br#"{"schemaVersion":2,"config":{"mediaType":"application/vnd.oci.image.config.v1+json","digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","size":2},"layers":[]}"#;
    assert!(matches!(
        parse_document(manifest, Some(MEDIA_OCI_MANIFEST)).unwrap(),
        Document::Manifest(_)
    ));
    let old = br#"{"schemaVersion":1,"fsLayers":[]}"#;
    assert!(parse_document(old, None).is_err());
    assert!(parse_document(b"not json", None).is_err());
}

#[test]
fn digests_are_sha256_only() {
    let hex = "a".repeat(64);
    assert!(parse_digest(&format!("sha256:{hex}")).is_ok());
    assert!(parse_digest(&format!("sha512:{hex}{hex}")).is_err());
    assert!(parse_digest(&format!("sha256:{}", "A".repeat(64))).is_err());
    assert!(parse_digest("sha256:abc").is_err());
}

#[test]
fn a_configuration_states_its_diff_ids() {
    let hex = "b".repeat(64);
    let bytes = format!(
        r#"{{"architecture":"arm64","os":"linux","config":{{"Cmd":["sh"]}},"rootfs":{{"type":"layers","diff_ids":["sha256:{hex}"]}}}}"#
    );
    let config = ImageConfig::parse(bytes.as_bytes()).unwrap();
    assert_eq!(config.diff_ids().unwrap(), vec![[0xbb; 32]]);
    assert_eq!(config.config.unwrap()["Cmd"][0], "sh");
    let wrong = bytes.replace("\"layers\"", "\"other\"");
    assert!(ImageConfig::parse(wrong.as_bytes()).is_err());
}

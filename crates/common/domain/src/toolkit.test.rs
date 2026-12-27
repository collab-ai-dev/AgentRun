use super::*;

#[test]
fn a_source_url_names_its_host_its_port_and_its_path_and_no_query() {
    let url = SourceUrl::parse("HTTPS://Tools.Example:8443/kits/tool.tar.gz?X-Amz-Signature=s#f")
        .unwrap();
    assert_eq!(url.scheme, SourceScheme::Https);
    assert_eq!((url.host.as_str(), url.port), ("tools.example", Some(8443)));
    assert_eq!(url.path, "/kits/tool.tar.gz");
    assert_eq!(url.file_name(), Some("tool.tar.gz"));
    let bucket = SourceUrl::parse("s3://bucket/a/b.tar").unwrap();
    assert_eq!(bucket.scheme, SourceScheme::S3);
    assert_eq!(
        (bucket.host.as_str(), bucket.path.as_str()),
        ("bucket", "/a/b.tar")
    );
    let literal = SourceUrl::parse("https://[2001:DB8::1]:443/x").unwrap();
    assert_eq!(
        (literal.host.as_str(), literal.port),
        ("2001:db8::1", Some(443))
    );
    assert_eq!(SourceUrl::parse("https://host").unwrap().path, "/");
    assert_eq!(
        SourceUrl::parse("https://host/a/..").unwrap().file_name(),
        None
    );
}

#[test]
fn a_source_is_read_from_one_host_over_tls_or_not_at_all() {
    let host = |url: &str, endpoint: Option<&str>| {
        fetch_host(url, endpoint)
            .map(|server| server.host)
            .map_err(|error| error.to_string())
    };
    for (url, endpoint, expected) in [
        ("https://Tools.example/kit.tar?sig=a", None, "tools.example"),
        ("https://tools.example:8443/kit.tar", None, "tools.example"),
        ("s3://kits/a/", Some("https://S3.example"), "s3.example"),
        (
            "s3://kits/a.tar",
            Some("https://s3.example:9000/"),
            "s3.example",
        ),
    ] {
        assert_eq!(host(url, endpoint).as_deref(), Ok(expected), "{url}");
    }
    for (url, endpoint) in [
        ("http://tools.example/kit.tar", None),
        ("https://user:key@tools.example/kit.tar", None),
        ("https://tools.example/kit.tar", Some("https://s3.example")),
        ("https:///kit.tar", None),
        ("https://tools.example:0/kit.tar", None),
        ("https://tools.example:port/kit.tar", None),
        ("https://[::1/kit.tar", None),
        ("https://[::1]x/kit.tar", None),
        ("https://[tools]/kit.tar", None),
        ("s3://kits/a.tar", None),
        ("s3://kits/a.tar", Some("http://s3.example")),
        ("s3://kits/a.tar", Some("s3://s3.example")),
        ("s3://kits/a.tar", Some("https://user@s3.example")),
        ("s3://kits/a.tar", Some("https://s3.example/kits")),
        ("s3://kits/a.tar", Some("https://s3.example?x=1")),
        ("s3://kits/a?b.tar", Some("https://s3.example")),
        ("s3://kits/a.tar#b", Some("https://s3.example")),
        ("ftp://tools.example/kit.tar", None),
        ("tools.example/kit.tar", None),
    ] {
        let refused = host(url, endpoint).unwrap_err();
        assert!(refused.contains("toolkit source"), "{url}: {refused}");
    }
}

#[test]
fn an_export_s_name_is_one_plain_directory() {
    for name in [".skills", "a.b", "-a", "...", "_", &"x".repeat(64)] {
        assert!(check_export_name(name).is_ok(), "{name}");
    }
    for name in [
        "",
        ".",
        "..",
        "a/b",
        "a b",
        "\u{e9}",
        "a\0",
        &"x".repeat(65),
    ] {
        assert!(check_export_name(name).is_err(), "{name:?}");
    }
}

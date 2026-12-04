use super::*;

#[test]
fn an_https_origin_opens_a_secure_socket() {
    assert_eq!(
        socket_url("https://desktop.example.com").unwrap(),
        "wss://desktop.example.com/connect"
    );
    assert_eq!(
        socket_url("https://desktop.example.com:8443").unwrap(),
        "wss://desktop.example.com:8443/connect"
    );
    assert_eq!(
        socket_url("https://[2001:db8::1]:443").unwrap(),
        "wss://[2001:db8::1]:443/connect"
    );
}

#[test]
fn plain_http_serves_only_loopback() {
    for origin in [
        "http://127.0.0.1:2683",
        "http://localhost:2683",
        "http://LOCALHOST",
        "http://[::1]:8080",
        "http://127.1.2.3",
    ] {
        let url = socket_url(origin).unwrap();
        assert!(url.starts_with("ws://"), "{url}");
        assert!(url.ends_with("/connect"));
    }
    for origin in [
        "http://desktop.example.com",
        "http://10.0.0.1:2683",
        "http://127.0.0.1.example.com",
        "http://127.0.0.256",
    ] {
        assert!(socket_url(origin).is_err(), "{origin}");
    }
}

#[test]
fn an_origin_carries_no_path_query_or_credential() {
    for origin in [
        "https://desktop.example.com/",
        "https://desktop.example.com/page",
        "https://desktop.example.com?x=1",
        "https://user@desktop.example.com",
        "https://desktop.example.com:",
        "https://desktop.example.com:99999",
        "https://",
        "ftp://desktop.example.com",
        "desktop.example.com",
        "https://[zz::1]",
        "https://[::1",
    ] {
        assert!(socket_url(origin).is_err(), "{origin}");
    }
}

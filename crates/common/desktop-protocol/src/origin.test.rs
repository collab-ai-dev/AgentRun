use super::*;

#[test]
fn the_browser_origin_is_one_serialized_origin() {
    for good in [
        "https://desktop.example.com",
        "https://desktop.example.com:8443",
        "https://[2001:db8::1]",
        "http://127.0.0.1:2683",
        "http://localhost:2683",
        "http://[::1]:8080",
        "http://127.1.2.3",
    ] {
        let origin = BrowserOrigin::parse(good).unwrap();
        assert!(origin.admits(good.as_bytes()));
        assert!(!origin.admits(format!("{good}/").as_bytes()));
    }
    for bad in [
        "https://Desktop.example.com",
        "https://desktop.example.com/",
        "https://desktop.example.com:443",
        "http://localhost:80",
        "https://desktop.example.com:0443",
        "https://desktop.example.com:99999",
        "http://desktop.example.com",
        "http://10.0.0.1",
        "https://user@desktop.example.com",
        "https://",
        "https://:8443",
        "https://[zz::1]",
        "https://[::1",
        "https://desktop.example.com?x=1",
        "http://127.0.0.1.example.com",
        "http://127.0.0.256",
        "wss://desktop.example.com",
        "desktop.example.com",
    ] {
        assert!(BrowserOrigin::parse(bad).is_err(), "{bad}");
    }
    let origin = BrowserOrigin::parse("http://localhost:2683").unwrap();
    assert_eq!(origin.socket_origin(), "ws://localhost:2683");
    assert_eq!(origin.socket_url(), "ws://localhost:2683/connect");
    assert_eq!(
        BrowserOrigin::parse("https://desktop.example.com")
            .unwrap()
            .socket_url(),
        "wss://desktop.example.com/connect"
    );
}

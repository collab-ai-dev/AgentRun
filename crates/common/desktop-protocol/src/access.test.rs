use super::*;

fn access() -> DesktopProxyAccess {
    DesktopProxyAccess {
        sandbox_id: "sbx".to_string(),
        data_plane_endpoint: "https://node-1.example:8443".to_string(),
        connect_ticket: Secret::new("atk1.payload.signature"),
        certificate_sha256: CertificatePin::of_certificate(b"cert"),
    }
}

fn launch() -> BrowserDesktop {
    BrowserDesktop {
        access: access(),
        username: "agentrun-desktop".to_string(),
        password: Secret::new(format!("Aa1!{}", "cd".repeat(32))),
        ticket_expires_at: 1_800_000_000,
    }
}

#[test]
fn an_access_round_trips_as_proxy_auth() {
    let text = access().encode().unwrap();
    let decoded = DesktopProxyAccess::decode(text.expose()).unwrap();
    assert_eq!(decoded, access());
    assert!(text.expose().starts_with(r#"{"sandbox_id":"sbx","#));
}

#[test]
fn an_access_never_prints_its_ticket() {
    let printed = format!("{:?}", access());
    assert!(!printed.contains("atk1"), "{printed}");
    assert!(printed.contains("node-1.example"));
    let printed = format!("{:?}", launch());
    assert!(!printed.contains("atk1"), "{printed}");
    assert!(!printed.contains("cdcd"), "{printed}");
}

#[test]
fn an_access_refuses_what_its_schema_refuses() {
    let good = access().encode().unwrap();
    let good = good.expose();
    for bad in [
        good.replace("\"sandbox_id\"", "\"extra\":true,\"sandbox_id\""),
        good.replace("\"connect_ticket\"", "\"ticket\""),
        good.replace(&CertificatePin::of_certificate(b"cert").to_hex(), "00"),
        "{}".to_string(),
        "not json".to_string(),
    ] {
        assert!(DesktopProxyAccess::decode(&bad).is_err(), "{bad}");
    }
    let huge = DesktopProxyAccess {
        connect_ticket: Secret::new("t".repeat(MAX_FIRST_FRAME_BYTES)),
        ..access()
    };
    assert!(huge.encode().is_err());
}

#[test]
fn launch_data_round_trips_through_a_fragment() {
    let fragment = launch().to_fragment().unwrap();
    assert!(
        fragment
            .expose()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    );
    assert_eq!(
        BrowserDesktop::from_fragment(fragment.expose()).unwrap(),
        launch()
    );
    let hashed = format!("#{}", fragment.expose());
    assert_eq!(BrowserDesktop::from_fragment(&hashed).unwrap(), launch());
}

#[test]
fn a_fragment_refuses_bad_text_and_size() {
    assert!(BrowserDesktop::from_fragment("").is_err());
    assert!(BrowserDesktop::from_fragment("#!!!").is_err());
    let padded = format!("{}=", launch().to_fragment().unwrap().expose());
    assert!(BrowserDesktop::from_fragment(&padded).is_err());
    let unknown = URL_SAFE_NO_PAD
        .encode(br#"{"access":{},"username":"u","password":"p","ticket_expires_at":1,"x":1}"#);
    assert!(BrowserDesktop::from_fragment(&unknown).is_err());
    let missing =
        URL_SAFE_NO_PAD.encode(br#"{"username":"u","password":"p","ticket_expires_at":1}"#);
    assert!(BrowserDesktop::from_fragment(&missing).is_err());
    let huge = "A".repeat(MAX_LAUNCH_FRAGMENT_BYTES + 1);
    assert!(BrowserDesktop::from_fragment(&huge).is_err());
}

#[test]
fn a_ticket_expires_at_its_second() {
    let launch = launch();
    assert!(!launch.expired_at(1_799_999_999));
    assert!(launch.expired_at(1_800_000_000));
}

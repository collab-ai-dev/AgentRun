use super::*;

#[test]
fn a_listen_address_is_tcp_or_a_unix_path() {
    let tcp: Listen = "127.0.0.1:2670".parse().unwrap();
    assert_eq!(tcp, Listen::Tcp("127.0.0.1:2670".parse().unwrap()));
    assert!(tcp.is_loopback());
    assert!(!tcp.is_wildcard());
    let any: Listen = "0.0.0.0:2670".parse().unwrap();
    assert!(any.is_wildcard());
    assert!(!any.is_loopback());
    let v6: Listen = "[::1]:2670".parse().unwrap();
    assert!(v6.is_loopback());
    let unix: Listen = "unix:/run/agentrun/control.sock".parse().unwrap();
    assert_eq!(unix, Listen::Unix("/run/agentrun/control.sock".into()));
    assert!(unix.is_loopback());
    assert_eq!(unix.to_string(), "unix:/run/agentrun/control.sock");
    let bare: Listen = "/run/agentrun/control.sock".parse().unwrap();
    assert_eq!(bare, unix);
    assert!("unix:relative.sock".parse::<Listen>().is_err());
    assert!("localhost:2670".parse::<Listen>().is_err());
    assert!("127.0.0.1".parse::<Listen>().is_err());
    assert!("".parse::<Listen>().is_err());
}

#[test]
fn a_duration_is_a_whole_number_and_a_unit() {
    let cases = [
        ("90s", 90),
        ("30m", 1_800),
        ("24h", 86_400),
        ("7d", 604_800),
        ("0s", 0),
    ];
    for (text, secs) in cases {
        assert_eq!(text.parse::<TextDuration>().unwrap().secs(), secs, "{text}");
    }
    for text in [
        "",
        "30",
        "m",
        "1.5h",
        "-1s",
        "30 m",
        "30M",
        "1w",
        "99999999999999999999s",
    ] {
        assert!(text.parse::<TextDuration>().is_err(), "{text:?}");
    }
    assert!(
        format!("{}d", u64::MAX / 86_400 + 1)
            .parse::<TextDuration>()
            .is_err()
    );
    assert_eq!(TextDuration::from_secs(5).to_string(), "5s");
}

#[test]
fn values_deserialize_from_their_spellings() {
    #[derive(Deserialize)]
    struct Row {
        choice: Choice,
        transport: Transport,
        listen: Listen,
        duration: TextDuration,
        #[serde(deserialize_with = "number")]
        integer: f64,
        #[serde(deserialize_with = "number")]
        float: f64,
    }
    let row: Row = toml::from_str(
        r#"
        choice = "off"
        transport = "trusted-proxy"
        listen = "unix:/run/x.sock"
        duration = "2h"
        integer = 8
        float = 0.25
        "#,
    )
    .unwrap();
    assert_eq!(row.choice, Choice::Off);
    assert_eq!(row.transport, Transport::TrustedProxy);
    assert_eq!(row.listen, Listen::Unix("/run/x.sock".into()));
    assert_eq!(row.duration.secs(), 7_200);
    assert!((row.integer - 8.0).abs() < f64::EPSILON);
    assert!((row.float - 0.25).abs() < f64::EPSILON);
    assert!(toml::from_str::<Row>("choice = \"maybe\"").is_err());
    assert!(Transport::Tls.needs_identity());
    assert!(Transport::Permissive.needs_identity());
    assert!(!Transport::TrustedProxy.needs_identity());
    assert!(!Transport::LoopbackCleartext.needs_identity());
}

#[test]
fn a_check_collects_every_violation_in_order() {
    let mut check = Check::default();
    check.range("a", 5, 1, 4);
    check.range("ok", 4, 1, 4);
    check.at_least("b", 0, 1);
    check.at_most("c", 101, 100);
    check.absolute("d", Path::new("relative"));
    check.not_empty("e", "  ");
    check.rule(false, "f", "broken");
    check.rule(true, "g", "holds");
    assert_eq!(check.keys(), ["a", "b", "c", "d", "e", "f"]);
    let mut check = Check::default();
    check.fail("x", "y");
    let violations = check.finish().unwrap_err();
    assert_eq!(violations.to_string(), "x: y");
    assert!(Check::default().finish().is_ok());
}

use super::GuestWireVersion;

#[test]
fn parses_major_dot_minor() {
    let version: GuestWireVersion = "1.2".parse().unwrap();
    assert_eq!(version, GuestWireVersion { major: 1, minor: 2 });
    assert_eq!(version.to_string(), "1.2");
    assert_eq!("99999.0".parse::<GuestWireVersion>().unwrap().major, 99_999);
    for one in ["1.0", "0.0", "12.345"] {
        assert_eq!(one.parse::<GuestWireVersion>().unwrap().to_string(), one);
    }
    // Two texts of one version would be two keys of a map and two digests of an inventory.
    for bad in [
        "1", "1.", ".1", "1.2.3", "123456.1", "1.a", "-1.2", "+1.2", " 1.2", "1.2 ", "01.0",
        "1.00", "00.0", "",
    ] {
        assert!(bad.parse::<GuestWireVersion>().is_err(), "{bad:?}");
    }
    let digest = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
    assert!(digest.parse::<GuestWireVersion>().is_err());
}

#[test]
fn versions_are_in_the_order_of_their_numbers() {
    let [one, ten, two] = ["1.2", "1.10", "2.0"].map(|v| v.parse::<GuestWireVersion>().unwrap());
    assert!(one < ten && ten < two);
    assert_eq!(one.admit(ten).unwrap(), one);
    assert_eq!(ten.admit(one).unwrap(), one);
    assert!(ten.admit(two).is_err() && two.admit(ten).is_err());
}

#[test]
fn one_major_talks_at_the_lower_minor() {
    let current = GuestWireVersion::CURRENT;
    assert_eq!(current.to_string(), "1.4");
    let older = GuestWireVersion { major: 1, minor: 2 };
    assert_eq!(current.admit(older).unwrap(), older);
    assert_eq!(older.admit(current).unwrap(), older);
    assert!(
        current
            .admit(GuestWireVersion { major: 2, minor: 0 })
            .is_err()
    );
}

#[test]
fn the_contract_takes_the_spellings_the_parser_takes() {
    let taken = |text: &str| {
        let schema = crate::operations::validate::validate("AgentWire", &text.into());
        [
            schema.unwrap().is_ok(),
            text.parse::<GuestWireVersion>().is_ok(),
        ]
    };
    for one in ["1.4", "0.0", "10.20", "99999.99999"] {
        assert_eq!(taken(one), [true, true], "{one:?}");
    }
    let others = [
        "", "1", "1.", ".4", "01.0", "1.00", "1.04", "100000.0", "1.4.0", "1,4", "1.4 ",
    ];
    for other in others {
        assert_eq!(taken(other), [false, false], "{other:?}");
    }
}

#[test]
fn an_operation_needs_its_minor_and_the_major() {
    let spoken = GuestWireVersion { major: 1, minor: 2 };
    let needs = GuestWireVersion { major: 1, minor: 3 };
    assert!(spoken.require(needs, "stop_reclaim").is_err());
    assert!(needs.require(needs, "stop_reclaim").is_ok());
    assert!(needs.require(spoken, "probe").is_ok());
    assert!(
        GuestWireVersion { major: 2, minor: 9 }
            .require(spoken, "probe")
            .is_err()
    );
}

#[test]
fn a_recorded_wire_of_another_major_is_refused() {
    assert!(GuestWireVersion::speaks_major(1));
    assert!(!GuestWireVersion::speaks_major(2));
    assert!(GuestWireVersion::check_recorded(GuestWireVersion { major: 1, minor: 0 }).is_ok());
    assert!(GuestWireVersion::check_recorded(GuestWireVersion { major: 1, minor: 9 }).is_ok());
    assert!(GuestWireVersion::check_recorded(GuestWireVersion { major: 2, minor: 0 }).is_err());
}

#[test]
fn the_version_line_is_found_in_an_agent_s_bytes() {
    let line = GuestWireVersion::CURRENT.version_line();
    assert_eq!(line, "agentrun-agent-wire-version=1.4;");
    let mut binary = vec![0x7f, b'E', b'L', b'F'];
    binary.extend_from_slice(b"agentrun-agent-wire-version=;junk");
    binary.extend_from_slice(b"agentrun-agent-wire-version=1.2.3;");
    binary.extend_from_slice(&[0u8; 64]);
    binary.extend_from_slice(line.as_bytes());
    binary.extend_from_slice(&[0u8; 8]);
    assert_eq!(
        GuestWireVersion::find_in_binary(&binary),
        Some(GuestWireVersion::CURRENT)
    );
    assert_eq!(GuestWireVersion::find_in_binary(b"no line here"), None);
    assert_eq!(
        GuestWireVersion::find_in_binary(b"agentrun-agent-wire-version=1.3"),
        None
    );
}

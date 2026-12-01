use super::*;

#[test]
fn the_egress_mode_is_native() {
    assert_eq!(
        serde_json::to_string(&EgressMode::Native).unwrap(),
        "\"native\""
    );
    assert_eq!(
        serde_json::from_str::<EgressMode>("\"native\"").unwrap(),
        EgressMode::Native
    );
    assert!(serde_json::from_str::<EgressMode>("\"transparent\"").is_err());
    assert_eq!(EgressMode::Native.to_string(), "native");
}

#[test]
fn inspection_profiles_have_their_wire_text() {
    for (profile, text, inspects) in [
        (InspectionProfile::Packet, "packet", false),
        (InspectionProfile::HttpTlsSni, "http_tls_sni", true),
    ] {
        assert_eq!(
            serde_json::to_string(&profile).unwrap(),
            format!("\"{text}\"")
        );
        assert_eq!(
            serde_json::from_str::<InspectionProfile>(&format!("\"{text}\"")).unwrap(),
            profile
        );
        assert_eq!(profile.as_str(), text);
        assert_eq!(profile.inspects(), inspects);
    }
}

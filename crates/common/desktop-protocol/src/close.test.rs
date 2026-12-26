use std::collections::HashSet;

use super::*;

#[test]
fn every_close_has_its_own_code_and_a_short_reason() {
    let codes: HashSet<u16> = GatewayClose::ALL.iter().map(|c| c.code()).collect();
    assert_eq!(codes.len(), GatewayClose::ALL.len());
    for close in GatewayClose::ALL {
        assert_eq!(GatewayClose::from_code(close.code()), Some(close));
        // A close frame's reason fits its 123 bytes.
        assert!(!close.reason().is_empty() && close.reason().len() <= 123);
        let code = close.code();
        assert!((1000..=1011).contains(&code) || (4000..=4999).contains(&code));
    }
    assert_eq!(GatewayClose::from_code(1006), None);
}

#[test]
fn only_a_transport_failure_invites_a_reconnect() {
    assert!(GatewayClose::BrowserSilent.reconnectable());
    assert!(GatewayClose::GatewayStopping.reconnectable());
    assert!(GatewayClose::TransportEnded.reconnectable());
    // Two pages that take the desktop from each other would never end.
    assert!(!GatewayClose::Replaced.reconnectable());
    assert!(!GatewayClose::GuestClosed.reconnectable());
    assert!(!GatewayClose::Refused.reconnectable());
    assert!(!GatewayClose::UnsupportedMessage.reconnectable());
}

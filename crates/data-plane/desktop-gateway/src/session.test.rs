use std::collections::HashSet;

use super::*;

const ALL: [RelayEnd; 11] = [
    RelayEnd::BrowserClosed,
    RelayEnd::GuestClosed,
    RelayEnd::TransportEnded,
    RelayEnd::Replaced,
    RelayEnd::GatewayStopping,
    RelayEnd::BrowserProtocol,
    RelayEnd::UnsupportedMessage,
    RelayEnd::MessageTooLarge,
    RelayEnd::GuestFailed,
    RelayEnd::BrowserSilent,
    RelayEnd::WriteStalled,
];

#[test]
fn every_end_but_the_browsers_own_close_sends_a_fixed_close() {
    assert_eq!(ALL.len(), RelayEnd::CARDINALITY);
    assert_eq!(RelayEnd::BrowserClosed.close(), None);
    let closes: HashSet<GatewayClose> = ALL.iter().filter_map(|end| end.close()).collect();
    assert_eq!(closes.len(), ALL.len() - 1);
    assert_eq!(
        RelayEnd::GuestClosed.close(),
        Some(GatewayClose::GuestClosed)
    );
    assert_eq!(
        RelayEnd::BrowserSilent.close(),
        Some(GatewayClose::BrowserSilent)
    );
    assert!(!closes.contains(&GatewayClose::Refused));
}

#[test]
fn every_end_has_its_own_name() {
    let names: HashSet<&str> = ALL.iter().map(|end| end.as_str()).collect();
    assert_eq!(names.len(), ALL.len());
    assert_eq!(RelayEnd::GuestClosed.as_str(), "guest_closed");
    assert_eq!(RelayEnd::WriteStalled.as_str(), "write_stalled");
}

use agentrun_desktop_protocol::{
    CertificatePin, CleanPathResponse, DesktopProxyAccess, Secret, TARGET_UNREACHABLE_ERROR,
    TLS_ALERT_BAD_CERTIFICATE, TLS_HANDSHAKE_FAILED_ERROR,
};

use super::*;

const NOW: i64 = 1_800_000_000;
const ORIGIN: &str = "https://desktop.example.com";

fn x224() -> Vec<u8> {
    vec![
        0x03, 0x00, 0x00, 0x13, 0x0e, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00,
        0x0b, 0x00, 0x00, 0x00,
    ]
}

fn launch_data() -> BrowserDesktop {
    BrowserDesktop {
        access: DesktopProxyAccess {
            sandbox_id: "sbx".to_string(),
            data_plane_endpoint: "https://node-1.example:8443".to_string(),
            connect_ticket: Secret::new("atk1.payload.signature"),
            certificate_sha256: CertificatePin::of_certificate(b"guest leaf"),
        },
        username: "agentrun".to_string(),
        password: Secret::new("Aa1!secret"),
        ticket_expires_at: NOW + 300,
    }
}

fn fragment() -> String {
    format!("#{}", launch_data().to_fragment().unwrap().expose())
}

fn response(leaf: &[u8]) -> Vec<u8> {
    CleanPathAnswer::Response(CleanPathResponse {
        x224_connection_response: vec![3, 0, 0, 19],
        server_cert_chain: vec![leaf.to_vec()],
        server_addr: "127.0.0.1:3389".to_string(),
    })
    .encode()
}

fn negotiating() -> BrowserClient {
    let (mut client, _) = BrowserClient::launch(&fragment(), ORIGIN, NOW).unwrap();
    client.fragment_erased(NOW).unwrap();
    client.socket_opened(x224()).unwrap();
    client
}

fn connected() -> BrowserClient {
    let mut client = negotiating();
    client.socket_message(&response(b"guest leaf")).unwrap();
    client
}

#[test]
fn a_session_runs_from_the_fragment_to_the_relay() {
    let (mut client, action) = BrowserClient::launch(&fragment(), ORIGIN, NOW).unwrap();
    assert_eq!(action, Action::EraseFragment);
    assert_eq!(client.phase(), Phase::Launched);
    assert_eq!(client.sandbox_id(), "sbx");
    assert_eq!(client.ticket_expires_at(), NOW + 300);
    assert!(client.credentials().is_none());

    let open = client.fragment_erased(NOW).unwrap();
    assert_eq!(
        open,
        Action::OpenSocket {
            url: "wss://desktop.example.com/connect".to_string()
        }
    );
    assert_eq!(client.phase(), Phase::Opening);

    let Action::Send(first) = client.socket_opened(x224()).unwrap() else {
        panic!("the first frame is not a message");
    };
    assert_eq!(client.phase(), Phase::Negotiating);
    let request = CleanPathRequest::decode(&first).unwrap();
    assert_eq!(
        request.destination,
        agentrun_desktop_protocol::RDP_DESTINATION
    );
    assert_eq!(request.x224_connection_request, x224());
    assert_eq!(request.access().unwrap(), launch_data().access);
    // The credentials stay in the browser: the first frame carries no password.
    let text = String::from_utf8_lossy(&first);
    assert!(!text.contains("Aa1!secret"));
    assert!(client.credentials().is_none());

    let event = client.socket_message(&response(b"guest leaf")).unwrap();
    let Event::Negotiated(negotiated) = event else {
        panic!("not negotiated: {event:?}");
    };
    assert_eq!(negotiated.x224_connection_response, vec![3, 0, 0, 19]);
    assert_eq!(negotiated.server_cert_chain, vec![b"guest leaf".to_vec()]);
    assert_eq!(client.phase(), Phase::Connected);
    let credentials = client.credentials().unwrap();
    assert_eq!(credentials.username, "agentrun");
    assert_eq!(credentials.password, "Aa1!secret");
    assert!(!format!("{credentials:?}").contains("secret"));

    assert_eq!(
        client.socket_message(&[1, 2, 3]).unwrap(),
        Event::Rdp(vec![1, 2, 3])
    );
    assert_eq!(
        client.send_rdp(vec![4, 5]).unwrap(),
        Action::Send(vec![4, 5])
    );
}

#[test]
fn nothing_secret_is_printed() {
    let client = connected();
    let printed = format!("{client:?}");
    assert!(!printed.contains("atk1"), "{printed}");
    assert!(!printed.contains("Aa1!"), "{printed}");
    let mut fresh = BrowserClient::launch(&fragment(), ORIGIN, NOW).unwrap().0;
    fresh.fragment_erased(NOW).unwrap();
    let first = fresh.socket_opened(x224()).unwrap();
    assert!(!format!("{first:?}").contains("atk1"));
}

#[test]
fn a_launch_refuses_bad_data_an_expired_ticket_and_a_foreign_origin() {
    assert!(BrowserClient::launch("#garbage!", ORIGIN, NOW).is_err());
    assert!(BrowserClient::launch("", ORIGIN, NOW).is_err());
    let expired = BrowserClient::launch(&fragment(), ORIGIN, NOW + 300).unwrap_err();
    assert!(matches!(expired, crate::Error::Expired { .. }));
    assert!(BrowserClient::launch(&fragment(), "http://desktop.example.com", NOW).is_err());
    assert!(BrowserClient::launch(&fragment(), "http://127.0.0.1:2683", NOW).is_ok());
}

#[test]
fn no_socket_opens_before_the_fragment_is_erased_or_after_expiry() {
    let (mut client, _) = BrowserClient::launch(&fragment(), ORIGIN, NOW).unwrap();
    assert!(client.socket_opened(x224()).is_err());
    assert!(client.socket_message(&response(b"guest leaf")).is_err());
    assert!(client.fragment_erased(NOW + 300).is_err());
    assert_eq!(client.phase(), Phase::Launched);
    client.fragment_erased(NOW + 299).unwrap();
    assert!(client.fragment_erased(NOW).is_err());
}

#[test]
fn the_first_frame_bounds_the_x224_request() {
    let (mut client, _) = BrowserClient::launch(&fragment(), ORIGIN, NOW).unwrap();
    client.fragment_erased(NOW).unwrap();
    assert!(client.socket_opened(vec![0; 10]).is_err());
    assert!(client.socket_opened(vec![0; 4_097]).is_err());
    assert_eq!(client.phase(), Phase::Opening);
    assert!(client.socket_opened(x224()).is_ok());
}

#[test]
fn a_certificate_that_is_not_the_pinned_one_is_refused() {
    let mut client = negotiating();
    let event = client.socket_message(&response(b"another leaf")).unwrap();
    assert_eq!(
        event,
        Event::Refused {
            refusal: Refusal::CertificateMismatch,
            close: REFUSED_CLOSE,
        }
    );
    assert_eq!(client.phase(), Phase::Closed);
    assert!(client.credentials().is_none());
    assert!(client.send_rdp(vec![1]).is_err());
    // A refused session is not one a reconnect reaches by itself.
    let Event::Closed(closure) = client.socket_closed(1000, NOW) else {
        panic!("not closed");
    };
    assert!(!closure.reconnectable);
}

#[test]
fn each_gateway_error_says_why() {
    for (error, refusal) in [
        (CleanPathError::http(403), Refusal::Http(403)),
        (CleanPathError::http(401), Refusal::Http(401)),
        (
            CleanPathError::tls(TLS_ALERT_BAD_CERTIFICATE),
            Refusal::Tls(42),
        ),
        (CleanPathError::negotiation(), Refusal::Negotiation),
        (CleanPathError::general(), Refusal::General),
        // Standard reasons come with their detail; an unknown code is a general refusal.
        (
            CleanPathError::http(502).with_code(TARGET_UNREACHABLE_ERROR),
            Refusal::Http(502),
        ),
        (
            CleanPathError::tls(TLS_ALERT_BAD_CERTIFICATE).with_code(TLS_HANDSHAKE_FAILED_ERROR),
            Refusal::Tls(42),
        ),
        (
            CleanPathError::general().with_code(16_384),
            Refusal::General,
        ),
    ] {
        let mut client = negotiating();
        let event = client
            .socket_message(&CleanPathAnswer::Error(error).encode())
            .unwrap();
        assert_eq!(
            event,
            Event::Refused {
                refusal,
                close: REFUSED_CLOSE
            }
        );
        assert_eq!(client.phase(), Phase::Closed);
    }
    // The guest's refusing confirm beside a negotiation error.
    let mut client = negotiating();
    let refused = CleanPathAnswer::NegotiationRefused {
        x224_connection_response: vec![
            0x03, 0x00, 0x00, 0x13, 0x0e, 0xd0, 0x00, 0x00, 0x12, 0x34, 0x00, 0x03, 0x00, 0x08,
            0x00, 0x05, 0x00, 0x00, 0x00,
        ],
    };
    assert_eq!(
        client.socket_message(&refused.encode()).unwrap(),
        Event::Refused {
            refusal: Refusal::Negotiation,
            close: REFUSED_CLOSE
        }
    );
    let mut client = negotiating();
    assert_eq!(
        client.socket_message(b"not a pdu").unwrap(),
        Event::Refused {
            refusal: Refusal::Malformed,
            close: REFUSED_CLOSE
        }
    );
}

#[test]
fn a_transport_failure_invites_a_reconnect_while_the_ticket_lasts() {
    let mut client = connected();
    let Event::Closed(closure) = client.socket_closed(GatewayClose::BrowserSilent.code(), NOW)
    else {
        panic!("not closed");
    };
    assert_eq!(closure.cause, Some(GatewayClose::BrowserSilent));
    assert!(closure.reconnectable);
    assert_eq!(client.phase(), Phase::Closed);
    assert!(client.credentials().is_none());

    let open = client.reconnect(NOW + 10).unwrap();
    assert!(matches!(open, Action::OpenSocket { .. }));
    client.socket_opened(x224()).unwrap();
    client.socket_message(&response(b"guest leaf")).unwrap();
    assert_eq!(client.phase(), Phase::Connected);

    // The network dropped the socket: no gateway code.
    let Event::Closed(closure) = client.socket_closed(1006, NOW + 20) else {
        panic!("not closed");
    };
    assert_eq!(closure.cause, None);
    assert!(closure.reconnectable);
    // Past the ticket, no reconnect.
    let Event::Closed(closure) = client.socket_closed(1006, NOW + 300) else {
        panic!("not closed");
    };
    assert!(!closure.reconnectable);
    assert!(client.reconnect(NOW + 300).is_err());
}

#[test]
fn a_cut_transport_can_be_tried_again_and_a_replaced_session_cannot() {
    for (close, reconnectable) in [
        (GatewayClose::TransportEnded, true),
        (GatewayClose::Replaced, false),
    ] {
        let mut client = connected();
        let Event::Closed(closure) = client.socket_closed(close.code(), NOW) else {
            panic!("not closed");
        };
        assert_eq!(closure.cause, Some(close));
        assert_eq!(closure.reconnectable, reconnectable, "{close:?}");
    }
}

/// The page tells a lost transport from an ended desktop by the same codes, beside 1006 of a
/// network that failed.
#[test]
fn the_page_knows_the_gateways_codes() {
    let page = include_str!("../page/src/ending.js");
    let list = page.split_once("RECONNECTABLE = [").unwrap().1;
    let list = list.split_once(']').unwrap().0;
    let mut page: Vec<u16> = list.split(", ").map(|code| code.parse().unwrap()).collect();
    page.retain(|code| *code != 1006);
    let mut gateway: Vec<u16> = GatewayClose::ALL
        .into_iter()
        .filter(|close| close.reconnectable())
        .map(GatewayClose::code)
        .collect();
    gateway.sort_unstable();
    assert_eq!(page, gateway);
}

#[test]
fn a_revoked_desktop_is_not_reconnected_by_itself() {
    let mut client = connected();
    let Event::Closed(closure) = client.socket_closed(GatewayClose::GuestClosed.code(), NOW) else {
        panic!("not closed");
    };
    assert_eq!(closure.cause, Some(GatewayClose::GuestClosed));
    assert!(!closure.reconnectable);
    // The user may still ask for another try; the gateway's pin check then decides.
    assert!(client.reconnect(NOW).is_ok());
}

#[test]
fn the_user_ends_the_session() {
    let mut client = connected();
    assert_eq!(client.disconnect(), USER_CLOSE);
    assert_eq!(client.phase(), Phase::Closed);
    let Event::Closed(closure) = client.socket_closed(1000, NOW) else {
        panic!("not closed");
    };
    assert!(!closure.reconnectable);
}

#[test]
fn rdp_bytes_are_bounded_by_the_socket_message() {
    let client = connected();
    assert!(client.send_rdp(vec![0; MAX_SOCKET_MESSAGE_BYTES]).is_ok());
    assert!(
        client
            .send_rdp(vec![0; MAX_SOCKET_MESSAGE_BYTES + 1])
            .is_err()
    );
}

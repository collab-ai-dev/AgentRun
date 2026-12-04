use super::*;

/// A connection request with an optional cookie, a negotiation request for `protocols`, and
/// optional correlation info.
pub(crate) fn request(cookie: Option<&str>, protocols: Option<u32>, correlation: bool) -> Vec<u8> {
    let mut variable = Vec::new();
    if let Some(cookie) = cookie {
        variable.extend_from_slice(format!("Cookie: mstshash={cookie}\r\n").as_bytes());
    }
    if let Some(protocols) = protocols {
        let flags = if correlation {
            CORRELATION_INFO_PRESENT
        } else {
            0
        };
        variable.extend([NEG_REQUEST, flags, 8, 0]);
        variable.extend(protocols.to_le_bytes());
        if correlation {
            variable.extend([CORRELATION_INFO, 0, 36, 0]);
            variable.extend([0xab; 32]);
        }
    }
    tpdu(CONNECTION_REQUEST, &variable)
}

pub(crate) fn confirm(kind: u8, value: u32) -> Vec<u8> {
    let mut variable = vec![kind, 0, 8, 0];
    variable.extend(value.to_le_bytes());
    tpdu(CONNECTION_CONFIRM, &variable)
}

fn tpdu(code: u8, variable: &[u8]) -> Vec<u8> {
    let len = FIXED + variable.len();
    let mut pdu = vec![3, 0];
    pdu.extend(u16::try_from(len).unwrap().to_be_bytes());
    pdu.push(u8::try_from(len - 5).unwrap());
    pdu.extend([code, 0, 0, 0, 0, 0]);
    pdu.extend_from_slice(variable);
    pdu
}

const NLA_ANY: u32 = PROTOCOL_SSL | PROTOCOL_HYBRID | PROTOCOL_HYBRID_EX;

#[test]
fn a_request_for_nla_passes_with_or_without_a_cookie() {
    for pdu in [
        request(None, Some(PROTOCOL_HYBRID), false),
        request(Some("agentrun"), Some(NLA_ANY), false),
        request(Some("agentrun"), Some(PROTOCOL_HYBRID_EX), true),
    ] {
        let checked = check_request(&pdu).unwrap();
        assert_ne!(
            checked.requested_protocols & (PROTOCOL_HYBRID | PROTOCOL_HYBRID_EX),
            0
        );
    }
}

#[test]
fn a_request_without_nla_is_refused() {
    assert_eq!(
        check_request(&request(None, None, false)),
        Err(X224Refusal::NoNla)
    );
    assert_eq!(
        check_request(&request(Some("x"), None, false)),
        Err(X224Refusal::NoNla)
    );
    assert_eq!(
        check_request(&request(None, Some(PROTOCOL_SSL), false)),
        Err(X224Refusal::NoNla)
    );
    assert_eq!(
        check_request(&request(None, Some(0), false)),
        Err(X224Refusal::NoNla)
    );
}

#[test]
fn a_malformed_request_is_refused() {
    let good = request(None, Some(PROTOCOL_HYBRID), false);
    assert_eq!(good.len(), 19);
    let mut cases = Vec::new();
    let mut wrong_version = good.clone();
    wrong_version[0] = 2;
    cases.push(wrong_version);
    let mut wrong_length = good.clone();
    wrong_length[3] = 20;
    cases.push(wrong_length);
    let mut wrong_indicator = good.clone();
    wrong_indicator[4] = 13;
    cases.push(wrong_indicator);
    let mut a_confirm = good.clone();
    a_confirm[5] = CONNECTION_CONFIRM;
    cases.push(a_confirm);
    let mut wrong_type = good.clone();
    wrong_type[11] = NEG_RESPONSE;
    cases.push(wrong_type);
    cases.push(good[..10].to_vec());
    // A cookie without its line end.
    let mut open_cookie = tpdu(CONNECTION_REQUEST, b"Cookie: mstshash=x");
    cases.push(open_cookie.clone());
    // Trailing bytes after the negotiation request.
    open_cookie = request(None, Some(PROTOCOL_HYBRID), false);
    open_cookie.push(0);
    open_cookie[3] += 1;
    open_cookie[4] += 1;
    cases.push(open_cookie);
    // Correlation info announced but missing.
    let mut announced = request(None, Some(PROTOCOL_HYBRID), false);
    announced[12] = CORRELATION_INFO_PRESENT;
    cases.push(announced);
    for pdu in cases {
        assert_eq!(
            check_request(&pdu),
            Err(X224Refusal::Malformed),
            "{pdu:02x?}"
        );
    }
}

#[test]
fn a_confirm_must_select_a_requested_nla_protocol() {
    let asked = ConnectionRequest {
        requested_protocols: NLA_ANY,
    };
    assert_eq!(
        check_confirm(&confirm(NEG_RESPONSE, PROTOCOL_HYBRID), asked).unwrap(),
        ConnectionConfirm {
            selected_protocol: PROTOCOL_HYBRID
        }
    );
    assert!(check_confirm(&confirm(NEG_RESPONSE, PROTOCOL_HYBRID_EX), asked).is_ok());
    assert_eq!(
        check_confirm(&confirm(NEG_RESPONSE, PROTOCOL_SSL), asked),
        Err(X224Refusal::NoNla)
    );
    assert_eq!(
        check_confirm(&confirm(NEG_RESPONSE, 0), asked),
        Err(X224Refusal::NoNla)
    );
    let hybrid_only = ConnectionRequest {
        requested_protocols: PROTOCOL_HYBRID,
    };
    assert_eq!(
        check_confirm(&confirm(NEG_RESPONSE, PROTOCOL_HYBRID_EX), hybrid_only),
        Err(X224Refusal::NoNla)
    );
    assert_eq!(
        check_confirm(&confirm(NEG_FAILURE, 5), asked),
        Err(X224Refusal::Failure(5))
    );
    assert_eq!(
        check_confirm(&tpdu(CONNECTION_CONFIRM, &[]), asked),
        Err(X224Refusal::NoNla)
    );
    assert_eq!(
        check_confirm(&request(None, Some(PROTOCOL_HYBRID), false), asked),
        Err(X224Refusal::Malformed)
    );
    assert_eq!(
        check_confirm(&confirm(0x07, PROTOCOL_HYBRID), asked),
        Err(X224Refusal::Malformed)
    );
}

#[tokio::test]
async fn a_tpkt_is_read_whole_and_within_its_bound() {
    let pdu = confirm(NEG_RESPONSE, PROTOCOL_HYBRID);
    let mut bytes = pdu.clone();
    bytes.extend([0x16, 0x03]);
    let mut reader = &bytes[..];
    assert_eq!(read_tpkt(&mut reader, 64).await.unwrap(), pdu);
    assert_eq!(reader, [0x16, 0x03]);

    let mut reader = &pdu[..];
    assert!(read_tpkt(&mut reader, 10).await.is_err());
    let mut reader = &pdu[..5];
    assert!(read_tpkt(&mut reader, 64).await.is_err());
    let tls = [0x16, 0x03, 0x01, 0x00, 0x10];
    let mut reader = &tls[..];
    assert!(read_tpkt(&mut reader, 64).await.is_err());
}

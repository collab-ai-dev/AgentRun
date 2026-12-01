use super::*;
use crate::der::{context, push_tlv};

/// An X.224 connection request with an RDP negotiation request for NLA.
fn x224() -> Vec<u8> {
    vec![
        0x03, 0x00, 0x00, 0x13, 0x0e, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00,
        0x0b, 0x00, 0x00, 0x00,
    ]
}

fn access() -> DesktopProxyAccess {
    DesktopProxyAccess {
        sandbox_id: "sbx".to_string(),
        data_plane_endpoint: "https://node-1.example:8443".to_string(),
        connect_ticket: Secret::new("atk1.payload.signature"),
        certificate_sha256: CertificatePin::of_certificate(b"leaf"),
    }
}

fn request_pdu() -> CleanPathPdu {
    CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        destination: Some(RDP_DESTINATION.to_string()),
        proxy_auth: Some(access().encode().unwrap()),
        x224_connection_pdu: Some(x224()),
        ..CleanPathPdu::default()
    }
}

#[test]
fn a_request_has_the_layout_ironrdp_writes() {
    let pdu = CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        destination: Some("d".to_string()),
        proxy_auth: Some(Secret::new("p")),
        x224_connection_pdu: Some(vec![0xaa]),
        ..CleanPathPdu::default()
    };
    let expected = [
        0x30, 0x15, // SEQUENCE
        0xa0, 0x04, 0x02, 0x02, 0x0d, 0x3e, // [0] INTEGER 3390
        0xa2, 0x03, 0x0c, 0x01, b'd', // [2] UTF8String
        0xa3, 0x03, 0x0c, 0x01, b'p', // [3] UTF8String
        0xa6, 0x03, 0x04, 0x01, 0xaa, // [6] OCTET STRING
    ];
    assert_eq!(pdu.encode(), expected);
    assert_eq!(
        CleanPathPdu::decode(&expected, MAX_FIRST_FRAME_BYTES).unwrap(),
        pdu
    );
}

#[test]
fn an_error_has_the_layout_ironrdp_writes() {
    let answer = CleanPathAnswer::Error(CleanPathError::http(403));
    let expected = [
        0x30, 0x15, // SEQUENCE
        0xa0, 0x04, 0x02, 0x02, 0x0d, 0x3e, // [0] INTEGER 3390
        0xa1, 0x0d, 0x30, 0x0b, // [1] SEQUENCE
        0xa0, 0x03, 0x02, 0x01, 0x01, // [0] INTEGER 1
        0xa1, 0x04, 0x02, 0x02, 0x01, 0x93, // [1] INTEGER 403
    ];
    assert_eq!(answer.encode(), expected);
    assert_eq!(CleanPathAnswer::decode(&expected).unwrap(), answer);
}

#[test]
fn a_request_round_trips() {
    let request = CleanPathRequest::new(&access(), x224()).unwrap();
    assert_eq!(request.destination, RDP_DESTINATION);
    let frame = request.encode();
    let decoded = CleanPathRequest::decode(&frame).unwrap();
    assert_eq!(decoded, request);
    assert_eq!(decoded.access().unwrap(), access());
    assert_eq!(frame, request_pdu().encode());
}

#[test]
fn a_request_never_prints_its_ticket() {
    let request = CleanPathRequest::new(&access(), x224()).unwrap();
    assert!(!format!("{request:?}").contains("atk1"));
    assert!(!format!("{:?}", request_pdu()).contains("atk1"));
}

/// A change to a PDU.
type Change = fn(&mut CleanPathPdu);

#[test]
fn a_request_refuses_every_field_a_proxy_must_not_take() {
    let cases: [(&str, Change); 5] = [
        ("error", |pdu| pdu.error = Some(CleanPathError::general())),
        ("server authentication", |pdu| {
            pdu.server_auth = Some("override".to_string())
        }),
        ("preconnection blob", |pdu| {
            pdu.preconnection_blob = Some("vmconnect".to_string())
        }),
        ("certificate chain", |pdu| {
            pdu.server_cert_chain = Some(vec![b"cert".to_vec()])
        }),
        ("server address", |pdu| {
            pdu.server_addr = Some("10.0.0.1:3389".to_string())
        }),
    ];
    for (name, add) in cases {
        let mut pdu = request_pdu();
        add(&mut pdu);
        assert!(CleanPathRequest::decode(&pdu.encode()).is_err(), "{name}");
    }
}

#[test]
fn a_request_needs_each_of_its_fields() {
    let cases: [fn(&mut CleanPathPdu); 3] = [
        |pdu| pdu.destination = None,
        |pdu| pdu.proxy_auth = None,
        |pdu| pdu.x224_connection_pdu = None,
    ];
    for remove in cases {
        let mut pdu = request_pdu();
        remove(&mut pdu);
        assert!(CleanPathRequest::decode(&pdu.encode()).is_err());
    }
}

#[test]
fn a_request_bounds_its_x224_request_and_its_size() {
    for len in [10, 4_097] {
        let mut pdu = request_pdu();
        pdu.x224_connection_pdu = Some(vec![0; len]);
        assert!(CleanPathRequest::decode(&pdu.encode()).is_err(), "{len}");
        assert!(CleanPathRequest::new(&access(), vec![0; len]).is_err());
    }
    for len in [11, 4_096] {
        let mut pdu = request_pdu();
        pdu.x224_connection_pdu = Some(vec![0; len]);
        assert!(CleanPathRequest::decode(&pdu.encode()).is_ok(), "{len}");
    }
    let mut pdu = request_pdu();
    pdu.proxy_auth = Some(Secret::new("x".repeat(MAX_FIRST_FRAME_BYTES)));
    let frame = pdu.encode();
    assert!(frame.len() > MAX_FIRST_FRAME_BYTES);
    assert!(CleanPathRequest::decode(&frame).is_err());
}

#[test]
fn a_pdu_of_another_version_is_refused() {
    for version in [0, 1, 3389, 3391] {
        let mut pdu = request_pdu();
        pdu.version = version;
        assert!(
            CleanPathRequest::decode(&pdu.encode()).is_err(),
            "{version}"
        );
    }
}

#[test]
fn a_pdu_refuses_what_der_refuses() {
    let frame = request_pdu().encode();
    // Trailing bytes.
    let mut trailing = frame.clone();
    trailing.push(0);
    assert!(CleanPathRequest::decode(&trailing).is_err());
    // Truncated.
    assert!(CleanPathRequest::decode(&frame[..frame.len() - 1]).is_err());
    // Not a sequence.
    let mut set = frame.clone();
    set[0] = 0x31;
    assert!(CleanPathRequest::decode(&set).is_err());
    // Empty.
    assert!(CleanPathRequest::decode(&[]).is_err());

    // An unknown field [8], fields out of order, a field repeated.
    let field = |number: u8, text: &[u8]| {
        let mut inner = Vec::new();
        push_tlv(&mut inner, UTF8_STRING, text);
        let mut out = Vec::new();
        push_tlv(&mut out, context(number), &inner);
        out
    };
    let version = {
        let mut out = Vec::new();
        crate::der::push_explicit_integer(&mut out, 0, RDCLEANPATH_VERSION_1);
        out
    };
    let sequence = |fields: &[Vec<u8>]| {
        let mut out = Vec::new();
        push_tlv(&mut out, SEQUENCE, &fields.concat());
        out
    };
    let unknown = sequence(&[version.clone(), field(8, b"ocsp")]);
    assert!(CleanPathPdu::decode(&unknown, MAX_FIRST_FRAME_BYTES).is_err());
    let backwards = sequence(&[version.clone(), field(3, b"p"), field(2, b"d")]);
    assert!(CleanPathPdu::decode(&backwards, MAX_FIRST_FRAME_BYTES).is_err());
    let repeated = sequence(&[version.clone(), field(2, b"d"), field(2, b"d")]);
    assert!(CleanPathPdu::decode(&repeated, MAX_FIRST_FRAME_BYTES).is_err());
    let no_version = sequence(&[field(2, b"d")]);
    assert!(CleanPathPdu::decode(&no_version, MAX_FIRST_FRAME_BYTES).is_err());
    let invalid_text = sequence(&[version.clone(), field(2, &[0xff, 0xfe])]);
    assert!(CleanPathPdu::decode(&invalid_text, MAX_FIRST_FRAME_BYTES).is_err());
    // A destination encoded as an octet string.
    let mut wrong_type = Vec::new();
    let mut inner = Vec::new();
    push_tlv(&mut inner, OCTET_STRING, b"d");
    push_tlv(&mut wrong_type, context(2), &inner);
    let wrong = sequence(&[version, wrong_type]);
    assert!(CleanPathPdu::decode(&wrong, MAX_FIRST_FRAME_BYTES).is_err());
}

#[test]
fn a_response_round_trips_and_checks_its_pin() {
    let response = CleanPathResponse {
        x224_connection_response: vec![3, 0, 0, 19],
        server_cert_chain: vec![b"leaf".to_vec(), b"issuer".to_vec()],
        server_addr: "127.0.0.1:3389".to_string(),
    };
    let answer = CleanPathAnswer::Response(response.clone());
    let frame = answer.encode();
    assert_eq!(CleanPathAnswer::decode(&frame).unwrap(), answer);
    assert_eq!(response.leaf(), Some(&b"leaf"[..]));
    assert!(response.matches(&CertificatePin::of_certificate(b"leaf")));
    assert!(!response.matches(&CertificatePin::of_certificate(b"issuer")));
    // A first frame decoder refuses a response.
    assert!(CleanPathRequest::decode(&frame).is_err());
}

#[test]
fn a_response_needs_its_fields_and_refuses_a_requests() {
    let base = || CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        x224_connection_pdu: Some(vec![1]),
        server_cert_chain: Some(vec![b"leaf".to_vec()]),
        server_addr: Some("127.0.0.1:3389".to_string()),
        ..CleanPathPdu::default()
    };
    assert!(CleanPathAnswer::decode(&base().encode()).is_ok());
    let cases: [fn(&mut CleanPathPdu); 6] = [
        |pdu| pdu.x224_connection_pdu = None,
        |pdu| pdu.server_cert_chain = None,
        |pdu| pdu.server_cert_chain = Some(vec![]),
        |pdu| pdu.server_addr = None,
        |pdu| pdu.destination = Some(RDP_DESTINATION.to_string()),
        |pdu| pdu.proxy_auth = Some(Secret::new("p")),
    ];
    for change in cases {
        let mut pdu = base();
        change(&mut pdu);
        assert!(CleanPathAnswer::decode(&pdu.encode()).is_err(), "{pdu:?}");
    }
}

#[test]
fn every_error_round_trips() {
    for error in [
        CleanPathError::general(),
        CleanPathError::http(503),
        CleanPathError::tls(TLS_ALERT_BAD_CERTIFICATE),
        CleanPathError::negotiation(),
        CleanPathError {
            error_code: GENERAL_ERROR,
            http_status_code: Some(502),
            wsa_last_error: Some(10_061),
            tls_alert_code: Some(TLS_ALERT_INTERNAL_ERROR),
        },
    ] {
        let answer = CleanPathAnswer::Error(error);
        assert_eq!(CleanPathAnswer::decode(&answer.encode()).unwrap(), answer);
    }
    assert_eq!(CleanPathError::negotiation().error_code, NEGOTIATION_ERROR);
    assert_eq!(
        CleanPathError::tls(TLS_ALERT_DECRYPT_ERROR).tls_alert_code,
        Some(51)
    );
}

#[test]
fn an_error_wins_over_other_fields() {
    let pdu = CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        error: Some(CleanPathError::negotiation()),
        x224_connection_pdu: Some(vec![1]),
        ..CleanPathPdu::default()
    };
    assert_eq!(
        CleanPathAnswer::decode(&pdu.encode()).unwrap(),
        CleanPathAnswer::Error(CleanPathError::negotiation())
    );
}

#[test]
fn an_error_refuses_values_out_of_range() {
    let error_with = |number: u8, value: u64| {
        let mut body = Vec::new();
        crate::der::push_explicit_integer(&mut body, 0, 1);
        if number != 0 {
            crate::der::push_explicit_integer(&mut body, number, value);
        }
        let mut pdu = Vec::new();
        crate::der::push_explicit_integer(&mut pdu, 0, RDCLEANPATH_VERSION_1);
        crate::der::push_explicit(&mut pdu, 1, SEQUENCE, &body);
        let mut out = Vec::new();
        push_tlv(&mut out, SEQUENCE, &pdu);
        out
    };
    assert!(CleanPathAnswer::decode(&error_with(1, 65_535)).is_ok());
    assert!(CleanPathAnswer::decode(&error_with(1, 65_536)).is_err());
    assert!(CleanPathAnswer::decode(&error_with(3, 255)).is_ok());
    assert!(CleanPathAnswer::decode(&error_with(3, 256)).is_err());
    assert!(CleanPathAnswer::decode(&error_with(4, 1)).is_err());
}

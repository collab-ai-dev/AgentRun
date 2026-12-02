use super::*;
use crate::codec::hex;
use crate::der::{context, push_tlv};

/// An X.224 connection request with an RDP negotiation request for TLS, CredSSP and CredSSP with
/// the early user authorization result.
fn x224() -> Vec<u8> {
    vec![
        0x03, 0x00, 0x00, 0x13, 0x0e, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x08, 0x00,
        0x0b, 0x00, 0x00, 0x00,
    ]
}

/// An X.224 connection confirm selecting CredSSP.
fn x224_confirm() -> Vec<u8> {
    unhex("030000130ed000001234000200080002000000")
}

/// An X.224 connection confirm with an RDP negotiation failure: CredSSP required by the server.
fn x224_failure() -> Vec<u8> {
    unhex("030000130ed000001234000300080005000000")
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

/// The bytes that lowercase hexadecimal `text` spells.
fn unhex(text: &str) -> Vec<u8> {
    assert_eq!(text.len() % 2, 0, "{text}");
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

/// Decodes `bytes` as a PDU, checks it is `expected` and that encoding it again gives `bytes`.
fn assert_same_bytes(name: &str, bytes: &[u8], expected: &CleanPathPdu) {
    let decoded = CleanPathPdu::decode(bytes, MAX_SOCKET_MESSAGE_BYTES)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    assert!(decoded == *expected, "{name}: {decoded:?}");
    assert_eq!(hex(&decoded.encode()), hex(bytes), "{name}");
}

// Encodings from IronRDP's own test suite: crate `ironrdp-testsuite-core`, file
// `tests/rdcleanpath.rs` (IronRDP commit 90d07834, `ironrdp-rdcleanpath` 0.3.1), the constants of
// the same names, byte for byte.

const IRONRDP_REQUEST_DER: &[u8] = &[
    0x30, 0x32, 0xA0, 0x4, 0x2, 0x2, 0xD, 0x3E, 0xA2, 0xD, 0xC, 0xB, 0x64, 0x65, 0x73, 0x74, 0x69,
    0x6E, 0x61, 0x74, 0x69, 0x6F, 0x6E, 0xA3, 0xC, 0xC, 0xA, 0x70, 0x72, 0x6F, 0x78, 0x79, 0x20,
    0x61, 0x75, 0x74, 0x68, 0xA5, 0x5, 0xC, 0x3, 0x50, 0x43, 0x42, 0xA6, 0x6, 0x4, 0x4, 0xDE, 0xAD,
    0xBE, 0xFF,
];

const IRONRDP_VMCONNECT_REQUEST_DER: &[u8] = &[
    0x30, 0x2A, 0xA0, 0x4, 0x2, 0x2, 0xD, 0x3E, 0xA2, 0xD, 0xC, 0xB, 0x64, 0x65, 0x73, 0x74, 0x69,
    0x6E, 0x61, 0x74, 0x69, 0x6F, 0x6E, 0xA3, 0xC, 0xC, 0xA, 0x70, 0x72, 0x6F, 0x78, 0x79, 0x20,
    0x61, 0x75, 0x74, 0x68, 0xA5, 0x5, 0xC, 0x3, 0x50, 0x43, 0x42,
];

const IRONRDP_RESPONSE_SUCCESS_DER: &[u8] = &[
    0x30, 0x34, 0xA0, 0x4, 0x2, 0x2, 0xD, 0x3E, 0xA6, 0x6, 0x4, 0x4, 0xDE, 0xAD, 0xBE, 0xFF, 0xA7,
    0x14, 0x30, 0x12, 0x4, 0x4, 0xDE, 0xAD, 0xBE, 0xFF, 0x4, 0x4, 0xDE, 0xAD, 0xBE, 0xFF, 0x4, 0x4,
    0xDE, 0xAD, 0xBE, 0xFF, 0xA9, 0xE, 0xC, 0xC, 0x31, 0x39, 0x32, 0x2E, 0x31, 0x36, 0x38, 0x2E,
    0x37, 0x2E, 0x39, 0x35,
];

const IRONRDP_VMCONNECT_RESPONSE_DER: &[u8] = &[
    0x30, 0x2C, 0xA0, 0x4, 0x2, 0x2, 0xD, 0x3E, 0xA7, 0x14, 0x30, 0x12, 0x4, 0x4, 0xDE, 0xAD, 0xBE,
    0xFF, 0x4, 0x4, 0xDE, 0xAD, 0xBE, 0xFF, 0x4, 0x4, 0xDE, 0xAD, 0xBE, 0xFF, 0xA9, 0xE, 0xC, 0xC,
    0x31, 0x39, 0x32, 0x2E, 0x31, 0x36, 0x38, 0x2E, 0x37, 0x2E, 0x39, 0x35,
];

const IRONRDP_RESPONSE_HTTP_ERROR_DER: &[u8] = &[
    0x30, 0x15, 0xA0, 0x4, 0x2, 0x2, 0xD, 0x3E, 0xA1, 0xD, 0x30, 0xB, 0xA0, 0x3, 0x2, 0x1, 0x1,
    0xA1, 0x4, 0x2, 0x2, 0x1, 0xF4,
];

const IRONRDP_RESPONSE_TLS_ERROR_DER: &[u8] = &[
    0x30, 0x14, 0xA0, 0x04, 0x02, 0x02, 0x0D, 0x3E, 0xA1, 0x0C, 0x30, 0x0A, 0xA0, 0x03, 0x02, 0x01,
    0x01, 0xA3, 0x03, 0x02, 0x01, 0x30,
];

fn deadbeef() -> Vec<u8> {
    vec![0xde, 0xad, 0xbe, 0xff]
}

#[test]
fn ironrdp_test_suite_encodings_decode_and_encode_byte_for_byte() {
    let request = CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        destination: Some("destination".to_string()),
        proxy_auth: Some(Secret::new("proxy auth")),
        preconnection_blob: Some("PCB".to_string()),
        x224_connection_pdu: Some(deadbeef()),
        ..CleanPathPdu::default()
    };
    assert_same_bytes("request", IRONRDP_REQUEST_DER, &request);
    let vmconnect_request = CleanPathPdu {
        x224_connection_pdu: None,
        ..request
    };
    assert_same_bytes(
        "VMConnect request",
        IRONRDP_VMCONNECT_REQUEST_DER,
        &vmconnect_request,
    );
    let response = CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        x224_connection_pdu: Some(deadbeef()),
        server_cert_chain: Some(vec![deadbeef(), deadbeef(), deadbeef()]),
        server_addr: Some("192.168.7.95".to_string()),
        ..CleanPathPdu::default()
    };
    assert_same_bytes("response", IRONRDP_RESPONSE_SUCCESS_DER, &response);
    let vmconnect_response = CleanPathPdu {
        x224_connection_pdu: None,
        ..response
    };
    assert_same_bytes(
        "VMConnect response",
        IRONRDP_VMCONNECT_RESPONSE_DER,
        &vmconnect_response,
    );
    let http = CleanPathAnswer::Error(CleanPathError::http(500));
    assert_eq!(
        CleanPathAnswer::decode(IRONRDP_RESPONSE_HTTP_ERROR_DER).unwrap(),
        http
    );
    assert_eq!(http.encode(), IRONRDP_RESPONSE_HTTP_ERROR_DER);
    let tls = CleanPathAnswer::Error(CleanPathError::tls(48));
    assert_eq!(
        CleanPathAnswer::decode(IRONRDP_RESPONSE_TLS_ERROR_DER).unwrap(),
        tls
    );
    assert_eq!(tls.encode(), IRONRDP_RESPONSE_TLS_ERROR_DER);

    // The success response is an answer; the request is not a first frame the gateway admits (a
    // preconnection blob, a 4-byte X.224 request), nor are the VMConnect shapes.
    assert_eq!(
        CleanPathAnswer::decode(IRONRDP_RESPONSE_SUCCESS_DER).unwrap(),
        CleanPathAnswer::Response(CleanPathResponse {
            x224_connection_response: deadbeef(),
            server_cert_chain: vec![deadbeef(), deadbeef(), deadbeef()],
            server_addr: "192.168.7.95".to_string(),
        })
    );
    for refused in [IRONRDP_REQUEST_DER, IRONRDP_VMCONNECT_REQUEST_DER] {
        assert!(CleanPathRequest::decode(refused).is_err());
        assert!(CleanPathAnswer::decode(refused).is_err());
    }
    assert!(CleanPathAnswer::decode(IRONRDP_VMCONNECT_RESPONSE_DER).is_err());
}

// Encodings IronRDP's encoder wrote: `RDCleanPathPdu::to_der` of `ironrdp-rdcleanpath` 0.3.1 (the
// crates.io release), run on the constructor and the values each name says.

/// `new_request(x224(), RDP_DESTINATION, <the JSON of access()>, None)`.
const IRONRDP_AGENTRUN_REQUEST: &str = concat!(
    "30820106a00402020d3ea2170c156167656e7472756e2d6465736b746f703a33333839a381cd0c81ca7b2273616e6462",
    "6f785f6964223a22736278222c22646174615f706c616e655f656e64706f696e74223a2268747470733a2f2f6e6f6465",
    "2d312e6578616d706c653a38343433222c22636f6e6e6563745f7469636b6574223a2261746b312e7061796c6f61642e",
    "7369676e6174757265222c2263657274696669636174655f736861323536223a22396639313136316634333433336534",
    "396136646536646236383064373966363031353966326534616339313732363231613132383436343238313538343430",
    "62227da6150413030000130ee00000000000010008000b000000",
);

/// `new_response("127.0.0.1:3389", x224_confirm(), [leaf(), issuer()])`.
const IRONRDP_AGENTRUN_RESPONSE: &str = concat!(
    "30820232a00402020d3ea6150413030000130ed000001234000200080002000000a78201ff308201fb0482012c01080f",
    "161d242b323940474e555c636a71787f868d949ba2a9b0b7bec5ccd3dae1e8eff6fd040b121920272e353c434a51585f",
    "666d747b828990979ea5acb3bac1c8cfd6dde4ebf2f900070e151c232a31383f464d545b626970777e858c939aa1a8af",
    "b6bdc4cbd2d9e0e7eef5fc030a11181f262d343b424950575e656c737a81888f969da4abb2b9c0c7ced5dce3eaf1f8ff",
    "060d141b222930373e454c535a61686f767d848b9299a0a7aeb5bcc3cad1d8dfe6edf4fb020910171e252c333a41484f",
    "565d646b727980878e959ca3aab1b8bfc6cdd4dbe2e9f0f7fe050c131a21282f363d444b525960676e757c838a91989f",
    "a6adb4bbc2c9d0d7dee5ecf3fa01080f161d242b323940474e555c636a71787f868d949ba2a9b0b7bec5ccd3dae1e8ef",
    "f6fd040b121920272e0481c805121f2c394653606d7a8794a1aebbc8d5e2effc091623303d4a5764717e8b98a5b2bfcc",
    "d9e6f3000d1a2734414e5b6875828f9ca9b6c3d0ddeaf704111e2b3845525f6c798693a0adbac7d4e1eefb0815222f3c",
    "495663707d8a97a4b1becbd8e5f2ff0c192633404d5a6774818e9ba8b5c2cfdce9f603101d2a3744515e6b7885929fac",
    "b9c6d3e0edfa0714212e3b4855626f7c8996a3b0bdcad7e4f1fe0b1825323f4c596673808d9aa7b4c1cedbe8f5020f1c",
    "293643505d6a7784919eabb8c5d2dfecf9061320a9100c0e3132372e302e302e313a33333839",
);

/// A 300-byte stand-in for the guest's certificate: byte `i` is `7i + 1`.
fn leaf() -> Vec<u8> {
    (0..300u32).map(|i| (i * 7 + 1) as u8).collect()
}

/// A 200-byte stand-in for its issuer: byte `i` is `13i + 5`.
fn issuer() -> Vec<u8> {
    (0..200u32).map(|i| (i * 13 + 5) as u8).collect()
}

#[test]
fn our_request_is_the_one_ironrdp_writes() {
    let bytes = unhex(IRONRDP_AGENTRUN_REQUEST);
    // Long-form lengths: the sequence (0x82), the access (0x81).
    assert_eq!(bytes.len(), 266);
    let request = CleanPathRequest::new(&access(), x224()).unwrap();
    assert_eq!(hex(&request.encode()), IRONRDP_AGENTRUN_REQUEST);
    let decoded = CleanPathRequest::decode(&bytes).unwrap();
    assert_eq!(decoded, request);
    assert_eq!(decoded.access().unwrap(), access());
}

#[test]
fn our_answers_are_the_ones_ironrdp_writes() {
    let response = CleanPathAnswer::Response(CleanPathResponse {
        x224_connection_response: x224_confirm(),
        server_cert_chain: vec![leaf(), issuer()],
        server_addr: "127.0.0.1:3389".to_string(),
    });
    let refused = CleanPathAnswer::NegotiationRefused {
        x224_connection_response: x224_failure(),
    };
    let error = |error: CleanPathError| CleanPathAnswer::Error(error);
    let cases = [
        ("new_response", IRONRDP_AGENTRUN_RESPONSE, response),
        (
            "new_negotiation_error(x224_failure())",
            "3026a00402020d3ea1073005a003020102a6150413030000130ed000001234000300080005000000",
            refused,
        ),
        (
            "new_general_error()",
            "300fa00402020d3ea1073005a003020101",
            error(CleanPathError::general()),
        ),
        (
            "new_http_error(403)",
            "3015a00402020d3ea10d300ba003020101a10402020193",
            error(CleanPathError::http(403)),
        ),
        (
            "new_tls_error(42)",
            "3014a00402020d3ea10c300aa003020101a30302012a",
            error(CleanPathError::tls(TLS_ALERT_BAD_CERTIFICATE)),
        ),
        (
            "new_wsa_error(10061)",
            "3015a00402020d3ea10d300ba003020101a2040202274d",
            error(CleanPathError {
                wsa_last_error: Some(10_061),
                ..CleanPathError::general()
            }),
        ),
        (
            "error TARGET_UNREACHABLE_ERROR_CODE, HTTP 502",
            "3015a00402020d3ea10d300ba003020167a104020201f6",
            error(CleanPathError::http(502).with_code(TARGET_UNREACHABLE_ERROR)),
        ),
        (
            "error TLS_HANDSHAKE_FAILED_ERROR_CODE, TLS alert 42",
            "3014a00402020d3ea10c300aa003020169a30302012a",
            error(
                CleanPathError::tls(TLS_ALERT_BAD_CERTIFICATE)
                    .with_code(TLS_HANDSHAKE_FAILED_ERROR),
            ),
        ),
        (
            "error 0x7fff, HTTP 0xffff, WSA 0x8000, TLS alert 0xff",
            "3024a00402020d3ea11c301aa00402027fffa105020300ffffa2050203008000a304020200ff",
            error(CleanPathError {
                error_code: 0x7fff,
                http_status_code: Some(0xffff),
                wsa_last_error: Some(0x8000),
                tls_alert_code: Some(0xff),
            }),
        ),
        (
            "error 0, HTTP 0, WSA 0, TLS alert 0",
            "301ea00402020d3ea1163014a003020100a103020100a203020100a303020100",
            error(CleanPathError {
                error_code: 0,
                http_status_code: Some(0),
                wsa_last_error: Some(0),
                tls_alert_code: Some(0),
            }),
        ),
    ];
    for (name, expected, answer) in cases {
        assert_eq!(hex(&answer.encode()), expected, "{name}");
        assert_eq!(
            CleanPathAnswer::decode(&unhex(expected)).unwrap(),
            answer,
            "{name}"
        );
    }
    assert_eq!(unhex(IRONRDP_AGENTRUN_RESPONSE).len(), 566);
    assert!(IMPLEMENTATION_SPECIFIC_ERRORS.contains(&0x7fff));
}

#[test]
fn every_field_ironrdp_writes_decodes_to_the_same_bytes() {
    // A request with every request field, and the empty values: an empty X.224 PDU, an empty
    // chain and an empty address. Each is a PDU, though neither shape admits it.
    let every_request_field = CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        destination: Some("d".to_string()),
        proxy_auth: Some(Secret::new("p")),
        server_auth: Some("s".to_string()),
        preconnection_blob: Some("b".to_string()),
        x224_connection_pdu: Some(vec![0xaa]),
        ..CleanPathPdu::default()
    };
    let bytes = unhex("301fa00402020d3ea2030c0164a3030c0170a4030c0173a5030c0162a6030401aa");
    assert_same_bytes("every request field", &bytes, &every_request_field);
    assert!(CleanPathRequest::decode(&bytes).is_err());

    let empty = CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        x224_connection_pdu: Some(Vec::new()),
        server_cert_chain: Some(Vec::new()),
        server_addr: Some(String::new()),
        ..CleanPathPdu::default()
    };
    let bytes = unhex("3012a00402020d3ea6020400a7023000a9020c00");
    assert_same_bytes("empty values", &bytes, &empty);
    // A response with no certificate cannot be checked against the pin.
    assert!(CleanPathAnswer::decode(&bytes).is_err());

    let version_only = CleanPathPdu {
        version: RDCLEANPATH_VERSION_1,
        ..CleanPathPdu::default()
    };
    let bytes = unhex("3006a00402020d3e");
    assert_same_bytes("the version alone", &bytes, &version_only);
    assert!(CleanPathAnswer::decode(&bytes).is_err());
    assert!(CleanPathRequest::decode(&bytes).is_err());
}

#[test]
fn what_ironrdp_refuses_is_refused() {
    // Each input broken one way; IronRDP's decoder (`RDCleanPathPdu::from_der` of 0.3.1) refuses
    // every one.
    let cases = [
        (
            "an unknown field [8] between known ones",
            "3014a00402020d3ea7023000a8030c0178a9030c0161",
        ),
        (
            "an unknown field [8] last",
            "300fa00402020d3ea7023000a8030c0178",
        ),
        (
            "an unknown field [10] after the last",
            "3010a00402020d3ea9030c0161aa030c0178",
        ),
        (
            "fields out of order",
            "3010a00402020d3ea3030c0170a2030c0164",
        ),
        ("a field twice", "3010a00402020d3ea2030c0164a2030c0164"),
        ("no version", "3005a2030c0164"),
        (
            "a version not in minimal form",
            "300ca0050203000d3ea2030c0164",
        ),
        ("a negative version", "3005a0030201ff"),
        (
            "a length not in minimal form",
            "30810da00402020d3ea2030c0164",
        ),
        ("an indefinite length", "3080a00402020d3ea2030c01640000"),
        ("a byte after the sequence", "300ba00402020d3ea2030c016400"),
        (
            "a destination as an OCTET STRING",
            "300ba00402020d3ea203040164",
        ),
        ("an implicit tag", "3009a00402020d3e820164"),
        (
            "a destination that is not UTF-8",
            "300ca00402020d3ea2040c02fffe",
        ),
        (
            "two values in one explicit field",
            "300ea00402020d3ea2060c01640c0164",
        ),
        (
            "an unknown error field [4]",
            "3016a00402020d3ea10e300ca003020101a4050203010000",
        ),
        (
            "an HTTP status over 16 bits",
            "3016a00402020d3ea10e300ca003020101a1050203010000",
        ),
        (
            "an HTTP status not in minimal form",
            "3017a00402020d3ea10f300da003020101a106020400010000",
        ),
        (
            "a TLS alert over 8 bits",
            "3015a00402020d3ea10d300ba003020101a30402020100",
        ),
        (
            "an error without its code",
            "300fa00402020d3ea1073005a103020101",
        ),
        (
            "a chain of strings",
            "3017a00402020d3ea70530030c0161a9030c0161a6030401aa",
        ),
        (
            "a chain as a SET",
            "3017a00402020d3ea6030401aaa7053103040161a9030c0161",
        ),
        (
            "a tag of more than one byte",
            "300ca00402020d3ebf1f030c0164",
        ),
        ("a primitive context tag", "300480020d3e"),
    ];
    for (name, bytes) in cases {
        assert!(
            CleanPathPdu::decode(&unhex(bytes), MAX_SOCKET_MESSAGE_BYTES).is_err(),
            "{name}"
        );
    }
}

#[test]
fn where_ironrdp_reads_more_this_side_refuses_or_fails_closed() {
    // Another version: IronRDP's decoder takes it, but its readers detect a PDU only by version
    // 1 and refuse any other.
    for bytes in ["300ba00402020d3fa2030c0164", "300aa003020100a2030c0164"] {
        assert!(CleanPathPdu::decode(&unhex(bytes), MAX_SOCKET_MESSAGE_BYTES).is_err());
    }
    // An error beside a response: IronRDP reads a response, this side the error.
    let mixed = unhex("301da00402020d3ea1073005a003020101a6030401aaa7023000a9030c0161");
    assert_eq!(
        CleanPathAnswer::decode(&mixed).unwrap(),
        CleanPathAnswer::Error(CleanPathError::general())
    );
    // A negotiation error without an X.224 confirm, and another error with one: both plain errors,
    // as IronRDP reads them.
    assert_eq!(
        CleanPathAnswer::decode(&unhex("300fa00402020d3ea1073005a003020102")).unwrap(),
        CleanPathAnswer::Error(CleanPathError::negotiation())
    );
    assert_eq!(
        CleanPathAnswer::decode(&unhex("3014a00402020d3ea1073005a003020101a6030401aa")).unwrap(),
        CleanPathAnswer::Error(CleanPathError::general())
    );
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
    assert_eq!(RDCLEANPATH_VERSION_1, RDCLEANPATH_BASE_VERSION + 1);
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
        CleanPathError::http(401).with_code(EXPIRED_ERROR),
        CleanPathError::http(502).with_code(TARGET_UNREACHABLE_ERROR),
        CleanPathError::tls(TLS_ALERT_HANDSHAKE_FAILURE).with_code(TLS_HANDSHAKE_FAILED_ERROR),
        CleanPathError::general().with_code(*IMPLEMENTATION_SPECIFIC_ERRORS.start()),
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
    let reason =
        CleanPathError::tls(TLS_ALERT_BAD_CERTIFICATE).with_code(TLS_HANDSHAKE_FAILED_ERROR);
    assert_eq!(reason.error_code, TLS_HANDSHAKE_FAILED_ERROR);
    assert_eq!(reason.tls_alert_code, Some(TLS_ALERT_BAD_CERTIFICATE));
    // The standard reasons keep their numbers.
    assert_eq!(
        [
            EXPIRED_ERROR,
            NOT_YET_VALID_ERROR,
            REVOKED_ERROR,
            TARGET_UNREACHABLE_ERROR,
            DNS_RESOLUTION_FAILED_ERROR,
            TLS_HANDSHAKE_FAILED_ERROR,
        ],
        [100, 101, 102, 103, 104, 105]
    );
    assert_eq!(IMPLEMENTATION_SPECIFIC_ERRORS, 16_384..=32_767);
}

#[test]
fn a_negotiation_error_carries_the_guests_confirm() {
    let answer = CleanPathAnswer::NegotiationRefused {
        x224_connection_response: x224_failure(),
    };
    let frame = answer.encode();
    assert_eq!(CleanPathAnswer::decode(&frame).unwrap(), answer);
    let pdu = CleanPathPdu::decode(&frame, MAX_SOCKET_MESSAGE_BYTES).unwrap();
    assert_eq!(pdu.error, Some(CleanPathError::negotiation()));
    assert_eq!(pdu.x224_connection_pdu, Some(x224_failure()));
    // An error wins over the response fields beside it.
    let pdu = CleanPathPdu {
        server_cert_chain: Some(vec![b"leaf".to_vec()]),
        server_addr: Some("127.0.0.1:3389".to_string()),
        ..pdu
    };
    assert_eq!(CleanPathAnswer::decode(&pdu.encode()).unwrap(), answer);
    assert!(CleanPathRequest::decode(&frame).is_err());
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

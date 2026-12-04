//! The gateway's frames: the RDCleanPath PDU, a DER sequence of explicitly tagged fields, byte for
//! byte as IronRDP's `ironrdp-rdcleanpath` crate writes and reads it.
//!
//! ```text
//! RDCleanPathPdu ::= SEQUENCE {
//!     version           [0] INTEGER (0..2^64-1),        -- 3390: version 1 (3389 + 1)
//!     error             [1] RDCleanPathErr OPTIONAL,
//!     destination       [2] UTF8String OPTIONAL,
//!     proxyAuth         [3] UTF8String OPTIONAL,
//!     serverAuth        [4] UTF8String OPTIONAL,
//!     preconnectionBlob [5] UTF8String OPTIONAL,
//!     x224ConnectionPdu [6] OCTET STRING OPTIONAL,
//!     serverCertChain   [7] SEQUENCE OF OCTET STRING OPTIONAL,
//!     -- [8] is reserved (an OCSP response no peer writes)
//!     serverAddr        [9] UTF8String OPTIONAL }
//! RDCleanPathErr ::= SEQUENCE {
//!     errorCode         [0] INTEGER (0..65535),
//!     httpStatusCode    [1] INTEGER (0..65535) OPTIONAL,
//!     wsaLastError      [2] INTEGER (0..65535) OPTIONAL,
//!     tlsAlertCode      [3] INTEGER (0..255) OPTIONAL }
//! ```
//!
//! Every tag is explicit and constructed (`0xA0 | n`), and fields come in tag order. A peer reads
//! these two structures with a derived decoder that refuses any field it does not know, so neither
//! ever gains a field: new meaning travels as an error code.
//!
//! A browser's first frame is a request: its destination, its proxy authorization (the JSON of a
//! [`DesktopProxyAccess`]) and the X.224 connection request, and nothing else. The gateway answers
//! with a response (the X.224 connection confirm, the guest's certificate chain and an address),
//! a negotiation error carrying the guest's X.224 connection confirm, or another error. The X.224
//! bytes are opaque here.

use std::fmt;
use std::ops::RangeInclusive;

use snafu::ensure;

use crate::access::DesktopProxyAccess;
use crate::bounds::{
    MAX_FIRST_FRAME_BYTES, MAX_SOCKET_MESSAGE_BYTES, RDP_DESTINATION, X224_REQUEST_BYTES,
};
use crate::der::{
    INTEGER, OCTET_STRING, Reader, SEQUENCE, UTF8_STRING, context_number, push_explicit,
    push_explicit_integer, push_tlv, read_integer, read_utf8,
};
use crate::error::{
    ForbiddenFieldSnafu, MalformedSnafu, MissingFieldSnafu, OutOfBoundsSnafu, Result,
    TooLargeSnafu, VersionSnafu,
};
use crate::grant::CertificatePin;
use crate::secret::Secret;

/// The base every RDCleanPath version counts from: the RDP port.
pub const RDCLEANPATH_BASE_VERSION: u64 = 3389;

/// RDCleanPath version 1, as the wire writes it (3389 + 1): the only version.
pub const RDCLEANPATH_VERSION_1: u64 = RDCLEANPATH_BASE_VERSION + 1;

/// The error code of a general refusal.
pub const GENERAL_ERROR: u16 = 1;

/// The error code of a refused RDP negotiation; its PDU carries the server's X.224 connection
/// confirm when there is one.
pub const NEGOTIATION_ERROR: u16 = 2;

// The standard reasons, from 100: a refusal any client can explain without knowing the proxy.
// Deployed peers rely on these numbers; a sender still fills in the detail fields, which a peer
// that predates a code reads.

/// The proxy credential has expired.
pub const EXPIRED_ERROR: u16 = 100;

/// The proxy credential is not valid yet.
pub const NOT_YET_VALID_ERROR: u16 = 101;

/// The proxy credential has been revoked.
pub const REVOKED_ERROR: u16 = 102;

/// The proxy could not connect to the target.
pub const TARGET_UNREACHABLE_ERROR: u16 = 103;

/// The proxy could not resolve the target's host name.
pub const DNS_RESOLUTION_FAILED_ERROR: u16 = 104;

/// The TLS handshake between the proxy and the target failed.
pub const TLS_HANDSHAKE_FAILED_ERROR: u16 = 105;

/// The codes each proxy defines for itself; a client that does not know the proxy reads one as a
/// general refusal.
pub const IMPLEMENTATION_SPECIFIC_ERRORS: RangeInclusive<u16> = 0x4000..=0x7fff;

/// TLS alert `bad_certificate`: the guest's certificate is not the pinned one.
pub const TLS_ALERT_BAD_CERTIFICATE: u8 = 42;

/// TLS alert `handshake_failure`.
pub const TLS_ALERT_HANDSHAKE_FAILURE: u8 = 40;

/// TLS alert `decrypt_error`: a handshake signature did not verify.
pub const TLS_ALERT_DECRYPT_ERROR: u8 = 51;

/// TLS alert `protocol_version`.
pub const TLS_ALERT_PROTOCOL_VERSION: u8 = 70;

/// TLS alert `internal_error`.
pub const TLS_ALERT_INTERNAL_ERROR: u8 = 80;

const PDU: &str = "an RDCleanPath PDU";
const REQUEST: &str = "an RDCleanPath request";
const RESPONSE: &str = "an RDCleanPath response";

/// An RDCleanPath error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CleanPathError {
    /// [`GENERAL_ERROR`], [`NEGOTIATION_ERROR`] or a standard reason such as
    /// [`TARGET_UNREACHABLE_ERROR`]. An open value: a code a reader does not know is a general
    /// refusal.
    pub error_code: u16,
    /// The HTTP status of the refusal, where one stands for it.
    pub http_status_code: Option<u16>,
    /// The socket error, where one stands for it.
    pub wsa_last_error: Option<u16>,
    /// The TLS alert, where one stands for it.
    pub tls_alert_code: Option<u8>,
}

impl CleanPathError {
    /// A general refusal.
    pub const fn general() -> Self {
        CleanPathError {
            error_code: GENERAL_ERROR,
            http_status_code: None,
            wsa_last_error: None,
            tls_alert_code: None,
        }
    }

    /// A refusal an HTTP status stands for.
    pub const fn http(status: u16) -> Self {
        CleanPathError {
            http_status_code: Some(status),
            ..CleanPathError::general()
        }
    }

    /// A refusal a TLS alert stands for.
    pub const fn tls(alert: u8) -> Self {
        CleanPathError {
            tls_alert_code: Some(alert),
            ..CleanPathError::general()
        }
    }

    /// A refused RDP negotiation.
    pub const fn negotiation() -> Self {
        CleanPathError {
            error_code: NEGOTIATION_ERROR,
            ..CleanPathError::general()
        }
    }

    /// The same refusal under another code, such as a standard reason; the detail fields stay.
    pub const fn with_code(self, error_code: u16) -> Self {
        CleanPathError { error_code, ..self }
    }

    fn encode(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(24);
        push_explicit_integer(&mut body, 0, u64::from(self.error_code));
        if let Some(status) = self.http_status_code {
            push_explicit_integer(&mut body, 1, u64::from(status));
        }
        if let Some(error) = self.wsa_last_error {
            push_explicit_integer(&mut body, 2, u64::from(error));
        }
        if let Some(alert) = self.tls_alert_code {
            push_explicit_integer(&mut body, 3, u64::from(alert));
        }
        body
    }

    fn decode(content: &[u8]) -> Result<Self> {
        let mut fields = Fields::new(content);
        let mut error = CleanPathError::general();
        let mut code = None;
        while let Some((number, value)) = fields.next()? {
            let integer = Reader::single(value, INTEGER)?;
            match number {
                0 => code = Some(narrow16(read_integer(integer, u64::from(u16::MAX))?)),
                1 => {
                    error.http_status_code =
                        Some(narrow16(read_integer(integer, u64::from(u16::MAX))?))
                }
                2 => {
                    error.wsa_last_error =
                        Some(narrow16(read_integer(integer, u64::from(u16::MAX))?))
                }
                3 => {
                    error.tls_alert_code = Some(narrow8(read_integer(integer, u64::from(u8::MAX))?))
                }
                other => {
                    return MalformedSnafu {
                        what: PDU,
                        reason: format!("its error has an unknown field [{other}]"),
                    }
                    .fail();
                }
            }
        }
        error.error_code = code.ok_or_else(|| {
            MissingFieldSnafu {
                what: PDU,
                field: "an error code",
            }
            .build()
        })?;
        Ok(error)
    }
}

fn narrow16(value: u64) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

fn narrow8(value: u64) -> u8 {
    u8::try_from(value).unwrap_or(u8::MAX)
}

/// The fields of a DER sequence of explicitly tagged fields, in strictly ascending order.
struct Fields<'a> {
    reader: Reader<'a>,
    last: Option<u8>,
}

impl<'a> Fields<'a> {
    fn new(content: &'a [u8]) -> Self {
        Fields {
            reader: Reader::new(content),
            last: None,
        }
    }

    fn next(&mut self) -> Result<Option<(u8, &'a [u8])>> {
        if self.reader.is_empty() {
            return Ok(None);
        }
        let (tag, value) = self.reader.next()?;
        let Some(number) = context_number(tag) else {
            return MalformedSnafu {
                what: PDU,
                reason: format!("a field has tag {tag:#04x}, not an explicit context tag"),
            }
            .fail();
        };
        ensure!(
            self.last.is_none_or(|last| number > last),
            MalformedSnafu {
                what: PDU,
                reason: "its fields are not in ascending order",
            }
        );
        self.last = Some(number);
        Ok(Some((number, value)))
    }
}

/// Every field of an RDCleanPath PDU, as the wire carries it. [`CleanPathRequest`] and
/// [`CleanPathAnswer`] are the shapes each direction admits.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CleanPathPdu {
    pub version: u64,
    pub error: Option<CleanPathError>,
    pub destination: Option<String>,
    /// A secret: it holds a ticket.
    pub proxy_auth: Option<Secret>,
    pub server_auth: Option<String>,
    pub preconnection_blob: Option<String>,
    pub x224_connection_pdu: Option<Vec<u8>>,
    pub server_cert_chain: Option<Vec<Vec<u8>>>,
    pub server_addr: Option<String>,
}

impl fmt::Debug for CleanPathPdu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CleanPathPdu")
            .field("version", &self.version)
            .field("error", &self.error)
            .field("destination", &self.destination)
            .field("proxy_auth", &self.proxy_auth)
            .field(
                "server_auth",
                &self.server_auth.as_ref().map(|_| "<redacted>"),
            )
            .field(
                "preconnection_blob",
                &self.preconnection_blob.as_ref().map(String::len),
            )
            .field(
                "x224_connection_pdu",
                &self.x224_connection_pdu.as_ref().map(Vec::len),
            )
            .field(
                "server_cert_chain",
                &self.server_cert_chain.as_ref().map(Vec::len),
            )
            .field("server_addr", &self.server_addr)
            .finish()
    }
}

impl CleanPathPdu {
    /// The PDU's DER bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut body = Vec::with_capacity(256);
        push_explicit_integer(&mut body, 0, self.version);
        if let Some(error) = &self.error {
            push_explicit(&mut body, 1, SEQUENCE, &error.encode());
        }
        let texts: [(u8, Option<&str>); 4] = [
            (2, self.destination.as_deref()),
            (3, self.proxy_auth.as_ref().map(Secret::expose)),
            (4, self.server_auth.as_deref()),
            (5, self.preconnection_blob.as_deref()),
        ];
        for (number, text) in texts {
            if let Some(text) = text {
                push_explicit(&mut body, number, UTF8_STRING, text.as_bytes());
            }
        }
        if let Some(x224) = &self.x224_connection_pdu {
            push_explicit(&mut body, 6, OCTET_STRING, x224);
        }
        if let Some(chain) = &self.server_cert_chain {
            let mut certificates = Vec::with_capacity(chain.iter().map(|c| c.len() + 4).sum());
            for certificate in chain {
                push_tlv(&mut certificates, OCTET_STRING, certificate);
            }
            push_explicit(&mut body, 7, SEQUENCE, &certificates);
        }
        if let Some(address) = &self.server_addr {
            push_explicit(&mut body, 9, UTF8_STRING, address.as_bytes());
        }
        let mut out = Vec::with_capacity(body.len() + 6);
        push_tlv(&mut out, SEQUENCE, &body);
        out
    }

    /// Decodes a PDU of at most `limit` bytes: one DER sequence and nothing after it, its fields
    /// known and in order, its version 1 (IronRDP's readers detect a PDU by its version 1 and
    /// refuse any other).
    pub fn decode(bytes: &[u8], limit: usize) -> Result<Self> {
        ensure!(
            bytes.len() <= limit,
            TooLargeSnafu {
                what: PDU,
                limit,
                actual: bytes.len(),
            }
        );
        let mut outer = Reader::new(bytes);
        let (tag, content) = outer.next()?;
        ensure!(
            tag == SEQUENCE,
            MalformedSnafu {
                what: PDU,
                reason: "it is not a sequence",
            }
        );
        ensure!(
            outer.is_empty(),
            MalformedSnafu {
                what: PDU,
                reason: "bytes follow the sequence",
            }
        );
        let mut fields = Fields::new(content);
        let mut pdu = CleanPathPdu::default();
        let mut version = None;
        while let Some((number, value)) = fields.next()? {
            match number {
                0 => version = Some(read_integer(Reader::single(value, INTEGER)?, u64::MAX)?),
                1 => pdu.error = Some(CleanPathError::decode(Reader::single(value, SEQUENCE)?)?),
                2 => pdu.destination = Some(read_utf8(Reader::single(value, UTF8_STRING)?)?),
                3 => {
                    pdu.proxy_auth =
                        Some(Secret::new(read_utf8(Reader::single(value, UTF8_STRING)?)?))
                }
                4 => pdu.server_auth = Some(read_utf8(Reader::single(value, UTF8_STRING)?)?),
                5 => pdu.preconnection_blob = Some(read_utf8(Reader::single(value, UTF8_STRING)?)?),
                6 => pdu.x224_connection_pdu = Some(Reader::single(value, OCTET_STRING)?.to_vec()),
                7 => {
                    let mut certificates = Reader::new(Reader::single(value, SEQUENCE)?);
                    let mut chain = Vec::new();
                    while !certificates.is_empty() {
                        let (tag, certificate) = certificates.next()?;
                        ensure!(
                            tag == OCTET_STRING,
                            MalformedSnafu {
                                what: PDU,
                                reason: "a certificate of the chain is not an octet string",
                            }
                        );
                        chain.push(certificate.to_vec());
                    }
                    pdu.server_cert_chain = Some(chain);
                }
                9 => pdu.server_addr = Some(read_utf8(Reader::single(value, UTF8_STRING)?)?),
                other => {
                    return MalformedSnafu {
                        what: PDU,
                        reason: format!("it has an unknown field [{other}]"),
                    }
                    .fail();
                }
            }
        }
        let version = version.ok_or_else(|| {
            MissingFieldSnafu {
                what: PDU,
                field: "a version",
            }
            .build()
        })?;
        ensure!(version == RDCLEANPATH_VERSION_1, VersionSnafu { version });
        pdu.version = version;
        Ok(pdu)
    }
}

/// A browser's first frame: the destination, the gateway's access and the X.224 connection
/// request, and nothing else.
#[derive(Clone, PartialEq, Eq)]
pub struct CleanPathRequest {
    /// The destination the browser names; the gateway admits only [`RDP_DESTINATION`].
    pub destination: String,
    /// The JSON of a [`DesktopProxyAccess`]; a secret.
    pub proxy_auth: Secret,
    /// The X.224 connection request, 11 to 4,096 bytes.
    pub x224_connection_request: Vec<u8>,
}

impl fmt::Debug for CleanPathRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CleanPathRequest")
            .field("destination", &self.destination)
            .field("proxy_auth", &self.proxy_auth)
            .field(
                "x224_connection_request",
                &self.x224_connection_request.len(),
            )
            .finish()
    }
}

fn check_x224(what: &'static str, x224: &[u8]) -> Result<()> {
    ensure!(
        X224_REQUEST_BYTES.contains(&x224.len()),
        OutOfBoundsSnafu {
            what,
            reason: format!(
                "its X.224 connection request is {} bytes, outside {} to {}",
                x224.len(),
                X224_REQUEST_BYTES.start(),
                X224_REQUEST_BYTES.end()
            ),
        }
    );
    Ok(())
}

impl CleanPathRequest {
    /// The first frame that opens the desktop `access` names, with the RDP client's X.224
    /// connection request.
    pub fn new(access: &DesktopProxyAccess, x224_connection_request: Vec<u8>) -> Result<Self> {
        check_x224(REQUEST, &x224_connection_request)?;
        let request = CleanPathRequest {
            destination: RDP_DESTINATION.to_string(),
            proxy_auth: access.encode()?,
            x224_connection_request,
        };
        let size = request.encode().len();
        ensure!(
            size <= MAX_FIRST_FRAME_BYTES,
            TooLargeSnafu {
                what: REQUEST,
                limit: MAX_FIRST_FRAME_BYTES,
                actual: size,
            }
        );
        Ok(request)
    }

    /// The frame's DER bytes.
    pub fn encode(&self) -> Vec<u8> {
        CleanPathPdu {
            version: RDCLEANPATH_VERSION_1,
            destination: Some(self.destination.clone()),
            proxy_auth: Some(self.proxy_auth.clone()),
            x224_connection_pdu: Some(self.x224_connection_request.clone()),
            ..CleanPathPdu::default()
        }
        .encode()
    }

    /// Decodes a first frame: at most 16 KiB, version 1, a destination, an access and an X.224
    /// request of 11 to 4,096 bytes; an error, server authentication, a preconnection blob, a
    /// certificate chain or a server address is refused.
    pub fn decode(frame: &[u8]) -> Result<Self> {
        let pdu = CleanPathPdu::decode(frame, MAX_FIRST_FRAME_BYTES)?;
        let forbidden = [
            ("an error", pdu.error.is_some()),
            ("server authentication", pdu.server_auth.is_some()),
            ("a preconnection blob", pdu.preconnection_blob.is_some()),
            ("a certificate chain", pdu.server_cert_chain.is_some()),
            ("a server address", pdu.server_addr.is_some()),
        ];
        for (field, present) in forbidden {
            ensure!(
                !present,
                ForbiddenFieldSnafu {
                    what: REQUEST,
                    field
                }
            );
        }
        let missing = |field| {
            MissingFieldSnafu {
                what: REQUEST,
                field,
            }
            .build()
        };
        let CleanPathPdu {
            destination,
            proxy_auth,
            x224_connection_pdu,
            ..
        } = pdu;
        let destination = destination.ok_or_else(|| missing("a destination"))?;
        let proxy_auth = proxy_auth.ok_or_else(|| missing("a proxy authorization"))?;
        let x224_connection_request =
            x224_connection_pdu.ok_or_else(|| missing("an X.224 connection request"))?;
        check_x224(REQUEST, &x224_connection_request)?;
        Ok(CleanPathRequest {
            destination,
            proxy_auth,
            x224_connection_request,
        })
    }

    /// The access the frame's proxy authorization carries.
    pub fn access(&self) -> Result<DesktopProxyAccess> {
        DesktopProxyAccess::decode(self.proxy_auth.expose())
    }
}

/// The gateway's answer to a first frame, once the guest's TLS is up: the X.224 connection
/// confirm, the guest's certificate chain (its own certificate first) and an address.
#[derive(Clone, PartialEq, Eq)]
pub struct CleanPathResponse {
    pub x224_connection_response: Vec<u8>,
    pub server_cert_chain: Vec<Vec<u8>>,
    pub server_addr: String,
}

impl fmt::Debug for CleanPathResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CleanPathResponse")
            .field(
                "x224_connection_response",
                &self.x224_connection_response.len(),
            )
            .field("server_cert_chain", &self.server_cert_chain.len())
            .field("server_addr", &self.server_addr)
            .finish()
    }
}

impl CleanPathResponse {
    /// The guest's own certificate: the first of the chain.
    pub fn leaf(&self) -> Option<&[u8]> {
        self.server_cert_chain.first().map(Vec::as_slice)
    }

    /// Whether the guest's own certificate is the pinned one.
    pub fn matches(&self, pin: &CertificatePin) -> bool {
        self.leaf().is_some_and(|leaf| pin.matches(leaf))
    }
}

/// What the gateway answers a first frame with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CleanPathAnswer {
    /// The guest's TLS is up; the relay follows.
    Response(CleanPathResponse),
    /// The guest's X.224 connection confirm refused the negotiation (an RDP negotiation failure,
    /// or a protocol without network-level authentication): a [`NEGOTIATION_ERROR`] carrying the
    /// confirm, so the RDP client can say why.
    NegotiationRefused {
        /// The guest's X.224 connection confirm.
        x224_connection_response: Vec<u8>,
    },
    /// The gateway refused before the negotiation completed.
    Error(CleanPathError),
}

impl CleanPathAnswer {
    /// The answer's DER bytes.
    pub fn encode(&self) -> Vec<u8> {
        let pdu = match self {
            CleanPathAnswer::Response(response) => CleanPathPdu {
                version: RDCLEANPATH_VERSION_1,
                x224_connection_pdu: Some(response.x224_connection_response.clone()),
                server_cert_chain: Some(response.server_cert_chain.clone()),
                server_addr: Some(response.server_addr.clone()),
                ..CleanPathPdu::default()
            },
            CleanPathAnswer::NegotiationRefused {
                x224_connection_response,
            } => CleanPathPdu {
                version: RDCLEANPATH_VERSION_1,
                error: Some(CleanPathError::negotiation()),
                x224_connection_pdu: Some(x224_connection_response.clone()),
                ..CleanPathPdu::default()
            },
            CleanPathAnswer::Error(error) => CleanPathPdu {
                version: RDCLEANPATH_VERSION_1,
                error: Some(*error),
                ..CleanPathPdu::default()
            },
        };
        pdu.encode()
    }

    /// Decodes the gateway's answer: at most one WebSocket message, version 1. An error wins over
    /// any other field: a [`NEGOTIATION_ERROR`] with an X.224 confirm is a refused negotiation,
    /// and any other error is read as is, an X.224 field beside it ignored. A response has its
    /// X.224 confirm, a chain of at least one certificate and an address, and none of a request's
    /// fields.
    pub fn decode(frame: &[u8]) -> Result<Self> {
        let pdu = CleanPathPdu::decode(frame, MAX_SOCKET_MESSAGE_BYTES)?;
        if let Some(error) = pdu.error {
            return Ok(match pdu.x224_connection_pdu {
                Some(x224_connection_response) if error.error_code == NEGOTIATION_ERROR => {
                    CleanPathAnswer::NegotiationRefused {
                        x224_connection_response,
                    }
                }
                _ => CleanPathAnswer::Error(error),
            });
        }
        let forbidden = [
            ("a destination", pdu.destination.is_some()),
            ("a proxy authorization", pdu.proxy_auth.is_some()),
            ("server authentication", pdu.server_auth.is_some()),
            ("a preconnection blob", pdu.preconnection_blob.is_some()),
        ];
        for (field, present) in forbidden {
            ensure!(
                !present,
                ForbiddenFieldSnafu {
                    what: RESPONSE,
                    field
                }
            );
        }
        let missing = |field| {
            MissingFieldSnafu {
                what: RESPONSE,
                field,
            }
            .build()
        };
        let CleanPathPdu {
            x224_connection_pdu,
            server_cert_chain,
            server_addr,
            ..
        } = pdu;
        let x224_connection_response =
            x224_connection_pdu.ok_or_else(|| missing("an X.224 connection confirm"))?;
        let server_cert_chain = server_cert_chain.ok_or_else(|| missing("a certificate chain"))?;
        ensure!(
            !server_cert_chain.is_empty(),
            MissingFieldSnafu {
                what: RESPONSE,
                field: "the guest's certificate",
            }
        );
        let server_addr = server_addr.ok_or_else(|| missing("a server address"))?;
        Ok(CleanPathAnswer::Response(CleanPathResponse {
            x224_connection_response,
            server_cert_chain,
            server_addr,
        }))
    }
}

#[cfg(test)]
#[path = "cleanpath.test.rs"]
mod tests;

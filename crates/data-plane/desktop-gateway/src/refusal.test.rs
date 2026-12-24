use std::collections::HashSet;

use agentrun_desktop_protocol::{
    GENERAL_ERROR, NEGOTIATION_ERROR, TARGET_UNREACHABLE_ERROR, TLS_HANDSHAKE_FAILED_ERROR,
};

use super::*;

const ALL: [Refusal; 17] = [
    Refusal::Admission,
    Refusal::SandboxSessions,
    Refusal::Origin,
    Refusal::FirstFrame,
    Refusal::BrowserLeft,
    Refusal::Destination,
    Refusal::Access,
    Refusal::OwnerEndpoint,
    Refusal::Owner,
    Refusal::OwnerUnreachable,
    Refusal::Timeout,
    Refusal::X224Request,
    Refusal::X224Response,
    Refusal::Guest,
    Refusal::CertificatePin,
    Refusal::TlsSignature,
    Refusal::Tls,
];

#[test]
fn every_category_has_its_own_name_and_label() {
    assert_eq!(ALL.len(), Refusal::CARDINALITY);
    let names: HashSet<&str> = ALL.iter().map(|r| r.as_str()).collect();
    assert_eq!(names.len(), ALL.len());
    for (index, refusal) in ALL.iter().enumerate() {
        assert_eq!(Refusal::value(index, 0), refusal.as_str());
    }
}

#[test]
fn each_refusal_answers_its_rdcleanpath_error() {
    assert_eq!(
        Refusal::OwnerEndpoint.answer(None).http_status_code,
        Some(403)
    );
    assert_eq!(Refusal::Access.answer(None).http_status_code, Some(400));
    assert_eq!(Refusal::Owner.answer(Some(401)).http_status_code, Some(401));
    assert_eq!(Refusal::Owner.answer(None).http_status_code, Some(502));
    assert_eq!(Refusal::Timeout.answer(None).http_status_code, Some(504));
    assert_eq!(
        Refusal::X224Response.answer(None).error_code,
        NEGOTIATION_ERROR
    );
    assert_eq!(
        Refusal::CertificatePin.answer(None).tls_alert_code,
        Some(42)
    );
    assert_eq!(Refusal::TlsSignature.answer(None).tls_alert_code, Some(51));
    assert_eq!(Refusal::Tls.answer(None).tls_alert_code, Some(40));
    for refusal in ALL {
        let answer = refusal.answer(Some(503));
        // Every refusal carries a detail a client that predates a standard reason reads.
        let detail = answer.http_status_code.is_some() || answer.tls_alert_code.is_some();
        match refusal {
            Refusal::OwnerUnreachable => {
                assert_eq!(answer.error_code, TARGET_UNREACHABLE_ERROR);
                assert_eq!(answer.http_status_code, Some(502));
            }
            Refusal::CertificatePin | Refusal::TlsSignature | Refusal::Tls => {
                assert_eq!(answer.error_code, TLS_HANDSHAKE_FAILED_ERROR);
                assert!(answer.tls_alert_code.is_some());
            }
            Refusal::X224Request | Refusal::X224Response => {
                assert_eq!(answer.error_code, NEGOTIATION_ERROR);
            }
            _ => assert_eq!(answer.error_code, GENERAL_ERROR, "{refusal:?}"),
        }
        assert!(
            detail || answer.error_code == NEGOTIATION_ERROR,
            "{refusal:?}"
        );
    }
}

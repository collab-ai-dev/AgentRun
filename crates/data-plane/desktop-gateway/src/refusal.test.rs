use std::collections::HashSet;

use agentrun_desktop_protocol::{GENERAL_ERROR, NEGOTIATION_ERROR};

use super::*;

const ALL: [Refusal; 15] = [
    Refusal::Admission,
    Refusal::Origin,
    Refusal::FirstFrame,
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
        assert!(answer.error_code == GENERAL_ERROR || answer.error_code == NEGOTIATION_ERROR);
    }
}

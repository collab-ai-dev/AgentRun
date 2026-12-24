use super::*;

use agentrun_error::DataPlaneCode;

use crate::error::ScopeMismatch;
use crate::issuer::{IssuedTicket, TicketIssuer};
use crate::key::KeyId;
use crate::text::B64U;
use crate::ticket::TicketKind;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
const NOW: i64 = 1_767_225_600;

fn sid() -> SandboxId {
    SandboxId::parse(SANDBOX).unwrap()
}

fn issuer(kid: &str, seed: u8) -> TicketIssuer {
    TicketIssuer::new(KeyId::parse(kid).unwrap(), &[seed; 32])
}

fn verifier(issuers: &[&TicketIssuer]) -> OfflineVerifier {
    let keys = KeySet::new(issuers.iter().map(|i| i.issuer_key())).unwrap();
    OfflineVerifier::new(keys, DEFAULT_CLOCK_SKEW_SECS)
}

fn connect(issuer: &TicketIssuer) -> IssuedTicket {
    issuer.issue_connect(sid(), NOW)
}

/// A token over `payload` exactly as given, signed with the seed `[seed; 32]`.
fn signed(payload: &str, seed: u8) -> String {
    let signing = ed25519_dalek::SigningKey::from_bytes(&[seed; 32]);
    let signature = ed25519_dalek::Signer::sign(&signing, payload.as_bytes());
    format!(
        "atk1.{}.{}",
        B64U.encode(payload.as_bytes()),
        B64U.encode(signature.to_bytes())
    )
}

/// Connect claims for the test sandbox in a spelling the issuer would not write.
fn loose_payload(padding: usize) -> String {
    format!(
        "{{ \"ver\": 1, \"kid\": \"k1\", \"profile\": \"connect\", \"tenant\": \"t0a1b2c3\",{} \
         \"sandbox_id\": \"{SANDBOX}\", \"iat\": {NOW}, \"exp\": {} }}",
        " ".repeat(padding),
        NOW + 60
    )
}

#[test]
fn a_ticket_that_passed_is_remembered_and_checked_again_for_expiry() {
    let k1 = issuer("k1", 1);
    let v = verifier(&[&k1]);
    let issued = connect(&k1);
    assert_eq!(v.cached_tickets(), 0);
    let first = v.verify(issued.token(), NOW).unwrap();
    assert_eq!(first, *issued.ticket());
    assert_eq!(v.cached_tickets(), 1);
    let again = v.verify(issued.token(), NOW + 1).unwrap();
    assert_eq!(again, first);
    assert_eq!(v.cached_tickets(), 1);

    // The remembered claims meet the expiry check against each request's own time.
    let exp = issued.expires_at();
    v.verify(issued.token(), exp + 30).unwrap();
    let late = v.verify(issued.token(), exp + 31).unwrap_err();
    assert!(matches!(late, TicketError::Expired { .. }), "{late:?}");
    assert_eq!(late.data_plane_code(), DataPlaneCode::CapabilityExpired);
}

/// Two profiles name a port: the table gives each back as what it was.
#[test]
fn a_remembered_ticket_keeps_its_profile() {
    let k1 = issuer("k1", 1);
    let v = verifier(&[&k1]);
    let raw = k1.issue_port(sid(), 3389, None, NOW).unwrap();
    let http = k1.issue_ingress(sid(), 3389, None, NOW).unwrap();
    for round in 0..3 {
        let raw = v.verify(raw.token(), NOW).unwrap();
        raw.authorize(&sid(), Access::PortStream(3389)).unwrap();
        assert!(raw.authorize(&sid(), Access::Ingress(3389)).is_err());
        let http = v.verify(http.token(), NOW).unwrap();
        http.authorize(&sid(), Access::Ingress(3389)).unwrap();
        assert!(http.authorize(&sid(), Access::PortStream(3389)).is_err());
        assert_eq!(v.cached_tickets(), 2, "round {round}");
    }
}

#[test]
fn an_expired_or_refused_ticket_is_not_remembered() {
    let k1 = issuer("k1", 1);
    let k2 = issuer("k2", 2);
    let v = verifier(&[&k1]);
    let issued = connect(&k1);
    assert!(v.verify(issued.token(), issued.expires_at() + 31).is_err());
    assert!(v.verify(connect(&k2).token(), NOW).is_err());
    assert!(v.verify("atk1.e30.AA", NOW).is_err());
    assert_eq!(v.cached_tickets(), 0);
}

#[test]
fn only_a_short_token_of_the_ticket_shape_gets_a_digest() {
    let k1 = issuer("k1", 1);
    let token = connect(&k1).into_token();
    assert!(cache_digest(token.as_bytes()).is_some());
    let long = "a".repeat(CACHEABLE_TOKEN_MAX_LEN);
    assert!(cache_digest(format!("atk1.{long}.AA").as_bytes()).is_none());
    assert!(cache_digest(b"atk1.e30").is_none());
    assert!(cache_digest(b"atk1.e30.AA.AA").is_none());
    assert!(cache_digest(b"atk2.e30.AA").is_none());

    // The longest ticket an issuer writes, a 128-character key ID on an ingress ticket with
    // extreme times, still fits the bound.
    let longest = issuer(&"k".repeat(128), 3).sign(
        TicketKind::Ingress {
            port: std::num::NonZeroU16::MAX,
        },
        sid(),
        i64::MIN,
        i64::MIN,
    );
    assert!(
        longest.token().len() <= CACHEABLE_TOKEN_MAX_LEN,
        "{}",
        longest.token().len()
    );
}

#[test]
fn a_long_token_verifies_without_the_table() {
    let k1 = issuer("k1", 1);
    let v = verifier(&[&k1]);
    let token = signed(&loose_payload(1_000), 1);
    assert!(token.len() > CACHEABLE_TOKEN_MAX_LEN);
    assert_eq!(v.verify(&token, NOW).unwrap().expires_at(), NOW + 60);
    assert_eq!(v.cached_tickets(), 0);
}

#[test]
fn the_payload_is_verified_as_received() {
    // Whitespace the issuer would not write: the bytes are never re-encoded.
    let k1 = issuer("k1", 1);
    let v = verifier(&[&k1]);
    let token = signed(&loose_payload(0), 1);
    let ticket = v.verify(&token, NOW).unwrap();
    assert_eq!(ticket.expires_at(), NOW + 60);
    assert_eq!(ticket.kid().as_str(), "k1");
    assert_eq!(v.cached_tickets(), 1);
}

#[test]
fn a_reload_with_the_same_keys_keeps_the_table() {
    let k1 = issuer("k1", 1);
    let k2 = issuer("k2", 2);
    let v = verifier(&[&k1, &k2]);
    let t1 = connect(&k1);
    let t2 = connect(&k2);
    v.verify(t1.token(), NOW).unwrap();
    v.verify(t2.token(), NOW).unwrap();
    assert_eq!(v.cached_tickets(), 2);

    // The same keys in another order, with another skew.
    let same = KeySet::new([k2.issuer_key(), k1.issuer_key()]).unwrap();
    let reloaded = v.reload(same, 0);
    assert_eq!(reloaded.cached_tickets(), 2);
    assert_eq!(reloaded.clock_skew_secs(), 0);
    assert_eq!(reloaded.verify(t1.token(), NOW).unwrap(), *t1.ticket());
    assert_eq!(reloaded.verify(t2.token(), NOW).unwrap(), *t2.ticket());
    // The new skew applies to remembered tickets at once.
    assert!(reloaded.verify(t1.token(), t1.expires_at() + 1).is_err());
    assert!(v.verify(t1.token(), t1.expires_at() + 1).is_ok());
}

#[test]
fn a_removed_key_is_refused_from_the_next_request() {
    let old = issuer("k1", 1);
    let new = issuer("k2", 2);
    let v = verifier(&[&old, &new]);
    let issued = connect(&old);
    v.verify(issued.token(), NOW).unwrap();
    assert_eq!(v.cached_tickets(), 1);

    // Rotation's last step: the old public half is removed.
    let rotated = v.reload(KeySet::new([new.issuer_key()]).unwrap(), 30);
    assert_eq!(rotated.cached_tickets(), 0);
    let refused = rotated.verify(issued.token(), NOW).unwrap_err();
    assert!(
        matches!(refused, TicketError::UnknownKey { .. }),
        "{refused:?}"
    );
    assert_eq!(refused.data_plane_code(), DataPlaneCode::InvalidCapability);
    rotated.verify(connect(&new).token(), NOW).unwrap();
}

#[test]
fn a_key_replaced_under_its_id_is_refused_from_the_next_request() {
    let revoked = issuer("k1", 1);
    let replacement = issuer("k1", 9);
    let v = verifier(&[&revoked]);
    let issued = connect(&revoked);
    v.verify(issued.token(), NOW).unwrap();

    let reloaded = v.reload(KeySet::new([replacement.issuer_key()]).unwrap(), 30);
    let refused = reloaded.verify(issued.token(), NOW).unwrap_err();
    assert!(
        matches!(refused, TicketError::BadSignature { .. }),
        "{refused:?}"
    );
    // The verifier before the reload, still serving requests in flight, keeps its own table.
    v.verify(issued.token(), NOW).unwrap();
}

#[test]
fn authorize_runs_every_step() {
    let k1 = issuer("k1", 1);
    let v = verifier(&[&k1]);
    let ingress = k1.issue_ingress(sid(), 8080, None, NOW).unwrap();
    let first = v
        .authorize(ingress.token(), NOW, &sid(), Access::Ingress(8080))
        .unwrap();
    assert_eq!(first.ticket.port(), Some(8080));
    assert!(!first.remembered);
    let again = v
        .authorize(ingress.token(), NOW, &sid(), Access::Ingress(8080))
        .unwrap();
    assert_eq!(again.ticket, first.ticket);
    assert!(again.remembered);
    let denied = v
        .authorize(ingress.token(), NOW, &sid(), Access::Ingress(80))
        .unwrap_err();
    assert_eq!(denied.scope_mismatch(), Some(ScopeMismatch::Port));
    assert_eq!(
        denied.data_plane_code(),
        DataPlaneCode::CapabilityScopeDenied
    );
    let late = NOW + 300 + 31;
    let expired = v
        .authorize(ingress.token(), late, &sid(), Access::Ingress(8080))
        .unwrap_err();
    assert_eq!(expired.data_plane_code(), DataPlaneCode::CapabilityExpired);
}

#[test]
fn the_signature_is_checked_after_the_claims_and_the_key() {
    let k1 = issuer("k1", 1);
    let v = verifier(&[&k1]);
    let token = connect(&k1).into_token();
    let (head, _) = token.rsplit_once('.').unwrap();
    // A signature of another length is refused at its own step.
    for signature in [
        B64U.encode([0u8; 63]),
        B64U.encode([0u8; 65]),
        String::new(),
    ] {
        let refused = v.verify(format!("{head}.{signature}"), NOW).unwrap_err();
        assert!(
            matches!(refused, TicketError::BadSignature { .. }),
            "{refused:?}"
        );
    }
    // An all-zero signature of the right length does not verify.
    let zeros = format!("{head}.{}", B64U.encode([0u8; 64]));
    assert!(matches!(
        v.verify(&zeros, NOW).unwrap_err(),
        TicketError::BadSignature { .. }
    ));
    // A part that is not base64url is refused before anything else is read.
    let padded = format!("{head}.{}=", "A".repeat(85));
    assert_eq!(
        v.verify(&padded, NOW).unwrap_err().malformation(),
        Some(Malformation::Encoding)
    );
}

#[test]
fn the_token_is_checked_in_order() {
    let v = verifier(&[&issuer("k1", 1)]);
    let oversize = format!("atk1.{}", "A".repeat(TOKEN_MAX_LEN));
    for (token, reason) in [
        (oversize.as_str(), Malformation::Oversize),
        ("", Malformation::Shape),
        ("atk1", Malformation::Shape),
        ("atk1.", Malformation::Shape),
        ("atk1.e30", Malformation::Shape),
        ("atk1.e30.AA.AA", Malformation::Shape),
        ("ATK1.e30.AA", Malformation::Shape),
        (" atk1.e30.AA", Malformation::Shape),
        ("atk2.e30.AA", Malformation::Shape),
        ("atk1.e30=.AA", Malformation::Encoding),
        ("atk1.e3+.AA", Malformation::Encoding),
        ("atk1.e30.A", Malformation::Encoding),
        ("atk1.e31.AA", Malformation::Encoding),
        ("atk1..AA", Malformation::Json),
        ("atk1.W10.AA", Malformation::Json),
    ] {
        let refused = v.verify(token, NOW).unwrap_err();
        assert_eq!(refused.malformation(), Some(reason), "{token:.40}");
        assert_eq!(refused.data_plane_code(), DataPlaneCode::InvalidCapability);
    }
    // `{}` is JSON with no claims version.
    assert!(matches!(
        v.verify("atk1.e30.AA", NOW).unwrap_err(),
        TicketError::UnsupportedVersion { .. }
    ));
    // Bytes that are not text at all.
    assert_eq!(
        v.verify([0xffu8, 0xfe, b'.'], NOW)
            .unwrap_err()
            .malformation(),
        Some(Malformation::Shape)
    );
}

#[test]
fn a_token_at_the_size_bound_is_read() {
    let v = verifier(&[&issuer("k1", 1)]);
    // Exactly 8 KiB: the length passes and the decoding is reached.
    let payload_len = TOKEN_MAX_LEN - "atk1.".len() - ".AA".len();
    let token = format!("atk1.{}.AA", "e".repeat(payload_len));
    assert_eq!(token.len(), TOKEN_MAX_LEN);
    let refused = v.verify(&token, NOW).unwrap_err();
    assert_ne!(refused.malformation(), Some(Malformation::Oversize));
}

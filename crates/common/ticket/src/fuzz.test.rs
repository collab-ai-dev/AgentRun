//! What a client of the public ingress may send as a ticket and as forwarded metadata, as hostile
//! text. Nothing panics, and nothing but an issuer's own bytes verifies.

use agentrun_identity::SandboxId;
use proptest::prelude::*;

use crate::forwarded::{
    DEFAULT_FORWARDED_MAX_AGE_SECS, ForwardedMetadata, ForwardedScheme, ForwardingKey,
    ForwardingKeys,
};
use crate::issuer::TicketIssuer;
use crate::key::{IssuerKey, KeyId, KeySet};
use crate::verifier::OfflineVerifier;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
const NOW: i64 = 1_767_225_600;

fn issuer() -> TicketIssuer {
    TicketIssuer::new(KeyId::parse("k1").unwrap(), &[1; 32])
}

/// `payload` in a token signed by the listed key: what a parser meets behind a good signature.
fn signed(payload: &[u8]) -> String {
    let signing = ed25519_dalek::SigningKey::from_bytes(&[1; 32]);
    let signature = ed25519_dalek::Signer::sign(&signing, payload);
    let text = |bytes: &[u8]| base64::Engine::encode(&crate::text::B64U, bytes);
    format!("atk1.{}.{}", text(payload), text(&signature.to_bytes()))
}

proptest! {
    #[test]
    fn only_an_issuer_s_own_ticket_verifies(
        damage in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..5),
        noise in prop::collection::vec(any::<u8>(), 0..600),
        now in prop_oneof![Just(NOW), any::<i64>()],
    ) {
        let issuer = issuer();
        let verifier = OfflineVerifier::new(KeySet::new([issuer.issuer_key()]).unwrap(), 5);
        let issued = issuer.issue_connect(SandboxId::parse(SANDBOX).unwrap(), NOW);
        prop_assert!(verifier.verify(issued.token(), NOW).is_ok());
        let _ = verifier.verify(issued.token(), now);
        let mut token = issued.token().as_bytes().to_vec();
        for (at, byte) in damage {
            let at = at.index(token.len());
            token[at] = byte;
        }
        if token != issued.token().as_bytes() {
            prop_assert!(verifier.verify(&token, NOW).is_err());
            prop_assert!(verifier.verify_uncached(&token, NOW).is_err());
        }
        prop_assert!(verifier.verify(&noise, now).is_err());
        prop_assert!(verifier.verify([b"atk1.", &noise[..]].concat(), now).is_err());
    }

    #[test]
    fn claims_of_any_shape_are_read_or_refused(
        damage in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..5),
        extra in "[ -~]{0,40}",
        noise in prop::collection::vec(any::<u8>(), 0..200),
        exp in any::<i64>(),
        iat in any::<i64>(),
        now in any::<i64>(),
    ) {
        let verifier = OfflineVerifier::new(KeySet::new([issuer().issuer_key()]).unwrap(), 5);
        let mut payload = format!(
            "{{\"ver\":1,\"kid\":\"k1\",\"profile\":\"connect\",\"tenant\":\"t0a1b2c3\",\
             \"sandbox_id\":\"{SANDBOX}\",\"iat\":{iat},\"exp\":{exp}{extra}}}"
        )
        .into_bytes();
        for (at, byte) in damage {
            let at = at.index(payload.len());
            payload[at] = byte;
        }
        for payload in [&payload, &noise] {
            if let Ok(ticket) = verifier.verify(signed(payload), now) {
                prop_assert!(!ticket.is_expired(now, 5));
            }
        }
    }

    #[test]
    fn forwarded_metadata_verifies_only_as_it_was_signed(
        at in any::<i64>(),
        now in any::<i64>(),
        path in any::<String>(),
        other in any::<String>(),
        signature in any::<String>(),
        port in any::<u16>(),
    ) {
        let key = ForwardingKey::new(&[3; 32]);
        let keys = ForwardingKeys::from(key.clone());
        let metadata = |path| ForwardedMetadata {
            at,
            client: "192.0.2.7",
            scheme: ForwardedScheme::Https,
            sandbox_id: SANDBOX,
            port,
            method: "GET",
            path,
            host: "",
            ticket: "atk1.a.b",
        };
        let sealed = metadata(&path).sign(&key);
        let age = DEFAULT_FORWARDED_MAX_AGE_SECS;
        prop_assert!(metadata(&path).verify(&keys, sealed.as_str(), at, age).is_ok());
        let fresh = now.abs_diff(at) <= u64::from(age);
        let read = metadata(&path).verify(&keys, sealed.as_str(), now, age);
        prop_assert_eq!(read.is_ok(), fresh);
        prop_assert!(metadata(&path).verify(&keys, &signature, at, age).is_err());
        if other != path {
            prop_assert!(metadata(&other).verify(&keys, sealed.as_str(), at, age).is_err());
        }
    }

    #[test]
    fn a_key_or_time_s_text_is_read_or_refused(text in prop_oneof![
        any::<String>(),
        "[A-Za-z0-9_-]{43}",
        "[A-Za-z0-9_\n -]{0,100}",
        "-?[0-9]{0,22}",
    ]) {
        if let Ok(kid) = KeyId::parse(&text) {
            prop_assert_eq!(kid.as_str(), &text);
        }
        if let Ok(at) = ForwardedMetadata::parse_at(&text) {
            prop_assert_eq!(at.to_string(), text.clone());
        }
        if let Ok(key) = IssuerKey::parse("k1", &text) {
            prop_assert_eq!(key.public_key_text(), text.clone());
        }
        let _ = ForwardingKeys::from_key_text(&text);
        let _ = ForwardedScheme::parse(&text);
    }
}

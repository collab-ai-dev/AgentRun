//! Tickets and forwarded metadata against the `tickets/` and `forwarded-metadata/` vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_identity::SandboxId;
use agentrun_ticket::{
    ForwardedError, ForwardedMetadata, ForwardedScheme, ForwardingKey, IssuerKey, KeyId, KeySet,
    Malformation, OfflineVerifier, Ticket, TicketError, TicketIssuer, TicketKind,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn load(name: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let doc: Value = serde_json::from_str(&text).unwrap();
    doc.as_array().unwrap().clone()
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_else(|| panic!("{key} in {v}"))
}

fn i(v: &Value, key: &str) -> i64 {
    v[key].as_i64().unwrap_or_else(|| panic!("{key} in {v}"))
}

/// The verifier a vector describes: its keys and its clock skew.
fn verifier(item: &Value) -> OfflineVerifier {
    let keys = item["keys"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(kid, public)| IssuerKey::parse(kid, public.as_str().unwrap()).unwrap());
    let skew = u32::try_from(item["skew_secs"].as_u64().unwrap()).unwrap();
    OfflineVerifier::new(KeySet::new(keys).unwrap(), skew)
}

/// The claims of a ticket as the vectors write them.
fn claims_json(t: &Ticket) -> Value {
    let mut doc = json!({
        "ver": 1,
        "kid": t.kid().as_str(),
        "profile": t.kind().profile(),
        "tenant": t.tenant().as_str(),
        "sandbox_id": t.sandbox_id().to_string(),
        "iat": t.issued_at(),
        "exp": t.expires_at(),
    });
    if let Some(port) = t.port() {
        doc["port"] = json!(port);
    }
    doc
}

/// The refusal each invalid vector expects, by its name: the reason as well as the code.
fn expected_refusal(name: &str, error: &TicketError) -> bool {
    match name {
        "another ver" => matches!(error, TicketError::UnsupportedVersion { .. }),
        "unknown kid" => matches!(error, TicketError::UnknownKey { .. }),
        "tenant not the sandbox's" => error.malformation() == Some(Malformation::Tenant),
        "port on a connect ticket" | "no port on a port ticket" => {
            error.malformation() == Some(Malformation::Port)
        }
        "unknown profile" => error.malformation() == Some(Malformation::Profile),
        "unknown claim" => error.malformation() == Some(Malformation::UnknownClaim),
        "kid outside its characters" => error.malformation() == Some(Malformation::KeyId),
        "flipped signature byte" | "signed by another key" | "another port under the signature" => {
            matches!(error, TicketError::BadSignature { .. })
        }
        "expired outside the skew" => matches!(error, TicketError::Expired { .. }),
        "oversize" => error.malformation() == Some(Malformation::Oversize),
        "wrong shape" => error.malformation() == Some(Malformation::Shape),
        _ => panic!("a vector this test does not know: {name}"),
    }
}

#[test]
fn valid_tickets_verify_to_their_claims() {
    let items = load("tickets/tickets.valid.json");
    assert!(!items.is_empty());
    for item in &items {
        let name = s(item, "name");
        let v = verifier(item);
        let now = i(item, "now");
        let expect = &item["expect"]["claims"];
        // Once through the full check, once from the table.
        for pass in ["full", "remembered"] {
            let ticket = v
                .verify(s(item, "token"), now)
                .unwrap_or_else(|e| panic!("{name} ({pass}): {e:?}"));
            assert_eq!(claims_json(&ticket), *expect, "{name} ({pass})");
        }
        assert_eq!(v.cached_tickets(), 1, "{name}");
        let uncached = v.verify_uncached(s(item, "token"), now).unwrap();
        assert_eq!(claims_json(&uncached), *expect, "{name}");
    }
}

#[test]
fn invalid_tickets_are_refused_with_their_code() {
    let items = load("tickets/tickets.invalid.json");
    assert!(!items.is_empty());
    for item in &items {
        let name = s(item, "name");
        let v = verifier(item);
        let now = i(item, "now");
        let code = s(&item["expect"], "refused");
        for pass in ["first", "second"] {
            let error = v
                .verify(s(item, "token"), now)
                .map(|t| panic!("{name} ({pass}) verified: {t:?}"))
                .unwrap_err();
            assert_eq!(error.data_plane_code().as_str(), code, "{name}: {error:?}");
            assert!(expected_refusal(name, &error), "{name}: {error:?}");
        }
        assert_eq!(
            v.cached_tickets(),
            0,
            "{name}: a refusal is never remembered"
        );
    }
}

#[test]
fn the_issuer_writes_the_valid_tokens_byte_for_byte() {
    // The vectors' signing seed; Ed25519 signatures are deterministic.
    let seed: [u8; 32] = Sha256::digest(b"agentrun-vector-ticket-seed-1").into();
    let issuer = TicketIssuer::new(KeyId::parse("k1").unwrap(), &seed);
    for item in load("tickets/tickets.valid.json") {
        assert!(item["keys"]["k1"].as_str().unwrap() == issuer.issuer_key().public_key_text());
        let claims = &item["expect"]["claims"];
        let port = || {
            let port = u16::try_from(claims["port"].as_u64().unwrap()).unwrap();
            std::num::NonZeroU16::new(port).unwrap()
        };
        let kind = match s(claims, "profile") {
            "connect" => TicketKind::Connect,
            "ingress" => TicketKind::Ingress { port: port() },
            "port" => TicketKind::Port { port: port() },
            other => panic!("profile {other}"),
        };
        let sandbox_id = SandboxId::parse(s(claims, "sandbox_id")).unwrap();
        let issued = issuer.sign(kind, sandbox_id, i(claims, "iat"), i(claims, "exp"));
        assert_eq!(issued.token(), s(&item, "token"), "{}", s(&item, "name"));
    }
}

fn forwarded<'a>(fields: &'a Value) -> ForwardedMetadata<'a> {
    ForwardedMetadata {
        at: ForwardedMetadata::parse_at(s(fields, "at")).unwrap(),
        client: s(fields, "client"),
        scheme: ForwardedScheme::parse(s(fields, "scheme")).unwrap(),
        sandbox_id: s(fields, "sandbox_id"),
        port: s(fields, "port").parse().unwrap(),
        method: s(fields, "method"),
        path: s(fields, "path"),
        host: s(fields, "host"),
        ticket: s(fields, "ticket"),
    }
}

fn forwarding_key(item: &Value) -> ForwardingKey {
    let key: [u8; 32] = hex::decode(s(item, "key")).unwrap().try_into().unwrap();
    ForwardingKey::new(&key)
}

fn open(item: &Value) -> Result<(), ForwardedError> {
    let max_age = u32::try_from(item["max_age_secs"].as_u64().unwrap()).unwrap();
    let keys = forwarding_key(item).into();
    forwarded(&item["fields"])
        .verify(&keys, s(item, "signature"), i(item, "now"), max_age)
        .map(|_| ())
}

#[test]
fn valid_forwarded_metadata_is_accepted() {
    let items = load("forwarded-metadata/forwarded.valid.json");
    assert!(!items.is_empty());
    for item in &items {
        let name = s(item, "name");
        assert_eq!(s(item, "expect"), "accepted", "{name}");
        open(item).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        // The proxy's side writes the same signature.
        let signature = forwarded(&item["fields"]).sign(&forwarding_key(item));
        assert_eq!(signature.as_str(), s(item, "signature"), "{name}");
    }
}

#[test]
fn invalid_forwarded_metadata_is_refused() {
    let items = load("forwarded-metadata/forwarded.invalid.json");
    assert!(!items.is_empty());
    for item in &items {
        let name = s(item, "name");
        assert_eq!(s(item, "expect"), "refused", "{name}");
        let error = open(item).map(|()| panic!("{name} accepted")).unwrap_err();
        let reason_matches = match name {
            "a field changed after signing" => matches!(error, ForwardedError::BadMac { .. }),
            "older than the bound" | "ahead of the bound" => {
                matches!(error, ForwardedError::OutOfTime { .. })
            }
            _ => panic!("a vector this test does not know: {name}"),
        };
        assert!(reason_matches, "{name}: {error:?}");
        assert_eq!(
            error.data_plane_code().as_str(),
            "invalid_ingress_request",
            "{name}"
        );
    }
}

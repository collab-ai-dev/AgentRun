use std::sync::Arc;

use agentrun_api::models::IngressTicketRequest;
use agentrun_error::{OperationKind, PublicCode};
use agentrun_identity::{SandboxId, TenantId};
use agentrun_ticket::{KeySet, OfflineVerifier};

use super::*;
use crate::clock::ManualClock;

/// A 32-byte seed as unpadded base64url.
const SEED: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
const NOW_MS: u64 = 1_800_000_000_000;

fn issuer() -> TicketIssue {
    TicketIssue::new(
        "k1",
        SEED,
        300,
        "https://ingress.example.test/",
        Arc::new(ManualClock::new(NOW_MS)),
    )
    .unwrap()
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001").unwrap()
}

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

#[test]
fn a_connect_ticket_verifies_and_lives_the_configured_time() {
    let issue = issuer();
    let ticket = issue.connect(tenant(), sandbox()).unwrap();
    assert_eq!(ticket.sandbox_id, sandbox().to_string());
    assert_eq!(ticket.expires_at_ms, NOW_MS + 300_000);
    let verifier = OfflineVerifier::new(KeySet::new([issue.issuer_key()]).unwrap(), 30);
    let claims = verifier
        .verify(&ticket.ticket, (NOW_MS / 1000) as i64)
        .unwrap();
    assert_eq!(claims.expires_at(), (NOW_MS / 1000) as i64 + 300);
}

#[test]
fn another_tenant_s_sandbox_is_absent() {
    let other = TenantId::parse("tenant02").unwrap();
    let refused = issuer().connect(other, sandbox()).unwrap_err();
    assert_eq!(
        refused.public_code(OperationKind::Other),
        PublicCode::NotFound
    );
    // Nor does a create sign one for it, whatever its node answered.
    assert!(issuer().first(other, sandbox()).is_err());
}

#[test]
fn an_ingress_ticket_names_its_url_and_port() {
    let issue = issuer();
    let ticket = issue
        .ingress(
            tenant(),
            sandbox(),
            &IngressTicketRequest {
                port: 8080,
                ttl_secs: Some(60),
            },
        )
        .unwrap();
    assert_eq!(ticket.expires_at_ms, NOW_MS + 60_000);
    assert!(ticket.url.starts_with(&format!(
        "https://ingress.example.test/sandbox/{}/8080/?cap=atk1.",
        sandbox()
    )));
    let default = issue
        .ingress(
            tenant(),
            sandbox(),
            &IngressTicketRequest {
                port: 1,
                ttl_secs: None,
            },
        )
        .unwrap();
    assert_eq!(default.expires_at_ms, NOW_MS + 300_000);
    for request in [
        IngressTicketRequest {
            port: 0,
            ttl_secs: None,
        },
        IngressTicketRequest {
            port: 70_000,
            ttl_secs: None,
        },
        IngressTicketRequest {
            port: 80,
            ttl_secs: Some(0),
        },
        IngressTicketRequest {
            port: 80,
            ttl_secs: Some(86_401),
        },
    ] {
        let refused = issue.ingress(tenant(), sandbox(), &request).unwrap_err();
        assert_eq!(
            refused.public_code(OperationKind::Other),
            PublicCode::InvalidRequest
        );
    }
}

#[test]
fn the_first_ticket_of_a_create() {
    let first = issuer().first(tenant(), sandbox()).unwrap();
    assert!(first.token.starts_with("atk1."));
    assert_eq!(first.expires_at_ms, NOW_MS + 300_000);
}

#[test]
fn a_bad_seed_or_key_id_is_refused() {
    let clock = Arc::new(ManualClock::new(0));
    assert!(TicketIssue::new("k1", "not-a-seed", 300, "https://x", clock.clone()).is_err());
    assert!(TicketIssue::new("bad kid!", SEED, 300, "https://x", clock).is_err());
}

/// Where the ingress serves browsers, a URL names a host of the sandbox's port, on the ingress's
/// own scheme and port.
#[test]
fn an_ingress_url_names_the_browser_domain_where_there_is_one() {
    let request = IngressTicketRequest {
        port: 8080,
        ttl_secs: None,
    };
    for (endpoint, before, after) in [
        ("https://ingress.example.test/", "https://", ""),
        ("https://ingress.example.test:8443", "https://", ":8443"),
        ("http://[::1]:9000", "http://", ":9000"),
    ] {
        let clock = Arc::new(ManualClock::new(NOW_MS));
        let issue = TicketIssue::new("k1", SEED, 300, endpoint, clock)
            .unwrap()
            .with_browser_domain(Some("apps.example.test"));
        let answer = issue.ingress(tenant(), sandbox(), &request).unwrap();
        assert_eq!(
            answer.url,
            format!(
                "{before}8080-{}.apps.example.test{after}/?cap={}",
                sandbox(),
                answer.ticket
            )
        );
    }
}

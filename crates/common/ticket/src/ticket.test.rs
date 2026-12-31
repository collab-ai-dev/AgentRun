use super::*;

use agentrun_identity::canon;
use serde_json::json;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
const OTHER: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6";

fn sandbox(text: &str) -> SandboxId {
    SandboxId::parse(text).unwrap()
}

fn port(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap()
}

fn ticket(kind: TicketKind, kid: &str, iat: i64, exp: i64) -> Ticket {
    Ticket::new(KeyId::parse(kid).unwrap(), kind, sandbox(SANDBOX), iat, exp)
}

#[test]
fn the_claims_are_canonical_json() {
    for (kind, kid, iat, exp) in [
        (TicketKind::Connect, "k1", 1_767_225_590, 1_767_225_890),
        (
            TicketKind::Ingress { port: port(8080) },
            "k1",
            1_767_225_590,
            1_767_229_200,
        ),
        (
            TicketKind::Ingress { port: port(65535) },
            "Key.2_x-",
            -5,
            i64::MAX,
        ),
        (TicketKind::Port { port: port(3389) }, "k1", 0, 28_800),
        (TicketKind::Connect, &"z".repeat(128), i64::MIN, 0),
    ] {
        let t = ticket(kind, kid, iat, exp);
        let mut doc = json!({
            "ver": 1,
            "kid": kid,
            "profile": kind.profile(),
            "tenant": "t0a1b2c3",
            "sandbox_id": SANDBOX,
            "iat": iat,
            "exp": exp,
        });
        if let Some(p) = kind.port() {
            doc["port"] = json!(p);
        }
        assert_eq!(t.canonical_claims(), canon(&doc).unwrap(), "{doc}");
    }
}

#[test]
fn a_connect_ticket_covers_every_connect_operation_of_its_sandbox() {
    let t = ticket(TicketKind::Connect, "k1", 0, 300);
    for access in [
        Access::Agent,
        Access::PortStream(22),
        Access::PortStream(8080),
        Access::Screen,
        Access::Pointer,
        Access::Accessibility,
    ] {
        t.authorize(&sandbox(SANDBOX), access).unwrap();
    }
    let refused = t.authorize(&sandbox(SANDBOX), Access::Ingress(8080));
    assert_eq!(
        refused.unwrap_err().scope_mismatch(),
        Some(ScopeMismatch::Profile)
    );
    let refused = t.authorize(&sandbox(OTHER), Access::Agent).unwrap_err();
    assert_eq!(refused.scope_mismatch(), Some(ScopeMismatch::Sandbox));
    assert_eq!(
        refused.data_plane_code(),
        agentrun_error::DataPlaneCode::CapabilityScopeDenied
    );
}

#[test]
fn an_ingress_ticket_covers_one_port_through_the_ingress() {
    let t = ticket(TicketKind::Ingress { port: port(8080) }, "k1", 0, 300);
    t.authorize(&sandbox(SANDBOX), Access::Ingress(8080))
        .unwrap();
    let mismatch = |sid: &str, access| {
        t.authorize(&sandbox(sid), access)
            .unwrap_err()
            .scope_mismatch()
    };
    assert_eq!(
        mismatch(SANDBOX, Access::Ingress(8081)),
        Some(ScopeMismatch::Port)
    );
    for access in [
        Access::Agent,
        Access::PortStream(8080),
        Access::Screen,
        Access::Pointer,
        Access::Accessibility,
    ] {
        assert_eq!(mismatch(SANDBOX, access), Some(ScopeMismatch::Profile));
    }
    assert_eq!(
        mismatch(OTHER, Access::Ingress(8080)),
        Some(ScopeMismatch::Sandbox)
    );
}

/// What a browser holds opens one port and not the agent, whose commands run as the system.
#[test]
fn a_port_ticket_covers_a_stream_to_one_port_and_nothing_else() {
    let t = ticket(TicketKind::Port { port: port(3389) }, "k1", 0, 300);
    t.authorize(&sandbox(SANDBOX), Access::PortStream(3389))
        .unwrap();
    let mismatch = |sid: &str, access| {
        t.authorize(&sandbox(sid), access)
            .unwrap_err()
            .scope_mismatch()
    };
    assert_eq!(
        mismatch(SANDBOX, Access::PortStream(22)),
        Some(ScopeMismatch::Port)
    );
    for access in [
        Access::Agent,
        Access::Screen,
        Access::Pointer,
        Access::Accessibility,
        Access::Ingress(3389),
    ] {
        assert_eq!(mismatch(SANDBOX, access), Some(ScopeMismatch::Profile));
    }
    assert_eq!(
        mismatch(OTHER, Access::PortStream(3389)),
        Some(ScopeMismatch::Sandbox)
    );
}

#[test]
fn expiry_counts_the_skew_and_iat_refuses_nothing() {
    // Issued in the future: the issue time is for audit only.
    let t = ticket(TicketKind::Connect, "k1", 10_000, 1_000);
    assert!(!t.is_expired(1_000, 0));
    assert!(t.is_expired(1_001, 0));
    assert!(!t.is_expired(1_030, 30));
    assert!(t.is_expired(1_031, 30));
    let far = ticket(TicketKind::Connect, "k1", 0, i64::MAX);
    assert!(!far.is_expired(i64::MAX, u32::MAX));
    let past = ticket(TicketKind::Connect, "k1", 0, i64::MIN);
    assert!(past.is_expired(i64::MIN + i64::from(u32::MAX) + 1, u32::MAX));
}

#[test]
fn the_remaining_lifetime_stops_at_zero() {
    let t = ticket(TicketKind::Connect, "k1", 0, 300);
    assert_eq!(t.remaining_secs(0), 300);
    assert_eq!(t.remaining_secs(299), 1);
    assert_eq!(t.remaining_secs(300), 0);
    assert_eq!(t.remaining_secs(10_000), 0);
    assert_eq!(t.tenant().as_str(), "t0a1b2c3");
    assert_eq!(t.port(), None);
    assert_eq!(
        ticket(TicketKind::Ingress { port: port(1) }, "k1", 0, 1).port(),
        Some(1)
    );
}

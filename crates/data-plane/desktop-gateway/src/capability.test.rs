use agentrun_desktop_protocol::{CertificatePin, DesktopProxyAccess, Secret};

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";

fn owners() -> OwnerEndpoints {
    OwnerEndpoints::parse(&["https://node-1.example:8443", "http://127.0.0.1:8443/"]).unwrap()
}

fn access(endpoint: &str, ticket: &str) -> DesktopProxyAccess {
    DesktopProxyAccess {
        sandbox_id: SANDBOX.to_string(),
        data_plane_endpoint: endpoint.to_string(),
        connect_ticket: Secret::new(ticket),
        certificate_sha256: CertificatePin::of_certificate(b"leaf"),
    }
}

#[test]
fn the_configured_endpoints_are_the_only_ones_admitted() {
    let owners = owners();
    assert_eq!(owners.len(), 2);
    assert!(!owners.is_empty());
    assert!(owners.find("https://node-1.example:8443").is_some());
    // The same endpoint in another spelling.
    assert!(owners.find("http://127.0.0.1:8443").is_some());
    assert!(owners.find("https://node-2.example:8443").is_none());
    assert!(owners.find("http://node-1.example:8443").is_none());
    assert!(owners.find("not a url").is_none());
    assert!(OwnerEndpoints::parse::<&str>(&[]).is_err());
    assert!(OwnerEndpoints::parse(&["ftp://node"]).is_err());
}

#[test]
fn an_access_becomes_a_capability() {
    let capability =
        PortCapability::admit(access("https://node-1.example:8443", "atk1.p.s"), &owners())
            .unwrap();
    assert_eq!(capability.sandbox_id.to_string(), SANDBOX);
    assert_eq!(capability.endpoint.authority(), "node-1.example:8443");
    assert_eq!(capability.ticket.expose(), "atk1.p.s");
    assert_eq!(capability.pin, CertificatePin::of_certificate(b"leaf"));
    assert!(!format!("{capability:?}").contains("atk1"));
}

#[test]
fn an_access_is_refused_for_its_endpoint_sandbox_or_ticket() {
    let owners = owners();
    assert_eq!(
        PortCapability::admit(access("https://elsewhere:8443", "atk1.p.s"), &owners).unwrap_err(),
        Refusal::OwnerEndpoint
    );
    let mut bad_sandbox = access("https://node-1.example:8443", "atk1.p.s");
    bad_sandbox.sandbox_id = "sbx".to_string();
    assert_eq!(
        PortCapability::admit(bad_sandbox, &owners).unwrap_err(),
        Refusal::Access
    );
    let long = format!("atk1.{}", "a".repeat(MAX_TICKET_BYTES));
    for ticket in [
        "",
        "atk1.",
        "atk2.p.s",
        "atk1.p s",
        "atk1.p\r\nx: y",
        long.as_str(),
    ] {
        assert_eq!(
            PortCapability::admit(access("https://node-1.example:8443", ticket), &owners)
                .unwrap_err(),
            Refusal::Access,
            "{ticket:?}"
        );
    }
}

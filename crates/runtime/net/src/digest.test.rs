use agentrun_network_policy::{InspectionProfile, PolicyDigest};

use super::*;

fn d(text: &[u8]) -> PolicyDigest {
    PolicyDigest::of(text)
}

#[test]
fn the_composition_digest_sorts_deduplicates_and_tells_grants_apart() {
    let (a, b) = (d(b"a"), d(b"b"));
    assert_eq!(
        composition_digest(&[a, b], None),
        composition_digest(&[b, a, b], None)
    );
    // No grants list and an empty grants list are different compositions.
    assert_ne!(
        composition_digest(&[a], None),
        composition_digest(&[a], Some(&[]))
    );
    assert_ne!(
        composition_digest(&[a], Some(&[b])),
        composition_digest(&[a, b], None)
    );
}

#[test]
fn the_effective_digest_names_profile_deny_set_and_servers() {
    let composition = composition_digest(&[d(b"a")], None);
    let deny = [7u8; 32];
    let base = effective_digest(&composition, InspectionProfile::Packet, &deny, None);
    assert_ne!(
        base,
        effective_digest(&composition, InspectionProfile::HttpTlsSni, &deny, None)
    );
    assert_ne!(
        base,
        effective_digest(&composition, InspectionProfile::Packet, &[8u8; 32], None)
    );
    let servers = DnsServers::new(vec!["9.9.9.9:53".parse().unwrap()]).unwrap();
    assert_ne!(
        base,
        effective_digest(
            &composition,
            InspectionProfile::Packet,
            &deny,
            Some(&servers)
        )
    );
    assert_eq!(digest_hex(&base).len(), 64);
}

#[test]
fn dns_servers_are_bounded_and_encoded_in_order() {
    assert!(DnsServers::new(vec![]).is_err());
    let one: std::net::SocketAddr = "9.9.9.9:53".parse().unwrap();
    assert!(DnsServers::new(vec![one, one]).is_err());
    let mapped: std::net::SocketAddr = "[::ffff:9.9.9.9]:53".parse().unwrap();
    assert!(DnsServers::new(vec![one, mapped]).is_err());
    assert_eq!(DnsServers::new(vec![mapped]).unwrap().servers(), [one]);
    let four = (1..=4)
        .map(|i| format!("9.9.9.{i}:53").parse().unwrap())
        .collect();
    assert!(DnsServers::new(four).is_err());
    for no_server in ["0.0.0.0:53", "[::]:53", "[::ffff:0.0.0.0]:53", "9.9.9.9:0"] {
        assert!(DnsServers::new(vec![no_server.parse().unwrap()]).is_err());
    }
    let servers = DnsServers::new(vec![one, "[2620:fe::fe]:5353".parse().unwrap()]).unwrap();
    let bytes = servers.canonical_bytes();
    assert_eq!(&bytes[..5], &[1, 0, 0, 0, 2]);
    assert_eq!(&bytes[5..12], &[4, 9, 9, 9, 9, 0, 53]);
    assert_eq!(bytes[12], 6);
    assert_eq!(&bytes[29..31], &5353u16.to_be_bytes());
    assert_eq!(bytes.len(), 31);
}

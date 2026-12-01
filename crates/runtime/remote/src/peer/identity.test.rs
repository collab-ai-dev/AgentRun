use std::os::unix::fs::PermissionsExt;

use super::{RangeIdentity, endpoint_id, key_of_spki, parse_endpoint_id, spki_der};

#[test]
fn a_key_round_trips_through_its_spki_and_its_endpoint_id() {
    let identity = RangeIdentity::from_secret(&[7u8; 32]).unwrap();
    let public = identity.public_key();
    assert_eq!(key_of_spki(&spki_der(&public)), Some(public));
    assert_eq!(key_of_spki(&spki_der(&public)[1..]), None);
    let id = identity.endpoint_id();
    assert_eq!(id.len(), 64);
    assert_eq!(id, endpoint_id(&public));
    assert_eq!(parse_endpoint_id(&id), Some(public));
    assert_eq!(parse_endpoint_id(&id.to_uppercase()), None);
    assert_eq!(parse_endpoint_id("ab"), None);
    let again = RangeIdentity::from_secret(&[7u8; 32]).unwrap();
    assert_eq!(
        again.public_key(),
        public,
        "the key derives from the secret alone"
    );
}

#[test]
fn the_identity_file_is_exactly_32_bytes_and_private() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("range-identity.key");
    std::fs::write(&path, [3u8; 32]).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let identity = RangeIdentity::load(&path).unwrap();
    assert_eq!(
        identity.public_key(),
        RangeIdentity::from_secret(&[3u8; 32]).unwrap().public_key()
    );
    std::fs::write(&path, [3u8; 31]).unwrap();
    assert!(RangeIdentity::load(&path).is_err());
    std::fs::write(&path, [3u8; 32]).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(
        RangeIdentity::load(&path).is_err(),
        "a key others can read is refused"
    );
}

#[test]
fn both_tls_configurations_build_for_tls_13_and_h2() {
    let identity = RangeIdentity::from_secret(&[9u8; 32]).unwrap();
    let server = identity.server_config().unwrap();
    assert_eq!(server.alpn_protocols, vec![b"h2".to_vec()]);
    let client = identity.client_config([1u8; 32]).unwrap();
    assert_eq!(client.alpn_protocols, vec![b"h2".to_vec()]);
}

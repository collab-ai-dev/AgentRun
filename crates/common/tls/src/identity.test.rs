use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::*;
use crate::support::Pki;

fn write(path: &Path, text: &str, mode: u32) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn files(dir: &Path) -> IdentityFiles {
    IdentityFiles {
        certificate: dir.join("cert.pem"),
        key: dir.join("key.pem"),
        ca: dir.join("ca.pem"),
    }
}

fn install(pki: &Pki, name: &str, files: &IdentityFiles) {
    let leaf = pki.leaf(name);
    write(&files.certificate, &leaf.certificate, 0o644);
    write(&files.key, &leaf.key, 0o600);
    write(&files.ca, &pki.ca_pem, 0o644);
}

#[test]
fn an_identity_serves_and_dials_tls_1_3_with_its_alpn() {
    let pki = Pki::new("test ca");
    let identity = pki.identity("node");
    let required = identity.server_config(PeerCertificates::Required);
    let presented = identity.server_config(PeerCertificates::WherePresented);
    assert!(!Arc::ptr_eq(&required, &presented));
    assert_eq!(
        required.alpn_protocols,
        vec![b"h2".to_vec(), b"http/1.1".to_vec()]
    );
    assert!(required.send_tls13_tickets > 0);
    assert!(required.ticketer.enabled());
    let client = identity.client_config();
    assert_eq!(client.alpn_protocols, vec![b"h2".to_vec()]);
    assert!(!identity.reloads());
    assert!(matches!(
        identity.reload(),
        Err(Error::NotReloadable { .. })
    ));
}

#[test]
fn a_file_that_is_not_there_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let files = files(dir.path());
    let pki = Pki::new("test ca");
    for missing in [&files.certificate, &files.key, &files.ca] {
        install(&pki, "node", &files);
        std::fs::remove_file(missing).unwrap();
        let error = HopIdentity::load(&files).unwrap_err().to_string();
        assert!(error.contains(missing.to_str().unwrap()), "{error}");
    }
}

#[test]
fn an_identity_loads_from_its_files_and_reloads_whole() {
    let dir = tempfile::tempdir().unwrap();
    let files = files(dir.path());
    let pki = Pki::new("test ca");
    install(&pki, "first", &files);
    let identity = HopIdentity::load(&files).unwrap();
    assert!(identity.reloads());
    let first = identity.certificate();
    let shared = identity.clone();

    install(&pki, "second", &files);
    assert_eq!(identity.installs(), 0);
    assert_eq!(identity.reload().unwrap(), Reloaded::New);
    assert_eq!(identity.reload().unwrap(), Reloaded::Same);
    assert_eq!(shared.installs(), 1);
    let second = shared.certificate();
    assert_ne!(first, second, "a clone sees the reload");

    // A reload that fails keeps the configurations it had.
    write(&files.key, "not a key", 0o600);
    assert!(identity.reload().is_err());
    assert_eq!(identity.certificate(), second);
    write(&files.key, &pki.leaf("third").key, 0o644);
    assert!(matches!(identity.reload(), Err(Error::File { .. })));
    assert_eq!(identity.certificate(), second);
}

/// The two halves of a pair are written one after the other, and a manager may write a certificate
/// before its time.
#[test]
fn a_half_written_pair_or_one_out_of_its_time_keeps_the_old_identity() {
    let dir = tempfile::tempdir().unwrap();
    let files = files(dir.path());
    let pki = Pki::new("test ca");
    install(&pki, "first", &files);
    let identity = HopIdentity::load(&files).unwrap();
    let first = identity.certificate();
    let next = pki.leaf("second");
    write(&files.certificate, &next.certificate, 0o644);
    assert!(matches!(identity.reload(), Err(Error::Config { .. })));
    assert_eq!(identity.certificate(), first);
    write(&files.key, &next.key, 0o600);
    assert_eq!(identity.reload().unwrap(), Reloaded::New);
    let second = identity.certificate();

    for (from, to) in [((2001, 1, 1), (2002, 1, 1)), ((2090, 1, 1), (2091, 1, 1))] {
        let leaf = pki.leaf_between("other time", from, to);
        write(&files.certificate, &leaf.certificate, 0o644);
        write(&files.key, &leaf.key, 0o600);
        assert!(matches!(identity.reload(), Err(Error::NotInDate { .. })));
        assert_eq!(identity.certificate(), second);
    }
}

/// One handshake in memory; whether it resumed a session.
fn handshake(client: &HopIdentity, server: &HopIdentity) -> Result<bool, rustls::Error> {
    let name = "localhost".try_into().unwrap();
    let mut client = rustls::ClientConnection::new(client.client_config(), name).unwrap();
    let served = server.server_config(PeerCertificates::Required);
    let mut server = rustls::ServerConnection::new(served).unwrap();
    let mut pipe = Vec::new();
    // The last round carries the session's tickets.
    for _ in 0..4 {
        client.write_tls(&mut pipe).unwrap();
        server.read_tls(&mut pipe.as_slice()).unwrap();
        server.process_new_packets()?;
        pipe.clear();
        server.write_tls(&mut pipe).unwrap();
        client.read_tls(&mut pipe.as_slice()).unwrap();
        client.process_new_packets()?;
        pipe.clear();
    }
    assert!(!client.is_handshaking() && !server.is_handshaking());
    Ok(client.handshake_kind() == Some(rustls::HandshakeKind::Resumed))
}

#[test]
fn sessions_outlive_a_new_certificate_and_not_their_ca() {
    let dir = tempfile::tempdir().unwrap();
    let files = files(dir.path());
    let (pki, other) = (Pki::new("test ca"), Pki::new("the next ca"));
    install(&pki, "server", &files);
    let server = HopIdentity::load(&files).unwrap();
    let client = pki.identity("client");
    assert_eq!(handshake(&client, &server), Ok(false));
    assert_eq!(handshake(&client, &server), Ok(true));

    install(&pki, "server, renewed", &files);
    assert_eq!(server.reload().unwrap(), Reloaded::New);
    assert_eq!(handshake(&client, &server), Ok(true), "the same CA");

    // The old CA leaked. Its client still trusts this server, holds a ticket of it, and is refused.
    write(&files.ca, &other.ca_pem, 0o644);
    assert_eq!(server.reload().unwrap(), Reloaded::New);
    assert!(handshake(&client, &server).is_err());
}

#[test]
fn a_key_that_is_not_the_certificate_s_is_refused() {
    let pki = Pki::new("test ca");
    let one = pki.leaf("one");
    let other = pki.leaf("other");
    let error = HopIdentity::from_pem(
        one.certificate.as_bytes(),
        other.key.as_bytes(),
        pki.ca_pem.as_bytes(),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Config { .. }), "{error:?}");
}

#[test]
fn pem_text_without_its_material_is_refused() {
    let pki = Pki::new("test ca");
    let leaf = pki.leaf("node");
    let no_certificate =
        HopIdentity::from_pem(b"", leaf.key.as_bytes(), pki.ca_pem.as_bytes()).unwrap_err();
    assert!(matches!(no_certificate, Error::NoCertificate { .. }));
    let no_key = HopIdentity::from_pem(
        leaf.certificate.as_bytes(),
        b"nothing",
        pki.ca_pem.as_bytes(),
    )
    .unwrap_err();
    assert!(matches!(
        no_key,
        Error::Pem {
            kind: "private key",
            ..
        }
    ));
    let no_ca =
        HopIdentity::from_pem(leaf.certificate.as_bytes(), leaf.key.as_bytes(), b"").unwrap_err();
    assert!(matches!(no_ca, Error::NoCertificate { .. }));
}

#[test]
fn no_output_prints_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let files = files(dir.path());
    let pki = Pki::new("test ca");
    install(&pki, "node", &files);
    let identity = HopIdentity::load(&files).unwrap();
    let key = std::fs::read_to_string(&files.key).unwrap();
    let body: String = key.lines().nth(1).unwrap().to_owned();
    let debug = format!("{identity:?}");
    assert!(!debug.contains(&body), "{debug}");
    assert!(!debug.contains("PRIVATE KEY"), "{debug}");
    assert!(debug.contains("ca_certificates: 1"), "{debug}");
}

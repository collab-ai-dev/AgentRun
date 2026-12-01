use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::*;
use crate::error::{CredentialFault, MountError};
use crate::test_support::sandbox;

fn secret(text: &str) -> SecretRef {
    SecretRef::parse(text).unwrap()
}

fn write(dir: &Path, name: &str, body: &[u8], mode: u32) {
    let tenant = dir.join("t0a1b2c3");
    std::fs::create_dir_all(&tenant).unwrap();
    let path = tenant.join(name);
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn fault(result: Result<Credential>) -> CredentialFault {
    match result {
        Err(MountError::Credential { fault, .. }) => fault,
        other => panic!("expected a credential refusal, got {other:?}"),
    }
}

fn domain() -> MountDomain {
    MountDomain::of_sandbox(&sandbox())
}

#[test]
fn a_plain_private_file_of_the_node_is_read() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "key",
        b"access=AKIA0000\nsecret=wJalrXUtnFEMI\n",
        0o600,
    );
    let credentials = Credentials::new(Some(dir.path().to_path_buf()));
    let credential = credentials.read(domain(), &secret("key")).unwrap();
    assert_eq!(
        credential.expose(),
        b"access=AKIA0000\nsecret=wJalrXUtnFEMI\n"
    );
    let shown = format!("{credential:?}");
    assert!(!shown.contains("AKIA"), "{shown}");
}

#[test]
fn every_unusable_credential_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "open", b"x", 0o644);
    write(dir.path(), "group", b"x", 0o640);
    write(dir.path(), "real", b"x", 0o600);
    std::os::unix::fs::symlink(
        dir.path().join("t0a1b2c3/real"),
        dir.path().join("t0a1b2c3/link"),
    )
    .unwrap();
    std::fs::create_dir(dir.path().join("t0a1b2c3/dir")).unwrap();
    let credentials = Credentials::new(Some(dir.path().to_path_buf()));
    assert_eq!(
        fault(credentials.read(domain(), &secret("open"))),
        CredentialFault::OpenToOthers
    );
    assert_eq!(
        fault(credentials.read(domain(), &secret("group"))),
        CredentialFault::OpenToOthers
    );
    assert_eq!(
        fault(credentials.read(domain(), &secret("link"))),
        CredentialFault::NotPlainFile
    );
    assert_eq!(
        fault(credentials.read(domain(), &secret("dir"))),
        CredentialFault::NotPlainFile
    );
    assert_eq!(
        fault(credentials.read(domain(), &secret("gone"))),
        CredentialFault::Missing
    );
    assert_eq!(
        fault(Credentials::new(None).read(domain(), &secret("real"))),
        CredentialFault::NoDirectory
    );
}

#[test]
fn a_tenant_reads_only_its_own_directory() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "key", b"x", 0o600);
    let credentials = Credentials::new(Some(dir.path().to_path_buf()));
    let other = MountDomain::of_sandbox(&crate::test_support::foreign());
    assert_eq!(
        fault(credentials.read(other, &secret("key"))),
        CredentialFault::Missing
    );
}

#[test]
fn an_oversized_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "big", &vec![b'a'; 64 * 1024 + 1], 0o600);
    let credentials = Credentials::new(Some(dir.path().to_path_buf()));
    assert_eq!(
        fault(credentials.read(domain(), &secret("big"))),
        CredentialFault::Unreadable
    );
}

#[test]
fn an_error_text_is_scrubbed_of_every_credential_value() {
    let credential = Credential::new(
        secret("key"),
        b"access_key=AKIAEXAMPLE\nsecret_key: s3cr3t-v4lue\n".to_vec(),
    );
    let text = "auth failed for AKIAEXAMPLE with s3cr3t-v4lue (access_key=AKIAEXAMPLE)";
    let scrubbed = credential.scrub(text);
    assert!(!scrubbed.contains("AKIAEXAMPLE"), "{scrubbed}");
    assert!(!scrubbed.contains("s3cr3t"), "{scrubbed}");
    assert!(scrubbed.contains(REDACTED));
    assert!(scrubbed.starts_with("auth failed for"));

    let token = Credential::new(secret("token"), b"tok-123456\n".to_vec());
    assert_eq!(
        token.scrub("bad token tok-123456"),
        format!("bad token {REDACTED}")
    );
    // Short pieces would scrub ordinary words.
    let short = Credential::new(secret("short"), b"a=1\n".to_vec());
    assert_eq!(short.scrub("a=1 is fine"), "a=1 is fine");
}

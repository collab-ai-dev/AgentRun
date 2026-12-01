// The helper stand-ins are shell scripts.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use super::*;

fn script(body: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "agentrun-windows-helper-{}-{}",
        std::process::id(),
        body.len()
    ));
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn a_fork_is_revoked_through_the_helper() {
    let helper = script(
        r#"read request
case "$request" in *'"operation":"fork"'*'"sandbox_id":"child"'*) ;; *) exit 1;; esac
printf '%s' '{"grant_id":"0123456789abcdef0123456789abcdef","username":"agentrun-desktop","state":"unclaimed","port":3389,"certificate_sha256":null}'"#,
    );
    assert!(revoke(&helper, "child", Duration::from_secs(10)).is_ok());
    std::fs::remove_file(helper).unwrap();
}

#[test]
fn a_refusing_or_silent_helper_fails_the_revocation() {
    let refusing = script("exit 1");
    assert!(revoke(&refusing, "child", Duration::from_secs(10)).is_err());
    std::fs::remove_file(refusing).unwrap();
    let garbled = script("cat >/dev/null; printf 'not json'");
    assert!(revoke(&garbled, "child", Duration::from_secs(10)).is_err());
    std::fs::remove_file(garbled).unwrap();
    let slow = script("sleep 5");
    let error = revoke(&slow, "child", Duration::from_millis(200)).unwrap_err();
    assert!(error.retryable);
    std::fs::remove_file(slow).unwrap();
}

#[test]
fn a_desktop_is_known_by_its_record() {
    assert!(!has_desktop(Path::new(
        "/nonexistent/agentrun/ownership.json"
    )));
    assert!(has_desktop(Path::new("/")));
}

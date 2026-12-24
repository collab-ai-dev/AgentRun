use std::path::Path;

use super::*;
use crate::IdentityFiles;
use crate::support::Pki;

fn install(pki: &Pki, name: &str, files: &IdentityFiles) {
    let leaf = pki.leaf(name);
    write(&files.certificate, &leaf.certificate);
    write(&files.key, &leaf.key);
    write(&files.ca, &pki.ca_pem);
}

/// Replaces a file as a certificate manager does.
fn write(path: &Path, text: &str) {
    use std::os::unix::fs::PermissionsExt;
    let next = path.with_extension("next");
    std::fs::write(&next, text).unwrap();
    std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::rename(&next, path).unwrap();
}

fn files(dir: &Path) -> IdentityFiles {
    IdentityFiles {
        certificate: dir.join("tls.crt"),
        key: dir.join("tls.key"),
        ca: dir.join("ca.crt"),
    }
}

#[test]
fn files_are_taken_when_one_changed_and_a_refusal_is_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let (files, pki) = (files(dir.path()), Pki::new("test ca"));
    install(&pki, "first", &files);
    let identity = HopIdentity::load(&files).unwrap();
    let mut renewal = Renewal::new(identity.clone());
    assert!(matches!(renewal.turn(false), Some(Ok(Reloaded::Same))));
    assert!(renewal.turn(false).is_none(), "no file changed");

    let first = identity.certificate();
    write(&files.key, "half");
    assert!(matches!(renewal.turn(false), Some(Err(_))));
    assert!(renewal.turn(false).is_none(), "told once for a change");
    assert!(matches!(renewal.turn(true), Some(Err(_))), "asked for");
    assert_eq!(identity.certificate(), first);

    install(&pki, "second", &files);
    assert!(matches!(renewal.turn(false), Some(Ok(Reloaded::New))));
    assert_ne!(identity.certificate(), first);
}

#[tokio::test(start_paused = true)]
async fn a_renewed_certificate_is_in_use_within_a_minute_and_with_no_signal() {
    let dir = tempfile::tempdir().unwrap();
    let (files, pki) = (files(dir.path()), Pki::new("test ca"));
    install(&pki, "first", &files);
    let identity = HopIdentity::load(&files).unwrap();
    let first = identity.certificate();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let keeping = tokio::spawn(keep_identities(vec![identity.clone()], async move {
        let _ = stopped.await;
    }));
    tokio::time::sleep(Duration::from_secs(1)).await;
    install(&pki, "second", &files);
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(identity.certificate(), first);
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_ne!(identity.certificate(), first);
    stop.send(()).unwrap();
    keeping.await.unwrap();
}

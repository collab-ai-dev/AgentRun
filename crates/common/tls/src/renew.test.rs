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
    let mut renewal = Renewal::new(identity.downgrade());
    let mut turn = |asked| renewal.turn(&identity, asked);
    assert!(matches!(turn(false), Some(Ok(Reloaded::Same))));
    assert!(turn(false).is_none(), "no file changed");

    let first = identity.certificate();
    write(&files.key, "half");
    assert!(matches!(turn(false), Some(Err(_))));
    assert!(turn(false).is_none(), "told once for a change");
    assert!(matches!(turn(true), Some(Err(_))), "asked for");
    assert_eq!(identity.certificate(), first);

    install(&pki, "second", &files);
    assert!(matches!(turn(false), Some(Ok(Reloaded::New))));
    assert_ne!(identity.certificate(), first);
}

#[tokio::test(start_paused = true)]
async fn a_renewed_certificate_is_in_use_within_a_minute_and_with_no_signal() {
    let dir = tempfile::tempdir().unwrap();
    let (files, pki) = (files(dir.path()), Pki::new("test ca"));
    install(&pki, "first", &files);
    let identity = HopIdentity::load(&files).unwrap();
    let first = identity.certificate();
    // A list of its own: the process's holds those of the other tests too.
    static LIST: Mutex<Vec<WeakIdentity>> = Mutex::new(Vec::new());
    LIST.lock().push(identity.downgrade());
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let keeping = tokio::spawn(keep(&LIST, async move {
        let _ = stopped.await;
    }));
    tokio::time::sleep(Duration::from_secs(1)).await;
    install(&pki, "second", &files);
    tokio::time::sleep(Duration::from_secs(30)).await;
    assert_eq!(identity.certificate(), first);
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_ne!(identity.certificate(), first);

    // One that is loaded later is kept too, and one that nobody holds is let go.
    let later = HopIdentity::load(&files).unwrap();
    LIST.lock().push(later.downgrade());
    let (second, held) = (later.certificate(), later.downgrade());
    install(&pki, "third", &files);
    tokio::time::sleep(LOOK_EVERY).await;
    assert_ne!(later.certificate(), second);
    drop(later);
    tokio::time::sleep(LOOK_EVERY).await;
    assert!(held.upgrade().is_none());
    stop.send(()).unwrap();
    keeping.await.unwrap();
}

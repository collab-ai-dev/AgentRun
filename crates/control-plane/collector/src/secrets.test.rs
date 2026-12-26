use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::*;

fn put(dir: &Path, name: &str, text: &str) {
    let new = dir.join("new");
    std::fs::write(&new, text).unwrap();
    std::fs::set_permissions(&new, Permissions::from_mode(0o400)).unwrap();
    std::fs::rename(new, dir.join(name)).unwrap();
}

#[test]
fn a_changed_token_is_taken_and_a_refused_file_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| dir.path().join(name);
    put(dir.path(), "store", "store-token-0123456789\n");
    put(dir.path(), "nodes", "node-a=node-a-control-token\n");
    let mut secrets = Secrets::of(at("store"), at("nodes")).unwrap();
    let held = (secrets.store.clone(), secrets.nodes.clone());
    assert!(!secrets.look(false).unwrap(), "nothing changed");
    assert!(secrets.look(true).unwrap(), "a signal reads all the same");

    put(dir.path(), "store", "store-token-next-0123456789");
    assert!(secrets.look(false).unwrap());
    assert!(held.0.is("store-token-next-0123456789"));

    // The store's token in a node's line, and a file that is gone.
    put(dir.path(), "nodes", "node-a=store-token-next-0123456789");
    let error = secrets.look(false).unwrap_err();
    assert!(!format!("{error} {error:?}").contains("0123456789"));
    std::fs::remove_file(at("store")).unwrap();
    assert!(secrets.look(false).is_err());
    assert!(!secrets.look(false).unwrap(), "said once");
    assert!(held.0.is("store-token-next-0123456789"));
    assert_eq!(held.1.of("node-a").as_deref(), Some("node-a-control-token"));
}

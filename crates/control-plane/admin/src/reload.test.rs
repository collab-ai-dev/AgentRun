use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use clap::Parser;

use super::*;

const KEY: &str = "ICEiIyQlJicoKSorLC0uLzAxMjM0NTY3ODk6Ozw9Pj8";
const OTHER_KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";

/// Writes a secret as a tool does: beside its place, and then there.
fn put(dir: &Path, name: &str, text: &str) {
    let new = dir.join(format!("{name}.new"));
    std::fs::write(&new, text).unwrap();
    std::fs::set_permissions(&new, Permissions::from_mode(0o400)).unwrap();
    std::fs::rename(new, dir.join(name)).unwrap();
}

fn files() -> (tempfile::TempDir, Flags) {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "store", "store-token-0123456789\n");
    put(
        dir.path(),
        "nodes",
        "node-a=node-a-control-token\nnode-b=node-b-control-token\n",
    );
    put(dir.path(), "migrator", "migrator-token-0123456789");
    put(dir.path(), "seal", &format!(" {KEY}\n"));
    let at = |name: &str| dir.path().join(name).display().to_string();
    let flags = Flags::parse_from([
        "agentrun-admin",
        "--worker-id=w",
        &format!("--store-token-file={}", at("store")),
        &format!("--node-control-token-file={}", at("nodes")),
        &format!("--migrator-token-file={}", at("migrator")),
        &format!("--toolkit-seal-key-file={}", at("seal")),
    ]);
    (dir, flags)
}

fn refused(flags: &Flags) -> String {
    let error = Tokens::read(flags).unwrap_err();
    let said = format!("{error} {error:?}");
    for secret in ["0123456789", "node-a-control", KEY] {
        assert!(!said.contains(secret), "{said}");
    }
    said
}

#[test]
fn the_secrets_come_from_the_files_that_the_flags_name() {
    let (dir, flags) = files();
    let tokens = Tokens::read(&flags).unwrap();
    assert!(tokens.store.is("store-token-0123456789"));
    assert_eq!(
        tokens.node_control.of("node-b").as_deref(),
        Some("node-b-control-token")
    );
    assert!(tokens.warm_controller.is_none(), "no file, no token");
    assert!(tokens.migrator.is_some());
    assert_eq!(tokens.toolkit_seal.load().len(), 1);
    assert_eq!(format!("{tokens:?}"), "Tokens(..)");

    assert!(refused(&Flags::parse_from(["agentrun-admin"])).contains("--store-token-file"));
    std::fs::set_permissions(dir.path().join("store"), Permissions::from_mode(0o440)).unwrap();
    assert!(refused(&flags).contains("store"));
    std::fs::remove_file(dir.path().join("store")).unwrap();
    assert!(refused(&flags).contains("cannot read"));
}

#[test]
fn one_secret_is_one_identity() {
    for (file, text, said) in [
        ("store", "node-a-control-token", "a node's control token"),
        ("migrator", "store-token-0123456789", "the migrator's token"),
        ("migrator", "node-b-control-token", "a node's control token"),
        ("store", KEY, "seal key"),
        ("nodes", &format!("node-a={KEY}"), "seal key"),
        ("nodes", "one-shared-token-for-all", "node_id=token"),
        ("seal", "not-a-seal-key-0123456789", "seal"),
    ] {
        let (dir, flags) = files();
        put(dir.path(), file, text);
        let error = refused(&flags);
        assert!(error.contains(said), "{file}: {error}");
    }
}

#[test]
fn a_changed_file_is_taken_and_a_refused_one_changes_nothing() {
    let (dir, flags) = files();
    let metrics: &AdminMetrics = Box::leak(Box::new(AdminMetrics::new()));
    let mut reloader = Reloader::read(flags).unwrap();
    // A client holds its clone from the start.
    let held = reloader.tokens();
    let reloads = |how| metrics.secret_reloads_total.get(how);

    reloader.look(false, metrics);
    assert_eq!(reloads(Reload::Taken), 0, "nothing changed");
    reloader.look(true, metrics);
    assert_eq!(
        reloads(Reload::Taken),
        1,
        "a signal reads them all the same"
    );

    put(dir.path(), "store", "store-token-next-0123456789");
    put(dir.path(), "seal", &format!("{OTHER_KEY} {KEY}"));
    reloader.look(false, metrics);
    assert!(held.store.is("store-token-next-0123456789"));
    assert_eq!(held.toolkit_seal.load().len(), 2);

    // Two files change, and one of them is no good: neither is taken.
    put(dir.path(), "migrator", "migrator-token-next-0123456789");
    put(dir.path(), "nodes", "node-a=short");
    reloader.look(false, metrics);
    assert_eq!(reloads(Reload::Refused), 1);
    assert!(
        held.migrator
            .as_ref()
            .unwrap()
            .is("migrator-token-0123456789")
    );
    assert_eq!(held.node_control.len(), 2);
    reloader.look(false, metrics);
    assert_eq!(reloads(Reload::Refused), 1, "said once");

    put(dir.path(), "nodes", "node-c=node-c-control-token");
    reloader.look(false, metrics);
    assert_eq!(held.node_control.len(), 1);
    assert!(
        held.migrator
            .as_ref()
            .unwrap()
            .is("migrator-token-next-0123456789")
    );
}

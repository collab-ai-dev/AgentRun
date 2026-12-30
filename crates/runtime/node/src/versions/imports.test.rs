use super::*;
use crate::versions::testing::{Bench, version_id};

fn key(from: ImportedFrom, bench: &Bench) -> ImportKey {
    ImportKey {
        from,
        root: bench.root.path().to_path_buf(),
    }
}

/// An import of the bench whose file has the content of its newest cut.
fn import(bench: &mut Bench, name: &str) -> Import {
    let dir = agentrun_chains::versions::begin_import(&bench.root, name).unwrap();
    let head = bench.cut();
    let from = bench.drive.vm().path().join(&head);
    std::fs::copy(from, dir.join(&head)).unwrap();
    Import {
        dir,
        head,
        size_bytes: 64 * 4096,
    }
}

#[test]
fn an_import_stays_while_starts_use_it_and_a_hold_outlives_it() {
    let mut bench = Bench::new(64);
    bench.write(3, 1, 7);
    let made = import(&mut bench, "a-1");
    let imports = Imports::default();
    let of = key(ImportedFrom::Origin("sha256:ab".to_owned()), &bench);
    assert!(imports.find(&of, 0).is_none());
    assert!(imports.hold(&of, &bench.root, "op", 0).unwrap().is_none());
    assert_eq!(imports.add(of.clone(), made.clone(), 1_000), None);
    // A second one of the same content: the first stays, and the other is the caller's to remove.
    let second = Import {
        dir: PathBuf::from("/elsewhere"),
        ..made.clone()
    };
    let refused = imports.add(of.clone(), second, 1_000);
    assert_eq!(refused.as_deref(), Some(std::path::Path::new("/elsewhere")));
    // The same content in another data directory is another import.
    let elsewhere = ImportKey {
        root: PathBuf::from("/other"),
        ..of.clone()
    };
    assert!(imports.find(&elsewhere, 1_000).is_none());

    // Each use counts the time anew, and an older clock does not take it back.
    assert!(imports.find(&of, 5_000).is_some());
    assert!(imports.find(&of, 2_000).is_some());
    assert!(imports.let_go(4_999).is_empty());
    let held = imports.hold(&of, &bench.root, "op", 6_000).unwrap();
    let held = held.unwrap();
    assert_eq!(imports.let_go(6_000), std::slice::from_ref(&made.dir));
    assert_eq!(imports.count(), 0);
    std::fs::remove_dir_all(&made.dir).unwrap();
    // The start that held it reads on.
    assert_eq!(held.head, made.head);
    held.hold.chain(&held.head).unwrap();
    held.release().unwrap();
    assert!(bench.merging_is_empty());
}

#[test]
fn a_file_is_named_by_its_document_and_a_directory_by_its_attempt() {
    let digits = "0123456789abcdef".repeat(4);
    let document = format!("sha256:{digits}");
    assert_eq!(
        origin_head(&document),
        "0123456789abcdef0123456789abcdef.d1.cow"
    );
    let from = ImportedFrom::Origin(document);
    let first = import_dir_name(&from);
    assert!(first.starts_with("0123456789abcdef0123456789abcdef-"));
    assert_ne!(first, import_dir_name(&from));
    let version = version_id(3);
    let of_node = import_dir_name(&ImportedFrom::Node(version));
    assert!(of_node.starts_with(&version.uuid().to_string()));
    agentrun_chains::names::check_name(&of_node).unwrap();
}

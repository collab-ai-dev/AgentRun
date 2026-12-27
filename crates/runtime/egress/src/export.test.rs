use super::*;

fn key() -> AdmissionKey {
    AdmissionKey {
        epoch: "e".into(),
        mark: 1,
    }
}

fn entry(index: u32, tree: wire::ExportTree, name: &str, digest: u8) -> wire::ExportEntry {
    wire::ExportEntry {
        index,
        tree: tree as i32,
        name: name.into(),
        digest: vec![digest; 32],
        toolkit: "tk".into(),
    }
}

fn tables() -> ExportTables {
    let mut tables = ExportTables::default();
    for digest in [1u8, 2] {
        tables.add_image_bytes([digest; 32], Box::new(crate::support::sample_toolkit()));
    }
    tables
}

#[test]
fn handles_are_29_bytes_and_round_trip() {
    let file = Handle::File {
        index: 3,
        digest_prefix: [7; 16],
        inode: 42,
    };
    let bytes = file.encode();
    assert_eq!(bytes.len(), HANDLE_BYTES);
    assert_eq!(bytes[0], 0x01);
    assert_eq!(&bytes[1..5], &3u32.to_be_bytes());
    assert_eq!(&bytes[21..], &42u64.to_be_bytes());
    assert_eq!(Handle::decode(&bytes), Some(file));
    let root = Handle::Root(Tree::Exports);
    let bytes = root.encode();
    assert_eq!(bytes[0], 0x02);
    assert_eq!(&bytes[1..5], &1u32.to_be_bytes());
    assert!(bytes[5..].iter().all(|byte| *byte == 0));
    assert_eq!(Handle::decode(&bytes), Some(root));
    assert_eq!(Handle::decode(&bytes[..28]), None);
    let mut dirty = bytes;
    dirty[10] = 1;
    assert_eq!(Handle::decode(&dirty), None);
}

#[test]
fn file_ids_fsids_and_cookies_are_functions_of_the_table() {
    assert_eq!(Handle::Root(Tree::Mounts).file_id(), 1);
    let file = Handle::File {
        index: 0,
        digest_prefix: [0; 16],
        inode: 5,
    };
    assert_eq!(file.file_id(), (1 << 32) | 5);
    assert_eq!(Tree::Mounts.fsid(), 0x7362786d6e740001);
    assert_eq!(Tree::Exports.fsid(), 0x7362786578700002);
    assert_eq!(root_cookie(0), 3);
    assert_eq!(Tree::of_path("/exports/"), Some(Tree::Exports));
    assert_eq!(Tree::of_path("/other"), None);
}

#[test]
fn a_table_resolves_handles_and_refuses_a_stale_one() {
    let mut tables = tables();
    tables
        .set_table(
            &key(),
            &[
                entry(0, wire::ExportTree::Mounts, "0", 1),
                entry(1, wire::ExportTree::Exports, "tools", 2),
            ],
        )
        .unwrap();
    let handle = Handle::File {
        index: 1,
        digest_prefix: [2; 16],
        inode: 9,
    };
    let table = tables.table(&key());
    assert_eq!(table.resolve(&handle).unwrap().name, "tools");
    let stale_digest = Handle::File {
        index: 1,
        digest_prefix: [1; 16],
        inode: 9,
    };
    assert!(tables.table(&key()).resolve(&stale_digest).is_none());
    let stale_index = Handle::File {
        index: 7,
        digest_prefix: [2; 16],
        inode: 9,
    };
    assert!(tables.table(&key()).resolve(&stale_index).is_none());

    let listing = table.list_root(Tree::Exports, 0, |_| 1);
    let names: Vec<&str> = listing.iter().map(|listed| listed.name).collect();
    assert_eq!(names, vec![".", "..", "tools"]);
    assert_eq!(listing[2].cookie, 4);
    assert_eq!(table.list_root(Tree::Exports, 2, |_| 1).len(), 1);
}

/// An admission stated again adds to its table and never takes from it: a guest may hold any
/// entry it was given mounted.
#[test]
fn a_table_stated_again_grows_and_never_shrinks() {
    let mut tables = tables();
    let first = entry(0, wire::ExportTree::Exports, "a", 1);
    let second = entry(1, wire::ExportTree::Exports, "b", 2);
    tables
        .set_table(&key(), std::slice::from_ref(&first))
        .unwrap();
    let both = [first.clone(), second.clone()];
    tables.restate_table(&key(), &both).unwrap();
    assert_eq!(tables.table(&key()).entries().len(), 2);
    tables.restate_table(&key(), &both).unwrap();
    for (what, lacking) in [
        ("nothing", vec![]),
        ("one entry fewer", vec![first.clone()]),
        (
            "another image at an entry's index",
            vec![first.clone(), entry(1, wire::ExportTree::Exports, "b", 1)],
        ),
    ] {
        let refused = tables.restate_table(&key(), &lacking).unwrap_err();
        assert!(refused.contains("lacks the export entry"), "{refused}");
        assert_eq!(tables.table(&key()).entries().len(), 2, "{what}");
    }
}

/// A lost image costs its own entry and nothing else: the rest of the table is served, and the
/// entry too once its image comes. A caller that adds an entry is told that its image is lost.
#[test]
fn a_lost_image_costs_its_entry_alone_until_it_comes() {
    let mut tables = tables();
    let there = entry(0, wire::ExportTree::Mounts, "0", 1);
    let lost = entry(1, wire::ExportTree::Exports, "lost", 3);
    let counted = METRICS.export_images_lost_total.value();
    let both = [there, lost.clone()];
    tables.set_table(&key(), &both).unwrap();
    assert!(METRICS.export_images_lost_total.value() > counted);
    let readable = |tables: &ExportTables, at: usize| {
        let table = tables.table(&key());
        let image = table.image(&table.entries()[at]).unwrap();
        image.reader().is_ok()
    };
    assert!(readable(&tables, 0) && !readable(&tables, 1));
    // Stated again it stays as it is; asked for, it is refused.
    tables.restate_table(&key(), &both).unwrap();
    for (at, name) in [(1, "lost"), (2, "other")] {
        let added = entry(at, wire::ExportTree::Exports, name, 3);
        let refused = tables.add_entries(&key(), &[added]).unwrap_err();
        assert!(refused.contains("not held"), "{refused}");
    }
    tables.add_image_bytes([3; 32], Box::new(crate::support::sample_toolkit()));
    assert!(readable(&tables, 1));
    tables.add_entries(&key(), &[lost]).unwrap();
    assert_eq!(tables.table(&key()).entries().len(), 2);
}

#[test]
fn a_table_needs_distinct_names_and_at_most_24_entries() {
    let mut tables = tables();
    assert!(
        tables
            .set_table(
                &key(),
                &[
                    entry(0, wire::ExportTree::Exports, "x", 1),
                    entry(1, wire::ExportTree::Exports, "x", 2)
                ]
            )
            .is_err()
    );
    assert!(
        tables
            .set_table(&key(), &[entry(0, wire::ExportTree::Exports, "a/b", 1)])
            .is_err()
    );
    let many: Vec<_> = (0..25)
        .map(|i| entry(i, wire::ExportTree::Exports, &format!("n{i}"), 1))
        .collect();
    assert!(tables.set_table(&key(), &many).is_err());
    tables
        .add_entries(&key(), &[entry(0, wire::ExportTree::Exports, "a", 1)])
        .unwrap();
    tables
        .add_entries(&key(), &[entry(0, wire::ExportTree::Exports, "a", 1)])
        .unwrap();
    assert_eq!(
        tables.table(&key()).entries().len(),
        1,
        "the same entry again changes nothing"
    );
}

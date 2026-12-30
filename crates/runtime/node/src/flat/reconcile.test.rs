#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use super::*;
use crate::flat::entry::{ENTRY_FILE, FlatEntry, ImageId};
use crate::flat::fixture::{chain, chain_id, image_id};

/// A complete image `n` of `generations` in directory `d<n>`.
fn complete(n: u8, generations: Vec<GenerationNames>) -> Found {
    let id = image_id(n);
    Found::Image {
        id,
        dir: PathBuf::from(format!("/flat/{id}")),
        entry: Some(FlatEntry {
            image_id: id,
            chain: chain_id("x"),
            generations,
            image: "memory.img".to_owned(),
            length: 4096,
            device: 1,
            inode: u64::from(n),
            read_first: Vec::new(),
        }),
        complete: true,
    }
}

/// Image `n` as an incomplete entry of `generations`.
fn incomplete(n: u8, generations: Vec<GenerationNames>) -> Found {
    match complete(n, generations) {
        Found::Image { id, dir, entry, .. } => Found::Image {
            id,
            dir,
            entry,
            complete: false,
        },
        stray => stray,
    }
}

fn ids(kept: &[Kept]) -> Vec<ImageId> {
    kept.iter().map(|kept| kept.id).collect()
}

fn dir(n: u8) -> PathBuf {
    PathBuf::from(format!("/flat/{}", image_id(n)))
}

/// Every order of `items`.
fn orders(items: &[Found]) -> Vec<Vec<Found>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut all = Vec::new();
    for at in 0..items.len() {
        let mut rest = items.to_vec();
        let first = rest.remove(at);
        for mut order in orders(&rest) {
            order.insert(0, first.clone());
            all.push(order);
        }
    }
    all
}

#[test]
fn the_lowest_complete_entry_of_a_chain_is_offered_whatever_the_listing_order() {
    // I1 and I2 of chain X (generations 1 to 3), I3 of X (1 to 2).
    let items = [
        complete(1, chain("x", 3)),
        complete(2, chain("x", 3)),
        complete(3, chain("x", 2)),
    ];
    for order in orders(&items) {
        let decision = decide(order, |_| false);
        assert_eq!(ids(&decision.offered), vec![image_id(1), image_id(3)]);
        assert!(decision.held.is_empty());
        assert_eq!(decision.removed, vec![dir(2)]);
    }
}

#[test]
fn a_held_complete_entry_is_offered_before_a_lower_idle_one() {
    let items = [complete(1, chain("x", 3)), complete(2, chain("x", 3))];
    for order in orders(&items) {
        let decision = decide(order, |id| id == image_id(2));
        assert_eq!(ids(&decision.offered), vec![image_id(2)]);
        assert_eq!(decision.removed, vec![dir(1)]);
    }
}

#[test]
fn of_several_held_entries_the_lowest_is_offered_and_the_others_kept_for_their_holders() {
    let items = [
        complete(1, chain("x", 3)),
        complete(2, chain("x", 3)),
        complete(3, chain("x", 3)),
    ];
    for order in orders(&items) {
        let decision = decide(order, |id| id != image_id(1));
        assert_eq!(ids(&decision.offered), vec![image_id(2)]);
        assert_eq!(ids(&decision.held), vec![image_id(3)]);
        assert_eq!(decision.removed, vec![dir(1)]);
    }
}

#[test]
fn an_incomplete_entry_never_makes_a_complete_one_a_duplicate() {
    // I1 held and incomplete, I2 complete: I2 is offered, I1 kept only for its holder.
    let items = [incomplete(1, chain("x", 3)), complete(2, chain("x", 3))];
    for order in orders(&items) {
        let decision = decide(order, |id| id == image_id(1));
        assert_eq!(ids(&decision.offered), vec![image_id(2)]);
        assert_eq!(ids(&decision.held), vec![image_id(1)]);
        assert!(decision.removed.is_empty());
    }
    // Nothing holds it: removed.
    let decision = decide(items.to_vec(), |_| false);
    assert_eq!(ids(&decision.offered), vec![image_id(2)]);
    assert_eq!(decision.removed, vec![dir(1)]);
}

#[test]
fn a_directory_with_no_entry_or_one_that_does_not_parse_goes_unless_held() {
    let bare = |n: u8| Found::Image {
        id: image_id(n),
        dir: dir(n),
        entry: None,
        complete: false,
    };
    let decision = decide(
        vec![bare(1), bare(2), Found::Stray(PathBuf::from("/flat/x.tmp"))],
        |id| id == image_id(2),
    );
    assert!(decision.offered.is_empty());
    assert_eq!(ids(&decision.held), vec![image_id(2)]);
    assert_eq!(decision.removed, vec![dir(1), PathBuf::from("/flat/x.tmp")]);
}

#[test]
fn a_decision_on_what_a_decision_kept_is_the_same() {
    let items = [
        complete(1, chain("x", 3)),
        complete(2, chain("x", 3)),
        complete(3, chain("x", 2)),
        incomplete(4, chain("x", 3)),
    ];
    let held = |id: ImageId| id == image_id(4);
    let first = decide(items.to_vec(), held);
    let left: Vec<Found> = items
        .iter()
        .filter(|item| match item {
            Found::Image { dir, .. } => !first.removed.contains(dir),
            Found::Stray(_) => false,
        })
        .cloned()
        .collect();
    let second = decide(left, held);
    assert_eq!(second.offered, first.offered);
    assert_eq!(second.held, first.held);
    assert!(second.removed.is_empty());
}

#[test]
fn the_files_under_each_root_are_read_and_staging_is_left() {
    let root = tempfile::tempdir().unwrap();
    let flat = root.path().join("flat-memory");
    fs::create_dir_all(flat.join(STAGING_DIR).join("half-built")).unwrap();
    let one = crate::flat::fixture::write_image(&flat, image_id(1), chain("x", 3), 1);
    let two = crate::flat::fixture::write_image(&flat, image_id(2), chain("x", 3), 1);
    crate::flat::fixture::make_writable(&two);
    let bare = flat.join(image_id(3).to_string());
    fs::create_dir(&bare).unwrap();
    let garbled = flat.join(image_id(4).to_string());
    fs::create_dir(&garbled).unwrap();
    fs::write(garbled.join(ENTRY_FILE), b"not json").unwrap();
    fs::write(flat.join("loose"), b"x").unwrap();
    fs::write(
        flat.join(image_id(5).to_string()),
        b"a file, not a directory",
    )
    .unwrap();
    let mut found = read_all(&[flat.clone(), root.path().join("absent")]);
    found.sort_by(|a, b| order(a).cmp(&order(b)));
    let summary: Vec<(String, bool, bool)> = found
        .iter()
        .map(|item| match item {
            Found::Image {
                dir,
                entry,
                complete,
                ..
            } => (
                dir.file_name().unwrap().to_string_lossy().into_owned(),
                entry.is_some(),
                *complete,
            ),
            Found::Stray(path) => (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                false,
                false,
            ),
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (image_id(1).to_string(), true, true),
            (image_id(2).to_string(), true, false),
            (image_id(3).to_string(), false, false),
            (image_id(4).to_string(), false, false),
            (image_id(5).to_string(), false, false),
            ("loose".to_owned(), false, false),
        ]
    );
    let decision = decide(found, |_| false);
    assert_eq!(ids(&decision.offered), vec![image_id(1)]);
    assert_eq!(decision.removed.len(), 5);
    assert!(
        !decision
            .removed
            .iter()
            .any(|path| path.starts_with(flat.join(STAGING_DIR)))
    );
    assert!(one.exists());
}

#[test]
fn an_id_that_names_two_directories_names_the_first() {
    let mut second = complete(1, chain("x", 3));
    if let Found::Image { dir, .. } = &mut second {
        *dir = PathBuf::from(format!("/other/{}", image_id(1)));
    }
    let decision = decide(vec![second, complete(1, chain("x", 3))], |_| false);
    assert_eq!(decision.offered.len(), 1);
    assert_eq!(decision.offered[0].dir, dir(1));
    assert_eq!(
        decision.removed,
        vec![PathBuf::from(format!("/other/{}", image_id(1)))]
    );
}

#[test]
fn the_boot_a_root_names_is_no_stray() {
    let root = tempfile::tempdir().unwrap();
    agentrun_chains::name_boot(root.path(), "boot-1").unwrap();
    fs::write(root.path().join("left"), b"").unwrap();
    let found = read_all(&[root.path().to_path_buf()]);
    assert_eq!(found, vec![Found::Stray(root.path().join("left"))]);
}

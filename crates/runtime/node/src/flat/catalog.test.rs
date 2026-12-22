#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::flat::entry::IMAGE_FILE;
use crate::flat::fixture::{chain, image_id, make_writable, write_image, write_image_in};

struct Bed {
    _dir: tempfile::TempDir,
    data: PathBuf,
    root: PathBuf,
}

fn bed() -> Bed {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let root = data.join("flat-memory");
    fs::create_dir_all(&root).unwrap();
    Bed {
        _dir: dir,
        data,
        root,
    }
}

impl Bed {
    fn catalog(&self) -> Arc<FlatCatalog> {
        FlatCatalog::open(std::slice::from_ref(&self.data)).unwrap()
    }

    fn device(&self) -> u64 {
        fs::metadata(&self.root).unwrap().dev()
    }
}

fn names(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(root)
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn offered(catalog: &FlatCatalog) -> Vec<ImageId> {
    catalog
        .view()
        .into_iter()
        .filter(|image| image.offered)
        .map(|image| image.id)
        .collect()
}

#[test]
fn a_second_reconcile_changes_nothing() {
    let bed = bed();
    write_image(&bed.root, image_id(2), chain("x", 3), 1);
    write_image(&bed.root, image_id(1), chain("x", 3), 1);
    write_image(&bed.root, image_id(3), chain("x", 2), 1);
    let catalog = bed.catalog();
    assert!(
        catalog.offer(&chain("x", 3)).is_none(),
        "nothing is offered before the reconcile"
    );
    let first = catalog.reconcile();
    assert_eq!(
        first,
        ReconcileReport {
            ran: true,
            offered: 2,
            held: 0,
            removed: 1,
            failed: 0,
        }
    );
    let view = catalog.view();
    let files = names(&bed.root);
    assert_eq!(
        files,
        vec![
            image_id(1).to_string(),
            image_id(3).to_string(),
            STAGING_DIR.to_owned()
        ]
    );
    // A build lands between the two calls: the second call leaves it.
    write_image(&bed.root, image_id(9), chain("y", 1), 1);
    assert_eq!(catalog.reconcile(), ReconcileReport::default());
    assert_eq!(catalog.view(), view);
    assert_eq!(names(&bed.root).len(), files.len() + 1);
    // A new catalog over the same files (a restart in the same process) reconciles to the same
    // images, with the build's.
    fs::remove_dir_all(bed.root.join(image_id(9).to_string())).unwrap();
    let again = bed.catalog();
    assert_eq!(again.reconcile().removed, 0);
    assert_eq!(again.view(), view);
}

#[test]
fn an_offer_names_the_longest_prefix_of_a_chain() {
    let bed = bed();
    write_image(&bed.root, image_id(1), chain("x", 1), 1);
    write_image(&bed.root, image_id(2), chain("x", 2), 2);
    write_image(&bed.root, image_id(3), chain("y", 1), 1);
    let catalog = bed.catalog();
    catalog.reconcile();
    let offer = catalog.offer(&chain("x", 4)).unwrap();
    assert_eq!(offer.id, image_id(2));
    assert_eq!(offer.generations, 2);
    assert_eq!(offer.length, 2 * 4096);
    assert_eq!(
        offer.image,
        bed.root.join(image_id(2).to_string()).join(IMAGE_FILE)
    );
    assert_eq!(catalog.offer(&chain("x", 1)).unwrap().id, image_id(1));
    assert!(catalog.offer(&chain("z", 3)).is_none());
}

#[test]
fn a_lease_and_an_eviction_of_one_image_never_both_succeed() {
    let bed = bed();
    write_image(&bed.root, image_id(1), chain("x", 1), 4);
    write_image(&bed.root, image_id(2), chain("y", 1), 4);
    let catalog = bed.catalog();
    catalog.reconcile();
    // A leased image stays; an idle one goes, and its lease then fails.
    let lease = catalog.lease(image_id(1)).unwrap();
    let evicted = catalog.evict(bed.device(), u64::MAX);
    assert_eq!(evicted.images, vec![image_id(2)]);
    assert!(evicted.bytes > 0);
    assert!(catalog.lease(image_id(2)).is_none());
    assert!(catalog.offer(&chain("y", 1)).is_none());
    assert!(!bed.root.join(image_id(2).to_string()).exists());
    assert!(!bed.root.join(format!("{}.gone", image_id(2))).exists());
    drop(lease);
    assert_eq!(
        catalog.evict(bed.device(), u64::MAX).images,
        vec![image_id(1)]
    );

    // Raced from two threads, again and again.
    for round in 0..200u8 {
        let bed = self::bed();
        write_image(&bed.root, image_id(round), chain("x", 1), 1);
        let catalog = bed.catalog();
        catalog.reconcile();
        let device = bed.device();
        let leasing = {
            let catalog = Arc::clone(&catalog);
            std::thread::spawn(move || catalog.lease(image_id(round)))
        };
        let evicted = catalog.evict(device, u64::MAX);
        let lease = leasing.join().unwrap();
        assert!(
            lease.is_some() != evicted.images.contains(&image_id(round)),
            "round {round}: leased {} and evicted {:?}",
            lease.is_some(),
            evicted.images
        );
    }
}

#[test]
fn an_eviction_skips_an_image_another_name_links_and_takes_the_least_recently_leased() {
    let bed = bed();
    for n in 1..=3 {
        write_image(&bed.root, image_id(n), chain(&format!("c{n}"), 1), 1);
    }
    let linked = bed.root.join(image_id(1).to_string()).join(IMAGE_FILE);
    let other = bed.data.join("memory.base");
    fs::hard_link(&linked, &other).unwrap();
    let catalog = bed.catalog();
    catalog.reconcile();
    drop(catalog.lease(image_id(2)).unwrap());
    drop(catalog.lease(image_id(3)).unwrap());
    drop(catalog.lease(image_id(2)).unwrap());
    // Image 3 was leased least recently; image 1 is linked elsewhere.
    let one = catalog.evict(bed.device(), 1);
    assert_eq!(one.images, vec![image_id(3)]);
    let rest = catalog.evict(bed.device(), u64::MAX);
    assert_eq!(rest.images, vec![image_id(2)]);
    assert_eq!(offered(&catalog), vec![image_id(1)]);
    // Another filesystem's images are not this one's.
    fs::remove_file(&other).unwrap();
    assert!(
        catalog
            .evict(bed.device().wrapping_add(1), u64::MAX)
            .images
            .is_empty()
    );
    assert_eq!(
        catalog.evict(bed.device(), u64::MAX).images,
        vec![image_id(1)]
    );
}

#[test]
fn an_eviction_leaves_an_image_that_allocates_nothing() {
    let bed = bed();
    write_image(&bed.root, image_id(1), chain("x", 1), 1);
    let catalog = bed.catalog();
    catalog.reconcile();
    let pages = 4096u64;
    let name = agentrun_artifact_format::empty_bitmap_name(pages).to_string();
    let empty = GenerationNames {
        owned: name.clone(),
        zero: name,
        data: None,
        index: None,
    };
    let Installed::Offered(id) = catalog
        .install_empty(
            crate::flat::fixture::chain_id("a"),
            empty,
            pages * agentrun_artifact_format::PAGE_SIZE,
        )
        .unwrap()
    else {
        panic!("the empty base was not offered");
    };
    // The empty base is holes alone: its removal frees nothing, and the next restore of its
    // length would make it again.
    let evicted = catalog.evict(bed.device(), u64::MAX);
    assert_eq!(evicted.images, vec![image_id(1)]);
    assert_eq!(offered(&catalog), vec![id]);
    assert!(bed.root.join(id.to_string()).join(IMAGE_FILE).exists());
}

#[test]
fn an_image_whose_file_is_gone_is_a_miss_of_the_offer_and_of_the_lease() {
    let bed = bed();
    write_image(&bed.root, image_id(1), chain("x", 1), 1);
    let two = write_image(&bed.root, image_id(2), chain("x", 2), 1);
    let three = write_image(&bed.root, image_id(3), chain("y", 1), 1);
    let catalog = bed.catalog();
    catalog.reconcile();
    // Another hand removes the file of the longest prefix: the offer names the next one, and
    // the image leaves the catalog with its directory.
    fs::remove_file(two.join(IMAGE_FILE)).unwrap();
    let offer = catalog.offer(&chain("x", 4)).unwrap();
    assert_eq!((offer.id, offer.generations), (image_id(1), 1));
    assert_eq!(offered(&catalog), vec![image_id(1), image_id(3)]);
    assert!(!two.exists());
    assert!(!bed.root.join(format!("{}.gone", image_id(2))).exists());
    // A file that goes between an offer and its lease: the lease fails, and the next offer
    // misses the image.
    let offer = catalog.offer(&chain("y", 1)).unwrap();
    fs::remove_file(three.join(IMAGE_FILE)).unwrap();
    assert!(catalog.lease(offer.id).is_none());
    assert!(catalog.offer(&chain("y", 1)).is_none());
    assert_eq!(offered(&catalog), vec![image_id(1)]);
    assert!(!three.exists());
    // The image that stays is leased as before.
    assert!(catalog.lease(image_id(1)).is_some());
}

#[test]
fn a_held_image_whose_file_is_gone_is_offered_to_nobody_and_goes_at_its_last_lease() {
    let bed = bed();
    let one = write_image(&bed.root, image_id(1), chain("x", 1), 1);
    let catalog = bed.catalog();
    catalog.reconcile();
    // The VMM that maps the image holds its inode by a name of its own.
    let lease = catalog.lease(image_id(1)).unwrap();
    fs::remove_file(one.join(IMAGE_FILE)).unwrap();
    assert!(catalog.offer(&chain("x", 1)).is_none());
    assert!(catalog.lease(image_id(1)).is_none());
    let view = catalog.view();
    assert_eq!(view.len(), 1);
    assert!(!view[0].offered && view[0].leases == 1);
    assert!(one.exists());
    drop(lease);
    assert!(!one.exists());
    assert!(catalog.view().is_empty());
}

#[test]
fn nothing_is_evicted_or_leased_before_the_reconcile() {
    let bed = bed();
    write_image(&bed.root, image_id(1), chain("x", 1), 1);
    let catalog = bed.catalog();
    assert!(catalog.evict(bed.device(), u64::MAX).images.is_empty());
    assert!(catalog.lease(image_id(1)).is_none());
    assert!(bed.root.join(image_id(1).to_string()).exists());
}

#[test]
fn a_held_duplicate_goes_at_its_last_lease() {
    let bed = bed();
    write_image(&bed.root, image_id(1), chain("x", 3), 1);
    write_image(&bed.root, image_id(2), chain("x", 3), 1);
    let catalog = bed.catalog();
    // Two executions a restart adopted map image 2.
    let first = catalog.adopt(image_id(2));
    let second = catalog.adopt(image_id(2));
    catalog.reconcile();
    // The held one is offered; the idle lower one went.
    assert_eq!(offered(&catalog), vec![image_id(2)]);
    assert!(!bed.root.join(image_id(1).to_string()).exists());
    drop(first);
    drop(second);
    assert_eq!(offered(&catalog), vec![image_id(2)]);
    assert!(bed.root.join(image_id(2).to_string()).exists());
}

#[test]
fn a_held_incomplete_image_is_kept_for_its_holder_and_goes_at_its_last_lease() {
    let bed = bed();
    let one = write_image(&bed.root, image_id(1), chain("x", 3), 1);
    write_image(&bed.root, image_id(2), chain("x", 3), 1);
    make_writable(&one);
    let catalog = bed.catalog();
    let lease = catalog.adopt(image_id(1));
    catalog.reconcile();
    assert_eq!(offered(&catalog), vec![image_id(2)]);
    let view = catalog.view();
    assert_eq!(view.len(), 2);
    assert!(!view[0].offered && view[0].leases == 1);
    // Offered to nobody.
    assert_eq!(catalog.offer(&chain("x", 3)).unwrap().id, image_id(2));
    assert!(catalog.lease(image_id(1)).is_none());
    drop(lease);
    assert!(!one.exists());
    assert_eq!(catalog.view().len(), 1);
    assert_eq!(
        names(&bed.root),
        vec![image_id(2).to_string(), STAGING_DIR.to_owned()]
    );
}

#[test]
fn a_lease_adopted_and_given_back_before_the_reconcile_holds_nothing() {
    let bed = bed();
    write_image(&bed.root, image_id(1), chain("x", 3), 1);
    write_image(&bed.root, image_id(2), chain("x", 3), 1);
    let catalog = bed.catalog();
    drop(catalog.adopt(image_id(2)));
    catalog.reconcile();
    assert_eq!(offered(&catalog), vec![image_id(1)]);
    assert!(!bed.root.join(image_id(2).to_string()).exists());
}

#[test]
fn an_install_offers_a_staged_image_unless_its_chain_has_one() {
    let bed = bed();
    let catalog = bed.catalog();
    let (id, staged) = catalog.stage().unwrap();
    write_image_in(&staged, id, chain("x", 2), 1);
    assert!(
        catalog.install(&staged).is_err(),
        "no install before the reconcile"
    );
    catalog.reconcile();
    assert_eq!(catalog.install(&staged).unwrap(), Installed::Offered(id));
    assert!(!staged.exists());
    assert_eq!(catalog.offer(&chain("x", 2)).unwrap().id, id);
    // A second image of the chain is a duplicate, removed.
    let (other, staged) = catalog.stage().unwrap();
    write_image_in(&staged, other, chain("x", 2), 1);
    assert_eq!(catalog.install(&staged).unwrap(), Installed::Duplicate(id));
    assert!(!bed.root.join(other.to_string()).exists());
    // An image whose entry is not complete in place is refused and removed.
    let (broken, staged) = catalog.stage().unwrap();
    write_image_in(&staged, broken, chain("y", 1), 1);
    make_writable(&staged);
    assert!(catalog.install(&staged).is_err());
    assert!(!bed.root.join(broken.to_string()).exists());
    assert!(catalog.offer(&chain("y", 1)).is_none());
    // A directory outside the staging directory is no staged image.
    let outside = bed.data.join(ImageId::new().to_string());
    fs::create_dir_all(&outside).unwrap();
    assert!(catalog.install(&outside).is_err());
    assert_eq!(
        names(&bed.root),
        vec![id.to_string(), STAGING_DIR.to_owned()]
    );
}

#[test]
fn a_name_left_by_a_crash_between_a_removal_s_rename_and_its_removal_goes_at_the_next_reconcile() {
    let bed = bed();
    let grave = bed.root.join(format!("{}.gone", image_id(1)));
    fs::create_dir_all(&grave).unwrap();
    fs::write(grave.join(IMAGE_FILE), b"x").unwrap();
    let catalog = bed.catalog();
    assert_eq!(catalog.reconcile().removed, 1);
    assert_eq!(names(&bed.root), vec![STAGING_DIR.to_owned()]);
}

#[test]
fn an_image_a_distribution_asked_for_is_evicted_after_every_other() {
    let bed = bed();
    for n in 1..=3 {
        let dir = write_image(&bed.root, image_id(n), chain(&format!("c{n}"), 1), 1);
        let EntryFile::Parsed(mut entry) = FlatEntry::read(&dir) else {
            panic!("the entry parses");
        };
        entry.chain = crate::flat::fixture::chain_id(&format!("c{n}"));
        entry.write(&dir).unwrap();
    }
    let catalog = bed.catalog();
    catalog.reconcile();
    // Image 1 was leased least recently, but a distribution asks for its chain.
    drop(catalog.lease(image_id(1)).unwrap());
    drop(catalog.lease(image_id(2)).unwrap());
    drop(catalog.lease(image_id(3)).unwrap());
    catalog.set_asked([crate::flat::fixture::chain_id("c1")]);
    assert_eq!(
        catalog.evict(bed.device(), u64::MAX).images,
        vec![image_id(2), image_id(3), image_id(1)]
    );
}

#[test]
fn the_empty_base_of_a_length_is_made_once_and_offered_under_every_chain_of_it() {
    let bed = bed();
    let catalog = bed.catalog();
    catalog.reconcile();
    let pages = 4096u64;
    let name = agentrun_artifact_format::empty_bitmap_name(pages).to_string();
    let empty = GenerationNames {
        owned: name.clone(),
        zero: name,
        data: None,
        index: None,
    };
    let length = pages * agentrun_artifact_format::PAGE_SIZE;
    let Installed::Offered(id) = catalog
        .install_empty(crate::flat::fixture::chain_id("a"), empty.clone(), length)
        .unwrap()
    else {
        panic!("the empty base was not offered");
    };
    // An image of holes of the length, read only.
    let image = bed.root.join(id.to_string()).join(IMAGE_FILE);
    let meta = fs::metadata(&image).unwrap();
    assert_eq!(meta.len(), length);
    assert_eq!(meta.blocks(), 0, "holes only");
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o222,
        0
    );
    // Two chains of the length, each the empty generation then data of its own: both offered
    // the one image, holding their first generation.
    for tag in ["b", "c"] {
        let mut generations = vec![empty.clone()];
        generations.extend(chain(tag, 1));
        let offer = catalog.offer(&generations).unwrap();
        assert_eq!((offer.id, offer.generations), (id, 1));
        assert_eq!(offer.length, length);
    }
    // A second restore of the length finds it made.
    assert_eq!(
        catalog
            .install_empty(crate::flat::fixture::chain_id("d"), empty, length)
            .unwrap(),
        Installed::Duplicate(id)
    );
    assert_eq!(offered(&catalog), vec![id]);
}

#[test]
fn each_shard_offers_its_own_image_of_a_chain_and_a_restore_maps_its_own_shards() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("data");
    let second = dir.path().join("data-2");
    let catalog = FlatCatalog::open(&[first.clone(), second.clone()]).unwrap();
    catalog.reconcile();
    let roots = catalog.roots().to_vec();
    assert_eq!(
        catalog.root_for(&second.join("snapshots").join("s1")),
        Some(roots[1].as_path())
    );
    assert_eq!(catalog.root_for(&first.join("x")), Some(roots[0].as_path()));
    // A path in no data directory is the first's: a build always has a root.
    assert_eq!(
        catalog.root_for(Path::new("/elsewhere")),
        Some(roots[0].as_path())
    );
    let pages = 4096u64;
    let name = agentrun_artifact_format::empty_bitmap_name(pages).to_string();
    let empty = GenerationNames {
        owned: name.clone(),
        zero: name,
        data: None,
        index: None,
    };
    let length = pages * agentrun_artifact_format::PAGE_SIZE;
    let chain = crate::flat::fixture::chain_id("a");
    let Installed::Offered(in_second) = catalog
        .install_empty_in(&roots[1], chain, empty.clone(), length)
        .unwrap()
    else {
        panic!("not offered in the second shard");
    };
    let generations = std::slice::from_ref(&empty);
    assert_eq!(catalog.offer_in(generations, &roots[0]), None);
    assert_eq!(
        catalog.offer_in(generations, &roots[1]).unwrap().id,
        in_second
    );
    // The first shard makes its own: a chain is offered once in each shard.
    let Installed::Offered(in_first) = catalog
        .install_empty_in(&roots[0], chain, empty.clone(), length)
        .unwrap()
    else {
        panic!("not offered in the first shard");
    };
    assert_ne!(in_first, in_second);
    assert_eq!(
        catalog.offer_in(generations, &roots[0]).unwrap().id,
        in_first
    );
    // A restart keeps both.
    drop(catalog);
    let again = FlatCatalog::open(&[first, second]).unwrap();
    again.reconcile();
    assert_eq!(again.offer_in(generations, &roots[0]).unwrap().id, in_first);
    assert_eq!(
        again.offer_in(generations, &roots[1]).unwrap().id,
        in_second
    );
}

#[test]
fn an_image_is_made_and_offered_in_the_data_directory_of_what_it_realizes() {
    let dir = tempfile::tempdir().unwrap();
    // A second data directory inside the first.
    let first = dir.path().join("data");
    let second = first.join("disk-2");
    let catalog = FlatCatalog::open(&[first.clone(), second.clone()]).unwrap();
    catalog.reconcile();
    let roots = catalog.roots().to_vec();
    // The innermost data directory holding a checkpoint names its root; a path in none, the
    // first.
    assert_eq!(
        catalog.root_for(&first.join("snapshots").join("s1")),
        Some(roots[0].as_path())
    );
    assert_eq!(
        catalog.root_for(&second.join("snapshots").join("s2")),
        Some(roots[1].as_path())
    );
    assert_eq!(
        catalog.root_for(Path::new("/elsewhere")),
        Some(roots[0].as_path())
    );
    // A data directory is no root: nothing is staged under it.
    assert!(catalog.stage_in(&second).is_err());
    // One image of the chain in each root, each offered only in its own.
    let generations = chain("x", 2);
    let mut ids = Vec::new();
    for root in &roots {
        let (id, staged) = catalog.stage_in(root).unwrap();
        write_image_in(&staged, id, generations.clone(), 1);
        assert_eq!(catalog.install(&staged).unwrap(), Installed::Offered(id));
        assert!(
            catalog
                .view()
                .iter()
                .any(|image| image.id == id && image.dir.starts_with(root))
        );
        ids.push(id);
    }
    assert_ne!(ids[0], ids[1]);
    for (root, id) in roots.iter().zip(&ids) {
        assert_eq!(catalog.offer_in(&generations, root).unwrap().id, *id);
    }
    // A checkpoint reached through a link to its data directory is found by canonical path.
    let checkpoint = second.join("snapshots").join("s3");
    fs::create_dir_all(&checkpoint).unwrap();
    let link = dir.path().join("linked");
    std::os::unix::fs::symlink(&second, &link).unwrap();
    assert_eq!(
        catalog.root_for(&link.join("snapshots").join("s3")),
        Some(roots[1].as_path())
    );
}

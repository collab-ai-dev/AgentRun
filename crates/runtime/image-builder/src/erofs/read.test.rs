#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::erofs::{ErofsImage, write_image};
use crate::recipe::{ImageRole, Recipe};
use crate::testkit::{Kit, dir, put, tree};

#[test]
fn an_entry_is_found_by_halves_as_the_listing_has_it() {
    let mut kit = Kit::new();
    let mut root = tree();
    // No entry, a few in the inode's own block, and names over many blocks.
    for (name, count) in [("empty", 0), ("few", 5), ("many", 1_500)] {
        put(&mut root, name, dir(0o755));
        for i in 0..count {
            let file = kit.file(b"", 0o644);
            put(&mut root, &format!("{name}/file-{:05}", i * 2), file);
        }
    }
    let options =
        Recipe::new("sha256:found", ImageRole::Layer(1), &[]).erofs_options(0, Vec::new());
    let mut bytes = Vec::new();
    write_image(&root, &kit.store, &options, &mut bytes, &kit.path("found")).unwrap();
    let image = ErofsImage::open(bytes).unwrap();
    let top = image.root().unwrap();
    for (name, count) in [("empty", 0), ("few", 5), ("many", 1_500)] {
        let found = image.find(&top, name.as_bytes()).unwrap().unwrap();
        let inode = image.inode(found.nid).unwrap();
        let listed = image.read_dir(&inode).unwrap();
        assert_eq!(listed.len(), count + 2);
        for entry in &listed {
            assert_eq!(
                image.find(&inode, &entry.name).unwrap().as_ref(),
                Some(entry)
            );
        }
        for i in 0..=count {
            let between = format!("file-{:05}", i * 2 + 1);
            assert_eq!(image.find(&inode, between.as_bytes()).unwrap(), None);
        }
        for absent in ["", "!", "zzz"] {
            assert_eq!(image.find(&inode, absent.as_bytes()).unwrap(), None);
        }
    }
    let file = image.find(&top, b"few").unwrap().unwrap();
    let few = image.inode(file.nid).unwrap();
    let file = image.find(&few, b"file-00000").unwrap().unwrap();
    assert!(image.find(&image.inode(file.nid).unwrap(), b"x").is_err());
}

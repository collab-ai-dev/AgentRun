use super::{MAX_NAMED, of_ext4};
use crate::testkit::ext4_filesystem as filesystem;
use agentrun_artifact_format::Extent;

const BLOCK: usize = 4096;

fn put(image: &mut [u8], at: usize, bytes: &[u8]) {
    image[at..at + bytes.len()].copy_from_slice(bytes);
}

fn of(image: &[u8]) -> Option<Vec<Extent>> {
    let read = |offset: u64, buf: &mut [u8]| {
        assert!(offset.is_multiple_of(4096) && buf.len().is_multiple_of(4096));
        let at = offset as usize;
        buf.copy_from_slice(&image[at..at + buf.len()]);
        Ok(())
    };
    of_ext4(read, image.len() as u64).unwrap()
}

fn extent(first: u64, blocks: u64) -> Extent {
    Extent {
        offset: first * 4096,
        length: blocks * 4096,
    }
}

#[test]
fn a_mount_reads_the_descriptors_the_bitmaps_and_the_inodes_in_use() {
    // Blocks 0 and 1, both block bitmaps, the first group's inode bitmap; and its 32 inodes in
    // use, which are two blocks.
    assert_eq!(of(&filesystem()), Some(vec![extent(0, 5), extent(6, 2)]));
}

#[test]
fn a_group_whose_descriptor_says_nothing_of_what_is_unused_is_named_whole() {
    let mut image = filesystem();
    put(&mut image, 1024 + 0x64, &0u32.to_le_bytes());
    assert_eq!(of(&image), Some(vec![extent(0, 38)]));
}

#[test]
fn what_is_no_filesystem_or_cannot_be_one_has_no_list() {
    assert_eq!(of(&vec![0u8; 2048 * BLOCK]), None);
    let broken = |at: usize, bytes: &[u8]| {
        let mut image = filesystem();
        put(&mut image, at, bytes);
        of(&image)
    };
    // No blocks in a group, more blocks than the disk has, descriptors that lie apart.
    assert_eq!(broken(1024 + 0x20, &0u32.to_le_bytes()), None);
    assert_eq!(broken(1024 + 0x04, &4096u32.to_le_bytes()), None);
    assert_eq!(broken(1024 + 0x60, &0x90u32.to_le_bytes()), None);
    // An inode table past the end of the disk.
    assert_eq!(broken(BLOCK + 0x8, &2047u32.to_le_bytes()), None);
    assert_eq!(broken(BLOCK + 0x28, &1u32.to_le_bytes()), None);
}

#[test]
fn a_list_names_no_more_than_its_bound() {
    let named = super::joined(vec![(0, 40 << 20), (64 << 20, 128 << 20)]);
    let bytes: u64 = named.iter().map(|extent| extent.length).sum();
    assert_eq!(bytes, MAX_NAMED);
    assert_eq!(named.len(), 2);
}

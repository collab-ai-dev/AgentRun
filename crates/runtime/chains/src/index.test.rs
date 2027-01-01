use super::*;
use crate::cut::Cut;
use crate::testing::{BLOCK, EngineUpdater, node};

fn map(blocks: u64, owned: &[(u64, Ownership)]) -> OwnershipMap {
    let mut map = OwnershipMap::new(blocks * 4096).unwrap();
    for (block, ownership) in owned {
        map.set(*block, *ownership).unwrap();
    }
    map
}

#[test]
fn owners_from_maps_take_the_newest_owner() {
    let newest = map(8, &[(0, Ownership::Data), (1, Ownership::Zero)]);
    let older = map(
        8,
        &[
            (0, Ownership::Zero),
            (1, Ownership::Data),
            (2, Ownership::Data),
        ],
    );
    let owners = Owners::from_maps(&[newest, older]).unwrap();
    assert_eq!(owners.count(), 2);
    assert_eq!(owners.bytes(), &[1, OWNER_ZERO, 2, 0, 0, 0, 0, 0]);
    assert!(Owners::from_maps(&[map(8, &[]), map(9, &[])]).is_err());
}

#[test]
fn an_index_extended_by_a_head_equals_the_one_built_from_every_map() {
    let maps = [
        map(16, &[(3, Ownership::Data), (9, Ownership::Zero)]),
        map(
            16,
            &[
                (1, Ownership::Data),
                (3, Ownership::Zero),
                (4, Ownership::Data),
            ],
        ),
        map(
            16,
            &[
                (1, Ownership::Zero),
                (2, Ownership::Data),
                (9, Ownership::Data),
            ],
        ),
    ];
    let below = Owners::from_maps(&maps[1..]).unwrap();
    let extended = below.extend(&maps[0]).unwrap();
    assert_eq!(extended, Owners::from_maps(&maps).unwrap());
    assert!(below.extend(&map(17, &[])).is_err());
}

#[test]
fn a_fold_takes_its_folded_deltas_place_in_one_pass() {
    // Five deltas; fold positions 2..=4 (1-based) into one at position 2.
    let maps: Vec<OwnershipMap> = (0..5u64)
        .map(|k| {
            map(
                8,
                &[
                    (k, Ownership::Data),
                    (
                        5,
                        if k == 4 {
                            Ownership::Zero
                        } else {
                            Ownership::Inherit
                        },
                    ),
                ],
            )
        })
        .collect();
    let mut owners = Owners::from_maps(&maps).unwrap();
    owners.fold(2, 4);
    assert_eq!(owners.count(), 3);
    assert_eq!(owners.bytes(), &[1, 2, 2, 2, 3, OWNER_ZERO, 0, 0]);
    // The same as the owners of the folded chain's maps.
    let mut folded = map(8, &[]);
    for k in 1..4u64 {
        folded.set(k, Ownership::Data).unwrap();
    }
    let expected = Owners::from_maps(&[maps[0].clone(), folded, maps[4].clone()]).unwrap();
    assert_eq!(owners, expected);
}

#[test]
fn an_index_is_written_whole_then_read_and_built_from_the_index_below() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    updater.engine.discard(0, BLOCK).unwrap();
    Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
    let vm = drive.vm().path();
    let a = DiskChain::from_head(vm, "a.d0.cow").unwrap();
    assert!(!index_matches(&a));
    assert!(ensure_index(&a).unwrap());
    assert!(!ensure_index(&a).unwrap());
    let b = DiskChain::from_head(vm, "b.d0.cow").unwrap();
    // Built from a's index and b's map, and from every map: the same owners.
    let extended = build_owners(&b, vm).unwrap();
    assert_eq!(extended, Owners::from_maps(&maps(&b).unwrap()).unwrap());
    assert_eq!(extended.bytes()[..3], [OWNER_ZERO, 1, 0]);
    let path = write_index(vm, "b.d0.cow", b.size(), &b.inodes(), &extended).unwrap();
    assert_eq!(path, vm.join("b.d0.cow.index"));
    let (inodes, read) = read_index(vm, "b.d0.cow").unwrap();
    assert_eq!(inodes, b.inodes());
    assert_eq!(read, extended);
    assert!(index_matches(&b));
    // No temporary name is left, and the index is read-only.
    let names: Vec<_> = std::fs::read_dir(vm)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| !crate::names::is_temporary(n)),
        "{names:?}"
    );
    // An index of another count of files is refused.
    assert!(write_index(vm, "x", b.size(), &[1], &extended).is_err());
    // An index below that names other files is not used: the owners come from every map.
    std::fs::remove_file(vm.join("a.d0.cow.index")).unwrap();
    std::fs::write(vm.join("a.d0.cow.index"), b"broken").unwrap();
    assert_eq!(build_owners(&b, vm).unwrap(), extended);
    assert!(!index_matches(&a));
}

#[test]
fn whether_an_index_fits_is_read_from_its_first_page() {
    let node = node(64);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
    let vm = drive.vm().path();
    let b = DiskChain::from_head(vm, "b.d0.cow").unwrap();
    let index = vm.join("b.d0.cow.index");
    let _ = std::fs::remove_file(&index);
    assert!(!index_fits(&b));
    assert!(ensure_index(&b).unwrap());
    assert!(index_fits(&b) && index_matches(&b));
    // A byte of an owner page is no part of the question: whoever loads the page checks it.
    let mut bytes = std::fs::read(&index).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xff;
    std::fs::remove_file(&index).unwrap();
    std::fs::write(&index, &bytes).unwrap();
    assert!(index_fits(&b) && !index_matches(&b));
    // A torn file, and the index of another chain, do not fit.
    std::fs::remove_file(&index).unwrap();
    std::fs::write(&index, &bytes[..last]).unwrap();
    assert!(!index_fits(&b));
    let a = DiskChain::from_head(vm, "a.d0.cow").unwrap();
    assert!(ensure_index(&a).unwrap());
    std::fs::remove_file(&index).unwrap();
    std::fs::copy(vm.join("a.d0.cow.index"), &index).unwrap();
    assert!(!index_fits(&b));
    assert!(ensure_index(&b).unwrap());
    assert!(index_fits(&b));
}

#[test]
fn the_owners_of_a_large_disk_cost_what_its_chain_owns_and_not_its_size() {
    use std::os::unix::fs::MetadataExt as _;
    const SIZE: u64 = 256 << 30;
    let map_of = |data: std::ops::Range<u64>, zero: u64| {
        let mut map = OwnershipMap::new(SIZE).unwrap();
        map.set_range(data, Ownership::Data).unwrap();
        map.set(zero, Ownership::Zero).unwrap();
        map
    };
    // 32 MiB written in one run, and a block of zeros near the disk's end.
    let older = map_of(4_000..4_000 + 8_192, 67_000_000);
    let newest = map_of(4_095..4_097, 4_000);
    let owners = Owners::from_maps(&[newest.clone(), older.clone()]).unwrap();
    let pages: Vec<u64> = owners.pages.iter().collect();
    assert_eq!(pages, [0, 1, 2, 67_000_000 / 4_096]);
    let below = Owners::from_maps(&[older]).unwrap();
    assert_eq!(below.extend(&newest).unwrap(), owners);

    let dir = tempfile::tempdir().unwrap();
    let path = write_index(dir.path(), "a.d0.cow", SIZE, &[7, 8], &owners).unwrap();
    let written = std::fs::metadata(&path).unwrap().blocks() * 512;
    // The header, two pages of sums and the four pages of owners; a file system may add its own
    // record of where they are.
    if cfg!(target_os = "linux") {
        assert!(written <= 9 * 4_096, "{written}");
    }
    let (inodes, read) = read_index(dir.path(), "a.d0.cow").unwrap();
    assert_eq!((inodes, &read), (vec![7, 8], &owners));
    assert_eq!(read.pages, owners.pages);

    let mut folded = read;
    folded.fold(1, 2);
    assert_eq!(folded.bytes()[4_000..4_002], [OWNER_ZERO, 1]);
    assert_eq!((folded.count(), &folded.pages), (1, &owners.pages));
}

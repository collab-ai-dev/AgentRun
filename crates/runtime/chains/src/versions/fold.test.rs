use super::*;
use crate::chain::ChainReader;
use crate::index::index_fits;
use crate::testing::node;
use crate::versions::counts::count_store;

/// A store with the six sealed deltas of one chain, their names oldest first.
fn store(node: &crate::testing::Node) -> (VersionsDir, Vec<String>) {
    let (drive, names, _) = node.cuts("vm", 6);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    for name in &names {
        dir.link_delta(drive.vm().path(), name).unwrap();
    }
    (dir, names)
}

fn read(node: &crate::testing::Node, dir: &VersionsDir, head: &str) -> Vec<u8> {
    let chain = DiskChain::from_head(dir.path(), head).unwrap();
    let reader = ChainReader::open(&chain, &node.base).unwrap();
    let mut bytes = vec![0u8; reader.size() as usize];
    reader.read(0, &mut bytes).unwrap();
    bytes
}

fn merging_is_empty(node: &crate::testing::Node) -> bool {
    std::fs::read_dir(node.root.merging())
        .unwrap()
        .next()
        .is_none()
}

#[test]
fn a_placed_fold_reads_as_its_run_and_frees_what_nothing_names() {
    let node = node(16);
    let (dir, names) = store(&node);
    // Two versions: the newest, and one in the middle of the run.
    let heads = [names[5].clone(), names[2].clone()];
    let mut counted = count_store(&dir, &heads, &[]).unwrap();
    let (newest, middle) = (read(&node, &dir, &names[5]), read(&node, &dir, &names[2]));
    std::fs::write(dir.file(&index_name(&names[5])), b"stale").unwrap();
    let fold = write_fold(&node.root, &dir, &names[5], 0, 5).unwrap();
    assert_eq!(fold.parent, None);
    assert_eq!(fold.fold.level, 1);
    assert_eq!(read(&node, &dir, &names[5]), newest);
    let Placed::Yes(gone) = place_fold(&node.root, &dir, &mut counted, &names[5], &fold).unwrap()
    else {
        panic!("not placed");
    };
    // The old file of the name, and the two files that only the run named.
    assert_eq!(gone.len(), 3);
    assert!(
        gone.iter()
            .all(|path| path.starts_with(node.root.merging()))
    );
    for path in &gone {
        std::fs::remove_file(path).unwrap();
    }
    assert!(merging_is_empty(&node));
    assert_eq!(
        dir.names().unwrap(),
        [&names[0], &names[1], &names[2], &names[5]].map(Clone::clone)
    );
    assert_eq!(read(&node, &dir, &names[5]), newest);
    assert_eq!(read(&node, &dir, &names[2]), middle);
    // The counts are what an open would rebuild.
    assert_eq!(counted, count_store(&dir, &heads, &[]).unwrap());
    assert_eq!(counted.files[&names[5]].parent, None);
    assert_eq!(counted.files[&names[5]].inode, fold.fold.inode);
}

#[test]
fn a_fold_of_the_upper_files_stands_on_the_file_below_its_run() {
    let node = node(16);
    let (dir, names) = store(&node);
    let heads = [names[5].clone()];
    let mut counted = count_store(&dir, &heads, &[]).unwrap();
    let newest = read(&node, &dir, &names[5]);
    let fold = write_fold(&node.root, &dir, &names[5], 1, 3).unwrap();
    assert_eq!(fold.fold.name, names[4]);
    assert_eq!(fold.parent.as_ref(), Some(&names[1]));
    let placed = place_fold(&node.root, &dir, &mut counted, &names[5], &fold).unwrap();
    assert!(matches!(placed, Placed::Yes(ref gone) if gone.len() == 3));
    assert_eq!(read(&node, &dir, &names[5]), newest);
    assert_eq!(counted, count_store(&dir, &heads, &[]).unwrap());
    assert_eq!(counted.files[&names[1]].names, 1);
}

#[test]
fn a_fold_takes_the_indexes_above_it_along_and_no_other() {
    let node = node(16);
    let (dir, names) = store(&node);
    // The newest version stands on the run, and the one below the run does not.
    let heads = [names[5].clone(), names[0].clone()];
    for head in &heads {
        let chain = DiskChain::from_head(dir.path(), head).unwrap();
        crate::index::ensure_index(&chain).unwrap();
        assert!(index_fits(&chain));
    }
    let mut counted = count_store(&dir, &heads, &[]).unwrap();
    let fold = write_fold(&node.root, &dir, &names[5], 1, 3).unwrap();
    let placed = place_fold(&node.root, &dir, &mut counted, &names[5], &fold).unwrap();
    assert!(matches!(placed, Placed::Yes(_)));
    assert!(!dir.holds(&index_name(&names[5])));
    assert!(dir.holds(&index_name(&names[0])));
    assert_eq!(counted.files[&names[5]].index_bytes, 0);
    assert!(counted.files[&names[0]].index_bytes > 0);
    assert_eq!(counted, count_store(&dir, &heads, &[]).unwrap());
}

#[test]
fn a_fold_whose_run_changed_is_removed_and_changes_nothing() {
    let node = node(16);
    let (dir, names) = store(&node);
    let heads = [names[5].clone()];
    let mut counted = count_store(&dir, &heads, &[]).unwrap();
    let newest = read(&node, &dir, &names[5]);
    let late = write_fold(&node.root, &dir, &names[5], 0, 5).unwrap();
    let first = write_fold(&node.root, &dir, &names[5], 0, 2).unwrap();
    let Placed::Yes(gone) = place_fold(&node.root, &dir, &mut counted, &names[5], &first).unwrap()
    else {
        panic!("not placed");
    };
    for path in &gone {
        std::fs::remove_file(path).unwrap();
    }
    let before = counted.clone();
    let placed = place_fold(&node.root, &dir, &mut counted, &names[5], &late).unwrap();
    assert_eq!(placed, Placed::No);
    assert!(merging_is_empty(&node));
    assert_eq!(counted, before);
    assert_eq!(read(&node, &dir, &names[5]), newest);
    // A head that went with its version: the same answer.
    let gone_head = write_fold(&node.root, &dir, &names[2], 0, 2).unwrap();
    let mut empty = Counted::default();
    let placed = place_fold(&node.root, &dir, &mut empty, &names[2], &gone_head).unwrap();
    assert_eq!(placed, Placed::No);
    assert!(merging_is_empty(&node));
}

#[test]
fn a_new_head_is_counted_as_an_open_would_count_it() {
    let node = node(16);
    let (dir, names) = store(&node);
    let mut counted = count_store(&dir, &[names[1].clone()], &[]).unwrap();
    let linked: Vec<(String, crate::versions::counts::CountedFile)> = [&names[3], &names[2]]
        .into_iter()
        .map(|name| {
            (
                name.clone(),
                crate::versions::counts::file_of(&dir, name).unwrap(),
            )
        })
        .collect();
    counted.add_head(&names[3], linked);
    let heads = [names[1].clone(), names[3].clone()];
    let rebuilt = count_store(&dir, &heads, &[]).unwrap();
    assert_eq!(counted.files, rebuilt.files);
}

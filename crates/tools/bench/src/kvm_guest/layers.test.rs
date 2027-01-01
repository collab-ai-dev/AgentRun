use super::*;

/// A memory file of `pages` pages, each of which holds its own number.
fn memory(dir: &Path, pages: u64) -> PathBuf {
    let path = dir.join("memory");
    let bytes: Vec<u8> = (0..pages)
        .flat_map(|page| [page as u8; PAGE as usize])
        .collect();
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_layer_holds_the_pages_it_covers_and_no_two_runs_meet() {
    let dir = tempfile::tempdir().unwrap();
    let memory = memory(dir.path(), 64);
    let layer = build(&memory, dir.path(), 16).unwrap();
    let table = RunTable::decode(&std::fs::read(&layer.table).unwrap()).unwrap();
    assert_eq!((table.layers, table.file_size), (1, 64 * PAGE));
    assert_eq!(table.runs.len(), 16);
    let pages = std::fs::read(&layer.pages).unwrap();
    for run in &table.runs {
        let held = &pages[run.offset as usize..][..PAGE as usize];
        assert!(held.iter().all(|byte| u64::from(*byte) == run.first / PAGE));
    }
    assert!(
        table
            .runs
            .windows(2)
            .all(|pair| pair[0].end() < pair[1].first)
    );
}

#[test]
fn a_memory_with_no_room_for_the_runs_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let memory = memory(dir.path(), 8);
    assert!(build(&memory, dir.path(), 8).is_err());
    assert!(build(&memory, dir.path(), 0).is_err());
}

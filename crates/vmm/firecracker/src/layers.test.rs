use agentrun_cow::{Run, RunSource};

use super::*;

fn table(layers: u32, file_size: u64) -> Vec<u8> {
    RunTable {
        layers,
        file_size,
        runs: vec![Run {
            first: 0,
            length: 4096,
            source: RunSource::Layer(1),
            offset: 0,
        }],
    }
    .encode()
    .unwrap()
}

#[test]
fn a_table_and_its_layers_are_lent_table_first() {
    let dir = tempfile::tempdir().unwrap();
    let runs = dir.path().join("x.runs");
    std::fs::write(&runs, table(1, 1 << 20)).unwrap();
    let layer = dir.path().join("x.m.cow");
    std::fs::write(&layer, [0u8; 4096]).unwrap();
    let lent = MemoryLayer::open(&runs, std::slice::from_ref(&layer), Some(1 << 20)).unwrap();
    assert_eq!(lent.count(), 1);
    assert_eq!(lent.fds().len(), 2);
    assert_eq!(lent.paths().collect::<Vec<_>>(), vec![layer.as_path()]);
}

#[test]
fn a_count_or_size_that_differs_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let runs = dir.path().join("x.runs");
    std::fs::write(&runs, table(2, 1 << 20)).unwrap();
    let layer = dir.path().join("x.m.cow");
    std::fs::write(&layer, [0u8; 4096]).unwrap();
    assert!(MemoryLayer::open(&runs, std::slice::from_ref(&layer), None).is_err());
    std::fs::write(&runs, table(1, 1 << 20)).unwrap();
    assert!(MemoryLayer::open(&runs, std::slice::from_ref(&layer), Some(2 << 20)).is_err());
    std::fs::write(&runs, b"not a table").unwrap();
    assert!(MemoryLayer::open(&runs, std::slice::from_ref(&layer), None).is_err());
}

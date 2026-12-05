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

#[test]
fn each_layer_maps_at_its_payload_offset_and_one_no_run_maps_holds_no_data() {
    let dir = tempfile::tempdir().unwrap();
    let runs = dir.path().join("x.runs");
    let payload = 0x5000;
    let table = RunTable {
        layers: 2,
        file_size: 1 << 20,
        runs: vec![
            Run {
                first: 0,
                length: 4096,
                source: RunSource::Layer(1),
                offset: payload,
            },
            Run {
                first: 4096,
                length: 4096,
                source: RunSource::Zero,
                offset: 0,
            },
            Run {
                first: 0x10000,
                length: 8192,
                source: RunSource::Layer(1),
                offset: payload + 0x10000,
            },
        ],
    };
    std::fs::write(&runs, table.encode().unwrap()).unwrap();
    let newer = dir.path().join("newer.m.cow");
    let older = dir.path().join("older.m.cow");
    std::fs::write(&newer, [0u8; 4096]).unwrap();
    std::fs::write(&older, [0u8; 4096]).unwrap();
    let lent = MemoryLayer::open(&runs, &[newer.clone(), older.clone()], None).unwrap();
    let sources = lent.sources().unwrap();
    assert_eq!(sources.len(), 2);
    assert_eq!(sources[0].identity, FileIdentity::of_path(&newer).unwrap());
    assert_eq!(sources[0].shift, payload);
    assert!(sources[0].holds_data);
    assert_eq!(sources[1].identity, FileIdentity::of_path(&older).unwrap());
    assert!(!sources[1].holds_data);
}

#[test]
fn a_layer_mapped_at_two_offsets_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let runs = dir.path().join("x.runs");
    let table = RunTable {
        layers: 1,
        file_size: 1 << 20,
        runs: vec![
            Run {
                first: 0,
                length: 4096,
                source: RunSource::Layer(1),
                offset: 0x5000,
            },
            Run {
                first: 0x10000,
                length: 4096,
                source: RunSource::Layer(1),
                offset: 0x6000,
            },
        ],
    };
    std::fs::write(&runs, table.encode().unwrap()).unwrap();
    let layer = dir.path().join("x.m.cow");
    std::fs::write(&layer, [0u8; 4096]).unwrap();
    let lent = MemoryLayer::open(&runs, std::slice::from_ref(&layer), None).unwrap();
    assert!(lent.sources().is_err());
}

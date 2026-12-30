use std::io::Write;

use super::Mapping;

#[test]
fn a_mapping_reads_its_file_and_nothing_past_it() {
    let mut file = tempfile::tempfile().unwrap();
    let bytes: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
    file.write_all(&bytes).unwrap();
    let mapping = Mapping::of(&file, 10_000).unwrap();
    drop(file);
    for at in [0u64, 1, 4_095, 4_096, 9_999] {
        assert_eq!(mapping.byte(at), Some(bytes[at as usize]), "{at}");
    }
    assert_eq!(mapping.byte(10_000), None);
    assert_eq!(mapping.byte(u64::MAX), None);
}

#[test]
fn a_file_replaced_by_name_stays_as_it_was_mapped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x.index");
    std::fs::write(&path, [7u8; 4_096]).unwrap();
    let mapping = Mapping::of(&std::fs::File::open(&path).unwrap(), 4_096).unwrap();
    let next = dir.path().join("next");
    std::fs::write(&next, [9u8; 4_096]).unwrap();
    std::fs::rename(&next, &path).unwrap();
    assert_eq!(mapping.byte(100), Some(7));
}

use super::*;

#[test]
fn a_writable_apfs_volume_is_reported_as_the_whole_disk() {
    let state = evidence(Some(VolumeView {
        source: "/dev/disk3s5".to_string(),
        filesystem: "apfs".to_string(),
        read_only: false,
    }));
    assert_eq!(state.transport, RootfsTransport::WholeDisk);
    assert_eq!(state.device, "/dev/disk3s5");
    assert_eq!(state.source, "/dev/disk3s5");
    assert_eq!(state.filesystem, "apfs");
    assert!(!state.read_only);
    assert!(!state.dax);
    assert!(state.lower.is_none());
}

#[test]
fn an_unreadable_volume_is_reported_read_only_with_no_source() {
    let state = evidence(None);
    assert!(state.read_only);
    assert!(state.source.is_empty());
    assert_eq!(state.transport, RootfsTransport::WholeDisk);
}

#[test]
fn a_name_ends_at_its_nul() {
    let field: Vec<std::ffi::c_char> = b"apfs\0junk"
        .iter()
        .map(|b| *b as std::ffi::c_char)
        .collect();
    assert_eq!(name(&field), "apfs");
}

#[cfg(target_os = "macos")]
#[test]
fn this_macs_data_volume_reads_as_apfs() {
    let view = read(DATA_VOLUME).unwrap();
    assert_eq!(view.filesystem, "apfs");
    assert!(view.source.starts_with("/dev/disk"));
}

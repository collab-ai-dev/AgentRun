use agentrun_vmm_ir::test_support::{linux_spec, resizable_spec};

use super::*;

#[test]
fn the_image_is_the_memory_ceiling() {
    let fixed = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    assert_eq!(image_bytes(&fixed), 2 << 30);
    let resizable = VmDescription::new(resizable_spec("/d").unwrap()).unwrap();
    assert_eq!(image_bytes(&resizable), 4 << 30);
}

#[test]
fn an_empty_file_is_made_at_its_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m");
    let file = create_empty(&path, 1 << 20).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 1 << 20);
    assert!(create_empty(&path, 0).is_err());
}

#[test]
fn a_files_extents_are_image_offsets() {
    use std::os::unix::fs::FileExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m");
    let file = create_empty(&path, 1 << 20).unwrap();
    file.write_all_at(&[1u8; 4096], 8192 + 4096).unwrap();
    let extents = file_extents(&path, 8192, (1 << 20) - 8192).unwrap();
    assert!(
        extents.iter().any(|r| r.start <= 4096 && r.end >= 8192),
        "{extents:?}"
    );
}

#[test]
fn a_layouts_slots_are_numbered_in_file_order() {
    let layout = MemoryLayout::derive(agentrun_vmm_ir::GuestArch::X86_64, 8192, 0, 4096).unwrap();
    let slots = layout_slots(&layout);
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[1].slot, 1);
    assert_eq!(slots[1].guest_address, 4 << 30);
}

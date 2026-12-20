use super::memory_map;

#[test]
fn a_restore_s_line_names_how_its_memory_is_mapped() {
    // image, filled part, part device, device, layers
    assert_eq!(memory_map(true, true, false, false, false), "image+part");
    assert_eq!(
        memory_map(true, false, true, true, false),
        "image+part-device"
    );
    assert_eq!(memory_map(true, false, false, false, false), "image");
    assert_eq!(memory_map(false, false, true, true, false), "part-device");
    assert_eq!(memory_map(false, false, false, true, true), "layers+device");
    assert_eq!(memory_map(false, false, false, true, false), "device");
    assert_eq!(memory_map(false, false, false, false, true), "layers");
    assert_eq!(memory_map(false, false, false, false, false), "file");
}

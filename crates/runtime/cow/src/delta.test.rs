use super::*;

#[test]
fn a_one_mebibyte_delta_has_its_payload_at_12288() {
    let layout = DeltaLayout::new(1 << 20);
    assert_eq!(layout.blocks, 256);
    assert_eq!(layout.map_len, 4096);
    assert_eq!(layout.crc_len, 4096);
    assert_eq!(layout.payload_offset, 12288);
    assert_eq!(layout.map_offset(), 4096);
    assert_eq!(layout.crc_offset(), 8192);
    assert_eq!(layout.block_offset(1), 16384);
    assert_eq!(layout.file_length(), 12288 + (1 << 20));
    assert_eq!(layout.descriptor_length(), 12288);
    assert_eq!(payload_offset(1 << 20), 12288);
}

#[test]
fn the_map_and_its_crcs_round_up_to_whole_pages() {
    // One block past one map page needs a second map page.
    let layout = DeltaLayout::new(16 * (1 << 20) + 4096);
    assert_eq!(layout.blocks, 4097);
    assert_eq!(layout.map_len, 8192);
    assert_eq!(layout.map_pages(), 2);
    assert_eq!(layout.crc_len, 4096);
    assert_eq!(layout.payload_offset, 4096 + 8192 + 4096);

    let largest = DeltaLayout::new(MAX_SIZE);
    assert_eq!(largest.blocks, 64 << 20);
    assert_eq!(largest.map_len, 64 << 20);
    assert_eq!(largest.map_pages(), 16384);
    assert_eq!(largest.crc_len, 64 << 10);
    assert_eq!(largest.payload_offset, 4096 + (64 << 20) + (64 << 10));
}

#[test]
fn the_crc_of_a_hole_map_page_is_the_crc_of_zeros() {
    assert_eq!(crc32c::crc32c(&[0u8; 4096]), ZERO_MAP_PAGE_CRC);
}

#[test]
fn the_constants_are_the_formats() {
    assert_eq!(BLOCK, 4096);
    assert_eq!(HEADER, 4096);
    assert_eq!(MAP_PAGE, 4096);
    assert_eq!(MAX_SIZE, 256 * 1024 * 1024 * 1024);
    assert_eq!(MAX_LAYERS, 32);
    assert_eq!(MAX_ALLOCATE_AHEAD, 8);
    assert_eq!(&MAGIC, b"ARCOW001");
    assert_eq!(32 + MAX_PARENT_NAME, 4056);
}

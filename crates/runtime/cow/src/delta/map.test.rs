use super::*;
use crate::delta::ZERO_MAP_PAGE_CRC;

/// Two map pages: 16 MiB and one block.
const TWO_PAGES: u64 = (16 << 20) + 4096;

#[test]
fn a_new_map_inherits_every_block() {
    let map = OwnershipMap::new(1 << 20).unwrap();
    assert_eq!(map.blocks(), 256);
    assert_eq!(map.as_bytes().len(), 4096);
    assert_eq!(map.get(0), Some(Ownership::Inherit));
    assert_eq!(map.get(255), Some(Ownership::Inherit));
    assert_eq!(map.get(256), None);
    assert_eq!(map.owned().count(), 0);
    assert!(map.page_is_inherit(0));
    assert_eq!(OwnershipMap::new(0).unwrap_err().refused(), "size");
}

#[test]
fn set_and_get_agree_and_refuse_past_the_end() {
    let mut map = OwnershipMap::new(1 << 20).unwrap();
    map.set(1, Ownership::Data).unwrap();
    map.set_range(4..6, Ownership::Zero).unwrap();
    assert_eq!(map.get(1), Some(Ownership::Data));
    assert_eq!(map.get(5), Some(Ownership::Zero));
    assert_eq!(
        map.owned().collect::<Vec<_>>(),
        vec![
            (1, Ownership::Data),
            (4, Ownership::Zero),
            (5, Ownership::Zero)
        ]
    );
    assert_eq!(map.as_bytes()[1], 1);
    assert_eq!(map.as_bytes()[4], 2);
    assert_eq!(
        map.set(256, Ownership::Data).unwrap_err().refused(),
        "block"
    );
    assert_eq!(
        map.set_range(250..257, Ownership::Zero)
            .unwrap_err()
            .refused(),
        "block"
    );
    assert!(!map.page_is_inherit(0));
}

#[test]
fn a_seal_writes_the_crc_of_every_page_a_hole_included() {
    let mut map = OwnershipMap::new(TWO_PAGES).unwrap();
    map.set(4096, Ownership::Data).unwrap();
    let table = map.encode_crc_table();
    assert_eq!(table.len(), 4096);
    assert_eq!(u32_at(&table, 0), ZERO_MAP_PAGE_CRC);
    assert_eq!(u32_at(&table, 4), crc32c::crc32c(map.page(1).unwrap()));
    assert!(table[8..].iter().all(|b| *b == 0));
    let decoded = OwnershipMap::decode_sealed(TWO_PAGES, map.as_bytes(), &table).unwrap();
    assert_eq!(decoded, map);
}

#[test]
fn a_sealed_map_page_whose_crc_does_not_match_is_refused() {
    let mut map = OwnershipMap::new(1 << 20).unwrap();
    map.set(3, Ownership::Zero).unwrap();
    let table = map.encode_crc_table();
    let mut bytes = map.as_bytes().to_vec();
    bytes[3] = 1;
    let error = OwnershipMap::decode_sealed(1 << 20, &bytes, &table).unwrap_err();
    assert_eq!(error.refused(), "map_crc");
}

#[test]
fn a_map_byte_above_two_or_past_the_last_block_is_refused() {
    let size = 1 << 20;
    let check = |edit: &dyn Fn(&mut Vec<u8>)| {
        let mut bytes = vec![0u8; 4096];
        edit(&mut bytes);
        let mut table = vec![0u8; 4096];
        put(&mut table, 0, &crc32c::crc32c(&bytes).to_le_bytes());
        OwnershipMap::decode_sealed(size, &bytes, &table)
            .unwrap_err()
            .refused()
    };
    assert_eq!(check(&|b| b[7] = 3), "map_byte");
    assert_eq!(check(&|b| b[255] = 255), "map_byte");
    // Block 256 does not exist in a 1 MiB delta: its byte is padding.
    assert_eq!(check(&|b| b[256] = 1), "map_byte");
}

#[test]
fn a_map_or_crc_table_of_the_wrong_length_is_refused() {
    let map = OwnershipMap::new(1 << 20).unwrap();
    let table = map.encode_crc_table();
    assert_eq!(
        OwnershipMap::decode_sealed(1 << 20, &map.as_bytes()[..4095], &table)
            .unwrap_err()
            .refused(),
        "map"
    );
    assert_eq!(
        OwnershipMap::decode_sealed(1 << 20, map.as_bytes(), &table[..4092])
            .unwrap_err()
            .refused(),
        "map_crc"
    );
    let mut stray = table.clone();
    stray[100] = 1;
    assert_eq!(
        OwnershipMap::decode_sealed(1 << 20, map.as_bytes(), &stray)
            .unwrap_err()
            .refused(),
        "reserved"
    );
}

#[test]
fn a_sparse_reader_loads_only_the_pages_that_hold_data() {
    let mut sealed = OwnershipMap::new(TWO_PAGES).unwrap();
    sealed.set(4096, Ownership::Zero).unwrap();
    let table = sealed.encode_crc_table();
    // Page 0 is a hole: the reader passes over it and loads page 1.
    let mut loaded = OwnershipMap::new(TWO_PAGES).unwrap();
    loaded
        .load_sealed_page(1, sealed.page(1).unwrap(), &table)
        .unwrap();
    assert_eq!(loaded, sealed);
    assert_eq!(
        loaded
            .load_sealed_page(2, sealed.page(1).unwrap(), &table)
            .unwrap_err()
            .refused(),
        "map_page"
    );
    assert_eq!(
        loaded
            .load_sealed_page(0, sealed.page(1).unwrap(), &table)
            .unwrap_err()
            .refused(),
        "map_crc"
    );
}

#[test]
fn a_writer_rebuilds_allocation_first_then_its_recorded_zeros() {
    let size = 1 << 20;
    let mut recorded = vec![0u8; 4096];
    // Blocks 0 and 1 hold recorded zeros; block 1 was written again after its zero.
    recorded[0] = 2;
    recorded[1] = 2;
    // A recorded byte that is not `inherit` loads as `zero`.
    recorded[9] = 1;
    let map = OwnershipMap::rebuild_writer(size, &recorded, [1..3, 7..8]).unwrap();
    assert_eq!(
        map.owned().collect::<Vec<_>>(),
        vec![
            (0, Ownership::Zero),
            (1, Ownership::Data),
            (2, Ownership::Data),
            (7, Ownership::Data),
            (9, Ownership::Zero),
        ]
    );
    assert_eq!(
        OwnershipMap::rebuild_writer(size, &recorded, std::iter::once(255..257))
            .unwrap_err()
            .refused(),
        "payload"
    );
    recorded[4] = 3;
    assert_eq!(
        OwnershipMap::rebuild_writer(size, &recorded, [])
            .unwrap_err()
            .refused(),
        "map_byte"
    );
    assert_eq!(
        OwnershipMap::rebuild_writer(size, &recorded[..10], [])
            .unwrap_err()
            .refused(),
        "map"
    );
}

#[test]
fn ownership_bytes_are_the_tables() {
    for (byte, ownership) in [
        (0, Ownership::Inherit),
        (1, Ownership::Data),
        (2, Ownership::Zero),
    ] {
        assert_eq!(Ownership::from_byte(byte), Some(ownership));
        assert_eq!(ownership.as_byte(), byte);
    }
    assert!((3..=255).all(|b| Ownership::from_byte(b).is_none()));
}

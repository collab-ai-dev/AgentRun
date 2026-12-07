use super::*;

#[test]
fn a_part_packs_each_owned_range_that_holds_data_in_block_order() {
    let mut map = OwnershipMap::new(16 * crate::delta::BLOCK).unwrap();
    // Blocks 1..3 data and 3 zero: one range. Block 6 zero alone: not packed. 9 and 11 data.
    map.set_range(1..3, Ownership::Data).unwrap();
    map.set_range(3..4, Ownership::Zero).unwrap();
    map.set_range(6..7, Ownership::Zero).unwrap();
    map.set_range(9..10, Ownership::Data).unwrap();
    map.set_range(11..12, Ownership::Data).unwrap();
    let packing = Packing::of(&map);
    assert_eq!(packing.device_block(1), Some(0));
    assert_eq!(packing.device_block(3), Some(2));
    assert_eq!(packing.device_block(6), None);
    assert_eq!(packing.device_block(9), Some(3));
    assert_eq!(packing.device_block(10), None);
    assert_eq!(packing.device_block(11), Some(4));
    assert_eq!(packing.blocks(), 5);
    assert_eq!(part_device_name(0), "memory.part.0.dev");
}

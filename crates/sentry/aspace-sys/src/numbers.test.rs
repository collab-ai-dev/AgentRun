use super::*;

#[test]
fn slots_and_pages() {
    assert_eq!(slot_of(0), Some((0, 0)));
    assert_eq!(slot_of(511), Some((0, 511)));
    assert_eq!(slot_of(512), Some((1, 0)));
    assert_eq!(slot_of(262_143), Some((511, 511)));
    assert_eq!(slot_of(262_144), None);
    assert_eq!(page_offset(0), 0x20000);
    assert_eq!(page_offset(3), 0x23000);
    assert_eq!(MAX_NUMBERS, 262_144);
}

#[test]
fn slot_values() {
    let file = NumberSlot::file(41, 7).map(|s| s.0);
    assert_eq!(file, Some((7 << 20) | 42));
    assert_eq!(
        NumberSlot((7 << 20) | 42).named(),
        Named::File { fd: 41, serial: 7 }
    );
    let sink = NumberSlot::sink(9);
    assert_eq!(sink.map(|s| s.named()), Some(Named::Sink { serial: 9 }));
    assert_eq!(NumberSlot::EMPTY.named(), Named::Nothing);
    // A descriptor whose number plus one is not below the sink value has no slot.
    assert_eq!(NumberSlot::file(0xF_FFFE, 1), None);
    assert!(NumberSlot::file(0xF_FFFD, 1).is_some());
    assert_eq!(NumberSlot::file(-1, 1), None);
    assert_eq!(NumberSlot::file(3, MAX_SERIAL + 1), None);
    assert_eq!(
        NumberSlot::file(3, MAX_SERIAL).map(|s| s.named()),
        Some(Named::File {
            fd: 3,
            serial: MAX_SERIAL
        })
    );
}

#[test]
fn the_waiter_hash() {
    assert_eq!(WAITER_TABLE_OFFSET, 0x10000);
    for addr in [0u64, 4, 0x7fff_ffff_fffc, u64::MAX] {
        assert!(waiter_slot(addr) < WAITER_SLOTS);
    }
    assert_eq!(waiter_slot(0), 0);
    assert_eq!(waiter_slot(4), (WAITER_HASH >> 54) as usize);
    // The low two bits of an address do not change its slot.
    assert_eq!(waiter_slot(0x1000), waiter_slot(0x1003));
}

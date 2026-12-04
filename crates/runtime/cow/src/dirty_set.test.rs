use super::*;

fn sample() -> DirtySet {
    let mut first = DirtySlot::new(0, 0, 128 * 4096, 0x7f00_0000_0000, 4096).unwrap();
    for page in [0, 63, 64, 127] {
        first.mark(page).unwrap();
    }
    // A slot whose last word is partly used: 70 pages.
    let mut second = DirtySlot::new(3, 1 << 32, 70 * 4096, 0x7f10_0000_0000, 4096).unwrap();
    second.mark(69).unwrap();
    DirtySet {
        page_size: 4096,
        slots: vec![first, second],
    }
}

fn refused(bytes: &[u8]) -> &'static str {
    DirtySet::decode(bytes).unwrap_err().refused()
}

#[test]
fn a_set_round_trips_and_lists_its_written_pages() {
    let set = sample();
    let bytes = set.encode().unwrap();
    assert_eq!(bytes.len(), set.encoded_len());
    assert_eq!(bytes.len(), 24 + (40 + 16) + (40 + 16));
    assert_eq!(DirtySet::decode(&bytes).unwrap(), set);
    let first = &set.slots[0];
    assert_eq!(
        first.written_pages().collect::<Vec<_>>(),
        vec![0, 63, 64, 127]
    );
    assert_eq!(first.written_count(), 4);
    assert!(first.is_written(63));
    assert!(!first.is_written(62));
    assert!(!first.is_written(1 << 40));
    assert_eq!(set.slots[1].written_pages().collect::<Vec<_>>(), vec![69]);
    let empty = DirtySet {
        page_size: 1 << 21,
        slots: Vec::new(),
    };
    assert_eq!(DirtySet::decode(&empty.encode().unwrap()).unwrap(), empty);
}

#[test]
fn a_page_past_the_slot_is_refused() {
    let mut slot = DirtySlot::new(0, 0, 70 * 4096, 0, 4096).unwrap();
    assert_eq!(slot.words.len(), 2);
    assert_eq!(slot.mark(128).unwrap_err().refused(), "page");
    // Page 100 has a bit in the last word but no page in the slot.
    slot.mark(100).unwrap();
    let set = DirtySet {
        page_size: 4096,
        slots: vec![slot],
    };
    assert_eq!(set.encode().unwrap_err().refused(), "bitmap");
}

#[test]
fn a_bad_magic_or_a_newer_version_is_refused() {
    let mut bytes = sample().encode().unwrap();
    bytes[..8].copy_from_slice(b"ARDIRTY2");
    assert!(matches!(
        DirtySet::decode(&bytes),
        Err(FormatError::Version { .. })
    ));
    bytes[..8].copy_from_slice(b"ARRUN001");
    assert!(matches!(
        DirtySet::decode(&bytes),
        Err(FormatError::Magic { .. })
    ));
}

#[test]
fn a_page_size_that_is_not_a_power_of_two_is_refused() {
    for size in [0u64, 3000, 4097] {
        let mut bytes = sample().encode().unwrap();
        put(&mut bytes, 8, &size.to_le_bytes());
        assert_eq!(refused(&bytes), "page_size", "{size}");
    }
    assert_eq!(
        DirtySlot::new(0, 0, 4096, 0, 0).unwrap_err().refused(),
        "page_size"
    );
}

#[test]
fn more_than_4096_slots_are_refused() {
    let mut bytes = sample().encode().unwrap();
    put(&mut bytes, 16, &4097u64.to_le_bytes());
    assert_eq!(refused(&bytes), "slots");
    // A count the file does not hold is a short file, and reserves nothing past the input.
    put(&mut bytes, 16, &4096u64.to_le_bytes());
    assert!(matches!(
        DirtySet::decode(&bytes),
        Err(FormatError::Length { .. })
    ));
}

#[test]
fn a_short_file_is_refused() {
    let bytes = sample().encode().unwrap();
    for len in [0, 7, 8, 23, 24, 30, 64, bytes.len() - 1] {
        assert!(
            matches!(
                DirtySet::decode(&bytes[..len]),
                Err(FormatError::Length { .. }) | Err(FormatError::Magic { .. })
            ),
            "{len}"
        );
    }
}

#[test]
fn a_word_count_that_does_not_match_the_size_is_refused() {
    let mut bytes = sample().encode().unwrap();
    put(&mut bytes, 24 + 32, &3u64.to_le_bytes());
    assert_eq!(refused(&bytes), "words");
    let mut bytes = sample().encode().unwrap();
    // A size that is not a multiple of the page size.
    put(&mut bytes, 24 + 16, &(128 * 4096 + 1u64).to_le_bytes());
    assert_eq!(refused(&bytes), "words");
    assert_eq!(
        DirtySlot::new(0, 0, 4097, 0, 4096).unwrap_err().refused(),
        "words"
    );
}

#[test]
fn non_zero_padding_is_refused() {
    let mut bytes = sample().encode().unwrap();
    bytes[24 + 7] = 0x80;
    assert_eq!(refused(&bytes), "padding");
}

#[test]
fn bytes_after_the_last_slot_are_refused() {
    let mut bytes = sample().encode().unwrap();
    bytes.push(0);
    assert_eq!(refused(&bytes), "trailing");
}

#[test]
fn a_bit_past_the_last_page_is_refused() {
    let mut bytes = sample().encode().unwrap();
    // The second slot's last word: 70 pages use bits 0..6 of word 1.
    let last_word = bytes.len() - 8;
    bytes[last_word] |= 1 << 6;
    assert_eq!(refused(&bytes), "bitmap");
}

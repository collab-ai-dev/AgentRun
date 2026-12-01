use super::*;
use crate::error::FormatError;

/// Two owner pages: 32 MiB, 8192 blocks.
const SIZE: u64 = 32 << 20;

fn owners() -> Vec<u8> {
    let mut owners = vec![0u8; 8192];
    owners[0] = 1;
    owners[5] = OWNER_ZERO;
    owners[4096 + 7] = 2;
    owners
}

fn index() -> Vec<u8> {
    ChainIndex::encode(SIZE, &[1001, 1000], &owners()).unwrap()
}

/// The index's bytes after `edit`, with the header CRC written again.
fn edited(edit: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut bytes = index();
    edit(&mut bytes);
    let crc = crc_without(&bytes[..PAGE], CRC_AT);
    put(&mut bytes, CRC_AT, &crc.to_le_bytes());
    bytes
}

fn attach_refused(bytes: &[u8]) -> &'static str {
    ChainIndex::attach(bytes).unwrap_err().refused()
}

#[test]
fn an_index_round_trips_and_answers_each_owner() {
    let bytes = index();
    let layout = IndexLayout::new(SIZE);
    assert_eq!(layout.owner_pages, 2);
    assert_eq!(layout.owners_offset, 8192);
    assert_eq!(bytes.len() as u64, layout.file_length);
    assert_eq!(bytes[PAGE_BITS_AT], 0b11);

    let index = ChainIndex::decode(&bytes).unwrap();
    assert_eq!(index.size(), SIZE);
    assert_eq!(index.count(), 2);
    assert_eq!(index.inodes(), &[1001, 1000]);
    assert_eq!(index.owner(0).unwrap(), Owner::Layer(1));
    assert_eq!(index.owner(5).unwrap(), Owner::Zero);
    assert_eq!(index.owner(4096 + 7).unwrap(), Owner::Layer(2));
    assert_eq!(index.owner(1).unwrap(), Owner::Base);
    assert_eq!(index.owner(8192).unwrap_err().refused(), "block");
    assert_eq!(index.to_owner_bytes().unwrap(), owners());
    let listed: Vec<_> = index.owners().map(Result::unwrap).collect();
    assert_eq!(
        listed,
        vec![
            (0, Owner::Layer(1)),
            (5, Owner::Zero),
            (4103, Owner::Layer(2))
        ]
    );
}

#[test]
fn a_page_of_base_owners_is_a_hole_with_a_zero_crc() {
    let mut owners = owners();
    owners[4096 + 7] = 0;
    let bytes = ChainIndex::encode(SIZE, &[1001, 1000], &owners).unwrap();
    assert_eq!(bytes[PAGE_BITS_AT], 0b01);
    assert_eq!(u32_at(&bytes, PAGE + 4), 0);
    assert!(bytes[8192 + PAGE..].iter().all(|b| *b == 0));
    let index = ChainIndex::decode(&bytes).unwrap();
    assert_eq!(index.owner(4096 + 7).unwrap(), Owner::Base);
}

#[test]
fn an_attach_reads_no_owner_page_and_a_bad_page_fails_only_its_lookups() {
    let mut bytes = index();
    // Damage the second owner page; the attach still succeeds.
    bytes[8192 + PAGE + 100] = 1;
    let index = ChainIndex::attach(&bytes).unwrap();
    assert_eq!(index.owner(0).unwrap(), Owner::Layer(1));
    let error = index.owner(4096 + 7).unwrap_err();
    assert!(matches!(error, FormatError::Checksum { .. }));
    assert_eq!(error.refused(), "page_crc");
    // A failed check is not remembered as passed.
    assert_eq!(index.owner(4096).unwrap_err().refused(), "page_crc");
    assert_eq!(
        ChainIndex::decode(&bytes).unwrap_err().refused(),
        "page_crc"
    );
}

#[test]
fn an_owner_past_the_chain_fails_the_lookup_that_reaches_it() {
    let mut bytes = index();
    let at = 8192 + 9;
    bytes[at] = 3;
    let crc = crc32c::crc32c(&bytes[8192..8192 + PAGE]);
    put(&mut bytes, PAGE, &crc.to_le_bytes());
    let index = ChainIndex::attach(&bytes).unwrap();
    assert_eq!(index.owner(0).unwrap(), Owner::Layer(1));
    assert_eq!(index.owner(9).unwrap_err().refused(), "owner");
    assert_eq!(ChainIndex::decode(&bytes).unwrap_err().refused(), "owner");
}

#[test]
fn the_header_rules_are_checked_at_attach() {
    let mut other = index();
    other[..8].copy_from_slice(b"ARCIX002");
    assert!(matches!(
        ChainIndex::attach(&other),
        Err(FormatError::Version { .. })
    ));
    let mut crc = index();
    crc[100] = 1;
    assert_eq!(attach_refused(&crc), "header_crc");
    assert_eq!(attach_refused(&index()[..4000]), "header");
    assert_eq!(attach_refused(&edited(|b| b[COUNT_AT] = 0)), "count");
    assert_eq!(attach_refused(&edited(|b| b[COUNT_AT] = 33)), "count");
    // The count names three files but the header holds two inodes.
    assert_eq!(attach_refused(&edited(|b| b[COUNT_AT] = 3)), "inodes");
    assert_eq!(
        attach_refused(&edited(|b| put(b, INODES_AT + 8 * 5, &7u64.to_le_bytes()))),
        "inodes"
    );
    assert_eq!(attach_refused(&edited(|b| b[17] = 1)), "reserved");
    assert_eq!(attach_refused(&edited(|b| b[63] = 1)), "reserved");
    assert_eq!(attach_refused(&edited(|b| b[4095] = 1)), "reserved");
    // Only two owner pages exist.
    assert_eq!(
        attach_refused(&edited(|b| b[PAGE_BITS_AT] |= 0b100)),
        "page_bits"
    );
    assert_eq!(
        attach_refused(&edited(|b| b[PAGE_BITS_AT + 2047] = 0x80)),
        "page_bits"
    );
    assert_eq!(
        attach_refused(&edited(|b| put(b, 8, &(64u64 << 20).to_le_bytes()))),
        "file_length"
    );
    assert_eq!(attach_refused(&edited(|b| b.push(0))), "file_length");
    assert_eq!(
        attach_refused(&edited(|b| put(b, 8, &4097u64.to_le_bytes()))),
        "size"
    );
}

#[test]
fn the_crc_table_is_checked_at_attach() {
    // A page whose bit is clear has a zero CRC.
    let mut owners = owners();
    owners[4096 + 7] = 0;
    let mut bytes = ChainIndex::encode(SIZE, &[1001, 1000], &owners).unwrap();
    put(&mut bytes, PAGE + 4, &1u32.to_le_bytes());
    assert_eq!(attach_refused(&bytes), "page_crc");
    // Bytes past the last CRC entry are reserved.
    let mut bytes = index();
    bytes[PAGE + 8] = 1;
    assert_eq!(attach_refused(&bytes), "reserved");
}

#[test]
fn a_page_marked_as_owned_that_holds_only_the_base_is_refused_by_a_full_decode() {
    let mut owners = owners();
    owners[4096 + 7] = 0;
    let bytes = ChainIndex::encode(SIZE, &[1001, 1000], &owners).unwrap();
    let marked = {
        let mut b = bytes.clone();
        b[PAGE_BITS_AT] |= 0b10;
        let crc = crc32c::crc32c(&b[8192 + PAGE..8192 + 2 * PAGE]);
        put(&mut b, PAGE + 4, &crc.to_le_bytes());
        let crc = crc_without(&b[..PAGE], CRC_AT);
        put(&mut b, CRC_AT, &crc.to_le_bytes());
        b
    };
    let index = ChainIndex::attach(&marked).unwrap();
    assert_eq!(index.owner(4096 + 7).unwrap(), Owner::Base);
    assert_eq!(
        ChainIndex::decode(&marked).unwrap_err().refused(),
        "page_bits"
    );
}

#[test]
fn the_encoder_refuses_what_the_decoder_refuses() {
    let refused = |size: u64, inodes: &[u64], owners: &[u8]| {
        ChainIndex::encode(size, inodes, owners)
            .unwrap_err()
            .refused()
    };
    assert_eq!(refused(SIZE, &[], &owners()), "count");
    assert_eq!(refused(SIZE, &[1; 33], &owners()), "count");
    assert_eq!(refused(SIZE, &[1001, 0], &owners()), "inodes");
    assert_eq!(refused(SIZE, &[1001, 1000], &owners()[..100]), "owners");
    assert_eq!(refused(SIZE, &[1001], &owners()), "owner");
    assert_eq!(refused(0, &[1001], &[]), "size");
}

#[test]
fn owner_bytes_are_the_table() {
    assert_eq!(Owner::from_byte(0, 2), Some(Owner::Base));
    assert_eq!(Owner::from_byte(1, 2), Some(Owner::Layer(1)));
    assert_eq!(Owner::from_byte(2, 2), Some(Owner::Layer(2)));
    assert_eq!(Owner::from_byte(3, 2), None);
    assert_eq!(Owner::from_byte(254, 32), None);
    assert_eq!(Owner::from_byte(255, 2), Some(Owner::Zero));
    assert_eq!(Owner::Zero.as_byte(), 255);
}

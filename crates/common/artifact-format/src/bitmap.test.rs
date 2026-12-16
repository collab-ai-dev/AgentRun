use super::GenerationBitmap;
use crate::error::Refusal;

#[test]
fn rank_counts_the_set_pages_before_a_page() {
    let pages = 64 * 40 + 3;
    let mut bitmap = GenerationBitmap::new(pages);
    let set: Vec<u64> = (0..pages).filter(|p| p % 7 == 0 || p % 64 == 63).collect();
    for &p in &set {
        bitmap.set(p);
    }
    let decoded = GenerationBitmap::decode(&bitmap.encode(), pages).unwrap();
    assert_eq!(decoded, bitmap);
    for page in 0..=pages {
        let expected = set.iter().filter(|&&p| p < page).count() as u64;
        assert_eq!(decoded.rank(page), expected, "page {page}");
        assert_eq!(bitmap.rank(page), expected, "page {page}");
    }
    assert_eq!(decoded.iter_ones().collect::<Vec<_>>(), set);
    assert_eq!(decoded.count_ones(), set.len() as u64);
}

#[test]
fn a_bitmap_of_whole_rank_blocks_ranks_its_end() {
    let pages = 64 * 32;
    let mut bitmap = GenerationBitmap::new(pages);
    bitmap.set(pages - 1);
    let decoded = GenerationBitmap::decode(&bitmap.encode(), pages).unwrap();
    assert_eq!(decoded.rank(pages), 1);
}

#[test]
fn a_bit_past_the_end_a_bad_crc_or_length_is_refused() {
    let mut bytes = GenerationBitmap::new(70).encode();
    bytes[8] = 0x80;
    let crc = crc32c::crc32c(&bytes[..16]);
    bytes[16..].copy_from_slice(&crc.to_le_bytes());
    assert_eq!(
        GenerationBitmap::decode(&bytes, 70).unwrap_err().refusal(),
        Refusal::BitsPastEnd
    );
    bytes[0] = 1;
    assert_eq!(
        GenerationBitmap::decode(&bytes, 70).unwrap_err().refusal(),
        Refusal::Crc
    );
    assert_eq!(
        GenerationBitmap::decode(&bytes, 200).unwrap_err().refusal(),
        Refusal::Length
    );
}

#[test]
fn every_page_sets_each_page_and_ranks_as_set_bit_by_bit() {
    for pages in [1u64, 63, 64, 65, 16 * 64 + 7, 100_000] {
        let full = GenerationBitmap::every_page(pages);
        let mut built = GenerationBitmap::new(pages);
        for page in 0..pages {
            built.set(page);
        }
        assert_eq!(full.encode(), built.encode(), "{pages} pages");
        assert_eq!(full.count_ones(), pages);
        assert_eq!(full.rank(pages - 1), built.rank(pages - 1));
        assert_eq!(
            GenerationBitmap::decode(&full.encode(), pages).unwrap(),
            full
        );
    }
}

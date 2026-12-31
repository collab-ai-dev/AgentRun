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
    let crc = crate::crc32c(&bytes[..16]);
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

#[test]
fn a_bitmap_contains_another_page_by_page_and_not_by_count() {
    let of = |pages: &[u64]| {
        let mut bitmap = GenerationBitmap::new(130);
        pages.iter().for_each(|&page| bitmap.set(page));
        bitmap
    };
    let owned = of(&[5, 64, 129]);
    for inside in [of(&[]), of(&[5]), of(&[64, 129]), owned.clone()] {
        assert!(owned.contains(&inside));
    }
    assert!(
        !owned.contains(&of(&[0])),
        "fewer pages, and not one of these"
    );
    assert!(!owned.contains(&of(&[5, 128])));
    assert!(
        !owned.contains(&GenerationBitmap::new(131)),
        "of another image"
    );
}

#[test]
fn words_make_the_bitmap_that_its_bits_make() {
    let mut bits = GenerationBitmap::new(1_100);
    for page in (0..1_100).filter(|page| page % 7 == 0 || page % 64 == 63) {
        bits.set(page);
    }
    let words = |bitmap: &GenerationBitmap| (0..18).map(|w| bitmap.word(w)).collect::<Vec<_>>();
    assert_eq!(GenerationBitmap::from_words(1_100, words(&bits)), bits);
    // Too few words are zeros, bits past the end and words past it are none.
    let short = GenerationBitmap::from_words(130, [u64::MAX]);
    assert_eq!(short.count_ones(), 64);
    let long = GenerationBitmap::from_words(130, [u64::MAX; 9]);
    assert_eq!(long, GenerationBitmap::every_page(130));
    assert_eq!((long.word(2), long.word(3)), (3, 0));
    assert_eq!(long.rank(130), 130);
}

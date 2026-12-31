use agentrun_artifact_format::{GenerationData, PAGE_SIZE};
use agentrun_error::ErrorExt;

use super::*;
use crate::fetch::tests::{data, object, zfile};

fn bitmap(pages: u64, set: &[u64]) -> Vec<u8> {
    let mut bitmap = GenerationBitmap::new(pages);
    set.iter().for_each(|&page| bitmap.set(page));
    bitmap.encode()
}

/// A compressed generation of pages 3, 4 and 9, the last of them zero, with its objects' bytes.
fn compressed() -> (Generation, [Vec<u8>; 3]) {
    let (file, index) = zfile(&data(2));
    let object = |n: u8, size: usize| object(n, size as u64);
    let (owned, zero) = (bitmap(16, &[3, 4, 9]), bitmap(16, &[9]));
    let generation = Generation {
        owned: object(1, owned.len()),
        zero: object(2, zero.len()),
        data: GenerationData::Zfile {
            codec: agentrun_artifact_format::FrameCodec::Lz4,
            object: object(3, file.len()),
            index: object(4, index.len()),
        },
        owned_pages: 3,
        zero_pages: 1,
    };
    (generation, [owned, zero, index])
}

#[test]
fn a_decoded_generation_lasts_as_long_as_a_reader_has_it() {
    let (generation, [owned, zero, index]) = compressed();
    let decoded = DecodedGeneration::decode(&generation, 16, &owned, &zero, Some(&index)).unwrap();
    assert_eq!(decoded.pages.data_index(4), 1);
    assert!(
        decoded
            .fetch
            .object_range(0, 2)
            .is_some_and(|range| range.end > PAGE_SIZE / 64)
    );
    let weak = decoded.downgrade();
    let reader = (Arc::clone(&decoded.pages), decoded.fetch.clone());
    drop(decoded);
    let again = weak.upgrade().unwrap();
    assert!(Arc::ptr_eq(&again.pages, &reader.0));
    let (PageFetch::Zfile { frames: a, .. }, PageFetch::Zfile { frames: b, .. }) =
        (&again.fetch, &reader.1)
    else {
        panic!("a compressed generation");
    };
    assert!(Arc::ptr_eq(a, b), "its readers keep frames together");
    drop(again);
    drop(reader);
    assert!(weak.upgrade().is_none());
}

#[test]
fn counts_that_are_not_the_bitmaps_and_damaged_bytes_are_refused() {
    let (generation, [owned, zero, index]) = compressed();
    let misstated = Generation {
        owned_pages: 4,
        zero_pages: 2,
        ..generation.clone()
    };
    let refused = DecodedGeneration::decode(&misstated, 16, &owned, &zero, Some(&index));
    assert!(refused.unwrap_err().to_string().contains("other counts"));
    let mut damaged = owned.clone();
    damaged[0] ^= 1;
    let error = DecodedGeneration::decode(&generation, 16, &damaged, &zero, Some(&index));
    assert!(
        matches!(error.unwrap_err(), PagerError::Format { source, .. } if source.is_retryable())
    );
    assert!(DecodedGeneration::decode(&generation, 16, &owned, &zero, None).is_err());
}

//! Documents and bitmaps as a store or another node may hand them over: damaged, cut and made up.
//! A decoder refuses one, or reads a document that its own encoder writes and reads back the same.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::OnceLock;

use agentrun_artifact_format::json::Reader;
use agentrun_artifact_format::{
    DiskChainDocument, GenerationBitmap, ImageReads, Manifest, MemoryChainDocument, PublicationRoot,
};
use proptest::prelude::*;

fn vector(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/artifacts")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The encoding that a valid vector states for its document.
fn encoding(name: &str) -> Vec<u8> {
    let vector: serde_json::Value = serde_json::from_slice(&vector(name)).unwrap();
    vector["encoding"].as_str().unwrap().as_bytes().to_vec()
}

/// One valid document of each kind, and the stored roots.
fn valid() -> &'static [(Kind, Vec<u8>)] {
    static VALID: OnceLock<Vec<(Kind, Vec<u8>)>> = OnceLock::new();
    VALID.get_or_init(|| {
        vec![
            (Kind::Memory, encoding("memory-manifest.valid.json")),
            (Kind::Disk, encoding("block-manifest.valid.json")),
            (Kind::Manifest, encoding("manifest.valid.json")),
            (Kind::ImageReads, encoding("image-reads.valid.json")),
            (Kind::Root, vector("root.valid.bin")),
            (Kind::Root, vector("root.valid-base.bin")),
            (Kind::Root, vector("root.valid-image-reads.bin")),
        ]
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Memory,
    Disk,
    Manifest,
    ImageReads,
    Root,
}

/// Whether `bytes` read as a document of `kind`; one that does is written and read back.
fn reads(kind: Kind, bytes: &[u8]) -> bool {
    macro_rules! again {
        ($document:ty) => {{
            let Ok(read) = <$document>::decode(bytes) else {
                return false;
            };
            assert_eq!(read.bytes(), bytes, "a decoder keeps what it read");
            let written = read.into_parts().0.freeze().unwrap();
            let back = <$document>::decode(written.bytes()).unwrap();
            assert_eq!(back.document(), written.document());
            assert_eq!(back.bytes(), written.bytes());
        }};
    }
    match kind {
        Kind::Memory => again!(MemoryChainDocument),
        Kind::Disk => again!(DiskChainDocument),
        Kind::Manifest => again!(Manifest),
        Kind::ImageReads => again!(ImageReads),
        Kind::Root => {
            let Ok(read) = PublicationRoot::decode(bytes) else {
                return false;
            };
            let carried: Vec<&[u8]> = read.carried().map(|(_, bytes)| bytes).collect();
            for ((object, bytes), named) in read.carried().zip(&read.root().bundle) {
                assert_eq!((object, bytes.len() as u64), (named, named.size));
            }
            let written = read.root().encode(&carried).unwrap();
            let back = PublicationRoot::decode(&written).unwrap();
            assert_eq!(back.root(), read.root());
        }
    }
    true
}

/// What is done to a document's bytes at a place of them.
#[derive(Clone, Debug)]
enum Damage {
    Byte(u8),
    /// A number at or past a limit, in the place of the number that stands there.
    Number(u64),
    /// This many bytes taken out.
    Gone(usize),
    /// This many bytes written twice.
    Twice(usize),
}

fn damage() -> impl Strategy<Value = Vec<(prop::sample::Index, Damage)>> {
    let bytes = prop_oneof![any::<u8>(), (0..12usize).prop_map(|i| b"0129{}[],\":n"[i])];
    let number = prop_oneof![
        any::<u64>(),
        (0..64u32, 0..3u64).prop_map(|(bit, less)| (1u64 << bit).saturating_sub(less))
    ];
    let one = prop_oneof![
        bytes.prop_map(Damage::Byte),
        number.prop_map(Damage::Number),
        (1..80usize).prop_map(Damage::Gone),
        (1..200usize).prop_map(Damage::Twice),
    ];
    prop::collection::vec((any::<prop::sample::Index>(), one), 1..4)
}

fn damaged(mut bytes: Vec<u8>, damage: &[(prop::sample::Index, Damage)]) -> Vec<u8> {
    for (place, what) in damage {
        let at = place.index(bytes.len());
        let from = |length: usize| at..(at + length).min(bytes.len());
        match what {
            Damage::Byte(byte) => bytes[at] = *byte,
            Damage::Number(number) => {
                let Some(first) = bytes[at..].iter().position(u8::is_ascii_digit) else {
                    continue;
                };
                let digits = (bytes[at + first..].iter())
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                let range = at + first..at + first + digits;
                bytes.splice(range, number.to_string().into_bytes());
            }
            Damage::Gone(length) => {
                let range = from(*length);
                if range.len() < bytes.len() {
                    bytes.drain(range);
                }
            }
            Damage::Twice(length) => {
                let again = bytes[from(*length)].to_vec();
                bytes.splice(at..at, again);
            }
        }
    }
    bytes
}

/// A bitmap of up to a few words' pages with some of them set.
fn bitmap() -> impl Strategy<Value = (u64, Vec<u64>)> {
    (0..300u64).prop_flat_map(|pages| (Just(pages), prop::collection::vec(0..pages.max(1), 0..40)))
}

#[test]
fn every_valid_document_is_written_and_read_back() {
    for (kind, bytes) in valid() {
        assert!(reads(*kind, bytes), "{kind:?}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn a_damaged_document_reads_or_is_refused(
        which in any::<prop::sample::Index>(),
        damage in damage(),
    ) {
        let (kind, bytes) = &valid()[which.index(valid().len())];
        reads(*kind, &damaged(bytes.clone(), &damage));
    }

    /// No document ends early: each of its beginnings is refused.
    #[test]
    fn a_document_that_is_cut_is_refused(
        which in any::<prop::sample::Index>(),
        at in any::<prop::sample::Index>(),
    ) {
        let (kind, bytes) = &valid()[which.index(valid().len())];
        prop_assert!(!reads(*kind, &bytes[..at.index(bytes.len())]));
    }

    #[test]
    fn bytes_that_are_no_document_are_refused(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        for kind in [Kind::Memory, Kind::Disk, Kind::Manifest, Kind::ImageReads, Kind::Root] {
            prop_assert!(!reads(kind, &bytes));
        }
        // The values of a document are read by this, whatever they are.
        if let Ok(mut reader) = Reader::new(&bytes) {
            let _ = reader.raw_value();
        }
    }

    #[test]
    fn a_bitmap_reads_back_and_no_damaged_one_does(
        (pages, set) in bitmap(),
        at in any::<prop::sample::Index>(),
        flip in 1..=255u8,
        cut in any::<prop::sample::Index>(),
    ) {
        let mut bitmap = GenerationBitmap::new(pages);
        for page in set.into_iter().filter(|page| *page < pages) {
            bitmap.set(page);
        }
        let mut bytes = bitmap.encode();
        prop_assert_eq!(bytes.len() as u64, GenerationBitmap::encoded_len(pages));
        let read = GenerationBitmap::decode(&bytes, pages).unwrap();
        for page in 0..pages {
            prop_assert_eq!(read.get(page), bitmap.get(page));
        }
        prop_assert!(GenerationBitmap::decode(&bytes[..cut.index(bytes.len())], pages).is_err());
        let at = at.index(bytes.len());
        bytes[at] ^= flip;
        prop_assert!(GenerationBitmap::decode(&bytes, pages).is_err());
    }
}

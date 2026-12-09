use agentrun_identity::ChainIdentity;

use super::{IMAGE_READ_BLOCK, ImageReads, ImageRecord, MAX_IMAGE_READS, MAX_IMAGE_READS_IMAGES};
use crate::error::Refusal;
use crate::names::Extent;

fn run(offset: u64, length: u64) -> Extent {
    Extent { offset, length }
}

fn record(image: &[u8], reads: Vec<Extent>) -> ImageRecord {
    ImageRecord {
        image: ChainIdentity::of_bytes(image),
        reads,
    }
}

#[test]
fn a_document_freezes_to_its_one_spelling_and_decodes_back() {
    let document = ImageReads {
        images: vec![
            record(b"metadata", vec![run(0, 8192), run(1 << 20, 4096)]),
            record(b"layer", vec![run(65536, 16384)]),
        ],
    };
    let frozen = document.clone().freeze().unwrap();
    let text = std::str::from_utf8(frozen.bytes()).unwrap();
    assert!(
        text.starts_with("{\"major\":1,\"images\":[{\"image\":\""),
        "{text}"
    );
    assert!(
        text.contains(
            "\"reads\":[{\"offset\":0,\"length\":8192},{\"offset\":1048576,\"length\":4096}]"
        ),
        "{text}"
    );
    assert!(!text.contains(' ') && !text.contains("sha256:"), "{text}");
    let decoded = ImageReads::decode(frozen.bytes()).unwrap();
    assert_eq!(decoded.document(), &document);
    assert_eq!(decoded.digest(), frozen.digest());
    assert_eq!(
        frozen.digest(),
        agentrun_identity::ObjectDigest::of_bytes(frozen.bytes()),
        "a document is named by the SHA-256 of its encoding"
    );
}

#[test]
fn the_order_of_first_reads_is_kept() {
    let reads = vec![run(1 << 20, 4096), run(0, 4096), run(65536, 8192)];
    let frozen = ImageReads {
        images: vec![record(b"image", reads.clone())],
    }
    .freeze()
    .unwrap();
    let decoded = ImageReads::decode(frozen.bytes()).unwrap();
    assert_eq!(decoded.images[0].reads, reads, "runs are never sorted");
}

#[test]
fn every_rule_refuses() {
    let refused = |document: ImageReads, reason: &str| {
        let error = document.freeze().unwrap_err();
        assert_eq!(error.refusal(), Refusal::Invalid, "{error}");
        assert!(error.to_string().contains(reason), "{reason}: {error}");
    };
    refused(ImageReads { images: Vec::new() }, "no image");
    refused(
        ImageReads {
            images: (0..=MAX_IMAGE_READS_IMAGES as u8)
                .map(|at| record(&[at], vec![run(0, 4096)]))
                .collect(),
        },
        "more than 5 images",
    );
    refused(
        ImageReads {
            images: vec![
                record(b"image", vec![run(0, 4096)]),
                record(b"image", vec![run(4096, 4096)]),
            ],
        },
        "an image named twice",
    );
    refused(
        ImageReads {
            images: vec![record(b"image", Vec::new())],
        },
        "no read",
    );
    refused(
        ImageReads {
            images: vec![record(
                b"image",
                (0..=MAX_IMAGE_READS as u64)
                    .map(|n| run(n * 2 * IMAGE_READ_BLOCK, IMAGE_READ_BLOCK))
                    .collect(),
            )],
        },
        "more than 16384 runs",
    );
    refused(
        ImageReads {
            images: vec![record(b"image", vec![run(4096, 0)])],
        },
        "an empty run",
    );
    refused(
        ImageReads {
            images: vec![record(b"image", vec![run(0, 512)])],
        },
        "not whole 4 KiB blocks",
    );
    refused(
        ImageReads {
            images: vec![record(b"image", vec![run(512, 4096)])],
        },
        "not whole 4 KiB blocks",
    );
    refused(
        ImageReads {
            images: vec![record(b"image", vec![run(u64::MAX - 4095, 8192)])],
        },
        "ends past 2^64",
    );
    refused(
        ImageReads {
            images: vec![record(b"image", vec![run(8192, 8192), run(4096, 8192)])],
        },
        "two runs overlap",
    );
    // Runs that touch do not overlap.
    ImageReads {
        images: vec![record(b"image", vec![run(4096, 4096), run(0, 4096)])],
    }
    .freeze()
    .unwrap();
}

#[test]
fn a_full_document_fits_its_limit() {
    let images: Vec<ImageRecord> = (0..MAX_IMAGE_READS_IMAGES)
        .map(|at| {
            let reads = (0..MAX_IMAGE_READS as u64)
                .map(|n| run((1 << 50) + n * (2 << 20), 1 << 20))
                .collect();
            record(&[at as u8], reads)
        })
        .collect();
    ImageReads { images }.freeze().unwrap();
}

#[test]
fn another_major_and_an_unknown_key_refuse() {
    let frozen = ImageReads {
        images: vec![record(b"image", vec![run(0, 4096)])],
    }
    .freeze()
    .unwrap();
    let text = std::str::from_utf8(frozen.bytes()).unwrap();
    let later = text.replacen("\"major\":1", "\"major\":2", 1);
    assert_eq!(
        ImageReads::decode(later.as_bytes()).unwrap_err().refusal(),
        Refusal::Version
    );
    let extra = text.replacen("]}]}", "]}],\"extra\":1}", 1);
    assert_eq!(
        ImageReads::decode(extra.as_bytes()).unwrap_err().refusal(),
        Refusal::Key
    );
}

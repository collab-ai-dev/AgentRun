use std::time::Duration;

use agentrun_artifact_format::{Extent, ImageReads, MAX_IMAGE_READS, ObjectName};
use agentrun_identity::{ChainIdentity, ObjectDigest};
use agentrun_node_channel::records::RecordVersion;
use agentrun_node_channel::records::backing::DiskReadRecord;

use super::{
    BOUND, ImageToRecord, Recorded, Settling, image_blocks, image_reads_key, image_reads_of,
    image_reads_text, parse_image_reads, short_of, unavailable,
};
use crate::metrics::StartupShort;
use crate::subsystems::RecordingImage;

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn a_record_that_stops_growing_settles_once_a_window_passed() {
    let mut settling = Settling::default();
    assert!(!settling.sample(ms(0), 1_000));
    assert!(!settling.sample(ms(250), 6_000));
    // 5,000 pages more than at the restore, a window ago.
    assert!(!settling.sample(ms(2_000), 6_000));
    // Unchanged since 250 ms, but that is not yet a window ago.
    assert!(!settling.sample(ms(2_200), 6_000));
    // Grew by 50 since 250 ms, a window ago: at most 1/64 of 6,050.
    assert!(settling.sample(ms(2_250), 6_050));
}

#[test]
fn growth_above_a_sixty_fourth_over_the_window_is_not_settled() {
    let mut settling = Settling::default();
    let mut pages = 6_400;
    for step in 0..40u64 {
        // 200 pages every 250 ms: 1,600 over a window, above 1/64 of the record.
        assert!(!settling.sample(ms(step * 250), pages), "at {step}");
        pages += 200;
    }
}

#[test]
fn a_record_settles_at_the_bound_whatever_it_does() {
    let mut settling = Settling::default();
    assert!(!settling.sample(ms(0), 0));
    assert!(!settling.sample(BOUND - ms(1), 1 << 20));
    assert!(settling.sample(BOUND, 2 << 20));
}

#[test]
fn an_empty_record_settles_after_a_window() {
    let mut settling = Settling::default();
    assert!(!settling.sample(ms(0), 0));
    assert!(!settling.sample(ms(1_000), 0));
    assert!(settling.sample(ms(2_000), 0));
}

fn image(index: usize, seed: u8) -> ImageToRecord {
    ImageToRecord {
        image: RecordingImage {
            index,
            manifest: String::new(),
            decoded: std::path::PathBuf::from(format!("/data/decoded/image-{index}.img")),
        },
        chain: ChainIdentity::from_bytes([seed; 32]),
    }
}

fn record(runs: &[[u64; 2]]) -> DiskReadRecord {
    DiskReadRecord {
        version: RecordVersion::CURRENT,
        reads: runs.iter().map(|[_, blocks]| blocks).sum(),
        full: false,
        block_bytes: 4096,
        runs: runs.to_vec(),
    }
}

#[test]
fn an_image_reads_document_names_each_image_read_in_byte_runs_in_first_read_order() {
    let images = [image(0, 1), image(2, 2), image(3, 3)];
    let read = vec![
        (0, Some(record(&[[256, 2], [0, 1]]))),
        // An image read nothing of is left out, as is one that kept no record.
        (2, Some(record(&[]))),
        (3, None),
    ];
    let document = image_reads_of(&images, &read).unwrap();
    assert_eq!(document.images.len(), 1);
    assert_eq!(document.images[0].image, ChainIdentity::from_bytes([1; 32]));
    assert_eq!(
        document.images[0].reads,
        vec![
            Extent {
                offset: 256 * 4096,
                length: 2 * 4096
            },
            Extent {
                offset: 0,
                length: 4096
            },
        ]
    );
    let frozen = document.freeze().unwrap();
    assert_eq!(frozen.document().images.len(), 1);
    assert_eq!(image_blocks(&read), 3);
}

#[test]
fn no_image_read_makes_no_document() {
    let images = [image(0, 1), image(1, 2)];
    // No record at all, records of nothing, and no device kept a record.
    assert_eq!(image_reads_of(&images, &[]), None);
    assert_eq!(
        image_reads_of(&images, &[(0, Some(record(&[]))), (1, None)]),
        None
    );
    assert_eq!(image_blocks(&[(0, Some(record(&[]))), (1, None)]), 0);
    // A record of a place no recorded image holds names nothing either.
    assert_eq!(
        image_reads_of(&images, &[(4, Some(record(&[[0, 1]])))]),
        None
    );
    // An image's runs are cut at the document's bound; the images at its count.
    let long: Vec<[u64; 2]> = (0..(MAX_IMAGE_READS as u64 + 10))
        .map(|run| [run * 2, 1])
        .collect();
    let many: Vec<ImageToRecord> = (0..8u8).map(|n| image(usize::from(n), n + 1)).collect();
    let read: Vec<(usize, Option<DiskReadRecord>)> =
        (0..8).map(|place| (place, Some(record(&long)))).collect();
    let document: ImageReads = image_reads_of(&many, &read).unwrap();
    assert_eq!(
        document.images.len(),
        agentrun_artifact_format::MAX_IMAGE_READS_IMAGES
    );
    assert!(
        document
            .images
            .iter()
            .all(|image| image.reads.len() == MAX_IMAGE_READS)
    );
}

#[test]
fn the_node_keeps_an_image_reads_documents_name_and_size_as_text() {
    let artifact = agentrun_identity::ArtifactId::new_v7(false, crate::testing::tenant());
    assert_eq!(image_reads_key(artifact), format!("image-reads:{artifact}"));
    let name = ObjectName::Content(ObjectDigest::of_bytes(b"an image-reads document"));
    let text = image_reads_text(&name, 353);
    assert_eq!(text, format!("{name} 353"));
    assert_eq!(parse_image_reads(&text), Some((name, 353)));
    // Only a content name of a size reads back.
    assert_eq!(parse_image_reads(&name.to_string()), None);
    assert_eq!(parse_image_reads(&format!("{name} many")), None);
    assert_eq!(parse_image_reads("sha256:00 1"), None);
    assert_eq!(parse_image_reads(""), None);
}

#[test]
fn a_checkpoint_without_a_settled_order_is_counted_by_what_it_lacks() {
    let recorded = |quiet| {
        Ok(Some(Recorded {
            chain: ChainIdentity::from_bytes([7; 32]),
            runs: 3,
            pages: 900,
            quiet,
        }))
    };
    assert_eq!(short_of(&recorded(true)), None);
    assert_eq!(
        short_of(&recorded(false)),
        Some(StartupShort::FirstReadsUnsettled)
    );
    let failed = Err(unavailable("the recorder read no page".to_owned()));
    assert_eq!(short_of(&failed), Some(StartupShort::NoFirstReads));
    // A node that serves no memory records nothing, and lacks nothing by it.
    assert_eq!(short_of(&Ok(None)), None);
}

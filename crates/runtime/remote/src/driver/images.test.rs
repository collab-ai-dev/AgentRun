use agentrun_artifact_format::{DiskChainDocument, Extent, ImageReads, ImageRecord};
use agentrun_identity::ChainIdentity;
use agentrun_ublk::BlockBacking;

use super::{HeldImage, image_key, plan_reads, record_in};

#[test]
fn a_plan_reads_the_record_in_its_order_cut_to_the_image() {
    let reads = [
        Extent {
            offset: 8 << 20,
            length: 8192,
        },
        Extent {
            offset: 0,
            length: 3 << 20,
        },
        Extent {
            offset: (16 << 20) - 4096,
            length: 1 << 20,
        },
    ];
    let plan = plan_reads(&reads, 16 << 20);
    assert_eq!(plan.first(), Some(&((8 << 20)..((8 << 20) + 8192))));
    // A long run is read in pieces of at most a prefault read, in order.
    assert!(plan.iter().all(|range| range.end - range.start <= 1 << 20));
    assert_eq!(plan.last(), Some(&(((16 << 20) - 4096)..(16 << 20))));
    let bytes: u64 = plan.iter().map(|range| range.end - range.start).sum();
    assert_eq!(bytes, 8192 + (3 << 20) + 4096);
}

#[test]
fn a_held_image_reads_its_file_and_refuses_another_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image.erofs");
    let mut bytes = vec![0u8; 64 << 10];
    bytes[8192..12_288].fill(0x5a);
    std::fs::write(&path, &bytes).unwrap();
    let held = HeldImage::open(&path, 64 << 10).unwrap();
    assert_eq!(held.size(), 64 << 10);
    let mut buf = vec![0u8; 4096];
    held.read_at(8192, &mut buf).unwrap();
    assert!(buf.iter().all(|byte| *byte == 0x5a));
    // A read past the file's end fails; the device answers it with an error.
    assert!(held.read_at(62 << 10, &mut buf[..]).is_err());
    let refused = HeldImage::open(&path, 128 << 10).unwrap_err();
    assert!(!refused.refusal().1, "{refused}");
    assert!(
        refused
            .to_string()
            .contains("holds 65536 bytes, not the 131072 its chain holds"),
        "{refused}"
    );
    assert!(HeldImage::open(&dir.path().join("absent"), 64 << 10).is_err());
}

#[test]
fn a_held_image_answers_a_cached_read_now() {
    let dir = crate::testkit::nowait_tempdir();
    let path = dir.path().join("image.erofs");
    let mut bytes = vec![0u8; 64 << 10];
    bytes[16_384..20_480].fill(0xa7);
    std::fs::write(&path, &bytes).unwrap();
    let held = HeldImage::open(&path, 64 << 10).unwrap();
    let mut buf = vec![0u8; 4096];
    let answered = held.read_now(16_384, &mut buf).unwrap();
    // Bytes just written are in the page cache: a Linux ring thread answers them. Elsewhere no
    // read can say it would not wait (RWF_NOWAIT is Linux's), so none is answered now.
    #[cfg(target_os = "linux")]
    {
        assert!(answered);
        assert!(buf.iter().all(|byte| *byte == 0xa7));
    }
    #[cfg(not(target_os = "linux"))]
    assert!(!answered);
    // The pool's read serves it either way.
    buf.fill(0);
    held.read_at(16_384, &mut buf).unwrap();
    assert!(buf.iter().all(|byte| *byte == 0xa7));
}

#[test]
fn a_record_is_found_by_its_image_and_checked_against_its_chain() {
    let (text, _) = crate::testkit::disk_chain(4 << 20, &[]);
    let document = DiskChainDocument::decode(text.as_bytes())
        .unwrap()
        .into_parts()
        .0;
    let image = ChainIdentity::of_bytes(text.as_bytes());
    let other = ChainIdentity::of_bytes(b"another image");
    let fits = vec![
        Extent {
            offset: 1 << 20,
            length: 8192,
        },
        Extent {
            offset: 0,
            length: 4096,
        },
    ];
    let past = vec![Extent {
        offset: 4 << 20,
        length: 4096,
    }];
    let reads = ImageReads {
        images: vec![
            ImageRecord {
                image,
                reads: fits.clone(),
            },
            ImageRecord {
                image: other,
                reads: past,
            },
        ],
    }
    .freeze()
    .unwrap();
    assert_eq!(
        record_in(reads.bytes(), image, &document).unwrap(),
        Some(fits)
    );
    // A record that ends past its image's disk is dropped whole.
    assert_eq!(record_in(reads.bytes(), other, &document).unwrap(), None);
    let unnamed = ChainIdentity::of_bytes(b"a third image");
    assert_eq!(record_in(reads.bytes(), unnamed, &document).unwrap(), None);
    // Bytes that are no document are refused.
    assert!(record_in(b"{}", image, &document).is_err());
    // The key names the image and the read admission, nothing of who reads it.
    let admission = serde_json::json!({"class": "startup"});
    assert_eq!(image_key(&text, None), image_key(&text, None));
    assert_eq!(image_key(&text, None).len(), 32);
    assert_ne!(image_key(&text, None), image_key(&text, Some(&admission)));
    assert_ne!(image_key(&text, None), image_key("another", None));
}

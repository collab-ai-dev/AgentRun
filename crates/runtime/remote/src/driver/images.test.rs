use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::{DiskChainDocument, Extent, ImageReads, ImageRecord};
use agentrun_identity::ChainIdentity;
use agentrun_pager::PrefaultStop;
use agentrun_remote_reads::{
    CHUNK, ChunkStore, Engine, EngineSettings, ObjectRef, RemoteSource, RequestClass, SparseCache,
};
use agentrun_ublk::BlockBacking;

use super::{HeldImage, PLAYED_BYTES, Played, Plays, image_key, plan_of, play, resolved};
use crate::error::Result;
use crate::fill::{FillSettings, FillSources, Fills, StoreDirs};
use crate::hot::DiskMap;
use crate::testkit::{MemorySource, content, disk_chain};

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
    let (text, _) = disk_chain(4 << 20, &[(0, 4096)]);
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
    };
    assert_eq!(
        plan_of(Some(&reads), image, &document),
        ("recorded", fits.as_slice())
    );
    // A record that ends past its image's disk is dropped whole, and an image that no record
    // names, or a start with no document, plays the image's own list.
    let own = ("prefetch", document.prefetch.as_slice());
    assert_eq!(own.1.len(), 1);
    assert_eq!(plan_of(Some(&reads), other, &document), own);
    let unnamed = ChainIdentity::of_bytes(b"a third image");
    assert_eq!(plan_of(Some(&reads), unnamed, &document), own);
    assert_eq!(plan_of(None, image, &document), own);
    // The key names the image and the read admission, nothing of who reads it.
    let admission = serde_json::json!({"class": "startup"});
    assert_eq!(image_key(&text, None), image_key(&text, None));
    assert_eq!(image_key(&text, None).len(), 32);
    assert_ne!(image_key(&text, None), image_key(&text, Some(&admission)));
    assert_ne!(image_key(&text, None), image_key("another", None));
}

/// A disk whose bytes lie in its one layer at the same offsets.
struct Flat;

impl DiskMap for Flat {
    fn extents(&self, offset: u64, length: u64) -> Result<Vec<(usize, Range<u64>)>> {
        Ok(vec![(0, offset..offset + length)])
    }
}

/// An image of one layer of `bytes`, whose own list names a block of every second chunk.
fn played(index: usize, bytes: &[u8]) -> Played {
    let size = bytes.len() as u64;
    let prefetch: Vec<(u64, u64)> = (0..size / (2 * CHUNK))
        .map(|at| (at * 2 * CHUNK, 4096))
        .collect();
    let (text, _) = disk_chain(size, &prefetch);
    let (document, _) = DiskChainDocument::decode(text.as_bytes())
        .unwrap()
        .into_parts();
    Played {
        plays: Plays::Image(index),
        chain: ChainIdentity::of_bytes(bytes),
        document,
        objects: vec![ObjectRef::new(content(bytes), size)],
        map: Arc::new(Flat),
        stop: PrefaultStop::default(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_whose_layer_is_lost_or_whose_device_stops_leaves_the_others_to_play() {
    let dir = tempfile::tempdir().unwrap();
    let layer = |seed: u8| vec![seed; 2 << 20];
    let (whole, lost, stopped) = (layer(1), layer(2), layer(3));
    let source = MemorySource::with([
        (content(&whole), whole.clone()),
        (content(&stopped), stopped.clone()),
    ]);
    let cache: Arc<dyn ChunkStore> = Arc::new(SparseCache::new(&dir.path().join("sparse")));
    let fills = Fills::new(
        Arc::new(StoreDirs::new(vec![dir.path().join("hydrated")], 95)),
        None,
        FillSources {
            indexes: Default::default(),
            engine: Engine::new(EngineSettings::default()),
            cache: Some(cache),
            sources: vec![Arc::clone(&source) as Arc<dyn RemoteSource>],
            peers: None,
            complete: Vec::new(),
        },
        FillSettings {
            verify_digest: false,
            reads: agentrun_remote_reads::ReadTerms::default(),
        },
        tokio::runtime::Handle::current(),
    );
    let broker = fills.broker(RequestClass::DiskFill).unwrap();
    let images = [played(0, &lost), played(1, &stopped), played(2, &whole)];
    images[1].stop.stop();
    // A budget of three blocks leaves the first three chunks that the list names.
    let short = resolved(1, &images, 3 * 4096, None);
    assert_eq!(short[2].requests.len(), 3);
    assert_eq!(short[2].cut_bytes, 61 * 4096);
    let playing = resolved(1, &images, PLAYED_BYTES, None);
    assert_eq!(playing.len(), 3);
    assert_eq!(playing[2].requests.len(), 64);
    play(1, &broker, playing).await;
    let held =
        |image: &Played| (0..64).all(|at| broker.holds(&image.objects[0], at * 2 * CHUNK, CHUNK));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !held(&images[2]) {
        assert!(
            std::time::Instant::now() < until,
            "the image was not played"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert!(!broker.holds(&images[1].objects[0], 0, CHUNK));
    assert!(source.fetches.load(Ordering::Relaxed) >= 64);
}

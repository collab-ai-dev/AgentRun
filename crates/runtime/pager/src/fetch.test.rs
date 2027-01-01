use std::collections::HashMap;

use agentrun_artifact_format::{ChainObject, FrameCodec, ObjectName};
use agentrun_layer_codec::{ZFILE_RECORD_BYTES, ZFileEncoder};
use parking_lot::Mutex;

use super::*;
use crate::error::PagerError;

/// Objects in memory, read as a broker would, counting reads.
#[derive(Default)]
pub(crate) struct Objects {
    pub(crate) bytes: HashMap<ObjectName, Vec<u8>>,
    pub(crate) reads: Mutex<Vec<(ObjectName, u64, usize, ReadKind)>>,
}

impl DataReader for Objects {
    fn read<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            self.reads
                .lock()
                .push((object.name, offset, buf.len(), kind));
            let data = self
                .bytes
                .get(&object.name)
                .ok_or_else(|| BoxError::new(PagerError::refused("an object", "not held")))?;
            let at = offset as usize;
            let src = data.get(at..at + buf.len()).ok_or_else(|| {
                BoxError::new(PagerError::refused("an object", "a read past its end"))
            })?;
            buf.copy_from_slice(src);
            Ok(())
        })
    }
}

/// A content name made from `seed`.
pub(crate) fn name(seed: u8) -> ObjectName {
    ObjectName::parse(&format!("sha256:{}", format!("{seed:02x}").repeat(32))).unwrap()
}

/// `pages` data pages whose bytes name their page.
pub(crate) fn data(pages: u64) -> Vec<u8> {
    (0..pages * PAGE_SIZE)
        .map(|i| ((i / PAGE_SIZE) as u8).wrapping_mul(7) ^ (i as u8))
        .collect()
}

/// The ZFile of `bytes` in 64 KiB frames, and its frame index (header, jump table, trailer).
pub(crate) fn zfile(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut encoder = ZFileEncoder::new(Vec::new(), 65_536).unwrap();
    encoder.push(bytes).unwrap();
    let (file, _) = encoder.finish().unwrap();
    let opened = ZFile::open(file.as_slice()).unwrap();
    let r = ZFILE_RECORD_BYTES as usize;
    let table_at = opened.record().index_offset as usize;
    let table_len = opened.blocks() as usize * 4;
    let mut index = file[..r].to_vec();
    index.extend_from_slice(&file[table_at..table_at + table_len]);
    index.extend_from_slice(&file[file.len() - r..]);
    (file, index)
}

pub(crate) fn object(seed: u8, size: u64) -> ChainObject {
    ChainObject {
        media_type: "application/octet-stream".to_owned(),
        name: name(seed),
        size,
    }
}

pub(crate) fn generation(owned: u64, zero: u64, data: GenerationData) -> Generation {
    Generation {
        owned: object(200, 8),
        zero: object(201, 8),
        data,
        owned_pages: owned,
        zero_pages: zero,
    }
}

#[tokio::test]
async fn a_raw_span_is_one_read() {
    let bytes = data(8);
    let mut objects = Objects::default();
    objects.bytes.insert(name(1), bytes.clone());
    let g = generation(
        8,
        0,
        GenerationData::Raw {
            object: object(1, bytes.len() as u64),
        },
    );
    let reader = PageFetch::open(&g, None).unwrap();
    let mut got = Vec::new();
    let pages = reader
        .fetch(0, &objects, 2, 3, ReadKind::Guest, |at, piece| {
            got.push((at, piece.to_vec()));
            true
        })
        .await
        .unwrap();
    assert_eq!(pages, 3);
    assert_eq!(got, vec![(0, bytes[2 * 4096..5 * 4096].to_vec())]);
    assert_eq!(objects.reads.lock()[0].1, 2 * 4096);
}

#[tokio::test]
async fn a_compressed_span_installs_frame_by_frame() {
    let bytes = data(40);
    let (file, index) = zfile(&bytes);
    let mut objects = Objects::default();
    objects.bytes.insert(name(2), file.clone());
    let g = generation(
        40,
        0,
        GenerationData::Zfile {
            codec: FrameCodec::Lz4,
            object: object(2, file.len() as u64),
            index: object(3, index.len() as u64),
        },
    );
    assert!(PageFetch::open(&g, None).is_err());
    let reader = PageFetch::open(&g, Some(&index)).unwrap();
    // Pages 10 to 34: frames 0 (pages 10-15), 1 (16-31) and 2 (32-34).
    let mut got = Vec::new();
    let pages = reader
        .fetch(0, &objects, 10, 25, ReadKind::Guest, |at, piece| {
            got.push((at, piece.len() as u64 / 4096));
            assert_eq!(
                piece,
                &bytes[((10 + at) * 4096) as usize..((10 + at) * 4096) as usize + piece.len()]
            );
            true
        })
        .await
        .unwrap();
    assert_eq!(pages, 25);
    assert_eq!(got, vec![(0, 6), (6, 16), (22, 3)]);
    assert_eq!(objects.reads.lock().len(), 1);
    // An install that stops ends the span early.
    let stopped = reader
        .fetch(0, &objects, 10, 25, ReadKind::Guest, |_, _| false)
        .await
        .unwrap();
    assert_eq!(stopped, 6);
    // A blocking read of the same pages.
    let mut out = vec![0u8; 3 * 4096];
    reader
        .read_blocking(0, &file, 31, &mut out, &mut ReadScratch::new())
        .unwrap();
    assert_eq!(out, bytes[31 * 4096..34 * 4096]);
}

#[tokio::test]
async fn an_empty_generation_has_no_data() {
    let g = generation(8, 8, GenerationData::Empty);
    let reader = PageFetch::open(&g, None).unwrap();
    assert!(reader.object().is_none());
    let objects = Objects::default();
    assert!(
        reader
            .fetch(0, &objects, 0, 1, ReadKind::Guest, |_, _| true)
            .await
            .is_err()
    );
}

#[test]
fn page_fetch_bind_keeps_self_checked_and_sets_the_copy() {
    let copy = agentrun_identity::CopyId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    let with_copy = |object: ObjectRef| object.with_copy(copy);
    // A bind that drops what it does not know still keeps whether the object checks itself.
    let forgetful = |object: ObjectRef| ObjectRef::new(object.name, object.size).with_copy(copy);

    let (_, _, zfile) = compressed(40);
    let checked = zfile.object().unwrap().self_checked;
    assert!(checked, "frames with block checksums check themselves");
    for bound in [zfile.clone().bind(with_copy), zfile.bind(forgetful)] {
        let object = bound.object().unwrap();
        assert_eq!(object.copy, Some(copy));
        assert_eq!(object.self_checked, checked);
        assert_eq!(object.name, name(2));
        assert!(matches!(bound, PageFetch::Zfile { .. }));
    }

    let bytes = data(4);
    let raw = PageFetch::open(
        &generation(
            4,
            0,
            GenerationData::Raw {
                object: object(1, bytes.len() as u64),
            },
        ),
        None,
    )
    .unwrap();
    assert_eq!(raw.object().unwrap().copy, None);
    let raw = raw.bind(with_copy);
    let object = raw.object().unwrap();
    assert_eq!(object.copy, Some(copy));
    assert!(!object.self_checked);
    assert_eq!((object.name, object.size), (name(1), bytes.len() as u64));

    let empty = PageFetch::open(&generation(4, 4, GenerationData::Empty), None)
        .unwrap()
        .bind(with_copy);
    assert!(matches!(empty, PageFetch::Empty));
    assert!(empty.object().is_none());
}

pub(crate) fn compressed(pages: u64) -> (Vec<u8>, Vec<u8>, PageFetch) {
    let bytes = data(pages);
    let (file, index) = zfile(&bytes);
    let g = generation(
        pages,
        0,
        GenerationData::Zfile {
            codec: FrameCodec::Lz4,
            object: object(2, file.len() as u64),
            index: object(3, index.len() as u64),
        },
    );
    let reader = PageFetch::open(&g, Some(&index)).unwrap();
    (bytes, file, reader)
}

#[tokio::test]
async fn a_read_of_frames_all_kept_fetches_nothing() {
    let (bytes, file, reader) = compressed(64);
    assert!(reader.object().unwrap().self_checked);
    let mut objects = Objects::default();
    objects.bytes.insert(name(2), file);
    // Frames 0 and 1 (pages 0-31).
    reader
        .fetch(0, &objects, 0, 32, ReadKind::Guest, |_, _| true)
        .await
        .unwrap();
    assert_eq!(objects.reads.lock().len(), 1);
    assert!(reader.frames_kept(3, 20));
    let mut got = Vec::new();
    reader
        .fetch(0, &objects, 3, 20, ReadKind::Guest, |at, piece| {
            got.extend_from_slice(piece);
            assert_eq!(at * 4096, got.len() as u64 - piece.len() as u64);
            true
        })
        .await
        .unwrap();
    assert_eq!(got, bytes[3 * 4096..23 * 4096]);
    assert_eq!(objects.reads.lock().len(), 1, "no frame bytes fetched");
}

#[tokio::test]
async fn a_read_missing_frames_fetches_one_run_from_the_first_lacking_to_the_last() {
    let (bytes, file, reader) = compressed(64);
    let PageFetch::Zfile { zfile, .. } = &reader else {
        panic!("a compressed generation");
    };
    let mut objects = Objects::default();
    objects.bytes.insert(name(2), file.clone());
    // Keep frame 1 (pages 16-31) alone.
    reader
        .fetch(0, &objects, 16, 16, ReadKind::Guest, |_, _| true)
        .await
        .unwrap();
    objects.reads.lock().clear();
    // Frames 0..=2: frame 1 kept, so the run is from frame 0 to frame 2, as one read.
    let mut got = Vec::new();
    reader
        .fetch(0, &objects, 8, 30, ReadKind::Guest, |_, piece| {
            got.extend_from_slice(piece);
            true
        })
        .await
        .unwrap();
    assert_eq!(got, bytes[8 * 4096..38 * 4096]);
    let reads = objects.reads.lock().clone();
    let (from, _) = zfile.frame_extent(0).unwrap();
    let (at, len) = zfile.frame_extent(2).unwrap();
    assert_eq!(reads.len(), 1);
    assert_eq!(
        (reads[0].1, reads[0].2 as u64),
        (from, at + u64::from(len) - from)
    );

    // Frame 3 alone is lacking now: a run of one frame.
    objects.reads.lock().clear();
    let mut out = vec![0u8; 20 * 4096];
    reader
        .read_blocking(0, &file, 30, &mut out, &mut ReadScratch::new())
        .unwrap();
    assert_eq!(out, bytes[30 * 4096..50 * 4096]);
}

/// Objects in memory whose first `corrupt` reads that cover byte `at` come back with it
/// turned, recording each withdraw.
struct Corrupting {
    objects: Objects,
    at: u64,
    corrupt: Mutex<u32>,
    withdrawn: Mutex<Vec<(u64, u64)>>,
}

impl Corrupting {
    fn new(file: Vec<u8>, at: u64, corrupt: u32) -> Self {
        let mut objects = Objects::default();
        objects.bytes.insert(name(2), file);
        Corrupting {
            objects,
            at,
            corrupt: Mutex::new(corrupt),
            withdrawn: Mutex::new(Vec::new()),
        }
    }
}

impl DataReader for Corrupting {
    fn read<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            self.objects.read(object, offset, buf, kind).await?;
            let covers = (offset..offset + buf.len() as u64).contains(&self.at);
            let mut left = self.corrupt.lock();
            if covers && *left > 0 {
                *left -= 1;
                buf[(self.at - offset) as usize] ^= 0xff;
            }
            Ok(())
        })
    }

    fn withdraw<'a>(
        &'a self,
        _object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        self.withdrawn.lock().push((offset, length));
        Box::pin(async { Ok(()) })
    }
}

/// The ZFile behind a compressed generation's reader.
fn zfile_of(reader: &PageFetch) -> &ZFile {
    let PageFetch::Zfile { zfile, .. } = reader else {
        panic!("a compressed generation");
    };
    zfile
}

#[tokio::test]
async fn a_frame_that_fails_its_check_is_withdrawn_and_read_again() {
    let (bytes, file, reader) = compressed(40);
    let zfile = zfile_of(&reader);
    let (frame, _) = zfile.frame_extent(1).unwrap();
    let corrupting = Corrupting::new(file, frame + 10, 1);
    let mut got = vec![0u8; 40 * 4096];
    let done = reader
        .fetch(0, &corrupting, 0, 40, ReadKind::Guest, |at, piece| {
            let at = (at * 4096) as usize;
            got[at..at + piece.len()].copy_from_slice(piece);
            true
        })
        .await
        .unwrap();
    assert_eq!(done, 40);
    assert_eq!(got, bytes);
    let (from, _) = zfile.frame_extent(0).unwrap();
    let (at, last) = zfile.frame_extent(2).unwrap();
    assert_eq!(
        *corrupting.withdrawn.lock(),
        vec![(from, at + u64::from(last) - from)],
        "the run is withdrawn once"
    );
    assert_eq!(
        corrupting.objects.reads.lock().len(),
        2,
        "and fetched again once"
    );
}

#[tokio::test]
async fn a_frame_that_fails_its_check_twice_fails_the_read() {
    let (_, file, reader) = compressed(40);
    let zfile = zfile_of(&reader);
    let (frame, _) = zfile.frame_extent(1).unwrap();
    let corrupting = Corrupting::new(file, frame + 10, 2);
    let error = reader
        .fetch(0, &corrupting, 0, 40, ReadKind::Guest, |_, _| true)
        .await
        .unwrap_err();
    let PagerError::Read { source, .. } = &error else {
        panic!("{error:?}");
    };
    let refusal = source
        .inner()
        .as_any()
        .downcast_ref::<agentrun_layer_codec::LayerError>()
        .and_then(agentrun_layer_codec::LayerError::refusal);
    assert_eq!(refusal, Some(Refusal::BlockCrc), "{error:?}");
    assert_eq!(corrupting.withdrawn.lock().len(), 1, "withdrawn once");
    assert_eq!(corrupting.objects.reads.lock().len(), 2);
}

#[tokio::test]
async fn a_read_decodes_only_the_frames_it_lacks() {
    let (bytes, file, reader) = compressed(40);
    let zfile = zfile_of(&reader);
    // Frame 1 (pages 16-31) is kept; frames 0 and 2 are not.
    let mut objects = Objects::default();
    objects.bytes.insert(name(2), file.clone());
    reader
        .fetch(0, &objects, 16, 16, ReadKind::Guest, |_, _| true)
        .await
        .unwrap();
    // Frame 1's bytes in the object turn bad: a read that decoded it again would fail its
    // check, withdraw the run and fail again.
    let (frame, _) = zfile.frame_extent(1).unwrap();
    let corrupting = Corrupting::new(file, frame + 10, u32::MAX);
    let mut got = vec![0u8; 40 * 4096];
    let done = reader
        .fetch(0, &corrupting, 0, 40, ReadKind::Guest, |at, piece| {
            let at = (at * 4096) as usize;
            got[at..at + piece.len()].copy_from_slice(piece);
            true
        })
        .await
        .unwrap();
    assert_eq!(done, 40);
    assert_eq!(got, bytes);
    // One run from frame 0 to frame 2, frame 1 fetched with it and not decoded.
    let (from, _) = zfile.frame_extent(0).unwrap();
    let (at, last) = zfile.frame_extent(2).unwrap();
    let reads = corrupting.objects.reads.lock().clone();
    assert_eq!(reads.len(), 1);
    assert_eq!(
        (reads[0].1, reads[0].2 as u64),
        (from, at + u64::from(last) - from)
    );
    assert!(
        corrupting.withdrawn.lock().is_empty(),
        "nothing was withdrawn"
    );
}

/// Bytes held only in `held`, counting reads.
struct Held {
    bytes: Vec<u8>,
    held: std::ops::Range<u64>,
    reads: std::sync::atomic::AtomicUsize,
}

impl ByteSource for Held {
    type Error = agentrun_layer_codec::SliceError;

    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), Self::Error> {
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.bytes.as_slice().read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        self.held.start <= offset && offset + length <= self.held.end
    }
}

#[test]
fn a_held_read_decodes_held_frames_and_declines_what_is_not_held() {
    let (bytes, file, reader) = compressed(64);
    let PageFetch::Zfile { zfile, .. } = &reader else {
        panic!("a compressed generation");
    };
    let (frame2, _) = zfile.frame_extent(2).unwrap();
    let source = Held {
        bytes: file,
        held: 0..frame2,
        reads: Default::default(),
    };
    let mut out = vec![0u8; 8 * 4096];
    assert!(reader.read_held(0, &source, 12, &mut out).unwrap());
    assert_eq!(out, bytes[12 * 4096..20 * 4096]);
    // Frame 2 is not held.
    let mut out = vec![0u8; 8 * 4096];
    assert!(!reader.read_held(0, &source, 30, &mut out).unwrap());
    // Kept frames answer with no byte of the object.
    let reads = source.reads.load(std::sync::atomic::Ordering::Relaxed);
    let mut again = vec![0u8; 4 * 4096];
    assert!(reader.read_held(0, &source, 16, &mut again).unwrap());
    assert_eq!(again, bytes[16 * 4096..20 * 4096]);
    assert_eq!(
        source.reads.load(std::sync::atomic::Ordering::Relaxed),
        reads
    );
}

const M: u64 = 1 << 20;

#[test]
fn the_fetch_joins_the_reads_object_bytes_where_they_touch_up_to_its_largest_warm() {
    let join = |ranges: &[_]| join_warms(ranges, |_| 64 * M, LARGEST_WARM);
    let ranges = vec![
        vec![(0, 0..2 * M)],
        vec![(0, 2 * M..3 * M), (1, 0..M)],
        vec![(0, 3 * M..5 * M)],
        vec![(1, M..2 * M)],
        // Two reads that share a ZFile frame overlap: one warm.
        vec![(1, 2 * M - 4096..2 * M + 4096)],
    ];
    assert_eq!(
        join(&ranges),
        vec![
            Warm {
                generation: 0,
                range: 0..3 * M,
                reads: vec![0, 1],
            },
            Warm {
                generation: 1,
                range: 0..2 * M + 16_384,
                reads: vec![1, 3, 4],
            },
            // Joined, generation 0's warm would pass 4 MiB.
            Warm {
                generation: 0,
                range: 3 * M..5 * M,
                reads: vec![2],
            },
        ]
    );
    // Bytes that do not touch start a warm of their own.
    let apart = vec![vec![(0, 0..M)], vec![(0, M + 16_384..2 * M)]];
    assert_eq!(join(&apart).len(), 2);
    // A plan that jumps about one stretch of an object asks for it once.
    let page = PAGE_SIZE;
    let jumps =
        [(4, 0), (0, 1), (2, 2)].map(|(first, _)| vec![(0, first * page..(first + 2) * page)]);
    let warms = join_warms(&jumps, |_| 8 * page, LARGEST_WARM);
    let whole = Warm {
        generation: 0,
        range: 0..8 * page,
        reads: vec![0, 1, 2],
    };
    assert_eq!(warms, [whole]);
}

#[test]
fn a_read_has_landed_once_every_warm_of_its_bytes_has() {
    let warms = vec![
        Warm {
            generation: 0,
            range: 0..M,
            reads: vec![0, 1],
        },
        Warm {
            generation: 1,
            range: 0..M,
            reads: vec![1, 2],
        },
    ];
    // Read 3 has no bytes to warm (zero pages): it has landed from the start.
    let landed = Landed::new(4, &warms);
    assert!(!landed.has_landed(0) && !landed.has_landed(1) && !landed.has_landed(2));
    assert!(landed.has_landed(3));
    landed.warm_ended(&warms[0].reads);
    assert!(landed.has_landed(0));
    assert!(!landed.has_landed(1), "read 1's second warm has not ended");
    landed.warm_ended(&warms[1].reads);
    assert!(landed.has_landed(1) && landed.has_landed(2));
    let ended = Landed::new(2, &warms);
    ended.end();
    assert!(ended.has_landed(0) && ended.has_landed(1));
    ended.wait(1);
}

/// A reader whose warms are logged, fail for one object, or never end.
#[derive(Default)]
struct Warming {
    warms: Mutex<Vec<(ObjectName, u64, u64)>>,
    fail: Option<ObjectName>,
    hang: bool,
}

impl DataReader for Warming {
    fn read<'a>(
        &'a self,
        _object: &'a ObjectRef,
        _offset: u64,
        _buf: &'a mut [u8],
        _kind: ReadKind,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async { Err(BoxError::new(PagerError::refused("a read", "no read here"))) })
    }

    fn warm<'a>(
        &'a self,
        object: &'a ObjectRef,
        offset: u64,
        length: u64,
    ) -> BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            self.warms.lock().push((object.name, offset, length));
            if self.hang {
                std::future::pending::<()>().await;
            }
            if self.fail == Some(object.name) {
                return Err(BoxError::new(PagerError::refused(
                    "a warm",
                    "the origin answered 503",
                )));
            }
            Ok(())
        })
    }
}

fn device() -> Arc<crate::source::DeviceSource<Vec<u8>>> {
    let base = data(16);
    let g0 = generation(
        16,
        0,
        GenerationData::Raw {
            object: object(1, base.len() as u64),
        },
    );
    let chain = crate::chain::GenerationChain::from_bitmaps(
        16,
        vec![{
            let mut pages = crate::chain::GenerationPages {
                owned: agentrun_artifact_format::GenerationBitmap::new(16),
                zero: agentrun_artifact_format::GenerationBitmap::new(16),
            };
            for p in 0..16 {
                pages.owned.set(p);
            }
            pages
        }],
    )
    .unwrap();
    Arc::new(
        crate::source::DeviceSource::new(
            crate::source::DeviceKind::Whole,
            chain,
            vec![(PageFetch::open(&g0, None).unwrap(), Some(base))],
        )
        .unwrap(),
    )
}

fn warms_of(source: &crate::source::DeviceSource<Vec<u8>>, reads: &[(u64, u64)]) -> Vec<Warm> {
    let ranges: Vec<_> = reads
        .iter()
        .map(|&(offset, length)| source.object_ranges(offset, length))
        .collect();
    join_warms(
        &ranges,
        |generation| source.object_size(generation),
        LARGEST_WARM,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_playback_fetch_warms_each_joined_range_and_lands_every_read() {
    let source = device();
    let page = PAGE_SIZE;
    let reads = [(0, 4 * page), (4 * page, 4 * page), (12 * page, 4 * page)];
    let warms = warms_of(&source, &reads);
    assert_eq!(warms.len(), 2, "the first two reads touch in object space");
    let reader = Arc::new(Warming::default());
    let fetch = PlaybackFetch::start(
        Arc::clone(&source),
        Arc::clone(&reader) as Arc<dyn DataReader>,
        reads.len(),
        warms,
        2,
        &tokio::runtime::Handle::current(),
    );
    let landed = Arc::clone(fetch.landed());
    let fetched = fetch.finish().await;
    assert_eq!(fetched.warms, 2);
    assert_eq!(fetched.bytes, 12 * page);
    assert_eq!(fetched.failed, 0);
    assert!((0..3).all(|read| landed.has_landed(read)));
    let mut asked: Vec<(u64, u64)> = reader.warms.lock().iter().map(|w| (w.1, w.2)).collect();
    asked.sort_unstable();
    assert_eq!(asked, vec![(0, 8 * page), (12 * page, 4 * page)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_warm_lands_its_reads_and_names_its_whole_error_chain() {
    let source = device();
    let reads = [(0, PAGE_SIZE)];
    let warms = warms_of(&source, &reads);
    let reader = Arc::new(Warming {
        fail: Some(name(1)),
        ..Warming::default()
    });
    let fetch = PlaybackFetch::start(
        Arc::clone(&source),
        reader as Arc<dyn DataReader>,
        reads.len(),
        warms,
        4,
        &tokio::runtime::Handle::current(),
    );
    let landed = Arc::clone(fetch.landed());
    let fetched = fetch.finish().await;
    assert_eq!(fetched.failed, 1);
    let chain = fetched.first_failure.unwrap();
    assert!(chain.contains("the origin answered 503"), "{chain}");
    assert!(landed.has_landed(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_dropped_fetch_lands_every_read() {
    let source = device();
    let reads = [(0, PAGE_SIZE), (8 * PAGE_SIZE, PAGE_SIZE)];
    let warms = warms_of(&source, &reads);
    let reader = Arc::new(Warming {
        hang: true,
        ..Warming::default()
    });
    let fetch = PlaybackFetch::start(
        Arc::clone(&source),
        Arc::clone(&reader) as Arc<dyn DataReader>,
        reads.len(),
        warms,
        1,
        &tokio::runtime::Handle::current(),
    );
    let landed = Arc::clone(fetch.landed());
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert!(!landed.has_landed(0));
    // One warm at a time: the second never started.
    assert_eq!(reader.warms.lock().len(), 1);
    drop(fetch);
    assert!(landed.has_landed(0) && landed.has_landed(1));
}

/// The frame index `index` with its records and table as `change` leaves them.
fn reindexed(index: &[u8], change: impl Fn(&mut agentrun_layer_codec::ZFileRecord)) -> Vec<u8> {
    let at = index.len() - ZFILE_RECORD_BYTES as usize;
    let mut record = agentrun_layer_codec::ZFileRecord::decode(&index[at..]).unwrap();
    change(&mut record);
    let mut out = index[..at].to_vec();
    out.extend_from_slice(&record.encode());
    out
}

#[test]
fn a_frame_index_is_of_the_frames_its_document_names() {
    let bytes = data(40);
    let (file, index) = zfile(&bytes);
    let open = |codec, size: u64, index: &[u8]| {
        let data = GenerationData::Zfile {
            codec,
            object: object(2, size),
            index: object(3, index.len() as u64),
        };
        PageFetch::open(&generation(40, 0, data), Some(index)).map_err(|error| error.to_string())
    };
    let size = file.len() as u64;
    open(FrameCodec::Lz4, size, &index).unwrap();
    let refused = |codec, size, index: &[u8]| open(codec, size, index).unwrap_err();

    // Frames no checksum covers would give a guest whatever arrived.
    let bare = reindexed(&index, |record| record.block_checksums = false);
    let error = refused(FrameCodec::Lz4, size, &bare);
    assert!(error.contains("no checksum covers"), "{error}");
    // Bytes of the object that neither its frames nor its table are.
    let error = refused(FrameCodec::Lz4, size + 16, &index);
    assert!(error.contains("no checksum covers"), "{error}");
    let error = refused(FrameCodec::Zstd, size, &index);
    assert!(error.contains("another codec"), "{error}");

    // The same pages in frames of 16 KiB.
    let mut encoder = ZFileEncoder::new(Vec::new(), 16_384).unwrap();
    encoder.push(&bytes).unwrap();
    let (small, _) = encoder.finish().unwrap();
    let table = ZFile::open(small.as_slice()).unwrap().record().index_offset as usize;
    let mut index = small[..ZFILE_RECORD_BYTES as usize].to_vec();
    index.extend_from_slice(&small[table..]);
    let error = refused(FrameCodec::Lz4, small.len() as u64, &index);
    assert!(error.contains("another size"), "{error}");
}

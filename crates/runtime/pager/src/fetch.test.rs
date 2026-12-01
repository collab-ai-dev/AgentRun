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

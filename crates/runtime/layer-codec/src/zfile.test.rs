use super::{
    BlockCompressor, CODEC_LZ4, CODEC_ZSTD, FLAG_DIGEST, FLAG_HEADER_AUTHORITATIVE, JumpTable,
    ReadScratch, ZFILE_RECORD_BYTES, ZFile, ZFileEncoder, ZFileRecord, ZstdCompressor,
    lz4_literals, max_frame, table_bytes,
};
use crate::error::{Refusal, Result};

fn content(n: usize) -> Vec<u8> {
    (0..n).map(|i| ((i * 7 + 3) & 0xff) as u8).collect()
}

fn encode(data: &[u8], block: u32) -> Vec<u8> {
    let mut encoder = ZFileEncoder::new(Vec::new(), block).unwrap();
    encoder.push(data).unwrap();
    let (file, summary) = encoder.finish().unwrap();
    assert_eq!(summary.encoded_len, file.len() as u64);
    assert_eq!(summary.original_size, data.len() as u64);
    file
}

#[test]
fn every_block_size_round_trips() {
    for block in [512, 4096, 16_384, 65_536] {
        for n in [
            1,
            block as usize - 1,
            block as usize,
            3 * block as usize + 17,
        ] {
            let data = content(n);
            let file = encode(&data, block);
            assert_eq!(ZFile::decode_all(&file).unwrap(), data, "{block} {n}");
        }
    }
}

#[test]
fn a_read_fetches_any_interval() {
    let data = content(100_000);
    let file = encode(&data, 4096);
    let zfile = ZFile::open(file.as_slice()).unwrap();
    let mut scratch = ReadScratch::new();
    for (offset, len) in [(0, 1), (4095, 2), (4096, 4096), (10, 50_000), (99_999, 1)] {
        let mut buf = vec![0u8; len];
        zfile
            .read_at(file.as_slice(), offset, &mut buf, &mut scratch)
            .unwrap();
        assert_eq!(buf, data[offset as usize..offset as usize + len]);
    }
    let mut past = [0u8; 2];
    assert!(
        zfile
            .read_at(file.as_slice(), 99_999, &mut past, &mut scratch)
            .is_err()
    );
}

#[test]
fn incompressible_blocks_fit_the_frame_bound() {
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    let data: Vec<u8> = (0..200_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect();
    for block in [4096, 16_384, 65_536] {
        let file = encode(&data, block);
        assert_eq!(ZFile::decode_all(&file).unwrap(), data);
    }
}

#[test]
fn a_header_that_holds_the_geometry_is_read() {
    let data = content(10_000);
    let mut file = encode(&data, 4096);
    let trailer_at = file.len() - ZFILE_RECORD_BYTES as usize;
    let mut record = ZFileRecord::decode(&file[trailer_at..]).unwrap();
    record.flags |= FLAG_HEADER_AUTHORITATIVE | 1;
    file[..ZFILE_RECORD_BYTES as usize].copy_from_slice(&record.encode());
    file[trailer_at..].fill(0);
    assert_eq!(ZFile::decode_all(&file).unwrap(), data);
}

#[test]
fn a_damaged_record_or_table_is_refused() {
    let data = content(10_000);
    let file = encode(&data, 4096);
    let mut header = file.clone();
    header[100] ^= 1;
    assert_eq!(
        ZFile::open(header.as_slice()).unwrap_err().refusal(),
        Some(Refusal::RecordCrc)
    );
    let zfile = ZFile::open(file.as_slice()).unwrap();
    let table_at = zfile.record().index_offset as usize;
    let mut table = file.clone();
    table[table_at] ^= 1;
    assert_eq!(
        ZFile::open(table.as_slice()).unwrap_err().refusal(),
        Some(Refusal::IndexCrc)
    );
    let mut block = file.clone();
    block[ZFILE_RECORD_BYTES as usize + 3] ^= 1;
    assert_eq!(
        ZFile::decode_all(&block).unwrap_err().refusal(),
        Some(Refusal::BlockCrc)
    );
}

#[test]
fn a_frame_index_opens_apart_from_its_blocks() {
    let data = content(300_000);
    let file = encode(&data, 65_536);
    let zfile = ZFile::open(file.as_slice()).unwrap();
    let table_at = zfile.record().index_offset as usize;
    let mut index = file[..512].to_vec();
    index.extend_from_slice(&file[table_at..]);
    assert_eq!(index.len() as u64, 1024 + 4 * zfile.blocks());
    let apart = ZFile::from_frame_index(&index, file.len() as u64).unwrap();
    assert_eq!(apart, zfile);
    // An object too short for the records the index says it has.
    for encoded in [0, 511, 512, 1_023, table_at as u64] {
        assert!(ZFile::from_frame_index(&index, encoded).is_err());
    }
}

#[test]
fn a_file_checks_itself_where_no_byte_of_it_lacks_a_checksum() {
    let data = content(10_000);
    let file = encode(&data, 4096);
    let trailer_at = file.len() - ZFILE_RECORD_BYTES as usize;
    let checks = |file: &[u8]| ZFile::open(file).unwrap().checks_itself();
    assert!(checks(&file));

    // A header with no CRC32C of its own: its flags lack the digest's.
    let mut header = file.clone();
    let mut record = ZFileRecord::decode(&header).unwrap();
    record.flags &= !FLAG_DIGEST;
    header[..ZFILE_RECORD_BYTES as usize].copy_from_slice(&record.encode());
    assert!(!checks(&header));

    // A trailer without one covers neither itself nor the jump table.
    let mut trailer = file.clone();
    let mut record = ZFileRecord::decode(&trailer[trailer_at..]).unwrap();
    record.flags &= !FLAG_DIGEST;
    trailer[trailer_at..].copy_from_slice(&record.encode());
    assert!(!checks(&trailer));

    // Bytes between the jump table and the trailer are covered by nothing.
    let mut gap = file[..trailer_at].to_vec();
    gap.extend_from_slice(&[0; 16]);
    gap.extend_from_slice(&file[trailer_at..]);
    assert!(!checks(&gap));

    // A trailer that is not read, because the header holds the geometry, is not checked.
    let mut spare = file.clone();
    let mut record = ZFileRecord::decode(&file[trailer_at..]).unwrap();
    record.flags |= FLAG_HEADER_AUTHORITATIVE | 1;
    spare[..ZFILE_RECORD_BYTES as usize].copy_from_slice(&record.encode());
    assert!(checks(&spare));
    spare[trailer_at..].fill(0);
    assert!(!checks(&spare));
}

struct Literals;

impl BlockCompressor for Literals {
    fn codec(&self) -> u8 {
        CODEC_LZ4
    }

    fn level(&self) -> u8 {
        1
    }

    fn compress(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<()> {
        lz4_literals(input, output);
        Ok(())
    }

    fn another(&self) -> Result<Self> {
        Ok(Literals)
    }
}

#[test]
fn a_literal_compressor_writes_valid_lz4() {
    let data = content(5000);
    let mut encoder = ZFileEncoder::with_compressor(Vec::new(), 4096, Literals, u64::MAX).unwrap();
    encoder.push(&data).unwrap();
    let (file, _) = encoder.finish().unwrap();
    assert_eq!(ZFile::decode_all(&file).unwrap(), data);
}

fn noise(n: usize) -> Vec<u8> {
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

#[test]
fn zstd_blocks_round_trip_at_every_size() {
    let mut data = content(150_000);
    data.extend_from_slice(&noise(140_000));
    for block in [512, 4096, 16_384, 65_536] {
        let compressor = ZstdCompressor::new(3).unwrap();
        let mut encoder =
            ZFileEncoder::with_compressor(Vec::new(), block, compressor, u64::MAX).unwrap();
        encoder.push(&data).unwrap();
        let (file, _) = encoder.finish().unwrap();
        let zfile = ZFile::open(file.as_slice()).unwrap();
        assert_eq!(zfile.record().codec, CODEC_ZSTD);
        assert_eq!(zfile.record().level, 3);
        assert_eq!(ZFile::decode_all(&file).unwrap(), data, "{block}");
        let mut piece = vec![0u8; 70_000];
        zfile
            .read_at(
                file.as_slice(),
                123_457,
                &mut piece,
                &mut ReadScratch::new(),
            )
            .unwrap();
        assert_eq!(piece, data[123_457..193_457]);
    }
}

#[test]
fn a_zstd_level_outside_one_to_twenty_two_is_refused() {
    assert!(ZstdCompressor::new(0).is_err());
    assert!(ZstdCompressor::new(23).is_err());
}

#[test]
fn a_damaged_zstd_block_is_refused() {
    let data = content(10_000);
    let compressor = ZstdCompressor::new(1).unwrap();
    let mut encoder =
        ZFileEncoder::with_compressor(Vec::new(), 4096, compressor, u64::MAX).unwrap();
    encoder.push(&data).unwrap();
    let (file, _) = encoder.finish().unwrap();
    let zfile = ZFile::open(file.as_slice()).unwrap();
    let (offset, length) = zfile.frame_extent(0).unwrap();
    let mut frame = file[offset as usize..(offset + u64::from(length)) as usize].to_vec();
    // A payload that is not a zstd frame, with its checksum made to match.
    let payload_len = frame.len() - 4;
    frame[..payload_len].fill(0xa5);
    let crc = crate::crc::crc32c_raw(crate::crc::BLOCK_SALT, &frame[..payload_len]);
    frame[payload_len..].copy_from_slice(&crc.to_le_bytes());
    let mut out = vec![0u8; 4096];
    assert_eq!(
        zfile
            .decode_frame(0, &frame, &mut out)
            .unwrap_err()
            .refusal(),
        Some(Refusal::Zstd)
    );
}

mod pooled {
    use std::collections::HashMap;
    use std::ops::Range;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use agentrun_artifact_format::ObjectName;
    use parking_lot::Mutex;

    use super::{ReadScratch, ZFile, ZFileEncoder, ZstdCompressor, content, noise};
    use crate::buffers::Decoded;
    use crate::decoded::{BlockKey, DecodedBlocks, KeptBlocks};
    use crate::error::Refusal;
    use crate::source::{ByteSource, SliceError};

    fn encode_with(data: &[u8], block: u32, zstd: bool) -> Vec<u8> {
        if zstd {
            let compressor = ZstdCompressor::new(3).unwrap();
            let mut encoder =
                ZFileEncoder::with_compressor(Vec::new(), block, compressor, u64::MAX).unwrap();
            encoder.push(data).unwrap();
            encoder.finish().unwrap().0
        } else {
            let mut encoder = ZFileEncoder::new(Vec::new(), block).unwrap();
            encoder.push(data).unwrap();
            encoder.finish().unwrap().0
        }
    }

    fn data() -> Vec<u8> {
        let mut data = content(150_000);
        data.extend_from_slice(&noise(70_000));
        data
    }

    /// An object whose reads are counted, whose bytes in `corrupt` read damaged until that run
    /// is withdrawn, and which holds only `held` (all of it when `None`).
    struct Flaky {
        bytes: Vec<u8>,
        corrupt: Mutex<Option<Range<u64>>>,
        held: Mutex<Option<Range<u64>>>,
        reads: AtomicUsize,
        withdrawals: Mutex<Vec<Range<u64>>>,
    }

    impl Flaky {
        fn new(bytes: Vec<u8>) -> Self {
            Flaky {
                bytes,
                corrupt: Mutex::new(None),
                held: Mutex::new(None),
                reads: AtomicUsize::new(0),
                withdrawals: Mutex::new(Vec::new()),
            }
        }
    }

    impl ByteSource for Flaky {
        type Error = SliceError;

        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }

        fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.bytes.as_slice().read_exact_at(offset, buf)?;
            if let Some(bad) = self.corrupt.lock().clone() {
                let end = offset + buf.len() as u64;
                if bad.start >= offset && bad.start < end {
                    buf[(bad.start - offset) as usize] ^= 0x5a;
                }
            }
            Ok(())
        }

        fn holds(&self, offset: u64, length: u64) -> bool {
            self.held
                .lock()
                .as_ref()
                .is_none_or(|h| h.start <= offset && offset + length <= h.end)
        }

        fn withdraw(&self, offset: u64, length: u64) -> Result<(), SliceError> {
            let run = offset..offset + length;
            let mut corrupt = self.corrupt.lock();
            if corrupt
                .as_ref()
                .is_some_and(|bad| run.start <= bad.start && bad.start < run.end)
            {
                *corrupt = None;
            }
            self.withdrawals.lock().push(run);
            Ok(())
        }
    }

    #[derive(Default)]
    struct Kept {
        blocks: Mutex<HashMap<BlockKey, Arc<Decoded>>>,
    }

    impl DecodedBlocks for Kept {
        fn get(&self, key: &BlockKey) -> Option<Arc<Decoded>> {
            self.blocks.lock().get(key).cloned()
        }

        fn insert(&self, key: &BlockKey, block: &Arc<Decoded>) {
            self.blocks
                .lock()
                .entry(*key)
                .or_insert_with(|| Arc::clone(block));
        }

        fn contains(&self, key: &BlockKey) -> bool {
            self.blocks.lock().contains_key(key)
        }
    }

    fn object(n: u8) -> ObjectName {
        ObjectName::Content(agentrun_identity::ObjectDigest::from_bytes([n; 32]))
    }

    #[test]
    fn a_decode_through_the_pool_equals_a_decode_into_a_fresh_buffer() {
        let data = data();
        for zstd in [false, true] {
            for block in [4096u32, 16_384, 65_536] {
                let file = encode_with(&data, block, zstd);
                let zfile = ZFile::open(file.as_slice()).unwrap();
                for b in [0, 1, zfile.blocks() - 1] {
                    let (at, len) = zfile.frame_extent(b).unwrap();
                    let frame = &file[at as usize..(at + u64::from(len)) as usize];
                    let mut fresh = vec![0u8; zfile.block_len(b) as usize];
                    zfile.decode_frame(b, frame, &mut fresh).unwrap();
                    let pooled = zfile.decode_block(b, frame).unwrap();
                    assert_eq!(&pooled[..], &fresh[..], "{zstd} {block} {b}");
                    // A second decode reuses a buffer whose bytes are not zeroed first.
                    drop(pooled);
                    let again = zfile.decode_block(b, frame).unwrap();
                    assert_eq!(&again[..], &fresh[..]);
                }
                let run = zfile.read_frames(file.as_slice(), 1, 3).unwrap();
                let size = block as usize;
                for (i, decoded) in run.iter().enumerate() {
                    let at = (1 + i) * size;
                    let end = (at + size).min(data.len());
                    assert_eq!(&decoded[..], &data[at..end]);
                }
            }
        }
    }

    #[test]
    fn a_frame_that_fails_its_crc_withdraws_its_run_and_the_next_read_succeeds() {
        let data = data();
        let file = encode_with(&data, 4096, false);
        let zfile = ZFile::open(file.as_slice()).unwrap();
        let (at, len) = zfile.frame_extent(2).unwrap();
        let source = Flaky::new(file.clone());
        *source.corrupt.lock() = Some(at + 1..at + 2);
        let mut buf = vec![0u8; 4096];
        zfile
            .read_at(&source, 2 * 4096, &mut buf, &mut ReadScratch::new())
            .unwrap();
        assert_eq!(buf, data[2 * 4096..3 * 4096]);
        assert_eq!(
            *source.withdrawals.lock(),
            vec![at..at + u64::from(len)],
            "the frame's run is withdrawn once"
        );

        *source.corrupt.lock() = Some(at + 1..at + 2);
        let run = zfile.read_frames(&source, 1, 3).unwrap();
        assert_eq!(&run[1][..], &data[2 * 4096..3 * 4096]);
    }

    #[test]
    fn a_held_read_declines_a_frame_not_held_or_damaged() {
        let data = data();
        let file = encode_with(&data, 4096, false);
        let zfile = ZFile::open(file.as_slice()).unwrap();
        let source = Flaky::new(file.clone());
        let mut scratch = ReadScratch::new();
        let mut buf = vec![0u8; 6000];
        assert!(zfile.holds(&source, 1000, 6000));
        assert!(
            zfile
                .read_held(&source, 1000, &mut buf, &mut scratch)
                .unwrap()
        );
        assert_eq!(buf, data[1000..7000]);

        let (at, _) = zfile.frame_extent(1).unwrap();
        *source.held.lock() = Some(0..at);
        assert!(!zfile.holds(&source, 1000, 6000));
        assert!(
            !zfile
                .read_held(&source, 1000, &mut buf, &mut scratch)
                .unwrap()
        );
        // Past the decoded end is held: the read fails at once.
        assert!(zfile.holds(&source, data.len() as u64, 10));

        *source.held.lock() = None;
        *source.corrupt.lock() = Some(at + 1..at + 2);
        assert!(
            !zfile
                .read_held(&source, 1000, &mut buf, &mut scratch)
                .unwrap()
        );
        assert!(
            source.withdrawals.lock().is_empty(),
            "a held read withdraws nothing"
        );
    }

    #[test]
    fn kept_reads_equal_fresh_decodes_and_a_second_reader_reads_nothing() {
        let data = data();
        for zstd in [false, true] {
            for block in [4096u32, 16_384, 65_536] {
                let file = encode_with(&data, block, zstd);
                let zfile = ZFile::open(file.as_slice()).unwrap();
                let cache: Arc<dyn DecodedBlocks> = Arc::new(Kept::default());
                let kept = KeptBlocks::new(Arc::clone(&cache), object(1), 0);
                let first = Flaky::new(file.clone());
                let mut scratch = ReadScratch::new();
                let (offset, n) = (12_345u64, 100_000usize);
                assert!(!zfile.holds_kept(
                    &Flaky {
                        held: Mutex::new(Some(0..0)),
                        ..Flaky::new(Vec::new())
                    },
                    offset,
                    n as u64,
                    Some(&kept)
                ));
                let mut buf = vec![0u8; n];
                zfile
                    .read_at_kept(&first, offset, &mut buf, &mut scratch, &kept)
                    .unwrap();
                assert_eq!(buf, data[offset as usize..offset as usize + n]);
                assert!(first.reads.load(Ordering::Relaxed) > 0);

                let second = Flaky::new(file.clone());
                *second.held.lock() = Some(0..0);
                assert!(zfile.holds_kept(&second, offset, n as u64, Some(&kept)));
                let mut again = vec![0u8; n];
                zfile
                    .read_at_kept(&second, offset, &mut again, &mut scratch, &kept)
                    .unwrap();
                assert_eq!(again, buf);
                assert!(
                    zfile
                        .read_held_kept(&second, offset, &mut again, &mut scratch, Some(&kept))
                        .unwrap()
                );
                assert_eq!(again, buf);
                assert_eq!(second.reads.load(Ordering::Relaxed), 0, "{zstd} {block}");

                // Another object, or the same object at another base, keeps its own blocks.
                let other = KeptBlocks::new(Arc::clone(&cache), object(2), 0);
                let moved = KeptBlocks::new(Arc::clone(&cache), object(1), 512);
                assert!(!zfile.holds_kept(&second, offset, n as u64, Some(&other)));
                assert!(!zfile.holds_kept(&second, offset, n as u64, Some(&moved)));
            }
        }
    }

    #[test]
    fn the_touching_frames_of_a_read_are_one_read_of_the_source() {
        let data = data();
        for zstd in [false, true] {
            let file = encode_with(&data, 4096, zstd);
            let zfile = ZFile::open(file.as_slice()).unwrap();
            let kept = KeptBlocks::new(Arc::new(Kept::default()), object(4), 0);
            let source = Flaky::new(file.clone());
            let mut scratch = ReadScratch::new();
            let mut buf = vec![0u8; 100_000];
            let reads = || source.reads.swap(0, Ordering::Relaxed);
            assert!(
                zfile
                    .read_held_kept(&source, 5_000, &mut buf, &mut scratch, None)
                    .unwrap()
            );
            assert_eq!((&buf[..], reads()), (&data[5_000..105_000], 1));

            // Blocks kept in the middle part the run in two, and are read by nobody.
            zfile
                .read_at_kept(&source, 40_960, &mut buf[..8_192], &mut scratch, &kept)
                .unwrap();
            assert_eq!((&buf[..8_192], reads()), (&data[40_960..49_152], 1));
            for held in [true, false] {
                let kept = KeptBlocks::new(Arc::new(Kept::default()), object(5), 0);
                let mut middle = vec![0u8; 8_192];
                zfile
                    .read_at_kept(&source, 40_960, &mut middle, &mut scratch, &kept)
                    .unwrap();
                reads();
                buf.fill(0);
                if held {
                    assert!(
                        zfile
                            .read_held_kept(&source, 5_000, &mut buf, &mut scratch, Some(&kept))
                            .unwrap()
                    );
                } else {
                    zfile
                        .read_at_kept(&source, 5_000, &mut buf, &mut scratch, &kept)
                        .unwrap();
                }
                assert_eq!((&buf[..], reads()), (&data[5_000..105_000], 2), "{held}");
            }
            // An empty read reads nothing.
            assert!(
                zfile
                    .read_held_kept(&source, 7, &mut [], &mut scratch, None)
                    .unwrap()
            );
            assert_eq!(reads(), 0);
        }
    }

    #[test]
    fn a_damaged_frame_of_a_run_is_let_go_and_fetched_again_alone() {
        let data = data();
        let file = encode_with(&data, 4096, false);
        let zfile = ZFile::open(file.as_slice()).unwrap();
        let kept = KeptBlocks::new(Arc::new(Kept::default()), object(6), 0);
        let source = Flaky::new(file.clone());
        let (at, len) = zfile.frame_extent(3).unwrap();
        *source.corrupt.lock() = Some(at + 2..at + 3);
        let mut buf = vec![0u8; 40_000];
        zfile
            .read_at_kept(&source, 100, &mut buf, &mut ReadScratch::new(), &kept)
            .unwrap();
        assert_eq!(buf, data[100..40_100]);
        let frame = at..at + u64::from(len);
        assert_eq!(*source.withdrawals.lock(), vec![frame]);
        assert_eq!(source.reads.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn records_and_a_table_that_are_refused_are_let_go_and_read_again() {
        let data = data();
        let file = encode_with(&data, 4096, false);
        let sound = ZFile::open(file.as_slice()).unwrap();
        let end = file.len() as u64;
        let table = sound.record().index_offset;
        for bad in [10, table + 5, end - 500] {
            let source = Flaky::new(file.clone());
            *source.corrupt.lock() = Some(bad..bad + 1);
            assert_eq!(ZFile::open(&source).unwrap(), sound, "{bad}");
            let withdrawn = source.withdrawals.lock().clone();
            assert!(withdrawn.iter().any(|range| range.contains(&bad)));
        }
    }

    #[test]
    fn a_check_of_a_file_lets_go_of_each_damaged_frame() {
        let data = noise(3 << 20);
        for zstd in [false, true] {
            let mut file = encode_with(&data, 16_384, zstd);
            let zfile = ZFile::open(file.as_slice()).unwrap();
            assert_eq!(zfile.check_frames(&Flaky::new(file.clone())).unwrap(), 0);
            let mut damaged = Vec::new();
            for block in [0, 7, 130, zfile.blocks() - 1] {
                let (at, len) = zfile.frame_extent(block).unwrap();
                file[at as usize..at as usize + 9].fill(0);
                damaged.push(at..at + u64::from(len));
            }
            let source = Flaky::new(file);
            assert_eq!(zfile.check_frames(&source).unwrap(), 4);
            assert_eq!(*source.withdrawals.lock(), damaged);
            // A MiB at a time, and no frame alone.
            assert!(source.reads.load(Ordering::Relaxed) <= 5);
        }
    }

    /// A file whose blocks another reader decodes and keeps while this one waits for a frame.
    struct Overtaken<'a> {
        file: &'a [u8],
        zfile: &'a ZFile,
        kept: &'a KeptBlocks,
    }

    impl ByteSource for Overtaken<'_> {
        type Error = SliceError;

        fn len(&self) -> u64 {
            self.file.len() as u64
        }

        fn holds(&self, _: u64, _: u64) -> bool {
            true
        }

        fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
            // Its bytes are marked, so a copy of them is no decode of this reader's.
            for block in [1u64, 2] {
                let (at, length) = self.zfile.frame_extent(block).unwrap();
                let key = self.zfile.kept_key(self.kept, block, at, length);
                let marked = Arc::new(Decoded::from(vec![0xee; 4096]));
                self.kept.cache().insert(&key, &marked);
            }
            self.file.read_exact_at(offset, buf)
        }
    }

    #[test]
    fn a_block_that_another_reader_kept_meanwhile_is_not_decoded_again() {
        let data = data();
        let file = encode_with(&data, 4096, false);
        let zfile = ZFile::open(file.as_slice()).unwrap();
        for held in [false, true] {
            let kept = KeptBlocks::new(Arc::new(Kept::default()), object(9), 0);
            let source = Overtaken {
                file: &file,
                zfile: &zfile,
                kept: &kept,
            };
            let mut scratch = ReadScratch::new();
            let mut buf = vec![0u8; 4 * 4096];
            if held {
                assert!(
                    zfile
                        .read_held_kept(&source, 0, &mut buf, &mut scratch, Some(&kept))
                        .unwrap()
                );
            } else {
                zfile
                    .read_at_kept(&source, 0, &mut buf, &mut scratch, &kept)
                    .unwrap();
            }
            assert_eq!(buf[..4096], data[..4096]);
            assert_eq!(buf[4096..3 * 4096], [0xee; 2 * 4096]);
            assert_eq!(buf[3 * 4096..], data[3 * 4096..4 * 4096]);
        }
    }

    #[test]
    fn a_damaged_block_is_never_kept() {
        let data = data();
        let file = encode_with(&data, 4096, false);
        let zfile = ZFile::open(file.as_slice()).unwrap();
        let mut damaged = file.clone();
        let (at, _) = zfile.frame_extent(0).unwrap();
        damaged[at as usize + 1] ^= 1;
        let cache: Arc<dyn DecodedBlocks> = Arc::new(Kept::default());
        let kept = KeptBlocks::new(Arc::clone(&cache), object(3), 0);
        let mut buf = vec![0u8; 4096];
        let error = zfile
            .read_at_kept(
                damaged.as_slice(),
                0,
                &mut buf,
                &mut ReadScratch::new(),
                &kept,
            )
            .unwrap_err();
        assert_eq!(error.refusal(), Some(Refusal::BlockCrc));
        let held = Flaky::new(Vec::new());
        *held.held.lock() = Some(0..0);
        assert!(!zfile.holds_kept(&held, 0, 4096, Some(&kept)));
    }
}

#[test]
fn a_jump_table_takes_no_more_than_a_plan_counts() {
    for block in [4_096, 8_192, 16_384, 32_768, 65_536u32] {
        for blocks in [1u32, 7, 8, 9, 64, 65, 1_000, 4_097] {
            let original = u64::from(blocks) * u64::from(block);
            let frame = max_frame(block).to_le_bytes();
            let table = frame.repeat(blocks as usize);
            let jump = JumpTable::build(&table, ZFILE_RECORD_BYTES, block, 0).unwrap();
            let (held, read) = table_bytes(original);
            assert!(
                jump.heap_bytes() as u64 <= held,
                "{blocks} of {block}: {} above {held}",
                jump.heap_bytes()
            );
            assert!(table.len() as u64 <= read, "{blocks} of {block}");
        }
    }
}

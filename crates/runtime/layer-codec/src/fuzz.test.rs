//! Layer files as hostile bytes: arbitrary input, and layers of this crate's encoders with bytes
//! overwritten, before and after they are compressed. A reader refuses one or reads it: it never
//! panics, never reads past the object and never takes a mapping past the disk or the layer.

use std::sync::OnceLock;

use proptest::prelude::*;

use crate::chain::{ChainReader, OpenLayer};
use crate::lsmt::{LSMT_SLOT, LayerEncoder, LsmtLayer, MAPPING_BYTES, SECTOR};
use crate::zfile::{
    BlockCompressor, FLAG_DIGEST, Lz4Compressor, ReadScratch, ZFILE_RECORD_BYTES, ZFile,
    ZFileEncoder, ZstdCompressor,
};

const DISK: u64 = 1 << 20;

/// A layer of data, a zeroed run and gaps between them.
fn layer() -> &'static [u8] {
    static LAYER: OnceLock<Vec<u8>> = OnceLock::new();
    LAYER.get_or_init(|| {
        let mut encoder = LayerEncoder::new(Vec::new(), DISK).unwrap();
        for run in 0..24u64 {
            let fill: Vec<u8> = (0..1_024).map(|i| (i * 7 + run) as u8).collect();
            encoder.data(run * 16_384, &fill).unwrap();
        }
        encoder.zero(600 << 10, 8_192).unwrap();
        encoder.finish().unwrap().0
    })
}

fn zfile<C: BlockCompressor>(raw: &[u8], compressor: C) -> Vec<u8> {
    let mut encoder =
        ZFileEncoder::with_compressor(Vec::new(), 4_096, compressor, u64::MAX).unwrap();
    encoder.push(raw).unwrap();
    encoder.finish().unwrap().0
}

/// Where a byte is overwritten: anywhere, or near an end, where the records and tables are.
fn places() -> impl Strategy<Value = (u8, prop::sample::Index)> {
    (0..3u8, any::<prop::sample::Index>())
}

type Damage = Vec<((u8, prop::sample::Index), u8)>;

fn damage(count: std::ops::Range<usize>) -> impl Strategy<Value = Damage> {
    let byte = prop_oneof![any::<u8>(), Just(0), Just(1), Just(0xff)];
    prop::collection::vec((places(), byte), count)
}

fn damaged(mut bytes: Vec<u8>, damage: &Damage) -> Vec<u8> {
    let length = bytes.len();
    for ((region, at), byte) in damage {
        let near = length.min(LSMT_SLOT as usize + 1_024);
        let at = match region {
            0 => at.index(length),
            1 => at.index(length.min(128)),
            _ => length - near + at.index(near),
        };
        bytes[at] = *byte;
    }
    bytes
}

/// Clears the digest flags of a ZFile's two records, so that no checksum hides what was damaged.
fn unsealed(mut file: Vec<u8>) -> Vec<u8> {
    let trailer = file.len() - ZFILE_RECORD_BYTES as usize;
    for record in [0, trailer] {
        let mut flags = [0; 8];
        flags.copy_from_slice(&file[record + 32..record + 40]);
        let flags = u64::from_le_bytes(flags) & !FLAG_DIGEST;
        file[record + 32..record + 40].copy_from_slice(&flags.to_le_bytes());
    }
    file
}

/// Reads all of a layer that opened.
fn read(bytes: &[u8]) {
    let Ok(layer) = OpenLayer::open(bytes.to_vec()) else {
        return;
    };
    let lsmt = layer.lsmt();
    let disk = lsmt.virtual_size();
    assert!(lsmt.index_entries() * MAPPING_BYTES <= layer.layer_size());
    let mut previous = 0;
    for mapping in lsmt.mappings() {
        assert!(mapping.offset() >= previous && mapping.length() > 0);
        assert!(mapping.end() * SECTOR <= disk);
        if !mapping.zeroed() {
            let end = (mapping.media_offset() + mapping.length()) * SECTOR;
            assert!(end <= lsmt.index().offset);
        }
        previous = mapping.end();
    }
    let size = bytes.len() as u64;
    if let Some(range) = layer.object_range(0, layer.layer_size()) {
        assert!(range.end <= size);
    }
    let chain = ChainReader::from_layers(disk, vec![layer]).unwrap();
    let mut scratch = ReadScratch::new();
    let mut buffer = vec![0; 65_536];
    for at in (0..disk.min(2 * DISK)).step_by(buffer.len()) {
        let length = buffer.len().min((disk - at) as usize);
        let _ = chain.read(at, &mut buffer[..length], &mut scratch);
    }
}

proptest! {
    #[test]
    fn a_damaged_layer_reads_or_is_refused(damage in damage(1..8), cut in 0..9_000usize) {
        let mut raw = damaged(layer().to_vec(), &damage);
        if let Ok(whole) = LsmtLayer::decode(&raw) {
            prop_assert!(whole.mappings().len() as u64 <= whole.index_entries());
        }
        read(&raw);
        // The same bytes compressed: their checksums are right and what they say is not.
        read(&zfile(&raw, Lz4Compressor));
        raw.truncate(raw.len() - cut);
        read(&raw);
    }

    #[test]
    fn a_damaged_zfile_reads_or_is_refused(
        damage in damage(1..8),
        zstd in any::<bool>(),
        sealed in any::<bool>(),
        offset in 0..DISK,
    ) {
        let file = if zstd {
            zfile(layer(), ZstdCompressor::new(3).unwrap())
        } else {
            zfile(layer(), Lz4Compressor)
        };
        let file = if sealed { file } else { unsealed(file) };
        let file = damaged(file, &damage);
        read(&file);
        if let Ok(open) = ZFile::open(&file) {
            prop_assert!(open.data_start() <= open.encoded_len());
            for block in 0..open.blocks().min(200) {
                let (at, length) = open.frame_extent(block).unwrap();
                prop_assert!(at + u64::from(length) <= file.len() as u64);
                let frame = &file[at as usize..][..length as usize];
                if let Ok(decoded) = open.decode_block(block, frame) {
                    prop_assert_eq!(decoded.len() as u64, open.block_len(block));
                }
            }
            let mut buffer = vec![0; 9_000];
            let _ = open.read_at(&file, offset, &mut buffer, &mut ReadScratch::new());
        }
    }

    #[test]
    fn arbitrary_bytes_open_or_are_refused(
        bytes in prop::collection::vec(any::<u8>(), 0..2_000),
        encoded in any::<u64>(),
    ) {
        read(&bytes);
        let _ = LsmtLayer::decode(&bytes);
        let _ = ZFile::open(&bytes);
        let _ = ZFile::from_frame_index(&bytes, encoded);
    }

    /// A frame index a memory generation holds apart from its blocks.
    #[test]
    fn a_damaged_frame_index_names_frames_or_is_refused(
        damage in damage(1..6),
        encoded in prop_oneof![any::<u64>(), 0..100_000u64],
    ) {
        let file = zfile(layer(), Lz4Compressor);
        let open = ZFile::open(&file).unwrap();
        let record = ZFILE_RECORD_BYTES as usize;
        let table = open.record().index_offset as usize;
        let index = [&file[..record], &file[table..]].concat();
        ZFile::from_frame_index(&index, file.len() as u64).unwrap();
        for index in [damaged(index.clone(), &damage), damaged(unsealed(index), &damage)] {
            for encoded in [file.len() as u64, encoded] {
                if let Ok(open) = ZFile::from_frame_index(&index, encoded) {
                    let (at, length) = open.frame_extent(open.blocks() - 1).unwrap();
                    prop_assert!(at + u64::from(length) <= encoded);
                }
            }
        }
    }
}

//! LSMT layers and ZFile against the `artifacts/` vectors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_layer_codec::{
    BLOCK_SALT, BlockCompressor, CODEC_LZ4, ChainReader, LayerEncoder, LayerError, LsmtLayer,
    OpenLayer, ReadScratch, SECTOR, SegmentMapping, ZFile, ZFileEncoder, crc32c_raw, lz4_literals,
    max_frame,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn bytes(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/artifacts")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn expected(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap()
}

fn sha256(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

fn refused(error: &LayerError) -> Value {
    json!({"refused": error.refusal().map(|r| r.as_str())})
}

fn decode_lsmt(file: &[u8]) -> Value {
    match LsmtLayer::decode(file) {
        Err(error) => refused(&error),
        Ok(layer) => {
            let mappings: Vec<Value> = layer
                .mappings()
                .iter()
                .map(|m| {
                    let mut v = json!({
                        "offset": m.offset(),
                        "length": m.length(),
                        "media_offset": m.media_offset(),
                        "zeroed": m.zeroed(),
                    });
                    if !m.zeroed() {
                        let start = (m.media_offset() * SECTOR) as usize;
                        let end = start + (m.length() * SECTOR) as usize;
                        v["sha256"] = json!(sha256(&file[start..end]));
                    }
                    v
                })
                .collect();
            json!({"virtual_size": layer.virtual_size(), "mappings": mappings})
        }
    }
}

fn decode_zfile(file: &[u8]) -> Value {
    let opened = ZFile::open(file).and_then(|zfile| {
        let content = ZFile::decode_all(file)?;
        Ok((zfile, content))
    });
    match opened {
        Err(error) => refused(&error),
        Ok((zfile, content)) => json!({
            "original_size": zfile.original_size(),
            "blocks": zfile.blocks(),
            "block_size": zfile.block_size(),
            "sha256": sha256(&content),
        }),
    }
}

#[test]
fn lsmt_layers_decode_as_expected() {
    for stem in ["lsmt-layer.valid", "lsmt-layer.invalid-size"] {
        assert_eq!(
            decode_lsmt(&bytes(&format!("{stem}.bin"))),
            expected(&format!("{stem}.expected.json")),
            "{stem}"
        );
    }
}

#[test]
fn the_lsmt_vector_is_its_encoding() {
    let vector = bytes("lsmt-layer.valid.bin");
    let layer = LsmtLayer::decode(&vector).unwrap();
    let data = &vector[4096..8192];
    let file = LsmtLayer::encode(layer.virtual_size(), layer.mappings(), data).unwrap();
    assert_eq!(file, vector);
}

#[test]
fn the_streaming_encoder_differs_only_where_upstream_places_a_zeroed_run() {
    let vector = bytes("lsmt-layer.valid.bin");
    let data = &vector[4096..8192];
    let mut encoder = LayerEncoder::new(Vec::new(), 1 << 20).unwrap();
    encoder.data(16 * SECTOR, data).unwrap();
    encoder.zero(64 * SECTOR, 16 * SECTOR).unwrap();
    let (file, summary) = encoder.finish().unwrap();
    assert_eq!(summary.index_entries, 2);
    // The vector's zeroed run names media sector 0; the encoder names the data's end, where
    // upstream's reader requires a zeroed run's media offset to lie.
    let mut patched = vector.clone();
    let zeroed = SegmentMapping::new(64, 16, 16, true).unwrap();
    patched[8192 + 16..8192 + 32].copy_from_slice(&zeroed.to_bytes());
    assert_eq!(file, patched);
    assert_eq!(
        decode_lsmt(&file)["mappings"][0],
        expected("lsmt-layer.valid.expected.json")["mappings"][0]
    );
}

#[test]
fn the_lsmt_vector_reads_as_a_disk() {
    let vector = bytes("lsmt-layer.valid.bin");
    let chain =
        ChainReader::from_layers(1 << 20, vec![OpenLayer::open(vector.clone()).unwrap()]).unwrap();
    let mut disk = vec![0xffu8; 1 << 20];
    chain.read(0, &mut disk, &mut ReadScratch::new()).unwrap();
    let mut want = vec![0u8; 1 << 20];
    want[16 * 512..24 * 512].copy_from_slice(&vector[4096..8192]);
    assert!(disk == want);
}

#[test]
fn zfiles_decode_as_expected() {
    for stem in ["zfile.valid", "zfile.invalid-block-crc"] {
        assert_eq!(
            decode_zfile(&bytes(&format!("{stem}.bin"))),
            expected(&format!("{stem}.expected.json")),
            "{stem}"
        );
    }
}

/// The vectors' content: `(7i + 3) mod 256` for 9,192 bytes.
fn vector_content() -> Vec<u8> {
    (0..8192 + 1000)
        .map(|i: usize| ((i * 7 + 3) & 0xff) as u8)
        .collect()
}

struct Literals;

impl BlockCompressor for Literals {
    fn codec(&self) -> u8 {
        CODEC_LZ4
    }

    fn level(&self) -> u8 {
        1
    }

    fn compress(&mut self, input: &[u8], output: &mut Vec<u8>) -> agentrun_layer_codec::Result<()> {
        lz4_literals(input, output);
        Ok(())
    }

    fn another(&self) -> agentrun_layer_codec::Result<Self> {
        Ok(Literals)
    }
}

#[test]
fn the_zfile_framing_is_the_vectors_byte_for_byte() {
    let content = vector_content();
    let mut encoder = ZFileEncoder::with_compressor(Vec::new(), 4096, Literals, u64::MAX).unwrap();
    encoder.push(&content).unwrap();
    let (file, _) = encoder.finish().unwrap();
    assert_eq!(file, bytes("zfile.valid.bin"));
}

/// An LZ4 block decoder written apart from the codec's, to read the encoder's frames.
fn lz4_decode(src: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let token = src[i];
        i += 1;
        let mut literals = usize::from(token >> 4);
        if literals == 15 {
            loop {
                let b = *src.get(i)?;
                i += 1;
                literals += usize::from(b);
                if b != 255 {
                    break;
                }
            }
        }
        out.extend_from_slice(src.get(i..i + literals)?);
        i += literals;
        if i >= src.len() {
            break;
        }
        let offset = usize::from(*src.get(i)?) | usize::from(*src.get(i + 1)?) << 8;
        i += 2;
        let mut length = usize::from(token & 15);
        if length == 15 {
            loop {
                let b = *src.get(i)?;
                i += 1;
                length += usize::from(b);
                if b != 255 {
                    break;
                }
            }
        }
        length += 4;
        if offset == 0 || offset > out.len() {
            return None;
        }
        for _ in 0..length {
            out.push(out[out.len() - offset]);
        }
        if out.len() > limit {
            return None;
        }
    }
    Some(out)
}

#[test]
fn the_lz4_encoder_round_trips_under_the_vectors_rules() {
    let content = vector_content();
    let mut encoder = ZFileEncoder::new(Vec::new(), 4096).unwrap();
    encoder.push(&content).unwrap();
    let (file, summary) = encoder.finish().unwrap();
    assert!(file.len() < bytes("zfile.valid.bin").len());
    assert_eq!(
        decode_zfile(&file),
        expected("zfile.valid.expected.json"),
        "the expected decode holds for the real encoder's bytes"
    );
    // Each frame, read by the independent decoder: within the bound, its CRC32C seeded with
    // the salt, decoding to its block.
    let zfile = ZFile::open(file.as_slice()).unwrap();
    let mut decoded = Vec::new();
    for block in 0..summary.blocks {
        let (offset, length) = zfile.frame_extent(block).unwrap();
        assert!(length > 4 && length <= max_frame(4096));
        let frame = &file[offset as usize..(offset + u64::from(length)) as usize];
        let (payload, crc) = frame.split_at(frame.len() - 4);
        assert_eq!(
            crc32c_raw(BLOCK_SALT, payload).to_le_bytes(),
            <[u8; 4]>::try_from(crc).unwrap()
        );
        decoded.extend(lz4_decode(payload, 4096).unwrap());
    }
    assert_eq!(decoded, content);
}

#[test]
fn a_zfile_lsmt_layer_reads_as_the_raw_one() {
    let raw = bytes("lsmt-layer.valid.bin");
    let mut encoder = ZFileEncoder::new(Vec::new(), 4096).unwrap();
    encoder.push(&raw).unwrap();
    let (stored, _) = encoder.finish().unwrap();
    let read = |object: Vec<u8>| {
        let chain =
            ChainReader::from_layers(1 << 20, vec![OpenLayer::open(object).unwrap()]).unwrap();
        let mut disk = vec![0u8; 1 << 20];
        chain.read(0, &mut disk, &mut ReadScratch::new()).unwrap();
        disk
    };
    assert!(read(stored) == read(raw));
}

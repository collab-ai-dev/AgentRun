use super::{
    BlockCompressor, CODEC_LZ4, FLAG_HEADER_AUTHORITATIVE, ReadScratch, ZFILE_RECORD_BYTES, ZFile,
    ZFileEncoder, ZFileRecord, lz4_literals,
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
}

#[test]
fn a_literal_compressor_writes_valid_lz4() {
    let data = content(5000);
    let mut encoder = ZFileEncoder::with_compressor(Vec::new(), 4096, Literals, u64::MAX).unwrap();
    encoder.push(&data).unwrap();
    let (file, _) = encoder.finish().unwrap();
    assert_eq!(ZFile::decode_all(&file).unwrap(), data);
}

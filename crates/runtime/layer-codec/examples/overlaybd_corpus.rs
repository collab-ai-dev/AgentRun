//! The conformance corpus of OverlayBD layers, and the tools the differential runs AgentRun's
//! side with.
//!
//! ```text
//! overlaybd_corpus write <dir>                     write the corpus (see `write`)
//! overlaybd_corpus verify <dir>                    read every corpus layer back; compare
//! overlaybd_corpus encode <image> <out> [<block>]  a flat image as one layer (ZFile of <block> bytes)
//! overlaybd_corpus flatten <out> <layer>...        a chain of layer files, base first, as a flat image
//! overlaybd_corpus unzfile <in> <out>              a ZFile's decoded bytes
//! ```
//!
//! Each command exits non-zero, naming the cause, where it fails.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agentrun_layer_codec::{
    ChainReader, LayerEncoder, OpenLayer, ReadScratch, SECTOR, ZFile, ZFileEncoder, ZstdCompressor,
};
use sha2::{Digest, Sha256};

type Outcome<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The corpus disk's size.
const DISK: u64 = 16 << 20;
/// The granule the image encoder looks for zero in.
const GRANULE: usize = 4096;

/// A run of the corpus disk.
enum Run {
    /// Bytes `(offset, length, seed)`; seed 0 makes incompressible bytes.
    Data(u64, u64, u64),
    /// An owned zero run: a zeroed mapping.
    Zero(u64, u64),
}

/// The corpus disk: data runs of several sizes (one past a mapping's 16,383 sectors), an owned
/// zero run, holes, an incompressible run, and the last sector.
fn runs() -> Vec<Run> {
    vec![
        Run::Data(0, 1 << 20, 1),
        Run::Zero(2 << 20, 64 << 10),
        Run::Data(3 << 20, 4096 + 512, 2),
        Run::Data(4 << 20, 9 << 20, 3),
        Run::Data(13 << 20, 1 << 20, 0),
        Run::Data(DISK - SECTOR, SECTOR, 4),
    ]
}

fn fill(offset: u64, length: u64, seed: u64) -> Vec<u8> {
    if seed == 0 {
        let mut x = 0x9e37_79b9_7f4a_7c15_u64 ^ offset;
        return (0..length)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x.to_le_bytes()[0]
            })
            .collect();
    }
    (0..length)
        .map(|i| {
            let at = offset + i;
            (at.wrapping_mul(31).wrapping_add(seed * 7) ^ (at >> 12)).to_le_bytes()[0]
        })
        .collect()
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A ZFile's codec: LZ4, or zstd at a level.
#[derive(Clone, Copy)]
enum Codec {
    Lz4,
    Zstd(u8),
}

fn zfile_of(raw: &[u8], block: u32, codec: Codec) -> Outcome<Vec<u8>> {
    match codec {
        Codec::Lz4 => {
            let mut encoder = ZFileEncoder::new(Vec::new(), block)?;
            encoder.push(raw)?;
            Ok(encoder.finish()?.0)
        }
        Codec::Zstd(level) => {
            let compressor = ZstdCompressor::new(level)?;
            let mut encoder =
                ZFileEncoder::with_compressor(Vec::new(), block, compressor, u64::MAX)?;
            encoder.push(raw)?;
            Ok(encoder.finish()?.0)
        }
    }
}

/// The corpus file names and what each holds.
const LAYERS: [(&str, Option<(u32, Codec)>); 4] = [
    ("agentrun.lsmt", None),
    ("agentrun.lz4-4k.zfile", Some((4096, Codec::Lz4))),
    ("agentrun.lz4-64k.zfile", Some((65_536, Codec::Lz4))),
    ("agentrun.zstd-16k.zfile", Some((16_384, Codec::Zstd(3)))),
];

/// Writes `disk.img` (the expected disk, made without the codec), the disk as a raw LSMT layer,
/// as ZFile LZ4 layers of 4 and 64 KiB blocks and as a ZFile zstd layer of 16 KiB blocks, and
/// `SHA256SUMS` of them all.
fn write(dir: &Path) -> Outcome {
    std::fs::create_dir_all(dir)?;
    let mut disk = vec![0u8; DISK as usize];
    let mut encoder = LayerEncoder::new(Vec::new(), DISK)?;
    for run in runs() {
        match run {
            Run::Data(offset, length, seed) => {
                let bytes = fill(offset, length, seed);
                disk[offset as usize..(offset + length) as usize].copy_from_slice(&bytes);
                encoder.data(offset, &bytes)?;
            }
            Run::Zero(offset, length) => encoder.zero(offset, length)?,
        }
    }
    let (raw, _) = encoder.finish()?;
    let mut sums = String::new();
    let mut put = |name: &str, bytes: &[u8]| -> Outcome {
        std::fs::write(dir.join(name), bytes)?;
        sums.push_str(&format!("{}  {name}\n", sha256_hex(bytes)));
        Ok(())
    };
    put("disk.img", &disk)?;
    for (name, block) in LAYERS {
        match block {
            None => put(name, &raw)?,
            Some((block, codec)) => put(name, &zfile_of(&raw, block, codec)?)?,
        }
    }
    std::fs::write(dir.join("SHA256SUMS"), sums)?;
    Ok(())
}

fn open(path: &Path) -> Outcome<OpenLayer<Vec<u8>>> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    OpenLayer::open(bytes).map_err(|e| format!("{}: {e:?}", path.display()).into())
}

/// Opens a chain of layer files, base first, over the largest virtual size.
fn chain(layers: &[PathBuf]) -> Outcome<ChainReader<Vec<u8>>> {
    let layers = layers
        .iter()
        .map(|p| open(p))
        .collect::<Outcome<Vec<_>>>()?;
    let size = layers
        .iter()
        .map(|l| l.lsmt().virtual_size())
        .max()
        .unwrap_or(0);
    Ok(ChainReader::from_layers(size, layers)?)
}

/// Reads a chain of layer files, base first, as its flat disk (the largest virtual size).
fn flat(layers: &[PathBuf]) -> Outcome<Vec<u8>> {
    let chain = chain(layers)?;
    let mut disk = vec![0u8; chain.virtual_size() as usize];
    chain.read(0, &mut disk, &mut ReadScratch::new())?;
    Ok(disk)
}

/// Writes the flat disk of a chain to `out` a piece at a time; answers its SHA-256.
fn flatten_to(out: &Path, layers: &[PathBuf]) -> Outcome<String> {
    let chain = chain(layers)?;
    let mut sink = BufWriter::new(File::create(out)?);
    let mut hasher = Sha256::new();
    let mut scratch = ReadScratch::new();
    let mut piece = vec![0u8; 4 << 20];
    let mut offset = 0u64;
    while offset < chain.virtual_size() {
        let n = (chain.virtual_size() - offset).min(piece.len() as u64) as usize;
        chain.read(offset, &mut piece[..n], &mut scratch)?;
        hasher.update(&piece[..n]);
        sink.write_all(&piece[..n])?;
        offset += n as u64;
    }
    sink.flush()?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Reads every corpus layer back and compares it with `disk.img`; a ZFile's decoded bytes
/// must be the raw layer's.
fn verify(dir: &Path) -> Outcome {
    let disk = std::fs::read(dir.join("disk.img"))?;
    let raw = std::fs::read(dir.join("agentrun.lsmt"))?;
    let mut checked = 0;
    for (name, block) in LAYERS {
        let path = dir.join(name);
        let got = flat(std::slice::from_ref(&path))?;
        if got != disk {
            return Err(format!("{name} does not read as disk.img").into());
        }
        if block.is_some() {
            let decoded = ZFile::decode_all(&std::fs::read(&path)?)?;
            if decoded != raw {
                return Err(format!("{name} does not decode to agentrun.lsmt").into());
            }
        }
        println!("ok {name}");
        checked += 1;
    }
    if checked == 0 {
        return Err("no corpus layer was checked".into());
    }
    Ok(())
}

/// Encodes a flat image as one layer: each run of non-zero 4 KiB granules is data; zero
/// granules are left as holes.
fn encode(image: &Path, out: &Path, block: Option<u32>) -> Outcome {
    let mut input = File::open(image)?;
    let size = input.metadata()?.len();
    if size % SECTOR != 0 {
        return Err("an image that is not whole sectors".into());
    }
    let sink = BufWriter::new(File::create(out)?);
    let mut scan = |encoder: &mut dyn FnMut(u64, &[u8]) -> Outcome| -> Outcome {
        let mut buf = vec![0u8; 1 << 20];
        let mut offset = 0u64;
        while offset < size {
            let n = (size - offset).min(buf.len() as u64) as usize;
            input.read_exact(&mut buf[..n])?;
            let mut i = 0;
            while i < n {
                let end = (i + GRANULE).min(n);
                if buf[i..end].iter().any(|&b| b != 0) {
                    let mut stop = end;
                    while stop < n && buf[stop..(stop + GRANULE).min(n)].iter().any(|&b| b != 0) {
                        stop = (stop + GRANULE).min(n);
                    }
                    encoder(offset + i as u64, &buf[i..stop])?;
                    i = stop;
                } else {
                    i = end;
                }
            }
            offset += n as u64;
        }
        Ok(())
    };
    match block {
        None => {
            let mut layer = LayerEncoder::new(sink, size)?;
            scan(&mut |at, bytes| Ok(layer.data(at, bytes)?))?;
            layer.finish()?.0.flush()?;
        }
        Some(block) => {
            let mut layer = LayerEncoder::new(ZFileEncoder::new(sink, block)?, size)?;
            scan(&mut |at, bytes| Ok(layer.data(at, bytes)?))?;
            let (zfile, _) = layer.finish()?;
            zfile.finish()?.0.flush()?;
        }
    }
    Ok(())
}

fn run(args: &[String]) -> Outcome {
    let path = |i: usize| -> Outcome<PathBuf> {
        args.get(i)
            .map(PathBuf::from)
            .ok_or_else(|| "missing an argument; see the usage at the top of the source".into())
    };
    match args.first().map(String::as_str) {
        Some("write") => write(&path(1)?),
        Some("verify") => verify(&path(1)?),
        Some("encode") => {
            let block = match args.get(3) {
                Some(text) => Some(text.parse::<u32>()?),
                None => None,
            };
            encode(&path(1)?, &path(2)?, block)
        }
        Some("flatten") => {
            let layers: Vec<PathBuf> = args.iter().skip(2).map(PathBuf::from).collect();
            if layers.is_empty() {
                return Err("flatten needs at least one layer".into());
            }
            println!("{}", flatten_to(&path(1)?, &layers)?);
            Ok(())
        }
        Some("unzfile") => {
            let decoded = ZFile::decode_all(&std::fs::read(path(1)?)?)?;
            std::fs::write(path(2)?, decoded)?;
            Ok(())
        }
        _ => Err("usage: overlaybd_corpus write|verify|encode|flatten|unzfile ...".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("overlaybd_corpus: {error}");
            ExitCode::FAILURE
        }
    }
}

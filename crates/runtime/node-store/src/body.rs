//! Body encoding: a shard's bodies are zstd-compressed JSON at level 1 against a dictionary that
//! ships with the binary; the node database's bodies are plain JSON.
//!
//! Every hot-path write encodes its bodies before it takes a writer, so an encode never runs
//! under a lock of the store.

use std::cell::RefCell;
use std::fmt;
use std::sync::OnceLock;

use serde::Serialize;
use serde::de::DeserializeOwned;
use snafu::ResultExt;
use zstd::bulk::{Compressor, Decompressor};
use zstd::dict::{DecoderDictionary, EncoderDictionary};

use crate::error::{
    BodyTooLargeSnafu, CompressSnafu, DecodeBodySnafu, DecompressSnafu, EncodeBodySnafu, Result,
};

/// The zstd level of a shard body: the fastest.
pub const SHARD_LEVEL: i32 = 1;

/// The most bytes a body decodes to.
pub const MAX_BODY_BYTES: usize = 16 << 20;

/// The dictionary every shard body is compressed against. A change of it moves the shard
/// layout number.
pub const SHARD_DICTIONARY: &[u8] = include_bytes!("body/shard.dict");

/// The codec of a database's bodies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BodyCodec {
    /// zstd at level 1 against the shipped dictionary.
    Shard,
    /// Plain JSON.
    Node,
}

impl BodyCodec {
    /// Encodes `value` as a shard body.
    pub fn shard<T: Serialize + ?Sized>(table: &'static str, value: &T) -> Result<ShardBody> {
        let json = serde_json::to_vec(value).context(EncodeBodySnafu { table })?;
        compress(table, &json).map(ShardBody)
    }

    /// Encodes `value` as a node database body.
    pub fn json<T: Serialize + ?Sized>(table: &'static str, value: &T) -> Result<JsonBody> {
        serde_json::to_vec(value)
            .map(|bytes| JsonBody(bytes.into_boxed_slice()))
            .context(EncodeBodySnafu { table })
    }

    /// Decodes a stored body of this codec.
    pub fn decode<T: DeserializeOwned>(self, table: &'static str, bytes: &[u8]) -> Result<T> {
        match self {
            BodyCodec::Shard => {
                let json = decompress(table, bytes)?;
                serde_json::from_slice(&json).context(DecodeBodySnafu { table })
            }
            BodyCodec::Node => serde_json::from_slice(bytes).context(DecodeBodySnafu { table }),
        }
    }
}

/// An encoded shard body.
#[derive(Clone, PartialEq, Eq)]
pub struct ShardBody(Box<[u8]>);

impl ShardBody {
    /// The stored bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Decodes the body as `T`.
    pub fn decode<T: DeserializeOwned>(&self, table: &'static str) -> Result<T> {
        BodyCodec::Shard.decode(table, &self.0)
    }

    pub(crate) fn from_stored(bytes: Vec<u8>) -> Self {
        ShardBody(bytes.into_boxed_slice())
    }
}

impl fmt::Debug for ShardBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ShardBody({} bytes)", self.0.len())
    }
}

/// An encoded node database body: plain JSON.
#[derive(Clone, PartialEq, Eq)]
pub struct JsonBody(Box<[u8]>);

impl JsonBody {
    /// The stored bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// Decodes the body as `T`.
    pub fn decode<T: DeserializeOwned>(&self, table: &'static str) -> Result<T> {
        BodyCodec::Node.decode(table, &self.0)
    }

    /// The empty object, for a row whose body holds nothing yet.
    pub fn empty() -> Self {
        JsonBody(Box::from(&b"{}"[..]))
    }

    pub(crate) fn from_stored(bytes: Vec<u8>) -> Self {
        JsonBody(bytes.into_boxed_slice())
    }
}

impl fmt::Debug for JsonBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "JsonBody({})", String::from_utf8_lossy(&self.0))
    }
}

struct Dictionaries {
    encoder: EncoderDictionary<'static>,
    decoder: DecoderDictionary<'static>,
}

fn dictionaries(table: &'static str) -> Result<&'static Dictionaries> {
    static DICTIONARIES: OnceLock<Option<Dictionaries>> = OnceLock::new();
    let prepared = DICTIONARIES.get_or_init(|| {
        let encoder = EncoderDictionary::try_copy(SHARD_DICTIONARY, SHARD_LEVEL).ok()?;
        let decoder = DecoderDictionary::try_copy(SHARD_DICTIONARY).ok()?;
        Some(Dictionaries { encoder, decoder })
    });
    match prepared {
        Some(prepared) => Ok(prepared),
        None => Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "the shipped dictionary does not load",
        ))
        .context(CompressSnafu { table }),
    }
}

thread_local! {
    static COMPRESSOR: RefCell<Option<Compressor<'static>>> = const { RefCell::new(None) };
    static DECOMPRESSOR: RefCell<Option<Decompressor<'static>>> = const { RefCell::new(None) };
}

fn compress(table: &'static str, json: &[u8]) -> Result<Box<[u8]>> {
    let prepared = dictionaries(table)?;
    COMPRESSOR.with(|cell| {
        let mut slot = cell.borrow_mut();
        let compressor = match slot.as_mut() {
            Some(compressor) => compressor,
            None => slot.insert(
                Compressor::with_prepared_dictionary(&prepared.encoder)
                    .context(CompressSnafu { table })?,
            ),
        };
        compressor
            .compress(json)
            .map(Vec::into_boxed_slice)
            .context(CompressSnafu { table })
    })
}

fn decompress(table: &'static str, bytes: &[u8]) -> Result<Vec<u8>> {
    if let Some(declared) = Decompressor::upper_bound(bytes)
        && declared > MAX_BODY_BYTES
    {
        return BodyTooLargeSnafu {
            table,
            declared: declared as u64,
            bound: MAX_BODY_BYTES as u64,
        }
        .fail();
    }
    let prepared = dictionaries(table)?;
    DECOMPRESSOR.with(|cell| {
        let mut slot = cell.borrow_mut();
        let decompressor = match slot.as_mut() {
            Some(decompressor) => decompressor,
            None => slot.insert(
                Decompressor::with_prepared_dictionary(&prepared.decoder)
                    .context(DecompressSnafu { table })?,
            ),
        };
        decompressor
            .decompress(bytes, MAX_BODY_BYTES)
            .context(DecompressSnafu { table })
    })
}

#[cfg(test)]
#[path = "body.test.rs"]
mod tests;

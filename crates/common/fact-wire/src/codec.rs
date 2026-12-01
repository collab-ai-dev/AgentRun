//! Compressed facts: an inventory, a report or a delta deflated into a zlib container (RFC 1950).
//!
//! A sender compresses a payload over [`COMPRESS_OVER_BYTES`] when deflate level 1 makes it
//! smaller ([`compress`]). A receiver refuses a promised size over [`MAX_INFLATED_BYTES`] before
//! it allocates, and a payload that inflates to another size than it promised ([`inflate`]).

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use prost::Message;
use snafu::ResultExt;

use crate::error::{DecodeSnafu, InflateSnafu, Result, malformed};
use crate::node::v1::{CompressedFact, FactKind, NodeInventory, RosterDelta, StateReport};

/// A payload at or under this size is sent as it is.
pub const COMPRESS_OVER_BYTES: usize = 512;

/// The most bytes a frame may hold, on both channels.
pub const MAX_FRAME_BYTES: usize = 4 << 20;

/// The most bytes a compressed fact may promise.
pub const MAX_INFLATED_BYTES: u32 = 8 << 20;

/// A fact payload, inflated where it came compressed.
#[derive(Clone, Debug, PartialEq)]
pub enum FactPayload {
    /// A node's inventory.
    Inventory(Box<NodeInventory>),
    /// A state report.
    State(Box<StateReport>),
    /// A roster delta or reset.
    Roster(Box<RosterDelta>),
}

impl FactPayload {
    /// An inventory payload.
    pub fn inventory(inventory: NodeInventory) -> Self {
        FactPayload::Inventory(Box::new(inventory))
    }

    /// A state report payload.
    pub fn state(report: StateReport) -> Self {
        FactPayload::State(Box::new(report))
    }

    /// A roster delta payload.
    pub fn roster(delta: RosterDelta) -> Self {
        FactPayload::Roster(Box::new(delta))
    }
}

impl FactPayload {
    fn kind(&self) -> FactKind {
        match self {
            FactPayload::Inventory(_) => FactKind::Inventory,
            FactPayload::State(_) => FactKind::State,
            FactPayload::Roster(_) => FactKind::Roster,
        }
    }

    fn encode(&self) -> Vec<u8> {
        match self {
            FactPayload::Inventory(message) => message.encode_to_vec(),
            FactPayload::State(message) => message.encode_to_vec(),
            FactPayload::Roster(message) => message.encode_to_vec(),
        }
    }
}

/// The compressed form of a payload, where it is worth sending: over [`COMPRESS_OVER_BYTES`],
/// at most [`MAX_INFLATED_BYTES`], and smaller deflated at level 1. `None` sends it as it is.
pub fn compress(payload: &FactPayload) -> Result<Option<CompressedFact>> {
    let plain = payload.encode();
    let Ok(promised) = u32::try_from(plain.len()) else {
        return Ok(None);
    };
    if plain.len() <= COMPRESS_OVER_BYTES || promised > MAX_INFLATED_BYTES {
        return Ok(None);
    }
    let mut encoder = ZlibEncoder::new(Vec::with_capacity(plain.len() / 2), Compression::new(1));
    encoder.write_all(&plain).context(InflateSnafu)?;
    let data = encoder.finish().context(InflateSnafu)?;
    if data.len() >= plain.len() {
        return Ok(None);
    }
    Ok(Some(CompressedFact {
        kind: payload.kind() as i32,
        uncompressed_bytes: promised,
        data,
    }))
}

/// Inflates a compressed fact and decodes the message it names.
pub fn inflate(compressed: &CompressedFact) -> Result<FactPayload> {
    let kind = FactKind::try_from(compressed.kind)
        .ok()
        .filter(|kind| *kind != FactKind::Unspecified);
    let Some(kind) = kind else {
        return malformed("compressed fact", "no known inner kind");
    };
    if compressed.uncompressed_bytes > MAX_INFLATED_BYTES {
        return malformed("compressed fact", "a promised size over 8 MiB");
    }
    let promised = compressed.uncompressed_bytes as usize;
    let mut inflated = Vec::with_capacity(promised);
    // Read one byte past the promise, so a payload that inflates larger is caught without
    // inflating all of it.
    ZlibDecoder::new(compressed.data.as_slice())
        .take(promised as u64 + 1)
        .read_to_end(&mut inflated)
        .context(InflateSnafu)?;
    if inflated.len() != promised {
        return malformed(
            "compressed fact",
            "it inflates to another size than it promised",
        );
    }
    Ok(match kind {
        FactKind::Inventory => FactPayload::inventory(
            NodeInventory::decode(inflated.as_slice()).context(DecodeSnafu {
                what: "compressed inventory",
            })?,
        ),
        FactKind::State => FactPayload::state(StateReport::decode(inflated.as_slice()).context(
            DecodeSnafu {
                what: "compressed state report",
            },
        )?),
        FactKind::Roster => FactPayload::roster(RosterDelta::decode(inflated.as_slice()).context(
            DecodeSnafu {
                what: "compressed roster delta",
            },
        )?),
        FactKind::Unspecified => return malformed("compressed fact", "no known inner kind"),
    })
}

#[cfg(test)]
#[path = "codec.test.rs"]
mod tests;

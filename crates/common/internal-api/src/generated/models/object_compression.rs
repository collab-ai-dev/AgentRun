// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum ObjectCompression {
    #[serde(rename = "none")]
    None,
    #[serde(rename = "lz4")]
    Lz4,
    #[serde(rename = "zstd:1")]
    ZstdColon1,
    #[serde(rename = "zstd:2")]
    ZstdColon2,
    #[serde(rename = "zstd:3")]
    ZstdColon3,
    #[serde(rename = "zstd:4")]
    ZstdColon4,
    #[serde(rename = "zstd:5")]
    ZstdColon5,
    #[serde(rename = "zstd:6")]
    ZstdColon6,
    #[serde(rename = "zstd:7")]
    ZstdColon7,
    #[serde(rename = "zstd:8")]
    ZstdColon8,
    #[serde(rename = "zstd:9")]
    ZstdColon9,
    #[serde(rename = "zstd:10")]
    ZstdColon10,
    #[serde(rename = "zstd:11")]
    ZstdColon11,
    #[serde(rename = "zstd:12")]
    ZstdColon12,
    #[serde(rename = "zstd:13")]
    ZstdColon13,
    #[serde(rename = "zstd:14")]
    ZstdColon14,
    #[serde(rename = "zstd:15")]
    ZstdColon15,
    #[serde(rename = "zstd:16")]
    ZstdColon16,
    #[serde(rename = "zstd:17")]
    ZstdColon17,
    #[serde(rename = "zstd:18")]
    ZstdColon18,
    #[serde(rename = "zstd:19")]
    ZstdColon19,
    #[serde(rename = "zstd:20")]
    ZstdColon20,
    #[serde(rename = "zstd:21")]
    ZstdColon21,
    #[serde(rename = "zstd:22")]
    ZstdColon22,
}

impl std::fmt::Display for ObjectCompression {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::None => write!(f, "none"),
            Self::Lz4 => write!(f, "lz4"),
            Self::ZstdColon1 => write!(f, "zstd:1"),
            Self::ZstdColon2 => write!(f, "zstd:2"),
            Self::ZstdColon3 => write!(f, "zstd:3"),
            Self::ZstdColon4 => write!(f, "zstd:4"),
            Self::ZstdColon5 => write!(f, "zstd:5"),
            Self::ZstdColon6 => write!(f, "zstd:6"),
            Self::ZstdColon7 => write!(f, "zstd:7"),
            Self::ZstdColon8 => write!(f, "zstd:8"),
            Self::ZstdColon9 => write!(f, "zstd:9"),
            Self::ZstdColon10 => write!(f, "zstd:10"),
            Self::ZstdColon11 => write!(f, "zstd:11"),
            Self::ZstdColon12 => write!(f, "zstd:12"),
            Self::ZstdColon13 => write!(f, "zstd:13"),
            Self::ZstdColon14 => write!(f, "zstd:14"),
            Self::ZstdColon15 => write!(f, "zstd:15"),
            Self::ZstdColon16 => write!(f, "zstd:16"),
            Self::ZstdColon17 => write!(f, "zstd:17"),
            Self::ZstdColon18 => write!(f, "zstd:18"),
            Self::ZstdColon19 => write!(f, "zstd:19"),
            Self::ZstdColon20 => write!(f, "zstd:20"),
            Self::ZstdColon21 => write!(f, "zstd:21"),
            Self::ZstdColon22 => write!(f, "zstd:22"),
        }
    }
}

impl Default for ObjectCompression {
    fn default() -> ObjectCompression {
        Self::None
    }
}

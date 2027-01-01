//! What both tools' command lines share.

use agentrun_image_builder::DirectSubtree;
use snafu::ResultExt;

use crate::error::{BuildSnafu, InvalidSnafu, Result, ToolError, invalid};

/// The refusal of a command line that lacks `name`.
pub fn missing(name: &'static str) -> ToolError {
    InvalidSnafu {
        what: "a command line",
        detail: format!("{name} is required"),
    }
    .build()
}

/// Parses `--direct PATH[:UID:GID:MODE]` options.
pub fn parse_direct(texts: &[String]) -> Result<Vec<DirectSubtree>> {
    texts
        .iter()
        .map(|text| DirectSubtree::parse(text).context(BuildSnafu))
        .collect()
}

/// The async runtime a command runs its network work on.
pub fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            InvalidSnafu {
                what: "the async runtime",
                detail: error.to_string(),
            }
            .build()
        })
}

/// The refusal of an option's text.
pub fn invalid_text(option: &'static str, error: &dyn std::fmt::Display) -> ToolError {
    InvalidSnafu {
        what: option,
        detail: error.to_string(),
    }
    .build()
}

/// The JSON of a runtime option: the text itself where it is an object, or the content of the
/// file that it names.
pub fn runtime_text(text: &str) -> Result<String> {
    if text.trim_start().starts_with('{') {
        return Ok(text.to_owned());
    }
    std::fs::read_to_string(text).context(crate::error::IoSnafu {
        action: "read the runtime",
        path: text,
    })
}

/// Parses `--object-compression` and `--zfile-block-kib`.
pub fn compression(
    text: &str,
    block_kib: u32,
) -> Result<agentrun_image_builder::ObjectCompression> {
    agentrun_image_builder::ObjectCompression::parse(text, block_kib).context(BuildSnafu)
}

/// Parses a size: bytes, or a whole number with a binary suffix (`K`, `M`, `G`, `T`, with an
/// optional `i` and `B`).
pub fn parse_size(text: &str) -> Result<u64> {
    let trimmed = text.trim();
    let digits_end = trimmed
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    let (digits, suffix) = trimmed.split_at(digits_end);
    let Ok(value) = digits.parse::<u64>() else {
        return invalid("a size", format!("`{text}` is not a whole number"));
    };
    let shift = match suffix.trim_end_matches('B').trim_end_matches('i') {
        "" => 0,
        "K" | "k" => 10,
        "M" | "m" => 20,
        "G" | "g" => 30,
        "T" | "t" => 40,
        _ => return invalid("a size", format!("`{text}` has an unknown unit")),
    };
    match value.checked_mul(1 << shift) {
        Some(bytes) => Ok(bytes),
        None => invalid("a size", format!("`{text}` is past 2^64 bytes")),
    }
}

/// Prints a report as JSON on stdout.
pub fn print_json<T: serde::Serialize>(report: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(report).context(crate::error::JsonSnafu {
        what: "the report".to_owned(),
    })?;
    println!("{text}");
    Ok(())
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;

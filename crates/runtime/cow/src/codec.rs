//! Little-endian fields, CRC32C over a record with its CRC field read as zero, and the checks
//! every format shares.

use snafu::ensure;

use crate::error::{Format, LengthSnafu, MagicSnafu, NameSnafu, Result, ValueSnafu, VersionSnafu};

/// `n` rounded up to a multiple of `to` (a power of two). Saturates instead of wrapping.
pub(crate) const fn round_up(n: u64, to: u64) -> u64 {
    match n.checked_add(to - 1) {
        Some(sum) => sum & !(to - 1),
        None => !(to - 1),
    }
}

/// The bytes `at..at + N` of a record whose length the caller checked.
pub(crate) fn array<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    let mut out = [0u8; N];
    out.copy_from_slice(&bytes[at..at + N]);
    out
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(array(bytes, at))
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(array(bytes, at))
}

pub(crate) fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(array(bytes, at))
}

pub(crate) fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
}

/// The CRC32C of `bytes` with the four bytes at `field` read as zero.
pub(crate) fn crc_without(bytes: &[u8], field: usize) -> u32 {
    let crc = crc32c::crc32c(&bytes[..field]);
    let crc = crc32c::crc32c_append(crc, &[0; 4]);
    crc32c::crc32c_append(crc, &bytes[field + 4..])
}

/// A record of exactly `N` bytes.
pub(crate) fn exact<'a, const N: usize>(
    format: Format,
    field: &'static str,
    bytes: &'a [u8],
) -> Result<&'a [u8; N]> {
    bytes.try_into().ok().ok_or_else(|| {
        LengthSnafu {
            format,
            field,
            expected: N as u64,
            actual: bytes.len() as u64,
        }
        .build()
    })
}

/// Checks a magic whose last `version_len` bytes are its version: the same prefix with another
/// version is refused as an unsupported version, anything else as a bad magic.
pub(crate) fn check_magic(
    format: Format,
    found: [u8; 8],
    expected: &[u8; 8],
    version_len: usize,
) -> Result<()> {
    if found == *expected {
        return Ok(());
    }
    let prefix = 8 - version_len;
    ensure!(
        found[..prefix] != expected[..prefix],
        VersionSnafu {
            format,
            found,
            expected: *expected,
        }
    );
    MagicSnafu {
        format,
        found,
        expected: *expected,
    }
    .fail()
}

/// Refuses the first byte of `bytes` that is not zero; `base` is the offset of `bytes` in its
/// record.
pub(crate) fn check_zero(
    format: Format,
    field: &'static str,
    bytes: &[u8],
    base: u64,
) -> Result<()> {
    match bytes.iter().position(|b| *b != 0) {
        None => Ok(()),
        Some(at) => ValueSnafu {
            format,
            field,
            value: base + at as u64,
            reason: "a reserved byte at this offset is not zero",
        }
        .fail(),
    }
}

/// Decodes one plain file name of at most `max` bytes: UTF-8, not empty, no `/`, no NUL, not `.`
/// or `..`.
pub(crate) fn file_name<'a>(
    format: Format,
    field: &'static str,
    bytes: &'a [u8],
    max: usize,
) -> Result<&'a str> {
    let name = std::str::from_utf8(bytes).ok().ok_or_else(|| {
        NameSnafu {
            format,
            field,
            reason: "it is not UTF-8",
        }
        .build()
    })?;
    check_file_name(format, field, name, max)?;
    Ok(name)
}

/// Checks that `name` is one plain file name of at most `max` bytes.
pub(crate) fn check_file_name(
    format: Format,
    field: &'static str,
    name: &str,
    max: usize,
) -> Result<()> {
    let reason = if name.is_empty() {
        "it is empty"
    } else if name.len() > max {
        "it is too long"
    } else if name.contains('/') {
        "it holds `/`"
    } else if name.contains('\0') {
        "it holds a NUL"
    } else if name == "." || name == ".." {
        "it is `.` or `..`"
    } else {
        return Ok(());
    };
    NameSnafu {
        format,
        field,
        reason,
    }
    .fail()
}

/// Checks a logical size: 1 to `MAX_SIZE`, a multiple of the block.
pub(crate) fn check_size(format: Format, size: u64) -> Result<()> {
    let reason = if size == 0 {
        "the size is zero"
    } else if !size.is_multiple_of(crate::delta::BLOCK) {
        "the size is not a multiple of 4096"
    } else if size > crate::delta::MAX_SIZE {
        "the size is above 256 GiB"
    } else {
        return Ok(());
    };
    ValueSnafu {
        format,
        field: "size",
        value: size,
        reason,
    }
    .fail()
}

/// A length in memory: refuses one this platform cannot address.
pub(crate) fn to_usize(format: Format, field: &'static str, value: u64) -> Result<usize> {
    usize::try_from(value).ok().ok_or_else(|| {
        ValueSnafu {
            format,
            field,
            value,
            reason: "it does not fit in memory on this platform",
        }
        .build()
    })
}

/// Refuses a slice shorter than `expected`.
pub(crate) fn check_len(
    format: Format,
    field: &'static str,
    actual: usize,
    expected: usize,
) -> Result<()> {
    ensure!(
        actual >= expected,
        LengthSnafu {
            format,
            field,
            expected: expected as u64,
            actual: actual as u64,
        }
    );
    Ok(())
}

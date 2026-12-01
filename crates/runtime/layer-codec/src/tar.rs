//! The tar archive a disk layer object is: one member, the layer file.

use agentrun_artifact_format::Extent;

use crate::error::{Refusal, Result, bad_input, refuse};

/// A tar block.
pub const TAR_BLOCK: u64 = 512;
/// The smallest member that carries a PAX `size` record: 8 GiB, past an 11-digit octal size.
pub const PAX_SIZE_FROM: u64 = 8 << 30;

/// The headers that open a one-member archive of `size` bytes named `name`: one ustar header
/// below 8 GiB; above, a PAX header with a `size` record, then the member's header with an
/// octal size of zero. The payload follows the headers.
pub fn tar_headers(name: &str, size: u64) -> Result<Vec<u8>> {
    if name.is_empty() || name.len() > 100 || name.bytes().any(|b| b == 0) {
        return bad_input("a tar member name that is empty, longer than 100 bytes or holds NUL");
    }
    let mut out = Vec::with_capacity(3 * TAR_BLOCK as usize);
    if size < PAX_SIZE_FROM {
        out.extend_from_slice(&ustar(name, size, b'0'));
        return Ok(out);
    }
    let record = pax_record("size", &size.to_string());
    let pax_name = format!("PaxHeaders/{}", &name[..name.len().min(89)]);
    out.extend_from_slice(&ustar(&pax_name, record.len() as u64, b'x'));
    out.extend_from_slice(&record);
    out.resize(out.len().next_multiple_of(TAR_BLOCK as usize), 0);
    out.extend_from_slice(&ustar(name, 0, b'0'));
    Ok(out)
}

/// What follows a payload of `size` bytes: zeros to the block, then the two end blocks.
pub fn tar_trailer(size: u64) -> Vec<u8> {
    let pad = (size.next_multiple_of(TAR_BLOCK) - size) as usize;
    vec![0u8; pad + 2 * TAR_BLOCK as usize]
}

/// The extent of the one member's payload, from the archive's first bytes (its headers).
pub fn tar_payload(head: &[u8]) -> Result<Extent> {
    let first = header(head, 0)?;
    let (size, member_at) = if first[156] == b'x' {
        let length = octal(&first[124..136])?;
        let body = head
            .get(TAR_BLOCK as usize..(TAR_BLOCK + length) as usize)
            .unwrap_or_default();
        if body.len() as u64 != length {
            return refuse(
                "a tar archive",
                Refusal::Layout,
                "a PAX header past the bytes given",
            );
        }
        let pax = pax_size(body)?;
        let at = TAR_BLOCK + length.next_multiple_of(TAR_BLOCK);
        let own = octal(&header(head, at as usize)?[124..136])?;
        if own != 0 && pax.is_some() {
            return refuse(
                "a tar archive",
                Refusal::Layout,
                "a member size beside a PAX size",
            );
        }
        (pax.unwrap_or(own), at)
    } else {
        (octal(&first[124..136])?, 0)
    };
    let member = header(head, member_at as usize)?;
    if !matches!(member[156], b'0' | 0) {
        return refuse(
            "a tar archive",
            Refusal::Layout,
            "a first member that is not a file",
        );
    }
    Ok(Extent {
        offset: member_at + TAR_BLOCK,
        length: size,
    })
}

fn header(head: &[u8], at: usize) -> Result<&[u8]> {
    let Some(block) = head.get(at..at + TAR_BLOCK as usize) else {
        return refuse(
            "a tar archive",
            Refusal::Layout,
            "a header past the bytes given",
        );
    };
    if &block[257..262] != b"ustar" {
        return refuse("a tar archive", Refusal::Magic, "not a ustar header");
    }
    let stored = octal(&block[148..156])?;
    let sum: u64 = block
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                32
            } else {
                u64::from(b)
            }
        })
        .sum();
    if stored != sum {
        return refuse(
            "a tar archive",
            Refusal::Layout,
            "a header checksum that does not match",
        );
    }
    Ok(block)
}

fn octal(field: &[u8]) -> Result<u64> {
    let digits = field
        .iter()
        .copied()
        .skip_while(|&b| b == b' ')
        .take_while(|&b| (b'0'..=b'7').contains(&b));
    let mut value: u64 = 0;
    for d in digits {
        value = match value.checked_mul(8) {
            Some(v) => v + u64::from(d - b'0'),
            None => return refuse("a tar archive", Refusal::Layout, "an octal field past 2^64"),
        };
    }
    Ok(value)
}

fn pax_size(body: &[u8]) -> Result<Option<u64>> {
    let mut rest = body;
    let mut size = None;
    while !rest.is_empty() {
        let space = rest.iter().position(|&b| b == b' ');
        let length = space
            .and_then(|s| std::str::from_utf8(&rest[..s]).ok())
            .and_then(|t| t.parse::<usize>().ok());
        let Some(record) = length.and_then(|n| rest.get(..n)) else {
            return refuse("a tar archive", Refusal::Layout, "a malformed PAX record");
        };
        let text = std::str::from_utf8(record).unwrap_or_default();
        if let Some((_, kv)) = text.split_once(' ')
            && let Some(value) = kv.strip_prefix("size=")
        {
            match value.trim_end_matches('\n').parse::<u64>() {
                Ok(v) => size = Some(v),
                Err(_) => {
                    return refuse("a tar archive", Refusal::Layout, "a PAX size not a number");
                }
            }
        }
        rest = &rest[record.len()..];
    }
    Ok(size)
}

fn pax_record(key: &str, value: &str) -> Vec<u8> {
    // The record's length counts its own digits.
    let body = format!(" {key}={value}\n");
    let mut length = body.len() + 1;
    while length.to_string().len() + body.len() != length {
        length = length.to_string().len() + body.len();
    }
    format!("{length}{body}").into_bytes()
}

fn ustar(name: &str, size: u64, kind: u8) -> [u8; TAR_BLOCK as usize] {
    let mut h = [0u8; TAR_BLOCK as usize];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..108].copy_from_slice(b"0000644\0");
    h[108..116].copy_from_slice(b"0000000\0");
    h[116..124].copy_from_slice(b"0000000\0");
    h[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    h[136..148].copy_from_slice(b"00000000000\0");
    h[156] = kind;
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[148..156].fill(b' ');
    let sum: u64 = h.iter().map(|&b| u64::from(b)).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}

#[cfg(test)]
#[path = "tar.test.rs"]
mod tests;

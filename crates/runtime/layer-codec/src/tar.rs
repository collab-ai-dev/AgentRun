//! The tar archive a disk layer object is: one member, the layer file. It is written and never
//! read: a disk chain document says where in its object each layer file lies.

use crate::error::{Result, bad_input};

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

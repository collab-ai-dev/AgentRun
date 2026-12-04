// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! Reads of the vsock configuration space, the 8-byte guest CID in
//! little-endian order. Any read that lies inside those 8 bytes is answered,
//! whatever its offset and width: macOS's driver reads the CID in widths
//! other than 4 and 8 bytes.

/// Answers a read of `data.len()` bytes at `offset`. False for a read that
/// does not lie inside the 8 bytes.
pub(super) fn read(cid: u64, offset: u64, data: &mut [u8]) -> bool {
    let config = cid.to_le_bytes();
    let Some(bytes) = usize::try_from(offset)
        .ok()
        .and_then(|start| Some(start..start.checked_add(data.len())?))
        .and_then(|range| config.get(range))
    else {
        return false;
    };
    data.copy_from_slice(bytes);
    true
}

#[cfg(test)]
mod tests {
    use super::read;

    const CID: u64 = 0x0807_0605_0403_0201;

    #[test]
    fn every_read_inside_the_config_is_answered() {
        for offset in 0..8u64 {
            for len in 1..=(8 - offset as usize) {
                let mut data = vec![0; len];
                assert!(read(CID, offset, &mut data), "{offset} {len}");
                let expected: Vec<u8> = (offset as u8 + 1..).take(len).collect();
                assert_eq!(data, expected, "{offset} {len}");
            }
        }
    }

    #[test]
    fn a_read_past_the_config_is_not_answered() {
        for (offset, len) in [(0, 9), (4, 5), (7, 2), (8, 1), (u64::MAX, 1)] {
            let mut data = vec![0xaa; len];
            assert!(!read(CID, offset, &mut data), "{offset} {len}");
            assert!(data.iter().all(|b| *b == 0xaa));
        }
    }
}

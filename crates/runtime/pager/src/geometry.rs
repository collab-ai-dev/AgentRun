//! The VMM's guest memory regions, as its handshake names them, and the translation between its
//! host addresses and the image's pages.

use std::ops::Range;

use agentrun_artifact_format::PAGE_SIZE;
use serde::Deserialize;

use crate::error::{PagerError, Result};

/// The most regions a handshake names.
pub const MAX_REGIONS: usize = 256;
/// The largest handshake message.
pub const MAX_HANDSHAKE_BYTES: usize = 64 << 10;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRegion {
    base_host_virt_addr: u64,
    size: u64,
    offset: u64,
    // Named in KiB, sent in bytes.
    page_size_kib: Option<u64>,
}

/// One region: `size` bytes at host address `host`, holding the image's bytes from `offset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuestRegion {
    pub host: u64,
    pub size: u64,
    pub offset: u64,
}

impl GuestRegion {
    fn host_end(&self) -> u64 {
        self.host + self.size
    }

    fn first_page(&self) -> u64 {
        self.offset / PAGE_SIZE
    }

    fn end_page(&self) -> u64 {
        (self.offset + self.size) / PAGE_SIZE
    }
}

/// The regions of a VMM, ordered by host address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regions {
    regions: Vec<GuestRegion>,
}

impl Regions {
    /// Parses and checks a handshake's body for an image of `image_bytes`: 1 to 256 regions; a
    /// `page_size_kib` present equals the page size (in bytes, despite its name); sizes above
    /// zero and whole pages; addresses and offsets page-aligned with no overflow; no overlap in
    /// host space or in image space; the sizes sum to exactly the image's bytes.
    pub fn parse(body: &[u8], image_bytes: u64) -> Result<Self> {
        let refuse = |reason: &str| PagerError::refused("a handshake", reason);
        if body.len() > MAX_HANDSHAKE_BYTES {
            return Err(refuse("a body above 64 KiB"));
        }
        let wire: Vec<WireRegion> =
            serde_json::from_slice(body).map_err(|e| refuse(&e.to_string()))?;
        if wire.is_empty() || wire.len() > MAX_REGIONS {
            return Err(refuse("not 1 to 256 regions"));
        }
        let mut regions = Vec::with_capacity(wire.len());
        let mut total = 0u64;
        for r in wire {
            if r.page_size_kib.is_some_and(|p| p != PAGE_SIZE) {
                return Err(refuse("a page size other than 4,096 bytes"));
            }
            if r.size == 0
                || !r.size.is_multiple_of(PAGE_SIZE)
                || !r.base_host_virt_addr.is_multiple_of(PAGE_SIZE)
                || !r.offset.is_multiple_of(PAGE_SIZE)
                || r.base_host_virt_addr.checked_add(r.size).is_none()
                || r.offset.checked_add(r.size).is_none()
            {
                return Err(refuse("a region empty, unaligned or overflowing"));
            }
            total = total
                .checked_add(r.size)
                .ok_or_else(|| refuse("sizes that overflow"))?;
            regions.push(GuestRegion {
                host: r.base_host_virt_addr,
                size: r.size,
                offset: r.offset,
            });
        }
        if total != image_bytes {
            return Err(refuse("sizes that do not sum to the image's bytes"));
        }
        let mut by_image = regions.clone();
        by_image.sort_by_key(|r| r.offset);
        if by_image
            .windows(2)
            .any(|w| w[0].offset + w[0].size > w[1].offset)
        {
            return Err(refuse("regions that overlap in the image"));
        }
        regions.sort_by_key(|r| r.host);
        if regions.windows(2).any(|w| w[0].host_end() > w[1].host) {
            return Err(refuse("regions that overlap in host space"));
        }
        Ok(Regions { regions })
    }

    /// The regions, by host address.
    pub fn regions(&self) -> &[GuestRegion] {
        &self.regions
    }

    fn region_at(&self, host: u64) -> Option<&GuestRegion> {
        let i = self.regions.partition_point(|r| r.host_end() <= host);
        self.regions.get(i).filter(|r| r.host <= host)
    }

    /// The image page under host address `host`.
    pub fn page_at(&self, host: u64) -> Option<u64> {
        let r = self.region_at(host)?;
        Some((r.offset + (host - r.host)) / PAGE_SIZE)
    }

    fn region_of_page(&self, page: u64) -> Option<&GuestRegion> {
        self.regions
            .iter()
            .find(|r| (r.first_page()..r.end_page()).contains(&page))
    }

    /// The host address of image page `page`.
    pub fn host_of(&self, page: u64) -> Option<u64> {
        let r = self.region_of_page(page)?;
        Some(r.host + (page * PAGE_SIZE - r.offset))
    }

    /// The image pages of the region that holds `page`.
    pub fn region_pages(&self, page: u64) -> Option<Range<u64>> {
        self.region_of_page(page)
            .map(|r| r.first_page()..r.end_page())
    }

    /// The image pages a host range `[start, end)` covers whole, region by region: a removal is
    /// rounded inward, since a page only part of which was discarded still holds data.
    pub fn whole_pages(&self, start: u64, end: u64) -> Vec<Range<u64>> {
        let mut out = Vec::new();
        for r in &self.regions {
            let lo = start.max(r.host);
            let hi = end.min(r.host_end());
            if lo >= hi {
                continue;
            }
            let first = (r.offset + (lo - r.host)).div_ceil(PAGE_SIZE);
            let last = (r.offset + (hi - r.host)) / PAGE_SIZE;
            if first < last {
                out.push(first..last);
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "geometry.test.rs"]
mod tests;

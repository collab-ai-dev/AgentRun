//! A fault's span: the pages one resolution, one fetch and one install cover.

use std::ops::Range;

use agentrun_artifact_format::PAGE_SIZE;

use crate::chain::{GenerationChain, PageSource};
use crate::geometry::Regions;
use crate::sets::PageSet;

/// The protection slot: a span never crosses a 128 MiB boundary of its region.
pub const SLOT_PAGES: u64 = (128 << 20) / PAGE_SIZE;
/// The span setting's default (`remote_memory.prefetch_pages`; 0 means 64).
pub const DEFAULT_SPAN_PAGES: u64 = 64;

/// The span setting, with 0 read as the default.
pub fn span_pages(setting: u32) -> u64 {
    if setting == 0 {
        DEFAULT_SPAN_PAGES
    } else {
        u64::from(setting)
    }
}

/// What a span installs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanSource {
    /// Pages the guest discarded: zeros.
    Removed,
    /// Pages the chain owns as zero.
    Zero,
    /// Data pages of one generation, from page `data_page` of its packed data.
    Data { generation: usize, data_page: u64 },
}

impl SpanSource {
    /// Whether the span installs zeros.
    pub fn is_zero(&self) -> bool {
        !matches!(self, SpanSource::Data { .. })
    }
}

/// A span: `pages` pages from `first`, with one source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub first: u64,
    pub pages: u64,
    pub source: SpanSource,
}

impl Span {
    /// The span's pages.
    pub fn range(&self) -> Range<u64> {
        self.first..self.first + self.pages
    }
}

/// The span of a fault on `page`: bounded by `span` pages, the pages left in its region and the
/// region's next 128 MiB slot boundary, cut before the first later page already served (the
/// kernel stops a copy at a present page). A removed page gives zeros over the run of removed
/// pages; otherwise the newest generation that owns the page decides, and the span stops at a
/// change between zero and data, at a removed page, or at a page another generation owns. Never
/// empty; `None` for a page outside every region.
pub fn plan_span(
    chain: &GenerationChain,
    removed: &PageSet,
    served: &PageSet,
    regions: &Regions,
    page: u64,
    span: u64,
) -> Option<Span> {
    let region = regions.region_pages(page)?;
    let slot_end = region.start + ((page - region.start) / SLOT_PAGES + 1) * SLOT_PAGES;
    let mut end = page
        .saturating_add(span.max(1))
        .min(region.end)
        .min(slot_end)
        .min(chain.pages());
    if let Some(at) = served.first_in(page + 1..end) {
        end = at;
    }
    if page >= end {
        return None;
    }
    if removed.contains(page) {
        return Some(Span {
            first: page,
            pages: removed.run_from(page, end - page).max(1),
            source: SpanSource::Removed,
        });
    }
    if let Some(at) = removed.first_in(page + 1..end) {
        end = at;
    }
    let (source, pages) = chain.run_from(page, end - page);
    let source = match source {
        // A whole chain's base owns every page; a page no generation owns reads as zero.
        PageSource::Unowned | PageSource::Zero { .. } => SpanSource::Zero,
        PageSource::Data {
            generation,
            data_page,
        } => SpanSource::Data {
            generation,
            data_page,
        },
    };
    Some(Span {
        first: page,
        pages,
        source,
    })
}

#[cfg(test)]
#[path = "span.test.rs"]
mod tests;

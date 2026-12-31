//! The generation chain: which generation owns each page of a memory image, whether the page
//! reads as zero, and where a data page lies in its generation's packed data.

use std::ops::Range;

use agentrun_artifact_format::{GenerationBitmap, MemoryChainDocument, PAGE_SIZE};

use crate::error::{PagerError, Result};

/// One generation's bitmaps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerationPages {
    /// The pages it owns.
    pub owned: GenerationBitmap,
    /// The owned pages that read as zero.
    pub zero: GenerationBitmap,
}

impl GenerationPages {
    /// Where owned, non-zero `page` lies in the generation's packed data: its rank among them.
    pub fn data_index(&self, page: u64) -> u64 {
        self.owned.rank(page) - self.zero.rank(page)
    }
}

/// What a page reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSource {
    /// No generation of the chain (or of its window) owns it.
    Unowned,
    /// Generation `generation` owns it as zero.
    Zero { generation: usize },
    /// Generation `generation` owns it as data, at page `data_page` of its packed data.
    Data { generation: usize, data_page: u64 },
}

/// The generations of a chain, base first, or a window of them (a part's).
#[derive(Clone, Debug)]
pub struct GenerationChain {
    pages: u64,
    generations: Vec<GenerationPages>,
    window: Range<usize>,
}

impl GenerationChain {
    /// The chain of `document` with each generation's decoded bitmaps, base first. The counts
    /// the document records must match the bitmaps.
    pub fn new(document: &MemoryChainDocument, bitmaps: Vec<GenerationPages>) -> Result<Self> {
        let pages = document.total_pages();
        if bitmaps.len() != document.generations.len() {
            return Err(PagerError::refused(
                "a generation chain",
                format!(
                    "{} bitmaps for {} generations",
                    bitmaps.len(),
                    document.generations.len()
                ),
            ));
        }
        for (i, (g, b)) in document.generations.iter().zip(&bitmaps).enumerate() {
            if b.owned.pages() != pages
                || b.zero.pages() != pages
                || b.owned.count_ones() != g.owned_pages
                || b.zero.count_ones() != g.zero_pages
            {
                return Err(PagerError::refused(
                    "a generation chain",
                    format!("generation {i}'s bitmaps disagree with the document"),
                ));
            }
        }
        GenerationChain::from_bitmaps(pages, bitmaps)
    }

    /// A chain of `pages` pages from bitmaps alone, base first. A page that reads as zero is one
    /// its generation owns: a data page's place is counted by both bitmaps, so one zero page
    /// outside the owned would give the guest another page's bytes, and every checksum would pass.
    pub fn from_bitmaps(pages: u64, generations: Vec<GenerationPages>) -> Result<Self> {
        if generations.is_empty()
            || generations
                .iter()
                .any(|g| g.owned.pages() != pages || g.zero.pages() != pages)
        {
            return Err(PagerError::refused(
                "a generation chain",
                "no generation, or bitmaps of another image",
            ));
        }
        if let Some(i) = generations.iter().position(|g| !g.owned.contains(&g.zero)) {
            return Err(PagerError::refused(
                "a generation chain",
                format!("generation {i} has a zero page that it does not own"),
            ));
        }
        let window = 0..generations.len();
        Ok(GenerationChain {
            pages,
            generations,
            window,
        })
    }

    /// The same chain, seen through generations `first..=last` alone (a part).
    pub fn window(&self, first: usize, last: usize) -> Result<Self> {
        if first > last || last >= self.generations.len() {
            return Err(PagerError::refused(
                "a part",
                format!(
                    "generations {first} to {last} of {}",
                    self.generations.len()
                ),
            ));
        }
        Ok(GenerationChain {
            window: first..last + 1,
            ..self.clone()
        })
    }

    /// The image's pages.
    pub fn pages(&self) -> u64 {
        self.pages
    }

    /// The image's bytes.
    pub fn bytes(&self) -> u64 {
        self.pages * PAGE_SIZE
    }

    /// The generations the chain sees, as indexes into the whole chain.
    pub fn generations(&self) -> Range<usize> {
        self.window.clone()
    }

    /// Generation `generation`'s bitmaps.
    pub fn generation(&self, generation: usize) -> Option<&GenerationPages> {
        self.generations.get(generation)
    }

    /// The newest generation of the window that owns `page`.
    pub fn owner(&self, page: u64) -> Option<usize> {
        self.window
            .clone()
            .rev()
            .find(|&g| self.generations.get(g).is_some_and(|b| b.owned.get(page)))
    }

    /// What `page` reads.
    pub fn resolve(&self, page: u64) -> PageSource {
        let Some(generation) = self.owner(page) else {
            return PageSource::Unowned;
        };
        let Some(pages) = self.generations.get(generation) else {
            return PageSource::Unowned;
        };
        if pages.zero.get(page) {
            PageSource::Zero { generation }
        } else {
            PageSource::Data {
                generation,
                data_page: pages.data_index(page),
            }
        }
    }

    /// The pages from `first`, at most `limit` of them, that read alike: one generation owns
    /// them all, all as zero or all as data (whose packed pages then follow one another). At
    /// least `first` itself.
    pub fn run_from(&self, first: u64, limit: u64) -> (PageSource, u64) {
        let source = self.resolve(first);
        let end = first.saturating_add(limit.max(1)).min(self.pages);
        let mut page = first + 1;
        while page < end {
            let same = match (source, self.resolve(page)) {
                (PageSource::Unowned, PageSource::Unowned) => true,
                (PageSource::Zero { generation: a }, PageSource::Zero { generation: b }) => a == b,
                (
                    PageSource::Data {
                        generation: a,
                        data_page: d,
                    },
                    PageSource::Data {
                        generation: b,
                        data_page: e,
                    },
                ) => a == b && e == d + (page - first),
                _ => false,
            };
            if !same {
                break;
            }
            page += 1;
        }
        (source, (page - first).max(1))
    }

    /// The pages the window owns that hold data in its newest generation, as runs in page order
    /// (the newest generation's own data runs).
    pub fn newest_data_runs(&self) -> Vec<Range<u64>> {
        let newest = self.window.end - 1;
        let mut runs: Vec<Range<u64>> = Vec::new();
        let Some(pages) = self.generations.get(newest) else {
            return runs;
        };
        for page in pages.owned.iter_ones() {
            if pages.zero.get(page) {
                continue;
            }
            match runs.last_mut() {
                Some(run) if run.end == page => run.end += 1,
                _ => runs.push(page..page + 1),
            }
        }
        runs
    }
}

#[cfg(test)]
#[path = "chain.test.rs"]
pub(crate) mod tests;

//! The newest generations of a memory chain the store holds whole, read as one: what a generation
//! added to a chain at its deepest takes in, so that the chain has room again.
//!
//! The bytes read here are stored again under another name, so each object is checked against its
//! own name before a page of it is read: damage must not pass into a new object that verifies.

use std::fs::File;
use std::os::unix::fs::FileExt as _;

use agentrun_artifact_format::{
    ChainObject, FRAME_BYTES, GenerationBitmap, GenerationData, MemoryChainDocument, PAGE_SIZE,
};
use agentrun_layer_codec::{ReadScratch, ZFile};
use snafu::{ResultExt, ensure};

use crate::disk::hash_file;
use crate::error::{FormatSnafu, GoneSnafu, IoSnafu, LayerSnafu, Result, VerifySnafu};
use crate::stop::Stop;
use crate::store::{FileSource, PublicationStore};

/// How many of its newest generations a chain at its deepest folds into the one added: half of
/// what a chain may hold, so it folds once in as many generations. The oldest stay as they are:
/// they hold a template's pages, which other chains name too.
pub(crate) const FOLDED: usize = 32;

/// Generations read as one, the newest first.
pub(crate) struct Tail {
    generations: Vec<Held>,
}

/// One generation the store holds.
struct Held {
    owned: GenerationBitmap,
    zero: GenerationBitmap,
    data: Data,
    /// The decoded bytes of the block read last: pages are read in order, so each block is read
    /// and decoded once.
    block: Vec<u8>,
    at: Option<u64>,
}

/// A generation's pages that are not zero, packed in page order.
enum Data {
    Empty,
    Raw {
        file: File,
        len: u64,
    },
    Frames {
        zfile: ZFile,
        source: FileSource,
        scratch: ReadScratch,
    },
}

impl Tail {
    /// The generations of `document` from its `first`th on, each object checked.
    pub(crate) fn open(
        store: &PublicationStore,
        document: &MemoryChainDocument,
        first: usize,
        stop: &Stop,
    ) -> Result<Self> {
        let pages = document.total_pages();
        let mut generations = Vec::new();
        for generation in document.generations.iter().skip(first).rev() {
            stop.check()?;
            let bitmap = |object: &ChainObject| -> Result<GenerationBitmap> {
                let path = checked(store, object)?;
                let bytes = std::fs::read(&path).context(IoSnafu { op: "read", path })?;
                GenerationBitmap::decode(&bytes, pages).context(FormatSnafu {
                    what: "a generation bitmap",
                })
            };
            let packed = generation.data_pages().saturating_mul(PAGE_SIZE);
            let data = match &generation.data {
                GenerationData::Empty => Data::Empty,
                GenerationData::Raw { object } => {
                    let path = checked(store, object)?;
                    let file = File::open(&path).context(IoSnafu { op: "open", path })?;
                    Data::Raw {
                        file,
                        len: object.size,
                    }
                }
                GenerationData::Zfile { object, .. } => {
                    let source = FileSource::open(&checked(store, object)?)?;
                    let zfile = ZFile::open(&source).context(LayerSnafu {
                        what: "a generation's frames",
                    })?;
                    Data::Frames {
                        zfile,
                        source,
                        scratch: ReadScratch::new(),
                    }
                }
            };
            let held = Held {
                owned: bitmap(&generation.owned)?,
                zero: bitmap(&generation.zero)?,
                data,
                block: Vec::new(),
                at: None,
            };
            let named = held.owned.count_ones().checked_sub(held.zero.count_ones());
            ensure!(
                held.data.len() == packed
                    && named == Some(generation.data_pages())
                    && held.owned.contains(&held.zero),
                VerifySnafu {
                    what: "the pages of a generation to fold",
                }
            );
            generations.push(held);
        }
        Ok(Tail { generations })
    }

    /// Calls `mark` with every page some generation owns, a page more than once where more own it.
    pub(crate) fn owned(&self, mut mark: impl FnMut(u64)) {
        for held in &self.generations {
            held.owned.iter_ones().for_each(&mut mark);
        }
    }

    /// Reads `page` into `out` from the newest generation that owns it; zero where none does.
    pub(crate) fn read(&mut self, page: u64, out: &mut [u8]) -> Result<()> {
        match self
            .generations
            .iter_mut()
            .find(|held| held.owned.get(page))
        {
            Some(held) if !held.zero.get(page) => held.read(page, out),
            _ => {
                out.fill(0);
                Ok(())
            }
        }
    }
}

impl Held {
    /// Reads `page`, which the generation holds data of.
    fn read(&mut self, page: u64, out: &mut [u8]) -> Result<()> {
        let position = self.owned.rank(page).saturating_sub(self.zero.rank(page)) * PAGE_SIZE;
        let (number, within) = (position / FRAME_BYTES, position % FRAME_BYTES);
        if self.at != Some(number) {
            self.at = None;
            let from = number * FRAME_BYTES;
            let len = self.data.len().saturating_sub(from).min(FRAME_BYTES);
            self.block.resize(usize::try_from(len).unwrap_or(0), 0);
            self.data.read(from, &mut self.block)?;
            self.at = Some(number);
        }
        let from = usize::try_from(within).unwrap_or(usize::MAX);
        match self.block.get(from..from.saturating_add(out.len())) {
            Some(bytes) => {
                out.copy_from_slice(bytes);
                Ok(())
            }
            None => VerifySnafu {
                what: "a page past the end of a generation to fold",
            }
            .fail(),
        }
    }
}

impl Data {
    /// The bytes of its packed pages.
    fn len(&self) -> u64 {
        match self {
            Data::Empty => 0,
            Data::Raw { len, .. } => *len,
            Data::Frames { zfile, .. } => zfile.original_size(),
        }
    }

    fn read(&mut self, from: u64, out: &mut [u8]) -> Result<()> {
        match self {
            Data::Empty => Ok(()),
            Data::Raw { file, .. } => file.read_exact_at(out, from).context(IoSnafu {
                op: "read",
                path: "a generation to fold",
            }),
            Data::Frames {
                zfile,
                source,
                scratch,
            } => zfile
                .read_at(source, from, out, scratch)
                .context(LayerSnafu {
                    what: "a generation to fold",
                }),
        }
    }
}

/// The path of `object` in the store, once its bytes are those its name says. An assigned name
/// says nothing of the bytes; the CRCs within them stand.
fn checked(store: &PublicationStore, object: &ChainObject) -> Result<std::path::PathBuf> {
    ensure!(
        store.holds(&object.name, object.size),
        GoneSnafu {
            what: format!("{} of a generation to fold", object.name),
        }
    );
    let path = store.object_path(&object.name);
    if let Some(named) = object.name.content() {
        ensure!(
            hash_file(&path)? == named,
            VerifySnafu {
                what: format!("{} of a generation to fold", object.name),
            }
        );
    }
    Ok(path)
}

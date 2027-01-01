//! A disk against a model of its bytes, whatever it goes through: a guest writes data and zeros,
//! its local deltas are folded, its chain is published over what it last started from, folded
//! again at its ceiling, compacted, and laid out as the base of the next guest. Every document
//! that was ever published still reads as the disk was then.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/testkit.test.rs"]
mod testkit;

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_artifact_format::Frozen;
use agentrun_chains::fold::fold_window;
use agentrun_chains::{DiskChain, FoldWindow};
use agentrun_cow::delta::ParentKind;
use agentrun_identity::TenantId;
use agentrun_publication::disk::{DiskEncoder, LocalBase};
use agentrun_publication::store::PublicationStore;
use agentrun_publication::{Compression, Stop};
use testkit::{DISK, PAGE, TENANT, ext4_image, from_store, read_disk, sealed_delta};

const BLOCKS: u64 = DISK / PAGE;

/// The disks of a run: each has its own order of steps.
const SEEDS: u64 = 24;

/// The steps of a disk.
const STEPS: usize = 40;

/// A generator of numbers that a seed decides.
struct Numbers(u64);

impl Numbers {
    /// A number below `bound`.
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % bound
    }
}

/// A disk: the guest's chain over the document that it started from, and what it holds.
struct Disk<'a> {
    root: &'a Path,
    store: &'a PublicationStore,
    /// What the guest sees.
    now: Vec<u8>,
    /// The document that the guest started from.
    from: Frozen<DiskChainDocument>,
    /// The directory of the guest's deltas.
    dir: PathBuf,
    /// The guest's sealed deltas, newest first.
    deltas: Vec<PathBuf>,
    /// The names given so far.
    named: usize,
    /// Every document published, with what the disk held then.
    published: Vec<(Frozen<DiskChainDocument>, Vec<u8>)>,
}

impl Disk<'_> {
    fn name(&mut self, what: &str) -> String {
        self.named += 1;
        format!("{what}{}", self.named)
    }

    /// The guest writes a few runs, and a capture seals what it wrote.
    fn write(&mut self, numbers: &mut Numbers) {
        let mut blocks = std::collections::BTreeMap::new();
        for _ in 0..=numbers.below(4) {
            let first = 1 + numbers.below(BLOCKS - 1);
            let byte = (numbers.below(3) > 0).then(|| 1 + numbers.below(255) as u8);
            for block in first..(first + 1 + numbers.below(24)).min(BLOCKS) {
                blocks.insert(block, byte);
            }
        }
        for (block, byte) in &blocks {
            let at = (block * PAGE) as usize;
            self.now[at..at + PAGE as usize].fill(byte.unwrap_or(0));
        }
        let blocks: Vec<_> = blocks.into_iter().collect();
        let name = format!("{}.cow", self.name("d"));
        let (kind, parent) = match self.deltas.first() {
            Some(newest) => (ParentKind::SealedDelta, newest.file_name().unwrap()),
            None => (ParentKind::RawFile, "base.img".as_ref()),
        };
        let parent = parent.to_str().unwrap();
        let delta = sealed_delta(&self.dir, &name, kind, parent, DISK, &blocks);
        self.deltas.insert(0, delta);
    }

    fn head(&self) -> Option<DiskChain> {
        let head = self.deltas.first()?.file_name()?.to_str()?;
        Some(DiskChain::from_head(&self.dir, head).unwrap())
    }

    /// A capture folds a run of the guest's deltas.
    fn fold(&mut self, numbers: &mut Numbers) {
        let Some(chain) = self.head().filter(|chain| chain.sealed().len() > 1) else {
            return;
        };
        let last = chain.sealed().len() - 1;
        let newest = numbers.below(last as u64) as usize;
        let oldest = newest + 1 + numbers.below((last - newest) as u64) as usize;
        let window = FoldWindow { newest, oldest };
        fold_window(self.root, &self.dir, &chain, window, &|| false).unwrap();
        let folded = self.head().unwrap();
        let names = folded.sealed().iter();
        self.deltas = names.map(|delta| self.dir.join(&delta.name)).collect();
    }

    fn encoder<'b>(&'b self, numbers: &mut Numbers, stop: &'b Stop) -> DiskEncoder<'b> {
        DiskEncoder {
            store: self.store,
            compression: match numbers.below(2) {
                0 => Compression::Lz4,
                _ => Compression::None,
            },
            tenant: TenantId::parse(TENANT).unwrap(),
            producer: "agentrun-test 1",
            stop,
            reserve: numbers.below(2) as usize,
        }
    }

    fn keep(&mut self, document: Frozen<DiskChainDocument>, held: Vec<u8>) {
        assert!(document.lowers.len() <= usize::from(document.max_layer_depth));
        assert!(read_disk(document.document(), &from_store(self.store)) == held);
        self.published.push((document, held));
    }

    /// The guest's chain is published over what it started from.
    fn publish(&mut self, numbers: &mut Numbers) {
        if self.deltas.is_empty() {
            return;
        }
        let stop = Stop::new();
        let base = match numbers.below(2) {
            0 => LocalBase::Chain(&self.from),
            _ => LocalBase::Held(&self.from),
        };
        let encoder = self.encoder(numbers, &stop);
        let disk = encoder
            .local_named(base, &self.deltas, numbers.below(2) == 0)
            .unwrap();
        // The closure and what it references are the document's layers, each once.
        let mut stored: Vec<_> = disk.layers.iter().chain(&disk.referenced).collect();
        stored.sort_by_key(|object| object.name.to_string());
        let mut named: Vec<_> = disk.document.lowers.iter().map(|l| l.name).collect();
        named.sort_by_key(ToString::to_string);
        assert_eq!(stored.iter().map(|o| o.name).collect::<Vec<_>>(), named);
        self.keep(disk.document, self.now.clone());
    }

    /// A window of the last published chain is merged.
    fn compact(&mut self, numbers: &mut Numbers) {
        let Some((document, held)) = self.published.last().cloned() else {
            return;
        };
        let lowers = document.lowers.len();
        if lowers < 2 {
            return;
        }
        let first = numbers.below(lowers as u64 - 1) as usize;
        let end = first + 2 + numbers.below((lowers - first - 1) as u64) as usize;
        let stop = Stop::new();
        let encoder = self.encoder(numbers, &stop);
        let compacted = encoder.compact(&document, first..end).unwrap().document;
        assert_eq!(compacted.lowers.len(), lowers - (end - first) + 1);
        self.keep(compacted, held);
    }

    /// Another guest starts from the last published document, on a node that holds nothing else.
    fn start_again(&mut self) {
        let Some((document, held)) = self.published.last().cloned() else {
            return;
        };
        self.dir = self.root.join(self.name("run"));
        fs::create_dir(&self.dir).unwrap();
        fs::write(self.dir.join("base.img"), &held).unwrap();
        self.deltas.clear();
        self.from = document;
        self.now = held;
    }
}

#[test]
fn a_disk_reads_as_its_model_through_every_encode_fold_and_start() {
    let mut deepest = 0;
    let mut published = 0;
    for seed in 1..=SEEDS {
        let mut numbers = Numbers(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let root = tempfile::tempdir().unwrap();
        let store = PublicationStore::open(&root.path().join("published")).unwrap();
        let dir = root.path().join("run");
        fs::create_dir(&dir).unwrap();
        let image = dir.join("base.img");
        let blocks: Vec<_> = (0..1 + numbers.below(40))
            .map(|_| (1 + numbers.below(BLOCKS - 1), 1 + numbers.below(255) as u8))
            .collect();
        ext4_image(&image, DISK, &blocks);
        let stop = Stop::new();
        let encoder = DiskEncoder {
            store: &store,
            compression: Compression::Lz4,
            tenant: TenantId::parse(TENANT).unwrap(),
            producer: "agentrun-test 1",
            stop: &stop,
            reserve: 0,
        };
        // A ceiling that this many steps reach.
        let template = encoder.flat(&image, None).unwrap().document;
        let mut shallow = template.document().clone();
        shallow.max_layer_depth = 3 + numbers.below(6) as u16;
        let mut disk = Disk {
            root: root.path(),
            store: &store,
            now: fs::read(&image).unwrap(),
            from: shallow.freeze().unwrap(),
            dir,
            deltas: Vec::new(),
            named: 0,
            published: Vec::new(),
        };
        for _ in 0..STEPS {
            match numbers.below(10) {
                0..=4 => disk.write(&mut numbers),
                5 => disk.fold(&mut numbers),
                6 | 7 => disk.publish(&mut numbers),
                8 => disk.compact(&mut numbers),
                _ => disk.start_again(),
            }
        }
        for (document, held) in &disk.published {
            let read = read_disk(document.document(), &from_store(&store));
            assert!(read == *held, "seed {seed}");
            deepest = deepest.max(document.lowers.len());
            published += 1;
        }
    }
    assert!(published > 5 * SEEDS as usize, "{published} documents");
    assert!(deepest >= 6, "no chain went near its ceiling: {deepest}");
}

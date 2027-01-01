//! A VM's writable disk alone: laid out over a base file, opened as its VMM opens it, sealed and
//! encoded as a published layer, and decoded from that layer into a flat file.
//!
//! - `layout`: the directory of a VM and the first writer of its disk.
//! - `index`: the index of a chain of sealed deltas, made once more as each of 16 joins it.
//! - `open-1`, `open-8`, `open-16`: an engine on a writer over so many sealed deltas.
//! - `encode`: a sealed delta into a layer of the publication store.
//! - `decode`: that layer into the pages of a flat file, each window by one thread; compared with
//!   what the disk read.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_bench::levels::error::{Result, UsageSnafu};
use agentrun_chains::cut::Drive;
use agentrun_chains::{BaseSource, DiskChain, VmDir, WriterOptions};
use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_identity::TenantId;
use agentrun_layer_codec::{ChainReader, OpenLayer, ReadScratch};
use agentrun_publication::store::PublicationStore;
use agentrun_publication::{Compression, Stop};
use agentrun_remote_reads::SplitMix64;
use snafu::ensure;

use crate::cell::{Cell, Named, fail, together};

#[derive(Clone, Debug, clap::Args)]
pub struct Args {
    /// A directory of the filesystem that a node's deltas lie on; a temporary one without it.
    #[arg(long)]
    dir: Option<PathBuf>,
    /// The disk, in MiB.
    #[arg(long, default_value_t = 256)]
    disk_mib: u64,
    /// The data of each delta, in MiB, in pieces of 64 KiB all over the disk.
    #[arg(long, default_value_t = 16)]
    delta_mib: u64,
    /// The times of each step.
    #[arg(long, default_value_t = 64)]
    times: usize,
    /// The threads of the steps that several do at once.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 4])]
    threads: Vec<usize>,
}

/// The drive that a VM's root disk is.
const ROOT: u32 = 1;
const PIECE: u64 = 64 << 10;
/// The bytes that one thread decodes at once.
const WINDOW: u64 = 1 << 20;

struct Disk {
    drive: Drive,
    size: u64,
}

impl Disk {
    /// A VM's directory at `at`, with the first writer of its disk over `base`.
    fn lay_out(at: &Path, base: &Path, size: u64) -> Result<Disk> {
        std::fs::create_dir(at).named("the VM's directory")?;
        let vm = VmDir::at(at);
        let drive = Drive::new(vm.clone(), ROOT, &vm.file(&format!("d{ROOT}")));
        drive
            .create(BaseSource::File(base), size, WriterOptions::default())
            .named("a writer")?;
        Ok(Disk { drive, size })
    }

    fn open(&self) -> Result<CowEngine> {
        CowEngine::open(self.drive.link(), EngineOptions::default()).named("an engine")
    }

    /// Writes `bytes` bytes in pieces at random places.
    fn write(&self, bytes: u64, rng: &mut SplitMix64) -> Result<()> {
        let mut engine = self.open()?;
        let mut piece = vec![0u8; PIECE as usize];
        for _ in 0..bytes / PIECE {
            for word in piece.chunks_exact_mut(8) {
                word.copy_from_slice(&rng.next_u64().to_le_bytes());
            }
            let at = rng.below(self.size / PIECE) * PIECE;
            engine.write(at, &piece).named("a write")?;
        }
        Ok(())
    }

    /// Seals the writer and lays a new one over it. Answers the sealed delta.
    fn seal(&self, number: usize) -> Result<PathBuf> {
        let writer = self.drive.seal_unheld().named("a seal")?;
        let sealed = sealed_name(number);
        let path = self.drive.vm().file(&sealed);
        std::fs::rename(self.drive.vm().file(&writer), &path).named("a sealed name")?;
        self.drive
            .create_over(
                agentrun_cow::delta::ParentKind::SealedDelta,
                &sealed,
                self.size,
                WriterOptions::default(),
            )
            .named("a writer over a delta")?;
        Ok(path)
    }

    /// Indexes the chain that the sealed delta `number` heads: an engine opens no other.
    fn index(&self, number: usize) -> Result<()> {
        let chain = DiskChain::from_head(self.drive.vm().path(), &sealed_name(number))
            .named("a chain of deltas")?;
        let made = agentrun_chains::index::ensure_index(&chain).named("the chain's index")?;
        match made {
            true => Ok(()),
            false => fail("the chain's index", "it was there before"),
        }
    }
}

fn sealed_name(number: usize) -> String {
    format!("sealed-{number}.cow")
}

pub fn run(args: &Args) -> Result<Vec<Cell>> {
    let size = args.disk_mib << 20;
    ensure!(
        args.disk_mib > 0 && args.delta_mib > 0 && args.delta_mib <= args.disk_mib,
        UsageSnafu {
            message: "--delta-mib is at least 1 and at most --disk-mib"
        }
    );
    let scratch = match &args.dir {
        Some(dir) => tempfile::tempdir_in(dir),
        None => tempfile::tempdir(),
    }
    .named("a directory for the disks")?;
    let base = scratch.path().join("base.img");
    std::fs::File::create(&base)
        .and_then(|file| file.set_len(size))
        .named("the base")?;
    let mut rng = SplitMix64::new(7);
    let mut cells = Vec::new();

    for &threads in &args.threads {
        let at = |number: usize| scratch.path().join(format!("vm-{threads}-{number}"));
        let (each, all) = together(threads, args.times, |number| {
            Disk::lay_out(&at(number), &base, size).map(drop)
        })?;
        cells.push(Cell::of("layout", threads, &each, all));
        for number in 0..args.times {
            std::fs::remove_dir_all(at(number)).named("a VM's directory")?;
        }
    }

    // One disk under 16 deltas; what each layer holds is a file of its own.
    let disk = Disk::lay_out(&scratch.path().join("deep"), &base, size)?;
    let (mut sealed, mut indexed) = (Vec::new(), Vec::new());
    for depth in 1..=16usize {
        disk.write(args.delta_mib << 20, &mut rng)?;
        sealed.push(disk.seal(depth)?);
        let begun = Instant::now();
        disk.index(depth)?;
        indexed.push(begun.elapsed());
        if [1, 8, 16].contains(&depth) {
            let (each, all) = together(1, args.times, |_| disk.open().map(drop))?;
            cells.push(Cell::of(format!("open-{depth}"), 1, &each, all));
        }
    }

    cells.push(Cell::of("index", 1, &indexed, indexed.iter().sum()));

    let tenant = TenantId::parse("t0a1b2c3").named("a tenant")?;
    let store = |name: &str| PublicationStore::open(&scratch.path().join(name)).named("a store");
    let mut layers = Vec::new();
    for &threads in &args.threads {
        // Each store encodes every delta anew: one that holds a layer names it again.
        let store = store(&format!("store-{threads}"))?;
        let encoded = parking_lot::Mutex::new(vec![None; sealed.len()]);
        let (each, all) = together(threads, sealed.len(), |number| {
            let layer = agentrun_publication::disk::delta_layer(
                &store,
                &sealed[number],
                Compression::Zstd(1),
                tenant,
                &Stop::new(),
            )
            .named("a layer")?;
            encoded.lock()[number] = Some((store.object_path(&layer.name), layer.payload));
            Ok(())
        })?;
        cells.push(Cell::of("encode", threads, &each, all).moving(args.delta_mib << 20));
        layers = encoded.into_inner();
    }

    let layers: Vec<_> = layers.into_iter().flatten().collect();
    ensure!(
        layers.len() == sealed.len(),
        UsageSnafu {
            message: "--threads names no number"
        }
    );
    let wanted = whole(&disk)?;
    for &threads in &args.threads {
        let mut opened = Vec::new();
        for (path, payload) in &layers {
            let bytes = std::fs::read(path).named("a layer's file")?;
            let layer = OpenLayer::open_payload(bytes, (*payload).into());
            opened.push(layer.named("a layer")?);
        }
        let reader = ChainReader::from_layers(size, opened).named("the chain")?;
        let flat = scratch.path().join(format!("flat-{threads}"));
        let file = std::fs::File::create(&flat).named("the flat file")?;
        file.set_len(size).named("the flat file")?;
        let (each, all) = together(threads, size.div_ceil(WINDOW) as usize, |number| {
            use std::os::unix::fs::FileExt as _;
            let from = number as u64 * WINDOW;
            let mut window = vec![0u8; WINDOW.min(size - from) as usize];
            reader
                .read(from, &mut window, &mut ReadScratch::new())
                .named("a decode")?;
            file.write_all_at(&window, from).named("the flat file")
        })?;
        cells.push(Cell::of("decode", threads, &each, all).moving(WINDOW));
        if std::fs::read(&flat).named("the flat file")? != wanted {
            return fail("the decode", "the flat file is not what the disk reads");
        }
        std::fs::remove_file(&flat).named("the flat file")?;
    }
    Ok(cells)
}

/// What the disk reads, from its start to its end.
fn whole(disk: &Disk) -> Result<Vec<u8>> {
    let begun = Instant::now();
    let mut engine = disk.open()?;
    let mut bytes = vec![0u8; disk.size as usize];
    for (number, window) in bytes.chunks_mut(WINDOW as usize).enumerate() {
        engine
            .read(number as u64 * WINDOW, window)
            .named("a read of the disk")?;
    }
    let took: Duration = begun.elapsed();
    eprintln!("the disk reads {} MiB in {took:.2?}", disk.size >> 20);
    Ok(bytes)
}

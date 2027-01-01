use std::os::unix::fs::FileExt;

use agentrun_chains::ChainReader as FileChain;
use agentrun_chains::versions::IMPORTED_LEVEL;
use agentrun_identity::DiskVersionId;
use agentrun_publication::Stop;
use parking_lot::Mutex;

use super::*;
use crate::versions::store::{Policy, VersionStore};
use crate::versions::testing::{Bench, Far};
use crate::versions::{Disk, UploadState};

const BLOCKS: u64 = 64;

/// A disk of 64 blocks over a base that has data of its own, as a formatted image has, with two
/// durable versions: the second discards what the first wrote.
struct Bed {
    bench: Bench,
    store: Mutex<VersionStore>,
    far: Far,
    versions: Vec<DiskVersionId>,
}

fn bed() -> Bed {
    let mut bench = Bench::new(BLOCKS);
    let base = fs::File::options().write(true).open(&bench.base).unwrap();
    // Tables of a file system, at places that no other base has them at.
    for block in [0u64, 1, 17, 40] {
        base.write_all_at(&vec![0xee; BLOCK as usize], block * BLOCK)
            .unwrap();
    }
    let store = Mutex::new(bench.store(Policy::default()));
    let far = Far::default();
    let mut state = UploadState::default();
    let mut versions = Vec::new();
    for turn in 0..2u8 {
        if turn == 0 {
            bench.write(3, 6, 7);
            bench.write(20, 2, 8);
        } else {
            // Above data of the older layer, and above the base's own.
            bench.discard(4, 2);
            bench.discard(17, 1);
            bench.write(5, 1, 9);
        }
        let head = bench.cut();
        let mut take = bench.take(&head, 0);
        take.durable = true;
        versions.push(store.lock().take(&take).unwrap().id);
        let stop = Stop::new();
        for _ in 0..8 {
            let turned = far.with(&stop, |up| state.turn(&store, up));
            if turned.next_ms.is_none() {
                break;
            }
        }
    }
    assert_eq!(far.records.lock().len(), 2);
    Bed {
        bench,
        store,
        far,
        versions,
    }
}

impl Bed {
    fn bytes(&self, version: usize) -> Vec<u8> {
        self.bench
            .read_version(&self.store.lock(), self.versions[version])
    }

    /// The document of a version and a file for each of its layers, as a fetch leaves them.
    fn fetched(&self, version: usize, into: &Path) -> (DiskChainDocument, Vec<PathBuf>) {
        let recorded = self.far.records.lock()[&self.versions[version]].clone();
        let objects = self.far.objects.lock();
        let bytes = |name: &str| &objects[&format!("objects/{name}.{}", recorded.copies[name])];
        let document = DiskChainDocument::decode(bytes(&recorded.document.to_string())).unwrap();
        let document = (*document).clone();
        let layers = (document.lowers.iter().enumerate())
            .map(|(at, layer)| {
                let path = into.join(format!("layer-{at}"));
                fs::write(&path, bytes(&layer.name.to_string())).unwrap();
                path
            })
            .collect();
        (document, layers)
    }

    /// Writes `content` as an import and answers what it reads over holes, and the room asked.
    fn import(&self, name: &str, content: DiskContent<'_>) -> (Vec<u8>, u64) {
        let dir = self.bench.root.path().join(name);
        fs::create_dir(&dir).unwrap();
        let holes = dir.with_extension("holes");
        let file = fs::File::create(&holes).unwrap();
        file.set_len(BLOCKS * BLOCK).unwrap();
        let mut asked = Vec::new();
        let mut room = |bytes: u64| {
            asked.push(bytes);
            Ok(())
        };
        let options = WriterOptions {
            allocate_ahead: 0,
            ..WriterOptions::default()
        };
        write_disk(&dir, "import.d1.cow", &holes, content, options, &mut room).unwrap();
        let chain = DiskChain::from_head(&dir, "import.d1.cow").unwrap();
        assert_eq!(chain.sealed().len(), 1);
        assert_eq!(chain.sealed()[0].level(), IMPORTED_LEVEL);
        assert_eq!(chain.base().1, agentrun_chains::names::VERSIONED_BASE);
        let index = agentrun_chains::names::index_name("import.d1.cow");
        assert!(dir.join(index).exists());
        let reader = FileChain::open(&chain, &holes).unwrap();
        let mut bytes = vec![0u8; reader.size() as usize];
        reader.read(0, &mut bytes).unwrap();
        assert_eq!(asked.len(), 1);
        (bytes, asked[0])
    }
}

#[test]
fn an_import_reads_as_the_disk_did_and_nothing_of_a_base_shows() {
    let bed = bed();
    let staging = tempfile::tempdir().unwrap();
    for version in 0..2 {
        let expected = bed.bytes(version);
        let (document, layers) = bed.fetched(version, staging.path());
        assert_eq!(layers.len(), version + 1);
        let content = DiskContent::Layers {
            document: &document,
            layers: &layers,
        };
        let (bytes, room) = bed.import(&format!("fetched-{version}"), content);
        assert!(bytes == expected, "version {version} from its layers");
        assert!((8 * BLOCK..=BLOCKS * BLOCK).contains(&room), "{room}");

        // The same from the node's own files, whose base has data of its own.
        let (dir, head) = {
            let store = bed.store.lock();
            let record = store.version(bed.versions[version]).unwrap();
            let head = record.cuts[&Disk::Data].head.clone();
            (store.dir().path().to_path_buf(), head)
        };
        let content = DiskContent::Chain {
            dir: &dir,
            head: &head,
            base: &dir.join(Disk::Data.base_name()),
        };
        let (bytes, _) = bed.import(&format!("copied-{version}"), content);
        assert!(bytes == expected, "version {version} from its files");
    }
}

#[test]
fn a_node_with_no_room_for_a_file_begins_none() {
    let bed = bed();
    let staging = tempfile::tempdir().unwrap();
    let (document, layers) = bed.fetched(1, staging.path());
    let dir = bed.bench.root.path().join("full");
    fs::create_dir(&dir).unwrap();
    let mut refuse = |_: u64| Err(BoxError::new(EngineError::invalid("no room")));
    let content = DiskContent::Layers {
        document: &document,
        layers: &layers,
    };
    let holes = bed.bench.base.clone();
    let options = WriterOptions::default();
    let error = write_disk(&dir, "import.d1.cow", &holes, content, options, &mut refuse);
    assert!(error.unwrap_err().to_string().contains("no room"));
    assert!(!dir.join("import.d1.cow").exists());
}

#[test]
fn stretches_shared_among_threads_make_the_disk_that_they_describe() {
    const SIZE: u64 = 24 << 20;
    let root = tempfile::tempdir().unwrap();
    let holes = root.path().join("holes");
    let file = fs::File::create(&holes).unwrap();
    file.set_len(SIZE).unwrap();
    let dir = root.path().join("disk");
    fs::create_dir(&dir).unwrap();
    let base_name = agentrun_chains::names::VERSIONED_BASE;
    std::os::unix::fs::symlink(&holes, dir.join(base_name)).unwrap();

    // Data, zeros and nothing, in stretches that begin and end at any sector.
    let byte = |at: u64| (at / SECTOR % 251 + 1) as u8;
    let mut expected = vec![0u8; SIZE as usize];
    let mut stretches: Vec<Stretch<bool>> = Vec::new();
    let mut at = 0;
    for n in 1u64.. {
        let sectors = 1 + n * 89 % 701 + if n % 17 == 0 { 5_000 } else { 0 };
        let end = (at + sectors * SECTOR).min(SIZE);
        match n % 4 {
            0 => {}
            1 => stretches.push((at..end, true)),
            _ => {
                stretches.push((at..end, false));
                for at in at..end {
                    expected[at as usize] = byte(at);
                }
            }
        }
        at = end;
        if at == SIZE {
            break;
        }
    }
    let options = WriterOptions {
        allocate_ahead: 0,
        ..WriterOptions::default()
    };
    let name = "import.d1.cow";
    let writer = Writer::create_import(&dir, name, base_name, SIZE, options).unwrap();
    let mut engine = CowEngine::open(&writer.path, EngineOptions::default()).unwrap();
    let read = |at: u64, bytes: &mut [u8], _: &mut ReadScratch| {
        for (byte_of, at) in bytes.iter_mut().zip(at..) {
            *byte_of = byte(at);
        }
        Ok(())
    };
    copy_stretches(stretches.into_iter(), &mut engine, read).unwrap();
    // Nobody else is at the file any more, or the seal would be refused.
    engine.flush().unwrap();
    engine.seal().unwrap();
    drop(engine);
    let chain = DiskChain::from_head(&dir, name).unwrap();
    let reader = FileChain::open(&chain, &holes).unwrap();
    let mut bytes = vec![1u8; SIZE as usize];
    reader.read(0, &mut bytes).unwrap();
    assert!(bytes == expected);
}

#[test]
fn a_read_that_fails_ends_the_copy() {
    let root = tempfile::tempdir().unwrap();
    let holes = root.path().join("holes");
    let size = 16 * CHUNK;
    fs::File::create(&holes).unwrap().set_len(size).unwrap();
    let base_name = agentrun_chains::names::VERSIONED_BASE;
    std::os::unix::fs::symlink(&holes, root.path().join(base_name)).unwrap();
    let name = "import.d1.cow";
    let options = WriterOptions::default();
    let writer = Writer::create_import(root.path(), name, base_name, size, options).unwrap();
    let mut engine = CowEngine::open(&writer.path, EngineOptions::default()).unwrap();
    let all = std::iter::once((0..size, false));
    let failed = copy_stretches(all, &mut engine, |at, _, _| match at / CHUNK {
        3 => Err(EngineError::invalid("this layer is broken")),
        _ => Ok(()),
    });
    assert!(
        failed
            .unwrap_err()
            .to_string()
            .contains("this layer is broken")
    );
}

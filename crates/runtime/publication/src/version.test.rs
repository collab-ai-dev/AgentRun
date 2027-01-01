use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use agentrun_cow::delta::ParentKind;

use super::*;
use crate::testkit::{TENANT, ext4_image, read_disk, sealed_delta};

/// The blocks of the disk of these tests.
const BLOCKS: u64 = 1024;
const SIZE: u64 = BLOCKS * BLOCK;

/// A block's content: a byte that fills it, or zeros.
type Fill = Option<u8>;

/// A sealed file of a disk, as its header and its map say it.
#[derive(Clone, Debug)]
struct Sealed {
    owns: BTreeMap<u64, Fill>,
}

/// A disk whose versions are cut one after the other, its files kept as a store keeps them, and
/// an origin that has what its durable versions sent.
struct Bed {
    _root: tempfile::TempDir,
    dir: PathBuf,
    base: PathBuf,
    /// Every file of the store, by its name, with the name below it.
    files: BTreeMap<String, (Sealed, Option<String>)>,
    origin: BTreeMap<ObjectName, Vec<u8>>,
    turns: u32,
    /// The chain that the next upload goes over.
    uploaded: Option<Uploaded>,
}

#[derive(Clone)]
struct Uploaded {
    head: String,
    document: Frozen<DiskChainDocument>,
    layers: Vec<KnownLayer>,
}

/// What one turn sent.
struct Turn {
    encoded: EncodedVersion,
    plan_blocks: Vec<u64>,
}

impl Bed {
    fn new() -> Bed {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("scratch.img");
        ext4_image(
            &base,
            SIZE,
            &[(2, 0x02), (10, 0x10), (11, 0x11), (40, 0x40)],
        );
        let dir = root.path().join("files");
        fs::create_dir(&dir).unwrap();
        Bed {
            dir,
            base,
            files: BTreeMap::new(),
            origin: BTreeMap::new(),
            turns: 0,
            uploaded: None,
            _root: root,
        }
    }

    /// Writes the file of `name` in the store's directory, in place of one that has the name.
    fn lay(&self, name: &str) {
        let (sealed, parent) = &self.files[name];
        let _ = fs::remove_file(self.dir.join(name));
        let blocks: Vec<(u64, Fill)> = sealed.owns.iter().map(|(b, f)| (*b, *f)).collect();
        let (kind, parent) = match parent {
            Some(parent) => (ParentKind::SealedDelta, parent.as_str()),
            None => (ParentKind::RawFile, "drive-1.base"),
        };
        sealed_delta(&self.dir, name, kind, parent, SIZE, &blocks);
    }

    /// A cut over `below`: the guest wrote `writes` since.
    fn cut(&mut self, name: &str, below: Option<&str>, writes: &[(u64, Fill)]) {
        let sealed = Sealed {
            owns: writes.iter().copied().collect(),
        };
        self.files
            .insert(name.to_owned(), (sealed, below.map(str::to_owned)));
        self.lay(name);
    }

    /// The names of the chain that `head` heads, newest first.
    fn chain(&self, head: &str) -> Vec<String> {
        let mut names = vec![head.to_owned()];
        while let Some(below) = &self.files[names.last().unwrap()].1 {
            names.push(below.clone());
        }
        names
    }

    /// Folds the run of `count` files that `name` heads into one under that name.
    fn fold(&mut self, name: &str, count: usize) {
        let run: Vec<String> = self.chain(name).into_iter().take(count).collect();
        let below = self.files[run.last().unwrap()].1.clone();
        let mut owns = BTreeMap::new();
        for file in run.iter().rev() {
            owns.extend(self.files[file].0.owns.clone());
        }
        let sealed = Sealed { owns };
        self.files.insert(name.to_owned(), (sealed, below));
        self.lay(name);
    }

    /// The disk as the version of `head` reads it.
    fn bytes(&self, head: &str) -> Vec<u8> {
        let mut out = fs::read(&self.base).unwrap();
        for file in self.chain(head).iter().rev() {
            for (block, fill) in &self.files[file].0.owns {
                let at = (*block * BLOCK) as usize;
                out[at..at + BLOCK as usize].fill(fill.unwrap_or(0));
            }
        }
        out
    }

    fn plan(&self, head: &str, earlier: Option<&Uploaded>) -> Result<VersionPlan> {
        let disk = VersionDisk {
            dir: &self.dir,
            head,
            base: &self.base,
        };
        let over = earlier.map(|earlier| Earlier {
            document: &earlier.document,
            head: &earlier.head,
            layers: &earlier.layers,
        });
        VersionPlan::new(&disk, over.as_ref(), &Stop::new())
    }

    /// One upload of the version of `head` over the last one: what a node with nothing of this
    /// one reads at the origin is checked against the guest's disk.
    fn upload(&mut self, head: &str) -> Turn {
        let earlier = self.uploaded.clone();
        let plan = self.plan(head, earlier.as_ref()).unwrap();
        self.turns += 1;
        let staging = self._root.path().join(format!("turn-{}", self.turns));
        let store = PublicationStore::open(&staging).unwrap();
        let stop = Stop::new();
        let encoder = VersionEncoder {
            store: &store,
            compression: Compression::Lz4,
            tenant: TenantId::parse(TENANT).unwrap(),
            producer: "agentrun-test 1",
            stop: &stop,
        };
        let over = earlier.as_ref().map(|earlier| Earlier {
            document: &earlier.document,
            head: &earlier.head,
            layers: &earlier.layers,
        });
        let encoded = encoder.encode(&plan, over.as_ref()).unwrap();
        let mut layers: Vec<KnownLayer> = earlier
            .map(|earlier| earlier.layers[..encoded.kept].to_vec())
            .unwrap_or_default();
        let mut plan_blocks = Vec::new();
        if let Some(new) = &encoded.layer {
            let object = store.object_path(&new.layer.name);
            let bytes = fs::read(object).unwrap();
            assert_eq!(bytes.len() as u64, new.layer.encoded_size);
            assert!(bytes.len() as u64 <= plan.staged_bound());
            assert!(self.origin.insert(new.layer.name, bytes).is_none());
            layers.push(KnownLayer {
                level: new.level,
                blocks: Some(new.blocks.clone()),
            });
            plan_blocks = new.blocks.runs().iter().flat_map(|r| r.clone()).collect();
        }
        assert_eq!(layers.len(), encoded.document.lowers.len());
        assert_eq!(
            store
                .object_path(&encoded.document_object.name)
                .metadata()
                .unwrap()
                .len(),
            encoded.document_object.size
        );
        self.uploaded = Some(Uploaded {
            head: head.to_owned(),
            document: encoded.document.clone(),
            layers,
        });
        self.reads_as(&encoded.document, &self.bytes(head));
        Turn {
            encoded,
            plan_blocks,
        }
    }

    /// Whether a reader that has nothing of this node reads `document` as `bytes`.
    fn reads_as(&self, document: &Frozen<DiskChainDocument>, bytes: &[u8]) {
        let decoded = DiskChainDocument::decode(document.bytes()).unwrap();
        let read = read_disk(decoded.document(), &|name| self.origin[name].clone());
        assert!(read == bytes, "the chain at the origin reads another disk");
    }

    fn levels(&self) -> Vec<u8> {
        let uploaded = self.uploaded.as_ref().unwrap();
        uploaded.layers.iter().map(|layer| layer.level).collect()
    }
}

/// Only Linux: elsewhere a closed file of a small disk tells its holes as data.
#[cfg(target_os = "linux")]
#[test]
fn the_first_version_is_whole_and_the_next_one_is_what_changed() {
    let mut bed = Bed::new();
    bed.cut(
        "a",
        None,
        &[(10, Some(1)), (12, Some(2)), (40, None), (700, Some(0))],
    );
    let first = bed.upload("a");
    let layer = first.encoded.layer.as_ref().unwrap();
    assert_eq!((first.encoded.kept, layer.level), (0, WHOLE_LEVEL));
    // The base's superblock and data, and what the guest has over it: not the block that it
    // zeroed, and the block of zeros that it wrote counts as data until it is read.
    assert_eq!(first.plan_blocks, [0, 2, 10, 11, 12, 700]);
    let document = first.encoded.document.document().clone();
    assert_eq!(document.lowers.len(), 1);
    assert!(matches!(document.lowers[0].name, ObjectName::Assigned(_)));
    assert!(matches!(
        document.filesystem,
        FilesystemProfile::Ext4 {
            block_size: 4096,
            ..
        }
    ));
    let object = &bed.origin[&document.lowers[0].name];
    assert_eq!(document.subject, ObjectDigest::of_bytes(object));
    assert!(!document.bootstrap.is_empty());

    // A write, a write of zeros and a discard.
    bed.cut("b", Some("a"), &[(11, Some(9)), (12, Some(0)), (2, None)]);
    let second = bed.upload("b");
    assert_eq!(second.plan_blocks, [2, 11, 12]);
    assert_eq!(second.encoded.kept, 1);
    assert_eq!(bed.levels(), [WHOLE_LEVEL, 0]);
    let next = second.encoded.document.document();
    assert_eq!(
        next.lowers[0], document.lowers[0],
        "the first layer stays the very object"
    );
    assert_eq!(next.subject, document.subject);
    for layer in &next.lowers {
        assert!(
            next.bootstrap
                .iter()
                .any(|extent| extent.object == layer.name)
        );
    }
    // What the first version was still reads as it did.
    bed.reads_as(&first.encoded.document, &bed.bytes("a"));
}

#[test]
fn nothing_changed_is_the_same_document_and_no_layer() {
    let mut bed = Bed::new();
    bed.cut("a", None, &[(5, Some(5))]);
    let first = bed.upload("a");
    bed.cut("b", Some("a"), &[]);
    let same = bed.upload("b");
    assert!(same.encoded.layer.is_none());
    assert_eq!(same.encoded.kept, 1);
    assert_eq!(
        same.encoded.document.bytes(),
        first.encoded.document.bytes()
    );
    assert_eq!(same.encoded.document_object, first.encoded.document_object);
}

#[test]
fn a_fold_that_spans_the_durable_version_sends_one_changed_block() {
    let mut bed = Bed::new();
    let many: Vec<(u64, Fill)> = (100..400).map(|block| (block, Some(7))).collect();
    bed.cut("a", None, &many);
    bed.cut("b", Some("a"), &[(500, Some(1))]);
    bed.upload("b");
    bed.cut("c", Some("b"), &[(501, Some(2))]);
    bed.cut("d", Some("c"), &[(100, Some(7)), (502, Some(3))]);
    // The store kept the files of the version that was uploaded: "b" has its name still, and
    // the chain of the new version does not have it any more.
    bed.fold("d", 3);
    assert_eq!(bed.chain("d"), ["d", "a"]);
    assert_eq!(bed.chain("b"), ["b", "a"]);
    let turn = bed.upload("d");
    assert_eq!(
        turn.plan_blocks,
        [501, 502],
        "block 100 has the same bytes, block 500 too"
    );
}

#[test]
fn an_older_version_made_durable_after_a_newer_one_is_right_too() {
    let mut bed = Bed::new();
    bed.cut("a", None, &[(5, Some(5)), (6, Some(6))]);
    bed.cut("b", Some("a"), &[(5, None), (300, Some(3))]);
    bed.cut("c", Some("b"), &[(6, Some(1))]);
    bed.upload("a");
    bed.upload("c");
    let back = bed.upload("b");
    assert_eq!(back.plan_blocks, [6]);
    // Two versions with no file in common: what either owns is a candidate, and the bytes
    // decide, the base's too.
    bed.fold("c", 3);
    bed.fold("b", 2);
    let turn = bed.upload("c");
    assert_eq!(turn.plan_blocks, [6]);
}

#[test]
fn sixteen_layers_of_a_level_become_one() {
    let mut bed = Bed::new();
    bed.cut(
        "c0",
        None,
        &(0..512).map(|b| (b, Some(1))).collect::<Vec<_>>(),
    );
    bed.upload("c0");
    let mut depth = Vec::new();
    for i in 1..=32u64 {
        let name = format!("c{i}");
        bed.cut(
            &name,
            Some(&format!("c{}", i - 1)),
            &[(i, Some(i as u8 + 1)), (600 + i, None)],
        );
        // The node's own chain has its bound too: its folds change no layer at the origin.
        if bed.chain(&name).len() > 8 {
            bed.fold(&name, 8);
        }
        bed.upload(&name);
        depth.push(bed.levels().len());
    }
    assert_eq!(depth[14], 16, "a whole layer and fifteen small ones");
    assert_eq!(depth[15], 2, "and one more");
    assert_eq!(depth[31], 3);
    assert_eq!(bed.levels(), [WHOLE_LEVEL, 1, 1]);
}

#[test]
fn a_layer_whose_blocks_are_not_known_is_never_taken_in() {
    let mut bed = Bed::new();
    bed.cut(
        "c0",
        None,
        &(0..512).map(|b| (b, Some(1))).collect::<Vec<_>>(),
    );
    bed.upload("c0");
    for i in 1..=15u64 {
        bed.cut(
            &format!("c{i}"),
            Some(&format!("c{}", i - 1)),
            &[(i, Some(9))],
        );
        bed.upload(&format!("c{i}"));
    }
    bed.uploaded.as_mut().unwrap().layers[4].blocks = None;
    bed.cut("c16", Some("c15"), &[(16, Some(9))]);
    bed.upload("c16");
    assert_eq!(bed.levels().len(), 17);
}

/// Only Linux: elsewhere a closed file of a small disk tells its holes as data.
#[cfg(target_os = "linux")]
#[test]
fn a_chain_that_costs_twice_its_disk_begins_anew() {
    let mut bed = Bed::new();
    let all = |fill: u8| -> Vec<(u64, Fill)> { (0..256).map(|b| (b, Some(fill))).collect() };
    bed.cut("c0", None, &all(1));
    bed.upload("c0");
    let mut whole = 0;
    for i in 1..=6u8 {
        bed.cut(&format!("c{i}"), Some(&format!("c{}", i - 1)), &all(i + 1));
        let turn = bed.upload(&format!("c{i}"));
        whole += u32::from(turn.encoded.kept == 0);
        assert!(bed.levels().len() <= 2);
    }
    assert_eq!(whole, 3, "every second one is whole");
}

#[test]
fn a_disk_that_a_guest_emptied_or_formatted_still_has_a_version() {
    let mut bed = Bed::new();
    let zeros: Vec<(u64, Fill)> = (0..BLOCKS).map(|b| (b, None)).collect();
    bed.cut("a", None, &zeros);
    let turn = bed.upload("a");
    assert!(turn.plan_blocks.is_empty());
    assert_eq!(turn.encoded.document.document().lowers.len(), 1);
    bed.cut("b", Some("a"), &[(0, Some(0xEE)), (1, Some(0xEE))]);
    bed.upload("b");
}

#[test]
fn random_versions_read_whole_wherever_the_chain_begins_anew() {
    let mut bed = Bed::new();
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = |bound: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % bound
    };
    let mut below: Option<String> = None;
    let mut anew = 0;
    for i in 0..60 {
        let name = format!("r{i}");
        let count = 1 + random(40);
        let writes: Vec<(u64, Fill)> = (0..count)
            .map(|_| {
                let fill = match random(4) {
                    0 => None,
                    1 => Some(0),
                    _ => Some(random(255) as u8 + 1),
                };
                (random(BLOCKS / 4), fill)
            })
            .collect();
        bed.cut(&name, below.as_deref(), &writes);
        below = Some(name.clone());
        if random(3) == 0 {
            let most = bed.chain(&name).len().min(6);
            if most >= 2 {
                bed.fold(&name, 2 + random(most as u64 - 1) as usize);
            }
        }
        if random(2) == 0 {
            let turn = bed.upload(&name);
            anew += u32::from(turn.encoded.kept == 0);
        }
    }
    assert!(anew >= 1);
}

#[test]
fn what_an_encode_is_over_must_be_the_same_disk() {
    let mut bed = Bed::new();
    bed.cut("a", None, &[(5, Some(5))]);
    bed.upload("a");
    let mut other = bed.uploaded.clone().unwrap();
    other.layers.clear();
    let refused = bed.plan("a", Some(&other)).unwrap_err();
    assert_eq!(encode_failure(&refused), EncodeFailure::Invalid);
    // A file of the version that is not there.
    bed.cut("b", Some("a"), &[(6, Some(6))]);
    fs::remove_file(bed.dir.join("a")).unwrap();
    let gone = bed.plan("b", None).unwrap_err();
    assert_eq!(encode_failure(&gone), EncodeFailure::Gone);
}

#[test]
fn a_stopped_encode_leaves_nothing_behind() {
    let mut bed = Bed::new();
    bed.cut("a", None, &[(5, Some(5))]);
    let plan = bed.plan("a", None).unwrap();
    let store = PublicationStore::open(&bed._root.path().join("stopped")).unwrap();
    let stop = Stop::new();
    stop.stop();
    let encoder = VersionEncoder {
        store: &store,
        compression: Compression::Lz4,
        tenant: TenantId::parse(TENANT).unwrap(),
        producer: "agentrun-test 1",
        stop: &stop,
    };
    let stopped = encoder.encode(&plan, None).unwrap_err();
    assert_eq!(encode_failure(&stopped), EncodeFailure::Stopped);
    let left = fs::read_dir(store.objects())
        .unwrap()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .count();
    assert_eq!(left, 0);
}

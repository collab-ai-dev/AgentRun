#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::PathBuf;

use agentrun_artifact_format::{DiskChainDocument, DiskLayer, ObjectName};
use agentrun_chains::names::{image_name, writer_name};
use agentrun_cow::engine::{CowEngine, EngineOptions};
use agentrun_identity::{ObjectDigest, SandboxId};
use agentrun_layer_codec::{LayerEncoder, OpenLayer};
use agentrun_node_store::NodeState;

use super::{finish, import_round, sweep};
use crate::subsystems::ServedClosure;
use crate::testing::{FakeNode, sandbox};
use crate::{RemoteCheckpoint, RemoteDisk};

/// A handoff to a node that serves disks and holds the guest's template decoded.
struct Moved {
    node: FakeNode,
    /// The closure of the stop.
    remote: RemoteCheckpoint,
    disk: RemoteDisk,
    /// The disk's chain at the last round: the template and one layer.
    round: DiskChainDocument,
    /// The disk's chain at the stop: one layer more.
    stop: DiskChainDocument,
    /// What the disk shows at the stop.
    shown: Vec<u8>,
}

fn moved() -> Moved {
    moved_to(FakeNode::served())
}

fn moved_to(node: FakeNode) -> Moved {
    let (mut remote, mut disk, mut shown, drive) = node.publish_remote_chain(true);
    node.hold_template_of(&mut disk);
    remote.served = Some(ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    });
    assert_eq!(disk.drive, drive);
    let round = (DiskChainDocument::decode(&disk.document).unwrap()).into_parts();
    let round = round.0;
    // The stop's layer writes over the template, over the round's data and over its zeros, and
    // zeroes what the round wrote.
    let mut layer = LayerEncoder::new(Vec::new(), round.virtual_size).unwrap();
    layer.data(4_096, &[0x44; 4_096]).unwrap();
    layer.zero(8_192, 4_096).unwrap();
    layer.data(32 << 10, &[0x55; 4_096]).unwrap();
    shown[4_096..][..4_096].fill(0x44);
    shown[8_192..][..4_096].fill(0);
    shown[32 << 10..][..4_096].fill(0x55);
    let stop = with_layer(&node, &round, layer.finish().unwrap().0);
    disk.document = stop.clone().freeze().unwrap().bytes().to_vec();
    Moved {
        node,
        remote,
        disk,
        round,
        stop,
        shown,
    }
}

/// `chain` with the layer `bytes` above it, which the fake origin has.
fn with_layer(node: &FakeNode, chain: &DiskChainDocument, bytes: Vec<u8>) -> DiskChainDocument {
    let open = OpenLayer::open(bytes.clone()).unwrap();
    let name = ObjectName::Content(ObjectDigest::of_bytes(&bytes));
    let path = (node.settings.data_dir).join(format!("a-layer-{name}"));
    fs::write(&path, &bytes).unwrap();
    node.remote.objects.lock().insert(name.to_string(), path);
    let mut above = chain.clone();
    above.lowers.push(DiskLayer {
        name,
        encoded_size: bytes.len() as u64,
        payload: agentrun_artifact_format::Extent {
            offset: 0,
            length: bytes.len() as u64,
        },
        layer_size: bytes.len() as u64,
        index: open.lsmt().index(),
        index_entries: open.lsmt().index_entries(),
        ..chain.lowers[0].clone()
    });
    above
}

impl Moved {
    /// The node has the newest layer of `chain`, as the fetch of a round or of a hold brings it.
    fn bring(&self, chain: &DiskChainDocument) -> PathBuf {
        let layer = chain.lowers.last().unwrap().name.to_string();
        let from = self.node.remote.objects.lock().get(&layer).unwrap().clone();
        let dir = self.node.engine().core.chain_object_dirs().remove(0);
        fs::create_dir_all(&dir).unwrap();
        fs::copy(from, dir.join(&layer)).unwrap();
        dir.join(layer)
    }

    fn import(&self, chain: &DiskChainDocument) {
        let (artifact, drive) = (self.remote.artifact_id, self.disk.drive);
        import_round(&self.node.engine().core, artifact, drive, chain.clone());
    }

    fn staged(&self) -> usize {
        self.node.engine().core.round_disks.staged()
    }

    /// The directories of imports that no closure took.
    fn left(&self) -> usize {
        let merging = self.node.local.as_ref().unwrap().delta_root().merging();
        fs::read_dir(merging).map_or(0, |entries| entries.count())
    }

    /// Restores the guest here; answers how many served disks it stands on.
    fn restore(&self) -> (SandboxId, usize) {
        let (node, id) = (&self.node, sandbox());
        let created = node
            .engine()
            .create_from_published(
                node.remote_request(id, &self.remote),
                self.remote.clone(),
                vec![self.disk.clone()],
            )
            .unwrap();
        assert_eq!(created.sandbox.state(), NodeState::Running);
        (id, node.backings.roots.lock().len())
    }

    fn assert_shown(&self, id: SandboxId) {
        let view = self.node.engine().get(id).unwrap();
        let run = (self.node.local.as_ref().unwrap()).run_dir(id, view.generation());
        let writer = run.join(writer_name(self.disk.drive));
        let mut engine = CowEngine::open(&writer, EngineOptions::default()).unwrap();
        let mut bytes = vec![0xffu8; self.shown.len()];
        engine.read(0, &mut bytes).unwrap();
        assert!(bytes == self.shown, "the disk is not the stop's");
    }
}

/// The restore of a moved guest reads the stop's layer alone, and its disk is its own file here
/// although the node could serve it.
#[test]
fn a_moved_guest_s_disk_is_the_one_that_its_rounds_filled() {
    let moved = moved();
    let layer = moved.bring(&moved.round);
    moved.import(&moved.round);
    assert_eq!((moved.staged(), moved.left()), (1, 1));
    // The round is asked for again, its layer gone since: there is nothing to add.
    fs::remove_file(layer).unwrap();
    moved.import(&moved.round);
    assert_eq!(moved.staged(), 1);

    moved.bring(&moved.stop);
    let (id, served) = moved.restore();
    assert_eq!(served, 0, "no device serves the disk");
    assert_eq!((moved.staged(), moved.left()), (0, 0));
    moved.assert_shown(id);
    let core = &moved.node.engine().core;
    let record = crate::entry::create::load_checkpoint(core, &moved.remote.artifact_id).unwrap();
    let image = PathBuf::from(&record.directory).join(image_name(moved.disk.drive));
    assert!(image.is_file());
}

/// A delta lies over the image of its template by a link, so the rounds and the restore go to the
/// data directory that holds the image.
#[test]
fn a_moved_guest_s_disk_is_filled_in_the_data_directory_of_its_template() {
    let moved = moved_to(FakeNode::served_with(crate::testing::two_data_dirs));
    let first = &moved.node.settings.data_dir;
    let second = first.join("data-2");
    fs::create_dir_all(second.join("decoded")).unwrap();
    for image in fs::read_dir(first.join("decoded")).unwrap().flatten() {
        fs::rename(image.path(), second.join("decoded").join(image.file_name())).unwrap();
    }
    moved.bring(&moved.round);
    moved.import(&moved.round);
    let merging = agentrun_chains::DataDirectory::open(&second)
        .and_then(|data| data.delta_root())
        .unwrap()
        .merging();
    assert_eq!((moved.staged(), moved.left()), (1, 0), "none in the first");
    assert_eq!(fs::read_dir(&merging).unwrap().count(), 1);

    moved.bring(&moved.stop);
    let (id, served) = moved.restore();
    assert_eq!((served, moved.staged()), (0, 0));
    assert_eq!(fs::read_dir(&merging).unwrap().count(), 0);
    moved.assert_shown(id);
    let core = &moved.node.engine().core;
    let record = crate::entry::create::load_checkpoint(core, &moved.remote.artifact_id).unwrap();
    assert!(PathBuf::from(&record.directory).starts_with(&second));
}

/// Where the rounds' delta is of no use, the closure's disk is served as any other's.
#[test]
fn a_rounds_disk_that_the_stop_does_not_extend_or_that_lacks_a_layer_is_dropped() {
    // The stop's layer did not come: the device reads it.
    let lacking = moved();
    lacking.bring(&lacking.round);
    lacking.import(&lacking.round);
    let (_, served) = lacking.restore();
    assert_eq!(served, 1);
    assert_eq!((lacking.staged(), lacking.left()), (0, 0));

    // The rounds sent another layer than the stop has there.
    let other = moved();
    let mut layer = LayerEncoder::new(Vec::new(), other.round.virtual_size).unwrap();
    layer.data(0, &[0x66; 4_096]).unwrap();
    let mut template = other.round.clone();
    template.lowers.truncate(1);
    let chain = with_layer(&other.node, &template, layer.finish().unwrap().0);
    other.bring(&chain);
    other.import(&chain);
    assert_eq!(other.staged(), 1);
    other.bring(&other.round);
    other.bring(&other.stop);
    let (artifact, drive) = (other.remote.artifact_id, other.disk.drive);
    let core = &other.node.engine().core;
    assert!(finish(core, artifact, drive, &other.stop).is_none());
    assert_eq!((other.staged(), other.left()), (0, 0));

    // A later round whose chain does not extend the earlier begins another delta, and a drive that
    // is not the rounds' takes none.
    other.import(&chain);
    other.import(&other.round);
    assert_eq!((other.staged(), other.left()), (1, 1));
    assert!(finish(core, artifact, drive + 1, &other.stop).is_none());
    assert_eq!((other.staged(), other.left()), (0, 0));

    // Nothing is begun without the image of the template.
    let bare = FakeNode::served();
    let core = &bare.engine().core;
    import_round(core, artifact, drive, other.round.clone());
    assert_eq!(core.round_disks.staged(), 0);
}

#[test]
fn a_rounds_disk_that_no_restore_takes_is_swept() {
    let moved = moved();
    moved.bring(&moved.round);
    moved.import(&moved.round);
    let core = &moved.node.engine().core;
    sweep(core);
    assert_eq!((moved.staged(), moved.left()), (1, 1), "a fresh one stays");
    let slot = core.round_disks.slot(moved.remote.artifact_id);
    let old = std::time::Instant::now().checked_sub(super::STAGED_MOST);
    slot.lock().as_mut().unwrap().touched = old.unwrap();
    sweep(core);
    assert_eq!((moved.staged(), moved.left()), (0, 0));
}

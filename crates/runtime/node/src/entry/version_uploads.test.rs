use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_error::{ErrorExt, HttpStatus};
use agentrun_node_store::NodeState;

use super::*;
use crate::EngineError;
use crate::entry::disk_versions::tests::{
    guest_writes, pause, take, versioned, wait_for_compactions,
};
use crate::entry::disk_versions::{AmendVersion, VersionView};
use crate::entry::owners::{Except, Gathered};
use crate::testing::{FakeNode, live_mounts, mounted, mutation, sandbox};
use crate::versions::testing::{Far, Says};
use crate::versions::{CommitAnswer, SendRefused};

const BLOCK: u64 = 4096;

/// A node with an origin for versions, and a running sandbox whose disk keeps versions.
struct Bed {
    _dir: tempfile::TempDir,
    node: FakeNode,
    far: Arc<Far>,
    id: SandboxId,
}

impl Bed {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let adapter = live_mounts(dir.path(), 4);
        adapter.plane().reconcile(&|_| false).unwrap();
        let mut node = FakeNode::local_with_mounts(adapter as _);
        let far = Arc::new(Far::default());
        node.far = Some(Arc::clone(&far));
        node.restart();
        let id = sandbox();
        node.engine()
            .create_with_options(node.boot_request(id), mounted(vec![versioned("work")]))
            .unwrap();
        // A commit of the process before could be under way in its first minutes.
        node.clock.advance(300_000);
        Bed {
            _dir: dir,
            node,
            far,
            id,
        }
    }

    fn engine(&self) -> &Engine<crate::testing::FakeDriver> {
        self.node.engine()
    }

    /// The guest writes `byte` at `block`, and a version is taken that is to be durable.
    fn durable(&self, block: u64, byte: u8) -> VersionView {
        guest_writes(&self.node, self.id, block, byte);
        let mut asked = take(mutation());
        asked.durable = true;
        self.engine().take_disk_version(self.id, asked).unwrap()
    }

    fn away(&self, away: bool) {
        *self.far.away.lock() = away.then(|| SendRefused {
            operator: false,
            reason: "away".to_owned(),
        });
    }

    /// Turns until nothing is due, with the waits of failures passed by.
    fn upload(&self, turns: usize) {
        for _ in 0..turns {
            self.engine().upload_due();
            self.node.clock.advance(23_000);
        }
    }

    fn amend(&self, change: impl FnOnce(&mut AmendVersion)) -> AmendVersion {
        let mut amend = AmendVersion {
            mutation: mutation(),
            labels: std::collections::BTreeMap::new(),
            keep: None,
            durable: None,
            expires_after_secs: None,
        };
        change(&mut amend);
        amend
    }

    fn durability(&self) -> Vec<String> {
        let page = self.engine().disk_versions(self.id, None, 100).unwrap();
        page.versions.into_iter().map(|v| v.durability).collect()
    }

    fn directory(&self) -> Option<PathBuf> {
        self.engine().store_dir(self.id)
    }

    fn left_mib(&self) -> u64 {
        let left = self.engine().ledger_view().left;
        left.get(agentrun_launch::Resource::Disk)
    }

    fn end(&self) {
        self.engine().kill(self.id, mutation()).unwrap();
        wait_for_compactions(&self.node);
    }
}

#[test]
fn a_durable_take_answers_at_once_and_another_node_can_read_it_later() {
    let bed = Bed::new();
    bed.away(true);
    let version = bed.durable(3, 7);
    assert_eq!(version.durability, "uploading");
    bed.upload(1);
    assert_eq!(bed.durability(), ["uploading"]);
    bed.away(false);
    bed.upload(1);
    assert_eq!(bed.durability(), ["durable"]);
    let read = bed.far.read_at(version.id, 3 * BLOCK, Some(1));
    assert_eq!(read, [7]);
    // Nothing waits, and nothing of the uploads is in memory.
    assert!(bed.engine().core.uploads.sandboxes().is_empty());
    assert!(!bed.directory().unwrap().join(UPLOAD_DIR).exists());

    // One that is on this node alone is asked for later.
    let local = bed
        .engine()
        .take_disk_version(bed.id, take(mutation()))
        .unwrap();
    let asked = bed.amend(|amend| amend.durable = Some(true));
    let amended = bed
        .engine()
        .amend_disk_version(bed.id, local.id, asked.clone())
        .unwrap();
    assert_eq!(amended.durability, "uploading");
    bed.upload(1);
    assert_eq!(bed.durability(), ["durable", "durable"]);
    // The same again changes nothing.
    let again = bed.amend(|amend| amend.durable = Some(true));
    let same = bed.engine().amend_disk_version(bed.id, local.id, again);
    assert_eq!(same.unwrap().durability, "durable");
    assert!(bed.engine().core.uploads.sandboxes().is_empty());
}

#[test]
fn a_node_without_an_origin_refuses_and_a_root_is_never_durable() {
    let mut bed = Bed::new();
    let mut asked = take(mutation());
    asked.durable = true;
    asked.root = true;
    // No sandbox could serve that call: it is no matter of this one's disks.
    let error = bed.engine().take_disk_version(bed.id, asked).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");
    assert!(error.to_string().contains("never durable"), "{error}");
    let local = bed
        .engine()
        .take_disk_version(bed.id, take(mutation()))
        .unwrap();
    bed.node.far = None;
    bed.node.restart();
    let mut asked = take(mutation());
    asked.durable = true;
    let refused = [
        bed.engine().take_disk_version(bed.id, asked).unwrap_err(),
        bed.engine()
            .amend_disk_version(bed.id, local.id, bed.amend(|a| a.durable = Some(true)))
            .unwrap_err(),
    ];
    for error in refused {
        assert_eq!(error.http_status(), HttpStatus::CONFLICT, "{error}");
        assert!(error.to_string().contains("needs an origin"), "{error}");
    }
}

#[test]
fn while_a_commit_has_no_answer_nothing_of_the_version_changes() {
    let bed = Bed::new();
    let version = bed.durable(1, 1);
    bed.far.says.lock().push_back(Says::Nothing);
    bed.engine().upload_due();
    let amend = bed.amend(|amend| amend.expires_after_secs = Some(600));
    let refused = [
        bed.engine()
            .delete_disk_version(bed.id, version.id, mutation())
            .unwrap_err(),
        bed.engine()
            .amend_disk_version(bed.id, version.id, amend.clone())
            .unwrap_err(),
    ];
    for error in refused {
        assert!(error.is_retryable(), "{error:?}");
        assert_eq!(error.http_status(), HttpStatus::SERVICE_UNAVAILABLE);
    }
    // The next turn has the answer: then both work.
    bed.node.clock.advance(23_000);
    bed.engine().upload_due();
    assert_eq!(bed.durability(), ["durable"]);
    let amended = bed
        .engine()
        .amend_disk_version(bed.id, version.id, amend)
        .unwrap();
    assert!(amended.expires_at_ms.is_some());
    bed.engine()
        .delete_disk_version(bed.id, version.id, mutation())
        .unwrap();
}

#[test]
fn a_commit_that_was_out_at_a_restart_keeps_the_end_time_as_it_was() {
    let mut bed = Bed::new();
    let version = bed.durable(1, 1);
    bed.away(true);
    bed.upload(1);
    bed.node.restart();
    let amend = bed.amend(|amend| amend.expires_after_secs = Some(600));
    let error = bed
        .engine()
        .amend_disk_version(bed.id, version.id, amend.clone())
        .unwrap_err();
    assert!(error.is_retryable(), "{error:?}");
    // A label is no promise that a tenant plans by.
    let label = bed.amend(|amend| {
        amend.labels.insert("a".to_owned(), "b".to_owned());
    });
    bed.engine()
        .amend_disk_version(bed.id, version.id, label)
        .unwrap();
    // No commit of the process before is good any more.
    bed.node.clock.advance(300_000);
    bed.engine()
        .amend_disk_version(bed.id, version.id, amend)
        .unwrap();
}

#[test]
fn versions_on_their_way_outlive_their_sandbox_and_the_node_is_charged_for_them() {
    let mut bed = Bed::new();
    bed.away(true);
    let versions: Vec<VersionView> = (1..=3).map(|n| bed.durable(n, n as u8)).collect();
    let local = bed
        .engine()
        .take_disk_version(bed.id, take(mutation()))
        .unwrap();
    bed.upload(1);
    bed.end();
    bed.engine().sweep_disk_versions();
    // What was on this node alone went with the sandbox.
    let store = bed.engine().core.store_of(bed.id).unwrap().unwrap();
    let left: Vec<DiskVersionId> = store.lock().versions().iter().map(|v| v.id).collect();
    assert_eq!(left, versions.iter().map(|v| v.id).collect::<Vec<_>>());
    drop(store);
    assert_ne!(local.id, versions[0].id);
    assert!(bed.left_mib() > 0);

    // The process ends between two of the uploads, and the next one goes on with them.
    bed.away(false);
    bed.engine().upload_due();
    bed.engine().sweep_disk_versions();
    assert_eq!(bed.far.records.lock().len(), 1);
    assert!(bed.directory().is_some());
    bed.node.restart();
    assert_eq!(bed.engine().queue_left_uploads(), 1);
    // One of them is deleted by its tenant, whose sandbox has no row any more.
    bed.node.clock.advance(300_000);
    let deleted = versions[2].id;
    bed.engine()
        .delete_disk_version(bed.id, deleted, mutation())
        .unwrap();
    bed.upload(4);
    let recorded = bed.far.records.lock().len();
    assert_eq!(recorded, 2);
    for (version, byte) in versions[..2].iter().zip(1u8..) {
        let read = (bed.far).read_at(version.id, u64::from(byte) * BLOCK, Some(1));
        assert_eq!(read, [byte]);
    }
    // The last one took the directory with it, and nothing is charged any more.
    assert_eq!(bed.directory(), None);
    assert_eq!(bed.left_mib(), 0);
    assert!(bed.engine().core.uploads.sandboxes().is_empty());
}

#[test]
fn versions_that_nobody_will_ever_send_go_with_their_sandbox() {
    let mut bed = Bed::new();
    bed.away(true);
    bed.durable(1, 1);
    bed.upload(1);
    bed.end();
    // The origin was taken out of the node's configuration.
    bed.node.far = None;
    bed.node.restart();
    bed.engine().sweep_disk_versions();
    assert_eq!(bed.directory(), None);
}

#[test]
fn an_end_time_ends_an_upload_and_a_paused_sandbox_uploads_on() {
    let bed = Bed::new();
    bed.away(true);
    guest_writes(&bed.node, bed.id, 1, 1);
    let mut ends = take(mutation());
    ends.durable = true;
    ends.expires_after_secs = Some(60);
    bed.engine().take_disk_version(bed.id, ends).unwrap();
    let stays = bed.durable(2, 2);
    bed.upload(3);
    bed.engine().sweep_disk_versions();
    bed.engine().pause(bed.id, pause()).unwrap();
    assert_eq!(bed.engine().get(bed.id).unwrap().state(), NodeState::Paused);
    bed.away(false);
    bed.upload(3);
    let recorded: Vec<DiskVersionId> = bed.far.records.lock().keys().copied().collect();
    assert_eq!(recorded, [stays.id]);
    // The cell can end a version too: the node drops its copy.
    let cancelled = {
        bed.engine().resume(bed.id, mutation()).unwrap();
        bed.durable(3, 3)
    };
    let answer = Says::Answer(CommitAnswer::Deleted);
    bed.far.says.lock().push_back(answer);
    bed.upload(1);
    assert!(
        bed.engine()
            .core
            .store_of(bed.id)
            .unwrap()
            .unwrap()
            .lock()
            .version(cancelled.id)
            .is_none()
    );
}

#[test]
fn what_an_upload_needs_at_the_origin_is_claimed_while_it_needs_it() {
    let bed = Bed::new();
    let first = bed.durable(1, 1);
    let claimed = || bed.engine().core.version_paths().unwrap();
    assert!(claimed().is_empty());
    bed.upload(1);
    let names = |id: DiskVersionId| -> Vec<String> {
        let copies = &bed.far.records.lock()[&id].copies;
        copies
            .keys()
            .map(|name| format!("objects/{name}"))
            .collect()
    };
    let of_first = names(first.id);
    assert_eq!(claimed().into_iter().collect::<Vec<_>>(), of_first);

    // One that is staged: its document, its layer, and the layers below it.
    bed.away(true);
    let second = bed.durable(2, 2);
    bed.upload(1);
    let staged = claimed();
    assert_eq!(staged.len(), of_first.len() + 2);
    // A delete of the durable one takes nothing away that the next upload stands on.
    bed.engine()
        .delete_disk_version(bed.id, first.id, mutation())
        .unwrap();
    assert_eq!(claimed(), staged);
    bed.away(false);
    bed.upload(2);
    for name in names(second.id) {
        assert!(claimed().contains(&name), "{name}");
    }

    // A document that cannot be read: no answer, and it says which one.
    let document = std::fs::read_dir(bed.directory().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(DOCUMENT_SUFFIX))
        .unwrap();
    std::fs::write(&document, b"damaged").unwrap();
    let error = bed.engine().core.version_paths().unwrap_err();
    assert!(
        matches!(error, EngineError::HolderUnreadable { .. }),
        "{error:?}"
    );
    assert!(error.to_string().contains(&*document.to_string_lossy()));
    // The end of the sandbox ends it.
    bed.end();
    bed.engine().sweep_disk_versions();
    assert!(claimed().is_empty());
}

#[test]
fn the_claim_of_a_boot_beside_the_stores_is_no_store_that_cannot_be_read() {
    let bed = Bed::new();
    let core = &bed.engine().core;
    let gathered = || core.gather_owners(Except::Nothing);
    // As every start of a node leaves it: the directory of the stores, with the boot named.
    let stores = |root: &agentrun_chains::DeltaRoot| root.versions().unwrap();
    for stores in core.shards.roots().map(stores) {
        crate::versions::claim_stores(&stores, "a boot of the host").unwrap();
        assert!(stores.join(agentrun_chains::BOOT_FILE).is_file());
    }
    assert!(core.version_paths().unwrap().is_empty());
    let owners = gathered().unwrap();
    assert!(matches!(owners, Gathered::Owners(_)), "{owners:?}");

    let version = bed.durable(1, 1);
    bed.upload(1);
    let claimed = core.version_paths().unwrap();
    let copies = &bed.far.records.lock()[&version.id].copies;
    assert_eq!(claimed.len(), copies.len());
    let owners = gathered().unwrap();
    assert!(matches!(owners, Gathered::Owners(_)), "{owners:?}");
}

#[test]
fn the_threads_upload_by_themselves_and_end_with_the_process() {
    let bed = Bed::new();
    let background = bed.engine().start_background().unwrap();
    let version = bed.durable(1, 1);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while bed.durability() != ["durable"] {
        assert!(std::time::Instant::now() < until, "{version:?}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    background.stop();
    assert!(bed.far.sent_bytes.load(Ordering::SeqCst) > 0);
}

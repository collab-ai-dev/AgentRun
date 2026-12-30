use std::sync::atomic::Ordering;

use super::*;
use crate::versions::record::{Disk, Durability};
use crate::versions::store::Policy;
use crate::versions::testing::{Bench, Far, Running, Says};
use crate::versions::{compact, uploads::Uploaded};

/// A sandbox with a data disk of 64 blocks, its store, and a cell with an origin.
struct Bed {
    bench: Bench,
    store: Mutex<VersionStore>,
    state: UploadState,
    far: Far,
    stop: Stop,
}

impl Bed {
    fn new() -> Self {
        let bench = Bench::new(64);
        let store = Mutex::new(bench.store(Policy::default()));
        Bed {
            bench,
            store,
            state: UploadState::default(),
            far: Far::default(),
            stop: Stop::new(),
        }
    }

    /// The guest writes `writes` and a version is taken that is to be durable.
    fn durable(&mut self, writes: &[(u64, u64, u8)]) -> DiskVersionId {
        self.take(writes, true)
    }

    fn take(&mut self, writes: &[(u64, u64, u8)], durable: bool) -> DiskVersionId {
        for (block, count, byte) in writes {
            self.bench.write(*block, *count, *byte);
        }
        let head = self.bench.cut();
        let mut take = self.bench.take(&head, 0);
        take.durable = durable;
        self.store.lock().take(&take).unwrap().id
    }

    fn turn(&mut self) -> Turned {
        let turned = self
            .far
            .with(&self.stop, |up| self.state.turn(&self.store, up));
        if let Some(next) = turned.next_ms {
            self.far.now_ms.fetch_max(next, Ordering::SeqCst);
        }
        turned
    }

    /// Turns until no version waits, or `most` of them. Answers how each upload ended.
    fn run(&mut self, most: usize) -> Vec<(DiskVersionId, Ended)> {
        let mut ended = Vec::new();
        for _ in 0..most {
            let turned = self.turn();
            if let Some((version, Some(how))) = turned.version {
                ended.push((version, how));
            }
            if turned.next_ms.is_none() {
                return ended;
            }
        }
        panic!("the uploads did not end in {most} turns: {ended:?}");
    }

    /// The node's process starts again: the store is opened from its directory.
    fn restart(&mut self) {
        let again = self.bench.store(Policy::default());
        *self.store.lock() = again;
        self.state = UploadState::default();
    }

    fn compact(&self) {
        compact(&self.store, &Running(&self.bench)).unwrap();
    }

    fn durability(&self, id: DiskVersionId) -> Durability {
        self.store.lock().version(id).unwrap().durability.clone()
    }

    fn uploaded(&self) -> Uploaded {
        self.store.lock().uploaded().cloned().unwrap()
    }

    fn bytes(&self, id: DiskVersionId) -> Vec<u8> {
        self.bench.read_version(&self.store.lock(), id)
    }

    /// Whether the origin alone has the version as the node has it.
    fn is_safe(&self, id: DiskVersionId) {
        assert!(self.far.read(id) == self.bytes(id), "{id} at the origin");
    }

    fn questions(&self) -> usize {
        let commits = self.far.commits.lock();
        commits.iter().filter(|(sent, _)| !sent).count()
    }

    fn files(&self, suffix: &str) -> usize {
        let names = self.store.lock().dir().names().unwrap();
        names.iter().filter(|name| name.ends_with(suffix)).count()
    }
}

#[test]
fn a_version_is_durable_once_its_record_is_and_the_next_sends_what_changed() {
    let mut bed = Bed::new();
    let first = bed.durable(&[(0, 8, 1), (40, 4, 2)]);
    assert!(bed.store.lock().dir().uploading());
    assert_eq!(bed.run(1), [(first, Ended::Durable)]);
    bed.is_safe(first);
    let Durability::Durable { chain } = bed.durability(first) else {
        panic!("the version is not durable");
    };
    assert_eq!(chain.layers.len(), 1);
    assert_eq!(bed.uploaded().chain, chain);
    // Nothing waits: the directory that says so is gone, and what was staged with it.
    assert!(!bed.store.lock().dir().uploading());

    let whole = bed.far.sent_bytes.swap(0, Ordering::SeqCst);
    let second = bed.durable(&[(41, 1, 3)]);
    assert_eq!(bed.run(1), [(second, Ended::Durable)]);
    bed.is_safe(second);
    bed.is_safe(first);
    assert_eq!(bed.far.depth(second), 2);
    assert!(bed.far.sent_bytes.load(Ordering::SeqCst) < 2 * whole);

    // Nothing changed since: the same document again, and nothing is sent.
    let before = bed.far.objects.lock().len();
    let third = bed.durable(&[]);
    assert_eq!(bed.run(1), [(third, Ended::Durable)]);
    assert_eq!(bed.far.objects.lock().len(), before);
    bed.is_safe(third);
    assert_eq!(bed.durability(third), bed.durability(second));
    // The documents and block sets of the store are those that something names.
    assert_eq!((bed.files(".document"), bed.files(".blocks")), (2, 2));
    for id in [first, second] {
        bed.store.lock().delete(id).unwrap();
    }
    assert_eq!((bed.files(".document"), bed.files(".blocks")), (1, 2));
}

#[test]
fn a_fold_under_the_last_upload_costs_reads_and_no_whole_disk() {
    let mut bed = Bed::new();
    let first = bed.durable(&[(0, 32, 1)]);
    bed.run(1);
    // Versions that nobody keeps durable, folded over the durable one until its name is gone.
    for byte in 2..40u8 {
        bed.take(&[(3, 1, byte)], false);
        bed.compact();
    }
    let last = bed.durable(&[(5, 1, 99)]);
    bed.compact();
    bed.far.sent_bytes.store(0, Ordering::SeqCst);
    assert_eq!(bed.run(1), [(last, Ended::Durable)]);
    bed.is_safe(last);
    bed.is_safe(first);
    assert_eq!(bed.far.depth(last), 2);
}

#[test]
fn an_origin_that_is_away_costs_one_encode() {
    let mut bed = Bed::new();
    let id = bed.durable(&[(0, 8, 1)]);
    *bed.far.away.lock() = Some(SendRefused {
        operator: false,
        reason: "away".to_owned(),
    });
    for _ in 0..20 {
        let turned = bed.turn();
        assert_eq!(turned.version, Some((id, None)));
        assert_eq!(turned.failed.unwrap().0, Failure::Send);
    }
    assert_eq!(bed.questions(), 1);
    *bed.far.away.lock() = None;
    assert_eq!(bed.run(1), [(id, Ended::Durable)]);
    assert_eq!(bed.questions(), 1);
    assert!(bed.far.let_go.lock().is_empty());
    bed.is_safe(id);

    // What only an operator ends is asked each five minutes.
    let next = bed.durable(&[(1, 1, 2)]);
    *bed.far.away.lock() = Some(SendRefused {
        operator: true,
        reason: "no credential".to_owned(),
    });
    let before = bed.far.now_ms.load(Ordering::SeqCst);
    assert_eq!(bed.turn().next_ms, Some(before + 300_000));
    // The version is deleted: what stands open of its upload is given up.
    bed.store.lock().delete(next).unwrap();
    assert_eq!(bed.turn().next_ms, None);
    assert_eq!(bed.far.let_go.lock().len(), 1);
    assert!(!bed.store.lock().dir().uploading());
}

#[test]
fn a_version_without_room_in_the_quota_sends_nothing_and_says_why() {
    let mut bed = Bed::new();
    let id = bed.durable(&[(0, 8, 1)]);
    bed.far.says_first.lock().push_back(CommitAnswer::OverQuota);
    assert_eq!(bed.run(1), [(id, Ended::OverQuota)]);
    assert!(bed.far.objects.lock().is_empty());
    let record = bed.store.lock().version(id).cloned().unwrap();
    assert_eq!(record.durability, Durability::LOCAL);
    assert_eq!(record.upload_refused, Some(UploadRefused::OverQuota));
    assert_eq!(bed.turn().version, None);
    // The tenant asks again.
    let record = bed.store.lock().request_upload(id).unwrap();
    assert_eq!((record.uploading(), record.upload_refused), (true, None));
    assert_eq!(bed.run(1), [(id, Ended::Durable)]);
}

#[test]
fn an_answer_that_was_lost_is_asked_for_again_and_nothing_is_sent_twice() {
    for lost in [Says::Lost, Says::Nothing] {
        let mut bed = Bed::new();
        let id = bed.durable(&[(0, 8, 1)]);
        bed.far.says.lock().push_back(lost);
        let turned = bed.turn();
        assert_eq!(turned.failed.unwrap().0, Failure::Wait);
        // Nobody knows what the cell has: a delete has to wait.
        assert!(bed.store.lock().commit_is_out(id));
        let sent = bed.far.sent_bytes.load(Ordering::SeqCst);
        assert_eq!(bed.run(1), [(id, Ended::Durable)]);
        assert!(!bed.store.lock().commit_is_out(id));
        assert_eq!(bed.far.sent_bytes.load(Ordering::SeqCst), sent);
        // Each sending is good for five minutes of its own.
        let commits = bed.far.commits.lock().clone();
        assert_eq!(commits.len(), 3);
        assert!(commits[2].1 >= commits[1].1 + 7_500);
        assert_eq!(bed.uploaded().chain.layers.len(), 1);
        bed.is_safe(id);
    }
}

#[test]
fn a_commit_that_was_applied_before_a_restart_is_no_ground_for_the_next_one() {
    let mut bed = Bed::new();
    let first = bed.durable(&[(0, 32, 1)]);
    bed.run(1);
    let second = bed.durable(&[(4, 2, 2)]);
    bed.far.says.lock().push_back(Says::Lost);
    bed.turn();
    bed.restart();
    bed.compact();
    // The second encode of it has a layer of another name, which is never sent.
    let sent = bed.far.sent_bytes.load(Ordering::SeqCst);
    assert_eq!(bed.run(1), [(second, Ended::Durable)]);
    assert_eq!(bed.far.sent_bytes.load(Ordering::SeqCst), sent);
    let Durability::Durable { chain } = bed.durability(second) else {
        panic!("the version is not durable");
    };
    let recorded = bed.far.records.lock()[&second].document;
    assert_eq!(chain.document, recorded.to_string());
    assert!(chain.layers.is_empty());
    assert_ne!(bed.uploaded().chain.document, chain.document);
    // The next one stands on the durable version before it, and reads whole somewhere else.
    let third = bed.durable(&[(9, 1, 3)]);
    assert_eq!(bed.run(1), [(third, Ended::Durable)]);
    for id in [first, second, third] {
        bed.is_safe(id);
    }
}

#[test]
fn a_crash_between_the_last_two_writes_ends_durable_after_the_next_start() {
    let mut bed = Bed::new();
    let first = bed.durable(&[(0, 8, 1)]);
    bed.run(1);
    let second = bed.durable(&[(1, 1, 2)]);
    crate::testing::crash_when(
        |point| point == crate::kp::Point::Named("DU1"),
        || {
            bed.run(1);
        },
    );
    bed.restart();
    // The chain of the upload is written, and the version still waits.
    assert_eq!(bed.uploaded().chain.layers.len(), 2);
    assert_eq!(bed.durability(second), Durability::UPLOADING);
    let sent = bed.far.sent_bytes.load(Ordering::SeqCst);
    assert_eq!(bed.run(1), [(second, Ended::Durable)]);
    assert_eq!(bed.far.sent_bytes.load(Ordering::SeqCst), sent);
    let third = bed.durable(&[(9, 1, 3)]);
    assert_eq!(bed.run(1), [(third, Ended::Durable)]);
    for id in [first, second, third] {
        bed.is_safe(id);
    }
    assert!(!bed.store.lock().dir().uploading());
}

#[test]
fn a_stop_between_the_last_two_writes_leaves_a_step_that_can_be_done_again() {
    let mut bed = Bed::new();
    bed.durable(&[(0, 8, 1)]);
    bed.run(1);
    let id = bed.durable(&[(1, 1, 2)]);
    bed.run(1);
    let done = bed.uploaded();
    assert_eq!(done.chain.layers.len(), 2);
    // `uploaded.json` is written and the version is not.
    let place = {
        let mut store = bed.store.lock();
        let mut record = store.version(id).cloned().unwrap();
        record.durability = Durability::UPLOADING;
        store.dir().open_upload().unwrap();
        store
            .dir()
            .write_record(record.sequence, &record.encode().unwrap())
            .unwrap();
        store.rebuild().unwrap();
        store.versions().len() - 1
    };
    let sent = SentChain {
        chain: DurableChain {
            layers: [&done.chain.layers[..], &done.chain.layers[1..]].concat(),
            ..done.chain.clone()
        },
        files: Vec::new(),
    };
    assert!(bed.store.lock().recorded(id, &sent).unwrap());
    assert_eq!(bed.uploaded(), done);
    let chain = done.chain.clone();
    assert_eq!(
        bed.store.lock().versions()[place].durability,
        Durability::Durable { chain }
    );
    assert!(!bed.store.lock().dir().uploading());
    let next = bed.durable(&[(2, 1, 3)]);
    assert_eq!(bed.run(1), [(next, Ended::Durable)]);
    bed.is_safe(next);
}

#[test]
fn what_has_ended_at_the_cell_ends_here() {
    for (answer, first) in [
        (CommitAnswer::Deleted, true),
        (CommitAnswer::Deleted, false),
        (CommitAnswer::Expired, false),
    ] {
        let mut bed = Bed::new();
        let id = bed.durable(&[(0, 8, 1)]);
        if first {
            bed.far.says_first.lock().push_back(answer);
        } else {
            bed.far.says.lock().push_back(Says::Answer(answer));
        }
        assert_eq!(bed.run(1), [(id, Ended::Deleted)]);
        assert!(bed.store.lock().version(id).is_none());
        assert!(!bed.store.lock().dir().uploading());
    }
    // The sandbox is another node's: the version stays, and says that it is not durable.
    let mut bed = Bed::new();
    let id = bed.durable(&[(0, 8, 1)]);
    bed.far
        .says
        .lock()
        .push_back(Says::Answer(CommitAnswer::Foreign));
    assert_eq!(bed.run(1), [(id, Ended::Failed)]);
    let record = bed.store.lock().version(id).cloned().unwrap();
    assert_eq!(record.upload_refused, Some(UploadRefused::Failed));
    assert!(!bed.store.lock().commit_is_out(id));
}

#[test]
fn a_late_commit_is_sent_again_by_the_store_s_clock_and_a_superseded_node_waits() {
    let mut bed = Bed::new();
    let id = bed.durable(&[(0, 8, 1)]);
    let ahead = 3_600_000;
    let answers = [
        CommitAnswer::Late {
            store_time_ms: ahead,
        },
        CommitAnswer::Superseded,
    ];
    for answer in answers {
        bed.far.says.lock().push_back(Says::Answer(answer));
    }
    assert_eq!(bed.turn().failed.unwrap().0, Failure::Wait);
    assert!(!bed.store.lock().commit_is_out(id));
    let turned = bed.turn();
    assert_eq!(turned.failed.unwrap().0, Failure::Operator);
    let commits = bed.far.commits.lock().clone();
    assert_eq!(commits[1].1, 300_000);
    assert!(commits[2].1 >= ahead + 300_000, "{commits:?}");
    assert_eq!(bed.run(1), [(id, Ended::Durable)]);
    // One sending was enough for all of them.
    assert_eq!(bed.far.objects.lock().len(), 2);
}

/// A cell whose collector takes a copy that the first commit names: that of the layer which is new
/// in it, or else that of a layer which the version `below` has too.
struct Taking<'a> {
    far: &'a Far,
    own: bool,
    below: DiskVersionId,
    took: std::sync::atomic::AtomicBool,
}

impl VersionAuthority for Taking<'_> {
    fn available(&self) -> bool {
        true
    }

    fn commit(&self, commit: &VersionCommit<'_>) -> Result<CommitAnswer, BoxError> {
        if commit.sent && !self.took.swap(true, Ordering::SeqCst) {
            let below: Vec<String> = self.far.records.lock()[&self.below]
                .copies
                .keys()
                .cloned()
                .collect();
            let object = commit.objects.iter().find(|object| {
                let assigned = matches!(object.name, ObjectName::Assigned(_));
                assigned && below.contains(&object.name.to_string()) != self.own
            });
            let name = object.unwrap().name.to_string();
            return Ok(CommitAnswer::StaleCopies(vec![name]));
        }
        self.far.commit(commit)
    }

    fn present(&self, names: &[ObjectName]) -> Result<Vec<Option<CopyId>>, BoxError> {
        self.far.present(names)
    }
}

#[test]
fn a_copy_that_a_collector_took_is_stored_again_or_the_chain_begins_anew() {
    let mut bed = Bed::new();
    let first = bed.durable(&[(0, 8, 1)]);
    bed.run(1);
    // Its own layer: once more under another copy.
    let second = bed.durable(&[(1, 1, 2)]);
    let run = |bed: &mut Bed, own: bool, below: DiskVersionId| {
        let far = &bed.far;
        let taking = Taking {
            far,
            own,
            below,
            took: false.into(),
        };
        let turned = far.with(&bed.stop, |up| {
            let up = Uploader {
                cell: &taking,
                ..*up
            };
            bed.state.turn(&bed.store, &up)
        });
        turned.version.unwrap()
    };
    assert_eq!(run(&mut bed, true, first), (second, Some(Ended::Durable)));
    bed.is_safe(second);
    assert_eq!(bed.far.depth(second), 2);
    // A layer of the version before: this node has its block set alone, so the disk goes whole.
    let third = bed.durable(&[(2, 1, 3)]);
    assert_eq!(run(&mut bed, false, second), (third, Some(Ended::Durable)));
    bed.is_safe(third);
    assert_eq!(bed.far.depth(third), 1);

    // The origin lost a layer: the turn waits for it for a while, and then does without.
    bed.far.present.lock().clear();
    let fourth = bed.durable(&[(3, 1, 4)]);
    for _ in 1..ABSENT {
        assert_eq!(bed.turn().failed.unwrap().0, Failure::Wait);
    }
    assert_eq!(bed.run(1), [(fourth, Ended::Durable)]);
    bed.is_safe(fourth);
    assert_eq!(bed.far.depth(fourth), 1);
}

#[test]
fn the_commit_says_what_the_version_is_by_then() {
    let mut bed = Bed::new();
    let id = bed.durable(&[(0, 8, 1)]);
    *bed.far.away.lock() = Some(SendRefused {
        operator: false,
        reason: "away".to_owned(),
    });
    bed.turn();
    *bed.far.away.lock() = None;
    let amended = bed.store.lock().amend(id, |record| {
        record.labels.insert("step".to_owned(), "12".to_owned());
        record.expires_at_ms = Some(9_000_000);
        record.amendments += 1;
    });
    bed.run(1);
    let recorded = bed.far.records.lock()[&id].version.clone();
    assert_eq!(recorded, amended.unwrap());
}

#[test]
fn a_node_without_room_waits_and_a_lost_file_ends_the_upload() {
    let mut bed = Bed::new();
    let id = bed.durable(&[(0, 8, 1)]);
    *bed.far.full.lock() = true;
    assert_eq!(bed.turn().failed.unwrap().0, Failure::Wait);
    // Nothing of the try stays on a disk that is short.
    let uploads = bed.store.lock().dir().file(UPLOAD_DIR);
    assert_eq!(std::fs::read_dir(&uploads).unwrap().count(), 0);
    *bed.far.full.lock() = false;
    let head = {
        let store = bed.store.lock();
        let version = store.version(id).unwrap();
        store.dir().file(&version.cuts[&Disk::Data].head)
    };
    std::fs::remove_file(head).unwrap();
    assert_eq!(bed.run(1), [(id, Ended::Failed)]);
    let record = bed.store.lock().version(id).cloned().unwrap();
    assert_eq!(record.upload_refused, Some(UploadRefused::Failed));
}

#[test]
fn an_upload_that_cannot_go_over_the_last_one_sends_the_whole_disk() {
    let mut bed = Bed::new();
    bed.durable(&[(0, 8, 1)]);
    bed.run(1);
    let document = document_name(&bed.uploaded().chain.document);
    std::fs::write(bed.store.lock().dir().file(&document), b"damaged").unwrap();
    let id = bed.durable(&[(1, 1, 2)]);
    assert_eq!(bed.run(1), [(id, Ended::Durable)]);
    bed.is_safe(id);
    assert_eq!(bed.far.depth(id), 1);

    // Its files went for room: the version itself still has them, until it is dropped.
    assert!(bed.store.lock().let_uploaded_go().unwrap());
    assert!(!bed.store.lock().let_uploaded_go().unwrap());
    let next = bed.durable(&[(2, 1, 3)]);
    assert_eq!(bed.run(1), [(next, Ended::Durable)]);
    assert_eq!(bed.far.depth(next), 2);
    bed.store.lock().let_uploaded_go().unwrap();
    for gone in [id, next] {
        bed.store.lock().delete(gone).unwrap();
    }
    let last = bed.durable(&[(3, 1, 4)]);
    assert_eq!(bed.run(1), [(last, Ended::Durable)]);
    bed.is_safe(last);
    assert_eq!(bed.far.depth(last), 1);
}

#[test]
fn a_stop_leaves_the_version_waiting() {
    let mut bed = Bed::new();
    let id = bed.durable(&[(0, 8, 1)]);
    bed.stop.stop();
    let turned = bed.turn();
    assert_eq!((turned.version, turned.failed), (Some((id, None)), None));
    assert!(bed.store.lock().version(id).unwrap().uploading());
    bed.stop = Stop::new();
    assert_eq!(bed.run(1), [(id, Ended::Durable)]);
    bed.is_safe(id);
}

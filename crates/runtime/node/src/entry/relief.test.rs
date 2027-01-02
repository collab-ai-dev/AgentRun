#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_node_store::NodeState;

use super::{
    ARCHIVES_FORWARD_PER_PASS, DELETIONS_PER_PASS, DISK_PRESSURE, FreeDisk, Pause, Standing,
    checkpoint_bytes, holdings, plan,
};
use crate::subsystems::TemplateHooks;
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{ArchiveOwner, ArchivePlan, PauseRequest, StartOptions};

// ---------------------------------------------------------------- the plan

fn pause(at: i64, device: u64, bytes: u64, standing: Standing) -> Pause {
    let sandbox = sandbox();
    Pause {
        sandbox,
        artifact: ArtifactId::new_v7(false, sandbox.tenant()),
        updated_at_ms: at,
        bytes: BTreeMap::from([(device, bytes)]),
        standing,
    }
}

fn short(device: u64, bytes: u64) -> BTreeMap<u64, u64> {
    BTreeMap::from([(device, bytes)])
}

#[test]
fn delayed_archives_are_brought_forward_before_any_pause_is_deleted() {
    let deletable = pause(1, 1, 100, Standing::Deletable);
    let delayed = pause(2, 1, 100, Standing::Delayed);
    let planned = plan(short(1, 100), &[deletable.clone(), delayed.clone()], true);
    assert_eq!(planned.forward, vec![delayed.sandbox]);
    assert!(
        planned.delete.is_empty(),
        "the archive covers the shortfall"
    );
    // What the archive does not cover a deletion does.
    let planned = plan(short(1, 150), &[deletable.clone(), delayed.clone()], true);
    assert_eq!(planned.forward, vec![delayed.sandbox]);
    assert_eq!(planned.delete, vec![deletable.sandbox]);
}

#[test]
fn an_archive_under_way_covers_what_its_pause_holds() {
    let under_way = pause(5, 1, 100, Standing::UnderWay);
    let deletable = pause(1, 1, 100, Standing::Deletable);
    let planned = plan(short(1, 100), &[under_way, deletable], true);
    assert_eq!(planned, super::Plan::default());
}

#[test]
fn pauses_are_deleted_coldest_first_and_no_more_than_the_shortfall() {
    let warm = pause(3, 1, 100, Standing::Deletable);
    let coldest = pause(1, 1, 100, Standing::Deletable);
    let cold = pause(2, 1, 100, Standing::Deletable);
    let kept = pause(0, 1, 100, Standing::Kept);
    let planned = plan(
        short(1, 150),
        &[warm, coldest.clone(), cold.clone(), kept],
        true,
    );
    assert_eq!(planned.delete, vec![coldest.sandbox, cold.sandbox]);
}

#[test]
fn only_what_lies_on_a_still_short_filesystem_is_freed() {
    let elsewhere = pause(1, 2, 100, Standing::Deletable);
    let here = pause(2, 1, 100, Standing::Deletable);
    let planned = plan(short(1, 50), &[elsewhere, here.clone()], true);
    assert_eq!(planned.delete, vec![here.sandbox]);
    // A pause of two filesystems is deleted while one of them is still short.
    let mut split = pause(3, 2, 10, Standing::Deletable);
    split.bytes.insert(1, 10);
    let planned = plan(
        BTreeMap::from([(1, 10), (2, 0)]),
        std::slice::from_ref(&split),
        true,
    );
    assert_eq!(planned.delete, vec![split.sandbox]);
}

#[test]
fn a_pass_brings_forward_at_most_sixteen_archives_and_deletes_at_most_four() {
    let mut pauses: Vec<Pause> = (0..20).map(|n| pause(n, 1, 1, Standing::Delayed)).collect();
    pauses.extend((20..30).map(|n| pause(n, 1, 1, Standing::Deletable)));
    let planned = plan(short(1, u64::MAX), &pauses, true);
    assert_eq!(planned.forward.len(), ARCHIVES_FORWARD_PER_PASS);
    assert_eq!(planned.delete.len(), DELETIONS_PER_PASS);
    // The coldest of each.
    assert_eq!(planned.forward[0], pauses[0].sandbox);
    assert_eq!(planned.delete[0], pauses[20].sandbox);
}

#[test]
fn a_standalone_node_deletes_nothing_and_frozen_stock_goes_first_on_a_managed_node() {
    let tenant = pause(1, 1, 100, Standing::Deletable);
    let stock = pause(9, 1, 100, Standing::FrozenStock);
    let pauses = [tenant.clone(), stock.clone()];
    let standalone = plan(short(1, 500), &pauses, false);
    assert!(standalone.delete.is_empty(), "{standalone:?}");
    // On a managed node the stock goes before a colder tenant's pause.
    let managed = plan(short(1, 100), &pauses, true);
    assert_eq!(managed.delete, vec![stock.sandbox]);
    let managed = plan(short(1, 500), &pauses, true);
    assert_eq!(managed.delete, vec![stock.sandbox, tenant.sandbox]);
}

#[test]
fn a_checkpoint_counts_its_files_of_one_link_and_its_hold_s() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoint = dir.path().join("data/snapshots/c1");
    let hold = dir.path().join("data/deltas/holds/c1");
    fs::create_dir_all(checkpoint.join("nested")).unwrap();
    fs::create_dir_all(&hold).unwrap();
    fs::write(checkpoint.join("memory"), vec![1u8; 20_000]).unwrap();
    fs::write(checkpoint.join("nested/state"), vec![2u8; 5_000]).unwrap();
    fs::write(hold.join("disk"), vec![3u8; 9_000]).unwrap();
    // A file another name links frees nothing.
    fs::write(checkpoint.join("shared"), vec![4u8; 50_000]).unwrap();
    fs::hard_link(checkpoint.join("shared"), dir.path().join("elsewhere")).unwrap();
    let allocated = |path: PathBuf| fs::metadata(path).unwrap().blocks() * 512;
    let expected = allocated(checkpoint.join("memory"))
        + allocated(checkpoint.join("nested/state"))
        + allocated(hold.join("disk"));
    let device = fs::metadata(&checkpoint).unwrap().dev();
    assert_eq!(
        checkpoint_bytes(&checkpoint, Some(&hold)),
        BTreeMap::from([(device, expected)])
    );
    assert!(checkpoint_bytes(&dir.path().join("gone"), None).is_empty());
}

#[test]
fn a_pause_off_the_short_filesystem_is_not_walked() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoint = dir.path().join("data/snapshots/c1");
    let hold = dir.path().join("data/deltas/holds/c1");
    fs::create_dir_all(&checkpoint).unwrap();
    fs::create_dir_all(&hold).unwrap();
    fs::write(checkpoint.join("memory"), vec![1u8; 20_000]).unwrap();
    fs::write(hold.join("disk"), vec![3u8; 9_000]).unwrap();
    let device = fs::metadata(&checkpoint).unwrap().dev();
    let short = BTreeMap::from([(device, 1_000_000)]);
    // On the short filesystem, both are walked.
    let real = |path: &std::path::Path| fs::metadata(path).ok().map(|meta| meta.dev());
    assert_eq!(
        holdings(&checkpoint, Some(&hold), &short, real),
        checkpoint_bytes(&checkpoint, Some(&hold))
    );
    // Put elsewhere, neither is read, although their files are on the short device.
    let looked = std::cell::RefCell::new(Vec::new());
    let elsewhere = |path: &std::path::Path| {
        looked.borrow_mut().push(path.to_path_buf());
        Some(device + 1)
    };
    assert!(holdings(&checkpoint, Some(&hold), &short, elsewhere).is_empty());
    assert_eq!(*looked.borrow(), vec![checkpoint.clone(), hold.clone()]);
    // Only the part on the short filesystem is walked.
    let split = |path: &std::path::Path| Some(if path == hold { device } else { device + 1 });
    let walked = holdings(&checkpoint, Some(&hold), &short, split);
    assert_eq!(walked, checkpoint_bytes(&hold, None));
    // A filesystem that needs nothing more is not walked either.
    let met = BTreeMap::from([(device, 0)]);
    assert!(holdings(&checkpoint, Some(&hold), &met, real).is_empty());
}

// ---------------------------------------------------------------- the engine

const SIZE: u64 = 1_000_000;

fn pause_request() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn node(managed: bool) -> FakeNode {
    FakeNode::with(
        TemplateHooks {
            after_restore: true,
            ..TemplateHooks::default()
        },
        |settings| settings.managed = managed,
    )
}

/// A sandbox paused on a checkpoint that holds `bytes` more, with the archive target `target`.
fn paused(node: &FakeNode, target: Option<&str>, bytes: usize) -> SandboxId {
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            StartOptions {
                archive_target: target.map(str::to_owned),
                ..StartOptions::default()
            },
        )
        .unwrap();
    node.engine().pause(id, pause_request()).unwrap();
    fill(&checkpoint_of(node, id), bytes);
    // The next pause is warmer.
    node.clock.advance(1_000);
    id
}

fn checkpoint_of(node: &FakeNode, id: SandboxId) -> PathBuf {
    let row = node.engine().get(id).unwrap();
    PathBuf::from(&row.entry().record.snapshot.as_ref().unwrap().directory)
}

fn fill(directory: &std::path::Path, bytes: usize) {
    fs::write(directory.join("relief-fill"), vec![7u8; bytes]).unwrap();
}

/// The disk reads `used` of a million bytes.
fn read_at(node: &FakeNode, used: u64) {
    node.disk.set(SIZE, SIZE - used);
}

fn state(node: &FakeNode, id: SandboxId) -> NodeState {
    node.engine().get(id).unwrap().state()
}

#[test]
fn free_disk_is_what_the_node_may_still_write() {
    let node = node(true);
    read_at(&node, 600_000);
    let free = SIZE - 600_000;
    assert_eq!(
        node.engine().free_disk(),
        Some(FreeDisk {
            sandbox_bytes: free,
            artifact_bytes: free,
        })
    );
}

#[test]
fn a_pause_that_archives_nowhere_is_deleted_coldest_first_with_its_checkpoint() {
    let node = node(true);
    let coldest = paused(&node, Some("none"), 300_000);
    let warmer = paused(&node, Some("none"), 300_000);
    let checkpoint = checkpoint_of(&node, coldest);
    let artifact = node.engine().get(coldest).unwrap().checkpoint().unwrap();
    read_at(&node, 970_000);
    let report = node.engine().relieve_disk();
    assert_eq!(report.short, 1);
    assert_eq!(report.paused_deleted, 1, "{report:?}");
    assert!(report.paused_deleted_bytes >= 300_000);
    let row = node.engine().get(coldest).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(row.end_reason(), Some(DISK_PRESSURE));
    assert!(!checkpoint.exists(), "its files went at once");
    let record = node
        .engine()
        .store()
        .node()
        .read(|view| view.artifact(&artifact))
        .unwrap();
    assert!(record.is_none(), "its record went at once");
    assert_eq!(state(&node, warmer), NodeState::Paused);
}

#[test]
fn only_a_pause_whose_target_is_an_explicit_none_is_deleted() {
    let node = node(true);
    let unset = paused(&node, None, 300_000);
    let origin = paused(&node, Some("origin-a"), 300_000);
    read_at(&node, 990_000);
    let report = node.engine().relieve_disk();
    assert_eq!(report.paused_deleted, 0, "{report:?}");
    assert_eq!(state(&node, unset), NodeState::Paused);
    assert_eq!(state(&node, origin), NodeState::Paused);
}

#[test]
fn a_checkpoint_another_row_started_from_is_kept() {
    let node = node(true);
    let id = paused(&node, Some("none"), 300_000);
    let artifact = node.engine().get(id).unwrap().checkpoint().unwrap();
    let mut request = node.boot_request(sandbox());
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    node.engine().create(request).unwrap();
    read_at(&node, 990_000);
    let report = node.engine().relieve_disk();
    assert_eq!(report.paused_deleted, 0, "{report:?}");
    assert_eq!(state(&node, id), NodeState::Paused);
}

#[test]
fn a_delayed_archive_is_brought_forward_and_no_pause_is_deleted_for_what_it_covers() {
    let node = node(true);
    let deletable = paused(&node, Some("none"), 300_000);
    let archived = sandbox();
    node.engine().create(node.boot_request(archived)).unwrap();
    node.engine()
        .pause_archived(
            archived,
            pause_request(),
            Some(ArchivePlan {
                owner: ArchiveOwner::Node,
                delay_secs: 3_600,
            }),
        )
        .unwrap();
    fill(&checkpoint_of(&node, archived), 300_000);
    read_at(&node, 970_000);
    let report = node.engine().relieve_disk();
    assert_eq!(report.archived_early, 1, "{report:?}");
    assert_eq!(report.paused_deleted, 0);
    assert_eq!(state(&node, deletable), NodeState::Paused);
    // The archive is due now: the next pass of the archives starts it.
    let core = &node.engine().core;
    assert_eq!(
        crate::entry::archive::archive_standings(core, core.now_ms())
            .unwrap()
            .get(&archived),
        Some(&super::ArchiveStanding::UnderWay)
    );
}

/// Frozen stock built and paused on a checkpoint that holds `bytes` more.
fn stock(node: &FakeNode, bytes: usize) -> SandboxId {
    let stock = sandbox();
    node.engine()
        .build_frozen(crate::entry::warm::warm_request(
            node.boot_request(stock),
            "frozen:sha256:0000000000000000000000000000000000000000000000000000000000000009",
        ))
        .unwrap();
    node.engine().run_chores();
    assert_eq!(state(node, stock), NodeState::Paused);
    fill(&checkpoint_of(node, stock), bytes);
    node.clock.advance(1_000);
    stock
}

fn listed(node: &FakeNode, id: SandboxId) -> bool {
    node.engine()
        .core
        .stock
        .list()
        .iter()
        .any(|view| view.sandbox_id == id)
}

#[test]
fn a_standalone_node_deletes_no_frozen_stock_and_no_tenant_s_pause() {
    let node = node(false);
    let tenant = paused(&node, Some("none"), 300_000);
    let stock = stock(&node, 100_000);
    let checkpoints = [checkpoint_of(&node, tenant), checkpoint_of(&node, stock)];
    read_at(&node, 990_000);
    let report = node.engine().relieve_disk();
    assert_eq!(report.short, 1);
    assert_eq!(
        (report.stock_deleted, report.paused_deleted),
        (0, 0),
        "{report:?}"
    );
    assert_eq!(state(&node, stock), NodeState::Paused);
    assert_eq!(state(&node, tenant), NodeState::Paused);
    for checkpoint in &checkpoints {
        assert!(checkpoint.join("relief-fill").exists());
    }
    assert!(listed(&node, stock), "the warm index still lists the stock");
}

#[test]
fn frozen_stock_goes_before_a_tenants_checkpoint_and_a_standalone_node_keeps_both() {
    let managed = node(true);
    let tenant = paused(&managed, Some("none"), 300_000);
    let frozen = stock(&managed, 300_000);
    read_at(&managed, 970_000);
    let report = managed.engine().relieve_disk();
    assert_eq!(
        (report.stock_deleted, report.paused_deleted),
        (1, 1),
        "{report:?}"
    );
    let row = managed.engine().get(frozen).unwrap();
    assert_eq!(row.state(), NodeState::Ended);
    assert_eq!(row.end_reason(), Some(DISK_PRESSURE));
    assert!(!listed(&managed, frozen), "the warm index forgot the stock");
    assert_eq!(state(&managed, tenant), NodeState::Paused);

    let standalone = node(false);
    let tenant = paused(&standalone, Some("none"), 300_000);
    let frozen = stock(&standalone, 300_000);
    read_at(&standalone, 970_000);
    let report = standalone.engine().relieve_disk();
    assert_eq!(report.paused_deleted, 0, "{report:?}");
    assert_eq!(state(&standalone, frozen), NodeState::Paused);
    assert_eq!(state(&standalone, tenant), NodeState::Paused);
}

#[test]
fn frozen_stock_another_row_started_from_is_kept() {
    let node = node(true);
    let stock = stock(&node, 300_000);
    let artifact = node.engine().get(stock).unwrap().checkpoint().unwrap();
    // A live row that started from the stock's checkpoint.
    let other = sandbox();
    node.engine().create(node.boot_request(other)).unwrap();
    let core = &node.engine().core;
    let mut draft = core.row(&other).unwrap().to_draft();
    draft.record.start.checkpoint = Some(artifact);
    core.commit(
        &agentrun_identity::OperationId::new_create(),
        agentrun_node_store::WriterUse::Step,
        other,
        Some(draft),
        &[],
        None,
    )
    .unwrap();
    read_at(&node, 990_000);
    let report = node.engine().relieve_disk();
    assert_eq!(
        (report.stock_deleted, report.paused_deleted),
        (0, 0),
        "{report:?}"
    );
    assert_eq!(state(&node, stock), NodeState::Paused);
    assert!(listed(&node, stock));
}

#[test]
fn a_relieved_checkpoint_loses_its_record_before_its_files() {
    use std::os::unix::fs::PermissionsExt;
    let node = node(true);
    let id = paused(&node, Some("none"), 300_000);
    let checkpoint = checkpoint_of(&node, id);
    let artifact = node.engine().get(id).unwrap().checkpoint().unwrap();
    // A directory whose entries cannot be unlinked fails the removal of its files.
    fs::set_permissions(&checkpoint, fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(checkpoint.join("probe"), b"x").is_ok() {
        // A privileged user writes through the mode: the failure cannot be staged.
        fs::set_permissions(&checkpoint, fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    read_at(&node, 970_000);
    let report = node.engine().relieve_disk();
    fs::set_permissions(&checkpoint, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(report.paused_deleted, 1, "{report:?}");
    assert_eq!(report.paused_deleted_bytes, 0, "nothing was freed");
    assert_eq!(state(&node, id), NodeState::Ended);
    let record = node
        .engine()
        .store()
        .node()
        .read(|view| view.artifact(&artifact))
        .unwrap();
    assert!(record.is_none(), "the record went first");
    assert!(checkpoint.exists(), "the files stayed");
    // The files belong to no record: the sweep of unclaimed checkpoints takes them.
    read_at(&node, 0);
    let report = node.engine().sweep();
    assert!(report.orphans_removed >= 1, "{report:?}");
    assert!(!checkpoint.exists());
}

#[test]
fn the_sweep_evicts_a_young_kept_copy_at_eighty_eight_and_deletes_a_pause_at_ninety_seven() {
    let node = node(true);
    let deletable = paused(&node, Some("none"), 300_000);
    // A committed archive leaves its checkpoint as a young kept copy.
    let archived = sandbox();
    node.engine().create(node.boot_request(archived)).unwrap();
    node.engine()
        .pause(
            archived,
            PauseRequest {
                archived: true,
                ..pause_request()
            },
        )
        .unwrap();
    let artifact = node.engine().get(archived).unwrap().checkpoint().unwrap();
    for _ in 0..8 {
        let engine = node.engine();
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(state(&node, archived), NodeState::Ended);
    let kept = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    fill(std::path::Path::new(&kept.directory), 50_000);

    read_at(&node, 880_000);
    let report = node.engine().sweep();
    assert_eq!(report.relief.kept_evicted, 1, "{:?}", report.relief);
    assert_eq!(report.relief.paused_deleted, 0);
    assert!(!std::path::Path::new(&kept.directory).exists());
    assert_eq!(state(&node, deletable), NodeState::Paused);

    read_at(&node, 970_000);
    let report = node.engine().sweep();
    assert_eq!(report.relief.paused_deleted, 1, "{:?}", report.relief);
    assert_eq!(state(&node, deletable), NodeState::Ended);
}

#[test]
fn the_sweep_of_a_standalone_node_at_ninety_nine_deletes_nothing() {
    let node = node(false);
    let id = paused(&node, Some("none"), 300_000);
    read_at(&node, 990_000);
    let report = node.engine().sweep();
    assert_eq!(report.relief.short, 1);
    assert_eq!(report.relief.paused_deleted, 0, "{:?}", report.relief);
    assert_eq!(state(&node, id), NodeState::Paused);
}

/// A sandbox archived and ended, whose committed archive left a kept copy holding `bytes` more:
/// the sandbox and the kept copy's directory.
fn kept_copy(node: &FakeNode, bytes: usize) -> (SandboxId, PathBuf) {
    let archived = sandbox();
    node.engine().create(node.boot_request(archived)).unwrap();
    node.engine()
        .pause(
            archived,
            PauseRequest {
                archived: true,
                ..pause_request()
            },
        )
        .unwrap();
    let artifact = node.engine().get(archived).unwrap().checkpoint().unwrap();
    for _ in 0..8 {
        let engine = node.engine();
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(state(node, archived), NodeState::Ended);
    let kept = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    let directory = PathBuf::from(&kept.directory);
    fill(&directory, bytes);
    (archived, directory)
}

#[test]
fn a_kept_copy_under_an_unarchive_is_not_evicted() {
    let node = node(true);
    let (archived, directory) = kept_copy(&node, 50_000);
    read_at(&node, 880_000);
    // An unarchive holds the sandbox's lock while it restores from the copy.
    let lock = node.engine().core.locks.try_acquire(archived).unwrap();
    let report = node.engine().relieve_disk();
    assert_eq!(report.kept_evicted, 0, "{report:?}");
    assert!(directory.exists());
    drop(lock);
    // An attempt in flight keeps it too.
    let attempt = node.engine().core.attempts.enter(
        archived,
        crate::Starts::Another(None),
        std::time::Instant::now() + std::time::Duration::from_secs(60),
    );
    let report = node.engine().relieve_disk();
    assert_eq!(report.kept_evicted, 0, "{report:?}");
    assert!(directory.exists());
    drop(attempt);
    // Released, the next pass evicts it.
    let report = node.engine().relieve_disk();
    assert_eq!(report.kept_evicted, 1, "{report:?}");
    assert!(!directory.exists());
}

#[test]
fn a_store_of_disk_versions_counts_each_file_once_and_none_that_another_sandbox_links() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("deltas/versions/s1");
    let hold = dir.path().join("deltas/holds/c1");
    let other = dir.path().join("deltas/versions/s2");
    for path in [&store, &hold, &other] {
        fs::create_dir_all(path).unwrap();
    }
    fs::write(store.join("records"), vec![1u8; 4_000]).unwrap();
    // A sealed file that the store and the sandbox's hold link: both go with the sandbox.
    fs::write(store.join("sealed"), vec![2u8; 40_000]).unwrap();
    fs::hard_link(store.join("sealed"), hold.join("sealed")).unwrap();
    // One that the store of a clone links too stays when this sandbox goes.
    fs::write(store.join("shared"), vec![3u8; 70_000]).unwrap();
    fs::hard_link(store.join("shared"), hold.join("shared")).unwrap();
    fs::hard_link(store.join("shared"), other.join("shared")).unwrap();
    let allocated = |name: &str| fs::metadata(store.join(name)).unwrap().blocks() * 512;
    let device = fs::metadata(&store).unwrap().dev();
    // The hold alone weighs nothing: every file of it has another name.
    let mut bytes = checkpoint_bytes(&hold, None);
    assert!(bytes.is_empty());
    super::add_store(&store, &mut bytes);
    assert_eq!(
        bytes,
        BTreeMap::from([(device, allocated("records") + allocated("sealed"))])
    );
}

#[test]
fn a_pause_with_disk_versions_weighs_them_and_they_end_with_it() {
    use crate::testing::{live_mounts, mounted, scratch_disk};
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::local_with_mounts_tuned(adapter as _, |settings| settings.managed = true);
    let engine = node.engine();
    let id = sandbox();
    let mut fields = scratch_disk("work").fields().clone();
    let agentrun_mounts::Source::Ephemeral(spec) = &mut fields.source else {
        unreachable!("a scratch disk")
    };
    spec.keeps_versions = true;
    let mut options = mounted(vec![agentrun_mounts::Declaration::new(fields).unwrap()]);
    options.archive_target = Some("none".to_owned());
    engine
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    // Three versions, each with a megabyte that the guest wrote before it.
    for round in 0..3u8 {
        // The compaction that the take before asked for exchanges the files under this lock.
        let lock = (engine.core.lock(id, crate::engine::Access::Mutate)).unwrap();
        let disk = engine.core.running_disk(id).unwrap();
        agentrun_chains::capture::ensure_parent_index(&disk.drive).unwrap();
        let mut writer = agentrun_cow::CowEngine::open(
            disk.drive.link(),
            agentrun_cow::EngineOptions::default(),
        )
        .unwrap();
        writer
            .write(u64::from(round) << 20, &vec![round + 1; 1 << 20])
            .unwrap();
        drop(writer);
        drop(lock);
        let take = crate::TakeVersion {
            mutation: mutation(),
            labels: BTreeMap::new(),
            keep: false,
            durable: false,
            expires_after_secs: None,
            root: false,
        };
        engine.take_disk_version(id, take).unwrap();
    }
    let store = engine.store_dir(id).unwrap();
    engine.pause(id, pause_request()).unwrap();
    // The relief passes a sandbox by while a compaction holds its lock.
    crate::entry::disk_versions::tests::wait_for_compactions(&node);
    let mut weighed = BTreeMap::new();
    super::add_store(&store, &mut weighed);
    let versions: u64 = weighed.values().sum();
    assert!(versions >= 3 << 20, "{versions}");

    read_at(&node, 970_000);
    let report = engine.relieve_disk();
    assert_eq!(report.paused_deleted, 1, "{report:?}");
    // What came back is the checkpoint and the versions.
    assert!(
        report.paused_deleted_bytes >= versions,
        "{} of {versions}",
        report.paused_deleted_bytes
    );
    let row = engine.get(id).unwrap();
    assert_eq!(row.end_reason(), Some(DISK_PRESSURE));
    assert!(!store.exists());
}

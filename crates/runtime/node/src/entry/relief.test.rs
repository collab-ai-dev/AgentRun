#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use agentrun_identity::SandboxId;
use agentrun_node_store::NodeState;

use super::{
    ARCHIVES_FORWARD_PER_PASS, DELETIONS_PER_PASS, DISK_PRESSURE, Pause, Standing,
    checkpoint_bytes, plan,
};
use crate::subsystems::TemplateHooks;
use crate::testing::{FakeNode, mutation, sandbox};
use crate::{ArchiveOwner, ArchivePlan, PauseRequest, StartOptions};

// ---------------------------------------------------------------- the plan

fn pause(at: i64, device: u64, bytes: u64, standing: Standing) -> Pause {
    Pause {
        sandbox: sandbox(),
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
fn a_standalone_node_deletes_no_tenant_s_pause_and_frozen_stock_goes_first_on_any_node() {
    let tenant = pause(1, 1, 100, Standing::Deletable);
    let stock = pause(9, 1, 100, Standing::FrozenStock);
    let pauses = [tenant.clone(), stock.clone()];
    let standalone = plan(short(1, 500), &pauses, false);
    assert_eq!(standalone.delete, vec![stock.sandbox]);
    // On a managed node too the stock goes before a colder tenant's pause.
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
        checkpoint_bytes(&checkpoint),
        BTreeMap::from([(device, expected)])
    );
    assert!(checkpoint_bytes(&dir.path().join("gone")).is_empty());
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
        super::archive_standing(core, &archived, core.now_ms()).unwrap(),
        Some(super::ArchiveStanding::UnderWay)
    );
}

#[test]
fn a_standalone_node_deletes_frozen_stock_and_no_tenant_s_pause() {
    let node = node(false);
    let tenant = paused(&node, Some("none"), 300_000);
    let stock = sandbox();
    node.engine()
        .build_frozen(crate::entry::warm::warm_request(
            node.boot_request(stock),
            "frozen:sha256:0000000000000000000000000000000000000000000000000000000000000009",
        ))
        .unwrap();
    node.engine().run_chores();
    fill(&checkpoint_of(&node, stock), 100_000);
    read_at(&node, 990_000);
    let report = node.engine().relieve_disk();
    assert_eq!(
        (report.stock_deleted, report.paused_deleted),
        (1, 1),
        "{report:?}"
    );
    assert_eq!(state(&node, stock), NodeState::Ended);
    assert_eq!(state(&node, tenant), NodeState::Paused);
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

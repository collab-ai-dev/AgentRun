#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use agentrun_error::{Disposition, ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{ArtifactId, SandboxId};
use agentrun_net::AdmissionPhase;
use agentrun_node_store::{NodeState, RowChange, RowObserver};

use super::admission_of;
use crate::subsystems::TemplateHooks;
use crate::testing::{
    FakeFault, FakeNetwork, FakeNode, live_mount, live_mounts, mounted, mutation, networked,
    sandbox,
};
use crate::{EngineError, PauseRequest, TakeRequest};

const DIGEST: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000001";
const OTHER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000002";

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

fn phase(node: &FakeNode, id: SandboxId) -> Option<AdmissionPhase> {
    admission_of(&node.engine().core, &id)
        .unwrap()
        .map(|(phase, _, _, _)| phase)
}

#[test]
fn a_create_under_a_network_opens_an_admission_and_its_kill_retires_it_and_removes_its_record() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    let open = node.network.open_of(id);
    assert_eq!(open.len(), 1);
    let admission = &open[0];
    assert_eq!(
        admission.mark & 0x8000_0000,
        0x8000_0000,
        "the top bit is set"
    );
    assert_eq!(admission.epoch, 1);
    assert_eq!(admission.admission, 1);
    assert_eq!(admission.policy_digest, DIGEST);
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Open));
    node.engine().kill(id, mutation()).unwrap();
    assert!(node.network.open_of(id).is_empty());
    assert_eq!(
        *node.network.retired.lock(),
        vec![(admission.epoch, admission.mark)]
    );
    assert_eq!(
        phase(&node, id),
        None,
        "no admission opens over an ended run's: its record goes with the run"
    );
}

#[test]
fn a_kill_of_a_paused_run_removes_the_record_its_pause_retired() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    node.engine().pause(id, pause()).unwrap();
    assert_eq!(
        phase(&node, id),
        Some(AdmissionPhase::Retired),
        "a resume's admission replaces the record"
    );
    node.engine().kill(id, mutation()).unwrap();
    assert_eq!(phase(&node, id), None);
    assert_eq!(node.network.retired.lock().len(), 1, "nothing is cut twice");
}

#[test]
fn a_kill_whose_cut_is_refused_keeps_the_record_closing_and_a_restart_finishes_it() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    node.network
        .refuse_cut
        .store(true, std::sync::atomic::Ordering::SeqCst);
    node.engine().kill(id, mutation()).unwrap();
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Closing));
    node.network
        .refuse_cut
        .store(false, std::sync::atomic::Ordering::SeqCst);
    super::reconcile_admissions(&node.engine().core);
    assert_eq!(
        phase(&node, id),
        None,
        "cut, and removed with its run ended"
    );
    assert_eq!(node.network.retired.lock().len(), 1);
}

#[test]
fn a_restart_removes_the_retired_record_of_a_run_that_ended() {
    let node = FakeNode::new();
    let ended = sandbox();
    let paused = sandbox();
    for id in [ended, paused] {
        node.engine()
            .create_with_options(node.boot_request(id), networked(DIGEST))
            .unwrap();
    }
    node.engine().pause(paused, pause()).unwrap();
    // A record an earlier process left retired beside a row that ended.
    let core = &node.engine().core;
    let operation = agentrun_identity::OperationId::new_create();
    assert!(super::close_admission(core, &operation, ended).unwrap());
    node.engine().kill(ended, mutation()).unwrap();
    let (_, left) = super::standing(core, &paused).unwrap().unwrap();
    super::record_admission(
        core,
        &operation,
        &crate::subsystems::EgressAdmission {
            sandbox: ended,
            ..left
        },
        AdmissionPhase::Retired,
    )
    .unwrap();
    assert_eq!(phase(&node, ended), Some(AdmissionPhase::Retired));
    super::reconcile_admissions(core);
    assert_eq!(phase(&node, ended), None);
    assert_eq!(
        phase(&node, paused),
        Some(AdmissionPhase::Retired),
        "a paused run keeps the record its resume replaces"
    );
}

#[test]
fn a_create_with_no_network_admits_nothing() {
    let node = FakeNode::new();
    let id = node.create();
    assert!(node.network.open_of(id).is_empty());
    assert_eq!(phase(&node, id), None);
}

#[test]
fn marks_are_reserved_before_they_are_handed_out_and_never_repeat_after_a_restart() {
    let mut node = FakeNode::new();
    let mut marks = Vec::new();
    for _ in 0..3 {
        let id = sandbox();
        node.engine()
            .create_with_options(node.boot_request(id), networked(DIGEST))
            .unwrap();
        marks.push(node.network.open_of(id)[0].mark);
    }
    marks.sort_unstable();
    marks.dedup();
    assert_eq!(marks.len(), 3, "each admission has its own mark");
    let stored = node.engine().store().shards()[0]
        .read(|view| view.marks())
        .unwrap()
        .unwrap();
    assert!(
        stored.high_water >= 3,
        "the block was reserved before its marks"
    );
    node.restart();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    let after = node.network.open_of(id)[0].mark & 0x7fff_ffff;
    assert!(
        u64::from(after) > stored.high_water,
        "a successor burns the reserved block"
    );
}

#[test]
fn a_pause_closes_the_admission_and_a_resume_opens_another_mark() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    let before = node.network.open_of(id)[0].clone();
    node.engine().pause(id, pause()).unwrap();
    assert!(
        node.network.open_of(id).is_empty(),
        "no packet passes while paused"
    );
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Retired));
    node.engine().resume(id, mutation()).unwrap();
    let after = node.network.open_of(id);
    assert_eq!(after.len(), 1);
    assert_ne!(
        after[0].mark, before.mark,
        "another admission, another mark"
    );
    assert_eq!(after[0].policy_digest, DIGEST);
}

#[test]
fn a_pause_whose_capture_fails_admits_the_run_again() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    let before = node.network.open_of(id)[0].mark;
    node.host.inject(FakeFault::CaptureFails(
        agentrun_error::Disposition::NotApplied,
    ));
    assert!(node.engine().pause(id, pause()).is_err());
    let after = node.network.open_of(id);
    assert_eq!(after.len(), 1);
    assert_ne!(after[0].mark, before);
    assert_eq!(after[0].admission, 2, "the second admission of the run");
}

#[test]
fn a_restart_restates_the_open_admissions_of_the_runs_it_holds() {
    let mut node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    let ended = sandbox();
    node.engine()
        .create_with_options(node.boot_request(ended), networked(DIGEST))
        .unwrap();
    node.engine().kill(ended, mutation()).unwrap();
    let told = node.network.admitted.lock().len();
    node.restart();
    let admitted = node.network.admitted.lock().clone();
    assert_eq!(
        admitted.len(),
        told + 1,
        "the running sandbox's admission alone"
    );
    let restated = admitted.last().unwrap();
    assert_eq!(restated.sandbox, id);
    assert_eq!(
        restated.group,
        Some(crate::testing::PLACED_IN),
        "in the group its record names"
    );
}

#[test]
fn a_start_that_fails_leaves_no_admission_open() {
    let node = FakeNode::new();
    node.host.inject(FakeFault::GuestSilent);
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.budget = std::time::Duration::from_millis(200);
    assert!(
        node.engine()
            .create_with_options(request, networked(DIGEST))
            .is_err()
    );
    assert!(node.network.open_of(id).is_empty());
}

fn take(operation: agentrun_identity::OperationId, key: &str) -> TakeRequest {
    TakeRequest {
        operation_id: operation,
        target_instance: None,
        tenant: crate::testing::tenant(),
        key: key.to_owned(),
        offered: None,
        budget: std::time::Duration::from_secs(5),
        lifecycle: crate::LifecyclePolicy::default(),
        labels: std::collections::BTreeMap::new(),
        metadata: std::collections::BTreeMap::new(),
        restart_application: false,
    }
}

#[test]
fn stock_withholds_egress_and_its_take_opens_an_admission() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .build_warm_with(
            crate::WarmBuildRequest {
                create: node.boot_request(id),
                key: "k-withheld".to_owned(),
                network_open: false,
            },
            networked(DIGEST),
        )
        .unwrap();
    assert!(node.network.open_of(id).is_empty(), "egress is withheld");
    assert_eq!(phase(&node, id), None, "and no admission is recorded");
    let generation = node.engine().get(id).unwrap().generation().0;
    assert_eq!(
        *node.network.bound.lock(),
        vec![(id, generation, DIGEST.to_owned())],
        "the stock is bound to its create's policy all the same"
    );
    node.engine()
        .take_with(
            take(agentrun_identity::OperationId::new_create(), "k-withheld"),
            networked(DIGEST),
        )
        .unwrap();
    assert_eq!(node.network.open_of(id).len(), 1);
}

#[test]
fn a_restart_binds_stock_whose_egress_is_withheld_again() {
    let mut node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .build_warm_with(
            crate::WarmBuildRequest {
                create: node.boot_request(id),
                key: "k-restart".to_owned(),
                network_open: false,
            },
            networked(DIGEST),
        )
        .unwrap();
    let generation = node.engine().get(id).unwrap().generation().0;
    node.restart();
    assert_eq!(
        *node.network.bound.lock(),
        vec![
            (id, generation, DIGEST.to_owned()),
            (id, generation, DIGEST.to_owned())
        ],
        "the policy table is sealed to no binding at a start: the stock's is made again"
    );
    assert!(
        node.network.open_of(id).is_empty(),
        "and admitted to nothing"
    );
}

#[test]
fn stock_whose_binding_the_kernel_refuses_is_not_built() {
    let node = FakeNode::new();
    node.network
        .refuse_bind
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = sandbox();
    let refused = node.engine().build_warm_with(
        crate::WarmBuildRequest {
            create: node.boot_request(id),
            key: "k-refused".to_owned(),
            network_open: false,
        },
        networked(DIGEST),
    );
    assert!(refused.is_err());
    assert!(node.engine().warm_index().list().is_empty());
    assert_eq!(phase(&node, id), None);
}

#[test]
fn stock_under_its_own_network_is_bound_by_its_admission_alone() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .build_warm_with(
            crate::WarmBuildRequest {
                create: node.boot_request(id),
                key: "k-own".to_owned(),
                network_open: true,
            },
            networked(DIGEST),
        )
        .unwrap();
    assert_eq!(node.network.open_of(id).len(), 1);
    assert!(node.network.bound.lock().is_empty());
}

#[test]
fn a_take_under_the_stocks_digest_keeps_its_admission_and_another_opens_a_new_one() {
    let node = FakeNode::new();
    let kept = sandbox();
    let replaced = sandbox();
    for id in [kept, replaced] {
        node.engine()
            .build_warm_with(
                crate::WarmBuildRequest {
                    create: node.boot_request(id),
                    key: "k-open".to_owned(),
                    network_open: true,
                },
                networked(DIGEST),
            )
            .unwrap();
    }
    let marks: Vec<u32> = [kept, replaced]
        .iter()
        .map(|id| node.network.open_of(*id)[0].mark)
        .collect();
    let first = node
        .engine()
        .take_with(
            take(agentrun_identity::OperationId::new_create(), "k-open"),
            networked(DIGEST),
        )
        .unwrap();
    let id = first.sandbox.sandbox_id();
    let index = usize::from(id == replaced);
    assert_eq!(
        node.network.open_of(id)[0].mark,
        marks[index],
        "the same digest keeps the stock's flows"
    );
    let second = node
        .engine()
        .take_with(
            take(agentrun_identity::OperationId::new_create(), "k-open"),
            networked(OTHER),
        )
        .unwrap();
    let other = second.sandbox.sandbox_id();
    let open = node.network.open_of(other);
    assert_eq!(open.len(), 1);
    assert_ne!(open[0].mark, marks[1 - index]);
    assert_eq!(open[0].policy_digest, OTHER);
}

#[test]
fn a_refused_open_fails_the_create_and_closes_its_admission() {
    use agentrun_error::ErrorExt as _;
    let node = FakeNode::new();
    node.network
        .refuse_admit
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = sandbox();
    let refused = node
        .engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap_err();
    assert_eq!(
        refused.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::NetworkUnavailable)
    );
    assert!(node.network.open_of(id).is_empty());
    assert_eq!(
        phase(&node, id),
        None,
        "closed, and removed with the start that left no run"
    );
    // The kernel admits again: so does the node.
    node.network
        .refuse_admit
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let again = sandbox();
    node.engine()
        .create_with_options(node.boot_request(again), networked(DIGEST))
        .unwrap();
    assert_eq!(phase(&node, again), Some(AdmissionPhase::Open));
}

/// A sandbox under a network and a checkpoint of it.
fn captured(node: &FakeNode) -> (SandboxId, ArtifactId) {
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    let request = crate::SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    let taken = node.engine().snapshot(id, request).unwrap();
    (id, taken.artifact_id)
}

/// A restored guest sends its first packet before anybody could open a gate for it, so the gates
/// are open before its VM is there. A refusal is the start's and costs no VM.
#[test]
fn a_restored_guest_has_its_network_before_its_vm() {
    let node = FakeNode::new();
    let (_, artifact_id) = captured(&node);
    let restore = |id| {
        let mut request = node.boot_request(id);
        request.source = crate::StartSource::Checkpoint { artifact_id };
        node.engine()
            .create_with_options(request, networked(DIGEST))
    };
    let journal = &node.host.journal;
    journal.take();
    let id = sandbox();
    restore(id).unwrap();
    assert_eq!(
        journal.take(),
        ["network: admit", "restore", "resume_restored"]
    );
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Open));

    node.network
        .refuse_admit
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let refused = sandbox();
    restore(refused).unwrap_err();
    assert!(!journal.take().contains(&"restore"));
    assert_eq!(phase(&node, refused), None);
}

/// Each commit of a row, with the admissions of its sandbox that were open at it.
struct SeenCommits {
    network: Arc<FakeNetwork>,
    commits: parking_lot::Mutex<Vec<(SandboxId, NodeState, usize)>>,
}

impl SeenCommits {
    fn last_of(&self, sandbox: SandboxId) -> Option<(NodeState, usize)> {
        let seen = self.commits.lock();
        let last = seen.iter().rev().find(|(of, ..)| *of == sandbox)?;
        Some((last.1, last.2))
    }
}

impl RowObserver for SeenCommits {
    fn committed(&self, change: &RowChange) {
        if let Some(after) = &change.after {
            let open = self.network.open_of(change.sandbox_id).len();
            self.commits
                .lock()
                .push((change.sandbox_id, after.state, open));
        }
    }
}

/// Whoever watches the rows gives a run's slot back when its row ends or pauses, so the gates are
/// closed by then: another run on that slot would stand behind them. A run in doubt keeps its
/// slot, and has no network either.
#[test]
fn a_failed_start_closes_its_admission_before_its_row_says_so() {
    for (disposition, ended) in [
        (Disposition::NotApplied, NodeState::Ended),
        (Disposition::Indeterminate, NodeState::Quarantined),
    ] {
        let node = FakeNode::new();
        let (paused, artifact_id) = captured(&node);
        let restored = sandbox();
        let seen = Arc::new(SeenCommits {
            network: Arc::clone(&node.network),
            commits: parking_lot::Mutex::default(),
        });
        let store = &node.engine().core.store;
        store.observe(Arc::clone(&seen) as Arc<dyn RowObserver>);
        node.host.inject(FakeFault::RestoreFails(disposition));
        let mut request = node.boot_request(restored);
        request.source = crate::StartSource::Checkpoint { artifact_id };
        node.engine()
            .create_with_options(request, networked(DIGEST))
            .unwrap_err();
        assert_eq!(seen.last_of(restored), Some((ended, 0)), "{disposition:?}");

        node.engine().pause(paused, pause()).unwrap();
        node.host.inject(FakeFault::RestoreFails(disposition));
        node.engine().resume(paused, mutation()).unwrap_err();
        let back = match ended {
            NodeState::Ended => NodeState::Paused,
            other => other,
        };
        assert_eq!(seen.last_of(paused), Some((back, 0)), "{disposition:?}");
    }
}

#[test]
fn an_admission_the_store_refuses_leaves_no_place_taken() {
    let node = FakeNode::new();
    let engine = node.engine();
    let beside = |statements: &str| {
        for shard in engine.store().shards() {
            agentrun_node_store::testkit::run_beside(shard.path(), statements).unwrap();
        }
    };
    beside(
        "CREATE TRIGGER no_admission BEFORE INSERT ON native_admissions
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    );
    engine
        .create_with_options(node.boot_request(sandbox()), networked(DIGEST))
        .unwrap_err();
    assert!(node.network.places.lock().is_empty());
    assert!(node.network.admitted.lock().is_empty());
    beside("DROP TRIGGER no_admission;");
    engine
        .create_with_options(node.boot_request(sandbox()), networked(DIGEST))
        .unwrap();
    assert_eq!(node.network.places.lock().len(), 1);
}

#[test]
fn a_refused_cut_stays_closing_until_the_next_close_finishes_it() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    node.network
        .refuse_cut
        .store(true, std::sync::atomic::Ordering::SeqCst);
    node.engine().pause(id, pause()).unwrap();
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Closing));
    // An open meanwhile is refused: the previous admission is still closing.
    let core = &node.engine().core;
    let operation = agentrun_identity::OperationId::new_create();
    let binding = crate::NetworkBinding {
        policy_digest: DIGEST.to_owned(),
        stated: None,
    };
    assert!(super::open_admission(core, &operation, id, 1, &binding, &[], None).is_err());
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Closing));
    // The next close finishes it.
    node.network
        .refuse_cut
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(super::close_admission(core, &operation, id).unwrap());
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Retired));
    assert!(node.network.open_of(id).is_empty());
}

#[test]
fn a_start_with_a_nic_claims_a_pooled_process_and_its_slot_before_it_lends() {
    use agentrun_vmm_ir::{MacAddress, Nic};
    let node = FakeNode::new();
    let core = &node.engine().core;
    let id = sandbox();
    let operation = agentrun_identity::OperationId::new_create();
    let mut spec = agentrun_vmm_ir::test_support::linux_spec("/tmp/claim").unwrap();
    // A VM with no NIC claims nothing.
    node.host.stock_pooled(&[11, 12]);
    assert!(super::claim_pooled(core, &operation, id, 3, &spec).is_none());
    assert!(node.host.pooled_claims().is_empty());

    spec.nics = vec![Nic {
        mac: MacAddress::new([0x02, 0, 0, 0, 0, 7]).unwrap(),
        queue_pairs: 1,
        link: None,
    }];
    // The run takes the process's slot: the start holds the process.
    let claimed = super::claim_pooled(core, &operation, id, 3, &spec).unwrap();
    let [(token, backend_id)] = node.host.pooled_claims()[..] else {
        panic!("one claim");
    };
    assert_eq!(token, 11);
    assert_eq!(claimed.id(), Some(backend_id));
    assert_eq!(*node.network.pooled_takes.lock(), [(id, 3, 11)]);
    // The slot counts the process from the claim: it holds the slot's queue before any launch.
    assert_eq!(*node.network.launched.lock(), [(id, 3, backend_id)]);
    // A start that does not run gives the process back, and the slot hears that it ended.
    assert!(node.network.exited.lock().is_empty());
    drop(claimed);
    assert_eq!(node.host.given_back(), [backend_id]);
    assert_eq!(*node.network.exited.lock(), [(id, 3, backend_id)]);

    // One that a start claimed and left no VM in is the driver's no more: it is told once too.
    node.host.stock_pooled(&[13]);
    let claimed = super::claim_pooled(core, &operation, id, 5, &spec).unwrap();
    let process = claimed.id().unwrap();
    claimed.left_no_vm();
    assert_eq!(node.host.given_back(), [backend_id]);
    assert_eq!(node.network.exited.lock()[1..], [(id, 5, process)]);

    // A run that refuses the slot sends the process back, its slot with it.
    node.network
        .refuse_pooled
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(super::claim_pooled(core, &operation, id, 4, &spec).is_none());
    assert_eq!(node.host.returned_slots(), [13]);
    assert_eq!(
        node.network.launched.lock().len(),
        2,
        "it was never the run's"
    );
    // An empty stock claims nothing.
    assert!(super::claim_pooled(core, &operation, id, 4, &spec).is_none());
}

#[test]
fn a_row_keeps_the_network_as_its_binding_s_caller_stated_it() {
    let node = FakeNode::new();
    let id = sandbox();
    let stated = crate::StatedNetwork(serde_json::json!({ "adapter_profile_version": 2 }));
    let mut options = networked(DIGEST);
    options.network = Some(crate::NetworkBinding {
        policy_digest: DIGEST.to_owned(),
        stated: Some(stated.clone()),
    });
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    let row = crate::row_network(node.engine().get(id).unwrap().entry()).unwrap();
    assert_eq!(row.policy_digest, DIGEST);
    assert_eq!(row.revision, 1);
    assert_eq!(row.stated, Some(stated));
    // A binding of a digest alone states nothing, and a run with no network has no row network.
    let bare = sandbox();
    node.engine()
        .create_with_options(node.boot_request(bare), networked(OTHER))
        .unwrap();
    let row = crate::row_network(node.engine().get(bare).unwrap().entry()).unwrap();
    assert_eq!((row.policy_digest.as_str(), row.stated), (OTHER, None));
    let plain = sandbox();
    node.engine()
        .create_with_options(node.boot_request(plain), crate::StartOptions::default())
        .unwrap();
    assert_eq!(
        crate::row_network(node.engine().get(plain).unwrap().entry()),
        None
    );
}

#[test]
fn an_open_admission_names_its_runs_slot_which_stands_while_the_run_holds_it() {
    let mut node = FakeNode::new();
    node.network
        .lends_slots
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (runs, paused, ended) = (sandbox(), sandbox(), sandbox());
    for id in [runs, paused, ended] {
        node.engine()
            .create_with_options(node.boot_request(id), networked(DIGEST))
            .unwrap();
    }
    let generation = node.engine().get(runs).unwrap().generation().0;
    let standing = |node: &FakeNode| crate::standing_slots(&node.engine().core.store);
    assert_eq!(standing(&node).len(), 3);
    node.engine().pause(paused, pause()).unwrap();
    node.engine().kill(ended, mutation()).unwrap();
    let expected = [crate::StandingSlot {
        sandbox: runs,
        generation,
        slot: crate::testing::fake_slot(generation),
    }];
    assert_eq!(standing(&node), expected);
    node.restart();
    assert_eq!(standing(&node), expected);
    // Resumed, the sandbox's new run holds a slot of its own.
    node.engine().resume(paused, mutation()).unwrap();
    let resumed = node.engine().get(paused).unwrap().generation().0;
    let of_resumed = standing(&node)
        .into_iter()
        .find(|slot| slot.sandbox == paused)
        .unwrap();
    assert_eq!(of_resumed.generation, resumed);
    assert_eq!(of_resumed.slot, crate::testing::fake_slot(resumed));
}

#[test]
fn a_restart_ends_stock_whose_slot_was_lost_with_the_killed_process() {
    for lost in [false, true] {
        let mut node = FakeNode::new();
        let id = sandbox();
        node.engine()
            .build_warm_with(
                crate::WarmBuildRequest {
                    create: node.boot_request(id),
                    key: "k-lost".to_owned(),
                    network_open: false,
                },
                networked(DIGEST),
            )
            .unwrap();
        let generation = node.engine().get(id).unwrap().generation().0;
        node.network.lost_slots.store(
            if lost { generation } else { 0 },
            std::sync::atomic::Ordering::SeqCst,
        );
        node.restart();
        assert_eq!(node.engine().get(id).is_err(), lost, "lost: {lost}");
        let taken = node.engine().take_with(
            take(agentrun_identity::OperationId::new_create(), "k-lost"),
            networked(DIGEST),
        );
        assert_eq!(taken.is_ok(), !lost, "lost: {lost}");
    }
}

/// A node with one live provider, whose network counts what its guests were asked to mount.
fn mounting_node() -> FakeNode {
    // Live mounts write no file of the plane's directories.
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), live_mounts(dir.path(), 4) as _);
    node.network.watched.set(Arc::clone(&node.guest)).unwrap();
    node
}

/// A start's options of one live mount under the network [`DIGEST`].
fn mounting() -> crate::StartOptions {
    crate::StartOptions {
        network: networked(DIGEST).network,
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    }
}

/// Every path that has a guest mount through its network asks it only once the network's worker
/// serves the run: at a create, after a capture it runs on from, after one that was refused, and
/// at a resume.
#[test]
fn a_guest_is_asked_for_its_mounts_only_once_its_network_is_served() {
    let node = mounting_node();
    let id = sandbox();
    let waited_first = |what: &str, run: &dyn Fn()| {
        let before = node.guest.mounts_asked();
        node.network.awaited.lock().clear();
        run();
        assert_eq!(
            node.network.awaited.lock().first(),
            Some(&(id, before)),
            "{what}: the wait comes before the guest is asked"
        );
        assert!(node.guest.mounts_asked() > before, "{what}: then it mounts");
    };
    waited_first("a create", &|| {
        node.engine()
            .create_with_options(node.boot_request(id), mounting())
            .unwrap();
    });
    waited_first("a capture", &|| {
        node.engine()
            .snapshot(
                id,
                crate::SnapshotRequest {
                    mutation: mutation(),
                    hook_timeout_ms: None,
                },
            )
            .unwrap();
    });
    waited_first("a refused capture", &|| {
        node.guest.script.lock().busy.push(id);
        node.engine().pause(id, pause()).unwrap_err();
        node.guest.script.lock().busy.clear();
    });
    node.engine().pause(id, pause()).unwrap();
    waited_first("a resume", &|| {
        node.engine().resume(id, mutation()).unwrap();
    });
}

/// A worker that does not serve the run is this host's failure: the create ends with nothing
/// left, its guest asked for no mount, and another node may start it.
#[test]
fn a_run_that_is_not_served_fails_its_create_as_the_host_s() {
    let node = mounting_node();
    *node.network.unserved.lock() = Some("the group is full".to_owned());
    let id = sandbox();
    let error = node
        .engine()
        .create_with_options(node.boot_request(id), mounting())
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::NetworkUnavailable)
    );
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(error.is_retryable());
    assert!(error.to_string().contains("the group is full"), "{error}");
    assert_eq!(node.guest.mounts_asked(), 0);
    assert!(node.host.live_of(id).is_empty());
    // A create with no such mount waits for nothing.
    node.network.awaited.lock().clear();
    node.engine()
        .create_with_options(node.boot_request(sandbox()), networked(DIGEST))
        .unwrap();
    assert!(node.network.awaited.lock().is_empty());
}

/// A guest that runs on after a capture is not asked for mounts its network does not serve, and
/// runs on.
#[test]
fn a_run_that_goes_on_unserved_is_asked_for_no_live_mount() {
    let node = mounting_node();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounting())
        .unwrap();
    let asked = node.guest.mounts_asked();
    *node.network.unserved.lock() = Some("no answer".to_owned());
    node.engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    assert_eq!(node.guest.mounts_asked(), asked);
    assert_eq!(
        node.engine().get(id).unwrap().state(),
        agentrun_node_store::NodeState::Running
    );
}

/// The shard commits of `call`, in the order made.
fn commits_of(call: impl FnOnce()) -> usize {
    use crate::kp::{Point, hook};
    let seen = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = std::rc::Rc::clone(&seen);
    hook::arm(move |point, _| {
        count.set(count.get() + usize::from(point == Point::AfterCommit));
        false
    });
    call();
    hook::disarm();
    seen.get()
}

#[test]
fn the_commit_that_ends_or_pauses_a_run_records_its_admissions_end() {
    let node = FakeNode::new();
    let (with, without) = (sandbox(), node.create());
    node.engine()
        .create_with_options(node.boot_request(with), networked(DIGEST))
        .unwrap();
    let pauses = |id| {
        commits_of(|| {
            node.engine().pause(id, pause()).unwrap();
        })
    };
    assert_eq!(pauses(with), pauses(without), "a network costs no commit");
    assert_eq!(phase(&node, with), Some(AdmissionPhase::Retired));
    let record = |id| {
        let shard = node.engine().store().shard_for(&id);
        shard.read(|view| view.admission(&id)).unwrap()
    };
    assert_eq!(
        record(with).unwrap().phase,
        AdmissionPhase::Retired.as_str()
    );
    node.engine().resume(with, mutation()).unwrap();
    node.engine().resume(without, mutation()).unwrap();
    assert_eq!(phase(&node, with), Some(AdmissionPhase::Open));
    let kills = |id| {
        commits_of(|| {
            node.engine().kill(id, mutation()).unwrap();
        })
    };
    assert_eq!(kills(with), kills(without));
    assert_eq!(record(with), None);
    assert!(node.engine().core.cut_admissions.lock().is_empty());
}

#[test]
fn a_kill_cut_short_after_its_cut_closes_the_admission_at_the_restart() {
    let mut node = FakeNode::new();
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), networked(DIGEST))
        .unwrap();
    let core = &node.engine().core;
    let operation = agentrun_identity::OperationId::new_create();
    assert!(super::cut_admission(core, &operation, id).unwrap());
    // The record says `open` until the run's end is committed, and the node knows better.
    let stored = |node: &FakeNode| {
        let shard = node.engine().store().shard_for(&id);
        shard.read(|view| view.admission(&id)).unwrap()
    };
    assert_eq!(stored(&node).unwrap().phase, AdmissionPhase::Open.as_str());
    assert_eq!(phase(&node, id), Some(AdmissionPhase::Retired));
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    node.crash();
    node.host.crash(backend, false);
    node.boot();
    assert_eq!(
        stored(&node).unwrap().phase,
        AdmissionPhase::Retired.as_str()
    );
    node.engine().kill(id, mutation()).unwrap();
    assert_eq!(stored(&node), None);
}

#[test]
fn a_restore_of_another_guest_link_is_refused_with_the_part_named() {
    use agentrun_vmm_ir::{MacAddress, Nic, NicAddress, NicLink};
    let link = NicLink {
        mtu: 1500,
        gateway_mac: MacAddress::new([2, 0, 0, 0, 0, 1]).unwrap(),
        ipv4: Some(NicAddress {
            address: "169.254.0.21".parse().unwrap(),
            prefix: 30,
            gateway: "169.254.0.22".parse().unwrap(),
        }),
        ipv6: None,
    };
    let nic = |link| Nic {
        mac: MacAddress::new([2, 0, 0, 0, 0, 2]).unwrap(),
        queue_pairs: 1,
        link,
    };
    let node = FakeNode::new();
    let mut spec = agentrun_vmm_ir::test_support::linux_spec("/tmp/link").unwrap();
    // A node with no native network, and a guest with no NIC, compare nothing.
    let plane: &dyn crate::subsystems::NetworkPlane = &*node.network;
    super::check_link(plane, &spec, true).unwrap();
    *node.network.guest.lock() = Some(nic(Some(link)));
    super::check_link(plane, &spec, false).unwrap();
    assert_eq!(super::guest_nics(plane, None, false), []);
    // Such a guest has no use for a network, and is given none silently.
    let refused = super::check_link(plane, &spec, true).unwrap_err();
    assert!(
        matches!(&refused, EngineError::Unsupported { what, .. } if what.contains("no NIC")),
        "{refused:?}"
    );

    spec.nics = vec![nic(Some(link))];
    super::check_link(plane, &spec, true).unwrap();
    // A guest that is told its link at every start fits a node of any.
    spec.nics = vec![nic(None)];
    super::check_link(plane, &spec, true).unwrap();
    spec.nics = vec![nic(Some(NicLink { mtu: 1450, ..link }))];
    let refused = super::check_link(plane, &spec, true).unwrap_err();
    assert!(
        matches!(&refused, EngineError::Unsupported { what, .. } if what.contains("the MTU")),
        "{refused:?}"
    );
    // Its saved disks boot with the node's own.
    super::renew_nic(plane, &mut spec);
    assert_eq!(spec.nics, [nic(Some(link))]);
    assert_eq!(node.engine().guest_link(), nic(Some(link)).link_key());
}

/// The mark ledger's row, as the store holds it.
fn stored_marks(node: &FakeNode) -> agentrun_node_store::NativeMarks {
    node.engine().store().shards()[0]
        .read(|view| view.marks())
        .unwrap()
        .unwrap()
}

fn next_mark(node: &FakeNode) -> u64 {
    let operation = agentrun_identity::OperationId::new_create();
    let core = &node.engine().core;
    let (_, mark) = super::take_mark(core, &operation, super::MarkUse::Admission).unwrap();
    u64::from(mark & 0x7fff_ffff)
}

#[test]
fn the_next_marks_are_reserved_while_half_a_block_is_left_and_nobody_waits_for_it() {
    let node = FakeNode::new();
    let block = agentrun_net::RESERVATION_BLOCK;
    assert_eq!(next_mark(&node), 1);
    assert_eq!(stored_marks(&node).high_water, block);
    // While another start records, those with marks left take them.
    let recording = node.engine().core.marks.recording.lock();
    let mut last = 1;
    while last < block {
        last = next_mark(&node);
    }
    assert_eq!(stored_marks(&node).high_water, block);
    drop(recording);
    // The block is spent: the next one is recorded before a mark of it goes out.
    assert_eq!(next_mark(&node), block + 1);
    assert_eq!(stored_marks(&node).high_water, 2 * block);
    while last < block + block / 2 + 8 {
        last = next_mark(&node);
    }
    assert_eq!(
        stored_marks(&node).high_water,
        3 * block,
        "ahead of its need"
    );
}

#[test]
fn a_damaged_mark_ledger_gives_out_no_mark() {
    let lost = [
        ("DELETE FROM native_marks;", "is gone"),
        ("UPDATE native_marks SET epoch = 0;", "does not read"),
    ];
    for (damage, reason) in lost {
        let mut node = FakeNode::new();
        node.engine()
            .create_with_options(node.boot_request(sandbox()), networked(DIGEST))
            .unwrap();
        let path = node.engine().store().shards()[0].path().to_path_buf();
        agentrun_node_store::testkit::run_beside(&path, damage).unwrap();
        // The node starts, and a sandbox with no network with it.
        node.restart();
        node.create();
        let refused = node
            .engine()
            .create_with_options(node.boot_request(sandbox()), networked(DIGEST))
            .unwrap_err();
        assert!(refused.to_string().contains(reason), "{refused}");
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::{NodeId, SandboxId, Uuid};
use agentrun_net::Remnant;
use agentrun_network_policy::CanonicalPolicy;
use agentrun_node::egress::{
    EgressSupervisor, SupervisorSettings, WorkerGroup, WorkerLauncher, WorkerVersion,
};
use agentrun_node::subsystems::{EgressAdmission, NetPlane, NetworkPlane, NoLink};
use agentrun_node::{StandingBinding, StandingSlot};
use agentrun_node_config::NodeConfiguration;

use super::testkit::{FakeKernel, settings};
use super::{NativeHost, NativeNetwork, NoPolicies, PolicySource, ResolvedPolicy, parse_tables};
use crate::topology::SlotTopology;

const DIGEST: &str = "sha256:bb";
/// A second policy a live update moves to: the effective digest of its document.
const NARROW: &str = r#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["198.51.100.0/24"], "ports": [{"first": 443, "last": 443}]}]}, "deny": []}"#;

fn narrow_digest() -> String {
    CanonicalPolicy::from_json(NARROW.as_bytes())
        .unwrap()
        .digest()
        .to_string()
}

struct OnePolicy;

impl PolicySource for OnePolicy {
    fn resolve(&self, digest: &str) -> Option<ResolvedPolicy> {
        if digest == narrow_digest() {
            let document = CanonicalPolicy::from_json(NARROW.as_bytes()).unwrap();
            return Some(ResolvedPolicy {
                effective: *document.digest(),
                restrictions: vec![Arc::new(document)],
                grants: None,
                inspected: true,
                dns: Vec::new(),
            });
        }
        (digest == DIGEST).then(|| {
            let document =
                CanonicalPolicy::from_json(br#"{"allow": {"mode": "unrestricted"}, "deny": []}"#)
                    .unwrap();
            ResolvedPolicy {
                effective: *document.digest(),
                restrictions: vec![Arc::new(document)],
                grants: None,
                inspected: false,
                dns: Vec::new(),
            }
        })
    }
}

#[derive(Debug)]
struct Launched;

impl WorkerLauncher for Launched {
    fn unit_of(&self, id: &Uuid) -> String {
        format!("agentrun-egress-{id}.service")
    }

    fn start(&self, _group: &WorkerGroup) -> Result<(), BoxError> {
        Ok(())
    }

    fn stop(&self, _unit: &str) -> Result<(), BoxError> {
        Ok(())
    }

    fn is_gone(&self, _unit: &str) -> bool {
        false
    }

    fn units(&self) -> Vec<String> {
        Vec::new()
    }
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

struct Node {
    dir: tempfile::TempDir,
    kernel: FakeKernel,
    net: Arc<NetPlane>,
    native: Arc<NativeNetwork>,
}

fn node(policies: Arc<dyn PolicySource>, low: u32, supervised: bool) -> Node {
    let dir = tempfile::tempdir().unwrap();
    node_over(dir, FakeKernel::default(), policies, &[], low, supervised)
}

/// A process of the node whose state is under `dir` and whose host is `kernel`, over the bindings
/// `standing` in its store: a second one over the same two is a restart.
fn node_over(
    dir: tempfile::TempDir,
    kernel: FakeKernel,
    policies: Arc<dyn PolicySource>,
    standing: &[StandingBinding],
    low: u32,
    supervised: bool,
) -> Node {
    composed(dir, kernel, policies, standing, &[], low, supervised).unwrap()
}

/// The same over the slots its store says the runs hold.
fn composed(
    dir: tempfile::TempDir,
    kernel: FakeKernel,
    policies: Arc<dyn PolicySource>,
    standing: &[StandingBinding],
    slots: &[StandingSlot],
    low: u32,
    supervised: bool,
) -> crate::error::Result<Node> {
    let hub = dir.path().join("arhub");
    std::fs::write(&hub, b"").unwrap();
    let host = NativeHost::over(settings(dir.path(), low, 8, 2), Arc::new(kernel.clone())).unwrap();
    let net = Arc::new(NetPlane::new(dir.path(), Arc::new(NoLink)));
    let topology = Arc::new(
        SlotTopology::new(
            &NodeConfiguration::default(),
            NodeId::parse("node1").unwrap(),
            Arc::clone(&net),
        )
        .with_hub_path(hub),
    );
    let native = NativeNetwork::compose(
        host,
        Arc::clone(&net),
        topology,
        policies,
        standing,
        slots,
        &dir.path().join("run"),
    )?;
    if supervised {
        let supervisor = Arc::new(EgressSupervisor::new(
            dir.path().join("workers"),
            SupervisorSettings {
                max_executions: 1,
                max_processes: 2,
                spare_groups: 1,
            },
            "boot",
            Arc::new(Launched),
        ));
        supervisor.offer_version(WorkerVersion {
            version: "ab".repeat(32),
            binary: "cd".repeat(32),
        });
        supervisor.prepare().unwrap();
        native.attach_supervisor(supervisor);
    }
    Ok(Node {
        dir,
        kernel,
        net,
        native,
    })
}

fn admission(mark: u32, generation: u64) -> EgressAdmission {
    EgressAdmission {
        sandbox: sandbox(),
        epoch: 1,
        mark,
        generation,
        admission: 1,
        policy_digest: DIGEST.to_owned(),
        forwards: Vec::new(),
        exports: None,
        flows: None,
        group: None,
    }
}

#[test]
fn the_composition_installs_and_seals_the_tables() {
    let node = node(Arc::new(NoPolicies), 0, false);
    let state = node.kernel.state.lock();
    assert_eq!(
        state.root,
        vec!["the policy table's install", "the policy table's seal"]
    );
    assert_eq!(state.hub, vec!["the hub's seal"]);
}

/// What the store of a stopped process says of the sandbox's run `generation`.
fn standing(generation: u64, digest: &str) -> StandingBinding {
    StandingBinding {
        sandbox: sandbox(),
        generation,
        policy_digest: digest.to_owned(),
        new_flows_per_sec: None,
    }
}

/// The keys of the hub's and the policy table's elements.
type Elements = (
    std::collections::BTreeSet<(String, Vec<u8>)>,
    std::collections::BTreeSet<(String, String, Vec<u8>)>,
);

fn elements_of(kernel: &FakeKernel) -> Elements {
    let state = kernel.state.lock();
    (
        state.hub_elements.clone(),
        state.elements.keys().cloned().collect(),
    )
}

#[test]
fn a_guest_that_outlives_a_restart_is_bound_again_by_the_seals_themselves() {
    let first = node(Arc::new(OnePolicy), 0, false);
    first.native.lend(sandbox(), 2, 1).unwrap();
    NetworkPlane::bind(first.native.as_ref(), sandbox(), 2, &narrow_digest()).unwrap();
    let held = first.native.slots().claimed(&sandbox()).unwrap();
    let before = elements_of(&first.kernel);
    assert!(!before.0.is_empty() && !before.1.is_empty());
    first.native.stop();
    let Node { dir, kernel, .. } = first;
    {
        let mut state = kernel.state.lock();
        state.hub.clear();
        state.root.clear();
        // What stands in the tables after the start is what the start's own seals wrote.
        state.hub_elements.clear();
        state.elements.clear();
    }

    let runs = [standing(2, &narrow_digest())];
    let next = node_over(dir, kernel, Arc::new(OnePolicy), &runs, 0, false);
    assert_eq!(next.native.slots().claimed(&sandbox()).unwrap(), held);
    assert_eq!(elements_of(&next.kernel), before);
    // The seal alone wrote them: the guest was never unbound for a later binding to mend.
    assert_eq!(next.kernel.state.lock().hub, ["the hub's seal"]);
    // The same binding told again writes nothing.
    NetworkPlane::bind(next.native.as_ref(), sandbox(), 2, &narrow_digest()).unwrap();
    {
        let state = next.kernel.state.lock();
        assert_eq!(state.hub, ["the hub's seal"]);
        assert!(!state.root.contains(&"a binding"), "{:?}", state.root);
    }
    // The run's end releases what the seals bound.
    next.native.release(sandbox()).unwrap();
    assert!(
        next.kernel
            .state
            .lock()
            .root
            .contains(&"a binding's release")
    );
}

/// The rates of new flows that the hub holds for single guests.
fn own_rates(node: &Node) -> Vec<u32> {
    node.kernel
        .state
        .lock()
        .own_rates
        .values()
        .copied()
        .collect()
}

#[test]
fn a_guest_s_own_rate_goes_with_its_gate_and_outlives_a_restart_with_its_run_alone() {
    let mut own = admission(0x8000_0001, 2);
    own.flows = Some(agentrun_domain::FlowLimits::new(Some(5), Some(64)).unwrap());
    let started = || {
        let node = node(Arc::new(OnePolicy), 0, true);
        node.native.lend(sandbox(), 2, 1).unwrap();
        node.native.assign(&own).unwrap();
        node.native.admit(&own).unwrap();
        assert_eq!(own_rates(&node), [5, 5]);
        node
    };
    let ended = started();
    ended.native.retire(sandbox(), 1, 0x8000_0001).unwrap();
    assert!(own_rates(&ended).is_empty());

    // The process ends, and the run goes on or ends while there is none.
    for (runs_on, rate) in [(true, Some(5)), (true, None), (false, Some(5))] {
        let first = started();
        first.native.stop();
        let Node { dir, kernel, .. } = first;
        let mut run = standing(2, DIGEST);
        run.new_flows_per_sec = rate;
        let runs: &[StandingBinding] = if runs_on { &[run] } else { &[] };
        let next = node_over(dir, kernel, Arc::new(OnePolicy), runs, 0, false);
        let expected = if runs_on && rate.is_some() {
            vec![5, 5]
        } else {
            Vec::new()
        };
        assert_eq!(own_rates(&next), expected, "{runs_on} {rate:?}");
    }
}

#[test]
fn a_guest_that_outlives_a_killed_process_keeps_its_slot_and_its_binding() {
    let first = node(Arc::new(OnePolicy), 0, false);
    first.native.lend(sandbox(), 2, 1).unwrap();
    NetworkPlane::bind(first.native.as_ref(), sandbox(), 2, &narrow_digest()).unwrap();
    let held = first.native.slots().claimed(&sandbox()).unwrap();
    let slot = NetworkPlane::held_slot(first.native.as_ref(), sandbox(), 2).unwrap();
    assert!(NetworkPlane::lost_slot(first.native.as_ref(), sandbox(), 3));
    let before = elements_of(&first.kernel);
    // Killed: no stop records anything.
    let Node { dir, kernel, .. } = first;
    {
        let mut state = kernel.state.lock();
        state.hub_elements.clear();
        state.elements.clear();
        state.purges.clear();
    }
    let slots = [StandingSlot {
        sandbox: sandbox(),
        generation: 2,
        slot,
    }];
    let runs = [standing(2, &narrow_digest())];
    let next = composed(dir, kernel, Arc::new(OnePolicy), &runs, &slots, 0, false).unwrap();
    assert_eq!(next.native.slots().claimed(&sandbox()).unwrap(), held);
    assert!(!NetworkPlane::lost_slot(next.native.as_ref(), sandbox(), 2));
    assert_eq!(elements_of(&next.kernel), before);
    // The purge at start keeps what the slot taken over holds, and the uplink's.
    let purges = next.kernel.state.lock().purges.clone();
    let settings = settings(next.dir.path(), 0, 8, 2);
    let expected = agentrun_net::Purge::new(
        [held.1.generation.zone.get()],
        held.1.generation.transit(),
        settings
            .ipam
            .ipv4_pool
            .into_iter()
            .chain(settings.ipam.ipv6_pool)
            .collect(),
    );
    assert_eq!(purges.len(), 1);
    assert_eq!(purges[0].0, expected);
    assert!(!purges[0].1.is_empty());
}

#[test]
fn a_start_whose_purge_keeps_failing_is_refused() {
    for (failures, starts) in [(2, true), (3, false)] {
        let dir = tempfile::tempdir().unwrap();
        let kernel = FakeKernel::default();
        kernel.state.lock().fail_purges = failures;
        let made = composed(dir, kernel, Arc::new(NoPolicies), &[], &[], 0, false);
        assert_eq!(made.is_ok(), starts, "{failures} failures");
    }
}

#[test]
fn the_seals_bind_no_run_whose_policy_or_slot_is_not_the_one_that_stood() {
    let cases: [(Arc<dyn PolicySource>, u64, &str); 2] = [
        (Arc::new(NoPolicies), 2, "a policy that resolves to nothing"),
        (Arc::new(OnePolicy), 3, "a run whose slot another run holds"),
    ];
    for (policies, generation, case) in cases {
        let first = node(Arc::new(OnePolicy), 0, false);
        first.native.lend(sandbox(), 2, 1).unwrap();
        NetworkPlane::bind(first.native.as_ref(), sandbox(), 2, DIGEST).unwrap();
        first.native.stop();
        let Node { dir, kernel, .. } = first;
        kernel.state.lock().elements.clear();

        let runs = [standing(generation, DIGEST)];
        let next = node_over(dir, kernel, policies, &runs, 0, false);
        // The slot is the run's still, and nothing dispatches it.
        assert!(next.native.slots().claimed(&sandbox()).is_some(), "{case}");
        assert!(next.kernel.state.lock().elements.is_empty(), "{case}");
    }
}

#[test]
fn a_start_is_lent_its_slots_queue_and_the_hub_and_the_plane_learns_the_slot() {
    let node = node(Arc::new(NoPolicies), 0, false);
    let lent = node.native.lend(sandbox(), 3, 1).unwrap().unwrap();
    assert_eq!(lent.queues.len(), 1);
    assert_eq!(
        lent.queues[0].kind(),
        agentrun_vmm_driver::EndpointKind::TapQueue
    );
    assert_eq!(
        lent.namespace.kind(),
        agentrun_vmm_driver::EndpointKind::Namespace
    );
    let (run, claimed) = node.native.slots().claimed(&sandbox()).unwrap();
    assert_eq!(run, 3);
    // The plane's next admission of the sandbox names the slot.
    node.net.admit(&admission(0x8000_0001, 3)).unwrap();
    let admit = node.net.admit_of(1, 0x8000_0001).unwrap();
    assert_eq!(admit.interface, claimed.tap.as_str());
    assert!(
        admit
            .listeners
            .iter()
            .all(|listener| listener.port == u32::from(claimed.generation.listener_port()))
    );
    // A NIC of two queue pairs is refused: a slot's TAP has one queue.
    assert!(node.native.lend(sandbox(), 3, 2).is_err());
}

/// An export asked of a worker that is not connected fails, and is in the next statement of
/// its admission all the same: a worker may have taken it, and its answer been lost.
#[test]
fn an_export_is_stated_from_the_ask_on_whatever_the_worker_answers() {
    use std::time::{Duration, Instant};

    use agentrun_node::subsystems::{ExportTableEntry, ExportTree};

    let node = node(Arc::new(NoPolicies), 0, false);
    node.native.lend(sandbox(), 3, 1).unwrap();
    let mut first = admission(0x8000_0001, 3);
    first.exports = Some(Vec::new());
    node.net.admit(&first).unwrap();
    let entry = ExportTableEntry {
        index: 0,
        tree: ExportTree::Exports,
        name: "data".to_owned(),
        digest: format!("sha256:{}", "11".repeat(32)),
        size_bytes: 4096,
        toolkit: "tk-data".to_owned(),
    };
    for _ in 0..2 {
        NetworkPlane::add_exports(
            node.native.as_ref(),
            &first,
            std::slice::from_ref(&entry),
            Instant::now() + Duration::from_millis(100),
        )
        .unwrap_err();
        let stated = node.net.admit_of(first.epoch, first.mark).unwrap();
        assert_eq!(stated.exports.unwrap().entries.len(), 1);
    }
}

#[test]
fn an_admission_is_placed_bound_and_its_gates_open_and_a_close_shuts_them() {
    let node = node(Arc::new(OnePolicy), 0, true);
    node.native.lend(sandbox(), 2, 1).unwrap();
    let first = admission(0x8000_0001, 2);
    node.native.assign(&first).unwrap();
    node.native.admit(&first).unwrap();
    {
        let state = node.kernel.state.lock();
        assert!(state.root.contains(&"a binding"), "{:?}", state.root);
        assert!(state.hub.contains(&"a binding's interception"));
        assert!(state.hub.contains(&"an admission's hub gates"));
        assert!(state.root.contains(&"an admission's host gate"));
    }
    assert_eq!(node.native.feeds().counts(), (1, 0));
    // No group of one execution has a place left for another run's admission.
    let mut other = admission(0x8000_0002, 9);
    other.sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6").unwrap();
    assert!(node.native.assign(&other).is_err());

    node.kernel.state.lock().hub.clear();
    node.native.retire(sandbox(), 1, 0x8000_0001).unwrap();
    assert!(
        node.kernel
            .state
            .lock()
            .hub
            .contains(&"an admission's hub gates")
    );
    assert_eq!(
        node.native.feeds().counts(),
        (0, 1),
        "retiring until confirmed"
    );
    node.native.release(sandbox()).unwrap();
    assert!(node.native.slots().claimed(&sandbox()).is_none());
    assert!(
        node.kernel
            .state
            .lock()
            .root
            .contains(&"a binding's release")
    );
    // The worker's confirmation makes the released slot ready.
    node.native.feeds().confirm((1, 0x8000_0001));
    assert_eq!(node.native.feeds().counts(), (0, 0));
}

#[test]
fn a_run_bound_with_no_admission_opens_no_gate_and_its_admission_binds_nothing_again() {
    let node = node(Arc::new(OnePolicy), 0, true);
    node.native.lend(sandbox(), 2, 1).unwrap();
    // The plane's binding with no admission, not the slot's own.
    NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, DIGEST).unwrap();
    {
        let mut state = node.kernel.state.lock();
        assert!(state.root.contains(&"a binding"), "{:?}", state.root);
        assert!(state.hub.contains(&"a binding's interception"));
        assert!(!state.hub.contains(&"an admission's hub gates"));
        assert!(!state.root.contains(&"an admission's host gate"));
        state.root.clear();
        state.hub.clear();
    }
    assert_eq!(node.native.feeds().counts(), (0, 0), "nothing is admitted");
    // The run's admission under the digest it is bound to opens its gates alone.
    let first = admission(0x8000_0001, 2);
    node.native.assign(&first).unwrap();
    node.native.admit(&first).unwrap();
    let state = node.kernel.state.lock();
    assert!(!state.root.contains(&"a binding"), "{:?}", state.root);
    assert!(!state.hub.contains(&"a binding's interception"));
    assert!(state.hub.contains(&"an admission's hub gates"));
    assert!(state.root.contains(&"an admission's host gate"));
}

#[test]
fn a_binding_with_no_admission_of_a_policy_no_source_resolves_is_refused() {
    let node = node(Arc::new(NoPolicies), 0, true);
    node.native.lend(sandbox(), 2, 1).unwrap();
    let error = NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, DIGEST).unwrap_err();
    assert!(
        format!("{error:?}").contains("no content resolves"),
        "{error:?}"
    );
    assert!(!node.kernel.state.lock().root.contains(&"a binding"));
}

#[test]
fn a_policy_no_source_resolves_leaves_the_slot_denied() {
    let node = node(Arc::new(NoPolicies), 0, true);
    let first = admission(0x8000_0001, 1);
    node.native.assign(&first).unwrap();
    // The open fails: no admission stands over a slot that denies everything.
    let error = node.native.admit(&first).unwrap_err();
    assert!(
        format!("{error:?}").contains("no content resolves"),
        "{error:?}"
    );
    let state = node.kernel.state.lock();
    assert!(!state.root.contains(&"a binding"));
    assert!(!state.hub.contains(&"a binding's interception"));
    assert!(!state.hub.contains(&"an admission's hub gates"));
}

#[test]
fn a_refused_bind_or_gate_fails_the_open_and_a_refused_cut_fails_the_retirement() {
    // A refused binding.
    let node = node(Arc::new(OnePolicy), 0, true);
    node.native.lend(sandbox(), 2, 1).unwrap();
    let first = admission(0x8000_0001, 2);
    node.native.assign(&first).unwrap();
    node.kernel.state.lock().fail_root = Some("a binding");
    assert!(node.native.admit(&first).is_err());
    assert!(open_marks(&node).is_empty());
    // A refused interception releases the binding's elements.
    node.kernel.state.lock().fail_root = None;
    node.kernel.state.lock().fail_hub = Some("a binding's interception");
    assert!(node.native.admit(&first).is_err());
    assert!(
        node.kernel
            .state
            .lock()
            .root
            .contains(&"a binding's release")
    );
    // A refused gate.
    node.kernel.state.lock().fail_hub = Some("an admission's hub gates");
    assert!(node.native.admit(&first).is_err());
    node.kernel.state.lock().fail_hub = None;
    node.native.admit(&first).unwrap();
    assert_eq!(open_marks(&node), vec![0x8000_0001]);
    // A refused cut fails the retirement.
    node.kernel.state.lock().fail_hub = Some("an admission's hub gates");
    assert!(node.native.retire(sandbox(), 1, 0x8000_0001).is_err());
    // The host's gate is cut all the same.
    assert_eq!(hub_open(&node), vec![0x8000_0001]);
    assert!(open_marks(&node).is_empty());
}

#[test]
fn slots_of_runs_the_plane_does_not_route_go_back_to_the_stock() {
    let node = node(Arc::new(NoPolicies), 0, false);
    node.native.lend(sandbox(), 1, 1).unwrap();
    assert_eq!(node.native.release_orphans(), 1);
    assert!(node.native.slots().claimed(&sandbox()).is_none());
}

#[test]
fn runs_that_end_together_are_released_together_and_the_maintenance_does_not_wait_for_them() {
    let node = node(Arc::new(OnePolicy), 0, false);
    let native = &node.native;
    let release = "a binding's release";
    let slow = std::time::Duration::from_millis(200);
    node.kernel.state.lock().slow_root = Some((release, slow));
    let ids = ["6v7", "6v8", "6v9"].map(|tail| {
        let id = format!("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw{tail}-n9x8y7w6");
        SandboxId::parse(&id).unwrap()
    });
    for id in ids {
        NetworkPlane::bind(native.as_ref(), id, 1, &narrow_digest()).unwrap();
    }
    native.start().unwrap();
    for sandbox in ids {
        let releases = native.releases.lock();
        let ended = super::EndedRun { sandbox, run: 1 };
        releases.as_ref().unwrap().send(ended).unwrap();
    }
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while ids.iter().any(|id| native.slots().claimed(id).is_some()) {
        assert!(std::time::Instant::now() < until, "a slot is not released");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let state = node.kernel.state.lock();
    assert_eq!(state.slow.0, 0);
    assert!(state.slow.1 > 1, "one after the other");
}

#[test]
fn a_late_release_of_an_ended_run_leaves_the_next_run_its_slot_and_its_binding() {
    let node = node(Arc::new(OnePolicy), 0, false);
    let native = &node.native;
    NetworkPlane::bind(native.as_ref(), sandbox(), 1, &narrow_digest()).unwrap();
    let first = native.slots().claimed(&sandbox()).unwrap();
    // The sandbox resumes before the release of the paused run is looked at.
    NetworkPlane::bind(native.as_ref(), sandbox(), 2, &narrow_digest()).unwrap();
    let second = native.slots().claimed(&sandbox()).unwrap();
    assert_ne!(first.1.generation, second.1.generation);
    let bound = elements_of(&node.kernel);
    native.release_slot(sandbox(), 1);
    assert_eq!(native.slots().claimed(&sandbox()), Some(second));
    assert_eq!(elements_of(&node.kernel), bound);
    // Its own release takes both.
    native.release_slot(sandbox(), 2);
    assert_eq!(native.slots().claimed(&sandbox()), None);
    assert_ne!(elements_of(&node.kernel), bound);
}

#[test]
fn a_late_release_takes_the_binding_its_run_left_where_the_next_run_has_none_yet() {
    let node = node(Arc::new(OnePolicy), 0, false);
    let native = &node.native;
    native.lend(sandbox(), 1, 1).unwrap();
    let unbound = elements_of(&node.kernel);
    NetworkPlane::bind(native.as_ref(), sandbox(), 1, &narrow_digest()).unwrap();
    let bound = elements_of(&node.kernel);
    let intercepted: Vec<_> = bound.0.difference(&unbound.0).collect();
    let policy: Vec<_> = bound.1.difference(&unbound.1).collect();
    assert!(!policy.is_empty());
    let left = || {
        let now = elements_of(&node.kernel);
        let intercepted = intercepted.iter().filter(|held| now.0.contains(**held));
        let policy = policy.iter().filter(|held| now.1.contains(**held));
        (intercepted.count(), policy.count())
    };
    native.lend(sandbox(), 2, 1).unwrap();
    assert_eq!(left(), (intercepted.len(), policy.len()));
    native.release_slot(sandbox(), 1);
    assert_eq!(left(), (0, 0));
    assert_eq!(native.slots().claimed(&sandbox()).unwrap().0, 2);
}

#[test]
fn a_run_whose_vm_is_held_keeps_its_slot_until_the_hold_ends() {
    use agentrun_node_store::NodeState;
    let node = node(Arc::new(NoPolicies), 0, false);
    let native = &node.native;
    let slot = || native.slots().claimed(&sandbox()).map(|(run, _)| run);
    let paused = |state| native.gives_back(&sandbox(), Some(state));
    native.lend(sandbox(), 1, 1).unwrap();
    native.hold_run(sandbox());
    // Its row pauses and is routed no more, but the guest may run on with this very slot.
    assert!(!paused(NodeState::Paused) && !paused(NodeState::Archiving));
    assert_eq!(native.release_orphans(), 0);
    assert_eq!(slot(), Some(1));
    // It runs on: its next pause gives the slot back as any run's.
    native.held_runs_on(sandbox());
    assert!(paused(NodeState::Paused) && !paused(NodeState::Running));
    assert_eq!(slot(), Some(1));
    // An end takes it back, and nothing a later run was lent.
    native.hold_run(sandbox());
    assert!(paused(NodeState::Ended) && native.gives_back(&sandbox(), None));
    native.held_ended(sandbox());
    assert_eq!(slot(), None);
    native.lend(sandbox(), 2, 1).unwrap();
    native.held_ended(sandbox());
    assert_eq!(slot(), Some(2));
}

#[test]
fn the_sweep_deletes_what_retired_generations_left_and_frees_them() {
    let node = node(Arc::new(NoPolicies), 0, false);
    // Each failed inline build retires its generation.
    node.kernel.state.lock().fail_taps = agentrun_net::SWEEP_BATCH;
    for _ in 0..agentrun_net::SWEEP_BATCH {
        assert!(node.native.lend(sandbox(), 1, 1).is_err());
    }
    assert_eq!(node.native.slots().sweeping(), agentrun_net::SWEEP_BATCH);
    // A failed pass puts them back for the next.
    node.kernel.state.lock().fail_sweep = true;
    assert_eq!(node.native.sweep_once(), Some(false));
    assert_eq!(node.native.slots().sweeping(), agentrun_net::SWEEP_BATCH);
    node.kernel.state.lock().fail_sweep = false;
    assert_eq!(
        node.native.sweep_once(),
        None,
        "a second later, not at once"
    );
    std::thread::sleep(agentrun_net::SWEEP_RETRY);
    assert_eq!(node.native.sweep_once(), Some(true));
    assert_eq!(node.native.slots().sweeping(), 0);
    let state = node.kernel.state.lock();
    assert_eq!(state.sweeps, vec![agentrun_net::SWEEP_BATCH]);
    assert!(state.hub.contains(&"a sweep's hub elements"));
    drop(state);
    // Nothing waits: no pass is due.
    assert_eq!(node.native.sweep_once(), None);
}

/// A node whose first batch of generations waits for the sweep.
fn node_to_sweep() -> Node {
    let node = node(Arc::new(NoPolicies), 0, false);
    node.kernel.state.lock().fail_taps = agentrun_net::SWEEP_BATCH;
    for _ in 0..agentrun_net::SWEEP_BATCH {
        assert!(node.native.lend(sandbox(), 1, 1).is_err());
    }
    node
}

fn element_transactions(node: &Node) -> usize {
    let state = node.kernel.state.lock();
    let elements = |what: &&&str| **what == "a sweep's hub elements";
    state.hub.iter().filter(elements).count()
}

#[test]
fn a_sweep_removes_elements_a_bounded_chunk_a_transaction() {
    let node = node_to_sweep();
    assert_eq!(node.native.sweep_once(), Some(true));
    let chunks = agentrun_net::SWEEP_BATCH / agentrun_net::PURGE_BATCH;
    assert_eq!(element_transactions(&node), chunks);
    // A chunk that fails is tried again in halves in the same pass.
    let node = node_to_sweep();
    node.kernel.state.lock().fail_hub_after = Some(("a sweep's hub elements", 1));
    assert_eq!(node.native.sweep_once(), Some(true));
    assert_eq!(element_transactions(&node), chunks + 1);
    assert_eq!(node.native.slots().sweeping(), 0);
}

#[test]
fn elements_that_no_transaction_removes_are_the_hosts_failure() {
    let node = node_to_sweep();
    node.kernel.state.lock().fail_hub = Some("a sweep's hub elements");
    assert_eq!(node.native.sweep_once(), Some(false));
    assert_eq!(node.native.slots().sweeping(), agentrun_net::SWEEP_BATCH);
    assert_eq!(node.native.slots().set_apart(), 0);
    assert_eq!(node.native.sweep_once(), None);
}

#[test]
fn an_object_the_kernel_never_deletes_keeps_its_own_generation_alone() {
    let node = node_to_sweep();
    let zone = Remnant::Zone(7);
    node.kernel.state.lock().stuck.insert(zone);
    assert_eq!(node.native.sweep_once(), Some(false));
    assert_eq!(
        node.native.slots().sweeping(),
        0,
        "every other is given back"
    );
    assert_eq!(node.native.slots().set_apart(), 1);
    assert_eq!(node.native.sweep_once(), None, "it is not tried at once");
    // Where the kernel keeps something of every generation of a pass, none is set apart.
    let node = node_to_sweep();
    let every = (1..=agentrun_net::SWEEP_BATCH as u16).map(Remnant::Zone);
    node.kernel.state.lock().stuck.extend(every);
    assert_eq!(node.native.sweep_once(), Some(false));
    assert_eq!(node.native.slots().set_apart(), 0);
    assert_eq!(node.native.slots().sweeping(), agentrun_net::SWEEP_BATCH);
}

#[test]
fn the_stop_records_the_slots_for_the_next_process() {
    let node = node(Arc::new(NoPolicies), 1, false);
    node.native.start().unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while node.native.slots().ready() < 1 && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(node.native.slots().ready(), 1);
    node.native.stop();
    let record = node.dir.path().join("system").join(super::STOCK_RECORD);
    assert!(record.exists());
}

#[test]
fn the_listing_of_tables_keeps_inet_tables_with_their_comments() {
    let listing = br#"{"nftables": [{"metainfo": {"version": "1.1.1"}},
        {"table": {"family": "inet", "name": "ar_marks_node2", "handle": 1, "comment": "v1:node2:2147483648:2147483648:991"}},
        {"table": {"family": "ip", "name": "nat", "handle": 2}},
        {"table": {"family": "inet", "name": "ar_policy_node2", "handle": 3}}]}"#;
    let tables = parse_tables(listing).unwrap();
    assert_eq!(
        tables,
        vec![
            (
                "ar_marks_node2".to_owned(),
                Some("v1:node2:2147483648:2147483648:991".to_owned())
            ),
            ("ar_policy_node2".to_owned(), None),
        ]
    );
    assert!(parse_tables(b"not json").is_err());
}

#[test]
fn the_catalog_resolves_an_admission_s_digest_to_the_binding_its_start_kept() {
    use agentrun_internal_api::models as internal;
    let catalog = agentrun_node::policies::PolicyCatalog::in_memory();
    let source = super::CatalogPolicies::new(catalog.clone());
    let inline: internal::NetworkPolicyDocument = serde_json::from_value(serde_json::json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["10.0.0.0/8"]}]},
        "deny": []
    }))
    .unwrap();
    let bound = catalog
        .bind_inline(
            Some(&inline),
            internal::NetworkInspectionProfile::HttpTlsSni,
            None,
        )
        .unwrap();
    let resolved = source.resolve(&bound.effective.to_string()).unwrap();
    assert_eq!(resolved.effective, bound.effective);
    assert_eq!(resolved.restrictions.len(), 1);
    assert!(resolved.grants.is_none());
    assert!(resolved.inspected);
    // The worker is sent each document once, and what composes them under the admission's digest.
    let twice = ResolvedPolicy {
        grants: Some(resolved.restrictions.clone()),
        ..resolved.clone()
    };
    let digest = resolved.restrictions[0].digest().to_string();
    for (policy, grants) in [(&resolved, None), (&twice, Some(&digest))] {
        assert_eq!(policy.documents().len(), 1);
        let stated = policy.stated("named");
        assert_eq!(
            (stated.digest.as_str(), stated.restrictions),
            ("named", vec![digest.clone()])
        );
        assert_eq!(stated.has_grants, grants.is_some());
        assert_eq!(stated.grants.first(), grants);
    }
    // A digest no start bound leaves the slot denied.
    assert!(source.resolve(DIGEST).is_none());
}

fn transfer(
    previous: &EgressAdmission,
    revision: u64,
) -> agentrun_node::subsystems::PolicyTransfer {
    let mut next = previous.clone();
    next.mark = previous.mark + 1;
    next.admission = previous.admission + 1;
    next.policy_digest = narrow_digest();
    agentrun_node::subsystems::PolicyTransfer {
        operation: [7; 16],
        fence: [9; 32],
        revision,
        previous_revision: revision - 1,
        serial: revision,
        previous: previous.clone(),
        next,
        deadline: std::time::Instant::now() + std::time::Duration::from_millis(200),
    }
}

fn open_marks(node: &Node) -> Vec<u32> {
    let state = node.kernel.state.lock();
    state
        .elements
        .keys()
        .filter(|(table, set, _)| table.starts_with("ar_marks_") && set == "open")
        .map(|(_, _, key)| u32::from_ne_bytes(key[..4].try_into().unwrap()))
        .collect()
}

fn hub_open(node: &Node) -> Vec<u32> {
    node.kernel
        .state
        .lock()
        .hub_elements
        .iter()
        .filter(|(set, _)| set == "open")
        .map(|(_, key)| u32::from_ne_bytes(key[..4].try_into().unwrap()))
        .collect()
}

/// A node with one run admitted under `DIGEST` at mark `0x8000_0001`.
fn admitted() -> (Node, EgressAdmission) {
    let node = node(Arc::new(OnePolicy), 0, true);
    node.native.lend(sandbox(), 2, 1).unwrap();
    let first = admission(0x8000_0001, 2);
    node.native.assign(&first).unwrap();
    node.native.admit(&first).unwrap();
    assert_eq!(open_marks(&node), vec![0x8000_0001]);
    assert_eq!(hub_open(&node), vec![0x8000_0001]);
    (node, first)
}

#[test]
fn a_live_update_stages_commits_and_reads_its_evidence_back() {
    use agentrun_node::subsystems::PolicyStep;
    let (node, first) = admitted();
    assert!(node.native.transfers_policy());
    let transfer = transfer(&first, 2);
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Stage)
        .unwrap();
    let staged = node.native.policy_evidence(sandbox()).unwrap().unwrap();
    assert_eq!(
        (staged.phase, staged.revision, staged.mark),
        ('s', 2, 0x8000_0002)
    );
    // Nothing is permitted to the replacement yet.
    assert_eq!(open_marks(&node), vec![0x8000_0001]);
    // The commit's answer is lost: the evidence proves it, and the plane moves on.
    node.kernel.state.lock().lose_root = Some("a live update's commit");
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Commit)
        .unwrap();
    let committed = node.native.policy_evidence(sandbox()).unwrap().unwrap();
    assert_eq!(committed.phase, 'a');
    assert_eq!(committed.operation, [7; 16]);
    assert_eq!(committed.digest, narrow_digest());
    assert_eq!(open_marks(&node), vec![0x8000_0002]);
    assert_eq!(hub_open(&node), vec![0x8000_0002]);
    // The interception follows the new profile: inspected now, and no longer DNS alone.
    {
        let state = node.kernel.state.lock();
        let sets: Vec<&str> = state
            .hub_elements
            .iter()
            .filter(|(set, _)| set.starts_with("intercept_"))
            .map(|(set, _)| set.as_str())
            .collect();
        assert_eq!(sets, vec!["intercept_inspected"]);
    }
    // The plane permits the replacement: a feed's restatement names it.
    let permitted: Vec<u32> = node.net.admissions().iter().map(|a| a.mark).collect();
    assert_eq!(permitted, vec![0x8000_0002]);
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Settle)
        .unwrap();
    assert!(
        node.kernel
            .state
            .lock()
            .root
            .contains(&"a live update's hold")
    );
}

#[test]
fn a_refused_commit_is_abandoned_and_the_gate_that_stood_stays() {
    use agentrun_node::subsystems::PolicyStep;
    let (node, first) = admitted();
    let transfer = transfer(&first, 2);
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Stage)
        .unwrap();
    node.kernel.state.lock().fail_root = Some("a live update's commit");
    assert!(
        node.native
            .policy_step(sandbox(), &transfer, PolicyStep::Commit)
            .is_err()
    );
    // The hub gate moved before the root refused: the abandon moves it back.
    assert_eq!(hub_open(&node), vec![0x8000_0002]);
    node.kernel.state.lock().fail_root = None;
    // With no worker connected, the transfer's close is not acknowledged; the abandon goes on.
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Abandon)
        .unwrap();
    assert_eq!(open_marks(&node), vec![0x8000_0001]);
    assert_eq!(hub_open(&node), vec![0x8000_0001]);
    let restored = node.native.policy_evidence(sandbox()).unwrap().unwrap();
    assert_eq!(
        (restored.phase, restored.revision, restored.mark),
        ('a', 1, 0x8000_0001)
    );
    assert_eq!(
        restored.digest,
        OnePolicy.resolve(DIGEST).unwrap().effective.to_string()
    );
}

#[test]
fn a_worker_step_with_no_connected_feed_fails_and_a_close_cuts_both_marks() {
    use agentrun_node::subsystems::PolicyStep;
    let (node, first) = admitted();
    let transfer = transfer(&first, 2);
    let error = node
        .native
        .policy_step(sandbox(), &transfer, PolicyStep::Prepare)
        .unwrap_err();
    assert!(error.to_string().contains("not connected"), "{error}");
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Stage)
        .unwrap();
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Commit)
        .unwrap();
    node.native
        .policy_step(sandbox(), &transfer, PolicyStep::Close)
        .unwrap();
    assert!(open_marks(&node).is_empty());
    assert!(hub_open(&node).is_empty());
    assert_eq!(
        node.native
            .policy_evidence(sandbox())
            .unwrap()
            .unwrap()
            .phase,
        'c'
    );
    // Both admissions are retiring until their worker confirms.
    assert!(node.net.admissions().is_empty());
}

#[test]
fn a_close_that_one_namespace_refuses_cuts_the_other_and_retires_both_admissions() {
    use agentrun_node::subsystems::PolicyStep;
    let close = "a live update's close";
    for (hub, root) in [(Some(close), None), (None, Some(close))] {
        let (node, first) = admitted();
        let transfer = transfer(&first, 2);
        let step = |step| node.native.policy_step(sandbox(), &transfer, step);
        step(PolicyStep::Stage).unwrap();
        step(PolicyStep::Commit).unwrap();
        {
            let mut state = node.kernel.state.lock();
            (state.fail_hub, state.fail_root) = (hub, root);
        }
        assert!(step(PolicyStep::Close).is_err());
        // Whichever refused, the host passes neither mark.
        assert!(open_marks(&node).is_empty());
        assert_eq!(hub_open(&node).is_empty(), hub.is_none());
        assert!(node.net.admissions().is_empty());
        // The close is asked again until both hold it.
        {
            let mut state = node.kernel.state.lock();
            (state.fail_hub, state.fail_root) = (None, None);
        }
        step(PolicyStep::Close).unwrap();
        assert!(hub_open(&node).is_empty());
        let evidence = node.native.policy_evidence(sandbox()).unwrap().unwrap();
        assert_eq!(evidence.phase, 'c');
    }
}

#[test]
fn an_abandon_the_hub_refuses_cuts_the_replacement_on_the_host_all_the_same() {
    use agentrun_node::subsystems::PolicyStep;
    let (node, first) = admitted();
    let transfer = transfer(&first, 2);
    let step = |step| node.native.policy_step(sandbox(), &transfer, step);
    step(PolicyStep::Stage).unwrap();
    step(PolicyStep::Commit).unwrap();
    assert_eq!(open_marks(&node), vec![0x8000_0002]);
    node.kernel.state.lock().fail_hub = Some("a live update's hub gate");
    assert!(step(PolicyStep::Abandon).is_err());
    assert!(!open_marks(&node).contains(&0x8000_0002));
    let evidence = node.native.policy_evidence(sandbox()).unwrap().unwrap();
    assert_eq!((evidence.phase, evidence.mark), ('a', 0x8000_0001));
}

#[test]
fn a_vm_of_the_native_network_takes_the_guest_mac_and_the_fixed_guest_link() {
    let dir = tempfile::tempdir().unwrap();
    let settings = settings(dir.path(), 0, 0, 0);
    let guest = settings.native_guest().unwrap();
    assert_eq!(guest.nic.mac.octets(), agentrun_net::GUEST_MAC);
    assert_eq!(guest.nic.queue_pairs, 1);
    assert_eq!(guest.network.gateway_mac, agentrun_net::GATEWAY_MAC);
    assert_eq!(guest.network.mtu, settings.plan.mtu);
    let v4 = guest.network.ipv4.unwrap();
    assert_eq!(v4.address.to_string(), "169.254.0.21");
    assert_eq!(v4.prefix, 30);
    assert_eq!(v4.gateway.to_string(), "169.254.0.22");
    assert_eq!(guest.network.dns, Some(v4.gateway));
    if let Some(v6) = guest.network.ipv6 {
        assert_eq!(v6.prefix, 126);
    }
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::{NodeId, SandboxId, Uuid};
use agentrun_network_policy::CanonicalPolicy;
use agentrun_node::egress::{
    EgressSupervisor, SupervisorSettings, WorkerGroup, WorkerLauncher, WorkerVersion,
};
use agentrun_node::subsystems::{EgressAdmission, NetPlane, NetworkPlane, NoLink};
use agentrun_node::{StandingBinding, StandingSlot};
use agentrun_node_config::NodeConfiguration;

use super::testkit::{FakeKernel, settings, settings_with};
use super::{NativeHost, NativeNetwork, NativeSettings, NoPolicies, PolicySource, ResolvedPolicy};
use crate::topology::SlotTopology;

/// The process ended at each step of its network's work.
#[path = "native/killed.test.rs"]
mod killed;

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

/// Until when a start of these tests waits for its slot.
fn soon() -> std::time::Instant {
    std::time::Instant::now() + std::time::Duration::from_secs(10)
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
    let settings = settings(dir.path(), low, 8, 2);
    composed_of(settings, dir, kernel, policies, standing, slots, supervised)
}

/// The same of `settings`.
fn composed_of(
    settings: NativeSettings,
    dir: tempfile::TempDir,
    kernel: FakeKernel,
    policies: Arc<dyn PolicySource>,
    standing: &[StandingBinding],
    slots: &[StandingSlot],
    supervised: bool,
) -> crate::error::Result<Node> {
    let (net, native) = network_over(settings, dir.path(), &kernel, policies, standing, slots)?;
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

/// The network of a process whose state is under `dir` and whose host is `kernel`.
fn network_over(
    settings: NativeSettings,
    dir: &std::path::Path,
    kernel: &FakeKernel,
    policies: Arc<dyn PolicySource>,
    standing: &[StandingBinding],
    slots: &[StandingSlot],
) -> crate::error::Result<(Arc<NetPlane>, Arc<NativeNetwork>)> {
    let host = NativeHost::over(settings, Arc::new(kernel.clone()))?;
    network_of(host, dir, policies, standing, slots)
}

/// The network of a process whose state is under `dir`, over the claimed `host`.
fn network_of(
    host: NativeHost,
    dir: &std::path::Path,
    policies: Arc<dyn PolicySource>,
    standing: &[StandingBinding],
    slots: &[StandingSlot],
) -> crate::error::Result<(Arc<NetPlane>, Arc<NativeNetwork>)> {
    let hub = dir.join("arhub");
    std::fs::write(&hub, b"").unwrap();
    let net = Arc::new(NetPlane::new(dir, Arc::new(NoLink)));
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
        &dir.join("run"),
    )?;
    Ok((net, native))
}

/// Ends the node's process as a stop does.
fn stop(node: &Node) {
    node.native.close();
    node.native.record();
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
        ["the policy table's install", "the host gates' seal"]
    );
    assert_eq!(state.hub, vec!["the hub's seal"]);
}

/// What the store of a stopped process says of the sandbox's run `generation`.
fn standing(generation: u64, digest: &str) -> StandingBinding {
    StandingBinding {
        sandbox: sandbox(),
        generation,
        mark: 0x8000_0001,
        policy_digest: digest.to_owned(),
        flows: None,
    }
}

/// The keys of the hub's and the claim table's elements.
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
fn a_guest_that_outlives_a_restart_is_bound_again_by_the_seal_itself() {
    let first = node(Arc::new(OnePolicy), 0, false);
    first.native.lend(sandbox(), 2, 1, soon()).unwrap();
    NetworkPlane::bind(first.native.as_ref(), sandbox(), 2, &narrow_digest()).unwrap();
    let held = first.native.slots().claimed(&sandbox()).unwrap();
    (first.native)
        .open_gates(
            &admission(0x8000_0001, 2),
            held.1.generation,
            agentrun_net::nft::model::Transaction::new(),
        )
        .unwrap();
    let before = elements_of(&first.kernel);
    assert!(!before.0.is_empty() && !before.1.is_empty());
    stop(&first);
    let Node { dir, kernel, .. } = first;
    {
        let mut state = kernel.state.lock();
        state.hub.clear();
        state.root.clear();
        // What stands in the tables after the start is what the start's own seal wrote.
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
        assert_eq!(
            state.root,
            ["the policy table's install", "the host gates' seal"]
        );
    }
    // The run's end releases what the seal bound: it goes with the slot's next step.
    next.native.release(sandbox()).unwrap();
    next.native.feeds().confirm((1, 0x8000_0001));
    assert!(next.native.bound.lock().is_empty());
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
        node.native.lend(sandbox(), 2, 1, soon()).unwrap();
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
        stop(&first);
        let Node { dir, kernel, .. } = first;
        let mut run = standing(2, DIGEST);
        run.flows = rate.map(|rate| agentrun_domain::FlowLimits::new(Some(rate), None).unwrap());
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
    first.native.lend(sandbox(), 2, 1, soon()).unwrap();
    NetworkPlane::bind(first.native.as_ref(), sandbox(), 2, &narrow_digest()).unwrap();
    let held = first.native.slots().claimed(&sandbox()).unwrap();
    let slot = NetworkPlane::held_slot(first.native.as_ref(), sandbox(), 2).unwrap();
    assert!(NetworkPlane::lost_slot(first.native.as_ref(), sandbox(), 3));
    (first.native)
        .open_gates(
            &admission(0x8000_0001, 2),
            held.1.generation,
            agentrun_net::nft::model::Transaction::new(),
        )
        .unwrap();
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
    // The purge at start keeps what the slot taken over holds.
    let purges = next.kernel.state.lock().purges.clone();
    let expected = agentrun_net::Purge::new([held.1.generation.zone.get()]);
    assert_eq!(purges, [expected]);
}

#[test]
fn the_gates_of_a_run_that_ended_with_the_process_do_not_stay_open() {
    let (first, _) = admitted();
    assert_eq!(
        (open_marks(&first), hub_open(&first)),
        (vec![0x8000_0001], vec![0x8000_0001])
    );
    stop(&first);
    let Node { dir, kernel, .. } = first;
    // Nothing of it stands in the store: the worker that serves it still is cut at once.
    let next = node_over(dir, kernel, Arc::new(OnePolicy), &[], 0, false);
    assert!(open_marks(&next).is_empty() && hub_open(&next).is_empty());
    let state = next.kernel.state.lock();
    assert!(
        !state
            .hub_elements
            .iter()
            .any(|(set, _)| set == "guest_open")
    );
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
        first.native.lend(sandbox(), 2, 1, soon()).unwrap();
        NetworkPlane::bind(first.native.as_ref(), sandbox(), 2, DIGEST).unwrap();
        stop(&first);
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
    let lent = node.native.lend(sandbox(), 3, 1, soon()).unwrap().unwrap();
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
    assert!(node.native.lend(sandbox(), 3, 2, soon()).is_err());
}

/// An export asked of a worker that is not connected fails, and is in the next statement of
/// its admission all the same: a worker may have taken it, and its answer been lost.
#[test]
fn an_export_is_stated_from_the_ask_on_whatever_the_worker_answers() {
    use std::time::{Duration, Instant};

    use agentrun_node::subsystems::{ExportTableEntry, ExportTree};

    let node = node(Arc::new(NoPolicies), 0, false);
    node.native.lend(sandbox(), 3, 1, soon()).unwrap();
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
    node.native.lend(sandbox(), 2, 1, soon()).unwrap();
    let first = admission(0x8000_0001, 2);
    node.native.assign(&first).unwrap();
    node.native.admit(&first).unwrap();
    {
        // One transaction of the hub binds the run and opens its gates.
        let state = node.kernel.state.lock();
        assert_eq!(state.hub.last(), Some(&"an admission's hub gates"));
        assert!(!state.hub.contains(&"a binding's interception"));
        assert_eq!(state.root.last(), Some(&"an admission's host gate"));
        let has = |set: &str| state.hub_elements.iter().any(|(of, _)| of == set);
        assert!(has("intercept_dns") && has("guest_open") && has("open"));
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
    // The worker's confirmation makes the released slot ready.
    assert_eq!(node.native.slots().counts().released, 1);
    let recycled = || {
        node.native.slots().work_once();
        let state = node.kernel.state.lock();
        state.hub.contains(&"a slot's recycle")
    };
    assert!(!recycled());
    node.native.feeds().confirm((1, 0x8000_0001));
    assert_eq!(node.native.feeds().counts(), (0, 0));
    assert!(recycled());
}

#[test]
fn a_run_bound_with_no_admission_opens_no_gate_and_its_admission_binds_nothing_again() {
    let node = node(Arc::new(OnePolicy), 0, true);
    node.native.lend(sandbox(), 2, 1, soon()).unwrap();
    // The plane's binding with no admission, not the slot's own.
    NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, DIGEST).unwrap();
    {
        let mut state = node.kernel.state.lock();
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
    assert!(!state.hub.contains(&"a binding's interception"));
    assert!(state.hub.contains(&"an admission's hub gates"));
    assert!(state.root.contains(&"an admission's host gate"));
}

#[test]
fn a_binding_with_no_admission_of_a_policy_no_source_resolves_is_refused() {
    let node = node(Arc::new(NoPolicies), 0, true);
    node.native.lend(sandbox(), 2, 1, soon()).unwrap();
    let error = NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, DIGEST).unwrap_err();
    assert!(
        format!("{error:?}").contains("no content resolves"),
        "{error:?}"
    );
    let state = node.kernel.state.lock();
    assert!(!state.hub.contains(&"a binding's interception"));
}

#[test]
fn a_policy_no_source_resolves_leaves_the_slot_denied() {
    let node = node(Arc::new(NoPolicies), 0, true);
    node.native.lend(sandbox(), 1, 1, soon()).unwrap();
    let first = admission(0x8000_0001, 1);
    node.native.assign(&first).unwrap();
    // The open fails: no admission stands over a slot that denies everything.
    let error = node.native.admit(&first).unwrap_err();
    assert!(
        format!("{error:?}").contains("no content resolves"),
        "{error:?}"
    );
    let state = node.kernel.state.lock();
    assert!(!state.hub.contains(&"a binding's interception"));
    assert!(!state.hub.contains(&"an admission's hub gates"));
}

#[test]
fn a_refused_bind_or_gate_fails_the_open_and_a_refused_cut_fails_the_retirement() {
    let node = node(Arc::new(OnePolicy), 0, true);
    node.native.lend(sandbox(), 2, 1, soon()).unwrap();
    let first = admission(0x8000_0001, 2);
    node.native.assign(&first).unwrap();
    // The host's gate is the first: where it is refused, the hub is asked nothing.
    node.kernel.state.lock().fail_root = Some("an admission's host gate");
    assert!(node.native.admit(&first).is_err());
    node.kernel.state.lock().fail_root = None;
    assert!(hub_open(&node).is_empty());
    // A hub that refuses binds nothing: the next admission does. The close of the one that failed
    // cuts what stood open of it.
    node.kernel.state.lock().fail_hub = Some("an admission's hub gates");
    assert!(node.native.admit(&first).is_err());
    assert!(node.native.bound.lock().is_empty());
    node.kernel.state.lock().fail_hub = None;
    node.native.retire(sandbox(), 1, 0x8000_0001).unwrap();
    assert!(open_marks(&node).is_empty());
    node.native.assign(&first).unwrap();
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
    node.native.lend(sandbox(), 1, 1, soon()).unwrap();
    assert_eq!(node.native.release_orphans(), 1);
    assert!(node.native.slots().claimed(&sandbox()).is_none());
}

/// The commit of a row's end gives its run's slot back and asks the kernel nothing: what the hub
/// holds of the run goes with the slot's recycle.
#[test]
fn a_release_asks_nothing_of_the_kernel() {
    let node = node(Arc::new(OnePolicy), 0, false);
    let native = &node.native;
    native.lend(sandbox(), 1, 1, soon()).unwrap();
    NetworkPlane::bind(native.as_ref(), sandbox(), 1, &narrow_digest()).unwrap();
    let (stood, asked) = (
        elements_of(&node.kernel),
        node.kernel.state.lock().hub.len(),
    );
    native.release_slot(sandbox(), 1);
    assert!(native.slots().claimed(&sandbox()).is_none());
    assert_eq!(elements_of(&node.kernel), stood);
    assert_eq!(node.kernel.state.lock().hub.len(), asked);
    native.slots().work_once();
    let left = elements_of(&node.kernel);
    let interception = |(set, _): &&(String, Vec<u8>)| set.starts_with("intercept");
    assert_eq!(stood.0.iter().filter(interception).count(), 1);
    assert_eq!(left.0.iter().filter(interception).count(), 0);
}

/// A run's VMM was born with the queue of its slot, so another slot would serve nobody: an
/// admission or a binding of a run that lost its own is refused, and takes none.
#[test]
fn no_run_is_admitted_or_bound_without_the_slot_its_vm_was_lent() {
    let node = node(Arc::new(OnePolicy), 1, true);
    let first = admission(0x8000_0001, 2);
    node.native.assign(&first).unwrap();
    let error = node.native.admit(&first).unwrap_err();
    assert!(
        format!("{error:?}").contains("holds no network slot"),
        "{error:?}"
    );
    assert!(NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, DIGEST).is_err());
    let counts = node.native.slots().counts();
    assert_eq!((counts.held, node.kernel.state.lock().made), (0, 0));
    // Nor is it served by the slot of another run of the sandbox.
    node.native.lend(sandbox(), 3, 1, soon()).unwrap();
    assert!(node.native.admit(&first).is_err());
    assert!(open_marks(&node).is_empty());
}

/// An admission of an ended run that is closed after the sandbox's next run began cuts its own
/// mark, and the next run's guest goes on.
#[test]
fn a_late_close_of_an_ended_run_leaves_the_gate_of_the_next_one() {
    let (node, _) = admitted();
    node.native.lend(sandbox(), 3, 1, soon()).unwrap();
    let second = admission(0x8000_0002, 3);
    node.native.retire(sandbox(), 1, 0x8000_0001).unwrap();
    node.native.feeds().confirm((1, 0x8000_0001));
    node.native.assign(&second).unwrap();
    node.native.admit(&second).unwrap();
    let opened = elements_of(&node.kernel);
    node.native.retire(sandbox(), 1, 0x8000_0001).unwrap();
    assert_eq!(elements_of(&node.kernel), opened);
    assert_eq!(hub_open(&node), vec![0x8000_0002]);
}

#[test]
fn a_late_release_of_an_ended_run_leaves_the_next_run_its_slot_and_its_binding() {
    let node = node(Arc::new(OnePolicy), 0, false);
    let native = &node.native;
    let start = |run| {
        native.lend(sandbox(), run, 1, soon()).unwrap();
        NetworkPlane::bind(native.as_ref(), sandbox(), run, &narrow_digest()).unwrap();
        native.slots().claimed(&sandbox()).unwrap()
    };
    let first = start(1);
    // The sandbox resumes before the release of the paused run is looked at.
    let second = start(2);
    assert_ne!(first.1.generation, second.1.generation);
    native.release_slot(sandbox(), 1);
    assert_eq!(native.slots().claimed(&sandbox()), Some(second));
    assert_eq!(native.bound.lock().get(&sandbox()).unwrap().run, 2);
    // Its own release takes both.
    native.release_slot(sandbox(), 2);
    assert_eq!(native.slots().claimed(&sandbox()), None);
    assert!(native.bound.lock().is_empty());
}

/// The binding an ended run left goes with that run's slot, whatever the next run did by then.
#[test]
fn the_binding_an_ended_run_left_goes_with_its_slot() {
    let node = node(Arc::new(OnePolicy), 0, false);
    let native = &node.native;
    native.lend(sandbox(), 1, 1, soon()).unwrap();
    let unbound = elements_of(&node.kernel);
    NetworkPlane::bind(native.as_ref(), sandbox(), 1, &narrow_digest()).unwrap();
    let bound = elements_of(&node.kernel);
    assert_eq!(bound.1, unbound.1, "a binding is the hub's alone");
    let intercepted: Vec<_> = bound.0.difference(&unbound.0).collect();
    assert!(!intercepted.is_empty());
    let left = || {
        let now = elements_of(&node.kernel);
        let left = intercepted.iter().filter(|held| now.0.contains(**held));
        left.count()
    };
    native.lend(sandbox(), 2, 1, soon()).unwrap();
    assert_eq!(left(), intercepted.len());
    native.slots().work_once();
    assert_eq!(left(), 0);
    assert_eq!(native.slots().claimed(&sandbox()).unwrap().0, 2);
}

#[test]
fn a_run_whose_vm_is_held_keeps_its_slot_until_the_hold_ends() {
    use agentrun_node_store::NodeState;
    let node = node(Arc::new(NoPolicies), 0, false);
    let native = &node.native;
    let slot = || native.slots().claimed(&sandbox()).map(|(run, _)| run);
    let paused = |state| native.gives_back(&sandbox(), Some(state));
    native.lend(sandbox(), 1, 1, soon()).unwrap();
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
    native.lend(sandbox(), 2, 1, soon()).unwrap();
    native.held_ended(sandbox());
    assert_eq!(slot(), Some(2));
}

#[test]
fn the_sweep_deletes_what_retired_generations_left_and_frees_them() {
    let node = node_to_sweep(true);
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

/// A slot's recycle and its destruction remove its elements themselves: only what a failed step
/// or a live update may have left is asked for again.
#[test]
fn a_sweep_asks_for_the_elements_of_dirty_generations_alone() {
    let node = node_to_sweep(false);
    let asked = |node: &Node| {
        let state = node.kernel.state.lock();
        (state.hub.len(), state.root.len())
    };
    let before = asked(&node);
    assert_eq!(node.native.sweep_once(), Some(true));
    assert_eq!(asked(&node), before);
    assert_eq!(
        node.kernel.state.lock().sweeps,
        vec![agentrun_net::SWEEP_BATCH]
    );
}

/// A node whose first batch of generations waits for the sweep, each `dirty` or none.
fn node_to_sweep(dirty: bool) -> Node {
    let node = node(Arc::new(NoPolicies), 0, false);
    node.native.slots().leave(agentrun_net::SWEEP_BATCH, dirty);
    assert_eq!(node.native.slots().sweeping(), agentrun_net::SWEEP_BATCH);
    node
}

fn element_transactions(node: &Node) -> usize {
    let state = node.kernel.state.lock();
    let elements = |what: &&&str| **what == "a sweep's hub elements";
    state.hub.iter().filter(elements).count()
}

#[test]
fn a_sweep_removes_elements_a_bounded_chunk_a_transaction() {
    let node = node_to_sweep(true);
    assert_eq!(node.native.sweep_once(), Some(true));
    let chunks = agentrun_net::SWEEP_BATCH / agentrun_net::PURGE_BATCH;
    assert_eq!(element_transactions(&node), chunks);
    // A chunk that fails is tried again in halves in the same pass.
    let node = node_to_sweep(true);
    node.kernel.state.lock().fail_hub_after = Some(("a sweep's hub elements", 1));
    assert_eq!(node.native.sweep_once(), Some(true));
    assert_eq!(element_transactions(&node), chunks + 1);
    assert_eq!(node.native.slots().sweeping(), 0);
}

#[test]
fn elements_that_no_transaction_removes_are_the_hosts_failure() {
    let node = node_to_sweep(true);
    node.kernel.state.lock().fail_hub = Some("a sweep's hub elements");
    assert_eq!(node.native.sweep_once(), Some(false));
    assert_eq!(node.native.slots().sweeping(), agentrun_net::SWEEP_BATCH);
    assert_eq!(node.native.slots().set_apart(), 0);
    assert_eq!(node.native.sweep_once(), None);
}

#[test]
fn an_object_the_kernel_never_deletes_keeps_its_own_generation_alone() {
    let node = node_to_sweep(true);
    node.kernel.state.lock().stuck.insert(7);
    assert_eq!(node.native.sweep_once(), Some(false));
    assert_eq!(
        node.native.slots().sweeping(),
        0,
        "every other is given back"
    );
    assert_eq!(node.native.slots().set_apart(), 1);
    assert_eq!(node.native.sweep_once(), None, "it is not tried at once");
    // Where the kernel keeps something of every generation of a pass, none is set apart.
    let node = node_to_sweep(true);
    let every = 1..=agentrun_net::SWEEP_BATCH as u16;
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
    stop(&node);
    let record = node.dir.path().join("system").join(super::STOCK_RECORD);
    assert!(record.exists());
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
    node.native.lend(sandbox(), 2, 1, soon()).unwrap();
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
    // The run's end takes its evidence with the sweep. Of all this the policy table saw nothing:
    // the start wrote it once.
    node.native.release(sandbox()).unwrap();
    assert_eq!(node.kernel.state.lock().policy_writes, 1);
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

/// The direct routes of [`trusting`]'s node: the bits 1, 2 and 4.
const TRUSTED: [&str; 3] = ["20.1.0.0/16:443", "20.2.0.0/16:443", "20.3.0.0/16:443"];

/// Policies by what they allow: the networks of [`TRUSTED`] that their digest names (`1`, `2`, `3`),
/// by a profile that inspects where it ends in `i`.
struct Networks;

impl PolicySource for Networks {
    fn resolve(&self, digest: &str) -> Option<ResolvedPolicy> {
        let networks: Vec<String> = digest
            .chars()
            .filter(char::is_ascii_digit)
            .map(|network| format!("\"20.{network}.0.0/16\""))
            .collect();
        let document = format!(
            r#"{{"allow": {{"mode": "rules", "rules": [{{"transport": "tcp", "cidrs": [{}], "ports": [{{"first": 1, "last": 65535}}]}}]}}, "deny": []}}"#,
            networks.join(", ")
        );
        let document = CanonicalPolicy::from_json(document.as_bytes()).unwrap();
        Some(ResolvedPolicy {
            effective: *document.digest(),
            restrictions: vec![Arc::new(document)],
            grants: None,
            inspected: digest.ends_with('i'),
            dns: Vec::new(),
        })
    }
}

/// A node with direct routes, over `standing` in its store.
fn trusting(dir: tempfile::TempDir, kernel: FakeKernel, standing: &[StandingBinding]) -> Node {
    let settings = settings_with(dir.path(), 0, 8, 2, &TRUSTED).unwrap();
    composed_of(
        settings,
        dir,
        kernel,
        Arc::new(Networks),
        standing,
        &[],
        true,
    )
    .unwrap()
}

/// An admission of run 2 under `digest`, its guest's open flows counted where `own_limit`.
fn admission_under(digest: &str, own_limit: bool) -> EgressAdmission {
    let limits = || agentrun_domain::FlowLimits::new(None, Some(64)).unwrap();
    EgressAdmission {
        policy_digest: digest.into(),
        flows: own_limit.then(limits),
        ..admission(0x8000_0001, 2)
    }
}

/// A node whose one run is admitted so.
fn trusting_with(digest: &str, own_limit: bool) -> (Node, EgressAdmission) {
    let node = trusting(tempfile::tempdir().unwrap(), FakeKernel::default(), &[]);
    node.native.lend(sandbox(), 2, 1, soon()).unwrap();
    NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, digest).unwrap();
    let admission = admission_under(digest, own_limit);
    node.native.assign(&admission).unwrap();
    node.native.admit(&admission).unwrap();
    (node, admission)
}

/// The direct routes that the hub gives the one guest: a bit for each.
fn given(node: &Node) -> Option<u32> {
    let state = node.kernel.state.lock();
    let words: Vec<u32> = state
        .hub_data
        .iter()
        .filter(|((map, _), _)| map.starts_with("direct_"))
        .map(|(_, word)| u32::from_ne_bytes(word[..4].try_into().unwrap()))
        .collect();
    assert!(words.len() < 2, "{words:?}");
    words.first().copied()
}

#[test]
fn a_guest_is_given_the_direct_routes_its_policy_allows_whole() {
    for (digest, own_limit, expected) in [
        ("1", false, Some(0b001)),
        ("13", false, Some(0b101)),
        // Nothing of the list, a profile that inspects, and a limit that the worker counts.
        ("7", false, None),
        ("123i", false, None),
        ("123", true, None),
    ] {
        let (node, admission) = trusting_with(digest, own_limit);
        assert_eq!(given(&node), expected, "{digest} {own_limit}");
        // Told again, the binding stays as it is.
        NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, digest).unwrap();
        node.native.admit(&admission).unwrap();
        assert_eq!(given(&node), expected, "{digest} {own_limit}");

        // A start gives the same to the run that goes on.
        stop(&node);
        let Node { dir, kernel, .. } = node;
        let mut run = standing(2, digest);
        run.flows = admission.flows;
        let next = trusting(dir, kernel, &[run]);
        assert_eq!(
            given(&next),
            expected,
            "{digest} {own_limit}, after a start"
        );
    }
}

#[test]
fn a_start_without_direct_routes_leaves_none_and_a_guest_that_ended_has_none() {
    let stopped = || {
        let (node, _) = trusting_with("12", false);
        stop(&node);
        let Node { dir, kernel, .. } = node;
        // What the maps hold after the start is what the start's own seal wrote: the install
        // empties those that its rules read.
        kernel.state.lock().hub_data.clear();
        (dir, kernel)
    };
    let (dir, kernel) = stopped();
    let runs = [standing(2, "12")];
    let next = node_over(dir, kernel, Arc::new(Networks), &runs, 0, true);
    assert_eq!(given(&next), None);

    let (dir, kernel) = stopped();
    assert_eq!(given(&trusting(dir, kernel, &[])), None);
}

#[test]
fn an_update_takes_the_direct_routes_it_refuses_with_the_gate_and_gives_its_own_after_it() {
    use agentrun_node::subsystems::PolicyStep;
    for (next, both, after) in [
        ("23", Some(0b010), Some(0b110)),
        ("3", None, Some(0b100)),
        ("123i", None, None),
    ] {
        let (node, first) = trusting_with("12", false);
        let mut transfer = transfer(&first, 2);
        transfer.next.policy_digest = next.into();
        let step = |step| node.native.policy_step(sandbox(), &transfer, step);
        step(PolicyStep::Stage).unwrap();
        assert_eq!(given(&node), Some(0b011));

        // The gate moved and the commit did not: what both policies allow is all the guest has.
        node.kernel.state.lock().fail_root = Some("a live update's commit");
        assert!(step(PolicyStep::Commit).is_err());
        assert_eq!(given(&node), both, "{next}");
        // Given up, the policy that stands gives its own again.
        node.kernel.state.lock().fail_root = None;
        step(PolicyStep::Abandon).unwrap();
        assert_eq!(given(&node), Some(0b011), "{next}");
        NetworkPlane::bind(node.native.as_ref(), sandbox(), 2, "12").unwrap();
        assert_eq!(given(&node), Some(0b011), "{next}");

        step(PolicyStep::Stage).unwrap();
        // What the next policy adds is refused: the guest keeps what both allow.
        node.kernel.state.lock().fail_hub = Some("an update's interception");
        step(PolicyStep::Commit).unwrap();
        assert_eq!(given(&node), both, "{next}");
        node.kernel.state.lock().fail_hub = None;
        step(PolicyStep::Abandon).unwrap();
        assert_eq!(given(&node), Some(0b011), "{next}");

        step(PolicyStep::Stage).unwrap();
        step(PolicyStep::Commit).unwrap();
        assert_eq!(given(&node), after, "{next}");
    }
}

#[test]
fn an_update_leaves_a_guest_whose_open_flows_are_counted_without_a_direct_route() {
    use agentrun_node::subsystems::PolicyStep;
    let (node, first) = trusting_with("12", true);
    let mut transfer = transfer(&first, 2);
    transfer.next.policy_digest = "123".into();
    for step in [PolicyStep::Stage, PolicyStep::Commit] {
        node.native.policy_step(sandbox(), &transfer, step).unwrap();
        assert_eq!(given(&node), None);
    }
}

#[test]
fn a_direct_route_to_what_is_denied_or_without_its_ports_stops_the_start() {
    let dir = tempfile::tempdir().unwrap();
    for selector in [
        // A private range is denied until the operator opens it.
        "10.1.0.0/16:443",
        "20.1.0.0/16",
        "20.1.0.0/16:53",
    ] {
        let error = settings_with(dir.path(), 0, 8, 2, &[selector]).unwrap_err();
        let error = error.to_string();
        assert!(
            error.starts_with("network.native.trusted_direct")
                || error.contains("network.native.trusted_direct: "),
            "{selector}: {error}"
        );
    }
}

#[test]
fn a_vm_of_the_native_network_takes_the_guest_mac_and_the_fixed_guest_link() {
    let dir = tempfile::tempdir().unwrap();
    let settings = settings(dir.path(), 0, 0, 0);
    let guest = settings.native_guest().unwrap();
    assert_eq!(guest.nic.mac.octets(), agentrun_net::GUEST_MAC);
    // An agent that sets its network itself knows its NIC by it.
    assert_eq!(agentrun_net::GUEST_MAC, agentrun_guest_wire::GUEST_MAC);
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
    // What the boot line tells the guest is what its NIC is saved with.
    let link = guest.nic.link.unwrap();
    assert_eq!(link.mtu, guest.network.mtu);
    assert_eq!(link.gateway_mac.octets(), guest.network.gateway_mac);
    let kept = link.ipv4.unwrap();
    assert_eq!(
        (kept.address, kept.prefix, kept.gateway),
        (v4.address, v4.prefix, v4.gateway)
    );
    assert_eq!(link.ipv6.is_some(), guest.network.ipv6.is_some());
}

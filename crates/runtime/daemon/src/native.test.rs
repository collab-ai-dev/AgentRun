#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::{NodeId, SandboxId, Uuid};
use agentrun_network_policy::CanonicalPolicy;
use agentrun_node::egress::{
    EgressSupervisor, SupervisorSettings, WorkerGroup, WorkerLauncher, WorkerVersion,
};
use agentrun_node::subsystems::{EgressAdmission, NetPlane, NetworkPlane, NoLink};
use agentrun_node_config::NodeConfiguration;

use super::testkit::{FakeKernel, settings};
use super::{NativeHost, NativeNetwork, NoPolicies, PolicySource, ResolvedPolicy, parse_tables};
use crate::topology::SlotTopology;

const DIGEST: &str = "sha256:bb";

struct OnePolicy;

impl PolicySource for OnePolicy {
    fn resolve(&self, digest: &str) -> Option<ResolvedPolicy> {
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
    let hub = dir.path().join("arhub");
    std::fs::write(&hub, b"").unwrap();
    let kernel = FakeKernel::default();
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
        &dir.path().join("run"),
    )
    .unwrap();
    if supervised {
        let supervisor = Arc::new(EgressSupervisor::new(
            dir.path().join("workers"),
            SupervisorSettings {
                max_executions: 1,
                max_processes: 2,
                spare_groups: 1,
            },
            Arc::new(Launched),
        ));
        supervisor.offer_version(WorkerVersion {
            version: "ab".repeat(32),
            binary: "cd".repeat(32),
        });
        supervisor.prepare().unwrap();
        native.attach_supervisor(supervisor);
    }
    Node {
        dir,
        kernel,
        net,
        native,
    }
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
fn a_policy_no_source_resolves_leaves_the_slot_denied() {
    let node = node(Arc::new(NoPolicies), 0, true);
    let first = admission(0x8000_0001, 1);
    node.native.assign(&first).unwrap();
    node.native.admit(&first).unwrap();
    let state = node.kernel.state.lock();
    assert!(!state.root.contains(&"a binding"));
    assert!(!state.hub.contains(&"a binding's interception"));
    // The gates open: the kernel still drops what no dispatch element admits.
    assert!(state.hub.contains(&"an admission's hub gates"));
}

#[test]
fn slots_of_runs_the_plane_does_not_route_go_back_to_the_stock() {
    let node = node(Arc::new(NoPolicies), 0, false);
    node.native.lend(sandbox(), 1, 1).unwrap();
    assert_eq!(node.native.release_orphans(), 1);
    assert!(node.native.slots().claimed(&sandbox()).is_none());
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
    assert_eq!(node.native.sweep_once(), Some(true));
    assert_eq!(node.native.slots().sweeping(), 0);
    let state = node.kernel.state.lock();
    assert_eq!(state.sweeps, vec![agentrun_net::SWEEP_BATCH]);
    assert!(state.hub.contains(&"a sweep's hub elements"));
    drop(state);
    // Nothing waits: no pass is due.
    assert_eq!(node.native.sweep_once(), None);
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
    // The worker is sent the content, then the binding under the admission's digest.
    let messages = resolved.messages(&bound.effective.to_string());
    assert_eq!(messages.len(), 2);
    // A digest no start bound leaves the slot denied.
    assert!(source.resolve(DIGEST).is_none());
}

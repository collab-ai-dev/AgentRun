#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_error::{ErrorExt as _, InternalCode, StatusCode};
use agentrun_identity::{SandboxId, Tenancy, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_net::AdmissionPhase;
use agentrun_node_store::NodeState;
use serde_json::json;

use super::MOST;
use crate::clock::Clock as _;
use crate::entry::admit::{name_policies, standing};
use crate::entry::reads::BindingPhase;
use crate::policies::{NamedPolicies, PolicyCatalog};
use crate::subsystems::TemplateHooks;
use crate::testing::{FakeNode, live_mount, live_mounts, mounted, mutation, sandbox};
use crate::{
    ArchivedLease, NetworkBinding, PauseRequest, PolicyUpdate, ResumeRequest, StartOptions,
    StartSource, StatedNetwork, WarmBuildRequest,
};

fn tenant() -> TenantId {
    sandbox().tenant()
}

fn document(cidr: &str) -> serde_json::Value {
    json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [cidr]}]},
        "deny": []
    })
}

fn digest_of(cidr: &str) -> String {
    let document = serde_json::from_value(document(cidr)).unwrap();
    let canonical = crate::policies::canonical(&document).unwrap();
    canonical.digest().to_string()
}

fn pin(version: &str, cidr: &str) -> serde_json::Value {
    json!({
        "reference": {"policy_id": "web", "version": version},
        "content_digest": digest_of(cidr),
    })
}

/// What the cell says of the tenant: the versions of its policy `web` with their ranges and
/// states, its epoch, whether it is revoked, and its ceiling.
#[derive(Clone, Copy)]
struct Told<'a> {
    versions: &'a [(&'a str, &'a str, &'a str)],
    epoch: u64,
    revoked: bool,
    ceiling: Option<(&'a str, &'a str)>,
}

const FIRST: (&str, &str) = ("v1", "10.0.0.0/8");
const SECOND: (&str, &str) = ("v2", "10.1.0.0/16");
const NARROW: (&str, &str) = ("top", "10.1.2.0/24");

const ACTIVE: Told<'static> = Told {
    versions: &[
        (FIRST.0, FIRST.1, "active"),
        (SECOND.0, SECOND.1, "active"),
        (NARROW.0, NARROW.1, "active"),
    ],
    epoch: 1,
    revoked: false,
    ceiling: None,
};

const FIRST_REVOKED: Told<'static> = Told {
    versions: &[(FIRST.0, FIRST.1, "revoked")],
    ..ACTIVE
};

/// Has the node's catalog take what the cell says.
fn tell(node: &FakeNode, told: Told<'_>) {
    let catalog = &node.policies;
    let asked: Vec<internal::NetworkPolicyReference> = told
        .versions
        .iter()
        .map(|(version, ..)| internal::NetworkPolicyReference {
            policy_id: "web".to_owned(),
            version: (*version).to_owned(),
        })
        .collect();
    let request = catalog.sync_request(&tenant(), &asked);
    let after = request.cursor.as_ref().map_or(1, |cursor| cursor.after + 1);
    let epoch = "00000000000000000000000000000001";
    let mut answer = json!({
        "catalog": {
            "cursor": {
                "tenant_id": tenant().as_str(), "epoch": epoch, "mode": "changes",
                "after": after, "watermark": after,
            },
            "has_more": false,
            "reset": request.cursor.is_none(),
            "changes": [],
            "required": told.versions.iter().map(|(version, cidr, state)| json!({
                "metadata": {
                    "tenant_id": tenant().as_str(),
                    "reference": {"policy_id": "web", "version": version},
                    "content_digest": digest_of(cidr),
                    "state": state,
                    "revision": after,
                    "catalog_epoch": epoch,
                },
                "document": document(cidr),
            })).collect::<Vec<_>>(),
            "missing": [],
        },
        "mandatory_epoch": told.epoch,
        "revoked": told.revoked,
    });
    if let Some((version, cidr)) = told.ceiling {
        answer["ceiling"] = pin(version, cidr);
    }
    let answer = serde_json::from_value(answer).unwrap();
    catalog.apply_sync(&tenant(), &request, &answer).unwrap();
}

/// A start's network under the version `(version, range)` at `epoch`, as its caller states it.
fn network_of(node: &FakeNode, (version, cidr): (&str, &str), epoch: u64) -> NetworkBinding {
    let policy = json!({"mandatory_epoch": epoch, "restrictions": [pin(version, cidr)]});
    let named = serde_json::from_value(policy.clone()).unwrap();
    let packet = internal::NetworkInspectionProfile::Packet;
    let bound = node
        .policies
        .bind(&tenant(), &named, None, packet, None)
        .unwrap();
    let digest = bound.effective.to_string();
    NetworkBinding {
        stated: Some(StatedNetwork(json!({
            "egress_mode": "native",
            "policy_digest": digest,
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": policy,
            "binding_revision": 1,
        }))),
        policy_digest: digest,
    }
}

fn options(network: NetworkBinding) -> StartOptions {
    StartOptions {
        network: Some(network),
        ..StartOptions::default()
    }
}

fn node() -> FakeNode {
    let node = FakeNode::new();
    node.network.transfers.store(true, Ordering::Release);
    tell(&node, ACTIVE);
    node
}

fn start(node: &FakeNode, version: (&str, &str)) -> SandboxId {
    let id = sandbox();
    let options = options(network_of(node, version, 1));
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    assert!(is_open(node, id));
    id
}

/// Whether the network of `id` is open: its admission recorded so, and passed by the kernel.
fn is_open(node: &FakeNode, id: SandboxId) -> bool {
    let held = standing(&node.engine().core, &id).unwrap();
    let open = held.filter(|(phase, _)| *phase == AdmissionPhase::Open);
    let passes = open.as_ref().is_some_and(|(_, admission)| {
        let gates = node.network.gates.lock();
        gates.contains(&(admission.epoch, admission.mark))
    });
    assert_eq!(open.is_some(), passes, "the record and the kernel agree");
    passes
}

fn binding(node: &FakeNode, id: SandboxId) -> crate::BindingView {
    node.engine().network_binding(id).unwrap()
}

/// The network of `id` is closed, and its status says so and why.
fn is_closed(node: &FakeNode, id: SandboxId) {
    assert!(!is_open(node, id));
    let view = binding(node, id);
    assert_eq!(
        (view.phase, view.active_revision),
        (BindingPhase::Closed, None)
    );
    let reason = view.failure.unwrap();
    assert!(reason.contains("revoked"), "{reason}");
    let state = node.engine().get(id).unwrap().state();
    assert_eq!(state, NodeState::Running, "the sandbox runs on");
}

fn pause(node: &FakeNode, id: SandboxId, archived: bool) -> agentrun_identity::ArtifactId {
    let pause = PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived,
    };
    let paused = node.engine().pause(id, pause).unwrap();
    paused.checkpoint().unwrap()
}

fn update(node: &FakeNode, id: SandboxId, version: (&str, &str)) {
    let update = PolicyUpdate {
        mutation: mutation(),
        expected_revision: binding(node, id).recorded_revision,
        binding: network_of(node, version, 1),
        budget: Duration::from_secs(5),
    };
    node.engine().update_network_policy(id, update).unwrap();
}

fn is_unavailable(error: &crate::EngineError) {
    let code = StatusCode::Internal(InternalCode::NetworkUnavailable);
    assert_eq!(error.status_code(), code, "{error}");
}

#[test]
fn a_revoked_version_closes_every_network_that_names_it_and_no_other() {
    let node = node();
    let named = [start(&node, FIRST), start(&node, FIRST)];
    let other = start(&node, SECOND);
    assert_eq!(node.engine().close_revoked_networks(), 0);
    tell(&node, FIRST_REVOKED);
    assert_eq!(node.engine().close_revoked_networks(), 2);
    for id in named {
        is_closed(&node, id);
    }
    assert!(is_open(&node, other));
    assert_eq!(binding(&node, other).phase, BindingPhase::Applied);
    assert_eq!(node.engine().close_revoked_networks(), 0);
    assert_eq!(node.engine().mend_networks(), 0, "nothing opens it again");

    // Another policy opens it again, in place.
    update(&node, named[0], SECOND);
    assert!(is_open(&node, named[0]));
    let view = binding(&node, named[0]);
    assert_eq!((view.phase, view.failure), (BindingPhase::Applied, None));
    is_closed(&node, named[1]);
}

#[test]
fn a_revoked_tenant_loses_every_network_and_no_start_gets_one() {
    let node = node();
    let id = start(&node, SECOND);
    let network = network_of(&node, SECOND, 1);
    tell(
        &node,
        Told {
            revoked: true,
            ..ACTIVE
        },
    );
    assert_eq!(node.engine().close_revoked_networks(), 1);
    is_closed(&node, id);
    // A create whose network was bound just before the revocation.
    let late = sandbox();
    let refused = node
        .engine()
        .create_with_options(node.boot_request(late), options(network))
        .unwrap_err();
    is_unavailable(&refused);
    assert!(!refused.is_retryable());
}

#[test]
fn a_sandbox_another_call_holds_and_a_refused_cut_are_tried_again() {
    let node = node();
    let id = start(&node, FIRST);
    tell(&node, FIRST_REVOKED);
    let held = node.engine().core.locks.try_acquire(id).unwrap();
    assert_eq!(node.engine().close_revoked_networks(), 0);
    drop(held);
    node.network.refuse_cut.store(true, Ordering::SeqCst);
    assert_eq!(node.engine().close_revoked_networks(), 0);
    node.network.refuse_cut.store(false, Ordering::SeqCst);
    assert_eq!(node.engine().close_revoked_networks(), 1);
    is_closed(&node, id);
}

#[test]
fn a_pass_closes_a_bounded_number_of_networks() {
    let node = node();
    for _ in 0..=MOST {
        // Sandboxes that are gone cost a place each, and nothing else.
        node.engine().core.revocations.owe(sandbox());
    }
    let id = start(&node, FIRST);
    tell(&node, FIRST_REVOKED);
    assert_eq!(node.engine().close_revoked_networks(), 0);
    assert_eq!(node.engine().close_revoked_networks(), 1);
    is_closed(&node, id);
}

#[test]
fn a_start_opens_no_network_that_was_revoked_while_the_node_was_down() {
    let mut node = node();
    let id = start(&node, FIRST);
    let other = start(&node, SECOND);
    node.crash();
    tell(&node, FIRST_REVOKED);
    let admitted = node.network.admitted.lock().len();
    node.boot();
    assert!(!is_open(&node, id));
    assert!(is_open(&node, other));
    let restated = node.network.admitted.lock().len() - admitted;
    assert_eq!(restated, 1, "the plane hears of the other alone");
    node.engine().close_revoked_networks();
    is_closed(&node, id);
    node.restart();
    node.engine().mend_networks();
    is_closed(&node, id);
}

#[test]
fn a_sandbox_paused_under_a_revoked_version_comes_back_closed_and_its_volumes_wait() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter as _);
    node.network.transfers.store(true, Ordering::Release);
    tell(&node, ACTIVE);
    let id = sandbox();
    let options = StartOptions {
        network: Some(network_of(&node, FIRST, 1)),
        ..mounted(vec![live_mount("data", "/data", "vol-a")])
    };
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    pause(&node, id, false);
    tell(&node, FIRST_REVOKED);
    assert_eq!(node.engine().close_revoked_networks(), 0, "it does not run");

    let resumed = node.engine().resume(id, mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    let view = binding(&node, id);
    assert_eq!(view.active_revision, None);
    assert!(view.failure.unwrap().contains("revoked"));
    assert_eq!(node.engine().close_revoked_networks(), 1);
    is_closed(&node, id);
    assert_eq!(node.engine().mend_networks(), 0, "its volume still waits");
    let mounted_again = || node.guest.script.lock().mounted_again.clone();
    assert!(mounted_again().is_empty());

    update(&node, id, SECOND);
    assert!(is_open(&node, id));
    let held = standing(&node.engine().core, &id).unwrap().unwrap();
    assert_eq!(held.1.forwards.len(), 1);
    assert_eq!(node.engine().mend_networks(), 1);
    assert_eq!(mounted_again(), vec![(id, 1, 0)]);
    assert_eq!(binding(&node, id).phase, BindingPhase::Applied);
}

/// Its kernel booted, so it holds none of the exports it had, and its network, which they are read
/// through, is closed.
#[test]
fn a_booted_run_with_a_revoked_version_has_its_exports_once_its_network_opens() {
    let node = FakeNode::local();
    node.network.transfers.store(true, Ordering::Release);
    tell(&node, ACTIVE);
    let id = sandbox();
    let mut options = options(network_of(&node, FIRST, 1));
    options.toolkits.export_path = Some("/exports".to_owned());
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    let export = crate::entry::exports::tests::export(&node, "tk-data", "data");
    node.engine().export(id, export).unwrap();
    let request = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: true,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, request).unwrap();
    tell(&node, FIRST_REVOKED);
    let asked = || {
        let script = node.guest.script.lock();
        (script.exported.len(), script.placeholders.len())
    };
    assert_eq!(
        asked(),
        (1, 1),
        "the placeholder of its start, then the export"
    );
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(asked(), (1, 2), "nothing serves the export yet");
    assert_eq!(node.engine().mend_networks(), 0);
    update(&node, id, SECOND);
    assert_eq!(node.engine().mend_networks(), 1);
    assert_eq!(asked(), (2, 2));
}

#[test]
fn a_resume_takes_the_ceiling_its_tenant_has_now() {
    let ceiling = Told {
        epoch: 2,
        ceiling: Some(NARROW),
        ..ACTIVE
    };
    let named = internal::NodeNetworkAuthority {
        mandatory_epoch: 2,
        ceiling: Some(serde_json::from_value(pin(NARROW.0, NARROW.1)).unwrap()),
    };
    let node = node();
    // By the authority the caller names, and by the node's own knowledge.
    for authority in [Some(&named), None] {
        tell(&node, ACTIVE);
        let id = start_at(&node, SECOND, if authority.is_some() { 1 } else { 2 });
        let before = binding(&node, id);
        tell(&node, ceiling);
        assert_eq!(node.engine().close_revoked_networks(), 0);
        assert!(is_open(&node, id), "a higher epoch ends no run's network");
        pause(&node, id, false);
        if authority.is_some() {
            // An authority the tenant has left is refused, and the sandbox can be resumed again.
            let old = internal::NodeNetworkAuthority {
                mandatory_epoch: 1,
                ceiling: None,
            };
            let plain = ResumeRequest::plain(mutation());
            let refused = node.engine().resume_under(id, plain, Some(&old));
            is_unavailable(&refused.unwrap_err());
            assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
        }
        let plain = ResumeRequest::plain(mutation());
        node.engine().resume_under(id, plain, authority).unwrap();
        assert!(is_open(&node, id));
        let after = binding(&node, id);
        assert_ne!(after.active_digest, before.active_digest);
        assert_eq!(after.recorded_revision, before.recorded_revision + 1);
        let row = crate::row_network(node.engine().get(id).unwrap().entry()).unwrap();
        let stated = row.stated.unwrap().0;
        assert_eq!(stated["policy"]["ceiling"], pin(NARROW.0, NARROW.1));
        assert_eq!(stated["policy"]["mandatory_epoch"], 2);
        assert_eq!(stated["policy_digest"], after.active_digest.unwrap());

        // Nothing changed since: the binding stays.
        pause(&node, id, false);
        let plain = ResumeRequest::plain(mutation());
        node.engine().resume_under(id, plain, authority).unwrap();
        assert_eq!(
            binding(&node, id).recorded_revision,
            after.recorded_revision
        );
    }
    // The ceiling's version is revoked: every running network under it closes.
    tell(
        &node,
        Told {
            versions: &[(NARROW.0, NARROW.1, "revoked")],
            ..ceiling
        },
    );
    assert_eq!(node.engine().close_revoked_networks(), 2);
}

/// [`start`] at `epoch` of the tenant.
fn start_at(node: &FakeNode, version: (&str, &str), epoch: u64) -> SandboxId {
    let id = sandbox();
    let options = options(network_of(node, version, epoch));
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    id
}

#[test]
fn open_stock_is_closed_by_a_revocation_and_by_a_higher_epoch() {
    for told in [FIRST_REVOKED, Told { epoch: 2, ..ACTIVE }] {
        let mut node = node();
        let stock = |node: &FakeNode| {
            let id = sandbox();
            let build = WarmBuildRequest {
                create: node.boot_request(id),
                key: "k".to_owned(),
                network_open: true,
            };
            let options = options(network_of(node, FIRST, 1));
            node.engine().build_warm_with(build, options).unwrap();
            assert!(is_open(node, id));
            id
        };
        let id = stock(&node);
        tell(&node, told);
        assert_eq!(node.engine().close_revoked_networks(), 1);
        assert!(!is_open(&node, id));
        assert_eq!(node.engine().close_revoked_networks(), 0);
        // The stock stays: a take opens a network of its own.
        assert_eq!(node.engine().warm_index().list().len(), 1);
        node.restart();
        assert!(!is_open(&node, id));
    }
}

#[test]
fn an_archived_sandbox_comes_back_closed_and_a_new_one_is_refused() {
    let node = node();
    let id = start(&node, FIRST);
    let network = network_of(&node, FIRST, 1);
    let artifact_id = pause(&node, id, true);
    for _ in 0..6 {
        node.clock.advance(1_000);
        node.engine().run_chores();
        node.engine().run_archives();
        for status in node.engine().owed_publications().unwrap() {
            node.engine().turn_publication(status.artifact_id).unwrap();
        }
    }
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
    tell(&node, FIRST_REVOKED);
    let mut request = node.boot_request(id);
    request.source = StartSource::Checkpoint { artifact_id };
    let lease = ArchivedLease {
        tenancy: Tenancy(1),
        lease_until_ms: node.clock.now_ms() + 900_000,
        execution: None,
    };
    let restored = node
        .engine()
        .restore_archived(request, lease, None, options(network.clone()))
        .unwrap();
    assert_eq!(restored.sandbox.state(), NodeState::Running);
    assert_eq!(node.engine().close_revoked_networks(), 1);
    is_closed(&node, id);

    let other = node.boot_request(sandbox());
    let refused = node.engine().create_with_options(other, options(network));
    is_unavailable(&refused.unwrap_err());
}

#[test]
fn a_start_whose_policy_files_are_gone_holds_the_bindings_its_rows_state() {
    let mut node = node();
    let id = start(&node, FIRST);
    let digest = binding(&node, id).active_digest.unwrap();
    let fresh = PolicyCatalog::in_memory();
    let lost = crate::restate_bindings(&fresh, &node.engine().core.store);
    assert!(lost.is_empty(), "the cell has the content: {lost:?}");
    assert!(
        fresh.binding(&digest).is_none(),
        "its content is still to come"
    );
    let hints = fresh.take_hints(8);
    assert_eq!((hints.len(), hints[0].tenant), (1, tenant()));
    assert_eq!(hints[0].required[0].version, FIRST.0);
    node.policies = fresh;
    tell(&node, ACTIVE);
    assert!(node.policies.binding(&digest).is_some());
    // With everything held, a start asks for nothing.
    assert!(crate::restate_bindings(&node.policies, &node.engine().core.store).is_empty());
    assert_eq!(node.policies.queued_hints(), 0);
}

#[test]
fn a_run_whose_inline_document_is_gone_is_named() {
    let node = node();
    let id = sandbox();
    let inline = serde_json::from_value(document("10.0.0.0/8")).unwrap();
    let packet = internal::NetworkInspectionProfile::Packet;
    let bound = node
        .policies
        .bind_inline(Some(&inline), packet, None)
        .unwrap();
    let digest = bound.effective.to_string();
    let network = NetworkBinding {
        stated: Some(StatedNetwork(json!({
            "egress_mode": "native",
            "policy_digest": digest,
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": [],
                "inline_digest": digest_of("10.0.0.0/8")},
            "binding_revision": 1,
        }))),
        policy_digest: digest,
    };
    node.engine()
        .create_with_options(node.boot_request(id), options(network))
        .unwrap();
    let store = &node.engine().core.store;
    let fresh = PolicyCatalog::in_memory();
    assert_eq!(crate::restate_bindings(&fresh, store), [id]);
    assert_eq!(fresh.queued_hints(), 0, "no one else has it");
    // What a row names is no unused policy, however long ago it was bound.
    let mut named = NamedPolicies::default();
    name_policies(store, &mut named);
    let later = Instant::now() + crate::policies::UNUSED_FOR * 3;
    let unused = serde_json::from_value(document("10.9.0.0/16")).unwrap();
    let bound = node.policies.bind_inline(Some(&unused), packet, None);
    drop(bound.unwrap());
    let dropped = node.policies.sweep(&named, later);
    assert_eq!(dropped, 2, "a binding and its content");
    assert!(crate::restate_bindings(&node.policies, store).is_empty());
}

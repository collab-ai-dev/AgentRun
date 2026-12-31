#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use agentrun_domain::{MemResize, MemResizeMode, Size, VcpusResize};
use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use agentrun_node_store::NodeState;
use agentrun_vmm_ir::GuestOs;

use super::*;
use crate::testing::{FakeNode, guest_base, mutation, sandbox};
use crate::{PauseRequest, ResizeRequest, WarmBuildRequest};

fn node_of(os: GuestOs) -> FakeNode {
    FakeNode::local_tuned(|settings| settings.guest_base = Some(guest_base(os)))
}

fn refused<T: std::fmt::Debug>(outcome: Result<T>, what: &str) {
    let error = outcome.unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::Unsupported),
        "{error}"
    );
    let text = error.to_string();
    assert!(
        text.contains(&format!("the guest runtime does not support {what}")),
        "{text}"
    );
}

fn boots(node: &FakeNode) -> usize {
    node.host
        .calls()
        .iter()
        .filter(|call| **call == "create")
        .count()
}

fn pause(filesystem_only: bool) -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// A create that `ask` changes, on `node`.
fn create(
    node: &FakeNode,
    ask: impl FnOnce(&mut CreateRequest, &mut StartOptions),
) -> Result<crate::CreateOutcome> {
    let mut request = node.boot_request(sandbox());
    let mut options = StartOptions::default();
    ask(&mut request, &mut options);
    node.engine().create_with_options(request, options)
}

#[test]
fn a_create_that_asks_what_its_guest_cannot_do_is_refused_before_a_vm_starts() {
    let node = node_of(GuestOs::Android);
    let start = |start: serde_json::Value| create(&node, |_, options| options.start = Some(start));
    refused(
        create(&node, |request, _| {
            request.vcpus_resize = Some(VcpusResize::new(4).unwrap());
        }),
        "resource resize",
    );
    refused(
        create(&node, |request, _| {
            request.mem_resize = Some(MemResize::new(MemResizeMode::GrowAndShrink, 4_096).unwrap());
        }),
        "resource resize",
    );
    refused(
        create(&node, |_, options| {
            options.environment = BTreeMap::from([("A".to_owned(), "b".to_owned())]);
        }),
        "a sandbox environment",
    );
    refused(
        create(&node, |request, _| {
            request.lifecycle.expiry_pause_kind = Some("filesystem_only".to_owned());
        }),
        "disk snapshots",
    );
    refused(
        start(serde_json::json!({ "argv": ["/bin/app"] })),
        "template startup",
    );
    // Android's agent holds hooks: what of a start it takes is not refused with the rest.
    let hooks = serde_json::json!({ "argv": [], "hooks": { "after_restore": null } });
    assert!(start(hooks).is_ok());
    let stock = WarmBuildRequest {
        create: node.boot_request(sandbox()),
        key: "k".to_owned(),
        network_open: false,
    };
    refused(node.engine().build_warm(stock), "warm starts");
    assert_eq!(boots(&node), 1, "one create booted: the last start");
}

#[test]
fn a_running_guest_is_asked_nothing_that_it_cannot_do() {
    let node = node_of(GuestOs::Android);
    let id = node.create();
    let engine = node.engine();
    refused(engine.pause(id, pause(true)), "disk snapshots");
    let archived = PauseRequest {
        archived: true,
        ..pause(false)
    };
    refused(engine.pause(id, archived), "archive and handoff");
    let resize = ResizeRequest {
        mutation: mutation(),
        vcpus: Some(2),
        mem_mib: None,
        limits: None,
        budget: None,
    };
    refused(engine.resize(id, resize), "resource resize");
    // It runs on, with its memory, and is paused with it.
    let state = |sandbox| engine.get(sandbox).unwrap().state();
    assert_eq!(state(id), NodeState::Running);
    assert_eq!(
        engine.pause(id, pause(false)).unwrap().state(),
        NodeState::Paused
    );
}

#[test]
fn what_the_tenant_asks_of_every_sandbox_leaves_out_a_guest_that_cannot() {
    let node = node_of(GuestOs::Android);
    assert!(!node.archives.unavailable.load(Ordering::SeqCst));
    let archives = |_: &mut CreateRequest, options: &mut StartOptions| {
        options.replica_period_secs = Some(60);
        options.archive_target = Some("object-storage".to_owned());
        options.archive_after_secs = Some(5);
    };
    let row = |node: &FakeNode| {
        let created = create(node, archives).unwrap();
        created.sandbox.entry().clone()
    };
    let android = row(&node);
    assert_eq!(android.record.replica_period_secs, None);
    assert!(crate::entry::archive::row_plan(&node.engine().core, &android).is_none());
    let linux = node_of(GuestOs::Linux);
    let entry = row(&linux);
    assert_eq!(entry.record.replica_period_secs, Some(60));
    assert!(crate::entry::archive::row_plan(&linux.engine().core, &entry).is_some());
}

#[test]
fn a_guest_of_one_shape_boots_at_no_other() {
    let node = FakeNode::local_tuned(|settings| {
        settings.guest_base = Some(guest_base(GuestOs::Macos));
    });
    let error = create(&node, |request, _| {
        request.size = Some(Size::new(1, 2_048).unwrap());
    })
    .unwrap_err()
    .to_string();
    assert!(error.contains("2 vCPUs and 2048 MiB"), "{error}");
    assert_eq!(boots(&node), 0);
}

#[test]
fn a_disks_only_pause_of_a_guest_that_neither_freezes_nor_syncs_leaves_it_running() {
    // Its profile says that it does both: its agent is not the one its template names.
    let node = FakeNode::local();
    let id = node.create();
    node.guest.script.lock().no_capture_steps = true;
    let error = node
        .engine()
        .pause(id, pause(true))
        .unwrap_err()
        .to_string();
    assert!(error.contains("neither freezes"), "{error}");
    let state = node.engine().get(id).unwrap().state();
    assert_eq!(state, NodeState::Running);
}

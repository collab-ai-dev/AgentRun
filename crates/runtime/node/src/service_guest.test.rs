#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr};

use agentrun_identity::SandboxId;
use agentrun_node_store::NodeState;
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{
    BlockSize, GuestArch, GuestBoot, GuestOs, GuestRuntime, HostPath, Root, RootBacking, RootLayout,
};

use super::*;
use crate::kp::Point;
use crate::testing::{FakeNode, TEMPLATE, crash_when, mutation};
use crate::{ForkRequest, PauseRequest};

/// A node whose template is a whole disk of `os`.
fn node_of(os: GuestOs) -> FakeNode {
    node_with(os, |_| {})
}

/// [`node_of`] with its settings changed by `tune`.
fn node_with(os: GuestOs, tune: impl FnOnce(&mut crate::EngineSettings)) -> FakeNode {
    let node = FakeNode::local_tuned(|settings| {
        settings.guest_base = Some(crate::testing::guest_base(os));
        tune(settings);
    });
    node.guest.script.lock().no_capture_steps = true;
    let mut spec = linux_spec(&node.dir.path().display().to_string()).unwrap();
    spec.runtime = GuestRuntime {
        os,
        architecture: GuestArch::X86_64,
        boot: GuestBoot::Uefi,
    };
    spec.root = Root::Block {
        layout: RootLayout::WholeDisk,
        backing: RootBacking::LocalChain {
            writer: HostPath::new(node.dir.path().join("disk.cow").display().to_string()).unwrap(),
            size_bytes: 1 << 30,
        },
        block_size: BlockSize::B512,
    };
    spec.overlay = None;
    let record = crate::subsystems::TemplateRecord {
        reference: TEMPLATE.to_owned(),
        identity: Some(serde_json::json!({ "root": "sha256:whole-disk" })),
        spec,
        disk_mib: 1_024,
        disk_base: None,
        kernel: None,
        boot_args: String::new(),
        before_checkpoint: false,
        after_restore: false,
        agent_wire: 1,
        network_adapter_profile_version: 1,
        chains: None,
    };
    node.local
        .as_ref()
        .unwrap()
        .install_template(record)
        .unwrap();
    node
}

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// The last binding asked of `sandbox`, and what the `Ready` after it had to name.
fn last(node: &FakeNode, sandbox: SandboxId) -> (ServiceBinding, Option<String>) {
    let script = node.guest.script.lock();
    let text = sandbox.to_string();
    let bound = script.bound.iter().rfind(|bound| bound.sandbox_id == text);
    let named = script.named.iter().rfind(|(of, _)| *of == sandbox);
    (bound.unwrap().clone(), named.unwrap().1.clone())
}

/// What a resume says of its run.
fn run_of(bound: &ServiceBinding) -> (u64, String, [u8; 32]) {
    match &bound.start {
        ServiceStart::Resume {
            generation,
            restore_id,
            entropy,
            ..
        } => (*generation, restore_id.clone(), *entropy),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_service_is_bound_at_its_boot_and_again_after_each_restore() {
    for os in [GuestOs::Windows, GuestOs::Macos] {
        let node = node_of(os);
        let engine = node.engine();
        let source = node.create();
        let backend = engine.get(source).unwrap().backend_id().unwrap();
        let (booted, named) = last(&node, source);
        assert_eq!(booted.start, ServiceStart::Boot);
        assert_eq!(booted.instance_id, backend.to_string());
        assert_eq!(named, None);

        // Each resume is a newer run than the one before, on another VMM.
        let mut before = (0, String::new(), [0; 32]);
        for _ in 0..2 {
            engine.pause(source, pause()).unwrap();
            engine.resume(source, mutation()).unwrap();
            let (bound, named) = last(&node, source);
            let run = run_of(&bound);
            assert!(run.0 > before.0, "{run:?} after {before:?}");
            assert_ne!(run.1, before.1);
            assert_ne!(run.2, before.2, "each restore draws its own");
            assert_eq!(named.as_ref(), Some(&run.1), "ready names this restore");
            let backend = engine.get(source).unwrap().backend_id().unwrap();
            assert_eq!(bound.instance_id, backend.to_string());
            before = run;
        }

        // A fork is told that it is another sandbox than its parent.
        let fork = ForkRequest {
            mutation: mutation(),
            count: 2,
            hook_timeout_ms: None,
            child: node.boot_request(crate::testing::sandbox()),
        };
        let forked = engine.fork(source, fork).unwrap();
        assert!(forked.failure.is_none());
        let runs: Vec<_> = (forked.children.iter())
            .map(|child| run_of(&last(&node, child.sandbox_id()).0))
            .collect();
        assert_ne!(runs[0].1, runs[1].1);
        assert_ne!(runs[0].2, runs[1].2);

        // No hello carried a seed: such a guest refuses one.
        assert!(node.guest.script.lock().seeds.is_empty());
    }
}

#[test]
fn a_new_control_process_asks_a_service_whether_it_holds_its_binding() {
    let mut node = node_of(GuestOs::Windows);
    let [held, lost] = [node.create(), node.create()];
    node.crash();
    node.guest.script.lock().unbound.push(lost);
    node.boot();
    for sandbox in [held, lost] {
        let (asked, _) = last(&node, sandbox);
        assert_eq!(asked.start, ServiceStart::Adopt);
        assert_eq!(asked.network, None);
    }
    let state = |sandbox| node.engine().get(sandbox).unwrap().state();
    assert_eq!(state(held), NodeState::Running);
    assert_eq!(state(lost), NodeState::Quarantined, "its run is gone");
}

/// Kills the process at the last point `before` its guest's service is bound, or, where it is
/// `bound`, at the commit that would say the guest runs.
fn killed(before: &'static str, bound: bool) -> impl FnMut(Point) -> bool {
    let mut reached = false;
    move |point| {
        reached |= point == Point::Named(before);
        reached && (!bound || point == Point::BeforeCommit)
    }
}

/// Every binding asked of `sandbox` so far.
fn bindings(node: &FakeNode, sandbox: SandboxId) -> Vec<ServiceBinding> {
    let text = sandbox.to_string();
    let script = node.guest.script.lock();
    let mut all = script.bound.clone();
    all.retain(|bound| bound.sandbox_id == text);
    all
}

#[test]
fn a_create_killed_around_its_guest_s_binding_is_ended_by_the_next_process() {
    for os in [GuestOs::Windows, GuestOs::Macos] {
        for bound in [false, true] {
            let mut node = node_of(os);
            let bystander = node.create();
            let id = crate::testing::sandbox();
            crash_when(killed("CR3", bound), || {
                let _ = node.engine().create(node.boot_request(id));
            });
            assert_eq!(bindings(&node, id).len(), usize::from(bound), "{os:?}");
            node.restart();
            assert!(node.host.live_of(id).is_empty(), "{os:?} {bound}");
            let state = node.engine().get(id).map(|row| row.state());
            assert!(state.is_err() || state.is_ok_and(|state| state == NodeState::Ended));

            // The guest beside it ran on, held by its own binding.
            assert_eq!(node.host.live_of(bystander).len(), 1);
            assert_eq!(last(&node, bystander).0.start, ServiceStart::Adopt);
            let state = node.engine().get(bystander).unwrap().state();
            assert_eq!(state, NodeState::Running);
        }
    }
}

#[test]
fn a_resume_killed_around_its_guest_s_binding_is_finished_by_the_next_process() {
    let died = [
        // Before its VM started: its checkpoint is restored again.
        (false, true),
        // After its guest was bound: that guest is adopted.
        (true, true),
        // With a VM whose guest was never bound: it is ended, and the pause stands.
        (true, false),
    ];
    for os in [GuestOs::Windows, GuestOs::Macos] {
        for (started, holds) in died {
            let mut node = node_of(os);
            let sandbox = node.create();
            node.engine().pause(sandbox, pause()).unwrap();
            let asked = bindings(&node, sandbox).len();
            crash_when(killed("RS2", started), || {
                let _ = node.engine().resume(sandbox, mutation());
            });
            let after = asked + usize::from(started);
            assert_eq!(bindings(&node, sandbox).len(), after, "{os:?}");
            if !holds {
                node.guest.script.lock().unbound.push(sandbox);
            }
            node.restart();

            let now = |node: &FakeNode| {
                let state = node.engine().get(sandbox).unwrap().state();
                (state, node.host.live_of(sandbox).len())
            };
            if !holds {
                assert_eq!(now(&node), (NodeState::Paused, 0), "{os:?}");
                node.guest.script.lock().unbound.clear();
                node.engine().resume(sandbox, mutation()).unwrap();
            }
            assert_eq!(now(&node), (NodeState::Running, 1), "{os:?} {started}");
            // One run was bound where the first was adopted or never began, and else a newer one.
            let all = bindings(&node, sandbox);
            let runs: Vec<_> = (all[asked..].iter())
                .filter(|bound| bound.start != ServiceStart::Adopt)
                .map(run_of)
                .collect();
            assert_eq!(runs.len(), 1 + usize::from(!holds), "{os:?} {started}");
            if let [first, second] = &runs[..] {
                assert!(second.0 > first.0, "{second:?} after {first:?}");
                assert_ne!((&second.1, second.2), (&first.1, first.2));
            }
        }
    }
}

#[test]
fn a_guest_whose_agent_is_its_init_is_never_bound() {
    let mut node = FakeNode::local();
    let sandbox = node.create();
    node.engine().pause(sandbox, pause()).unwrap();
    node.engine().resume(sandbox, mutation()).unwrap();
    node.restart();
    let script = node.guest.script.lock();
    assert!(script.bound.is_empty());
    assert_eq!(script.seeds.len(), 1);
    assert!(script.named.iter().all(|(_, restored)| restored.is_none()));
}

#[test]
fn the_guest_link_is_said_as_the_agents_read_it() {
    let v4 = |last| IpAddr::V4(Ipv4Addr::new(169, 254, 0, last));
    let said = network_of(&GuestNetwork {
        mtu: 1_400,
        gateway_mac: [2, 0x53, 0x42, 0, 0, 0x0a],
        ipv4: Some(GuestFamily {
            address: v4(22),
            prefix: 30,
            gateway: v4(21),
        }),
        ipv6: None,
        dns: Some(v4(21)),
    });
    assert_eq!(said.mtu, 1_400);
    assert_eq!(said.gateway_mac, "02:53:42:00:00:0a");
    let v4 = said.ipv4.unwrap();
    assert_eq!(
        (v4.address.as_str(), v4.prefix_len, v4.gateway.as_str()),
        ("169.254.0.22", 30, "169.254.0.21")
    );
    assert_eq!(said.ipv6, None);
    assert_eq!(said.dns.as_deref(), Some("169.254.0.21"));
}

#[test]
fn a_firmware_guest_that_never_answers_ends_at_the_node_s_limit_and_names_it() {
    let stuck = |limit| {
        let node = node_with(GuestOs::Windows, |settings| {
            settings.guest_boot_timeout = limit;
        });
        node.host.inject(crate::testing::FakeFault::GuestSilent);
        let mut request = node.boot_request(crate::testing::sandbox());
        request.budget = Duration::from_millis(600);
        let began = Instant::now();
        let error = node.engine().create(request).unwrap_err().to_string();
        (error, began.elapsed())
    };
    const KEY: &str = "vmm.cloud_hv.guest_boot_timeout_secs";
    let (error, took) = stuck(Some(Duration::from_millis(100)));
    assert!(error.contains(KEY), "{error}");
    assert!(took < Duration::from_millis(500), "{took:?}");
    // The start itself ends first: the node's limit is not what ended it.
    let (error, _) = stuck(Some(Duration::from_secs(300)));
    assert!(!error.contains(KEY), "{error}");
}

#[test]
fn a_create_waits_a_minute_and_the_boot_of_a_firmware_guest_beside() {
    let node = FakeNode::new();
    let mut settings = node.settings.clone();
    assert_eq!(settings.create_wait(), Duration::from_secs(60));
    settings.guest_boot_timeout = Some(Duration::from_secs(300));
    assert_eq!(settings.create_wait(), Duration::from_secs(360));
    settings.max_create_budget = Duration::from_secs(200);
    assert_eq!(settings.create_wait(), Duration::from_secs(200));
}

#[test]
fn a_service_guest_is_captured_with_nothing_asked_of_it_and_its_build_succeeds() {
    for os in [GuestOs::Windows, GuestOs::Macos] {
        let node = node_of(os);
        let engine = node.engine();
        let size = agentrun_domain::Size::new(2, 2_048).unwrap();
        engine.build_startup(TEMPLATE, size).unwrap();
        let commands = node.guest.script.lock().commands.len();
        // The settle's command is a Unix one: Windows has no program of its name.
        assert_eq!(commands > 0, os == GuestOs::Macos, "{os:?}");
        let id = node.create();
        engine.pause(id, pause()).unwrap();
        let script = node.guest.script.lock();
        assert!(script.sheds.is_empty() && script.reclaims.is_empty());
    }
}

#[test]
fn a_linux_guest_that_refuses_the_shed_fails_its_build() {
    let node = FakeNode::new();
    node.guest.script.lock().no_capture_steps = true;
    let size = agentrun_domain::Size::new(1, 512).unwrap();
    let error = node.engine().build_startup(TEMPLATE, size).unwrap_err();
    assert!(error.to_string().contains("shed"), "{error}");
}

#[test]
fn a_service_guest_s_disk_is_its_image_s_whatever_was_charged_for_it() {
    for asked in [None, Some(256), Some(8_192)] {
        let node = node_of(GuestOs::Windows);
        let mut request = node.boot_request(crate::testing::sandbox());
        request.disk_mib = asked;
        let created = node.engine().create(request).unwrap();
        let record = &created.sandbox.entry().record;
        assert_eq!(crate::engine::disk_mib_of(record), 1_024, "{asked:?}");
    }
}

#[test]
fn a_guest_on_the_node_s_kernel_that_never_answers_ends_its_start_at_the_limit_and_names_it() {
    const KEY: &str = "lifecycle.guest_answer_timeout_secs";
    let node = FakeNode::with(Default::default(), |settings| {
        settings.guest_answer_timeout = Duration::from_millis(100);
    });
    let engine = node.engine();
    let silent = || node.host.inject(crate::testing::FakeFault::GuestSilent);
    let began = Instant::now();
    silent();
    let mut request = node.boot_request(crate::testing::sandbox());
    request.budget = Duration::from_secs(60);
    let error = engine.create(request).unwrap_err();
    assert!(error.to_string().contains(KEY), "{error}");
    assert_eq!(
        agentrun_error::ErrorExt::status_code(&error),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::GuestNotReady)
    );

    let sandbox = node.create();
    engine.pause(sandbox, pause()).unwrap();
    silent();
    let error = engine.resume(sandbox, mutation()).unwrap_err();
    assert!(error.to_string().contains(KEY), "{error}");
    assert!(began.elapsed() < Duration::from_secs(5));
    // The pause stands, and a guest that answers resumes from it.
    assert_eq!(engine.get(sandbox).unwrap().state(), NodeState::Paused);
    engine.resume(sandbox, mutation()).unwrap();
}

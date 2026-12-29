use agentrun_domain::{DiskVersionsSpec, VersionRules};
use agentrun_error::ErrorExt;
use agentrun_identity::SandboxId;
use agentrun_mounts::Declaration;
use agentrun_node_store::{ExpiryAction, NodeState};

use super::*;
use crate::testing::{FakeNode, live_mounts, mounted, mutation, sandbox, scratch_disk};
use crate::{EngineError, PauseRequest, SnapshotRequest};

/// A scratch disk as `change` makes it.
fn disk(
    name: &str,
    change: impl FnOnce(&mut agentrun_mounts::declaration::ScratchSpec),
) -> Declaration {
    let mut fields = scratch_disk(name).fields().clone();
    let agentrun_mounts::Source::Ephemeral(spec) = &mut fields.source else {
        unreachable!("a scratch disk")
    };
    change(spec);
    Declaration::new(fields).unwrap()
}

fn versioned(name: &str) -> Declaration {
    disk(name, |spec| spec.keeps_versions = true)
}

fn node() -> (tempfile::TempDir, FakeNode) {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(crate::subsystems::TemplateHooks::default(), adapter as _);
    (dir, node)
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

fn state(node: &FakeNode, id: SandboxId) -> NodeState {
    node.engine().get(id).unwrap().state()
}

/// The refusal names the reason and the way that works, and is one that an evacuation takes as
/// final.
fn loses_the_disk<T: std::fmt::Debug>(result: crate::Result<T>) {
    let error = result.unwrap_err();
    assert!(
        matches!(error, EngineError::NotCapturable { .. }),
        "{error:?}"
    );
    let text = error.to_string();
    assert!(text.contains("data_disk"), "{text}");
    assert!(text.contains("node_local"), "{text}");
    assert!(!error.is_retryable());
}

#[test]
fn a_boot_writes_down_what_keeps_versions_and_charges_their_space() {
    let (_dir, node) = node();
    let id = sandbox();
    let mut options = mounted(vec![versioned("work"), scratch_disk("cache")]);
    node.engine()
        .create_with_options(node.boot_request(id), options.clone())
        .unwrap();
    let row = node.engine().core.row(&id).unwrap();
    let kept = section_of(&row.record).unwrap().unwrap();
    assert_eq!(kept.data.as_ref().unwrap().mount, "work");
    assert_eq!(kept.data.as_ref().unwrap().size_bytes, 1 << 30);
    assert!(!kept.root);
    assert_eq!(kept.rules, VersionRules::default());
    // Two disks of a GiB, and the space of the versions where none is named: the disk's size.
    assert_eq!(crate::scratch_mib_of(&row.record), 3 << 10);

    // The space that the rules name is charged in its place.
    let named = sandbox();
    options.disk_versions = Some(DiskVersionsSpec {
        root: false,
        root_from_version: None,
        rules: VersionRules {
            keep_last_count: Some(3),
            keep_last_secs: None,
            max_bytes: Some((5 << 20) + 1),
        },
    });
    node.engine()
        .create_with_options(node.boot_request(named), options)
        .unwrap();
    let row = node.engine().core.row(&named).unwrap();
    assert_eq!(crate::scratch_mib_of(&row.record), (2 << 10) + 6);
    assert_eq!(
        section_of(&row.record)
            .unwrap()
            .unwrap()
            .rules
            .keep_last_count,
        Some(3)
    );

    // A sandbox that keeps none has no section, and its charge is its disks'.
    let plain = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(plain),
            mounted(vec![scratch_disk("cache")]),
        )
        .unwrap();
    let row = node.engine().core.row(&plain).unwrap();
    assert!(row.record.disk_versions.is_none());
    assert_eq!(kept_of(&row.record).unwrap(), KeptVersions::default());
    assert_eq!(crate::scratch_mib_of(&row.record), 1 << 10);
}

#[test]
fn what_can_only_fail_later_is_refused_before_the_sandbox_has_a_row() {
    let (_dir, node) = node();
    let rules = |rules: VersionRules| {
        Some(DiskVersionsSpec {
            root: false,
            root_from_version: None,
            rules,
        })
    };
    let refused = |request: Option<crate::CreateRequest>, options: crate::StartOptions| {
        let id = sandbox();
        let request = request.unwrap_or_else(|| node.boot_request(id));
        let id = request.sandbox_id;
        let error = node
            .engine()
            .create_with_options(request, options)
            .unwrap_err();
        assert!(node.engine().core.row(&id).is_none(), "{error}");
        assert!(!error.is_retryable(), "{error}");
        error.to_string()
    };
    // Rules, and nothing that keeps versions.
    let mut options = mounted(vec![scratch_disk("cache")]);
    options.disk_versions = rules(VersionRules::default());
    assert!(refused(None, options).contains("no disk keeps versions"));
    // Two disks would be cut at two instants.
    let two = mounted(vec![versioned("work"), versioned("more")]);
    assert!(refused(None, two).contains("under one mount point"));
    // A rule of 0.
    let mut options = mounted(vec![versioned("work")]);
    options.disk_versions = rules(VersionRules {
        keep_last_count: Some(0),
        ..VersionRules::default()
    });
    assert!(refused(None, options).contains("keep_last_count"));
    // Neither an archive nor a replica carries the disk.
    for change in [
        (|options| options.archive_target = Some("origin-a".to_owned()))
            as fn(&mut crate::StartOptions),
        |options| options.archive_after_secs = Some(60),
        |options| options.replica_period_secs = Some(60),
    ] {
        let mut options = mounted(vec![versioned("work")]);
        change(&mut options);
        assert!(refused(None, options).contains("neither carries them"));
    }
    // A target of none is no archive.
    let mut options = mounted(vec![versioned("work")]);
    options.archive_target = Some("none".to_owned());
    node.engine()
        .create_with_options(node.boot_request(sandbox()), options)
        .unwrap();
    // An expiry that pauses to the disk alone could only be refused when it comes.
    let mut request = node.boot_request(sandbox());
    request.lifecycle.on_expiry = ExpiryAction::Pause;
    request.lifecycle.expiry_pause_kind =
        Some(crate::entry::disk_pause::FILESYSTEM_ONLY.to_owned());
    let text = refused(Some(request.clone()), mounted(vec![versioned("work")]));
    assert!(text.contains("pauses to the disk alone"), "{text}");
    // The same expiry beside a disk that keeps none is taken.
    request.sandbox_id = sandbox();
    node.engine()
        .create_with_options(request, mounted(vec![scratch_disk("cache")]))
        .unwrap();
}

#[test]
fn only_a_pause_to_memory_on_the_node_keeps_the_disk() {
    let (_dir, node) = node();
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_with_options(node.boot_request(id), mounted(vec![versioned("work")]))
        .unwrap();
    // Each call that would leave the disk out is refused, and the guest runs on.
    loses_the_disk(engine.pause(id, pause(true)));
    loses_the_disk(engine.snapshot(
        id,
        SnapshotRequest {
            mutation: mutation(),
            hook_timeout_ms: None,
        },
    ));
    let mut child = node.boot_request(sandbox());
    child.budget = std::time::Duration::from_secs(30);
    loses_the_disk(engine.fork(
        id,
        crate::ForkRequest {
            mutation: mutation(),
            count: 1,
            hook_timeout_ms: None,
            child,
        },
    ));
    assert_eq!(state(&node, id), NodeState::Running);
    // A later change to an expiry that pauses to the disk alone is refused as at the create.
    let change = |kind: Option<&str>| crate::PatchRequest {
        mutation: mutation(),
        labels: None,
        lifecycle: Some(crate::LifecyclePatch {
            ttl_secs: None,
            on_expiry: Some(ExpiryAction::Pause),
            expiry_pause_kind: kind.map(str::to_owned),
            auto_resume: None,
            idle_timeout_secs: None,
        }),
    };
    let error = engine
        .patch(id, change(Some(crate::entry::disk_pause::FILESYSTEM_ONLY)))
        .unwrap_err();
    assert!(
        error.to_string().contains("pauses to the disk alone"),
        "{error}"
    );
    engine.patch(id, change(None)).unwrap();

    // To memory, on the node: it works, and the row keeps what it said.
    engine.pause(id, pause(false)).unwrap();
    assert_eq!(state(&node, id), NodeState::Paused);
    let row = engine.core.row(&id).unwrap();
    assert!(kept_of(&row.record).unwrap().data_disk);

    // A sandbox whose disks keep no versions is paused to the disk alone as before.
    let plain = sandbox();
    engine
        .create_with_options(
            node.boot_request(plain),
            mounted(vec![scratch_disk("cache")]),
        )
        .unwrap();
    engine.pause(plain, pause(true)).unwrap();
    assert_eq!(state(&node, plain), NodeState::Paused);
}

#[test]
fn an_expiry_whose_hook_asks_for_the_disks_alone_pauses_a_data_disk_to_memory() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(
        crate::subsystems::TemplateHooks {
            before_checkpoint: true,
            after_restore: false,
        },
        adapter as _,
    );
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.lifecycle.on_expiry = ExpiryAction::Pause;
    request.lifecycle.ttl_secs = Some(1);
    node.engine()
        .create_with_options(request, mounted(vec![versioned("work")]))
        .unwrap();
    {
        let mut script = node.guest.script.lock();
        script.abort_before_checkpoint.push(id);
        script.abort_to_disks_alone = true;
    }
    node.clock.advance(5_000);
    node.engine().sweep();
    // Neither killed nor left running past its end: paused with its memory, and the disk with
    // it.
    let row = node.engine().get(id).unwrap();
    assert_eq!(row.state(), NodeState::Paused);
    assert_ne!(
        row.entry().record.snapshot.as_ref().unwrap().memory_form,
        crate::entry::disk_pause::FILESYSTEM_ONLY
    );
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(state(&node, id), NodeState::Running);
}

#[test]
fn a_boot_keeps_versions_of_its_root_alone_and_says_so_in_its_vm() {
    let (_dir, node) = node();
    let engine = node.engine();
    // No data disk, and the root keeps versions: the row's section says root and no disk.
    let id = sandbox();
    let mut options = crate::StartOptions {
        disk_versions: Some(DiskVersionsSpec {
            root: true,
            root_from_version: None,
            rules: VersionRules::default(),
        }),
        ..crate::StartOptions::default()
    };
    let created = engine
        .create_with_options(node.boot_request(id), options.clone())
        .unwrap();
    let row = engine.core.row(&id).unwrap();
    let kept = section_of(&row.record).unwrap().unwrap();
    assert!(kept.root && kept.data.is_none());
    assert_eq!(
        kept_of(&row.record).unwrap(),
        KeptVersions {
            data_disk: false,
            root: true
        }
    );
    // The VM's description carries the flag, which the kernel's command line is rendered from.
    let backend = created.sandbox.backend_id().unwrap();
    assert!(
        node.host
            .description(backend)
            .unwrap()
            .spec()
            .root_keeps_versions
    );
    // The root is a chain of its own: the node can name its drive for a cut.
    assert!(
        engine
            .core
            .running_disk_of(id, crate::versions::Disk::Root)
            .is_some()
    );

    // A root that begins as a version that is not there is refused before the row.
    let other = sandbox();
    options.disk_versions = Some(DiskVersionsSpec {
        root: true,
        root_from_version: Some(agentrun_identity::DiskVersionId::new(
            other,
            agentrun_identity::Uuid::now_v7(),
        )),
        rules: VersionRules::default(),
    });
    let error = engine
        .create_with_options(node.boot_request(sandbox()), options)
        .unwrap_err();
    assert!(error.to_string().contains("disk version"), "{error}");

    // A sandbox whose root keeps versions is paused and captured as any other.
    engine.pause(id, pause(true)).unwrap();
}

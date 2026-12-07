#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_chains::VmDir;
use agentrun_cow::DeviceDescriptor;
use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration, ObjectDigest, SandboxId};

use super::ServedRuns;
use crate::subsystems::assembly::{ServedChain, ServedClosure, ServedDisk};
use crate::subsystems::backings::{BackingKind, ServedBackings};
use crate::testing::FakeBackings;
use agentrun_node_channel::records::backing::Playback;

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn closure() -> ServedClosure {
    let chain = |text: &str| ServedChain {
        manifest: text.to_owned(),
        document: ObjectDigest::of_bytes(text.as_bytes()),
    };
    ServedClosure {
        source: "sha256:00".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: Some(chain("{\"memory\":1}")),
        disks: vec![ServedDisk {
            drive: 1,
            chain: chain("{\"disk\":1}"),
        }],
    }
}

#[test]
fn a_run_opens_its_backings_and_closes_them_when_its_vmm_exits() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(Arc::clone(&backings) as Arc<dyn ServedBackings>);
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let generation = ExecutionGeneration(3);
    let closure = closure();
    assert!(!runs.holds(sandbox(), generation));
    let node = runs
        .open_memory(sandbox(), generation, &closure, Playback::default(), None)
        .unwrap()
        .unwrap();
    assert_eq!(runs.memory_node(sandbox(), generation), Some(node.node));
    // The run holds its backings from its layout, before any VMM runs it.
    assert!(runs.holds(sandbox(), generation));
    assert!(!runs.holds(sandbox(), ExecutionGeneration(4)));
    let base = runs
        .open_disk(&vm, sandbox(), generation, &closure, &closure.disks[0])
        .unwrap();
    let descriptor = DeviceDescriptor::decode(&std::fs::read(vm.file(&base)).unwrap()).unwrap();
    assert_eq!(
        descriptor.content,
        *closure.disks[0].chain.document.as_bytes()
    );
    assert_eq!(descriptor.disk_sequence, 7);

    let memory = backings.memory.lock()[0].clone();
    assert_eq!(memory.execution, 3);
    assert_eq!(memory.manifest, "{\"memory\":1}");
    assert_eq!(memory.tenant_id, sandbox().tenant());
    assert!(memory.device.is_some());
    let root = backings.roots.lock()[0].clone();
    assert_eq!(root.manifest, "{\"disk\":1}");
    assert_eq!(root.source, "sha256:00");

    assert!(!runs.ended(sandbox(), generation));
    backings.ended.store(true, Ordering::Relaxed);
    assert!(runs.ended(sandbox(), generation));

    let backend = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
    runs.launched(sandbox(), generation, backend);
    runs.release(backend);
    let closed = backings.closed.lock().clone();
    assert_eq!(
        closed,
        vec![
            (BackingKind::Memory, 3, Some(1)),
            (BackingKind::Rootfs, 3, Some(2)),
        ]
    );
    assert_eq!(runs.memory_node(sandbox(), generation), None);
    assert!(!runs.holds(sandbox(), generation));
    // A second exit of the same VMM closes nothing.
    runs.release(backend);
    assert_eq!(backings.closed.lock().len(), 2);
}

#[test]
fn a_closure_with_no_memory_chain_opens_no_memory_backing() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(Arc::clone(&backings) as Arc<dyn ServedBackings>);
    let mut closure = closure();
    closure.memory = None;
    assert!(
        runs.open_memory(
            sandbox(),
            ExecutionGeneration(1),
            &closure,
            Playback::default(),
            None,
        )
        .unwrap()
        .is_none()
    );
    assert!(backings.memory.lock().is_empty());
    runs.close_run(sandbox(), 1);
    assert!(backings.closed.lock().is_empty());
}

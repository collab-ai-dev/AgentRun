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

/// Backings whose holds count themselves while they live, as a root backing's hold keeps the
/// node's own open of its device; each close records how many holds were still open.
#[derive(Debug, Default)]
struct LeasedBackings {
    dir: std::path::PathBuf,
    next: std::sync::atomic::AtomicU64,
    open: Arc<std::sync::atomic::AtomicUsize>,
    closes: parking_lot::Mutex<Vec<(BackingKind, usize)>>,
}

#[derive(Debug)]
struct Lease(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl crate::subsystems::BackingHold for Lease {
    fn ended(&self) -> bool {
        false
    }

    fn expect_vmm(
        &self,
        _vmm: crate::subsystems::ExpectedVmm,
    ) -> Result<(), agentrun_error::BoxError> {
        Ok(())
    }
}

impl LeasedBackings {
    fn lease(&self) -> (u64, std::path::PathBuf, Box<Lease>) {
        let backing = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let node = self.dir.join(format!("ublkb{backing}"));
        std::fs::write(&node, b"").unwrap();
        self.open.fetch_add(1, Ordering::SeqCst);
        (backing, node, Box::new(Lease(Arc::clone(&self.open))))
    }
}

impl ServedBackings for LeasedBackings {
    fn open_root(
        &self,
        _spec: agentrun_node_channel::records::backing::RootfsBackingSpec,
    ) -> Result<crate::subsystems::ServedRoot, agentrun_error::BoxError> {
        let (backing, node, hold) = self.lease();
        Ok(crate::subsystems::ServedRoot {
            backing,
            node,
            device: crate::subsystems::DeviceIncarnation {
                device_number: 0x1_0000 + backing,
                size: 1 << 20,
                disk_sequence: 7,
            },
            hold,
        })
    }

    fn open_memory(
        &self,
        _spec: agentrun_node_channel::records::backing::MemoryBackingSpec,
    ) -> Result<crate::subsystems::ServedMemory, agentrun_error::BoxError> {
        let (backing, node, hold) = self.lease();
        Ok(crate::subsystems::ServedMemory {
            backing,
            node,
            descriptor: None,
            base: None,
            hold,
        })
    }

    fn close(
        &self,
        kind: BackingKind,
        _sandbox: SandboxId,
        _execution: u64,
        _backing: Option<u64>,
    ) -> Result<(), agentrun_error::BoxError> {
        self.closes
            .lock()
            .push((kind, self.open.load(Ordering::SeqCst)));
        Ok(())
    }
}

#[test]
fn a_run_lets_its_devices_go_before_it_closes_their_backings() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(LeasedBackings {
        dir: dir.path().to_path_buf(),
        ..LeasedBackings::default()
    });
    let runs = ServedRuns::new(Arc::clone(&backings) as Arc<dyn ServedBackings>);
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let generation = ExecutionGeneration(2);
    let closure = closure();
    runs.open_memory(sandbox(), generation, &closure, Playback::default(), None)
        .unwrap()
        .unwrap();
    runs.open_disk(&vm, sandbox(), generation, &closure, &closure.disks[0])
        .unwrap();
    assert_eq!(backings.open.load(Ordering::SeqCst), 2);
    let backend = BackendId::new(BackendKind::CloudHypervisor, 1, 2).unwrap();
    runs.launched(sandbox(), generation, backend);
    runs.release(backend);
    // The remote process's delete of a device waits for every open of it: the node's own open
    // of a root device is closed before the node asks for the close.
    assert_eq!(
        *backings.closes.lock(),
        vec![(BackingKind::Memory, 0), (BackingKind::Rootfs, 0)]
    );
}

/// Backings that ask, while each open runs, whether the node holds the run it opens for: the
/// remote process lists a backing whose open runs, and the keeper closes one no run holds.
#[derive(Debug, Default)]
struct ProbedBackings {
    leased: LeasedBackings,
    runs: std::sync::OnceLock<std::sync::Weak<ServedRuns>>,
    held: parking_lot::Mutex<Vec<(BackingKind, bool)>>,
    refuse: std::sync::atomic::AtomicBool,
}

impl ProbedBackings {
    fn probe(
        &self,
        kind: BackingKind,
        sandbox: SandboxId,
        execution: u64,
    ) -> Result<(), agentrun_error::BoxError> {
        let runs = self.runs.get().and_then(std::sync::Weak::upgrade).unwrap();
        self.held
            .lock()
            .push((kind, runs.holds(sandbox, ExecutionGeneration(execution))));
        if self.refuse.load(Ordering::SeqCst) {
            return Err(agentrun_error::BoxError::new(crate::EngineError::invalid(
                "refused",
            )));
        }
        Ok(())
    }
}

impl ServedBackings for ProbedBackings {
    fn open_root(
        &self,
        spec: agentrun_node_channel::records::backing::RootfsBackingSpec,
    ) -> Result<crate::subsystems::ServedRoot, agentrun_error::BoxError> {
        self.probe(BackingKind::Rootfs, spec.sandbox, spec.execution)?;
        self.leased.open_root(spec)
    }

    fn open_memory(
        &self,
        spec: agentrun_node_channel::records::backing::MemoryBackingSpec,
    ) -> Result<crate::subsystems::ServedMemory, agentrun_error::BoxError> {
        self.probe(BackingKind::Memory, spec.sandbox, spec.execution)?;
        self.leased.open_memory(spec)
    }

    fn close(
        &self,
        kind: BackingKind,
        sandbox: SandboxId,
        execution: u64,
        backing: Option<u64>,
    ) -> Result<(), agentrun_error::BoxError> {
        self.leased.close(kind, sandbox, execution, backing)
    }
}

/// A run holds its backings from the open of each on, so the keeper closes none of a start's
/// while its open runs; a lay-out that fails closes the run, and the hold goes with it.
#[test]
fn a_run_holds_its_backings_while_their_opens_run() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(ProbedBackings {
        leased: LeasedBackings {
            dir: dir.path().to_path_buf(),
            ..LeasedBackings::default()
        },
        ..ProbedBackings::default()
    });
    let runs = Arc::new(ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>
    ));
    backings.runs.set(Arc::downgrade(&runs)).unwrap();
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let mut closure = closure();
    closure.memory = Some(ServedChain {
        manifest: "{}".to_owned(),
        document: ObjectDigest::of_bytes(b"memory"),
    });
    let generation = ExecutionGeneration(1);
    runs.open_memory(sandbox(), generation, &closure, Playback::default(), None)
        .unwrap();
    let _ = runs.open_disk(&vm, sandbox(), generation, &closure, &closure.disks[0]);
    assert_eq!(
        *backings.held.lock(),
        vec![(BackingKind::Memory, true), (BackingKind::Rootfs, true)]
    );
    // An open that fails leaves the hold to the lay-out's close of the run.
    backings.refuse.store(true, Ordering::SeqCst);
    let generation = ExecutionGeneration(3);
    assert!(
        runs.open_memory(sandbox(), generation, &closure, Playback::default(), None)
            .is_err()
    );
    assert!(runs.holds(sandbox(), generation));
    runs.close_run(sandbox(), generation.0);
    assert!(!runs.holds(sandbox(), generation));
}

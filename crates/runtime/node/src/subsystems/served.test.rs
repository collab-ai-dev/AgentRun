#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_chains::VmDir;
use agentrun_cow::DeviceDescriptor;
use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration, ObjectDigest, SandboxId};

use super::{MemoryOpen, MemoryPlay, PartOpen, ServedRuns};
use crate::subsystems::assembly::{ServedChain, ServedClosure, ServedDisk};
use crate::subsystems::backings::{BackingKind, ServedBackings};
use crate::testing::FakeBackings;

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
        images: Vec::new(),
        image_reads: None,
    }
}

fn recording(index: usize) -> crate::subsystems::RecordingImage {
    crate::subsystems::RecordingImage {
        index,
        manifest: format!("{{\"image\":{index}}}"),
        decoded: std::path::PathBuf::from(format!("/data/decoded/sha256-{index}.img")),
    }
}

/// The file the decoded store under `data` holds the image of `manifest` as.
fn decoded_of(data: &std::path::Path, manifest: &str) -> std::path::PathBuf {
    let document =
        agentrun_artifact_format::DiskChainDocument::decode(manifest.as_bytes()).unwrap();
    crate::subsystems::chain_documents::decoded_image(data, document.assembly_digest().as_bytes())
}

/// An overlay of `images`, each named where the decoded store under `data` holds it.
fn overlay_of(
    data: &std::path::Path,
    images: &[&str],
    transport: agentrun_vmm_ir::OverlayTransport,
) -> agentrun_vmm_ir::OverlayStack {
    agentrun_vmm_ir::OverlayStack {
        images: images
            .iter()
            .map(|manifest| agentrun_vmm_ir::ImageFile {
                path: agentrun_vmm_ir::HostPath::from_path(&decoded_of(data, manifest)).unwrap(),
                digest: ObjectDigest::of_bytes(manifest.as_bytes()),
                size_bytes: 1 << 30,
            })
            .collect(),
        direct: Vec::new(),
        transport,
        served: std::collections::BTreeMap::new(),
    }
}

/// The image of the chain `manifest`, each of its layers read by a copy of its own.
fn served_image(manifest: &str) -> crate::subsystems::ServedImage {
    let document =
        agentrun_artifact_format::DiskChainDocument::decode(manifest.as_bytes()).unwrap();
    crate::subsystems::ServedImage {
        manifest: manifest.to_owned(),
        grants: document
            .document()
            .lowers
            .iter()
            .map(|layer| agentrun_node_channel::records::backing::Grant {
                blob: layer.name.to_string(),
                copy: agentrun_identity::CopyId::new_v7(),
            })
            .collect(),
    }
}

/// The images at `places` a restore maps from served devices, each a shared image of its own.
fn to_serve(places: &[usize]) -> super::ImagesToServe {
    super::ImagesToServe {
        places: places.to_vec(),
        lowers: places
            .iter()
            .map(|place| agentrun_node_channel::records::backing::LowerSpec {
                manifest: crate::testing::image_chain(format!("image-{place}").as_bytes()),
                grants: Vec::new(),
                recording: false,
                decoded: None,
            })
            .collect(),
        image_reads: Some(agentrun_node_channel::records::backing::ImageReadsRef {
            digest: format!("sha256:{}", "cd".repeat(32)),
            size: 140,
        }),
    }
}

#[test]
fn a_run_opens_its_backings_and_closes_them_when_its_vmm_exits() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let generation = ExecutionGeneration(3);
    let closure = closure();
    assert!(!runs.holds(sandbox(), generation));
    let node = runs
        .open_memory(
            sandbox(),
            generation,
            &closure,
            &MemoryPlay::default(),
            None,
        )
        .unwrap()
        .unwrap();
    assert_eq!(runs.memory_node(sandbox(), generation), Some(node.node));
    // The run holds its backings from its layout, before any VMM runs it.
    assert!(runs.holds(sandbox(), generation));
    assert!(!runs.holds(sandbox(), ExecutionGeneration(4)));
    let (base, images) = runs
        .open_disk(
            &vm,
            sandbox(),
            generation,
            &closure,
            &closure.disks[0],
            None,
        )
        .unwrap();
    assert!(images.is_empty());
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

/// A node that runs a template holds its image decoded: a disk over the template reads that file,
/// and is known by its whole chain all the same.
#[test]
fn a_disk_is_opened_over_the_held_image_of_its_lowest_layers() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    )
    .over_images_in(vec![dir.path().join("first"), dir.path().join("second")]);
    let template = crate::testing::image_chain(b"template");
    let mut document = agentrun_artifact_format::DiskChainDocument::decode(template.as_bytes())
        .unwrap()
        .into_parts()
        .0;
    let mut written = document.lowers[0].clone();
    written.name = agentrun_artifact_format::ObjectName::Content(ObjectDigest::of_bytes(b"run"));
    document.lowers.push(written);
    let whole = *document.assembly_digest().as_bytes();
    let frozen = document.freeze().unwrap();
    let manifest = String::from_utf8(frozen.bytes().to_vec()).unwrap();
    let mut closure = closure();
    closure.disks[0].chain = ServedChain {
        document: ObjectDigest::of_bytes(manifest.as_bytes()),
        manifest,
    };
    let image = decoded_of(&dir.path().join("second"), &template);
    std::fs::create_dir_all(image.parent().unwrap()).unwrap();
    let held = agentrun_node_channel::records::backing::HeldBase {
        image: image.clone(),
        layers: 1,
    };
    for (generation, size, held) in [
        (1, None, None),
        (2, Some(4096), None),
        (3, Some(1 << 30), Some(held)),
    ] {
        if let Some(size) = size {
            let file = std::fs::File::create(&image).unwrap();
            file.set_len(size).unwrap();
        }
        let vm_dir = dir.path().join(format!("vm-{generation}"));
        std::fs::create_dir(&vm_dir).unwrap();
        let vm = VmDir::at(&vm_dir);
        let disk = &closure.disks[0];
        let generation = ExecutionGeneration(generation);
        let (base, _) = runs
            .open_disk(&vm, sandbox(), generation, &closure, disk, None)
            .unwrap();
        let root = backings.roots.lock().last().unwrap().clone();
        assert_eq!(root.held_base, held, "an image of {size:?} bytes");
        assert_eq!(root.manifest, disk.chain.manifest);
        let descriptor = DeviceDescriptor::decode(&std::fs::read(vm.file(&base)).unwrap()).unwrap();
        assert_eq!(descriptor.content, whole);
    }
}

/// A close that fails is owed: each later round asks again for that very backing, until the remote
/// process answers.
#[test]
fn a_close_that_failed_is_asked_again_by_its_backing_s_number() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let generation = ExecutionGeneration(3);
    runs.open_memory(
        sandbox(),
        generation,
        &closure(),
        &MemoryPlay::default(),
        None,
    )
    .unwrap()
    .unwrap();
    assert_eq!(runs.close_owed(), vec![]);
    backings.refuse_closes.store(true, Ordering::SeqCst);
    runs.close_run(sandbox(), generation.0);
    assert!(!runs.holds(sandbox(), generation));
    assert_eq!(runs.close_owed(), vec![]);
    backings.refuse_closes.store(false, Ordering::SeqCst);
    let owed = (BackingKind::Memory, sandbox(), 3);
    assert_eq!(runs.close_owed(), vec![owed]);
    // Answered once, it is owed no more.
    assert_eq!(runs.close_owed(), vec![]);
    let asked = (BackingKind::Memory, 3, Some(1));
    assert_eq!(*backings.closed.lock(), vec![asked; 3]);
}

/// A publication reads the device of a run's disks while its sandbox is killed: the memory goes
/// with the VMM, the disks' device with the last reader.
#[test]
fn a_run_s_root_backing_stays_for_its_readers_after_its_vmm_exits() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = Arc::new(ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    ));
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let generation = ExecutionGeneration(3);
    let closure = closure();
    assert!(runs.keep(sandbox(), generation).is_none());
    runs.open_memory(
        sandbox(),
        generation,
        &closure,
        &MemoryPlay::default(),
        None,
    )
    .unwrap()
    .unwrap();
    runs.open_disk(
        &vm,
        sandbox(),
        generation,
        &closure,
        &closure.disks[0],
        None,
    )
    .unwrap();
    let backend = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
    runs.launched(sandbox(), generation, backend);
    // A reader that ends first closes nothing.
    drop(runs.keep(sandbox(), generation).unwrap());
    let one = runs.keep(sandbox(), generation).unwrap();
    let two = runs.keep(sandbox(), generation).unwrap();
    runs.release(backend);
    let memory = (BackingKind::Memory, 3, Some(1));
    assert_eq!(*backings.closed.lock(), vec![memory]);
    // The node's keeper closes no backing of a run that holds.
    assert!(runs.holds(sandbox(), generation));
    drop(one);
    assert_eq!(backings.closed.lock().len(), 1);
    drop(two);
    let root = (BackingKind::Rootfs, 3, Some(2));
    assert_eq!(*backings.closed.lock(), vec![memory, root]);
    assert!(!runs.holds(sandbox(), generation));
}

#[test]
fn a_run_a_restart_adopted_holds_its_backings_until_its_vmm_exits() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    // A process that started over: an earlier one opened the run's backings.
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let generation = ExecutionGeneration(3);
    assert!(!runs.holds(sandbox(), generation));
    let backend = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
    runs.launched(sandbox(), generation, backend);
    assert!(runs.holds(sandbox(), generation));
    assert!(!runs.holds(sandbox(), ExecutionGeneration(2)));
    // It is known by its VMM alone: it names no device and no closure. Its backing's records tell
    // of the end.
    assert!(!runs.ended(sandbox(), generation));
    backings.ended.store(true, Ordering::Relaxed);
    assert!(runs.ended(sandbox(), generation));
    assert!(!runs.ended(sandbox(), ExecutionGeneration(2)));
    assert_eq!(runs.memory_node(sandbox(), generation), None);
    assert_eq!(runs.memory_run(sandbox()), None);
    assert_eq!(runs.root_run(sandbox()), None);
    assert!(runs.running_closures().is_empty());
    // Its VMM exits: no run holds the backings, and the keeper closes the ones listed.
    runs.release(backend);
    assert!(!runs.holds(sandbox(), generation));
    assert!(backings.closed.lock().is_empty());
}

#[test]
fn a_closure_with_no_memory_chain_opens_no_memory_backing() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let mut closure = closure();
    closure.memory = None;
    assert!(
        runs.open_memory(
            sandbox(),
            ExecutionGeneration(1),
            &closure,
            &MemoryPlay::default(),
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
            lowers: Vec::new(),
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
            paged: false,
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
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let generation = ExecutionGeneration(2);
    let closure = closure();
    runs.open_memory(
        sandbox(),
        generation,
        &closure,
        &MemoryPlay::default(),
        None,
    )
    .unwrap()
    .unwrap();
    runs.open_disk(
        &vm,
        sandbox(),
        generation,
        &closure,
        &closure.disks[0],
        None,
    )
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
        let lowers = spec.lowers.len();
        let mut root = self.leased.open_root(spec)?;
        // Each lower image's device, beside the root's.
        root.lowers = (0..lowers)
            .map(|index| root.node.with_extension(format!("lower{index}")))
            .collect();
        Ok(root)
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
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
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
    runs.open_memory(
        sandbox(),
        generation,
        &closure,
        &MemoryPlay::default(),
        None,
    )
    .unwrap();
    let _ = runs.open_disk(
        &vm,
        sandbox(),
        generation,
        &closure,
        &closure.disks[0],
        None,
    );
    // A recorder's images alone open a root backing of their own, held as well while it opens.
    runs.open_images(sandbox(), ExecutionGeneration(2), &closure, &[recording(0)])
        .unwrap();
    assert_eq!(
        *backings.held.lock(),
        vec![
            (BackingKind::Memory, true),
            (BackingKind::Rootfs, true),
            (BackingKind::Rootfs, true)
        ]
    );
    // An open that fails leaves the hold to the lay-out's close of the run.
    backings.refuse.store(true, Ordering::SeqCst);
    let generation = ExecutionGeneration(3);
    assert!(
        runs.open_memory(
            sandbox(),
            generation,
            &closure,
            &MemoryPlay::default(),
            None
        )
        .is_err()
    );
    assert!(runs.holds(sandbox(), generation));
    runs.close_run(sandbox(), generation.0);
    assert!(!runs.holds(sandbox(), generation));
}

#[test]
fn a_recorder_maps_its_images_from_one_backing_of_recording_devices_that_read_their_files() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let generation = ExecutionGeneration(5);
    let mut closure = closure();
    closure.disks.clear();
    // Before any image is mapped, the run reads no image record.
    assert!(runs.image_reads(sandbox(), generation).unwrap().is_empty());
    let nodes = runs
        .open_images(
            sandbox(),
            generation,
            &closure,
            &[recording(0), recording(2)],
        )
        .unwrap();
    assert_eq!(nodes.len(), 2);
    assert!(runs.holds(sandbox(), generation));
    let spec = backings.roots.lock()[0].clone();
    // A backing of the images alone: no disk of its own, each image recording, read from its
    // decoded file.
    assert!(spec.manifest.is_empty());
    assert_eq!(spec.lowers.len(), 2);
    assert!(spec.lowers.iter().all(|lower| lower.recording));
    assert_eq!(
        spec.lowers[1].decoded.as_deref(),
        Some(std::path::Path::new("/data/decoded/sha256-2.img"))
    );
    assert_eq!(spec.lowers[1].manifest, "{\"image\":2}");
    assert_eq!(spec.execution, 5);

    let record = agentrun_node_channel::records::backing::DiskReadRecord {
        version: agentrun_node_channel::records::RecordVersion::CURRENT,
        reads: 1,
        full: false,
        block_bytes: 4096,
        runs: vec![[3, 1]],
    };
    *backings.lower_reads.lock() = vec![None, Some(record.clone())];
    // Each record is answered with its image's place among the overlay's.
    assert_eq!(
        runs.image_reads(sandbox(), generation).unwrap(),
        vec![(0, None), (2, Some(record))]
    );
    // One root backing serves an execution: a second is refused, as are images beside a disk.
    assert!(
        runs.open_images(sandbox(), generation, &closure, &[recording(0)])
            .is_err()
    );
    runs.close_run(sandbox(), 5);
    assert_eq!(
        backings.closed.lock().clone(),
        vec![(BackingKind::Rootfs, 5, Some(1))]
    );
    assert!(!runs.holds(sandbox(), generation));
}

#[test]
fn a_run_that_stands_on_a_root_device_maps_no_recording_image() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let generation = ExecutionGeneration(4);
    let closure = closure();
    runs.open_disk(
        &vm,
        sandbox(),
        generation,
        &closure,
        &closure.disks[0],
        None,
    )
    .unwrap();
    // One root backing serves an execution: the run's disk has it, so no backing of recording
    // images opens beside it, and the run reads no image record.
    assert!(
        runs.open_images(sandbox(), generation, &closure, &[recording(0)])
            .is_err()
    );
    assert_eq!(backings.roots.lock().len(), 1);
    assert!(backings.roots.lock()[0].lowers.is_empty());
    assert!(runs.image_reads(sandbox(), generation).unwrap().is_empty());
    assert!(backings.root_flushes.lock().is_empty());
    // An empty list of images opens nothing either.
    assert!(
        runs.open_images(sandbox(), ExecutionGeneration(6), &closure, &[])
            .is_err()
    );
    assert_eq!(backings.roots.lock().len(), 1);
    // The run's close closes the one root backing, its disk's.
    runs.close_run(sandbox(), 4);
    assert_eq!(
        backings.closed.lock().clone(),
        vec![(BackingKind::Rootfs, 4, Some(1))]
    );
}

#[test]
fn a_restore_serves_each_image_it_does_not_hold_decoded_whose_chain_its_closure_names() {
    use agentrun_vmm_ir::OverlayTransport;

    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let (a, b, c) = (
        crate::testing::image_chain(b"a"),
        crate::testing::image_chain(b"b"),
        crate::testing::image_chain(b"c"),
    );
    let reads = agentrun_node_channel::records::backing::ImageReadsRef {
        digest: format!("sha256:{}", "ab".repeat(32)),
        size: 100,
    };
    let mut served = closure();
    served.images = vec![served_image(&a), served_image(&b)];
    served.image_reads = Some(reads.clone());
    // Image `a` is decoded here; `b` is not; `c` is not, and the closure names no chain of it.
    let held = decoded_of(data, &a);
    std::fs::create_dir_all(held.parent().unwrap()).unwrap();
    std::fs::write(&held, b"decoded").unwrap();
    let overlay = overlay_of(data, &[&a, &b, &c], OverlayTransport::Block);
    let images = super::images_to_serve(&served, Some(&overlay), &[data.to_path_buf()], false)
        .unwrap()
        .unwrap();
    assert_eq!(images.places, vec![1]);
    assert_eq!(images.lowers.len(), 1);
    assert_eq!(images.lowers[0].manifest, b);
    assert_eq!(images.lowers[0].grants, served.images[1].grants);
    assert!(!images.lowers[0].recording && images.lowers[0].decoded.is_none());
    assert_eq!(images.image_reads, Some(reads));

    // A pmem image maps a served device only where the VMM maps one as pmem.
    let pmem = overlay_of(data, &[&a, &b], OverlayTransport::Pmem);
    assert!(super::images_to_serve(&served, Some(&pmem), &[data.to_path_buf()], false).is_err());
    let images = super::images_to_serve(&served, Some(&pmem), &[data.to_path_buf()], true)
        .unwrap()
        .unwrap();
    assert_eq!(images.places, vec![1]);

    // Every image decoded, a closure that names none, or no overlay: nothing is served.
    let only_held = overlay_of(data, &[&a], OverlayTransport::Pmem);
    assert_eq!(
        super::images_to_serve(&served, Some(&only_held), &[data.to_path_buf()], false).unwrap(),
        None
    );
    assert_eq!(
        super::images_to_serve(&closure(), Some(&overlay), &[data.to_path_buf()], true).unwrap(),
        None
    );
    assert_eq!(
        super::images_to_serve(&served, None, &[data.to_path_buf()], true).unwrap(),
        None
    );
}

/// One root backing serves an execution: a run that stands on a served disk has the disk's
/// backing serve its images beside the disk's device; one that stands on none opens a backing
/// of the images alone. Either is the run's one root backing, closed with it, and either one's
/// end ends the run.
#[test]
fn a_run_s_images_are_served_beside_its_disk_or_by_a_backing_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let vm_dir = dir.path().join("vm");
    std::fs::create_dir(&vm_dir).unwrap();
    let vm = VmDir::at(&vm_dir);
    let closure = closure();
    let images = to_serve(&[0, 2]);

    // Beside the disk: the disk's backing names the images and the document they play back.
    let generation = ExecutionGeneration(7);
    let (base, nodes) = runs
        .open_disk(
            &vm,
            sandbox(),
            generation,
            &closure,
            &closure.disks[0],
            Some(&images),
        )
        .unwrap();
    assert!(vm.file(&base).exists());
    assert_eq!(
        nodes,
        vec![
            dir.path().join("ublkb1-lower0"),
            dir.path().join("ublkb1-lower1")
        ]
    );
    let root = backings.roots.lock()[0].clone();
    assert_eq!(root.manifest, "{\"disk\":1}");
    assert_eq!(root.lowers, images.lowers);
    assert_eq!(root.image_reads, images.image_reads);
    // The run stands on a root device: no backing of its images alone opens beside it.
    assert!(
        runs.open_lowers(sandbox(), generation, &closure, &images)
            .is_err()
    );
    assert_eq!(backings.roots.lock().len(), 1);
    runs.close_run(sandbox(), 7);
    assert_eq!(
        backings.closed.lock().clone(),
        vec![(BackingKind::Rootfs, 7, Some(1))]
    );

    // No served disk: a backing of the images alone, each a shared image's device.
    let generation = ExecutionGeneration(8);
    let mut alone = closure.clone();
    alone.disks.clear();
    let nodes = runs
        .open_lowers(sandbox(), generation, &alone, &images)
        .unwrap();
    assert_eq!(nodes.len(), 2);
    assert!(runs.holds(sandbox(), generation));
    let root = backings.roots.lock()[1].clone();
    assert!(root.manifest.is_empty());
    assert_eq!(root.lowers, images.lowers);
    assert!(root.lowers.iter().all(|lower| !lower.recording));
    assert_eq!(root.image_reads, images.image_reads);
    // One root backing serves an execution: a second is refused.
    assert!(
        runs.open_lowers(sandbox(), generation, &alone, &images)
            .is_err()
    );
    // The guest maps the images' devices: their backing's end ends the run.
    assert!(!runs.ended(sandbox(), generation));
    backings.ended.store(true, Ordering::Relaxed);
    assert!(runs.ended(sandbox(), generation));
    runs.close_run(sandbox(), 8);
    assert_eq!(
        backings.closed.lock().clone(),
        vec![
            (BackingKind::Rootfs, 7, Some(1)),
            (BackingKind::Rootfs, 8, Some(2))
        ]
    );
    assert!(!runs.holds(sandbox(), generation));
}

#[test]
fn a_memory_open_the_layout_does_not_map_is_closed_when_the_right_one_opens() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let generation = ExecutionGeneration(5);
    let closure = closure();
    // The open sent beside the disks answers, and the layout then opens another device.
    let early = runs
        .send_memory(
            sandbox(),
            generation,
            &closure,
            &MemoryPlay::default(),
            None,
        )
        .unwrap()
        .unwrap()
        .wait()
        .unwrap();
    let reopened_before = crate::metrics::METRICS.memory_open_reopened_total.value();
    let mapped = runs
        .open_memory(
            sandbox(),
            generation,
            &closure,
            &MemoryPlay::default(),
            None,
        )
        .unwrap()
        .unwrap();
    assert_ne!(early.node, mapped.node);
    assert_eq!(runs.memory_node(sandbox(), generation), Some(mapped.node));
    // The early device closed at once; the run stands on the second alone.
    assert_eq!(
        *backings.closed.lock(),
        vec![(BackingKind::Memory, 5, Some(1))]
    );
    assert!(crate::metrics::METRICS.memory_open_reopened_total.value() > reopened_before);
    // The run's close closes the device it maps.
    runs.close_run(sandbox(), generation.0);
    assert_eq!(
        *backings.closed.lock(),
        vec![
            (BackingKind::Memory, 5, Some(1)),
            (BackingKind::Memory, 5, Some(2)),
        ]
    );
}

#[test]
fn a_run_names_the_first_generation_whose_data_its_memory_device_reads() {
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    let runs = ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        MemoryOpen::default(),
    );
    let (generation, play) = (ExecutionGeneration(1), MemoryPlay::default());
    runs.open_memory(sandbox(), generation, &closure(), &play, None)
        .unwrap();
    assert_eq!(runs.running_closures()[0].memory, Some(0));
    let part = |base: Option<&str>| PartOpen {
        first: 1,
        last: 1,
        base: base.map(PathBuf::from),
    };
    assert_eq!(part(Some("/store/base.img")).reads_from(), 1);
    // With no base to map, the device under the part reads the generations below it.
    assert_eq!(part(None).reads_from(), 0);
}

/// The pages of a device are every guest's of its chain: a pager serves only where the remote process
/// presents none, and the node asks for one. It serves one VMM, which it is told of once.
#[test]
fn a_pager_serves_a_whole_chain_where_no_device_presents_it() {
    use agentrun_vmm_driver::{GuestPager as _, PagedVmm};
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    backings.pages.store(true, Ordering::SeqCst);
    let of = |pager| {
        let open = MemoryOpen {
            pager,
            ..MemoryOpen::default()
        };
        Arc::new(ServedRuns::new(
            Arc::clone(&backings) as Arc<dyn ServedBackings>,
            open,
        ))
    };
    let (closure, play) = (closure(), MemoryPlay::default());
    let generation = ExecutionGeneration(3);
    // With devices the chain is a device's, though the node would take a pager.
    let runs = of(true);
    assert!(!runs.pages());
    let opened = runs.open_memory(sandbox(), ExecutionGeneration(2), &closure, &play, None);
    assert!(!opened.unwrap().unwrap().paged);
    assert!(
        runs.memory_pager(sandbox(), ExecutionGeneration(2))
            .is_none()
    );

    backings.no_devices.store(true, Ordering::SeqCst);
    // A node that does not ask for a pager takes none, whatever the process offers.
    assert!(!of(false).pages());
    assert!(runs.pages());
    let opened = runs.open_memory(sandbox(), generation, &closure, &play, None);
    let nodes = opened.unwrap().unwrap();
    assert!(nodes.paged);
    assert_eq!(runs.memory_node(sandbox(), generation), None);
    let pager = runs.memory_pager(sandbox(), generation).unwrap();
    let soon = || Instant::now() + Duration::from_millis(20);
    // No VMM came: nothing is armed.
    assert!(pager.armed(soon()).is_err());
    let vmm = PagedVmm {
        pid: 77,
        start_ticks: 5,
        uid: 0,
    };
    assert_eq!(pager.arrive(vmm, soon()).unwrap(), nodes.node);
    pager.armed(soon()).unwrap();

    let sent = backings.memory.lock();
    let whole: Vec<bool> = sent.iter().map(|spec| spec.device.is_none()).collect();
    assert_eq!(whole, [false, true]);
}

#[test]
fn a_start_hears_at_once_that_its_pager_ended() {
    use agentrun_vmm_driver::GuestPager as _;
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let backings = Arc::new(FakeBackings {
        dir: dir.path().to_path_buf(),
        ..FakeBackings::default()
    });
    backings.pages.store(true, Ordering::SeqCst);
    backings.no_devices.store(true, Ordering::SeqCst);
    // The node's settings of playback and of the pager's span go with the open.
    let open = MemoryOpen {
        pager: true,
        playback_install: Some(false),
        prefetch_pages: 16,
        ..MemoryOpen::default()
    };
    let runs = Arc::new(ServedRuns::new(
        Arc::clone(&backings) as Arc<dyn ServedBackings>,
        open,
    ));
    let (closure, play) = (closure(), MemoryPlay::default());
    let generation = ExecutionGeneration(3);
    runs.open_memory(sandbox(), generation, &closure, &play, None)
        .unwrap();
    let sent: Vec<_> = backings
        .memory
        .lock()
        .iter()
        .map(|spec| (spec.playback_install, spec.prefetch_pages))
        .collect();
    assert_eq!(sent, [(Some(false), 16)]);
    let pager = runs.memory_pager(sandbox(), generation).unwrap();
    backings.ended.store(true, Ordering::SeqCst);
    let asked = Instant::now();
    let refused = pager.armed(asked + Duration::from_secs(60)).unwrap_err();
    assert!(refused.to_string().contains("ended"), "{refused}");
    assert!(asked.elapsed() < Duration::from_secs(30));
}

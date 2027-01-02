#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_chains::names::{base_name, image_name, index_name, sealed_name, writer_name};
use agentrun_chains::writer::is_sealed;
use agentrun_chains::{DiskChain, HOLD_MOST, Hold, Shards};
use agentrun_error::ErrorExt as _;
use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration, SandboxId};
use agentrun_vmm_driver::{Capture, CaptureForm, MemoryForm};
use agentrun_vmm_ir::test_support::linux_spec;
use agentrun_vmm_ir::{DriveRole, Root, RootBacking, VmDescription, VmSpec};

use super::{HeldChains, LocalAssembly, LocalSettings, TemplateRecord};
use crate::subsystems::StartAssembly;

const TEMPLATE: &str = "t0a1b2c3/base:1";

struct Fixture {
    dir: tempfile::TempDir,
    assembly: LocalAssembly,
}

fn fixture() -> Fixture {
    let dir = crate::testing::extent_dir("la");
    let assembly = LocalAssembly::open(LocalSettings::new(
        dir.path().join("data"),
        dir.path().join("templates"),
        "memory.img",
    ))
    .unwrap();
    let spec = linux_spec(&dir.path().display().to_string()).unwrap();
    assembly
        .install_template(TemplateRecord {
            reference: TEMPLATE.to_owned(),
            identity: Some(serde_json::json!({ "root": "sha256:test" })),
            spec,
            disk_mib: 1_024,
            disk_base: None,
            kernel: None,
            boot_args: "console=off".to_owned(),
            before_checkpoint: false,
            after_restore: true,
            agent_wire: 1,
            network_adapter_profile_version: 1,
            chains: None,
        })
        .unwrap();
    Fixture { dir, assembly }
}

fn sandbox() -> SandboxId {
    crate::testing::sandbox()
}

fn backend(n: u64) -> BackendId {
    BackendId::new(BackendKind::Firecracker, 1, n).unwrap()
}

/// The template disk's drive index in `spec`'s layout.
fn root_drive(spec: &VmSpec) -> u32 {
    let description = VmDescription::new(spec.clone()).unwrap();
    let slot = description
        .layout()
        .drives()
        .iter()
        .find(|slot| slot.role == DriveRole::TemplateDisk)
        .unwrap()
        .index;
    u32::try_from(slot).unwrap()
}

fn root_writer(spec: &VmSpec) -> PathBuf {
    match &spec.root {
        Root::Block {
            backing: RootBacking::LocalChain { writer, .. },
            ..
        } => writer.as_path().to_path_buf(),
        other => panic!("not a chain root: {other:?}"),
    }
}

impl Fixture {
    fn boot(&self, sandbox: SandboxId, generation: u64) -> VmSpec {
        let template = self.assembly.resolve_template(TEMPLATE).unwrap();
        self.assembly
            .lay_out_boot(
                sandbox,
                ExecutionGeneration(generation),
                &template,
                template.spec.clone(),
                None,
            )
            .unwrap()
    }

    /// A checkpoint directory a backend wrote, with its memory.
    fn checkpoint(&self, name: &str) -> PathBuf {
        let dir = self.dir.path().join("data").join("snapshots").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("memory.img"), b"memory").unwrap();
        dir
    }

    fn capture(&self, name: &str, spec: &VmSpec, form: CaptureForm) -> Capture {
        let description = VmDescription::new(spec.clone()).unwrap();
        Capture {
            form,
            dir: self.checkpoint(name),
            files: Vec::new(),
            memory: MemoryForm::Image,
            memory_bytes: description.memory_bytes(),
            disks: Vec::new(),
            description,
            given_back: Vec::new(),
            drops_scratch: false,
        }
    }
}

#[test]
fn a_node_opens_no_delta_root_that_its_file_system_s_probe_refuses() {
    let dir = crate::testing::extent_dir("probed");
    let mut settings = LocalSettings::new(
        dir.path().join("data"),
        dir.path().join("templates"),
        "memory.img",
    );
    settings.probe_file_systems = true;
    let opened = LocalAssembly::open(settings.clone());
    // What the file system of a test's directory can do is its host's: the probe says it.
    let root = Shards::open(&settings.shard_dirs()).unwrap();
    let root = root.first().path();
    match (opened, agentrun_cow::probe(root, true)) {
        (Ok(_), Ok(())) => {}
        (Err(refused), Err(probed)) => assert_eq!(refused.to_string(), probed.to_string()),
        (opened, probed) => panic!("{:?} {probed:?}", opened.map(|_| ())),
    }
    let mut names = fs::read_dir(root).unwrap().map(|name| name.unwrap());
    assert!(names.all(|name| !name.file_name().to_string_lossy().starts_with(".probe")));
}

#[test]
fn a_template_is_held_by_its_record_and_read_again_after_a_restart() {
    let fixture = fixture();
    let resolved = fixture.assembly.resolve_template(TEMPLATE).unwrap();
    assert_eq!(resolved.reference, TEMPLATE);
    assert!(resolved.hooks.after_restore);
    assert_eq!(resolved.disk_mib, 1_024);

    // A new assembly over the same directories reads the record.
    let again = LocalAssembly::open(LocalSettings::new(
        fixture.dir.path().join("data"),
        fixture.dir.path().join("templates"),
        "memory.img",
    ))
    .unwrap();
    assert_eq!(again.resolve_template(TEMPLATE).unwrap(), resolved);
    let missing = again.resolve_template("t0a1b2c3/other:1").unwrap_err();
    assert!(missing.to_string().contains("not held here"), "{missing}");
}

#[test]
fn a_template_whose_record_is_torn_or_whose_image_is_gone_is_not_held() {
    let fixture = fixture();
    let open = || {
        LocalAssembly::open(LocalSettings::new(
            fixture.dir.path().join("data"),
            fixture.dir.path().join("templates"),
            "memory.img",
        ))
        .unwrap()
    };
    let decoded = fixture.dir.path().join("data").join("decoded");
    fs::create_dir_all(&decoded).unwrap();
    let base = decoded.join("base.img");
    fs::write(&base, b"decoded").unwrap();
    let mut record = TemplateRecord::clone(&fixture.assembly.template(TEMPLATE).unwrap());
    record.disk_base = Some(base.clone());
    fixture.assembly.install_template(record.clone()).unwrap();
    assert!(open().resolve_template(TEMPLATE).is_ok());

    // The decoded store was filled in another boot of the host, and is a fresh one now.
    fs::remove_file(&base).unwrap();
    let assembly = open();
    let gone = assembly.resolve_template(TEMPLATE).unwrap_err();
    assert!(gone.to_string().contains("not held here"), "{gone}");
    // The next registration decodes the image again and finds the record good.
    fs::write(&base, b"decoded").unwrap();
    assert!(assembly.resolve_template(TEMPLATE).is_ok());

    let path = fixture
        .dir
        .path()
        .join("templates")
        .join(crate::subsystems::local::record_name(TEMPLATE));
    let length = fs::metadata(&path).unwrap().len();
    fs::write(&path, vec![0u8; usize::try_from(length).unwrap()]).unwrap();
    let assembly = open();
    let torn = assembly.resolve_template(TEMPLATE).unwrap_err();
    assert!(torn.to_string().contains("not held here"), "{torn}");
    assert!(!path.exists(), "a torn record goes");
    assembly.install_template(record).unwrap();
    assert!(open().resolve_template(TEMPLATE).is_ok());
}

#[test]
fn a_boot_lays_out_a_writer_over_the_template_disk() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));
    let writer = root_writer(&spec);
    assert_eq!(writer, run.join(writer_name(drive)));
    assert!(!is_sealed(&writer).unwrap(), "a new writer is not sealed");
    // The base is named by a symlink to a base of holes of the disk's size.
    let base = fs::read_link(run.join(base_name(drive))).unwrap();
    assert_eq!(fs::metadata(&base).unwrap().len(), 1 << 30);
    // The drive's symlink names the writer; the chain walks to the base.
    assert_eq!(
        fs::read_link(run.join(format!("d{drive}"))).unwrap(),
        writer
    );
    let chain = DiskChain::from_writer(&run, &writer_name(drive)).unwrap();
    assert!(chain.sealed().is_empty());
    VmDescription::new(spec).unwrap();
}

#[test]
fn a_pause_seals_into_a_hold_and_a_restore_lays_a_new_writer_over_it() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(1), backend(1));

    let capture = fixture.capture("cp-1", &spec, CaptureForm::Ends);
    let held = fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
    let held: HeldChains = serde_json::from_value(held).unwrap();
    assert_eq!(held.hold, "cp-1");
    assert_eq!(held.drives.len(), 1);
    let head = sealed_name("cp-1", drive, None);
    assert_eq!(held.drives[0].head, head);

    let hold = Hold::open(fixture.assembly.delta_root(), "cp-1").unwrap();
    assert!(is_sealed(&hold.dir().join(&head)).unwrap());
    assert!(hold.dir().join(index_name(&head)).exists());
    assert!(hold.owner_exists());
    assert!(capture.dir.join(image_name(drive)).exists());

    // The VMM exited: its chain directory goes; the hold keeps the sealed delta.
    fixture.assembly.release(sandbox, backend(1)).unwrap();
    assert!(
        !fixture
            .assembly
            .run_dir(sandbox, ExecutionGeneration(1))
            .exists()
    );
    assert!(
        !fixture
            .assembly
            .delta_root()
            .vms()
            .join(backend(1).to_string())
            .exists()
    );
    assert!(is_sealed(&hold.dir().join(&head)).unwrap());

    // The resume lays out a new run over the hold.
    let saved = VmDescription::new(spec.clone()).unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    let writer = root_writer(&laid.spec);
    assert_eq!(writer, run.join(writer_name(drive)));
    let chain = DiskChain::from_writer(&run, &writer_name(drive)).unwrap();
    assert_eq!(chain.sealed().len(), 1);
    assert_eq!(chain.sealed()[0].name, head);
    // The base is the store's file the checkpoint links, which every VMM may read; never a
    // path into the checkpoint, which no VMM reaches.
    let base = std::fs::read_link(run.join(agentrun_chains::names::base_name(drive))).unwrap();
    assert!(
        base.starts_with(fixture.dir.path().join("data").join("decoded")),
        "the base is {}",
        base.display()
    );
    assert_eq!(laid.memory.image, capture.dir.join("memory.img"));
    assert!(
        fixture
            .assembly
            .memory_layers(sandbox, ExecutionGeneration(2))
            .is_none()
    );

    // The checkpoint's removal releases its hold.
    fixture.assembly.release_checkpoint(&capture.dir).unwrap();
    assert!(Hold::open(fixture.assembly.delta_root(), "cp-1").is_err());
}

#[test]
fn a_restore_over_a_flat_memory_image_links_it_by_its_id_and_maps_it() {
    use std::os::unix::fs::MetadataExt;
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(1), backend(1));
    let capture = fixture.capture("cp-flat", &spec, CaptureForm::Ends);
    fixture.assembly.seal(sandbox, &capture).unwrap();
    fixture.assembly.release(sandbox, backend(1)).unwrap();
    let image = fixture.dir.path().join("flat.img");
    fs::write(&image, vec![0u8; 4096]).unwrap();
    let mapped = crate::flat::MappedImage {
        remote: None,
        under_hold: false,
        id: crate::flat::ImageId::new(),
        image: image.clone(),
        read_first: Vec::new(),
        part: None,
    };

    let saved = VmDescription::new(spec.clone()).unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory {
                image: Some(&mapped),
                part: None,
                paged: None,
            },
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    // The run maps the image through a link of its own, one inode with the catalog's file.
    assert_eq!(laid.memory.image, run.join(mapped.link_name()));
    assert_eq!(
        fs::metadata(&laid.memory.image).unwrap().ino(),
        fs::metadata(&image).unwrap().ino()
    );
    // A restart finds the image the VMM maps by the link's name.
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(2), backend(2));
    assert_eq!(fixture.assembly.mapped_image(backend(2)), Some(mapped.id));
    assert_eq!(fixture.assembly.mapped_image(backend(3)), None);
    // The release takes the link away; the image stays the catalog's.
    fixture.assembly.release(sandbox, backend(2)).unwrap();
    assert_eq!(fixture.assembly.mapped_image(backend(2)), None);
    assert_eq!(fs::metadata(&image).unwrap().nlink(), 1);
}

#[test]
fn a_checkpoint_of_a_run_over_a_served_closure_names_the_closure_and_copies_no_device() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(1), backend(1));
    // The run stands on a closure the remote process serves: its directory keeps the closure's
    // record, and the drive's base is a served device's descriptor.
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    };
    super::write_served(&closure, &run).unwrap();
    std::os::unix::fs::symlink("/dev/null", run.join(agentrun_chains::device_alias(drive)))
        .unwrap();

    let capture = fixture.capture("cp-served", &spec, CaptureForm::Ends);
    fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
    assert_eq!(
        crate::subsystems::ServedClosure::read(&capture.dir).unwrap(),
        Some(closure),
        "a restore of the checkpoint opens the closure's devices again"
    );
    assert!(
        !capture.dir.join(image_name(drive)).exists(),
        "a served device's descriptor is no image of the checkpoint"
    );
}

#[test]
fn a_snapshot_cuts_the_running_disk_and_a_rollback_restores_the_cut() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));

    let capture = fixture.capture("snap-1", &spec, CaptureForm::Resumes);
    fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
    // The guest runs on a new writer over the sealed delta.
    let link = fs::read_link(run.join(format!("d{drive}"))).unwrap();
    assert_ne!(link, run.join(writer_name(drive)));
    let chain = DiskChain::from_writer(&run, &link.file_name().unwrap().to_string_lossy()).unwrap();
    assert_eq!(chain.sealed()[0].name, sealed_name("snap-1", drive, None));

    // A second snapshot cuts the new writer.
    let second = fixture.capture("snap-2", &spec, CaptureForm::Resumes);
    fixture.assembly.seal(sandbox, &second).unwrap().unwrap();
    let hold = Hold::open(fixture.assembly.delta_root(), "snap-2").unwrap();
    let held = hold.chain(&sealed_name("snap-2", drive, None)).unwrap();
    assert_eq!(held.sealed().len(), 2);

    // A rollback restores the first snapshot into the next run.
    let saved = VmDescription::new(spec).unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let rolled = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    assert_eq!(root_writer(&laid.spec), rolled.join(writer_name(drive)));
    let chain = DiskChain::from_writer(&rolled, &writer_name(drive)).unwrap();
    assert_eq!(chain.sealed().len(), 1);
}

#[test]
fn a_seal_that_a_kill_waits_for_folds_nothing() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let sealed_of = |name: &str| {
        let capture = fixture.capture(name, &spec, CaptureForm::Resumes);
        fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
        let hold = Hold::open(fixture.assembly.delta_root(), name).unwrap();
        let chain = hold.chain(&sealed_name(name, drive, None)).unwrap();
        chain.sealed().len()
    };
    let assembly = &fixture.assembly;
    assembly.hurry(crate::testing::sandbox());
    let mut deepest = 0;
    let folded = |deepest: usize, now: usize| now <= deepest;
    let mut at = 0;
    loop {
        let now = sealed_of(&format!("snap-{at}"));
        at += 1;
        if folded(deepest, now) {
            break;
        }
        deepest = now;
        assert!(at < 32, "no capture ever folded");
    }
    // Two kills wait: the end of one leaves the other's wait.
    assembly.hurry(sandbox);
    assembly.hurry(sandbox);
    assembly.hurried(sandbox);
    let mut before = sealed_of("hurried-0");
    for more in 1..=deepest {
        let now = sealed_of(&format!("hurried-{more}"));
        assert_eq!(now, before + 1);
        before = now;
    }
    assembly.hurried(sandbox);
    assert!(sealed_of("calm") <= before);
}

#[test]
fn a_hold_stays_within_its_depth_over_many_pauses() {
    let fixture = fixture();
    let sandbox = sandbox();
    let mut spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let mut generation = 1;
    for cycle in 0..(HOLD_MOST + 8) {
        let name = format!("cp-{cycle}");
        let capture = fixture.capture(&name, &spec, CaptureForm::Ends);
        fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
        let hold = Hold::open(fixture.assembly.delta_root(), &name).unwrap();
        let chain = hold.chain(&sealed_name(&name, drive, None)).unwrap();
        assert!(chain.sealed().len() <= HOLD_MOST, "cycle {cycle}");
        fixture
            .assembly
            .unwind(sandbox, ExecutionGeneration(generation))
            .unwrap();
        generation += 1;
        let saved = VmDescription::new(spec.clone()).unwrap();
        spec = fixture
            .assembly
            .lay_out_restore(
                sandbox,
                ExecutionGeneration(generation),
                &capture.dir,
                &saved,
                None,
                crate::flat::PlannedMemory::default(),
            )
            .unwrap()
            .spec;
    }
}

/// A move's rounds sent each delta that they cut: its stop holds those very files, where a pause
/// folds four of one level.
#[test]
fn the_stop_of_a_move_holds_the_deltas_that_its_rounds_cut() {
    let stopped = |form| {
        let fixture = fixture();
        let sandbox = sandbox();
        let spec = fixture.boot(sandbox, 1);
        let drive = root_drive(&spec);
        let inodes = |chain: &DiskChain| -> Vec<_> {
            chain.sealed().iter().map(|delta| delta.inode).collect()
        };
        for round in 1..=3 {
            let name = format!("round-{round}");
            let capture = fixture.capture(&name, &spec, CaptureForm::Resumes);
            fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
        }
        let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));
        let writer = agentrun_chains::names::newest_writer_name(&run, drive);
        let cut = inodes(&DiskChain::from_writer(&run, &writer).unwrap());
        let capture = fixture.capture("stop", &spec, form);
        fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
        let hold = Hold::open(fixture.assembly.delta_root(), "stop").unwrap();
        let chain = hold.chain(&sealed_name("stop", drive, None)).unwrap();
        (cut, inodes(&chain))
    };
    let (cut, held) = stopped(CaptureForm::Held);
    assert_eq!((cut.len(), held.len()), (3, 4));
    assert_eq!(held[1..], cut[..]);
    let (_, paused) = stopped(CaptureForm::Ends);
    assert_eq!(paused.len(), 1);
}

#[test]
fn a_restore_of_a_checkpoint_with_no_hold_is_refused_and_leaves_nothing() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let dir = fixture.checkpoint("unknown");
    let saved = VmDescription::new(spec).unwrap();
    let error = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap_err();
    assert!(error.to_string().contains("not held here"), "{error}");
    assert!(
        !fixture
            .assembly
            .run_dir(sandbox, ExecutionGeneration(2))
            .exists()
    );
}

#[test]
fn a_flat_closure_is_linked_into_the_run_and_a_writer_laid_over_it() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let dir = fixture.checkpoint("remote-flat");
    fs::File::create(dir.join(image_name(drive)))
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    let saved = VmDescription::new(spec).unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    assert_eq!(root_writer(&laid.spec), run.join(writer_name(drive)));
    let base = fs::read_link(run.join(base_name(drive))).unwrap();
    assert_eq!(base, run.join(format!("drive-{drive}.image")));
    // The image is the run's own link: the closure's removal leaves the disk whole.
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(fs::metadata(&base).unwrap().len(), 1 << 30);
}

/// The guard takes a laid-out disk back between a start's read of the served record and its look
/// for the disk's delta: the record names the disk by then, and a file of holes has its name.
#[test]
fn a_disk_the_guard_took_back_meanwhile_is_no_flat_disk() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let saved = VmDescription::new(spec).unwrap();
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: vec![crate::subsystems::ServedDisk {
            drive,
            chain: crate::subsystems::ServedChain {
                manifest: String::new(),
                document: agentrun_identity::ObjectDigest::from_bytes([1; 32]),
            },
        }],
        images: Vec::new(),
        image_reads: None,
    };
    for (name, is_refused) in [("remote-taken-back", true), ("captured-here", false)] {
        let dir = fixture.checkpoint(name);
        fs::File::create(dir.join(image_name(drive)))
            .unwrap()
            .set_len(1 << 30)
            .unwrap();
        super::write_served(&closure, &dir).unwrap();
        let checked = super::not_taken_back(&dir, drive);
        assert_eq!(checked.is_err(), is_refused, "{name}");
        super::not_taken_back(&dir, drive + 1).unwrap();
        let run = fixture.dir.path().join(format!("{name}.run"));
        fs::create_dir(&run).unwrap();
        let laid = fixture.assembly.lay_out_disks(
            &agentrun_chains::VmDir::at(&run),
            &dir,
            &saved,
            None,
            None,
            &mut super::LayoutLaps::new(),
        );
        match laid {
            Ok(_) => assert!(!is_refused, "{name}"),
            Err(error) => {
                assert!(is_refused, "{name}: {error}");
                assert!(matches!(
                    error.as_any().downcast_ref::<crate::EngineError>(),
                    Some(crate::EngineError::ArtifactUnavailable { .. })
                ));
            }
        }
    }
}

#[test]
fn a_flat_closure_of_a_store_s_image_stands_on_the_store_s_file_and_links_nothing() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let store = fixture.dir.path().join("data/decoded");
    fs::create_dir_all(&store).unwrap();
    let kept = store.join("shared.img");
    fs::File::create(&kept).unwrap().set_len(1 << 30).unwrap();
    let dir = fixture.checkpoint("remote-shared");
    fs::hard_link(&kept, dir.join(image_name(drive))).unwrap();
    let saved = VmDescription::new(spec).unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    assert_eq!(root_writer(&laid.spec), run.join(writer_name(drive)));
    assert_eq!(fs::read_link(run.join(base_name(drive))).unwrap(), kept);
    let links = std::os::unix::fs::MetadataExt::nlink(&fs::metadata(&kept).unwrap());
    assert_eq!(links, 2, "the store's and the closure's");
}

#[test]
fn an_unwound_start_gives_its_directory_back() {
    let fixture = fixture();
    let sandbox = sandbox();
    fixture.boot(sandbox, 1);
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));
    assert!(run.exists());
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(1))
        .unwrap();
    assert!(!run.exists());
    // A release of a VMM never named removes nothing.
    fixture.assembly.release(sandbox, backend(9)).unwrap();
}

#[test]
fn a_seal_interrupted_after_its_hold_is_finished_by_the_next() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let drive = root_drive(&spec);
    let capture = fixture.capture("cp-r", &spec, CaptureForm::Ends);
    let first = fixture.assembly.seal(sandbox, &capture).unwrap();
    // The checkpoint's image went missing; a second seal links it again and keeps the hold.
    fs::remove_file(capture.dir.join(image_name(drive))).unwrap();
    let second = fixture.assembly.seal(sandbox, &capture).unwrap();
    assert_eq!(first, second);
    assert!(capture.dir.join(image_name(drive)).exists());
}

#[test]
fn a_checkpoint_that_lacks_the_writer_of_a_disk_is_not_kept() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let capture = fixture.capture("cp-m", &spec, CaptureForm::Ends);
    fs::remove_file(root_writer(&spec)).unwrap();
    let error = fixture.assembly.seal(sandbox, &capture).unwrap_err();
    assert!(error.to_string().contains("does not read"), "{error}");
    assert!(
        Hold::open(fixture.assembly.delta_root(), "cp-m").is_err(),
        "no hold names the checkpoint"
    );
}

// ---------------------------------------------------------------- the engine over local chains

fn pause() -> crate::PauseRequest {
    crate::PauseRequest {
        mutation: crate::testing::mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// The chain directories under the delta root's `vms/` that are directories, not names.
fn run_dirs(node: &crate::testing::FakeNode) -> Vec<String> {
    let vms = node.local.as_ref().unwrap().delta_root().vms();
    let mut dirs: Vec<String> = fs::read_dir(vms)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    dirs.sort();
    dirs
}

#[test]
fn the_engine_lays_out_every_start_over_real_chains_and_releases_them() {
    use agentrun_node_store::NodeState;

    let mut node = crate::testing::FakeNode::local();
    let id = crate::testing::sandbox();
    let created = node.engine().create(node.boot_request(id)).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert_eq!(run_dirs(&node), vec![format!("{id}.g1")]);
    let backend = created.sandbox.backend_id().unwrap();
    let named = node
        .local
        .as_ref()
        .unwrap()
        .delta_root()
        .vms()
        .join(backend.to_string());
    assert!(
        fs::symlink_metadata(&named)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    // A pause seals the disk into the checkpoint's hold; the VMM's directory goes at its exit.
    let paused = node.engine().pause(id, pause()).unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    let checkpoint = PathBuf::from(&paused.entry().record.snapshot.as_ref().unwrap().directory);
    let name = checkpoint
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let hold = Hold::open(node.local.as_ref().unwrap().delta_root(), &name).unwrap();
    assert!(hold.owner_exists());
    let chain = paused
        .entry()
        .record
        .snapshot
        .as_ref()
        .unwrap()
        .disk_chain
        .clone()
        .unwrap();
    let held: HeldChains = serde_json::from_value(chain.value().clone()).unwrap();
    assert_eq!(held.hold, name);
    node.engine().run_chores();
    assert!(run_dirs(&node).is_empty(), "{:?}", run_dirs(&node));

    // A restart, then a resume over the hold, a snapshot and a rollback.
    node.restart();
    let resumed = node
        .engine()
        .resume(id, crate::testing::mutation())
        .unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    let generation = resumed.generation().0;
    assert_eq!(run_dirs(&node), vec![format!("{id}.g{generation}")]);
    let snapshot = node
        .engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    let rolled = node
        .engine()
        .rollback(
            id,
            crate::RollbackRequest {
                mutation: crate::testing::mutation(),
                artifact_id: snapshot.artifact_id,
            },
        )
        .unwrap();
    assert_eq!(rolled.state(), NodeState::Running);
    node.engine().run_chores();
    assert_eq!(
        run_dirs(&node),
        vec![format!("{id}.g{}", rolled.generation().0)]
    );

    // A kill: the last run's directory goes at its VMM's exit.
    node.engine().kill(id, crate::testing::mutation()).unwrap();
    node.engine().run_chores();
    assert!(run_dirs(&node).is_empty(), "{:?}", run_dirs(&node));
}

#[test]
fn a_vmm_exit_released_before_the_seal_keeps_the_disk_for_the_seal() {
    use agentrun_node_store::NodeState;

    use crate::kp::{Point, hook};

    let node = crate::testing::FakeNode::local();
    let id = crate::testing::sandbox();
    node.engine().create(node.boot_request(id)).unwrap();

    // The exit watch releases the pause's VMM as soon as it exits, before the pause seals.
    let engine = node.engine().clone();
    hook::arm(move |point, _| {
        if point == Point::Named("P3") {
            for exit in engine.core.chores.take_all() {
                engine.core.release_exit(&exit);
                engine.core.chores.push(exit);
            }
        }
        false
    });
    let paused = node.engine().pause(id, pause());
    hook::disarm();
    let paused = paused.unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    let chain = paused
        .entry()
        .record
        .snapshot
        .as_ref()
        .unwrap()
        .disk_chain
        .clone();
    assert!(chain.is_some(), "the seal held no disk");
    node.engine().run_chores();
    assert!(run_dirs(&node).is_empty(), "{:?}", run_dirs(&node));

    let resumed = node
        .engine()
        .resume(id, crate::testing::mutation())
        .unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
}

/// A child that the node forks for something else holds the files that were open at that moment,
/// with their locks, until it executes. The next step of an import waits for it.
#[test]
fn an_import_goes_on_where_a_forked_child_still_holds_its_delta() {
    let fixture = fixture();
    let holes = fixture.dir.path().join("holes");
    fs::File::create(&holes).unwrap().set_len(1 << 20).unwrap();
    let dir = fixture.dir.path().join("merging");
    fs::create_dir(&dir).unwrap();
    std::os::unix::fs::symlink(&holes, dir.join(base_name(0))).unwrap();
    let head = "import.d0.cow".to_owned();
    let delta = agentrun_chains::Writer::create(
        &dir,
        &head,
        agentrun_cow::delta::ParentKind::RawFile,
        &base_name(0),
        1 << 20,
        agentrun_chains::WriterOptions::default(),
    )
    .unwrap();
    let staged = crate::subsystems::StagedDelta {
        dir,
        head,
        drive: 0,
        size: 1 << 20,
        base: (holes, 0),
        names: Vec::new(),
    };
    let held = fs::File::open(&delta.path).unwrap();
    held.lock().unwrap();
    let child = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        drop(held);
    });
    let mut engine = super::open_import(&staged).unwrap();
    engine.write(0, &[7; 4096]).unwrap();
    child.join().unwrap();
}

/// Writes `byte` into page `page` of the memory writer at `path` as a VMM's diff does (and its
/// map byte, which a platform whose allocation does not record writes reads instead).
fn write_memory_page(path: &std::path::Path, page: u64, byte: u8) {
    use std::os::unix::fs::FileExt;
    let file = fs::File::options().write(true).open(path).unwrap();
    let header = agentrun_cow::DeltaHeader::decode(&fs::read(path).unwrap()[..4096]).unwrap();
    file.write_all_at(&[byte; 4096], header.payload_offset() + page * 4096)
        .unwrap();
    file.write_all_at(&[1], 4096 + page).unwrap();
}

#[test]
fn a_layered_guest_paused_and_restored_past_the_depth_limit_keeps_a_chain_it_can_stand_on() {
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let mut spec = fixture.boot(sandbox, 1);
    let mut generation = 1;
    // A layered guest's first memory writer, over a base of holes.
    let vm = root_writer(&spec).parent().unwrap().to_path_buf();
    let base = fixture.dir.path().join("memory-base.img");
    fs::File::create(&base)
        .unwrap()
        .set_len(PAGES * 4096)
        .unwrap();
    std::os::unix::fs::symlink(&base, vm.join(super::MEMORY_BASE)).unwrap();
    agentrun_chains::Writer::create(
        &vm,
        super::MEMORY_WRITER,
        agentrun_cow::delta::ParentKind::RawFile,
        super::MEMORY_BASE,
        PAGES * 4096,
        agentrun_chains::WriterOptions {
            payload_cache: agentrun_cow::delta::PayloadCache::PageCache,
            allocate_ahead: 0,
            ..agentrun_chains::WriterOptions::default()
        },
    )
    .unwrap();
    let mut expected = vec![0u8; (PAGES * 4096) as usize];
    for cycle in 0..40u64 {
        let vm = root_writer(&spec).parent().unwrap().to_path_buf();
        let page = (cycle * 7) % PAGES;
        write_memory_page(&vm.join(super::MEMORY_WRITER), page, cycle as u8 + 1);
        expected[(page * 4096) as usize..((page + 1) * 4096) as usize].fill(cycle as u8 + 1);
        let name = format!("mp-{cycle}");
        let mut capture = fixture.capture(&name, &spec, CaptureForm::Ends);
        capture.memory = MemoryForm::Layered;
        let held: HeldChains =
            serde_json::from_value(fixture.assembly.seal(sandbox, &capture).unwrap().unwrap())
                .unwrap();
        let head = held.memory.clone().unwrap();
        let hold = Hold::open(fixture.assembly.delta_root(), &name).unwrap();
        let chain = hold.chain(&head).unwrap();
        // A writer stands on the chain at the next restore.
        assert!(
            chain.sealed().len() < agentrun_cow::delta::MAX_LAYERS,
            "cycle {cycle}: {} layers",
            chain.sealed().len()
        );
        let reader = agentrun_chains::ChainReader::open(&chain, &base).unwrap();
        let mut memory = vec![0u8; (PAGES * 4096) as usize];
        reader.read(0, &mut memory).unwrap();
        assert_eq!(memory, expected, "cycle {cycle}");
        let table = agentrun_cow::RunTable::decode(
            &fs::read(hold.dir().join(format!("{head}.runs"))).unwrap(),
        )
        .unwrap();
        assert_eq!(table.layers as usize, chain.sealed().len());
        fixture
            .assembly
            .unwind(sandbox, ExecutionGeneration(generation))
            .unwrap();
        generation += 1;
        let saved = VmDescription::new(spec.clone()).unwrap();
        spec = fixture
            .assembly
            .lay_out_restore(
                sandbox,
                ExecutionGeneration(generation),
                &capture.dir,
                &saved,
                None,
                crate::flat::PlannedMemory::default(),
            )
            .unwrap()
            .spec;
        assert!(
            fixture
                .assembly
                .memory_layers(sandbox, ExecutionGeneration(generation))
                .is_some()
        );
    }
}

/// A layered guest's first memory writer over a base of holes of `pages` pages, in the chain
/// directory of the run `spec` names; answers the base.
fn layered_guest(fixture: &Fixture, spec: &VmSpec, pages: u64) -> PathBuf {
    let vm = root_writer(spec).parent().unwrap().to_path_buf();
    let base = fixture.dir.path().join("memory-base.img");
    fs::File::create(&base)
        .unwrap()
        .set_len(pages * 4096)
        .unwrap();
    std::os::unix::fs::symlink(&base, vm.join(super::MEMORY_BASE)).unwrap();
    agentrun_chains::Writer::create(
        &vm,
        super::MEMORY_WRITER,
        agentrun_cow::delta::ParentKind::RawFile,
        super::MEMORY_BASE,
        pages * 4096,
        agentrun_chains::WriterOptions {
            payload_cache: agentrun_cow::delta::PayloadCache::PageCache,
            allocate_ahead: 0,
            ..agentrun_chains::WriterOptions::default()
        },
    )
    .unwrap();
    base
}

/// Seals the layered capture `name` of the run `spec` names; answers the hold and its head.
fn seal_layered(fixture: &Fixture, spec: &VmSpec, name: &str) -> (Hold, String, Capture) {
    let mut capture = fixture.capture(name, spec, CaptureForm::Ends);
    capture.memory = MemoryForm::Layered;
    let held: HeldChains =
        serde_json::from_value(fixture.assembly.seal(sandbox(), &capture).unwrap().unwrap())
            .unwrap();
    let head = held.memory.unwrap();
    let hold = Hold::open(fixture.assembly.delta_root(), name).unwrap();
    (hold, head, capture)
}

fn read_memory(hold: &Hold, head: &str, base: &std::path::Path, pages: u64) -> Vec<u8> {
    let chain = hold.chain(head).unwrap();
    let reader = agentrun_chains::ChainReader::open(&chain, base).unwrap();
    let mut memory = vec![0u8; (pages * 4096) as usize];
    reader.read(0, &mut memory).unwrap();
    memory
}

fn run_table(hold: &Hold, head: &str) -> agentrun_cow::RunTable {
    agentrun_cow::RunTable::decode(&fs::read(hold.dir().join(format!("{head}.runs"))).unwrap())
        .unwrap()
}

#[test]
fn a_restore_of_fold_at_layers_folds_them_while_the_guest_runs_and_the_next_capture_holds_the_fold()
{
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let mut spec = fixture.boot(sandbox, 1);
    let base = layered_guest(&fixture, &spec, PAGES);
    let mut expected = vec![0u8; (PAGES * 4096) as usize];
    let mut generation = 1;
    let mut last = None;
    for cycle in 0..=super::FOLD_AT as u64 {
        let vm = root_writer(&spec).parent().unwrap().to_path_buf();
        // Pages far apart, so the join merges none of them.
        let page = cycle * 7 % PAGES;
        write_memory_page(&vm.join(super::MEMORY_WRITER), page, cycle as u8 + 1);
        expected[(page * 4096) as usize..((page + 1) * 4096) as usize].fill(cycle as u8 + 1);
        let name = format!("fa-{cycle}");
        let (hold, head, capture) = seal_layered(&fixture, &spec, &name);
        let layers = hold.chain(&head).unwrap().sealed().len();
        if cycle < super::FOLD_AT as u64 {
            assert_eq!(layers, cycle as usize + 1, "cycle {cycle}");
        } else {
            // The capture after a restore of FOLD_AT layers holds the fold in their place.
            assert_eq!(layers, 2, "cycle {cycle}");
        }
        assert_eq!(
            read_memory(&hold, &head, &base, PAGES),
            expected,
            "cycle {cycle}"
        );
        assert_eq!(run_table(&hold, &head).layers as usize, layers);
        fixture
            .assembly
            .unwind(sandbox, ExecutionGeneration(generation))
            .unwrap();
        generation += 1;
        let saved = VmDescription::new(spec.clone()).unwrap();
        spec = fixture
            .assembly
            .lay_out_restore(
                sandbox,
                ExecutionGeneration(generation),
                &capture.dir,
                &saved,
                None,
                crate::flat::PlannedMemory::default(),
            )
            .unwrap()
            .spec;
        fixture.assembly.settle_memory_folds();
        let vm = root_writer(&spec).parent().unwrap().to_path_buf();
        let kept = vm.join(agentrun_chains::names::memory_fold_name(&head));
        // A fold runs only after a restore of FOLD_AT layers or more; it changes no name the
        // VMM was lent.
        assert_eq!(
            fs::symlink_metadata(&kept).is_ok(),
            layers >= super::FOLD_AT,
            "cycle {cycle}"
        );
        if layers >= super::FOLD_AT {
            for sealed in hold.chain(&head).unwrap().sealed() {
                assert!(vm.join(&sealed.name).exists(), "{}", sealed.name);
            }
        }
        last = Some((hold, head));
    }
    // The held chains of earlier checkpoints are untouched by the fold.
    let (hold, head) = last.unwrap();
    assert_eq!(read_memory(&hold, &head, &base, PAGES), expected);
    assert_eq!(
        Hold::open(fixture.assembly.delta_root(), "fa-7")
            .unwrap()
            .chain(&super::memory_head("fa-7"))
            .unwrap()
            .sealed()
            .len(),
        super::FOLD_AT
    );
}

#[test]
fn a_seal_joins_the_writers_pages_over_a_cheap_gap_into_one_run() {
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let base = layered_guest(&fixture, &spec, PAGES);
    let vm = root_writer(&spec).parent().unwrap().to_path_buf();
    // Pages 10 and 13: two pages of holes apart. Page 40: far.
    let mut expected = vec![0u8; (PAGES * 4096) as usize];
    for (page, byte) in [(10u64, 1u8), (13, 2), (40, 3)] {
        write_memory_page(&vm.join(super::MEMORY_WRITER), page, byte);
        expected[(page * 4096) as usize..((page + 1) * 4096) as usize].fill(byte);
    }
    let (hold, head, _) = seal_layered(&fixture, &spec, "join");
    let table = run_table(&hold, &head);
    let runs: Vec<(u64, u64)> = table
        .runs
        .iter()
        .map(|run| (run.first / 4096, run.length / 4096))
        .collect();
    assert_eq!(runs, vec![(10, 4), (40, 1)]);
    assert_eq!(read_memory(&hold, &head, &base, PAGES), expected);
}

/// The pages the guest gave back over the base's data are the sealed layer's zeros: the run
/// table maps zero there, and the base's data around them stays.
#[test]
fn a_seal_marks_the_pages_the_guest_gave_back_owned_zero() {
    use std::io::{Seek, Write};
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let base = layered_guest(&fixture, &spec, PAGES);
    let mut file = fs::OpenOptions::new().write(true).open(&base).unwrap();
    file.seek(std::io::SeekFrom::Start(20 * 4096)).unwrap();
    file.write_all(&[9u8; 4 * 4096]).unwrap();
    drop(file);
    let vm = root_writer(&spec).parent().unwrap().to_path_buf();
    write_memory_page(&vm.join(super::MEMORY_WRITER), 40, 3);
    let mut capture = fixture.capture("given", &spec, CaptureForm::Ends);
    capture.memory = MemoryForm::Layered;
    capture.given_back = std::iter::once(20 * 4096..22 * 4096).collect();
    let held: HeldChains =
        serde_json::from_value(fixture.assembly.seal(sandbox, &capture).unwrap().unwrap()).unwrap();
    let head = held.memory.unwrap();
    let hold = Hold::open(fixture.assembly.delta_root(), "given").unwrap();
    let runs: Vec<(u64, u64, agentrun_cow::RunSource)> = run_table(&hold, &head)
        .runs
        .iter()
        .map(|run| (run.first / 4096, run.length / 4096, run.source))
        .collect();
    assert_eq!(
        runs,
        vec![
            (20, 2, agentrun_cow::RunSource::Zero),
            (40, 1, agentrun_cow::RunSource::Layer(1)),
        ]
    );
    let memory = read_memory(&hold, &head, &base, PAGES);
    let page = |n: usize| &memory[n * 4096..(n + 1) * 4096];
    assert!(page(20).iter().all(|b| *b == 0));
    assert!(page(21).iter().all(|b| *b == 0));
    assert!(page(22).iter().all(|b| *b == 9));
    assert!(page(40).iter().all(|b| *b == 3));
}

#[test]
fn a_seal_that_died_after_its_plan_was_written_plans_and_seals_the_same_again() {
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let base = layered_guest(&fixture, &spec, PAGES);
    let vm = root_writer(&spec).parent().unwrap().to_path_buf();
    let writer = vm.join(super::MEMORY_WRITER);
    let mut expected = vec![0u8; (PAGES * 4096) as usize];
    for (page, byte) in [(10u64, 1u8), (13, 2), (40, 3)] {
        write_memory_page(&writer, page, byte);
        expected[(page * 4096) as usize..((page + 1) * 4096) as usize].fill(byte);
    }
    // The plan written, then the process died before the seal; then the seal again.
    let data = fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    let plan = fixture
        .assembly
        .plan_memory(&vm, &writer, &data, super::runs::JOIN_PAGES, &[])
        .unwrap()
        .unwrap();
    // The gap is a hole of the base: it joins the runs and copies nothing.
    assert_eq!((plan.merged_from, plan.runs), (3, 2));
    assert_eq!(plan.joined_pages(), 0);
    assert!(!is_sealed(&writer).unwrap());
    let (hold, head, _) = seal_layered(&fixture, &spec, "replan");
    let runs: Vec<(u64, u64)> = run_table(&hold, &head)
        .runs
        .iter()
        .map(|run| (run.first / 4096, run.length / 4096))
        .collect();
    assert_eq!(runs, vec![(10, 4), (40, 1)]);
    assert_eq!(read_memory(&hold, &head, &base, PAGES), expected);
}

/// A guest whose memory a device serves: its release takes the device, and a seal that a restart
/// of the node repeats after that finds none to read a base page from.
#[test]
fn a_memory_chain_whose_device_is_gone_is_sealed_as_it_was_written() {
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let vm = root_writer(&spec).parent().unwrap().to_path_buf();
    let alias = agentrun_chains::MEMORY_DEVICE_ALIAS;
    std::os::unix::fs::symlink(fixture.dir.path().join("ublkb7"), vm.join(alias)).unwrap();
    let descriptor = agentrun_cow::DeviceDescriptor {
        size: PAGES * 4096,
        device_number: 7,
        disk_sequence: 1,
        content: [9; 32],
        name: alias.to_owned(),
        metadata_len: 0,
    };
    fs::write(vm.join(super::MEMORY_BASE), descriptor.encode().unwrap()).unwrap();
    agentrun_chains::Writer::create(
        &vm,
        super::MEMORY_WRITER,
        agentrun_cow::delta::ParentKind::DeviceDescriptor,
        super::MEMORY_BASE,
        PAGES * 4096,
        agentrun_chains::WriterOptions::default(),
    )
    .unwrap();
    let writer = vm.join(super::MEMORY_WRITER);
    let data = fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    // Every page of a device counts as data.
    assert_eq!(data.as_slice(), std::slice::from_ref(&(0..PAGES)));
    let plan = fixture.assembly.plan_memory(&vm, &writer, &data, 0, &[]);
    assert!(plan.unwrap().is_none());
}

/// A filled copy of the part 1 to 1 of a chain at `path`: a sealed layer of `pages` pages over
/// `memory.base`, with data at `written`.
fn filled_part(path: &std::path::Path, pages: u64, written: &[u64]) -> crate::flat::FilledPart {
    use std::os::unix::fs::FileExt;
    agentrun_chains::Writer::create(
        path.parent().unwrap(),
        path.file_name().unwrap().to_str().unwrap(),
        agentrun_cow::delta::ParentKind::RawFile,
        super::MEMORY_BASE,
        pages * 4096,
        agentrun_chains::WriterOptions {
            payload_cache: agentrun_cow::delta::PayloadCache::PageCache,
            allocate_ahead: 0,
            ..agentrun_chains::WriterOptions::default()
        },
    )
    .unwrap();
    for page in written {
        write_memory_page(path, *page, 7);
    }
    let chain = agentrun_identity::ChainIdentity::parse(&format!("sha256:{}", "ab".repeat(32)));
    let chain = chain.unwrap();
    let mut header = agentrun_chains::writer::seal(path).unwrap();
    header.remote = Some(agentrun_cow::delta::RemotePart {
        digest: *chain.as_bytes(),
        first: 1,
        last: 1,
    });
    let file = fs::File::options().write(true).open(path).unwrap();
    file.write_all_at(&header.encode().unwrap()[..], 0).unwrap();
    crate::flat::FilledPart {
        path: path.to_path_buf(),
        chain,
        first: 1,
        last: 1,
    }
}

/// Every guest over one filled part is given the table that the first one derived. The part's
/// device, which has the same pages in other places, and a part filled anew have their own.
#[test]
fn the_guests_over_one_part_share_a_derived_table_and_another_form_has_its_own() {
    const PAGES: u64 = 64;
    let mut settings = LocalSettings::new("data", "templates", "memory.img");
    let dir = crate::testing::extent_dir("rt");
    settings.data_dir = dir.path().join("data");
    settings.templates_dir = dir.path().join("templates");
    settings.layered_memory = true;
    let assembly = LocalAssembly::open(settings).unwrap();
    let image = dir.path().join("image");
    let sized = fs::File::create(&image).unwrap();
    sized.set_len(PAGES * 4096).unwrap();
    let path = dir.path().join("filled.m.cow");
    let part = filled_part(&path, PAGES, &[10, 40]);
    let head = part.link_name();
    let vm_of = |name: &str| {
        let vm = dir.path().join(name);
        fs::create_dir(&vm).unwrap();
        agentrun_chains::VmDir::at(&vm)
    };
    let derived_alone = |vm: &agentrun_chains::VmDir| {
        let (table, _, _) = super::runs::of_chain(vm.path(), &head, None).unwrap();
        table.encode().unwrap()
    };

    let mut tables = Vec::new();
    for name in ["a", "b", "c"] {
        let vm = vm_of(name);
        let laid_out = assembly.stand_on_part(&vm, &image, &part).unwrap();
        let table = fs::read(laid_out.runs.unwrap()).unwrap();
        assert_eq!(table, derived_alone(&vm));
        tables.push(table);
    }
    assert_eq!(assembly.run_tables.derived(), 1);

    // The device of the same part, by its descriptor.
    let vm = vm_of("device");
    let bytes = fs::read(&path).unwrap();
    let sealed = agentrun_cow::SealedDelta::decode(&bytes).unwrap();
    let mut header = sealed.header().clone();
    header.part_kind = agentrun_cow::delta::PartKind::RemoteDescriptor;
    agentrun_cow::file::write_descriptor(&vm.file(&head), &header, sealed.map()).unwrap();
    let remote = crate::flat::RemotePart {
        chain: part.chain,
        first: part.first,
        last: part.last,
    };
    let place = super::LayerPlace::of_device(&remote);
    let (runs, size) = assembly.write_run_table(&vm, &head, vec![place]).unwrap();
    let table = fs::read(runs).unwrap();
    assert_eq!((&table, size), (&derived_alone(&vm), PAGES * 4096));
    assert_ne!(table, tables[0]);
    assert_eq!(assembly.run_tables.derived(), 2);

    // A part that is filled again after its removal is another file under the same name.
    fs::remove_file(&path).unwrap();
    let part = filled_part(&path, PAGES, &[10, 11, 50]);
    let vm = vm_of("again");
    let laid_out = assembly.stand_on_part(&vm, &image, &part).unwrap();
    let table = fs::read(laid_out.runs.unwrap()).unwrap();
    assert_eq!(table, derived_alone(&vm));
    assert_ne!(table, tables[0]);
    assert_eq!(assembly.run_tables.derived(), 3);
}

#[test]
fn a_bases_data_is_sought_once_and_again_for_another_base() {
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    layered_guest(&fixture, &spec, PAGES);
    let vm = root_writer(&spec).parent().unwrap().to_path_buf();
    let writer = vm.join(super::MEMORY_WRITER);
    let sought = || {
        fixture
            .assembly
            .base_data
            .sought
            .load(std::sync::atomic::Ordering::Relaxed)
    };
    let first = fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    let again = fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    assert_eq!(first, again);
    assert_eq!(sought(), 1, "the same base is sought once");
    // Each start links the base, and each end unlinks it.
    let of_another = vm.join("of-another-guest");
    fs::hard_link(
        fs::canonicalize(vm.join(super::MEMORY_BASE)).unwrap(),
        &of_another,
    )
    .unwrap();
    fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    fs::remove_file(&of_another).unwrap();
    fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    assert_eq!(sought(), 1, "a link changes nothing of a base's bytes");
    // Another base in its place (a new file) is sought anew.
    let base = vm.join(super::MEMORY_BASE);
    let real = fs::canonicalize(&base).unwrap();
    let copy = vm.join("base-copy");
    fs::copy(&real, &copy).unwrap();
    fs::remove_file(&base).unwrap();
    fs::rename(&copy, &base).unwrap();
    fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    assert_eq!(sought(), 2, "another base is sought");
}

#[test]
fn a_snapshot_crashed_at_its_driver_return_is_settled_without_sealing_the_running_writer() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use agentrun_node_store::NodeState;

    use crate::kp::{Crash, Point, hook};

    let mut node = crate::testing::FakeNode::local();
    let id = crate::testing::sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    hook::arm(|point, _| point == Point::Named("S2"));
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        node.engine().snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
    }));
    hook::disarm();
    assert!(
        outcome
            .expect_err("the snapshot crashes at S2")
            .downcast_ref::<Crash>()
            .is_some()
    );
    node.restart();
    let read = node.engine().get(id).unwrap();
    assert_eq!(read.state(), NodeState::Running);
    // The guest runs on a writer: recovery sealed none under it.
    let generation = read.generation().0;
    let run = node
        .local
        .as_ref()
        .unwrap()
        .run_dir(id, ExecutionGeneration(generation));
    let writers: Vec<_> = fs::read_dir(&run)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("drive-") && name.ends_with(".cow"))
        .collect();
    let newest = writers.iter().max_by_key(|name| name.len()).unwrap();
    assert!(
        !is_sealed(&run.join(newest)).unwrap(),
        "the running writer {newest} was sealed: {writers:?}"
    );
}

/// An assembly whose backend takes memory layers: every guest that has a memory image to stand
/// on captures layers over it.
fn layered_fixture() -> Fixture {
    let fixture = fixture();
    let mut settings = LocalSettings::new(
        fixture.dir.path().join("data"),
        fixture.dir.path().join("templates"),
        "memory.img",
    );
    settings.layered_memory = true;
    let assembly = LocalAssembly::open(settings).unwrap();
    Fixture {
        dir: fixture.dir,
        assembly,
    }
}

/// Writes the checkpoint's memory image: `pages` pages of holes, each page of `written` holding
/// its index plus one.
fn write_image(capture: &Capture, pages: u64, written: &[u64]) -> PathBuf {
    use std::os::unix::fs::FileExt;
    let path = capture.dir.join("memory.img");
    let file = fs::File::create(&path).unwrap();
    file.set_len(pages * 4096).unwrap();
    for page in written {
        file.write_all_at(&[*page as u8 + 1; 4096], page * 4096)
            .unwrap();
    }
    path
}

fn expected_memory(pages: u64, written: &[u64]) -> Vec<u8> {
    let mut memory = vec![0u8; (pages * 4096) as usize];
    for page in written {
        memory[(page * 4096) as usize..((page + 1) * 4096) as usize].fill(*page as u8 + 1);
    }
    memory
}

#[test]
fn a_restore_of_an_image_stands_a_memory_writer_on_the_image_and_takes_layers_after() {
    use std::os::unix::fs::MetadataExt;
    const PAGES: u64 = 16;
    let fixture = layered_fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    // A booted guest has no memory to stand on: its first capture is an image.
    assert_eq!(
        fixture
            .assembly
            .memory_form(sandbox, ExecutionGeneration(1)),
        MemoryForm::Image
    );
    let capture = fixture.capture("img-1", &spec, CaptureForm::Ends);
    let image = write_image(&capture, PAGES, &[1, 5]);
    fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(1))
        .unwrap();

    let saved = VmDescription::new(spec.clone()).unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    let layered = fixture
        .assembly
        .memory_layers(sandbox, ExecutionGeneration(2))
        .expect("the image is the base of a layered memory");
    assert!(layered.layers.is_empty());
    assert!(layered.runs.is_none());
    // The base is a link of the image in the run's directory, which the VMM may read: never a
    // path into the checkpoint.
    assert_eq!(layered.base, run.join(super::MEMORY_BASE));
    let base = fs::symlink_metadata(&layered.base).unwrap();
    assert!(base.is_file(), "the base is a hard link");
    assert_eq!(base.ino(), fs::metadata(&image).unwrap().ino());
    let writer = run.join(super::MEMORY_WRITER);
    assert!(!is_sealed(&writer).unwrap());
    assert_eq!(
        fixture
            .assembly
            .memory_form(sandbox, ExecutionGeneration(2)),
        MemoryForm::Layered
    );

    // The restored guest's capture is a layer over the image.
    write_memory_page(&writer, 3, 4);
    let mut second = fixture.capture("img-2", &laid.spec, CaptureForm::Ends);
    second.memory = MemoryForm::Layered;
    let held: HeldChains =
        serde_json::from_value(fixture.assembly.seal(sandbox, &second).unwrap().unwrap()).unwrap();
    let head = held.memory.unwrap();
    let hold = Hold::open(fixture.assembly.delta_root(), "img-2").unwrap();
    let kept = second.dir.join(super::MEMORY_BASE);
    assert_eq!(
        fs::metadata(&kept).unwrap().ino(),
        fs::metadata(&image).unwrap().ino()
    );
    assert_eq!(
        read_memory(&hold, &head, &kept, PAGES),
        expected_memory(PAGES, &[1, 3, 5])
    );
}

#[test]
fn a_guest_that_runs_on_after_its_captures_takes_each_later_capture_as_a_layer() {
    const PAGES: u64 = 16;
    let fixture = layered_fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));
    let form = || {
        fixture
            .assembly
            .memory_form(sandbox, ExecutionGeneration(1))
    };
    assert_eq!(form(), MemoryForm::Image);

    // The booted guest's first capture is its image; it runs on over that image.
    let first = fixture.capture("run-1", &spec, CaptureForm::Resumes);
    let image = write_image(&first, PAGES, &[0, 7]);
    fixture.assembly.seal(sandbox, &first).unwrap().unwrap();
    assert_eq!(form(), MemoryForm::Layered);
    let writer = run.join(super::MEMORY_WRITER);
    assert!(!is_sealed(&writer).unwrap());

    // Each later capture seals a layer, and a new writer stands on it.
    let mut written = vec![0, 7];
    let mut kept = None;
    for (cycle, page) in [2u64, 9, 7].into_iter().enumerate() {
        write_memory_page(&writer, page, page as u8 + 1);
        written.push(page);
        let name = format!("run-{}", cycle + 2);
        let mut capture = fixture.capture(&name, &spec, CaptureForm::Resumes);
        capture.memory = MemoryForm::Layered;
        let held: HeldChains =
            serde_json::from_value(fixture.assembly.seal(sandbox, &capture).unwrap().unwrap())
                .unwrap();
        let head = held.memory.unwrap();
        let hold = Hold::open(fixture.assembly.delta_root(), &name).unwrap();
        let base = capture.dir.join(super::MEMORY_BASE);
        assert_eq!(
            read_memory(&hold, &head, &base, PAGES),
            expected_memory(PAGES, &written),
            "capture {name}"
        );
        assert_eq!(hold.chain(&head).unwrap().sealed().len(), cycle + 1);
        // The guest runs on: a fresh writer over the layer the capture sealed.
        assert!(!is_sealed(&writer).unwrap(), "capture {name}");
        let chain = DiskChain::from_writer(&run, super::MEMORY_WRITER).unwrap();
        assert_eq!(chain.head().unwrap().name, head);
        assert_eq!(form(), MemoryForm::Layered);
        kept = Some((capture, head));
    }
    // The image is the chain's base however often the guest was captured.
    let (capture, _) = kept.unwrap();
    use std::os::unix::fs::MetadataExt;
    assert_eq!(
        fs::metadata(capture.dir.join(super::MEMORY_BASE))
            .unwrap()
            .ino(),
        fs::metadata(&image).unwrap().ino()
    );
}

#[test]
fn a_held_guest_that_runs_again_is_captured_again_over_the_memory_it_stood_on() {
    const PAGES: u64 = 16;
    let fixture = layered_fixture();
    let sandbox = sandbox();
    let generation = ExecutionGeneration(1);
    let spec = fixture.boot(sandbox, 1);
    let first = fixture.capture("again-1", &spec, CaptureForm::Resumes);
    write_image(&first, PAGES, &[0, 7]);
    fixture.assembly.seal(sandbox, &first).unwrap().unwrap();
    let run = fixture.assembly.run_dir(sandbox, generation);
    let writer = run.join(super::MEMORY_WRITER);

    // A handoff's stop seals the layer in place and stands no other: the guest is stopped.
    let held_capture = |name: &str| {
        let mut capture = fixture.capture(name, &spec, CaptureForm::Held);
        capture.memory = MemoryForm::Layered;
        let held: HeldChains =
            serde_json::from_value(fixture.assembly.seal(sandbox, &capture).unwrap().unwrap())
                .unwrap();
        (capture, held.memory.unwrap())
    };
    let memory_of = |name: &str, capture: &Capture, head: &str| {
        let hold = Hold::open(fixture.assembly.delta_root(), name).unwrap();
        let base = capture.dir.join(super::MEMORY_BASE);
        assert_eq!(hold.chain(head).unwrap().sealed().len(), 1);
        read_memory(&hold, head, &base, PAGES)
    };
    write_memory_page(&writer, 3, 4);
    let (stopped, head) = held_capture("again-2");
    assert!(is_sealed(&writer).unwrap());

    // The move did not commit: the guest runs again with its pages given back, and the layer of
    // its next capture lies over the first image, as the one given back did.
    fixture.assembly.ran_again(sandbox, generation).unwrap();
    assert!(!is_sealed(&writer).unwrap());
    write_memory_page(&writer, 3, 4);
    write_memory_page(&writer, 9, 10);
    let (moved, next) = held_capture("again-3");
    assert_eq!(
        memory_of("again-3", &moved, &next),
        expected_memory(PAGES, &[0, 3, 7, 9])
    );
    // What the first stop sealed is untouched.
    assert_eq!(
        memory_of("again-2", &stopped, &head),
        expected_memory(PAGES, &[0, 3, 7])
    );
}

#[test]
fn a_node_whose_backend_takes_no_layers_restores_an_image_as_the_image() {
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let capture = fixture.capture("whole-1", &spec, CaptureForm::Resumes);
    write_image(&capture, 4, &[1]);
    fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));
    assert!(!run.join(super::MEMORY_WRITER).exists());
    assert_eq!(
        fixture
            .assembly
            .memory_form(sandbox, ExecutionGeneration(1)),
        MemoryForm::Image
    );
    let saved = VmDescription::new(spec).unwrap();
    fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    assert!(
        fixture
            .assembly
            .memory_layers(sandbox, ExecutionGeneration(2))
            .is_none()
    );
    assert_eq!(
        fixture
            .assembly
            .memory_form(sandbox, ExecutionGeneration(2)),
        MemoryForm::Image
    );
}

fn snapshot_request() -> crate::SnapshotRequest {
    crate::SnapshotRequest {
        mutation: crate::testing::mutation(),
        hook_timeout_ms: None,
    }
}

#[test]
fn a_second_snapshot_of_a_booted_guest_is_a_layer_over_its_first_image() {
    let node = crate::testing::FakeNode::layered();
    let id = crate::testing::sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    node.engine().snapshot(id, snapshot_request()).unwrap();
    node.engine().snapshot(id, snapshot_request()).unwrap();
    node.engine().snapshot(id, snapshot_request()).unwrap();
    assert_eq!(
        node.host.memory_forms(),
        vec![MemoryForm::Image, MemoryForm::Layered, MemoryForm::Layered]
    );
}

#[test]
fn a_pause_and_a_snapshot_after_a_resume_are_layers_over_the_memory_it_resumed() {
    use agentrun_node_store::NodeState;

    let node = crate::testing::FakeNode::layered();
    let id = crate::testing::sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    for _ in 0..3 {
        assert_eq!(
            node.engine().pause(id, pause()).unwrap().state(),
            NodeState::Paused
        );
        let resumed = node
            .engine()
            .resume(id, crate::testing::mutation())
            .unwrap();
        assert_eq!(resumed.state(), NodeState::Running);
    }
    node.engine().snapshot(id, snapshot_request()).unwrap();
    assert_eq!(
        node.engine().pause(id, pause()).unwrap().state(),
        NodeState::Paused
    );
    let mut expected = vec![MemoryForm::Image];
    expected.extend([MemoryForm::Layered; 4]);
    assert_eq!(node.host.memory_forms(), expected);
}

#[test]
fn a_fork_of_a_resumed_guest_and_a_fork_of_a_fork_child_are_layers() {
    use agentrun_node_store::NodeState;

    let node = crate::testing::FakeNode::layered();
    let id = crate::testing::sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    node.engine().pause(id, pause()).unwrap();
    node.engine()
        .resume(id, crate::testing::mutation())
        .unwrap();
    let fork = |parent| {
        node.engine()
            .fork(
                parent,
                crate::ForkRequest {
                    mutation: crate::testing::mutation(),
                    count: 2,
                    hook_timeout_ms: None,
                    child: node.boot_request(crate::testing::sandbox()),
                },
            )
            .unwrap()
    };
    let forked = fork(id);
    assert!(forked.failure.is_none(), "{:?}", forked.failure);
    assert_eq!(forked.children.len(), 2);
    let child = forked.children[0].sandbox_id();
    let again = fork(child);
    assert!(again.failure.is_none(), "{:?}", again.failure);
    for sandbox in again.children.iter().chain(&forked.children) {
        assert_eq!(sandbox.state(), NodeState::Running);
    }
    assert_eq!(
        node.host.memory_forms(),
        vec![MemoryForm::Image, MemoryForm::Layered, MemoryForm::Layered]
    );
}

/// A disk that keeps versions stands on the base name that such a disk has in every VM, and a
/// scratch disk beside it on the name of its own drive.
#[test]
fn a_boot_lays_a_disk_that_keeps_versions_over_the_name_every_vm_gives_its_base() {
    let fixture = fixture();
    let template = fixture.assembly.resolve_template(TEMPLATE).unwrap();
    let mut spec = template.spec.clone();
    let first = spec.data_disks.len();
    for keeps_versions in [false, true] {
        let base = fixture
            .dir
            .path()
            .join(format!("scratch-base-{keeps_versions}.img"));
        fs::write(&base, vec![7u8; 1 << 16]).unwrap();
        spec.data_disks.push(agentrun_vmm_ir::DataDisk {
            path: agentrun_vmm_ir::HostPath::from_path(&base).unwrap(),
            size_bytes: 1 << 16,
            read_only: false,
            scratch: true,
            keeps_versions,
            block_size: agentrun_vmm_ir::BlockSize::B4096,
        });
    }
    let spec = fixture
        .assembly
        .lay_out_boot(sandbox(), ExecutionGeneration(1), &template, spec, None)
        .unwrap();
    let description = VmDescription::new(spec.clone()).unwrap();
    let base_of = |position: usize| {
        let writer = spec.data_disks[position].path.as_path().to_path_buf();
        let vm = agentrun_chains::VmDir::at(writer.parent().unwrap());
        let drive = description
            .layout()
            .drives()
            .iter()
            .find(|slot| slot.role == DriveRole::DataDisk { position })
            .unwrap()
            .index;
        agentrun_chains::base_link(&vm, u32::try_from(drive).unwrap())
    };
    let plain = base_of(first);
    let versioned = base_of(first + 1);
    assert_ne!(
        plain.file_name().unwrap(),
        agentrun_chains::names::VERSIONED_BASE,
        "{plain:?}"
    );
    assert_eq!(
        versioned.file_name().unwrap(),
        agentrun_chains::names::VERSIONED_BASE
    );
    assert!(fs::symlink_metadata(&versioned).is_ok());
}

/// A checkpoint that drops the scratch disks keeps none of their data: its hold has no chain of
/// the scratch drive, the checkpoint names the shared base alone, and the restore lays a fresh
/// writer over it. A checkpoint that keeps them holds the drive's chain.
#[test]
fn a_checkpoint_that_drops_its_scratch_disks_restores_each_fresh_over_its_base() {
    let fixture = fixture();
    let sandbox = sandbox();
    let base = fixture.dir.path().join("scratch-base.img");
    fs::write(&base, vec![7u8; 1 << 16]).unwrap();
    let template = fixture.assembly.resolve_template(TEMPLATE).unwrap();
    let mut spec = template.spec.clone();
    spec.data_disks.push(agentrun_vmm_ir::DataDisk {
        path: agentrun_vmm_ir::HostPath::from_path(&base).unwrap(),
        size_bytes: 1 << 16,
        read_only: false,
        scratch: true,
        keeps_versions: false,
        block_size: agentrun_vmm_ir::BlockSize::B4096,
    });
    let position = spec.data_disks.len() - 1;
    let spec = fixture
        .assembly
        .lay_out_boot(sandbox, ExecutionGeneration(1), &template, spec, None)
        .unwrap();
    let description = VmDescription::new(spec.clone()).unwrap();
    let drive = description
        .layout()
        .drives()
        .iter()
        .find(|slot| slot.role == DriveRole::DataDisk { position })
        .unwrap()
        .index;
    let drive = u32::try_from(drive).unwrap();
    // The guest wrote its scratch disk.
    let written = spec.data_disks[position].path.as_path().to_path_buf();
    write_memory_page(&written, 0, 9);

    let mut capture = fixture.capture("dropped", &spec, CaptureForm::Ends);
    capture.drops_scratch = true;
    let held: HeldChains =
        serde_json::from_value(fixture.assembly.seal(sandbox, &capture).unwrap().unwrap()).unwrap();
    assert!(
        held.drives.iter().all(|held| held.drive != drive),
        "{held:?}"
    );
    assert!(
        held.drives
            .iter()
            .any(|held| held.drive == root_drive(&spec))
    );
    assert!(capture.dir.join(image_name(drive)).exists());
    fixture.assembly.release(sandbox, backend(1)).unwrap();

    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &capture.dir,
            &description,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    let writer = laid.spec.data_disks[position].path.as_path().to_path_buf();
    assert!(writer.starts_with(&run), "{}", writer.display());
    let name = writer.file_name().unwrap().to_string_lossy().into_owned();
    let chain = DiskChain::from_writer(&run, &name).unwrap();
    assert!(chain.sealed().is_empty(), "a fresh writer over the base");
    let reader =
        agentrun_chains::ChainReader::open(&chain, &capture.dir.join(image_name(drive))).unwrap();
    let mut page = vec![0u8; 4096];
    reader.read(0, &mut page).unwrap();
    assert!(
        page.iter().all(|byte| *byte == 7),
        "the base, not what the guest wrote"
    );
}

/// What a checkpoint keeps of a scratch disk is read from its hold, never from its directory:
/// one that keeps the disk links the drive's sealed delta under the hold's name, one that drops
/// it links no delta of that drive, and both name the drive's base in the checkpoint directory.
#[test]
fn a_hold_links_a_scratch_drives_delta_only_where_its_checkpoint_keeps_the_disk() {
    let fixture = fixture();
    let base = fixture.dir.path().join("scratch-base.img");
    fs::write(&base, vec![7u8; 1 << 16]).unwrap();
    let template = fixture.assembly.resolve_template(TEMPLATE).unwrap();
    let holds = fixture.dir.path().join("data").join("deltas").join("holds");
    for (name, drops) in [("kept", false), ("dropped", true)] {
        let sandbox = sandbox();
        let mut spec = template.spec.clone();
        spec.data_disks.push(agentrun_vmm_ir::DataDisk {
            path: agentrun_vmm_ir::HostPath::from_path(&base).unwrap(),
            size_bytes: 1 << 16,
            read_only: false,
            scratch: true,
            keeps_versions: false,
            block_size: agentrun_vmm_ir::BlockSize::B4096,
        });
        let position = spec.data_disks.len() - 1;
        let spec = fixture
            .assembly
            .lay_out_boot(sandbox, ExecutionGeneration(1), &template, spec, None)
            .unwrap();
        let description = VmDescription::new(spec.clone()).unwrap();
        let drive = description
            .layout()
            .drives()
            .iter()
            .find(|slot| slot.role == DriveRole::DataDisk { position })
            .unwrap()
            .index;
        let drive = u32::try_from(drive).unwrap();
        write_memory_page(spec.data_disks[position].path.as_path(), 0, 9);

        let mut capture = fixture.capture(name, &spec, CaptureForm::Ends);
        capture.drops_scratch = drops;
        let held: HeldChains =
            serde_json::from_value(fixture.assembly.seal(sandbox, &capture).unwrap().unwrap())
                .unwrap();
        assert_eq!(held.hold, name);
        let hold = holds.join(name);
        let of_scratch = format!(".d{drive}.");
        let linked: Vec<String> = fs::read_dir(&hold)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|file| file.contains(&of_scratch) && file.ends_with(".cow"))
            .collect();
        if drops {
            assert!(linked.is_empty(), "{linked:?}");
        } else {
            assert_eq!(linked, vec![sealed_name(name, drive, None)]);
        }
        assert!(
            hold.join(sealed_name(name, root_drive(&spec), None))
                .exists()
        );
        assert!(capture.dir.join(image_name(drive)).exists());
    }
}

/// A start that took its VMM process first lays its run out in that process's chain directory,
/// `vms/<backend id>`, named `vms/<sandbox>.g<generation>` by a link; the release after the VMM's
/// exit removes both names, and an unwound start's layout goes with its link.
#[test]
fn a_start_that_took_its_process_lays_out_into_the_process_directory() {
    let fixture = fixture();
    let sandbox = sandbox();
    let template = fixture.assembly.resolve_template(TEMPLATE).unwrap();
    let vms = fixture.dir.path().join("data").join("deltas").join("vms");
    let process = backend(7);
    let own = vms.join(process.to_string());
    // The spawn made the process's directory.
    fs::create_dir_all(&own).unwrap();
    let spec = fixture
        .assembly
        .lay_out_boot(
            sandbox,
            ExecutionGeneration(1),
            &template,
            template.spec.clone(),
            Some(process),
        )
        .unwrap();
    let writer = root_writer(&spec);
    assert_eq!(writer.parent().unwrap(), own, "{}", writer.display());
    assert!(writer.exists());
    let link = fixture.assembly.run_dir(sandbox, ExecutionGeneration(1));
    assert_eq!(
        fs::read_link(&link).unwrap(),
        Path::new(&process.to_string())
    );
    // The launch names nothing more; the release removes the directory and its link.
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(1), process);
    assert!(fs::symlink_metadata(&own).unwrap().is_dir());
    fixture.assembly.release(sandbox, process).unwrap();
    assert!(fs::symlink_metadata(&own).is_err());
    assert!(fs::symlink_metadata(&link).is_err());

    // A start unwound before its VM removes its layout and its link.
    let other = backend(8);
    fs::create_dir_all(vms.join(other.to_string())).unwrap();
    fixture
        .assembly
        .lay_out_boot(
            sandbox,
            ExecutionGeneration(2),
            &template,
            template.spec.clone(),
            Some(other),
        )
        .unwrap();
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(2))
        .unwrap();
    assert!(fs::symlink_metadata(vms.join(other.to_string())).is_err());
    assert!(
        fs::symlink_metadata(fixture.assembly.run_dir(sandbox, ExecutionGeneration(2))).is_err()
    );
}

/// A startup build's recorder maps each image it records through `image-<i>.device` in its
/// run's directory, an alias of a recording device of one root backing of the images alone; a
/// backing that does not open leaves every image on its file.
#[test]
fn a_recorder_maps_its_recorded_images_through_aliases_of_their_devices() {
    use std::sync::Arc;

    let Fixture { dir, assembly } = fixture();
    let devices = dir.path().join("devices");
    fs::create_dir_all(&devices).unwrap();
    let backings = Arc::new(crate::testing::FakeBackings {
        dir: devices.clone(),
        ..crate::testing::FakeBackings::default()
    });
    let fixture = Fixture {
        assembly: assembly
            .with_backings(Arc::clone(&backings) as Arc<dyn crate::subsystems::ServedBackings>),
        dir,
    };
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(1), backend(1));
    let capture = fixture.capture("cp-recorded", &spec, CaptureForm::Ends);
    fixture.assembly.seal(sandbox, &capture).unwrap();
    fixture.assembly.release(sandbox, backend(1)).unwrap();
    let saved = VmDescription::new(spec.clone()).unwrap();
    let files: Vec<PathBuf> = spec
        .overlay
        .as_ref()
        .unwrap()
        .images
        .iter()
        .map(|image| image.path.as_path().to_path_buf())
        .collect();

    // The recorder restores over a closure of its own, and records the second image.
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    };
    let decoded = fixture
        .dir
        .path()
        .join("data")
        .join("decoded")
        .join("sha256-1.img");
    let manifest = crate::testing::image_chain(b"lower-1");
    fixture.assembly.record_over(sandbox, Some(closure.clone()));
    fixture.assembly.record_images(
        sandbox,
        Some(vec![crate::subsystems::RecordingImage {
            index: 1,
            manifest: manifest.clone(),
            decoded: decoded.clone(),
        }]),
    );
    let generation = ExecutionGeneration(2);
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            generation,
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, generation);
    let overlay = laid.spec.overlay.as_ref().unwrap();
    // The recorded image maps through an alias of its device; the other keeps its file.
    let alias = run.join("image-1.device");
    assert_eq!(overlay.opened(1).unwrap().as_path(), alias);
    assert_eq!(
        fs::read_link(&alias).unwrap(),
        devices.join("ublkb1-lower0")
    );
    assert_eq!(overlay.opened(0).unwrap().as_path(), files[0]);
    // One root backing of the images alone, each a recording device over its decoded file.
    let root = backings.roots.lock()[0].clone();
    assert!(root.manifest.is_empty());
    assert_eq!(root.lowers.len(), 1);
    assert!(root.lowers[0].recording);
    assert_eq!(root.lowers[0].decoded.as_deref(), Some(decoded.as_path()));
    assert_eq!(root.lowers[0].manifest, manifest);
    // The settle reads each image's record at its place among the overlay's.
    let record = agentrun_node_channel::records::backing::DiskReadRecord {
        version: agentrun_node_channel::records::RecordVersion::CURRENT,
        reads: 2,
        full: false,
        block_bytes: 4096,
        runs: vec![[0, 2]],
    };
    *backings.lower_reads.lock() = vec![Some(record.clone())];
    assert_eq!(
        fixture.assembly.image_reads(sandbox, generation).unwrap(),
        vec![(1, Some(record))]
    );
    // The run's end closes the images' backing as its root backing.
    fixture.assembly.unwind(sandbox, generation).unwrap();
    assert_eq!(
        backings.closed.lock().clone(),
        vec![(crate::subsystems::BackingKind::Rootfs, 2, Some(1))]
    );

    // A backing that does not open leaves every image on its file: the restore goes on.
    backings
        .refuse
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(3),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let overlay = laid.spec.overlay.as_ref().unwrap();
    assert_eq!(overlay.images[1].path.as_path(), files[1]);
    assert!(
        fixture
            .assembly
            .image_reads(sandbox, ExecutionGeneration(3))
            .unwrap()
            .is_empty()
    );
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(3))
        .unwrap();

    // Once the recording forgets its images, a restore maps none of them from a device.
    backings
        .refuse
        .store(false, std::sync::atomic::Ordering::SeqCst);
    fixture.assembly.record_images(sandbox, None);
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(4),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    assert_eq!(
        laid.spec.overlay.as_ref().unwrap().images[1].path.as_path(),
        files[1]
    );
    assert_eq!(backings.roots.lock().len(), 1);
    fixture.assembly.record_over(sandbox, None);
}

/// A restore of a checkpoint whose closure names its template's images maps each image the node
/// does not hold decoded through `image-<i>.device` in its run's directory, an alias of the
/// remote process's shared device of it, from one root backing of the images alone where the run
/// stands on no served disk; an image held decoded keeps its file. A pmem checkpoint on a node
/// whose VMM maps no served device as pmem waits for the decode instead.
#[test]
fn a_restore_maps_each_image_it_has_not_decoded_from_the_device_that_serves_it() {
    use std::sync::Arc;

    let Fixture { dir, assembly } = fixture();
    let devices = dir.path().join("devices");
    fs::create_dir_all(&devices).unwrap();
    let backings = Arc::new(crate::testing::FakeBackings {
        dir: devices.clone(),
        ..crate::testing::FakeBackings::default()
    });
    let fixture = Fixture {
        assembly: assembly
            .with_backings(Arc::clone(&backings) as Arc<dyn crate::subsystems::ServedBackings>),
        dir,
    };
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(1), backend(1));
    let capture = fixture.capture("cp-served-images", &spec, CaptureForm::Ends);
    fixture.assembly.seal(sandbox, &capture).unwrap();
    fixture.assembly.release(sandbox, backend(1)).unwrap();

    // The checkpoint's VM names its images where the decoded store holds them; the node holds
    // the first decoded, not the second.
    let data = fixture.dir.path().join("data");
    let chains = [
        crate::testing::image_chain(b"lower-0"),
        crate::testing::image_chain(b"lower-1"),
    ];
    let decoded: Vec<PathBuf> = chains
        .iter()
        .map(|manifest| {
            let document =
                agentrun_artifact_format::DiskChainDocument::decode(manifest.as_bytes()).unwrap();
            crate::subsystems::chain_documents::decoded_image(
                &data,
                document.assembly_digest().as_bytes(),
            )
        })
        .collect();
    fs::create_dir_all(decoded[0].parent().unwrap()).unwrap();
    fs::write(&decoded[0], b"decoded").unwrap();
    let mut over = spec.clone();
    for (image, path) in over
        .overlay
        .as_mut()
        .unwrap()
        .images
        .iter_mut()
        .zip(&decoded)
    {
        image.path = agentrun_vmm_ir::HostPath::from_path(path).unwrap();
    }
    let saved = VmDescription::new(over.clone()).unwrap();
    let reads = agentrun_node_channel::records::backing::ImageReadsRef {
        digest: format!("sha256:{}", "ef".repeat(32)),
        size: 140,
    };
    let images: Vec<crate::subsystems::ServedImage> = chains
        .iter()
        .map(|manifest| crate::subsystems::ServedImage {
            manifest: manifest.clone(),
            grants: Vec::new(),
        })
        .collect();
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images,
        image_reads: Some(reads.clone()),
    };
    fs::write(
        capture.dir.join(crate::subsystems::SERVED_CLOSURE),
        serde_json::to_vec(&closure).unwrap(),
    )
    .unwrap();

    let generation = ExecutionGeneration(2);
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            generation,
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let run = fixture.assembly.run_dir(sandbox, generation);
    let overlay = laid.spec.overlay.as_ref().unwrap();
    // The image not decoded here maps through an alias of its served device; the other keeps
    // its decoded file.
    let alias = run.join("image-1.device");
    assert_eq!(overlay.opened(1).unwrap().as_path(), alias);
    assert_eq!(
        fs::read_link(&alias).unwrap(),
        devices.join("ublkb1-lower0")
    );
    assert_eq!(overlay.opened(0).unwrap().as_path(), decoded[0]);
    // It keeps its name in the decoded store.
    assert_eq!(overlay.images[1].path.as_path(), decoded[1]);
    // One root backing of the images alone, a shared image's device that plays back the
    // checkpoint's record.
    let root = backings.roots.lock()[0].clone();
    assert!(root.manifest.is_empty());
    assert_eq!(root.lowers.len(), 1);
    assert_eq!(root.lowers[0].manifest, chains[1]);
    assert!(!root.lowers[0].recording);
    assert!(root.lowers[0].decoded.is_none());
    assert_eq!(root.image_reads, Some(reads));
    // The run's served record names the images; its end closes their backing as its root
    // backing.
    assert_eq!(
        crate::subsystems::ServedClosure::read(&run)
            .unwrap()
            .unwrap()
            .images
            .len(),
        2
    );
    fixture.assembly.unwind(sandbox, generation).unwrap();
    assert_eq!(
        backings.closed.lock().clone(),
        vec![(crate::subsystems::BackingKind::Rootfs, 2, Some(1))]
    );

    // A pmem checkpoint needs the image decoded where the VMM maps no served device as pmem:
    // the restore is refused, and opens nothing.
    over.overlay.as_mut().unwrap().transport = agentrun_vmm_ir::OverlayTransport::Pmem;
    let pmem = VmDescription::new(over).unwrap();
    let refused = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(3),
            &capture.dir,
            &pmem,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap_err();
    assert!(refused.to_string().contains("pmem"), "{refused}");
    assert_eq!(backings.roots.lock().len(), 1);

    // Once the node holds every image decoded, the restore maps the files: no backing opens.
    fs::write(&decoded[1], b"decoded").unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(4),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    let overlay = laid.spec.overlay.as_ref().unwrap();
    assert_eq!(overlay.opened(1).unwrap().as_path(), decoded[1]);
    assert_eq!(backings.roots.lock().len(), 1);
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(4))
        .unwrap();

    // A run that opened its image through a device is captured, and its directory goes with it.
    // The next run finds the image by its name in the store: from a device of its own while the
    // node has not decoded it, and from the file once it has.
    let restore = |generation: u64, dir: &Path, saved: &VmDescription| {
        let planned = crate::flat::PlannedMemory::default();
        let laid = fixture.assembly.lay_out_restore(
            sandbox,
            ExecutionGeneration(generation),
            dir,
            saved,
            None,
            planned,
        );
        laid.unwrap().spec
    };
    let device_of = |generation: u64| {
        let run = fixture
            .assembly
            .run_dir(sandbox, ExecutionGeneration(generation));
        run.join("image-1.device")
    };
    let opened = |spec: &VmSpec| {
        let overlay = spec.overlay.as_ref().unwrap();
        overlay.opened(1).unwrap().as_path().to_path_buf()
    };
    fs::remove_file(&decoded[1]).unwrap();
    let served = restore(5, &capture.dir, &saved);
    assert_eq!(opened(&served), device_of(5));
    fixture
        .assembly
        .launched(sandbox, ExecutionGeneration(5), backend(5));
    let next = fixture.capture("cp-of-a-served-run", &served, CaptureForm::Ends);
    fixture.assembly.seal(sandbox, &next).unwrap();
    fixture.assembly.release(sandbox, backend(5)).unwrap();
    assert!(fs::symlink_metadata(device_of(5)).is_err());
    let next_saved = next.description.clone().for_next_run();
    assert_eq!(opened(&restore(6, &next.dir, &next_saved)), device_of(6));
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(6))
        .unwrap();
    fs::write(&decoded[1], b"decoded").unwrap();
    assert_eq!(opened(&restore(7, &next.dir, &next_saved)), decoded[1]);
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(7))
        .unwrap();
}

const DECODED: &str = "t0a1b2c3/decoded:1";

/// An assembly over the data directories `data` and `data-2`, whose room the returned meter
/// judges: [`TEMPLATE`] boots over holes in `data`, [`DECODED`] over a base decoded in
/// `data-2`.
fn sharded() -> (Fixture, std::sync::Arc<crate::testing::FakeDisk>) {
    let dir = crate::testing::extent_dir("ls");
    let first = dir.path().join("data");
    let second = dir.path().join("data-2");
    let mut settings = LocalSettings::new(&first, dir.path().join("templates"), "memory.img");
    settings.data_dirs = vec![first, second.clone()];
    let assembly = LocalAssembly::open(settings).unwrap();
    let spec = linux_spec(&dir.path().display().to_string()).unwrap();
    let base = second.join("decoded").join("base.img");
    fs::create_dir_all(base.parent().unwrap()).unwrap();
    fs::File::create(&base)
        .unwrap()
        .set_len(1_024 << 20)
        .unwrap();
    for (reference, disk_base) in [(TEMPLATE, None), (DECODED, Some(base))] {
        assembly
            .install_template(TemplateRecord {
                reference: reference.to_owned(),
                identity: Some(serde_json::json!({ "root": "sha256:test" })),
                spec: spec.clone(),
                disk_mib: 1_024,
                disk_base,
                kernel: None,
                boot_args: "console=off".to_owned(),
                before_checkpoint: false,
                after_restore: true,
                agent_wire: 1,
                network_adapter_profile_version: 1,
                chains: None,
            })
            .unwrap();
    }
    let disk = std::sync::Arc::new(crate::testing::FakeDisk::default());
    assembly.judge_room_by(crate::flat::DiskRoom::new(
        std::sync::Arc::clone(&disk) as std::sync::Arc<dyn crate::flat::DiskMeter>,
        950_000,
    ));
    (Fixture { dir, assembly }, disk)
}

impl Fixture {
    fn boot_of(
        &self,
        reference: &str,
        sandbox: SandboxId,
        generation: u64,
        process: Option<BackendId>,
    ) -> Result<VmSpec, agentrun_error::BoxError> {
        let template = self.assembly.resolve_template(reference).unwrap();
        self.assembly.lay_out_boot(
            sandbox,
            ExecutionGeneration(generation),
            &template,
            template.spec.clone(),
            process,
        )
    }

    fn data(&self, shard: &str) -> PathBuf {
        self.dir.path().join(shard)
    }

    /// The names under `vms/` of the shard `shard`.
    fn vms_of(&self, shard: &str) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.data(shard).join("deltas").join("vms"))
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn engine_error(error: &agentrun_error::BoxError) -> &crate::EngineError {
    error
        .inner()
        .as_any()
        .downcast_ref::<crate::EngineError>()
        .unwrap()
}

#[test]
fn on_two_data_directories_a_run_goes_to_the_shard_of_what_it_stands_on() {
    let (fixture, _disk) = sharded();
    let assembly = &fixture.assembly;
    // A boot over a base of holes ties nothing: it runs in the shard its key ranks first, and
    // its holes are made there.
    let holes = sandbox();
    fixture.boot_of(TEMPLATE, holes, 1, None).unwrap();
    let placed = assembly
        .run_data_dir(holes, ExecutionGeneration(1))
        .unwrap();
    let shard = placed.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(fixture.vms_of(&shard), vec![format!("{holes}.g1")]);
    assert!(
        fs::read_dir(placed.join("decoded"))
            .unwrap()
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().starts_with("holes-")),
        "the holes are made in the run's shard"
    );

    // Whatever its key, a boot over a base decoded in `data-2` runs there.
    let mut decoded = Vec::new();
    for n in 1..=4 {
        let id = sandbox();
        fixture.boot_of(DECODED, id, 1, Some(backend(n))).unwrap();
        assert_eq!(
            assembly.run_data_dir(id, ExecutionGeneration(1)),
            Some(fixture.data("data-2"))
        );
        decoded.push((id, n));
    }
    let (id, n) = decoded[0];
    let run = assembly.run_dir(id, ExecutionGeneration(1));
    assert!(run.starts_with(fixture.data("data-2")));
    assembly.launched(id, ExecutionGeneration(1), backend(n));

    // Its capture's hold lands in `data-2`, and its restore runs there.
    let laid_spec = fixture.boot_of(DECODED, id, 2, None).unwrap();
    let checkpoint = fixture.data("data-2").join("snapshots").join("cp-2");
    fs::create_dir_all(&checkpoint).unwrap();
    fs::write(checkpoint.join("memory.img"), b"memory").unwrap();
    let description = VmDescription::new(laid_spec.clone()).unwrap();
    let capture = Capture {
        form: CaptureForm::Ends,
        dir: checkpoint.clone(),
        files: Vec::new(),
        memory: MemoryForm::Image,
        memory_bytes: description.memory_bytes(),
        disks: Vec::new(),
        description: description.clone(),
        given_back: Vec::new(),
        drops_scratch: false,
    };
    let held: HeldChains =
        serde_json::from_value(assembly.seal(id, &capture).unwrap().unwrap()).unwrap();
    assert!(
        fixture
            .data("data-2")
            .join("deltas/holds")
            .join(&held.hold)
            .is_dir()
    );
    assert!(
        !fixture
            .data("data")
            .join("deltas/holds")
            .join(&held.hold)
            .exists()
    );
    assembly
        .lay_out_restore(
            id,
            ExecutionGeneration(3),
            &checkpoint,
            &description,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    assert_eq!(
        assembly.run_data_dir(id, ExecutionGeneration(3)),
        Some(fixture.data("data-2"))
    );

    // Release, unwind and the checkpoint's release find each shard.
    assembly.release(id, backend(n)).unwrap();
    assert!(
        !fixture
            .data("data-2")
            .join("deltas/vms")
            .join(backend(n).to_string())
            .exists()
    );
    assembly.unwind(id, ExecutionGeneration(3)).unwrap();
    assert!(assembly.run_data_dir(id, ExecutionGeneration(3)).is_none());
    assembly.release_checkpoint(&checkpoint).unwrap();
    assert!(
        !fixture
            .data("data-2")
            .join("deltas/holds")
            .join(&held.hold)
            .exists()
    );
}

#[test]
fn a_launch_tied_to_nothing_goes_to_the_shard_its_key_ranks_first_with_room() {
    let (fixture, disk) = sharded();
    let assembly = &fixture.assembly;
    let id = sandbox();
    let shard_of = |root: &agentrun_chains::DeltaRoot| {
        assembly.shards().data_dir_of(root).unwrap().to_path_buf()
    };
    let key = backend(1).to_string();
    let ranked: Vec<PathBuf> = assembly
        .shards()
        .ranked(key.as_bytes())
        .into_iter()
        .map(|(dir, _)| dir.to_path_buf())
        .collect();
    // One whose filesystem cannot be measured is passed over: it may be a disk that fails.
    disk.set_at(&ranked[1], 100_000);
    let placed = assembly
        .place("a boot", &[], id, ExecutionGeneration(1), Some(backend(1)))
        .unwrap();
    assert_eq!(shard_of(placed), ranked[1]);
    disk.set_at(&ranked[0], 100_000);

    let mut seen = std::collections::BTreeSet::new();
    for n in 1..=16 {
        let key = backend(n).to_string();
        let first = shard_of(assembly.shards().ranked(key.as_bytes())[0].1);
        let placed = assembly
            .place("a boot", &[], id, ExecutionGeneration(1), Some(backend(n)))
            .unwrap();
        assert_eq!(shard_of(placed), first);
        seen.insert(first);
    }
    assert_eq!(seen.len(), 2, "16 keys spread over both shards");

    // A full first-ranked shard is passed over; with every shard full, the first ranked.
    disk.set_at(&ranked[0], 970_000);
    let placed = assembly
        .place("a boot", &[], id, ExecutionGeneration(1), Some(backend(1)))
        .unwrap();
    assert_eq!(shard_of(placed), ranked[1]);
    disk.set_at(&ranked[1], 970_000);
    let placed = assembly
        .place("a boot", &[], id, ExecutionGeneration(1), Some(backend(1)))
        .unwrap();
    assert_eq!(shard_of(placed), ranked[0]);

    // With no process, the run's name is the key.
    disk.set_at(&ranked[0], 100_000);
    disk.set_at(&ranked[1], 100_000);
    let name = format!("{id}.g7");
    let first = shard_of(assembly.shards().ranked(name.as_bytes())[0].1);
    let placed = assembly
        .place("a boot", &[], id, ExecutionGeneration(7), None)
        .unwrap();
    assert_eq!(shard_of(placed), first);
}

#[test]
fn a_launch_tied_to_a_shard_with_no_room_is_refused_root_full_and_lays_out_nothing() {
    use agentrun_error::ErrorExt as _;

    let (fixture, disk) = sharded();
    disk.set_at(&fixture.data("data-2"), 970_000);
    let id = sandbox();
    let error = fixture
        .boot_of(DECODED, id, 1, Some(backend(1)))
        .unwrap_err();
    let refusal = engine_error(&error);
    assert!(
        matches!(refusal, crate::EngineError::RootFull { .. }),
        "{refusal:?}"
    );
    assert!(refusal.to_string().contains("97.0 %"), "{refusal}");
    assert!(error.is_retryable());
    assert!(
        fixture
            .vms_of("data-2")
            .iter()
            .all(|name| !name.starts_with(&id.to_string()))
    );

    disk.set_at(&fixture.data("data-2"), 900_000);
    fixture.boot_of(DECODED, id, 1, Some(backend(1))).unwrap();

    // A node of one data directory is never refused for its ties.
    let single = fixture_with_room(990_000);
    single.boot(sandbox(), 1);
}

/// [`fixture`] whose one data directory reads `used` millionths full.
fn fixture_with_room(used: u64) -> Fixture {
    let fixture = fixture();
    let disk = std::sync::Arc::new(crate::testing::FakeDisk::default());
    disk.set_at(fixture.dir.path(), used);
    fixture.assembly.judge_room_by(crate::flat::DiskRoom::new(
        disk as std::sync::Arc<dyn crate::flat::DiskMeter>,
        950_000,
    ));
    fixture
}

#[test]
fn a_launch_tied_to_two_shards_is_refused_split_roots() {
    let (fixture, _disk) = sharded();
    let first = fixture.data("data").join("snapshots").join("cp");
    let second = fixture.data("data-2").join("decoded").join("base.img");
    let error = fixture
        .assembly
        .place(
            "a restore",
            &[
                agentrun_chains::Tie::File(&first),
                agentrun_chains::Tie::File(&second),
            ],
            sandbox(),
            ExecutionGeneration(1),
            None,
        )
        .unwrap_err();
    let refusal = engine_error(&error);
    assert!(matches!(refusal, crate::EngineError::SplitRoots { .. }));
    assert!(refusal.to_string().starts_with("split_roots:"), "{refusal}");
}

/// A node over the data directories `data` and `data-2`, with [`DECODED`] decoded in `data-2`.
fn sharded_node() -> crate::testing::FakeNode {
    let node = crate::testing::FakeNode::local_with(|settings| {
        settings.data_dirs = vec![settings.data_dir.clone(), settings.data_dir.join("data-2")];
    });
    let local = node.local.as_ref().unwrap();
    let base = node.settings.data_dir.join("data-2/decoded/base.img");
    fs::create_dir_all(base.parent().unwrap()).unwrap();
    fs::File::create(&base)
        .unwrap()
        .set_len(1_024 << 20)
        .unwrap();
    let mut record = (*local.template(crate::testing::TEMPLATE).unwrap()).clone();
    record.reference = DECODED.to_owned();
    record.disk_base = Some(base);
    local.install_template(record).unwrap();
    node
}

fn decoded_request(node: &crate::testing::FakeNode, id: SandboxId) -> crate::CreateRequest {
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Template {
        reference: DECODED.to_owned(),
    };
    request
}

#[test]
fn on_two_data_directories_each_run_and_its_checkpoints_stay_in_the_shard_it_stands_on() {
    let node = sharded_node();
    let second = node.settings.data_dir.join("data-2");
    let id = crate::testing::sandbox();
    node.engine().create(decoded_request(&node, id)).unwrap();
    let paused = node.engine().pause(id, pause()).unwrap();
    let checkpoint = PathBuf::from(&paused.entry().record.snapshot.as_ref().unwrap().directory);
    assert!(
        checkpoint.starts_with(second.join("snapshots")),
        "{}",
        checkpoint.display()
    );
    let hold = checkpoint
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(second.join("deltas/holds").join(&hold).is_dir());

    node.engine()
        .resume(id, crate::testing::mutation())
        .unwrap();
    let resumed = node.engine().get(id).unwrap();
    let generation = resumed.entry().record.execution_generation;
    assert_eq!(
        node.local.as_ref().unwrap().run_data_dir(id, generation),
        Some(second)
    );
    // A boot over holes ties nothing: it runs in either shard.
    let other = node.create();
    let generation = node
        .engine()
        .get(other)
        .unwrap()
        .entry()
        .record
        .execution_generation;
    assert!(
        node.local
            .as_ref()
            .unwrap()
            .run_data_dir(other, generation)
            .is_some()
    );
}

#[test]
fn on_two_data_directories_a_full_tied_shard_refuses_root_full_with_nothing_laid_out() {
    let node = sharded_node();
    let second = node.settings.data_dir.join("data-2");
    // The first one has room: a directory that cannot be measured has none.
    node.disk.set_at(&node.settings.data_dir, 100_000);
    node.engine().observe_disk_pressure();
    let running = crate::testing::sandbox();
    node.engine()
        .create(decoded_request(&node, running))
        .unwrap();
    node.disk.set_at(&second, 970_000);
    node.engine().observe_disk_pressure();

    let refused = crate::testing::sandbox();
    let error = node
        .engine()
        .create(decoded_request(&node, refused))
        .unwrap_err();
    assert!(
        matches!(error, crate::EngineError::RootFull { .. }),
        "{error:?}"
    );
    assert!(
        fs::read_dir(second.join("deltas/vms"))
            .unwrap()
            .flatten()
            .all(|entry| !entry
                .file_name()
                .to_string_lossy()
                .starts_with(&refused.to_string()))
    );
    // A capture of the run in the full shard is refused too; one in the first is not.
    let error = node.engine().pause(running, pause()).unwrap_err();
    assert!(
        matches!(error, crate::EngineError::RootFull { .. }),
        "{error:?}"
    );
    let other = node.create();
    node.engine().pause(other, pause()).unwrap();
}

#[test]
fn a_guest_with_a_live_filesystem_restores_its_image_by_a_copy_with_no_layer() {
    const PAGES: u64 = 16;
    let fixture = layered_fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let capture = fixture.capture("img-1", &spec, CaptureForm::Ends);
    write_image(&capture, PAGES, &[1, 5]);
    fixture.assembly.seal(sandbox, &capture).unwrap().unwrap();
    fixture
        .assembly
        .unwind(sandbox, ExecutionGeneration(1))
        .unwrap();

    // The guest mounts a host directory: its memory is shared, as a vhost-user device maps it.
    let mut shared = spec.clone();
    shared.filesystems = vec![agentrun_vmm_ir::FsAttachment {
        tag: "data".into(),
        socket: agentrun_vmm_ir::HostPath::new("/run/agentrun/exporter/fs.sock").unwrap(),
        num_queues: 1,
        queue_size: 1024,
    }];
    let saved = VmDescription::new(shared).unwrap();
    let laid = fixture
        .assembly
        .lay_out_restore(
            sandbox,
            ExecutionGeneration(2),
            &capture.dir,
            &saved,
            None,
            crate::flat::PlannedMemory::default(),
        )
        .unwrap();
    assert_eq!(laid.mode, agentrun_vmm_ir::RestoreMode::Copy);
    assert!(
        fixture
            .assembly
            .memory_layers(sandbox, ExecutionGeneration(2))
            .is_none(),
        "no memory writer stands on the image"
    );
    let run = fixture.assembly.run_dir(sandbox, ExecutionGeneration(2));
    assert!(fs::symlink_metadata(run.join(super::MEMORY_WRITER)).is_err());
    assert_eq!(
        fixture
            .assembly
            .memory_form(sandbox, ExecutionGeneration(2)),
        MemoryForm::Image,
        "its next capture is a whole image"
    );
}

#[test]
fn concurrent_starts_of_one_size_share_one_base_of_holes() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(16));
    let starts: Vec<_> = (0..16)
        .map(|_| {
            let data = data.clone();
            let barrier = std::sync::Arc::clone(&barrier);
            std::thread::spawn(move || {
                barrier.wait();
                super::holes(&data, 1 << 30)
            })
        })
        .collect();
    let made: Vec<PathBuf> = starts
        .into_iter()
        .map(|start| start.join().unwrap().unwrap())
        .collect();
    assert!(made.iter().all(|path| *path == made[0]), "{made:?}");
    let inodes: std::collections::BTreeSet<u64> = made
        .iter()
        .map(|path| fs::metadata(path).unwrap().ino())
        .collect();
    assert_eq!(inodes.len(), 1, "one base, made once");
    assert_eq!(fs::metadata(&made[0]).unwrap().len(), 1 << 30);
    let staged: Vec<String> = fs::read_dir(data.join("decoded"))
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".holes-"))
        .collect();
    assert!(staged.is_empty(), "{staged:?}");
    // A file of another size at the name is refused, not used or replaced.
    let wrong = data.join("decoded").join("holes-8192.img");
    fs::write(&wrong, b"short").unwrap();
    assert!(super::holes(&data, 8_192).is_err());
    assert_eq!(fs::metadata(&wrong).unwrap().len(), 5);
}

#[test]
fn a_base_of_holes_at_its_limit_of_links_gives_its_name_to_a_new_file() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let inode = |path: &Path| fs::metadata(path).unwrap().ino();
    let path = super::holes_linked(&data, 1 << 20, 3).unwrap();
    let runs = ["a", "b"].map(|name| data.join(name));
    for run in &runs {
        fs::hard_link(super::holes_linked(&data, 1 << 20, 3).unwrap(), run).unwrap();
    }
    let first = inode(&runs[0]);
    assert_eq!(inode(&runs[1]), first);
    // The third name was the last: the next run is given another file under the same name.
    assert_eq!(super::holes_linked(&data, 1 << 20, 3).unwrap(), path);
    assert_ne!(inode(&path), first);
    assert_eq!(fs::metadata(&path).unwrap().len(), 1 << 20);
    assert_eq!(inode(&runs[0]), first, "what linked the old one keeps it");
    let again = super::holes_linked(&data, 1 << 20, 3).unwrap();
    assert_eq!(inode(&again), inode(&path));
}

/// A file with as many names as its filesystem allows, and a run on another filesystem.
#[test]
fn a_memory_base_that_cannot_be_linked_is_made_anew_only_where_it_is_holes() {
    let dir = tempfile::tempdir().unwrap();
    let limit = |from: &Path, _: &Path| {
        Err(agentrun_chains::ChainError::LinkLimit {
            path: from.to_path_buf(),
            location: snafu::location!(),
        })
    };
    let apart = |_: &Path, _: &Path| Ok(false);
    let holes = dir.path().join("holes");
    fs::File::create(&holes).unwrap().set_len(1 << 20).unwrap();
    let meta = fs::metadata(&holes).unwrap();
    let own = |name: &str| dir.path().join(name);
    super::link_base_with(&holes, &own("a"), &meta, limit).unwrap();
    super::link_base_with(&holes, &own("b"), &meta, apart).unwrap();
    for name in ["a", "b"] {
        let made = fs::read(own(name)).unwrap();
        assert!(made.len() == 1 << 20 && made.iter().all(|byte| *byte == 0));
    }
    let data = dir.path().join("data.img");
    fs::write(&data, [7u8; 8_192]).unwrap();
    let meta = fs::metadata(&data).unwrap();
    super::link_base_with(&data, &own("c"), &meta, limit).unwrap_err();
    let refused = super::link_base_with(&data, &own("d"), &meta, apart).unwrap_err();
    assert!(matches!(
        engine_error(&refused),
        crate::EngineError::ArtifactUnavailable { .. }
    ));
    assert!(
        !own("c").exists() && !own("d").exists(),
        "nothing was copied"
    );
}

#[test]
fn boots_over_holes_spread_over_the_shards_each_over_holes_of_its_own() {
    let (fixture, _disk) = sharded();
    let assembly = &fixture.assembly;
    let mut shards = std::collections::BTreeSet::new();
    for n in 1..=16 {
        let id = sandbox();
        let spec = fixture.boot_of(TEMPLATE, id, 1, Some(backend(n))).unwrap();
        let placed = assembly.run_data_dir(id, ExecutionGeneration(1)).unwrap();
        let run = assembly.run_dir(id, ExecutionGeneration(1));
        let base = fs::read_link(run.join(base_name(root_drive(&spec)))).unwrap();
        assert_eq!(base.parent().unwrap(), placed.join("decoded"), "{base:?}");
        assert!(
            base.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("holes-"),
            "{base:?}"
        );
        shards.insert(placed);
    }
    assert_eq!(
        shards.len(),
        2,
        "16 boots over holes spread over both shards"
    );
}

#[test]
fn a_boot_is_tied_by_its_disk_base_and_a_base_of_holes_ties_nothing() {
    let (fixture, _disk) = sharded();
    let assembly = &fixture.assembly;
    let mut free = std::collections::BTreeSet::new();
    for n in 1..=16 {
        let tied = sandbox();
        fixture.boot_of(DECODED, tied, 1, Some(backend(n))).unwrap();
        assert_eq!(
            assembly.run_data_dir(tied, ExecutionGeneration(1)),
            Some(fixture.data("data-2")),
            "a boot over a base decoded in data-2 runs there"
        );
        let over_holes = sandbox();
        fixture
            .boot_of(TEMPLATE, over_holes, 1, Some(backend(100 + n)))
            .unwrap();
        free.insert(
            assembly
                .run_data_dir(over_holes, ExecutionGeneration(1))
                .unwrap(),
        );
    }
    assert_eq!(
        free.len(),
        2,
        "a boot over holes is placed by its key alone"
    );
}

#[test]
fn a_run_named_over_its_process_replaces_what_an_earlier_start_left_at_its_name() {
    let fixture = fixture();
    let assembly = &fixture.assembly;
    let root = assembly.shards().first();
    let id = sandbox();
    let path = root.vms().join(format!("{id}.g1"));
    // A link an earlier start left, to the directory of another process.
    root.vm(&backend(7).to_string()).unwrap();
    std::os::unix::fs::symlink(backend(7).to_string(), &path).unwrap();
    let vm = assembly
        .fresh_run(root, id, ExecutionGeneration(1), Some(backend(8)))
        .unwrap();
    assert_eq!(
        fs::read_link(&path).unwrap(),
        PathBuf::from(backend(8).to_string())
    );
    assert_eq!(vm.path(), root.vms().join(backend(8).to_string()));
    // A chain directory of its own an earlier start left, with what it held.
    fs::remove_file(&path).unwrap();
    let stale = root.vm(&format!("{id}.g1")).unwrap();
    fs::write(stale.path().join("w0"), b"left").unwrap();
    assembly
        .fresh_run(root, id, ExecutionGeneration(1), Some(backend(9)))
        .unwrap();
    assert_eq!(
        fs::read_link(&path).unwrap(),
        PathBuf::from(backend(9).to_string())
    );
    assert!(root.vms().join(backend(9).to_string()).is_dir());
}

#[test]
fn layout_laps_print_each_step_in_order() {
    let mut laps = super::LayoutLaps::new();
    laps.lap("a");
    std::thread::sleep(std::time::Duration::from_millis(2));
    laps.lap("b");
    let printed = laps.to_string();
    let steps: Vec<(&str, u128)> = printed
        .split(' ')
        .map(|step| {
            let (name, us) = step.split_once('=').unwrap();
            (name, us.strip_suffix("us").unwrap().parse().unwrap())
        })
        .collect();
    assert_eq!(
        steps.iter().map(|(name, _)| *name).collect::<Vec<_>>(),
        ["a", "b"],
        "{printed}"
    );
    assert!(steps[1].1 >= 2_000, "{printed}");
}

/// Pauses of one moment over one base wait for one pass of seeks.
#[test]
fn seals_of_one_moment_seek_a_base_once() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("base");
    fs::write(&base, vec![7u8; 1 << 20]).unwrap();
    let cache = super::BaseDataCache::default();
    let meta = fs::metadata(&base).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let data = cache.data(&base, &meta, 1 << 20).unwrap();
                assert!(!data.is_empty());
            });
        }
    });
    let sought = cache.sought.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(sought, 1);
}

/// A guest whose memory a pager serves: nothing below its layer can be read here, so the seal
/// copies no page; but what the guest gave back is the layer's as zero, or the next restore would
/// find what the chain holds.
#[test]
fn a_seal_over_a_paged_chain_marks_what_was_given_back_and_reads_nothing_below() {
    const PAGES: u64 = 64;
    let fixture = fixture();
    let sandbox = sandbox();
    let spec = fixture.boot(sandbox, 1);
    let vm = root_writer(&spec).parent().unwrap().to_path_buf();
    let dir = agentrun_chains::VmDir::at(&vm);
    agentrun_chains::bind_paged_memory(&dir, super::MEMORY_BASE, PAGES * 4096, [9; 32]).unwrap();
    agentrun_chains::Writer::create(
        &vm,
        super::MEMORY_WRITER,
        agentrun_cow::delta::ParentKind::DeviceDescriptor,
        super::MEMORY_BASE,
        PAGES * 4096,
        agentrun_chains::WriterOptions::default(),
    )
    .unwrap();
    let writer = vm.join(super::MEMORY_WRITER);
    write_memory_page(&writer, 40, 3);
    let data = fixture.assembly.memory_base_data(&vm, &writer).unwrap();
    let given = [20..22, 30..31];
    let plan = fixture.assembly.plan_memory(&vm, &writer, &data, 0, &given);
    assert!(plan.unwrap().is_none());
    agentrun_chains::writer::seal(&writer).unwrap();
    let bytes = fs::read(&writer).unwrap();
    let sealed = agentrun_cow::SealedDelta::decode(&bytes).unwrap();
    let owned: Vec<_> = sealed.map().owned().collect();
    let zero = agentrun_cow::Ownership::Zero;
    let data = (40, agentrun_cow::Ownership::Data);
    assert_eq!(owned, [(20, zero), (21, zero), (30, zero), data]);
}

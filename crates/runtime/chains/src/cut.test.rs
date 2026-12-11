use std::os::unix::fs::PermissionsExt;

use agentrun_cow::delta::MAX_LAYERS;

use super::*;
use crate::error::RefusedSnafu;
use crate::testing::{BLOCK, EngineUpdater, node};

/// An updater whose VMM refuses every update.
struct Refusing;

impl DriveUpdater for Refusing {
    fn update(&mut self, _: &DriveUpdate) -> std::result::Result<(), BoxError> {
        Err(BoxError::new(
            RefusedSnafu {
                reason: "a request is still held",
            }
            .build(),
        ))
    }
}

/// An updater whose VMM applies the update and whose answer is lost.
struct LostAnswer(EngineUpdater);

impl DriveUpdater for LostAnswer {
    fn update(&mut self, update: &DriveUpdate) -> std::result::Result<(), BoxError> {
        self.0.update(update)?;
        Refusing.update(update)
    }
}

fn names(drive: &Drive) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(drive.vm().path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_cut_seals_the_writer_and_moves_the_guest_to_a_child() {
    let node = node(16);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[7; 4096]).unwrap();
    let before = updater.read_all();
    let cut = Cut::run(&drive, "snap.d0.cow", false, &mut updater).unwrap();
    assert_eq!(cut.sealed, "snap.d0.cow");
    assert_eq!(cut.child, "drive-0.1.cow");
    assert_eq!(drive.writer_name().unwrap(), "drive-0.1.cow");
    let sealed = drive.vm().file("snap.d0.cow");
    assert!(is_sealed(&sealed).unwrap());
    let mode = fs::metadata(&sealed).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o440);
    assert_eq!(updater.read_all(), before);
    updater.engine.write(BLOCK, &[8; 4096]).unwrap();
    let chain = drive.chain().unwrap();
    assert_eq!(chain.sealed()[0].name, "snap.d0.cow");
    assert_eq!(
        names(&drive),
        [
            "drive-0.1.cow",
            "drive-0.base",
            "drive-0.cow",
            "snap.d0.cow"
        ]
    );
}

#[test]
fn a_cut_past_the_depth_limit_is_refused_before_the_guest_is_touched() {
    let node = node(4);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    for i in 0..MAX_LAYERS - 1 {
        Cut::run(&drive, &format!("c{i}.d0.cow"), false, &mut updater).unwrap();
    }
    let before = names(&drive);
    let writer = drive.writer_name().unwrap();
    let error = Cut::run(&drive, "full.d0.cow", false, &mut updater).unwrap_err();
    assert!(
        matches!(error, crate::ChainError::ChainFull { .. }),
        "{error:?}"
    );
    assert_eq!(names(&drive), before);
    assert_eq!(drive.writer_name().unwrap(), writer);
    updater.engine.write(0, &[1; 4096]).unwrap();
}

#[test]
fn a_refused_update_undoes_the_cut() {
    let node = node(8);
    let drive = node.drive("vm");
    let before = names(&drive);
    let error = Cut::run(&drive, "snap.d0.cow", false, &mut Refusing).unwrap_err();
    assert!(
        matches!(error, crate::ChainError::Update { .. }),
        "{error:?}"
    );
    assert_eq!(names(&drive), before);
    assert_eq!(drive.writer_name().unwrap(), "drive-0.cow");
    assert!(!is_sealed(&drive.vm().file("drive-0.cow")).unwrap());
}

#[test]
fn a_cut_whose_answer_is_lost_stands() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = LostAnswer(EngineUpdater::open(&drive));
    let cut = Cut::run(&drive, "snap.d0.cow", false, &mut updater).unwrap();
    assert_eq!(drive.writer_name().unwrap(), cut.child);
    updater.0.engine.write(0, &[1; 4096]).unwrap();
}

#[test]
fn an_interrupted_cut_is_finished_or_undone_by_the_sealed_byte() {
    let node = node(8);
    let drive = node.drive("vm");
    // The child was made, the update never sent: undone.
    let before = names(&drive);
    let pending = Cut::prepare(&drive, "a.d0.cow", false).unwrap();
    assert_eq!(drive.writer_name().unwrap(), pending.child);
    assert_eq!(Cut::recover(&drive, &pending).unwrap(), CutRecovery::Undone);
    assert_eq!(names(&drive), before);
    assert_eq!(drive.writer_name().unwrap(), "drive-0.cow");
    // The update was sent and the node died before the answer: the cut stands.
    let mut updater = EngineUpdater::open(&drive);
    let pending = Cut::prepare(&drive, "b.d0.cow", false).unwrap();
    updater
        .update(&DriveUpdate::Switch {
            child: drive.vm().file(&pending.child),
        })
        .unwrap();
    drive.point_at(&pending.writer).unwrap();
    assert_eq!(Cut::recover(&drive, &pending).unwrap(), CutRecovery::Stood);
    assert_eq!(drive.writer_name().unwrap(), pending.child);
}

#[test]
fn a_paused_disk_is_sealed_where_it_is() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    assert_eq!(drive.seal_in_place(&mut updater).unwrap(), "drive-0.cow");
    assert!(is_sealed(&drive.vm().file("drive-0.cow")).unwrap());
    assert!(drive.seal_in_place(&mut Refusing).is_ok());
    let other = node.drive("other");
    assert!(other.seal_in_place(&mut Refusing).is_err());
}

/// Reads the whole disk through a fresh engine over the drive's link.
fn read_drive(drive: &Drive) -> Vec<u8> {
    let mut engine =
        agentrun_cow::CowEngine::open(drive.link(), agentrun_cow::EngineOptions::default())
            .unwrap();
    let mut buf = vec![0u8; engine.size() as usize];
    engine.read(0, &mut buf).unwrap();
    buf
}

#[test]
fn a_cut_interrupted_at_each_step_of_its_preparation_is_undone() {
    let node = node(8);
    let drive = node.drive("vm");
    {
        let mut updater = EngineUpdater::open(&drive);
        updater.engine.write(BLOCK, &[0x3C; 4096]).unwrap();
    }
    let expected = read_drive(&drive);
    let before = names(&drive);
    let pending = PendingCut {
        writer: "drive-0.cow".to_owned(),
        sealed: "k.d0.cow".to_owned(),
        child: next_writer_name(drive.vm().path(), 0),
    };
    let vm = drive.vm();
    // The node died after each step: the sealed name linked; the child created empty (an open
    // that never wrote its header); the child whole; the symlink pointed at it.
    let steps: [&dyn Fn(); 4] = [
        &|| link_once(&vm.file("drive-0.cow"), &vm.file(&pending.sealed)).unwrap(),
        &|| {
            fs::File::create(vm.file(&pending.child)).unwrap();
        },
        &|| {
            fs::remove_file(vm.file(&pending.child)).unwrap();
            Writer::create_child(vm.path(), &pending.child, &pending.sealed, false).unwrap();
        },
        &|| drive.point_at(&pending.child).unwrap(),
    ];
    for done in 0..=steps.len() {
        for step in &steps[..done] {
            step();
        }
        assert_eq!(
            Cut::recover(&drive, &pending).unwrap(),
            CutRecovery::Undone,
            "after {done} steps"
        );
        assert_eq!(names(&drive), before, "after {done} steps");
        assert_eq!(drive.writer_name().unwrap(), "drive-0.cow");
        assert_eq!(read_drive(&drive), expected, "after {done} steps");
    }
}

#[test]
fn a_cut_whose_vmm_died_after_the_seal_stands_and_its_child_attaches() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(2 * BLOCK, &[0x4D; 4096]).unwrap();
    let expected = updater.read_all();
    let pending = Cut::prepare(&drive, "s.d0.cow", false).unwrap();
    // The engine sealed the writer and died before it served the child.
    updater.engine.seal().unwrap();
    drop(updater);
    drive.point_at(&pending.writer).unwrap();
    assert_eq!(Cut::recover(&drive, &pending).unwrap(), CutRecovery::Stood);
    assert_eq!(drive.writer_name().unwrap(), pending.child);
    // The next start builds the parent's index and attaches the child over it.
    assert!(crate::capture::ensure_parent_index(&drive).unwrap());
    assert_eq!(read_drive(&drive), expected);
}

#[test]
fn a_paused_disk_whose_vmm_died_in_its_seal_is_sealed_again_by_the_node() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[3; 4096]).unwrap();
    updater.engine.write(2 * BLOCK, &[4; 4096]).unwrap();
    updater.engine.discard(2 * BLOCK, BLOCK).unwrap();
    let before = updater.read_all();
    // The VMM dies holding its writer unsealed.
    drop(updater);
    let path = drive.vm().file("drive-0.cow");
    assert!(!is_sealed(&path).unwrap());
    assert_eq!(drive.seal_unheld().unwrap(), "drive-0.cow");
    assert!(is_sealed(&path).unwrap());
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o440);
    // A writer already sealed is left as it is.
    assert_eq!(drive.seal_unheld().unwrap(), "drive-0.cow");
    // A child over it, with the sealed writer's chain index beside it, reads what the guest
    // wrote.
    let sealed = crate::chain::DiskChain::from_head(drive.vm().path(), "drive-0.cow").unwrap();
    crate::index::ensure_index(&sealed).unwrap();
    Writer::create_child(drive.vm().path(), "drive-0.1.cow", "drive-0.cow", false).unwrap();
    drive.point_at("drive-0.1.cow").unwrap();
    assert_eq!(read_drive(&drive), before);
}

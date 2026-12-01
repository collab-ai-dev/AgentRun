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

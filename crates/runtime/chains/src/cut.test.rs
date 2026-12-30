use std::os::unix::fs::{MetadataExt, PermissionsExt};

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

    fn serves(&mut self, file: &Path) -> Served {
        // It never moved: it has the drive's first writer.
        if file.file_name().is_some_and(|name| name == "drive-0.cow") {
            Served::Yes
        } else {
            Served::No
        }
    }
}

/// An updater whose VMM applies the update and whose answer is lost.
struct LostAnswer(EngineUpdater);

impl DriveUpdater for LostAnswer {
    fn update(&mut self, update: &DriveUpdate) -> std::result::Result<(), BoxError> {
        self.0.update(update)?;
        Refusing.update(update)
    }

    fn serves(&mut self, file: &Path) -> Served {
        self.0.serves(file)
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
    // The sealed file keeps one name: the drive's first name is a link to the writer now.
    let first = drive.vm().file("drive-0.cow");
    assert!(fs::symlink_metadata(&first).unwrap().is_symlink());
    assert_eq!(
        inode_of(&fs::canonicalize(&first).unwrap()),
        inode_of(&drive.vm().file("drive-0.1.cow"))
    );
    assert_eq!(fs::metadata(&sealed).unwrap().nlink(), 1);
    Cut::run(&drive, "next.d0.cow", false, &mut updater).unwrap();
    assert_eq!(
        names(&drive),
        [
            "drive-0.2.cow",
            "drive-0.base",
            "drive-0.cow",
            "next.d0.cow",
            "snap.d0.cow"
        ]
    );
    assert_eq!(fs::read_link(&first).unwrap(), Path::new("drive-0.2.cow"));
}

/// What a VMM that has `served` open says of each file, and how often it was asked.
struct Vmm<'a> {
    served: Option<&'a Path>,
    asked: std::cell::Cell<usize>,
}

impl<'a> Vmm<'a> {
    fn serving(served: &'a Path) -> Self {
        Vmm {
            served: Some(served),
            asked: std::cell::Cell::new(0),
        }
    }

    fn says(&self, file: &Path) -> Served {
        self.asked.set(self.asked.get() + 1);
        match self.served {
            Some(served) if inode_of(served) == inode_of(file) => Served::Yes,
            Some(_) => Served::No,
            None => Served::Unknown,
        }
    }
}

fn never(_: &Path) -> Served {
    panic!("a drive with one writer asks nobody")
}

#[test]
fn a_drive_with_one_writer_is_settled_without_a_question() {
    let node = node(8);
    let drive = node.drive("vm");
    let before = names(&drive);
    assert_eq!(settle(&drive, &never).unwrap(), Settled::Nothing);
    // The node died after it linked the sealed name and before it made the child.
    let vm = drive.vm();
    link_once(&vm.file("drive-0.cow"), &vm.file("k.d0.cow")).unwrap();
    assert_eq!(settle(&drive, &never).unwrap(), Settled::Nothing);
    assert_eq!(
        names(&drive),
        before,
        "the second name of a live writer goes"
    );
    // A writer that a pause sealed where it is keeps what names it.
    let mut updater = EngineUpdater::open(&drive);
    drive.seal_in_place(&mut updater).unwrap();
    link_once(&vm.file("drive-0.cow"), &vm.file("p.d0.cow")).unwrap();
    assert_eq!(settle(&drive, &never).unwrap(), Settled::Nothing);
    assert!(vm.file("p.d0.cow").exists());
}

#[test]
fn a_move_that_the_vmm_never_made_is_taken_back() {
    let node = node(8);
    let drive = node.drive("vm");
    {
        let mut updater = EngineUpdater::open(&drive);
        updater.engine.write(BLOCK, &[0x3C; 4096]).unwrap();
    }
    let expected = read_drive(&drive);
    let before = names(&drive);
    // The node died before the VMM was told: the child stands, and the drive names it.
    let pending = Cut::prepare(&drive, "a.d0.cow", false).unwrap();
    let old = drive.vm().file(&pending.writer);
    let vmm = Vmm::serving(&old);
    let settled = settle(&drive, &|file| vmm.says(file)).unwrap();
    assert_eq!(
        settled,
        Settled::TakenBack {
            writer: "drive-0.cow".to_owned()
        }
    );
    assert_eq!(names(&drive), before);
    assert_eq!(drive.writer_name().unwrap(), "drive-0.cow");
    assert_eq!(read_drive(&drive), expected);
    assert_eq!(settle(&drive, &never).unwrap(), Settled::Nothing);
}

#[test]
fn a_move_that_the_vmm_made_is_finished() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(2 * BLOCK, &[0x4D; 4096]).unwrap();
    let pending = Cut::prepare(&drive, "b.d0.cow", false).unwrap();
    // The VMM moved, and the node died before the answer.
    updater
        .update(&DriveUpdate::Switch {
            child: drive.vm().file(&pending.child),
        })
        .unwrap();
    updater.engine.write(3 * BLOCK, &[0x5E; 4096]).unwrap();
    let expected = updater.read_all();
    drive.point_at(&pending.writer).unwrap();
    let child = drive.vm().file(&pending.child);
    let vmm = Vmm::serving(&child);
    let settled = settle(&drive, &|file| vmm.says(file)).unwrap();
    assert_eq!(
        settled,
        Settled::Stood {
            child: pending.child.clone()
        }
    );
    assert_eq!(vmm.asked.get(), 1);
    assert_eq!(drive.writer_name().unwrap(), pending.child);
    assert_eq!(
        names(&drive),
        ["b.d0.cow", "drive-0.1.cow", "drive-0.base", "drive-0.cow"],
    );
    assert_eq!(
        fs::metadata(drive.vm().file("b.d0.cow")).unwrap().nlink(),
        1,
        "the old writer keeps its sealed name alone"
    );
    let mode = fs::metadata(drive.vm().file("b.d0.cow"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o440);
    assert_eq!(settle(&drive, &never).unwrap(), Settled::Nothing);
    // The next cut finds a sealed parent, and the guest reads what it wrote.
    Cut::run(&drive, "c.d0.cow", false, &mut updater).unwrap();
    assert_eq!(updater.read_all(), expected);
}

#[test]
fn a_move_that_nobody_can_tell_of_keeps_every_file() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    let pending = Cut::prepare(&drive, "u.d0.cow", false).unwrap();
    let during = names(&drive);
    let silent = Vmm {
        served: None,
        asked: std::cell::Cell::new(0),
    };
    let error = settle(&drive, &|file| silent.says(file)).unwrap_err();
    assert!(
        matches!(error, crate::ChainError::Unsettled { .. }),
        "{error:?}"
    );
    assert_eq!(names(&drive), during);
    // A VMM that serves the next writer over a parent that it did not seal is not settled either.
    let child = drive.vm().file(&pending.child);
    let odd = Vmm::serving(&child);
    let error = settle(&drive, &|file| odd.says(file)).unwrap_err();
    assert!(
        matches!(error, crate::ChainError::Unsettled { .. }),
        "{error:?}"
    );
    assert_eq!(names(&drive), during);
    // With no process left there is nothing to settle, and the files stay for the row to decide.
    assert_eq!(
        settle(&drive, &|_| Served::NoProcess).unwrap(),
        Settled::NoProcess
    );
    assert_eq!(names(&drive), during);
    // The VMM answers again, and it had moved: a later settle finishes the move.
    updater
        .update(&DriveUpdate::Switch {
            child: child.clone(),
        })
        .unwrap();
    let moved = Vmm::serving(&child);
    let settled = settle(&drive, &|file| moved.says(file)).unwrap();
    assert!(matches!(settled, Settled::Stood { .. }), "{settled:?}");
}

#[test]
fn the_writers_names_that_earlier_cuts_left_go_at_the_next_settle() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    Cut::run(&drive, "a.d0.cow", false, &mut updater).unwrap();
    Cut::run(&drive, "b.d0.cow", false, &mut updater).unwrap();
    let clean = names(&drive);
    // As a node of before left them: each sealed file under its writer's name too.
    let vm = drive.vm();
    fs::remove_file(vm.file("drive-0.cow")).unwrap();
    link_once(&vm.file("a.d0.cow"), &vm.file("drive-0.cow")).unwrap();
    link_once(&vm.file("b.d0.cow"), &vm.file("drive-0.1.cow")).unwrap();
    let writer = vm.file(&drive.writer_name().unwrap());
    let vmm = Vmm::serving(&writer);
    let settled = settle(&drive, &|file| vmm.says(file)).unwrap();
    assert!(matches!(settled, Settled::Stood { .. }), "{settled:?}");
    assert_eq!(names(&drive), clean);
}

#[test]
fn a_name_is_a_writers_by_its_form() {
    use crate::names::is_writer_of;
    assert!(is_writer_of("drive-0.cow", 0));
    assert!(is_writer_of("drive-0.12.cow", 0));
    assert!(!is_writer_of("drive-0.cow", 1));
    assert!(!is_writer_of("drive-10.cow", 1));
    assert!(!is_writer_of("drive-0.fold.a.d0.cow", 0));
    assert!(!is_writer_of("snap.d0.cow", 0));
    assert!(!is_writer_of("drive-0.base", 0));
    assert!(!is_writer_of("drive-0..cow", 0));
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

/// The hold `name` of a pause of `drive`, whose writer is sealed: the names it keeps.
fn hold_of_a_pause(node: &crate::testing::Node, drive: &Drive, name: &str) -> Vec<String> {
    let hold = crate::hold::Hold::create(&node.root, name, &node.checkpoint(name)).unwrap();
    let chain = hold
        .link_paused(
            drive.vm().path(),
            &drive.writer_name().unwrap(),
            &sealed_name(name, 0, None),
        )
        .unwrap();
    chain.sealed().iter().map(|d| d.name.clone()).collect()
}

#[test]
fn a_guest_that_runs_on_after_a_seal_moves_to_a_new_writer_and_is_captured_again() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    // No capture reached the drive: nothing moves.
    assert_eq!(Cut::move_on(&drive, "ck", &mut updater).unwrap(), None);
    assert_eq!(names(&drive), ["drive-0.base", "drive-0.cow"]);

    // The pause sealed it and failed: the engine takes no write until the drive moved.
    drive.seal_in_place(&mut updater).unwrap();
    assert!(updater.engine.write(BLOCK, &[2; 4096]).is_err());
    let moved = Cut::move_on(&drive, "ck", &mut updater).unwrap().unwrap();
    assert_eq!(moved.sealed, "ck.d0.1.cow");
    updater.engine.write(BLOCK, &[2; 4096]).unwrap();
    assert!(!is_sealed(&drive.vm().file(&drive.writer_name().unwrap())).unwrap());

    // The same capture is taken again and fails again: each sealed file has its own name.
    drive.seal_in_place(&mut updater).unwrap();
    let moved = Cut::move_on(&drive, "ck", &mut updater).unwrap().unwrap();
    assert_eq!(moved.sealed, "ck.d0.2.cow");
    updater.engine.write(2 * BLOCK, &[3; 4096]).unwrap();
    let expected = updater.read_all();

    // The third time it stands. No file in its hold has a writer's name, so a restore makes the
    // writer of its VM beside them.
    drive.seal_in_place(&mut updater).unwrap();
    assert_eq!(
        hold_of_a_pause(&node, &drive, "ck"),
        ["ck.d0.cow", "ck.d0.2.cow", "ck.d0.1.cow"]
    );
    let hold = crate::hold::Hold::open(&node.root, "ck").unwrap();
    crate::index::ensure_index(&hold.chain("ck.d0.cow").unwrap()).unwrap();
    let restored = Drive::new(node.root.vm("r").unwrap(), 0, &node.run.join("r-0"));
    crate::hold::lay_out(
        &hold,
        "ck.d0.cow",
        &restored,
        BaseSource::File(&node.base),
        WriterOptions::default(),
    )
    .unwrap();
    assert_eq!(read_drive(&restored), expected);
}

#[test]
fn a_move_off_a_seal_that_the_vmm_refuses_leaves_the_drive_where_it_was() {
    let node = node(8);
    let drive = node.drive("vm");
    let mut updater = EngineUpdater::open(&drive);
    updater.engine.write(0, &[1; 4096]).unwrap();
    drive.seal_in_place(&mut updater).unwrap();
    let before = names(&drive);
    assert!(Cut::move_on(&drive, "ck", &mut Refusing).is_err());
    assert_eq!(names(&drive), before);
    assert_eq!(drive.writer_name().unwrap(), "drive-0.cow");
    // A move whose answer was lost stands.
    let mut lost = LostAnswer(updater);
    assert!(Cut::move_on(&drive, "ck", &mut lost).unwrap().is_some());
    lost.0.engine.write(BLOCK, &[2; 4096]).unwrap();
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
        // No VMM was told: it has the old writer. Before the child stands there is one writer,
        // and nobody is asked.
        let old = vm.file("drive-0.cow");
        let vmm = Vmm::serving(&old);
        let settled = settle(&drive, &|file| vmm.says(file)).unwrap();
        if done < 3 {
            assert_eq!(settled, Settled::Nothing, "after {done} steps");
            assert_eq!(vmm.asked.get(), 0, "after {done} steps");
        } else {
            assert!(
                matches!(settled, Settled::TakenBack { .. }),
                "after {done} steps"
            );
        }
        assert_eq!(names(&drive), before, "after {done} steps");
        assert_eq!(drive.writer_name().unwrap(), "drive-0.cow");
        assert_eq!(read_drive(&drive), expected, "after {done} steps");
    }
}

#[test]
fn a_cut_whose_vmm_died_after_the_seal_keeps_its_files_and_its_child_attaches() {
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
    // No process is left to ask: the files stay as they are, and the row decides.
    let settled = settle(&drive, &|_| Served::NoProcess).unwrap();
    assert_eq!(settled, Settled::NoProcess);
    drive.point_at(&pending.child).unwrap();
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

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use agentrun_chains::{BaseSource, Drive, VmDir, WriterOptions};

use super::*;

fn chain(dir: &Path) -> Drive {
    let base = dir.join("base.img");
    fs::File::create(&base).unwrap().set_len(1 << 20).unwrap();
    let drive = Drive::new(VmDir::at(dir), 0, &dir.join("d0"));
    drive
        .create(BaseSource::File(&base), 1 << 20, WriterOptions::default())
        .unwrap();
    drive
}

#[test]
fn a_journal_keeps_its_sets_in_order_until_they_are_given_back() {
    let run = tempfile::tempdir().unwrap();
    let mut sets = vec![
        journal(run.path(), 1, 10).unwrap(),
        journal(run.path(), 2, 4).unwrap(),
    ];
    assert_eq!(read_journal(run.path()).unwrap(), sets);
    let round = run.path().join("round-1");
    write_round(&round, &sets[0], 8192 + 1, 10).unwrap();
    assert_eq!(
        fs::metadata(round.join(ROUND_MEMORY_FILE)).unwrap().len(),
        3 * 4096
    );
    // The round names the pages it copied, no further than the image.
    assert_eq!(
        agentrun_vmm_driver::round_owned::read_owned(&round).unwrap(),
        Some(vec![std::ops::Range {
            start: 0,
            end: 3 * 4096
        }])
    );
    assert_eq!(
        fs::read(round.join(ROUND_SET_FILE)).unwrap(),
        fs::read(&sets[0]).unwrap()
    );
    assert_eq!(give_back(&mut sets).unwrap(), 2);
    assert!(sets.is_empty());
    assert!(read_journal(run.path()).unwrap().is_empty());
    // A run directory with no journal holds no set.
    assert!(read_journal(&run.path().join("none")).unwrap().is_empty());
}

#[test]
fn a_cut_seals_the_writer_and_moves_the_drive_onto_a_child() {
    let dir = tempfile::tempdir().unwrap();
    chain(dir.path());
    let slot = DriveSlot {
        index: 0,
        role: DriveRole::TemplateDisk,
        path: agentrun_vmm_ir::HostPath::from_path(&dir.path().join("drive-0.cow")).unwrap(),
        size_bytes: 1 << 20,
        read_only: false,
        block_size: agentrun_vmm_ir::BlockSize::B4096,
    };
    let drive = chain_drive(&slot).unwrap();
    let (sealed, child) = cut(&drive, "one").unwrap();
    assert!(agentrun_chains::writer::is_sealed(&sealed).unwrap());
    assert!(!agentrun_chains::writer::is_sealed(&child).unwrap());
    assert_eq!(drive.writer_name().unwrap(), "drive-0.1.cow");
    // The slot still names the first writer: the next cut goes on from the newest one.
    let drive = chain_drive(&slot).unwrap();
    let (_, next) = cut(&drive, "two").unwrap();
    assert!(next.ends_with("drive-0.2.cow"));
    assert_eq!(drive.chain().unwrap().sealed().len(), 2);
    // A read-only slot, or a file that is no writer, is no chain drive.
    let image = dir.path().join("image.raw");
    fs::write(&image, b"raw").unwrap();
    let raw = DriveSlot {
        path: agentrun_vmm_ir::HostPath::from_path(&image).unwrap(),
        ..slot.clone()
    };
    assert!(chain_drive(&raw).is_none());
    assert!(
        chain_drive(&DriveSlot {
            read_only: true,
            ..slot
        })
        .is_none()
    );
}

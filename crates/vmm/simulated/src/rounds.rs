//! Rounds and running cuts of a simulated VM, kept to the real backends' contract.
//!
//! A round writes the pages it copied into `round.memory` of the round's directory (a sparse file
//! of the guest's image length: the simulated guest's memory holds no bytes, so each copied page
//! reads as zero), names them in `round.owned` (the round's first pages), and writes its set as
//! `round.set`; the set also joins the VM's journal (`<run dir>/rounds/NNNNNNNN.set`) before the
//! copy, so a give back and an adoption find it. A root cut seals the root's writer under a new
//! name and moves the drive onto a child writer over it, as a VMM that serves a local chain does;
//! the guest runs on.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use agentrun_chains::names::{newest_writer_name, sealed_name};
use agentrun_chains::round_owned::OwnedRuns;
use agentrun_chains::{Cut, Drive, DriveUpdater, VmDir, ensure_parent_index};
use agentrun_cow::DriveUpdate;
use agentrun_error::BoxError;
use agentrun_vmm_ir::{DriveRole, DriveSlot, VmDescription};

/// The pages a round copied, in the round's directory, at their image offsets.
pub const ROUND_MEMORY_FILE: &str = "round.memory";
/// The set a round copied, in the round's directory.
pub const ROUND_SET_FILE: &str = "round.set";
/// The journal of sets, in the run directory.
pub const JOURNAL_DIR: &str = "rounds";

/// The pages a first round copies where no script names them: an eighth of the guest's.
pub(crate) fn first_round_pages(memory_bytes: u64) -> u64 {
    (memory_bytes / 4096 / 8).max(1)
}

/// The pages each later round copies where no script names them.
pub(crate) const LATER_ROUND_PAGES: u64 = 64;

/// A simulated set: the round's number and its pages.
fn set_bytes(number: u32, pages: u64) -> Vec<u8> {
    format!("agentrun simulated set {number} pages {pages}\n").into_bytes()
}

/// Moves round `number`'s set into the journal of `run_dir`; answers its path.
pub(crate) fn journal(run_dir: &Path, number: u32, pages: u64) -> io::Result<PathBuf> {
    let journal = run_dir.join(JOURNAL_DIR);
    fs::create_dir_all(&journal)?;
    let path = journal.join(format!("{number:08}.set"));
    let temporary = journal.join(format!("{number:08}.set.tmp"));
    fs::File::create(&temporary)?.write_all(&set_bytes(number, pages))?;
    fs::rename(&temporary, &path)?;
    Ok(path)
}

/// Writes the round's files into its directory: the pages at their offsets in a file of the
/// image's length, the runs it copied (its first `pages` pages), and the set.
pub(crate) fn write_round(
    dir: &Path,
    journaled: &Path,
    image_bytes: u64,
    pages: u64,
) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let length = image_bytes.div_ceil(4096).saturating_mul(4096);
    let memory = fs::File::create(dir.join(ROUND_MEMORY_FILE))?;
    memory.set_len(length)?;
    let mut owned = OwnedRuns::new();
    owned.push(0..pages.saturating_mul(4096).min(length));
    owned.write(dir)?;
    fs::copy(journaled, dir.join(ROUND_SET_FILE))?;
    Ok(())
}

/// Gives back the journal's sets: each is removed, oldest first; answers how many went.
pub(crate) fn give_back(journal: &mut Vec<PathBuf>) -> io::Result<usize> {
    let mut given = 0;
    while let Some(set) = journal.first() {
        match fs::remove_file(set) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        journal.remove(0);
        given += 1;
    }
    Ok(given)
}

/// The sets a journal holds on disk, oldest first.
pub(crate) fn read_journal(run_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut sets = Vec::new();
    let listing = match fs::read_dir(run_dir.join(JOURNAL_DIR)) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(sets),
        Err(error) => return Err(error),
    };
    for entry in listing {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "set") {
            sets.push(path);
        }
    }
    sets.sort();
    Ok(sets)
}

/// The drive index a chain's writer names (`drive-<i>.cow`, `drive-<i>.<g>.cow`).
fn chain_index(name: &str) -> Option<u32> {
    name.strip_prefix("drive-")?.split('.').next()?.parse().ok()
}

/// The chain drive of a writable slot whose file is a local chain's writer: its chain directory,
/// its index, and the link `d<i>` beside the writers, pointed at the newest writer. None where
/// the slot's file is no writer.
pub(crate) fn chain_drive(slot: &DriveSlot) -> Option<Drive> {
    if slot.read_only {
        return None;
    }
    let named = fs::canonicalize(slot.path.as_path()).ok()?;
    agentrun_chains::writer::is_sealed(&named).ok()?;
    let dir = named.parent()?;
    let index = named
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(chain_index)
        .unwrap_or(u32::try_from(slot.index).ok()?);
    let drive = Drive::new(VmDir::at(dir), index, &dir.join(format!("d{index}")));
    drive.point_at(&newest_writer_name(dir, index)).ok()?;
    Some(drive)
}

/// The writable drives of a VM that are local chains.
pub(crate) fn chain_drives(description: &VmDescription) -> Vec<Drive> {
    description
        .layout()
        .drives()
        .iter()
        .filter_map(chain_drive)
        .collect()
}

/// The root's chain drive, where the root is a local chain.
pub(crate) fn root_drive(description: &VmDescription) -> Option<Drive> {
    description
        .layout()
        .drives()
        .iter()
        .filter(|slot| slot.role == DriveRole::TemplateDisk)
        .find_map(chain_drive)
}

/// The drive updates of a writer no VMM holds open: the switch of a cut seals it.
struct SealOnSwitch {
    writer: PathBuf,
}

impl DriveUpdater for SealOnSwitch {
    fn update(&mut self, update: &DriveUpdate) -> Result<(), BoxError> {
        let sealed = agentrun_chains::writer::is_sealed(&self.writer).map_err(BoxError::new)?;
        if matches!(update, DriveUpdate::Seal | DriveUpdate::Switch { .. }) && !sealed {
            agentrun_chains::writer::seal(&self.writer).map_err(BoxError::new)?;
        }
        Ok(())
    }

    fn serves(&mut self, file: &Path) -> agentrun_chains::Served {
        agentrun_chains::served_by_seal(&self.writer, file)
    }
}

/// Seals the writer of `drive` where it is, as a VMM's engine does for a capture after which the
/// VM stays paused.
pub(crate) fn seal(drive: &Drive) -> agentrun_chains::Result<()> {
    let writer = drive.vm().file(&drive.writer_name()?);
    drive.seal_in_place(&mut SealOnSwitch { writer }).map(drop)
}

/// Moves `drive` off the writer that the capture into `hold` sealed; one it did not reach stays.
pub(crate) fn move_on(drive: &Drive, hold: &str) -> agentrun_chains::Result<()> {
    let writer = drive.vm().file(&drive.writer_name()?);
    Cut::move_on(drive, hold, &mut SealOnSwitch { writer }).map(drop)
}

/// The name a root cut seals its writer under: `cut-<stamp>`.
pub(crate) fn root_cut_name(drive: &Drive, stamp: &str) -> String {
    sealed_name(&format!("cut-{stamp}"), drive.index(), None)
}

/// Cuts the chain of `drive`: the writer sealed as `name` and the drive on a child over it,
/// which looks the names below its parent up again, as a VMM's engine does at its switch.
/// Answers the sealed delta's and the child's paths.
pub(crate) fn cut(drive: &Drive, name: &str) -> agentrun_chains::Result<(PathBuf, PathBuf)> {
    ensure_parent_index(drive)?;
    let writer = drive.vm().file(&drive.writer_name()?);
    let cut = Cut::run(drive, name, false, &mut SealOnSwitch { writer })?;
    Ok((drive.vm().file(&cut.sealed), drive.vm().file(&cut.child)))
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;

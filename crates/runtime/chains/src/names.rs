//! The names of a chain directory.
//!
//! | Name | What it is |
//! |---|---|
//! | `drive-<i>.cow`, `drive-<i>.<g>.cow` | A writer of drive `i` |
//! | `drive-<i>.base` | The immutable base |
//! | `versioned.base` | The base of the data disk that keeps versions, whatever its drive's number |
//! | `versioned-root.base` | The base of a root that keeps versions, whatever its drive's number |
//! | `<hold>.d<i>.cow`, `<hold>.d<i>.<attempt>.cow` | A sealed delta, under the name its child names it by |
//! | `<name>.index` | The chain index of the sealed delta `<name>` |
//! | `drive-<i>.fold.<name>` | A fold of `<name>` and the deltas below it |

use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use snafu::ensure;

use crate::error::{NameSnafu, Result};

/// The longest name a chain directory holds.
const MAX_NAME: usize = 255;

/// The first writer of drive `drive`.
pub fn writer_name(drive: u32) -> String {
    format!("drive-{drive}.cow")
}

/// Writer generation `generation` of drive `drive`.
pub fn writer_generation_name(drive: u32, generation: u32) -> String {
    format!("drive-{drive}.{generation}.cow")
}

/// The generation that the writer's name `name` of drive `drive` has: 0 for its first writer.
fn generation_of(name: &str, drive: u32) -> Option<u32> {
    let rest = name.strip_prefix("drive-")?.strip_suffix(".cow")?;
    match rest.split_once('.') {
        None => (rest == drive.to_string()).then_some(0),
        Some((index, generation)) => {
            let plain = !generation.is_empty() && generation.bytes().all(|b| b.is_ascii_digit());
            (index == drive.to_string() && plain)
                .then(|| generation.parse().ok())
                .flatten()
        }
    }
}

/// The largest generation of a writer's name of drive `drive` in `dir`. A cut removes the name
/// of the writer that it sealed, so the generations of a directory have gaps.
fn newest_generation(dir: &Path, drive: u32) -> Option<u32> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| generation_of(&entry.file_name().to_string_lossy(), drive))
        .max()
}

/// The newest writer of drive `drive` in `dir`: the name of the largest generation, else the
/// first writer's.
pub fn newest_writer_name(dir: &Path, drive: u32) -> String {
    match newest_generation(dir, drive) {
        Some(generation) if generation > 0 => writer_generation_name(drive, generation),
        _ => writer_name(drive),
    }
}

/// The next writer generation of drive `drive` in `dir`: one past the largest that has a name.
pub fn next_writer_name(dir: &Path, drive: u32) -> String {
    let newest = newest_generation(dir, drive).unwrap_or(0);
    writer_generation_name(drive, newest.saturating_add(1))
}

/// Whether `name` is a writer's name of drive `drive`: its first one or a generation's.
pub fn is_writer_of(name: &str, drive: u32) -> bool {
    generation_of(name, drive).is_some()
}

/// The base of drive `drive` in a VM's directory.
pub fn base_name(drive: u32) -> String {
    format!("drive-{drive}.base")
}

/// The base of the data disk that keeps versions, in every VM. A sealed file names its parent
/// for good, and the lowest one names the base: a name made of the drive's number would give a
/// clone that has the disk at another number another drive's base, or none.
pub const VERSIONED_BASE: &str = "versioned.base";

/// The base of a root that keeps versions, in every VM, for the same reason. It is another name
/// than the data disk's: a VM may have both, in one directory.
pub const VERSIONED_ROOT_BASE: &str = "versioned-root.base";

/// The base of drive `drive` linked into a checkpoint directory.
pub fn image_name(drive: u32) -> String {
    format!("drive-{drive}.img")
}

/// The name a checkpoint directory is staged under until its capture commits.
pub fn staging_name(checkpoint: &str) -> String {
    format!(".{checkpoint}.tmp")
}

/// The hold a capture into the checkpoint directory `dir` seals into: the directory's name, or
/// the final name of a staging directory ([`staging_name`]).
pub fn hold_of_checkpoint(dir: &std::path::Path) -> Option<String> {
    let name = dir.file_name()?.to_string_lossy().into_owned();
    Some(
        name.strip_prefix('.')
            .and_then(|staged| staged.strip_suffix(".tmp"))
            .map_or_else(|| name.clone(), str::to_owned),
    )
}

/// The sealed delta of drive `drive` a capture into hold `hold` makes; a second sealing
/// attempt of one capture names its attempt.
pub fn sealed_name(hold: &str, drive: u32, attempt: Option<u32>) -> String {
    match attempt {
        None => format!("{hold}.d{drive}.cow"),
        Some(attempt) => format!("{hold}.d{drive}.{attempt}.cow"),
    }
}

/// The chain index of the sealed delta `name`.
pub fn index_name(name: &str) -> String {
    format!("{name}.index")
}

/// A fold that a hold made of `name` and the deltas below it, kept in the VM's directory until
/// its next capture links it in place.
pub fn fold_name(drive: u32, name: &str) -> String {
    format!("drive-{drive}.fold.{name}")
}

/// A fold of a memory chain made of `name` and the layers below it while the guest runs, kept
/// in the VM's directory until its next capture puts it in their place.
pub fn memory_fold_name(name: &str) -> String {
    format!("memory.fold.{name}")
}

/// Distinguishes the temporary names of one process.
static TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// Distinguishes the processes: drawn at random, since a process ID comes back, in a container at
/// each start.
static PROCESS: LazyLock<u64> = LazyLock::new(|| RandomState::new().hash_one(std::process::id()));

/// A temporary name for `name` while it is written: `.<name>.<purpose>.<process>.<n>.tmp`. No two
/// attempts have one name, of this process or of any before it. A sweep removes the names that
/// end in `.tmp` and start with `.`.
pub fn temporary_name(name: &str, purpose: &str) -> String {
    let n = TEMPORARY.fetch_add(1, Ordering::Relaxed);
    format!(".{name}.{purpose}.{:016x}.{n}.tmp", *PROCESS)
}

/// Whether `name` is a temporary name.
pub fn is_temporary(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(".tmp")
}

/// Refuses a name that is not one plain file name a node makes: empty, too long, holding `/`
/// or NUL, `.`, `..`, or starting with `.` (the temporary and owner names).
pub fn check_name(name: &str) -> Result<()> {
    let reason = if name.is_empty() {
        Some("it is empty")
    } else if name.len() > MAX_NAME {
        Some("it is too long")
    } else if name.contains('/') || name.contains('\0') {
        Some("it holds `/` or NUL")
    } else if name.starts_with('.') {
        Some("it starts with `.`")
    } else {
        None
    };
    ensure!(
        reason.is_none(),
        NameSnafu {
            name,
            reason: reason.unwrap_or_default(),
        }
    );
    Ok(())
}

#[cfg(test)]
#[path = "names.test.rs"]
mod tests;

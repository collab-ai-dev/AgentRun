//! Device marks: proof that the process that added a device still lives, and the sweep that
//! deletes the unstarted devices of processes that do not.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_ublk_sys::abi::UBLK_S_DEV_DEAD;
use parking_lot::Mutex;
use rustix::fs::FlockOperation;
use snafu::ResultExt;

use crate::error::{IoSnafu, MarkSnafu, Result};

/// Times a start looks again at a predecessor's mark lock a fork's descriptor copy may hold.
pub const MARK_LOCK_ATTEMPTS: u32 = 5;
/// The gap between two looks at a mark lock.
pub const MARK_LOCK_GAP: Duration = Duration::from_millis(20);
/// Times the sweep runs again while a predecessor's mark is still held.
pub const SWEEP_RETRIES: u32 = 8;
/// The gap between two sweeps.
pub const SWEEP_RETRY_GAP: Duration = Duration::from_secs(15);

/// A process's mark: a random non-zero word written into each device it adds
/// (`ublksrv_flags`), which the kernel keeps and reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceMark(NonZeroU64);

impl DeviceMark {
    /// The mark of word `value`; none for 0, which marks nothing.
    pub fn new(value: u64) -> Option<Self> {
        NonZeroU64::new(value).map(DeviceMark)
    }

    /// A random mark.
    pub fn mint() -> Result<Self> {
        let mut source = File::open("/dev/urandom").context(IoSnafu {
            op: "open /dev/urandom",
        })?;
        loop {
            let mut word = [0u8; 8];
            source.read_exact(&mut word).context(IoSnafu {
                op: "read /dev/urandom",
            })?;
            if let Some(mark) = DeviceMark::new(u64::from_le_bytes(word)) {
                return Ok(mark);
            }
        }
    }

    /// The word the device carries.
    pub fn value(&self) -> u64 {
        self.0.get()
    }

    /// The mark's file name: 16 lowercase hexadecimal digits.
    pub fn file_name(&self) -> String {
        format!("{:016x}", self.0.get())
    }

    /// The mark a file name names.
    pub fn parse(name: &str) -> Option<Self> {
        if name.len() != 16 || !name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        u64::from_str_radix(name, 16).ok().and_then(DeviceMark::new)
    }
}

/// A mark's file, locked: held for the life of the process that holds it.
#[derive(Debug)]
pub struct MarkFile {
    mark: DeviceMark,
    path: PathBuf,
    _file: File,
}

/// The directory that a process's node keeps its state in, as the process's mark states it. With
/// that directory the last record goes by which anyone could serve the process's devices again.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NodeHome {
    path: PathBuf,
    dev: u64,
    ino: u64,
}

impl NodeHome {
    fn of(path: &Path) -> io::Result<Self> {
        use std::os::unix::fs::MetadataExt;
        let path = fs::canonicalize(path)?;
        let is = fs::metadata(&path)?;
        Ok(NodeHome {
            path,
            dev: is.dev(),
            ino: is.ino(),
        })
    }

    /// The lines of a mark's file after its first, which is the process's ID.
    fn text(&self) -> String {
        format!("{} {}\n{}\n", self.dev, self.ino, self.path.display())
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines().skip(1);
        let (dev, ino) = lines.next()?.split_once(' ')?;
        let path = PathBuf::from(lines.next()?);
        path.is_absolute().then_some(NodeHome {
            path,
            dev: dev.parse().ok()?,
            ino: ino.parse().ok()?,
        })
    }

    /// Whether the directory was removed. One that is only out of sight, on a filesystem that is
    /// not mounted now, was not; and where the host does not say, it was not either.
    fn is_removed(&self) -> bool {
        use std::os::unix::fs::MetadataExt;
        let mut at = self.path.as_path();
        loop {
            match fs::symlink_metadata(at) {
                // Its filesystem is there: it is itself, or another one took its name, or its
                // name is free.
                Ok(is) if is.dev() == self.dev => {
                    return at != self.path || is.ino() != self.ino;
                }
                Ok(_) => return false,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return false,
            }
            let Some(above) = at.parent() else {
                return false;
            };
            at = above;
        }
    }
}

/// Refuses a directory that everybody may write: who can lock or remove a mark there decides which
/// started devices are deleted.
fn refuse_shared(dir: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let is = fs::metadata(dir).context(IoSnafu {
        op: format!("look at {}", dir.display()),
    })?;
    if is.mode() & 0o002 == 0 {
        return Ok(());
    }
    MarkSnafu {
        reason: format!(
            "{} is writable by everybody (mode {:o})",
            dir.display(),
            is.mode() & 0o7777
        ),
    }
    .fail()
}

impl MarkFile {
    /// Mints this process's mark and creates its file in `dir`: under another name, locked, then
    /// linked into place without replacing, so no sweep ever finds it unlocked. The file states
    /// where the process's node keeps its state, in `home` where one is given.
    pub fn create(dir: &Path, home: Option<&Path>) -> Result<Self> {
        let home = home.map(|home| {
            NodeHome::of(home).context(IoSnafu {
                op: format!("look at {}", home.display()),
            })
        });
        let home = home.transpose()?.map(|home| home.text());
        refuse_shared(dir)?;
        let text = format!(
            "{}\n{}",
            std::process::id(),
            home.as_deref().unwrap_or_default()
        );
        for _ in 0..8 {
            let mark = DeviceMark::mint()?;
            let path = dir.join(mark.file_name());
            let staging = dir.join(format!(".{}.{}.tmp", mark.file_name(), std::process::id()));
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&staging)
                .context(IoSnafu {
                    op: format!("create {}", staging.display()),
                })?;
            let linked = lock(&file)
                .and_then(|()| file.write_all(text.as_bytes()))
                .and_then(|()| fs::hard_link(&staging, &path));
            let _ = fs::remove_file(&staging);
            match linked {
                Ok(()) => {
                    return Ok(MarkFile {
                        mark,
                        path,
                        _file: file,
                    });
                }
                // Another process minted the same word: mint again.
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => {
                    return Err(e).context(IoSnafu {
                        op: format!("create the mark file {}", path.display()),
                    });
                }
            }
        }
        MarkSnafu {
            reason: "every minted mark was taken",
        }
        .fail()
    }

    /// The mark.
    pub fn mark(&self) -> DeviceMark {
        self.mark
    }

    /// The file's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Removes the file of a mark whose every device is gone; the lock goes with the handle.
    pub fn remove(self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e).context(IoSnafu {
                op: format!("remove {}", self.path.display()),
            }),
            _ => Ok(()),
        }
    }
}

/// Whether the node of the process that minted `mark` is gone from the host for good: its mark's
/// file in `dir` says where the node kept its state, and that directory was removed.
pub fn node_is_gone(dir: &Path, mark: DeviceMark) -> bool {
    let text = fs::read_to_string(dir.join(mark.file_name())).unwrap_or_default();
    NodeHome::parse(&text).is_some_and(|home| home.is_removed())
}

/// Where a mark's lock stands.
#[derive(Debug)]
pub enum MarkState {
    /// No file names the mark: its devices are never touched.
    NoFile,
    /// Its holder lives (or a fork's copy of its descriptor does).
    Held,
    /// Its holder is gone; the lock is now this process's.
    Free(MarkFile),
}

impl MarkState {
    /// The state without the lock, for a verdict.
    pub fn view(&self) -> MarkView {
        match self {
            MarkState::NoFile => MarkView::NoFile,
            MarkState::Held => MarkView::Held,
            MarkState::Free(_) => MarkView::Free,
        }
    }
}

/// Looks once at the lock of `mark` in `dir`, taking it where it is free.
pub fn probe_mark(dir: &Path, mark: DeviceMark) -> Result<MarkState> {
    let path = dir.join(mark.file_name());
    let file = match OpenOptions::new().read(true).write(true).open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(MarkState::NoFile),
        Err(e) => {
            return Err(e).context(IoSnafu {
                op: format!("open {}", path.display()),
            });
        }
    };
    match lock(&file) {
        // A lock on a file the name no longer reaches proves nothing: another process removed
        // or replaced it between the open and the lock.
        Ok(()) if !same_file(&file, &path) => Ok(MarkState::Held),
        Ok(()) => Ok(MarkState::Free(MarkFile {
            mark,
            path,
            _file: file,
        })),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(MarkState::Held),
        Err(e) => Err(e).context(IoSnafu {
            op: format!("lock {}", path.display()),
        }),
    }
}

/// Takes a predecessor's mark at the start: its lock is looked at up to
/// [`MARK_LOCK_ATTEMPTS`] times, [`MARK_LOCK_GAP`] apart (`sleep` waits), since a fork's
/// descriptor copy may hold it a moment longer.
pub fn take_mark(
    dir: &Path,
    mark: DeviceMark,
    mut sleep: impl FnMut(Duration),
) -> Result<MarkState> {
    let mut state = probe_mark(dir, mark)?;
    for _ in 1..MARK_LOCK_ATTEMPTS {
        if !matches!(state, MarkState::Held) {
            break;
        }
        sleep(MARK_LOCK_GAP);
        state = probe_mark(dir, mark)?;
    }
    Ok(state)
}

/// What this process may do with a device of another process's mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MayDelete {
    /// The mark's holder is gone, and this process holds the mark now.
    Yes,
    /// Another process holds the mark: it lives, or it deletes the same devices. Ask again later.
    NotNow,
    /// The mark has no file: nothing tells whose its devices are, and they are never touched.
    Never,
}

/// The marks whose devices this process may delete: its own, and those of gone processes whose
/// lock it took. A device is stopped before it is deleted, and in between it looks like one that
/// was never started, which another node's sweep deletes too where the mark's lock is free. So a
/// process that has devices of a mark in hand keeps the lock until it ends.
#[derive(Debug)]
pub struct HeldMarks {
    own: DeviceMark,
    dir: PathBuf,
    held: Mutex<Vec<HeldMark>>,
}

#[derive(Debug)]
struct HeldMark {
    file: MarkFile,
    /// Devices of the mark are in this process's hands, and not only looked at by its sweep.
    kept: bool,
}

impl HeldMarks {
    /// `own` alone, the marks' files in `dir`.
    pub fn new(own: DeviceMark, dir: PathBuf) -> Self {
        HeldMarks {
            own,
            dir,
            held: Mutex::new(Vec::new()),
        }
    }

    /// This process's own mark.
    pub fn own(&self) -> DeviceMark {
        self.own
    }

    /// The marks' files.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether this process holds `mark`.
    pub fn holds(&self, mark: DeviceMark) -> bool {
        mark == self.own || self.held.lock().iter().any(|held| held.file.mark() == mark)
    }

    /// Whether devices of `mark` may be deleted here, its lock taken where it is free: until this
    /// process ends where it is to `keep` it, else until [`HeldMarks::settle`].
    pub fn may_delete(&self, mark: DeviceMark, keep: bool) -> Result<MayDelete> {
        if mark == self.own {
            return Ok(MayDelete::Yes);
        }
        // Held here is asked first and under the lock: a second look at the file from this
        // process finds the lock held.
        let mut held = self.held.lock();
        if let Some(held) = held.iter_mut().find(|held| held.file.mark() == mark) {
            held.kept |= keep;
            return Ok(MayDelete::Yes);
        }
        Ok(match take_mark(&self.dir, mark, std::thread::sleep)? {
            MarkState::NoFile => MayDelete::Never,
            MarkState::Held => MayDelete::NotNow,
            MarkState::Free(file) => {
                held.push(HeldMark { file, kept: keep });
                MayDelete::Yes
            }
        })
    }

    /// Ends a sweep: the file of each mark that no device of the host carries goes, `borne`
    /// naming those that one does (none known: no file goes), and the lock of each other mark
    /// that is not kept is free again for the node it may belong to.
    pub fn settle(&self, borne: Option<&BTreeSet<u64>>) {
        let mut held = self.held.lock();
        for mark in std::mem::take(&mut *held) {
            let is_borne = borne.is_none_or(|borne| borne.contains(&mark.file.mark().value()));
            if !is_borne {
                let _ = mark.file.remove();
            } else if mark.kept {
                held.push(mark);
            }
        }
    }
}

/// Whether `path` still names the file `file` is open on.
fn same_file(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (file.metadata(), fs::metadata(path)) {
        (Ok(held), Ok(named)) => held.dev() == named.dev() && held.ino() == named.ino(),
        _ => false,
    }
}

/// Takes `file`'s exclusive lock without waiting: nothing waits for a mark's lock.
fn lock(file: &File) -> io::Result<()> {
    rustix::fs::flock(file, FlockOperation::NonBlockingLockExclusive).map_err(io::Error::from)
}

/// A mark's state as a verdict reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkView {
    NoFile,
    Held,
    Free,
}

/// A device as the sweep reads it with `GET_DEV_INFO`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedDevice {
    pub dev_id: u32,
    pub state: u16,
    pub ublksrv_pid: i32,
    /// The word in its `ublksrv_flags`.
    pub mark: u64,
}

impl ObservedDevice {
    /// Whether the device was added and never started: dead, with no server's pid.
    pub fn unstarted(&self) -> bool {
        self.state == UBLK_S_DEV_DEAD && self.ublksrv_pid <= 0
    }
}

/// What the sweep does with one device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SweepVerdict {
    /// A started device is never the sweep's.
    Started,
    /// This process's own device.
    Own,
    /// A device of no mark (another server's) is never touched.
    Unmarked,
    /// A device whose mark has no file is never touched.
    NoMarkFile,
    /// Its mark's holder may live: look again later.
    Held,
    /// Unstarted, its mark's holder gone: delete it under the mark's lock.
    Delete,
}

/// The sweep's verdict on `device`, for this process's `own` mark and the state of the
/// device's mark.
pub fn sweep_verdict(
    device: &ObservedDevice,
    own: DeviceMark,
    mark: impl FnOnce(DeviceMark) -> MarkView,
) -> SweepVerdict {
    if !device.unstarted() {
        return SweepVerdict::Started;
    }
    let Some(theirs) = DeviceMark::new(device.mark) else {
        return SweepVerdict::Unmarked;
    };
    if theirs == own {
        return SweepVerdict::Own;
    }
    match mark(theirs) {
        MarkView::NoFile => SweepVerdict::NoMarkFile,
        MarkView::Held => SweepVerdict::Held,
        MarkView::Free => SweepVerdict::Delete,
    }
}

/// The device IDs of the host's ublk character devices, from `/sys/class/ublk-char` (or a
/// directory laid out like it), ascending.
pub fn list_devices(class_dir: &Path) -> Result<Vec<u32>> {
    let entries = match fs::read_dir(class_dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => {
            return Err(e).context(IoSnafu {
                op: format!("list {}", class_dir.display()),
            });
        }
    };
    let mut ids: Vec<u32> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("ublkc"))
                .and_then(|id| id.parse().ok())
        })
        .collect();
    ids.sort_unstable();
    Ok(ids)
}

#[cfg(test)]
#[path = "mark.test.rs"]
mod tests;

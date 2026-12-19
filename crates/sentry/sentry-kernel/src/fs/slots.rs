//! The descriptor table's side of the pages of numbers: when a table takes the pages of its
//! process's address space, when a number gets its slot (at the open of a regular file, at the 8th
//! call of a file, at the 8th write of a sink), which filesystems may serve answers, and the
//! publishing of the answers that the slots make useful.
//!
//! The table keeps, for the pages, a handle to the pages it took, the space they belong to, a
//! count of the entries they name, whether naming is off, and a count of **units** while it has no
//! pages: an open of a regular file counts [`OPEN_UNITS`], an ask [`ASK_UNITS`], and the table
//! takes the pages at [`TAKE_UNITS`]. Every change of the file at a number goes through the
//! table's store, which clears the number's slot first ([`super::fd::FdTable`]), so no slot
//! outlives its number's hold of the file.

use std::any::Any;
use std::fmt;
use std::sync::{Arc, Weak};

use super::fd::{self, FileKind, OpenFile};
use crate::context::{ThreadContext, published};
use crate::platform::{Answer, Numbers, Space, SysResult};
use crate::sys::nr;

/// The units at which a table takes the pages.
pub const TAKE_UNITS: u8 = 64;
/// The units an open of a regular file counts.
pub const OPEN_UNITS: u8 = 2;
/// The units an ask for a slot counts.
pub const ASK_UNITS: u8 = 3;
/// The call of a file (or the write of a sink) that asks first; the calls before it only count.
pub const DIRECT_ASK_AT: u8 = 8;
/// The direct count of a file whose filesystem may serve answers.
pub const DIRECT_YES: u8 = 8;
/// The direct count of a file whose filesystem never serves answers.
pub const DIRECT_NEVER: u8 = 255;

/// A weak reference of a process's address map, whose strong count says who shares it.
pub type MapRef = Weak<dyn Any + Send + Sync>;

/// What an open's naming answered under the table's lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenNaming {
    /// No slot, and nothing to publish.
    Nothing,
    /// The table may take its pages, or its recorded space changed: the slower path asks.
    Due,
    /// The table has the thread's pages; the file was not named. The thread publishes.
    Bound,
    /// The number has its slot. The thread publishes.
    Entered,
}

/// An ask for a slot: the caller's space, a weak reference of its address map taken before the
/// table's lock, the real descriptor (`None` for a sink) and the units an ask counts.
#[derive(Debug)]
pub struct Ask<'a> {
    pub space: &'a Arc<dyn Space>,
    pub map: &'a MapRef,
    pub real: Option<i32>,
    pub units: u8,
}

impl Ask<'_> {
    /// Whether the process's own hold is the only one of its map: no `vfork` child or `CLONE_VM`
    /// sharer has a table of its own in the space.
    pub fn map_alone(&self) -> bool {
        self.map.strong_count() == 1
    }
}

/// The table's record of the pages it writes, under the table's lock.
#[derive(Default)]
pub(crate) struct TableSlots {
    pub(crate) pages: Option<Arc<dyn Numbers>>,
    /// The identity of the space whose pages these are.
    pub(crate) space: usize,
    pub(crate) off: bool,
    pub(crate) units: u8,
    /// The entries the pages name.
    pub(crate) named: usize,
    /// The address map a clone shares with this table's process while the clone has a table of
    /// its own: no open names a number while another holder keeps it.
    pub(crate) sharer: Option<MapRef>,
}

impl TableSlots {
    /// An entry whose flag was set left its number: lower the count, clear the slot.
    pub(crate) fn unnamed(&mut self, n: i32) {
        self.named = self.named.saturating_sub(1);
        if let Some(pages) = &self.pages {
            pages.clear(n);
        }
    }

    /// Lets the pages of an ended space go and starts the units again.
    pub(crate) fn forget_pages(&mut self) {
        self.pages = None;
        self.space = 0;
        self.units = 0;
    }

    /// Whether a sharer of the map still holds it; forgets one that let go.
    pub(crate) fn shared(&mut self) -> bool {
        match &self.sharer {
            Some(map) if map.strong_count() > 1 => true,
            Some(_) => {
                self.sharer = None;
                false
            }
            None => false,
        }
    }
}

impl fmt::Debug for TableSlots {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TableSlots")
            .field("pages", &self.pages.is_some())
            .field("space", &self.space)
            .field("off", &self.off)
            .field("units", &self.units)
            .field("named", &self.named)
            .finish()
    }
}

/// Which regular files of a filesystem may be answered by the switcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsAnswers {
    /// Every regular file.
    Every,
    /// A regular file that seeks (`lseek(fd, 0, SEEK_CUR)` succeeds): a FUSE daemon may open a
    /// file as a stream, which the system call reads with no position.
    IfSeeks,
    /// None.
    None,
}

pub const EXT4_MAGIC: i64 = 0xEF53;
pub const TMPFS_MAGIC: i64 = 0x0102_1994;
pub const XFS_MAGIC: i64 = 0x5846_5342;
pub const BTRFS_MAGIC: i64 = 0x9123_683E;
pub const NFS_MAGIC: i64 = 0x6969;
pub const OVERLAY_MAGIC: i64 = 0x794C_7630;
pub const FUSE_MAGIC: i64 = 0x6573_5546;

/// The answers of a filesystem by its magic. The sentry alone names the filesystems; the
/// switcher's code is the same for all.
pub fn fs_answers(magic: i64) -> FsAnswers {
    match magic {
        EXT4_MAGIC | TMPFS_MAGIC | XFS_MAGIC | BTRFS_MAGIC | NFS_MAGIC | OVERLAY_MAGIC => {
            FsAnswers::Every
        }
        FUSE_MAGIC => FsAnswers::IfSeeks,
        _ => FsAnswers::None,
    }
}

/// The real descriptor of a file the switcher may answer: a regular real file (a memfd among
/// them), not `O_PATH`.
fn answerable(file: &OpenFile) -> Option<i32> {
    if matches!(file.kind, FileKind::Regular | FileKind::MemFd) && !file.is_path() {
        file.raw()
    } else {
        None
    }
}

/// Whether the host says the file's filesystem may serve answers.
fn runs_direct(ctx: &ThreadContext, file: &OpenFile, real: i32) -> bool {
    ctx.kernel.host().runs_direct(real, file.known_dev())
}

/// Steps 5 and 6 of an ask, for the number `fd` that held `file`: a weak reference of the address
/// map taken (and its strong one released at once) before the table's lock.
fn ask(ctx: &mut ThreadContext, fd: i32, file: &Arc<OpenFile>, real: Option<i32>) -> bool {
    let map: MapRef = {
        let map = ctx.process.mm.map.get();
        let any: Arc<dyn Any + Send + Sync> = map;
        Arc::downgrade(&any)
    };
    let table = fd::table(ctx);
    table.name(
        fd,
        file,
        &Ask {
            space: &ctx.space,
            map: &map,
            real,
            units: ASK_UNITS,
        },
    )
}

/// A `read`, `pread64`, `lseek` or `fstat` of number `fd`, which holds `file`, after the call's
/// own checks and before it is carried or served, so a carried call counts as a served one: the
/// thread asks for the slot when it may have the file answers and the file's direct count says
/// yes; a slot publishes the four file answers. Until the 8th call its cost is three tests and the
/// count's store.
pub fn at_file_call(ctx: &mut ThreadContext, fd: i32, file: &Arc<OpenFile>) {
    let Some(real) = answerable(file) else {
        return;
    };
    if !crate::run::may_have_file_answers(ctx) {
        return;
    }
    if !file.direct_turn(|| runs_direct(ctx, file, real)) {
        return;
    }
    if ask(ctx, fd, file, Some(real)) {
        publish_file_answers(ctx);
    }
}

/// A `write` of number `fd`, which holds a file of the sentry's `/dev/null` open for writing,
/// after the call's own checks: writes 1 to 7 count, the 8th and each later one asks for a sink;
/// a sink publishes the answer of `write`.
pub fn at_sink_write(ctx: &mut ThreadContext, fd: i32, file: &Arc<OpenFile>) {
    if !crate::run::may_have_sink_answer(ctx) || !file.writable() {
        return;
    }
    // The device takes no question of a filesystem.
    if !file.direct_turn(|| true) {
        return;
    }
    if ask(ctx, fd, file, None) {
        publish_sink_answer(ctx);
    }
}

/// The install of a file an `open`, `creat` or `openat` made: a regular real file gets its slot
/// as it gets its number, under the same lock, where the thread published the file answers and
/// the file's filesystem may serve them; any other file is installed as any file.
pub fn install_opened(
    ctx: &mut ThreadContext,
    file: Arc<OpenFile>,
    cloexec: bool,
) -> SysResult<i32> {
    let real = match answerable(&file) {
        Some(real) if crate::run::may_have_file_answers(ctx) => real,
        _ => return fd::install(ctx, file, 0, cloexec),
    };
    // Only a thread that published met a table with pages, so only it asks the filesystem
    // before the lock.
    let direct = ctx.answers.published & published::FILE_CALLS != 0
        && file.direct_now(|| runs_direct(ctx, &file, real));
    let (n, naming) = fd::install_naming(ctx, Arc::clone(&file), cloexec, real, direct)?;
    match naming {
        OpenNaming::Entered | OpenNaming::Bound => publish_file_answers(ctx),
        OpenNaming::Due => {
            if file.direct_now(|| runs_direct(ctx, &file, real)) && ask(ctx, n, &file, Some(real)) {
                publish_file_answers(ctx);
            }
        }
        OpenNaming::Nothing => {}
    }
    Ok(n)
}

/// The four file calls the switcher answers from the slots.
pub const FILE_CALLS: [u32; 4] = [nr::READ, nr::PREAD64, nr::LSEEK, nr::FSTAT];

/// Publishes the four file answers in the thread's page, for all four or none, once.
pub fn publish_file_answers(ctx: &mut ThreadContext) {
    if ctx.answers.published & published::FILE_CALLS != 0 {
        return;
    }
    let all = FILE_CALLS
        .iter()
        .all(|&c| ctx.space.publish(u64::from(c), Some(Answer::File)));
    if all {
        ctx.answers.published |= published::FILE_CALLS;
    } else {
        for c in FILE_CALLS {
            ctx.space.publish(u64::from(c), None);
        }
    }
}

/// Publishes the answer of a sink's `write` in the thread's page, once.
pub fn publish_sink_answer(ctx: &mut ThreadContext) {
    if ctx.answers.published & published::SINK_WRITE == 0
        && ctx.space.publish(u64::from(nr::WRITE), Some(Answer::File))
    {
        ctx.answers.published |= published::SINK_WRITE;
    }
}

#[cfg(test)]
#[path = "slots.test.rs"]
mod tests;

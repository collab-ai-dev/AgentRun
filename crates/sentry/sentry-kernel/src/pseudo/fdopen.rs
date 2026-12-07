//! An open of `/proc/<pid>/fd/N` whose file is a regular file or a memfd: a new real open
//! through the sentry's own `/proc/self/fd/<real>`, with its own offset, access mode and status,
//! that keeps the view mount of the file's open. A write or a truncate answers `EROFS` where that
//! mount is read-only now, so a re-open never widens past it.

use std::sync::Arc;

use crate::context::ThreadContext;
use crate::fs::FileKind;
use crate::fs::fd::{OpenFile, OpenFileInit, open_status};
use crate::fs::types::{
    O_ACCMODE, O_ASYNC, O_CLOEXEC, O_CREAT, O_DIRECTORY, O_EXCL, O_NOCTTY, O_NOFOLLOW, O_NONBLOCK,
    O_PATH, O_TRUNC,
};
use crate::io::file::FileRef;
use crate::platform::{Errno, HostFd, SysResult};

/// Opens `file` (whose real descriptor is `real`) again with `flags`.
pub fn reopen(
    ctx: &mut ThreadContext,
    file: &OpenFile,
    real: i32,
    flags: u32,
) -> SysResult<FileRef> {
    if flags & O_DIRECTORY != 0 {
        return Err(Errno::ENOTDIR);
    }
    let writes = matches!(flags & O_ACCMODE, 1 | 2) && flags & O_PATH == 0 || flags & O_TRUNC != 0;
    let mount = crate::fs::meta::mount_of(ctx, file.mount, file.path.as_deref());
    if writes && mount.as_ref().is_some_and(|m| m.read_only()) {
        return Err(Errno::EROFS);
    }
    let guest = if flags & O_PATH != 0 {
        O_PATH | O_CLOEXEC
    } else {
        flags & !(O_CREAT | O_EXCL | O_NOFOLLOW | O_NOCTTY | O_ASYNC) | O_NONBLOCK | O_CLOEXEC
    };
    let host = Arc::clone(ctx.kernel.host());
    let (fd, id) = host.reopen(real, guest)?;
    let kind = if flags & O_PATH != 0 {
        FileKind::PathOnly
    } else {
        file.kind
    };
    let again = OpenFile::new(OpenFileInit {
        kind,
        status: open_status(flags),
        real: Some(HostFd::new(fd, host)),
        path: file.path.clone(),
        mount: file.mount,
        id,
        object: file.object.clone(),
    });
    // The new file holds the mount the first one's open went through, else the caller's mount of
    // that ID.
    let live = match file.through.get() {
        Some(through) => Some(Arc::clone(through.live())),
        None => mount.map(|m| Arc::clone(&m.live)),
    };
    if let Some(live) = live {
        let opens_writing = matches!(flags & O_ACCMODE, 1 | 2) && flags & O_PATH == 0;
        let _ = again
            .through
            .set(crate::fs::view::Through::new(&live, opens_writing));
    }
    Ok(again)
}

#[cfg(test)]
#[path = "fdopen.test.rs"]
mod tests;

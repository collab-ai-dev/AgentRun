//! The console socket: the runtime sends a pseudo-terminal's master to the socket containerd
//! names, with the data `/dev/ptmx`, as runc does.

use std::io::IoSlice;
use std::mem::MaybeUninit;
use std::os::fd::BorrowedFd;
use std::path::Path;

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};

use crate::channel;
use crate::error::{Error, IoContext, refused};

/// The data that rides with the master.
pub const DATA: &[u8] = b"/dev/ptmx";

/// Sends `master` to the console socket at `path`.
pub fn send_master(path: &Path, master: BorrowedFd<'_>) -> Result<(), Error> {
    let stream = channel::connect(path)?;
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    let fds = [master];
    if !control.push(SendAncillaryMessage::ScmRights(&fds)) {
        return Err(refused("send the console: the descriptor does not fit"));
    }
    let sent = loop {
        match rustix::net::sendmsg(
            &stream,
            &[IoSlice::new(DATA)],
            &mut control,
            SendFlags::empty(),
        ) {
            Err(rustix::io::Errno::INTR) => continue,
            other => break other,
        }
    }
    .io_context(|| format!("send the console to {}", path.display()))?;
    if sent != DATA.len() {
        return Err(refused(format!(
            "send the console to {}: the message was cut",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "console.test.rs"]
pub(crate) mod tests;

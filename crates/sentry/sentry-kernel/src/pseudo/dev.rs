//! The sentry's own devices: `/dev/null`, `zero`, `full`, `random` and `urandom`. No device node
//! is ever opened.
//!
//! | Device | read | write |
//! |---|---|---|
//! | `null` | 0 | the length, reading no byte |
//! | `zero`, `full` | zeros, the whole count in 1 MiB pieces | `zero` as `null`; `full` `ENOSPC` |
//! | `random`, `urandom` | the guest's `getrandom`, the whole count in 1 MiB pieces | accepted |
//!
//! Every device seeks to 0 and answers `fsync` with `EINVAL`. `/dev/random` is ready for input and
//! never for output; an `epoll` watches a stand-in eventfd of count 1 that its file holds.

use std::sync::{Arc, OnceLock};

use crate::context::ThreadContext;
use crate::fs::types::{S_IFCHR, Stat, make_dev};
use crate::fs::{FileKind, OpenFile};
use crate::io::file::{
    Device, FileRef, POLLRDNORM, PollSource, SentryFile, SentryKind, Sink, object_as, sentry_file,
};
use crate::platform::{Errno, Host, HostFd, POLLIN, SysResult};

/// One open file's device.
#[derive(Debug)]
pub struct DevFile {
    pub device: Device,
    /// The stand-in eventfd of `/dev/random` in an `epoll`, made at the first interest.
    stand_in: OnceLock<HostFd>,
}

impl DevFile {
    pub fn new(device: Device) -> Arc<DevFile> {
        Arc::new(DevFile {
            device,
            stand_in: OnceLock::new(),
        })
    }

    /// The device's name under `/dev`.
    pub fn name(&self) -> &'static str {
        match self.device {
            Device::Null => "null",
            Device::Zero => "zero",
            Device::Full => "full",
            Device::Random => "random",
            Device::Urandom => "urandom",
        }
    }

    /// The device's minor of major 1.
    pub fn minor(&self) -> u32 {
        match self.device {
            Device::Null => 3,
            Device::Zero => 5,
            Device::Full => 7,
            Device::Random => 8,
            Device::Urandom => 9,
        }
    }
}

/// A piece of a device read: 1 MiB.
const PIECE: usize = 1 << 20;
/// A random read up to this many bytes takes them on the stack.
const SMALL_RANDOM: usize = 256;

impl SentryFile for DevFile {
    fn kind(&self) -> SentryKind {
        SentryKind::Device(self.device)
    }

    fn read(
        &self,
        ctx: &mut ThreadContext,
        _file: &OpenFile,
        sink: &mut dyn Sink,
        count: usize,
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        let n = count.min(sink.room()).min(PIECE);
        match self.device {
            Device::Null => Ok(0),
            Device::Zero | Device::Full => sink.take_zeros(n),
            Device::Random | Device::Urandom if n <= SMALL_RANDOM => {
                let mut buf = [0u8; SMALL_RANDOM];
                let got = ctx.kernel.host().io_random(&mut buf[..n])?;
                sink.take(&buf[..got])
            }
            Device::Random | Device::Urandom => {
                let mut buf = vec![0u8; n];
                let got = ctx.kernel.host().io_random(&mut buf)?;
                sink.take(&buf[..got])
            }
        }
    }

    fn write(
        &self,
        _ctx: &mut ThreadContext,
        _file: &OpenFile,
        data: &[u8],
        _offset: Option<u64>,
    ) -> SysResult<usize> {
        match self.device {
            Device::Full => Err(Errno::ENOSPC),
            _ => Ok(data.len()),
        }
    }

    fn seek(&self, _offset: i64, _whence: u32) -> SysResult<u64> {
        Ok(0)
    }

    fn ioctl(
        &self,
        _ctx: &mut ThreadContext,
        _file: &FileRef,
        request: u32,
        _arg: u64,
    ) -> SysResult<u64> {
        if request == crate::io::ioctl::FIONREAD
            && matches!(self.device, Device::Random | Device::Urandom)
        {
            return Err(Errno::EINVAL);
        }
        Err(Errno::ENOTTY)
    }

    fn poll_source(&self) -> PollSource {
        match self.device {
            Device::Random => PollSource::Always(POLLIN | POLLRDNORM),
            _ => PollSource::Always(crate::io::file::DEFAULT_POLLMASK),
        }
    }

    fn gives_splice(&self) -> bool {
        self.device != Device::Null
    }

    fn takes_splice(&self) -> bool {
        self.device != Device::Full
    }

    fn link(&self, _fd: i32) -> Vec<u8> {
        format!("/dev/{}", self.name()).into_bytes()
    }

    fn stat(&self) -> SysResult<Stat> {
        let (dev, ino) = crate::pseudo::trees::device_identity(self.name());
        Ok(Stat {
            dev,
            ino,
            nlink: 1,
            mode: S_IFCHR | 0o666,
            rdev: make_dev(1, self.minor()),
            blksize: 4096,
            ..Stat::default()
        })
    }
}

/// Opens a device: its own open file.
pub fn open(device: Device, flags: u32) -> FileRef {
    let d = DevFile::new(device);
    let path = format!("/dev/{}", d.name()).into_bytes();
    sentry_file(
        FileKind::Device,
        crate::fs::fd::open_status(flags),
        d,
        Some(Arc::from(path.as_slice())),
    )
}

/// The stand-in eventfd of a `/dev/random` file in an `epoll`: count 1, made at the first
/// interest and held by the file.
pub fn random_stand_in(host: &Arc<dyn Host>, file: &OpenFile) -> SysResult<i32> {
    let Some(d) = object_as::<DevFile>(file) else {
        return Err(Errno::EPERM);
    };
    if let Some(fd) = d.stand_in.get() {
        return Ok(fd.raw());
    }
    let raw = host.eventfd(1, false)?;
    let fd = HostFd::new(raw, Arc::clone(host));
    Ok(d.stand_in.get_or_init(|| fd).raw())
}

#[cfg(test)]
#[path = "dev.test.rs"]
mod tests;

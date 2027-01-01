//! The Linux host's I/O and network parts: the real objects of the I/O calls, the guest's I/O on
//! them, and every socket call. Every descriptor made here is close-on-exec, and every pipe,
//! eventfd, socket, accepted socket, timerfd and inotify descriptor non-blocking.

use std::os::fd::IntoRawFd;

use agentrun_sentry_kernel::io::HostIo;
use agentrun_sentry_kernel::io::ioctl::{
    DEVICE_READS, IFREQ_SIZE, SIOCATMARK, SIOCGIFCONF, SIOCGSTAMP, SIOCOUTQNSD, TIOCOUTQ,
};
use agentrun_sentry_kernel::net::{FileStat, HostNet, InMsg, OutMsg};
use agentrun_sentry_kernel::platform::{Errno, HostCore, SysResult};

use super::host::LinuxHost;
use super::sys::{self, RESOLVE_NO_MAGICLINKS, args, call, cpath, plain};

const NONBLOCK_CLOEXEC: u64 = (libc::O_NONBLOCK | libc::O_CLOEXEC) as u64;

fn opt_off(off: Option<&mut u64>) -> (u64, Option<&mut u64>) {
    match off {
        Some(o) => (o as *mut u64 as u64, Some(o)),
        None => (0, None),
    }
}

impl HostIo for LinuxHost {
    fn io_pipe(&self, packet: bool) -> SysResult<(i32, i32)> {
        HostCore::pipe2(self, packet)
    }

    fn io_eventfd(&self, initial: u32, semaphore: bool) -> SysResult<i32> {
        HostCore::eventfd(self, initial, semaphore)
    }

    #[allow(unsafe_code)]
    fn io_memfd(&self, name: &[u8], sealing: bool) -> SysResult<i32> {
        if name.len() > 249 {
            return Err(Errno::EINVAL);
        }
        let c = cpath(name)?;
        let flags = libc::MFD_CLOEXEC | if sealing { libc::MFD_ALLOW_SEALING } else { 0 };
        // SAFETY: the name is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                libc::SYS_memfd_create,
                args(&[c.as_ptr() as u64, u64::from(flags)]),
            )
        }
        .map(|f| f as i32)
    }

    #[allow(unsafe_code)]
    fn io_read(&self, fd: i32, buf: &mut [u8], offset: Option<u64>) -> SysResult<usize> {
        match offset {
            Some(o) => sys::pread(fd, buf, o),
            None => sys::read(fd, buf),
        }
    }

    #[allow(unsafe_code)]
    fn io_write(&self, fd: i32, buf: &[u8], offset: Option<u64>) -> SysResult<usize> {
        match offset {
            // SAFETY: the call reads at most `buf.len()` bytes at `buf`, borrowed for the call.
            Some(o) => unsafe {
                call(
                    libc::SYS_pwrite64,
                    args(&[fd as u64, buf.as_ptr() as u64, buf.len() as u64, o]),
                )
            }
            .map(|n| n as usize),
            None => sys::write(fd, buf),
        }
    }

    fn io_lseek(&self, fd: i32, offset: i64, whence: u32) -> SysResult<u64> {
        plain(
            libc::SYS_lseek,
            args(&[fd as u64, offset as u64, u64::from(whence)]),
        )
    }

    fn io_size(&self, fd: i32) -> SysResult<u64> {
        sys::fstat(fd).map(|s| s.st_size.max(0) as u64)
    }

    #[allow(unsafe_code)]
    fn io_fionread(&self, fd: i32) -> SysResult<i32> {
        let mut n = 0i32;
        // SAFETY: `FIONREAD` writes one `int` at `n`, borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_ioctl,
                args(&[fd as u64, sys::FIONREAD, &mut n as *mut i32 as u64]),
            )
        }?;
        Ok(n)
    }

    fn io_dup(&self, fd: i32) -> SysResult<i32> {
        sys::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0).map(|f| f as i32)
    }

    fn io_fsync(&self, fd: i32, data_only: bool) -> SysResult<()> {
        let nr = if data_only {
            libc::SYS_fdatasync
        } else {
            libc::SYS_fsync
        };
        plain(nr, args(&[fd as u64])).map(drop)
    }

    fn epoll_create(&self) -> SysResult<i32> {
        plain(libc::SYS_epoll_create1, args(&[libc::EPOLL_CLOEXEC as u64])).map(|f| f as i32)
    }

    #[allow(unsafe_code)]
    fn epoll_ctl(&self, epfd: i32, op: u32, fd: i32, events: u32, data: u64) -> SysResult<()> {
        let ev = libc::epoll_event { events, u64: data };
        // SAFETY: the event is a live `epoll_event` on this stack, borrowed for the call.
        unsafe {
            call(
                libc::SYS_epoll_ctl,
                args(&[
                    epfd as u64,
                    u64::from(op),
                    fd as u64,
                    &ev as *const libc::epoll_event as u64,
                ]),
            )
        }
        .map(drop)
    }

    fn epoll_take(&self, epfd: i32, out: &mut Vec<(u32, u64)>, max: usize) -> SysResult<usize> {
        epoll_take(epfd, out, max)
    }

    #[allow(unsafe_code)]
    fn io_splice(
        &self,
        fd_in: i32,
        off_in: Option<&mut u64>,
        fd_out: i32,
        off_out: Option<&mut u64>,
        len: usize,
        flags: u32,
    ) -> SysResult<usize> {
        let (pi, _a) = opt_off(off_in);
        let (po, _b) = opt_off(off_out);
        // SAFETY: each offset, when given, is a `u64` borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_splice,
                args(&[
                    fd_in as u64,
                    pi,
                    fd_out as u64,
                    po,
                    len as u64,
                    u64::from(flags | libc::SPLICE_F_NONBLOCK),
                ]),
            )
        }
        .map(|n| n as usize)
    }

    fn io_tee(&self, fd_in: i32, fd_out: i32, len: usize, flags: u32) -> SysResult<usize> {
        plain(
            libc::SYS_tee,
            args(&[
                fd_in as u64,
                fd_out as u64,
                len as u64,
                u64::from(flags | libc::SPLICE_F_NONBLOCK),
            ]),
        )
        .map(|n| n as usize)
    }

    #[allow(unsafe_code)]
    fn io_sendfile(
        &self,
        out_fd: i32,
        in_fd: i32,
        offset: Option<&mut u64>,
        count: usize,
    ) -> SysResult<usize> {
        let (p, _o) = opt_off(offset);
        // SAFETY: the offset, when given, is a `u64` borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_sendfile,
                args(&[out_fd as u64, in_fd as u64, p, count as u64]),
            )
        }
        .map(|n| n as usize)
    }

    #[allow(unsafe_code)]
    fn io_copy_file_range(
        &self,
        fd_in: i32,
        off_in: Option<&mut u64>,
        fd_out: i32,
        off_out: Option<&mut u64>,
        len: usize,
    ) -> SysResult<usize> {
        let (pi, _a) = opt_off(off_in);
        let (po, _b) = opt_off(off_out);
        // SAFETY: each offset, when given, is a `u64` borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_copy_file_range,
                args(&[fd_in as u64, pi, fd_out as u64, po, len as u64, 0]),
            )
        }
        .map(|n| n as usize)
    }

    fn inotify_init(&self) -> SysResult<i32> {
        plain(
            libc::SYS_inotify_init1,
            args(&[(libc::IN_CLOEXEC | libc::IN_NONBLOCK) as u64]),
        )
        .map(|f| f as i32)
    }

    #[allow(unsafe_code)]
    fn inotify_add_watch(&self, ifd: i32, target: i32, mask: u32) -> SysResult<i32> {
        let path = cpath(format!("/proc/self/fd/{target}").as_bytes())?;
        // SAFETY: the path is a NUL-terminated string borrowed for the call.
        unsafe {
            call(
                libc::SYS_inotify_add_watch,
                args(&[ifd as u64, path.as_ptr() as u64, u64::from(mask)]),
            )
        }
        .map(|w| w as i32)
    }

    fn inotify_rm_watch(&self, ifd: i32, wd: i32) -> SysResult<()> {
        plain(libc::SYS_inotify_rm_watch, args(&[ifd as u64, wd as u64])).map(drop)
    }

    fn io_random(&self, buf: &mut [u8]) -> SysResult<usize> {
        let n = buf.len().min(1 << 20);
        sys::getrandom(&mut buf[..n])
    }

    fn io_fcntl(&self, fd: i32, cmd: u32, arg: u64) -> SysResult<i64> {
        sys::fcntl(fd, cmd as i32, arg).map(|v| v as i64)
    }

    #[allow(unsafe_code)]
    fn io_setlk(&self, fd: i32, write: Option<bool>, start: u64, end: u64) -> SysResult<()> {
        let mut lock = flock(write, start, end);
        // SAFETY: the kernel reads one `struct flock` at the pointer, which is borrowed mutably
        // for the call (`F_SETLK` writes nothing back).
        unsafe {
            call(
                libc::SYS_fcntl,
                args(&[
                    fd as u64,
                    libc::F_SETLK as u64,
                    std::ptr::from_mut(&mut lock) as u64,
                ]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn io_getlk(
        &self,
        fd: i32,
        write: bool,
        start: u64,
        end: u64,
    ) -> SysResult<Option<(bool, u64, u64)>> {
        let mut lock = flock(Some(write), start, end);
        // SAFETY: the kernel reads one `struct flock` at the pointer and writes the conflict it
        // found back into it; it is borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_fcntl,
                args(&[
                    fd as u64,
                    libc::F_GETLK as u64,
                    std::ptr::from_mut(&mut lock) as u64,
                ]),
            )
        }?;
        if i32::from(lock.l_type) == libc::F_UNLCK {
            return Ok(None);
        }
        let first = lock.l_start.max(0) as u64;
        let last = match lock.l_len {
            0 => i64::MAX as u64,
            len => first.saturating_add(len.max(1) as u64 - 1),
        };
        Ok(Some((i32::from(lock.l_type) == libc::F_WRLCK, first, last)))
    }

    fn io_flock(&self, fd: i32, op: u32) -> SysResult<()> {
        plain(libc::SYS_flock, args(&[fd as u64, u64::from(op)])).map(drop)
    }

    fn io_ftruncate(&self, fd: i32, len: i64) -> SysResult<()> {
        plain(libc::SYS_ftruncate, args(&[fd as u64, len as u64])).map(drop)
    }

    fn io_fallocate(&self, fd: i32, mode: u32, offset: i64, len: i64) -> SysResult<()> {
        plain(
            libc::SYS_fallocate,
            args(&[fd as u64, u64::from(mode), offset as u64, len as u64]),
        )
        .map(drop)
    }

    fn io_fadvise(&self, fd: i32, offset: i64, len: i64, advice: u32) -> SysResult<()> {
        plain(
            libc::SYS_fadvise64,
            args(&[fd as u64, offset as u64, len as u64, u64::from(advice)]),
        )
        .map(drop)
    }

    fn io_sync_file_range(&self, fd: i32, offset: i64, nbytes: i64, flags: u32) -> SysResult<()> {
        plain(
            libc::SYS_sync_file_range,
            args(&[fd as u64, offset as u64, nbytes as u64, u64::from(flags)]),
        )
        .map(drop)
    }

    fn guest_proc(&self, name: &[u8]) -> SysResult<Vec<u8>> {
        if name.is_empty() || name.contains(&0) || name.starts_with(b"/") {
            return Err(Errno::EINVAL);
        }
        let mut path = b"/proc/".to_vec();
        path.extend_from_slice(name);
        sys::read_file(-100, &path, 1 << 20)
    }

    fn mirror_make(&self, path: &[u8], entries: Option<&[Vec<u8>]>) -> SysResult<i32> {
        if !self.maker.confined() {
            return Err(Errno::ENOENT);
        }
        super::mirror::make(self, path, entries)
    }

    fn mirror_open(&self, path: &[u8], flags: u32) -> SysResult<i32> {
        if !self.maker.confined() {
            return Err(Errno::ENOENT);
        }
        super::mirror::open_mirror(path, flags)
    }

    /// From the instance's `fdinfo`: one `inotify wd:<n> ...` line a watch.
    fn inotify_watches(&self, ifd: i32) -> Option<Vec<i32>> {
        let text =
            sys::read_file(-100, format!("/proc/self/fdinfo/{ifd}").as_bytes(), 1 << 16).ok()?;
        Some(super::mirror::watch_descriptors(&text))
    }

    fn mirror_remove(&self, path: &[u8]) {
        if self.maker.confined() {
            super::mirror::remove(self, path);
        }
    }

    fn guest_sys(
        &self,
        tree: agentrun_sentry_kernel::io::SysTree,
        path: &[u8],
    ) -> SysResult<agentrun_sentry_kernel::io::GuestSys> {
        self.sys_trees.node(tree, path)
    }

    fn sentry_thread_status(&self, host_tid: i32) -> Option<(Vec<u8>, Option<[u64; 2]>)> {
        // Through `/proc/self`, the one process directory a confined sentry's rules name.
        let own = "/proc/self/status".to_owned();
        let read = |path: String| sys::read_file(-100, path.as_bytes(), 1 << 16).ok();
        let (text, base) = match (host_tid > 0)
            .then(|| read(format!("/proc/self/task/{host_tid}/status")))
            .flatten()
        {
            Some(t) => (t, Some(super::host::switch_base(host_tid))),
            None => (read(own)?, None),
        };
        Some((text, base))
    }

    /// Through the calling sentry thread's own `/proc/self/task/<tid>/net` (the one process
    /// directory a confined sentry's rules name), never `/proc/net`; a name of anything but the
    /// alphabet of the files is none.
    fn guest_net(&self, name: &[u8]) -> SysResult<Vec<u8>> {
        if name.is_empty() || !name.iter().all(|&b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(Errno::ENOENT);
        }
        let mut path = format!("/proc/self/task/{}/net/", sys::gettid()).into_bytes();
        path.extend_from_slice(name);
        sys::read_file(-100, &path, 1 << 20)
    }

    /// The file requests of the kernel's `fileioctl`: each passes a buffer of its request's whole
    /// argument.
    #[allow(unsafe_code)]
    fn io_ioctl(&self, fd: i32, request: u32, arg: &mut [u8]) -> SysResult<i64> {
        // SAFETY: the caller sizes `arg` for the request's whole argument, which the kernel reads
        // and writes within; it is borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_ioctl,
                args(&[fd as u64, u64::from(request), arg.as_mut_ptr() as u64]),
            )
        }
        .map(|v| v as i64)
    }
}

/// The `struct flock` of the bytes `[start, end]`: `write` `None` frees them, and an `end` of
/// `i64::MAX` runs to the end of the file. The lock is always of the whole file's start.
fn flock(write: Option<bool>, start: u64, end: u64) -> libc::flock {
    libc::flock {
        l_type: match write {
            None => libc::F_UNLCK as i16,
            Some(false) => libc::F_RDLCK as i16,
            Some(true) => libc::F_WRLCK as i16,
        },
        l_whence: libc::SEEK_SET as i16,
        l_start: start as i64,
        l_len: if end >= i64::MAX as u64 {
            0
        } else {
            (end - start + 1) as i64
        },
        l_pid: 0,
    }
}

fn sockaddr_call(nr: i64, fd: i32) -> SysResult<Vec<u8>> {
    let mut addr = [0u8; 128];
    let n = sockaddr_into(nr, fd, &mut addr)?;
    Ok(addr[..n].to_vec())
}

/// `getsockname` or `getpeername` into `addr`; answers the name's length, at most 128.
#[allow(unsafe_code)]
fn sockaddr_into(nr: i64, fd: i32, addr: &mut [u8; 128]) -> SysResult<usize> {
    let mut len: u32 = addr.len() as u32;
    // SAFETY: the call writes at most `len` bytes at `addr` and the length at `len`, both
    // borrowed mutably for the call.
    unsafe {
        call(
            nr,
            args(&[
                fd as u64,
                addr.as_mut_ptr() as u64,
                &mut len as *mut u32 as u64,
            ]),
        )
    }?;
    Ok((len as usize).min(addr.len()))
}

impl HostNet for LinuxHost {
    fn ipc_memfd(&self, name: &[u8], size: u64) -> SysResult<i32> {
        let fd = self.io_memfd(name, false)?;
        if let Err(e) = plain(libc::SYS_ftruncate, args(&[fd as u64, size])) {
            let _ = sys::close(fd);
            return Err(e);
        }
        Ok(fd)
    }

    fn net_socket(&self, family: i32, ty: i32, protocol: i32) -> SysResult<i32> {
        let ty = ty | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
        plain(
            libc::SYS_socket,
            args(&[family as u64, ty as u64, protocol as u64]),
        )
        .map(|f| f as i32)
    }

    #[allow(unsafe_code)]
    fn net_socketpair(&self, family: i32, ty: i32, protocol: i32) -> SysResult<(i32, i32)> {
        let mut fds = [-1i32; 2];
        let ty = ty | libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC;
        // SAFETY: the call writes two descriptors into `fds`, borrowed mutably for the call.
        unsafe {
            call(
                libc::SYS_socketpair,
                args(&[
                    family as u64,
                    ty as u64,
                    protocol as u64,
                    fds.as_mut_ptr() as u64,
                ]),
            )
        }?;
        Ok((fds[0], fds[1]))
    }

    #[allow(unsafe_code)]
    fn net_bind(&self, fd: i32, addr: &[u8]) -> SysResult<()> {
        // SAFETY: the call reads `addr.len()` bytes at `addr`, borrowed for the call.
        unsafe {
            call(
                libc::SYS_bind,
                args(&[fd as u64, addr.as_ptr() as u64, addr.len() as u64]),
            )
        }
        .map(drop)
    }

    fn net_listen(&self, fd: i32, backlog: i32) -> SysResult<()> {
        plain(libc::SYS_listen, args(&[fd as u64, backlog as u64])).map(drop)
    }

    #[allow(unsafe_code)]
    fn net_accept(&self, fd: i32) -> SysResult<(i32, Vec<u8>)> {
        let mut addr = [0u8; 128];
        let mut len: u32 = addr.len() as u32;
        // SAFETY: the call writes at most `len` bytes at `addr` and the length at `len`.
        let s = unsafe {
            call(
                libc::SYS_accept4,
                args(&[
                    fd as u64,
                    addr.as_mut_ptr() as u64,
                    &mut len as *mut u32 as u64,
                    (libc::SOCK_NONBLOCK | libc::SOCK_CLOEXEC) as u64,
                ]),
            )
        }?;
        Ok((s as i32, addr[..(len as usize).min(addr.len())].to_vec()))
    }

    #[allow(unsafe_code)]
    fn net_connect(&self, fd: i32, addr: &[u8]) -> SysResult<()> {
        // SAFETY: the call reads `addr.len()` bytes at `addr`, borrowed for the call.
        unsafe {
            call(
                libc::SYS_connect,
                args(&[fd as u64, addr.as_ptr() as u64, addr.len() as u64]),
            )
        }
        .map(drop)
    }

    #[allow(unsafe_code)]
    fn net_sendmsg(&self, fd: i32, msg: &OutMsg<'_>) -> SysResult<usize> {
        let mut iov = libc::iovec {
            iov_base: msg.data.as_ptr() as *mut libc::c_void,
            iov_len: msg.data.len(),
        };
        let name = msg.name.unwrap_or(&[]);
        // SAFETY: an all-zero `msghdr` is a valid value of the plain C structure.
        let mut hdr: libc::msghdr = unsafe { std::mem::zeroed() };
        hdr.msg_name = if name.is_empty() {
            std::ptr::null_mut()
        } else {
            name.as_ptr() as *mut libc::c_void
        };
        hdr.msg_namelen = name.len() as u32;
        hdr.msg_iov = &mut iov;
        hdr.msg_iovlen = 1;
        hdr.msg_control = if msg.control.is_empty() {
            std::ptr::null_mut()
        } else {
            msg.control.as_ptr() as *mut libc::c_void
        };
        hdr.msg_controllen = msg.control.len() as _;
        // SAFETY: the header points to the data, the name and the control bytes, each borrowed
        // for the call and only read by a send.
        unsafe {
            call(
                libc::SYS_sendmsg,
                args(&[
                    fd as u64,
                    &hdr as *const libc::msghdr as u64,
                    (msg.flags | libc::MSG_NOSIGNAL) as u64,
                ]),
            )
        }
        .map(|n| n as usize)
    }

    #[allow(unsafe_code)]
    fn net_recvmsg(
        &self,
        fd: i32,
        len: usize,
        control: usize,
        flags: i32,
    ) -> SysResult<(usize, InMsg)> {
        let mut data = vec![0u8; len];
        let mut name = [0u8; 128];
        let mut ctl = vec![0u8; control];
        let mut iov = libc::iovec {
            iov_base: data.as_mut_ptr().cast(),
            iov_len: data.len(),
        };
        // SAFETY: an all-zero `msghdr` is a valid value of the plain C structure.
        let mut hdr: libc::msghdr = unsafe { std::mem::zeroed() };
        hdr.msg_name = name.as_mut_ptr().cast();
        hdr.msg_namelen = name.len() as u32;
        hdr.msg_iov = &mut iov;
        hdr.msg_iovlen = 1;
        if control > 0 {
            hdr.msg_control = ctl.as_mut_ptr().cast();
            hdr.msg_controllen = ctl.len() as _;
        }
        // SAFETY: the header points to buffers of the lengths it names, each borrowed mutably
        // for the call.
        let n = unsafe {
            call(
                libc::SYS_recvmsg,
                args(&[
                    fd as u64,
                    &mut hdr as *mut libc::msghdr as u64,
                    (flags | libc::MSG_CMSG_CLOEXEC) as u64,
                ]),
            )
        }? as usize;
        data.truncate(n.min(len));
        ctl.truncate((hdr.msg_controllen as usize).min(control));
        Ok((
            n,
            InMsg {
                data,
                name: name[..(hdr.msg_namelen as usize).min(name.len())].to_vec(),
                control: ctl,
                flags: hdr.msg_flags,
            },
        ))
    }

    fn net_shutdown(&self, fd: i32, how: i32) -> SysResult<()> {
        plain(libc::SYS_shutdown, args(&[fd as u64, how as u64])).map(drop)
    }

    #[allow(unsafe_code)]
    fn net_getsockopt(&self, fd: i32, level: i32, name: i32, value: &mut [u8]) -> SysResult<usize> {
        let mut len = value.len() as u32;
        // SAFETY: the call writes at most `len` bytes at `value` and the length at `len`.
        unsafe {
            call(
                libc::SYS_getsockopt,
                args(&[
                    fd as u64,
                    level as u64,
                    name as u64,
                    value.as_mut_ptr() as u64,
                    &mut len as *mut u32 as u64,
                ]),
            )
        }?;
        Ok(len as usize)
    }

    #[allow(unsafe_code)]
    fn net_setsockopt(&self, fd: i32, level: i32, name: i32, value: &[u8]) -> SysResult<()> {
        // SAFETY: the call reads `value.len()` bytes at `value`, borrowed for the call.
        unsafe {
            call(
                libc::SYS_setsockopt,
                args(&[
                    fd as u64,
                    level as u64,
                    name as u64,
                    value.as_ptr() as u64,
                    value.len() as u64,
                ]),
            )
        }
        .map(drop)
    }

    fn net_getsockname(&self, fd: i32) -> SysResult<Vec<u8>> {
        sockaddr_call(libc::SYS_getsockname, fd)
    }

    fn net_getpeername(&self, fd: i32) -> SysResult<Vec<u8>> {
        sockaddr_call(libc::SYS_getpeername, fd)
    }

    fn net_name_into(&self, fd: i32, peer: bool, out: &mut [u8; 128]) -> SysResult<usize> {
        let nr = if peer {
            libc::SYS_getpeername
        } else {
            libc::SYS_getsockname
        };
        sockaddr_into(nr, fd, out)
    }

    fn net_set_mode(&self, fd: i32, mode: u32) -> SysResult<()> {
        plain(libc::SYS_fchmod, args(&[fd as u64, u64::from(mode)])).map(drop)
    }

    /// A path the sentry bound below a held directory (`/proc/self/fd/<dir>/<name>`) is looked up
    /// in that directory, since the walk follows no magic link; any other path as it is.
    fn net_unix_key(&self, path: &[u8]) -> SysResult<(u64, u64)> {
        let flags = (libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC) as u64;
        let held = path.strip_prefix(b"/proc/self/fd/").and_then(|rest| {
            let slash = rest.iter().position(|&b| b == b'/')?;
            let dir = std::str::from_utf8(&rest[..slash])
                .ok()?
                .parse::<i32>()
                .ok()?;
            let name = &rest[slash + 1..];
            (!name.is_empty() && !name.contains(&b'/')).then_some((dir, name))
        });
        let fd = match held {
            Some((dir, name)) => sys::openat2(dir, name, flags, 0, RESOLVE_NO_MAGICLINKS)?,
            None => sys::openat2(-100, path, flags, 0, RESOLVE_NO_MAGICLINKS)?,
        };
        let st = sys::fstat(fd);
        let _ = sys::close(fd);
        st.map(|s| (s.st_dev, s.st_ino))
    }

    fn net_file_stat(&self, fd: i32) -> SysResult<FileStat> {
        sys::fstat(fd).map(|s| FileStat {
            mode: s.st_mode,
            dev: s.st_dev,
            ino: s.st_ino,
        })
    }

    fn net_set_nonblock(&self, fd: i32) -> SysResult<()> {
        let fl = sys::fcntl(fd, libc::F_GETFL, 0)?;
        sys::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK as u64).map(drop)
    }

    fn net_file_status(&self, fd: i32) -> SysResult<u32> {
        sys::fcntl(fd, libc::F_GETFL, 0).map(|fl| fl as u32)
    }

    fn net_token(&self) -> SysResult<i32> {
        self.io_memfd(b"token", false)
    }

    fn net_netns_make(&self) -> SysResult<i32> {
        self.maker.make_netns().map(IntoRawFd::into_raw_fd)
    }

    fn net_netns_socket(
        &self,
        channel: i32,
        family: i32,
        ty: i32,
        protocol: i32,
    ) -> SysResult<i32> {
        super::channel::helper_socket(channel, family, ty, protocol).map(IntoRawFd::into_raw_fd)
    }

    /// The guest's own `ioctl` into the caller's buffer ([`socket_ioctl`]).
    fn net_ioctl(&self, fd: i32, request: u32, arg: &mut [u8]) -> SysResult<()> {
        socket_ioctl(fd, request, arg)
    }

    /// `SIOCGIFCONF` ([`ifconf`]).
    fn net_ifconf(&self, fd: i32, buf: Option<&mut [u8]>) -> SysResult<usize> {
        ifconf(fd, buf)
    }
}

/// The guest's own `ioctl` of a socket into the caller's buffer, which must hold what the
/// request writes: an `int` for a count of bytes or the mark, a `timeval` for `SIOCGSTAMP`, a whole `ifreq` for a
/// device read. Any other request `ENOTTY`.
#[allow(unsafe_code)]
pub fn socket_ioctl(fd: i32, request: u32, arg: &mut [u8]) -> SysResult<()> {
    let need = socket_ioctl_size(request).ok_or(Errno::ENOTTY)?;
    if arg.len() < need {
        return Err(Errno::EINVAL);
    }
    // SAFETY: the request writes at most `need` bytes at `arg`, which holds at least that
    // many, borrowed mutably for the call.
    unsafe {
        call(
            libc::SYS_ioctl,
            args(&[fd as u64, u64::from(request), arg.as_mut_ptr() as u64]),
        )
    }
    .map(drop)
}

/// `SIOCGIFCONF` with a `struct ifconf` on this stack: the buffer's length and address, or a
/// null address to ask the length every record needs; answers the length the guest wrote.
#[allow(unsafe_code)]
pub fn ifconf(fd: i32, buf: Option<&mut [u8]>) -> SysResult<usize> {
    let (len, at) = match buf {
        Some(b) => (b.len().min(i32::MAX as usize) as u64, b.as_mut_ptr() as u64),
        None => (0, 0),
    };
    // `struct ifconf`: the `int` length, padding, the buffer's address.
    let mut conf = [len, at];
    // SAFETY: the record is 16 bytes on this stack and the buffer, when given, is borrowed
    // mutably for the call; the guest writes at most the length the record names into it.
    unsafe {
        call(
            libc::SYS_ioctl,
            args(&[fd as u64, u64::from(SIOCGIFCONF), conf.as_mut_ptr() as u64]),
        )
    }?;
    Ok((conf[0] as u32 as i32).max(0) as usize)
}

/// The bytes a socket `ioctl` the host serves writes at its argument.
pub fn socket_ioctl_size(request: u32) -> Option<usize> {
    match request {
        TIOCOUTQ | SIOCATMARK | SIOCOUTQNSD => Some(4),
        SIOCGSTAMP => Some(16),
        r if DEVICE_READS.contains(&r) => Some(IFREQ_SIZE),
        _ => None,
    }
}

/// `O_NONBLOCK | O_CLOEXEC` as an `open` flag word, for the start's own opens.
pub const fn nonblock_cloexec() -> u64 {
    NONBLOCK_CLOEXEC
}

/// The events a take holds on the stack; a larger one takes a heap buffer.
const AT_ONCE: usize = 1024;

/// Takes every ready event up to `max` in one `epoll_pwait` with no wait, so a level-triggered
/// event is not reported twice by a second call; answers the count.
#[allow(unsafe_code)]
fn epoll_take(epfd: i32, out: &mut Vec<(u32, u64)>, max: usize) -> SysResult<usize> {
    use std::mem::MaybeUninit;
    out.clear();
    let max = max.clamp(
        1,
        i32::MAX as usize / std::mem::size_of::<libc::epoll_event>(),
    );
    let mut stack = [const { MaybeUninit::<libc::epoll_event>::uninit() }; AT_ONCE];
    let mut heap: Vec<MaybeUninit<libc::epoll_event>> = Vec::new();
    let raw: &mut [MaybeUninit<libc::epoll_event>] = if max <= AT_ONCE {
        &mut stack[..max]
    } else {
        heap.resize_with(max, MaybeUninit::uninit);
        &mut heap
    };
    // SAFETY: the call writes at most `max` events into `raw`, which holds `max`, borrowed
    // mutably for the call; no signal mask is passed.
    let n = unsafe {
        call(
            libc::SYS_epoll_pwait,
            args(&[epfd as u64, raw.as_mut_ptr() as u64, max as u64, 0, 0, 8]),
        )
    }? as usize;
    out.extend(raw[..n.min(max)].iter().map(|e| {
        // SAFETY: the kernel wrote the first `n` events, and `n` is at most `max`.
        let e = unsafe { e.assume_init_read() };
        (e.events, e.u64)
    }));
    Ok(n)
}

#[cfg(test)]
#[path = "host_io.test.rs"]
mod tests;

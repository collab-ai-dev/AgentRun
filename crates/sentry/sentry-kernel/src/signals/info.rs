//! A queued signal's information, and its 128-byte forms: the siginfo a frame, a wait and a tracer
//! read, and the record of a signalfd.

use super::{SIGBUS, SIGCHLD, SIGFPE, SIGILL, SIGIO, SIGSEGV, SIGSYS, SIGTRAP};

/// `si_code`: sent by `kill`.
pub const SI_USER: i32 = 0;
/// `si_code`: sent by the kernel.
pub const SI_KERNEL: i32 = 0x80;
/// `si_code`: sent by `sigqueue`.
pub const SI_QUEUE: i32 = -1;
/// `si_code`: a POSIX timer's.
pub const SI_TIMER: i32 = -2;
/// `si_code`: a message queue's.
pub const SI_MESGQ: i32 = -3;
/// `si_code`: queued I/O.
pub const SI_SIGIO: i32 = -5;
/// `si_code`: sent by `tkill` or `tgkill`.
pub const SI_TKILL: i32 = -6;

pub const CLD_EXITED: i32 = 1;
pub const CLD_KILLED: i32 = 2;
pub const CLD_DUMPED: i32 = 3;
pub const CLD_TRAPPED: i32 = 4;
pub const CLD_STOPPED: i32 = 5;
pub const CLD_CONTINUED: i32 = 6;

/// `si_code` of a seccomp `SIGSYS`.
pub const SYS_SECCOMP: i32 = 1;
/// The architecture a seccomp `SIGSYS` names.
pub const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;

/// Mark: a process wrote the information itself; its words show as written.
pub const MARK_QUEUED: u8 = 1;
/// Mark: a tracer saw the signal at a signal-delivery stop already.
pub const MARK_TRACED: u8 = 2;
/// Mark: a POSIX timer of the process sent it.
pub const MARK_TIMER: u8 = 4;
/// Mark: a fault forced it.
pub const MARK_FORCED: u8 = 8;
/// Mark: a forced signal that the thread blocked when the fault came; it ends the process.
pub const MARK_FORCED_BLOCKED: u8 = 16;

/// The size of a siginfo and of a signalfd record.
pub const SIGINFO_SIZE: usize = 128;

/// One queued signal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SigInfo {
    pub signo: u32,
    pub errno: i32,
    pub code: i32,
    /// The sender's process, or a child's ID, or 0.
    pub pid: i32,
    /// The sender's user.
    pub uid: u32,
    /// A fault's address; a seccomp `SIGSYS`'s call address.
    pub addr: u64,
    /// A fault's trap number.
    pub trap: u32,
    /// A fault's error code.
    pub error: u64,
    /// The value of a queued signal or a timer's; a seccomp `SIGSYS`'s `nr | arch << 32`.
    pub value: u64,
    /// A child's status (`SIGCHLD`).
    pub status: i32,
    /// A timer's ID.
    pub timer: i32,
    /// A timer's overrun, set at the take.
    pub overrun: i32,
    /// An I/O event's descriptor.
    pub fd: i32,
    /// An I/O event's band.
    pub band: i64,
    /// Marks that never reach the application: [`MARK_QUEUED`], [`MARK_TRACED`], [`MARK_TIMER`],
    /// [`MARK_FORCED`], [`MARK_FORCED_BLOCKED`].
    pub marks: u8,
}

/// The form of a siginfo's fields past its first three words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// Sender: PID at 16, uid at 20, value at 24.
    Sender,
    /// A timer's: ID at 16, overrun at 20, value at 24.
    Timer,
    /// A fault's address at 16.
    Fault,
    /// A child's: PID, uid, status, user and system time.
    Child,
    /// An I/O event's band at 16 and descriptor at 24.
    Poll,
    /// A seccomp `SIGSYS`: the call address at 16, `nr | arch << 32` at 24.
    Sys,
}

fn put_i32(buf: &mut [u8], at: usize, v: i32) {
    buf[at..at + 4].copy_from_slice(&v.to_ne_bytes());
}

fn put_u64(buf: &mut [u8], at: usize, v: u64) {
    buf[at..at + 8].copy_from_slice(&v.to_ne_bytes());
}

fn get_i32(buf: &[u8], at: usize) -> i32 {
    let mut b = [0u8; 4];
    b.copy_from_slice(&buf[at..at + 4]);
    i32::from_ne_bytes(b)
}

fn get_u64(buf: &[u8], at: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[at..at + 8]);
    u64::from_ne_bytes(b)
}

const fn is_fault_signal(signo: u32) -> bool {
    matches!(signo, SIGSEGV | SIGBUS | SIGILL | SIGFPE | SIGTRAP)
}

impl SigInfo {
    /// A fault's signal.
    pub const fn fault(signo: u32, code: i32, trap: u32, addr: u64, error: u64) -> SigInfo {
        SigInfo {
            signo,
            errno: 0,
            code,
            pid: 0,
            uid: 0,
            addr,
            trap,
            error,
            value: 0,
            status: 0,
            timer: 0,
            overrun: 0,
            fd: 0,
            band: 0,
            marks: 0,
        }
    }

    /// A signal from a sender with this code, PID and uid.
    pub const fn sent(signo: u32, code: i32, pid: i32, uid: u32) -> SigInfo {
        let mut i = SigInfo::fault(signo, code, 0, 0, 0);
        i.pid = pid;
        i.uid = uid;
        i
    }

    /// A child's `SIGCHLD` (or the parent's exit signal) with its code and status.
    pub const fn child(signo: u32, code: i32, pid: i32, uid: u32, status: i32) -> SigInfo {
        let mut i = SigInfo::sent(signo, code, pid, uid);
        i.status = status;
        i
    }

    /// A kernel signal (`SI_KERNEL`) with no sender.
    pub const fn kernel(signo: u32) -> SigInfo {
        SigInfo::sent(signo, SI_KERNEL, 0, 0)
    }

    pub const fn has(&self, mark: u8) -> bool {
        self.marks & mark != 0
    }

    fn layout(&self) -> Layout {
        if self.has(MARK_TIMER) {
            return Layout::Timer;
        }
        if self.has(MARK_QUEUED) {
            return Layout::Sender;
        }
        let code = self.code;
        if code > SI_USER && code < SI_KERNEL {
            if is_fault_signal(self.signo) {
                return Layout::Fault;
            }
            if self.signo == SIGCHLD {
                return Layout::Child;
            }
            if self.signo == SIGSYS && code == SYS_SECCOMP {
                return Layout::Sys;
            }
            if self.signo == SIGIO || code <= 6 {
                return Layout::Poll;
            }
            return Layout::Sender;
        }
        if code == SI_SIGIO {
            return Layout::Poll;
        }
        Layout::Sender
    }

    /// The 128-byte siginfo, as an application reads it.
    pub fn to_bytes(&self) -> [u8; SIGINFO_SIZE] {
        let mut b = [0u8; SIGINFO_SIZE];
        put_i32(&mut b, 0, self.signo as i32);
        put_i32(&mut b, 4, self.errno);
        put_i32(&mut b, 8, self.code);
        match self.layout() {
            Layout::Sender => {
                put_i32(&mut b, 16, self.pid);
                put_i32(&mut b, 20, self.uid as i32);
                put_u64(&mut b, 24, self.value);
            }
            Layout::Timer => {
                put_i32(&mut b, 16, self.timer);
                put_i32(&mut b, 20, self.overrun);
                put_u64(&mut b, 24, self.value);
            }
            Layout::Fault => put_u64(&mut b, 16, self.addr),
            Layout::Child => {
                put_i32(&mut b, 16, self.pid);
                put_i32(&mut b, 20, self.uid as i32);
                put_i32(&mut b, 24, self.status);
            }
            Layout::Poll => {
                put_u64(&mut b, 16, self.band as u64);
                put_i32(&mut b, 24, self.fd);
            }
            Layout::Sys => {
                put_u64(&mut b, 16, self.addr);
                put_u64(&mut b, 24, self.value);
            }
        }
        b
    }

    /// The info of `rt_sigqueueinfo`: errno, code, PID, uid and value as the process wrote them,
    /// with the call's signal and the **queued** mark.
    pub fn queued(signo: u32, buf: &[u8; SIGINFO_SIZE]) -> SigInfo {
        let mut i = SigInfo::sent(
            signo,
            get_i32(buf, 8),
            get_i32(buf, 16),
            get_i32(buf, 20) as u32,
        );
        i.errno = get_i32(buf, 4);
        i.value = get_u64(buf, 24);
        i.marks = MARK_QUEUED;
        i
    }

    /// A tracer's `PTRACE_SETSIGINFO`: the signal, errno, code, then the fields of the signal's
    /// kind; never a timer's signal.
    pub fn from_tracer(buf: &[u8; SIGINFO_SIZE]) -> SigInfo {
        let mut i = SigInfo::sent(get_i32(buf, 0) as u32, get_i32(buf, 8), 0, 0);
        i.errno = get_i32(buf, 4);
        match i.layout() {
            Layout::Fault => i.addr = get_u64(buf, 16),
            Layout::Child => {
                i.pid = get_i32(buf, 16);
                i.uid = get_i32(buf, 20) as u32;
                i.status = get_i32(buf, 24);
            }
            Layout::Poll => {
                i.band = get_u64(buf, 16) as i64;
                i.fd = get_i32(buf, 24);
            }
            Layout::Sys => {
                i.addr = get_u64(buf, 16);
                i.value = get_u64(buf, 24);
            }
            Layout::Sender | Layout::Timer => {
                i.pid = get_i32(buf, 16);
                i.uid = get_i32(buf, 20) as u32;
                i.value = get_u64(buf, 24);
                // Written by a tracer: the words show as written, whatever the code.
                i.marks = MARK_QUEUED;
            }
        }
        i
    }

    /// The 128-byte record of a signalfd read.
    pub fn signalfd_record(&self) -> [u8; SIGINFO_SIZE] {
        let mut b = [0u8; SIGINFO_SIZE];
        b[0..4].copy_from_slice(&self.signo.to_ne_bytes());
        put_i32(&mut b, 4, self.errno);
        put_i32(&mut b, 8, self.code);
        match self.layout() {
            Layout::Timer => {
                put_i32(&mut b, 24, self.timer);
                put_i32(&mut b, 32, self.overrun);
                put_i32(&mut b, 44, self.value as i32);
                put_u64(&mut b, 48, self.value);
            }
            Layout::Fault => put_u64(&mut b, 72, self.addr),
            Layout::Child => {
                put_i32(&mut b, 12, self.pid);
                put_i32(&mut b, 16, self.uid as i32);
                put_i32(&mut b, 40, self.status);
            }
            Layout::Poll => {
                put_i32(&mut b, 20, self.fd);
                put_i32(&mut b, 28, self.band as i32);
            }
            Layout::Sys => {
                put_i32(&mut b, 84, self.value as u32 as i32);
                put_u64(&mut b, 88, self.addr);
                put_i32(&mut b, 96, (self.value >> 32) as u32 as i32);
            }
            Layout::Sender => {
                put_i32(&mut b, 12, self.pid);
                put_i32(&mut b, 16, self.uid as i32);
                put_i32(&mut b, 44, self.value as i32);
                put_u64(&mut b, 48, self.value);
            }
        }
        b
    }
}

# census: compare=output
# The answers of the system calls that the sentry refuses or does not list. Each line is
# "<call>: OK" for a result of 0 or more, or "<call>: <ERRNO>". Every call is made raw, by its
# x86-64 number, so no C library wrapper changes an argument, and with arguments that would change
# nothing if it succeeded: a missing name, descriptor -1, a magic number that is wrong, a time that
# no kernel takes, an empty or read-only request. The same script runs as root through
# abi-probe-root.sh; there clock_settime takes a time that is invalid, and vhangup is left out,
# since root's would hang up the terminal. A call that makes an object closes or removes it.
python3 - <<'PY'
import ctypes
import errno
import os
import socket
import struct

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
ROOT = os.geteuid() == 0
AT_FDCWD = -100


def arg(a):
    if isinstance(a, int):
        return ctypes.c_long(a)
    if isinstance(a, bytes):
        return ctypes.c_char_p(a)
    return a


def raw(nr, *args):
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(nr), *[arg(a) for a in args])
    return r, ctypes.get_errno()


def show(name, res, undo=None):
    r, e = res
    if r >= 0:
        print(f"{name}: OK", flush=True)
        if undo is not None:
            undo(r)
    else:
        print(f"{name}: {errno.errorcode.get(e, str(e))}", flush=True)


def close(fd):
    raw(3, fd)


def call(name, nr, *args, undo=None):
    show(name, raw(nr, *args), undo)


class Timespec(ctypes.Structure):
    _fields_ = [("sec", ctypes.c_long), ("nsec", ctypes.c_long)]


class Fprog(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]


# 1. Calls that act on the guest as a whole.
call("acct", 163, 0)
ts = Timespec(0, 2_000_000_000) if ROOT else Timespec(1_000_000_000, 0)
call("clock_settime", 227, 0, ctypes.byref(ts))
call("delete_module", 176, b"sentry_probe_no_module", os.O_NONBLOCK)
call("finit_module", 313, -1, b"", 0)
call("init_module", 175, 0, 0, b"")
call("ioperm", 173, 0x80, 1, 1)
call("iopl", 172, 3)
call("io_uring_setup", 425, 1, 0)
call("io_uring_enter", 426, -1, 0, 0, 0, 0, 0)
call("io_uring_register", 427, -1, 0, 0, 0)
call("kexec_file_load", 320, -1, -1, 0, 0, 0)
call("kexec_load", 246, 0, 0, 0, 0xFFFF0000)
call("lookup_dcookie", 212, 0, 0, 0)
call("pkey_alloc", 330, 0, 0)
call("pkey_free", 331, 99)
call("quotactl", 179, 0, 0, 0, 0)
call("reboot", 169, 0, 0, 0, 0)
call("rseq", 334, 0, 0, 0, 0)
call("settimeofday", 164, 0, 0)
call("swapoff", 168, b"/sentry-probe-no-file")
call("swapon", 167, b"/sentry-probe-no-file", 0)
if not ROOT:
    call("vhangup", 153)

# 2. Calls that are deprecated, never served, or open a large part of the kernel.
ustat_buf = ctypes.create_string_buffer(64)
ldt_buf = ctypes.create_string_buffer(16)
timex = ctypes.create_string_buffer(256)
call("uselib", 134, 0)
call("ustat", 136, 0, ustat_buf)
call("sysfs", 139, 3)
call("modify_ldt", 154, 0, ldt_buf, 16)
call("_sysctl", 156, 0)
call("adjtimex", 159, timex)
call("create_module", 174, 0, 0)
call("get_kernel_syms", 177, 0)
call("query_module", 178, 0, 0, 0, 0, 0)
call("nfsservctl", 180, 0, 0, 0)
call("getpmsg", 181, 0, 0, 0, 0, 0)
call("putpmsg", 182, 0, 0, 0, 0, 0)
call("afs_syscall", 183)
call("tuxcall", 184)
call("security", 185)
call("set_thread_area", 205, 0)
call("get_thread_area", 211, 0)
call("epoll_ctl_old", 214, 0, 0, 0, 0)
call("epoll_wait_old", 215, 0, 0, 0, 0)
call("remap_file_pages", 216, 0, 0, 0, 0, 0)
call("vserver", 236)
call("add_key", 248, b"user", b"sentry-probe", b"x", 1, -2)
call("request_key", 249, b"user", b"sentry-probe-none", 0, 0)
call("migrate_pages", 256, 0, 0, 0, 0)
call("vmsplice", 278, -1, 0, 0, 0)
call("move_pages", 279, 0, 0, 0, 0, 0, 0)
call("perf_event_open", 298, 0, 0, -1, -1, 0, undo=close)
call("fanotify_init", 300, 0, os.O_RDONLY, undo=close)
call("fanotify_mark", 301, -1, 1, 0x20, AT_FDCWD, b"/tmp")
handle0 = ctypes.create_string_buffer(8)
mount_id = ctypes.c_uint64(0)
call("name_to_handle_at", 303, AT_FDCWD, b"/tmp", handle0, ctypes.byref(mount_id), 0)
handle8 = ctypes.create_string_buffer(struct.pack("<Ii8x", 8, 0), 16)
call("open_by_handle_at", 304, -1, handle8, os.O_RDONLY, undo=close)
timex2 = ctypes.create_string_buffer(256)
call("clock_adjtime", 305, 0, timex2)
me = os.getpid()
call("kcmp", 312, me, me, 0, 0, 0)
call("bpf", 321, 5, 0, 0)
call("userfaultfd", 323, os.O_CLOEXEC, undo=close)
call("fspick", 433, AT_FDCWD, b"/", 0, undo=close)

# 3. Options and flags of served calls that the sentry refuses.
insn = ctypes.create_string_buffer(struct.pack("<HBBI", 0x06, 0, 0, 0x40000), 8)
prog = Fprog(1, ctypes.addressof(insn))
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1)
call("so_attach_filter", 54, s.fileno(), socket.SOL_SOCKET, 26, ctypes.byref(prog), ctypes.sizeof(prog))
call("so_attach_reuseport_cbpf", 54, s.fileno(), socket.SOL_SOCKET, 51, ctypes.byref(prog), ctypes.sizeof(prog))
s.close()
SHM_FLAGS = 0o1000 | 0o4000 | 0o600  # IPC_CREAT | SHM_HUGETLB | 0600


def shm_remove(shmid):
    raw(31, shmid, 0, 0)  # IPC_RMID


call("shmget_hugetlb", 29, 0, 2 << 20, SHM_FLAGS, undo=shm_remove)
call("shmget_hugetlb_large", 29, 0, 1 << 30, SHM_FLAGS, undo=shm_remove)
HUGE = 0x02 | 0x20 | 0x40000  # MAP_PRIVATE | MAP_ANONYMOUS | MAP_HUGETLB


def unmap(addr):
    raw(11, addr, 2 << 20)


call("mmap_hugetlb", 9, 0, 2 << 20, 3, HUGE, -1, 0, undo=unmap)
call("mmap_hugetlb_no_size", 9, 0, 2 << 20, 3, HUGE | (17 << 26), -1, 0, undo=unmap)
call("memfd_hugetlb", 319, b"sentry-probe", 4, undo=close)
PY

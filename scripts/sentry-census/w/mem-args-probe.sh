# census: compare=output
# The argument checks of the address-space calls. Each check makes one raw call with one refused or
# edge argument and prints its label, a colon and "ok" or the errno's name; no line holds an address.
#   - MAP_GROWSDOWN is refused on a file and on a shared anonymous mapping;
#   - every bit of the mapping type counts, so a type that is neither shared nor private is refused;
#   - a shared mapping of /dev/zero opened to read alone can never gain write;
#   - madvise checks its advice before it returns 0 for no length, and this guest kernel does not
#     know MADV_HWPOISON at all;
#   - PROT_GROWSDOWN takes a change down to the start of the stack's mapping, and PROT_SEM is taken;
#   - pkey_mprotect of no length returns before it reads the key;
#   - msync's flags are an int, and msync, mlock2 and mlockall refuse an unknown flag;
#   - get_mempolicy's node count rounds up to whole words, and the greatest count wraps to none.
# The script makes a directory for the scratch file and gives it to the program, then prints the
# program's exit status as its last line.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
python3 - "$d" <<'PY'
import ctypes
import errno
import os
import sys

libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long
MASK64 = (1 << 64) - 1

# x86-64 call numbers.
WRITE, CLOSE, MMAP, MPROTECT, MUNMAP = 1, 3, 9, 10, 11
MSYNC, MADVISE, MLOCKALL, GET_MEMPOLICY = 26, 28, 151, 239
OPENAT, MLOCK2, PKEY_MPROTECT = 257, 325, 329

AT_FDCWD = -100
O_RDONLY, O_RDWR, O_CREAT, O_TRUNC = 0, 0o2, 0o100, 0o1000
PROT_READ, PROT_WRITE, PROT_SEM, PROT_GROWSDOWN = 0x1, 0x2, 0x8, 0x01000000
MAP_SHARED, MAP_PRIVATE, MAP_ANONYMOUS, MAP_GROWSDOWN = 0x1, 0x2, 0x20, 0x0100
MS_SYNC = 4
MADV_HWPOISON = 100
PAGE = 4096


def arg(a):
    if isinstance(a, int):
        return ctypes.c_ulong(a & MASK64)
    return a  # bytes (a pointer to them and a NUL), a ctypes buffer or a reference


def call(nr, *args):
    """A raw call: (result, errno)."""
    ctypes.set_errno(0)
    r = libc.syscall(ctypes.c_long(nr), *[arg(a) for a in args])
    return r, ctypes.get_errno()


def name(e):
    return errno.errorcode.get(e, str(e))


def rp(res):
    r, e = res
    return "ok" if r >= 0 else name(e)


def line(label, verdict):
    print(f"{label}: {verdict}", flush=True)


def mapped(label, *args):
    """A row marked M: ok where mmap does not answer -1; a mapping that succeeds loses a page."""
    r, e = call(MMAP, *args)
    if r == -1:
        line(label, name(e))
    else:
        line(label, "ok")
        call(MUNMAP, r, PAGE)


# The scratch range of 16 pages and the file of one page.
a, e = call(MMAP, 0, 16 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0)
if a == -1:
    print("setup: mmap", name(e), flush=True)
    sys.exit(1)
path = (sys.argv[1] + "/file").encode()
fd, e = call(OPENAT, AT_FDCWD, path, O_RDWR | O_CREAT | O_TRUNC, 0o644)
if fd < 0:
    print("setup: openat", name(e), flush=True)
    sys.exit(1)
call(WRITE, fd, ctypes.create_string_buffer(PAGE), PAGE)

mapped("mmap MAP_GROWSDOWN of a file", 0, PAGE, PROT_READ, MAP_PRIVATE | MAP_GROWSDOWN, fd, 0)
mapped("mmap MAP_GROWSDOWN shared anonymous", 0, PAGE, PROT_READ | PROT_WRITE,
       MAP_SHARED | MAP_ANONYMOUS | MAP_GROWSDOWN, -1, 0)
mapped("mmap with bad MAP_TYPE bits", 0, PAGE, PROT_READ, MAP_ANONYMOUS | 0x4, -1, 0)

# A shared mapping of a device opened to read: mprotect may not add write.
label = "mmap of read-only /dev/zero then mprotect PROT_WRITE"
zf, e = call(OPENAT, AT_FDCWD, b"/dev/zero", O_RDONLY)
if zf < 0:
    line(label, name(e))
else:
    m, e = call(MMAP, 0, PAGE, PROT_READ, MAP_SHARED, zf, 0)
    if m == -1:
        line(label, name(e))
    else:
        line(label, rp(call(MPROTECT, m, PAGE, PROT_READ | PROT_WRITE)))
        call(MUNMAP, m, PAGE)
    call(CLOSE, zf)

line("madvise of a zero length with a bad advice", rp(call(MADVISE, a, 0, 9999)))
line("madvise MADV_HWPOISON without privilege", rp(call(MADVISE, a, PAGE, MADV_HWPOISON)))
line("madvise MADV_HWPOISON of a zero length", rp(call(MADVISE, a, 0, MADV_HWPOISON)))

# The top page of the main thread's stack, with the protection it has.
label = "mprotect PROT_GROWSDOWN on the stack"
end = None
with open("/proc/self/maps") as maps:
    for entry in maps:
        if entry.rstrip("\n").endswith("[stack]"):
            end = int(entry.split()[0].split("-")[1], 16)
            break
if end is None:
    line(label, "no-stack")
else:
    line(label, rp(call(MPROTECT, end - PAGE, PAGE, PROT_READ | PROT_WRITE | PROT_GROWSDOWN)))

line("mprotect PROT_SEM", rp(call(MPROTECT, a, PAGE, PROT_READ | PROT_WRITE | PROT_SEM)))
line("pkey_mprotect of a zero length, unallocated key", rp(call(PKEY_MPROTECT, a, 0, PROT_READ, 5)))
line("msync MS_SYNC with a high bit in flags", rp(call(MSYNC, a, PAGE, MS_SYNC + (1 << 32))))
line("msync with an invalid flag", rp(call(MSYNC, a, PAGE, 0x8)))
line("mlock2 with an invalid flag", rp(call(MLOCK2, a, PAGE, 0x8)))
line("mlockall with an invalid flag", rp(call(MLOCKALL, 0x8)))

policy = ctypes.c_int(0)
mask = ctypes.create_string_buffer(64)
line("get_mempolicy with an overflowing maxnode",
     rp(call(GET_MEMPOLICY, ctypes.byref(policy), mask, MASK64, 0, 0)))

call(MUNMAP, a, 16 * PAGE)
call(CLOSE, fd)
sys.exit(0)
PY
echo "rc=$?"

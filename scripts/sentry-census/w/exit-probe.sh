# census: user=root compare=output
# What a parent sees of a child that ended, as the kernel leaves it before the parent hears of the
# end: the child drops its working directory, root and descriptors first. For a child whose working
# directory, then whose root and working directory, is a fresh tmpfs: the zombie's state, its cwd,
# root and exe links and its descriptors in /proc, and an unmount of the tmpfs right after the wait.
# Then 200 rounds of a child that held the tmpfs as its working directory, each unmounted right after
# the wait: how many found it busy. One Python process in the run's own mount namespace; the mount
# point has a fixed name, and a round before leaves nothing that this run does not clear first.
python3 - <<'PY'
import ctypes, errno, os, time

libc = ctypes.CDLL(None, use_errno=True)
libc.mount.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_void_p]
libc.umount2.argtypes = [ctypes.c_char_p, ctypes.c_int]
MNT_DETACH = 2
d = "/tmp/exit-probe-pid"
db = d.encode()


def err():
    e = ctypes.get_errno()
    return errno.errorcode.get(e, str(e))


def mount():
    return "ok" if libc.mount(b"none", db, b"tmpfs", 0, None) == 0 else err()


def umount():
    return "ok" if libc.umount2(db, 0) == 0 else err()


def val(call):
    try:
        return call()
    except OSError as e:
        return errno.errorcode.get(e.errno, str(e.errno))


def state(pid):
    try:
        with open(f"/proc/{pid}/stat", "rb") as f:
            return f.read().rsplit(b") ", 1)[1].split()[0].decode()
    except OSError as e:
        return errno.errorcode.get(e.errno, str(e.errno))


while libc.umount2(db, MNT_DETACH) == 0:
    pass
try:
    os.rmdir(d)
except OSError:
    pass
os.mkdir(d)

for kind in ("cwd", "chroot"):
    print(f"mount {kind} {mount()}", flush=True)
    r, w = os.pipe()
    pid = os.fork()
    if pid == 0:
        try:
            os.close(r)
            os.chdir(d)
            if kind == "chroot":
                os.chroot(d)
            os.open(".", os.O_RDONLY)
        finally:
            os._exit(0)
    os.close(w)
    while os.read(r, 1):
        pass
    os.close(r)
    s = state(pid)
    for _ in range(200):
        if s == "Z":
            break
        time.sleep(0.01)
        s = state(pid)
    print(f"{kind} zombie state {s}", flush=True)
    p = f"/proc/{pid}"
    for link in ("cwd", "root", "exe"):
        t = val(lambda: "-> " + os.readlink(f"{p}/{link}"))
        print(f"{kind} zombie {link} {t}", flush=True)
    print(f"{kind} zombie fds {val(lambda: len(os.listdir(p + '/fd')))}", flush=True)
    os.waitpid(pid, 0)
    print(f"{kind} umount after wait {umount()}", flush=True)

busy = 0
for i in range(200):
    if libc.mount(b"none", db, b"tmpfs", 0, None) != 0:
        print(f"mount failed at {i}", flush=True)
        break
    pid = os.fork()
    if pid == 0:
        try:
            os.chdir(d)
        finally:
            os._exit(0)
    os.waitpid(pid, 0)
    if libc.umount2(db, 0) != 0:
        busy += 1
        while libc.umount2(db, 0) != 0:
            time.sleep(0.001)
os.rmdir(d)
print(f"umount right after the wait: busy {busy} of 200", flush=True)
PY

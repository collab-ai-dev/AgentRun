# census: user=root compare=output
# What a parent sees of a child that ended, as the kernel leaves it: the child drops its working
# directory, root, descriptors, memory and namespaces before its parent can hear of the end. So a
# zombie's places in /proc answer as nothing (cwd, root, exe and namespace links ENOENT, no
# descriptors, no command line), and the tmpfs that held the child's working directory, a
# descriptor, a mapping, an exec'd program's directory or a second thread's directory unmounts at
# once (no EBUSY) right after the wait, and even before it while the child is a zombie. The mounts
# are made in a mount namespace of the probe's own. No line holds a pid, an inode or a time.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
python3 - "$d" <<'PY'
import ctypes, errno, mmap, os, sys, threading, time

d = sys.argv[1]
libc = ctypes.CDLL(None, use_errno=True)
libc.mount.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_void_p]
libc.umount2.argtypes = [ctypes.c_char_p, ctypes.c_int]


def val(call, *args):
    try:
        return call(*args)
    except OSError as e:
        return errno.errorcode[e.errno]


def read(path):
    with open(path, "rb") as f:
        return f.read()


def zombie(body):
    """A child that runs body and ends; returned once it is a zombie, not yet waited for."""
    pid = os.fork()
    if pid == 0:
        try:
            body()
        finally:
            os._exit(7)
    os.waitid(os.P_PID, pid, os.WEXITED | os.WNOWAIT)
    return pid


print("== a child that ended and was not waited for")
pid = zombie(lambda: os.chdir(d))
p = f"/proc/{pid}"
print("its state:", val(lambda: read(p + "/stat").rsplit(b")", 1)[1].split()[0].decode()),
      "| status says:", val(lambda: [l for l in read(p + "/status").decode().splitlines() if l.startswith("State:")]))
for link in ("cwd", "root", "exe", "ns/mnt", "ns/net", "ns/uts", "ns/ipc"):
    print(f"readlink {link}: {val(lambda: os.readlink(p + '/' + link) and 'a target')}")
print("listing cwd/:", val(lambda: len(os.listdir(p + "/cwd/"))), "| root/:", val(lambda: len(os.listdir(p + "/root/"))))
print("descriptors:", val(lambda: len(os.listdir(p + "/fd"))), "| their records:", val(lambda: len(os.listdir(p + "/fdinfo"))),
      "| threads:", val(lambda: len(os.listdir(p + "/task"))))
for name in ("cmdline", "environ", "maps", "mounts", "mountinfo"):
    print(f"{name}: {val(lambda: '%d bytes' % len(read(p + '/' + name)))}")
print("the wait's status:", os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]), "| /proc after it:", val(lambda: os.stat(p) and "still there"))

print("== the unmount of the tmpfs a child held, right after the wait")
os.unshare(os.CLONE_NEWNS)
if libc.mount(None, b"/", None, 16384 + 262144, None) != 0:
    sys.exit("a private root: " + errno.errorcode[ctypes.get_errno()])
m = d + "/m"
os.mkdir(m)


def held_map():
    fd = os.open(m + "/f", os.O_CREAT | os.O_RDWR, 0o600)
    os.ftruncate(fd, 4096)
    held_map.keep = mmap.mmap(fd, 4096)
    held_map.keep.write(b"x")
    os.close(fd)


def held_thread():
    os.chdir(m)
    threading.Thread(target=time.sleep, args=(30,), daemon=True).start()


CASES = (("its cwd", lambda: os.chdir(m)),
         ("a descriptor", lambda: os.open(m + "/f", os.O_CREAT | os.O_RDWR, 0o600)),
         ("a mapping", held_map),
         ("the cwd of a program it exec'd", lambda: os.chdir(m) or os.execv("/bin/true", ["true"])),
         ("the cwd of its two threads", held_thread))
for label, body in CASES:
    for when in ("after the wait", "while it is a zombie"):
        busy, first = 0, ""
        for _ in range(40):
            if libc.mount(b"census", m.encode(), b"tmpfs", 0, None) != 0:
                sys.exit("mount: " + errno.errorcode[ctypes.get_errno()])
            pid = zombie(body)
            if when == "after the wait":
                os.waitpid(pid, 0)
            if libc.umount2(m.encode(), 0) != 0:
                busy += 1
                first = first or errno.errorcode[ctypes.get_errno()]
                libc.umount2(m.encode(), 2)
            if when != "after the wait":
                os.waitpid(pid, 0)
        print(f"a tmpfs that held {label}, unmounted {when}, 40 rounds: {busy} failed{', the first with ' + first if first else ''}")
PY
echo "rc=$?"

# census: compare=output
# Path edges that the test suites of PHP and Node.js met. A trailing slash on a file, on a link to a
# file, on a dangling link and on a link to a directory, through every call that takes a path; a
# working directory that was removed (getcwd, a listing, creates, its /proc link, a program started
# in it); a Unix socket path of all 108 bytes, absolute and relative, and one byte more; a
# recursive mkdir through `..` by coreutils, Python and Node.js. Each line is an errno name, a
# verdict or a listing relative to the workload's own directory.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
python3 - "$d" <<'PY'
import ctypes, errno, os, socket, stat, subprocess, sys

d = sys.argv[1]
libc = ctypes.CDLL(None, use_errno=True)
libc.access.argtypes = [ctypes.c_char_p, ctypes.c_int]
for call in (libc.bind, libc.connect):
    call.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_uint]
libc.getsockname.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p]


def rp(call, *args):
    try:
        call(*args)
        return "ok"
    except OSError as e:
        return errno.errorcode[e.errno] if e.errno else "refused"


def val(call, *args, **kw):
    try:
        return call(*args, **kw)
    except OSError as e:
        return errno.errorcode[e.errno] if e.errno else "refused"


def c_rp(r):
    return "ok" if r == 0 else errno.errorcode[ctypes.get_errno()]


def sun(path):
    """A sockaddr_un of exactly the path's bytes, with no end byte when the path fills it."""
    raw = ctypes.create_string_buffer(2 + len(path))
    raw[0:2] = socket.AF_UNIX.to_bytes(2, "little")
    raw[2:] = path
    return raw


def name_of(fd, path):
    buf, length = ctypes.create_string_buffer(128), ctypes.c_uint(128)
    if libc.getsockname(fd, buf, ctypes.byref(length)) != 0:
        return errno.errorcode[ctypes.get_errno()]
    return buf.raw[2:length.value].rstrip(b"\0") == path


def opened(p, flags):
    os.close(os.open(p, flags, 0o644))


os.chdir(d)
with open("f", "w") as f:
    f.write("data\n")
os.mkdir("dir")
os.symlink("f", "l")
os.symlink("missing", "dl")
os.symlink("dir", "ld")
print("== a trailing slash")
for name in ("f", "l", "dl", "ld"):
    p = name + "/"
    keep = 0o755 if name == "ld" else 0o644
    print(f"{p} stat {rp(os.stat, p)}, lstat {rp(os.lstat, p)}, access {c_rp(libc.access(p.encode(), 0))}, "
          f"open {rp(opened, p, os.O_RDONLY)}, create {rp(opened, p, os.O_CREAT | os.O_WRONLY)}, "
          f"O_DIRECTORY {rp(opened, p, os.O_RDONLY | os.O_DIRECTORY)}, readlink {rp(os.readlink, p)}")
    print(f"{p} mkdir {rp(os.mkdir, p)}, rmdir {rp(os.rmdir, p)}, unlink {rp(os.unlink, p)}, "
          f"rename {rp(os.rename, p, 'x')}, link {rp(os.link, p, 'x')}, chmod {rp(os.chmod, p, keep)}, "
          f"truncate {rp(os.truncate, p, 5)}, utime {rp(os.utime, p)}")
print(f"f to g/: rename {rp(os.rename, 'f', 'g/')}, link {rp(os.link, 'f', 'g/')}, symlink {rp(os.symlink, 'f', 'g/')}")
print("left:", sorted(os.listdir(".")), open("f").read() == "data\n")

print("== a working directory that was removed")
os.mkdir(d + "/gone")
os.chdir(d + "/gone")
os.rmdir(d + "/gone")
print(f"getcwd {rp(os.getcwd)}, listing {val(os.listdir, '.')}, links {val(lambda: os.stat('.').st_nlink)}, "
      f"create {rp(opened, 'x', os.O_CREAT | os.O_WRONLY)}, mkdir {rp(os.mkdir, 'x')}, stat .. {rp(os.stat, '..')}")
print("its /proc link ends in (deleted):", os.readlink("/proc/self/cwd").endswith(" (deleted)"))
for argv in (["/bin/pwd"], ["sh", "-c", "pwd -P"], ["node", "-e", "try { process.cwd() } catch (e) { console.log(e.code) }"]):
    r = val(subprocess.run, argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    print(f"{argv[0]} started in it:", r if isinstance(r, str) else f"status {r.returncode}, prints {r.stdout.decode().strip()!r}")
os.chdir("..")
print("back to the parent:", os.getcwd() == d)

print("== a Unix socket path of 108 bytes")
for label, path in (("relative", b"s" * 108), ("absolute", d.encode() + b"/" + b"a" * (107 - len(d.encode()))),
                    ("one byte more", b"b" * 109)):
    with socket.socket(socket.AF_UNIX) as s, socket.socket(socket.AF_UNIX) as c:
        a = sun(path)
        r = c_rp(libc.bind(s.fileno(), a, len(a)))
        if r == "ok":
            s.listen(1)
        print(f"{label}, {len(path)} bytes: bind {r}, a socket {val(lambda: stat.S_ISSOCK(os.lstat(path).st_mode))}, "
              f"connect {c_rp(libc.connect(c.fileno(), a, len(a)))}, its name {name_of(s.fileno(), path)}")

print("== a recursive mkdir through ..")
for tool, argv in (("mkdir -p", ["mkdir", "-p", "a/../b/c", "m/n/../../o", "p/../p/q"]),
                   ("python", [sys.executable, "-c", "import os; [os.makedirs(p) for p in ('a/../b/c', 'm/n/../../o', 'p/../p/q')]"]),
                   ("node", ["node", "-e", "for (const p of ['a/../b/c', 'm/n/../../o', 'p/../p/q']) require('fs').mkdirSync(p, {recursive: true})"])):
    top = f"{d}/mk-{tool.split()[0]}"
    os.mkdir(top)
    r = val(subprocess.run, argv, cwd=top, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    made = sorted(os.path.relpath(w, top) for w, _, _ in os.walk(top) if w != top)
    print(f"{tool}: status {r if isinstance(r, str) else r.returncode}, made {made}")
PY
echo "rc=$?"

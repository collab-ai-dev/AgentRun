# census: compare=output
# Names that are not UTF-8 (lone and cut bytes, an encoded surrogate, an overlong slash, a code
# point past U+10FFFF), and valid names of the range U+10FF80..U+10FFFF that a sentry may use to
# escape such bytes, next to the lone bytes 0x80 and 0xff that would escape to them: each name is
# made, listed, renamed, linked and linked to, a working directory, a /proc link and a mapping's
# path in /proc/self/maps (a newline shown as \012), and a Unix socket; every name keeps its own
# file. Names print as Python bytes literals, so every line is ASCII and no path is shown.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
python3 - "$d" <<'PY'
import errno, mmap, os, socket, stat, sys

d = os.fsencode(sys.argv[1])
NAMES = [b"\xff", b"\x80", b"\xff\xfe", b"a\x80b", b"\xc3", b"\xed\xa0\x80", b"\xc0\xaf", b"\xf4\x90\x80\x80",
         b"\xf4\x8f\xbe\x80", b"\xf4\x8f\xbf\xbf", b"\xe2\x82\xac", b"new\nline"]


def step(call):
    try:
        return call()
    except OSError as e:
        return errno.errorcode[e.errno]


def made(p, n):
    fd = os.open(p, os.O_CREAT | os.O_EXCL | os.O_RDWR, 0o644)
    os.write(fd, n + b"\n")
    proc = os.readlink(b"/proc/self/fd/%d" % fd) == p
    with mmap.mmap(fd, 0, prot=mmap.PROT_READ):
        with open("/proc/self/maps", "rb") as f:
            maps = any(line.endswith(p.replace(b"\n", b"\\012")) for line in f.read().split(b"\n"))
    os.close(fd)
    return f"ok, /proc/self/fd {proc}, maps {maps}"


def cwd(p):
    os.mkdir(p)
    os.chdir(p)
    try:
        return os.getcwdb() == p and os.readlink(b"/proc/self/cwd") == p
    finally:
        os.chdir(d)


def sock(p):
    with socket.socket(socket.AF_UNIX) as s, socket.socket(socket.AF_UNIX) as c:
        s.bind(p)
        s.listen(1)
        c.connect(p)
        return stat.S_ISSOCK(os.lstat(p).st_mode) and s.getsockname() == os.fsdecode(p)


for n in NAMES:
    p = d + b"/" + n
    print(repr(n), "made:", step(lambda: made(p, n)), "| listed:", n in os.listdir(d))
    print(repr(n), "renamed:", step(lambda: os.rename(p, p + b".r") or ((n + b".r") in os.listdir(d) and n not in os.listdir(d))),
          "| linked:", step(lambda: os.link(p + b".r", p + b".l") or os.stat(p + b".l").st_nlink == 2),
          "| a link to it:", step(lambda: os.symlink(n + b".r", p + b".s") or os.readlink(p + b".s") == n + b".r"))
    print(repr(n), "a working directory:", step(lambda: cwd(p + b".d")), "| a Unix socket:", step(lambda: sock(p + b".k")))
names = os.listdir(d)
print("entries:", len(names), "| each name keeps its own file:",
      all(open(d + b"/" + n + b".s", "rb").read() == n + b"\n" for n in NAMES))
PY
echo "rc=$?"
echo "== the renamed names as ls -b shows them"
cd "$d" && ls -b | grep '\.r$'

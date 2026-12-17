# census: compare=output
# A lazy unmount of a tmpfs that a shell's working directory and two of its descriptors (a directory
# and a file) hold, in a user and mount namespace of the caller's own: what the links of /proc read
# after it, what a walk below and above them reaches, that the tree still takes a new file, and that
# a bind from and an unmount of such a descriptor's link answer EINVAL. No line shows a path of the
# workload's directory.
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
mkdir "$d/m" "$d/b"
cat > "$d/in.sh" <<'SH'
m=$1/m
mount -t tmpfs census "$m" && mkdir "$m/sub" && echo data > "$m/f" && echo deep > "$m/sub/g" || exit 1
cd "$m" && exec 8<"$m/sub" 9<"$m/f"
umount -l "$m"
echo "umount -l of the tmpfs: rc=$?; the mount point now holds $(ls -A "$m" | wc -l) names"
echo "readlink of cwd: $(readlink /proc/self/cwd), of fd 8: $(readlink /proc/self/fd/8), of fd 9: $(readlink /proc/self/fd/9)"
echo "ls of the cwd: $(ls -A | tr '\n' ' ')| of fd 8/: $(ls -A /proc/self/fd/8/ | tr '\n' ' ')| of fd 8/..: $(ls -A /proc/self/fd/8/.. | tr '\n' ' ')"
echo "reads: $(cat sub/g /proc/self/fd/8/g /proc/self/fd/8/../f /proc/self/fd/9 - <&9 2>&1 | tr '\n' ' ')"
echo new > n && echo "a file made in the cwd, read through fd 8/..: $(cat /proc/self/fd/8/../n)"
python3 - "$1/b" <<'PY'
import ctypes, errno, os, sys
libc = ctypes.CDLL(None, use_errno=True)
libc.mount.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_void_p]
libc.umount2.argtypes = [ctypes.c_char_p, ctypes.c_int]
rp = lambda r: "ok" if r == 0 else errno.errorcode[ctypes.get_errno()]
print("a bind of fd 8's link:", rp(libc.mount(b"/proc/self/fd/8", sys.argv[1].encode(), None, 4096, None)))
print("an unmount of fd 8's link:", rp(libc.umount2(b"/proc/self/fd/8", 0)))
try:
    os.getcwd()
    print("getcwd: ok")
except OSError as e:
    print("getcwd:", errno.errorcode[e.errno])
print("stat of fd 8's link with a trailing slash: a directory", os.path.isdir("/proc/self/fd/8/"))
PY
SH
unshare -U -r -m bash "$d/in.sh" "$d"
echo "rc=$?"

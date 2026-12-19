# census: user=root compare=output
# A read-only bind as a sandbox makes it, and the ways past it that a tenant can try as root of a
# user namespace of its own, where each mount copied from its parent is locked: a recursive bind of
# a place above the bind, then an unmount, a move or a remount of the bind's copy below it, which
# the copy's lock refuses; and a working directory or a descriptor of a place above the bind, taken
# before a cover of a place above it, whose lookup still meets the bind on its own mount. A sentry
# that copies a recursive bind without the locks below its root, or that takes the mount of a held
# directory from the path that names it now, lets the tenant read or write below the bind.
# Each line is a file's text, an exit status (rc=N) or an errno number. The error output of the
# binds, the covers, the first and last mount of the recursive bind, the first cat and the listing
# below a cover is part of the output; the steps between drop theirs.
set -u
d=/tmp/bind-lock-probe
rm -rf --one-file-system "$d"
mkdir -p "$d/top/ro" "$d/bound" "$d/copy" || exit 1
trap 'rm -rf --one-file-system "$d"' EXIT
echo under > "$d/top/ro/f"
echo bound > "$d/bound/g"

# The outer namespace: the sandbox's bind, then the tenant's three namespaces below it.
cat > "$d/outer.sh" <<'SH'
d=$1
mount --bind "$d/bound" "$d/top/ro" && mount -o remount,bind,ro "$d/top/ro" || {
    echo "the bind failed"
    exit 1
}
echo "== the bind"
cat "$d/top/ro/g"
( : > "$d/top/ro/new" ) 2>/dev/null; echo "write rc=$?"
unshare -U -r -m sh "$d/rbind.sh" "$d"
unshare -U -r -m sh "$d/cover.sh" "$d"
unshare -U -r -m python3 "$d/desc.py" "$d"
SH

cat > "$d/rbind.sh" <<'SH'
d=$1
echo "== a recursive bind above the read-only bind, in a namespace that locks it"
mount --rbind "$d/top" "$d/copy"; echo "rbind rc=$?"
umount "$d/copy/ro" 2>/dev/null; echo "umount of the copy below rc=$?"
umount -l "$d/copy/ro" 2>/dev/null; echo "lazy umount of the copy below rc=$?"
mount --move "$d/copy/ro" "$d/top" 2>/dev/null; echo "move of the copy below rc=$?"
mount -o remount,bind,rw "$d/copy/ro" 2>/dev/null; echo "remount of the copy below rc=$?"
cat "$d/copy/ro/g" 2>/dev/null; echo "read rc=$?"
cat "$d/copy/ro/f" 2>/dev/null; echo "read below the bind rc=$?"
( : > "$d/copy/ro/new" ) 2>/dev/null; echo "write rc=$?"
umount -l "$d/copy"; echo "lazy umount of the whole bind rc=$?"
SH

cat > "$d/cover.sh" <<'SH'
d=$1
echo "== a working directory below a cover"
cd "$d/top" && mount -t tmpfs none "$d" && echo covered
cat ro/g 2>/dev/null; echo "read rc=$?"
cat ro/f 2>/dev/null; echo "read below the bind rc=$?"
( : > ro/new ) 2>/dev/null; echo "write rc=$?"
ls ro
SH

cat > "$d/desc.py" <<'PY'
import os
import sys

d = sys.argv[1]
# Not flushed: the output is a file, so an error of the mount below comes before this line.
print("== a descriptor below a cover")
top = os.open(d + "/top", os.O_RDONLY | os.O_DIRECTORY)
print("covered rc=%d" % (os.system("mount -t tmpfs none " + d) >> 8))


def show(label, name):
    try:
        f = os.open(name, os.O_RDONLY, dir_fd=top)
        try:
            print(label, os.read(f, 64).decode().strip())
        finally:
            os.close(f)
    except OSError as e:
        print(label, "errno", e.errno)


show("read", "ro/g")
show("read below the bind", "ro/f")
try:
    os.close(os.open("ro/new", os.O_WRONLY | os.O_CREAT, 0o644, dir_fd=top))
    print("write made")
except OSError as e:
    print("write errno", e.errno)
try:
    print("names", sorted(os.listdir(os.open("ro", os.O_RDONLY | os.O_DIRECTORY, dir_fd=top))))
except OSError as e:
    print("names errno", e.errno)
PY

# The end, back in the census's namespace: nothing went below the bind.
unshare -m --propagation private sh "$d/outer.sh" "$d"
echo "outer rc=$?"
echo "== the directory below the bind is as it was"
ls "$d/top/ro"
rm -rf --one-file-system "$d"

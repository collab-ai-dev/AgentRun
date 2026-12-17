# census: compare=output
# A `..` after a link of /proc (a descriptor's or the working directory's) goes where the kernel's
# walk goes and never leaves the caller's view: from the root of a tmpfs, from the root of a bind of
# a subdirectory (also after a rename of the bind's source), and from a lazily unmounted tmpfs,
# whose root is the floor. Run as the user in a user and mount namespace of its own. Each line lists
# what the path reaches (names relative to the workload's own directory).
d=$(mktemp -d) || exit 1
trap 'rm -rf "$d"' EXIT
mkdir -p "$d/src/sub/deep" "$d/bnd" "$d/mnt" "$d/lz"
touch "$d/src/top" "$d/src/sub/below"
cat > "$d/in.sh" <<'SH'
d=$1
show() { printf '%s: ' "$1"; ls -A "$2" 2>/dev/null | tr '\n' ' '; echo "rc=${PIPESTATUS[0]}"; }
mount -t tmpfs census "$d/mnt" && mkdir "$d/mnt/a" && touch "$d/mnt/in-tmpfs" || exit 1
mount --bind "$d/src/sub" "$d/bnd" || exit 1
exec 7<"$d/mnt" 8<"$d/bnd"
show "a tmpfs root, fd/N/.." /proc/self/fd/7/..
show "a tmpfs root, fd/N/a/../.." /proc/self/fd/7/a/../..
(cd "$d/mnt/a" && show "a tmpfs subdirectory, cwd/../.." /proc/self/cwd/../..)
show "a bind of a subdirectory, fd/N" /proc/self/fd/8
show "a bind of a subdirectory, fd/N/.." /proc/self/fd/8/..
show "a bind of a subdirectory, fd/N/deep/../.." /proc/self/fd/8/deep/../..
mv "$d/src" "$d/moved"
show "the bind after a rename of its source, fd/N/.." /proc/self/fd/8/..
(cd "$d/bnd" && show "the bind after a rename of its source, cwd/.." /proc/self/cwd/..)
mount -t tmpfs census "$d/lz" && mkdir "$d/lz/sub" && touch "$d/lz/top" "$d/lz/sub/g" || exit 1
exec 9<"$d/lz/sub"
umount -l "$d/lz" || exit 1
show "a lazily unmounted tmpfs, fd/N/.." /proc/self/fd/9/..
show "a lazily unmounted tmpfs, fd/N/../.." /proc/self/fd/9/../..
show "a lazily unmounted tmpfs, fd/N/../../../sub" /proc/self/fd/9/../../../sub
(cd /proc/self/fd/9 && show "a lazily unmounted tmpfs as the cwd, cwd/../.." /proc/self/cwd/../..)
SH
unshare -U -r -m bash "$d/in.sh" "$d"
echo "rc=$?"

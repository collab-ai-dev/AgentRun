# census: compare=output
# A `..` after a link of /proc (a descriptor's or the working directory's) goes where the kernel's
# walk goes and never leaves the caller's view: from the root of a tmpfs and three steps up from it,
# from the root of a bind of a subdirectory (also after a rename of the bind's source), from a
# lazily unmounted tmpfs, whose root is its own floor, and from a working directory in the bind.
# Run as root of a user and mount namespace of its own. Each line is a caption and the names that
# `ls -A` gives for the path, on one line, with ls's error text when it fails. The directory, from
# mktemp under /tmp, is never removed; its name is never printed.
unshare -rm --propagation private bash -c '
d=$(mktemp -d)
cd "$d" || exit 1
mkdir -p m src/x/y b
mount -t tmpfs none m
touch m/in-tmpfs src/x/y/in-bind src/x/in-x
mount --bind src/x/y b
exec 7<m 8<b
show() { printf "%s: " "$1"; ls -A "$2" 2>&1 | tr "\n" " "; echo; }
show "tmpfs root .." /proc/self/fd/7/..
show "tmpfs root ../../.. vs /" /proc/self/fd/7/../../..
show "bind root .." /proc/self/fd/8/..
mv src/x src/moved
show "bind root .. after its source moved" /proc/self/fd/8/..
show "bind root ../src" /proc/self/fd/8/../src
umount -l m
show "lazy tmpfs .." /proc/self/fd/7/..
show "lazy tmpfs ../../.." /proc/self/fd/7/../../..
cd b
show "cwd .." /proc/self/cwd/..
show "root listing" /
'

# census: user=root compare=output
# chroot as root into a root of a few programs and their libraries (copied with the loader ldd
# names): what the programs see there (/, the copied files, names and ids from the root's own
# passwd), what they write landing in the root, a missing program, `..` at the root, chroot
# --userspec, and a chroot inside the chroot. chroot runs from the root's directory with `.` so no
# temporary path is printed. Each step prints its output and status.
r=$(mktemp -d); trap 'rm -rf "$r"' EXIT; cd "$r" && mkdir bin etc tmp sub && chmod 1777 tmp || exit 1
for p in sh ls cat id echo stat readlink mkdir chroot; do
  f=$(type -P "$p") && cp -L "$f" "bin/$p" || exit 1
  for l in $(ldd "$f" | grep -o '/[^ ]*'); do cp -L --parents "$l" . || exit 1; done
done
printf 'root:x:0:0:root:/:/bin/sh\ncensus:x:1000:1000:census:/tmp:/bin/sh\n' > etc/passwd
printf 'root:x:0:\ncensus:x:1000:\n' > etc/group
cp -a bin sub/ && for l in lib lib64 usr; do [ -e "$l" ] && cp -a "$l" sub/; done
run() { echo "== $1"; shift; "$@" 2>&1; echo "rc=$?"; }
run 'list /' chroot . /bin/ls /
run 'list /bin' chroot . /bin/ls /bin
run 'id' chroot . /bin/id
run 'passwd' chroot . /bin/cat /etc/passwd
run 'stat' chroot . /bin/stat -c '%n %F %a' / /bin /tmp /etc/passwd
run 'cwd and ..' chroot . /bin/sh -c 'cd /..; /bin/ls; cd /tmp/../..; pwd'
run 'write' chroot . /bin/sh -c 'echo inside > /tmp/f; /bin/mkdir /tmp/d'; cat tmp/f; ls tmp
run 'missing program' chroot . /bin/nope
run 'missing root' chroot ./nope /bin/sh
run 'userspec' chroot --userspec=1000:1000 . /bin/sh -c '/bin/id; echo u > /tmp/u; /bin/stat -c %u /tmp/u; echo x > /etc/x'
run 'root link' chroot . /bin/readlink /proc/self/root
run 'chroot inside' chroot . /bin/chroot /sub /bin/sh -c '/bin/ls /; /bin/ls /bin | /bin/cat'
run 'exit status' chroot . /bin/sh -c 'exit 7'

# census: user=root compare=output
# chroot as root into a root of a few programs and the libraries that ldd names for them: paths
# from the root, `..` at the root, a relative link that tries to climb out of it and an absolute
# link resolved inside it; /proc mounted inside (the root, working directory and program that a
# process sees, and the mounts it sees); a working directory outside the root; and the refusal of
# chroot to a user without the right. Each step prints its output, with chroot's errors, and its
# status. The root, /tmp/cr, is made afresh and left behind.
R=/tmp/cr
rm -rf "$R"
mkdir -p "$R/bin" "$R/proc" "$R/etc" "$R/tmp"
for p in /bin/sh /bin/ls /bin/cat /bin/readlink /usr/bin/wc; do
  cp "$p" "$R/bin/"
  for l in $(ldd "$p" | grep -o '/[^ ]*'); do cp -n --parents "$l" "$R" 2>/dev/null; done
done
echo inside > "$R/etc/marker"
ln -s ../../../../etc/hostname "$R/etc/up"
ln -s /etc/marker "$R/etc/abs"

echo "== paths from the root"
chroot "$R" /bin/sh -c 'cat /etc/marker; cd /..; ls /; cat /etc/up 2>&1; cat /etc/abs'
echo "rc=$?"

echo "== getcwd and /proc inside"
mount -t proc proc "$R/proc"
chroot "$R" /bin/sh -c 'cd /tmp; readlink /proc/self/root; readlink /proc/self/cwd; readlink /proc/self/exe; wc -l < /proc/self/mountinfo'
echo "rc=$?"
umount "$R/proc"

echo "== the working directory outside the root"
cd /etc && chroot "$R" /bin/readlink /proc/self/cwd 2>&1
echo "rc=$?"

echo "== a user without the right"
setpriv --reuid=1000 --regid=1000 --clear-groups chroot "$R" /bin/true 2>&1
echo "rc=$?"

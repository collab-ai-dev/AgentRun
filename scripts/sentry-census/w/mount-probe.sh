# census: compare=output
# Mounts of a process as util-linux and bubblewrap make them, as user 1000: a tmpfs with a bind on top of it in unshare's
# namespace, the tmpfs seen again after the bind's unmount, the first namespace left as it was, and bubblewrap's jails as
# Codex makes them, with Codex's own bubblewrap. No listing prints a time: the two runs are minutes apart.
bw=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
echo "== tmpfs and bind in unshare -m -r"
unshare -U -r -m sh -c 'mount -t tmpfs -o mode=0755 none /mnt && echo hi > /mnt/f && cat /mnt/f &&
    ls -ln --time-style=+ /mnt && mount --bind /etc /mnt && test -e /mnt/hostname && echo bound &&
    grep " /mnt " /proc/self/mountinfo | awk "{ print \$5, \$6, \$9 }" && mount -o remount,bind,ro /mnt &&
    { touch /mnt/x 2>&1 || true; } && umount /mnt && cat /mnt/f'
echo "rc=$?"
echo "== the first namespace is untouched"
grep -c ' /mnt ' /proc/self/mountinfo
echo "== bwrap ro-bind, proc, dev, tmpfs"
timeout 30 "$bw" --unshare-user --unshare-ipc --die-with-parent --new-session --ro-bind / / --proc /proc --dev /dev \
    --tmpfs /tmp sh -c 'id; ls /dev | head -12 | tr "\n" " "; echo; touch /tmp/ok && echo tmp-ok;
    touch /etc/nope 2>&1 || true; cat /proc/self/uid_map; wc -l < /proc/self/mountinfo'
echo "rc=$?"
echo "== bwrap as Codex's daemon, without its network and PID namespaces"
mkdir -p /tmp/codex-probe
timeout 30 "$bw" --new-session --die-with-parent --ro-bind / / --dev /dev --perms 000 --tmpfs /tmp/codex-probe \
    --remount-ro /tmp/codex-probe --unshare-user --unshare-ipc sh -c 'ls -ld --time-style=+ /tmp/codex-probe && echo daemon-ok'
echo "rc=$?"
echo "== bwrap as Codex's probe"
timeout 30 "$bw" --new-session --die-with-parent --tmpfs / --dev /dev --ro-bind /bin /bin --ro-bind /etc /etc \
    --ro-bind /lib /lib --ro-bind /lib64 /lib64 --ro-bind /usr /usr --proc /proc --unshare-user --unshare-ipc /usr/bin/true
echo "rc=$?"

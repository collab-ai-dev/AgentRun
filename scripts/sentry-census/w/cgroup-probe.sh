# census: user=root modes=native
# With a cgroup2 hierarchy mounted at /sys/fs/cgroup for this run (the census guest has none), the
# mounts of /proc/self/mountinfo as tools read them: an inner script runs as uid 1000 natively and
# in a sentry that this script starts, and the two outputs must be equal. bubblewrap keeps a table
# indexed by the mount ids it reads, so an id far larger than the kernel's ends it with "Out of
# memory". After the unmount, a sentry must show no cgroup2 line either: the kernel still names its
# cgroup2 in /proc/self/cgroup, but /sys/fs/cgroup is then an empty directory of sysfs.
S=/sentry/agentrun-sentry
bw=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
d=$(mktemp -d) && chmod 0755 "$d" || exit 2
cg=
trap '[ -n "$cg" ] && umount /sys/fs/cgroup; grep -qF " $d/" /proc/self/mountinfo || rm -rf "$d"' EXIT
. /sentry/sentry-binds.sh 2>/dev/null || sentry_binds() { shift; for p in "$@"; do printf '%s ' --bind "$p" "$p"; done; }
B=$(sentry_binds "$S" / /tmp)
grep -q '^cgroup2 /sys/fs/cgroup ' /proc/mounts || { mount -t cgroup2 none /sys/fs/cgroup && cg=1; }
cat > "$d/probe.sh" <<'P'
echo "== a cgroup2 line below /sys"
grep -c '/sys/fs/cgroup .* - cgroup2' /proc/self/mountinfo
echo "== each id is small"
awk '$1 >= 1048576 { n++ } END { print n + 0 }' /proc/self/mountinfo
echo "== bwrap --ro-bind / /"
timeout 30 "$1" --unshare-user --die-with-parent --ro-bind / / --proc /proc --dev /dev /bin/sh -c 'echo inside'
echo "rc=$?"
echo "== bwrap as Codex runs it"
timeout 30 "$1" --as-pid-1 --new-session --die-with-parent --tmpfs / --dev /dev --ro-bind /bin /bin --ro-bind /etc /etc --ro-bind /lib /lib --ro-bind /lib64 /lib64 --ro-bind /usr /usr --proc /proc --unshare-user --unshare-pid --unshare-ipc /usr/bin/true
echo "rc=$?"
echo "== findmnt"
findmnt -n -o TARGET,FSTYPE /sys/fs/cgroup
echo "rc=$?"
P
echo "### native"
(cd /tmp && setpriv --reuid=1000 --regid=1000 --clear-groups /bin/bash "$d/probe.sh" "$bw") >"$d/native" 2>&1
cat "$d/native"
echo "### sentry"
(cd /tmp && timeout 120 "$S" --confine "$d/root" $B --uid 1000 --gid 1000 --cwd /tmp --exec /bin/bash "$d/probe.sh" "$bw") </dev/null >"$d/sentry" 2>&1
cat "$d/sentry"
if [ -n "$cg" ]; then
  umount /sys/fs/cgroup && cg=
  n=$(grep -c -e '- cgroup2' /proc/self/mountinfo)
  s=$(cd /tmp && timeout 60 "$S" --confine "$d/root2" $B --uid 1000 --gid 1000 --cwd /tmp --exec /bin/grep -c ' - cgroup2 ' /proc/self/mountinfo </dev/null 2>&1)
  echo "### after the unmount: cgroup2 lines, native $n, sentry $s"
  echo "after the unmount: cgroup2 lines $n" >>"$d/native"
  echo "after the unmount: cgroup2 lines $s" >>"$d/sentry"
fi
echo "### the same"
if diff "$d/native" "$d/sentry" >"$d/diff"; then echo same; else cat "$d/diff"; exit 1; fi

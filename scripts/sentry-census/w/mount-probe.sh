# census: compare=output
# Mounts of a process as util-linux and bubblewrap make them, as user 1000: a tmpfs and a bind in unshare's namespace, the
# first namespace left as it was, and bubblewrap's jails as Codex makes them. No listing prints a time: the two runs are minutes apart.
bw=/usr/local/lib/node_modules/@openai/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap
[ -x "$bw" ] || bw=$(find "$(npm root -g 2>/dev/null)" -path '*codex-resources/bwrap' -type f 2>/dev/null | head -1)
[ -x "$bw" ] || bw=$(command -v bwrap) || exit 2
d=$(mktemp -d) && mkdir "$d/t" "$d/codex-daemon-1000" || exit 2; trap 'rm -rf "$d"' EXIT
echo "== tmpfs and bind in unshare -m -r"; unshare -U -r -m /bin/sh -c 'mount -t tmpfs none "$1" && echo hi > "$1/f" && cat "$1/f"; ls -ln --time-style=+ "$1"; mount --bind /etc /mnt && echo bound; awk '\''$5 == "/mnt" { print $5, $6, $9 }'\'' /proc/self/mountinfo; mount -o remount,bind,ro /mnt; touch /mnt/census-probe; cat "$1/f"' sh "$d/t"; echo "rc=$?"
echo "== the first namespace is untouched"; grep -c ' /mnt ' /proc/self/mountinfo
echo "== bwrap ro-bind, proc, dev, tmpfs"; "$bw" --unshare-user --ro-bind / / --proc /proc --dev /dev --tmpfs /tmp /bin/sh -c 'id; ls /dev | head -12 | paste -sd " "; touch /tmp/x && echo tmp-ok; touch /census-probe; cat /proc/self/uid_map; wc -l < /proc/self/mountinfo'; echo "rc=$?"
echo "== bwrap as Codex's daemon, without its network and PID namespaces"; (cd "$d" && "$bw" --new-session --die-with-parent --unshare-user --ro-bind / / --dev /dev --proc /proc --perms 000 --tmpfs "$d/codex-daemon-1000" --remount-ro "$d/codex-daemon-1000" --chdir "$d" /bin/sh -c 'ls -ld --time-style=+ codex-daemon-1000 && echo daemon-ok'); echo "rc=$?"
echo "== bwrap as Codex's probe"; "$bw" --as-pid-1 --new-session --die-with-parent --tmpfs / --dev /dev --ro-bind /bin /bin --ro-bind /etc /etc --ro-bind /lib /lib --ro-bind /lib64 /lib64 --ro-bind /usr /usr --proc /proc --unshare-user --unshare-pid --unshare-ipc /usr/bin/true; echo "rc=$?"

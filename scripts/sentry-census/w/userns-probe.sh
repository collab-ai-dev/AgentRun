# census: compare=output
# User namespaces as util-linux and bubblewrap make them, as user 1000: the ids and maps of unshare -U
# with and without -r, a UTS namespace's own host name (the guest's stays), a file made inside and its
# owners inside and outside, an unmapped owner refused, namespaces nested three deep, and bubblewrap's
# --unshare-user as the user and as root. Each step prints its output and status.
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT; cd "$d" || exit 1
B=$(find "$(npm root -g)" -path '*/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap' -type f 2>/dev/null | head -1)
[ -x "$B" ] || { echo "no bubblewrap below the global npm modules"; exit 1; }
run() { echo "== $1"; shift; "$@" 2>&1 </dev/null; echo "rc=$?"; }
run 'unshare -U' unshare -U sh -c 'id -u; id -g; cat /proc/self/uid_map; echo "[$(cat /proc/self/setgroups)]"'
run 'unshare -U -r' unshare -U -r sh -c 'id -u; id -g; cat /proc/self/uid_map /proc/self/gid_map /proc/self/setgroups'
run 'uts' unshare -U -r -u sh -c 'hostname census-inner && hostname'; hostname
run 'files' unshare -U -r sh -c 'echo x > f; stat -c "%u %g" f; chown 1:1 f; chown 0:0 f; mkdir -m 700 g'; stat -c '%u %g %a' f g
run 'nested' unshare -U -r unshare -U -r unshare -U -r sh -c 'cat /proc/self/uid_map; id -u; readlink /proc/self/ns/user | cut -c1-6'
run 'map root only' unshare -U --map-user=0 --map-group=0 sh -c 'id -u; cat /proc/self/gid_map; cat /etc/hostname >/dev/null && echo read'
run 'bwrap user' "$B" --unshare-user --ro-bind / / --bind "$d" "$d" sh -c 'id -u; cat /proc/self/uid_map; touch b; stat -c %u b'
run 'bwrap root' "$B" --unshare-user --uid 0 --gid 0 --ro-bind / / sh -c 'id -u; id -g; cat /proc/self/uid_map /proc/self/gid_map'

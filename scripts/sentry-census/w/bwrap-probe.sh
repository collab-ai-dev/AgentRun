# census: compare=output
# Codex's sandbox on Linux, as user 1000: its own bubblewrap (the copy below the global npm modules)
# run by `codex sandbox linux` read-only and with --full-auto, then that bubblewrap run plainly: a user
# namespace over a read-only root, root inside it, a network and a PID namespace, and the arguments
# Codex gives it (new /dev and /proc, a mode-0 tmpfs remounted read-only). Each step prints its
# output and status; every path it names is fixed or relative to its working directory.
d=$(mktemp -d); t=/tmp/census-bwrap-$(id -u); trap 'rm -rf "$d" "$t" /tmp/census-x' EXIT; mkdir -p "$t"; cd "$d" || exit 1
export CODEX_HOME="$d/.codex"; mkdir "$CODEX_HOME"   # a fresh one each run, so both runs start alike
B=$(find "$(npm root -g)" -path '*/codex-linux-x64/vendor/x86_64-unknown-linux-musl/codex-resources/bwrap' -type f 2>/dev/null | head -1)
[ -x "$B" ] || { echo "no bubblewrap below the global npm modules"; exit 1; }
run() { echo "== $1"; shift; "$@" 2>&1 </dev/null; echo "rc=$?"; }
nets="awk 'NR > 2 {print \$1}' /proc/net/dev"
run 'codex sandbox: echo' codex sandbox linux -- echo hello
run 'codex sandbox: write the cwd (read-only)' codex sandbox linux -- touch w
run 'codex sandbox: networks' codex sandbox linux -- sh -c "$nets"
run 'codex sandbox: ids and /tmp' codex sandbox linux -- sh -c 'id -u; id -g; ls -d /tmp; touch /tmp/census-x'
run 'codex sandbox --full-auto: write the cwd' codex sandbox linux --full-auto -- sh -c 'echo x > w && cat w && rm w'
run 'bwrap user ro /: true' "$B" --unshare-user --ro-bind / / true
run 'bwrap user ro /: write the cwd' "$B" --unshare-user --ro-bind / / touch x
run 'bwrap uid 0' "$B" --unshare-user --uid 0 --gid 0 --ro-bind / / sh -c 'id -u; id -g; cat /proc/self/uid_map /proc/self/gid_map'
run 'bwrap net' "$B" --unshare-user --unshare-net --ro-bind / / --dev /dev --proc /proc sh -c "$nets"
run 'bwrap pid' "$B" --unshare-user --unshare-pid --ro-bind / / --dev /dev --proc /proc sh -c 'echo $$; cat /proc/1/comm'
run 'bwrap /dev' "$B" --unshare-user --ro-bind / / --dev /dev sh -c 'ls /dev; head -c 4 /dev/zero | od -An -tx1'
run 'bwrap codex shape' "$B" --new-session --die-with-parent --ro-bind / / --dev /dev --proc /proc --unshare-user \
  --unshare-pid --unshare-net --perms 000 --tmpfs "$t" --remount-ro "$t" --bind "$d" "$d" -- \
  sh -c "stat -c %a $t; ls $t; touch /census-y; echo z > z && cat z && rm z; $nets"
run 'bwrap readlink /proc/self/fd/0 after the pivot' "$B" --unshare-user --ro-bind / / --proc /proc readlink /proc/self/fd/0

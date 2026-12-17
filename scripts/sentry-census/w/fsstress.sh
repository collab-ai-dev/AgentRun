# census: user=root compare=output
# fsstress of LTP as gVisor's tests run it: 20 processes of 500 random file operations each
# (-n 500 -p 20, -X for no XFS-only operations), with the fixed seeds 1 and 20261113, in a fresh
# directory on the root's ext4 (/root) and on the tmpfs /tmp. A clean pass prints nothing: only a
# failure prints its output and status, so the native output, empty, is the expected one.
for base in /root /tmp; do
  for seed in 1 20261113; do
    d=$(mktemp -d "$base/fsstress.XXXXXX") || exit 1
    out=$(cd "$d" && /usr/local/bin/fsstress -d "$d/work" -n 500 -p 20 -s "$seed" -X 2>&1); rc=$?
    [ "$rc" = 0 ] && [ -z "$out" ] || printf 'fsstress on %s with seed %s: status %s\n%s\n' "$base" "$seed" "$rc" "$out"
    rm -rf "$d"
  done
done

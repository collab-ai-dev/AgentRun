# census: user=root compare=output
# fsstress of LTP as gVisor's tests run it: 20 processes of 500 random file operations each
# (-n 500 -p 20, -X for no XFS-only operations), with the fixed seeds 1 and 20261113, in a fresh
# directory on the root's ext4 (/root) and on the tmpfs /tmp. A clean run prints nothing; the first
# run that fails or prints prints its status or output (up to 20 lines) and ends the workload with
# status 1. After four clean runs the one line "fsstress-ok".
set -e
d=
trap '[ -z "$d" ] || rm -rf "$d"' EXIT
for base in /root /tmp; do
  for seed in 1 20261113; do
    d=$(mktemp -d "$base/fsstress.XXXXXX")
    rc=0
    out=$(/usr/local/bin/fsstress -d "$d" -n 500 -p 20 -s "$seed" -X 2>&1) || rc=$?
    if [ "$rc" != 0 ]; then
      echo "fsstress $base seed $seed: status $rc"
      printf '%s\n' "$out" | head -n 20
      exit 1
    fi
    if [ -n "$out" ]; then
      echo "fsstress $base seed $seed printed:"
      printf '%s\n' "$out" | head -n 20
      exit 1
    fi
    rm -rf "$d"
    d=
  done
done
echo fsstress-ok

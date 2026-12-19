# census: user=root
# The shell workload as root: every step of shell.sh, beside this script, unchanged and in the same
# order, then a change of a file's owner and of its group. The status alone is compared (set -e).
set -e
/bin/bash "$(dirname "$0")/shell.sh"
d=$(mktemp -d)
touch "$d/f"
chown 1000:1000 "$d/f"
chgrp 0 "$d/f"
rm -rf "$d"

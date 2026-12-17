# census: user=root compare=output binds=matrix
# The matrix of the rules of a mount (read-only, noexec, nodev, nosuid, the bounds of a mount and a
# busy mount point) against each of 12 ways a call names a file, on 26 mounts: the six that the
# harness makes below /srv/vm for this workload, the probe's own binds, tmpfs and ramfs mounts, a
# bind of one file and a read-only superblock, then scenarios of remounts, moves, lazy unmounts,
# clones and the new mount interface. The program is the C source beside this script; it prints
# every line itself (5,994 lines, each an answer and whether its fixtures changed) and ends with 0.
# Here: build two helpers and the program, then run it. The first failing command ends the script.
set -eu
b=/tmp/vmx-build
rm -rf "$b"
mkdir -p "$b"
# The probe's own tree goes too; its mounts lived in the probe's namespace, so none is left there.
trap 'rm -rf "$b"; rm -rf --one-file-system /tmp/vmx' EXIT
cat > "$b/hello.c" <<'C'
int main(void) { return 0; }
C
cat > "$b/euid.c" <<'C'
#include <stdio.h>
#include <unistd.h>
int main(void) { printf("euid=%u", (unsigned) geteuid()); return 0; }
C
gcc -O1 -o "$b/hello" "$b/hello.c"
gcc -O1 -o "$b/euid" "$b/euid.c"
gcc -O1 -Wall -o "$b/vm" "$(dirname "$0")/view-matrix-probe.c"
"$b/vm"

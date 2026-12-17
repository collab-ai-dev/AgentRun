# census: user=root modes=native
# The observability of a sentry that agentrun-sentry-oci starts for a container, driven as
# containerd's shim drives runc, with no containerd: the sentry's entry in the guest's index of
# sentries (gone at delete), its log, its stacks through the waiting parent and the control socket,
# the watchdog's check, its metrics (which its own reads of /proc answer under its filter), the room
# of its table of descriptors, and the end of the address space that an exec leaves, shown with a
# lock that only the old image's mapping holds. Each check prints "<label>: ok" or
# "<label>: FAIL (<detail>)"; a FAIL makes the status 1.
O=/sentry/agentrun-sentry-oci
if [ ! -f "$O" ] || [ ! -x "$O" ]; then
  echo "refused: no /sentry/agentrun-sentry-oci; the census needs run.sh --oci"; exit 2
fi
R=$(mktemp -d) || exit 2
S=$R/state B=$R/bundle cg= left=/var/tmp/obs-oci-left.$$
oci() { timeout 60 "$O" --root "$S" "$@"; }
# A container left running holds a bind of the guest's root below the state directory, so the
# directory goes only when no mount remains below it.
trap 'oci delete --force c1 >/dev/null 2>&1; umount "$B/rootfs" 2>/dev/null || umount -l "$B/rootfs" 2>/dev/null; rm -f "$left"
  umount -l "$S/c1/mnt" 2>/dev/null
  rmdir /sys/fs/cgroup/obs-oci-probe/c1 /sys/fs/cgroup/obs-oci-probe 2>/dev/null
  [ -n "$cg" ] && umount /sys/fs/cgroup
  grep -qF " $R/" /proc/self/mountinfo || rm -rf --one-file-system "$R"' EXIT
grep -q '^cgroup2 /sys/fs/cgroup ' /proc/mounts || { mount -t cgroup2 none /sys/fs/cgroup && cg=1; }
mkdir -p "$B/rootfs" && mount --bind / "$B/rootfs" || exit 2
cat > "$B/config.json" <<'J'
{
  "ociVersion": "1.2.0",
  "process": {
    "terminal": false,
    "user": {"uid": 0, "gid": 0},
    "args": ["sh", "-c", "exec sleep 300"],
    "env": ["PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin", "HOME=/"],
    "cwd": "/",
    "noNewPrivileges": true
  },
  "root": {"path": "rootfs", "readonly": true},
  "hostname": "obs-oci",
  "mounts": [
    {"destination": "/proc", "type": "proc", "source": "proc"},
    {"destination": "/dev", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "strictatime", "mode=755", "size=65536k"]},
    {"destination": "/tmp", "type": "tmpfs", "source": "tmpfs", "options": ["nosuid", "nodev", "size=16m"]}
  ],
  "linux": {
    "namespaces": [{"type": "pid"}, {"type": "ipc"}, {"type": "uts"}, {"type": "mount"}],
    "cgroupsPath": "/obs-oci-probe/c1"
  }
}
J
cd "$R" || exit 2
st=0
v() { if [ "$2" -eq 0 ]; then echo "$1: ok"; else echo "$1: FAIL ($3)"; st=1; fi; }

oci create --bundle "$B" --pid-file "$R/pid" c1 >"$R/create.txt" 2>&1; rc=$?
v "create" "$rc" "status $rc: $(head -c 300 "$R/create.txt")"
oci start c1
sleep 2
pid=$(cat "$R/pid" 2>/dev/null); e=/run/agentrun-sentry-index/$pid
[ -n "$pid" ] && [ -f "$e" ]; v "the index names the sentry by its waiting parent" $? "none: $(ls -A /run/agentrun-sentry-index 2>&1 | tr '\n' ' ')"
grep -qx 'container=c1' "$e" 2>/dev/null && grep -qxF "socket=$S/c1/sentry.sock" "$e" && grep -qxF "log=$S/c1/sentry.log" "$e"
v "the entry names the container, its socket and its log" $? "$(tr '\n' ' ' 2>&1 <"$e")"
oci debug --log c1 >"$R/log.txt" 2>&1; rc=$?
[ "$rc" -eq 0 ] && grep -q '"event":"start".*"build_id":"[0-9a-f]\{40\}"' "$R/log.txt"
v "debug --log prints the start record with the build id" $? "status $rc: $(head -c 300 "$R/log.txt")"
# The sentry is the waiter's child that is not the maker of network namespaces; the guest kernel
# shows the room of its table of descriptors as FDSize.
room=0
for f in /proc/[0-9]*/status; do
  pp= fs=0
  while read -r k val _; do case $k in PPid:) pp=$val ;; FDSize:) fs=$val ;; esac; done 2>/dev/null <"$f"
  [ -n "$pid" ] && [ "$pp" = "$pid" ] || continue
  n=${f%/status}
  tr '\0' ' ' 2>/dev/null <"$n/cmdline" | grep -q -e '--netns-broker' && continue
  [ "$fs" -gt "$room" ] && room=$fs
done
grep -q '"event":"start".*"descriptor_room":1024[,}]' "$R/log.txt" && [ "$room" -ge 1024 ]
v "the sentry's table of descriptors has its room from the start" $? "the guest kernel holds $room: $(grep -o '"descriptor_room":[0-9]*' "$R/log.txt" | head -1)"
oci debug --stacks c1 >"$R/stacks.txt" 2>&1; rc=$?
[ "$rc" -eq 0 ] && grep -q '^thread [0-9]* .* sentry-tid [0-9]' "$R/stacks.txt"
v "debug --stacks names each thread by its id in the sentry" $? "status $rc: $(head -3 "$R/stacks.txt" | tr '\n' ' ')"
grep -q '^  tenant pid [0-9]* tid [0-9]* sleep ' "$R/stacks.txt"
v "debug --stacks joins the tenant thread through the control socket" $? "$(grep -c '^  tenant ' "$R/stacks.txt") tenant lines"
grep -q '^  frame +0x[0-9a-f]* [^ ]*+0x' "$R/stacks.txt"; v "debug --stacks names the frames from the symbol table" $? "no named frame"
grep -q ' cpu [0-9]* ms' "$R/stacks.txt"; v "debug --stacks gives the CPU time of each thread" $? "none"
oci debug --health c1 >"$R/health.txt" 2>&1; rc=$?
[ "$rc" -eq 0 ] && grep -qF 'nothing stuck' "$R/health.txt"
v "debug --health finds nothing stuck" $? "status $rc: $(tr '\n' ' ' <"$R/health.txt")"
oci metrics c1 >"$R/metrics.txt" 2>&1; rc=$?
[ "$rc" -eq 0 ] && grep -q '^# HELP agentrun_sentry_exits_total Exits of tenant threads' "$R/metrics.txt" &&
  grep -q '^agentrun_sentry_descriptors{container="c1"} [1-9]' "$R/metrics.txt"
v "metrics answers the families with their own help" $? "status $rc: $(head -c 300 "$R/metrics.txt")"
[ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && ! grep -qF '"event":"sentry ended"' "$S/c1/sentry.log" 2>/dev/null
v "the sentry runs past its metrics" $? "$(grep -F 'sentry ended' "$S/c1/sentry.log" 2>&1)"

# The image that an exec leaves: a child locks a file, maps it shared, and execs with the
# descriptor closed, so the old image's mapping is the last holder of the lock. The image goes at
# the new program's first wait ("nap"), or by a sweep shortly after the exec where it never waits
# ("spin"); the parent then takes the lock within 0.6 s.
cat > "$R/left.c" <<'C'
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/file.h>
#include <sys/mman.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }

int main(int argc, char **argv) {
  if (argc < 2) return 2;
  if (!strcmp(argv[1], "nap")) { sleep(2); return 0; }
  if (!strcmp(argv[1], "spin")) {
    volatile unsigned long x = 0;
    double t0 = now();
    do { for (int i = 0; i < 100000; i++) x += i; } while (now() - t0 < 2.0);
    return 0;
  }
  static char *mode[2] = {"nap", "spin"}, *label[2] = {"sleeps", "works"};
  for (int m = 0; m < 2; m++) {
    int fd = open(argv[1], O_RDWR | O_CREAT, 0600);
    if (fd < 0 || ftruncate(fd, 4096)) return 1;
    close(fd);
    int p[2];
    if (pipe(p)) return 1;
    fflush(stdout);
    pid_t c = fork();
    if (c == 0) {
      close(p[0]);
      int f = open(argv[1], O_RDWR | O_CLOEXEC);
      if (flock(f, LOCK_EX | LOCK_NB)) _exit(3);
      char *a = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, f, 0);
      if (a == MAP_FAILED) _exit(4);
      a[0] = 1;
      if (write(p[1], "L", 1) != 1) _exit(5);
      char *args[] = {argv[0], mode[m], 0};
      execv(argv[0], args);
      _exit(127);
    }
    close(p[1]);
    char b = 0;
    if (read(p[0], &b, 1) != 1) b = 0;
    close(p[0]);
    int g = open(argv[1], O_RDWR), got = 0;
    for (int i = 0; b == 'L' && i < 60 && !got; i++) { usleep(10000); got = flock(g, LOCK_EX | LOCK_NB) == 0; }
    printf("%s: %s\n", label[m], b != 'L' ? "not taken" : got ? "free" : "held");
    close(g);
    if (c > 0) { kill(c, SIGKILL); waitpid(c, 0, 0); }
  }
  return 0;
}
C
gcc -w -O1 -o "$left" "$R/left.c" 2>"$R/gcc.txt"
printf '{"terminal": false, "user": {"uid": 0, "gid": 0}, "args": ["%s", "/tmp/lock"], "env": ["PATH=/usr/bin:/bin"], "cwd": "/"}\n' "$left" >"$R/process.json"
oci exec --process "$R/process.json" c1 >"$R/exec.txt" 2>&1
rm -f "$left"
t=$(tr '\n' ' ' <"$R/exec.txt")
[ "$t" = "sleeps: free works: free " ]
v "the image that an exec leaves ends while the new program sleeps, and while it works" $? "$t$(head -c 200 "$R/gcc.txt")"
oci kill c1 KILL >"$R/kill.txt" 2>&1
sleep 1
oci delete --force c1 >"$R/delete.txt" 2>&1; rc=$?
v "delete" "$rc" "status $rc"
[ ! -e "$e" ]; v "delete removes the entry of the index" $? "it stays"
exit "$st"

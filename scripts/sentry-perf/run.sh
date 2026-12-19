#!/usr/bin/env bash
# The host side of one performance comparison of the sentry against native and gVisor.
#
# Boots one QEMU microvm of --smp vCPUs (each pinned to a physical core of its own), whose memory is
# preallocated so no host page fault lands in a measurement, and runs guest_bench.py over the cases
# of cases.toml in every asked arm. The report directory gets the inputs, the host's state, the
# CPU pick, the QEMU command line, the console log, the results disk's files and report.md. With
# --baseline the native and gVisor arms come from a kept store, so a sentry change boots a guest for
# the sentry's arms alone; a finished run saves its fresh baseline arms to the store.
#
# Exit: 0 done, 1 bad input or a held CPU, 2 usage, 3 the guest never booted (run.log holds the
# console of the last of six attempts), 4 the bench did not finish (partial results, no baseline
# save), 5 the vCPUs could not be pinned, 6 a kernel fault on the guest's console; a failed baseline
# save ends the run with its own status after report.md is written.
set -euo pipefail
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)

usage() {
  cat >&2 <<'EOF'
usage: scripts/sentry-perf/run.sh --image FILE --kernel BZIMAGE --sentry BINARY --busybox BINARY
                                  --report-dir DIR [options]

  --image FILE            the benchmark root image (build-image.sh); FILE.manifest is its identity
  --kernel BZIMAGE        a guest kernel that carries the switcher (/dev/aspace)
  --sentry BINARY         the static sentry under test
  --busybox BINARY        a static busybox for the initramfs
  --report-dir DIR        new or empty
  --arms LIST             native,sentry,gvisor (also gvisor_nofp, sentry_alt, sentry_ibpb, sentry_nolocks)
  --rounds N              3 measured rounds
  --warmup N              1 warmup round, out of every median
  --only REGEX            cases whose name or group matches
  --smp N                 4 vCPUs
  --mem-mib N             8192
  --cpus auto|none|LIST   auto: smp + 3 consecutive physical cores of one node, the least busy
  --append ARGS           more of the guest kernel's command line (part of the baseline key)
  --gvisor-flags FLAGS    replaces runsc's whole flag set
  --cases FILE            cases.toml beside this script
  --hours N               8: the guest's whole time limit
  --work-disk ram|DIR     ram: the work file in /dev/shm; DIR: a file on a local disk, O_DIRECT
  --work-gib N            32
  --sentry-alt BINARY     a second sentry, the arm sentry_alt
  --sample-ms N           200
  --gvisor-bench DIR      gVisor's *_benchmark programs (build-gvisor-bench.sh)
  --nas-tools DIR         rclone and fusermount3 for the group nas
  --call-sweep BINARY     call-sweep built from call_sweep.c
  --baseline DIR          the kept native and gVisor results
  --baseline-kernel FILE  the kernel whose baseline this run reuses (needs --baseline)
  --baseline-max-busy N   20: a host busier than N % at start or end saves nothing
EOF
  exit 2
}

IMAGE="" KERNEL="" SENTRY="" BUSYBOX="" R=""
ARMS=native,sentry,gvisor ROUNDS=3 WARMUP=1 ONLY="" SMP=4 MEM_MIB=8192 CPUS=auto APPEND=""
GVISOR_FLAGS="" CASES="$HERE/cases.toml" HOURS=8 WORK_DISK=ram WORK_GIB=32 SENTRY_ALT=""
SAMPLE_MS=200 GVISOR_BENCH="" NAS_TOOLS="" CALL_SWEEP="" BASELINE="" BASELINE_KERNEL=""
BASELINE_MAX_BUSY=20
while (($#)); do
  case "$1" in
    --image) IMAGE=${2:-} ;;
    --kernel) KERNEL=${2:-} ;;
    --sentry) SENTRY=${2:-} ;;
    --busybox) BUSYBOX=${2:-} ;;
    --report-dir) R=${2:-} ;;
    --arms) ARMS=${2:-} ;;
    --rounds) ROUNDS=${2:-} ;;
    --warmup) WARMUP=${2:-} ;;
    --only) ONLY=${2:-} ;;
    --smp) SMP=${2:-} ;;
    --mem-mib) MEM_MIB=${2:-} ;;
    --cpus) CPUS=${2:-} ;;
    --append) APPEND=${2:-} ;;
    --gvisor-flags) GVISOR_FLAGS=${2:-} ;;
    --cases) CASES=${2:-} ;;
    --hours) HOURS=${2:-} ;;
    --work-disk) WORK_DISK=${2:-} ;;
    --work-gib) WORK_GIB=${2:-} ;;
    --sentry-alt) SENTRY_ALT=${2:-} ;;
    --sample-ms) SAMPLE_MS=${2:-} ;;
    --gvisor-bench) GVISOR_BENCH=${2:-} ;;
    --nas-tools) NAS_TOOLS=${2:-} ;;
    --call-sweep) CALL_SWEEP=${2:-} ;;
    --baseline) BASELINE=${2:-} ;;
    --baseline-kernel) BASELINE_KERNEL=${2:-} ;;
    --baseline-max-busy) BASELINE_MAX_BUSY=${2:-} ;;
    -h | --help) usage ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
  (($# >= 2)) || usage
  shift 2
done
[ -n "$IMAGE" ] && [ -n "$KERNEL" ] && [ -n "$SENTRY" ] && [ -n "$BUSYBOX" ] && [ -n "$R" ] || usage
for n in "$ROUNDS" "$WARMUP" "$SMP" "$MEM_MIB" "$HOURS" "$WORK_GIB" "$SAMPLE_MS" "$BASELINE_MAX_BUSY"; do
  [[ "$n" =~ ^[0-9]+$ ]] || { echo "not a number: $n" >&2; usage; }
done
[ -n "$BASELINE_KERNEL" ] && [ -z "$BASELINE" ] && { echo "--baseline-kernel needs --baseline" >&2; usage; }
fail() { echo "sentry-perf: $*" >&2; exit 1; }
for f in "$IMAGE" "$KERNEL" "$SENTRY" "$BUSYBOX" "$CASES" ${SENTRY_ALT:+"$SENTRY_ALT"} \
  ${CALL_SWEEP:+"$CALL_SWEEP"} ${BASELINE_KERNEL:+"$BASELINE_KERNEL"}; do
  [ -f "$f" ] || fail "no such file: $f"
done
for d in ${GVISOR_BENCH:+"$GVISOR_BENCH"} ${NAS_TOOLS:+"$NAS_TOOLS"}; do
  [ -d "$d" ] || fail "no such directory: $d"
done
case ",$ARMS," in *,sentry_alt,*) [ -n "$SENTRY_ALT" ] || fail "the arm sentry_alt needs --sentry-alt" ;; esac
for tool in qemu-system-x86_64 taskset flock mkfs.ext4 debugfs cpio gzip python3 sha256sum lscpu; do
  command -v "$tool" > /dev/null || fail "the host lacks $tool"
done
if [ -e "$R" ] && [ -n "$(ls -A "$R" 2> /dev/null)" ]; then
  fail "the report directory $R is not empty"
fi
mkdir -p "$R"
R=$(cd "$R" && pwd)
OTHER_CPUS=3

# ---------------------------------------------------------------- the host CPUs

pick_cpus() {
  python3 - "$1" <<'PY'
import fcntl, glob, os, re, sys, time

want = int(sys.argv[1])

def cpulist(text):
    out = set()
    for part in text.strip().split(","):
        if not part:
            continue
        a, _, b = part.partition("-")
        out.update(range(int(a), int(b or a) + 1))
    return out

def read(path):
    try:
        with open(path) as handle:
            return handle.read()
    except OSError:
        return ""

ids = sorted(cpulist(read("/sys/devices/system/cpu/online")))
every = set(ids)
sib = {c: cpulist(read("/sys/devices/system/cpu/cpu%d/topology/thread_siblings_list" % c)) or {c} for c in ids}
node = {}
for path in glob.glob("/sys/devices/system/node/node[0-9]*/cpulist"):
    n = int(re.search(r"node(\d+)", path).group(1))
    for c in cpulist(read(path)):
        node[c] = n

def siblings(c):
    return sib.get(c, {c})

def stat():
    out = {}
    for line in read("/proc/stat").splitlines():
        m = re.match(r"cpu(\d+) (.*)", line)
        if m:
            f = [int(x) for x in m.group(2).split()[:8]]
            out[int(m.group(1))] = (sum(f), f[3] + f[4])
    return out

a = stat(); time.sleep(3); b = stat()
busy = {c: 1 - (b[c][1] - a[c][1]) / max(1, b[c][0] - a[c][0]) for c in b if c in a}

pinned = set()
for task in glob.glob("/proc/[0-9]*/task/[0-9]*"):
    comm = read(task + "/comm").strip()
    if not (comm.startswith("qemu-system") or comm.startswith("CPU ")):
        continue
    m = re.search(r"Cpus_allowed_list:\s*(\S+)", read(task + "/status"))
    if m:
        allowed = cpulist(m.group(1))
        if allowed and allowed != every:
            pinned |= allowed

def locked(c):
    path = "/run/lock/sentry-perf-cpu-%d.lock" % c
    try:
        fd = os.open(path, os.O_RDONLY)
    except OSError:
        return False
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return False
    except OSError:
        return True
    finally:
        os.close(fd)

cores = sorted(c for c in ids if c in busy and min(siblings(c)) == c and 0 not in siblings(c)
               and not any(s in pinned or locked(s) for s in siblings(c)))
best = None
for i in range(len(cores) - want + 1):
    w = cores[i:i + want]
    if w[-1] - w[0] != want - 1:
        continue
    if len({node.get(c, 0) for c in w}) != 1:
        continue
    load = sum(busy.get(s, 0) for c in w for s in siblings(c))
    if best is None or load < best[0]:
        best = (load, w)
if best is None:
    print("no window of %d free physical cores (free cores: %s)" % (want, cores), file=sys.stderr)
    sys.exit(1)
load, w = best
idle = sorted(s for c in w for s in siblings(c) if s != c)
print(",".join(map(str, w)), ",".join(map(str, idle)) or "none", "%.3f" % (load / (len(w) + len(idle))))
PY
}

VCPU_CPUS=() QEMU_CPUS=()
if [ "$CPUS" = auto ]; then
  want=$((SMP + OTHER_CPUS))
  picked=$(pick_cpus "$want") || fail "no CPUs to pin to"
  read -r list idle_threads mean_busy <<< "$picked"
  echo "picked host CPUs $list, their idle hyperthreads $idle_threads (mean busy $mean_busy)" > "$R/cpus.txt"
elif [ "$CPUS" = none ]; then
  list=""
  echo "picked host CPUs none (nothing pinned)" > "$R/cpus.txt"
else
  list=$CPUS
  echo "picked host CPUs $list (given)" > "$R/cpus.txt"
fi
if [ -n "$list" ]; then
  IFS=, read -r -a all <<< "$list"
  ((${#all[@]} > SMP)) || fail "--cpus needs more than $SMP CPUs"
  VCPU_CPUS=("${all[@]:0:SMP}")
  QEMU_CPUS=("${all[@]:SMP}")
  mkdir -p /run/lock
  for c in "${all[@]}"; do
    exec {lockfd}> "/run/lock/sentry-perf-cpu-$c.lock"
    flock -n "$lockfd" || fail "CPU $c is held by another run"
  done
  line=""
  for k in "${!VCPU_CPUS[@]}"; do line+="vCPU $k -> ${VCPU_CPUS[$k]}; "; done
  echo "${line}other threads -> $(IFS=,; echo "${QEMU_CPUS[*]}")" >> "$R/cpus.txt"
else
  echo "vCPUs and other threads unpinned" >> "$R/cpus.txt"
fi

# ---------------------------------------------------------------- the work file

if [ "$WORK_DISK" = ram ]; then
  WORK_FILE=/dev/shm/sentry-perf-work-$$.img WORK_CACHE=unsafe
else
  [ -d "$WORK_DISK" ] || fail "no such directory for the work disk: $WORK_DISK"
  WORK_FILE=$(cd "$WORK_DISK" && pwd)/sentry-perf-work-$$.img WORK_CACHE=none
fi
[ -e "$WORK_FILE" ] && fail "the work file $WORK_FILE exists"
free_kib=$(df -Pk "$(dirname "$WORK_FILE")" | awk 'NR == 2 {print $4}')
((free_kib >= WORK_GIB * 1024 * 1024)) || fail "$(dirname "$WORK_FILE") has less than $WORK_GIB GiB free"

TIMEOUT_PID="" QEMU_PID="" SAMPLER_PID=""
stop_qemu() {
  # The host's timeout runs in its own process group: stop QEMU, its child, first.
  if [ -n "$TIMEOUT_PID" ]; then
    QEMU_PID=${QEMU_PID:-$(pgrep -P "$TIMEOUT_PID" 2> /dev/null | head -1 || true)}
    [ -n "$QEMU_PID" ] && kill "$QEMU_PID" 2> /dev/null || true
    kill "$TIMEOUT_PID" 2> /dev/null || true
    wait "$TIMEOUT_PID" 2> /dev/null || true
  fi
  TIMEOUT_PID="" QEMU_PID=""
}
on_exit() {
  [ -n "$SAMPLER_PID" ] && kill "$SAMPLER_PID" 2> /dev/null || true
  stop_qemu
  rm -f "$WORK_FILE" "$R/root.img"
}
trap on_exit EXIT
trap 'exit 130' INT TERM HUP

# ---------------------------------------------------------------- the record

digest() { sha256sum "$1" | cut -d' ' -f1; }
host_busy_pct() {
  python3 - <<'PY'
import time
def s():
    f = [int(x) for x in open("/proc/stat").readline().split()[1:9]]
    return sum(f), f[3] + f[4]
a = s(); time.sleep(2); b = s()
print("%.1f" % (100 * (1 - (b[1] - a[1]) / max(1, b[0] - a[0]))))
PY
}
# free_gib is the host's available memory in whole GiB; qemu processes counts the command lines that
# start with qemu-system-x86_64.
host_state() {
  echo "date $(date -Is)"
  echo "loadavg $(cat /proc/loadavg)"
  echo "qemu processes $(pgrep -c -f '^qemu-system-x86_64' 2> /dev/null || true)"
  echo "free_gib $(awk '/^MemAvailable:/ {printf "%d", $2 / 1048576}' /proc/meminfo)"
  echo "host_busy_pct $(host_busy_pct)"
}
# The frequency and idle states are those of the host CPU of the first vCPU.
host_record() {
  local cpu=/sys/devices/system/cpu first=${VCPU_CPUS[0]:-0} v
  lscpu_field() { lscpu | sed -n "s/^$1:[[:space:]]*//p" | head -1; }
  echo "hostname $(hostname)"
  echo "host_kernel $(uname -r)"
  echo "host_cmdline $(cat /proc/cmdline)"
  echo "cpu_model $(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo | head -1)"
  echo "microcode $(sed -n 's/^microcode[[:space:]]*: //p' /proc/cpuinfo | sort -u | tr '\n' ' ')"
  echo "sockets $(lscpu_field 'Socket(s)')"
  echo "cores_per_socket $(lscpu_field 'Core(s) per socket')"
  echo "threads_per_core $(lscpu_field 'Thread(s) per core')"
  echo "numa_nodes $(lscpu_field 'NUMA node(s)')"
  echo "cpu_max_mhz $(lscpu_field 'CPU max MHz')"
  echo "mem_total_gib $(awk '/^MemTotal:/ {printf "%d", $2 / 1048576}' /proc/meminfo)"
  echo "smt_active $(cat $cpu/smt/active 2> /dev/null || echo -)"
  echo "scaling_driver $(cat "$cpu/cpu$first/cpufreq/scaling_driver" 2> /dev/null || echo -)"
  echo "scaling_governor $(cat "$cpu/cpu$first/cpufreq/scaling_governor" 2> /dev/null || echo -)"
  echo "cpuidle_states $(cat "$cpu/cpu$first"/cpuidle/state*/name 2> /dev/null | tr '\n' ' ')"
  echo "no_turbo $(cat $cpu/intel_pstate/no_turbo 2> /dev/null || echo -)"
  echo "transparent_hugepage $(cat /sys/kernel/mm/transparent_hugepage/enabled 2> /dev/null || echo -)"
  echo "kvm_halt_poll_ns $(cat /sys/module/kvm/parameters/halt_poll_ns 2> /dev/null || echo -)"
  for v in "$cpu"/vulnerabilities/*; do
    [ -e "$v" ] && echo "vulnerability_$(basename "$v") $(cat "$v")"
  done
  echo "qemu $(qemu-system-x86_64 --version | head -1)"
}

# One name and its value a line; an optional input has its lines only when it is given. The work
# disk is named as given (ram, or the directory as typed), as in the baseline key.
WORK_DISK_KEY="$WORK_DISK ${WORK_GIB}G cache $WORK_CACHE"
{
  echo "image $IMAGE"
  echo "kernel $KERNEL"
  echo "kernel_sha256 $(digest "$KERNEL")"
  echo "sentry $SENTRY"
  echo "sentry_sha256 $(digest "$SENTRY")"
  if [ -n "$SENTRY_ALT" ]; then
    echo "sentry_alt $SENTRY_ALT"
    echo "sentry_alt_sha256 $(digest "$SENTRY_ALT")"
  fi
  echo "arms $ARMS"
  echo "rounds $ROUNDS"
  echo "warmup $WARMUP"
  echo "only ${ONLY:-all}"
  echo "smp $SMP"
  echo "mem_mib $MEM_MIB"
  echo "cpus $CPUS"
  echo "append ${APPEND:-none}"
  echo "work_disk $WORK_DISK_KEY"
  echo "gvisor_flags ${GVISOR_FLAGS:-default}"
} > "$R/inputs.txt"
host_state > "$R/host-start.txt"
host_record > "$R/host.txt"

# ---------------------------------------------------------------- disks and the initramfs

make_disks() {
  rm -f "$R/root.img" "$R/res.ext4" "$WORK_FILE"
  cp --sparse=always "$IMAGE" "$R/root.img"
  truncate -s 2G "$R/res.ext4"
  mkfs.ext4 -q -F -L res "$R/res.ext4"
  truncate -s "${WORK_GIB}G" "$WORK_FILE"
  mkfs.ext4 -q -F -L work -E lazy_itable_init=0,lazy_journal_init=0 "$WORK_FILE"
}

I=$R/init
mkdir -p "$I/bin" "$I/bench" "$I/opt-bench"
cp "$BUSYBOX" "$I/bin/busybox"
chmod 755 "$I/bin/busybox"
cp "$SENTRY" "$I/bench/agentrun-sentry"
[ -n "$SENTRY_ALT" ] && cp "$SENTRY_ALT" "$I/bench/agentrun-sentry-alt"
cp "$HERE/guest_bench.py" "$HERE/parse.py" "$HERE/../sentry_binds.py" "$I/bench/"
cp "$CASES" "$I/bench/cases.toml"
if [ -n "$GVISOR_BENCH" ]; then
  mkdir -p "$I/opt-bench/gvisor-bench"
  cp "$GVISOR_BENCH"/*_benchmark "$I/opt-bench/gvisor-bench/"
  bench_sha=$(cat $(ls "$GVISOR_BENCH"/*_benchmark | sort) | sha256sum | cut -d' ' -f1)
  echo "gvisor_bench $GVISOR_BENCH sha256 $bench_sha" >> "$R/inputs.txt"
fi
if [ -n "$NAS_TOOLS" ]; then
  [ -x "$NAS_TOOLS/rclone" ] && [ -x "$NAS_TOOLS/fusermount3" ] || fail "$NAS_TOOLS lacks rclone or fusermount3"
  rclone_version=$("$NAS_TOOLS/rclone" version | awk 'NR == 1 {print $2}')
  [[ "$rclone_version" == v* ]] || fail "rclone version '$rclone_version' does not start with v"
  mkdir -p "$I/opt-bench/nas-tools"
  cp "$NAS_TOOLS/rclone" "$NAS_TOOLS/fusermount3" "$HERE/nas.sh" "$I/opt-bench/nas-tools/"
  : > "$I/opt-bench/nas-tools/rclone-$rclone_version"
  echo "nas_tools $NAS_TOOLS rclone $rclone_version sha256 $(digest "$NAS_TOOLS/rclone")" \
    "fusermount3 sha256 $(digest "$NAS_TOOLS/fusermount3")" >> "$R/inputs.txt"
fi
if [ -n "$CALL_SWEEP" ]; then
  if ! diff <("$CALL_SWEEP" list) <(sed -n 's/^name = "call_\(.*\)"$/\1/p' "$CASES") > /dev/null; then
    fail "$CALL_SWEEP list is not the call_ cases of $CASES in order"
  fi
  sweep_version=$("$CALL_SWEEP" version)
  mkdir -p "$I/opt-bench/call-sweep"
  cp "$CALL_SWEEP" "$I/opt-bench/call-sweep/call-sweep"
  : > "$I/opt-bench/call-sweep/v$sweep_version"
  echo "call_sweep $CALL_SWEEP version $sweep_version sha256 $(digest "$CALL_SWEEP")" >> "$R/inputs.txt"
fi
if [ -n "$BASELINE_KERNEL" ]; then
  echo "baseline_kernel $BASELINE_KERNEL" >> "$R/inputs.txt"
  echo "baseline_kernel_sha256 $(digest "$BASELINE_KERNEL")" >> "$R/inputs.txt"
fi

bench_args=(--arms "$ARMS" --rounds "$ROUNDS" --warmup "$WARMUP" --sample-ms "$SAMPLE_MS")
[ -n "$ONLY" ] && bench_args+=(--only "$ONLY")
[ -n "$SENTRY_ALT" ] && bench_args+=(--sentry-alt /bench/agentrun-sentry-alt)
[ -n "$GVISOR_FLAGS" ] && bench_args+=(--gvisor-flags "$GVISOR_FLAGS")
if [ -n "$BASELINE" ]; then
  mkdir -p "$BASELINE"
  key_args=(--kernel "${BASELINE_KERNEL:-$KERNEL}" --image "$IMAGE" --bench "$HERE/guest_bench.py"
    --smp "$SMP" --mem-mib "$MEM_MIB" --work-disk "$WORK_DISK_KEY" --rounds "$ROUNDS"
    --warmup "$WARMUP" --sample-ms "$SAMPLE_MS")
  [ -n "$APPEND" ] && key_args+=(--append "$APPEND")
  [ -n "$GVISOR_FLAGS" ] && key_args+=(--gvisor-flags "$GVISOR_FLAGS")
  [ -n "$GVISOR_BENCH" ] && key_args+=(--gvisor-bench "$GVISOR_BENCH")
  python3 "$HERE/baseline.py" key "${key_args[@]}" > "$R/baseline-key.json"
  only_args=()
  [ -n "$ONLY" ] && only_args=(--only "$ONLY")
  python3 "$HERE/baseline.py" plan --dir "$BASELINE" --key-file "$R/baseline-key.json" --cases "$CASES" \
    --arms "$ARMS" "${only_args[@]}" > "$I/bench/skip.json"
  echo "baseline $BASELINE: $(python3 -c '
import json, sys
skip = json.load(open(sys.argv[1]))
print(", ".join("%s of %d cases" % (a, len(c)) for a, c in sorted(skip.items())) or "nothing kept")
' "$I/bench/skip.json")" | tee -a "$R/inputs.txt"
  bench_args+=(--skip /bench/skip.json)
fi
printf '%q ' "${bench_args[@]}" > "$I/bench/args"

# The guest's process after switch_root, which every arm shares.
cat > "$I/bench/guest.sh" <<'GUEST'
#!/bin/bash
export PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin LANG=C.UTF-8
mkdir -p /dev/pts /dev/shm /run /tmp
mount -t devpts devpts /dev/pts 2> /dev/null
mount -t tmpfs -o mode=1777 tmpfs /dev/shm 2> /dev/null
mount -t tmpfs tmpfs /run 2> /dev/null
mkdir -p /run/sentry-root /run/runsc
mount -t cgroup2 -o favordynmods cgroup2 /sys/fs/cgroup || mount -t cgroup2 cgroup2 /sys/fs/cgroup
ip link set lo up; ip addr add 10.255.0.1/32 dev lo
echo advise > /sys/kernel/mm/transparent_hugepage/shmem_enabled
echo never > /sys/kernel/mm/transparent_hugepage/defrag
echo 4194304 > /proc/sys/vm/max_map_count
mkdir -p /res /work; mount LABEL=res /res; mount -o noinit_itable LABEL=work /work
if ! mountpoint -q /res || ! mountpoint -q /work; then
  echo "GUEST_FAILED the results or the work disk did not mount"; echo o > /proc/sysrq-trigger; sleep 30
fi
mkdir -p /work/tmp /work/lm; chmod 1777 /work/tmp
echo x > /work/lm/f; dd if=/dev/zero of=/work/lm/big bs=1M count=64 status=none
ulimit -n 1048576
echo guest-ready
eval "python3 /bench/guest_bench.py --cases /bench/cases.toml --res /res $(cat /bench/args)"
rc=$?
umount /res
echo "bench exit $rc"
if ((rc == 0)); then echo GUEST_DONE; else echo "GUEST_FAILED bench exit $rc"; fi
sync; echo o > /proc/sysrq-trigger
GUEST
chmod 755 "$I/bench/guest.sh"

cat > "$I/init" <<'INIT'
#!/bin/busybox sh
/bin/busybox mkdir -p /proc /sys /dev /mnt /sbin /usr/bin /usr/sbin
/bin/busybox --install -s
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
ln -sf /proc/self/fd /dev/fd
ln -sf fd/0 /dev/stdin
ln -sf fd/1 /dev/stdout
ln -sf fd/2 /dev/stderr
hostname sentry-perf
echo "init: the root"
# noinit_itable: the root image's inode tables are left to lazy init, whose thread would zero them
# in the background of every measurement.
mount -t ext4 -o rw,noinit_itable /dev/vda /mnt || { echo "GUEST_FAILED no root disk"; poweroff -f; }
mkdir -p /mnt/bench /mnt/opt/bench
cp -a /bench/. /mnt/bench/
cp -a /opt-bench/. /mnt/opt/bench/
[ -x /mnt/opt/bench/nas-tools/nas.sh ] || chmod 755 /mnt/opt/bench/nas-tools/nas.sh 2> /dev/null
mount --move /dev /mnt/dev
mount --move /sys /mnt/sys
mount --move /proc /mnt/proc
exec switch_root /mnt /bench/guest.sh
INIT
chmod 755 "$I/init"
(cd "$I" && find . | cpio -o -H newc --quiet | gzip -1) > "$R/init.cpio.gz"

# ---------------------------------------------------------------- the guest

qemu_command() {
  local append="console=ttyS0 rdinit=/init aspace=on ia32_emulation=off panic=1 quiet loglevel=4${APPEND:+ $APPEND}"
  QEMU=(qemu-system-x86_64
    -M microvm,rtc=off,pcie=on,memory-backend=ram0 -enable-kvm -cpu host -smp "$SMP" -m "${MEM_MIB}M"
    -object "memory-backend-ram,id=ram0,size=${MEM_MIB}M,prealloc=on"
    -nodefaults -no-user-config -nographic -no-reboot -serial stdio -name sentry-perf,debug-threads=on
    -kernel "$KERNEL" -initrd "$R/init.cpio.gz" -append "$append"
    -object iothread,id=io-root -object iothread,id=io-work
    -drive "file=$R/root.img,if=none,id=root,format=raw,cache=unsafe,aio=io_uring,werror=report,rerror=report"
    -device "virtio-blk-pci,drive=root,iothread=io-root,num-queues=$SMP"
    -drive "file=$R/res.ext4,if=none,id=res,format=raw,cache=unsafe,werror=report,rerror=report"
    -device virtio-blk-pci,drive=res
    -drive "file=$WORK_FILE,if=none,id=work,format=raw,cache=$WORK_CACHE,aio=io_uring,discard=unmap,werror=report,rerror=report"
    -device "virtio-blk-pci,drive=work,iothread=io-work,num-queues=$SMP,queue-size=1024")
  printf '%q ' "${QEMU[@]}" > "$R/qemu-cmdline.txt"
  echo >> "$R/qemu-cmdline.txt"
}

pin_vcpus() {
  ((${#VCPU_CPUS[@]})) || return 0
  local tries k tid
  for ((tries = 0; tries < 1200; tries++)); do
    local found=0
    for k in $(seq 0 $((SMP - 1))); do
      tid=$(grep -lx "CPU $k/KVM" /proc/"$QEMU_PID"/task/*/comm 2> /dev/null | head -1 | cut -d/ -f5)
      [ -n "$tid" ] && found=$((found + 1))
    done
    ((found == SMP)) && break
    sleep 0.05
  done
  ((tries < 1200)) || return 1
  for k in $(seq 0 $((SMP - 1))); do
    tid=$(grep -lx "CPU $k/KVM" /proc/"$QEMU_PID"/task/*/comm | head -1 | cut -d/ -f5)
    taskset -pc "${VCPU_CPUS[$k]}" "$tid" > /dev/null || return 1
  done
}

host_sampler() {
  local tck
  tck=$(getconf CLK_TCK)
  echo "# epoch_s utime+stime ticks of QEMU, clk_tck $tck" > "$R/host-cpu.tsv"
  while [ -d "/proc/$QEMU_PID" ]; do
    awk -v t="$EPOCHREALTIME" '{ sub(/^.*\) /, ""); print t, $12 + $13 }' "/proc/$QEMU_PID/stat" \
      >> "$R/host-cpu.tsv" 2> /dev/null || true
    sleep 1
  done
}

KERNEL_FAULT='(^|\[ *[0-9]+\.[0-9]+\](\[ *[CT][0-9]+\])? )(Kernel panic|Oops:|BUG:|WARNING: CPU:|general protection fault|KASAN:|Call Trace:)'
booted=0
for attempt in 1 2 3 4 5 6; do
  # Each attempt starts from a fresh copy of the image and fresh disks; run.log is truncated, so it
  # holds the console of the last attempt.
  make_disks
  qemu_command
  : > "$R/run.log"
  echo "sentry-perf: boot attempt $attempt"
  if ((${#QEMU_CPUS[@]})); then
    taskset -c "$(IFS=,; echo "${QEMU_CPUS[*]}")" timeout $((HOURS * 3600)) "${QEMU[@]}" < /dev/null >> "$R/run.log" 2>&1 &
  else
    timeout $((HOURS * 3600)) "${QEMU[@]}" < /dev/null >> "$R/run.log" 2>&1 &
  fi
  TIMEOUT_PID=$!
  for _ in $(seq 100); do
    QEMU_PID=$(pgrep -P "$TIMEOUT_PID" | head -1 || true)
    [ -n "$QEMU_PID" ] && break
    sleep 0.1
  done
  [ -n "$QEMU_PID" ] || { stop_qemu; continue; }
  if ! pin_vcpus; then
    echo "sentry-perf: could not pin the vCPUs" >&2
    exit 5
  fi
  echo "timeout $TIMEOUT_PID qemu $QEMU_PID" > "$R/qemu.pid"
  host_sampler &
  SAMPLER_PID=$!
  for _ in $(seq 24); do
    grep -q guest-ready "$R/run.log" && break
    kill -0 "$QEMU_PID" 2> /dev/null || break
    sleep 5
  done
  if grep -q guest-ready "$R/run.log"; then
    booted=1
    break
  fi
  echo "sentry-perf: no guest-ready in 120 s (attempt $attempt)"
  kill "$SAMPLER_PID" 2> /dev/null || true
  SAMPLER_PID=""
  stop_qemu
done
if ((booted == 0)); then
  echo "sentry-perf: the guest never booted" >&2
  exit 3
fi

{
  echo "threads of QEMU $QEMU_PID:"
  for t in /proc/"$QEMU_PID"/task/*; do
    echo "  $(cat "$t/comm") $(awk '/^Cpus_allowed_list/ {print $2}' "$t/status")"
  done
} >> "$R/cpus.txt" 2> /dev/null || true
echo "sentry-perf: the guest runs; console in $R/run.log"
wait "$TIMEOUT_PID" && qemu_rc=0 || qemu_rc=$?
TIMEOUT_PID="" QEMU_PID=""
kill "$SAMPLER_PID" 2> /dev/null || true
wait "$SAMPLER_PID" 2> /dev/null || true
SAMPLER_PID=""
{ echo "qemu exit $qemu_rc"; host_state; } > "$R/host-end.txt"
mkdir -p "$R/res"
debugfs -R "rdump / $R/res" "$R/res.ext4" > /dev/null 2>&1 || echo "sentry-perf: debugfs could not copy the results" >&2
rm -f "$R/root.img"

if [ -n "$BASELINE" ]; then
  python3 "$HERE/baseline.py" take --dir "$BASELINE" --key-file "$R/baseline-key.json" --report "$R" \
    | tee -a "$R/host-end.txt" || true
fi
python3 "$HERE/report.py" "$R" > "$R/report.md" || echo "sentry-perf: report.py failed" >&2

fault=$(grep -aE "$KERNEL_FAULT" "$R/run.log" | head -3 || true)
if [ -n "$fault" ]; then
  echo "sentry-perf: a kernel fault on the guest's console:" >&2
  echo "$fault" >&2
  echo "report: $R/report.md"
  exit 6
fi
if ! grep -q GUEST_DONE "$R/run.log"; then
  echo "sentry-perf: the bench did not finish (no GUEST_DONE); the report is partial" >&2
  echo "report: $R/report.md"
  exit 4
fi
if [ -n "$BASELINE" ]; then
  python3 "$HERE/baseline.py" save --dir "$BASELINE" --key-file "$R/baseline-key.json" --report "$R" \
    --max-busy "$BASELINE_MAX_BUSY" | tee -a "$R/host-end.txt"
fi
echo "report: $R/report.md"
exit 0

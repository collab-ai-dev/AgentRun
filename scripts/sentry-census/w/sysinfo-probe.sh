# census: compare=output
# What programs read about the machine to size themselves, and what system tools print of it: the
# count of CPUs by each way that glibc, Python, Node.js, Go and the JVM count them, the memory, the
# limits, sysconf, the settings of /proc/sys that servers and runtimes read, the cgroup and
# transparent huge page settings that the JVM, Go and Rust read, the clocks' resolution, the names
# and the users, and which files of /proc/self exist. A runtime that counts other CPUs or other
# memory in the sandbox than on the machine sizes its heap and its threads wrong. Each line is the
# same in the sandbox as on the guest it runs on: a count, a name or a fixed value, never a time,
# a process id or a free amount.
# "show F" prints "F: <the file's first line>" or "F: <cat's error after its 'cat: F: ' prefix>".
export LC_ALL=C
d=$(mktemp -d) || exit 2
trap 'rm -rf "$d"' EXIT
cd "$d" || exit 2
show() {
  local o
  if o=$(cat "$1" 2>&1); then o=${o%%$'\n'*}; else o=${o#"cat: $1: "}; fi
  printf '%s: %s\n' "$1" "$o"
}

echo "== CPUs"
t=$(taskset -p $$)
echo "nproc $(nproc), nproc --all $(nproc --all), taskset ${t##*: }"
echo "getconf onln $(getconf _NPROCESSORS_ONLN) conf $(getconf _NPROCESSORS_CONF)"
for f in online possible present; do show /sys/devices/system/cpu/$f; done
echo "cpu directories in sysfs: $(ls -d /sys/devices/system/cpu/cpu[0-9]* | wc -l)"
echo "processors in cpuinfo: $(grep -c '^processor' /proc/cpuinfo), cpu lines in stat: $(grep -c '^cpu[0-9]' /proc/stat)"
echo "cpuinfo flags md5: $(grep -m1 '^flags' /proc/cpuinfo | md5sum | cut -c1-8)," \
  "fields: $(awk -F '\t*: ?' '/^$/ { exit } { printf "%s,", $1 }' /proc/cpuinfo)"
lscpu | grep -E '^(Architecture|CPU\(s\)|On-line CPU|Byte Order|Thread\(s\) per core|Core\(s\) per socket|Socket\(s\)|Vendor ID|NUMA node\(s\)|Address sizes):' | tr -s ' '

echo "== memory"
grep -E '^(MemTotal|SwapTotal|HugePages_Total|Hugepagesize):' /proc/meminfo | tr -s ' '
echo "meminfo fields: $(awk -F: '{ printf "%s%s", (NR > 1 ? " " : ""), $1 }' /proc/meminfo)"
echo "free total: $(free -b | awk '/^Mem:/ { print $2 }')"
echo "getconf pages $(getconf _PHYS_PAGES), size $(getconf PAGESIZE)"

echo "== limits and sysconf"
ulimit -a | tr -s ' '
for v in ARG_MAX CLK_TCK OPEN_MAX CHILD_MAX NGROUPS_MAX HOST_NAME_MAX LOGIN_NAME_MAX LEVEL1_DCACHE_LINESIZE; do
  echo "getconf $v $(getconf $v 2>&1)"
done
echo "getconf PATH_MAX / $(getconf PATH_MAX / 2>&1), NAME_MAX / $(getconf NAME_MAX / 2>&1)," \
  "NAME_MAX /tmp $(getconf NAME_MAX /tmp 2>&1), PIPE_BUF / $(getconf PIPE_BUF / 2>&1)"

echo "== /proc/sys"
for f in kernel/pid_max kernel/threads-max kernel/ngroups_max kernel/hostname kernel/osrelease kernel/ostype \
  kernel/randomize_va_space kernel/yama/ptrace_scope kernel/cap_last_cap kernel/overflowuid kernel/shmmax \
  kernel/shmall kernel/shmmni kernel/msgmax kernel/msgmnb kernel/msgmni kernel/sem kernel/perf_event_paranoid \
  kernel/random/poolsize fs/file-max fs/nr_open fs/inotify/max_user_watches fs/inotify/max_user_instances \
  fs/pipe-max-size fs/mqueue/msg_max fs/mqueue/queues_max fs/protected_symlinks fs/protected_hardlinks \
  vm/max_map_count vm/overcommit_memory vm/overcommit_ratio vm/swappiness net/core/somaxconn net/core/rmem_max \
  net/core/wmem_max net/ipv4/ip_local_port_range net/ipv4/tcp_fin_timeout net/ipv4/tcp_keepalive_time \
  net/ipv4/tcp_rmem net/ipv4/tcp_wmem; do
  show /proc/sys/$f | tr -s ' \t' '  '
done
b=$(cat /proc/sys/kernel/random/boot_id); u1=$(cat /proc/sys/kernel/random/uuid); u2=$(cat /proc/sys/kernel/random/uuid)
[[ $b =~ ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$ ]] && a=yes || a=no
[ -n "$u1" ] && [ "$u1" != "$u2" ] && n=yes || n=no
echo "boot_id a UUID: $a, uuid new at each read: $n"

echo "== cgroups and huge pages"
for f in /proc/self/cgroup /sys/fs/cgroup/cgroup.controllers /sys/fs/cgroup/cpu.max /sys/fs/cgroup/memory.max \
  /sys/kernel/mm/transparent_hugepage/enabled /sys/kernel/mm/transparent_hugepage/hpage_pmd_size \
  /sys/kernel/mm/transparent_hugepage/shmem_enabled /sys/devices/system/node/online \
  /sys/devices/system/cpu/cpu0/cache/index0/coherency_line_size; do
  show $f
done

echo "== /proc/self"
for f in auxv attr cgroup cmdline comm coredump_filter cpuset cwd environ exe fd fdinfo gid_map io limits loginuid \
  map_files maps mem mountinfo mounts mountstats net ns numa_maps oom_adj oom_score oom_score_adj pagemap personality \
  root sched schedstat sessionid setgroups smaps smaps_rollup stack stat statm status syscall task timers \
  timerslack_ns uid_map wchan; do
  [ -e /proc/self/$f ] || [ -L /proc/self/$f ] || echo "/proc/self/$f: absent"
done
echo "stat fields $(wc -w < /proc/self/stat), statm fields $(wc -w < /proc/self/statm)"
st=$'\n'$(cat /proc/self/status)
for k in Name Umask State Tgid Ngid Pid PPid TracerPid Uid Gid FDSize Groups NStgid NSpid NSpgid NSsid Kthread VmPeak \
  VmSize VmLck VmPin VmHWM VmRSS RssAnon RssFile RssShmem VmData VmStk VmExe VmLib VmPTE VmSwap HugetlbPages \
  CoreDumping THP_enabled untag_mask Threads SigQ SigPnd ShdPnd SigBlk SigIgn SigCgt CapInh CapPrm CapEff CapBnd \
  CapAmb NoNewPrivs Seccomp Seccomp_filters Speculation_Store_Bypass SpeculationIndirectBranch Cpus_allowed \
  Cpus_allowed_list Mems_allowed Mems_allowed_list voluntary_ctxt_switches nonvoluntary_ctxt_switches; do
  [[ $st == *$'\n'"$k:"* ]] || echo "status field $k: absent"
done
python3 - <<'PY'
import os
import resource
import time


def status():
    with open("/proc/self/status") as f:
        return dict(l.split(":\t", 1) for l in f.read().splitlines() if ":\t" in l)


def switches():
    return int(status()["voluntary_ctxt_switches"])


def ranges(cpus):
    out, run = [], []
    for c in sorted(cpus):
        if run and c == run[-1] + 1:
            run.append(c)
            continue
        if run:
            out.append(run)
        run = [c]
    if run:
        out.append(run)
    return ",".join(str(r[0]) if len(r) == 1 else "%d-%d" % (r[0], r[-1]) for r in out)


s0 = switches()
t0 = resource.getrusage(resource.RUSAGE_THREAD).ru_nvcsw
p0 = resource.getrusage(resource.RUSAGE_SELF).ru_nvcsw
for _ in range(5):
    time.sleep(0.01)
s1 = switches()
t1 = resource.getrusage(resource.RUSAGE_THREAD).ru_nvcsw
p1 = resource.getrusage(resource.RUSAGE_SELF).ru_nvcsw
print(f"five sleeps add five voluntary switches: status {s1 - s0 >= 5}, RUSAGE_THREAD {t1 - t0 >= 5}, RUSAGE_SELF {p1 - p0 >= 5}")
before = resource.getrusage(resource.RUSAGE_CHILDREN).ru_nvcsw
pid = os.fork()
if pid == 0:
    for _ in range(5):
        time.sleep(0.01)
    os._exit(0)
_, _, ru = os.wait4(pid, 0)
after = resource.getrusage(resource.RUSAGE_CHILDREN).ru_nvcsw
print(f"a child's voluntary switches: wait4 at least 5: {ru.ru_nvcsw >= 5}, RUSAGE_CHILDREN grew by them: {after - before == ru.ru_nvcsw}")
st = status()
aff = os.sched_getaffinity(0)
print(f"Cpus_allowed_list is the affinity: {st['Cpus_allowed_list'].strip() == ranges(aff)} Cpus_allowed {st['Cpus_allowed'].strip()} Mems_allowed_list {st['Mems_allowed_list'].strip()}")
last = max(aff)
os.sched_setaffinity(0, {last})
print(f"pinned to its last CPU: Cpus_allowed_list {status()['Cpus_allowed_list'].strip() == str(last)}, affinity {os.sched_getaffinity(0) == {last}}")
os.sched_setaffinity(0, aff)
print(f"VmExe {st['VmExe'].split()[0]} kB VmLib {st['VmLib'].split()[0]} kB")
PY
echo "limits rows: $(awk 'NR > 1 { sub(/  +.*/, ""); printf "%s,", $0 }' /proc/self/limits)"
echo "io fields: $(awk -F: '{ printf "%s%s", (NR > 1 ? " " : ""), $1 }' /proc/self/io 2>&1)"
for f in oom_score_adj loginuid sessionid personality timerslack_ns coredump_filter; do show /proc/self/$f; done
echo "mountinfo fields of /: $(awk '$5 == "/" { print NF; exit }' /proc/self/mountinfo)"
echo "auxv a multiple of 16: $(( $(wc -c < /proc/self/auxv) % 16 == 0 ))"
echo "uptime fields $(wc -w < /proc/uptime), loadavg fields $(wc -w < /proc/loadavg), stat has btime $(grep -c '^btime ' /proc/stat)"

echo "== names and users"
echo "uname $(uname -srmo), node $(uname -n), hostname $(hostname 2>/dev/null || cat /proc/sys/kernel/hostname)"
echo "id: $(id), whoami $(whoami), home $HOME, groups $(groups)"
echo "passwd of 1000: $(getent passwd 1000 | cut -d: -f1,6,7), group 5: $(getent group 5 | cut -d: -f1)"
(. /etc/os-release && echo "os-release: $ID $VERSION_ID")
echo "time zone: $(date +%Z 2>&1), Shanghai at 0: $(TZ=Asia/Shanghai date -d @0 +%H 2>&1)"

echo "== Python"
python3 - <<'PY'
import os
import platform
import resource
import shutil
import socket
import time

pcc = os.process_cpu_count() if hasattr(os, "process_cpu_count") else "n/a"
print("cpu_count", os.cpu_count(), "affinity", len(os.sched_getaffinity(0)), "process_cpu_count", pcc)
print("phys pages", os.sysconf("SC_PHYS_PAGES"), "onln", os.sysconf("SC_NPROCESSORS_ONLN"), "page", os.sysconf("SC_PAGE_SIZE"))
print("machine", platform.machine(), "libc", platform.libc_ver(), "node", socket.gethostname())
names = sorted(n for n in dir(resource) if n.startswith("RLIMIT_"))
print("rlimits", [(n, resource.getrlimit(getattr(resource, n))) for n in names])
v = os.statvfs("/")
print("statvfs / bsize", v.f_bsize, "frsize", v.f_frsize, "blocks", v.f_blocks, "namemax", v.f_namemax)
print("disk_usage total", shutil.disk_usage("/").total)
for name in ("CLOCK_REALTIME", "CLOCK_MONOTONIC", "CLOCK_BOOTTIME", "CLOCK_PROCESS_CPUTIME_ID",
             "CLOCK_THREAD_CPUTIME_ID", "CLOCK_MONOTONIC_RAW", "CLOCK_TAI"):
    try:
        print(name, "resolution", time.clock_getres(getattr(time, name)))
    except Exception as e:
        print(name, type(e).__name__)
for name, clock in (("CLOCK_REALTIME_COARSE", 5), ("CLOCK_MONOTONIC_COARSE", 6)):
    try:
        print(name, "resolution under 10 ms:", time.clock_getres(clock) < 0.01)
    except OSError as e:
        print(name, e.strerror)
print("monotonic", time.get_clock_info("monotonic").implementation, "time", time.get_clock_info("time").implementation)
print("getrandom", len(os.getrandom(16, os.GRND_NONBLOCK)), "loadavg", len(os.getloadavg()))
PY

echo "== Node.js"
node -e '
const os = require("os");
const v8 = require("v8");
const cpus = os.cpus();
console.log("cpus", cpus.length, "availableParallelism", os.availableParallelism(), "model given", cpus.length > 0 && cpus[0].model.length > 0);
console.log("totalmem", os.totalmem(), "freemem above 0", os.freemem() > 0, "loadavg", os.loadavg().length);
console.log("platform", os.platform(), os.arch(), os.release(), os.endianness(), "host", os.hostname());
console.log("user", os.userInfo().username, "homedir", os.homedir(), "tmpdir", os.tmpdir());
console.log("interfaces", Object.keys(os.networkInterfaces()).sort().join(","));
const cm = typeof process.constrainedMemory === "function" ? process.constrainedMemory() : "n/a";
console.log("heap_size_limit", v8.getHeapStatistics().heap_size_limit, "constrainedMemory", cm);
console.log("resourceUsage keys", Object.keys(process.resourceUsage()).length);
'

echo "== Go"
mkdir g
cat > g/main.go <<'GO'
package main

import (
	"fmt"
	"os"
	"runtime"
)

func main() {
	h, _ := os.Hostname()
	fmt.Println("NumCPU", runtime.NumCPU(), "GOMAXPROCS", runtime.GOMAXPROCS(0), "host", h, "page", os.Getpagesize())
}
GO
(cd g && GOFLAGS=-mod=mod GOCACHE="$d/gocache" go run main.go 2>&1)

echo "== the JVM"
flags=' ActiveProcessorCount ParallelGCThreads ConcGCThreads CICompilerCount MaxHeapSize InitialHeapSize UseContainerSupport UseSerialGC UseG1GC MaxRAM LargePageSizeInBytes UseTransparentHugePages '
java -XX:+PrintFlagsFinal -version 2>/dev/null | awk -v f="$flags" 'index(f, " " $2 " ") { print $2, $4 }'
java -XshowSettings:system -version 2>&1 | sed -n '/^Operating System Metrics/,/^$/p' | grep -v -E 'version|Runtime|VM' | tr -s ' '

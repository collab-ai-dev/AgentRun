# census: compare=output
# What programs read about the machine to size themselves, and what system tools print of it: the
# count of CPUs by each way that glibc, Python, Node.js, Go and the JVM count them, the memory, the
# limits, sysconf, the settings of /proc/sys that servers and runtimes read, the cgroup and
# transparent huge page settings that the JVM, Go and Rust read, the clocks' resolution, the names
# and the users, and which files of /proc/self exist. A runtime that counts other CPUs or other
# memory in the sandbox than on the machine sizes its heap and its threads wrong. Each line is the
# same in the sandbox as on the guest it runs on: a count, a name or a fixed value, never a time,
# a process id or a free amount.
# "show F" prints "F: <the file's first line>" or "F: <cat's error after its 'cat: F: ' prefix>",
# with runs of blanks squeezed to one space.
d=$(mktemp -d) || exit 2; trap 'rm -rf "$d"' EXIT
show() {
  local o
  if o=$(cat "$1" 2>&1); then o=${o%%$'\n'*}; else o=${o#"cat: $1: "}; fi
  printf '%s: %s\n' "$1" "$o" | tr -s ' \t' '  '
}

echo "== CPUs"
echo "nproc $(nproc), nproc --all $(nproc --all), taskset $(taskset -p $$ | awk '{ print $NF }')"
echo "getconf onln $(getconf _NPROCESSORS_ONLN) conf $(getconf _NPROCESSORS_CONF)"
for f in online possible present; do show /sys/devices/system/cpu/$f; done
echo "cpu directories in sysfs: $(ls -d /sys/devices/system/cpu/cpu[0-9]* | wc -l)"
echo "processors in cpuinfo: $(grep -c '^processor' /proc/cpuinfo), cpu lines in stat: $(grep -c '^cpu[0-9]' /proc/stat)"
echo "cpuinfo flags md5: $(grep -m1 '^flags' /proc/cpuinfo | md5sum | cut -c1-8)," \
  "fields: $(awk -F '\t*: ?' '/^$/ { exit } { printf "%s,", $1 }' /proc/cpuinfo)"
lscpu | grep -E '^ *(Architecture|CPU op-mode\(s\)|Address sizes|Byte Order|CPU\(s\)|On-line CPU\(s\) list|Vendor ID|Model name|Thread\(s\) per core|Core\(s\) per socket|Socket\(s\)|NUMA node\(s\)|NUMA node0 CPU\(s\)):' | tr -s ' '

echo "== memory"
grep -E '^(MemTotal|SwapTotal|HugePages_Total|Hugepagesize):' /proc/meminfo | tr -s ' '
echo "meminfo fields: $(awk -F: '{ printf "%s,", $1 }' /proc/meminfo)"
echo "free total: $(free -k | awk '/^Mem:/ { print $2 }')"
echo "getconf pages $(getconf _PHYS_PAGES), size $(getconf PAGESIZE)"

echo "== limits and sysconf"
ulimit -a | tr -s ' '
for v in ARG_MAX CHILD_MAX OPEN_MAX CLK_TCK NGROUPS_MAX HOST_NAME_MAX LOGIN_NAME_MAX STREAM_MAX; do echo "getconf $v $(getconf $v)"; done
echo "getconf PATH_MAX / $(getconf PATH_MAX /), NAME_MAX / $(getconf NAME_MAX /), NAME_MAX /tmp $(getconf NAME_MAX /tmp)," \
  "PIPE_BUF / $(getconf PIPE_BUF /)"

echo "== /proc/sys"
for f in kernel/osrelease kernel/ostype kernel/hostname kernel/domainname kernel/pid_max kernel/threads-max \
  kernel/ngroups_max kernel/overflowuid kernel/overflowgid kernel/cap_last_cap kernel/randomize_va_space \
  kernel/perf_event_paranoid kernel/shmmax kernel/shmall kernel/shmmni kernel/sem kernel/msgmax kernel/msgmnb \
  kernel/msgmni kernel/keys/maxkeys kernel/keys/maxbytes kernel/random/poolsize vm/overcommit_memory \
  vm/overcommit_ratio vm/max_map_count vm/mmap_min_addr fs/file-max fs/nr_open fs/pipe-max-size fs/aio-max-nr \
  fs/inotify/max_user_watches fs/inotify/max_user_instances fs/inotify/max_queued_events fs/mqueue/msg_max \
  fs/mqueue/msgsize_max fs/mqueue/queues_max fs/suid_dumpable net/core/somaxconn net/ipv4/ip_local_port_range \
  net/ipv4/ping_group_range user/max_user_namespaces; do
  show /proc/sys/$f
done
b=$(cat /proc/sys/kernel/random/boot_id); u1=$(cat /proc/sys/kernel/random/uuid); u2=$(cat /proc/sys/kernel/random/uuid)
[[ $b =~ ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$ ]] && a=yes || a=no
[ -n "$u1" ] && [ "$u1" != "$u2" ] && n=yes || n=no
echo "boot_id a UUID: $a, uuid new at each read: $n"

echo "== cgroups and huge pages"
show /proc/self/cgroup
for f in fs/cgroup/cgroup.controllers fs/cgroup/cpu.max fs/cgroup/memory.max kernel/mm/transparent_hugepage/enabled \
  kernel/mm/transparent_hugepage/defrag kernel/mm/transparent_hugepage/shmem_enabled \
  kernel/mm/transparent_hugepage/hpage_pmd_size kernel/mm/hugepages/hugepages-2048kB/nr_hugepages; do
  show /sys/$f
done

echo "== /proc/self"
for f in cmdline comm environ maps smaps smaps_rollup stat statm status limits mounts mountinfo cgroup oom_score_adj \
  uid_map gid_map setgroups auxv io oom_score coredump_filter personality loginuid sessionid timerslack_ns cpuset fd \
  fdinfo net ns cwd root exe task mem attr map_files mountstats numa_maps oom_adj pagemap sched schedstat stack \
  syscall timers wchan; do
  [ -e /proc/self/$f ] || echo "/proc/self/$f: absent"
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
    with open("/proc/thread-self/status") as f:
        return dict(l.split(":\t", 1) for l in f.read().splitlines() if ":\t" in l)


def cpus(text):
    out = set()
    for part in text.strip().split(","):
        a, _, b = part.partition("-")
        out.update(range(int(a), int(b or a) + 1))
    return out


r0 = resource.getrusage(resource.RUSAGE_THREAD).ru_nvcsw
s = int(status()["voluntary_ctxt_switches"])
r1 = resource.getrusage(resource.RUSAGE_THREAD).ru_nvcsw
own = resource.getrusage(resource.RUSAGE_SELF).ru_nvcsw
print(f"voluntary switches: status within RUSAGE_THREAD: {r0 <= s <= r1}, RUSAGE_SELF at least: {own >= r1}")
before = resource.getrusage(resource.RUSAGE_CHILDREN).ru_nvcsw
pid = os.fork()
if pid == 0:
    for _ in range(5):
        time.sleep(0.01)
    os._exit(0)
_, _, ru = os.wait4(pid, 0)
after = resource.getrusage(resource.RUSAGE_CHILDREN).ru_nvcsw
print(f"a child's voluntary switches: wait4 at least 5: {ru.ru_nvcsw >= 5}, RUSAGE_CHILDREN grew by them: {after - before == ru.ru_nvcsw}")
aff = os.sched_getaffinity(0)
print(f"Cpus_allowed_list is the affinity: {cpus(status()['Cpus_allowed_list']) == aff}")
last = max(aff)
os.sched_setaffinity(0, {last})
print(f"pinned to its last CPU: Cpus_allowed_list {cpus(status()['Cpus_allowed_list']) == {last}}, affinity {os.sched_getaffinity(0) == {last}}")
os.sched_setaffinity(0, aff)
st = status()
print(f"VmExe {st['VmExe'].split()[0]} kB, VmLib {st['VmLib'].split()[0]} kB")
PY
echo "limits rows: $(awk 'NR > 1 { sub(/  +.*/, ""); printf "%s,", $0 }' /proc/self/limits)"
echo "io fields: $(awk -F: '{ printf "%s%s", (NR > 1 ? "," : ""), $1 }' /proc/self/io)"
for f in comm oom_score_adj coredump_filter timerslack_ns personality setgroups; do show /proc/self/$f; done
echo "mountinfo fields of /: $(awk '$5 == "/" { print NF; exit }' /proc/self/mountinfo)"
echo "auxv a multiple of 16: $(( $(wc -c < /proc/self/auxv) % 16 == 0 ))"
echo "uptime fields $(wc -w < /proc/uptime), loadavg fields $(wc -w < /proc/loadavg), stat has btime $(grep -c '^btime ' /proc/stat)"

echo "== names and users"
echo "uname $(uname -srmo), node $(uname -n), hostname $(hostname 2>/dev/null || cat /proc/sys/kernel/hostname)"
echo "id: $(id), whoami $(whoami), home $HOME, groups $(groups)"
echo "passwd of 1000: $(getent passwd 1000 | cut -d: -f1,6,7), group 5: $(getent group 5 | cut -d: -f1)"
(. /etc/os-release && echo "os-release: $ID $VERSION_ID")
echo "time zone: $(date +%Z), Shanghai at 0: $(TZ=Asia/Shanghai date -d @0 +%H)"

echo "== Python"
python3 - <<'PY'
import os
import platform
import resource
import shutil
import time

pcc = os.process_cpu_count() if hasattr(os, "process_cpu_count") else "n/a"
print("cpu_count", os.cpu_count(), "affinity", len(os.sched_getaffinity(0)), "process_cpu_count", pcc)
print("phys pages", os.sysconf("SC_PHYS_PAGES"), "onln", os.sysconf("SC_NPROCESSORS_ONLN"), "page", os.sysconf("SC_PAGE_SIZE"))
print("machine", platform.machine(), "libc", platform.libc_ver(), "node", platform.node())
names = ("RLIMIT_NOFILE", "RLIMIT_NPROC", "RLIMIT_STACK", "RLIMIT_AS", "RLIMIT_CORE", "RLIMIT_MEMLOCK", "RLIMIT_SIGPENDING")
print("rlimits", [resource.getrlimit(getattr(resource, n)) for n in names])
v = os.statvfs("/")
print("statvfs / bsize", v.f_bsize, "frsize", v.f_frsize, "blocks", v.f_blocks, "namemax", v.f_namemax)
print("disk_usage total", shutil.disk_usage("/").total)
for name in ("CLOCK_REALTIME", "CLOCK_MONOTONIC", "CLOCK_PROCESS_CPUTIME_ID", "CLOCK_THREAD_CPUTIME_ID",
             "CLOCK_MONOTONIC_RAW", "CLOCK_BOOTTIME", "CLOCK_TAI"):
    try:
        print(name, "resolution", time.clock_getres(getattr(time, name)))
    except Exception as e:
        print(name, repr(e))
for name, clock in (("CLOCK_REALTIME_COARSE", 5), ("CLOCK_MONOTONIC_COARSE", 6)):
    print(name, "resolution under 10 ms:", time.clock_getres(clock) < 0.01)
print("monotonic", time.get_clock_info("monotonic").implementation, "time", time.get_clock_info("time").implementation)
print("getrandom", len(os.getrandom(16)), "loadavg", len(os.getloadavg()))
PY

echo "== Node.js"
node -e '
const os = require("os");
console.log("cpus", os.cpus().length, "availableParallelism", os.availableParallelism());
console.log("platform", os.platform(), os.arch(), os.release(), os.endianness(), "host", os.hostname());
console.log("totalmem", os.totalmem());
const u = os.userInfo();
console.log("userInfo", u.username, u.uid, u.gid, u.homedir, u.shell);
console.log("homedir", os.homedir(), "tmpdir", os.tmpdir(), "type", os.type(), "machine", os.machine());
console.log("priority", os.getPriority(), "loadavg", os.loadavg().length);
console.log("signals", Object.keys(os.constants.signals).length, "errnos", Object.keys(os.constants.errno).length);
'

echo "== Go"
cat > "$d/main.go" <<'GO'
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
(cd "$d" && go run main.go 2>&1)

echo "== the JVM"
flags=' ActiveProcessorCount CICompilerCount ConcGCThreads InitialHeapSize MaxHeapSize MaxRAM ParallelGCThreads UseContainerSupport UseG1GC UseSerialGC UseLargePages UseTransparentHugePages '
java -XX:+PrintFlagsFinal -version 2>/dev/null | awk -v f="$flags" 'index(f, " " $2 " ") { print $2, $4 }'
java -XshowSettings:system -version 2>&1 | sed -n '/^Operating System Metrics/,/^$/p' | tr -s ' '

#!/usr/bin/env bash
# A node's memory, once a second, read from outside its processes.
#
# Each sample holds:
#   - the sum over the node's VMMs of their proportional set size, split into the anonymous memory a
#     guest owns and the file pages it maps (and shared memory);
#   - the proportional set size of the node's remote process together with everything it started;
#   - the host's available memory and page cache beside them: a page cache the guests share belongs
#     to nobody's PSS in full and shows only there;
#   - the kernel's own memory, which is in no process's set and which every guest adds to: slab,
#     stacks, page tables (those of KVM among them) and the memory of each CPU, and the cgroups of
#     the node's tree that are removed and still charged;
#   - CPU time as totals that only grow: the host's busy and total ticks, the VMM cgroup tree's
#     usage, and each watched process's ticks;
#   - every fifth sample, the bytes under each named directory (a walk of a node's data costs more
#     than the rest of a sample, so it is not taken every second).
#
# The remote process's peak is taken from its VmHWM, reset as the run starts (--reset-peak), since
# a once-a-second sample misses a peak shorter than a second.
#
# A VMM is the node's when its comm is a VMM's and, with --cgroup, its cgroup lies in that tree;
# without it, when its working directory, its root or its command line lies under one of the
# --node-dir directories.
#
# Output: --out FILE, a tab-separated table with a header row, and FILE's stem + .summary.json with
# the peaks, minima and CPU deltas.
#
# Beside them, with the remote process's metrics, its decoded cache's held bytes
# (agentrun_remote_decoded_cache_held_bytes), and with the control and network processes' IDs,
# their CPU ticks.
#
# Sourced, the file defines the library and runs nothing:
#   memory_require                     the host has what sampling needs
#   memory_start <directory> <tag> <cgroup tree> <pid of the node's remote process>
#                [metrics=<the remote process's metrics URL>] [node=<pid of the control process>]
#                [net=<pid of the network process>] [disk.<name>=<directory>]...
#                                      samples to <directory>/<tag>.tsv in the background, back
#                                      once the first sample is written
#   memory_stop <directory> <tag>      takes a last sample and ends the sampler
#   memory_table <directory> <tag> <table>
#                                      appends the tag's summary to the table, one row
# Run, it is the command line below, which ends at --stop-file's appearance, after --duration
# seconds, or on SIGINT/SIGTERM, each after a last sample.

_memory_usage() {
  cat >&2 <<'EOF'
usage: scripts/host-memory.sh --out FILE --node-dir DIR [--node-dir DIR...] [--remote-pid PID]
         [--cgroup DIR] [--dir DIR...] [--interval SECS] [--walk-every N] [--reset-peak]
         [--stop-file FILE] [--duration SECS] [--vmm-comm NAME...]

  --out FILE        the samples (TSV); the summary goes beside it as <stem>.summary.json
  --node-dir DIR    a directory the node's VMMs work under (its system directory); repeatable
  --remote-pid PID  the node's remote process; its descendants are counted with it
  --cgroup DIR      the node's VMM cgroup tree: a VMM is the node's when its cgroup lies in it
                    [without it, by --node-dir, and the tree is the common parent of its VMMs']
  --dir DIR         a directory whose size is walked every --walk-every samples; repeatable
  --interval SECS   [1]
  --walk-every N    [5]
  --reset-peak      reset the remote process's VmHWM as sampling starts
  --stop-file FILE  end once this file exists
  --duration SECS   end after this long
  --vmm-comm NAME   a VMM's process name [firecracker, cloud-hypervisor]; repeatable
  --metrics URL     the remote process's metrics endpoint: its decoded cache's held bytes
  --node-pid PID    the control process: its CPU ticks
  --net-pid PID     the network process: its CPU ticks
EOF
}

memory_require() {
  if declare -F acc_require_host > /dev/null; then
    acc_require_host python3
    return
  fi
  [[ $(uname -s) == Linux ]] || { echo "host-memory: it reads /proc: Linux only" >&2; return 1; }
  # Another account's smaps_rollup and VmHWM need the reader to be root.
  (( EUID == 0 )) || { echo "host-memory: it reads other accounts' processes: run it as root" >&2; return 1; }
  command -v python3 > /dev/null || { echo "host-memory: it needs python3" >&2; return 1; }
}

# _memory_parse <options...>: checks the options and sets _memory_out and _memory_args, the
# sampler's own; status 2 on a usage error.
_memory_parse() {
  local out="" remote_pid="" cgroup="" interval=1 walk_every=5 reset_peak=0 stop_file="" duration="" dir
  local metrics="" node_pid="" net_pid=""
  local -a node_dirs=() dirs=() comms=()
  while (( $# > 0 )); do
    case $1 in
      --out|--node-dir|--remote-pid|--cgroup|--dir|--interval|--walk-every|--stop-file|--duration|--vmm-comm|--metrics|--node-pid|--net-pid)
        [[ $# -ge 2 && -n $2 ]] || { echo "host-memory: $1 needs a value" >&2; return 2; } ;;
    esac
    case $1 in
      --out) out=$2; shift 2 ;;
      --node-dir) node_dirs+=("$2"); shift 2 ;;
      --remote-pid) remote_pid=$2; shift 2 ;;
      --cgroup) cgroup=$2; shift 2 ;;
      --dir) dirs+=("$2"); shift 2 ;;
      --interval) interval=$2; shift 2 ;;
      --walk-every) walk_every=$2; shift 2 ;;
      --reset-peak) reset_peak=1; shift ;;
      --stop-file) stop_file=$2; shift 2 ;;
      --duration) duration=$2; shift 2 ;;
      --vmm-comm) comms+=("$2"); shift 2 ;;
      --metrics) metrics=$2; shift 2 ;;
      --node-pid) node_pid=$2; shift 2 ;;
      --net-pid) net_pid=$2; shift 2 ;;
      -h|--help) return 2 ;;
      *) echo "host-memory: unknown argument: $1" >&2; return 2 ;;
    esac
  done
  [[ -n ${out} ]] || { echo "host-memory: --out is required" >&2; return 2; }
  (( ${#node_dirs[@]} > 0 )) || [[ -n ${cgroup} ]] || { echo "host-memory: --node-dir or --cgroup is required" >&2; return 2; }
  [[ -z ${remote_pid} || ${remote_pid} =~ ^[1-9][0-9]*$ ]] || { echo "host-memory: --remote-pid takes a process ID" >&2; return 2; }
  [[ -z ${node_pid} || ${node_pid} =~ ^[1-9][0-9]*$ ]] || { echo "host-memory: --node-pid takes a process ID" >&2; return 2; }
  [[ -z ${net_pid} || ${net_pid} =~ ^[1-9][0-9]*$ ]] || { echo "host-memory: --net-pid takes a process ID" >&2; return 2; }
  [[ -z ${metrics} || ${metrics} == http://* ]] || { echo "host-memory: --metrics takes an http:// URL" >&2; return 2; }
  [[ ${interval} =~ ^[0-9]+(\.[0-9]+)?$ ]] || { echo "host-memory: --interval takes seconds" >&2; return 2; }
  [[ ${walk_every} =~ ^[1-9][0-9]*$ ]] || { echo "host-memory: --walk-every takes a positive count" >&2; return 2; }
  [[ -z ${duration} || ${duration} =~ ^[0-9]+(\.[0-9]+)?$ ]] || { echo "host-memory: --duration takes seconds" >&2; return 2; }
  [[ -z ${cgroup} || -d ${cgroup} ]] || { echo "host-memory: ${cgroup} is no cgroup" >&2; return 1; }
  [[ -z ${remote_pid} ]] || [[ -d /proc/${remote_pid} ]] || { echo "host-memory: process ${remote_pid} is not running" >&2; return 1; }
  (( ${#comms[@]} > 0 )) || comms=(firecracker cloud-hypervisor)
  _memory_out=${out}
  _memory_args=(--out "${out}" --interval "${interval}" --walk-every "${walk_every}")
  for dir in "${node_dirs[@]}"; do _memory_args+=(--node-dir "$(realpath -m "${dir}")"); done
  for dir in "${dirs[@]}"; do _memory_args+=(--dir "${dir}"); done
  for dir in "${comms[@]}"; do _memory_args+=(--vmm-comm "${dir}"); done
  [[ -z ${remote_pid} ]] || _memory_args+=(--remote-pid "${remote_pid}")
  [[ -z ${cgroup} ]] || _memory_args+=(--cgroup "$(realpath -m "${cgroup}")")
  [[ -z ${stop_file} ]] || _memory_args+=(--stop-file "${stop_file}")
  [[ -z ${duration} ]] || _memory_args+=(--duration "${duration}")
  (( ! reset_peak )) || _memory_args+=(--reset-peak)
  [[ -z ${metrics} ]] || _memory_args+=(--metrics "${metrics}")
  [[ -z ${node_pid} ]] || _memory_args+=(--node-pid "${node_pid}")
  [[ -z ${net_pid} ]] || _memory_args+=(--net-pid "${net_pid}")
}

memory_start() {
  local directory=$1 tag=$2 tree=$3 remote_pid=$4 out pid waited=0 word
  local -a options=()
  [[ -n ${directory} && -n ${tag} && -n ${tree} ]] \
    || { echo "memory_start <directory> <tag> <cgroup tree> <remote pid> [key=value...]" >&2; return 1; }
  shift 4
  # A tree is named under the cgroup mount, or given as its path.
  [[ ${tree} == /* ]] || tree="${ACC_CGROUP_MOUNT:-/sys/fs/cgroup}/${tree}"
  out="${directory}/${tag}.tsv"
  options=(--out "${out}" --cgroup "${tree}" --reset-peak)
  [[ -z ${remote_pid} || ${remote_pid} == 0 ]] || options+=(--remote-pid "${remote_pid}")
  for word in "$@"; do
    case ${word} in
      metrics=*) options+=(--metrics "${word#metrics=}") ;;
      node=*) [[ -z ${word#node=} ]] || options+=(--node-pid "${word#node=}") ;;
      net=*) [[ -z ${word#net=} ]] || options+=(--net-pid "${word#net=}") ;;
      disk.*=*) options+=(--dir "${word#*=}") ;;
      *) echo "memory_start: ${word} is none of metrics=, node=, net=, disk.<name>=" >&2; return 1 ;;
    esac
  done
  _memory_parse "${options[@]}" || return 1
  mkdir -p "${directory}" || return 1
  rm -f "${out}" "${out}.stop"
  _memory_sampler "${_memory_args[@]}" --stop-file "${out}.stop" > "${directory}/${tag}.memory.log" 2>&1 &
  pid=$!
  echo "${pid}" > "${out}.pid"
  # Back once the first sample is written: what follows is sampled.
  while (( waited < 300 )); do
    [[ $(wc -l < "${out}" 2> /dev/null || echo 0) -ge 2 ]] && return 0
    kill -0 "${pid}" 2> /dev/null || { echo "host-memory: the sampler ended: $(tail -n 2 "${directory}/${tag}.memory.log")" >&2; return 1; }
    sleep 0.1
    waited=$((waited + 1))
  done
  echo "host-memory: no first sample within 30 s" >&2
  return 1
}

memory_stop() {
  local out="$1/$2.tsv" pid waited=0
  [[ -f ${out}.pid ]] || return 0
  pid=$(cat "${out}.pid")
  touch "${out}.stop"
  while kill -0 "${pid}" 2> /dev/null && (( waited < 1200 )); do sleep 0.1; waited=$((waited + 1)); done
  kill -0 "${pid}" 2> /dev/null && { kill -TERM "${pid}" 2> /dev/null; echo "host-memory: the sampler of ${out} was ended" >&2; }
  wait "${pid}" 2> /dev/null
  rm -f "${out}.pid" "${out}.stop"
}

memory_table() {
  local directory=$1 tag=$2 table=$3
  python3 -I - "${table}" "${tag}" "${directory}/${tag}.tsv" <<'PY'
import json, os, sys

table, label, out = sys.argv[1:4]
stem = out[: -len(".tsv")] if out.endswith(".tsv") else out
try:
    with open(stem + ".summary.json", encoding="utf-8") as handle:
        summary = json.load(handle)
except (OSError, ValueError):
    sys.exit(1)
peak, low, growth = summary.get("peak") or {}, summary.get("min") or {}, summary.get("growth") or {}
columns = [
    ("samples", summary.get("samples")),
    ("vmms_peak", peak.get("vmms")),
    ("vmm_pss_peak_kib", peak.get("vmm_pss_kib")),
    ("vmm_pss_anon_peak_kib", peak.get("vmm_pss_anon_kib")),
    ("vmm_pss_file_peak_kib", peak.get("vmm_pss_file_kib")),
    ("remote_pss_peak_kib", peak.get("remote_pss_kib")),
    ("remote_hwm_kib", summary.get("remote_hwm_kib")),
    ("cached_peak_kib", peak.get("cached_kib")),
    ("mem_available_min_kib", low.get("mem_available_kib")),
    ("dirs_bytes_peak", peak.get("dirs_bytes")),
    ("host_busy_fraction", summary.get("host_busy_fraction")),
    ("remote_cpu_ticks", growth.get("remote_cpu_ticks")),
    ("vmm_cgroup_usage_usec", growth.get("vmm_cgroup_usage_usec")),
    ("node_cpu_ticks", growth.get("node_cpu_ticks")),
    ("net_cpu_ticks", growth.get("net_cpu_ticks")),
    ("decoded_cache_held_peak_bytes", peak.get("decoded_cache_held_bytes")),
    ("slab_peak_kib", peak.get("slab_kib")),
    ("slab_unreclaim_peak_kib", peak.get("slab_unreclaim_kib")),
    ("kernel_stack_peak_kib", peak.get("kernel_stack_kib")),
    ("page_tables_peak_kib", peak.get("page_tables_kib")),
    ("sec_page_tables_peak_kib", peak.get("sec_page_tables_kib")),
    ("percpu_peak_kib", peak.get("percpu_kib")),
    ("dying_cgroups_peak", peak.get("dying_cgroups")),
]
new = not os.path.exists(table) or os.path.getsize(table) == 0
with open(table, "a", encoding="utf-8") as handle:
    if new:
        handle.write("\t".join(["cell"] + [name for name, _ in columns]) + "\n")
    values = ["-" if value is None else str(value) for _, value in columns]
    handle.write("\t".join([label.replace("\t", " ")] + values) + "\n")
PY
}

# _memory_sampler <the sampler's options>: samples in the foreground.
_memory_sampler() {
  python3 -I - "$@" <<'PY'
import argparse
import json
import os
import signal
import sys
import time

parser = argparse.ArgumentParser()
parser.add_argument("--out", required=True)
parser.add_argument("--node-dir", action="append", default=[])
parser.add_argument("--dir", action="append", default=[])
parser.add_argument("--vmm-comm", action="append", default=[])
parser.add_argument("--remote-pid", type=int)
parser.add_argument("--cgroup")
parser.add_argument("--interval", type=float, default=1.0)
parser.add_argument("--walk-every", type=int, default=5)
parser.add_argument("--reset-peak", action="store_true")
parser.add_argument("--stop-file")
parser.add_argument("--duration", type=float)
parser.add_argument("--metrics")
parser.add_argument("--node-pid", type=int)
parser.add_argument("--net-pid", type=int)
opts = parser.parse_args()

# The kernel keeps a comm of 15 bytes: cloud-hypervisor reads as cloud-hyperviso.
COMMS = {name[:15] for name in opts.vmm_comm}
NODE_DIRS = [os.path.realpath(path) for path in opts.node_dir]
CGROUP_ROOT = "/sys/fs/cgroup"
stopping = False


def stop(*_):
    global stopping
    stopping = True


signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)


def read(path):
    try:
        with open(path, encoding="utf-8", errors="replace") as handle:
            return handle.read()
    except OSError:
        return None


def processes():
    """Every process: pid -> (ppid, comm, state, user+system ticks)."""
    table = {}
    for name in os.listdir("/proc"):
        if not name.isdigit():
            continue
        stat = read(f"/proc/{name}/stat")
        if not stat:
            continue
        close = stat.rfind(")")
        comm = stat[stat.find("(") + 1 : close]
        fields = stat[close + 2 :].split()
        try:
            table[int(name)] = (int(fields[1]), comm, fields[0], int(fields[11]) + int(fields[12]))
        except (IndexError, ValueError):
            continue
    return table


def under_node(pid):
    for link in ("cwd", "root"):
        try:
            target = os.readlink(f"/proc/{pid}/{link}")
        except OSError:
            continue
        if any(target == d or target.startswith(d + "/") for d in NODE_DIRS):
            return True
    command = (read(f"/proc/{pid}/cmdline") or "").replace("\0", " ")
    return any(d in command for d in NODE_DIRS)


GAUGES = ("agentrun_remote_decoded_cache_held_bytes",)


def gauges():
    """The remote process's gauges, summed over their series; empty where it does not answer."""
    import urllib.request

    found = {}
    try:
        with urllib.request.urlopen(opts.metrics.rstrip("/") + "/metrics", timeout=2) as response:
            body = response.read().decode("utf-8", "replace")
    except (OSError, ValueError):
        return found
    for line in body.splitlines():
        name = line.split("{", 1)[0].split(" ", 1)[0]
        if name in GAUGES:
            try:
                found[name] = found.get(name, 0) + float(line.rsplit(" ", 1)[1])
            except (IndexError, ValueError):
                continue
    return found


def in_tree(pid):
    path = cgroup_of(pid)
    return bool(path) and (path == opts.cgroup or path.startswith(opts.cgroup.rstrip("/") + "/"))


def rollup(pid):
    """The process's smaps_rollup, in KiB."""
    values = {}
    for line in (read(f"/proc/{pid}/smaps_rollup") or "").splitlines():
        parts = line.split()
        if len(parts) >= 2 and parts[0].endswith(":") and parts[1].isdigit():
            values[parts[0][:-1]] = int(parts[1])
    return values


def status_kib(pid, key):
    for line in (read(f"/proc/{pid}/status") or "").splitlines():
        if line.startswith(key + ":"):
            return int(line.split()[1])
    return None


def meminfo():
    values = {}
    for line in (read("/proc/meminfo") or "").splitlines():
        parts = line.split()
        if len(parts) >= 2:
            values[parts[0].rstrip(":")] = int(parts[1])
    return values


def host_ticks():
    fields = [int(x) for x in (read("/proc/stat") or "cpu 0").splitlines()[0].split()[1:]]
    fields += [0] * (8 - len(fields))
    user, nice, system, idle, iowait, irq, softirq, steal = fields[:8]
    busy = user + nice + system + irq + softirq + steal
    return busy, busy + idle + iowait


def cgroup_of(pid):
    for line in (read(f"/proc/{pid}/cgroup") or "").splitlines():
        if line.startswith("0::"):
            return CGROUP_ROOT + line[3:]
    return None


def common_parent(paths):
    parents = [os.path.dirname(path) for path in paths if path]
    if not parents:
        return None
    common = os.path.commonpath(parents)
    return common if common.startswith(CGROUP_ROOT) and common != CGROUP_ROOT else None


def cgroup_usage(path):
    for line in (read(os.path.join(path, "cpu.stat")) or "").splitlines():
        if line.startswith("usage_usec "):
            return int(line.split()[1])
    return None


def descendants(table, root):
    children = {}
    for pid, (ppid, _, _, _) in table.items():
        children.setdefault(ppid, []).append(pid)
    found, queue = [], [root]
    while queue:
        pid = queue.pop()
        if pid in table:
            found.append(pid)
            queue.extend(children.get(pid, []))
    return found


def walk(paths):
    """Bytes allocated under each directory, each inode once."""
    seen, total = set(), 0
    for path in paths:
        for top, _, files in os.walk(path):
            for name in files:
                try:
                    st = os.lstat(os.path.join(top, name))
                except OSError:
                    continue
                if (st.st_dev, st.st_ino) in seen:
                    continue
                seen.add((st.st_dev, st.st_ino))
                total += st.st_blocks * 512
    return total


# The columns of the host's kernel and anonymous memory, by their names in /proc/meminfo.
KERNEL = {
    "anon_pages_kib": "AnonPages", "slab_kib": "Slab", "slab_unreclaim_kib": "SUnreclaim",
    "kernel_stack_kib": "KernelStack", "page_tables_kib": "PageTables",
    "sec_page_tables_kib": "SecPageTables", "percpu_kib": "Percpu",
}


def dying(path):
    """The removed cgroups below `path` whose memory is still charged; a kernel before 6.12 tells
    those of every controller only."""
    values = dict(line.split() for line in (read(os.path.join(path, "cgroup.stat")) or "").splitlines())
    found = values.get("nr_dying_subsys_memory", values.get("nr_dying_descendants"))
    return None if found is None else int(found)


COLUMNS = [
    "time_ms", "vmms", "vmm_pss_kib", "vmm_pss_anon_kib", "vmm_pss_file_kib", "vmm_pss_shmem_kib",
    "vmm_rss_kib", "vmm_cpu_ticks", "remote_procs", "remote_pss_kib", "remote_pss_anon_kib",
    "remote_pss_file_kib", "remote_rss_kib", "remote_hwm_kib", "remote_cpu_ticks",
    "mem_available_kib", "cached_kib", "host_busy_ticks", "host_total_ticks",
    "vmm_cgroup_usage_usec", "dirs_bytes", "decoded_cache_held_bytes", "node_cpu_ticks", "net_cpu_ticks",
    *KERNEL, "dying_cgroups",
]

if opts.reset_peak and opts.remote_pid:
    # Writing 5 to clear_refs resets the peak resident set the kernel keeps as VmHWM.
    try:
        with open(f"/proc/{opts.remote_pid}/clear_refs", "w", encoding="ascii") as handle:
            handle.write("5")
    except OSError as error:
        print(f"host-memory: could not reset the remote process's peak: {error}", file=sys.stderr)

known = {}
cgroup = opts.cgroup
summary = {"samples": 0, "peak": {}, "min": {}, "first": None, "last": None}
start = time.monotonic()
sample = 0
with open(opts.out, "w", encoding="utf-8") as table_out:
    table_out.write("\t".join(COLUMNS) + "\n")
    while True:
        tick = time.monotonic()
        table = processes()
        vmms = []
        for pid, (_, comm, state, _) in table.items():
            # A content-addressed binary's comm is a prefix of its long name, firecracker-v1. say.
            if state == "Z" or not any(comm.startswith(name) for name in COMMS):
                continue
            if pid not in known:
                known[pid] = in_tree(pid) if opts.cgroup else under_node(pid)
            if known[pid]:
                vmms.append(pid)
        row = {"time_ms": int(time.time() * 1000), "vmms": len(vmms)}
        sums = {"Pss": 0, "Pss_Anon": 0, "Pss_File": 0, "Pss_Shmem": 0, "Rss": 0}
        for pid in vmms:
            values = rollup(pid)
            for key in sums:
                sums[key] += values.get(key, 0)
        row.update(
            vmm_pss_kib=sums["Pss"], vmm_pss_anon_kib=sums["Pss_Anon"], vmm_pss_file_kib=sums["Pss_File"],
            vmm_pss_shmem_kib=sums["Pss_Shmem"], vmm_rss_kib=sums["Rss"],
            vmm_cpu_ticks=sum(table[pid][3] for pid in vmms),
        )
        if opts.remote_pid and opts.remote_pid in table:
            tree = descendants(table, opts.remote_pid)
            remote = {"Pss": 0, "Pss_Anon": 0, "Pss_File": 0, "Rss": 0}
            for pid in tree:
                values = rollup(pid)
                for key in remote:
                    remote[key] += values.get(key, 0)
            row.update(
                remote_procs=len(tree), remote_pss_kib=remote["Pss"], remote_pss_anon_kib=remote["Pss_Anon"],
                remote_pss_file_kib=remote["Pss_File"], remote_rss_kib=remote["Rss"],
                remote_hwm_kib=status_kib(opts.remote_pid, "VmHWM"),
                remote_cpu_ticks=sum(table[pid][3] for pid in tree),
            )
        memory = meminfo()
        row.update(mem_available_kib=memory.get("MemAvailable"), cached_kib=memory.get("Cached"))
        row.update((column, memory.get(name)) for column, name in KERNEL.items())
        row["host_busy_ticks"], row["host_total_ticks"] = host_ticks()
        if not cgroup and vmms:
            cgroup = common_parent([cgroup_of(pid) for pid in vmms])
        usage_dir = os.path.join(cgroup, "vms") if cgroup and os.path.isdir(os.path.join(cgroup, "vms")) else cgroup
        row["vmm_cgroup_usage_usec"] = cgroup_usage(usage_dir) if usage_dir else None
        row["dying_cgroups"] = dying(cgroup) if cgroup else None
        row["dirs_bytes"] = walk(opts.dir) if opts.dir and sample % opts.walk_every == 0 else None
        if opts.metrics:
            held = gauges().get("agentrun_remote_decoded_cache_held_bytes")
            row["decoded_cache_held_bytes"] = None if held is None else int(held)
        for column, pid in (("node_cpu_ticks", opts.node_pid), ("net_cpu_ticks", opts.net_pid)):
            if pid and pid in table:
                row[column] = sum(table[child][3] for child in descendants(table, pid))
        table_out.write("\t".join("-" if row.get(column) is None else str(row[column]) for column in COLUMNS) + "\n")
        table_out.flush()

        summary["samples"] += 1
        summary["first"] = summary["first"] or dict(row)
        summary["last"] = dict(row)
        for column in ("vmm_pss_kib", "vmm_pss_anon_kib", "vmm_pss_file_kib", "remote_pss_kib", "remote_hwm_kib", "cached_kib", "vmms", "dirs_bytes", "decoded_cache_held_bytes", "dying_cgroups", *KERNEL):
            if row.get(column) is not None:
                summary["peak"][column] = max(summary["peak"].get(column, 0), row[column])
        if row.get("mem_available_kib") is not None:
            summary["min"]["mem_available_kib"] = min(summary["min"].get("mem_available_kib", row["mem_available_kib"]), row["mem_available_kib"])
        sample += 1

        if stopping or (opts.stop_file and os.path.exists(opts.stop_file)):
            break
        if opts.duration is not None and time.monotonic() - start >= opts.duration:
            break
        remaining = opts.interval - (time.monotonic() - tick)
        while remaining > 0 and not stopping:
            time.sleep(min(remaining, 0.2))
            if opts.stop_file and os.path.exists(opts.stop_file):
                break
            remaining = opts.interval - (time.monotonic() - tick)

first, last = summary["first"] or {}, summary["last"] or {}


def grown(column):
    if first.get(column) is None or last.get(column) is None:
        return None
    return last[column] - first[column]


summary["cgroup"] = cgroup
summary["growth"] = {
    column: grown(column)
    for column in ("host_busy_ticks", "host_total_ticks", "vmm_cgroup_usage_usec", "remote_cpu_ticks", "node_cpu_ticks", "net_cpu_ticks")
}
busy, total = summary["growth"]["host_busy_ticks"], summary["growth"]["host_total_ticks"]
summary["host_busy_fraction"] = round(busy / total, 4) if busy is not None and total else None
summary["remote_hwm_kib"] = last.get("remote_hwm_kib")
stem = opts.out[: -len(".tsv")] if opts.out.endswith(".tsv") else opts.out
with open(stem + ".summary.json", "w", encoding="utf-8") as handle:
    json.dump(summary, handle, indent=2, sort_keys=True)
    handle.write("\n")
print(f"host-memory: {summary['samples']} samples to {opts.out}")
PY
}

# ---- the command line -------------------------------------------------------------------------
[[ ${BASH_SOURCE[0]} == "$0" ]] || return 0

set -uo pipefail
export LC_ALL=C
_memory_parse "$@"
status=$?
if (( status == 2 )); then _memory_usage; exit 2; fi
(( status == 0 )) || exit "${status}"
memory_require || exit 2
mkdir -p "$(dirname "${_memory_out}")" || exit 1
_memory_sampler "${_memory_args[@]}"

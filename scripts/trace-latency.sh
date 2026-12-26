#!/usr/bin/env bash
# Foreground latency of a node's guests, measured from outside the node's processes with bpftrace,
# so no timer is added to a fault or a read.
#
#   - Guest memory faults: the span between handle_userfault's entry and its return, which is what
#     the guest waited whoever resolved the fault. The kernel's first, non-waiting try
#     (FAULT_FLAG_RETRY_NOWAIT) returns at once: it is counted apart (`nowait`), never as a latency.
#   - Served disk reads: those a VMM thread issued and the node's remote process completed (a ublk
#     device's). The remote process's own prefault reads are timed the same way and reported
#     apart, as `prefault`.
#
# A task is the node's VMM when its cgroup lies in the node's cgroup tree, one to three levels
# down: the tree holds vms/, each VMM's group under it, and the vcpus/ group of its vCPU threads
# under that. The filter compares cgroup inodes, so a VMM of another node is never counted.
#
# Every event is one line of the trace, so the figures are exact: the events, p50, p90, p99, p999
# and max in microseconds (nearest rank), and the MiB a read kind moved.
#
# Sourced, the file defines the library and runs nothing:
#   trace_require                                     the host has what tracing needs
#   trace_start <directory> <tag> <cgroup tree> <pid of the node's remote process>
#                                                     attaches the probes; back once they are
#   trace_stop <directory> <tag>                      detaches them; writes <tag>.latency.tsv
#   trace_table <directory> <tag> <table>             appends the tag's rows to the table, under
#                                                     "cell kind events nowait p50_us p90_us
#                                                     p99_us p999_us max_us read_mib"
# Run, it is the command line at its end, for one trace by hand.

trace_require() {
  if declare -F acc_require_host > /dev/null; then
    acc_require_host bpftrace python3
    return
  fi
  [[ $(uname -s) == Linux ]] || { echo "trace-latency: it traces the kernel: Linux only" >&2; return 1; }
  (( EUID == 0 )) || { echo "trace-latency: it attaches probes: run it as root" >&2; return 1; }
  local tool
  for tool in bpftrace python3; do
    command -v "${tool}" > /dev/null || { echo "trace-latency: it needs ${tool}" >&2; return 1; }
  done
}

# A kernfs node's parent member: later kernels name it __parent.
_trace_parent_member() {
  if bpftrace -lv 'struct kernfs_node' 2> /dev/null | grep -qE '[*[:space:]]__parent;'; then
    echo __parent
  else
    echo parent
  fi
}

# _trace_launch <directory> <tag> <kind>: starts the kind's program; status 0 once its probes are
# attached, 1 if it ended or did not attach within 60 s.
_trace_launch() {
  local directory=$1 tag=$2 kind=$3 pid waited=0
  : > "${directory}/${tag}.${kind}.out"
  # Many reads are in flight at once in a burst: the default 4096 keys of a map would drop them.
  BPFTRACE_MAP_KEYS_MAX=1048576 BPFTRACE_MAX_MAP_KEYS=1048576 \
    bpftrace -f json -o "${directory}/${tag}.${kind}.out" "${directory}/${tag}.${kind}.bt" \
    2> "${directory}/${tag}.${kind}.err" &
  pid=$!
  echo "${pid}" > "${directory}/${tag}.${kind}.pid"
  while (( waited < 600 )); do
    kill -0 "${pid}" 2> /dev/null || return 1
    grep -q '"attached_probes"' "${directory}/${tag}.${kind}.out" 2> /dev/null && return 0
    sleep 0.1
    waited=$((waited + 1))
  done
  return 1
}

# _trace_end <directory> <tag> <kind>: interrupts the kind's program and waits for it.
_trace_end() {
  local directory=$1 tag=$2 kind=$3 pid waited=0
  [[ -f ${directory}/${tag}.${kind}.pid ]] || return 0
  pid=$(cat "${directory}/${tag}.${kind}.pid")
  if kill -0 "${pid}" 2> /dev/null; then
    kill -INT "${pid}" 2> /dev/null
    while kill -0 "${pid}" 2> /dev/null && (( waited < 1200 )); do sleep 0.1; waited=$((waited + 1)); done
    if kill -0 "${pid}" 2> /dev/null; then
      kill -KILL "${pid}" 2> /dev/null
      echo "the ${kind} trace did not end within 120 s of its interrupt" >> "${directory}/${tag}.notes"
    fi
  fi
  wait "${pid}" 2> /dev/null
  rm -f "${directory}/${tag}.${kind}.pid"
}

trace_start() {
  local directory=$1 tag=$2 tree=$3 remote_pid=${4:-0} id parent kn inside
  [[ -n ${directory} && -n ${tag} ]] || { echo "trace_start <directory> <tag> <cgroup tree> <remote pid>" >&2; return 1; }
  [[ ${remote_pid} =~ ^[0-9]+$ ]] || { echo "trace_start: ${remote_pid} is no process ID" >&2; return 1; }
  id=$(stat -c %i "${tree}" 2> /dev/null) || { echo "trace_start: no cgroup tree ${tree}" >&2; return 1; }
  parent=$(_trace_parent_member)
  kn="((struct task_struct *)curtask)->cgroups->dfl_cgrp->kn"
  inside="(${kn}->${parent}->id == ${id} || ${kn}->${parent}->${parent}->id == ${id} || ${kn}->${parent}->${parent}->${parent}->id == ${id})"
  mkdir -p "${directory}" || return 1
  rm -f "${directory}/${tag}.notes"
  cat > "${directory}/${tag}.fault.bt" <<EOF
kprobe:handle_userfault
/${inside}/
{
  @started[tid] = nsecs;
  @flags[tid] = ((struct vm_fault *)arg0)->flags;
}
kretprobe:handle_userfault
/@started[tid]/
{
  printf("F %d %d\n", (nsecs - @started[tid]) / 1000, @flags[tid]);
  delete(@started[tid]);
  delete(@flags[tid]);
}
END
{
  clear(@started);
  clear(@flags);
}
EOF
  cat > "${directory}/${tag}.read.bt" <<EOF
tracepoint:block:block_rq_issue
/(${inside} || pid == ${remote_pid}) && strncmp(args->rwbs, "R", 1) == 0/
{
  @issued[args->dev, args->sector] = nsecs;
  @prefault[args->dev, args->sector] = (pid == ${remote_pid}) ? 1 : 0;
}
tracepoint:block:block_rq_complete
/@issued[args->dev, args->sector]/
{
  if (pid == ${remote_pid}) {
    printf("B %d %d %d\n", (nsecs - @issued[args->dev, args->sector]) / 1000, args->nr_sector, @prefault[args->dev, args->sector]);
  }
  delete(@issued[args->dev, args->sector]);
  delete(@prefault[args->dev, args->sector]);
}
END
{
  clear(@issued);
  clear(@prefault);
}
EOF
  # Attached before the cell starts, or its first faults go untimed.
  if ! _trace_launch "${directory}" "${tag}" read; then
    echo "trace_start: bpftrace did not attach the read probes: $(head -c 300 "${directory}/${tag}.read.err")" >&2
    _trace_end "${directory}" "${tag}" read
    return 1
  fi
  if ! _trace_launch "${directory}" "${tag}" fault; then
    # A kernel whose handle_userfault cannot be probed, or whose BTF lacks struct vm_fault.
    _trace_end "${directory}" "${tag}" fault
    echo "handle_userfault could not be traced, so memory faults go untimed: $(head -c 300 "${directory}/${tag}.fault.err" | tr '\n' ' ')" \
      | tee -a "${directory}/${tag}.notes" >&2
  fi
}

trace_stop() {
  local directory=$1 tag=$2
  _trace_end "${directory}" "${tag}" fault
  _trace_end "${directory}" "${tag}" read
  python3 -I - "${directory}" "${tag}" <<'PY'
import json, math, os, sys

directory, tag = sys.argv[1:3]
spans = {"fault": [], "read": [], "prefault": []}
sectors = {"read": 0, "prefault": 0}
nowait = 0
lost = 0


def events(kind):
    """The printed lines of one program's output, and the events the kernel's buffer dropped."""
    global lost
    try:
        handle = open(os.path.join(directory, f"{tag}.{kind}.out"), encoding="utf-8", errors="replace")
    except OSError:
        return
    with handle:
        for line in handle:
            if not line.startswith("{"):
                continue
            try:
                item = json.loads(line)
            except ValueError:
                continue
            if item.get("type") == "lost_events" and isinstance(item.get("data"), dict):
                lost += int(item["data"].get("events", 0))
            elif item.get("type") == "printf":
                yield from str(item.get("data", "")).splitlines()


for text in events("fault"):
    parts = text.split()
    if len(parts) == 3 and parts[0] == "F" and parts[1].isdigit() and parts[2].lstrip("-").isdigit():
        # FAULT_FLAG_RETRY_NOWAIT: the first try returns at once, and is no latency.
        if int(parts[2]) & 8:
            nowait += 1
        else:
            spans["fault"].append(int(parts[1]))
for text in events("read"):
    parts = text.split()
    if len(parts) == 4 and parts[0] == "B" and all(part.isdigit() for part in parts[1:]):
        kind = "prefault" if parts[3] == "1" else "read"
        spans[kind].append(int(parts[1]))
        sectors[kind] += int(parts[2])


def rank(values, q):
    return values[min(len(values), max(1, math.ceil(q * len(values)))) - 1]


rows = []
for kind in ("fault", "read", "prefault"):
    values = sorted(spans[kind])
    row = [kind, str(len(values)), str(nowait) if kind == "fault" else "-"]
    if values:
        row += [str(rank(values, q)) for q in (0.50, 0.90, 0.99, 0.999)] + [str(values[-1])]
    else:
        row += ["-"] * 5
    row.append(f"{sectors[kind] * 512 / (1 << 20):.1f}" if kind in sectors else "-")
    rows.append(row)
with open(os.path.join(directory, f"{tag}.latency.tsv"), "w", encoding="utf-8") as handle:
    handle.write("kind\tevents\tnowait\tp50_us\tp90_us\tp99_us\tp999_us\tmax_us\tread_mib\n")
    for row in rows:
        handle.write("\t".join(row) + "\n")
if lost:
    with open(os.path.join(directory, f"{tag}.notes"), "a", encoding="utf-8") as handle:
        handle.write(f"the kernel's buffer dropped {lost} event(s): the figures miss them\n")
    print(f"trace-latency: {tag}: {lost} event(s) dropped", file=sys.stderr)
PY
}

trace_table() {
  local directory=$1 tag=$2 table=$3
  [[ -f ${directory}/${tag}.latency.tsv ]] || return 1
  [[ -s ${table} ]] || printf 'cell\tkind\tevents\tnowait\tp50_us\tp90_us\tp99_us\tp999_us\tmax_us\tread_mib\n' > "${table}"
  awk -F '\t' -v OFS='\t' -v cell="${tag//$'\t'/ }" 'NR > 1 { print cell, $0 }' "${directory}/${tag}.latency.tsv" >> "${table}"
}

# ---- the command line -------------------------------------------------------------------------
[[ ${BASH_SOURCE[0]} == "$0" ]] || return 0

set -uo pipefail
export LC_ALL=C

usage() {
  cat >&2 <<'EOF'
usage: scripts/trace-latency.sh --out DIR --cgroup DIR [--remote-pid PID] [--tag TAG]
         [--stop-file FILE] [--duration SECS]

  --out DIR         where the programs, their events and TAG.latency.tsv go
  --cgroup DIR      the node's cgroup tree (/sys/fs/cgroup/agentrun-<node id>-<8 hex>)
  --remote-pid PID  the node's remote process; without it no served read is timed
  --tag TAG         the trace's name in the directory [trace]
  --stop-file FILE  end once this file exists
  --duration SECS   end after this long
EOF
  exit 2
}

out=""
cgroup=""
remote_pid=0
tag=trace
stop_file=""
duration=""
need() { [[ $# -ge 2 && -n $2 ]] || { echo "$1 needs a value" >&2; usage; }; }
while (( $# > 0 )); do
  case $1 in
    -h|--help) usage ;;
    --out) need "$@"; out=$2; shift 2 ;;
    --cgroup) need "$@"; cgroup=$2; shift 2 ;;
    --remote-pid) need "$@"; remote_pid=$2; shift 2 ;;
    --tag) need "$@"; tag=$2; shift 2 ;;
    --stop-file) need "$@"; stop_file=$2; shift 2 ;;
    --duration) need "$@"; duration=$2; shift 2 ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
done
[[ -n ${out} ]] || { echo "--out is required" >&2; usage; }
[[ -n ${cgroup} ]] || { echo "--cgroup is required" >&2; usage; }
[[ ${remote_pid} =~ ^[0-9]+$ ]] || { echo "--remote-pid takes a process ID" >&2; usage; }
[[ -z ${duration} || ${duration} =~ ^[0-9]+$ ]] || { echo "--duration takes whole seconds" >&2; usage; }
[[ -n ${stop_file} || -n ${duration} ]] || echo "trace-latency: neither --stop-file nor --duration: ends on SIGINT" >&2
trace_require || exit 2

stopping=0
trap 'stopping=1' INT TERM HUP
trace_start "${out}" "${tag}" "${cgroup}" "${remote_pid}" || exit 1
started=${SECONDS}
while (( ! stopping )); do
  [[ -z ${stop_file} || ! -e ${stop_file} ]] || break
  [[ -z ${duration} ]] || (( SECONDS - started < duration )) || break
  sleep 0.2
done
trace_stop "${out}" "${tag}"
echo "trace-latency: ${tag}.latency.tsv in ${out}"

#!/usr/bin/env bash
# Foreground latency of a node's guests, measured from outside the node's processes with bpftrace,
# so no timer is added to a fault or a read.
#
#   - Guest memory faults: the span between handle_userfault's entry and its return, which is what
#     the guest waited whoever resolved the fault. The kernel's first, non-waiting try
#     (FAULT_FLAG_RETRY_NOWAIT) returns at once: it is counted apart, never as a latency.
#   - Served disk reads: those a VMM thread issued on a ublk device and the node's remote process
#     completed. Reads that complete anywhere else (the tools drive, a local file) are not counted.
#     The remote process's own prefault reads are timed the same way and reported apart, as
#     `prefault`.
#
# The node's VMMs are sampled once a second (by comm and by the node directory they work under), so
# a latency of a VMM that is not the node's is counted apart too; the quiet-host gate of the cold
# cell is what keeps those away.
#
# Output in --out DIR: trace.bt (the program), bpftrace.json (its maps), latency.tsv and
# latency.json (count, p50, p90, p99 and max in microseconds for fault, read and prefault), and
# `ready` once the probes are attached. Ends at --stop-file's appearance, after --duration seconds,
# or on SIGINT/SIGTERM.
set -euo pipefail
export LC_ALL=C

usage() {
  cat >&2 <<'EOF'
usage: scripts/trace-latency.sh --out DIR --node-dir DIR [--remote-pid PID] [--stop-file FILE]
         [--duration SECS] [--no-userfault]

  --out DIR         where the program, its maps and the latency tables go
  --node-dir DIR    the node's system directory: a VMM working under it is the node's
  --remote-pid PID  the node's remote process; without it no served read is timed
  --stop-file FILE  end once this file exists
  --duration SECS   end after this long
  --no-userfault    leave handle_userfault untraced (a kernel without its BTF types)
EOF
  exit 2
}

out=""
node_dir=""
remote_pid=""
stop_file=""
duration=""
userfault=1
need() { [[ $# -ge 2 && -n $2 ]] || { echo "$1 needs a value" >&2; usage; }; }
while (( $# > 0 )); do
  case $1 in
    -h|--help) usage ;;
    --out) need "$@"; out=$2; shift 2 ;;
    --node-dir) need "$@"; node_dir=$2; shift 2 ;;
    --remote-pid) need "$@"; remote_pid=$2; shift 2 ;;
    --stop-file) need "$@"; stop_file=$2; shift 2 ;;
    --duration) need "$@"; duration=$2; shift 2 ;;
    --no-userfault) userfault=0; shift ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
done
[[ -n ${out} ]] || { echo "--out is required" >&2; usage; }
[[ -n ${node_dir} ]] || { echo "--node-dir is required" >&2; usage; }
[[ -z ${remote_pid} || ${remote_pid} =~ ^[1-9][0-9]*$ ]] || { echo "--remote-pid takes a process ID" >&2; usage; }
[[ -z ${duration} || ${duration} =~ ^[0-9]+(\.[0-9]+)?$ ]] || { echo "--duration takes seconds" >&2; usage; }
[[ -n ${stop_file} || -n ${duration} ]] || echo "trace-latency.sh: neither --stop-file nor --duration: ends on SIGINT" >&2
[[ $(uname -s) == Linux ]] || { echo "trace-latency.sh traces the kernel: Linux only" >&2; exit 2; }
(( EUID == 0 )) || { echo "trace-latency.sh attaches probes: run it as root" >&2; exit 2; }
command -v bpftrace > /dev/null || { echo "trace-latency.sh needs bpftrace" >&2; exit 2; }
mkdir -p "${out}"
rm -f "${out}/ready"

# The ublk block devices' major: a request's dev_t in a tracepoint is major << 20 | minor.
ublk_major=$(awk '/^Block devices:/ { block = 1; next } block && $2 == "ublkb" { print $1; exit }' /proc/devices)
if [[ -z ${ublk_major} ]]; then
  echo "trace-latency.sh: no ublk block device is registered; served reads go untimed" >&2
  ublk_major=0
fi

# program <with userfault>: the bpftrace program. $1 is the remote process, $2 the ublk major.
program() {
  local vmm='(strncmp(curtask->group_leader->comm, "firecracker", 11) == 0 || strncmp(curtask->group_leader->comm, "cloud-hyperviso", 15) == 0)'
  cat <<EOF
BEGIN { printf("tracing\\n"); }
EOF
  if (( $1 )); then
    cat <<EOF

// A guest memory fault: what the guest waited, whoever resolved it.
kprobe:handle_userfault /${vmm}/
{
  @uf_start[tid] = nsecs;
  @uf_flags[tid] = ((struct vm_fault *)arg0)->flags;
}

kretprobe:handle_userfault /@uf_start[tid]/
{
  \$us = (nsecs - @uf_start[tid]) / 1000;
  // FAULT_FLAG_RETRY_NOWAIT: the first try returns at once, and is no latency.
  if (@uf_flags[tid] & 8) {
    @fault_nowait = count();
  } else {
    @fault_lin = lhist(\$us, 0, 10000, 10);
    @fault_log = hist(\$us);
    @fault_pids[pid] = count();
  }
  delete(@uf_start[tid]);
  delete(@uf_flags[tid]);
}
EOF
  fi
  cat <<EOF

// A read queued on a ublk device by a VMM thread, or by the remote process itself (a prefault).
tracepoint:block:block_bio_queue /(args->dev >> 20) == \$2 && strncmp(args->rwbs, "R", 1) == 0/
{
  if (pid == \$1) {
    @bio_start[args->dev, args->sector] = nsecs;
    @bio_pid[args->dev, args->sector] = pid;
  } else if (${vmm}) {
    @bio_start[args->dev, args->sector] = nsecs;
    @bio_pid[args->dev, args->sector] = pid;
  }
}

// Its completion: counted only when the node's remote process completes it.
tracepoint:block:block_rq_complete /(args->dev >> 20) == \$2 && @bio_start[args->dev, args->sector]/
{
  \$us = (nsecs - @bio_start[args->dev, args->sector]) / 1000;
  \$issuer = @bio_pid[args->dev, args->sector];
  if (pid == \$1) {
    if (\$issuer == \$1) {
      @prefault_lin = lhist(\$us, 0, 10000, 10);
      @prefault_log = hist(\$us);
    } else {
      @read_lin = lhist(\$us, 0, 10000, 10);
      @read_log = hist(\$us);
      @read_pids[\$issuer] = count();
    }
  } else {
    @read_elsewhere = count();
  }
  delete(@bio_start[args->dev, args->sector]);
  delete(@bio_pid[args->dev, args->sector]);
}

END
{
  clear(@bio_start);
  clear(@bio_pid);
EOF
  if (( $1 )); then
    echo '  clear(@uf_start);'
    echo '  clear(@uf_flags);'
  fi
  echo '}'
}
program 1 > "${out}/trace.bt"
program 0 > "${out}/trace-reads.bt"

exec python3 -I - "${out}" "$(realpath -m "${node_dir}")" "${remote_pid:-0}" "${ublk_major}" "${stop_file}" \
  "${duration}" "${userfault}" <<'PY'
import json
import math
import os
import signal
import subprocess
import sys
import time

out, node_dir, remote, major, stop_file, duration, userfault = sys.argv[1:8]
duration = float(duration) if duration else None
stopping = False


def stop(*_):
    global stopping
    stopping = True


signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)
# Many reads are in flight at once in a burst: the default 4096 keys of a map would drop them.
env = dict(os.environ, BPFTRACE_MAP_KEYS_MAX="1048576", BPFTRACE_MAX_MAP_KEYS="1048576")
raw = os.path.join(out, "bpftrace.json")


def launch(program):
    with open(raw, "w", encoding="utf-8"):
        pass
    log = open(os.path.join(out, "bpftrace.log"), "w", encoding="utf-8")
    return subprocess.Popen(
        ["bpftrace", "-f", "json", "-o", raw, os.path.join(out, program), remote, major],
        stdout=log, stderr=subprocess.STDOUT, env=env,
    )


def attached(process, limit=60):
    deadline = time.monotonic() + limit
    while time.monotonic() < deadline:
        if process.poll() is not None:
            return False
        try:
            with open(raw, encoding="utf-8") as handle:
                text = handle.read()
        except OSError:
            text = ""
        if "tracing" in text or "attached_probes" in text:
            return True
        time.sleep(0.2)
    return False


notes = []
program = "trace.bt" if userfault == "1" else "trace-reads.bt"
process = launch(program)
if not attached(process) and program == "trace.bt":
    # A kernel whose handle_userfault cannot be probed, or whose BTF lacks struct vm_fault.
    if process.poll() is None:
        process.send_signal(signal.SIGINT)
        process.wait(timeout=30)
    notes.append("handle_userfault could not be traced: memory faults go untimed (bpftrace.log)")
    program = "trace-reads.bt"
    process = launch(program)
    attached(process)
if process.poll() is not None:
    print("trace-latency.sh: bpftrace did not attach; see bpftrace.log", file=sys.stderr)
    sys.exit(1)
with open(os.path.join(out, "ready"), "w", encoding="utf-8") as handle:
    handle.write(f"{program}\n")


def node_vmms(known):
    """The VMM processes working under the node's directory, sampled now."""
    for name in os.listdir("/proc"):
        if not name.isdigit() or int(name) in known:
            continue
        try:
            with open(f"/proc/{name}/comm", encoding="utf-8") as handle:
                comm = handle.read().strip()
        except OSError:
            continue
        if not (comm.startswith("firecracker") or comm.startswith("cloud-hyperviso")):
            continue
        mine = False
        for link in ("cwd", "root"):
            try:
                target = os.readlink(f"/proc/{name}/{link}")
            except OSError:
                continue
            mine = mine or target == node_dir or target.startswith(node_dir + "/")
        try:
            with open(f"/proc/{name}/cmdline", "rb") as handle:
                mine = mine or node_dir.encode() in handle.read()
        except OSError:
            pass
        known[int(name)] = mine


known = {}
start = time.monotonic()
while not stopping:
    node_vmms(known)
    if stop_file and os.path.exists(stop_file):
        break
    if duration is not None and time.monotonic() - start >= duration:
        break
    if process.poll() is not None:
        notes.append("bpftrace ended before the trace was stopped")
        break
    time.sleep(1)
node_vmms(known)
if process.poll() is None:
    process.send_signal(signal.SIGINT)
    try:
        process.wait(timeout=120)
    except subprocess.TimeoutExpired:
        process.kill()
        notes.append("bpftrace did not print its maps within 120 s")

maps = {}
with open(raw, encoding="utf-8") as handle:
    for line in handle:
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            item = json.loads(line)
        except ValueError:
            continue
        if isinstance(item.get("data"), dict):
            for name, value in item["data"].items():
                if name.startswith("@"):
                    maps[name] = value


def buckets(value):
    """(low, high, count) of a printed histogram, keyed or not."""
    if isinstance(value, dict):
        merged = []
        for part in value.values():
            merged.extend(buckets(part))
        return merged
    found = []
    for bucket in value or []:
        if isinstance(bucket, dict):
            found.append((bucket.get("min"), bucket.get("max"), int(bucket.get("count", 0))))
    return found


def total(value):
    if isinstance(value, dict):
        return sum(total(part) for part in value.values())
    return int(value or 0)


def ranked(rows, rank):
    seen = 0
    for low, high, count in sorted(rows, key=lambda row: (row[0] if row[0] is not None else -1)):
        seen += count
        if seen >= rank:
            return high if high is not None else low
    return None


def figures(kind):
    linear, log = buckets(maps.get(f"@{kind}_lin")), buckets(maps.get(f"@{kind}_log"))
    count = sum(row[2] for row in log) or sum(row[2] for row in linear)
    result = {"count": count}
    if not count:
        return result
    inside = [row for row in linear if row[1] is not None and row[0] is not None]
    for name, fraction in (("p50_us", 0.50), ("p90_us", 0.90), ("p99_us", 0.99)):
        rank = max(1, math.ceil(fraction * count))
        # The linear histogram has 10 us buckets to 10 ms; past it the log2 one answers.
        result[name] = ranked(inside, rank) if sum(row[2] for row in inside) >= rank else ranked(log, rank)
    result["max_us"] = max((row[1] if row[1] is not None else row[0]) for row in log if row[2]) if log else None
    return result


def split(name):
    """Counts by process: the node's VMMs' and any other's."""
    value = maps.get(name) or {}
    mine = other = 0
    if isinstance(value, dict):
        for pid, count in value.items():
            if known.get(int(pid)):
                mine += int(count)
            else:
                other += int(count)
    return mine, other


summary = {"program": program, "notes": notes, "node_dir": node_dir, "remote_pid": int(remote)}
for kind in ("fault", "read", "prefault"):
    summary[kind] = figures(kind)
summary["fault_nowait"] = total(maps.get("@fault_nowait"))
summary["read_elsewhere"] = total(maps.get("@read_elsewhere"))
summary["fault_node"], summary["fault_other_vmms"] = split("@fault_pids")
summary["read_node"], summary["read_other_vmms"] = split("@read_pids")
summary["node_vmms_seen"] = sum(1 for mine in known.values() if mine)
with open(os.path.join(out, "latency.json"), "w", encoding="utf-8") as handle:
    json.dump(summary, handle, indent=2, sort_keys=True)
    handle.write("\n")
with open(os.path.join(out, "latency.tsv"), "w", encoding="utf-8") as handle:
    handle.write("kind\tcount\tp50_us\tp90_us\tp99_us\tmax_us\n")
    for kind in ("fault", "read", "prefault"):
        row = summary[kind]
        handle.write("\t".join([kind] + [str(row.get(key, "-")) for key in ("count", "p50_us", "p90_us", "p99_us", "max_us")]) + "\n")
    handle.write(f"fault_nowait\t{summary['fault_nowait']}\t-\t-\t-\t-\n")
    handle.write(f"read_elsewhere\t{summary['read_elsewhere']}\t-\t-\t-\t-\n")
    handle.write(f"other_vmms\t{summary['fault_other_vmms'] + summary['read_other_vmms']}\t-\t-\t-\t-\n")
for note in notes:
    print(f"trace-latency.sh: {note}", file=sys.stderr)
print(f"trace-latency.sh: latency.tsv in {out}")
PY

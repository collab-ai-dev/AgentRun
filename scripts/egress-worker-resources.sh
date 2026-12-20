#!/usr/bin/env bash
# Read-only full-process resource samples of every live egress worker.
#
#   egress-worker-resources.sh NODE_DATA_DIR OUTPUT_DIR BUILD_PROFILE
#
# For each group record under NODE_DATA_DIR/egress-workers/groups whose unit has a main process,
# samples the process over 5 s (it must keep its pid and start time) and writes, in OUTPUT_DIR
# (which must not exist), <id>.json with <id>.smaps, .status, .threads, .fds, .pipes, .metrics
# and .memory-stat beside it, and kernel.txt; prints each worker's JSON object. `qualified` is
# always false: a shared host qualifies no throughput, latency or density. Judged by its exit
# status; starts no node.
set -euo pipefail
export LC_ALL=C

if (( $# != 3 )); then
  echo "usage: egress-worker-resources.sh NODE_DATA_DIR OUTPUT_DIR BUILD_PROFILE" >&2
  exit 2
fi

exec python3 -I - "$@" <<'PY'
import array
import fcntl
import glob
import hashlib
import json
import os
import pathlib
import platform
import subprocess
import sys
import termios
import time

data_dir, output_dir, build_profile = sys.argv[1:4]
F_GETPIPE_SZ = 1032
SECONDS = 5
os.mkdir(output_dir)


def systemctl(unit, prop):
    done = subprocess.run(["systemctl", "show", "-p", prop, "--value", unit], capture_output=True, text=True)
    return done.stdout.strip()


def stat_of(pid):
    with open(f"/proc/{pid}/stat") as handle:
        text = handle.read()
    fields = text[text.rindex(")") + 2:].split()
    # Fields from the third on: utime is field 14, stime 15, starttime 22.
    return int(fields[19]), int(fields[11]) + int(fields[12])


def read(path, default=""):
    try:
        with open(path, errors="replace") as handle:
            return handle.read()
    except OSError:
        return default


def kib(text, key):
    for line in text.splitlines():
        if line.startswith(key + ":"):
            return int(line.split()[1])
    return 0


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def socket_argument(pid):
    arguments = read(f"/proc/{pid}/cmdline").split("\0")
    for index, argument in enumerate(arguments):
        if argument == "--socket" and index + 1 < len(arguments):
            return arguments[index + 1]
        if argument.startswith("--socket="):
            return argument[len("--socket="):]
    return None


workers = []
for record_path in sorted(glob.glob(os.path.join(data_dir, "egress-workers", "groups", "*.json"))):
    try:
        with open(record_path) as handle:
            record = json.load(handle)
    except (OSError, ValueError):
        continue
    unit = record.get("unit", "")
    pid = int(systemctl(unit, "MainPID") or 0) if unit else 0
    if pid == 0:
        continue
    try:
        start, ticks = stat_of(pid)
    except (OSError, ValueError):
        continue
    workers.append({"record": record, "unit": unit, "pid": pid, "start": start, "ticks": ticks})

time.sleep(SECONDS)

sampled = 0
ticks_per_second = os.sysconf("SC_CLK_TCK")
for worker in workers:
    record, unit, pid = worker["record"], worker["unit"], worker["pid"]
    ident = str(record.get("id", unit))
    start, ticks = stat_of(pid)
    main = int(systemctl(unit, "MainPID") or 0)
    assert start == worker["start"] and main == pid, f"worker changed during sample: {unit}"
    status = read(f"/proc/{pid}/status")
    smaps = read(f"/proc/{pid}/smaps_rollup")
    descriptors = {}
    for fd_path in glob.glob(f"/proc/{pid}/fd/*"):
        try:
            descriptors[int(os.path.basename(fd_path))] = os.readlink(fd_path)
        except OSError:
            pass
    pipes = {}
    for fd, target in sorted(descriptors.items()):
        if target.startswith("pipe:") and target not in pipes:
            capacity = queued = None
            try:
                handle = os.open(f"/proc/{pid}/fd/{fd}", os.O_RDONLY | os.O_NONBLOCK)
                try:
                    capacity = fcntl.fcntl(handle, F_GETPIPE_SZ)
                    count = array.array("i", [0])
                    fcntl.ioctl(handle, termios.FIONREAD, count, True)
                    queued = count[0]
                finally:
                    os.close(handle)
            except OSError:
                pass
            pipes[target] = {"fd": fd, "capacity_bytes": capacity, "queued_bytes": queued}
    threads = []
    for task in sorted(glob.glob(f"/proc/{pid}/task/*"), key=lambda path: int(os.path.basename(path))):
        threads.append(f"{os.path.basename(task)} {read(task + '/comm').strip()}")
    socket_path = socket_argument(pid)
    if not socket_path:
        sys.exit(f"the egress worker {unit} (pid {pid}) names no --socket on its command line")
    # The worker serves its metrics on a private socket beside its management socket; a worker
    # whose metrics cannot be read fails the probe.
    metrics_socket = str(pathlib.Path(socket_path).with_suffix(".metrics"))
    done = subprocess.run(["curl", "--max-time", "2", "-sS", "--fail", "--unix-socket", metrics_socket,
                           "http://localhost/metrics"], capture_output=True, text=True)
    if done.returncode != 0:
        sys.exit(f"the metrics of the egress worker {unit} (pid {pid}) at {metrics_socket} cannot be read: "
                 f"{done.stderr.strip()}")
    metrics = done.stdout
    cgroup = "/sys/fs/cgroup" + systemctl(unit, "ControlGroup")
    memory_current = read(os.path.join(cgroup, "memory.current")).strip()
    try:
        binary_sha256 = sha256(f"/proc/{pid}/exe")
    except OSError:
        binary_sha256 = None
    sample = {
        "id": ident,
        "implementation": "full-worker",
        "qualified": False,
        "build_profile": build_profile,
        "pid": pid,
        "unit": unit,
        "version": record.get("version"),
        "binary_sha256": binary_sha256,
        "rss_kib": kib(status, "VmRSS"),
        "pss_kib": kib(smaps, "Pss"),
        "private_kib": kib(smaps, "Private_Clean") + kib(smaps, "Private_Dirty"),
        "threads": kib(status, "Threads"),
        "fds": len(descriptors),
        "socket_fds": sum(1 for target in descriptors.values() if target.startswith("socket:")),
        "pipe_fds": sum(1 for target in descriptors.values() if target.startswith("pipe:")),
        "pipes": len(pipes),
        "pipe_capacity_bytes": sum(pipe["capacity_bytes"] or 0 for pipe in pipes.values()),
        "pipe_queued_bytes": sum(pipe["queued_bytes"] or 0 for pipe in pipes.values()),
        "seconds": SECONDS,
        "cpu_ticks": ticks - worker["ticks"],
        "ticks_per_second": ticks_per_second,
        "cgroup_memory_bytes": int(memory_current) if memory_current.isdigit() else None,
    }
    base = os.path.join(output_dir, ident)
    with open(base + ".json", "w") as handle:
        json.dump(sample, handle, indent=2, sort_keys=True)
        handle.write("\n")
    for suffix, text in ((".smaps", smaps), (".status", status), (".threads", "\n".join(threads) + "\n"),
                         (".fds", "".join(f"{fd} {target}\n" for fd, target in sorted(descriptors.items()))),
                         (".pipes", "".join(json.dumps({"pipe": name, **pipe}) + "\n"
                                            for name, pipe in pipes.items())),
                         (".metrics", metrics),
                         (".memory-stat", read(os.path.join(cgroup, "memory.stat")))):
        with open(base + suffix, "w") as handle:
            handle.write(text)
    print(json.dumps(sample, sort_keys=True), flush=True)
    sampled += 1

with open(os.path.join(output_dir, "kernel.txt"), "w") as handle:
    handle.write(subprocess.run(["uname", "-a"], capture_output=True, text=True).stdout)
assert sampled > 0, "no live egress worker was sampled"
PY

#!/usr/bin/env bash
# Measures real guest endpoints through the caller's egress worker population with a load
# binary.
#
#   egress-worker-load.sh CLI ENDPOINT TOKEN_FILE INVENTORY NODE_DATA_DIR NAMESPACE WITNESS4 WITNESS6 LOAD_BIN OUTPUT_DIR
#
# LOAD_BIN serves with `serve <address>` and, in a guest, runs
# `tcp-connect|tcp-rtt|tcp-bulk|udp-rtt <address> [--duration-secs N]`; AgentRun ships no such
# binary. OUTPUT_DIR must not exist. AGENTRUN_EXCLUSIVE_HOST=1 declares the host exclusive;
# AGENTRUN_EGRESS_LOAD_SECONDS (0 to 60, default 0) is each bulk writer's duration. The
# summary is always written; a case that fails aborts the run. Judged by its exit status; starts
# no node.
set -euo pipefail
export LC_ALL=C

if (( $# != 10 )); then
  echo "usage: egress-worker-load.sh CLI ENDPOINT TOKEN_FILE INVENTORY NODE_DATA_DIR NAMESPACE WITNESS4 WITNESS6 LOAD_BIN OUTPUT_DIR" >&2
  exit 2
fi
namespace="$6"
witness4="$7"
witness6="$8"
load_bin="$9"
output_dir="${10}"

mkdir "${output_dir}"
mkdir "${output_dir}/public"
cp "${load_bin}" "${output_dir}/public/load"

children=()
cleanup() {
  local pid
  for pid in "${children[@]}"; do
    kill "${pid}" 2>/dev/null || true
  done
  for pid in "${children[@]}"; do
    wait "${pid}" 2>/dev/null || true
  done
}
trap cleanup EXIT

IFS= read -r -d '' download_program <<'PY' || true
import http.server
import socketserver
import sys

directory, address, port = sys.argv[1], sys.argv[2], int(sys.argv[3])


class Server(http.server.ThreadingHTTPServer):
    # The witness has no DNS: skip the reverse lookup of the bound address.
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=directory, **kwargs)


print("serving", flush=True)
Server((address, port), Handler).serve_forever()
PY

ip netns exec "${namespace}" python3 -I -c "${download_program}" "${output_dir}/public" "${witness4}" 18081 \
  > "${output_dir}/download.log" 2>&1 &
children+=($!)
ip netns exec "${namespace}" "${load_bin}" serve "${witness4}:18082" > "${output_dir}/peer4.log" 2>&1 &
peer4=$!
children+=("${peer4}")
ip netns exec "${namespace}" "${load_bin}" serve "[${witness6}]:18082" > "${output_dir}/peer6.log" 2>&1 &
peer6=$!
children+=("${peer6}")

python3 -I - "$@" "${peer4}" "${peer6}" <<'PY'
import glob
import hashlib
import json
import os
import subprocess
import sys
import threading
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor

(cli, endpoint, token_file, inventory, data_dir, namespace, witness4, witness6, load_bin,
 output_dir, peer4, peer6) = sys.argv[1:13]
peers = {"peer4": int(peer4), "peer6": int(peer6)}
exclusive = os.environ.get("AGENTRUN_EXCLUSIVE_HOST") == "1"
duration = int(os.environ.get("AGENTRUN_EGRESS_LOAD_SECONDS", "0"))
assert 0 <= duration <= 60, f"AGENTRUN_EGRESS_LOAD_SECONDS {duration} is not from 0 to 60"
ticks_per_second = os.sysconf("SC_CLK_TCK")
page_size = os.sysconf("SC_PAGE_SIZE")
scope = os.path.dirname(os.path.abspath(data_dir))
LIMITATIONS = [
    "Endpoint timings include the guest, worker, kernel and echo peer.",
    "Batch elapsed time includes CLI exec and collection; summed per-flow rates are not aggregate throughput.",
    "UDP is sequential request/reply, not a packet-rate saturation test.",
    "Bulk verifies zero-filled payload; endpoint validation and peer copying consume CPU.",
]


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def read(path, default=""):
    try:
        with open(path, errors="replace") as handle:
            return handle.read()
    except OSError:
        return default


def systemctl(unit, prop):
    done = subprocess.run(["systemctl", "show", "-p", prop, "--value", unit], capture_output=True, text=True)
    return done.stdout.strip()


binary_sha256 = sha256(load_bin)
guests = set()
with open(inventory) as handle:
    for line in handle:
        line = line.strip()
        if line:
            for admission in json.loads(line).get("admissions", []):
                guests.add(admission["sandbox"])
guests = sorted(guests)
assert len(guests) >= 50, f"{len(guests)} guests in the inventory; the matrix needs 50"

workers = []
for record_path in sorted(glob.glob(os.path.join(data_dir, "egress-workers", "groups", "*.json"))):
    try:
        record = json.loads(read(record_path))
    except ValueError:
        continue
    unit = record.get("unit", "")
    pid = int(systemctl(unit, "MainPID") or 0) if unit else 0
    if pid == 0:
        continue
    try:
        digest = sha256(f"/proc/{pid}/exe")
    except OSError:
        digest = None
    workers.append({"id": record.get("id"), "unit": unit, "pid": pid, "binary_sha256": digest,
                    "cgroup": "/sys/fs/cgroup" + systemctl(unit, "ControlGroup")})


def environment():
    # Foreign VM or node processes: a VMM or a node whose command line does not hold this run's
    # scope.
    foreign = []
    for proc in glob.glob("/proc/[0-9]*"):
        comm = read(proc + "/comm").strip()
        if not (comm.startswith(("firecracker", "cloud-hyper", "qemu-system")) or comm == "agentrund"):
            continue
        command = read(proc + "/cmdline").replace("\0", " ")
        if scope in command:
            continue
        foreign.append({"pid": int(os.path.basename(proc)), "comm": comm})
    return {"time": time.time(), "foreign_processes": len(foreign), "foreign": foreign[:20]}


def process(pid):
    text = read(f"/proc/{pid}/stat")
    fields = text[text.rindex(")") + 2:].split()
    return {"pid": pid, "start_ticks": int(fields[19]), "cpu_ticks": int(fields[11]) + int(fields[12]),
            "resident_pages": int(read(f"/proc/{pid}/statm").split()[1]),
            "fds": len(os.listdir(f"/proc/{pid}/fd"))}


def resources():
    sample = {"time": time.time(), "workers": {}, "peers": {}}
    for worker in workers:
        entry = process(worker["pid"])
        for name in ("memory.current", "memory.peak", "memory.max", "memory.stat", "memory.events"):
            entry[name] = read(os.path.join(worker["cgroup"], name)).strip()
        sample["workers"][worker["unit"]] = entry
    for name, pid in peers.items():
        sample["peers"][name] = process(pid)
    return sample


def tenant(*arguments, timeout=120):
    return subprocess.run([cli, "--endpoint", endpoint, "--token-file", token_file, *arguments],
                          stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=timeout)


summary = {"qualified": False, "workers": workers, "binary_sha256": binary_sha256,
           "bulk_duration_seconds": duration, "ticks_per_second": ticks_per_second, "page_size": page_size,
           "environment": [], "cases": [], "limitations": LIMITATIONS}
try:
    observed = environment()
    summary["environment"].append({"when": "start", **observed})
    if exclusive:
        assert observed["foreign_processes"] == 0, "exclusive host declaration conflicts with live foreign processes"

    # The peers and the download must be ready.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    deadline = time.monotonic() + 20
    while True:
        peers_ready = all('"ready"' in read(os.path.join(output_dir, log)) for log in ("peer4.log", "peer6.log"))
        served = None
        try:
            with opener.open(f"http://{witness4}:18081/load", timeout=5) as answer:
                served = hashlib.sha256(answer.read()).hexdigest()
        except OSError:
            pass
        if peers_ready and served == binary_sha256:
            break
        assert time.monotonic() < deadline, "the load peers and the download were not ready within 20 s"
        time.sleep(0.2)

    INSTALL = r'''
import hashlib
import os
import sys
import urllib.request

url, digest = sys.argv[1], sys.argv[2]
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
with opener.open(url, timeout=30) as answer:
    data = answer.read()
assert hashlib.sha256(data).hexdigest() == digest, "the downloaded load binary has another digest"
path = "/tmp/agentrun-egress-load"
with open(path + ".new", "wb") as handle:
    handle.write(data)
os.chmod(path + ".new", 0o700)
os.replace(path + ".new", path)
print("installed")
'''

    def install(guest):
        try:
            done = tenant("sandbox", "exec", guest, "--", "python3", "-c", INSTALL,
                          f"http://{witness4}:18081/load", binary_sha256)
            return {"sandbox": guest, "exit_code": done.returncode, "stdout": done.stdout, "stderr": done.stderr}
        except subprocess.TimeoutExpired as error:
            return {"sandbox": guest, "exit_code": None, "stderr": f"timed out: {error}"}

    population = guests[:50]
    with ThreadPoolExecutor(max_workers=8) as pool:
        installed = list(pool.map(install, population))
    with open(os.path.join(output_dir, "install.json"), "w") as handle:
        json.dump(installed, handle, indent=2)
    failed = [row["sandbox"] for row in installed if row["exit_code"] != 0]
    assert not failed, f"the load binary did not install in {len(failed)} guests: {', '.join(failed[:10])}"

    def run(guest, mode, address):
        command = ["sandbox", "exec", guest, "--", "/tmp/agentrun-egress-load", mode, address]
        if mode == "tcp-bulk":
            command += ["--duration-secs", str(duration)]
        began = time.monotonic()
        try:
            done = tenant(*command, timeout=120)
            row = {"sandbox": guest, "exit_code": done.returncode, "stdout": done.stdout, "stderr": done.stderr}
        except subprocess.TimeoutExpired as error:
            row = {"sandbox": guest, "exit_code": None, "stderr": f"timed out after 120 s: {error}"}
        row["seconds"] = time.monotonic() - began
        try:
            row["result"] = json.loads(row.get("stdout", "").strip().splitlines()[-1])
        except (ValueError, IndexError):
            pass
        return row

    for count in (1, 10, 50):
        for family, address in ((4, f"{witness4}:18082"), (6, f"[{witness6}]:18082")):
            for mode in ("tcp-connect", "tcp-rtt", "tcp-bulk", "udp-rtt"):
                name = f"{count}-v{family}-{mode}"
                observed = environment()
                summary["environment"].append({"when": f"before {name}", **observed})
                if exclusive:
                    assert observed["foreign_processes"] == 0, "host became shared"
                samples, monitor_errors = [], []
                stop = threading.Event()

                def monitor():
                    while not stop.is_set():
                        try:
                            samples.append(resources())
                        except Exception as error:
                            monitor_errors.append(repr(error))
                        stop.wait(0.2)

                watcher = threading.Thread(target=monitor, daemon=True)
                watcher.start()
                began = time.monotonic()
                with ThreadPoolExecutor(max_workers=count) as pool:
                    rows = list(pool.map(lambda guest: run(guest, mode, address), population[:count]))
                batch_seconds = time.monotonic() - began
                stop.set()
                watcher.join(5)
                identities = {}
                kept = True
                for sample in samples:
                    for group in ("workers", "peers"):
                        for key, entry in sample[group].items():
                            identity = (entry["pid"], entry["start_ticks"])
                            if identities.setdefault((group, key), identity) != identity:
                                kept = False
                passed = (not monitor_errors and kept and bool(samples)
                          and all(row["exit_code"] == 0 for row in rows))
                with open(os.path.join(output_dir, f"{name}.json"), "w") as handle:
                    json.dump({"guests": rows, "resources": samples, "monitor_errors": monitor_errors},
                              handle, indent=2)
                case = {"name": name, "guests": count, "batch_seconds": round(batch_seconds, 3), "passed": passed}
                summary["cases"].append(case)
                print(json.dumps(case), flush=True)
                observed = environment()
                summary["environment"].append({"when": f"after {name}", **observed})
                if exclusive:
                    assert observed["foreign_processes"] == 0, "host became shared"
                assert passed, f"load case failed: {name}; inspect raw guest results"
    summary["qualified"] = exclusive and all(case["passed"] for case in summary["cases"])
finally:
    with open(os.path.join(output_dir, "summary.json"), "w") as handle:
        json.dump(summary, handle, indent=2)
        handle.write("\n")
PY

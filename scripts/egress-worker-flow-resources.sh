#!/usr/bin/env bash
# Holds one bidirectional TCP flow per real guest while the egress workers are sampled.
#
#   egress-worker-flow-resources.sh CLI ENDPOINT TOKEN_FILE INVENTORY WITNESS4 PORT NODE_DATA_DIR OUTPUT_DIR
#
# AGENTRUN_EGRESS_FLOW_MODE is `idle` (default: every guest of the inventory holds an idle echo
# flow from source port 40000) or `backpressure` (only the first guest takes part, from source
# port 40002, writing 32 MiB it never reads back into a 4 KiB receive buffer).
# AGENTRUN_EGRESS_BUILD_PROFILE (default `unspecified`) is passed on to the sampler, which writes
# OUTPUT_DIR (it must not exist); the guests' rows go to OUTPUT_DIR/guest-flows.jsonl. Judged by
# its exit status; starts no node.
set -euo pipefail
export LC_ALL=C

if (( $# != 8 )); then
  echo "usage: egress-worker-flow-resources.sh CLI ENDPOINT TOKEN_FILE INVENTORY WITNESS4 PORT NODE_DATA_DIR OUTPUT_DIR" >&2
  exit 2
fi

exec python3 -I - "$(cd "$(dirname "$0")" && pwd)/egress-worker-resources.sh" "$@" <<'PY'
import json
import os
import queue
import subprocess
import sys
import threading
import time

sampler = sys.argv[1]
cli, endpoint, token_file, inventory, witness4, port, data_dir, output_dir = sys.argv[2:10]
mode = os.environ.get("AGENTRUN_EGRESS_FLOW_MODE", "idle")
assert mode in ("idle", "backpressure"), f"AGENTRUN_EGRESS_FLOW_MODE {mode!r} is not idle or backpressure"
profile = os.environ.get("AGENTRUN_EGRESS_BUILD_PROFILE", "unspecified")

PROBE = r'''
import json
import socket
import sys
import threading
import time

sandbox, address, port, mode = sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4]
stream = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
stream.settimeout(10)
if mode == "backpressure":
    stream.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
stream.bind(("0.0.0.0", 40000 if mode == "idle" else 40002))
stream.connect((address, port))


def exchange(payload):
    stream.sendall(payload)
    echoed = b""
    while len(echoed) < len(payload):
        chunk = stream.recv(len(payload) - len(echoed))
        if not chunk:
            raise ConnectionError("the witness closed the stream")
        echoed += chunk
    assert echoed == payload, f"the witness echoed {echoed!r}"


for index in range(2):
    exchange(b"\x00resources-%d" % index + sandbox.encode())

writer = None
if mode == "backpressure":
    # The writer blocks once the witness's echo fills this socket's small receive buffer.
    stream.settimeout(None)

    def write():
        chunk = b"x" * 65536
        try:
            for _ in range(512):
                stream.sendall(chunk)
        except OSError:
            pass

    writer = threading.Thread(target=write, daemon=True)
    writer.start()
    time.sleep(2)
    assert writer.is_alive(), "32 MiB did not create backpressure"
print(json.dumps({"sandbox": sandbox, "ready": True}), flush=True)
time.sleep(30)
if mode == "idle":
    exchange(b"\x00end")
    print(json.dumps({"sandbox": sandbox, "completed": True}), flush=True)
else:
    assert writer.is_alive(), "the backpressured writer finished while it was sampled"
    stream.shutdown(socket.SHUT_RDWR)
    writer.join(5)
    assert not writer.is_alive(), "the writer did not end after the shutdown"
    print(json.dumps({"sandbox": sandbox, "completed": True, "mode": "backpressure"}), flush=True)
stream.close()
'''

guests = set()
with open(inventory) as handle:
    for line in handle:
        line = line.strip()
        if line:
            for admission in json.loads(line).get("admissions", []):
                guests.add(admission["sandbox"])
guests = sorted(guests)
assert guests, "the inventory names no guest"
if mode == "backpressure":
    guests = guests[:1]

events = queue.Queue()
children = {}


def pump(guest, child):
    for line in child.stdout:
        events.put((guest, time.monotonic(), line.strip()))
    events.put((guest, time.monotonic(), None))


rows = {guest: {"sandbox": guest, "mode": mode} for guest in guests}
try:
    for guest in guests:
        command = [cli, "--endpoint", endpoint, "--token-file", token_file, "sandbox", "exec", guest, "--",
                   "python3", "-u", "-c", PROBE, guest, witness4, port, mode]
        child = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                 stderr=subprocess.PIPE, text=True)
        children[guest] = child
        threading.Thread(target=pump, args=(guest, child), daemon=True).start()

    def collect(key, seconds):
        deadline = time.monotonic() + seconds
        times = {}
        while len(times) < len(guests):
            left = deadline - time.monotonic()
            if left <= 0:
                break
            try:
                guest, at, line = events.get(timeout=left)
            except queue.Empty:
                break
            if line is None:
                rows[guest].setdefault("ended_before", key)
                continue
            try:
                message = json.loads(line)
            except ValueError:
                rows[guest].setdefault("lines", []).append(line)
                continue
            if message.get(key):
                times[guest] = at
                rows[guest][key] = True
        return times

    ready = collect("ready", 45)
    missing = [guest for guest in guests if guest not in ready]
    assert not missing, f"{len(missing)} guests were not ready within 45 s: {', '.join(missing[:10])}"
    spread = max(ready.values()) - min(ready.values())
    assert spread < 15, f"population became ready too slowly: {spread:.1f} s between the first and last"

    subprocess.run([sampler, data_dir, output_dir, profile], check=True)

    completed = collect("completed", 40)
    for guest in guests:
        child = children[guest]
        try:
            rows[guest]["exit_code"] = child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            rows[guest]["exit_code"] = None
        rows[guest]["stderr"] = (child.stderr.read() if child.stderr else "")[-2000:]
    os.makedirs(output_dir, exist_ok=True)
    with open(os.path.join(output_dir, "guest-flows.jsonl"), "w") as handle:
        for guest in guests:
            handle.write(json.dumps(rows[guest]) + "\n")
    missing = [guest for guest in guests if guest not in completed or rows[guest]["exit_code"] != 0]
    assert not missing, f"{len(missing)} guests did not complete their flow: {', '.join(missing[:10])}"
    print(f"{len(guests)} TCP flows completed {mode} resource sampling")
finally:
    for child in children.values():
        if child.poll() is None:
            child.terminate()
    for child in children.values():
        try:
            child.wait(timeout=5)
        except subprocess.TimeoutExpired:
            child.kill()
PY

#!/usr/bin/env bash
# Sends one UDP datagram and one TCP exchange per family from identical source ports in every
# guest at one deadline, so two guests whose flows collide on the 5-tuple inside the hub would be
# seen: each guest must get its own bytes back, from the witness's address and port, and its TCP
# exchange must need no retransmission.
#
#   egress-collision-probe.sh CLI ENDPOINT TOKEN_FILE INVENTORY WITNESS4 WITNESS6 PORT OUTPUT
#
# The guests are the sandboxes the worker inventory (one JSON line a worker) admits.
# AGENTRUN_EGRESS_COLLISION_SOURCE_OFFSET (0 to 1000, default 0) moves the source ports (UDP
# 40123 and TCP 40124 plus the offset), so later rounds do not meet the conntrack entries of
# earlier ones. OUTPUT gets one JSON line a guest. Judged by its exit status; starts no node.
set -euo pipefail
export LC_ALL=C

if (( $# != 8 )); then
  echo "usage: egress-collision-probe.sh CLI ENDPOINT TOKEN_FILE INVENTORY WITNESS4 WITNESS6 PORT OUTPUT" >&2
  exit 2
fi

exec python3 -I - "$@" <<'PY'
import json
import os
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

cli, endpoint, token_file, inventory, witness4, witness6, port, output = sys.argv[1:9]

PROBE = r'''
import json
import socket
import struct
import sys
import time

start = float(sys.argv[1])
sandbox, v4, v6 = sys.argv[2], sys.argv[3], sys.argv[4]
port, offset = int(sys.argv[5]), int(sys.argv[6])
assert time.time() < start, "guest missed the start barrier"
payload = b"\x00" + sandbox.encode()


def stage(name, family):
    sys.stderr.write(json.dumps({"stage": name, "family": family, "time": time.time()}) + "\n")
    sys.stderr.flush()


def same(address, other, family):
    return socket.inet_pton(family, address.split("%")[0]) == socket.inet_pton(family, other)


checks = []
for index, (family, address, wildcard, label) in enumerate((
        (socket.AF_INET, v4, "0.0.0.0", 4), (socket.AF_INET6, v6, "::", 6))):
    udp = socket.socket(family, socket.SOCK_DGRAM)
    tcp = socket.socket(family, socket.SOCK_STREAM)
    if family == socket.AF_INET6:
        udp.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
        tcp.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
    udp.settimeout(10)
    tcp.settimeout(10)
    udp.bind((wildcard, 40123 + offset))
    tcp.bind((wildcard, 40124 + offset))
    delay = start + index * 5 - time.time()
    if delay > 0:
        time.sleep(delay)
    stage("udp-send", label)
    udp.sendto(payload, (address, port))
    data, peer = udp.recvfrom(65535)
    stage("udp-received", label)
    assert data == payload, f"IPv{label} datagram answered {data!r}"
    assert same(peer[0], address, family) and peer[1] == port, f"IPv{label} answer came from {peer!r}"
    tcp.connect((address, port))
    tcp.sendall(payload)
    echoed = b""
    while len(echoed) < len(payload):
        chunk = tcp.recv(len(payload) - len(echoed))
        if not chunk:
            break
        echoed += chunk
    assert echoed == payload, f"IPv{label} stream answered {echoed!r}"
    # tcpi_total_retrans is at offset 100 of Linux's stable tcp_info prefix.
    retrans = struct.unpack_from("=I", tcp.getsockopt(socket.IPPROTO_TCP, socket.TCP_INFO, 104), 100)[0]
    assert retrans == 0, f"IPv{label} stream retransmitted {retrans} segments"
    checks.append({"family": label, "udp_requests": 1, "tcp_total_retrans": retrans})
    udp.close()
    tcp.close()
print(json.dumps({"sandbox": sandbox, "ok": True, "checks": checks}))
'''

guests = set()
with open(inventory) as handle:
    for line in handle:
        line = line.strip()
        if not line:
            continue
        row = json.loads(line)
        for admission in row.get("admissions", []):
            guests.add(admission["sandbox"])
guests = sorted(guests)
assert len(guests) >= 2, f"{len(guests)} guests in the inventory; at least 2 are required"

offset = int(os.environ.get("AGENTRUN_EGRESS_COLLISION_SOURCE_OFFSET", "0"))
assert 0 <= offset <= 1000, f"AGENTRUN_EGRESS_COLLISION_SOURCE_OFFSET {offset} is not from 0 to 1000"
start = time.time() + 15


def run(guest):
    command = [cli, "--endpoint", endpoint, "--token-file", token_file, "sandbox", "exec", guest, "--",
               "python3", "-c", PROBE, repr(start), guest, witness4, witness6, port, str(offset)]
    try:
        done = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
        row = {"sandbox": guest, "exit_code": done.returncode, "stdout": done.stdout, "stderr": done.stderr}
    except subprocess.TimeoutExpired as error:
        row = {"sandbox": guest, "exit_code": None, "stdout": str(error.stdout or ""),
               "stderr": f"timed out after 60 s: {error.stderr or ''}"}
    if row["exit_code"] == 0:
        try:
            row["result"] = json.loads(row["stdout"].strip().splitlines()[-1])
        except (ValueError, IndexError):
            row["result"] = None
    return row


with ThreadPoolExecutor(max_workers=len(guests)) as pool:
    rows = list(pool.map(run, guests))

with open(output, "w") as handle:
    for row in rows:
        handle.write(json.dumps(row) + "\n")

failed = [row["sandbox"] for row in rows
          if row["exit_code"] != 0 or not (row.get("result") or {}).get("ok")]
assert not failed, f"{len(failed)} of {len(rows)} guests failed: {', '.join(failed[:10])}"
print(f"{len(rows)} guests: one-shot UDP and zero-retransmission TCP pass for both families")
PY

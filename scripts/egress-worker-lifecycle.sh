#!/usr/bin/env bash
# Egress worker crash recovery, version replacement, retirement and the 50-guest population.
#
# An egress worker is a systemd unit that owns the TCP and UDP flows of a bounded group of VM
# executions (50 by default). The four functions here prove that systemd alone recovers a
# crashed worker with its group and version; that a replaced worker executable becomes the
# version of new executions while old executions keep their worker and their open sockets; that
# an old worker exits after its last execution ends; and that one worker serves 50 real guests
# within its bounds, with no cross-talk between guests that use identical source ports, and that
# the 51st guest takes another worker.
#
# Sourced only by scripts/native-egress-acceptance.sh (with --worker-probes or a flag that
# implies it), which owns the node and its slot. It sets no shell options of its own and uses
# that script's variables (mount_dir, bin, node_config, report_dir, secrets, endpoint,
# witness_v4, witness_v6, witness_port, witness_ns, hub, audit_file, worker_binary, load_only)
# and functions (tenant, create_guest, succeeds, egress, expect_bound).
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  echo "egress-worker-lifecycle.sh is sourced by native-egress-acceptance.sh, not run" >&2
  exit 2
fi
export LC_ALL=C

retired_worker_id=""
retired_worker_unit=""

# Every step reads the workers' admissions through agentrun-bench-egress-inspect, which prints
# one JSON line for a worker:
#   {"worker": {"id": "<group id>", "version": "<64 hex>", "max_executions": 50},
#    "pid": 1234, "admissions": [{"sandbox": "ar1-...", "epoch": 1, "generation": 2}]}
# Each entry point returns when this reported the probe missing.
worker_inventory_unported() { # <step>
  [[ -x "${bin}/agentrun-bench-egress-inspect" ]] && return 1
  acc_unported "$1" "agentrun-bench builds no agentrun-bench-egress-inspect, which reads an egress worker's admissions from its management socket"
}

worker_net_uid() {
  acc_toml_get "${node_config}" network.native net_uid ""
}

# The admissions of every worker whose group has a record; a worker that does not answer is
# skipped.
worker_inventory() { # <output>
  local output="$1" record name line uid
  uid="$(worker_net_uid)"
  : > "${output}"
  for record in "${mount_dir}"/node/egress-workers/groups/*.json; do
    [[ -e "${record}" ]] || continue
    name="$(basename "${record}" .json)"
    if line="$("${bin}/agentrun-bench-egress-inspect" "${mount_dir}/run/net/e/${name//-/}/management.sock" \
      "${uid}" 2>> "${report_dir}/worker-inspect.log")" && [[ -n "${line}" ]]; then
      printf '%s\n' "${line}" >> "${output}"
    fi
  done
}

IFS= read -r -d '' worker_owner_program <<'PY' || true
import json
import sys

path, sandbox = sys.argv[1], sys.argv[2]
owners = []
for line in open(path):
    line = line.strip()
    if not line:
        continue
    try:
        row = json.loads(line)
    except ValueError:
        continue
    if any(admission.get("sandbox") == sandbox for admission in row.get("admissions", [])):
        owners.append(row)
if len(owners) != 1:
    sys.exit(1)
row = owners[0]
print(row["worker"]["id"], row["worker"]["version"], row["pid"])
PY

# `<worker id> <version> <pid>` of the one row holding an admission of the sandbox.
worker_owner() { # <inventory> <sandbox>
  python3 -c "${worker_owner_program}" "$1" "$2"
}

IFS= read -r -d '' worker_versions_program <<'PY' || true
import json
import sys

path, version = sys.argv[1], sys.argv[2]
for line in open(path):
    try:
        row = json.loads(line)
    except ValueError:
        continue
    if row.get("worker", {}).get("version") not in (None, version):
        print("changed")
        break
PY

# A program started detached in a guest, the way the egress drill starts its continuity probe.
IFS= read -r -d '' worker_detach_program <<'PY' || true
import os
import subprocess
import sys
import time

name, probe = sys.argv[1], sys.argv[2]
output = open(f"/tmp/{name}.jsonl", "wb")
subprocess.Popen([sys.executable, "-u", "-c", probe] + sys.argv[3:], start_new_session=True,
                 stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT, close_fds=True)
deadline = time.time() + 5
while time.time() < deadline:
    if os.path.exists(f"/tmp/{name}.ready"):
        print("started")
        sys.exit(0)
    time.sleep(0.1)
print("did not start")
sys.exit(1)
PY

IFS= read -r -d '' worker_collect_program <<'PY' || true
import os
import sys
import time

name = sys.argv[1]
open(f"/tmp/{name}.stop", "w").close()
deadline = time.time() + 10
while time.time() < deadline and not os.path.exists(f"/tmp/{name}.done"):
    time.sleep(0.1)
if not os.path.exists(f"/tmp/{name}.done"):
    sys.exit(1)
with open(f"/tmp/{name}.jsonl") as handle:
    sys.stdout.write(handle.read())
PY

# One TCP connection and one connected UDP socket to the witness, each echoing every 0.2 s for
# up to 180 s or until the stop file exists.
IFS= read -r -d '' worker_streams_probe <<'PY' || true
import json
import os
import socket
import sys
import time

address, port = sys.argv[1], int(sys.argv[2])
payload = b"\x00retained-worker"
tcp = socket.create_connection((address, port), timeout=5)
tcp.settimeout(5)
udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
udp.settimeout(5)
udp.connect((address, port))
open("/tmp/worker-streams.ready", "w").close()
began = time.monotonic()
while time.monotonic() - began < 180 and not os.path.exists("/tmp/worker-streams.stop"):
    elapsed = round(time.monotonic() - began, 3)
    try:
        tcp.sendall(payload)
        echoed = b""
        while len(echoed) < len(payload):
            chunk = tcp.recv(len(payload) - len(echoed))
            if not chunk:
                raise ConnectionError("the witness closed the stream")
            echoed += chunk
        assert echoed == payload, f"the stream echoed {echoed!r}"
        udp.send(payload)
        answer = udp.recv(65535)
        assert answer == payload, f"the datagram echoed {answer!r}"
        print(json.dumps({"elapsed": elapsed, "ok": True}), flush=True)
    except Exception as error:
        print(json.dumps({"elapsed": elapsed, "ok": False, "error": repr(error)}), flush=True)
    time.sleep(0.2)
open("/tmp/worker-streams.done", "w").close()
PY

IFS= read -r -d '' worker_streams_verdict_program <<'PY' || true
import json
import sys

rows = []
for line in open(sys.argv[1]):
    line = line.strip()
    if line.startswith("{"):
        try:
            rows.append(json.loads(line))
        except ValueError:
            pass
elapsed = [row["elapsed"] for row in rows if "elapsed" in row]
gaps = [later - earlier for earlier, later in zip(elapsed, elapsed[1:])]
reasons = []
if len(rows) < 10:
    reasons.append(f"{len(rows)} rows")
failed = [row for row in rows if not row.get("ok")]
if failed:
    reasons.append(f"{len(failed)} failed rows, first {failed[0]}")
if gaps and max(gaps) >= 5:
    reasons.append(f"a gap of {max(gaps):.1f} s")
print("ok" if not reasons else "; ".join(reasons))
PY

# A candidate that fails: the installed executable is replaced by rename, the node tries it, and
# the active version serves on. It leaves the installed executable as it was.
worker_refused_candidate() {
  local bad logged=0
  cp --reflink=auto "${worker_binary}" "${worker_binary}.valid"
  printf '#!/bin/sh\nexit 19\n' > "${worker_binary}.candidate"
  chmod 0755 "${worker_binary}.candidate"
  bad="$(sha256sum "${worker_binary}.candidate" | cut -d' ' -f1)"
  mv -f "${worker_binary}.candidate" "${worker_binary}"
  for _ in $(seq 180); do
    if grep -qF "an egress worker version failed and is not tried again" "${report_dir}/node.log"; then
      logged=1
      break
    fi
    sleep 0.5
  done
  if (( logged )) && ! grep -qF "${bad}" "${mount_dir}"/node/egress-workers/groups/*.json; then
    acc_pass "failed egress candidate is rejected without replacing the active version"
  else
    acc_fail "failed egress candidate is rejected without replacing the active version"
  fi
  mv -f "${worker_binary}.valid" "${worker_binary}"
}

# Crash recovery and version replacement. It leaves the sandbox alive on its original group.
worker_lifecycle() { # <existing sandbox>
  local guest="$1" before owner id version pid unit recovered_pid fallback fallback_owner new_guest
  local new_owner changed verdict
  if worker_inventory_unported "egress worker crash recovery and version replacement"; then
    worker_refused_candidate
    return 0
  fi

  worker_inventory "${report_dir}/workers-before.jsonl"
  if ! before="$(worker_owner "${report_dir}/workers-before.jsonl" "${guest}")"; then
    acc_fail "guest has no unique egress owner"
    return 0
  fi
  read -r id version pid <<< "${before}"
  unit="$(acc_json "${mount_dir}/node/egress-workers/groups/${id}.json" unit)"

  # Crash: systemd, not ingress or a management connection, owns crash recovery.
  if ! systemctl kill --kill-whom=main --signal=KILL "${unit}"; then
    acc_fail "worker crash injection failed"
    return 0
  fi
  owner=""
  for _ in $(seq 100); do
    worker_inventory "${report_dir}/workers-recovered.jsonl"
    owner="$(worker_owner "${report_dir}/workers-recovered.jsonl" "${guest}")"
    read -r _ _ recovered_pid <<< "${owner}"
    [[ -n "${recovered_pid}" && "${recovered_pid}" != "${pid}" ]] && break
    sleep 0.2
  done
  if [[ "${owner}" == "${id} ${version} "* && "${recovered_pid}" != "${pid}" ]]; then
    acc_pass "crashed worker recovers its group and retained version"
  else
    acc_fail "crashed worker did not recover its group and retained version"
    return 0
  fi
  egress "after egress worker crash recovery" "${guest}"

  # Persistent streams across the replacement.
  if [[ "$(tenant sandbox exec "${guest}" -- python3 -c "${worker_detach_program}" worker-streams \
    "${worker_streams_probe}" "${witness_v4}" "${witness_port}" 2>> "${report_dir}/cli.log")" != started ]]; then
    acc_fail "persistent transport probe did not start"
    return 0
  fi

  worker_refused_candidate
  worker_inventory "${report_dir}/workers-rejected.jsonl"
  acc_expect "failed candidate preserves the existing execution owner" "${owner}" \
    "$(worker_owner "${report_dir}/workers-rejected.jsonl" "${guest}")"
  if fallback="$(create_guest)"; then
    worker_inventory "${report_dir}/workers-fallback.jsonl"
    fallback_owner="$(worker_owner "${report_dir}/workers-fallback.jsonl" "${fallback}")"
    acc_expect "new execution uses the healthy version after candidate rejection" "${version}" \
      "$(cut -d' ' -f2 <<< "${fallback_owner}")"
    succeeds "kill fallback guest ${fallback}" tenant sandbox delete "${fallback}"
  else
    acc_fail "failed candidate exhausted healthy prepared capacity"
  fi

  # A candidate that works: bytes appended to an ELF file change its digest, not its behaviour.
  cp --reflink=auto "${worker_binary}" "${worker_binary}.candidate"
  printf '\nworker acceptance candidate\n' >> "${worker_binary}.candidate"
  mv -f "${worker_binary}.candidate" "${worker_binary}"
  for _ in $(seq 120); do
    worker_inventory "${report_dir}/workers-candidate.jsonl"
    changed="$(python3 -c "${worker_versions_program}" "${report_dir}/workers-candidate.jsonl" "${version}")"
    [[ "${changed}" == changed ]] && break
    sleep 0.5
  done
  sleep 2
  if ! new_guest="$(create_guest)"; then
    acc_fail "new guest did not start after worker version replacement"
    return 0
  fi
  worker_inventory "${report_dir}/workers-replaced.jsonl"
  acc_expect "old execution retains its recovered worker and version" "${owner}" \
    "$(worker_owner "${report_dir}/workers-replaced.jsonl" "${guest}")"
  new_owner="$(worker_owner "${report_dir}/workers-replaced.jsonl" "${new_guest}")"
  if [[ -n "${new_owner}" && "$(cut -d' ' -f2 <<< "${new_owner}")" != "${version}" ]]; then
    acc_pass "new execution uses the active replacement version"
  else
    acc_fail "new execution did not use the replacement version"
  fi
  egress "old guest after worker version replacement" "${guest}"
  egress "new guest after worker version replacement" "${new_guest}"

  if tenant sandbox exec "${guest}" -- python3 -c "${worker_collect_program}" worker-streams \
    > "${report_dir}/worker-streams.jsonl" 2>> "${report_dir}/cli.log"; then
    verdict="$(python3 -c "${worker_streams_verdict_program}" "${report_dir}/worker-streams.jsonl")"
  else
    verdict="the probe did not report"
  fi
  if [[ "${verdict}" == ok ]]; then
    acc_pass "existing TCP and UDP sockets survive worker version replacement"
  else
    acc_fail "existing transport continuity during worker version replacement: ${verdict}"
  fi

  succeeds "kill replacement guest ${new_guest}" tenant sandbox delete "${new_guest}"
  retired_worker_id="${id}"
  retired_worker_unit="${unit}"
}

# Called after the old guest is killed: the old worker exits after its last execution ends.
worker_retirement() {
  local record attempt
  worker_inventory_unported "old worker exits after its last execution ends" && return 0
  [[ -n "${retired_worker_id}" ]] || return 0
  record="${mount_dir}/node/egress-workers/groups/${retired_worker_id}.json"
  for attempt in $(seq 100); do
    [[ -e "${record}" ]] || break
    sleep 0.2
  done
  if [[ ! -e "${record}" ]] && ! systemctl is-active --quiet "${retired_worker_unit}"; then
    acc_pass "old worker exits after its last execution ends"
  else
    acc_fail "old worker retained after its last execution ended"
  fi
}

IFS= read -r -d '' worker_population_program <<'PY' || true
import json
import sys

rows = []
for line in open(sys.argv[1]):
    try:
        rows.append(json.loads(line))
    except ValueError:
        pass
counts = []
bounded = True
for row in rows:
    count = len({(admission.get("epoch"), admission.get("sandbox"), admission.get("generation"))
                 for admission in row.get("admissions", [])})
    counts.append(count)
    if count > row.get("worker", {}).get("max_executions", 0):
        bounded = False
if counts and sum(counts) == 50 and max(counts) == 50 and bounded:
    print("ok")
else:
    print(f"executions by worker {counts}")
PY

# An idle diagnostic population, not an exclusive-host benchmark.
worker_resource_population() {
  local available guests=() id inventory verdict round output profile net_uid trace=0 index
  worker_inventory_unported "the 50-guest worker resource population" && return 0

  available="$(awk '$1 == "MemAvailable:" { print $2 }' /proc/meminfo)"
  if (( ${available:-0} < 32 * 1024 * 1024 )); then
    acc_fail "50-guest resource population needs at least 32 GiB available host memory"
    return 0
  fi
  for index in $(seq 50); do
    if ! id="$(create_guest)" || [[ -z "${id}" ]]; then
      acc_fail "resource population stopped at ${#guests[@]} guests"
      break
    fi
    guests+=("${id}")
  done
  sleep 12

  inventory="${report_dir}/workers-50-guests.jsonl"
  worker_inventory "${inventory}"
  verdict="$(python3 -c "${worker_population_program}" "${inventory}")"
  if [[ "${verdict}" == ok ]]; then
    acc_pass "one bounded worker serves 50 real idle guests"
  else
    acc_fail "50-guest worker population does not match its configured grouping: ${verdict}"
  fi

  if [[ -n "${AGENTRUN_EGRESS_LOAD_BIN:-}" ]]; then
    if scripts/egress-worker-load.sh "${bin}/agentrun" "${endpoint}" "${secrets}/tenant-token" "${inventory}" \
      "${mount_dir}/node" "${witness_ns}" "${witness_v4}" "${witness_v6}" "${AGENTRUN_EGRESS_LOAD_BIN}" \
      "${report_dir}/worker-load" > "${report_dir}/worker-load.log" 2>&1; then
      acc_pass "dual-stack worker load matrix completed at 1, 10 and 50 guests"
    else
      acc_fail "worker load matrix failed"
    fi
  fi
  if (( load_only )); then
    for id in "${guests[@]}"; do
      succeeds "kill load guest ${id}" tenant sandbox delete "${id}"
    done
    expect_bound "load population leaves no binding" 0
    return 0
  fi

  profile="${AGENTRUN_EGRESS_BUILD_PROFILE:-unspecified}"
  # Each sample reads every worker's metrics socket beside its management socket; a worker whose
  # metrics do not read fails the sampling.
  scripts/egress-worker-resources.sh "${mount_dir}/node" "${report_dir}/workers-idle-50" "${profile}" \
    > "${report_dir}/workers-idle-50.jsonl" || acc_fail "full-worker resource sampling failed"
  if scripts/egress-worker-flow-resources.sh "${bin}/agentrun" "${endpoint}" "${secrets}/tenant-token" \
    "${inventory}" "${witness_v4}" "${witness_port}" "${mount_dir}/node" "${report_dir}/workers-tcp-50" \
    > "${report_dir}/workers-tcp-50.log" 2>&1; then
    acc_pass "50 established bidirectional TCP flows survive worker resource sampling"
  else
    acc_fail "active TCP worker resource sampling"
  fi
  scripts/egress-worker-resources.sh "${mount_dir}/node" "${report_dir}/workers-after-tcp-50" "${profile}" \
    > "${report_dir}/workers-after-tcp-50.log" 2>&1 || acc_fail "post-TCP worker resource sampling"
  if AGENTRUN_EGRESS_FLOW_MODE=backpressure scripts/egress-worker-flow-resources.sh "${bin}/agentrun" \
    "${endpoint}" "${secrets}/tenant-token" "${inventory}" "${witness_v4}" "${witness_port}" "${mount_dir}/node" \
    "${report_dir}/workers-tcp-backpressure" > "${report_dir}/workers-tcp-backpressure.log" 2>&1; then
    acc_pass "one backpressured TCP flow completes worker resource sampling"
  else
    acc_fail "backpressured TCP worker resource sampling"
  fi

  # The hub before the collision rounds.
  ip netns exec "${hub}" conntrack -S > "${report_dir}/hub-conntrack-before.txt" 2>&1
  ip netns exec "${hub}" nft -j list ruleset > "${report_dir}/hub-rules.json" 2>&1
  ip netns exec "${hub}" cat /proc/net/snmp > "${report_dir}/hub-snmp-before.txt" 2>&1

  # The probes bind fixed guest source ports: UDP 40123 and TCP 40124, plus each round's offset.
  if [[ "${AGENTRUN_EGRESS_COLLISION_TRACE:-0}" == 1 ]]; then
    trace=1
    ip netns exec "${hub}" nft add table inet collision_probe
    ip netns exec "${hub}" nft 'add chain inet collision_probe input_trace { type filter hook prerouting priority -470; policy accept; }'
    ip netns exec "${hub}" nft 'add rule inet collision_probe input_trace meta l4proto udp udp sport 40123 meta nftrace set 1'
    acc_start collision-trace "${report_dir}/hub-trace.log" ip netns exec "${hub}" nft monitor trace
  fi
  acc_start collision-capture "${report_dir}/hub-capture.log" ip netns exec "${hub}" \
    tcpdump -i any -U -nn -s 160 -w "${report_dir}/hub.pcap" 'udp port 40123 or udp port 7'

  for round in 0 1 2 3 4; do
    if (( round == 0 )); then
      output="${report_dir}/workers-collision.jsonl"
    else
      output="${report_dir}/workers-collision-${round}.jsonl"
    fi
    if AGENTRUN_EGRESS_COLLISION_SOURCE_OFFSET=$(( round * 2 )) scripts/egress-collision-probe.sh \
      "${bin}/agentrun" "${endpoint}" "${secrets}/tenant-token" "${inventory}" "${witness_v4}" "${witness_v6}" \
      "${witness_port}" "${output}" >> "${report_dir}/workers-collision.log" 2>&1; then
      acc_pass "50 guests pass one-shot UDP and zero-retransmission TCP, round ${round}"
    else
      acc_fail "identical-source-port collision regression, round ${round}"
    fi
    ip netns exec "${hub}" ss -u -a -n > "${report_dir}/hub-udp-queues-${round}.txt" 2>&1
    if awk 'NR > 1 && $2 != 0 { found = 1 } END { exit !found }' "${report_dir}/hub-udp-queues-${round}.txt"; then
      acc_fail "UDP sockets retain unread requests after collision round ${round}"
    fi
  done

  acc_stop_checked collision-capture
  if (( trace )); then
    acc_stop_checked collision-trace
    ip netns exec "${hub}" nft delete table inet collision_probe
  fi
  ip netns exec "${hub}" cat /proc/net/snmp > "${report_dir}/hub-snmp-after.txt" 2>&1
  ip netns exec "${hub}" conntrack -S > "${report_dir}/hub-conntrack-after.txt" 2>&1

  scripts/egress-worker-resources.sh "${mount_dir}/node" "${report_dir}/workers-after-collision" "${profile}" \
    > "${report_dir}/workers-after-collision.jsonl" || acc_fail "post-collision resource sampling failed"
  ip netns exec "${witness_ns}" cat /proc/net/snmp > "${report_dir}/witness-snmp.txt" 2>&1
  ip netns exec "${witness_ns}" cat /proc/net/snmp6 > "${report_dir}/witness-snmp6.txt" 2>&1

  net_uid="$(worker_net_uid)"
  if scripts/egress-worker-capacity.sh "${bin}/agentrun" "${endpoint}" "${secrets}/tenant-token" \
    "${bin}/agentrun-bench-egress-inspect" "${mount_dir}/node" "${mount_dir}/run" "${net_uid}" \
    "${report_dir}/workers-capacity.json" > "${report_dir}/workers-capacity.log" 2>&1; then
    acc_pass "the 51st VM takes another worker without moving existing owners"
  else
    acc_fail "worker group capacity boundary"
  fi

  for id in "${guests[@]}"; do
    succeeds "kill resource guest ${id}" tenant sandbox delete "${id}"
  done
  cat "${audit_file}".* > "${report_dir}/workers-collision-audit.jsonl" 2>/dev/null
  expect_bound "resource population leaves no binding" 0
}

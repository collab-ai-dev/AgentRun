#!/usr/bin/env bash
# Replicas and host loss: a running sandbox gets a replica, keeps getting rounds, survives a
# silent owner, and comes back on another node when its owner's host is lost.
#
# Run by scripts/managed-cell-acceptance.sh --host-loss over a cell of two or more nodes; it
# asserts the environment the cell passes rather than building one.
#
# - Within four periods the sandbox's anchor is active with a replica round at tenancy 0. The
#   guest writes a file and 32 MiB of /dev/urandom into /dev/shm, with their sha256, and spins,
#   keeping its CPU above one period's budget so its node takes the rounds; a later round must
#   follow. Then the spinner stops: after a period and 30 s to settle, two more periods take no
#   round of it, and its node counts the rounds it skipped as idle
#   (agentrun_replica_rounds_total{outcome="idle"}). A guest clock loop records the longest gap
#   while rounds run (a bound on what a round stops the guest for), and the rounds captured
#   meanwhile ({outcome="captured"}).
# - A silent node: its control process stopped for two periods and 30 s still owns the sandbox at
#   tenancy 0.
# - Host loss: every process in the owner's three pid files, and every pid its owner manifests
#   name whose comm starts firecracker or agentrun (a pid reused by another process is left
#   alone), is killed, and its incarnation retired. Within 180 s the anchor is active at tenancy
#   1, with no pending restore, on another node; the API reads running; the file and the memory's
#   sha256 are there. The lost node is written to <report>/host-loss/lost-node for the cell.
#
# Prints PASS, FAIL and LATENCY lines the cell relays; exit 1 when any step failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh

: "${CELL_API_ENDPOINT:?}" "${CELL_TENANT_TOKEN_FILE:?}" "${CELL_AGENTRUN_BIN:?}"
: "${CELL_STORE_URL:?}" "${CELL_STORE_ADMIN_TOKEN_FILE:?}" "${CELL_NODE_CONTROL_TOKEN_FILE:?}"
: "${CELL_NODE_NAMES:?}" "${CELL_NODE_UIDS:?}" "${CELL_NODE_INGRESSES:?}" "${CELL_NODE_DATA_DIRS:?}"
: "${CELL_NODE_PID_FILES:?}" "${CELL_NODE_METRICS:?}" "${CELL_REPLICA_PERIOD_SECS:?}" "${CELL_REPORT_DIR:?}"

read -r -a names <<< "${CELL_NODE_NAMES}"
read -r -a uids <<< "${CELL_NODE_UIDS}"
read -r -a pid_files <<< "${CELL_NODE_PID_FILES}"
read -r -a metrics_urls <<< "${CELL_NODE_METRICS}"
read -r -a control_tokens <<< "${CELL_NODE_CONTROL_TOKEN_FILES:-${CELL_NODE_CONTROL_TOKEN_FILE}}"
read -r -a system_dirs <<< "${CELL_NODE_SYSTEM_DIRS:-${CELL_NODE_DATA_DIRS}}"
nodes=${#names[@]}
(( nodes >= 2 )) || acc_die "host loss needs at least two nodes"
period="${CELL_REPLICA_PERIOD_SECS}"
[[ "${period}" =~ ^[0-9]+$ ]] && (( period > 0 )) || acc_die "CELL_REPLICA_PERIOD_SECS is no period: ${period}"
# The admin worker's role: the store admits an incarnation's retirement from it alone, and it reads
# anchors too.
store_token="${CELL_STORE_ADMIN_TOKEN_FILE}"
dir="${CELL_REPORT_DIR}/host-loss"
mkdir -p "${dir}"
out="${dir}/answer.json"

http() { # <url> <token file> <method> [body]: prints the status; the answer is in ${out}
  local args=(-sS -o "${out}" -w '%{http_code}' -X "$3" --max-time 60 -H "Authorization: Bearer $(cat "$2")")
  [[ -n "${4-}" ]] && args+=(-H 'content-type: application/json' --data-binary "$4")
  # A deletion carries an Idempotency-Key of its own, which the API asks of it.
  [[ "$3" == DELETE ]] && args+=(-H "Idempotency-Key: $(python3 -I -c 'import uuid; print(uuid.uuid4())')")
  : > "${out}"
  curl "${args[@]}" "$1" 2>> "${dir}/curl.log" || echo 000
}
field() { python3 -c 'import json,sys
try:
    d = json.load(open(sys.argv[1]))
    for part in sys.argv[2].split("."):
        d = d[part] if isinstance(d, dict) else None
    print("" if d is None else d)
except Exception:
    pass' "${out}" "$1"; }
anchor() { # <id>: the store's anchor, in ${out}
  http "${CELL_STORE_URL}/internal/v1/anchors/$1" "${store_token}" GET > /dev/null
}
guest() { # <id> <shell command>: its standard output
  AGENTRUN_TOKEN="$(cat "${CELL_TENANT_TOKEN_FILE}")" "${CELL_AGENTRUN_BIN}" --endpoint "${CELL_API_ENDPOINT}" \
    sandbox exec "$1" -- sh -c "$2" 2>> "${dir}/guest.log"
}
rounds() { # <outcome> [node index]: the replica rounds the node (else every node) counted so
  local k n from=0 to="${nodes}" total=0 token
  [[ -n "${2-}" ]] && { from="$2"; to=$(( $2 + 1 )); }
  for (( k = from; k < to; k++ )); do
    token="${control_tokens[k]:-${CELL_NODE_CONTROL_TOKEN_FILE}}"
    n="$(curl -sS --max-time 10 ${CELL_CA_FILE:+--cacert "${CELL_CA_FILE}"} \
        -H "Authorization: Bearer $(cat "${token}")" "${metrics_urls[k]}" 2>> "${dir}/curl.log" \
      | awk -v want="outcome=\"$1\"" '/^agentrun_replica_rounds_total\{/ && index($0, want) { s += $NF } END { printf "%d", s }')"
    total=$(( total + ${n:-0} ))
  done
  echo "${total}"
}
index_of() { # <node id>
  local k
  for (( k = 0; k < nodes; k++ )); do [[ "${names[k]}" == "$1" ]] && { echo "$k"; return 0; }; done
  return 1
}

# The sandbox.
status="$(http "${CELL_API_ENDPOINT}/v1/sandboxes" "${CELL_TENANT_TOKEN_FILE}" POST \
  '{"source":{"kind":"boot","template":"acceptance","vcpus":2,"mem_mib":512}}')"
id="$(field sandbox_id)"
[[ "${status}" == 201 && -n "${id}" ]] || acc_die "the sandbox was not created: ${status} $(head -c 300 "${out}")"
acc_pass "a sandbox for the replicas is created (${id})"

# Its state: a file, 32 MiB of memory, their digests; a spinner and a clock loop.
guest "${id}" 'head -c 4096 /dev/urandom > /root/replica-file && dd if=/dev/urandom of=/dev/shm/replica-blob bs=1M count=32 2>/dev/null && sync' \
  || acc_fail "the guest did not write its file and memory"
want="$(guest "${id}" 'sha256sum /root/replica-file /dev/shm/replica-blob | cut -d" " -f1 | tr "\n" " "')"
[[ "${want}" =~ ^[0-9a-f]{64}\ [0-9a-f]{64}\ $ ]] || acc_fail "the guest's digests read ${want:-nothing}"
# The spinner records its pid, so the idle step can stop it and start it again.
spin='nohup sh -c "while :; do :; done" > /dev/null 2>&1 & echo $! > /dev/shm/replica-spinner'
clock_loop='max=0; prev=$(cut -d" " -f1 /proc/uptime | tr -d .); while :; do sleep 0.1; now=$(cut -d" " -f1 /proc/uptime | tr -d .); gap=$((now - prev)); if [ "$gap" -gt "$max" ]; then max=$gap; echo "$max" > /dev/shm/max-gap-cs; fi; prev=$now; done'
guest "${id}" "${spin}; nohup sh -c '${clock_loop}' > /dev/null 2>&1 &" \
  || acc_fail "the guest's spinner and clock loop did not start"
# The rounds every node captured before the clock loop ran.
captured_before="$(rounds captured)"

# A replica within four periods, then a later round.
round_of() { anchor "$1"; [[ "$(field state)" == active ]] && field replica.round; }
deadline=$(( $(acc_now_ms) + 4 * period * 1000 ))
first_round=""
while (( $(acc_now_ms) < deadline )); do
  first_round="$(round_of "${id}")"
  [[ -n "${first_round}" ]] && break
  sleep 2
done
if [[ -n "${first_round}" && "$(field tenancy)" == 0 ]]; then
  acc_pass "the sandbox has a replica within four periods (round ${first_round}, tenancy 0)"
else
  acc_fail "no replica round within four periods: $(head -c 300 "${out}")"
fi
owner="$(field owner.node_id)"
deadline=$(( $(acc_now_ms) + 3 * period * 1000 ))
later=""
while [[ -n "${first_round}" ]] && (( $(acc_now_ms) < deadline )); do
  later="$(round_of "${id}")"
  [[ -n "${later}" ]] && (( later > first_round )) && break
  later=""
  sleep 2
done
if [[ -n "${later}" ]]; then acc_pass "a later round follows (${later})"; else acc_fail "no round followed round ${first_round:-none}"; fi

# The rounds captured while the guest's clock loop ran, on every node.
captured_during=$(( $(rounds captured) - captured_before ))

# An idle guest: once its spinner stopped and a period and 30 s settled the round its last busy
# period owed (its capture and its commit), two more periods take no round of it, and its node
# counts them idle.
acc_note "an idle replicated sandbox costs no round"
owner_index="$(index_of "${owner}")" || owner_index=""
guest "${id}" 'kill "$(cat /dev/shm/replica-spinner)"' || acc_fail "the guest's spinner could not be stopped"
sleep $(( period + 30 ))
idle_round="$(round_of "${id}")"
idle_before="$(rounds idle "${owner_index}")"
sleep $(( period * 2 ))
acc_expect "an idle guest's replica takes no round in two periods" "${idle_round:-none}" "$(round_of "${id}" || true)"
idle_after="$(rounds idle "${owner_index}")"
if (( idle_after > idle_before )); then
  acc_pass "its node counts the rounds the idle guest skipped (${idle_before} -> ${idle_after} idle)"
else
  acc_fail "its node counted no idle round in two periods (${idle_before} -> ${idle_after})"
fi
guest "${id}" "${spin}" || acc_fail "the guest's spinner did not start again"

# What a round stops, as the guest sees it: the longest gap between two clock reads bounds it,
# with the host's scheduling noise in it.
gap="$(guest "${id}" 'cat /dev/shm/max-gap-cs 2>/dev/null')"
if [[ "${gap}" =~ ^[0-9]+$ ]]; then
  acc_note "LATENCY replica rounds: the guest clock's longest gap $(( gap * 10 )) ms (shared host)"
  if (( captured_during > 0 )); then
    acc_pass "the longest clock gap spans ${captured_during} captured round(s)"
  else
    acc_fail "no round was captured while the guest's clock loop ran"
  fi
else
  acc_fail "no round's stop was measured: the guest answered '${gap}'"
fi

# A silent node keeps its sandbox.
k="$(index_of "${owner}")" || acc_die "the anchor's owner ${owner:-none} is no node of the cell"
control_pid="$(cat "${pid_files[k]%%,*}" 2>/dev/null | cut -d' ' -f1)"
if [[ "${control_pid}" =~ ^[0-9]+$ ]] && kill -STOP "${control_pid}" 2>/dev/null; then
  sleep $(( 2 * period + 30 ))
  anchor "${id}"
  still="$(field owner.node_id)/$(field tenancy)"
  kill -CONT "${control_pid}"
  acc_expect "a silent node still owns its sandbox at tenancy 0" "${owner}/0" "${still}"
else
  acc_fail "the control process of ${owner} (${control_pid:-no pid}) could not be stopped"
fi

# Host loss.
killed=()
kill_named() { # <pid>: killed only if it is a VMM or a node process
  local pid="$1" comm
  [[ "${pid}" =~ ^[0-9]+$ ]] || return 0
  comm="$(cat "/proc/${pid}/comm" 2>/dev/null)"
  [[ "${comm}" == firecracker* || "${comm}" == agentrun* || "${comm}" == cloud-hyperviso* ]] || return 0
  kill -KILL "${pid}" 2>/dev/null && killed+=("${pid}:${comm}")
}
IFS=',' read -r -a files <<< "${pid_files[k]}"
for file in "${files[@]}"; do kill_named "$(cut -d' ' -f1 "${file}" 2>/dev/null)"; done
for manifest in "${system_dirs[k]}"/vms/*/owner.json; do
  [[ -f "${manifest}" ]] || continue
  kill_named "$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1])).get("pid",""))' "${manifest}" 2>/dev/null)"
done
printf '%s\n' "${owner}" > "${dir}/lost-node"
acc_note "host loss of ${owner}: killed ${killed[*]:-nothing}"
lost_at=$(( $(acc_now_ms) ))
status="$(http "${CELL_STORE_URL}/internal/v1/registry/nodes/${owner}/incarnations/${uids[k]}" "${store_token}" DELETE)"
acc_expect "the lost node's incarnation is retired" 200 "${status}"

deadline=$(( lost_at + 180000 ))
back=""
while (( $(acc_now_ms) < deadline )); do
  anchor "${id}"
  if [[ "$(field state)" == active && "$(field tenancy)" == 1 && -z "$(field pending)" \
        && -n "$(field owner.node_id)" && "$(field owner.node_id)" != "${owner}" ]]; then
    back="$(field owner.node_id)"
    break
  fi
  sleep 2
done
if [[ -n "${back}" ]]; then
  acc_pass "within 180 s the sandbox is active at tenancy 1 on ${back}"
  acc_note "LATENCY host loss: the sandbox came back in $(( $(acc_now_ms) - lost_at )) ms"
else
  acc_fail "the sandbox did not come back on another node within 180 s: $(head -c 300 "${out}")"
fi
http "${CELL_API_ENDPOINT}/v1/sandboxes/${id}" "${CELL_TENANT_TOKEN_FILE}" GET > /dev/null
acc_expect "the API reads the sandbox running" running "$(field state)"
got="$(guest "${id}" 'sha256sum /root/replica-file /dev/shm/replica-blob | cut -d" " -f1 | tr "\n" " "')"
acc_expect "the file and the memory are the guest's own after the loss" "${want}" "${got}"

status="$(http "${CELL_API_ENDPOINT}/v1/sandboxes/${id}" "${CELL_TENANT_TOKEN_FILE}" DELETE)"
acc_expect "the replicated sandbox is ended" 200 "${status}"
if unported="$(acc_unported_list)"; then
  acc_note "not yet ported: ${unported}"
fi
(( ACC_FAILURES == 0 ))

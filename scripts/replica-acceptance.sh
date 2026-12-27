#!/usr/bin/env bash
# Replicas and host loss: a running sandbox gets a replica, keeps getting rounds, survives a
# silent owner, and comes back on another node when its owner's host is lost.
#
# Run by scripts/managed-cell-acceptance.sh --host-loss over a cell of two or more nodes; it
# asserts the environment the cell passes rather than building one.
#
# - Within four periods the sandbox's anchor is active with a replica round at tenancy 0. The
#   guest writes a file and 32 MiB of /dev/urandom into /dev/shm, with their sha256, runs the
#   writer of scripts/replica-writer.py, and spins, keeping its CPU above one period's budget so
#   its node takes the rounds; a later round must follow. Then the spinner and the writer stop:
#   after a period and 30 s to settle, two more periods take no round of it, and its node counts
#   the rounds it skipped as idle (agentrun_replica_rounds_total{outcome="idle"}). A guest clock
#   loop records the longest gap while rounds run (a bound on what a round stops the guest for),
#   and the rounds captured meanwhile ({outcome="captured"}).
# - A silent node: its control process stopped for two periods and 30 s still owns the sandbox at
#   tenancy 0.
# - Delta rounds: CELL_REPLICA_ROUNDS (10) more rounds are committed while the writer writes, and
#   the drill samples its last block all along.
# - Host loss: every process in the owner's three pid files, every process that a record under the
#   node's system directory names (VMMs, pagers, block workers, exporters), and its egress workers
#   are ended, and its incarnation retired. Within 180 s the anchor is active at tenancy
#   1, with no pending restore, on another node; the API reads running; the file and the memory's
#   sha256 are there, read past the guest's page cache. The lost node is written to
#   <report>/host-loss/lost-node for the cell.
# - What the delta rounds carried: the recovered guest's journal goes past the first full copy and
#   holds what was written before the last round, and every block of the last 4,095 in its file and
#   in its memory is as it was written.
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
# A guest is busy from ten thousandths of a CPU (replica.busy_cpu_permille), here in tenths of one.
busy_tenths=100
[[ "${period}" =~ ^[0-9]+$ ]] && (( period > 0 )) || acc_die "CELL_REPLICA_PERIOD_SECS is no period: ${period}"
# The admin worker's role: the store admits an incarnation's retirement from it alone, and it reads
# anchors too.
store_token="${CELL_STORE_ADMIN_TOKEN_FILE}"
dir="${CELL_REPORT_DIR}/host-loss"
mkdir -p "${dir}"
out="${dir}/answer.json"
more_rounds="${CELL_REPLICA_ROUNDS:-10}"
[[ "${more_rounds}" =~ ^[0-9]+$ ]] && (( more_rounds >= 2 )) || acc_die "CELL_REPLICA_ROUNDS is not two or more: ${more_rounds}"

# A control process that this script stopped goes on, however the script ends.
stopped_pid=""
continue_stopped() {
  [[ -n "${stopped_pid}" ]] || return 0
  kill -CONT "${stopped_pid}" 2>/dev/null
  stopped_pid=""
}
trap continue_stopped EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP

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
round_of() { anchor "$1"; [[ "$(field state)" == active ]] && field replica.round; }
vmm_cpu_usec() { # <id>: the CPU time of its VMM's cgroup, in microseconds
  python3 -I - "$1" "${system_dirs[@]}" <<'PY'
import glob, json, sys
for path in (p for root in sys.argv[2:] for p in glob.glob(root + "/vms/*/owner.json")):
    try:
        owner = json.load(open(path))
        if owner["owner_lease"]["sandbox_id"] != sys.argv[1]:
            continue
        group = next(line[3:].strip() for line in open(f"/proc/{owner['pid']}/cgroup") if line.startswith("0::"))
        print(next(line.split()[1] for line in open(f"/sys/fs/cgroup{group}/cpu.stat") if line.startswith("usage_usec")))
        break
    except (OSError, ValueError, KeyError, TypeError, StopIteration):
        continue
PY
}
vmm_cpu_tenths() { # <id> <seconds>: what its VMM uses over so long, in tenths of a thousandth of a CPU
  local before after
  before="$(vmm_cpu_usec "$1")"
  sleep "$2"
  after="$(vmm_cpu_usec "$1")"
  [[ "${before}" =~ ^[0-9]+$ && "${after}" =~ ^[0-9]+$ ]] && echo $(( (after - before) / ($2 * 100) ))
}
tenths() { printf '%d.%d' $(( $1 / 10 )) $(( $1 % 10 )); }

# The writer in the guest, and its samples: `<label> <n> <digest>` lines in ${samples}.
samples="${dir}/samples"
: > "${samples}"
writer_at="--dir /root/replica-writer"
start_writer() { # <id>
  guest "$1" "python3 -c 'import base64, sys; open(sys.argv[1], \"wb\").write(base64.b64decode(sys.argv[2]))' /root/replica-writer.py '$(base64 -w0 < scripts/replica-writer.py)' \
    && { nohup python3 /root/replica-writer.py write ${writer_at} --memory /dev/shm/replica-writer > /root/replica-writer.log 2>&1 < /dev/null & echo \$! > /dev/shm/replica-writer.pid; }"
}
signal_writer() { guest "$1" "kill -$2 \"\$(cat /dev/shm/replica-writer.pid)\""; } # <id> <signal>
sample() { # <id> <label>: the writer's last block into ${sampled}, and its line into the samples
  local line
  sampled=""
  line="$(guest "$1" "python3 /root/replica-writer.py last ${writer_at}")" || return 1
  [[ "${line}" =~ ^([0-9]+)\ [0-9a-f]{32}$ ]] || return 1
  sampled="${BASH_REMATCH[1]}"
  printf '%s %s\n' "$2" "${line}" >> "${samples}"
}
# watch_rounds <id> <rounds> <seconds>: samples the writer until so many more rounds are committed.
# Leaves the last one in ${last_round}, and in ${floor} a block that was written before that round was
# captured: a round is captured after the round before it was committed, so a sample taken before the
# last read that did not show the round before is old enough.
watch_rounds() {
  local id="$1" wanted="$2" deadline=$(( $(acc_now_ms) + $3 * 1000 ))
  local seen now older="" next_floor="" newest=""
  floor="" last_round=""
  seen="$(round_of "${id}")"
  while (( $(acc_now_ms) < deadline )); do
    older="${newest}"
    sample "${id}" seen && newest="${sampled}"
    now="$(round_of "${id}")"
    if [[ -n "${now}" ]] && (( now > ${seen:-0} )); then
      wanted=$(( wanted - now + ${seen:-0} ))
      seen="${now}"
      floor="${next_floor}" next_floor="${older}" last_round="${now}"
      (( wanted <= 0 )) && [[ -n "${floor}" ]] && return 0
    fi
    sleep 2
  done
  return 1
}

# The processes of a lost host.
start_ticks() { # <pid>: its start time as its records have it; nothing for one that ended
  local stat
  stat="$(cat "/proc/$1/stat" 2>/dev/null)" || return 1
  read -r -a stat <<< "${stat##*) }"
  [[ "${stat[0]}" != Z ]] && echo "${stat[19]}"
}
recorded() { # <system dir>: `<pid> <start ticks> <record>` of every process that a record there names
  python3 -I -c 'import json, os, sys
root = sys.argv[1]
for at, directories, names in os.walk(root):
    if at[len(root):].count(os.sep) >= 3:
        directories.clear()
    for name in sorted(names):
        if not name.endswith(".json"):
            continue
        path = os.path.join(at, name)
        try:
            with open(path) as handle:
                record = json.load(handle)
            start = next(record[key] for key in ("process_start_ticks", "start_time", "start_ticks") if key in record)
            if record["pid"] > 0 and not record.get("ended"):
                print(record["pid"], start, path[len(root) + 1:])
        except (OSError, ValueError, KeyError, TypeError, AttributeError, StopIteration):
            continue' "$1"
}
end_recorded() { # <system dir>: ends them all; a pid that another process has by now is left alone
  local pid start record left=""
  : > "${dir}/ended"
  while read -r pid start record; do
    [[ "$(start_ticks "${pid}")" == "${start}" ]] || continue
    kill -KILL "${pid}" 2>/dev/null
    printf '%s %s %s\n' "${pid}" "${start}" "${record}" >> "${dir}/ended"
  done < <(recorded "$1")
  local try
  for try in 1 2 3 4 5 6 7 8 9 10; do
    left=""
    while read -r pid start record; do
      [[ "$(start_ticks "${pid}")" == "${start}" ]] && left+=" ${pid}:${record}"
    done < "${dir}/ended"
    [[ -z "${left}" ]] && break
    sleep 1
  done
  if [[ -n "${left}" ]]; then
    acc_fail "processes of the lost node run on:${left}"
  else
    acc_pass "no process that the lost node recorded runs on ($(wc -l < "${dir}/ended" | tr -d ' ') ended)" \
      "no process that the lost node recorded runs on"
  fi
}
end_egress_workers() { # <system dir>: the units its group records name
  local record unit
  for record in "$1"/egress-workers/groups/*.json; do
    [[ -f "${record}" ]] || continue
    unit="$(acc_json "${record}" unit 2>/dev/null)"
    [[ "${unit}" =~ ^agentrun-egress-[0-9a-f]{16}-[0-9a-f]{32}\.service$ ]] && systemctl stop "${unit}" 2>/dev/null
  done
}

# What the recovered guest holds, judged: the writer is stopped first, for it writes on over the ring.
judge_writer() { # <id> <first copy's last block> <block before the last round>
  local id="$1" word text
  signal_writer "${id}" KILL || acc_fail "the recovered guest's writer could not be stopped"
  guest "${id}" "echo '$(base64 -w0 < "${samples}")' | base64 -d > /root/replica-samples; \
    python3 /root/replica-writer.py check ${writer_at} --memory /dev/shm/replica-writer --samples /root/replica-samples" \
    > "${dir}/writer.json"
  while read -r word text; do
    case "${word}" in
      PASS) acc_pass "${text}" ;;
      FAIL) acc_fail "${text}" ;;
      NOTE) acc_note "the guest's writer: ${text}" ;;
    esac
  done < <(python3 scripts/replica-writer.py judge --report "${dir}/writer.json" --first "$2" --floor "$3")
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
guest "${id}" "${spin}; nohup sh -c '${clock_loop}' > /dev/null 2>&1 & echo \$! > /dev/shm/replica-clock" \
  || acc_fail "the guest's spinner and clock loop did not start"
start_writer "${id}" || acc_fail "the guest's writer did not start"
# The rounds every node captured before the clock loop ran.
captured_before="$(rounds captured)"

# A replica within four periods, then a later round.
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
# The first copy was captured before now, so it holds no block after this one.
sample "${id}" first || acc_die "the guest's writer wrote nothing: $(guest "${id}" 'tail -c 300 /root/replica-writer.log')"
first_copy="${sampled}"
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

# What a round stops, as the guest sees it: the longest gap between two clock reads bounds it, with
# the loop's own sleep of 100 ms taken off and the host's scheduling noise in it.
gap="$(guest "${id}" 'cat /dev/shm/max-gap-cs 2>/dev/null')"
if [[ "${gap}" =~ ^[0-9]+$ ]]; then
  acc_note "LATENCY replica rounds: the guest clock's longest gap $(( gap * 10 > 100 ? gap * 10 - 100 : 0 )) ms beyond the loop's 100 ms (shared host)"
  if (( captured_during > 0 )); then
    acc_pass "the longest clock gap spans ${captured_during} captured round(s)"
  else
    acc_fail "no round was captured while the guest's clock loop ran"
  fi
else
  acc_fail "no round's stop was measured: the guest answered '${gap}'"
fi

# An idle guest. Once its spinner, its clock loop and its writer stopped, its kernel still reclaims
# file pages until the agent's pacer finds nothing left to give back, at looks 30 s apart. The
# reclaim wakes 200 times a second, which alone makes a guest busy where a wake is dear (a nested
# KVM). So the step waits for its end, then a period and 30 s for the round that is owed (its capture
# and its commit); two more periods take no round, and the node counts them idle.
acc_note "an idle replicated sandbox costs no round"
owner_index="$(index_of "${owner}")" || owner_index=""
guest "${id}" 'kill "$(cat /dev/shm/replica-spinner)" "$(cat /dev/shm/replica-clock)"' \
  || acc_fail "the guest's spinner and clock loop could not be stopped"
signal_writer "${id}" STOP || acc_fail "the guest's writer could not be stopped"
stopped_at="$(acc_now_ms)"
most=0 used=""
while (( $(acc_now_ms) < stopped_at + 240000 )); do
  used="$(vmm_cpu_tenths "${id}" 10)"
  [[ -n "${used}" ]] || break
  (( used < busy_tenths )) && break
  (( used > most )) && most="${used}"
done
if [[ -n "${used}" ]] && (( used < busy_tenths )); then
  acc_pass "the guest's reclaim ends after its work (within $(( ($(acc_now_ms) - stopped_at) / 1000 )) s, at most $(tenths "${most}") thousandths of a CPU)"
else
  acc_fail "a guest that does nothing still uses ${used:-an unread number of} tenths of a thousandth of a CPU after $(( ($(acc_now_ms) - stopped_at) / 1000 )) s"
fi
sleep $(( period + 30 ))
# What a guest uses adds up over the periods it was skipped, so one more round may still come due.
# The two periods begin again at that one, which leaves nothing over: they take none.
begin_idle() { # <round>
  idle_round="$1" idle_since="$(acc_now_ms)"
  idle_before="$(rounds idle "${owner_index}")"
  idle_cpu="$(vmm_cpu_usec "${id}")"
}
begin_idle "$(round_of "${id}")"
added_up=0
while (( $(acc_now_ms) < idle_since + period * 2000 )); do
  sleep 1
  now="$(round_of "${id}")"
  # A store that did not answer names no round.
  [[ -z "${now}" || "${now}" == "${idle_round}" ]] && continue
  (( added_up++ )) && break
  acc_note "the idle guest's use since its last capture added up to a round (${now}); its two periods begin again"
  begin_idle "${now}"
done
used="$(vmm_cpu_usec "${id}")"
if [[ "${used}" =~ ^[0-9]+$ && "${idle_cpu}" =~ ^[0-9]+$ ]]; then
  acc_note "LATENCY idle guest: its VMM used $(tenths $(( (used - idle_cpu) * 10 / ($(acc_now_ms) - idle_since) ))) thousandths of a CPU over $(( ($(acc_now_ms) - idle_since) / 1000 )) s (shared host)"
else
  acc_fail "the idle guest's CPU time was not read: '${idle_cpu}', '${used}'"
fi
acc_expect "an idle guest's replica takes no round in two periods" "${idle_round:-none}" "$(round_of "${id}" || true)"
idle_after="$(rounds idle "${owner_index}")"
if (( idle_after > idle_before )); then
  acc_pass "its node counts the rounds the idle guest skipped (${idle_before} -> ${idle_after} idle)"
else
  acc_fail "its node counted no idle round in two periods (${idle_before} -> ${idle_after})"
fi
guest "${id}" "${spin}" || acc_fail "the guest's spinner did not start again"
signal_writer "${id}" CONT || acc_fail "the guest's writer did not go on"

# A silent node keeps its sandbox.
k="$(index_of "${owner}")" || acc_die "the anchor's owner ${owner:-none} is no node of the cell"
control_pid="$(cat "${pid_files[k]%%,*}" 2>/dev/null | cut -d' ' -f1)"
if [[ "${control_pid}" =~ ^[0-9]+$ ]] && kill -STOP "${control_pid}" 2>/dev/null; then
  stopped_pid="${control_pid}"
  sleep $(( 2 * period + 30 ))
  anchor "${id}"
  still="$(field owner.node_id)/$(field tenancy)"
  continue_stopped
  acc_expect "a silent node still owns its sandbox at tenancy 0" "${owner}/0" "${still}"
else
  acc_fail "the control process of ${owner} (${control_pid:-no pid}) could not be stopped"
fi

# More rounds, all of them deltas over the first copy, while the writer writes.
acc_note "${more_rounds} more rounds while the guest writes"
if watch_rounds "${id}" "${more_rounds}" $(( (more_rounds + 4) * period + 60 )); then
  acc_pass "${more_rounds} more rounds are committed while the guest writes (round ${last_round})" \
    "${more_rounds} more rounds are committed while the guest writes"
else
  acc_fail "${more_rounds} more rounds were not committed in time: the last is ${last_round:-none}"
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
printf '%s\n' "${owner}" > "${dir}/lost-node"
end_recorded "${system_dirs[k]}"
end_egress_workers "${system_dirs[k]}"
acc_note "host loss of ${owner}: killed ${killed[*]:-nothing}"
lost_at=$(( $(acc_now_ms) ))
status="$(http "${CELL_STORE_URL}/internal/v1/registry/nodes/${owner}/incarnations/${uids[k]}?confirm=true" "${store_token}" DELETE)"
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
judge_writer "${id}" "${first_copy}" "${floor:-${first_copy}}"
got="$(guest "${id}" 'sync; echo 3 > /proc/sys/vm/drop_caches; sha256sum /root/replica-file /dev/shm/replica-blob | cut -d" " -f1 | tr "\n" " "')"
acc_expect "the file and the memory are the guest's own after the loss" "${want}" "${got}"

status="$(http "${CELL_API_ENDPOINT}/v1/sandboxes/${id}" "${CELL_TENANT_TOKEN_FILE}" DELETE)"
acc_expect "the replicated sandbox is ended" 200 "${status}"
acc_verdict

#!/usr/bin/env bash
# A node's remote process stopped under creates: briefly, below its hung bound, and then past it.
#
# Run by scripts/managed-cell-acceptance.sh --fault over a cell of one node or two; it asserts the
# environment the cell passes rather than building one. The stopped node is the last.
#
# The remote process is stopped (SIGSTOP) for 3 s, below its 5 s hung bound: the node withdraws
# nothing and creates wait. Then for 12 s, past it: the node withdraws its remote backings and
# fails what needs them at once. A create goes every 0.5 s through both stops, each ended as soon
# as its holder is known, so the cell's room stays what it was. Every create answers 201 or 503,
# never 400: a node that fails a create now is a fault of now, never a combination no node serves.
# With two nodes, at least one create in the long stop lands on the other node, and the stopped
# node takes a create again within 20 s of SIGCONT (its fault score decays). With one, a create two
# seconds after each SIGCONT is ready. The process is SIGCONTed whatever failed.
#
# Prints PASS, FAIL and LATENCY lines the cell relays; exit 1 when any step failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh

: "${CELL_API_ENDPOINT:?}" "${CELL_TENANT_TOKEN_FILE:?}" "${CELL_TENANT_ID:?}" "${CELL_BENCH_BIN:?}"
: "${CELL_BENCH_VCPUS:?}" "${CELL_BENCH_MEM_MIB:?}" "${CELL_REMOTE_IMAGE_BIN:?}" "${CELL_ORIGIN_CONFIG:?}"
: "${CELL_TEMPLATE_OBJECTS:?}" "${CELL_NODE_CONTROL_TOKEN_FILE:?}" "${CELL_NODE_ENDPOINTS:?}"
: "${CELL_NODE_NAMES:?}" "${CELL_REMOTE_PIDS:?}" "${CELL_NODE_INGRESSES:?}" "${CELL_REPORT_DIR:?}"

read -r -a names <<< "${CELL_NODE_NAMES}"
read -r -a remote_pids <<< "${CELL_REMOTE_PIDS}"
read -r -a ingresses <<< "${CELL_NODE_INGRESSES}"
nodes=${#names[@]}
(( nodes == 1 || nodes == 2 )) || acc_die "the fault drill runs on one node or two, not ${nodes}"
(( ${#remote_pids[@]} == nodes && ${#ingresses[@]} == nodes )) \
  || acc_die "CELL_REMOTE_PIDS and CELL_NODE_INGRESSES do not name one entry per node"
stopped=$(( nodes - 1 ))
pid="${remote_pids[stopped]}"
[[ "${pid}" =~ ^[0-9]+$ ]] && kill -0 "${pid}" 2>/dev/null \
  || acc_die "the remote process of ${names[stopped]} (${pid:-no pid}) is not running"
comm="$(cat "/proc/${pid}/comm" 2>/dev/null)"
[[ "${comm}" == agentrund* ]] || acc_die "pid ${pid} is ${comm:-gone}, not the node's remote process"

dir="${CELL_REPORT_DIR}/fault"
mkdir -p "${dir}"
: > "${dir}/creates.tsv"
out="${dir}/answer.json"
bearer="$(cat "${CELL_TENANT_TOKEN_FILE}")"

# The API asks an Idempotency-Key of every mutation but a create: a new one per call.
idempotency_key() { python3 -I -c 'import uuid; print(uuid.uuid4())'; }
http() { # <method> <path> [body]: prints the status; the answer is in ${out}
  local args=(-sS -o "${out}" -w '%{http_code}' -X "$1" --max-time 60 -H "Authorization: Bearer ${bearer}")
  [[ -n "${3-}" ]] && args+=(-H 'content-type: application/json' --data-binary "$3")
  [[ "$1" != GET && ! ( "$1" == POST && "$2" == /v1/sandboxes ) ]] \
    && args+=(-H "Idempotency-Key: $(idempotency_key)")
  : > "${out}"
  curl "${args[@]}" "${CELL_API_ENDPOINT}$2" 2>> "${dir}/curl.log" || echo 000
}
field() { python3 -c 'import json,sys
try:
    d = json.load(open(sys.argv[1]))
    for part in sys.argv[2].split("."): d = d[part]
    print(d)
except Exception:
    pass' "${out}" "$1"; }

continued=0
resume_process() {
  (( continued )) && return
  kill -CONT "${pid}" 2>/dev/null
  continued=1
}
trap resume_process EXIT
trap 'resume_process; exit 1' TERM INT HUP

# The template the creates are of, its manifest from the encoder's report beside the objects.
reg="${dir}/registration.json"
: > "${dir}/deletes.tsv"
manifest="$(acc_overlay_digest "${CELL_TEMPLATE_OBJECTS}")"
[[ -n "${manifest}" ]] || acc_die "the overlay root ${CELL_TEMPLATE_OBJECTS} names no manifest"
"${CELL_REMOTE_IMAGE_BIN}" publish --dir "${CELL_TEMPLATE_OBJECTS}" --origin "${CELL_ORIGIN_CONFIG}" \
  --manifest "${manifest}" --backend "${ACC_TEMPLATE_BACKEND:-firecracker}" > "${reg}" 2>> "${dir}/remote-image.log" \
  || acc_die "the template was not published: $(tail -2 "${dir}/remote-image.log" | tr '\n' ' ')"
status="$(http PUT "/v1/templates/${CELL_TENANT_ID}/fault" "$(cat "${reg}")")"
[[ "${status}" == 201 ]] || acc_die "the template fault answered ${status}, not 201: $(head -c 300 "${out}")"
acc_pass "the template ${CELL_TENANT_ID}/fault is registered (201)"
body="{\"source\":{\"kind\":\"boot\",\"template\":\"${CELL_TENANT_ID}/fault\",\"vcpus\":${CELL_BENCH_VCPUS},\"mem_mib\":${CELL_BENCH_MEM_MIB}}}"

holder() { # <id>: the index of the node whose ingress serves the sandbox, or nothing
  local endpoint port k
  http GET "/v1/sandboxes/$1" > /dev/null
  endpoint="$(field data_plane.endpoint)"
  port="${endpoint##*:}"
  port="${port%%/*}"
  for (( k = 0; k < nodes; k++ )); do
    [[ "${ingresses[k]##*:}" == "${port}" ]] && { echo "${k}"; return 0; }
  done
}

end_sandbox() { # <id>: ends it; its status goes to deletes.tsv, which the drill checks at its end
  local status
  status="$(curl -sS -o /dev/null -w '%{http_code}' -X DELETE --max-time 60 -H "Authorization: Bearer ${bearer}" \
    -H "Idempotency-Key: $(idempotency_key)" "${CELL_API_ENDPOINT}/v1/sandboxes/$1" 2>> "${dir}/curl.log" || echo 000)"
  printf '%s\t%s\n' "$1" "${status}" >> "${dir}/deletes.tsv"
}

ready() { # <id>: whether the sandbox reads running
  http GET "/v1/sandboxes/$1" > /dev/null
  [[ "$(field state)" == running ]]
}

# One create, in the background: its label, status and holder go to creates.tsv (each create has
# its own answer file, since several are in flight). Ended as soon as the holder is known.
create_once() { # <label>
  local out="${dir}/create.$$.${BASHPID}.json" status id k=""
  status="$(curl -sS -o "${out}" -w '%{http_code}' -X POST --max-time 60 -H "Authorization: Bearer ${bearer}" \
    -H 'content-type: application/json' --data-binary "${body}" "${CELL_API_ENDPOINT}/v1/sandboxes" \
    2>> "${dir}/curl.log" || echo 000)"
  if [[ "${status}" == 201 ]]; then
    id="$(python3 -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("sandbox_id") or d.get("id") or "")' "${out}" 2>/dev/null)"
    if [[ -n "${id}" ]]; then
      k="$(out="${out}" holder "${id}")"
      end_sandbox "${id}"
    fi
  fi
  [[ "${status}" =~ ^(201|503)$ ]] || cp "${out}" "${dir}/refused.${status}.$(date +%s%N).json" 2>/dev/null
  rm -f "${out}"
  printf '%s\t%s\t%s\n' "$1" "${status}" "${k:-?}" >> "${dir}/creates.tsv"
}

stop_for() { # <label> <secs>: stops the remote process and creates every 0.5 s meanwhile
  local label="$1" secs="$2" until
  kill -STOP "${pid}" || { acc_fail "the remote process could not be stopped"; return 1; }
  continued=0
  until=$(( $(acc_now_ms) + secs * 1000 ))
  while (( $(acc_now_ms) < until )); do
    create_once "${label}" &
    sleep 0.5
  done
  resume_process
  wait
  acc_note "the ${label} stop of ${secs} s ended; the remote process continued"
}

after_continue() { # <label>: the node serves again
  local deadline id status k
  if (( nodes == 2 )); then
    deadline=$(( $(acc_now_ms) + 20000 ))
    while (( $(acc_now_ms) < deadline )); do
      status="$(http POST /v1/sandboxes "${body}")"
      if [[ "${status}" == 201 ]]; then
        id="$(field sandbox_id)"
        k="$(holder "${id}")"
        end_sandbox "${id}"
        if [[ "${k}" == "${stopped}" ]]; then
          acc_pass "after the ${1} stop ${names[stopped]} takes a create within 20 s of SIGCONT"
          return
        fi
      fi
      sleep 1
    done
    acc_fail "after the ${1} stop ${names[stopped]} took no create within 20 s of SIGCONT"
  else
    sleep 2
    status="$(http POST /v1/sandboxes "${body}")"
    id="$(field sandbox_id)"
    local is_ready=0
    if [[ "${status}" == 201 && -n "${id}" ]]; then
      deadline=$(( $(acc_now_ms) + 60000 ))
      while (( $(acc_now_ms) < deadline )); do
        ready "${id}" && { is_ready=1; break; }
        sleep 0.5
      done
    fi
    if (( is_ready )); then
      acc_pass "a create two seconds after the ${1} stop's SIGCONT is ready"
    else
      acc_fail "a create two seconds after the ${1} stop's SIGCONT answered ${status} and is not ready"
    fi
    [[ -n "${id}" ]] && end_sandbox "${id}"
  fi
}

# The first create of a node pulls the template from the origin. Each node has served one before the
# first stop, so that what the stops show is the stop's.
served_by_every_node() {
  local -a served=()
  local deadline id status k
  deadline=$(( $(acc_now_ms) + 180000 ))
  while (( $(acc_now_ms) < deadline )); do
    status="$(http POST /v1/sandboxes "${body}")"
    if [[ "${status}" == 201 ]]; then
      id="$(field sandbox_id)"
      k="$(holder "${id}")"
      # Kept until every node has one: the next create then goes to the node with more room.
      [[ -z "${k}" ]] || served[k]="${served[k]:-} ${id}"
      (( ${#served[@]} == nodes )) && break
    fi
    sleep 1
  done
  for id in ${served[*]}; do end_sandbox "${id}"; done
  if (( ${#served[@]} == nodes )); then
    acc_pass "every node served a create of the template before the first stop"
  else
    acc_fail "only ${#served[@]} of ${nodes} node(s) served a create of the template within 180 s"
  fi
}
served_by_every_node

stop_for short 3
after_continue short
stop_for long 12
after_continue long

count() { # <awk condition over label $1, status $2, holder $3>
  awk -F'\t' "${1} { n++ } END { print n + 0 }" "${dir}/creates.tsv" 2>/dev/null || echo 0
}
creates="$(count 1)"
acc_expect "creates answered 400 during the stops" 0 "$(count '$2 == 400')"
acc_expect "creates answered other than 201 or 503 during the stops" 0 "$(count '$2 != 201 && $2 != 503')"
acc_note "LATENCY fault: ${creates} create(s) during the stops; short: $(count '$1 == "short" && $2 == 201') placed, $(count '$1 == "short" && $2 == 503') refused; long: $(count '$1 == "long" && $2 == 201') placed, $(count '$1 == "long" && $2 == 503') refused"
# Every sandbox the drill made is ended, and the tenant keeps none of the drill's template.
acc_expect "the drill's deletes answered other than 200" 0 \
  "$(awk -F'\t' '$2 != 200 { n++ } END { print n + 0 }' "${dir}/deletes.tsv")"
left=""
deadline=$(( $(acc_now_ms) + 60000 ))
while :; do
  status="$(http GET /v1/sandboxes)"
  left="$(python3 -I -c '
import json, sys
try:
    listed = json.load(open(sys.argv[1])).get("sandboxes", [])
except Exception:
    listed = None
if listed is None:
    print("unread")
else:
    print(sum(1 for s in listed if str(s.get("template", "")).startswith(sys.argv[2])))
' "${out}" "${CELL_TENANT_ID}/fault")"
  [[ "${status}" == 200 && "${left}" == 0 ]] && break
  (( $(acc_now_ms) >= deadline )) && break
  sleep 1
done
[[ "${status}" == 200 ]] || acc_fail "the tenant's sandboxes could not be listed after the drill (${status})"
acc_expect "the tenant's sandboxes of the drill's template left after it" 0 "${left}"
if (( nodes == 2 )); then
  other=$(( 1 - stopped ))
  if (( $(count "\$1 == \"long\" && \$2 == 201 && \$3 == \"${other}\"") > 0 )); then
    acc_pass "a create in the long stop landed on ${names[other]}"
  else
    acc_fail "no create in the long stop landed on ${names[other]}"
  fi
fi
acc_verdict

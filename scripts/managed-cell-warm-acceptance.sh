#!/usr/bin/env bash
# Warm stock end to end over a running managed cell.
#
# Run by scripts/managed-cell-acceptance.sh --warm over a cell it stands up; it asserts the
# environment the cell passes rather than building one, and registers its own templates from the
# cell's template image. In order:
#
# - Retired surfaces: each node's file passes --check as the node runs it, and a copy with a
#   [[pool.warm]] block fails it; PUT /internal/v1/warm-targets answers 404 or 405 everywhere.
# - Registration: a profile naming a bare template name (taken: a cell keeps a bare name's stock); one image is registered under
#   two names; a restore of the snapshot template before its startup build is refused
#   snapshot_not_ready; a snapshot profile set before its snapshot builds nothing and says why; a
#   second profile with the same source is refused.
# - Stock: the startup build, the snapshot profile at 2, a boot profile at 1, the tenant charged
#   for each, and no idle sandbox in any list.
# - A take (between two warm rounds, nothing being created): served warm and free, listed,
#   recorded, its memory guard as asked; a create refusing warm delivery is charged as any create;
#   the refill restores the stock.
# - Template stock is built for one shape; an egress policy other than the default still takes
#   stock (stock is built for the guest-visible network, the policy is bound by the take); a take
#   carries a toolkit mount and takes an export.
# - Retirement: deleting a profile gives its charge back; the list ends empty.
# - A profile that names a network (with the DNS witness): its application's held connection, kept
#   by a take naming no network and silenced by a take under another one; a changed network
#   retires the stock built under the old one.
# - Mount slots (with live mounts): two takes bind one slot to two users' subpaths.
# - A profile no node can grow reads create_failed, holds nothing, and gives its charges back.
#
# Optional groups: the DNS witness (CELL_DNS_WITNESS_*, and CELL_DNS_WITNESS_LINES for its TCP
# loggers' lines, beside its query log by default), a toolkit source (CELL_TOOLKIT_SOURCE), live
# mounts (CELL_LIVEMOUNT_STORE); a section whose group is absent is skipped with
# a note. CELL_CA_FILE names the authority of a cell whose API answers over TLS, and
# CELL_CLIENT_CERT_FILE with CELL_CLIENT_KEY_FILE the certificate its internal routes ask for.
#
# Quota is read where the API servers charge it, the tenant's counter in Redis, and compared with
# the counter at the drill's start, so what the cell's earlier sections left there is not read as
# the drill's.
#
# Deliberately not asserted: forcing a domain to HIGH pressure (the controller's and the
# scheduler's own tests enumerate the response), and a take at SUSPECT or HIGH pressure (it needs a
# cell at its capacity, which a drill cannot reach without starving itself).
#
# Prints PASS, FAIL, SKIP and LATENCY lines the cell relays; exit 1 when any step failed. Its
# cleanup ends every sandbox and deletes every profile it made, whatever failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh

(( $# == 0 )) || acc_die "the warm drill takes no arguments: it reads the cell from its environment"
acc_args_checked

: "${CELL_API_ENDPOINT:?}" "${CELL_TENANT_TOKEN_FILE:?}" "${CELL_TENANT:?}" "${CELL_TENANT_ID:?}"
: "${CELL_REMOTE_IMAGE_BIN:?}" "${CELL_ORIGIN_CONFIG:?}" "${CELL_TEMPLATE_OBJECTS:?}" "${CELL_REPORT_DIR:?}"
: "${CELL_NODE_ENDPOINT:?}" "${CELL_NODE_ENDPOINTS:?}" "${CELL_NODE_CONFIG:?}" "${CELL_NODE_CONFIGS:?}"
: "${CELL_NODE_NAMES:?}" "${CELL_NODE_CONTROL_TOKEN_FILE:?}" "${CELL_NODE_CONTROL_TOKEN_FILES:?}"
: "${CELL_UNHOSTABLE_MEM_MIB:?}" "${CELL_AGENTRUND_BIN:?}" "${CELL_AGENTRUN_BIN:?}" "${CELL_POLICY_DIR:?}"
: "${CELL_DENY_ALWAYS:?}" "${CELL_REDIS_PORT:?}" "${CELL_REDIS_KEY_PREFIX:?}" "${CELL_ADMIN_METRICS:?}"
: "${CELL_METRICS_TOKEN_FILE:?}" "${CELL_API_CONFIG:?}" "${CELL_BENCH_VCPUS:?}" "${CELL_BENCH_MEM_MIB:?}"
: "${AGENTRUN_FIRECRACKER:?}" "${AGENTRUN_KERNEL:?}"

poll_secs="${CELL_POLICY_POLL_SECS:-5}"
backend="${ACC_TEMPLATE_BACKEND:-firecracker}"
vcpus="${CELL_BENCH_VCPUS}"
mem="${CELL_BENCH_MEM_MIB}"
for value in "${poll_secs}" "${vcpus}" "${mem}" "${CELL_UNHOSTABLE_MEM_MIB}" "${CELL_REDIS_PORT}"; do
  [[ "${value}" =~ ^[0-9]+$ ]] || acc_die "a count the cell passes is no number: ${value}"
done
read -r -a names <<< "${CELL_NODE_NAMES}"
read -r -a endpoints <<< "${CELL_NODE_ENDPOINTS}"
read -r -a configs <<< "${CELL_NODE_CONFIGS}"
read -r -a control_tokens <<< "${CELL_NODE_CONTROL_TOKEN_FILES}"
nodes=${#names[@]}
(( nodes >= 1 && ${#endpoints[@]} == nodes && ${#configs[@]} == nodes && ${#control_tokens[@]} == nodes )) \
  || acc_die "CELL_NODE_NAMES, CELL_NODE_ENDPOINTS, CELL_NODE_CONFIGS and CELL_NODE_CONTROL_TOKEN_FILES do not name one entry per node"
[[ "${endpoints[0]}" == "${CELL_NODE_ENDPOINT}" && "${configs[0]}" == "${CELL_NODE_CONFIG}" \
  && "${control_tokens[0]}" == "${CELL_NODE_CONTROL_TOKEN_FILE}" ]] \
  || acc_die "CELL_NODE_ENDPOINT, CELL_NODE_CONFIG and CELL_NODE_CONTROL_TOKEN_FILE are not the first node's"
command -v redis-cli > /dev/null || acc_die "redis-cli is needed: the tenant's quota is read from the cell's Redis"
read -r guest_profile adapter_version <<< "$(acc_native_profile)"
[[ -n "${adapter_version:-}" ]] || acc_die "no guest network profile: $(acc_native_profile 2>&1)"

dir="${CELL_REPORT_DIR}/warm"
mkdir -p "${dir}" || acc_die "cannot make ${dir}"
out="${dir}/answer.json"
made="${dir}/sandboxes-made"
ended="${dir}/sandboxes-ended"
profiles_set="${dir}/profiles-set"
profiles_gone="${dir}/profiles-deleted"
reg="${dir}/registration.json"
: > "${made}"
: > "${ended}"
: > "${profiles_set}"
: > "${profiles_gone}"
bearer="$(cat "${CELL_TENANT_TOKEN_FILE}")" || acc_die "cannot read ${CELL_TENANT_TOKEN_FILE}"
tenant="${CELL_TENANT_ID}"
quota_key="${CELL_REDIS_KEY_PREFIX}:quota:${tenant}"
admin_metrics="http://${CELL_ADMIN_METRICS#http://}/metrics"

# ---------------------------------------------------------------------------------------------
# The public API.

# Every mutation but a create carries an idempotency key of its own; a create takes none.
api() { # <method> <path> [body or @file]: prints the status; the answer is in ${out}
  local method="$1" path="$2"
  local -a args=(-sS -o "${out}" -w '%{http_code}' -X "${method}" --max-time 120 -H "Authorization: Bearer ${bearer}")
  if [[ "${method}" != GET && ! ( "${method}" == POST && "${path}" == /v1/sandboxes ) ]]; then
    args+=(-H "Idempotency-Key: $(acc_uuid_v7)")
  fi
  [[ -n "${3-}" ]] && args+=(-H 'content-type: application/json' --data-binary "$3")
  [[ -n "${CELL_CA_FILE:-}" ]] && args+=(--cacert "${CELL_CA_FILE}")
  : > "${out}"
  curl "${args[@]}" "${CELL_API_ENDPOINT}${path}" 2>> "${dir}/curl.log" || true
}

jread() { # <file> <python expression over d>: its value (booleans as true/false), empty where it does not evaluate
  python3 -I -c '
import json, sys
try:
    d = json.load(open(sys.argv[1], encoding="utf-8"))
    v = eval(sys.argv[2], {"d": d})
except Exception:
    sys.exit(0)
if v is None:
    pass
elif isinstance(v, bool):
    print(str(v).lower())
elif isinstance(v, (dict, list)):
    print(json.dumps(v, sort_keys=True))
else:
    print(v)
' "$1" "$2"
}
field() { jread "${out}" "$1"; }

merge() { # <JSON object>...: one object, a later key over an earlier one
  python3 -I -c '
import json, sys
merged = {}
for part in sys.argv[1:]:
    merged.update(json.loads(part))
print(json.dumps(merged, separators=(",", ":")))
' "$@"
}

numeric() { [[ "${1:-}" =~ ^[0-9]+$ ]]; }

now_s() { local t="${EPOCHREALTIME:-$(date +%s)}"; printf '%s\n' "${t/,/.}"; }

# A create, made in this shell (never inside "$(...)") so its results are this shell's: status,
# sid and served. Every sandbox it made, and every attempt a refusal lists, is ended by the cleanup.
status="" sid="" served="" took_ms=0
create() { # <body>: the answer in ${out}, and a 201's also in ${dir}/created.json
  local id started
  started="$(acc_now_ms)"
  status="$(api POST /v1/sandboxes "$1")"
  took_ms=$(( $(acc_now_ms) - started ))
  sid="" served=""
  if [[ "${status}" == 201 ]]; then
    sid="$(field 'd["sandbox_id"]')"
    served="$(field 'd.get("served_from")')"
    cp "${out}" "${dir}/created.json"
  fi
  for id in ${sid} $(field '" ".join(d.get("sandbox_ids") or [])'); do
    printf '%s\n' "${id}" >> "${made}"
  done
}

end_sandbox() { # <id>: kills it; the cleanup does not kill it again
  [[ -n "${1:-}" ]] || return 0
  local status
  status="$(api DELETE "/v1/sandboxes/$1")"
  # A kill answers 200 with the final record; a sandbox already gone answers 404 or 410.
  [[ "${status}" =~ ^(200|404|410)$ ]] && printf '%s\n' "$1" >> "${ended}"
  [[ "${status}" == 200 ]] || acc_note "the kill of $1 answered ${status}: $(head -c 200 "${out}")"
}

end_all() { # kills every sandbox the drill made that it has not ended
  local id
  while read -r id; do
    [[ -n "${id}" ]] && ! grep -qxF "${id}" "${ended}" && end_sandbox "${id}"
  done < <(sort -u "${made}")
}

list_ids() { # the tenant's listed sandboxes, one ID a line, sorted
  [[ "$(api GET '/v1/sandboxes?limit=1000')" == 200 ]] || return 1
  field '"\n".join(s["sandbox_id"] for s in d["sandboxes"])' | sed '/^$/d' | sort
}

set_profile() { # <id> <request>: prints the status; the profile in ${out}
  local status
  status="$(api PUT "/v1/warm-profiles/$1" "$2")"
  [[ "${status}" == 200 ]] && printf '%s\n' "$1" >> "${profiles_set}"
  printf '%s\n' "${status}"
}

delete_profile() { # <id>: prints the status
  local status
  status="$(api DELETE "/v1/warm-profiles/$1")"
  [[ "${status}" =~ ^(200|404)$ ]] && printf '%s\n' "$1" >> "${profiles_gone}"
  printf '%s\n' "${status}"
}

wait_profile() { # <id> <python condition over d> <secs>: status 0 once the profile reads so; the last read in ${out}
  local deadline=$(( $(acc_now_ms) + $3 * 1000 ))
  while :; do
    [[ "$(api GET "/v1/warm-profiles/$1")" == 200 && "$(field "$2")" == true ]] && return 0
    (( $(acc_now_ms) < deadline )) || return 1
    sleep 2
  done
}

profile_reads() { # the last profile read, briefly
  field '"ready %s creating %s last_failure %s" % (d.get("ready"), d.get("creating"), d.get("last_failure"))'
}

wait_operation() { # <operation id> <secs>: prints its last state; its last read in ${out}
  local deadline=$(( $(acc_now_ms) + $2 * 1000 )) state=""
  while :; do
    [[ "$(api GET "/v1/operations/$1")" == 200 ]] && state="$(field 'd["state"]')"
    case "${state}" in succeeded | failed | cancelled) break ;; esac
    (( $(acc_now_ms) < deadline )) || break
    sleep 2
  done
  printf '%s\n' "${state:-unknown}"
}

# ---------------------------------------------------------------------------------------------
# Quota and the warm loop.

quota_policy="$(python3 -I - "${CELL_API_CONFIG}" "${CELL_TENANT}" <<'PY'
import sys, tomllib
try:
    config = tomllib.load(open(sys.argv[1], "rb"))
except (OSError, tomllib.TOMLDecodeError):
    sys.exit(0)
for tenant in config.get("tenants", []):
    if tenant.get("name") == sys.argv[2]:
        print(tenant.get("quota_mode", "off"), tenant.get("quota_limit", 0), tenant.get("quota_margin", 0))
        break
PY
)"
read -r quota_mode quota_limit quota_margin <<< "${quota_policy}"
numeric "${quota_limit:-}" && numeric "${quota_margin:-}" \
  || acc_die "${CELL_API_CONFIG} names no quota for the tenant ${CELL_TENANT}"

quota_used() { # the tenant's counter as the API servers charge it; "?" where Redis does not say
  local value
  value="$(redis-cli -p "${CELL_REDIS_PORT}" HGET "${quota_key}" used 2>> "${dir}/redis.log")" || { echo '?'; return; }
  value="${value//[$'\r\n ']/}"
  [[ -z "${value}" ]] && value=0
  numeric "${value}" || value='?'
  printf '%s\n' "${value}"
}

quota_now=""
wait_quota() { # <value> <secs>: status 0 once the counter reads it; the last read in ${quota_now}
  local deadline=$(( $(acc_now_ms) + $2 * 1000 ))
  while :; do
    quota_now="$(quota_used)"
    [[ "${quota_now}" == "$1" ]] && return 0
    (( $(acc_now_ms) < deadline )) || return 1
    sleep 1
  done
}

# Every kill, retirement and trim gives its charge back at once, so the counter has room for each
# section. A counter without room holds charges of sandboxes that are gone: the section fails, and
# is left out rather than run into refusals that say nothing more.
room_for() { # <creates> <section>: status 1 (a failure) when the tenant's quota cannot take them
  local used
  [[ "${quota_mode}" == approx ]] || return 0
  used="$(quota_used)"
  numeric "${used}" || return 0
  (( used + $1 <= quota_limit + quota_margin )) && return 0
  acc_fail "$2: the tenant's quota holds ${used} of ${quota_limit}, too few for the section's $1 creates: charges of ended sandboxes did not come back"
  return 1
}

# The nodes' own counts of their stock, which each control process states at the scrape: a hold of
# a sandbox by its probe takes it out of the idle ones for the probe's moment.
scrape_nodes() { # <label>: each node's metrics into ${dir}/<label>-<index>.prom
  local k
  local -a args
  for (( k = 0; k < nodes; k++ )); do
    args=(-sS --fail --max-time 30 -H "Authorization: Bearer $(cat "${control_tokens[k]}")")
    [[ -n "${CELL_CA_FILE:-}" ]] && args+=(--cacert "${CELL_CA_FILE}")
    curl "${args[@]}" -o "${dir}/$1-${k}.prom" "${endpoints[k]}/metrics" 2>> "${dir}/curl.log" \
      || : > "${dir}/$1-${k}.prom"
  done
}

phase_between() { # <label before> <label after> <phase>: "<count> <mean ms>" of the phase over the nodes between two scrapes
  python3 -I - "$3" "${dir}/$1" "${dir}/$2" "${nodes}" <<'PY'
import sys

phase, before, after, nodes = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])


def read(stem):
    total = {"count": 0.0, "sum": 0.0}
    for k in range(nodes):
        for line in open("%s-%d.prom" % (stem, k)):
            for what in total:
                if line.startswith('agentrun_phase_duration_seconds_%s{phase="%s"}' % (what, phase)):
                    total[what] += float(line.split()[-1])
    return total


a, b = read(before), read(after)
count = b["count"] - a["count"]
print("%d %.1f" % (count, 1000 * (b["sum"] - a["sum"]) / count if count else 0))
PY
}

node_counts() { # <label> <series>: its value at that scrape on each node, in their order; "?" where a node has none
  local k value values=()
  for (( k = 0; k < nodes; k++ )); do
    value="$(awk -v name="$2" '$1 == name { print $2 }' "${dir}/$1-${k}.prom")"
    numeric "${value}" || value='?'
    values+=("${value}")
  done
  printf '%s\n' "${values[*]}"
}

total_of() { # <count>...: their sum; "?" where one is not read
  local value total=0
  for value in "$@"; do
    numeric "${value}" || { echo '?'; return; }
    total=$(( total + value ))
  done
  printf '%s\n' "${total}"
}

rise_of() { # <before> <after>: what a total rose by; "?" where either is not read
  if numeric "$1" && numeric "$2"; then printf '%s\n' "$(( $2 - $1 ))"; else echo '?'; fi
}

refills_built() { # the stock the API server built in place of taken stock; "?" where it does not say
  local value
  local -a args=(-sS --fail --max-time 30 -H "Authorization: Bearer $(cat "${CELL_METRICS_TOKEN_FILE}")")
  [[ -n "${CELL_CA_FILE:-}" ]] && args+=(--cacert "${CELL_CA_FILE}")
  [[ -n "${CELL_CLIENT_CERT_FILE:-}" ]] \
    && args+=(--cert "${CELL_CLIENT_CERT_FILE}" --key "${CELL_CLIENT_KEY_FILE}")
  value="$(curl "${args[@]}" "${CELL_API_ENDPOINT}/internal/v1/metrics" 2>> "${dir}/curl.log" \
    | awk '$1 == "agentrun_warm_refills_total{result=\"built\"}" { print $2 }')"
  if numeric "${value}"; then echo "${value}"; else echo '?'; fi
}

stock_at() { # <label>: the idle stock the nodes held at that scrape, and what they were building where they built any
  local idle creating
  # shellcheck disable=SC2046
  idle="$(total_of $(node_counts "$1" agentrun_warm_ready))"
  # shellcheck disable=SC2046
  creating="$(total_of $(node_counts "$1" agentrun_warm_creating))"
  if [[ "${creating}" == 0 ]]; then echo "${idle}"; else echo "${idle} and ${creating} being built"; fi
}

stock_now=""
wait_stock() { # <count> <secs>: status 0 once the nodes hold so much and build none; the last read in ${stock_now}, its scrape "stock"
  local deadline=$(( $(acc_now_ms) + $2 * 1000 ))
  while :; do
    scrape_nodes stock
    stock_now="$(stock_at stock)"
    [[ "${stock_now}" == "$1" ]] && return 0
    (( $(acc_now_ms) < deadline )) || return 1
    sleep 1
  done
}

# A key's stock is spread where no node holds two of it: then a node holds no more idle sandboxes
# than it holds keys.
stock_is_spread() { # <what>: over the scrape "stock"
  local k ready keys
  if (( nodes < 2 )); then
    acc_skip "$1: the cell has one node"
    return
  fi
  read -r -a ready <<< "$(node_counts stock agentrun_warm_ready)"
  read -r -a keys <<< "$(node_counts stock agentrun_warm_keys)"
  for (( k = 0; k < nodes; k++ )); do
    if ! numeric "${ready[k]}" || ! numeric "${keys[k]}" || (( ready[k] > keys[k] )); then
      acc_fail "$1: the nodes hold ${ready[*]} idle under ${keys[*]} keys"
      return
    fi
  done
  acc_pass "$1 (idle ${ready[*]} under ${keys[*]} keys)"
}

warm_rounds() { acc_metric "${admin_metrics}" - 'agentrun_admin_rounds_total{loop="warm"}' 2>> "${dir}/curl.log"; }

after_round() { # [secs]: waits for the warm loop to end a round (60 s at most); status 1 when none did
  local before now deadline=$(( $(acc_now_ms) + ${1:-60} * 1000 ))
  before="$(warm_rounds)" || before=""
  while (( $(acc_now_ms) < deadline )); do
    sleep 0.5
    now="$(warm_rounds)" || continue
    [[ -n "${now}" && "${now}" != "${before}" ]] && return 0
  done
  return 1
}

# A take is decided from the records of the last policy snapshot the API server polled, and is read
# against the quota between two warm rounds with nothing being created: the counter then moves only
# with the take's replacement, which the API server that served the take builds at once.
ready_for_take() { # <profile> <count>: status 1 (recorded) when its stock never filled
  if ! wait_profile "$1" "d['ready'] >= $2 and d['creating'] == 0" 180; then
    acc_fail "the profile $1 did not hold $2 ready and none being created within 180 s: $(profile_reads)"
    return 1
  fi
  sleep $(( poll_secs + 2 ))
  after_round 60 || acc_fail "the warm loop ended no round within 60 s (${admin_metrics} agentrun_admin_rounds_total{loop=\"warm\"})"
  return 0
}

# ---------------------------------------------------------------------------------------------
# Guests, templates and policies.

guest() { # <id> <shell command>: its standard output, carriage returns dropped
  local -a ca=()
  [[ -n "${CELL_CA_FILE:-}" ]] && ca=(--ca-file "${CELL_CA_FILE}")
  "${CELL_AGENTRUN_BIN}" --endpoint "${CELL_API_ENDPOINT}" --token-file "${CELL_TENANT_TOKEN_FILE}" ${ca[@]+"${ca[@]}"} \
    --request-timeout-secs 120 sandbox exec "$1" -- /bin/sh -c "$2" 2>> "${dir}/guest.log" | tr -d '\r'
}

guest_py() { # <id> <python source> [words...]: the source run by the guest's python3, the words its arguments
  local id="$1" encoded
  encoded="$(printf '%s' "$2" | base64 -w0)"
  shift 2
  guest "${id}" "python3 -c 'import base64, sys; exec(base64.b64decode(sys.argv[1]))' ${encoded} $*"
}

PY_LOOKUP="$(cat <<'PY'
import socket, sys
try:
    found = sorted({a[4][0] for a in socket.getaddrinfo(sys.argv[2], 80, socket.AF_INET)})
    print(",".join(found) or "none")
except OSError as error:
    print(type(error).__name__)
PY
)"

PY_CONNECT="$(cat <<'PY'
import socket, sys
host, port, line = sys.argv[2], int(sys.argv[3]), " ".join(sys.argv[4:])
try:
    s = socket.create_connection((host, port), timeout=5)
    if line:
        s.sendall((line + "\n").encode())
    s.close()
    print("connected")
except OSError as error:
    print(type(error).__name__)
PY
)"

PY_MOUNT="$(cat <<'PY'
import sys
rows = [r for r in (line.split() for line in open("/proc/mounts")) if len(r) > 3 and r[1] == sys.argv[2]]
print(" ".join(r[2] for r in rows) + "|" + (rows[-1][3] if rows else ""))
PY
)"

publish() { # the cell's template image, published once; its registration in ${reg}
  local manifest
  # The encoder's report lies beside the objects directory, where the overlay root was encoded.
  manifest="$(acc_overlay_digest "${CELL_TEMPLATE_OBJECTS}")"
  [[ -n "${manifest}" ]] || acc_die "the overlay root of ${CELL_TEMPLATE_OBJECTS} names no manifest digest"
  "${CELL_REMOTE_IMAGE_BIN}" publish --dir "${CELL_TEMPLATE_OBJECTS}" --origin "${CELL_ORIGIN_CONFIG}" \
    --manifest "${manifest}" --backend "${backend}" > "${reg}" 2>> "${dir}/remote-image.log" \
    || acc_die "the template image was not published: $(tail -2 "${dir}/remote-image.log" | tr '\n' ' ')"
}

register() { # <name> [keys to add, as a JSON object]: the published image registered as <tenant>/<name>
  local name="$1" extra="${2:-}" body="${dir}/${1}-registration.json" status
  [[ -n "${extra}" ]] || extra='{}'
  python3 -I - "${reg}" "${extra}" "${body}" <<'PY' || { acc_fail "the registration of ${name} could not be written"; return 1; }
import json, sys
registration = json.load(open(sys.argv[1], encoding="utf-8"))
registration.update(json.loads(sys.argv[2]))
json.dump(registration, open(sys.argv[3], "w", encoding="utf-8"))
PY
  status="$(api PUT "/v1/templates/${tenant}/${name}" "@${body}")"
  # Each name is new to the run's tenant: its first version is created.
  if [[ "${status}" == 201 ]]; then
    acc_pass "the template ${tenant}/${name} is registered"
    return 0
  fi
  acc_fail "the template ${tenant}/${name} answered ${status}: $(head -c 300 "${out}")"
  return 1
}

compile_policy() { # <name> <document>: compiled offline into ${dir}/<name>.compiled.json; status 1 when it does not compile
  printf '%s\n' "$2" > "${dir}/$1.policy.json"
  "${CELL_AGENTRUN_BIN}" --output json policy compile "${dir}/$1.policy.json" \
    > "${dir}/$1.compiled.json" 2> "${dir}/$1.compile.log" \
    && [[ -n "$(jread "${dir}/$1.compiled.json" 'd["digest"]')" ]]
}

network_json() { # <inline document> [DNS servers]: a network input under the guests' adapter profile
  local dns=""
  [[ -n "${2:-}" ]] && dns=",\"dns\":{\"servers\":$2}"
  printf '{"egress_mode":"native","adapter_profile_version":%s,"inspection":"http_tls_sni","policy":{"restrictions":[],"inline":%s}%s}\n' \
    "${adapter_version}" "$1" "${dns}"
}

denied_always() { # <address or network>: status 0 when the nodes' deny-always file covers it
  python3 -I - "${CELL_DENY_ALWAYS}" "$1" <<'PY'
import ipaddress, sys
target = ipaddress.ip_network(sys.argv[2], strict=False)
for line in open(sys.argv[1], encoding="utf-8"):
    line = line.split("#", 1)[0].strip()
    try:
        network = ipaddress.ip_network(line, strict=False)
    except ValueError:
        continue
    if network.version == target.version and target.subnet_of(network):
        sys.exit(0)
sys.exit(1)
PY
}

mount_sessions() { # ready live mount sessions over every node; empty when no node counts them
  local k value total=""
  for (( k = 0; k < nodes; k++ )); do
    value="$(acc_metric "${endpoints[k]}/metrics" "${control_tokens[k]}" 'agentrun_mount_sessions{phase="ready"}' 2>> "${dir}/curl.log")" || continue
    total=$(( ${total:-0} + ${value%.*} ))
  done
  printf '%s\n' "${total}"
}

# ---------------------------------------------------------------------------------------------
# The cleanup: every sandbox and profile the drill made, whatever failed.

cleaned=0
cleanup() {
  (( cleaned )) && return 0
  cleaned=1
  local id
  while read -r id; do
    [[ -n "${id}" ]] && ! grep -qxF "${id}" "${profiles_gone}" && delete_profile "${id}" > /dev/null
  done < <(sort -u "${profiles_set}")
  end_all
}
trap 'rc=$?; cleanup; exit "${rc}"' EXIT
trap 'acc_note "the warm drill was stopped; its sandboxes and profiles are ended"; exit 1' TERM INT HUP

# ---------------------------------------------------------------------------------------------
# The names every section shares.

snap_ref="${tenant}/warm-snap"
boot_ref="${tenant}/warm-boot"
restore_source="{\"kind\":\"restore\",\"from\":{\"kind\":\"startup\"},\"template\":\"${snap_ref}\"}"
snap_profile_source="{\"kind\":\"restore\",\"template\":\"${snap_ref}\"}"
boot_source="{\"kind\":\"boot\",\"template\":\"${boot_ref}\",\"vcpus\":${vcpus},\"mem_mib\":${mem}}"
recorded='{"diagnostics":{"enabled":true,"period_secs":1,"watermark_percent":0},"memory_guard":{"early_kill":false}}'
never='{"delivery":{"warm":"never"}}'

base_quota="$(quota_used)"
numeric "${base_quota}" || acc_die "the tenant's quota counter ${quota_key} does not read on Redis port ${CELL_REDIS_PORT}"
[[ "${quota_mode}" == approx ]] \
  || acc_fail "the tenant's quota is ${quota_mode}, not approx: the quota steps read a counter nothing charges"
(( base_quota > 0 )) \
  && acc_note "the tenant's quota counter holds ${base_quota} before the drill: every quota step is read against it"
scrape_nodes base
base_stock="$(stock_at base)"
numeric "${base_stock}" || { acc_fail "the nodes' /metrics count no warm stock: ${base_stock}"; base_stock=0; }

stock_total=0      # the stock the profiles held once built: what the tenant is charged for
snap_ready=0
boot_ready=0
take_profile=""    # the profile whose stock the takes take, its count and a create of its source
take_count=0
take_source=""
never_served=""
default_digest=""  # the effective policy digest of a take naming no network

# ---------------------------------------------------------------------------------------------
# Retired surfaces.

section_retired() {
  acc_note "retired surfaces"
  local k config log why kind status url
  for (( k = 0; k < nodes; k++ )); do
    config="${configs[k]}"
    log="${dir}/check-${names[k]}"
    # The file must be what the node runs, and pass --check as it stands: without that, a copy
    # failing for an unrelated reason would read as the warm block being refused, and the
    # assertion would pass while proving nothing.
    kind="$(acc_toml_get "${config}" vmm backend firecracker)"
    if ! why="$( (
      if [[ "${kind}" == firecracker ]]; then
        acc_require_agentrun_runtime "${AGENTRUN_FIRECRACKER}" "${AGENTRUN_KERNEL}"
        acc_require_agentrun_config "${config}"
      fi
      acc_require_running_agentrun_config "${config}"
    ) 2>&1 )"; then
      acc_fail "${names[k]}'s file is not the configuration it runs: $(tail -1 <<< "${why}")"
      continue
    fi
    [[ "${kind}" == firecracker ]] || acc_note "${names[k]} runs ${kind}: its VMM pair is not checked here"
    if ! "${CELL_AGENTRUND_BIN}" --config "${config}" --check > "${log}.log" 2>&1; then
      acc_fail "${names[k]}'s file fails --check as it stands: $(tail -2 "${log}.log" | tr '\n' ' ')"
      continue
    fi
    acc_pass "${names[k]}'s file is the one it runs and passes --check as it stands"
    { cat "${config}"; printf '\n[[pool.warm]]\ntemplate = "acceptance"\ncount = 1\n'; } > "${log}-pool-warm.toml"
    if "${CELL_AGENTRUND_BIN}" --config "${log}-pool-warm.toml" --check > "${log}-pool-warm.log" 2>&1; then
      acc_fail "a copy of ${names[k]}'s file with a [[pool.warm]] block passes --check"
    else
      acc_pass "a copy of ${names[k]}'s file with a [[pool.warm]] block fails --check ($(tail -1 "${log}-pool-warm.log" | head -c 160))"
    fi
  done
  for url in "${CELL_API_ENDPOINT}" "${endpoints[@]}"; do
    local -a args=(-sS -o /dev/null -w '%{http_code}' -X PUT --max-time 30 -H 'content-type: application/json' --data-binary '{}')
    [[ -n "${CELL_CA_FILE:-}" ]] && args+=(--cacert "${CELL_CA_FILE}")
    k="$(acc_index_of "${url}" "${endpoints[@]}")" && args+=(-H "Authorization: Bearer $(cat "${control_tokens[k]}")")
    status="$(curl "${args[@]}" "${url}/internal/v1/warm-targets" 2>> "${dir}/curl.log" || true)"
    if [[ "${status}" =~ ^40[45]$ ]]; then
      acc_pass "PUT /internal/v1/warm-targets at ${url} answers ${status}"
    else
      acc_fail "PUT /internal/v1/warm-targets at ${url} answers ${status:-nothing}, not 404 or 405"
    fi
  done
}

# ---------------------------------------------------------------------------------------------
# Registration.

section_registration() {
  acc_note "registration"
  local status attempts before after
  publish
  status="$(set_profile warm-bare '{"source":{"kind":"boot","template":"warm-boot"},"count":1}')"
  if [[ "${status}" == 400 ]]; then
    acc_pass "a profile naming a bare template name is refused (400 $(field 'd.get("code")'))"
  elif [[ "${status}" == 200 ]]; then
    delete_profile warm-bare > /dev/null
    # AgentRun's reading: a cell serves stock of a bare name its nodes configure, keyed as a
    # standalone node keys its own (local:…), so the profile is taken, not refused.
    acc_note "a profile naming a bare template name is taken: a cell keeps stock of a bare name its nodes configure"
  else
    acc_fail "a profile naming a bare template name answered ${status}: $(head -c 300 "${out}")"
  fi
  # One image under two names costs no bytes.
  register warm-snap || acc_die "the drill cannot go on without its templates"
  register warm-boot || acc_die "the drill cannot go on without its templates"

  before="$(list_ids)"
  create "{\"source\":${restore_source}}"
  acc_expect "a restore of warm-snap before its startup build is refused" "409 snapshot_not_ready" "${status} $(field 'd.get("code")')"
  attempts="$(field 'len(d.get("sandbox_ids") or [])')"
  end_sandbox "${sid}"
  after="$(list_ids)"
  acc_expect "nothing booted for it (attempts, sandboxes new to the list)" "0 0" \
    "${attempts:-0} $(comm -13 <(printf '%s\n' "${before}") <(printf '%s\n' "${after}") | sed '/^$/d' | wc -l)"

  status="$(set_profile warm-snap "{\"source\":${snap_profile_source},\"count\":2}")"
  acc_expect "a snapshot profile set before its snapshot answers 200" 200 "${status}"
  if wait_profile warm-snap '(d.get("last_failure") or {}).get("reason") == "snapshot_not_ready"' 90; then
    acc_pass "it reports last_failure.reason = snapshot_not_ready ($(field 'd["last_failure"]["message"]'))"
  else
    acc_fail "it does not report snapshot_not_ready within 90 s: $(profile_reads)"
  fi
  acc_expect "it builds nothing (ready, creating)" "0 0" "$(field 'd.get("ready")') $(field 'd.get("creating")')"
  status="$(set_profile warm-snap-again "{\"source\":${snap_profile_source},\"count\":1}")"
  if [[ "${status}" =~ ^4[0-9][0-9]$ ]]; then
    acc_pass "a second profile with the same source is refused (${status} $(field 'd.get("code")'))"
  else
    acc_fail "a second profile with the same source answered ${status}"
    [[ "${status}" == 200 ]] && delete_profile warm-snap-again > /dev/null
  fi
}

# ---------------------------------------------------------------------------------------------
# Stock.

section_stock() {
  acc_note "stock"
  local status op state startup_ms reason before after
  room_for 3 "the stock" || return
  status="$(api POST "/v1/templates/${tenant}/warm-snap/startup" "{\"vcpus\":${vcpus},\"mem_mib\":${mem}}")"
  acc_expect "the startup build of warm-snap is accepted" 202 "${status}"
  op="$(field 'd.get("operation_id")')"
  state=unknown
  [[ -n "${op}" ]] && state="$(wait_operation "${op}" 900)"
  acc_expect "its operation ends succeeded" succeeded "${state}"
  [[ "${state}" == succeeded ]] || acc_note "the startup build's operation: $(field 'd.get("error")')"
  startup_ms="$(acc_now_ms)"

  before="$(list_ids)"
  status="$(set_profile warm-boot "{\"source\":${boot_source},\"count\":1}")"
  acc_expect "a boot profile at ${vcpus} vCPUs and ${mem} MiB is set" 200 "${status}"

  # The controller resolves a failed profile again each round: a snapshot_not_ready recorded well
  # after the checkpoint was ready is the resolution's own answer, not a stale one. It ends the
  # wait early, and it is a failure: a ready startup checkpoint is kept warm.
  wait_profile warm-snap "d['ready'] >= 2 or ((d.get('last_failure') or {}).get('reason') == 'snapshot_not_ready' and (d.get('last_failure') or {}).get('at', 0) >= $(( startup_ms + 20000 )))" 180
  snap_ready="$(field 'd.get("ready")')"
  numeric "${snap_ready}" || snap_ready=0
  if (( snap_ready >= 2 )); then
    acc_pass "the snapshot profile reaches 2"
  else
    acc_fail "the snapshot profile holds ${snap_ready} of 2: $(profile_reads)"
  fi
  if wait_profile warm-boot "d['ready'] >= 1" 180; then
    acc_pass "the boot profile reaches 1"
  else
    acc_fail "the boot profile holds none within 180 s: $(profile_reads)"
  fi
  boot_ready="$(field 'd.get("ready")')"
  numeric "${boot_ready}" || boot_ready=0
  stock_total=$(( snap_ready + boot_ready ))
  wait_stock $(( base_stock + stock_total )) 30
  acc_expect "the nodes hold the stock" "$(( base_stock + stock_total ))" "${stock_now}"
  (( snap_ready >= 2 )) \
    && stock_is_spread "the snapshot profile's stock is spread over the nodes that hold the least of it"
  (( boot_ready == 1 )) \
    && acc_expect "the template profile's stock sits on one node: one sandbox beyond the snapshot profile's" \
      1 "$(rise_of "$(( base_stock + snap_ready ))" "${stock_now}")"
  wait_quota $(( base_quota + stock_total )) 30
  acc_expect "the tenant is charged for its stock: quota used is ${base_quota} and the ${stock_total} held" \
    "$(( base_quota + stock_total ))" "${quota_now}"
  after="$(list_ids)"
  acc_expect "the idle sandboxes are in no list" 0 \
    "$(comm -13 <(printf '%s\n' "${before}") <(printf '%s\n' "${after}") | sed '/^$/d' | wc -l)"

  if (( snap_ready >= 2 )); then
    take_profile=warm-snap take_count=2 take_source="${restore_source}" never_served=snapshot
  elif (( boot_ready >= 1 )); then
    # The take's own steps hold for any stock: they run on the boot profile's where the snapshot
    # profile holds none.
    take_profile=warm-boot take_count=1 take_source="${boot_source}" never_served=template
    acc_note "the takes take the boot profile's stock: the snapshot profile holds none"
  fi
}

# ---------------------------------------------------------------------------------------------
# A take.

section_take() {
  acc_note "a take"
  local taken q0 q1 q2 samples expected listed deadline k taker built refills
  local -a takes0 takes1 ready0 ready1 built0 built1 takers
  [[ -n "${take_profile}" ]] || { acc_fail "a take: no profile holds stock to take"; return; }
  room_for 2 "a take" || return
  ready_for_take "${take_profile}" "${take_count}" || return
  scrape_nodes take-before
  refills="$(refills_built)"
  q0="$(quota_used)"
  create "$(merge "{\"source\":${take_source}}" "${recorded}")"
  scrape_nodes take-after
  taken="${sid}"
  acc_expect "a take is served from warm stock" warm "${served:-${status} $(field 'd.get("code")')}"
  [[ -n "${taken}" ]] || return
  acc_note "LATENCY warm take: ${took_ms} ms"
  read -r -a takes0 <<< "$(node_counts take-before agentrun_warm_takes_total)"
  read -r -a takes1 <<< "$(node_counts take-after agentrun_warm_takes_total)"
  read -r -a ready0 <<< "$(node_counts take-before agentrun_warm_ready)"
  read -r -a ready1 <<< "$(node_counts take-after agentrun_warm_ready)"
  read -r -a built0 <<< "$(node_counts take-before agentrun_warm_stock_built_total)"
  read -r -a built1 <<< "$(node_counts take-after agentrun_warm_stock_built_total)"
  acc_expect "the nodes counted the take" 1 \
    "$(rise_of "$(total_of "${takes0[@]}")" "$(total_of "${takes1[@]}")")"
  takers=()
  for (( k = 0; k < nodes; k++ )); do
    [[ "$(rise_of "${takes0[k]}" "${takes1[k]}")" == 0 ]] || takers+=("$k")
  done
  if (( ${#takers[@]} == 1 )) && numeric "${ready0[takers[0]]}" && (( ready0[takers[0]] > 0 )); then
    taker="${takers[0]}"
    acc_pass "the take is served by one node, which held idle stock (${names[taker]}, ${ready0[taker]})"
    # The replacement may stand on the same node by the second scrape: it is counted as built.
    acc_expect "and the idle stock of that node falls by the sandbox it handed over" \
      "$(rise_of 1 "$(total_of "${ready0[taker]}" "$(rise_of "${built0[taker]}" "${built1[taker]}")")")" "${ready1[taker]}"
  else
    acc_fail "the take is served by one node, which held idle stock: takes ${takes0[*]} -> ${takes1[*]}, idle before ${ready0[*]}"
  fi
  default_digest="$(jread "${dir}/created.json" 'd["effective_network"]["policy_digest"]')"
  q1="$(quota_used)"
  if numeric "${q0}" && numeric "${q1}" && (( q1 == q0 || q1 == q0 + 1 )); then
    acc_pass "the take itself is free: quota at its old value or one more, the replacement's charge (${q0} -> ${q1})"
  else
    acc_fail "the take moved the quota from ${q0} to ${q1}"
  fi
  api GET '/v1/sandboxes?limit=1000' > /dev/null
  listed="$(field "next((s['state'] for s in d['sandboxes'] if s['sandbox_id'] == '${taken}'), 'absent')")"
  acc_expect "the taken sandbox is a running sandbox the tenant lists" running "${listed}"
  # A sample is two drains away: the node's first ask starts the guest's recording and a later
  # one brings what it recorded. The first is waited for, where a sleep would race the drains.
  deadline=$(( $(acc_now_ms) + 30000 ))
  while :; do
    api GET "/v1/sandboxes/${taken}/diagnostics" > /dev/null
    samples="$(field 'len(d["samples"])')"
    numeric "${samples}" && (( samples > 0 )) && break
    (( $(acc_now_ms) < deadline )) || break
    sleep 1
  done
  if numeric "${samples}" && (( samples > 0 )); then
    acc_pass "its recording reaches the guest (${samples} samples)"
  else
    acc_fail "its recording reaches the guest: no samples ($(head -c 200 "${out}"))"
  fi
  acc_expect "its memory-guard setting reaches the guest (early_kill)" false \
    "$(field 'd["samples"][-1]["sample"]["guard"]["early_kill"]')"

  if wait_profile "${take_profile}" "d['ready'] >= ${take_count}" 180; then
    acc_pass "the refill restores ${take_count}"
  else
    acc_fail "the refill did not restore ${take_count} within 180 s: $(profile_reads)"
  fi
  # Counted once it stands: the warm controller builds what a take's own replacement did not.
  acc_expect "the API server built one replacement for the take" 1 "$(rise_of "${refills}" "$(refills_built)")"
  # The profile reads what the nodes last reported, which may still count the sandbox taken.
  wait_stock $(( base_stock + stock_total )) 120
  # shellcheck disable=SC2046
  built="$(rise_of "$(total_of $(node_counts take-before agentrun_warm_stock_built_total))" \
    "$(total_of $(node_counts stock agentrun_warm_stock_built_total))")"
  acc_expect "a replacement was built by the nodes" 1 "${built}"
  (( take_count >= 2 )) \
    && stock_is_spread "the replacement is built on a node that holds less of the key, so the stock is spread as before"
  # Stock plus the one taken, not one above, is what says the take itself was free.
  expected=$(( base_quota + stock_total + 1 ))
  wait_quota "${expected}" 30
  acc_expect "quota settles at the stock and the one taken" "${expected}" "${quota_now}"

  q2="$(quota_used)"
  scrape_nodes never-before
  create "$(merge "{\"source\":${take_source}}" "${never}")"
  scrape_nodes never-after
  acc_expect "delivery.warm = never is served ${never_served}" "${never_served}" "${served:-${status} $(field 'd.get("code")')}"
  acc_expect "and takes nothing (each node's takes)" "$(node_counts never-before agentrun_warm_takes_total)" \
    "$(node_counts never-after agentrun_warm_takes_total)"
  acc_expect "and leaves the stock where it was (each node's idle stock)" \
    "$(node_counts never-before agentrun_warm_ready)" "$(node_counts never-after agentrun_warm_ready)"
  if [[ -n "${sid}" ]]; then
    acc_note "LATENCY create refusing warm delivery (${never_served}): ${took_ms} ms"
    if numeric "${q2}"; then
      wait_quota $(( q2 + 1 )) 10
      acc_expect "it acquires quota like any create" "$(( q2 + 1 ))" "${quota_now}"
    fi
  fi
  end_sandbox "${sid}"
  end_sandbox "${taken}"
}

# ---------------------------------------------------------------------------------------------
# Template stock: built for one shape.

section_template_stock() {
  acc_note "template stock"
  local other=$(( mem + 256 ))
  (( boot_ready >= 1 )) || { acc_fail "template stock: the boot profile holds none"; return; }
  room_for 2 "template stock" || return
  ready_for_take warm-boot 1 || return
  create "{\"source\":${boot_source}}"
  acc_expect "a boot at the profile's shape is served warm" warm "${served:-${status} $(field 'd.get("code")')}"
  end_sandbox "${sid}"
  create "{\"source\":{\"kind\":\"boot\",\"template\":\"${boot_ref}\",\"vcpus\":${vcpus},\"mem_mib\":${other}}}"
  acc_expect "a boot at ${other} MiB is booted: stock is built for one shape" template "${served:-${status} $(field 'd.get("code")')}"
  end_sandbox "${sid}"
}

# ---------------------------------------------------------------------------------------------
# An egress policy other than the default: stock is built for the guest-visible network and not
# for the policy, which a take binds.

section_egress_policy() {
  acc_note "an egress policy other than the default"
  local document digest hex network taken effective found="" deadline file
  [[ -n "${take_profile}" ]] || { acc_fail "an egress policy: no profile holds stock to take"; return; }
  if denied_always 192.0.2.0/24; then
    acc_fail "the nodes' deny-always set already denies 192.0.2.0/24: the policy would be the default's"
    return
  fi
  if ! compile_policy egress '{"allow":{"mode":"unrestricted"},"deny":[{"transport":"tcp","cidrs":["192.0.2.0/24"]}]}'; then
    acc_fail "the egress policy does not compile offline: $(tail -2 "${dir}/egress.compile.log" | tr '\n' ' ')"
    return
  fi
  digest="$(jread "${dir}/egress.compiled.json" 'd["digest"]')"
  document="$(jread "${dir}/egress.compiled.json" 'd["document"]')"
  hex="${digest#sha256:}"
  acc_pass "the egress policy compiles offline (${digest})"
  network="$(network_json "${document}")"
  room_for 2 "an egress policy other than the default" || return
  ready_for_take "${take_profile}" "${take_count}" || return
  create "$(merge "{\"source\":${take_source}}" "{\"network\":${network}}")"
  taken="${sid}"
  acc_expect "under the policy a take is served warm" warm "${served:-${status} $(field 'd.get("code")')}"
  if [[ -n "${taken}" ]]; then
    effective="$(jread "${dir}/created.json" 'd["effective_network"]["policy_digest"]')"
    if [[ -n "${effective}" && -n "${default_digest}" && "${effective}" != "${default_digest}" ]]; then
      acc_pass "the take binds the policy (effective ${effective}, not the stock's ${default_digest})"
    elif [[ -z "${default_digest}" ]]; then
      acc_note "no take naming no network ran: the effective digest ${effective:-none} is not compared"
    else
      acc_fail "the take's effective policy is ${effective:-none}, the default's ${default_digest}"
    fi
    deadline=$(( $(acc_now_ms) + 30000 ))
    while [[ -z "${found}" ]] && (( $(acc_now_ms) < deadline )); do
      for file in "${CELL_POLICY_DIR}"/bindings/*.json; do
        [[ -f "${file}" ]] && grep -q "${hex}" "${file}" && { found="${file}"; break; }
      done
      [[ -n "${found}" ]] || sleep 1
    done
    if [[ -n "${found}" ]]; then
      acc_pass "a binding the nodes keep names the compiled document ($(basename "${found}"))"
    else
      acc_fail "no binding under ${CELL_POLICY_DIR}/bindings names the compiled document ${digest} within 30 s"
    fi
  fi
  create "$(merge "{\"source\":${take_source}}" "{\"network\":${network}}" "${never}")"
  acc_expect "under the policy, delivery.warm = never is served ${never_served}" "${never_served}" \
    "${served:-${status} $(field 'd.get("code")')}"
  end_sandbox "${sid}"
  end_sandbox "${taken}"
}

# ---------------------------------------------------------------------------------------------
# A take with a toolkit mount.

section_toolkit() {
  acc_note "a take with a toolkit mount"
  local format=tar status kit state deadline id written names_listed seen
  if [[ -z "${CELL_TOOLKIT_SOURCE:-}" ]]; then
    acc_skip "a take with a toolkit mount: the cell names no toolkit source (CELL_TOOLKIT_SOURCE)"
    return
  fi
  [[ -n "${take_profile}" ]] || { acc_fail "a toolkit take: no profile holds stock to take"; return; }
  case "${CELL_TOOLKIT_SOURCE%%\?*}" in
    *.tar.gz | *.tgz) format=tar.gz ;;
    *.zip) format=zip ;;
    *.tar) format=tar ;;
    */) format=directory ;;
    *) format=file ;;
  esac
  status="$(api POST /v1/toolkits "{\"source\":{\"url\":\"${CELL_TOOLKIT_SOURCE}\"},\"format\":\"${format}\"}")"
  kit="$(field 'd["toolkit"]["toolkit_id"]')"
  # A publication answers 202 with the toolkit building and its operation.
  if [[ "${status}" != 202 || -z "${kit}" ]]; then
    acc_fail "the toolkit was not accepted: ${status} $(head -c 300 "${out}")"
    return
  fi
  deadline=$(( $(acc_now_ms) + 300000 ))
  state=""
  while (( $(acc_now_ms) < deadline )); do
    [[ "$(api GET "/v1/toolkits/${kit}")" == 200 ]] && state="$(field 'd["state"]')"
    [[ "${state}" == building || -z "${state}" ]] || break
    sleep 2
  done
  acc_expect "the toolkit ${kit} is built" ready "${state}"
  [[ "${state}" == ready ]] || return
  room_for 1 "a take with a toolkit mount" || return
  ready_for_take "${take_profile}" "${take_count}" || return
  create "$(merge "{\"source\":${take_source}}" \
    "{\"toolkits\":[{\"toolkit\":\"${kit}\",\"path\":\"/opt/warm-kit\",\"mode\":\"rw\"}],\"exports\":\"/mnt/exports\"}")"
  id="${sid}"
  acc_expect "a take with a toolkit mount is served warm" warm "${served:-${status} $(field 'd.get("code")')}"
  [[ -n "${id}" ]] || return
  written="$(guest "${id}" 'echo written-by-take > /opt/warm-kit/take.txt && cat /opt/warm-kit/take.txt')"
  acc_expect "the guest writes over the rw toolkit mount" written-by-take "${written}"
  status="$(api POST "/v1/sandboxes/${id}/exports" "{\"toolkit\":\"${kit}\",\"as\":\"kit\"}")"
  names_listed="$(field '",".join(e["name"] for e in d["exports"])')"
  acc_expect "the take takes an export of the toolkit" "200 kit" "${status} ${names_listed}"
  seen="$(guest "${id}" 'ls /mnt/exports/kit 2>&1 | head -5 | tr "\n" " "')"
  if [[ -n "${seen// /}" && "${seen}" != *"No such file"* ]]; then
    acc_pass "the guest reads the export under its export path (${seen% })"
  else
    acc_fail "the guest does not read the export: ${seen:-nothing}"
  fi
  end_sandbox "${id}"
}

# ---------------------------------------------------------------------------------------------
# Retirement: a deleted profile gives its charge back.

section_retirement() {
  acc_note "retirement"
  local id other held short left q0 status expected
  end_all
  # A profile reads what its nodes last reported: for a beat after the last section's take it
  # still counts the sandbox taken, and would pass for whole.
  sleep $(( poll_secs + 2 ))
  for id in warm-snap warm-boot; do
    [[ "$(api GET "/v1/warm-profiles/${id}")" == 200 ]] || continue
    left="${base_stock}"
    # A take's replacement is charged as it is built, at once by the API server that served the
    # take or rounds later by the warm loop: the other profile is whole and builds nothing before
    # the counter is read, so the counter moves with this delete and not with that one's refill.
    for other in warm-snap warm-boot; do
      [[ "${other}" != "${id}" && "$(api GET "/v1/warm-profiles/${other}")" == 200 ]] || continue
      wait_profile "${other}" "d['ready'] >= d['count'] and d['creating'] == 0" 90 \
        || acc_note "the profile ${other} is not whole before ${id} is deleted: $(profile_reads)"
      left="$(total_of "${left}" "$(field 'd.get("ready", 0) + d.get("creating", 0)')")"
    done
    [[ "$(api GET "/v1/warm-profiles/${id}")" == 200 ]] || continue
    held="$(field 'd.get("ready", 0) + d.get("creating", 0)')"
    numeric "${held}" || held=0
    short="$(field 'max(d.get("count", 0) - d.get("ready", 0) - d.get("creating", 0), 0)')"
    numeric "${short}" || short=0
    q0="$(quota_used)"
    status="$(delete_profile "${id}")"
    acc_expect "the profile ${id} is deleted" 200 "${status}"
    wait_stock "${left}" 90
    acc_expect "and the last of its stock goes with it: what the nodes hold is the other profiles'" "${left}" "${stock_now}"
    numeric "${q0}" || continue
    expected=$(( q0 - held ))
    if wait_quota "${expected}" 60; then
      acc_pass "deleting ${id} releases its charge of ${held} (quota ${q0} -> ${expected})"
    elif numeric "${quota_now}" && (( short > 0 && quota_now > q0 && quota_now <= q0 + short )); then
      # The profile was short of its count: a replacement the warm loop had decided on before
      # the delete was charged as the profile went, and is retired as stock no profile names.
      acc_note "deleting ${id} (${held} held, ${short} short of its count) met its own refill: quota ${q0} -> ${quota_now}"
    else
      acc_fail "deleting ${id} (${held} held) moved the quota from ${q0} to ${quota_now}, not ${expected}"
    fi
  done
  api GET /v1/warm-profiles > /dev/null
  acc_expect "the profile list ends empty" 0 "$(field 'len(d["profiles"])')"
}

# ---------------------------------------------------------------------------------------------
# A profile that names a network.

# The template's application: at its start it holds a connection to witness port A, sending
# "open <token>" and then "tick <token>" every second, and tries port B once with "probe <token>".
# It notes in /tmp/warm-app/log when the held connection is cut or ended.
WARM_APP="$(cat <<'PY'
import os, select, socket, time, uuid

witness = os.environ["WARM_WITNESS"]
port_a, port_b = int(os.environ["WARM_PORT_A"]), int(os.environ["WARM_PORT_B"])
home = "/tmp/warm-app"
os.makedirs(home, exist_ok=True)
log = open(os.path.join(home, "log"), "a", buffering=1)


def note(*words):
    log.write("%.3f %s\n" % (time.time(), " ".join(words)))


token = uuid.uuid4().hex
with open(os.path.join(home, "token.part"), "w") as part:
    part.write(token)
os.rename(os.path.join(home, "token.part"), os.path.join(home, "token"))
try:
    probe = socket.create_connection((witness, port_b), timeout=5)
    probe.sendall(("probe %s\n" % token).encode())
    probe.close()
    note("b", "sent")
except OSError as error:
    note("b", type(error).__name__)
try:
    held = socket.create_connection((witness, port_a), timeout=5)
    held.sendall(("open %s\n" % token).encode())
    note("a", "open")
    while True:
        readable, _, _ = select.select([held], [], [], 1)
        if readable and not held.recv(4096):
            note("a", "eof")
            break
        held.sendall(("tick %s\n" % token).encode())
except OSError as error:
    note("a", "cut", type(error).__name__)
while True:
    time.sleep(3600)
PY
)"

witness_tool() { # <command> <arguments...>: reads the DNS witness's logs (see the script below)
  python3 -I - "${lines_log}" "${CELL_DNS_WITNESS_LOG}" "$@" <<'PY'
import json, sys

lines_log, query_log, command, args = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4:]


def entries(path):
    try:
        handle = open(path, encoding="utf-8", errors="replace")
    except OSError:
        return
    for raw in handle:
        try:
            yield json.loads(raw)
        except ValueError:
            continue


def lines(port, kind, since):
    for entry in entries(lines_log):
        words = str(entry.get("line", "")).split()
        if entry.get("port") == port and float(entry.get("at", 0)) >= since and len(words) >= 2 and words[0] == kind:
            yield words[1], float(entry["at"])


if command == "tokens":  # <port> <kind> <since>: each token once, in order
    seen = []
    for token, _ in lines(int(args[0]), args[1], float(args[2])):
        if token not in seen:
            seen.append(token)
    print("\n".join(seen))
elif command == "any":  # <port> <since>: how many lines of any kind
    print(sum(1 for e in entries(lines_log) if e.get("port") == int(args[0]) and float(e.get("at", 0)) >= float(args[1])))
elif command == "count":  # <port> <kind> <token> <since>
    print(sum(1 for token, _ in lines(int(args[0]), args[1], float(args[3])) if token == args[2]))
elif command == "last":  # <port> <kind> <token>: when its last line came, 0 for never
    print(max([at for token, at in lines(int(args[0]), args[1], 0.0) if token == args[2]] or [0]))
elif command == "ended":  # <port> <token> <since>: ends logged since then of the connection that opened the token; - without a peer
    peers = {e.get("peer") for e in entries(lines_log) if e.get("port") == int(args[0]) and str(e.get("line", "")).split()[:2] == ["open", args[1]]}
    peers.discard(None)
    peers.discard("")
    if not peers:
        print("-")
    else:
        print(sum(1 for e in entries(lines_log) if e.get("port") == int(args[0]) and e.get("peer") in peers and "end" in e and float(e.get("at", 0)) >= float(args[2])))
elif command == "queries":  # <name> <since>
    print(sum(1 for e in entries(query_log) if str(e.get("name", "")).rstrip(".") == args[0] and float(e.get("at", 0)) >= float(args[1])))
PY
}

silent_since() { # <token> <epoch>: 0 when it ticked on A and not later than 2 s after then; 1 when it did; 2 when it never ticked
  local last
  last="$(witness_tool last "${port_a}" tick "$1")"
  python3 -I -c '
import sys
last, since = float(sys.argv[1]), float(sys.argv[2])
sys.exit(2 if last == 0 else 0 if last <= since + 2 else 1)
' "${last:-0}" "$2"
}

wait_new_token() { # <since> <secs> <known...>: the first token opened on A since then that is none of the known
  local since="$1" secs="$2" deadline token known
  shift 2
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while (( $(acc_now_ms) < deadline )); do
    while read -r token; do
      [[ -n "${token}" ]] || continue
      for known in "$@"; do [[ "${token}" == "${known}" ]] && continue 2; done
      printf '%s\n' "${token}"
      return 0
    done < <(witness_tool tokens "${port_a}" open "${since}")
    sleep 1
  done
  return 1
}

section_network_profile() {
  acc_note "a profile that names a network"
  local witness prefix doc_a doc_b net_a net_b source since stock_token token second third fourth
  local take_one take_two t1 t2 t3 c0 c1 answer before applog outcome deadline silent q0 held0
  if [[ -z "${CELL_DNS_WITNESS_V4:-}" || -z "${CELL_DNS_WITNESS_V6:-}" || -z "${CELL_DNS_WITNESS_PORT:-}" \
        || -z "${CELL_DNS_WITNESS_ANSWER:-}" || -z "${CELL_DNS_WITNESS_LOG:-}" \
        || -z "${CELL_DNS_WITNESS_ALLOWED_PORT:-}" || -z "${CELL_DNS_WITNESS_DENIED_PORT:-}" ]]; then
    acc_skip "a profile that names a network: the cell runs no DNS witness (CELL_DNS_WITNESS_*)"
    return
  fi
  lines_log="${CELL_DNS_WITNESS_LINES:-$(dirname "${CELL_DNS_WITNESS_LOG}")/dns-witness-lines.jsonl}"
  [[ -f "${lines_log}" ]] || { acc_fail "the DNS witness's line log ${lines_log} is missing"; return; }
  port_a="${CELL_DNS_WITNESS_ALLOWED_PORT}"
  port_b="${CELL_DNS_WITNESS_DENIED_PORT}"
  witness="${CELL_DNS_WITNESS_V6}" prefix=128
  [[ "${guest_profile}" == ipv4-only ]] && witness="${CELL_DNS_WITNESS_V4}" prefix=32
  if denied_always "${witness}/${prefix}"; then
    acc_fail "the nodes' deny-always set covers the witness ${witness}: no guest could reach it"
    return
  fi
  doc_a="{\"allow\":{\"mode\":\"rules\",\"rules\":[{\"transport\":\"tcp\",\"cidrs\":[\"${witness}/${prefix}\"],\"ports\":[{\"first\":${port_a},\"last\":${port_a}}]},{\"transport\":\"any\",\"domains\":[\"dns-warm.test\"]}]},\"deny\":[]}"
  doc_b="{\"allow\":{\"mode\":\"rules\",\"rules\":[{\"transport\":\"tcp\",\"cidrs\":[\"${witness}/${prefix}\"],\"ports\":[{\"first\":${port_b},\"last\":${port_b}}]}]},\"deny\":[]}"
  if ! compile_policy net-a "${doc_a}" || ! compile_policy net-b "${doc_b}"; then
    acc_fail "the profile's policies do not compile offline: $(cat "${dir}/net-a.compile.log" "${dir}/net-b.compile.log" | tail -2 | tr '\n' ' ')"
    return
  fi
  net_a="$(network_json "$(jread "${dir}/net-a.compiled.json" 'd["document"]')" "[{\"address\":\"${witness}\",\"port\":${CELL_DNS_WITNESS_PORT}}]")"
  net_b="$(network_json "$(jread "${dir}/net-b.compiled.json" 'd["document"]')")"
  register warm-net "$(python3 -I - "${witness}" "${port_a}" "${port_b}" "${WARM_APP}" <<'PY'
import json, sys
witness, port_a, port_b, app = sys.argv[1:5]
print(json.dumps({"start": {
    "argv": ["/bin/sh", "-c", 'exec python3 -c "$WARM_APP"'],
    "env": {"WARM_APP": app, "WARM_WITNESS": witness, "WARM_PORT_A": port_a, "WARM_PORT_B": port_b},
    "readiness": {"probe": {"kind": "exec", "argv": ["/bin/sh", "-c", "test -s /tmp/warm-app/token"]},
                  "period_ms": 100, "timeout_secs": 60},
}}))
PY
)" || return
  room_for 4 "a profile that names a network" || return
  q0="$(quota_used)"
  scrape_nodes net-before
  held0="$(stock_at net-before)"
  source="{\"kind\":\"boot\",\"template\":\"${tenant}/warm-net\",\"vcpus\":${vcpus},\"mem_mib\":${mem}}"

  since="$(now_s)"
  acc_expect "a profile naming a network is set" 200 \
    "$(set_profile warm-net "{\"source\":${source},\"count\":1,\"network\":${net_a}}")"
  if ! wait_profile warm-net "d['ready'] >= 1" 240; then
    acc_fail "the profile naming a network holds no stock within 240 s: $(profile_reads)"
    delete_profile warm-net > /dev/null
    return
  fi
  stock_token="$(wait_new_token "${since}" 30)"
  acc_expect "while warm exactly one token opens on A" 1 "$(witness_tool tokens "${port_a}" open "${since}" | sed '/^$/d' | wc -l)"
  acc_expect "and none reaches B" 0 "$(witness_tool any "${port_b}" "${since}")"

  # A take naming no network keeps the stock's admission.
  ready_for_take warm-net 1 || { delete_profile warm-net > /dev/null; return; }
  t1="$(now_s)"
  create "{\"source\":${source}}"
  take_one="${sid}"
  acc_expect "a take naming no network is served warm" warm "${served:-${status} $(field 'd.get("code")')}"
  if [[ -n "${take_one}" ]]; then
    token="$(guest "${take_one}" 'cat /tmp/warm-app/token')"
    acc_expect "it is the stock's sandbox: the same token" "${stock_token:-none}" "${token:-unread}"
    answer="$(guest_py "${take_one}" "${PY_LOOKUP}" dns-warm.test)"
    acc_expect "it resolves through the witness" "${CELL_DNS_WITNESS_ANSWER}" "${answer}"
    if (( $(witness_tool queries dns-warm.test "${t1}") > 0 )); then
      acc_pass "the witness answered its lookup"
    else
      acc_fail "the witness logged no lookup of dns-warm.test after the take"
    fi
    c0="$(witness_tool count "${port_a}" tick "${token}" "${t1}")"
    sleep 4
    c1="$(witness_tool count "${port_a}" tick "${token}" "${t1}")"
    applog="$(guest "${take_one}" 'cat /tmp/warm-app/log')"
    if (( c1 > c0 )); then
      acc_pass "its held connection's ticks keep coming (${c0} -> ${c1})"
    else
      acc_fail "its held connection's ticks stopped (${c0} -> ${c1}): ${applog//$'\n'/; }"
    fi
    if [[ "${applog}" == *" a open"* && "${applog}" != *" a cut"* && "${applog}" != *" a eof"* ]]; then
      acc_pass "the application's connection was never cut"
    else
      acc_fail "the application's connection: ${applog//$'\n'/; }"
    fi
  fi

  # A take under a network allowing only B: the same stock, its held connection silenced.
  # The refill begins with the take, so its token may be older than the checks above.
  wait_profile warm-net "d['ready'] >= 1" 180 || acc_fail "the refill after the take did not come within 180 s: $(profile_reads)"
  second="$(wait_new_token "${t1}" 60 "${stock_token}")"
  ready_for_take warm-net 1 || { delete_profile warm-net > /dev/null; return; }
  t2="$(now_s)"
  create "$(merge "{\"source\":${source}}" "{\"network\":${net_b}}")"
  take_two="${sid}"
  acc_expect "a take under a network allowing only B is served warm" warm "${served:-${status} $(field 'd.get("code")')}"
  if [[ -n "${take_two}" ]]; then
    token="$(guest "${take_two}" 'cat /tmp/warm-app/token')"
    acc_expect "it is the same stock: the token the refill opened" "${second:-none}" "${token:-unread}"
    sleep 6
    silent_since "${token}" "${t2}"
    case $? in
      0) acc_pass "the held connection goes silent" ;;
      1) acc_fail "the held connection still ticks after the take (last at $(witness_tool last "${port_a}" tick "${token}"), take at ${t2})" ;;
      *) acc_fail "the stock's held connection never ticked, so its silence proves nothing" ;;
    esac
    # The node shuts the admission's gates before the network process closes the upstream socket,
    # so no FIN leaves the host.
    case "$(witness_tool ended "${port_a}" "${token}" "${t2}")" in
      0) acc_pass "the held connection is silent, not closed: the witness saw no end of it" ;;
      -) acc_note "the held connection's end is not judged: the witness names no peer of its lines" ;;
      *) acc_fail "the held connection was closed: the witness saw its end after the take" ;;
    esac
    applog="$(guest "${take_two}" 'cat /tmp/warm-app/log')"
    if [[ "${applog}" == *" a cut"* || "${applog}" == *" a eof"* ]]; then
      acc_pass "the application saw its connection cut ($(grep -E ' a (cut|eof)' <<< "${applog}" | tail -1))"
    else
      acc_fail "the application did not see its connection cut: ${applog//$'\n'/; }"
    fi
    outcome="$(guest_py "${take_two}" "${PY_CONNECT}" "${witness}" "${port_a}" new "${token}")"
    sleep 2
    if (( $(witness_tool count "${port_a}" new "${token}" "${t2}") == 0 )); then
      acc_pass "a new connection to A is refused (the guest: ${outcome:-nothing}; the witness: nothing)"
    else
      acc_fail "a new connection to A reached the witness (the guest: ${outcome})"
    fi
    outcome="$(guest_py "${take_two}" "${PY_CONNECT}" "${witness}" "${port_b}" new "${token}")"
    sleep 2
    if (( $(witness_tool count "${port_b}" new "${token}" "${t2}") > 0 )); then
      acc_pass "a new connection to B is let through (${outcome})"
    else
      acc_fail "a new connection to B did not reach the witness (the guest: ${outcome:-nothing})"
    fi
    before="$(witness_tool queries dns-warm.test "${t2}")"
    answer="$(guest_py "${take_two}" "${PY_LOOKUP}" dns-warm.test)"
    sleep 1
    acc_expect "its lookups no longer reach the witness (the guest: ${answer:-nothing})" "${before}" \
      "$(witness_tool queries dns-warm.test "${t2}")"
  fi
  end_sandbox "${take_one}"
  end_sandbox "${take_two}"

  # A changed network retires the stock built under the old one; the new stock reaches only B.
  wait_profile warm-net "d['ready'] >= 1" 180 || acc_fail "the refill after the second take did not come within 180 s: $(profile_reads)"
  third="$(wait_new_token "${t2}" 60 "${stock_token}" "${second}")"
  t3="$(now_s)"
  acc_expect "the profile's network changes to one allowing only B" 200 \
    "$(set_profile warm-net "{\"source\":${source},\"count\":1,\"network\":${net_b}}")"
  if [[ -n "${third}" ]]; then
    deadline=$(( $(acc_now_ms) + 150000 ))
    silent=1
    while (( $(acc_now_ms) < deadline )); do
      # Silent: no tick in the last five seconds.
      silent_since "${third}" "$(python3 -I -c 'import time; print(time.time() - 7)')"
      silent=$?
      (( silent == 1 )) || break
      sleep 2
    done
    case "${silent}" in
      0) acc_pass "the change retires the stock built under the old network: its connection goes silent" ;;
      1) acc_fail "the stock built under the old network still ticks 150 s after the change" ;;
      *) acc_fail "the stock built under the old network never ticked, so its silence proves nothing" ;;
    esac
  else
    acc_fail "no stock under the old network opened on A before the change"
  fi
  fourth=""
  deadline=$(( $(acc_now_ms) + 240000 ))
  while [[ -z "${fourth}" ]] && (( $(acc_now_ms) < deadline )); do
    while read -r token; do
      [[ -n "${token}" && "${token}" != "${stock_token}" && "${token}" != "${second}" && "${token}" != "${third}" ]] \
        && { fourth="${token}"; break; }
    done < <(witness_tool tokens "${port_b}" probe "${t3}")
    [[ -n "${fourth}" ]] || sleep 2
  done
  if [[ -n "${fourth}" ]]; then
    acc_pass "the new stock reaches B"
    acc_expect "and not A" 0 "$(witness_tool count "${port_a}" open "${fourth}" "${t3}")"
  else
    acc_fail "no stock under the new network reached B within 240 s: $(profile_reads)"
  fi
  acc_expect "the profile naming a network is deleted" 200 "$(delete_profile warm-net)"
  # What reads the stock and the counter next reads them without this profile's.
  wait_stock "${held0}" 90
  acc_expect "and the last of its stock goes with it" "${held0}" "${stock_now}"
  if numeric "${q0}"; then
    wait_quota "${q0}" 150
    acc_expect "and the tenant is charged for none of it" "${q0}" "${quota_now}"
  fi
}

# ---------------------------------------------------------------------------------------------
# Mount slots.

slot_mount() { # <slot> <guest path> <subpath> <access>: a live mount binding the slot
  printf '{"name":"%s","guest_path":"%s","source":{"kind":"provider","provider":"s3","volume":"livemount","subpath":"%s","access":"%s","secret_ref":"livemount"},"snapshot_policy":"excluded"}' \
    "$1" "$2" "$3" "$4"
}

slot_writes_kept() { # <source> <live>: a third sandbox reads both users' writes from the store
  local reader kept
  # Read back in the guest that wrote it, a file shows only that guest's cache. A sandbox that
  # mounts the subpath above both reads what reached the store, and under which user.
  create "$(merge "{\"source\":$1,\"mounts\":[$(slot_mount work /mnt/work users shared_write)]}" "$2")"
  reader="${sid}"
  if [[ -z "${reader}" ]]; then
    acc_fail "a sandbox that reads both users' data answered ${status}: $(head -c 300 "${out}")"
    return
  fi
  kept="$(guest "${reader}" 'for i in $(seq 60); do [ -e /mnt/work/alice/by-alice ] && [ -e /mnt/work/bob/by-bob ] && break; sleep 1; done; cd /mnt/work && cat alice/by-alice bob/by-bob | tr "\n" " "; ls alice/by-bob bob/by-alice 2>/dev/null | wc -l')"
  acc_expect "another sandbox reads each user's write under that user alone" "by-alice by-bob 0" "$(tr -s ' \n' ' ' <<< "${kept}" | sed 's/ $//')"
  end_sandbox "${reader}"
}

section_mount_slots() {
  acc_note "mount slots"
  local source live seed seeded sessions0 sessions1 alice bob user id line types options deadline
  if [[ -z "${CELL_LIVEMOUNT_STORE:-}" ]]; then
    acc_skip "mount slots: the cell runs no live-mount store (CELL_LIVEMOUNT_STORE)"
    return
  fi
  # Where a version declares slots every live mount binds one, so the read-only mount beside the
  # writable slot is a slot of its own, which a create may leave unbound.
  register warm-slot '{"mount_slots":[{"name":"work","guest_path":"/mnt/work","provider":"s3","volume":"livemount","access":"shared_write"},{"name":"ref","guest_path":"/mnt/ref","provider":"s3","volume":"livemount","access":"read_only","required":false}]}' \
    || return
  room_for 6 "mount slots" || return
  source="{\"kind\":\"boot\",\"template\":\"${tenant}/warm-slot\",\"vcpus\":${vcpus},\"mem_mib\":${mem}}"
  live='{"live_fs":{"delivery":"nfs","capture":"detach_on_pause"}}'

  create "{\"source\":${source}}"
  if [[ "${status} $(field 'd.get("code")')" == "400 invalid_request" ]] && grep -q "slot is left unbound" "${out}"; then
    acc_pass "a create leaving the slot work unbound is refused by its name"
  else
    acc_fail "a create leaving the slot work unbound answered ${status}: $(head -c 300 "${out}")"
    end_sandbox "${sid}"
  fi
  create "$(merge "{\"source\":${source},\"mounts\":[$(slot_mount work /mnt/work users shared_write | sed 's/"secret_ref":"livemount"/"secret_ref":"nobody-s"/')]}" "${live}")"
  acc_expect "a create whose credential no node holds is refused" "400 invalid_request" "${status} $(field 'd.get("code")')"
  end_sandbox "${sid}"
  create "$(merge "{\"source\":${source},\"mounts\":[$(slot_mount work /mnt/work users shared_write)]}" "${live}")"
  seed="${sid}"
  [[ -n "${seed}" ]] || { acc_fail "a create binding the slot to users answered ${status}: $(head -c 300 "${out}")"; return; }
  seeded="$(guest "${seed}" 'mkdir -p /mnt/work/alice /mnt/work/bob && echo alice > /mnt/work/alice/owner && echo bob > /mnt/work/bob/owner && sync && cat /mnt/work/alice/owner /mnt/work/bob/owner | tr "\n" " "')"
  acc_expect "a create binding the slot to users writes each user's data" "alice bob " "${seeded}"
  end_sandbox "${seed}"
  # A session's writes reach the store at its stop at the latest.
  sleep 5
  sessions0="$(mount_sessions)"

  acc_expect "a profile of the slotted template is set" 200 "$(set_profile warm-slot "{\"source\":${source},\"count\":2}")"
  ready_for_take warm-slot 2 || { delete_profile warm-slot > /dev/null; return; }
  scrape_nodes mounts-before
  create "$(merge "{\"source\":${source},\"mounts\":[$(slot_mount work /mnt/work users/alice shared_write),$(slot_mount ref /mnt/ref users/alice read_only)]}" "${live}")"
  alice="${sid}"
  acc_expect "a take binding the slot to users/alice is served warm" warm "${served:-${status} $(field 'd.get("code")')}"
  create "$(merge "{\"source\":${source},\"mounts\":[$(slot_mount work /mnt/work users/bob shared_write)]}" "${live}")"
  bob="${sid}"
  acc_expect "a take binding the slot to users/bob is served warm" warm "${served:-${status} $(field 'd.get("code")')}"
  scrape_nodes mounts-after
  local phase timed took
  for phase in live_mount_acquire live_mount_guest; do
    read -r timed took <<< "$(phase_between mounts-before mounts-after "${phase}")"
    if (( ${timed:-0} >= 2 )); then
      acc_pass "the takes' ${phase} is timed: ${timed} of them, ${took} ms on average"
    else
      acc_fail "the nodes timed ${timed:-no} ${phase} at two takes with live mounts"
    fi
  done
  # No refill: what the section measures is the two guests' servers.
  delete_profile warm-slot > /dev/null

  for user in alice bob; do
    id="${!user}"
    [[ -n "${id}" ]] || continue
    line="$(guest_py "${id}" "${PY_MOUNT}" /mnt/work)"
    types="${line%%|*}"
    options="${line#*|}"
    acc_expect "${user}'s guest sees NFS over the slot's placeholder at /mnt/work" "tmpfs nfs" "${types}"
    if [[ ",${options}," == *,lookupcache=none,* && ",${options}," != *,nocto,* ]]; then
      acc_pass "${user}'s writable slot is not cached (lookupcache=none, no nocto)"
    else
      acc_fail "${user}'s writable slot mounts with ${options:-nothing}"
    fi
    acc_expect "${user} reads its own user's data" "${user}" "$(guest "${id}" 'cat /mnt/work/owner')"
    acc_expect "${user} writes to its own subpath" "by-${user}" \
      "$(guest "${id}" "echo by-${user} > /mnt/work/by-${user} && cat /mnt/work/by-${user}")"
  done
  if [[ -n "${alice}" ]]; then
    line="$(guest_py "${alice}" "${PY_MOUNT}" /mnt/ref)"
    options="${line#*|}"
    if [[ ",${options}," == *,nocto,* && ",${options}," != *,lookupcache=none,* ]]; then
      acc_pass "the read-only mount beside it is cached (nocto, no lookupcache=none)"
    else
      acc_fail "the read-only mount beside it mounts with ${options:-nothing}"
    fi
    acc_expect "the read-only mount refuses a write" refused \
      "$(guest "${alice}" 'echo x > /mnt/ref/write-test 2>/dev/null && echo wrote || echo refused')"
  fi
  sessions1="$(mount_sessions)"
  acc_expect "three servers serve the two guests" "$(( ${sessions0:-0} + 3 ))" "${sessions1:-uncounted}"
  end_sandbox "${alice}"
  end_sandbox "${bob}"
  slot_writes_kept "${source}" "${live}"
  if [[ -n "${sessions1}" ]]; then
    deadline=$(( $(acc_now_ms) + 60000 ))
    while (( $(acc_now_ms) < deadline )); do
      [[ "$(mount_sessions)" == "${sessions0:-0}" ]] && break
      sleep 2
    done
    acc_expect "none remain after" "${sessions0:-0}" "$(mount_sessions)"
  fi
}

# ---------------------------------------------------------------------------------------------
# A profile that cannot grow.

section_unhostable() {
  acc_note "a profile that cannot grow"
  local q0 held
  room_for 1 "a profile that cannot grow" || return
  q0="$(quota_used)"
  scrape_nodes huge-before
  held="$(stock_at huge-before)"
  acc_expect "a profile at ${CELL_UNHOSTABLE_MEM_MIB} MiB, a shape no node can host, is set" 200 \
    "$(set_profile warm-huge "{\"source\":{\"kind\":\"boot\",\"template\":\"${boot_ref}\",\"vcpus\":${vcpus},\"mem_mib\":${CELL_UNHOSTABLE_MEM_MIB}},\"count\":1}")"
  if wait_profile warm-huge '(d.get("last_failure") or {}).get("reason") == "create_failed" and len((d.get("last_failure") or {}).get("message") or "") > 0' 180; then
    acc_pass "within 180 s it reads last_failure.reason = create_failed ($(field 'd["last_failure"]["message"]' | head -c 160))"
  else
    acc_fail "within 180 s it does not read create_failed with a message: $(profile_reads)"
  fi
  acc_expect "it holds no stock (ready, creating)" "0 0" "$(field 'd.get("ready")') $(field 'd.get("creating")')"
  wait_stock "${held}" 10
  acc_expect "and the nodes hold none for it: their stock is what it was" "${held}" "${stock_now}"
  acc_expect "the profile that cannot grow is deleted" 200 "$(delete_profile warm-huge)"
  if numeric "${q0}"; then
    wait_quota "${q0}" 150
    acc_expect "the tenant's quota returns to its value before the profile within 150 s" "${q0}" "${quota_now}"
  fi
  create "{\"source\":${boot_source}}"
  acc_expect "the tenant's next create is placed" 201 "${status}"
  end_sandbox "${sid}"
}

# ---------------------------------------------------------------------------------------------
# The run.

section_retired
section_registration
section_stock
section_take
section_template_stock
section_egress_policy
section_toolkit
section_retirement
section_network_profile
section_mount_slots
section_unhostable

acc_note "not asserted: a domain forced to HIGH pressure (the controller's and the scheduler's own tests enumerate the response)"
acc_note "not asserted: a take at SUSPECT or HIGH pressure (it needs a cell at its capacity, which a drill cannot reach without starving itself)"
acc_verdict

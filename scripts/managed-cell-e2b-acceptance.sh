#!/usr/bin/env bash
# The E2B facade through the official SDK, against the cell: the templates the SDK's names resolve
# to, a TLS front for the sandbox domain, the conformance suite, and what the facade, the SDK's
# daemon and an inline policy cost, reported beside it.
#
# Run by scripts/managed-cell-acceptance.sh --e2b over a cell it stands up with the facade nested
# under CELL_E2B_PATH_PREFIX; it asserts the environment the cell passes rather than building one.
# The TLS front takes port 443 on loopback, which the cell holds for it.
#
#   CELL_E2B_VOLUME        a provider volume the guests may mount, `<provider>://<volume>[/<subpath>]`;
#   CELL_E2B_VOLUME_QUERY  and its options (`access=…&cache=…`); without one the mount cases skip
#   CELL_E2B_REACH_NAME    a name whose port 80 the guests should reach (example.com)
#   CELL_E2B_SAMPLES       samples of each measured operation (8)
#
# Prints PASS, FAIL, SKIP and LATENCY lines the cell relays, and ENVD, FOOTPRINT and INLINE notes
# that stay in this drill's log; exit 1 when any step failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh

: "${CELL_E2B_KEY_FILE:?}" "${CELL_E2B_PATH_PREFIX:?}" "${CELL_E2B_DOMAIN:?}" "${CELL_E2B_PYTHON:?}"
: "${CELL_PROXY_PORT:?}" "${CELL_STORE_URL:?}" "${CELL_STORE_TOKEN_FILE:?}" "${CELL_METRICS_TOKEN_FILE:?}"
: "${CELL_REDIS_PORT:?}" "${CELL_REDIS_KEY_PREFIX:?}" "${CELL_BENCH_BIN:?}" "${CELL_BENCH_VCPUS:?}"
: "${CELL_BENCH_MEM_MIB:?}" "${CELL_API_CONFIG:?}" "${CELL_GUEST_PROFILE:?}" "${CELL_API_ENDPOINT:?}"
: "${CELL_TENANT_TOKEN_FILE:?}" "${CELL_TENANT_ID:?}" "${CELL_REMOTE_IMAGE_BIN:?}" "${CELL_ORIGIN_CONFIG:?}"
: "${CELL_TEMPLATE_OBJECTS:?}" "${CELL_ACCEPTANCE_DIR:?}" "${CELL_REPORT_DIR:?}"

case "${CELL_GUEST_PROFILE}" in
  dual-stack | ipv4-only | ipv6-only) ;;
  *) acc_die "CELL_GUEST_PROFILE is ${CELL_GUEST_PROFILE}: a guest profile is dual-stack, ipv4-only or ipv6-only" ;;
esac
samples="${CELL_E2B_SAMPLES:-8}"
[[ "${samples}" =~ ^[1-9][0-9]*$ ]] || acc_die "CELL_E2B_SAMPLES is no count: ${samples}"

dir="${CELL_REPORT_DIR}/e2b"
mkdir -p "${dir}"
export ACC_RUN_DIR="${dir}/run"
mkdir -p "${ACC_RUN_DIR}"
api="${CELL_API_ENDPOINT%/}"
e2b_url="${api}${CELL_E2B_PATH_PREFIX}"
domain="${CELL_E2B_DOMAIN}"
conformance=crates/control-plane/e2b/conformance
reach_name="${CELL_E2B_REACH_NAME:-example.com}"
tools=/run/agentrun-tools/bin
certs="${dir}/tls"
# Every sandbox the run makes carries one label, so whatever it leaves behind is found and ended:
# the suite's under one value, the drill's own under another.
label=e2b-conformance
run_id="e2b-$(acc_now_ms)-$$"
suite_run="${run_id}-suite"
drill_run="${run_id}-drill"
snap_template=""
reach_v4=""
reach_v6=""
child=""

# ---------------------------------------------------------------------------------------------
# Calls

native() { # <method> <path> <out> [body]: the tenant's call on the native API; prints the status
  local method="$1" path="$2" out="$3" body="${4:-}"
  local -a args=(-sS -o "${out}" -w '%{http_code}' -X "${method}" --max-time 300
    -H "Authorization: Bearer $(cat "${CELL_TENANT_TOKEN_FILE}")")
  # Every mutation but a create names its operation by a key; a create ignores it.
  if [[ "${method}" != GET ]]; then
    args+=(-H "Idempotency-Key: e2b-$(acc_uuid_v7)")
  fi
  if [[ -n "${body}" ]]; then
    args+=(-H 'content-type: application/json' --data-binary "${body}")
  fi
  curl "${args[@]}" "${api}${path}" 2>> "${dir}/curl.log" || true
}

boot() { # <template>: a native create booting the tenant's template at the cell's default shape
  printf '{"source":{"kind":"boot","template":"%s/%s","vcpus":%s,"mem_mib":%s},"labels":{"%s":"%s"},"lifecycle":{"ttl_secs":600}}' \
    "${CELL_TENANT_ID}" "$1" "${CELL_BENCH_VCPUS}" "${CELL_BENCH_MEM_MIB}" "${label}" "${drill_run}"
}

listed() { # <label value>: the ids of the live sandboxes under the run's label with that value
  local out="${dir}/listed.json"
  [[ "$(native GET "/v1/sandboxes?label=${label}%3D$1&limit=1000" "${out}")" == 200 ]] || return 1
  python3 -I -c 'import json, sys; [print(s["sandbox_id"]) for s in json.load(open(sys.argv[1]))["sandboxes"]]' "${out}"
}

live() { # <label value>: how many sandboxes are under it; "unreadable" when the list fails
  local ids
  ids="$(listed "$1")" || { echo unreadable; return 0; }
  if [[ -z "${ids}" ]]; then echo 0; else wc -l <<< "${ids}" | tr -d ' '; fi
}

sweep() { # <label value>: ends every sandbox under it; prints how many there were
  local ids id n=0
  ids="$(listed "$1")" || { echo unreadable; return 0; }
  for id in ${ids}; do
    native DELETE "/v1/sandboxes/${id}" /dev/null > /dev/null
    n=$(( n + 1 ))
  done
  echo "${n}"
}

operation_wait() { # <operation id> <secs>: polls until the operation ends; prints its last state
  local deadline state=""
  deadline=$(( $(acc_now_ms) + $2 * 1000 ))
  while (( $(acc_now_ms) < deadline )); do
    if [[ "$(native GET "/v1/operations/$1" "${dir}/operation.json")" == 200 ]]; then
      state="$(acc_json "${dir}/operation.json" state)"
    fi
    case "${state}" in succeeded | failed | cancelled) break ;; esac
    sleep 2
  done
  echo "${state:-unread}"
}

template_reads() { # <catalog|store>: the template versions the API server's creates read there; "?" where it does not say
  acc_metric "${api}/internal/v1/metrics" "${CELL_METRICS_TOKEN_FILE}" \
    "agentrun_template_reads_total{source=\"$1\"}" 2>> "${dir}/curl.log" || echo '?'
}
generation_key="${CELL_REDIS_KEY_PREFIX}:template-generation" # `<epoch>.<generation>`, and the channel it is announced on
announced_generation() { # the generation Redis holds, 0 for none
  local value
  value="$(redis-cli -p "${CELL_REDIS_PORT}" GET "${generation_key}" 2>> "${dir}/redis.log")"
  value="${value##*.}"
  [[ "${value}" =~ ^[0-9]+$ ]] && echo "$(( 10#${value} ))" || echo 0
}
announcements() { # <announced|lost|heard>: how many the API server counted
  acc_metric "${api}/internal/v1/metrics" "${CELL_METRICS_TOKEN_FILE}" \
    "agentrun_template_announcements_total{event=\"$1\"}" 2>> "${dir}/curl.log" || echo '?'
}

generation() { # the store's template generation
  local out="${dir}/policies.json"
  [[ "$(curl -sS -o "${out}" -w '%{http_code}' --max-time 30 \
    -H "Authorization: Bearer $(cat "${CELL_STORE_TOKEN_FILE}")" \
    ${CELL_CA_FILE:+--cacert "${CELL_CA_FILE}"} \
    ${CELL_CLIENT_CERT_FILE:+--cert "${CELL_CLIENT_CERT_FILE}" --key "${CELL_CLIENT_KEY_FILE}"} \
    "${CELL_STORE_URL%/}/internal/v1/tenants/policies/snapshot" 2>> "${dir}/curl.log")" == 200 ]] || return 1
  acc_json "${out}" template_generation
}

directory_count() { # the sandboxes the shared directory in Redis names
  local keys
  keys="$(redis-cli -p "${CELL_REDIS_PORT}" --scan --pattern "${CELL_REDIS_KEY_PREFIX}:sandbox:*" 2>> "${dir}/redis.log")" \
    || return 1
  if [[ -z "${keys}" ]]; then echo 0; else wc -l <<< "${keys}" | tr -d ' '; fi
}

server_errors() { # the API server's 5xx answers so far
  acc_metric "${api}/internal/v1/metrics" "${CELL_METRICS_TOKEN_FILE}" \
    'agentrun_http_requests_total{status_class="5xx"}' 2>> "${dir}/curl.log" || echo 0
}

sdk() { # <label value> <python arguments...>: the SDK's Python under the suite's environment, no proxy
  local run="$1"
  shift
  (
    unset http_proxy https_proxy HTTP_PROXY HTTPS_PROXY all_proxy ALL_PROXY no_proxy NO_PROXY
    # The SDK's own overrides would send it elsewhere than the cell.
    unset E2B_SANDBOX_URL E2B_DEBUG E2B_ACCESS_TOKEN E2B_COMPAT_USER
    unset E2B_COMPAT_REACH_V4 E2B_COMPAT_REACH_V6 E2B_COMPAT_VOLUME E2B_COMPAT_VOLUME_QUERY
    E2B_API_KEY="$(cat "${CELL_E2B_KEY_FILE}")"
    export E2B_API_KEY E2B_API_URL="${e2b_url}" E2B_DOMAIN="${domain}" SSL_CERT_FILE="${certs}/ca.crt"
    export E2B_COMPAT_TEMPLATE=e2b E2B_COMPAT_PLAIN_TEMPLATE=e2b-plain E2B_COMPAT_SNAPSHOT_TEMPLATE="${snap_template}"
    export E2B_COMPAT_RUN="${run}"
    # A guest port other than the daemon's is reached under a ticket the native API mints.
    export AGENTRUN_API_URL="${api}" AGENTRUN_TENANT_TOKEN_FILE="${CELL_TENANT_TOKEN_FILE}"
    # What the cell can do: a case that needs more is skipped, and every other one has to pass.
    E2B_COMPAT_CAPABILITIES=guest,snapshot,native-api,archive,file-metadata
    [[ -n "${reach_v4}" ]] && export E2B_COMPAT_REACH_V4="${reach_v4}" && E2B_COMPAT_CAPABILITIES+=,ipv4
    [[ -n "${reach_v6}" ]] && export E2B_COMPAT_REACH_V6="${reach_v6}" && E2B_COMPAT_CAPABILITIES+=,ipv6
    if [[ -n "${CELL_E2B_VOLUME:-}" ]]; then
      export E2B_COMPAT_VOLUME="${CELL_E2B_VOLUME}" E2B_COMPAT_VOLUME_QUERY="${CELL_E2B_VOLUME_QUERY:-}"
      E2B_COMPAT_CAPABILITIES+=,volume
      [[ "${CELL_E2B_VOLUME_QUERY:-}" == *access=read_only* ]] || E2B_COMPAT_CAPABILITIES+=,volume-write
    fi
    export E2B_COMPAT_CAPABILITIES
    exec "${CELL_E2B_PYTHON}" -I -B "$@"
  )
}

waited() { # <stem> <command...>: runs a long command in the background and waits, so a signal is
  # heard while it runs; standard output to <stem>.out, errors to <stem>.err; its status
  local stem="$1" status
  shift
  "$@" > "${stem}.out" 2> "${stem}.err" &
  child=$!
  wait "${child}"
  status=$?
  child=""
  return "${status}"
}

notes() { # <file>: each line of a measure's output as a note
  local line
  while IFS= read -r line; do
    [[ -n "${line}" ]] && acc_note "${line}"
  done < "$1"
}

measured() { # <stem> <what> <command...>: a measure, waited; its lines as notes, its failure a failed step
  local stem="$1" what="$2" status
  shift 2
  waited "${stem}" "$@"
  status=$?
  notes "${stem}.out"
  (( status == 0 )) || acc_fail "${what} was not measured: $(tail -2 "${stem}.err" | tr '\n' ' ')"
}

cleanup() {
  local value left
  trap - EXIT
  # A waited function runs its program as a child of the background shell: end both.
  if [[ -n "${child}" ]]; then
    pkill -TERM -P "${child}" 2>/dev/null
    kill -TERM "${child}" 2>/dev/null
  fi
  for value in "${suite_run}" "${drill_run}"; do
    left="$(sweep "${value}")"
    [[ "${left}" == 0 ]] || acc_note "ended ${left} sandboxes the run left under ${label}=${value}"
  done
  acc_stop tls-front 5
}

on_signal() {
  acc_fail "the e2b drill was terminated"
  exit 1
}

trap cleanup EXIT
trap on_signal TERM INT HUP

# ---------------------------------------------------------------------------------------------
# The cell as the SDK sees it

sdk_version="$("${CELL_E2B_PYTHON}" -I -c 'import importlib.metadata as m; print(m.version("e2b"))' 2>/dev/null)" \
  || acc_die "CELL_E2B_PYTHON (${CELL_E2B_PYTHON}) holds no e2b package"
acc_pass "the SDK's Python holds e2b ${sdk_version}"
acc_expect "the API server nests the facade under ${CELL_E2B_PATH_PREFIX}" "${CELL_E2B_PATH_PREFIX}" \
  "$(acc_toml_get "${CELL_API_CONFIG}" e2b path_prefix "")"
acc_expect "the API server answers sandboxes in ${domain}" "${domain}" \
  "$(acc_toml_get "${CELL_API_CONFIG}" e2b sdk_domain "")"

# The SDK dials <port>-<sandbox>.<domain> on 443: every name of the domain must be this host's.
resolved="$(getent ahosts "49983-resolution-check.${domain}" | awk '{ print $1 }' | sort -u | tr '\n' ' ')"
resolved="${resolved% }"
loopback=0
if [[ -n "${resolved}" ]]; then
  loopback=1
  for address in ${resolved}; do
    [[ "${address}" == 127.* || "${address}" == ::1 ]] || loopback=0
  done
fi
(( loopback )) || acc_die "49983-resolution-check.${domain} resolves to ${resolved:-nothing}, not loopback: the SDK's sandbox hosts would miss the TLS front"
acc_pass "the sandbox domain's names resolve to loopback (${resolved})"

# ---------------------------------------------------------------------------------------------
# Five templates from one publish

reg="${dir}/registration.json"
# The encoder's report lies beside the objects directory, where the overlay root was encoded.
manifest="$(acc_overlay_digest "${CELL_TEMPLATE_OBJECTS}")"
[[ -n "${manifest}" ]] || acc_die "the overlay root of ${CELL_TEMPLATE_OBJECTS} names no manifest digest"
"${CELL_REMOTE_IMAGE_BIN}" publish --dir "${CELL_TEMPLATE_OBJECTS}" --origin "${CELL_ORIGIN_CONFIG}" \
  --manifest "${manifest}" \
  --backend "${ACC_TEMPLATE_BACKEND:-firecracker}" > "${reg}" 2>> "${dir}/remote-image.log" \
  || acc_die "the template image was not published: $(tail -2 "${dir}/remote-image.log" | tr '\n' ' ')"

start_of() { # <true|false>: a start that idles, ready only on a drive with the daemon (true) or without it
  local test='"-x"'
  [[ "$1" == false ]] && test='"!","-e"'
  printf '{"start":{"argv":["/bin/sleep","infinity"],"env":{},"readiness":{"probe":{"kind":"exec","argv":["%s/busybox","test",%s,"%s/envd"]},"period_ms":100,"timeout_secs":60},"envd":%s}}' \
    "${tools}" "${test}" "${tools}" "$1"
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
  status="$(curl -sS -o "${dir}/${name}-put.json" -w '%{http_code}' -X PUT --max-time 60 \
    -H "Authorization: Bearer $(cat "${CELL_TENANT_TOKEN_FILE}")" -H 'content-type: application/json' \
    --data-binary "@${body}" "${api}/v1/templates/${CELL_TENANT_ID}/${name}" 2>> "${dir}/curl.log")"
  # Each name is new to the run's tenant: its first version is created.
  if [[ "${status}" == 201 ]]; then
    acc_pass "the template ${CELL_TENANT_ID}/${name} is registered"
  else
    acc_fail "the template ${CELL_TENANT_ID}/${name} answered ${status}: $(head -c 300 "${dir}/${name}-put.json")"
    return 1
  fi
}

generation_before="$(generation)" || generation_before=""
[[ "${generation_before}" =~ ^[0-9]+$ ]] \
  || acc_die "the store's policy snapshot names no template generation: $(head -c 300 "${dir}/policies.json" 2>/dev/null)"
# A generation that another API server announces is heard: the store is asked for it at once.
heard_before="$(announcements heard)"
announced_before="$(announcements announced)"
redis-cli -p "${CELL_REDIS_PORT}" SUBSCRIBE "${generation_key}" > "${dir}/generations.txt" 2>> "${dir}/redis.log" &
subscriber=$!
for _ in $(seq 50); do
  grep -q '^subscribe$' "${dir}/generations.txt" && break
  sleep 0.1
done
if [[ "${heard_before}" =~ ^[0-9]+$ ]] \
  && (( $(redis-cli -p "${CELL_REDIS_PORT}" PUBSUB NUMSUB "${generation_key}" 2>> "${dir}/redis.log" | tail -1) >= 2 )); then
  acc_pass "the API server follows the generation announced through Redis"
else
  acc_fail "no API server subscribes to ${generation_key} (heard: ${heard_before})"
fi
registered=1
# `base` is the template the SDK creates when it names none.
register e2b "$(start_of true)" || registered=0
register e2b-start "$(start_of false)" || registered=0
register e2b-plain || registered=0
register base "$(start_of true)" || registered=0
register e2b-snap "$(start_of true)" || registered=0
(( registered )) || acc_die "the run's templates are not all registered"

generation_after=""
for _ in $(seq 1 20); do
  generation_after="$(generation)" || generation_after=""
  [[ "${generation_after}" =~ ^[0-9]+$ ]] && (( generation_after > generation_before )) && break
  sleep 0.5
done
if [[ "${generation_after}" =~ ^[0-9]+$ ]] && (( generation_after > generation_before )); then
  acc_pass "the store's template generation rose (${generation_before} to ${generation_after})"
else
  acc_fail "the store's template generation did not rise within 10 s (${generation_before}, then ${generation_after:-unread})"
fi
for _ in $(seq 20); do
  (( $(announced_generation) >= ${generation_after:-0} )) && break
  sleep 0.5
done
if [[ "$(announcements announced)" =~ ^[0-9]+$ && "${announced_before}" =~ ^[0-9]+$ ]] \
  && (( $(announcements announced) > announced_before && $(announced_generation) >= ${generation_after:-0} )); then
  acc_pass "the API server announced the store's generation through Redis ($(announced_generation))"
else
  acc_fail "Redis holds generation $(announced_generation), the store ${generation_after:-none} (announced: ${announced_before}, then $(announcements announced))"
fi
kill "${subscriber}" 2>/dev/null
wait "${subscriber}" 2>/dev/null
if (( $(sed -nE 's/^.*\.0*([0-9]+)$/\1/p' "${dir}/generations.txt" | sort -n | tail -1) >= ${generation_after:-1} )); then
  acc_pass "and a subscriber heard it announced"
else
  acc_fail "a subscriber heard no announcement of generation ${generation_after:-none}: $(tail -c 200 "${dir}/generations.txt" | tr '\n' ' ')"
fi

# Each start is ready only on its own drive: one create of each must be.
for name in e2b e2b-start; do
  out="${dir}/${name}-create.json"
  status="$(native POST /v1/sandboxes "${out}" "$(boot "${name}")")"
  sid="$(acc_json "${out}" sandbox_id 2>/dev/null)"
  state="$(acc_json "${out}" state 2>/dev/null)"
  if [[ "${status}" == 201 && "${state}" == running ]]; then
    acc_pass "a create of ${name} is ready ($(acc_json "${out}" served_from 2>/dev/null))"
  else
    acc_fail "a create of ${name} answered ${status} ${state}: $(head -c 300 "${out}")"
  fi
  [[ -n "${sid}" ]] && native DELETE "/v1/sandboxes/${sid}" /dev/null > /dev/null
done

out="${dir}/startup.json"
status="$(native POST "/v1/templates/${CELL_TENANT_ID}/e2b-snap/startup" "${out}" \
  "{\"vcpus\":${CELL_BENCH_VCPUS},\"mem_mib\":${CELL_BENCH_MEM_MIB}}")"
operation="$(acc_json "${out}" operation_id 2>/dev/null)"
if [[ "${status}" == 202 && -n "${operation}" ]]; then
  state="$(operation_wait "${operation}" 900)"
  if [[ "${state}" == succeeded ]]; then
    snap_template=e2b-snap
    acc_pass "e2b-snap has a startup snapshot (operation ${operation})"
  else
    acc_fail "e2b-snap's startup snapshot ended ${state}: $(head -c 300 "${dir}/operation.json")"
  fi
else
  acc_fail "e2b-snap's startup answered ${status}: $(head -c 300 "${out}")"
fi

# ---------------------------------------------------------------------------------------------
# A TLS front for *.<domain> on 443, before the cell's plain-HTTP proxy

mkdir -p "${certs}"
if ! {
  openssl ecparam -name prime256v1 -genkey -noout -out "${certs}/ca.key" &&
    openssl req -x509 -new -key "${certs}/ca.key" -sha256 -days 2 -subj "/CN=agentrun e2b front CA" \
      -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" \
      -out "${certs}/ca.crt" &&
    openssl ecparam -name prime256v1 -genkey -noout -out "${certs}/front.key" &&
    openssl req -new -key "${certs}/front.key" -subj "/CN=*.${domain}" -out "${certs}/front.csr" &&
    printf 'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:*.%s\n' \
      "${domain}" > "${certs}/front.ext" &&
    openssl x509 -req -in "${certs}/front.csr" -CA "${certs}/ca.crt" -CAkey "${certs}/ca.key" \
      -CAcreateserial -CAserial "${certs}/ca.srl" -sha256 -days 2 -extfile "${certs}/front.ext" \
      -out "${certs}/front.crt"
} 2> "${certs}/openssl.log"; then
  acc_die "the front's certificates were not made: $(tail -2 "${certs}/openssl.log" | tr '\n' ' ')"
fi
chmod 0600 "${certs}/ca.key" "${certs}/front.key"

acc_start tls-front "${dir}/tls-front.log" python3 -I "${conformance}/tls_front.py" \
  --upstream "${CELL_PROXY_PORT}" --port 443 --cert "${certs}/front.crt" --key "${certs}/front.key"
if acc_wait_port 443 tls-front 30 2>> "${dir}/tls-front.log"; then
  status="$(curl -sS --noproxy '*' --cacert "${certs}/ca.crt" -o "${dir}/front-check.txt" -w '%{http_code}' \
    --max-time 15 "https://49983-absent.${domain}/health" 2>> "${dir}/curl.log")"
  if [[ "${status}" =~ ^4[0-9][0-9]$ ]]; then
    acc_pass "the TLS front reaches the proxy: https://49983-absent.${domain}/health answers ${status}"
  else
    acc_fail "https://49983-absent.${domain}/health answered ${status:-nothing}, not the proxy's 4xx: $(tail -1 "${dir}/curl.log")"
  fi
else
  acc_fail "the TLS front did not listen on 443: $(tail -2 "${dir}/tls-front.log" | tr '\n' ' ')"
fi

# ---------------------------------------------------------------------------------------------
# The conformance suite

family_wanted() { # <4|6>: whether the cell's guests have the family
  case "${CELL_GUEST_PROFILE}" in
    dual-stack) return 0 ;;
    ipv4-only) [[ "$1" == 4 ]] ;;
    ipv6-only) [[ "$1" == 6 ]] ;;
  esac
}

for family in 4 6; do
  family_wanted "${family}" || continue
  address="$(getent "ahostsv${family}" "${reach_name}" | awk '$1 !~ /^::ffff:/ { print $1; exit }')"
  target="${address}:80"
  [[ "${family}" == 6 ]] && target="[${address}]:80"
  if [[ -z "${address}" ]]; then
    acc_skip "egress over IPv${family}: ${reach_name} has no IPv${family} address"
  elif ! acc_reachable "${target}" 5; then
    # A family this host cannot reach is not the guest's to reach either.
    acc_skip "egress over IPv${family}: this host reaches no ${target} itself"
  elif [[ "${family}" == 4 ]]; then
    reach_v4="${target}"
  else
    reach_v6="${target}"
  fi
done
[[ -n "${CELL_E2B_VOLUME:-}" ]] || acc_skip "a mounted volume: CELL_E2B_VOLUME names no provider volume"

directory_before="$(directory_count)" || directory_before=""
errors_before="$(server_errors)"
kept_before="$(template_reads catalog)"
asked_before="$(template_reads store)"

acc_note "the conformance suite (run ${suite_run}; reach v4 ${reach_v4:-none}, v6 ${reach_v6:-none})"
waited "${dir}/conformance" sdk "${suite_run}" "${conformance}/run.py" -v --results "${dir}/conformance.tsv"
suite_status=$?
rows=0
failed_rows=0
if [[ -s "${dir}/conformance.tsv" ]]; then
  while IFS=$'\t' read -r case_name verdict detail; do
    [[ -n "${case_name}" ]] || continue
    rows=$(( rows + 1 ))
    case "${verdict}" in
      ok) acc_pass "e2b ${case_name}${detail:+ (${detail})}" ;;
      skip) acc_skip "e2b ${case_name}: ${detail}" ;;
      *) acc_fail "e2b ${case_name}: ${detail:-${verdict}}"; failed_rows=$(( failed_rows + 1 )) ;;
    esac
  done < "${dir}/conformance.tsv"
fi
summary="$(grep -E '^e2b conformance: [0-9]+ of [0-9]+ cases passed' "${dir}/conformance.out" | tail -1)"
[[ -n "${summary}" ]] && acc_note "${summary}"
kept="$(template_reads catalog)"
asked="$(template_reads store)"
if [[ "${kept_before}${asked_before}${kept}${asked}" =~ ^[0-9]+$ ]] && (( kept > kept_before )); then
  acc_pass "the API server resolved the suite's template reads from its catalog ($(( kept - kept_before )) there, $(( asked - asked_before )) at the store)"
else
  acc_fail "the API server resolved the suite's template reads from its catalog: ${kept_before} -> ${kept} there, ${asked_before} -> ${asked} at the store"
fi
if (( rows == 0 )); then
  acc_fail "the conformance suite recorded no case (exit ${suite_status}): $(cat "${dir}/conformance.out" "${dir}/conformance.err" | tail -3 | tr '\n' ' ')"
elif [[ "$(tail -1 "${dir}/conformance.out")" == "partial run" ]]; then
  acc_fail "a partial run of the conformance suite qualifies nothing"
elif (( suite_status != 0 && failed_rows == 0 )); then
  acc_fail "the conformance suite exited ${suite_status} with no failed case: $(cat "${dir}/conformance.out" "${dir}/conformance.err" | tail -2 | tr '\n' ' ')"
fi

# What the suite leaves behind: no sandbox under its label, and no entry of the shared directory
# beyond those before it. An ended sandbox's entry is removed once its end is read.
left=""
for _ in $(seq 1 30); do
  left="$(live "${suite_run}")"
  [[ "${left}" == 0 ]] && break
  sleep 2
done
acc_expect "the suite leaves no sandbox under its label within 60 s" 0 "${left}"
if [[ -n "${directory_before}" ]]; then
  directory_after=""
  for _ in $(seq 1 30); do
    directory_after="$(directory_count)" || directory_after=""
    [[ -n "${directory_after}" ]] && (( directory_after <= directory_before )) && break
    sleep 2
  done
  if [[ -n "${directory_after}" ]] && (( directory_after <= directory_before )); then
    acc_pass "the shared directory names no sandbox of the suite within 60 s (${directory_before}, then ${directory_after})"
  else
    acc_fail "the shared directory names ${directory_after:-an unread count of} sandboxes after the suite, ${directory_before} before"
  fi
else
  acc_fail "the shared directory in Redis is unreadable: $(tail -1 "${dir}/redis.log" 2>/dev/null)"
fi
# The facade answers 501 for every route it does not serve, and the suite asks for several.
errors_after="$(server_errors)"
acc_note "the API server answered $(awk -v a="${errors_after}" -v b="${errors_before}" 'BEGIN { print a - b }') 5xx during the suite (its unserved routes answer 501)"

# ---------------------------------------------------------------------------------------------
# Measures, reported and not asserted. Each starts with one unrecorded create: the first boot of
# a template on a node realizes its image.

cat > "${dir}/measure.py" <<'PY'
"""The facade's latency against the native API's, and the daemon's cost: create, node-local pause
and resume of one start with the daemon and without it."""
import json, math, os, sys, time, urllib.error, urllib.parse, urllib.request, uuid

API, E2B = os.environ["M_API"], os.environ["M_E2B"]
TOKEN = open(os.environ["M_TOKEN_FILE"]).read().strip()
KEY = open(os.environ["M_KEY_FILE"]).read().strip()
TENANT = os.environ["M_TENANT"]
LABEL, VALUE = os.environ["M_LABEL"].split("=", 1)
SAMPLES = int(os.environ["M_SAMPLES"])
SHAPE = {"vcpus": int(os.environ["M_VCPUS"]), "mem_mib": int(os.environ["M_MEM_MIB"])}
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def call(method, url, headers, body=None):
    data = None if body is None else json.dumps(body).encode()
    if data is not None:
        headers = {**headers, "content-type": "application/json"}
    request = urllib.request.Request(url, data=data, method=method, headers=headers)
    start = time.perf_counter()
    try:
        with OPENER.open(request, timeout=300) as answer:
            status, text = answer.status, answer.read()
    except urllib.error.HTTPError as error:
        status, text = error.code, error.read()
    return status, text, (time.perf_counter() - start) * 1e6


def need(answer, status, what):
    got, text, us = answer
    if got != status:
        sys.exit(f"{what} answered {got}: {text[:300].decode(errors='replace')}")
    return (json.loads(text) if text else None), us


class Facade:
    name = "e2b"

    def call(self, method, path, body=None):
        return call(method, E2B + path, {"X-API-Key": KEY}, body)

    def create(self, template):
        body = {"templateID": template, "timeout": 600, "metadata": {LABEL: VALUE}}
        answer, us = need(self.call("POST", "/sandboxes", body), 201, "an e2b create")
        return answer["sandboxID"], us

    def get(self, sid):
        return need(self.call("GET", f"/sandboxes/{sid}"), 200, "an e2b get")[1]

    def list(self):
        query = urllib.parse.urlencode({"metadata": f"{LABEL}={VALUE}", "limit": 100})
        return need(self.call("GET", f"/v2/sandboxes?{query}"), 200, "an e2b list")[1]

    def kill(self, sid):
        return need(self.call("DELETE", f"/sandboxes/{sid}"), 204, "an e2b kill")[1]


class Native:
    name = "native"

    def call(self, method, path, body=None):
        headers = {"Authorization": f"Bearer {TOKEN}"}
        if method != "GET":
            headers["Idempotency-Key"] = f"e2b-{uuid.uuid4().hex}"
        return call(method, API + path, headers, body)

    def create(self, template):
        body = {"source": {"kind": "boot", "template": f"{TENANT}/{template}", **SHAPE},
                "labels": {LABEL: VALUE}, "lifecycle": {"ttl_secs": 600}}
        answer, us = need(self.call("POST", "/v1/sandboxes", body), 201, f"a native create of {template}")
        return answer["sandbox_id"], us

    def get(self, sid):
        return need(self.call("GET", f"/v1/sandboxes/{sid}"), 200, "a native get")[1]

    def list(self):
        query = urllib.parse.urlencode({"label": f"{LABEL}={VALUE}", "limit": 100})
        return need(self.call("GET", f"/v1/sandboxes?{query}"), 200, "a native list")[1]

    def kill(self, sid):
        return need(self.call("DELETE", f"/v1/sandboxes/{sid}"), 200, "a native kill")[1]

    def pause(self, sid):
        return need(self.call("POST", f"/v1/sandboxes/{sid}:pause", {"retention": "node_local"}), 200,
                    "a node-local pause")[1]

    def resume(self, sid):
        return need(self.call("POST", f"/v1/sandboxes/{sid}:resume", {}), 200, "a resume")[1]


def rank(values, q):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(q * len(ordered)) - 1)]


def summary(values):
    return (f"p50 {rank(values, 0.5) / 1000:.1f} ms, p90 {rank(values, 0.9) / 1000:.1f} ms, "
            f"max {max(values) / 1000:.1f} ms over {len(values)}")


def write(path, rows):
    with open(path, "w", encoding="utf-8") as out:
        out.write("series\top\tus\n")
        out.writelines(f"{series}\t{op}\t{us:.0f}\n" for series, op, us in rows)


def latency(path):
    surfaces = (Facade(), Native())
    for surface in surfaces:
        sid, _ = surface.create("e2b")
        surface.kill(sid)
    rows = []
    # Interleaved, so a drift of the cell weighs on both alike.
    for _ in range(SAMPLES):
        for surface in surfaces:
            sid, us = surface.create("e2b")
            rows.append((surface.name, "create", us))
            rows.append((surface.name, "get", surface.get(sid)))
            rows.append((surface.name, "list", surface.list()))
            rows.append((surface.name, "kill", surface.kill(sid)))
    write(path, rows)
    for op in ("create", "get", "list", "kill"):
        e2b = [us for s, o, us in rows if (s, o) == ("e2b", op)]
        native = [us for s, o, us in rows if (s, o) == ("native", op)]
        print(f"LATENCY e2b facade {op}: {summary(e2b)}; native {summary(native)}; "
              f"p50 difference {(rank(e2b, 0.5) - rank(native, 0.5)) / 1000:+.1f} ms")


def envd(path):
    surface = Native()
    templates = {"e2b": "with envd", "e2b-start": "without envd"}
    for template in templates:
        sid, _ = surface.create(template)
        surface.kill(sid)
    rows = []
    for _ in range(SAMPLES):
        for template in templates:
            sid, us = surface.create(template)
            rows.append((template, "create", us))
            rows.append((template, "pause", surface.pause(sid)))
            rows.append((template, "resume", surface.resume(sid)))
            surface.kill(sid)
    write(path, rows)
    for op in ("create", "pause", "resume"):
        with_ = [us for t, o, us in rows if (t, o) == ("e2b", op)]
        without = [us for t, o, us in rows if (t, o) == ("e2b-start", op)]
        print(f"ENVD {op}: with envd {summary(with_)}; without {summary(without)}; "
              f"p50 difference {(rank(with_, 0.5) - rank(without, 0.5)) / 1000:+.1f} ms")


{"latency": latency, "envd": envd}[sys.argv[1]](sys.argv[2])
PY

measure() { # <mode> <tsv>: a native and facade measure
  env M_API="${api}" M_E2B="${e2b_url}" M_TOKEN_FILE="${CELL_TENANT_TOKEN_FILE}" M_KEY_FILE="${CELL_E2B_KEY_FILE}" \
    M_TENANT="${CELL_TENANT_ID}" M_LABEL="${label}=${drill_run}" M_SAMPLES="${samples}" \
    M_VCPUS="${CELL_BENCH_VCPUS}" M_MEM_MIB="${CELL_BENCH_MEM_MIB}" \
    python3 -I "${dir}/measure.py" "$1" "$2"
}

measured "${dir}/latency" "the facade's latency" measure latency "${dir}/latency.tsv"
measured "${dir}/envd-cost" "envd's cost" measure envd "${dir}/envd-cost.tsv"

cat > "${dir}/sdk-measure.py" <<'PY'
"""Through the SDK: the daemon's footprint in a guest, and a create's cost under an inline policy
that denies all but one host against one under no network."""
import math, os, sys, time

from e2b import Sandbox

TEMPLATE = os.environ["E2B_COMPAT_TEMPLATE"]
LABELS = {"e2b-conformance": os.environ["E2B_COMPAT_RUN"]}

# Each process's name, pid and memory from /proc, read by bash alone: the guest may hold no other tool.
STATUS = r"""
for s in /proc/[0-9]*/status; do
  name= rss= hwm= threads=
  while IFS=$':\t ' read -r k v _; do
    case "$k" in Name) name=$v ;; VmRSS) rss=$v ;; VmHWM) hwm=$v ;; Threads) threads=$v ;; esac
  done < "$s" 2>/dev/null
  case "$name" in envd|agentrun-agent) p=${s#/proc/}; printf '%s %s %s %s %s\n' "$name" "${p%/status}" "$rss" "$hwm" "$threads" ;; esac
done
"""


def made(**options):
    start = time.perf_counter()
    sbx = Sandbox.create(TEMPLATE, metadata=LABELS, timeout=300, **options)
    return sbx, time.perf_counter() - start


def rank(values, q):
    ordered = sorted(values)
    return ordered[max(0, math.ceil(q * len(ordered)) - 1)]


def summary(values):
    return (f"p50 {rank(values, 0.5) * 1000:.1f} ms, p90 {rank(values, 0.9) * 1000:.1f} ms, "
            f"max {max(values) * 1000:.1f} ms over {len(values)}")


def footprint(_samples):
    made()[0].kill()
    sbx, _ = made()
    try:
        sbx.commands.run("true")
        lines = [line.split() for line in sbx.commands.run(STATUS, timeout=60).stdout.splitlines() if line.strip()]
    finally:
        sbx.kill()
    for name, pid, rss, hwm, threads in (line for line in lines if len(line) == 5):
        print(f"FOOTPRINT {name} (pid {pid}): VmRSS {rss} kB, VmHWM {hwm} kB, Threads {threads}")
    if not any(line[0] == "envd" for line in lines):
        sys.exit(f"the guest runs no envd: {lines}")


def inline(samples):
    # A documentation address: what is allowed does not change what the policy costs.
    network = {"deny_out": ["0.0.0.0/0"], "allow_out": ["192.0.2.10"]}
    made()[0].kill()
    spans = {"none": [], "inline": []}
    for _ in range(samples):
        for kind, options in (("none", {}), ("inline", {"network": network})):
            sbx, secs = made(**options)
            spans[kind].append(secs)
            sbx.kill()
    print(f"INLINE an e2b create under no network: {summary(spans['none'])}")
    print(f"INLINE an e2b create denying all but one host: {summary(spans['inline'])}; "
          f"p50 difference {(rank(spans['inline'], 0.5) - rank(spans['none'], 0.5)) * 1000:+.1f} ms")


{"footprint": footprint, "inline": inline}[sys.argv[1]](int(sys.argv[2]))
PY

measured "${dir}/footprint" "envd's footprint" sdk "${drill_run}" "${dir}/sdk-measure.py" footprint "${samples}"

# An inline policy's cost: the bench's population under no network and under a document that denies
# all but one host, and the same create through the facade.
inline_bench() { # <label> <what> [flags...]
  local label="$1" what="$2" out="${dir}/inline-bench-$1.json"
  shift 2
  if ! waited "${dir}/inline-bench-${label}" "${CELL_BENCH_BIN}" --endpoint "${api}" \
      --token-file "${CELL_TENANT_TOKEN_FILE}" --level template --template "${CELL_TENANT_ID}/e2b" \
      --vcpus "${CELL_BENCH_VCPUS}" --mem-mib "${CELL_BENCH_MEM_MIB}" --warmup 1 --samples "${samples}" \
      --output "${out}" "$@"; then
    acc_fail "agentrun-bench's population under ${what} failed: $(tail -3 "${dir}/inline-bench-${label}.err" | tr '\n' ' ')"
    return
  fi
  python3 -I - "${out}" "${what}" <<'PY' > "${dir}/inline-bench-${label}.notes"
import json, sys
population = json.load(open(sys.argv[1])).get("populations", {}).get("create") or {}
print(f"INLINE agentrun-bench, {sys.argv[2]}: p50 {population.get('p50_us', '-')} us, "
      f"p90 {population.get('p90_us', '-')} us, max {population.get('max_us', '-')} us "
      f"over {population.get('count', 0)}")
PY
  notes "${dir}/inline-bench-${label}.notes"
}
inline_bench none "no network" --paired-network false
inline_bench one-host "a policy of one allowed host" \
  --inline-policy '{"allow":{"mode":"rules","rules":[{"transport":"tcp","domains":["example.com"]}]},"deny":[]}'
measured "${dir}/inline" "an inline policy's cost through the facade" \
  sdk "${drill_run}" "${dir}/sdk-measure.py" inline "${samples}"

left="$(live "${drill_run}")"
[[ "${left}" == 0 ]] || acc_note "the drill's measures left ${left} sandboxes; they are ended"
acc_verdict

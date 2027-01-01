#!/usr/bin/env bash
# The registered-template lifecycle on a small managed cell of the drill's own.
#
# The cell: `agentrun-store` (SQLite), `agentrun-api-server`, `agentrun-admin` and two managed nodes,
# node-a and node-b, of three processes each, sharing one directory origin; no Redis,
# no proxy. Two tenants, `acceptance` and `acceptance-other`, quota off, 64 operations admitted and
# 64 sandboxes running. Only node-a starts at first.
#
# In order: registration (versions, content idempotency, deletes, another tenant's view), the hot
# level a name gets from its first registration, the full level (node-b joins and pulls it from the
# origin), a drain, a withdrawal that evicts nothing, a start with its startup snapshot across two
# versions, a template with no start prepared, publication through the control plane (with a node
# that never answers), room, an overlay root of the --oci image published as a layer, a
# publication with its memory, and the size of /dev/shm.
#
# Every step is a PASS or FAIL line of <report>/summary.txt; the last line is the RESULT. A step the
# tree cannot take yet is kept and counted as unported. The exit status is 1 when any step
# failed. A missing precondition ends the run at once.
#
# Deliberately no `set -e`: every assertion counts its failure and the run goes on to its teardown.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 2
# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/managed-template-acceptance.sh --image FILE --mount DIR --tools IMAGE --rootfs IMAGE
         --oci LAYOUT [--firecracker BINARY] [--kernel VMLINUX]
         [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
         [--size SIZE] [--template-size SIZE] [--port-base PORT] [--report-dir DIR] [--no-build]

  --image FILE         scratch filesystem image to create; must not exist
  --mount DIR          where it is mounted; absent or empty, at most 46 bytes
  --tools IMAGE        the tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE       the template's ext4 root in 4096-byte blocks, with python3 ($AGENTRUN_ROOTFS)
  --oci LAYOUT         an OCI layout holding exactly one image with /bin/sh (alpine)
  --firecracker, --kernel   the prepared runtime pair ($AGENTRUN_FIRECRACKER, $AGENTRUN_KERNEL)
  --probe-v4, --probe-v6, --dns-resolver   the nodes' network probes and resolver
  --size SIZE          scratch filesystem size (24G)
  --template-size SIZE the --oci template's writable disk (1G)
  --port-base PORT     API, store, then API, facts and ingress per node, the admin's metrics and
                       each node's range provider (2750 + 1000 x slot; base to base + 11)
EOF
  exit 2
}

image=
mount_dir=
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
oci=
size=24G
template_size=1G
port_base=
report_dir=
build=1

while (($#)); do
  case "$1" in
    --image) image="${2:-}"; shift 2 || usage ;;
    --mount) mount_dir="${2:-}"; shift 2 || usage ;;
    --tools) tools="${2:-}"; shift 2 || usage ;;
    --rootfs) rootfs="${2:-}"; shift 2 || usage ;;
    --oci) oci="${2:-}"; shift 2 || usage ;;
    --firecracker) firecracker="${2:-}"; shift 2 || usage ;;
    --kernel) kernel="${2:-}"; shift 2 || usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || usage ;;
    --size) size="${2:-}"; shift 2 || usage ;;
    --template-size) template_size="${2:-}"; shift 2 || usage ;;
    --port-base) port_base="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --no-build) build=0; shift ;;
    -h | --help) usage ;;
    *) usage ;;
  esac
done

[[ -n "${image}" && -n "${mount_dir}" && -n "${tools}" && -n "${rootfs}" && -n "${oci}" ]] || usage
[[ -n "${firecracker}" && -n "${kernel}" ]] || usage
[[ -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" ]] || usage
(( ${#mount_dir} <= 46 )) || usage
if [[ -n "${port_base}" ]]; then
  [[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 11 < 65536 )) || usage
fi
[[ -n "${size}" && -n "${template_size}" ]] || usage
acc_args_checked

# Two native planes: one a node.
acc_slot_claim 2
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2750)"
(( port_base + 11 < 65536 )) || acc_die "the port base ${port_base} leaves the cell's last port above 65535"
[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/managed-template-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="$(cd "${report_dir}" && pwd)"

api_port="${port_base}"
store_port=$(( port_base + 1 ))
admin_metrics_port=$(( port_base + 8 ))
# Nothing mints an ingress ticket here and no proxy runs; the API server's file still names one.
unused_ingress_port=$(( port_base + 11 ))
node_api_port() { echo $(( port_base + 2 + 3 * $1 )); }
node_fact_port() { echo $(( port_base + 3 + 3 * $1 )); }
node_ingress_port() { echo $(( port_base + 4 + 3 * $1 )); }
range_port() { echo $(( port_base + 9 + $1 )); }
node_stem() { if (( $1 == 0 )); then echo node-a; else echo node-b; fi; }
node_link() { echo "/run/ar-mt-${port_base}-$(( $1 + 1 ))"; }
node_log() { echo "${report_dir}/$(node_stem "$1").log"; }
node_toml() { echo "${config_dir}/$(node_stem "$1").toml"; }
node_run() { echo "${mount_dir}/$(node_stem "$1")/run"; }
node_url() { echo "http://127.0.0.1:$(node_api_port "$1")"; }

bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
secrets="${mount_dir}/secrets"
config_dir="${mount_dir}/config"
certs="${mount_dir}/certs"
work="${mount_dir}/work"
origin_dir="${mount_dir}/origin"
origin_toml="${config_dir}/origin.toml"
origin_id=template-origin
tenant_name=acceptance
other_name=acceptance-other
tenant_token="${secrets}/tenant-token"
other_token="${secrets}/tenant-other-token"
api_url="http://127.0.0.1:${api_port}"
store_url="http://127.0.0.1:${store_port}"
creates_dir="${report_dir}/creates"
ops_dir="${report_dir}/operations"
regs_dir="${report_dir}/registrations"
last="${report_dir}/last.json"

acc_note "managed template: slot ${ACC_SLOT}, port base ${port_base}, report ${report_dir}"

# ---------------------------------------------------------------------------------------------
# What the host must have, and the inputs proved.

acc_require_host curl openssl python3 fuser ss mount ip nft nsenter getent systemctl mkfs.ext4 dumpe2fs truncate tar
# A publication's writable disk is built by a mkfs.ext4 that reads a tar stream itself, which
# e2fsprogs does from 1.47.1 when built with libarchive; an older one fails every publication
# after the guest was frozen. The nodes run the mkfs.ext4 this shell finds.
mkfs_probe="$(mktemp -d "${TMPDIR:-/tmp}/mt-mkfs.XXXXXX")"
mkdir "${mkfs_probe}/tree" && : > "${mkfs_probe}/tree/probe"
tar -C "${mkfs_probe}/tree" -cf "${mkfs_probe}/tree.tar" .
truncate -s 16M "${mkfs_probe}/disk.img"
if ! mkfs.ext4 -q -F -b 4096 -d "${mkfs_probe}/tree.tar" "${mkfs_probe}/disk.img" > "${mkfs_probe}/out" 2>&1; then
  mkfs_said="$(head -c 300 "${mkfs_probe}/out")"
  rm -rf "${mkfs_probe}"
  acc_die "$(command -v mkfs.ext4) ($(mkfs.ext4 -V 2>&1 | head -n 1)) reads no tar stream, so no publication can build its disk: put e2fsprogs 1.47.1 or newer, built with libarchive, first on PATH (${mkfs_said})"
fi
rm -rf "${mkfs_probe}"
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
acc_require_file "--tools" "${tools}"
acc_require_file "--tools manifest" "${tools}.manifest"
grep -qE '^guest_roots=.*overlay' "${tools}.manifest" \
  || acc_die "the tools drive boots no overlay root; build one from this source"
acc_require_file "--rootfs" "${rootfs}"
# The rootfs is registered as a template, whose blocks are 4096 bytes.
rootfs_block="$(dumpe2fs -h "${rootfs}" 2>/dev/null | awk -F: '/^Block size/ { gsub(/ /, "", $2); print $2 }')"
[[ "${rootfs_block:-4096}" == 4096 ]] || acc_die "--rootfs is in ${rootfs_block}-byte blocks; a registered template needs 4096"
(( $(stat -c %s "${rootfs}") % 4096 == 0 )) || acc_die "--rootfs is not a whole number of 4096-byte blocks"
acc_require_file "--oci" "${oci}/index.json"
acc_require_socket_fit "${mount_dir}"
for port in "${api_port}" "${store_port}" "${admin_metrics_port}" "${unused_ingress_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for k in 0 1; do
  for port in "$(node_api_port "$k")" "$(node_fact_port "$k")" "$(node_ingress_port "$k")" "$(range_port "$k")"; do
    acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
  done
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done
if (( build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli -p agentrun-cp-api \
    -p agentrun-cp-store -p agentrun-cp-admin > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
fi
for binary in agentrund agentrun-api-server agentrun-store agentrun-admin agentrun-remote-image agentrun-oci-template; do
  acc_require_file "${binary}" "${bin}/${binary}"
done

# ---------------------------------------------------------------------------------------------
# Helpers: JSON, HTTP, polling. A helper that prints a value records no verdict: a verdict counted
# in a command substitution is lost with its subshell.

jv() { # <file> <dotted path>: one value; a string bare, anything else as JSON; empty when absent
  python3 -I -c '
import json, sys
try:
    value = json.load(open(sys.argv[1]))
except Exception:
    sys.exit(0)
for part in [p for p in sys.argv[2].split(".") if p]:
    try:
        value = value[int(part)] if isinstance(value, list) else value[part]
    except (KeyError, IndexError, ValueError, TypeError):
        sys.exit(0)
print(value if isinstance(value, str) else json.dumps(value))
' "$1" "${2-}"
}

jpy() { # <file> <python expression over d>: its value; a string bare, anything else as JSON
  python3 -I -c '
import json, sys
try:
    d = json.load(open(sys.argv[1]))
except Exception:
    d = None
try:
    v = eval(sys.argv[2], {"d": d})
except Exception:
    v = ""
print(v if isinstance(v, str) else json.dumps(v))
' "$1" "$2"
}

http() { # <out> <method> <url> <token-file|-> [body|@file] [key]: one request; prints the status
  local out="$1" method="$2" url="$3" token="$4" body="${5-}" key="${6-}"
  local -a args=(-sS -o "${out}" -w '%{http_code}' -X "${method}" --max-time 300)
  [[ "${token}" != - ]] && args+=(-H "Authorization: Bearer $(cat "${token}")")
  [[ -n "${body}" ]] && args+=(-H 'content-type: application/json' --data-binary "${body}")
  # AgentRun's API asks an Idempotency-Key of a deletion and of a distribution asked or withdrawn;
  # every non-GET carries one, and a resend under the same key answers the first operation.
  [[ "${method}" != GET ]] && args+=(-H "Idempotency-Key: ${key:-mt-$(acc_uuid_v7)}")
  : > "${out}"
  curl "${args[@]}" "${url}" 2>> "${report_dir}/curl.log" || true
}

st=""
call() { # <token-file> <method> <path> [body] [key]: one API call; the status in ${st}, the answer in ${last}
  st="$(http "${last}" "$2" "${api_url}$3" "$1" "${4-}" "${5-}")"
}

mc_until() { # <secs> <command...>: retries each second until the command succeeds
  local secs="$1" deadline
  shift
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    "$@" && return 0
    (( $(acc_now_ms) >= deadline )) && return 1
    sleep 1
  done
}

check() { # <description> <command...>: a step that passes when the command succeeds
  local description="$1"
  shift
  if "$@"; then acc_pass "${description}"; else acc_fail "${description}"; fi
}

status_is() { # <description> <expected status code> <actual>: one exact code, never a choice of codes
  # Returns non-zero on any other code, so a step that cannot go on past a refusal stops there.
  if [[ ! "$2" =~ ^[0-9]{3}$ ]]; then
    acc_fail "$1: a status check names one code, not ${2}"
    return 1
  fi
  if [[ "$3" == "$2" ]]; then
    acc_pass "$1 ($3)"
  else
    acc_fail "$1: expected $2, got $3: $(head -c 300 "${last}" 2>/dev/null)"
    return 1
  fi
}

state_in() { # <description> <states, separated by |> <actual>: a state among those named
  if [[ "$3" =~ ^($2)$ ]]; then
    acc_pass "$1 ($3)"
  else
    acc_fail "$1: expected one of $2, got $3"
  fi
}

metric_value() { # <exposition file> <family> [label=value]: the sum of the family's samples, of those with the label; empty when absent
  python3 -I -c '
import re, sys
total, seen = 0.0, False
want = sys.argv[3].partition("=") if len(sys.argv) > 3 and sys.argv[3] else None
try:
    lines = open(sys.argv[1]).read().splitlines()
except OSError:
    lines = []
for line in lines:
    m = re.match(r"^([a-zA-Z_:][a-zA-Z0-9_:]*)(\{[^}]*\})?\s+(\S+)", line)
    if line.startswith("#") or not m or m.group(1) != sys.argv[2]:
        continue
    if want and (want[0], want[2]) not in re.findall(r"(\w+)=\"([^\"]*)\"", m.group(2) or ""):
        continue
    try:
        total += float(m.group(3))
        seen = True
    except ValueError:
        pass
print((int(total) if total == int(total) else total) if seen else "")
' "$1" "$2" "${3:-}"
}

remote_metric() { # <index> <family> [label=value]: the family on the node's remote process
  local out="${work}/remote-metrics-$1.$BASHPID.prom"
  curl -sS --max-time 10 "$(acc_metrics_url "$(node_toml "$1")" remote)/metrics" > "${out}" 2>/dev/null
  metric_value "${out}" "$2" "${3:-}"
  rm -f "${out}"
}

toml_str() { printf '"%s"' "$1"; }

# ---------------------------------------------------------------------------------------------
# Templates, sandboxes and operations, as the public API spells them.

tref() { # <name>[:N]: a template's reference; a pinned version is owner/name@N, so name:N is rewritten
  local name="${1%%:*}" pin=""
  [[ "$1" == *:* ]] && pin="@${1##*:}"
  printf '%s/%s%s\n' "${tenant_id}" "${name}" "${pin}"
}

boot_body() { # <ref> [mem_mib]
  printf '{"source":{"kind":"boot","template":"%s"%s}}' "$1" "${2:+,\"mem_mib\":$2}"
}

restore_body() { # <ref>: a restore of the template's startup snapshot
  printf '{"source":{"kind":"restore","from":{"kind":"startup"},"template":"%s"}}' "$1"
}

app_start() { # <cwd> [members, comma-led]: a python3 web server on the guest's loopback, ready once it answers
  printf '{"argv":["/usr/bin/python3","-m","http.server","8080","--bind","127.0.0.1","--directory","/tmp"],"env":{},"cwd":"%s","user":"nobody","readiness":{"probe":{"kind":"http","port":8080,"path":"/"},"period_ms":200,"timeout_secs":30}%s}' \
    "$1" "${2-}"
}

with_start() { # <registration> <start JSON> <out>: the registration body with a start
  python3 -I -c '
import json, sys
body = json.load(open(sys.argv[1]))
body["start"] = json.loads(sys.argv[2])
json.dump(body, open(sys.argv[3], "w"))
' "$1" "$2" "$3"
}

register() { # <name> <body file> [token]: PUT the registration; ${st}, ${last}
  call "${3:-${tenant_token}}" PUT "/v1/templates/${tenant_id}/$1" "@$2"
}

sid=""
create() { # <body> [token]: one create; ${st}, ${last}, the sandbox in ${sid}; every answer kept
  # A retryable 503 `internal` is a dependency's passing fault (the store of a loaded host that
  # did not answer in time), never a refusal a step asks for: the same create is asked again
  # under its key, as a client would, and every such ask is noted.
  local key try wait
  key="mt-$(acc_uuid_v7)"
  for (( try = 1; try <= 6; try++ )); do
    call "${2:-${tenant_token}}" POST /v1/sandboxes "$1" "${key}"
    cp "${last}" "${creates_dir}/$(acc_uuid_v7).json"
    [[ "${st}" == 503 && "$(jv "${last}" code)" == internal && "$(jv "${last}" retryable)" == true ]] || break
    (( try < 6 )) || break
    wait="$(jv "${last}" retry_after_ms)"
    [[ "${wait}" =~ ^[0-9]+$ ]] || wait=3000
    (( wait > 15000 )) && wait=15000
    acc_note "a create answered a retryable 503 internal ($(jv "${last}" message | head -c 160)); asked again (ask ${try})"
    sleep "$(( (wait + 999) / 1000 ))"
  done
  sid="$(jv "${last}" sandbox_id)"
}

end_sandbox() { # <id>: a sandbox no later step reads is ended at once, so the node holds no more guests than it must
  [[ -n "${1:-}" ]] || return 0
  local status
  status="$(http "${work}/end.json" DELETE "${api_url}/v1/sandboxes/$1" "${tenant_token}")"
  # A kill answers 200; a sandbox left behind holds a guest every later step pays for.
  [[ "${status}" == 200 ]] || acc_note "the kill of $1 answered ${status}: $(head -c 200 "${work}/end.json")"
}

sandbox_state() { # <id>
  local out="${work}/state.$BASHPID.json"
  http "${out}" GET "${api_url}/v1/sandboxes/$1" "${tenant_token}" > /dev/null
  jv "${out}" state
  rm -f "${out}"
}

node_ids=()
node_uids=()
owner_index() { # <id>: the index of the node that owns a sandbox: the store's anchor, else its data-plane address
  local out="${work}/owner.$BASHPID.json" endpoint owner port="" k
  http "${out}" GET "${store_url}/internal/v1/anchors/$1" "${secrets}/store-token" > /dev/null
  owner="$(jv "${out}" owner.node_id)"
  for k in 0 1; do
    [[ -n "${owner}" && "${node_ids[k]:-}" == "${owner}" ]] && { rm -f "${out}"; echo "$k"; return 0; }
  done
  http "${out}" GET "${api_url}/v1/sandboxes/$1" "${tenant_token}" > /dev/null
  endpoint="$(jv "${out}" data_plane.endpoint)"
  rm -f "${out}"
  [[ "${endpoint}" =~ :([0-9]+)(/|$) ]] && port="${BASH_REMATCH[1]}"
  for k in 0 1; do
    [[ "$(node_ingress_port "$k")" == "${port}" ]] && { echo "$k"; return 0; }
  done
  return 1
}

guest() { # <id> <shell command>: run as root through the owner's ingress with a ticket the API server mints
  local id="$1" out="${work}/connect.$BASHPID.json" ticket k
  http "${out}" POST "${api_url}/v1/sandboxes/${id}/connect" "${tenant_token}" > /dev/null
  ticket="$(jv "${out}" ticket)"
  rm -f "${out}"
  if [[ -z "${ticket}" ]]; then
    echo "no connect ticket for ${id}" >> "${report_dir}/guest.log"
    return 97
  fi
  if ! k="$(owner_index "${id}")"; then
    echo "no owner node of ${id}" >> "${report_dir}/guest.log"
    return 98
  fi
  python3 -I scripts/agent-exec.py --sandbox "${id}" --ingress "127.0.0.1:$(node_ingress_port "${k}")" \
    --ticket "${ticket}" --timeout 120 -- /bin/sh -c "$2" 2>> "${report_dir}/guest.log"
}

app_cwd() { # <id>: the working directory of the template's application, as the guest's /proc says
  # The pattern is anchored at the program, so neither this shell nor its children match it.
  guest "$1" 'for p in /proc/[0-9]*; do c=$(tr "\0" " " < "$p/cmdline" 2>/dev/null); case "$c" in "/usr/bin/python3 -m http.server"*) readlink "$p/cwd" ;; esac; done' \
    | head -n 1
}

shm_kib() { # <id>: the size of the guest's /dev/shm in KiB, as its mount states it
  local row
  row="$(guest "$1" 'grep " /dev/shm " /proc/mounts' | tail -n 1)"
  [[ "${row}" =~ size=([0-9]+)k ]] && echo "${BASH_REMATCH[1]}"
}

holders() { # <name> <any|level>: how many nodes its distribution says hold it. A tenant reads no node's name.
  local out="${work}/distribution.$BASHPID.json" of='True'
  http "${out}" GET "${api_url}/v1/templates/${tenant_id}/$1/distribution" "${tenant_token}" > /dev/null
  # A node that holds any level holds the manifest.
  [[ "$2" == any ]] || of="h[\"level\"] == \"$2\""
  jpy "${out}" "max([h[\"nodes\"] for h in d[\"holders\"] if ${of}], default=0)"
  rm -f "${out}"
}

holds() { # <name> <any|level> <count>: so many nodes hold it at that level
  local have
  have="$(holders "$1" "$2")"
  [[ "${have}" =~ ^[0-9]+$ ]] && (( have >= $3 ))
}

pulled() { # <index> <name> [level]: the node's pull of the template's latest version ended with the node holding it
  local manifest
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/$2"
  manifest="$(jv "${last}" manifest_digest)"
  [[ -n "$(acc_log_plain "$(node_log "$1")" 2>/dev/null | grep -F "a pushed template's pull ended" \
    | grep -F "manifest=${manifest:-none} level=${3:-}" | grep 'end=Held')" ]]
}

op_state=""
wait_operation() { # <operation id> <secs>: until it ends; its last state in ${op_state}, the answer in operations/
  local id="$1" secs="$2" out="${ops_dir}/$1.json" deadline
  deadline=$(( $(acc_now_ms) + secs * 1000 ))
  while :; do
    http "${out}" GET "${api_url}/v1/operations/${id}" "${tenant_token}" > /dev/null
    op_state="$(jv "${out}" state)"
    case "${op_state}" in succeeded | failed | cancelled) return 0 ;; esac
    (( $(acc_now_ms) >= deadline )) && return 1
    sleep 2
  done
}

prepared=""
prepare() { # <label> <name> <body>: a startup build followed to its end; the snapshot in ${prepared}
  local label="$1" name="$2" body="$3" try op file
  prepared=""
  for (( try = 1; try <= 5; try++ )); do
    call "${tenant_token}" POST "/v1/templates/${tenant_id}/${name}/startup" "${body}"
    if [[ "${st}" != 202 && "$(jv "${last}" retryable)" == true ]] && (( try < 5 )); then
      acc_note "${label}: the startup build was refused as retryable (${st} $(jv "${last}" code)); asked again"
      sleep 3
      continue
    fi
    op="$(jv "${last}" operation_id)"
    if [[ "${st}" != 202 || -z "${op}" ]]; then
      acc_fail "${label}: the startup build answered ${st}, not 202 with an operation: $(head -c 300 "${last}")"
      return 1
    fi
    wait_operation "${op}" 900
    file="${ops_dir}/${op}.json"
    if [[ "${op_state}" == succeeded ]]; then
      prepared="$(jv "${file}" resource.id)"
      acc_pass "${label}: the startup build answered 202 and succeeded (ask ${try}, ${prepared})"
      return 0
    fi
    # A node that drains is still placeable in the API server's view until its facts say
    # otherwise, and refuses the build so: a build that failed as retryable is asked again.
    if [[ "${op_state}" == failed && "$(jv "${file}" error.retryable)" == true ]] && (( try < 5 )); then
      acc_note "${label}: the build failed as retryable ($(jv "${file}" error.code)); asked again"
      sleep 3
      continue
    fi
    acc_fail "${label}: the startup build ended ${op_state:-unanswered}: $(jv "${file}" error)"
    return 1
  done
}

pub_op=""
publish() { # <sandbox> <body> [key]: POST :template; ${st}, ${last}, the operation in ${pub_op}
  call "${tenant_token}" POST "/v1/sandboxes/$1:template" "$2" "${3-}"
  pub_op="$(jv "${last}" operation_id)"
}

published() { # <label> <sandbox> <body>: a publication followed to its end; status 0 when it succeeded
  local label="$1"
  publish "$2" "$3"
  if [[ "${st}" != 202 || -z "${pub_op}" ]]; then
    acc_fail "${label}: the publication answered ${st}, not 202 with an operation: $(head -c 300 "${last}")"
    return 1
  fi
  wait_operation "${pub_op}" 900
  if [[ "${op_state}" == succeeded ]]; then
    acc_pass "${label}: published (202, then succeeded)"
    return 0
  fi
  acc_fail "${label}: the publication ended ${op_state:-unanswered}: $(jv "${ops_dir}/${pub_op}.json" error)"
  return 1
}

images_of() { # <name> <layers|disk>: the digests of the layers of a template's latest version, base first, or
              # the digest of its root's own disk
  local record="${report_dir}/$1-version.json" read='" ".join(l["digest"] for l in d["layers"])' out
  [[ "$2" == disk ]] && read='d["disk_digest"]'
  http "${record}" GET "${api_url}/v1/templates/${tenant_id}/$1" "${tenant_token}" > /dev/null
  out="$(jpy "${record}" "${read}" 2> /dev/null)"
  printf '%s\n' "${out:-no $2 in the record of $1}"
}

operation_names() { # <field>: what the ended publication ${pub_op} made, by its result
  jv "${ops_dir}/${pub_op}.json" "result.template.$1"
}

one_layer_more() { # <name> <source>: the version's layers are those of its source and one over them
  local next kept
  next="$(images_of "$1" layers)"
  kept="$(images_of "$2" layers)"
  if [[ "${next}" == "${kept} sha256:"* && "${next#"${kept} "}" != *" "* ]]; then
    acc_pass "the version keeps its source's layer and adds one"
  else
    acc_fail "the version keeps its source's layer and adds one: it has ${next}, its source ${kept}"
  fi
}

captured() { # <label> <name> <source>: the version's one checkpoint is what the publication captured of its
             # source, a sandbox of the template <source>, over that template's own images
  local record="${report_dir}/$2-registration.json"
  http "${record}" GET "${store_url}/internal/v1/templates/${tenant_id}/$2?reader=${tenant_id}" "${secrets}/store-token" > /dev/null
  acc_expect "$1: the snapshot is the capture, made from its source" "$(operation_names startup_artifact_id) source" \
    "$(jpy "${record}" '"%s %s" % (d["startups"][0]["artifact_id"], d["startups"][0]["producer"])')"
  acc_expect "$1: the version keeps its source's layers" "$(images_of "$3" layers)" "$(images_of "$2" layers)"
  acc_expect "$1: and its disk stands on its source's" "$(images_of "$3" disk)" "$(images_of "$2" disk)"
}

upload() { # <label> <out>: the overlay root acc_overlay_root last made, uploaded to the cell's origin;
           # the tool's printed registration body into <out>
  "${bin}/agentrun-remote-image" publish --dir "${ACC_OVERLAY_OBJECTS}" --origin "${origin_toml}" \
    --manifest "$(basename "${ACC_OVERLAY_MANIFEST}")" --backend firecracker > "$2" 2> "${report_dir}/upload-$1.log"
}

stopped_pids=()
process_pid() { # <name>: the pid acc_start recorded for a process of this run, while it runs
  local pid ticks
  [[ -f "${ACC_RUN_DIR}/$1.pid" ]] || return 1
  read -r pid ticks < "${ACC_RUN_DIR}/$1.pid" || return 1
  : "${ticks}"
  [[ "${pid}" =~ ^[0-9]+$ ]] && acc_alive "$1" && echo "${pid}"
}
hold_process() { # <name>: SIGSTOP, remembered so the teardown lets it go
  local pid
  pid="$(process_pid "$1")" || return 1
  kill -STOP "${pid}" && stopped_pids+=("${pid}")
}
release_process() { # <name>: SIGCONT
  local pid p
  local -a kept=()
  pid="$(process_pid "$1")" || return 1
  kill -CONT "${pid}" || return 1
  for p in ${stopped_pids[@]+"${stopped_pids[@]}"}; do
    [[ "${p}" == "${pid}" ]] || kept+=("${p}")
  done
  stopped_pids=(${kept[@]+"${kept[@]}"})
}
node_live() { # <index>: the node's control API answers /livez
  [[ "$(curl -s -o /dev/null -w '%{http_code}' --max-time 5 "$(node_url "$1")/livez" 2>/dev/null)" == 200 ]]
}

# ---------------------------------------------------------------------------------------------
# The cell's files: secrets, certificates, the origin, each node's file, the API server's file.

make_secrets() {
  mkdir -p "${secrets}" "${config_dir}" "${certs}" "${work}" "${mount_dir}/metrics" "${mount_dir}/store"
  chmod 0700 "${secrets}"
  local name k
  # One secret is one identity: the store's four callers, each node's identity and control.
  for name in store-token store-admin-token store-collector-token store-scraper-token metrics-scraper-token \
    admin-token tenant-token tenant-other-token data-plane-service-token warm-controller-token \
    migrator-token ingress-forwarding-key; do
    acc_secret "${secrets}/${name}"
  done
  for k in 0 1; do
    acc_secret "${secrets}/$(node_stem "$k")-identity-token"
    acc_secret "${secrets}/$(node_stem "$k")-control-token"
  done
  # The one ticket key: the API server signs with its seed, each node verifies with its public key.
  acc_ed25519 "${secrets}/ticket-1" || acc_die "cannot make the ticket key"
}

write_node_control_tokens() { # a "<node id>=<token>" line for each node, for the admin worker
  local k
  for k in 0 1; do
    printf '%s=%s\n' "${node_ids[k]}" "$(cat "${secrets}/$(node_stem "$k")-control-token")"
  done > "${secrets}/node-control-tokens"
  chmod 0600 "${secrets}/node-control-tokens"
}

make_certificates() {
  # The placement channel has no cleartext form: the API server dials each node's fact listener
  # over mutual TLS and the admin worker reads the fact streams over it.
  scripts/tls-certs.sh "${certs}" api-server admin node-a node-b > "${report_dir}/tls-certs.log" 2>&1 \
    || acc_die "scripts/tls-certs.sh failed: $(tail -n 3 "${report_dir}/tls-certs.log" | tr '\n' ' ')"
  acc_require_file "the cell's CA" "${certs}/ca.crt"
}

make_origin_config() {
  mkdir -p "${origin_dir}"
  printf 'kind = "filesystem"\nid = "%s"\nroot = "%s"\n' "${origin_id}" "${origin_dir}" > "${origin_toml}"
}

node_config() { # <index>: the node's file, from the shipped example by editing keys
  local k="$1" stem toml link run data
  stem="$(node_stem "$k")"
  toml="$(node_toml "$k")"
  link="$(node_link "$k")"
  run="$(node_run "$k")"
  data="${mount_dir}/${stem}/data"
  mkdir -p "${data}" "${run}"
  # A short name for the data directory: a guest's sockets live under it, and a unix socket path
  # holds 107 bytes.
  ln -sfn "${data}" "${link}"
  cp deploy/agentrund.example.toml "${toml}"
  acc_node_dirs "${toml}" "${link}"
  acc_toml_set "${toml}" node run_dir "$(toml_str "${run}")"
  acc_slot_node "${toml}" "template-${stem}"
  node_ids[k]="$(acc_toml_get "${toml}" node node_id "")"
  [[ -n "${node_ids[k]}" ]] || acc_die "the node file ${toml} names no node id"
  node_uids[k]="$(acc_uuid_v7)"
  acc_toml_set "${toml}" node instance_uid "$(toml_str "${node_uids[k]}")"
  acc_toml_set "${toml}" node managed true
  acc_toml_set "${toml}" node control_plane_url "$(toml_str "${api_url}")"
  acc_toml_set "${toml}" node node_token_file "$(toml_str "${secrets}/${stem}-identity-token")"
  acc_toml_set "${toml}" node fact_listen "$(toml_str "127.0.0.1:$(node_fact_port "$k")")"
  acc_toml_set "${toml}" node fact_advertise "$(toml_str "127.0.0.1:$(node_fact_port "$k")")"
  acc_toml_set "${toml}" node fact_transport '"tls"'
  acc_toml_set "${toml}" node placement_domain '"cell-1"'
  acc_toml_set "${toml}" api listen "$(toml_str "127.0.0.1:$(node_api_port "$k")")"
  acc_toml_set "${toml}" api advertise "$(toml_str "127.0.0.1:$(node_api_port "$k")")"
  acc_toml_set "${toml}" api transport '"loopback-cleartext"'
  acc_toml_set "${toml}" tls cert_file "$(toml_str "${certs}/${stem}.crt")"
  acc_toml_set "${toml}" tls key_file "$(toml_str "${certs}/${stem}.key")"
  acc_toml_set "${toml}" tls ca_file "$(toml_str "${certs}/ca.crt")"
  acc_toml_set "${toml}" diagnostics drain_period_secs 2
  acc_toml_set "${toml}" vmm.firecracker binary "$(toml_str "${firecracker}")"
  acc_toml_set "${toml}" vmm.firecracker kernel "$(toml_str "${kernel}")"
  acc_toml_set "${toml}" vmm tools_drive "$(toml_str "$(readlink -f "${ACC_TOOLS}")")"
  acc_toml_set "${toml}" artifact_storage root "$(toml_str "${mount_dir}/${stem}/artifacts")"
  acc_toml_drop "${toml}" template.artifacts
  acc_toml_set "${toml}" network deny_always_file "$(toml_str "${config_dir}/deny.always")"
  acc_toml_set "${toml}" network internal_allow_file "$(toml_str "${config_dir}/internal-allow.list")"
  # The example names a production host's disk volumes: this node measures its scratch alone.
  acc_toml_drop "${toml}" capacity.disk.volumes
  acc_toml_set "${toml}" capacity.disk node_reserve_mib 0
  acc_toml_set "${toml}" network.ingress listen "$(toml_str "127.0.0.1:$(node_ingress_port "$k")")"
  acc_toml_set "${toml}" network.ingress advertise "$(toml_str "127.0.0.1:$(node_ingress_port "$k")")"
  acc_toml_set "${toml}" network.ingress forwarded_metadata_key_file "$(toml_str "${secrets}/ingress-forwarding-key")"
  acc_toml_set "${toml}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${toml}" network.ingress.tls
  acc_toml_set "${toml}" network.native dns_resolver "$(toml_str "${dns_resolver}")"
  acc_toml_set "${toml}" network.audit file "$(toml_str "${run}/net/egress-audit.jsonl")"
  acc_native_plane "${toml}" "${k}"
  # The network process's account is named before any process starts.
  acc_net_unit_prepare "${toml}" "${k}"
  acc_toml_set "${toml}" network.probes ipv4_endpoint "$(toml_str "${probe_v4}")"
  acc_toml_set "${toml}" network.probes ipv6_endpoint "$(toml_str "${probe_v6}")"
  acc_toml_set "${toml}" auth admin_token_file "$(toml_str "${secrets}/admin-token")"
  acc_toml_set "${toml}" auth control_token_file "$(toml_str "${secrets}/${stem}-control-token")"
  # A managed node signs no ticket: the API server signs every one, the node only verifies.
  acc_toml_drop "${toml}" auth.ticket_seed_file
  acc_toml_drop "${toml}" auth.ticket_kid
  acc_toml_drop "${toml}" auth.ticket_keys
  acc_toml_drop "${toml}" auth.tenants
  printf '\n[[auth.ticket_keys]]\nkid = "ticket-1"\npublic_key_file = "%s"\n' "${secrets}/ticket-1-pub" >> "${toml}"
  acc_toml_set "${toml}" remote_block sparse_cache_dir "$(toml_str "${link}/sparse-chunks")"
  acc_toml_set "${toml}" remote_block.range_provider bind_addr "$(toml_str "127.0.0.1:$(range_port "$k")")"
  # A managed node reads a registered template's objects from its origin.
  acc_toml_drop "${toml}" artifact_storage.origin
  { printf '\n[artifact_storage.origin]\n'; cat "${origin_toml}"; } >> "${toml}"
  acc_toml_drop "${toml}" mounts
  acc_toml_set "${toml}" hydration dirs "[$(toml_str "${link}/hydrated")]"
  # Last, so the overlay root joins the [remote_block] table already there. A managed node
  # requires a template of its own; both declare the one root, which is built once.
  if (( k == 0 )); then
    acc_overlay_template "${toml}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
      || acc_die "the node's own template did not become an overlay root"
  else
    acc_overlay_tables "${toml}" acceptance || acc_die "the node's own template is not declared in ${toml}"
  fi
  acc_toml_valid "${toml}" || acc_die "${toml} does not parse"
  "${bin}/agentrund" --config "${toml}" --check > "${report_dir}/check-${stem}.log" 2>&1 \
    || acc_die "agentrund refuses ${toml}: $(tail -n 2 "${report_dir}/check-${stem}.log" | tr '\n' ' ')"
}

tenant_table() { # <name> <token file>: quota off; this drill makes more creates than a cell drill and measures no admission
  printf '\n[[tenants]]\nname = "%s"\nauth_epoch = 1\nrevoked = false\ntoken_file = "%s"\n' "$1" "$2"
  printf 'quota_mode = "off"\nquota_limit = 0\nquota_margin = 0\nredis_degrade = "fail_closed"\n'
  printf 'local_bucket_capacity = 10\nlocal_refill_per_second = 1.0\narchive_target = "object_storage"\n'
  printf 'scheduling_weight = 1\nmax_queued_operations = 64\nmax_admitted_operations = 64\nmax_running_sandboxes = 64\n'
}

write_api_config() {
  local f="${config_dir}/api-server.toml" k
  cp deploy/api-server.example.toml "${f}"
  acc_api_network "${f}"
  acc_toml_set "${f}" api listen "$(toml_str "127.0.0.1:${api_port}")"
  acc_toml_set "${f}" api transport '"loopback-cleartext"'
  # The shipped file asks a platform caller for a certificate, which no cleartext call has.
  acc_toml_set "${f}" api platform_certificates '"optional"'
  acc_toml_set "${f}" tls certificate_file "$(toml_str "${certs}/api-server.crt")"
  acc_toml_set "${f}" tls key_file "$(toml_str "${certs}/api-server.key")"
  acc_toml_set "${f}" tls ca_file "$(toml_str "${certs}/ca.crt")"
  acc_toml_set "${f}" api_server replica_id '"agentrun-api-server-1"'
  acc_toml_set "${f}" api_server public_endpoint "$(toml_str "${api_url}")"
  acc_toml_set "${f}" api_server ingress_endpoint "$(toml_str "http://127.0.0.1:${unused_ingress_port}")"
  # The smallest shape every step boots at; the startup builds name theirs.
  acc_toml_set "${f}" api_server default_vcpus 1
  acc_toml_set "${f}" api_server default_mem_mib 512
  acc_toml_set "${f}" api_server boot_snapshot_file "$(toml_str "${mount_dir}/api-boot.json")"
  acc_toml_set "${f}" api_server ticket_ttl_secs 1800
  acc_toml_set "${f}" placement domain '"cell-1"'
  acc_toml_set "${f}" store url "$(toml_str "${store_url}")"
  acc_toml_set "${f}" store token_file "$(toml_str "${secrets}/store-token")"
  acc_toml_drop "${f}" redis
  acc_toml_set "${f}" ticket signing_key_id '"ticket-1"'
  acc_toml_set "${f}" ticket signing_seed_file "$(toml_str "${secrets}/ticket-1-seed")"
  acc_toml_set "${f}" data_plane token_file "$(toml_str "${secrets}/data-plane-service-token")"
  acc_toml_set "${f}" warm_controller token_file "$(toml_str "${secrets}/warm-controller-token")"
  acc_toml_set "${f}" metrics_scraper token_file "$(toml_str "${secrets}/metrics-scraper-token")"
  acc_toml_set "${f}" metrics exit_file "$(toml_str "${mount_dir}/metrics/agentrun-api-server.prom")"
  acc_toml_drop "${f}" operator
  acc_toml_set "${f}" migration token_file "$(toml_str "${secrets}/migrator-token")"
  acc_toml_drop "${f}" e2b
  acc_toml_drop "${f}" tenants
  acc_toml_drop "${f}" nodes
  {
    tenant_table "${tenant_name}" "${tenant_token}"
    tenant_table "${other_name}" "${other_token}"
    for k in 0 1; do
      printf '\n[[nodes]]\nnode_id = "%s"\ninstance_uid = "%s"\nidentity_token_file = "%s"\ncontrol_token_file = "%s"\n' \
        "${node_ids[k]}" "${node_uids[k]}" "${secrets}/$(node_stem "$k")-identity-token" \
        "${secrets}/$(node_stem "$k")-control-token"
    done
  } >> "${f}"
  acc_toml_valid "${f}" || acc_die "${f} does not parse"
  "${bin}/agentrun-api-server" --config "${f}" --check > "${report_dir}/check-api-server.log" 2>&1 \
    || acc_die "agentrun-api-server refuses ${f}: $(tail -n 2 "${report_dir}/check-api-server.log" | tr '\n' ' ')"
}

# ---------------------------------------------------------------------------------------------
# Starting and stopping the cell's processes.

start_store() {
  local -a args=(--listen "127.0.0.1:${store_port}"
    --api-server-token-file "${secrets}/store-token"
    --admin-worker-token-file "${secrets}/store-admin-token"
    --collector-token-file "${secrets}/store-collector-token"
    --scraper-token-file "${secrets}/store-scraper-token"
    --metrics-exit-file "${mount_dir}/metrics/agentrun-store.prom"
    --backend sqlite --sqlite-path "${mount_dir}/store/store.sqlite")
  "${bin}/agentrun-store" "${args[@]}" --check > "${report_dir}/check-store.log" 2>&1 \
    || acc_die "agentrun-store refuses its flags: $(tail -n 2 "${report_dir}/check-store.log" | tr '\n' ' ')"
  acc_start store "${report_dir}/store.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrun-store" "${args[@]}"
  acc_wait_port "${store_port}" store 120 || acc_die "the store did not listen"
  mc_until 60 store_healthy || acc_die "the store does not answer /healthz"
}
store_healthy() { [[ "$(http "${work}/healthz.json" GET "${store_url}/healthz" -)" == 200 ]]; }

start_api() {
  acc_start api-server "${report_dir}/api-server.log" env RUST_LOG=agentrun=info,agentrun_cp_api::migration=debug,warn \
    "${bin}/agentrun-api-server" --config "${config_dir}/api-server.toml"
  acc_wait_port "${api_port}" api-server 120 \
    || acc_die "the API server did not listen: $(tail -n 3 "${report_dir}/api-server.log" | tr '\n' ' ')"
}
# An API server is ready once one live node is admitted, so after node-a runs.
api_ready() {
  acc_wait_ready "${api_port}" api-server 120 \
    || acc_die "the API server is not ready: $(tail -n 3 "${report_dir}/api-server.log" | tr '\n' ' ')"
}

start_admin() {
  local -a args=(--worker-id admin-1 --cell-id cell-1 --store-url "${store_url}" --interval-secs 5
    --metrics-exit-file "${mount_dir}/metrics/agentrun-admin.prom" --api-server-url "${api_url}"
    --metrics-listen "127.0.0.1:${admin_metrics_port}"
    --tls-cert "${certs}/admin.crt" --tls-key "${certs}/admin.key" --tls-ca "${certs}/ca.crt"
    --store-token-file "${secrets}/store-admin-token"
    --node-control-token-file "${secrets}/node-control-tokens"
    --warm-controller-token-file "${secrets}/warm-controller-token"
    --migrator-token-file "${secrets}/migrator-token")
  write_node_control_tokens
  "${bin}/agentrun-admin" "${args[@]}" --check=full > "${report_dir}/check-admin.log" 2>&1 \
    || acc_die "agentrun-admin refuses its settings: $(tail -n 2 "${report_dir}/check-admin.log" | tr '\n' ' ')"
  acc_start admin "${report_dir}/admin.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrun-admin" "${args[@]}"
  acc_wait_port "${admin_metrics_port}" admin 60 \
    || acc_die "agentrun-admin did not listen: $(tail -n 3 "${report_dir}/admin.log" | tr '\n' ' ')"
}

start_node() { # <index>: remote, network, control: a node is three processes
  local k="$1" stem toml
  stem="$(node_stem "$k")"
  toml="$(node_toml "$k")"
  # Only the control process's log is named node*: a cleanup that runs after this script reads those.
  acc_start_remote "${stem}" "${report_dir}/remote-${stem}.log" "${bin}/agentrund" "${toml}"
  acc_wait_remote "$(node_run "$k")" "${stem}-remote" 120 \
    || acc_die "${stem}'s remote process is not serving: $(tail -n 3 "${report_dir}/remote-${stem}.log" | tr '\n' ' ')"
  acc_start_net "${stem}" "${report_dir}/net-${stem}.log" "${bin}/agentrund" "${toml}" "$k"
  acc_wait_net "$(node_run "$k")" "${stem}-net" 60 \
    || acc_die "${stem}'s network process did not bind: $(tail -n 3 "${report_dir}/net-${stem}.log" | tr '\n' ' ')"
  acc_start_node "${stem}" "$(node_log "$k")" env RUST_LOG=agentrun=info,warn "${bin}/agentrund" --config "${toml}"
  acc_wait_port "$(node_api_port "$k")" "${stem}" 240 \
    || acc_die "${stem} did not listen: $(tail -n 3 "$(node_log "$k")" | tr '\n' ' ')"
  acc_wait_ready "$(node_api_port "$k")" "${stem}" 240 \
    || acc_die "${stem} is not ready: $(tail -n 3 "$(node_log "$k")" | tr '\n' ' ')"
}

stop_net() { # <index>
  local stem
  stem="$(node_stem "$1")"
  if [[ "${ACC_NET_UNIT:-0}" == 1 ]]; then acc_stop_net_unit "${stem}-net"; else acc_stop_checked "${stem}-net"; fi
}

check_exit_snapshots() {
  local dir="${mount_dir}/metrics" k
  acc_check_exit_snapshot admin agentrun-admin "${dir}/agentrun-admin.prom" "${report_dir}" agentrun_admin_rounds_total
  acc_check_exit_snapshot api-server agentrun-api-server "${dir}/agentrun-api-server.prom" "${report_dir}" \
    agentrun_api_owner_resolutions_total
  acc_check_exit_snapshot store agentrun-store "${dir}/agentrun-store.prom" "${report_dir}" \
    agentrun_control_store_calls_total
  for k in 0 1; do
    acc_check_exit_snapshot "$(node_stem "$k")" "${node_ids[k]:-$(node_stem "$k")}'s control process" \
      "$(node_run "$k")/metrics/exit.prom" "${report_dir}" agentrun_lane_limit
  done
}

# The teardown: the order is the cell's.
teardown_done=0
teardown() {
  (( teardown_done )) && return
  teardown_done=1
  local k pid unported
  # A process the drill stopped is let go first, or it could not hear its stop.
  for pid in ${stopped_pids[@]+"${stopped_pids[@]}"}; do
    kill -CONT "${pid}" 2>/dev/null
  done
  acc_exit_mark admin api-server store "$(node_stem 0)" "$(node_stem 1)"
  for k in 0 1; do
    acc_stop_checked "$(node_stem "$k")"
    stop_net "$k"
  done
  acc_stop_checked admin
  acc_stop_checked api-server
  acc_stop_checked store
  check_exit_snapshots
  acc_kill_on_scratch "${firecracker}"
  for k in 0 1; do
    acc_close_backings "$(node_run "$k")"
    acc_stop_checked "$(node_stem "$k")-remote"
  done
  [[ -d "${config_dir}" ]] && cp -r "${config_dir}" "${report_dir}/" 2>/dev/null
  [[ -d "${mount_dir}/metrics" ]] && cp -r "${mount_dir}/metrics" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  for k in 0 1; do rm -f "$(node_link "$k")"; done
  for k in 0 1; do
    acc_cgroup_tree_destroy "$(node_log "$k")"
    acc_native_net_destroy "$(node_log "$k")" "${report_dir}/config/$(node_stem "$k").toml"
  done
  acc_result "managed-template acceptance" "${report_dir}"
  exit $?
}

on_signal() {
  acc_fail "the run was terminated"
  exit 1
}

# ---------------------------------------------------------------------------------------------
# Standing the cell up: the store, the tenants, the tools release, the API server, the admin
# worker, then node-a alone.

acc_scratch_create "${image}" "${mount_dir}" "${size}" || acc_die "the scratch filesystem was not made"
trap teardown EXIT
trap on_signal TERM INT HUP
mkdir -p "${creates_dir}" "${ops_dir}" "${regs_dir}"
make_secrets
chmod 0711 "${mount_dir}"
mkdir -p "${mount_dir}/node-a"
if [[ -x scripts/doctor.sh ]]; then
  env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node-a" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/node-a/artifacts" \
    scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
    || acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | head -n 3 | tr '\n' ' ')"
fi
cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "the rootfs was not copied to the scratch"
acc_stage_tools "${tools}" "${mount_dir}" || acc_die "the tools drive was not staged"
make_certificates
make_origin_config
cp deploy/deny.always.example "${config_dir}/deny.always"
: > "${config_dir}/internal-allow.list"
for k in 0 1; do
  node_config "$k"
done
write_api_config

start_store
tenant_id="$(acc_register_tenant "${store_url}" "${secrets}/store-token" "${tenant_name}")"
[[ "${tenant_id}" =~ ^[a-z0-9]{8}$ ]] || acc_die "the store drew no ID for the tenant ${tenant_name}: ${tenant_id}"
other_id="$(acc_register_tenant "${store_url}" "${secrets}/store-token" "${other_name}")"
[[ "${other_id}" =~ ^[a-z0-9]{8}$ ]] || acc_die "the store drew no ID for the tenant ${other_name}: ${other_id}"
acc_note "tenants: ${tenant_name} ${tenant_id}, ${other_name} ${other_id}"
# A version boots its tools release's kernel for the backend: the release carries this run's.
ACC_TOOLS_KERNELS="${ACC_TOOLS_KERNELS:-firecracker:$(uname -m):${kernel}}"
acc_tools_release "${bin}" "${origin_toml}" "${store_url}" "${secrets}/store-admin-token" template-tools \
  || acc_die "the tools release template-tools was not stored, staged and activated"
start_api
start_admin
start_node 0
api_ready
acc_note "the cell is up: API ${api_url}, store ${store_url}, ${node_ids[0]} at $(node_url 0); ${node_ids[1]} waits"

# ---------------------------------------------------------------------------------------------
# Registration.

base_reg="${regs_dir}/drill-base.json"
base_digest=""
section_registration() {
  acc_note "registration"
  # The rootfs as an overlay root of the tenant's own, uploaded to the cell's origin; the
  # uploader's printed body is the registration.
  ACC_OVERLAY_TENANT="${tenant_id}" acc_overlay_root "${mount_dir}/rootfs.ext4" "${mount_dir}/overlay-drill-base" "${bin}" \
    || acc_die "the rootfs did not become an overlay root"
  base_digest="$(basename "${ACC_OVERLAY_MANIFEST}")"
  upload drill-base "${base_reg}" \
    || acc_die "drill-base was not uploaded: $(tail -n 2 "${report_dir}/upload-drill-base.log" | tr '\n' ' ')"
  register drill-base "${base_reg}"
  acc_expect "drill-base: registered" 201 "${st}"
  acc_expect "drill-base: its version" 1 "$(jv "${last}" version)"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-base/distribution"
  acc_expect "drill-base: distributed hot from its first registration" hot "$(jv "${last}" level)"
  register drill-base "${base_reg}"
  acc_expect "drill-base: the same manifest again answers the version that holds it" 200 "${st}"
  acc_expect "drill-base: the same version" 1 "$(jv "${last}" version)"

  # Versions, on a name of their own: an empty filesystem of the builder's
  # smallest disk, 16 MiB, is a second manifest.
  local small="${work}/small.ext4" small_reg="${regs_dir}/drill-small.json"
  truncate -s 16M "${small}" && mkfs.ext4 -q -F -b 4096 "${small}" || acc_die "the 16 MiB filesystem was not made"
  ACC_OVERLAY_TENANT="${tenant_id}" acc_overlay_root "${small}" "${mount_dir}/overlay-drill-small" "${bin}" \
    || acc_die "the 16 MiB filesystem did not become an overlay root"
  upload drill-small "${small_reg}" \
    || acc_die "the 16 MiB root was not uploaded: $(tail -n 2 "${report_dir}/upload-drill-small.log" | tr '\n' ' ')"
  register drill-versions "${base_reg}"
  acc_expect "drill-versions: the rootfs is version 1" 1 "$(jv "${last}" version)"
  register drill-versions "${small_reg}"
  acc_expect "drill-versions: another manifest is registered" 201 "${st}"
  acc_expect "drill-versions: as version 2" 2 "$(jv "${last}" version)"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-versions"
  acc_expect "drill-versions: version 2 is the latest" 2 "$(jv "${last}" version)"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-versions?version=1"
  acc_expect "drill-versions: ?version=1 reads the first manifest" "${base_digest}" "$(jv "${last}" manifest_digest)"
  call "${tenant_token}" DELETE "/v1/templates/${tenant_id}/drill-versions?version=2"
  acc_expect "drill-versions: deleting the latest version answers" 409 "${st}"
  # Another tenant's resource answers 404, never 403.
  call "${other_token}" DELETE "/v1/templates/${tenant_id}/drill-versions?version=1"
  acc_expect "drill-versions: another tenant's delete answers" 404 "${st}"
  call "${tenant_token}" DELETE "/v1/templates/${tenant_id}/drill-versions?version=1"
  acc_expect "drill-versions: deleting version 1 answers" 200 "${st}"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-versions?version=1"
  acc_expect "drill-versions: version 1 then reads" 404 "${st}"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-versions/versions"
  acc_expect "drill-versions: its versions" "[2]" "$(jpy "${last}" '[v["version"] for v in d["versions"]]')"

  call "${other_token}" GET "/v1/templates/${tenant_id}/drill-base"
  acc_expect "another tenant reads drill-base" 404 "${st}"
  call "${other_token}" GET "/v1/templates/${tenant_id}/drill-base/distribution"
  acc_expect "another tenant reads drill-base's distribution" 404 "${st}"
  create "$(boot_body "$(tref drill-base)")" "${other_token}"
  acc_expect "another tenant's create of drill-base answers" 404 "${st}"
  register drill-other "${base_reg}" "${other_token}"
  acc_expect "another tenant registering in this tenant's namespace answers" 403 "${st}"
}

# ---------------------------------------------------------------------------------------------
# Hot, full, a drain and a withdrawal.

section_hot() {
  acc_note "hot: the level a name has from its first registration"
  check "within 60 s ${node_ids[0]} holds drill-base's manifest without being asked" \
    mc_until 60 holds drill-base any 1
  check "node_a pulled the template's manifest" mc_until 10 pulled 0 drill-base
  create "$(boot_body "$(tref drill-base)")"
  acc_expect "a boot of drill-base answers" 201 "${st}"
  acc_expect "it is served from the template" template "$(jv "${last}" served_from)"
  if [[ -n "${sid}" ]]; then
    acc_expect "it is placed on ${node_ids[0]}" 0 "$(owner_index "${sid}")"
    end_sandbox "${sid}"
  fi
}

fetched_of() { # <index>: the bytes the node's remote process fetched for fills and file fetches
  # A template distributed at disk or full is pulled whole: its layers come as a file fetch and
  # are decoded, so it makes no fill job and no filled object is counted.
  local value
  value="$(remote_metric "$1" agentrun_remote_fetched_bytes_total kind=fill)"
  echo "${value:-0}"
}

section_full() {
  acc_note "full: every node holds every block"
  call "${tenant_token}" PUT "/v1/templates/${tenant_id}/drill-base/distribution" '{"level":"full"}'
  acc_expect "drill-base distributed full answers" 200 "${st}"
  acc_expect "its level" full "$(jv "${last}" level)"
  start_node 1
  acc_note "${node_ids[1]} started at $(node_url 1)"
  check "within 120 s both nodes hold drill-base's manifest" \
    mc_until 120 holds drill-base any 2
  check "node_b had pulled the template ahead of the start" mc_until 10 pulled 1 drill-base
  check "within 600 s both nodes hold every block of drill-base" \
    mc_until 600 holds drill-base full 2
  local k fetched served=0 value
  for k in 0 1; do
    fetched="$(fetched_of "$k")"
    if [[ "${fetched}" =~ ^[0-9]+$ ]] && (( fetched > 0 )); then
      acc_pass "${node_ids[k]} fetched drill-base itself (${fetched} bytes)"
    else
      acc_fail "${node_ids[k]} fetched no byte itself (${fetched})"
    fi
    value="$(remote_metric "$k" agentrun_remote_peer_serve_bytes)"
    served=$(( served + ${value:-0} ))
  done
  acc_expect "every block came from the origin: neither node served the other" 0 "${served}"
}

section_drain() {
  acc_note "node-a drains"
  local status deadline landed=""
  status="$(http "${last}" POST "$(node_url 0)/v1/drain" "${secrets}/admin-token" '{}')"
  status_is "${node_ids[0]} is drained" 200 "${status}"
  # The API server hears of the drain with the node's next state frame.
  deadline=$(( $(acc_now_ms) + 60000 ))
  while (( $(acc_now_ms) < deadline )); do
    create "$(boot_body "$(tref drill-base)")"
    [[ "${st}" == 201 ]] && { landed="${sid}"; break; }
    sleep 2
  done
  acc_expect "a create after the drain answers" 201 "${st}"
  if [[ -n "${landed}" ]]; then
    acc_expect "it lands on ${node_ids[1]}" 1 "$(owner_index "${landed}")"
    acc_expect "it boots" running "$(sandbox_state "${landed}")"
    end_sandbox "${landed}"
  fi
}

section_withdrawal() {
  acc_note "withdrawal"
  call "${tenant_token}" DELETE "/v1/templates/${tenant_id}/drill-base/distribution"
  acc_expect "drill-base's distribution withdrawn answers" 200 "${st}"
  acc_expect "its level" null "$(jv "${last}" level)"
  check "the withdrawal evicts nothing: both nodes still hold drill-base" \
    holds drill-base any 2
  sleep 15
  check "15 s later both nodes still hold drill-base" holds drill-base any 2
}

# ---------------------------------------------------------------------------------------------
# A start, and the startup snapshot.

snapshot_deleted() { # <artifact>: DELETE /v1/snapshots/<artifact>; ${st}
  call "${tenant_token}" DELETE "/v1/snapshots/$1"
}

section_start() {
  acc_note "a start, and the startup snapshot"
  local start_reg="${regs_dir}/drill-start-1.json" start2_reg="${regs_dir}/drill-start-2.json"
  local snap1 snap2 id
  with_start "${base_reg}" "$(app_start /tmp)" "${start_reg}"
  register drill-start "${start_reg}"
  acc_expect "drill-start: registered with a start" 201 "${st}"
  create "$(boot_body "$(tref drill-start)")"
  acc_expect "drill-start: a boot answers" 201 "${st}"
  acc_expect "drill-start: the boot started the application" started "$(jv "${last}" application_start)"
  end_sandbox "${sid}"
  create "$(restore_body "$(tref drill-start)")"
  acc_expect "drill-start: a restore before any snapshot answers" 409 "${st}"
  acc_expect "drill-start: its refusal is coded" snapshot_not_ready "$(jv "${last}" code)"
  acc_expect "drill-start: the refusal names no sandbox" none \
    "$(jpy "${last}" '"none" if not (d.get("sandbox_id") or d.get("sandbox_ids")) else "named"')"
  # Another tenant's template is not found, never forbidden.
  call "${other_token}" POST "/v1/templates/${tenant_id}/drill-start/startup" '{"vcpus":1,"mem_mib":512}'
  acc_expect "drill-start: another tenant's startup build answers" 404 "${st}"

  prepare "drill-start v1" drill-start '{"vcpus":1,"mem_mib":512}'
  snap1="${prepared}"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-start"
  acc_expect "drill-start v1: the operation's resource is its startup snapshot" "${snap1:-none}" \
    "$(jv "${last}" startups.0.artifact_id)"
  acc_expect "drill-start v1: the snapshot's shape" "1 512" \
    "$(jv "${last}" startups.0.vcpus) $(jv "${last}" startups.0.mem_mib)"
  create "$(restore_body "$(tref drill-start)")"
  acc_expect "drill-start v1: a restore answers" 201 "${st}"
  acc_expect "drill-start v1: the restore restored the application" restored "$(jv "${last}" application_start)"
  acc_expect "drill-start v1: it is served from the snapshot" snapshot "$(jv "${last}" served_from)"
  end_sandbox "${sid}"
  create "$(boot_body "$(tref drill-start)" 1024)"
  acc_expect "drill-start v1: a boot at 1024 MiB answers" 201 "${st}"
  acc_expect "drill-start v1: the boot at 1024 MiB started the application" started "$(jv "${last}" application_start)"
  end_sandbox "${sid}"
  if [[ -n "${snap1}" ]]; then
    snapshot_deleted "${snap1}"
    acc_expect "drill-start v1: the current snapshot cannot be deleted" 409 "${st}"
  fi

  with_start "${base_reg}" "$(app_start /)" "${start2_reg}"
  register drill-start "${start2_reg}"
  acc_expect "drill-start: another start is registered" 201 "${st}"
  acc_expect "drill-start: as version 2" 2 "$(jv "${last}" version)"
  create "$(boot_body "$(tref drill-start)")"
  if [[ "${st}" == 201 ]]; then
    acc_expect "drill-start: a boot of the name takes v2 (its application's directory)" / "$(app_cwd "${sid}")"
  else
    acc_fail "drill-start: a boot of the name answered ${st}"
  fi
  end_sandbox "${sid}"
  create "$(restore_body "$(tref drill-start)")"
  if [[ "${st}" == 201 ]]; then
    acc_expect "drill-start: a restore of the name takes the latest version with a snapshot, v1" /tmp "$(app_cwd "${sid}")"
  else
    acc_fail "drill-start: a restore of the name answered ${st}: $(head -c 300 "${last}")"
  fi
  end_sandbox "${sid}"
  create "$(restore_body "$(tref drill-start:2)")"
  acc_expect "drill-start: a restore of v2 pinned answers" 409 "${st}"
  acc_expect "drill-start: its refusal is coded" snapshot_not_ready "$(jv "${last}" code)"
  if [[ -n "${snap1}" ]]; then
    snapshot_deleted "${snap1}"
    acc_expect "drill-start: v1's snapshot cannot be deleted while the name restores it" 409 "${st}"
  fi

  prepare "drill-start v2" drill-start '{"version":2,"vcpus":1,"mem_mib":512}'
  snap2="${prepared}"
  create "$(restore_body "$(tref drill-start)")"
  if [[ "${st}" == 201 ]]; then
    acc_expect "drill-start: once v2 is prepared, the name restores v2" / "$(app_cwd "${sid}")"
  else
    acc_fail "drill-start: a restore of the name after v2's build answered ${st}"
  fi
  end_sandbox "${sid}"
  if [[ -n "${snap1}" ]]; then
    snapshot_deleted "${snap1}"
    acc_expect "drill-start: v1's snapshot can then be deleted" 200 "${st}"
  fi
  create "$(restore_body "$(tref drill-start:1)")"
  acc_expect "drill-start: a restore of v1 pinned then answers" 409 "${st}"
  acc_expect "drill-start: its refusal is coded" snapshot_not_ready "$(jv "${last}" code)"
  create "$(boot_body "$(tref drill-start:1)")"
  acc_expect "drill-start: a boot of v1 pinned still answers" 201 "${st}"
  acc_expect "drill-start: the boot of v1 started the application" started "$(jv "${last}" application_start)"
  [[ "${st}" == 201 ]] && acc_expect "drill-start: the boot of v1 runs v1's start" /tmp "$(app_cwd "${sid}")"
  id="${sid}"
  end_sandbox "${id}"
  : "${snap2}"

  # A start whose readiness never passes.
  local never_reg="${regs_dir}/drill-never.json"
  with_start "${base_reg}" \
    '{"argv":["/bin/sleep","3600"],"env":{},"readiness":{"probe":{"kind":"exec","argv":["/bin/sh","-c","test -e /nonexistent"]},"period_ms":200,"timeout_secs":3}}' \
    "${never_reg}"
  register drill-never "${never_reg}"
  acc_expect "drill-never: registered with a readiness that never passes" 201 "${st}"
  create "$(boot_body "$(tref drill-never)")"
  if [[ "${st}" =~ ^[45][0-9][0-9]$ ]]; then
    acc_pass "drill-never: its create fails (${st} $(jv "${last}" code))"
  else
    acc_fail "drill-never: a start that never became ready answered ${st:-nothing}"
    end_sandbox "${sid}"
  fi
  # Whatever the failed create dispatched may be deleted.
  for id in $(jpy "${last}" '" ".join(d.get("sandbox_ids") or [])'); do
    end_sandbox "${id}"
  done
  if { acc_log_plain "$(node_log 0)"; acc_log_plain "$(node_log 1)"; } \
    | grep -F "a started guest is ended: its start failed" | acc_input_has "readiness check did not pass"; then
    acc_pass "its node named why: the readiness check did not pass"
  else
    acc_fail "neither node named a start whose readiness check did not pass"
  fi
}

section_no_start() {
  acc_note "a template with no start"
  # Booted to agent-ready and cut.
  prepare "drill-base" drill-base '{"vcpus":1,"mem_mib":512}'
  create "$(restore_body "$(tref drill-base)")"
  acc_expect "drill-base: a restore answers" 201 "${st}"
  acc_expect "drill-base: it is served from the snapshot" snapshot "$(jv "${last}" served_from)"
  # The node knows of no application a restored template declared.
  acc_expect "drill-base: the restore answers its application" restored "$(jv "${last}" application_start)"
  end_sandbox "${sid}"
}

# ---------------------------------------------------------------------------------------------
# Publication through the control plane.

section_publication_deadline() { # <source>: a publication whose node answers nothing until its deadline, half an hour
  if [[ "${ACC_PUBLICATION_DEADLINE:-0}" != 1 ]]; then
    acc_skip "a publication's deadline: its half hour is waited for only with ACC_PUBLICATION_DEADLINE=1"
    return
  fi
  local op ended
  hold_process admin || acc_fail "agentrun-admin could not be stopped"
  publish "$1" "{\"name\":\"drill-late\",\"origin\":\"${origin_id}\"}"
  op="${pub_op}"
  acc_expect "drill-late: the publication answers" 202 "${st}"
  hold_process node-b || acc_fail "${node_ids[1]}'s control process could not be stopped"
  release_process admin || acc_fail "agentrun-admin could not be let go"
  wait_operation "${op:-none}" 1980
  acc_expect "drill-late: the deadline passes, after the publication was accepted" failed "${op_state:-unanswered}"
  acc_expect "drill-late: with its outcome unknown" operation_outcome_ambiguous "$(jv "${ops_dir}/${op}.json" error.code)"
  ended="$(jv "${ops_dir}/${op}.json" revision)"
  release_process node-b || acc_fail "${node_ids[1]}'s control process could not be let go"
  check "${node_ids[1]} comes back (/livez 200)" mc_until 60 node_live 1
  # Its node may go on with what it had taken: nothing of it is registered.
  sleep 60
  wait_operation "${op:-none}" 5
  acc_expect "drill-late: the ended operation stays ended" "failed ${ended}" "${op_state} $(jv "${ops_dir}/${op}.json" revision)"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-late"
  acc_expect "drill-late: and registered no version" 404 "${st}"
}

section_publication() {
  acc_note "publication through the control plane"
  local source key body op status
  create "$(boot_body "$(tref drill-base)")"
  source="${sid}"
  if [[ "${st}" != 201 || -z "${source}" ]]; then
    acc_fail "no source sandbox for the publications (${st})"
    return
  fi
  key="mt-$(acc_uuid_v7)"
  body="{\"name\":\"drill-published\",\"origin\":\"${origin_id}\"}"
  publish "${source}" "${body}" "${key}"
  acc_expect "drill-published: the publication answers" 202 "${st}"
  op="${pub_op}"
  if [[ -n "${op}" ]]; then
    wait_operation "${op}" 900
    acc_expect "drill-published: its operation" succeeded "${op_state}"
  fi
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-published"
  acc_expect "drill-published: its record reads" 200 "${st}"
  acc_note "drill-published: version $(jv "${last}" version), startup snapshot $(jv "${last}" startups.0.artifact_id)"
  acc_expect "drill-published: the operation names the version it registered" "$(jv "${last}" version)" "$(operation_names version)"
  acc_expect "drill-published: and the startup snapshot the node built" "$(jv "${last}" startups.0.artifact_id)" \
    "$(operation_names startup_artifact_id)"
  publish "${source}" "${body}" "${key}"
  acc_expect "drill-published: a retry under the same key answers" 202 "${st}"
  acc_expect "drill-published: the same operation" "${op:-none}" "${pub_op}"
  create "$(boot_body "$(tref drill-published)")"
  acc_expect "drill-published: a boot answers" 201 "${st}"
  acc_expect "drill-published: it is served from the template" template "$(jv "${last}" served_from)"
  end_sandbox "${sid}"

  acc_note "a publication whose node never answers"
  hold_process admin || acc_fail "agentrun-admin could not be stopped"
  publish "${source}" "{\"name\":\"drill-unanswered\",\"origin\":\"${origin_id}\"}"
  status="${st}"
  op="${pub_op}"
  hold_process node-b || acc_fail "${node_ids[1]}'s control process could not be stopped"
  release_process admin || acc_fail "agentrun-admin could not be let go"
  acc_expect "drill-unanswered: the publication answers" 202 "${status}"
  sleep 10
  if [[ -n "${op}" ]]; then
    http "${ops_dir}/${op}.json" GET "${api_url}/v1/operations/${op}" "${tenant_token}" > /dev/null
    state_in "drill-unanswered: ten seconds later its operation is still open" 'accepted|running' \
      "$(jv "${ops_dir}/${op}.json" state)"
  fi
  release_process node-b || acc_fail "${node_ids[1]}'s control process could not be let go"
  check "${node_ids[1]} comes back (/livez 200)" mc_until 60 node_live 1
  # Never ended: it may be mid-capture once its node is back, but it is not gone or going.
  state_in "drill-unanswered: its source was never ended" 'running|snapshotting|pausing|paused|resuming' \
    "$(sandbox_state "${source}")"
  # The held publication may still be under way on the node that came back; a second one of the
  # same source waits for it, bounded, so the fresh one is not refused for the first.
  if [[ -n "${op}" ]]; then
    wait_operation "${op}" 300
    acc_note "drill-unanswered: the held publication then ended ${op_state:-unanswered}"
  fi
  published "drill-unanswered: a fresh publication" "${source}" "{\"name\":\"drill-unanswered\",\"origin\":\"${origin_id}\"}"
  section_publication_deadline "${source}"
}

# ---------------------------------------------------------------------------------------------
# Room: every sandbox the drill made is ended before the sections that make more.

section_room() {
  acc_note "room"
  local id ended=0 failed=0
  local -a ids=()
  mapfile -t ids < <(python3 -I -c '
import glob, json, os, sys
seen = []
for path in sorted(glob.glob(os.path.join(sys.argv[1], "*.json"))):
    try:
        d = json.load(open(path))
    except Exception:
        continue
    if isinstance(d, dict) and d.get("served_from") and d.get("sandbox_id") and d["sandbox_id"] not in seen:
        seen.append(d["sandbox_id"])
print("\n".join(seen))
' "${creates_dir}")
  for id in "${ids[@]}"; do
    [[ -n "${id}" ]] || continue
    call "${tenant_token}" DELETE "/v1/sandboxes/${id}"
    case "${st}" in
      200 | 404 | 410) ended=$(( ended + 1 )) ;;
      *) failed=$(( failed + 1 )); printf '%s %s %s\n' "${id}" "${st}" "$(head -c 200 "${last}")" >> "${report_dir}/room.log" ;;
    esac
  done
  acc_expect "room: every sandbox the drill made is ended (${ended} of ${#ids[@]})" 0 "${failed}"
}

# ---------------------------------------------------------------------------------------------
# An overlay root published as a layer.

section_layer() {
  acc_note "an overlay root published as a layer"
  local produced="${mount_dir}/templates/drill-overlay" objects="${mount_dir}/objects-overlay"
  local report="${report_dir}/drill-overlay.produce.json" reg="${regs_dir}/drill-overlay.json"
  local images digest token source art id out
  local -a encode=()
  images="$(python3 -I -c 'import json, sys; print(len([m for m in json.load(open(sys.argv[1]))["manifests"] if "io.containerd.manifest.subject" not in (m.get("annotations") or {})]))' "${oci}/index.json")"
  acc_expect "drill-overlay: the layout holds one image" 1 "${images}"
  mkdir -p "$(dirname "${produced}")"
  # agentrun-oci-template makes EROFS layers only and takes no --filesystem.
  if ! "${bin}/agentrun-oci-template" --layout "${oci}" --size "${template_size}" --output "${produced}" \
      > "${report}" 2> "${report_dir}/drill-overlay.produce.log"; then
    acc_fail "drill-overlay: the producer failed: $(tail -n 2 "${report_dir}/drill-overlay.produce.log" | tr '\n' ' ')"
    return
  fi
  acc_pass "drill-overlay: produced ($(acc_json "${report}" image_layers) image layers, $(acc_json "${report}" entries) entries)"
  mapfile -t encode < <(python3 -I -c '
import json, os, sys
report = json.load(open(sys.argv[1]))
built = sys.argv[2]
for layer in report["layers"]:
    print("--layer"); print(os.path.join(built, layer["file"]))
if report.get("metadata"):
    print("--metadata"); print(os.path.join(built, report["metadata"]["file"]))
print("--upper"); print(os.path.join(built, report["upper"]["file"]))
for direct in report.get("direct") or []:
    path = direct.get("path") if isinstance(direct, dict) else None
    if path:
        print("--direct"); print(path)
' "${report}" "${produced}")
  if (( ${#encode[@]} == 0 )); then
    acc_fail "drill-overlay: the producer's report does not read"
    return
  fi
  # The encoder names the tenant its images are of: the tenant's own ID.
  if ! "${bin}/agentrun-remote-image" encode-overlay "${encode[@]}" \
      --out "${objects}" --tenant "${tenant_id}" > "${report_dir}/drill-overlay.encode.json" \
      2> "${report_dir}/drill-overlay.encode.log"; then
    acc_fail "drill-overlay: the encoder failed: $(tail -n 2 "${report_dir}/drill-overlay.encode.log" | tr '\n' ' ')"
    return
  fi
  digest="$(acc_json "${report_dir}/drill-overlay.encode.json" manifest_digest)"
  if ! "${bin}/agentrun-remote-image" publish --dir "${objects}" --origin "${origin_toml}" --manifest "${digest}" \
      --backend firecracker > "${reg}" 2> "${report_dir}/upload-drill-overlay.log"; then
    acc_fail "drill-overlay: the upload failed: $(tail -n 2 "${report_dir}/upload-drill-overlay.log" | tr '\n' ' ')"
    return
  fi
  register drill-overlay "${reg}"
  acc_expect "drill-overlay: registered" 201 "${st}"
  # The publishing node reads the source's images as files.
  call "${tenant_token}" PUT "/v1/templates/${tenant_id}/drill-overlay/distribution" '{"level":"full"}'
  acc_expect "drill-overlay: distributed full answers" 200 "${st}"
  check "drill-overlay: within 600 s ${node_ids[1]} holds every block" \
    mc_until 600 pulled 1 drill-overlay Full
  check "drill-overlay: and its distribution counts it" mc_until 30 holds drill-overlay full 1

  create "$(boot_body "$(tref drill-overlay)")"
  source="${sid}"
  if [[ "${st}" != 201 || -z "${source}" ]]; then
    acc_fail "drill-overlay: a boot answered ${st}: $(head -c 300 "${last}")"
    return
  fi
  token="layer-$(acc_uuid_v7)"
  out="$(guest "${source}" "echo ${token} > /root/marker && mkdir -p /opt/tool && cp /bin/sh /opt/tool/sh && sync && echo written")"
  acc_expect "drill-overlay: its sandbox writes a marker and copies /bin/sh to /opt/tool/sh" written "${out}"
  published "drill-layered" "${source}" "{\"name\":\"drill-layered\",\"origin\":\"${origin_id}\"}"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-layered"
  art="$(jv "${last}" startups.0.artifact_id)"
  if [[ "${art}" == art1-* ]]; then
    acc_pass "drill-layered: its record's startup snapshot is an artifact (${art})"
  else
    acc_fail "drill-layered: its record's startups[0].artifact_id is ${art:-absent}"
  fi
  one_layer_more drill-layered drill-overlay
  create "$(restore_body "$(tref drill-layered)")"
  id="${sid}"
  acc_expect "drill-layered: a restore answers" 201 "${st}"
  acc_expect "drill-layered: it is served from the snapshot" snapshot "$(jv "${last}" served_from)"
  if [[ "${st}" == 201 ]]; then
    acc_expect "drill-layered: the restore reads the marker" "${token}" "$(guest "${id}" 'cat /root/marker')"
    acc_expect "drill-layered: the restore runs the copied binary from the new layer" from-the-layer \
      "$(guest "${id}" "/opt/tool/sh -c 'echo from-the-layer'")"
  fi
  end_sandbox "${id}"
  create "$(boot_body "$(tref drill-layered)")"
  acc_expect "drill-layered: a boot answers" 201 "${st}"
  [[ "${st}" == 201 ]] && acc_expect "drill-layered: the boot reads the marker" "${token}" "$(guest "${sid}" 'cat /root/marker')"
  end_sandbox "${sid}"
  end_sandbox "${source}"
}

# ---------------------------------------------------------------------------------------------
# Published with its memory.

markers_of() { # <id> <names...>: the markers the guest holds, each "absent" where it holds none
  local id="$1" name script=""
  shift
  for name in "$@"; do
    script+="cat /dev/shm/${name} 2>/dev/null || echo absent; cat /root/${name} 2>/dev/null || echo absent; "
  done
  guest "${id}" "${script}" | tr '\n' ' ' | sed 's/ $//'
}

section_memory() {
  acc_note "published with its memory"
  local source restored token1 token2 again
  token1="held-$(acc_uuid_v7)"
  token2="again-$(acc_uuid_v7)"
  create "$(boot_body "$(tref drill-base)")"
  source="${sid}"
  if [[ "${st}" != 201 || -z "${source}" ]]; then
    acc_fail "drill-held: no source sandbox (${st})"
    return
  fi
  guest "${source}" "echo ${token1} > /dev/shm/held && echo ${token1} > /root/held && sync" > /dev/null
  published "drill-held" "${source}" "{\"name\":\"drill-held\",\"origin\":\"${origin_id}\",\"memory\":\"source\"}"
  captured drill-held drill-held drill-base
  end_sandbox "${source}"
  call "${tenant_token}" GET "/v1/templates/${tenant_id}/drill-held"
  acc_expect "drill-held: the version holds exactly one startup snapshot" 1 "$(jpy "${last}" 'len(d["startups"])')"
  create "$(restore_body "$(tref drill-held)")"
  restored="${sid}"
  acc_expect "drill-held: a restore answers" 201 "${st}"
  [[ "${st}" == 201 ]] && acc_expect "drill-held: the restore finds both markers" "${token1} ${token1}" \
    "$(markers_of "${restored}" held)"
  create "$(boot_body "$(tref drill-held)")"
  acc_expect "drill-held: a boot answers" 400 "${st}"
  acc_expect "drill-held: its refusal is coded" unsupported_combination "$(jv "${last}" code)"
  [[ "${st}" == 201 ]] && end_sandbox "${sid}"
  call "${tenant_token}" POST "/v1/templates/${tenant_id}/drill-held/startup" '{"vcpus":1,"mem_mib":512}'
  acc_expect "drill-held: a startup build answers" 400 "${st}"
  acc_expect "drill-held: its refusal is coded" unsupported_combination "$(jv "${last}" code)"

  # A sandbox restored from it, captured in turn.
  if [[ -n "${restored}" ]]; then
    guest "${restored}" "echo ${token2} > /dev/shm/again && echo ${token2} > /root/again && sync" > /dev/null
    published "drill-held-again" "${restored}" \
      "{\"name\":\"drill-held-again\",\"origin\":\"${origin_id}\",\"memory\":\"source\"}"
    captured drill-held-again drill-held-again drill-held
    end_sandbox "${restored}"
    create "$(restore_body "$(tref drill-held-again)")"
    again="${sid}"
    acc_expect "drill-held-again: a restore answers" 201 "${st}"
    [[ "${st}" == 201 ]] && acc_expect "drill-held-again: the restore finds all four markers" \
      "${token1} ${token1} ${token2} ${token2}" "$(markers_of "${again}" held again)"
    end_sandbox "${again}"
  fi
}

# ---------------------------------------------------------------------------------------------
# The size of /dev/shm: the node renders it as a kernel argument of the boot.

section_shm() {
  acc_note "/dev/shm"
  local reg="${regs_dir}/drill-shm.json" id size memtotal quarter
  with_start "${base_reg}" "$(app_start /tmp ',"dev_shm_mib":200')" "${reg}"
  register drill-shm "${reg}"
  acc_expect "drill-shm: registered with dev_shm_mib 200" 201 "${st}"
  create "$(boot_body "$(tref drill-shm)")"
  acc_expect "drill-shm: a boot answers" 201 "${st}"
  [[ "${st}" == 201 ]] && acc_expect "drill-shm: the boot's /dev/shm, KiB" 204800 "$(shm_kib "${sid}")"
  end_sandbox "${sid}"
  if prepare "drill-shm" drill-shm '{"vcpus":1,"mem_mib":512}'; then
    create "$(restore_body "$(tref drill-shm)")"
    acc_expect "drill-shm: a restore answers" 201 "${st}"
    [[ "${st}" == 201 ]] && acc_expect "drill-shm: its startup snapshot keeps the size, KiB" 204800 "$(shm_kib "${sid}")"
    end_sandbox "${sid}"
  fi
  # A start naming no size: drill-start's latest version.
  create "$(boot_body "$(tref drill-start)")"
  id="${sid}"
  acc_expect "drill-start: a boot answers" 201 "${st}"
  if [[ "${st}" == 201 ]]; then
    size="$(shm_kib "${id}")"
    memtotal="$(guest "${id}" 'cat /proc/meminfo' | awk '/^MemTotal:/ { print $2 }')"
    if [[ "${size}" =~ ^[0-9]+$ && "${memtotal}" =~ ^[0-9]+$ ]]; then
      quarter=$(( memtotal / 4 ))
      if (( size >= quarter - 4 && size <= quarter + 4 )); then
        acc_pass "a start naming no size gets a quarter of the guest's memory (${size} KiB of ${memtotal})"
      else
        acc_fail "a start naming no size: /dev/shm is ${size} KiB, not a quarter of ${memtotal} KiB (${quarter} +/- 4)"
      fi
    else
      acc_fail "a start naming no size: /dev/shm ${size:-unread} KiB, MemTotal ${memtotal:-unread} KiB"
    fi
  fi
  end_sandbox "${id}"
}

# ---------------------------------------------------------------------------------------------
# The run.

section_registration
section_hot
section_full
section_drain
section_withdrawal
section_start
section_no_start
section_publication
section_room
section_layer
section_memory
section_shm

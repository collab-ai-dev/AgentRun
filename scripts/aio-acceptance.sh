#!/usr/bin/env bash
# The real workload: the agent-infra All-in-One image as a template, on one standalone node.
#
# The image runs, under supervisord, a browser with its DevTools port, a VNC desktop,
# code-server, JupyterLab, Node.js REPLs, an MCP hub and an nginx gateway on 8080 in front of all
# of them. Two templates of the one image: `aio` (native: the image on the guest kernel) and
# `aio-sentry` (in the sentry: the start alone puts a guest there). The template is the image, so
# the drill takes no --rootfs.
#
# The producer runs (timed; the image's /etc/hosts written; its writable disk e2fsck-clean), then
# the encoder, and the producer's output is deleted: the node decodes from the objects. Each
# template's start is the producer's suggestion of what the image's config runs. The drill waits
# for the node to hold the disk decoded (a start before that is served from the chain), then, for
# each mode: a boot, timed to its gateway ready, and the probe; a pause, a resume, the probe; a
# startup snapshot built at the drill's shape through the node's admin route (a prepare that names
# no shape builds at the node's smallest default), a restore, timed, and the probe.
#
# The drill is a client of the image's services and nothing else: scripts/aio-probe.py writes no
# file in the guest and runs no command of its own.
#
# Every step is a PASS or FAIL line of <report>/summary.txt; the last line is the RESULT. The exit
# status is 1 when any step failed. A missing precondition ends the run at once.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/aio-acceptance.sh --image FILE --mount DIR --oci LAYOUT [--modes native,sentry]
         [--vcpus N] [--mem-mib N] [--dev-shm-mib N] [--template-size SIZE] [--ready-secs N]
         [--stable-secs N] [--tools IMAGE] [--firecracker BINARY] [--kernel VMLINUX]
         [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
         [--size SIZE] [--port-base PORT] [--report-dir DIR] [--no-build]

  --oci LAYOUT         the AIO image's OCI layout, holding exactly one image
  --modes LIST         native (template aio) and sentry (template aio-sentry) (both)
  --vcpus N            each guest's vCPUs (2)
  --mem-mib N          each guest's memory (4096; the image asks for 2 GiB)
  --dev-shm-mib N      the guest's /dev/shm (2048, as the image's compose file gives it)
  --template-size SIZE the writable disk (8G)
  --ready-secs N       the start's readiness bound and the probe's wait (300, at most 1800)
  --stable-secs N      how long supervisord's running programs must keep their pids (30)
  --size SIZE          scratch filesystem size (96G: the layer, its encoding, the node's decoded
                       copy and two startup snapshots)
  --port-base PORT     node API; +1 the node ingress; +2 checked free (2736 + 1000 x slot)
EOF
  exit 2
}

image=
mount_dir=
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
oci=
modes=native,sentry
vcpus=2
mem_mib=4096
dev_shm_mib=2048
template_size=8G
ready_secs=300
stable_secs=30
size=96G
port_base=
report_dir=
no_build=0

while (($#)); do
  case "$1" in
    --image) image="${2:-}"; shift 2 || usage ;;
    --mount) mount_dir="${2:-}"; shift 2 || usage ;;
    --firecracker) firecracker="${2:-}"; shift 2 || usage ;;
    --kernel) kernel="${2:-}"; shift 2 || usage ;;
    --tools) tools="${2:-}"; shift 2 || usage ;;
    --probe-v4) probe_v4="${2:-}"; shift 2 || usage ;;
    --probe-v6) probe_v6="${2:-}"; shift 2 || usage ;;
    --dns-resolver) dns_resolver="${2:-}"; shift 2 || usage ;;
    --oci) oci="${2:-}"; shift 2 || usage ;;
    --modes) modes="${2:-}"; shift 2 || usage ;;
    --vcpus) vcpus="${2:-}"; shift 2 || usage ;;
    --mem-mib) mem_mib="${2:-}"; shift 2 || usage ;;
    --dev-shm-mib) dev_shm_mib="${2:-}"; shift 2 || usage ;;
    --template-size) template_size="${2:-}"; shift 2 || usage ;;
    --ready-secs) ready_secs="${2:-}"; shift 2 || usage ;;
    --stable-secs) stable_secs="${2:-}"; shift 2 || usage ;;
    --size) size="${2:-}"; shift 2 || usage ;;
    --port-base) port_base="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --no-build) no_build=1; shift ;;
    *) usage ;;
  esac
done

acc_slot_claim 1
[[ -n "${port_base}" ]] || port_base=$(acc_slot_port 2736)
[[ -n "${image}" && -n "${mount_dir}" && -n "${firecracker}" && -n "${kernel}" && -n "${tools}" ]] || usage
[[ -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" && -n "${oci}" ]] || usage
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 2 < 65536 )) || usage
for number in "${vcpus}" "${mem_mib}" "${dev_shm_mib}" "${ready_secs}" "${stable_secs}"; do
  [[ "${number}" =~ ^[0-9]+$ ]] || usage
done
# The start's readiness waits at most 1800 s.
(( ready_secs >= 1 && ready_secs <= 1800 )) || usage
mode_list=()
IFS=',' read -r -a mode_list <<< "${modes}"
(( ${#mode_list[@]} > 0 )) || usage
for mode in "${mode_list[@]}"; do
  [[ "${mode}" == native || "${mode}" == sentry ]] || usage
done
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir=$(mktemp -d /tmp/aio-acceptance.XXXXXX)
acc_report_init "${report_dir}"
node_port=${port_base}
ingress_port=$((port_base + 1))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
config="${mount_dir}/config"
secrets="${mount_dir}/secrets"
node_toml="${config}/node.toml"

acc_require_host curl openssl python3 fuser ss mount e2fsck df
acc_require_agentrun_runtime "${firecracker}" "${kernel}"
firecracker="${ACC_FIRECRACKER}"
kernel="${ACC_KERNEL}"
acc_require_file "--tools" "${tools}"
acc_require_file "--tools manifest" "${tools}.manifest"
acc_require_file "--oci" "${oci}/index.json"
if acc_index_of sentry "${mode_list[@]}" > /dev/null; then
  switcher=$(sed -n 's/^switcher_revision=//p' "${kernel}.manifest" 2>/dev/null)
  [[ -n "${switcher}" && "${switcher}" != none ]] \
    || acc_die "the sentry mode needs a kernel that carries the switcher; ${kernel} names none"
  grep -q '^sentry_sha256=' "${tools}.manifest" \
    || acc_die "the sentry mode needs a tools drive that carries the sentry; ${tools} has none"
fi
acc_require_socket_fit "${mount_dir}"
for port in "${node_port}" "${ingress_port}" "$((port_base + 2))"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done
if (( ! no_build )); then
  cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli > "${report_dir}/build.log" 2>&1 \
    || acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
fi

teardown() {
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  if (( ACC_FAILURES > 0 )); then
    acc_note "RESULT  ${ACC_FAILURES} step(s) failed; report in ${report_dir}"
    exit 1
  fi
  acc_note "RESULT  aio acceptance passed; report in ${report_dir}"
  exit 0
}

acc_scratch_create "${image}" "${mount_dir}" "${size}"
trap teardown EXIT
mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config}" "${mount_dir}/objects" \
  "${mount_dir}/origin"
chmod 0700 "${secrets}"

env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" \
  scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1 \
  || acc_die "scripts/doctor.sh failed: $(grep FAIL "${report_dir}/doctor.log" | tr '\n' ' ')"

acc_stage_tools "${tools}" "${mount_dir}"
for secret in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${secret}"
done
cp deploy/deny.always.example "${config}/deny.always"
: > "${config}/internal-allow.list"

# --- the producer and the encoder ---------------------------------------------------------------

produced="${mount_dir}/produce"
started=$(acc_now_ms)
# agentrun-oci-template makes EROFS layers only and takes no --filesystem.
"${bin}/agentrun-oci-template" --layout "${oci}" --size "${template_size}" --output "${produced}" \
  > "${report_dir}/produce.json" 2> "${report_dir}/produce.log" \
  || acc_die "the producer failed: $(tail -n 2 "${report_dir}/produce.log" | tr '\n' ' ')"
acc_pass "produced in $(($(acc_now_ms) - started)) ms ($(acc_json "${report_dir}/produce.json" image_layers) image layers, $(acc_json "${report_dir}/produce.json" entries) entries)"
acc_expect "the producer wrote the loopback names in /etc/hosts" written "$(acc_json "${report_dir}/produce.json" hosts)"
upper="${produced}/$(acc_json "${report_dir}/produce.json" upper file)"
if e2fsck -fn "${upper}" > "${report_dir}/e2fsck.log" 2>&1; then
  acc_pass "e2fsck -fn upper.ext4 is clean"
else
  acc_fail "e2fsck -fn upper.ext4: $(tail -n 2 "${report_dir}/e2fsck.log" | tr '\n' ' ')"
fi
encode=()
while IFS= read -r file; do
  encode+=(--layer "${produced}/${file}")
done < <(python3 -I -c 'import json, sys; [print(l["file"]) for l in json.load(open(sys.argv[1]))["layers"]]' "${report_dir}/produce.json")
metadata=$(python3 -I -c 'import json, sys; m = json.load(open(sys.argv[1])).get("metadata"); print(m["file"] if m else "")' "${report_dir}/produce.json")
[[ -n "${metadata}" ]] && encode+=(--metadata "${produced}/${metadata}")
started=$(acc_now_ms)
"${bin}/agentrun-remote-image" encode-overlay "${encode[@]}" --upper "${upper}" --out "${mount_dir}/objects" \
  --tenant "${ACC_OVERLAY_TENANT:-accept01}" > "${report_dir}/encode.json" 2> "${report_dir}/encode.log" \
  || acc_die "the encoder failed: $(tail -n 2 "${report_dir}/encode.log" | tr '\n' ' ')"
manifest=$(acc_json "${report_dir}/encode.json" manifest_digest)
upper_size=$(python3 -I -c 'import json, sys; print([i for i in json.load(open(sys.argv[1]))["images"] if i["role"] == "overlay_upper"][0]["virtual_size"])' "${report_dir}/encode.json")
acc_pass "encoded in $(($(acc_now_ms) - started)) ms: ${manifest} (a ${upper_size}-byte disk)"
# The node decodes from the objects.
rm -rf "${produced}"

# --- the node -----------------------------------------------------------------------------------

# The shipped example names a production host: a TLS identity, its disks as volumes, a host
# reserve larger than a scratch, its own paths and addresses. A drill's node serves cleartext on
# loopback and keeps everything it writes on its scratch.
data_dir_of() { # <toml>
  python3 -I -c 'import sys, tomllib; c = tomllib.load(open(sys.argv[1], "rb"))["node"]; print((c.get("data_dirs") or [c["system_dir"]])[0])' "$1"
}
local_node_edits() { # <toml>
  local toml="$1" data
  data=$(data_dir_of "${toml}")
  acc_toml_set "${toml}" api transport '"loopback-cleartext"'
  acc_toml_set "${toml}" api advertise "\"127.0.0.1:${node_port}\""
  acc_toml_drop "${toml}" tls
  acc_toml_set "${toml}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${toml}" network.ingress.tls
  acc_toml_set "${toml}" network internal_allow_file "\"${config}/internal-allow.list\""
  acc_toml_set "${toml}" network.audit file "\"${mount_dir}/run/net/egress-audit.jsonl\""
  acc_toml_drop "${toml}" capacity.disk.volumes
  acc_toml_set "${toml}" capacity.disk node_reserve_mib 0
  acc_toml_set "${toml}" hydration dirs "[\"${data}/hydrated\"]"
  acc_toml_set "${toml}" remote_block sparse_cache_dir "\"${data}/sparse-chunks\""
  acc_toml_set "${toml}" remote_block.range_provider enabled false
  acc_toml_set "${toml}" artifact_storage.origin root "\"${mount_dir}/origin\""
  acc_toml_drop "${toml}" mounts
}

# A template's tables, its start written from the producer's: a JSON string is a TOML basic
# string, so json.dumps writes every value.
aio_table() { # <name> <sentry: true|false>
  python3 -I - "$1" "$2" "${mount_dir}/objects/${manifest}" "${report_dir}/produce.json" \
    "${dev_shm_mib}" "${ready_secs}" <<'PY'
import json
import sys

name, sentry, manifest, report, shm, ready = sys.argv[1:7]
q = json.dumps
with open(report) as handle:
    start = json.load(handle)["start"]
table = f"template.artifacts.{name}"
print()
print(f"[{table}]")
print('backend = "firecracker"')
print("mounts = []")
print(f"[{table}.remote_rootfs]")
print(f"manifest_path = {q(manifest)}")
print(f"[{table}.start]")
print("argv = [" + ", ".join(q(word) for word in start["argv"]) + "]")
print("env = {" + ", ".join(f"{q(k)} = {q(v)}" for k, v in sorted(start["env"].items())) + "}")
print(f"cwd = {q(start.get('cwd') or '/')}")
print(f"user = {q(start.get('user') or 'root')}")
print(f"sentry = {sentry}")
print(f"dev_shm_mib = {int(shm)}")
print(f"[{table}.start.readiness]")
print("period_ms = 500")
print(f"timeout_secs = {int(ready)}")
print('probe = { kind = "http", port = 8080, path = "/v1/ping" }')
PY
}

template_of() { # <mode>
  if [[ "$1" == sentry ]]; then echo aio-sentry; else echo aio; fi
}

cp deploy/agentrund.example.toml "${node_toml}"
acc_node_dirs "${node_toml}" "${mount_dir}/node"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_toml}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
acc_toml_set "${node_toml}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
acc_toml_set "${node_toml}" vmm tools_drive "\"$(readlink -f "${ACC_TOOLS}")\""
acc_toml_set "${node_toml}" artifact_storage root "\"${mount_dir}/artifacts\""
acc_toml_drop "${node_toml}" template.artifacts
acc_toml_set "${node_toml}" network deny_always_file "\"${config}/deny.always\""
acc_toml_set "${node_toml}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
acc_toml_set "${node_toml}" network.native dns_resolver "\"${dns_resolver}\""
acc_native_plane "${node_toml}"
acc_slot_node "${node_toml}" node1
acc_toml_set "${node_toml}" network.probes ipv4_endpoint "\"${probe_v4}\""
acc_toml_set "${node_toml}" network.probes ipv6_endpoint "\"${probe_v6}\""
acc_toml_set "${node_toml}" auth admin_token_file "\"${secrets}/admin-token\""
acc_toml_set "${node_toml}" auth control_token_file "\"${secrets}/control-token\""
acc_ticket_keys "${node_toml}" "${secrets}"
acc_toml_drop "${node_toml}" auth.tenants
local_node_edits "${node_toml}"
printf '\n[[auth.tenants]]\nname = "accept01"\ntoken_file = "%s"\n' "${secrets}/tenant-token" >> "${node_toml}"
for mode in "${mode_list[@]}"; do
  if [[ "${mode}" == sentry ]]; then
    aio_table aio-sentry true >> "${node_toml}"
  else
    aio_table aio false >> "${node_toml}"
  fi
done
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
data_dir=$(data_dir_of "${node_toml}")
"${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1 \
  || acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process did not serve: $(tail -n 3 "${report_dir}/remote.log" | tr '\n' ' ')"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process did not bind: $(tail -n 3 "${report_dir}/net.log" | tr '\n' ' ')"
acc_start_node node "${report_dir}/node.log" env RUST_LOG=agentrun=info,warn "${bin}/agentrund" --config "${node_toml}"
acc_wait_port "${node_port}" node 240 \
  || acc_die "the node did not listen: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"
acc_wait_ready "${node_port}" node 240 \
  || acc_die "the node did not become ready: $(tail -n 3 "${report_dir}/node.log" | tr '\n' ' ')"

# --- helpers ------------------------------------------------------------------------------------

cli() { # <token-file> <arguments...>
  local token="$1"
  shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" \
    --request-timeout-secs "$((ready_secs + 300))" "$@"
}
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"
  shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
admin() { # <method> <path> [JSON body]
  curl -sS --fail-with-body -X "$1" -H "Authorization: Bearer $(cat "${secrets}/admin-token")" \
    -H "content-type: application/json" ${3:+--data "$3"} "${endpoint}$2"
}

creates=0
created=
created_json=
create() { # <label> <create arguments…>: sets `created` and `created_json`
  local label="$1"
  shift
  creates=$((creates + 1))
  created_json="${report_dir}/create-${creates}-${label}.json"
  tenant create "$@" -o json > "${created_json}" 2>> "${report_dir}/cli.log"
  created=$(sandbox_id < "${created_json}")
}

# The probe through the node's ingress, each of its checks a step of the run.
probe() { # <label> <sandbox> <mode> <wait-secs>
  local label="$1" id="$2" mode="$3" wait="$4" ticket="${mount_dir}/ticket" verdict text
  if ! tenant connect "${id}" -o json > "${report_dir}/connect-${label}.json" 2>> "${report_dir}/cli.log"; then
    acc_fail "${label}: no connect ticket"
    return
  fi
  acc_json "${report_dir}/connect-${label}.json" ticket > "${ticket}"
  chmod 0600 "${ticket}"
  while read -r verdict text; do
    case "${verdict}" in
      PASS) acc_pass "${label}: ${text}" ;;
      FAIL) acc_fail "${label}: ${text}" ;;
      *) printf '%s %s\n' "${verdict}" "${text}" >> "${report_dir}/probe-${label}.log" ;;
    esac
  done < <(python3 -I scripts/aio-probe.py --ingress "127.0.0.1:${ingress_port}" --sandbox "${id}" \
    --ticket-file "${ticket}" --mode "${mode}" --wait-secs "${wait}" --stable-secs "${stable_secs}" \
    --report "${report_dir}/probe-${label}.json" 2>> "${report_dir}/probe-${label}.log")
  [[ -f "${report_dir}/probe-${label}.json" ]] || acc_fail "${label}: the probe wrote no report"
}

# --- the decoded disk ---------------------------------------------------------------------------

deadline=$(( $(acc_now_ms) + 900000 ))
until find "${data_dir}/decoded" -maxdepth 1 -name '*.img' -size "${upper_size}c" 2>/dev/null | grep -q .; do
  if (( $(acc_now_ms) >= deadline )); then
    acc_fail "the node holds no decoded disk of ${upper_size} bytes after 900 s; starts are served from the chain"
    break
  fi
  sleep 5
done
(( $(acc_now_ms) < deadline )) && acc_pass "the node holds the disk decoded"

# --- each mode ----------------------------------------------------------------------------------

for mode in "${mode_list[@]}"; do
  template=$(template_of "${mode}")
  started=$(acc_now_ms)
  create "${mode}-boot" --template "${template}" --vcpus "${vcpus}" --mem-mib "${mem_mib}" \
    --ready-timeout-secs "${ready_secs}"
  booted="${created}"
  if [[ -z "${booted}" ]]; then
    acc_fail "${mode}: the boot of ${template} was not created: $(tail -n 2 "${report_dir}/cli.log" | tr '\n' ' ')"
    continue
  fi
  acc_pass "${mode}: ${template} booted to its gateway ready in $(($(acc_now_ms) - started)) ms (${booted})"
  acc_expect "${mode}: the boot is served from the template" template "$(acc_json "${created_json}" served_from)"
  acc_expect "${mode}: the boot started the application" started "$(acc_json "${created_json}" application_start)"
  probe "${mode}-boot" "${booted}" "${mode}" "${ready_secs}"

  succeeds "${mode}: paused" tenant pause "${booted}"
  succeeds "${mode}: resumed" tenant resume "${booted}"
  probe "${mode}-resumed" "${booted}" "${mode}" 60

  # A prepare that names no shape builds at the node's smallest default: name the drill's.
  started=$(acc_now_ms)
  if admin POST "/v1/templates/${template}/startup" "{\"vcpus\":${vcpus},\"mem_mib\":${mem_mib}}" \
      > "${report_dir}/startup-${mode}.json" 2>> "${report_dir}/cli.log"; then
    acc_pass "${mode}: a startup snapshot at ${vcpus} vCPUs and ${mem_mib} MiB built in $(($(acc_now_ms) - started)) ms"
  else
    acc_fail "${mode}: the startup snapshot was not built: $(tail -c 300 "${report_dir}/startup-${mode}.json")"
  fi
  started=$(acc_now_ms)
  create "${mode}-restore" --template "${template}" --startup
  restored="${created}"
  if [[ -n "${restored}" ]]; then
    acc_pass "${mode}: restored in $(($(acc_now_ms) - started)) ms (${restored})"
    acc_expect "${mode}: the restore is served from the snapshot" snapshot "$(acc_json "${created_json}" served_from)"
    acc_expect "${mode}: the restore restored the application" restored "$(acc_json "${created_json}" application_start)"
    probe "${mode}-restored" "${restored}" "${mode}" 60
    succeeds "${mode}: the restored sandbox deleted" tenant delete "${restored}"
  else
    acc_fail "${mode}: the restore was not created: $(tail -n 2 "${report_dir}/cli.log" | tr '\n' ' ')"
  fi
  succeeds "${mode}: the booted sandbox deleted" tenant delete "${booted}"
done

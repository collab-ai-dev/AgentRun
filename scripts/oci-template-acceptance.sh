#!/usr/bin/env bash
# Public images as templates, on one standalone node.
#
# For each --oci NAME=LAYOUT, timed: the producer (agentrun-oci-template) turns the layout's one
# image into an overlay root, its writable disk must pass `e2fsck -fn`, and the encoder
# (agentrun-remote-image encode-overlay) writes its objects for tenant accept01. The first
# template goes in the node file; the rest are registered through the node's admin route
# (PUT /v1/templates/<name>), because the CLI does not reach admin routes. Each sandbox's root is
# `overlay overlay`, the tools drive's busybox runs in it whether or not the image has a shell, and
# its --check passes before and after a pause and resume.
#
# A --check COMMAND is run by the tools drive's busybox, which runs its own applet for any name it
# has one for: name an image's program that shares one (dpkg, ps) by its path.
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
usage: scripts/oci-template-acceptance.sh --image FILE --mount DIR --oci NAME=LAYOUT [--oci …]
         [--check NAME=COMMAND …] [--tools IMAGE] [--firecracker BINARY] [--kernel VMLINUX]
         [--probe-v4 HOST:PORT] [--probe-v6 [ADDR]:PORT] [--dns-resolver ADDR:PORT]
         [--size SIZE] [--template-size SIZE] [--port-base PORT] [--report-dir DIR] [--no-build]

  --image FILE         scratch filesystem image to create; must not exist
  --mount DIR          where it is mounted; absent or empty, at most 46 bytes
  --oci NAME=LAYOUT    an OCI layout holding exactly one image; NAME is [a-z0-9][a-z0-9-]*
  --check NAME=CMD     a command the tools drive's busybox runs in NAME's sandbox
  --size SIZE          scratch filesystem size (16G)
  --template-size SIZE each template's writable disk (2G)
  --port-base PORT     node API; +1 the node ingress; +2 checked free (2745 + 1000 x slot)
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
size=16G
template_size=2G
port_base=
report_dir=
no_build=0
oci_names=()
oci_layouts=()
check_names=()
check_commands=()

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
    --size) size="${2:-}"; shift 2 || usage ;;
    --template-size) template_size="${2:-}"; shift 2 || usage ;;
    --port-base) port_base="${2:-}"; shift 2 || usage ;;
    --report-dir) report_dir="${2:-}"; shift 2 || usage ;;
    --no-build) no_build=1; shift ;;
    --oci)
      [[ "${2:-}" == *=* ]] || usage
      oci_names+=("${2%%=*}")
      oci_layouts+=("${2#*=}")
      shift 2
      ;;
    --check)
      [[ "${2:-}" == *=* ]] || usage
      check_names+=("${2%%=*}")
      check_commands+=("${2#*=}")
      shift 2
      ;;
    *) usage ;;
  esac
done

acc_slot_claim 1
[[ -n "${port_base}" ]] || port_base=$(acc_slot_port 2745)
[[ -n "${image}" && -n "${mount_dir}" && -n "${firecracker}" && -n "${kernel}" && -n "${tools}" ]] || usage
[[ -n "${probe_v4}" && -n "${probe_v6}" && -n "${dns_resolver}" ]] || usage
(( ${#oci_names[@]} > 0 )) || usage
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( port_base > 0 && port_base + 2 < 65536 )) || usage
for name in "${oci_names[@]}"; do
  [[ "${name}" =~ ^[a-z0-9][a-z0-9-]*$ ]] || usage
done
for name in "${check_names[@]}"; do
  acc_index_of "${name}" "${oci_names[@]}" > /dev/null || usage
done
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir=$(mktemp -d /tmp/oci-template-acceptance.XXXXXX)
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
for i in "${!oci_names[@]}"; do
  acc_require_file "--oci ${oci_names[$i]}" "${oci_layouts[$i]}/index.json"
done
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
  acc_note "RESULT  oci-template acceptance passed; report in ${report_dir}"
  exit 0
}

acc_scratch_create "${image}" "${mount_dir}" "${size}"
trap teardown EXIT
mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config}" \
  "${mount_dir}/templates" "${mount_dir}/objects" "${mount_dir}/origin"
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

# --- helpers ------------------------------------------------------------------------------------

cli() { # <token-file> <arguments...>
  local token="$1"
  shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"
  shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}
busybox=/run/agentrun-tools/bin/busybox

# The node's admin route; the client bypasses any HTTP proxy and waits as long as a registration
# that reads a large manifest may take.
register() { # <name> <manifest path>
  python3 -I - "${endpoint}/v1/templates/$1" "${secrets}/admin-token" "$2" <<'PY'
import json
import sys
import urllib.error
import urllib.request

url, token_file, manifest = sys.argv[1:4]
with open(token_file) as handle:
    token = handle.read().strip()
body = json.dumps({"backend": "firecracker", "rootfs": {"path": manifest}, "mounts": []}).encode()
request = urllib.request.Request(
    url, data=body, method="PUT",
    headers={"Authorization": f"Bearer {token}", "content-type": "application/json"},
)
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
try:
    with opener.open(request, timeout=1800) as answer:
        print(answer.status, answer.read().decode())
except urllib.error.HTTPError as error:
    print(error.code, error.read().decode())
    sys.exit(1)
PY
}

# The shipped example names a production host: a TLS identity, its disks as volumes, a host
# reserve larger than a scratch, its own paths and addresses. A drill's node serves cleartext on
# loopback and keeps everything it writes on its scratch.
local_node_edits() { # <toml>
  local toml="$1" data
  data=$(python3 -I -c 'import sys, tomllib; c = tomllib.load(open(sys.argv[1], "rb"))["node"]; print((c.get("data_dirs") or [c["system_dir"]])[0])' "${toml}")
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

template_table() { # <toml> <name> <manifest path>
  printf '\n[template.artifacts.%s]\nbackend = "firecracker"\nmounts = []\n\n[template.artifacts.%s.remote_rootfs]\nmanifest_path = "%s"\n' \
    "$2" "$2" "$3" >> "$1"
}

# --- produce and encode every image -------------------------------------------------------------

manifests=()
for i in "${!oci_names[@]}"; do
  name="${oci_names[$i]}"
  layout="${oci_layouts[$i]}"
  out="${mount_dir}/templates/${name}"
  images=$(python3 -I -c 'import json, sys; print(len([m for m in json.load(open(sys.argv[1]))["manifests"] if "io.containerd.manifest.subject" not in (m.get("annotations") or {})]))' "${layout}/index.json")
  acc_expect "${name}: the layout holds one image" 1 "${images}"
  started=$(acc_now_ms)
  # agentrun-oci-template makes EROFS layers only and takes no --filesystem.
  if ! "${bin}/agentrun-oci-template" --layout "${layout}" --size "${template_size}" --output "${out}" \
      > "${report_dir}/${name}.produce.json" 2> "${report_dir}/${name}.produce.log"; then
    acc_fail "${name}: the producer failed: $(tail -n 2 "${report_dir}/${name}.produce.log" | tr '\n' ' ')"
    manifests+=("")
    continue
  fi
  produced=$(acc_now_ms)
  report="${report_dir}/${name}.produce.json"
  acc_pass "${name}: produced in $((produced - started)) ms ($(acc_json "${report}" image_layers) image layers, $(acc_json "${report}" entries) entries)"
  # The producer writes the loopback names where the image's /etc/hosts names no localhost, and
  # keeps an image's own that does (alpine's): either way the template's file names it.
  hosts="$(acc_json "${report}" hosts)"
  case "${hosts}" in
    written | image) acc_pass "${name}: the template's /etc/hosts names localhost (${hosts})" ;;
    *) acc_fail "${name}: the template's /etc/hosts: expected written or image," \
        "got ${hosts:-nothing}" ;;
  esac
  upper="${out}/$(acc_json "${report}" upper file)"
  if e2fsck -fn "${upper}" > "${report_dir}/${name}.e2fsck.log" 2>&1; then
    acc_pass "${name}: e2fsck -fn upper.ext4 is clean"
  else
    acc_fail "${name}: e2fsck -fn upper.ext4: $(tail -n 2 "${report_dir}/${name}.e2fsck.log" | tr '\n' ' ')"
  fi
  for erofs in "${out}"/*.erofs; do
    [[ -f "${erofs}" ]] || continue
    bytes=$(stat -c %s "${erofs}")
    acc_expect "${name}: $(basename "${erofs}") is whole 2 MiB units" 0 "$((bytes % 2097152))"
  done
  layer_args=()
  while IFS= read -r file; do
    layer_args+=(--layer "${out}/${file}")
  done < <(python3 -I -c 'import json, sys; [print(l["file"]) for l in json.load(open(sys.argv[1]))["layers"]]' "${report}")
  metadata=$(python3 -I -c 'import json, sys; m = json.load(open(sys.argv[1])).get("metadata"); print(m["file"] if m else "")' "${report}")
  [[ -n "${metadata}" ]] && layer_args+=(--metadata "${out}/${metadata}")
  started=$(acc_now_ms)
  if "${bin}/agentrun-remote-image" encode-overlay "${layer_args[@]}" --upper "${upper}" \
      --out "${mount_dir}/objects" --tenant "${ACC_OVERLAY_TENANT:-accept01}" \
      > "${report_dir}/${name}.encode.json" 2> "${report_dir}/${name}.encode.log"; then
    digest=$(acc_json "${report_dir}/${name}.encode.json" manifest_digest)
    acc_pass "${name}: encoded in $(($(acc_now_ms) - started)) ms (${digest})"
    manifests+=("${mount_dir}/objects/${digest}")
  else
    acc_fail "${name}: the encoder failed: $(tail -n 2 "${report_dir}/${name}.encode.log" | tr '\n' ' ')"
    manifests+=("")
  fi
done
[[ -n "${manifests[0]}" ]] || acc_die "the first image made no template; the node has nothing to serve"

# --- the node -----------------------------------------------------------------------------------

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
template_table "${node_toml}" "${oci_names[0]}" "${manifests[0]}"
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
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

for i in "${!oci_names[@]}"; do
  (( i > 0 )) || continue
  name="${oci_names[$i]}"
  [[ -n "${manifests[$i]}" ]] || continue
  started=$(acc_now_ms)
  if answer=$(register "${name}" "${manifests[$i]}" 2>&1); then
    acc_expect "${name}: registered through the admin route ($(($(acc_now_ms) - started)) ms)" 201 "${answer%% *}"
  else
    acc_fail "${name}: the admin route refused the registration: ${answer}"
    manifests[i]=""
  fi
  printf '%s\n' "${answer}" >> "${report_dir}/cli.log"
done

# --- a sandbox of each ----------------------------------------------------------------------------

root_of() { # <sandbox>: the root's source and type
  tenant exec "$1" -- "${busybox}" cat /proc/self/mounts 2>> "${report_dir}/cli.log" \
    | awk '$2 == "/" { line = $1 " " $3 } END { print line }'
}

run_check() { # <name> <sandbox> <when>
  local name="$1" id="$2" when="$3" index command output
  index=$(acc_index_of "${name}" "${check_names[@]}") || return 0
  command="${check_commands[$index]}"
  if output=$(tenant exec "${id}" -- "${busybox}" sh -c "${command}" 2>&1); then
    acc_pass "${name}: its check passes ${when} ($(printf '%s' "${output}" | tail -n 1))"
  else
    acc_fail "${name}: its check fails ${when}: $(printf '%s' "${output}" | tail -n 2 | tr '\n' ' ')"
  fi
  printf '%s %s: %s\n' "${name}" "${when}" "${output}" >> "${report_dir}/cli.log"
}

for i in "${!oci_names[@]}"; do
  name="${oci_names[$i]}"
  [[ -n "${manifests[$i]}" ]] || continue
  started=$(acc_now_ms)
  created=$(tenant create --template "${name}" --vcpus 1 --mem-mib 512 -o json 2>> "${report_dir}/cli.log")
  printf '%s\n' "${created}" > "${report_dir}/${name}.create.json"
  id=$(printf '%s' "${created}" | sandbox_id)
  if [[ -z "${id}" ]]; then
    acc_fail "${name}: a sandbox of it was not created"
    continue
  fi
  acc_pass "${name}: created ${id} in $(($(acc_now_ms) - started)) ms"
  acc_expect "${name}: served from the template" template "$(acc_json "${report_dir}/${name}.create.json" served_from)"
  acc_expect "${name}: its root" "overlay overlay" "$(root_of "${id}")"
  acc_expect "${name}: the tools drive's busybox runs in it" busybox-runs \
    "$(tenant exec "${id}" -- "${busybox}" sh -c 'echo busybox-runs' 2>> "${report_dir}/cli.log")"
  run_check "${name}" "${id}" "before a pause"
  succeeds "${name}: paused" tenant pause "${id}"
  succeeds "${name}: resumed" tenant resume "${id}"
  acc_expect "${name}: its root after the resume" "overlay overlay" "$(root_of "${id}")"
  run_check "${name}" "${id}" "after a pause and resume"
  succeeds "${name}: deleted" tenant delete "${id}"
done

#!/usr/bin/env bash
# The node's four disk pressure bands, with a real ballast on a filesystem of the drill's own.
#
# What a node refuses, evicts and must keep as its disk fills. A standalone node has no durable
# origin, so everything it fetched is authoritative and none of it may be evicted: the hardest
# assertion is a negative one. Each band is entered from the band above and filled to its middle;
# a fill at the edge of a band reads as the band above.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT. A
# failed step never stops the run; only a missing precondition does, and a fill the drill cannot
# set up is one. The exit status is 1 when any step failed.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/disk-pressure-acceptance.sh --image FILE --mount DIR [options]

  --image FILE              scratch filesystem image to create; must not exist
  --mount DIR               where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY      the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX          the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE             tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE            template image: a plain ext4 image that carries no agent ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT      a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT    a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --size SIZE               scratch filesystem size (4G)
  --port-base PORT          first of three loopback ports (2690 + 1000 x the slot)
  --report-dir DIR          summary, logs and configuration (mktemp -d /tmp/disk-pressure-acceptance.XXXXXX)
  --no-build                use the release binaries as they are
EOF
  exit 2
}

image=""
mount_dir=""
firecracker="${AGENTRUN_FIRECRACKER:-}"
kernel="${AGENTRUN_KERNEL:-}"
tools="${AGENTRUN_TOOLS:-}"
rootfs="${AGENTRUN_ROOTFS:-}"
probe_v4="${AGENTRUN_PROBE_V4:-}"
probe_v6="${AGENTRUN_PROBE_V6:-}"
dns_resolver="${AGENTRUN_DNS_RESOLVER:-}"
size="4G"
port_base=""
report_dir=""
build=1

while (( $# > 0 )); do
  case "$1" in
    --image) (( $# >= 2 )) || usage; image="$2"; shift 2 ;;
    --mount) (( $# >= 2 )) || usage; mount_dir="$2"; shift 2 ;;
    --firecracker) (( $# >= 2 )) || usage; firecracker="$2"; shift 2 ;;
    --kernel) (( $# >= 2 )) || usage; kernel="$2"; shift 2 ;;
    --tools) (( $# >= 2 )) || usage; tools="$2"; shift 2 ;;
    --rootfs) (( $# >= 2 )) || usage; rootfs="$2"; shift 2 ;;
    --probe-v4) (( $# >= 2 )) || usage; probe_v4="$2"; shift 2 ;;
    --probe-v6) (( $# >= 2 )) || usage; probe_v6="$2"; shift 2 ;;
    --dns-resolver) (( $# >= 2 )) || usage; dns_resolver="$2"; shift 2 ;;
    --size) (( $# >= 2 )) || usage; size="$2"; shift 2 ;;
    --port-base) (( $# >= 2 )) || usage; port_base="$2"; shift 2 ;;
    --report-dir) (( $# >= 2 )) || usage; report_dir="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    *) usage ;;
  esac
done

# One plane of the host, before anything else touches it; the ports move with the slot.
acc_slot_claim 1 || acc_die "no plane of this host could be claimed"
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2690)"

for value in "${image}" "${mount_dir}" "${firecracker}" "${kernel}" "${tools}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n "${value}" ]] || usage
done
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/disk-pressure-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
transport_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
scratch_fs="${ACC_SCRATCH_FS:-ext4}"
ballast="${mount_dir}/ballast"

# The bands as the node file states them, and how far below where a level is entered it is left.
evict_above=0.85  high_above=0.90  refuse_above=0.95  evict_to=0.75  leave_margin=0.02
fills="$(python3 -c '
import sys
evict, high, refuse, margin = (float(v) for v in sys.argv[1:])
print("%.4f %.4f" % ((high + refuse - margin) / 2, (evict + high - margin) / 2))
' "${evict_above}" "${high_above}" "${refuse_above}" "${leave_margin}")"
read -r high_fill elevated_fill <<< "${fills}"
critical_fill=0.97

if [[ "${scratch_fs}" == xfs ]]; then
  acc_require_host curl openssl python3 fuser ss mount fallocate df xfs_spaceman
else
  acc_require_host curl openssl python3 fuser ss mount fallocate df
fi
acc_require_agentrun_runtime "${firecracker}" "${kernel}" || acc_die "the Firecracker and kernel pair is not this tree's"
firecracker="${ACC_FIRECRACKER:-${firecracker}}"
kernel="${ACC_KERNEL:-${kernel}}"
acc_require_file "--tools" "${tools}"
acc_require_file "--rootfs" "${rootfs}"
acc_require_socket_fit "${mount_dir}"

for port in "${node_port}" "${ingress_port}" "${transport_port}"; do
  acc_port_free "${port}" || acc_die "port ${port} is in use; choose another --port-base"
done
for target in "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  acc_reachable "${target}" || acc_die "${target} is not reachable; creates would be refused"
done

# The last lines of a log, as plain text.
nf_tail() { # <log> <lines>
  acc_log_plain "$1" 2>/dev/null | tail -n "$2" | tr '\n' ' '
}

if (( build )); then
  if ! cargo build --release -p agentrun-daemon -p agentrun-image-tools -p agentrun-cli \
    > "${report_dir}/build.log" 2>&1; then
    acc_die "release build failed: $(tail -n 3 "${report_dir}/build.log" | tr '\n' ' ')"
  fi
fi

teardown() {
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  acc_check_exit_log node
  acc_check_exit_log node-remote
  acc_check_exit_log node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  if (( ${ACC_FAILURES:-0} > 0 )); then
    acc_note "RESULT ${ACC_FAILURES} step(s) failed; report in ${report_dir}"
    exit 1
  fi
  acc_note "RESULT disk pressure acceptance passed; report in ${report_dir}"
  exit 0
}

# A run that dies before it made the scratch has nothing to tear down.
acc_scratch_create "${image}" "${mount_dir}" "${size}" || acc_die "cannot make the scratch filesystem ${image} at ${mount_dir}"
trap teardown EXIT
# Every path the node file names is absolute: the scratch as it was mounted.
mount_dir="${ACC_SCRATCH_MOUNT}"
secrets="${mount_dir}/secrets"
config_dir="${mount_dir}/config"
node_toml="${config_dir}/node.toml"
data_dir="${mount_dir}/node"

mkdir -p "${mount_dir}/node" "${mount_dir}/artifacts" "${secrets}" "${config_dir}"
chmod 0700 "${secrets}"

# The runtime profile's AGENTRUN_CONFIG names another deployment's node.
if ! env -u AGENTRUN_CONFIG AGENTRUN_DATA_DIR="${mount_dir}/node" \
  AGENTRUN_ARTIFACT_ROOT="${mount_dir}/artifacts" scripts/doctor.sh > "${report_dir}/doctor.log" 2>&1; then
  acc_die "scripts/doctor.sh failed: $(grep -E '^FAIL' "${report_dir}/doctor.log" | tr '\n' ' ')"
fi

cp --reflink=auto "${rootfs}" "${mount_dir}/rootfs.ext4" && chmod 0444 "${mount_dir}/rootfs.ext4" \
  || acc_die "cannot copy ${rootfs} onto the scratch"
acc_stage_tools "${tools}" "${mount_dir}" || acc_die "cannot stage the tools drive ${tools}"
tools="${ACC_TOOLS:-${tools}}"
for name in admin-token control-token tenant-token ingress-forwarding-key; do
  acc_secret "${secrets}/${name}"
done
cp deploy/deny.always.example "${config_dir}/deny.always"

# The shipped example names a production host: a TLS identity, its disks as volumes, a host
# reserve larger than a scratch, its own paths and addresses. A drill's node serves cleartext on
# loopback and keeps everything it writes on its scratch. With no origin, the node is a
# standalone one whose fetched objects are all authoritative.
nf_fit_node_file() { # <node file>
  local file="$1"
  acc_toml_set "${file}" api transport '"loopback-cleartext"'
  acc_toml_set "${file}" api advertise "\"127.0.0.1:${node_port}\""
  acc_toml_drop "${file}" tls
  acc_toml_set "${file}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${file}" network.ingress.tls
  : > "${config_dir}/internal-allow.list"
  acc_toml_set "${file}" network internal_allow_file "\"${config_dir}/internal-allow.list\""
  acc_toml_set "${file}" network.audit file "\"${data_dir}/egress-audit.jsonl\""
  acc_toml_drop "${file}" capacity.disk.volumes
  acc_toml_set "${file}" capacity.disk node_reserve_mib 0
  acc_toml_set "${file}" hydration dirs '[]'
  acc_toml_set "${file}" remote_block sparse_cache_dir "\"${data_dir}/sparse-chunks\""
  acc_toml_set "${file}" remote_block.range_provider bind_addr "\"127.0.0.1:${transport_port}\""
  acc_toml_drop "${file}" artifact_storage.origin
}

cp deploy/agentrund.example.toml "${node_toml}"
nf_fit_node_file "${node_toml}"
acc_node_dirs "${node_toml}" "${data_dir}"
acc_toml_set "${node_toml}" node run_dir "\"${mount_dir}/run\""
acc_toml_set "${node_toml}" api listen "\"127.0.0.1:${node_port}\""
acc_toml_set "${node_toml}" vmm.firecracker binary "\"$(readlink -f "${firecracker}")\""
acc_toml_set "${node_toml}" vmm.firecracker kernel "\"$(readlink -f "${kernel}")\""
acc_toml_set "${node_toml}" vmm tools_drive "\"$(readlink -f "${tools}")\""
acc_toml_set "${node_toml}" artifact_storage root "\"${mount_dir}/artifacts\""
acc_toml_drop "${node_toml}" template.artifacts
acc_toml_set "${node_toml}" network deny_always_file "\"${config_dir}/deny.always\""
acc_toml_set "${node_toml}" network.ingress listen "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress advertise "\"127.0.0.1:${ingress_port}\""
acc_toml_set "${node_toml}" network.ingress forwarded_metadata_key_file "\"${secrets}/ingress-forwarding-key\""
acc_toml_set "${node_toml}" network.native dns_resolver "\"${dns_resolver}\""
mkdir -p "${config_dir}/egress-policies"
acc_native_plane "${node_toml}"
acc_slot_node "${node_toml}" node1
acc_toml_set "${node_toml}" network.probes ipv4_endpoint "\"${probe_v4}\""
acc_toml_set "${node_toml}" network.probes ipv6_endpoint "\"${probe_v6}\""
acc_toml_set "${node_toml}" auth admin_token_file "\"${secrets}/admin-token\""
acc_toml_set "${node_toml}" auth control_token_file "\"${secrets}/control-token\""
acc_ticket_keys "${node_toml}" "${secrets}"
acc_toml_drop "${node_toml}" auth.tenants
# The bands, and a sweep often enough that a pressure change is seen within one.
acc_toml_set "${node_toml}" capacity.disk evict_above "${evict_above}"
acc_toml_set "${node_toml}" capacity.disk high_above "${high_above}"
acc_toml_set "${node_toml}" capacity.disk refuse_above "${refuse_above}"
acc_toml_set "${node_toml}" capacity.disk evict_to "${evict_to}"
acc_toml_set "${node_toml}" lifecycle sweep_interval_secs 2
printf '\n[[auth.tenants]]\nname = "accept01"\ntoken_file = "%s"\n' "${secrets}/tenant-token" >> "${node_toml}"
acc_overlay_template "${node_toml}" acceptance "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
  || acc_die "cannot make the acceptance overlay template"
acc_toml_valid "${node_toml}" || acc_die "the node file does not parse"
if ! "${bin}/agentrund" --config "${node_toml}" --check > "${report_dir}/check.log" 2>&1; then
  acc_die "agentrund refuses the configuration: $(tail -n 2 "${report_dir}/check.log" | tr '\n' ' ')"
fi

acc_start_remote node "${report_dir}/remote.log" "${bin}/agentrund" "${node_toml}"
acc_wait_remote "${mount_dir}/run" node-remote 120 \
  || acc_die "the remote process does not serve: $(nf_tail "${report_dir}/remote.log" 3)"
acc_start_net node "${report_dir}/net.log" "${bin}/agentrund" "${node_toml}"
acc_wait_net "${mount_dir}/run" node-net 60 \
  || acc_die "the network process does not listen: $(nf_tail "${report_dir}/net.log" 3)"
acc_start_node node "${report_dir}/node.log" env RUST_LOG="agentrun=info,warn" \
  "${bin}/agentrund" --config "${node_toml}"
acc_wait_port "${node_port}" node 240 \
  || acc_die "the node does not listen on ${node_port}: $(nf_tail "${report_dir}/node.log" 3)"
# Listening is not serving: the first step creates at once.
acc_wait_ready "${node_port}" node 240 \
  || acc_die "the node is not ready: $(nf_tail "${report_dir}/node.log" 3)"
# The node decodes the template's image to a local file some time after it starts serving; a
# fill or a byte count taken while that write is in flight is wrong.
acc_wait_overlay_decoded "${report_dir}/node.log" \
  || { acc_note "the acceptance overlay was never decoded: a byte count would be wrong"; exit 1; }

cli() { # <token-file> <arguments...>
  local token="$1"; shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
# Every tenant command is one of the CLI's sandbox group.
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
sandbox_id() { grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" | head -1; }
succeeds() { # <description> <command...>
  local description="$1"; shift
  if "$@" >> "${report_dir}/cli.log" 2>&1; then acc_pass "${description}"; else acc_fail "${description}"; fi
}

# A create; the new sandbox's ID in ${created}, empty when it was refused.
created=""
create() { # <what> <create arguments...>
  local what="$1" out; shift
  out="$(tenant create "$@" 2>&1)"
  printf '%s\n' "${out}" >> "${report_dir}/cli.log"
  created="$(sandbox_id <<< "${out}")"
  if [[ -n "${created}" ]]; then
    acc_pass "${what}: ${created}"
  else
    acc_fail "${what}: $(tail -n 1 <<< "${out}")"
  fi
}

# One family of the control process's metrics, its samples summed; `absent` where none is served.
metric() { # <family> [text every sample's labels must hold]
  curl -sS -H "Authorization: Bearer $(cat "${secrets}/control-token")" "${endpoint}/metrics" \
    2>> "${report_dir}/cli.log" | python3 -c '
import sys

family = sys.argv[1]
label = sys.argv[2] if len(sys.argv) > 2 else ""
total = None
for line in sys.stdin:
    if line.startswith("#") or not line.strip():
        continue
    parts = line.split()
    if len(parts) < 2:
        continue
    key = parts[0] if "}" not in line else line[: line.rindex("}") + 1]
    value = line[len(key):].split()[0]
    if key.split("{", 1)[0] != family or label not in key:
        continue
    try:
        total = (total or 0.0) + float(value)
    except ValueError:
        continue
if total is None:
    print("absent")
elif total == int(total):
    print(int(total))
else:
    print(total)
' "$@"
}

# The band the node reports: 0 normal, 1 elevated, 2 high, 3 critical. Says how long it took to
# appear, so a slow sweep shows in the report rather than as a bare failure.
await_pressure() { # <code>
  local wanted="$1" level="" start i
  start="$(acc_now_ms)"
  for (( i = 0; i < 60; i++ )); do
    level="$(metric agentrun_disk_pressure)"
    [[ "${level}" == "${wanted}" ]] && break
    sleep 0.5
  done
  acc_expect "the node's disk pressure, read after $(( $(acc_now_ms) - start )) ms" "${wanted}" "${level}"
  acc_note "the node reads its disk as $(metric agentrun_disk_used_ppm) ppm used"
}

# The checkpoints' bytes on the data directory.
checkpoint_bytes() {
  du -sb "${data_dir}/snapshots" 2>/dev/null | cut -f1
}

# Fills the scratch to <fraction> of its size with one ballast file, measured as the filesystem
# counts it. Blocks a filesystem counts as used that no file holds yet (ext4's reserved for dirty
# data, XFS's past a file's end and in a reflinked file's copy-on-write fork) are given back as
# the data is written, so the fill syncs this filesystem first (a host-wide sync waits on every
# block device, and one whose server is gone never answers), measures again after the ballast
# lands, and takes up to three tries. A fill it cannot set up is a setup failure.
fill_to() { # <fraction>
  local fraction="$1" try held size avail target used_ppm=0 wanted_ppm
  wanted_ppm="$(python3 -c 'import sys; print(round(float(sys.argv[1]) * 1000000))' "${fraction}")"
  for (( try = 1; try <= 3; try++ )); do
    sync -f "${mount_dir}"
    if [[ "${scratch_fs}" == xfs ]]; then
      xfs_spaceman -c "prealloc -m 0" "${mount_dir}" >> "${report_dir}/fill.log" 2>&1 \
        || acc_die "xfs_spaceman cannot give back the scratch's preallocated blocks"
    fi
    held="$(stat -c %s "${ballast}" 2>/dev/null || echo 0)"
    read -r size avail <<< "$(df -B1 --output=size,avail "${mount_dir}" | tail -n 1)"
    target="$(python3 -c '
import sys
total, fraction, used, held = int(sys.argv[1]), float(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
print(max(0, int(total * fraction) - used + held))
' "${size}" "${fraction}" "$(( size - avail ))" "${held}")"
    rm -f "${ballast}"
    if (( target > 0 )) && ! fallocate -l "${target}" "${ballast}" 2>> "${report_dir}/fill.log"; then
      acc_note "fill to ${fraction}, try ${try}: fallocate of ${target} bytes failed"
      continue
    fi
    sync -f "${mount_dir}"
    read -r size avail <<< "$(df -B1 --output=size,avail "${mount_dir}" | tail -n 1)"
    used_ppm=$(( (size - avail) * 1000000 / size ))
    acc_note "fill to ${fraction}, try ${try}: a ballast of ${target} bytes; the filesystem is ${used_ppm} ppm used"
    # Nothing left to take away: an empty fill is whatever the node itself holds.
    (( wanted_ppm == 0 && target == 0 )) && return 0
    (( used_ppm >= wanted_ppm - 5000 && used_ppm <= wanted_ppm + 5000 )) && return 0
  done
  acc_die "cannot fill the scratch to ${fraction}: ${used_ppm} ppm used after three tries"
}

# A tenant command the node must refuse as retryable capacity, its standard error naming both
# texts. One attempt: the CLI would otherwise follow the refusal's retry advice.
refused() { # <what> <text> <text> <sandbox arguments...>
  local what="$1" first="$2" second="$3" id
  shift 3
  if tenant --attempts 1 "$@" > "${report_dir}/refusal.out" 2> "${report_dir}/refusal.err"; then
    cat "${report_dir}/refusal.out" "${report_dir}/refusal.err" >> "${report_dir}/cli.log"
    acc_fail "${what} was admitted"
    id="$(sandbox_id < "${report_dir}/refusal.out")"
    if [[ "$1" == create && -n "${id}" ]]; then
      tenant delete "${id}" >> "${report_dir}/cli.log" 2>&1
    fi
    return
  fi
  cat "${report_dir}/refusal.out" "${report_dir}/refusal.err" >> "${report_dir}/cli.log"
  if grep -qF "${first}" "${report_dir}/refusal.err" && grep -qF "${second}" "${report_dir}/refusal.err"; then
    acc_pass "${what} is refused: ${first}, ${second}"
  else
    acc_fail "${what} is refused otherwise than with ${first} and ${second}: $(tail -n 1 "${report_dir}/refusal.err")"
  fi
}
refused_for_disk() { # <what> <sandbox arguments...>
  local what="$1"; shift
  refused "${what}" "503 capacity_unavailable" "refusal watermark" "$@"
}

acc_note "normal: two sandboxes, one paused over a probe it wrote"
await_pressure 0
create "a create at normal pressure (paused)" --template acceptance --vcpus 1 --mem-mib 512
paused="${created}"
create "a create at normal pressure (running)" --template acceptance --vcpus 1 --mem-mib 512
running="${created}"
probe_sum="$(tenant exec "${paused}" -- sh -c \
  'head -c 16777216 /dev/urandom > /root/probe && sync && md5sum /root/probe' 2>> "${report_dir}/cli.log" \
  | cut -d' ' -f1)"
if [[ "${probe_sum}" =~ ^[0-9a-f]{32}$ ]]; then
  acc_pass "a 16 MiB random probe in ${paused}: md5 ${probe_sum}"
else
  acc_fail "the 16 MiB probe write in ${paused} answered '${probe_sum}'"
fi
succeeds "pause ${paused}" tenant pause "${paused}"
checkpoint="$(checkpoint_bytes)"
acc_note "the paused sandbox's checkpoint: ${checkpoint} bytes"

acc_note "critical: filled to ${critical_fill}"
fill_to "${critical_fill}"
await_pressure 3
refused_for_disk "a create at critical pressure" create --template acceptance --vcpus 1 --mem-mib 512
refused_for_disk "a pause of the running sandbox at critical pressure" pause "${running}"
refused_for_disk "a resume of the paused sandbox at critical pressure" resume "${paused}"
succeeds "a running sandbox keeps serving at critical pressure" tenant exec "${running}" -- true
acc_expect "the paused sandbox's checkpoint at critical pressure" "${checkpoint}" "$(checkpoint_bytes)"
# What the node can make again it may evict; a tenant's checkpoint it may not.
acc_note "the node has evicted $(metric agentrun_disk_evicted_bytes_total) bytes"

acc_note "high: filled to ${high_fill}"
fill_to "${high_fill}"
await_pressure 2
refused "a best-effort create at high pressure" "503 capacity_unavailable" \
  "HOST_PRESSURE: the host is at high pressure" create --template acceptance --vcpus 1 --mem-mib 512 --class best-effort
create "a latency-sensitive create at high pressure" --template acceptance --vcpus 1 --mem-mib 512 --class latency-sensitive
[[ -n "${created}" ]] && succeeds "delete ${created}" tenant delete "${created}"

acc_note "elevated: filled to ${elevated_fill}"
fill_to "${elevated_fill}"
await_pressure 1
create "a create at elevated pressure" --template acceptance --vcpus 1 --mem-mib 512
[[ -n "${created}" ]] && succeeds "delete ${created}" tenant delete "${created}"
evicted="$(metric agentrun_disk_evicted_bytes_total)"
# A few sweeps' worth of eviction passes over the band, and nothing authoritative goes.
sleep 5
acc_expect "the paused sandbox's checkpoint after eviction passes at elevated pressure" "${checkpoint}" "$(checkpoint_bytes)"
acc_expect "agentrun_disk_evicted_bytes_total after eviction passes at elevated pressure" "${evicted}" \
  "$(metric agentrun_disk_evicted_bytes_total)"

acc_note "normal again: the ballast removed"
fill_to 0
await_pressure 0
succeeds "resume ${paused} at normal pressure" tenant resume "${paused}"
acc_expect "the resumed sandbox kept its disk: the probe's md5" "${probe_sum}" \
  "$(tenant exec "${paused}" -- md5sum /root/probe 2>> "${report_dir}/cli.log" | cut -d' ' -f1)"
succeeds "pause ${running}" tenant pause "${running}"
for id in "${paused}" "${running}"; do
  [[ -n "${id}" ]] && succeeds "delete ${id}" tenant delete "${id}"
done

#!/usr/bin/env bash
# Scratch disks across pauses, forks and boots.
#
# A scratch disk is a drive the guest mounts at a path its create declares, a delta of its own
# over a formatted base the node builds once for each size and filesystem, which no capture that
# may move carries: a local pause keeps the disk, a fork does not, and a boot over the root disk
# gets a fresh one. What a checkpoint keeps of a disk is the sealed delta its hold links: the
# checkpoint directory names every disk's base, kept or dropped.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT. A
# failed step never stops the run; only a missing precondition does. Three steps about a template
# that declares the disk stay in place as `not yet ported` failures, and a fourth when the node's
# perf lines time no scratch phase. Timings go to timings.txt, the node's perf lines to perf.log.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/scratch-disk-acceptance.sh --image FILE --mount DIR [options]

  --image FILE              scratch filesystem image to create; must not exist
  --mount DIR               where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY      the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX          the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE             tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE            template image: a plain ext4 image that carries no agent ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT      a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT    a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --size SIZE               scratch filesystem size (16G)
  --port-base PORT          first of three loopback ports (2790 + 1000 x the slot)
  --report-dir DIR          summary, logs and configuration (mktemp -d /tmp/scratch-disk-acceptance.XXXXXX)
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
size="16G"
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
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2790)"

for value in "${image}" "${mount_dir}" "${firecracker}" "${kernel}" "${tools}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}"; do
  [[ -n "${value}" ]] || usage
done
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/scratch-disk-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
transport_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"

acc_require_host curl openssl python3 fuser ss mkfs.ext4 mount df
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
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  local unported
  unported="$(acc_unported_list)"
  [[ -n "${unported}" ]] && acc_note "RESULT not yet ported: ${unported}"
  if (( ${ACC_FAILURES:-0} > 0 )); then
    acc_note "RESULT ${ACC_FAILURES} step(s) failed; report in ${report_dir}"
    exit 1
  fi
  acc_note "RESULT scratch disk acceptance passed; report in ${report_dir}"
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
# loopback and keeps everything it writes on its scratch.
nf_fit_node_file() { # <node file>
  local file="$1"
  acc_toml_set "${file}" api transport '"loopback-cleartext"'
  acc_toml_set "${file}" api advertise "\"127.0.0.1:${node_port}\""
  acc_toml_drop "${file}" tls
  acc_toml_set "${file}" network.ingress transport '"loopback-cleartext"'
  acc_toml_drop "${file}" network.ingress.tls
  : > "${config_dir}/internal-allow.list"
  acc_toml_set "${file}" network internal_allow_file "\"${config_dir}/internal-allow.list\""
  acc_toml_set "${file}" network.audit file "\"${mount_dir}/run/net/egress-audit.jsonl\""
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
printf '\n[[auth.tenants]]\nname = "accept01"\ntoken_file = "%s"\n' "${secrets}/tenant-token" >> "${node_toml}"
# The image is encoded and published without a template: the drill puts the template itself,
# through the node's admin route, so it controls the request.
acc_overlay_origin "${node_toml}" "${mount_dir}/rootfs.ext4" "${mount_dir}" "${bin}" \
  || acc_die "cannot encode the overlay root"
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
acc_start_node node "${report_dir}/node.log" env RUST_LOG="agentrun=info,perf=debug,warn" \
  "${bin}/agentrund" --config "${node_toml}"
acc_wait_port "${node_port}" node 240 \
  || acc_die "the node does not listen on ${node_port}: $(nf_tail "${report_dir}/node.log" 3)"
# Listening is not serving: the first step creates at once.
acc_wait_ready "${node_port}" node 240 \
  || acc_die "the node is not ready: $(nf_tail "${report_dir}/node.log" 3)"

cli() { # <token-file> <arguments...>
  local token="$1"; shift
  "${bin}/agentrun" --endpoint "${endpoint}" --token-file "${token}" "$@"
}
# Every tenant command is one of the CLI's sandbox group.
tenant() { cli "${secrets}/tenant-token" sandbox "$@"; }
# The node's own template routes, as the admin credential: the CLI's template commands speak to
# an API server's routes, which a standalone node does not serve.
admin() { # <method> <path> [JSON body]
  curl -sS --fail-with-body -X "$1" -H "Authorization: Bearer $(cat "${secrets}/admin-token")" \
    -H "content-type: application/json" ${3:+--data "$3"} "${endpoint}$2"
}
# The CLI has no fork command.
fork() { # <sandbox-id> <count>
  curl -sS --fail-with-body -X POST -H "Authorization: Bearer $(cat "${secrets}/tenant-token")" \
    -H "Idempotency-Key: $(cat /proc/sys/kernel/random/uuid)" -H "content-type: application/json" \
    --data "{\"count\": $2}" "${endpoint}/v1/sandboxes/$1:fork"
}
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

# One fork of one child: the child's ID in ${forked}, the answer in ${fork_answer}.
forked=""
fork_answer=""
fork_once() { # <sandbox-id>
  local status
  fork_answer="$(fork "$1" 1 2>&1)"
  status=$?
  printf '%s\n' "${fork_answer}" >> "${report_dir}/cli.log"
  forked="$(grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" <<< "${fork_answer}" | grep -vxF "$1" | head -n 1)"
  (( status == 0 )) && [[ -n "${forked}" ]]
}

# Runs a command and writes how long it took to timings.txt.
timed() { # <label> <command...>
  local label="$1" start status
  shift
  start="$(acc_now_ms)"
  "$@"
  status=$?
  printf '%s %s ms\n' "${label}" "$(( $(acc_now_ms) - start ))" >> "${report_dir}/timings.txt"
  return "${status}"
}

# A script's standard output in the guest; its standard error goes to cli.log.
in_guest() { # <sandbox-id> <shell script>
  tenant exec "$1" -- sh -c "$2" 2>> "${report_dir}/cli.log"
}

# The newest checkpoint directory of the data directory, with its trailing slash.
newest_snapshot() {
  ls -1td "${data_dir}"/snapshots/*/ 2>/dev/null | head -n 1
}
# Whether a checkpoint keeps what its guest wrote to a drive: its hold, named for its directory,
# links a sealed delta of that drive (<a hold>.d<drive>.cow, or .d<drive>.<attempt>.cow). The
# base a dropped disk stands on is named by the checkpoint all the same, so no file of the
# checkpoint directory tells the two apart.
keeps() { # <checkpoint directory> <drive index>: yes, no, or unknown without a directory or an index
  local hold
  [[ -n "$1" && "$2" =~ ^[0-9]+$ ]] || { echo unknown; return; }
  hold="${data_dir}/deltas/holds/$(basename "$1")"
  if compgen -G "${hold}/*.d$2.cow" > /dev/null || compgen -G "${hold}/*.d$2.*.cow" > /dev/null; then
    echo yes
  else
    echo no
  fi
}
# Whether a checkpoint directory holds a VM's state or memory.
holds_memory() { # <checkpoint directory>: yes or no
  local file
  for file in snapshot.vmstate vmstate.bin memory.bin memory.diff; do
    [[ -n "$1" && -e "$1${file}" ]] && { echo yes; return; }
  done
  echo no
}
# The index of the drive a guest's mount stands on, from its device's name: vda is drive 0, the
# order the VMM attached them in. `unknown` where the mount is not of a virtio disk.
mount_drive() { # <sandbox-id> <mount point>
  local device letters index=0 code i
  device="$(in_guest "$1" "awk -v m=\"$2\" '\$2 == m {d = \$1} END {print d}' /proc/mounts")"
  if [[ ! "${device}" =~ ^/dev/vd([a-z]+)$ ]]; then
    echo unknown
    return
  fi
  letters="${BASH_REMATCH[1]}"
  for (( i = 0; i < ${#letters}; i++ )); do
    printf -v code '%d' "'${letters:i:1}"
    index=$(( index * 26 + code - 96 ))
  done
  echo $(( index - 1 ))
}

# The type of /scratch's mount, waiting up to 15 s for it to be mounted; none when it is not.
scratch_type() { # <sandbox-id>
  local kind="" i
  for (( i = 0; i < 30; i++ )); do
    kind="$(in_guest "$1" 'awk '\''$2 == "/scratch" {t = $3} END {print t}'\'' /proc/mounts')"
    [[ -n "${kind}" ]] && break
    sleep 0.5
  done
  printf '%s\n' "${kind:-none}"
}

# Both / and /scratch keep the node's default, noatime: every guest restored or booted over a
# disk below must keep it so.
expect_noatime() { # <what> <sandbox-id>
  local mounts path option
  mounts="$(in_guest "$2" 'cat /proc/mounts')"
  for path in / /scratch; do
    option="$(awk -v p="${path}" '$2 == p {o = $4; n++} END {if (n) print o; else print "none"}' <<< "${mounts}")"
    if [[ "${option}" != none ]]; then
      option="$(tr ',' '\n' <<< "${option}" | grep -m 1 -xE 'noatime|relatime|strictatime')"
    fi
    acc_expect "$1: ${path} is mounted" noatime "${option:-unstated}"
  done
}

# A fresh clone of the base: its root takes the declared owner and mode again.
expect_fresh_disk() { # <what> <sandbox-id>
  acc_expect "$1: /scratch is" ext4 "$(scratch_type "$2")"
  acc_expect "$1: /scratch/marker" absent "$(in_guest "$2" 'cat /scratch/marker 2>/dev/null || echo absent')"
  acc_expect "$1: the scratch root's owner and mode" nobody:750 "$(in_guest "$2" "stat -c '%U:%a' /scratch")"
  acc_expect "$1: the declared owner writes" mine "$(tenant exec --user nobody "$2" -- \
    sh -c 'echo mine > /scratch/owner-wrote && cat /scratch/owner-wrote' 2>> "${report_dir}/cli.log")"
  expect_noatime "$1" "$2"
}

# The disk the guest wrote, still mounted.
expect_kept_disk() { # <what> <sandbox-id>
  acc_expect "$1: /scratch is" ext4 "$(scratch_type "$2")"
  acc_expect "$1: /scratch/marker" kept "$(in_guest "$2" 'cat /scratch/marker 2>/dev/null || echo absent')"
  expect_noatime "$1" "$2"
}

# The declaration every create sends; the mode goes on the wire as a decimal number.
scratch_mode=$(( 8#750 ))
request="${report_dir}/scratch-create.json"
printf '{"source": {"kind": "boot", "template": "scratchy", "vcpus": 1, "mem_mib": 512}, "mounts": [{"name": "scratch", "guest_path": "/scratch", "source": {"kind": "ephemeral", "size_bytes": 1073741824, "fs": "ext4", "owner": "nobody", "mode": %d}, "snapshot_policy": "excluded"}]}\n' \
  "${scratch_mode}" > "${request}"
template_why="a node's template routes take only provider mount slots, so no template declares a scratch disk; the node builds a base at the first create that names one"
base_image="${data_dir}/scratch-bases/ext4-1g.img"

# ---------------------------------------------------------------------------------------------
acc_note "a create mounts a clone"
acc_unported "put a template with a scratch disk" "${template_why}"
timed template-put succeeds "put the template scratchy, with no mounts" admin PUT /v1/templates/scratchy \
  "{\"backend\": \"firecracker\", \"rootfs\": {\"path\": \"${ACC_OVERLAY_MANIFEST:-}\"}, \"mounts\": []}"
acc_unported "the template put built the base ext4-1g.img" "${template_why}"
acc_unported "the base is read-only" "${template_why}"
acc_wait_overlay_decoded "${report_dir}/node.log" \
  || { acc_note "the scratchy overlay was never decoded: a byte count would be wrong"; exit 1; }
timed create create "a create with a scratch disk" --request "${request}"
id="${created}"
expect_fresh_disk "a fresh create" "${id}"
scratch_kib="$(in_guest "${id}" 'df -k /scratch | tail -n 1' | awk '{print $2}')"
if [[ "${scratch_kib}" =~ ^[0-9]+$ ]] && (( scratch_kib >= 900 * 1024 && scratch_kib <= 1024 * 1024 )); then
  acc_pass "/scratch holds ${scratch_kib} KiB: between 900 MiB and 1 GiB"
else
  acc_fail "/scratch holds '${scratch_kib}' KiB, not between 900 MiB and 1 GiB"
fi
if [[ -e "${base_image}" ]]; then
  acc_note "the base the create built: $(stat -c 'mode %a, %s bytes, %b blocks of %B' "${base_image}")"
fi
# The tools drive is drive 0 and the root's writable disk the drive after it; the scratch disk
# comes after the root's images, which are drives only where the node attaches them as such.
root_drive=1
scratch_drive="$(mount_drive "${id}" /scratch)"
acc_note "the root's writable disk is drive ${root_drive}, the scratch disk drive ${scratch_drive}"
# The drill later tells a kept root from a fresh one by this 777.
succeeds "the guest writes kept to /scratch/marker and opens its root to everyone" \
  tenant exec "${id}" -- sh -c 'echo kept > /scratch/marker && chmod 0777 /scratch && sync'

acc_note "a local pause keeps the disk"
timed pause-local succeeds "a local pause" tenant pause "${id}"
acc_expect "the local pause's checkpoint keeps the scratch disk" yes "$(keeps "$(newest_snapshot)" "${scratch_drive}")"
timed resume-local succeeds "resume from the local pause" tenant resume "${id}"
expect_kept_disk "after a local pause" "${id}"
# A disk kept keeps what the guest made of its root.
acc_expect "after a local pause the scratch root" nobody:777 "$(in_guest "${id}" "stat -c '%U:%a' /scratch")"

acc_note "a capture that may move leaves the disk out"
succeeds "the guest writes 256 MiB to its scratch disk" \
  tenant exec "${id}" -- sh -c 'dd if=/dev/urandom of=/scratch/fill bs=1M count=256 conv=fsync 2>/dev/null'
child=""
if timed fork-256mib fork_once "${id}"; then
  child="${forked}"
  acc_pass "a fork after a 256 MiB write: ${child}"
else
  acc_fail "a fork after a 256 MiB write: $(tail -n 1 <<< "${fork_answer}")"
fi
acc_expect "the fork source's checkpoint keeps the scratch disk" no "$(keeps "$(newest_snapshot)" "${scratch_drive}")"
# The disk mounted again keeps what the guest made of its root.
expect_kept_disk "the fork's parent" "${id}"
acc_expect "the fork's parent's scratch root" nobody:777 "$(in_guest "${id}" "stat -c '%U:%a' /scratch")"
if [[ -n "${child}" ]]; then
  expect_fresh_disk "the fork's child" "${child}"
fi
succeeds "the guest removes the fill" tenant exec "${id}" -- sh -c 'rm -f /scratch/fill && sync'
idle_child=""
if timed fork-idle fork_once "${id}"; then
  idle_child="${forked}"
  acc_pass "a fork of an idle sandbox: ${idle_child}"
else
  acc_fail "a fork of an idle sandbox: $(tail -n 1 <<< "${fork_answer}")"
fi
for other in "${child}" "${idle_child}"; do
  [[ -n "${other}" ]] && succeeds "delete the child ${other}" tenant delete "${other}"
done

acc_note "a pause to the disk alone"
succeeds "the guest writes a synced and an unsynced marker to its root" \
  tenant exec "${id}" -- sh -c 'echo synced > /root/disk-marker && sync && echo unsynced > /root/unsynced-marker'
# The root's overlay skips its syncs; a kernel that names the sync mode spells it fsync=volatile.
acc_expect "the root overlay's options carry volatile" volatile "$(in_guest "${id}" \
  'awk '\''$2 == "/" && $3 == "overlay" {o = $4} END {print o}'\'' /proc/mounts | tr , "\n" | grep -qxE "(fsync=)?volatile" && echo volatile || echo absent')"
timed pause-disk-only succeeds "a pause to the disk alone" tenant pause --kind filesystem-only "${id}"
snapshot="$(newest_snapshot)"
acc_expect "the disk-only checkpoint keeps the root's disk" yes "$(keeps "${snapshot}" "${root_drive}")"
acc_expect "the disk-only checkpoint keeps the scratch disk" no "$(keeps "${snapshot}" "${scratch_drive}")"
acc_expect "the disk-only checkpoint holds a VM's state or memory" no "$(holds_memory "${snapshot}")"
timed resume-boot succeeds "resume: a boot over the disk" tenant resume "${id}"
# The pause's freeze wrote back what no sync did.
acc_expect "both root markers after the boot" "synced unsynced" \
  "$(in_guest "${id}" 'echo $(cat /root/disk-marker /root/unsynced-marker 2>/dev/null)')"
# The boot must clear the marker the mount left on the disk.
expect_fresh_disk "after a pause to the disk alone" "${id}"

acc_note "a held disk refuses a capture that drops it"
succeeds "the guest writes kept to the new disk" tenant exec "${id}" -- sh -c 'echo kept > /scratch/marker && sync'
succeeds "a process holds the scratch disk" \
  tenant exec "${id}" -- sh -c 'cd /scratch && (nohup sleep 600 > /dev/null 2>&1 &)'
if fork_once "${id}"; then
  acc_fail "a fork while sleep holds /scratch was taken: ${forked}"
  succeeds "delete the child ${forked}" tenant delete "${forked}"
elif grep -q sleep <<< "${fork_answer}"; then
  acc_pass "a fork while sleep holds /scratch is refused, naming sleep"
else
  acc_fail "a fork while sleep holds /scratch is refused without naming sleep: $(tail -n 1 <<< "${fork_answer}")"
fi
expect_kept_disk "the held sandbox runs on" "${id}"
succeeds "the holder ends" tenant exec "${id}" -- sh -c 'pkill -x sleep; sleep 1'
if fork_once "${id}"; then
  acc_pass "a fork once the holder ended: ${forked}"
  succeeds "delete the child ${forked}" tenant delete "${forked}"
else
  acc_fail "a fork once the holder ended: $(tail -n 1 <<< "${fork_answer}")"
fi
[[ -n "${id}" ]] && succeeds "delete ${id}" tenant delete "${id}"

acc_note "timings: $(tr '\n' ';' < "${report_dir}/timings.txt" 2>/dev/null)"
acc_log_plain "${report_dir}/node.log" \
  | grep -E 'perf.*(vmm_checkpoint|sandbox_restore|vmm_create|scratch_mount|scratch_unmount)' \
  > "${report_dir}/perf.log"
# The create phase create_scratch_mount times the scratch mount on the create path alone, and the
# live mounts are timed around it: it is reported, never read as a scratch phase.
create_phase="$(grep -oE 'create_scratch_mount=[0-9]+us' "${report_dir}/perf.log" | tr '\n' ' ')"
[[ -n "${create_phase}" ]] && acc_note "the node's create phases: ${create_phase}"
phases="$(grep -oE '(^|[ =])scratch_(mount|unmount)=[0-9]+us' "${report_dir}/perf.log" \
  | sed -E 's/^[ =]//' | tr '\n' ' ')"
if [[ -n "${phases}" ]]; then
  acc_note "the node's scratch phases: ${phases}"
else
  acc_unported "the scratch phases of the node's perf lines" "the node times no scratch_mount or scratch_unmount phase"
fi

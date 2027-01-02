#!/usr/bin/env bash
# The trim before every capture, counted.
#
# Every capture that writes a disk into a checkpoint has its guest trim first: the blocks of the
# files the guest deleted are discarded. A block the guest's own writer holds is given back at
# once, so a delta sealed after a workload came and went holds none of it; a block a sealed delta
# of an earlier capture holds stays in that delta, which never changes, until the checkpoint's
# hold folds its deltas, and the fold copies no discarded block. The drill counts both effects in
# bytes, times the trim, and measures the stall it causes the guest's other I/O. With --served
# the template is a remote image the node serves, and the drill counts instead what a workload
# that comes and goes between captures costs the served disk; the local steps do not run then.
#
# Byte counts are counts; every time is a bound on a host other nodes may share (host.txt says
# what else ran). Every step is a PASS or FAIL line of <report>/summary.txt and the last line is
# its RESULT; counts.tsv (or served.tsv) holds a row per capture. A failed step never stops the
# run; only a missing precondition does. With --served, a boot of the template
# on no served root fails, and nothing is measured.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/capture-trim-acceptance.sh --image FILE --mount DIR [options]

  --image FILE              scratch filesystem image to create; must not exist
  --mount DIR               where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY      the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX          the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE             tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE            template image: a plain ext4 image that carries no agent ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT      a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT    a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --size SIZE               scratch filesystem size (24G)
  --disk-size SIZE          the template's root grown to this size; its guest needs 2 GiB free (4G)
  --download-mib N          what a download writes (512; at least 64). Where the scratch lies in the
                            host's memory its writes count toward the guest's VMM, which a large
                            download then ends for want of memory
  --served                  serve the template as a remote image and count the served disk
  --port-base PORT          first of three loopback ports (2795 + 1000 x the slot)
  --report-dir DIR          summary, logs and configuration (mktemp -d /tmp/capture-trim-acceptance.XXXXXX)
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
size="24G"
disk_size="4G"
download_mib=512
served=0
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
    --disk-size) (( $# >= 2 )) || usage; disk_size="$2"; shift 2 ;;
    --download-mib) (( $# >= 2 )) || usage; download_mib="$2"; shift 2 ;;
    --served) served=1; shift ;;
    --port-base) (( $# >= 2 )) || usage; port_base="$2"; shift 2 ;;
    --report-dir) (( $# >= 2 )) || usage; report_dir="$2"; shift 2 ;;
    --no-build) build=0; shift ;;
    *) usage ;;
  esac
done

# One plane of the host, before anything else touches it; the ports move with the slot.
acc_slot_claim 1 || acc_die "no plane of this host could be claimed"
[[ -n "${port_base}" ]] || port_base="$(acc_slot_port 2795)"

for value in "${image}" "${mount_dir}" "${firecracker}" "${kernel}" "${tools}" "${rootfs}" \
  "${probe_v4}" "${probe_v6}" "${dns_resolver}" "${disk_size}"; do
  [[ -n "${value}" ]] || usage
done
[[ "${port_base}" =~ ^[0-9]+$ ]] && (( 10#${port_base} > 0 && 10#${port_base} + 2 < 65536 )) || usage
port_base=$(( 10#${port_base} ))
[[ "${download_mib}" =~ ^[0-9]{1,6}$ ]] && (( 10#${download_mib} >= 64 )) || usage
download_mib=$(( 10#${download_mib} ))
acc_args_checked

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/capture-trim-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
transport_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"
mib=1048576

acc_require_host curl openssl python3 fuser ss mkfs.ext4 mount df e2fsck resize2fs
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

# The host processes a step left running in the background: a stall arm's execs.
nf_background=()
nf_reap() {
  local pid
  for pid in "${nf_background[@]}"; do
    kill "${pid}" 2>/dev/null
    wait "${pid}" 2>/dev/null
  done
  nf_background=()
}

teardown() {
  nf_reap
  acc_stop_checked node
  acc_kill_on_scratch "${firecracker}"
  acc_close_backings "${mount_dir}/run"
  acc_stop_checked node-remote
  acc_stop_checked node-net
  [[ -d "${mount_dir}/config" ]] && cp -r "${mount_dir}/config" "${report_dir}/" 2>/dev/null
  acc_scratch_destroy "${firecracker}"
  acc_cgroup_tree_destroy "${report_dir}/node.log"
  acc_native_net_destroy "${report_dir}/node.log"
  acc_result "capture trim acceptance" "${report_dir}"
  exit $?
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

# The template's root, grown so a workload of a few GiB fits: the new space is a hole of the file.
template_root="${mount_dir}/rootfs.ext4"
cp --reflink=auto "${rootfs}" "${template_root}" || acc_die "cannot copy ${rootfs} onto the scratch"
truncate -s "${disk_size}" "${template_root}" || acc_die "cannot grow the template root to ${disk_size}"
e2fsck -fy "${template_root}" > "${report_dir}/e2fsck.log" 2>&1
(( $? < 4 )) || acc_die "e2fsck cannot repair the template root: $(tail -n 2 "${report_dir}/e2fsck.log" | tr '\n' ' ')"
resize2fs "${template_root}" > "${report_dir}/resize2fs.log" 2>&1 \
  || acc_die "resize2fs cannot grow the template root: $(tail -n 2 "${report_dir}/resize2fs.log" | tr '\n' ' ')"
chmod 0444 "${template_root}"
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
acc_overlay_origin "${node_toml}" "${template_root}" "${mount_dir}" "${bin}" \
  || acc_die "cannot encode the overlay root"
if (( served )); then
  # Each cut is exported within seconds of its pause, so the drill reads the layer it wrote.
  acc_toml_set "${node_toml}" remote_block maintenance_interval_secs 2
  # A boot stands on the device that serves the disk's chain. The remote process reads the
  # template's objects in the directory of a template that the node file declares.
  acc_toml_set "${node_toml}" remote_block serve_held_images true
  acc_overlay_tables "${node_toml}" declared || acc_die "cannot declare the overlay root"
fi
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
acc_start_node node "${report_dir}/node.log" \
  env RUST_LOG="agentrun=info,agentrun_node::entry::capture=debug,perf=debug,warn" \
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

# A script's standard output in the guest; its standard error goes to cli.log.
in_guest() { # <sandbox-id> <shell script>
  tenant exec "$1" -- sh -c "$2" 2>> "${report_dir}/cli.log"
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
metric_or_zero() { # <family> [label text]
  local value
  value="$(metric "$@")"
  [[ "${value}" == absent ]] && value=0
  printf '%s\n' "${value}"
}

# The time, the load and what VMMs and nodes ran, for the report: a time is only a bound on a
# host other nodes may share.
host_state() { # <start|end>
  printf '%s %s | %s | firecracker processes %s | agentrund processes %s\n' "$1" \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$(uptime)" "$(pgrep -c -x firecracker)" "$(pgrep -c -x agentrund)" \
    >> "${report_dir}/host.txt"
  acc_alone "at $1" || acc_note "the host was shared at $1: every time of this run is a bound, not a measure"
}

# The guest's kernel log, kept before a sandbox is killed: it says why a write failed or a
# filesystem went read-only.
save_dmesg() { # <sandbox-id>
  [[ -n "$1" ]] && in_guest "$1" 'dmesg' > "${report_dir}/dmesg-$1.txt"
}

# ---------------------------------------------------------------------------------------------
# What the node shows of a capture: the allocated bytes of the root disk's sealed deltas, and the
# trims it counted.

# The tools drive is drive 0 and the root's writable disk the drive after it.
root_drive=1
# The most captures a hold takes before it folds its newest deltas into one.
fold_fanin="$(acc_toml_get "${node_toml}" local_cow fold_fanin 4)"
[[ "${fold_fanin}" =~ ^[0-9]+$ ]] && (( fold_fanin >= 2 )) || fold_fanin=4

# What the newest checkpoint holds of the root disk, as three words: the allocated bytes of the
# delta its capture sealed (`absent` where its hold links none), those of every sealed delta of
# the disk its hold links, which is the chain a restore lays out, and how many they are. A hold
# is named for its checkpoint directory and a sealed delta <a hold>.d<drive>.cow, or
# .d<drive>.<attempt>.cow where a seal was tried again. Blocks, not the files' lengths, since a
# hole costs nothing.
snapshot_disk() {
  local name hold file own="" chain=0 count=0
  name="$(ls -1td "${data_dir}"/snapshots/*/ 2>/dev/null | head -n 1)"
  name="$(basename "${name:-none}")"
  hold="${data_dir}/deltas/holds/${name}"
  for file in "${hold}"/*.d"${root_drive}".cow "${hold}"/*.d"${root_drive}".*.cow; do
    [[ -e "${file}" ]] || continue
    chain=$(( chain + $(stat -c %b "${file}") * 512 ))
    count=$(( count + 1 ))
  done
  own="$(ls -1t "${hold}/${name}.d${root_drive}.cow" "${hold}/${name}.d${root_drive}".*.cow 2>/dev/null | head -n 1)"
  if [[ -n "${own}" ]]; then
    printf '%s %s %s\n' "$(( $(stat -c %b "${own}") * 512 ))" "${chain}" "${count}"
  else
    printf 'absent %s %s\n' "${chain}" "${count}"
  fi
}

# What the trims since the previous call discarded, in bytes, and their time, in microseconds.
# The node logs no line of a trim that ran: it adds bytes to a counter and times each trim in its
# capture_trim phase. The previous reading is kept in trim-seen.txt.
trim_seen="${report_dir}/trim-seen.txt"
last_trim() {
  local bytes seconds previous_bytes=0 previous_seconds=0
  bytes="$(metric_or_zero agentrun_capture_trim_bytes_total)"
  seconds="$(metric_or_zero agentrun_phase_duration_seconds_sum 'phase="capture_trim"')"
  [[ -s "${trim_seen}" ]] && read -r previous_bytes previous_seconds < "${trim_seen}"
  printf '%s %s\n' "${bytes}" "${seconds}" > "${trim_seen}"
  python3 -c '
import sys
bytes_now, seconds_now, bytes_before, seconds_before = (float(v) for v in sys.argv[1:])
print(int(bytes_now - bytes_before), int(round((seconds_now - seconds_before) * 1000000)))
' "${bytes}" "${seconds}" "${previous_bytes}" "${previous_seconds}"
}

# The trims the node timed and the guest answered: a trim timed but not answered does not count.
trims_logged() {
  local timed failed
  timed="$(metric_or_zero agentrun_phase_duration_seconds_count 'phase="capture_trim"')"
  failed="$(metric_or_zero agentrun_capture_trims_failed_total)"
  printf '%s\n' "$(( ${timed%.*} - ${failed%.*} ))"
}

# A pause and a resume of ${sandbox}: what its checkpoint holds of the root disk and the trim it
# ran, a row of counts.tsv, and a failed step where the pause logged no trim. The bytes of the
# delta the pause sealed in ${recorded}, those its trim discarded in ${trimmed}, the bytes and
# the count of the deltas its hold links in ${held} and ${held_deltas}, and in ${folded} whether
# the hold folded: it links no more deltas than the hold of the pause before.
sandbox=""
recorded=0
trimmed=0
held=0
held_deltas=0
folded=0
record() { # <step> <workload bytes>
  local step="$1" workload="$2" before after disk chain count trim_bytes trim_us previous="${held_deltas}"
  recorded=0
  trimmed=0
  folded=0
  before="$(trims_logged)"
  if ! tenant pause "${sandbox}" >> "${report_dir}/cli.log" 2>&1; then
    acc_fail "${step}: the pause failed"
    return 1
  fi
  read -r disk chain count <<< "$(snapshot_disk)"
  read -r trim_bytes trim_us <<< "$(last_trim)"
  after="$(trims_logged)"
  if (( after > before )); then
    acc_pass "${step}: the pause trimmed ${trim_bytes} bytes in ${trim_us} us; it sealed a delta of ${disk} bytes, and its hold links ${count} delta(s) of ${chain} bytes"
  else
    acc_fail "${step}: the pause logged no trim"
  fi
  succeeds "${step}: resume" tenant resume "${sandbox}"
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "${step}" "${workload}" "${disk}" "${trim_bytes}" "${trim_us}" \
    "${chain}" "${count}" >> "${report_dir}/counts.tsv"
  [[ "${disk}" =~ ^[0-9]+$ ]] && recorded="${disk}"
  [[ "${trim_bytes}" =~ ^[0-9]+$ ]] && trimmed="${trim_bytes}"
  held="${chain}"
  held_deltas="${count}"
  (( count > 0 && count <= previous )) && folded=1
  return 0
}

# The workload's size, as the guest's own du counts it.
workload_bytes() { # <sandbox-id>
  local kib
  kib="$(in_guest "$1" 'du -sk /root/w | cut -f1')"
  [[ "${kib}" =~ ^[0-9]+$ ]] || kib=0
  printf '%s\n' "$(( kib * 1024 ))"
}

# A package install: about 8,000 files of 2 to 32 KiB over 256 directories.
package_tree_py='
import os
import random

random.seed(7)
for index in range(8000):
    directory = "/root/w/package/%03d" % (index % 256)
    os.makedirs(directory, exist_ok=True)
    with open(os.path.join(directory, "f%05d" % index), "wb") as handle:
        handle.write(os.urandom(random.randint(2048, 32768)))
os.sync()
'

write_workload() { # <sandbox-id> <download|package-tree|build-tree>
  case "$2" in
    download)
      tenant exec "$1" -- sh -c "mkdir -p /root/w && dd if=/dev/urandom of=/root/w/download bs=1M count=${download_mib} 2>/dev/null && sync" ;;
    package-tree)
      tenant exec "$1" -- python3 -c "${package_tree_py}" ;;
    build-tree)
      tenant exec "$1" -- sh -c 'mkdir -p /root/w/build && i=0; while [ "$i" -lt 256 ]; do dd if=/dev/urandom of=/root/w/build/$i bs=1M count=1 2>/dev/null || exit 1; i=$((i + 1)); done; sync' ;;
  esac
}

# ---------------------------------------------------------------------------------------------
# The served disk: what the guest's local writer holds over the read-only device, how many
# devices serve, and what the capture before this call sealed.

writer_bytes() {
  local blocks total=0
  while read -r blocks; do
    total=$(( total + blocks * 512 ))
  done < <(find "${mount_dir}" -path '*/deltas/vms/*' -name 'drive-*.cow' -printf '%b\n' 2>/dev/null)
  printf '%s\n' "${total}"
}
served_devices() {
  find "${mount_dir}" -path '*/root-backings/*' -name worker.spec.json 2>/dev/null | wc -l
}
newest_hold() { # the newest sealed delta of the root disk: mtime, blocks and path
  find "${mount_dir}" -path '*/deltas/holds/*' -name "*.d${root_drive}.cow" -printf '%T@ %b %p\n' 2>/dev/null \
    | sort -rn | head -n 1
}
delta_bytes() {
  local hold
  hold="$(newest_hold)"
  if [[ -n "${hold}" ]]; then
    printf '%s\n' "$(( $(cut -d' ' -f2 <<< "${hold}") * 512 ))"
  else
    printf 'absent\n'
  fi
}

# A pause and a resume of ${sandbox} on a served disk: the trim the pause ran, a row of
# served.tsv, and a failed step where the pause logged no trim. Waits up to 10 s for the cut to be
# exported as a new hold. The delta's bytes in ${recorded}, 0 when no delta was found.
served_record() { # <step> <workload bytes>
  local step="$1" workload="$2" before trims i delta writer devices trim_bytes trim_us
  recorded=0
  trims="$(trims_logged)"
  before="$(newest_hold)"
  if ! tenant pause "${sandbox}" >> "${report_dir}/cli.log" 2>&1; then
    acc_fail "${step}: the pause failed"
    return 1
  fi
  read -r trim_bytes trim_us <<< "$(last_trim)"
  if (( $(trims_logged) > trims )); then
    acc_pass "${step}: the pause trimmed ${trim_bytes} bytes in ${trim_us} us"
  else
    acc_fail "${step}: the pause logged no trim"
  fi
  for (( i = 0; i < 20; i++ )); do
    [[ "$(newest_hold)" != "${before}" ]] && break
    sleep 0.5
  done
  delta="$(delta_bytes)"
  writer="$(writer_bytes)"
  devices="$(served_devices)"
  acc_note "${step}: the writer holds ${writer} bytes over ${devices} device(s); the cut sealed ${delta} bytes"
  succeeds "${step}: resume" tenant resume "${sandbox}"
  printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "${step}" "${workload}" "${trim_bytes}" "${trim_us}" "${writer}" \
    "${delta}" "${devices}" >> "${report_dir}/served.tsv"
  [[ "${delta}" =~ ^[0-9]+$ ]] && recorded="${delta}"
  return 0
}

# A workload that came and went costs the served disk more than nothing (the capture sealed a
# delta) and less than a tenth of what it wrote.
expect_small_delta() { # <what> <delta bytes> <written bytes>
  if (( $2 > 0 && $2 * 10 < $3 )); then
    acc_pass "$1: the delta holds $(( $2 >> 10 )) KiB, more than none and less than a tenth of the $3 bytes written"
  else
    acc_fail "$1: the delta holds $2 bytes for $3 written: more than none and less than a tenth was expected"
  fi
}

# ---------------------------------------------------------------------------------------------
host_state start
succeeds "put the template trimmed" admin PUT /v1/templates/trimmed \
  "{\"backend\": \"firecracker\", \"rootfs\": {\"path\": \"${ACC_OVERLAY_MANIFEST:-}\"}, \"mounts\": []}"
if (( ! served )); then
  # A byte count taken while the node still writes the decoded image is wrong.
  acc_wait_overlay_decoded "${report_dir}/node.log" \
    || { acc_note "the trimmed overlay was never decoded: a byte count would be wrong"; exit 1; }
fi
create "a boot of the grown template" --template trimmed --vcpus 1 --mem-mib 1024
sandbox="${created}"
[[ -n "${sandbox}" ]] || acc_die "no sandbox to measure"
root_free_kib="$(in_guest "${sandbox}" 'df -k / | tail -n 1' | awk '{print $4}')"
[[ "${root_free_kib}" =~ ^[0-9]+$ ]] && (( root_free_kib > 2 * 1024 * 1024 )) \
  || acc_die "the guest's root has '${root_free_kib}' KiB free, not more than 2 GiB: raise --disk-size"
[[ "$(in_guest "${sandbox}" 'command -v python3 > /dev/null && command -v fstrim > /dev/null && echo yes')" == yes ]] \
  || acc_die "the template image carries no python3 or no fstrim"

if (( served )); then
  printf 'step\tworkload_bytes\ttrim_bytes\ttrim_us\twriter_bytes\tdelta_bytes\tdevices\n' \
    > "${report_dir}/served.tsv"
  last_trim > /dev/null
  devices="$(served_devices)"
  if (( devices == 0 )); then
    # A count taken over a local root would be read as a served disk's.
    acc_fail "a boot of the template on a served root: no root backing was opened"
    succeeds "delete ${sandbox}" tenant delete "${sandbox}"
    host_state end
    exit 1
  fi
  acc_pass "a boot of the template on a served root (${devices} device(s))"
  served_record boot-first 0
  served_record boot-again 0
  download=$(( download_mib * mib ))
  writes="mkdir -p /root/w && dd if=/dev/urandom of=/root/w/download bs=1M count=${download_mib} 2>/dev/null && sync"
  succeeds "a ${download_mib} MiB download written and deleted between two captures" \
    tenant exec "${sandbox}" -- sh -c "${writes} && rm -rf /root/w && sync"
  served_record download-between "${download}"
  expect_small_delta "a download that came and went between captures" "${recorded}" "${download}"
  succeeds "a ${download_mib} MiB download written" tenant exec "${sandbox}" -- sh -c "${writes}"
  served_record download-captured "${download}"
  succeeds "the captured download deleted" tenant exec "${sandbox}" -- sh -c 'rm -rf /root/w && sync'
  served_record download-deleted "${download}"
  expect_small_delta "a download captured, then deleted" "${recorded}" "${download}"
  save_dmesg "${sandbox}"
  succeeds "delete ${sandbox}" tenant delete "${sandbox}"
  host_state end
  exit 0
fi

printf 'step\tworkload_bytes\tdelta_allocated_bytes\ttrim_bytes\ttrim_us\thold_allocated_bytes\thold_deltas\n' \
  > "${report_dir}/counts.tsv"
last_trim > /dev/null

acc_note "1. the first trim after a boot, and one with nothing new to give back"
record boot-first 0
record boot-again 0
baseline="${recorded}"
acc_note "the baseline: a quiet capture seals a delta of ${baseline} bytes"

acc_note "2. three workloads, each written and captured, then deleted and captured"
for workload in download package-tree build-tree; do
  if ! write_workload "${sandbox}" "${workload}" >> "${report_dir}/cli.log" 2>&1; then
    acc_fail "${workload}: the workload's write failed"
    continue
  fi
  bytes="$(workload_bytes "${sandbox}")"
  acc_note "${workload}: the guest counts ${bytes} bytes"
  record "${workload}-written" "${bytes}"
  written="${held}"
  succeeds "${workload}: deleted and synced" tenant exec "${sandbox}" -- sh -c 'rm -rf /root/w && sync'
  record "${workload}-deleted" "${bytes}"
  if (( bytes > 0 && trimmed * 10 >= bytes * 9 )); then
    acc_pass "${workload}: the pause after the delete trimmed ${trimmed} bytes, at least nine tenths of ${bytes}"
  else
    acc_fail "${workload}: the pause after the delete trimmed ${trimmed} bytes, under nine tenths of ${bytes}"
  fi
  # The workload's blocks are in the delta the capture before sealed, which never changes: the
  # hold gives them back when it folds that delta, within a fan-in of captures. A fold of a hold
  # whose guest did not trim copies them all.
  for (( quiet = 1; ! folded && quiet < fold_fanin; quiet++ )); do
    record "${workload}-quiet-${quiet}" 0 || break
  done
  if (( ! folded )); then
    acc_fail "${workload}: the hold did not fold within ${fold_fanin} captures of the delete; it links ${held_deltas} delta(s) of ${held} bytes"
  elif (( bytes > 0 && (written - held) * 10 >= bytes * 9 )); then
    acc_pass "${workload}: once its hold folded, the checkpoint holds $(( written - held )) bytes less than with the workload, at least nine tenths of ${bytes}"
  else
    acc_fail "${workload}: once its hold folded, the checkpoint holds $(( written - held )) bytes less than with the workload, under nine tenths of ${bytes}"
  fi
done

acc_note "3. a fork source after a delete"
succeeds "256 MiB written and deleted" tenant exec "${sandbox}" -- sh -c \
  'mkdir -p /root/w && dd if=/dev/urandom of=/root/w/fork bs=1M count=256 2>/dev/null && sync && rm -rf /root/w && sync'
before="$(trims_logged)"
fork_answer="$(fork "${sandbox}" 1 2>&1)"
fork_status=$?
printf '%s\n' "${fork_answer}" >> "${report_dir}/cli.log"
child="$(grep -oE "ar1-[0-9a-z]{8}-[0-9a-z]{25}-[0-9a-z]{8}" <<< "${fork_answer}" | grep -vxF "${sandbox}" | head -n 1)"
if (( fork_status == 0 )) && [[ -n "${child}" ]]; then
  acc_pass "a fork after the delete: ${child}"
else
  acc_fail "a fork after the delete: $(tail -n 1 <<< "${fork_answer}")"
fi
after="$(trims_logged)"
if (( after > before )); then
  acc_pass "the fork logged a trim"
else
  acc_fail "the fork logged no trim"
fi
read -r source_disk source_chain source_count <<< "$(snapshot_disk)"
read -r trim_bytes trim_us <<< "$(last_trim)"
printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' fork-source "$(( 256 * mib ))" "${source_disk}" "${trim_bytes}" "${trim_us}" \
  "${source_chain}" "${source_count}" >> "${report_dir}/counts.tsv"
# What the guest wrote and deleted since the capture before was its own writer's: the trim gave
# it back before the cut sealed the writer.
if [[ "${source_disk}" =~ ^[0-9]+$ ]] && (( source_disk < baseline + 128 * mib )); then
  acc_pass "the fork source sealed a delta of ${source_disk} bytes, under the baseline and 128 MiB"
else
  acc_fail "the fork source sealed a delta of '${source_disk}' bytes, not under ${baseline} + 128 MiB"
fi
if [[ -n "${child}" ]]; then
  save_dmesg "${child}"
  succeeds "delete the child ${child}" tenant delete "${child}"
fi

acc_note "4. the stall a trim causes the guest's other I/O"
# 4 KiB O_DIRECT reads at seeded random offsets of the root device, one microsecond figure a line.
cat > "${report_dir}/probe.py" <<'PY'
import mmap
import os
import random
import sys
import time

device, seconds = sys.argv[1], float(sys.argv[2])
fd = os.open(device, os.O_RDONLY | os.O_DIRECT)
blocks = os.lseek(fd, 0, os.SEEK_END) // 4096
buffer = mmap.mmap(-1, 4096)
chooser = random.Random(7)
end = time.monotonic() + seconds
out = []
while time.monotonic() < end:
    offset = chooser.randrange(blocks) * 4096
    start = time.perf_counter_ns()
    os.preadv(fd, [buffer], offset)
    out.append((time.perf_counter_ns() - start) // 1000)
os.close(fd)
sys.stdout.write("".join("%d\n" % value for value in out))
PY
succeeds "the probe is copied into the guest" \
  tenant exec -i "${sandbox}" -- sh -c 'cat > /root/probe.py' < "${report_dir}/probe.py"
# On an overlay root, / is the overlay and the disk is mounted at /run/agentrun-storage/root:
# probe the overlay and you measure nothing. The mount table names the device; a template image
# need not carry findmnt.
probe_device="$(in_guest "${sandbox}" \
  'if [ -d /run/agentrun-storage/root ]; then m=/run/agentrun-storage/root; else m=/; fi; awk -v m="$m" '\''$2 == m {d = $1} END {print d}'\'' /proc/mounts')"
acc_note "the probe reads ${probe_device:-nothing}"
[[ "${probe_device}" == /dev/* ]] || acc_fail "the root disk's device resolves to '${probe_device}'"
# A capture's trim, by hand: 256 MiB windows, one fstrim call each, then a final open-ended one.
trim_walk='if [ -d /run/agentrun-storage/root ]; then m=/run/agentrun-storage/root; else m=/; fi
set -- $(stat -f -c "%b %S" "$m"); total=$(( $1 * $2 )); offset=0
while [ "$offset" -lt "$total" ]; do
  fstrim -m 65536 -o "$offset" -l 268435456 "$m" > /dev/null 2>&1
  offset=$(( offset + 268435456 ))
done
fstrim -m 65536 -o "$offset" "$m" > /dev/null 2>&1; true'
declare -A arm_runs=()
for arm in idle trim trim idle; do
  arm_runs[${arm}]=$(( ${arm_runs[${arm}]:-0} + 1 ))
  run="${arm_runs[${arm}]}"
  succeeds "stall ${arm} ${run}: 1 GiB written and deleted" tenant exec "${sandbox}" -- sh -c \
    'mkdir -p /root/w && dd if=/dev/urandom of=/root/w/stall bs=1M count=1024 2>/dev/null && sync && rm -rf /root/w && sync'
  tenant exec "${sandbox}" -- python3 /root/probe.py "${probe_device}" 6 \
    > "${report_dir}/probe-${arm}-${run}.txt" 2>> "${report_dir}/cli.log" &
  nf_background+=("$!")
  if [[ "${arm}" == trim ]]; then
    tenant exec "${sandbox}" -- sh -c "${trim_walk}" >> "${report_dir}/cli.log" 2>&1 &
    nf_background+=("$!")
  fi
  : > "${report_dir}/execs-${arm}-${run}.txt"
  for (( round = 0; round < 20; round++ )); do
    start="$(acc_now_ms)"
    tenant exec "${sandbox}" -- true >> "${report_dir}/cli.log" 2>&1
    printf '%s\n' "$(( $(acc_now_ms) - start ))" >> "${report_dir}/execs-${arm}-${run}.txt"
  done
  for pid in "${nf_background[@]}"; do
    wait "${pid}" 2>/dev/null
  done
  nf_background=()
done
# The reads of each arm's last run, and the execs of both its runs.
while IFS= read -r line; do
  acc_note "${line}"
done < <(python3 - "${report_dir}" <<'PY'
import os
import sys

report = sys.argv[1]


def numbers(name):
    try:
        with open(os.path.join(report, name), encoding="utf-8") as handle:
            return [int(line) for line in handle if line.strip().isdigit()]
    except OSError:
        return []


def stats(values):
    if not values:
        return "n=0"
    values = sorted(values)

    def at(fraction):
        return values[min(len(values) - 1, int(fraction * (len(values) - 1) + 0.5))]

    return "n=%d p50=%d p99=%d max=%d" % (len(values), at(0.50), at(0.99), values[-1])


for arm in ("idle", "trim"):
    reads = numbers("probe-%s-2.txt" % arm)
    execs = numbers("execs-%s-1.txt" % arm) + numbers("execs-%s-2.txt" % arm)
    print("stall %s: reads %s us; execs %s ms" % (arm, stats(reads), stats(execs)))
PY
)

save_dmesg "${sandbox}"
succeeds "delete ${sandbox}" tenant delete "${sandbox}"
host_state end

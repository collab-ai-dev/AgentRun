#!/usr/bin/env bash
# The two service classes on a real Firecracker node, on the host and in the guest.
#
# A sandbox's class decides how its VM gives way on the host: a latency-sensitive VMM is weighted
# by its vCPUs, a best-effort one runs on idle CPU only, is the first the kernel ends when the
# host runs out of memory, its guest gives back untouched file pages sooner, and its disk is held
# to the class's per-vCPU ceiling. A restored guest's reclaim waits for new file pages. The drill
# checks a boot and a restore of a startup snapshot prepared at the default class, then a pause
# and a resume of the restored best-effort one.
#
# Every step is a PASS or FAIL line of <report>/summary.txt and the last line is its RESULT. A
# failed step never stops the run; only a missing precondition does. The exit status is 1 when any
# step failed. There is no Cloud Hypervisor lane: that backend applies no I/O limit and refuses a
# node file that sets one.
set -uo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.." || exit 1
# shellcheck source=scripts/acceptance-lib.sh
source scripts/acceptance-lib.sh
# shellcheck source=scripts/acceptance-env.sh
source scripts/acceptance-env.sh

usage() {
  cat >&2 <<'EOF'
usage: scripts/class-acceptance.sh --image FILE --mount DIR [options]

  --image FILE              scratch filesystem image to create; must not exist
  --mount DIR               where it is mounted; absent or empty, at most 46 bytes
  --firecracker BINARY      the prepared current-source Firecracker ($AGENTRUN_FIRECRACKER)
  --kernel VMLINUX          the prepared guest kernel ($AGENTRUN_KERNEL)
  --tools IMAGE             tools drive, with IMAGE.manifest beside it ($AGENTRUN_TOOLS)
  --rootfs IMAGE            template image: a plain ext4 image that carries no agent ($AGENTRUN_ROOTFS)
  --probe-v4 HOST:PORT      a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V4)
  --probe-v6 [ADDR]:PORT    a reachable TCP endpoint for the node's probes ($AGENTRUN_PROBE_V6)
  --dns-resolver ADDR:PORT  a resolver reachable over UDP and TCP ($AGENTRUN_DNS_RESOLVER)
  --size SIZE               scratch filesystem size (8G)
  --port-base PORT          first of three loopback ports (2690 + 1000 x the slot)
  --report-dir DIR          summary, logs and configuration (mktemp -d /tmp/class-acceptance.XXXXXX)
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
size="8G"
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

[[ -n "${report_dir}" ]] || report_dir="$(mktemp -d /tmp/class-acceptance.XXXXXX)"
acc_report_init "${report_dir}"
report_dir="${ACC_REPORT_DIR}"

node_port="${port_base}"
ingress_port=$(( port_base + 1 ))
transport_port=$(( port_base + 2 ))
endpoint="http://127.0.0.1:${node_port}"
bin="${CARGO_TARGET_DIR:-${PWD}/target}/release"

# What the node has no setting for, and the drill compares against: the VMMs' OOM scores, the
# guests' reclaim ages in microseconds, and the best-effort disk ceiling it writes into the file.
ls_oom=500  be_oom=900  ls_age_us=30000000  be_age_us=5000000
be_disk_mib_per_sec=8  be_burst_secs=1  probe_mib=40

acc_require_host curl openssl python3 fuser ss mount df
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
  acc_result "class acceptance" "${report_dir}"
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

# Appends an empty table the example leaves commented out, so a key of it can be set.
nf_table() { # <file> <table>
  grep -qxF "[$2]" "$1" || printf '\n[%s]\n' "$2" >> "$1"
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
# The best-effort class's disk ceiling, per vCPU: small, so a 40 MiB write outlasts the bucket,
# and a one-second bucket, so the burst is small.
nf_table "${node_toml}" classes.best_effort.limits
acc_toml_set "${node_toml}" classes.best_effort.limits disk_mib_per_sec "${be_disk_mib_per_sec}"
acc_toml_set "${node_toml}" classes.best_effort.limits burst_secs "${be_burst_secs}"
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
acc_wait_templates "${report_dir}/node.log" \
  || acc_die "the node does not hold its template"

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

# A guest's VMM from the owner manifest its driver published: its pid and its vCPUs.
vmm_pid() { # <sandbox-id>
  python3 - "$1" "${data_dir}/vms" <<'PY'
import glob
import json
import os
import sys

wanted, root = sys.argv[1], sys.argv[2]
for path in sorted(glob.glob(os.path.join(root, "*", "owner.json"))):
    try:
        with open(path, encoding="utf-8") as handle:
            owner = json.load(handle)
    except (OSError, ValueError):
        continue
    if (owner.get("owner_lease") or {}).get("sandbox_id") != wanted:
        continue
    vcpus = ((owner.get("spec") or {}).get("size") or {}).get("vcpus")
    print(owner.get("pid"), vcpus)
    break
PY
}

# The cgroup leaf a process runs in.
leaf_of() { # <pid>
  printf '/sys/fs/cgroup%s\n' "$(sed -n 's/^0:://p' "/proc/$1/cgroup" 2>/dev/null)"
}

# A leaf's CPU share is written by the pool's thread, off the create's path: read it once and you
# read it before it is set. Prints what the file read last.
await_leaf() { # <leaf> <file> <value>
  local leaf="$1" file="$2" wanted="$3" read_value="" i
  for (( i = 0; i < 40; i++ )); do
    read_value="$(cat "${leaf}/${file}" 2>/dev/null)"
    [[ "${read_value}" == "${wanted}" ]] && break
    sleep 0.25
  done
  printf '%s\n' "${read_value:-absent}"
}

# The guest's reclaim age in microseconds: the age the kernel's reclaim module holds, running or
# not. A restored guest's reclaim is stopped until its file pages grow, and keeps the age it
# starts with. A guest without the module says so, so the failure names why instead of
# comparing an empty string.
#
# The agent's own context goes first, where it has one: it takes the module's place once that
# stopped, and the module then stays off.
guest_age() { # <sandbox-id>
  tenant exec "$1" -- sh -c '
    age=/sys/kernel/mm/damon/admin/kdamonds/0/contexts/0/schemes/0/access_pattern/age/min
    if [ -r "$age" ]; then
      echo $(( $(cat "$age") * 100000 ))
    elif [ -r /sys/module/damon_reclaim/parameters/min_age ]; then
      cat /sys/module/damon_reclaim/parameters/min_age
    else
      echo reclaim-module-absent
    fi' 2>> "${report_dir}/cli.log"
}

# Whether the guest's reclaim runs: Y or N, or absent. The agent's own context goes first here too.
guest_reclaims() { # <sandbox-id>
  tenant exec "$1" -- sh -c '
    case "$(cat /sys/kernel/mm/damon/admin/kdamonds/0/state 2>/dev/null)" in
      on) echo Y ;;
      off) echo N ;;
      *) cat /sys/module/damon_reclaim/parameters/enabled 2>/dev/null || echo absent ;;
    esac' \
    2>> "${report_dir}/cli.log" | tr -d '\r'
}

# The agent takes a restored guest's class from the restore's hello, after the create answers,
# and its reclaim pacer writes the age at its next look, 30 s apart: reads the age until it is
# the class's, for up to 45 s, and prints the last reading.
await_guest_age() { # <sandbox-id> <microseconds>
  local age="" i
  for (( i = 0; i < 45; i++ )); do
    age="$(guest_age "$1")"
    [[ "${age}" == "$2" ]] && break
    sleep 1
  done
  printf '%s\n' "${age:-absent}"
}

# A restored guest's reclaim is stopped: its pages look untouched to it, and it would push them out
# only for the guest to read them back. New file pages start it at the agent's next look, 30 s
# apart.
expect_held_reclaim() { # <what> <sandbox-id>
  local what="$1" id="$2"
  if [[ -z "${id}" ]]; then
    acc_fail "${what}: no sandbox whose reclaim to read"
    return
  fi
  acc_expect "${what}: the guest's reclaim is stopped" N "$(guest_reclaims "${id}")"
  grow_file_pages "${what}" "${id}"
  tenant exec "${id}" -- rm -f /root/pages >> "${report_dir}/cli.log" 2>&1
}

# Writes 32 MiB of file pages, twice what a reclaim starts at, and waits until the guest's reclaim
# runs.
grow_file_pages() { # <what> <sandbox-id>
  local what="$1" id="$2" runs="" i
  succeeds "${what}: a file of 32 MiB is written" tenant exec "${id}" -- \
    sh -c 'dd if=/dev/zero of=/root/pages bs=1M count=32 2>/dev/null'
  for (( i = 0; i < 75; i++ )); do
    runs="$(guest_reclaims "${id}")"
    [[ "${runs}" == Y ]] && break
    sleep 1
  done
  acc_expect "${what}: the guest's reclaim runs once its file pages grew" Y "${runs:-absent}"
}

# The names that the kernel caches for the guest's workload, in bytes.
guest_names() { # <sandbox-id>
  tenant exec "$1" -- awk '$1 == "slab_reclaimable" {print $2}' /sys/fs/cgroup/user/memory.stat \
    2>> "${report_dir}/cli.log" | tr -d '\r'
}

# Meets 10,000 names in the guest, about 20 MiB of the kernel's caches, and reads for a minute how
# much of them it gave back at rest: at least 8 MiB where its create asked for it, else less.
expect_names() { # <what> <sandbox-id> <given|kept>
  local what="$1" id="$2" wanted="$3" held now back=0 found=kept i
  if [[ -z "${id}" ]]; then
    acc_fail "${what}: no sandbox whose names to read"
    return
  fi
  succeeds "${what}: 10,000 files are made" tenant exec "${id}" -- sh -c \
    'd="$(mktemp -d /root/names.XXXXXX)" && cd "$d" && i=0 && while [ $i -lt 10000 ]; do : > "f$i"; i=$((i + 1)); done; sync'
  held="$(guest_names "${id}")"
  if ! [[ "${held}" =~ ^[0-9]+$ ]] || (( held < 8 << 20 )); then
    acc_fail "${what}: the guest holds ${held:-no figure} bytes of names after 10,000 files"
    return
  fi
  for (( i = 0; i < 30; i++ )); do
    sleep 2
    now="$(guest_names "${id}")"
    [[ "${now}" =~ ^[0-9]+$ ]] || continue
    (( held - now > back )) && back=$(( held - now ))
    if (( back >= 8 << 20 )); then
      found=given
      break
    fi
  done
  acc_expect "${what}: of $(( held >> 20 )) MiB of names, $(( back >> 20 )) MiB went" "${wanted}" "${found}"
}

# Writes the probe and times it, in ms. It ends with sync(2), not an fsync of the file: the
# guest's root overlay is mounted volatile and skips fsync, so an fsync would return before the
# bytes reached the device and time the page cache, not the limiter.
timed_write() { # <sandbox-id>
  local start end
  start="$(acc_now_ms)"
  tenant exec "$1" -- sh -c "dd if=/dev/zero of=/root/limit-probe bs=1M count=${probe_mib} 2>/dev/null && sync" \
    >> "${report_dir}/cli.log" 2>&1 || return 1
  end="$(acc_now_ms)"
  tenant exec "$1" -- rm -f /root/limit-probe >> "${report_dir}/cli.log" 2>&1
  printf '%s\n' "$(( end - start ))"
}

# The whole class check: the VMM's OOM score, its leaf's CPU share, the guest's reclaim age.
expect_class() { # <what> <sandbox-id> <class>
  local what="$1" id="$2" class="$3" pid="" vcpus="" leaf
  if [[ -z "${id}" ]]; then
    acc_fail "${what}: no sandbox to check"
    return
  fi
  read -r pid vcpus <<< "$(vmm_pid "${id}")"
  if [[ -z "${pid}" || "${pid}" == None ]]; then
    acc_fail "${what}: no owner manifest under ${data_dir}/vms names ${id}"
    return
  fi
  [[ "${vcpus}" =~ ^[0-9]+$ ]] || vcpus=1
  leaf="$(leaf_of "${pid}")"
  if [[ "${class}" == best_effort ]]; then
    acc_expect "${what}: the VMM's oom_score_adj" "${be_oom}" "$(cat "/proc/${pid}/oom_score_adj" 2>/dev/null)"
    acc_expect "${what}: cpu.idle of ${leaf}" 1 "$(await_leaf "${leaf}" cpu.idle 1)"
    acc_expect "${what}: the guest's reclaim age in us" "${be_age_us}" "$(await_guest_age "${id}" "${be_age_us}")"
  else
    acc_expect "${what}: the VMM's oom_score_adj" "${ls_oom}" "$(cat "/proc/${pid}/oom_score_adj" 2>/dev/null)"
    acc_expect "${what}: cpu.weight of ${leaf}" "$(( 100 * vcpus ))" "$(await_leaf "${leaf}" cpu.weight "$(( 100 * vcpus ))")"
    acc_expect "${what}: cpu.idle of ${leaf}" 0 "$(await_leaf "${leaf}" cpu.idle 0)"
    acc_expect "${what}: the guest's reclaim age in us" "${ls_age_us}" "$(await_guest_age "${id}" "${ls_age_us}")"
  fi
}

# A best-effort sandbox may spend burst_secs of its rate at the device's speed after an idle gap
# and starts with as much again: one bucket plus a one-time start burst. The floor allows exactly
# that and then takes 90% of it. A latency-sensitive sandbox is recorded, not asserted.
expect_disk_limit() { # <what> <sandbox-id> <class>
  local what="$1" id="$2" class="$3" pid="" vcpus="" elapsed rate burst floor
  if [[ -z "${id}" ]]; then
    acc_fail "${what}: no sandbox to write"
    return
  fi
  read -r pid vcpus <<< "$(vmm_pid "${id}")"
  [[ "${vcpus}" =~ ^[0-9]+$ ]] || vcpus=1
  if ! elapsed="$(timed_write "${id}")"; then
    acc_fail "${what}: the ${probe_mib} MiB probe write failed"
    return
  fi
  if [[ "${class}" != best_effort ]]; then
    acc_note "${what}: ${probe_mib} MiB took ${elapsed} ms, unlimited"
    return
  fi
  rate=$(( be_disk_mib_per_sec * vcpus ))
  burst=$(( 2 * rate * be_burst_secs ))
  floor=$(( (probe_mib - burst) * 1000 / rate ))
  if (( elapsed * 10 >= floor * 9 )); then
    acc_pass "${what}: ${probe_mib} MiB took ${elapsed} ms, at least 90% of the ${floor} ms floor of ${rate} MiB/s"
  else
    acc_fail "${what}: ${probe_mib} MiB took ${elapsed} ms, under 90% of the ${floor} ms floor of ${rate} MiB/s"
  fi
}

# The startup snapshot is prepared at the default class, which is latency-sensitive: everything
# below about a restored best-effort guest rests on its class coming from the restore's hello,
# not from the snapshot.
succeeds "the startup snapshot is prepared at the default class" \
  admin POST /v1/templates/acceptance/startup '{"mem_mib": 512}'

acc_note "boots of each class"
create "a latency-sensitive boot" --template acceptance --vcpus 1 --mem-mib 512
boot_ls="${created}"
create "a best-effort boot" --template acceptance --vcpus 1 --mem-mib 512 --class best-effort
boot_be="${created}"
expect_class "booted latency_sensitive" "${boot_ls}" latency_sensitive
expect_class "booted best_effort" "${boot_be}" best_effort
acc_expect "booted latency_sensitive: the guest's reclaim runs" Y "$(guest_reclaims "${boot_ls}")"
acc_expect "booted best_effort: the guest's reclaim runs" Y "$(guest_reclaims "${boot_be}")"
expect_disk_limit "booted latency_sensitive" "${boot_ls}" latency_sensitive
expect_disk_limit "booted best_effort" "${boot_be}" best_effort

acc_note "restores of the default-class startup snapshot at each class"
create "a latency-sensitive restore" --template acceptance --startup
restored_ls="${created}"
create "a best-effort restore" --template acceptance --startup --class best-effort
restored_be="${created}"
expect_class "restored latency_sensitive" "${restored_ls}" latency_sensitive
expect_class "restored best_effort" "${restored_be}" best_effort
expect_held_reclaim "restored latency_sensitive" "${restored_ls}"
expect_held_reclaim "restored best_effort" "${restored_be}"
expect_disk_limit "restored latency_sensitive" "${restored_ls}" latency_sensitive
expect_disk_limit "restored best_effort" "${restored_be}" best_effort

acc_note "a paused and resumed best-effort sandbox is still best-effort, limits included"
if [[ -n "${restored_be}" ]]; then
  # A reclaim that finds nothing more stops by itself a minute later, so the pause follows at once.
  grow_file_pages "before the pause" "${restored_be}"
  succeeds "pause the restored best-effort sandbox" tenant pause "${restored_be}"
  succeeds "resume the restored best-effort sandbox" tenant resume "${restored_be}"
  acc_expect "resumed best_effort: the guest's reclaim still runs" Y "$(guest_reclaims "${restored_be}")"
fi
expect_class "resumed best_effort" "${restored_be}" best_effort
expect_disk_limit "resumed best_effort" "${restored_be}" best_effort

acc_note "a guest gives back the names it met at rest where its create asked for it"
rest=(--idle-reclaim-after-secs 5 --idle-reclaim-min-growth-mib 8 --idle-reclaim-max-cpu-millicores 200)
create "a boot that gives its names back" --template acceptance --vcpus 1 --mem-mib 512 "${rest[@]}"
boot_rests="${created}"
create "a restore that gives its names back" --template acceptance --startup "${rest[@]}"
restored_rests="${created}"
expect_names "booted, asked" "${boot_rests}" given
expect_names "restored, asked" "${restored_rests}" given
if [[ -n "${restored_rests}" ]]; then
  succeeds "pause the resting sandbox" tenant pause "${restored_rests}"
  succeeds "resume the resting sandbox" tenant resume "${restored_rests}"
fi
expect_names "resumed, asked" "${restored_rests}" given
expect_names "booted, asked for nothing" "${boot_ls}" kept
refusal="$(curl -sS -X POST -H "Authorization: Bearer $(cat "${secrets}/tenant-token")" -H "content-type: application/json" \
  --data '{"source": {"kind": "boot", "template": "acceptance", "vcpus": 1, "mem_mib": 512}, "idle_reclaim": {"after_secs": 5, "min_growth_mib": 0}}' \
  -w '\n%{http_code}' "${endpoint}/v1/sandboxes" 2>&1)"
printf '%s\n' "${refusal}" >> "${report_dir}/cli.log"
acc_expect "a growth of 0 is refused" 400 "$(tail -n 1 <<< "${refusal}")"
acc_expect "its refusal names idle_reclaim" 1 "$(grep -c idle_reclaim <<< "${refusal}")"

for id in "${boot_ls}" "${boot_be}" "${restored_ls}" "${restored_be}" "${boot_rests}" "${restored_rests}"; do
  [[ -n "${id}" ]] && succeeds "delete ${id}" tenant delete "${id}"
done
acc_hub_settled "after the deletes" admin GET "/v1/network?slots=true&limit=500"
